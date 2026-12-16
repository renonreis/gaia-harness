//! The commands about the queue: `gaia task` and `gaia worker`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Result, bail};
use clap::Subcommand;
use gaia::config::{self, Config, Depth};
use gaia::factory::{self, Ledger, Settings};
use gaia::guard::input;
use gaia::land::Gh;
use gaia::runtime::claude_cli::ClaudeCli;
use gaia::store::{self, NewTask, State, Store};
use gaia::worker::{self, Observer, Pace, Worker};
use gaia::{git, routing, runlog};

#[derive(Subcommand)]
pub enum Task {
    /// Put a card in the queue
    Add {
        /// What to do, in plain words. The first line is its title
        text: String,
        /// A label for the routing rules; may be repeated
        #[arg(long = "label", value_name = "LABEL")]
        labels: Vec<String>,
        /// How much process the card goes through, whatever the rules say
        #[arg(long)]
        depth: Option<Depth>,
        /// Take a card that was refused because its text gives the agent
        /// orders. Read it first
        #[arg(long)]
        accept_flagged_task: bool,
        /// Keep it in the backlog, out of the queue, until `gaia task release`
        #[arg(long)]
        backlog: bool,
    },
    /// Put a card from the backlog in the queue
    Release { id: i64 },
    /// List the cards and what was spent in the last 24 hours
    List,
    /// Show a card with its runs
    Show { id: i64 },
    /// Put a card that failed or was rejected back in the queue
    ///
    /// One that passed and only lacks its pull request does not run again.
    Retry { id: i64 },
    /// Take a card out of the queue. The logs of its runs stay
    Remove { id: i64 },
    /// Look at the open pull requests now, as the worker does every minute
    Sync,
}

struct Place {
    root: PathBuf,
    config: Config,
}

impl Place {
    fn here() -> Result<Self> {
        let root = git::repo_root(&std::env::current_dir()?)?;
        let config = Config::load(&root.join(config::FILE_NAME))?;
        Ok(Self { root, config })
    }
}

pub fn task(command: Task) -> Result<ExitCode> {
    let Place { root, config } = Place::here()?;
    let mut store = Store::open(&root)?;
    match command {
        Task::Add {
            text,
            labels,
            depth,
            accept_flagged_task,
            backlog,
        } => {
            let text = text.trim();
            if text.is_empty() {
                bail!("the card is empty");
            }
            judge(text, accept_flagged_task)?;
            let (depth, routed_by) = match depth {
                Some(depth) => (depth, "asked".to_string()),
                None => routing::route(&config.routing, &root, text, &labels),
            };
            let task = store.add(&NewTask {
                text,
                labels: &labels,
                depth,
                routed_by: &routed_by,
                accept_flagged: accept_flagged_task,
                backlog,
            })?;
            let (id, state) = (task.id, task.state.name());
            println!("#{id} {state}, {} ({routed_by})", depth.name());
        }
        Task::Release { id } => {
            store.release(id)?;
            println!("#{id} ready");
        }
        Task::List => list(&root, &store)?,
        Task::Show { id } => show(&root, &store, id)?,
        Task::Retry { id } => {
            let task = store.retry(id)?;
            let what = match task.work {
                Some(_) => "only its pull request is missing",
                None => "starts over",
            };
            println!("#{id} ready, {what}");
        }
        Task::Remove { id } => {
            store.remove(id)?;
            println!("#{id} removed");
        }
        Task::Sync => {
            let news = worker::follow(&store, &Gh::new(&root, &config.land)?)?;
            if news.is_empty() {
                println!("no pull request changed");
            }
            news.iter().for_each(|line| println!("{line}"));
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Judged on the way in, while the person who wrote it is here. A secret
/// never reaches the store.
fn judge(text: &str, accept_flagged: bool) -> Result<()> {
    let verdict = input::inspect(text);
    let details = |findings: &[gaia::guard::Finding]| {
        let details: Vec<&str> = findings.iter().map(|found| found.detail.as_str()).collect();
        details.join("; ")
    };
    if !verdict.refused.is_empty() {
        bail!("the card was refused: {}", details(&verdict.refused));
    }
    if !verdict.suspicious.is_empty() && !accept_flagged {
        bail!(
            "the card was refused: {}. If that is what you meant, add --accept-flagged-task",
            details(&verdict.suspicious)
        );
    }
    Ok(())
}

fn list(root: &Path, store: &Store) -> Result<()> {
    let tasks = store.list()?;
    for task in &tasks {
        let note = match (&task.pull_request, task.reason.lines().next()) {
            (Some(url), _) => format!("  {url}"),
            (None, Some(reason)) => format!("  ({reason})"),
            (None, None) => String::new(),
        };
        let (state, depth) = (task.state.name(), task.depth.name());
        println!(
            "#{:<4} {state:<9} {depth:<9} {}{note}",
            task.id,
            task.title()
        );
    }
    if tasks.is_empty() {
        println!("no cards; add one with `gaia task add`");
    }
    let home = factory::home()?;
    let spent = Ledger::open(&home)?.last_day_usd()?;
    let ceiling = Settings::load(&home)?.max_daily_usd;
    let paused = if spent >= ceiling { ", paused" } else { "" };
    let worker = match worker::is_at_work(root) {
        true => "a worker is running",
        false => "no worker is running",
    };
    println!("\nspent in 24 hours: ${spent:.2} of ${ceiling:.2}{paused}; {worker}");
    Ok(())
}

fn show(root: &Path, store: &Store, id: i64) -> Result<()> {
    let task = store.get(id)?;
    println!("{}\n", task.text);
    println!("state:    {}", task.state.name());
    if !task.reason.is_empty() {
        println!("reason:   {}", task.reason);
    }
    println!("depth:    {} ({})", task.depth.name(), task.routed_by);
    if !task.labels.is_empty() {
        println!("labels:   {}", task.labels.join(", "));
    }
    if let Some(url) = &task.pull_request {
        println!("pr:       {url}");
    }
    if let Some(work) = &task.work {
        println!("branch:   {}", work.branch);
        println!("commit:   {}", work.commit);
    }
    for run in store.runs(id)? {
        println!("\nrun:      {}", outcome_of(&run, task.state));
        if !run.reason.is_empty() {
            println!("reason:   {}", run.reason);
        }
        let log = runlog::path_of(root, &run.id);
        println!("log:      {}", log.display());
    }
    Ok(())
}

fn outcome_of(run: &store::Run, state: State) -> String {
    let Some(ended) = run.ended_ms else {
        return match state {
            State::Running => "running".to_string(),
            _ => "cut".to_string(),
        };
    };
    let minutes = ended.saturating_sub(run.started_ms) as f64 / 60_000.0;
    format!("{}, ${:.2}, {minutes:.1} min", run.status, run.cost_usd)
}

/// Reports the worker on the terminal and sends each run's trace.
struct Terminal<'a> {
    config: &'a Config,
}

impl Observer for Terminal<'_> {
    fn progress(&self, line: &str) {
        eprintln!("gaia: {line}");
    }

    fn ended(&self, log: &Path) {
        crate::send_trace(self.config, log);
    }
}

pub fn work(until_empty: bool) -> Result<ExitCode> {
    let Place { root, config } = Place::here()?;
    let worker = Worker {
        root: &root,
        home: &factory::home()?,
        config: &config,
        runtime: &ClaudeCli::default(),
        forge: &Gh::new(&root, &config.land)?,
        observer: &Terminal { config: &config },
        pace: Pace::default(),
    };
    worker.work(until_empty)?;
    println!("no card is waiting");
    Ok(ExitCode::SUCCESS)
}
