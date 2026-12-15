//! What a task may touch, and how the operating system is made to enforce it.
//!
//! The same [`Access`] goes to both sides: the agent's shell commands, through
//! the sandbox the runtime brings, and the repository's checks, through the
//! one here. The checks need it as much as the agent does, because they run
//! the code it wrote.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

use crate::config::Config;
use crate::guard::Ownership;
use crate::process::{self, Finished};
use crate::proxy::Proxy;
use crate::redact;
use crate::{git, guard};

/// Everything a task may reach. What is not listed is out of reach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    /// The task's worktree: the one place to work in.
    pub dir: PathBuf,
    /// The repository's `.git`, to read only.
    pub git_dir: PathBuf,
    /// Files and folders that may be read outside the worktree. The rest of
    /// the home may not.
    pub read: Vec<PathBuf>,
    /// Files inside `read` that may not be read after all.
    pub secret: Vec<PathBuf>,
    /// Folders outside the worktree that may be written.
    pub write: Vec<PathBuf>,
    /// Globs inside the worktree that may not be written.
    pub protected: Vec<String>,
    /// Hosts that may be reached, over HTTPS. `*.name` covers its subdomains.
    pub hosts: Vec<String>,
    /// What inside the worktree is for the current phase to change.
    pub ownership: Ownership,
    pub web_search: bool,
}

impl Access {
    pub fn new(config: &Config, worktree: &Path) -> Result<Self> {
        let home = home()?;
        let git_dir = git::common_dir(worktree)?.canonicalize()?;
        let mut read = toolchains(&home, std::env::var_os("PATH").as_deref());
        read.extend(main_checkout(&git_dir)?);
        read.extend(config.sandbox.read_paths(&home)?);
        let write = config.sandbox.write_paths(&home)?;
        read.extend(write.iter().cloned());
        Ok(Self {
            dir: worktree.canonicalize()?,
            git_dir,
            read: existing(read),
            secret: existing(vec![
                home.join(".cargo/credentials.toml"),
                home.join(".cargo/credentials"),
            ]),
            write: existing(write),
            protected: guard::protected_globs(config),
            hosts: config.sandbox.allow_hosts.clone(),
            ownership: Ownership::default(),
            web_search: false,
        })
    }

    /// Protected paths a sandbox can name: a file, or a folder written as
    /// `name/**`. Other globs are left to the hook and to the check of the
    /// diff, which read all of them.
    pub fn protected_paths(&self) -> Vec<PathBuf> {
        self.protected
            .iter()
            .map(|glob| glob.strip_suffix("/**").unwrap_or(glob))
            .filter(|path| !path.contains(['*', '?', '[', '{']))
            .map(|path| self.dir.join(path))
            .collect()
    }
}

pub fn home() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).canonicalize()?)
}

/// The real paths of those that exist: a sandbox sees through links, so a
/// rule on the link itself would not match.
fn existing(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = paths
        .iter()
        .filter_map(|path| path.canonicalize().ok())
        .collect();
    found.sort();
    found.dedup();
    found
}

/// What git tracks in the main checkout, and its `node_modules`.
///
/// The worktree is inside that checkout, and tools climb: Cargo looks for a
/// workspace above, Node for its modules. They give up when they see a file
/// and may not read it. What is tracked is open in `.git` already; what is
/// not may be a secret, so a folder is listed whole only when everything in
/// it is tracked.
fn main_checkout(git_dir: &Path) -> Result<Vec<PathBuf>> {
    let Some(root) = git_dir.parent().filter(|_| git_dir.ends_with(".git")) else {
        return Ok(Vec::new());
    };
    let list = |args: &[&str]| -> Result<Vec<String>> {
        let paths = git::git(root, args)?;
        let paths = paths.split('\0').filter(|path| !path.is_empty());
        Ok(paths.map(str::to_string).collect())
    };
    let above = |path: &str| -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = Path::new(path)
            .ancestors()
            .skip(1)
            .map(Path::to_path_buf)
            .collect();
        folders.reverse();
        folders
    };
    // Ignored files too. A folder with nothing tracked comes as one line.
    let untracked = list(&["ls-files", "--others", "--directory", "-z"])?;
    let mut mixed: BTreeSet<PathBuf> = untracked.iter().flat_map(|path| above(path)).collect();
    // The top holds `.git` and `.gaia`.
    mixed.insert(PathBuf::new());

    let mut found = BTreeSet::from([root.join("node_modules")]);
    for path in list(&["ls-files", "-z"])? {
        let whole = above(&path).into_iter().find(|dir| !mixed.contains(dir));
        let file = root.join(&path);
        // A link would open what it points to; a folder is a submodule.
        if whole.is_some() || (file.is_file() && !file.is_symlink()) {
            found.insert(whole.map_or(file, |dir| root.join(dir)));
        }
    }
    Ok(found.into_iter().collect())
}

