//! An adjustment the person asked for in an open pull request. It is a new task that starts from what the pull request
//! has now, on the same branch, so it goes through the same stages. It only adds commits: nothing sent is replaced.
use crate::git::Repo;
use crate::record::{Question, Record, Task};
use crate::task::Harness;
use crate::{Kind, Result, Stop, config, fail, github, guard, keep, stage, stop, task};
use std::time::Duration;

/// Why the layer did not start the agent, in the words of `sandbox/lib.sh`. The change of the task has these settings, so running
/// it again never gets further. An adjustment starts from the pull request, whose settings stay out of the sandbox.
const NAMES_SECRET: &str = "the agent did not start: .claude/settings.json, which the change adds, names ";

/// What the person asked for, and what the tasks before it left decided.
pub(crate) struct Adjustment {
    text: String,
    reason: String,
    contracts: String,
    answers: String,
    /// Of what is already in the pull request.
    pub risk: Option<guard::Risk>,
}

impl Adjustment {
    /// Nothing, for a task that came from an issue.
    pub fn of(record: &Record, t: &Task) -> Result<Option<Self>> {
        let earlier = record.earlier(t)?;
        let Some(last) = earlier.last() else { return Ok(None) };
        // Later ones are only notes about the result.
        let Some((text, reason)) = record.corrections(t.id)?.into_iter().next() else {
            return fail("the record does not say which adjustment was asked for");
        };
        let mut answers = String::new();
        for q in earlier.iter().map(|t| record.questions(t.id)).collect::<Result<Vec<_>>>()?.concat() {
            answers += &q.told().unwrap_or_default();
        }
        let repo = Repo((&t.folder).into());
        let mut contracts = vec![];
        for (i, earlier) in earlier.iter().enumerate() {
            // An adjustment that never got to the pull request still ends in the commit it started from. One that someone
            // took out of the branch later is not there either.
            let there = match &earlier.head {
                Some(head) if *head == earlier.base_commit => false,
                Some(head) if i > 0 => repo.still_has(&t.base_commit, &earlier.base_commit, head)?,
                _ => true,
            };
            contracts.extend(earlier.contract_text().filter(|_| there));
        }
        let contracts = contracts.join("\n\n");
        let risk = last.risk.as_deref().and_then(guard::Risk::read);
        Ok(Some(Self { text, reason, contracts, answers, risk }))
    }

    /// For the agent, next to the request.
    pub fn told(&self) -> String {
        let mut all = format!(
            "\n<adjustment>\n{}\n\nWhy: {}\n</adjustment>\n\n<earlier_contract>\n{}\n</earlier_contract>\n",
            self.text, self.reason, self.contracts
        );
        if !self.answers.is_empty() {
            all +=
                &format!("\nThe person answered this before the adjustment, so do not ask it again:\n{}", self.answers);
        }
        all
    }
}

impl Harness {
    /// Records the adjustment as a task to be done, or says why it cannot be.
    pub(crate) fn start_adjustment(&self, text: &str, reason: &str) -> Result<Task> {
        let wait = |why: String| Err(Stop::Waiting(Kind::Other, why));
        let issue = self.options.issue;
        guard::no_secrets("the adjustment", &format!("{text}\n{reason}"))?;
        let Some(earlier) = self.record.latest(&self.name, issue)? else {
            return fail(format!("there is no task for issue #{issue} in this project"));
        };
        let Some(url) = earlier.pr.clone().filter(|_| earlier.state != "cancelled") else {
            return fail(format!("issue #{issue} has no pull request to adjust"));
        };
        // What is recorded after this one is the adjustment.
        stop::now(|| Ok(()), |w| w.after = earlier.id)?;
        // After a no about security, the others wait for nothing.
        let questions = self.record.questions(earlier.id)?;
        if questions.iter().any(|q| q.answer.is_none()) && !questions.iter().any(Question::refused) {
            return wait(format!("issue #{issue} has an open question. Answer it first: gaia status {issue}"));
        }
        let stuck = earlier.state == "failed" && earlier.reason.contains(NAMES_SECRET);
        if earlier.state != "waiting" && earlier.state != "done" && !stuck {
            return wait(format!("issue #{issue} is still {}. Continue it first: gaia run {issue}", earlier.state));
        }
        if earlier.limits.is_none() {
            return wait(format!("issue #{issue} {}: gaia run {issue}", task::UNKNOWN_LIMITS));
        }
        // The same approval as always, because `gaia run` is what continues it after a question or a crash.
        let approved = github::ready_issue(&self.repo, &self.name, issue, self.ready_label())?;
        if (&approved.title, &approved.body) != (&earlier.title, &earlier.request) {
            return wait(format!("issue #{issue} changed since this work started. Start over with: gaia run {issue}"));
        }
        let head = self.can_advance(&earlier, &url)?.head;
        if self.repo.fetch(&self.name, &earlier.branch)? != head {
            return wait(format!("{url} is changing right now. Try again in a minute"));
        }
        let mut t = Task {
            id: 0,
            state: "interrupted".into(),
            stage: "plan".into(),
            reason: String::new(),
            kind: None,
            folder: self.repo.0.to_string_lossy().into_owned(),
            base_commit: head.clone(),
            head: Some(head),
            contract: None,
            report: None,
            feedback: String::new(),
            change_run: None,
            approved_tree: None,
            seconds: 0,
            resumes_at: None,
            cuts: 0,
            asks: false,
            ..earlier.clone()
        };
        // What the person sent from the worktree is in the pull request, so it is not lost.
        keep::untouched(&self.state, &self.record, &t)?;
        stop::now(|| self.record.adjust(&earlier, &mut t, text, reason), |w| w.phase = stop::Phase::Working)?;
        say!("Issue #{issue}: adjusting {url}, from commit {}", &t.base_commit[..10]);
        Ok(t)
    }

