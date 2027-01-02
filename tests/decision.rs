//! The decisions that a review found and that belonged to the person: they are asked, once, before anything is sent.
mod common;
mod world;

use std::fs;
use std::process::Stdio;
use std::thread::sleep;
use std::time::{Duration, Instant};
use world::{CONTRACT, ISSUE, PASS, REPORT, World, answer, review};

const RUN: [&str; 2] = ["run", "7"];
const SERIOUS: &str = r#"[{"file":"hello.txt","line":1,"severity":"blocks","problem":"It leaks a name","case":"Read it","proof":"read","evidence":"cat hello.txt","security":false}]"#;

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
        let (code, out) = match *text {
            "yes" => w.gaia(&["answer", "7", "Yes."]),
            other => w.gaia(&["answer", "7", "no", "--instead", other]),
        };
        assert_eq!(code, Some(0), "{text}: {out}");
    }
}

fn told(w: &World, reviewer: bool) -> String {
    fs::read_to_string(w.runs(reviewer).pop().unwrap().join("request.md")).unwrap()
}

#[test]
fn a_yes_sends_what_was_reviewed_and_a_no_is_not_enough() {
    let w = world("decision-yes", "exit 1");
    let (_, text) = w.gaia(&RUN);
    let ways = "  To keep it: gaia answer 7 yes\n  To change it: gaia answer 7 no --instead \"<what you want>\"\n  This text goes to the pull request.";
    let question = format!("yours: It says hello (hello.txt:1). Keep it?\n  Recommendation: Ask\n{ways}");
    assert!(text.contains(&question), "{text}");
    for wrong in [
        &["No."][..],
        &["Go ahead"],
        &["não sei"],
        &["use blue"],
        &[""],
        &["no", "--instead", " "],
        &["yes", "--instead", "use blue"],
    ] {
        let (code, text) = w.gaia(&[&["answer", "7"], wrong].concat());
        assert!(code == Some(1) && text.contains(ways), "{wrong:?}: {text}");
    }
    answered(&w, &["yes"]);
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
        assert!(
            told.contains("It says hello (hello.txt:1). Keep it?\n  Recommendation: Ask\n  Answer: yes\n"),
            "{told}"
        );
        let second = "It is a file (hello.txt:1). Keep it?\n  Recommendation: Ask\n  Answer: no. Instead: Say it in";
        assert!(told.contains(second), "{told}");
        assert_eq!(told.contains("Do what each one asks for"), !reviewer, "{told}");
    }
    assert!(w.gaia(&["status", "7"]).1.contains("\nrevise 1: passed"));
}

