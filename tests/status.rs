mod common;
mod world;

use gaia::keep;
use gaia::record::{Record, Task};
use std::fs;
use world::{CONTRACT, PASS, REPORT, World, answer, review};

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
fn events_that_were_not_all_written_are_unknown() {
    let missing = r#"{"type":"gaia","subtype":"not_written","text":"the search for keys failed, so the rest was not written here"}"#;
    let events =
        [turn("m1", 10_000, &[bash("a", "cargo test")]), returned("a", 9), missing.into(), turn("m2", 11_000, &[])];
    assert_eq!(context("status-not-written", &events), "unknown", "a part of it must not look like the whole");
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

/// The state and the kind of the task, and the outcome and the kind of its last attempt, as they are in the record.
fn recorded(w: &World) -> [String; 4] {
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    let sql = "SELECT state, coalesce(tasks.kind, ''), coalesce(outcome, ''), coalesce(steps.kind, '')
               FROM tasks LEFT JOIN steps ON steps.task = tasks.id ORDER BY tasks.id DESC, steps.id DESC LIMIT 1";
    record.query_row(sql, [], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?])).unwrap()
}

/// The line of the only task, in the list of all of them.
fn listed(w: &World) -> String {
    let (_, text) = w.gaia(&["status"]);
    text.lines().find(|line| line.starts_with("#7 ")).unwrap_or_else(|| panic!("{text}")).to_string()
}

