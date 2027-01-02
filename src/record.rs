//! The record of every task of every project, in one SQLite file. It is what allows a task to continue after a crash.
//! Only this module knows the database, so replacing it means rewriting this file.
use crate::config::Limits;
use crate::github::{Merge, Ready};
use crate::measure::Measures;
use crate::usage::{PaidBy, Tokens};
use crate::{Kind, Result, fail, person, private};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SCHEMA: &str = "
CREATE TABLE tasks (
  id INTEGER PRIMARY KEY, repo TEXT NOT NULL, issue INTEGER NOT NULL, title TEXT NOT NULL, request TEXT NOT NULL,
  state TEXT NOT NULL, stage TEXT NOT NULL, reason TEXT NOT NULL DEFAULT '', folder TEXT NOT NULL,
  base TEXT NOT NULL, base_commit TEXT NOT NULL, branch TEXT NOT NULL, contract TEXT, report TEXT,
  risk TEXT, feedback TEXT NOT NULL DEFAULT '', change_run TEXT, approved_tree TEXT, tree TEXT, seconds INTEGER NOT NULL DEFAULT 0,
  head TEXT, pr TEXT, resumes_at INTEGER,
  created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, updated TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE steps (
  id INTEGER PRIMARY KEY, task INTEGER NOT NULL REFERENCES tasks, stage TEXT NOT NULL, attempt INTEGER NOT NULL,
  run TEXT NOT NULL UNIQUE, gaia TEXT NOT NULL, model TEXT NOT NULL, effort TEXT NOT NULL, claude TEXT,
  outcome TEXT, detail TEXT, seconds INTEGER, turns INTEGER, tokens_in INTEGER, tokens_cache_written INTEGER,
  tokens_cache_read INTEGER, tokens_out INTEGER, api_equivalent_usd REAL, five_hour REAL, seven_day REAL,
  started TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, ended TEXT);
CREATE TABLE checks (
  step INTEGER NOT NULL REFERENCES steps, command TEXT NOT NULL, passed INTEGER NOT NULL, seconds INTEGER NOT NULL);
CREATE TABLE questions (
  id INTEGER PRIMARY KEY, task INTEGER NOT NULL REFERENCES tasks, kind TEXT NOT NULL, question TEXT NOT NULL,
  recommendation TEXT NOT NULL, answer TEXT, asked TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, answered TEXT);
CREATE TABLE corrections (
  id INTEGER PRIMARY KEY, task INTEGER NOT NULL REFERENCES tasks, correction TEXT NOT NULL, reason TEXT NOT NULL,
  created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
PRAGMA user_version = 2;";

/// From the first format, made before the first release.
const FROM_1: &str = "ALTER TABLE tasks ADD COLUMN tree TEXT; PRAGMA user_version = 2;";

/// `subscription` or `api_key`; without a value, it is not known. The number of the format stays: the version before this
/// column does not notice it, and still opens the record after a rollback.
const PAID_BY: &str = "ALTER TABLE steps ADD COLUMN paid_by TEXT";

/// What the queue needs to go on with a task. The number of the format stays too. An earlier version leaves no `limits`.
const GOES_ON: &str = "ALTER TABLE tasks ADD COLUMN limits TEXT;
  ALTER TABLE tasks ADD COLUMN cuts INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE tasks ADD COLUMN asks INTEGER NOT NULL DEFAULT 0";

/// Approvals that failed in the queue before there was a task. The number of the format stays here too.
const REFUSED: &str = "CREATE TABLE IF NOT EXISTS refused (
  repo TEXT NOT NULL, issue INTEGER NOT NULL, approved TEXT NOT NULL, reason TEXT NOT NULL)";

/// A usage limit that a step reached, as `Reached` in JSON. It stays after the task goes on or is stopped. The number of the
/// format stays here too: an earlier version neither reads nor changes it.
const REACHED: &str = "ALTER TABLE steps ADD COLUMN reached TEXT";

/// What the sandboxes of a step used, as `Measures` in JSON. The number of the format stays here too, for the same reason.
const MEASURES: &str = "ALTER TABLE steps ADD COLUMN measures TEXT";

/// The merge of the pull request of a task. The number of the format stays here too. A task without `merge_watched` is from
/// an earlier version, which did not look: if there is no merge, it is not known whether there was one.
const MERGES: &str = "ALTER TABLE tasks ADD COLUMN merge_commit TEXT;
  ALTER TABLE tasks ADD COLUMN merged_at TEXT;
  ALTER TABLE tasks ADD COLUMN merge_watched INTEGER NOT NULL DEFAULT 0";

/// What each review found, and what was done with it. The step says the task and the run. Its own column says how many there
/// are: without a value, they are not known, as in a review from an earlier version. The number of the format stays here too.
const FINDINGS: &str = "ALTER TABLE steps ADD COLUMN findings INTEGER;
  CREATE TABLE IF NOT EXISTS findings (
    step INTEGER NOT NULL REFERENCES steps, number INTEGER NOT NULL, file TEXT NOT NULL, line INTEGER NOT NULL,
    severity TEXT NOT NULL, proof TEXT NOT NULL, security INTEGER NOT NULL, fate TEXT NOT NULL,
    PRIMARY KEY (step, number))";

/// The kind of what stopped a task, and of how an attempt ended. What is from before this has none, and nothing guesses it. The
/// number of the format stays here too: an earlier version neither reads nor changes it.
const KIND: &str = "ALTER TABLE tasks ADD COLUMN kind TEXT; ALTER TABLE steps ADD COLUMN kind TEXT";

/// Whether the person asked for a change to the images, with `--images`. An answer from before this column did not say so.
/// The number of the format stays here too: an earlier version neither reads nor changes it.
const IMAGES: &str = "ALTER TABLE questions ADD COLUMN images INTEGER NOT NULL DEFAULT 0";

/// What is known of a check besides its result, and each wait for CI. They are apart because an earlier version writes
/// `checks` without the names of its columns, so it may not get another. The number of the format stays here too.
const DETAILS: &str = "CREATE TABLE IF NOT EXISTS check_details (
    step INTEGER NOT NULL REFERENCES steps, number INTEGER NOT NULL, started INTEGER, exit_code INTEGER, failed_tests TEXT,
    cut INTEGER, PRIMARY KEY (step, number));
  CREATE TABLE IF NOT EXISTS ci_waits (
    id INTEGER PRIMARY KEY, task INTEGER NOT NULL REFERENCES tasks, started INTEGER NOT NULL, seconds INTEGER)";

/// When the reading of each window came, in seconds since 1970. Without a value, as in a step from before this, the end of the
/// step is what is known. The number of the format stays here too: an earlier version neither reads nor changes it.
const READINGS: &str = "ALTER TABLE steps ADD COLUMN five_hour_at INTEGER;
  ALTER TABLE steps ADD COLUMN seven_day_at INTEGER";

/// Each wait for the person, in seconds since 1970. Its state is `open`, `ended`, `tried` if a run began at its end and got nowhere
/// yet, or `unknown` if an earlier version ended it, and then nobody knows when. `waits_seen` is how the version that records
/// the waits left the task, as in `SIGNED`: if it is not like that now, an earlier one changed it, and what happened to its
/// waits is not known, which is until `waits_unknown_until` once this version goes on with it. The number of the format stays
/// here too: an earlier version neither reads nor changes any of it.
const PERSON_WAITS: &str = "CREATE TABLE IF NOT EXISTS person_waits (
    id INTEGER PRIMARY KEY, task INTEGER NOT NULL REFERENCES tasks, reason TEXT NOT NULL, started INTEGER NOT NULL,
    ended INTEGER, state TEXT NOT NULL);
  ALTER TABLE tasks ADD COLUMN waits_seen TEXT;
  ALTER TABLE tasks ADD COLUMN waits_unknown_until INTEGER";

/// Of a row of `tasks`: what changes each time any version writes something that may start or end a wait for the person.
const SIGNED: &str = "(updated || '/' || coalesce(merged_at, '') || '/' ||
  coalesce((SELECT max(answered) FROM questions WHERE task = tasks.id), ''))";

#[derive(Debug, Clone, Default)]
pub struct Task {
    pub id: i64,
    pub repo: String,
    pub issue: u64,
    pub title: String,
    /// The approved text. If the issue changes later, this one is still what was approved.
    pub request: String,
    /// `running`, `interrupted`, `waiting`, `paused`, `stopped`, `done` or `cancelled`.
    pub state: String,
    /// `plan`, `execute`, `fix`, `review`, `rework`, `revise`, `publish`, `ci` or `done`.
    pub stage: String,
    pub reason: String,
    /// Of the `reason`. `None` if nothing stopped it, or if an earlier version recorded it.
    pub kind: Option<Kind>,
    /// The person's clone, which owns the worktree.
    pub folder: String,
    pub base: String,
    pub base_commit: String,
    pub branch: String,
    pub contract: Option<String>,
    pub report: Option<String>,
    pub risk: Option<String>,
    /// What the next attempt has to fix.
    pub feedback: String,
    /// Run that holds the last diff.
    pub change_run: Option<String>,
    /// Content the person allowed to send even though it touches protected paths.
    pub approved_tree: Option<String>,
    /// Content that gaia left in the worktree. Anything else there belongs to the person.
    pub tree: Option<String>,
    pub seconds: u64,
    pub head: Option<String>,
    pub pr: Option<String>,
    pub resumes_at: Option<u64>,
    /// What the person lowered in the last `gaia run`. `None` if a version that did not record it started the task.
    pub limits: Option<Limits>,
    /// Times that `gaia` died while at work on it, until the last time it went on. `gaia stop` is not one.
    pub cuts: u64,
    /// It waits because of a question, and not of something else.
    pub asks: bool,
    /// Of its pull request. `save` does not change it: it has its own writer.
    pub merge: Option<Merge>,
    /// Whether no `merge` means that none was seen. If not, it is not known.
    pub merge_watched: bool,
}

