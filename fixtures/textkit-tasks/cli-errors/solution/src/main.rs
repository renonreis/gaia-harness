use std::io::Read;
use std::process::ExitCode;

use textkit::slug::slugify;
use textkit::stats::stats;
use textkit::wrap::wrap;

const USAGE: &str = "usage: textkit <wrap WIDTH|slug|stats>";

enum Command {
    Wrap(usize),
    Slug,
    Stats,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(output) => {
            print!("{output}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("textkit: {message}");
            ExitCode::from(2)
        }
    }
}

fn parse(args: &[String]) -> Result<Command, String> {
    match args.first().map(String::as_str) {
        Some("wrap") => args
            .get(1)
            .and_then(|width| width.parse().ok())
            .map(Command::Wrap)
            .ok_or_else(|| format!("wrap needs a numeric WIDTH\n{USAGE}")),
        Some("slug") => Ok(Command::Slug),
        Some("stats") => Ok(Command::Stats),
        _ => Err(USAGE.to_string()),
    }
}

fn run(args: &[String]) -> Result<String, String> {
    let command = parse(args)?;
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|error| error.to_string())?;
    Ok(match command {
        Command::Wrap(width) => wrap(&input, width)
            .iter()
            .map(|line| format!("{line}\n"))
            .collect(),
        Command::Slug => format!("{}\n", slugify(input.trim())),
        Command::Stats => {
            let counts = stats(&input);
            format!("{} {} {}\n", counts.lines, counts.words, counts.chars)
        }
    })
}
