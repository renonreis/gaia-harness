//! What the panel shows: each card of a repository in its column, with the
//! picks of its band, read from the store and from the log of its last run.
//!
//! A pick is one phase of the card's plan. Its state is what the log proves,
//! never more: a phase that left no trace yet is still to do.

use std::path::Path;

use anyhow::Result;
use serde::Serialize;
use serde_json::Value;

use crate::config::{Ceilings, Config, Models};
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
            State::Failed | State::Waiting => Column::NeedsYou,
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
    /// An agent is at work on it now.
    Working,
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
    /// The phase an agent is at work on now, as the log names it; `debug`
    /// when it is fixing what failed. `None` between calls and when the
    /// card is not running.
    pub working: Option<String>,
    /// What its last run cost, so far when it is running.
    pub cost_usd: f64,
    /// How long its last run took; `None` while it runs or before it ran.
    pub secs: Option<u64>,
    pub updated_ms: u64,
    /// The calls of its last run, in order.
    pub steps: Vec<Step>,
    /// How its last run ended, as the run log names it: `passed`,
    /// `checks_failed` and so on. `None` while it runs or before it ran.
    pub status: Option<String>,
    /// The attempts its last run may take: the configured ones, plus one for
    /// each round a reviewer asked for.
    pub max_attempts: u32,
    /// Whether it holds work that passed, so that a retry only publishes it
    /// and does not start over.
    pub has_work: bool,
    /// When its last run started.
    pub started_ms: Option<u64>,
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
    pub limits: Limits,
}

/// What the configuration promises a card: what the drawer says it may take.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Limits {
    pub max_attempts: u32,
    /// How long one call of the agent may take.
    pub timeout_minutes: u32,
    /// The rounds a reviewer may ask for.
    pub review_rounds: u32,
    /// What one card may cost, by depth.
    pub ceilings: Ceilings,
    /// The model of each phase, by the phase's name in the log.
    pub models: Models,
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
        limits: Limits {
            max_attempts: config.max_attempts,
            timeout_minutes: config.agent.timeout_minutes,
            review_rounds: config.review.max_rounds,
            ceilings: config.budget.max_cost_usd,
            models: config.routing.models.clone(),
        },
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
    let steps = steps(&events);
    let running = task.state == State::Running && !passed;
    let picks = if passed {
        plan.iter()
            .map(|name| pick(name, PickState::Done))
            .collect()
    } else {
        picks(&plan, &steps, task.state == State::Failed, running)
    };
    let rounds = steps
        .windows(2)
        .filter(|pair| pair[0].phase == "check_review" && pair[1].phase == "debug")
        .count() as u32;
    let working = match steps.last() {
        Some(step) if running && step.open => Some(step.phase.clone()),
        _ => None,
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
        working,
        cost_usd,
        secs,
        updated_ms: task.updated_ms,
        status: run
            .map(|run| run.status.clone())
            .filter(|status| !status.is_empty()),
        max_attempts: config.max_attempts + rounds,
        has_work: task.work.is_some(),
        started_ms: run.map(|run| run.started_ms),
        steps,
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

/// One call of the agent: open from its `call_start` until its `attempt`
/// is written.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Step {
    /// The phase's name in the log; `debug` for a fix.
    pub phase: String,
    /// The attempt of the card it belongs to, counted from 1.
    pub attempt: u32,
    /// How long the agent took; `None` while it works.
    pub secs: Option<u64>,
    pub cost_usd: f64,
    /// Whether Gaia committed what it left.
    pub committed: bool,
    /// Whether a check failed on what it left.
    pub checks_failed: bool,
    /// What a verify or a review concluded, in lower case.
    pub verdict: Option<String>,
    /// The agent is still at work on it.
    pub open: bool,
    /// When the call started.
    pub started_ms: Option<u64>,
}

