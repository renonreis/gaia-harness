use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};
use gaia::config::{self, Config};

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
    /// Validate gaia.toml and print it with every default filled in
    Config {
        /// Path to the config file
        #[arg(long, default_value = config::FILE_NAME)]
        file: PathBuf,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gaia: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Config { file } => {
            let config = Config::load(&file)?;
            print!("{}", toml::to_string(&config)?);
            Ok(())
        }
    }
}
