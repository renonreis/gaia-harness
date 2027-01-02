//! `gaia report`: what each project used in a period, why its tasks stopped and what they delivered.
#[allow(dead_code)] // only starts the command
mod common;

use common::Folder;
use gaia::Kind;
use gaia::github::Merge;
use gaia::record::{Check, Record, Task, Usage};
use gaia::usage::{PaidBy, Tokens};
use std::cell::Cell;
use std::fs;

const DAY: &str = "2026-12-10 12:00:00";
const DECEMBER: [&str; 4] = ["--since", "2026-12-01", "--until", "2026-12-31"];

struct Report {
    folder: Folder,
    record: Record,
    db: rusqlite::Connection,
    runs: Cell<u64>,
}

impl Report {
    fn new(name: &str) -> Self {
        let folder = Folder::new(name);
        let record = Record::open(&folder.0).unwrap();
        let db = rusqlite::Connection::open(folder.0.join("gaia.db")).unwrap();
        Self { folder, record, db, runs: Cell::new(0) }
    }

    fn task(&self, repo: &str, issue: u64, state: &str, pr: Option<&str>) -> Task {
        let pr = pr.map(String::from);
        let mut t =
            Task { repo: repo.into(), issue, state: state.into(), pr, stage: "execute".into(), ..Task::default() };
        self.record.add_task(&mut t).unwrap();
        t
    }

    /// `started` is in UTC, as in the record. Without an outcome, the step did not end.
    fn step(&self, t: &Task, started: &str, outcome: Option<&str>, usage: &Usage) -> i64 {
        self.runs.set(self.runs.get() + 1);
        let step = self.record.start_step(t, 1, &self.runs.get().to_string(), "m", "e").unwrap();
        self.record.save_usage(step, usage).unwrap();
        outcome.iter().for_each(|o| self.record.end_step(step, o, None, "free text").unwrap());
        self.db.execute("UPDATE steps SET started = ?2 WHERE id = ?1", (step, started)).unwrap();
        step
    }

    /// A step that ended, and the kind that the record has for it.
    fn ended(&self, t: &Task, outcome: &str, kind: Option<Kind>) -> i64 {
        let step = self.step(t, DAY, None, &estimate(0.0));
        self.record.end_step(step, outcome, kind, "free text").unwrap();
        step
    }

    /// How the task is now.
    fn leave(&self, t: &mut Task, state: &str, kind: Option<Kind>) {
        (t.state, t.kind) = (state.into(), kind);
        self.record.save(t).unwrap();
    }

    /// `gaia report` has these stops, and no other.
    fn stops(&self, expected: &[&str]) {
        let lines: String = expected.iter().map(|stop| format!("    - {stop}\n")).collect();
        let text = self.december();
        let none = if lines.is_empty() { " none" } else { "" };
        assert!(text.contains(&format!("  Stops:{none}\n{lines}  Pull")), "{expected:?}: {text}");
    }

    /// The local time is 3 hours behind UTC, whatever the computer.
    fn gaia(&self, args: &[&str]) -> (Option<i32>, String) {
        let mut c = common::gaia(&[&["report"], args].concat());
        let output =
            c.env("GAIA_STATE", &self.folder.0).env("TZ", "AAA3").current_dir(&self.folder.0).output().unwrap();
        let text = [output.stdout, output.stderr].concat();
        (output.status.code(), String::from_utf8(text).unwrap())
    }

    fn december(&self) -> String {
        let (code, text) = self.gaia(&DECEMBER);
        assert_eq!(code, Some(0), "{text}");
        text
    }
}

fn used(paid_by: Option<PaidBy>, usd: Option<f64>, seconds: Option<u64>) -> Usage {
    Usage { paid_by, seconds, tokens: Tokens { api_equivalent_usd: usd, ..Tokens::default() }, ..Usage::default() }
}

fn estimate(usd: f64) -> Usage {
    used(Some(PaidBy::Subscription), Some(usd), Some(10))
}

