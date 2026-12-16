//! `gaia run`: one task, from a fresh worktree to a verified branch.
//!
//! The card goes through the phases of its depth, each a commit of its own.
//! The agent works; the repository's own checks decide whether it is done.

mod card;

pub(crate) use card::cut;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::{self, Config, Depth};
use crate::git;
use crate::guard::{Finding, input};
use crate::phase;
use crate::redact::redact;
use crate::routing;
use crate::runlog::{RunLog, unix_ms};
use crate::runtime::{AgentRuntime, Tokens};
use crate::store::{Answer, Stop};
use crate::workspace::{self, Workspace};
use card::{Card, Job};

pub struct Options {
    pub task: String,
    /// The revision the task branch starts from.
    pub base: String,
    /// Goes over what the routing rules of the config would choose.
    pub depth: Option<Depth>,
    /// Overrides `max_attempts` from the config for this run.
    pub max_attempts: Option<u32>,
    /// Overrides `budget.max_cost_usd` from the config for this run.
    pub max_cost_usd: Option<f64>,
    /// A person read the card and lets it run although it looks like it gives
    /// the agent orders. A card that holds a secret is refused all the same.
    pub accept_flagged: bool,
    /// The name of the run and of its log, when whoever started it has to know
    /// before it ends.
    pub id: Option<String>,
    /// Stop a `deep` card once its spec is written, for a person to approve.
    /// Only where a person can answer: the queue, not `gaia run` or an eval.
    pub wait_for_approval: bool,
    /// Go on from where an earlier run of the card stopped, in its worktree,
    /// instead of starting a new one.
    pub resume: Option<Resume>,
}

/// A card that goes on from where it stopped.
#[derive(Debug, Clone, PartialEq)]
pub struct Resume {
    pub stop: Stop,
    /// What a person answered; `None` when the card goes on by itself, as
    /// after a usage limit.
    pub answer: Option<Answer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Every phase ended, and the change that passed the checks is committed
    /// on the task branch.
    Passed,
    /// Out of attempts with a check still failing or nothing changed.
    ChecksFailed,
    /// Out of attempts with the checks passing, but the program was seen not
    /// to do what the task asks.
    VerifyFailed,
    /// Out of rounds with the reviewer still seeing a blocker.
    ReviewFailed,
    /// Out of attempts in a phase that did not leave what the next one needs,
    /// such as a spec.
    PhaseFailed,
    /// A guard stopped it: the card was refused before it ran, or the change
    /// held something that may not be committed.
    Blocked,
    /// The card's cost ceiling was reached first.
    BudgetExceeded,
    /// A call to the runtime took too long or went silent.
    TimedOut,
    /// The account's usage limit was reached. It says nothing about the task.
    Limited,
    /// The runtime itself failed.
    AgentError,
    /// The spec is written and waits for a person to approve it.
    Waiting,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Passed => "passed",
            Status::ChecksFailed => "checks_failed",
            Status::VerifyFailed => "verify_failed",
            Status::ReviewFailed => "review_failed",
            Status::PhaseFailed => "phase_failed",
            Status::Blocked => "blocked",
            Status::BudgetExceeded => "budget_exceeded",
            Status::TimedOut => "timed_out",
            Status::Limited => "limited",
            Status::AgentError => "agent_error",
            Status::Waiting => "waiting",
        }
    }
}

/// What one phase used, over all its calls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseUse {
    pub phase: String,
    pub calls: u32,
    /// The most turns a single call took, which is what the limit is on.
    pub max_turns: u32,
    pub cost_usd: f64,
    pub secs: f64,
}

#[derive(Debug)]
pub struct Summary {
    pub status: Status,
    /// Why the run did not pass; empty when it did.
    pub reason: String,
    pub depth: Depth,
    /// Tries at the card: one, and one more for each time a phase had to
    /// correct something.
    pub attempts: u32,
    pub turns: u32,
    pub cost_usd: f64,
    /// Whether every call reported its cost. When not, more was spent.
    pub cost_known: bool,
    pub tokens: Tokens,
    /// Tool calls by name.
    pub tools: BTreeMap<String, u32>,
    /// In the order they first ran.
    pub phases: Vec<PhaseUse>,
    pub secs: f64,
    /// Empty, as the worktree, when the card was refused.
    pub branch: String,
    pub worktree: PathBuf,
    pub log: PathBuf,
    /// The last commit of the branch, once every phase passed.
    pub commit: Option<String>,
    /// The spec the card was built to, relative to the worktree.
    pub spec: Option<String>,
    /// Criteria of the spec that no test names.
    pub untested: Vec<String>,
    /// `pass`, or `blocked` when the program could not be exercised here.
    pub verified: Option<String>,
    /// What the reviewer concluded.
    pub review: Option<String>,
    /// How many times the reviewer sent the change back.
    pub review_rounds: u32,
    /// The file with the text for the pull request.
    pub pull_request: Option<PathBuf>,
    /// When the usage limit that stopped the run opens again, if known.
    pub resets_ms: Option<u64>,
    /// The model and the runtime version that wrote the code, as they report
    /// it.
    pub model: String,
    pub runtime_version: String,
    /// Where the card goes on from, when it has a worktree to go on in.
    pub stop: Option<Stop>,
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
    let config = Config::load(&root.join(config::FILE_NAME))?;
    let depth = options.depth.unwrap_or_else(|| {
        let (depth, by) = routing::route(&config.routing, &root, task, &[]);
        progress(&format!("depth {} ({by})", depth.name()));
        depth
    });

