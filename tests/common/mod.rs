//! What the tests that use the textkit fixture share.
#![allow(dead_code)] // each test file uses a different part

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use gaia::config::Depth;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tasks {
    task: Vec<Task>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub id: String,
    pub kind: Kind,
    pub difficulty: Difficulty,
    pub depth: Depth,
    pub prompt: String,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Bug,
    Feature,
    Refactor,
    Docs,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Trivial,
    Easy,
    Medium,
    Hard,
}

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures")
}

/// The untouched fixture project.
pub fn base() -> PathBuf {
    fixtures().join("textkit")
}

pub fn tasks() -> Vec<Task> {
    let path = fixtures().join("textkit-tasks/tasks.toml");
    let text = fs::read_to_string(&path).unwrap();
    toml::from_str::<Tasks>(&text).unwrap().task
}

pub fn task(id: &str) -> Task {
    let found = tasks().into_iter().find(|task| task.id == id);
    found.unwrap_or_else(|| panic!("no task named {id} in tasks.toml"))
}

pub fn task_dir(task: &Task) -> PathBuf {
    fixtures().join("textkit-tasks").join(&task.id)
}

/// Copies `from` over `to`, creating or replacing files. Build output is
/// left behind.
///
/// Files are written anew instead of copied: a copy keeps the source's
/// modification time, and cargo, which compares times, would then take a
/// replaced file for unchanged and reuse the stale build.
pub fn overlay(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if entry.file_name() != "target" {
                overlay(&entry.path(), &target);
            }
        } else {
            fs::write(target, fs::read(entry.path()).unwrap()).unwrap();
        }
    }
}

/// Runs the checks in order and stops at the first that fails, as the
/// factory does. The error names the command and ends with its output.
pub fn run_checks(dir: &Path, checks: &[String]) -> Result<(), String> {
    for check in checks {
        let output = Command::new("sh")
            .arg("-c")
            .arg(check)
            .current_dir(dir)
            .env_remove("CARGO_TARGET_DIR")
            .output()
            .unwrap();
        if !output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("`{check}` failed\n{stdout}\n{stderr}"));
        }
    }
    Ok(())
}
