//! A task from the issue to the pull request. Each stage starts from what is in the record, so running the same
//! command again continues from where it stopped, after an answer, a pause or a crash.
use crate::adjust::Adjustment;
use crate::config::{self, Effective, Limits, Personal, Project};
use crate::git::{Release, Repo, applied};
use crate::layer::{self, Layer};
use crate::measure::Measures;
use crate::progress::{PREPARING, Waiting};
use crate::record::{Question, Record, Task, Usage};
use crate::stop::{Phase, Work};
use crate::usage::PaidBy;
use crate::{Kind, Result, Stop, agent, cmd, fail, github, guard, keep, login, person, private, review, stage, stop};
use std::cell::Cell;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MODEL: &str = "claude-opus-5-6";
const EFFORT: &str = "medium";
/// Minutes that the person gives to a review whose task has no time left, each time they run it again.
pub(crate) const REVIEW_EXTRA: u64 = 10;
/// Minutes that a review of a task needs to start: the longest one that ended took this long.
pub(crate) const REVIEW_NEEDS: u64 = 6;
/// The same as `REVIEW_EXTRA` for a task that is still before its pull request, to write, check and review.
const EXTRA: u64 = 15;
/// Going on with such a task could undo what the person lowered.
pub(crate) const UNKNOWN_LIMITS: &str =
    "is from an earlier version of gaia, which did not record its lower limits. Go on with it once by yourself";
/// Where the project is, in every sandbox.
pub(crate) const REPO: &str = "/work/repo";

#[derive(Default)]
pub struct Options {
    pub issue: u64,
    pub base: Option<String>,
    pub limits: Limits,
    pub restart: bool,
    /// Whether this run may give time to a task that has none left. Only what the person types sets it: whatever starts a
    /// task by itself leaves it `false`, and then the task keeps waiting.
    /// Without it, the limits are the ones recorded with the task, too.
    pub extra_time: bool,
    /// A question is left for later, even with a terminal: something else is waiting for its turn. A task that started is
    /// only taken if `goes_on` allows it.
    pub unattended: bool,
}

pub(crate) struct Harness {
    pub state: PathBuf,
    pub record: Record,
    pub personal: Personal,
    pub repo: Repo,
    pub name: String,
    pub default_branch: String,
    pub options: Options,
    /// Set when the person had the task continue, to give it time. See `more_time`.
    extra: Option<Extra>,
    /// Until the first step of this run, or of what goes on after a pause: what comes next was left by an earlier one.
    pub continuing: Cell<bool>,
    /// When the time of this step began to count, and how much there was.
    pub time: Cell<(Instant, Duration)>,
    /// Of this task. Nothing else works on it.
    _lock: Option<File>,
}

/// The time that this run may give, counted from the seconds that the task had used when it started.
struct Extra {
    from: u64,
    /// What was missing is the review: the time is for nothing else.
    review: bool,
}

impl Extra {
    fn of(options: &Options, t: &Task, writing_is_next: bool) -> Option<Self> {
        let review = t.stage == "review" && !writing_is_next;
        options.extra_time.then_some(Self { from: t.seconds, review })
    }
}

/// What the base commit says about the project.
pub(crate) struct Rules {
    pub project: Project,
    pub limits: Effective,
    pub domains: String,
    pub standards: String,
    /// Which sandbox the project gets.
    pub stack: &'static str,
    /// Installs the packages the project locked, before the agent or the checks need them.
    pub install: Option<&'static str>,
    /// The last releases before the base commit, for the checks that compare with them.
    pub releases: Vec<Release>,
    /// Folder where the project keeps its decision records.
    pub records: Option<String>,
    /// What was asked for, if this task changes a pull request that is already open.
    pub adjustment: Option<Adjustment>,
}

impl Rules {
    pub fn adjusting(&self) -> String {
        self.adjustment.as_ref().map(Adjustment::told).unwrap_or_default()
    }
}

const KEPT: &str = "The last copy of the work is kept, if there was one.";

/// What a pull request that is over leaves to do.
enum Next {
    /// It is not over, or there is none.
    Pick,
    End(Task),
    /// The issue changed after the task and was approved again.
    Again(Task, github::Issue),
}

/// `true` when the task ended in a pull request with the checks passing.
pub fn run(options: Options) -> Result<bool> {
    keep::in_place(Work::new(Phase::Starting, options.issue), || run_in_place(options))
}

/// The same, for who already has a place.
pub(crate) fn run_in_place(options: Options) -> Result<bool> {
    let h = start(options)?;
    let next = h.after_pull_request();
    if let Ok(Next::End(t)) = &next {
        stop::now(|| Ok(()), |w| w.over(t))?;
    }
    if let Some(why) = keep::merges(&h.record, &h.lock_name())? {
        warn!("gaia: {why}");
    }
    keep::finished_worktrees(&h.record, &h.lock_name())?;
    let t = match next? {
        Next::End(t) => return h.end(&t, Ok(true)),
        Next::Again(earlier, issue) => h.again(earlier, issue)?,
        Next::Pick => h.pick()?,
    };
    h.go(t)
}

