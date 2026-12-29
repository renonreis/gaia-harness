//! `gaia stop`: the request, how a `gaia` at work sees it, and what is left to do after they end. The request is a lock,
//! so nothing of it stays if `gaia stop` dies.
use crate::layer::Layer;
use crate::record::Record;
use crate::{Result, Stop, config, fail, keep, task};
use std::collections::BTreeSet;
use std::fs::{self, TryLockError};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

/// Of this process. Once asked, it ends, even if `gaia stop` does not get to the end.
static ASKED: AtomicBool = AtomicBool::new(false);
const LOOK: Duration = Duration::from_millis(100);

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
        eprintln!("gaia: forced to end, because it did not after `gaia stop`. The last copy of the work stays");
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
    let (tasks, mut still, mut stopped) = (record.tasks()?, vec![], false);
    for name in seen {
        let t = tasks.iter().find(|t| keep::name(&t.repo, t.issue) == name);
        if left.contains(&name) {
            still.push(t.map_or(name, |t| format!("issue #{} of {}", t.issue, t.repo)));
            continue;
        }
        stopped |= t.is_some() || name == "review";
        if name == "review" {
            say!("The review of files stopped. To do it, run the same command again, with a new --output");
        }
        let Some(mut t) = t.cloned() else { continue };
        if t.state == "running" {
            (t.state, t.reason) = ("interrupted".into(), "forced to end by `gaia stop`".into());
            record.save(&t)?;
        }
        if t.state == "interrupted" {
            let how = format!("  To go on, in {}: gaia run {}", t.folder, t.issue);
            say!("Issue #{} of {} stopped at the stage: {}\n{how}", t.issue, t.repo, t.stage);
        } else {
            say!("Issue #{0} of {1} ended before it had to stop: {2}. See: gaia status {0}", t.issue, t.repo, t.state);
        }
    }
    if !still.is_empty() {
        return fail(format!("still at work after {} s: {}", limit.as_secs(), still.join(", ")));
    }
    if !stopped {
        say!("No task and no review of files was at work.");
    }
    cleaned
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
