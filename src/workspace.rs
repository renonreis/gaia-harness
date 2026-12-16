//! The isolated place a task runs in: a git worktree on a branch of its own.
//!
//! Everything Gaia keeps for a repository lives under `.gaia/` at its root,
//! which is added to `.git/info/exclude` so it never shows up as a change.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use anyhow::{Context, Result, bail};

use crate::git::{self, git};

pub const STATE_DIR: &str = ".gaia";
pub const BRANCH_PREFIX: &str = "gaia/";
const SLUG_MAX: usize = 40;

/// Cards run in threads of one process, and two with the same title would both
/// find its name free.
static CHANGING: Mutex<()> = Mutex::new(());

fn changing() -> MutexGuard<'static, ()> {
    // There is nothing in it that a panic could break.
    CHANGING.lock().unwrap_or_else(|broken| broken.into_inner())
}

#[derive(Debug, Clone)]
pub struct Workspace {
    pub slug: String,
    pub branch: String,
    pub dir: PathBuf,
    /// The commit the task branch starts from.
    pub base: String,
}

/// A short name for a task, safe in a branch and a folder name: lowercase
/// ASCII letters and digits joined by single hyphens.
pub fn slugify(task: &str) -> String {
    let title = task.lines().next().unwrap_or_default();
    let mut slug = String::new();
    for c in title.chars() {
        if slug.len() >= SLUG_MAX {
            break;
        }
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "task".to_string()
    } else {
        slug.to_string()
    }
}

/// Keeps `.gaia/` out of `git status` in every worktree of the repository.
pub fn exclude_state_dir(root: &Path) -> Result<()> {
    let path = git::common_dir(root)?.join("info").join("exclude");
    let pattern = format!("/{STATE_DIR}/");
    let current = fs::read_to_string(&path).unwrap_or_default();
    if current.lines().any(|line| line.trim() == pattern) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let separator = if current.is_empty() || current.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("could not open {}", path.display()))?;
    writeln!(file, "{separator}{pattern}")?;
    Ok(())
}

/// Creates the worktree and branch for a task, starting at `base`. An
/// unknown revision fails before anything is created. A slug already in use
/// gets a number appended, also when only a remote has its branch: that one
/// belongs to a card that was published before.
pub fn create(root: &Path, task: &str, base: &str) -> Result<Workspace> {
    let commit = format!("{base}^{{commit}}");
    let base = git(root, &["rev-parse", "--verify", "--quiet", &commit])
        .with_context(|| format!("unknown base revision {base:?}"))?;
    let _alone = changing();
    exclude_state_dir(root)?;

    let stem = slugify(task);
    let worktrees = root.join(STATE_DIR).join("worktrees");
    let mut number = 1;
    let (slug, dir) = loop {
        let slug = if number == 1 {
            stem.clone()
        } else {
            format!("{stem}-{number}")
        };
        let dir = worktrees.join(&slug);
        let branch = format!("{BRANCH_PREFIX}{slug}");
        let refs = [
            format!("refs/heads/{branch}"),
            format!("refs/remotes/*/{branch}"),
        ];
        let known = git(root, &["for-each-ref", "--count=1", &refs[0], &refs[1]])?;
        if !dir.exists() && known.is_empty() {
            break (slug, dir);
        }
        number += 1;
    };

    let branch = format!("{BRANCH_PREFIX}{slug}");
    let dir_text = dir.to_string_lossy();
    git(
        root,
        &[
            "worktree", "add", "--quiet", "-b", &branch, &dir_text, &base,
        ],
    )?;
    Ok(Workspace {
        slug,
        branch,
        dir,
        base,
    })
}

/// Puts the worktree of a card that goes on back where it was, from its
/// branch, when it was removed once its work was published. The same path
/// matters: the runtime finds a session by the folder it ran in.
pub fn reopen(root: &Path, workspace: &Workspace) -> Result<()> {
    if workspace.dir.exists() {
        return Ok(());
    }
    let worktrees = root.join(STATE_DIR).join("worktrees");
    let branch = &workspace.branch;
    if workspace.dir.parent() != Some(&worktrees) || !branch.starts_with(BRANCH_PREFIX) {
        bail!("{} on {branch:?} is not of a task", workspace.dir.display());
    }
    let _alone = changing();
    git(root, &["worktree", "prune"])?;
    let dir = workspace.dir.to_string_lossy();
    git(root, &["worktree", "add", "--quiet", &dir, branch])
        .with_context(|| format!("could not put the worktree of {branch} back"))?;
    Ok(())
}

/// Removes a worktree whose work is safe in its branch. Git refuses when it
/// holds anything that is in no commit.
pub fn remove(root: &Path, dir: &Path) -> Result<()> {
    let _alone = changing();
    git(root, &["worktree", "remove", &dir.to_string_lossy()])?;
    Ok(())
}

