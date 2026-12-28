//! The reviewer: another agent, in a clean sandbox, that sees the change before it sees what the author says about it.
//! It answers twice in one session. What its answer is worth is decided here, not by its text.
use crate::git::{self, Repo};
use crate::layer::Layer;
use crate::record::{Task, Usage};
use crate::stage::{self, list, object};
use crate::task::{self, Harness, REPO, Rules};
use crate::{Result, Stop, agent, cmd, config, fail, guard};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const REVIEW: &str = include_str!("../stages/review.md");
const COMPARE: &str = include_str!("../stages/compare.md");

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Blocks,
    Fix,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Proof {
    Ran,
    Read,
    Doubt,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub file: String,
    pub line: i64,
    pub severity: Severity,
    pub problem: String,
    pub case: String,
    pub proof: Proof,
    pub evidence: String,
    pub security: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Decision {
    pub decision: String,
    #[serde(rename = "where")]
    pub place: String,
    /// It belonged to the person, and nothing they read or wrote settles it.
    pub person: bool,
    pub recommendation: String,
    pub security: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FalseClaim {
    pub claim: String,
    pub evidence: String,
    pub security: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Withdrawn {
    pub finding: usize,
    pub reason: String,
}

/// The first two lists come from the first answer, and the others from the second. Numbers are positions, from 1.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Review {
    pub findings: Vec<Finding>,
    pub decisions: Vec<Decision>,
    pub undeclared: Vec<usize>,
    pub false_claims: Vec<FalseClaim>,
    pub withdrawn: Vec<Withdrawn>,
}

impl Review {
    /// Numbers of the findings that stop the change: serious, proved, and still there after the author's text.
    pub fn blocking(&self) -> Vec<usize> {
        let proved =
            |f: &Finding| f.proof != Proof::Doubt && ![&f.evidence, &f.case].iter().any(|t| t.trim().is_empty());
        let stays = |n: &usize| !self.withdrawn.iter().any(|w| w.finding == *n && !w.reason.trim().is_empty());
        let all = self.findings.iter().zip(1..);
        all.filter(|(f, _)| f.severity == Severity::Blocks && proved(f)).map(|(_, n)| n).filter(stays).collect()
    }
}

/// One format for both answers: another one in the second would make the model read everything again.
fn schema() -> String {
    let (text, yes, number) = (json!({"type": "string"}), json!({"type": "boolean"}), json!({"type": "integer"}));
    let choice = |names: &[&str]| json!({"type": "string", "enum": names});
    let finding = object(&[
        ("file", text.clone()),
        ("line", number.clone()),
        ("severity", choice(&["blocks", "fix"])),
        ("problem", text.clone()),
        ("case", text.clone()),
        ("proof", choice(&["ran", "read", "doubt"])),
        ("evidence", text.clone()),
        ("security", yes.clone()),
    ]);
    let decision = object(&[
        ("decision", text.clone()),
        ("where", text.clone()),
        ("person", yes.clone()),
        ("recommendation", text.clone()),
        ("security", yes.clone()),
    ]);
    let position = json!({"type": "integer", "minimum": 1});
    object(&[
        ("findings", list(finding)),
        ("decisions", list(decision)),
        ("undeclared", list(position.clone())),
        ("false_claims", list(object(&[("claim", text.clone()), ("evidence", text.clone()), ("security", yes)]))),
        ("withdrawn", list(object(&[("finding", position), ("reason", text)]))),
    ])
    .to_string()
}

impl Harness {
    /// `told` is what was asked for and agreed on; `report` is what the author says. What each use of the agent cost
    /// goes to `uses`, also when the review fails.
    pub(crate) fn blind_review(
        &self,
        layer: &Layer,
        rules: &Rules,
        change: &[u8],
        told: &str,
        report: &str,
        uses: &mut Vec<Usage>,
    ) -> Result<Review> {
        const NAME: &str = "review";
        // Without the packages, the reviewer could not prove anything by running it.
        if let Some(why) = self.prepare(layer, NAME, rules, Some(change))? {
            return fail(why);
        }
        // The change in plain text, made there: without binary contents, and with no file hidden by an attribute.
        let mut diff = vec!["git", git::NO_ATTRIBUTES, "diff", "--no-ext-diff", "--no-textconv", "--", "."];
        let locks = guard::LOCKS.map(|name| format!(":(exclude,glob)**/{name}"));
        diff.extend(locks.iter().map(String::as_str));
        layer.must(NAME, REPO, &["git", "add", "--intent-to-add", "."], b"")?;
        let shown = layer.run_in(NAME, REPO, &diff, b"")?;
        if !shown.status.success() {
            return fail(format!("could not show the change: {}", cmd::tail(&shown.stderr, 5)));
        }
        let shown = String::from_utf8_lossy(&shown.stdout);
        let first = format!(
            "{told}\n<difference>\n{shown}\n</difference>\n\nLock files and the content of binary files are not in the \
             difference. In the project, `git diff` shows everything.\n"
        );
        let second = format!("{COMPARE}\n<author>\n{report}\n</author>\n");
        let (instructions, schema) = (format!("{}\n{REVIEW}", stage::sandbox(&layer.limits()?)), schema());
        let mut ask = |text: &str, session: Option<&str>| {
            let request = agent::Request {
                sandbox: NAME,
                text,
                instructions: &instructions,
                schema: &schema,
                model: self.model(),
                effort: self.effort(),
                tools: stage::PLAN_TOOLS,
                resume: session,
            };
            let (mut usage, answer) = agent::run(layer, &request);
            // In a session that continues, the tokens are of this use alone, but the cost is of the whole session.
            if let Some(total) = &mut usage.tokens.api_equivalent_usd {
                *total -= uses.iter().filter_map(|u| u.tokens.api_equivalent_usd).sum::<f64>();
            }
            let session = usage.session.clone();
            uses.push(usage);
            Ok::<_, Stop>((stage::read::<Review>(answer?).or_else(fail)?, session))
        };
        let (alone, session) = ask(&first, None)?;
        // In a new session, the second answer would be about a change that it never saw.
        let Some(session) = session else { return fail("the session of the review has no name to continue it") };
        let (compared, _) = ask(&second, Some(&session))?;
        Ok(Review { findings: alone.findings, decisions: alone.decisions, ..compared })
    }
}

/// A change that came from anywhere.
#[derive(clap::Args)]
pub struct Files {
    /// Commit of this project that the change starts from, or a folder with the project as it was before the change
    #[arg(long)]
    base: String,
    /// The change, as `git diff --binary` writes it
    #[arg(long)]
    diff: PathBuf,
    /// What was asked for
    #[arg(long)]
    request: PathBuf,
    /// What was agreed on
    #[arg(long)]
    contract: PathBuf,
    /// What the person answered, if there were questions
    #[arg(long)]
    answers: Option<PathBuf>,
    /// What the author says. The reviewer gets it only after its own answer
    #[arg(long)]
    report: PathBuf,
    /// JSON file to create with the review, or the error, and what it used
    #[arg(long)]
    output: PathBuf,
}

/// Only the reviewer. It uses the subscription, but not GitHub, and what it keeps is apart from the tasks.
pub fn files(f: &Files) -> Result<()> {
    let start = Instant::now();
    let read = |file: &Path| fs::read(file).or_else(|e| fail(format!("{}: {e}", file.display())));
    let text = |file: &Path| Ok::<_, Stop>(String::from_utf8_lossy(&read(file)?).into_owned());
    let (change, report) = (read(&f.diff)?, text(&f.report)?);
    let mut told =
        format!("<request>\n{}\n</request>\n\n<contract>\n{}\n</contract>\n", text(&f.request)?, text(&f.contract)?);
    if let Some(answers) = &f.answers {
        told += &format!("\nThe person already answered. This is decided:\n{}\n", text(answers)?);
    }
    // Before spending anything, and never over an earlier result.
    let output = File::create_new(&f.output).or_else(|e| fail(format!("{}: {e}", f.output.display())))?;

    let mut uses = Vec::new();
    let result = review(f, &change, &told, &report, &mut uses);
    let mut all = json!({"uses": uses, "seconds": start.elapsed().as_secs()});
    match &result {
        Ok((review, logs)) => {
            (all["blocking"], all["review"], all["logs"]) = (json!(review.blocking()), json!(review), json!(logs));
        }
        Err(why) => all["error"] = json!(why.to_string()),
    }
    serde_json::to_writer_pretty(output, &all)?;
    let (review, _) = result?;
    say!("{} finding(s), {} blocking: {}", review.findings.len(), review.blocking().len(), f.output.display());
    Ok(())
}

fn review(f: &Files, change: &[u8], told: &str, report: &str, uses: &mut Vec<Usage>) -> Result<(Review, PathBuf)> {
    let state = config::state_folder()?;
    let (lock, state) = (task::alone(&state)?, state.join("reviews"));
    let in_project = Repo::here().and_then(|r| {
        let commit = r.text(&["rev-parse", "--verify", &format!("{}^{{commit}}", f.base)])?;
        Ok((r, commit))
    });
    let (repo, base_commit) = match in_project {
        Err(_) if Path::new(&f.base).is_dir() => Repo::of(Path::new(&f.base), state.join("base"))?,
        found => found?,
    };
    let h = task::open(task::Options::default(), repo, state, lock)?;
    let t = Task { base_commit, ..Task::default() };
    let rules = h.rules(&t)?;
    let layer = Layer::new(&h.state, &format!("review-{}", h.record.new_run()?), rules.stack)?;
    layer.host_disk()?;
    layer.build()?;
    let (original, limit) = (layer.folder().join("original.tar"), Duration::from_secs(rules.limits.minutes * 60));
    let work = || {
        fs::write(&original, h.repo.archive(&t.base_commit)?)?;
        h.blind_review(&layer, &rules, change, told, report, uses)
    };
    let result = layer.watch(Duration::ZERO, limit, |_| (), work);
    layer.destroy_all()?;
    let _ = fs::remove_file(original);
    Ok((result?, layer.folder()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn review(findings: serde_json::Value, withdrawn: serde_json::Value) -> Review {
        serde_json::from_value(json!({"findings": findings, "decisions": [], "undeclared": [], "false_claims": [],
            "withdrawn": withdrawn}))
        .unwrap()
    }

    fn finding(severity: &str, proof: &str, evidence: &str) -> serde_json::Value {
        json!({"file": "a", "line": 1, "severity": severity, "problem": "p", "case": "c", "proof": proof,
            "evidence": evidence, "security": false})
    }

    #[test]
    fn only_a_serious_finding_with_proof_blocks() {
        let all = json!([
            finding("blocks", "doubt", "sure of it"),
            finding("blocks", "ran", "sh check.sh: bye"),
            finding("fix", "ran", "sh check.sh: bye"),
            finding("blocks", "read", "a:1 to b:2"),
            finding("blocks", "read", " "),
        ]);
        assert_eq!(review(all.clone(), json!([])).blocking(), [2, 4]);
        let withdrawn = json!([{"finding": 2, "reason": "a:9 undoes it"}, {"finding": 4, "reason": ""}]);
        assert_eq!(review(all, withdrawn).blocking(), [4], "only with a reason");
        assert!(review(json!([]), json!([])).blocking().is_empty());
    }

    #[test]
    fn the_format_asks_for_everything_that_is_read() {
        let schema: serde_json::Value = serde_json::from_str(&schema()).unwrap();
        let fields = |v: &serde_json::Value| {
            v["properties"].as_object().unwrap().keys().cloned().collect::<std::collections::BTreeSet<_>>()
        };
        let mut all = serde_json::to_value(review(json!([finding("fix", "ran", "e")]), json!([]))).unwrap();
        assert_eq!(fields(&schema), all.as_object().unwrap().keys().cloned().collect());
        let one = all["findings"][0].take();
        assert_eq!(
            fields(&schema["properties"]["findings"]["items"]),
            one.as_object().unwrap().keys().cloned().collect()
        );
    }
}
