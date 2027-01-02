//! What each stage of the agent receives and returns. The instructions are in `stages/`, separate from the code, to be
//! easy to change.
use crate::config::Effective;
use crate::git::Changed;
use crate::guard::{self, Risk};
use crate::record::{Question, Task};
use crate::{Result, cmd, keep};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

const PLAN: &str = include_str!("../stages/plan.md");
const PLAN_OUTPUT: &str = include_str!("../stages/plan-output.md");
const EXECUTE: &str = include_str!("../stages/execute.md");
const SANDBOX: &str = include_str!("../stages/sandbox.md");
pub const ADJUST: &str = include_str!("../stages/adjust.md");

/// Planning reads and runs commands; whatever it changes is thrown away.
pub const PLAN_TOOLS: &str = "Bash,Read";
/// Reviewing only reads and searches. The last two have to be named: some builds of Claude Code leave them out by default.
pub const REVIEW_TOOLS: &str = "Read,Grep,Glob";
pub const EXECUTE_TOOLS: &str = "Bash,Read,Edit,Write";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Contract {
    /// The text the person reads.
    pub contract: String,
    pub risk: Risk,
    pub criteria: Vec<String>,
    pub files: Vec<String>,
    pub docs: Vec<String>,
    pub docs_reason: String,
    pub questions: Vec<Asked>,
    pub rollback: String,
    pub success_signal: String,
    /// Changed lines that the plan estimates. `None` in a contract from an earlier version.
    pub lines: Option<u64>,
    /// How to split the task, if it looks too large.
    #[serde(default)]
    pub parts: Vec<Part>,
}

/// A part of a task that looks too large, ready to become an issue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Part {
    pub title: String,
    pub text: String,
}

impl Contract {
    /// What the person reads. The documents come from the list that the change is compared with, because the text may
    /// name only their folder.
    pub fn shown(&self) -> String {
        let docs = self.docs.iter().map(|d| cmd::name(d)).collect::<Vec<_>>().join(", ");
        let docs = if docs.is_empty() { docs } else { format!("\n\nDocuments that have to change: {docs}") };
        format!("{}{docs}", self.contract.trim())
    }

    /// The same text for whoever carries it out, with every path that the change is compared with.
    pub fn to_carry_out(&self) -> String {
        let files = self.files.iter().map(|f| format!("- {f}\n")).collect::<String>();
        let docs = self.docs.iter().map(|d| format!("- {d}\n")).collect::<String>();
        let docs = if docs.is_empty() { "- none\n".into() } else { docs };
        format!("{}\n\nFiles that may change:\n{files}\nDocuments that have to change:\n{docs}", self.contract.trim())
    }

    /// Every suggested part, whole, for the person to copy.
    pub fn parts(&self) -> String {
        let all = self.parts.len();
        let part = |(p, n): (&Part, usize)| format!("Part {n} of {all}: {}\n\n{}", p.title.trim(), p.text.trim());
        self.parts.iter().zip(1..).map(part).collect::<Vec<_>>().join("\n\n")
    }

