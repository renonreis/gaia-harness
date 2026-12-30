//! More than one `gaia` at the same time.
mod common;
mod world;

use std::fs::{self, File};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};
use world::{CONTRACT, REPORT, World, answer};

/// Waits until this many attempts are writing.
fn writing(w: &World, many: usize) {
    let start = Instant::now();
    while fs::read_to_string(w.path("log")).unwrap_or_default().matches("execute").count() < many {
        assert!(start.elapsed().as_secs() < 30, "the agent did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn kill(mut child: Child) {
    child.kill().unwrap();
    child.wait().unwrap();
}

fn state(w: &World, issue: &str) -> String {
    w.gaia(&["status", issue])
        .1
        .lines()
        .find(|l| l.starts_with("State: "))
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .to_string()
}

#[test]
fn a_task_does_not_touch_the_one_next_to_it_and_cleans_up_after_it_dies() {
    let w = World::new("two");
    let write = format!("mkdir \"$W/first\" 2>/dev/null && sleep 60\necho hello > hello.txt\n{}", answer(REPORT));
    w.agent(&answer(CONTRACT), &write);
    let first = w.start(&["run", "8"]);
    writing(&w, 1);
    let left = |run: &str| w.path(&format!("state/runs/{run}/unfinished"));
    let active = w.runs(false).pop().unwrap().file_name().unwrap().to_string_lossy().into_owned();
    fs::create_dir_all(left(&active)).unwrap();
    fs::create_dir_all(left("of-no-task")).unwrap();

    let (code, text) = w.gaia(&["run", "8"]);
    assert!(code == Some(1) && text.contains("issue #8 is already being worked on"), "{text}");
    let (code, text) = w.gaia(&["cancel", "8", "--force"]);
    assert!(code == Some(1) && text.contains("issue #8 is being worked on"), "{text}");
    w.write("state/no-room", "");
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(1) && text.contains("does not fit now") && text.contains("9 MB are missing"), "{text}");
    assert_eq!(w.log(), "plan execute", "nothing was spent");
    fs::remove_file(w.path("state/no-room")).unwrap();

    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute plan execute"), "{text}");
    assert!(!text.contains("was interrupted"), "{text}");
    assert!(w.sandboxes() > 0 && left(&active).exists() && !left("of-no-task").exists());
    assert_eq!((state(&w, "8").as_str(), state(&w, "7").as_str()), ("running", "done"));

    kill(first);
    assert_eq!(state(&w, "8"), "interrupted");
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(0) && text.contains(&format!("interrupted during run {active}")), "{text}");
    assert!(w.sandboxes() == 0 && !left(&active).exists());
    assert_eq!(w.gaia(&["cancel", "8"]).0, Some(0));
}

