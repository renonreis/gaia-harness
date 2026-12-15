//! End to end: `gaia run` on tasks of the textkit fixture, with the real
//! runtime, graded by each task's acceptance tests.
//!
//! These runs call Claude Code, so they cost money and need it installed and
//! logged in. They only run when asked for by name:
//!
//! ```sh
//! GAIA_E2E=1 cargo test --test e2e -- --ignored --nocapture wrap_counts_bytes
//! ```
//!
//! Without `GAIA_E2E` every test here returns at once, so a plain
//! `--include-ignored` run stays offline. Each run's log is copied to
//! `target/e2e-logs/`.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{base, overlay, run_checks, task, task_dir};
use gaia::config::Config;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git").arg("-C").arg(dir).args(args).status();
    assert!(status.unwrap().success(), "git {args:?} failed");
}

fn run_task(id: &str) {
    if std::env::var_os("GAIA_E2E").is_none() {
        eprintln!("skipped {id}: set GAIA_E2E=1 to run it against the real runtime");
        return;
    }
    let task = task(id);
    let checks = Config::load(&base().join("gaia.toml")).unwrap().checks;

    // A repository of its own, outside this one, so the agent sees only the
    // fixture and none of Gaia's own files or rules.
    let home = tempfile::tempdir().unwrap();
    let repo = home.path().canonicalize().unwrap();
    overlay(&base(), &repo);
    let setup = task_dir(&task).join("setup");
    if setup.is_dir() {
        overlay(&setup, &repo);
    }
    git(&repo, &["init", "--quiet", "--initial-branch=main"]);
    git(&repo, &["config", "user.name", "Gaia Tests"]);
    git(&repo, &["config", "user.email", "tests@gaia.invalid"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "--quiet", "-m", "fixture base"]);

    let output = Command::new(env!("CARGO_BIN_EXE_gaia"))
        .args(["run", &task.prompt])
        .current_dir(&repo)
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&output.stdout);
    let progress = String::from_utf8_lossy(&output.stderr);
    println!("--- {id}\n{progress}{printed}");
    keep_logs(&repo, id);

    assert!(output.status.success(), "gaia run did not pass for {id}");
    let worktree = printed
        .lines()
        .find_map(|line| line.strip_prefix("worktree: "))
        .map(PathBuf::from)
        .expect("the summary names the worktree");

    // The task's own tests decide, not the agent's word.
    overlay(&task_dir(&task).join("acceptance"), &worktree);
    if let Err(error) = run_checks(&worktree, &checks) {
        panic!("{id}: gaia run passed, but the acceptance does not:\n{error}");
    }
}

fn keep_logs(repo: &Path, id: &str) {
    let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/e2e-logs");
    fs::create_dir_all(&kept).unwrap();
    let Ok(runs) = fs::read_dir(repo.join(".gaia/runs")) else {
        return;
    };
    for run in runs.flatten() {
        let name = format!("{id}--{}", run.file_name().to_string_lossy());
        fs::copy(run.path(), kept.join(name)).unwrap();
    }
}

#[test]
#[ignore = "calls the real runtime; needs GAIA_E2E=1"]
fn wrap_counts_bytes() {
    run_task("wrap-counts-bytes");
}

#[test]
#[ignore = "calls the real runtime; needs GAIA_E2E=1"]
fn stats_lines_failing_test() {
    run_task("stats-lines-failing-test");
}

#[test]
#[ignore = "calls the real runtime; needs GAIA_E2E=1"]
fn slug_max_length() {
    run_task("slug-max-length");
}

#[test]
#[ignore = "calls the real runtime; needs GAIA_E2E=1"]
fn cli_stats_json() {
    run_task("cli-stats-json");
}

#[test]
#[ignore = "calls the real runtime; needs GAIA_E2E=1"]
fn wrap_paragraphs() {
    run_task("wrap-paragraphs");
}

#[test]
#[ignore = "calls the real runtime; needs GAIA_E2E=1"]
fn cli_errors() {
    run_task("cli-errors");
}

#[test]
#[ignore = "calls the real runtime; needs GAIA_E2E=1"]
fn readme_usage() {
    run_task("readme-usage");
}
