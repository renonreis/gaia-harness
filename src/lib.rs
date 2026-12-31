//! Takes a task to a pull request. The code controls the steps, the limits and the publishing; the agent only writes
//! inside a sandbox.
/// Like `println!`, but a closed output, as in `gaia status | head`, does not bring the program down.
macro_rules! say {
    ($($text:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stdout(), $($text)*);
    }};
}

mod adjust;
pub mod agent;
pub mod cmd;
pub mod config;
pub mod git;
pub mod github;
pub mod guard;
pub mod keep;
pub mod layer;
pub mod login;
pub mod measure;
pub mod person;
mod plan;
mod progress;
pub mod public;
mod publish;
pub mod queue;
pub mod record;
pub mod report;
pub mod review;
pub mod stage;
pub mod stop;
pub mod task;
pub mod usage;
mod write;

/// `0.1.0 (a1b2c3d)`. The commit comes from `scripts/version.sh`; without it, `dev` is shown.
pub fn version() -> String {
    format!("{} ({})", env!("CARGO_PKG_VERSION"), option_env!("GAIA_COMMIT").unwrap_or("dev"))
}

/// Why a task did not go on. Each reason leaves the task in a different state.
#[derive(Debug)]
pub enum Stop {
    /// A person has to answer or look at something.
    Waiting(String),
    /// The same, because of what the agent did: it refused, or the token of the model is in the change.
    Refused(String),
    /// A limit was reached.
    Limit(String),
    /// No free disk on this computer, which is not a limit of the agent.
    NoSpace(String),
    /// The limit of time, which the review treats apart: the code is already written and checked.
    Time(String),
    /// The usage limit of the subscription or of the API key was reached. Holds when it comes back, in seconds since 1970.
    Paused(Option<u64>),
    /// The person asked for it, with `gaia stop`.
    Asked,
    /// The agent worked until the end and has nothing to hand in. What fails around it is `Failed`.
    GaveUp(String),
    Failed(String),
    /// The same, when it says nothing about the task: Docker, GitHub or the server of the project did not do what was asked,
    /// or the agent could not reach the API.
    Around(String),
}

pub type Result<T> = std::result::Result<T, Stop>;

pub fn fail<T>(text: impl Into<String>) -> Result<T> {
    Err(Stop::Failed(text.into()))
}

/// For what only depends on Docker, on GitHub or on the server of the project.
pub(crate) fn around<T>(result: Result<T>) -> Result<T> {
    result.map_err(|stop| match stop {
        Stop::Failed(why) => Stop::Around(why),
        stop => stop,
    })
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Waiting(text)
            | Self::Refused(text)
            | Self::NoSpace(text)
            | Self::Limit(text)
            | Self::Time(text)
            | Self::GaveUp(text)
            | Self::Failed(text)
            | Self::Around(text) => f.write_str(text),
            Self::Asked => write!(f, "stopped by `gaia stop`. {}", stop::work().cut()),
            Self::Paused(_) => f.write_str("the usage limit was reached"),
        }
    }
}

// `Stop` does not implement `Error`, so any error can become one with `?`.
impl<E: std::error::Error> From<E> for Stop {
    fn from(e: E) -> Self {
        Self::Failed(e.to_string())
    }
}