/// The same for an adjustment of the pull request that the task opened.
pub fn adjust(options: Options, text: &str, reason: &str) -> Result<bool> {
    keep::in_place(Work::new(Phase::Adjusting, options.issue), || {
        let h = start(options)?;
        let t = h.start_adjustment(text, reason)?;
        h.go(t)
    })
}

/// Everything that does not need GitHub. The record is the one in `state`.
pub(crate) fn open(options: Options, repo: Repo, state: PathBuf) -> Result<Harness> {
    let (name, default_branch) = (String::new(), String::new());
    let (personal, record) = (Personal::load(config::personal_folder())?, Record::open(&state)?);
    let (continuing, time) = (Cell::new(true), Cell::new((Instant::now(), Duration::ZERO)));
    Ok(Harness {
        state,
        record,
        personal,
        repo,
        name,
        default_branch,
        options,
        extra: None,
        continuing,
        time,
        _lock: None,
    })
}

fn start(options: Options) -> Result<Harness> {
    let state = config::state_folder()?;
    let mut h = open(options, Repo::here()?, state)?;
    recover(&h.state, &h.record, "")?;
    (h.name, h.default_branch) = github::repository(&h.repo)?;
    // Before the lock, so that `gaia stop` never sees one of nobody.
    stop::now(|| Ok(()), |w| (w.name, w.repo) = (h.lock_name(), h.name.clone()))?;
    h._lock = keep::lock(&h.state, &h.lock_name())?;
    if h._lock.is_none() {
        return fail(format!("issue #{} is already being worked on; see `gaia status`", h.options.issue));
    }
    // Whoever was cleaning up what is of this issue may have died before the end.
    recover(&h.state, &h.record, &h.lock_name())?;
    if let Some(warning) = github::login_warning(&h.repo, &h.name)? {
        warn!("gaia: {warning}");
        if login::token().is_some() {
            person::notify(&h.personal, &warning);
        }
    }
    Ok(h)
}

/// Removes what a dead `gaia` left behind. Sandboxes, only of the runs that this record knows and that never ended. What is
/// of a task at work stays.
pub(crate) fn recover(state: &Path, record: &Record, mine: &str) -> Result<()> {
    keep::not_searched(state, record, mine)?;
    for (step, run, outcome) in record.unfinished()? {
        let Some(_free) = keep::free_run(state, record, mine, &run)? else { continue };
        // Read again: until now, whoever was working on it could end it.
        if !record.unfinished()?.iter().any(|(s, ..)| *s == step) {
            continue;
        }
        warn!("gaia was interrupted during run {run}; cleaning up its sandboxes");
        // Without Docker, the step stays open in the record and the cleanup is tried again next time.
        let layer = Layer::new(state, &run, "rust")?;
        layer.destroy_all().map_err(|e| Stop::Around(format!("could not clean up. Is Docker running? {e}")))?;
        record.save_paid_by(step, PaidBy::one(layer.paid_by()))?;
        record.end_step(step, outcome, (outcome == "interrupted").then_some(Kind::Interrupted), "")?;
    }
    Ok(())
}

/// Why nothing but the person may go on with this started task, if nobody is working on it. Each time it may, something new
/// happened: `gaia` was stopped or died, or the person answered. After a failure that is not about the task, the queue also
/// stops, so the person starts it again. So a task is never repeated without an end.
pub(crate) fn goes_on(record: &Record, t: &Task) -> Result<Option<String>> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let may = match t.state.as_str() {
        "running" | "interrupted" => true,
        "paused" => t.resumes_at.is_some_and(|at| at <= now),
        // A no about security waits for another answer, and so does what the author did not change in the round for it.
        "waiting" => {
            t.asks
                && record.questions(t.id)?.iter().all(|q| q.answer.is_some() && !q.refused())
                && review::still_refused(record, t)?.is_empty()
        }
        _ => false,
    };
    let run = |why: &str| Some(format!("it {why}. In {}: gaia run {}", t.folder, t.issue));
    Ok(match may {
        false => Some(format!("its task is {}. See, in {}: gaia status {}", t.state, t.folder, t.issue)),
        true if t.cut_twice() => run("was cut twice, so it waits for you"),
        true if t.limits.is_none() => run(UNKNOWN_LIMITS),
        true => None,
    })
}

impl Harness {
    fn go(mut self, mut t: Task) -> Result<bool> {
        self.options.limits = t.limits.unwrap_or_default();
        self.extra = Extra::of(&self.options, &t, self.record.writing_is_next(t.id)?);
        let done = self.repo.fetch_tags(&self.name).and_then(|()| self.finish(&mut t));
        self.end(&t, done)
    }

    fn end(&self, t: &Task, done: Result<bool>) -> Result<bool> {
        person::total(&self.record, t.id)?;
        keep::old_copies(&self.state, &self.record, &self.lock_name())?;
        keep::old_logs(&self.state, &self.record, &self.lock_name());
        done
    }

    pub(crate) fn view(&self, url: &str) -> Result<github::PullRequest> {
        keep::view(&self.record, &self.repo, url)
    }

    fn lock_name(&self) -> String {
        keep::name(&self.name, self.options.issue)
    }

