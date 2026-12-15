//! From a verified branch to a pull request, and what became of it.
//!
//! This is the only place Gaia writes to the outside, and it stops at the
//! pull request: merging is for a person.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use regex::Regex;

use crate::config::{Land, Language};
use crate::git::{self, git};
use crate::phase;
use crate::process;
use crate::run::{self, Summary};
use crate::store::Work;
use crate::workspace::BRANCH_PREFIX;

/// What GitHub takes.
const TITLE_MAX_CHARS: usize = 256;
const GH_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullState {
    Open,
    Merged,
    /// Closed without merging.
    Closed,
}

/// The place where pull requests are.
pub trait Forge {
    /// Fails when a pull request could not be opened now. Asked before a card
    /// costs anything.
    fn ready(&self) -> Result<()>;
    /// The address of the open pull request of a branch.
    fn find(&self, branch: &str) -> Result<Option<String>>;
    /// Opens one and returns its address.
    fn create(&self, branch: &str, title: &str, body: &str) -> Result<String>;
    fn state(&self, pull_request: &str) -> Result<PullState>;
}

/// GitHub, through the `gh` program the user installed and logged in to.
pub struct Gh {
    program: String,
    dir: PathBuf,
    /// The address of the remote. Left to choose, `gh` opens the pull request
    /// of a fork in the project it came from.
    repo: String,
    base: String,
}

impl Gh {
    pub fn new(root: &Path, land: &Land) -> Result<Self> {
        let repo = git(root, &["remote", "get-url", &land.remote])
            .with_context(|| format!("no remote {:?} to send a branch to", land.remote))?;
        Ok(Self {
            program: "gh".to_string(),
            dir: root.to_path_buf(),
            repo,
            base: land.base.clone(),
        })
    }

    fn run(&self, args: &[&str]) -> Result<String> {
        // Not every argument: one of them is the whole text.
        let what = format!("gh {}", args[..2].join(" "));
        let mut command = Command::new(&self.program);
        command
            .args(args)
            .current_dir(&self.dir)
            .env("GH_PROMPT_DISABLED", "1");
        let done = process::run(&mut command, GH_TIMEOUT)
            .with_context(|| format!("could not run {what}: is the GitHub CLI installed?"))?;
        if done.timed_out {
            bail!("{what} took too long");
        }
        if !done.success {
            bail!("{what} failed: {}", done.output.trim());
        }
        Ok(done.stdout.trim().to_string())
    }
}

impl Forge for Gh {
    fn ready(&self) -> Result<()> {
        self.run(&["pr", "list", "--repo", &self.repo, "--limit", "1"])?;
        Ok(())
    }

    fn find(&self, branch: &str) -> Result<Option<String>> {
        let found = self.run(&[
            "pr",
            "list",
            "--repo",
            &self.repo,
            "--head",
            branch,
            "--base",
            &self.base,
            "--state",
            "open",
            "--json",
            "url",
            "--jq",
            ".[0].url // empty",
        ])?;
        Ok((!found.is_empty()).then_some(found))
    }

    fn create(&self, branch: &str, title: &str, body: &str) -> Result<String> {
        let printed = self.run(&[
            "pr",
            "create",
            "--repo",
            &self.repo,
            "--head",
            branch,
            "--base",
            &self.base,
            &format!("--title={title}"),
            &format!("--body={body}"),
        ])?;
        let url = printed.lines().rfind(|line| line.starts_with("https://"));
        url.map(str::to_string)
            .with_context(|| format!("gh pr create gave no address: {printed:?}"))
    }

    fn state(&self, pull_request: &str) -> Result<PullState> {
        let state = self.run(&[
            "pr",
            "view",
            pull_request,
            "--json",
            "state",
            "--jq",
            ".state",
        ])?;
        match state.as_str() {
            "OPEN" => Ok(PullState::Open),
            "MERGED" => Ok(PullState::Merged),
            "CLOSED" => Ok(PullState::Closed),
            other => bail!("{pull_request} is in an unknown state: {other:?}"),
        }
    }
}

