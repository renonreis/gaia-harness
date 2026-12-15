//! The rules no agent is trusted to follow on its own.
//!
//! Three points: [`input`] reads the card before anything starts, [`tool`]
//! decides each tool call, [`output`] reads the diff before it is committed.
//! They look at text and paths. What a running program does is for the
//! sandbox to contain; here is what the sandbox cannot see.

pub mod input;
pub mod output;
pub mod tool;

use anyhow::{Context, Result};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};

use crate::config::Config;

/// Files that would change how the agent itself runs, in any repository.
const ALWAYS_PROTECTED: [&str; 3] = [
    ".claude/settings.json",
    ".claude/settings.local.json",
    ".mcp.json",
];

/// Something a guard found wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// A short name for the log: `secret`, `protected_path`.
    pub rule: &'static str,
    /// What was found and where. Never the secret itself.
    pub detail: String,
}

impl Finding {
    pub fn new(rule: &'static str, detail: impl Into<String>) -> Self {
        Self {
            rule,
            detail: detail.into(),
        }
    }
}

/// The files a phase may change, so that none undoes the work of another.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Ownership {
    /// Only these, as globs. `None` is everything.
    pub only: Option<Vec<String>>,
    /// Of those, not these.
    pub except: Vec<String>,
    /// These in any case: files the card itself names.
    pub also: Vec<String>,
}

impl Ownership {
    /// The paths that belong to someone else.
    pub fn foreign<'a>(&self, paths: impl IntoIterator<Item = &'a str>) -> Result<Vec<&'a str>> {
        let only = self.only.as_deref().map(globs).transpose()?;
        let except = globs(&self.except)?;
        let owned = |path: &str| {
            let inside = only.as_ref().is_none_or(|only| only.is_match(path));
            (inside && !except.is_match(path)) || self.also.iter().any(|file| file == path)
        };
        Ok(paths.into_iter().filter(|path| !owned(path)).collect())
    }
}

pub fn protected_globs(config: &Config) -> Vec<String> {
    let mut globs: Vec<String> = ALWAYS_PROTECTED.map(String::from).into();
    for glob in &config.guard.protected {
        if !globs.contains(glob) {
            globs.push(glob.clone());
        }
    }
    globs
}

pub fn protected_set(patterns: &[String]) -> Result<GlobSet> {
    globs(patterns).context("`guard.protected` holds a bad pattern")
}

/// Case is ignored, as the file system of a Mac does: `GAIA.TOML` is the
/// same file.
pub fn globs(patterns: &[String]) -> Result<GlobSet> {
    let mut set = GlobSetBuilder::new();
    for pattern in patterns {
        let glob = GlobBuilder::new(pattern).case_insensitive(true).build();
        set.add(glob.with_context(|| format!("{pattern:?} is not a glob"))?);
    }
    set.build().map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phase_owns_what_its_globs_say_and_what_the_card_names() {
        let list = |globs: &[&str]| globs.iter().map(|glob| glob.to_string()).collect();
        let paths = ["src/a.rs", "AGENTS.md", "web/agents.md", "docs/specs/1.md"];

        let code = Ownership {
            only: None,
            except: list(&["**/AGENTS.md", "docs/specs/**"]),
            also: list(&["AGENTS.md"]),
        };
        assert_eq!(
            code.foreign(paths).unwrap(),
            ["web/agents.md", "docs/specs/1.md"]
        );

        let design = Ownership {
            only: Some(list(&["docs/specs/**"])),
            ..Ownership::default()
        };
        assert_eq!(design.foreign(paths).unwrap().len(), 3);

        let nothing = Ownership {
            only: Some(Vec::new()),
            ..Ownership::default()
        };
        assert_eq!(nothing.foreign(paths).unwrap().len(), 4);
        assert!(Ownership::default().foreign(paths).unwrap().is_empty());
    }
}