    pub(crate) fn ready_label(&self) -> &str {
        self.personal.ready_label.as_deref().unwrap_or("ready")
    }

    /// Ends the task if its pull request was merged. This comes before the issue, which the merge closes, and it does not
    /// matter who made the commits: the person accepted them. Only an issue open again with another text starts more work.
    fn after_pull_request(&self) -> Result<Next> {
        let latest = self.record.latest(&self.name, self.options.issue)?;
        let over = |t: &Task| self.options.restart || t.state == "cancelled" || t.state == "stopped";
        let Some(mut t) = latest.filter(|t| !over(t)) else { return Ok(Next::Pick) };
        keep::unsaved_merge(&self.record, &self.repo, &mut t)?;
        let Some(url) = t.pr.clone() else { return Ok(Next::Pick) };
        match self.view(&url)?.state.as_str() {
            "MERGED" => {
                keep::end_merged(&self.record, &mut t)?;
                say!("Issue #{}: the pull request was merged, so the task is done. {url}", t.issue);
                // The queue started this because of a new approval, which must not end as if there was nothing to do.
                Ok(match self.changed(&t, !self.options.unattended)? {
                    Some(issue) => Next::Again(t, issue),
                    None => Next::End(t),
                })
            }
            "CLOSED" => {
                let why = keep::closed(&url, t.issue);
                if t.state == "done" {
                    (t.state, t.kind, t.reason) = ("waiting".into(), Some(Kind::Other), why.clone());
                    self.record.save(&t)?;
                }
                match self.changed(&t, true)? {
                    Some(issue) => {
                        t.kind = None;
                        t.reason =
                            format!("{url} was closed without a merge; the issue changed and was approved again");
                        Ok(Next::Again(t, issue))
                    }
                    None => Err(Stop::Waiting(Kind::Other, why)),
                }
            }
            _ => Ok(Next::Pick),
        }
    }

    /// The issue, if it is not what the task did. If `may_fail`, one that cannot be read, such as a deleted one, asks for
    /// nothing new.
    fn changed(&self, t: &Task, may_fail: bool) -> Result<Option<github::Issue>> {
        let before = github::Issue { title: t.title.clone(), body: t.request.clone() };
        match github::changed_issue(&self.repo, &self.name, t.issue, self.ready_label(), &before) {
            Err(Stop::Failed(why) | Stop::Around(why)) => {
                let why = format!("could not see if issue #{} changed: {why}", t.issue);
                if !may_fail {
                    return Err(Stop::Around(why));
                }
                warn!("gaia: {why}");
                Ok(None)
            }
            result => result,
        }
    }

    /// A new task for an issue whose pull request is over. The earlier one ends only when this one is recorded.
    fn again(&self, mut earlier: Task, issue: github::Issue) -> Result<Task> {
        no_secret(&issue)?;
        let mut t = self.new_task(issue)?;
        keep::untouched(&self.state, &self.record, &earlier)?;
        say!("Issue #{}: the issue changed and was approved again; starting a new task", t.issue);
        if keep::worktree(&self.state, &earlier).exists() {
            keep::forget(&self.state, &earlier)?;
        }
        (earlier.state, earlier.stage) = ("done".into(), "done".into());
        self.record.together(|| self.record.save(&earlier).and_then(|()| self.record.add_task(&mut t)))?;
        Ok(t)
    }

    /// The task to continue, or a new one.
    fn pick(&self) -> Result<Task> {
        let number = self.options.issue;
        let issue = github::ready_issue(&self.repo, &self.name, number, self.ready_label())?;
        no_secret(&issue)?;
        let latest = self.record.latest(&self.name, number)?;
        if let Some(mut t) = latest {
            let same = t.title == issue.title && t.request == issue.body;
            // Asked again: until the lock, someone else could work on it.
            if self.options.unattended
                && let Some(why) = if same { goes_on(&self.record, &t)? } else { Some("the issue changed".into()) }
            {
                return Err(Stop::Waiting(Kind::Other, format!("issue #{number} was left alone: {why}")));
            }
            let why = match t.state.as_str() {
                _ if self.options.restart => "starting over, as asked",
                "stopped" => "it had stopped; starting over",
                "cancelled" => "it had been cancelled; starting over",
                _ if !same => "the issue changed and was approved again; starting over",
                _ => {
                    say!("Continuing issue #{number} from the stage: {}", t.stage);
                    t.cuts += u64::from(t.died());
                    if t.state == "running" {
                        t.kind = Some(Kind::Interrupted);
                    }
                    // Counted once, even if this one is cut before the first stage.
                    if t.state == "running" || t.state == "paused" {
                        t.state = "interrupted".into();
                    }
                    if self.options.extra_time {
                        t.limits = Some(self.options.limits);
                    }
                    self.record.save(&t)?;
                    return Ok(t);
                }
            };
            keep::untouched(&self.state, &self.record, &t)?;
            say!("Issue #{number}: {why}");
            keep::discard(&self.state, &self.record, &mut t, "cancelled", Kind::Other, why)?;
        }
        let mut t = self.new_task(issue)?;
        self.record.add_task(&mut t)?;
        Ok(t)
    }