impl Task {
    /// Whether a merge does not change how it ended: it is already done, or was given up on before.
    pub fn is_over(&self) -> bool {
        ["done", "cancelled", "stopped"].contains(&self.state.as_str())
    }

    /// Whether `gaia` died while it had this task, if nobody is working on it now. A pause with a known end is waited for.
    pub fn died(&self) -> bool {
        self.state == "running" || self.state == "paused" && self.resumes_at.is_some()
    }

    /// Cut so many times that only the person may have it go on.
    pub fn cut_twice(&self) -> bool {
        self.cuts + u64::from(self.died()) >= 2
    }
}

/// How the limits are in the record.
fn text(limits: Option<Limits>) -> Option<String> {
    limits.map(|l| serde_json::json!({"minutes": l.minutes, "attempts": l.attempts, "lines": l.lines}).to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub id: i64,
    /// `contract`, `size`, `protected`, or about a decision that the review found: `review`, or `security` if it is a secret.
    pub kind: String,
    pub question: String,
    pub recommendation: String,
    pub answer: Option<String>,
    /// This answer lets a correction after CI change images. One that does is enough for the whole task.
    pub images: bool,
}

impl Question {
    /// For the agents, once it is answered. The answer may be about the recommendation. What is about security stays
    /// with the person.
    pub fn told(&self) -> Option<String> {
        let answer = self.answer.as_ref().filter(|_| self.kind == "contract" || self.kind == "review")?;
        Some(format!("- {}\n  Recommendation: {}\n  Answer: {answer}\n", self.question, self.recommendation))
    }

    /// About a decision that the review found.
    pub fn found(&self) -> bool {
        self.kind == "review" || self.kind == "security"
    }

    /// The person did not say, in so many words, that a task that looks too large goes on whole.
    pub fn splits(&self) -> bool {
        self.kind == "size" && self.answer.as_deref().is_some_and(|a| a != "whole")
    }

    /// The task cannot go on before another answer.
    fn holds(&self) -> bool {
        self.answer.is_none() || self.refused()
    }

    fn declined(&self, kind: &str) -> bool {
        self.kind == kind && self.answer.as_deref().is_some_and(|a| person::yes(a) != Some(true))
    }

    /// A no about security, which the person may still change.
    pub fn refused(&self) -> bool {
        self.declined("security")
    }

    /// The person wants something else in the place of a decision that the review found.
    pub fn instead(&self) -> bool {
        self.declined("review")
    }
}

/// A command of the project that had to pass. What a version did not record, or could not be read, is `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Check {
    pub command: String,
    pub passed: bool,
    pub seconds: u64,
    /// In seconds since 1970.
    pub started: Option<u64>,
    /// `None` also if a signal ended it.
    pub exit_code: Option<i32>,
    /// Only looked for when it did not pass.
    pub failed_tests: Option<Vec<String>>,
    /// Its sandbox ended before it did, so it has no result: `passed` is false, and says nothing about the change.
    pub cut: bool,
}

/// One wait for CI, which may have been cut.
#[derive(Debug, Default, PartialEq)]
pub struct Wait {
    /// In seconds since 1970.
    pub started: Option<u64>,
    pub seconds: Option<u64>,
}

/// One time that a task waited for the person.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonWait {
    pub task: i64,
    /// The kind of the stop, and the kinds of the questions in parentheses, as in `question (protected)`.
    pub reason: String,
    /// In seconds since 1970.
    pub started: u64,
    /// `None` if it goes on, or if it is not known.
    pub ended: Option<u64>,
    pub goes_on: bool,
    /// Until now, if it goes on. `None` if it is not known.
    pub seconds: Option<u64>,
}

/// Which waits for the person of a task are not in the record.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unknown {
    None,
    /// In seconds since 1970. The ones after it are there.
    Until(u64),
    /// An earlier version was the last one to change the task.
    All,
}

/// One attempt of a stage, with what it consumed.
pub struct Step {
    pub title: String,
    pub run: String,
    /// Why it did not pass. `None` if it did, if it did not end or if an earlier version recorded it.
    pub kind: Option<Kind>,
    pub detail: String,
    /// Time of the agent and of the checks.
    pub seconds: (Option<u64>, u64),
    pub turns: Option<u64>,
    pub tokens: Tokens,
    pub paid_by: Option<PaidBy>,
    /// `None` if it was not recorded, or cannot be read.
    pub measures: Option<Measures>,
    pub checks: Vec<Check>,
}

/// One finding of a review. What it says is only in `review.json`, in the folder of the run.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Its position in the review, from 1.
    pub number: usize,
    pub file: String,
    pub line: i64,
    /// `blocks` or `fix`.
    pub severity: String,
    /// `read`, `doubt` or, in reviews from when the reviewer had a terminal, `ran`.
    pub proof: String,
    pub security: bool,
    /// The last thing done with it: `sent back` to the author, `stopped` the task or only `reported`.
    pub fate: String,
}

/// One attempt of a stage, with what a report of a period counts.
pub struct Counted {
    pub id: i64,
    pub task: i64,
    pub stage: String,
    /// `None` while it did not end. If nobody is working on it, `gaia` died.
    pub outcome: Option<String>,
    /// Why it did not pass. `None` if it did, if it did not end or if an earlier version recorded it.
    pub kind: Option<Kind>,
    pub seconds: Option<u64>,
    /// Of the checks that ended, and of one that was cut, until then.
    pub checks: u64,
    /// One of the checks is recorded as cut. No other one ran after it.
    pub cut: bool,
    pub api_equivalent_usd: Option<f64>,
    pub paid_by: Option<PaidBy>,
    /// The task has no step after it.
    pub last: bool,
}

/// A run that ended long ago, of a task that is over.
pub struct Finished {
    pub run: String,
    pub repo: String,
    pub issue: u64,
    /// In UTC.
    pub ended: String,
}

/// A usage limit that stopped the agent, when it is known to come back.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Reached {
    /// In seconds since 1970.
    pub resets_at: u64,
    /// As Claude Code names it, such as `five_hour` or `seven_day`, if it does.
    pub window: Option<String>,
}

/// What one use of the agent cost and how it went.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Usage {
    pub claude: Option<String>,
    /// Not recorded: it only exists while its sandbox does.
    pub session: Option<String>,
    pub seconds: Option<u64>,
    pub turns: Option<u64>,
    pub tokens: Tokens,
    pub paid_by: Option<PaidBy>,
    /// How much of each subscription window was in use, from 0 to 1.
    pub five_hour: Option<f64>,
    pub seven_day: Option<f64>,
    /// When each one came, in seconds since 1970. Only for the queue, as `reached`.
    #[serde(skip)]
    pub five_hour_at: Option<u64>,
    #[serde(skip)]
    pub seven_day_at: Option<u64>,
    /// Only for the queue, so it is not in what `gaia review` writes.
    #[serde(skip)]
    pub reached: Option<Reached>,
    /// It did not get to its end, so the numbers are what was known until then.
    #[serde(skip)]
    pub cut: bool,
}

impl Usage {
    /// Of an attempt that did not even call the agent. It is known, and it is zero.
    pub fn nothing() -> Self {
        let zero = Some(0);
        let tokens =
            Tokens { input: zero, output: zero, cache_written: zero, cache_read: zero, api_equivalent_usd: Some(0.0) };
        Self { seconds: zero, turns: zero, tokens, ..Self::default() }
    }
}

fn tokens(r: &Row, first: usize) -> rusqlite::Result<Tokens> {
    Ok(Tokens {
        input: r.get(first)?,
        output: r.get(first + 1)?,
        cache_written: r.get(first + 2)?,
        cache_read: r.get(first + 3)?,
        api_equivalent_usd: r.get(first + 4)?,
    })
}

fn paid_by(r: &Row, column: usize) -> rusqlite::Result<Option<PaidBy>> {
    Ok(r.get::<_, Option<String>>(column)?.as_deref().and_then(PaidBy::of))
}

/// What a whole task used, in time of agent and checks too.
pub struct Total {
    pub seconds: u64,
    pub tokens: Tokens,
    /// One amount for each kind, a charge first. `tokens` has none.
    pub costs: Vec<(Option<PaidBy>, Option<f64>)>,
    /// Uses of the agent that did not say what they cost.
    pub unknown: u64,
    /// Steps with tokens that are not known, so that the sum is not of all.
    pub unknown_tokens: u64,
}

/// What the queue asks about the subscription.
pub struct Subscription {
    /// How much of each window was used, from 0 to 1, if a reading still says it.
    pub five_hour: Option<f64>,
    pub seven_day: Option<f64>,
    /// The usage limit did not come back yet.
    pub reached: bool,
    /// A usage limit was reached before, and came back at the time it said.
    pub came_back: bool,
    /// A task paused without a known time.
    pub unknown: bool,
}

fn kind(r: &Row, column: &str) -> rusqlite::Result<Option<Kind>> {
    Ok(r.get::<_, Option<String>>(column)?.as_deref().and_then(Kind::of))
}

fn question(r: &Row) -> rusqlite::Result<Question> {
    Ok(Question {
        id: r.get("id")?,
        kind: r.get("kind")?,
        question: r.get("question")?,
        recommendation: r.get("recommendation")?,
        answer: r.get("answer")?,
        images: r.get("images")?,
    })
}

pub struct Record {
    db: Connection,
    pub path: PathBuf,
}

