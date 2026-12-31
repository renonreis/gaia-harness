//! Several projects use the same record at the same time.
mod common;
mod world;

use common::Folder;
use gaia::record::{Check, Record, Task, Usage, Wait};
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
        record
            .add_check(step, &Check { command: "true".into(), passed: true, seconds: 1, ..Check::default() })
            .unwrap();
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

/// What this version added is taken away, which leaves the record as the version before made it.
fn as_before(db: &rusqlite::Connection) {
    db.execute_batch("DROP TABLE check_details; DROP TABLE ci_waits").unwrap();
}

#[test]
fn a_record_from_before_the_details_loses_nothing_and_still_serves_that_version() {
    let folder = Folder::new("record-details");
    let record = Record::open(&folder.0).unwrap();
    let mut t = Task { repo: "o/r".into(), issue: 7, stage: "execute".into(), ..Task::default() };
    record.add_task(&mut t).unwrap();
    (t.stage, t.pr) = ("ci".into(), Some("url".into()));
    record.save(&t).unwrap();
    let (old, back) = (record.start_step(&t, 1, "old", "m", "e"), record.start_step(&t, 2, "back", "m", "e"));
    let (old, back) = (old.unwrap(), back.unwrap());
    drop(record);
    let db = rusqlite::Connection::open(folder.0.join("gaia.db")).unwrap();
    as_before(&db);
    // How that version writes: without the names of the columns.
    let writes = |step: i64, command: &str, passed: bool| {
        db.execute("INSERT INTO checks VALUES (?1, ?2, ?3, ?4)", rusqlite::params![step, command, passed, 3]).unwrap();
    };
    let known = |command: &str, passed| Check { command: command.into(), passed, seconds: 3, ..Check::default() };
    writes(old, "one", true);
    writes(old, "two", false);

    let record = Record::open(&folder.0).unwrap();
    assert_eq!(record.history(t.id).unwrap()[0].checks, [known("one", true), known("two", false)]);
    assert_eq!(record.ci_waits(&t).unwrap(), [Wait::default()], "there was one, and nothing else is known");
    let new = record.start_step(&t, 3, "new", "m", "e").unwrap();
    let whole = Check {
        started: Some(1_800_000_000),
        exit_code: Some(101),
        failed_tests: Some(vec!["a::b".into()]),
        ..known("three", false)
    };
    record.add_check(new, &known("first", true)).unwrap();
    record.add_check(new, &whole).unwrap();
    let wait = record.start_ci_wait(t.id).unwrap();
    record.end_ci_wait(wait, 61).unwrap();

    // Back to the version before, which reads the same number of the format and writes as it always did.
    let format: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(format, 2, "an earlier version refuses any other number");
    writes(back, "four", true);
    let seconds: i64 = db.query_row("SELECT sum(seconds) FROM checks", [], |r| r.get(0)).unwrap();
    assert_eq!(seconds, 15);

    // And again to this one.
    let record = Record::open(&folder.0).unwrap();
    let checks: Vec<_> = record.history(t.id).unwrap().into_iter().map(|s| s.checks).collect();
    assert_eq!(checks[0], [known("one", true), known("two", false)]);
    assert_eq!(checks[1], [known("four", true)]);
    assert_eq!(checks[2], [known("first", true), whole]);
    let waits = record.ci_waits(&t).unwrap();
    assert!(matches!(waits[..], [Wait { started: Some(_), seconds: Some(61) }]), "{waits:?}");

    // A detail that cannot be read does not take the result with it.
    db.execute("UPDATE check_details SET started = 'x', exit_code = 'x', failed_tests = '{'", []).unwrap();
    assert_eq!(record.history(t.id).unwrap()[2].checks, [known("first", true), known("three", false)]);
}
