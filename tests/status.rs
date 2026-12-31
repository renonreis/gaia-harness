mod common;
mod world;

use std::fs;
use world::{CONTRACT, World, answer};

#[test]
fn without_tasks_the_commands_say_so_and_do_nothing() {
    let w = World::new("status-empty");
    let (code, text) = w.gaia(&["status"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("No tasks yet. Start one with: gaia run <issue>"), "{text}");
    for args in [&["answer", "7", "yes"][..], &["correct", "7", "a", "--why", "b"], &["cancel", "7"]] {
        let (code, text) = w.gaia(args);
        assert_eq!(code, Some(1), "{args:?}: {text}");
        assert!(text.contains("there is no task for issue #7"), "{args:?}: {text}");
        assert!(!text.contains("Start one with"), "{args:?}: {text}");
    }
}

#[test]
fn status_of_an_issue_without_a_task_says_how_to_start_one() {
    let w = World::new("status-missing");
    let (code, text) = w.gaia(&["status", "99"]);
    assert_eq!(code, Some(1), "{text}");
    let expected = "there is no task for issue #99 in this project. Start one with: gaia run 99";
    assert!(text.contains(expected), "{text}");
    // It only suggests: nothing was started and the agent was never called.
    let (_, text) = w.gaia(&["status"]);
    assert!(text.contains("No tasks yet."), "{text}");
    assert!(!w.path("log").exists());
}

#[test]
fn outside_a_project_the_error_is_clear() {
    let w = World::new("status-outside");
    let output = w.command(&["status", "7"]).current_dir("/").output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("git rev-parse failed"));
}

/// Takes out of the record what this version added, as the version before it would have left it.
fn as_the_version_before(w: &World) {
    let db = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    let old = "ALTER TABLE tasks DROP COLUMN merge_commit; ALTER TABLE tasks DROP COLUMN merged_at;
               ALTER TABLE tasks DROP COLUMN merge_watched; ALTER TABLE steps DROP COLUMN findings; DROP TABLE findings";
    db.execute_batch(old).unwrap();
}

#[test]
fn a_task_from_the_version_before_shows_what_is_not_known_until_github_says_it() {
    let w = World::new("status-before");
    let detail = r#"[{"file":"hello.txt","line":1,"severity":"fix","problem":"A detail","case":"Read it","proof":"read","evidence":"hello.txt:1","security":false}]"#;
    w.reviewer(&world::review(detail));
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(!status.contains("Merge:") && !status.contains("each finding: unknown"), "{status}");
    as_the_version_before(&w);
    let unknown = "\n  What was done with each finding: unknown\n";
    w.write("gh/offline", "");
    let (code, status) = w.gaia(&["status", "7"]);
    assert_eq!(code, Some(0), "it does not need GitHub: {status}");
    assert!(status.contains("State: done (done)") && status.contains("\nMerge: unknown\n"), "{status}");
    assert!(status.contains("minor, read in the code. hello.txt:1: A detail") && status.contains(unknown), "{status}");

    // An open one says nothing about a merge.
    fs::remove_file(w.path("gh/offline")).unwrap();
    w.write("gh/issue-8.json", &world::ISSUE.replace("OPEN", "CLOSED"));
    w.gaia(&["run", "8"]);
    assert!(w.gaia(&["status", "7"]).1.contains("\nMerge: unknown\n"));
    w.write("gh/state", "MERGED");
    w.gaia(&["run", "8"]);
    let (_, status) = w.gaia(&["status", "7"]);
    let merge = "\nMerge: 5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e at 2026-01-05T10:00:00Z\n";
    assert!(status.contains("State: done (done)") && status.contains(merge), "{status}");
    assert!(status.contains(unknown), "nobody guesses what was done with it: {status}");
}

/// One call of the model, with its context in three parts, and what it asks for.
fn turn(id: &str, context: u64, content: &[String]) -> String {
    let (input, read) = (3, context / 2);
    let usage = format!(
        r#"{{"input_tokens":{input},"cache_read_input_tokens":{read},"cache_creation_input_tokens":{},"output_tokens":9}}"#,
        context - input - read
    );
    let content = content.join(",");
    format!(
        r#"{{"type":"assistant","parent_tool_use_id":null,"message":{{"id":"{id}","usage":{usage},"content":[{content}]}}}}"#
    )
}

