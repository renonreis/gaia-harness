//! The phases a card goes through: which ones, on which model, what each may
//! change and what it is told.
//!
//! A phase is one workflow skill in a session of its own. What passes from
//! one to the next is in files and commits, never in a conversation. The
//! skills were written for a person at the keyboard, so each gets the answers
//! that person would give, and ends in something Gaia can check.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::{Config, Depth, Language, Models};
use crate::guard::Ownership;
use crate::skills::PREFIX;
use crate::spec::Spec;

/// Written by its name in the log, as `name` gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Scope,
    Audit,
    Architect,
    Develop,
    #[serde(rename = "check_verify")]
    Verify,
    Debug,
    Test,
    #[serde(rename = "check_review")]
    Review,
    Document,
    Sync,
}

/// The documents of a repository and the phases that write them. A file that
/// is in no list is source or test.
const DOCUMENTS: [(&[&str], &[Phase]); 5] = [
    (&["docs/scope/**"], &[Phase::Scope, Phase::Sync]),
    (&["docs/specs/**"], &[Phase::Architect]),
    (&["docs/reviews/**"], &[Phase::Review]),
    (
        &["**/AGENTS.md", "**/CLAUDE.md"],
        &[Phase::Audit, Phase::Sync],
    ),
    (
        &["CHANGELOG.md", "docs/releases/**", "docs/postmortems/**"],
        &[Phase::Document],
    ),
];

impl Phase {
    /// Its name in the log, and its key in `routing.models`.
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

    pub fn skill(self) -> &'static str {
        match self {
            Phase::Verify | Phase::Review => "check",
            other => other.name(),
        }
    }

    pub fn model(self, models: &Models) -> &str {
        match self {
            Phase::Scope => &models.scope,
            Phase::Audit => &models.audit,
            Phase::Architect => &models.architect,
            Phase::Develop => &models.develop,
            Phase::Verify => &models.check_verify,
            Phase::Debug => &models.debug,
            Phase::Test => &models.test,
            Phase::Review => &models.check_review,
            Phase::Document => &models.document,
            Phase::Sync => &models.sync,
        }
    }

    /// Whether it writes source or tests, so that the checks must pass after it.
    pub fn writes_code(self) -> bool {
        matches!(self, Phase::Develop | Phase::Debug | Phase::Test)
    }

    /// Whether it decides things that facts from the web could change.
    pub fn designs(self) -> bool {
        matches!(self, Phase::Scope | Phase::Architect)
    }

    /// How its commit starts; empty for the change itself.
    pub fn label(self) -> &'static str {
        match self {
            Phase::Develop => "",
            Phase::Scope => "Scope: ",
            Phase::Audit => "Context: ",
            Phase::Architect => "Spec: ",
            Phase::Verify => "Verify: ",
            Phase::Debug => "Fix: ",
            Phase::Test => "Test: ",
            Phase::Review => "Review: ",
            Phase::Document => "Document: ",
            Phase::Sync => "Sync: ",
        }
    }

    /// What it may change. `named` is what the card names: a person asked for
    /// those files, so whoever writes the code may change or create them.
    pub fn ownership(self, named: &[&str]) -> Ownership {
        let globs = |keep: &dyn Fn(&[Phase]) -> bool| -> Vec<String> {
            let lists = DOCUMENTS.iter().filter(|(_, owners)| keep(owners));
            lists
                .flat_map(|(globs, _)| globs.iter().map(|glob| glob.to_string()))
                .collect()
        };
        if self.writes_code() {
            return Ownership {
                only: None,
                except: globs(&|_| true),
                also: named.iter().map(|path| path.to_string()).collect(),
            };
        }
        Ownership {
            only: Some(globs(&|owners| owners.contains(&self))),
            ..Ownership::default()
        }
    }
}

