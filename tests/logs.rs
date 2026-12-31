//! Keys with a known format do not get to the logs. Every key here is made up, and is in pieces so that this file has none.
mod common;
mod world;

use common::project;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use world::{CONTRACT, REPORT, World, answer};

const RUN: [&str; 2] = ["run", "7"];
/// Only what the search of the logs has in its program.
const OF_THE_LOGS: &str = "*'[removed: '*";
const NOT_WRITTEN: &str = "gaia: the search for keys failed, so the rest was not written here\n";

/// One of each format, by the name that the marker says.
fn keys() -> [(&'static str, String); 9] {
    let body = "Q".repeat(64);
    let line = |edge: &str| ["-----", edge, " RSA PRIVATE", " KEY-----"].concat();
    [
        ("GitHub token", ["gh", "p_", &"a1".repeat(18)].concat()),
        ("Anthropic key", ["sk-", "ant-api03-", &"b2".repeat(12)].concat()),
        ("API key", ["sk-", "proj-", &"c3".repeat(20)].concat()),
        ("AWS key", ["AK", "IA", &"D4".repeat(8)].concat()),
        ("Google key", ["AI", "za", &"e".repeat(35)].concat()),
        ("Slack token", ["xo", "xb-", &"5f".repeat(8)].concat()),
        ("Stripe key", ["sk_", "live_", &"g6".repeat(12)].concat()),
        ("private key", [&line("BEGIN"), "\n", &body, "\n", &body, "\nZZshort=\n", &line("END")].concat()),
        ("password in link", ["https:", "//someone:", "hunter-22@"].concat()),
    ]
}

/// What no log may have: each line of each key.
fn pieces() -> Vec<String> {
    keys().iter().flat_map(|(_, key)| key.lines().map(String::from).collect::<Vec<_>>()).collect()
}

fn printed() -> String {
    keys().iter().map(|(name, key)| format!("{name}: {key} and more\n")).collect()
}

fn cleaned() -> String {
    keys().iter().map(|(name, _)| format!("{name}: [removed: {name}] and more\n")).collect()
}

/// The agent uses two tools. The keys are in what they say, after a new line and next to another field.
fn events() -> String {
    let all: String = keys().iter().map(|(_, key)| format!("\n{key}\n")).collect();
    let usage =
        |read: u64| json!({"input_tokens": 0, "cache_read_input_tokens": read, "cache_creation_input_tokens": 0});
    let link = ["https:", "//host"].concat();
    let lines = [
        json!({"type": "assistant", "message": {"id": "m1", "usage": usage(1000), "content": [
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": format!("curl {}", keys()[0].1)}}]}}),
        json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "t1", "content": all}]}}),
        // As text, this looks like a link with a password that goes from one field to the next.
        json!({"a": link, "b": "someone@example.com", "c": "\u{e9} \" \\ \u{1}"}),
        json!({"type": "assistant", "message": {"id": "m2", "usage": usage(3000), "content": []}}),
    ];
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// Everything that writes to a log prints each key: the installation, the agent, a check, and both kinds of errors.
fn world(name: &str) -> World {
    let w = World::new(name);
    let dir = w.folder.0.display().to_string();
    w.write("keys", &printed());
    w.write("events", &events());
    for (file, text) in [("package.json", "{}"), ("pnpm-lock.yaml", ""), (".gitignore", "node_modules/\n")] {
        w.write(&format!("repo/{file}"), text);
    }
    w.program("pnpm", &format!("cat '{dir}/keys'"));
    w.write("repo/check.sh", &format!("cat '{dir}/keys'; test \"$(cat hello.txt)\" = hello\n"));
    w.commit("feat: packages");
    let layer = format!(
        ". '{}'\neval \"the_$(declare -f agent)\"\nagent() {{ cat '{dir}/keys' >&2; the_agent \"$@\"; }}\n\
         measure() {{ cat '{dir}/keys' >&2; return 1; }}\n",
        project().join("tests/fake/layer.sh").display()
    );
    w.write("layer.sh", &layer);
    let says = "cat \"$W/keys\" \"$W/events\"\n";
    w.agent(&format!("{says}{}", answer(CONTRACT)), &format!("{says}echo hello > hello.txt\n{}", answer(REPORT)));
    w
}

/// Until the end of the task: the same with a search that works and with one that does not.
fn run(w: &World) -> String {
    let output = common::run(w.command(&RUN).env("GAIA_LAYER", w.path("layer.sh")), "");
    let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
    assert_eq!(output.status.code(), Some(0), "{text}");
    let status = w.gaia(&["status", "7"]).1;
    assert!(status.contains("State: done (done)") && status.contains("Pull request: "), "{status}");
    status
}

/// The logs that have something, by name, after seeing that no file of any run has a key.
fn logs(w: &World) -> Vec<(String, String)> {
    let folders = fs::read_dir(w.path("state/runs")).unwrap().map(|run| run.unwrap().path());
    let files = folders.flat_map(|run| fs::read_dir(run).unwrap().map(|file| file.unwrap().path()));
    let text = |file: &PathBuf| String::from_utf8_lossy(&fs::read(file).unwrap()).into_owned();
    let all: Vec<_> = files.map(|file| (name(&file), text(&file))).collect();
    for (name, text) in &all {
        for piece in pieces() {
            assert!(!text.contains(&piece), "{name} has {piece}: {text}");
        }
    }
    let is_log = |name: &str| name == "events.jsonl" || name.ends_with(".log") || name.ends_with("-errors.txt");
    let logs: Vec<_> = all.into_iter().filter(|(name, text)| is_log(name) && !text.is_empty()).collect();
    for name in ["events.jsonl", "agent-errors.txt", "measure-errors.txt", "install.log", "check-1.log", "check-2.log"]
    {
        assert!(logs.iter().any(|log| log.0 == name), "no {name}");
    }
    logs
}

fn name(file: &Path) -> String {
    file.file_name().unwrap().to_string_lossy().into_owned()
}

/// Once, or twice when the reviewer used the agent again or the layer was started again to measure.
fn only(expected: &str, name: &str, text: &str) {
    assert!(text == expected || text == expected.repeat(2), "{name}: {text}");
}

#[test]
fn a_key_of_each_format_becomes_a_marker_in_every_log() {
    let w = world("logs-keys");
    // From before: neither changed nor deleted.
    let old = w.path("state/runs/before/check-1.log");
    w.write("state/runs/before/check-1.log", &printed());
    run(&w);
    assert_eq!(fs::read_to_string(&old).unwrap(), printed());
    fs::remove_dir_all(old.parent().unwrap()).unwrap();
    for (name, text) in logs(&w) {
        if name != "events.jsonl" {
            only(&cleaned(), &name, &text);
        }
    }
}

#[test]
fn the_events_stay_valid_and_the_status_still_reads_them() {
    let w = world("logs-events");
    let status = run(&w);
    let expected = "Bash curl [removed: GitHub token]";
    assert!(status.contains(expected) && status.contains("Command lines starting with curl: 1x"), "{status}");
    assert!(status.contains("Context: 1,000 tokens in the first turn, 3,000 in the last\n"), "{status}");
    let all: String = keys().iter().map(|(name, _)| format!("\n[removed: {name}]\n")).collect();
    let written: Vec<_> = logs(&w).into_iter().filter(|log| log.1.contains("\"m1\"")).collect();
    assert_eq!(written.len(), 2, "the one that plans and the one that writes");
    for (_, text) in written {
        let text = text.strip_prefix(&cleaned()).unwrap_or_else(|| panic!("{text}"));
        let now: Vec<Value> = text.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        let before: Vec<Value> = events().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(now[1]["message"]["content"][0]["content"], all);
        assert_eq!(now[2..4], before[2..4], "what has no key does not change");
        assert_eq!((now.len(), &now[4]["type"]), (5, &json!("result")));
    }
}

#[test]
fn a_search_that_fails_leaves_only_a_warning_and_the_task_ends_the_same() {
    let w = world("logs-broken");
    // Only the one of the logs: without the others, no task goes on.
    w.program("perl", &format!("case \"$*\" in {OF_THE_LOGS}) exit 1 ;; esac\nPATH=${{PATH#*:}} exec perl \"$@\""));
    let status = run(&w);
    for (name, text) in logs(&w) {
        if name == "events.jsonl" {
            let warning = format!("{}\n", text.lines().next().unwrap());
            let event: Value = serde_json::from_str(&warning).unwrap_or_else(|e| panic!("{e}: {text}"));
            assert_eq!(event["type"], "gaia", "{text}");
            only(&warning, &name, &text);
        } else {
            only(NOT_WRITTEN, &name, &text);
        }
    }
    assert!(status.contains("- tools: unknown\n") && status.contains("Context: unknown\n"), "{status}");
    assert!(!status.contains("starting with curl"), "{status}");
}

#[test]
fn a_search_that_fails_in_the_middle_keeps_what_was_searched_and_says_where_it_stopped() {
    let w = world("logs-middle");
    // It ends in the middle of a line.
    let part = "head -n 3 | PATH=${PATH#*:} perl \"$@\" | head -c 60";
    w.program(
        "perl",
        &format!("case \"$*\" in {OF_THE_LOGS}) {part}; exit 1 ;; esac\nPATH=${{PATH#*:}} exec perl \"$@\""),
    );
    run(&w);
    for (name, text) in logs(&w).into_iter().filter(|log| !log.0.starts_with("measure") && log.0 != "events.jsonl") {
        only(&format!("{}\n{NOT_WRITTEN}", &cleaned()[..60]), &name, &text);
    }
}
