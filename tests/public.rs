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
    let asked = "It says hello (hello.txt:1). Keep it? `\n  - Answer: ` yes `";
    assert!(body.contains(asked) && !body.contains("It is new"), "{body}");
    let all = w.read("gh/body");
    assert!(all.contains("\n\n## Decisions\n- **Decision for the person, not asked:** ` It is new `\n"), "{all}");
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

/// Findings with these numbers, for a review that stops nothing.
fn findings(count: usize) -> String {
    review(&format!("[{}]", (1..=count).map(|n| finding(&format!("Number {n}."))).collect::<Vec<_>>().join(",")))
}

#[test]
fn the_section_shows_twenty_items_and_counts_the_rest() {
    for (count, more) in [(20, None), (21, Some("\n- And 1 more.\n"))] {
        let w = World::new(&format!("public-{count}"));
        w.reviewer(&findings(count));
        let (code, text) = w.gaia(&RUN);
        assert_eq!(code, Some(0), "{text}");
        let body = section(&w);
        assert_eq!(body.matches("- **Finding").count(), 20, "{body}");
        assert!(body.contains("` Number 20. `") && !body.contains("Number 21."), "{body}");
        assert_eq!(body.contains(" more.\n"), more.is_some(), "{body}");
        assert!(more.is_none_or(|more| body.ends_with(more)), "{body}");
    }
}

/// Characters that GitHub accepts in the text of a pull request.
const LONGEST: usize = 65_536;

/// A task whose text has this many more characters. They are not all of one byte.
fn longer(name: &str, by: usize, reviewer: &str) -> World {
    let w = World::new(name);
    let report = REPORT.replace("It says hello now.", &format!("It says hello now.{}", "é".repeat(by)));
    w.agent(&answer(CONTRACT), &format!("echo hello > hello.txt\n{}", answer(&report)));
    w.reviewer(reviewer);
    w
}

fn size(w: &World) -> usize {
    w.read("gh/body").chars().count()
}

#[test]
fn a_new_pull_request_over_the_limit_of_github_shows_less_of_the_review_or_waits() {
    let w = longer("public-short", 0, &review("[]"));
    assert_eq!(w.gaia(&RUN).0, Some(0));
    let room = LONGEST - size(&w);

    let w = longer("public-limit", room, &review("[]"));
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, size(&w)), (Some(0), LONGEST), "{text}");

    let w = longer("public-over", room + 1, &review("[]"));
    let (code, text) = w.gaia(&RUN);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("would have 65537 characters, and GitHub accepts 65536"), "{text}");
    assert!(text.contains("gaia run 7 --restart"), "{text}");
    assert!(!w.path("gh/pr").exists() && !w.branches().contains("gaia/7"), "nothing was sent: {}", w.branches());
    assert!(w.gaia(&["status", "7"]).1.contains("State: waiting (publish)"));

    // There is room for some of the items, and one more would not fit.
    let w = longer("public-less", room - 500, &findings(21));
    let (code, text) = w.gaia(&RUN);
    assert_eq!(code, Some(0), "{text}");
    let body = section(&w);
    let shown = body.matches("- **Finding").count();
    assert!((1..20).contains(&shown) && size(&w) <= LONGEST, "{shown} in {}: {body}", size(&w));
    assert!(body.ends_with(&format!("\n- And {} more.\n", 21 - shown)), "{body}");
    let one = body.split("- **Finding").nth(1).unwrap().chars().count();
    assert!(size(&w) + one + 10 > LONGEST, "another one would fit: {body}");
}

/// A review with these findings, decisions and numbers of the decisions that the text does not have.
fn deciding(findings: &str, decisions: &[String], undeclared: &str) -> String {
    review(findings)
        .replace(r#""decisions":[]"#, &format!(r#""decisions":[{}]"#, decisions.join(",")))
        .replace(r#""undeclared":[]"#, &format!(r#""undeclared":[{undeclared}]"#))
}

/// The text after a task that asked about one decision, and whose fix of CI had this second review.
fn after_asking(name: &str, second: &str, report: &str) -> (World, String) {
    let w = fixed(name, &deciding("[]", &[decision("It says hello", true)], ""), second);
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","fix.txt"]"#);
    let write = format!("[ ! -e hello.txt ] || echo x > fix.txt; echo hello > hello.txt\n{}", answer(report));
    w.agent(&answer(&contract), &write);
    assert_eq!(w.gaia(&RUN).0, Some(3));
    assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.reviews()), (Some(0), 2), "{text}");
    (w, text)
}

const ASKED: &str = "- **Asked to the person:** ` The change decided this, and it was yours: It says hello (hello.txt:1). \
                     Keep it? `\n  - Answer: ` yes `\n";

