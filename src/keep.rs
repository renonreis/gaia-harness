//! What stays on this computer and for how long. The record and the logs stay; copies of the project and worktrees go.
use crate::git::Repo;
use crate::record::{Record, Task};
use crate::{Result, github};
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};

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
pub fn discard(state: &Path, record: &Record, t: &mut Task, state_name: &str, reason: &str) -> Result<()> {
    Repo((&t.folder).into()).remove_worktree(&worktree(state, t), &t.branch)?;
    (t.state, t.reason) = (state_name.into(), reason.into());
    record.save(t)
}

/// Something in the worktree that is not on GitHub.
pub fn unsent(state: &Path, t: &Task) -> Result<bool> {
    let path = worktree(state, t);
    if !path.exists() {
        return Ok(false);
    }
    let w = Repo(path);
    let head = w.text(&["rev-parse", "HEAD"])?;
    let at_base = head == t.base_commit;
    Ok(!w.text(&["status", "--porcelain"])?.is_empty() || (!at_base && Some(head) != t.head))
}

/// Removes the worktrees whose pull requests were merged or closed.
pub fn finished_worktrees(record: &Record) -> Result<()> {
    let state = record.path.parent().unwrap_or(Path::new("")).to_path_buf();
    for t in record.tasks()?.iter().filter(|t| t.state == "done" && worktree(&state, t).exists()) {
        let repo = Repo((&t.folder).into());
        let open = |s: &(String, String)| s.1 == "OPEN";
        if github::pull_request(&repo, &t.branch)?.as_ref().is_none_or(open) {
            continue;
        }
        if unsent(&state, t)? {
            eprintln!("{} has changes that were not sent; keeping it", worktree(&state, t).display());
            continue;
        }
        repo.remove_worktree(&worktree(&state, t), &t.branch)?;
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
