//! One card on its way through the phases.
//!
//! A phase is a new session, and ends in a commit once what it left behind
//! was inspected and holds what the next phase needs. When it does not, the
//! same session gets the reason and tries again. Those corrections are
//! counted for the whole card, and together with the cost ceiling they are
//! what ends a card that goes nowhere.

use std::fs;
use std::path::Path;

use anyhow::Result;
use serde_json::json;

use super::{PhaseUse, Resume, Status, Summary, guard_event};
use crate::config::Config;
use crate::context;
use crate::git::{self, git};
use crate::guard::{Finding, output, tool};
use crate::index::Index;
use crate::phase::{self, Brief, Phase};
use crate::redact::redact;
use crate::runlog::RunLog;
use crate::runtime::{AgentRuntime, Call, Outcome, Stop, ToolCall};
use crate::sandbox::{Access, Shell};
use crate::skills::Skills;
use crate::spec::Spec;
use crate::store::{Answer, Stop as Stopped};
use crate::verify::{self, CheckResult};
use crate::workspace::{STATE_DIR, Workspace};

const TITLE_MAX_CHARS: usize = 72;
/// The part of what is left that a call may spend. The runtime only looks at
/// its limit between turns, so a call ends up to a turn above it.
pub(super) const BUDGET_MARGIN: f64 = 0.9;
/// Below this part of the ceiling a call would end before it does anything.
const BUDGET_FLOOR: f64 = 0.05;

/// What a card is given.
pub(super) struct Job<'a> {
    pub root: &'a Path,
    pub id: &'a str,
    pub task: &'a str,
    pub phases: Vec<Phase>,
    /// Stop once the spec is written, for a person to approve it.
    pub wait_for_approval: bool,
    /// In dollars, over all the phases.
    pub ceiling: f64,
    pub max_attempts: u32,
    pub config: &'a Config,
    pub workspace: &'a Workspace,
    pub runtime: &'a dyn AgentRuntime,
    pub progress: &'a dyn Fn(&str),
}

pub(super) struct Card<'a> {
    job: Job<'a>,
    summary: Summary,
    log: RunLog,
    access: Access,
    shell: Shell,
    skills: Skills,
    allowed: Vec<String>,
    /// What the card names and could be a file, there already or not.
    named: Vec<&'a str>,
    /// The last commit: what a phase changed is what differs from it.
    head: String,
    spec: Option<Spec>,
    /// The session that wrote the code, which knows best how to correct it.
    author: Option<String>,
    calls: u32,
    /// The phase of the plan at work, and the call and session that would
    /// take what comes next: where the card goes on from if it stops now.
    at: Option<Phase>,
    by: Phase,
    session: Option<String>,
    /// Whether a run before this one left a review the next reviewer reads.
    reviewed: bool,
}

/// What the runtime is asked for next.
struct Ask {
    phase: Phase,
    /// Whether to start the skill of the phase, or only to say something to
    /// its session.
    with_skill: bool,
    prompt: String,
    resume: Option<String>,
}

/// Why a phase is not over.
struct Problem {
    /// What the run ends as when there is no correcting it.
    status: Status,
    reason: String,
    /// What the agent is told.
    prompt: String,
    /// Whether it takes the debug skill to find the cause.
    debug: bool,
}

/// A phase that is over.
struct Done {
    message: String,
    session: Option<String>,
}

/// The end of a card that did not pass.
enum Halt {
    Because(Status, String),
    /// Gaia itself failed.
    Broken(anyhow::Error),
}

impl From<anyhow::Error> for Halt {
    fn from(error: anyhow::Error) -> Self {
        Halt::Broken(error)
    }
}

impl<'a> Card<'a> {
    pub fn new(job: Job<'a>, summary: Summary, log: RunLog) -> Result<Self> {
        let skills = Skills::unpack()?;
        let mut access = Access::new(job.config, &job.workspace.dir)?;
        let shell = Shell::new(job.config, &access)?;
        // For the agent only: the checks have no use for the skills.
        access.read.push(skills.path().to_path_buf());
        Ok(Self {
            summary,
            log,
            access,
            shell,
            skills,
            allowed: allowed_tools(job.config),
            named: context::paths(job.task),
            head: job.workspace.base.clone(),
            spec: None,
            author: None,
            calls: 0,
            at: None,
            by: Phase::Develop,
            session: None,
            reviewed: false,
            job,
        })
    }

