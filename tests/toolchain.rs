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

/// Stands in for Docker and keeps what `create` asked of it.
#[test]
fn the_agent_is_told_the_limits_its_container_gets() {
    let script = r#". sandbox/lib.sh; docker() { echo "$*" >&2; }; verify() { :; }; limits; create x no-network"#;
    for (cpus, memory) in [("", ""), ("3", "1234m")] {
        let mut c = std::process::Command::new("bash");
        c.args(["-c", script])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .env_remove("GAIA_CPUS")
            .env_remove("GAIA_MEMORY");
        if !cpus.is_empty() {
            c.env("GAIA_CPUS", cpus).env("GAIA_MEMORY", memory);
        }
        let output = c.output().unwrap();
        let [told, run] = [output.stdout, output.stderr].map(|t| String::from_utf8(t).unwrap());
        let (told_cpus, told_memory) = told.trim().split_once(' ').unwrap();
        assert!(
            run.contains(&format!("--cpus {told_cpus} --memory {told_memory} --memory-swap {told_memory} ")),
            "{told}{run}"
        );
        assert!(cpus.is_empty() || told.trim() == format!("{cpus} {memory}"), "{told}");
    }
}
