//! The decisions that a review found and that belonged to the person: they are asked, once, before anything is sent.
mod common;
mod world;

use std::fs;
use world::{CONTRACT, REPORT, World, answer, review};

const RUN: [&str; 2] = ["run", "7"];
const SERIOUS: &str = r#"[{"file":"hello.txt","line":1,"severity":"blocks","problem":"It leaks a name","case":"Read it","proof":"ran","evidence":"cat hello.txt","security":false}]"#;

/// What the reviewer hands in when it lets the change pass and finds these, each one with `true` if it is a secret.
fn deciding(all: &[(&str, bool)]) -> String {
    let one = |(what, secret): &(&str, bool)| {
        format!(
            r#"{{"decision":"{what}","where":"hello.txt:1","person":true,"recommendation":"Ask","security":{secret}}}"#
        )
    };
    let all = all.iter().map(one).collect::<Vec<_>>().join(",");
    review("[]").replace(r#""decisions":[]"#, &format!(r#""decisions":[{all}]"#))
}

/// The author writes one file and, when it is called again, runs this.
fn world(name: &str, again: &str) -> World {
    let w = World::new(name);
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","fix.txt"]"#);
    let write = format!("if [ -e hello.txt ]; then {again}; else echo hello > hello.txt; fi\n");
    w.agent(&answer(&contract), &(write + &answer(REPORT)));
    w.reviewer(&deciding(&[("It says hello", false)]));
    w
}

/// Runs the task up to the question and answers it.
fn answered(w: &World, answers: &[&str]) {
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.branches().as_str()), (Some(3), "main"), "{text}");
    for text in answers {
        assert_eq!(w.gaia(&["answer", "7", text]).0, Some(0), "{text}");
    }
}

fn told(w: &World, reviewer: bool) -> String {
    fs::read_to_string(w.runs(reviewer).pop().unwrap().join("request.md")).unwrap()
}

#[test]
fn a_yes_sends_what_was_reviewed_and_a_no_is_not_enough() {
    let w = world("decision-yes", "exit 1");
    let (_, text) = w.gaia(&RUN);
    for part in ["yours: It says hello (hello.txt:1). Keep it?\n  Recommendation: Ask\n", "gaia answer 7 \"<answer>\""]
    {
        assert!(text.contains(part), "{part}\n{text}");
    }
    for wrong in ["no", "No.", "Nope", "sim, pode manter", "r", ""] {
        let (code, text) = w.gaia(&["answer", "7", wrong]);
        assert!(code == Some(1) && text.contains("or what you want instead"), "{wrong}: {text}");
    }
    answered(&w, &["Yes."]);
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str(), w.reviews()), (Some(0), "plan execute", 1), "{text}");
}

#[test]
fn another_answer_is_done_once_and_nothing_else_is_asked() {
    let w = world("decision-other", "echo x > fix.txt");
    w.reviewer(&deciding(&[("It says hello", false), ("It is a file", false)]));
    answered(&w, &["yes", "Say it in fix.txt too"]);
    // The next review finds the same decisions, and they do not stop the task.
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str(), w.reviews()), (Some(0), "plan execute execute", 2), "{text}");
    assert!(w.git("origin.git", &["ls-tree", "--name-only", "gaia/7-say-hello"]).contains("fix.txt"));
    for reviewer in [false, true] {
        let told = told(&w, reviewer);
        assert!(told.contains("It says hello (hello.txt:1). Keep it?\n  Answer: yes"), "{told}");
        assert!(told.contains("It is a file (hello.txt:1). Keep it?\n  Answer: Say it in fix.txt too"), "{told}");
        assert_eq!(told.contains("Do what each one asks for"), !reviewer, "{told}");
    }
    assert!(w.gaia(&["status", "7"]).1.contains("\nrevise 1: passed"));
}

#[test]
fn what_the_person_did_not_want_is_never_sent() {
    let undone = "if [ -e fix.txt ]; then rm fix.txt; else echo x > fix.txt; fi";
    for (name, again, why, uses, reviews) in [
        ("same", "true", "what came back is the change that you did not want", 2, 1),
        ("fails", "echo bye > hello.txt", "what you asked for did not pass", 2, 1),
        // It is done, but the correction of what the next review finds takes it out.
        ("undone", undone, "what came back is the change that you did not want", 3, 2),
    ] {
        let w = world(&format!("decision-{name}"), again);
        let decides = deciding(&[("It says hello", false)]);
        w.reviewer(&format!("if [ -e fix.txt ]; then\n{}else\n{decides}fi", review(SERIOUS)));
        answered(&w, &["Say it louder"]);
        for _ in 0..2 {
            let (code, text) = w.gaia(&RUN);
            assert_eq!((code, w.branches().as_str(), w.reviews()), (Some(3), "main", reviews), "{name}: {text}");
            assert!(
                text.contains(why) && text.contains("The checked code is kept.\nThen start over"),
                "{name}: {text}"
            );
            assert_eq!(w.log().matches("execute").count(), uses, "{name}: {text}");
        }
    }
}

