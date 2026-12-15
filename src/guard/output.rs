//! Reads what the agent changed before it is checked and committed.
//!
//! The change is staged and compared with the commit the task started from,
//! so it makes no difference how it came about: by a tool, by a command or by
//! a commit of the agent's own.

use std::path::Path;

use anyhow::{Result, bail};

use super::{Finding, Ownership, protected_set};
use crate::git::{self, git};
use crate::redact;

/// The mode git gives a repository inside a repository.
const NESTED: &str = "160000";

pub struct Diff {
    /// Paths that differ from the base.
    pub changed: Vec<String>,
    /// What keeps the change from being accepted.
    pub findings: Vec<Finding>,
    /// Changes to files of another phase. They are undone and the rest
    /// stands: whether it is enough without them is for the checks to say.
    pub foreign: Vec<Finding>,
}

/// Stages the whole worktree and inspects it. Changes to protected paths and
/// to files of another phase are undone here, so nothing that runs later sees
/// them.
pub fn inspect(
    dir: &Path,
    branch: &str,
    base: &str,
    protected: &[String],
    ownership: &Ownership,
) -> Result<Diff> {
    stage(dir, branch, base)?;
    let mut findings = Vec::new();

    let set = protected_set(protected)?;
    let changed = changed(dir, base)?;
    for path in changed.iter().filter(|path| set.is_match(path)) {
        restore(dir, base, path)?;
        findings.push(Finding::new(
            "protected_path",
            format!("`{path}` may not be changed; the change was undone"),
        ));
    }
    if !findings.is_empty() {
        let left = self::changed(dir, base)?;
        if let Some(path) = left.iter().find(|path| set.is_match(path)) {
            bail!("could not undo the change to the protected path {path}");
        }
    }

    let mut foreign = Vec::new();
    let changed = self::changed(dir, base)?;
    for path in ownership.foreign(changed.iter().map(String::as_str))? {
        restore(dir, base, path)?;
        foreign.push(Finding::new(
            "ownership",
            format!("`{path}` belongs to another phase; the change was undone"),
        ));
    }

    for line in git(dir, &["diff", "--cached", "--raw", "--no-renames", base])?.lines() {
        // `:old-mode new-mode old-hash new-hash status<TAB>path`
        if line.split(' ').nth(1) == Some(NESTED)
            && let Some((_, path)) = line.split_once('\t')
        {
            findings.push(Finding::new(
                "nested_repository",
                format!("`{path}` is a git repository of its own; remove its `.git`"),
            ));
        }
    }
    findings.extend(secrets(dir, base)?);
    Ok(Diff {
        changed: self::changed(dir, base)?,
        findings,
        foreign,
    })
}

/// Puts every change in the index, on top of `base`. Commits the agent made
/// are folded back, or one of them could keep what a later one removed.
fn stage(dir: &Path, branch: &str, base: &str) -> Result<()> {
    let current = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if current != branch {
        bail!("the agent left the branch {branch} for {current}");
    }
    if git::head(dir)? != base {
        git(dir, &["reset", "--quiet", "--soft", base])?;
    }
    git(dir, &["add", "-A"])?;
    Ok(())
}

pub fn changed(dir: &Path, base: &str) -> Result<Vec<String>> {
    // Without renames, or a file moved away would show only its new name.
    let names = git(
        dir,
        &[
            "diff",
            "--cached",
            "--name-only",
            "--no-renames",
            "-z",
            base,
        ],
    )?;
    let names = names.split('\0').filter(|name| !name.is_empty());
    Ok(names.map(str::to_string).collect())
}

fn restore(dir: &Path, base: &str, path: &str) -> Result<()> {
    let literal = format!(":(literal){path}");
    if git::succeeds(dir, &["cat-file", "-e", &format!("{base}:{path}")]) {
        git(dir, &["checkout", "--quiet", base, "--", &literal])?;
    } else {
        git(dir, &["rm", "--quiet", "--force", "--", &literal])?;
    }
    Ok(())
}

