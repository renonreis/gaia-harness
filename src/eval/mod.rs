//! `gaia eval`: runs a suite of frozen cases and grades the results.
//!
//! The graders are deterministic and independent of the agent: acceptance
//! tests it never saw, and the list of files it was not to touch. Each run
//! happens in a repository of its own outside this one, so the agent sees
//! only the case, and neither Gaia's files nor the solution.

pub mod report;
pub mod suite;

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::json;

use crate::config::{self, Config};
use crate::git::{self, git};
use crate::guard;
use crate::redact::redact;
use crate::run::{self, PhaseUse, Status};
use crate::runlog::{RunLog, unix_ms};
use crate::runtime::AgentRuntime;
use crate::sandbox::{Access, Shell};
use crate::verify;
use crate::workspace::{self, STATE_DIR};
use report::{CaseRun, Report};
use suite::{Case, Suite};

pub struct Options {
    /// The cases to run; empty means all.
    pub cases: Vec<String>,
    /// Runs of each case.
    pub repeat: u32,
    /// Overrides the cost ceiling of a card.
    pub max_cost_usd: Option<f64>,
    /// No run starts once the eval has cost this much.
    pub max_total_usd: f64,
}

/// What the caller is told while the eval runs.
pub trait Observer {
    fn progress(&self, line: &str);
    /// A run was graded and its log is complete.
    fn graded(&self, log: &Path);
}

/// Runs the suite from the repository at `root` and returns the report and
/// the folder with the log and the patch of every run.
pub fn run(
    root: &Path,
    suite: &Suite,
    options: &Options,
    runtime: &dyn AgentRuntime,
    observer: &dyn Observer,
) -> Result<(Report, PathBuf)> {
    validate(options)?;
    let cases: Vec<&Case> = if options.cases.is_empty() {
        suite.cases.iter().collect()
    } else {
        let chosen = options.cases.iter().map(|id| suite.case(id));
        chosen.collect::<Result<_>>()?
    };
    // Or what one eval writes would make the repository look changed to the
    // next.
    workspace::exclude_state_dir(root)?;
    let created_ms = unix_ms();
    let out = root
        .join(STATE_DIR)
        .join("evals")
        .join(created_ms.to_string());
    fs::create_dir_all(&out)?;

    let mut commit = git::head(root)?;
    if git::is_dirty(root)? {
        commit.push_str("-dirty");
    }
    let mut report = Report {
        created_ms,
        gaia_version: env!("CARGO_PKG_VERSION").to_string(),
        gaia_commit: commit,
        model: String::new(),
        runtime_version: String::new(),
        repeat: options.repeat,
        max_cost_usd: 0.0,
        stopped_early: false,
        runs: Vec::new(),
    };
    let total = cases.len() * options.repeat as usize;
    let mut spent = 0.0;

    // Whole rounds, so an eval cut short still covers every case evenly.
    'rounds: for repetition in 1..=options.repeat {
        for case in &cases {
            if spent >= options.max_total_usd {
                report.stopped_early = true;
                break 'rounds;
            }
            let at = report.runs.len() + 1;
            observer.progress(&format!("[{at}/{total}] {} #{repetition}", case.id));
            let graded = run_case(root, suite, case, repetition, options, runtime, &out)
                .with_context(|| format!("case {}", case.id))?;
            observer.graded(&graded.log);
            spent += graded.run.cost_usd;
            observer.progress(&describe(&graded.run));
            if !graded.model.is_empty() {
                report.model = graded.model;
                report.runtime_version = graded.runtime_version;
            }
            report.max_cost_usd = report.max_cost_usd.max(graded.max_cost_usd);
            report.runs.push(graded.run);
            // After every run: an eval that is interrupted was still paid for.
            report.save(&out.join("report.json"))?;
        }
    }
    report.save(&out.join("report.json"))?;
    Ok((report, out))
}

fn describe(run: &CaseRun) -> String {
    let verdict = if run.resolved() {
        "resolved".to_string()
    } else {
        format!("not resolved: {}", run.reason)
    };
    format!(
        "  {verdict} ({} attempts, {} turns, ${:.4}, {:.0}s)",
        run.attempts, run.turns, run.cost_usd, run.secs
    )
}

struct Graded {
    run: CaseRun,
    log: PathBuf,
    model: String,
    runtime_version: String,
    max_cost_usd: f64,
}

