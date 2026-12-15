use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use gaia::config::{self, Config};
use gaia::run::{self, Options, Status, Summary};
use gaia::runtime::claude_cli::ClaudeCli;
use gaia::{git, index, trace};

#[derive(Parser)]
#[command(
    name = "gaia",
    version,
    about = "Turns a task card into a verified pull request"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run one task in an isolated worktree until the checks pass
    Run {
        /// What to do, in plain words
        task: String,
        /// Revision the task branch starts from
        #[arg(long, default_value = "HEAD")]
        base: String,
        /// How many times the agent may try; overrides gaia.toml
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        max_attempts: Option<u32>,
    },
    /// Send the trace of a past run to the collector again
    Trace {
        /// The run's log, a file in .gaia/runs/
        log: PathBuf,
    },
    /// Build or update the map of the repository in .gaia/
    Index,
    /// Validate gaia.toml and print it with every default filled in
    Config {
        /// Path to the config file
        #[arg(long, default_value = config::FILE_NAME)]
        file: PathBuf,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("gaia: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Run {
            task,
            base,
            max_attempts,
        } => {
            let options = Options {
                task,
                base,
                max_attempts,
            };
            let here = std::env::current_dir()?;
            let progress = |line: &str| eprintln!("gaia: {line}");
            let summary = run::run(&here, &options, &ClaudeCli::default(), &progress)?;
            print_summary(&summary);
            send_trace(&load_config()?, &summary.log);
            Ok(if summary.status == Status::Passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Command::Trace { log } => {
            let Some(endpoint) = trace::endpoint(&load_config()?) else {
                bail!(
                    "no collector: set `telemetry.otlp_endpoint` in {} or {}",
                    config::FILE_NAME,
                    trace::ENDPOINT_VAR
                );
            };
            trace::export(&endpoint, &log)?;
            println!("sent {} to {endpoint}", log.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Index => {
            let root = git::repo_root(&std::env::current_dir()?)?;
            let (index, built) = index::refresh(&root)?;
            println!(
                "indexed {} files ({} read, {} unchanged) into {}",
                index.files.len(),
                built.read,
                built.reused,
                root.join(".gaia").join("index.md").display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Config { file } => {
            let config = Config::load(&file)?;
            print!("{}", toml::to_string(&config)?);
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// The configuration of the repository Gaia was started in.
fn load_config() -> Result<Config> {
    let root = git::repo_root(&std::env::current_dir()?)?;
    Config::load(&root.join(config::FILE_NAME))
}

/// Telemetry is optional: a collector that is down is worth a warning, never
/// a failed run.
fn send_trace(config: &Config, log: &Path) {
    if let Some(endpoint) = trace::endpoint(config)
        && let Err(error) = trace::export(&endpoint, log)
    {
        eprintln!("gaia: warning: {error:#}");
    }
}

fn print_summary(summary: &Summary) {
    let attempts = if summary.attempts == 1 {
        "1 attempt".to_string()
    } else {
        format!("{} attempts", summary.attempts)
    };
    println!(
        "{} after {attempts}: {} turns, ${:.4}, {:.0}s",
        summary.status.name(),
        summary.turns,
        summary.cost_usd,
        summary.secs
    );
    if !summary.reason.is_empty() {
        println!("reason:   {}", summary.reason);
    }
    println!("branch:   {}", summary.branch);
    println!("worktree: {}", summary.worktree.display());
    if let Some(commit) = &summary.commit {
        println!("commit:   {commit}");
    }
    let mut tools: Vec<(&String, &u32)> = summary.tools.iter().collect();
    tools.sort_by(|a, b| b.1.cmp(a.1));
    let tools: Vec<String> = tools
        .iter()
        .map(|(name, count)| format!("{name} {count}"))
        .collect();
    println!("tools:    {}", tools.join(", "));
    let tokens = summary.tokens;
    println!(
        "tokens:   {} in, {} out, {} cache read, {} cache write",
        tokens.input, tokens.output, tokens.cache_read, tokens.cache_write
    );
    println!("log:      {}", summary.log.display());
}
