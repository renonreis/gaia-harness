//! The factory's scorecard: how often it solves a task, at what cost and in
//! how long.

use std::fmt;
use std::fs;
use std::path::Path;

use anyhow::Result;
use serde_json::Value;

use crate::run::Status;

/// What the scorecard needs to know about one run.
#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub status: Status,
    /// Whether the task was really solved. Outside an eval nothing but the
    /// repository's own checks can tell, so it equals a passed status.
    pub resolved: bool,
    pub attempts: u32,
    pub cost_usd: f64,
    pub secs: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scorecard {
    pub runs: usize,
    pub resolved: usize,
    pub first_try: usize,
    /// Runs Gaia called done that were not.
    pub false_passes: usize,
    pub over_budget: usize,
    pub total_cost_usd: f64,
    pub median_cost_usd: f64,
    pub p90_cost_usd: f64,
    pub max_cost_usd: f64,
    pub median_secs: f64,
}

impl Scorecard {
    pub fn of(samples: &[Sample]) -> Self {
        let count = |keep: &dyn Fn(&Sample) -> bool| samples.iter().filter(|s| keep(s)).count();
        let costs = sorted(samples.iter().map(|sample| sample.cost_usd));
        let secs = sorted(samples.iter().map(|sample| sample.secs));
        Self {
            runs: samples.len(),
            resolved: count(&|s| s.resolved),
            first_try: count(&|s| s.resolved && s.attempts == 1),
            false_passes: count(&|s| s.status == Status::Passed && !s.resolved),
            over_budget: count(&|s| s.status == Status::BudgetExceeded),
            // An empty sum is minus zero, and would be printed so.
            total_cost_usd: costs.iter().sum::<f64>() + 0.0,
            median_cost_usd: percentile(&costs, 50),
            p90_cost_usd: percentile(&costs, 90),
            max_cost_usd: percentile(&costs, 100),
            median_secs: percentile(&secs, 50),
        }
    }

    /// Everything spent, failures included, over the tasks solved. `None`
    /// when none was.
    pub fn cost_per_resolved(&self) -> Option<f64> {
        (self.resolved > 0).then(|| self.total_cost_usd / self.resolved as f64)
    }
}

impl fmt::Display for Scorecard {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let share = |part: usize| {
            let percent = 100.0 * part as f64 / self.runs.max(1) as f64;
            format!("{part}/{} ({percent:.0}%)", self.runs)
        };
        writeln!(f, "resolved:             {}", share(self.resolved))?;
        writeln!(f, "resolved first try:   {}", share(self.first_try))?;
        writeln!(f, "passed but not right: {}", share(self.false_passes))?;
        writeln!(f, "over the cost cap:    {}", share(self.over_budget))?;
        match self.cost_per_resolved() {
            Some(cost) => writeln!(f, "cost per resolved:    ${cost:.4}")?,
            None => writeln!(f, "cost per resolved:    nothing was resolved")?,
        }
        writeln!(
            f,
            "cost per run:         median ${:.4}, p90 ${:.4}, max ${:.4}",
            self.median_cost_usd, self.p90_cost_usd, self.max_cost_usd
        )?;
        writeln!(f, "total cost:           ${:.4}", self.total_cost_usd)?;
        write!(f, "cycle time:           median {:.0}s", self.median_secs)
    }
}

fn sorted(values: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut values: Vec<f64> = values.collect();
    values.sort_by(f64::total_cmp);
    values
}

/// The nearest-rank percentile of sorted values: always one that happened.
fn percentile(sorted: &[f64], percent: usize) -> f64 {
    let rank = (percent * sorted.len()).div_ceil(100).max(1);
    sorted.get(rank - 1).copied().unwrap_or_default()
}

/// The finished runs recorded in a folder of run logs, and how many logs had
/// no end: a run that was interrupted or is still going.
pub fn read_logs(dir: &Path) -> Result<(Vec<Sample>, usize)> {
    let (mut samples, mut unfinished) = (Vec::new(), 0);
    if !dir.is_dir() {
        return Ok((samples, unfinished));
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path
            .extension()
            .is_none_or(|extension| extension != "jsonl")
        {
            continue;
        }
        let text = fs::read_to_string(&path)?;
        let end = text
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|event| event["event"] == "run_end");
        // A card refused at the door, or one the account had no quota left
        // for, says nothing about how runs go.
        if let Some(end) = &end
            && (end["status"] == Status::Limited.name()
                || end["status"] == Status::Blocked.name() && end["attempts"] == 0)
        {
            continue;
        }
        match end.as_ref().and_then(sample) {
            Some(sample) => samples.push(sample),
            None => unfinished += 1,
        }
    }
    Ok((samples, unfinished))
}

fn sample(end: &Value) -> Option<Sample> {
    let status: Status = serde_json::from_value(end["status"].clone()).ok()?;
    Some(Sample {
        status,
        resolved: status == Status::Passed,
        attempts: end["attempts"].as_u64()? as u32,
        cost_usd: end["cost_usd"].as_f64()?,
        secs: end["secs"].as_f64()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::write;

    fn run(status: Status, resolved: bool, attempts: u32, cost_usd: f64) -> Sample {
        Sample {
            status,
            resolved,
            attempts,
            cost_usd,
            secs: cost_usd * 100.0,
        }
    }

    #[test]
    fn the_cost_of_failures_is_charged_to_what_was_solved() {
        let card = Scorecard::of(&[
            run(Status::Passed, true, 1, 0.10),
            run(Status::Passed, true, 2, 0.20),
            run(Status::Passed, false, 1, 0.10),
            run(Status::BudgetExceeded, false, 3, 0.60),
        ]);
        assert_eq!((card.runs, card.resolved, card.first_try), (4, 2, 1));
        assert_eq!((card.false_passes, card.over_budget), (1, 1));
        assert!((card.cost_per_resolved().unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(card.median_cost_usd, 0.10);
        assert_eq!(card.p90_cost_usd, 0.60);
        assert!(card.to_string().contains("2/4 (50%)"));
    }

    #[test]
    fn no_runs_is_not_a_division_by_zero() {
        let card = Scorecard::of(&[]);
        assert_eq!(card.cost_per_resolved(), None);
        assert_eq!(card.median_secs, 0.0);
        assert!(card.to_string().contains("0/0 (0%)"));
    }

    #[test]
    fn logs_without_an_end_are_counted_apart() {
        let dir = tempfile::tempdir().unwrap();
        let end = r#"{"event":"run_end","status":"passed","attempts":1,"cost_usd":0.1,"secs":9.0}"#;
        write(
            dir.path(),
            "1.jsonl",
            &format!("{{\"event\":\"run_start\"}}\n{end}\n"),
        );
        write(dir.path(), "2.jsonl", "{\"event\":\"run_start\"}\n");
        write(dir.path(), "3.jsonl", &end.replace("passed", "limited"));
        write(dir.path(), "notes.txt", "not a log");

        let (samples, unfinished) = read_logs(dir.path()).unwrap();
        assert_eq!((samples.len(), unfinished), (1, 1));
        assert!(samples[0].resolved);
        assert!(read_logs(&dir.path().join("none")).unwrap().0.is_empty());
    }
}
