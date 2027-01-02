//! The last stages: commit, push, pull request and CI. The agent takes no part in them.
use crate::config::{AskProtected, Project};
use crate::git::{Changed, Repo};
use crate::github::Check;
use crate::progress::Waiting;
use crate::record::{Question, Task};
use crate::task::{Harness, Rules};
use crate::{Kind, Result, Stop, cmd, config, fail, github, guard, keep, person, public, stage, stop};
use std::time::Instant;

/// Looks in a row without any check before a project that allows it goes on: right after a push, they may be late.
const LOOKS_WITHOUT_CHECKS: u32 = 7;

/// What is about to be sent.
pub(crate) struct Draft {
    pub worktree: Repo,
    pub files: Vec<Changed>,
    /// Names the content of the worktree.
    pub tree: String,
    pub risk: guard::Risk,
    /// Why it has that risk.
    pub reasons: Vec<String>,
    pub contract: stage::Contract,
    pub report: stage::Report,
    /// Without anything from the review, which reads it.
    pub body: String,
}

/// The text about the change, up to the section of the review.
fn text(t: &Task, rules: &Rules, c: &stage::Contract, r: &stage::Report, risk: guard::Risk, why: &[String]) -> String {
    match rules.adjustment {
        Some(_) => stage::adjustment(c, r, risk, why),
        None => stage::pull_request(t.issue, c, r, risk, why),
    }
}

impl Harness {
    /// Puts the change in the worktree and writes the text of the pull request about it.
    pub(crate) fn draft(&self, t: &Task, rules: &Rules) -> Result<Draft> {
        let (contract, report) = (t.contract()?, t.report()?);
        let Some(diff) = t.change(&self.state)? else {
            return fail("the change of this task is no longer in the logs; run it again with --restart");
        };
        let (worktree, files) = keep::prepare(&self.state, &self.record, t, &diff)?;
        let tree = worktree.tree()?;
        let (risk, reasons) =
            guard::risk(&files, &worktree.added(&t.base_commit)?, &rules.project.sensitive, &rules.project.protected);
        let before = rules.adjustment.as_ref().and_then(|a| a.risk);
        let risk = risk.max(contract.risk).max(before.unwrap_or(guard::Risk::Low));
        let body = text(t, rules, &contract, &report, risk, &reasons);
        Ok(Draft { worktree, files, tree, risk, reasons, contract, report, body })
    }

