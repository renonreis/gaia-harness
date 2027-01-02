//! The project's configuration (`gaia.toml`, seen by everyone) and the personal one (`~/.config/gaia`, optional).
//!
//! Preferences: the project wins. Safety: the most restrictive wins. A project may ask for a domain, but only the
//! person allows it, and it may lower a limit but not raise it.
use crate::{Kind, Result, Stop, fail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs, io};

pub const MODEL_DOMAIN: &str = "api.anthropic.com";
const MODEL: &str = "claude-opus-5-6";
const EFFORT: &str = "medium";

#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// Agent, checks and review, all attempts together.
    pub minutes: Option<u64>,
    /// How many times the code may be written before giving up.
    pub attempts: Option<u64>,
    /// Added and removed lines in the pull request.
    pub lines: Option<u64>,
}

impl Limits {
    fn lower(self, other: Self) -> Self {
        let min = |a: Option<u64>, b: Option<u64>| a.into_iter().chain(b).min();
        Self {
            minutes: min(self.minutes, other.minutes),
            attempts: min(self.attempts, other.attempts),
            lines: min(self.lines, other.lines),
        }
    }
}

/// When the person is asked about what the project protects. What `gaia` protects by itself is always asked about before.
#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AskProtected {
    /// Before the change is sent.
    #[default]
    Sending,
    /// In the pull request, where a check holds the merge.
    Merge,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    /// Branch the work starts from and the pull request goes to. Without it, the default branch.
    pub base: Option<String>,
    /// Language of commits and pull requests. Without it, English.
    pub language: Option<String>,
    /// Commands that have to pass, in order.
    pub checks: Vec<String>,
    /// CI checks that compare images. When only these fail, the person looks at them, not the agent.
    pub visual_checks: Vec<String>,
    /// Whether a pull request may end without any CI check, in a project that has none. It never excuses a check that is
    /// required, visual or on the list.
    pub allow_no_ci_checks: bool,
    /// Domains the project needs, besides the model and the packages.
    pub domains: Vec<String>,
    /// Paths that make any change high risk.
    pub sensitive: Vec<String>,
    /// Paths that are not sent without asking, besides the ones `gaia` already protects.
    pub protected: Vec<String>,
    /// When the person is asked about the files in `protected`.
    pub ask_protected: AskProtected,
    pub limits: Limits,
}

/// Who does the work of a step. Everything that writes code is the same one, also when it goes back to be written again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role {
    Plan,
    Write,
    Review,
}

impl Role {
    /// `stage` is the one of the task, as it is in the record.
    pub fn of(stage: &str) -> Self {
        match stage {
            "plan" => Self::Plan,
            "review" => Self::Review,
            _ => Self::Write,
        }
    }
}

/// The agent of one role. What is not set comes from the general options.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Agent {
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Personal {
    /// Of every role that does not have its own.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub plan: Agent,
    pub write: Agent,
    pub review: Agent,
    /// Language of the contract and its questions. Without it, the language of the issue.
    pub contract_language: Option<String>,
    /// Label that marks an issue as ready. Without it, `ready`.
    pub ready_label: Option<String>,
    pub allow_domains: Vec<String>,
    /// Command that receives the warning as its last argument.
    pub notify: Vec<String>,
    /// Folders of the projects whose issues `gaia queue` takes. Without any, it does not start.
    pub projects: Vec<String>,
    pub limits: Limits,
    /// Of each sandbox. Only here: the computer is of the person, not of the project.
    pub cpus: Option<u32>,
    pub memory: Option<String>,
    #[serde(skip)]
    pub folder: Option<PathBuf>,
}

/// CPUs and memory of each sandbox. What is not set is the default of the layer.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Size {
    pub cpus: Option<String>,
    pub memory: Option<String>,
}

fn parse<T: for<'a> Deserialize<'a>>(text: &str, origin: &str) -> Result<T> {
    toml::from_str(text).or_else(|e| fail(format!("{origin}: {e}")))
}

impl Project {
    /// `text` comes from the base commit, never from the worktree: the agent must not change its own rules.
    pub fn parse(text: Option<&str>, rust: bool) -> Result<Self> {
        let mut p: Self = parse(text.unwrap_or_default(), "gaia.toml")?;
        if p.checks.is_empty() && rust {
            p.checks =
                ["cargo fmt --check", "cargo clippy --locked --all-targets -- -D warnings", "cargo test --locked"]
                    .map(String::from)
                    .to_vec();
        }
        if p.checks.is_empty() {
            return fail("no checks: list the commands that have to pass under `checks` in gaia.toml");
        }
        Ok(p)
    }
}