#[test]
fn projects_are_apart_and_only_steps_that_started_in_these_local_days_count() {
    let r = Report::new("report-period");
    let (one, two) = (r.task("o/one", 7, "done", None), r.task("o/two", 7, "done", None));
    for (started, usd) in [
        ("2026-12-01 02:59:59", 100.0), // still November here
        ("2026-12-01 03:00:00", 1.0),
        ("2026-12-15 12:00:00", 2.0),
        ("2027-01-01 02:59:59", 4.0),
        ("2027-01-01 03:00:00", 100.0),
    ] {
        r.step(&one, started, Some("passed"), &estimate(usd));
    }
    r.step(&two, DAY, Some("passed"), &estimate(0.25));
    let outside = r.task("o/outside", 7, "done", Some("https://github.com/o/outside/pull/1"));
    r.step(&outside, "2026-10-01 12:00:00", Some("limit"), &estimate(9.0));
    let expected = "Steps that started from 2026-12-01 to 2026-12-31, in local time

o/one: 3 step(s) of 1 task(s)
  Estimate at API prices, with a subscription: US$ 7.00.
  Agent: 30 s. Checks: 0 s
  Waited for you: none
  Stops: none
  Pull requests: none recorded

o/two: 1 step(s) of 1 task(s)
  Estimate at API prices, with a subscription: US$ 0.25.
  Agent: 10 s. Checks: 0 s
  Waited for you: none
  Stops: none
  Pull requests: none recorded
";
    assert_eq!(r.december(), expected);
}

#[test]
fn without_dates_it_is_the_last_30_days_and_a_wrong_period_is_refused() {
    let r = Report::new("report-default");
    let today = || -> String { r.db.query_row("SELECT date('now', '-3 hours')", [], |r| r.get(0)).unwrap() };
    let before = |day: &str, days: u32| -> String {
        r.db.query_row("SELECT date(?1, ?2)", (day, format!("-{days} days")), |r| r.get(0)).unwrap()
    };
    let header =
        |since: &str, until: &str| format!("Steps that started from {since} to {until}, in local time\n\nNone.\n");
    let (day, (code, text)) = (today(), r.gaia(&[]));
    // Unless midnight came in the middle.
    if day == today() {
        assert_eq!((code, text), (Some(0), header(&before(&day, 29), &day)));
    }
    assert_eq!(r.gaia(&["--until", "2026-12-31"]), (Some(0), header("2026-12-02", "2026-12-31")));
    for day in ["2026-02-30", "yesterday", "now", "2026-12-1", ""] {
        let (code, text) = r.gaia(&["--since", day]);
        assert!(code == Some(1) && text.contains("is not a date like 2026-12-31"), "{day}: {text}");
    }
    let (code, text) = r.gaia(&["--since", "2026-12-02", "--until", "2026-12-01"]);
    assert!(code == Some(1) && text.contains("the period ends before it starts"), "{text}");
}

#[test]
fn a_charge_an_estimate_and_an_unknown_origin_are_apart_next_to_the_time() {
    let r = Report::new("report-cost");
    let t = r.task("o/r", 7, "done", None);
    let charged = r.step(&t, DAY, Some("passed"), &used(Some(PaidBy::ApiKey), Some(0.5), Some(60)));
    r.step(&t, DAY, Some("passed"), &used(Some(PaidBy::ApiKey), Some(0.25), Some(5)));
    r.step(&t, DAY, Some("passed"), &used(Some(PaidBy::Subscription), Some(2.0), Some(1)));
    r.step(&t, DAY, Some("passed"), &used(None, Some(4.0), Some(1)));
    r.record
        .add_check(charged, &Check { command: "cargo test".into(), passed: true, seconds: 90, ..Check::default() })
        .unwrap();
    let text = r.december();
    let expected = "
  Charged to an API key, about: US$ 0.75.
  Estimate at API prices, with a subscription: US$ 2.00.
  Unknown if charged or an estimate, at API prices: US$ 4.00.
  Agent: 1 min 7 s. Checks: 1 min 30 s
";
    assert!(text.contains(expected), "{text}");
    assert_eq!(text.matches("US$").count(), 3, "no amount has more than one kind: {text}");
}