/// The commit the base branch is at now in the remote.
pub fn fetch_base(root: &Path, land: &Land) -> Result<String> {
    let Land { remote, base, .. } = land;
    let here = format!("refs/remotes/{remote}/{base}");
    let refspec = format!("+refs/heads/{base}:{here}");
    let args = ["fetch", "--quiet", "--no-tags", remote, &refspec];
    git::remote(root, &args)?;
    git(root, &["rev-parse", "--verify", &here])
}

/// Sends the branch and opens its pull request. Safe to repeat: what was done
/// the last time is found, not done twice.
pub fn publish(root: &Path, land: &Land, forge: &dyn Forge, work: &Work) -> Result<String> {
    // The commit that passed, whatever the branch is at now.
    let refspec = format!("{}:refs/heads/{}", work.commit, work.branch);
    git::remote(root, &["push", "--quiet", &land.remote, &refspec])?;
    if let Some(open) = forge.find(&work.branch)? {
        return Ok(open);
    }
    forge.create(&work.branch, &work.title, &work.body)
}

/// The title and the body of the pull request of a card that passed. `text`
/// is what the phase that documents left, with the title on the first line.
pub fn describe(
    task: &str,
    text: Option<&str>,
    summary: &Summary,
    language: Language,
) -> (String, String) {
    let whole = text.unwrap_or(task).trim();
    let (title, body) = whole.split_once('\n').unwrap_or((whole, ""));
    let title = title.trim_start_matches('#').trim();
    let run = summary.log.file_stem().unwrap_or_default();
    let body = format!(
        "{}\n\n---\nGaia run `{}`: {}\n",
        quiet(body.trim()),
        run.to_string_lossy(),
        facts(summary, language)
    );
    (
        run::cut(title, TITLE_MAX_CHARS),
        body.trim_start().to_string(),
    )
}

/// What Gaia saw for itself. The verdicts stay as the phases gave them.
fn facts(summary: &Summary, language: Language) -> String {
    let (depth, rounds) = (summary.depth.name(), summary.attempts);
    let untested = summary.untested.join(", ");
    let (done, verification, review, no_test) = match language {
        Language::En => (
            format!(
                "`{depth}` card, done in {rounds} {} with every check passing.",
                if rounds == 1 { "round" } else { "rounds" }
            ),
            "Verification",
            "Review",
            format!("No test names {untested}."),
        ),
        Language::Pt => (
            format!(
                "card `{depth}`, pronto em {rounds} {}, com todos os checks passando.",
                if rounds == 1 { "rodada" } else { "rodadas" }
            ),
            "Verificação",
            "Review",
            format!("Nenhum teste cita {untested}."),
        ),
    };
    let mut facts = vec![done];
    if let Some(verdict) = &summary.verified {
        facts.push(format!("{verification}: {verdict}."));
    }
    if let Some(verdict) = &summary.review {
        let slug = summary.branch.strip_prefix(BRANCH_PREFIX);
        facts.push(match slug {
            // What was left open is for whoever reads this to judge.
            Some(slug) if !phase::approves(verdict) => {
                format!("**{review}: {verdict}**, `{}`.", phase::review_path(slug))
            }
            _ => format!("{review}: {verdict}."),
        });
    }
    if !untested.is_empty() {
        facts.push(no_test);
    }
    facts.join(" ")
}

