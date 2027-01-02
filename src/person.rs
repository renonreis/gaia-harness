//! Everything addressed to the person: warnings, questions at the terminal and the status.
use crate::config::{Personal, Project};
use crate::github::End;
use crate::progress::clean as printable;
use crate::record::{Check, Question, Record, Task, Total, Unknown};
use crate::{Kind, Result, cmd, config, fail, git::Repo, github, keep, progress, review, usage};
use std::io::{self, BufRead, IsTerminal};

/// Warns that something is waiting. A failure here never gets in the way of the task.
pub fn notify(personal: &Personal, text: &str) {
    let text: String = text.chars().take(200).collect();
    let mut command = match personal.notify.split_first() {
        Some((program, args)) => {
            let mut c = cmd::new(program);
            c.args(args);
            c
        }
        None if cfg!(target_os = "macos") => {
            let mut c = cmd::new("osascript");
            // The text goes as an argument, so nothing in it can become a command.
            c.args([
                "-e",
                "on run argv",
                "-e",
                "display notification (item 1 of argv) with title \"gaia\"",
                "-e",
                "end run",
            ]);
            c
        }
        None => return,
    };
    let _ = cmd::run(command.arg(text), b"");
}

/// Asked again with each answer, so it says that a no does not take back a yes.
const MAY_CHANGE_IMAGES: &str = "May a correction after CI change images? One yes counts for the whole task, whatever the \
    other answers say. Yes or no";

/// Asks at the terminal. `None` when nobody is there or the person prefers to leave it for later.
/// With the answer, whether they asked for a change to the images, which is only asked if the project is `visual`.
pub fn ask(q: &Question, issue: u64, visual: bool) -> Result<Option<(String, bool)>> {
    if !io::stdin().is_terminal() {
        return Ok(None);
    }
    say!("\n{}\n  Recommendation: {}", q.question, q.recommendation);
    ask_with(q, issue, visual, |text| {
        progress::out(format!("{text} (empty leaves it for later): "));
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line)?;
        Ok(line.trim().to_string())
    })
}

fn ask_with(
    q: &Question,
    issue: u64,
    visual: bool,
    mut read: impl FnMut(&str) -> Result<String>,
) -> Result<Option<(String, bool)>> {
    let contract = q.kind == "contract";
    loop {
        let text = read(match q.kind.as_str() {
            "contract" => "Your answer, or `r` to accept the recommendation",
            "size" => "`split` or `whole`",
            _ => "Yes or no",
        })?;
        let mut instead = None;
        match text.as_str() {
            "" => return Ok(None),
            "r" if contract => return Ok(Some((q.recommendation.clone(), false))),
            no if q.kind == "review" && yes(no) == Some(false) => {
                match read("What do you want instead? This text goes to the pull request")? {
                    text if text.is_empty() => return Ok(None),
                    text => instead = Some(text),
                }
            }
            _ => (),
        }
        // A typo must not count as a no.
        let answer = match given(q, issue, visual, &text, instead.as_deref()) {
            Ok(answer) => answer,
            Err(why) => {
                say!("{why}");
                continue;
            }
        };
        if instead.is_none() || !visual {
            return Ok(Some((answer, false)));
        }
        loop {
            let text = read(MAY_CHANGE_IMAGES)?;
            match yes(&text) {
                Some(images) => return Ok(Some((answer, images))),
                None if text.is_empty() => return Ok(None),
                None => say!("this question needs a yes or a no"),
            }
        }
    }
}

