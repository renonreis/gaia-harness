//! Decides each tool call of the agent, as the `gaia hook` command.
//!
//! The runtime starts it before every call and stops the call when it says so,
//! or when it fails to answer. It decides by default against what it does not know: a tool that
//! a new version of the runtime brings is refused until it is listed here.
//!
//! For file tools this is the real barrier, since they run inside the runtime
//! and outside its sandbox. For shell commands it is only a fast and clear
//! "no" to a few of them: a command can be written in endless ways, and what
//! it does is held by the sandbox.

use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde_json::{Value, json};

use super::protected_set;
use crate::proxy;
use crate::sandbox::Access;

/// Starts every refusal, so the run log can tell them from other errors.
pub const MARK: &str = "gaia guard:";

/// Tools that touch nothing by themselves: what they start asks again.
const HARMLESS: [&str; 10] = [
    "Agent",
    "LSP",
    "Skill",
    "Task",
    "TaskCreate",
    "TaskGet",
    "TaskList",
    "TaskUpdate",
    "TodoWrite",
    "ToolSearch",
];

static COMMANDS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    [
        (
            r"\b(?:npx|bunx|pnpm\s+dlx|yarn\s+dlx|npm\s+exec)\b[^\n;|&]*\bskills\b",
            "installing or searching for skills brings in third-party instructions; work with \
             what is here",
        ),
        (
            // Listing the remotes or the worktrees is only reading.
            r"\bgit(?:\s+-{1,2}\S+(?:\s+[^-\s]\S*)?)*\s+(?:(?:commit|push|tag|config)\b|remote[ \t]+[a-z]|worktree[ \t]+(?:add|move|prune|remove|repair)\b)",
            "the change is committed and published for you; leave it in the files",
        ),
        (r"(?:^|[\s;|&(])sudo\s", "there is no administrator here"),
        (
            r"(?:^|[;|&(]\s*)claude\s",
            "an agent may not start another outside its limits",
        ),
    ]
    .map(|(pattern, why)| {
        (
            Regex::new(pattern).expect("the command pattern is valid"),
            why,
        )
    })
    .into()
});

/// What the hook prints: nothing to let the call go on, or the refusal. An
/// exit code of 2 would refuse as well, but then the runtime shows the agent
/// the whole command line of the hook, policy included, before the reason.
pub fn answer(access: &str, payload: &str) -> Option<String> {
    let verdict = serde_json::from_str(access)
        .context("the access is not valid")
        .and_then(|access| decide(&access, payload));
    let why = match verdict {
        Ok(None) => return None,
        Ok(Some(why)) => why,
        // What cannot be judged is refused.
        Err(error) => format!("could not judge the call: {error:#}"),
    };
    let decision = json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": format!("{MARK} {why}"),
        }
    });
    Some(decision.to_string())
}

/// Reads the runtime's description of a call. `Some` says why it is refused.
pub fn decide(access: &Access, payload: &str) -> Result<Option<String>> {
    let payload: Value = serde_json::from_str(payload).context("the call is not JSON")?;
    let tool = payload["tool_name"]
        .as_str()
        .context("the call has no tool")?;
    let input = &payload["tool_input"];
    let cwd = payload["cwd"]
        .as_str()
        .map_or(access.dir.as_path(), Path::new);

    Ok(match tool {
        _ if HARMLESS.contains(&tool) => None,
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
            let path = input["file_path"]
                .as_str()
                .or_else(|| input["notebook_path"].as_str())
                .context("the call names no file")?;
            write(access, &cwd.join(path))?
        }
        "Read" => {
            let path = input["file_path"]
                .as_str()
                .context("the call names no file")?;
            read(access, &cwd.join(path), &payload)?
        }
        // Without a path these search the current folder.
        "Grep" | "Glob" => {
            let path = input["path"].as_str().unwrap_or(".");
            let pattern = input["pattern"].as_str().unwrap_or_default();
            if tool == "Glob" && (pattern.starts_with(['/', '~']) || pattern.contains("..")) {
                Some("search only inside the current folder".to_string())
            } else {
                read(access, &cwd.join(path), &payload)?
            }
        }
        "Bash" => {
            let command = input["command"]
                .as_str()
                .context("the call has no command")?;
            let refused = COMMANDS
                .iter()
                .find(|(pattern, _)| pattern.is_match(command));
            match refused {
                Some((_, why)) => Some(why.to_string()),
                None if input["run_in_background"] == true => {
                    Some("run the command in the foreground and wait for it".to_string())
                }
                None => None,
            }
        }
        "WebSearch" if access.web_search => None,
        "WebFetch" => {
            let url = input["url"].as_str().unwrap_or_default();
            let host = host(url);
            if proxy::allowed(&access.hosts, host) {
                None
            } else {
                Some(format!("{host:?} is not in `sandbox.allow_hosts`"))
            }
        }
        _ => Some(format!("the tool {tool} is not available here")),
    })
}