/// Puts each `@name` in backticks. GitHub notifies whoever has that name, and
/// the text is full of `@scope/package` and `@decorator`.
fn quiet(text: &str) -> String {
    let name = Regex::new(r"(^|[^\w`/@])(@[A-Za-z0-9][\w./-]*\w|@[A-Za-z0-9])").expect("valid");
    let mut fenced = false;
    let lines = text.lines().map(|line| {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if fenced {
            return line.to_string();
        }
        // Every other piece is already code.
        let pieces = line.split('`').enumerate().map(|(at, piece)| {
            if at % 2 == 1 {
                piece.to_string()
            } else {
                name.replace_all(piece, "$1`$2`").into_owned()
            }
        });
        pieces.collect::<Vec<_>>().join("`")
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Depth;
    use crate::testing::{Repo, fake_forge::FakeForge, repo_with, write};

    /// A repository with a bare one as its `origin`, and the work of a card in
    /// a branch of it.
    fn repo() -> (Repo, tempfile::TempDir, Work) {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let remote = crate::testing::remote_of(&repo);
        git(repo.path(), &["checkout", "--quiet", "-b", "gaia/a"]).unwrap();
        write(repo.path(), "a.txt", "two\n");
        git(repo.path(), &["commit", "--quiet", "-am", "Two"]).unwrap();
        let work = Work {
            branch: "gaia/a".to_string(),
            worktree: String::new(),
            commit: git::head(repo.path()).unwrap(),
            title: "Two".to_string(),
            body: "It was one.".to_string(),
        };
        (repo, remote, work)
    }

    #[test]
    fn the_commit_that_passed_is_sent_and_gets_one_pull_request() {
        let (repo, remote, work) = repo();
        // What came after it was never checked.
        write(repo.path(), "a.txt", "three\n");
        git(repo.path(), &["commit", "--quiet", "-am", "Three"]).unwrap();
        let forge = FakeForge::default();
        let land = Land::default();

        let url = publish(repo.path(), &land, &forge, &work).unwrap();
        let again = publish(repo.path(), &land, &forge, &work).unwrap();

        assert_eq!(url, again);
        assert_eq!(forge.titles(), ["Two"]);
        assert_eq!(forge.pulls.lock().unwrap()[0].body, "It was one.");
        let sent = git(remote.path(), &["rev-parse", "gaia/a"]).unwrap();
        assert_eq!(sent, work.commit);
    }

    #[test]
    fn a_branch_that_cannot_be_sent_opens_no_pull_request() {
        let (repo, remote, work) = repo();
        let gone = remote.path().join("gone");
        let land = Land {
            remote: gone.to_string_lossy().into_owned(),
            ..Land::default()
        };
        let forge = FakeForge::default();
        let error = publish(repo.path(), &land, &forge, &work).unwrap_err();
        assert!(error.to_string().contains("git push"), "{error}");
        assert!(forge.titles().is_empty());
    }

    #[test]
    fn cards_start_from_where_the_remote_is_and_not_from_the_checkout() {
        let (repo, _remote, _) = repo();
        let base = fetch_base(repo.path(), &Land::default()).unwrap();
        assert_eq!(base, git(repo.path(), &["rev-parse", "main"]).unwrap());
        assert_ne!(base, git::head(repo.path()).unwrap());
    }

    #[test]
    fn the_text_is_what_the_agent_wrote_and_what_gaia_saw() {
        let mut summary = Summary::new(Path::new("/r/7-a.jsonl"), Depth::Deep);
        summary.attempts = 2;
        summary.verified = Some("pass".to_string());
        summary.untested = vec!["AC-2".to_string()];
        let (title, body) = describe(
            "Task",
            Some("# Add it\n\nBy @ann.\n"),
            &summary,
            Language::En,
        );
        assert_eq!(title, "Add it");
        assert_eq!(
            body,
            "By `@ann`.\n\n---\nGaia run `7-a`: `deep` card, done in 2 rounds with every check \
             passing. Verification: pass. No test names AC-2.\n"
        );
        summary.branch = "gaia/a".to_string();
        for (verdict, said) in [
            ("approve", "Review: approve."),
            (
                "changes requested",
                "**Review: changes requested**, `docs/reviews/a.md`.",
            ),
        ] {
            summary.review = Some(verdict.to_string());
            let (_, body) = describe("Task", None, &summary, Language::En);
            assert!(body.contains(said), "{body}");
        }
        summary.review = None;
        let (title, body) = describe("Fix it\nnow", None, &summary, Language::Pt);
        assert_eq!(title, "Fix it");
        assert_eq!(
            body,
            "now\n\n---\nGaia run `7-a`: card `deep`, pronto em 2 rodadas, com todos os checks \
             passando. Verificação: pass. Nenhum teste cita AC-2.\n"
        );
    }

    #[test]
    fn names_that_would_call_a_person_become_code() {
        for (text, quieted) in [
            ("ask @ann-lee.", "ask `@ann-lee`."),
            ("(@types/node)", "(`@types/node`)"),
            ("`@ann` and `x @bob`", "`@ann` and `x @bob`"),
            ("me@example.com", "me@example.com"),
            ("```\n@test\n```\n@test", "```\n@test\n```\n`@test`"),
        ] {
            assert_eq!(quiet(text), quieted);
        }
    }
}