/// What goes to the record, or why the answer cannot be used. About a decision that the review found, the person says
/// which of the two it is, so nothing has to guess it from their words.
fn given(
    q: &Question,
    issue: u64,
    visual: bool,
    text: &str,
    instead: Option<&str>,
) -> std::result::Result<String, String> {
    match (q.kind.as_str(), yes(text), instead.map(str::trim)) {
        ("review", Some(true), None) => Ok("yes".into()),
        ("review", Some(false), Some(instead)) if !instead.is_empty() => Ok(format!("no. Instead: {instead}")),
        ("review", ..) => Err(format!("this answer was not recorded.\n{}", how(q, issue, visual))),
        (_, _, Some(_)) => Err("`--instead` is only for a decision that the review found".into()),
        // Only these words: code is never written because of an answer that means something else.
        ("size", ..) => match text.trim().to_lowercase().as_str() {
            answer @ ("whole" | "split") => Ok(answer.into()),
            _ => Err(format!("this answer was not recorded.\n{}", how(q, issue, visual))),
        },
        ("contract", ..) | (_, Some(_), _) => Ok(text.into()),
        _ => Err("this question needs a yes or a no".into()),
    }
}

/// The questions that came with the contract of a task, to be answered.
pub fn ask_about_contract(record: &Record, t: &Task) -> Result<()> {
    t.contract()?.questions.iter().try_for_each(|q| record.ask(t.id, "contract", &q.question, &q.recommendation))
}

/// Records an answer. The other questions of a contract that looked too large only come after the one about its size, and
/// before its answer, so that the wait for the person goes on.
pub fn settle(record: &Record, t: &Task, q: &Question, answer: &str, images: bool) -> Result<()> {
    if q.kind == "size" && answer == "whole" {
        ask_about_contract(record, t)?;
    }
    record.answer(q.id, answer, images)
}

/// Ends, without saving it, a task that the person chose to split, and returns what they read. An adjustment ends alone: its
/// pull request stays as it was, and takes another one.
pub fn split(t: &mut Task) -> Result<String> {
    let (issue, parts) = (t.issue, t.contract()?.parts());
    t.reason = "split, as you answered".into();
    Ok(match &t.pr {
        None => {
            (t.state, t.stage, t.kind) = ("cancelled".into(), "plan".into(), Some(Kind::Other));
            format!(
                "Issue #{issue}: the task ended to be split, and no code was written. gaia does not create issues: these \
                 parts are ready for you to open.\n\n{parts}"
            )
        }
        Some(pr) => {
            (t.state, t.stage, t.kind) = ("done".into(), "done".into(), None);
            format!(
                "Issue #{issue}: the adjustment ended to be split, and no code was written for it. The pull request stays \
                 open: {pr}\nAsk for one part at a time: gaia correct {issue} \"<part>\" --why \"<reason>\" \
                 --apply\n\n{parts}"
            )
        }
    })
}

/// Whether CI compares images in the project of this task. An adjustment starts from the pull request, which may have
/// changed the file, so the start of the first task counts too. When it cannot be read, a notice too many is better.
pub fn visual(repo: &Repo, record: &Record, t: &Task) -> Result<bool> {
    let compares = |t: &Task| match repo.show(&t.base_commit, "gaia.toml") {
        Ok(text) => toml::from_str::<Project>(&text.unwrap_or_default()).map_or(true, |p| !p.visual_checks.is_empty()),
        Err(_) => true,
    };
    Ok(compares(t) || record.earlier(t)?.iter().any(compares))
}

/// How to answer a question later, from the command line.
pub fn how(q: &Question, issue: u64, visual: bool) -> String {
    if q.kind == "size" {
        return format!("  To split it: gaia answer {issue} split\n  To go on whole: gaia answer {issue} whole");
    }
    if q.kind != "review" {
        return format!("  Answer with: gaia answer {issue} \"<answer>\"");
    }
    let mut text = format!(
        "  To keep it: gaia answer {issue} yes\n  To change it: gaia answer {issue} no --instead \"<what you want>\"\n  This text goes to the pull request."
    );
    if visual {
        text += "\n  A correction after CI changes no image, unless you add --images after that text.";
    }
    text
}

