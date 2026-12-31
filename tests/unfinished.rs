//! What an attempt had written when something cut it.
mod common;
mod world;

use std::fs;
use world::{CONTRACT, REPORT, World, answer};

const RUN: [&str; 2] = ["run", "7"];
const BRANCH: &str = "gaia/7-say-hello";

/// Lines of a fake agent that wait until the copy has this text.
fn until_copied(text: &str) -> String {
    format!("until grep -qs '{text}' \"$W\"/state/runs/*/unfinished.diff; do sleep 0.05; done\n")
}

/// A project where `gaia` was killed after the agent ran these lines.
fn killed(name: &str, lines: &str) -> World {
    let w = World::new(name);
    kill(&w, lines);
    w
}

fn kill(w: &World, lines: &str) {
    w.agent(&answer(CONTRACT), &format!("{lines}\ntouch \"$W/writing\"; sleep 60"));
    let _ = fs::remove_file(w.path("writing"));
    w.kill_command(w.command(&RUN).env("GAIA_COPY_MS", "300"));
}

/// The copies that a next attempt could start from.
fn copies(w: &World) -> Vec<String> {
    w.runs(false).iter().filter_map(|run| fs::read_to_string(run.join("unfinished.diff")).ok()).collect()
}

fn last_request(w: &World) -> String {
    fs::read_to_string(w.runs(false).pop().unwrap().join("request.md")).unwrap()
}

/// An agent that only gets to the end if it starts from `hello.txt` already written.
fn goes_on() -> String {
    format!("[ \"$(cat hello.txt)\" = hello ] || exit 1\n{}", answer(REPORT))
}

/// The next `gaia run`, with this agent, gets to the end after these uses of it.
fn finishes(w: &World, lines: &str, log: &str) -> String {
    w.agent("exit 1", lines);
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str()), (Some(0), log), "{text}");
    text
}

#[test]
fn a_killed_gaia_goes_on_from_what_was_written() {
    let w = killed("unfinished-killed", &format!("echo hello > hello.txt\n{}", until_copied("+hello")));
    let text = finishes(&w, &goes_on(), "plan execute execute");
    assert!(text.contains("Going on from what was written") && last_request(&w).contains("<unfinished>"), "{text}");
    assert_eq!(w.reviews(), 1, "it goes through the review like any other");
    let diffs = w.read("state/diffs");
    assert!(diffs.starts_with("copy\n") && diffs.ends_with("\ndiff\n"), "a copy has a sandbox of its own: {diffs}");
    assert_eq!(w.git("origin.git", &["show", &format!("{BRANCH}:hello.txt")]), "hello");
}

#[test]
fn what_was_written_still_has_to_pass_the_checks_and_is_not_used_after_that() {
    let w = killed("unfinished-checks", &format!("echo bye > hello.txt\n{}", until_copied("+bye")));
    let lines = "cat hello.txt >> \"$W/seen\"; [ ! -e \"$W/seen2\" ] || echo hello > hello.txt; touch \"$W/seen2\"";
    let text = finishes(&w, &format!("{lines}\n{}", answer(REPORT)), "plan execute execute execute");
    assert_eq!(text.matches("Going on from what was written").count(), 1, "{text}");
    assert_eq!(w.read("seen"), "bye\nbye\n", "the last one starts from the change that failed, as before");
    assert!(!last_request(&w).contains("<unfinished>"));
}