#[test]
fn a_task_that_is_being_cleaned_up_is_not_shown_as_at_work_and_can_go_on() {
    let w = World::new("cleaning");
    let write = format!("mkdir \"$W/first\" 2>/dev/null && sleep 60\necho hello > hello.txt\n{}", answer(REPORT));
    w.agent(&answer(CONTRACT), &write);
    let first = w.start(&["run", "8"]);
    writing(&w, 1);
    kill(first);
    // The next one takes 5 seconds to remove each sandbox of the dead one.
    w.write("state/slow-destroy", "");
    let other = w.start(&["run", "7"]);
    let start = Instant::now();
    while !w.path("writing").exists() {
        assert!(start.elapsed().as_secs() < 30, "the cleanup did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(state(&w, "8"), "interrupted");
    // It dies before the end of the cleanup, so who was waiting for it does the cleanup.
    let waiting = w.command(&["run", "8"]).stderr(Stdio::piped()).spawn().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    kill(other);
    fs::remove_file(w.path("state/slow-destroy")).unwrap();
    let o = waiting.wait_with_output().unwrap();
    let text = String::from_utf8(o.stderr).unwrap();
    assert!(o.status.success() && text.contains("waiting for another gaia that is cleaning up"), "{text}");
    assert!(text.contains("gaia was interrupted during run") && w.sandboxes() == 0, "{text}");
}

#[test]
fn the_worktree_of_a_merged_pull_request_waits_for_who_is_working_on_its_issue() {
    let w = World::new("merged-lock");
    for issue in ["7", "9"] {
        assert_eq!(w.gaia(&["run", issue]).0, Some(0));
    }
    w.write("gh/state", "MERGED");
    // Who does not let go of the clone is waited for once, not once for each worktree.
    let clone = File::create(w.path("repo/.git/gaia-lock")).unwrap();
    clone.lock().unwrap();
    let o = common::run(w.command(&["run", "8"]).env("GAIA_CLONE_MS", "1500"), "");
    let text = String::from_utf8(o.stderr).unwrap();
    assert_eq!((text.matches("stays: another gaia").count(), text.matches("gaia: waiting").count()), (2, 1), "{text}");
    drop(clone);

    let lock = File::open(w.path("state/locks/o-r-7")).unwrap();
    lock.lock().unwrap();
    w.gaia(&["run", "8"]);
    assert!(w.path("state/worktrees/o-r-7").exists());
    assert!(!w.path("state/worktrees/o-r-9").exists());
    lock.unlock().unwrap();
    w.gaia(&["run", "8"]);
    assert!(!w.path("state/worktrees/o-r-7").exists());
}

#[test]
fn a_review_of_files_next_to_a_task_needs_room_and_is_only_one() {
    let w = World::new("review-room");
    w.agent(&answer(CONTRACT), "sleep 60");
    let task = w.start(&["run", "7"]);
    writing(&w, 1);
    let change = w.path("change.diff").display().to_string();
    w.write("change.diff", "text");
    let files = ["--base", "HEAD", "--diff", &change, "--request", &change, "--contract", &change, "--report", &change];
    let review =
        |out: &str| w.gaia(&[&["review", "--output", &w.path(out).display().to_string()], &files[..]].concat());
    w.write("state/no-room", "");
    let (code, text) = review("1.json");
    assert!(code == Some(1) && text.contains("9 MB are missing"), "{text}");
    fs::remove_file(w.path("state/no-room")).unwrap();
    let lock = File::create(w.path("state/locks/review")).unwrap();
    lock.lock().unwrap();
    let (code, text) = review("2.json");
    assert!(code == Some(1) && text.contains("another review of files is at work"), "{text}");
    assert_eq!(w.reviews(), 0);
    kill(task);
}

#[test]
fn there_are_two_places_and_the_third_spends_nothing() {
    let w = World::new("three");
    w.agent(&answer(CONTRACT), "sleep 60");
    let both = [w.start(&["run", "7"]), w.start(&["run", "8"])];
    writing(&w, 2);
    let (log, before) = (w.log(), w.read("state/created"));
    let change = w.path("change.diff").display().to_string();
    w.write("change.diff", "text");
    let files = ["--base", "HEAD", "--diff", &change, "--request", &change, "--contract", &change, "--report", &change];
    let out = w.path("out.json").display().to_string();
    let review = [&["review", "--output", &out], &files[..]].concat();
    for args in [&["run", "9"][..], &review] {
        let (code, text) = w.gaia(args);
        assert!(code == Some(1) && text.contains("2 are already at work; see `gaia status`"), "{text}");
    }
    assert_eq!((w.log(), w.read("state/created")), (log, before));
    let alone = File::open(w.path("state/lock")).unwrap();
    assert!(alone.try_lock().is_err(), "an earlier version, which needs this file alone, does not start");
    both.into_iter().for_each(kill);
    // A program that one of them was just starting may still hold it for an instant.
    let start = Instant::now();
    while alone.try_lock().is_err() {
        assert!(start.elapsed().as_secs() < 5, "the lock outlived its process");
        std::thread::sleep(Duration::from_millis(20));
    }
    for args in [&["run", "9"][..], &["cancel", "8"]] {
        let (code, text) = w.gaia(args);
        assert!(code == Some(1) && text.contains("an earlier version of gaia is at work"), "{text}");
    }
    drop(alone);

    w.write("state/locks/place-0", "gaia 9.9.9");
    let other = File::open(w.path("state/locks/place-0")).unwrap();
    other.lock().unwrap();
    let (code, text) = w.gaia(&["run", "9"]);
    assert!(code == Some(1) && text.contains("another version of gaia is at work, gaia 9.9.9"), "{text}");
}

#[test]
fn a_second_task_is_told_the_memory_that_the_first_one_started_with() {
    let w = World::new("room-first");
    w.agent(&answer(CONTRACT), "sleep 60");
    w.write("config/config.toml", "memory = \"10g\"\n");
    let first = w.start(&["run", "7"]);
    writing(&w, 1);
    w.write("config/config.toml", "memory = \"2g\"\n");
    w.write("state/no-room", "");
    let (code, text) = w.gaia(&["run", "8"]);
    assert!(code == Some(1) && text.contains("does not fit now"), "{text}");
    assert_eq!(w.read("state/sizes").lines().last(), Some("fits 2g next to 10g"));
    kill(first);
}