    /// Commit, push and pull request. It can stop at any point and be done again.
    pub(crate) fn publish(&self, t: &mut Task, rules: &Rules) -> Result<()> {
        let Draft { worktree, files, tree, risk, reasons, contract, report, .. } = self.draft(t, rules)?;
        // Whatever brought the task here, nothing leaves without a review of exactly this content.
        let Some(reviewed) = self.reviewed(t, &tree)? else {
            t.stage = "review".into();
            return Ok(());
        };
        self.allowed(t, rules, &reviewed)?;
        let review = reviewed.review;
        // A version from before these questions may have left the task here.
        if !self.settled(t, &review)? {
            t.stage = "review".into();
            return Ok(());
        }
        let (before, merge) = guard::protected(&files, &rules.project);
        self.allow_protected(t, &before, &tree)?;
        // Of the review of exactly this content. The reviewer had the rest of the text to compare.
        let level = if rules.adjustment.is_some() { "###" } else { "##" };
        let security = self.about_security(t)?;
        if security {
            say!("Part of what the review found is about security, so none of it goes to the pull request.");
            say!("Read it with: gaia status {}", t.issue);
        }
        // Everything about the size is known before any commit leaves.
        let pr = match &rules.adjustment {
            Some(_) => Some(self.can_advance(t, t.pr.as_deref().unwrap_or_default())?),
            None => None,
        };
        let whole = |new: &str| {
            let text = match &pr {
                Some(pr) => stage::add_section(&pr.body, &t.base_commit, new),
                None => new.to_string(),
            };
            stage::marked(&text, &merge)
        };
        let size = |text: &str| text.chars().count();
        // What only the review found for the person to decide comes before what the agent decided.
        let written = |shown: &public::Shown| {
            let decisions = [shown.first.as_slice(), &report.decisions].concat();
            let report = stage::Report { decisions, ..report.clone() };
            text(t, rules, &contract, &report, risk, &reasons) + &shown.section
        };
        let fits = |shown: &public::Shown| size(&whole(&written(shown))) <= github::LONGEST_TEXT;
        let body = written(&public::shown(&review, &self.record.questions(t.id)?, security, level, fits));
        let text = whole(&body);
        t.risk = Some(risk.to_string());
        // Secrets first: the other rules quote what they refuse, and a secret could be in it.
        let (title, mark) = (&report.title, &stage::marked("", &merge));
        for (kind, text) in [
            ("secrets", title),
            ("secrets", &body),
            ("secrets", mark),
            ("title", title),
            ("text", &body),
            ("text", mark),
        ] {
            guard::rule(kind, text).or_else(|e| fail(format!("the pull request was refused: {e}")))?;
        }
        if size(&text) > github::LONGEST_TEXT {
            return Err(Stop::Waiting(Kind::Other, self.too_long(t, size(&text), pr.is_some())?));
        }
        let url = match &pr {
            Some(pr) => {
                // Before the commit: if the rest fails after the push, the check still holds what was sent.
                let marked = stage::marked(&pr.body, &merge);
                if marked != pr.body {
                    let url = t.pr.as_deref().unwrap_or_default();
                    github::edit_pull_request(&self.repo, url, &pr.title, &marked)?;
                }
                self.publish_adjustment(t, &worktree, &tree, title, pr, &text)?
            }
            None => self.publish_new(t, &worktree, &tree, title, &text)?,
        };
        say!("Pull request: {url} (risk: {risk})");
        if !merge.is_empty() {
            say!("It changes protected files, which wait for you at the merge: {}", merge.join(", "));
        }
        report.findings.iter().for_each(|f| say!("Found and not changed: {f}"));
        (t.pr, t.stage) = (Some(url), "ci".into());
        Ok(())
    }

    /// Why nothing is sent with a text that GitHub would refuse. In an adjustment, most of it is what the pull request
    /// already had, and only the person may make that shorter.
    fn too_long(&self, t: &Task, size: usize, adjusting: bool) -> Result<String> {
        let next = match &t.pr {
            Some(url) if adjusting => format!("make the text of {url} shorter there, then run: gaia run {}", t.issue),
            _ => self.way_out(t)?,
        };
        Ok(format!(
            "the text of the pull request would have {size} characters, and GitHub accepts {}, so neither it nor any new \
             commit was sent.\nTo go on, {next}",
            github::LONGEST_TEXT
        ))
    }

    fn publish_new(&self, t: &mut Task, worktree: &Repo, tree: &str, title: &str, body: &str) -> Result<String> {
        match self.repo.remote(&self.name, &t.branch)? {
            // Sent before a crash, without time to write it down.
            Some(sent)
                if self.repo.fetch(&self.name, &t.branch)? == sent
                    && self.repo.text(&["rev-parse", &format!("{sent}^{{tree}}")])? == tree =>
            {
                t.head = Some(sent);
            }
            Some(sent) if t.head.as_ref() != Some(&sent) => {
                return Err(Stop::Waiting(Kind::Other, self.not_ours(t, &sent, tree)?));
            }
            _ => {
                // The mark goes before the commit, as in an adjustment. The pull request may be there after a failed CI.
                if stage::is_marked(body)
                    && let Some((url, state)) = github::pull_request(&self.repo, &t.branch)?
                    && state == "OPEN"
                {
                    github::edit_pull_request(&self.repo, &url, title, body)?;
                }
                let new = worktree.commit(title)?;
                self.sending(t, &new, || worktree.push(&self.name, &t.branch, t.head.as_deref()))?;
                t.head = Some(new);
            }
        }
        self.record.save(t)?;
        self.repo.sending_is_over(t.id);
        match github::pull_request(&self.repo, &t.branch)? {
            Some((url, state)) if state == "OPEN" => {
                github::edit_pull_request(&self.repo, &url, title, body)?;
                Ok(url)
            }
            Some((url, state)) => Err(Stop::Waiting(Kind::Other, format!("{url} is {}", state.to_lowercase()))),
            None => github::open_pull_request(&self.repo, &t.base, &t.branch, title, body),
        }
    }

