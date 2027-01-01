//! Takes a task to a pull request. The code controls the steps, the limits and the publishing; the agent only writes
//! inside a sandbox.
/// Like `println!`, but a closed output, as in `gaia status | head`, does not bring the program down, and one that nobody
/// reads does not hold the work.
macro_rules! say {
    ($($text:tt)*) => { $crate::progress::out(format!("{}\n", format_args!($($text)*))) };
}

/// The same in the place of `eprintln!`.
macro_rules! warn {
    ($($text:tt)*) => { $crate::progress::err(format!("{}\n", format_args!($($text)*))) };
}

mod adjust;
pub mod agent;
pub mod checks;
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
pub mod private;
pub mod progress;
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

/// What a stop is about, to be counted. It goes to the record next to the text, and decides nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Time,
    /// Of a sandbox, or of this computer.
    Disk,
    /// Any other limit, such as the changed lines.
    Limit,
    /// The usage limit of the subscription or of the API key.
    Usage,
    /// The checks of the project, or a rule of gaia, did not pass, also when there are no more attempts.
    Gate,
    Ci,
    /// Of the review, serious and proved.
    Finding,
    /// It waits for an answer, or the answer does not let it go on.
    Question,
    /// The model refused, or its token is in the change.
    Refusal,
    /// By `gaia stop`, or `gaia` died.
    Interrupted,
    /// Something failed, in the agent or around it.
    Error,
    Other,
}

impl Kind {
    pub const ALL: [Self; 12] = [
        Self::Time,
        Self::Disk,
        Self::Limit,
        Self::Usage,
        Self::Gate,
        Self::Ci,
        Self::Finding,
        Self::Question,
        Self::Refusal,
        Self::Interrupted,
        Self::Error,
        Self::Other,
    ];

    /// How it is in the record and in `gaia status`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Time => "time",
            Self::Disk => "disk",
            Self::Limit => "limit",
            Self::Usage => "usage",
            Self::Gate => "gate",
            Self::Ci => "ci",
            Self::Finding => "finding",
            Self::Question => "question",
            Self::Refusal => "refusal",
            Self::Interrupted => "interrupted",
            Self::Error => "error",
            Self::Other => "other",
        }
    }

    pub fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// Why a task did not go on. Each reason leaves the task in a different state.
#[derive(Debug)]
pub enum Stop {
    /// A person has to answer or look at something.
    Waiting(Kind, String),
    /// The same, because of what the agent did: it refused, or the token of the model is in the change.
    Refused(String),
    /// A limit was reached, or nothing else can be tried.
    Limit(Kind, String),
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

impl Stop {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Waiting(kind, _) | Self::Limit(kind, _) => *kind,
            Self::Refused(_) => Kind::Refusal,
            Self::NoSpace(_) => Kind::Disk,
            Self::Time(_) => Kind::Time,
            Self::Paused(_) => Kind::Usage,
            Self::Asked => Kind::Interrupted,
            Self::GaveUp(_) | Self::Failed(_) | Self::Around(_) => Kind::Error,
        }
    }
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Waiting(_, text)
            | Self::Refused(text)
            | Self::NoSpace(text)
            | Self::Limit(_, text)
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
