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

#[test]
fn temporary_files_go_to_the_disk_in_both_images() {
    for image in [include_str!("../sandbox/Dockerfile.task"), include_str!("../sandbox/Dockerfile.web")] {
        let line = |start: &str, part: &str| image.lines().any(|l| l.starts_with(start) && l.contains(part));
        assert!(line("ENV ", " TMPDIR=/work/tmp"), "the commands\n{image}");
        assert!(line("ENV ", " CLAUDE_CODE_TMPDIR=/work/tmp"), "Claude Code\n{image}");
        let folders = between(image, "useradd ", "chown -R task /work");
        assert!(folders.contains(" /work/tmp "), "the folder exists and belongs to the agent\n{image}");
    }
}

#[test]
fn the_instructions_have_the_sizes_of_the_sandbox() {
    let layer = include_str!("../sandbox/lib.sh");
    let told = include_str!("../stages/sandbox.md");
    let tmp = between(layer, "--read-only \\\n    --tmpfs /tmp:size=", "m ");
    assert!(told.contains(&format!("`/tmp` is small:** {tmp} MB")), "{told}");
    for (set, disk) in [("", "5 GB"), ("3072", "3 GB"), ("1500", "1500 MB")] {
        let mut c = std::process::Command::new("bash");
        c.args(["-c", ". sandbox/lib.sh; limits"]).current_dir(env!("CARGO_MANIFEST_DIR")).env("GAIA_DISK", set);
        let limits = String::from_utf8(c.output().unwrap().stdout).unwrap();
        let limits: Vec<_> = limits.split_whitespace().map(String::from).collect();
        let told = gaia::stage::sandbox(&limits.try_into().unwrap());
        assert!(
            told.contains(&format!("counts toward the {disk} of disk of this sandbox")) && !told.contains('@'),
            "{told}"
        );
    }
}

/// What `limits` says and what `create` asks of Docker, or why it refuses. This stands in for a Docker with
/// `all`: its CPUs and its memory, in bytes.
fn create(stack: &str, all: &str, cpus: &str, memory: &str) -> (String, String) {
    create_for("gaia", stack, all, cpus, memory)
}

/// The same, when `caller` is empty, as the scripts in `sandbox/` do it.
fn create_for(caller: &str, stack: &str, all: &str, cpus: &str, memory: &str) -> (String, String) {
    let script = r#". sandbox/lib.sh; verify() { :; }
        docker() { if [ "$1" = info ]; then echo "$ALL"; else echo "docker $*" >&2; fi; }
        limits; create x """#;
    let mut c = std::process::Command::new("bash");
    c.args(["-c", script]).current_dir(env!("CARGO_MANIFEST_DIR"));
    // Empty is the same as not set.
    c.env("GAIA_STACK", stack).env("ALL", all).env("GAIA_CPUS", cpus).env("GAIA_MEMORY", memory);
    c.env("GAIA_CALLER", caller).env("GAIA_DISK", "");
    let output = c.output().unwrap();
    let [told, asked] = [output.stdout, output.stderr].map(|t| String::from_utf8(t).unwrap());
    (told.trim().into(), asked)
}

#[test]
fn the_agent_is_told_the_limits_its_container_gets() {
    for stack in ["rust", "web"] {
        for (cpus, memory, expected) in [("", "", "4 6g"), ("3", "1234m", "3 1234m"), ("1.5", "1.5g", "1.5 1.5g")] {
            let (told, asked) = create(stack, "4 8589934592", cpus, memory);
            let (cpus, memory) = expected.split_once(' ').unwrap();
            assert_eq!(told, format!("{expected} 5120"), "{stack}");
            assert!(asked.contains(&format!("--cpus {cpus} --memory {memory} --memory-swap {memory} ")), "{asked}");
        }
    }
}

#[test]
fn a_limit_that_is_zero_or_invalid_is_refused_before_anything_is_created() {
    let few = "Docker has 2 CPUs, and a sandbox is set to take 4. Put `cpus = 2` in your config.toml";
    for (all, cpus, memory, why) in [
        ("4", "0", "", "invalid CPUs"),
        ("4", "0.0", "", "invalid CPUs"),
        ("4", "0.001", "", "invalid CPUs"),
        ("4", "-1", "", "invalid CPUs"),
        ("4", "two", "", "invalid CPUs"),
        ("4", ".", "", "invalid CPUs"),
        ("4", "", "0", "invalid memory"),
        ("4", "", "0g", "invalid memory"),
        ("4", "", "0.0000000001g", "invalid memory"),
        ("4", "", "-1", "invalid memory"),
        ("4", "", "5m", "invalid memory"),
        ("4", "", "lots", "invalid memory"),
        ("4", "", "99999999999999999999g", "invalid memory"),
        ("2", "", "", few),
        ("", "", "", "did not say how many CPUs"),
    ] {
        let all = if all.is_empty() { String::new() } else { format!("{all} 8589934592") };
        let (_, asked) = create("rust", &all, cpus, memory);
        assert!(asked.contains(why) && !asked.contains("docker "), "{cpus} {memory}: {asked}");
    }
}

#[test]
fn a_docker_that_is_too_small_says_what_the_one_who_called_can_change() {
    for (all, for_gaia, for_scripts) in [
        ("2 8589934592", "Put `cpus = 2` in your config.toml, or lower GAIA_CPUS if", "Set GAIA_CPUS=2, or give"),
        (
            "4 4105699328",
            "Put `memory = \"3915m\"` or less in your config.toml, or lower GAIA_MEMORY if",
            "Set GAIA_MEMORY=3915m or less, or give",
        ),
    ] {
        let (_, asked) = create_for("gaia", "rust", all, "", "");
        assert!(asked.contains(for_gaia) && !asked.contains(for_scripts), "{asked}");
        let (_, asked) = create_for("", "rust", all, "", "");
        assert!(asked.contains(for_scripts) && !asked.contains("config.toml"), "{asked}");
    }
}

#[test]
fn more_memory_than_docker_has_is_refused_before_anything_is_created() {
    // A Docker with 4 GB says a little less than that.
    let less = "Docker has 3915 MB of memory, and a sandbox is set to take 6g. Put `memory = \"3915m\"` or less in your config.toml";
    for (all, memory, why) in [
        ("4 4105699328", "", less),
        ("4 6442450943", "", "Docker has 6143 MB of memory"),
        ("4 6442450943", "6144M", "set to take 6144M"),
        ("4 1610612735", "1.5g", "set to take 1.5g"),
        ("4 4105699328", "1t", "set to take 1t"),
        ("4", "", "did not say how much memory"),
        ("4 0", "", "did not say how much memory"),
    ] {
        for stack in ["rust", "web"] {
            let (_, asked) = create(stack, all, "", memory);
            assert!(asked.contains(why) && !asked.contains("docker "), "{all} {memory}: {asked}");
        }
    }
    // All of it is still a limit, and what the message says to use is accepted.
    for (all, memory) in [("4 6442450944", ""), ("4 1610612736", "1.5g"), ("4 4105699328", "3915m")] {
        let (_, asked) = create("rust", all, "", memory);
        assert!(asked.contains("docker run") && !asked.contains("ERROR"), "{all} {memory}: {asked}");
    }
}