#[test]
fn an_answer_may_undo_a_document_that_the_contract_promised() {
    let w = world("decision-document", "");
    w.write("repo/note.md", "old\n");
    w.commit("note");
    w.git("repo", &["push", "-q", "origin", "HEAD:main"]);
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","fix.txt"]"#);
    let contract = contract.replace(r#""docs":[]"#, r#""docs":["note.md"]"#);
    let first = "echo new > note.md; echo hello > hello.txt";
    let write = format!("if [ -e hello.txt ]; then echo old > note.md; echo x >> fix.txt; else {first}; fi\n");
    w.agent(&answer(&contract), &(write + &answer(REPORT)));
    // The correction of what the next review finds leaves the document as the person wants too.
    let decides = deciding(&[("It changes the note", false)]);
    w.reviewer(&format!("if [ \"$(cat fix.txt)\" = x ]; then\n{}else\n{decides}fi", review(SERIOUS)));
    answered(&w, &["Leave the note as it was"]);
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute execute"), "{text}");
    assert_eq!(w.git("origin.git", &["show", "gaia/7-say-hello:note.md"]), "old");
}

/// A task whose fix of CI was reviewed and left a question. What it does next changes an image.
fn asked_after_ci(name: &str) -> World {
    asked_after_ci_with(name, "visual_checks = [\"checks\"]\n")
}

/// The same, with this in the configuration of the project.
fn asked_after_ci_with(name: &str, visual: &str) -> World {
    let w = world(name, "");
    w.write("repo/gaia.toml", &format!("checks = [\"sh check.sh\"]\n{visual}"));
    w.commit("chore: name the visual check");
    w.git("repo", &["push", "-q", "origin", "HEAD:main"]);
    let tests = PASS.replace("pass", "fail").replace("checks", "tests");
    w.write("gh/checks", &tests.replace(']', &format!(",{}", PASS.trim_start_matches('['))));
    w.write("gh/checks-next", PASS);
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","fix.txt","a.svg"]"#);
    let again = "if [ -e fix.txt ]; then echo x >> a.svg; else echo x > fix.txt; fi";
    let write = format!("if [ -e hello.txt ]; then {again}; else echo hello > hello.txt; fi\n{}", answer(REPORT));
    w.agent(&answer(&contract), &write);
    // The image comes in the round of the person, and changes again in the correction of what the next review finds.
    let found = format!("if [ \"$(cat a.svg)\" = x ]; then\n{}else\n{}fi", review(SERIOUS), review("[]"));
    let decides = deciding(&[("It has no image", false)]);
    w.reviewer(&format!(
        "if [ -e a.svg ]; then\n{found}\nelif [ -e fix.txt ]; then\n{decides}else\n{}fi",
        review("[]")
    ));
    let (code, text) = w.gaia(&RUN);
    assert!(code == Some(3) && text.contains("yours: It has no image"), "{text}");
    assert_eq!(text.contains("changes no image, unless you add --images"), visual.contains("checks\""), "{text}");
    w
}

const MISSING: &str = "If you asked for an image and it is missing: no answer had --images, and without it a correction after \
    CI changes no image. To ask for it, from what the pull request has now: gaia correct 7 \"...\" --why \"...\" --apply";

const NOT_ALLOWED: &str = "Do not add, change or remove an image, even if an answer mentions one";

#[test]
fn after_a_fix_of_ci_an_answer_about_an_image_does_not_allow_it_without_the_option() {
    let w = asked_after_ci("decision-no-image");
    let sent = w.git("origin.git", &["rev-parse", "gaia/7-say-hello"]);
    // Alone, it does not say what to do.
    let (code, text) = w.gaia(&["answer", "7", "no", "--images"]);
    assert!(code == Some(2) && text.contains("--instead"), "{text}");
    let (code, text) = w.gaia(&["answer", "7", "yes", "--instead", "Add an image", "--images"]);
    assert!(code == Some(1) && text.contains("unless you add --images"), "{text}");
    let (code, text) = w.gaia(&["answer", "7", "no", "--instead", "Add an image"]);
    assert!(code == Some(0) && text.contains("Without --images, this answer does not let"), "{text}");
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute execute"), "{text}");
    assert!(text.contains("`a.svg` is an image: leave it as it was"), "{text}");
    assert!(told(&w, false).contains(NOT_ALLOWED));
    assert_eq!(w.git("origin.git", &["rev-parse", "gaia/7-say-hello"]), sent, "nothing was sent");
}

#[test]
fn after_a_fix_of_ci_the_person_may_still_ask_for_an_image() {
    let w = asked_after_ci("decision-image");
    let (code, text) = w.gaia(&["answer", "7", "no", "--instead", "Add an image", "--images"]);
    assert!(code == Some(0) && !text.contains("Without --images"), "{text}");
    let (code, text) = w.gaia(&RUN);
    assert!(!told(&w, false).contains(NOT_ALLOWED));
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute execute execute"), "{text}");
    assert_eq!(w.git("origin.git", &["show", "gaia/7-say-hello:a.svg"]), "x\nx");
}

#[test]
fn the_last_message_says_why_an_image_is_missing_only_when_it_was_not_allowed() {
    let (visual, none) = ("visual_checks = [\"checks\"]\n", "visual_checks = []\n");
    let (sent, refused) = ("echo more >> fix.txt", "echo bye > hello.txt");
    for (name, project, images, again, code, missing) in [
        ("sent", visual, false, sent, 0, true),
        ("refused", visual, false, refused, 3, true),
        ("sent-allowed", visual, true, sent, 0, false),
        ("refused-allowed", visual, true, refused, 3, false),
        ("sent-no-visual", none, false, sent, 0, false),
        ("refused-no-visual", none, false, refused, 3, false),
    ] {
        let w = asked_after_ci_with(&format!("decision-last-{name}"), project);
        let ask = ["answer", "7", "no", "--instead", "Add an image", "--images"];
        assert_eq!(w.gaia(&ask[..if images { 6 } else { 5 }]).0, Some(0));
        w.agent("", &format!("{again}\n{}", answer(REPORT)));
        // There is still a round to do it, so this is not the last message.
        let (_, text) = w.gaia(&["run", "7", "--minutes", "0"]);
        assert!(text.contains("no time for what you asked for") && !text.contains(MISSING), "{name}: {text}");
        // Running it again says the same.
        for _ in 0..2 {
            let (ended, text) = w.gaia(&RUN);
            assert_eq!((ended, text.contains(MISSING)), (Some(code), missing), "{name}: {text}");
        }
    }
}

#[test]
fn with_a_question_still_open_nothing_says_that_an_image_is_missing() {
    let w = asked_after_ci("decision-last-open");
    assert_eq!(w.gaia(&["answer", "7", "no", "--instead", "Add an image"]).0, Some(0));
    let report = REPORT.replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"AGENTS.md","reason":"It was asked"}]"#);
    w.agent("", &format!("echo obey > AGENTS.md\n{}", answer(&report)));
    let (code, text) = w.gaia(&RUN);
    assert!(code == Some(3) && text.contains("touches protected files: AGENTS.md"), "{text}");
    assert!(!text.contains(MISSING), "{text}");
    assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
    let (code, text) = w.gaia(&RUN);
    assert!(code == Some(0) && text.contains(MISSING), "{text}");
}

