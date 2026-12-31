//! `gaia report`: what each project used in a period, why its tasks stopped and what they delivered.
#[allow(dead_code)] // only starts the command
mod common;

use common::Folder;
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
  Stops: none
  Pull requests: none recorded

o/two: 1 step(s) of 1 task(s)
  Estimate at API prices, with a subscription: US$ 0.25.
  Agent: 10 s. Checks: 0 s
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
    - https://github.com/o/r/pull/10 (merge: unknown)
    - https://github.com/o/r/pull/11 (merge: unknown)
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
  Stops: none
  Pull requests: none recorded

o/lost: 1 step(s) of 1 task(s)
  Unknown if charged or an estimate, at API prices: unknown. Without the cost of 1 step(s).
  Agent: unknown. Checks: unknown
  Stops:
    - unknown: 1
  Pull requests: 1
    - https://github.com/o/lost/pull/1 (merge: unknown)

o/part: 3 step(s) of 1 task(s)
  Estimate at API prices, with a subscription: US$ 2.00. Without the cost of 1 step(s).
  Agent: 20 s, and unknown in 1 step(s). Checks: 3 s, and unknown in 2 step(s)
  Stops:
    - interrupted: 1
    - unknown: 2
  Pull requests: none recorded
";
    assert_eq!(r.december(), expected);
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
