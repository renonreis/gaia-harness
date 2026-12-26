use std::env;
use std::process::ExitCode;

const USAGE: &str = "Usage: gaia --version | --help";

/// `0.1.0 (a1b2c3d)`. The commit comes from `scripts/version.sh`; without it, `dev` is shown.
fn version() -> String {
    let commit = option_env!("GAIA_COMMIT").unwrap_or("dev");
    format!("{} ({commit})", env!("CARGO_PKG_VERSION"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--version" | "-V"] => println!("gaia {}", version()),
        ["--help" | "-h"] => println!("{USAGE}"),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