#[test]
fn stops_are_counted_by_reason_and_a_pull_request_only_once() {
    let r = Report::new("report-stops");
    let url = |n: u64| format!("https://github.com/o/r/pull/{n}");
    let some = estimate(0.0);
    // An adjustment has the pull request of the task that it adjusts.
    let first = r.task("o/r", 1, "done", Some(&url(10)));
    r.step(&first, DAY, Some("paused"), &some);
    r.step(&first, DAY, Some("failed"), &some); // tried again, so it did not stop
    r.step(&first, DAY, Some("passed"), &some);
    let adjustment = r.task("o/r", 1, "done", Some(&url(10)));
    r.step(&adjustment, DAY, Some("paused"), &some);
    r.step(&adjustment, DAY, Some("passed"), &some);
    let other = r.task("o/r", 2, "stopped", Some(&url(11)));
    r.step(&other, DAY, Some("out of time"), &some);
    r.step(&other, DAY, Some("failed"), &some);
    // Asked together, so it is one stop, and the state of the task adds no other.
    let asks = r.task("o/r", 3, "waiting", None);
    r.step(&asks, DAY, Some("passed"), &some);
    r.record.ask(asks.id, "contract", "A?", "yes").unwrap();
    r.record.ask(asks.id, "contract", "B?", "yes").unwrap();
    let refused = r.task("o/r", 4, "stopped", None);
    r.step(&refused, DAY, Some("passed"), &some);
    r.record.ask(refused.id, "protected", "Send it?", "read it").unwrap();
    let question = r.record.questions(refused.id).unwrap()[0].id;
    r.record.answer(question, "no", false).unwrap();
    let text = r.december();
    let expected = "
  Stops:
    - failed: 1
    - out of time: 1
    - paused: 2
    - question (contract): 1
    - question (protected): 1
  Pull requests: 2
    - https://github.com/o/r/pull/10 (merge: none seen)
    - https://github.com/o/r/pull/11 (merge: none seen)
";
    assert!(text.ends_with(expected), "{text}");
}

#[test]
fn an_answer_adds_no_stop_until_the_task_runs_again() {
    for (kind, answer) in [("contract", "yes"), ("protected", "yes"), ("security", "yes"), ("review", "no. Instead: B")]
    {
        let r = Report::new(&format!("report-answered-{kind}"));
        let mut t = r.task("o/r", 7, "waiting", None);
        r.step(&t, DAY, Some("passed"), &estimate(0.0));
        r.record.ask(t.id, kind, "A?", "yes").unwrap();
        t.asks = true;
        r.record.save(&t).unwrap();
        r.record.answer(r.record.questions(t.id).unwrap()[0].id, answer, false).unwrap();
        let text = r.december();
        assert!(text.contains(&format!("  Stops:\n    - question ({kind}): 1\n  Pull")), "{text}");
        // It ran again and waits for something else, which is only a text.
        t.asks = false;
        r.record.save(&t).unwrap();
        let text = r.december();
        assert!(text.contains(&format!("    - question ({kind}): 1\n    - unknown: 1\n  Pull")), "{text}");
    }
}

#[test]
fn a_task_that_ended_between_steps_was_interrupted() {
    let r = Report::new("report-between");
    let stops = |text: &str| {
        let found = r.december();
        assert!(found.contains(&format!("  Stops:{text}\n  Pull")), "{found}");
    };
    // Such as during the wait for CI, which has no step.
    let mut t = r.task("o/r", 7, "running", None);
    r.step(&t, DAY, Some("passed"), &estimate(0.0));
    r.step(&t, DAY, Some("passed"), &estimate(0.0));
    let lock = gaia::keep::lock(&r.folder.0, &gaia::keep::name("o/r", 7)).unwrap().unwrap();
    stops(" none");
    drop(lock); // gaia died
    stops("\n    - interrupted: 1");
    t.state = "interrupted".into(); // gaia stop
    r.record.save(&t).unwrap();
    stops("\n    - interrupted: 1");
}

