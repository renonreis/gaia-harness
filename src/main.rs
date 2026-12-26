use clap::Parser;

/// Takes a task to a pull request with a coding agent inside a sandbox.
#[derive(Parser)]
#[command(name = "gaia", version = &*gaia::version().leak(), arg_required_else_help = true)]
struct Cli {}

fn main() {
    Cli::parse();
}
