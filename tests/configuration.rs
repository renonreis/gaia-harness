//! What each file of configuration accepts, and that the pages have it.
mod common;
mod world;

use std::fs;
use world::{CONTRACT, PASS, REPORT, World, answer, review};

/// The option names come from the program, which lists them when it refuses an unknown one.
fn check<T: serde::de::DeserializeOwned>(file: &str, section: &str, tables: &[&str]) {
    let load = |text: &str| toml::from_str::<T>(text).err().map(|e| e.to_string());
    assert_eq!(load(&section.split('`').filter(|c| c.contains(" = ")).collect::<Vec<_>>().join("\n")), None, "{file}");
    for table in [&[""], tables].concat() {
        let refusal = load(&format!("{table}unknown = 1")).unwrap();
        let known = refusal.split_once(", expected ").unwrap().1.split('`').skip(1).step_by(2);
        let missing = |o: &&str| !tables.contains(&&*format!("{o}.")) && !section.contains(&format!("`{table}{o} = "));
        assert_eq!(known.filter(missing).collect::<Vec<_>>(), [""; 0], "missing from {file} {table}");
    }
}

#[test]
fn every_option_is_in_its_section_with_an_example_that_loads() {
    let english = (include_str!("../docs/configuration.md"), include_str!("../README.md"), "](docs/configuration.md)");
    let portuguese = (
        include_str!("../docs/configuration.pt-BR.md"),
        include_str!("../README.pt-BR.md"),
        "](docs/configuration.pt-BR.md)",
    );
    for (page, readme, link) in [english, portuguese] {
        let (project, personal) = page.split_once("\n## `config.toml`").unwrap();
        check::<gaia::config::Project>("gaia.toml", project, &["limits."]);
        check::<gaia::config::Personal>("config.toml", personal, &["plan.", "write.", "review.", "limits."]);
        assert!(readme.contains(link), "the README has to link to the page: {link}");
    }
}

const CHANGE: &str = "echo hello > hello.txt";

/// Every sandbox that was created, with its size.
fn sizes(w: &World, state: &str) -> Vec<String> {
    let all: Vec<_> = w.read(&format!("{state}/sizes")).lines().map(String::from).collect();
    fs::remove_file(w.path(&format!("{state}/sizes"))).unwrap();
    all
}

#[test]
fn a_task_and_its_review_get_the_cpus_and_memory_of_the_person() {
    let w = World::new("size-task");
    w.write("config/config.toml", "cpus = 3\nmemory = \"5g\"\n");
    // Saved while the task is at work, so it is only for the next one.
    let change = "echo 'cpus = 9' > \"$W/config/config.toml\"";
    w.agent(&answer(CONTRACT), &format!("{change}\n{CHANGE}\n{}", answer(REPORT)));
    let o = w.command(&["run", "7"]).env("GAIA_DISK", "2048").output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let all = sizes(&w, "state");
    for name in ["agent", "checks", "review"] {
        assert!(all.iter().any(|one| one.starts_with(name)), "{name}: {all:?}");
    }
    assert!(all.iter().all(|one| one.ends_with(" 3 5g")), "{all:?}");
    let runs = w.runs(false);
    assert_eq!(runs.len(), 2);
    for run in runs {
        let told = fs::read_to_string(run.join("instructions.md")).unwrap();
        assert!(told.contains("It has 3 CPUs and 5g of memory"), "{told}");
        assert!(told.contains("it counts toward the 2 GB of disk of this sandbox"), "{told}");
    }
}

#[test]
fn a_review_of_files_gets_the_same_and_the_variables_come_first() {
    let w = World::new("size-review");
    w.write("config/config.toml", "cpus = 3\nmemory = \"5g\"\n");
    w.write("repo/hello.txt", "hello\n");
    w.git("repo", &["add", "-A"]);
    w.write("change", &format!("{}\n", w.git("repo", &["diff", "--cached", "--binary"])));
    w.git("repo", &["reset", "-q", "--hard"]);
    let change = w.path("change").display().to_string();
    for (cpus, memory, expected) in [("", "", "review 3 5g"), ("2", "", "review 2 5g"), ("", "8g", "review 3 8g")] {
        let out = w.path(&format!("out-{cpus}-{memory}.json")).display().to_string();
        let files = ["--diff", &change, "--request", &change, "--contract", &change, "--report", &change];
        let mut c = w.command(&[&["review", "--base", "HEAD", "--output", &out], &files[..]].concat());
        let o = common::run(c.env("GAIA_CPUS", cpus).env("GAIA_MEMORY", memory), "");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(sizes(&w, "state/reviews"), [expected]);
    }
}

