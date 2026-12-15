//! Thin wrappers over the `git` command line.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::process;

/// For what talks to a remote.
const NETWORK_TIMEOUT: Duration = Duration::from_secs(300);

/// Never runs the repository's hooks. They may live in the worktree, as they
/// do with Husky, and then the agent wrote them; Gaia's git runs outside the
/// sandbox.
fn command(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args);
    command
}

/// Runs `git` in `dir` and returns what it printed, without the final
/// newline. A failing command is an error that carries git's own message.
pub fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let output = command(dir, args)
        .output()
        .with_context(|| format!("could not run git {}", args.join(" ")))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        bail!("git {} failed: {}", args.join(" "), message.trim());
    }
    let printed = String::from_utf8_lossy(&output.stdout);
    Ok(printed.trim_end_matches('\n').to_string())
}

/// Runs a `git` that talks to a remote. Nobody is there to type a password, so
/// git does not ask for one, and what hangs is stopped.
pub fn remote(dir: &Path, args: &[&str]) -> Result<()> {
    let mut command = command(dir, args);
    let done = process::run(command.env("GIT_TERMINAL_PROMPT", "0"), NETWORK_TIMEOUT)
        .with_context(|| format!("could not run git {}", args.join(" ")))?;
    if done.timed_out {
        bail!("git {} took too long", args.join(" "));
    }
    if !done.success {
        bail!("git {} failed: {}", args.join(" "), done.output.trim());
    }
    Ok(())
}

/// Whether `git` with these arguments exits with success.
pub fn succeeds(dir: &Path, args: &[&str]) -> bool {
    command(dir, args)
        .output()
        .is_ok_and(|output| output.status.success())
}

/// The top folder of the working tree that holds `dir`.
pub fn repo_root(dir: &Path) -> Result<PathBuf> {
    git(dir, &["rev-parse", "--show-toplevel"])
        .map(PathBuf::from)
        .with_context(|| format!("{} is not inside a git repository", dir.display()))
}

/// The `.git` folder shared by every worktree of the repository.
pub fn common_dir(dir: &Path) -> Result<PathBuf> {
    git(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .map(PathBuf::from)
}

/// Whether the working tree has anything not yet committed.
pub fn is_dirty(dir: &Path) -> Result<bool> {
    Ok(!git(dir, &["status", "--porcelain"])?.is_empty())
}

/// Turns the files in `dir` into a repository with one commit on `main`. It
/// gets an identity of its own, since a machine may have none configured.
pub fn init(dir: &Path, message: &str) -> Result<()> {
    git(dir, &["init", "--quiet", "--initial-branch=main"])?;
    git(dir, &["config", "user.name", "Gaia"])?;
    git(dir, &["config", "user.email", "gaia@localhost.invalid"])?;
    git(dir, &["config", "commit.gpgsign", "false"])?;
    git(dir, &["add", "-A"])?;
    git(dir, &["commit", "--quiet", "-m", message])?;
    Ok(())
}

pub fn head(dir: &Path) -> Result<String> {
    git(dir, &["rev-parse", "HEAD"])
}
