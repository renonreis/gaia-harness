//! The reviewer: another agent, in a clean sandbox, that sees the change before it sees what the author says about it.
//! It answers twice in one session. What its answer is worth is decided here, not by its text.
use crate::stage::{list, object};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const REVIEW: &str = include_str!("../stages/review.md");
pub const COMPARE: &str = include_str!("../stages/compare.md");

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
pub fn schema() -> String {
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
