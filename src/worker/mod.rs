//! `gaia worker`: takes cards out of the queue and turns them into pull
//! requests, several at a time.
//!
//! Each card runs in a thread of its own and touches only its worktree. The
//! loop here is alone in changing the queue, so what a card became is always
//! written by the same hand. A worker that dies leaves its cards marked as
//! running; the next one finds them and puts them back.

use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Error, Result, anyhow, bail};

use crate::config::{Config, Language};
use crate::factory::{Ledger, Settings};
use crate::land::{self, Forge, PullState};
use crate::run::{self, Resume, Status, Summary};
use crate::runlog::{self, unix_ms};
use crate::runtime::AgentRuntime;
use crate::store::{State, Store, Task, Work};
use crate::workspace::{self, STATE_DIR};
use crate::{git, process};

const LOCK: &str = "worker.lock";
/// A command looks at the lock for an instant. That is not another worker.
const LOCK_PATIENCE: Duration = Duration::from_secs(1);
/// Cards in a row that failed for a reason that is not theirs.
const MAX_TROUBLE: u32 = 2;
/// The longest window a usage limit has. A later moment is a mistake.
const LONGEST_LIMIT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// How often things are looked at.
pub struct Pace {
    /// The queue, and what the running cards spent.
    pub poll: Duration,
    /// The pull requests.
    pub follow: Duration,
    /// How long to wait after the remote could not be reached.
    pub remote: Duration,
    /// The same for a usage limit that does not say when it opens again.
    pub limit: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            poll: Duration::from_secs(2),
            follow: Duration::from_secs(60),
            remote: Duration::from_secs(60),
            limit: Duration::from_secs(30 * 60),
        }
    }
}

pub trait Observer {
    fn progress(&self, line: &str);
    /// A run ended and its log is complete.
    fn ended(&self, log: &Path);
}

pub struct Worker<'a> {
    pub root: &'a Path,
    /// Where the ledger and the daily ceiling are.
    pub home: &'a Path,
    pub config: &'a Config,
    pub runtime: &'a (dyn AgentRuntime + Sync),
    pub forge: &'a (dyn Forge + Sync),
    pub observer: &'a (dyn Observer + Sync),
    pub pace: Pace,
    /// Once set, the cards that run end, with their pull requests, and no
    /// other starts. A card cut halfway would start over, so it is let be.
    pub finish: &'a AtomicBool,
}

/// Work for a thread.
enum Job {
    Run {
        id: String,
        base: String,
        /// Where an earlier run stopped, to go on from. Boxed, as it is far
        /// larger than the other jobs.
        resume: Option<Box<Resume>>,
    },
    Publish(Work),
}

enum Done {
    Ran(Box<Result<Summary>>),
    Published(Result<String>),
}