#[test]
fn what_the_record_does_not_have_is_unknown_and_never_zero() {
    let r = Report::new("report-unknown");
    let nothing = used(None, None, None);
    let lost = r.task("o/lost", 1, "running", Some("https://github.com/o/lost/pull/1"));
    r.step(&lost, DAY, None, &nothing); // gaia died
    r.db.execute("UPDATE tasks SET merge_watched = 0", []).unwrap(); // as an earlier version leaves it
    let part = r.task("o/part", 2, "waiting", None);
    r.step(&part, DAY, Some("interrupted"), &used(Some(PaidBy::Subscription), None, None));
    let checked = r.step(&part, DAY, Some("a newer word"), &estimate(1.0));
    r.record
        .add_check(checked, &Check { command: "true".into(), passed: true, seconds: 3, ..Check::default() })
        .unwrap();
    // The reason is only a text: CI did not pass.
    r.step(&part, DAY, Some("passed"), &estimate(1.0));
    let charged = r.task("o/charged", 3, "done", None);
    r.step(&charged, DAY, Some("passed"), &used(Some(PaidBy::ApiKey), None, Some(5)));
    let expected = "Steps that started from 2026-12-01 to 2026-12-31, in local time

o/charged: 1 step(s) of 1 task(s)
  Charged to an API key, about: unknown. Without the cost of 1 step(s).
  Agent: 5 s. Checks: 0 s
  Waited for you: none
  Stops: none
  Pull requests: none recorded

o/lost: 1 step(s) of 1 task(s)
  Unknown if charged or an estimate, at API prices: unknown. Without the cost of 1 step(s).
  Agent: unknown. Checks: unknown
  Waited for you: none
  Stops:
    - interrupted: 1
  Pull requests: 1
    - https://github.com/o/lost/pull/1 (merge: unknown)

o/part: 3 step(s) of 1 task(s)
  Estimate at API prices, with a subscription: US$ 2.00. Without the cost of 1 step(s).
  Agent: 20 s, and unknown in 1 step(s). Checks: 3 s, and unknown in 2 step(s)
  Waited for you: none
  Stops:
    - interrupted: 1
    - unknown: 2
  Pull requests: none recorded
";
    assert_eq!(r.december(), expected);
}

#[test]
fn the_two_kinds_of_question_of_a_review_are_one_stop() {
    let r = Report::new("report-together");
    let mut t = r.task("o/r", 7, "waiting", None);
    r.ended(&t, "passed", None);
    for kind in ["security", "review", "review"] {
        r.record.ask(t.id, kind, "A?", "yes").unwrap();
    }
    t.asks = true;
    r.leave(&mut t, "waiting", Some(Kind::Question));
    r.stops(&["question (review, security): 1"]);
    // Asked after those had an answer, so it is another stop.
    for q in r.record.questions(t.id).unwrap() {
        r.record.answer(q.id, "yes", false).unwrap();
    }
    r.record.ask(t.id, "protected", "Send it?", "read it").unwrap();
    r.stops(&["question (protected): 1", "question (review, security): 1"]);
}

#[test]
fn the_size_and_the_other_questions_of_a_contract_are_one_stop() {
    let r = Report::new("report-size");
    let mut t = r.task("o/r", 7, "waiting", None);
    r.ended(&t, "passed", None);
    r.record.ask(t.id, "size", "Split it?", "split").unwrap();
    t.asks = true;
    r.leave(&mut t, "waiting", Some(Kind::Question));
    r.stops(&["question (size): 1"]);
    r.record.ask(t.id, "contract", "Blue?", "yes").unwrap();
    r.record.answer(r.record.questions(t.id).unwrap()[0].id, "whole", false).unwrap();
    r.stops(&["question (contract, size): 1"]);
    // As when the person splits it, which is not another stop.
    r.leave(&mut t, "cancelled", Some(Kind::Other));
    r.stops(&["question (contract, size): 1"]);
}

