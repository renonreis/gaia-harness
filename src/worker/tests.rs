use super::*;
use crate::config::Depth;
use crate::git::git;
use crate::runtime::{Call, Outcome, Stop};
use crate::store::{Answer, NewTask};
use crate::testing::fake_forge::FakeForge;
use crate::testing::{Repo, outcome, remote_of, repo_with, saying, write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use tempfile::TempDir;

/// A repository with a remote, a home with a ceiling and a queue.
struct Place {
    repo: Repo,
    remote: TempDir,
    home: TempDir,
    forge: FakeForge,
    lines: Mutex<Vec<String>>,
}

impl Observer for Place {
    fn progress(&self, line: &str) {
        self.lines.lock().unwrap().push(line.to_string());
    }

    fn ended(&self, log: &Path) {
        assert!(log.is_file());
    }
}

/// An agent: `develop` is the test's, the rest goes well.
struct Agent<F>(F);

/// The spec the design of a `deep` card leaves.
const SPEC: &str = "docs/specs/0001-card.md";

impl<F: Fn(&Call) -> Result<Outcome> + Sync> AgentRuntime for Agent<F> {
    fn run(&self, call: &Call) -> Result<Outcome> {
        let first = call.prompt.lines().next().unwrap_or_default();
        match call.skill {
            // Without a skill it is asked to correct its change.
            Some("develop") | None => (self.0)(call),
            Some("check") if first == "review" => {
                let file = format!("docs/reviews/{}.md", name(call.dir));
                write(call.dir, &file, "Fine.\n");
                Ok(saying("VERDICT: Approve"))
            }
            Some("check") => Ok(saying("AC-1: met\nVERDICT: PASS")),
            Some("document") => Ok(saying(&format!("PR of {}\n\nDone.", name(call.dir)))),
            Some("architect") => {
                write(
                    call.dir,
                    SPEC,
                    "# Card\n\n**Status**: Proposed\n\n- **AC-1**: done\n",
                );
                Ok(saying("The spec is written."))
            }
            Some("audit") => {
                write(call.dir, "AGENTS.md", "Rules.\n");
                Ok(saying("Written."))
            }
            Some("test") => {
                write(call.dir, "tests.txt", "ac_1_done\n");
                Ok(saying("Pinned."))
            }
            Some("sync") => Ok(saying("Nothing to change.")),
            other => panic!("{other:?} was not expected"),
        }
    }
}

fn name(dir: &Path) -> String {
    dir.file_name().unwrap().to_string_lossy().into_owned()
}

/// Leaves a file named after the card.
fn works(call: &Call) -> Result<Outcome> {
    write(call.dir, &format!("{}.txt", name(call.dir)), "done\n");
    Ok(outcome(Stop::Completed, 0.5))
}

impl Place {
    /// With a card of `depth`, after those of `new`.
    fn with(cards: &[&str], depth: Depth) -> Self {
        let place = Self::new(&[]);
        for text in cards {
            let new = NewTask {
                text,
                labels: &[],
                depth,
                routed_by: "asked",
                accept_flagged: false,
                backlog: false,
            };
            place.store().add(&new).unwrap();
        }
        place
    }

    fn new(cards: &[&str]) -> Self {
        let config = "checks = [\"true\"]\n[agent]\nsandbox = false\n[queue]\nmax_parallel = 3\n";
        let repo = repo_with(&[("gaia.toml", config), ("a.txt", "one\n")]);
        let place = Self {
            remote: remote_of(&repo),
            repo,
            home: tempfile::tempdir().unwrap(),
            forge: FakeForge::default(),
            lines: Mutex::default(),
        };
        for text in cards {
            let new = NewTask {
                text,
                labels: &[],
                depth: Depth::Quick,
                routed_by: "default",
                accept_flagged: false,
                backlog: false,
            };
            place.store().add(&new).unwrap();
        }
        place
    }

    fn store(&self) -> Store {
        Store::open(self.repo.path()).unwrap()
    }

    /// Works until the queue is empty.
    fn work(&self, agent: impl Fn(&Call) -> Result<Outcome> + Sync) -> Result<()> {
        self.work_or_finish(&AtomicBool::new(false), agent)
    }

    /// The same, until `finish` is set and what runs ended.
    fn work_or_finish(
        &self,
        finish: &AtomicBool,
        agent: impl Fn(&Call) -> Result<Outcome> + Sync,
    ) -> Result<()> {
        let root = self.repo.path();
        let config = Config::load(&root.join("gaia.toml")).unwrap();
        let worker = Worker {
            root,
            home: self.home.path(),
            config: &config,
            runtime: &Agent(agent),
            forge: &self.forge,
            observer: self,
            pace: Pace {
                poll: Duration::from_millis(20),
                follow: Duration::ZERO,
                remote: Duration::from_millis(100),
                limit: Duration::from_millis(300),
            },
            finish,
        };
        worker.work(true)
    }

    fn states(&self) -> Vec<State> {
        let tasks = self.store().list().unwrap();
        tasks.iter().map(|task| task.state).collect()
    }

    fn said(&self, what: &str) -> bool {
        let lines = self.lines.lock().unwrap();
        lines.iter().any(|line| line.contains(what))
    }

    fn worktrees(&self) -> usize {
        let dir = self.repo.path().join(STATE_DIR).join("worktrees");
        std::fs::read_dir(dir).map_or(0, |entries| entries.count())
    }
}

#[test]
fn three_cards_at_once_become_three_pull_requests_with_only_their_own_work() {
    let place = Place::new(&["Same", "Same", "Other"]);
    let (inside, most) = (AtomicU32::new(0), AtomicU32::new(0));
    place
        .work(|call| {
            most.fetch_max(inside.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            let deadline = Instant::now() + Duration::from_secs(20);
            while most.load(Ordering::SeqCst) < 3 && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            works(call)
        })
        .unwrap();

    assert_eq!(most.load(Ordering::SeqCst), 3, "they did not run together");
    assert_eq!(place.states(), [State::Review; 3]);
    let pulls = place.forge.pulls.lock().unwrap();
    let mut branches: Vec<&str> = pulls.iter().map(|pull| pull.branch.as_str()).collect();
    branches.sort();
    assert_eq!(branches, ["gaia/other", "gaia/same", "gaia/same-2"]);
    for pull in pulls.iter() {
        let name = pull.branch.strip_prefix("gaia/").unwrap();
        assert_eq!(pull.title, format!("PR of {name}"));
        assert!(pull.body.contains("every check passing"), "{}", pull.body);
        let range = format!("main...{}", pull.branch);
        let changed = git(place.remote.path(), &["diff", "--name-only", &range]).unwrap();
        assert_eq!(changed, format!("{name}.txt"));
    }
    assert_eq!(place.worktrees(), 0);
    assert!(!git::is_dirty(place.repo.path()).unwrap());
}

#[test]
fn told_to_finish_the_worker_lets_the_running_card_reach_its_pull_request_and_starts_no_other() {
    let place = Place::new(&["One"]);
    let finish = AtomicBool::new(false);
    place
        .work_or_finish(&finish, |call| {
            finish.store(true, Ordering::SeqCst);
            let new = NewTask {
                text: "Two",
                labels: &[],
                depth: Depth::Quick,
                routed_by: "default",
                accept_flagged: false,
                backlog: false,
            };
            place.store().add(&new).unwrap();
            works(call)
        })
        .unwrap();

    assert_eq!(place.states(), [State::Review, State::Ready]);
    assert_eq!(place.forge.pulls.lock().unwrap().len(), 1);
}

#[test]
fn the_queue_stops_at_the_daily_ceiling_and_goes_on_when_it_is_raised() {
    let place = Place::new(&["One", "Two", "Three", "Four", "Five"]);
    let config = std::fs::read_to_string(place.repo.path().join("gaia.toml")).unwrap();
    let one_by_one = config.replace("max_parallel = 3", "max_parallel = 1");
    write(place.repo.path(), "gaia.toml", &one_by_one);
    write(place.home.path(), "config.toml", "max_daily_usd = 1.5");

    let error = place.work(works).unwrap_err().to_string();

    assert!(error.contains("daily ceiling with 2 cards"), "{error}");
    assert!(place.said("paused: $1.50"));
    let review = State::Review;
    assert_eq!(
        place.states(),
        [review, review, review, State::Ready, State::Ready]
    );

    write(place.home.path(), "config.toml", "max_daily_usd = 9");
    place.work(works).unwrap();
    assert_eq!(place.states(), [review; 5]);
    let ledger = Ledger::open(place.home.path()).unwrap();
    assert_eq!(ledger.last_day_usd().unwrap(), 2.5);
}

#[test]
fn at_the_usage_limit_the_card_goes_back_and_the_worker_waits() {
    let place = Place::new(&["One"]);
    let first = Mutex::new(None);
    let started = Instant::now();
    place
        .work(|call| {
            if first.lock().unwrap().is_none() {
                *first.lock().unwrap() = Some(started.elapsed());
                let why = "the limit was reached".to_string();
                let stop = Stop::Limited {
                    why,
                    resets_ms: None,
                };
                return Ok(outcome(stop, 0.1));
            }
            works(call)
        })
        .unwrap();

    let waited = started.elapsed() - first.lock().unwrap().unwrap();
    assert!(waited >= Duration::from_millis(300), "{waited:?}");
    assert_eq!(place.states(), [State::Review]);
    let runs = place.store().runs(1).unwrap();
    let statuses: Vec<&str> = runs.iter().map(|run| run.status.as_str()).collect();
    assert_eq!(statuses, ["limited", "passed"]);
    // It went on in the worktree it had.
    assert_eq!(place.forge.pulls.lock().unwrap()[0].branch, "gaia/one");
}

#[test]
fn a_card_that_was_running_when_the_worker_died_starts_over() {
    let place = Place::new(&["One"]);
    let root = place.repo.path();
    let (_, run) = place.store().claim(1).unwrap().unwrap();
    let run = run.unwrap();
    let left = workspace::create(root, "One", "HEAD").unwrap();
    write(&left.dir, "half.txt", "x");
    let start = format!(
        "{{\"event\":\"run_start\",\"worktree\":{:?},\"branch\":\"gaia/one\"}}\n\
         {{\"event\":\"attempt\",\"agent\":{{\"cost_usd\":0.25}}}}\n",
        left.dir
    );
    write(root, &format!(".gaia/runs/{run}.jsonl"), &start);

    place.work(works).unwrap();

    assert_eq!(place.states(), [State::Review]);
    let runs = place.store().runs(1).unwrap();
    assert_eq!((runs[0].status.as_str(), runs[0].cost_usd), ("lost", 0.25));
    let pulls = place.forge.pulls.lock().unwrap();
    assert_eq!(pulls[0].branch, "gaia/one");
    let ledger = Ledger::open(place.home.path()).unwrap();
    assert_eq!(ledger.last_day_usd().unwrap(), 0.75);
}

#[test]
fn work_that_could_not_be_published_is_kept_and_not_done_again() {
    let place = Place::new(&["One"]);
    *place.forge.down.lock().unwrap() = Some("no network".to_string());
    place.work(works).unwrap();
    let task = place.store().get(1).unwrap();
    assert_eq!(task.state, State::Failed);
    assert!(task.reason.contains("no network"), "{}", task.reason);
    assert_eq!(place.worktrees(), 1);

    *place.forge.down.lock().unwrap() = None;
    place.store().retry(1).unwrap();
    // Also at the ceiling: it costs nothing.
    write(place.home.path(), "config.toml", "max_daily_usd = 0.1");
    place.work(|_| panic!("the agent was called")).unwrap();
    assert_eq!(place.states(), [State::Review]);
    assert_eq!(place.forge.titles(), ["PR of one"]);
}

#[test]
fn a_card_follows_its_pull_request() {
    let place = Place::new(&["One", "Two", "Three"]);
    place.work(works).unwrap();
    {
        let mut pulls = place.forge.pulls.lock().unwrap();
        for pull in pulls.iter_mut() {
            match pull.branch.as_str() {
                "gaia/one" => pull.state = PullState::Merged,
                "gaia/two" => pull.state = PullState::Closed,
                _ => {}
            }
        }
    }
    let news = follow(&place.store(), &place.forge).unwrap();
    assert_eq!(news.len(), 2, "{news:?}");
    assert_eq!(
        place.states(),
        [State::Done, State::Rejected, State::Review]
    );
}

#[test]
fn a_card_that_fails_by_itself_does_not_stop_the_others() {
    let place = Place::new(&["One", "Two", "Three", "Four"]);
    place
        .work(|call| match name(call.dir).as_str() {
            "one" => Err(anyhow!("a bug")),
            "two" | "three" => Ok(outcome(Stop::Completed, 0.1)),
            _ => works(call),
        })
        .unwrap();
    let failed = State::Failed;
    assert_eq!(place.states(), [failed, failed, failed, State::Review]);
    let reason = place.store().get(2).unwrap().reason;
    assert!(reason.starts_with("checks_failed: "), "{reason}");
    // For a person to look at.
    assert_eq!(place.worktrees(), 3);
}

#[test]
fn a_runtime_that_fails_every_card_stops_the_worker() {
    let place = Place::new(&["One", "Two", "Three", "Four", "Five", "Six"]);
    let error = place.work(|_| panic!("not logged in")).unwrap_err();
    assert!(error.to_string().contains("in a row"), "{error}");
    // The ones that were running ended; no other was spent.
    let states = place.states();
    let failed = states.iter().filter(|state| **state == State::Failed);
    assert!(failed.count() <= 4, "{states:?}");
    assert_eq!(states[5], State::Ready);
}

#[test]
fn a_repository_has_one_worker_at_a_time() {
    let place = Place::new(&["One"]);
    let root = place.repo.path();
    assert!(!is_at_work(root));
    let held = lock(root).unwrap();
    assert!(is_at_work(root));
    let error = place.work(works).unwrap_err().to_string();
    assert!(error.contains("another worker"), "{error}");
    // Not only dropped: a child another test is starting may hold a copy.
    held.unlock().unwrap();
    assert!(!is_at_work(root));
    place.work(works).unwrap();
}

#[test]
fn without_the_remote_no_card_is_taken() {
    let place = Place::new(&["One"]);
    let gone = place.remote.path().join("gone");
    let url = gone.to_string_lossy();
    git(place.repo.path(), &["remote", "set-url", "origin", &url]).unwrap();
    let error = format!("{:#}", place.work(works).unwrap_err());
    assert!(error.contains("could not get the base branch"), "{error}");
    assert_eq!(place.states(), [State::Ready]);
    assert!(place.store().runs(1).unwrap().is_empty());
}

fn statuses(place: &Place, id: i64) -> Vec<String> {
    let runs = place.store().runs(id).unwrap();
    runs.iter().map(|run| run.status.clone()).collect()
}

#[test]
fn a_deep_card_waits_for_its_spec_out_of_the_queue_and_goes_on_when_approved() {
    let place = Place::with(&["Deep"], Depth::Deep);
    place
        .store()
        .add(&NewTask {
            text: "Quick",
            labels: &[],
            depth: Depth::Quick,
            routed_by: "asked",
            accept_flagged: false,
            backlog: false,
        })
        .unwrap();
    let developed = AtomicU32::new(0);
    let agent = |call: &Call| {
        developed.fetch_add(1, Ordering::SeqCst);
        works(call)
    };

    place.work(agent).unwrap();

    // The quick card did not wait behind it.
    assert_eq!(place.states(), [State::Waiting, State::Review]);
    assert!(place.said("waits for its spec to be approved"));
    let waiting = place.store().get(1).unwrap();
    assert_eq!(waiting.stop.as_ref().unwrap().spec.as_deref(), Some(SPEC));
    assert_eq!(place.worktrees(), 1, "kept for when it goes on");

    place.store().answer(1, &Answer::Approve).unwrap();
    place.work(agent).unwrap();

    assert_eq!(place.states(), [State::Review, State::Review]);
    assert_eq!(statuses(&place, 1), ["waiting", "passed"]);
    assert_eq!(developed.load(Ordering::SeqCst), 2, "once for each card");
    assert!(place.said("goes on from waiting"));
    let replies = place.store().replies(1).unwrap();
    let runs = place.store().runs(1).unwrap();
    assert_eq!(replies[0].run.as_ref(), Some(&runs[1].id));
    let range = "main...gaia/deep";
    let changed = git(place.remote.path(), &["diff", "--name-only", range]).unwrap();
    assert!(changed.contains(SPEC), "{changed}");
}

#[test]
fn a_reply_takes_a_failed_card_on_in_the_worktree_it_had() {
    let place = Place::new(&["One"]);
    // An agent that changes nothing runs out of attempts.
    place.work(|_| Ok(outcome(Stop::Completed, 0.1))).unwrap();
    let failed = place.store().get(1).unwrap();
    assert_eq!(failed.state, State::Failed);
    assert!(failed.takes_reply());
    let worktree = failed.stop.clone().unwrap().worktree;

    let reply = Answer::Reply("Write the file named after the card.".to_string());
    place.store().answer(1, &reply).unwrap();
    let asked = Mutex::new(Vec::new());
    place
        .work(|call| {
            asked
                .lock()
                .unwrap()
                .push((call.prompt.to_string(), call.resume.map(str::to_string)));
            works(call)
        })
        .unwrap();

    assert_eq!(place.states(), [State::Review]);
    assert_eq!(statuses(&place, 1), ["checks_failed", "passed"]);
    let asked = asked.lock().unwrap();
    assert!(asked[0].0.contains("Write the file named after the card."));
    assert!(asked[0].1.is_some(), "it went on in the session it had");
    let pulls = place.forge.pulls.lock().unwrap();
    assert_eq!(pulls[0].branch, "gaia/one");
    assert!(!Path::new(&worktree).exists(), "published, and so removed");
}

#[test]
fn a_reply_to_a_card_in_review_updates_its_pull_request() {
    let place = Place::new(&["One"]);
    place.work(works).unwrap();
    let url = place.store().get(1).unwrap().pull_request.unwrap();

    let reply = Answer::Reply("Add a second line.".to_string());
    place.store().answer(1, &reply).unwrap();
    place
        .work(|call| {
            write(call.dir, "one.txt", "done\nagain\n");
            Ok(outcome(Stop::Completed, 0.2))
        })
        .unwrap();

    let task = place.store().get(1).unwrap();
    assert_eq!((task.state, task.pull_request), (State::Review, Some(url)));
    assert_eq!(place.forge.pulls.lock().unwrap().len(), 1);
    let sent = git(place.remote.path(), &["show", "gaia/one:one.txt"]).unwrap();
    assert_eq!(sent, "done\nagain");
    assert_eq!(place.worktrees(), 0);
}

#[test]
fn a_card_tried_from_the_start_after_it_stopped_is_taken_fresh() {
    let place = Place::new(&["One"]);
    place.work(|_| Ok(outcome(Stop::Completed, 0.1))).unwrap();
    let stop = place.store().get(1).unwrap().stop.unwrap();
    workspace::discard(place.repo.path(), Path::new(&stop.worktree), &stop.branch).unwrap();
    place.store().retry(1).unwrap();

    place.work(works).unwrap();

    assert_eq!(place.states(), [State::Review]);
    assert_eq!(place.forge.pulls.lock().unwrap()[0].branch, "gaia/one");
}
