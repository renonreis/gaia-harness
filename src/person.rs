//! Everything addressed to the person: warnings, questions at the terminal and the status.
use crate::config::Personal;
use crate::record::{Question, Record, Task};
use crate::{Result, cmd, config, fail, git::Repo, keep, review, usage};
use std::io::{self, BufRead, IsTerminal, Write};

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

/// Asks at the terminal. `None` when nobody is there or the person prefers to leave it for later.
pub fn ask(q: &Question) -> Result<Option<String>> {
    if !io::stdin().is_terminal() {
        return Ok(None);
    }
    say!("\n{}\n  Recommendation: {}", q.question, q.recommendation);
    let hint = match q.kind.as_str() {
        "contract" => "`r` accepts the recommendation",
        "review" => "yes keeps it, or say what you want instead",
        _ => "yes or no",
    };
    loop {
        print!("Your answer ({hint}; empty leaves it for later): ");
        io::stdout().flush()?;
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line)?;
        match line.trim() {
            "" => return Ok(None),
            "r" if q.kind == "contract" => return Ok(Some(q.recommendation.clone())),
            // A typo must not count as a no.
            text if wrong(q, text).is_none() => return Ok(Some(text.to_string())),
            _ => (),
        }
    }
}

/// Why an answer cannot be used, if it cannot.
fn wrong(q: &Question, text: &str) -> Option<&'static str> {
    match (q.kind.as_str(), yes(text)) {
        ("contract", _) | (_, Some(true)) => None,
        // One or two letters are a typo, or a no in some way.
        ("review", no) => (no.is_some() || text.trim().chars().count() < 3)
            .then_some("this needs a yes, which keeps it, or what you want instead"),
        (_, None) => Some("this question needs a yes or a no"),
        _ => None,
    }
}

/// `None` when it is neither a yes nor a no.
pub fn yes(text: &str) -> Option<bool> {
    match text.trim().to_lowercase().as_str() {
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

pub fn answer(issue: u64, text: &str) -> Result<()> {
    let record = Record::open(&config::state_folder()?)?;
    let t = find(&record, issue)?;
    let mut open = record.questions(t.id)?.into_iter().filter(|q| q.answer.is_none());
    let Some(q) = open.next() else {
        return fail(format!("issue #{issue} has no open question"));
    };
    if let Some(why) = wrong(&q, text) {
        return fail(why);
    }
    record.answer(q.id, text)?;
    say!("Answered: {}", q.question);
    match open.next() {
        Some(next) => say!("Next question: {}\n  Recommendation: {}", next.question, next.recommendation),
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
    let Some(_lock) = keep::lock(&state)? else {
        return fail("a task is running; stop it first");
    };
    let record = Record::open(&state)?;
    let mut t = find(&record, issue)?;
    if force {
        keep::forget(&state, &t)?;
    } else {
        keep::untouched(&state, &record, &t)?;
    }
    keep::discard(&state, &record, &mut t, "cancelled", "by the person")?;
    say!("Issue #{issue} cancelled. Its logs stay, and a pull request already open stays open.");
    Ok(())
}

/// What the whole task consumed.
pub fn total(record: &Record, task: i64) -> Result<()> {
    let (seconds, tokens, unknown) = record.total(task)?;
    say!("\nTotal: {} of agent and checks. {tokens}", usage::time(seconds));
    if unknown > 0 {
        say!("Not included: {unknown} use(s) of the agent that did not say, such as an interrupted one.");
    }
    Ok(())
}

pub fn status(issue: Option<u64>) -> Result<()> {
    let state = config::state_folder()?;
    let record = Record::open(&state)?;
    // Without the lock, nobody is running: whatever says so was interrupted.
    let running = keep::lock(&state)?.is_none();
    let shown = |t: &Task| if t.state == "running" && !running { "interrupted".to_string() } else { t.state.clone() };
    if let Some(issue) = issue {
        let Some(t) = search(&record, issue)? else {
            return fail(format!("{}. Start one with: gaia run {issue}", missing(issue)));
        };
        say!("#{} {}\nState: {} ({})", t.issue, t.title, shown(&t), t.stage);
        say!("Base: {} {}", t.base, t.base_commit);
        for (name, value) in
            [("Reason", Some(t.reason.clone())), ("Risk", t.risk.clone()), ("Pull request", t.pr.clone())]
        {
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                say!("{name}: {value}");
            }
        }
        if let Ok(contract) = t.contract() {
            say!("\n{}\n", contract.shown());
        }
        for q in record.questions(t.id)? {
            say!("Question: {}\n  Recommendation: {}", q.question, q.recommendation);
            say!("  Answer: {}", q.answer.as_deref().unwrap_or("(waiting)"));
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
            say!("  {}", step.tokens);
            let logs = state.join("runs").join(&step.run);
            match usage::tools(&logs.join("events.jsonl")) {
                Some(tools) => tools.iter().for_each(|t| say!("  - {t}")),
                None => say!("  - tools: unknown"),
            }
            if let Some(review) = review::of_run(&logs) {
                review.to_string().lines().for_each(|line| say!("  {line}"));
            }
            step.detail.lines().for_each(|line| say!("  {line}"));
            say!("  Logs: {}", logs.display());
        }
        total(&record, t.id)?;
        return Ok(());
    }
    let tasks = record.tasks()?;
    for t in &tasks {
        let extra = t.pr.clone().unwrap_or_else(|| t.reason.lines().next().unwrap_or_default().to_string());
        say!("#{:<5} {:<12} {:<8} {:>3} min  {}  {extra}", t.issue, shown(t), t.stage, t.seconds.div_ceil(60), t.title);
    }
    if tasks.is_empty() {
        say!("No tasks yet. Start one with: gaia run <issue>");
    }
    say!("\nLogs and record: {:.1} MB in {}", keep::size(&state) as f64 / 1e6, state.display());
    Ok(())
}
