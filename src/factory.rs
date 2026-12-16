//! What holds for every repository on this machine: the ceiling on what Gaia
//! spends in a day, and the ledger it is held against.
//!
//! Both live in `~/.gaia/`. The ceiling protects one account, whichever
//! repository the money goes to.

use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::workspace::STATE_DIR;
use crate::{runlog, sandbox, store};

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const VERSION: i64 = 1;
const TABLES: &str = "
    CREATE TABLE spend (
        repo TEXT NOT NULL,
        run TEXT NOT NULL,
        at_ms INTEGER NOT NULL,
        cost_usd REAL NOT NULL,
        PRIMARY KEY (repo, run)
    );
    CREATE INDEX spend_at ON spend(at_ms);
";

/// `~/.gaia`, or the folder in `GAIA_HOME`.
pub fn home() -> Result<PathBuf> {
    match std::env::var_os("GAIA_HOME") {
        Some(home) if !home.is_empty() => Ok(PathBuf::from(home)),
        _ => Ok(sandbox::home()?.join(".gaia")),
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    /// Once this much was spent in the last 24 hours, the queue starts no
    /// other card.
    pub max_daily_usd: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_daily_usd: 20.0,
        }
    }
}

impl Settings {
    /// Reads `config.toml` in `home`. Without the file, the defaults hold.
    pub fn load(home: &Path) -> Result<Self> {
        let path = home.join("config.toml");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                return Err(error).with_context(|| format!("could not read {}", path.display()));
            }
        };
        let parse = || -> Result<Self> {
            let settings: Self = toml::from_str(&text)?;
            if !settings.max_daily_usd.is_finite() || settings.max_daily_usd <= 0.0 {
                bail!("`max_daily_usd` must be greater than 0: the queue has a hard ceiling");
            }
            Ok(settings)
        };
        parse().with_context(|| format!("invalid {}", path.display()))
    }
}

/// What each run cost and when.
pub struct Ledger {
    db: Connection,
}

impl Ledger {
    pub fn open(home: &Path) -> Result<Self> {
        let db = store::open(&home.join("ledger.db"), VERSION, TABLES, &[])?;
        Ok(Self { db })
    }

    /// Notes what the run in `log` cost so far, as spent when it last wrote.
    /// Safe to repeat: a run has one entry, and the last word wins.
    pub fn record(&self, repo: &Path, log: &Path) -> Result<()> {
        let cost = runlog::cost_so_far(log)?;
        let written = log.metadata()?.modified()?;
        let at_ms = written.duration_since(UNIX_EPOCH)?.as_millis() as u64;
        // The logs of evals have the same names in different folders.
        let run = log.strip_prefix(repo).unwrap_or(log).to_string_lossy();
        self.write(repo, &run, at_ms, cost)
    }

    /// Notes the runs of the last day that nobody did, such as a `gaia run`
    /// that was interrupted.
    pub fn catch_up(&self, repo: &Path) -> Result<()> {
        let Ok(logs) = std::fs::read_dir(repo.join(STATE_DIR).join("runs")) else {
            return Ok(());
        };
        let day = Duration::from_millis(DAY_MS);
        for entry in logs {
            let log = entry?.path();
            let recent = log
                .metadata()?
                .modified()?
                .elapsed()
                .is_ok_and(|age| age < day);
            if recent && log.extension().is_some_and(|kind| kind == "jsonl") {
                self.record(repo, &log)?;
            }
        }
        Ok(())
    }

    fn write(&self, repo: &Path, run: &str, at_ms: u64, cost_usd: f64) -> Result<()> {
        self.db.execute(
            "INSERT INTO spend (repo, run, at_ms, cost_usd) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT (repo, run) DO UPDATE SET at_ms = ?3, cost_usd = ?4",
            params![repo.to_string_lossy(), run, at_ms as i64, cost_usd],
        )?;
        Ok(())
    }

    /// Spent in the 24 hours before now, over every repository.
    pub fn last_day_usd(&self) -> Result<f64> {
        self.since(runlog::unix_ms().saturating_sub(DAY_MS))
    }

    fn since(&self, ms: u64) -> Result<f64> {
        let query = "SELECT TOTAL(cost_usd) FROM spend WHERE at_ms > ?1";
        Ok(self.db.query_row(query, [ms as i64], |row| row.get(0))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::write;
    use std::time::SystemTime;

    #[test]
    fn the_ceiling_has_a_default_and_is_never_off() {
        let home = tempfile::tempdir().unwrap();
        let load = || Settings::load(home.path());
        assert_eq!(load().unwrap().max_daily_usd, 20.0);
        write(home.path(), "config.toml", "max_daily_usd = 3\n");
        assert_eq!(load().unwrap().max_daily_usd, 3.0);
        for bad in ["max_daily_usd = 0", "max_daily_usd = inf", "max_daily = 3"] {
            write(home.path(), "config.toml", bad);
            let error = format!("{:#}", load().unwrap_err());
            assert!(error.contains("config.toml"), "{bad}: {error}");
        }
    }

    #[test]
    fn the_last_day_counts_every_repository_and_each_run_once() {
        let home = tempfile::tempdir().unwrap();
        let ledger = Ledger::open(home.path()).unwrap();
        let (one, two) = (Path::new("/one"), Path::new("/two"));
        ledger.write(one, "1-a", 100, 1.0).unwrap();
        ledger.write(one, "1-a", 200, 1.5).unwrap();
        ledger.write(two, "1-a", 200, 2.0).unwrap();
        ledger.write(one, "0-old", 10, 9.0).unwrap();
        assert_eq!(ledger.since(150).unwrap(), 3.5);
        assert_eq!(ledger.since(0).unwrap(), 12.5);
        assert_eq!(ledger.since(400).unwrap(), 0.0);
    }

    #[test]
    fn a_run_that_was_cut_still_counts_for_what_it_spent() {
        let home = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let ledger = Ledger::open(home.path()).unwrap();
        let attempt = r#"{"event":"attempt","agent":{"cost_usd":0.25}}"#;
        let log = format!("{{\"event\":\"run_start\"}}\n{attempt}\n{attempt}\n{{\"event\":\"att");
        write(repo.path(), ".gaia/runs/1-cut.jsonl", &log);
        write(repo.path(), ".gaia/runs/1-cut.pr.md", "Title\n");
        ledger.catch_up(repo.path()).unwrap();
        let path = repo.path().join(".gaia/runs/1-cut.jsonl");
        ledger.record(repo.path(), &path).unwrap();
        assert_eq!(ledger.last_day_usd().unwrap(), 0.5);

        // Yesterday's, found today, was not spent today.
        let old = SystemTime::now() - Duration::from_millis(DAY_MS + 1000);
        let file = std::fs::File::options().append(true).open(&path).unwrap();
        file.set_modified(old).unwrap();
        ledger.record(repo.path(), &path).unwrap();
        assert_eq!(ledger.last_day_usd().unwrap(), 0.0);
    }
}
