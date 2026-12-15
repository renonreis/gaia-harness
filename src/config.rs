//! `gaia.toml`: the per-repository configuration of the factory.
//!
//! Unknown keys are rejected so a typo fails loudly instead of silently
//! falling back to a default.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub const FILE_NAME: &str = "gaia.toml";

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
    pub guard: Guard,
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
    /// Ceiling for one card, summed over all its phases.
    pub max_cost_usd: f64,
    /// Ceiling for one call to the runtime (one phase).
    pub max_turns: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_cost_usd: 1.0,
            max_turns: 20,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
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
    pub default_depth: Depth,
    pub models: Models,
}

impl Default for Routing {
    fn default() -> Self {
        Self {
            default_depth: Depth::Standard,
            models: Models::default(),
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

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Land {
    pub mode: LandMode,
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
        if !self.budget.max_cost_usd.is_finite() || self.budget.max_cost_usd <= 0.0 {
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
        assert_eq!(config.budget.max_cost_usd, 1.0);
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
    fn a_missing_file_names_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let error = format!("{:#}", Config::load(&path).unwrap_err());
        assert!(error.contains("gaia.toml"), "{error}");
    }
}
