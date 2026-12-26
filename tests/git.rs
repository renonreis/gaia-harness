mod common;

use common::{Folder, run};
use gaia::git::Repo;
use std::fs;
use std::process::Command;

fn git(repo: &Repo, args: &[&str]) -> String {
    let o = run(Command::new("git").arg("-C").arg(&repo.0).args(args), "");
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap()
}

fn start(folder: &Folder) -> (Repo, String) {
    let repo = Repo(folder.0.join("repo"));
    fs::create_dir_all(&repo.0).unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["config", "user.name", "Me"]);
    git(&repo, &["config", "user.email", "me@localhost"]);
    fs::write(repo.0.join("a.txt"), "a\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "a"]);
    let commit = git(&repo, &["rev-parse", "HEAD"]).trim().to_string();
    (repo, commit)
}

#[test]
fn the_change_is_applied_and_described_without_running_a_hook() {
    let folder = Folder::new("git-apply");
    let (repo, base) = start(&folder);
    let hook = repo.0.join(".git/hooks/pre-commit");
    fs::write(&hook, "#!/bin/sh\ntouch ../hook-ran\nexit 1\n").unwrap();
    fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();

    let w = repo.worktree(&folder.0.join("w"), "task", &base).unwrap();
    fs::write(w.0.join("left over.txt"), "x").unwrap();
    let diff = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1,2 @@\n-a\n+b\n+c\ndiff --git a/l b/l\nnew file mode 120000\n--- /dev/null\n+++ b/l\n@@ -0,0 +1 @@\n+/etc/passwd\n\\ No newline at end of file\n";
    let files = w.apply(&base, diff.as_bytes()).unwrap();
    let seen: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.status, f.mode.as_str(), f.lines)).collect();
    assert_eq!(seen, [("a.txt", 'M', "100644", Some(3)), ("l", 'A', "120000", Some(1))]);
    assert!(!w.0.join("left over.txt").exists());
    assert_eq!(w.added(&base).unwrap(), "b\nc\n/etc/passwd\n");

    let commit = w.commit("feat: change").unwrap();
    assert_ne!(commit, base);
    assert!(!folder.0.join("hook-ran").exists());
    repo.remove_worktree(&w.0, "task").unwrap();
    assert!(!w.0.exists() && !git(&repo, &["branch"]).contains("task"));
}

#[test]
fn a_change_cannot_leave_the_worktree() {
    let folder = Folder::new("git-outside");
    let (repo, base) = start(&folder);
    let w = repo.worktree(&folder.0.join("w"), "task", &base).unwrap();
    let new = |path: &str| {
        format!("diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1 @@\n+x\n")
    };
    let link = "diff --git a/out b/out\nnew file mode 120000\n--- /dev/null\n+++ b/out\n@@ -0,0 +1 @@\n+..\n\\ No newline at end of file\n";
    for diff in [new("../escaped"), new(".git/hooks/pre-push"), format!("{link}{}", new("out/escaped"))] {
        assert!(w.apply(&base, diff.as_bytes()).is_err(), "{diff}");
        assert!(!folder.0.join("escaped").exists());
    }
}
