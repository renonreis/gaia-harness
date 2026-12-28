mod common;
mod world;

use std::fs;
use world::{World, answer};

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
