//! `gaia queue`: does what `gaia run` does with the new approved issues of the listed projects, one at a time, but never
//! gives time and never asks at the terminal.
use crate::config::{self, Personal};
use crate::git::Repo;
use crate::github::{self, Ready};
use crate::record::{Record, Task};
use crate::stop::{Phase, Work};
use crate::task::{self, Options};
use crate::{Result, Stop, fail, keep, person, stop};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{collections::BTreeSet, env, path::Path};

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
        let (record, said) = (Record::open(&state)?, BTreeSet::new());
        let mut q = Queue { record, personal, said, blind: false, failures_in_a_row: 0, unread: 0 };
        loop {
            stop::check()?;
            let next = if let Some(why) = q.held(since)? { Err(why) } else { q.next()? };
            match next {
                Ok(next) => q.start(next)?,
                Err(why) => {
                    q.say(format!("the queue waits: {why}. To end it: gaia stop"));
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

    fn end<T>(&self, why: &str) -> Result<T> {
        person::notify(&self.personal, &format!("The queue stopped: {why}"));
        fail(format!("the queue stopped: {why}. See `gaia status`, and start it again with: gaia queue"))
    }

    /// Why nothing new may start now, because of the subscription.
    fn held(&mut self, since: u64) -> Result<Option<&'static str>> {
        let (five_hour, seven_day, reached, unknown) = self.record.subscription(since)?;
        if unknown {
            return self.end("the usage limit was reached, and when it comes back is not known");
        }
        self.blind &= five_hour.is_none() || seven_day.is_none();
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

    /// The next issue, or why there is none.
    fn next(&mut self) -> Result<std::result::Result<Ready, &'static str>> {
        let (mut all, mut read) = (vec![], false);
        let label = self.personal.ready_label.clone().unwrap_or("ready".into());
        for folder in self.personal.projects.clone() {
            // A path that is not whole must not depend on the project before it.
            let there = env::set_current_dir(Path::new("/").join(&folder)).map_err(Stop::from);
            match there.and_then(|()| github::ready_issues(&Repo::here()?, &label)) {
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
            return Ok(Err("no listed project could be read"));
        }
        all.sort_by(|a, b| (&a.at, &a.repo, a.number).cmp(&(&b.at, &b.repo, b.number)));
        for one in all {
            match self.skips(&one)? {
                None => return Ok(Ok(one)),
                Some(why) if !why.is_empty() => {
                    self.say(format!("issue #{} of {} was skipped: {why}", one.number, one.repo))
                }
                _ => (),
            }
        }
        Ok(Err("there is no new issue"))
    }

    /// Why this approval does not start a task. Empty if there is nothing to say.
    fn skips(&self, one: &Ready) -> Result<Option<String>> {
        let Ready { repo, number, folder, issue, .. } = one;
        let issue = match issue {
            Ok(issue) => issue,
            Err(why) => return Ok(Some(format!("it {why}"))),
        };
        if let Some(why) = self.record.refused(one)? {
            return Ok(Some(format!("no task began the last time. To try again, approve it again. {why}")));
        }
        if self.elsewhere(repo, *number)? {
            return Ok(Some("another gaia is at work on it".into()));
        }
        let Some(t) = self.record.latest(repo, *number)? else { return Ok(None) };
        let changed = t.title != issue.title || t.request != issue.body;
        let again = changed && t.state != "stopped" && t.state != "cancelled";
        if let Some(url) = t.pr.as_ref().filter(|_| again) {
            match github::view(&Repo(folder.clone()), url) {
                Ok(pr) if pr.state == "MERGED" => return Ok(None),
                Ok(_) => (),
                Err(why) => return Ok(Some(format!("{url} could not be read: {why}"))),
            }
        }
        let why = || format!("its task is {}. See, in {}: gaia status {number}", t.state, folder.display());
        Ok(Some((changed || t.state != "done").then(why).unwrap_or_default()))
    }

    /// Runs the task until it ends or waits. An error is what stops the queue.
    fn start(&mut self, one: Ready) -> Result<()> {
        let Ready { repo, number, folder, .. } = &one;
        self.said.retain(|text| !text.starts_with("the queue waits"));
        env::set_current_dir(folder)?;
        let before = self.record.latest(repo, *number)?.map(|t| t.id);
        say!("\nThe queue takes issue #{number} of {repo}");
        stop::now(|| Ok(()), |w| *w = Work::new(Phase::Starting, *number))?;
        let result = task::run_in_place(Options { issue: *number, unattended: true, ..Options::default() });
        if matches!(result, Err(Stop::Asked)) {
            return result.map(|_| ());
        }
        stop::now(|| Ok(()), |w| *w = Work::new(Phase::Queue, 0))?;
        let why = result.as_ref().err().map(Stop::to_string).unwrap_or_default();
        let task = self.record.latest(repo, *number)?.filter(|t| Some(t.id) != before);
        if result.is_err() {
            eprintln!("gaia: issue #{number} of {repo}, in {}: {why}", folder.display());
            // What this one had is free by now, so the task in the record is not of this one.
            if self.elsewhere(repo, *number)? {
                return Ok(());
            }
            // From its first stage on, a task says how it ended.
            if task.as_ref().is_none_or(|t| t.state == "running") {
                person::notify(&self.personal, &format!("Issue #{number} waits for you: {why}"));
            }
        }
        let failed = if let Some(mut t) = task {
            if t.state == "running" {
                (t.state, t.reason) = ("failed".into(), why);
                self.record.save(&t)?;
            }
            // Only known if the agent was called.
            self.blind |= self.record.history(t.id)?.iter().any(|step| step.paid_by.is_some());
            // A question, or something to see in an open pull request, is not a failure.
            let asks = t.pr.is_some() || self.record.questions(t.id)?.iter().any(|q| q.answer.is_none());
            t.state == "failed" || t.state == "stopped" || t.state == "waiting" && !asks
        } else {
            self.record.refuse(&one, &why)?;
            // What waits is about this issue alone, such as a secret in its text, and says nothing about the next one.
            if matches!(result, Err(Stop::Waiting(_))) {
                return Ok(());
            }
            result.is_err()
        };
        self.failures_in_a_row = if failed { self.failures_in_a_row + 1 } else { 0 };
        if self.failures_in_a_row == 2 { self.end("two tasks failed in a row") } else { Ok(()) }
    }
}
