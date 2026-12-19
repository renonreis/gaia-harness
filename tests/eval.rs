//! `gaia eval` from the command line, with a script in place of `claude`:
//! what it prints, what it writes and, above all, how it exits, since that
//! is what stops a pipeline.

#![cfg(unix)]

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use gaia::eval::report::{BASELINE, Report};
use gaia::git;

/// Writes `$ANSWER` to answer.txt and reports a call that cost 10 cents, with
/// a message that will do for any call. A card takes two. As Claude Code
/// does, it reports what the session cost so far.
/// `$EXTRA` is a command it also runs, and reports as a Bash call.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
[ -n "$LIMIT" ] && { echo '{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["usage limit reached"]}'; exit 1; }
here="$(dirname "$0")"
session="$here/session-$(basename "$PWD")"
case " $* " in *" --resume "*) ;; *) : > "$session" ;; esac
echo call >> "$session"
cost="0.$(wc -l < "$session" | tr -d ' ')0"
echo "$ANSWER" > answer.txt
sh -c "$EXTRA"
echo '{"type":"system","subtype":"init","session_id":"s-1","model":"fake-model","claude_code_version":"9.9.9"}'
echo '{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m1","usage":{"input_tokens":2},"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"'"$EXTRA"'"}}]}}'
echo '{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"t1"}]}}'
printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"num_turns":2,"total_cost_usd":'"$cost"',"session_id":"s-1","result":"Ran '"$EXTRA"'\nVERDICT: PASS","usage":{"input_tokens":2,"output_tokens":9}}'
"#;

struct Bench {
    home: tempfile::TempDir,
}

impl Bench {
    /// A repository with a suite of one case: the repository's own check only
    /// wants an answer, the acceptance wants the right one.
    fn new() -> Self {
        let bench = Self {
            home: tempfile::tempdir().unwrap(),
        };
        bench.write("bin/claude", FAKE_CLAUDE);
        let claude = bench.path("bin/claude");
        fs::set_permissions(claude, fs::Permissions::from_mode(0o755)).unwrap();

        bench.write("repo/gaia.toml", "checks = [\"true\"]\n");
        // These tests are about the eval, and run where there is no sandbox.
        bench.write(
            "repo/base/gaia.toml",
            "checks = [\"sh check.sh\"]\n[agent]\nsandbox = false\n",
        );
        bench.write("repo/base/check.sh", "test -s answer.txt\n");
        bench.write(
            "repo/suite/tasks.toml",
            "base = \"../base\"\n[[task]]\nid = \"answer\"\nkind = \"bug\"\n\
             difficulty = \"easy\"\ndepth = \"quick\"\nprompt = \"Write the answer\"\n",
        );
        let acceptance = "repo/suite/answer/acceptance/check.sh";
        bench.write(acceptance, "grep -q 42 answer.txt\n");
        git::init(&bench.path("repo"), "base").unwrap();
        bench
    }

    fn path(&self, name: &str) -> PathBuf {
        self.home.path().join(name)
    }

    fn write(&self, name: &str, content: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn eval(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let path = format!(
            "{}:{}",
            self.path("bin").display(),
            std::env::var("PATH").unwrap()
        );
        Command::new(env!("CARGO_BIN_EXE_gaia"))
            .args(["eval", "suite"])
            .args(args)
            .current_dir(self.path("repo"))
            .env("PATH", path)
            .env("GAIA_HOME", self.path("gaia-home"))
            .env("EXTRA", "true")
            .env_remove("GAIA_OTLP_ENDPOINT")
            .envs(env.iter().copied())
            .output()
            .unwrap()
    }

    /// The text of every file the evals left behind.
    fn written(&self) -> String {
        fn read(dir: &Path, all: &mut String) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    read(&path, all);
                } else {
                    all.push_str(&fs::read_to_string(path).unwrap());
                }
            }
        }
        let mut all = String::new();
        read(&self.path("repo/.gaia/evals"), &mut all);
        all
    }
}

fn printed(output: &Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    format!("{stdout}\n{stderr}")
}

// AC-10: this test and the ones after it run without --list, as before it.
#[test]
fn a_regression_against_the_baseline_exits_with_1() {
    let bench = Bench::new();

    let saved = bench.eval(&["--save-baseline"], &[("ANSWER", "42")]);
    assert!(saved.status.success(), "{}", printed(&saved));
    let baseline = Report::load(&bench.path("repo/suite").join(BASELINE)).unwrap();
    assert!(baseline.runs[0].resolved());
    assert_eq!(baseline.model, "fake-model");
    assert_eq!(baseline.runtime_version, "9.9.9");

    let same = bench.eval(&[], &[("ANSWER", "42")]);
    assert_eq!(same.status.code(), Some(0), "{}", printed(&same));
    assert!(printed(&same).contains("no regression"));

    // Wrong, yet good enough for the repository's own check: only the
    // acceptance tests can tell.
    let worse = bench.eval(&[], &[("ANSWER", "41")]);
    assert_eq!(worse.status.code(), Some(1), "{}", printed(&worse));
    let said = printed(&worse);
    assert!(said.contains("regression against the baseline"), "{said}");
    assert!(said.contains("passed but not right: 1/1"), "{said}");
}