    /// What the person is asked when the estimate is over the number.
    pub fn about_size(&self, split_above: u64) -> String {
        let titles: String = self
            .parts
            .iter()
            .zip(1..)
            .map(|(p, n)| format!("\n  {n}. {}", p.title.trim().replace('\n', " ")))
            .collect();
        format!(
            "This task looks too large: the plan estimates {} changed lines, and `split_above` is {split_above}. Split it \
             into these parts, or go on whole?{titles}",
            self.lines.unwrap_or_default()
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Asked {
    pub question: String,
    pub recommendation: String,
}

/// The record may have reports from earlier versions, with `proofs` and `proof_notes`: what is not here is ignored.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub title: String,
    pub summary: String,
    pub criteria: Vec<Proof>,
    pub decisions: Vec<String>,
    pub unplanned: Vec<Unplanned>,
    /// For the person, not for the pull request: one of them may be a security problem.
    pub findings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Proof {
    pub criterion: String,
    pub test: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Unplanned {
    pub path: String,
    pub reason: String,
}

/// What the record keeps as text, read back.
impl Task {
    pub fn contract(&self) -> Result<Contract> {
        Ok(serde_json::from_str(self.contract.as_deref().unwrap_or_default())?)
    }

    pub fn contract_text(&self) -> Option<String> {
        self.contract().ok().map(|c| c.contract)
    }

    pub fn findings(&self) -> Vec<String> {
        self.report().map(|r| r.findings).unwrap_or_default()
    }

    pub fn report(&self) -> Result<Report> {
        Ok(serde_json::from_str(self.report.as_deref().unwrap_or_default())?)
    }

    pub fn change(&self, state: &Path) -> Result<Option<Vec<u8>>> {
        let Some(run) = &self.change_run else { return Ok(None) };
        let file = state.join("runs").join(run).join(keep::CHANGE);
        // An attempt may have changed nothing, and there is nothing to apply then.
        Ok(if file.is_file() { Some(fs::read(file)?).filter(|d| !d.is_empty()) } else { None })
    }
}

pub(crate) fn object(fields: &[(&str, Value)]) -> Value {
    let names: Vec<&str> = fields.iter().map(|f| f.0).collect();
    let fields: serde_json::Map<String, Value> = fields.iter().map(|(n, v)| (n.to_string(), v.clone())).collect();
    json!({"type": "object", "properties": fields, "required": names, "additionalProperties": false})
}

pub(crate) fn list(item: Value) -> Value {
    json!({"type": "array", "items": item})
}

pub fn contract_schema() -> String {
    let text = json!({"type": "string"});
    object(&[
        ("contract", text.clone()),
        ("risk", json!({"type": "string", "enum": ["low", "medium", "high"]})),
        ("criteria", list(text.clone())),
        ("files", list(text.clone())),
        ("docs", list(text.clone())),
        ("docs_reason", text.clone()),
        ("questions", list(object(&[("question", text.clone()), ("recommendation", text.clone())]))),
        ("rollback", text.clone()),
        ("success_signal", text.clone()),
        ("lines", json!({"type": "integer"})),
        ("parts", list(object(&[("title", text.clone()), ("text", text)]))),
    ])
    .to_string()
}

pub fn report_schema() -> String {
    let text = json!({"type": "string"});
    object(&[
        ("title", text.clone()),
        ("summary", text.clone()),
        ("criteria", list(object(&[("criterion", text.clone()), ("test", text.clone())]))),
        ("decisions", list(text.clone())),
        ("unplanned", list(object(&[("path", text.clone()), ("reason", text.clone())]))),
        ("findings", list(text)),
    ])
    .to_string()
}

pub fn plan_instructions(
    limits: Effective,
    split_above: u64,
    language: Option<&str>,
    standards: &str,
    preferences: &str,
) -> String {
    let mut all = format!("{PLAN}\n{PLAN_OUTPUT}")
        .replace("@LINES@", &limits.lines.to_string())
        .replace("@SPLIT@", &split_above.to_string());
    if let Some(language) = language {
        all += &format!("\n**Language of the contract:** {language}, whatever the language of the request.\n");
    }
    if !standards.is_empty() {
        all += &format!("\n# The owner's standards\n{standards}");
    }
    if !preferences.is_empty() {
        all += &format!("\n# The owner's preferences\n{preferences}\n");
    }
    all
}

pub fn execute_instructions(language: &str, limits: Effective, checks: &[String], standards: &str) -> String {
    let checks: String = checks.iter().map(|c| format!("- `{c}`\n")).collect();
    let mut all = format!(
        "{EXECUTE}\n## This project\nLanguage of the pull request: {language}.\nThe change may have at most {} added and \
         removed lines, tests and documents included. A larger one is refused.\nThe full list, which runs after you \
         finish:\n{checks}",
        limits.lines
    );
    if !standards.is_empty() {
        all += &format!("\n# The owner's standards\n{standards}");
    }
    all
}

/// The limits come from the layer that creates the sandbox, so that the text never says something else.
pub fn sandbox([cpus, memory, disk]: &[String; 3]) -> String {
    let disk = match disk.parse::<u64>() {
        Ok(mb) if mb > 0 && mb.is_multiple_of(1024) => format!("{} GB", mb / 1024),
        _ => format!("{disk} MB"),
    };
    SANDBOX.replace("@CPUS@", cpus).replace("@MEMORY@", memory).replace("@DISK@", &disk)
}

/// Tells whoever reviews an adjustment what the texts about it are.
pub const ADJUSTED: &str = "\nThe pull request of this request is already open, and the person asked for what is in \
    <adjustment>. It wins over the request and over <earlier_contract> where they differ. The contract and the \
    difference are about the adjustment alone.\n";

/// The request goes in as text to be read, delimited, because anyone may have written part of it.
pub fn request(title: &str, body: &str, contract: Option<&str>, questions: &[Question], feedback: &str) -> String {
    let mut all = format!("<request>\n# {title}\n\n{body}\n</request>\n");
    if let Some(contract) = contract {
        all += &format!("\n<contract>\n{contract}\n</contract>\n");
    }
    let answers: String = questions.iter().filter_map(Question::told).collect();
    if !answers.is_empty() {
        all += &format!("\nThe person already answered. This is decided, so do not ask it again:\n{answers}");
    }
    if !feedback.is_empty() {
        all += &format!("\n<what_to_fix>\n{feedback}\n</what_to_fix>\n");
    }
    all
}

/// Goes with the request when the agent starts from what an attempt that was cut had written.
pub const UNFINISHED: &str = "
<unfinished>
An earlier attempt was cut in the middle, by something around it. What it had written is already in the project, not
committed: see it with `git status` and `git diff`, and go on from there instead of starting over. Nothing of it was
checked, and the last file may be half written. It may also have code that was broken on purpose to prove a test, such as
`if false`: put it right. What you hand in is all of it, not only what you add now.
</unfinished>
";

pub fn read<T: DeserializeOwned>(answer: Value) -> std::result::Result<T, String> {
    serde_json::from_value(answer).map_err(|e| format!("the answer is not in the expected format: {e}"))
}

/// What is wrong with a contract, in words the agent can act on. `records` is the project's folder of decisions.
pub fn contract_problems(c: &Contract, questions: &[Question], records: Option<&str>) -> Vec<String> {
    let mut all = Vec::new();
    let mut check = |bad: bool, text: &str| {
        if bad {
            all.push(text.to_string());
        }
    };
    check(
        c.contract.trim().is_empty() || c.criteria.is_empty(),
        "the contract needs a text and at least one criterion",
    );
    check(c.files.is_empty(), "`files` is empty: list what will change");
    check(
        c.docs.is_empty() && c.docs_reason.trim().is_empty(),
        "say which documents change, in `docs`, or why none do, in `docs_reason`",
    );
    let high = c.risk == Risk::High;
    check(
        high && (c.rollback.trim().is_empty() || c.success_signal.trim().is_empty()),
        "high risk needs `rollback` and `success_signal`",
    );
    let outside = |p: &String| p.starts_with('/') || p.split('/').any(|part| part == "..");
    check(c.files.iter().chain(&c.docs).any(outside), "paths must be relative to the root of the project");
    // The text is what the person reads: a question that is only there would never be asked.
    let last = c.contract.rsplit("\n## ").next().unwrap_or_default();
    let written = last.lines().any(|l| l.starts_with("1. ") || l.starts_with("1) "));
    check(c.questions.is_empty() && written, "the text has questions that are not in `questions`");
    let answered = questions.iter().any(|q| q.kind == "contract" && q.answer.is_some());
    if let Some(folder) = records.filter(|_| answered) {
        let recorded = c.docs.iter().any(|d| d.starts_with(folder)) || !c.docs_reason.trim().is_empty();
        check(!recorded, &format!("an expensive decision was answered: add its record in {folder} to `docs`"));
    }
    all
}

/// What is missing to ask the person about the size. Nothing is asked up to `split_above`, or if it is `None`.
pub fn size_problems(c: &Contract, split_above: Option<u64>) -> Vec<String> {
    let whole = |p: &Part| !p.title.trim().is_empty() && !p.text.trim().is_empty();
    match (c.lines, split_above) {
        (None, _) => vec!["`lines` is missing: estimate how many lines will change".into()],
        (Some(lines), Some(most)) if lines > most && (c.parts.len() < 2 || !c.parts.iter().all(whole)) => {
            vec![format!(
                "{lines} changed lines are more than {most}: `parts` needs at least two parts, each with a title and a text"
            )]
        }
        _ => vec![],
    }
}

/// What is missing between what was promised and what was written. With any of these, the checks do not even run.
/// `instead`: the person asked for something else after the contract, which may leave a promised document as it was.
pub fn change_problems(c: &Contract, r: &Report, files: &[Changed], instead: bool) -> Vec<String> {
    let mut all = Vec::new();
    let planned: Vec<&str> = c.files.iter().chain(&c.docs).map(|p| p.trim_start_matches("./")).collect();
    for f in files {
        let expected = planned.iter().any(|p| *p == f.path || (p.ends_with('/') && f.path.starts_with(p)));
        let explained = r.unplanned.iter().any(|u| u.path == f.path && !u.reason.trim().is_empty());
        if !expected && !explained {
            all.push(format!(
                "`{}` is not in the contract: undo it or give the reason in `unplanned`",
                cmd::name(&f.path)
            ));
        }
    }
    for d in c.docs.iter().map(|d| d.trim_start_matches("./")) {
        if !instead && !files.iter().any(|f| f.path == d || (d.ends_with('/') && f.path.starts_with(d))) {
            all.push(format!("the contract promised to change the document `{d}`, and it did not change"));
        }
    }
    if r.criteria.len() < c.criteria.len() || r.criteria.iter().any(|p| p.test.trim().is_empty()) {
        all.push(format!("`criteria` needs one line, with its test, for each of the {} criteria", c.criteria.len()));
    }
    all
}

/// What is wrong only in what the agent said about its work.
pub fn report_problems(r: &Report) -> Vec<String> {
    let mut all = Vec::new();
    if let Err(e) = guard::rule("title", &r.title) {
        all.push(format!("`title`: {e}"));
    }
    all
}

/// The pull request, up to what the review adds to it. Only what the agent wrote for it and what the code found out: the
/// contract, the answers about it, the cost and the logs stay on this computer.
pub fn pull_request(issue: u64, c: &Contract, r: &Report, risk: Risk, reasons: &[String]) -> String {
    let cell = |t: &str| t.replace('|', "\\|").replace('\n', " ");
    let section = |title: &str, items: &[String]| match items {
        [] => String::new(),
        _ => format!("\n## {title}\n{}", items.iter().map(|i| format!("- {i}\n")).collect::<String>()),
    };
    let mut all = format!("{}\n\nCloses #{issue}.\n", r.summary.trim());
    // First, so that the person reads what the agent decided before the rest.
    all += &section("Decisions", &r.decisions);
    all += &format!("\n## Risk\n**{risk}** (expected: {})\n\n", c.risk);
    all += &reasons.iter().map(|x| format!("- {x}\n")).collect::<String>();
    all += "\n## Criteria\n| Criterion | Test |\n|---|---|\n";
    all += &r.criteria.iter().map(|p| format!("| {} | {} |\n", cell(&p.criterion), cell(&p.test))).collect::<String>();
    let unplanned: Vec<_> = r.unplanned.iter().map(|u| format!("`{}`: {}", u.path, u.reason)).collect();
    all += &section("Outside the plan", &unplanned);
    all
}

/// The same about an adjustment, to go into a pull request that already has its own text.
pub fn adjustment(c: &Contract, r: &Report, risk: Risk, reasons: &[String]) -> String {
    let all = pull_request(0, c, r, risk, reasons).replacen("\n\nCloses #0.\n", "\n", 1);
    format!("## Adjustment: {}\n{}", r.title, all.replace("\n## ", "\n### "))
}

/// Adds a section at the end of the text of a pull request, or replaces the one with the same name. The rest stays as
/// the person left it.
pub fn add_section(body: &str, name: &str, section: &str) -> String {
    let (start, end) = (format!("<!-- adjustment after {name} -->"), "<!-- end of adjustment -->");
    let new = format!("{start}\n{}\n{end}", section.trim());
    match body.split_once(&start).and_then(|(before, rest)| Some((before, rest.split_once(end)?.1))) {
        Some((before, after)) => format!("{before}{new}{after}"),
        None => format!("{}\n\n{new}\n", body.trim_end()),
    }
}

/// What `scripts/rules.sh protected` looks for in the text of a pull request. Both have to stay the same.
const MARK: &str = "<!-- gaia: protected files -->";
const END_OF_MARK: &str = "\n<!-- end of protected files -->";
/// The CI check that fails while a marked pull request has no approval, and the label with which the person gives it.
pub const APPROVAL_CHECK: &str = "protected";
pub const APPROVAL_LABEL: &str = "protected-approved";

pub fn is_marked(body: &str) -> bool {
    body.contains(MARK)
}

/// Puts these protected files at the top of the text of a pull request, next to the ones that are already there. The
/// rest stays as it was.
pub fn marked(body: &str, files: &[String]) -> String {
    if files.is_empty() {
        return body.into();
    }
    let parts = body.split_once(MARK).and_then(|(before, rest)| {
        let (list, after) = rest.split_once(END_OF_MARK)?;
        Some((list, format!("{before}{}", after.trim_start_matches('\n'))))
    });
    let (list, rest) = parts.unwrap_or_else(|| ("", body.into()));
    let mut lines: Vec<String> = list.lines().filter(|l| l.starts_with("- `")).map(String::from).collect();
    for f in files {
        // The agent chose the name, which must not end the code and become a mention or a link.
        let line = format!("- `{}`", f.replace('`', "'"));
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    format!(
        "{MARK}\n## Protected files\nNobody was asked about these files before this was sent. Read what changes in them, and \
         then add the label `{APPROVAL_LABEL}`. A new commit, an edit or another label takes the approval away: remove the \
         label and add it again.\n\n{}{END_OF_MARK}\n\n{rest}",
        lines.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract() -> Contract {
        serde_json::from_value(json!({"contract": "# T\n\n## Questions\nNone.", "risk": "low", "criteria": ["a"],
            "files": ["src/a.rs", "tests/"], "docs": ["README.md"], "docs_reason": "", "questions": [],
            "rollback": "", "success_signal": "", "lines": 400}))
        .unwrap()
    }

    fn report() -> Report {
        serde_json::from_value(
            json!({"title": "feat: a", "summary": "S", "criteria": [{"criterion": "a", "test": "t"}],
            "decisions": [], "unplanned": [], "findings": []}),
        )
        .unwrap()
    }

    fn file(path: &str) -> Changed {
        Changed { path: path.into(), status: 'M', mode: "100644".into(), added: 1, removed: 0, binary: false }
    }

    fn answered() -> Vec<Question> {
        let (id, answer) = (1, Some("yes".to_string()));
        let (question, recommendation) = ("Q?".into(), "R".into());
        vec![Question { id, kind: "contract".into(), question, recommendation, answer, images: false }]
    }

    #[test]
    fn a_contract_says_which_documents_change_or_why_none_do() {
        assert_eq!(contract_problems(&contract(), &[], None), Vec::<String>::new());
        let none = Contract { docs: vec![], ..contract() };
        assert_eq!(contract_problems(&none, &[], None).len(), 1);
        let reason = Contract { docs_reason: "internal".into(), ..none };
        assert!(contract_problems(&reason, &[], None).is_empty());
    }

    #[test]
    fn high_risk_needs_a_way_back_and_a_sign_of_success() {
        let high = Contract { risk: Risk::High, ..contract() };
        assert_eq!(contract_problems(&high, &[], None).len(), 1);
        let complete = Contract { rollback: "a".into(), success_signal: "b".into(), ..high };
        assert!(contract_problems(&complete, &[], None).is_empty());
    }

    #[test]
    fn every_document_is_named_for_the_person_and_for_the_agent() {
        assert!(contract().shown().ends_with("\n\nDocuments that have to change: README.md"), "{}", contract().shown());
        let all = contract().to_carry_out();
        assert!(
            all.ends_with("change:\n- src/a.rs\n- tests/\n\nDocuments that have to change:\n- README.md\n"),
            "{all}"
        );
        let none = Contract { docs: vec![], ..contract() };
        assert_eq!(none.shown(), none.contract);
        assert!(none.to_carry_out().ends_with("have to change:\n- none\n"));
    }

    #[test]
    fn a_contract_over_the_number_needs_the_parts_to_suggest() {
        let part = |title: &str, text: &str| Part { title: title.into(), text: text.into() };
        assert!(size_problems(&contract(), Some(400)).is_empty(), "up to the number, nothing is asked");
        let large = Contract { lines: Some(401), ..contract() };
        for parts in [vec![], vec![part("A", "Do A.")], vec![part("A", "Do A."), part("B", " ")]] {
            assert_eq!(size_problems(&Contract { parts, ..large.clone() }, Some(400)).len(), 1);
        }
        assert!(size_problems(&large, None).is_empty(), "the person already answered");
        let split = Contract { parts: vec![part("A", "Do A."), part("B", "Do B.")], ..large };
        assert!(size_problems(&split, Some(400)).is_empty());
        assert_eq!(split.parts(), "Part 1 of 2: A\n\nDo A.\n\nPart 2 of 2: B\n\nDo B.");
        // Without the estimate, nobody knows if the person has to be asked.
        assert_eq!(size_problems(&Contract { lines: None, ..contract() }, None).len(), 1);
    }

    #[test]
    fn a_question_only_in_the_text_is_noticed() {
        let hidden = Contract { contract: "# T\n\n## Questions\n1. Delete? **I recommend:** no.".into(), ..contract() };
        assert_eq!(contract_problems(&hidden, &[], None).len(), 1);
    }

    #[test]
    fn an_answered_decision_becomes_a_record() {
        assert_eq!(contract_problems(&contract(), &answered(), Some("docs/adr/")).len(), 1);
        assert!(contract_problems(&contract(), &answered(), None).is_empty(), "the project keeps no records");
        let recorded = Contract { docs: vec!["docs/adr/0010-a.md".into()], ..contract() };
        assert!(contract_problems(&recorded, &answered(), Some("docs/adr/")).is_empty());
    }

    #[test]
    fn a_report_of_an_earlier_version_is_still_read() {
        let without = serde_json::to_value(report()).unwrap();
        let mut with = without.clone();
        with["proofs"] = json!([{"test": "t", "broken": "wrote bye", "failed": "f"}]);
        with["proof_notes"] = json!(["only text"]);
        for old in [without, with] {
            // As the record keeps it: text.
            let old: Report = serde_json::from_str(&old.to_string()).unwrap();
            assert_eq!(report_problems(&old), Vec::<String>::new());
            let body = pull_request(1, &contract(), &old, Risk::Low, &[]);
            assert!(body.contains("| a | t |") && !body.contains("Proof"), "{body}");
            assert!(!body.contains("wrote bye") && !body.contains("only text"), "{body}");
        }
    }

    #[test]
    fn writing_asks_for_targeted_tests_and_not_for_broken_code() {
        let limits = Effective { minutes: 1, attempts: 1, lines: 1 };
        let told = execute_instructions("English", limits, &[], "").split_whitespace().collect::<Vec<_>>().join(" ");
        for part in ["at least one test for each criterion", "`cargo test <filter>`", "Never run `cargo clean`."] {
            assert!(told.contains(part), "{part}\n{told}");
        }
        assert_eq!(told.matches("cargo clean").count(), 1, "only to forbid it: {told}");
        let told = told.to_lowercase();
        for part in ["broke", "break", "on purpose", "without your change", "cache", "see it fail", "`proof"] {
            assert!(!told.contains(part), "{part}\n{told}");
        }
        assert!(!report_schema().contains("proof"), "{}", report_schema());
    }

    #[test]
    fn an_adjustment_is_added_to_the_text_of_the_pull_request_only_once() {
        let first = adjustment(&contract(), &report(), Risk::High, &["r".into()]);
        assert!(
            first.starts_with("## Adjustment: feat: a\nS\n\n### Risk\n**high** (expected: low)\n\n- r\n"),
            "{first}"
        );
        assert!(!first.contains("Closes") && !first.contains("\n## "), "{first}");
        let body = add_section("Written by hand.\n", "abc", &first);
        assert!(
            body.starts_with("Written by hand.\n\n<!-- adjustment after abc -->\n## Adjustment: feat: a\n"),
            "{body}"
        );
        let body = add_section(&format!("{body}\nA note."), "abc", "second");
        assert!(body.contains("\nsecond\n") && !body.contains("feat: a") && body.ends_with("A note."), "{body}");
        let body = add_section(&body, "def", "third");
        assert!(body.contains("second") && body.ends_with("third\n<!-- end of adjustment -->\n"), "{body}");
    }

    #[test]
    fn the_protected_files_are_at_the_top_and_each_one_only_once() {
        let files = |all: &[&str]| all.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        assert_eq!(marked("Text.\n", &[]), "Text.\n");
        let first = marked("Text.\n", &files(&["scripts/a.sh"]));
        assert!(
            first.starts_with(MARK)
                && first.ends_with("\n\n- `scripts/a.sh`\n<!-- end of protected files -->\n\nText.\n")
        );
        assert!(is_marked(&first) && !is_marked("Text.\n"));
        assert_eq!(marked(&first, &files(&["scripts/a.sh"])), first, "the same");
        assert_eq!(marked(&first, &[]), first, "the mark stays");
        // The person wrote above it.
        let second = marked(&format!("Note.\n\n{first}"), &files(&["scripts/b.sh"]));
        assert!(second.starts_with(MARK) && second.ends_with("-->\n\nNote.\n\nText.\n"), "{second}");
        assert!(
            second.contains("\n- `scripts/a.sh`\n- `scripts/b.sh`\n") && second.matches(MARK).count() == 1,
            "{second}"
        );
        // A name cannot end the list or the code.
        let odd = marked("Text.", &files(&["scripts/<!-- end of protected files -->`@x`"]));
        assert!(
            odd.contains("-->'@x'`\n<!-- end") && marked(&odd, &files(&["scripts/b.sh"])).contains("'@x'`\n- `"),
            "{odd}"
        );
    }

    fn decided() -> Report {
        let unplanned = vec![Unplanned { path: "src/b.rs".into(), reason: "needed".into() }];
        Report { decisions: vec!["first".into(), "second".into()], unplanned, ..report() }
    }

    #[test]
    fn the_decisions_come_before_the_risk() {
        assert_eq!(
            pull_request(1, &contract(), &decided(), Risk::High, &["r".into()]),
            "S\n\nCloses #1.\n\n## Decisions\n- first\n- second\n\n## Risk\n**high** (expected: low)\n\n- r\n\n\
             ## Criteria\n| Criterion | Test |\n|---|---|\n| a | t |\n\n## Outside the plan\n- `src/b.rs`: needed\n"
        );
    }

    #[test]
    fn the_decisions_of_an_adjustment_come_before_its_risk() {
        let text = adjustment(&contract(), &decided(), Risk::High, &["r".into()]);
        assert_eq!(
            text,
            "## Adjustment: feat: a\nS\n\n### Decisions\n- first\n- second\n\n### Risk\n**high** (expected: low)\n\n\
             - r\n\n### Criteria\n| Criterion | Test |\n|---|---|\n| a | t |\n\n\
             ### Outside the plan\n- `src/b.rs`: needed\n"
        );
        let before = pull_request(1, &contract(), &decided(), Risk::Low, &[]);
        let body = add_section(&before, "abc", &text);
        assert!(body.starts_with(before.trim_end()), "what was there stays as it was: {body}");
    }

    #[test]
    fn without_decisions_there_is_no_title_for_them() {
        let none = Report { decisions: vec![], ..decided() };
        assert_eq!(
            pull_request(1, &contract(), &none, Risk::High, &["r".into()]),
            "S\n\nCloses #1.\n\n## Risk\n**high** (expected: low)\n\n- r\n\n\
             ## Criteria\n| Criterion | Test |\n|---|---|\n| a | t |\n\n## Outside the plan\n- `src/b.rs`: needed\n"
        );
        assert_eq!(
            adjustment(&contract(), &none, Risk::High, &["r".into()]),
            "## Adjustment: feat: a\nS\n\n### Risk\n**high** (expected: low)\n\n- r\n\n\
             ### Criteria\n| Criterion | Test |\n|---|---|\n| a | t |\n\n### Outside the plan\n- `src/b.rs`: needed\n"
        );
    }

    #[test]
    fn the_change_has_to_be_what_was_promised() {
        let ok = [file("src/a.rs"), file("tests/a.rs"), file("README.md")];
        assert_eq!(change_problems(&contract(), &report(), &ok, false), Vec::<String>::new());
        assert_eq!(report_problems(&report()), Vec::<String>::new());
        assert_eq!(
            change_problems(&contract(), &report(), &ok[..2], false).len(),
            1,
            "document promised and not changed"
        );
        assert!(change_problems(&contract(), &report(), &ok[..2], true).is_empty(), "the person asked for it");
        let extra = [&ok[..], &[file("src/b.rs")]].concat();
        assert_eq!(change_problems(&contract(), &report(), &extra, false).len(), 1, "file outside the plan");
        assert_eq!(change_problems(&contract(), &report(), &extra, true).len(), 1, "the rest is still compared");
        let reason = Unplanned { path: "src/b.rs".into(), reason: "needed".into() };
        let explained = Report { unplanned: vec![reason], ..report() };
        assert!(change_problems(&contract(), &explained, &extra, false).is_empty());
    }

    #[test]
    fn each_criterion_needs_a_test() {
        let ok = [file("README.md")];
        let missing = Report { criteria: vec![], ..report() };
        assert_eq!(change_problems(&contract(), &missing, &ok, false).len(), 1);
        let unnamed = Proof { criterion: "a".into(), test: " ".into() };
        let unnamed = Report { criteria: vec![unnamed], ..report() };
        assert_eq!(change_problems(&contract(), &unnamed, &ok, false).len(), 1);
    }
}