#[test]
fn each_stop_has_the_kind_that_gaia_status_shows() {
    use Kind::*;
    for (name, stage, outcome, of_step, state, of_task) in [
        ("finding", "review", Some("findings"), Some(Finding), "waiting", Some(Finding)),
        ("ci", "execute", Some("passed"), None, "waiting", Some(Ci)),
        // `gaia` died: in the middle of a step, after its cleanup, and between two steps.
        ("interrupted", "execute", None, None, "running", None),
        ("interrupted", "execute", Some("interrupted"), Some(Interrupted), "running", None),
        ("interrupted", "execute", Some("failed"), Some(Gate), "running", None),
        // `gaia stop` forced it to end, and its step could not be cleaned up.
        ("interrupted", "execute", None, None, "interrupted", Some(Interrupted)),
        // The sandbox could not be destroyed, so the step has no end.
        ("error", "execute", None, None, "failed", Some(Error)),
        ("gate", "execute", Some("failed"), Some(Gate), "stopped", Some(Gate)),
        ("time", "execute", Some("out of time"), Some(Time), "waiting", Some(Time)),
        ("disk", "execute", Some("limit"), Some(Disk), "stopped", Some(Disk)),
        ("limit", "review", Some("waiting"), Some(Limit), "waiting", Some(Limit)),
        ("usage", "plan", Some("paused"), Some(Usage), "paused", Some(Usage)),
        ("refusal", "plan", Some("refused"), Some(Refusal), "waiting", Some(Refusal)),
        // The correction had no time, and what stops the task is still the finding.
        ("finding", "rework", Some("out of time"), Some(Time), "waiting", Some(Finding)),
    ] {
        let r = Report::new(&format!("report-kind-{stage}-{state}-{}", outcome.unwrap_or("open").replace(' ', "-")));
        let mut t = r.task("o/r", 7, "running", None);
        t.stage = stage.into();
        match outcome {
            Some(outcome) => r.ended(&t, outcome, of_step),
            None => r.step(&t, DAY, None, &estimate(0.0)),
        };
        r.leave(&mut t, state, of_task);
        r.stops(&[&format!("{name}: 1")]);
        let status =
            common::gaia(&["status"]).env("GAIA_STATE", &r.folder.0).current_dir(&r.folder.0).output().unwrap();
        let status = String::from_utf8(status.stdout).unwrap();
        assert_eq!(status.split_whitespace().nth(2), Some(name), "{status}");
    }
}

#[test]
fn a_correction_that_did_not_work_is_still_the_stop_of_the_finding_after_the_person_goes_on() {
    use Kind::*;
    for (outcome, of_step) in
        [("failed", Gate), ("limit", Limit), ("gave up", Error), ("refused", Refusal), ("out of time", Time)]
    {
        let r = Report::new(&format!("report-rework-{}", outcome.replace(' ', "-")));
        let mut t = r.task("o/r", 7, "running", None);
        for (stage, outcome, kind) in [("review", "findings", Finding), ("rework", outcome, of_step)] {
            t.stage = stage.into();
            r.ended(&t, outcome, Some(kind));
        }
        // It waits, then the person starts over, or asks for an adjustment.
        for (state, kind) in [("waiting", Some(Finding)), ("cancelled", Some(Other)), ("done", None)] {
            r.leave(&mut t, state, kind);
            r.stops(&["finding: 1"]);
        }
    }
    let r = Report::new("report-rework-again");
    let mut t = r.task("o/r", 7, "running", None);
    t.stage = "rework".into();
    // What failed around the correction stops the task by itself.
    r.ended(&t, "paused", Some(Usage));
    // The person gave it more time.
    r.ended(&t, "out of time", Some(Time));
    r.ended(&t, "passed", None);
    r.leave(&mut t, "done", None);
    r.stops(&["finding: 1", "usage: 1"]);
}

#[test]
fn a_stop_after_another_one_counts_and_giving_up_does_not() {
    let r = Report::new("report-kinds-after");
    let mut t = r.task("o/r", 7, "running", None);
    r.ended(&t, "paused", Some(Kind::Usage));
    r.ended(&t, "error", Some(Kind::Error));
    // It ran again, and there was no space before the next step.
    r.leave(&mut t, "waiting", Some(Kind::Disk));
    r.stops(&["disk: 1", "error: 1", "usage: 1"]);
    r.leave(&mut t, "cancelled", Some(Kind::Other));
    r.stops(&["error: 1", "usage: 1"]);
    r.ended(&t, "findings", Some(Kind::Finding));
    r.stops(&["error: 1", "finding: 1", "usage: 1"]);
}

#[test]
fn each_pull_request_shows_the_merge_that_the_record_has() {
    let r = Report::new("report-merge");
    let url = |n: u64| format!("https://github.com/o/r/pull/{n}");
    for n in 1..=4 {
        let t = r.task("o/r", n, "done", Some(&url(n)));
        r.ended(&t, "passed", None);
    }
    let merge = |commit: Option<&str>| Merge { commit: commit.map(String::from), at: "2026-12-11T10:00:00Z".into() };
    r.record.save_merge(&url(1), &merge(Some("abc123"))).unwrap();
    r.record.save_merge(&url(2), &merge(None)).unwrap();
    // As an earlier version leaves the task, which did not look.
    r.db.execute("UPDATE tasks SET merge_watched = 0 WHERE issue = 4", []).unwrap();
    let expected = "  Pull requests: 4
    - https://github.com/o/r/pull/1 (merge: abc123 at 2026-12-11T10:00:00Z)
    - https://github.com/o/r/pull/2 (merge: unknown commit at 2026-12-11T10:00:00Z)
    - https://github.com/o/r/pull/3 (merge: none seen)
    - https://github.com/o/r/pull/4 (merge: unknown)
";
    let text = r.december();
    assert!(text.ends_with(expected), "{text}");
}

