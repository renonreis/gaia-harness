//! What the command answers without the personal configuration.
#[allow(dead_code)] // only starts the command
mod common;

fn gaia(args: &[&str]) -> std::process::Output {
    common::gaia(args).output().unwrap()
}

#[test]
fn shows_the_version_without_personal_configuration() {
    let s = gaia(&["--version"]);
    assert!(s.status.success());
    let text = String::from_utf8(s.stdout).unwrap();
    let expected = format!("gaia {} (", env!("CARGO_PKG_VERSION"));
    assert!(text.starts_with(&expected), "{text}");
}

#[test]
fn unknown_argument_is_an_error() {
    for args in [&["fly"][..], &[], &["--versions"]] {
        let s = gaia(args);
        assert_eq!(s.status.code(), Some(2), "{args:?}");
        assert!(s.stdout.is_empty());
    }
}
