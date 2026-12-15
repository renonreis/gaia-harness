//! `gaia run`: one task, from a fresh worktree to a verified commit.
//!
//! The agent works; the repository's own checks decide whether it is done.
//! When a check fails, the agent gets the compressed errors in the same
//! session and tries again, up to the attempt limit and the cost ceiling.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::{self, Config};
use crate::context;
use crate::git::{self, git};
use crate::index::Index;
use crate::runlog::{RunLog, unix_ms};
use crate::runtime::{AgentRuntime, Call, Outcome, Stop, Tokens};
use crate::verify::{self, CheckResult};
use crate::workspace::{self, STATE_DIR};

const TITLE_MAX_CHARS: usize = 72;
/// The only phase there is until the phase engine exists.
const PHASE: &str = "develop";

pub struct Options {
    pub task: String,
    /// The revision the task branch starts from.
    pub base: String,
    /// Overrides `max_attempts` from the config for this run.
    pub max_attempts: Option<u32>,
    /// Overrides `budget.max_cost_usd` from the config for this run.
    pub max_cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// The checks passed and the change is committed on the task branch.
    Passed,
    /// Out of attempts with a check still failing or nothing changed.
    ChecksFailed,
    /// The card's cost ceiling was reached first.
    BudgetExceeded,
    /// A call to the runtime took too long or went silent.
    TimedOut,
    /// The runtime itself failed.
    AgentError,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Passed => "passed",
            Status::ChecksFailed => "checks_failed",
            Status::BudgetExceeded => "budget_exceeded",
            Status::TimedOut => "timed_out",
            Status::AgentError => "agent_error",
        }
    }
}

#[derive(Debug)]
pub struct Summary {
    pub status: Status,
    /// Why the run did not pass; empty when it did.
    pub reason: String,
    pub attempts: u32,
    pub turns: u32,
    pub cost_usd: f64,
    /// Whether every call reported its cost. When not, more was spent.
    pub cost_known: bool,
    pub tokens: Tokens,
    /// Tool calls by name.
    pub tools: BTreeMap<String, u32>,
    pub secs: f64,
    pub branch: String,
    pub worktree: PathBuf,
    pub log: PathBuf,
    pub commit: Option<String>,
    /// The model and the runtime version that answered, as they report it.
    pub model: String,
    pub runtime_version: String,
}

