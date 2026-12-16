//! A suite: cases frozen in files, each with the state it starts from, the
//! task, and the tests that decide whether it was solved.
//!
//! ```text
//! <suite>/tasks.toml          the cases
//! <suite>/<id>/setup/         optional, copied before the agent starts
//! <suite>/<id>/acceptance/    copied after it ends; the checks must then pass
//! <suite>/baseline.json       the report new results are compared with
//! ```

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::config::Depth;
use crate::git::git;

pub const MANIFEST: &str = "tasks.toml";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    /// Folder every case starts from, relative to the suite. A case with a
    /// `base_rev` starts from that revision instead.
    base: Option<PathBuf>,
    task: Vec<Case>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    pub kind: Kind,
    pub difficulty: Difficulty,
    pub depth: Depth,
    pub prompt: String,
    /// Revision of the repository Gaia runs in that the case starts from.
    pub base_rev: Option<String>,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Bug,
    Feature,
    Refactor,
    Docs,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Trivial,
    Easy,
    Medium,
    Hard,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Bug => "bug",
            Self::Feature => "feature",
            Self::Refactor => "refactor",
            Self::Docs => "docs",
        }
    }
}

impl Difficulty {
    pub fn name(self) -> &'static str {
        match self {
            Self::Trivial => "trivial",
            Self::Easy => "easy",
            Self::Medium => "medium",
            Self::Hard => "hard",
        }
    }
}

#[derive(Debug)]
pub struct Suite {
    pub dir: PathBuf,
    pub cases: Vec<Case>,
    base: Option<PathBuf>,
}

impl Suite {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join(MANIFEST);
        let text = fs::read_to_string(&path)
            .with_context(|| format!("could not read {}", path.display()))?;
        let manifest: Manifest =
            toml::from_str(&text).with_context(|| format!("invalid {}", path.display()))?;
        let suite = Self {
            dir: dir.to_path_buf(),
            cases: manifest.task,
            base: manifest.base.map(|base| dir.join(base)),
        };
        suite
            .validate()
            .with_context(|| format!("invalid {}", path.display()))?;
        Ok(suite)
    }

    fn validate(&self) -> Result<()> {
        if self.cases.is_empty() {
            bail!("the suite has no case");
        }
        let mut seen = HashSet::new();
        for case in &self.cases {
            let id = &case.id;
            // The id names files and folders.
            let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
            if id.is_empty() || !id.chars().all(plain) {
                bail!("case id {id:?} may only hold lowercase letters, digits and hyphens");
            }
            if !seen.insert(id) {
                bail!("two cases are called {id:?}");
            }
            if case.prompt.trim().is_empty() {
                bail!("case {id} has no prompt");
            }
            if case.base_rev.is_none() && self.base.is_none() {
                bail!("case {id} has no `base_rev` and the suite has no `base`");
            }
            // Without it the only verdict would be the one under test.
            if !self.dir.join(id).join("acceptance").is_dir() {
                bail!("case {id} has no acceptance/ folder");
            }
        }
        Ok(())
    }

    pub fn case(&self, id: &str) -> Result<&Case> {
        let found = self.cases.iter().find(|case| case.id == id);
        found.with_context(|| format!("no case called {id:?} in {}", self.dir.display()))
    }

    /// The cases named in `ids`, or all of them when there is none, in the
    /// order of the manifest and each one once.
    pub fn select(&self, ids: &[String]) -> Result<Vec<&Case>> {
        for id in ids {
            self.case(id)?;
        }
        let chosen = |case: &&Case| ids.is_empty() || ids.contains(&case.id);
        Ok(self.cases.iter().filter(chosen).collect())
    }

    /// Writes the files a case starts from into `target`. `repo` is where a
    /// `base_rev` is looked up.
    ///
    /// Only files are copied, never history: the commits after the base
    /// revision hold the solution.
    pub fn prepare(&self, case: &Case, repo: &Path, target: &Path) -> Result<()> {
        match (&case.base_rev, &self.base) {
            (Some(rev), _) => extract(repo, rev, target)?,
            (None, Some(base)) => overlay(base, target)?,
            (None, None) => bail!("case {} has no base", case.id),
        }
        let setup = self.dir.join(&case.id).join("setup");
        if setup.is_dir() {
            overlay(&setup, target)?;
        }
        Ok(())
    }

    /// Copies the acceptance tests of a case over a finished worktree,
    /// replacing whatever the agent did to the same files.
    pub fn add_acceptance(&self, case: &Case, worktree: &Path) -> Result<()> {
        overlay(&self.dir.join(&case.id).join("acceptance"), worktree)
    }
}

