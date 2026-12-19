//! Helpers shared by the unit tests.

use std::fs;
use std::path::Path;

use tempfile::TempDir;

use crate::config::Config;
use crate::git;
use crate::guard::Ownership;
use crate::runtime::{Outcome, Stop, Tokens, ToolCall};
use crate::sandbox::{Access, Shell};

/// A temporary git repository holding `files`, committed once. The path is
/// the real one, so it compares equal to what git reports.
pub struct Repo {
    _dir: TempDir,
    path: std::path::PathBuf,
}

impl Repo {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

pub fn repo_with(files: &[(&str, &str)]) -> Repo {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    for (name, content) in files {
        write(&path, name, content);
    }
    git::init(&path, "base").unwrap();
    Repo { _dir: dir, path }
}

pub fn write(root: &Path, name: &str, content: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// A made-up secret: `prefix` and `len` letters and digits. Tests build them
/// here because secret scanners flag one written out in the source.
pub fn fake_secret(prefix: &str, len: usize) -> String {
    let filler = "a1b2c3d4".chars().cycle().take(len);
    prefix.chars().chain(filler).collect()
}

/// Access to `dir` and nothing else.
pub fn access_to(dir: &Path) -> Access {
    Access {
        dir: dir.to_path_buf(),
        git_dir: dir.join(".git"),
        read: Vec::new(),
        secret: Vec::new(),
        write: Vec::new(),
        protected: Vec::new(),
        hosts: Vec::new(),
        ownership: Ownership::default(),
        web_search: false,
    }
}

/// A shell in `dir` without a sandbox, for tests that are not about it.
pub fn open_shell(dir: &Path) -> Shell {
    let config = Config::parse("checks = [\"true\"]\n[agent]\nsandbox = false").unwrap();
    Shell::new(&config, &access_to(dir)).unwrap()
}

/// A call that took nothing and left a message.
pub fn saying(message: &str) -> Outcome {
    let mut outcome = outcome(Stop::Completed, 0.0);
    outcome.turns = 0;
    outcome.tokens = Tokens::default();
    outcome.tools.clear();
    outcome.message = message.to_string();
    outcome
}

pub fn outcome(stop: Stop, cost_usd: f64) -> Outcome {
    Outcome {
        session_id: "session-1".to_string(),
        stop,
        turns: 4,
        cost_usd,
        cost_known: true,
        tokens: Tokens {
            input: 10,
            output: 20,
            cache_read: 30,
            cache_write: 40,
        },
        started_ms: 1,
        ended_ms: 2,
        model_turns: Vec::new(),
        tools: vec![ToolCall {
            turn: 1,
            name: "Edit".to_string(),
            detail: "answer.txt".to_string(),
            failed: false,
            error: String::new(),
            started_ms: 1,
            ended_ms: 2,
        }],
        denials: Vec::new(),
        message: "Done.".to_string(),
        model: "claude-sonnet".to_string(),
        runtime_version: "test".to_string(),
    }
}

/// A bare copy of `repo`, set as its `origin`.
pub fn remote_of(repo: &Repo) -> TempDir {
    let remote = tempfile::tempdir().unwrap();
    let path = remote.path().to_string_lossy().into_owned();
    git::git(repo.path(), &["clone", "--quiet", "--bare", ".", &path]).unwrap();
    git::git(repo.path(), &["remote", "add", "origin", &path]).unwrap();
    remote
}

pub mod fake_forge {
    use std::sync::Mutex;

    use anyhow::{Context, Result, bail};

    use crate::land::{Forge, PullState};

    pub struct Pull {
        pub branch: String,
        pub title: String,
        pub body: String,
        pub state: PullState,
    }

    /// Pull requests that are only a list.
    #[derive(Default)]
    pub struct FakeForge {
        pub pulls: Mutex<Vec<Pull>>,
        /// When set, opening one fails with it.
        pub down: Mutex<Option<String>>,
    }

    impl FakeForge {
        pub fn titles(&self) -> Vec<String> {
            let pulls = self.pulls.lock().unwrap();
            pulls.iter().map(|pull| pull.title.clone()).collect()
        }
    }

    impl Forge for FakeForge {
        fn ready(&self) -> Result<()> {
            Ok(())
        }

        fn find(&self, branch: &str) -> Result<Option<String>> {
            let pulls = self.pulls.lock().unwrap();
            let open = |pull: &Pull| pull.branch == branch && pull.state == PullState::Open;
            Ok(pulls.iter().position(open).map(|at| at.to_string()))
        }

        fn create(&self, branch: &str, title: &str, body: &str) -> Result<String> {
            if let Some(why) = &*self.down.lock().unwrap() {
                bail!("{why}");
            }
            let mut pulls = self.pulls.lock().unwrap();
            pulls.push(Pull {
                branch: branch.to_string(),
                title: title.to_string(),
                body: body.to_string(),
                state: PullState::Open,
            });
            Ok((pulls.len() - 1).to_string())
        }

        fn state(&self, pull_request: &str) -> Result<PullState> {
            let pulls = self.pulls.lock().unwrap();
            let pull = pulls.get(pull_request.parse::<usize>()?);
            Ok(pull.context("no such pull request")?.state)
        }
    }
}

/// Where a card stopped, as a run of `status` would leave it, in `phase`.
pub fn stop(status: &str, phase: Option<crate::phase::Phase>) -> crate::store::Stop {
    use crate::phase::Phase;
    crate::store::Stop {
        status: status.to_string(),
        reason: String::new(),
        phase,
        by: phase.unwrap_or(Phase::Debug),
        session: Some("s-1".to_string()),
        author: Some("s-1".to_string()),
        spec: None,
        reviewed: false,
        plan: vec![Phase::Develop, Phase::Verify, Phase::Document],
        branch: "gaia/a".to_string(),
        worktree: "/w".to_string(),
        slug: "a".to_string(),
        base: "abc".to_string(),
        spent: Default::default(),
    }
}
