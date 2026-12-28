mod common;
mod world;

use std::fs;
use world::{CONTRACT, PASS, REPORT, World, answer, review};

const ALONE: &str = r#"{"findings":[{"file":"hello.txt","line":1,"severity":"blocks","problem":"It says bye","case":"Read it","proof":"ran","evidence":"cat hello.txt: bye","security":false}],"decisions":[],"undeclared":[],"false_claims":[],"withdrawn":[]}"#;
const COMPARED: &str = r#"{"findings":[],"decisions":[],"undeclared":[],"false_claims":[{"claim":"It says hello","evidence":"It says bye","security":false}],"withdrawn":[]}"#;
const START: &str = "echo '{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s-1\"}'\n";
const ARGS: [&str; 15] = [
    "review",
    "--base",
    "HEAD",
    "--diff",
    "../in/diff",
    "--request",
    "../in/request",
    "--contract",
    "../in/contract",
    "--answers",
    "../in/answers",
    "--report",
    "../in/report",
    "--output",
    "../out.json",
];

fn output(w: &World) -> serde_json::Value {
    serde_json::from_str(&w.read("out.json")).unwrap()
}

/// A change in files, which hides itself from comparisons, and a reviewer that answers with these.
fn world(name: &str, first: &str, second: &str) -> World {
    let w = World::new(name);
    for (file, text) in [
        ("hello.txt", "bye\n"),
        (".gitattributes", "*.txt -diff\n"),
        ("app/pnpm-lock.yaml", "generated\n"),
        ("image.png", "\0binary"),
    ] {
        w.write(&format!("repo/{file}"), text);
    }
    w.git("repo", &["add", "-A"]);
    w.write("in/diff", &format!("{}\n\n", w.git("repo", &["diff", "--cached", "--binary"])));
    w.git("repo", &["reset", "-q", "--hard"]);
    w.write("in/request", "The request.");
    w.write("in/contract", "The contract.");
    w.write("in/answers", "The answers.");
    w.write("in/report", "The author says it says hello.");
    // It cannot reach GitHub.
    w.program("gh", "touch \"$(dirname \"$0\")/called\"; exit 1");
    let dir = w.folder.0.display();
    w.write(
        "agent.sh",
        &format!(
            "W='{dir}'\ngrep -q '^# Review' ../instructions.md || exit 1\necho \"${{GAIA_RESUME:-new}}\" >> \"$W/log\"\n\
             if [ -z \"$GAIA_RESUME\" ]; then\n{first}\nelse\n{second}\nfi\n"
        ),
    );
    w
}

#[test]
fn the_reviewer_answers_before_it_sees_what_the_author_says() {
    let spoil =
        "[ \"$(cat hello.txt)\" = bye ] && [ ! -e ../seen ] || exit 1\ntouch ../seen; echo spoiled > hello.txt\n";
    let w = world(
        "review-blind",
        &format!("{spoil}{START}{}", answer(ALONE)),
        // Claude Code reports the cost of the whole session.
        &format!("[ -e ../seen ] || exit 1\n{START}{}", answer(COMPARED).replace("0.5", "0.75")),
    );
    let (code, text) = w.gaia(&ARGS);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("1 finding(s), 1 blocking"), "{text}");
    let all = output(&w);
    assert_eq!(all["blocking"], serde_json::json!([1]));
    assert_eq!(all["review"]["findings"][0]["problem"], "It says bye", "the first answer is kept");
    assert_eq!(all["review"]["false_claims"][0]["claim"], "It says hello");
    let cost = |i: usize| all["uses"][i]["tokens"]["api_equivalent_usd"].as_f64().unwrap();
    assert_eq!((cost(0), cost(1)), (0.5, 0.25), "each one alone");
    assert_eq!(w.log(), "new s-1", "the same session");

    let logs = std::path::Path::new(all["logs"].as_str().unwrap());
    let read = |name: &str| fs::read_to_string(logs.join(name)).unwrap();
    let first = read("request.md");
    for part in
        ["The request.", "The contract.", "The answers.", "+bye", "Binary files /dev/null and b/image.png differ"]
    {
        assert!(first.contains(part), "{part}\n{first}");
    }
    assert!(!first.contains("The author says") && !first.contains("generated"), "{first}");
    assert!(read("request-2.md").contains("The author says it says hello."));
    assert_eq!(read("events.jsonl").matches("\"result\"").count(), 2, "the log has both");

    assert_eq!((w.sandboxes(), w.git("repo", &["status", "--short"]).as_str()), (0, ""), "what it changed is gone");
    assert!(!logs.join("original.tar").exists() && !w.path("bin/called").exists() && all["seconds"].is_u64());
    assert!(!w.path("state/gaia.db").exists(), "the record of the tasks is not even opened");
    assert!(w.gaia(&ARGS).1.contains("File exists") && w.log() == "new s-1", "a result is never replaced");
}

