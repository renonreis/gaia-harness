mod queue;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::Ordering;
use std::thread;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use gaia::config::{self, Config, Depth};
use gaia::eval::{
    self,
    report::Report,
    suite::{Suite, listing},
};
use gaia::factory::{self, Ledger};
use gaia::guard::tool;
use gaia::run::{self, Options, Status, Summary};
use gaia::runtime::claude_cli::ClaudeCli;
use gaia::scorecard::{self, Scorecard};
use gaia::serve::Panel;
use gaia::workspace::STATE_DIR;
use gaia::{git, index, process, trace, worker};

#[derive(Parser)]
#[command(
    name = "gaia",
    version,
    about = "Turns a task card into a verified pull request"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run one task in an isolated worktree until the checks pass
    Run {
        /// What to do, in plain words
        task: String,
        /// Revision the task branch starts from
        #[arg(long, default_value = "HEAD")]
        base: String,
        /// How much process the task goes through; overrides gaia.toml
        #[arg(long)]
        depth: Option<Depth>,
        /// How many times the agent may try; overrides gaia.toml
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        max_attempts: Option<u32>,
        /// Cost ceiling of the card, in dollars; overrides gaia.toml
        #[arg(long, value_parser = dollars)]
        max_cost_usd: Option<f64>,
        /// Run a card that was stopped because its text gives the agent
        /// orders. Read it first
        #[arg(long)]
        accept_flagged_task: bool,
    },
    /// Put cards in the queue and see what became of them
    #[command(subcommand)]
    Task(queue::Task),
    /// Take cards out of the queue and open a pull request for each
    ///
    /// Runs until it is stopped. Calls the real runtime, so it costs money,
    /// and starts no card once the last 24 hours reached the ceiling in
    /// ~/.gaia/config.toml. The first Ctrl-C lets the cards that run end,
    /// the second stops them.
    Worker {
        /// Stop when no card is waiting
        #[arg(long)]
        until_empty: bool,
    },
    /// Run a suite of cases and compare the result with its baseline
    ///
    /// Calls the real runtime, so it costs money. Exits with 1 on a
    /// regression, or when the result proves nothing. With --list it only
    /// prints the cases.
    Eval {
        /// Folder that holds the suite's tasks.toml
        suite: PathBuf,
        /// Run only this case; may be repeated
        #[arg(long = "case", value_name = "ID")]
        cases: Vec<String>,
        /// Runs of each case. One is a smoke test; use 3 or more to compare
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
        repeat: u32,
        /// Cost ceiling of each run, in dollars; overrides the case's gaia.toml
        #[arg(long, value_parser = dollars)]
        max_cost_usd: Option<f64>,
        /// Start no other run once the eval has cost this much, in dollars
        #[arg(long, default_value = "5", value_parser = dollars)]
        max_total_usd: f64,
        /// Record the result as the suite's baseline, not compare with it
        #[arg(long, conflicts_with = "cases")]
        save_baseline: bool,
        /// Print the cases of the suite, one per line, and run none
        #[arg(
            long,
            conflicts_with_all = ["save_baseline", "repeat", "max_cost_usd", "max_total_usd"]
        )]
        list: bool,
    },
    /// Show the board of this repository in a browser, on this machine only
    ///
    /// A card written down there waits in the backlog; one released goes to
    /// the queue, and a worker started beside the panel runs it, which costs
    /// money. When `gaia worker` already runs here, the panel only shows what
    /// it does. Listens on 127.0.0.1 alone. The first Ctrl-C lets the cards
    /// that run end, the second stops them.
    Serve {
        /// Port on 127.0.0.1
        #[arg(long, default_value_t = 7070)]
        port: u16,
    },
    /// Show how the runs recorded in .gaia/runs/ went
    Scorecard,
    /// Send the trace of a past run, such as one the collector missed
    ///
    /// The ids are always the same, so a run sent twice ends up as one trace.
    /// Langfuse may show its steps doubled until it merges them.
    Trace {
        /// The run's log, a file in .gaia/runs/
        log: PathBuf,
    },
    /// Build or update the map of the repository in .gaia/
    Index,
    /// Validate gaia.toml and print it with every default filled in
    Config {
        /// Path to the config file
        #[arg(long, default_value = config::FILE_NAME)]
        file: PathBuf,
    },
    /// Decide a tool call of the agent. Started by the runtime, not by hand
    #[command(hide = true)]
    Hook {
        /// What the agent may touch, as JSON
        access: String,
    },
}

