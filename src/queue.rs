//! `gaia queue`: does what `gaia run` does with the new approved issues of the listed projects, one at a time, but never
//! gives time and never asks at the terminal. Before them, it goes on with what started.
use crate::config::{self, Personal};
use crate::git::Repo;
use crate::github::{self, Ready};
use crate::record::{Record, Subscription, Task};
use crate::stop::{Phase, Work};
use crate::task::{self, Options};
use crate::{Result, Stop, fail, keep, person, stop};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use std::{collections::BTreeSet, env, path::Path, path::PathBuf};

/// With this many things waiting for the person, no new issue is taken.
const WAITING: usize = 3;

struct Queue {
    record: Record,
    personal: Personal,
    /// Each thing is said once, and why the queue waits, once after each task.
    said: BTreeSet<String>,
    /// The agent was called while there was no recent reading of the subscription.
    blind: bool,
    failures_in_a_row: u8,
    /// Times in a row, until now, that no listed project could be read.
    unread: u8,
    /// Pull requests seen as merged, which does not change anymore.
    merged: BTreeSet<String>,
    /// When it last looked for merges.
    looked: Option<Instant>,
}

pub fn run() -> Result<()> {
    if env::var_os("GAIA_KEYCHAIN").is_some_and(|v| !v.is_empty()) {
        return fail("the queue only uses the subscription. Run it again without GAIA_KEYCHAIN");
    }
    let personal = Personal::load(config::personal_folder())?;
    if personal.projects.is_empty() {
        return fail("no projects: list their folders under `projects` in your config.toml");
    }
    keep::in_place(Work::new(Phase::Queue, 0), || {
        let (state, since) = (config::state_folder()?, SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs());
        let Some(_only) = keep::lock(&state, "queue")? else { return fail("another queue is at work") };
        let (record, said, merged) = (Record::open(&state)?, BTreeSet::new(), BTreeSet::new());
        let mut q =
            Queue { record, personal, said, blind: false, failures_in_a_row: 0, unread: 0, merged, looked: None };
        loop {
            stop::check()?;
            q.look_for_merges()?;
            let next = if let Some(why) = q.held(since)? { Err(why.into()) } else { q.next()? };
            match next {
                Ok(next) => q.start(next)?,
                Err(why) => {
                    q.say(format!("the queue waits: {why}. To end it: gaia stop"));
                    q.back_up();
                    stop::wait(config::poll() * 3)?;
                }
            }
        }
    })
}

impl Queue {
    fn say(&mut self, text: String) {
        if self.said.insert(text.clone()) {
            eprintln!("gaia: {text}");
        }
    }

    /// Also while it only waits, but not each time: it is one question to GitHub for each pull request.
    fn look_for_merges(&mut self) -> Result<()> {
        if self.looked.is_some_and(|at| at.elapsed() < config::poll() * 30) {
            return Ok(());
        }
        let unseen = keep::merges(&self.record, "")?;
        unseen.into_iter().for_each(|why| self.say(why));
        self.looked = Some(Instant::now());
        Ok(())
    }

    /// While it waits, no stage begins, which is when a task does this.
    fn back_up(&mut self) {
        match keep::back_up(&self.record) {
            Ok(()) => self.said.retain(|text| !text.starts_with(keep::NO_BACKUP)),
            Err(why) => self.say(why.to_string()),
        }
    }

    fn end<T>(&self, why: &str) -> Result<T> {
        person::notify(&self.personal, &format!("The queue stopped: {why}"));
        fail(format!("the queue stopped: {why}. See `gaia status`, and start it again with: gaia queue"))
    }

