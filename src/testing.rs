//! Helpers shared by the unit tests.

use std::fs;
use std::path::Path;

use tempfile::TempDir;

use crate::git::git;

/// A temporary git repository holding `files`, committed once. The path is
/// the real one, so it compares equal to what git reports.
pub struct Repo {
    _dir: TempDir,
    path: std::path::PathBuf,
}

impl Repo {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

pub fn repo_with(files: &[(&str, &str)]) -> Repo {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    git(&path, &["init", "--quiet", "--initial-branch=main"]).unwrap();
    // A CI runner has no git identity, and a commit needs one.
    git(&path, &["config", "user.name", "Gaia Tests"]).unwrap();
    git(&path, &["config", "user.email", "tests@gaia.invalid"]).unwrap();
    git(&path, &["config", "commit.gpgsign", "false"]).unwrap();
    for (name, content) in files {
        write(&path, name, content);
    }
    git(&path, &["add", "-A"]).unwrap();
    git(&path, &["commit", "--quiet", "-m", "base"]).unwrap();
    Repo { _dir: dir, path }
}

pub fn write(root: &Path, name: &str, content: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// A made-up secret: `prefix` and `len` letters and digits. Tests build them
/// here because secret scanners flag one written out in the source.
pub fn fake_secret(prefix: &str, len: usize) -> String {
    let filler = "a1b2c3d4".chars().cycle().take(len);
    prefix.chars().chain(filler).collect()
}
