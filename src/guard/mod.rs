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

pub fn protected_globs(config: &Config) -> Vec<String> {
    let mut globs: Vec<String> = ALWAYS_PROTECTED.map(String::from).into();
    for glob in &config.guard.protected {
        if !globs.contains(glob) {
            globs.push(glob.clone());
        }
    }
    globs
}

/// Case is ignored, as the file system of a Mac does: `GAIA.TOML` is the
/// same file.
pub fn protected_set(globs: &[String]) -> Result<GlobSet> {
    let mut set = GlobSetBuilder::new();
    for pattern in globs {
        let glob = GlobBuilder::new(pattern).case_insensitive(true).build();
        set.add(glob.with_context(|| format!("`guard.protected` holds {pattern:?}"))?);
    }
    set.build().map_err(Into::into)
}
