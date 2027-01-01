//! Several projects use the same record at the same time.
mod common;
mod world;

use common::{Folder, project};
use gaia::github::Merge;
use gaia::record::{Check, Record, Task, Usage, Wait};
use gaia::usage::Tokens;
use gaia::{Kind, keep};
use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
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
        record.end_step(step, "passed", None, "").unwrap();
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

#[test]
fn a_review_with_findings_counts_as_one_that_ended() {
    let folder = Folder::new("record-findings");
    let record = Record::open(&folder.0).unwrap();
    // `failed` is what an earlier version recorded for the same.
    for (issue, outcome) in [(1, "failed"), (2, "findings")] {
        let mut t = Task { repo: "o/r".into(), issue, stage: "review".into(), ..Task::default() };
        record.add_task(&mut t).unwrap();
        let step = |outcome: &str| {
            let step = record.start_step(&t, 1, &format!("{issue}-{outcome}"), "m", "e").unwrap();
            record.end_step(step, outcome, None, "").unwrap();
        };
        step("out of time");
        assert_eq!((record.attempts(t.id, "review").unwrap(), record.cut(&t).unwrap().len()), (0, 1));
        assert!(record.review_had_no_time(t.id).unwrap() && !record.writing_is_next(t.id).unwrap());
        step(outcome);
        let after = (record.attempts(t.id, "review").unwrap(), record.cut(&t).unwrap().len());
        assert_eq!(after, (1, 0), "{outcome}");
        assert!(!record.review_had_no_time(t.id).unwrap() && record.writing_is_next(t.id).unwrap(), "{outcome}");
    }
}

/// The copies of the record in this folder, from the oldest.
fn copies(state: &Folder) -> Vec<String> {
    let names = fs::read_dir(state.0.join("backups")).into_iter().flatten().flatten();
    let mut all: Vec<_> = names.map(|f| f.file_name().into_string().unwrap()).filter(|n| n.ends_with(".db")).collect();
    all.sort();
    all
}

/// The name of a copy made this long ago, such as `-1 day`.
fn made(ago: &str) -> String {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.query_row("SELECT strftime('gaia-%Y%m%d-%H%M%S.db', 'now', ?1)", [ago], |r| r.get(0)).unwrap()
}

/// Makes the only copy look this old.
fn age(state: &Folder, ago: &str) {
    let [only] = &copies(state)[..] else { panic!("{:?}", copies(state)) };
    let folder = state.0.join("backups");
    fs::rename(folder.join(only), folder.join(made(ago))).unwrap();
}