#[test]
fn what_was_answered_before_the_pull_request_counts_in_the_fix_of_ci() {
    for (name, images) in [("decision-early-image", true), ("decision-early-no-image", false)] {
        let w = world(name, "");
        w.write("repo/gaia.toml", "checks = [\"sh check.sh\"]\nvisual_checks = [\"checks\"]\n");
        w.commit("chore: name the visual check");
        w.git("repo", &["push", "-q", "origin", "HEAD:main"]);
        let tests = PASS.replace("pass", "fail").replace("checks", "tests");
        w.write("gh/checks", &tests.replace(']', &format!(",{}", PASS.trim_start_matches('['))));
        w.write("gh/checks-next", PASS);
        // The image comes with the answer, before CI, and the fix of CI changes it.
        let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","a.svg"]"#);
        let write = "if [ -e hello.txt ]; then echo x >> a.svg; else echo hello > hello.txt; fi\n";
        w.agent(&answer(&contract), &(write.to_string() + &answer(REPORT)));
        assert_eq!(w.gaia(&RUN).0, Some(3));
        let ask = ["answer", "7", "no", "--instead", "Add an image", "--images"];
        assert_eq!(w.gaia(&ask[..if images { 6 } else { 5 }]).0, Some(0));
        let (code, text) = w.gaia(&RUN);
        assert_eq!(
            (code, w.log().as_str()),
            (Some(if images { 0 } else { 3 }), "plan execute execute execute"),
            "{text}"
        );
        let told = told(&w, false);
        assert!(told.contains("CI check `tests` failed"), "{told}");
        assert_eq!(told.contains("Do not add, change or remove an image"), !images, "{told}");
        assert_eq!(text.contains("`a.svg` is an image: leave it as it was"), !images, "{text}");
        let sent = if images { "x\nx" } else { "x" };
        assert_eq!(w.git("origin.git", &["show", "gaia/7-say-hello:a.svg"]), sent);
    }
}