    /// Sends this commit. Only a server that refused it says that it is not there: after any other failure, it may be.
    pub(crate) fn sending(&self, t: &Task, commit: &str, push: impl FnOnce() -> Result<()>) -> Result<()> {
        self.repo.sending(t.id, commit)?;
        let result = push();
        if matches!(result, Err(Stop::Failed(_))) {
            self.repo.sending_is_over(t.id);
        }
        result
    }

    /// Whether the branch, which now ends in `latest`, was written again without the commit that gaia sent.
    fn rewritten(&self, t: &Task, latest: &str) -> Result<bool> {
        t.head.as_ref().map_or(Ok(false), |sent| Ok(!self.repo.includes(latest, sent)?))
    }

    /// Why nothing is sent over commits of someone else, which end in `latest`, and how the person goes on. The change may
    /// be under them, if only the pull request was missing. Only the pull request that is in the record can be adjusted,
    /// and it may have been merged or closed since this run started.
    fn not_ours(&self, t: &Task, latest: &str, tree: &str) -> Result<String> {
        let issue = t.issue;
        let since = self.repo.text(&["log", "--format=%T", &format!("{}..{latest}", t.base_commit)])?;
        let there = since.lines().any(|line| line == tree);
        let what = if there {
            "on top of the change, which was already sent"
        } else if self.repo.maybe_sent(t.id, &t.base_commit).is_some() {
            "and a push that seemed to fail may have sent the change before them. It may not be there anymore. Look at it first"
        } else if t.head.is_some() && !self.unsent(t)? {
            "and may not have the change that was sent before them anymore. Look at it first"
        } else if self.rewritten(t, latest)? {
            "so the change was not sent. The branch was rewritten, and may not have the earlier work anymore. Look at it first"
        } else {
            "so the change was not sent"
        };
        let over = format!(
            "To start over on another branch, which does the work again and uses more tokens: gaia run {issue} \
             --restart\nOr give up with: gaia cancel {issue}\nBoth keep those commits."
        );
        let next = match &t.pr {
            None if there => format!("To use what is there, open the pull request yourself.\n{over}"),
            None => over,
            Some(url) => match self.view(url)?.state.as_str() {
                "OPEN" => format!(
                    "The pull request stays open: {url}\nTo have {} done on top of them: gaia correct {issue} \"<what>\" \
                     --why \"<reason>\" --apply",
                    if there { "anything else" } else { "the change" }
                ),
                "MERGED" => format!("{url} was merged. To end the task: gaia run {issue}"),
                _ => format!("{url} was closed without a merge.\n{over}"),
            },
        };
        Ok(format!("the branch {} has commits that gaia did not make, {what}.\n{next}", t.branch))
    }

    /// Instructions, limits and CI are not sent before the person looks. The permission is for this content only.
    fn allow_protected(&self, t: &mut Task, files: &[String], tree: &str) -> Result<()> {
        if files.is_empty() || t.approved_tree.as_deref() == Some(tree) {
            return Ok(());
        }
        let id = &tree[..10];
        // Only the beginning: the names of the files come later in the text, and the agent chose them.
        let start = format!("The change {id} touches protected files:");
        let find =
            |all: Vec<Question>| all.into_iter().rfind(|q| q.kind == "protected" && q.question.starts_with(&start));
        if find(self.record.questions(t.id)?).is_none() {
            let run = t.change_run.as_deref().unwrap_or_default();
            let file = self.state.join("runs").join(run).join(keep::CHANGE);
            let question = format!("{start} {}. Send it? (yes or no) Read it in {}", files.join(", "), file.display());
            self.record.ask(t.id, "protected", &question, "read the change before answering")?;
        }
        let answer = find(self.ask(t, "protected")?).and_then(|q| q.answer).unwrap_or_default();
        if person::yes(&answer) != Some(true) {
            return Err(Stop::Limit(Kind::Question, format!("the change to {} was not allowed", files.join(", "))));
        }
        t.approved_tree = Some(tree.to_string());
        self.record.save(t)
    }