    /// From the current base branch, on a branch of its own. It is not in the record yet.
    fn new_task(&self, issue: github::Issue) -> Result<Task> {
        let number = self.options.issue;
        let base = self.options.base.clone();
        let base = match base {
            Some(base) => base,
            None => {
                let text = self.repo.show(&self.repo.fetch(&self.name, &self.default_branch)?, "gaia.toml")?;
                toml::from_str::<Project>(&text.unwrap_or_default())?.base.unwrap_or(self.default_branch.clone())
            }
        };
        let earlier = self.record.tasks()?.iter().filter(|t| t.repo == self.name && t.issue == number).count();
        Ok(Task {
            repo: self.name.clone(),
            issue: number,
            base_commit: self.repo.fetch(&self.name, &base)?,
            base,
            branch: branch(number, &issue.title, earlier),
            title: issue.title,
            request: issue.body,
            // `running` is only from its first stage on, so that nothing before it looks like a crash.
            state: "interrupted".into(),
            stage: "plan".into(),
            folder: self.repo.0.to_string_lossy().into_owned(),
            limits: Some(self.options.limits),
            ..Task::default()
        })
    }

    /// Records how the task ended. Only the cleanup is left, so nothing after this asks the person to go on with it.
    fn save_end(&self, t: &Task) -> Result<()> {
        stop::now(|| self.record.save(t), |w| w.over(t))
    }

    /// Goes through the stages and records how it ended.
    fn finish(&self, t: &mut Task) -> Result<bool> {
        loop {
            (t.state, t.kind, t.reason) = ("running".into(), None, String::new());
            (t.resumes_at, t.asks) = (None, false);
            stop::now(|| self.record.save(t), |w| w.phase = Phase::Working)?;
            // What is already on GitHub is for the person to continue, not something to start over.
            let result = self.advance(t).map_err(|stop| match (stop, &t.pr) {
                (Stop::Limit(kind, why), Some(pr)) => {
                    Stop::Waiting(kind, format!("{why}\nThe pull request stays open: {pr}"))
                }
                (Stop::NoSpace(why), pr) => {
                    let pr = pr.as_ref().map_or_else(String::new, |pr| format!("\nThe pull request stays open: {pr}"));
                    Stop::Waiting(Kind::Disk, format!("{why}. {KEPT} Free some space and run it again{pr}"))
                }
                (stop, _) => stop,
            });
            let stop = match result {
                Err(stop) => stop,
                // Nothing is left to write, and a later `gaia run` of a split adjustment says the same again.
                Ok(_) if self.record.questions(t.id)?.iter().any(Question::splits) => {
                    let text = person::split(t)?;
                    self.save_end(t)?;
                    say!("\n{text}");
                    return Ok(false);
                }
                Ok(images) => {
                    (t.state, t.stage) = ("done".into(), "done".into());
                    self.save_end(t)?;
                    let pr = t.pr.clone().unwrap_or_default();
                    let how = if t.merge.is_some() { "was merged, so the task is done" } else { "is ready to review" };
                    let text = format!("Issue #{}: the pull request {how}. {pr}", t.issue);
                    say!("\n{text}{images}");
                    person::notify(&self.personal, &text);
                    return Ok(true);
                }
            };
            (t.kind, t.reason) = (Some(stop.kind()), stop.to_string());
            match &stop {
                Stop::Paused(resumes_at) => {
                    (t.state, t.resumes_at) = ("paused".into(), *resumes_at);
                    self.record.save(t)?;
                    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    let Some(at) = resumes_at else {
                        self.save_end(t)?;
                        person::notify(&self.personal, &format!("Issue #{}: the usage limit was reached", t.issue));
                        return Err(stop);
                    };
                    let wait = at.saturating_sub(now);
                    say!("The usage limit was reached. It resets in {} min; waiting.", wait.div_ceil(60));
                    let wait = Duration::from_secs(wait);
                    let _waiting = Waiting::up_to(wait, "Waiting for the usage limit to reset");
                    let _ = stop::wait(wait);
                    continue;
                }
                // Without a notice: the person is who asked.
                Stop::Asked => {
                    t.state = "interrupted".into();
                    self.record.save(t)?;
                    return Err(stop);
                }
                // Nothing about the task failed, so whoever left it alone can go on with it. The queue says why it stops.
                Stop::Around(_) if self.options.unattended => {
                    t.state = "interrupted".into();
                    self.record.save(t)?;
                    return Err(stop);
                }
                Stop::Waiting(..) | Stop::Refused(_) | Stop::NoSpace(_) | Stop::Time(_) => {
                    let questions = self.record.questions(t.id)?;
                    // From the record, which knows what is in the worktree now.
                    let saved = self.record.latest(&t.repo, t.issue)?;
                    let refused = saved.map(|t| review::still_refused(&self.record, &t)).transpose()?;
                    t.asks = questions.iter().any(|q| q.answer.is_none() || q.refused())
                        || refused.is_some_and(|all| !all.is_empty());
                    t.state = "waiting".into();
                }
                Stop::Limit(kind, _) => {
                    t.state = "stopped".into();
                    let reason = t.reason.clone();
                    // Why it stopped is still worth more than a worktree that could not be removed.
                    if let Err(why) = keep::discard(&self.state, &self.record, t, "stopped", *kind, &reason) {
                        warn!("gaia: the worktree stays: {why}");
                    }
                }
                // The stage can be tried again: what failed was around the agent.
                Stop::Failed(_) | Stop::Around(_) | Stop::GaveUp(_) => t.state = "failed".into(),
            }
            self.save_end(t)?;
            // The details are in the terminal and in the record.
            let why = match &stop {
                Stop::Failed(_) | Stop::Around(_) | Stop::GaveUp(_) if t.stage == "review" => {
                    format!("the review failed. See: gaia status {}", t.issue)
                }
                _ if self.record.questions(t.id)?.iter().any(|q| q.kind == "security" && q.answer.is_none()) => {
                    format!("there is a question about security. See: gaia status {}", t.issue)
                }
                _ => t.reason.clone(),
            };
            person::notify(&self.personal, &format!("Issue #{} {}: {why}", t.issue, t.state));
            return Err(stop);
        }
    }