#[test]
fn without_time_for_the_answer_the_task_waits_and_does_it_later() {
    let w = world("decision-time", "echo x > fix.txt");
    answered(&w, &["não, use fix.txt"]);
    let (code, text) = w.gaia(&["run", "7", "--minutes", "0"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute"), "{text}");
    assert!(text.contains("no time for what you asked for") && text.contains("To go on: gaia run 7"), "{text}");
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
}

#[test]
fn a_decision_about_security_stays_with_the_person_who_may_still_accept_it() {
    let w = world("decision-secret", "echo x > fix.txt");
    w.write("config/config.toml", &format!("notify = [\"{}\"]\n", w.path("bin/notice").display()));
    w.program("notice", "echo \"$*\" >> \"$(dirname \"$0\")/../notices\"");
    w.reviewer(&deciding(&[("It says hello", false), ("It opens a door", true)]));
    let (_, text) = w.gaia(&RUN);
    assert!(text.contains("yours: It opens a door"), "it comes first: {text}");
    assert_eq!(w.read("notices"), "Issue #7 waiting: there is a question about security. See: gaia status 7\n");
    assert_eq!(w.gaia(&["answer", "7", "Close it"]).0, Some(1));
    let (code, text) = w.gaia(&["answer", "7", "No."]);
    assert!(code == Some(0) && text.contains("To accept it after all: gaia answer 7 yes"), "{text}");
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str(), w.branches().as_str()), (Some(3), "plan execute", "main"), "{text}");
    assert!(text.contains("after all: gaia answer 7 yes\nOr start over with: gaia run 7 --restart"), "{text}");
    // It was a mistake: nothing that was done is lost.
    answered(&w, &["yes", "Say it louder"]);
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str(), w.reviews()), (Some(0), "plan execute execute", 2), "{text}");
    assert!(!told(&w, false).contains("door") && !told(&w, true).contains("door"));
    assert!(!w.read("notices").contains("door"));

    // With a pull request open, the way out works even with the other question still open.
    w.agent(&answer(&CONTRACT.replace("hello.txt", "bye.txt")), &format!("echo bye > bye.txt\n{}", answer(REPORT)));
    let adjust = ["correct", "7", "Say bye", "--why", "polite", "--apply"];
    assert_eq!(w.gaia(&adjust).0, Some(3));
    let (_, text) = w.gaia(&adjust);
    assert!(text.contains("has an open question"), "{text}");
    assert_eq!(w.gaia(&["answer", "7", "no"]).0, Some(0));
    let (_, text) = w.gaia(&RUN);
    assert!(
        text.contains("Or ask for the adjustment again, from what the pull request has now: gaia correct"),
        "{text}"
    );
    w.reviewer(&review("[]"));
    let (code, text) = w.gaia(&adjust);
    assert_eq!(code, Some(0), "{text}");
}

#[test]
fn an_interruption_loses_no_question_and_no_round() {
    let w = world("decision-crash", "touch \"$W/writing\"; sleep 60");
    w.reviewer(&deciding(&[("It says hello", false), ("It is a file", false)]));
    // As if gaia had died between the two questions.
    w.gaia(&["status"]);
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    let second = "(SELECT count(*) FROM questions) = 1 BEGIN SELECT RAISE(ABORT, 'cut'); END";
    record.execute_batch(&format!("CREATE TRIGGER cut BEFORE INSERT ON questions WHEN {second}")).unwrap();
    let (code, text) = w.gaia(&RUN);
    assert!(code == Some(1) && text.contains("cut"), "{text}");
    record.execute_batch("DROP TRIGGER cut").unwrap();
    answered(&w, &["yes", "Say it in fix.txt too"]);

    // Killed in the middle, and then without subscription.
    w.kill_while_writing(&RUN);
    let out = r#"echo '{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"limit"}'"#;
    w.agent("", out);
    let (code, text) = w.gaia(&RUN);
    assert!(code == Some(3) && w.gaia(&["status", "7"]).1.contains("State: paused (revise)"), "{text}");
    w.agent("", &format!("echo x > fix.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().matches("execute").count(), w.reviews()), (Some(0), 4, 2), "{text}");
    assert!(w.git("origin.git", &["ls-tree", "--name-only", "gaia/7-say-hello"]).contains("fix.txt"));
}

#[test]
fn a_full_computer_during_the_review_keeps_the_checked_code() {
    let w = World::new("review-full-disk");
    w.reviewer("echo 3 > \"$W/state/disk\"; sleep 60");
    let (code, text) = w.gaia(&RUN);
    assert!(code == Some(3) && text.contains("The checked code is kept. Free some space"), "{text}");
    fs::remove_file(w.path("state/disk")).unwrap();
    w.reviewer(&review("[]"));
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
}

#[test]
fn a_refusal_with_a_pull_request_open_does_not_ask_to_change_the_issue() {
    let w = world("refused-open", "true");
    w.reviewer(&review("[]"));
    assert_eq!(w.gaia(&RUN).0, Some(0));
    let refuses = r#"echo '{"type":"system","subtype":"model_refusal_no_fallback"}'; sleep 60"#;
    let contract = CONTRACT.replace("hello.txt", "bye.txt");
    let write = format!("if [ -e bye.txt ]; then {refuses}; fi\necho bye > bye.txt\n{}", answer(REPORT));
    w.agent(&answer(&contract), &write);
    w.reviewer(&review(SERIOUS));
    // The first time, it refuses the correction, and the second, the contract.
    for _ in 0..2 {
        let (code, text) = w.gaia(&["correct", "7", "Say bye", "--why", "polite", "--apply"]);
        assert_eq!(code, Some(3), "{text}");
        assert!(text.contains("refused the request (no category)\n") && text.contains("gaia correct 7"), "{text}");
        let (_, status) = w.gaia(&["status", "7"]);
        assert!(status.contains("refused the request") && !(text + &status).contains("Rewrite the issue"), "{status}");
        w.agent(refuses, "");
    }
}
