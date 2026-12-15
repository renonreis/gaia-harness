//! Proves the textkit fixture is a sound bench for the factory.
//!
//! A task is sound when its acceptance fails on the untouched fixture and
//! passes once the reference solution is applied, under the checks the
//! fixture itself declares in its `gaia.toml`.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use gaia::config::{Config, Depth};
use gaia::eval::report::{BASELINE, Report};
use gaia::eval::suite::{Difficulty, Kind, Suite, overlay};
use gaia::sandbox::{Access, Shell};
use gaia::{git, verify};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures")
}

/// Loading it already proves the ids are unique and each task has a prompt
/// and an acceptance.
fn suite() -> Suite {
    Suite::load(&fixtures().join("textkit-tasks")).unwrap()
}

/// Without the sandbox: this proves the fixture, on any operating system.
fn run_checks(dir: &Path, checks: &[String]) -> Result<(), String> {
    if !dir.join(".git").exists() {
        git::init(dir, "fixture").unwrap();
    }
    let config = Config::parse("checks = [\"true\"]\n[agent]\nsandbox = false").unwrap();
    let shell = Shell::new(&config, &Access::new(&config, dir).unwrap()).unwrap();
    let results = verify::run_checks(&shell, checks);
    match results.iter().find(|check| !check.passed) {
        Some(failed) => Err(format!("`{}` failed\n{}", failed.command, failed.errors)),
        None => Ok(()),
    }
}

#[test]
fn the_task_list_covers_every_depth_and_kinds_of_work() {
    let suite = suite();
    let tasks = &suite.cases;
    assert!((5..=8).contains(&tasks.len()), "{} tasks", tasks.len());
    for task in tasks {
        let solution = suite.dir.join(&task.id).join("solution");
        assert!(solution.is_dir(), "{}: no solution", task.id);
    }

    // The bench has to exercise every workflow depth and more than one kind
    // and difficulty of work, or a regression in one of them goes unseen.
    let depths: Vec<Depth> = tasks.iter().map(|t| t.depth).collect();
    for depth in [Depth::Quick, Depth::Standard, Depth::Deep] {
        assert!(depths.contains(&depth), "no task of depth {depth:?}");
    }
    let kinds: HashSet<Kind> = tasks.iter().map(|t| t.kind).collect();
    assert!(kinds.len() >= 3, "only {kinds:?}");
    let difficulties: HashSet<Difficulty> = tasks.iter().map(|t| t.difficulty).collect();
    assert!(difficulties.len() >= 3, "only {difficulties:?}");
}

#[test]
fn every_task_folder_is_listed() {
    let suite = suite();
    for entry in fs::read_dir(&suite.dir).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(suite.case(&name).is_ok(), "{name} is not in tasks.toml");
        }
    }
}

#[test]
fn the_baseline_holds_every_task_and_no_machine_path() {
    let suite = suite();
    let path = suite.dir.join(BASELINE);
    let baseline = Report::load(&path).unwrap();
    assert_eq!(baseline.inconclusive(), None);
    for task in &suite.cases {
        let runs = baseline.runs_of(&task.id).count();
        assert!(runs >= 3, "{}: {runs} runs are too few to compare", task.id);
    }
    let text = fs::read_to_string(path).unwrap();
    assert!(!text.contains("/Users/") && !text.contains("/home/"));
}

#[test]
#[ignore = "builds the fixture once per task; CI runs it with --include-ignored"]
fn every_task_fails_before_its_solution_and_passes_after() {
    let base = fixtures().join("textkit");
    let checks = Config::load(&base.join("gaia.toml")).unwrap().checks;

    let clean = tempfile::tempdir().unwrap();
    overlay(&base, clean.path()).unwrap();
    run_checks(clean.path(), &checks).expect("the untouched fixture passes its checks");

    let suite = suite();
    let failures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = suite
            .cases
            .iter()
            .map(|task| {
                let (suite, checks) = (&suite, &checks);
                scope.spawn(move || {
                    let work = tempfile::tempdir().unwrap();
                    suite.prepare(task, Path::new("."), work.path()).unwrap();
                    suite.add_acceptance(task, work.path()).unwrap();
                    if run_checks(work.path(), checks).is_ok() {
                        return Some(format!("{}: passes without the solution", task.id));
                    }
                    let solution = suite.dir.join(&task.id).join("solution");
                    overlay(&solution, work.path()).unwrap();
                    run_checks(work.path(), checks)
                        .err()
                        .map(|error| format!("{}: fails with the solution: {error}", task.id))
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().unwrap())
            .collect()
    });

    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