    /// Takes the card through its phases, or on from where it stopped.
    /// `accepted` is what a guard found in it and a person let pass.
    pub fn run(
        mut self,
        accepted: &[Finding],
        resume: Option<&Resume>,
    ) -> Result<(Summary, RunLog)> {
        if let Some(resume) = resume {
            self.take_up(&resume.stop)?;
        }
        let index = self.index()?;
        let phases: Vec<&str> = self.job.phases.iter().map(|phase| phase.name()).collect();
        self.log.write(
            "run_start",
            json!({
                "id": self.job.id,
                "task": self.job.task,
                "depth": self.summary.depth,
                "phases": phases,
                "base": self.job.workspace.base,
                "branch": self.job.workspace.branch,
                "worktree": self.job.workspace.dir,
                "model": self.job.config.routing.models.develop,
                "max_attempts": self.job.max_attempts,
                "max_cost_usd": self.job.ceiling,
                "max_turns": self.job.config.budget.max_turns,
                "files_indexed": index.files.len(),
                "sandbox": self.job.config.agent.sandbox,
                "allowed_hosts": self.access.hosts,
                "gaia_version": env!("CARGO_PKG_VERSION"),
                "resumes": resume.map(|resume| json!({
                    "status": resume.stop.status,
                    "phase": resume.stop.phase,
                    "head": self.head,
                })),
            }),
        )?;
        for finding in accepted {
            self.log
                .write("guard", guard_event("input", "accepted", finding))?;
        }
        if let Some(answer) = resume.and_then(|resume| resume.answer.as_ref()) {
            let (kind, text) = match answer {
                Answer::Approve => ("approve", ""),
                Answer::Reply(text) => ("reply", text.as_str()),
            };
            self.log
                .write("answer", json!({ "kind": kind, "text": text }))?;
        }

        self.summary.attempts = 1;
        let started = match resume {
            Some(resume) => self.continuation(resume),
            None => Ok((0, None)),
        };
        let ended = started.and_then(|(from, first)| self.phases(from, first));
        match ended {
            Ok(()) => {
                self.summary.status = Status::Passed;
                self.summary.commit = Some(self.head.clone());
            }
            Err(Halt::Because(status, reason)) => {
                self.summary.status = status;
                self.summary.reason = reason;
            }
            Err(Halt::Broken(error)) => return Err(error),
        }
        self.summary.stop = self.stop_here();
        Ok((self.summary, self.log))
    }

    /// Picks up what an earlier run of the card left in its worktree.
    fn take_up(&mut self, stop: &Stopped) -> Result<()> {
        let dir = &self.job.workspace.dir;
        self.head = git::head(dir)?;
        if let Some(path) = &stop.spec {
            self.spec = Some(Spec::read(dir, path)?);
            self.summary.spec = Some(path.clone());
        }
        self.author = stop.author.clone();
        self.reviewed = stop.reviewed;
        Ok(())
    }

    /// Where in the plan a card that stopped goes on, and the first call
    /// there: to the session that stopped, with what the person answered.
    fn continuation(&self, resume: &Resume) -> Result<(usize, Option<Ask>), Halt> {
        let stop = &resume.stop;
        let index = |phase: Phase| {
            let found = self.job.phases.iter().position(|planned| *planned == phase);
            found.ok_or_else(|| {
                let why = format!("the plan of the card has no `{}`", phase.name());
                Halt::Broken(anyhow::anyhow!(why))
            })
        };
        let reply = match &resume.answer {
            Some(Answer::Reply(text)) => Some(text.as_str()),
            _ => None,
        };
        let text = phase::go_on(&stop.status, &stop.reason, reply);
        match (stop.phase, &resume.answer) {
            (Some(Phase::Architect), Some(Answer::Approve)) => {
                Ok((index(Phase::Architect)? + 1, None))
            }
            // It passed, and its pull request has to change: the session
            // that wrote the code makes the change, which is then watched.
            (None, _) => Ok((
                index(Phase::Develop)? + 1,
                Some(self.go_on(Phase::Debug, stop.author.clone(), text)),
            )),
            (Some(phase), _) => Ok((
                index(phase)?,
                Some(self.go_on(stop.by, stop.session.clone(), text)),
            )),
        }
    }

    /// A call that goes on in `session`, or in a new one with the whole
    /// brief when there is none.
    fn go_on(&self, phase: Phase, session: Option<String>, text: String) -> Ask {
        match session {
            Some(session) => Ask {
                phase,
                with_skill: false,
                prompt: text,
                resume: Some(session),
            },
            None => self.anew(phase, &text),
        }
    }

