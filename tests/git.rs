mod common;

use common::{Folder, run};
use gaia::git::Repo;
use std::fs::{self, File};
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
    let seen: Vec<_> =
        files.iter().map(|f| (f.path.as_str(), f.status, f.mode.as_str(), f.added + f.removed)).collect();
    assert_eq!(seen, [("a.txt", 'M', "100644", 3), ("l", 'A', "120000", 1)]);
    assert!(!w.0.join("left over.txt").exists());
    assert_eq!(w.added(&base).unwrap(), "b\nc\n/etc/passwd\n");

    let commit = w.commit("feat: change").unwrap();
    assert_ne!(commit, base);
    assert!(!folder.0.join("hook-ran").exists());
    repo.remove_worktree(&w.0, "task").unwrap();
    assert!(!w.0.exists() && !git(&repo, &["branch"]).contains("task"));
}

#[test]
fn a_change_is_read_without_touching_the_repository_and_only_if_it_is_whole() {
    let folder = Folder::new("git-added-by");
    let (repo, base) = start(&folder);
    fs::write(repo.0.join("a.txt"), "b\n").unwrap();
    fs::write(repo.0.join("new.bin"), [b"key\0".as_slice(), &[7; 900]].concat()).unwrap();
    git(&repo, &["add", "-A"]);
    let diff = git(&repo, &["diff", "--cached", "--binary"]);
    git(&repo, &["reset", "-q", "--hard"]);
    git(&repo, &["prune"]);
    let before = git(&repo, &["count-objects", "-v"]);
    let read = |diff: &str| repo.added_by(&base, diff.as_bytes(), &folder.0.join("place"));
    let added = read(&diff).unwrap();
    assert!(added.starts_with("b\n") && added.contains("key\0"), "{added}");
    for cut in [diff.len() - 1, diff.len() - 12, diff.find("GIT binary").unwrap() + 30] {
        assert!(read(&diff[..cut]).is_err(), "cut at {cut} of {}", diff.len());
    }
    assert_eq!((git(&repo, &["status", "--porcelain"]), git(&repo, &["count-objects", "-v"])), (String::new(), before));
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

#[test]
fn attributes_and_odd_lines_do_not_hide_content_or_run_a_filter() {
    let folder = Folder::new("git-hide");
    let (repo, base) = start(&folder);
    let mark = folder.0.join("filter-ran");
    git(&repo, &["config", "filter.f.clean", &format!("touch '{}'; cat", mark.display())]);
    git(&repo, &["config", "color.ui", "always"]);
    let w = repo.worktree(&folder.0.join("w"), "task", &base).unwrap();
    // The change comes from another folder, as it does from the sandbox.
    let other = folder.0.join("other");
    git(&repo, &["worktree", "add", "-q", "--detach", &other.to_string_lossy(), &base]);
    fs::write(other.join(".gitattributes"), "* -diff filter=f\n").unwrap();
    fs::write(other.join("big.txt"), "++ key\n".repeat(500)).unwrap();
    fs::write(other.join("odd.bin"), "a\0b\nkey2\n").unwrap();
    let other = Repo(other);
    git(&other, &["add", "-A"]);
    let diff = git(&other, &["diff", "--cached", "--binary", "--no-color"]);
    let _ = fs::remove_file(&mark);

    let files = w.apply(&base, diff.as_bytes()).unwrap();
    assert!(!mark.exists(), "a filter ran on the host");
    let seen: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.added, f.binary)).collect();
    assert_eq!(seen, [(".gitattributes", 1, false), ("big.txt", 500, false), ("odd.bin", 2, true)]);
    let added = w.added(&base).unwrap();
    assert!(added.contains("\n++ key\n") && added.contains("key2\n"), "{added}");
}