impl Personal {
    /// Without the folder, everything works with neutral defaults.
    pub fn load(folder: Option<PathBuf>) -> Result<Self> {
        let Some(folder) = folder.filter(|f| f.is_dir()) else {
            return Ok(Self::default());
        };
        let mut p: Self = match fs::read_to_string(folder.join("config.toml")) {
            Ok(text) => parse(&text, "config.toml")?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => return fail(format!("config.toml: {e}")),
        };
        if p.cpus == Some(0) {
            return fail("config.toml: `cpus` has to be 1 or more: zero would be no limit");
        }
        if let Some(memory) = p.memory.as_ref().filter(|m| !is_memory(m)) {
            return fail(format!(
                "config.toml: `memory` has to be a whole number above zero with g or m, such as \"6g\", and not {memory:?}"
            ));
        }
        // The layer would put its own default in the place of an empty one, and the record would not have it.
        for (table, model, effort) in [
            ("", &p.model, &p.effort),
            ("plan.", &p.plan.model, &p.plan.effort),
            ("write.", &p.write.model, &p.write.effort),
            ("review.", &p.review.model, &p.review.effort),
        ] {
            for (name, value) in [("model", model), ("effort", effort)] {
                if value.as_ref().is_some_and(|v| v.trim().is_empty()) {
                    return fail(format!("config.toml: `{table}{name}` is empty: take it out to use the default"));
                }
            }
        }
        p.folder = Some(folder);
        Ok(p)
    }

    /// The model and the effort of this role.
    pub fn agent(&self, role: Role) -> (&str, &str) {
        let own = match role {
            Role::Plan => &self.plan,
            Role::Write => &self.write,
            Role::Review => &self.review,
        };
        (
            own.model.as_deref().or(self.model.as_deref()).unwrap_or(MODEL),
            own.effort.as_deref().or(self.effort.as_deref()).unwrap_or(EFFORT),
        )
    }

    /// `GAIA_CPUS` and `GAIA_MEMORY` come first. The layer checks them, because it can also be used without `gaia`.
    pub fn size(&self) -> Size {
        let set = |name: &str| env::var(name).ok().filter(|v| !v.is_empty());
        Size {
            cpus: set("GAIA_CPUS").or(self.cpus.map(|n| n.to_string())),
            memory: set("GAIA_MEMORY").or(self.memory.clone()),
        }
    }

    /// What the owner already decided, whatever the project. It goes to the agent that plans.
    pub fn preferences(&self) -> Result<String> {
        let file = self.folder.as_ref().map(|f| f.join("preferences.md")).filter(|f| f.is_file());
        Ok(file.map(fs::read_to_string).transpose()?.unwrap_or_default().trim().to_string())
    }

    /// The owner's standards for the stacks this project uses. The agent does not get the others.
    pub fn standards(&self, stacks: &[&str]) -> Result<String> {
        let mut all = String::new();
        for stack in stacks {
            let Some(folder) = &self.folder else { break };
            let file = folder.join("golden-paths").join(format!("{stack}.md"));
            if file.is_file() {
                all += &format!("\n{}\n", fs::read_to_string(file)?.trim());
            }
        }
        Ok(all)
    }
}

fn is_memory(text: &str) -> bool {
    let number = text.strip_suffix(['g', 'm']).unwrap_or_default();
    (1..=9).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit()) && !number.starts_with('0')
}

/// What is left after putting together the defaults, the person, the project and the command line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effective {
    pub minutes: u64,
    pub attempts: u64,
    pub lines: u64,
}

pub fn limits(personal: Limits, project: Limits, command: Limits) -> Effective {
    // The person may raise their own defaults; the project and the command line can only lower them.
    let owner = Limits {
        minutes: personal.minutes.or(Some(45)),
        attempts: personal.attempts.or(Some(3)),
        lines: personal.lines.or(Some(750)),
    };
    let l = owner.lower(project).lower(command);
    Effective { minutes: l.minutes.unwrap_or(0), attempts: l.attempts.unwrap_or(0), lines: l.lines.unwrap_or(0) }
}

/// The domains the sandbox opens. One the person did not allow stops the task instead of being left out silently.
pub fn domains(personal: &Personal, project: &Project) -> Result<String> {
    for d in &project.domains {
        let valid = d.contains('.') && d.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c));
        if !valid || d.starts_with('.') {
            return fail(format!("invalid domain in gaia.toml: {d:?}"));
        }
        if !personal.allow_domains.contains(d) {
            return Err(Stop::Waiting(
                Kind::Other,
                format!(
                    "the project asks for access to {d}. To allow it, add it to `allow_domains` in your config.toml"
                ),
            ));
        }
    }
    Ok([&[MODEL_DOMAIN.to_string()][..], &project.domains].concat().join(" "))
}

fn home(rest: &str) -> Option<PathBuf> {
    env::var_os("HOME").map(|h| Path::new(&h).join(rest))
}

pub fn personal_folder() -> Option<PathBuf> {
    env::var_os("GAIA_CONFIG").map(PathBuf::from).or_else(|| home(".config/gaia"))
}

