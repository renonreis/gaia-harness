//! The spec a card is built to: its numbered criteria and its status.
//!
//! The design phase writes it and no other phase changes it. Gaia itself
//! moves the status, because only Gaia knows whether the checks passed.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;

static CRITERION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bAC-\d+\b").expect("the criterion pattern is valid"));
/// How a criterion may be named in code, where a hyphen is often not allowed:
/// `ac_1_cuts_at_a_hyphen`, `AC1`.
static MENTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^a-z0-9])ac[-_ ]?(\d+)").expect("the mention pattern is valid")
});
static STATUS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^(\*\*Status\*\*:[ \t]*)(\S.*)$").expect("the status pattern is valid")
});

/// Where specs live.
pub const FOLDER: &str = "docs/specs/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec {
    /// Relative to the worktree.
    pub path: String,
    /// `AC-1`, `AC-2`..., in the order they first appear.
    pub criteria: Vec<String>,
}

impl Spec {
    /// The spec among the files a phase changed. The text of the error is
    /// for the agent that should have written it.
    pub fn find(dir: &Path, changed: &[String]) -> Result<Self, String> {
        let mut why = format!("no spec was written in `{FOLDER}`");
        for path in changed {
            if !path.starts_with(FOLDER) || !path.ends_with(".md") {
                continue;
            }
            let Ok(text) = fs::read_to_string(dir.join(path)) else {
                continue;
            };
            let criteria = criteria(&text);
            let status = STATUS.captures(&text).map(|line| line[2].to_string());
            match status {
                // The one that takes its place is among the changes too.
                Some(status) if status.starts_with("Superseded") => {}
                Some(_) if !criteria.is_empty() => {
                    let path = path.clone();
                    return Ok(Self { path, criteria });
                }
                Some(_) => {
                    why = format!("`{path}` has no acceptance criterion numbered `AC-1`, `AC-2`...")
                }
                None => why = format!("`{path}` has no `**Status**:` line"),
            }
        }
        Err(why)
    }

    /// The spec at `path` in `dir`, which a run before this one found.
    pub fn read(dir: &Path, path: &str) -> Result<Self> {
        let text = fs::read_to_string(dir.join(path))
            .with_context(|| format!("could not read the spec {path}"))?;
        let criteria = criteria(&text);
        if criteria.is_empty() {
            bail!("the spec {path} lost its criteria");
        }
        Ok(Self {
            path: path.to_string(),
            criteria,
        })
    }

    /// Rewrites the status line of the spec in `dir`.
    pub fn set_status(&self, dir: &Path, status: &str) -> Result<()> {
        let path = dir.join(&self.path);
        let text = fs::read_to_string(&path)
            .with_context(|| format!("could not read the spec {}", self.path))?;
        if !STATUS.is_match(&text) {
            bail!("the spec {} lost its status line", self.path);
        }
        fs::write(
            &path,
            STATUS
                .replace(&text, format!("${{1}}{status}").as_str())
                .as_ref(),
        )?;
        Ok(())
    }

    /// The criteria `text` does not name.
    pub fn missing_from(&self, text: &str) -> Vec<String> {
        let mentions = MENTION.captures_iter(text);
        let named: Vec<String> = mentions.map(|found| format!("AC-{}", &found[1])).collect();
        let missing = self.criteria.iter().filter(|id| !named.contains(id));
        missing.cloned().collect()
    }
}

fn criteria(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for id in CRITERION.find_iter(text) {
        if !found.iter().any(|known| known == id.as_str()) {
            found.push(id.as_str().to_string());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::write;

    const SPEC: &str = "# 0001. Slugs\n\n**Date**: 2026-12-15\n**Status**: Proposed\n\n\
                        - **AC-1**: short\n- **AC-2**: no hyphen\n\nTask 1 (AC-1)\n";

    fn changed(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_spec_is_found_among_the_changes_with_its_criteria() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "docs/specs/0001-slugs/index.md", SPEC);
        write(dir.path(), "docs/specs/0001-slugs/a-rationale.md", "Why.\n");
        let old = SPEC.replace("Proposed", "Superseded by 0001");
        write(dir.path(), "docs/specs/0000-old.md", &old);
        let files = changed(&[
            "docs/specs/0000-old.md",
            "docs/specs/0001-slugs/a-rationale.md",
            "docs/specs/0001-slugs/index.md",
        ]);
        let spec = Spec::find(dir.path(), &files).unwrap();
        assert_eq!(spec.path, "docs/specs/0001-slugs/index.md");
        assert_eq!(spec.criteria, ["AC-1", "AC-2"]);
        assert_eq!(spec.missing_from("// covers AC-2, AC-20"), ["AC-1"]);
        assert_eq!(spec.missing_from("fn ac_1_is_short()"), ["AC-2"]);
        assert_eq!(spec.missing_from("mac-1, ac-10, vac2"), ["AC-1", "AC-2"]);
    }

    #[test]
    fn what_is_missing_from_a_spec_is_said() {
        let dir = tempfile::tempdir().unwrap();
        let find = |files: &[&str]| Spec::find(dir.path(), &changed(files)).unwrap_err();
        assert!(find(&["src/a.rs"]).contains("no spec was written"));
        write(dir.path(), "docs/specs/1.md", "**Status**: Proposed\n");
        assert!(find(&["docs/specs/1.md"]).contains("no acceptance criterion"));
        write(dir.path(), "docs/specs/2.md", "AC-1\n");
        assert!(find(&["docs/specs/2.md"]).contains("**Status**"));
    }

    #[test]
    fn only_the_status_line_is_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "docs/specs/1.md", SPEC);
        let spec = Spec::find(dir.path(), &changed(&["docs/specs/1.md"])).unwrap();
        spec.set_status(dir.path(), "Accepted").unwrap();
        let text = fs::read_to_string(dir.path().join("docs/specs/1.md")).unwrap();
        assert_eq!(text, SPEC.replace("Proposed", "Accepted"));
        write(dir.path(), "docs/specs/1.md", "gone\n");
        assert!(spec.set_status(dir.path(), "Accepted").is_err());
    }
}
