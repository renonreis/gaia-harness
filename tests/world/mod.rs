//! A project with its server, GitHub, sandbox and agent, all fake: nothing leaves the test folder.
use crate::common::{self, Folder, project};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};

pub struct World {
    pub folder: Folder,
}

pub const ISSUE: &str = r#"{"data":{"viewer":{"login":"me"},"repository":{"issue":{"title":"Say hello","body":"Say hello in hello.txt.","state":"OPEN","lastEditedAt":null,"labels":{"nodes":[{"name":"ready"}]},"timelineItems":{"nodes":[{"__typename":"LabeledEvent","createdAt":"2026-01-02T00:00:00Z","actor":{"login":"me"},"label":{"name":"ready"}}]}}}}}"#;
pub const CONTRACT: &str = r##"{"contract":"# Say hello\n\n## Questions\nNone.","risk":"low","criteria":["it says hello"],"files":["hello.txt"],"docs":[],"docs_reason":"nothing to explain","questions":[],"rollback":"","success_signal":"","lines":10,"parts":[]}"##;
pub const REPORT: &str = r#"{"title":"feat: say hello","summary":"It says hello now.","criteria":[{"criterion":"It says hello","test":"check.sh"}],"decisions":[],"unplanned":[],"findings":[]}"#;
pub const PASS: &str = r#"[{"name":"checks","bucket":"pass","link":"https://github.com/o/r/actions/runs/1/job/2"}]"#;

/// Shell lines with which the fake agent hands in its answer.
pub fn answer(json: &str) -> String {
    format!(
        "cat <<'END'\n{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"total_cost_usd\":0.5,\"structured_output\":{json}}}\nEND\n"
    )
}

