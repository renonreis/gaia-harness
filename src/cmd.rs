//! Runs other programs without a shell in between.
use crate::{Result, fail, login};
use std::io::Write;
use std::process::{Command, Output, Stdio};

/// Every program starts here, without the GitHub token that whoever called `gaia` may have set.
pub fn new(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(program);
    for name in login::VARIABLES {
        c.env_remove(name);
    }
    c
}

/// Runs the command with `input` on standard input and waits for it.
pub fn run(command: &mut Command, input: &[u8]) -> Result<Output> {
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .or_else(|e| fail(format!("could not start {name}: {e}")))?;
    let mut stdin = child.stdin.take();
    std::thread::scope(|s| {
        // In another thread: a large input and a large output would block each other. The program may also
        // finish without reading everything, and that is not an error.
        s.spawn(move || stdin.take().map(|mut i| i.write_all(input)));
        Ok(child.wait_with_output()?)
    })
}

/// The same, but anything other than success is an error that carries the end of the error output.
pub fn ok(command: &mut Command, input: &[u8]) -> Result<Vec<u8>> {
    let output = run(command, input)?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let name = command.get_program().to_string_lossy().into_owned();
    let first = command.get_args().find(|a| !a.to_string_lossy().starts_with('-'));
    let first = first.unwrap_or_default().to_string_lossy().into_owned();
    fail(format!("{name} {first} failed ({}): {}", output.status, tail(&output.stderr, 15)))
}

pub fn text(command: &mut Command) -> Result<String> {
    Ok(String::from_utf8_lossy(&ok(command, b"")?).trim().to_string())
}

/// Without control characters: text from the sandbox must not be able to command the terminal.
pub fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || "\n\t".contains(*c)).collect()
}

/// A file name to be shown. The agent chose it, so it may have anything in it.
pub fn name(path: &str) -> String {
    path.escape_debug().to_string()
}

/// The last lines, limited also in size: a program may print everything on one line.
pub fn tail(bytes: &[u8], lines: usize) -> String {
    let text = plain(&String::from_utf8_lossy(bytes));
    let all: Vec<&str> = text.trim().lines().collect();
    let last = all[all.len().saturating_sub(lines)..].join("\n");
    let start = last.char_indices().rev().nth(8000).map_or(0, |(i, _)| i);
    last[start..].to_string()
}