#[test]
fn a_pause_of_the_subscription_keeps_what_was_written() {
    let w = World::new("unfinished-pause");
    let limit = r#"echo '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1}}'"#;
    let first = format!("if [ ! -e \"$W/once\" ]; then touch \"$W/once\"; echo hello > hello.txt; {limit}; exit; fi\n");
    w.agent(&answer(CONTRACT), &(first + &goes_on()));
    let (code, text) = w.gaia(&["run", "7", "--attempts", "1"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
    assert!(last_request(&w).contains("broken on purpose"));
}

#[test]
fn a_copy_that_fails_or_has_the_token_does_not_replace_the_good_one() {
    let failed = |text: &str| until_copied(text).replace("unfinished.diff", "unfinished-error.txt");
    // Git writes a file with a zero byte encoded, so the token would not be seen in the change itself.
    let binary = "printf 'MODEL-TOKEN\\0' > \"$W/binary\"; mv \"$W/binary\" binary; echo bye > hello.txt\n";
    let (token, large) = (failed("the token of the model"), failed("the change is too large"));
    let good = format!("echo hello > hello.txt\n{}", until_copied("+hello"));
    let w = killed("unfinished-token", &format!("{good}{binary}{token}touch \"$W/state/large\"\n{large}"));
    let kept = copies(&w);
    assert!(kept.len() == 1 && kept[0].contains("+hello") && !kept[0].contains("binary"), "{kept:?}");
    fs::remove_file(w.path("state/large")).unwrap();
    finishes(&w, &goes_on(), "plan execute execute");
}

#[test]
fn a_crash_during_the_search_does_not_leave_the_token_behind() {
    // In a copy while it writes, and in what it hands in: then there is no copy, as the default time is longer.
    crash_during_the_search("copy", "sleep 60", "300");
    crash_during_the_search("end", &answer(REPORT), "600000");
}

fn crash_during_the_search(name: &str, then: &str, every: &str) {
    let w = World::new(&format!("unfinished-search-{name}"));
    w.write("state/slow-search", "");
    w.agent(&answer(CONTRACT), &format!("echo MODEL-TOKEN > hello.txt\n{then}"));
    w.kill_command(w.command(&RUN).env("GAIA_COPY_MS", every));
    w.write("state/runs/older/unfinished/added", "MODEL-TOKEN");
    let with_token = || {
        let o = std::process::Command::new("grep").args(["-rl", "MODEL-TOKEN"]).arg(w.path("state/runs")).output();
        assert_eq!(w.worktrees(), 0, "it is not there either");
        String::from_utf8(o.unwrap().stdout).unwrap()
    };
    assert_eq!(with_token().lines().count(), 2, "{}", with_token());
    fs::remove_file(w.path("state/slow-search")).unwrap();
    // Even when nothing else can be cleaned up yet.
    w.write("state/docker-down", "");
    assert_eq!((w.gaia(&RUN).0, with_token().as_str()), (Some(1), ""));
    fs::remove_file(w.path("state/docker-down")).unwrap();
    fs::remove_dir_all(w.path("state/runs/older")).unwrap();
    finishes(&w, &format!("echo hello > hello.txt\n{}", answer(REPORT)), "plan execute execute");
}

#[test]
fn a_change_with_the_token_leaves_nothing_and_what_the_person_did_in_the_worktree_stays() {
    let w = World::new("unfinished-refused");
    w.cut_checks("hello.txt", "touch \"$W/writing\"; sleep 60");
    w.kill_while_writing(&RUN);
    w.write("state/worktrees/o-r-7/mine.txt", "mine");
    w.agent("exit 1", &format!("echo MODEL-TOKEN > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&RUN);
    assert!(code == Some(3) && text.contains("the model token showed up in the change"), "{text}");
    assert_eq!(w.read("state/worktrees/o-r-7/mine.txt"), "mine");
    let o = std::process::Command::new("grep").args(["-rl", "MODEL-TOKEN"]).arg(w.path("state")).output();
    assert_eq!(String::from_utf8(o.unwrap().stdout).unwrap(), "");
    w.agent("exit 1", &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (_, text) = w.gaia(&RUN);
    assert!(text.contains("has changes that gaia did not make") && w.path("state/worktrees/o-r-7/mine.txt").exists());
}

#[test]
fn a_crash_while_the_sandbox_is_removed_does_not_lose_what_was_handed_in() {
    let w = World::new("unfinished-destroy");
    let last = format!("echo hello > hello.txt; touch \"$W/state/slow-destroy\"\n{}", answer(REPORT));
    w.agent(&answer(CONTRACT), &last);
    w.kill_while_writing(&RUN);
    fs::remove_file(w.path("state/slow-destroy")).unwrap();
    assert_eq!(copies(&w).len(), 1);
    finishes(&w, &goes_on(), "plan execute execute");
}

#[test]
fn what_was_written_before_the_model_changed_is_used_too() {
    let w = killed("unfinished-waiting", &format!("echo half > hello.txt\n{}", until_copied("+half")));
    let other = r#"echo '{"type":"assistant","message":{"model":"claude-other"}}'; sleep 1"#;
    let more = format!("[ \"$(cat hello.txt)\" = half ] && echo hello > hello.txt\n{}", until_copied("+hello"));
    w.agent("exit 1", &(more + other));
    let o = common::run(w.command(&RUN).env("GAIA_COPY_MS", "300"), "");
    let text = String::from_utf8(o.stderr).unwrap();
    assert!(o.status.code() == Some(3) && text.contains("the model changed by itself"), "{text}");
    let text = finishes(&w, &goes_on(), "plan execute execute execute");
    assert!(text.contains("Going on from what was written"), "{text}");
}

#[test]
fn a_copy_that_does_not_apply_anymore_does_not_hold_the_task() {
    let w = killed("unfinished-broken", &format!("echo hello > hello.txt\n{}", until_copied("+hello")));
    let file = w.runs(false).pop().unwrap().join("unfinished.diff");
    // Git applies the first file, leaves out the one that was cut short and ends well.
    let extra = "diff --git a/extra.txt b/extra.txt\nnew file mode 100644\n--- /dev/null\n+++ b/extra.txt\n@@ -0,0 +1 @@\n+extra\n";
    let cut = "diff --git a/b b/b\nnew file mode 100644\nindex 0000000..1111111\nGIT binary patch\nliteral 9\n";
    fs::write(&file, format!("{extra}{cut}")).unwrap();
    let clean = format!("[ -z \"$(git status --porcelain)\" ] || exit 1\necho hello > hello.txt\n{}", answer(REPORT));
    let text = finishes(&w, &clean, "plan execute execute");
    assert!(text.contains("does not apply, so this attempt starts without it"), "{text}");
    assert!(!last_request(&w).contains("<unfinished>"));
    assert!(!file.exists() && file.with_extension("not-applied").exists());
}

#[test]
fn a_crash_before_the_first_copy_goes_on_from_the_one_before() {
    let w = killed("unfinished-twice", &format!("echo hello > hello.txt\n{}", until_copied("+hello")));
    // No copy of this attempt is possible.
    w.write("state/large", "");
    kill(&w, "");
    fs::remove_file(w.path("state/large")).unwrap();
    finishes(&w, &goes_on(), "plan execute execute execute");
}

#[test]
fn what_cuts_the_checks_does_not_lose_what_the_agent_handed_in() {
    // There is no copy while it writes: the default time between two is longer than this test.
    for (name, cut, code, log) in [
        ("crash", "touch \"$W/writing\"; sleep 60", None, "plan execute execute"),
        ("disk", "echo 3 > \"$W/state/disk\"; sleep 60", Some(3), "plan execute execute"),
        ("time", "sleep 60", Some(3), "plan plan execute execute"),
        // It passed and was saved, and then the sandboxes could not be removed.
        ("end", "touch \"$W/state/docker-down\"", Some(1), "plan execute"),
    ] {
        let w = World::new(&format!("unfinished-checks-{name}"));
        w.cut_checks("hello.txt", cut);
        if name == "time" {
            w.agent("touch \"$W/writing\"; sleep 60", "");
            w.kill_while_writing(&RUN);
            w.agent(&answer(CONTRACT), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
            w.used(2670);
        }
        match code {
            None => w.kill_while_writing(&RUN),
            _ => assert_eq!(w.gaia(&RUN).0, code, "{name}"),
        }
        w.goes_on_after_cut_checks("hello.txt", log);
        assert_eq!(copies(&w).len(), usize::from(name != "end"), "{name}: what was checked is already in the task");
    }
}

#[test]
fn what_was_written_may_be_why_the_packages_do_not_install() {
    let w = World::new("unfinished-install");
    w.write("repo/package.json", r#"{"packageManager":"pnpm@11.1.0"}"#);
    w.write("repo/pnpm-lock.yaml", "");
    w.program("pnpm", "test ! -e broken");
    w.commit("chore: packages");
    kill(&w, &format!("echo hello > hello.txt; touch broken\n{}", until_copied("b/broken")));
    finishes(&w, &format!("rm broken\n{}", goes_on()), "plan execute execute");
}

/// The real layer, with a Docker that keeps names unique and a sandbox that fails to start once.
#[test]
fn a_copy_that_could_not_start_does_not_get_in_the_way_of_the_next_one() {
    let folder = common::Folder::new("unfinished-leftover");
    let script = r#". "$0"; cd "$1"; copy_in() { :; }; run_in() { :; }
        docker() { case $1 in info) echo 4 8589934592 ;; run) [ ! -e box ] && touch box ;; rm) rm -f box ;; esac; }
        verify() { [ -e once ] || { touch once; die "inspect failed"; }; }
        (get_diff agent /dev/null) && exit 1; [ -e box ] || exit 2; (get_diff agent /dev/null) && [ ! -e box ]"#;
    let layer = common::project().join("sandbox/lib.sh");
    let o = common::run(std::process::Command::new("bash").args(["-c", script]).arg(layer).arg(&folder.0), "");
    assert!(o.status.success(), "{:?} {}", o.status, String::from_utf8_lossy(&o.stderr));
}

#[test]
fn without_time_the_task_waits_and_the_person_gives_it_fifteen_minutes_from_the_copy() {
    let w = killed("unfinished-time", &format!("echo hello > hello.txt\n{}", until_copied("+hello")));
    w.used(1500);
    let (code, text) = w.gaia(&["run", "7", "--minutes", "20"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute"), "a lower limit does not give more: {text}");
    assert!(text.contains("There is time without the lower --minutes"), "{text}");
    w.used(2700);
    let (code, text) = w.gaia(&["run", "7", "--minutes", "0"]);
    assert!(code == Some(3) && text.contains("with up to 15 more minutes: gaia run 7"), "{text}");
    // The first version uses them. With a pull request open, they are not for the fix of a failure in CI.
    w.write("gh/checks", &world::PASS.replace("pass", "fail"));
    w.agent("exit 1", &goes_on());
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str(), w.reviews()), (Some(3), "plan execute execute", 1), "{text}");
    assert!(text.contains("Up to 15 minute(s) for this task") && text.contains("Going on from"), "{text}");
    assert!(text.contains("the limit of 45 minute(s)") && text.contains("gaia correct 7"), "{text}");
}

#[test]
fn a_full_computer_makes_the_task_wait_and_does_not_use_the_agent_again() {
    let w = World::new("unfinished-disk");
    let full = format!("echo hello > hello.txt\n{}echo 3 > \"$W/state/disk\"; sleep 60", until_copied("+hello"));
    w.agent(&answer(CONTRACT), &full);
    for _ in 0..2 {
        let o = common::run(w.command(&RUN).env("GAIA_COPY_MS", "300"), "");
        let text = String::from_utf8(o.stderr).unwrap();
        assert_eq!((o.status.code(), w.log().as_str()), (Some(3), "plan execute"), "{text}");
        assert!(text.contains("no disk left is free on this computer") && text.contains("Free some space"), "{text}");
    }
    fs::remove_file(w.path("state/disk")).unwrap();
    finishes(&w, &goes_on(), "plan execute execute");
}

#[test]
fn a_difference_that_does_not_fit_in_its_memory_says_so_and_the_last_copy_is_used() {
    let w = World::new("unfinished-memory");
    let first = format!("echo hello > hello.txt\n{}{}", until_copied("+hello"), answer(REPORT));
    w.agent(&answer(CONTRACT), &first);
    w.write("state/no-memory", "");
    let o = common::run(w.command(&RUN).env("GAIA_COPY_MS", "300"), "");
    let text = String::from_utf8(o.stderr).unwrap();
    assert!(o.status.code() == Some(1) && text.contains("gaia: all of its 1 MB of memory\n"), "{text}");
    fs::remove_file(w.path("state/no-memory")).unwrap();
    finishes(&w, &goes_on(), "plan execute execute");
}

#[test]
fn an_interruption_does_not_give_more_attempts_to_the_contract() {
    let w = World::new("unfinished-plan");
    let wrong = answer(&CONTRACT.replace(r#""criteria":["it says hello"]"#, r#""criteria":[]"#));
    // The first one is wrong, and `gaia` dies during the second, which does not count.
    w.agent(
        &format!("[ -e \"$W/once\" ] && {{ touch \"$W/writing\"; sleep 60; }}\ntouch \"$W/once\"\n{wrong}"),
        "exit 1",
    );
    w.kill_while_writing(&RUN);
    w.agent(&wrong, "exit 1");
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan plan plan"), "only one was left: {text}");
    assert!(
        last_request(&w).contains("at least one criterion"),
        "it is told what was wrong before the crash: {}",
        last_request(&w)
    );
    // As if `gaia` had died right after the second wrong one, before the task was left waiting.
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    record.execute("UPDATE tasks SET state = 'running', reason = ''", []).unwrap();
    let (code, text) = w.gaia(&RUN);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan plan plan"), "{text}");
    assert!(text.contains("the contract came out wrong twice"), "{text}");
}