/// Between two looks at something on GitHub.
pub fn poll() -> Duration {
    let set = std::env::var("GAIA_POLL_MS").ok().and_then(|v| v.parse().ok());
    Duration::from_millis(set.unwrap_or(20_000))
}

/// Between two copies of what the agent is writing.
pub fn copy_every() -> Duration {
    let set = std::env::var("GAIA_COPY_MS").ok().and_then(|v| v.parse().ok());
    Duration::from_millis(set.unwrap_or(60_000))
}

/// How long to wait for another `gaia` that is using the same clone.
pub fn clone_patience() -> Duration {
    let set = std::env::var("GAIA_CLONE_MS").ok().and_then(|v| v.parse().ok());
    Duration::from_millis(set.unwrap_or(300_000))
}

/// A shorter time for each step, only for the tests: with the real agent, nothing but the limits of the person counts.
pub fn step_time(fake_agent: bool) -> Option<Duration> {
    only_in_tests(std::env::var("GAIA_STEP_MS").ok(), fake_agent)
}

fn only_in_tests(set: Option<String>, fake_agent: bool) -> Option<Duration> {
    set.filter(|_| fake_agent)?.parse().ok().map(Duration::from_millis)
}

/// How long the disk of a sandbox may go without an answer. This computer's is another check, and does not stop.
pub fn disk_patience() -> Duration {
    let set = std::env::var("GAIA_DISK_PATIENCE_MS").ok().and_then(|v| v.parse().ok());
    Duration::from_millis(set.unwrap_or(30_000))
}

/// How long `gaia stop` waits. After half of it, a `gaia` that did not end by itself is forced to.
pub fn stop_patience() -> Duration {
    let set = std::env::var("GAIA_STOP_MS").ok().and_then(|v| v.parse().ok());
    Duration::from_millis(set.unwrap_or(120_000))
}

pub fn state_folder() -> Result<PathBuf> {
    match env::var_os("GAIA_STATE").map(PathBuf::from).or_else(|| home(".local/state/gaia")) {
        Some(p) => Ok(p),
        None => fail("HOME is not set, so there is nowhere to keep the record"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minutes(minutes: u64) -> Limits {
        Limits { minutes: Some(minutes), ..Limits::default() }
    }

    #[test]
    fn without_configuration_the_default_limits_apply() {
        let none = Limits::default();
        assert_eq!(limits(none, none, none), Effective { minutes: 45, attempts: 3, lines: 750 });
    }

    #[test]
    fn only_the_person_can_raise_a_limit() {
        let none = Limits::default();
        assert_eq!(limits(none, minutes(90), minutes(90)).minutes, 45);
        assert_eq!(limits(minutes(60), none, none).minutes, 60);
        assert_eq!(limits(minutes(60), minutes(20), minutes(10)).minutes, 10);
    }

    #[test]
    fn a_domain_needs_the_project_and_the_person() {
        let project = |text: &str| Project::parse(Some(&format!("checks = [\"true\"]\n{text}")), false).unwrap();
        let (none, asks) = (project(""), project("domains = [\"example.com\"]"));
        let allows = Personal { allow_domains: vec!["example.com".into()], ..Personal::default() };
        assert_eq!(domains(&allows, &none).unwrap(), MODEL_DOMAIN);
        assert!(matches!(domains(&Personal::default(), &asks), Err(Stop::Waiting(..))));
        assert_eq!(domains(&allows, &asks).unwrap(), "api.anthropic.com example.com");
        for wrong in ["*", ".com", "a.com b.com", "com"] {
            let asks = project(&format!("domains = [\"{wrong}\"]"));
            assert!(matches!(domains(&allows, &asks), Err(Stop::Failed(_))), "{wrong}");
        }
    }

    #[test]
    fn only_a_fake_agent_gets_a_shorter_time() {
        let set = || Some("4000".to_string());
        assert_eq!(only_in_tests(set(), true), Some(Duration::from_secs(4)));
        assert_eq!((only_in_tests(set(), false), only_in_tests(None, true)), (None, None));
    }

    #[test]
    fn a_size_that_would_be_no_limit_is_refused() {
        for good in ["6g", "512m", "10g"] {
            assert!(is_memory(good), "{good}");
        }
        for wrong in ["", "g", "0g", "00m", "06g", "-1g", "1.5g", "6", "6 g", "6gb", "6t", "9999999999g", "٣g"] {
            assert!(!is_memory(wrong), "{wrong}");
        }
        for option in ["cpus = 4", "memory = \"6g\""] {
            assert!(Project::parse(Some(option), true).is_err(), "a project does not choose it: {option}");
        }
    }

    #[test]
    fn a_project_without_checks_or_with_an_unknown_option_is_refused() {
        assert!(Project::parse(None, true).unwrap().checks[0].starts_with("cargo"));
        assert!(Project::parse(None, false).is_err());
        assert!(Project::parse(Some("check = [\"true\"]"), true).is_err(), "a typo must not be ignored");
    }
}
