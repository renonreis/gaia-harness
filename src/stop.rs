//! `gaia stop`: the request, how a `gaia` at work sees it, and what is left to do after they end. The request is a lock,
//! so nothing of it stays if `gaia stop` dies. What each `gaia` is doing is in the file of its place, because the record
//! does not know what was not recorded yet.
use crate::config::Size;
use crate::layer::Layer;
use crate::record::{Record, Task};
use crate::{Kind, Result, Stop, config, fail, keep, private, progress, task};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::{self, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

/// Of this process. Once asked, it ends, even if `gaia stop` does not get to the end.
static ASKED: AtomicBool = AtomicBool::new(false);
const LOOK: Duration = Duration::from_millis(100);

/// How far a `gaia` got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Phase {
    /// Its task is not recorded as `running` yet.
    #[default]
    Starting,
    /// The same, for an adjustment, which only the person can bring back.
    Adjusting,
    Review,
    /// `gaia queue`, while it has no task at work.
    Queue,
    /// The record says the rest.
    Working,
    /// Its task ended, as the record says, and only the cleanup is left.
    Over,
    /// By itself: nobody stopped it.
    Ended,
}

const ALONE: [(&str, Phase); 2] = [("review", Phase::Review), ("queue", Phase::Queue)];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Work {
    pub phase: Phase,
    pub issue: u64,
    /// Of the lock of the task. Empty while it is not known.
    pub name: String,
    /// Of the issue. Empty while it is not known.
    #[serde(default)]
    pub repo: String,
    /// Of a task that is over.
    #[serde(default)]
    state: String,
    folder: PathBuf,
    /// The last task before the adjustment, or more than any while it is not known. A later one is the adjustment, already
    /// recorded.
    pub after: i64,
    /// Of its sandboxes, from the beginning to the end of this process, even if the configuration changes.
    #[serde(default)]
    pub size: Size,
}

impl Work {
    pub fn new(phase: Phase, issue: u64) -> Self {
        let name = ALONE.iter().find(|a| a.1 == phase).map_or("", |a| a.0).into();
        let folder = std::env::current_dir().unwrap_or_default();
        let after = if phase == Phase::Adjusting { i64::MAX } else { 0 };
        Self { phase, issue, name, folder, after, ..Self::default() }
    }

    pub fn over(&mut self, t: &Task) {
        (self.phase, self.repo, self.state) = (Phase::Over, t.repo.clone(), t.state.clone());
    }

    /// What it means to be cut here, and what the person does next.
    pub fn cut(&self) -> String {
        let (issue, folder) = (self.issue, self.folder.display());
        match self.phase {
            Phase::Starting => format!(
                "A gaia that had not started its task, issue #{issue}, was stopped. Run the same command again, in {folder}"
            ),
            Phase::Adjusting => format!(
                "The adjustment of issue #{issue} was stopped before it was recorded, so `gaia run` does not bring it back. \
                 Run the same command again, in {folder}: gaia correct {issue} ... --apply"
            ),
            Phase::Review => format!(
                "The review of files stopped and nothing of it is kept, so it starts over. Run the same command again, in \
                 {folder}, with a new --output"
            ),
            Phase::Queue => "The queue stopped. To start it again: gaia queue".into(),
            Phase::Working => {
                format!("The last copy of the work is kept, if there was one. To go on, in {folder}: gaia run {issue}")
            }
            Phase::Ended if self.name == "queue" => "The queue ended by itself, and its terminal says why".into(),
            Phase::Ended if issue == 0 => "The review of files ended by itself".into(),
            Phase::Ended => {
                let of = if self.repo.is_empty() { format!(", in {folder},") } else { format!(" of {}", self.repo) };
                let what = if self.after > 0 { "adjustment" } else { "task" };
                format!("Issue #{issue}{of} ended by itself, with no {what} recorded, and its terminal says how")
            }
            Phase::Over => ended(&self.repo, issue, &self.state),
        }
    }
}

/// What is said of a task that nobody stopped.
fn ended(repo: &str, issue: u64, state: &str) -> String {
    format!("Issue #{issue} of {repo} ended by itself: {state}. See: gaia status {issue}")
}

/// Of this process: the file of its place and what it is doing.
static NOW: Mutex<Option<(PathBuf, Work)>> = Mutex::new(None);

pub fn work() -> Work {
    NOW.lock().ok().and_then(|now| now.as_ref().map(|(_, work)| work.clone())).unwrap_or_default()
}

fn write(place: &Path, work: &Work) -> Result<()> {
    private::write(place, format!("{}\n{}", crate::version(), serde_json::to_string(work)?))
}

/// For who has just taken this place and is still at the door.
pub fn begin(place: PathBuf, work: Work) -> Result<()> {
    write(&place, &work)?;
    *NOW.lock()? = Some((place, work));
    Ok(())
}

/// Records something and then says so. Whoever forces this process to end waits for both, so it never says that what was
/// just recorded was not.
pub fn now(save: impl FnOnce() -> Result<()>, change: impl FnOnce(&mut Work)) -> Result<()> {
    let mut now = NOW.lock()?;
    save()?;
    let Some((place, work)) = now.as_mut() else { return Ok(()) };
    let size = work.size.clone();
    change(work);
    // The queue changes everything else from one task to the next.
    work.size = size;
    let _door = keep::door(place.parent().unwrap_or(place))?;
    write(place, work)
}

pub fn asked() -> bool {
    ASKED.load(Ordering::Relaxed)
}

pub fn check() -> Result<()> {
    if asked() { Err(Stop::Asked) } else { Ok(()) }
}

