//! What the session of a card is told, and the names of what it does.
//!
//! A card is one session on one model: it writes the acceptance criteria,
//! the change and a test for each criterion, and is told what failed until
//! the repository's checks pass. Then the same session writes the text of the
//! pull request. Every call to it is named by a [`Phase`] in the log, the
//! store and the commits.
//!
//! Cards used to go through a phase of their own for each workflow skill. The
//! names of those phases stay, because cards that stopped in one are kept in
//! the queue and go on in the single session.

use serde::{Deserialize, Serialize};

use crate::config::Language;
use crate::guard::Ownership;

/// Written by its name in the log, as `name` gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Scope,
    Audit,
    Architect,
    /// The first call of the session, which makes the change.
    Develop,
    #[serde(rename = "check_verify")]
    Verify,
    /// A call that corrects the change, in the same session.
    Debug,
    Test,
    #[serde(rename = "check_review")]
    Review,
    /// The call that writes the text of the pull request.
    Document,
    Sync,
}

/// The documents of a repository. The session changes one only when the card
/// names it, so that a card about code leaves the project's record alone.
const DOCUMENTS: [&str; 8] = [
    "docs/scope/**",
    "docs/specs/**",
    "docs/reviews/**",
    "**/AGENTS.md",
    "**/CLAUDE.md",
    "CHANGELOG.md",
    "docs/releases/**",
    "docs/postmortems/**",
];

impl Phase {
    /// Its name in the log.
    pub fn name(self) -> &'static str {
        match self {
            Phase::Scope => "scope",
            Phase::Audit => "audit",
            Phase::Architect => "architect",
            Phase::Develop => "develop",
            Phase::Verify => "check_verify",
            Phase::Debug => "debug",
            Phase::Test => "test",
            Phase::Review => "check_review",
            Phase::Document => "document",
            Phase::Sync => "sync",
        }
    }

    /// Whether it writes source or tests, so that the checks must pass after it.
    pub fn writes_code(self) -> bool {
        matches!(self, Phase::Develop | Phase::Debug | Phase::Test)
    }

    /// Whether it decided what to build, before any code was written. A card
    /// that stopped there has no session that knows the code.
    pub fn designs(self) -> bool {
        matches!(self, Phase::Scope | Phase::Audit | Phase::Architect)
    }

    /// How its commit starts; empty for the change itself.
    pub fn label(self) -> &'static str {
        match self {
            Phase::Debug => "Fix: ",
            _ => "",
        }
    }

    /// What it may change. `named` is what the card names: a person asked for
    /// those files, so whoever writes the code may change or create them.
    /// What writes no code changes nothing.
    pub fn ownership(self, named: &[&str]) -> Ownership {
        if !self.writes_code() {
            return Ownership {
                only: Some(Vec::new()),
                ..Ownership::default()
            };
        }
        Ownership {
            only: None,
            except: DOCUMENTS.iter().map(|glob| glob.to_string()).collect(),
            also: named.iter().map(|path| path.to_string()).collect(),
        }
    }
}

/// What a card goes through: its session, and then the text of its pull
/// request.
pub fn plan() -> Vec<Phase> {
    vec![Phase::Develop, Phase::Document]
}

/// What the session is told ahead of the context pack.
pub fn preamble(checks: &[String]) -> String {
    let commands: Vec<String> = checks.iter().map(|check| format!("- `{check}`")).collect();
    format!(
        "You work alone and unattended on one task in a git worktree. No person can answer \
         during this run and the AskUserQuestion tool does not exist: where you would ask, \
         decide, and say what you decided in your final message.\n\n\
         - Do not commit, push, fetch or open a pull request. Gaia commits for you.\n\
         - Do not look for, offer or install skills, MCP servers or packages.\n\
         - The project's documents ({documents}) are not yours to change unless the task names \
         them: a change to one is undone.\n\
         - Change only files inside the current folder. Reading outside it, and the network, are \
         closed: a refusal is final, so work without what it refused instead of looking for a \
         way around. Scratch files go in `$TMPDIR`.\n\
         - Nobody types into a program here. Give it its input in the command, or `</dev/null`: \
         one that waits for input hangs until the command times out.\n\
         - Keep the final message short.\n\n\
         The task is done when every one of these commands passes, in this order:\n{commands}",
        documents = DOCUMENTS.map(|glob| format!("`{glob}`")).join(", "),
        commands = commands.join("\n")
    )
}