/// `None` when it is neither a yes nor a no.
pub fn yes(text: &str) -> Option<bool> {
    match text.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().as_str() {
        "yes" | "y" | "sim" | "s" => Some(true),
        "no" | "n" | "não" | "nao" => Some(false),
        _ => None,
    }
}

fn search(record: &Record, issue: u64) -> Result<Option<Task>> {
    let folder = Repo::here()?.0.to_string_lossy().into_owned();
    Ok(record.tasks()?.into_iter().find(|t| t.issue == issue && t.folder == folder))
}

fn missing(issue: u64) -> String {
    format!("there is no task for issue #{issue} in this project")
}

fn find(record: &Record, issue: u64) -> Result<Task> {
    match search(record, issue)? {
        Some(t) => Ok(t),
        None => fail(missing(issue)),
    }
}

pub fn answer(issue: u64, text: &str, instead: Option<&str>, images: bool) -> Result<()> {
    let state = config::state_folder()?;
    let record = Record::open(&state)?;
    let mut t = find(&record, issue)?;
    // A no about security only makes the task wait, so it can still be accepted, and it comes before the others. So can
    // what the author did not change in the round for it.
    let next = |t: &Task| {
        let open = record.questions(t.id)?.into_iter().find(|q| q.refused() || q.answer.is_none());
        Ok::<_, crate::Stop>(match open {
            None => review::still_refused(&record, t)?.into_iter().next(),
            open => open,
        })
    };
    let none = || fail(format!("issue #{issue} has no open question"));
    let Some(q) = next(&t)? else { return none() };
    // This answer may end the task, so nobody else may be at work on it, not even with the same question at a terminal.
    let _lock = if q.kind == "size" {
        let Some(lock) = keep::lock(&state, &keep::name(&t.repo, issue))? else {
            return fail(format!("issue #{issue} is being worked on; answer it there, or stop it first"));
        };
        // Until the lock, it could change.
        t = find(&record, issue)?;
        if t.is_over() || next(&t)?.is_none_or(|now| now.id != q.id) {
            return none();
        }
        Some(lock)
    } else {
        None
    };
    if q.instead() && (yes(text) != Some(true) || instead.is_some()) {
        return fail(format!(
            "this answer was not recorded. The author already had the only round for it.\n  To accept it after all: gaia \
             answer {issue} yes"
        ));
    }
    let visual = visual(&Repo::here()?, &record, &t)?;
    let given = given(&q, issue, visual, text, instead).or_else(fail)?;
    let parts = if q.kind == "size" && given == "split" { Some(split(&mut t)?) } else { None };
    record.together(|| {
        settle(&record, &t, &q, &given, images)?;
        if parts.is_some() {
            return record.save(&t);
        }
        // Also if it waited because of what the author did not change, which has a reason of its own.
        if next(&t)?.is_none() { record.end_person_wait(t.id) } else { Ok(()) }
    })?;
    say!("Answered: {}", q.question);
    if let Some(parts) = parts {
        say!("\n{parts}");
        return Ok(());
    }
    if visual && instead.is_some() && !images {
        say!("Without --images, this answer does not let a correction after CI change an image.");
    }
    match next(&t)? {
        Some(q) if q.refused() => say!("The task waits. To accept it after all: gaia answer {issue} yes"),
        Some(q) if q.instead() => {
            say!("You also refused: {}\n  The task waits. To accept it too: gaia answer {issue} yes", q.question)
        }
        Some(q) => {
            say!("Next question: {}\n  Recommendation: {}\n{}", q.question, q.recommendation, how(&q, issue, visual))
        }
        None => say!("No more questions. Continue with: gaia run {issue}"),
    }
    Ok(())
}

pub fn correct(issue: u64, correction: &str, reason: &str) -> Result<()> {
    let record = Record::open(&config::state_folder()?)?;
    record.correct(find(&record, issue)?.id, correction, reason)
}

