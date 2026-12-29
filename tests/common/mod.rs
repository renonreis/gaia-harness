use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::{fs, process};

#[allow(dead_code)] // not every test file uses it
pub fn project() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The program without the variables of who runs the tests, except the ones that keep it away from their login.
#[allow(dead_code)] // not every test file uses it
pub fn gaia(args: &[&str]) -> Command {
    let on = std::env::var_os("GAIA_ESCAPED").is_some();
    assert!(
        on,
        "The tests are not isolated from your login. Run them with `cargo test`, which uses tests/isolated/run.sh"
    );
    let mut c = Command::new(env!("CARGO_BIN_EXE_gaia"));
    c.args(args).env_clear();
    for name in [
        "PATH",
        "HOME",
        "GAIA_ESCAPED",
        "GIT_ALLOW_PROTOCOL",
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_NOSYSTEM",
        "GIT_TERMINAL_PROMPT",
    ] {
        c.env(name, std::env::var_os(name).unwrap_or_else(|| panic!("tests/isolated/run.sh did not set {name}")));
    }
    c
}

/// Temporary folder owned by the test, deleted at the end.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        // Does not use /tmp: it may forbid running files, as in the sandbox.
        let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", process::id()));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn run(command: &mut Command, input: &str) -> Output {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    // The command may finish without reading the input; that is not a test error.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}