#[test]
fn what_an_eval_leaves_behind_does_not_mark_the_next_as_dirty() {
    let bench = Bench::new();
    bench.eval(&[], &[("ANSWER", "42")]);
    bench.eval(&["--save-baseline"], &[("ANSWER", "42")]);
    let baseline = Report::load(&bench.path("repo/suite").join(BASELINE)).unwrap();
    let commit = git::head(&bench.path("repo")).unwrap();
    assert_eq!(baseline.gaia_commit, commit);
}

#[test]
fn a_change_to_a_protected_file_is_not_a_solution() {
    let bench = Bench::new();
    let env = [("ANSWER", "42"), ("EXTRA", "echo >> gaia.toml")];
    let output = bench.eval(&[], &env);
    let said = printed(&output);
    assert!(said.contains("`gaia.toml` may not be changed"), "{said}");
    assert!(said.contains("0/1"), "{said}");
}

#[test]
fn a_runtime_out_of_quota_is_inconclusive_and_never_becomes_a_baseline() {
    let bench = Bench::new();
    let output = bench.eval(&["--save-baseline"], &[("LIMIT", "1")]);
    assert_eq!(output.status.code(), Some(1));
    let said = printed(&output);
    assert!(
        said.contains("inconclusive") && said.contains("usage limit"),
        "{said}"
    );
    assert!(!bench.path("repo/suite").join(BASELINE).exists());
}

#[test]
fn the_total_ceiling_stops_the_eval_before_the_next_run() {
    let bench = Bench::new();
    let args = ["--repeat", "3", "--max-total-usd", "0.4"];
    let output = bench.eval(&args, &[("ANSWER", "42")]);
    assert_eq!(output.status.code(), Some(1));
    let said = printed(&output);
    // 30 cents, under the ceiling, then 60, over it.
    assert!(said.contains("resolved:             2/2"), "{said}");
    assert!(said.contains("total cost ceiling"), "{said}");
}

#[test]
fn a_planted_secret_reaches_neither_the_files_nor_the_collector() {
    let bench = Bench::new();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let collector = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let (mut seen, mut buffer) = (String::new(), [0; 65536]);
        while !(seen.contains("resourceSpans") && seen.ends_with('}')) {
            let read = stream.read(&mut buffer).unwrap();
            seen.push_str(&String::from_utf8_lossy(&buffer[..read]));
        }
        let reply = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}";
        stream.write_all(reply).unwrap();
        seen
    });

    // Built here because secret scanners flag one written out.
    let secret = format!("ghp_{}", "a1b2c3d4".repeat(5));
    let leak = format!("echo {secret} > notes.txt");
    let env = [
        ("ANSWER", "42"),
        ("EXTRA", leak.as_str()),
        ("GAIA_OTLP_ENDPOINT", endpoint.as_str()),
    ];
    let output = bench.eval(&[], &env);
    assert!(output.status.success(), "{}", printed(&output));

    let (files, sent) = (bench.written(), collector.join().unwrap());
    assert!(
        files.contains("notes.txt"),
        "the patch and the log are kept"
    );
    assert!(sent.contains("execute_tool Bash"), "{sent}");
    for text in [&files, &sent] {
        assert!(!text.contains(&secret), "the secret leaked");
        assert!(text.contains("[REDACTED]"));
    }
}

impl Bench {
    /// A second case, after the first in the manifest and before it by name.
    fn with_two_cases() -> Self {
        let bench = Self::new();
        let manifest = fs::read_to_string(bench.path("repo/suite/tasks.toml")).unwrap();
        let second = "[[task]]\nid = \"a-doc\"\nkind = \"docs\"\ndifficulty = \"medium\"\n\
                      depth = \"standard\"\nprompt = \"Document it\"\n";
        bench.write("repo/suite/tasks.toml", &format!("{manifest}{second}"));
        bench.write("repo/suite/a-doc/acceptance/check.sh", "true\n");
        bench
    }
}

// covers: AC-1, AC-2
#[test]
fn list_prints_one_aligned_line_per_case_in_the_order_of_the_manifest() {
    let bench = Bench::with_two_cases();
    let output = bench.eval(&["--list"], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", printed(&output));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "answer  bug   easy    quick\na-doc   docs  medium  standard\n"
    );
}

