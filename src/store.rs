//! The queue of a repository: its cards, what became of each and its runs.
//!
//! A SQLite file in `.gaia/`, because the command line writes to it while a
//! worker reads, and a panel will too. Only the worker moves a card that is
//! running; a command may touch the others.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::config::Depth;
use crate::phase::Phase;
use crate::redact::redact;
use crate::runlog::unix_ms;
use crate::workspace::{self, STATE_DIR, slugify};

const FILE: &str = "gaia.db";
/// Of the tables below. A file from a later Gaia is left alone.
const VERSION: i64 = 4;
/// From each version to the next, in order: the first takes 1 to 2.
///
/// 2 adds the `backlog` state. The tables are the same, but a Gaia that
/// knows only version 1 cannot read a card in it, so the file says so.
/// 3 keeps a removed card, with when it was removed: it may have cost money,
/// and a person may want it back.
/// 4 adds the `waiting` state, where a card stopped and goes on from, and
/// what a person answered a card that stopped.
const MIGRATIONS: &[&str] = &[
    "",
    "ALTER TABLE task ADD COLUMN removed_ms INTEGER;",
    "ALTER TABLE task ADD COLUMN stop TEXT; \
     CREATE TABLE reply ( \
         id INTEGER PRIMARY KEY AUTOINCREMENT, \
         task INTEGER NOT NULL REFERENCES task(id) ON DELETE CASCADE, \
         kind TEXT NOT NULL, \
         text TEXT NOT NULL, \
         created_ms INTEGER NOT NULL, \
         run TEXT \
     ); \
     CREATE INDEX reply_of_task ON reply(task);",
];
const TABLES: &str = "
    CREATE TABLE task (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        text TEXT NOT NULL,
        labels TEXT NOT NULL,
        depth TEXT NOT NULL,
        routed_by TEXT NOT NULL,
        accept_flagged INTEGER NOT NULL,
        state TEXT NOT NULL,
        reason TEXT NOT NULL DEFAULT '',
        work TEXT,
        pull_request TEXT,
        created_ms INTEGER NOT NULL,
        updated_ms INTEGER NOT NULL,
        removed_ms INTEGER,
        stop TEXT
    );
    CREATE TABLE run (
        id TEXT PRIMARY KEY,
        task INTEGER NOT NULL REFERENCES task(id) ON DELETE CASCADE,
        status TEXT NOT NULL DEFAULT '',
        reason TEXT NOT NULL DEFAULT '',
        cost_usd REAL NOT NULL DEFAULT 0,
        started_ms INTEGER NOT NULL,
        ended_ms INTEGER
    );
    CREATE INDEX run_of_task ON run(task);
    CREATE TABLE reply (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        task INTEGER NOT NULL REFERENCES task(id) ON DELETE CASCADE,
        kind TEXT NOT NULL,
        text TEXT NOT NULL,
        created_ms INTEGER NOT NULL,
        run TEXT
    );
    CREATE INDEX reply_of_task ON reply(task);
";

/// How long to wait for another process that is writing.
const PATIENCE: Duration = Duration::from_secs(10);

/// Opens a database, with `tables` in it when it is new. A file from an
/// earlier version goes through `migrations`, where the one at index `i`
/// takes version `i + 1` to the next, in the same transaction.
pub fn open(path: &Path, version: i64, tables: &str, migrations: &[&str]) -> Result<Connection> {
    let open = || -> Result<Connection> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut db = Connection::open(path)?;
        db.busy_timeout(PATIENCE)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        // Two commands may find the file new at the same time.
        let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let found: i64 = change.pragma_query_value(None, "user_version", |row| row.get(0))?;
        match found {
            0 => {
                change.execute_batch(tables)?;
                change.pragma_update(None, "user_version", version)?;
            }
            found if found == version => {}
            found if found > 0 && found < version => {
                let steps = migrations.get(found as usize - 1..version as usize - 1);
                let Some(steps) = steps else {
                    bail!("there is no way from version {found} to {version}");
                };
                for step in steps {
                    change.execute_batch(step)?;
                }
                change.pragma_update(None, "user_version", version)?;
            }
            found => bail!("it is from another version of Gaia ({found}, not {version})"),
        }
        change.commit()?;
        Ok(db)
    };
    open().with_context(|| format!("could not open {}", path.display()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Written down, and out of the queue until a person releases it.
    Backlog,
    /// Waiting for a worker.
    Ready,
    Running,
    /// Its pull request is open.
    Review,
    /// The pull request was merged.
    Done,
    /// The pull request was closed without merging.
    Rejected,
    Failed,
    /// Stopped for a person to decide, with nothing gone wrong: the spec of
    /// a `deep` card waits to be approved.
    Waiting,
}

impl State {
    const ALL: [State; 8] = [
        State::Backlog,
        State::Ready,
        State::Running,
        State::Review,
        State::Done,
        State::Rejected,
        State::Failed,
        State::Waiting,
    ];

    pub fn name(self) -> &'static str {
        match self {
            State::Backlog => "backlog",
            State::Ready => "ready",
            State::Running => "running",
            State::Review => "review",
            State::Done => "done",
            State::Rejected => "rejected",
            State::Failed => "failed",
            State::Waiting => "waiting",
        }
    }
}

