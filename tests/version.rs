//! A bad version is rolled back with one command, without depending on the bad binary.
mod common;

use common::{Folder, project, run};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Home(Folder);

impl Home {
    fn version(&self, args: &[&str]) -> (bool, String) {
        let mut c = Command::new(project().join("scripts/version.sh"));
        c.args(args).env("GAIA_ROOT", self.0.0.join("root")).env("GAIA_BIN", self.0.0.join("bin"));
        c.env("GAIA_STATE", self.0.0.join("state"));
        let s = run(&mut c, "");
        let text = [s.stdout, s.stderr].concat();
        (s.status.success(), String::from_utf8_lossy(&text).into_owned())
    }

    /// Creates a fake binary and tries to activate it.
    fn save(&self, script: &str) -> bool {
        let b = self.0.0.join("candidate");
        fs::write(&b, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&b, fs::Permissions::from_mode(0o755)).unwrap();
        self.version(&["save", b.to_str().unwrap()]).0
    }

    fn gaia(&self, arg: &str) -> (bool, String) {
        let s = run(Command::new(self.0.0.join("bin/gaia")).arg(arg), "");
        (s.status.success(), String::from_utf8(s.stdout).unwrap())
    }
}

#[test]
fn bad_version_rolls_back_with_one_command() {
    let c = Home(Folder::new("rollback"));
    assert!(!c.version(&["rollback"]).0, "there was nothing to go back to");
    assert!(c.save("echo 'gaia 0.1.0 (aaa1)'"));
    assert!(!c.version(&["rollback"]).0, "there was only one version");

    // It reports its version, so it is activated, but breaks when used.
    assert!(c.save("[ \"$1\" = --version ] && echo 'gaia 0.2.0 (bbb2)' || exit 1"));
    assert!(!c.gaia("--help").0);
    let (ok, output) = c.version(&["rollback"]);
    assert!(ok && output.contains("went back from 0.2.0-bbb2 to 0.1.0-aaa1"), "{output}");
    assert_eq!(c.gaia("--help"), (true, "gaia 0.1.0 (aaa1)\n".into()));

    // The bad one stays saved, for investigation.
    assert!(c.version(&["list"]).1.contains("  0.2.0-bbb2"));
}

#[test]
fn version_that_does_not_start_is_never_activated() {
    let c = Home(Folder::new("start"));
    assert!(c.save("echo 'gaia 0.1.0 (aaa1)'"));
    for bad in ["exit 1", "echo something else", "echo 'gaia ../../x (y)'"] {
        assert!(!c.save(bad), "activated: {bad}");
    }
    assert_eq!(c.gaia("--version").1, "gaia 0.1.0 (aaa1)\n");
}

/// A repository with `version.sh` and a fake `cargo`: the real one would run these same tests, forever.
struct Repo(Home);