#[test]
fn a_cut_check_adds_its_time_and_the_one_of_a_dead_gaia_is_unknown() {
    let r = Report::new("report-cut");
    let check = |seconds, cut: bool| Check { command: "true".into(), passed: !cut, seconds, cut, ..Check::default() };
    let t = r.task("o/cut", 7, "waiting", None);
    let step = r.ended(&t, "out of time", Some(Kind::Time));
    r.record.add_check(step, &check(3, false)).unwrap();
    r.record.add_check(step, &check(4, true)).unwrap();
    for (repo, outcome) in [("o/dead", None), ("o/cleaned", Some(("interrupted", Kind::Interrupted)))] {
        let t = r.task(repo, 7, "running", None);
        let step = match outcome {
            None => r.step(&t, DAY, None, &estimate(0.0)),
            Some((outcome, kind)) => r.ended(&t, outcome, Some(kind)),
        };
        r.record.add_check(step, &check(3, false)).unwrap();
    }
    let text = r.december();
    let checks: Vec<_> = text.lines().filter_map(|l| l.split_once("Checks: ")).map(|(_, checks)| checks).collect();
    assert_eq!(checks, ["3 s, and unknown in 1 step(s)", "7 s", "3 s, and unknown in 1 step(s)"], "{text}");
}

#[test]
fn a_step_at_work_is_not_a_stop() {
    let r = Report::new("report-working");
    let t = r.task("o/r", 7, "running", None);
    r.step(&t, DAY, None, &used(None, None, None));
    let _lock = gaia::keep::lock(&r.folder.0, &gaia::keep::name("o/r", 7)).unwrap().unwrap();
    let text = r.december();
    assert!(text.contains("  Still at work: 1 step(s)\n  Stops: none\n"), "{text}");
}

#[test]
fn it_only_reads_and_calls_nobody() {
    let r = Report::new("report-reads");
    let t = r.task("o/r", 7, "interrupted", Some("https://github.com/o/r/pull/1"));
    r.step(&t, DAY, None, &estimate(1.0));
    r.record.ask(t.id, "contract", "A?", "yes").unwrap();
    let all = || {
        let files = ["gaia.db", "gaia.db-wal"].map(|f| fs::read(r.folder.0.join(f)).unwrap());
        (files, format!("{:?}", r.record.tasks().unwrap()))
    };
    // A call of any program, such as docker, gh or git, would find nothing here.
    let before = all();
    let mut c = common::gaia(&[&["report"][..], &DECEMBER].concat());
    let output = c.env("GAIA_STATE", &r.folder.0).env("PATH", "").current_dir("/").output().unwrap();
    assert!(output.status.success() && output.stderr.is_empty(), "{output:?}");
    assert!(before == all(), "the record is the same");
    assert!(!r.folder.0.join("runs").exists(), "no run started");
}

impl Report {
    /// The task waited for the person from this time in UTC, for these seconds. Without them, it still does.
    fn waited(&self, t: &mut Task, kind: Kind, started: &str, seconds: Option<u64>) {
        self.leave(t, "running", None);
        self.record.went_on(t.id).unwrap();
        self.leave(t, "waiting", Some(kind));
        let last = "id = (SELECT max(id) FROM person_waits)";
        self.db.execute(&format!("UPDATE person_waits SET started = unixepoch(?1) WHERE {last}"), [started]).unwrap();
        if let Some(seconds) = seconds {
            self.record.end_person_wait(t.id).unwrap();
            self.db.execute(&format!("UPDATE person_waits SET ended = started + ?1 WHERE {last}"), [seconds]).unwrap();
        }
    }
}

