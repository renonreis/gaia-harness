//! The runtime that wraps Claude Code's headless mode (`claude -p`).
//!
//! Gaia only starts the `claude` program the user installed and logged in to;
//! it never reads or stores credentials. The flags used here were checked in
//! the M0 spike (`docs/spikes/m0-headless-runtime.md`).

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::{AgentRuntime, Call, Outcome, Stop, parse_stream};
use crate::process::{self, Group};
use crate::sandbox::secret_variables;
use crate::skills::PREFIX;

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
    fn args(call: &Call, hook: &Path) -> Vec<String> {
        let prompt = match call.skill {
            Some(skill) => format!("/{PREFIX}:{skill} {}", call.prompt),
            None => call.prompt.to_string(),
        };
        let mut args = vec!["-p".to_string(), prompt];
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
        args.extend(["--settings".to_string(), settings(call, hook)]);
        let skills = call.skills.to_string_lossy().into_owned();
        args.extend(["--plugin-dir".to_string(), skills]);
        if !call.allowed_tools.is_empty() {
            args.push("--allowedTools".to_string());
            args.extend(call.allowed_tools.iter().cloned());
        }
        // Last on purpose: an option here ends the list of allowed tools.
        args.extend(["--output-format", "stream-json", "--verbose"].map(String::from));
        args
    }
}

/// How long the hook may take. The runtime blocks the call when it is over.
const HOOK_TIMEOUT_SECS: u32 = 10;

/// The runtime's settings for one call: its sandbox, and `hook` as the
/// program asked before every tool. Passed on the command line, so nothing
/// in the worktree can change them.
fn settings(call: &Call, hook: &Path) -> String {
    let access = call.access;
    let mut settings = json!({
        "hooks": { "PreToolUse": [{
            "matcher": "*",
            "hooks": [{
                "type": "command",
                "command": hook,
                "args": ["hook", json!(access).to_string()],
                "timeout": HOOK_TIMEOUT_SECS,
                "onFailure": "block",
            }],
        }]},
        // The skills read guides that come with them. The hook keeps anyone
        // from writing there.
        "permissions": { "additionalDirectories": [call.skills] },
        // The pull request is the factory's, and its text goes out as it is.
        "attribution": { "commit": "", "pr": "" },
    });
    if call.sandbox {
        // The sandbox lets the worktree be written, so what must stay is
        // listed. Nested `.git` folders too: git runs commands it finds in
        // their configuration, and Gaia runs git here unconfined.
        let mut deny = access.protected_paths();
        deny.extend([access.git_dir.clone(), call.skills.to_path_buf()]);
        deny.extend([".git", "**/.git", "**/.git/**"].map(|name| access.dir.join(name)));
        let hidden: Vec<Value> = secret_variables()
            .into_iter()
            .map(|name| json!({ "name": name, "mode": "deny" }))
            .collect();
        settings["sandbox"] = json!({
            "enabled": true,
            "failIfUnavailable": true,
            "allowUnsandboxedCommands": false,
            // The sandbox holds a command better than a list of names does,
            // and a refusal costs a turn.
            "autoAllowBashIfSandboxed": true,
            "filesystem": {
                "allowRead": access.read,
                "denyRead": access.secret,
                "allowWrite": access.write,
                "denyWrite": deny,
            },
            "network": {
                "strictAllowlist": true,
                "allowedDomains": access.hosts,
                "allowLocalBinding": true,
            },
            "credentials": { "envVars": hidden },
        });
        settings["permissions"]["blockReadsOutsideWorkingDirectories"] = json!(true);
    }
    settings.to_string()
}

/// Set on the child. A command left in the background would keep the process
/// alive after the final result, and what the runtime remembers from other
/// sessions would make two runs of the same task differ.
const ENVIRONMENT: [(&str, &str); 2] = [
    ("CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "1"),
    ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
];

impl AgentRuntime for ClaudeCli {
    fn run(&self, call: &Call) -> Result<Outcome> {
        let hook = std::env::current_exe().context("could not find the gaia program")?;
        let mut command = Command::new(&self.program);
        command
            .args(Self::args(call, &hook))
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
        command.envs(ENVIRONMENT);

        let mut group = Group::spawn(&mut command).with_context(|| {
            format!(
                "could not start `{}`: is Claude Code installed and on PATH?",
                self.program
            )
        })?;
        let stdout = group
            .child
            .stdout
            .take()
            .context("the runtime has no stdout")?;
        let stderr = group
            .child
            .stderr
            .take()
            .context("the runtime has no stderr")?;
        let complaints = process::read(stderr);

        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let mut watch = Watch::new(call, &group, lines);
        let mut outcome = parse_stream(&mut watch);
        let stopped = watch.stopped.take();

        let status = group.wait_until(Instant::now() + process::GRACE)?;
        drop(group);
        let complaints = complaints.join().unwrap_or_default();

        if let Some(stop) = stopped {
            outcome.stop = stop;
        } else if outcome.stop == Stop::Error("the runtime ended without a result".to_string()) {
            let tail: Vec<&str> = complaints.lines().rev().take(5).collect();
            let tail: Vec<&str> = tail.into_iter().rev().collect();
            let status = status.map_or("no exit".to_string(), |status| status.to_string());
            outcome.stop = Stop::Error(format!(
                "`{}` ended with {status} and no result: {}",
                self.program,
                tail.join(" | ")
            ));
        }
        Ok(outcome)
    }
}

/// The lines of a running call, which it ends when the call passes a limit.
///
/// The runtime has limits of its own for turns and cost. Time it has none,
/// and the one for turns is not documented, so turns are counted here too.
struct Watch<'a> {
    group: &'a Group,
    lines: Receiver<String>,
    deadline: Instant,
    idle: Duration,
    max_turns: u32,
    message_id: String,
    turns: u32,
    /// The final result arrived: nothing after it matters.
    finished: bool,
    stopped: Option<Stop>,
}

