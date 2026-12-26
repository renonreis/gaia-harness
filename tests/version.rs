//! A bad version is rolled back with one command, without depending on the bad binary.
mod common;

use common::{Folder, project, run};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

struct Home(Folder);

impl Home {
    fn version(&self, args: &[&str]) -> (bool, String) {
        let mut c = Command::new(project().join("scripts/version.sh"));
        c.args(args)
            .env("GAIA_ROOT", self.0.0.join("root"))
            .env("GAIA_BIN", self.0.0.join("bin"));
        let s = run(&mut c, "");
        let text = [s.stdout, s.stderr].concat();
        (
            s.status.success(),
            String::from_utf8_lossy(&text).into_owned(),
        )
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
    assert!(
        !c.version(&["rollback"]).0,
        "there was nothing to go back to"
    );
    assert!(c.save("echo 'gaia 0.1.0 (aaa1)'"));
    assert!(!c.version(&["rollback"]).0, "there was only one version");

    // It reports its version, so it is activated, but breaks when used.
    assert!(c.save("[ \"$1\" = --version ] && echo 'gaia 0.2.0 (bbb2)' || exit 1"));
    assert!(!c.gaia("--help").0);
    let (ok, output) = c.version(&["rollback"]);
    assert!(
        ok && output.contains("went back from 0.2.0-bbb2 to 0.1.0-aaa1"),
        "{output}"
    );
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

/// Uses a fake `cargo`: the real one would run these same tests, forever.
#[test]
fn install_only_switches_versions_if_the_tests_pass() {
    let c = Home(Folder::new("install"));
    assert!(c.save("echo 'gaia 0.1.0 (aaa1)'"));

    let repo = c.0.0.join("repo");
    fs::create_dir_all(repo.join("scripts")).unwrap();
    for file in ["scripts/version.sh", "rust-toolchain.toml", ".gitignore"] {
        fs::copy(project().join(file), repo.join(file)).unwrap();
    }
    let fake = c.0.0.join("fake");
    fs::create_dir_all(&fake).unwrap();
    fs::write(
        fake.join("cargo"),
        r#"#!/bin/sh
echo "$1" >> "$CALLS"
case $1 in
  --version) echo "cargo $(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml) (fake)" ;;
  test) exit "$TESTS" ;;
  build)
    mkdir -p target/release
    printf '#!/bin/sh\necho "gaia 0.2.0 (%s)"\n' "$GAIA_COMMIT" > target/release/gaia
    chmod 755 target/release/gaia ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(fake.join("cargo"), fs::Permissions::from_mode(0o755)).unwrap();
    let git = |args: &[&str]| {
        let mut g = Command::new("git");
        g.args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .current_dir(&repo);
        assert!(run(&mut g, "").status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "test: base"]);

    let calls = c.0.0.join("calls");
    let install = |tests: &str| {
        fs::write(&calls, "").unwrap();
        let path = format!("{}:{}", fake.display(), std::env::var("PATH").unwrap());
        let s = run(
            Command::new(repo.join("scripts/version.sh"))
                .arg("install")
                .env("PATH", path)
                .env("TESTS", tests)
                .env("CALLS", &calls)
                .env("GAIA_ROOT", c.0.0.join("root"))
                .env("GAIA_BIN", c.0.0.join("bin"))
                .env_remove("CARGO_TARGET_DIR"),
            "",
        );
        let error = String::from_utf8(s.stderr).unwrap();
        (
            s.status.success(),
            error,
            fs::read_to_string(&calls).unwrap(),
        )
    };

    let (ok, error, done) = install("1");
    assert!(!ok && error.contains("the tests failed"), "{error}");
    assert_eq!(done, "--version\ntest\n", "it should not build");
    assert_eq!(c.gaia("--version").1, "gaia 0.1.0 (aaa1)\n");

    let (ok, error, done) = install("0");
    assert!(ok, "{error}");
    assert_eq!(done, "--version\ntest\nbuild\n");
    assert!(c.gaia("--version").1.starts_with("gaia 0.2.0 ("));
}