    /// Goes through the stages. What it returns, or adds to why it stopped, is what the last message says about images.
    fn advance(&self, t: &mut Task) -> Result<String> {
        stop::check()?;
        let rules = self.rules(t)?;
        // These go on with the same command, so they are not the end.
        let goes_on = |kind: &Kind| matches!(kind, Kind::Time | Kind::Disk | Kind::Other);
        match self.stages(t, &rules) {
            Ok(()) => self.without_images(t, &rules),
            Err(Stop::Waiting(kind, why)) if !goes_on(&kind) => {
                Err(Stop::Waiting(kind, why + &self.without_images(t, &rules)?))
            }
            Err(Stop::Limit(kind, why)) if !goes_on(&kind) => {
                Err(Stop::Limit(kind, why + &self.without_images(t, &rules)?))
            }
            Err(stop) => Err(stop),
        }
    }

    fn stages(&self, t: &mut Task, rules: &Rules) -> Result<()> {
        self.continuing.set(true);
        while t.stage != "done" {
            stop::check()?;
            if let Err(why) = keep::back_up(&self.record) {
                warn!("gaia: {why}");
            }
            match (self.advance_one(t, rules), &t.pr) {
                (Err(Stop::Time(why)), pr) => {
                    let pr = pr.as_ref().map_or_else(|| KEPT.into(), |pr| format!("The pull request stays open: {pr}"));
                    return Err(Stop::Waiting(Kind::Time, format!("{why}\n{pr}\n{}", self.after_time(t, rules)?)));
                }
                (Err(Stop::Refused(why)), Some(pr)) => {
                    let (why, next) = (why.trim_end_matches(agent::REWRITE), self.way_out(t)?);
                    return Err(Stop::Waiting(
                        Kind::Refusal,
                        format!("{why}\nThe pull request stays open: {pr}\nTo go on, {next}"),
                    ));
                }
                (result, _) => result?,
            }
            self.record.save(t)?;
        }
        Ok(())
    }

    /// What to do when there is no time to write.
    pub(crate) fn after_time(&self, t: &Task, rules: &Rules) -> Result<String> {
        Ok(match (self.lowered(t, rules)?, &t.pr) {
            (Some(next), _) => next,
            // Running it again would find no time again.
            (None, Some(_)) => format!("To go on, {}", self.way_out(t)?),
            (None, None) => format!(
                "To go on from there, with up to {EXTRA} more minutes: gaia run {0}\nOr {1}\nOr give up with: gaia cancel {0}",
                t.issue,
                self.way_out(t)?
            ),
        })
    }

    /// What to do when the time of the task did not end, and only a lower `--minutes` of this run did.
    pub(crate) fn lowered(&self, t: &Task, rules: &Rules) -> Result<Option<String>> {
        let next = format!("There is time without the lower --minutes. To go on: gaia run {}", t.issue);
        Ok((self.seconds_left(t, rules)? > 0).then_some(next))
    }

    /// Of the limit of time, without what this run lowered or gave.
    pub(crate) fn seconds_left(&self, t: &Task, rules: &Rules) -> Result<u64> {
        let used = self.record.latest(&t.repo, t.issue)?.map_or(0, |t| t.seconds);
        Ok((self.all_minutes(rules) * 60).saturating_sub(used))
    }

    /// The limit of time without what this run lowered.
    fn all_minutes(&self, rules: &Rules) -> u64 {
        config::limits(self.personal.limits, rules.project.limits, Limits::default()).minutes
    }

    fn advance_one(&self, t: &mut Task, rules: &Rules) -> Result<()> {
        match t.stage.as_str() {
            "plan" => self.plan(t, rules),
            "execute" | "fix" => self.execute(t, rules),
            "review" => self.review(t, rules),
            "rework" | "revise" => self.rework(t, rules),
            "publish" => self.publish(t, rules),
            "ci" => self.ci(t, &rules.project),
            other => fail(format!("the stage `{other}` is not from this version of gaia")),
        }
    }

