//! Git on the host. The worktree receives what the agent wrote, so nothing in it is executed: hooks are off, and its
//! files are only read through Git.
use crate::{Result, Stop, around, cmd, config, fail, login, private};
use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

pub struct Repo(pub PathBuf);

/// One file of the change, as Git sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Changed {
    pub path: String,
    /// `A` added, `M` modified, `D` deleted, `T` type changed.
    pub status: char,
    /// File mode after the change: `120000` is a symbolic link and `160000` another repository.
    pub mode: String,
    pub added: u64,
    pub removed: u64,
    pub binary: bool,
}

/// A release that the history of a commit has.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub tag: String,
    /// The project as it was released, without its settings and hooks.
    pub tree: String,
    /// `git describe` does not see the others unless it is asked to.
    pub annotated: bool,
}

/// What comes before the version in the name of a tag: `v` in `v1.2.0`, `@me/pkg2@` in `@me/pkg2@1.2.0`.
fn family(tag: &str) -> &str {
    let start = tag.rfind(['@', '/']).map_or(0, |i| i + 1);
    let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    let version = tag[start..].char_indices().find(|(i, c)| {
        let mut before = tag[start..start + i].chars().rev();
        let last = before.next();
        c.is_ascii_digit() && (!word(last) || last == Some('v') && !word(before.next()))
    });
    version.map_or(tag, |(i, _)| &tag[..start + i])
}

/// Whether `git apply` did all of it. Git leaves out a file whose patch was cut short, says so and still ends well.
pub fn applied(output: &Output) -> bool {
    output.status.success() && !String::from_utf8_lossy(&output.stderr).lines().any(|l| l.starts_with("error:"))
}

/// The tree with no files. Reading attributes from it turns off what `.gitattributes` could do on the host: run a
/// filter from the person's configuration, or hide a file from the comparison.
pub const NO_ATTRIBUTES: &str = "--attr-source=4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// What Claude Code runs or obeys by itself, in any folder. A sandbox holds the token, so none of it goes in.
pub const SETTINGS: [&str; 3] = ["**/.claude/settings*.json", "**/.claude/hooks", "**/.claude/hooks/**"];

/// The name of the folder, if this pattern of `.gitignore` is a folder with a name and everything in it, such as
/// `build/*`. In `*/*` or `*`, no folder is named, so the pattern says nothing about a file that is there.
fn all_of_a_folder(pattern: &str) -> Option<&str> {
    let folder = ["/**/*", "/**", "/*"].iter().find_map(|end| pattern.strip_suffix(end));
    let name = folder.map(|f| f.rsplit('/').next().unwrap_or(f));
    name.filter(|name| !name.is_empty() && !name.contains(['*', '?', '[', '\\']))
}

/// Where the commit that a task is sending is kept, in the clone of the person.
fn sending(task: i64) -> String {
    format!("refs/gaia/sending/{task}")
}

/// The names in a list that Git ended with zeros.
fn names(output: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(output).split('\0').filter(|p| !p.is_empty()).map(String::from).collect()
}

impl Repo {
    pub fn here() -> Result<Self> {
        let top = cmd::text(cmd::new("git").args(["rev-parse", "--show-toplevel"]))?;
        Ok(Self(top.into()))
    }

    /// The files of a folder as one commit, in a repository of its own that takes the place of what is in `place`.
    /// What `.gitignore` names stays out, and so does the history of the folder.
    pub fn of(folder: &Path, place: PathBuf) -> Result<(Self, String)> {
        let _ = std::fs::remove_dir_all(&place);
        private::folder(&place)?;
        let files = format!("--work-tree={}", std::fs::canonicalize(folder)?.display());
        let r = Self(place);
        r.text(&["init", "--quiet", "--bare"])?;
        r.text(&["--git-dir=.", &files, "add", "-A"])?;
        let (tree, name, email) = (r.tree()?, "user.name=base", "user.email=base@localhost");
        let commit = r.text(&["-c", name, "-c", email, "commit-tree", &tree, "-m", "base"])?;
        private::fix(&r.0);
        Ok((r, commit))
    }