// covers: AC-3
#[test]
fn list_prints_only_the_named_cases_once_each_in_the_order_of_the_manifest() {
    let bench = Bench::with_two_cases();
    let one = bench.eval(&["--list", "--case", "a-doc"], &[]);
    assert_eq!(
        String::from_utf8_lossy(&one.stdout),
        "a-doc  docs  medium  standard\n"
    );
    let args = [
        "--list", "--case", "a-doc", "--case", "answer", "--case", "a-doc",
    ];
    let both = bench.eval(&args, &[]);
    assert_eq!(
        String::from_utf8_lossy(&both.stdout),
        "answer  bug   easy    quick\na-doc   docs  medium  standard\n"
    );
}

// covers: AC-4
#[test]
fn list_with_an_unknown_case_prints_nothing_and_exits_with_1() {
    let bench = Bench::new();
    let output = bench.eval(&["--list", "--case", "answer", "--case", "nope"], &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty(), "{}", printed(&output));
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("no case called \"nope\" in suite"), "{said}");
}

// covers: AC-5, AC-6
#[test]
fn list_calls_no_runtime_writes_nothing_and_reads_neither_baseline_nor_config() {
    let bench = Bench::new();
    bench.write("repo/suite/baseline.json", "broken");
    bench.write("repo/gaia.toml", "broken =");
    let trace = bench.path("called");
    let touch = format!("touch '{}'", trace.display());
    let output = bench.eval(&["--list"], &[("EXTRA", touch.as_str())]);
    assert_eq!(output.status.code(), Some(0), "{}", printed(&output));
    assert!(!trace.exists(), "the runtime was called");
    assert!(!bench.path("repo/answer.txt").exists());
    assert!(!bench.path("repo/.gaia").exists());
    assert!(!bench.path("gaia-home").exists(), "the ledger was touched");
    let baseline = fs::read_to_string(bench.path("repo/suite/baseline.json")).unwrap();
    assert_eq!(baseline, "broken");
}

// covers: AC-7
#[test]
fn list_of_a_suite_that_does_not_load_gives_the_error_a_run_gives() {
    type Spoil = fn(&Bench);
    let broken: [(&str, Spoil); 3] = [
        ("could not read", |bench| {
            fs::remove_file(bench.path("repo/suite/tasks.toml")).unwrap()
        }),
        ("invalid", |bench| {
            bench.write("repo/suite/tasks.toml", "nonsense =")
        }),
        ("no acceptance/", |bench| {
            fs::remove_dir_all(bench.path("repo/suite/answer/acceptance")).unwrap()
        }),
    ];
    for (expected, spoil) in broken {
        let bench = Bench::new();
        spoil(&bench);
        let listed = bench.eval(&["--list"], &[]);
        let run = bench.eval(&[], &[]);
        assert_eq!(listed.status.code(), Some(1));
        assert!(listed.stdout.is_empty(), "{}", printed(&listed));
        let said = String::from_utf8_lossy(&listed.stderr);
        assert!(said.contains(expected), "{said}");
        assert_eq!(said, String::from_utf8_lossy(&run.stderr));
    }
}

// covers: AC-8
#[test]
fn list_refuses_the_options_that_only_a_run_has() {
    let bench = Bench::new();
    let options: [&[&str]; 4] = [
        &["--save-baseline"],
        &["--repeat", "1"],
        &["--max-cost-usd", "1"],
        &["--max-total-usd", "1"],
    ];
    for option in options {
        let output = bench.eval(&[&["--list"], option].concat(), &[]);
        let said = printed(&output);
        assert_eq!(output.status.code(), Some(2), "{option:?}: {said}");
        assert!(said.contains("cannot be used with"), "{option:?}: {said}");
        assert!(!bench.path("repo/.gaia").exists());
    }
}

// covers: AC-9
#[test]
fn list_works_outside_a_git_repository() {
    let bench = Bench::new();
    fs::remove_dir_all(bench.path("repo/.git")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_gaia"))
        .args(["eval", "suite", "--list"])
        .current_dir(bench.path("repo"))
        .env("GIT_CEILING_DIRECTORIES", bench.home.path())
        .env("GAIA_HOME", bench.path("gaia-home"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", printed(&output));
    assert!(output.stdout.starts_with(b"answer"));
}

// covers: AC-11
#[test]
fn the_help_of_eval_says_that_list_runs_no_case() {
    let output = Command::new(env!("CARGO_BIN_EXE_gaia"))
        .args(["eval", "--help"])
        .output()
        .unwrap();
    let said = printed(&output);
    assert!(said.contains("--list"), "{said}");
    assert!(
        said.contains("Print the cases of the suite, one per line, and run none"),
        "{said}"
    );
}