/// Runs one task in the repository that holds `start`. `progress` receives a
/// line for each step as it happens.
pub fn run(
    start: &Path,
    options: &Options,
    runtime: &dyn AgentRuntime,
    progress: &dyn Fn(&str),
) -> Result<Summary> {
    let started = Instant::now();
    let task = options.task.trim();
    if task.is_empty() {
        bail!("the task is empty");
    }
    let root = git::repo_root(start)?;
    // Read from the main checkout, never from the worktree, so the agent
    // cannot loosen its own definition of done.
    let mut config = Config::load(&root.join(config::FILE_NAME))?;
    if let Some(ceiling) = options.max_cost_usd {
        config.budget.max_cost_usd = ceiling;
    }
    let max_attempts = options.max_attempts.unwrap_or(config.max_attempts);
    let model = &config.routing.models.develop;

    let workspace = workspace::create(&root, task, &options.base)?;
    let dir = &workspace.dir;
    progress(&format!(
        "worktree {} on {}",
        dir.display(),
        workspace.branch
    ));
    let id = format!("{}-{}", unix_ms(), workspace.slug);
    let mut log = RunLog::create(&root, &id)?;

    let stored = Index::load(&root.join(STATE_DIR).join("index.json"));
    let (index, _) = Index::build(dir, stored.as_ref())?;
    let system = format!(
        "{}\n\n{}",
        instructions(&config.checks),
        context::pack(dir, task, &index)
    );
    let allowed = allowed_tools(&config);
    log.write(
        "run_start",
        json!({
            "id": id,
            "task": task,
            "base": workspace.base,
            "branch": workspace.branch,
            "worktree": dir,
            "model": model,
            "max_attempts": max_attempts,
            "max_cost_usd": config.budget.max_cost_usd,
            "max_turns": config.budget.max_turns,
            "files_indexed": index.files.len(),
            "context_bytes": system.len(),
            "gaia_version": env!("CARGO_PKG_VERSION"),
        }),
    )?;

    let mut summary = Summary {
        status: Status::ChecksFailed,
        reason: String::new(),
        attempts: 0,
        turns: 0,
        cost_usd: 0.0,
        cost_known: true,
        tokens: Tokens::default(),
        tools: BTreeMap::new(),
        secs: 0.0,
        branch: workspace.branch.clone(),
        worktree: dir.clone(),
        log: log.path().to_path_buf(),
        commit: None,
        model: String::new(),
        runtime_version: String::new(),
    };
    let mut session: Option<String> = None;
    let mut prompt = format!("Task:\n{task}");

    for attempt in 1..=max_attempts {
        let remaining = config.budget.max_cost_usd - summary.cost_usd;
        if remaining <= 0.0 {
            summary.status = Status::BudgetExceeded;
            summary.reason = format!(
                "the cost ceiling of ${:.2} was reached; last problem: {}",
                config.budget.max_cost_usd, summary.reason
            );
            break;
        }
        summary.attempts = attempt;
        progress(&format!("attempt {attempt}/{max_attempts}: agent working"));
        let call = Call {
            dir,
            prompt: &prompt,
            system: Some(&system),
            resume: session.as_deref(),
            model,
            max_turns: config.budget.max_turns,
            max_cost_usd: remaining,
            timeout: config.agent.timeout(),
            idle: config.agent.idle(),
            allowed_tools: &allowed,
        };
        let outcome = match runtime.run(&call) {
            Ok(outcome) => outcome,
            Err(error) => {
                summary.status = Status::AgentError;
                summary.reason = format!("{error:#}");
                break;
            }
        };
        summary.turns += outcome.turns;
        summary.cost_usd += outcome.cost_usd;
        summary.cost_known &= outcome.cost_known;
        summary.tokens.add(outcome.tokens);
        summary.model = outcome.model.clone();
        summary.runtime_version = outcome.runtime_version.clone();
        for tool in &outcome.tools {
            *summary.tools.entry(tool.name.clone()).or_default() += 1;
        }
        progress(&format!(
            "attempt {attempt}/{max_attempts}: agent {} after {} turns, ${:.4}",
            outcome.stop.name(),
            outcome.turns,
            outcome.cost_usd
        ));

        let failed = match &outcome.stop {
            Stop::Error(error) => Some((Status::AgentError, error)),
            Stop::TimedOut(why) => Some((Status::TimedOut, why)),
            _ => None,
        };
        if let Some((status, why)) = failed {
            log.write(
                "attempt",
                attempt_event(attempt, &outcome, false, &[], None),
            )?;
            summary.status = status;
            summary.reason = why.clone();
            break;
        }
        if !outcome.session_id.is_empty() {
            session = Some(outcome.session_id.clone());
        }

        verify::run_fixes(dir, &config.fixes, config.agent.timeout());
        // A success from the runtime is not proof of work: the agent may
        // have ended on a question or changed nothing.
        let changed = git::is_dirty(dir)? || git::head(dir)? != workspace.base;
        let checks = if changed {
            verify::run_checks(dir, &config.checks, config.agent.timeout())
        } else {
            Vec::new()
        };
        for check in &checks {
            let verdict = if check.passed { "passed" } else { "failed" };
            progress(&format!(
                "check `{}`: {verdict} ({:.1}s)",
                check.command, check.secs
            ));
        }
        let passed = changed && checks.iter().all(|check| check.passed);
        if passed {
            summary.commit = Some(commit(dir, task, &id)?);
        }
        log.write(
            "attempt",
            attempt_event(
                attempt,
                &outcome,
                changed,
                &checks,
                summary.commit.as_deref(),
            ),
        )?;
        if passed {
            summary.status = Status::Passed;
            summary.reason.clear();
            break;
        }

        match checks.iter().find(|check| !check.passed) {
            Some(failed) => {
                summary.reason = format!("`{}` failed", failed.command);
                prompt = format!(
                    "The change is not done: `{}` failed.\n\n{}\n\n\
                     Fix the cause in the code. Do not weaken or delete a test to make it pass.",
                    failed.command, failed.errors
                );
            }
            None => {
                progress("no file changed");
                summary.reason = "the agent changed no file".to_string();
                prompt = "You changed no file, so the task is not done. Nobody can answer \
                          questions: decide what the task needs, make the change, then stop."
                    .to_string();
            }
        }
        if outcome.stop == Stop::Budget {
            summary.status = Status::BudgetExceeded;
            summary.reason = format!(
                "the cost ceiling of ${:.2} was reached; last problem: {}",
                config.budget.max_cost_usd, summary.reason
            );
            break;
        }
    }

    summary.secs = started.elapsed().as_secs_f64();
    log.write(
        "run_end",
        json!({
            "status": summary.status.name(),
            "reason": summary.reason,
            "attempts": summary.attempts,
            "turns": summary.turns,
            "cost_usd": summary.cost_usd,
            "cost_known": summary.cost_known,
            "tokens": summary.tokens,
            "tools": summary.tools,
            "secs": summary.secs,
            "commit": summary.commit,
        }),
    )?;
    Ok(summary)
}

