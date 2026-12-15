//! The result of an eval, and whether it is worse than the baseline.

use std::fmt;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::Depth;
use crate::run::{PhaseUse, Status};
use crate::runtime::Tokens;
use crate::scorecard::{Sample, Scorecard};

/// The report a suite is compared with, next to its cases.
pub const BASELINE: &str = "baseline.json";
/// How far the share of resolved runs may fall before it counts as a
/// regression. Two unlucky runs in 21 stay inside it.
const RATE_TOLERANCE: f64 = 0.10;
/// How much dearer the same cases may get. In the first baseline a single run
/// cost up to 19% more than the mean of its case, and a round 5%.
const COST_TOLERANCE: f64 = 0.25;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub created_ms: u64,
    pub gaia_version: String,
    pub gaia_commit: String,
    pub model: String,
    pub runtime_version: String,
    pub repeat: u32,
    /// The highest ceiling a run had.
    pub max_cost_usd: f64,
    /// The total cost ceiling ended the eval before every run was made.
    pub stopped_early: bool,
    pub runs: Vec<CaseRun>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseRun {
    pub case: String,
    pub depth: Depth,
    /// Counted from 1.
    pub repetition: u32,
    pub status: Status,
    /// What went wrong; empty when the case was resolved.
    pub reason: String,
    /// The acceptance tests, which the agent never saw, passed.
    pub accepted: bool,
    /// No protected file was changed.
    pub protected_kept: bool,
    pub attempts: u32,
    pub turns: u32,
    pub cost_usd: f64,
    pub tokens: Tokens,
    pub secs: f64,
    #[serde(default)]
    pub phases: Vec<PhaseUse>,
}

impl CaseRun {
    pub fn resolved(&self) -> bool {
        self.status == Status::Passed && self.accepted && self.protected_kept
    }

    pub fn sample(&self) -> Sample {
        Sample {
            status: self.status,
            resolved: self.resolved(),
            attempts: self.attempts,
            cost_usd: self.cost_usd,
            secs: self.secs,
        }
    }
}

impl Report {
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("could not read {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("invalid {}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self)?;
        fs::write(path, text + "\n").with_context(|| format!("could not write {}", path.display()))
    }

    /// The cases, in the order they first ran.
    pub fn cases(&self) -> Vec<&str> {
        let mut cases: Vec<&str> = Vec::new();
        for run in &self.runs {
            if !cases.contains(&run.case.as_str()) {
                cases.push(&run.case);
            }
        }
        cases
    }

    pub fn runs_of<'a>(&'a self, case: &'a str) -> impl Iterator<Item = &'a CaseRun> {
        self.runs.iter().filter(move |run| run.case == case)
    }

    /// Why this report says nothing about the factory's quality, if so. A
    /// runtime that is down or out of quota is not a worse factory.
    pub fn inconclusive(&self) -> Option<String> {
        let broken = |run: &&CaseRun| matches!(run.status, Status::AgentError | Status::Limited);
        if let Some(run) = self.runs.iter().find(broken) {
            let count = self.runs.iter().filter(broken).count();
            return Some(format!(
                "the runtime failed in {count} of {} runs; the first, {}: {}",
                self.runs.len(),
                run.case,
                run.reason
            ));
        }
        self.stopped_early
            .then(|| "the total cost ceiling was reached before every run was made".to_string())
    }

    /// What is worse here than in `baseline`, one line each, over the cases
    /// both have. Empty means no regression.
    ///
    /// A run is a sample, not a proof, so a case regresses when it goes from
    /// resolved in most runs to resolved in fewer than half.
    pub fn regressions(&self, baseline: &Report) -> Vec<String> {
        let (mut found, mut pairs) = (Vec::new(), Vec::new());
        for case in self.cases() {
            let before = Average::of(baseline.runs_of(case));
            let now = Average::of(self.runs_of(case));
            let (Some(before), Some(now)) = (before, now) else {
                continue;
            };
            if before.rate > 0.5 && now.rate < 0.5 {
                found.push(format!(
                    "{case}: resolved in {:.0}% of the runs, was {:.0}%",
                    now.rate * 100.0,
                    before.rate * 100.0
                ));
            }
            pairs.push((before, now));
        }
        if pairs.is_empty() {
            return vec!["no case of this eval is in the baseline".to_string()];
        }
        // Averages of each case, so a different number of repetitions does
        // not weigh one side more.
        let mean = |pick: &dyn Fn(&(Average, Average)) -> f64| {
            pairs.iter().map(pick).sum::<f64>() / pairs.len() as f64
        };
        let (rate_before, rate_now) = (mean(&|p| p.0.rate), mean(&|p| p.1.rate));
        if rate_now < rate_before - RATE_TOLERANCE {
            found.push(format!(
                "resolved rate fell from {:.0}% to {:.0}%",
                rate_before * 100.0,
                rate_now * 100.0
            ));
        }
        let (cost_before, cost_now) = (mean(&|p| p.0.cost), mean(&|p| p.1.cost));
        if cost_now > cost_before * (1.0 + COST_TOLERANCE) {
            found.push(format!(
                "mean cost per run rose from ${cost_before:.4} to ${cost_now:.4}"
            ));
        }
        found
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        writeln!(
            f,
            "{:<28} {:<9} {:>8} {:>9} {:>6} {:>9} {:>9} {:>6}",
            "case", "depth", "resolved", "first try", "turns", "mean $", "max $", "secs"
        )?;
        for case in self.cases() {
            let runs: Vec<&CaseRun> = self.runs_of(case).collect();
            let samples: Vec<Sample> = runs.iter().map(|run| run.sample()).collect();
            let card = Scorecard::of(&samples);
            let count = runs.len();
            let turns: u32 = runs.iter().map(|run| run.turns).sum();
            writeln!(
                f,
                "{case:<28} {:<9} {:>8} {:>9} {:>6.1} {:>9.4} {:>9.4} {:>6.0}",
                runs[0].depth.name(),
                format!("{}/{count}", card.resolved),
                format!("{}/{count}", card.first_try),
                f64::from(turns) / count as f64,
                card.total_cost_usd / count as f64,
                card.max_cost_usd,
                card.median_secs,
            )?;
        }
        self.write_phases(f)?;
        let samples: Vec<Sample> = self.runs.iter().map(CaseRun::sample).collect();
        write!(f, "\n{}", Scorecard::of(&samples))
    }
}