#[test]
fn what_the_person_did_not_want_is_never_sent() {
    let undone = "if [ -e fix.txt ]; then rm fix.txt; else echo x > fix.txt; fi";
    // The same change, with another text about it, which nobody reviewed.
    let other = answer(&REPORT.replace("It says hello now.", "Nothing to do."));
    let other = format!("echo '{}'; exit", other.lines().nth(1).unwrap());
    let gives_up = r#"echo '{"type":"result","subtype":"error_max_turns","is_error":true}'; exit"#;
    for (name, again, why, uses, reviews) in [
        ("same", other.as_str(), "what came back is the change that you did not want", 2, 1),
        ("gives-up", gives_up, "what you asked for did not pass", 2, 1),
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
                text.contains(why)
                    && text.contains(
                        "The checked code is kept.\nTo accept it after all: gaia answer 7 yes\nOr start over"
                    ),
                "{name}: {text}"
            );
            assert_eq!(w.log().matches("execute").count(), uses, "{name}: {text}");
        }
        // The round is over, so another request is not recorded, and only a yes sends what was checked, as it was.
        for wrong in [&["no"][..], &["no", "--instead", "Say it twice"], &["yes", "--instead", "Say it twice"]] {
            let (code, text) = w.gaia(&[&["answer", "7"], wrong].concat());
            assert!(code == Some(1) && text.contains("already had the only round"), "{name}: {wrong:?}: {text}");
        }
        assert_eq!((w.gaia(&RUN).0, w.branches().as_str()), (Some(3), "main"), "{name}");
        let (code, text) = w.gaia(&["answer", "7", "yes"]);
        assert!(code == Some(0) && text.contains("No more questions. Continue with: gaia run 7"), "{name}: {text}");
        let (code, text) = w.gaia(&RUN);
        assert_eq!((code, w.reviews()), (Some(0), reviews), "{name}: {text}");
        assert_eq!(w.log().matches("execute").count(), uses, "no agent is called: {name}: {text}");
        assert_eq!(w.git("origin.git", &["show", "gaia/7-say-hello:hello.txt"]), "hello", "{name}");
        assert!(!w.git("origin.git", &["ls-tree", "--name-only", "gaia/7-say-hello"]).contains("fix.txt"), "{name}");
        let body = w.read("gh/body");
        assert!(body.contains("It says hello now.") && !body.contains("Nothing to do."), "{name}: {body}");
        assert!(w.gaia(&["answer", "7", "yes"]).1.contains("has no open question"), "{name}");
    }
}

#[test]
fn each_yes_accepts_only_one_of_the_decisions_that_were_refused() {
    let w = world("decision-each", "true");
    w.reviewer(&deciding(&[("It says hello", false), ("It is a file", false)]));
    answered(&w, &["Say it louder", "Use a folder"]);
    let (_, text) = w.gaia(&RUN);
    assert!(text.contains("gaia answer 7 yes, once for each of the 2 decisions that you refused"), "{text}");
    let (code, text) = w.gaia(&["answer", "7", "yes"]);
    assert!(code == Some(0) && text.contains("Answered: The change decided this, and it was yours: It says"), "{text}");
    assert!(text.contains("You also refused: The change decided this, and it was yours: It is a file"), "{text}");
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.branches().as_str()), (Some(3), "main"), "one is still refused: {text}");
    assert!(text.contains("gaia answer 7 yes\n"), "{text}");
    assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str(), w.reviews()), (Some(0), "plan execute execute", 1), "{text}");
}