/// The phases of a card, in order. `Debug` is not among them: it runs when
/// something fails.
///
/// A repository that has its rules written down needs no audit, and one that
/// keeps no scope gets none for a single card.
pub fn plan(depth: Depth, config: &Config, dir: &Path) -> Vec<Phase> {
    let mut phases = match depth {
        Depth::Quick => vec![Phase::Develop, Phase::Verify, Phase::Document],
        Depth::Standard => vec![
            Phase::Architect,
            Phase::Develop,
            Phase::Verify,
            Phase::Test,
            Phase::Document,
        ],
        Depth::Deep => vec![
            Phase::Scope,
            Phase::Audit,
            Phase::Architect,
            Phase::Develop,
            Phase::Verify,
            Phase::Test,
            Phase::Review,
            Phase::Document,
            Phase::Sync,
        ],
    };
    phases.retain(|phase| match phase {
        Phase::Scope => dir.join("docs/scope").is_dir(),
        Phase::Audit => !dir.join("AGENTS.md").is_file(),
        Phase::Review => config.review.enabled,
        _ => true,
    });
    phases
}

/// The name the workflow skills have for a depth. It tells them how much
/// process a feature deserves.
fn tier(depth: Depth) -> &'static str {
    match depth {
        Depth::Quick => "Alpha",
        Depth::Standard => "Beta",
        Depth::Deep => "GA",
    }
}

/// What every phase is told ahead of the context pack.
pub fn preamble(checks: &[String], depth: Depth, phase: Phase) -> String {
    let commands: Vec<String> = checks.iter().map(|check| format!("- `{check}`")).collect();
    let about = if phase.writes_code() {
        "The task is done when every one of these commands passes, in this order:"
    } else {
        // Each of them would otherwise build and test what it did not change.
        "The factory runs these commands after every change to the code, and they pass on what \
         is here. You change no code, so there is no need to run them again:"
    };
    format!(
        "You are one phase of an unattended factory, at work on one task in a git worktree. No \
         person can answer during this run and the AskUserQuestion tool does not exist.\n\n\
         - Where a skill tells you to ask, offer, confirm or wait for the engineer, take the \
         option the skill itself recommends and go on. Never end the run on a question.\n\
         - Say each decision taken that way in one line under the heading `Assumptions`: in the \
         file the skill writes, or in your final message if it writes none.\n\
         - Files have owners. Change only those of your phase: a change to another is undone.\n\
         - Do not commit, push, fetch or open a pull request. The factory commits for you, and \
         the worktree is fresh: skip the skill's checks for a remote or for a teammate's work.\n\
         - Do not look for, offer or install skills, MCP servers or packages.\n\
         - Change only files inside the current folder. Reading outside it, and the network, are \
         closed: a refusal is final, so work without what it refused instead of looking for a \
         way around. Scratch files go in `$TMPDIR`.\n\
         - Nobody types into a program here. Give it its input in the command, or `</dev/null`: \
         one that waits for input hangs until the command times out.\n\
         - Project documents live under `docs/`. The workflow tier of this task is `{tier}`.\n\
         - The helper subagents are called `{PREFIX}:scout` and `{PREFIX}:researcher`. This is a \
         small job for most tasks: read the files yourself unless there are many.\n\
         - Keep the final message short: what the next phase or a reviewer needs, no more.\n\n\
         {about}\n{commands}",
        tier = tier(depth),
        commands = commands.join("\n")
    )
}

/// What a phase needs to know about the card.
pub struct Brief<'a> {
    pub task: &'a str,
    pub depth: Depth,
    /// The commit the card started from.
    pub base: &'a str,
    /// Names the files a phase writes for this card.
    pub slug: &'a str,
    pub spec: Option<&'a Spec>,
    /// Whether this design may search the web.
    pub web_search: bool,
    /// Whether the repository keeps a changelog.
    pub changelog: bool,
    /// The model that wrote the code, for the reviewer.
    pub author: &'a str,
    /// Whether an earlier review sent the change back.
    pub reviewed: bool,
    /// Of the description of the pull request.
    pub language: Language,
}