pub fn cancel(issue: u64, force: bool) -> Result<()> {
    let state = config::state_folder()?;
    let _others = keep::with_others(&state)?;
    let record = Record::open(&state)?;
    let mut t = find(&record, issue)?;
    let Some(_lock) = keep::lock(&state, &keep::name(&t.repo, issue))? else {
        return fail(format!("issue #{issue} is being worked on; stop it first"));
    };
    // It may have gone on while this waited.
    t = find(&record, issue)?;
    if let Some(url) = t.pr.clone() {
        let asked = if t.merge.is_none() { github::end(&Repo::here()?, &url) } else { Ok(None) };
        match asked {
            Ok(Some(End::Merged(merge))) => {
                record.save_merge(&url, &merge)?;
                t.merge = Some(merge);
            }
            Ok(_) => (),
            Err(why) => warn!("gaia: could not check if {url} was merged: {why}"),
        }
    } else if let Err(why) = keep::unsaved_merge(&record, &Repo::here()?, &mut t) {
        warn!("gaia: could not check if the pull request of the branch {} was merged: {why}", t.branch);
    }
    let url = t.pr.clone().unwrap_or_default();
    // One that was cancelled before the merge stays cancelled.
    if t.merge.is_some() && t.state != "cancelled" {
        // Before the worktree, which may have work of the person and then stays.
        keep::end_merged(&record, &mut t)?;
        say!("Issue #{issue}: the pull request was merged, so the task is done, and not cancelled. {url}");
        if force {
            keep::forget(&state, &t)?;
        }
        return keep::discard(&state, &record, &mut t, "done", None, "");
    }
    if force {
        keep::forget(&state, &t)?;
    } else {
        keep::untouched(&state, &record, &t)?;
    }
    keep::discard(&state, &record, &mut t, "cancelled", Kind::Other, "by the person")?;
    say!("Issue #{issue} cancelled. Its logs stay, and a pull request already open stays open.");
    Ok(())
}

/// Shows the logs that may be deleted, of every project, and deletes them only with `yes`.
pub fn clean(yes: bool) -> Result<()> {
    let state = config::state_folder()?;
    let _others = if yes { Some(keep::with_others(&state)?) } else { None };
    let record = Record::open(&state)?;
    let (mut runs, mut bytes, mut failed, mut busy) = (0, 0, 0, 0);
    for old in record.finished_runs(keep::YEARS)? {
        let folder = state.join("runs").join(&old.run);
        let logs = keep::logs(&folder);
        if logs.is_empty() {
            continue;
        }
        let name = format!("{}#{}, run {}", old.repo, old.issue, old.run);
        let deleted = if yes {
            keep::delete_logs(&state, &record, &old.run)
        } else {
            let t = Task { repo: old.repo, issue: old.issue, ..Task::default() };
            Ok(keep::is_free(&state, &t).then(|| logs.iter().map(|log| keep::size(log)).sum()))
        };
        match deleted {
            Ok(Some(size)) => {
                (runs, bytes) = (runs + 1, bytes + size);
                say!("{name}: ended {} UTC, {:.1} MB in {}", old.ended, size as f64 / 1e6, folder.display());
            }
            Ok(None) => {
                busy += 1;
                say!("{name}: its issue is being worked on, so its logs stay");
            }
            Err(why) => {
                failed += 1;
                warn!("gaia: {name}: not all of its logs could be deleted: {why}");
            }
        }
    }
    let mb = bytes as f64 / 1e6;
    match (runs, yes) {
        (0, _) if failed + busy > 0 => say!("\nNo logs were deleted."),
        (0, _) => say!("No logs to delete: none is of a finished task and more than {} years old.", keep::YEARS),
        (_, true) => {
            say!("\nDeleted the logs of {runs} run(s), {mb:.1} MB. The record, the changes and the reviews stay.")
        }
        (_, false) => {
            say!("\nThe logs of {runs} run(s), {mb:.1} MB, may be deleted. Nothing was deleted.");
            say!("To delete them, with no way back: gaia clean --yes");
        }
    }
    if failed > 0 { fail(format!("the logs of {failed} run(s) could not be deleted")) } else { Ok(()) }
}