/// One line per case: id, kind, difficulty and depth, in aligned columns.
pub fn listing(cases: &[&Case]) -> String {
    let rows: Vec<[&str; 4]> = cases
        .iter()
        .map(|case| {
            [
                case.id.as_str(),
                case.kind.name(),
                case.difficulty.name(),
                case.depth.name(),
            ]
        })
        .collect();
    let mut widths = [0; 4];
    for row in &rows {
        for (width, field) in widths.iter_mut().zip(row) {
            *width = (*width).max(field.len());
        }
    }
    let [id, kind, difficulty, _] = widths.map(|width| width + 2);
    rows.iter()
        .map(|[a, b, c, d]| format!("{a:id$}{b:kind$}{c:difficulty$}{d}\n"))
        .collect()
}

/// Copies `from` over `to`, creating or replacing files. Build output is
/// left behind.
///
/// Files are written anew instead of copied: a copy keeps the source's
/// modification time, and cargo, which compares times, would then take a
/// replaced file for unchanged and reuse the stale build.
pub fn overlay(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    let entries =
        fs::read_dir(from).with_context(|| format!("could not read {}", from.display()))?;
    for entry in entries {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            if entry.file_name() != "target" {
                overlay(&entry.path(), &target)?;
            }
        } else {
            fs::write(target, fs::read(entry.path())?)?;
        }
    }
    Ok(())
}

