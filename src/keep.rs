//! What stays on this computer and for how long. The record and the logs stay; copies of the project and worktrees go.
use crate::git::{Changed, Repo};
use crate::layer::{Done, Layer};
use crate::record::{Record, Task};
use crate::{Result, Stop, config, fail, github};
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Runs that keep their copy of the project.
const COPIES: usize = 20;

/// Only one task at a time. The system releases the lock when `gaia` ends, even in a crash.
pub fn lock(state: &Path) -> Result<Option<File>> {
    fs::create_dir_all(state)?;
    let file = File::options().create(true).append(true).open(state.join("lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

pub fn worktree(state: &Path, t: &Task) -> PathBuf {
    state.join("worktrees").join(format!("{}-{}", t.repo.replace('/', "-"), t.issue))
}

/// Ends a task and removes its worktree and local branch. The change stays in the logs, and what was sent stays sent.
/// If the person worked there, everything stays where it is.
pub fn discard(state: &Path, record: &Record, t: &mut Task, state_name: &str, reason: &str) -> Result<()> {
    match untouched(state, record, t) {
        Ok(()) => Repo((&t.folder).into()).remove_worktree(&worktree(state, t), &t.branch)?,
        Err(why) => eprintln!("{why}"),
    }
    (t.state, t.reason) = (state_name.into(), reason.into());
    record.save(t)
}

/// An error if the worktree has something that gaia did not put there.
pub fn untouched(state: &Path, record: &Record, t: &Task) -> Result<()> {
    let path = worktree(state, t);
    if !path.exists() {
        return Ok(());
    }
    let (w, saved) = (Repo(path), record.latest(&t.repo, t.issue)?.and_then(|t| t.tree));
    let now = w.content()?;
    // The same as the base, or as what is already on GitHub, is not lost either.
    let known = [Some(&t.base_commit), t.head.as_ref()].into_iter().flatten();
    let known = known.filter_map(|c| w.text(&["rev-parse", "--verify", "--quiet", &format!("{c}^{{tree}}")]).ok());
    if saved.into_iter().chain(known).any(|tree| tree == now) {
        return Ok(());
    }
    Err(Stop::Waiting(format!(
        "{} has changes that gaia did not make. Save them somewhere else, or lose them with: gaia cancel {} --force",
        w.0.display(),
        t.issue
    )))
}

/// The worktree of the task with this change in it, and nothing else.
pub fn prepare(state: &Path, record: &Record, t: &Task, diff: &[u8]) -> Result<(Repo, Vec<Changed>)> {
    untouched(state, record, t)?;
    let w = Repo((&t.folder).into()).worktree(&worktree(state, t), &t.branch, &t.base_commit)?;
    let files = w.apply(&t.base_commit, diff)?;
    record.save_tree(t.id, &w.tree()?)?;
    Ok((w, files))
}

/// Removes the worktree without looking at it: what is there must not be used.
pub fn forget(state: &Path, t: &Task) -> Result<()> {
    Repo((&t.folder).into()).remove_worktree(&worktree(state, t), &t.branch)
}

/// What an attempt had written when it was cut, in the folder of its run. It is only a place to start from.
pub const UNFINISHED: &str = "unfinished.diff";

/// The change that an attempt handed in, in the folder of its run.
pub const CHANGE: &str = "change.diff";

/// Where a change is before it is searched for the token of the model.
const SEARCHED: &str = "unfinished";

/// Removes what was still being searched when `gaia` died, in any run: it may have the token.
pub fn not_searched(state: &Path) -> Result<()> {
    for run in fs::read_dir(state.join("runs")).into_iter().flatten() {
        let place = run?.path().join(SEARCHED);
        if place.exists() {
            fs::remove_dir_all(place)?;
        }
    }
    Ok(())
}

/// Runs `work` while keeping a copy, from time to time, of what the agent wrote in its sandbox.
pub fn while_copying<T>(repo: &Repo, base: &str, layer: &Layer, work: impl FnOnce() -> T) -> T {
    let over = AtomicBool::new(false);
    thread::scope(|s| {
        s.spawn(|| {
            let mut last = Instant::now();
            while !over.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(100).min(config::copy_every()));
                if last.elapsed() >= config::copy_every() {
                    copy(repo, base, layer);
                    last = Instant::now();
                }
            }
        });
        let _done = Done(&over);
        work()
    })
}

/// One more copy of what is in the sandbox of the agent.
pub fn copy(repo: &Repo, base: &str, layer: &Layer) {
    let copied = layer.get_copy("agent").and_then(|diff| save_copy(repo, base, layer, &diff));
    if let Err(why) = copied {
        // It must not get in the way of the agent. The copy before this one is still good.
        let _ = fs::write(layer.folder().join("unfinished-error.txt"), why.to_string());
    }
}

/// Puts this change in the place of the last copy, only if it is whole and does not have the token of the model.
pub fn save_copy(repo: &Repo, base: &str, layer: &Layer, diff: &[u8]) -> Result<()> {
    if save(repo, base, layer, diff, &[("diff", UNFINISHED)])? {
        Ok(())
    } else {
        fail("the token of the model is in it")
    }
}

/// Keeps what the attempt handed in, which is also the last copy: a crash in the checks, which take minutes, must not lose
/// it. `false` if it has the token of the model, and then nothing of it stays.
pub fn save_change(repo: &Repo, base: &str, layer: &Layer, diff: &[u8]) -> Result<bool> {
    save(repo, base, layer, diff, &[("added", "added.txt"), ("diff", CHANGE), ("diff", UNFINISHED)])
}

/// Only what was searched gets to the folder of the run, whole and with these names.
fn save(repo: &Repo, base: &str, layer: &Layer, diff: &[u8], names: &[(&str, &str)]) -> Result<bool> {
    if diff.is_empty() {
        return Ok(true);
    }
    let place = layer.folder().join(SEARCHED);
    let good = || -> Result<bool> {
        fs::create_dir_all(&place)?;
        // In plain text: in the change itself, a file marked as binary would be encoded.
        for (name, text) in [("added", repo.added_by(base, diff, &place)?.as_bytes()), ("diff", diff)] {
            fs::write(place.join(name), text)?;
            if layer.has_token(&place.join(name))? {
                return Ok(false);
            }
        }
        for (from, name) in names {
            fs::copy(place.join(from), place.join(name))?;
            fs::rename(place.join(name), layer.folder().join(name))?;
        }
        Ok(true)
    }();
    let _ = fs::remove_dir_all(&place);
    good
}

/// Why a task whose pull request was closed waits.
pub fn closed(url: &str, issue: u64) -> String {
    format!(
        "{url} was closed without a merge. End the task with: gaia cancel {issue}\nOr start over with: gaia run {issue} \
         --restart"
    )
}

/// Removes the worktrees whose pull requests were merged or closed. A closed one leaves its task to the person. One that
/// cannot be checked, because its project moved or GitHub refused, does not get in the way of the others.
pub fn finished_worktrees(record: &Record) -> Result<()> {
    let state = record.path.parent().unwrap_or(Path::new("")).to_path_buf();
    // A closed one waits, and its worktree may still be there.
    let over = |t: &Task| t.stage == "done" && t.state != "cancelled" && worktree(&state, t).exists();
    for mut t in record.tasks()?.into_iter().filter(over) {
        // The worktree belongs to the last task of the issue.
        if record.latest(&t.repo, t.issue)?.is_some_and(|last| last.id != t.id) {
            continue;
        }
        let repo = Repo((&t.folder).into());
        let removed = github::pull_request(&repo, &t.branch).and_then(|pr| {
            let Some((url, pr)) = pr.filter(|(_, pr)| pr != "OPEN") else { return Ok(()) };
            if pr == "CLOSED" && t.state == "done" {
                (t.state, t.reason) = ("waiting".into(), closed(&url, t.issue));
                record.save(&t)?;
            }
            untouched(&state, record, &t)?;
            repo.remove_worktree(&worktree(&state, &t), &t.branch)
        });
        if let Err(why) = removed {
            eprintln!("The worktree of issue #{} stays: {why}", t.issue);
        }
    }
    Ok(())
}

/// Deletes the copy of the project from older runs, only when Git can make an identical one. Logs are not touched.
pub fn old_copies(state: &Path, record: &Record) -> Result<u64> {
    let mut deleted = 0;
    for (run, folder, commit) in record.runs()?.into_iter().skip(COPIES) {
        let copy = state.join("runs").join(run).join("original.tar");
        let repo = Repo(folder.into());
        if copy.is_file() && repo.has(&commit) && repo.archive(&commit)? == fs::read(&copy)? {
            fs::remove_file(copy)?;
            deleted += 1;
        }
    }
    Ok(deleted)
}

pub fn size(path: &Path) -> u64 {
    let Ok(m) = path.symlink_metadata() else { return 0 };
    let inside = fs::read_dir(path).ok().filter(|_| m.is_dir());
    m.len() + inside.into_iter().flatten().flatten().map(|e| size(&e.path())).sum::<u64>()
}
