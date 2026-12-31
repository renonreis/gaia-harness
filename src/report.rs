//! What each project used in a period, why its tasks stopped and what they delivered. It only reads the record: it calls
//! neither the agent nor GitHub. What the record does not have is shown as unknown, never as zero.
use crate::record::{Counted, Question, Record, Task};
use crate::usage::{self, PaidBy};
use crate::{Result, config, keep, person};
use std::collections::{BTreeMap, BTreeSet};

const UNKNOWN: &str = "unknown";

/// Ends of a step that stop its task, as the record and `gaia status` name them.
const STOPS: [&str; 9] =
    ["limit", "no space", "refused", "out of time", "paused", "interrupted", "waiting", "gave up", "error"];

pub fn show(since: Option<&str>, until: Option<&str>) -> Result<()> {
    let state = config::state_folder()?;
    let record = Record::open(&state)?;
    let (since, until) = record.period(since, until)?;
    let steps = record.counted(&since, &until)?;
    let questions = record.asked()?;
    // After the steps, so that each one has its task.
    let tasks: BTreeMap<i64, Task> = record.tasks()?.into_iter().map(|t| (t.id, t)).collect();
    let mut projects: BTreeMap<&str, Vec<(&Counted, &Task)>> = BTreeMap::new();
    for step in &steps {
        if let Some(t) = tasks.get(&step.task) {
            projects.entry(&t.repo).or_default().push((step, t));
        }
    }
    say!("Steps that started from {since} to {until}, in local time");
    if projects.is_empty() {
        say!("\nNone.");
    }
    for (repo, steps) in projects {
        let count = steps.iter().map(|(_, t)| t.id).collect::<BTreeSet<_>>().len();
        say!("\n{repo}: {} step(s) of {count} task(s)", steps.len());
        costs(&steps).iter().for_each(|line| say!("  {line}"));
        let agent = time(steps.iter().map(|(s, _)| (s.seconds.unwrap_or(0), s.seconds.is_some())));
        let checks = time(steps.iter().map(|(s, _)| (s.checks, checks_known(s))));
        say!("  Agent: {agent}. Checks: {checks}");
        let at_work = |s: &Counted, t: &Task| s.last && s.outcome.is_none() && !keep::is_free(&state, t);
        let (working, ended): (Vec<_>, Vec<_>) = steps.iter().partition(|(s, t)| at_work(s, t));
        if !working.is_empty() {
            say!("  Still at work: {} step(s)", working.len());
        }
        let mut stops: BTreeMap<String, u64> = BTreeMap::new();
        for (step, t) in ended {
            let after: Vec<_> = questions.iter().filter(|(id, _)| *id == step.id).map(|(_, q)| q).collect();
            // As in `gaia status`: without its lock, nobody is working on it.
            let died = step.last && t.state == "running" && keep::is_free(&state, t);
            reasons(step, t, died, &after).into_iter().for_each(|reason| *stops.entry(reason).or_default() += 1);
        }
        say!("  Stops:{}", if stops.is_empty() { " none" } else { "" });
        stops.iter().for_each(|(reason, times)| say!("    - {reason}: {times}"));
        // An adjustment has the pull request of the task that it adjusts.
        let delivered: BTreeSet<_> = steps.iter().filter_map(|(_, t)| t.pr.as_deref()).collect();
        say!(
            "  Pull requests: {}",
            if delivered.is_empty() { "none recorded".into() } else { delivered.len().to_string() }
        );
        delivered.iter().for_each(|url| say!("    - {url} (merge: {UNKNOWN})"));
    }
    Ok(())
}

/// A line for each kind of cost, never added together. The unknown kind is left out if the agent was not even called.
fn costs(steps: &[(&Counted, &Task)]) -> Vec<String> {
    let mut lines = Vec::new();
    for kind in [Some(PaidBy::ApiKey), Some(PaidBy::Subscription), None] {
        let all: Vec<_> = steps.iter().filter(|(s, _)| s.paid_by == kind).map(|(s, _)| s.api_equivalent_usd).collect();
        let (usd, missing) = (all.iter().flatten().sum::<f64>(), all.iter().filter(|c| c.is_none()).count());
        if all.is_empty() || kind.is_none() && usd == 0.0 && missing == 0 {
            continue;
        }
        let line = usage::cost(kind, (usd > 0.0 || missing == 0).then_some(usd));
        lines.push(if missing > 0 { format!("{line} Without the cost of {missing} step(s).") } else { line });
    }
    if lines.is_empty() {
        lines.push("Cost: none, the agent was not called.".into());
    }
    lines
}

/// Adds up what was recorded, and says in how many steps it is not everything.
fn time(all: impl Iterator<Item = (u64, bool)>) -> String {
    let (seconds, missing) = all.fold((0, 0), |(sum, n), (seconds, known)| (sum + seconds, n + u64::from(!known)));
    match (seconds, missing) {
        (_, 0) => usage::time(seconds),
        (0, _) => UNKNOWN.into(),
        _ => format!("{}, and {UNKNOWN} in {missing} step(s)", usage::time(seconds)),
    }
}

/// Whether the checks that ended are all that ran. One that was cut leaves no time in the record.
fn checks_known(s: &Counted) -> bool {
    let before_them = ["paused", "refused", "gave up"];
    let to_the_end = |outcome: &str| {
        outcome == "passed" || outcome == "failed" || outcome == "findings" || before_them.contains(&outcome)
    };
    let not_called = s.seconds == Some(0) && s.api_equivalent_usd == Some(0.0);
    s.stage == "plan" || s.stage == "review" || not_called || s.outcome.as_deref().is_some_and(to_the_end)
}

/// Why the task stopped at this step or right after it, from what the record has a name for. An attempt that did not pass
/// and had another one after it is not a stop.
fn reasons(step: &Counted, t: &Task, died: bool, asked: &[&Question]) -> BTreeSet<String> {
    // Questions of the same kind are asked together, so they are one stop.
    let mut all: BTreeSet<String> = asked.iter().map(|q| format!("question ({})", q.kind)).collect();
    // After the answer, what stops the task is something else, unless it did not run again yet.
    let not_yet = t.state == "waiting" && t.asks;
    let stops = |q: &&Question| match q.kind.as_str() {
        "protected" | "security" => not_yet || q.answer.as_deref().and_then(person::yes) != Some(true),
        _ => not_yet || q.answer.is_none(),
    };
    match step.outcome.as_deref() {
        Some(ended @ ("passed" | "failed" | "findings")) => {
            // A review that found something counts here as one that did not pass.
            let ended = if ended == "findings" { "failed" } else { ended };
            if step.last && !asked.iter().any(stops) {
                let reason = match (ended, t.state.as_str()) {
                    (_, "interrupted") => Some("interrupted"),
                    (_, "running") if died => Some("interrupted"),
                    ("failed", "waiting" | "stopped" | "done" | "cancelled") => Some("failed"),
                    // The reason is only a text, which is not interpreted.
                    (_, "waiting" | "stopped" | "failed") => Some(UNKNOWN),
                    _ => None,
                };
                all.extend(reason.map(String::from));
            }
        }
        Some(outcome) if STOPS.contains(&outcome) => drop(all.insert(outcome.into())),
        _ => drop(all.insert(UNKNOWN.into())),
    }
    all
}