impl<'a> Watch<'a> {
    fn new(call: &Call, group: &'a Group, lines: Receiver<String>) -> Self {
        Self {
            group,
            lines,
            deadline: Instant::now() + call.timeout,
            idle: call.idle,
            max_turns: call.max_turns,
            message_id: String::new(),
            turns: 0,
            finished: false,
            stopped: None,
        }
    }

    /// Asks the runtime to end. It then reports what the call cost, so its
    /// lines are still read for a while.
    fn stop(&mut self, why: Stop) {
        self.group.interrupt();
        self.stopped = Some(why);
        self.deadline = Instant::now() + process::GRACE;
    }

    fn count(&mut self, line: &str) {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            return;
        };
        match event["type"].as_str() {
            Some("result") => self.finished = true,
            Some("assistant") if event["parent_tool_use_id"].is_null() => {
                let id = event["message"]["id"].as_str().unwrap_or_default();
                if id.is_empty() || id != self.message_id {
                    self.turns += 1;
                    self.message_id = id.to_string();
                }
            }
            _ => {}
        }
    }
}

impl Iterator for Watch<'_> {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        loop {
            if self.finished {
                return None;
            }
            let left = self.deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left.min(self.idle)) {
                Ok(line) => {
                    self.count(&line);
                    if self.turns > self.max_turns && self.stopped.is_none() {
                        self.stop(Stop::MaxTurns);
                    }
                    return Some(line);
                }
                Err(RecvTimeoutError::Disconnected) => return None,
                // It did not end when asked to; the caller kills it.
                Err(RecvTimeoutError::Timeout) if self.stopped.is_some() => return None,
                Err(RecvTimeoutError::Timeout) => {
                    let why = if left <= self.idle {
                        "the call took longer than `agent.timeout_minutes`"
                    } else {
                        "the agent printed nothing for `agent.idle_minutes`"
                    };
                    self.stop(Stop::TimedOut(why.to_string()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Access;
    use crate::testing::access_to;
    use std::sync::LazyLock;

    static ACCESS: LazyLock<Access> = LazyLock::new(|| {
        let mut access = access_to(Path::new("/work/tree"));
        access.git_dir = "/work/.git".into();
        access.read = vec!["/home/me/.cargo".into()];
        access.protected = vec!["gaia.toml".into(), ".github/**".into(), "*.lock".into()];
        access.hosts = vec!["index.crates.io".into()];
        access
    });

    fn call<'a>(tools: &'a [String]) -> Call<'a> {
        Call {
            dir: Path::new("."),
            skills: Path::new("/skills"),
            skill: Some("develop"),
            prompt: "Task:\nFix it",
            system: Some("context pack"),
            resume: None,
            model: "sonnet",
            max_turns: 20,
            max_cost_usd: 0.75,
            timeout: Duration::from_secs(60),
            idle: Duration::from_secs(60),
            access: &ACCESS,
            sandbox: true,
            allowed_tools: tools,
        }
    }

    fn args_of(call: &Call) -> Vec<String> {
        ClaudeCli::args(call, Path::new("/bin/gaia"))
    }

    fn joined(call: &Call) -> String {
        args_of(call).join(" ")
    }

    #[test]
    fn a_new_session_gets_the_system_text_and_is_isolated_from_the_machine() {
        let tools = ["Bash(cargo *)".to_string(), "Bash(git diff *)".to_string()];
        let args = args_of(&call(&tools));

        assert_eq!(args[..2], ["-p", "/jsm:develop Task:\nFix it"]);
        let line = args.join(" ");
        assert!(line.contains("--append-system-prompt context pack"));
        assert!(line.contains("--setting-sources project --strict-mcp-config"));
        assert!(line.contains("--plugin-dir /skills"));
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
        resumed.skill = None;
        let line = joined(&resumed);
        assert!(line.starts_with("-p Task:\nFix it --resume"));
        assert!(line.contains("--resume s-1"));
        assert!(!line.contains("--append-system-prompt"));
        assert!(!line.contains("--allowedTools"));
    }

    fn settings_of(call: &Call) -> Value {
        serde_json::from_str(&settings(call, Path::new("/bin/gaia"))).unwrap()
    }

    #[test]
    fn every_tool_call_is_asked_of_gaia_and_blocked_when_it_cannot_answer() {
        let settings = settings_of(&call(&[]));
        let entry = &settings["hooks"]["PreToolUse"][0];
        assert_eq!(entry["matcher"], "*");
        let hook = &entry["hooks"][0];
        assert_eq!(hook["command"], "/bin/gaia");
        assert_eq!(hook["args"][0], "hook");
        assert_eq!(hook["onFailure"], "block");
        let policy = hook["args"][1].as_str().unwrap();
        assert_eq!(serde_json::from_str::<Access>(policy).unwrap(), *ACCESS);
    }

    #[test]
    fn the_sandbox_of_the_runtime_gets_the_same_access() {
        let sandbox = &settings_of(&call(&[]))["sandbox"];
        for (key, value) in [
            ("enabled", true),
            ("failIfUnavailable", true),
            ("allowUnsandboxedCommands", false),
        ] {
            assert_eq!(sandbox[key], value, "{key}");
        }
        let deny = sandbox["filesystem"]["denyWrite"].to_string();
        for path in [
            "/work/.git",
            "/work/tree/.git",
            "/work/tree/gaia.toml",
            "/work/tree/.github",
        ] {
            assert!(deny.contains(&format!("{path:?}")), "{path}: {deny}");
        }
        assert_eq!(sandbox["network"]["allowedDomains"][0], "index.crates.io");
        assert_eq!(sandbox["network"]["strictAllowlist"], true);
    }

    #[test]
    fn the_skills_can_read_their_guides_and_nobody_changes_them() {
        let settings = settings_of(&call(&[]));
        let permissions = &settings["permissions"];
        assert_eq!(permissions["additionalDirectories"][0], "/skills");
        assert_eq!(permissions["blockReadsOutsideWorkingDirectories"], true);
        let deny = settings["sandbox"]["filesystem"]["denyWrite"].to_string();
        assert!(deny.contains("\"/skills\""), "{deny}");
    }

    #[test]
    fn what_the_agent_writes_carries_no_signature() {
        let settings = settings_of(&call(&[]));
        assert_eq!(settings["attribution"], json!({"commit": "", "pr": ""}));
    }

    #[test]
    fn without_the_sandbox_the_hook_stays() {
        let mut open = call(&[]);
        open.sandbox = false;
        let settings = settings_of(&open);
        assert!(settings["sandbox"].is_null());
        assert!(settings["hooks"]["PreToolUse"].is_array());
    }

    /// A stand-in for `claude`. On an interrupt it reports its cost, as the
    /// real one does.
    fn scripted(dir: &Path, body: &str) -> ClaudeCli {
        let path = dir.join("claude");
        let script = format!(
            "#!/bin/sh\n\
             trap 'echo \"{{\\\"type\\\":\\\"result\\\",\\\"subtype\\\":\\\"error_during_execution\\\",\\\"total_cost_usd\\\":0.5}}\"; exit 0' INT\n\
             {body}\n"
        );
        std::fs::write(&path, script).unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&path, mode).unwrap();
        ClaudeCli {
            program: path.to_string_lossy().into_owned(),
        }
    }

    const WORKING: &str = "while true; do echo '{\"type\":\"system\"}'; sleep 0.05; done";

    #[test]
    fn a_call_that_takes_too_long_is_stopped_and_still_reports_its_cost() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = scripted(dir.path(), WORKING);
        let mut call = call(&[]);
        call.timeout = Duration::from_millis(400);

        let outcome = runtime.run(&call).unwrap();

        assert!(
            matches!(&outcome.stop, Stop::TimedOut(why) if why.contains("timeout_minutes")),
            "{:?}",
            outcome.stop
        );
        assert_eq!((outcome.cost_usd, outcome.cost_known), (0.5, true));
    }

    #[test]
    fn a_silent_call_is_stopped_long_before_its_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = scripted(dir.path(), "sleep 30 & wait");
        let mut call = call(&[]);
        call.idle = Duration::from_millis(300);
        let outcome = runtime.run(&call).unwrap();
        assert!(matches!(&outcome.stop, Stop::TimedOut(why) if why.contains("idle_minutes")));
    }

    #[test]
    fn turns_are_counted_here_in_case_the_runtime_stops_doing_it() {
        let dir = tempfile::tempdir().unwrap();
        let turns = "i=0; while true; do i=$((i+1)); \
                     echo '{\"type\":\"assistant\",\"message\":{\"id\":\"m'$i'\"}}'; sleep 0.05; done";
        let runtime = scripted(dir.path(), turns);
        let mut call = call(&[]);
        call.max_turns = 3;
        let outcome = runtime.run(&call).unwrap();
        assert_eq!(outcome.stop, Stop::MaxTurns);
        assert!(
            outcome.model_turns.len() <= 5,
            "{}",
            outcome.model_turns.len()
        );
    }

    #[test]
    fn a_process_that_outlives_its_result_does_not_hold_the_call() {
        let dir = tempfile::tempdir().unwrap();
        let body = "echo '{\"type\":\"result\",\"subtype\":\"success\",\"total_cost_usd\":0.1}'; exec sleep 3";
        let outcome = scripted(dir.path(), body).run(&call(&[])).unwrap();
        assert_eq!(outcome.stop, Stop::Completed);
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