    /// The phase in a new session, told what its lost one was asked.
    fn anew(&self, phase: Phase, text: &str) -> Ask {
        let mut ask = self.fresh(phase);
        ask.prompt = format!(
            "{}\n\nThis phase ran before, in a conversation that is lost; what it did is in the \
             files and the commits.\n\n{text}",
            ask.prompt
        );
        ask
    }

    /// Where the card goes on from, now that the run ended.
    fn stop_here(&self) -> Option<Stopped> {
        let passed = self.summary.status == Status::Passed;
        if !passed && self.at.is_none() {
            return None;
        }
        let workspace = self.job.workspace;
        Some(Stopped {
            status: self.summary.status.name().to_string(),
            reason: redact(&self.summary.reason),
            phase: if passed { None } else { self.at },
            by: if passed { Phase::Debug } else { self.by },
            session: if passed {
                self.author.clone()
            } else {
                self.session.clone()
            },
            author: self.author.clone(),
            spec: self.spec.as_ref().map(|spec| spec.path.clone()),
            reviewed: self.reviewed || self.summary.review.is_some(),
            plan: self.job.phases.clone(),
            branch: workspace.branch.clone(),
            worktree: workspace.dir.to_string_lossy().into_owned(),
            slug: workspace.slug.clone(),
            base: workspace.base.clone(),
        })
    }