    pub(crate) fn rules(&self, t: &Task) -> Result<Rules> {
        let adjustment = Adjustment::of(&self.record, t)?;
        // An adjustment starts from the pull request, which must not change its own rules either.
        let from = match adjustment {
            Some(_) => self.repo.text(&["merge-base", &self.repo.fetch(&self.name, &t.base)?, &t.base_commit])?,
            None => t.base_commit.clone(),
        };
        let has = |path: &str| Ok::<_, Stop>(!self.repo.text(&["ls-tree", &from, path])?.is_empty());
        let stacks: Vec<&str> = if has("Cargo.toml")? { vec!["rust"] } else { vec![] }
            .into_iter()
            .chain(has("package.json")?.then_some("web"))
            .collect();
        let text = self.repo.show(&from, "gaia.toml")?;
        let project = Project::parse(text.as_deref(), stacks.contains(&"rust"))?;
        let mut records = None;
        for folder in ["docs/adr/", "docs/decisions/", "adr/"] {
            if records.is_none() && has(folder)? {
                records = Some(folder.to_string());
            }
        }
        Ok(Rules {
            limits: config::limits(self.personal.limits, project.limits, self.options.limits),
            domains: config::domains(&self.personal, &project)?,
            standards: self.personal.standards(&stacks)?,
            stack: if stacks == ["web"] { "web" } else { "rust" },
            install: (stacks == ["web"] && has("pnpm-lock.yaml")?).then_some("pnpm install --frozen-lockfile"),
            releases: self.repo.releases(&t.base_commit)?,
            project,
            records,
            adjustment,
        })
    }

    /// One recorded run: its own sandboxes, watched by the time limit and destroyed at the end. `work` returns what
    /// the attempt did wrong; with nothing wrong, it passed.
    pub(crate) fn step(
        &self,
        t: &Task,
        attempt: u64,
        rules: &Rules,
        work: impl FnOnce(&Layer, i64) -> Result<Vec<String>>,
    ) -> Result<Vec<String>> {
        self.continuing.set(false);
        let run = self.record.new_run()?;
        // The time already spent comes from the record: a crash does not give it back.
        let before = self.record.latest(&t.repo, t.issue)?.map_or(0, |t| t.seconds);
        let (minutes, mut limit) = (rules.limits.minutes, rules.limits.minutes * 60);
        // With a pull request open, what is missing is asked for with another task, which has its own time.
        let extra = self.extra.as_ref().filter(|e| if e.review { t.stage == "review" } else { t.pr.is_none() });
        if let Some(Extra { from, review }) = extra {
            // A lower --minutes must not make a task that has time look like one without it, and get more.
            let (minutes, most, had_none) = match review {
                true => (minutes, REVIEW_EXTRA, self.record.review_had_no_time(t.id)?),
                false => (self.all_minutes(rules), EXTRA, false),
            };
            if let Some(more) = more_time(minutes, self.options.limits.minutes, *from, had_none, most) {
                let what = if *review { "this review, and for nothing else" } else { "this task" };
                limit = from + more * 60;
                say!("Up to {} minute(s) for {what}", limit.saturating_sub(before).div_ceil(60));
            }
        }
        let (limit, left) = (Duration::from_secs(limit), limit.saturating_sub(before));
        let short = t.stage == "review" && left < REVIEW_NEEDS * 60;
        // Nothing is created, and the agent is not even called.
        if left == 0 || short {
            let step = self.record.start_step(t, attempt, &run, self.model(), self.effort())?;
            let stop = if short {
                Stop::Time(format!(
                    "the review did not start: it needs {REVIEW_NEEDS} minutes, and {} were left of the limit of {} \
                     minute(s) for this task",
                    left / 60,
                    limit.as_secs() / 60
                ))
            } else {
                layer::no_time(limit)
            };
            self.record.save_usage(step, &Usage::nothing())?;
            let _ = self.record.save_measures(step, &Measures::default());
            self.record.end_step(step, "out of time", Some(stop.kind()), &stop.to_string())?;
            return Err(stop);
        }
        let layer = Layer::new(&self.state, &run, rules.stack)?;
        say!("== {} {attempt} (run {run})", t.stage);
        // Before anything is created. The task waits: what was already done is still good when there is space again.
        layer.host_disk().map_err(|e| match e {
            Stop::Limit(kind, why) => Stop::Waiting(kind, format!("{why}. Free some space and run it again")),
            e => e,
        })?;
        let preparing = Waiting::on(PREPARING);
        layer.build()?;
        drop(preparing);
        let step = self.record.start_step(t, attempt, &run, self.model(), self.effort())?;
        // Only now: without time, disk or Docker, the task still waits for the same thing.
        self.record.went_on(t.id)?;
        let (saver, id) = (Record::open(&self.state)?, t.id);
        let save = move |s| drop(saver.save_seconds(id, s));
        let keeper = Record::open(&self.state)?;
        // Numbers that could not be kept are not known, and that is all.
        let measured = move |m: &Measures| drop(keeper.save_measures(step, m));
        let result = layer.watch(Duration::from_secs(before), limit, save, measured, || {
            self.time.set((Instant::now(), Duration::from_secs(left)));
            private::write(&layer.folder().join("original.tar"), self.repo.archive(&t.base_commit)?)?;
            work(&layer, step)
        });
        layer.destroy_all()?;
        let (outcome, detail) = match &result {
            Ok(problems) if problems.is_empty() => ("passed", String::new()),
            // It worked, and what it found stops the change.
            Ok(problems) if t.stage == "review" => ("findings", problems.join("\n")),
            Ok(problems) => ("failed", problems.join("\n")),
            Err(Stop::Limit(_, e)) => ("limit", e.clone()),
            Err(Stop::NoSpace(e)) => ("no space", e.clone()),
            Err(Stop::Refused(e)) => ("refused", e.trim_end_matches(agent::REWRITE).into()),
            Err(Stop::Time(e)) => ("out of time", e.clone()),
            Err(Stop::Paused(_)) => ("paused", String::new()),
            Err(e @ Stop::Asked) => ("interrupted", e.to_string()),
            Err(Stop::Waiting(_, e)) => ("waiting", e.clone()),
            Err(Stop::GaveUp(e)) => ("gave up", e.clone()),
            Err(Stop::Failed(e) | Stop::Around(e)) => ("error", e.clone()),
        };
        let kind = match &result {
            Err(stop) => Some(stop.kind()),
            Ok(problems) if problems.is_empty() => None,
            Ok(_) => Some(if t.stage == "review" { Kind::Finding } else { Kind::Gate }),
        };
        self.record.end_step(step, outcome, kind, &cmd::tail(detail.as_bytes(), 30))?;
        result
    }

