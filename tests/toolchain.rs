//! The sandbox must build with the same Rust version that the project pins.

fn between<'a>(text: &'a str, before: &str, after: &str) -> &'a str {
    let (_, rest) = text.split_once(before).unwrap();
    rest.split_once(after).unwrap().0
}

#[test]
fn sandbox_uses_the_project_rust() {
    let project = include_str!("../rust-toolchain.toml");
    let image = include_str!("../sandbox/Dockerfile.task");
    assert_eq!(
        between(image, "FROM rust:", "-slim"),
        between(project, "channel = \"", "\"")
    );
}