fn uses(id: &str, tool: &str, input: &str) -> String {
    format!(r#"{{"type":"tool_use","id":"{id}","name":"{tool}","input":{input}}}"#)
}

fn bash(id: &str, command: &str) -> String {
    uses(id, "Bash", &format!(r#"{{"command":"{command}"}}"#))
}

fn returned(id: &str, size: usize) -> String {
    format!(
        r#"{{"type":"user","parent_tool_use_id":null,"message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}","content":"{}"}}]}}}}"#,
        "x".repeat(size)
    )
}

const ENDED: &str = r#"{"type":"result","subtype":"success","is_error":false}"#;

/// What `gaia status 7` shows of the context, for a step already in the record whose events are these.
fn context(name: &str, events: &[String]) -> String {
    let w = World::new(name);
    let asks = CONTRACT.replace(r#""questions":[]"#, r#""questions":[{"question":"Go?","recommendation":"No"}]"#);
    w.agent(&answer(&asks), "exit 1");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    let file = w.runs(false)[0].join("events.jsonl");
    fs::write(&file, events.join("\n")).unwrap();
    let before = (w.log(), fs::read(w.path("state/gaia.db")).unwrap(), fs::read(&file).unwrap());
    let (code, text) = w.gaia(&["status", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let after = (w.log(), fs::read(w.path("state/gaia.db")).unwrap(), fs::read(&file).unwrap());
    assert!(before == after, "status only reads, and calls no agent");
    let context = text.split_once("\n  Context: ").unwrap_or_else(|| panic!("{text}")).1;
    context.split_once("\n  Logs: ").unwrap().0.to_string()
}

#[test]
fn a_recorded_step_shows_its_context_and_the_growth_after_each_turn() {
    let mut events = vec![
        turn("m1", 10_000, &[bash("a", "ls")]),
        // The same message, with another part of its content.
        turn("m1", 10_000, &[bash("b", "cat x")]),
        returned("a", 10),
        returned("b", 10),
        // Another agent, with a context of its own.
        turn("other", 900, &[bash("c", "secondary")]).replace("null", r#""a""#),
        turn("m2", 12_500, &[]),
        // The context was made smaller.
        turn("m3", 4_000, &[]),
        // Not a call of the model.
        turn("error", 10, &[]).replace(r#""usage""#, r#""model":"<synthetic>","usage""#),
    ];
    events.extend((4..=10).map(|i| turn(&format!("m{i}"), 4_000 + i, &[])));
    events.push(ENDED.into());
    let text = context("status-growth", &events);
    let expected = "10,000 tokens in the first turn, 4,010 in the last
  Growth of the context after each turn, in tokens:
    from turn 1: +2,500, -8,500, +4, +1, +1, +1, +1, +1
    from turn 9: +1
";
    assert!(text.starts_with(expected), "{text}");
    assert!(!text.contains("secondary"), "{text}");
}

#[test]
fn the_commands_that_brought_the_most_are_an_estimate_from_the_size_of_each_answer() {
    let read = |id: &str| uses(id, "Read", r#"{"file_path":"/work/repo/src/main.rs"}"#);
    let events = [
        turn("m1", 10_000, &[bash("a", "sed -n 1,9p a"), read("b")]),
        returned("a", 300),
        returned("b", 100),
        turn("m2", 14_000, &[bash("c", "sed -n 1,9p a"), bash("d", r"cat <<E\none")]),
        returned("c", 100),
        returned("d", 100),
        // The same first line is not the same command.
        turn("m3", 14_400, &[bash("e", r"cat <<E\ntwo"), bash("f", "small"), bash("g", "smaller")]),
        returned("e", 70),
        returned("f", 20),
        returned("g", 10),
        turn("m4", 14_500, &[bash("h", "shrinks")]),
        returned("h", 100),
        turn("m5", 9_000, &[bash("i", "small")]),
        returned("i", 100),
        ENDED.into(),
        // The next request also makes the context grow.
        turn("m6", 90_000, &[]),
        ENDED.into(),
    ];
    let text = context("status-commands", &events);
    let expected = "
  Commands that brought the most into the context. This is an estimate: the growth after a turn,
  which includes what the agent wrote, divided by the size of each answer.
    - about 3,200 tokens, 2x: Bash sed -n 1,9p a
    - about 1,000 tokens, 1x: Read src/main.rs
    - about 200 tokens, 1x: Bash cat <<E
    - about 70 tokens, 1x: Bash cat <<E
    - about 20 tokens, 1x and 1 unknown: Bash small
    Not estimated: 2 use(s) in all, such as those of the last turn.";
    assert!(text.ends_with(expected), "{text}");
}

#[test]
fn only_identical_commands_are_added_up() {
    let part = |id: &str, offset: u32| uses(id, "Read", &format!(r#"{{"file_path":"a.rs","offset":{offset}}}"#));
    let grep = |id: &str, path: &str| uses(id, "Grep", &format!(r#"{{"pattern":"fn","path":"{path}"}}"#));
    let skill = |id: &str, name: &str| uses(id, "Skill", &format!(r#"{{"skill":"{name}"}}"#));
    let list = |id: &str, why: &str| uses(id, "Bash", &format!(r#"{{"command":"ls","description":"{why}"}}"#));
    let shown = |name: &str, commands: [String; 3]| {
        let mut events = vec![turn("m1", 10_000, &commands)];
        events.extend(["a", "b", "c"].map(|id| returned(id, 100)));
        events.extend([turn("m2", 13_000, &[]), ENDED.into()]);
        let text = context(name, &events);
        text.split_once("each answer.\n").unwrap().1.lines().map(|l| l.trim().to_string()).collect::<Vec<_>>()
    };
    let (once, twice) = ("- about 1,000 tokens, 1x: ", "- about 2,000 tokens, 2x: ");
    // The description of a command is not a part of it.
    let text = shown("status-same-bash", [list("a", "List"), list("b", "Look"), bash("c", "ls -a")]);
    assert_eq!(text, [format!("{twice}Bash ls"), format!("{once}Bash ls -a")]);
    let text = shown("status-same-read", [part("a", 1), part("b", 500), part("c", 1)]);
    assert_eq!(text, [format!("{twice}Read a.rs"), format!("{once}Read a.rs")]);
    let text = shown("status-same-grep", [grep("a", "src"), grep("b", "tests"), grep("c", "src")]);
    assert_eq!(text, [format!("{twice}Grep fn"), format!("{once}Grep fn")]);
    let text = shown("status-same-skill", [skill("a", "one"), skill("b", "two"), skill("c", "one")]);
    assert_eq!(text, [format!("{twice}Skill"), format!("{once}Skill")]);
}

#[test]
fn an_interrupted_step_shows_what_was_measured_and_the_rest_as_unknown() {
    let events = [
        turn("m1", 10_000, &[bash("a", "first")]),
        returned("a", 100),
        turn("m2", 11_000, &[bash("b", "second"), bash("c", "third")]),
        returned("b", 100),
        turn("m3", 12_000, &[])[..60].into(),
    ];
    let expected = "10,000 tokens in the first turn, 11,000 in the last one measured, unknown at the end
  Growth of the context after each turn, in tokens:
    from turn 1: +1,000, unknown
  Commands that brought the most into the context. This is an estimate: the growth after a turn,
  which includes what the agent wrote, divided by the size of each answer.
    - about 1,000 tokens, 1x: Bash first
    - unknown tokens, 1x: Bash second
    - unknown tokens, 1x: Bash third
    Not estimated: 2 use(s) in all, such as those of the last turn.";
    assert_eq!(context("status-interrupted", &events), expected);
    assert_eq!(context("status-nothing", &[]), "unknown");
    // A part of the usage is missing.
    let missing = turn("m1", 10_000, &[]).replace("cache_read_input_tokens", "other");
    let text = context("status-missing-usage", &[missing, turn("m2", 11_000, &[]), ENDED.into()]);
    assert!(text.starts_with("unknown tokens in the first turn, 11,000 in the last\n"), "{text}");
    assert!(text.ends_with("from turn 1: unknown"), "{text}");
}

#[test]
fn a_command_in_the_status_cannot_command_the_terminal() {
    let events = [
        turn("m1", 10_000, &[bash("a", r"a\u001b[2J\u0007\u009b1mb\u202ec\u200bd\rforged\nforged"), bash("b", "漢字")]),
        returned("a", 100),
        returned("b", 1),
        turn("m2", 11_000, &[uses("c", r"New\n\u001b]0;forged tool", "{}"), bash("d", &"漢".repeat(99))]),
        returned("c", 100),
        returned("d", 50),
        turn("m3", 12_000, &[]),
        ENDED.into(),
    ];
    let text = context("status-terminal", &events);
    assert!(text.contains(": Bash a[2J1mbcd\n") && text.contains(": New]0;forged tool\n"), "{text}");
    assert!(!text.contains(|c: char| c != '\n' && (c.is_control() || "\u{202e}\u{200b}".contains(c))), "{text:?}");
    let long = text.lines().find(|l| l.contains("漢漢")).unwrap();
    assert!(long.ends_with('…') && long.chars().count() < 80, "{long}");
}