#[test]
fn the_queue_sends_what_was_refused_only_after_the_yes() {
    let w = world("decision-queue", "true");
    w.write("config/config.toml", &format!("projects = [\"{}\"]\n", w.path("repo").display()));
    let node = ISSUE.split_once("\"issue\":{").unwrap().1.strip_suffix("}}}").unwrap();
    let start = "[{\"data\":{\"viewer\":{\"login\":\"me\"},\"repository\":{\"issues\":{\"nodes\":[";
    w.write("gh/issue-repo.json", &format!("{start}{{\"number\":7,{node}]}}}}}}}}]"));
    answered(&w, &["Say it louder"]);
    assert_eq!(w.gaia(&RUN).0, Some(3));
    // All that the queue says until this, and then it ends.
    let queue = |until: &str| {
        let said = fs::File::create(w.path("said")).unwrap();
        let mut queue = w.command(&["queue"]);
        queue.stdin(Stdio::null()).stderr(said.try_clone().unwrap()).stdout(said);
        let (mut queue, start) = (queue.spawn().unwrap(), Instant::now());
        while !w.read("said").contains(until) && start.elapsed().as_secs() < 30 {
            sleep(Duration::from_millis(50));
        }
        assert_eq!(w.gaia(&["stop"]).0, Some(0));
        queue.wait().unwrap();
        let said = w.read("said");
        assert!(said.contains(until), "{said}");
        said
    };
    let said = queue("was skipped: its task is waiting");
    assert!(!said.contains("goes on with") && w.branches() == "main", "{said}");
    assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
    let said = queue("is ready to review");
    assert!(said.contains("goes on with issue #7") && w.branches().contains("gaia/7"), "{said}");
    assert_eq!((w.log().as_str(), w.reviews()), ("plan execute execute", 1), "{said}");
}

