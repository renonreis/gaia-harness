mod common;
mod world;

use common::{Folder, run};
use gaia::record::{Record, Task};
use gaia::{git::Repo, keep};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;
use world::World;

#[test]
fn copies_with_and_without_the_settings_of_the_project_are_deleted_and_others_stay() {
    let folder = Folder::new("keep-settings");
    let repo = folder.0.join("repo");
    fs::create_dir_all(repo.join(".claude/hooks")).unwrap();
    let git = |args: &[&str]| assert!(run(Command::new("git").arg("-C").arg(&repo).args(args), "").status.success());
    git(&["init", "-q"]);
    for file in ["a.txt", ".claude/settings.json", ".claude/hooks/a.sh"] {
        fs::write(repo.join(file), "a").unwrap();
    }
    git(&["add", "-A"]);
    git(&["-c", "user.name=a", "-c", "user.email=a@localhost", "commit", "-qm", "a"]);
    let (project, state) = (Repo(repo.clone()), folder.0.join("state"));
    let (record, commit) = (Record::open(&state).unwrap(), project.text(&["rev-parse", "HEAD"]).unwrap());
    let place = repo.to_string_lossy().into_owned();
    let mut task = Task { folder: place, base_commit: commit.clone(), stage: "execute".into(), ..Task::default() };
    record.add_task(&mut task).unwrap();
    // What `gaia` wrote before it left them out, which is what `git archive` makes of the commit.
    let before = run(Command::new("git").arg("-C").arg(&repo).args(["archive", "--format=tar", &commit]), "").stdout;
    let now = project.archive(&commit).unwrap();
    assert_ne!(before, now);
    let copy = |i: usize| state.join(format!("runs/{i}/original.tar"));
    for i in 0..23 {
        record.start_step(&task, 1, &i.to_string(), "m", "e").unwrap();
        fs::create_dir_all(state.join(format!("runs/{i}"))).unwrap();
        fs::write(copy(i), if i == 0 { &before } else { &now }).unwrap();
    }
    fs::write(copy(2), [&now[..], b"x"].concat()).unwrap();
    assert_eq!(keep::old_copies(&state, &record, "").unwrap(), 2);
    assert_eq!([0, 1, 2, 3].map(|i| copy(i).exists()), [false, false, true, true], "one is not from Git, one is new");
}

#[test]
fn only_old_copies_that_git_can_make_again_are_deleted() {
    let folder = Folder::new("keep");
    let repo = folder.0.join("repo");
    fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| assert!(run(Command::new("git").arg("-C").arg(&repo).args(args), "").status.success());
    git(&["init", "-q"]);
    fs::write(repo.join("a.txt"), "a").unwrap();
    git(&["add", "-A"]);
    git(&["-c", "user.name=a", "-c", "user.email=a@localhost", "commit", "-qm", "a"]);

    let (project, state) = (Repo(repo.clone()), folder.0.join("state"));
    let (record, commit) = (Record::open(&state).unwrap(), project.text(&["rev-parse", "HEAD"]).unwrap());
    let place = repo.to_string_lossy().into_owned();
    let mut task = Task { folder: place, base_commit: commit.clone(), stage: "execute".into(), ..Task::default() };
    record.add_task(&mut task).unwrap();
    let copy = |i: usize| state.join(format!("runs/{i}/original.tar"));
    for i in 0..24 {
        record.start_step(&task, 1, &i.to_string(), "m", "e").unwrap();
        fs::create_dir_all(state.join(format!("runs/{i}"))).unwrap();
        fs::write(state.join(format!("runs/{i}/events.jsonl")), "log").unwrap();
        fs::write(copy(i), project.archive(&commit).unwrap()).unwrap();
    }
    fs::write(copy(1), "something that is not in Git").unwrap();

    let task = keep::lock(&state, &keep::name("", 0)).unwrap().unwrap();
    assert_eq!(keep::old_copies(&state, &record, "").unwrap(), 0, "the task is at work");
    drop(task);
    assert_eq!(keep::old_copies(&state, &record, "").unwrap(), 3);
    let left: Vec<usize> = (0..24).filter(|i| copy(*i).exists()).collect();
    assert_eq!(left, [vec![1], (4..24).collect()].concat(), "the 20 newest and the one that cannot be made again");
    assert!((0..24).all(|i| state.join(format!("runs/{i}/events.jsonl")).exists()), "logs always stay");
}

const LOGS: [&str; 5] = ["events.jsonl", "check-1.log", "install.log", "agent-errors.txt", "measure-errors.txt"];
const NOT_LOGS: [&str; 5] = ["change.diff", "unfinished.diff", "review.json", "added.txt", "request.md"];

/// Text that is not UTF-8 too, and a different one in each file.
fn text(run: &str, file: &str) -> Vec<u8> {
    [format!("{run} {file}\n").repeat(500).as_bytes(), b"\xff\x00\r\n no end of line"].concat()
}