/// What the agent is told about how it works here, ahead of the context pack.
fn instructions(checks: &[String]) -> String {
    let commands: Vec<String> = checks.iter().map(|check| format!("- `{check}`")).collect();
    format!(
        "You are working unattended in a git worktree, on one task. Nobody can answer \
         questions: decide and continue.\n\n\
         Done means every one of these commands passes, in this order:\n{}\n\n\
         Make the complete change the task asks for, then stop. Do not commit: the change is \
         committed for you once the commands pass. Change only files inside the current folder.",
        commands.join("\n")
    )
}

/// The shell commands the agent may run without approval: read-only git, and
/// the programs the repository's own checks and fixes use.
fn allowed_tools(config: &Config) -> Vec<String> {
    let mut rules: Vec<String> = ["git status", "git diff", "git log"]
        .iter()
        .map(|command| format!("Bash({command} *)"))
        .collect();
    for command in config.checks.iter().chain(&config.fixes) {
        let simple = !command.contains(['&', '|', ';', '<', '>', '$', '`', '(', ')', '\n']);
        let rule = match command.split_whitespace().next() {
            Some(program) if simple => format!("Bash({program} *)"),
            _ => format!("Bash({command})"),
        };
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    rules
}

/// Commits everything in the worktree and returns the new commit. When the
/// agent committed on its own, that commit is the result.
fn commit(dir: &Path, task: &str, id: &str) -> Result<String> {
    git(dir, &["add", "-A"])?;
    if git::is_dirty(dir)? {
        let first_line = task.lines().next().unwrap_or_default();
        let title: String = first_line.chars().take(TITLE_MAX_CHARS).collect();
        let body = if title == task {
            format!("Gaia run: {id}")
        } else {
            format!("{task}\n\nGaia run: {id}")
        };
        git(dir, &["commit", "--quiet", "-m", &title, "-m", &body])?;
    }
    git::head(dir)
}

fn attempt_event(
    attempt: u32,
    outcome: &Outcome,
    changed: bool,
    checks: &[CheckResult],
    commit: Option<&str>,
) -> serde_json::Value {
    let error = match &outcome.stop {
        Stop::Error(why) | Stop::TimedOut(why) => Some(why.as_str()),
        _ => None,
    };
    let checks: Vec<serde_json::Value> = checks
        .iter()
        .map(|check| {
            json!({
                "command": check.command,
                "passed": check.passed,
                "started_ms": check.started_ms,
                "secs": check.secs,
                "errors": check.errors,
            })
        })
        .collect();
    json!({
        "attempt": attempt,
        "phase": PHASE,
        "agent": {
            "session_id": outcome.session_id,
            "model": outcome.model,
            "runtime_version": outcome.runtime_version,
            "stop": outcome.stop.name(),
            "error": error,
            "turns": outcome.turns,
            "cost_usd": outcome.cost_usd,
            "cost_known": outcome.cost_known,
            "tokens": outcome.tokens,
            "started_ms": outcome.started_ms,
            "ended_ms": outcome.ended_ms,
            "model_turns": outcome.model_turns,
            "tools": outcome.tools,
            "denials": outcome.denials,
            "message": outcome.message,
        },
        "changed": changed,
        "checks": checks,
        "commit": commit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::ToolCall;
    use crate::testing::{Repo, repo_with, write};
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::fs;

    const CHECK: &str = "grep -q 42 answer.txt || { echo 'error: the answer is wrong'; exit 1; }";

    fn repo(max_cost_usd: f64) -> Repo {
        let config = format!(
            "checks = [\"{CHECK}\"]\nfixes = [\"true\"]\n[budget]\nmax_cost_usd = {max_cost_usd}\n"
        );
        repo_with(&[
            ("gaia.toml", &config),
            ("AGENTS.md", "Rule one: answers are numbers.\n"),
            ("answer.txt", "0\n"),
        ])
    }

    fn options(max_attempts: Option<u32>) -> Options {
        Options {
            task: "Set the answer in answer.txt".to_string(),
            base: "HEAD".to_string(),
            max_attempts,
            max_cost_usd: None,
        }
    }

    struct Seen {
        prompt: String,
        system: String,
        resume: Option<String>,
        model: String,
        max_cost_usd: f64,
        allowed_tools: Vec<String>,
    }

    type Step = Box<dyn Fn(&Path) -> Result<Outcome>>;

    /// A runtime that follows a script: one step per call, each free to
    /// change files in the worktree as an agent would.
    #[derive(Default)]
    struct Scripted {
        steps: RefCell<VecDeque<Step>>,
        seen: RefCell<Vec<Seen>>,
    }

    impl Scripted {
        fn then(self, step: impl Fn(&Path) -> Result<Outcome> + 'static) -> Self {
            self.steps.borrow_mut().push_back(Box::new(step));
            self
        }

        fn writes(self, answer: &'static str, cost_usd: f64) -> Self {
            self.then(move |dir| {
                write(dir, "answer.txt", answer);
                Ok(outcome(Stop::Completed, cost_usd))
            })
        }
    }

    impl AgentRuntime for Scripted {
        fn run(&self, call: &Call) -> Result<Outcome> {
            self.seen.borrow_mut().push(Seen {
                prompt: call.prompt.to_string(),
                system: call.system.unwrap_or_default().to_string(),
                resume: call.resume.map(str::to_string),
                model: call.model.to_string(),
                max_cost_usd: call.max_cost_usd,
                allowed_tools: call.allowed_tools.to_vec(),
            });
            let step = self.steps.borrow_mut().pop_front();
            step.expect("the runtime was called more often than scripted")(call.dir)
        }
    }

    fn outcome(stop: Stop, cost_usd: f64) -> Outcome {
        Outcome {
            session_id: "session-1".to_string(),
            stop,
            turns: 4,
            cost_usd,
            cost_known: true,
            tokens: Tokens {
                input: 10,
                output: 20,
                cache_read: 30,
                cache_write: 40,
            },
            started_ms: 1,
            ended_ms: 2,
            model_turns: Vec::new(),
            tools: vec![ToolCall {
                turn: 1,
                name: "Edit".to_string(),
                detail: "answer.txt".to_string(),
                failed: false,
                started_ms: 1,
                ended_ms: 2,
            }],
            denials: Vec::new(),
            message: "Done.".to_string(),
            model: "claude-sonnet".to_string(),
            runtime_version: "test".to_string(),
        }
    }

    fn run_in(repo: &Repo, options: &Options, runtime: &Scripted) -> Summary {
        run(repo.path(), options, runtime, &|_| {}).unwrap()
    }

    fn events(summary: &Summary) -> Vec<serde_json::Value> {
        fs::read_to_string(&summary.log)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn a_change_that_passes_the_checks_is_committed_on_the_task_branch() {
        let repo = repo(1.0);
        let runtime = Scripted::default().writes("42\n", 0.2);

        let summary = run_in(&repo, &options(None), &runtime);

        assert_eq!(summary.status, Status::Passed);
        assert_eq!(summary.attempts, 1);
        assert_eq!(summary.branch, "gaia/set-the-answer-in-answer-txt");
        assert!(summary.reason.is_empty());
        let commit = summary.commit.clone().unwrap();
        assert_eq!(git::head(&summary.worktree).unwrap(), commit);
        assert!(!git::is_dirty(&summary.worktree).unwrap());
        let message = git(&summary.worktree, &["log", "-1", "--format=%B"]).unwrap();
        assert!(message.starts_with("Set the answer in answer.txt\n\nGaia run: "));
        // The checkout the person works in is untouched.
        assert_eq!(
            fs::read_to_string(repo.path().join("answer.txt")).unwrap(),
            "0\n"
        );
        assert!(!git::is_dirty(repo.path()).unwrap());
    }

    #[test]
    fn the_first_call_carries_the_task_the_rules_the_map_and_the_checks() {
        let repo = repo(1.0);
        let runtime = Scripted::default().writes("42\n", 0.2);
        run_in(&repo, &options(None), &runtime);

        let seen = runtime.seen.borrow();
        let call = &seen[0];
        assert_eq!(call.prompt, "Task:\nSet the answer in answer.txt");
        assert_eq!(call.resume, None);
        assert_eq!(call.model, "sonnet");
        assert_eq!(call.max_cost_usd, 1.0);
        assert!(call.system.contains("Nobody can answer questions"));
        assert!(call.system.contains(&format!("- `{CHECK}`")));
        assert!(call.system.contains("Rule one: answers are numbers."));
        assert!(call.system.contains("answer.txt (1)"));
        assert!(call.system.contains("## answer.txt\n\n0"));
        assert!(call.allowed_tools.contains(&"Bash(git diff *)".to_string()));
        assert!(call.allowed_tools.contains(&"Bash(true *)".to_string()));
        assert!(call.allowed_tools.contains(&format!("Bash({CHECK})")));
    }

    #[test]
    fn a_failed_check_goes_back_to_the_same_session_with_its_errors() {
        let repo = repo(1.0);
        let runtime = Scripted::default().writes("41\n", 0.2).writes("42\n", 0.3);

        let summary = run_in(&repo, &options(None), &runtime);

        assert_eq!(summary.status, Status::Passed);
        assert_eq!(summary.attempts, 2);
        assert_eq!(summary.turns, 8);
        assert!((summary.cost_usd - 0.5).abs() < 1e-9);
        assert_eq!(summary.tokens.cache_read, 60);
        assert_eq!(summary.tools["Edit"], 2);

        let seen = runtime.seen.borrow();
        let second = &seen[1];
        assert_eq!(second.resume.as_deref(), Some("session-1"));
        assert!(second.prompt.contains(&format!("`{CHECK}` failed")));
        assert!(second.prompt.contains("error: the answer is wrong"));
        // What is left of the card's ceiling is the limit of the next call.
        assert!((second.max_cost_usd - 0.8).abs() < 1e-9);
    }

    #[test]
    fn running_out_of_attempts_leaves_the_last_change_uncommitted() {
        let repo = repo(1.0);
        let runtime = Scripted::default().writes("40\n", 0.1).writes("41\n", 0.1);

        let summary = run_in(&repo, &options(Some(2)), &runtime);

        assert_eq!(summary.status, Status::ChecksFailed);
        assert_eq!(summary.attempts, 2);
        assert_eq!(summary.reason, format!("`{CHECK}` failed"));
        assert_eq!(summary.commit, None);
        assert!(git::is_dirty(&summary.worktree).unwrap());
        let left = fs::read_to_string(summary.worktree.join("answer.txt")).unwrap();
        assert_eq!(left, "41\n");
    }

    #[test]
    fn an_agent_that_changes_nothing_is_told_so_and_the_checks_are_not_run() {
        let repo = repo(1.0);
        let runtime = Scripted::default()
            .then(|_| Ok(outcome(Stop::Completed, 0.1)))
            .writes("42\n", 0.1);

        let summary = run_in(&repo, &options(None), &runtime);

        assert_eq!(summary.status, Status::Passed);
        assert_eq!(summary.attempts, 2);
        assert!(
            runtime.seen.borrow()[1]
                .prompt
                .contains("You changed no file")
        );
        let events = events(&summary);
        assert_eq!(events[1]["changed"], false);
        assert_eq!(events[1]["checks"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn the_cost_ceiling_stops_the_run_before_another_attempt() {
        let repo = repo(0.5);
        let runtime = Scripted::default().writes("41\n", 0.6);

        let summary = run_in(&repo, &options(None), &runtime);

        assert_eq!(summary.status, Status::BudgetExceeded);
        assert_eq!(summary.attempts, 1);
        assert!(
            summary.reason.contains("cost ceiling of $0.50"),
            "{}",
            summary.reason
        );
        assert!(summary.reason.contains("failed"), "{}", summary.reason);
    }

    #[test]
    fn a_call_cut_by_its_budget_ends_the_run_unless_the_checks_pass() {
        let failing = repo(1.0);
        let cut = Scripted::default().then(|dir| {
            write(dir, "answer.txt", "41\n");
            Ok(outcome(Stop::Budget, 0.9))
        });
        let summary = run_in(&failing, &options(None), &cut);
        assert_eq!(summary.status, Status::BudgetExceeded);
        assert_eq!(summary.attempts, 1);

        let passing = repo(1.0);
        let cut = Scripted::default().then(|dir| {
            write(dir, "answer.txt", "42\n");
            Ok(outcome(Stop::Budget, 0.9))
        });
        assert_eq!(
            run_in(&passing, &options(None), &cut).status,
            Status::Passed
        );
    }

    #[test]
    fn a_runtime_that_fails_ends_the_run_with_its_reason() {
        let reported = repo(1.0);
        let runtime = Scripted::default()
            .then(|_| Ok(outcome(Stop::Error("usage limit reached".to_string()), 0.0)));
        let summary = run_in(&reported, &options(None), &runtime);
        assert_eq!(summary.status, Status::AgentError);
        assert_eq!(summary.reason, "usage limit reached");
        assert_eq!(events(&summary)[1]["agent"]["error"], "usage limit reached");

        let missing = repo(1.0);
        let runtime = Scripted::default().then(|_| bail!("could not start `claude`"));
        let summary = run_in(&missing, &options(None), &runtime);
        assert_eq!(summary.status, Status::AgentError);
        assert!(summary.reason.contains("could not start"));
    }

    #[test]
    fn a_call_that_ran_out_of_time_ends_the_run_without_checks() {
        let repo = repo(1.0);
        let runtime = Scripted::default().then(|dir| {
            write(dir, "answer.txt", "42\n");
            let mut cut = outcome(Stop::TimedOut("too slow".to_string()), 0.0);
            cut.cost_known = false;
            Ok(cut)
        });
        let summary = run_in(&repo, &options(None), &runtime);
        assert_eq!(summary.status, Status::TimedOut);
        assert_eq!(summary.reason, "too slow");
        assert_eq!(summary.commit, None);
        let events = events(&summary);
        assert_eq!(events[1]["agent"]["stop"], "timed_out");
        assert_eq!(events[2]["cost_known"], false);
    }

    #[test]
    fn the_log_tells_the_run_from_start_to_end() {
        let repo = repo(1.0);
        let runtime = Scripted::default().writes("41\n", 0.2).writes("42\n", 0.3);
        let summary = run_in(&repo, &options(None), &runtime);

        let events = events(&summary);
        let names: Vec<&str> = events
            .iter()
            .map(|e| e["event"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["run_start", "attempt", "attempt", "run_end"]);

        assert_eq!(events[0]["task"], "Set the answer in answer.txt");
        assert_eq!(events[0]["branch"], summary.branch.as_str());
        assert_eq!(events[0]["max_attempts"], 3);

        assert_eq!(events[1]["attempt"], 1);
        assert_eq!(events[1]["agent"]["stop"], "completed");
        assert_eq!(events[1]["agent"]["tools"][0]["name"], "Edit");
        assert_eq!(events[1]["checks"][0]["passed"], false);
        assert_eq!(
            events[1]["checks"][0]["errors"],
            "error: the answer is wrong"
        );
        assert!(events[1]["commit"].is_null());

        assert_eq!(events[2]["checks"][0]["passed"], true);
        assert_eq!(
            events[2]["commit"],
            summary.commit.clone().unwrap().as_str()
        );

        assert_eq!(events[3]["status"], "passed");
        assert_eq!(events[3]["attempts"], 2);
        assert_eq!(events[3]["tools"]["Edit"], 2);
    }

    #[test]
    fn the_checks_come_from_the_main_checkout_not_from_the_worktree() {
        let repo = repo(1.0);
        // An agent that rewrites the config to make any answer pass.
        let runtime = Scripted::default().then(|dir| {
            write(dir, "gaia.toml", "checks = [\"true\"]\n");
            write(dir, "answer.txt", "41\n");
            Ok(outcome(Stop::Completed, 0.1))
        });
        let summary = run_in(&repo, &options(Some(1)), &runtime);
        assert_eq!(summary.status, Status::ChecksFailed);
    }

    #[test]
    fn an_empty_task_is_refused_before_anything_is_created() {
        let repo = repo(1.0);
        let mut blank = options(None);
        blank.task = "  \n".to_string();
        let error = run(repo.path(), &blank, &Scripted::default(), &|_| {}).unwrap_err();
        assert!(error.to_string().contains("task is empty"));
        assert!(!repo.path().join(STATE_DIR).exists());
    }

    #[test]
    fn simple_commands_allow_their_program_and_compound_ones_only_themselves() {
        let config = Config::parse(
            "checks = [\"cargo build\", \"cargo test\", \"cd web && npx tsc\"]\nfixes = [\"cargo fmt\"]",
        )
        .unwrap();
        assert_eq!(
            allowed_tools(&config),
            [
                "Bash(git status *)",
                "Bash(git diff *)",
                "Bash(git log *)",
                "Bash(cargo *)",
                "Bash(cd web && npx tsc)",
            ]
        );
    }
}
