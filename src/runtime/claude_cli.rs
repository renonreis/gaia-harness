//! The runtime that wraps Claude Code's headless mode (`claude -p`).
//!
//! Gaia only starts the `claude` program the user installed and logged in to;
//! it never reads or stores credentials. The flags used here were checked in
//! the M0 spike (`docs/spikes/m0-headless-runtime.md`).

use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

use super::{AgentRuntime, Call, Outcome, Stop, parse_stream};

pub struct ClaudeCli {
    program: String,
}

impl Default for ClaudeCli {
    fn default() -> Self {
        Self {
            program: "claude".to_string(),
        }
    }
}

impl ClaudeCli {
    /// The arguments for one call, without the program name.
    fn args(call: &Call) -> Vec<String> {
        let mut args: Vec<String> = ["-p", call.prompt].map(String::from).into();
        if let Some(session) = call.resume {
            args.extend(["--resume".to_string(), session.to_string()]);
        } else if let Some(system) = call.system {
            // A resumed session reuses the prompt recorded when it started.
            args.extend(["--append-system-prompt".to_string(), system.to_string()]);
        }
        args.extend(
            [
                // Without these two the session inherits the plugins, MCP
                // servers and hooks of whoever runs Gaia: a different agent
                // on every machine, at several times the cost.
                "--setting-sources",
                "project",
                "--strict-mcp-config",
                "--permission-mode",
                "acceptEdits",
                "--model",
                call.model,
            ]
            .map(String::from),
        );
        args.extend(["--max-turns".to_string(), call.max_turns.to_string()]);
        args.extend([
            "--max-budget-usd".to_string(),
            format!("{:.4}", call.max_cost_usd),
        ]);
        if !call.allowed_tools.is_empty() {
            args.push("--allowedTools".to_string());
            args.extend(call.allowed_tools.iter().cloned());
        }
        // Last on purpose: an option here ends the list of allowed tools.
        args.extend(["--output-format", "stream-json", "--verbose"].map(String::from));
        args
    }
}

impl AgentRuntime for ClaudeCli {
    fn run(&self, call: &Call) -> Result<Outcome> {
        let mut command = Command::new(&self.program);
        command
            .args(Self::args(call))
            .current_dir(call.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // When Gaia itself runs inside a Claude Code session, the child must
        // start as it would in a terminal, not as part of that session.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("CLAUDE") {
                command.env_remove(name);
            }
        }

        let mut child = command.spawn().with_context(|| {
            format!(
                "could not start `{}`: is Claude Code installed and on PATH?",
                self.program
            )
        })?;
        let stdout = child.stdout.take().context("the runtime has no stdout")?;
        let mut stderr = child.stderr.take().context("the runtime has no stderr")?;
        // Read on another thread so a chatty stderr cannot block the child.
        let complaints = std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            text
        });

        let lines = BufReader::new(stdout).lines().map_while(Result::ok);
        let mut outcome = parse_stream(lines);
        let status = child.wait()?;
        let complaints = complaints.join().unwrap_or_default();

        if outcome.stop == Stop::Error("the runtime ended without a result".to_string()) {
            let tail: Vec<&str> = complaints.lines().rev().take(5).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            outcome.stop = Stop::Error(format!(
                "`{}` ended with {status} and no result: {}",
                self.program,
                tail.join(" | ")
            ));
        }
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn call<'a>(tools: &'a [String]) -> Call<'a> {
        Call {
            dir: Path::new("."),
            prompt: "Task:\nFix it",
            system: Some("context pack"),
            resume: None,
            model: "sonnet",
            max_turns: 20,
            max_cost_usd: 0.75,
            allowed_tools: tools,
        }
    }

    fn joined(call: &Call) -> String {
        ClaudeCli::args(call).join(" ")
    }

    #[test]
    fn a_new_session_gets_the_system_text_and_is_isolated_from_the_machine() {
        let tools = ["Bash(cargo *)".to_string(), "Bash(git diff *)".to_string()];
        let args = ClaudeCli::args(&call(&tools));

        assert_eq!(args[..2], ["-p", "Task:\nFix it"]);
        let line = args.join(" ");
        assert!(line.contains("--append-system-prompt context pack"));
        assert!(line.contains("--setting-sources project --strict-mcp-config"));
        assert!(line.contains("--model sonnet"));
        assert!(line.contains("--max-turns 20 --max-budget-usd 0.7500"));
        assert!(line.contains("--allowedTools Bash(cargo *) Bash(git diff *) --output-format"));
        assert!(line.ends_with("--output-format stream-json --verbose"));
        assert!(!line.contains("--resume"));
    }

    #[test]
    fn a_resumed_session_names_the_session_and_sends_no_system_text() {
        let mut resumed = call(&[]);
        resumed.resume = Some("s-1");
        let line = joined(&resumed);
        assert!(line.contains("--resume s-1"));
        assert!(!line.contains("--append-system-prompt"));
        assert!(!line.contains("--allowedTools"));
    }

    #[test]
    fn a_missing_program_says_what_to_install() {
        let runtime = ClaudeCli {
            program: "gaia-no-such-program".to_string(),
        };
        let error = runtime.run(&call(&[])).unwrap_err();
        assert!(format!("{error:#}").contains("is Claude Code installed"));
    }
}
