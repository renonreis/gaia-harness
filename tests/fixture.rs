//! Proves the textkit fixture is a sound bench for the factory.
//!
//! A task is sound when its acceptance fails on the untouched fixture and
//! passes once the reference solution is applied, under the checks the
//! fixture itself declares in its `gaia.toml`.

mod common;

use std::collections::HashSet;
use std::fs;

use common::{Difficulty, Kind, base, fixtures, overlay, run_checks, task_dir, tasks};
use gaia::config::{Config, Depth};

#[test]
fn the_task_list_is_well_formed() {
    let tasks = tasks();
    assert!((5..=8).contains(&tasks.len()), "{} tasks", tasks.len());

    let ids: HashSet<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids.len(), tasks.len(), "task ids repeat");

    for task in &tasks {
        let dir = task_dir(task);
        assert!(!task.prompt.trim().is_empty(), "{}: empty prompt", task.id);
        assert!(
            dir.join("acceptance").is_dir(),
            "{}: no acceptance",
            task.id
        );
        assert!(dir.join("solution").is_dir(), "{}: no solution", task.id);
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
    let listed: HashSet<String> = tasks().into_iter().map(|t| t.id).collect();
    for entry in fs::read_dir(fixtures().join("textkit-tasks")).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(listed.contains(&name), "{name} is not in tasks.toml");
        }
    }
}

#[test]
#[ignore = "builds the fixture once per task; CI runs it with --include-ignored"]
fn every_task_fails_before_its_solution_and_passes_after() {
    let base = base();
    let checks = Config::load(&base.join("gaia.toml")).unwrap().checks;

    let clean = tempfile::tempdir().unwrap();
    overlay(&base, clean.path());
    run_checks(clean.path(), &checks).expect("the untouched fixture passes its checks");

    let failures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = tasks()
            .into_iter()
            .map(|task| {
                let (base, checks) = (&base, &checks);
                scope.spawn(move || {
                    let dir = task_dir(&task);
                    let work = tempfile::tempdir().unwrap();
                    overlay(base, work.path());
                    if dir.join("setup").is_dir() {
                        overlay(&dir.join("setup"), work.path());
                    }
                    overlay(&dir.join("acceptance"), work.path());
                    if run_checks(work.path(), checks).is_ok() {
                        return Some(format!("{}: passes without the solution", task.id));
                    }
                    overlay(&dir.join("solution"), work.path());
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
