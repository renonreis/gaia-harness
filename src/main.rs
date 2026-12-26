use clap::{Parser, Subcommand};
use gaia::{Stop, person};
use std::process::ExitCode;

/// Takes a task to a pull request with a coding agent inside a sandbox.
#[derive(Parser)]
#[command(name = "gaia", version = &*gaia::version().leak(), arg_required_else_help = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Shows every task, or the details of one
    Status { issue: Option<u64> },
    /// Answers the first open question of a task
    Answer { issue: u64, answer: String },
    /// Records something you had to correct in the result, and why
    Correct {
        issue: u64,
        correction: String,
        #[arg(long)]
        why: String,
    },
    /// Gives up on a task and removes its worktree
    Cancel {
        issue: u64,
        /// Even if it has changes that were not sent
        #[arg(long)]
        force: bool,
    },
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Status { issue } => person::status(issue),
        Command::Answer { issue, answer } => person::answer(issue, &answer),
        Command::Correct { issue, correction, why } => person::correct(issue, &correction, &why),
        Command::Cancel { issue, force } => person::cancel(issue, force),
    };
    let Err(stop) = result else { return ExitCode::SUCCESS };
    eprintln!("gaia: {stop}");
    ExitCode::from(match stop {
        Stop::Failed(_) => 1,
        // 2 is a wrong command line.
        Stop::Waiting(_) | Stop::Paused(_) => 3,
        Stop::Limit(_) => 4,
    })
}