fn extract(repo: &Path, rev: &str, target: &Path) -> Result<()> {
    let archive = tempfile::NamedTempFile::new()?;
    let path = archive.path().to_string_lossy();
    // The `^{commit}` also stops a value that starts with a dash from being
    // read as an option.
    let commit = git(
        repo,
        &["rev-parse", "--verify", &format!("{rev}^{{commit}}")],
    )?;
    git(
        repo,
        &["archive", "--format=tar", "-o", path.as_ref(), &commit],
    )?;
    let status = Command::new("tar")
        .arg("-xf")
        .arg(archive.path())
        .arg("-C")
        .arg(target)
        .status()
        .context("could not run tar")?;
    if !status.success() {
        bail!("could not extract revision {rev}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{repo_with, write};

    fn suite(manifest: &str) -> (tempfile::TempDir, Result<Suite>) {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "base/answer.txt", "0\n");
        write(dir.path(), "base/target/junk", "built");
        write(dir.path(), "suite/tasks.toml", manifest);
        write(dir.path(), "suite/one/setup/extra.txt", "setup");
        write(dir.path(), "suite/one/acceptance/answer.txt", "42\n");
        let suite = Suite::load(&dir.path().join("suite"));
        (dir, suite)
    }

    fn case(id: &str, more: &str) -> String {
        format!(
            "[[task]]\nid = \"{id}\"\nkind = \"bug\"\ndifficulty = \"easy\"\n\
             depth = \"quick\"\nprompt = \"Fix it\"\n{more}\n"
        )
    }

    fn error_of(manifest: &str) -> String {
        format!("{:#}", suite(manifest).1.unwrap_err())
    }

    #[test]
    fn a_case_starts_from_the_base_folder_with_its_setup_on_top() {
        let (_dir, suite) = suite(&format!("base = \"../base\"\n{}", case("one", "")));
        let suite = suite.unwrap();
        let target = tempfile::tempdir().unwrap();
        let case = suite.case("one").unwrap();

        suite.prepare(case, Path::new("."), target.path()).unwrap();
        let read = |name: &str| fs::read_to_string(target.path().join(name));
        assert_eq!(read("answer.txt").unwrap(), "0\n");
        assert_eq!(read("extra.txt").unwrap(), "setup");
        assert!(read("target/junk").is_err(), "build output is not copied");

        suite.add_acceptance(case, target.path()).unwrap();
        assert_eq!(read("answer.txt").unwrap(), "42\n");
    }

    #[test]
    fn a_case_can_start_from_a_revision_without_the_history_after_it() {
        let repo = repo_with(&[("answer.txt", "old\n")]);
        let rev = git(repo.path(), &["rev-parse", "HEAD"]).unwrap();
        write(repo.path(), "answer.txt", "solved\n");
        git(repo.path(), &["commit", "-qam", "the solution"]).unwrap();

        let (_dir, suite) = suite(&case("one", &format!("base_rev = \"{rev}\"")));
        let suite = suite.unwrap();
        let target = tempfile::tempdir().unwrap();
        let case = suite.case("one").unwrap();
        suite.prepare(case, repo.path(), target.path()).unwrap();

        let answer = fs::read_to_string(target.path().join("answer.txt")).unwrap();
        assert_eq!(answer, "old\n");
        assert!(!target.path().join(".git").exists());
    }

    fn three() -> (tempfile::TempDir, Suite) {
        let dir = tempfile::tempdir().unwrap();
        let mut manifest = String::from("base = \"../base\"\n");
        write(dir.path(), "base/answer.txt", "0\n");
        for id in ["zeta", "a", "middle"] {
            manifest += &case(id, "");
            let acceptance = format!("suite/{id}/acceptance/answer.txt");
            write(dir.path(), &acceptance, "42\n");
        }
        write(dir.path(), "suite/tasks.toml", &manifest);
        let suite = Suite::load(&dir.path().join("suite")).unwrap();
        (dir, suite)
    }

    // covers: AC-3, AC-4
    #[test]
    fn selected_cases_come_once_each_in_the_order_of_the_manifest() {
        let (_dir, suite) = three();
        let ids_of = |ids: &[&str]| {
            let ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
            let cases = suite.select(&ids)?;
            Ok::<_, anyhow::Error>(cases.iter().map(|c| c.id.clone()).collect::<Vec<_>>())
        };
        assert_eq!(ids_of(&[]).unwrap(), ["zeta", "a", "middle"]);
        let chosen = ids_of(&["middle", "zeta", "middle"]).unwrap();
        assert_eq!(chosen, ["zeta", "middle"]);
        let error = ids_of(&["a", "nope"]).unwrap_err().to_string();
        assert!(error.contains("no case called \"nope\""), "{error}");
    }

    // covers: AC-2
    #[test]
    fn a_listing_aligns_its_columns_to_the_cases_it_prints() {
        let (_dir, mut suite) = three();
        suite.cases[0].kind = Kind::Refactor;
        suite.cases[0].difficulty = Difficulty::Trivial;
        let all = suite.select(&[]).unwrap();
        assert_eq!(
            listing(&all),
            "zeta    refactor  trivial  quick\n\
             a       bug       easy     quick\n\
             middle  bug       easy     quick\n"
        );
        assert_eq!(listing(&all[1..2]), "a  bug  easy  quick\n");
    }

    // covers: AC-2
    #[test]
    fn kinds_and_difficulties_are_named_as_the_manifest_writes_them() {
        for kind in [Kind::Bug, Kind::Feature, Kind::Refactor, Kind::Docs] {
            let name = toml::Value::String(kind.name().into());
            assert_eq!(name.try_into::<Kind>().unwrap().name(), kind.name());
        }
        use Difficulty::*;
        for difficulty in [Trivial, Easy, Medium, Hard] {
            let name = toml::Value::String(difficulty.name().into());
            let read = name.try_into::<Difficulty>().unwrap();
            assert_eq!(read.name(), difficulty.name());
        }
    }

    #[test]
    fn a_suite_that_could_not_give_a_verdict_is_refused() {
        let base = "base = \"../base\"\n";
        assert!(error_of(&case("one", "")).contains("no `base_rev`"));
        assert!(error_of(&format!("{base}{}", case("two", ""))).contains("no acceptance/"));
        assert!(error_of(&format!("{base}{}", case("../one", ""))).contains("may only hold"));
        let twice = format!("{base}{}{}", case("one", ""), case("one", ""));
        assert!(error_of(&twice).contains("two cases"));
        assert!(error_of(&format!("{base}{}", case("one", "typo = 1"))).contains("typo"));
    }
}