impl Brief<'_> {
    /// The text that follows the name of the skill.
    pub fn prompt(&self, phase: Phase) -> String {
        let task = format!("Task:\n{}", self.task);
        let diff = format!(
            "The change is everything since {base}: `git log {base}..HEAD` and `git diff {base}`. \
             There is no other base branch to compare with.",
            base = self.base
        );
        let spec = match self.spec {
            Some(spec) => format!(
                "The spec is `{}`, with the criteria {}.",
                spec.path,
                spec.criteria.join(", ")
            ),
            None => "No spec governs this task: the text above is all there is.".to_string(),
        };
        match phase {
            Phase::Scope => format!(
                "{task}\n\nEnroll this one feature in the existing scope. Design and build are \
                 for other phases."
            ),
            Phase::Audit => "Write the root `AGENTS.md`, and the `CLAUDE.md` that points to it, \
                 from the code that is here. This is an existing codebase."
                .to_string(),
            Phase::Architect => format!(
                "{task}\n\nWrite one spec for it in `docs/specs/`, for another agent to build \
                 from. Give it a size that fits the task: a small change gets a short single file. \
                 Number the acceptance criteria `AC-1`, `AC-2`..., each one observable and each \
                 following from the task; where the task leaves something open, decide it and say \
                 so. Accept the spec yourself and leave `**Status**: Proposed`: the factory moves \
                 it. {references} {cross_check} Write no code, and do not enroll the task in the \
                 scope.",
                references = if self.web_search {
                    "Search the web only for a fact that would change the decision."
                } else {
                    "There is no web: no landscape check, no tool discovery, no references."
                },
                cross_check = if self.depth == Depth::Deep {
                    "Have the spec cross checked by another model and apply the fixes you would \
                     recommend."
                } else {
                    "Skip the cross check."
                }
            ),
            Phase::Develop => format!(
                "{task}\n\n{spec} {gate} Make the complete change, leaving nothing out. {tests} Do \
                 not write a `verify.md`, tick boxes or move a status.",
                gate = if self.spec.is_some() {
                    "Build all of it."
                } else {
                    "The spec gate is settled: no decision is owed to anyone, so choose what the \
                     task leaves open and build."
                },
                tests = if self.depth == Depth::Quick {
                    "No other phase writes tests: add those the repository's rules ask for."
                } else {
                    "Another phase writes the tests of the new behavior; keep the existing ones \
                     passing."
                }
            ),
            Phase::Verify => format!(
                "verify\n{task}\n\n{spec} {diff}\n\nDo not stop at \
                 reading the code: run the program itself, or call the library from a \
                 scratch file, and watch what it does. Change no file and tick no box.{tests}\n\n\
                 End your final message with {criteria}a last line that is exactly `VERDICT: \
                 PASS`, `VERDICT: FAIL` or `VERDICT: BLOCKED`. FAIL is for what you saw go wrong, \
                 and then say how to see it again. BLOCKED is for what cannot be exercised here.",
                tests = if self.depth == Depth::Quick {
                    ""
                } else {
                    " The tests of the new behavior come in the next phase: that they are missing \
                     is not a failure, even where the spec asks for them."
                },
                criteria = if self.spec.is_some() {
                    "one line for each criterion, such as `AC-1: met` with the evidence, and "
                } else {
                    ""
                }
            ),
            Phase::Test => format!(
                "{task}\n\n{spec} {diff} It is committed already, so take its files as your scope. \
                 Use the test framework the repository has and write no `test-preferences.json`. \
                 {trace} Do not repeat a test that exists: extend it. Run the suite, and leave it \
                 passing unless a test shows a real bug in the change. Move no status.",
                trace = if self.spec.is_some() {
                    "Pin every criterion that can be pinned, and name it (`AC-1`) in the title or \
                     in a comment of its test. Name in the final message the ones that cannot."
                } else {
                    "Pin the behavior the task asks for."
                }
            ),
            Phase::Review => format!(
                "review\n{task}\n\n{spec} {diff}\n\nYou are the reviewer: you run on another model \
                 than the author ({author}) and have seen none of its work. So skip the choice of \
                 a model and start no subagent: read `review-agent-prompt.md` and \
                 `review-guide.md` of the skill and do the review yourself. The test signal is \
                 `configured`. Write the findings to `{path}`, and nothing \
                 else.{again}\n\nEnd your final message with a last line that is exactly `VERDICT: ` and \
                 the verdict of the guide.",
                author = self.author,
                path = review_path(self.slug),
                again = if self.reviewed {
                    " That file holds an earlier review, which the author has answered in the \
                     code. Judge for yourself whether each finding is settled, review the whole \
                     change as it is now, and replace the file with what still holds."
                } else {
                    ""
                }
            ),
            Phase::Document => format!(
                "pr\n{task}\n\n{spec} {diff}{changelog}\n\nWrite the pull request text only: do \
                 not run `gh`. Say that the commands above pass, as the project's own checks. Who \
                 reads it knows of no factory: do not mention one, nor a tool, and do not sign. \
                 Your final message is used as it is, so make it nothing but the \
                 title on the first line, without a `#`, an empty line and the body.{language}",
                language = match self.language {
                    Language::En => "",
                    Language::Pt =>
                        " Write the title in English, and the whole body, with its headings, in \
                         Brazilian Portuguese. Names in the code stay as they are.",
                },
                changelog = if self.changelog {
                    " First run the `changelog` type of this skill and add the entry to \
                     `CHANGELOG.md`; then this one."
                } else {
                    ""
                }
            ),
            Phase::Sync => format!(
                "{diff} Keep `AGENTS.md` true to it, and the scope if there is one. Changing \
                 nothing is a good result. The factory moves the status of specs: leave them."
            ),
            // Told what failed instead.
            Phase::Debug => task,
        }
    }
}

