//! What each file of configuration accepts, and that the pages have it.
mod common;
mod world;

use std::fs;
use world::{CONTRACT, REPORT, World, answer};

/// The option names come from the program, which lists them when it refuses an unknown one.
fn check<T: serde::de::DeserializeOwned>(file: &str, section: &str) {
    let load = |text: &str| toml::from_str::<T>(text).err().map(|e| e.to_string());
    assert_eq!(load(&section.split('`').filter(|c| c.contains(" = ")).collect::<Vec<_>>().join("\n")), None, "{file}");
    for table in ["", "limits."] {
        let refusal = load(&format!("{table}unknown = 1")).unwrap();
        let known = refusal.split_once("expected one of ").unwrap().1.split('`').skip(1).step_by(2);
        let missing = |o: &&str| *o != "limits" && !section.contains(&format!("`{table}{o} = "));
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
        check::<gaia::config::Project>("gaia.toml", project);
        check::<gaia::config::Personal>("config.toml", personal);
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
fn the_number_that_asks_to_split_is_400_unless_the_person_says_otherwise() {
    use gaia::config::Personal;
    let read = |text: &str| toml::from_str::<Personal>(text).map(|p| (p.split_above(), p.limits.lines));
    assert_eq!(read("").unwrap(), (400, None));
    assert_eq!(read("limits.lines = 5000").unwrap(), (400, Some(5000)), "apart from the limit");
    assert_eq!(read("split_above = 90").unwrap(), (90, None));
    for wrong in ["-1", "1.5", "\"400\""] {
        assert!(read(&format!("split_above = {wrong}")).is_err(), "{wrong}");
    }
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
