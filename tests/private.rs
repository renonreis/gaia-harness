//! The state folder is only for its owner, whatever the permissions that the system gives by default.
mod common;
mod world;

use common::project;
use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use world::World;

/// The same command, in a system where everyone may read and write what is created.
fn open_by_default(command: &Command) -> Command {
    let mut c = Command::new("sh");
    c.args(["-c", "umask 000; exec \"$0\" \"$@\""]).arg(command.get_program()).args(command.get_args()).env_clear();
    c.envs(command.get_envs().filter_map(|(name, value)| Some((name, value?))));
    c.current_dir(command.get_current_dir().unwrap());
    c
}

fn run(command: &mut Command) -> String {
    let output = common::run(command, "");
    let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
    assert!(output.status.success(), "{text}");
    text
}

/// Everything in a folder, itself included, without following links.
fn all(folder: &Path) -> Vec<PathBuf> {
    let mut found = vec![folder.to_path_buf()];
    if folder.symlink_metadata().unwrap().is_dir() {
        found.extend(fs::read_dir(folder).unwrap().flat_map(|one| all(&one.unwrap().path())));
    }
    found
}

fn mode(path: &Path) -> u32 {
    path.symlink_metadata().unwrap().mode() & 0o7777
}

fn set(path: &Path, mode: u32) {
    fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
}

fn open_to_others(folder: &Path) -> Vec<PathBuf> {
    all(folder).into_iter().filter(|path| !path.is_symlink() && mode(path) & 0o077 != 0).collect()
}

#[test]
fn everything_that_a_task_and_a_review_create_is_only_for_the_owner() {
    let w = World::new("private-new");
    w.write("repo/tool.sh", "#!/bin/sh\necho works\n");
    set(&w.path("repo/tool.sh"), 0o755);
    w.commit("chore: a program");
    fs::remove_dir(w.path("state")).unwrap();
    let state = w.path("above/state");
    let start = |args: &[&str]| run(open_by_default(&w.command(args)).env("GAIA_STATE", &state));
    // What the fake sandbox writes is not of gaia.
    let fake = ["fake", "sizes", "created", "diffs"];
    let fake: Vec<_> = [state.clone(), state.join("reviews")].iter().flat_map(|s| fake.map(|f| s.join(f))).collect();
    // After each one, because the next would correct it.
    let check = || {
        let mut open = open_to_others(&state);
        open.retain(|path| !fake.iter().any(|f| path.starts_with(f)));
        assert!(open.is_empty(), "{open:?}");
    };
    start(&["run", "7"]);
    check();
    w.write("base/a", "one\n");
    w.write("base/gaia.toml", "checks = [\"true\"]\n");
    w.write("in", "diff --git a/b b/b\nnew file mode 100644\n--- /dev/null\n+++ b/b\n@@ -0,0 +1 @@\n+two\n");
    let files = ["--diff", "../in", "--request", "../in", "--contract", "../in", "--report", "../in"];
    start(&[&["review", "--base", "../base", "--output", "../out.json"], &files[..]].concat());
    check();
    let found = all(&state);
    for part in
        ["gaia.db", "events.jsonl", "check-1.log", "change.diff", "hello.txt", "place-0", "HEAD", "measures.json"]
    {
        assert!(found.iter().any(|path| path.ends_with(part)), "{part} was not created: {found:?}");
    }
    assert_eq!(run(&mut Command::new(state.join("worktrees/o-r-7/tool.sh"))), "works\n");
    // Outside the folder, nothing changes.
    assert_eq!((mode(&w.path("above")), mode(&w.path("repo/.git/gaia-lock"))), (0o777, 0o666));
}

#[test]
fn what_the_record_writes_next_to_it_is_only_for_the_owner() {
    let w = World::new("private-record");
    let state = w.path("new");
    // While it is open, the files that SQLite keeps next to it are there.
    let look = "ls -l \"$GAIA_STATE\" | grep gaia.db > \"$FAKE_GH/files\"; exec \"$(dirname \"$0\")/real-gh\" \"$@\"";
    fs::rename(w.path("bin/gh"), w.path("bin/real-gh")).unwrap();
    w.program("gh", look);
    run(open_by_default(&w.command(&["run", "7"])).env("GAIA_STATE", &state));
    let files = w.read("gh/files");
    assert!(files.contains("gaia.db-wal") && files.lines().all(|line| line.starts_with("-rw-------")), "{files}");
}