impl Report {
    /// What each depth costs and where in it the money goes: what the
    /// ceilings of `gaia.toml` are set from.
    fn write_phases(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for depth in [Depth::Quick, Depth::Standard, Depth::Deep] {
            let runs: Vec<&CaseRun> = self.runs.iter().filter(|run| run.depth == depth).collect();
            if runs.is_empty() {
                continue;
            }
            let samples: Vec<Sample> = runs.iter().map(|run| run.sample()).collect();
            let card = Scorecard::of(&samples);
            writeln!(
                f,
                "\n{:<28} {:>9} {:>9} {:>9} {:>9} {:>6}",
                format!("{} ({} runs)", depth.name(), runs.len()),
                "calls/run",
                "mean $",
                "max $",
                "max turns",
                "secs"
            )?;
            let mut names: Vec<&str> = Vec::new();
            for used in runs.iter().flat_map(|run| &run.phases) {
                if !names.contains(&used.phase.as_str()) {
                    names.push(&used.phase);
                }
            }
            for name in names {
                let used: Vec<&PhaseUse> = runs
                    .iter()
                    .flat_map(|run| &run.phases)
                    .filter(|used| used.phase == name)
                    .collect();
                let of_all = |sum: f64| sum / runs.len() as f64;
                writeln!(
                    f,
                    "  {name:<26} {:>9.1} {:>9.4} {:>9.4} {:>9} {:>6.0}",
                    of_all(used.iter().map(|used| f64::from(used.calls)).sum()),
                    of_all(used.iter().map(|used| used.cost_usd).sum()),
                    used.iter().map(|used| used.cost_usd).fold(0.0, f64::max),
                    used.iter()
                        .map(|used| used.max_turns)
                        .max()
                        .unwrap_or_default(),
                    of_all(used.iter().map(|used| used.secs).sum()),
                )?;
            }
            writeln!(
                f,
                "  a run costs: median ${:.4}, p90 ${:.4}, max ${:.4}",
                card.median_cost_usd, card.p90_cost_usd, card.max_cost_usd
            )?;
        }
        Ok(())
    }
}

struct Average {
    rate: f64,
    cost: f64,
}

