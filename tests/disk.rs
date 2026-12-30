//! The disk of a sandbox, as `sandbox/lib.sh` reads it, with a Docker that gives the answers of the real one.
mod common;

use common::{Folder, project, run};
use gaia::layer::Layer;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

/// What `disk` answers when the sandbox says `inside` and Docker says that the volume has `outside`.
fn disk(name: &str, inside: &str, outside: &str) -> (Option<i32>, String) {
    let (code, text, _) = disk_of("gaia-r-agent", name, inside, outside);
    (code, text)
}

/// The same for the sandbox `all`, or more than one, with what `disk` removed.
fn disk_of(all: &str, name: &str, inside: &str, outside: &str) -> (Option<i32>, String, String) {
    let folder = Folder::new(name);
    let removed = folder.0.join("removed").display().to_string();
    let docker = format!(
        "#!/bin/bash\ncase \"$1\" in\n ps) printf '%s\\n' {all} gaia-r-agent-proxy;;\n rm) echo \"$3\" >> {removed};;\n exec) {inside};;\n \
         inspect) echo volume;;\n system) printf 'other 9.9TB\\nvolume {outside}\\n';;\nesac\n"
    );
    fs::write(folder.0.join("docker"), docker).unwrap();
    fs::set_permissions(folder.0.join("docker"), fs::Permissions::from_mode(0o755)).unwrap();
    let mut c = Command::new("bash");
    c.args(["-c", r#". "$0" && disk"#]).arg(project().join("sandbox/lib.sh"));
    c.env("PATH", format!("{}:{}", folder.0.display(), std::env::var("PATH").unwrap()));
    c.env("GAIA_RUN", "r").env("GAIA_DISK", "1000").env("GAIA_DISK_FREE", "10");
    let o = run(&mut c, "");
    let text = String::from_utf8(o.stderr).unwrap().trim().to_string();
    (o.status.code(), text, fs::read_to_string(removed).unwrap_or_default())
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
        ("echo 2048 3 1048576", 3, "3 MB of disk is free, and gaia needs 10 MB free on this computer"),
    ]
    .into_iter()
    .enumerate()
    {
        let answer = disk(&format!("disk-inside-{i}"), inside, "N/A");
        assert_eq!(answer, (Some(code), reason.to_string()), "{inside}");
    }
}

#[test]
fn the_sandbox_of_a_copy_over_the_limit_ends_alone_and_the_free_space_still_counts() {
    let all = "gaia-r-agent-copy gaia-r-agent";
    let big =
        |which: &str| format!("case $2 in *{which}) echo 2048000 1000000 4096;; *) echo 2048 1000000 4096;; esac");
    let over = "the sandbox used more than 1000 MB of disk";
    for (i, (inside, outside, code, reason, removed)) in [
        (big("-copy"), "N/A", 0, "", "gaia-r-agent-copy\n"),
        (
            "case $2 in *-copy) echo none; exit 1;; *) echo 2048 1000000 4096;; esac".into(),
            "N/A",
            0,
            "",
            "gaia-r-agent-copy\n",
        ),
        (big("-agent"), "N/A", 3, over, ""),
        (
            "echo 2048 3 1048576".into(),
            "N/A",
            3,
            "3 MB of disk is free, and gaia needs 10 MB free on this computer",
            "",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let answer = disk_of(all, &format!("disk-copy-{i}"), &inside, outside);
        assert_eq!(answer, (Some(code), reason.into(), removed.into()), "{inside}");
    }
}

/// The memory of each sandbox that Docker was asked for, and what `get_diff` answers when Git fails and the sandbox says
/// that this many of its processes ended without memory.
#[test]
fn the_sandbox_of_the_difference_has_less_memory_and_says_when_it_was_not_enough() {
    let script = r#". "$0"; verify() { :; }; copy_in() { command cat >/dev/null; }; destroy() { :; }
        run_in() { [[ "$*" != *"diff --cached"* ]]; }
        docker() { case $1 in info) echo 4 8589934592 ;; run) echo "$*" | grep -o -- '--memory [^ ]* --memory-swap [^ ]*' >&2 ;;
            exec) [[ "$*" != *memory.events* ]] || echo "$KILLS" ;; esac; }
        create checks no-network; get_diff agent /dev/null"#;
    for (kills, code, says) in [("1", 4, "used all of its 256 MB of memory. Running it again"), ("0", 1, "")] {
        let mut c = Command::new("bash");
        let o = run(c.args(["-c", script]).arg(project().join("sandbox/lib.sh")).env("KILLS", kills), "");
        let text = String::from_utf8(o.stderr).unwrap();
        let memory = "--memory 6g --memory-swap 6g\n--memory 256m --memory-swap 256m\n";
        assert!(o.status.code() == Some(code) && text.starts_with(memory) && text.contains(says), "{text}");
        assert_eq!(text.lines().count(), if kills == "1" { 3 } else { 2 }, "{text}");
    }
}

