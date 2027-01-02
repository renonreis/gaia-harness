//! What is checked by code before anything leaves this computer: texts, secrets, protected paths and risk.
use crate::config::{AskProtected, Project};
use crate::git::Changed;
use crate::{Result, cmd, fail, private};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Stdio};

/// The same rules the hook and CI use.
const RULES: &str = include_str!("../scripts/rules.sh");

/// The instructions and the limits of the next tasks. No task changes them without the person.
const PROTECTED: [&str; 8] =
    [".github/", ".githooks/", ".claude/", "AGENTS.md", "CLAUDE.md", "gaia.toml", "deploy/", ".gitmodules"];

const SENSITIVE: [&str; 15] = [
    "Cargo.toml",
    "Cargo.lock",
    "package.json",
    "pnpm-lock.yaml",
    "package-lock.json",
    "yarn.lock",
    "pnpm-workspace.yaml",
    ".npmrc",
    ".pnpmfile.cjs",
    "rust-toolchain.toml",
    "deny.toml",
    "build.rs",
    "Dockerfile",
    "migrations/",
    ".cargo/",
];

pub const LOCKS: [&str; 4] = ["Cargo.lock", "pnpm-lock.yaml", "package-lock.json", "yarn.lock"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    Low,
    Medium,
    High,
}

impl Risk {
    /// From the record.
    pub fn read(name: &str) -> Option<Self> {
        serde_json::from_value(name.into()).ok()
    }
}

impl std::fmt::Display for Risk {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        })
    }
}