#[test]
fn each_kind_of_stop_is_recorded_and_shown_in_the_task_and_in_the_attempt() {
    let says = |line: &str| format!("echo '{line}'; exit");
    let writes = |lines: &str| format!("{lines}\n{}", answer(REPORT));
    let (plan, write) = (answer(CONTRACT), writes("echo hello > hello.txt"));
    let asks =
        answer(&CONTRACT.replace(r#""questions":[]"#, r#""questions":[{"question":"Go?","recommendation":"No"}]"#));
    let used_up = says(r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"x"}"#);
    let refuses = says(r#"{"type":"system","subtype":"model_refusal_no_fallback"}"#);
    let changes = says(r#"{"type":"assistant","message":{"model":"claude-other"}}"#);
    let over = "touch \"$W/state/used\"; sleep 60";
    let run = |more: &[&'static str]| [&["run", "7"], more].concat();
    // The name of the case, the arguments, both agents, and what is recorded about the task and its last attempt.
    for (name, args, plan, write, expected) in [
        ("time", run(&["--minutes", "0"]), &*plan, &*write, ["waiting", "time", "out of time", "time"]),
        ("disk", run(&[]), over, &write, ["stopped", "disk", "limit", "disk"]),
        ("no-space", run(&[]), &plan, &write, ["waiting", "disk", "no space", "disk"]),
        (
            "limit",
            run(&["--lines", "49"]),
            &plan,
            &writes("seq 50 > hello.txt"),
            ["stopped", "limit", "limit", "limit"],
        ),
        ("usage", run(&[]), &used_up, &write, ["paused", "usage", "paused", "usage"]),
        (
            "gate",
            run(&["--attempts", "1"]),
            &plan,
            &writes("echo bye > hello.txt"),
            ["stopped", "gate", "failed", "gate"],
        ),
        // CI is not an attempt of the agent: the last one, which was the review, passed.
        ("ci", run(&[]), &plan, &write, ["waiting", "ci", "passed", ""]),
        ("finding", run(&[]), &plan, &write, ["waiting", "finding", "findings", "finding"]),
        ("question", run(&[]), &asks, &write, ["waiting", "question", "passed", ""]),
        ("refusal", run(&[]), &refuses, &write, ["waiting", "refusal", "refused", "refusal"]),
        ("error", run(&[]), "exit 1", &write, ["failed", "error", "error", "error"]),
        ("other", run(&[]), &changes, &write, ["waiting", "other", "waiting", "other"]),
    ] {
        let w = World::new(&format!("kind-{name}"));
        w.agent(plan, write);
        match name {
            "no-space" => w.write("state/docker-full", ""),
            "ci" => w.write("gh/checks", &PASS.replace("pass", "cancel")),
            // About security, so that it does not go back to the author.
            "finding" => w.reviewer(&review(
                r#"[{"file":"hello.txt","line":1,"severity":"blocks","problem":"It leaks","case":"Read it","proof":"read","evidence":"hello.txt:1","security":true}]"#,
            )),
            _ => (),
        }
        let (code, text) = w.gaia(&args);
        assert!(code.is_some_and(|code| code != 0), "{name}: {text}");
        assert_eq!(recorded(&w), expected, "{name}: {text}");
        let [state, kind, outcome, of_attempt] = expected;
        let line = listed(&w);
        assert_eq!(line.split_whitespace().skip(1).take(2).collect::<Vec<_>>(), [state, kind], "{name}: {line}");
        let (_, status) = w.gaia(&["status", "7"]);
        assert!(status.contains(&format!("\nKind: {kind}\nReason: ")), "{name}: {status}");
        let last = status.rsplit("\n\n").find(|part| part.contains("\n  Agent: ")).unwrap();
        assert!(last.contains(&format!(" 1: {outcome}, ")), "{name}: {status}");
        let shown = last.lines().find_map(|line| line.strip_prefix("  Kind: ")).unwrap_or_default();
        assert_eq!(shown, of_attempt, "{name}: {status}");
    }
}

#[test]
fn a_task_whose_gaia_died_is_interrupted_and_one_that_ended_has_no_kind() {
    let w = World::new("kind-died");
    w.agent("touch \"$W/writing\"; sleep 60", "");
    w.kill_while_writing(&["run", "7"]);
    let line = listed(&w);
    assert!(line.contains(" interrupted  interrupted plan "), "{line}");
    assert!(w.gaia(&["status", "7"]).1.contains("\nKind: interrupted\n"));
    w.agent(&answer(CONTRACT), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(recorded(&w), ["done", "", "passed", ""]);
    let (_, status) = w.gaia(&["status", "7"]);
    assert_eq!(status.matches("Kind: ").count(), 1, "only the attempt that was cut: {status}");
    let cut = status.split("\nplan 1: ").nth(1).unwrap();
    assert!(cut.starts_with("interrupted, ") && cut.contains("\n  Kind: interrupted\n"), "{status}");
}

#[test]
fn a_step_that_ended_keeps_the_final_numbers_of_the_agent() {
    let result = r#"{"type":"result","subtype":"success","is_error":false,"num_turns":9,"duration_ms":61000,"total_cost_usd":0.5,"usage":{"input_tokens":70,"output_tokens":800,"cache_creation_input_tokens":90,"cache_read_input_tokens":1000},"structured_output":"#;
    let result = answer(CONTRACT).replace(&answer("").lines().nth(1).unwrap().replace('}', ""), result);
    let events = [turn("m1", 100, &[]), turn("m1", 100, &[]), turn("m2", 200, &[])];
    let events = events.map(|e| format!("echo '{e}'\n")).concat();
    let shown = |name: &str, plan: &str| {
        let w = World::new(name);
        w.agent(plan, "exit 1");
        assert_ne!(w.gaia(&["run", "7"]).0, Some(0));
        let status = w.gaia(&["status", "7"]).1;
        status
            .split_once("\nplan 1: ")
            .unwrap_or_else(|| panic!("{status}"))
            .1
            .split("\n\n")
            .next()
            .unwrap()
            .to_string()
    };
    // Also when an answer is repeated after the result.
    let text = shown("status-final", &format!("{events}{result}{events}"));
    let expected = "Agent: 1 min 1 s. Checks: 0 s\n  Unknown if charged or an estimate, at API prices: US$ 0.50. Tokens: 70 in, 800 out; cache: 90 written, 1,000 read. Turns: 9\n";
    assert!(text.starts_with("passed") && text.contains(expected), "{text}");
    // Without one, only what the answers said, each one once.
    let text = shown("status-no-result", &events);
    let expected = "at API prices: unknown. Tokens: 6 in, unknown out; cache: 144 written, 150 read. Turns: 2\n";
    assert!(text.starts_with("error") && text.contains(expected), "{text}");
}

#[test]
fn a_step_that_ended_in_an_error_keeps_what_the_agent_used() {
    let used = r#""num_turns":9,"duration_ms":61000,"total_cost_usd":0.5,"usage":{"input_tokens":70,"output_tokens":800,"cache_creation_input_tokens":90,"cache_read_input_tokens":1000}"#;
    let w = World::new("status-error-result");
    let error = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"it broke","#;
    w.agent(&format!("echo '{}'\necho '{error}{used}}}'", turn("m1", 100, &[])), "exit 1");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(1));
    assert_eq!(recorded(&w), ["failed", "error", "error", "error"]);
    let status = w.gaia(&["status", "7"]).1;
    let step = status.split_once("\nplan 1: error").unwrap_or_else(|| panic!("{status}")).1;
    let expected = "Agent: 1 min 1 s. Checks: 0 s\n  Unknown if charged or an estimate, at API prices: US$ 0.50. Tokens: 70 in, 800 out; cache: 90 written, 1,000 read. Turns: 9\n";
    assert!(step.contains(expected), "what it said at the end, and not only its answers: {step}");
    assert!(step.contains("the agent failed: error_during_execution it broke"), "{step}");
}

#[test]
fn a_second_use_cut_before_its_first_answer_keeps_what_the_first_one_used() {
    let used = r#""num_turns":4,"duration_ms":61000,"usage":{"input_tokens":5,"cache_creation_input_tokens":30,"cache_read_input_tokens":400,"output_tokens":9},"total_cost_usd":0.5"#;
    let first = review("[]").replace(r#""total_cost_usd":0"#, used);
    // It is cut by a limit, and then because gaia died.
    for (name, cut) in [("limit", "touch \"$W/state/used\""), ("killed", "sleep 2.2; touch \"$W/writing\"")] {
        let w = World::new(&format!("status-second-{name}"));
        w.reviewer(&format!("if [ -n \"$GAIA_RESUME\" ]; then {cut}; sleep 60; fi\n{first}"));
        if name == "killed" {
            w.kill_while_writing(&["run", "7"]);
        } else {
            assert_eq!(w.gaia(&["run", "7"]).0, Some(3));
        }
        let status = w.gaia(&["status", "7"]).1;
        let step = status.split_once("\nreview 1: ").unwrap_or_else(|| panic!("{status}")).1;
        let expected = "at API prices: unknown. Tokens: 5 in, unknown out; cache: 30 written, 400 read. Turns: 4\n";
        assert!(step.contains("\n  Agent: 1 min ") && step.contains(expected), "{name}: {step}");
    }
}

/// Whether a line starts and ends like this, with a time and a duration that were read in between.
fn has(text: &str, start: &str, end: &str) -> bool {
    text.lines().any(|line| {
        let between = line.strip_prefix(start).and_then(|rest| rest.strip_suffix(end));
        between.and_then(|b| b.split_once(", duration ")).is_some_and(|(time, took)| {
            time.len() == 19 && time.starts_with("20") && time.matches(':').count() == 2 && took.ends_with(" s")
        })
    })
}

#[test]
fn a_run_shows_when_each_check_ran_its_exit_code_and_the_tests_that_failed() {
    let w = World::new("status-checks");
    w.write("repo/gaia.toml", "checks = [\"sh check.sh\", \"sh lint.sh\"]\n");
    let report = "running 1 test\ntest a::b ... FAILED\n\nfailures:\n\nfailures:\n    a::\\033[2Jb\\007\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    w.write(
        "repo/check.sh",
        &format!("[ \"$(cat hello.txt)\" = hello ] || {{ printf '{}'; exit 101; }}\n", report.replace('\n', "\\n")),
    );
    w.write("repo/lint.sh", "[ \"$(cat hello.txt)\" = hello ] || { echo 'not a test'; exit 3; }\n");
    w.commit("test: checks");
    let writes = format!("[ -e hello.txt ] && echo hello > hello.txt || echo no > hello.txt\n{}", answer(REPORT));
    w.agent(&answer(CONTRACT), &writes);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let (code, text) = w.gaia(&["status", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let first = text.split_once("\nexecute 1: failed").unwrap().1.split_once("\nexecute 2: passed").unwrap();
    assert!(has(first.0, "  Check sh check.sh: failed, started ", ", exit code 101"), "{text}");
    assert!(first.0.contains("exit code 101\n    Failed tests:\n    - a::b\n  Check sh lint.sh"), "{text:?}");
    assert!(has(first.0, "  Check sh lint.sh: failed, started ", ", exit code 3"), "{text}");
    assert!(first.0.contains("exit code 3\n    Failed tests: unknown\n"), "{text}");
    for check in ["check.sh", "lint.sh"] {
        let start = format!("  Check sh {check}: passed, started ");
        assert!(has(first.1, &start, ", exit code 0"), "{text}");
    }
    assert!(!first.1.contains("Failed tests"), "{text}");
    // It stays on this computer.
    assert!(!w.read("gh/body").contains("exit code"));
}

#[test]
fn each_wait_for_ci_shows_how_long_it_took_however_it_ended() {
    let failed = PASS.replace(r#""pass""#, r#""fail""#);
    let pending = PASS.replace(r#""pass""#, r#""pending""#);
    let waits = |w: &World| {
        let (code, text) = w.gaia(&["status", "7"]);
        assert_eq!(code, Some(0), "{text}");
        assert!(
            text.lines().filter(|l| l.starts_with("Wait for CI")).all(|l| !l.contains("started unknown")),
            "{text}"
        );
        text.lines()
            .filter_map(|l| l.strip_prefix("Wait for CI: ")?.rsplit_once(", duration "))
            .map(|l| l.1.into())
            .collect::<Vec<String>>()
    };
    // It fails, and passes after the correction.
    let w = World::new("status-ci-fails");
    w.write("gh/checks", &failed);
    w.write("gh/checks-next", PASS);
    let report =
        REPORT.replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"README.md","reason":"CI asked for it"}]"#);
    w.agent(
        &answer(CONTRACT),
        &format!(
            "if [ -e hello.txt ]; then echo >> README.md\n{}else echo hello > hello.txt\n{}fi\n",
            answer(&report),
            answer(REPORT)
        ),
    );
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
    let both = waits(&w);
    assert!(both.len() == 2 && both.iter().all(|t| t.ends_with(" s")), "{both:?}");

    // It does not end in time, then gaia is killed, and then it passes.
    let w = World::new("status-ci-time");
    w.write("gh/checks", &pending);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("CI did not finish in time"), "{text}");
    let first = waits(&w);
    assert!(first.len() == 1 && first[0].ends_with(" s"), "{first:?}");
    w.program(
        "gh",
        &format!(
            "[ \"$1 $2\" != 'pr checks' ] || touch '{}'\n. '{}'",
            w.path("writing").display(),
            common::project().join("tests/fake/gh").display()
        ),
    );
    w.kill_while_writing(&["run", "7"]);
    assert_eq!(waits(&w), [first[0].as_str(), "unknown"]);
    w.write("gh/checks", PASS);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let all = waits(&w);
    assert!(all.len() == 3 && all[1] == "unknown" && all[2].ends_with(" s"), "{all:?}");
}

#[test]
fn a_task_from_before_the_details_shows_them_as_unknown() {
    let w = World::new("status-old");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    record.execute_batch("DROP TABLE check_details; DROP TABLE ci_waits").unwrap();
    let (code, text) = w.gaia(&["status", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let check = text.lines().find(|l| l.starts_with("  Check sh check.sh: passed, started unknown, duration "));
    assert!(check.is_some_and(|l| l.ends_with(" s, exit code unknown")), "{text}");
    assert!(text.contains("\nWait for CI: started unknown, duration unknown\n"), "{text}");
    record.execute("UPDATE checks SET passed = 0", []).unwrap();
    let (_, text) = w.gaia(&["status", "7"]);
    assert!(text.contains("exit code unknown\n    Failed tests: unknown\n"), "{text}");
}

#[test]
fn a_check_whose_sandbox_ended_first_is_cut_and_not_failed() {
    // By a limit of disk, and by `gaia stop`.
    for (name, lines) in [("limit", "echo 3 > \"$W/state/disk\"; sleep 60"), ("stop", "touch \"$W/writing\"; sleep 60")]
    {
        let w = World::new(&format!("status-cut-{name}"));
        w.cut_checks("hello.txt", lines);
        let mut run = w.start(&["run", "7"]);
        if name == "stop" {
            let start = std::time::Instant::now();
            while !w.path("writing").exists() {
                assert!(start.elapsed().as_secs() < 60, "the check did not start");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let (code, text) = w.gaia(&["stop"]);
            assert_eq!(code, Some(0), "{text}");
        }
        assert_eq!(run.wait().unwrap().code(), Some(3));
        let (code, text) = w.gaia(&["status", "7"]);
        assert_eq!(code, Some(0), "{text}");
        assert!(has(&text, "  Check sh check.sh: cut, started ", ", exit code unknown"), "{text}");
        assert!(text.contains("exit code unknown\n    Failed tests: unknown\n"), "{text}");
        assert!(!text.contains("check.sh: failed"), "{text}");
    }
}

#[test]
fn the_details_are_the_same_with_compressed_logs_and_unknown_after_they_are_deleted() {
    let w = World::new("status-compressed");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let events = [
        turn("m1", 10_000, &[bash("a", "cargo test")]),
        returned("a", 100),
        turn("m2", 11_000, &[]),
        "not json, 漢字".into(),
        ENDED.into(),
    ];
    let runs: Vec<_> = fs::read_dir(w.path("state/runs")).unwrap().map(|e| e.unwrap().path()).collect();
    for run in &runs {
        fs::write(run.join("events.jsonl"), events.join("\n")).unwrap();
    }
    let status = || {
        let (code, text) = w.gaia(&["status", "7"]);
        assert_eq!(code, Some(0), "{text}");
        text
    };
    let before = status();
    assert!(before.contains("Command lines starting with cargo: 1x") && before.contains("Bash cargo test"), "{before}");

    // With 20 newer runs, these are old.
    let record = Record::open(&w.path("state")).unwrap();
    let mut other = Task { repo: "o/other".into(), issue: 1, ..Task::default() };
    record.add_task(&mut other).unwrap();
    for i in 0..20 {
        record.start_step(&other, 1, &format!("newer-{i}"), "m", "e").unwrap();
    }
    keep::old_logs(&w.path("state"), &record, "");
    for run in &runs {
        assert!(!run.join("events.jsonl").exists() && run.join("events.jsonl.gz").exists(), "{}", run.display());
    }
    assert_eq!(status(), before);

    for run in &runs {
        fs::remove_file(run.join("events.jsonl.gz")).unwrap();
    }
    let after = status();
    assert_eq!(after.matches("- tools: unknown\n").count(), runs.len(), "{after}");
    assert_eq!(after.matches("Context: unknown\n").count(), runs.len(), "{after}");
}

#[test]
fn each_answer_shows_if_it_allowed_images_where_ci_compares_them() {
    let decision = |what: &str| {
        format!(
            r#"{{"decision":"{what}","where":"hello.txt:1","person":true,"recommendation":"Ask","security":false}}"#
        )
    };
    let all = [decision("It is blue"), decision("It is big"), decision("It is new")].join(",");
    for (name, visual) in [("visual", "visual_checks = [\"checks\"]\n"), ("no-visual", "visual_checks = []\n")] {
        let w = World::new(&format!("status-images-{name}"));
        w.write("repo/gaia.toml", &format!("checks = [\"sh check.sh\"]\n{visual}"));
        w.commit("chore: configure the checks");
        w.git("repo", &["push", "-q", "origin", "HEAD:main"]);
        w.reviewer(&review("[]").replace(r#""decisions":[]"#, &format!(r#""decisions":[{all}]"#)));
        assert_eq!(w.gaia(&["run", "7"]).0, Some(3));
        for answer in [&["no", "--instead", "Add an image", "--images"][..], &["no", "--instead", "Small"], &["yes"]] {
            let (code, text) = w.gaia(&[&["answer", "7"], answer].concat());
            assert_eq!(code, Some(0), "{text}");
        }
        let (_, status) = w.gaia(&["status", "7"]);
        let line = "  Lets a correction after CI change images: ";
        let shown = |answer: &str, allowed: &str| status.contains(&format!("  Answer: {answer}\n{line}{allowed}\n"));
        let compares = name == "visual";
        assert_eq!(shown("no. Instead: Add an image", "yes"), compares, "{status}");
        assert_eq!(shown("no. Instead: Small", "no"), compares, "{status}");
        assert_eq!(status.matches(line).count(), if compares { 2 } else { 0 }, "not after a yes: {status}");
    }
}

#[test]
fn each_wait_for_the_person_shows_its_reason_and_if_it_goes_on() {
    let w = World::new("status-waited");
    let asks = CONTRACT.replace(r#""questions":[]"#, r#""questions":[{"question":"Go?","recommendation":"No"}]"#);
    w.agent(&answer(&asks), "exit 1");
    let waits = || {
        let (code, text) = w.gaia(&["status", "7"]);
        assert_eq!(code, Some(0), "{text}");
        text.lines().filter(|l| l.contains("for you")).map(String::from).collect::<Vec<_>>()
    };
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3));
    let open = |line: &str, reason: &str| {
        let times = line.strip_prefix(&format!("Wait for you: {reason}, started 20"));
        assert!(
            times.is_some_and(|t| t.contains(", still going on, duration until now ") && t.ends_with(" s")),
            "{line}"
        );
    };
    let ended = |line: &str, reason: &str| {
        let times = line.strip_prefix(&format!("Wait for you: {reason}, started 20"));
        assert!(times.is_some_and(|t| t.contains(", ended 20") && t.contains(", duration ")), "{line}");
    };
    let all = waits();
    assert_eq!(all.len(), 1, "{all:?}");
    open(&all[0], "question (contract)");
    // The answer ends it, before any other run.
    assert_eq!(w.gaia(&["answer", "7", "Yes"]).0, Some(0));
    ended(&waits()[0], "question (contract)");

    // CI that did not pass also waits for the person.
    w.write("gh/checks", &PASS.replace("pass", "cancel"));
    w.agent(&answer(CONTRACT), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3));
    let all = waits();
    assert_eq!(all.len(), 2, "{all:?}");
    ended(&all[0], "question (contract)");
    open(&all[1], "ci");

    // As the version before this left it.
    let db = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    db.execute_batch("DELETE FROM person_waits; UPDATE tasks SET waits_seen = NULL").unwrap();
    assert_eq!(waits(), ["Waits for you: unknown"]);
}

#[test]
fn each_step_shows_the_model_and_the_effort_that_it_used() {
    let w = World::new("status-agents");
    let config = "plan.model = \"claude-plan\"\nwrite.model = \"claude-write\"\nwrite.effort = \"low\"\nreview.effort = \"high\"\n";
    w.write("config/config.toml", config);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    // What is set later is not what those steps used.
    w.write("config/config.toml", "model = \"claude-later\"\n");
    let (_, status) = w.gaia(&["status", "7"]);
    for step in [
        "\nplan 1: passed, claude-plan medium\n",
        "\nexecute 1: passed, claude-write low\n",
        "\nreview 1: passed, claude-opus-5-6 high\n",
    ] {
        assert!(status.contains(step), "{step}{status}");
    }
    assert!(!status.contains("claude-later"), "{status}");
}
