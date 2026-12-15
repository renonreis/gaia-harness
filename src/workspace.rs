//! The isolated place a task runs in: a git worktree on a branch of its own.
//!
//! Everything Gaia keeps for a repository lives under `.gaia/` at its root,
//! which is added to `.git/info/exclude` so it never shows up as a change.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::git::{self, git};

pub const STATE_DIR: &str = ".gaia";
const BRANCH_PREFIX: &str = "gaia/";
const SLUG_MAX: usize = 40;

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
/// gets a number appended.
pub fn create(root: &Path, task: &str, base: &str) -> Result<Workspace> {
    let commit = format!("{base}^{{commit}}");
    let base = git(root, &["rev-parse", "--verify", "--quiet", &commit])
        .with_context(|| format!("unknown base revision {base:?}"))?;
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
        let branch_ref = format!("refs/heads/{BRANCH_PREFIX}{slug}");
        let taken =
            dir.exists() || git::succeeds(root, &["show-ref", "--verify", "--quiet", &branch_ref]);
        if !taken {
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
    fn an_unknown_base_fails_before_anything_is_created() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let error = create(repo.path(), "Task", "no-such-rev").unwrap_err();
        assert!(format!("{error:#}").contains("unknown base revision"));
        assert!(!repo.path().join(STATE_DIR).exists());
    }
}