fn write(access: &Access, path: &Path) -> Result<Option<String>> {
    let real = resolve(path)?;
    let Ok(inside) = real.strip_prefix(&access.dir) else {
        let writable = access.write.iter().any(|folder| real.starts_with(folder));
        return Ok((!writable).then(|| {
            format!(
                "{} is outside the current folder; write only inside it",
                path.display()
            )
        }));
    };
    let is_git = |part: Component| part.as_os_str().eq_ignore_ascii_case(".git");
    if inside.components().any(is_git) || protected_set(&access.protected)?.is_match(inside) {
        return Ok(Some(format!(
            "{} is protected; only a person changes it. Do the task without it",
            inside.display()
        )));
    }
    // A path that is not text cannot be matched; the check of the diff sees it.
    if let Some(inside) = inside.to_str()
        && !access.ownership.foreign([inside])?.is_empty()
    {
        return Ok(Some(format!(
            "{inside} belongs to another phase; leave it as it is"
        )));
    }
    Ok(None)
}

fn read(access: &Access, path: &Path, payload: &Value) -> Result<Option<String>> {
    let real = resolve(path)?;
    if access.secret.iter().any(|secret| real.starts_with(secret)) {
        return Ok(Some(format!("{} holds credentials", path.display())));
    }
    let mut open = [&access.dir, &access.git_dir]
        .into_iter()
        .chain(&access.read);
    if open.any(|folder| real.starts_with(folder)) {
        return Ok(None);
    }
    // Where the runtime keeps the output of a command too long to show.
    if let Some(transcript) = payload["transcript_path"].as_str() {
        let kept = resolve(
            &Path::new(transcript)
                .with_extension("")
                .join("tool-results"),
        )?;
        if real.starts_with(kept) {
            return Ok(None);
        }
    }
    Ok(Some(format!(
        "{} is outside the current folder; read only inside it",
        path.display()
    )))
}

/// The real path, links followed, of a file that may not exist yet.
fn resolve(path: &Path) -> Result<PathBuf> {
    let mut rest = Vec::new();
    let mut known = path.to_path_buf();
    // Far more links than any real path has; a circle of them never ends.
    for _ in 0..256 {
        if let Ok(real) = known.canonicalize() {
            return Ok(rest.iter().rev().fold(real, |path, part| path.join(part)));
        }
        // A link to nowhere: writing to it creates the file at the far end.
        if let Ok(target) = known.read_link() {
            let parent = known.parent().context("a link has no parent")?;
            known = parent.join(target);
            continue;
        }
        match known.components().next_back() {
            Some(Component::Normal(name)) => rest.push(name.to_os_string()),
            // `..` after a folder that does not exist has no safe meaning.
            _ => break,
        }
        known.pop();
    }
    bail!("{} does not resolve", path.display())
}

