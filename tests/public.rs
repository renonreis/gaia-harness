//! What of a review the pull request shows: the review of what is sent, as data, and nothing when a part is about security.
mod common;
mod world;

use std::fs;
use world::{CONTRACT, PASS, REPORT, World, answer, review};

const RUN: [&str; 2] = ["run", "7"];
const NOTHING: &str = "\n## Review\nNothing from the review to show here.\n";
const SECRET: &str = r#""file":"door.txt","line":1,"severity":"fix","problem":"A door","case":"C","proof":"read","evidence":"E","security":true"#;

fn finding(problem: &str) -> String {
    format!(
        r#"{{"file":"hello.txt","line":1,"severity":"fix","problem":"{problem}","case":"Read it","proof":"read","evidence":"cat hello.txt","security":false}}"#
    )
}

fn decision(what: &str, person: bool) -> String {
    format!(r#"{{"decision":"{what}","where":"hello.txt:1","person":{person},"recommendation":"R","security":false}}"#)
}

/// The section, up to the next one or to the end.
fn section(w: &World) -> String {
    let body = w.read("gh/body");
    assert_eq!(body.matches("# Review\n").count(), 1, "{body}");
    body[body.find("\n## Review\n").unwrap()..].to_string()
}

#[test]
fn the_pull_request_shows_what_the_review_found() {
    let w = World::new("public");
    let decisions =
        [decision("It is a file", false), decision("It says hello", true), decision("It has one line", false)];
    let claims = r#"[{"claim":"It is tested","evidence":"No test","security":false}]"#;
    let doubt = finding("It may be slow").replace("fix", "blocks").replace("\"read\"", "\"doubt\"");
    let out = review(&format!("[{},{doubt}]", finding("It has no end of line")))
        .replace(r#""decisions":[]"#, &format!(r#""decisions":[{}]"#, decisions.join(",")))
        .replace(r#""undeclared":[]"#, r#""undeclared":[1]"#)
        .replace(r#""withdrawn":[]"#, r#""withdrawn":[{"finding":1,"reason":"It has one"}]"#)
        .replace(r#""false_claims":[]"#, &format!(r#""false_claims":{claims}"#));
    w.reviewer(&out);
    assert_eq!(w.gaia(&RUN).0, Some(3));
    assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
    let (code, text) = w.gaia(&RUN);
    assert_eq!(code, Some(0), "{text}");
    let place = "\n  - Where: ` hello.txt:1 `";
    let found = format!("{place}\n  - Case: ` Read it `\n  - Evidence: ` cat hello.txt `\n");
    let asked = "The change decided this, and it was yours: It says hello (hello.txt:1). Keep it?";
    let expected = format!(
        "\n## Review\nWhat a review of this change found, and did not stop it.\n\n\
         - **Asked to the person:** ` {asked} `\n  - Answer: ` yes `\n\
         - **Decision that is not in the text above:** ` It is a file `{place}\n\
         - **Finding, minor, read in the code:** ` It has no end of line `{found}  - Withdrawn: ` It has one `\n\
         - **Finding, serious, but a doubt:** ` It may be slow `{found}\
         - **Not true, in the text above:** ` It is tested `\n  - Evidence: ` No test `\n"
    );
    assert_eq!(section(&w), expected);
}

/// A task whose first change fails in CI, so that there are two reviews of it.
fn fixed(name: &str, first: &str, second: &str) -> World {
    let w = World::new(name);
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    w.write("gh/checks-next", PASS);
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","fix.txt"]"#);
    let write = format!("[ ! -e hello.txt ] || echo x > fix.txt; echo hello > hello.txt\n{}", answer(REPORT));
    w.agent(&answer(&contract), &write);
    w.reviewer(&format!("if [ -e fix.txt ]; then\n{second}else\n{first}fi"));
    w
}

#[test]
fn with_something_about_security_in_any_review_the_section_is_the_one_of_nothing() {
    let w = World::new("public-nothing");
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, section(&w).as_str()), (Some(0), NOTHING), "{text}");
    assert!(!text.contains("about security"), "{text}");

    let (plain, secret) = (review(&format!("[{}]", finding("Other words"))), review(&format!("[{{{SECRET}}}]")));
    let claim = r#""false_claims":[{"claim":"It is shut","evidence":"E","security":true}]"#;
    let claims = plain.replace(r#""false_claims":[]"#, claim);
    let shown = |w: &World| {
        let (code, text) = w.gaia(&RUN);
        assert_eq!((code, section(w).as_str()), (Some(0), NOTHING), "{text}");
        assert!(text.contains("none of it goes to the pull request.\nRead it with: gaia status 7"), "{text}");
    };
    shown(&fixed("public-first", &secret, &plain));
    shown(&fixed("public-second", &plain, &claims));

    // Only the question is left of the review that asked it.
    let w = World::new("public-question");
    let asks = decision("It opens a door", true).replace("false", "true");
    w.reviewer(&review("[]").replace(r#""decisions":[]"#, &format!(r#""decisions":[{asks}]"#)));
    assert_eq!(w.gaia(&RUN).0, Some(3));
    assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
    fs::remove_file(w.runs(true).pop().unwrap().join("review.json")).unwrap();
    w.reviewer(&plain);
    shown(&w);

    // In the task that opened the pull request, before the adjustment.
    let w = World::new("public-earlier");
    w.reviewer(&secret);
    shown(&w);
    w.write("gh/body", "Edited.\n");
    w.agent(&answer(&CONTRACT.replace("hello.txt", "bye.txt")), &format!("echo bye > bye.txt\n{}", answer(REPORT)));
    w.reviewer(&plain);
    let (code, text) = w.gaia(&["correct", "7", "Say bye", "--why", "polite", "--apply"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(w.read("gh/body").contains(&format!("{}<!-- end", NOTHING.replace("##", "###"))), "{}", w.read("gh/body"));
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
        assert_eq!(section(&w), NOTHING);
        assert!(text.contains(&format!("does not go to the pull request: FORBIDDEN {why}")), "{text}");
    }
}

#[test]
fn after_a_fix_of_ci_or_an_adjustment_it_is_about_what_was_sent_then() {
    let of = |problem: &str, what: &str| {
        let decisions = format!(r#""decisions":[{}]"#, decision(what, true));
        review(&format!("[{}]", finding(problem))).replace(r#""decisions":[]"#, &decisions)
    };
    let w = fixed("public-fix", &of("The first", "It says hello"), &of("The second", "It is new"));
    assert_eq!(w.gaia(&RUN).0, Some(3));
    assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.reviews()), (Some(0), 2), "{text}");
    let body = section(&w);
    for part in
        ["It says hello (hello.txt:1). Keep it? `\n  - Answer: ` yes `", "for the person, not asked:** ` It is new `"]
    {
        assert!(body.contains(part), "{part}\n{body}");
    }
    assert!(body.contains("The second") && !body.contains("The first"), "{body}");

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
