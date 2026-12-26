mod common;
mod world;

use std::time::{Duration, Instant};
use world::{CONTRACT, ISSUE, REPORT, World, answer};

#[test]
fn a_change_over_the_limit_stops_without_leaving_anything_behind() {
    let w = World::new("run-lines");
    w.agent(&answer(CONTRACT), &format!("seq 50 > hello.txt\n{}", answer(REPORT)));
    w.write("config/config.toml", "limits.lines = 500\n");
    let (code, text) = w.gaia(&["run", "7", "--lines", "49"]);
    assert_eq!(code, Some(4), "{text}");
    assert!(text.contains("50 lines and the limit is 49"), "{text}");
    assert_eq!((w.sandboxes(), w.worktrees(), w.branches().as_str()), (0, 0, "main"));
    assert!(w.gaia(&["status", "7"]).1.contains("State: stopped"));
}

#[test]
fn the_time_limit_ends_an_agent_that_does_not_stop() {
    let w = World::new("run-time");
    w.agent("sleep 60", "");
    let start = Instant::now();
    let (code, text) = w.gaia(&["run", "7", "--minutes", "0"]);
    assert_eq!(code, Some(4), "{text}");
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
    assert_eq!((w.sandboxes(), w.worktrees()), (0, 0));
}

#[test]
fn an_issue_changed_after_the_approval_does_not_run() {
    let w = World::new("run-edited");
    w.write("gh/issue.json", &ISSUE.replace(r#""lastEditedAt":null"#, r#""lastEditedAt":"2026-01-03T00:00:00Z""#));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(!w.path("log").exists());
}

#[test]
fn a_replaced_sandbox_never_gets_the_real_agent() {
    let w = World::new("run-layer");
    let output = w.command(&["run", "7"]).env_remove("GAIA_FAKE_AGENT").output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("only works together with GAIA_FAKE_AGENT"));
}
