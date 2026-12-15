//! Gaia: an orchestrator that turns a task card into a verified pull request.

pub mod config;
pub mod git;
pub mod workspace;

#[cfg(test)]
mod testing;