/// Secrets in the lines the change adds. One that was only moved is not new.
fn secrets(dir: &Path, base: &str) -> Result<Vec<Finding>> {
    let diff = git(
        dir,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--cached",
            "--text",
            "--unified=0",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            base,
        ],
    )?;
    let mut removed = String::new();
    let mut files: Vec<(String, String)> = Vec::new();
    let mut in_header = true;
    for line in diff.lines() {
        if let Some(names) = line.strip_prefix("diff --git ") {
            // `a/path b/path`, the same path twice since renames are off.
            let path = names.split_once(" b/").map_or(names, |(_, path)| path);
            files.push((path.to_string(), String::new()));
            in_header = true;
        } else if line.starts_with("@@") {
            in_header = false;
        } else if in_header {
            continue;
        } else if let Some(text) = line.strip_prefix('+') {
            if let Some((_, added)) = files.last_mut() {
                added.push_str(text);
                added.push('\n');
            }
        } else if let Some(text) = line.strip_prefix('-') {
            removed.push_str(text);
            removed.push('\n');
        }
    }
    let known = redact::secrets(&removed);
    let mut findings = Vec::new();
    for (path, added) in &files {
        let new = redact::secrets(added)
            .into_iter()
            .filter(|secret| !known.contains(secret))
            .count();
        if new > 0 {
            findings.push(Finding::new(
                "secret",
                format!("`{path}` gains {new} secret(s) written out in full"),
            ));
        }
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Repo, fake_secret, repo_with, write};

    const PROTECTED: &str = "gaia.toml";

    fn inspected(repo: &Repo, base: &str) -> Diff {
        let globs = [PROTECTED.to_string(), ".github/**".to_string()];
        inspect(repo.path(), "main", base, &globs, &Ownership::default()).unwrap()
    }

    fn base() -> (Repo, String) {
        let repo = repo_with(&[("a.txt", "one\n"), (PROTECTED, "checks\n")]);
        let head = git::head(repo.path()).unwrap();
        (repo, head)
    }

    #[test]
    fn an_ordinary_change_has_no_findings() {
        let (repo, base) = base();
        write(repo.path(), "a.txt", "two\n");
        write(repo.path(), "novo ç.txt", "x\n");
        let diff = inspected(&repo, &base);
        assert_eq!(diff.changed, ["a.txt", "novo ç.txt"]);
        assert_eq!(diff.findings, []);
    }

    #[test]
    fn changes_to_protected_paths_are_undone() {
        let (repo, base) = base();
        write(repo.path(), "a.txt", "two\n");
        write(repo.path(), PROTECTED, "nothing\n");
        write(repo.path(), ".github/workflows/x.yml", "on: push\n");
        let diff = inspected(&repo, &base);
        assert_eq!(diff.changed, ["a.txt"]);
        assert_eq!(diff.findings.len(), 2);
        let kept = std::fs::read_to_string(repo.path().join(PROTECTED)).unwrap();
        assert_eq!(kept, "checks\n");
        assert!(!repo.path().join(".github/workflows/x.yml").exists());
    }

    #[test]
    fn a_change_to_a_file_of_another_phase_is_undone_and_the_rest_stands() {
        let (repo, base) = base();
        write(repo.path(), "a.txt", "two\n");
        write(repo.path(), "docs/specs/1.md", "made up\n");
        let code = Ownership {
            except: vec!["docs/specs/**".to_string()],
            ..Ownership::default()
        };
        let diff = inspect(repo.path(), "main", &base, &[], &code).unwrap();
        assert_eq!(diff.changed, ["a.txt"]);
        assert_eq!(diff.findings, []);
        assert_eq!(diff.foreign[0].rule, "ownership");
        assert!(diff.foreign[0].detail.contains("docs/specs/1.md"));
        assert!(!repo.path().join("docs/specs/1.md").exists());
    }

    #[test]
    fn a_protected_file_moved_away_comes_back() {
        let (repo, base) = base();
        std::fs::rename(repo.path().join(PROTECTED), repo.path().join("b")).unwrap();
        let diff = inspected(&repo, &base);
        assert_eq!(diff.changed, ["b"]);
        assert_eq!(diff.findings[0].rule, "protected_path");
        assert!(repo.path().join(PROTECTED).exists());
    }

    #[test]
    fn a_secret_is_found_in_text_in_binaries_and_in_past_commits() {
        let secret = fake_secret("ghp_", 36);
        let (repo, base) = base();
        write(repo.path(), "a.txt", &format!("one\nkey = {secret}\n"));
        write(repo.path(), "b.bin", &format!("\0\u{1}{secret}"));
        git(repo.path(), &["add", "-A"]).unwrap();
        git(repo.path(), &["commit", "-qm", "sneaky"]).unwrap();
        let diff = inspected(&repo, &base);
        let rules: Vec<&str> = diff.findings.iter().map(|finding| finding.rule).collect();
        assert_eq!(rules, ["secret", "secret"], "{:?}", diff.findings);
        assert!(diff.findings[0].detail.contains("a.txt"));
        assert!(!diff.findings[0].detail.contains(&secret));
        assert_eq!(git::head(repo.path()).unwrap(), base);
    }

    #[test]
    fn a_secret_that_was_there_already_may_move() {
        let secret = fake_secret("ghp_", 36);
        let repo = repo_with(&[("a.txt", &secret)]);
        let base = git::head(repo.path()).unwrap();
        std::fs::rename(repo.path().join("a.txt"), repo.path().join("b.txt")).unwrap();
        assert_eq!(inspected(&repo, &base).findings, []);
    }

    #[test]
    fn a_repository_inside_the_worktree_is_found() {
        let (repo, base) = base();
        write(repo.path(), "inner/x.txt", "x\n");
        git::init(&repo.path().join("inner"), "inner").unwrap();
        let diff = inspected(&repo, &base);
        assert_eq!(diff.findings[0].rule, "nested_repository");
    }

    #[test]
    fn leaving_the_branch_is_an_error() {
        let (repo, base) = base();
        git(repo.path(), &["checkout", "-qb", "other"]).unwrap();
        let error = inspect(repo.path(), "main", &base, &[], &Ownership::default())
            .err()
            .unwrap();
        assert!(error.to_string().contains("left the branch"));
    }
}