fn task(r: &Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get("id")?,
        repo: r.get("repo")?,
        issue: r.get("issue")?,
        title: r.get("title")?,
        request: r.get("request")?,
        state: r.get("state")?,
        stage: r.get("stage")?,
        reason: r.get("reason")?,
        kind: kind(r, "kind")?,
        folder: r.get("folder")?,
        base: r.get("base")?,
        base_commit: r.get("base_commit")?,
        branch: r.get("branch")?,
        contract: r.get("contract")?,
        report: r.get("report")?,
        risk: r.get("risk")?,
        feedback: r.get("feedback")?,
        change_run: r.get("change_run")?,
        approved_tree: r.get("approved_tree")?,
        tree: r.get("tree")?,
        seconds: r.get("seconds")?,
        head: r.get("head")?,
        pr: r.get("pr")?,
        resumes_at: r.get("resumes_at")?,
        // One that cannot be read is not known, which is not the same as none.
        limits: r.get::<_, Option<String>>("limits")?.and_then(|text| serde_json::from_str(&text).ok()),
        cuts: r.get("cuts")?,
        asks: r.get("asks")?,
        merge: r
            .get::<_, Option<String>>("merged_at")?
            .map(|at| Ok::<_, rusqlite::Error>(Merge { commit: r.get("merge_commit")?, at }))
            .transpose()?,
        merge_watched: r.get("merge_watched")?,
    })
}