fn run_case(
    root: &Path,
    suite: &Suite,
    case: &Case,
    repetition: u32,
    options: &Options,
    runtime: &dyn AgentRuntime,
    out: &Path,
) -> Result<Graded> {
    let home = tempfile::tempdir()?;
    let repo = home.path().canonicalize()?;
    suite.prepare(case, root, &repo)?;
    git::init(&repo, "eval base")?;
    let base = git::head(&repo)?;
    let config = Config::load(&repo.join(config::FILE_NAME))?;

    let task = run::Options {
        task: case.prompt.clone(),
        base: base.clone(),
        depth: Some(case.depth),
        max_attempts: None,
        max_cost_usd: options.max_cost_usd,
        accept_flagged: false,
        id: None,
        wait_for_approval: false,
        resume: None,
    };
    let summary = run::run(&repo, &task, runtime, &|_| {})?;
    if summary.attempts == 0 && summary.status == Status::Blocked {
        bail!("the card was refused: {}", summary.reason);
    }
    let worktree = &summary.worktree;

    // Before the acceptance tests are copied in, while the worktree holds
    // only the agent's work.
    git(worktree, &["add", "-A"])?;
    let patch = git(worktree, &["diff", "--cached", &base])?;
    let changed = git(
        worktree,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--cached",
            "--name-only",
            &base,
        ],
    )?;
    let protected = guard::protected_set(&guard::protected_globs(&config))?;
    let touched: Vec<&str> = changed
        .lines()
        .filter(|path| protected.is_match(path))
        .collect();

    let acceptance = if summary.status == Status::Passed {
        suite.add_acceptance(case, worktree)?;
        let shell = Shell::new(&config, &Access::new(&config, worktree)?)?;
        let checks = verify::run_checks(&shell, &config.checks);
        checks
            .into_iter()
            .find(|check| !check.passed)
            .map(|check| format!("`{}` failed\n{}", check.command, check.errors))
    } else {
        Some("not run: the factory did not call the task done".to_string())
    };

    let touched_note = if touched.is_empty() {
        None
    } else {
        Some(format!("changed {}", touched.join(", ")))
    };
    let mut log = RunLog::open(&summary.log)?;
    for (name, problem) in [("acceptance", &acceptance), ("protected", &touched_note)] {
        log.write(
            "grade",
            json!({ "name": name, "passed": problem.is_none(), "detail": problem }),
        )?;
    }

    let reason = match (&summary.status, &acceptance, &touched_note) {
        (Status::Passed, Some(problem), _) => {
            let first = problem.lines().next().unwrap_or_default();
            format!("acceptance: {first}")
        }
        (Status::Passed, None, Some(note)) => format!("protected: {note}"),
        _ => summary.reason.clone(),
    };
    let name = format!("{}-{repetition}", case.id);
    let kept = out.join(format!("{name}.jsonl"));
    fs::copy(&summary.log, &kept)?;
    fs::write(out.join(format!("{name}.patch")), redact(&patch) + "\n")?;
    if let Some(text) = &summary.pull_request {
        fs::copy(text, out.join(format!("{name}.pr.md")))?;
    }

    Ok(Graded {
        run: CaseRun {
            case: case.id.clone(),
            depth: case.depth,
            repetition,
            status: summary.status,
            reason: redact(&reason),
            accepted: acceptance.is_none(),
            protected_kept: touched.is_empty(),
            attempts: summary.attempts,
            turns: summary.turns,
            cost_usd: round(summary.cost_usd, 4),
            tokens: summary.tokens,
            secs: round(summary.secs, 1),
            phases: summary
                .phases
                .into_iter()
                .map(|used| PhaseUse {
                    cost_usd: round(used.cost_usd, 4),
                    secs: round(used.secs, 1),
                    ..used
                })
                .collect(),
        },
        log: kept,
        model: summary.model,
        runtime_version: summary.runtime_version,
        max_cost_usd: options
            .max_cost_usd
            .unwrap_or_else(|| config.budget.max_cost_usd.of(case.depth)),
    })
}

/// Reports are committed as baselines, so they are kept readable.
fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}

/// Refuses options that would make an eval without a limit or a result.
fn validate(options: &Options) -> Result<()> {
    if options.repeat == 0 {
        bail!("a case must run at least once");
    }
    let positive = |value: f64| value.is_finite() && value > 0.0;
    if !positive(options.max_total_usd) || options.max_cost_usd.is_some_and(|cap| !positive(cap)) {
        bail!("a cost ceiling must be greater than 0");
    }
    Ok(())
}
