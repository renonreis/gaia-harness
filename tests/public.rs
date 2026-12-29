//! What of a review the pull request shows: the review of what is sent, as data, and nothing about security.
mod common;
mod world;

use std::fs;
use world::{CONTRACT, PASS, REPORT, World, answer, review};

const RUN: [&str; 2] = ["run", "7"];
const NOTHING: &str = "\n## Review\nThe review found nothing to report.\n";
const SECRET: &str = r#""file":"door.txt","line":1,"severity":"fix","problem":"A door","case":"C","proof":"ran","evidence":"E","security":true"#;

fn finding(problem: &str) -> String {
    format!(
        r#"{{"file":"hello.txt","line":1,"severity":"fix","problem":"{problem}","case":"Read it","proof":"ran","evidence":"cat hello.txt","security":false}}"#
    )
}

fn decision(what: &str, person: bool, secret: bool) -> String {
    let place = if secret { "door.txt:1" } else { "hello.txt:1" };
    format!(r#"{{"decision":"{what}","where":"{place}","person":{person},"recommendation":"R","security":{secret}}}"#)
}

/// What the reviewer hands in when it finds only these decisions.
fn deciding(all: &[String]) -> String {
    review("[]").replace(r#""decisions":[]"#, &format!(r#""decisions":[{}]"#, all.join(",")))
}

/// The section, up to the next one or to the end.
fn section(w: &World) -> String {
    let body = w.read("gh/body");
    assert_eq!(body.matches("# Review\n").count(), 1, "{body}");
    body[body.find("\n## Review\n").unwrap()..].to_string()
}

#[test]
fn the_pull_request_shows_what_the_review_found_except_security() {
    let w = World::new("public");
    let decisions = [
        decision("It opens a door", false, true),
        decision("It says hello", true, false),
        decision("It is a file", false, false),
        decision("It has one line", false, false),
        decision("It keeps the door open", true, true),
    ];
    let claims = r#"[{"claim":"It is tested","evidence":"No test","security":false},{"claim":"The door is shut","evidence":"E","security":true}]"#;
    let doubt = finding("It may be slow").replace("fix", "blocks").replace("\"ran\"", "\"doubt\"");
    let out = review(&format!("[{{{SECRET}}},{},{doubt}]", finding("It has no end of line")))
        .replace(r#""decisions":[]"#, &format!(r#""decisions":[{}]"#, decisions.join(",")))
        .replace(r#""undeclared":[]"#, r#""undeclared":[1,3]"#)
        .replace(r#""withdrawn":[]"#, r#""withdrawn":[{"finding":2,"reason":"It has one"}]"#)
        .replace(r#""false_claims":[]"#, &format!(r#""false_claims":{claims}"#));
    w.reviewer(&out);
    assert_eq!(w.gaia(&RUN).0, Some(3));
    for _ in 0..2 {
        assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
    }
    let (code, text) = w.gaia(&RUN);
    assert_eq!(code, Some(0), "{text}");
    let place = "\n  - Where: ` hello.txt:1 `";
    let found = format!("{place}\n  - Case: ` Read it `\n  - Evidence: ` cat hello.txt `\n");
    let asked = "The change decided this, and it was yours: It says hello (hello.txt:1). Keep it?";
    let expected = format!(
        "\n## Review\nWhat a review of this change found, and did not stop it.\n\n\
         - **Decision that is not in the text above:** ` It is a file `{place}\n\
         - **Asked to the person:** ` {asked} `\n  - Answer: ` yes `\n\
         - **Finding, minor, seen running:** ` It has no end of line `{found}  - Withdrawn: ` It has one `\n\
         - **Finding, serious, but a doubt:** ` It may be slow `{found}\
         - **Not true, in the text above:** ` It is tested `\n  - Evidence: ` No test `\n"
    );
    assert_eq!(section(&w), expected);
}

#[test]
fn with_only_security_or_nothing_the_section_is_the_same_line() {
    for (name, findings) in [("nothing", "[]".to_string()), ("secret", format!("[{{{SECRET}}}]"))] {
        let w = World::new(&format!("public-{name}"));
        w.reviewer(&review(&findings));
        let (code, text) = w.gaia(&RUN);
        assert_eq!((code, section(&w).as_str()), (Some(0), NOTHING), "{text}");
    }
}

#[test]
fn what_one_review_marks_as_security_stays_out_for_the_whole_task() {
    let one = "Anyone reads the door";
    for (name, marked) in [("before", true), ("after", false)] {
        let w = World::new(&format!("public-mark-{name}"));
        w.write("gh/checks", &PASS.replace("pass", "fail"));
        w.write("gh/checks-next", PASS);
        let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","fix.txt"]"#);
        let write = format!("[ ! -e hello.txt ] || echo x > fix.txt; echo hello > hello.txt\n{}", answer(REPORT));
        w.agent(&answer(&contract), &write);
        // Only one of the reviews has the mark, and the other one says it in other words.
        let plain = decision("The entry is public", true, false).replace("hello.txt:1", "src/door.txt:9");
        let new = decision("It is new", true, false);
        let (first, second) =
            if marked { (decision(one, true, true), plain) } else { (plain, decision(one, true, true)) };
        w.reviewer(&format!("if [ -e fix.txt ]; then\n{}else\n{}fi", deciding(&[second, new]), deciding(&[first])));
        assert_eq!(w.gaia(&RUN).0, Some(3));
        assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
        let (code, text) = w.gaia(&RUN);
        assert_eq!((code, w.reviews()), (Some(0), 2), "{text}");
        let expected = "\n## Review\nWhat a review of this change found, and did not stop it.\n\n\
                        - **Decision for the person, not asked:** ` It is new `\n  - Where: ` hello.txt:1 `\n";
        assert_eq!(section(&w), expected, "{name}");
    }
}

#[test]
fn a_review_that_cannot_be_public_does_not_stop_the_change() {
    let token = format!("ghp_{}", "a1".repeat(20));
    // One is only half there after the cut, and the other is only there once the lines are joined.
    let half = format!("{} {}\u{200b}{}", "x".repeat(380), &token[..9], &token[9..]);
    for (name, problem, why) in
        [("token", half.as_str(), "(secret)"), ("lines", "It was created by\\nthe codex tool", "(AI attribution)")]
    {
        let w = World::new(&format!("public-{name}"));
        w.reviewer(&review(&format!("[{}]", finding(problem))));
        let (code, text) = w.gaia(&RUN);
        assert_eq!(code, Some(0), "{text}");
        assert_eq!(section(&w), "\n## Review\nWhat the review found cannot be shown here.\n");
        assert!(text.contains(&format!("does not go to the pull request: FORBIDDEN {why}")), "{text}");
    }
}

#[test]
fn after_a_fix_of_ci_or_an_adjustment_it_is_about_what_was_sent_then() {
    let w = World::new("public-fix");
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    w.write("gh/checks-next", PASS);
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","fix.txt"]"#);
    let write = format!("[ ! -e hello.txt ] || echo x > fix.txt; echo hello > hello.txt\n{}", answer(REPORT));
    w.agent(&answer(&contract), &write);
    let (first, second) =
        (review(&format!("[{}]", finding("The first"))), review(&format!("[{}]", finding("The second"))));
    w.reviewer(&format!("if [ -e fix.txt ]; then\n{second}else\n{first}fi"));
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.reviews()), (Some(0), 2), "{text}");
    assert!(section(&w).contains("The second") && !section(&w).contains("The first"), "{}", section(&w));

    // The text that is there now is the person's.
    let edited = "Edited.\n\n## Review\nBy hand.\n";
    w.write("gh/body", edited);
    w.agent(&answer(&CONTRACT.replace("hello.txt", "bye.txt")), &format!("echo bye > bye.txt\n{}", answer(REPORT)));
    w.reviewer(&review(&format!("[{}]", finding("<!-- end of adjustment --> The third"))));
    for _ in 0..2 {
        // Each adjustment has its own.
        let (code, text) = w.gaia(&["correct", "7", "Say bye", "--why", "polite", "--apply"]);
        assert_eq!(code, Some(0), "{text}");
        let body = w.read("gh/body");
        assert!(body.starts_with(edited), "{body}");
        assert_eq!(
            body.matches("\n### Review\nWhat a review").count(),
            body.matches("## Adjustment").count(),
            "{body}"
        );
        assert_eq!(body.matches("<!-- end of adjustment -->").count(), body.matches("## Adjustment").count(), "{body}");
        w.agent(
            &answer(&CONTRACT.replace("hello.txt", "bye.txt")),
            &format!("echo again > bye.txt\n{}", answer(REPORT)),
        );
    }
    let last = fs::read_to_string(w.runs(true).pop().unwrap().join("review.json")).unwrap();
    assert!(last.contains("<!-- end of adjustment --> The third"), "the record has the whole text");
}