impl Worker<'_> {
    /// Works until there is a reason to stop. With `until_empty`, an empty
    /// queue is one, and so is a ceiling that keeps it from getting empty.
    pub fn work(&self, until_empty: bool) -> Result<()> {
        let store = Store::open(self.root)?;
        let _alone = lock(self.root)?;
        Settings::load(self.home)?;
        // Found out now, it costs nothing.
        let ready = self.forge.ready();
        ready.context("no pull request could be opened from here")?;
        let mut floor = Floor {
            worker: self,
            store,
            ledger: Ledger::open(self.home)?,
            busy: HashMap::new(),
            hold: None,
            paused: false,
            trouble: 0,
            halt: None,
            until_empty,
            followed: None,
        };
        floor.adopt_orphans()?;
        floor.ledger.catch_up(self.root)?;
        let (tell, told) = mpsc::channel();
        thread::scope(|threads| {
            let start = |task: &Task, job: Job| {
                let (tell, task) = (tell.clone(), task.clone());
                threads.spawn(move || {
                    // Nobody listens only when the floor is already closed.
                    let _ = tell.send((task.id, self.perform(&task, job)));
                });
            };
            loop {
                if let Err(error) = floor.look_at_spend() {
                    // Without a ceiling nothing starts, but what runs may end.
                    floor.halt.get_or_insert(error);
                }
                floor.look_at_pulls()?;
                let finishing = self.finish.load(Ordering::Relaxed);
                while !finishing && let Some((task, job)) = floor.next()? {
                    start(&task, job);
                }
                if floor.busy.is_empty() {
                    if let Some(why) = floor.halt.take() {
                        return Err(why);
                    }
                    if finishing {
                        return Ok(());
                    }
                    if until_empty && floor.is_over()? {
                        return Ok(());
                    }
                }
                match told.recv_timeout(self.pace.poll) {
                    Ok((id, done)) => {
                        if let Some((task, job)) = floor.settle(id, done)? {
                            start(&task, job);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => bail!("the cards went silent"),
                }
            }
        })
    }

    /// Runs in the card's own thread. A bug that one card brings out must not
    /// take the others with it.
    fn perform(&self, task: &Task, job: Job) -> Done {
        match job {
            Job::Run { id, base, resume } => Done::Ran(Box::new(caught(|| {
                self.run_card(task, id, base, resume.map(|resume| *resume))
            }))),
            Job::Publish(work) => Done::Published(caught(|| self.publish(task.id, &work))),
        }
    }

    fn run_card(
        &self,
        task: &Task,
        id: String,
        base: String,
        resume: Option<Resume>,
    ) -> Result<Summary> {
        let options = run::Options {
            task: task.text.clone(),
            base,
            depth: Some(task.depth),
            max_attempts: None,
            max_cost_usd: None,
            accept_flagged: task.accept_flagged,
            id: Some(id),
            // A person answers it on the board.
            resume,
        };
        let progress = |line: &str| self.say(task.id, line);
        run::run(self.root, &options, self.runtime, &progress)
    }

    fn publish(&self, id: i64, work: &Work) -> Result<String> {
        let url = land::publish(self.root, &self.config.land, self.forge, work)?;
        // The branch has it all, and a build folder can be large.
        let worktree = Path::new(&work.worktree);
        if worktree.exists()
            && let Err(error) = workspace::remove(self.root, worktree)
        {
            self.say(id, &format!("kept the worktree: {error:#}"));
        }
        Ok(url)
    }

    fn say(&self, id: i64, line: &str) {
        self.observer.progress(&format!("#{id} {line}"));
    }
}

fn caught<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    let done = catch_unwind(AssertUnwindSafe(work));
    done.unwrap_or_else(|_| Err(anyhow!("Gaia panicked; see what it printed")))
}

/// What the loop knows.
struct Floor<'a> {
    worker: &'a Worker<'a>,
    store: Store,
    ledger: Ledger,
    /// The cards that are running, each with its run.
    busy: HashMap<i64, (Task, Option<String>)>,
    /// No card runs before this moment.
    hold: Option<Instant>,
    /// The daily ceiling was reached.
    paused: bool,
    trouble: u32,
    /// Why to stop once the running cards ended.
    halt: Option<Error>,
    until_empty: bool,
    followed: Option<Instant>,
}

