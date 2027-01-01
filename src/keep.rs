//! What stays on this computer and for how long. The record stays. Copies of the project and worktrees go, and old logs are
//! compressed. Only the person deletes logs, with `gaia clean --yes`.
use crate::config::Personal;
use crate::git::{Changed, Repo};
use crate::github::{End, PullRequest};
use crate::layer::{self, Done, Layer};
use crate::progress::Waiting;
use crate::record::{Record, Task};
use crate::stop::{Phase, Work};
use crate::{Kind, Result, Stop, cmd, config, fail, github, private, stop};
use std::collections::BTreeSet;
use std::fs::{self, File, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Runs that keep their copy of the project.
const COPIES: usize = 20;

/// Runs whose logs are not compressed.
const PLAIN: usize = 20;

/// Years after the end of a run until the person may delete its logs.
pub const YEARS: u32 = 3;

/// Copies of the record that stay.
const BACKUPS: usize = 7;

/// How many `gaia` may use the sandboxes at the same time.
const PLACES: usize = 2;

/// The locks of a `gaia` at work. The system releases them when it ends, even in a crash.
pub struct Place {
    _held: Vec<File>,
    /// What another one that was already at work is doing.
    pub other: Option<Work>,
}

pub(crate) fn open(path: &Path) -> Result<File> {
    private::folder(path.parent().unwrap_or(path))?;
    Ok(private::options().read(true).append(true).open(path)?)
}

/// `None` if another process has it. Asked twice: `gaia status` has it for an instant, to look.
fn take(path: &Path, how: fn(&File) -> std::result::Result<(), TryLockError>) -> Result<Option<File>> {
    let file = open(path)?;
    let first = how(&file);
    if matches!(first, Err(TryLockError::WouldBlock)) {
        thread::sleep(Duration::from_millis(50));
    }
    match if first.is_ok() { first } else { how(&file) } {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// A version from before two tasks could run holds this file alone, so it does not start while any of these is at work,
/// and none of these starts while it is.
pub fn with_others(state: &Path) -> Result<File> {
    let wait =
        "an earlier version of gaia is at work, and it does not know how to share. Run it again when that one ends";
    take(&state.join("lock"), File::try_lock_shared)?.map_or_else(|| fail(wait), Ok)
}

/// Does this work in one of the places, and leaves written there whether it ended by itself.
pub fn in_place<T>(mut work: Work, does: impl FnOnce() -> Result<T>) -> Result<T> {
    let state = config::state_folder()?;
    work.size = Personal::load(config::personal_folder())?.size();
    let size = work.size.clone();
    let place = place(&state, work)?;
    let room = place.other.as_ref().map_or(Ok(()), |other| layer::fits(&state, &size, &other.size));
    let result = room.and_then(|()| does());
    if !matches!(result, Err(Stop::Asked)) {
        // What it did is worth more than a note about it.
        let _ = stop::now(|| Ok(()), |w| w.phase = Phase::Ended);
    }
    result
}

/// Held for an instant by who takes a place, looks at the places or writes in one.
pub fn door(locks: &Path) -> Result<File> {
    let door = open(&locks.join("door"))?;
    door.lock()?;
    Ok(door)
}

/// One of the places, for what uses sandboxes and the subscription.
fn place(state: &Path, work: Work) -> Result<Place> {
    let others = with_others(state)?;
    // One at a time from here, so that looking at a place does not make it seem taken.
    let _door = door(&state.join("locks"))?;
    let (mut mine, mut taken) = (None, vec![]);
    for n in 0..PLACES {
        let path = state.join(format!("locks/place-{n}"));
        match take(&path, File::try_lock)? {
            Some(file) => mine = mine.or(Some((path, file))),
            None => taken.push(fs::read_to_string(path)?),
        }
    }
    // Only now: `gaia stop` looks at the places after its request is there, so one of the two sees the other.
    if stop::requested(state)? {
        return fail("`gaia stop` is at work, so nothing was started. Run it again when it ends");
    }
    let Some((path, file)) = mine else {
        return fail(format!("{PLACES} are already at work; see `gaia status`. Run it again when one of them ends"));
    };
    // The images, the files of the sandbox and the record are the same for both.
    let mut other = None;
    for text in taken {
        // What it is doing comes after its version.
        let (version, work) = text.split_once('\n').unwrap_or((&text, ""));
        if version != crate::version() {
            return fail(format!("another version of gaia is at work, {version}. Run it again when that one ends"));
        }
        other = Some(serde_json::from_str(work)?);
    }
    stop::begin(path, work)?;
    stop::look(state);
    Ok(Place { _held: vec![others, file], other })
}

/// What the lock of a task says while it is held only to clean up what a dead `gaia` left.
const CLEANING: &str = "cleaning";

/// The lock of a task, or of the review of files. `None` if another `gaia` is working on it. A cleanup is waited for.
pub fn lock(state: &Path, name: &str) -> Result<Option<File>> {
    let path = state.join("locks").join(name);
    let mut said = false;
    loop {
        if let Some(file) = take(&path, File::try_lock)? {
            private::write(&path, "")?;
            return Ok(Some(file));
        }
        if fs::read_to_string(&path)? != CLEANING {
            return Ok(None);
        }
        if !said {
            eprintln!("gaia: waiting for another gaia that is cleaning up what is of this issue");
            said = true;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// The names of the locks that something at work holds, for `gaia stop`.
pub fn at_work(state: &Path) -> Result<Vec<String>> {
    // Whoever is still at the door may be refused, and then it was never at work.
    let _door = door(&state.join("locks"))?;
    let mut all = vec![];
    if take(&state.join("lock"), File::try_lock_shared)?.is_none() {
        all.push("an earlier version of gaia".into());
    }
    for folder in ["locks", "reviews/locks"] {
        for file in fs::read_dir(state.join(folder)).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            // Asked once: what is seen here may end in an instant.
            if name == "stop" || name == "door" || open(&file.path())?.try_lock().is_ok() {
                continue;
            }
            match fs::read_to_string(file.path())? {
                text if text == CLEANING => (),
                _ => all.push(name),
            }
        }
    }
    Ok(all)
}

/// For what only looks. The lock of a version that did not share says that some task is at work, not which.
pub fn is_free(state: &Path, t: &Task) -> bool {
    let shared = |path: PathBuf| open(&path).is_ok_and(|file| file.try_lock_shared().is_ok());
    let own = state.join("locks").join(name(&t.repo, t.issue));
    shared(state.join("lock")) && (shared(own.clone()) || fs::read_to_string(own).is_ok_and(|text| text == CLEANING))
}

/// The name of an issue, for its lock and its worktree.
pub fn name(repo: &str, issue: u64) -> String {
    format!("{}-{issue}", repo.replace('/', "-"))
}

/// Keeps a task from starting while something of it is cleaned up.
pub struct Free {
    _lock: Option<File>,
}

/// Whether a cleanup may touch what is of this task: it is the one of this process, or nobody is working on it.
fn free(state: &Path, mine: &str, name: &str) -> Result<Option<Free>> {
    if mine == name {
        return Ok(Some(Free { _lock: None }));
    }
    let path = state.join("locks").join(name);
    let Some(file) = take(&path, File::try_lock)? else { return Ok(None) };
    private::write(&path, CLEANING)?;
    Ok(Some(Free { _lock: Some(file) }))
}

/// The same for what is of a run. One that is not in the record is of no task.
pub fn free_run(state: &Path, record: &Record, mine: &str, run: &str) -> Result<Option<Free>> {
    let owner = record.owner(run)?;
    owner.map_or(Ok(Some(Free { _lock: None })), |(repo, issue)| free(state, mine, &name(&repo, issue)))
}

pub fn worktree(state: &Path, t: &Task) -> PathBuf {
    state.join("worktrees").join(name(&t.repo, t.issue))
}

/// Ends a task and removes its worktree and local branch. The change stays in the logs, and what was sent stays sent.
/// If the person worked there, everything stays where it is.
pub fn discard(
    state: &Path,
    record: &Record,
    t: &mut Task,
    state_name: &str,
    kind: impl Into<Option<Kind>>,
    reason: &str,
) -> Result<()> {
    match untouched(state, record, t) {
        Ok(()) => Repo((&t.folder).into()).remove_worktree(&worktree(state, t), &t.branch)?,
        Err(why) => eprintln!("{why}"),
    }
    (t.state, t.kind, t.reason) = (state_name.into(), kind.into(), reason.into());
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
    let ignored = w.ignored()?;
    let mut what = vec![];
    if !saved.into_iter().chain(known).any(|tree| tree == now) {
        what.push("changes that gaia did not make".to_string());
    }
    if !ignored.is_empty() {
        let names: Vec<_> = ignored.iter().take(5).map(|p| cmd::name(p)).collect();
        let more = if ignored.len() > 5 { format!(" and {} more", ignored.len() - 5) } else { String::new() };
        what.push(format!("files that Git ignores and gaia did not make: {}{more}", names.join(", ")));
    }
    if what.is_empty() {
        return Ok(());
    }
    Err(Stop::Waiting(
        Kind::Other,
        format!(
            "{} has {}. Save them somewhere else, or lose them with: gaia cancel {} --force",
            w.0.display(),
            what.join(", and "),
            t.issue
        ),
    ))
}

/// The worktree of the task with this change in it, and nothing else.
pub fn prepare(state: &Path, record: &Record, t: &Task, diff: &[u8]) -> Result<(Repo, Vec<Changed>)> {
    untouched(state, record, t)?;
    let path = worktree(state, t);
    private::folder(path.parent().unwrap_or(&path))?;
    let w = Repo((&t.folder).into()).worktree(&path, &t.branch, &t.base_commit)?;
    let files = w.apply(&t.base_commit, diff);
    // Git creates them as any other file, and the setting that would change it also counts for the project itself.
    private::fix(&path);
    let files = files?;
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
pub fn not_searched(state: &Path, record: &Record, mine: &str) -> Result<()> {
    for run in fs::read_dir(state.join("runs")).into_iter().flatten() {
        let run = run?;
        let place = run.path().join(SEARCHED);
        if place.exists()
            && let Some(_free) = free_run(state, record, mine, &run.file_name().to_string_lossy())?
            && place.exists()
        {
            fs::remove_dir_all(place)?;
        }
    }
    Ok(())
}

/// Runs `work` while keeping a copy, from time to time, of what the agent wrote in its sandbox.
pub fn while_copying<T>(repo: &Repo, base: &str, layer: &Layer, work: impl FnOnce() -> T) -> T {
    let over = AtomicBool::new(false);
    layer.unsaved.store(true, Ordering::Relaxed);
    thread::scope(|s| {
        s.spawn(|| {
            let mut last = Instant::now();
            while !over.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(100).min(config::copy_every()));
                let asked = stop::asked();
                if asked || last.elapsed() >= config::copy_every() {
                    let copied = copy(repo, base, layer);
                    last = Instant::now();
                    if asked {
                        let old = "gaia: the last copy could not be made, and the one before it stays";
                        let _ = copied.map_err(|why| eprintln!("{old}: {why}"));
                        return layer.unsaved.store(false, Ordering::Relaxed);
                    }
                }
            }
        });
        let _done = Done(&over);
        work()
    })
}

/// One more copy of what is in the sandbox of the agent.
pub fn copy(repo: &Repo, base: &str, layer: &Layer) -> Result<()> {
    let copied = layer.get_copy("agent").and_then(|diff| save_copy(repo, base, layer, &diff));
    if let Err(why) = &copied {
        // It must not get in the way of the agent. The copy before this one is still good.
        let _ = private::write(&layer.folder().join("unfinished-error.txt"), why.to_string());
    }
    copied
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
    let clean = save(repo, base, layer, diff, &[("added", "added.txt"), ("diff", CHANGE), ("diff", UNFINISHED)])?;
    layer.unsaved.fetch_and(!clean, Ordering::Relaxed);
    Ok(clean)
}

/// An error if the change writes over settings or hooks that the project has, and that no sandbox gets.
pub fn seen(repo: &Repo, base: &str, diff: &[u8], next: &str) -> Result<()> {
    let unseen = repo.unseen(base, diff)?;
    if unseen.is_empty() {
        return Ok(());
    }
    let names: Vec<_> = unseen.iter().map(|p| cmd::name(p)).collect();
    Err(Stop::Waiting(
        Kind::Gate,
        format!(
            "the change writes over {}, which the project already has. They stay out of every \
         sandbox, so no agent saw what they say. {next}",
            names.join(", ")
        ),
    ))
}

/// Only what was searched gets to the folder of the run, whole and with these names.
fn save(repo: &Repo, base: &str, layer: &Layer, diff: &[u8], names: &[(&str, &str)]) -> Result<bool> {
    if diff.is_empty() {
        return Ok(true);
    }
    let place = layer.folder().join(SEARCHED);
    let good = || -> Result<bool> {
        private::folder(&place)?;
        // In plain text: in the change itself, a file marked as binary would be encoded.
        for (name, text) in [("added", repo.added_by(base, diff, &place)?.as_bytes()), ("diff", diff)] {
            private::write(&place.join(name), text)?;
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

/// The pull request as it is now. A merge that is seen here goes to the record.
pub fn view(record: &Record, repo: &Repo, url: &str) -> Result<PullRequest> {
    let pr = github::view(repo, url)?;
    pr.merge.iter().try_for_each(|merge| record.save_merge(url, merge))?;
    Ok(pr)
}

/// Whether `gaia` sent the commit of this task and did not write down its pull request, which may have been opened.
fn unsaved(t: &Task) -> bool {
    t.pr.is_none() && t.head.is_some() && !t.is_over()
}

/// Finds the merge of a pull request that `gaia` opened right before it died, without time to write its address down. Anyone
/// may use the name of the branch, so it only counts if its last commit is the one that `gaia` sent. Nobody else may be
/// working on the task.
pub fn unsaved_merge(record: &Record, repo: &Repo, t: &mut Task) -> Result<()> {
    if !unsaved(t) {
        return Ok(());
    }
    let Some((url, _)) = github::pull_request(repo, &t.branch)?.filter(|(_, state)| state == "MERGED") else {
        return Ok(());
    };
    let pr = github::view(repo, &url)?;
    if let Some(merge) = pr.merge.filter(|_| t.head.as_ref() == Some(&pr.head)) {
        t.pr = Some(url.clone());
        record.save(t)?;
        record.save_merge(&url, &merge)?;
        t.merge = Some(merge);
    }
    Ok(())
}

/// How a merge leaves a task.
pub fn end_merged(record: &Record, t: &mut Task) -> Result<()> {
    (t.state, t.stage) = ("done".into(), "done".into());
    (t.kind, t.reason) = (None, String::new());
    record.save(t)
}

/// Asks GitHub about each pull request whose merge is not in the record, and ends the tasks of the merged ones. One that was
/// given up on stays so. One that was done waits if its pull request was closed without a merge, also for the second time.
/// The task of this process, and one that another `gaia` is working on, only get the merge.
/// Says what could not be seen, which does not get in the way of the others.
pub fn merges(record: &Record, mine: &str) -> Result<Option<String>> {
    let state = record.path.parent().unwrap_or(Path::new(""));
    let unknown = |t: &Task| t.merge.as_ref().is_none_or(|m| m.commit.is_none());
    let asked: BTreeSet<_> = record.tasks()?.into_iter().filter(unknown).filter_map(|t| t.pr).collect();
    let (mut unseen, mut closed_ones) = (vec![], BTreeSet::new());
    for url in asked {
        stop::check()?;
        match github::end(&Repo(".".into()), &url) {
            Ok(Some(End::Merged(merge))) => record.save_merge(&url, &merge)?,
            Ok(Some(End::Closed)) => drop(closed_ones.insert(url)),
            Ok(None) => (),
            Err(why) => unseen.push((url, why)),
        }
    }
    for t in record.tasks()?.into_iter().filter(unsaved) {
        stop::check()?;
        let name = name(&t.repo, t.issue);
        if name == mine {
            continue;
        }
        let Some(_free) = free(state, mine, &name)? else { continue };
        // Read again: until now, it could change.
        let Some(mut t) = record.tasks()?.into_iter().find(|now| now.id == t.id) else { continue };
        if let Err(why) = unsaved_merge(record, &Repo((&t.folder).into()), &mut t) {
            unseen.push((format!("the one of the branch {}", t.branch), why));
        }
    }
    let ends = |t: &Task| t.merge.is_some() && !t.is_over();
    for t in record.tasks()?.into_iter().filter(ends) {
        let name = name(&t.repo, t.issue);
        if name == mine {
            continue;
        }
        let Some(_free) = free(state, mine, &name)? else { continue };
        // Read again: until now, it could change.
        let Some(mut t) = record.tasks()?.into_iter().find(|now| now.id == t.id && ends(now)) else { continue };
        end_merged(record, &mut t)?;
        let url = t.pr.unwrap_or_default();
        say!("Issue #{} of {}: the pull request was merged, so the task is done. {url}", t.issue, t.repo);
    }
    let wrong =
        |t: &Task| t.state == "done" && t.merge.is_none() && t.pr.as_ref().is_some_and(|url| closed_ones.contains(url));
    for t in record.tasks()?.into_iter().filter(wrong) {
        let name = name(&t.repo, t.issue);
        if name == mine {
            continue;
        }
        let Some(_free) = free(state, mine, &name)? else { continue };
        // One that an adjustment or a new task followed stays done. Read again: until now, it could change.
        let last = record.latest(&t.repo, t.issue)?.filter(|last| last.id == t.id && wrong(last));
        let Some(mut t) = last else { continue };
        let url = t.pr.clone().unwrap_or_default();
        // Asked again too: the person may have opened it, and the task ended after that.
        if !matches!(github::end(&Repo(".".into()), &url), Ok(Some(End::Closed))) {
            continue;
        }
        (t.state, t.kind, t.reason) = ("waiting".into(), Some(Kind::Other), closed(&url, t.issue));
        record.save(&t)?;
        say!("Issue #{} of {}: the pull request was closed without a merge, so the task waits. {url}", t.issue, t.repo);
    }
    Ok(unseen.first().map(|(url, why)| {
        let many = unseen.len();
        format!("could not see if {many} pull request(s) were merged, such as {url}: {why}")
    }))
}

/// Removes the worktrees whose pull requests were merged or closed. A closed one leaves its task to the person. One that
/// cannot be checked, because its project moved or GitHub refused, does not get in the way of the others.
pub fn finished_worktrees(record: &Record, mine: &str) -> Result<()> {
    let state = record.path.parent().unwrap_or(Path::new("")).to_path_buf();
    // A closed one waits, and its worktree may still be there.
    let over = |t: &Task| t.stage == "done" && t.state != "cancelled" && worktree(&state, t).exists();
    for t in record.tasks()?.into_iter().filter(over) {
        let Some(_free) = free(&state, mine, &name(&t.repo, t.issue))? else { continue };
        // The worktree belongs to the last task of the issue. Read again: until now, it could change.
        let last = record.latest(&t.repo, t.issue)?.filter(|last| last.id == t.id && over(last));
        let Some(mut t) = last else { continue };
        let repo = Repo((&t.folder).into());
        let removed = github::pull_request(&repo, &t.branch).and_then(|pr| {
            let Some((url, pr)) = pr.filter(|(_, pr)| pr != "OPEN") else { return Ok(()) };
            if pr == "CLOSED" && t.state == "done" {
                (t.state, t.kind, t.reason) = ("waiting".into(), Some(Kind::Other), closed(&url, t.issue));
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

/// Deletes the copy of the project from older runs, only when Git can make an identical one. Logs are not touched here.
pub fn old_copies(state: &Path, record: &Record, mine: &str) -> Result<u64> {
    let mut deleted = 0;
    for (run, folder, commit) in record.runs()?.into_iter().skip(COPIES) {
        let copy = state.join("runs").join(&run).join("original.tar");
        if !copy.is_file() {
            continue;
        }
        let Some(_free) = free_run(state, record, mine, &run)? else { continue };
        let repo = Repo(folder.into());
        // Until the lock, another one could delete it.
        if copy.is_file() && repo.has(&commit) {
            let old = fs::read(&copy)?;
            if repo.archive(&commit)? == old || repo.whole_archive(&commit)? == old {
                fs::remove_file(copy)?;
                deleted += 1;
            }
        }
    }
    Ok(deleted)
}

/// Copies the record to `backups/`, next to it, if the last copy is from 24 hours ago or more, and deletes the oldest ones.
/// The error is only for the person to read: the work goes on without the copy.
pub fn back_up(record: &Record) -> Result<()> {
    let folder = record.path.parent().unwrap_or(Path::new("")).join("backups");
    copy_record(record, &folder).map_err(|why| {
        Stop::Failed(format!("{NO_BACKUP} to {}, and the work goes on without it: {why}", folder.display()))
    })
}

/// How the error of `back_up` starts.
pub const NO_BACKUP: &str = "the record could not be copied";

fn copy_record(record: &Record, folder: &Path) -> Result<()> {
    // Another gaia is doing this right now. The lock is not with the others, which say what is at work.
    let Some(_only) = take(&folder.join("lock"), File::try_lock)? else { return Ok(()) };
    let [day_ago, now, in_a_day] = record.copy_names()?;
    let mut copies = backups(folder)?;
    // One from much later was made with a wrong clock, and must not hold the next ones until then.
    if copies.iter().any(|name| *name > day_ago && *name < in_a_day) {
        return Ok(());
    }
    let new = folder.join("gaia-unfinished.db");
    // What a gaia that died in the middle left, before the copy, and what a failure leaves, after it.
    let clean = || [&new, &folder.join("gaia-unfinished.db-journal")].into_iter().try_for_each(|path| gone(path));
    clean()?;
    if let Err(why) = record.copy_to(&new).and_then(|()| Ok(fs::rename(&new, folder.join(&now))?)) {
        let _ = clean();
        return Err(why);
    }
    // Only now, with a good copy in its place on the disk, the old ones may go.
    File::open(folder)?.sync_all()?;
    copies.sort_unstable_by(|a, b| b.cmp(a));
    copies.iter().skip(BACKUPS - 1).try_for_each(|name| gone(&folder.join(name)))
}

fn gone(file: &Path) -> Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != ErrorKind::NotFound => fail(format!("{} could not be deleted: {e}", file.display())),
        _ => Ok(()),
    }
}

/// The copies that `gaia` made, by their exact names. Anything else there is of the person.
fn backups(folder: &Path) -> Result<Vec<String>> {
    let mut all = vec![];
    for file in fs::read_dir(folder)? {
        let file = file?;
        let name = file.file_name().to_string_lossy().into_owned();
        let date = name.strip_prefix("gaia-").and_then(|n| n.strip_suffix(".db")).unwrap_or_default().as_bytes();
        let digits = |part: &[u8]| part.iter().all(u8::is_ascii_digit);
        if date.len() == 15
            && digits(&date[..8])
            && date[8] == b'-'
            && digits(&date[9..])
            && file.file_type()?.is_file()
        {
            all.push(name);
        }
    }
    Ok(all)
}

/// After the name of a log that is compressed.
const PACKED: &str = ".gz";
/// After the name of one that is still being written.
const PART: &str = ".gz.part";

/// What an agent, a check or an installation printed. Changes, reviews and requests are not logs: tasks still read them.
fn is_log(name: &str) -> bool {
    name == "events.jsonl" || name.ends_with(".log") || ["agent-errors.txt", "measure-errors.txt"].contains(&name)
}

fn with_end(log: &Path, end: &str) -> PathBuf {
    let mut name = log.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// The logs in the folder of a run, compressed or not.
pub fn logs(run: &Path) -> Vec<PathBuf> {
    let files = fs::read_dir(run).into_iter().flatten().flatten();
    let files = files.filter(|e| e.file_type().is_ok_and(|kind| kind.is_file()));
    let known = |name: &str| is_log(name.strip_suffix(PART).or(name.strip_suffix(PACKED)).unwrap_or(name));
    files.filter(|e| e.file_name().to_str().is_some_and(known)).map(|e| e.path()).collect()
}

/// The logs of a run that are not compressed. An empty one would only grow.
fn plain_logs(run: &Path) -> Vec<PathBuf> {
    let plain = |log: &PathBuf| log.file_name().and_then(|n| n.to_str()).is_some_and(is_log) && size(log) > 0;
    logs(run).into_iter().filter(plain).collect()
}

/// What is in a log, compressed or not. `None` if it was deleted or cannot be read.
pub fn read_log(log: &Path) -> Option<Vec<u8>> {
    // In this order: a log only loses its original after the compressed one is there.
    fs::read(log).ok().or_else(|| unpacked(&fs::read(with_end(log, PACKED)).ok()?).ok())
}

fn unpacked(packed: &[u8]) -> Result<Vec<u8>> {
    cmd::ok(cmd::new("gzip").arg("-dc"), packed)
}

/// Puts a compressed log in the place of the original, only after seeing that nothing of it is lost.
fn compress(log: &Path) -> Result<()> {
    let text = fs::read(log)?;
    let packed = cmd::ok(cmd::new("gzip").arg("-c"), &text)?;
    if unpacked(&packed)? != text {
        return fail("what gzip wrote is not the same as the log");
    }
    let part = with_end(log, PART);
    let written = || -> Result<()> {
        private::write(&part, &packed)?;
        File::open(&part)?.sync_all()?;
        Ok(fs::rename(&part, with_end(log, PACKED))?)
    }();
    if written.is_err() {
        let _ = fs::remove_file(part);
    }
    written?;
    Ok(fs::remove_file(log)?)
}

/// Compresses the logs of older runs. One that cannot be compressed stays as it is, and no failure gets in the way of
/// the task: it is only said.
pub fn old_logs(state: &Path, record: &Record, mine: &str) {
    let _waiting = Waiting::on("Compressing old logs");
    let (mut stay, mut why) = (0, None);
    let mut all = || -> Result<()> {
        for (run, ..) in record.runs()?.into_iter().skip(PLAIN) {
            let folder = state.join("runs").join(&run);
            if plain_logs(&folder).is_empty() {
                continue;
            }
            let Some(_free) = free_run(state, record, mine, &run)? else { continue };
            for log in plain_logs(&folder) {
                // `gaia stop` does not wait for this. The next run goes on with it.
                if stop::asked() {
                    return Ok(());
                }
                if let Err(e) = compress(&log) {
                    stay += 1;
                    why.get_or_insert(e);
                }
            }
        }
        Ok(())
    };
    if let Err(e) = all() {
        eprintln!("gaia: old logs could not be compressed: {e}");
    }
    if let Some(why) = why {
        eprintln!("gaia: {stay} old log(s) could not be compressed and stay as they are: {why}");
    }
}

/// Deletes the logs of a run that the record says may go, and returns their size. `None` if its issue is being worked on,
/// or if its task went on until now.
pub fn delete_logs(state: &Path, record: &Record, run: &str) -> Result<Option<u64>> {
    let Some(_free) = free_run(state, record, "", run)? else { return Ok(None) };
    // Read again: until the lock, its task could change.
    if !record.finished_runs(YEARS)?.iter().any(|old| old.run == run) {
        return Ok(None);
    }
    let mut deleted = 0;
    for log in logs(&state.join("runs").join(run)) {
        let bytes = size(&log);
        fs::remove_file(log)?;
        deleted += bytes;
    }
    Ok(Some(deleted))
}

pub fn size(path: &Path) -> u64 {
    let Ok(m) = path.symlink_metadata() else { return 0 };
    let inside = fs::read_dir(path).ok().filter(|_| m.is_dir());
    m.len() + inside.into_iter().flatten().flatten().map(|e| size(&e.path())).sum::<u64>()
}
