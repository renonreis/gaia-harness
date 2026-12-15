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
        let dir = root.join(STATE_DIR).join("runs");
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{id}.jsonl"));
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