/// What a card that passed left to be published.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub branch: String,
    pub worktree: String,
    pub commit: String,
    pub title: String,
    pub body: String,
}

/// Where a card that stopped goes on from. Kept with the card from the end
/// of a run until the next one starts, with its worktree on the disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    /// How the run ended, as the run log names it: `waiting` for a spec to
    /// be approved, `passed`, or why it failed, such as `checks_failed`.
    pub status: String,
    /// Why, in the words of the run.
    pub reason: String,
    /// The phase of the plan it stopped in; `None` when it passed.
    pub phase: Option<Phase>,
    /// The phase whose session takes what comes next: the one it stopped
    /// in, or `Debug` when the session that wrote the code fixes it.
    pub by: Phase,
    /// That session, when the runtime named one.
    pub session: Option<String>,
    /// The session that wrote the code.
    pub author: Option<String>,
    /// The spec, relative to the worktree.
    pub spec: Option<String>,
    /// Whether a reviewer wrote a review the next one should read.
    pub reviewed: bool,
    /// Every phase of the card, in order.
    pub plan: Vec<Phase>,
    pub branch: String,
    pub worktree: String,
    /// Names the files a phase writes for the card.
    pub slug: String,
    /// The commit the card started from.
    pub base: String,
    /// The cost each session of the card reported last, in dollars. The
    /// runtime reports what a session cost since it began, so the call that
    /// resumes one cost only what it adds to this.
    #[serde(default)]
    pub spent: BTreeMap<String, f64>,
}

impl Stop {
    /// Whether a person's answer can take the card on. A runtime that failed
    /// is not the card's to fix, and a guard that stopped it would again.
    pub fn takes_reply(&self) -> bool {
        !["agent_error", "blocked"].contains(&self.status.as_str())
    }
}

/// What a person answered a card that stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The spec is right: go on.
    Approve,
    Reply(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub id: i64,
    pub task: i64,
    pub answer: Answer,
    pub created_ms: u64,
    /// The run it was given to; `None` until a worker takes the card.
    pub run: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: i64,
    pub text: String,
    pub labels: Vec<String>,
    pub depth: Depth,
    /// What chose the depth, for a person to read.
    pub routed_by: String,
    pub accept_flagged: bool,
    pub state: State,
    /// Why it failed, or went back to the queue.
    pub reason: String,
    /// Set when a run passed. Until there is a pull request, publishing it is
    /// all that is left to do.
    pub work: Option<Work>,
    /// The address of its pull request.
    pub pull_request: Option<String>,
    pub created_ms: u64,
    pub updated_ms: u64,
    /// Where it goes on from when it stopped, or when its pull request has
    /// to change.
    pub stop: Option<Stop>,
}

impl Task {
    pub fn title(&self) -> &str {
        self.text.lines().next().unwrap_or_default()
    }

    /// Whether a person may answer it now, and so take it on from where it
    /// stopped.
    pub fn takes_reply(&self) -> bool {
        let stopped = matches!(self.state, State::Waiting | State::Failed | State::Review);
        stopped && self.stop.as_ref().is_some_and(Stop::takes_reply)
    }
}

/// A card on its way in.
pub struct NewTask<'a> {
    pub text: &'a str,
    pub labels: &'a [String],
    pub depth: Depth,
    pub routed_by: &'a str,
    pub accept_flagged: bool,
    /// Kept out of the queue until it is released.
    pub backlog: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// Also the name of its log in `.gaia/runs/`.
    pub id: String,
    pub task: i64,
    /// Empty while it runs.
    pub status: String,
    pub reason: String,
    pub cost_usd: f64,
    pub started_ms: u64,
    pub ended_ms: Option<u64>,
}

pub struct Store {
    db: Connection,
}

const TASK: &str = "id, text, labels, depth, routed_by, accept_flagged, state, reason, work, \
                    pull_request, created_ms, updated_ms, stop";
const REPLY: &str = "id, task, kind, text, created_ms, run";
const RUN: &str = "id, task, status, reason, cost_usd, started_ms, ended_ms";

impl Store {
    /// The store of the repository at `root`, made when there is none.
    pub fn open(root: &Path) -> Result<Self> {
        workspace::exclude_state_dir(root)?;
        let db = open(
            &root.join(STATE_DIR).join(FILE),
            VERSION,
            TABLES,
            MIGRATIONS,
        )?;
        Ok(Self { db })
    }