/// This contract with another estimate, and two parts to suggest.
#[allow(dead_code)] // not every test file uses it
pub fn sized(contract: &str, lines: u64) -> String {
    let parts =
        r#"[{"title":"Say hel","text":"Write hel in hello.txt."},{"title":"Say lo","text":"Write lo after it."}]"#;
    let all = contract.replace(r#""lines":10,"parts":[]"#, &format!(r#""lines":{lines},"parts":{parts}"#));
    assert_ne!(all, contract);
    all
}

/// What the fake reviewer hands in, twice, when these are its findings. It costs nothing, to be told apart.
pub fn review(findings: &str) -> String {
    let lists = r#""decisions":[],"undeclared":[],"false_claims":[],"withdrawn":[]"#;
    let answer = answer(&format!(r#"{{"findings":{findings},{lists}}}"#)).replace("0.5", "0");
    format!("echo '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s-1\"}}'\n{answer}")
}

#[allow(dead_code)] // not every test file uses everything
impl World {
    pub fn new(name: &str) -> Self {
        let w = Self { folder: Folder::new(name) };
        for d in ["bin", "gh", "state", "origin.git"] {
            fs::create_dir_all(w.path(d)).unwrap();
        }
        fs::copy(project().join("tests/fake/gh"), w.path("bin/gh")).unwrap();
        // The real one would answer with the person's token.
        w.program("security", "cat \"$(dirname \"$0\")/keychain\"");
        // In case the test runs on macOS without a configuration: no real warning shows up.
        fs::copy("/bin/echo", w.path("bin/osascript")).unwrap();
        w.write("gh/issue.json", ISSUE);
        w.write("gh/checks", PASS);
        w.git("origin.git", &["init", "-q", "--bare", "-b", "main"]);
        w.git("", &["clone", "-q", "origin.git", "repo"]);
        for (k, v) in [("user.name", "Me"), ("user.email", "me@users.noreply.github.com")] {
            w.git("repo", &["config", k, v]);
        }
        w.write("repo/gaia.toml", "checks = [\"sh check.sh\"]\n");
        w.write("repo/check.sh", "test \"$(cat hello.txt)\" = hello\n");
        w.write("repo/README.md", "# Project\n");
        w.write("repo/docs/adr/README.md", "# Records\n");
        w.commit("chore: start");
        w.reviewer(&review("[]"));
        w.agent(&answer(CONTRACT), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
        w
    }

    pub fn path(&self, p: &str) -> PathBuf {
        self.folder.0.join(p)
    }

    pub fn write(&self, p: &str, text: &str) {
        let p = self.path(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    /// A program that only `gaia` finds, before the real one.
    pub fn program(&self, name: &str, text: &str) {
        self.write(&format!("bin/{name}"), &format!("#!/bin/bash\n{text}\n"));
        fs::set_permissions(self.path(&format!("bin/{name}")), fs::Permissions::from_mode(0o755)).unwrap();
    }

    pub fn read(&self, p: &str) -> String {
        fs::read_to_string(self.path(p)).unwrap_or_else(|e| panic!("{p}: {e}"))
    }

    pub fn git(&self, folder: &str, args: &[&str]) -> String {
        let o = Command::new("git").args(args).current_dir(self.path(folder)).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    }

    pub fn commit(&self, message: &str) {
        self.git("repo", &["add", "-A"]);
        self.git("repo", &["commit", "-qm", message]);
        self.git("repo", &["push", "-q", "origin", "HEAD:main"]);
    }

    /// Shell scripts that take the place of the model when planning and when writing. `$W` is the test folder.
    pub fn agent(&self, plan: &str, execute: &str) {
        let w = self.folder.0.display();
        let text = format!(
            "W='{w}'\nif grep -q '^# Review' ../instructions.md; then . \"$W/reviewer.sh\"; exit; fi\nif grep -q '^# Execute' ../instructions.md; then\n echo execute >> \"$W/log\"\n{execute}\nelse\n echo plan >> \"$W/log\"\n{plan}\nfi\n"
        );
        self.write("agent.sh", &text);
    }

    /// Shell line that says, as the real layer does, that this use of the agent got a `subscription` token or an `api_key`.
    pub fn paid_by(kind: &str) -> String {
        format!("echo {kind} >> \"$GAIA_STATE/runs/$GAIA_RUN/paid-by\"\n")
    }

    /// Shell lines for both answers of the reviewer. How many times it worked is in `reviews`, apart from the log.
    pub fn reviewer(&self, lines: &str) {
        self.write("reviewer.sh", &format!("[ -n \"$GAIA_RESUME\" ] || echo review >> \"$W/reviews\"\n{lines}"));
    }

    pub fn reviews(&self) -> usize {
        fs::read_to_string(self.path("reviews")).map_or(0, |t| t.lines().count())
    }

    /// Where each use of the agent that wrote, or of the one that reviewed, left its logs, in order.
    pub fn runs(&self, reviewer: bool) -> Vec<PathBuf> {
        let mut all: Vec<_> = fs::read_dir(self.path("state/runs")).unwrap().map(|e| e.unwrap().path()).collect();
        all.retain(|run| {
            fs::read_to_string(run.join("instructions.md")).unwrap().starts_with("# Review\n") == reviewer
        });
        all.sort();
        all
    }

    /// Checks that pass with `hello.txt`. While `cut` exists and `file` does too, they run these lines first.
    pub fn cut_checks(&self, file: &str, lines: &str) {
        let slow =
            format!("W='{}'; if [ -e \"$W/cut\" ] && [ -e {file} ]; then {lines}; fi\n", self.folder.0.display());
        self.write("repo/check.sh", &(slow + "test \"$(cat hello.txt)\" = hello\n"));
        self.commit("test: a check that is cut");
        self.write("cut", "");
    }

    /// After checks that were cut, the next run goes on from `file`, which an agent handed in, and gets to the end.
    pub fn goes_on_after_cut_checks(&self, file: &str, log: &str) {
        for file in ["cut", "state/disk", "state/docker-down"] {
            let _ = fs::remove_file(self.path(file));
        }
        self.agent("exit 1", &format!("[ -e {file} ] || exit 1\n{}", answer(REPORT)));
        let (code, text) = self.gaia(&["run", "7"]);
        assert_eq!((code, self.log().as_str()), (Some(0), log), "{text}");
        let request = fs::read_to_string(self.runs(false).pop().unwrap().join("request.md")).unwrap();
        assert!(!request.contains("check.sh` failed"), "a check that was cut says nothing about the change: {request}");
    }

    /// Kills gaia once the agent creates the file `writing`: no chance to clean up.
    pub fn kill_while_writing(&self, args: &[&str]) {
        self.kill_command(&mut self.command(args));
    }

    pub fn kill_command(&self, command: &mut Command) {
        let mut child = command.stdin(std::process::Stdio::null()).spawn().unwrap();
        let start = std::time::Instant::now();
        while !self.path("writing").exists() {
            assert!(start.elapsed().as_secs() < 90, "the agent did not start");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        child.kill().unwrap();
        child.wait().unwrap();
    }

    /// As if the last task had been at work for this long.
    pub fn used(&self, seconds: u64) {
        let record = rusqlite::Connection::open(self.path("state/gaia.db")).unwrap();
        record.execute("UPDATE tasks SET seconds = ?1 WHERE id = (SELECT max(id) FROM tasks)", [seconds]).unwrap();
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut c = common::gaia(args);
        let path = format!("{}:{}", self.path("bin").display(), std::env::var("PATH").unwrap());
        c.current_dir(self.path("repo")).env("PATH", path);
        for (name, value) in [
            ("GAIA_STATE", self.path("state")),
            ("GAIA_CONFIG", self.path("config")),
            ("GAIA_LAYER", project().join("tests/fake/layer.sh")),
            ("GAIA_REAL_LAYER", project().join("sandbox/lib.sh")),
            ("GAIA_FAKE_AGENT", self.path("agent.sh")),
            ("FAKE_GH", self.path("gh")),
            ("GAIA_POLL_MS", Path::new("1").into()),
            ("GAIA_DISK_PATIENCE_MS", Path::new("4000").into()),
        ] {
            c.env(name, value);
        }
        c
    }

    pub fn gaia(&self, args: &[&str]) -> (Option<i32>, String) {
        let Output { status, stdout, stderr } = common::run(&mut self.command(args), "");
        let text = String::from_utf8([stdout, stderr].concat()).unwrap();
        (status.code(), text)
    }

    pub fn start(&self, args: &[&str]) -> Child {
        self.command(args).stdin(std::process::Stdio::null()).spawn().unwrap()
    }

    /// Stages the agent went through, in order.
    pub fn log(&self) -> String {
        self.read("log").split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn sandboxes(&self) -> usize {
        fs::read_dir(self.path("state/fake")).map_or(0, |d| d.count())
    }

    pub fn worktrees(&self) -> usize {
        self.git("repo", &["worktree", "list"]).lines().count() - 1
    }

    pub fn branches(&self) -> String {
        self.git("origin.git", &["branch", "--format=%(refname:short)"])
    }
}
