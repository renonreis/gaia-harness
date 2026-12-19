//! One card: a session that makes the change, and then writes its pull
//! request.
//!
//! What the session leaves is inspected and checked by Gaia, never taken from
//! its word. When it does not hold, the same session is told why and tries
//! again, with its context still cached. Those corrections are counted for
//! the whole card, and together with the cost ceiling they are what ends a
//! card that goes nowhere.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::Result;
use serde_json::json;

use super::{PhaseUse, Resume, Status, Summary, guard_event, tested};
use crate::config::Config;
use crate::context;
use crate::git::{self, git};
use crate::guard::{Finding, output, tool};
use crate::index::Index;
use crate::phase::{self, Phase};
use crate::redact::redact;
use crate::runlog::RunLog;
use crate::runtime::{AgentRuntime, Call, Outcome, Stop, ToolCall};
use crate::sandbox::{Access, Shell};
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
    /// In dollars, over every call.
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
    allowed: Vec<String>,
    /// What the card names and could be a file, there already or not.
    named: Vec<&'a str>,
    /// The last commit: what a call changed is what differs from it.
    head: String,
    /// The spec an earlier version of Gaia wrote for the card, if it did.
    spec: Option<String>,
    /// The session that wrote the code, which knows best how to correct it
    /// and what to say of it.
    author: Option<String>,
    calls: u32,
    /// The cost each session reported last. See `Stopped::spent`.
    spent: BTreeMap<String, f64>,
    /// What the card is at, and the call and session that would take what
    /// comes next: where it goes on from if it stops now.
    at: Option<Phase>,
    by: Phase,
    session: Option<String>,
}

/// What the runtime is asked for next.
struct Ask {
    /// What the call is named in the log.
    phase: Phase,
    prompt: String,
    resume: Option<String>,
}

/// Why a call did not finish its part.
struct Problem {
    /// What the run ends as when there is no correcting it.
    status: Status,
    reason: String,
    /// What the session is told.
    prompt: String,
}