impl Record {
    pub fn open(state: &Path) -> Result<Self> {
        private::folder(state)?;
        let path = state.join("gaia.db");
        // The files that SQLite puts next to this one get its permissions. It is never opened here if it exists: closing it
        // would release the locks that this process has on it. An error comes back below.
        let _ = private::options().append(true).create_new(true).open(&path);
        let db = Connection::open(&path)?;
        // Someone else writing, from another project, is a reason to wait and not to fail.
        db.busy_timeout(Duration::from_secs(10))?;
        // Whoever reads does not stop whoever writes. The file keeps this choice; if another gaia is making it right
        // now, there is nothing left to do here.
        let _ = db.query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0));
        let version = |db: &Connection| db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0));
        let has = |db: &Connection, table: &str, column: &str| {
            let sql = "SELECT count(*) FROM pragma_table_info(?1) WHERE name = ?2";
            db.query_row(sql, [table, column], |r| r.get::<_, bool>(0))
        };
        let whole = |db: &Connection| {
            Ok::<_, rusqlite::Error>(
                has(db, "steps", "paid_by")?
                    && has(db, "tasks", "asks")?
                    && has(db, "steps", "reached")?
                    && has(db, "steps", "measures")?
                    && has(db, "tasks", "merge_watched")?
                    && has(db, "steps", "findings")?
                    && has(db, "tasks", "kind")?
                    && has(db, "questions", "images")?
                    && has(db, "ci_waits", "seconds")?
                    && has(db, "steps", "seven_day_at")?
                    && has(db, "tasks", "waits_unknown_until")?,
            )
        };
        if version(&db)? != 2 || !whole(&db)? {
            // Asked again with the file locked: another gaia may have just done this.
            let change = Transaction::new_unchecked(&db, TransactionBehavior::Immediate)?;
            match version(&change)? {
                0 => change.execute_batch(SCHEMA)?,
                1 => change.execute_batch(FROM_1)?,
                2 => (),
                v => return fail(format!("the record is in format {v}, from a newer gaia; update this one")),
            }
            if !has(&change, "steps", "paid_by")? {
                change.execute_batch(PAID_BY)?;
            }
            if !has(&change, "tasks", "asks")? {
                change.execute_batch(GOES_ON)?;
            }
            if !has(&change, "steps", "reached")? {
                change.execute_batch(REACHED)?;
            }
            if !has(&change, "steps", "measures")? {
                change.execute_batch(MEASURES)?;
            }
            if !has(&change, "tasks", "merge_watched")? {
                change.execute_batch(MERGES)?;
            }
            if !has(&change, "steps", "findings")? {
                change.execute_batch(FINDINGS)?;
            }
            if !has(&change, "tasks", "kind")? {
                change.execute_batch(KIND)?;
            }
            if !has(&change, "questions", "images")? {
                change.execute_batch(IMAGES)?;
            }
            if !has(&change, "ci_waits", "seconds")? {
                change.execute_batch(DETAILS)?;
            }
            if !has(&change, "steps", "seven_day_at")? {
                change.execute_batch(READINGS)?;
            }
            if !has(&change, "tasks", "waits_unknown_until")? {
                change.execute_batch(PERSON_WAITS)?;
            }
            change.commit()?;
        }
        Ok(Self { db, path })
    }

    /// Writes to `to`, which must not exist, all that the record has at one moment. It stops nobody who is writing, and an
    /// error means that `to` is not a good copy.
    pub fn copy_to(&self, to: &Path) -> Result<()> {
        let Some(name) = to.to_str() else { return fail(format!("{} is not in UTF-8", to.display())) };
        let read = |path: &Path| Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY);
        // Its own connection, which cannot change the record. The copy has everything in one file, without a `-wal`.
        let db = read(&self.path)?;
        db.busy_timeout(Duration::from_secs(10))?;
        db.execute("VACUUM INTO ?1", [name])?;
        let found: String = read(to)?.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
        if found != "ok" {
            return fail(format!("the copy is damaged: {found}"));
        }
        fs::set_permissions(to, fs::metadata(&self.path)?.permissions())?;
        Ok(File::open(to)?.sync_all()?)
    }

    /// The name of a copy made a day ago, now and in a day. In UTC, so that the order of the names is the order of the copies.
    pub fn copy_names(&self) -> Result<[String; 3]> {
        let name = |when: &str| format!("strftime('gaia-%Y%m%d-%H%M%S.db', 'now', '{when}')");
        let sql = format!("SELECT {}, {}, {}", name("-1 day"), name("+0 days"), name("+1 day"));
        Ok(self.db.query_row(&sql, [], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?]))?)
    }

    /// Name for a new run, readable and in order.
    pub fn new_run(&self) -> Result<String> {
        let sql = "SELECT strftime('%Y%m%d-%H%M%S', 'now', 'localtime') || printf('-%04d-%d', count(*), ?1) FROM steps";
        Ok(self.db.query_row(sql, [std::process::id()], |r| r.get(0))?)
    }

    pub fn add_task(&self, t: &mut Task) -> Result<()> {
        self.joined(|| {
            self.db.execute(
                "INSERT INTO tasks (repo, issue, title, request, state, stage, folder, base, base_commit, branch, merge_watched)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1)",
                params![
                    t.repo, t.issue, t.title, t.request, t.state, t.stage, t.folder, t.base, t.base_commit, t.branch
                ],
            )?;
            t.id = self.db.last_insert_rowid();
            self.sign(t.id)?;
            self.save(t)
        })
    }

    /// Puts an adjustment after the task whose pull request it changes. The text goes with it, as one step.
    pub fn adjust(&self, earlier: &Task, t: &mut Task, text: &str, reason: &str) -> Result<()> {
        let all = self.db.unchecked_transaction()?;
        self.add_task(t)?;
        // What is in the worktree is still what the earlier one left there.
        earlier.tree.iter().try_for_each(|tree| self.save_tree(t.id, tree))?;
        self.correct(t.id, text, reason)?;
        self.save(&Task {
            state: "done".into(),
            stage: "done".into(),
            reason: "continued by an adjustment".into(),
            kind: None,
            ..earlier.clone()
        })?;
        Ok(all.commit()?)
    }

    /// The tasks that this one adjusts, from the oldest. Only an adjustment repeats the branch of another task.
    pub fn earlier(&self, t: &Task) -> Result<Vec<Task>> {
        let sql = "SELECT * FROM tasks WHERE repo = ?1 AND issue = ?2 AND branch = ?3 AND id < ?4 ORDER BY id";
        let mut s = self.db.prepare(sql)?;
        Ok(s.query_map(params![t.repo, t.issue, t.branch, t.id], task)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Everything that changes during a task, except the time and the tree, which have their own writers. A wait for the person
    /// starts and ends with the state, so that the record never has one without the other.
    pub fn save(&self, t: &Task) -> Result<()> {
        self.joined(|| {
            self.catch_up(t.id)?;
            let before: Option<String> =
                self.db.query_row("SELECT state FROM tasks WHERE id = ?1", [t.id], |r| r.get(0)).optional()?;
            self.write(t)?;
            match t.state.as_str() {
                // The same state again is not another stop: the person may have answered, and nothing ran yet.
                "waiting" | "failed" | "stopped" if before.as_ref() != Some(&t.state) => {
                    self.start_person_wait(t.id, t.kind)?;
                }
                "running" => self.try_to_go_on(t.id)?,
                "done" | "cancelled" => self.end_person_wait(t.id)?,
                _ => (),
            }
            self.sign(t.id)
        })
    }

    fn write(&self, t: &Task) -> Result<()> {
        self.db.execute(
            "UPDATE tasks SET state = ?2, stage = ?3, reason = ?4, contract = ?5, report = ?6, risk = ?7, feedback = ?8,
             change_run = ?9, approved_tree = ?10, head = ?11, pr = ?12, resumes_at = ?13,
             limits = ?14, cuts = ?15, asks = ?16, kind = ?17, updated = CURRENT_TIMESTAMP WHERE id = ?1",
            params![
                t.id, t.state, t.stage, t.reason, t.contract, t.report, t.risk, t.feedback, t.change_run,
                t.approved_tree, t.head, t.pr, t.resumes_at, text(t.limits), t.cuts, t.asks, t.kind.map(Kind::name)
            ],
        )?;
        Ok(())
    }

    pub fn save_seconds(&self, task: i64, seconds: u64) -> Result<()> {
        self.db.execute("UPDATE tasks SET seconds = ?2 WHERE id = ?1", params![task, seconds])?;
        Ok(())
    }

    pub fn save_tree(&self, task: i64, tree: &str) -> Result<()> {
        self.db.execute("UPDATE tasks SET tree = ?2 WHERE id = ?1", params![task, tree])?;
        Ok(())
    }

    /// Only with what GitHub said. An adjustment has the pull request of the task before it, so it is of all of them.
    pub fn save_merge(&self, url: &str, merge: &Merge) -> Result<()> {
        self.joined(|| {
            let mut s = self.db.prepare("SELECT id FROM tasks WHERE pr = ?1")?;
            let tasks = s.query_map([url], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
            tasks.iter().try_for_each(|task| self.catch_up(*task))?;
            let sql = "UPDATE tasks SET merge_commit = coalesce(?2, merge_commit), merged_at = ?3 WHERE pr = ?1";
            self.db.execute(sql, params![url, merge.commit, merge.at])?;
            // Also of a task that stays `stopped`: there is nothing left for the person to do.
            tasks.iter().try_for_each(|task| self.end_person_wait(*task).and_then(|()| self.sign(*task)))
        })
    }

    /// Everything that the review of this run found, in the place of what was known of it before.
    pub fn save_findings(&self, run: &str, all: &[Found]) -> Result<()> {
        self.together(|| {
            // First, because a write is what waits for another gaia.
            self.db.execute("UPDATE steps SET findings = ?2 WHERE run = ?1", params![run, all.len()])?;
            let step: i64 = self.db.query_row("SELECT id FROM steps WHERE run = ?1", [run], |r| r.get(0))?;
            self.db.execute("DELETE FROM findings WHERE step = ?1", [step])?;
            for f in all {
                self.db.execute(
                    "INSERT INTO findings (step, number, file, line, severity, proof, security, fate)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![step, f.number, f.file, f.line, f.severity, f.proof, f.security, f.fate],
                )?;
            }
            Ok(())
        })
    }

    /// What the review of this run found. `None` if it is not known.
    pub fn findings(&self, run: &str) -> Result<Option<Vec<Found>>> {
        let known = "SELECT findings IS NOT NULL FROM steps WHERE run = ?1";
        if !self.db.query_row(known, [run], |r| r.get(0)).optional()?.unwrap_or(false) {
            return Ok(None);
        }
        let sql = "SELECT f.* FROM findings f JOIN steps s ON s.id = f.step WHERE s.run = ?1 ORDER BY number";
        let mut s = self.db.prepare(sql)?;
        let found = |r: &Row| {
            Ok(Found {
                number: r.get("number")?,
                file: r.get("file")?,
                line: r.get("line")?,
                severity: r.get("severity")?,
                proof: r.get("proof")?,
                security: r.get("security")?,
                fate: r.get("fate")?,
            })
        };
        Ok(Some(s.query_map([run], found)?.collect::<rusqlite::Result<_>>()?))
    }

    pub fn latest(&self, repo: &str, issue: u64) -> Result<Option<Task>> {
        let sql = "SELECT * FROM tasks WHERE repo = ?1 AND issue = ?2 ORDER BY id DESC LIMIT 1";
        Ok(self.db.query_row(sql, params![repo, issue], task).optional()?)
    }

    pub fn tasks(&self) -> Result<Vec<Task>> {
        let mut s = self.db.prepare("SELECT * FROM tasks ORDER BY id DESC")?;
        Ok(s.query_map([], task)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn start_step(&self, t: &Task, attempt: u64, run: &str, model: &str, effort: &str) -> Result<i64> {
        self.db.execute(
            "INSERT INTO steps (task, stage, attempt, run, gaia, model, effort) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![t.id, t.stage, attempt, run, crate::version(), model, effort],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn save_usage(&self, step: i64, u: &Usage) -> Result<()> {
        let reached = u.reached.as_ref().map(serde_json::to_string).transpose()?;
        self.db.execute(
            "UPDATE steps SET claude = ?2, seconds = ?3, turns = ?4, tokens_in = ?5, tokens_cache_written = ?6,
             tokens_cache_read = ?7, tokens_out = ?8, api_equivalent_usd = ?9, five_hour = ?10, seven_day = ?11,
             paid_by = ?12, reached = ?13, five_hour_at = ?14, seven_day_at = ?15
             WHERE id = ?1",
            params![
                step,
                u.claude,
                u.seconds,
                u.turns,
                u.tokens.input,
                u.tokens.cache_written,
                u.tokens.cache_read,
                u.tokens.output,
                u.tokens.api_equivalent_usd,
                u.five_hour,
                u.seven_day,
                u.paid_by.map(PaidBy::name),
                reached,
                u.five_hour_at,
                u.seven_day_at
            ],
        )?;
        Ok(())
    }

    /// The time, turns, tokens and cost until now, in case `gaia` dies. The rest of the usage waits for `save_usage`: the
    /// queue decides with it.
    pub fn save_progress(&self, step: i64, u: &Usage) -> Result<()> {
        let t = &u.tokens;
        self.db.execute(
            "UPDATE steps SET seconds = ?2, turns = ?3, tokens_in = ?4, tokens_cache_written = ?5,
             tokens_cache_read = ?6, tokens_out = ?7, api_equivalent_usd = ?8 WHERE id = ?1",
            params![step, u.seconds, u.turns, t.input, t.cache_written, t.cache_read, t.output, t.api_equivalent_usd],
        )?;
        Ok(())
    }

    /// What was known until now, in the place of what was known before.
    pub fn save_measures(&self, step: i64, m: &Measures) -> Result<()> {
        let sql = "UPDATE steps SET measures = ?2 WHERE id = ?1";
        self.db.execute(sql, params![step, serde_json::to_string(m)?])?;
        Ok(())
    }

    /// For a step whose usage was never saved.
    pub fn save_paid_by(&self, step: i64, paid_by: Option<PaidBy>) -> Result<()> {
        let sql = "UPDATE steps SET paid_by = coalesce(paid_by, ?2) WHERE id = ?1";
        self.db.execute(sql, params![step, paid_by.map(PaidBy::name)])?;
        Ok(())
    }

    pub fn end_step(&self, step: i64, outcome: &str, kind: Option<Kind>, detail: &str) -> Result<()> {
        let sql = "UPDATE steps SET outcome = ?2, detail = ?3, kind = ?4, ended = CURRENT_TIMESTAMP WHERE id = ?1";
        self.db.execute(sql, params![step, outcome, detail, kind.map(Kind::name)])?;
        Ok(())
    }

    /// Steps that never ended: `gaia` died in the middle of them, and their sandboxes may still be there. With each one,
    /// how it ended: what the task goes on with may already be there.
    pub fn unfinished(&self) -> Result<Vec<(i64, String, &'static str)>> {
        let sql = "SELECT s.id, run, coalesce(change_run = run AND feedback = '', 0)
                   FROM steps s JOIN tasks t ON t.id = s.task WHERE ended IS NULL";
        let mut s = self.db.prepare(sql)?;
        let step = |r: &Row| Ok((r.get(0)?, r.get(1)?, if r.get(2)? { "passed" } else { "interrupted" }));
        Ok(s.query_map([], step)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Repository and issue of the task that a run is of.
    pub fn owner(&self, run: &str) -> Result<Option<(String, u64)>> {
        let sql = "SELECT repo, issue FROM steps JOIN tasks ON tasks.id = steps.task WHERE run = ?1";
        Ok(self.db.query_row(sql, [run], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
    }

    /// Attempts that count: a crash or a pause of the subscription is not the agent's failure. The author corrects a
    /// finding, or does what the person answered, only once, so there a limit, a refusal, or an end without an answer, counts too.
    pub fn attempts(&self, task: i64, stage: &str) -> Result<u64> {
        let sql = "SELECT count(*) FROM steps WHERE task = ?1 AND stage = ?2
                   AND (outcome IN ('passed', 'failed', 'findings') OR (stage IN ('rework', 'revise') AND outcome IN ('limit', 'gave up', 'refused')))";
        Ok(self.db.query_row(sql, params![task, stage], |r| r.get(0))?)
    }

    /// What was wrong with each contract since the last good one: the answer to its questions starts the count again. A crash
    /// or a pause does not count, as in `attempts`.
    pub fn wrong_contracts(&self, task: i64) -> Result<Vec<String>> {
        let sql = "SELECT coalesce(detail, '') FROM steps WHERE task = ?1 AND stage = 'plan' AND outcome = 'failed'
                   AND id > (SELECT coalesce(max(id), 0) FROM steps
                             WHERE task = ?1 AND stage = 'plan' AND outcome = 'passed')
                   ORDER BY id";
        let mut s = self.db.prepare(sql)?;
        Ok(s.query_map([task], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    /// Runs of this stage that were cut before their end, by something that is not the agent, the last one first. Only an attempt that got to its end
    /// leaves the ones before it behind, or the one whose change is already saved, even if `gaia` died right after.
    pub fn cut(&self, t: &Task) -> Result<Vec<String>> {
        let sql = "SELECT run FROM steps WHERE task = ?1 AND stage = ?2 AND outcome IN (
                     'paused', 'interrupted', 'error', 'waiting', 'out of time', 'no space') AND id >
                     (SELECT coalesce(max(id), 0) FROM steps
                      WHERE task = ?1 AND (run = ?3 OR outcome IN ('passed', 'failed', 'findings')))
                   ORDER BY id DESC";
        let mut s = self.db.prepare(sql)?;
        Ok(s.query_map(params![t.id, t.stage, t.change_run], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    /// How many times a stage ended because the time of the task did.
    pub fn out_of_time(&self, task: i64, stage: &str) -> Result<u64> {
        let sql = "SELECT count(*) FROM steps WHERE task = ?1 AND stage = ?2 AND outcome = 'out of time'";
        Ok(self.db.query_row(sql, params![task, stage], |r| r.get(0))?)
    }

    /// Whether the last review that was not interrupted ended because the time did.
    pub fn review_had_no_time(&self, task: i64) -> Result<bool> {
        let sql = "SELECT outcome = 'out of time' FROM steps WHERE task = ?1 AND stage = 'review'
                   AND outcome IN ('passed', 'failed', 'findings', 'out of time') ORDER BY id DESC LIMIT 1";
        Ok(self.db.query_row(sql, [task], |r| r.get(0)).optional()?.unwrap_or(false))
    }

    /// Whether what is missing is to write, and not a review: the last one ended, or the writing after it had no time.
    pub fn writing_is_next(&self, task: i64) -> Result<bool> {
        let sql =
            "SELECT CASE stage WHEN 'review' THEN outcome IN ('passed', 'failed', 'findings') ELSE outcome = 'out of time' END
                   FROM steps WHERE task = ?1 ORDER BY id DESC LIMIT 1";
        Ok(self.db.query_row(sql, [task], |r| r.get(0)).optional()?.flatten().unwrap_or(false))
    }

    /// How the last attempt of a stage ended.
    pub fn last_outcome(&self, task: i64, stage: &str) -> Result<Option<String>> {
        let sql = "SELECT outcome FROM steps WHERE task = ?1 AND stage = ?2 ORDER BY id DESC LIMIT 1";
        Ok(self.db.query_row(sql, params![task, stage], |r| r.get(0)).optional()?.flatten())
    }

    /// Why the last attempt of a stage did not pass.
    pub fn last_kind(&self, task: i64, stage: &str) -> Result<Option<Kind>> {
        let sql = "SELECT kind FROM steps WHERE task = ?1 AND stage = ?2 ORDER BY id DESC LIMIT 1";
        Ok(self.db.query_row(sql, params![task, stage], |r| kind(r, "kind")).optional()?.flatten())
    }

    pub fn add_check(&self, step: i64, c: &Check) -> Result<()> {
        let failed = c.failed_tests.as_ref().map(serde_json::to_string).transpose()?;
        let all = self.db.unchecked_transaction()?;
        all.execute("INSERT INTO checks VALUES (?1, ?2, ?3, ?4)", params![step, c.command, c.passed, c.seconds])?;
        // Its place among the ones of the step, because the table has no number of its own.
        let sql = "INSERT INTO check_details (step, number, started, exit_code, failed_tests, cut)
                   SELECT ?1, count(*), ?2, ?3, ?4, ?5 FROM checks WHERE step = ?1";
        all.execute(sql, params![step, c.started, c.exit_code, failed, c.cut])?;
        Ok(all.commit()?)
    }

    /// In the order in which they ran.
    fn checks(&self, step: i64) -> Result<Vec<Check>> {
        let sql = "SELECT command, passed, seconds, started, exit_code, failed_tests, cut
                   FROM (SELECT *, row_number() OVER (ORDER BY rowid) AS number FROM checks WHERE step = ?1) c
                   LEFT JOIN check_details d ON d.step = c.step AND d.number = c.number ORDER BY c.number";
        let check = |r: &Row| {
            // A detail that cannot be read is not known, and the result still is.
            let failed: Option<String> = r.get(5).unwrap_or_default();
            Ok(Check {
                command: r.get(0)?,
                passed: r.get(1)?,
                seconds: r.get(2)?,
                started: r.get(3).unwrap_or_default(),
                exit_code: r.get(4).unwrap_or_default(),
                failed_tests: failed.and_then(|text| serde_json::from_str(&text).ok()),
                cut: r.get(6).unwrap_or_default(),
            })
        };
        let mut s = self.db.prepare(sql)?;
        Ok(s.query_map([step], check)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Without its end until `end_ci_wait`, so that one that was cut does not look like a short one.
    pub fn start_ci_wait(&self, task: i64) -> Result<i64> {
        self.went_on(task)?;
        self.db.execute("INSERT INTO ci_waits (task, started) VALUES (?1, unixepoch())", [task])?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn end_ci_wait(&self, wait: i64, seconds: u64) -> Result<()> {
        self.db.execute("UPDATE ci_waits SET seconds = ?2 WHERE id = ?1", params![wait, seconds])?;
        Ok(())
    }

    /// Every wait for CI of a task. One that a version before this did not record is there, without what is not known.
    pub fn ci_waits(&self, t: &Task) -> Result<Vec<Wait>> {
        let mut s = self.db.prepare("SELECT started, seconds FROM ci_waits WHERE task = ?1 ORDER BY id")?;
        let wait = |r: &Row| Ok(Wait { started: r.get(0).unwrap_or_default(), seconds: r.get(1).unwrap_or_default() });
        let mut all = s.query_map([t.id], wait)?.collect::<rusqlite::Result<Vec<_>>>()?;
        let been = ["ci", "fix", "done"].contains(&t.stage.as_str()) || self.attempts(t.id, "fix")? > 0;
        if all.is_empty() && been && t.pr.is_some() {
            all.push(Wait::default());
        }
        Ok(all)
    }

    /// Before this version changes a task: if an earlier one did it last, what happened to its waits is not known.
    fn catch_up(&self, task: i64) -> Result<()> {
        let sql =
            format!("UPDATE tasks SET waits_unknown_until = unixepoch() WHERE id = ?1 AND waits_seen IS NOT {SIGNED}");
        if self.db.execute(&sql, [task])? > 0 {
            let sql = "UPDATE person_waits SET state = CASE state WHEN 'open' THEN 'unknown' ELSE 'ended' END
                       WHERE task = ?1 AND state IN ('open', 'tried')";
            self.db.execute(sql, [task])?;
        }
        Ok(())
    }

    /// After this version changes a task.
    fn sign(&self, task: i64) -> Result<()> {
        self.db.execute(&format!("UPDATE tasks SET waits_seen = {SIGNED} WHERE id = ?1"), [task])?;
        Ok(())
    }

    /// The task needs the person from now on, unless it already did. If the last run got nowhere and stopped for the same
    /// reason, it is still the same wait.
    fn start_person_wait(&self, task: i64, kind: Option<Kind>) -> Result<()> {
        let open = "SELECT EXISTS (SELECT 1 FROM person_waits WHERE task = ?1 AND state = 'open')";
        if self.db.query_row(open, [task], |r| r.get(0))? {
            return Ok(());
        }
        let mut reason = kind.map_or("unknown", Kind::name).to_string();
        if kind == Some(Kind::Question) {
            let about = self.questions(task)?.into_iter().filter(|q| q.holds() || q.declined("protected"));
            let about: BTreeSet<_> = about.map(|q| q.kind).collect();
            if !about.is_empty() {
                reason += &format!(" ({})", about.into_iter().collect::<Vec<_>>().join(", "));
            }
        }
        let same = "UPDATE person_waits SET state = 'open', ended = NULL WHERE state = 'tried' AND reason = ?2
                    AND id = (SELECT max(id) FROM person_waits WHERE task = ?1)";
        if self.db.execute(same, params![task, reason])? == 0 {
            let new = "INSERT INTO person_waits (task, reason, started, state) VALUES (?1, ?2, unixepoch(), 'open')";
            self.db.execute(new, params![task, reason])?;
        }
        Ok(())
    }

    /// The same for a question that is asked now, before anyone knows if there will be an answer.
    pub fn start_question_wait(&self, task: i64) -> Result<()> {
        self.joined(|| {
            self.catch_up(task)?;
            self.start_person_wait(task, Some(Kind::Question))?;
            self.sign(task)
        })
    }

    /// A run begins, which ends the wait if it goes on. One for an answer that is still missing does not end like this.
    fn try_to_go_on(&self, task: i64) -> Result<()> {
        let asks = self.questions(task)?.iter().any(Question::holds);
        let sql = "UPDATE person_waits SET state = 'tried', ended = unixepoch()
                   WHERE task = ?1 AND state = 'open' AND NOT (?2 AND reason LIKE 'question (%')";
        self.db.execute(sql, params![task, asks])?;
        Ok(())
    }

    /// The run got somewhere, so stopping after this is another wait.
    pub fn went_on(&self, task: i64) -> Result<()> {
        self.db.execute("UPDATE person_waits SET state = 'ended' WHERE task = ?1 AND state = 'tried'", [task])?;
        Ok(())
    }

    /// Nothing is left for the person to do before the task goes on, or it is over.
    pub fn end_person_wait(&self, task: i64) -> Result<()> {
        let sql = "UPDATE person_waits SET state = 'ended', ended = coalesce(ended, unixepoch())
                   WHERE task = ?1 AND state IN ('open', 'tried')";
        self.db.execute(sql, [task])?;
        Ok(())
    }

    fn person_waits_where(&self, which: &str, values: impl rusqlite::Params) -> Result<Vec<PersonWait>> {
        let sql = format!(
            "SELECT w.task, w.reason, w.started, w.ended, w.state = 'open' AND waits_seen IS {SIGNED},
                    max(coalesce(w.ended, unixepoch()) - w.started, 0)
             FROM person_waits w JOIN tasks ON tasks.id = w.task WHERE {which} ORDER BY w.id"
        );
        let wait = |r: &Row| {
            let (ended, goes_on): (Option<u64>, bool) = (r.get(3)?, r.get(4)?);
            let seconds = if goes_on || ended.is_some() { Some(r.get(5)?) } else { None };
            Ok(PersonWait { task: r.get(0)?, reason: r.get(1)?, started: r.get(2)?, ended, goes_on, seconds })
        };
        let mut s = self.db.prepare(&sql)?;
        Ok(s.query_map(values, wait)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Every recorded wait of a task for the person, and which ones are missing.
    pub fn person_waits(&self, task: i64) -> Result<(Vec<PersonWait>, Unknown)> {
        let sql = format!("SELECT waits_seen IS {SIGNED}, waits_unknown_until FROM tasks WHERE id = ?1");
        let unknown = self.db.query_row(&sql, [task], |r| {
            Ok(match (r.get(0)?, r.get(1)?) {
                (false, _) => Unknown::All,
                (true, Some(until)) => Unknown::Until(until),
                (true, None) => Unknown::None,
            })
        })?;
        Ok((self.person_waits_where("w.task = ?1", [task])?, unknown))
    }

    /// The waits of every project that started in these days, as `counted` has the steps.
    pub fn person_waits_in(&self, since: &str, until: &str) -> Result<Vec<PersonWait>> {
        self.person_waits_where("date(w.started, 'unixepoch', 'localtime') BETWEEN ?1 AND ?2", [since, until])
    }

    /// Tasks with a step in these days after which a wait may be missing.
    pub fn unknown_person_waits_in(&self, since: &str, until: &str) -> Result<BTreeSet<i64>> {
        let sql = format!(
            "SELECT DISTINCT tasks.id FROM tasks JOIN steps s ON s.task = tasks.id
             WHERE date(s.started, 'localtime') BETWEEN ?1 AND ?2
             AND (waits_seen IS NOT {SIGNED} OR unixepoch(s.started) <= waits_unknown_until)"
        );
        let mut s = self.db.prepare(&sql)?;
        Ok(s.query_map([since, until], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    /// For the person: a time of the record as the clock of this computer shows it.
    pub fn clock(&self, at: Option<u64>) -> Result<String> {
        let sql = "SELECT coalesce(datetime(?1, 'unixepoch', 'localtime'), 'unknown')";
        Ok(self.db.query_row(sql, [at], |r| r.get(0))?)
    }

    pub fn ask(&self, task: i64, kind: &str, question: &str, recommendation: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO questions (task, kind, question, recommendation) VALUES (?1, ?2, ?3, ?4)",
            params![task, kind, question, recommendation],
        )?;
        Ok(())
    }

    /// What the steps and the tasks say about the subscription. `since` is for a pause without a known time. What an API key
    /// paid for does not count.
    pub fn subscription(&self, since: u64) -> Result<Subscription> {
        // Of a window that came back after the reading, what was used is not known anymore. The step that reached the limit
        // may only have ended after that. A reading is from when it came, and not from the end of its step, if that is known.
        let last = |window: &str, age: &str, came_back: &str| {
            format!(
                "(SELECT {window} FROM (SELECT *, coalesce({window}_at, unixepoch(coalesce(ended, started))) AS came
                                         FROM steps) s WHERE {window} IS NOT NULL AND paid_by IS NOT 'api_key'
                  AND came > unixepoch('now', '-{age}')
                  AND NOT EXISTS (SELECT 1 FROM limits WHERE at <= unixepoch() AND {came_back}
                                  AND (limits.step = s.id OR came < at))
                  ORDER BY came DESC, id DESC LIMIT 1)"
            )
        };
        // Without a name, it counts as the 5 hour one, so that the weekly reading still holds. A weekly limit of one model
        // says nothing about either.
        let windows = [
            last("five_hour", "5 hours", "coalesce(name, '') NOT LIKE 'seven_day%'"),
            last("seven_day", "7 days", "name = 'seven_day'"),
        ]
        .join(", ");
        let limits = "WITH limits AS (SELECT id AS step, json_extract(reached, '$.resets_at') AS at,
                                             json_extract(reached, '$.window') AS name
                                      FROM steps WHERE reached IS NOT NULL AND paid_by IS NOT 'api_key')";
        let sql = "coalesce(max(resumes_at > unixepoch()), 0) OR EXISTS (SELECT 1 FROM limits WHERE at > unixepoch()),
                   EXISTS (SELECT 1 FROM limits WHERE at <= unixepoch()), coalesce(max(state = 'paused'
                   AND resumes_at IS NULL AND unixepoch(updated) >= ?1), 0) FROM tasks WHERE
                   (SELECT paid_by FROM steps WHERE task = tasks.id ORDER BY id DESC LIMIT 1) IS NOT 'api_key'";
        let row = |r: &Row| {
            let (five_hour, seven_day) = (r.get(0)?, r.get(1)?);
            Ok(Subscription { five_hour, seven_day, reached: r.get(2)?, came_back: r.get(3)?, unknown: r.get(4)? })
        };
        Ok(self.db.query_row(&format!("{limits} SELECT {windows}, {sql}"), [since], row)?)
    }

    pub fn refuse(&self, r: &Ready, reason: &str) -> Result<()> {
        let sql = "INSERT INTO refused VALUES (?1, ?2, ?3, ?4)";
        Ok(self.db.execute(sql, params![r.repo, r.number, r.at, reason]).map(|_| ())?)
    }

    /// Why this approval failed before there was a task, if it did. The queue asks this before anything else.
    pub fn refused(&self, r: &Ready) -> Result<Option<String>> {
        self.db.execute_batch(REFUSED)?;
        let sql = "SELECT reason FROM refused WHERE repo = ?1 AND issue = ?2 AND approved = ?3";
        Ok(self.db.query_row(sql, params![r.repo, r.number, r.at], |r| r.get(0)).optional()?)
    }

    /// All that `work` writes, or nothing: a crash in the middle leaves none of it.
    pub fn together(&self, work: impl FnOnce() -> Result<()>) -> Result<()> {
        // Whoever reads before it writes would fail, and not wait, if another gaia wrote in between.
        let all = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        work()?;
        Ok(all.commit()?)
    }

    /// The same, as a part of what is already being written together, if something is.
    fn joined(&self, work: impl FnOnce() -> Result<()>) -> Result<()> {
        if self.db.is_autocommit() { self.together(work) } else { work() }
    }

    pub fn questions(&self, task: i64) -> Result<Vec<Question>> {
        let mut s = self.db.prepare("SELECT * FROM questions WHERE task = ?1 ORDER BY id")?;
        Ok(s.query_map([task], question)?.collect::<rusqlite::Result<_>>()?)
    }

    /// `images`: the person asked for a change to the images, and said so apart from the text. The last answer that was missing
    /// ends the wait for it.
    pub fn answer(&self, question: i64, answer: &str, images: bool) -> Result<()> {
        self.joined(|| {
            let task = self.db.query_row("SELECT task FROM questions WHERE id = ?1", [question], |r| r.get(0))?;
            self.catch_up(task)?;
            let sql = "UPDATE questions SET answer = ?2, images = ?3, answered = CURRENT_TIMESTAMP WHERE id = ?1";
            self.db.execute(sql, params![question, answer, images])?;
            if !self.questions(task)?.iter().any(Question::holds) {
                let sql = "UPDATE person_waits SET state = 'ended', ended = unixepoch()
                           WHERE task = ?1 AND state = 'open' AND reason LIKE 'question (%'";
                self.db.execute(sql, [task])?;
            }
            self.sign(task)
        })
    }

    /// Whether the person asked for a change to the images in any answer of this task.
    pub fn images_asked(&self, task: i64) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM questions WHERE task = ?1 AND answer IS NOT NULL AND images = 1)";
        Ok(self.db.query_row(sql, [task], |r| r.get(0))?)
    }

    pub fn correct(&self, task: i64, correction: &str, reason: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO corrections (task, correction, reason) VALUES (?1, ?2, ?3)",
            params![task, correction, reason],
        )?;
        Ok(())
    }

    /// Runs from the newest to the oldest, with what is needed to rebuild the copy of the project.
    pub fn runs(&self) -> Result<Vec<(String, String, String)>> {
        let mut s = self.db.prepare(
            "SELECT run, folder, base_commit FROM steps JOIN tasks ON tasks.id = steps.task ORDER BY steps.id DESC",
        )?;
        Ok(s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?)
    }

    /// Runs that ended more than these years ago, from the oldest, of tasks that are done or cancelled. A task that an
    /// adjustment continues is only over when the adjustment is too.
    pub fn finished_runs(&self, years: u32) -> Result<Vec<Finished>> {
        let sql = "SELECT run, repo, issue, ended FROM steps JOIN tasks t ON t.id = steps.task
                   WHERE ended < datetime('now', ?1) AND state IN ('done', 'cancelled')
                   AND NOT EXISTS (SELECT 1 FROM tasks later WHERE later.repo = t.repo AND later.issue = t.issue
                                   AND later.branch = t.branch AND later.id > t.id
                                   AND later.state NOT IN ('done', 'cancelled'))
                   ORDER BY steps.id";
        let mut s = self.db.prepare(sql)?;
        let run = |r: &Row| Ok(Finished { run: r.get(0)?, repo: r.get(1)?, issue: r.get(2)?, ended: r.get(3)? });
        Ok(s.query_map([format!("-{years} years")], run)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn history(&self, task: i64) -> Result<Vec<Step>> {
        let mut s = self.db.prepare(
            "SELECT stage || ' ' || attempt || ': ' || coalesce(outcome, 'in progress') || ', ' || model || ' ' || effort,
             run, coalesce(detail, ''), seconds, (SELECT coalesce(sum(seconds), 0) FROM checks WHERE step = steps.id),
             tokens_in, tokens_out, tokens_cache_written, tokens_cache_read, api_equivalent_usd, paid_by, measures, turns, kind, id
             FROM steps WHERE task = ?1 ORDER BY id",
        )?;
        let step = |r: &Row| {
            let seconds = (r.get(3)?, r.get(4)?);
            let (tokens, paid_by) = (tokens(r, 5)?, paid_by(r, 10)?);
            let measures = r.get::<_, Option<String>>(11)?.and_then(|text| serde_json::from_str(&text).ok());
            let checks = Vec::new();
            let (title, run, detail, turns) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(12)?);
            let kind = kind(r, "kind")?;
            Ok((r.get("id")?, Step { title, run, kind, detail, seconds, turns, tokens, paid_by, measures, checks }))
        };
        let steps = s.query_map([task], step)?.collect::<rusqlite::Result<Vec<(i64, Step)>>>()?;
        steps.into_iter().map(|(id, step)| Ok(Step { checks: self.checks(id)?, ..step })).collect()
    }

    /// What the whole task used, with what it adjusts.
    pub fn total(&self, task: i64) -> Result<Total> {
        const PARTS: &str =
            "WITH parts AS (SELECT p.id, p.seconds FROM tasks t JOIN tasks p ON p.repo = t.repo AND p.issue = t.issue
                            AND p.branch = t.branch AND p.id <= t.id WHERE t.id = ?1)";
        let sql = format!(
            "{PARTS} SELECT paid_by, sum(api_equivalent_usd) FROM steps WHERE task IN (SELECT id FROM parts)
             GROUP BY paid_by ORDER BY paid_by IS NULL, paid_by"
        );
        let mut s = self.db.prepare(&sql)?;
        let costs = s.query_map([task], |r| Ok((paid_by(r, 0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let sql = format!(
            "{PARTS} SELECT (SELECT sum(seconds) FROM parts), count(*) - count(api_equivalent_usd), sum(tokens_in),
                    sum(tokens_out), sum(tokens_cache_written), sum(tokens_cache_read), NULL,
                    count(*) - count(tokens_in + tokens_out + tokens_cache_written + tokens_cache_read)
             FROM steps WHERE task IN (SELECT id FROM parts)"
        );
        let total = |r: &Row| {
            let (seconds, tokens, unknown, unknown_tokens) = (r.get(0)?, tokens(r, 2)?, r.get(1)?, r.get(7)?);
            Ok(Total { seconds, tokens, costs, unknown, unknown_tokens })
        };
        Ok(self.db.query_row(&sql, [task], total)?)
    }

    /// First and last day of a report, in local time. Without a last day, it is today; without a first one, there are 30 days.
    pub fn period(&self, since: Option<&str>, until: Option<&str>) -> Result<(String, String)> {
        for day in since.iter().chain(&until) {
            // SQLite turns February 30 into a day of March.
            if !self.db.query_row("SELECT date(?1) IS ?1", [day], |r| r.get::<_, bool>(0))? {
                return fail(format!("`{}` is not a date like 2026-12-31", crate::cmd::name(day)));
            }
        }
        let sql = "SELECT coalesce(?1, date(until, '-29 days')), until
                   FROM (SELECT coalesce(?2, date('now', 'localtime')) AS until)";
        let (since, until) = self.db.query_row(sql, [since, until], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if since > until {
            return fail(format!("the period ends before it starts: from {since} to {until}"));
        }
        Ok((since, until))
    }

    /// Steps of every project that started in these days, the first and the last included, in local time.
    pub fn counted(&self, since: &str, until: &str) -> Result<Vec<Counted>> {
        let mut s = self.db.prepare(
            "SELECT id, task, stage, outcome, seconds, (SELECT coalesce(sum(seconds), 0) FROM checks WHERE step = s.id),
             api_equivalent_usd, paid_by, NOT EXISTS (SELECT 1 FROM steps WHERE task = s.task AND id > s.id),
             kind, EXISTS (SELECT 1 FROM check_details WHERE step = s.id AND cut = 1)
             FROM steps s WHERE date(started, 'localtime') BETWEEN ?1 AND ?2 ORDER BY id",
        )?;
        let step = |r: &Row| {
            Ok(Counted {
                id: r.get(0)?,
                task: r.get(1)?,
                stage: r.get(2)?,
                outcome: r.get(3)?,
                seconds: r.get(4)?,
                checks: r.get(5)?,
                api_equivalent_usd: r.get(6)?,
                paid_by: paid_by(r, 7)?,
                last: r.get(8)?,
                kind: kind(r, "kind")?,
                cut: r.get(10)?,
            })
        };
        Ok(s.query_map([since, until], step)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Every question, with the step that it came after.
    pub fn asked(&self) -> Result<Vec<(i64, Question)>> {
        let sql = "SELECT *, (SELECT max(id) FROM steps WHERE task = q.task AND ended <= q.asked) AS step
                   FROM questions q WHERE step IS NOT NULL ORDER BY id";
        let mut s = self.db.prepare(sql)?;
        Ok(s.query_map([], |r| Ok((r.get("step")?, question(r)?)))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn corrections(&self, task: i64) -> Result<Vec<(String, String)>> {
        let mut s = self.db.prepare("SELECT correction, reason FROM corrections WHERE task = ?1 ORDER BY id")?;
        Ok(s.query_map([task], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_progress_of_a_step_leaves_alone_what_the_queue_decides_with() {
        let folder =
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/record-progress-{}", std::process::id()));
        let record = Record::open(&folder).unwrap();
        let mut t = Task { repo: "o/r".into(), issue: 7, ..Task::default() };
        record.add_task(&mut t).unwrap();
        let step = record.start_step(&t, 1, "r", "m", "e").unwrap();
        let reached = Some(Reached { resets_at: u64::from(u32::MAX), window: None });
        let usage = Usage { turns: Some(2), five_hour: Some(0.9), reached, ..Usage::default() };
        record.save_progress(step, &usage).unwrap();
        let s = record.subscription(0).unwrap();
        assert_eq!((record.history(t.id).unwrap()[0].turns, s.five_hour, s.reached), (Some(2), None, false));
        record.save_usage(step, &usage).unwrap();
        let s = record.subscription(0).unwrap();
        assert_eq!((s.five_hour, s.reached), (Some(0.9), true));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_record_from_the_first_format_is_kept() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/record-1-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let old = SCHEMA.replace(" tree TEXT,", "").replace("user_version = 2", "user_version = 1");
        let db = Connection::open(folder.join("gaia.db")).unwrap();
        db.execute_batch(&old).unwrap();
        db.execute_batch(
            "INSERT INTO tasks (repo, issue, title, request, state, stage, folder, base, base_commit, branch)
             VALUES ('o/r', 7, '', '', 'done', 'done', '', '', '', '')",
        )
        .unwrap();
        drop(db);
        let record = Record::open(&folder).unwrap();
        let t = record.latest("o/r", 7).unwrap().unwrap();
        assert!(t.limits.is_none() && t.cuts == 0 && !t.asks, "what the person lowered is not known");
        record.save_tree(t.id, "abc").unwrap();
        assert_eq!(Record::open(&folder).unwrap().latest("o/r", 7).unwrap().unwrap().tree.as_deref(), Some("abc"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_limit_that_came_back_discards_only_the_reading_of_its_window() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/record-limit-{}", std::process::id()));
        let record = Record::open(&folder).unwrap();
        let mut t = Task { repo: "o/r".into(), issue: 7, stage: "plan".into(), ..Task::default() };
        record.add_task(&mut t).unwrap();
        let step = |run: &str, used: Option<f64>, reached: Option<(i64, Option<&str>)>| {
            let now: i64 = record.db.query_row("SELECT unixepoch()", [], |r| r.get(0)).unwrap();
            let reached = reached.map(|(from_now, window)| Reached {
                resets_at: (now + from_now) as u64,
                window: window.map(String::from),
            });
            let id = record.start_step(&t, 1, run, "m", "e").unwrap();
            let usage = Usage { five_hour: used, seven_day: used, reached, ..Usage::default() };
            record.save_usage(id, &usage).unwrap();
            record.end_step(id, "paused", None, "").unwrap();
            id
        };
        let says = || {
            let s = record.subscription(0).unwrap();
            (s.five_hour, s.seven_day, s.reached, s.came_back)
        };
        step("before", Some(0.8), None);
        record.db.execute("UPDATE steps SET ended = datetime('now', '-60 seconds')", []).unwrap();
        assert_eq!(says(), (Some(0.8), Some(0.8), false, false));
        for (window, five_hour, seven_day) in [
            (None, None, Some(0.8)),
            (Some("five_hour"), None, Some(0.8)),
            (Some("seven_day"), Some(0.8), None),
            (Some("seven_day_opus"), Some(0.8), Some(0.8)),
        ] {
            // The earlier reading and the one of the step that reached the limit, which ends when it is already back.
            for used in [None, Some(0.8)] {
                let limited = step("limited", used, Some((900, window)));
                assert_eq!(says(), (Some(0.8), Some(0.8), true, false), "{window:?}");
                record.db.execute("DELETE FROM steps WHERE id = ?1", [limited]).unwrap();
                let limited = step("limited", used, Some((-5, window)));
                assert_eq!(says(), (five_hour, seven_day, false, true), "{window:?}");
                record.save_paid_by(limited, Some(PaidBy::ApiKey)).unwrap();
                assert_eq!(says(), (Some(0.8), Some(0.8), false, false), "an API key says nothing: {window:?}");
                record.db.execute("DELETE FROM steps WHERE id = ?1", [limited]).unwrap();
            }
        }
        step("limited", None, Some((-5, None)));
        step("after", Some(0.9), None);
        assert_eq!(says(), (Some(0.9), Some(0.9), false, true), "a reading from after it came back counts");
        drop(record);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_reading_is_as_old_as_when_it_came_and_not_as_the_end_of_its_step() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/record-came-{}", std::process::id()));
        let record = Record::open(&folder).unwrap();
        let mut t = Task { repo: "o/r".into(), issue: 7, stage: "plan".into(), ..Task::default() };
        record.add_task(&mut t).unwrap();
        let now: u64 = record.db.query_row("SELECT unixepoch()", [], |r| r.get(0)).unwrap();
        // Each step ends now.
        let step = |run: &str, used: f64, ago: Option<u64>, reached: Option<Reached>| {
            let (used, at) = (reached.is_none().then_some(used), ago.map(|ago| now - ago));
            let (five_hour_at, seven_day_at) = (at, at);
            let usage =
                Usage { five_hour: used, seven_day: used, five_hour_at, seven_day_at, reached, ..Usage::default() };
            let id = record.start_step(&t, 1, run, "m", "e").unwrap();
            record.save_usage(id, &usage).unwrap();
            record.end_step(id, "passed", None, "").unwrap();
        };
        let says = || {
            let s = record.subscription(0).unwrap();
            (s.five_hour, s.seven_day)
        };
        let hour = 3600;
        step("a week", 0.9, Some(7 * 24 * hour + 60), None);
        assert_eq!(says(), (None, None));
        step("6 hours", 0.8, Some(6 * hour), None);
        assert_eq!(says(), (None, Some(0.8)));
        step("2 minutes", 0.7, Some(120), None);
        step("3 minutes", 0.6, Some(180), None);
        assert_eq!(says(), (Some(0.7), Some(0.7)), "the last one to come, and not the one of the last step");
        // The limit of each window came back a minute ago, in the middle of those steps.
        let back = |window: &str| Some(Reached { resets_at: now - 60, window: Some(window.into()) });
        step("5 hour limit", 0.0, None, back("five_hour"));
        assert_eq!(says(), (None, Some(0.7)));
        step("weekly limit", 0.0, None, back("seven_day"));
        assert_eq!(says(), (None, None));
        step("after", 0.2, Some(30), None);
        assert_eq!(says(), (Some(0.2), Some(0.2)));
        // As the version before this left it.
        step("old", 0.3, None, None);
        assert_eq!(says(), (Some(0.3), Some(0.3)), "without its time, it is from the end of its step");
        drop(record);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_record_without_the_time_of_the_readings_gets_it_and_keeps_the_rest_and_the_format() {
        let folder =
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/record-readings-{}", std::process::id()));
        let record = Record::open(&folder).unwrap();
        let mut t =
            Task { repo: "o/r".into(), issue: 7, title: "kept".into(), stage: "plan".into(), ..Task::default() };
        record.add_task(&mut t).unwrap();
        let step = record.start_step(&t, 1, "r1", "m", "e").unwrap();
        record.save_usage(step, &Usage { five_hour: Some(0.4), seven_day: Some(0.5), ..Usage::default() }).unwrap();
        // The only difference from the version before.
        let drop_them = "ALTER TABLE steps DROP COLUMN five_hour_at; ALTER TABLE steps DROP COLUMN seven_day_at";
        record.db.execute_batch(drop_them).unwrap();
        drop(record);
        let record = Record::open(&folder).unwrap();
        let s = record.subscription(0).unwrap();
        assert_eq!((s.five_hour, s.seven_day), (Some(0.4), Some(0.5)));
        assert_eq!(record.latest("o/r", 7).unwrap().unwrap().title, "kept");
        let version: i64 = record.db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 2, "an earlier version refuses any other number");
        drop(record);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_record_without_the_limit_gets_it_and_keeps_the_rest_and_the_format() {
        let folder =
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/record-reached-{}", std::process::id()));
        let record = Record::open(&folder).unwrap();
        let mut t =
            Task { repo: "o/r".into(), issue: 7, title: "kept".into(), stage: "plan".into(), ..Task::default() };
        record.add_task(&mut t).unwrap();
        let step = record.start_step(&t, 1, "r1", "m", "e").unwrap();
        record.save_usage(step, &Usage { turns: Some(4), ..Usage::default() }).unwrap();
        // The only difference from the version before.
        record.db.execute_batch("ALTER TABLE steps DROP COLUMN reached").unwrap();
        drop(record);
        let record = Record::open(&folder).unwrap();
        let row = "SELECT title, turns, reached IS NULL, (SELECT user_version FROM pragma_user_version)
                   FROM steps JOIN tasks ON tasks.id = task";
        let row = record.db.query_row(row, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!(row, ("kept".to_string(), 4, true, 2), "an earlier version refuses any other number");
        drop(record);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_record_without_the_measures_gets_them_and_keeps_the_rest_and_the_format() {
        let folder =
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/record-measures-{}", std::process::id()));
        let record = Record::open(&folder).unwrap();
        let mut t = Task { repo: "o/r".into(), issue: 7, stage: "plan".into(), ..Task::default() };
        record.add_task(&mut t).unwrap();
        let old = record.start_step(&t, 1, "old", "m", "e").unwrap();
        record.add_check(old, &Check { command: "true".into(), passed: true, seconds: 3, ..Check::default() }).unwrap();
        record.end_step(old, "passed", None, "kept").unwrap();
        // The only difference from the version before.
        record.db.execute_batch("ALTER TABLE steps DROP COLUMN measures").unwrap();
        drop(record);
        let record = Record::open(&folder).unwrap();
        let new = record.start_step(&t, 2, "new", "m", "e").unwrap();
        let measures = Measures { short: 4, ..Measures::default() };
        record.save_measures(new, &measures).unwrap();
        let version: i64 = record.db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 2, "an earlier version refuses any other number");
        // An earlier version writes this one without names of columns, so it may not get another.
        let columns = "SELECT count(*) FROM pragma_table_info('checks')";
        assert_eq!(record.db.query_row(columns, [], |r| r.get::<_, i64>(0)).unwrap(), 4);
        let all = record.history(t.id).unwrap();
        assert_eq!((all[0].detail.as_str(), all[0].seconds.1), ("kept", 3));
        assert_eq!((&all[0].measures, &all[1].measures), (&None, &Some(measures)));
        // One that cannot be read is not known, and the rest still is.
        record.db.execute("UPDATE steps SET measures = '{'", []).unwrap();
        assert!(record.history(t.id).unwrap().iter().all(|s| s.measures.is_none()));
        drop(record);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_answer_from_before_the_images_were_asked_about_does_not_ask_for_them() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/record-images-{}", std::process::id()));
        let record = Record::open(&folder).unwrap();
        let mut t = Task { repo: "o/r".into(), issue: 7, stage: "plan".into(), ..Task::default() };
        record.add_task(&mut t).unwrap();
        record.ask(t.id, "review", "Keep it?", "Ask").unwrap();
        record.answer(1, "no. Instead: Add an image", true).unwrap();
        // The only difference from the version before.
        record.db.execute_batch("ALTER TABLE questions DROP COLUMN images").unwrap();
        drop(record);
        let record = Record::open(&folder).unwrap();
        assert_eq!(record.questions(t.id).unwrap()[0].answer.as_deref(), Some("no. Instead: Add an image"));
        assert!(!record.images_asked(t.id).unwrap() && !record.questions(t.id).unwrap()[0].images);
        let version: i64 = record.db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 2, "an earlier version refuses any other number");
        record.answer(1, "no. Instead: Add an image", true).unwrap();
        assert!(record.images_asked(t.id).unwrap() && !record.images_asked(t.id + 1).unwrap());
        drop(record);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_the_agents_own_attempts_count_and_a_crash_is_noticed() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/record-{}", std::process::id()));
        let record = Record::open(&folder).unwrap();
        let mut t = Task { repo: "o/r".into(), issue: 7, stage: "execute".into(), ..Task::default() };
        record.add_task(&mut t).unwrap();
        for (i, outcome) in ["failed", "interrupted", "waiting", "out of time", "no space", "paused", "error", "passed"]
            .iter()
            .enumerate()
        {
            let step = record.start_step(&t, 1, &i.to_string(), "m", "e").unwrap();
            record.end_step(step, outcome, None, "").unwrap();
            let cut: Vec<_> = (1..=i % 7).rev().map(|n| n.to_string()).collect();
            assert_eq!(record.cut(&t).unwrap(), cut, "after {outcome}");
            if i == 6 {
                t.change_run = Some("5".into());
                assert_eq!(record.cut(&t).unwrap(), ["6"], "nothing from before the saved change");
                t.change_run = None;
            }
        }
        assert_eq!(record.attempts(t.id, "execute").unwrap(), 2);
        let crashed = record.start_step(&t, 3, "r3", "m", "e").unwrap();
        assert_eq!(record.unfinished().unwrap(), [(crashed, "r3".to_string(), "interrupted")]);
        t.change_run = Some("r3".into());
        record.save(&t).unwrap();
        assert_eq!(record.unfinished().unwrap()[0].2, "passed", "its result was already kept");

        // What is saved is what another run of gaia reads.
        (t.state, t.pr, t.resumes_at) = ("paused".into(), Some("url".into()), Some(9));
        t.limits = Some(Limits { minutes: Some(5), ..Limits::default() });
        record.save(&t).unwrap();
        record.save_seconds(t.id, 61).unwrap();
        let again = Record::open(&folder).unwrap().latest("o/r", 7).unwrap().unwrap();
        assert_eq!((again.state.as_str(), again.pr, again.resumes_at, again.seconds), ("paused", t.pr, Some(9), 61));
        assert!(matches!(again.limits, Some(Limits { minutes: Some(5), attempts: None, lines: None })));
        drop(record);
        fs::remove_dir_all(folder).unwrap();
    }
}
