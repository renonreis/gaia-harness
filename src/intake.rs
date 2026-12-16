//! The way a card comes in, from the command line or the panel: read before
//! it is stored, routed to a depth, and written down in the backlog unless
//! it is released at once.

use std::path::Path;

use anyhow::Result;

use crate::config::{Config, Depth};
use crate::guard::{Finding, input};
use crate::routing;
use crate::store::{NewTask, Store, Task};

pub struct Card<'a> {
    pub text: &'a str,
    pub labels: &'a [String],
    /// Asked for by the person, whatever the rules say.
    pub depth: Option<Depth>,
    /// The person read a card that gives the agent orders and let it pass.
    pub accept_flagged: bool,
    /// Put in the queue now, not in the backlog.
    pub release: bool,
}

/// Why a card was not taken. Each caller says what the person can do about
/// it in its own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    /// It holds what must never be stored, such as a secret. The detail
    /// never repeats it.
    Refused(String),
    /// It gives the agent orders; the person may read it and let it pass.
    Flagged(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Empty => write!(f, "the card is empty"),
            Refusal::Refused(detail) | Refusal::Flagged(detail) => {
                write!(f, "the card was refused: {detail}")
            }
        }
    }
}

/// Stores `card`, or says why it was not taken. A secret in it is never
/// repeated. The error is for what went wrong in storing it.
pub fn add(
    store: &Store,
    config: &Config,
    root: &Path,
    card: &Card,
) -> Result<Result<(Task, String), Refusal>> {
    let text = card.text.trim();
    if text.is_empty() {
        return Ok(Err(Refusal::Empty));
    }
    if let Err(refusal) = judge(text, card.accept_flagged) {
        return Ok(Err(refusal));
    }
    let (depth, routed_by) = match card.depth {
        Some(depth) => (depth, "asked".to_string()),
        None => routing::route(&config.routing, root, text, card.labels),
    };
    let task = store.add(&NewTask {
        text,
        labels: card.labels,
        depth,
        routed_by: &routed_by,
        accept_flagged: card.accept_flagged,
        backlog: !card.release,
    })?;
    Ok(Ok((task, routed_by)))
}

/// Judged on the way in, while the person who wrote it is here. A secret
/// never reaches the store.
pub fn judge(text: &str, accept_flagged: bool) -> Result<(), Refusal> {
    let verdict = input::inspect(text);
    let details = |findings: &[Finding]| {
        let details: Vec<&str> = findings.iter().map(|found| found.detail.as_str()).collect();
        details.join("; ")
    };
    if !verdict.refused.is_empty() {
        return Err(Refusal::Refused(details(&verdict.refused)));
    }
    if !verdict.suspicious.is_empty() && !accept_flagged {
        return Err(Refusal::Flagged(details(&verdict.suspicious)));
    }
    Ok(())
}
