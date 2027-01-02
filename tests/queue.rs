//! `gaia queue`, always at a real terminal that nobody answers.
mod common;
mod world;

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, fs::File};
use world::{CONTRACT, ISSUE, REPORT, World, answer, sized};

const READING: &str = r#"echo '{"type":"rate_limit_event","rate_limit_info":{"unifiedWindows":{"five_hour":{"utilization":0.1},"seven_day":{"utilization":0.1}}}}'"#;
const NOTHING: &str = "there is no new issue";

/// The text of the issue says what the agent does. Each pull request is merged at once, unless `gh/view` says otherwise.
fn world(name: &str, reading: &str) -> World {
    let w = World::new(name);
    w.write("gh/view", "MERGED");
    w.program("tell", "echo \"$1\" >> \"$GAIA_STATE/../told\"");
    let projects = format!("projects = [\"/gone\", \"{0}other\", \"{0}repo\"]", w.path("").display());
    w.write("config/config.toml", &format!("notify = [\"tell\"]\n{projects}"));
    agent(&w, reading);
    w
}

fn agent(w: &World, reading: &str) {
    let asks = CONTRACT.replace("\"questions\":[]", r#""questions":[{"question":"Blue?","recommendation":"Yes"}]"#);
    let (asks, plan) = (answer(&asks.replace("Questions\\nNone.", "Questions\\nBlue?")), answer(CONTRACT));
    let limit = r#"echo '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected"}}'"#;
    let asks = format!("grep -q '  Answer: ' $W/state/runs/$GAIA_RUN/request.md || {{ {asks}exit; }}");
    let does = format!("*fails*) exit 1 ;; *limits*) {limit}; exit ;; *asks*) {asks} ;; esac\n{plan}");
    let write = format!("echo hello > hello.txt; echo x >> \"$W/writing\"\n{}", answer(REPORT));
    w.agent(&format!("{reading}\ncase $(grep '^it ' $W/state/runs/$GAIA_RUN/request.md) in {does}"), &write);
}

/// The approved issues of a project, such as `7 02 it asks`: the number, the day of the approval and the text.
fn ready(w: &World, project: &str, issues: &str) {
    let mut all = vec![];
    for issue in issues.split(", ").filter(|i| !i.is_empty()) {
        let [n, day, text] = issue.splitn(3, ' ').collect::<Vec<_>>()[..] else { panic!("{issue}") };
        let issue = ISSUE.replace("01-02", &format!("01-{day}")).replace("Say hello in hello.txt.", text);
        w.write(&format!("gh/issue-{n}.json"), &issue);
        let node = issue.split_once("\"issue\":{").unwrap().1.strip_suffix("}}}").unwrap();
        let actor = format!("\"actor\":{{\"login\":\"{}\"", if text == "stranger" { "you" } else { "me" });
        all.push(format!("{{\"number\":{n},{}", node.replace("\"actor\":{\"login\":\"me\"", &actor)));
    }
    let start = "[{\"data\":{\"viewer\":{\"login\":\"me\"},\"repository\":{\"issues\":{\"nodes\":[";
    w.write(&format!("gh/issue-{project}.json"), &format!("{start}{}]}}}}}}}}]", all.join(",")));
}

fn start(w: &World) -> Child {
    let (c, gaia) = (w.command(&[]), env!("CARGO_BIN_EXE_gaia"));
    let line = format!("exec '{gaia}' queue");
    let mac = cfg!(target_os = "macos");
    let args = if mac { ["-q", "/dev/null", "sh", "-c", &line] } else { ["-q", "-e", "-c", &line, "/dev/null"] };
    let mut s = Command::new("script");
    s.args(args).env_clear().envs(c.get_envs().filter_map(|(k, v)| Some((k, v?)))).env("GAIA_POLL_MS", "50");
    s.stdin(Stdio::piped()).stdout(File::create(w.path("said")).unwrap()).stderr(Stdio::null());
    s.env("GAIA_STOP_MS", "20000").current_dir(w.path("")).spawn().unwrap()
}

fn until(w: &World, file: &str, text: &str) {
    let start = Instant::now();
    while !fs::read_to_string(w.path(file)).unwrap_or_default().contains(text) {
        // Some computers take long: the first test here has three tasks in a row.
        let late = start.elapsed().as_secs() > 60 && w.gaia(&["stop"]).0.is_some(); // The queue must not outlive the test.
        assert!(!late, "no {text:?} in: {}", w.read(file));
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Kills this `gaia` while its agent writes.
fn kill(w: &World, args: &[&str]) {
    let _ = fs::remove_file(w.path("writing"));
    w.agent(&answer(CONTRACT), "touch \"$W/writing\"; sleep 60");
    w.kill_while_writing(args);
}

fn sql(w: &World, text: &str) {
    rusqlite::Connection::open(w.path("state/gaia.db")).unwrap().execute(text, []).unwrap();
}

/// The issues that it took, in order, with a + if it went on, until it said this, and all that it said. Then it ends.
fn takes(w: &World, mut queue: Child, text: &str) -> (String, String) {
    until(w, "said", text);
    assert_eq!(w.gaia(&["stop"]).0, Some(0));
    assert!(!queue.wait().unwrap().success());
    let said = w.read("said");
    let taken = said.lines().filter_map(|l| l.trim().strip_prefix("The queue "));
    let number = |l: &str| l.replace("takes issue #", "").replace("goes on with issue #", "+").replace(" of o/r", "");
    (taken.map(number).collect::<Vec<_>>().join(" "), said)
}

#[test]
fn listed_projects_go_from_the_first_approval_and_one_that_cannot_be_read_is_named() {
    let w = world("queue-order", READING);
    w.git("", &["clone", "-q", "origin.git", "other"]);
    for (k, v) in [("user.name", "Me"), ("user.email", "me@users.noreply.github.com")] {
        w.git("other", &["config", k, v]);
    }
    w.write("gh/name-other", "o/other");
    ready(&w, "repo", "7 05 a, 8 03 a, 9 02 stranger");
    ready(&w, "other", "5 04 a");
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert_eq!(taken, "8 5 of o/other 7", "{said}");
    assert!(said.contains("/gone could not be read") && said.contains("#9 of o/r was skipped: it was marked"));
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    let ended = "SELECT group_concat(issue || ' ' || state || ' ' || coalesce(pr, 'no pull request'), ', ') FROM tasks";
    let ended = record.query_row(ended, [], |r| r.get::<_, String>(0)).unwrap();
    let pr = "done https://github.com/o/r/pull/9";
    assert_eq!(ended, format!("8 {pr}, 5 {pr}, 7 {pr}"), "{said}");
}

#[test]
fn every_task_of_the_queue_has_the_memory_that_the_queue_started_with() {
    let w = world("queue-memory", READING);
    let config = w.read("config/config.toml");
    w.write("config/config.toml", &format!("{config}\nmemory = \"5g\"\n"));
    let write = format!("sed -i.old s/5g/9g/ \"$W/config/config.toml\"\necho hello > hello.txt\n{}", answer(REPORT));
    w.agent(&format!("{READING}\ncat \"$W/state/locks/place-0\" >> \"$W/places\"\n{}", answer(CONTRACT)), &write);
    ready(&w, "repo", "7 01 a, 8 02 a");
    assert_eq!(takes(&w, start(&w), NOTHING).0, "7 8");
    assert!(w.read("config/config.toml").contains("9g"), "it changed between the two");
    assert!(w.read("state/sizes").lines().all(|one| one.ends_with(" 5g")), "{}", w.read("state/sizes"));
    assert_eq!(w.read("places").matches(r#""memory":"5g""#).count(), 2, "what another gaia counts on");
}

#[test]
fn a_question_does_not_block_two_failures_stop_it_and_only_a_new_approval_may_bring_an_issue_back() {
    let w = world("queue-failures", READING);
    // A failure before the record, and then the same with another approval of one of them.
    let good = ("checks = [\"sh check.sh\"]", "11 01 a, 12 09 a, 13 03 a", NOTHING, "13 12");
    for (toml, issues, text, expected) in [("wrong", "11 01 a, 12 02 a, 13 03 a", "two tasks failed", "11 12"), good] {
        w.write("repo/gaia.toml", toml);
        w.commit("test: another configuration");
        ready(&w, "repo", issues);
        assert_eq!(takes(&w, start(&w), text).0, expected);
    }

    ready(&w, "repo", "1 01 it asks, 2 02 it fails, 3 03 a, 4 04 it fails, 7 07 a");
    assert_eq!(takes(&w, start(&w), "3 things wait for you").0, "1 2 3 4");
    assert!(["1", "2", "4"].iter().all(|n| w.gaia(&["cancel", n]).0 == Some(0)), "what is cancelled waits for nothing");
    let issues = "5 05 SECRET, 6 06 it fails, 8 06 it fails, 7 07 a";
    ready(&w, "repo", &issues.replace("SECRET", &["gh", "p_", &"a".repeat(36)].concat()));
    assert_eq!(takes(&w, start(&w), "two tasks failed in a row").0, "5 6 8");
    assert_eq!(w.gaia(&["cancel", "8"]).0, Some(0));
    let (told, all) = (w.read("told"), ["#1 waiting: Blue?", "#2 failed", "#5 waits for you", "The queue stopped"]);
    assert!(all.iter().all(|text| told.contains(text)), "{told}");
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert!(taken == "7" && said.contains("#5 of o/r was skipped: no task began") && !said.contains("#3"), "{said}");

    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    let states = "CASE issue WHEN 4 THEN 'stopped' WHEN 6 THEN 'cancelled' WHEN 2 THEN 'failed' ELSE 'done' END";
    let pr = "CASE issue WHEN 7 THEN 'unreadable' WHEN 2 THEN NULL ELSE 'url' END";
    record.execute(&format!("UPDATE tasks SET state = {states}, pr = {pr}"), []).unwrap();
    w.write("gh/state", "MERGED");
    ready(&w, "repo", "2 02 it fails, 3 08 new, 4 08 new, 6 08 new, 7 08 new");
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert!(taken == "3" && said.contains("starting a new task"), "{said}");
    let skipped = |n, why| said.contains(&format!("#{n} of o/r was skipped: {why}"));
    assert!(skipped(2, "its task is failed") && skipped(4, "its task is stopped"), "{said}");
    assert!(skipped(6, "its task is cancelled") && skipped(7, "unreadable could not be read"), "{said}");
}

#[test]
fn a_task_that_looks_too_large_waits_and_the_next_issue_starts() {
    let w = world("queue-split", READING);
    let large = answer(&sized(CONTRACT, 900));
    let request = "$W/state/runs/$GAIA_RUN/request.md";
    let plan = format!("{READING}\nif grep -q '^it is large' {request}; then\n{large}else\n{}fi", answer(CONTRACT));
    w.agent(&plan, &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    ready(&w, "repo", "1 01 it is large, 2 02 it is large, 3 03 a");
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert_eq!(taken, "1 2 3", "{said}");
    assert_eq!(w.log(), "plan plan plan execute", "only the small one is written");
    assert!(w.read("told").contains("#1 waiting: This task looks too large"), "{}", w.read("told"));

    // After the answers, one goes on from its contract and the other one is over, and does not count as waiting.
    assert_eq!(w.gaia(&["answer", "1", "whole"]).0, Some(0));
    assert_eq!(w.gaia(&["answer", "2", "split"]).0, Some(0));
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert_eq!((taken.as_str(), w.log().as_str()), ("+1", "plan plan plan execute execute"), "{said}");
    assert!(said.contains("#2 of o/r was skipped: its task is cancelled"), "{said}");
}

#[test]
fn the_subscription_decides_when_a_task_starts() {
    let w = world("queue-usage", &World::paid_by("subscription"));
    ready(&w, "repo", "1 01 a, 2 02 a");
    let queue = start(&w);
    until(&w, "said", "without a recent reading");
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    for (sql, why) in [
        ("steps SET five_hour = 0.71, seven_day = 0.5", "more than 70%"),
        ("steps SET five_hour = 0.7, seven_day = 0.86", "more than 85%"),
        ("tasks SET resumes_at = unixepoch() + 900", "until it comes back"),
        ("steps SET seven_day = 0.85", ""),
        ("tasks SET resumes_at = NULL", NOTHING),
    ] {
        assert!(!w.read("said").contains("takes issue #2"));
        record.execute(&format!("UPDATE {sql}"), []).unwrap();
        until(&w, "said", why);
    }
    record.execute("UPDATE steps SET five_hour = 0.9, ended = datetime('now', '-6 hours')", []).unwrap();
    ready(&w, "repo", "3 03 it limits, 4 04 a");
    assert_eq!(takes(&w, queue, "when it comes back is not known").0, "1 2 3");
}

#[test]
fn it_holds_a_place_even_waiting_and_stops_with_its_task_keeping_the_work() {
    let w = world("queue-place", READING);
    let key = common::run(w.command(&["queue"]).env("GAIA_KEYCHAIN", "key"), "");
    assert!(String::from_utf8(key.stderr).unwrap().contains("only uses the subscription"));
    w.agent(&answer(CONTRACT), "echo hello > hello.txt; echo x >> \"$W/writing\"; sleep 60");
    ready(&w, "repo", "");
    let queue = start(&w);
    until(&w, "said", NOTHING);
    assert!(w.gaia(&["queue"]).1.contains("another queue is at work"));
    let mut other = w.start(&["run", "8"]);
    until(&w, "writing", "x\n");
    assert!(w.gaia(&["run", "9"]).1.contains("2 are already at work"));
    ready(&w, "repo", "7 01 a");
    until(&w, "writing", "x\nx\n");
    let text = w.gaia(&["stop"]).1;
    assert!(text.contains("#7 of o/r stopped at the stage: execute") && text.contains("The queue stopped"), "{text}");
    assert_eq!((other.wait().unwrap().code(), w.sandboxes()), (Some(3), 0));
    let kept = w.runs(false).into_iter().filter_map(|run| fs::read_to_string(run.join("unfinished.diff")).ok());
    assert_eq!(kept.filter(|copy| copy.contains("+hello")).count(), 2);
    assert_eq!(takes(&w, queue, "takes issue #7").0, "7");
    for _ in 0..2 {
        fs::remove_file(w.path("writing")).unwrap();
        let queue = start(&w);
        until(&w, "writing", "x\n");
        assert_eq!(takes(&w, queue, "issue #7").0, "+7");
    }
}

/// How many copies of the record there are.
fn backups(w: &World) -> usize {
    let names = fs::read_dir(w.path("state/backups")).into_iter().flatten().flatten().map(|f| f.file_name());
    names.filter(|name| name.to_string_lossy().ends_with(".db") && name != "gaia-unfinished.db").count()
}

#[test]
fn the_record_is_copied_while_the_queue_waits_and_a_failure_is_said_once() {
    let w = world("queue-backup", READING);
    ready(&w, "repo", "");
    w.write("state/backups", "in the way");
    let queue = start(&w);
    let failure = "the record could not be copied";
    until(&w, "said", failure);
    // Some more turns of the queue, which also fail.
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(w.read("said").matches(failure).count(), 1);
    fs::remove_file(w.path("state/backups")).unwrap();
    let begin = Instant::now();
    while backups(&w) == 0 && begin.elapsed().as_secs() < 60 {
        std::thread::sleep(Duration::from_millis(20));
    }
    takes(&w, queue, NOTHING);
    assert_eq!(backups(&w), 1);
}

#[test]
fn what_an_api_key_reached_in_another_run_does_not_hold_the_queue() {
    let (key, own) = (World::paid_by("api_key"), World::paid_by("subscription"));
    let limits = "grep -q '^it limits' \"$W/state/runs/$GAIA_RUN/request.md\"";
    let w = world("queue-key", &format!("{READING}\nif {limits}; then {key}else {own}fi"));
    ready(&w, "repo", "8 01 it limits");
    ready(&w, "repo", "");
    let queue = start(&w);
    until(&w, "said", NOTHING);
    let other = common::run(w.command(&["run", "8"]).env("GAIA_KEYCHAIN", "key"), "");
    assert!(String::from_utf8([other.stdout, other.stderr].concat()).unwrap().contains("the usage limit was reached"));
    ready(&w, "repo", "6 02 a");
    until(&w, "said", "takes issue #6");
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    record.execute("UPDATE tasks SET resumes_at = unixepoch() + 900 WHERE issue = 8", []).unwrap();
    ready(&w, "repo", "7 03 a");
    assert_eq!(takes(&w, queue, "takes issue #7").0, "6 7");
}

#[test]
fn an_issue_that_another_gaia_is_starting_is_left_alone() {
    let w = world("queue-elsewhere", READING);
    // Not forever: a test that fails must not leave it behind.
    let wait = "echo hello > hello.txt; echo x >> \"$W/writing\"; n=0
while [ ! -e \"$W/go\" ] && [ $n -lt 600 ]; do n=$((n + 1)); sleep 0.05; done";
    w.agent(&answer(CONTRACT), &format!("{wait}\n{}", answer(REPORT)));
    fs::rename(w.path("bin/gh"), w.path("bin/fake-gh")).unwrap();
    // The queue lists the issue, and only gets to its lock when the other run is at work. Then a run that has the lock and
    // still reads its issue.
    w.program(
        "gh",
        r#"T="$FAKE_GH/.."
case "$*" in
  *--paginate*) echo x > "$T/listed" ;;
  'repo view'*) if [ -e "$T/listed" ] && [ ! -e "$T/held" ]; then
      echo x > "$T/held"; for _ in {1..600}; do [ ! -e "$T/writing" ] || break; sleep 0.05; done; fi ;;
  'api graphql'*) for _ in {1..600}; do [ -e "$T/slow" ] || break; echo x > "$T/reading"; sleep 0.05; done ;;
esac
exec fake-gh "$@""#,
    );
    ready(&w, "repo", "7 01 a");
    let queue = start(&w);
    until(&w, "held", "x");
    let mut other = w.start(&["run", "7"]);
    until(&w, "said", "#7 of o/r was skipped: another gaia is at work on it");
    let status = w.gaia(&["status"]).1;
    assert!(status.lines().any(|l| l.starts_with("#7") && l.contains(" running ")), "{status}");
    w.write("go", "");
    assert_eq!(other.wait().unwrap().code(), Some(0));

    w.write("slow", "");
    let mut other = w.start(&["run", "8"]);
    until(&w, "reading", "x");
    ready(&w, "repo", "8 02 a");
    until(&w, "said", "#8 of o/r was skipped: another gaia is at work on it");
    fs::remove_file(w.path("slow")).unwrap();
    assert_eq!(other.wait().unwrap().code(), Some(0));
    let (taken, said) = takes(&w, queue, NOTHING);
    assert!(taken == "7" && !w.read("told").contains("waits for you"), "{said}");
}

#[test]
fn without_internet_it_stops_and_says_why() {
    let w = world("queue-offline", READING);
    w.write("gh/offline", "");
    let (taken, said) = takes(&w, start(&w), "the queue stopped: no listed project could be read");
    assert!(taken.is_empty() && said.contains("error connecting") && !said.contains(NOTHING), "{said}");
    assert!(w.read("told").contains("The queue stopped: no listed project could be read"));
    // Reading it again ends the row: here, every other time fails.
    fs::remove_file(w.path("gh/offline")).unwrap();
    ready(&w, "repo", "");
    fs::rename(w.path("bin/gh"), w.path("bin/fake-gh")).unwrap();
    let odd = "[ $(($(wc -l < \"$FAKE_GH/../views\") % 2)) = 0 ] || exit 1";
    w.program(
        "gh",
        &format!(
            "if [ \"$1 $2\" = 'repo view' ]; then echo x >> \"$FAKE_GH/../views\"; {odd}; fi\nexec fake-gh \"$@\""
        ),
    );
    let queue = start(&w);
    until(&w, "views", &"x\n".repeat(6));
    let (_, said) = takes(&w, queue, NOTHING);
    assert!(!said.contains("the queue stopped"), "{said}");
}

#[test]
fn what_started_goes_on_before_new_issues_and_without_more_time() {
    let w = world("queue-started", READING);
    ready(&w, "repo", "4 01 a, 5 02 a, 1 03 a, 2 04 a, 3 05 it asks, 6 06 a, 7 07 a");
    assert_eq!(w.gaia(&["run", "3"]).0, Some(3));
    for n in ["1", "2", "5", "6", "7"] {
        kill(&w, &["run", n]);
    }
    sql(&w, "UPDATE tasks SET state = 'paused', updated = 0, resumes_at = nullif(issue, 7) WHERE issue IN (2, 7)");
    sql(&w, "UPDATE tasks SET limits = NULL WHERE issue = 6");
    sql(&w, "UPDATE tasks SET seconds = 2700 WHERE issue IN (3, 5)");
    assert_eq!(w.gaia(&["answer", "3", "Yes"]).0, Some(0));
    agent(&w, READING);
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert_eq!(taken, "+5 +1 +2 +3 4", "each one once, even the answered one, which now waits for time: {said}");
    assert!(said.contains("minute(s)") && !said.contains("Up to 15"), "only the person gives time: {said}");
    let skipped = |n, why| said.contains(&format!("#{n} of o/r was skipped: it{why}"));
    assert!(skipped(3, "s task is waiting") && skipped(5, "s task is waiting"), "for time: {said}");
    assert!(skipped(6, " is from an earlier version of gaia") && skipped(7, "s task is paused"), "{said}");
}

#[test]
fn a_task_that_cannot_even_go_on_fails_and_is_not_tried_forever() {
    let w = world("queue-stuck", READING);
    ready(&w, "repo", "7 01 a");
    kill(&w, &["run", "7"]);
    // Its pull request was closed, which is about the task.
    for (file, text) in [("gh/pr", "--head main x"), ("gh/body", ""), ("gh/view", "CLOSED")] {
        w.write(file, text);
    }
    sql(&w, "UPDATE tasks SET pr = 'url'");
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert!(taken == "+7" && said.contains("#7 of o/r was skipped: its task is failed"), "{said}");
    assert!(w.read("told").contains("Issue #7 waits for you"));
    let status = w.gaia(&["status", "7"]).1;
    assert!(
        status.contains("State: failed (execute)\nBase: ") && status.contains("\nKind: other\nReason: "),
        "{status}"
    );
}

/// The queue tries once, says why and ends, with the task ready to go on.
fn leaves(w: &World, taken: &str, why: &str) {
    let mut queue = start(w);
    until(w, "said", "the queue stopped");
    assert_eq!(queue.wait().unwrap().code(), Some(1));
    let said = w.read("said");
    assert!(said.matches("The queue ").count() == 1 && said.contains(&format!("The queue {taken}")), "{said}");
    assert!(said.contains("its task was left as it was") && said.contains(why), "{said}");
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    let states = "SELECT group_concat(state) FROM tasks";
    let states = record.query_row(states, [], |r| r.get::<_, String>(0)).unwrap();
    assert!(!states.contains("failed"), "{states}: {said}");
    assert!(w.read("told").contains("The queue stopped: issue #"));
}

#[test]
fn without_docker_or_the_server_what_was_interrupted_stays_for_the_next_start() {
    let w = world("queue-around", READING);
    ready(&w, "repo", "7 01 a, 8 02 a");
    kill(&w, &["run", "7"]);
    kill(&w, &["run", "8"]);
    agent(&w, READING);
    // With the sandboxes of the cut to clean up, and with nothing to clean up.
    for closed in [false, true] {
        if closed {
            sql(&w, "UPDATE steps SET outcome = 'interrupted', ended = 0");
        }
        w.write("state/docker-down", "");
        (0..2)
            .for_each(|_| leaves(&w, "goes on with issue #7", if closed { "no Docker" } else { "Is Docker running?" }));
        fs::remove_file(w.path("state/docker-down")).unwrap();
    }
    fs::rename(w.path("origin.git"), w.path("gone.git")).unwrap();
    leaves(&w, "goes on with issue #7", "Could not read from remote repository");
    fs::rename(w.path("gone.git"), w.path("origin.git")).unwrap();
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert_eq!(taken, "+7 +8", "none of it counts as a cut: {said}");
}

/// Shell lines of an agent that ends as Claude Code does after this error, which has a status only if the API answered.
fn api_error(kind: &str, status: &str, text: &str) -> String {
    let error = format!(r#""api_error":{kind},"api_error_status":{status},"result":"API Error: {text}""#);
    format!("echo '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":true,{error}}}'; exit 1\n")
}

#[test]
fn without_the_api_the_task_stays_at_any_stage_and_each_start_tries_it_once() {
    let w = world("queue-api", READING);
    ready(&w, "repo", "7 01 a, 8 02 a");
    let lost = api_error("\"connection_failed\"", "null", "Unable to connect to API (ECONNREFUSED)");
    let slow = api_error("\"request_timeout\"", "null", "Request timed out.");
    let why = "the agent could not reach the API: API Error: Unable to connect to API (ECONNREFUSED)";
    let plan = format!("{READING}\n{}", answer(CONTRACT));

    w.agent(&lost, "exit 1");
    leaves(&w, "takes issue #7", why);
    leaves(&w, "goes on with issue #7", why);
    assert_eq!(w.log(), "plan plan", "one for each start");

    w.agent(&plan, &format!("echo hello > hello.txt\n{slow}"));
    leaves(&w, "goes on with issue #7", "the agent could not reach the API: API Error: Request timed out.");
    w.agent("exit 1", &format!("grep -q hello hello.txt || exit 2\n{lost}"));
    leaves(&w, "goes on with issue #7", why);
    assert_eq!(w.log(), "plan plan plan execute execute");

    // In the first answer of the reviewer, and then in the second one.
    w.agent("exit 1", &format!("grep -q hello hello.txt || exit 2\n{}", answer(REPORT)));
    w.reviewer(&lost);
    leaves(&w, "goes on with issue #7", why);
    w.reviewer(&format!("[ -z \"$GAIA_RESUME\" ] || {{ {lost}}}\n{}", world::review("[]")));
    leaves(&w, "goes on with issue #7", why);
    assert_eq!((w.log().as_str(), w.reviews()), ("plan plan plan execute execute execute", 2));

    // The connection is back.
    w.reviewer(&world::review("[]"));
    agent(&w, READING);
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert_eq!(taken, "+7 8", "{said}");
    assert_eq!(w.log(), "plan plan plan execute execute execute plan execute", "what was done is not done again");
    assert!(w.read("told").contains("#7: the pull request was merged"), "{said}");
}

#[test]
fn what_the_api_answered_or_an_agent_without_a_result_still_fails_the_task() {
    let w = world("queue-api-answered", READING);
    let lost = api_error("\"connection_failed\"", "null", "Unable to connect to API (ECONNREFUSED)");
    w.agent(&lost, "exit 1");
    ready(&w, "repo", "9 01 a");
    assert_eq!(w.gaia(&["run", "9"]).0, Some(1));
    assert!(w.gaia(&["status", "9"]).1.contains("State: failed"), "only the queue leaves it as it was");

    let answered = api_error("null", "503", "503 Unable to connect to API");
    let which = "$(grep '^it ' $W/state/runs/$GAIA_RUN/request.md)";
    w.agent(&format!("{READING}\ncase {which} in *answers*) {answered} ;; esac\nexit 1"), "exit 1");
    ready(&w, "repo", "9 01 a, 7 02 it answers, 8 03 a");
    let (taken, said) = takes(&w, start(&w), "two tasks failed in a row");
    assert!(taken == "7 8" && said.contains("#9 of o/r was skipped: its task is failed"), "{said}");
    assert!(!said.contains("could not reach the API") && !said.contains("left as it was"), "{said}");
    for n in ["7", "8"] {
        assert!(w.gaia(&["status", n]).1.contains("State: failed"), "{n}: {said}");
    }
}

#[test]
fn a_failed_call_to_github_in_the_middle_leaves_the_task_but_a_refused_push_fails_it() {
    let w = world("queue-call", READING);
    ready(&w, "repo", "7 01 a, 8 02 a");
    w.write("gh/refuse", "");
    leaves(&w, "takes issue #7", "gh pr failed");
    leaves(&w, "goes on with issue #7", "gh pr failed");
    fs::remove_file(w.path("gh/refuse")).unwrap();
    // The server refuses what 8 sends, which is about the task.
    let hook = "#!/bin/sh\nwhile read -r _ _ name; do case $name in */8-*) exit 1 ;; esac; done\n";
    w.write("origin.git/hooks/pre-receive", hook);
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    fs::set_permissions(w.path("origin.git/hooks/pre-receive"), mode).unwrap();
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert!(taken == "+7 8" && said.contains("#8 of o/r was skipped: its task is failed"), "{said}");
    assert_eq!(w.log(), "plan execute plan execute", "what was written is not written again");
}

#[test]
fn a_task_cut_twice_waits_for_the_person_who_may_still_go_on() {
    let w = world("queue-cut", READING);
    ready(&w, "repo", "7 01 a, 8 02 a, 9 03 a, 6 04 a");
    // 7 in both commands, 8 twice in `gaia run`, and 9 only once.
    for args in [&["run", "7"][..], &["queue"], &["run", "8"], &["run", "8"], &["run", "9"]] {
        kill(&w, args);
    }
    agent(&w, READING);
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert_eq!(taken, "+9 6", "{said}");
    let waits = |n| said.contains(&format!("#{n} of o/r was skipped: it was cut twice, so it waits for you"));
    assert!(waits(7) && waits(8), "{said}");
    // While the person goes on with 7, only 8 and the question wait.
    w.agent(&answer(CONTRACT), "echo at work > \"$W/writing\"; sleep 60");
    let mut other = w.start(&["run", "7"]);
    until(&w, "writing", "at work");
    agent(&w, READING);
    ready(&w, "repo", "7 01 a, 8 02 a, 5 03 it asks, 4 04 a");
    let (taken, said) = takes(&w, start(&w), "takes issue #4");
    assert!(taken == "5 4" && said.contains("#7 of o/r was skipped: another gaia is at work"), "{said}");
    assert_eq!((other.wait().unwrap().code(), w.gaia(&["run", "7"]).0), (Some(3), Some(0)));
}

#[test]
fn the_queue_keeps_a_limit_that_the_person_lowered() {
    // Without the lower limit, each of these would go on: three attempts, 45 minutes and 750 lines.
    let bye = format!("echo bye > hello.txt\n{}", answer(REPORT));
    let long = format!("printf 'hello\\n\\n\\n' > hello.txt\n{}", answer(REPORT));
    for (limit, value, writes, log, why) in [
        ("--attempts", "1", &bye, "plan execute execute", "its task is stopped"),
        ("--minutes", "10", &bye, "plan execute", "There is time without the lower --minutes"),
        ("--lines", "2", &long, "plan execute execute", "its task is stopped"),
    ] {
        let w = world(&format!("queue-limit{limit}"), READING);
        ready(&w, "repo", "7 01 a");
        kill(&w, &["run", "7", limit, value]);
        w.used(if limit == "--minutes" { 600 } else { 0 });
        w.agent("exit 1", writes);
        let (taken, said) = takes(&w, start(&w), why);
        assert_eq!((taken.as_str(), w.log().as_str()), ("+7", log), "{limit}: {said}");
    }
}

#[test]
fn with_three_things_waiting_only_what_started_goes_on_until_a_merge() {
    let w = world("queue-waiting", READING);
    w.write("gh/view", "OPEN");
    ready(&w, "repo", "1 01 a, 2 02 it asks, 3 03 it fails, 4 04 a");
    let queue = start(&w);
    until(&w, "said", "3 things wait for you, so no new issue is taken: #3 of o/r, #2 of o/r, #1 of o/r");
    assert_eq!(w.gaia(&["answer", "2", "Yes"]).0, Some(0));
    until(&w, "told", "#2: the pull request is ready");
    std::thread::sleep(Duration::from_millis(500));
    assert!(!w.read("said").contains("takes issue #4"), "the question is now an open pull request");
    w.write("gh/view", "MERGED");
    let (taken, said) = takes(&w, queue, NOTHING);
    assert_eq!(taken, "1 2 3 +2 4", "{said}");
}

#[test]
fn a_merge_is_noticed_while_the_queue_only_waits() {
    let w = world("queue-merge", READING);
    w.write("gh/view", "OPEN");
    w.write("gh/checks", &world::PASS.replace("pass", "cancel"));
    ready(&w, "repo", "7 01 a");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3));
    ready(&w, "repo", "");
    let queue = start(&w);
    until(&w, "said", NOTHING);
    let state = || w.gaia(&["status", "7"]).1;
    assert!(state().contains("State: waiting (ci)") && !state().contains("Merge:"), "{}", state());
    w.write("gh/view", "MERGED");
    let (taken, said) = takes(&w, queue, "Issue #7 of o/r: the pull request was merged, so the task is done");
    assert!(taken.is_empty(), "{said}");
    let shown = "Merge: 5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e at 2026-01-05T10:00:00Z";
    assert!(state().contains("State: done (done)") && state().contains(shown), "{}", state());
}

/// An agent that gives no reading and finds the usage limit reached the first time, for this many seconds. What it begins
/// after that is in `began`, and when the limit comes back in `resets`. `kind` paid for that first
/// time, and the subscription for the rest. `more` is in the event.
fn exhausted(w: &World, seconds: u64, kind: &str, more: &str) {
    let info = format!(r#"{{\"status\":\"rejected\",\"resetsAt\":$at{}}}"#, more.replace('"', "\\\""));
    let event = format!(r#"echo "{{\"type\":\"rate_limit_event\",\"rate_limit_info\":{info}}}""#);
    let (first, own) = (World::paid_by(kind), World::paid_by("subscription"));
    let limit = format!("at=$(($(date +%s) + {seconds})); echo $at > \"$W/resets\"; {first}{event}; exit");
    let plan = format!("[ -e \"$W/resets\" ] || {{ {limit}; }}\n{own}date +%s >> \"$W/began\"\n{}", answer(CONTRACT));
    w.agent(&plan, &format!("{own}echo hello > hello.txt\n{}", answer(REPORT)));
}

/// Stops the queue while its task waits for the usage limit, and starts it again.
fn stopped_in_the_wait(w: &World) -> Child {
    let queue = start(w);
    assert_eq!(takes(w, queue, "The usage limit was reached. It resets in").0, "1");
    assert!(w.gaia(&["status", "1"]).1.contains("Reason: stopped by"), "what `gaia stop` says is the same");
    start(w)
}

fn began_after_the_reset(w: &World, times: usize) {
    let reset: u64 = w.read("resets").trim().parse().unwrap();
    let began: Vec<u64> = w.read("began").lines().map(|l| l.parse().unwrap()).collect();
    assert!(began.len() == times && began.iter().all(|at| *at >= reset), "{began:?} and {reset}");
}

#[test]
fn a_queue_stopped_while_it_waits_for_the_usage_limit_still_waits_when_it_starts_again() {
    let w = world("queue-remembers", "");
    exhausted(&w, 8, "subscription", "");
    ready(&w, "repo", "1 01 a, 2 02 a");
    let queue = stopped_in_the_wait(&w);
    until(&w, "said", "the queue waits: the usage limit was reached, until it comes back");
    assert!(!w.path("began").exists() && !w.read("said").contains("The queue goes on"), "{}", w.read("said"));
    until(&w, "said", "The queue goes on with issue #1");
    let (taken, said) = takes(&w, queue, NOTHING);
    assert_eq!(taken, "+1 2", "{said}");
    began_after_the_reset(&w, 2);
}

#[test]
fn after_the_usage_limit_comes_back_the_queue_goes_on_without_any_reading() {
    let w = world("queue-no-reading", "");
    exhausted(&w, 2, "subscription", "");
    ready(&w, "repo", "1 01 a, 2 02 a, 3 03 a");
    let queue = start(&w);
    until(&w, "said", "takes issue #2");
    let (taken, said) = takes(&w, queue, NOTHING);
    assert_eq!(taken, "1 2 3", "{said}");
    began_after_the_reset(&w, 3);
}

#[test]
fn a_5_hour_limit_that_comes_back_leaves_a_high_weekly_reading_in_force() {
    let w = world("queue-weekly", "");
    let windows = r#","rateLimitType":"five_hour","unifiedWindows":{"five_hour":{"utilization":1.0},"seven_day":{"utilization":0.9}}"#;
    exhausted(&w, 6, "subscription", windows);
    ready(&w, "repo", "1 01 a");
    let queue = stopped_in_the_wait(&w);
    until(&w, "said", "the queue waits: more than 85% of the weekly window is used");
    let said = w.read("said");
    assert!(!said.contains("more than 70%") && !said.contains("The queue goes on"), "{said}");
    // With the weekly one low, the old reading of the 5 hour window does not hold anything.
    sql(&w, "UPDATE steps SET seven_day = 0.5");
    assert_eq!(takes(&w, queue, NOTHING).0, "+1");
    began_after_the_reset(&w, 1);
}

#[test]
fn a_limit_that_an_api_key_reached_does_not_hold_the_queue_after_a_stop() {
    let w = world("queue-key-stopped", "");
    exhausted(&w, 9999, "api_key", "");
    ready(&w, "repo", "8 01 a");
    let mut other = w.command(&["run", "8"]).env("GAIA_KEYCHAIN", "key").spawn().unwrap();
    until(&w, "resets", "\n");
    let begun = Instant::now();
    while !w.gaia(&["status", "8"]).1.contains("State: paused") {
        assert!(begun.elapsed().as_secs() < 12, "it did not pause");
    }
    assert_eq!((w.gaia(&["stop"]).0, other.wait().unwrap().code()), (Some(0), Some(3)));
    let (taken, said) = takes(&w, start(&w), "The queue goes on with issue #8");
    assert!(taken == "+8" && !said.contains("the usage limit was reached"), "{said}");
}

#[test]
fn the_queue_leaves_a_task_with_two_wrong_contracts_to_the_person() {
    let w = world("queue-wrong-twice", READING);
    ready(&w, "repo", "7 01 a");
    let wrong = CONTRACT.replace(r#""criteria":["it says hello"]"#, r#""criteria":[]"#);
    w.agent(&format!("{READING}\n{}", answer(&wrong)), "exit 1");
    for taken in ["7", ""] {
        let (took, said) = takes(&w, start(&w), NOTHING);
        assert_eq!((took.as_str(), w.log().as_str()), (taken, "plan plan"), "{said}");
        assert!(said.contains("#7 of o/r was skipped: its task is waiting"), "{said}");
    }
}

#[test]
fn a_new_approval_whose_issue_cannot_be_read_after_the_merge_says_why_and_waits_for_another() {
    let w = world("queue-unread-issue", READING);
    ready(&w, "repo", "7 01 a, 8 01 a");
    assert_eq!(takes(&w, start(&w), NOTHING).0, "7 8");
    fs::rename(w.path("bin/gh"), w.path("bin/fake-gh")).unwrap();
    // The list of the issues is read, and then each one of them is not.
    w.program(
        "gh",
        r#"case "$*" in
  *--paginate*) ;;
  'api graphql'*) [ ! -e "$FAKE_GH/../unread" ] || { echo 'HTTP 502' >&2; exit 1; } ;;
esac
exec fake-gh "$@""#,
    );
    w.write("unread", "");
    ready(&w, "repo", "7 02 new, 8 03 new");
    let (taken, said) = takes(&w, start(&w), "two tasks failed in a row");
    assert_eq!(taken, "7 8", "{said}");
    let told = w.read("told");
    for n in [7, 8] {
        assert!(told.contains(&format!("Issue #{n} waits for you: could not see if issue #{n} changed: ")), "{told}");
    }
    assert!(told.contains("HTTP 502"), "{told}");

    // GitHub answers again, and the approvals that failed do not begin by themselves.
    fs::remove_file(w.path("unread")).unwrap();
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert!(taken.is_empty() && said.contains("HTTP 502"), "{said}");
    for n in [7, 8] {
        let why = "no task began the last time. To try again, approve it again. could not see if issue";
        assert!(said.contains(&format!("#{n} of o/r was skipped: {why} #{n} changed: ")), "{said}");
    }
    ready(&w, "repo", "7 04 new, 8 03 new");
    assert_eq!(takes(&w, start(&w), NOTHING).0, "7");
}

#[test]
fn a_refused_approval_says_its_old_error_only_until_gaia_run_begins_the_task() {
    let w = world("queue-refused-run", READING);
    w.write("repo/gaia.toml", "wrong");
    w.commit("test: a wrong configuration");
    ready(&w, "repo", "7 01 a, 8 02 it fails");
    assert_eq!(takes(&w, start(&w), "two tasks failed in a row").0, "7 8");
    let refused = |said: &str, n| said.contains(&format!("#{n} of o/r was skipped: no task began the last time"));
    // This one does not get to begin it either.
    assert_eq!(w.gaia(&["run", "7"]).0, Some(1));
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert!(taken.is_empty() && refused(&said, 7) && refused(&said, 8), "{said}");

    w.write("repo/gaia.toml", "checks = [\"sh check.sh\"]");
    w.commit("test: a good configuration");
    assert_eq!((w.gaia(&["run", "7"]).0, w.gaia(&["run", "8"]).0), (Some(0), Some(1)));
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert!(taken.is_empty() && !said.contains("no task began") && !said.contains("#7"), "{said}");
    assert!(said.contains("#8 of o/r was skipped: its task is failed"), "{said}");
    assert_eq!(w.gaia(&["cancel", "8"]).0, Some(0));
    let (taken, said) = takes(&w, start(&w), NOTHING);
    assert!(taken.is_empty() && said.contains("#8 of o/r was skipped: its task is cancelled"), "{said}");
}

#[test]
fn two_tasks_without_time_or_disk_stop_the_queue_but_not_with_a_pull_request_open() {
    for (what, open) in [("time", false), ("time", true), ("disk", false), ("disk", true)] {
        let w = world(&format!("queue-no-{what}-{open}"), READING);
        ready(&w, "repo", "7 01 a, 8 02 a, 9 03 a");
        kill(&w, &["run", "7"]);
        kill(&w, &["run", "8"]);
        if open {
            for (file, text) in [("gh/pr", "--head main x"), ("gh/body", ""), ("gh/view", "OPEN")] {
                w.write(file, text);
            }
            sql(&w, "UPDATE tasks SET pr = 'url'");
        }
        if what == "time" {
            agent(&w, READING);
            sql(&w, "UPDATE tasks SET seconds = 2700");
        } else {
            // The first one fills the disk while it writes, and the next ones do not even begin their stage.
            w.agent("exit 1", "echo 3 > \"$W/state/disk\"; sleep 60");
        }
        let (taken, said) = takes(&w, start(&w), if open { "takes issue #9" } else { "the queue stopped" });
        assert_eq!(taken, if open { "+7 +8 9" } else { "+7 +8" }, "{what}: {said}");
        assert_eq!(said.contains("two tasks failed in a row"), !open, "{what}: {said}");
        let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
        let sql = "SELECT group_concat(state || ' ' || kind) FROM tasks WHERE issue IN (7, 8)";
        let waits = record.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(waits, format!("waiting {what},waiting {what}"), "{said}");
    }
}

#[test]
fn a_reading_from_before_the_limit_came_back_does_not_hold_the_queue_when_its_step_ends_after() {
    let w = world("queue-crosses", "");
    let limits = r#"[ -e "$W/resets" ] || { at=$(($(date +%s) + 3)); echo $at > "$W/resets"
echo "{\"type\":\"rate_limit_event\",\"rate_limit_info\":{\"status\":\"rejected\",\"rateLimitType\":\"five_hour\",\"resetsAt\":$at}}"; exit; }"#;
    // Not forever: a test that fails must not leave it behind.
    let crosses = format!(
        "{}\necho x > \"$W/writing\"\nfor _ in $(seq 600); do [ ! -s \"$W/resets\" ] || [ $(date +%s) -le $(cat \"$W/resets\") ] || break; sleep 0.05; done",
        READING.replacen("0.1", "0.9", 1)
    );
    let which = "$(grep '^it ' $W/state/runs/$GAIA_RUN/request.md)";
    let plan = format!("case {which} in *limits*) {limits} ;; *crosses*) {crosses} ;; esac\n{}", answer(CONTRACT));
    w.agent(&plan, &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    ready(&w, "repo", "5 01 it limits");
    ready(&w, "repo", "1 02 it crosses, 2 03 a");
    let queue = start(&w);
    until(&w, "writing", "x");
    let mut other = w.start(&["run", "5"]);
    until(&w, "said", "takes issue #2");
    let (taken, said) = takes(&w, queue, NOTHING);
    assert!(taken == "1 2" && !said.contains("more than 70%"), "{said}");
    assert_eq!(other.wait().unwrap().code(), Some(0));
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    let sql = format!(
        "SELECT five_hour_at < {0} AND unixepoch(ended) > {0} FROM steps WHERE five_hour = 0.9",
        w.read("resets").trim()
    );
    assert!(record.query_row(&sql, [], |r| r.get::<_, bool>(0)).unwrap(), "the step has to cross the reset");
}