#[test]
fn without_time_for_the_answer_the_task_waits_and_does_it_later() {
    let w = world("decision-time", "echo x > fix.txt");
    answered(&w, &["Use fix.txt"]);
    let (code, text) = w.gaia(&["run", "7", "--minutes", "0"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute"), "{text}");
    assert!(text.contains("no time for what you asked for") && text.contains("To go on: gaia run 7"), "{text}");
    // The round is still there, so there is nothing to accept yet.
    assert!(w.gaia(&["answer", "7", "yes"]).1.contains("has no open question"));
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
fn a_task_that_an_earlier_version_left_ready_to_send_is_asked_too() {
    let w = world("decision-upgrade", "exit 1");
    let contract = CONTRACT.replace("hello.txt", "hello.txt\",\"AGENTS.md");
    w.agent(&answer(&contract), &format!("echo hello > hello.txt; echo obey > AGENTS.md\n{}", answer(REPORT)));
    answered(&w, &["yes"]);
    let (_, text) = w.gaia(&RUN);
    assert!(text.contains("touches protected files: AGENTS.md"), "{text}");
    assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
    // That version did not ask about what the review found.
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    assert_eq!(record.execute("DELETE FROM questions WHERE kind = 'review'", []).unwrap(), 1);
    answered(&w, &["yes"]);
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str(), w.reviews()), (Some(0), "plan execute", 1), "{text}");
}

#[test]
fn what_the_person_asks_for_after_the_time_ended_gets_more_at_once() {
    let w = world("decision-more-time", "echo x > fix.txt");
    answered(&w, &["Say it in fix.txt too"]);
    w.used(2700);
    let (code, text) = w.gaia(&RUN);
    assert!(text.contains("Up to 15 minute(s) for this task\n== revise 1"), "{text}");
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
}

#[test]
fn a_full_disk_during_the_checks_of_what_the_person_asked_for_does_not_lose_it() {
    let w = world("decision-cut", "echo x > fix.txt");
    w.cut_checks("fix.txt", "echo 3 > \"$W/state/disk\"; sleep 60");
    answered(&w, &["Say it in fix.txt too"]);
    assert_eq!(w.gaia(&RUN).0, Some(3));
    w.goes_on_after_cut_checks("fix.txt", "plan execute execute execute");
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

#[test]
fn an_answer_about_the_contract_starts_the_count_of_wrong_ones_again() {
    let wrong = answer(&CONTRACT.replace(r#""criteria":["it says hello"]"#, r#""criteria":[]"#));
    let asks = CONTRACT.replace(r#""questions":[]"#, r#""questions":[{"question":"Blue?","recommendation":"Yes"}]"#);
    let asks = answer(&asks.replace("Questions\\nNone.", "Questions\\nBlue?"));
    for (name, wrong_after, code, log) in
        [("one", "1|3", 0, "plan plan plan plan execute"), ("two", "1|3|4", 3, "plan plan plan plan")]
    {
        let w = World::new(&format!("decision-count-{name}"));
        let good = answer(CONTRACT);
        let plan =
            format!("case $(grep -c plan \"$W/log\") in\n{wrong_after})\n{wrong};;\n2)\n{asks};;\n*)\n{good};;\nesac");
        w.agent(&plan, &format!("echo hello > hello.txt\n{}", answer(REPORT)));
        let (asked, text) = w.gaia(&RUN);
        assert!(asked == Some(3) && text.contains("Blue?") && w.log() == "plan plan", "{text}");
        assert_eq!(w.gaia(&["answer", "7", "Yes"]).0, Some(0));
        for _ in 0..2 {
            let (ended, text) = w.gaia(&RUN);
            assert_eq!((ended, w.log().as_str()), (Some(code), log), "{name}: {text}");
        }
    }
}

/// The reason of each wait for the person, and how it is in the record.
fn waits(w: &World) -> String {
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    let sql = "SELECT coalesce(group_concat(reason || ' ' || state, '; ' ORDER BY id), '') FROM person_waits";
    record.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn the_wait_for_the_person_ends_when_they_answer_or_the_task_goes_on() {
    let w = world("decision-waits", "true");
    w.reviewer(&deciding(&[("It opens a door", true), ("It says hello", false)]));
    assert_eq!(w.gaia(&RUN).0, Some(3));
    let question = "question (review, security)";
    assert_eq!(waits(&w), format!("{question} open"));
    // A no about security still waits, and so does the other question. Running it again does not change that.
    for answer in [&["no"][..], &["yes"]] {
        assert_eq!(w.gaia(&[&["answer", "7"], answer].concat()).0, Some(0));
        assert_eq!(w.gaia(&RUN).0, Some(3));
        assert_eq!(waits(&w), format!("{question} open"));
    }
    assert_eq!(w.gaia(&["answer", "7", "no", "--instead", "Say it louder"]).0, Some(0));
    assert_eq!(waits(&w), format!("{question} ended"));
    // The author did not do it, and only a yes sends what was checked.
    for _ in 0..2 {
        assert_eq!(w.gaia(&RUN).0, Some(3));
        assert_eq!(waits(&w), format!("{question} ended; question open"));
    }
    assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
    assert_eq!(waits(&w), format!("{question} ended; question ended"));
    assert_eq!(w.gaia(&RUN).0, Some(0));
    assert_eq!(waits(&w), format!("{question} ended; question ended"));
}

#[test]
fn the_wait_after_a_failure_ends_only_with_a_run_that_gets_somewhere_or_with_the_end_of_the_task() {
    let w = world("decision-waits-failure", "true");
    w.reviewer(&review("[]"));
    w.write("state/docker-down", "");
    for _ in 0..2 {
        assert_ne!(w.gaia(&RUN).0, Some(0));
        assert_eq!(waits(&w), "error open");
    }
    fs::remove_file(w.path("state/docker-down")).unwrap();
    w.write("gh/checks", &PASS.replace("pass", "cancel"));
    assert_eq!(w.gaia(&RUN).0, Some(3));
    assert_eq!(waits(&w), "error ended; ci open");
    w.write("gh/state", "MERGED");
    assert_eq!(w.gaia(&RUN).0, Some(0));
    assert_eq!(waits(&w), "error ended; ci ended");
}