impl Floor<'_> {
    fn say(&self, line: &str) {
        self.worker.observer.progress(line);
    }

    /// Holding the lock, no card can really be running.
    fn adopt_orphans(&mut self) -> Result<()> {
        let root = self.worker.root;
        for mut task in self.store.in_state(State::Running)? {
            let runs = self.store.runs(task.id)?;
            if let Some(run) = runs.iter().rfind(|run| run.ended_ms.is_none()) {
                let log = runlog::path_of(root, &run.id);
                let cost = self.note(&log)?;
                self.store
                    .end_run(&run.id, "lost", "the worker stopped", cost)?;
                if task.stop.is_some() {
                    // It went on from where it stopped, and goes on from
                    // there again, with what a person answered it.
                    self.store.give_back_replies(&run.id)?;
                } else if let Some((dir, branch)) = runlog::place_of(&log) {
                    self.discard(&dir, &branch);
                }
            }
            task.state = State::Ready;
            task.reason = "the worker stopped while it ran".to_string();
            self.store.save(&task)?;
            self.worker
                .say(task.id, "was left running; it is back in the queue");
        }
        Ok(())
    }

    /// Writes what a run cost so far to the ledger.
    fn note(&self, log: &Path) -> Result<f64> {
        if !log.is_file() {
            return Ok(0.0);
        }
        self.ledger.record(self.worker.root, log)?;
        runlog::cost_so_far(log)
    }

    /// Only wastes disk when it fails.
    fn discard(&self, dir: &Path, branch: &str) {
        if let Err(error) = workspace::discard(self.worker.root, dir, branch) {
            self.say(&format!("warning: {error:#}"));
        }
    }

    fn look_at_spend(&mut self) -> Result<()> {
        for (_, run) in self.busy.values() {
            if let Some(run) = run {
                self.note(&runlog::path_of(self.worker.root, run))?;
            }
        }
        // Read each time, so that raising the ceiling needs no restart.
        let ceiling = Settings::load(self.worker.home)?.max_daily_usd;
        let spent = self.ledger.last_day_usd()?;
        let paused = spent >= ceiling;
        if paused != self.paused {
            self.paused = paused;
            self.say(&if paused {
                format!(
                    "paused: ${spent:.2} spent in 24 hours, the ceiling is ${ceiling:.2}; cards \
                     that are running will finish"
                )
            } else {
                format!("going on: ${spent:.2} spent in 24 hours, under ${ceiling:.2}")
            });
        }
        Ok(())
    }

    fn look_at_pulls(&mut self) -> Result<()> {
        let pace = self.worker.pace.follow;
        if self.followed.is_some_and(|last| last.elapsed() < pace) {
            return Ok(());
        }
        self.followed = Some(Instant::now());
        match follow(&self.store, self.worker.forge) {
            Ok(news) => news.iter().for_each(|line| self.say(line)),
            Err(error) => self.say(&format!("could not look at the pull requests: {error:#}")),
        }
        Ok(())
    }

    /// The next card there is room for, with what is to be done about it.
    fn next(&mut self) -> Result<Option<(Task, Job)>> {
        if self.hold.is_some_and(|until| until <= Instant::now()) {
            self.hold = None;
        }
        if self.halt.is_some() || self.busy.len() >= self.worker.config.queue.max_parallel {
            return Ok(None);
        }
        loop {
            let may_run = !self.paused && self.hold.is_none();
            let mut ready = self.store.queue()?.into_iter();
            // Opening a pull request takes no agent.
            let Some(found) = ready.find(|task| may_run || task.work.is_some()) else {
                return Ok(None);
            };
            // Before the card is taken: without a base it could not start.
            let base = match found.work {
                Some(_) => String::new(),
                // It goes on in the worktree it has.
                None if found.stop.is_some() => String::new(),
                None => match land::fetch_base(self.worker.root, &self.worker.config.land) {
                    Ok(base) => base,
                    Err(error) => {
                        self.remote_is_down(error);
                        return Ok(None);
                    }
                },
            };
            // Someone may have removed it meanwhile.
            let Some((task, run)) = self.store.claim(found.id)? else {
                continue;
            };
            let job = match (&run, &task.work) {
                (Some(id), _) => Job::Run {
                    id: id.clone(),
                    base,
                    resume: self.resume_of(&task, id)?.map(Box::new),
                },
                (None, Some(work)) => Job::Publish(work.clone()),
                (None, None) => bail!("card #{} has nothing to be done", task.id),
            };
            let what = match &job {
                Job::Run {
                    resume: Some(resume),
                    ..
                } => format!("goes on from {}", resume.stop.status),
                Job::Run { .. } => format!("{} ({})", task.depth.name(), task.routed_by),
                Job::Publish(_) => "only its pull request is missing".to_string(),
            };
            self.worker
                .say(task.id, &format!("starts: {} · {what}", task.title()));
            self.busy.insert(task.id, (task.clone(), run));
            return Ok(Some((task, job)));
        }
    }

    /// What a run of a card that stopped goes on with: where it stopped and
    /// what a person answered, given to this run when it was claimed.
    fn resume_of(&self, task: &Task, run: &str) -> Result<Option<Resume>> {
        let Some(stop) = &task.stop else {
            return Ok(None);
        };
        let replies = self.store.replies(task.id)?;
        let answer = replies
            .into_iter()
            .rfind(|reply| reply.run.as_deref() == Some(run));
        Ok(Some(Resume {
            stop: stop.clone(),
            answer: answer.map(|reply| reply.answer),
        }))
    }

    fn remote_is_down(&mut self, error: Error) {
        let error = error.context("could not get the base branch");
        if self.until_empty {
            self.halt = Some(error);
        } else {
            self.say(&format!("{error:#}"));
            self.hold = Some(Instant::now() + self.worker.pace.remote);
        }
    }

    /// Writes what became of a card, and returns it when there is more to do.
    fn settle(&mut self, id: i64, done: Done) -> Result<Option<(Task, Job)>> {
        if process::stopping() {
            // It was interrupted, which is no result. The next worker starts
            // it over.
            bail!("told to stop");
        }
        let held = self.busy.remove(&id);
        let (mut task, run) = held.with_context(|| format!("card #{id} was not running"))?;
        match done {
            Done::Ran(result) => {
                let run = run.with_context(|| format!("card #{id} had no run"))?;
                self.settle_run(&mut task, &run, *result)?;
            }
            Done::Published(Ok(url)) => {
                self.trouble = 0;
                self.worker.say(id, &format!("is in review: {url}"));
                task.state = State::Review;
                task.pull_request = Some(url);
            }
            Done::Published(Err(error)) => {
                self.fail(&mut task, format!("not published: {error:#}"));
                self.count_trouble(&task);
            }
        }
        self.store.save(&task)?;
        if task.state != State::Running {
            return Ok(None);
        }
        // Saved first: if Gaia died now, the next worker would only publish.
        let work = task.work.clone().context("a card that passed has work")?;
        self.busy.insert(id, (task.clone(), None));
        Ok(Some((task, Job::Publish(work))))
    }

    fn settle_run(&mut self, task: &mut Task, run: &str, result: Result<Summary>) -> Result<()> {
        let log = runlog::path_of(self.worker.root, run);
        let cost = self.note(&log)?;
        if log.is_file() {
            self.worker.observer.ended(&log);
        }
        let summary = match result {
            Ok(summary) => summary,
            Err(error) => {
                let why = format!("{error:#}");
                self.store.end_run(run, "error", &why, cost)?;
                self.fail(task, why);
                self.count_trouble(task);
                return Ok(());
            }
        };
        let status = summary.status;
        self.store
            .end_run(run, status.name(), &summary.reason, cost)?;
        task.stop = summary.stop.clone();
        match status {
            Status::Passed => {
                self.worker.say(task.id, &format!("passed, ${cost:.2}"));
                task.work = Some(work_of(task, &summary, self.worker.config.land.language)?);
            }
            Status::Waiting => {
                self.trouble = 0;
                self.worker.say(
                    task.id,
                    &format!("waits for its spec to be approved, ${cost:.2}"),
                );
                task.state = State::Waiting;
                task.reason = summary.reason;
            }
            Status::Limited => {
                // It goes on from there once the limit opens. With nothing
                // done yet, there is nothing to keep.
                if task.stop.is_none() {
                    self.discard(&summary.worktree, &summary.branch);
                }
                self.wait_for_limit(summary.resets_ms);
                task.state = State::Ready;
                task.reason = summary.reason;
            }
            _ => {
                let why = match summary.reason.as_str() {
                    "" => status.name().to_string(),
                    reason => format!("{}: {reason}", status.name()),
                };
                self.fail(task, why);
                if status == Status::AgentError {
                    self.count_trouble(task);
                } else {
                    self.trouble = 0;
                }
            }
        }
        Ok(())
    }

    fn fail(&self, task: &mut Task, why: String) {
        self.worker.say(task.id, &format!("failed: {why}"));
        task.state = State::Failed;
        task.reason = why;
    }

    /// A broken login or a missing program would fail every card there is.
    fn count_trouble(&mut self, task: &Task) {
        self.trouble += 1;
        if self.trouble >= MAX_TROUBLE && self.halt.is_none() {
            self.halt = Some(anyhow!(
                "{MAX_TROUBLE} cards in a row failed for a reason that is not theirs, the last \
                 with: {}",
                task.reason
            ));
        }
    }

    fn wait_for_limit(&mut self, resets_ms: Option<u64>) {
        let pace = &self.worker.pace;
        let left = resets_ms.map(|at| Duration::from_millis(at.saturating_sub(unix_ms())));
        // The clock of the limit may be a little behind this one.
        let shortest = pace.remote.min(pace.limit);
        let wait = left.unwrap_or(pace.limit).clamp(shortest, LONGEST_LIMIT);
        let until = Instant::now() + wait;
        if self.hold.is_none_or(|held| held < until) {
            self.hold = Some(until);
            self.say(&format!(
                "the usage limit of the account was reached: no card starts for {} min",
                wait.as_secs().div_ceil(60)
            ));
        }
    }

    /// Asked when nothing is running.
    fn is_over(&self) -> Result<bool> {
        let waiting = self.store.in_state(State::Ready)?.len();
        if waiting > 0 && self.paused {
            let cards = if waiting == 1 { "card" } else { "cards" };
            bail!("stopped at the daily ceiling with {waiting} {cards} waiting");
        }
        Ok(waiting == 0)
    }
}