#[test]
fn the_time_waited_for_the_person_is_shown_for_each_project_and_reason() {
    let r = Report::new("report-waited");
    let (mut one, mut two) = (r.task("o/one", 7, "running", None), r.task("o/two", 7, "running", None));
    r.step(&one, DAY, Some("passed"), &estimate(0.0));
    r.step(&two, DAY, Some("passed"), &estimate(0.0));
    r.waited(&mut one, Kind::Ci, "2026-12-01 02:59:59", Some(50_000)); // still November here
    r.waited(&mut one, Kind::Ci, "2026-12-01 03:00:00", Some(40));
    r.waited(&mut one, Kind::Ci, "2026-12-10 12:00:00", Some(3600));
    // Whole on the day it started, also if it ends after the period.
    r.waited(&mut one, Kind::Error, "2027-01-01 02:59:59", Some(2 * 86400 + 60));
    r.waited(&mut one, Kind::Error, "2027-01-01 03:00:00", Some(50_000));
    r.record.ask(two.id, "protected", "Send it?", "read it").unwrap();
    r.waited(&mut two, Kind::Question, DAY, Some(61));
    // Without a step in the period, such as when its pull request is closed later.
    let mut late = r.task("o/late", 7, "running", None);
    r.waited(&mut late, Kind::Other, DAY, Some(5));
    let text = r.december();
    for (project, waited) in [
        ("o/one: 1 step(s) of 1 task(s)", "2 d 1 h 1 min\n    - ci: 1 h 0 min\n    - error: 2 d 0 h 1 min"),
        ("o/two: 1 step(s) of 1 task(s)", "1 min 1 s\n    - question (protected): 1 min 1 s"),
        ("o/late: 0 step(s) of 0 task(s)", "5 s\n    - other: 5 s"),
    ] {
        let part = text.split("\n\n").find(|part| part.starts_with(project)).unwrap_or_else(|| panic!("{text}"));
        assert!(part.contains(&format!("\n  Waited for you: {waited}\n  Stops:")), "{text}");
    }
}

#[test]
fn a_wait_that_goes_on_counts_until_now_and_one_from_before_is_unknown() {
    let r = Report::new("report-waiting");
    let now = |ago: &str| -> String { r.db.query_row("SELECT datetime('now', ?1)", [ago], |r| r.get(0)).unwrap() };
    let waited = |repo: &str| {
        let (_, text) = r.gaia(&[]);
        let part = text.split("\n\n").find(|part| part.starts_with(repo)).unwrap_or_else(|| panic!("{text}"));
        part.split_once("  Waited for you: ").unwrap().1.split_once("\n  Stops:").unwrap().0.to_string()
    };
    let (mut open, mut old) = (r.task("o/open", 7, "running", None), r.task("o/old", 7, "running", None));
    for t in [&open, &old] {
        r.step(t, &now("-4 days"), Some("passed"), &estimate(0.0));
    }
    r.waited(&mut open, Kind::Ci, &now("-4 days"), Some(3600));
    r.waited(&mut open, Kind::Ci, &now("-3 days"), None);
    let going = "(1 still going on, counted until now)";
    assert_eq!(waited("o/open"), format!("3 d 1 h 0 min {going}\n    - ci: 3 d 1 h 0 min {going}"));
    r.record.end_person_wait(open.id).unwrap();
    assert!(!waited("o/open").contains("going on"));

    // As the version before this left it.
    r.db.execute("UPDATE tasks SET state = 'waiting', waits_seen = NULL WHERE id = ?1", [old.id]).unwrap();
    assert_eq!(waited("o/old"), "unknown in 1 task(s)");
    // It goes on with this one, and what comes now is known.
    r.waited(&mut old, Kind::Gate, &now("-60 seconds"), Some(7));
    assert_eq!(waited("o/old"), "7 s, and unknown in 1 task(s)\n    - gate: 7 s");
    // Back to the version before, which ends a wait and does not say so.
    r.waited(&mut old, Kind::Disk, &now("-50 seconds"), None);
    r.db.execute("UPDATE tasks SET state = 'done', updated = '2030-01-01 00:00:00' WHERE id = ?1", [old.id]).unwrap();
    assert_eq!(waited("o/old"), "7 s, and unknown in 1 task(s)\n    - disk: unknown in 1 wait(s)\n    - gate: 7 s");
}