    /// The pull request, if a new commit can still go into it.
    fn can_advance(&self, t: &Task, url: &str) -> Result<github::PullRequest> {
        let mut seen = 0;
        for left in (0..5).rev() {
            let pr = self.view(url)?;
            if left == 0 {
                seen = seen.max(2); // There is no other answer to wait for.
            }
            if let Some(why) = self.conflict(t, &pr, url, &mut seen) {
                return Err(Stop::Waiting(Kind::Other, format!("{why}\nThen ask again")));
            }
            let why = match (pr.state.as_str(), pr.mergeable.as_str()) {
                ("OPEN", "MERGEABLE") => return Ok(pr),
                // GitHub works it out after each push.
                ("OPEN", _) => {
                    stop::wait(config::poll().min(Duration::from_secs(3)))?;
                    continue;
                }
                ("MERGED", _) => "was already merged. Open a new issue for what is missing".into(),
                (state, _) => format!("is {}, so nothing else can go into it", state.to_lowercase()),
            };
            return Err(Stop::Waiting(Kind::Other, format!("{url} {why}")));
        }
        Err(Stop::Waiting(Kind::Other, format!("GitHub did not say yet if {url} has conflicts. Try again in a minute")))
    }

    /// One more commit in the pull request, and one more section in its text. It can stop at any point and be done again.
    pub(crate) fn publish_adjustment(
        &self,
        t: &mut Task,
        worktree: &Repo,
        tree: &str,
        title: &str,
        body: &str,
    ) -> Result<String> {
        let url = t.pr.clone().unwrap_or_default();
        let pr = self.can_advance(t, &url)?;
        let last = t.head.clone().unwrap_or_default();
        let tree_of = |commit: &str| self.repo.text(&["rev-parse", &format!("{commit}^{{tree}}")]);
        let sent = self.repo.remote(&self.name, &t.branch)?.unwrap_or_default();
        if sent != last {
            // Sent before a crash, without time to write it down, or someone else's.
            let ours = self.repo.fetch(&self.name, &t.branch)? == sent
                && self.repo.text(&["rev-parse", &format!("{sent}^")])? == last
                && tree_of(&sent)? == tree;
            if !ours {
                // It may be under what someone else sent later, or not be there anymore.
                let since = self.repo.text(&["log", "--format=%H %T", &format!("{}..{sent}", t.base_commit)])?;
                let commit = since.lines().filter_map(|line| line.split_once(' ')).find(|(_, t)| *t == tree);
                let what = if let Some((commit, _)) = commit {
                    t.head = Some(commit.into());
                    self.record.save(t)?;
                    "after the adjustment was sent. Its commit is there, and only the text about it is missing. Ask for \
                     what is still to be done"
                } else if let Some(tried) = self.repo.maybe_sent(t.id, &last) {
                    // The next adjustment looks for it in the branch.
                    t.head = Some(tried);
                    self.record.save(t)?;
                    "after a push that seemed to fail, so the adjustment may have been sent, and may not be there anymore. \
                     Look at it before you ask again"
                } else if last == t.base_commit && !self.repo.includes(&sent, &last)? {
                    "while the adjustment was being made, so nothing was sent. The branch was rewritten, and may not have the \
                     earlier work anymore. Look at it before you ask again"
                } else if last == t.base_commit {
                    "while the adjustment was being made, so nothing was sent. Ask for it again"
                } else if since.contains(&last) {
                    "after the adjustment was sent. Its commit is there, and only a later correction was not sent. Ask for it"
                } else {
                    "after the adjustment was sent, and may not have its commit anymore. Look at it before you ask again"
                };
                return Err(Stop::Waiting(
                    Kind::Other,
                    format!(
                        "{url} changed {what}, to start from what is there now: gaia correct {} \"...\" --why \"...\" --apply",
                        t.issue
                    ),
                ));
            }
            t.head = Some(sent);
        } else if tree_of(&last)? != tree {
            let new = worktree.commit_after(&last, title)?;
            self.sending(t, &new, || worktree.push_after(&self.name, &t.branch))?;
            t.head = Some(new);
        }
        self.record.save(t)?;
        self.repo.sending_is_over(t.id);
        github::edit_pull_request(&self.repo, &url, &pr.title, &stage::add_section(&pr.body, &t.base_commit, body))?;
        Ok(url)
    }
}