/// What a reviewer may conclude, in the words of the guide of the skill.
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

/// What the session that wrote the code is told when the reviewer sends it
/// back. The review is read from its file, so nothing of it is lost.
pub fn answer_review(slug: &str) -> String {
    format!(
        "Someone on another model reviewed the change. Read `{}` and settle every blocker and \
         major finding in the code, with a test for each one that a test can show. Settle a minor \
         one when that is small and clearly right. Where the reviewer is wrong, keep the behavior \
         and say why in a comment at that place: the next reviewer reads the code, not this \
         conversation. Do not change the review, and do nothing it did not ask for.",
        review_path(slug)
    )
}

/// What the session that takes a card on from where it stopped is told.
/// `status` and `reason` are how the run before ended; `reply`, what a
/// person answered, if anything.
pub fn go_on(status: &str, reason: &str, reply: Option<&str>) -> String {
    let said = |text: &str| format!("The person who reads this card answered:\n\n{text}\n\n");
    match (status, reply) {
        ("limited", _) => "The usage limit of the account cut you off, and it is open again. Go \
             on with your part from where you stopped."
            .to_string(),
        ("waiting", Some(text)) => format!(
            "{}Revise the spec with that. Keep its `**Status**: Proposed`, and say in your final \
             message what changed.",
            said(text)
        ),
        ("passed", Some(text)) => format!(
            "The change passed and its pull request is open. {}Make that change in the code, \
             with a test where a test can show it, and nothing else.",
            said(text)
        ),
        (_, Some(text)) => format!(
            "The card stopped: {reason}. {}Go on with your part with that in mind.",
            said(text)
        ),
        (_, None) => format!("The card stopped: {reason}. Go on with your part."),
    }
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
    use crate::testing::write;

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

    fn brief<'a>(spec: Option<&'a Spec>) -> Brief<'a> {
        Brief {
            task: "Cut slugs",
            depth: Depth::Standard,
            base: "abc123",
            slug: "cut-slugs",
            spec,
            web_search: false,
            changelog: false,
            author: "sonnet",
            reviewed: false,
            language: Language::En,
        }
    }

    #[test]
    fn a_phase_is_written_down_by_its_name_in_the_log() {
        for phase in EVERY {
            let written = serde_json::to_value(phase).unwrap();
            assert_eq!(written, phase.name());
            assert_eq!(serde_json::from_value::<Phase>(written).unwrap(), phase);
        }
    }

    #[test]
    fn each_depth_adds_phases_to_the_one_before() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "AGENTS.md", "Rules.\n");
        let mut config = Config::parse("checks = [\"true\"]").unwrap();
        let names = |depth, config: &Config| -> Vec<&str> {
            let phases = plan(depth, config, dir.path());
            phases.into_iter().map(Phase::name).collect()
        };
        assert_eq!(
            names(Depth::Quick, &config),
            ["develop", "check_verify", "document"]
        );
        assert_eq!(
            names(Depth::Standard, &config),
            ["architect", "develop", "check_verify", "test", "document"]
        );
        let deep = names(Depth::Deep, &config);
        assert_eq!(
            deep,
            [
                "architect",
                "develop",
                "check_verify",
                "test",
                "check_review",
                "document",
                "sync"
            ]
        );
        config.review.enabled = false;
        assert!(!names(Depth::Deep, &config).contains(&"check_review"));
    }

    #[test]
    fn a_deep_card_audits_a_repository_without_rules_and_keeps_a_scope_that_exists() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "docs/scope/scope.md", "# Scope\n");
        let config = Config::parse("checks = [\"true\"]").unwrap();
        let phases = plan(Depth::Deep, &config, dir.path());
        assert_eq!(phases[..2], [Phase::Scope, Phase::Audit]);
    }

    #[test]
    fn every_document_has_an_owner_and_the_code_phases_own_the_rest() {
        let foreign = |phase: Phase, path: &str| {
            let ownership = phase.ownership(&[]);
            !ownership.foreign([path]).unwrap().is_empty()
        };
        for (path, owners) in [
            ("src/a.rs", "develop debug test"),
            ("docs/guide.md", "develop debug test"),
            ("docs/specs/0001-x/index.md", "architect"),
            ("docs/reviews/x.md", "check_review"),
            ("docs/scope/scope.md", "scope sync"),
            ("AGENTS.md", "audit sync"),
            ("web/CLAUDE.md", "audit sync"),
            ("CHANGELOG.md", "document"),
        ] {
            let owning: Vec<&str> = EVERY
                .into_iter()
                .filter(|phase| !foreign(*phase, path))
                .map(Phase::name)
                .collect();
            assert_eq!(owning.join(" "), owners, "{path}");
        }
    }

    #[test]
    fn a_document_the_card_names_may_be_changed_with_the_code() {
        let ownership = Phase::Develop.ownership(&["AGENTS.md"]);
        assert!(ownership.foreign(["AGENTS.md"]).unwrap().is_empty());
        let design = Phase::Architect.ownership(&["src/a.rs"]);
        assert_eq!(design.foreign(["src/a.rs"]).unwrap(), ["src/a.rs"]);
    }

    #[test]
    fn the_criteria_of_the_spec_reach_who_builds_verifies_and_tests() {
        let spec = Spec {
            path: "docs/specs/0001-x.md".to_string(),
            criteria: vec!["AC-1".to_string(), "AC-2".to_string()],
        };
        for phase in [Phase::Develop, Phase::Verify, Phase::Test, Phase::Review] {
            let prompt = brief(Some(&spec)).prompt(phase);
            assert!(prompt.contains("docs/specs/0001-x.md"), "{prompt}");
            assert!(prompt.contains("AC-1, AC-2"), "{prompt}");
        }
        assert!(brief(None).prompt(Phase::Develop).contains("No spec"));
    }

    #[test]
    fn only_who_changes_code_is_told_to_make_the_checks_pass() {
        let checks = ["cargo test".to_string()];
        let told = |phase| preamble(&checks, Depth::Deep, phase);
        assert!(told(Phase::Develop).contains("when every one of these commands passes"));
        assert!(told(Phase::Architect).contains("no need to run them again"));
        assert!(told(Phase::Review).ends_with("- `cargo test`"));
        assert!(told(Phase::Review).contains("tier of this task is `GA`"));
    }

    #[test]
    fn tests_that_are_still_to_come_do_not_fail_the_verification() {
        let mut brief = brief(None);
        assert!(
            brief
                .prompt(Phase::Verify)
                .contains("come in the next phase")
        );
        brief.depth = Depth::Quick;
        assert!(
            !brief
                .prompt(Phase::Verify)
                .contains("come in the next phase")
        );
    }

    #[test]
    fn the_description_is_asked_for_in_the_language_of_the_config() {
        let mut brief = brief(None);
        let asked = "in Brazilian Portuguese";
        assert!(!brief.prompt(Phase::Document).contains(asked));
        brief.language = Language::Pt;
        assert!(brief.prompt(Phase::Document).contains(asked));
        assert!(!brief.prompt(Phase::Develop).contains(asked));
    }

    #[test]
    fn the_mode_of_a_skill_comes_first() {
        for (phase, mode) in [
            (Phase::Verify, "verify\n"),
            (Phase::Review, "review\n"),
            (Phase::Document, "pr\n"),
        ] {
            assert!(brief(None).prompt(phase).starts_with(mode));
        }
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