    /// The phases from the one at `from`. `first` is the call to begin it
    /// with, instead of a new session.
    fn phases(&mut self, from: usize, mut first: Option<Ask>) -> Result<(), Halt> {
        for phase in self.job.phases.clone().into_iter().skip(from) {
            self.at = Some(phase);
            let ask = first.take();
            match phase {
                Phase::Verify => {
                    self.verify(ask)?;
                    continue;
                }
                Phase::Review => {
                    self.review(ask)?;
                    continue;
                }
                _ => {}
            }
            let ask = ask.unwrap_or_else(|| self.fresh(phase));
            let done = self.work(phase, ask)?;
            match phase {
                Phase::Develop => self.author = done.session,
                Phase::Test => self.trace_criteria()?,
                Phase::Document => self.keep_pull_request(&done.message)?,
                Phase::Architect if self.job.wait_for_approval => {
                    self.by = Phase::Architect;
                    self.session = done.session;
                    return Err(Halt::Because(
                        Status::Waiting,
                        "the spec waits for a person to approve it".to_string(),
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Has someone who did not write the change watch it work. What fails
    /// goes back to who did, and is watched again. `first` begins it: a fix
    /// by the author, or the watcher's own session.
    fn verify(&mut self, mut first: Option<Ask>) -> Result<(), Halt> {
        if let Some(fix) = first.take_if(|ask| ask.phase == Phase::Debug) {
            self.work(Phase::Debug, fix)?;
        }
        loop {
            let ask = first.take().unwrap_or_else(|| self.fresh(Phase::Verify));
            let done = self.work(Phase::Verify, ask)?;
            let verdict = phase::verdict(&done.message).unwrap_or_default();
            (self.job.progress)(&format!("check_verify: {verdict}"));
            self.summary.verified = Some(verdict.clone());
            if verdict != "fail" {
                return Ok(());
            }
            let problem = Problem {
                status: Status::VerifyFailed,
                reason: "the checks pass, but the change was seen not to do what the task asks"
                    .to_string(),
                prompt: format!(
                    "The commands pass, but someone who ran the program saw it fail. Their \
                     report:\n\n{}\n\nFix the cause in the code.",
                    done.message
                ),
                debug: true,
            };
            // The person's answer, if it stops here, goes to the author too.
            self.by = Phase::Debug;
            self.session = self.author.clone();
            self.retry(&problem)?;
            let ask = Ask {
                phase: Phase::Debug,
                with_skill: true,
                prompt: problem.prompt,
                resume: self.author.clone(),
            };
            self.work(Phase::Debug, ask)?;
        }
    }

    /// Has another model read the change. What it wants changed goes back to
    /// who wrote the code, up to `review.max_rounds` times, and is then
    /// watched at work and read again. `first` begins it, as in `verify`.
    fn review(&mut self, mut first: Option<Ask>) -> Result<(), Halt> {
        if let Some(fix) = first.take_if(|ask| ask.phase == Phase::Debug) {
            self.work(Phase::Debug, fix)?;
            self.verify(None)?;
            self.trace_criteria()?;
            self.at = Some(Phase::Review);
        }
        loop {
            let ask = first.take().unwrap_or_else(|| self.fresh(Phase::Review));
            let done = self.work(Phase::Review, ask)?;
            let verdict = phase::verdict(&done.message).unwrap_or_default();
            (self.job.progress)(&format!("check_review: {verdict}"));
            self.summary.review = Some(verdict.clone());
            if phase::approves(&verdict) {
                return Ok(());
            }
            self.by = Phase::Debug;
            self.session = self.author.clone();
            if self.summary.review_rounds >= self.job.config.review.max_rounds {
                if verdict != phase::BLOCKED {
                    // The person who reads the pull request is told.
                    return Ok(());
                }
                return Err(Halt::Because(
                    Status::ReviewFailed,
                    format!(
                        "the reviewer still sees a blocker, described in `{}`",
                        phase::review_path(&self.job.workspace.slug)
                    ),
                ));
            }
            self.summary.review_rounds += 1;
            // A round is asked for by the reviewer, so it brings its own try.
            self.job.max_attempts += 1;
            self.retry(&Problem {
                status: Status::ReviewFailed,
                reason: format!("the reviewer concluded: {verdict}"),
                prompt: String::new(),
                debug: false,
            })?;
            let ask = Ask {
                phase: Phase::Debug,
                with_skill: false,
                prompt: phase::answer_review(&self.job.workspace.slug),
                resume: self.author.clone(),
            };
            self.work(Phase::Debug, ask)?;
            // It was seen to work before this.
            self.verify(None)?;
            self.trace_criteria()?;
            self.at = Some(Phase::Review);
        }
    }

    /// Runs `phase` until what it must leave behind is there and committed.
    fn work(&mut self, phase: Phase, mut ask: Ask) -> Result<Done, Halt> {
        loop {
            let outcome = self.call(&ask)?;
            let session = match outcome.session_id.as_str() {
                "" => ask.resume,
                id => Some(id.to_string()),
            };
            let Some(problem) = self.settle(phase, ask.phase, &outcome)? else {
                return Ok(Done {
                    message: outcome.message,
                    session,
                });
            };
            if outcome.stop == Stop::Budget {
                return Err(self.over_budget(&problem.reason));
            }
            let next = if phase.writes_code() {
                Phase::Debug
            } else {
                phase
            };
            self.by = next;
            self.retry(&problem)?;
            ask = Ask {
                phase: next,
                with_skill: problem.debug,
                prompt: problem.prompt,
                resume: session,
            };
        }
    }

    /// Counts one more attempt, or ends the card with the problem when there
    /// is none left.
    fn retry(&mut self, problem: &Problem) -> Result<(), Halt> {
        if self.summary.attempts >= self.job.max_attempts {
            return Err(Halt::Because(problem.status, problem.reason.clone()));
        }
        if self.remaining() < self.job.ceiling * BUDGET_FLOOR {
            return Err(self.over_budget(&problem.reason));
        }
        self.summary.attempts += 1;
        (self.job.progress)(&format!(
            "attempt {}/{}: {}",
            self.summary.attempts, self.job.max_attempts, problem.reason
        ));
        Ok(())
    }

    fn remaining(&self) -> f64 {
        self.job.ceiling - self.summary.cost_usd
    }

    fn over_budget(&self, last: &str) -> Halt {
        Halt::Because(
            Status::BudgetExceeded,
            format!(
                "the cost ceiling of ${:.2} was reached; last problem: {last}",
                self.job.ceiling
            ),
        )
    }

    /// A phase from its beginning, in a new session.
    fn fresh(&self, phase: Phase) -> Ask {
        let brief = Brief {
            task: self.job.task,
            depth: self.summary.depth,
            base: &self.job.workspace.base,
            slug: &self.job.workspace.slug,
            spec: self.spec.as_ref(),
            web_search: self.job.config.sandbox.web_search,
            changelog: self.job.workspace.dir.join("CHANGELOG.md").is_file(),
            author: &self.job.config.routing.models.develop,
            reviewed: self.summary.review_rounds > 0 || self.reviewed,
            language: self.job.config.land.language,
        };
        Ask {
            phase,
            with_skill: true,
            prompt: brief.prompt(phase),
            resume: None,
        }
    }

    fn index(&self) -> Result<Index> {
        let stored = Index::load(&self.job.root.join(STATE_DIR).join("index.json"));
        let (index, _) = Index::build(&self.job.workspace.dir, stored.as_ref())?;
        Ok(index)
    }

    /// What a new session is told besides its prompt. Built for each one,
    /// since the phases before it changed the files.
    fn context(&self, phase: Phase) -> Result<String> {
        let index = self.index()?;
        let mut names = self.job.task.to_string();
        if let Some(spec) = &self.spec {
            names.push('\n');
            names.push_str(&spec.path);
        }
        Ok(format!(
            "{}\n\n{}",
            phase::preamble(&self.job.config.checks, self.summary.depth, phase),
            context::pack(&self.job.workspace.dir, &names, &index)
        ))
    }

    fn call(&mut self, ask: &Ask) -> Result<Outcome, Halt> {
        let config = self.job.config;
        let name = ask.phase.name();
        self.by = ask.phase;
        self.session = ask.resume.clone();
        if self.remaining() < self.job.ceiling * BUDGET_FLOOR {
            return Err(self.over_budget(&format!("`{name}` could not start")));
        }
        (self.job.progress)(&format!("{name}: agent working"));
        let system = match ask.resume {
            None => Some(self.context(ask.phase)?),
            Some(_) => None,
        };
        let mut access = self.access.clone();
        access.ownership = ask.phase.ownership(&self.named);
        access.web_search = config.sandbox.web_search && ask.phase.designs();
        let mut allowed = self.allowed.clone();
        if access.web_search {
            // The hook only refuses. The runtime has to be told it may, too.
            allowed.push("WebSearch".to_string());
        }
        let call = Call {
            dir: &self.job.workspace.dir,
            skills: self.skills.path(),
            skill: ask.with_skill.then(|| ask.phase.skill()),
            prompt: &ask.prompt,
            system: system.as_deref(),
            resume: ask.resume.as_deref(),
            model: ask.phase.model(&config.routing.models),
            max_turns: config.budget.max_turns,
            max_cost_usd: self.remaining() * BUDGET_MARGIN,
            access: &access,
            sandbox: config.agent.sandbox,
            timeout: config.agent.timeout(),
            idle: config.agent.idle(),
            allowed_tools: &allowed,
        };
        // The panel shows who is working from this, long before the attempt
        // ends and is written down.
        self.log.write(
            "call_start",
            json!({
                "call": self.calls + 1,
                "phase": name,
                "attempt": self.summary.attempts,
            }),
        )?;
        let outcome = match self.job.runtime.run(&call) {
            Ok(outcome) => outcome,
            Err(error) => {
                return Err(Halt::Because(Status::AgentError, format!("{error:#}")));
            }
        };
        self.calls += 1;
        self.count(ask.phase, &outcome);
        if !outcome.session_id.is_empty() {
            self.session = Some(outcome.session_id.clone());
        }
        if outcome.stop == Stop::Lost {
            self.record(ask.phase, &outcome, false, &[], None)?;
            let Some(lost) = &ask.resume else {
                return Err(Halt::Because(
                    Status::AgentError,
                    "the runtime lost a session it had not been asked to resume".to_string(),
                ));
            };
            (self.job.progress)(&format!("{name}: session {lost} is gone, a new one starts"));
            self.log
                .write("session_lost", json!({ "phase": name, "session": lost }))?;
            let anew = self.anew(ask.phase, &ask.prompt);
            return self.call(&anew);
        }
        (self.job.progress)(&format!(
            "{name}: agent {} after {} turns, ${:.4}",
            outcome.stop.name(),
            outcome.turns,
            outcome.cost_usd
        ));
        for tool in &outcome.tools {
            if let Some(finding) = barred_call(tool) {
                self.log
                    .write("guard", guard_event("tool", "barred", &finding))?;
            }
        }
        let failed = match &outcome.stop {
            Stop::Error(why) => Some((Status::AgentError, why.clone())),
            Stop::TimedOut(why) => Some((Status::TimedOut, why.clone())),
            Stop::Limited { why, resets_ms } => {
                self.summary.resets_ms = *resets_ms;
                Some((Status::Limited, why.clone()))
            }
            _ => None,
        };
        if let Some((status, why)) = failed {
            self.record(ask.phase, &outcome, false, &[], None)?;
            return Err(Halt::Because(status, why));
        }
        Ok(outcome)
    }

    fn count(&mut self, phase: Phase, outcome: &Outcome) {
        let summary = &mut self.summary;
        summary.turns += outcome.turns;
        summary.cost_usd += outcome.cost_usd;
        summary.cost_known &= outcome.cost_known;
        summary.tokens.add(outcome.tokens);
        if phase.writes_code() || summary.model.is_empty() {
            summary.model = outcome.model.clone();
        }
        summary.runtime_version = outcome.runtime_version.clone();
        for tool in &outcome.tools {
            *summary.tools.entry(tool.name.clone()).or_default() += 1;
        }
        let name = phase.name();
        let known = summary.phases.iter().position(|used| used.phase == name);
        let at = known.unwrap_or_else(|| {
            summary.phases.push(PhaseUse {
                phase: name.to_string(),
                calls: 0,
                max_turns: 0,
                cost_usd: 0.0,
                secs: 0.0,
            });
            summary.phases.len() - 1
        });
        let used = &mut summary.phases[at];
        used.calls += 1;
        used.max_turns = used.max_turns.max(outcome.turns);
        used.cost_usd += outcome.cost_usd;
        used.secs += outcome.ended_ms.saturating_sub(outcome.started_ms) as f64 / 1000.0;
    }

    /// Inspects what a call left, runs the checks if it is code, and commits
    /// it if `phase` is over. `by` is the phase that made the call, which is
    /// another one when it was a correction.
    fn settle(
        &mut self,
        phase: Phase,
        by: Phase,
        outcome: &Outcome,
    ) -> Result<Option<Problem>, Halt> {
        if phase.writes_code() {
            verify::run_fixes(&self.shell, &self.job.config.fixes);
        }
        let mut diff = match self.inspect(phase) {
            Ok(diff) => diff,
            Err(error) => {
                // The worktree is in a state Gaia cannot vouch for.
                let finding = Finding::new("worktree", format!("{error:#}"));
                self.log
                    .write("guard", guard_event("output", "barred", &finding))?;
                self.record(by, outcome, true, &[], None)?;
                return Err(Halt::Because(Status::Blocked, finding.detail));
            }
        };
        let undone = diff.foreign.clone();
        let checks = if phase.writes_code() && !diff.changed.is_empty() && diff.findings.is_empty()
        {
            let checks = verify::run_checks(&self.shell, &self.job.config.checks);
            // Again, because the checks ran the agent's code and what they
            // left in the worktree is committed with it.
            diff = self.inspect(phase)?;
            checks
        } else {
            Vec::new()
        };
        for check in &checks {
            let verdict = if check.passed { "passed" } else { "failed" };
            (self.job.progress)(&format!(
                "check `{}`: {verdict} ({:.1}s)",
                check.command, check.secs
            ));
        }
        for finding in undone.iter().chain(&diff.findings) {
            (self.job.progress)(&format!("guard: {}", finding.detail));
            self.log
                .write("guard", guard_event("output", "barred", finding))?;
        }

        let mut problem = self.problem(phase, outcome, &diff, &checks)?;
        if let Some(problem) = &mut problem
            && !undone.is_empty()
        {
            problem.prompt.push_str(&format!(
                "\n\nThis was undone, and is not for you to change:\n{}",
                lines(&undone)
            ));
        }
        // Tests that were there already still accept the spec.
        let accepts = phase == Phase::Test && self.spec.is_some();
        let commit = match problem {
            None if accepts || !diff.changed.is_empty() => Some(self.commit(phase)?),
            _ => None,
        };
        let changed = !diff.changed.is_empty();
        self.record(by, outcome, changed, &checks, commit.as_deref())?;
        Ok(problem)
    }

    fn inspect(&self, phase: Phase) -> Result<output::Diff> {
        output::inspect(
            &self.job.workspace.dir,
            &self.job.workspace.branch,
            &self.head,
            &self.access.protected,
            &phase.ownership(&self.named),
        )
    }

    /// What keeps `phase` from being over. A success from the runtime proves
    /// nothing: the agent may have ended on a question.
    fn problem(
        &mut self,
        phase: Phase,
        outcome: &Outcome,
        diff: &output::Diff,
        checks: &[CheckResult],
    ) -> Result<Option<Problem>> {
        if let Some(first) = diff.findings.first() {
            return Ok(Some(Problem {
                status: Status::Blocked,
                reason: format!("the change was barred: {}", first.detail),
                prompt: format!(
                    "The change cannot be accepted:\n{}\n\n\
                     Do the task without that. If it needs a secret, read it from the \
                     environment when the program runs.",
                    lines(&diff.findings)
                ),
                debug: false,
            }));
        }
        let tested = phase == Phase::Test && self.spec.is_some() && self.untested()?.is_empty();
        if phase.writes_code() && diff.changed.is_empty() && !tested {
            return Ok(Some(Problem {
                status: Status::ChecksFailed,
                reason: "the agent changed no file".to_string(),
                prompt: "You changed no file, so the task is not done. Nobody can answer \
                         questions: decide what the task needs, make the change, then stop."
                    .to_string(),
                debug: false,
            }));
        }
        if let Some(failed) = checks.iter().find(|check| !check.passed) {
            return Ok(Some(Problem {
                status: Status::ChecksFailed,
                reason: format!("`{}` failed", failed.command),
                prompt: format!(
                    "The change is not done: `{}` failed.\n\n{}\n\n\
                     Fix the cause in the code. Do not weaken or delete a test to make it pass.",
                    failed.command, failed.errors
                ),
                debug: true,
            }));
        }
        let Some(why) = self.missing(phase, outcome, &diff.changed) else {
            return Ok(None);
        };
        Ok(Some(Problem {
            status: Status::PhaseFailed,
            reason: format!("`{}` did not do its part: {why}", phase.name()),
            prompt: format!(
                "Your part is not over: {why}. Nobody can answer questions: decide, finish it, \
                 then stop."
            ),
            debug: false,
        }))
    }

    /// What the next phase, or the person at the end, needs from this one and
    /// is not there.
    fn missing(&mut self, phase: Phase, outcome: &Outcome, changed: &[String]) -> Option<String> {
        let message = &outcome.message;
        let no_verdict = || {
            "the final message has no last line `VERDICT: ` with one of the verdicts asked for"
                .to_string()
        };
        match phase {
            Phase::Architect => match Spec::find(&self.job.workspace.dir, changed) {
                Ok(spec) => {
                    self.summary.spec = Some(spec.path.clone());
                    self.spec = Some(spec);
                    None
                }
                // Asked to revise it, the spec may stand as it is.
                Err(_) if changed.is_empty() && self.spec.is_some() => None,
                Err(why) => Some(why),
            },
            Phase::Verify => {
                let verdict = phase::verdict(message).unwrap_or_default();
                if !["pass", "fail", "blocked"].contains(&verdict.as_str()) {
                    return Some(no_verdict());
                }
                let skipped = match &self.spec {
                    Some(spec) if verdict == "pass" => spec.missing_from(message),
                    _ => Vec::new(),
                };
                let skipped = (!skipped.is_empty()).then(|| skipped.join(", "));
                skipped.map(|ids| format!("the final message says nothing of {ids}"))
            }
            Phase::Review if changed.is_empty() => Some("no review was written".to_string()),
            Phase::Review => {
                let verdict = phase::verdict(message).unwrap_or_default();
                (!phase::REVIEW_VERDICTS.contains(&verdict.as_str())).then(no_verdict)
            }
            Phase::Document if message.trim().is_empty() => {
                Some("the final message is not the text of the pull request".to_string())
            }
            Phase::Scope | Phase::Audit if changed.is_empty() => {
                Some("no document was written".to_string())
            }
            _ => None,
        }
    }

    /// Commits what the guard staged and inspected, and nothing that came
    /// after, besides the status of the spec.
    fn commit(&mut self, phase: Phase) -> Result<String> {
        let dir = &self.job.workspace.dir;
        let status = match phase {
            Phase::Develop => Some("In Progress"),
            Phase::Test => Some("Accepted"),
            _ => None,
        };
        if let (Some(status), Some(spec)) = (status, &self.spec) {
            spec.set_status(dir, status)?;
            git(dir, &["add", "--", &spec.path])?;
        }
        let first_line = self.job.task.lines().next().unwrap_or_default();
        let whole = format!("{}{first_line}", phase.label());
        let title = cut(&whole, TITLE_MAX_CHARS);
        let mut body = format!("Gaia run: {}\nPhase: {}", self.job.id, phase.name());
        if phase == Phase::Develop && title != self.job.task {
            body = format!("{}\n\n{body}", self.job.task);
        }
        git(dir, &["commit", "--quiet", "-m", &title, "-m", &body])?;
        self.head = git::head(dir)?;
        Ok(self.head.clone())
    }

    /// The criteria no code or test of the change names.
    fn untested(&self) -> Result<Vec<String>> {
        let Some(spec) = &self.spec else {
            return Ok(Vec::new());
        };
        let base = &self.job.workspace.base;
        let not_docs = ["diff", base, "--", ".", ":(exclude)docs"];
        Ok(spec.missing_from(&git(&self.job.workspace.dir, &not_docs)?))
    }

    /// Notes the criteria no test names. Some cannot be pinned by one, so it
    /// is for the person at the end to judge.
    fn trace_criteria(&mut self) -> Result<()> {
        self.summary.untested = self.untested()?;
        if !self.summary.untested.is_empty() {
            (self.job.progress)(&format!(
                "no test names {}",
                self.summary.untested.join(", ")
            ));
        }
        Ok(())
    }

    fn keep_pull_request(&mut self, text: &str) -> Result<()> {
        let path = self.log.path().with_extension("pr.md");
        fs::write(&path, redact(text.trim()) + "\n")?;
        self.summary.pull_request = Some(path);
        Ok(())
    }

    fn record(
        &mut self,
        phase: Phase,
        outcome: &Outcome,
        changed: bool,
        checks: &[CheckResult],
        commit: Option<&str>,
    ) -> Result<()> {
        let error = match &outcome.stop {
            Stop::Error(why) | Stop::TimedOut(why) | Stop::Limited { why, .. } => {
                Some(why.as_str())
            }
            _ => None,
        };
        let checks: Vec<serde_json::Value> = checks
            .iter()
            .map(|check| {
                json!({
                    "command": check.command,
                    "passed": check.passed,
                    "started_ms": check.started_ms,
                    "secs": check.secs,
                    "errors": check.errors,
                })
            })
            .collect();
        self.log.write(
            "attempt",
            json!({
                "call": self.calls,
                "attempt": self.summary.attempts,
                "phase": phase.name(),
                "agent": {
                    "session_id": outcome.session_id,
                    "requested_model": phase.model(&self.job.config.routing.models),
                    "model": outcome.model,
                    "runtime_version": outcome.runtime_version,
                    "stop": outcome.stop.name(),
                    "error": error,
                    "turns": outcome.turns,
                    "cost_usd": outcome.cost_usd,
                    "cost_known": outcome.cost_known,
                    "tokens": outcome.tokens,
                    "started_ms": outcome.started_ms,
                    "ended_ms": outcome.ended_ms,
                    "model_turns": outcome.model_turns,
                    "tools": outcome.tools,
                    "denials": outcome.denials,
                    "message": outcome.message,
                },
                "changed": changed,
                "checks": checks,
                "commit": commit,
            }),
        )
    }
}

/// The words of `line` that fit in `max` characters.
pub(crate) fn cut(line: &str, max: usize) -> String {
    if line.chars().count() <= max {
        return line.to_string();
    }
    // One more, in case the last word ends right at the limit.
    let kept: String = line.chars().take(max + 1).collect();
    let words = kept.rsplit_once(' ').map(|(words, _)| words.to_string());
    words.unwrap_or_else(|| line.chars().take(max).collect())
}

fn lines(findings: &[Finding]) -> String {
    let details: Vec<String> = findings
        .iter()
        .map(|finding| format!("- {}", finding.detail))
        .collect();
    details.join("\n")
}

/// How a refusal of the sandbox shows in what a command prints: the system's
/// own words for a file, the proxy's for a host.
const SANDBOX_REFUSALS: [&str; 3] = [
    "Operation not permitted",
    "sandbox_violations",
    "CONNECT tunnel failed",
];

/// A tool call that failed because it was not allowed, and who said so: the
/// hook, or the operating system holding a command to its sandbox.
fn barred_call(tool: &ToolCall) -> Option<Finding> {
    let rule = if tool.error.contains(tool::MARK) {
        "hook"
    } else if SANDBOX_REFUSALS
        .iter()
        .any(|sign| tool.error.contains(sign))
    {
        "sandbox"
    } else {
        return None;
    };
    let detail = format!("{} {}: {}", tool.name, tool.detail, tool.error);
    tool.failed.then(|| Finding::new(rule, detail))
}

/// The shell commands the agent may run without approval: read-only git, and
/// the programs the repository's own checks and fixes use.
pub(super) fn allowed_tools(config: &Config) -> Vec<String> {
    let mut rules: Vec<String> = ["git status", "git diff", "git log"]
        .iter()
        .map(|command| format!("Bash({command} *)"))
        .collect();
    for command in config.checks.iter().chain(&config.fixes) {
        let simple = !command.contains(['&', '|', ';', '<', '>', '$', '`', '(', ')', '\n']);
        let rule = match command.split_whitespace().next() {
            Some(program) if simple => format!("Bash({program} *)"),
            _ => format!("Bash({command})"),
        };
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_cut_between_words() {
        assert_eq!(cut("fix the parser", 14), "fix the parser");
        assert_eq!(cut("fix the parser", 13), "fix the");
        assert_eq!(cut("fix the parser", 7), "fix the");
        assert_eq!(cut("ação", 3), "açã");
    }
}