#[test]
fn a_size_that_is_not_understood_is_not_taken_as_nothing() {
    for (size, answer) in [("3g", "3072 0"), ("3GB", "3072 0"), ("256m", "256 0"), ("1.5g", " 1"), ("3221225472", " 1")]
    {
        let mut c = Command::new("bash");
        c.args(["-c", r#". "$0"; n=$(megabytes "$1"); echo "$n $?""#]).arg(project().join("sandbox/lib.sh")).arg(size);
        assert_eq!(String::from_utf8(run(&mut c, "").stdout).unwrap().trim_end(), answer, "{size}");
    }
}

/// What `fits` answers when Docker has this much memory, in MB, and besides a sandbox of gaia there are two containers:
/// `a`, with a limit of 1 GB, and `b`, without one, that uses `now`.
fn fits(name: &str, total: u64, now: &str, free: &str) -> (Option<i32>, String) {
    fits_next_to(name, total, now, free, ["", ""])
}

/// The same, with the memory of the sandbox of this task and of the one at work. Empty is the default.
fn fits_next_to(name: &str, total: u64, now: &str, free: &str, [mine, first]: [&str; 2]) -> (Option<i32>, String) {
    let folder = Folder::new(name);
    let docker = format!(
        "#!/bin/bash\ncase \"$1\" in\n info) [ {total} != 0 ] && echo {};;\n ps) printf '%s\\n' 'a ' 'b ' 'c run-1';;\n \
         inspect) [ {now} != 1MiB ] || exit 1; echo limit a 1073741824; echo limit b 0; [[ \" $* \" != *\" c \"* ]] || echo limit c 1073741824;;\n stats) echo 'now a 9GiB / 9GiB'; echo 'now b {now} / 9GiB';;\n \
         *) exit 9;;\nesac\n",
        total * 1024 * 1024
    );
    fs::write(folder.0.join("docker"), docker).unwrap();
    fs::set_permissions(folder.0.join("docker"), fs::Permissions::from_mode(0o755)).unwrap();
    let mut c = Command::new("bash");
    c.args(["-c", r#". "$0" && fits "$1""#]).arg(project().join("sandbox/lib.sh")).arg(first).env("GAIA_MEMORY", mine);
    c.env("PATH", format!("{}:{}", folder.0.display(), std::env::var("PATH").unwrap())).env("GAIA_DISK_FREE", free);
    let o = run(&mut c, "");
    (o.status.code(), String::from_utf8(o.stderr).unwrap().trim().to_string())
}

#[test]
fn two_tasks_need_the_memory_of_the_worst_case_and_twice_the_free_disk() {
    // Each task: 6 GB for the agent, 256 MB for the sandbox of the difference and 128 MB for the proxy.
    let need = 2 * (6144 + 256 + 128) + 1024 + 512 + 512;
    assert_eq!(fits("fits", need, "512MiB", "1"), (Some(0), String::new()));
    let (code, text) = fits("fits-memory", need - 7, "0.5GiB", "1");
    assert_eq!(code, Some(3));
    assert!(text.contains("1536 for the other containers and 512 for Docker itself. 7 MB are missing"), "{text}");
    let (code, text) = fits("fits-disk", need, "512MiB", "500000000");
    assert!(code == Some(3) && text.contains("it takes 1000000000 MB"), "{text}");
    assert_eq!(fits("fits-restarting", need - 512, "0B", "1"), (Some(0), String::new()));
    let (code, text) = fits("fits-stopped", 0, "512MiB", "1");
    assert_eq!((code, text.as_str()), (Some(1), "Docker did not say how much memory it has"));
    // The first one is the limits that fail, and the other is the use.
    for (i, now) in ["1MiB", "--"].into_iter().enumerate() {
        let (code, text) = fits(&format!("fits-silent-{i}"), need * 2, now, "1");
        assert!(code == Some(1) && text.contains("did not say how much memory the other"), "{text}");
    }
}

#[test]
fn a_second_task_counts_the_memory_that_the_first_one_started_with() {
    let others = 2 * (256 + 128) + 1024 + 512 + 512;
    for (i, (mine, first, both)) in
        [("2g", "10g", 12), ("10g", "2g", 12), ("2g", "", 8), ("", "2g", 8), ("010g", "2048m", 12)].iter().enumerate()
    {
        let need = both * 1024 + others;
        let ask = |total| fits_next_to(&format!("fits-first-{i}"), total, "512MiB", "1", [mine, first]);
        assert_eq!(ask(need), (Some(0), String::new()), "{mine} next to {first}");
        let (code, text) = ask(need - 1);
        assert!(code == Some(3) && text.contains(" 1 MB are missing"), "{mine} next to {first}: {text}");
    }
    let (code, text) = fits_next_to("fits-first-odd", 99999, "512MiB", "1", ["2g", "99999999999999999999g"]);
    assert!(code == Some(1) && text.contains("has to be a whole number with g or m"), "{text}");
}

#[test]
fn the_files_of_the_sandbox_change_at_once_and_only_if_they_have_to() {
    let folder = Folder::new("layer-files");
    let file = folder.0.join("layer/lib.sh");
    let write = || {
        Layer::new(&folder.0, "r", "rust").unwrap();
        fs::metadata(&file).unwrap().ino()
    };
    let first = write();
    assert_eq!(write(), first, "the same file");
    // Whoever has it open goes on with the one it had.
    fs::write(&file, "old").unwrap();
    assert_ne!(write(), first);
    assert_eq!(fs::read_to_string(&file).unwrap(), include_str!("../sandbox/lib.sh"));
    assert!(
        fs::read_dir(folder.0.join("layer")).unwrap().all(|f| !f.unwrap().path().to_string_lossy().contains("new-"))
    );
}