#[test]
fn the_last_release_is_the_one_git_describe_finds() {
    let folder = Folder::new("git-releases");
    let (repo, _) = start(&folder);
    let commit = |name: &str| {
        fs::write(repo.0.join("a.txt"), name).unwrap();
        git(&repo, &["commit", "-qam", name]);
    };
    let tag = |name: &str| git(&repo, &["update-ref", &format!("refs/gaia/tags/{name}"), "HEAD"]);
    let same = |name: &str| git(&repo, &["tag", name]);
    assert_eq!(repo.releases("HEAD").unwrap(), []);
    for name in ["v0.9.0", "v0.10.0", "app@1.0.0"] {
        commit(name);
        tag(name);
        same(name);
    }
    git(&repo, &["checkout", "-qb", "other"]);
    commit("app@2.0.0");
    tag("app@2.0.0"); // not in the history of the base
    git(&repo, &["checkout", "-q", "-"]);
    commit("now");

    let releases = repo.releases("HEAD").unwrap();
    let names: Vec<&str> = releases.iter().map(|r| r.tag.as_str()).collect();
    assert_eq!(names, ["v0.10.0", "app@1.0.0"], "the nearest at the end");
    for (family, name) in [("*", "app@1.0.0"), ("v*", "v0.10.0")] {
        let found = git(&repo, &["describe", "--tags", "--abbrev=0", &format!("--match={family}")]);
        assert_eq!(found.trim(), name);
    }
    assert!(repo.pack(&releases).unwrap().starts_with(b"PACK"));
}

#[test]
fn what_changes_the_same_references_of_a_clone_waits_for_the_one_that_is_at_it() {
    let folder = Folder::new("git-alone");
    let (repo, base) = start(&folder);
    let other = File::create(repo.0.join(".git/gaia-lock")).unwrap();
    let path = folder.0.join("w");
    let all: [&(dyn Fn() + Sync); 2] =
        [&|| drop(repo.worktree(&path, "task", &base).unwrap()), &|| repo.remove_worktree(&path, "task").unwrap()];
    for (i, work) in all.into_iter().enumerate() {
        other.lock().unwrap();
        std::thread::scope(|s| {
            let working = s.spawn(work);
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert!(!working.is_finished(), "{i}");
            other.unlock().unwrap();
            working.join().unwrap();
        });
        assert_eq!(path.exists(), i == 0, "{i}");
    }
}

#[test]
fn a_clone_that_is_not_let_go_of_is_waited_for_once_and_does_not_change_the_wait_for_another() {
    // In a process of its own, with a short wait: the others here have the normal one.
    if std::env::var_os("GAIA_CLONE_MS").is_none() {
        let mut own = Command::new(std::env::current_exe().unwrap());
        own.args([
            "--exact",
            "a_clone_that_is_not_let_go_of_is_waited_for_once_and_does_not_change_the_wait_for_another",
        ]);
        let o = own.env("GAIA_CLONE_MS", "2000").output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
        return;
    }
    let folders = [Folder::new("git-stuck"), Folder::new("git-other")];
    let repos = folders.each_ref().map(|f| start(f).0);
    let locks = repos.each_ref().map(|r| File::create(r.0.join(".git/gaia-lock")).unwrap());
    locks.iter().for_each(|l| l.lock().unwrap());
    let time = |repo: &Repo| {
        let start = std::time::Instant::now();
        let done = repo.remove_worktree(&repo.0.join("none"), "none").is_ok();
        (done, start.elapsed().as_millis())
    };
    let (first, again) = (time(&repos[0]), time(&repos[0]));
    assert!(!first.0 && first.1 >= 2000 && !again.0 && again.1 < 1500, "{first:?} {again:?}");
    std::thread::scope(|s| {
        let other = s.spawn(|| time(&repos[1]));
        std::thread::sleep(std::time::Duration::from_millis(300));
        locks[1].unlock().unwrap();
        assert!(other.join().unwrap().0, "the other clone is still waited for");
    });
    // Once it is seen free, it is waited for again.
    locks[0].unlock().unwrap();
    assert!(time(&repos[0]).0);
    locks[0].lock().unwrap();
    let after = time(&repos[0]);
    assert!(!after.0 && after.1 >= 2000, "{after:?}");
}

