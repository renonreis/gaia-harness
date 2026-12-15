//! The run log: one JSON line per event, in `.gaia/runs/`.
//!
//! It is the local source of truth for what a run did and cost, and what the
//! evals and the improvement loop read later. Secrets are removed on the way
//! in.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::redact::redact_value;
use crate::workspace::STATE_DIR;

pub fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

pub struct RunLog {
    file: File,
    path: PathBuf,
}

impl RunLog {
    /// Creates `.gaia/runs/<id>.jsonl` under the repository root.
    pub fn create(root: &Path, id: &str) -> Result<Self> {
        let path = path_of(root, id);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let file =
            File::create(&path).with_context(|| format!("could not create {}", path.display()))?;
        Ok(Self { file, path })
    }

    /// Opens the log of a finished run to add events to it.
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::options()
            .append(true)
            .open(path)
            .with_context(|| format!("could not open {}", path.display()))?;
        Ok(Self {
            file,
            path: path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends one event. `body` must be a JSON object; its fields follow
    /// the event name and the time.
    pub fn write(&mut self, event: &str, body: Value) -> Result<()> {
        let mut line = json!({ "event": event, "ts_ms": unix_ms() });
        if let (Some(line), Value::Object(fields)) = (line.as_object_mut(), body) {
            line.extend(fields);
        }
        redact_value(&mut line);
        writeln!(self.file, "{line}")
            .with_context(|| format!("could not write to {}", self.path.display()))
    }
}

/// What the calls in a log cost. Each is summed as it ended, so it also works
/// for a run that is going on or was cut.
pub fn cost_so_far(log: &Path) -> Result<f64> {
    let text =
        fs::read_to_string(log).with_context(|| format!("could not read {}", log.display()))?;
    // The last line may be cut short too.
    let events = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok());
    let costs = events
        .filter(|event| event["event"] == "attempt")
        .filter_map(|event| event["agent"]["cost_usd"].as_f64());
    Ok(costs.sum::<f64>() + 0.0)
}

/// The worktree and the branch a run was given, read from its log.
pub fn place_of(log: &Path) -> Option<(PathBuf, String)> {
    let text = fs::read_to_string(log).ok()?;
    let start: Value = serde_json::from_str(text.lines().next()?).ok()?;
    let worktree = start["worktree"].as_str()?;
    Some((worktree.into(), start["branch"].as_str()?.to_string()))
}

/// Where the log of the run `id` is.
pub fn path_of(root: &Path, id: &str) -> PathBuf {
    root.join(STATE_DIR)
        .join("runs")
        .join(format!("{id}.jsonl"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_event_is_one_json_line_with_its_name_and_time() {
        let root = tempfile::tempdir().unwrap();
        let mut log = RunLog::create(root.path(), "1-task").unwrap();
        log.write("run_start", json!({"task": "Fix it"})).unwrap();
        log.write("run_end", json!({"status": "passed"})).unwrap();

        assert!(log.path().ends_with(".gaia/runs/1-task.jsonl"));
        let text = fs::read_to_string(log.path()).unwrap();
        let events: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["event"], "run_start");
        assert_eq!(events[0]["task"], "Fix it");
        assert!(events[0]["ts_ms"].as_u64().unwrap() > 0);
        assert_eq!(events[1]["status"], "passed");
    }

    #[test]
    fn secrets_never_reach_the_file() {
        let root = tempfile::tempdir().unwrap();
        let mut log = RunLog::create(root.path(), "2-task").unwrap();
        let secret = crate::testing::fake_secret("ghp_", 36);
        log.write(
            "attempt",
            json!({"tools": [{"detail": format!("echo {secret}")}]}),
        )
        .unwrap();
        let text = fs::read_to_string(log.path()).unwrap();
        assert!(!text.contains(&secret), "{text}");
        assert!(text.contains("[REDACTED]"));
    }
}