    pub fn add(&self, new: &NewTask) -> Result<Task> {
        let now = unix_ms() as i64;
        self.db.execute(
            "INSERT INTO task (text, labels, depth, routed_by, accept_flagged, state, \
             created_ms, updated_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                new.text,
                serde_json::to_string(new.labels)?,
                new.depth.name(),
                new.routed_by,
                new.accept_flagged,
                match new.backlog {
                    true => State::Backlog.name(),
                    false => State::Ready.name(),
                },
                now
            ],
        )?;
        self.get(self.db.last_insert_rowid())
    }

    /// A card that was not removed.
    pub fn get(&self, id: i64) -> Result<Task> {
        let query = format!("SELECT {TASK} FROM task WHERE id = ?1 AND removed_ms IS NULL");
        let found = self.db.query_row(&query, [id], read_task).optional()?;
        found.with_context(|| format!("there is no card #{id}"))
    }

    /// Every card that was not removed, the oldest first.
    pub fn list(&self) -> Result<Vec<Task>> {
        let query = format!("SELECT {TASK} FROM task WHERE removed_ms IS NULL ORDER BY id");
        let mut query = self.db.prepare(&query)?;
        let tasks = query.query_map([], read_task)?;
        Ok(tasks.collect::<rusqlite::Result<_>>()?)
    }

    pub fn in_state(&self, state: State) -> Result<Vec<Task>> {
        let mut tasks = self.list()?;
        tasks.retain(|task| task.state == state);
        Ok(tasks)
    }

    /// The cards in the queue, in the order a worker takes them: those that
    /// go on from where they stopped first, because they already cost money
    /// and a person just looked at them, then the oldest.
    pub fn queue(&self) -> Result<Vec<Task>> {
        let mut tasks = self.in_state(State::Ready)?;
        tasks.sort_by_key(|task| (task.stop.is_none(), task.id));
        Ok(tasks)
    }

    /// What people answered a card, the oldest first.
    pub fn replies(&self, task: i64) -> Result<Vec<Reply>> {
        let query = format!("SELECT {REPLY} FROM reply WHERE task = ?1 ORDER BY id");
        let mut query = self.db.prepare(&query)?;
        let replies = query.query_map([task], read_reply)?;
        Ok(replies.collect::<rusqlite::Result<_>>()?)
    }

    /// Takes a card that stopped on from there: back in the queue, with the
    /// answer for the run that takes it. The text was judged by the caller,
    /// as the text of a card is.
    pub fn answer(&mut self, id: i64, answer: &Answer) -> Result<Task> {
        let change = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let query = format!("SELECT {TASK} FROM task WHERE id = ?1 AND removed_ms IS NULL");
        let found = change.query_row(&query, [id], read_task).optional()?;
        let mut task = found.with_context(|| format!("there is no card #{id}"))?;
        let state = task.state.name();
        match answer {
            Answer::Approve if task.state != State::Waiting => {
                bail!("card #{id} is {state}; only one whose spec waits can be approved")
            }
            Answer::Reply(text) if text.trim().is_empty() => bail!("the reply is empty"),
            Answer::Reply(_) if !task.takes_reply() => match &task.stop {
                Some(_) if task.state == State::Failed => bail!(
                    "card #{id} stopped for a reason an answer cannot fix ({}); try it from \
                     the start",
                    task.reason
                ),
                _ => bail!("card #{id} is {state} and has nowhere to go on from"),
            },
            _ => {}
        }
        let (kind, text) = match answer {
            Answer::Approve => ("approve", ""),
            Answer::Reply(text) => ("reply", text.trim()),
        };
        change.execute(
            "INSERT INTO reply (task, kind, text, created_ms) VALUES (?1, ?2, ?3, ?4)",
            params![id, kind, text, unix_ms() as i64],
        )?;
        // A pull request that has to change keeps its address: the new work
        // goes to the same one.
        task.work = None;
        task.state = State::Ready;
        task.reason.clear();
        write_task(&change, &task)?;
        change.commit()?;
        Ok(task)
    }

    /// Hands the answers given to a run that was lost to the next run of its
    /// card.
    pub fn give_back_replies(&self, run: &str) -> Result<()> {
        self.db
            .execute("UPDATE reply SET run = NULL WHERE run = ?1", [run])?;
        Ok(())
    }

    /// The runs of a card, the oldest first.
    pub fn runs(&self, task: i64) -> Result<Vec<Run>> {
        let query = format!("SELECT {RUN} FROM run WHERE task = ?1 ORDER BY started_ms, id");
        let mut query = self.db.prepare(&query)?;
        let runs = query.query_map([task], read_run)?;
        Ok(runs.collect::<rusqlite::Result<_>>()?)
    }

    /// Takes a card that is ready and marks it as running; `None` when it is
    /// no longer there to take. A card that still has to run gets a run of its
    /// own; one that only lacks its pull request gets none.
    pub fn claim(&mut self, id: i64) -> Result<Option<(Task, Option<String>)>> {
        let change = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let query =
            format!("SELECT {TASK} FROM task WHERE id = ?1 AND state = ?2 AND removed_ms IS NULL");
        let found = change
            .query_row(&query, params![id, State::Ready.name()], read_task)
            .optional()?;
        let Some(mut task) = found else {
            return Ok(None);
        };
        task.state = State::Running;
        task.reason.clear();
        write_task(&change, &task)?;
        let count = "SELECT COUNT(*) FROM run WHERE task = ?1";
        let earlier: i64 = change.query_row(count, [id], |row| row.get(0))?;
        let run = task.work.is_none().then(|| {
            // The numbers tell apart cards with the same title, and the runs
            // of one, whatever the clock says.
            let (slug, nth) = (slugify(&task.text), earlier + 1);
            format!("{}-{slug}-{id}-{nth}", unix_ms())
        });
        if let Some(run) = &run {
            change.execute(
                "INSERT INTO run (id, task, started_ms) VALUES (?1, ?2, ?3)",
                params![run, task.id, unix_ms() as i64],
            )?;
            change.execute(
                "UPDATE reply SET run = ?1 WHERE task = ?2 AND run IS NULL",
                params![run, task.id],
            )?;
        }
        change.commit()?;
        Ok(Some((task, run)))
    }

    /// Writes a card the worker holds.
    pub fn save(&self, task: &Task) -> Result<()> {
        write_task(&self.db, task)
    }

    pub fn end_run(&self, id: &str, status: &str, reason: &str, cost_usd: f64) -> Result<()> {
        self.db.execute(
            "UPDATE run SET status = ?2, reason = ?3, cost_usd = ?4, ended_ms = ?5 WHERE id = ?1",
            params![id, status, redact(reason), cost_usd, unix_ms() as i64],
        )?;
        Ok(())
    }

    /// Puts a card from the backlog in the queue.
    pub fn release(&self, id: i64) -> Result<Task> {
        self.shift(
            id,
            State::Backlog,
            State::Ready,
            "only one in the backlog can be released",
        )
    }

    /// Takes a card that waits in the queue back to the backlog. One a worker
    /// took already is running, and stays the worker's.
    pub fn hold(&self, id: i64) -> Result<Task> {
        let why = "only one that waits in the queue can be held back";
        self.shift(id, State::Ready, State::Backlog, why)
    }

    /// In one statement, so a worker that claims the card at the same moment
    /// either gets it or finds it gone.
    fn shift(&self, id: i64, from: State, to: State, why: &str) -> Result<Task> {
        let shifted = self.db.execute(
            "UPDATE task SET state = ?2, updated_ms = ?3 \
             WHERE id = ?1 AND state = ?4 AND removed_ms IS NULL",
            params![id, to.name(), unix_ms() as i64, from.name()],
        )?;
        let task = self.get(id)?;
        if shifted == 0 {
            bail!("card #{id} is {}; {why}", task.state.name());
        }
        Ok(task)
    }

    /// Puts a card that failed or was turned down back in the queue. One that
    /// passed and was never published keeps its work; any other starts over.
    pub fn retry(&mut self, id: i64) -> Result<Task> {
        let change = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let query = format!("SELECT {TASK} FROM task WHERE id = ?1 AND removed_ms IS NULL");
        let found = change.query_row(&query, [id], read_task).optional()?;
        let mut task = found.with_context(|| format!("there is no card #{id}"))?;
        if !matches!(task.state, State::Failed | State::Rejected) {
            bail!(
                "card #{id} is {}; only one that failed or was rejected can be tried again",
                task.state.name()
            );
        }
        if task.pull_request.take().is_some() {
            task.work = None;
        }
        // From the start: the caller threw its worktree away. Work that only
        // waits to be published keeps where it would go on from.
        if task.work.is_none() {
            task.stop = None;
        }
        task.state = State::Ready;
        task.reason.clear();
        write_task(&change, &task)?;
        change.commit()?;
        Ok(task)
    }

    /// Takes a card off the board and out of the queue. It is only marked:
    /// the card, its runs and their logs stay, and `restore` brings it back.
    pub fn remove(&self, id: i64) -> Result<()> {
        let removed = self.db.execute(
            "UPDATE task SET removed_ms = ?4 \
             WHERE id = ?1 AND state NOT IN (?2, ?3) AND removed_ms IS NULL",
            params![
                id,
                State::Running.name(),
                State::Review.name(),
                unix_ms() as i64
            ],
        )?;
        if removed == 0 {
            let state = self.get(id)?.state.name();
            bail!("card #{id} is {state} and cannot be removed now");
        }
        Ok(())
    }

    /// Cards that were removed, the last removed first.
    pub fn removed(&self) -> Result<Vec<Task>> {
        let query = format!(
            "SELECT {TASK} FROM task WHERE removed_ms IS NOT NULL ORDER BY removed_ms DESC, id DESC"
        );
        let mut query = self.db.prepare(&query)?;
        let tasks = query.query_map([], read_task)?;
        Ok(tasks.collect::<rusqlite::Result<_>>()?)
    }

    /// Puts a removed card back where it was. It keeps its state, so one that
    /// was ready goes back to the queue.
    pub fn restore(&self, id: i64) -> Result<Task> {
        let restored = self.db.execute(
            "UPDATE task SET removed_ms = NULL WHERE id = ?1 AND removed_ms IS NOT NULL",
            [id],
        )?;
        if restored == 0 {
            self.get(id)?;
            bail!("card #{id} was not removed");
        }
        self.get(id)
    }
}