/// The first prompt of a session: the task, and the short contract that
/// takes the place of the workflow skills.
pub fn session(task: &str) -> String {
    format!(
        "Task:\n{task}\n\n\
         Before you change any code, list the acceptance criteria the task implies as `AC-1`, \
         `AC-2`..., each one something a test can observe. Where the task leaves something open, \
         decide it and say so in the list. Then make the complete change, leaving nothing out \
         and no placeholder behind, and pin each criterion with a test that names it (`AC-1`) in \
         its name or in a comment. Use the test framework the repository has, and extend a test \
         that exists rather than repeat it."
    )
}

/// How many of the files the change has no test for are named to the session.
const UNTESTED_SHOWN: usize = 20;

/// What the session is asked, once, when its change passed with no test.
pub fn tests(untested: &[String]) -> String {
    let mut files: Vec<String> = untested
        .iter()
        .take(UNTESTED_SHOWN)
        .map(|path| format!("- `{path}`"))
        .collect();
    if untested.len() > UNTESTED_SHOWN {
        files.push(format!("- and {} more", untested.len() - UNTESTED_SHOWN));
    }
    format!(
        "The commands pass and the change is committed, but it adds and changes no test. It \
         changed this code:\n{}\n\n\
         Pin each acceptance criterion you listed with a test that names it, where this project \
         keeps its tests, and run them. If no test can observe this change, say why in one \
         sentence and change nothing.",
        files.join("\n")
    )
}

/// What the session is asked once the change passed and is committed.
pub fn pull_request(language: Language) -> String {
    format!(
        "The change passed every command and is committed. Now write the text of its pull \
         request: the title on the first line, without a `#`, an empty line, and the body. The \
         body says what changed and why, lists the acceptance criteria with the test that pins \
         each, and says that the project's own checks pass. Who reads it knows of no factory: do \
         not mention one, nor a tool, and do not sign. Change no file. Your reply is used as it \
         is, so make it nothing but that text.{language}",
        language = match language {
            Language::En => "",
            Language::Pt =>
                " Write the title in English, and the whole body, with its headings, in \
                 Brazilian Portuguese. Names in the code stay as they are.",
        }
    )
}

/// The same, to a new session that has not seen the change.
pub fn pull_request_anew(task: &str, base: &str, language: Language) -> String {
    format!(
        "Task:\n{task}\n\nThe change for it is everything since {base}: `git log {base}..HEAD` \
         and `git diff {base}`. Read it first.\n\n{}",
        pull_request(language)
    )
}

/// What the session that takes a card on from where it stopped is told.
/// `status` and `reason` are how the run before ended; `reply`, what a
/// person answered, if anything; `spec`, the spec an earlier version of Gaia
/// wrote for the card.
pub fn go_on(status: &str, reason: &str, reply: Option<&str>, spec: Option<&str>) -> String {
    let said = |text: &str| format!("The person who reads this card answered:\n\n{text}\n\n");
    let mut text = match (status, reply) {
        ("limited", _) => "The usage limit of the account cut you off, and it is open again. Go \
             on from where you stopped."
            .to_string(),
        ("passed", Some(text)) => format!(
            "The change passed and its pull request is open. {}Make that change in the code, \
             with a test where a test can show it, and nothing else.",
            said(text)
        ),
        ("waiting", None) => "A person approved the spec. Build it.".to_string(),
        (_, Some(text)) => format!(
            "The card stopped: {reason}. {}Go on with that in mind.",
            said(text)
        ),
        (_, None) => format!("The card stopped: {reason}. Go on."),
    };
    if let Some(spec) = spec {
        text.push_str(&format!(
            "\n\nThe spec of this task is `{spec}`: its criteria are the acceptance criteria."
        ));
    }
    text
}

/// What a reviewer may conclude, in the words of the guide of the skill.
/// Cards reviewed before the single session still show it.
pub const REVIEW_VERDICTS: [&str; 4] =
    ["approve", "approve with nits", "changes requested", BLOCKED];
/// The change would do harm.
pub const BLOCKED: &str = "blocked";

pub fn approves(verdict: &str) -> bool {
    REVIEW_VERDICTS[..2].contains(&verdict)
}

/// Where the review of a card is.
pub fn review_path(slug: &str) -> String {
    format!("docs/reviews/{slug}.md")
}

