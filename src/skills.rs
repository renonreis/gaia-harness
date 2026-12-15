//! The workflow skills, carried in the binary and unpacked for the runtime.
//!
//! They are a plugin of the runtime, so a skill is called with a prefix and
//! cannot be mistaken for one of the repository with the same name.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use tempfile::TempDir;

/// The prefix of every skill and subagent.
pub const PREFIX: &str = "jsm";

static FILES: &[(&str, &str)] = &include!(concat!(env!("OUT_DIR"), "/skills.rs"));
/// The license asks to go wherever the skills go.
const LICENSE: &str = include_str!("../third_party/jsm-skills/LICENSE");

/// The skills in a folder of their own, removed when this is dropped.
pub struct Skills {
    _folder: TempDir,
    path: PathBuf,
}

impl Skills {
    pub fn unpack() -> Result<Self> {
        let folder = tempfile::Builder::new().prefix("gaia-skills-").tempdir()?;
        let path = folder.path().canonicalize()?;
        let manifest = format!("{{\"name\":\"{PREFIX}\",\"version\":\"0.0.0\"}}");
        let own = [
            (".claude-plugin/plugin.json", manifest.as_str()),
            ("LICENSE", LICENSE),
        ];
        for (name, content) in own.iter().chain(FILES) {
            let file = path.join(name);
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(file, content)?;
        }
        Ok(Self {
            _folder: folder,
            path,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plugin_holds_the_nine_skills_with_what_they_read() {
        let skills = Skills::unpack().unwrap();
        let has = |name: &str| skills.path().join(name).is_file();
        for skill in [
            "architect",
            "audit",
            "check",
            "debug",
            "develop",
            "document",
            "scope",
            "sync",
            "test",
        ] {
            assert!(has(&format!("skills/{skill}/SKILL.md")), "{skill}");
        }
        assert!(has("skills/check/modes/verify.md"));
        assert!(has("agents/scout.md"));
        assert!(has("LICENSE"));
        assert!(has(".claude-plugin/plugin.json"));
    }

    #[test]
    fn nothing_is_left_behind() {
        let path = Skills::unpack().unwrap().path().to_path_buf();
        assert!(!path.exists());
    }
}
