//! `gaia stop`: everything at work ends, and what was written stays.
mod common;
mod world;

use std::fs::{self, File};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};
use world::{CONTRACT, REPORT, World, answer};

const WRITES: &str = "echo hello > hello.txt; echo x >> \"$W/ready\"; sleep 60";
const CHANGE: &str =
    "diff --git a/hello.txt b/hello.txt\nnew file mode 100644\n--- /dev/null\n+++ b/hello.txt\n@@ -0,0 +1 @@\n+hello\n";

fn until(what: impl Fn() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed().as_secs() < 60, "it did not get there");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn ready(w: &World, many: usize) {
    until(|| fs::read_to_string(w.path("ready")).unwrap_or_default().lines().count() == many);
}

/// Puts a `gaia` where a program that it calls, with this in its arguments, does not answer, and then calls `gaia stop`,
/// which forces it to end. With `answers`, the program goes on during the request. Returns what each one said.
fn stuck(w: &World, args: &[&str], at: &str, answers: bool) -> [String; 2] {
    let slow = r#"S=$FAKE_GH/../slow; if [ -e "$S" ] && [[ "$*" == *"$(cat "$S")"* ]]; then echo >> "$S-now"
        while [ -e "$S" ] && kill -0 $PPID; do sleep 0.05; done; kill -0 $PPID || exit 1; fi"#;
    w.program("gh", &format!("{slow}\nexec {}/tests/fake/gh \"$@\"", common::project().display()));
    let _ = ["git", "bash"].map(|name| w.program(name, &format!("{slow}\nPATH=${{PATH#*:}} exec {name} \"$@\"")));
    w.write("slow", at);
    let start = |args: &[&str], limit: &str| {
        let mut c = w.command(args);
        c.env("GAIA_STOP_MS", limit).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
    };
    let one = start(args, if answers { "120000" } else { "2000" });
    until(|| w.path("slow-now").exists());
    let stop = start(&["stop"], "120000");
    if answers {
        until(|| File::open(w.path("state/locks/stop")).is_ok_and(|f| f.try_lock().is_err()));
        fs::remove_file(w.path("slow")).unwrap();
    }
    let said = [one, stop].map(said);
    let _ = ["slow", "slow-now"].map(|file| fs::remove_file(w.path(file)));
    said
}

fn said(child: Child) -> String {
    let o = child.wait_with_output().unwrap();
    String::from_utf8([o.stdout, o.stderr].concat()).unwrap()
}

fn stop(w: &World, limit: &str) -> (Option<i32>, String) {
    let o = common::run(w.command(&["stop"]).current_dir("/").env("GAIA_STOP_MS", limit), "");
    (o.status.code(), String::from_utf8([o.stdout, o.stderr].concat()).unwrap())
}

fn finishes(w: &World, log: &str) {
    w.agent("exit 1", &format!("[ \"$(cat hello.txt)\" = hello ] || exit 1\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7", "--attempts", "1"]);
    assert_eq!((code, w.log().as_str()), (Some(0), log), "{text}");
}

#[test]
fn two_tasks_writing_stop_with_a_last_copy_and_go_on_from_it() {
    let w = World::new("stop-two");
    w.program("tell", "echo \"$1\" >> \"$GAIA_STATE/../told\"");
    w.write("config/config.toml", "notify = [\"tell\"]");
    w.agent(&answer(CONTRACT), WRITES);
    let both = ["7", "8"].map(|issue| w.start(&["run", issue]));
    ready(&w, 2);
    let (code, text) = stop(&w, "120000");
    assert!(code == Some(0) && w.sandboxes() == 0 && !w.path("told").exists(), "{text}");
    both.into_iter().for_each(|mut child| assert_eq!(child.wait().unwrap().code(), Some(3)));
    let copies = w.runs(false).into_iter().filter_map(|run| fs::read_to_string(run.join("unfinished.diff")).ok());
    assert_eq!(copies.filter(|copy| copy.contains("+hello")).count(), 2);
    for issue in ["7", "8"] {
        let how =
            format!("Issue #{issue} of o/r stopped at the stage: execute\n  To go on, in {}", w.path("repo").display());
        assert!(text.contains(&format!("{how}: gaia run {issue}\n")), "{text}");
        let status = w.gaia(&["status", issue]).1;
        assert!(
            status.contains("State: interrupted (execute)")
                && status.contains("\nKind: interrupted\nReason: stopped by"),
            "{status}"
        );
    }
    finishes(&w, &format!("{} execute", w.log()));
}