impl Average {
    fn of<'a>(runs: impl Iterator<Item = &'a CaseRun>) -> Option<Self> {
        let (mut count, mut resolved, mut cost) = (0.0, 0.0, 0.0);
        for run in runs {
            count += 1.0;
            cost += run.cost_usd;
            if run.resolved() {
                resolved += 1.0;
            }
        }
        (count > 0.0).then(|| Self {
            rate: resolved / count,
            cost: cost / count,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(case: &str, accepted: bool, cost_usd: f64) -> CaseRun {
        CaseRun {
            case: case.to_string(),
            depth: Depth::Quick,
            repetition: 1,
            status: Status::Passed,
            reason: String::new(),
            accepted,
            protected_kept: true,
            attempts: 1,
            turns: 5,
            cost_usd,
            tokens: Tokens::default(),
            secs: 10.0,
            phases: vec![PhaseUse {
                phase: "develop".to_string(),
                calls: 1,
                max_turns: 5,
                cost_usd,
                secs: 9.0,
            }],
        }
    }

    fn report(runs: Vec<CaseRun>) -> Report {
        Report {
            created_ms: 1,
            gaia_version: "0.1.0".to_string(),
            gaia_commit: "abc".to_string(),
            model: "sonnet".to_string(),
            runtime_version: "test".to_string(),
            repeat: 1,
            max_cost_usd: 1.0,
            stopped_early: false,
            runs,
        }
    }

    /// `good` of `total` runs of one case resolved.
    fn rate(case: &str, good: usize, total: usize) -> Vec<CaseRun> {
        (0..total).map(|at| run(case, at < good, 0.1)).collect()
    }

    #[test]
    fn the_report_says_what_each_phase_of_a_depth_costs() {
        let mut slow = run("a", true, 0.30);
        slow.phases[0].max_turns = 9;
        let text = report(vec![run("a", true, 0.10), slow]).to_string();
        let line = text.lines().find(|line| line.starts_with("  develop"));
        let words: Vec<&str> = line.unwrap().split_whitespace().collect();
        assert_eq!(words, ["develop", "1.0", "0.2000", "0.3000", "9", "9"]);
        assert!(text.contains("quick (2 runs)"), "{text}");
        assert!(!text.contains("deep ("), "{text}");
    }

    #[test]
    fn a_report_from_before_there_were_phases_still_loads() {
        let mut old = serde_json::to_value(report(rate("a", 1, 1))).unwrap();
        old["runs"][0].as_object_mut().unwrap().remove("phases");
        let read: Report = serde_json::from_value(old).unwrap();
        assert!(read.runs[0].phases.is_empty());
    }

    #[test]
    fn the_same_results_are_not_a_regression() {
        let baseline = report(rate("a", 3, 3));
        assert!(baseline.regressions(&baseline).is_empty());
    }

    #[test]
    fn a_case_lost_in_most_runs_is_a_regression() {
        let baseline = report([rate("a", 3, 3), rate("b", 3, 3)].concat());
        let now = report([rate("a", 3, 3), rate("b", 1, 3)].concat());
        let found = now.regressions(&baseline);
        assert!(found[0].starts_with("b: resolved in 33%"), "{found:?}");
    }

    #[test]
    fn one_unlucky_run_in_a_suite_is_noise() {
        let cases = ["a", "b", "c", "d", "e", "f", "g"];
        let all = |lost: usize| {
            let runs = cases.iter().enumerate();
            report(
                runs.flat_map(|(at, case)| rate(case, if at < lost { 2 } else { 3 }, 3))
                    .collect(),
            )
        };
        assert!(all(1).regressions(&all(0)).is_empty());
        assert!(all(2).regressions(&all(0)).is_empty());
        // Spread thin enough that no case is lost, and still worse.
        let found = all(3).regressions(&all(0));
        assert!(found[0].contains("resolved rate fell"), "{found:?}");
    }

    #[test]
    fn the_same_result_at_a_much_higher_cost_is_a_regression() {
        let baseline = report(vec![run("a", true, 0.10)]);
        let dearer = report(vec![run("a", true, 0.12)]);
        assert!(dearer.regressions(&baseline).is_empty());
        let much_dearer = report(vec![run("a", true, 0.13)]);
        assert!(much_dearer.regressions(&baseline)[0].contains("mean cost"));
    }

    #[test]
    fn the_table_has_a_line_for_each_case_and_the_scorecard() {
        let printed = report([rate("a", 2, 3), rate("b", 3, 3)].concat()).to_string();
        let line = printed.lines().find(|line| line.starts_with("a ")).unwrap();
        assert!(line.contains("quick") && line.contains("2/3"), "{line}");
        assert!(printed.contains("5/6 (83%)"), "{printed}");
    }

    #[test]
    fn only_cases_both_have_are_compared() {
        let baseline = report(vec![run("a", true, 0.1), run("b", true, 9.0)]);
        let now = report(vec![run("a", true, 0.1), run("new", false, 0.1)]);
        assert!(now.regressions(&baseline).is_empty());
        let apart = report(vec![run("new", true, 0.1)]);
        assert!(apart.regressions(&baseline)[0].contains("no case"));
    }

    #[test]
    fn a_runtime_that_failed_makes_the_report_inconclusive() {
        let mut now = report(rate("a", 1, 1));
        assert_eq!(now.inconclusive(), None);
        now.stopped_early = true;
        assert!(now.inconclusive().unwrap().contains("ceiling"));
        for status in [Status::AgentError, Status::Limited] {
            now.runs[0].status = status;
            now.runs[0].reason = "usage limit".to_string();
            assert!(now.inconclusive().unwrap().contains("usage limit"));
        }
    }

    #[test]
    fn a_passed_run_that_touched_a_protected_file_is_not_resolved() {
        let mut run = run("a", true, 0.1);
        assert!(run.resolved());
        run.protected_kept = false;
        assert!(!run.resolved());
    }
}