/// Like `sleep`, but ends when this `gaia` is asked to stop.
pub fn wait(time: Duration) -> Result<()> {
    let start = Instant::now();
    loop {
        check()?;
        let left = time.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Ok(());
        }
        sleep(left.min(LOOK));
    }
}

/// Whether a `gaia stop` is at work.
pub fn requested(state: &Path) -> Result<bool> {
    Ok(matches!(keep::open(&state.join("locks/stop"))?.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

/// Looks for the request until this process ends, and forces it to end if it does not do it by itself.
pub fn look(state: &Path) {
    let state = state.to_path_buf();
    thread::spawn(move || {
        while !requested(&state).unwrap_or(false) {
            sleep(LOOK);
        }
        ASKED.store(true, Ordering::Relaxed);
        sleep(config::stop_patience() / 2);
        let Ok(now) = NOW.lock() else { return };
        // It has no place anymore and ends in a moment. Whoever still reads gets the rest.
        if progress::finishing() {
            return;
        }
        let Some((_, work)) = now.as_ref().filter(|(_, work)| work.phase != Phase::Ended) else { return };
        warn!("gaia: forced to end, because it did not after `gaia stop`. {}", work.cut());
        // `gaia stop` is waiting, so this has an end even if someone reads slowly.
        progress::finish_within(config::stop_patience() / 4);
        // As if it had been killed: the process that `Layer::new` left waiting destroys the sandboxes.
        std::process::exit(3);
    });
}

/// Stops every `gaia` at work, waits for them and says how to go on.
pub fn all() -> Result<()> {
    let (state, limit) = (config::state_folder()?, config::stop_patience());
    // Before the request too, because whoever only waits ends right after it.
    let mut seen = BTreeSet::from_iter(keep::at_work(&state)?);
    // Another `gaia stop` ends by itself, so it is waited for.
    let request = keep::open(&state.join("locks/stop"))?;
    request.lock()?;
    let start = Instant::now();
    let left = loop {
        let now = keep::at_work(&state)?;
        seen.extend(now.iter().cloned());
        if now.is_empty() || start.elapsed() >= limit {
            break now;
        }
        sleep(LOOK);
    };
    // One from before the locks of each task does not say what it is working on, so nothing can be cleaned up.
    let _others = keep::with_others(&state)?;
    let record = Record::open(&state)?;
    let cleaned = clean(&state, &record);
    let tasks = record.tasks()?;
    let task = |name: &str| tasks.iter().find(|t| keep::name(&t.repo, t.issue) == name);
    let (mut still, mut known, mut said) = (vec![], BTreeSet::new(), false);
    // First the places: what each one says is worth more than what the record had before it.
    let (places, others): (Vec<_>, Vec<_>) = seen.into_iter().partition(|name| name.starts_with("place-"));
    for place in places {
        let text = fs::read_to_string(state.join("locks").join(&place))?;
        let (version, work) = text.split_once('\n').unwrap_or((&text, ""));
        // An earlier version does not say what it is doing.
        let work = serde_json::from_str::<Work>(work).ok();
        known.extend(work.iter().map(|w| w.name.clone()));
        if left.contains(&place) {
            still.push(format!("gaia {version}"));
        } else if let Some(work) = work {
            said = true;
            let recorded = |t: &&Task| match work.phase {
                Phase::Adjusting => work.after > 0 && t.id > work.after,
                // One that did not get to record anything may still have an earlier task.
                Phase::Ended => t.id > work.after,
                phase => phase == Phase::Working || phase == Phase::Over,
            };
            match task(&work.name).filter(recorded) {
                Some(t) if work.phase == Phase::Ended => say!("{}", ended(&t.repo, t.issue, &t.state)),
                Some(t) => told(&record, t.clone())?,
                None => say!("{}", work.cut()),
            }
        }
    }
    for name in others {
        if left.contains(&name) {
            still.push(task(&name).map_or(name, |t| format!("issue #{} of {}", t.issue, t.repo)));
        } else if known.contains(&name) {
            continue;
        } else if let Some(phase) = ALONE.iter().find(|a| a.0 == name) {
            said = true;
            say!("{}", Work::new(phase.1, 0).cut());
        } else if let Some(t) = task(&name) {
            said = true;
            told(&record, t.clone())?;
        }
    }
    if !still.is_empty() {
        return fail(format!("still at work after {} s: {}", limit.as_secs(), still.join(", ")));
    }
    if !said {
        say!("No task and no review of files was at work.");
    }
    cleaned
}

/// Where a recorded task stopped, and how to go on.
fn told(record: &Record, mut t: Task) -> Result<()> {
    if t.state == "running" {
        (t.state, t.kind) = ("interrupted".into(), Some(Kind::Interrupted));
        t.reason = "forced to end by `gaia stop`".into();
        record.save(&t)?;
    }
    if t.state == "interrupted" {
        let how = format!("  To go on, in {}: gaia run {}", t.folder, t.issue);
        say!("Issue #{} of {} stopped at the stage: {}\n{how}", t.issue, t.repo, t.stage);
    } else {
        say!("{}", ended(&t.repo, t.issue, &t.state));
    }
    Ok(())
}

/// What the ones that were forced to end left behind.
fn clean(state: &Path, record: &Record) -> Result<()> {
    task::recover(state, record, "")?;
    let Some(_alone) = keep::lock(state, "review")? else { return Ok(()) };
    let reviews = state.join("reviews");
    for run in fs::read_dir(reviews.join("runs")).into_iter().flatten().flatten() {
        // A review is in no record. One that got to its end does not have this file anymore.
        let copy = run.path().join("original.tar");
        if copy.exists() {
            Layer::new(&reviews, &run.file_name().to_string_lossy(), "rust")?.destroy_all()?;
            fs::remove_file(copy)?;
        }
    }
    Ok(())
}