fn steps(events: &[Value]) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    for event in events {
        let Some(phase) = event["phase"].as_str() else {
            continue;
        };
        let attempt = event["attempt"].as_u64().unwrap_or(0) as u32;
        if event["event"] == "call_start" {
            steps.push(Step {
                phase: phase.to_string(),
                attempt,
                open: true,
                started_ms: event["ts_ms"].as_u64(),
                ..Step::default()
            });
        } else if event["event"] == "attempt" {
            let agent = &event["agent"];
            let secs = match (agent["started_ms"].as_u64(), agent["ended_ms"].as_u64()) {
                (Some(started), Some(ended)) => Some(ended.saturating_sub(started) / 1000),
                _ => None,
            };
            let checks = event["checks"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            let judges = matches!(phase, "check_verify" | "check_review");
            let ended = Step {
                phase: phase.to_string(),
                attempt,
                secs,
                cost_usd: agent["cost_usd"].as_f64().unwrap_or(0.0),
                committed: event["commit"].is_string(),
                checks_failed: checks.iter().any(|check| check["passed"] == false),
                verdict: agent["message"]
                    .as_str()
                    .filter(|_| judges)
                    .and_then(phase::verdict),
                open: false,
                started_ms: agent["started_ms"].as_u64(),
            };
            match steps.last_mut() {
                Some(last) if last.open && last.phase == phase => *last = ended,
                // A log written before calls said when they start.
                _ => steps.push(ended),
            }
        }
    }
    steps
}

fn pick(phase: &str, state: PickState) -> Pick {
    Pick {
        phase: phase.to_string(),
        state,
        debugged: false,
    }
}

