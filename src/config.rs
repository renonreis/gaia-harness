//! `gaia.toml`: the per-repository configuration of the factory.
//!
//! Unknown keys are rejected so a typo fails loudly instead of silently
//! falling back to a default.

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::{guard, routing};

pub const FILE_NAME: &str = "gaia.toml";
/// Each card builds the project in a worktree of its own, on one machine.
const MAX_PARALLEL: usize = 16;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Commands that define "done". Run in order inside the worktree; the
    /// first failure stops the run.
    pub checks: Vec<String>,
    /// Commands run before the checks on every attempt; failures are ignored.
    #[serde(default)]
    pub fixes: Vec<String>,
    /// How many times the agent may try to make the checks pass.
    #[serde(default = "default_max_attempts")]
    pub max_attempts: u32,
    #[serde(default)]
    pub budget: Budget,
    #[serde(default)]
    pub agent: Agent,
    #[serde(default)]
    pub routing: Routing,
    #[serde(default)]
    pub queue: Queue,
    #[serde(default)]
    pub guard: Guard,
    #[serde(default)]
    pub sandbox: Sandbox,
    #[serde(default)]
    pub review: Review,
    #[serde(default)]
    pub telemetry: Telemetry,
    #[serde(default)]
    pub hillclimb: Hillclimb,
    #[serde(default)]
    pub land: Land,
}

fn default_max_attempts() -> u32 {
    3
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Budget {
    /// Ceiling for one card, summed over all its calls.
    pub max_cost_usd: Ceilings,
    /// Ceiling for one call to the runtime. The first call of a card makes
    /// the whole change, so it takes most of the turns.
    pub max_turns: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_cost_usd: Ceilings::default(),
            max_turns: 60,
        }
    }
}

/// A ceiling for each depth, since they run different phases. Written as a
/// table, or as one number for all three.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(from = "CeilingsText")]
pub struct Ceilings {
    pub quick: f64,
    pub standard: f64,
    pub deep: f64,
}

impl Ceilings {
    pub fn of(&self, depth: Depth) -> f64 {
        match depth {
            Depth::Quick => self.quick,
            Depth::Standard => self.standard,
            Depth::Deep => self.deep,
        }
    }

    fn all(&self) -> [f64; 3] {
        [self.quick, self.standard, self.deep]
    }
}

/// What the most expensive card of each depth cost when measured, plus the
/// corrections `max_attempts` allows (`docs/spikes/m4-workflow-phases.md`).
impl Default for Ceilings {
    fn default() -> Self {
        Self {
            quick: 1.0,
            standard: 2.0,
            deep: 3.5,
        }
    }
}

#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "a number, or a table with `quick`, `standard` and `deep`"
)]
enum CeilingsText {
    Same(f64),
    Each(CeilingsTable),
}

/// A depth left out keeps its default.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CeilingsTable {
    quick: Option<f64>,
    standard: Option<f64>,
    deep: Option<f64>,
}