    /// Why nothing goes on while the pull request has conflicts, and in which files. `seen` counts the answers in a row
    /// that said so. Right after a push, GitHub may still be talking about the commit before it, so the first ones are
    /// not enough if Git finds no conflict here, or cannot compare. Until then, nothing is known about the pull request.
    pub(crate) fn conflict(&self, t: &Task, pr: &github::PullRequest, url: &str, seen: &mut u32) -> Option<String> {
        if pr.state != "OPEN" || pr.mergeable != "CONFLICTING" {
            *seen = 0;
            return None;
        }
        *seen += 1;
        let latest = |branch: &str| self.repo.fetch(&self.name, branch);
        let files = latest(&pr.base).and_then(|base| self.repo.conflicts(&base, &latest(&t.branch)?));
        let files = match files {
            Ok(files) if !files.is_empty() => files.iter().map(|f| cmd::name(f)).collect::<Vec<_>>().join(", "),
            _ if *seen < 3 => return None,
            Ok(_) => "not known, because only GitHub finds the conflict".into(),
            Err(why) => format!("not known, because Git could not compare them: {why}"),
        };
        Some(format!("{url} has conflicts with `{}`. Solve them there first.\nFiles: {files}", pr.base))
    }

    /// Whether the latest commit of the branch on GitHub is not the one that gaia sent. It asks Git, because right after a
    /// push the pull request may still show the commit before it.
    pub(crate) fn moved(&self, t: &Task) -> Result<bool> {
        let Some(sent) = &t.head else { return Ok(false) };
        Ok(self.repo.remote(&self.name, &t.branch)?.is_some_and(|latest| latest != *sent))
    }

    /// Goes back to CI, before the agent is called, if the correction after it was cut, in any of its stages, and could
    /// not be sent anymore: what failed was about an older commit.
    pub(crate) fn outdated(&self, t: &mut Task) -> Result<bool> {
        let correcting = t.stage == "fix" || self.record.attempts(t.id, "fix")? > 0;
        if !correcting || !self.continuing.get() || !self.moved(t)? {
            return Ok(false);
        }
        say!("The branch {} has commits that gaia did not make, so CI is looked at again", t.branch);
        t.stage = "ci".into();
        Ok(true)
    }

    /// Whether the last content of the task is not in the commit that gaia sent. The tree comes from the record, because
    /// what is in memory may be older.
    fn unsent(&self, t: &Task) -> Result<bool> {
        let (Some(sent), Some(saved)) = (&t.head, self.record.latest(&t.repo, t.issue)?) else { return Ok(false) };
        Ok(saved.tree != Some(self.repo.text(&["rev-parse", &format!("{sent}^{{tree}}")])?))
    }

    /// Whether the last content of the task is a correction that passed the checks.
    fn corrected(&self, t: &Task) -> Result<bool> {
        let passed = |title: &str| !title.starts_with("execute ") && title.contains(": passed, ");
        Ok(self.record.history(t.id)?.iter().any(|s| Some(&s.run) == t.change_run.as_ref() && passed(&s.title)))
    }

    /// Waits for CI, and records for how long, however it ends. It does not count as time of the task: nothing
    /// of ours is running.
    pub(crate) fn ci(&self, t: &mut Task, project: &Project) -> Result<()> {
        let (wait, start) = (self.record.start_ci_wait(t.id)?, Instant::now());
        let result = self.wait_for_ci(t, project);
        let recorded = self.record.end_ci_wait(wait, start.elapsed().as_secs());
        result.and(recorded)
    }