/// The picks of a card that has not passed. A phase is done when it ended in
/// a commit or a later phase started after it. When a later phase sends the
/// card back, what it had reached is undone until it runs again. A failed
/// card breaks at the first phase that is not done. On a running card, the
/// pick of the call that is open is at work; a debug call works inside the
/// pick it fixes.
fn picks(plan: &[String], steps: &[Step], failed: bool, running: bool) -> Vec<Pick> {
    let mut picks: Vec<Pick> = plan
        .iter()
        .map(|name| pick(name, PickState::Todo))
        .collect();
    let mut current: Option<(usize, bool)> = None;
    let mut furthest: Option<usize> = None;
    for step in steps {
        match plan.iter().position(|name| *name == step.phase) {
            Some(index) => {
                current = Some((index, step.committed));
                furthest = furthest.max(Some(index));
                picks[index].debugged = false;
            }
            None if step.phase == "debug" => {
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
    let open = steps.last().filter(|step| step.open);
    let known = |phase: &str| phase == "debug" || plan.iter().any(|name| name == phase);
    if running && open.is_some_and(|step| known(&step.phase)) {
        picks[index].state = PickState::Working;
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

    fn tried(phase: &str, committed: bool) -> Step {
        Step {
            phase: phase.to_string(),
            committed,
            ..Step::default()
        }
    }

    fn started(phase: &str) -> Step {
        Step {
            phase: phase.to_string(),
            open: true,
            ..Step::default()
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
        let picks = picks(&plan(&QUICK), &[], false, false);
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
        let picks = picks(&plan(&QUICK), &attempts, false, false);
        use PickState::*;
        assert_eq!(states(&picks), [Done, Done, Todo]);
    }

    #[test]
    fn a_failed_card_breaks_where_it_stopped() {
        let attempts = [tried("develop", false), tried("debug", false)];
        let picks = picks(&plan(&QUICK), &attempts, true, false);
        use PickState::*;
        assert_eq!(states(&picks), [Broken, Todo, Todo]);
        assert!(picks[0].debugged);
    }

    #[test]
    fn a_card_that_failed_before_its_first_phase_breaks_at_the_start() {
        let picks = picks(&plan(&QUICK), &[], true, false);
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
        let picks = picks(&plan, &attempts, false, false);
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
        let picks = picks(&plan(&QUICK), &attempts, false, false);
        assert!(!picks[0].debugged, "develop ran again after the fix");
        assert_eq!(picks[0].state, PickState::Done);
    }

    #[test]
    fn the_pick_of_the_call_that_is_open_is_at_work() {
        let steps = [tried("develop", true), started("check_verify")];
        let picks = picks(&plan(&QUICK), &steps, false, true);
        use PickState::*;
        assert_eq!(states(&picks), [Done, Working, Todo]);
    }

    #[test]
    fn a_phase_that_changed_nothing_is_done_once_the_next_one_starts() {
        let steps = [
            tried("develop", true),
            tried("check_verify", false),
            started("document"),
        ];
        let picks = picks(&plan(&QUICK), &steps, false, true);
        use PickState::*;
        assert_eq!(states(&picks), [Done, Done, Working]);
    }

    #[test]
    fn a_debug_call_works_inside_the_pick_it_fixes() {
        let steps = [tried("develop", false), started("debug")];
        let picks = picks(&plan(&QUICK), &steps, false, true);
        assert_eq!(picks[0].state, PickState::Working);
        assert!(picks[0].debugged);
    }

    #[test]
    fn nothing_is_at_work_between_calls_or_on_a_card_that_stopped() {
        let between = [tried("develop", true)];
        let picks_between = picks(&plan(&QUICK), &between, false, true);
        assert!(!states(&picks_between).contains(&PickState::Working));
        let cut = [started("develop")];
        let stopped = picks(&plan(&QUICK), &cut, true, false);
        assert_eq!(states(&stopped)[0], PickState::Broken);
    }

    #[test]
    fn a_call_and_its_attempt_are_one_step() {
        let events = [
            json!({"event": "call_start", "phase": "develop"}),
            json!({"event": "attempt", "phase": "develop", "commit": "abc"}),
            json!({"event": "call_start", "phase": "check_verify"}),
        ];
        let steps = steps(&events);
        assert_eq!(steps.len(), 2);
        assert!(steps[0].committed && !steps[0].open);
        assert!(steps[1].open);
    }

    #[test]
    fn a_step_says_how_long_it_took_what_failed_and_what_a_judge_concluded() {
        let events = [
            json!({"event": "call_start", "phase": "develop", "attempt": 1}),
            json!({"event": "attempt", "phase": "develop", "attempt": 1,
                   "agent": {"started_ms": 1_000, "ended_ms": 62_500, "cost_usd": 0.4,
                             "message": "VERDICT: PASS"},
                   "checks": [{"passed": true}, {"passed": false}]}),
            json!({"event": "attempt", "phase": "check_review", "attempt": 2,
                   "agent": {"message": "Two problems.\n\nVERDICT: **BLOCKED**"},
                   "checks": []}),
        ];
        let steps = steps(&events);
        assert_eq!(steps[0].secs, Some(61));
        assert_eq!(steps[0].cost_usd, 0.4);
        assert!(steps[0].checks_failed && !steps[0].committed);
        assert_eq!(steps[0].verdict, None, "only a judge concludes");
        assert_eq!(steps[1].attempt, 2);
        assert_eq!(steps[1].verdict.as_deref(), Some("blocked"));
        assert!(!steps[1].checks_failed);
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
            working: None,
            cost_usd: 0.0,
            secs: None,
            updated_ms,
            steps: Vec::new(),
            status: None,
            max_attempts: 3,
            has_work: false,
            started_ms: None,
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
        log.write("call_start", json!({"phase": "check_verify"}))
            .unwrap();

        let board = read(repo.path(), home.path(), &config, &store).unwrap();

        assert_eq!(board.ceiling_usd, 20.0);
        let running = board.cards.iter().find(|card| card.id == 1).unwrap();
        assert_eq!(running.title, "Fix wrap");
        assert_eq!(running.description, "It counts bytes.");
        assert_eq!(running.column, Column::Running);
        assert_eq!(states(&running.picks)[0], PickState::Done);
        assert_eq!(running.cost_usd, 0.25);
        assert_eq!(running.working.as_deref(), Some("check_verify"));
        assert_eq!(states(&running.picks)[1], PickState::Working);
        assert_eq!(running.secs, None);
        assert_eq!(running.steps.len(), 2);
        assert!(running.steps[1].open);
        assert_eq!(running.status, None);
        assert_eq!(running.max_attempts, 3);
        assert!(
            running.steps[1].started_ms.is_some(),
            "the clock of the open call"
        );
        assert!(running.started_ms.is_some());
        assert_eq!(board.limits.timeout_minutes, 45);
        assert_eq!(board.limits.ceilings.quick, 1.0);
        let queued = board.cards.iter().find(|card| card.id == 2).unwrap();
        assert_eq!(queued.column, Column::Queue);
        assert_eq!(queued.working, None);
        assert_eq!(
            queued.picks.len(),
            3,
            "a repository with rules needs no audit"
        );
    }
}
