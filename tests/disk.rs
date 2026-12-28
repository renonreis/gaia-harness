//! The disk of a sandbox, as `sandbox/lib.sh` reads it, with a Docker that gives the answers of the real one.
mod common;

use common::{Folder, project, run};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

/// What `disk` answers when the sandbox says `inside` and Docker says that the volume has `outside`.
fn disk(name: &str, inside: &str, outside: &str) -> (Option<i32>, String) {
    let folder = Folder::new(name);
    let docker = format!(
        "#!/bin/bash\ncase \"$1\" in\n ps) echo gaia-r-agent; echo gaia-r-agent-proxy;;\n exec) {inside};;\n \
         inspect) echo volume;;\n system) printf 'other 9.9TB\\nvolume {outside}\\n';;\nesac\n"
    );
    fs::write(folder.0.join("docker"), docker).unwrap();
    fs::set_permissions(folder.0.join("docker"), fs::Permissions::from_mode(0o755)).unwrap();
    let mut c = Command::new("bash");
    c.args(["-c", r#". "$0" && disk"#]).arg(project().join("sandbox/lib.sh"));
    c.env("PATH", format!("{}:{}", folder.0.display(), std::env::var("PATH").unwrap()));
    c.env("GAIA_RUN", "r").env("GAIA_DISK", "1000").env("GAIA_DISK_FREE", "10");
    let o = run(&mut c, "");
    (o.status.code(), String::from_utf8(o.stderr).unwrap().trim().to_string())
}

/// The real words, on the standard output, when the agent has used every process it may have.
const NO_PROCESS: &str = "echo 'clone3 exec: resource temporarily unavailable'; exit 128";

#[test]
fn a_sandbox_without_a_free_process_is_measured_from_outside() {
    for (i, (size, code, reason)) in [
        ("900MB", 0, ""),
        ("1.725GB", 3, "the sandbox used more than 1000 MB of disk"),
        ("12.5kB", 0, ""),
        ("0B", 0, ""),
    ]
    .into_iter()
    .enumerate()
    {
        let answer = disk(&format!("disk-outside-{i}"), NO_PROCESS, size);
        assert_eq!(answer, (Some(code), reason.to_string()), "{size}");
    }
}

#[test]
fn an_answer_that_is_not_a_number_is_said_as_it_is() {
    let (code, text) = disk("disk-silent", NO_PROCESS, "N/A");
    assert_eq!(code, Some(1));
    let why = "the sandbox did not say how much disk it uses: clone3 exec: resource temporarily unavailable";
    assert_eq!(text, why);
}

#[test]
fn the_answer_of_the_sandbox_counts_when_there_is_one() {
    // Kilobytes used, free blocks and the size of a block.
    for (i, (inside, code, reason)) in [
        ("echo 2048 1000000 4096", 0, ""),
        ("echo 2048000 1000000 4096", 3, "the sandbox used more than 1000 MB of disk"),
        ("echo 2048 1 4096", 3, "less than 10 MB of disk is free on this computer"),
    ]
    .into_iter()
    .enumerate()
    {
        let answer = disk(&format!("disk-inside-{i}"), inside, "N/A");
        assert_eq!(answer, (Some(code), reason.to_string()), "{inside}");
    }
}