/// What the whole task consumed.
pub fn total(record: &Record, task: i64) -> Result<()> {
    let Total { seconds, tokens, costs, unknown, unknown_tokens } = record.total(task)?;
    say!("\nTotal: {} of agent and checks. {} {tokens}", usage::time(seconds), usage::costs(&costs));
    if unknown > 0 {
        say!("Not included: {unknown} use(s) of the agent that did not say the cost, such as an interrupted one.");
    }
    if unknown_tokens > 0 {
        say!(
            "Not all the tokens are included: {unknown_tokens} step(s) did not say all of them, such as an interrupted one."
        );
    }
    Ok(())
}

/// What the record has of a check. The names come from the project, so nothing in them may command the terminal.
fn check(record: &Record, c: &Check) -> Result<()> {
    let result = if c.cut {
        "cut"
    } else if c.passed {
        "passed"
    } else {
        "failed"
    };
    let code = c.exit_code.map_or("unknown".into(), |code| code.to_string());
    let (started, took) = (record.clock(c.started)?, usage::time(c.seconds));
    say!("  Check {}: {result}, started {started}, duration {took}, exit code {code}", printable(&c.command));
    match &c.failed_tests {
        _ if c.passed => (),
        None => say!("    Failed tests: unknown"),
        Some(names) => {
            say!("    Failed tests:");
            names.iter().for_each(|name| say!("    - {}", printable(name)));
        }
    }
    Ok(())
}

/// How long something waited for the person, which may be days.
pub fn waited(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60);
    match (days, hours) {
        (0, 0) => usage::time(seconds),
        (0, _) => format!("{hours} h {minutes} min"),
        _ => format!("{days} d {hours} h {minutes} min"),
    }
}

/// Each time that a task, or this part of it, waited for the person.
fn person_waits(record: &Record, t: &Task, of: &str) -> Result<()> {
    let (waits, unknown) = record.person_waits(t.id)?;
    match unknown {
        Unknown::None => (),
        Unknown::Until(at) => say!("\nWaits for you{of} until {}: unknown", record.clock(Some(at))?),
        Unknown::All if waits.is_empty() => say!("\nWaits for you{of}: unknown"),
        Unknown::All => say!("\nOther waits for you{of}: unknown"),
    }
    for w in waits {
        let (started, took) = (record.clock(Some(w.started))?, w.seconds.map_or("unknown".into(), waited));
        let end = if w.goes_on {
            format!("still going on, duration until now {took}")
        } else {
            format!("ended {}, duration {took}", record.clock(w.ended)?)
        };
        say!("\nWait for you{of}: {}, started {started}, {end}", w.reason);
    }
    Ok(())
}