impl Repo {
    fn new(name: &str) -> Self {
        let r = Self(Home(Folder::new(name)));
        for file in ["scripts/version.sh", "rust-toolchain.toml", ".gitignore"] {
            fs::create_dir_all(r.path("repo/scripts")).unwrap();
            fs::copy(project().join(file), r.path("repo").join(file)).unwrap();
        }
        fs::create_dir_all(r.path("fake")).unwrap();
        fs::write(
            r.path("fake/cargo"),
            r#"#!/bin/sh
echo "$*" >> "$CALLS"
[ "$1" != "$SLOW" ] || sleep 1.1
[ "$1" != "$FAILS" ] || exit 1
case $1 in
  --version) echo "cargo $(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml) (fake)" ;;
  build)
    mkdir -p target/release
    printf '#!/bin/sh\necho "gaia 0.2.0 (%s)"\n' "$GAIA_COMMIT" > target/release/gaia
    [ "$FAILS" != activation ] || echo 'exit 1' >> target/release/gaia
    chmod 755 target/release/gaia ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(r.path("fake/cargo"), fs::Permissions::from_mode(0o755)).unwrap();
        r.git(&["init", "-q"]);
        r.git(&["add", "-A"]);
        r.git(&["commit", "-qm", "test: base"]);
        r
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.0.0.join(name)
    }

    fn git(&self, args: &[&str]) -> String {
        let mut g = Command::new("git");
        g.args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"])
            .args(args)
            .current_dir(self.path("repo"));
        let s = run(&mut g, "");
        assert!(s.status.success(), "git {args:?}");
        String::from_utf8(s.stdout).unwrap().trim().into()
    }

    /// What fails is `test`, `build`, `activation` or nothing.
    fn command(&self, fails: &str) -> Command {
        fs::write(self.path("calls"), "").unwrap();
        let mut c = Command::new(self.path("repo/scripts/version.sh"));
        c.arg("install")
            .env("PATH", format!("{}:{}", self.path("fake").display(), std::env::var("PATH").unwrap()))
            .env("FAILS", fails)
            .env("SLOW", "")
            .env("CALLS", self.path("calls"))
            .env("GAIA_ROOT", self.path("root"))
            .env("GAIA_BIN", self.path("bin"))
            .env("GAIA_STATE", self.path("state"))
            .env_remove("CARGO_TARGET_DIR");
        c
    }

    fn install(&self, fails: &str) -> (bool, String) {
        ended(&mut self.command(fails))
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.path("calls")).unwrap()
    }

    fn log(&self) -> Vec<Line> {
        lines(&self.path("state/installs.log"))
    }
}

fn ended(c: &mut Command) -> (bool, String) {
    let s = run(c, "");
    (s.status.success(), String::from_utf8(s.stderr).unwrap())
}

/// One installation in the log. A step that did not run has no time.
struct Line {
    commit: String,
    tests: Option<u64>,
    build: Option<u64>,
    total: u64,
    result: String,
}

fn lines(log: &Path) -> Vec<Line> {
    let text = fs::read_to_string(log).unwrap();
    let time = |field: &str, name: &str| {
        let value = field.strip_prefix(name).unwrap_or_else(|| panic!("{name} is missing: {text}"));
        (value != "-").then(|| value.parse().unwrap())
    };
    text.lines()
        .map(|line| {
            let [date, commit, tests, build, total, result] = line.split(' ').collect::<Vec<_>>()[..] else {
                panic!("not six fields: {line}");
            };
            let shape: String = date.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
            assert_eq!(shape.replace('-', "+"), "0000+00+00T00:00:00+0000", "{line}");
            Line {
                commit: commit.into(),
                tests: time(tests, "tests="),
                build: time(build, "build="),
                total: time(total, "total=").unwrap(),
                result: result.into(),
            }
        })
        .collect()
}

#[test]
fn install_only_switches_versions_if_the_tests_pass() {
    let r = Repo::new("install");
    assert!(r.0.save("echo 'gaia 0.1.0 (aaa1)'"));

    let (ok, error) = r.install("test");
    assert!(!ok && error.contains("the tests failed"), "{error}");
    assert_eq!(r.calls(), "--version\ntest --locked --quiet\n", "it should not build");
    assert_eq!(r.0.gaia("--version").1, "gaia 0.1.0 (aaa1)\n");

    let (ok, error) = r.install("");
    assert!(ok, "{error}");
    assert_eq!(r.calls(), "--version\ntest --locked --quiet\nbuild --release --locked --quiet\n");
    assert!(r.0.gaia("--version").1.starts_with("gaia 0.2.0 ("));
}

