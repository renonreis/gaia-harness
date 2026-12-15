//! Helpers shared by the unit tests.

use std::fs;
use std::path::Path;

use tempfile::TempDir;

use crate::config::Config;
use crate::git;
use crate::guard::Ownership;
use crate::sandbox::{Access, Shell};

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
    for (name, content) in files {
        write(&path, name, content);
    }
    git::init(&path, "base").unwrap();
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

/// Access to `dir` and nothing else.
pub fn access_to(dir: &Path) -> Access {
    Access {
        dir: dir.to_path_buf(),
        git_dir: dir.join(".git"),
        read: Vec::new(),
        secret: Vec::new(),
        write: Vec::new(),
        protected: Vec::new(),
        hosts: Vec::new(),
        ownership: Ownership::default(),
        web_search: false,
    }
}

/// A shell in `dir` without a sandbox, for tests that are not about it.
pub fn open_shell(dir: &Path) -> Shell {
    let config = Config::parse("checks = [\"true\"]\n[agent]\nsandbox = false").unwrap();
    Shell::new(&config, &access_to(dir)).unwrap()
}