    pub fn git(&self, args: &[&str]) -> Command {
        let mut c = cmd::new("git");
        c.arg(NO_ATTRIBUTES);
        for option in [
            "core.hooksPath=/dev/null",
            "core.attributesFile=/dev/null",
            "core.fsmonitor=false",
            "core.autocrlf=false",
            "color.ui=false",
        ] {
            c.args(["-c", option]);
        }
        c.arg("-C").arg(&self.0).args(args);
        // A variable from whoever called gaia could point to another repository.
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            c.env_remove(name);
        }
        c
    }

    pub fn text(&self, args: &[&str]) -> Result<String> {
        cmd::text(&mut self.git(args))
    }

    /// A command that reaches the server of this repository, `owner/name`. With a token, only the token is used.
    fn server(&self, name: &str, command: &str, options: &[&str], refs: &str) -> Command {
        let Some(token) = login::token() else {
            return self.git(&[&[command], options, &["origin", refs]].concat());
        };
        let url = login::url(name);
        let mut c = self.git(&[]);
        login::git(&mut c, token, &url);
        c.arg(command).args(options).args([&url, refs]);
        c
    }

    /// Held by one `gaia` at a time while it fetches, or creates or removes a worktree: two tasks of the same project would
    /// change the same references, and Git refuses instead of waiting. What a task commits and sends is only on its own
    /// branch, so that does not wait. A fetch may hang, so the wait has a limit. The system releases it when the process ends.
    fn alone(&self) -> Result<File> {
        let folder = self.text(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
        let file = File::options().create(true).append(true).open(Path::new(&folder).join("gaia-lock"))?;
        // The clones that were not let go of. Once is enough for each, until it is seen free again.
        static STUCK: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let stuck = || STUCK.lock().unwrap_or_else(|e| e.into_inner());
        let start = Instant::now();
        let mut said = false;
        loop {
            match file.try_lock() {
                Ok(()) => {
                    stuck().retain(|f| *f != folder);
                    return Ok(file);
                }
                Err(TryLockError::Error(e)) => return Err(e.into()),
                Err(TryLockError::WouldBlock) => (),
            }
            if start.elapsed() >= config::clone_patience() || stuck().contains(&folder) {
                stuck().push(folder.clone());
                return fail(format!(
                    "another gaia did not stop using {folder}. Run it again when that one ends, or end it"
                ));
            }
            // It is almost always quick, and then there is nothing to say.
            if !said && start.elapsed() >= Duration::from_secs(1) {
                eprintln!("gaia: waiting for another gaia that is using the same clone");
                said = true;
            }
            sleep(Duration::from_millis(50));
        }
    }

    fn receive(&self, name: &str, options: &[&str], refs: &str) -> Result<()> {
        let _alone = self.alone()?;
        let all = [&["--quiet", "--no-tags", "--no-recurse-submodules"], options].concat();
        around(cmd::text(&mut self.server(name, "fetch", &all, refs))).map(|_| ())
    }

    /// Latest commit of a branch on the server.
    pub fn fetch(&self, name: &str, branch: &str) -> Result<String> {
        let refs = format!("+refs/heads/{branch}:refs/remotes/origin/{branch}");
        self.receive(name, &[], &refs)?;
        self.text(&["rev-parse", "--verify", &format!("refs/remotes/origin/{branch}^{{commit}}")])
    }

    /// Copies the tags of the server to a place of their own. The person's tags stay as they are.
    pub fn fetch_tags(&self, name: &str) -> Result<()> {
        self.receive(name, &["--prune"], "+refs/tags/*:refs/gaia/tags/*")
    }

    /// The last release of each family of tags that this commit includes, the nearest at the end. The last one is what
    /// `git describe` finds, with or without `--match`: the one with the fewest commits after it.
    pub fn releases(&self, commit: &str) -> Result<Vec<Release>> {
        let format = format!("--format=%(ahead-behind:{commit}) %(objecttype) %(refname:strip=3)");
        let tags =
            self.text(&["for-each-ref", "--merged", commit, "--sort=version:refname", &format, "refs/gaia/tags"])?;
        let mut last: Vec<(u64, &str, &str)> = Vec::new();
        for line in tags.lines() {
            // "ahead behind type name". Nothing in the tag is missing from the commit, so the first is always 0.
            let mut fields = line.splitn(4, ' ').skip(1);
            let (Some(Ok(after)), Some(kind), Some(tag)) =
                (fields.next().map(str::parse), fields.next(), fields.next())
            else {
                return fail(format!("could not read the tags: {line:?}"));
            };
            match last.iter_mut().find(|(_, _, t)| family(t) == family(tag)) {
                Some(found) if after <= found.0 => *found = (after, kind, tag),
                Some(_) => {}
                None => last.push((after, kind, tag)),
            }
        }
        last.sort_by_key(|(after, ..)| std::cmp::Reverse(*after));
        let release = |(_, kind, tag): (u64, &str, &str)| {
            let tree = self.text(&["rev-parse", "--verify", &format!("refs/gaia/tags/{tag}^{{tree}}")])?;
            let tree = self.without_settings(tree)?;
            Ok(Release { tag: tag.into(), tree, annotated: kind == "tag" })
        };
        last.into_iter().map(release).collect()
    }

    /// The settings and hooks that a commit has, and that no sandbox gets. A zero ends each name.
    fn settings(&self, commit: &str) -> Result<Vec<u8>> {
        let nothing = NO_ATTRIBUTES.trim_start_matches("--attr-source=");
        let paths = SETTINGS.map(|glob| format!(":(glob){glob}"));
        let args = ["diff-tree", "-r", "-z", "--name-only", "--no-renames", nothing, commit, "--"];
        let args: Vec<_> = args.into_iter().chain(paths.iter().map(String::as_str)).collect();
        cmd::ok(&mut self.git(&args), b"")
    }

    /// The same tree if it has none. The new one is only in the objects of Git.
    fn without_settings(&self, tree: String) -> Result<String> {
        let settings = self.settings(&tree)?;
        if settings.is_empty() {
            return Ok(tree);
        }
        let name = format!("gaia-index-{}", std::process::id());
        let index = self.text(&["rev-parse", "--path-format=absolute", "--git-path", &name])?;
        let git = |args: &[&str], input: &[u8]| cmd::ok(self.git(args).env("GIT_INDEX_FILE", &index), input);
        let result = git(&["read-tree", &tree], b"")
            .and_then(|_| git(&["update-index", "--force-remove", "-z", "--stdin"], &settings))
            .and_then(|_| git(&["write-tree"], b""));
        let _ = std::fs::remove_file(&index);
        Ok(String::from_utf8_lossy(&result?).trim().into())
    }

    /// The settings and hooks of the commit that this change writes over. Who made it could not see them, so it would
    /// take away what they say. One that the project does not have is a file like any other.
    pub fn unseen(&self, commit: &str, diff: &[u8]) -> Result<Vec<String>> {
        let mut settings = names(&self.settings(commit)?);
        if !settings.is_empty() {
            // Added and removed lines, and the path. A change that cannot be read is refused by who applies it.
            let paths = |options: &[&str]| -> Result<Vec<String>> {
                let args = [&["apply", "--numstat", "-z"], options, &["-"]].concat();
                let lines = names(&cmd::run(&mut self.git(&args), diff)?.stdout);
                Ok(lines.iter().filter_map(|line| line.splitn(3, '\t').nth(2)).map(String::from).collect())
            };
            // Of a renamed file, Git only gives the new name. In reverse, that is the old one. A copy also has another name
            // there, but leaves the file as it is. A name in quotes is not read here: the one that Git gives is enough.
            let (mut changed, text) = (paths(&[])?, String::from_utf8_lossy(diff));
            let renamed: Vec<_> = text.lines().filter_map(|line| line.strip_prefix("rename from ")).collect();
            if !renamed.is_empty() {
                let old = paths(&["--reverse"])?.into_iter();
                changed.extend(old.filter(|old| renamed.iter().any(|name| name == old || name.starts_with('"'))));
            }
            // A file may also take the place of a folder that has them.
            let over = |old: &str, new: &str| old.strip_prefix(new).is_some_and(|r| r.is_empty() || r.starts_with('/'));
            settings.retain(|old| changed.iter().any(|new| over(old, new)));
        }
        Ok(settings)
    }

    /// The files of these releases, as a pack: no commit, message or author goes with them.
    pub fn pack(&self, releases: &[Release]) -> Result<Vec<u8>> {
        let trees: String = releases.iter().map(|r| format!("{}\n", r.tree)).collect();
        cmd::ok(&mut self.git(&["pack-objects", "--stdout", "--quiet", "--revs"]), trees.as_bytes())
    }

    /// The files that these two commits cannot have merged. Nothing changes: the merge is only in the objects of Git.
    pub fn conflicts(&self, ours: &str, theirs: &str) -> Result<Vec<String>> {
        let args = ["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", ours, theirs];
        let output = cmd::run(&mut self.git(&args), b"")?;
        match output.status.code() {
            Some(0) => Ok(vec![]),
            // First, the name of the tree.
            Some(1) => {
                let text = String::from_utf8_lossy(&output.stdout);
                Ok(text.split('\0').skip(1).filter(|p| !p.is_empty()).map(String::from).collect())
            }
            _ => fail(format!("git merge-tree failed: {}", cmd::tail(&output.stderr, 5))),
        }
    }

    /// Contents of a file in a commit, or nothing if it is not there.
    pub fn show(&self, commit: &str, path: &str) -> Result<Option<String>> {
        let output = cmd::run(&mut self.git(&["show", &format!("{commit}:{path}")]), b"")?;
        Ok(output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned()))
    }

    /// The project as it is in a commit, for the sandboxes, without its settings and hooks. The change is compared with it,
    /// so they do not look deleted. Files outside Git, where secrets usually live, do not go in.
    pub fn archive(&self, commit: &str) -> Result<Vec<u8>> {
        if self.settings(commit)?.is_empty() {
            return self.whole_archive(commit);
        }
        let others = SETTINGS.map(|glob| format!(":(exclude,glob){glob}"));
        let args = ["archive", "--format=tar", commit, "--", "."];
        let args: Vec<_> = args.into_iter().chain(others.iter().map(String::as_str)).collect();
        cmd::ok(&mut self.git(&args), b"")
    }

    /// With everything, as in the copies from before settings and hooks were left out.
    pub fn whole_archive(&self, commit: &str) -> Result<Vec<u8>> {
        cmd::ok(&mut self.git(&["archive", "--format=tar", commit]), b"")
    }

    pub fn is_folder(&self, commit: &str, path: &str) -> bool {
        self.text(&["cat-file", "-t", &format!("{commit}:{path}")]).is_ok_and(|kind| kind == "tree")
    }

    pub fn has(&self, commit: &str) -> bool {
        self.text(&["cat-file", "-e", &format!("{commit}^{{commit}}")]).is_ok()
    }

    /// Worktree of the task, in the base commit and with nothing else.
    pub fn worktree(&self, path: &Path, branch: &str, commit: &str) -> Result<Repo> {
        let _alone = self.alone()?;
        self.remove(path, branch)?;
        let text = path.to_string_lossy();
        self.text(&["worktree", "add", "--quiet", "-B", branch, &text, commit])?;
        Ok(Repo(path.to_path_buf()))
    }

    pub fn remove_worktree(&self, path: &Path, branch: &str) -> Result<()> {
        let _alone = self.alone()?;
        self.remove(path, branch)
    }

    fn remove(&self, path: &Path, branch: &str) -> Result<()> {
        if path.exists() {
            // Twice: also when it is locked, which is how a crash in the middle of its creation leaves it.
            self.text(&["worktree", "remove", "--force", "--force", &path.to_string_lossy()])?;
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

    /// Everything in the worktree as it is now, committed or not. It does not touch the index.
    pub fn content(&self) -> Result<String> {
        let index = self.text(&["rev-parse", "--path-format=absolute", "--git-path", "gaia-index"])?;
        let result = [&["read-tree", "HEAD"][..], &["add", "-A"], &["write-tree"]]
            .iter()
            .try_fold(String::new(), |_, args| cmd::text(self.git(args).env("GIT_INDEX_FILE", &index)));
        let _ = std::fs::remove_file(index);
        result
    }

    /// Files that Git ignores, one by one. A folder that is ignored as a whole, such as the one of a build, is left out, also
    /// when the pattern names all of its content, and so is what the Finder writes.
    pub fn ignored(&self) -> Result<Vec<String>> {
        let args = ["status", "--porcelain", "-z", "--ignored=matching", "--untracked-files=all"];
        let output = cmd::ok(&mut self.git(&args), b"")?;
        let text = String::from_utf8_lossy(&output).into_owned();
        let ignored = text.split('\0').filter_map(|line| line.strip_prefix("!! "));
        let files = ignored.filter(|p| !p.ends_with('/') && !p.ends_with(".DS_Store")).map(String::from).collect();
        self.without_builds(files)
    }

    /// Leaves out the files of a folder that is ignored by a pattern such as `build/*`, if Git keeps nothing there but the
    /// `.gitkeep` that makes the folder exist. Anything else there may be work of the person.
    fn without_builds(&self, mut files: Vec<String>) -> Result<Vec<String>> {
        if files.is_empty() {
            return Ok(files);
        }
        // The path and each folder above it, from the top: the first one that is ignored has the pattern that counts.
        let steps = |p: &str| -> Vec<String> {
            p.match_indices('/').map(|(i, _)| p[..i].to_string()).chain([p.to_string()]).collect()
        };
        let asked: String = files.iter().flat_map(|p| steps(p)).map(|p| p + "\0").collect();
        // With `--no-index`, also a folder that has something in Git.
        let args = ["check-ignore", "--no-index", "--verbose", "-z", "--stdin"];
        let output = cmd::ok(&mut self.git(&args), asked.as_bytes())?;
        let output = String::from_utf8_lossy(&output);
        // Source, line, pattern and path. One that starts with `!` says that the path is not ignored.
        let fields: Vec<_> = output.split('\0').collect();
        let patterns: HashMap<_, _> =
            fields.as_chunks::<4>().0.iter().filter(|f| !f[2].starts_with('!')).map(|f| (f[3], (f[0], f[2]))).collect();
        let tracked = names(&cmd::ok(&mut self.git(&["ls-files", "-z"]), b"")?);
        files.retain(|file| {
            let steps = steps(file);
            let Some((source, pattern)) = steps.iter().find_map(|p| patterns.get(p.as_str())) else { return true };
            let Some(name) = all_of_a_folder(pattern) else { return true };
            // With `data/**`, the file may be far below the folder. The pattern is about what is next to its `.gitignore`.
            let top = source.strip_suffix(".gitignore").filter(|top| file.starts_with(top)).unwrap_or_default();
            let named = |p: &&String| p.strip_prefix(top).is_some_and(|p| p.rsplit('/').next() == Some(name));
            let Some(folder) = steps[..steps.len() - 1].iter().find(named) else { return true };
            let mut there = tracked.iter().filter_map(|p| p.strip_prefix(folder.as_str())?.strip_prefix('/'));
            there.any(|p| p != ".gitkeep")
        });
        Ok(files)
    }

    /// Whether this commit is in the history of the other one, which is here. What is in its history is here too.
    pub fn includes(&self, latest: &str, commit: &str) -> Result<bool> {
        if !self.has(commit) {
            return Ok(false);
        }
        let output = cmd::run(&mut self.git(&["merge-base", "--is-ancestor", commit, latest]), b"")?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => fail(format!("git merge-base failed: {}", cmd::tail(&output.stderr, 5))),
        }
    }

    /// Whether anything of what was sent, from `start` to `end`, is in the history of `latest`: the same commits, the same
    /// after a rebase, which keeps author, date and title, or one commit with exactly the files of `end`.
    pub fn still_has(&self, latest: &str, start: &str, end: &str) -> Result<bool> {
        // Git may have deleted it long after it left the branch.
        if !self.has(end) {
            return Ok(false);
        }
        let log = |format: &str, from: &str, without: &str| {
            self.text(&["log", &format!("--format={format}"), from, &format!("^{without}"), "--"])
        };
        const SAME: &str = "%at %ae %s";
        let ours = log(SAME, end, start)?;
        let out = self.text(&["rev-list", "--count", end, &format!("^{start}"), &format!("^{latest}"), "--"])?;
        if out.parse::<usize>()? < ours.lines().count() {
            return Ok(true);
        }
        let tree = self.text(&["rev-parse", &format!("{end}^{{tree}}")])?;
        Ok(log(SAME, latest, end)?.lines().any(|line| ours.lines().any(|o| o == line))
            || log("%T", latest, end)?.lines().any(|t| t == tree))
    }

    /// Writes down the commit that the task is about to send, so that a push that only seemed to fail is not forgotten.
    pub fn sending(&self, task: i64, commit: &str) -> Result<()> {
        self.text(&["update-ref", &sending(task), commit]).map(|_| ())
    }

    /// The commit that the task tried to send after `last`, if nobody knows whether it got there.
    pub fn maybe_sent(&self, task: i64, last: &str) -> Option<String> {
        let commit = |name: &str| self.text(&["rev-parse", "--verify", "--quiet", name]).ok();
        let tried = commit(&sending(task))?;
        (tried == last || commit(&format!("{tried}^")).as_deref() == Some(last)).then_some(tried)
    }

    /// It is known what happened to that commit. If this fails, a message is only less certain.
    pub fn sending_is_over(&self, task: i64) {
        let _ = self.text(&["update-ref", "-d", &sending(task)]);
    }

    pub fn changed(&self, commit: &str) -> Result<Vec<Changed>> {
        let list = |options: &[&str]| -> Result<Vec<String>> {
            let args =
                [&["diff", "--cached", "--no-renames", "--no-ext-diff", "--no-textconv", "-z"], options, &[commit]];
            let output = cmd::ok(&mut self.git(&args.concat()), b"")?;
            let text = String::from_utf8_lossy(&output).into_owned();
            Ok(text.split('\0').filter(|p| !p.is_empty()).map(String::from).collect())
        };
        let (raw, count) = (list(&["--raw"])?, list(&["--numstat"])?);
        if raw.len() != count.len() * 2 {
            return fail("could not read the list of changed files");
        }
        // Raw: ":old new hash hash status", path. Numstat: "added removed path". All in the same order.
        let files = raw.chunks(2).zip(&count).map(|(r, n)| {
            let field: Vec<&str> = r[0].split(' ').collect();
            let binary = n.starts_with('-');
            let mut n = n.split('\t').map(|x| x.parse().unwrap_or(0));
            let (mut added, mut removed) = (n.next().unwrap_or(0), n.next().unwrap_or(0));
            if binary {
                // Git does not count these, and one odd byte would be enough to hide a file of any size.
                (removed, added) = (self.lines(field[2])?, self.lines(field[3])?);
            }
            Ok(Changed {
                path: r[1].clone(),
                status: field.last().and_then(|s| s.chars().next()).unwrap_or('?'),
                mode: field[1].to_string(),
                added,
                removed,
                binary,
            })
        });
        files.collect()
    }

    /// Lines of one version of a file. The name made only of zeros is a file that does not exist.
    fn lines(&self, object: &str) -> Result<u64> {
        if object.bytes().all(|b| b == b'0') {
            return Ok(0);
        }
        let content = cmd::ok(&mut self.git(&["cat-file", "blob", object]), b"")?;
        Ok(content.split_inclusive(|b| *b == b'\n').count() as u64)
    }

    /// Added lines, for the checks that look at the content.
    pub fn added(&self, commit: &str) -> Result<String> {
        self.added_with(commit, |args| self.git(args))
    }

    /// The same, for a change that is not in the worktree. An error if it does not apply to the commit, as when it was cut
    /// short. The work is done in the folder `place`: this repository gets nothing.
    pub fn added_by(&self, commit: &str, diff: &[u8], place: &Path) -> Result<String> {
        let (index, objects) = (place.join("index"), place.join("objects"));
        private::folder(&objects)?;
        let ours = self.text(&["rev-parse", "--path-format=absolute", "--git-path", "objects"])?;
        let git = |args: &[&str]| {
            let mut c = self.git(args);
            c.env("GIT_INDEX_FILE", &index).env("GIT_OBJECT_DIRECTORY", &objects);
            c.env("GIT_ALTERNATE_OBJECT_DIRECTORIES", &ours);
            c
        };
        cmd::ok(&mut git(&["read-tree", commit]), b"")?;
        let output = cmd::run(&mut git(&["apply", "--cached", "--binary", "--whitespace=nowarn", "-"]), diff)?;
        if !applied(&output) {
            return fail(format!("the change does not apply: {}", cmd::tail(&output.stderr, 5)));
        }
        self.added_with(commit, git)
    }

    fn added_with(&self, commit: &str, git: impl Fn(&[&str]) -> Command) -> Result<String> {
        let args = ["diff", "--cached", "--no-ext-diff", "--no-textconv", "--text", "--unified=0", commit];
        let diff = cmd::ok(&mut git(&args), b"")?;
        let mut header = true;
        let mut all = String::new();
        for line in String::from_utf8_lossy(&diff).lines() {
            // In the header, `+++` is the name of the file. After it, it is content that starts with `++`.
            header = line.starts_with("diff --git ") || (header && !line.starts_with("@@"));
            if let Some(text) = line.strip_prefix('+').filter(|_| !header) {
                all += text;
                all.push('\n');
            }
        }
        Ok(all)
    }

    pub fn commit(&self, message: &str) -> Result<String> {
        self.text(&["-c", "commit.gpgsign=false", "commit", "--quiet", "--no-verify", "-m", message])?;
        self.text(&["rev-parse", "HEAD"])
    }

    /// A server that answered and refused says something about what was sent.
    fn send(&self, name: &str, options: &[&str], refs: &str) -> Result<()> {
        match cmd::text(&mut self.server(name, "push", options, refs)) {
            Err(Stop::Failed(why)) if why.contains("rejected]") => fail(why),
            result => around(result).map(|_| ()),
        }
    }

    pub fn push(&self, name: &str, branch: &str, expected: Option<&str>) -> Result<()> {
        // It only replaces what gaia itself sent before: if someone else pushed, it fails.
        let lease = format!("--force-with-lease=refs/heads/{branch}:{}", expected.unwrap_or_default());
        let refs = format!("HEAD:refs/heads/{branch}");
        self.send(name, &["--quiet", "--no-verify", &lease], &refs)
    }

    /// The content of the worktree as one more commit after this one.
    pub fn commit_after(&self, last: &str, message: &str) -> Result<String> {
        self.text(&["reset", "--quiet", "--soft", last])?;
        self.commit(message)
    }

    /// Only adds to the branch. If someone else sent something in the meantime, the server refuses it.
    pub fn push_after(&self, name: &str, branch: &str) -> Result<()> {
        let refs = format!("HEAD:refs/heads/{branch}");
        self.send(name, &["--quiet", "--no-verify", "--no-force"], &refs)
    }

    /// Commit of the branch on the server, if it is there.
    pub fn remote(&self, name: &str, branch: &str) -> Result<Option<String>> {
        let line = around(cmd::text(&mut self.server(name, "ls-remote", &[], &format!("refs/heads/{branch}"))))?;
        Ok(line.split_whitespace().next().map(String::from))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_pattern_that_names_a_folder_is_about_all_of_it() {
        for (pattern, name) in [
            ("build/*", "build"),
            ("/build/*", "build"),
            ("a/b/**", "b"),
            ("*/out/*", "out"),
            ("**/build/**/*", "build"),
        ] {
            assert_eq!(super::all_of_a_folder(pattern), Some(name), "{pattern}");
        }
        for pattern in [".env", "*", "/*", "**/*", "*/*", "packages/*/*", "conf/.env", "conf/.*", "conf/*.key", "b?/*"]
        {
            assert_eq!(super::all_of_a_folder(pattern), None, "{pattern}");
        }
    }

    #[test]
    fn the_name_of_a_tag_is_told_apart_from_its_version() {
        for (tag, family) in [
            ("v1.2.0", "v"),
            ("1.2.0-beta.1", ""),
            ("@me/pkg2@1.2.0", "@me/pkg2@"),
            ("pkg2-v1.2.0", "pkg2-v"),
            ("node-18/v1.2", "node-18/v"),
            ("latest", "latest"),
        ] {
            assert_eq!(super::family(tag), family, "{tag}");
        }
    }
}