    fn wait_for_ci(&self, t: &mut Task, project: &Project) -> Result<()> {
        let visual = &project.visual_checks;
        let approval = (project.ask_protected == AskProtected::Merge).then_some(stage::APPROVAL_CHECK);
        let url = t.pr.clone().unwrap_or_default();
        say!("Waiting for CI");
        let waiting = Waiting::on("Waiting for CI");
        let (mut seen, mut without) = (0, 0);
        for _ in 0..90 {
            stop::wait(config::poll())?;
            // CI does not start with a conflict.
            let pr = self.view(&url)?;
            // The person did not wait for the checks, so nothing else is done about them.
            if pr.state == "MERGED" {
                (t.merge, t.stage) = (pr.merge, "done".into());
                return Ok(());
            }
            if let Some(why) = self.conflict(t, &pr, &url, &mut seen) {
                return Err(Stop::Waiting(Kind::Other, format!("{why}\nThen run: gaia run {}", t.issue)));
            }
            if seen > 0 {
                without = 0;
                continue; // The checks may be of an older commit too.
            }
            let branches = [t.base.as_str(), &self.default_branch];
            let checks = github::checks(&self.repo, &url, &self.name, branches, visual, approval)?;
            waiting.now(format!("Waiting for CI: {}", count(&checks)));
            // This one only says that the person did not approve the protected files yet: there is nothing to correct.
            let marked = stage::is_marked(&pr.body);
            let to_approve = |c: &Check| marked && approval == Some(c.name.as_str()) && c.bucket == "fail";
            let waits = checks.iter().any(to_approve);
            // Passing says nothing about the code either.
            let settled =
                |c: &Check| approval == Some(c.name.as_str()) && (c.bucket == "pass" || c.bucket == "skipping");
            let about_code = checks.iter().filter(|c| !to_approve(c) && !settled(c)).count();
            let say_what_waits = || {
                if waits {
                    say!(
                        "Only `{}` did not pass, because it waits for you. Read the protected files, and then add the label \
                         `{}` to the pull request, or remove it and add it again",
                        stage::APPROVAL_CHECK,
                        stage::APPROVAL_LABEL
                    );
                }
            };
            // No check is required, visual or on the list. Waiting longer never turns that into a pass. The one about the
            // approval ends at once, when the others may not have started.
            if about_code == 0 {
                without += 1;
                if project.allow_no_ci_checks && without >= LOOKS_WITHOUT_CHECKS {
                    say!("No CI check to wait for, and `allow_no_ci_checks` in gaia.toml allows it");
                    say_what_waits();
                    t.stage = "done".into();
                    return Ok(());
                }
                continue;
            }
            without = 0;
            let failed: Vec<_> =
                checks.iter().filter(|c| (c.bucket == "fail" || c.bucket == "cancel") && !to_approve(c)).collect();
            let pending = checks.iter().any(|c| c.bucket == "pending");
            // Without the comparison, nobody knows if an image changed. Another run of the same check may have done it.
            let done = |name: &str| checks.iter().any(|c| c.name == name && c.bucket == "pass");
            let skipped: Vec<_> = checks
                .iter()
                .filter(|c| c.bucket == "skipping" && visual.contains(&c.name) && !done(&c.name))
                .collect();
            if !failed.is_empty() && !pending {
                let names = |all: &[&Check]| all.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
                let (images, others): (Vec<&Check>, Vec<&Check>) =
                    failed.iter().partition(|c| visual.contains(&c.name));
                if others.is_empty() {
                    // One that failed and was also skipped is already in the message.
                    let skipped: Vec<_> =
                        skipped.into_iter().filter(|c| !images.iter().any(|i| i.name == c.name)).collect();
                    let not_run = match names(&skipped) {
                        none if none.is_empty() => String::new(),
                        all => format!(
                            "\nThis one did not run, so none of its images was compared: {all}. Run it in CI too."
                        ),
                    };
                    return Err(Stop::Waiting(
                        Kind::Ci,
                        format!(
                            "only the visual check did not pass ({}).\n{}{not_run}\nLook at them in CI and decide; once it passes, run \
                         this again: {url}",
                            names(&images),
                            github::images_of(&self.repo, &images)
                        ),
                    ));
                }
                let all = names(&failed);
                let used = self.record.attempts(t.id, "fix")? > 0;
                let cancelled = failed.iter().any(|c| c.bucket == "cancel");
                // The correction could not be sent, so the agent is not called for it.
                if !cancelled && (!used || self.unsent(t)?) && self.moved(t)? {
                    let look = if self.rewritten(t, &self.repo.fetch(&self.name, &t.branch)?)? {
                        "\nThe branch was rewritten, and may not have the earlier work anymore. Look at it first."
                    } else {
                        ""
                    };
                    return Err(Stop::Waiting(
                        Kind::Ci,
                        format!(
                            "CI did not pass ({all}), and the branch {} has commits that gaia did not make: {url}{look}\nTo have the \
                         correction done on top of them: gaia correct {} \"<what>\" --why \"<reason>\" --apply",
                            t.branch, t.issue
                        ),
                    ));
                }
                // Nobody else's commit is in the way anymore. It is reviewed before it is sent, if it was not yet.
                if used && !cancelled && self.unsent(t)? && self.corrected(t)? {
                    say!("CI did not pass ({all}), and the correction that was not sent yet goes on");
                    t.stage = "review".into();
                    return Ok(());
                }
                if used || cancelled {
                    return Err(Stop::Waiting(Kind::Ci, format!("CI did not pass ({all}): {url}")));
                }
                // The logs may take a while, and that is not a wait for CI.
                drop(waiting);
                say!("CI failed: {all}");
                let logs = others.iter().map(|c| {
                    let log = match github::failed_log(&self.repo, c) {
                        Ok(log) => cmd::tail(&log, 60),
                        Err(why) => format!("(its log could not be read: {why})"),
                    };
                    format!("CI check `{}` failed:\n{log}\n", c.name)
                });
                let images = if visual.is_empty() || self.record.images_asked(t.id)? {
                    ""
                } else {
                    "Do not add, change or remove an image: the person decides.\n"
                };
                (t.feedback, t.stage) = (logs.collect::<String>() + images, "fix".into());
                return Ok(());
            }
            if let Some(check) = skipped.first().filter(|_| !pending) {
                return Err(Stop::Waiting(
                    Kind::Ci,
                    format!(
                        "the visual check did not run ({}), so no image was compared. Run it in CI and then run this again, \
                     or merge it if there is nothing to compare: {url}",
                        check.name
                    ),
                ));
            }
            if !pending && failed.is_empty() {
                say!("CI passed: {} check(s)", about_code);
                say_what_waits();
                t.stage = "done".into();
                return Ok(());
            }
        }
        if without > 0 {
            return Err(Stop::Waiting(
                Kind::Ci,
                format!(
                    "no CI check showed up, so nothing says that this pull request is good: {url}\nIf there should be one, see why \
                 it did not start and then run: gaia run {0}\nIf the project has no CI, set `allow_no_ci_checks = true` in \
                 gaia.toml, on the base branch. It is only for new tasks: this one keeps the rules it started with. To end \
                 it, review and merge the pull request, then run: gaia run {0}",
                    t.issue
                ),
            ));
        }
        Err(Stop::Waiting(Kind::Ci, format!("CI did not finish in time: {url}")))
    }
}

/// How many checks are in each state. One that was cancelled did not pass either.
fn count(checks: &[Check]) -> String {
    let of = |buckets: &[&str]| checks.iter().filter(|c| buckets.contains(&c.bucket.as_str())).count();
    let skipped = match of(&["skipping"]) {
        0 => String::new(),
        n => format!(", {n} skipped"),
    };
    format!("{} passed, {} failed, {} pending{skipped}", of(&["pass"]), of(&["fail", "cancel"]), of(&["pending"]))
}