#[test]
fn two_installations_leave_two_comparable_lines() {
    let r = Repo::new("log-two");
    let first = r.git(&["rev-parse", "--short=10", "HEAD"]);
    let (ok, error) = ended(r.command("").env("SLOW", "test"));
    assert!(ok && error.is_empty(), "{error}");
    r.git(&["commit", "-qm", "test: next", "--allow-empty"]);
    let second = r.git(&["rev-parse", "--short=10", "HEAD"]);
    let (ok, error) = ended(r.command("").env("SLOW", "build"));
    assert!(ok && error.is_empty(), "{error}");

    let log = r.log();
    assert_eq!(log.iter().map(|l| l.commit.as_str()).collect::<Vec<_>>(), [first, second]);
    for l in &log {
        assert_eq!(l.result, "ok");
        assert!(l.total >= l.tests.unwrap() + l.build.unwrap());
    }
    assert!(log[0].tests >= Some(1) && log[1].build >= Some(1), "each time belongs to its own step");
}

#[test]
fn a_failed_installation_is_logged_as_failed() {
    let r = Repo::new("log-failed");
    for (fails, tests, build) in [("test", true, false), ("build", true, true), ("activation", true, true)] {
        assert!(!r.install(fails).0, "{fails}");
        let log = r.log();
        let l = log.last().unwrap();
        assert_eq!((l.result.as_str(), l.tests.is_some(), l.build.is_some()), ("failed", tests, build), "{fails}");
    }

    // Refused before the tests.
    fs::write(r.path("repo/new"), "").unwrap();
    let (ok, error) = r.install("");
    assert!(!ok && error.contains("uncommitted changes"), "{error}");
    let log = r.log();
    assert_eq!(log.len(), 4, "one line for each installation");
    assert_eq!((log[3].result.as_str(), log[3].tests, log[3].build), ("failed", None, None));
}

#[test]
fn an_interrupted_installation_is_logged_as_failed() {
    let r = Repo::new("log-interrupted");
    // The fake `cargo` ends the script that called it, and then ends well.
    let cargo = fs::read_to_string(r.path("fake/cargo")).unwrap();
    fs::write(r.path("fake/cargo"), cargo.replace("case $1 in", "[ \"$1\" != test ] || kill -TERM $PPID\ncase $1 in"))
        .unwrap();
    assert!(!r.install("").0);
    assert_eq!(r.calls(), "--version\ntest --locked --quiet\n");
    let log = r.log();
    assert_eq!((log.len(), log[0].result.as_str(), log[0].build), (1, "failed", None));
}

#[test]
fn without_a_log_the_installation_ends_the_same() {
    let r = Repo::new("log-blocked");
    let check = |why: &str| {
        for fails in ["test", "build", "activation", ""] {
            let (ok, error) = r.install(fails);
            assert_eq!(ok, fails.is_empty(), "{why}, {fails}: {error}");
            assert!(error.contains("WARNING: could not add this installation to"), "{why}, {fails}: {error}");
            assert_eq!(error.contains("ERROR: the tests failed"), fails == "test", "{why}, {fails}: {error}");
        }
        assert!(r.0.gaia("--version").1.starts_with("gaia 0.2.0 ("), "{why}");
    };
    fs::write(r.path("state"), "").unwrap();
    check("the folder is a file");
    fs::remove_file(r.path("state")).unwrap();
    fs::create_dir_all(r.path("state/installs.log")).unwrap();
    check("the log is a folder");
    fs::remove_dir(r.path("state/installs.log")).unwrap();
    assert!(run(Command::new("mkfifo").arg(r.path("state/installs.log")), "").status.success());
    check("the log is a pipe that nobody reads");
}

#[test]
fn the_documents_say_where_the_log_is() {
    let r = Repo::new("log-place");
    let (ok, error) = ended(r.command("").env_remove("GAIA_STATE").env("HOME", r.path("home")));
    assert!(ok, "{error}");
    assert_eq!(lines(&r.path("home/.local/state/gaia/installs.log")).len(), 1);
    for name in ["README", "docs/runbook", "docs/architecture"] {
        for end in ["md", "pt-BR.md"] {
            let text = fs::read_to_string(project().join(format!("{name}.{end}"))).unwrap();
            assert!(text.contains("`~/.local/state/gaia/installs.log`"), "{name}.{end}");
        }
    }
}