/// `kind`: `text`, `title` or `secrets`. The error says what was found, without repeating a secret.
pub fn rule(kind: &str, text: &str) -> std::result::Result<(), String> {
    match cmd::run(cmd::new("bash").args(["-c", RULES, "rules.sh", kind]), text.as_bytes()) {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn no_secrets(what: &str, text: &str) -> Result<()> {
    rule("secrets", text).or_else(|e| fail(format!("{what} seems to have a secret: {e}")))
}

/// The line of a log in the place of what could not be searched. The one of the events is an event too.
const MISSING: &str = "gaia: the search for keys failed, so the rest was not written here";
pub const MISSING_EVENTS: &str =
    r#"{"type":"gaia","subtype":"not_written","text":"the search for keys failed, so the rest was not written here"}"#;

/// The end of what a program printed that stays in memory.
const END: usize = 64 << 10;

/// A log of a run. What is written to it goes through the search for keys first, in memory, and only what comes out of
/// the search reaches the disk. If the search fails, a line says so in the place of the rest, and that is not an error:
/// a log is not worth a task.
pub struct Log {
    file: File,
    events: bool,
    /// The search, which writes to the file by itself. It starts with the first text.
    search: Option<Child>,
    missing: bool,
}

impl Log {
    /// Goes on after what is already there.
    pub fn open(path: &Path) -> Result<Self> {
        let file = private::options().read(true).append(true).open(path)?;
        Ok(Self { file, events: false, search: None, missing: false })
    }

    /// The same, when each line is an event in JSON, and stays one.
    pub fn events(path: &Path) -> Result<Self> {
        let mut log = Self::open(path)?;
        log.events = true;
        Ok(log)
    }

    /// The whole text of a log that starts over.
    pub fn whole(path: &Path, text: &[u8]) -> Result<()> {
        private::write(path, "")?;
        let mut log = Self::open(path)?;
        log.write(text)?;
        log.close()
    }

    pub fn write(&mut self, text: &[u8]) -> Result<()> {
        if self.missing || text.is_empty() {
            return Ok(());
        }
        if self.search.is_none() {
            let mut c = cmd::new("bash");
            c.args(["-c", RULES, "rules.sh", "redact", if self.events { "events" } else { "text" }]);
            // In its own process group, so that Ctrl-C does not reach it: it ends with its input, also if `gaia` dies.
            c.process_group(0).stdin(Stdio::piped()).stdout(self.file.try_clone()?).stderr(Stdio::null());
            self.search = c.spawn().ok();
        }
        let input = self.search.as_mut().and_then(|search| search.stdin.as_mut());
        if input.is_some_and(|input| input.write_all(text).is_ok()) { Ok(()) } else { self.end(true) }
    }

    /// Waits until everything is in the file.
    pub fn close(mut self) -> Result<()> {
        self.end(false)
    }

    /// Writes everything that comes from `input`, and returns the end of it as it came. It always reads until there is
    /// nothing more, so that whoever prints it is never held.
    pub fn copy(mut self, mut input: impl Read) -> (Vec<u8>, Result<()>) {
        let (mut last, mut piece, mut result) = (Vec::new(), [0; 8192], Ok(()));
        loop {
            match input.read(&mut piece) {
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    last.extend_from_slice(&piece[..n]);
                    last.drain(..last.len().saturating_sub(END));
                    result = result.and_then(|()| self.write(&piece[..n]));
                }
            }
        }
        (last, result.and_then(|()| self.close()))
    }

    fn end(&mut self, failed: bool) -> Result<()> {
        let search = self.search.take().map(|mut search| {
            drop(search.stdin.take());
            search.wait().is_ok_and(|status| status.success())
        });
        if self.missing || !failed && search != Some(false) {
            return Ok(());
        }
        self.missing = true;
        // It may have ended in the middle of a line.
        let mut last = *b"\n";
        if self.file.seek(SeekFrom::End(-1)).is_ok() {
            self.file.read_exact(&mut last)?;
        }
        let start = if last == *b"\n" { "" } else { "\n" };
        let line = if self.events { MISSING_EVENTS } else { MISSING };
        Ok(self.file.write_all(format!("{start}{line}\n").as_bytes())?)
    }
}

impl Drop for Log {
    fn drop(&mut self) {
        let _ = self.end(false);
    }
}

/// `docs/` covers the folder; `Dockerfile` covers a file with that name in any folder. Upper and lower case are the
/// same, as on macOS.
pub fn covers(rule: &str, path: &str) -> bool {
    let (rule, path) = (rule.trim_start_matches("./").to_lowercase(), path.to_lowercase());
    match rule.strip_suffix('/') {
        Some(folder) if folder.contains('/') => path.starts_with(&rule),
        Some(folder) => path.split('/').rev().skip(1).any(|part| part == folder),
        None if rule.contains('/') => path == rule,
        None => path.rsplit('/').next() == Some(rule.as_str()),
    }
}

fn any<S: AsRef<str>>(rules: &[S], path: &str) -> bool {
    rules.iter().any(|r| covers(r.as_ref(), path))
}

/// The protected files, ready to be shown: first the ones that are not sent before the person looks at them, and then the
/// ones that are, and wait at the merge. What is on the list of `gaia` never waits only there.
pub fn protected(files: &[Changed], project: &Project) -> (Vec<String>, Vec<String>) {
    let all = files.iter().map(|f| &f.path).filter(|p| any(&PROTECTED, p) || any(&project.protected, p));
    let (before, merge): (Vec<_>, Vec<_>) =
        all.partition(|p| project.ask_protected == AskProtected::Sending || any(&PROTECTED, p));
    let shown = |all: Vec<&String>| all.into_iter().map(|p| cmd::name(p)).collect();
    (shown(before), shown(merge))
}

/// Generated files do not count: nobody reads them line by line.
pub fn lines(files: &[Changed]) -> u64 {
    files.iter().filter(|f| !any(&LOCKS, &f.path)).map(|f| f.added + f.removed).sum()
}

/// Risk of what was actually written, with the reasons. When in doubt, the higher one.
pub fn risk(files: &[Changed], added: &str, sensitive: &[String], protected: &[String]) -> (Risk, Vec<String>) {
    let mut reasons = Vec::new();
    for f in files {
        let p = &f.path;
        let reason = if any(&PROTECTED, p) || any(protected, p) {
            "protected path"
        } else if any(&SENSITIVE, p) || p.contains("Dockerfile") || any(sensitive, p) {
            "dependency, build or sensitive path"
        } else if f.mode == "120000" || f.mode == "160000" {
            "link to another place"
        } else if is_test(p) && f.removed > f.added {
            "test deleted or reduced"
        } else if f.binary {
            "binary file"
        } else {
            continue;
        };
        reasons.push(format!("`{}`: {reason}", cmd::name(p)));
    }
    let words = [
        "unsafe {",
        "unsafe{",
        "unsafe fn",
        "unsafe impl",
        "drop table",
        "delete from",
        "alter table",
        "truncate table",
    ];
    let added = added.to_lowercase();
    reasons.extend(words.iter().filter(|w| added.contains(*w)).map(|w| format!("the change adds `{w}`")));
    if !reasons.is_empty() {
        return (Risk::High, reasons);
    }
    if files.iter().all(|f| is_test(&f.path) || is_document(&f.path)) {
        return (Risk::Low, vec!["only documentation and tests".into()]);
    }
    (Risk::Medium, vec!["changes code that runs".into()])
}

pub fn is_document(path: &str) -> bool {
    path.ends_with(".md") || path.starts_with("docs/")
}

fn is_test(path: &str) -> bool {
    path.starts_with("tests/") || path.contains("/tests/") || path.contains(".test.") || path.contains(".spec.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> Changed {
        Changed { path: path.into(), status: 'M', mode: "100644".into(), added: 2, removed: 1, binary: false }
    }

    fn level(files: &[Changed], added: &str) -> Risk {
        risk(files, added, &["src/auth/".into()], &["sandbox/".into()]).0
    }

    #[test]
    fn the_highest_file_sets_the_risk() {
        assert_eq!(level(&[file("README.md"), file("tests/a.rs")], ""), Risk::Low);
        for path in ["src/a.rs", "CMakeLists.txt"] {
            assert_eq!(level(&[file("README.md"), file(path)], ""), Risk::Medium, "{path}");
        }
        for path in [
            ".github/workflows/ci.yml",
            "AGENTS.md",
            "docs/AGENTS.md",
            "Cargo.toml",
            "crates/a/Cargo.lock",
            "sandbox/lib.sh",
            "src/auth/login.rs",
            "app/Dockerfile.web",
            "db/migrations/1.sql",
            "packages/a/.npmrc",
            ".claude/settings.json",
        ] {
            assert_eq!(level(&[file("README.md"), file(path)], ""), Risk::High, "{path}");
        }
        for text in ["drop table users;", "let x = unsafe{ y() };"] {
            assert_eq!(level(&[file("src/a.rs")], text), Risk::High, "{text}");
        }
    }

    #[test]
    fn links_binaries_and_reduced_tests_are_high_risk() {
        let link = Changed { mode: "120000".into(), ..file("docs/a.md") };
        let binary = Changed { binary: true, ..file("docs/a.png") };
        let deleted = Changed { added: 0, ..file("tests/a.rs") };
        let emptied = Changed { removed: 90, ..file("tests/a.rs") };
        for f in [link, binary, deleted, emptied] {
            assert_eq!(level(std::slice::from_ref(&f), ""), Risk::High, "{f:?}");
        }
    }

    #[test]
    fn a_rule_covers_a_folder_or_a_name() {
        assert!(covers("docs/adr/", "docs/adr/0001.md") && !covers("docs/adr/", "docs/a.md"));
        assert!(covers("AGENTS.md", "web/Agents.md") && !covers("AGENTS.md", "MY-AGENTS.md"));
        assert!(covers("src/a.rs", "src/a.rs") && !covers("src/a.rs", "x/src/a.rs"));
        assert!(!covers("deploy/", "src/deploy.rs"));
    }

    #[test]
    fn the_files_with_the_gates_of_this_project_wait_for_the_person() {
        let project: Project = toml::from_str(include_str!("../gaia.toml")).unwrap();
        for path in [
            "sandbox/lib.sh",
            "scripts/rules.sh",
            "stages/execute.md",
            "deny.toml",
            "src/config.rs",
            "src/guard.rs",
            "src/layer.rs",
            "src/review.rs",
            "src/write.rs",
            "src/publish.rs",
            "src/task.rs",
            "src/agent.rs",
        ] {
            assert_eq!(protected(&[file("README.md"), file(path)], &project), (vec![path.into()], vec![]));
        }
    }

    #[test]
    fn the_option_never_lets_the_fixed_list_wait_only_at_the_merge() {
        let mut project: Project = toml::from_str("protected = [\"scripts/\", \"docs/AGENTS.md\"]").unwrap();
        let fixed = [
            ".github/workflows/ci.yml",
            ".githooks/commit-msg",
            "web/.claude/settings.json",
            "docs/AGENTS.md",
            "scripts/CLAUDE.md",
            "GAIA.toml",
            "deploy/run.sh",
            ".gitmodules",
        ]
        .map(String::from);
        let files: Vec<_> = fixed.iter().map(|p| file(p)).chain([file("scripts/a.sh"), file("src/a.rs")]).collect();
        let all = [&fixed[..], &["scripts/a.sh".into()]].concat();
        assert_eq!(protected(&files, &project), (all, vec![]));
        project.ask_protected = AskProtected::Merge;
        assert_eq!(protected(&files, &project), (fixed.to_vec(), vec!["scripts/a.sh".into()]));
    }

    #[test]
    fn generated_files_do_not_count_as_lines() {
        assert_eq!(lines(&[file("Cargo.lock"), file("src/a.rs")]), 3);
    }

    #[test]
    fn the_rules_are_the_same_as_in_ci() {
        assert!(rule("title", "feat: add a flag").is_ok());
        assert!(rule("title", "Add a flag").is_err());
        assert!(rule("text", "Co-authored-by: X <x@example.com>").is_err());
        let secret = ["gh", "p_", &"a1".repeat(18)].concat();
        let error = rule("secrets", &format!("key = {secret}")).unwrap_err();
        assert!(!error.contains(&secret), "{error}");
        assert!(rule("secrets", "nothing here").is_ok());
    }
}
