//! Versions that are written in more than one place stay the same.

fn between<'a>(text: &'a str, before: &str, after: &str) -> &'a str {
    let (_, rest) = text.split_once(before).unwrap();
    rest.split_once(after).unwrap().0
}

#[test]
fn sandbox_uses_the_project_rust() {
    let project = include_str!("../rust-toolchain.toml");
    let image = include_str!("../sandbox/Dockerfile.task");
    assert_eq!(between(image, "FROM rust:", "-slim"), between(project, "channel = \"", "\""));
}

#[test]
fn both_images_have_the_same_agent() {
    let agent = |image| between(image, "ARG CLAUDE_VERSION", "\nRUN").lines().take(3).collect::<Vec<_>>();
    let web = agent(include_str!("../sandbox/Dockerfile.web"));
    assert_eq!(agent(include_str!("../sandbox/Dockerfile.task")), web);
}