/// A task that is over, of another project, with these runs and all their files.
fn older(w: &World, runs: usize) -> Record {
    let record = Record::open(&w.path("state")).unwrap();
    let mut t = Task { repo: "o/older".into(), issue: 1, state: "done".into(), ..Task::default() };
    record.add_task(&mut t).unwrap();
    for i in 0..runs {
        add_run(w, &record, &t, &format!("old-{i}"));
    }
    record
}

fn add_run(w: &World, record: &Record, t: &Task, run: &str) {
    let step = record.start_step(t, 1, run, "m", "e").unwrap();
    record.end_step(step, "passed", None, "").unwrap();
    let folder = w.path("state/runs").join(run);
    fs::create_dir_all(&folder).unwrap();
    for file in LOGS.iter().chain(&NOT_LOGS) {
        fs::write(folder.join(file), text(run, file)).unwrap();
    }
}

fn whole(folder: &Path, run: &str, files: &[&str]) -> bool {
    files.iter().all(|file| fs::read(folder.join(file)).is_ok_and(|now| now == text(run, file)))
}

#[test]
fn a_run_compresses_the_logs_beyond_the_20_newest_runs_and_nothing_is_lost() {
    let w = World::new("keep-compress");
    let record = older(&w, 22);
    let (code, out) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{out}");
    // The task that has just ended has the newest ones.
    let first_plain = record.runs().unwrap().len() - 20;
    assert!((1..22).contains(&first_plain));
    for i in 0..22 {
        let run = format!("old-{i}");
        let folder = w.path("state/runs").join(&run);
        assert!(whole(&folder, &run, &NOT_LOGS), "{run}: what is not a log is as it was");
        if i >= first_plain {
            assert!(whole(&folder, &run, &LOGS), "{run} is one of the 20 newest");
            assert_eq!(fs::read_dir(folder).unwrap().count(), LOGS.len() + NOT_LOGS.len());
            continue;
        }
        for file in LOGS {
            let packed = folder.join(format!("{file}.gz"));
            assert!(!folder.join(file).exists() && packed.metadata().unwrap().len() < 1000, "{run} {file}");
            let unpacked = Command::new("gzip").arg("-dc").arg(&packed).output().unwrap();
            assert!(unpacked.status.success() && unpacked.stdout == text(&run, file), "{run} {file}");
        }
        assert_eq!(fs::read_dir(folder).unwrap().count(), LOGS.len() + NOT_LOGS.len(), "nothing else is left");
    }
}

#[test]
fn the_logs_of_a_task_at_work_are_not_compressed_and_a_crash_in_the_middle_is_repaired() {
    let w = World::new("keep-compress-lock");
    let (record, state) = (older(&w, 21), w.path("state"));
    let folder = state.join("runs/old-0");
    // As if `gaia` had died before removing the original, and another time while writing.
    fs::write(folder.join("events.jsonl.gz"), "cut").unwrap();
    fs::write(folder.join("check-1.log.gz.part"), "cut").unwrap();
    let at_work = keep::lock(&state, &keep::name("o/older", 1)).unwrap().unwrap();
    keep::old_logs(&state, &record, "");
    assert!(whole(&folder, "old-0", &LOGS));
    assert_eq!(keep::read_log(&folder.join("events.jsonl")).unwrap(), text("old-0", "events.jsonl"));
    drop(at_work);
    keep::old_logs(&state, &record, "");
    for file in LOGS {
        assert!(!folder.join(file).exists() && !folder.join(format!("{file}.gz.part")).exists(), "{file}");
        assert_eq!(keep::read_log(&folder.join(file)).unwrap(), text("old-0", file));
    }
}

#[test]
fn without_a_gzip_that_works_the_logs_stay_and_the_task_goes_on() {
    for (name, gzip) in [
        ("keep-gzip-fails", Some("echo no space >&2; exit 1")),
        ("keep-gzip-lies", Some("cat > /dev/null; echo something else")),
        ("keep-gzip-missing", None),
    ] {
        let w = World::new(name);
        older(&w, 21);
        let mut command = w.command(&["run", "7"]);
        if let Some(lines) = gzip {
            w.program("gzip", lines);
        } else {
            // Every program that there is, except this one.
            fs::create_dir_all(w.path("all")).unwrap();
            let path = std::env::var_os("PATH").unwrap();
            for program in std::env::split_paths(&path).flat_map(fs::read_dir).flatten().flatten() {
                let place = w.path("all").join(program.file_name());
                if program.file_name() != "gzip" && place.symlink_metadata().is_err() {
                    symlink(program.path(), place).unwrap();
                }
            }
            command.env("PATH", format!("{}:{}", w.path("bin").display(), w.path("all").display()));
        }
        let output = run(&mut command, "");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{name}: {errors}");
        assert!(errors.contains("old log(s) could not be compressed and stay as they are: "), "{name}: {errors}");
        assert_eq!(errors.contains("could not start gzip"), gzip.is_none(), "{errors}");
        let folder = w.path("state/runs/old-0");
        assert!(whole(&folder, "old-0", &LOGS), "{name}");
        assert_eq!(fs::read_dir(folder).unwrap().count(), LOGS.len() + NOT_LOGS.len(), "{name}: nothing is left over");
        assert_eq!(Record::open(&w.path("state")).unwrap().latest("o/r", 7).unwrap().unwrap().state, "done");
    }
}

