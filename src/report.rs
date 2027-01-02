//! What each project used in a period, why its tasks stopped, how long they waited for the person and what they delivered.
//! It only reads the record: it calls neither the agent nor GitHub. What the record does not have is shown as unknown, never as zero.
use crate::record::{Counted, PersonWait, Question, Record, Task};
use crate::usage::{self, PaidBy};
use crate::{Kind, Result, config, keep, person};
use std::collections::{BTreeMap, BTreeSet};

const UNKNOWN: &str = "unknown";

/// Ends of a step that stop its task, as the record names them. They are only shown for a step without a kind.
const STOPS: [&str; 9] =
    ["limit", "no space", "refused", "out of time", "paused", "interrupted", "waiting", "gave up", "error"];

pub fn show(since: Option<&str>, until: Option<&str>) -> Result<()> {
    let state = config::state_folder()?;
    let record = Record::open(&state)?;
    let (since, until) = record.period(since, until)?;
    let steps = record.counted(&since, &until)?;
    let questions = record.asked()?;
    let waits = record.person_waits_in(&since, &until)?;
    let unknown_waits = record.unknown_person_waits_in(&since, &until)?;
    // After the steps, so that each one has its task.
    let tasks: BTreeMap<i64, Task> = record.tasks()?.into_iter().map(|t| (t.id, t)).collect();
    let mut projects: BTreeMap<&str, Vec<(&Counted, &Task)>> = BTreeMap::new();
    for step in &steps {
        if let Some(t) = tasks.get(&step.task) {
            projects.entry(&t.repo).or_default().push((step, t));
        }
    }
    // Such as one whose pull request was closed long after its last step.
    for t in waits.iter().filter_map(|w| tasks.get(&w.task)) {
        projects.entry(&t.repo).or_default();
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
        let of_it = |task: &i64| tasks.get(task).is_some_and(|t| t.repo == repo);
        let waits: Vec<_> = waits.iter().filter(|w| of_it(&w.task)).collect();
        waited(&waits, unknown_waits.iter().copied().filter(of_it).collect()).iter().for_each(|line| say!("  {line}"));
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
        for url in delivered {
            // Also the tasks without a step in the period: an adjustment may be from after it.
            let of_it = tasks.values().rev().filter(|t| t.pr.as_deref() == Some(url));
            say!("    - {url} (merge: {})", merge(of_it));
        }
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

/// How long the tasks waited for the person, in all and for each reason. `unknown` are the tasks that may have waits that are
/// not in the record.
fn waited(waits: &[&PersonWait], mut unknown: BTreeSet<i64>) -> Vec<String> {
    unknown.extend(waits.iter().filter(|w| w.seconds.is_none()).map(|w| w.task));
    let time = |waits: &[&PersonWait], missing: usize, of: &str| {
        let known: Vec<_> = waits.iter().filter_map(|w| w.seconds).collect();
        let time = person::waited(known.iter().sum());
        let mut text = match (known.len(), missing) {
            (_, 0) => time,
            (0, _) => format!("{UNKNOWN} in {missing} {of}"),
            _ => format!("{time}, and {UNKNOWN} in {missing} {of}"),
        };
        let now = waits.iter().filter(|w| w.goes_on).count();
        if now > 0 {
            text += &format!(" ({now} still going on, counted until now)");
        }
        text
    };
    if waits.is_empty() && unknown.is_empty() {
        return vec!["Waited for you: none".into()];
    }
    let mut lines = vec![format!("Waited for you: {}", time(waits, unknown.len(), "task(s)"))];
    let mut reasons: BTreeMap<&str, Vec<&PersonWait>> = BTreeMap::new();
    waits.iter().for_each(|w| reasons.entry(&w.reason).or_default().push(w));
    for (reason, waits) in reasons {
        let missing = waits.iter().filter(|w| w.seconds.is_none()).count();
        lines.push(format!("  - {reason}: {}", time(&waits, missing, "wait(s)")));
    }
    lines
}

/// Whether the record has the time of all the checks that ran. One that was cut is there, with its time until then, and is
/// the last one. If `gaia` itself died, the check at work left nothing, and neither did a cut one in an earlier version.
fn checks_known(s: &Counted) -> bool {
    let before_them = ["paused", "refused", "gave up"];
    let to_the_end = |outcome: &str| {
        outcome == "passed" || outcome == "failed" || outcome == "findings" || before_them.contains(&outcome)
    };
    let not_called = s.seconds == Some(0) && s.api_equivalent_usd == Some(0.0);
    s.cut || s.stage == "plan" || s.stage == "review" || not_called || s.outcome.as_deref().is_some_and(to_the_end)
}

/// The merge of a pull request, as `gaia status` shows it. `tasks` are all of its tasks, from the newest.
fn merge<'a>(tasks: impl Iterator<Item = &'a Task> + Clone) -> String {
    match tasks.clone().find_map(|t| t.merge.as_ref()) {
        Some(m) => format!("{} at {}", m.commit.as_deref().unwrap_or("unknown commit"), m.at),
        None if tasks.clone().next().is_some_and(|t| t.merge_watched) => "none seen".into(),
        None => UNKNOWN.into(),
    }
}

/// What the task is stopped by if it stops at this step. A correction that did not work leaves it stopped by the finding, also
/// after the person goes on or starts over. What failed around the correction is a stop of its own, and it is tried again.
fn kind(step: &Counted) -> Option<Kind> {
    let ended = ["failed", "limit", "gave up", "refused", "out of time"];
    let corrected = step.stage == "rework" && step.outcome.as_deref().is_some_and(|o| ended.contains(&o));
    step.kind.map(|kind| if corrected { Kind::Finding } else { kind })
}

/// Why the task stopped at this step or right after it, by the kinds that the record has. What an earlier version recorded
/// without a kind keeps the name of its outcome. An attempt that did not pass and had another one after it is not a stop.
fn reasons(step: &Counted, t: &Task, died: bool, asked: &[&Question]) -> BTreeSet<String> {
    // The two kinds of a review are asked together, so they are one stop, and so are the two of a contract. So are more
    // questions of any one kind.
    let (found, others): (Vec<&Question>, Vec<_>) = asked.iter().partition(|q| q.found());
    let (planned, others): (Vec<&Question>, Vec<_>) =
        others.into_iter().partition(|q| q.kind == "contract" || q.kind == "size");
    let mut all: BTreeSet<String> = others.iter().map(|q| format!("question ({})", q.kind)).collect();
    for together in [found, planned].iter().filter(|all| !all.is_empty()) {
        let kinds: BTreeSet<_> = together.iter().map(|q| q.kind.as_str()).collect();
        all.insert(format!("question ({})", kinds.into_iter().collect::<Vec<_>>().join(", ")));
    }
    let now = if step.last { stopped_now(step, t, died, asked) } else { None };
    if !matches!(step.outcome.as_deref(), Some("passed" | "failed" | "findings")) {
        let own = kind(step).map(Kind::name).or(step.outcome.as_deref().filter(|o| STOPS.contains(o)));
        // An earlier version recorded no kind for the correction, and the task may have it now: it is the same stop.
        let same = step.stage == "rework" && now == Some(Kind::Finding.name());
        let own = own.or(now.is_none().then_some(UNKNOWN)).filter(|_| !same);
        all.extend(own.map(String::from));
    }
    all.extend(now.map(String::from));
    all
}

/// What the task is stopped by now, after its last step. `None` if nothing, or if the step or its questions already say it.
fn stopped_now(step: &Counted, t: &Task, died: bool, asked: &[&Question]) -> Option<&'static str> {
    if died {
        return Some(Kind::Interrupted.name());
    }
    // The kind of one that is over is about how the person gave up on it.
    let over = t.state == "done" || t.state == "cancelled";
    if let Some(kind) = t.kind.filter(|_| !over && t.state != "running") {
        return (kind != Kind::Question || asked.is_empty()).then_some(kind.name());
    }
    // After the answer, what stops the task is something else, unless it did not run again yet.
    let not_yet = t.state == "waiting" && t.asks;
    let stops = |q: &&Question| match q.kind.as_str() {
        "protected" | "security" => not_yet || q.answer.as_deref().and_then(person::yes) != Some(true),
        _ => not_yet || q.answer.is_none(),
    };
    if asked.iter().any(stops) {
        return None;
    }
    let failed = match step.outcome.as_deref() {
        Some("passed") => None,
        Some("failed") => Some(kind(step).map_or("failed", Kind::name)),
        Some("findings") => Some(Kind::Finding.name()),
        // It did not end, and `gaia stop` of an earlier version only left the state.
        None if t.state == "interrupted" => None,
        _ => return None,
    };
    match t.state.as_str() {
        "interrupted" => Some(Kind::Interrupted.name()),
        "waiting" | "stopped" | "done" | "cancelled" if failed.is_some() => failed,
        // The reason is only a text, which is not interpreted.
        "waiting" | "stopped" | "failed" => Some(UNKNOWN),
        _ => None,
    }
}