/// Restores the only copy with the commands of the runbook, in both languages.
fn restore(home: &Folder, state: &Folder, document: &str) {
    let text = fs::read_to_string(project().join(document)).unwrap();
    let steps = text.split("```bash\n").skip(1).map(|block| block.split("```").next().unwrap());
    let steps: Vec<_> = steps.filter(|block| block.contains("backups/")).collect();
    let [steps] = steps[..] else { panic!("one block of {document} restores a copy") };
    let steps = steps.replace("<copy>", &copies(state)[0]);
    let output = Command::new("bash").args(["-e", "-c", &steps]).env("HOME", &home.0).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn a_copy_made_while_others_write_is_restored_with_the_runbook_and_read() {
    for document in ["docs/runbook.md", "docs/runbook.pt-BR.md"] {
        let home = Folder::new(&format!("record-restore-{}", document.len()));
        let state = Folder(home.0.join(".local/state/gaia"));
        work(&state, "o/before", 3);
        let (record, writer) = (Record::open(&state.0).unwrap(), Record::open(&state.0).unwrap());
        // In the middle of a write, which is not in the copy.
        let mut half = Task { repo: "o/half".into(), issue: 1, ..Task::default() };
        writer.together(|| writer.add_task(&mut half).and_then(|()| keep::back_up(&record))).unwrap();
        assert_eq!(copies(&state).len(), 1);
        // And while another one writes without a pause, more than once.
        let over = AtomicBool::new(false);
        thread::scope(|s| {
            s.spawn(|| {
                // It has an end, so that a failure here does not wait forever.
                for n in (1..=1000).take_while(|_| !over.load(Ordering::Relaxed)) {
                    work(&state, &format!("o/{n}"), 5);
                }
            });
            let begin = std::time::Instant::now();
            while record.latest("o/1", 1).unwrap().is_none() {
                assert!(begin.elapsed().as_secs() < 30, "nobody writes");
                thread::yield_now();
            }
            let made: Vec<_> = (0..5)
                .map(|_| {
                    let copy = state.0.join("backups").join(&copies(&state)[0]);
                    let count = |db: &rusqlite::Connection| {
                        db.query_row("SELECT count(*) FROM tasks", [], |r| r.get::<_, i64>(0)).unwrap()
                    };
                    let count = count(&rusqlite::Connection::open(&copy).unwrap());
                    fs::remove_file(copy).unwrap();
                    (keep::back_up(&record).map_err(|e| e.to_string()), count)
                })
                .collect();
            over.store(true, Ordering::Relaxed);
            assert!(made.iter().all(|(result, _)| result.is_ok()), "{made:?}");
            assert_eq!(made[0].1, 3, "what was not whole yet is not in the copy");
        });
        // What comes after the copy leaves the history, and its `-wal` must not come back with the old record.
        work(&state, "o/after", 5);
        let now = record.tasks().unwrap().len();
        assert!(state.0.join("gaia.db-wal").exists());
        drop((record, writer));
        restore(&home, &state, document);

        let db = rusqlite::Connection::open(state.0.join("gaia.db")).unwrap();
        assert_eq!(db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap(), "ok");
        let restored = Record::open(&state.0).unwrap();
        for issue in 1..=3 {
            let t = restored.latest("o/before", issue).unwrap().unwrap();
            assert_eq!((t.state.as_str(), restored.total(t.id).unwrap().tokens.output), ("done", Some(issue)));
        }
        assert!(restored.latest("o/1", 1).unwrap().is_some(), "the copy was made during the writes");
        assert!(restored.latest("o/after", 1).unwrap().is_none());
        let kept =
            fs::read_dir(&state.0).unwrap().flatten().find(|f| f.file_name().to_string_lossy().contains("before"));
        let kept = Record::open(&kept.expect("the current record is kept").path()).unwrap();
        assert_eq!(kept.tasks().unwrap().len(), now, "with everything");
        let w = World::new("record-restored");
        let status = w.command(&["status"]).env("GAIA_STATE", &state.0).output().unwrap();
        let text = String::from_utf8(status.stdout).unwrap();
        assert!(status.status.success() && text.contains("done"), "{text}");
    }
}

#[test]
fn every_kind_is_read_as_it_was_written_and_an_unknown_one_is_none() {
    let folder = Folder::new("record-kinds");
    let record = Record::open(&folder.0).unwrap();
    let mut t = Task { repo: "o/r".into(), issue: 7, stage: "plan".into(), ..Task::default() };
    record.add_task(&mut t).unwrap();
    let read = || (record.latest("o/r", 7).unwrap().unwrap().kind, record.last_kind(t.id, "plan").unwrap());
    let step = record.start_step(&t, 1, "r", "m", "e").unwrap();
    assert_eq!(read(), (None, None));
    for kind in Kind::ALL {
        record.save(&Task { kind: Some(kind), ..t.clone() }).unwrap();
        record.end_step(step, "error", Some(kind), "").unwrap();
        assert_eq!(read(), (Some(kind), Some(kind)));
        assert_eq!(record.history(t.id).unwrap()[0].kind, Some(kind));
    }
    let db = rusqlite::Connection::open(&record.path).unwrap();
    db.execute_batch("UPDATE tasks SET kind = 'newer'; UPDATE steps SET kind = 'newer'").unwrap();
    assert_eq!(read(), (None, None));
}

#[test]
fn a_new_copy_comes_after_24_hours_and_the_7_newest_stay_with_what_is_of_the_person() {
    let state = Folder::new("record-backups");
    work(&state, "o/r", 3);
    let record = Record::open(&state.0).unwrap();
    let bytes = || ["gaia.db", "gaia.db-wal"].map(|name| fs::read(state.0.join(name)).unwrap());
    let before = bytes();
    keep::back_up(&record).unwrap();
    assert!(before == bytes(), "a copy does not change the record");
    let first = copies(&state);
    keep::back_up(&record).unwrap();
    assert_eq!(copies(&state), first);
    age(&state, "-1439 minutes");
    keep::back_up(&record).unwrap();
    assert_eq!(copies(&state).len(), 1, "not a day yet");
    age(&state, "-1441 minutes");
    let aged = copies(&state).pop().unwrap();
    keep::back_up(&record).unwrap();
    assert_eq!(copies(&state).len(), 2);

    let folder = state.0.join("backups");
    let good = folder.join(copies(&state).pop().unwrap());
    let mut old: Vec<_> = (2..=9).map(|days| made(&format!("-{days} days"))).collect();
    old.iter().for_each(|name| assert!(fs::copy(&good, folder.join(name)).unwrap() > 0));
    fs::remove_file(&good).unwrap();
    let mine = ["gaia-mine.db", "gaia-20200101-000000.db.old", "gaia-2020010a-000000.db", "20200101-000000.db"];
    mine.iter().for_each(|name| fs::write(folder.join(name), "mine").unwrap());
    fs::create_dir(folder.join("gaia-20200101-000000.db")).unwrap();

    // One that fails takes nothing with it.
    let all = copies(&state);
    fs::create_dir_all(folder.join("gaia-unfinished.db/x")).unwrap();
    assert!(keep::back_up(&record).unwrap_err().to_string().contains("the record could not be copied"));
    fs::remove_dir_all(folder.join("gaia-unfinished.db")).unwrap();
    assert_eq!(copies(&state), all);
    // Neither does a damaged record.
    let damaged = Folder::new("record-damaged");
    fs::write(damaged.0.join("gaia.db"), "not a record").unwrap();
    let mut broken = Record::open(&state.0).unwrap();
    broken.path = damaged.0.join("gaia.db");
    assert!(broken.copy_to(&damaged.0.join("copy")).is_err());

    // What a gaia that died in the middle left does not get in the way.
    fs::write(folder.join("gaia-unfinished.db"), "half").unwrap();
    keep::back_up(&record).unwrap();
    assert!(!folder.join("gaia-unfinished.db").exists());
    let is_mine = |name: &String| mine.contains(&name.as_str()) || name == "gaia-20200101-000000.db";
    let (kept, left): (Vec<_>, Vec<_>) = copies(&state).into_iter().partition(is_mine);
    assert_eq!((kept.len(), left.len()), (4, 7), "{left:?}");
    old.push(aged);
    old.sort();
    assert_eq!(left[..6], old[3..], "the oldest ones go");
    assert!(folder.join("gaia-20200101-000000.db.old").exists() && before == bytes());
}

#[test]
fn many_at_the_same_time_make_one_good_copy() {
    let state = Folder::new("record-backup-once");
    work(&state, "o/r", 50);
    let records: Vec<_> = (0..8).map(|_| Record::open(&state.0).unwrap()).collect();
    thread::scope(|s| {
        for record in records {
            s.spawn(move || (0..5).for_each(|_| keep::back_up(&record).unwrap()));
        }
    });
    let [only] = &copies(&state)[..] else { panic!("{:?}", copies(&state)) };
    let read = Folder::new("record-backup-read");
    fs::copy(state.0.join("backups").join(only), read.0.join("gaia.db")).unwrap();
    assert_eq!(Record::open(&read.0).unwrap().tasks().unwrap().len(), 50);

    // The same with two whole programs.
    let (one, two) = (World::new("record-backup-one"), World::new("record-backup-two"));
    two.write("gh/name", "o/two");
    let shared = one.path("state");
    let start = |w: &World| w.command(&["run", "7"]).env("GAIA_STATE", &shared).spawn().unwrap();
    for mut gaia in [start(&one), start(&two)] {
        assert_eq!(gaia.wait().unwrap().code(), Some(0));
    }
    let names = fs::read_dir(shared.join("backups")).unwrap().flatten().map(|f| f.file_name());
    assert_eq!(names.filter(|name| name != "lock").count(), 1);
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
