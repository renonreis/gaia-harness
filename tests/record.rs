//! Several projects use the same record at the same time.
mod common;
mod world;

use common::Folder;
use gaia::record::{Record, Task, Usage};
use gaia::usage::Tokens;
use std::thread;
use world::World;

/// The same writes that a run makes, as many times as asked.
fn work(folder: &Folder, repo: &str, times: u64) {
    let record = Record::open(&folder.0).unwrap();
    for issue in 1..=times {
        let mut t =
            Task { repo: repo.into(), folder: format!("/{repo}"), issue, stage: "execute".into(), ..Task::default() };
        record.add_task(&mut t).unwrap();
        let step = record.start_step(&t, 1, &format!("{repo}-{issue}"), "m", "e").unwrap();
        record.save_seconds(t.id, issue).unwrap();
        let tokens = Tokens { output: Some(issue), api_equivalent_usd: Some(1.0), ..Tokens::default() };
        record.save_usage(step, &Usage { tokens, ..Usage::default() }).unwrap();
        record.add_check(step, "true", true, 1).unwrap();
        record.end_step(step, "passed", "").unwrap();
        t.state = "done".into();
        record.save(&t).unwrap();
        // Reading in the middle of the other's writes.
        assert_eq!(record.latest(repo, issue).unwrap().unwrap().id, t.id);
    }
}

#[test]
fn two_projects_write_at_the_same_time_without_losing_or_mixing_anything() {
    let folder = Folder::new("record-two");
    thread::scope(|s| {
        for repo in ["o/one", "o/two"] {
            s.spawn(|| work(&folder, repo, 100));
        }
    });
    let record = Record::open(&folder.0).unwrap();
    for repo in ["o/one", "o/two"] {
        for issue in 1..=100 {
            let t = record.latest(repo, issue).unwrap().unwrap();
            assert_eq!((t.state.as_str(), t.folder), ("done", format!("/{repo}")));
            let (seconds, tokens, unknown) = record.total(t.id).unwrap();
            assert_eq!((seconds, tokens.output, unknown), (issue, Some(issue), 0));
        }
    }
    assert_eq!(record.tasks().unwrap().len(), 200);
    let half = record.together(|| record.ask(1, "review", "Q?", "R").and_then(|()| gaia::fail("cut")));
    assert!(half.is_err() && record.questions(1).unwrap().is_empty(), "all of them, or none");
    assert!(record.unfinished().unwrap().is_empty());
    assert!(folder.0.join("gaia.db-wal").exists(), "reading does not stop writing");
}

#[test]
fn commands_of_two_projects_share_a_new_record() {
    let (one, two) = (World::new("record-one"), World::new("record-other"));
    let gaia = |w: &World, args: &[&str]| w.command(args).env("GAIA_STATE", one.path("state")).output().unwrap();
    // None of them finds the file ready.
    thread::scope(|s| {
        for w in [&one, &two].repeat(4) {
            s.spawn(|| assert_eq!(gaia(w, &["status"]).status.code(), Some(0)));
        }
    });
    two.write("gh/name", "o/two");
    for w in [&one, &two] {
        let output = gaia(w, &["run", "7"]);
        assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    }
    thread::scope(|s| {
        for (w, text) in [(&one, "from one"), (&two, "from two")].repeat(10) {
            s.spawn(move || assert_eq!(gaia(w, &["correct", "7", text, "--why", "x"]).status.code(), Some(0)));
        }
    });
    for (w, mine, other) in [(&one, "from one", "from two"), (&two, "from two", "from one")] {
        let text = String::from_utf8(gaia(w, &["status", "7"]).stdout).unwrap();
        assert_eq!((text.matches(mine).count(), text.matches(other).count()), (10, 0), "{text}");
    }
}