    /// Why nothing new may start now, because of the subscription.
    fn held(&mut self, since: u64) -> Result<Option<&'static str>> {
        let Subscription { five_hour, seven_day, reached, came_back, unknown } = self.record.subscription(since)?;
        if unknown {
            return self.end("the usage limit was reached, and when it comes back is not known");
        }
        // An agent that said when a limit comes back says it again, so going on without a reading does not waste more than
        // one use. Without this, the queue would wait forever for a reading that nobody gives.
        self.blind &= !came_back && (five_hour.is_none() || seven_day.is_none());
        let reasons = [
            (reached, "the usage limit was reached, until it comes back"),
            (five_hour > Some(0.70), "more than 70% of the 5 hour window is used"),
            (seven_day > Some(0.85), "more than 85% of the weekly window is used"),
            (self.blind, "one task started without a recent reading of the subscription, and there is still none"),
        ];
        Ok(reasons.into_iter().find(|(holds, _)| *holds).map(|(_, why)| why))
    }

    /// Another `gaia` works on this issue, and may not have recorded its task yet.
    fn elsewhere(&self, repo: &str, issue: u64) -> Result<bool> {
        Ok(!keep::is_free(&config::state_folder()?, &Task { repo: repo.into(), issue, ..Task::default() }))
    }

    /// Whether this approval is of a task that started and goes on now.
    fn started(&self, one: &Ready) -> Result<bool> {
        let (Ok(issue), false) = (&one.issue, self.elsewhere(&one.repo, one.number)?) else { return Ok(false) };
        let same = |t: &Task| t.title == issue.title && t.request == issue.body;
        let task = self.record.latest(&one.repo, one.number)?.filter(same);
        Ok(task.map(|t| task::goes_on(&self.record, &t)).transpose()?.is_some_and(|why| why.is_none()))
    }

    /// What waits for the person in the listed projects, up to `WAITING`: only the last task of each issue counts.
    fn waiting(&mut self, all: &[Ready], folders: &BTreeSet<PathBuf>) -> Result<Vec<String>> {
        let (mut found, mut seen) = (vec![], BTreeSet::new());
        // An approval that failed before there was a task is a failure too.
        for one in all {
            if self.record.latest(&one.repo, one.number)?.is_none() && self.record.refused(one)?.is_some() {
                found.push(format!("#{} of {}", one.number, one.repo));
            }
        }
        for t in self.record.tasks()? {
            let listed = folders.contains(Path::new(&t.folder)) || all.iter().any(|one| one.repo == t.repo);
            if !listed || found.len() >= WAITING || !seen.insert((t.repo.clone(), t.issue)) || t.state == "cancelled" {
                continue;
            }
            let waits = match &t.pr {
                None => ["waiting", "failed", "stopped"].contains(&t.state.as_str()) || t.cut_twice(),
                Some(url) if self.merged.contains(url) => false,
                // The address is whole, so any folder is good, and the one of the task may have moved.
                Some(url) => match keep::view(&self.record, &Repo(".".into()), url) {
                    Ok(pr) if pr.state == "MERGED" => !self.merged.insert(url.clone()),
                    Ok(_) => true,
                    Err(why) => {
                        self.say(format!("{url} could not be read, so it counts as open: {why}"));
                        true
                    }
                },
            };
            // One without a pull request that is at work in another terminal waits for nobody.
            if waits && (t.pr.is_some() || !self.elsewhere(&t.repo, t.issue)?) {
                found.push(format!("#{} of {}", t.issue, t.repo));
            }
        }
        Ok(found)
    }

    /// The next issue, or why there is none.
    fn next(&mut self) -> Result<std::result::Result<Ready, String>> {
        let (mut all, mut read, mut folders) = (vec![], false, BTreeSet::new());
        let label = self.personal.ready_label.clone().unwrap_or("ready".into());
        for folder in self.personal.projects.clone() {
            // A path that is not whole must not depend on the project before it.
            let there = env::set_current_dir(Path::new("/").join(&folder)).map_err(Stop::from);
            let found = there.and_then(|()| {
                let repo = Repo::here()?;
                folders.insert(repo.0.clone());
                github::ready_issues(&repo, &label)
            });
            match found {
                Ok(found) => {
                    all.extend(found);
                    read = true;
                }
                Err(why) => self.say(format!("the project {folder} could not be read, so it was left out: {why}")),
            }
        }
        self.unread = if read { 0 } else { self.unread + 1 };
        if self.unread > 0 && self.unread + self.failures_in_a_row >= 2 {
            return self.end("no listed project could be read, as without internet");
        }
        if !read {
            return Ok(Err("no listed project could be read".into()));
        }
        all.sort_by(|a, b| (&a.at, &a.repo, a.number).cmp(&(&b.at, &b.repo, b.number)));
        for i in 0..all.len() {
            if self.started(&all[i])? {
                return Ok(Ok(all.swap_remove(i)));
            }
        }
        for i in 0..all.len() {
            let one = &all[i];
            match self.skips(one)? {
                None => {
                    let waiting = self.waiting(&all, &folders)?;
                    if waiting.len() < WAITING {
                        return Ok(Ok(all.swap_remove(i)));
                    }
                    let (many, what) = (waiting.len(), waiting.join(", "));
                    return Ok(Err(format!("{many} things wait for you, so no new issue is taken: {what}")));
                }
                Some(why) if !why.is_empty() => {
                    self.say(format!("issue #{} of {} was skipped: {why}", one.number, one.repo))
                }
                _ => (),
            }
        }
        Ok(Err("there is no new issue".into()))
    }

    /// Why this approval does not start a task. Empty if there is nothing to say.
    fn skips(&self, one: &Ready) -> Result<Option<String>> {
        let Ready { repo, number, folder, issue, .. } = one;
        let issue = match issue {
            Ok(issue) => issue,
            Err(why) => return Ok(Some(format!("it {why}"))),
        };
        // A task with the approved text only exists if `gaia run` began it after the refusal, so what counts is how it is.
        let began = |t: Task| t.title == issue.title && t.request == issue.body;
        if let Some(why) = self.record.refused(one)?
            && !self.record.latest(repo, *number)?.is_some_and(began)
        {
            return Ok(Some(format!("no task began the last time. To try again, approve it again. {why}")));
        }
        if self.elsewhere(repo, *number)? {
            return Ok(Some("another gaia is at work on it".into()));
        }
        let Some(t) = self.record.latest(repo, *number)? else { return Ok(None) };
        let changed = t.title != issue.title || t.request != issue.body;
        let again = changed && t.state != "stopped" && t.state != "cancelled";
        if let Some(url) = t.pr.as_ref().filter(|_| again) {
            match keep::view(&self.record, &Repo(folder.clone()), url) {
                Ok(pr) if pr.state == "MERGED" => return Ok(None),
                Ok(_) => (),
                Err(why) => return Ok(Some(format!("{url} could not be read: {why}"))),
            }
        }
        let state = || format!("its task is {}. See, in {}: gaia status {number}", t.state, folder.display());
        Ok(Some(match changed {
            true => state(),
            false if t.state == "done" => String::new(),
            false => task::goes_on(&self.record, &t)?.unwrap_or_else(state),
        }))
    }

    /// Runs the task until it ends or waits. An error is what stops the queue.
    fn start(&mut self, one: Ready) -> Result<()> {
        let Ready { repo, number, folder, .. } = &one;
        self.said.retain(|text| !text.starts_with("the queue waits"));
        env::set_current_dir(folder)?;
        let (started, before) = (self.started(&one)?, self.record.latest(repo, *number)?.map(|t| t.id));
        // The uses of the agent that said what paid for them. A task that goes on may already have some.
        let used =
            |record: &Record, id| Ok::<_, Stop>(record.history(id)?.iter().filter(|s| s.paid_by.is_some()).count());
        let used_before = before.filter(|_| started).map(|id| used(&self.record, id)).transpose()?.unwrap_or(0);
        say!("\nThe queue {} issue #{number} of {repo}", if started { "goes on with" } else { "takes" });
        stop::now(|| Ok(()), |w| *w = Work::new(Phase::Starting, *number))?;
        let result = task::run_in_place(Options { issue: *number, unattended: true, ..Options::default() });
        if matches!(result, Err(Stop::Asked)) {
            return result.map(|_| ());
        }
        stop::now(|| Ok(()), |w| *w = Work::new(Phase::Queue, 0))?;
        let why = result.as_ref().err().map(Stop::to_string).unwrap_or_default();
        let task = self.record.latest(repo, *number)?.filter(|t| started || Some(t.id) != before);
        // It ended before its first stage, which is what says how it ended. As it is, it would be taken again and again.
        let again = task.as_ref().filter(|_| result.is_err()).map(|t| task::goes_on(&self.record, t)).transpose()?;
        let stuck = again.is_some_and(|why| why.is_none());
        // What failed is not about the task, so it stays as it was. Each start of the queue tries it once.
        if stuck && matches!(result, Err(Stop::Around(_) | Stop::Failed(_))) && !self.elsewhere(repo, *number)? {
            return self.end(&format!(
                "issue #{number} of {repo} could not go on, and its task was left as it was: {why}. To give up on it, in {}: \
                 gaia cancel {number}",
                folder.display()
            ));
        }
        if result.is_err() {
            eprintln!("gaia: issue #{number} of {repo}, in {}: {why}", folder.display());
            // What this one had is free by now, so the task in the record is not of this one.
            if self.elsewhere(repo, *number)? {
                return Ok(());
            }
            if stuck || task.is_none() {
                person::notify(&self.personal, &format!("Issue #{number} waits for you: {why}"));
            }
        }
        let failed = if let Some(mut t) = task {
            if stuck {
                (t.state, t.kind, t.reason) = ("failed".into(), result.as_ref().err().map(Stop::kind), why);
                self.record.save(&t)?;
            }
            // Only known if the agent was called.
            self.blind |= used(&self.record, t.id)? > used_before;
            // A question, or something to see in an open pull request, is not a failure.
            let asks = t.pr.is_some() || self.record.questions(t.id)?.iter().any(|q| q.answer.is_none());
            t.state == "failed" || t.state == "stopped" || t.state == "waiting" && !asks
        } else {
            self.record.refuse(&one, &why)?;
            // What waits is about this issue alone, such as a secret in its text, and says nothing about the next one.
            if matches!(result, Err(Stop::Waiting(..))) {
                return Ok(());
            }
            result.is_err()
        };
        self.failures_in_a_row = if failed { self.failures_in_a_row + 1 } else { 0 };
        if self.failures_in_a_row == 2 { self.end("two tasks failed in a row") } else { Ok(()) }
    }
}