fn write_task(db: &Connection, task: &Task) -> Result<()> {
    let work = task.work.as_ref().map(serde_json::to_string).transpose()?;
    let stop = task.stop.as_ref().map(serde_json::to_string).transpose()?;
    db.execute(
        "UPDATE task SET state = ?2, reason = ?3, work = ?4, pull_request = ?5, updated_ms = ?6, \
         stop = ?7 WHERE id = ?1",
        params![
            task.id,
            task.state.name(),
            redact(&task.reason),
            work,
            task.pull_request,
            unix_ms() as i64,
            stop
        ],
    )?;
    Ok(())
}

/// Reads a column that holds JSON.
fn json<T: serde::de::DeserializeOwned>(at: usize, text: &str) -> rusqlite::Result<T> {
    serde_json::from_str(text).map_err(|error| broken(at, error))
}

fn broken(
    at: usize,
    error: impl Into<Box<dyn std::error::Error + Send + Sync>>,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(at, rusqlite::types::Type::Text, error.into())
}

fn read_task(row: &Row) -> rusqlite::Result<Task> {
    let state: String = row.get(6)?;
    let state = State::ALL.into_iter().find(|known| known.name() == state);
    let work: Option<String> = row.get(8)?;
    Ok(Task {
        id: row.get(0)?,
        text: row.get(1)?,
        labels: json(2, &row.get::<_, String>(2)?)?,
        depth: serde_json::from_value(serde_json::Value::String(row.get(3)?))
            .map_err(|error| broken(3, error))?,
        routed_by: row.get(4)?,
        accept_flagged: row.get(5)?,
        state: state.ok_or_else(|| broken(6, "an unknown state"))?,
        reason: row.get(7)?,
        work: work.map(|work| json(8, &work)).transpose()?,
        pull_request: row.get(9)?,
        created_ms: row.get::<_, i64>(10)? as u64,
        updated_ms: row.get::<_, i64>(11)? as u64,
        stop: row
            .get::<_, Option<String>>(12)?
            .map(|stop| json(12, &stop))
            .transpose()?,
    })
}

