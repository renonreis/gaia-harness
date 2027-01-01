//! What the terminal shows while the agent works.
mod common;
mod world;

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};
use world::{CONTRACT, PASS, REPORT, World, answer, review};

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
fn the_time_starts_again_in_each_step() {
    let w = World::new("progress-steps");
    let read = tool("Read", r#"{"file_path":"a"}"#);
    w.agent(
        &format!("sleep 3\n{read}{}", answer(CONTRACT)),
        &format!("{read}echo hello > hello.txt\n{}", answer(REPORT)),
    );
    let (start, mut seen) = (Instant::now(), vec![]);
    live(&w, "30000", |line| seen.extend(action(line).map(|(time, _)| (time, start.elapsed().as_secs_f64()))));
    let [(plan, _), (execute, since_gaia)] = seen[..] else { panic!("{seen:?}") };
    // A slow computer only makes the difference larger.
    assert!(plan >= 3 && execute as f64 + 3.0 <= since_gaia, "{seen:?}");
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

/// The time and the text of each line of `text` about something that goes on, and that starts with `what`.
fn waits<'a>(text: &'a str, what: &str) -> Vec<(u64, &'a str)> {
    text.lines().filter_map(action).filter(|(_, a)| a.starts_with(what)).collect()
}

/// Runs the task with a line of progress at each `every` ms. `see` gets each line as it comes.
fn live(w: &World, every: &str, mut see: impl FnMut(&str)) -> String {
    let mut c = w.command(&["run", "7"]);
    c.env("GAIA_PROGRESS_MS", every).env("GAIA_POLL_MS", "100").stdin(Stdio::null()).stdout(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut all = String::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap) {
        see(&line);
        all += &format!("{line}\n");
    }
    assert_eq!(child.wait().unwrap().code(), Some(0), "{all}");
    all
}

#[test]
fn a_check_has_its_name_before_it_starts_and_its_time_until_the_result() {
    let w = World::new("progress-check");
    // It goes on only after its name was seen, and then only after its time was.
    let seen = |name: &str| {
        let file = w.path(name).display().to_string();
        format!("for i in $(seq 200); do [ -e '{file}' ] && break; sleep 0.05; done; [ -e '{file}' ] || exit 1\n")
    };
    w.write("repo/check.sh", &(seen("name") + &seen("time")));
    w.commit("test: a slow check");
    let text = live(&w, "200", |line| match action(line) {
        _ if line == "run  sh check.sh" => w.write("name", ""),
        Some((1.., "Running sh check.sh")) => w.write("time", ""),
        _ => (),
    });
    let (before, check) = text.split_once("run  sh check.sh\n").unwrap();
    let (during, after) = check.split_once("ok   sh check.sh (").unwrap();
    let times = waits(during, "Running sh check.sh");
    assert!(times.is_sorted() && times[0].0 < times[times.len() - 1].0, "{text}");
    assert!([before, after].iter().all(|t| waits(t, "Running").is_empty()), "{text}");
}

#[test]
fn the_wait_for_ci_counts_the_checks_that_it_waits_for() {
    let w = World::new("progress-ci");
    let all = ["pass", "fail", "cancel", "pending", "skipping"];
    let names = all.map(|name| format!(r#"{{"context":"{name}"}}"#)).join(",");
    w.write(
        "gh/rules",
        &format!(
            r#"[{{"type":"required_status_checks","parameters":{{"required_status_checks":[{names},{{"context":"late"}}]}}}}]"#
        ),
    );
    let checks = |bucket: Option<&str>| {
        let of = |name: &str| format!(r#"{{"name":"{name}","bucket":"{}","link":""}}"#, bucket.unwrap_or(name));
        let last = if bucket.is_some() { "late" } else { "optional" };
        format!("[{},{}]", all.map(of).join(","), of("pending").replacen("pending", last, 1))
    };
    w.write("gh/checks", &checks(None));
    let expected = "Waiting for CI: 1 passed, 2 failed, 2 pending, 1 skipped";
    let text = live(&w, "100", |line| {
        if action(line).is_some_and(|(time, text)| time >= 1 && text == expected) {
            w.write("gh/checks", &checks(Some("pass")));
        }
    });
    assert!(text.contains("CI passed: 6 check(s)"), "{text}");
}

#[test]
fn the_wait_for_ci_is_over_while_the_log_of_a_failure_comes() {
    let w = World::new("progress-log");
    std::fs::copy(w.path("bin/gh"), w.path("bin/gh-fast")).unwrap();
    let slow = "[ \"$1 $2\" != 'run view' ] || sleep 1.5\nexec \"${0%/*}/gh-fast\" \"$@\"";
    w.program("gh", slow);
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    w.write("gh/checks-next", PASS);
    let fixed = REPORT.replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"fix.txt","reason":"CI"}]"#);
    let write = "[ ! -e hello.txt ] || echo fixed > fix.txt; echo hello > hello.txt";
    w.agent(&answer(CONTRACT), &format!("{write}\n{}", answer(&fixed)));
    let text = live(&w, "50", |_| ());
    let (before, after) = text.split_once("CI failed: checks\n").unwrap();
    let logs = after.split_once("== fix 1").unwrap().0;
    assert!(!waits(before, "Waiting for CI").is_empty() && waits(logs, "Waiting for CI").is_empty(), "{text}");
}

#[test]
fn preparing_a_sandbox_shows_the_time() {
    let w = World::new("progress-sandbox");
    w.write("state/slow-start", "");
    w.write("state/reviews/slow-start", "");
    // Each one that was slow got from less than a second to more.
    let slow = |text: &str| {
        let all = waits(text, "Preparing the sandbox");
        all.windows(2).filter(|two| two[0].0 == 0 && two[1].0 == 1).count()
    };
    let text = live(&w, "200", |_| ());
    let stages: Vec<_> = text.split("\n== ").map(slow).collect();
    assert_eq!(stages, [2, 3, 2], "the images and each sandbox to plan, to write, to check and to review: {text}");

    w.write("diff", "diff --git a/a b/a\nnew file mode 100644\n--- /dev/null\n+++ b/a\n@@ -0,0 +1 @@\n+a\n");
    let mut c = w.command(&["review", "--base", "HEAD", "--diff", "../diff", "--request", "README.md"]);
    c.args(["--contract", "README.md", "--report", "README.md", "--output", "../out.json"]);
    let output = common::run(c.env("GAIA_PROGRESS_MS", "200"), "");
    let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
    assert!(output.status.success() && slow(&text) == 2, "{text}");
}

/// An agent that finds the usage limit reached the first time, for this many seconds.
fn exhausted(w: &World, seconds: u64) {
    let info = r#"{\"status\":\"rejected\",\"resetsAt\":$(($(date +%s) + SECONDS_LEFT))}"#;
    let event = format!(r#"echo "{{\"type\":\"rate_limit_event\",\"rate_limit_info\":{info}}}""#);
    let event = event.replace("SECONDS_LEFT", &seconds.to_string());
    let plan = format!("[ -e \"$W/once\" ] || {{ touch \"$W/once\"; {event}; exit; }}\n{}", answer(CONTRACT));
    w.agent(&plan, &format!("echo hello > hello.txt\n{}", answer(REPORT)));
}

#[test]
fn the_wait_for_the_usage_limit_shows_the_time_and_what_is_left() {
    let w = World::new("progress-limit");
    exhausted(&w, 4);
    let text = live(&w, "300", |_| ());
    let left = |(time, text): &(u64, &str)| {
        let left = text.strip_prefix("Waiting for the usage limit to reset, ")?.strip_suffix(" s left")?;
        Some((*time, left.parse::<u64>().ok()?))
    };
    let all: Vec<_> = waits(&text, "Waiting for the usage").iter().map(|line| left(line).unwrap()).collect();
    let (first, last) = (all[0], all[all.len() - 1]);
    assert!(first.0 < last.0 && first.1 > last.1 && last.1 <= 1, "{text}");
}

#[test]
fn a_file_gets_whole_lines_and_no_more_than_one_for_each_interval() {
    let w = World::new("progress-file");
    w.write("repo/check.sh", "sleep 2.2\n");
    w.commit("test: a slow check");
    let mut c = w.command(&["run", "7"]);
    c.env("GAIA_PROGRESS_MS", "500").stdin(Stdio::null()).stdout(std::fs::File::create(w.path("out")).unwrap());
    assert!(c.status().unwrap().success());
    let text = w.read("out");
    let took = text.split_once("ok   sh check.sh (").unwrap().1.split_once(" s)").unwrap().0;
    let most = (took.parse::<usize>().unwrap() + 1) * 2;
    assert!((1..=most).contains(&waits(&text, "Running sh check.sh").len()), "{text}");
    assert!(!text.contains(|c: char| c.is_control() && c != '\n'), "{text:?}");
}

#[test]
fn a_terminal_that_takes_no_text_does_not_hold_the_end_of_a_wait() {
    let w = World::new("progress-blocked");
    exhausted(&w, 9999);
    let mut c = w.command(&["run", "7"]);
    c.env("GAIA_PROGRESS_MS", "1").env("GAIA_STOP_MS", "4000").stdin(Stdio::null()).stdout(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let start = std::time::Instant::now();
    while !w.gaia(&["status", "7"]).1.contains("State: paused") {
        assert!(start.elapsed().as_secs() < 30, "it did not pause");
    }
    // Nobody reads the lines, so what holds them gets full.
    std::thread::sleep(std::time::Duration::from_secs(4));
    let (_, text) = w.gaia(&["stop"]);
    child.wait().unwrap();
    assert!(w.gaia(&["status", "7"]).1.contains("Reason: stopped by"), "{text}");
}

/// A task that says more than what fits in an output that nobody reads, in the same place as its errors.
fn talks(w: &World, lines: usize) -> (Child, std::io::PipeReader) {
    let event = tool("Read", &format!(r#"{{"file_path":"NUMBER {}"}}"#, "a".repeat(60)));
    let event = event.lines().nth(1).unwrap().replace("NUMBER", "'$i'");
    let many = format!("for i in $(seq {lines}); do echo '{event}'; done\n");
    w.agent(&(many + &answer(CONTRACT)), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (output, input) = std::io::pipe().unwrap();
    let mut c = w.command(&["run", "7"]);
    c.stdin(Stdio::null()).stdout(input.try_clone().unwrap()).stderr(input);
    (c.spawn().unwrap(), output)
}

#[test]
fn a_task_whose_output_nobody_reads_gets_to_the_pull_request_and_ends() {
    let w = World::new("progress-unread");
    let (mut child, mut output) = talks(&w, 3000);
    let start = Instant::now();
    let code = loop {
        match child.try_wait().unwrap() {
            Some(status) => break status.code(),
            None if start.elapsed().as_secs() > 60 => {
                child.kill().unwrap();
                panic!("it did not end");
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    assert!(code == Some(0) && w.path("gh/pr").exists());
    let mut text = String::new();
    output.read_to_string(&mut text).unwrap();
    assert!(text.contains("Read 1 a") && !text.contains("Read 3000 a"), "the output was never full");
}

#[test]
fn who_reads_slowly_gets_every_line() {
    let w = World::new("progress-slow");
    let (mut child, mut output) = talks(&w, 6000);
    let (mut text, mut piece) = (vec![], vec![0; 32768]);
    // More than what it waits for when nobody reads, in all, but never at once.
    loop {
        match output.read(&mut piece).unwrap() {
            0 => break,
            many => text.extend(&piece[..many]),
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    assert_eq!(child.wait().unwrap().code(), Some(0));
    let text = String::from_utf8(text).unwrap();
    let numbers = text.lines().filter_map(|l| l.split_once("Read ")?.1.split(' ').next()?.parse::<usize>().ok());
    assert!(numbers.eq(1..=6000), "a line is missing or out of its place");
    assert!(text.contains("is ready to review") && text.contains("\nTotal: "), "the end is missing");
}
