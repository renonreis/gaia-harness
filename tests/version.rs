//! `gaia --version`, a smoke test of the program itself.

use std::process::Command;

#[test]
fn the_version_flag_prints_the_name_and_the_crate_version() {
    let home = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_gaia"))
        .arg("--version")
        .env("GAIA_HOME", home.path())
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout.trim(), concat!("gaia ", env!("CARGO_PKG_VERSION")));
}