#[test]
fn settings_and_hooks_stay_out_of_what_goes_to_a_sandbox_and_nothing_else_does() {
    use std::os::unix::ffi::OsStrExt;
    let folder = Folder::new("git-settings");
    let (repo, plain) = start(&folder);
    assert_eq!(repo.archive(&plain).unwrap(), repo.whole_archive(&plain).unwrap(), "nothing to leave out");
    let odd = std::ffi::OsStr::from_bytes(b".claude/hooks/\xff.sh");
    let out =
        [".claude/settings.json", ".claude/hooks/in/a.sh", "b/c/.claude/settings.local.json", "b/.claude/hooks/a"];
    let stay = [".claude/skills/a.md", "CLAUDE.md", "b/.claude/CLAUDE.md", "b/settings.json", "hooks/a.sh"];
    for file in out.iter().chain(&stay) {
        fs::create_dir_all(repo.0.join(file).parent().unwrap()).unwrap();
        fs::write(repo.0.join(file), "x\n").unwrap();
    }
    // A Mac refuses this name.
    let _ = fs::write(repo.0.join(odd), "x\n");
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "settings"]);
    git(&repo, &["update-ref", "refs/gaia/tags/v1.0.0", "HEAD"]);

    let release = repo.releases("HEAD").unwrap().remove(0);
    assert!(repo.pack(std::slice::from_ref(&release)).unwrap().starts_with(b"PACK"));
    let released = git(&repo, &["ls-tree", "-r", "--name-only", &release.tree]);
    let tar = folder.0.join("a.tar");
    fs::write(&tar, repo.archive("HEAD").unwrap()).unwrap();
    let copied = run(Command::new("tar").arg("-tf").arg(&tar), "");
    let copied = String::from_utf8(copied.stdout).unwrap();
    let copied: Vec<_> = copied.lines().filter(|l| !l.ends_with('/')).collect();
    let mut expected = [&["a.txt"][..], &stay].concat();
    expected.sort_unstable();
    for mut found in [released.lines().collect::<Vec<_>>(), copied] {
        found.sort_unstable();
        assert_eq!(found, expected);
    }
    assert_eq!(git(&repo, &["status", "--porcelain"]), "", "the index of the person stays as it was");

    let new = |path: &str| {
        format!("diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1 @@\n+x\n")
    };
    let unseen = |diff: &str| repo.unseen("HEAD", diff.as_bytes()).unwrap();
    assert_eq!(unseen(&(new("new.txt") + &new(out[0]))), [out[0]]);
    assert_eq!(unseen(&new("b/.claude/hooks")), [out[3]], "in the place of the folder");
    assert!(unseen(&(new("b/.claude/settings.json") + &new(".claude/hooks/b"))).is_empty(), "the project has none");

    let moved = |how: &str, from: &str, to: &str| {
        format!("diff --git a/{from} b/{to}\nsimilarity index 100%\n{how} from {from}\n{how} to {to}\n")
    };
    assert_eq!(unseen(&moved("rename", out[0], "new.json")), [out[0]], "the old name of a renamed file");
    assert_eq!(unseen(&moved("rename", out[0], out[3])), [out[0], out[3]], "both names");
    assert!(unseen(&moved("rename", "a.txt", "b.txt")).is_empty(), "another file");
    assert!(unseen(&moved("copy", out[0], "new.json")).is_empty(), "a copy leaves the file as it is");
}

#[test]
fn a_renamed_hook_with_a_name_that_git_quotes_is_recognized() {
    let folder = Folder::new("git-quoted-hook");
    let (repo, _) = start(&folder);
    let (old, new) = (".claude/hooks/é \"a\".sh", "b.sh");
    fs::create_dir_all(repo.0.join(".claude/hooks")).unwrap();
    fs::write(repo.0.join(old), "one\ntwo\nthree\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "hook"]);
    git(&repo, &["mv", old, new]);
    let diff = git(&repo, &["diff", "--cached", "--binary", "--find-renames"]) + "\n";
    assert!(diff.contains("rename from \""), "{diff}");
    assert_eq!(repo.unseen("HEAD", diff.as_bytes()).unwrap(), [old]);
}
