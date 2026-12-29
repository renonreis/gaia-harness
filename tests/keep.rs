mod common;

use common::{Folder, run};
use gaia::record::{Record, Task};
use gaia::{git::Repo, keep};
use std::fs;
use std::process::Command;

#[test]
fn only_old_copies_that_git_can_make_again_are_deleted() {
    let folder = Folder::new("keep");
    let repo = folder.0.join("repo");
    fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| assert!(run(Command::new("git").arg("-C").arg(&repo).args(args), "").status.success());
    git(&["init", "-q"]);
    fs::write(repo.join("a.txt"), "a").unwrap();
    git(&["add", "-A"]);
    git(&["-c", "user.name=a", "-c", "user.email=a@localhost", "commit", "-qm", "a"]);

    let (project, state) = (Repo(repo.clone()), folder.0.join("state"));
    let (record, commit) = (Record::open(&state).unwrap(), project.text(&["rev-parse", "HEAD"]).unwrap());
    let place = repo.to_string_lossy().into_owned();
    let mut task = Task { folder: place, base_commit: commit.clone(), stage: "execute".into(), ..Task::default() };
    record.add_task(&mut task).unwrap();
    let copy = |i: usize| state.join(format!("runs/{i}/original.tar"));
    for i in 0..24 {
        record.start_step(&task, 1, &i.to_string(), "m", "e").unwrap();
        fs::create_dir_all(state.join(format!("runs/{i}"))).unwrap();
        fs::write(state.join(format!("runs/{i}/events.jsonl")), "log").unwrap();
        fs::write(copy(i), project.archive(&commit).unwrap()).unwrap();
    }
    fs::write(copy(1), "something that is not in Git").unwrap();

    let task = keep::lock(&state, &keep::name("", 0)).unwrap().unwrap();
    assert_eq!(keep::old_copies(&state, &record, "").unwrap(), 0, "the task is at work");
    drop(task);
    assert_eq!(keep::old_copies(&state, &record, "").unwrap(), 3);
    let left: Vec<usize> = (0..24).filter(|i| copy(*i).exists()).collect();
    assert_eq!(left, [vec![1], (4..24).collect()].concat(), "the 20 newest and the one that cannot be made again");
    assert!((0..24).all(|i| state.join(format!("runs/{i}/events.jsonl")).exists()), "logs always stay");
}