    let verdict = input::inspect(task);
    let mut barred = verdict.refused;
    if !options.accept_flagged {
        barred.extend(verdict.suspicious.iter().cloned());
    }
    if !barred.is_empty() {
        // The name of the log file is not redacted on the way in.
        let id = id_for(options, &workspace::slugify(&redact(task)));
        return refuse(&root, &id, task, depth, &barred, started);
    }

    let workspace = match &options.resume {
        Some(resume) => {
            let stop = &resume.stop;
            let workspace = Workspace {
                slug: stop.slug.clone(),
                branch: stop.branch.clone(),
                dir: PathBuf::from(&stop.worktree),
                base: stop.base.clone(),
            };
            workspace::reopen(&root, &workspace)?;
            workspace
        }
        None => workspace::create(&root, task, &options.base)?,
    };
    let dir = &workspace.dir;
    progress(&format!(
        "worktree {} on {}",
        dir.display(),
        workspace.branch
    ));
    if !config.agent.sandbox {
        progress("warning: `agent.sandbox` is off, the agent and the checks are not confined");
    }
    let id = id_for(options, &workspace.slug);
    let log = RunLog::create(&root, &id)?;
    let mut summary = Summary::new(log.path(), depth);
    summary.branch = workspace.branch.clone();
    summary.worktree = dir.clone();

    let job = Job {
        root: &root,
        id: &id,
        task,
        phases: match &options.resume {
            Some(resume) => resume.stop.plan.clone(),
            None => phase::plan(depth, &config, dir),
        },
        wait_for_approval: options.wait_for_approval && depth == Depth::Deep,
        ceiling: options
            .max_cost_usd
            .unwrap_or_else(|| config.budget.max_cost_usd.of(depth)),
        max_attempts: options.max_attempts.unwrap_or(config.max_attempts),
        config: &config,
        workspace: &workspace,
        runtime,
        progress,
    };
    let card = Card::new(job, summary, log)?;
    let (mut summary, mut log) = card.run(&verdict.suspicious, options.resume.as_ref())?;
    summary.finish(started, &mut log)?;
    Ok(summary)
}

fn id_for(options: &Options, slug: &str) -> String {
    let own = || format!("{}-{slug}", unix_ms());
    options.id.clone().unwrap_or_else(own)
}

impl Summary {
    pub(crate) fn new(log: &Path, depth: Depth) -> Self {
        Self {
            status: Status::ChecksFailed,
            reason: String::new(),
            depth,
            attempts: 0,
            turns: 0,
            cost_usd: 0.0,
            cost_known: true,
            tokens: Tokens::default(),
            tools: BTreeMap::new(),
            phases: Vec::new(),
            secs: 0.0,
            branch: String::new(),
            worktree: PathBuf::new(),
            log: log.to_path_buf(),
            commit: None,
            spec: None,
            untested: Vec::new(),
            verified: None,
            review: None,
            review_rounds: 0,
            pull_request: None,
            resets_ms: None,
            model: String::new(),
            runtime_version: String::new(),
            stop: None,
        }
    }

    /// Stops the clock and closes the log.
    fn finish(&mut self, started: Instant, log: &mut RunLog) -> Result<()> {
        self.secs = started.elapsed().as_secs_f64();
        log.write(
            "run_end",
            json!({
                "status": self.status.name(),
                "reason": self.reason,
                "depth": self.depth,
                "attempts": self.attempts,
                "turns": self.turns,
                "cost_usd": self.cost_usd,
                "cost_known": self.cost_known,
                "tokens": self.tokens,
                "tools": self.tools,
                "phases": self.phases,
                "secs": self.secs,
                "commit": self.commit,
                "spec": self.spec,
                "untested": self.untested,
                "verified": self.verified,
                "review": self.review,
                "review_rounds": self.review_rounds,
            }),
        )
    }
}

/// Ends a run that never starts. It leaves a log and nothing else: no branch,
/// no worktree and no call to the runtime.
fn refuse(
    root: &Path,
    id: &str,
    task: &str,
    depth: Depth,
    barred: &[Finding],
    started: Instant,
) -> Result<Summary> {
    workspace::exclude_state_dir(root)?;
    let mut log = RunLog::create(root, id)?;
    log.write("run_start", json!({ "id": id, "task": task }))?;
    for finding in barred {
        log.write("guard", guard_event("input", "barred", finding))?;
    }
    let mut summary = Summary::new(log.path(), depth);
    summary.status = Status::Blocked;
    let details: Vec<&str> = barred
        .iter()
        .map(|finding| finding.detail.as_str())
        .collect();
    summary.reason = details.join("; ");
    summary.finish(started, &mut log)?;
    Ok(summary)
}

/// `stage` is where it was found: `input`, `tool` or `output`.
fn guard_event(stage: &str, action: &str, finding: &Finding) -> serde_json::Value {
    json!({
        "stage": stage,
        "action": action,
        "rule": finding.rule,
        "detail": finding.detail,
    })
}

#[cfg(test)]
mod tests;