/// Throws away the worktree and the branch of a run that will start over.
pub fn discard(root: &Path, dir: &Path, branch: &str) -> Result<()> {
    // Both were read from a file. Only what Gaia made may go.
    let worktrees = root.join(STATE_DIR).join("worktrees");
    if dir.parent() != Some(&worktrees) || !branch.starts_with(BRANCH_PREFIX) {
        bail!("{} on {branch:?} is not of a task", dir.display());
    }
    let _alone = changing();
    if dir.exists() {
        let dir = dir.to_string_lossy();
        git(root, &["worktree", "remove", "--force", &dir])?;
    }
    git(root, &["worktree", "prune"])?;
    if git::succeeds(
        root,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    ) {
        git(root, &["branch", "--quiet", "-D", branch])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::repo_with;

    #[test]
    fn a_slug_is_lowercase_words_joined_by_hyphens() {
        assert_eq!(
            slugify("Add a --max-attempts flag!"),
            "add-a-max-attempts-flag"
        );
        assert_eq!(slugify("  Fix: ação é ação  "), "fix-a-o-a-o");
    }

    #[test]
    fn a_slug_uses_only_the_first_line_and_is_cut_short() {
        assert_eq!(slugify("title here\nlong body"), "title-here");
        let long = slugify(&"word ".repeat(30));
        assert!(long.len() <= SLUG_MAX, "{long}");
        assert!(!long.ends_with('-'), "{long}");
    }

    #[test]
    fn a_task_without_letters_still_has_a_slug() {
        assert_eq!(slugify("???"), "task");
        assert_eq!(slugify(""), "task");
    }

    #[test]
    fn a_task_gets_a_worktree_on_a_branch_of_its_own() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let workspace = create(repo.path(), "Fix the thing", "HEAD").unwrap();

        assert_eq!(workspace.branch, "gaia/fix-the-thing");
        assert!(workspace.dir.ends_with(".gaia/worktrees/fix-the-thing"));
        assert_eq!(
            fs::read_to_string(workspace.dir.join("a.txt")).unwrap(),
            "one\n"
        );
        let on = git(&workspace.dir, &["branch", "--show-current"]).unwrap();
        assert_eq!(on, "gaia/fix-the-thing");
        assert_eq!(workspace.base, git::head(repo.path()).unwrap());
    }

    #[test]
    fn the_state_folder_never_shows_as_a_change() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        create(repo.path(), "Fix the thing", "HEAD").unwrap();
        create(repo.path(), "Another", "HEAD").unwrap();

        assert!(!git::is_dirty(repo.path()).unwrap());
        let exclude = fs::read_to_string(repo.path().join(".git/info/exclude")).unwrap();
        assert_eq!(exclude.matches("/.gaia/").count(), 1, "{exclude}");
    }

    #[test]
    fn a_repeated_task_gets_a_numbered_slug() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let first = create(repo.path(), "Same task", "HEAD").unwrap();
        let second = create(repo.path(), "Same task", "HEAD").unwrap();
        assert_eq!(first.slug, "same-task");
        assert_eq!(second.slug, "same-task-2");
        assert_eq!(second.branch, "gaia/same-task-2");
    }

    #[test]
    fn tasks_with_the_same_title_started_together_do_not_meet() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let start = || create(repo.path(), "Same task", "HEAD").unwrap().slug;
        let mut slugs = std::thread::scope(|threads| {
            let started = [(); 4].map(|()| threads.spawn(start));
            started.map(|thread| thread.join().unwrap())
        });
        slugs.sort();
        assert_eq!(
            slugs,
            ["same-task", "same-task-2", "same-task-3", "same-task-4"]
        );
    }

    #[test]
    fn the_name_of_a_branch_that_was_published_is_taken() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let there = "refs/remotes/origin/gaia/same-task";
        git(repo.path(), &["update-ref", there, "HEAD"]).unwrap();
        let workspace = create(repo.path(), "Same task", "HEAD").unwrap();
        assert_eq!(workspace.slug, "same-task-2");
    }

    #[test]
    fn a_worktree_goes_only_when_nothing_in_it_would_be_lost() {
        let repo = repo_with(&[(".gitignore", "target/\n")]);
        let workspace = create(repo.path(), "Task", "HEAD").unwrap();
        crate::testing::write(&workspace.dir, "target/big", "x");
        crate::testing::write(&workspace.dir, "new.txt", "x");
        assert!(remove(repo.path(), &workspace.dir).is_err());
        fs::remove_file(workspace.dir.join("new.txt")).unwrap();
        remove(repo.path(), &workspace.dir).unwrap();
        assert!(!workspace.dir.exists());
        git(repo.path(), &["rev-parse", "--verify", "gaia/task"]).unwrap();
    }

    #[test]
    fn a_worktree_removed_after_publishing_comes_back_where_it_was() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let workspace = create(repo.path(), "Task", "HEAD").unwrap();
        crate::testing::write(&workspace.dir, "b.txt", "two\n");
        git(&workspace.dir, &["add", "b.txt"]).unwrap();
        git(&workspace.dir, &["commit", "--quiet", "-m", "b"]).unwrap();
        remove(repo.path(), &workspace.dir).unwrap();

        reopen(repo.path(), &workspace).unwrap();
        reopen(repo.path(), &workspace).unwrap();

        assert!(workspace.dir.join("b.txt").is_file());
        let branch = git(&workspace.dir, &["branch", "--show-current"]).unwrap();
        assert_eq!(branch, workspace.branch);
        let elsewhere = Workspace {
            dir: repo.path().join("elsewhere"),
            ..workspace
        };
        assert!(reopen(repo.path(), &elsewhere).is_err());
    }

    #[test]
    fn a_run_that_starts_over_leaves_nothing_and_nothing_else_is_touched() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let workspace = create(repo.path(), "Task", "HEAD").unwrap();
        crate::testing::write(&workspace.dir, "new.txt", "x");
        discard(repo.path(), &workspace.dir, &workspace.branch).unwrap();
        // Twice is fine: the first may have been cut half way.
        discard(repo.path(), &workspace.dir, &workspace.branch).unwrap();
        assert_eq!(create(repo.path(), "Task", "HEAD").unwrap().slug, "task");

        assert!(discard(repo.path(), &workspace.dir, "main").is_err());
        assert!(discard(repo.path(), repo.path(), "gaia/task").is_err());
    }

    #[test]
    fn an_unknown_base_fails_before_anything_is_created() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let error = create(repo.path(), "Task", "no-such-rev").unwrap_err();
        assert!(format!("{error:#}").contains("unknown base revision"));
        assert!(!repo.path().join(STATE_DIR).exists());
    }
}