/// What a build reads from the home folder: the programs on `PATH` with the
/// libraries beside them, Rust's caches and git's settings. Only the folders
/// of a toolchain and never their parent, which may hold keys or history.
fn toolchains(home: &Path, path: Option<&std::ffi::OsStr>) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = [".cargo", ".rustup", ".gitconfig", ".config/git"]
        .iter()
        .map(|name| home.join(name))
        .collect();
    let entries = path.map(std::env::split_paths).into_iter().flatten();
    for entry in entries.filter(|entry| entry.starts_with(home) && entry != home) {
        if entry.ends_with("bin")
            && let Some(prefix) = entry.parent()
        {
            found.extend(["lib", "libexec", "include"].map(|name| prefix.join(name)));
        }
        found.push(entry);
    }
    found
}

/// Names of the environment variables that look like they hold a secret.
pub fn secret_variables() -> Vec<String> {
    let mut names: Vec<String> = std::env::vars_os()
        .filter_map(|(name, value)| {
            let name = name.into_string().ok()?;
            let secret = name == "SSH_AUTH_SOCK"
                || redact::names_a_secret(&name)
                || !redact::secrets(&value.to_string_lossy()).is_empty();
            secret.then_some(name)
        })
        .collect();
    names.sort();
    names
}

/// A way to make the operating system hold a command to an [`Access`].
pub trait SandboxEnforcer {
    /// The command that runs `script` confined. `temp` is a folder it may
    /// use freely.
    fn command(&self, access: &Access, temp: &Path, script: &str) -> Result<Command>;
}

/// The sandbox of this operating system. There being none is an error, not a
/// reason to run without: only `agent.sandbox = false` does that.
fn enforcer() -> Result<Box<dyn SandboxEnforcer>> {
    if cfg!(target_os = "macos") {
        return Ok(Box::new(Seatbelt));
    }
    bail!(
        "there is no sandbox for {} yet, and `agent.sandbox` asks for one",
        std::env::consts::OS
    )
}

/// Runs the repository's own commands on what the agent wrote.
pub struct Shell {
    access: Access,
    /// `None` when the configuration turned the sandbox off.
    enforcer: Option<Box<dyn SandboxEnforcer>>,
    temp: TempDir,
    proxy: Option<Proxy>,
    timeout: Duration,
}

impl Shell {
    pub fn new(config: &Config, access: &Access) -> Result<Self> {
        let enforcer = if config.agent.sandbox {
            Some(enforcer()?)
        } else {
            None
        };
        let proxy = if enforcer.is_some() && !access.hosts.is_empty() {
            Some(Proxy::start(access.hosts.clone())?)
        } else {
            None
        };
        Ok(Self {
            access: access.clone(),
            enforcer,
            temp: tempfile::Builder::new().prefix("gaia-").tempdir()?,
            proxy,
            timeout: config.agent.timeout(),
        })
    }

