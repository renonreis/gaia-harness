//! The commands about the queue: `gaia task` and `gaia worker`, and the
//! worker that `gaia serve` runs beside its panel.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, bail};
use clap::Subcommand;
use gaia::config::{self, Config, Depth};
use gaia::factory::{self, Ledger, Settings};
use gaia::intake::{self, Refusal};
use gaia::land::Gh;
use gaia::runtime::claude_cli::ClaudeCli;
use gaia::store::{self, Answer, State, Store};
use gaia::worker::{self, Observer, Pace, Worker};
use gaia::{git, runlog};

#[derive(Subcommand)]
pub enum Task {
    /// Write a card down in the backlog
    Add {
        /// What to do, in plain words. Without --title, the first line is
        /// its title; with it, this is the description and may be left out
        text: Option<String>,
        /// The title, on one line, kept as written
        #[arg(long, value_name = "TITLE")]
        title: Option<String>,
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
        /// Put it in the queue now, not in the backlog
        #[arg(long)]
        release: bool,
    },
    /// Put a card from the backlog in the queue
    Release { id: i64 },
    /// Take a card that waits in the queue back to the backlog
    Hold { id: i64 },
    /// List the cards and what was spent in the last 24 hours
    List {
        /// List the removed cards instead
        #[arg(long)]
        removed: bool,
    },
    /// Show a card with its runs
    Show { id: i64 },
    /// Approve the spec of a card that waits, so that it goes on to the code
    Approve { id: i64 },
    /// Answer a card that stopped, and let it go on from where it stopped
    ///
    /// A card whose spec waits gets it to its writer, who revises it. One
    /// that failed, or whose pull request has to change, gets it to the
    /// session that stopped, which goes on with it.
    Reply {
        id: i64,
        /// What to tell it, in plain words
        text: String,
        /// Take a reply that was refused because it gives the agent
        /// orders. Read it first
        #[arg(long)]
        accept_flagged_task: bool,
    },
    /// Put a card that failed or was rejected back in the queue, from the
    /// start
    ///
    /// Its worktree and branch are thrown away. One that passed and only
    /// lacks its pull request does not run again.
    Retry { id: i64 },
    /// Take a card off the board and out of the queue. It is kept, with its
    /// runs and their logs, and `restore` brings it back
    Remove { id: i64 },
    /// Bring back a card that was removed, in the state it had
    Restore { id: i64 },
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
            title,
            labels,
            depth,
            accept_flagged_task,
            release,
        } => {
            let card = intake::Card {
                title: title.as_deref(),
                text: text.as_deref().unwrap_or_default(),
                labels: &labels,
                depth,
                accept_flagged: accept_flagged_task,
                release,
            };
            let (task, routed_by) = match intake::add(&store, &config, &root, &card)? {
                Ok(added) => added,
                Err(refusal @ Refusal::Flagged(_)) => {
                    bail!("{refusal}. If that is what you meant, add --accept-flagged-task")
                }
                Err(refusal) => bail!("{refusal}"),
            };
            let (id, state) = (task.id, task.state.name());
            println!("#{id} {state}, {} ({routed_by})", task.depth.name());
        }
        Task::Release { id } => {
            store.release(id)?;
            println!("#{id} ready");
        }
        Task::Hold { id } => {
            store.hold(id)?;
            println!("#{id} backlog");
        }
        Task::List { removed: false } => list(&root, &store)?,
        Task::List { removed: true } => {
            let tasks = store.removed()?;
            tasks.iter().for_each(|task| println!("{}", line(task)));
            if tasks.is_empty() {
                println!("no card was removed");
            }
        }
        Task::Show { id } => show(&root, &store, id)?,
        Task::Approve { id } => {
            intake::answer(&mut store, id, &Answer::Approve, false)?
                .map_err(|refusal| anyhow::anyhow!("{refusal}"))?;
            println!("#{id} ready, goes on to the code");
        }
        Task::Reply {
            id,
            text,
            accept_flagged_task,
        } => {
            let reply = Answer::Reply(text);
            match intake::answer(&mut store, id, &reply, accept_flagged_task)? {
                Ok(_) => println!("#{id} ready, goes on from where it stopped"),
                Err(Refusal::Empty) => bail!("the reply is empty"),
                Err(refusal @ Refusal::Untitled(_)) => bail!("{refusal}"),
                Err(Refusal::Flagged(detail)) => bail!(
                    "the reply was refused: {detail}. If that is what you meant, add \
                     --accept-flagged-task"
                ),
                Err(Refusal::Refused(detail)) => bail!("the reply was refused: {detail}"),
            }
        }
        Task::Retry { id } => {
            let task = intake::retry(&mut store, &root, id)?;
            let what = match task.work {
                Some(_) => "only its pull request is missing",
                None => "starts over",
            };
            println!("#{id} ready, {what}");
        }
        Task::Remove { id } => {
            store.remove(id)?;
            println!("#{id} removed; `gaia task restore {id}` brings it back");
        }
        Task::Restore { id } => {
            let task = store.restore(id)?;
            println!("#{id} {}", task.state.name());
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

fn list(root: &Path, store: &Store) -> Result<()> {
    let tasks = store.list()?;
    tasks.iter().for_each(|task| println!("{}", line(task)));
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

/// A card in one line: its number, state, depth, title and what to know.
fn line(task: &store::Task) -> String {
    let note = match (&task.pull_request, task.reason.lines().next()) {
        (Some(url), _) => format!("  {url}"),
        (None, Some(reason)) => format!("  ({reason})"),
        (None, None) => String::new(),
    };
    let (state, depth) = (task.state.name(), task.depth.name());
    format!(
        "#{:<4} {state:<9} {depth:<9} {}{note}",
        task.id,
        task.title()
    )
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
    if let Some(stop) = task.stop.as_ref().filter(|_| task.takes_reply()) {
        let at = stop.phase.map_or("its pull request", |phase| phase.name());
        println!("stopped:  in {at}, in {}", stop.worktree);
    }
    let replies = store.replies(id)?;
    for run in store.runs(id)? {
        for reply in replies
            .iter()
            .filter(|reply| reply.run.as_ref() == Some(&run.id))
        {
            println!("\n{}", said(&reply.answer));
        }
        println!("\nrun:      {}", outcome_of(&run, task.state));
        if !run.reason.is_empty() {
            println!("reason:   {}", run.reason);
        }
        let log = runlog::path_of(root, &run.id);
        println!("log:      {}", log.display());
    }
    for reply in replies.iter().filter(|reply| reply.run.is_none()) {
        println!("\n{}", said(&reply.answer));
    }
    Ok(())
}

fn said(answer: &Answer) -> String {
    match answer {
        Answer::Approve => "you:      approved the spec".to_string(),
        Answer::Reply(text) => format!("you:      {}", text.replace('\n', "\n          ")),
    }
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

/// Set by the first Ctrl-C while a worker runs: see [`Worker::finish`].
pub static FINISH: AtomicBool = AtomicBool::new(false);
/// Whether a worker of this process is in its loop, so a Ctrl-C can let its
/// cards end instead of cutting them.
pub static WORKING: AtomicBool = AtomicBool::new(false);

/// What `gaia worker` and `gaia serve` say when a Ctrl-C lets the cards end.
pub const FINISHING: &str =
    "gaia: the cards that run will end, and no other starts. Ctrl-C again stops them now";

pub fn work(until_empty: bool) -> Result<ExitCode> {
    let Place { root, config } = Place::here()?;
    work_in(&root, &config, until_empty)?;
    if FINISH.load(Ordering::Relaxed) {
        println!("the cards that ran have ended");
        return Ok(ExitCode::from(130));
    }
    println!("no card is waiting");
    Ok(ExitCode::SUCCESS)
}

/// Runs the worker of the repository at `root` until it has a reason to stop.
pub fn work_in(root: &Path, config: &Config, until_empty: bool) -> Result<()> {
    let worker = Worker {
        root,
        home: &factory::home()?,
        config,
        runtime: &ClaudeCli::default(),
        forge: &Gh::new(root, &config.land)?,
        observer: &Terminal { config },
        pace: Pace::default(),
        finish: &FINISH,
    };
    WORKING.store(true, Ordering::Relaxed);
    let worked = worker.work(until_empty);
    WORKING.store(false, Ordering::Relaxed);
    worked
}
