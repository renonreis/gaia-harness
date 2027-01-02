use clap::{Parser, Subcommand};
use gaia::config::Limits;
use gaia::{Stop, config, person, private, progress, queue, report, review, stop, task};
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
    /// Takes an issue marked as ready to a pull request. Run it again to continue one that stopped
    Run {
        issue: u64,
        /// Branch to start from and to open the pull request against
        #[arg(long)]
        base: Option<String>,
        /// Minutes of agent, checks and review. It can only lower the configured limit, like the next two.
        /// `gaia queue` and `gaia correct --apply` keep it, until the next `gaia run`
        #[arg(long)]
        minutes: Option<u64>,
        /// Attempts to make the checks pass
        #[arg(long)]
        attempts: Option<u64>,
        /// Changed lines
        #[arg(long)]
        lines: Option<u64>,
        /// Starts over, even if there is something to continue
        #[arg(long)]
        restart: bool,
    },
    /// Goes on with started tasks, then runs new issues marked as ready, in the projects of config.toml. `gaia stop` ends it
    Queue,
    /// Shows every task, or the details of one
    Status { issue: Option<u64> },
    /// Shows cost, time, stops and pull requests of each project, for the steps that started in a period
    Report {
        /// First day, such as 2026-12-01, in local time. Without it, the period has 30 days
        #[arg(long, value_name = "DATE")]
        since: Option<String>,
        /// Last day, included. Without it, today
        #[arg(long, value_name = "DATE")]
        until: Option<String>,
    },
    /// Answers the first open question of a task. If it looks too large, the answer is `split` or `whole`
    Answer {
        issue: u64,
        answer: String,
        /// With `no`, what you want in the place of a decision that the review found. It goes to the pull request
        #[arg(long, value_name = "WHAT")]
        instead: Option<String>,
        /// With `--instead`, lets a correction after CI change images, in a project with `visual_checks`
        #[arg(long, requires = "instead")]
        images: bool,
    },
    /// Records something you had to correct in the result, and why. With --apply, has it done in the open pull request
    Correct {
        issue: u64,
        correction: String,
        #[arg(long)]
        why: String,
        /// Goes through the same stages again and adds a commit to the pull request, from what it has now
        #[arg(long)]
        apply: bool,
    },
    /// Reviews a change given in files, without GitHub and without the record of the tasks
    Review(review::Files),
    /// Stops every gaia at work on this computer and keeps what was written, to go on later
    Stop,
    /// Gives up on a task and removes its worktree
    Cancel {
        issue: u64,
        /// Even if it has changes that were not sent
        #[arg(long)]
        force: bool,
    },
    /// Lists the logs of tasks that are done or cancelled whose runs ended more than 3 years ago, in every project
    Clean {
        /// Deletes them, with no way back. The record, the changes and the reviews stay
        #[arg(long)]
        yes: bool,
    },
}

fn main() -> ExitCode {
    let command = Cli::parse().command;
    if let Ok(state) = config::state_folder() {
        private::state(&state);
    }
    let works = matches!(
        command,
        Command::Run { .. } | Command::Queue | Command::Correct { apply: true, .. } | Command::Review(_)
    );
    // The other commands only answer, so they wait for who reads.
    if works {
        progress::never_hold();
    }
    let code = exit_code(run(command));
    progress::finish();
    code
}

fn run(command: Command) -> gaia::Result<()> {
    match command {
        Command::Run { issue, base, minutes, attempts, lines, restart } => {
            let limits = Limits { minutes, attempts, lines };
            task::run(task::Options { issue, base, limits, restart, extra_time: true, unattended: false }).map(|_| ())
        }
        Command::Queue => queue::run(),
        Command::Status { issue } => person::status(issue),
        Command::Report { since, until } => report::show(since.as_deref(), until.as_deref()),
        Command::Answer { issue, answer, instead, images } => {
            person::answer(issue, &answer, instead.as_deref(), images)
        }
        Command::Correct { issue, correction, why, apply: true } => {
            task::adjust(task::Options { issue, ..Default::default() }, &correction, &why).map(|_| ())
        }
        Command::Correct { issue, correction, why, apply: false } => person::correct(issue, &correction, &why),
        Command::Review(files) => review::files(&files),
        Command::Stop => stop::all(),
        Command::Cancel { issue, force } => person::cancel(issue, force),
        Command::Clean { yes } => person::clean(yes),
    }
}

fn exit_code(result: gaia::Result<()>) -> ExitCode {
    let Err(stop) = result else { return ExitCode::SUCCESS };
    progress::err(format!("gaia: {stop}\n"));
    ExitCode::from(match stop {
        Stop::Failed(_) | Stop::Around(_) | Stop::GaveUp(_) => 1,
        // 2 is a wrong command line.
        Stop::Waiting(..) | Stop::Refused(_) | Stop::Paused(_) | Stop::Asked => 3,
        Stop::Limit(..) | Stop::NoSpace(_) | Stop::Time(_) => 4,
    })
}
