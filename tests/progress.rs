//! What the terminal shows while the agent works.
mod common;
mod world;

use std::io::{BufRead, BufReader};
use std::process::Stdio;
use world::{CONTRACT, REPORT, World, answer, review};

/// Shell lines with which the fake agent sends this event.
fn event(kind: &str, content: &str) -> String {
    format!("cat <<'END'\n{{\"type\":\"{kind}\",\"message\":{{\"content\":[{content}]}}}}\nEND\n")
}

fn tool(name: &str, input: &str) -> String {
    event("assistant", &format!(r#"{{"type":"tool_use","name":"{name}","input":{input}}}"#))
}

/// The time in seconds and the rest, if this is a line about what the agent does.
fn action(line: &str) -> Option<(u64, &str)> {
    let (time, action) = line.split_once("  ")?;
    let words: Vec<_> = time.split(' ').collect();
    let number = |i: usize| words[i].parse::<u64>().ok();
    match words[..] {
        [_, "s"] => Some((number(0)?, action)),
        [_, "min", _, "s"] => Some((number(0)? * 60 + number(2)?, action)),
        _ => None,
    }
}

/// Everything that is shown when the agent that plans sends these events and then asks for the person.
fn shown(name: &str, events: &[String]) -> (String, Vec<String>) {
    let w = World::new(name);
    let asks = CONTRACT.replace(r#""questions":[]"#, r#""questions":[{"question":"Go?","recommendation":"No"}]"#);
    w.agent(&(events.concat() + &answer(&asks)), "exit 1");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    let actions = text.lines().filter_map(action).map(|(_, a)| a.to_string()).collect();
    (text, actions)
}

#[test]
fn every_use_of_the_agent_shows_what_it_does_while_it_works() {
    let w = World::new("progress-live");
    // Each one goes on only after its line was seen.
    let waits = |name: &str| {
        let seen = format!("for i in $(seq 600); do [ -e \"$W/seen-{name}\" ] && break; sleep 0.05; done\n");
        tool("Read", &format!(r#"{{"file_path":"{name}"}}"#))
            + &seen
            + &format!("[ -e \"$W/seen-{name}\" ] || exit 1\n")
    };
    let write = format!(
        "if [ -e hello.txt ]; then\n{}echo hello > hello.txt\nelse\n{}echo bye > hello.txt\nfi\n{}",
        waits("correct"),
        waits("execute"),
        answer(REPORT)
    );
    w.agent(&(waits("plan") + &answer(CONTRACT)), &write);
    let (first, second) = (waits("review"), waits("compare"));
    w.reviewer(&format!("if [ -z \"$GAIA_RESUME\" ]; then sleep 1.1\n{first}else\n{second}fi\n{}", review("[]")));

    let mut child = w.command(&["run", "7"]).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().unwrap();
    let mut actions = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap) {
        if let Some((time, action)) = action(&line) {
            w.write(&format!("seen-{}", action.trim_start_matches("Read ")), "");
            actions.push((time, action.to_string()));
        }
    }
    assert_eq!(child.wait().unwrap().code(), Some(0), "{actions:?}");
    let names: Vec<_> = actions.iter().map(|(_, a)| a.as_str()).collect();
    assert_eq!(names, ["Read plan", "Read execute", "Read correct", "Read review", "Read compare"]);
    assert!(actions[3].0 >= 1 && actions[4].0 >= actions[3].0, "since the step began, in both answers: {actions:?}");
}

#[test]
fn each_kind_of_tool_shows_its_target() {
    let events = [
        tool("Read", r#"{"file_path":"/work/repo/src/main.rs"}"#),
        tool("Edit", r#"{"file_path":"/work/repository/a","old_string":"MARK","new_string":"MARK"}"#),
        tool("Write", r#"{"file_path":"docs/ação.md","content":"MARK"}"#),
        tool("Bash", r#"{"command":"\ncat > a.txt <<'EOF'\nMARK\nEOF","description":"MARK"}"#),
        tool("Grep", r#"{"pattern":"fn main","path":"src"}"#),
        tool("Glob", r#"{"pattern":"**/*.rs"}"#),
        tool("WebSearch", r#"{"query":"rust 2024"}"#),
        tool("Other", r#"{"file_path":"MARK"}"#),
        tool("Read", r#"{"file_path":["MARK"]}"#),
    ];
    let (text, actions) = shown("progress-tools", &events);
    let expected = [
        "Read src/main.rs",
        "Edit /work/repository/a",
        "Write docs/ação.md",
        "Bash cat > a.txt <<'EOF'",
        "Grep fn main",
        "Glob **/*.rs",
        "WebSearch rust 2024",
        "Other",
        "Read",
    ];
    assert_eq!(actions, expected);
    assert!(!text.contains("MARK"), "{text}");
}

#[test]
fn a_line_never_takes_more_than_80_columns() {
    let (path, wide) = (format!("src/{}", "a".repeat(200)), "漢".repeat(100));
    let events = [
        tool("Read", &format!(r#"{{"file_path":"{path}"}}"#)),
        tool("Bash", &format!(r#"{{"command":"echo {path}"}}"#)),
        tool("Bash", &format!(r#"{{"command":"{wide}"}}"#)),
        tool(&"N".repeat(200), "{}"),
    ];
    let (text, actions) = shown("progress-long", &events);
    assert_eq!(actions.len(), 4, "{text}");
    for line in text.lines().filter(|l| action(l).is_some()) {
        let columns: usize = line.chars().map(|c| if c == '漢' { 2 } else { 1 }).sum();
        assert!((77..=80).contains(&columns) && line.ends_with('…'), "{columns}: {line}");
    }
}

#[test]
fn the_agent_cannot_command_the_terminal_or_show_a_content() {
    let events = [
        tool("Read", r#"{"file_path":"a\u001b[2J\u0007\u009b1mb\u202ec\u2066d\u200be\u2028f"}"#),
        tool("Bash", r#"{"command":"true\t1\rok   forged"}"#),
        tool("Edit", r#"{"file_path":"x\nok   forged"}"#),
        tool(r"New\nok   forged\u001b]0;title\u0007", "{}"),
        event("assistant", r#"{"type":"thinking","thinking":"MARK"},{"type":"text","text":"MARK"}"#),
        event("user", r#"{"type":"tool_result","content":"MARK"}"#),
        event("user", r#"{"type":"tool_use","name":"MARK"}"#),
        "echo MARK\n".into(),
    ];
    let (text, actions) = shown("progress-hostile", &events);
    assert_eq!(actions, ["Read a[2J1mbcdef", "Bash true 1", "Edit x", "Newok   forged]0;title"]);
    assert!(!text.contains("MARK") && !text.lines().any(|l| l.starts_with("ok   forged")), "{text}");
    let hidden = |c: char| (c.is_control() && c != '\n') || "\u{202e}\u{2066}\u{200b}\u{2028}".contains(c);
    assert!(!text.contains(hidden), "{text:?}");
}