impl From<CeilingsText> for Ceilings {
    fn from(text: CeilingsText) -> Self {
        let default = Self::default();
        match text {
            CeilingsText::Same(usd) => Self {
                quick: usd,
                standard: usd,
                deep: usd,
            },
            CeilingsText::Each(table) => Self {
                quick: table.quick.unwrap_or(default.quick),
                standard: table.standard.unwrap_or(default.standard),
                deep: table.deep.unwrap_or(default.deep),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum Runtime {
    #[serde(rename = "claude-cli")]
    ClaudeCli,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Agent {
    pub runtime: Runtime,
    pub sandbox: bool,
    /// Stop one runtime call after this long.
    pub timeout_minutes: u32,
    /// Stop one runtime call that printed nothing for this long.
    pub idle_minutes: u32,
}

impl Agent {
    /// Also the limit of each check.
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(u64::from(self.timeout_minutes) * 60)
    }

    pub fn idle(&self) -> Duration {
        Duration::from_secs(u64::from(self.idle_minutes) * 60)
    }
}

impl Default for Agent {
    fn default() -> Self {
        Self {
            runtime: Runtime::ClaudeCli,
            sandbox: true,
            timeout_minutes: 45,
            idle_minutes: 10,
        }
    }
}

/// How much process a card goes through: which phases it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Depth {
    Quick,
    Standard,
    Deep,
}

impl Depth {
    pub fn name(self) -> &'static str {
        match self {
            Depth::Quick => "quick",
            Depth::Standard => "standard",
            Depth::Deep => "deep",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Routing {
    /// The depth of a card that no rule is about.
    pub default_depth: Depth,
    pub models: Models,
    /// Read in order; the first one that fits a card chooses its depth.
    pub rules: Vec<Rule>,
}

/// Sends the cards it fits to a depth. Every condition that is written must
/// hold.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub depth: Depth,
    /// The card has one of these labels.
    #[serde(default)]
    pub labels: Vec<String>,
    /// The card names a file that one of these globs matches.
    #[serde(default)]
    pub paths: Vec<String>,
    /// The card names files, and these globs match every one.
    #[serde(default)]
    pub only_paths: Vec<String>,
    /// The text has at least this many words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_words: Option<usize>,
    /// The text has at most this many words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_words: Option<usize>,
}

impl Default for Routing {
    fn default() -> Self {
        Self {
            default_depth: Depth::Standard,
            models: Models::default(),
            rules: Vec::new(),
        }
    }
}

/// The model each phase runs on. Values are passed to the runtime as given,
/// so an alias (`opus`) or a full model name both work.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Models {
    pub scope: String,
    pub audit: String,
    pub architect: String,
    pub develop: String,
    pub check_verify: String,
    pub check_review: String,
    pub debug: String,
    pub test: String,
    pub document: String,
    pub sync: String,
}

impl Default for Models {
    fn default() -> Self {
        let (opus, sonnet, haiku) = ("opus", "sonnet", "haiku");
        Self {
            scope: opus.into(),
            audit: sonnet.into(),
            architect: opus.into(),
            develop: sonnet.into(),
            check_verify: sonnet.into(),
            check_review: opus.into(),
            debug: sonnet.into(),
            test: sonnet.into(),
            document: haiku.into(),
            sync: haiku.into(),
        }
    }
}

impl Models {
    fn named(&self) -> [(&'static str, &str); 10] {
        [
            ("scope", &self.scope),
            ("audit", &self.audit),
            ("architect", &self.architect),
            ("develop", &self.develop),
            ("check_verify", &self.check_verify),
            ("check_review", &self.check_review),
            ("debug", &self.debug),
            ("test", &self.test),
            ("document", &self.document),
            ("sync", &self.sync),
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Guard {
    /// Globs no agent may change.
    pub protected: Vec<String>,
}

impl Default for Guard {
    fn default() -> Self {
        Self {
            protected: vec![
                FILE_NAME.to_string(),
                ".github/**".to_string(),
                "evals/**".to_string(),
            ],
        }
    }
}

/// What a task may reach besides its worktree, for the agent and the checks.
/// Empty is the default: no network, and nothing to write outside.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Sandbox {
    /// Folders of the home a build reads, besides the toolchains on `PATH`.
    pub allow_read: Vec<String>,
    /// Folders a build writes outside the worktree, such as a shared cache.
    pub allow_write: Vec<String>,
    /// Hosts reached over HTTPS. `*.name` covers the subdomains of `name`.
    pub allow_hosts: Vec<String>,
    /// Whether the phases that design may search the web. What is searched
    /// for leaves the machine, and what comes back was written by anyone.
    pub web_search: bool,
}

impl Sandbox {
    pub fn read_paths(&self, home: &Path) -> Result<Vec<PathBuf>> {
        folders("allow_read", &self.allow_read, home)
    }

    pub fn write_paths(&self, home: &Path) -> Result<Vec<PathBuf>> {
        folders("allow_write", &self.allow_write, home)
    }

    fn validate(&self) -> Result<()> {
        // The real home is not needed to judge the form of a path.
        let home = Path::new("/home/someone");
        self.read_paths(home)?;
        self.write_paths(home)?;
        for host in &self.allow_hosts {
            let name = host.strip_prefix("*.").unwrap_or(host);
            let valid = name.contains('.')
                && name.split('.').all(|label| !label.is_empty())
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
            if !valid {
                bail!(
                    "`sandbox.allow_hosts` holds {host:?}: write a host name, or `*.` and one, \
                     without address or port"
                );
            }
        }
        Ok(())
    }
}

/// Paths as written in the config, made absolute. One that would open the
/// whole home or the whole disk is refused.
fn folders(key: &str, paths: &[String], home: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for text in paths {
        let path = match text.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(text),
        };
        let climbs = path.components().any(|part| part == Component::ParentDir);
        if !path.is_absolute() || climbs {
            bail!("`sandbox.{key}` holds {text:?}: start with `/` or `~/`, without `..`");
        }
        if home.starts_with(&path) {
            bail!("`sandbox.{key}` holds {text:?}, which would open the whole home folder");
        }
        found.push(path);
    }
    Ok(found)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Review {
    pub enabled: bool,
    /// How many times the reviewer may send the card back to `/develop`.
    pub max_rounds: u32,
}

impl Default for Review {
    fn default() -> Self {
        Self {
            enabled: true,
            max_rounds: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Telemetry {
    /// Base address of a collector that takes OTLP over HTTP, such as
    /// `http://127.0.0.1:4318`. Empty turns the export off; the JSONL run log
    /// is written either way.
    pub otlp_endpoint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Hillclimb {
    pub every_completed_tasks: u32,
    /// Rounds without change before the improvement loop stops iterating.
    pub stable_rounds: u32,
}

impl Default for Hillclimb {
    fn default() -> Self {
        Self {
            every_completed_tasks: 20,
            stable_rounds: 2,
        }
    }
}

/// How finished work leaves the factory. A pull request for a person to
/// approve is the only mode: nothing is merged on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LandMode {
    #[default]
    Pr,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Land {
    pub mode: LandMode,
    /// The git remote the branches and the pull requests go to.
    pub remote: String,
    /// The branch of it that cards start from and are merged into.
    pub base: String,
    /// Of the description of a pull request. The title, which ends up in the
    /// history beside the commits, stays in English.
    pub language: Language,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    /// Of Brazil.
    #[serde(alias = "pt-br", alias = "pt-BR")]
    Pt,
}

impl Default for Land {
    fn default() -> Self {
        Self {
            mode: LandMode::default(),
            remote: "origin".to_string(),
            base: "main".to_string(),
            language: Language::default(),
        }
    }
}

impl Land {
    /// Both end up as arguments of git.
    fn validate(&self) -> Result<()> {
        for (key, name) in [("remote", &self.remote), ("base", &self.base)] {
            let plain = |c: char| c.is_ascii_alphanumeric() || "._/-".contains(c);
            if name.is_empty() || name.starts_with('-') || !name.chars().all(plain) {
                bail!("`land.{key}` is {name:?}, which is not a name git can use");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Queue {
    /// How many cards the worker runs at the same time.
    pub max_parallel: usize,
}

impl Default for Queue {
    fn default() -> Self {
        Self { max_parallel: 2 }
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Self> {
        let config: Config = toml::from_str(text)?;
        config.validate()?;
        Ok(config)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("could not read {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("invalid {}", path.display()))
    }

    fn validate(&self) -> Result<()> {
        if self.checks.is_empty() {
            bail!("`checks` is empty: a card needs at least one command that defines done");
        }
        if let Some(blank) = self
            .checks
            .iter()
            .chain(&self.fixes)
            .find(|c| c.trim().is_empty())
        {
            bail!("`checks` and `fixes` cannot hold a blank command (found {blank:?})");
        }
        if self.max_attempts == 0 {
            bail!("`max_attempts` must be at least 1");
        }
        if self.budget.max_turns == 0 {
            bail!("`budget.max_turns` must be at least 1");
        }
        let ceilings = self.budget.max_cost_usd.all();
        if ceilings.iter().any(|usd| !usd.is_finite() || *usd <= 0.0) {
            bail!("`budget.max_cost_usd` must be greater than 0: every card has a hard ceiling");
        }
        if self.agent.timeout_minutes == 0 || self.agent.idle_minutes == 0 {
            bail!("`agent.timeout_minutes` and `agent.idle_minutes` must be at least 1");
        }
        if self.hillclimb.every_completed_tasks == 0 || self.hillclimb.stable_rounds == 0 {
            bail!(
                "`hillclimb.every_completed_tasks` and `hillclimb.stable_rounds` must be at least 1"
            );
        }
        if !(1..=MAX_PARALLEL).contains(&self.queue.max_parallel) {
            bail!("`queue.max_parallel` must be from 1 to {MAX_PARALLEL}");
        }
        self.land.validate()?;
        routing::validate(&self.routing.rules)?;
        self.sandbox.validate()?;
        guard::protected_set(&guard::protected_globs(self))?;
        let endpoint = self.telemetry.otlp_endpoint.trim();
        if !endpoint.is_empty() && !endpoint.starts_with("http://") {
            bail!(
                "`telemetry.otlp_endpoint` must start with http://: Gaia talks to a collector on \
                 this machine, and the collector talks to the outside"
            );
        }
        let models = &self.routing.models;
        if let Some((phase, _)) = models.named().iter().find(|(_, m)| m.trim().is_empty()) {
            bail!("`routing.models.{phase}` is blank");
        }
        if self.review.enabled && models.check_review == models.develop {
            bail!(
                "`routing.models.check_review` and `routing.models.develop` are both {:?}: \
                 the reviewer must run on a different model than the one that wrote the code",
                models.develop
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"checks = ["cargo test"]"#;

    fn error_of(text: &str) -> String {
        format!("{:#}", Config::parse(text).unwrap_err())
    }

    #[test]
    fn the_repository_own_config_is_valid() {
        let config = Config::parse(include_str!("../gaia.toml")).unwrap();
        assert_eq!(config.max_attempts, 3);
        assert!(config.budget.max_cost_usd.of(Depth::Deep) > 0.0);
        assert_eq!(config.budget.max_turns, 20);
        assert_eq!(config.land.mode, LandMode::Pr);
    }

    #[test]
    fn the_collector_address_is_plain_http_or_empty() {
        let with =
            |endpoint: &str| format!("{MINIMAL}\n[telemetry]\notlp_endpoint = \"{endpoint}\"\n");
        assert!(Config::parse(&with("http://127.0.0.1:4318")).is_ok());
        assert!(Config::parse(&with("")).is_ok());
        assert!(error_of(&with("https://example.com")).contains("otlp_endpoint"));
        assert!(error_of(&with("127.0.0.1:4318")).contains("otlp_endpoint"));
    }

    #[test]
    fn the_sandbox_opens_folders_and_hosts_but_never_the_whole_home() {
        let with = |line: &str| format!("{MINIMAL}\n[sandbox]\n{line}\n");
        let good = Config::parse(&with(
            "allow_read = [\"~/.npmrc\"]\nallow_write = [\"/opt/cache\"]\n\
             allow_hosts = [\"index.crates.io\", \"*.npmjs.org\"]",
        ))
        .unwrap();
        assert_eq!(
            good.sandbox.read_paths(Path::new("/Users/me")).unwrap(),
            [Path::new("/Users/me/.npmrc")]
        );
        for bad in ["/", "~/", "cache", "~/../other", "/home"] {
            let error = error_of(&with(&format!("allow_write = [{bad:?}]")));
            assert!(error.contains("sandbox.allow_write"), "{bad}: {error}");
        }
        for bad in ["*", "https://a.com", "a.com:443", "*.", "localhost", "a..b"] {
            let error = error_of(&with(&format!("allow_hosts = [{bad:?}]")));
            assert!(error.contains("sandbox.allow_hosts"), "{bad}: {error}");
        }
    }

    #[test]
    fn a_protected_glob_that_is_not_one_is_rejected() {
        let error = error_of(&format!("{MINIMAL}\n[guard]\nprotected = [\"a[\"]"));
        assert!(error.contains("guard.protected"), "{error}");
    }

    #[test]
    fn a_minimal_config_gets_the_decided_defaults() {
        let config = Config::parse(MINIMAL).unwrap();
        assert_eq!(config.checks, ["cargo test"]);
        assert!(config.fixes.is_empty());
        assert_eq!(config.max_attempts, 3);
        assert_eq!(config.budget, Budget::default());
        assert_eq!(config.agent.runtime, Runtime::ClaudeCli);
        assert!(config.agent.sandbox);
        assert_eq!(config.routing.default_depth, Depth::Standard);
        assert_eq!(config.routing.models.architect, "opus");
        assert_eq!(config.routing.models.develop, "sonnet");
        assert_eq!(config.routing.models.check_review, "opus");
        assert_eq!(config.routing.models.document, "haiku");
        assert!(config.guard.protected.contains(&"evals/**".to_string()));
        assert_eq!(config.telemetry.otlp_endpoint, "");
        assert_eq!(config.hillclimb.every_completed_tasks, 20);
    }

    #[test]
    fn the_resolved_config_round_trips_through_toml() {
        let config = Config::parse(MINIMAL).unwrap();
        let rendered = toml::to_string(&config).unwrap();
        assert_eq!(Config::parse(&rendered).unwrap(), config);
    }

    #[test]
    fn an_unknown_key_is_rejected() {
        assert!(error_of("checks = [\"x\"]\nmax_atempts = 2").contains("max_atempts"));
        assert!(error_of("checks = [\"x\"]\n[budget]\nmax_cost = 1").contains("max_cost"));
    }

    #[test]
    fn checks_are_required() {
        assert!(error_of("").contains("checks"));
        assert!(error_of("checks = []").contains("`checks` is empty"));
        assert!(error_of("checks = [\"  \"]").contains("blank command"));
    }

    #[test]
    fn limits_must_be_positive() {
        assert!(error_of("checks = [\"x\"]\nmax_attempts = 0").contains("max_attempts"));
        assert!(error_of("checks = [\"x\"]\n[budget]\nmax_turns = 0").contains("max_turns"));
        assert!(error_of("checks = [\"x\"]\n[budget]\nmax_cost_usd = 0").contains("max_cost_usd"));
        assert!(error_of("checks = [\"x\"]\n[budget]\nmax_cost_usd = -1").contains("max_cost_usd"));
    }

    #[test]
    fn a_ceiling_is_one_number_or_one_for_each_depth() {
        let ceilings = |text: &str| {
            let config = Config::parse(&format!("{MINIMAL}\n[budget]\n{text}")).unwrap();
            config.budget.max_cost_usd
        };
        let same = ceilings("max_cost_usd = 2");
        assert_eq!((same.quick, same.standard, same.deep), (2.0, 2.0, 2.0));
        let some = ceilings("max_cost_usd = { deep = 9.5 }");
        assert_eq!(some.of(Depth::Deep), 9.5);
        assert_eq!(some.quick, Ceilings::default().quick);

        let bad = |text: &str| error_of(&format!("{MINIMAL}\n[budget]\n{text}"));
        assert!(bad("max_cost_usd = { deep = 0 }").contains("max_cost_usd"));
        assert!(bad("max_cost_usd = { depth = 1 }").contains("a number, or a table"));
    }

    #[test]
    fn the_reviewer_cannot_share_the_developer_model() {
        let same = "checks = [\"x\"]\n[routing.models]\ncheck_review = \"sonnet\"";
        assert!(error_of(same).contains("different model"));
        let review_off = format!("{same}\n[review]\nenabled = false");
        assert!(Config::parse(&review_off).is_ok());
    }

    #[test]
    fn landing_by_merge_is_not_a_mode() {
        assert!(error_of("checks = [\"x\"]\n[land]\nmode = \"merge\"").contains("merge"));
    }

    #[test]
    fn where_to_land_and_how_many_at_once_have_limits() {
        assert!(error_of("checks = [\"x\"]\n[land]\nlanguage = \"xx\"").contains("xx"));
        for name in ["pt", "pt-br", "pt-BR"] {
            let config = Config::parse(&format!("{MINIMAL}\n[land]\nlanguage = \"{name}\""));
            assert_eq!(config.unwrap().land.language, Language::Pt, "{name}");
        }
        for bad in ["base = \"\"", "base = \"--force\"", "remote = \"a b\""] {
            let error = error_of(&format!("checks = [\"x\"]\n[land]\n{bad}"));
            assert!(error.contains("not a name git can use"), "{bad}: {error}");
        }
        for bad in [0, 17] {
            let text = format!("checks = [\"x\"]\n[queue]\nmax_parallel = {bad}");
            assert!(error_of(&text).contains("`queue.max_parallel`"));
        }
    }

    #[test]
    fn a_missing_file_names_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let error = format!("{:#}", Config::load(&path).unwrap_err());
        assert!(error.contains("gaia.toml"), "{error}");
    }
}