    pub(crate) fn model(&self) -> &str {
        self.personal.model.as_deref().unwrap_or(MODEL)
    }

    pub(crate) fn effort(&self) -> &str {
        self.personal.effort.as_deref().unwrap_or(EFFORT)
    }

    /// The project in a sandbox, in a repository made there: one commit for each of the last releases, with its tag,
    /// and one for the base. Nothing of the repository on this computer goes in, only files and the names of the tags.
    pub(crate) fn repository(&self, layer: &Layer, name: &str, folder: &str, releases: &[Release]) -> Result<()> {
        // The arguments are the format of the hashes and, for each release, the type of the tag, the tree and the name.
        const START: &str = r#"set -e
            as_base() { git -c user.name=base -c user.email=base@localhost "$@"; }
            git init -q --object-format="$1"; shift
            [ $# = 0 ] || git index-pack --stdin >/dev/null
            while [ $# -gt 0 ]; do
                last=$(as_base commit-tree "$2" ${last:+-p "$last"} -m "release $3")
                if [ "$1" = annotated ]; then as_base tag -a -m "release $3" -- "$3" "$last"; else git tag -- "$3" "$last"; fi
                shift 3
            done
            [ -z "$last" ] || git update-ref HEAD "$last"
            git add -A && as_base commit -q --allow-empty -m base"#;
        layer.copy_in(name, folder, &fs::read(layer.folder().join("original.tar"))?)?;
        let format = self.repo.text(&["rev-parse", "--show-object-format"])?;
        let mut command = vec!["sh", "-c", START, "_", &format];
        for r in releases {
            command.extend([if r.annotated { "annotated" } else { "plain" }, &r.tree, &r.tag]);
        }
        let pack = if releases.is_empty() { Vec::new() } else { self.repo.pack(releases)? };
        layer.must(name, folder, &command, &pack)
    }

    /// A sandbox with the project and the change on top of it, only to be read: the packages are not installed.
    pub(crate) fn prepare(&self, layer: &Layer, name: &str, rules: &Rules, change: &[u8]) -> Result<()> {
        let _preparing = Waiting::on(PREPARING);
        layer.create(name, Some(&rules.domains))?;
        self.repository(layer, name, REPO, &rules.releases)?;
        self.apply(layer, name, change)
    }

    fn apply(&self, layer: &Layer, name: &str, change: &[u8]) -> Result<()> {
        let output = layer.run_in(name, REPO, &["git", "apply", "--whitespace=nowarn", "-"], change)?;
        if applied(&output) {
            return Ok(());
        }
        fail(format!("the change could not be applied: {}", cmd::tail(&output.stderr, 5)))
    }

    /// Puts in place what an attempt that was cut had written. `false` if it does not apply anymore: it is left aside, so
    /// that the task does not stop at it every time.
    fn go_on(&self, layer: &Layer, name: &str, copy: &Path) -> Result<bool> {
        let Err(why) = self.apply(layer, name, &fs::read(copy)?) else {
            say!("Going on from what was written before it was cut: {}", copy.display());
            return Ok(true);
        };
        // Part of it may be there. This also fails if the sandbox is what broke, and then the copy is still good.
        layer.must(name, REPO, &["sh", "-c", "git reset -q --hard && git clean -ffdxq"], b"")?;
        let aside = copy.with_extension("not-applied");
        fs::rename(copy, &aside)?;
        say!("What was written before it was cut does not apply, so this attempt starts without it.");
        say!("It is in {}: {why}", aside.display());
        Ok(false)
    }

    fn install(&self, layer: &Layer, name: &str, rules: &Rules) -> Result<Option<String>> {
        let Some(install) = rules.install else { return Ok(None) };
        let output = layer.shell(name, REPO, install)?;
        guard::Log::whole(&layer.folder().join("install.log"), &output.stdout)?;
        let failed = || format!("`{install}` failed:\n{}", cmd::tail(&output.stdout, 20));
        Ok((!output.status.success()).then(failed))
    }

    /// Prepares the sandbox with the project and runs the agent in it.
    pub(crate) fn agent(
        &self,
        layer: &Layer,
        step: i64,
        rules: &Rules,
        change: Option<&[u8]>,
        ask: Ask,
    ) -> Result<serde_json::Value> {
        const NAME: &str = "agent";
        let preparing = Waiting::on(PREPARING);
        layer.create(NAME, Some(&rules.domains))?;
        self.repository(layer, NAME, REPO, &rules.releases)?;
        let copy = ask.writes.as_ref().and_then(|w| w.unfinished.as_ref());
        let going_on = copy.map_or(Ok(false), |copy| self.go_on(layer, NAME, copy))?;
        if let Some(change) = change.filter(|_| !going_on) {
            self.apply(layer, NAME, change)?;
        }
        // With a change of the agent in place, the failure may be its own, and it is the one to fix it.
        if let Some(why) = self.install(layer, NAME, rules)?.filter(|_| change.is_none() && !going_on) {
            return fail(why);
        }
        drop(preparing);
        let adjust = if rules.adjustment.is_some() { format!("{}\n", stage::ADJUST) } else { String::new() };
        let request = agent::Request {
            sandbox: NAME,
            text: &if going_on { ask.text + stage::UNFINISHED } else { ask.text },
            instructions: &format!("{}\n{adjust}{}", stage::sandbox(&layer.limits()?), ask.instructions),
            schema: &ask.schema,
            model: self.model(),
            effort: self.effort(),
            tools: ask.tools,
            resume: None,
        };
        let keeper = Record::open(&self.state)?;
        // As with the measures, numbers that could not be kept are not known, and that is all.
        let so_far = move |usage: &Usage| drop(keeper.save_progress(step, usage));
        let (usage, answer) = match &ask.writes {
            None => agent::run(layer, &request, so_far),
            Some(Writes { base, .. }) => {
                let result = keep::while_copying(&self.repo, base, layer, || agent::run(layer, &request, so_far));
                if result.1.is_err() && layer.unsaved.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = keep::copy(&self.repo, base, layer);
                }
                result
            }
        };
        self.record.save_usage(step, &usage)?;
        answer
    }
}

pub(crate) struct Ask {
    pub text: String,
    pub instructions: String,
    pub schema: String,
    pub tools: &'static str,
    /// Only for an agent that writes code.
    pub writes: Option<Writes>,
}

pub(crate) struct Writes {
    /// Commit that the change is compared with.
    pub base: String,
    /// What an attempt that was cut had written.
    pub unfinished: Option<PathBuf>,
}

/// Minutes that a task gets from the person who runs it again, after `from` seconds of it. Only when there is no time now,
/// or when the last review had none. They replace what is left of the limit, even if it is higher this time.
fn more_time(minutes: u64, asked: Option<u64>, from: u64, had_none: bool, most: u64) -> Option<u64> {
    (had_none || from >= minutes * 60).then_some(asked.unwrap_or(most).min(most))
}

fn no_secret(issue: &github::Issue) -> Result<()> {
    let text = format!("{}\n{}", issue.title, issue.body);
    guard::rule("secrets", &text)
        .map_err(|e| Stop::Waiting(Kind::Gate, format!("the issue seems to have a secret: {e}")))
}

fn branch(issue: u64, title: &str, earlier: usize) -> String {
    let words: String = title.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
    let mut name = format!("gaia/{issue}");
    for word in words.split_whitespace().take(5) {
        name = format!("{name}-{word}");
    }
    if earlier > 0 { format!("{name}-{}", earlier + 1) } else { name }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_review_run_again_without_time_gets_up_to_ten_minutes() {
        let more = |asked, from, had_no_time| super::more_time(30, asked, from, had_no_time, 10);
        assert_eq!(more(None, 1799, false), None, "there was still time");
        assert_eq!((more(None, 1803, false), more(None, 1803, true)), (Some(10), Some(10)));
        assert_eq!(more(None, 300, true), Some(10), "it stopped at a lower limit, which does not give it more");
        assert_eq!((more(Some(5), 1803, true), more(Some(60), 1803, true)), (Some(5), Some(10)), "only lower");
    }

    #[test]
    fn nothing_that_runs_by_itself_gives_time() {
        let mut options = super::Options::default();
        let extra = |o: &_| super::Extra::of(o, &super::Task::default(), true).is_some();
        assert!(!extra(&options));
        options.extra_time = true;
        assert!(extra(&options));
    }

    #[test]
    fn the_branch_name_is_safe_and_does_not_repeat() {
        assert_eq!(
            super::branch(7, "Fix: the \"status\" command; rm -rf $HOME now", 0),
            "gaia/7-fix-the-status-command-rm"
        );
        assert_eq!(super::branch(7, "Çã", 1), "gaia/7-2");
    }
}