/// The last line `VERDICT: ...` of a message, in lower case.
pub fn verdict(message: &str) -> Option<String> {
    let line = message.lines().rev().find_map(|line| {
        let line = line.trim().trim_matches(['*', '`', '_']);
        line.strip_prefix("VERDICT:")
    })?;
    let verdict = line.trim().trim_matches(['*', '`', '_', '.', '<', '>']);
    (!verdict.is_empty()).then(|| verdict.trim().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: [Phase; 10] = [
        Phase::Scope,
        Phase::Audit,
        Phase::Architect,
        Phase::Develop,
        Phase::Verify,
        Phase::Debug,
        Phase::Test,
        Phase::Review,
        Phase::Document,
        Phase::Sync,
    ];

    #[test]
    fn a_phase_is_written_down_by_its_name_in_the_log() {
        for phase in EVERY {
            let written = serde_json::to_value(phase).unwrap();
            assert_eq!(written, phase.name());
            assert_eq!(serde_json::from_value::<Phase>(written).unwrap(), phase);
        }
    }

    #[test]
    fn a_card_is_one_session_and_then_its_pull_request() {
        let names: Vec<&str> = plan().into_iter().map(Phase::name).collect();
        assert_eq!(names, ["develop", "document"]);
    }

    #[test]
    fn the_request_for_tests_names_the_untested_code_up_to_a_limit() {
        let few = tests(&["src/a.rs".to_string()]);
        assert!(few.contains("- `src/a.rs`"), "{few}");
        assert!(few.contains("change nothing"), "{few}");
        let many: Vec<String> = (0..25).map(|n| format!("src/{n}.rs")).collect();
        let asked = tests(&many);
        assert!(asked.contains("- `src/19.rs`") && !asked.contains("src/20.rs"));
        assert!(asked.contains("- and 5 more"), "{asked}");
    }

    #[test]
    fn the_code_leaves_the_documents_alone_unless_the_card_names_one() {
        let code = Phase::Develop.ownership(&["AGENTS.md"]);
        for (path, foreign) in [
            ("src/a.rs", false),
            ("docs/guide.md", false),
            ("AGENTS.md", false),
            ("web/CLAUDE.md", true),
            ("docs/specs/0001-x.md", true),
            ("docs/reviews/x.md", true),
            ("CHANGELOG.md", true),
        ] {
            let found = code.foreign([path]).unwrap();
            assert_eq!(!found.is_empty(), foreign, "{path}");
        }
        assert_eq!(Phase::Debug.ownership(&[]), Phase::Develop.ownership(&[]));
    }

    #[test]
    fn writing_the_pull_request_changes_no_file() {
        let text = Phase::Document.ownership(&["src/a.rs"]);
        assert_eq!(text.foreign(["src/a.rs"]).unwrap(), ["src/a.rs"]);
    }

    #[test]
    fn the_session_is_told_the_checks_and_asked_for_criteria_and_their_tests() {
        let told = preamble(&["cargo test".to_string()]);
        assert!(told.contains("No person can answer"));
        assert!(told.ends_with("in this order:\n- `cargo test`"));
        assert!(told.contains("`docs/specs/**`"));
        let asked = session("Cut slugs");
        assert!(asked.starts_with("Task:\nCut slugs\n"));
        assert!(asked.contains("acceptance criteria"));
        assert!(asked.contains("a test that names it (`AC-1`)"));
    }

    #[test]
    fn the_pull_request_is_asked_for_in_the_language_of_the_config() {
        let asked = "in Brazilian Portuguese";
        assert!(!pull_request(Language::En).contains(asked));
        assert!(pull_request(Language::Pt).contains(asked));
        let anew = pull_request_anew("Cut slugs", "abc123", Language::En);
        assert!(anew.contains("`git diff abc123`"), "{anew}");
    }

    #[test]
    fn going_on_says_why_it_stopped_what_was_answered_and_the_spec() {
        let text = go_on(
            "checks_failed",
            "`cargo test` failed",
            Some("Use 42."),
            None,
        );
        assert!(text.contains("`cargo test` failed") && text.contains("Use 42."));
        assert!(go_on("limited", "", None, None).contains("usage limit"));
        let approved = go_on("waiting", "", None, Some("docs/specs/0001-x.md"));
        assert!(approved.contains("approved") && approved.contains("docs/specs/0001-x.md"));
        assert!(go_on("passed", "", Some("Rename it."), None).contains("pull request is open"));
    }

    #[test]
    fn a_verdict_is_the_last_one_said_whatever_dresses_it() {
        assert_eq!(verdict("VERDICT: PASS").unwrap(), "pass");
        assert_eq!(
            verdict("I will say VERDICT: X\nVERDICT: FAIL\n\n**VERDICT: PASS**\n").unwrap(),
            "pass"
        );
        assert_eq!(
            verdict("VERDICT: `Approve with nits`.").unwrap(),
            "approve with nits"
        );
        assert_eq!(verdict("all good"), None);
        assert_eq!(verdict("VERDICT:"), None);
    }
}
