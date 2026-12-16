//! `gaia run` and `gaia hook` as the programs that start them see them, with a
//! script in place of `claude`.

#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use gaia::git;
use serde_json::{Value, json};

/// Counts its calls next to itself, outside the repository.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
echo call >> "$(dirname "$0")/calls"
echo x >> a.txt
echo '{"type":"result","subtype":"success","total_cost_usd":0.01,"session_id":"s"}'
"#;

fn wait_for(what: &str, ready: impl Fn() -> bool) {
    let started = Instant::now();
    while !ready() {
        assert!(started.elapsed() < Duration::from_secs(20), "no {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn run_in(home: &Path, check: &str) -> Child {
    let repo = home.join("repo");
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(home.join("bin")).unwrap();
    let claude = home.join("bin/claude");
    fs::write(&claude, FAKE_CLAUDE).unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
    let config = format!("checks = [\"{check}\"]\n[agent]\nsandbox = false\n");
    fs::write(repo.join("gaia.toml"), config).unwrap();
    git::init(&repo, "base").unwrap();

    let path = std::env::var("PATH").unwrap();
    Command::new(env!("CARGO_BIN_EXE_gaia"))
        .args(["run", "Do it", "--depth", "quick"])
        .current_dir(&repo)
        .env("PATH", format!("{}:{path}", home.join("bin").display()))
        .env("GAIA_HOME", home.join("gaia-home"))
        .env_remove("GAIA_OTLP_ENDPOINT")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
fn ctrl_c_during_a_check_stops_it_and_calls_the_agent_no_more() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path().canonicalize().unwrap();
    let pid_file = home.join("check.pid");
    let check = format!("echo $$ > {}; sleep 60; false", pid_file.display());
    let mut gaia = run_in(&home, &check);
    let pid = || fs::read_to_string(&pid_file).unwrap_or_default();
    wait_for("check", || pid().ends_with('\n'));

    let signal = |args: &[&str]| {
        let sent = Command::new("kill")
            .args(args)
            .stderr(Stdio::null())
            .status();
        sent.unwrap().success()
    };
    let started = Instant::now();
    assert!(signal(&["-INT", &gaia.id().to_string()]));
    let status = gaia.wait().unwrap();

    assert!(!status.success());
    assert!(started.elapsed() < Duration::from_secs(10));
    // It is there until the system collects it.
    wait_for("end of the check", || !signal(&["-0", pid().trim()]));
    let calls = fs::read_to_string(home.join("bin/calls")).unwrap();
    assert_eq!(calls.lines().count(), 1);
}

#[test]
fn what_a_run_starts_gives_way_to_the_person_at_the_machine() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path().canonicalize().unwrap();
    let seen = home.join("nice");
    // `ps` is setuid on macOS, so no sandbox runs it, the one around Gaia's own
    // checks included. `perl` inherits the same priority and can tell it.
    let check = format!(
        "{{ ps -o nice= -p $$ || perl -e 'print getpriority(0, 0)'; }} > {}",
        seen.display()
    );
    run_in(&home, &check).wait().unwrap();
    let nice = fs::read_to_string(seen).unwrap();
    assert!(nice.trim().parse::<i32>().unwrap() >= 10, "{nice}");
}

#[test]
fn the_hook_prints_its_refusal_and_nothing_when_the_call_may_go_on() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().canonicalize().unwrap();
    let access = json!({
        "dir": dir, "git_dir": dir.join(".git"), "read": [], "secret": [], "write": [],
        "protected": ["gaia.toml"], "hosts": [], "web_search": false,
        "ownership": { "only": null, "except": ["docs/specs/**"], "also": [] },
    });
    let ask = |path: &str| {
        let mut hook = Command::new(env!("CARGO_BIN_EXE_gaia"))
            .args(["hook", &access.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let call = json!({"tool_name": "Write", "tool_input": {"file_path": path}, "cwd": dir});
        let mut stdin = hook.stdin.take().unwrap();
        stdin.write_all(call.to_string().as_bytes()).unwrap();
        drop(stdin);
        let output = hook.wait_with_output().unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!(ask("src/a.rs"), "");
    for path in ["gaia.toml", "docs/specs/0001-x.md"] {
        let refusal: Value = serde_json::from_str(&ask(path)).unwrap();
        assert_eq!(refusal["hookSpecificOutput"]["permissionDecision"], "deny");
    }
}