#[test]
fn decisions_that_nobody_asked_about_come_first_and_only_once() {
    let decisions = [decision("It is new", true), decision("It is a file", false), decision("It is @short", true)];
    let second = deciding(&format!("[{}]", finding("It may be slow")), &decisions, "2,3");
    let report = REPORT.replace(r#""decisions":[]"#, r#""decisions":["Of the agent"]"#);
    let (w, _) = after_asking("public-top", &second, &report);
    let body = w.read("gh/body");
    let place = "\n  - Where: ` hello.txt:1 `\n";
    let top = format!(
        "It says hello now.\n\nCloses #7.\n\n## Decisions\n\
         - **Decision for the person, not asked:** ` It is new `{place}\
         - **Decision for the person, not asked and not in the rest of the text:** ` It is @\u{200b}short `{place}\
         - Of the agent\n\n## Risk\n"
    );
    assert!(body.starts_with(&top), "{body}");
    let rest = format!(
        "\n## Review\nWhat a review of this change found, and did not stop it.\n\n{ASKED}\
         - **Decision that is not in the text above:** ` It is a file `{place}\
         - **Finding, minor, read in the code:** ` It may be slow `{place}  - Case: ` Read it `\n  - Evidence: ` cat hello.txt `\n"
    );
    assert_eq!(section(&w), rest);
}

/// An adjustment that fails in CI once, so that its second review finds what nobody asked about. What the first one asks
/// has its answer.
fn adjusted(name: &str, second: &str) -> World {
    let w = World::new(name);
    assert_eq!(w.gaia(&RUN).0, Some(0));
    w.write("gh/body", "Edited.\n");
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    w.write("gh/checks-next", PASS);
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["bye.txt","fix.txt"]"#);
    let write = format!("[ ! -e bye.txt ] || echo x > fix.txt; echo bye > bye.txt\n{}", answer(REPORT));
    w.agent(&answer(&contract), &write);
    let first = deciding("[]", &[decision("It says bye", true)], "");
    w.reviewer(&format!("if [ -e fix.txt ]; then\n{second}else\n{first}fi"));
    let (code, text) = w.gaia(&["correct", "7", "Say bye", "--why", "polite", "--apply"]);
    assert_eq!(code, Some(3), "{text}");
    assert_eq!(w.gaia(&["answer", "7", "yes"]).0, Some(0));
    let (code, text) = w.gaia(&RUN);
    assert_eq!(code, Some(0), "{text}");
    w
}

#[test]
fn in_an_adjustment_they_are_at_the_top_of_its_section() {
    let w = adjusted("public-top-adjusted", &deciding("[]", &[decision("It is new", true)], ""));
    let body = w.read("gh/body");
    let (before, new) = body.split_once("## Adjustment: ").unwrap();
    assert!(before.starts_with("Edited.\n") && !before.contains("It is new"), "{body}");
    let top = "feat: say hello\nIt says hello now.\n\n### Decisions\n- **Decision for the person, not asked:** ` It is new `\n  \
               - Where: ` hello.txt:1 `\n\n### Risk\n";
    assert!(new.starts_with(top), "{body}");
    assert_eq!(body.matches("It is new").count(), 1, "{body}");
}

#[test]
fn with_security_or_a_secret_neither_place_shows_anything() {
    let token = format!("ghp_{}", "a1".repeat(20));
    let new = decision("It is new", true);
    for (name, second, why) in [
        ("finding", deciding(&format!("[{{{SECRET}}}]"), std::slice::from_ref(&new), ""), "about security"),
        ("decision", deciding("[]", &[new.replace("\"security\":false", "\"security\":true")], ""), "about security"),
        ("token", deciding("[]", &[new.clone(), decision(&token, true)], ""), "FORBIDDEN (secret)"),
        ("text", deciding(&format!("[{}]", finding("Written by codex")), &[new], ""), "FORBIDDEN (AI attribution)"),
    ] {
        let (w, text) = after_asking(&format!("public-top-{name}"), &second, REPORT);
        assert_eq!(section(&w), NOTHING, "{name}");
        let body = w.read("gh/body");
        assert!(body.starts_with("It says hello now.\n\nCloses #7.\n\n## Risk\n"), "{name}: {body}");
        assert!(text.contains(why), "{name}: {text}");
    }
}

/// Decisions for the person with these numbers.
fn numbered(count: usize) -> Vec<String> {
    (1..=count).map(|n| decision(&format!("Number {n}."), true)).collect()
}

#[test]
fn both_places_share_the_limits_and_what_is_cut_is_counted() {
    // The answer of the person is the first of the twenty.
    for (count, left) in [(19, ""), (20, "- And 1 more.\n"), (21, "- And 2 more.\n")] {
        let (w, _) = after_asking(&format!("public-top-{count}"), &deciding("[]", &numbered(count), ""), REPORT);
        let body = w.read("gh/body");
        assert_eq!(body.matches("- **Decision for the person").count(), 19, "{body}");
        let expected =
            format!("\n## Review\nWhat a review of this change found, and did not stop it.\n\n{ASKED}{left}");
        assert_eq!(section(&w), expected);
    }

    // Near the limit of GitHub, both places count.
    let (w, _) = after_asking("public-top-room", &deciding("[]", &numbered(1), ""), REPORT);
    let long = "é".repeat(LONGEST - size(&w) - 200);
    let report = REPORT.replace("It says hello now.", &format!("It says hello now.{long}"));
    let (w, _) = after_asking("public-top-less", &deciding("[]", &numbered(10), ""), &report);
    let body = w.read("gh/body");
    let shown = body.matches("- **Decision for the person").count();
    assert!((1..10).contains(&shown) && size(&w) <= LONGEST, "{shown} in {}", size(&w));
    assert!(section(&w).ends_with(&format!("{ASKED}- And {} more.\n", 10 - shown)), "{}", section(&w));
    let one = body.split("- **Decision for the person").nth(1).unwrap().split("\n\n").next().unwrap().chars().count();
    assert!(size(&w) + one + 30 > LONGEST, "another one would fit");
}
