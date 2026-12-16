//! Gaia: an orchestrator that turns a task card into a verified pull request.

pub mod config;
pub mod context;
pub mod eval;
pub mod factory;
pub mod git;
pub mod guard;
pub mod index;
pub mod intake;
pub mod land;
pub mod phase;
pub mod process;
pub mod proxy;
pub mod redact;
pub mod routing;
pub mod run;
pub mod runlog;
pub mod runtime;
pub mod sandbox;
pub mod scorecard;
pub mod serve;
pub mod skills;
pub mod spec;
pub mod store;
pub mod trace;
pub mod verify;
pub mod worker;
pub mod workspace;

#[cfg(test)]
mod testing;