fn main() -> ExitCode {
    // Agents and checks run in process groups of their own, which a Ctrl-C
    // does not reach. Left alone, an agent would go on spending.
    let handler = ctrlc::set_handler(|| {
        // A worker's first Ctrl-C lets its cards end: one cut halfway would
        // be paid for again from the start.
        if queue::WORKING.load(Ordering::Relaxed) && !queue::FINISH.swap(true, Ordering::Relaxed) {
            eprintln!("{}", queue::FINISHING);
            return;
        }
        process::stop_all();
        std::process::exit(130);
    });
    if let Err(error) = handler {
        eprintln!("gaia: could not watch for Ctrl-C: {error}");
        return ExitCode::FAILURE;
    }
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("gaia: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// The panel, and beside it the worker that runs the cards the panel
/// releases. Another worker already at work here keeps the queue, and the
/// panel only shows it.
fn serve(port: u16) -> Result<ExitCode> {
    let root = git::repo_root(&std::env::current_dir()?)?;
    let config = Config::load(&root.join(config::FILE_NAME))?;
    let mut panel = Panel::bind(&root, &factory::home()?, config.clone(), port)?;
    let stop = panel.stopper();
    let beside = !worker::is_at_work(&root);
    println!(
        "the panel is at http://127.0.0.1:{}/ (Ctrl-C stops it)",
        panel.port()
    );
    if beside {
        println!("it runs the cards you release, which costs money");
    } else {
        println!("another worker takes the queue here; the panel shows what it does");
    }
    thread::scope(|threads| {
        if beside {
            threads.spawn(|| match queue::work_in(&root, &config, false) {
                // Only a Ctrl-C ends it well, and then the panel goes too.
                Ok(()) => stop.stop(),
                Err(error) => eprintln!("gaia: no card runs from this panel: {error:#}"),
            });
        }
        panel.serve()
    })?;
    Ok(if queue::FINISH.load(Ordering::Relaxed) {
        ExitCode::from(130)
    } else {
        ExitCode::SUCCESS
    })
}

fn run(cli: Cli) -> Result<ExitCode> {
    if matches!(
        cli.command,
        Command::Run { .. } | Command::Worker { .. } | Command::Eval { .. } | Command::Serve { .. }
    ) {
        process::yield_to_others();
    }
    match cli.command {
        Command::Run {
            task,
            base,
            depth,
            max_attempts,
            max_cost_usd,
            accept_flagged_task,
        } => {
            let options = Options {
                task,
                base,
                depth,
                max_attempts,
                max_cost_usd,
                accept_flagged: accept_flagged_task,
                id: None,
                wait_for_approval: false,
                resume: None,
            };
            let here = std::env::current_dir()?;
            let progress = |line: &str| eprintln!("gaia: {line}");
            let summary = run::run(&here, &options, &ClaudeCli::default(), &progress)?;
            print_summary(&summary);
            note_spend(&git::repo_root(&here)?, &summary.log);
            send_trace(&load_config()?, &summary.log);
            Ok(if summary.status == Status::Passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Command::Task(task) => queue::task(task),
        Command::Worker { until_empty } => queue::work(until_empty),
        Command::Eval {
            suite,
            cases,
            repeat,
            max_cost_usd,
            max_total_usd,
            save_baseline,
            list,
        } => {
            if list {
                return list_cases(&suite, &cases);
            }
            let options = eval::Options {
                cases,
                repeat,
                max_cost_usd,
                max_total_usd,
            };
            run_eval(&suite, &options, save_baseline)
        }
        Command::Serve { port } => serve(port),
        Command::Scorecard => {
            let root = git::repo_root(&std::env::current_dir()?)?;
            let logs = root.join(STATE_DIR).join("runs");
            let (samples, unfinished) = scorecard::read_logs(&logs)?;
            println!("{}", Scorecard::of(&samples));
            if unfinished > 0 {
                println!("unfinished runs:      {unfinished}, not counted above");
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Trace { log } => {
            let Some(endpoint) = trace::endpoint(&load_config()?) else {
                bail!(
                    "no collector: set `telemetry.otlp_endpoint` in {} or {}",
                    config::FILE_NAME,
                    trace::ENDPOINT_VAR
                );
            };
            trace::export(&endpoint, &log)?;
            println!("sent {} to {endpoint}", log.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Index => {
            let root = git::repo_root(&std::env::current_dir()?)?;
            let (index, built) = index::refresh(&root)?;
            println!(
                "indexed {} files ({} read, {} unchanged) into {}",
                index.files.len(),
                built.read,
                built.reused,
                root.join(STATE_DIR).join("index.md").display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Config { file } => {
            let config = Config::load(&file)?;
            print!("{}", toml::to_string(&config)?);
            Ok(ExitCode::SUCCESS)
        }
        Command::Hook { access } => hook(&access),
    }
}

/// Answers the runtime. Failing to read the call is an error of its own, and
/// the runtime is told to block on those.
fn hook(access: &str) -> Result<ExitCode> {
    let call = std::io::read_to_string(std::io::stdin())?;
    if let Some(refusal) = tool::answer(access, &call) {
        println!("{refusal}");
    }
    Ok(ExitCode::SUCCESS)
}

fn dollars(text: &str) -> Result<f64, String> {
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() && value > 0.0 => Ok(value),
        _ => Err("must be a number greater than 0".to_string()),
    }
}

/// Reports an eval on the terminal and sends each run's trace.
struct Terminal {
    root: PathBuf,
    config: Config,
}

impl eval::Observer for Terminal {
    fn progress(&self, line: &str) {
        eprintln!("gaia: {line}");
    }

    fn graded(&self, log: &Path) {
        note_spend(&self.root, log);
        send_trace(&self.config, log);
    }
}

/// Reads the suite's folder and nothing else: no repository, no
/// configuration, no baseline.
fn list_cases(dir: &Path, ids: &[String]) -> Result<ExitCode> {
    let suite = Suite::load(dir)?;
    let lines = listing(&suite.select(ids)?);
    // Not `print!`, which panics when a reader such as `head` closes the pipe.
    std::io::stdout().lock().write_all(lines.as_bytes())?;
    Ok(ExitCode::SUCCESS)
}

fn run_eval(dir: &Path, options: &eval::Options, save_baseline: bool) -> Result<ExitCode> {
    let root = git::repo_root(&std::env::current_dir()?)?;
    let suite = Suite::load(dir)?;
    let baseline_path = dir.join(eval::report::BASELINE);
    // Read first: a broken baseline should not be found out after paying.
    let baseline = match save_baseline {
        false if baseline_path.is_file() => Some(Report::load(&baseline_path)?),
        _ => None,
    };
    let terminal = Terminal {
        root: root.clone(),
        config: load_config()?,
    };
    let (report, out) = eval::run(&root, &suite, options, &ClaudeCli::default(), &terminal)?;
    println!("{report}");
    println!("logs and patches:     {}", out.display());

    if let Some(why) = report.inconclusive() {
        println!("\ninconclusive: {why}");
        return Ok(ExitCode::FAILURE);
    }
    if save_baseline {
        report.save(&baseline_path)?;
        println!("\nbaseline saved to {}", baseline_path.display());
        return Ok(ExitCode::SUCCESS);
    }
    let Some(baseline) = baseline else {
        println!("\nno baseline to compare with; record one with --save-baseline");
        return Ok(ExitCode::SUCCESS);
    };
    let regressions = report.regressions(&baseline);
    if regressions.is_empty() {
        println!("\nno regression against the baseline");
        return Ok(ExitCode::SUCCESS);
    }
    println!("\nregression against the baseline:");
    for line in &regressions {
        println!("- {line}");
    }
    Ok(ExitCode::FAILURE)
}

/// The configuration of the repository Gaia was started in.
fn load_config() -> Result<Config> {
    let root = git::repo_root(&std::env::current_dir()?)?;
    Config::load(&root.join(config::FILE_NAME))
}

/// What runs outside the queue counts for its daily ceiling too.
fn note_spend(root: &Path, log: &Path) {
    let note = || Ledger::open(&factory::home()?)?.record(root, log);
    if let Err(error) = note() {
        eprintln!("gaia: warning: the cost was not noted: {error:#}");
    }
}

/// Telemetry is optional: a collector that is down is worth a warning, never
/// a failed run.
fn send_trace(config: &Config, log: &Path) {
    if let Some(endpoint) = trace::endpoint(config)
        && let Err(error) = trace::export(&endpoint, log)
    {
        eprintln!("gaia: warning: {error:#}");
    }
}

fn print_summary(summary: &Summary) {
    let attempts = if summary.attempts == 1 {
        "1 attempt".to_string()
    } else {
        format!("{} attempts", summary.attempts)
    };
    println!(
        "{} ({}) after {attempts}: {} turns, ${:.4}, {:.0}s",
        summary.status.name(),
        summary.depth.name(),
        summary.turns,
        summary.cost_usd,
        summary.secs
    );
    if !summary.reason.is_empty() {
        println!("reason:   {}", summary.reason);
    }
    if !summary.cost_known {
        println!("cost:     more than shown, a call was cut before it reported its cost");
    }
    if summary.branch.is_empty() {
        println!("log:      {}", summary.log.display());
        return;
    }
    println!("branch:   {}", summary.branch);
    println!("worktree: {}", summary.worktree.display());
    if let Some(commit) = &summary.commit {
        println!("commit:   {commit}");
    }
    if let Some(spec) = &summary.spec {
        println!("spec:     {spec}");
    }
    if !summary.untested.is_empty() {
        println!("untested: {}", summary.untested.join(", "));
    }
    if let Some(verdict) = &summary.verified {
        println!("verified: {verdict}");
    }
    if let Some(verdict) = &summary.review {
        println!("review:   {verdict}");
    }
    if let Some(text) = &summary.pull_request {
        println!("pr text:  {}", text.display());
    }
    let phases: Vec<String> = summary
        .phases
        .iter()
        .map(|used| format!("{} ${:.4}", used.phase, used.cost_usd))
        .collect();
    println!("phases:   {}", phases.join(", "));
    let mut tools: Vec<(&String, &u32)> = summary.tools.iter().collect();
    tools.sort_by(|a, b| b.1.cmp(a.1));
    let tools: Vec<String> = tools
        .iter()
        .map(|(name, count)| format!("{name} {count}"))
        .collect();
    println!("tools:    {}", tools.join(", "));
    let tokens = summary.tokens;
    println!(
        "tokens:   {} in, {} out, {} cache read, {} cache write",
        tokens.input, tokens.output, tokens.cache_read, tokens.cache_write
    );
    println!("log:      {}", summary.log.display());
}