/// A part that is over.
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
        let access = Access::new(job.config, &job.workspace.dir)?;
        let shell = Shell::new(job.config, &access)?;
        Ok(Self {
            summary,
            log,
            access,
            shell,
            allowed: allowed_tools(job.config),
            named: context::paths(job.task),
            head: job.workspace.base.clone(),
            spec: None,
            author: None,
            calls: 0,
            spent: BTreeMap::new(),
            at: None,
            by: Phase::Develop,
            session: None,
            job,
        })
    }

    /// Takes the card through its session, or on from where it stopped.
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
        let phases: Vec<&str> = phase::plan().into_iter().map(Phase::name).collect();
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
                "model": self.model(),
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
        match self.card(resume) {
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

    /// The model of every call.
    fn model(&self) -> &'a str {
        &self.job.config.routing.models.develop
    }

    /// Picks up what an earlier run of the card left in its worktree.
    fn take_up(&mut self, stop: &Stopped) -> Result<()> {
        self.head = git::head(&self.job.workspace.dir)?;
        self.spec = stop.spec.clone();
        self.summary.spec = stop.spec.clone();
        self.author = stop.author.clone();
        self.spent = stop.spent.clone();
        Ok(())
    }

    /// The change, unless it is made already, and then its pull request.
    fn card(&mut self, resume: Option<&Resume>) -> Result<(), Halt> {
        let first = match resume {
            // Only the text of the pull request was left to write.
            Some(resume) if resume.stop.phase == Some(Phase::Document) => None,
            Some(resume) => Some(self.continuation(resume)),
            None => Some(self.fresh()),
        };
        if let Some(ask) = first {
            // On top of a change that passed, a fix is a commit of its own.
            let phase = match resume.map(|resume| resume.stop.phase) {
                Some(None) => Phase::Debug,
                Some(Some(Phase::Test)) => Phase::Test,
                _ => Phase::Develop,
            };
            self.at = Some(match phase {
                Phase::Test => Phase::Test,
                _ => Phase::Develop,
            });
            let done = self.work(phase, ask)?;
            if done.session.is_some() {
                self.author = done.session;
            }
            if phase != Phase::Test {
                self.ask_for_tests()?;
            }
        }
        self.at = Some(Phase::Document);
        let ask = match &self.author {
            Some(session) => Ask {
                phase: Phase::Document,
                prompt: phase::pull_request(self.job.config.land.language),
                resume: Some(session.clone()),
            },
            None => self.anew(Phase::Document, ""),
        };
        let done = self.work(Phase::Document, ask)?;
        self.keep_pull_request(&done.message)?;
        Ok(())
    }

    /// Asks the session once for tests when its change has none. What it
    /// does then is not inspected for tests again: a change that no test can
    /// observe is the session's to say, and the checks still hold it.
    fn ask_for_tests(&mut self) -> Result<(), Halt> {
        let workspace = self.job.workspace;
        let untested = tested::untested(&workspace.dir, &workspace.base, &self.head)?;
        if untested.is_empty() {
            return Ok(());
        }
        let session = self.author.clone();
        let skipped = match &session {
            None => Some("the session that made the change is not known"),
            Some(_) if self.remaining() < self.job.ceiling * BUDGET_FLOOR => {
                Some("too little of the cost ceiling is left")
            }
            Some(_) => None,
        };
        self.log.write(
            "untested",
            json!({ "files": untested, "asked": skipped.is_none(), "skipped": skipped }),
        )?;
        let Some(session) = session.filter(|_| skipped.is_none()) else {
            return Ok(());
        };
        (self.job.progress)(&format!(
            "the change has no test for {} file(s): asking the session for them",
            untested.len()
        ));
        self.at = Some(Phase::Test);
        let ask = Ask {
            phase: Phase::Test,
            prompt: phase::tests(&untested),
            resume: Some(session),
        };
        self.work(Phase::Test, ask)?;
        Ok(())
    }

    /// The first call of a card that stopped: to the session that knows the
    /// code, with what the person answered. A card that stopped before any
    /// code was written, as one waiting for its spec, starts a session.
    fn continuation(&self, resume: &Resume) -> Ask {
        let stop = &resume.stop;
        let reply = match &resume.answer {
            Some(Answer::Reply(text)) => Some(text.as_str()),
            _ => None,
        };
        let text = phase::go_on(&stop.status, &stop.reason, reply, stop.spec.as_deref());
        let designing = stop.phase.is_some_and(Phase::designs);
        let session = match designing {
            true => None,
            false => stop.author.clone().or_else(|| stop.session.clone()),
        };
        match session {
            Some(session) => Ask {
                phase: match stop.by {
                    Phase::Develop => Phase::Develop,
                    _ => Phase::Debug,
                },
                prompt: text,
                resume: Some(session),
            },
            None => self.anew(Phase::Develop, &text),
        }
    }

    /// A call in a new session, told what its lost one was asked.
    fn anew(&self, phase: Phase, text: &str) -> Ask {
        if phase == Phase::Document {
            return Ask {
                phase,
                prompt: phase::pull_request_anew(
                    self.job.task,
                    &self.job.workspace.base,
                    self.job.config.land.language,
                ),
                resume: None,
            };
        }
        let mut ask = self.fresh();
        ask.phase = phase;
        ask.prompt = format!(
            "{}\n\nThis task was worked on before, in a conversation that is lost; what was done \
             is in the files and the commits.\n\n{text}",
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
            spec: self.spec.clone(),
            reviewed: false,
            plan: phase::plan(),
            branch: workspace.branch.clone(),
            worktree: workspace.dir.to_string_lossy().into_owned(),
            slug: workspace.slug.clone(),
            base: workspace.base.clone(),
            spent: self.spent.clone(),
        })
    }

    /// Runs `phase` until what it must leave behind is there and committed.
    fn work(&mut self, phase: Phase, mut ask: Ask) -> Result<Done, Halt> {
        loop {
            let outcome = self.call(&ask)?;
            let session = match outcome.session_id.as_str() {
                "" => ask.resume,
                id => Some(id.to_string()),
            };
            if phase.writes_code() && session.is_some() {
                // A correction goes to it, and so does a person's answer.
                self.author = session.clone();
            }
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

    /// The session from its beginning.
    fn fresh(&self) -> Ask {
        Ask {
            phase: Phase::Develop,
            prompt: phase::session(self.job.task),
            resume: None,
        }
    }

    fn index(&self) -> Result<Index> {
        let stored = Index::load(&self.job.root.join(STATE_DIR).join("index.json"));
        let (index, _) = Index::build(&self.job.workspace.dir, stored.as_ref())?;
        Ok(index)
    }

    /// What a new session is told besides its prompt. Built for each one,
    /// since a run before it may have changed the files.
    fn context(&self) -> Result<String> {
        let index = self.index()?;
        let mut names = self.job.task.to_string();
        if let Some(spec) = &self.spec {
            names.push('\n');
            names.push_str(spec);
        }
        Ok(format!(
            "{}\n\n{}",
            phase::preamble(&self.job.config.checks),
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
            None => Some(self.context()?),
            Some(_) => None,
        };
        let mut access = self.access.clone();
        access.ownership = ask.phase.ownership(&self.named);
        access.web_search = config.sandbox.web_search;
        let mut allowed = self.allowed.clone();
        if access.web_search {
            // The hook only refuses. The runtime has to be told it may, too.
            allowed.push("WebSearch".to_string());
        }
        let call = Call {
            dir: &self.job.workspace.dir,
            prompt: &ask.prompt,
            system: system.as_deref(),
            resume: ask.resume.as_deref(),
            model: self.model(),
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
        let mut outcome = match self.job.runtime.run(&call) {
            Ok(outcome) => outcome,
            Err(error) => {
                return Err(Halt::Because(Status::AgentError, format!("{error:#}")));
            }
        };
        self.own_cost(ask.resume.as_deref(), &mut outcome);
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

    /// Makes the cost of `outcome` that of the call alone. A call that
    /// resumes a session reports what the whole session cost, the calls
    /// before it included. A total below the last one means the runtime
    /// counted again from zero, so it is this call's own.
    fn own_cost(&mut self, resumed: Option<&str>, outcome: &mut Outcome) {
        let before = resumed.and_then(|session| self.spent.get(session).copied());
        let reported = outcome.cost_usd;
        if let Some(before) = before
            && reported >= before
        {
            outcome.cost_usd = reported - before;
        }
        let session = match outcome.session_id.as_str() {
            "" => resumed,
            id => Some(id),
        };
        if let Some(session) = session
            && outcome.cost_known
        {
            self.spent.insert(session.to_string(), reported);
        }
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
    /// it if `phase` is over. `by` is how the call was named, which differs
    /// from `phase` when it was a correction.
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

        let mut problem = self.problem(phase, outcome, &diff, &checks);
        if let Some(problem) = &mut problem
            && !undone.is_empty()
        {
            problem.prompt.push_str(&format!(
                "\n\nThis was undone, and is not for you to change:\n{}",
                lines(&undone)
            ));
        }
        let commit = match problem {
            None if !diff.changed.is_empty() => Some(self.commit(phase)?),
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
        &self,
        phase: Phase,
        outcome: &Outcome,
        diff: &output::Diff,
        checks: &[CheckResult],
    ) -> Option<Problem> {
        if let Some(first) = diff.findings.first() {
            return Some(Problem {
                status: Status::Blocked,
                reason: format!("the change was barred: {}", first.detail),
                prompt: format!(
                    "The change cannot be accepted:\n{}\n\n\
                     Do the task without that. If it needs a secret, read it from the \
                     environment when the program runs.",
                    lines(&diff.findings)
                ),
            });
        }
        // Asked for tests, the session may answer that none fits.
        if phase.writes_code() && phase != Phase::Test && diff.changed.is_empty() {
            return Some(Problem {
                status: Status::ChecksFailed,
                reason: "the agent changed no file".to_string(),
                prompt: "You changed no file, so the task is not done. Nobody can answer \
                         questions: decide what the task needs, make the change, then stop."
                    .to_string(),
            });
        }
        if let Some(failed) = checks.iter().find(|check| !check.passed) {
            return Some(Problem {
                status: Status::ChecksFailed,
                reason: format!("`{}` failed", failed.command),
                prompt: format!(
                    "The change is not done: `{}` failed.\n\n{}\n\n\
                     Fix the cause in the code. Do not weaken or delete a test to make it pass.",
                    failed.command, failed.errors
                ),
            });
        }
        if phase == Phase::Document && outcome.message.trim().is_empty() {
            let why = "the final message is not the text of the pull request";
            return Some(Problem {
                status: Status::PhaseFailed,
                reason: format!("`{}` did not do its part: {why}", phase.name()),
                prompt: format!(
                    "Your part is not over: {why}. Reply with nothing else: write the text of \
                     its pull request as asked."
                ),
            });
        }
        None
    }

    /// Commits what the guard staged and inspected, and nothing that came
    /// after.
    fn commit(&mut self, phase: Phase) -> Result<String> {
        let dir = &self.job.workspace.dir;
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
                    "requested_model": self.model(),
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