#[test]
fn a_size_that_is_zero_or_invalid_starts_nothing() {
    let w = World::new("size-wrong");
    for (text, why) in [
        ("cpus = 0", "`cpus` has to be 1 or more"),
        ("cpus = -1", "config.toml"),
        ("cpus = 1.5", "config.toml"),
        ("cpus = \"4\"", "config.toml"),
        ("memory = \"0g\"", "`memory` has to be a whole number above zero"),
        ("memory = \"\"", "`memory` has to be a whole number above zero"),
        ("memory = \"6\"", "`memory` has to be a whole number above zero"),
        ("memory = 6", "config.toml"),
    ] {
        w.write("config/config.toml", text);
        let (code, said) = w.gaia(&["run", "7"]);
        assert!(code == Some(1) && said.contains(why), "{text}: {said}");
    }
    assert!(!w.path("state/created").exists() && !w.path("log").exists());
}

#[test]
fn the_person_is_asked_about_protected_files_before_sending_unless_the_project_says_otherwise() {
    use gaia::config::{AskProtected, Project};
    let read = |text: &str| Project::parse(Some(text), true).map(|p| p.ask_protected);
    assert_eq!(read("").unwrap(), AskProtected::Sending);
    assert_eq!(read("ask_protected = \"sending\"").unwrap(), AskProtected::Sending);
    assert_eq!(read("ask_protected = \"merge\"").unwrap(), AskProtected::Merge);
    for wrong in ["\"Merge\"", "\"never\"", "true", "\"\""] {
        assert!(read(&format!("ask_protected = {wrong}")).is_err(), "{wrong}");
    }
}

const EACH: &str = "model = \"claude-all\"\neffort = \"max\"\nplan.model = \"claude-plan\"\nplan.effort = \"low\"\n\
    write.model = \"claude-write\"\nwrite.effort = \"high\"\nreview.model = \"claude-review\"\nreview.effort = \"medium\"\n";

/// Shell lines that keep which model and effort the agent got, and say, as the real one does, that this model answered.
fn used(who: &str) -> String {
    let event = r#"{\"type\":\"assistant\",\"message\":{\"model\":\"$GAIA_MODEL\"}}"#;
    format!("echo \"{who} $GAIA_MODEL $GAIA_EFFORT\" >> \"$W/used\"\necho \"{event}\"\n")
}

/// The same for the whole task: both agents, and the reviewer, which hands in this.
fn all_say_what_they_used(w: &World, contract: &str, write: &str, reviewer: &str) {
    w.agent(&(used("plan") + &answer(contract)), &format!("{}{write}\n{}", used("write"), answer(REPORT)));
    w.reviewer(&(used("review") + reviewer));
}

/// The stage, model and effort of each step, as they are in the record.
fn recorded(w: &World) -> Vec<String> {
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    let mut s = record.prepare("SELECT stage || ' ' || model || ' ' || effort FROM steps ORDER BY id").unwrap();
    s.query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap()
}

