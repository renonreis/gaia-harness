//! Gaia: an orchestrator that turns a task card into a verified pull request.

pub mod config;
pub mod context;
pub mod git;
pub mod index;
pub mod redact;
pub mod run;
pub mod runlog;
pub mod runtime;
pub mod trace;
pub mod verify;
pub mod workspace;

#[cfg(test)]
mod testing;