#[test]
fn a_review_that_cannot_be_trusted_is_an_error() {
    let wrong = START.to_string() + &answer(r#"{"findings":[]}"#);
    let unnamed = answer(ALONE);
    for (i, (first, why)) in
        [(wrong, "not in the expected format"), (unnamed, "no name to continue it")].iter().enumerate()
    {
        let w = world(&format!("review-wrong-{i}"), first, &answer(COMPARED));
        let (code, text) = w.gaia(&ARGS);
        assert_eq!((code, w.log().as_str(), w.sandboxes()), (Some(1), "new", 0), "{text}");
        assert!(text.contains(why), "{text}");
        let all = output(&w);
        assert!(all["error"].as_str().unwrap().contains(why) && all["uses"][0].is_object(), "{all}");
    }
    let w = world("review-cut", &format!("{START}{}", answer(ALONE)), &answer(COMPARED));
    w.write("in/diff", w.read("in/diff").trim_end());
    let (code, text) = w.gaia(&ARGS);
    assert_eq!((code, w.path("log").exists()), (Some(1), false), "the reviewer would see only a part of it: {text}");
    assert!(text.contains("could not be applied"), "{text}");
}

#[test]
fn a_folder_of_any_kind_of_project_can_be_the_base() {
    let look = "ls > \"$W/files\"; git log --format=%s >> \"$W/files\"\n";
    let w = world("review-folder", &format!("{look}{START}{}", answer(ALONE)), &answer(COMPARED));
    w.write("before/package.json", "{}");
    w.write("before/gaia.toml", "checks = [\"true\"]\n");
    w.write("before/.gitignore", "secret\n");
    w.write("before/secret", "x");
    let mut args = ARGS;
    args[2] = "../before";
    let (code, text) = w.gaia(&args);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(w.read("files"), "app\ngaia.toml\nhello.txt\nimage.png\npackage.json\nbase\n");
    assert_eq!(w.read("state/reviews/created"), "review web\n", "the files choose the sandbox");
    assert!(!w.path("before/.git").exists());
}

const RUN: [&str; 2] = ["run", "7"];
const SERIOUS: &str = r#"[{"file":"hello.txt","line":1,"severity":"blocks","problem":"It leaks a name","case":"Read it","proof":"ran","evidence":"cat hello.txt","security":false}]"#;

#[test]
fn a_serious_and_proved_finding_stops_the_task_before_the_push() {
    let w = World::new("stage-blocks");
    w.write("config/config.toml", &format!("notify = [\"{}\"]\n", w.path("bin/notice").display()));
    w.program("notice", "echo \"$*\" >> \"$(dirname \"$0\")/../notices\"");
    w.reviewer(&review(SERIOUS));
    for _ in 0..2 {
        let (code, text) = w.gaia(&RUN);
        assert_eq!(code, Some(3), "{text}");
        assert!(text.contains("nothing was sent.\n1. hello.txt:1: It leaks a name"), "{text}");
        assert!(text.contains("start over with: gaia run 7 --restart"), "{text}");
        assert_eq!((w.branches().as_str(), w.path("gh/pr").exists(), w.sandboxes()), ("main", false, 0));
    }
    assert_eq!((w.log().as_str(), w.reviews()), ("plan execute", 1), "the same content is not reviewed again");
    let (_, status) = w.gaia(&["status", "7"]);
    for part in
        ["State: waiting (review)", "review 1: failed", "1. SERIOUS, seen running. hello.txt:1", "cat hello.txt"]
    {
        assert!(status.contains(part), "{part}\n{status}");
    }

    // What is about security only shows up on this terminal.
    w.reviewer(&review(&SERIOUS.replace("false", "true")));
    let (code, text) = w.gaia(&["run", "7", "--restart"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("SECURITY. hello.txt:1: It leaks a name"), "{text}");
    let notices = w.read("notices");
    let last = &notices[notices.rfind("Issue #7").unwrap()..];
    assert!(last.contains("1. a security problem") && !last.contains("leaks"), "{last}");
}

/// The way out has to keep the pull request: it is tried, and not only read.
fn asks_again(w: &World, args: &[&str], what: &str) {
    let (code, text) = w.gaia(args);
    assert_eq!(code, Some(3), "{text}");
    for part in ["new content was not sent. The pull request stays open: https://github.com/o/r/pull/9", what] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert!(text.contains("gaia correct 7 \"...\" --why \"...\" --apply") && !text.contains("--restart"), "{text}");
    let commits = || w.git("origin.git", &["log", "--format=%s", "main..gaia/7-say-hello"]).lines().count();
    assert_eq!(commits(), 1, "only the first version");
    w.reviewer(&review("[]"));
    let (code, text) = w.gaia(&["correct", "7", "Say it better", "--why", "it was wrong", "--apply"]);
    assert_eq!((code, commits(), w.branches().lines().count()), (Some(0), 2, 2), "{text}");
}

#[test]
fn with_a_pull_request_open_a_stopped_review_does_not_ask_to_start_over() {
    let w = World::new("stage-adjust");
    assert_eq!(w.gaia(&RUN).0, Some(0));
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["bye.txt"]"#);
    w.agent(&answer(&contract), &format!("echo bye > bye.txt\n{}", answer(REPORT)));
    w.reviewer(&review(SERIOUS));
    asks_again(&w, &["correct", "7", "Say bye", "--why", "polite", "--apply"], "ask for the adjustment again");

    let w = World::new("stage-ci-fix");
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    w.write("gh/checks-next", PASS);
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","fix.txt"]"#);
    w.agent(
        &answer(&contract),
        &format!("[ ! -e hello.txt ] || echo x > fix.txt; echo hello > hello.txt\n{}", answer(REPORT)),
    );
    // The first version passes the review, and the fix does not.
    w.reviewer(&format!("if [ -e fix.txt ]; then\n{}else\n{}fi", review(SERIOUS), review("[]")));
    asks_again(&w, &RUN, "ask for the fix of what failed in CI");
}

#[test]
fn a_doubt_is_shown_and_does_not_stop_the_task() {
    let w = World::new("stage-doubt");
    // The tokens and the time are of each answer; the cost of the second one has the first in it.
    let used = |usd: &str| {
        let usage =
            r#""duration_ms":61000,"usage":{"input_tokens":3,"output_tokens":700,"cache_read_input_tokens":40}"#;
        let doubt = review(&SERIOUS.replace("\"ran\"", "\"doubt\""));
        doubt.replace("\"total_cost_usd\":0", &format!("\"total_cost_usd\":{usd},{usage}"))
    };
    w.reviewer(&format!("if [ -z \"$GAIA_RESUME\" ]; then\n{}else\n{}fi", used("0.5"), used("0.75")));
    let (code, text) = w.gaia(&RUN);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("API equivalent: US$ 1.75."), "with the 1.00 of the other stages: {text}");
    let (_, status) = w.gaia(&["status", "7"]);
    let stage = status.split("\nreview 1: passed").nth(1).unwrap();
    assert!(
        stage.contains("Agent: 2 min 2 s. Checks: 0 s\n  API equivalent: US$ 0.75. Tokens: 6 in, 1,400 out"),
        "{stage}"
    );
    assert!(stage.contains("80 read"), "{stage}");
    assert!(text.contains("0 of them serious and proved\n1. minor or not proved, a doubt."), "{text}");
    assert!(!w.read("gh/body").contains("leaks"));
    let run = w.runs(true).pop().unwrap();
    let read = |name: &str| fs::read_to_string(run.join(name)).unwrap();
    assert!(read("request.md").contains("# Say hello") && !read("request.md").contains("It says hello now."));
    assert!(read("request-2.md").contains("feat: say hello\n\nIt says hello now.\n\nCloses #7."), "the whole text");
}

#[test]
fn an_interrupted_review_starts_again_and_the_code_does_not() {
    let w = World::new("stage-crash");
    w.reviewer("touch \"$W/writing\"; sleep 60");
    w.kill_while_writing(&RUN);
    // The second time, the subscription runs out between the two answers.
    let out = r#"echo '{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"limit"}'"#;
    w.reviewer(&format!("if [ -n \"$GAIA_RESUME\" ]; then {out}; exit; fi\n{}", review("[]")));
    let (code, text) = w.gaia(&RUN);
    assert_eq!(code, Some(3), "{text}");
    assert!(w.gaia(&["status", "7"]).1.contains("State: paused (review)"));
    w.reviewer(&review("[]"));
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str(), w.reviews()), (Some(0), "plan execute", 3), "{text}");
}

#[test]
fn a_review_is_only_good_for_the_content_it_saw() {
    let w = World::new("stage-content");
    w.write("gh/refuse", "");
    assert_eq!(w.gaia(&RUN).0, Some(1));
    assert_eq!(w.gaia(&RUN).0, Some(1));
    assert_eq!(w.reviews(), 1, "publishing again does not need another one");
    // The task is already past the review, and something changed what it is about to send.
    let diff = w.runs(false).pop().unwrap().join("change.diff");
    fs::write(&diff, fs::read_to_string(&diff).unwrap().replace("+hello", "+other")).unwrap();
    w.reviewer(&review(SERIOUS));
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.reviews()), (Some(3), 2), "{text}");

    // The fix of a failure in CI is another content.
    let w = World::new("stage-ci");
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    w.write("gh/checks-next", PASS);
    let report = REPORT.replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"fix.txt","reason":"CI"}]"#);
    w.agent(
        &answer(CONTRACT),
        &format!("[ -e hello.txt ] && echo x > fix.txt; echo hello > hello.txt\n{}", answer(&report)),
    );
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str(), w.reviews()), (Some(0), "plan execute execute", 2), "{text}");
}
