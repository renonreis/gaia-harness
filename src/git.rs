//! Git on the host. The worktree receives what the agent wrote, so nothing in it is executed: hooks are off, and its
//! files are only read through Git.
use crate::{Result, cmd, fail};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Repo(pub PathBuf);

/// One file of the change, as Git sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Changed {
    pub path: String,
    /// `A` added, `M` modified, `D` deleted, `T` type changed.
    pub status: char,
    /// File mode after the change: `120000` is a symbolic link and `160000` another repository.
    pub mode: String,
    /// Added and removed lines; `None` for a binary file.
    pub lines: Option<u64>,
}

impl Repo {
    pub fn here() -> Result<Self> {
        let top = cmd::text(Command::new("git").args(["rev-parse", "--show-toplevel"]))?;
        Ok(Self(top.into()))
    }

    pub fn git(&self, args: &[&str]) -> Command {
        let mut c = Command::new("git");
        c.args(["-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false", "-C"]).arg(&self.0).args(args);
        // A variable from whoever called gaia could point to another repository.
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            c.env_remove(name);
        }
        c
    }

    pub fn text(&self, args: &[&str]) -> Result<String> {
        cmd::text(&mut self.git(args))
    }

    /// Latest commit of a branch on the server.
    pub fn fetch(&self, branch: &str) -> Result<String> {
        let refs = format!("+refs/heads/{branch}:refs/remotes/origin/{branch}");
        self.text(&["fetch", "--quiet", "--no-tags", "origin", &refs])?;
        self.text(&["rev-parse", "--verify", &format!("refs/remotes/origin/{branch}^{{commit}}")])
    }

    /// Contents of a file in a commit, or nothing if it is not there.
    pub fn show(&self, commit: &str, path: &str) -> Result<Option<String>> {
        let output = cmd::run(&mut self.git(&["show", &format!("{commit}:{path}")]), b"")?;
        Ok(output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned()))
    }

    /// The project as it is in a commit. Files outside Git, where secrets usually live, do not go in.
    pub fn archive(&self, commit: &str) -> Result<Vec<u8>> {
        cmd::ok(&mut self.git(&["archive", "--format=tar", commit]), b"")
    }

    pub fn has(&self, commit: &str) -> bool {
        self.text(&["cat-file", "-e", &format!("{commit}^{{commit}}")]).is_ok()
    }

    /// Worktree of the task, in the base commit and with nothing else.
    pub fn worktree(&self, path: &Path, branch: &str, commit: &str) -> Result<Repo> {
        self.remove_worktree(path, branch)?;
        let text = path.to_string_lossy();
        self.text(&["worktree", "add", "--quiet", "-B", branch, &text, commit])?;
        Ok(Repo(path.to_path_buf()))
    }

    pub fn remove_worktree(&self, path: &Path, branch: &str) -> Result<()> {
        if path.exists() {
            self.text(&["worktree", "remove", "--force", &path.to_string_lossy()])?;
        }
        self.text(&["worktree", "prune"])?;
        if self.text(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok() {
            self.text(&["branch", "--quiet", "-D", branch])?;
        }
        Ok(())
    }

    /// Leaves the worktree with exactly this change on top of the commit, and returns what changed.
    pub fn apply(&self, commit: &str, diff: &[u8]) -> Result<Vec<Changed>> {
        self.text(&["reset", "--quiet", "--hard", commit])?;
        self.text(&["clean", "-ffdxq"])?;
        // Git itself refuses paths outside the worktree, inside .git or through symbolic links.
        cmd::ok(&mut self.git(&["apply", "--index", "--binary", "--whitespace=nowarn", "-"]), diff)?;
        self.changed(commit)
    }

    /// Identifies the content that is about to be sent: any change in it gives another name.
    pub fn tree(&self) -> Result<String> {
        self.text(&["write-tree"])
    }

    pub fn changed(&self, commit: &str) -> Result<Vec<Changed>> {
        let list = |option: &str| -> Result<Vec<String>> {
            let args = ["diff", "--cached", "--no-renames", "--no-ext-diff", "--no-textconv", "-z", option, commit];
            let output = cmd::ok(&mut self.git(&args), b"")?;
            let text = String::from_utf8_lossy(&output).into_owned();
            Ok(text.split('\0').filter(|p| !p.is_empty()).map(String::from).collect())
        };
        let (raw, count) = (list("--raw")?, list("--numstat")?);
        if raw.len() != count.len() * 2 {
            return fail("could not read the list of changed files");
        }
        // Raw: ":old new hash hash status", path. Numstat: "added removed path". Both in the same order.
        let files = raw.chunks(2).zip(&count).map(|(r, n)| {
            let field: Vec<&str> = r[0].split(' ').collect();
            let n: Vec<&str> = n.splitn(3, '\t').collect();
            Changed {
                path: r[1].clone(),
                status: field.last().and_then(|s| s.chars().next()).unwrap_or('?'),
                mode: field.get(1).unwrap_or(&"").to_string(),
                lines: n[0].parse::<u64>().ok().zip(n.get(1).and_then(|x| x.parse::<u64>().ok())).map(|(a, b)| a + b),
            }
        });
        Ok(files.collect())
    }

    /// Added lines, for the checks that look at the content.
    pub fn added(&self, commit: &str) -> Result<String> {
        let args = ["diff", "--cached", "--no-ext-diff", "--no-textconv", "--unified=0", commit];
        let diff = cmd::ok(&mut self.git(&args), b"")?;
        let text = String::from_utf8_lossy(&diff).into_owned();
        Ok(text
            .lines()
            .filter(|l| l.starts_with('+') && !l.starts_with("+++ "))
            .map(|l| format!("{}\n", &l[1..]))
            .collect())
    }

    pub fn commit(&self, message: &str) -> Result<String> {
        self.text(&["-c", "commit.gpgsign=false", "commit", "--quiet", "--no-verify", "-m", message])?;
        self.text(&["rev-parse", "HEAD"])
    }

    pub fn push(&self, branch: &str, expected: Option<&str>) -> Result<()> {
        // It only replaces what gaia itself sent before: if someone else pushed, it fails.
        let lease = format!("--force-with-lease=refs/heads/{branch}:{}", expected.unwrap_or_default());
        self.text(&["push", "--quiet", "--no-verify", &lease, "origin", &format!("HEAD:refs/heads/{branch}")])?;
        Ok(())
    }

    /// Commit of the branch on the server, if it is there.
    pub fn remote(&self, branch: &str) -> Result<Option<String>> {
        let line = self.text(&["ls-remote", "origin", &format!("refs/heads/{branch}")])?;
        Ok(line.split_whitespace().next().map(String::from))
    }
}