#[test]
fn each_stage_uses_its_own_model_and_effort_and_every_rewrite_those_of_writing() {
    let w = World::new("agent-each");
    w.write("config/config.toml", EACH);
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    w.write("gh/checks-next", PASS);
    let serious = r#"[{"file":"hello.txt","line":1,"severity":"blocks","problem":"It leaks","case":"Read it","proof":"read","evidence":"hello.txt:1","security":false}]"#;
    let decides = r#""decisions":[{"decision":"It says hello","where":"hello.txt:1","person":true,"recommendation":"Ask","security":false}]"#;
    // The first review sends it back, the second one asks the person, and then CI fails.
    let reviewer = format!(
        "case $(wc -l < \"$W/reviews\" | tr -d ' ') in\n1)\n{};;\n2)\n{};;\n*)\n{};;\nesac",
        review(serious),
        review("[]").replace(r#""decisions":[]"#, decides),
        review("[]")
    );
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","fix.txt"]"#);
    all_say_what_they_used(&w, &contract, "[ ! -e hello.txt ] || echo x >> fix.txt; echo hello > hello.txt", &reviewer);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    let (code, text) = w.gaia(&["answer", "7", "no", "--instead", "Say it in fix.txt too"]);
    assert_eq!(code, Some(0), "{text}");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");

    let (write, review) = ("claude-write high", "claude-review medium");
    let steps = ["execute", "rework", "revise", "fix"].map(|s| [format!("{s} {write}"), format!("review {review}")]);
    assert_eq!(recorded(&w), [&["plan claude-plan low".to_string()][..], &steps.concat()].concat());
    // The reviewer answers twice in each step.
    let round = [format!("write {write}"), format!("review {review}"), format!("review {review}")];
    let got: Vec<_> = w.read("used").lines().map(String::from).collect();
    assert_eq!(
        got,
        [&["plan claude-plan low".to_string()][..], &[round.clone(), round.clone(), round.clone(), round].concat()]
            .concat()
    );
}

#[test]
fn what_a_stage_does_not_set_comes_from_the_general_options_and_then_from_the_defaults() {
    for (name, config, [plan, write, review_]) in [
        ("none", "", ["claude-opus-5-6 medium"; 3]),
        ("general", "model = \"claude-all\"\neffort = \"max\"", ["claude-all max"; 3]),
        (
            "partial",
            "model = \"claude-all\"\nwrite.model = \"claude-write\"\nreview.effort = \"high\"",
            ["claude-all medium", "claude-write medium", "claude-all high"],
        ),
        (
            "table",
            "effort = \"max\"\n[plan]\neffort = \"low\"\n[write]\n",
            ["claude-opus-5-6 low", "claude-opus-5-6 max", "claude-opus-5-6 max"],
        ),
    ] {
        let w = World::new(&format!("agent-{name}"));
        w.write("config/config.toml", config);
        all_say_what_they_used(&w, CONTRACT, "echo hello > hello.txt", &review("[]"));
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!(code, Some(0), "{name}: {text}");
        let expected = format!("plan {plan}\nwrite {write}\nreview {review_}\nreview {review_}\n");
        assert_eq!(w.read("used"), expected, "{name}");
        let steps = [format!("plan {plan}"), format!("execute {write}"), format!("review {review_}")];
        assert_eq!(recorded(&w), steps, "{name}");
    }
}

#[test]
fn a_model_that_changes_by_itself_is_compared_with_the_one_of_the_stage() {
    // The general model is not the one of any stage, so it is a change too.
    let changes = "echo '{\"type\":\"assistant\",\"message\":{\"model\":\"claude-all\"}}'; sleep 1; exit\n";
    for (who, stage) in [("plan", "plan"), ("write", "execute"), ("review", "review")] {
        let w = World::new(&format!("agent-changed-{who}"));
        w.write("config/config.toml", EACH);
        let lines = |one: &str, rest: String| used(one) + if one == who { changes } else { "" } + &rest;
        let write = format!("echo hello > hello.txt\n{}", answer(REPORT));
        w.agent(&lines("plan", answer(CONTRACT)), &lines("write", write));
        w.reviewer(&lines("review", review("[]")));
        let (code, text) = w.gaia(&["run", "7"]);
        let why = format!("the model changed by itself, from claude-{who} to claude-all");
        assert!(code == Some(3) && text.contains(&why), "{who}: {text}");
        assert!(recorded(&w).last().unwrap().starts_with(&format!("{stage} claude-{who} ")), "{who}");
    }
}

#[test]
fn a_review_of_files_uses_the_options_of_the_review() {
    let w = World::new("agent-files");
    w.write("config/config.toml", EACH);
    w.reviewer(&(used("review") + &review("[]")));
    w.write("repo/hello.txt", "hello\n");
    w.git("repo", &["add", "-A"]);
    w.write("change", &format!("{}\n", w.git("repo", &["diff", "--cached", "--binary"])));
    w.git("repo", &["reset", "-q", "--hard"]);
    let [change, out] = ["change", "out.json"].map(|f| w.path(f).display().to_string());
    let files = ["--diff", &change, "--request", &change, "--contract", &change, "--report", &change];
    let (code, text) = w.gaia(&[&["review", "--base", "HEAD", "--output", &out], &files[..]].concat());
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(w.read("used"), "review claude-review medium\n".repeat(2));
}

#[test]
fn an_empty_model_or_effort_starts_nothing() {
    let w = World::new("agent-empty");
    for table in ["", "plan.", "write.", "review."] {
        for option in ["model", "effort"] {
            w.write("config/config.toml", &format!("{table}{option} = \" \""));
            let (code, said) = w.gaia(&["run", "7"]);
            assert!(
                code == Some(1) && said.contains(&format!("`{table}{option}` is empty")),
                "{table}{option}: {said}"
            );
        }
    }
    assert!(!w.path("state/created").exists() && !w.path("log").exists());
}
