//! What the panel shows: each card of a repository in its column, with the
//! picks of its band, read from the store and from the log of its last run.
//!
//! A pick is one phase of the card's plan. Its state is what the log proves,
//! never more: a phase that left no trace yet is still to do.

use std::path::Path;

use anyhow::Result;
use serde::Serialize;
use serde_json::Value;

use crate::config::Config;
use crate::factory::{Ledger, Settings};
use crate::phase;
use crate::runlog;
use crate::store::{Run, State, Store, Task};

/// The columns of the board, in their order on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Column {
    Backlog,
    Queue,
    NeedsYou,
    Running,
    Review,
    Done,
}

impl Column {
    pub fn of(state: State) -> Self {
        match state {
            State::Backlog => Column::Backlog,
            State::Ready => Column::Queue,
            State::Failed => Column::NeedsYou,
            State::Running => Column::Running,
            State::Review => Column::Review,
            State::Done | State::Rejected => Column::Done,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PickState {
    Todo,
    Done,
    /// Done once, then sent back by a later phase; to be done again.
    Undone,
    /// Where a card stopped without passing.
    Broken,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pick {
    /// The phase's name in the log, such as `develop` or `check_verify`.
    pub phase: String,
    pub state: PickState,
    /// Whether a debug session worked inside it after it last ran.
    pub debugged: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub id: i64,
    pub title: String,
    /// The text after its first line.
    pub description: String,
    pub depth: &'static str,
    pub column: Column,
    pub state: &'static str,
    pub reason: String,
    pub pull_request: Option<String>,
    pub picks: Vec<Pick>,
    /// What its last run cost, so far when it is running.
    pub cost_usd: f64,
    /// How long its last run took; `None` while it runs or before it ran.
    pub secs: Option<u64>,
    pub updated_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Board {
    /// The name of the repository's folder.
    pub project: String,
    /// Spent in the last 24 hours on this machine, over every repository.
    pub spent_usd: f64,
    pub ceiling_usd: f64,
    /// In the order each column shows them.
    pub cards: Vec<Card>,
}

/// Reads the board of the repository at `root`. `home` holds the ledger and
/// the daily ceiling.
pub fn read(root: &Path, home: &Path, config: &Config, store: &Store) -> Result<Board> {
    let mut cards = Vec::new();
    for task in store.list()? {
        let runs = store.runs(task.id)?;
        cards.push(card(root, config, &task, runs.last())?);
    }
    sort(&mut cards);
    let project = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Board {
        project,
        spent_usd: Ledger::open(home)?.last_day_usd()?,
        ceiling_usd: Settings::load(home)?.max_daily_usd,
        cards,
    })
}

/// The queue shows the next card to run on top, as the worker takes the
/// oldest first. Every other column shows the last card to arrive on top.
fn sort(cards: &mut [Card]) {
    cards.sort_by(|a, b| {
        let within = match a.column {
            Column::Queue => a.id.cmp(&b.id),
            _ => b.updated_ms.cmp(&a.updated_ms).then(b.id.cmp(&a.id)),
        };
        a.column.cmp(&b.column).then(within)
    });
}

fn card(root: &Path, config: &Config, task: &Task, run: Option<&Run>) -> Result<Card> {
    let events = match run {
        Some(run) => events(&runlog::path_of(root, &run.id)),
        None => Vec::new(),
    };
    let plan = match planned(&events) {
        Some(plan) => plan,
        None => phase::plan(task.depth, config, root)
            .iter()
            .map(|phase| phase.name().to_string())
            .collect(),
    };
    let passed = run.is_some_and(|run| run.status == "passed")
        || matches!(task.state, State::Review | State::Done | State::Rejected);
    let picks = if passed {
        plan.iter()
            .map(|name| pick(name, PickState::Done))
            .collect()
    } else {
        picks(&plan, &attempts(&events), task.state == State::Failed)
    };
    let (cost_usd, secs) = match run {
        Some(run) => match run.ended_ms {
            Some(ended) => (
                run.cost_usd,
                Some(ended.saturating_sub(run.started_ms) / 1000),
            ),
            None => {
                let log = runlog::path_of(root, &run.id);
                (runlog::cost_so_far(&log).unwrap_or(0.0), None)
            }
        },
        None => (0.0, None),
    };
    let description = match task.text.split_once('\n') {
        Some((_, rest)) => rest.trim().to_string(),
        None => String::new(),
    };
    Ok(Card {
        id: task.id,
        title: task.title().trim().to_string(),
        description,
        depth: task.depth.name(),
        column: Column::of(task.state),
        state: task.state.name(),
        reason: task.reason.clone(),
        pull_request: task.pull_request.clone(),
        picks,
        cost_usd,
        secs,
        updated_ms: task.updated_ms,
    })
}

/// The events of a log. A log that is missing or cut short gives what it has:
/// the board shows less, and says nothing it did not read.
fn events(log: &Path) -> Vec<Value> {
    let Ok(text) = std::fs::read_to_string(log) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect()
}

fn planned(events: &[Value]) -> Option<Vec<String>> {
    let start = events.iter().find(|event| event["event"] == "run_start")?;
    let phases = start["phases"].as_array()?;
    Some(
        phases
            .iter()
            .filter_map(|phase| phase.as_str().map(str::to_string))
            .collect(),
    )
}

struct Attempt {
    phase: String,
    committed: bool,
}

fn attempts(events: &[Value]) -> Vec<Attempt> {
    events
        .iter()
        .filter(|event| event["event"] == "attempt")
        .filter_map(|event| {
            Some(Attempt {
                phase: event["phase"].as_str()?.to_string(),
                committed: event["commit"].is_string(),
            })
        })
        .collect()
}

fn pick(phase: &str, state: PickState) -> Pick {
    Pick {
        phase: phase.to_string(),
        state,
        debugged: false,
    }
}

/// The picks of a card that has not passed. A phase is done when it ended in
/// a commit or a later phase ran after it. When a later phase sends the card
/// back, what it had reached is undone until it runs again. A failed card breaks at the
/// first phase that is not done.
fn picks(plan: &[String], attempts: &[Attempt], failed: bool) -> Vec<Pick> {
    let mut picks: Vec<Pick> = plan
        .iter()
        .map(|name| pick(name, PickState::Todo))
        .collect();
    let mut current: Option<(usize, bool)> = None;
    let mut furthest: Option<usize> = None;
    for attempt in attempts {
        match plan.iter().position(|name| *name == attempt.phase) {
            Some(index) => {
                current = Some((index, attempt.committed));
                furthest = furthest.max(Some(index));
                picks[index].debugged = false;
            }
            None if attempt.phase == "debug" => {
                if let Some((index, _)) = current {
                    picks[index].debugged = true;
                }
            }
            None => {}
        }
    }
    let Some((index, committed)) = current else {
        if failed && let Some(first) = picks.first_mut() {
            first.state = PickState::Broken;
        }
        return picks;
    };
    let done = if committed { index + 1 } else { index };
    for pick in &mut picks[..done] {
        pick.state = PickState::Done;
    }
    if let Some(furthest) = furthest
        && furthest > index
    {
        for pick in picks.iter_mut().take(furthest + 1).skip(done) {
            pick.state = PickState::Undone;
        }
    }
    if failed && let Some(stopped) = picks.get_mut(done) {
        stopped.state = PickState::Broken;
    }
    picks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Depth;
    use crate::runlog::RunLog;
    use crate::store::NewTask;
    use serde_json::json;

    const QUICK: [&str; 3] = ["develop", "check_verify", "document"];

    fn plan(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn tried(phase: &str, committed: bool) -> Attempt {
        Attempt {
            phase: phase.to_string(),
            committed,
        }
    }

    fn states(picks: &[Pick]) -> Vec<PickState> {
        picks.iter().map(|pick| pick.state).collect()
    }

    #[test]
    fn each_state_of_the_store_has_one_column() {
        assert_eq!(Column::of(State::Backlog), Column::Backlog);
        assert_eq!(Column::of(State::Ready), Column::Queue);
        assert_eq!(Column::of(State::Failed), Column::NeedsYou);
        assert_eq!(Column::of(State::Running), Column::Running);
        assert_eq!(Column::of(State::Review), Column::Review);
        assert_eq!(Column::of(State::Done), Column::Done);
        assert_eq!(Column::of(State::Rejected), Column::Done);
    }

    #[test]
    fn a_card_that_never_ran_has_every_pick_to_do() {
        let picks = picks(&plan(&QUICK), &[], false);
        assert_eq!(states(&picks), [PickState::Todo; 3]);
    }

    #[test]
    fn a_phase_is_done_when_it_committed_or_a_later_one_ran() {
        // Verify changes no file, so it never commits.
        let attempts = [
            tried("develop", true),
            tried("check_verify", false),
            tried("document", false),
        ];
        let picks = picks(&plan(&QUICK), &attempts, false);
        use PickState::*;
        assert_eq!(states(&picks), [Done, Done, Todo]);
    }

    #[test]
    fn a_failed_card_breaks_where_it_stopped() {
        let attempts = [tried("develop", false), tried("debug", false)];
        let picks = picks(&plan(&QUICK), &attempts, true);
        use PickState::*;
        assert_eq!(states(&picks), [Broken, Todo, Todo]);
        assert!(picks[0].debugged);
    }

    #[test]
    fn a_card_that_failed_before_its_first_phase_breaks_at_the_start() {
        let picks = picks(&plan(&QUICK), &[], true);
        use PickState::*;
        assert_eq!(states(&picks), [Broken, Todo, Todo]);
    }

    #[test]
    fn what_a_reviewer_sent_back_is_undone_until_it_runs_again() {
        let plan = plan(&["develop", "check_verify", "check_review", "document"]);
        let attempts = [
            tried("develop", true),
            tried("check_verify", false),
            tried("check_review", false),
            tried("develop", false),
        ];
        let picks = picks(&plan, &attempts, false);
        use PickState::*;
        assert_eq!(states(&picks), [Undone, Undone, Undone, Todo]);
    }

    #[test]
    fn a_debug_session_marks_the_phase_it_worked_in() {
        let attempts = [
            tried("develop", false),
            tried("debug", true),
            tried("develop", true),
        ];
        let picks = picks(&plan(&QUICK), &attempts, false);
        assert!(!picks[0].debugged, "develop ran again after the fix");
        assert_eq!(picks[0].state, PickState::Done);
    }

    #[test]
    fn the_queue_shows_the_oldest_first_and_the_rest_the_latest_first() {
        let card = |id, column, updated_ms| Card {
            id,
            title: String::new(),
            description: String::new(),
            depth: "quick",
            column,
            state: "",
            reason: String::new(),
            pull_request: None,
            picks: Vec::new(),
            cost_usd: 0.0,
            secs: None,
            updated_ms,
        };
        let mut cards = vec![
            card(1, Column::Queue, 30),
            card(2, Column::Queue, 10),
            card(3, Column::Review, 10),
            card(4, Column::Review, 20),
            card(5, Column::Done, 99),
        ];
        sort(&mut cards);
        let ids: Vec<i64> = cards.iter().map(|card| card.id).collect();
        assert_eq!(
            ids,
            [1, 2, 4, 3, 5],
            "columns stay in their order, whatever the times"
        );
        let queue: Vec<i64> = cards
            .iter()
            .filter(|card| card.column == Column::Queue)
            .map(|card| card.id)
            .collect();
        let review: Vec<i64> = cards
            .iter()
            .filter(|card| card.column == Column::Review)
            .map(|card| card.id)
            .collect();
        assert_eq!(queue, [1, 2]);
        assert_eq!(review, [4, 3]);
    }

    #[test]
    fn the_board_reads_the_cards_and_the_log_of_their_last_run() {
        let repo = crate::testing::repo_with(&[("AGENTS.md", "rules")]);
        let home = tempfile::tempdir().unwrap();
        let config = Config::parse("checks = [\"true\"]").unwrap();
        let mut store = Store::open(repo.path()).unwrap();
        let new = |text| NewTask {
            text,
            labels: &[],
            depth: Depth::Quick,
            routed_by: "asked",
            accept_flagged: false,
            backlog: false,
        };
        store.add(&new("Fix wrap\nIt counts bytes.")).unwrap();
        store.add(&new("Add a flag")).unwrap();
        let (_, run) = store.claim(1).unwrap().unwrap();
        let run = run.unwrap();
        let mut log = RunLog::create(repo.path(), &run).unwrap();
        log.write("run_start", json!({"phases": QUICK})).unwrap();
        log.write(
            "attempt",
            json!({"phase": "develop", "commit": "abc", "agent": {"cost_usd": 0.25}}),
        )
        .unwrap();

        let board = read(repo.path(), home.path(), &config, &store).unwrap();

        assert_eq!(board.ceiling_usd, 20.0);
        let running = board.cards.iter().find(|card| card.id == 1).unwrap();
        assert_eq!(running.title, "Fix wrap");
        assert_eq!(running.description, "It counts bytes.");
        assert_eq!(running.column, Column::Running);
        assert_eq!(states(&running.picks)[0], PickState::Done);
        assert_eq!(running.cost_usd, 0.25);
        assert_eq!(running.secs, None);
        let queued = board.cards.iter().find(|card| card.id == 2).unwrap();
        assert_eq!(queued.column, Column::Queue);
        assert_eq!(
            queued.picks.len(),
            3,
            "a repository with rules needs no audit"
        );
    }
}