#[test]
fn a_wait_for_ci_and_one_for_the_subscription_stop() {
    let w = World::new("stop-waits");
    w.write("gh/checks", &world::PASS.replace("pass", "pending"));
    let ci = w.command(&["run", "7"]).env("GAIA_POLL_MS", "600000").spawn().unwrap();
    until(|| w.path("gh/pr").exists());
    w.agent(r#"echo '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":99999999999}}'"#, "");
    let paused = w.start(&["run", "8"]);
    until(|| w.gaia(&["status", "8"]).1.contains("State: paused"));
    let (code, text) = stop(&w, "120000");
    assert!(code == Some(0) && text.contains("stage: ci") && text.contains("stage: plan"), "{text}");
    ["7", "8"].iter().for_each(|issue| assert!(w.gaia(&["status", issue]).1.contains("Reason: stopped by")));
    [ci, paused].into_iter().for_each(|mut child| assert_eq!(child.wait().unwrap().code(), Some(3)));
}

#[test]
fn nothing_starts_during_the_request_and_with_nothing_at_work_it_says_so() {
    let w = World::new("stop-request");
    let (code, text) = stop(&w, "120000");
    assert!(code == Some(0) && text.contains("No task and no review of files was at work"), "{text}");
    let request = File::create(w.path("state/locks/stop")).unwrap();
    request.lock().unwrap();
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(1) && text.contains("`gaia stop` is at work, so nothing was started"), "{text}");
    assert!(!w.path("log").exists() && !w.path("state/created").exists());
    drop(request);
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    let earlier = File::create(w.path("state/lock")).unwrap();
    earlier.lock().unwrap();
    let (code, text) = stop(&w, "300");
    assert!(code == Some(1) && text.contains("an earlier version of gaia is at work"), "{text}");
}

#[test]
fn a_gaia_that_does_not_answer_is_forced_to_end_and_goes_on_from_the_copy_before() {
    let w = World::new("stop-forced");
    // The search of the last copy takes 10 seconds, and nobody looks at the request during it.
    let copied = "until grep -qs +hello \"$W\"/state/runs/*/unfinished.diff; do sleep 0.05; done; touch \"$W/state/slow-search\"";
    w.agent(&answer(CONTRACT), &WRITES.replace("; echo x", &format!("; {copied}; echo x")));
    let mut child = w.command(&["run", "7"]).envs([("GAIA_COPY_MS", "300"), ("GAIA_STOP_MS", "4000")]).spawn().unwrap();
    ready(&w, 1);
    let (code, text) = stop(&w, "60000");
    assert_eq!((code, child.wait().unwrap().code(), w.sandboxes()), (Some(0), Some(3), 0), "{text}");
    assert!(w.gaia(&["status", "7"]).1.contains("\nKind: interrupted\nReason: forced to end by `gaia stop`"));
    fs::remove_file(w.path("state/slow-search")).unwrap();
    finishes(&w, "plan execute execute");
}