pub fn status(issue: Option<u64>) -> Result<()> {
    let state = config::state_folder()?;
    let record = Record::open(&state)?;
    // Without its lock, nobody is working on it: whatever says so was interrupted.
    let shown = |t: &Task| {
        let interrupted = t.state == "running" && keep::is_free(&state, t);
        if interrupted { "interrupted".to_string() } else { t.state.clone() }
    };
    let kind = |t: &Task| {
        let kind = if shown(t) == t.state { t.kind } else { Some(Kind::Interrupted) };
        kind.map(Kind::name)
    };
    if let Some(issue) = issue {
        let Some(t) = search(&record, issue)? else {
            return fail(format!("{}. Start one with: gaia run {issue}", missing(issue)));
        };
        say!("#{} {}\nState: {} ({})", t.issue, t.title, shown(&t), t.stage);
        say!("Base: {} {}", t.base, t.base_commit);
        for (name, value) in [
            ("Kind", kind(&t).map(String::from)),
            ("Reason", Some(t.reason.clone())),
            ("Risk", t.risk.clone()),
            ("Pull request", t.pr.clone()),
        ] {
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                say!("{name}: {value}");
            }
        }
        match (&t.merge, &t.pr) {
            (Some(m), _) => say!("Merge: {} at {}", m.commit.as_deref().unwrap_or("unknown commit"), m.at),
            (None, Some(_)) if !t.merge_watched => say!("Merge: unknown"),
            _ => (),
        }
        if let Ok(contract) = t.contract() {
            say!("\n{}\n", contract.shown());
        }
        for q in record.questions(t.id)? {
            say!("Question: {}\n  Recommendation: {}", q.question, q.recommendation);
            say!("  Answer: {}", q.answer.as_deref().unwrap_or("(waiting)"));
            if q.splits() {
                say!("\n{}\n", t.contract()?.parts());
            }
            if q.instead() && visual(&Repo::here()?, &record, &t)? {
                say!("  Lets a correction after CI change images: {}", if q.images { "yes" } else { "no" });
            }
        }
        t.findings().iter().for_each(|f| say!("Found and not changed: {f}"));
        for (correction, reason) in record.corrections(t.id)? {
            say!("Correction: {correction}\n  Reason: {reason}");
        }
        let mut parts = record.earlier(&t)?;
        let adjusts = !parts.is_empty();
        parts.push(t.clone());
        let steps = parts.iter().map(|part| record.history(part.id)).collect::<Result<Vec<_>>>()?;
        for (i, step) in steps.into_iter().enumerate().flat_map(|(i, all)| all.into_iter().map(move |s| (i, s))) {
            let agent = step.seconds.0.map_or("unknown time".into(), usage::time);
            let part = if !adjusts { String::new() } else { format!(" (part {} of {})", i + 1, parts.len()) };
            say!("\n{}{part}\n  Agent: {agent}. Checks: {}", step.title, usage::time(step.seconds.1));
            let turns = step.turns.map_or("unknown".into(), usage::number);
            let cost = usage::cost(step.paid_by, step.tokens.api_equivalent_usd);
            say!("  {cost} {}. Turns: {turns}", step.tokens);
            step.checks.iter().try_for_each(|c| check(&record, c))?;
            let measures = step.measures.map_or("Sandboxes: unknown".into(), |m| m.to_string());
            measures.lines().for_each(|line| say!("  {line}"));
            let logs = state.join("runs").join(&step.run);
            match usage::tools(&logs.join("events.jsonl")) {
                Some(tools) => tools.iter().for_each(|t| say!("  - {t}")),
                None => say!("  - tools: unknown"),
            }
            usage::context(&logs.join("events.jsonl")).to_string().lines().for_each(|line| say!("  {line}"));
            if let Some(review) = review::of_run(&logs) {
                review.to_string().lines().for_each(|line| say!("  {line}"));
                if !review.findings.is_empty() {
                    let all = record.findings(&step.run)?.map(|all| {
                        all.iter()
                            .map(|f| format!("{} {}", f.number, review::done(&f.fate)))
                            .collect::<Vec<_>>()
                            .join(", ")
                    });
                    say!("  What was done with each finding: {}", all.unwrap_or("unknown".into()));
                }
            }
            step.kind.iter().for_each(|kind| say!("  Kind: {}", kind.name()));
            step.detail.lines().for_each(|line| say!("  {line}"));
            say!("  Logs: {}", logs.display());
        }
        for (i, part) in parts.iter().enumerate() {
            let of = if !adjusts { String::new() } else { format!(" (part {} of {})", i + 1, parts.len()) };
            for wait in record.ci_waits(part)? {
                let took = wait.seconds.map_or("unknown".into(), usage::time);
                say!("\nWait for CI{of}: started {}, duration {took}", record.clock(wait.started)?);
            }
            person_waits(&record, part, &of)?;
        }
        total(&record, t.id)?;
        return Ok(());
    }
    let tasks = record.tasks()?;
    for t in &tasks {
        let extra = t.pr.clone().unwrap_or_else(|| t.reason.lines().next().unwrap_or_default().to_string());
        let (kind, minutes) = (kind(t).unwrap_or_default(), t.seconds.div_ceil(60));
        say!("#{:<5} {:<12} {kind:<11} {:<8} {minutes:>3} min  {}  {extra}", t.issue, shown(t), t.stage, t.title);
    }
    if tasks.is_empty() {
        say!("No tasks yet. Start one with: gaia run <issue>");
    }
    say!("\nLogs and record: {:.1} MB in {}", keep::size(&state) as f64 / 1e6, state.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(kind: &str) -> Question {
        let (id, question, recommendation) = (1, "Keep it?".into(), "Ask".into());
        Question { id, kind: kind.into(), question, recommendation, answer: None, images: false }
    }

    #[test]
    fn only_a_yes_or_a_no_counts_as_one() {
        for (text, meaning) in [
            ("Yes.", Some(true)),
            (" SIM! ", Some(true)),
            ("No.", Some(false)),
            ("NÃO...", Some(false)),
            ("yes, but in blue", None),
            ("não sei", None),
            ("", None),
        ] {
            assert_eq!(yes(text), meaning, "{text}");
        }
        for kind in ["security", "protected"] {
            assert_eq!(given(&about(kind), 7, true, "no", None).as_deref(), Ok("no"));
            assert!(
                given(&about(kind), 7, true, "no", Some("use blue")).is_err()
                    && given(&about(kind), 7, true, "ok", None).is_err()
            );
        }
        assert_eq!(given(&about("contract"), 7, true, "Use blue", None).as_deref(), Ok("Use blue"));
        assert_eq!(given(&about("size"), 7, true, " Whole ", None).as_deref(), Ok("whole"));
        assert_eq!(given(&about("size"), 7, true, "split", None).as_deref(), Ok("split"));
        for unclear in ["yes", "no", "r", "go on", "whole, but in blue", ""] {
            assert!(given(&about("size"), 7, true, unclear, None).is_err(), "{unclear}");
        }
    }

    #[test]
    fn at_the_terminal_a_no_asks_what_to_do_instead() {
        for (lines, recorded) in [
            (&["Go ahead", "Sim"][..], Some("yes")),
            (&["não", "yes"], Some("no. Instead: yes")),
            (&["no", ""], None),
            (&[""], None),
        ] {
            let mut left = lines.iter();
            let answer = ask_with(&about("review"), 7, false, |_| Ok(left.next().unwrap().to_string())).unwrap();
            assert_eq!((answer, left.len()), (recorded.map(|text| (text.to_string(), false)), 0), "{lines:?}");
        }
    }

    #[test]
    fn at_the_terminal_the_images_are_asked_about_where_ci_compares_them() {
        let blue = |images| Some(("no. Instead: Add an image".to_string(), images));
        for (lines, recorded) in [
            (&["no", "Add an image", "yes"][..], blue(true)),
            (&["no", "Add an image", "Não."], blue(false)),
            (&["no", "Add an image", ""], None),
            (&["no", "Add an image", "only one", "sim"], blue(true)),
            (&["no", ""], None),
            (&["yes"], Some(("yes".into(), false))),
        ] {
            let (mut left, mut asked) = (lines.iter(), String::new());
            let read = |text: &str| {
                asked = text.into();
                Ok(left.next().unwrap().to_string())
            };
            let answer = ask_with(&about("review"), 7, true, read).unwrap();
            assert_eq!((answer, left.len()), (recorded, 0), "{lines:?}");
            assert_eq!(asked.contains("images"), lines.len() > 2, "{lines:?}: {asked}");
            assert_eq!(asked.contains("One yes counts for the whole task"), lines.len() > 2, "{lines:?}: {asked}");
        }
    }
}