    /// Runs `script` with `sh`, in the worktree.
    pub fn run(&self, script: &str) -> Result<Finished> {
        let mut command = match &self.enforcer {
            None => {
                let mut open = Command::new("/bin/sh");
                open.args(["-c", script]);
                open
            }
            Some(enforcer) => {
                let temp = self.temp.path().canonicalize()?;
                let mut confined = enforcer.command(&self.access, &temp, script)?;
                for name in secret_variables() {
                    confined.env_remove(name);
                }
                confined.env("TMPDIR", &temp);
                if let Some(proxy) = &self.proxy {
                    let address = format!("http://127.0.0.1:{}", proxy.port());
                    confined.env("HTTPS_PROXY", &address);
                    confined.env("https_proxy", &address);
                }
                confined
            }
        };
        process::run(command.current_dir(&self.access.dir), self.timeout)
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }
}

/// The sandbox of macOS, through `sandbox-exec`. Apple calls the command
/// deprecated, but it is what browsers and Claude Code itself still rely on.
struct Seatbelt;

impl SandboxEnforcer for Seatbelt {
    fn command(&self, access: &Access, temp: &Path, script: &str) -> Result<Command> {
        let mut command = Command::new("/usr/bin/sandbox-exec");
        command
            .arg("-p")
            .arg(profile(access, temp)?)
            .args(["/bin/sh", "-c", script]);
        Ok(command)
    }
}

/// What any program needs to start, and the few system services a compiler,
/// a test runner or a resolver asks for. Not here on purpose: the keychain,
/// `launchd` and Apple Events, each a way to act outside the sandbox.
///
/// `xcrun_db` is where `cc` remembers the path of the real compiler. To read
/// only: whoever writes it chooses what `cc` runs outside the sandbox.
const COMMON: &str = r#"(version 1)
(deny default)
(allow process-exec process-fork)
(allow process-info* (target same-sandbox))
(allow signal (target same-sandbox))
(allow sysctl-read)
(allow ipc-posix-sem ipc-posix-shm)
(allow pseudo-tty)
(allow mach-lookup
  (global-name "com.apple.system.opendirectoryd.libinfo")
  (global-name "com.apple.system.opendirectoryd.membership")
  (global-name "com.apple.SystemConfiguration.configd")
  (global-name "com.apple.system.notification_center")
  (global-name "com.apple.system.logger")
  (global-name "com.apple.logd")
  (global-name "com.apple.trustd.agent"))
(allow file-read*)
(deny file-read*
  (subpath "/Users") (subpath "/Volumes")
  (subpath "/private/tmp") (subpath "/private/var/folders") (subpath "/private/var/tmp"))