#[test]
fn clean_lists_and_only_with_yes_deletes_old_logs_of_tasks_that_are_over() {
    let w = World::new("keep-clean");
    let state = w.path("state");
    let record = Record::open(&state).unwrap();
    let db = rusqlite::Connection::open(state.join("gaia.db")).unwrap();
    let (old, new) = (Some("-3 years, -1 day"), Some("-3 years, +1 day"));
    // Issue, branch, state, and how long ago the run ended.
    let runs = [
        ("done-old", 1, "a", "done", old),
        ("cancelled-old", 2, "b", "cancelled", old),
        ("done-new", 1, "a", "done", new),
        ("cancelled-new", 2, "b", "cancelled", new),
        ("no-end", 1, "a", "done", None),
        ("running", 3, "c", "running", old),
        ("interrupted", 4, "d", "interrupted", old),
        ("waiting", 5, "e", "waiting", old),
        ("paused", 6, "f", "paused", old),
        ("failed", 7, "g", "failed", old),
        ("stopped", 8, "h", "stopped", old),
        ("at-work", 9, "i", "cancelled", old),
        // The second one is an adjustment of the first, and it is not over.
        ("adjusted", 10, "j", "done", old),
        ("adjustment", 10, "j", "waiting", old),
    ];
    for (run, issue, branch, state, ago) in runs {
        let mut t = Task { repo: "o/r".into(), issue, branch: branch.into(), state: state.into(), ..Task::default() };
        record.add_task(&mut t).unwrap();
        add_run(&w, &record, &t, run);
        let (years, days) = ago.and_then(|ago| ago.split_once(", ")).unzip();
        db.execute("UPDATE steps SET ended = datetime('now', ?2, ?3) WHERE run = ?1", (run, years, days)).unwrap();
    }
    let folder = |run: &str| state.join("runs").join(run);
    // One is already compressed.
    let events = folder("done-old").join("events.jsonl");
    assert!(Command::new("gzip").arg(&events).status().unwrap().success() && !events.exists());
    let rows = || {
        ["tasks", "steps"].map(|table| {
            let mut s = db.prepare(&format!("SELECT * FROM {table} ORDER BY id")).unwrap();
            let columns = s.column_count();
            let row = |r: &rusqlite::Row| (0..columns).map(|i| r.get(i)).collect::<rusqlite::Result<Vec<_>>>();
            s.query_map([], row).unwrap().collect::<rusqlite::Result<Vec<Vec<rusqlite::types::Value>>>>().unwrap()
        })
    };
    let files = |run: &str| fs::read_dir(folder(run)).unwrap().count();
    let (before, all) = (rows(), LOGS.len() + NOT_LOGS.len());
    let _at_work = keep::lock(&state, &keep::name("o/r", 9)).unwrap().unwrap();
    // It is about every project, so it works outside one.
    let gaia = |args: &[&str]| {
        let output = run(w.command(args).current_dir("/"), "");
        let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
        assert_eq!(output.status.code(), Some(0), "{text}");
        text
    };
    let listed = |text: &str, run: &str| text.contains(&format!("run {run}: ended "));

    let text = gaia(&["clean"]);
    for (run, ..) in runs {
        assert_eq!(listed(&text, run), ["done-old", "cancelled-old"].contains(&run), "{run}: {text}");
        assert_eq!(files(run), all, "{run}: it only lists");
    }
    assert!(text.contains("The logs of 2 run(s)") && text.contains("Nothing was deleted"), "{text}");
    assert!(text.contains("run at-work: its issue is being worked on"), "{text}");

    let text = gaia(&["clean", "--yes"]);
    assert!(text.contains("Deleted the logs of 2 run(s)"), "{text}");
    for (run, ..) in runs {
        let deleted = ["done-old", "cancelled-old"].contains(&run);
        assert_eq!(listed(&text, run), deleted, "{run}: {text}");
        assert_eq!(files(run), if deleted { NOT_LOGS.len() } else { all }, "{run}");
        assert!(whole(&folder(run), run, &NOT_LOGS) && (deleted || whole(&folder(run), run, &LOGS)), "{run}");
    }
    assert!(rows() == before, "the record stays");
    assert!(!listed(&gaia(&["clean", "--yes"]), "done-old"));
}