#[test]
fn a_review_of_files_stops_and_a_last_copy_with_the_token_is_not_kept() {
    let w = World::new("stop-token");
    w.reviewer("echo x >> \"$W/ready\"; sleep 60");
    w.agent(&answer(CONTRACT), &WRITES.replace("hello >", "MODEL-TOKEN >"));
    w.write("change.diff", CHANGE);
    let (change, out) = (w.path("change.diff").display().to_string(), w.path("out.json").display().to_string());
    let files = ["--base", "HEAD", "--diff", &change, "--request", &change, "--contract", &change, "--report", &change];
    let mut review = w.command(&[&["review", "--output", &out], &files[..]].concat());
    let review = review.stderr(Stdio::piped()).spawn().unwrap();
    let task = w.start(&["run", "7"]);
    ready(&w, 2);
    let (code, text) = stop(&w, "120000");
    assert!(code == Some(0) && w.sandboxes() == 0, "{text}");
    for text in [text, said(review), w.read("out.json")] {
        assert!(text.contains("it starts over") && text.contains("with a new --output"), "{text}");
    }
    assert_eq!({ task }.wait().unwrap().code(), Some(3));
    let o = std::process::Command::new("grep").args(["-rl", "MODEL-TOKEN"]).arg(w.path("state")).output().unwrap();
    assert_eq!(String::from_utf8(o.stdout).unwrap(), "");
}

const ADJUST: [&str; 6] = ["correct", "7", "Also say bye", "--why", "it is polite", "--apply"];

#[test]
fn an_adjustment_is_asked_for_again_only_if_it_was_not_recorded() {
    let w = World::new("stop-adjust");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    w.write("gh/mergeable", "UNKNOWN\nUNKNOWN\n");
    let mut waits = w.command(&ADJUST);
    let waits = waits.env("GAIA_POLL_MS", "3000").stderr(Stdio::piped()).spawn().unwrap();
    until(|| w.read("gh/mergeable") == "UNKNOWN\n");
    let normal = [stop(&w, "120000").1, said(waits)];
    fs::remove_file(w.path("gh/mergeable")).unwrap();
    for text in [normal, stuck(&w, &ADJUST, "repo view", false), stuck(&w, &ADJUST, "pr view", false)].concat() {
        assert!(text.contains("before it was recorded") && text.contains("gaia correct 7 ... --apply"), "{text}");
        assert!(!text.contains("gaia run 7") && !text.contains("done"), "{text}");
    }
    for text in stuck(&w, &ADJUST, "+refs/tags", false) {
        assert!(text.contains("gaia run 7\n") && !text.contains("--apply"), "{text}");
    }
    assert!(w.gaia(&["status", "7"]).1.contains("State: interrupted (plan)"));
}

#[test]
fn a_gaia_forced_before_its_task_says_so_next_to_another_at_work() {
    let w = World::new("stop-early");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    w.agent(&answer(CONTRACT), WRITES);
    for (n, at) in ["repo view", "+refs/tags"].iter().enumerate() {
        let other = w.start(&["run", "8"]);
        ready(&w, n + 1);
        let [own, all] = stuck(&w, &["run", "7"], at, false);
        assert_eq!({ other }.wait().unwrap().code(), Some(3));
        for text in [&own, &all] {
            assert!(text.contains("A gaia that had not started its task, issue #7, was stopped"), "{text}");
        }
        assert!(all.contains("Issue #8 of o/r stopped at") && !all.contains("Issue #7 of"), "{all}");
    }
}

#[test]
fn a_review_forced_before_its_lock_needs_a_new_output() {
    let w = World::new("stop-review");
    w.agent(&answer(CONTRACT), WRITES);
    let task = w.start(&["run", "7"]);
    ready(&w, 1);
    let files =
        "review --base HEAD --diff check.sh --request check.sh --contract check.sh --report check.sh --output out";
    for text in stuck(&w, &files.split(' ').collect::<Vec<_>>(), "&& fits", false) {
        assert!(text.contains("with a new --output"), "{text}");
    }
    assert!(w.path("repo/out").exists());
    assert_eq!({ task }.wait().unwrap().code(), Some(3));
}

#[test]
fn a_gaia_that_ends_by_itself_was_not_stopped() {
    let w = World::new("stop-ended");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    for (state, args, why) in [("MERGED", &ADJUST[..], "already merged"), ("CLOSED", &["run", "7"], "was closed")] {
        w.write("gh/state", state);
        let [own, all] = stuck(&w, args, "pr view", true);
        assert!(own.contains(why) && all.contains("Issue #7 ended by itself"), "{own}\n{all}");
        assert!(!all.contains("was stopped") && !all.contains("again"), "{all}");
    }
}