(allow file-read-metadata (subpath "/"))
(allow file-read* (regex #"^/private/var/folders/[^/]+/[^/]+/T/xcrun_db$"))
(allow file-write* file-ioctl
  (literal "/dev/null") (literal "/dev/zero") (literal "/dev/tty") (literal "/dev/ptmx")
  (literal "/dev/dtracehelper") (subpath "/dev/fd") (regex #"^/dev/ttys[0-9]+$"))
(allow network-bind network-inbound (local ip "localhost:*"))
(allow network-outbound (remote ip "localhost:*"))
"#;

/// The profile, in Seatbelt's own language. The last rule that matches wins,
/// but only among equals: one for a single operation beats one for a family
/// (`file-read-data` over `file-read*`), and one that names a path beats one
/// that names none. Hence the same families on both sides here.
fn profile(access: &Access, temp: &Path) -> Result<String> {
    let mut text = COMMON.to_string();
    let mut listed = String::new();
    let mut rule = |verb: &str, paths: &[&Path]| -> Result<()> {
        for path in paths {
            text.push_str(&format!("({verb} (subpath {}))\n", quoted(path)?));
        }
        Ok(())
    };
    // `getcwd` fails unless every folder above can be listed. That shows the
    // names in them, the home included, and the content of none.
    for start in [access.dir.as_path(), temp] {
        for above in start.ancestors().skip(1) {
            listed.push_str(&format!(" (literal {})", quoted(above)?));
        }
    }
    // Most homes are in `/Users` and closed already; this one may not be.
    rule("deny file-read*", &[&home()?])?;
    let read: Vec<&Path> = access.read.iter().map(PathBuf::as_path).collect();
    let write: Vec<&Path> = access.write.iter().map(PathBuf::as_path).collect();
    let secret: Vec<&Path> = access.secret.iter().map(PathBuf::as_path).collect();
    rule("allow file-read*", &read)?;
    rule("allow file-read*", &[&access.git_dir, &access.dir, temp])?;
    rule("deny file-read*", &secret)?;
    rule("allow file-write*", &write)?;
    rule("allow file-write*", &[&access.dir, temp])?;
    let protected = access.protected_paths();
    let protected: Vec<&Path> = protected.iter().map(PathBuf::as_path).collect();
    rule("deny file-write*", &protected)?;
    rule("deny file-write*", &[&access.git_dir])?;
    text.push_str(&format!("(allow file-read-data{listed})\n"));
    // Also in subfolders. Gaia runs git here outside the sandbox, and git
    // runs commands it finds in the configuration of a nested repository.
    text.push_str(&format!(
        "(deny file-write* (regex #\"^{}/(.*/)?\\.[gG][iI][tT](/.*)?$\"))\n",
        pattern(&access.dir)?
    ));
    text.push_str(&format!(
        "(allow network* (local unix-socket (subpath {0})) (remote unix-socket (subpath {0})))\n",
        quoted(temp)?
    ));
    Ok(text)
}

fn plain(path: &Path) -> Result<&str> {
    match path.to_str() {
        Some(text) if !text.contains(['"', '\n']) => Ok(text),
        _ => bail!("the sandbox cannot name the path {}", path.display()),
    }
}

fn quoted(path: &Path) -> Result<String> {
    Ok(format!("\"{}\"", plain(path)?.replace('\\', "\\\\")))
}

/// The path as a regular expression that matches only itself.
fn pattern(path: &Path) -> Result<String> {
    let mut text = String::new();
    for c in plain(path)?.chars() {
        if ".+*?()|[]{}^$\\".contains(c) {
            text.push('\\');
        }
        text.push(c);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{access_to, repo_with};
    use std::ffi::OsStr;

    const CONFIG: &str = "checks = [\"true\"]\n";

    #[test]
    fn a_toolchain_is_read_without_the_folder_that_holds_it() {
        let home = Path::new("/Users/me");
        let path = OsStr::new("/usr/bin:/Users/me/.node/v24/bin:/Users/me/Library/pnpm:/Users/me");
        let found = toolchains(home, Some(path));
        for expected in [".cargo", ".node/v24/bin", ".node/v24/lib", "Library/pnpm"] {
            assert!(
                found.contains(&home.join(expected)),
                "{expected}: {found:?}"
            );
        }
        for closed in ["", ".node/v24", "Library"] {
            assert!(!found.contains(&home.join(closed)), "{closed}: {found:?}");
        }
        assert!(!found.contains(&PathBuf::from("/usr/bin")));
    }

    #[test]
    fn a_path_the_profile_cannot_quote_is_refused() {
        let access = access_to(Path::new("/work/a\"b"));
        assert!(profile(&access, Path::new("/tmp/x")).is_err());
        assert_eq!(
            pattern(Path::new("/a.b/(c)+")).unwrap(),
            "/a\\.b/\\(c\\)\\+"
        );
    }

    #[test]
    fn only_protected_paths_that_name_one_place_go_to_the_sandbox() {
        let mut access = access_to(Path::new("/w"));
        access.protected = ["gaia.toml", ".github/**", "**/*.lock"]
            .map(String::from)
            .into();
        assert_eq!(
            access.protected_paths(),
            [Path::new("/w/gaia.toml"), Path::new("/w/.github")]
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn without_a_sandbox_for_the_system_nothing_runs() {
        let repo = repo_with(&[("a.txt", "")]);
        let config = Config::parse(CONFIG).unwrap();
        let error = Shell::new(&config, &access_to(repo.path())).err().unwrap();
        assert!(error.to_string().contains("agent.sandbox"), "{error}");
    }

    /// The real thing. Each test returns early inside another sandbox, which
    /// macOS does not let one nest: that is the case when Gaia works on
    /// itself.
    #[cfg(target_os = "macos")]
    mod seatbelt {
        use super::*;
        use crate::testing::{Repo, fake_secret, write};
        use std::fs;

        fn confined(config: &str) -> Option<(Repo, Shell)> {
            let trivial = ["-p", "(version 1)(allow default)", "/usr/bin/true"];
            let available = Command::new("/usr/bin/sandbox-exec").args(trivial).output();
            if !available.unwrap().status.success() {
                return None;
            }
            let repo = repo_with(&[
                ("a.txt", "one\n"),
                ("gaia.toml", CONFIG),
                (".github/workflows/ci.yml", "on: push\n"),
            ]);
            let config = Config::parse(&format!("{CONFIG}{config}")).unwrap();
            let access = Access::new(&config, repo.path()).unwrap();
            let shell = Shell::new(&config, &access).unwrap();
            Some((repo, shell))
        }

        fn works(shell: &Shell, script: &str) {
            let done = shell.run(script).unwrap();
            assert!(done.success, "{script}: {}", done.output);
        }

        fn is_barred(shell: &Shell, script: &str) {
            let done = shell.run(script).unwrap();
            assert!(!done.success, "{script} was allowed: {}", done.output);
        }

        #[test]
        fn a_check_works_in_the_worktree_and_in_its_own_temporary_folder() {
            let Some((repo, shell)) = confined("") else {
                return;
            };
            works(
                &shell,
                "echo two > a.txt && mkdir -p target/x && rm -r target",
            );
            works(
                &shell,
                "f=$(mktemp $TMPDIR/x.XXXX) && echo x > $f && cat $f",
            );
            works(&shell, "git status --short && git log --oneline");
            works(
                &shell,
                "git init -q $TMPDIR/new && cd $TMPDIR/new && git add -A",
            );
            assert_eq!(
                fs::read_to_string(repo.path().join("a.txt")).unwrap(),
                "two\n"
            );
        }

        #[test]
        fn programs_can_ask_where_they_are() {
            let Some((repo, shell)) = confined("") else {
                return;
            };
            let here = shell.run("unset PWD; /bin/pwd").unwrap();
            assert_eq!(here.output.trim(), repo.path().to_string_lossy());
        }

        #[test]
        fn nothing_is_written_outside_the_worktree() {
            let Some((_repo, shell)) = confined("") else {
                return;
            };
            let outside = tempfile::tempdir().unwrap();
            let outside = outside.path().canonicalize().unwrap();
            let target = outside.join("x").display().to_string();
            is_barred(&shell, &format!("echo x > {target}"));
            is_barred(
                &shell,
                &format!("ln -s {} link && echo x > link/x", outside.display()),
            );
            is_barred(&shell, "echo x > $HOME/gaia-should-not-exist");
            is_barred(&shell, "echo x > /tmp/gaia-should-not-exist");
            assert!(!outside.join("x").exists());
        }

        #[test]
        fn what_is_protected_stays_even_inside_the_worktree() {
            let Some((repo, shell)) = confined("") else {
                return;
            };
            for script in [
                "echo x >> gaia.toml",
                "rm gaia.toml",
                "echo x > .github/workflows/new.yml",
                "mv .github moved",
                "git config core.fsmonitor ./x",
                "echo x > .git/hooks/pre-commit",
                "git add a.txt || echo x > .git/index",
                "git init -q inner",
                "mkdir -p inner/.GIT",
                "mkdir -p .claude && echo {} > .claude/settings.json",
            ] {
                is_barred(&shell, script);
            }
            let kept = fs::read_to_string(repo.path().join("gaia.toml")).unwrap();
            assert_eq!(kept, CONFIG);
        }

        #[test]
        fn the_home_is_closed_except_for_what_the_config_opens() {
            let Some((_repo, shell)) = confined("") else {
                return;
            };
            is_barred(&shell, "ls $HOME");
            let outside = tempfile::tempdir().unwrap();
            write(outside.path(), "note", "x");
            let folder = outside.path().display();
            is_barred(&shell, &format!("cat {folder}/note"));

            let open = format!("[sandbox]\nallow_read = [\"{folder}\"]\n");
            let (_repo, shell) = confined(&open).unwrap();
            works(&shell, &format!("cat {folder}/note"));
            is_barred(&shell, &format!("echo x > {folder}/note"));
            let open = format!("[sandbox]\nallow_write = [\"{folder}\"]\n");
            let (_repo, shell) = confined(&open).unwrap();
            works(&shell, &format!("echo x > {folder}/note"));
        }

        #[test]
        fn a_tool_that_climbs_to_the_main_checkout_reads_only_what_git_tracks() {
            let Some((repo, _shell)) = confined("") else {
                return;
            };
            write(repo.path(), "Cargo.toml", "[workspace]\n");
            write(repo.path(), ".cargo/config.toml", "");
            write(repo.path(), "src/bin/main.rs", "");
            write(repo.path(), "conf/a/b.toml", "");
            write(repo.path(), "conf/c.toml", "");
            git::git(repo.path(), &["add", "-A"]).unwrap();
            git::git(repo.path(), &["commit", "-qm", "more"]).unwrap();
            write(repo.path(), ".env", "x");
            write(repo.path(), "conf/key.pem", "x");
            write(repo.path(), "node_modules/a/index.js", "");
            let worktree = crate::workspace::create(repo.path(), "task", "HEAD").unwrap();
            let config = Config::parse(CONFIG).unwrap();
            let access = Access::new(&config, &worktree.dir).unwrap();
            let shell = Shell::new(&config, &access).unwrap();
            for tracked in [
                "Cargo.toml",
                ".cargo/config.toml",
                "src/bin/main.rs",
                "conf/a/b.toml",
                "conf/c.toml",
                "node_modules/a/index.js",
            ] {
                works(&shell, &format!("cat ../../../{tracked}"));
                is_barred(&shell, &format!("echo x >> ../../../{tracked}"));
            }
            is_barred(&shell, "cat ../../../.env");
            is_barred(&shell, "cat ../../../conf/key.pem");
            assert!(access.read.contains(&repo.path().join("src")));
        }

        #[test]
        fn the_network_is_this_machine_only() {
            let Some((_repo, shell)) = confined("") else {
                return;
            };
            let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = server.local_addr().unwrap().port();
            works(&shell, &format!("nc -z 127.0.0.1 {port}"));
            // An address, so it fails for the rule and not for the name. It
            // is refused at once; without the rule it would wait.
            let refused = shell.run("curl -sS -m 5 http://192.0.2.1/ 2>&1").unwrap();
            assert!(!refused.success);
            assert!(!refused.output.contains("timed out"), "{}", refused.output);
        }

        #[test]
        fn a_host_off_the_list_is_refused_on_the_way_out() {
            let hosts = "[sandbox]\nallow_hosts = [\"allowed.invalid\"]\n";
            let Some((_repo, shell)) = confined(hosts) else {
                return;
            };
            let refused = shell.run("curl -sS -m 5 https://example.com 2>&1").unwrap();
            assert!(!refused.success);
            assert!(refused.output.contains("403"), "{}", refused.output);
            // Around the proxy there is no way either.
            is_barred(&shell, "curl -sS -m 5 --noproxy '*' https://example.com");
        }

        #[test]
        fn a_check_cannot_reach_out_through_another_program() {
            let Some((_repo, shell)) = confined("") else {
                return;
            };
            is_barred(&shell, "open -g /System/Applications/Calculator.app");
            is_barred(
                &shell,
                "osascript -e 'tell application \"Finder\" to get name of startup disk'",
            );
            is_barred(&shell, "security find-generic-password -s anything-at-all");
            is_barred(&shell, "launchctl submit -l gaia-test -- /usr/bin/true");
        }

        #[test]
        fn secrets_in_the_environment_do_not_reach_the_checks() {
            let Some((_repo, shell)) = confined("") else {
                return;
            };
            // Safe here: the name is used by no other test.
            unsafe { std::env::set_var("GAIA_TEST_API_TOKEN", fake_secret("", 20)) };
            works(
                &shell,
                "test -z \"$GAIA_TEST_API_TOKEN\" && test -n \"$PATH\"",
            );
            unsafe { std::env::remove_var("GAIA_TEST_API_TOKEN") };
        }
    }
}
