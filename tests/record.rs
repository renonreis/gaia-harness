//! Several projects use the same record at the same time.
mod common;
mod world;

use common::Folder;
use gaia::github::Merge;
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
            let total = record.total(t.id).unwrap();
            assert_eq!((total.seconds, total.tokens.output, total.unknown), (issue, Some(issue), 0));
        }
    }
    assert_eq!(record.tasks().unwrap().len(), 200);
    let half = record.together(|| record.ask(1, "review", "Q?", "R").and_then(|()| gaia::fail("cut")));
    assert!(half.is_err() && record.questions(1).unwrap().is_empty(), "all of them, or none");
    assert!(record.unfinished().unwrap().is_empty());
    assert!(folder.0.join("gaia.db-wal").exists(), "reading does not stop writing");
}

#[test]
fn a_record_from_the_version_before_keeps_everything_and_its_format() {
    let folder = Folder::new("record-before");
    work(&folder, "o/r", 3);
    let db = rusqlite::Connection::open(folder.0.join("gaia.db")).unwrap();
    db.execute_batch(
        "ALTER TABLE tasks DROP COLUMN merge_commit; ALTER TABLE tasks DROP COLUMN merged_at;
         ALTER TABLE tasks DROP COLUMN merge_watched; ALTER TABLE steps DROP COLUMN findings; DROP TABLE findings;
         UPDATE tasks SET pr = 'url-' || issue",
    )
    .unwrap();
    let record = Record::open(&folder.0).unwrap();
    let tasks = record.tasks().unwrap();
    assert_eq!(tasks.len(), 3);
    assert!(tasks.iter().all(|t| t.state == "done" && t.merge.is_none() && !t.merge_watched), "{tasks:?}");
    assert_eq!(record.findings("o/r-1").unwrap(), None, "not known, which is not the same as none");
    assert_eq!(record.total(tasks[0].id).unwrap().tokens.output, Some(3));
    let format: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(format, 2, "an earlier version refuses any other number");

    // A commit that GitHub did not say yet is not lost when it does, nor taken out when it does not.
    let merge = |commit: Option<&str>| Merge { commit: commit.map(String::from), at: "2026-01-05T10:00:00Z".into() };
    for (said, kept) in [(None, None), (Some("abc"), Some("abc")), (None, Some("abc"))] {
        record.save_merge("url-2", &merge(said)).unwrap();
        // Everything else that is saved leaves it there.
        record.save(&record.latest("o/r", 1).unwrap().unwrap()).unwrap();
        record.save(&Task { merge: None, ..record.latest("o/r", 2).unwrap().unwrap() }).unwrap();
        assert_eq!(record.latest("o/r", 2).unwrap().unwrap().merge, Some(merge(kept)));
        assert_eq!(record.latest("o/r", 1).unwrap().unwrap().merge, None, "only of its pull request");
    }

    // The version before writes a new task without the new columns, as after a rollback.
    db.execute(
        "INSERT INTO tasks (repo, issue, title, request, state, stage, folder, base, base_commit, branch)
         VALUES ('o/r', 9, '', '', 'done', 'done', '', '', '', '')",
        [],
    )
    .unwrap();
    assert!(!record.latest("o/r", 9).unwrap().unwrap().merge_watched);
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