fn work_of(task: &Task, summary: &Summary, language: Language) -> Result<Work> {
    let text = summary.pull_request.as_ref();
    let text = text.map(std::fs::read_to_string).transpose()?;
    let (title, body) = land::describe(&task.text, text.as_deref(), summary, language);
    Ok(Work {
        branch: summary.branch.clone(),
        worktree: summary.worktree.to_string_lossy().into_owned(),
        commit: match &summary.commit {
            Some(commit) => commit.clone(),
            None => git::head(&summary.worktree)?,
        },
        title,
        body,
    })
}

/// Moves the cards in review to what became of their pull requests, and
/// returns a line for each that moved.
pub fn follow(store: &Store, forge: &dyn Forge) -> Result<Vec<String>> {
    let mut news = Vec::new();
    for mut task in store.in_state(State::Review)? {
        let Some(url) = &task.pull_request else {
            continue;
        };
        let (state, what) = match forge.state(url)? {
            PullState::Open => continue,
            PullState::Merged => (State::Done, "merged"),
            PullState::Closed => (State::Rejected, "closed without merging"),
        };
        news.push(format!("#{} was {what}: {url}", task.id));
        task.state = state;
        store.save(&task)?;
    }
    Ok(news)
}

/// Held for as long as the file is open, so it goes with the process.
fn lock(root: &Path) -> Result<File> {
    let path = root.join(STATE_DIR).join(LOCK);
    let file = File::create(&path)?;
    let deadline = Instant::now() + LOCK_PATIENCE;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(TryLockError::WouldBlock) => bail!("another worker is running here"),
            Err(TryLockError::Error(error)) => {
                return Err(error).with_context(|| format!("could not lock {}", path.display()));
            }
        }
    }
}

/// Whether a worker is running in this repository.
pub fn is_at_work(root: &Path) -> bool {
    let file = File::open(root.join(STATE_DIR).join(LOCK));
    file.is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
}

#[cfg(test)]
mod tests;