#[test]
fn every_command_corrects_what_was_already_there_and_changes_nothing_in_it() {
    let w = World::new("private-old");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    w.write("state/worktrees/old/tool.sh", "#!/bin/sh\necho works\n");
    w.write("state/runs/old/.hidden", "text");
    w.write("state/runs/old/read-only", "text");
    let state = w.path("state");
    let everything = || {
        let content = |path: &PathBuf| if path.is_dir() { vec![] } else { fs::read(path).unwrap() };
        all(&state).into_iter().map(|path| (path.clone(), (content(&path), mode(&path)))).collect::<BTreeMap<_, _>>()
    };
    for args in [&["status"][..], &["status", "7"], &["report"], &["correct", "7", "Use blue", "--why", "taste"]] {
        for path in all(&state) {
            set(&path, if path.is_dir() || path.ends_with("tool.sh") { 0o755 } else { 0o644 });
        }
        set(&state.join("runs/old/read-only"), 0o444);
        let before = everything();
        let text = run(&mut w.command(args));
        assert!(!text.contains("may still have access"), "{text}");
        assert!(open_to_others(&state).is_empty(), "{args:?}: {:?}", open_to_others(&state));
        let after = everything();
        assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>(), "{args:?}");
        for (path, (content, mode)) in before {
            // The correction itself goes to the record.
            let same = content == after[&path].0 || args[0] == "correct" && path.ends_with("gaia.db");
            assert!(same && after[&path].1 == mode & 0o700, "{args:?}: {}", path.display());
        }
        assert_eq!(run(&mut Command::new(state.join("worktrees/old/tool.sh"))), "works\n");
    }
    // The task still knows its own worktree.
    assert!(w.gaia(&["cancel", "7"]).1.contains("cancelled"));
    assert_eq!(w.worktrees(), 0);
}

#[test]
fn a_link_does_not_change_what_is_outside() {
    let w = World::new("private-link");
    w.write("outside/folder/file", "text");
    w.write("outside/file", "text");
    w.write("disk/runs/file", "text");
    for path in all(&w.path("outside")).iter().chain(&all(&w.path("disk"))) {
        set(path, if path.is_dir() { 0o755 } else { 0o644 });
    }
    let before: Vec<_> = all(&w.path("outside")).iter().map(|path| (path.clone(), mode(path))).collect();
    symlink(w.path("outside/file"), w.path("disk/runs/link")).unwrap();
    symlink(w.path("outside/folder"), w.path("disk/runs/folder")).unwrap();
    symlink(w.path("nothing"), w.path("disk/runs/broken")).unwrap();
    // The state folder itself may be a link: what is in it is still of gaia.
    symlink(w.path("disk"), w.path("linked")).unwrap();
    let text = run(w.command(&["status"]).env("GAIA_STATE", w.path("linked")));
    assert!(!text.contains("may still have access"), "{text}");
    assert_eq!(before, all(&w.path("outside")).iter().map(|path| (path.clone(), mode(path))).collect::<Vec<_>>());
    assert!(open_to_others(&w.path("disk")).is_empty());
    assert_eq!(fs::read_link(w.path("disk/runs/link")).unwrap(), w.path("outside/file"));
}

#[test]
fn a_file_that_cannot_be_corrected_is_named_and_does_not_stop_the_rest() {
    let w = World::new("private-fails");
    for file in ["a", "b", "c"] {
        w.write(&format!("state/runs/{file}"), "text");
        set(&w.path(&format!("state/runs/{file}")), 0o644);
    }
    // Not even its owner opens it.
    set(&w.path("state/runs/b"), 0o044);
    let text = run(&mut w.command(&["status"]));
    assert!(text.contains("may still have access to") && text.contains("state/runs/b: "), "{text}");
    assert_eq!(open_to_others(&w.path("state")), [w.path("state/runs/b")]);
    assert!(text.contains("No tasks yet"), "{text}");
}

/// The proxy and the agent are not the owner of the originals, and `COPY` keeps the permissions that they have.
#[test]
fn the_images_open_every_setting_that_they_copy() {
    for image in ["Dockerfile.proxy", "Dockerfile.task", "Dockerfile.web"] {
        let text = fs::read_to_string(project().join("sandbox").join(image)).unwrap();
        let (root, _) = text.split_once("\nUSER ").unwrap();
        assert_eq!(text.matches("\nCOPY ").count(), root.matches("\nCOPY ").count(), "{image}: only root opens them");
        let mut copied = 0;
        for (start, _) in root.match_indices("\nCOPY ") {
            let (line, after) = root[start + 1..].split_once('\n').unwrap();
            let words: Vec<_> = line.split_whitespace().skip(1).filter(|word| !word.starts_with("--")).collect();
            let (to, from) = words.split_last().unwrap();
            for file in from {
                let path = if to.ends_with('/') { format!("{to}{file}") } else { to.to_string() };
                let opens = |l: &str| l.starts_with("RUN chmod 644 ") && l.split_whitespace().any(|word| word == path);
                assert!(after.lines().any(opens), "{image} does not open {path}");
                copied += 1;
            }
        }
        assert!(copied > 0, "{image}");
    }
}