fn read_reply(row: &Row) -> rusqlite::Result<Reply> {
    let kind: String = row.get(2)?;
    let answer = match kind.as_str() {
        "approve" => Answer::Approve,
        "reply" => Answer::Reply(row.get(3)?),
        _ => return Err(broken(2, "an unknown kind of reply")),
    };
    Ok(Reply {
        id: row.get(0)?,
        task: row.get(1)?,
        answer,
        created_ms: row.get::<_, i64>(4)? as u64,
        run: row.get(5)?,
    })
}

fn read_run(row: &Row) -> rusqlite::Result<Run> {
    Ok(Run {
        id: row.get(0)?,
        task: row.get(1)?,
        status: row.get(2)?,
        reason: row.get(3)?,
        cost_usd: row.get(4)?,
        started_ms: row.get::<_, i64>(5)? as u64,
        ended_ms: row.get::<_, Option<i64>>(6)?.map(|ms| ms as u64),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git;
    use crate::testing::{Repo, fake_secret, repo_with};

    fn store() -> (Repo, Store) {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let store = Store::open(repo.path()).unwrap();
        (repo, store)
    }

    fn add(store: &Store, text: &str) -> Task {
        let new = NewTask {
            text,
            labels: &["docs".to_string()],
            depth: Depth::Quick,
            routed_by: "default",
            accept_flagged: false,
            backlog: false,
        };
        store.add(&new).unwrap()
    }

    fn work() -> Work {
        Work {
            branch: "gaia/a".to_string(),
            worktree: "/w".to_string(),
            commit: "abc".to_string(),
            title: "A".to_string(),
            body: "B".to_string(),
        }
    }

    #[test]
    fn a_card_is_kept_as_it_was_written_and_the_repository_stays_clean() {
        let (repo, store) = store();
        let task = add(&store, "Fix it\nwith care");
        assert_eq!((task.id, task.state), (1, State::Ready));
        assert_eq!(task.title(), "Fix it");
        assert_eq!(task.labels, ["docs"]);
        assert_eq!(task.depth, Depth::Quick);
        let again = Store::open(repo.path()).unwrap();
        assert_eq!(again.list().unwrap(), [task]);
        assert!(!git::is_dirty(repo.path()).unwrap());
        assert!(store.get(9).unwrap_err().to_string().contains("no card #9"));
    }

    #[test]
    fn a_card_is_claimed_once_and_each_run_has_a_name_of_its_own() {
        let (repo, mut store) = store();
        add(&store, "Same");
        add(&store, "Same");
        let mut other = Store::open(repo.path()).unwrap();
        let (first, first_run) = store.claim(1).unwrap().unwrap();
        let (second, second_run) = other.claim(2).unwrap().unwrap();
        assert_eq!((first.id, second.id), (1, 2));
        assert_ne!(first_run.unwrap(), second_run.unwrap());
        assert!(store.claim(1).unwrap().is_none());
        assert_eq!(store.in_state(State::Running).unwrap().len(), 2);
    }

    #[test]
    fn a_run_keeps_how_it_ended_without_secrets() {
        let (_repo, mut store) = store();
        add(&store, "Fix it");
        let (_, run) = store.claim(1).unwrap().unwrap();
        assert_eq!(store.runs(1).unwrap()[0].ended_ms, None);
        let secret = fake_secret("ghp_", 36);
        let reason = format!("it printed {secret}");
        store
            .end_run(&run.unwrap(), "checks_failed", &reason, 0.25)
            .unwrap();
        let run = &store.runs(1).unwrap()[0];
        assert_eq!((run.status.as_str(), run.cost_usd), ("checks_failed", 0.25));
        assert!(run.ended_ms.is_some());
        assert!(!run.reason.contains(&secret), "{}", run.reason);
    }

    #[test]
    fn a_card_that_passed_is_only_published_again_and_a_rejected_one_starts_over() {
        let (_repo, mut store) = store();
        add(&store, "Fix it");
        let (mut task, _) = store.claim(1).unwrap().unwrap();
        assert!(store.retry(1).unwrap_err().to_string().contains("running"));

        task.state = State::Failed;
        task.reason = "no network".to_string();
        task.work = Some(work());
        store.save(&task).unwrap();
        assert_eq!(store.retry(1).unwrap().work, Some(work()));
        let (mut task, run) = store.claim(1).unwrap().unwrap();
        assert_eq!((run, task.reason.as_str()), (None, ""));

        task.state = State::Rejected;
        task.pull_request = Some("https://example.com/1".to_string());
        store.save(&task).unwrap();
        let task = store.retry(1).unwrap();
        assert_eq!((task.work, task.pull_request), (None, None));
        assert!(store.claim(1).unwrap().unwrap().1.is_some());
    }

    #[test]
    fn a_card_at_work_cannot_be_removed() {
        let (_repo, mut store) = store();
        add(&store, "One");
        add(&store, "Two");
        store.claim(1).unwrap();
        assert!(store.remove(1).unwrap_err().to_string().contains("running"));
        store.remove(2).unwrap();
        assert!(store.remove(2).is_err());
        assert_eq!(store.list().unwrap().len(), 1);
    }

    #[test]
    fn a_removed_card_keeps_its_runs_and_can_be_brought_back() {
        let (_repo, mut store) = store();
        let card = add(&store, "Fix wrap");
        let (_, run) = store.claim(card.id).unwrap().unwrap();
        store
            .end_run(&run.unwrap(), "failed", "a check fails", 0.4)
            .unwrap();
        let mut failed = store.get(card.id).unwrap();
        failed.state = State::Failed;
        store.save(&failed).unwrap();

        store.remove(card.id).unwrap();

        assert!(store.list().unwrap().is_empty());
        assert!(store.get(card.id).is_err());
        assert!(store.retry(card.id).is_err(), "it is off the board");
        let removed = store.removed().unwrap();
        assert_eq!(removed.len(), 1);
        assert_eq!(store.runs(card.id).unwrap()[0].cost_usd, 0.4);

        let back = store.restore(card.id).unwrap();

        assert_eq!(back.state, State::Failed);
        assert_eq!(store.list().unwrap().len(), 1);
        assert!(store.restore(card.id).is_err(), "it is not removed");
    }

    #[test]
    fn a_removed_card_is_neither_taken_nor_released() {
        let (_repo, mut store) = store();
        let ready = add(&store, "Now");
        let held = store
            .add(&NewTask {
                text: "Later",
                labels: &[],
                depth: Depth::Quick,
                routed_by: "asked",
                accept_flagged: false,
                backlog: true,
            })
            .unwrap();
        store.remove(ready.id).unwrap();
        store.remove(held.id).unwrap();

        assert!(store.claim(ready.id).unwrap().is_none());
        assert!(store.release(held.id).is_err());
        assert!(store.in_state(State::Ready).unwrap().is_empty());

        store.restore(ready.id).unwrap();
        assert!(
            store.claim(ready.id).unwrap().is_some(),
            "back in the queue"
        );
    }

    /// The tables as version 1 made them, kept as they were so that the
    /// migration is tested against a real file of that version.
    const V1_TABLES: &str = "
        CREATE TABLE task (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            text TEXT NOT NULL,
            labels TEXT NOT NULL,
            depth TEXT NOT NULL,
            routed_by TEXT NOT NULL,
            accept_flagged INTEGER NOT NULL,
            state TEXT NOT NULL,
            reason TEXT NOT NULL DEFAULT '',
            work TEXT,
            pull_request TEXT,
            created_ms INTEGER NOT NULL,
            updated_ms INTEGER NOT NULL
        );
        CREATE TABLE run (
            id TEXT PRIMARY KEY,
            task INTEGER NOT NULL REFERENCES task(id) ON DELETE CASCADE,
            status TEXT NOT NULL DEFAULT '',
            reason TEXT NOT NULL DEFAULT '',
            cost_usd REAL NOT NULL DEFAULT 0,
            started_ms INTEGER NOT NULL,
            ended_ms INTEGER
        );
        CREATE INDEX run_of_task ON run(task);
    ";

    #[test]
    fn a_file_of_version_1_keeps_its_cards_and_runs() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let path = repo.path().join(STATE_DIR).join(FILE);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let old = Connection::open(&path).unwrap();
        old.execute_batch(V1_TABLES).unwrap();
        old.execute_batch(
            "INSERT INTO task (text, labels, depth, routed_by, accept_flagged, state, \
             pull_request, created_ms, updated_ms) VALUES \
             ('Fix wrap', '[]', 'quick', 'asked', 0, 'review', 'https://pr/1', 1, 2), \
             ('Add a flag', '[]', 'standard', 'default', 0, 'failed', NULL, 3, 4); \
             INSERT INTO run (id, task, status, cost_usd, started_ms, ended_ms) \
             VALUES ('r1', 1, 'passed', 0.5, 10, 20);",
        )
        .unwrap();
        old.pragma_update(None, "user_version", 1).unwrap();
        drop(old);

        let store = Store::open(repo.path()).unwrap();

        let tasks = store.list().unwrap();
        let states: Vec<State> = tasks.iter().map(|task| task.state).collect();
        assert_eq!(states, [State::Review, State::Failed]);
        assert_eq!(tasks[0].pull_request.as_deref(), Some("https://pr/1"));
        assert_eq!(store.runs(1).unwrap()[0].cost_usd, 0.5);
        let version: i64 = store
            .db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, VERSION);
    }

    #[test]
    fn a_file_of_version_2_keeps_its_cards_and_can_remove_them() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let path = repo.path().join(STATE_DIR).join(FILE);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let old = Connection::open(&path).unwrap();
        // Version 2 had the tables of version 1.
        old.execute_batch(V1_TABLES).unwrap();
        old.execute_batch(
            "INSERT INTO task (text, labels, depth, routed_by, accept_flagged, state, \
             created_ms, updated_ms) VALUES \
             ('Later', '[]', 'quick', 'asked', 0, 'backlog', 1, 2);",
        )
        .unwrap();
        old.pragma_update(None, "user_version", 2).unwrap();
        drop(old);

        let store = Store::open(repo.path()).unwrap();

        assert_eq!(store.list().unwrap()[0].state, State::Backlog);
        store.remove(1).unwrap();
        assert!(store.list().unwrap().is_empty());
        assert_eq!(store.removed().unwrap().len(), 1);
    }

    #[test]
    fn a_card_in_the_backlog_waits_until_it_is_released() {
        let (_repo, mut store) = store();
        let held = store
            .add(&NewTask {
                text: "Later",
                labels: &[],
                depth: Depth::Quick,
                routed_by: "asked",
                accept_flagged: false,
                backlog: true,
            })
            .unwrap();
        assert_eq!(held.state, State::Backlog);
        assert!(
            store.claim(held.id).unwrap().is_none(),
            "no worker takes it"
        );

        let released = store.release(held.id).unwrap();

        assert_eq!(released.state, State::Ready);
        assert!(store.claim(held.id).unwrap().is_some());
    }

    #[test]
    fn only_a_card_in_the_backlog_can_be_released() {
        let (_repo, store) = store();
        let ready = add(&store, "Now");
        let error = store.release(ready.id).err().unwrap();
        assert!(format!("{error:#}").contains("is ready"), "{error:#}");
    }

    #[test]
    fn a_card_held_back_leaves_the_queue_until_it_is_released_again() {
        let (_repo, mut store) = store();
        let ready = add(&store, "Not yet");

        let held = store.hold(ready.id).unwrap();

        assert_eq!(held.state, State::Backlog);
        assert!(store.claim(ready.id).unwrap().is_none(), "a worker took it");
        store.release(ready.id).unwrap();
        assert!(store.claim(ready.id).unwrap().is_some());
    }

    #[test]
    fn only_a_card_that_waits_in_the_queue_can_be_held_back() {
        let (_repo, mut store) = store();
        let taken = add(&store, "Taken");
        store.claim(taken.id).unwrap().unwrap();
        let error = store.hold(taken.id).err().unwrap();
        assert!(format!("{error:#}").contains("is running"), "{error:#}");
        assert_eq!(store.get(taken.id).unwrap().state, State::Running);

        let removed = add(&store, "Removed");
        store.remove(removed.id).unwrap();
        assert!(store.hold(removed.id).is_err());
    }

    #[test]
    fn a_card_in_the_backlog_can_be_removed() {
        let (_repo, store) = store();
        let held = store
            .add(&NewTask {
                text: "Never mind",
                labels: &[],
                depth: Depth::Quick,
                routed_by: "asked",
                accept_flagged: false,
                backlog: true,
            })
            .unwrap();
        store.remove(held.id).unwrap();
        assert!(store.list().unwrap().is_empty());
    }

    fn stopped(store: &Store, text: &str, state: State, status: &str) -> Task {
        let mut task = add(store, text);
        task.state = state;
        task.reason = status.to_string();
        task.stop = Some(crate::testing::stop(status, Some(Phase::Develop)));
        store.save(&task).unwrap();
        store.get(task.id).unwrap()
    }

    #[test]
    fn a_spec_that_waits_is_approved_and_goes_back_to_the_queue_with_its_stop() {
        let (_repo, mut store) = store();
        let card = stopped(&store, "Deep one", State::Waiting, "waiting");
        assert!(card.takes_reply());

        let task = store.answer(card.id, &Answer::Approve).unwrap();

        assert_eq!(task.state, State::Ready);
        assert!(task.stop.is_some(), "it goes on from there");
        let replies = store.replies(card.id).unwrap();
        assert_eq!(replies.len(), 1);
        assert_eq!(
            (&replies[0].answer, &replies[0].run),
            (&Answer::Approve, &None)
        );
        let error = store.answer(card.id, &Answer::Approve).err().unwrap();
        assert!(format!("{error:#}").contains("is ready"), "{error:#}");
    }

    #[test]
    fn a_reply_goes_to_the_run_that_takes_the_card() {
        let (_repo, mut store) = store();
        let card = stopped(&store, "Fix it", State::Failed, "checks_failed");

        store
            .answer(
                card.id,
                &Answer::Reply("  Use the other parser. ".to_string()),
            )
            .unwrap();
        let (_, run) = store.claim(card.id).unwrap().unwrap();

        let replies = store.replies(card.id).unwrap();
        assert_eq!(
            replies[0].answer,
            Answer::Reply("Use the other parser.".to_string())
        );
        assert_eq!(replies[0].run, run);
    }

    #[test]
    fn only_a_card_with_somewhere_to_go_on_from_takes_a_reply() {
        let (_repo, mut store) = store();
        let reply = Answer::Reply("try again".to_string());
        let fresh = add(&store, "Never ran");
        assert!(store.answer(fresh.id, &reply).is_err());
        let broken = stopped(&store, "Not logged in", State::Failed, "agent_error");
        let error = store.answer(broken.id, &reply).err().unwrap();
        assert!(format!("{error:#}").contains("from the start"), "{error:#}");
        let waiting = stopped(&store, "Deep", State::Waiting, "waiting");
        assert!(
            store
                .answer(waiting.id, &Answer::Reply(" ".to_string()))
                .is_err()
        );
        assert!(store.replies(fresh.id).unwrap().is_empty());
    }

    #[test]
    fn a_pull_request_that_has_to_change_keeps_its_address() {
        let (_repo, mut store) = store();
        let mut card = stopped(&store, "Fix wrap", State::Review, "passed");
        card.work = Some(work());
        card.pull_request = Some("https://example.com/1".to_string());
        store.save(&card).unwrap();

        let task = store
            .answer(card.id, &Answer::Reply("Name it wrap_at.".to_string()))
            .unwrap();

        assert_eq!(task.pull_request.as_deref(), Some("https://example.com/1"));
        assert_eq!(task.work, None, "it runs again");
        assert!(store.claim(card.id).unwrap().unwrap().1.is_some());
    }

    #[test]
    fn a_card_that_goes_on_is_taken_before_those_that_never_started() {
        let (_repo, mut store) = store();
        add(&store, "First in");
        let card = stopped(&store, "Deep", State::Waiting, "waiting");
        store.answer(card.id, &Answer::Approve).unwrap();
        let order: Vec<i64> = store.queue().unwrap().iter().map(|task| task.id).collect();
        assert_eq!(order, [card.id, 1]);
    }

    #[test]
    fn a_card_tried_from_the_start_forgets_where_it_stopped() {
        let (_repo, mut store) = store();
        let card = stopped(&store, "Fix it", State::Failed, "checks_failed");
        assert!(store.retry(card.id).unwrap().stop.is_none());
        assert!(store.get(card.id).unwrap().stop.is_none());
    }

    #[test]
    fn a_file_of_version_3_keeps_its_cards_and_takes_replies() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let path = repo.path().join(STATE_DIR).join(FILE);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let old = Connection::open(&path).unwrap();
        old.execute_batch(V1_TABLES).unwrap();
        old.execute_batch(
            "ALTER TABLE task ADD COLUMN removed_ms INTEGER; \
             INSERT INTO task (text, labels, depth, routed_by, accept_flagged, state, reason, \
             created_ms, updated_ms) VALUES \
             ('Fix wrap', '[]', 'quick', 'asked', 0, 'failed', 'checks_failed', 1, 2);",
        )
        .unwrap();
        old.pragma_update(None, "user_version", 3).unwrap();
        drop(old);

        let mut store = Store::open(repo.path()).unwrap();

        let task = store.get(1).unwrap();
        assert_eq!((task.state, &task.stop), (State::Failed, &None));
        assert!(
            !task.takes_reply(),
            "nobody knows where it would go on from"
        );
        assert!(store.answer(1, &Answer::Reply("go".to_string())).is_err());
        assert_eq!(store.retry(1).unwrap().state, State::Ready);
        let mut card = add(&store, "New");
        card.state = State::Waiting;
        card.stop = Some(crate::testing::stop("waiting", Some(Phase::Architect)));
        store.save(&card).unwrap();
        store.answer(card.id, &Answer::Approve).unwrap();
        assert_eq!(store.replies(card.id).unwrap().len(), 1);
    }

    #[test]
    fn a_file_from_another_version_is_left_alone() {
        let (repo, store) = store();
        store.db.pragma_update(None, "user_version", 99).unwrap();
        let error = Store::open(repo.path()).err().unwrap();
        assert!(
            format!("{error:#}").contains("another version"),
            "{error:#}"
        );
    }
}