/// The host of an `https` address; empty for anything else.
fn host(url: &str) -> &str {
    let Some(rest) = url.strip_prefix("https://") else {
        return "";
    };
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    // A user or a port has no use here, and both are ways to mislead.
    if authority.contains(['@', ':']) {
        return "";
    }
    authority
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Repo, access_to, repo_with, write};

    fn repo() -> (Repo, Access) {
        let repo = repo_with(&[("src/a.rs", ""), ("gaia.toml", "")]);
        let mut access = access_to(repo.path());
        access.protected = vec!["gaia.toml".into(), ".github/**".into()];
        access.hosts = vec!["docs.rs".into()];
        (repo, access)
    }

    fn ask(access: &Access, tool: &str, input: Value) -> Option<String> {
        let payload = json!({"tool_name": tool, "tool_input": input, "cwd": access.dir});
        decide(access, &payload.to_string()).unwrap()
    }

    #[test]
    fn files_are_written_only_inside_the_worktree() {
        let (repo, access) = repo();
        let write_to = |path: &str| ask(&access, "Write", json!({"file_path": path}));
        assert_eq!(write_to("src/new/b.rs"), None);
        assert_eq!(
            write_to(&repo.path().join("src/a.rs").to_string_lossy()),
            None
        );
        for outside in ["/etc/hosts", "../x.txt", "src/../../x.txt", "/tmp/x"] {
            let why = write_to(outside).unwrap();
            assert!(
                why.contains("outside the current folder"),
                "{outside}: {why}"
            );
        }
    }

    #[test]
    fn a_link_does_not_lead_out_of_the_worktree() {
        let (repo, access) = repo();
        let outside = tempfile::tempdir().unwrap();
        let link = |target: &Path, name: &str| {
            std::os::unix::fs::symlink(target, repo.path().join(name)).unwrap();
        };
        link(outside.path(), "folder");
        link(&outside.path().join("not-there-yet"), "file");
        for path in ["folder/x.txt", "file"] {
            assert!(
                ask(&access, "Write", json!({"file_path": path})).is_some(),
                "{path}"
            );
        }
        link(&repo.path().join("circle"), "circle");
        let payload =
            json!({"tool_name": "Write", "tool_input": {"file_path": "circle"}, "cwd": access.dir});
        assert!(decide(&access, &payload.to_string()).is_err());
    }

    #[test]
    fn protected_files_and_git_itself_are_refused_however_they_are_spelled() {
        let (_repo, access) = repo();
        for path in [
            "gaia.toml",
            "GAIA.toml",
            "src/../gaia.toml",
            ".github/workflows/ci.yml",
            ".git/config",
            "src/.GIT/config",
        ] {
            let why = ask(&access, "Edit", json!({"file_path": path})).unwrap();
            assert!(why.contains("protected"), "{path}: {why}");
        }
    }

    #[test]
    fn files_are_read_only_where_access_says() {
        let (repo, mut access) = repo();
        let tools = tempfile::tempdir().unwrap();
        let tools = tools.path().canonicalize().unwrap();
        write(&tools, "key", "");
        write(&tools, "lib.rs", "");
        let read = |access: &Access, path: &Path| ask(access, "Read", json!({"file_path": path}));
        assert_eq!(read(&access, &repo.path().join("src/a.rs")), None);
        assert!(read(&access, &tools.join("lib.rs")).is_some());
        assert!(ask(&access, "Grep", json!({"pattern": "x", "path": "/etc"})).is_some());
        assert!(ask(&access, "Glob", json!({"pattern": "/etc/*"})).is_some());
        assert_eq!(ask(&access, "Grep", json!({"pattern": "x"})), None);

        access.read.push(tools.clone());
        access.secret.push(tools.join("key"));
        assert_eq!(read(&access, &tools.join("lib.rs")), None);
        assert!(
            read(&access, &tools.join("key"))
                .unwrap()
                .contains("credentials")
        );
    }

    #[test]
    fn a_few_commands_get_a_clear_no() {
        let (_repo, access) = repo();
        let run = |command: &str| ask(&access, "Bash", json!({"command": command}));
        for command in [
            "npx skills add someone/thing",
            "cd x && npx -y skills@latest find react",
            "bunx skills add x",
            "git commit -am done",
            "git -C . push origin HEAD",
            "git remote add x /tmp/x",
            "git worktree add ../x",
            "sudo rm x",
            "claude -p hello",
            "true && claude --version",
        ] {
            assert!(run(command).is_some(), "{command}");
        }
        for command in [
            "cargo test",
            "git status --short && git diff",
            "git log --grep commit",
            "git remote && git remote -v; git worktree list",
            "npx vitest run",
            "ls .claude/skills",
            "grep -rn claude src",
            "cat docs/claude notes.md",
        ] {
            assert_eq!(run(command), None, "{command}");
        }
        let background = json!({"command": "cargo run", "run_in_background": true});
        assert!(ask(&access, "Bash", background).is_some());
    }

    #[test]
    fn the_web_is_only_the_listed_hosts_and_a_search_where_it_is_open() {
        let (_repo, mut access) = repo();
        let fetch = |url: &str| ask(&access, "WebFetch", json!({"url": url}));
        assert_eq!(fetch("https://docs.rs/anyhow?x=1"), None);
        for url in [
            "https://example.com/docs.rs",
            "http://docs.rs/",
            "https://docs.rs@example.com/",
            "https://docs.rs.example.com",
            "https://example.com\\@docs.rs/",
            "file:///etc/passwd",
        ] {
            assert!(fetch(url).is_some(), "{url}");
        }
        assert!(ask(&access, "WebSearch", json!({"query": "x"})).is_some());
        access.web_search = true;
        assert_eq!(ask(&access, "WebSearch", json!({"query": "x"})), None);
    }

    #[test]
    fn the_answer_is_silence_or_a_refusal_with_its_reason() {
        let (_repo, access) = repo();
        let policy = json!(access).to_string();
        let call = |path: &str| {
            json!({"tool_name": "Write", "tool_input": {"file_path": path}, "cwd": access.dir})
                .to_string()
        };
        assert_eq!(answer(&policy, &call("a.txt")), None);
        for (policy, call) in [
            (policy.as_str(), call("/etc/hosts")),
            (policy.as_str(), "not json".to_string()),
            ("{}", call("a.txt")),
        ] {
            let said: Value = serde_json::from_str(&answer(policy, &call).unwrap()).unwrap();
            let decision = &said["hookSpecificOutput"];
            assert_eq!(decision["permissionDecision"], "deny");
            let why = decision["permissionDecisionReason"].as_str().unwrap();
            assert!(why.starts_with(MARK), "{why}");
        }
    }

    #[test]
    fn a_file_of_another_phase_is_not_written() {
        let (repo, mut access) = repo();
        access.ownership.except = vec!["docs/specs/**".into()];
        let edit = |path: &Path| ask(&access, "Edit", json!({"file_path": path}));
        assert_eq!(edit(Path::new("src/a.rs")), None);
        let why = edit(&repo.path().join("docs/specs/0001-x.md")).unwrap();
        assert!(why.contains("belongs to another phase"), "{why}");
    }

    #[test]
    fn a_tool_nobody_listed_is_refused() {
        let (_repo, access) = repo();
        for tool in ["RemoteTrigger", "CronCreate", "Monitor", "mcp__x__y"] {
            assert!(ask(&access, tool, json!({})).is_some(), "{tool}");
        }
        assert_eq!(ask(&access, "Skill", json!({"skill": "develop"})), None);
        assert!(decide(&access, "not json").is_err());
        assert!(decide(&access, r#"{"tool_name": "Write", "tool_input": {}}"#).is_err());
    }
}
