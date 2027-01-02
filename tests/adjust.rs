//! `gaia correct --apply`: an adjustment in a pull request that is already open.
mod common;
mod world;

use std::fs;
use world::{CONTRACT, ISSUE, PASS, REPORT, World, answer, review, sized};

const BRANCH: &str = "gaia/7-say-hello";
const ADJUST: [&str; 6] = ["correct", "7", "Also say bye", "--why", "it is polite", "--apply"];

/// The request of the last run of the agent that wrote.
fn told(w: &World, file: &str) -> String {
    fs::read_to_string(w.runs(false).pop().unwrap().join(file)).unwrap()
}

fn commits(w: &World) -> String {
    w.git("origin.git", &["log", "--reverse", "--format=%s", &format!("main..{BRANCH}")]).replace('\n', " | ")
}

/// Someone else, in another copy of the project.
fn push_as_someone_else(w: &World, message: &str) {
    if !w.path("other").exists() {
        w.git("", &["clone", "-q", "origin.git", "other"]);
    }
    w.git("other", &["config", "user.name", "Other"]);
    w.git("other", &["config", "user.email", "other@users.noreply.github.com"]);
    w.git("other", &["fetch", "-q"]);
    w.git("other", &["switch", "-qC", "work", &format!("origin/{BRANCH}")]);
    w.write("other/approved.txt", message);
    w.git("other", &["add", "-A"]);
    w.git("other", &["commit", "-qm", message]);
    w.git("other", &["push", "-q", "origin", &format!("HEAD:{BRANCH}")]);
}

/// The first run ends with the pull request open. From then on, the agent says bye.
fn open(name: &str) -> World {
    let w = World::new(name);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    w.agent(&answer(&contract()), &format!("echo bye > bye.txt\n{}", answer(&report())));
    w
}

fn contract() -> String {
    CONTRACT.replace("it says hello", "it says bye").replace(r#"["hello.txt"]"#, r#"["bye.txt"]"#)
}

fn report() -> String {
    REPORT.replace("feat: say hello", "feat: say bye").replace("It says hello now.", "It also says bye.")
}

#[test]
fn an_adjustment_adds_a_commit_after_what_the_pull_request_has_now() {
    let w = open("adjust");
    push_as_someone_else(&w, "test: approve the images");
    w.write("gh/body", "Text the person edited.\n\nCloses #7.\n");
    // Only the same answer in a row counts.
    w.write("gh/mergeable", "CONFLICTING\nCONFLICTING\nUNKNOWN\nCONFLICTING\nMERGEABLE\n");
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute plan execute"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | test: approve the images | feat: say bye");
    let files = w.git("origin.git", &["ls-tree", "--name-only", BRANCH]);
    assert!(files.contains("bye.txt") && files.contains("hello.txt") && files.contains("approved.txt"), "{files}");

    let request = told(&w, "request.md");
    for part in
        ["<adjustment>\nAlso say bye\n\nWhy: it is polite\n", "<earlier_contract>\n# Say hello", "Files that may"]
    {
        assert!(request.contains(part), "{part}\n{request}");
    }
    assert!(told(&w, "instructions.md").contains("# Adjustment"));

    let review = w.runs(true).pop().unwrap();
    let read = |name: &str| fs::read_to_string(review.join(name)).unwrap();
    let blind = read("request.md");
    for part in ["the person asked for what is in <adjustment>", "\nAlso say bye\n", "# Say hello", "+bye"] {
        assert!(blind.contains(part), "{part}\n{blind}");
    }
    assert!(!blind.contains("+hello") && !blind.contains("It also says bye."), "only the adjustment: {blind}");
    assert!(read("request-2.md").contains("## Adjustment: feat: say bye\nIt also says bye."));

    let body = w.read("gh/body");
    assert!(body.starts_with("Text the person edited.\n\nCloses #7.\n\n<!-- adjustment after"), "{body}");
    assert!(body.contains("## Adjustment: feat: say bye\nIt also says bye.\n"), "{body}");
    assert!(!body.contains("polite"), "what the person wrote stays on this computer");
    assert!(w.read("gh/edits").contains("--title feat: say hello"), "the title of the pull request is not changed");
    assert_eq!((w.sandboxes(), w.worktrees()), (0, 1));

    let (_, status) = w.gaia(&["status", "7"]);
    for part in ["State: done", "Correction: Also say bye", "(part 1 of 2)", "(part 2 of 2)", "US$ 2.00"] {
        assert!(status.contains(part), "{part}\n{status}");
    }

    // Another one goes after it, and the merge ends everything.
    w.agent(
        &answer(&contract()),
        &format!("echo again > bye.txt\n{}", answer(&report().replace("bye\"", "it again\""))),
    );
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(0), "{text}");
    assert!(commits(&w).ends_with("feat: say bye | feat: say it again"), "{}", commits(&w));
    assert_eq!(w.read("gh/body").matches("## Adjustment").count(), 2);
    w.write("gh/state", "MERGED");
    w.write("gh/issue.json", &ISSUE.replace("OPEN", "CLOSED"));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.worktrees()), (Some(0), 0), "{text}");
    assert_eq!(merged(&w), (3, 3), "the task and its two adjustments have the same pull request");
}

/// How many tasks have a merge, and how many there are.
fn merged(w: &World) -> (i64, i64) {
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    record.query_row("SELECT count(merge_commit), count(*) FROM tasks", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

#[test]
fn asking_for_an_adjustment_of_a_merged_pull_request_keeps_the_merge() {
    let w = open("adjust-merged");
    w.write("gh/state", "MERGED");
    let (code, text) = w.gaia(&ADJUST);
    assert!(code == Some(3) && text.contains("already merged. Open a new issue"), "{text}");
    assert_eq!(merged(&w), (1, 1));
}

#[test]
fn who_plans_an_adjustment_is_told_the_line_limit_too() {
    let w = open("adjust-lines");
    w.write("config/config.toml", "limits.lines = 49\n");
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute plan execute"), "{text}");
    let runs = w.runs(false);
    let plan = fs::read_to_string(runs[runs.len() - 2].join("instructions.md")).unwrap();
    assert!(plan.contains("# Plan\n") && plan.contains("# Adjustment\n"), "{plan}");
    assert!(plan.contains("at most **49 added and removed lines**, tests and documents included"), "{plan}");
    assert!(plan.contains("For an\n`<adjustment>`, count only what it changes"), "{plan}");
}

#[test]
fn without_apply_a_correction_is_only_recorded() {
    let w = open("adjust-only-record");
    let (code, text) = w.gaia(&ADJUST[..5]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
    assert_eq!(commits(&w), "feat: say hello");
    assert!(w.gaia(&["status", "7"]).1.contains("Correction: Also say bye\n  Reason: it is polite"));
}

#[test]
fn an_adjustment_that_cannot_go_in_stops_before_the_agent_and_says_why() {
    let w = World::new("adjust-refused");
    let refused = |code: i32, why: &str| {
        let (got, text) = w.gaia(&ADJUST);
        assert_eq!(got, Some(code), "{text}");
        assert!(text.contains(why), "{why}\n{text}");
    };
    refused(1, "there is no task for issue #7");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    for (file, value, why) in [
        ("gh/state", "MERGED", "already merged. Open a new issue"),
        ("gh/state", "CLOSED", "is closed"),
        ("gh/mergeable", "CONFLICTING", "has conflicts with `main`. Solve them there first.\nFiles: not known"),
        ("gh/mergeable", "UNKNOWN", "did not say yet"),
        ("gh/mergeable", "UNKNOWN\nUNKNOWN\nUNKNOWN\nUNKNOWN\nCONFLICTING\n", "Files: not known"),
    ] {
        w.write(file, value);
        refused(3, why);
        fs::remove_file(w.path(file)).unwrap();
    }
    w.write("gh/mergeable", "CONFLICTING");
    w.write("repo/hello.txt", "good morning\n");
    w.commit("feat: say good morning");
    refused(3, "has conflicts with `main`. Solve them there first.\nFiles: hello.txt\nThen ask again");
    fs::remove_file(w.path("gh/mergeable")).unwrap();
    w.write("gh/issue.json", &ISSUE.replace("in hello.txt.", "in another file."));
    refused(3, "changed since this work started");
    w.write("gh/issue.json", ISSUE);
    let worktree = "state/worktrees/o-r-7";
    w.write(&format!("{worktree}/hello.txt"), "mine\n");
    refused(3, "changes that gaia did not make");
    assert_eq!(w.read(&format!("{worktree}/hello.txt")), "mine\n");
    assert_eq!((w.log().as_str(), commits(&w).as_str()), ("plan execute", "feat: say hello"));
    // Nothing of this is left in the record: the task is the same one, still done.
    assert_eq!(w.gaia(&["status"]).1.matches("#7 ").count(), 1);
    // What the person did there and sent is not lost, so it does not stop anything.
    w.git(worktree, &["commit", "-qam", "fix: mine"]);
    w.git(worktree, &["push", "-q", "origin", &format!("HEAD:{BRANCH}")]);
    w.agent(
        &answer(&contract()),
        &format!("grep -q mine hello.txt && echo hello > hello.txt; echo bye > bye.txt\n{}", {
            answer(&report().replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"hello.txt","reason":"back"}]"#))
        }),
    );
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(commits(&w), "feat: say hello | fix: mine | feat: say bye");
}

#[test]
fn a_commit_that_arrives_during_the_adjustment_is_never_replaced() {
    let w = open("adjust-race");
    // A copy of the project ready to send, which the agent sets off while it works.
    push_as_someone_else(&w, "test: first");
    w.write("other/late.txt", "late");
    w.git("other", &["add", "-A"]);
    w.git("other", &["commit", "-qm", "test: late"]);
    let push = format!("git -C \"$W/other\" push -q origin HEAD:{BRANCH}");
    w.agent(&answer(&contract()), &format!("{push}; echo bye > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("changed while the adjustment was being made, so nothing was sent"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | test: first | test: late");
    assert!(!w.read("gh/body").contains("Adjustment"));

    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(0), "asked again, it starts from the new commit: {text}");
    assert_eq!(commits(&w), "feat: say hello | test: first | test: late | feat: say bye");
}

#[test]
fn a_commit_that_arrives_right_before_the_push_is_not_replaced_either() {
    let w = open("adjust-push");
    push_as_someone_else(&w, "test: first");
    w.git("other", &["commit", "-q", "--allow-empty", "-m", "test: late"]);
    // Someone else sends it after gaia looked at the branch, when it is already about to push.
    let git = "PATH=${PATH#*:}\nW=$(dirname \"$0\")/..\ncase \" $* \" in *\" push \"*)\n";
    let late = format!("git -C \"$W/other\" push -q origin HEAD:{BRANCH}");
    // An editor may fetch by itself. Then a lease on what this clone saw last would let the push replace that commit.
    let seen = format!("git -C \"$W/repo\" fetch -q origin +refs/heads/{BRANCH}:refs/remotes/origin/{BRANCH}");
    w.program("git", &format!("{git}{late}; {seen};; esac\nexec git \"$@\""));
    let (code, text) = w.gaia(&ADJUST);
    assert!(code == Some(1) && text.contains("rejected"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | test: first | test: late");
    // The server refused it, so it is known that it is not there.
    fs::remove_file(w.path("bin/git")).unwrap();
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains("so nothing was sent. Ask for it again"), "{text}");
}

#[test]
fn what_never_got_to_the_pull_request_is_not_an_earlier_contract() {
    let w = open("adjust-unsent");
    push_as_someone_else(&w, "test: first");
    w.git("other", &["commit", "-q", "--allow-empty", "-m", "test: late"]);
    let push = format!("git -C \"$W/other\" push -q origin HEAD:{BRANCH}");
    let lost = contract().replace("# Say hello", "# Never sent");
    w.agent(&answer(&lost), &format!("{push}; echo bye > bye.txt\n{}", answer(&report())));
    assert_eq!(w.gaia(&ADJUST).0, Some(3));
    let sent = contract().replace("# Say hello", "# Sent");
    w.agent(&answer(&sent), &format!("echo bye > bye.txt\n{}", answer(&report())));
    assert_eq!(w.gaia(&ADJUST).0, Some(0));
    w.agent(&answer(&contract()), &format!("echo again > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(0), "{text}");
    let request = told(&w, "request.md");
    let earlier = request.split("<earlier_contract>").nth(1).unwrap().split("</earlier_contract>").next().unwrap();
    assert!(earlier.contains("# Say hello") && earlier.contains("# Sent") && !earlier.contains("# Never"), "{earlier}");
}

/// Someone else writes the branch again: these Git commands run in their copy, and the result replaces what was there.
fn rewrite(w: &World, commands: &[&[&str]]) {
    push_as_someone_else(w, "test: theirs");
    for command in commands {
        w.git("other", command);
    }
    w.git("other", &["push", "-qf", "origin", &format!("HEAD:{BRANCH}")]);
}

/// The branch on top of a newer commit, which changes the files of every commit after it.
const REBASE: [&[&str]; 5] = [
    &["switch", "-qC", "newer", "origin/main"],
    &["rm", "-q", "README.md"],
    &["commit", "-qm", "chore: newer"],
    &["switch", "-q", "work"],
    &["rebase", "-q", "--onto", "newer", "origin/main"],
];

#[test]
fn the_contract_of_an_adjustment_that_left_the_branch_is_not_passed_on() {
    let squash: [&[&str]; 2] = [&["reset", "-q", "--soft", "origin/main"], &["commit", "-qm", "feat: all of it"]];
    let drop: [&[&str]; 1] = [&["reset", "-q", "--hard", "HEAD~2"]];
    // As when a conflict is settled during a rebase: what the commit changes is not the same anymore.
    let settled = [&REBASE[..], &[&["reset", "-q", "--hard", "HEAD~1"], &["rm", "-q", "docs/adr/README.md"]]].concat();
    let settled = [&settled[..], &[&["commit", "-q", "--amend", "--no-edit"]]].concat();
    let drop_last: [&[&str]; 1] = [&["reset", "-q", "--hard", "HEAD~1"]];
    let squash = [&drop_last[..], &squash].concat();
    for (name, commands, there) in [
        ("adjust-taken-out", &drop[..], false),
        ("adjust-rebased", &REBASE[..], true),
        ("adjust-settled", &settled[..], true),
        ("adjust-squashed", &squash[..], true),
    ] {
        let w = open(name);
        let taken = contract().replace("# Say hello", "# Say bye");
        w.agent(&answer(&taken), &format!("echo bye > bye.txt\n{}", answer(&report())));
        assert_eq!(w.gaia(&ADJUST).0, Some(0), "{name}");
        rewrite(&w, commands);
        w.agent(&answer(&contract()), &format!("echo again > bye.txt\n{}", answer(&report())));
        let (code, text) = w.gaia(&ADJUST);
        assert_eq!(code, Some(0), "{name}: {text}");
        let request = told(&w, "request.md");
        let earlier = request.split("<earlier_contract>").nth(1).unwrap().split("</earlier_contract>").next().unwrap();
        assert!(earlier.contains("# Say hello"), "{name}: {earlier}");
        assert_eq!(earlier.contains("# Say bye"), there, "{name}: {earlier}");
    }
}

/// From now on, each push gets to the server and then seems to fail.
fn push_seems_to_fail(w: &World) {
    w.program("git", "PATH=${PATH#*:}\ngit \"$@\" || exit\ncase \" $* \" in *\" push \"*) exit 1;; esac");
}

#[test]
fn a_push_that_seemed_to_fail_before_the_branch_was_rebased_is_not_said_to_be_missing() {
    let w = open("adjust-seemed-rebased");
    push_seems_to_fail(&w);
    let sent = contract().replace("# Say hello", "# Say bye");
    w.agent(&answer(&sent), &format!("echo bye > bye.txt\n{}", answer(&report())));
    assert_eq!(w.gaia(&ADJUST).0, Some(1));
    fs::remove_file(w.path("bin/git")).unwrap();
    rewrite(&w, &REBASE);
    let before = commits(&w);
    for _ in 0..2 {
        let (code, text) = w.gaia(&["run", "7"]);
        assert!(code == Some(3) && text.contains("may have been sent, and may not be there anymore"), "{text}");
        assert!(text.contains("Look at it before") && !text.contains("nothing was sent"), "{text}");
        assert_eq!(commits(&w), before);
    }
    // It is there, so the next one is told about it.
    w.agent(&answer(&contract()), &format!("echo again > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(0), "{text}");
    assert!(told(&w, "request.md").contains("# Say bye"));

    // The same before there is a pull request.
    let w = World::new("adjust-seemed-first");
    push_seems_to_fail(&w);
    assert_eq!(w.gaia(&["run", "7"]).0, Some(1));
    fs::remove_file(w.path("bin/git")).unwrap();
    rewrite(&w, &REBASE);
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains("may have sent the change before them. It may not be there"), "{text}");
    assert!(!text.contains("was not sent"), "{text}");
}

#[test]
fn a_branch_rewritten_during_the_work_may_not_have_what_was_there_before() {
    const GONE: &str = "The branch was rewritten, and may not have the earlier work anymore. Look at it";
    // During an adjustment.
    let w = open("adjust-rewritten");
    w.write("gh/no-edit", "");
    push_as_someone_else(&w, "test: theirs");
    w.git("other", &["commit", "-q", "--amend", "-m", "test: another"]);
    let push = format!("git -C \"$W/other\" push -qf origin HEAD:{BRANCH}");
    w.agent(&answer(&contract()), &format!("{push}; echo bye > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert!(code == Some(3) && text.contains("so nothing was sent") && text.contains(GONE), "{text}");
    assert_eq!(commits(&w), "feat: say hello | test: another");

    // With a correction that could not be sent, when publishing.
    let w = overtaken("adjust-rewritten-fix", "OPEN");
    assert!(!w.gaia(&["status", "7"]).1.contains("was rewritten"));
    rewrite(&w, &[&["reset", "-q", "--hard", "origin/main"], &["commit", "-q", "--allow-empty", "-m", "fix: only"]]);
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains(NOT_SENT) && text.contains(GONE), "{text}");
    assert_eq!(commits(&w), "fix: only");

    // And with one that was cut in its review, when CI is looked at again.
    let w = corrected("adjust-rewritten-cut", "touch \"$W/writing\"; sleep 60");
    w.kill_while_writing(&["run", "7"]);
    push_as_someone_else(&w, "fix: theirs");
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains(CORRECT) && !text.contains("was rewritten"), "{text}");
    rewrite(&w, &[&["reset", "-q", "--hard", "origin/main"], &["commit", "-q", "--allow-empty", "-m", "fix: only"]]);
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains(CORRECT) && text.contains(GONE), "{text}");
    assert_eq!(commits(&w), "fix: only");
}

#[test]
fn a_later_commit_does_not_hide_that_the_adjustment_was_sent() {
    // Only the text was missing.
    let w = open("adjust-late");
    w.write("gh/no-edit", "");
    assert_eq!(w.gaia(&ADJUST).0, Some(1));
    push_as_someone_else(&w, "test: later");
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains("Its commit is there, and only the text about it is missing"), "{text}");
    assert!(!text.contains("nothing was sent"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | feat: say bye | test: later");

    // The correction after CI was still to go.
    let w = open("adjust-late-ci");
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    let late = format!(
        "git clone -q -b {BRANCH} \"$W/origin.git\" \"$W/late\"; git -C \"$W/late\" -c user.name=A -c user.email=a@b commit \
         -q --allow-empty -m 'test: later'; git -C \"$W/late\" push -q origin HEAD"
    );
    let write = format!("if [ -e bye.txt ]; then {late}; echo fixed > bye.txt; else echo bye > bye.txt; fi\n");
    w.agent(&answer(&contract()), &(write + &answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert!(
        code == Some(3) && text.contains("Its commit is there, and only a later correction was not sent"),
        "{text}"
    );
    assert_eq!(commits(&w), "feat: say hello | feat: say bye | test: later");
}

#[test]
fn a_push_that_only_seemed_to_fail_counts_as_sent() {
    let w = open("adjust-seemed");
    let git = "PATH=${PATH#*:}\ngit \"$@\" || exit\ncase \" $* \" in *\" push \"*) exit 1;; esac";
    w.program("git", git);
    w.agent(
        &answer(&contract().replace("# Say hello", "# Sent")),
        &format!("echo bye > bye.txt\n{}", answer(&report())),
    );
    assert_eq!(w.gaia(&ADJUST).0, Some(1));
    fs::remove_file(w.path("bin/git")).unwrap();
    push_as_someone_else(&w, "test: later");
    let (_, text) = w.gaia(&["run", "7"]);
    assert!(text.contains("Its commit is there, and only the text about it is missing"), "{text}");
    w.agent(&answer(&contract()), &format!("echo again > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(0), "{text}");
    assert!(told(&w, "request.md").contains("# Sent"));
}

#[test]
fn an_adjustment_that_someone_took_out_is_not_said_to_be_there() {
    let w = open("adjust-out");
    w.write("gh/no-edit", "");
    assert_eq!(w.gaia(&ADJUST).0, Some(1));
    w.git("repo", &["push", "-q", "--force", "origin", &format!("origin/{BRANCH}~1:refs/heads/{BRANCH}")]);
    push_as_someone_else(&w, "test: rewritten");
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains("may not have its commit anymore. Look at it"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | test: rewritten");
}

#[test]
fn a_failed_ci_gets_one_more_commit_instead_of_replacing_the_first() {
    let w = open("adjust-ci");
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    w.write("gh/checks-next", PASS);
    let write = format!("[ -e bye.txt ] && echo fixed > fix.txt; echo bye > bye.txt\n{}", {
        answer(&report().replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"fix.txt","reason":"CI"}]"#))
    });
    w.agent(&answer(&contract()), &write);
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute plan execute execute"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | feat: say bye | feat: say bye");
    assert_eq!(w.git("origin.git", &["show", &format!("{BRANCH}:fix.txt")]), "fixed");
    assert_eq!(w.read("gh/body").matches("## Adjustment").count(), 1, "the section is replaced, not repeated");
}

#[test]
fn the_pull_request_cannot_change_the_rules_of_its_own_adjustment() {
    let w = open("adjust-rules");
    push_as_someone_else(&w, "test: first");
    w.write("other/gaia.toml", "checks = [\"true\"]\n");
    w.git("other", &["commit", "-qam", "chore: skip the checks"]);
    w.git("other", &["push", "-q", "origin", &format!("HEAD:{BRANCH}")]);
    w.agent(
        &answer(&contract()),
        &format!("echo broken > hello.txt; echo bye > bye.txt\n{}", {
            answer(&report().replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"hello.txt","reason":"r"}]"#))
        }),
    );
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(3), "with the pull request open, a limit waits for the person: {text}");
    assert!(text.contains("the check `sh check.sh` failed") && text.contains("3 attempt(s) were not enough"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | test: first | chore: skip the checks");
}

#[test]
fn a_question_about_the_adjustment_waits_and_gaia_run_continues_it() {
    let w = open("adjust-question");
    let asks = contract()
        .replace(r#""questions":[]"#, r#""questions":[{"question":"In which language?","recommendation":"R"}]"#);
    let recorded = contract().replace(r#""docs":[]"#, r#""docs":["docs/adr/0001-bye.md"]"#);
    let plan = format!("if [ -e \"$W/answered\" ]; then\n{}else\n{}fi", answer(&recorded), answer(&asks));
    w.agent(&plan, &format!("echo bye > bye.txt; echo '# Bye' > docs/adr/0001-bye.md\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("In which language?"), "{text}");
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("has an open question"), "{text}");
    w.write("answered", "");
    assert_eq!(w.gaia(&["answer", "7", "Portuguese"]).0, Some(0));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(commits(&w), "feat: say hello | feat: say bye");
    assert!(told(&w, "request.md").contains("Answer: Portuguese"));

    // The next one knows it too, with every contract before it.
    w.agent(&answer(&contract()), &format!("echo again > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(0), "{text}");
    let request = told(&w, "request.md");
    assert!(
        request.contains("before the adjustment, so do not ask it again:\n- In which language?\n  Recommendation: R\n  Answer: Portuguese")
    );
    let earlier = request.split("<earlier_contract>").nth(1).unwrap();
    assert_eq!(earlier.matches("# Say hello").count(), 2, "{request}");
}

#[test]
fn a_large_adjustment_asks_and_splitting_it_leaves_the_pull_request_open_to_others() {
    let w = open("adjust-split");
    let before = w.read("gh/body");
    w.agent(&answer(&sized(&contract(), 900)), &format!("echo bye > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute plan"), "{text}");
    assert!(text.contains("the plan estimates 900 changed lines"), "{text}");
    let (code, text) = w.gaia(&["answer", "7", "split"]);
    assert_eq!(code, Some(0), "{text}");
    for part in ["/pull/9", "Ask for one part at a time: gaia correct 7", "Part 2 of 2: Say lo"] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert!(w.gaia(&["status", "7"]).1.contains("State: done"));
    // Running it again neither starts over nor says that the adjustment is ready.
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(0) && text.contains("Part 1 of 2: Say hel") && !text.contains("is ready to review"), "{text}");
    assert_eq!((w.log().as_str(), commits(&w).as_str()), ("plan execute plan", "feat: say hello"));
    assert_eq!((w.read("gh/body"), w.worktrees()), (before, 1), "the pull request is as it was");

    // One part, which is large too, and this time goes on whole.
    assert_eq!(w.gaia(&ADJUST).0, Some(3), "another adjustment is another task, so it asks");
    assert_eq!(w.gaia(&["answer", "7", "whole"]).0, Some(0));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute plan plan execute"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | feat: say bye");
}

#[test]
fn a_failure_after_the_push_does_not_send_the_adjustment_twice() {
    let w = open("adjust-crash");
    w.write("gh/no-edit", "");
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(1), "{text}");
    assert_eq!(commits(&w), "feat: say hello | feat: say bye");
    fs::remove_file(w.path("gh/no-edit")).unwrap();
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute plan execute"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | feat: say bye");
    assert_eq!(w.read("gh/body").matches("## Adjustment").count(), 1);
}

/// The task waits because of a conflict, and someone else settles it in the branch.
fn settled_by_someone_else(name: &str) -> World {
    let w = World::new(name);
    w.write("gh/mergeable", "CONFLICTING");
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains("has conflicts with"), "{text}");
    push_as_someone_else(&w, "chore: settle the conflict");
    fs::remove_file(w.path("gh/mergeable")).unwrap();
    w
}

#[test]
fn a_failed_ci_with_commits_of_someone_else_waits_without_the_agent_and_correct_goes_on_top() {
    let w = settled_by_someone_else("adjust-moved");
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    for _ in 0..2 {
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, w.log().as_str(), w.reviews()), (Some(3), "plan execute", 1), "{text}");
        for part in [
            "CI did not pass (checks)",
            &format!("{BRANCH} has commits that gaia did not make"),
            r#"gaia correct 7 "<what>" --why "<reason>" --apply"#,
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert_eq!(commits(&w), "feat: say hello | chore: settle the conflict");
    }

    w.write("gh/checks", PASS);
    w.agent(&answer(&contract()), &format!("echo bye > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(commits(&w), "feat: say hello | chore: settle the conflict | feat: say bye");
}

#[test]
fn a_ci_that_passes_with_commits_of_someone_else_ends_the_task() {
    let w = settled_by_someone_else("adjust-moved-pass");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
    assert!(text.contains("CI passed") && !text.contains("did not make"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | chore: settle the conflict");
}

#[test]
fn a_correction_that_was_cut_looks_at_ci_again_only_if_someone_else_sent_a_commit() {
    for (name, theirs, bucket, code, log) in [
        ("adjust-cut-fail", true, "fail", 3, "plan execute execute"),
        ("adjust-cut-pass", true, "pass", 0, "plan execute execute"),
        ("adjust-cut-ours", false, "pass", 0, "plan execute execute execute"),
    ] {
        let w = World::new(name);
        w.write("gh/checks", &PASS.replace("pass", "fail"));
        let cut = "if [ -e hello.txt ]; then touch \"$W/writing\"; sleep 60; fi; echo hello > hello.txt";
        w.agent(&answer(CONTRACT), &format!("{cut}\n{}", answer(REPORT)));
        w.kill_while_writing(&["run", "7"]);
        if theirs {
            push_as_someone_else(&w, "fix: theirs");
        }
        w.write("gh/checks", &PASS.replace("pass", bucket));
        let fixed = REPORT.replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"fix.txt","reason":"CI"}]"#);
        w.agent("exit 1", &format!("echo fixed > fix.txt\n{}", answer(&fixed)));
        let (got, text) = w.gaia(&["run", "7"]);
        assert_eq!((got, w.log().as_str()), (Some(code), log), "{name}: {text}");
        assert_eq!(text.contains("gaia correct 7 \"<what>\""), code == 3, "{name}: {text}");
        assert_eq!(commits(&w), if theirs { "feat: say hello | fix: theirs" } else { "feat: say hello" }, "{name}");
        let files = w.git("origin.git", &["ls-tree", "--name-only", BRANCH]);
        assert_eq!(files.contains("fix.txt"), !theirs, "{name}: {files}");
    }
}

const SERIOUS: &str = r#"[{"file":"fix.txt","line":1,"severity":"blocks","problem":"half","case":"Read it","proof":"read","evidence":"cat fix.txt","security":false}]"#;

/// CI fails, and the agent writes `fix.txt` to correct it. The reviewer runs these lines when it sees that file.
fn corrected(name: &str, reviewer: &str) -> World {
    let w = World::new(name);
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    w.reviewer(&format!("if [ -e fix.txt ]; then\n{reviewer}\nfi\n{}", review("[]")));
    let cut = "if [ -e fix.txt ]; then touch \"$W/writing\"; sleep 60; fi";
    let write = "[ ! -e hello.txt ] || echo fixed > fix.txt; echo hello > hello.txt";
    let both = CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","fix.txt"]"#);
    w.agent(&answer(&both), &format!("{cut}\n{write}\n{}", answer(REPORT)));
    w
}

#[test]
fn a_correction_cut_after_it_was_written_looks_at_ci_again_before_any_agent() {
    let in_review = "touch \"$W/writing\"; sleep 60".to_string();
    let in_rework = format!("{}exit", review(SERIOUS));
    for (name, reviewer, log) in [
        ("adjust-cut-review", in_review, "plan execute execute"),
        ("adjust-cut-rework", in_rework, "plan execute execute execute"),
    ] {
        for theirs in [true, false] {
            let w = corrected(&format!("{name}-{theirs}"), &reviewer);
            w.kill_while_writing(&["run", "7"]);
            assert_eq!((w.log().as_str(), w.reviews()), (log, 2), "{name}");
            w.reviewer(&review("[]"));
            w.agent("exit 1", &format!("echo again > fix.txt\n{}", answer(REPORT)));
            if !theirs {
                w.write("gh/checks", PASS);
                let (code, text) = w.gaia(&["run", "7"]);
                assert_eq!((code, w.reviews()), (Some(0), 3), "{name}: {text}");
                assert!(w.git("origin.git", &["ls-tree", "--name-only", BRANCH]).contains("fix.txt"), "{name}");
                continue;
            }
            push_as_someone_else(&w, "fix: theirs");
            for (bucket, want) in [("fail", 3), ("fail", 3), ("pass", 0)] {
                w.write("gh/checks", &PASS.replace("pass", bucket));
                let (code, text) = w.gaia(&["run", "7"]);
                assert_eq!((code, w.log().as_str(), w.reviews()), (Some(want), log, 2), "{name}: {text}");
                assert_eq!(text.contains("gaia correct 7 \"<what>\""), want == 3, "{name}: {text}");
                assert_eq!(commits(&w), "feat: say hello | fix: theirs", "{name}");
            }
        }
    }
}

/// The branch goes back to what gaia sent, without the commit that someone else put on top.
fn take_theirs_out(w: &World) {
    w.git("other", &["push", "-qf", "origin", &format!("HEAD~1:{BRANCH}")]);
    assert_eq!(commits(w), "feat: say hello");
}

#[test]
fn a_finished_correction_goes_on_once_the_commit_of_someone_else_leaves_the_branch() {
    let w = corrected("adjust-resumed", "touch \"$W/writing\"; sleep 60");
    w.kill_while_writing(&["run", "7"]);
    w.reviewer(&review("[]"));
    push_as_someone_else(&w, "fix: theirs");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.reviews()), (Some(3), 2), "{text}");
    take_theirs_out(&w);
    w.write("gh/checks-next", PASS);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
    assert_eq!(w.reviews(), 3, "it was not reviewed yet, so it is before it is sent");
    assert!(w.git("origin.git", &["ls-tree", "--name-only", BRANCH]).contains("fix.txt"));
}

#[test]
fn a_correction_that_did_not_pass_is_not_sent_when_the_commit_of_someone_else_leaves() {
    let w = World::new("adjust-not-resumed");
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    let write = "[ -e hello.txt ] && echo worse > hello.txt || echo hello > hello.txt";
    w.agent(&answer(CONTRACT), &format!("{write}\n{}", answer(REPORT)));
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3));
    push_as_someone_else(&w, "fix: theirs");
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains(CORRECT), "{text}");
    take_theirs_out(&w);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str(), w.reviews()), (Some(3), "plan execute execute", 1), "{text}");
    assert_eq!(w.git("origin.git", &["show", &format!("{BRANCH}:hello.txt")]), "hello");
}

#[test]
fn a_cancelled_check_with_a_commit_of_someone_else_only_waits() {
    let w = settled_by_someone_else("adjust-cancelled");
    w.write("gh/checks", &PASS.replace("pass", "cancel"));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str(), w.reviews()), (Some(3), "plan execute", 1), "{text}");
    assert!(text.contains("CI did not pass (checks): ") && !text.contains("did not make"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | chore: settle the conflict");
}

#[test]
fn after_the_correction_was_sent_a_failed_ci_says_the_same_as_before() {
    let w = corrected("adjust-moved-used", ":");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
    push_as_someone_else(&w, "fix: theirs");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
    assert!(text.contains("CI did not pass (checks): ") && !text.contains("did not make"), "{text}");
}

const NOT_SENT: &str = "has commits that gaia did not make, so the change was not sent";
const SENT: &str = "has commits that gaia did not make, on top of the change, which was already sent";
const CORRECT: &str = r#"gaia correct 7 "<what>" --why "<reason>" --apply"#;

/// CI fails, and while the agent corrects it someone else sends a commit and the pull request gets to this state.
fn overtaken(name: &str, state: &str) -> World {
    let w = World::new(name);
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    w.git("", &["clone", "-q", "origin.git", "other"]);
    let theirs = format!(
        "if [ -e hello.txt ]; then (cd \"$W/other\" && git fetch -q && git switch -qC work origin/{BRANCH} &&
        git -c user.name=Other -c user.email=other@localhost commit -q --allow-empty -m 'fix: theirs' &&
        git push -q origin HEAD:{BRANCH}) >&2 || exit 1; echo {state} > \"$W/gh/state\"; echo fixed > fix.txt; fi"
    );
    let fixed = REPORT.replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"fix.txt","reason":"CI"}]"#);
    w.agent(&answer(CONTRACT), &format!("{theirs}\necho hello > hello.txt\n{}", answer(&fixed)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
    assert!(text.contains(NOT_SENT), "{text}");
    assert_eq!(text.contains(CORRECT), state == "OPEN", "{state}: {text}");
    assert_eq!(commits(&w), "feat: say hello | fix: theirs");
    w
}

#[test]
fn a_correction_overtaken_by_someone_else_says_how_to_go_on_top_of_their_commits() {
    let w = overtaken("adjust-overtaken", "OPEN");
    // CI passing does not end the task: the correction was not sent.
    w.write("gh/checks", PASS);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
    assert!(text.contains(NOT_SENT) && text.contains(CORRECT) && !text.contains("--restart"), "{text}");

    w.agent(&answer(&contract()), &format!("echo bye > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(commits(&w), "feat: say hello | fix: theirs | feat: say bye");
}

#[test]
fn a_correction_overtaken_in_a_pull_request_that_is_over_does_not_suggest_correct() {
    let (restart, cancel) = ("gaia run 7 --restart", "gaia cancel 7");
    let w = overtaken("adjust-overtaken-closed", "CLOSED");
    let (_, status) = w.gaia(&["status", "7"]);
    for part in ["pull/9 was closed without a merge", restart, cancel, "uses more tokens"] {
        assert!(status.contains(part), "{part}\n{status}");
    }

    let w = overtaken("adjust-overtaken-merged", "MERGED");
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("pull/9 was merged. To end the task: gaia run 7"), "{status}");
    assert!(!status.contains(restart) && !status.contains(cancel), "{status}");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
}

#[test]
fn commits_of_someone_else_before_the_pull_request_opens_leave_starting_over_or_giving_up() {
    let w = World::new("adjust-before-open");
    w.git("", &["clone", "-q", "origin.git", "other"]);
    let theirs = format!(
        "(cd \"$W/other\" && git -c user.name=Other -c user.email=other@localhost commit -q --allow-empty -m 'fix: theirs' &&
        git push -q origin HEAD:{BRANCH}) >&2 || exit 1; echo hello > hello.txt"
    );
    w.agent(&answer(CONTRACT), &format!("{theirs}\n{}", answer(REPORT)));
    // Also with a pull request that gaia did not record: `gaia correct` would refuse it.
    for by_hand in [false, true] {
        if by_hand {
            w.write("gh/pr", "");
        }
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, w.log().as_str()), (Some(3), "plan execute"), "{text}");
        for part in [NOT_SENT, "uses more tokens: gaia run 7 --restart\n", "gaia cancel 7"] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert!(!text.contains("gaia correct") && !text.contains("yourself"), "{text}");
    }

    w.agent(&answer(CONTRACT), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7", "--restart"]);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(commits(&w), "fix: theirs", "the new work is on another branch");
    assert!(w.branches().contains(&format!("{BRANCH}-2")), "{}", w.branches());
}

#[test]
fn a_change_sent_before_the_pull_request_step_failed_is_not_said_to_be_missing() {
    let w = World::new("adjust-sent-no-pr");
    w.write("gh/refuse", "");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(1));
    fs::remove_file(w.path("gh/refuse")).unwrap();
    push_as_someone_else(&w, "fix: theirs");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute"), "{text}");
    for part in [SENT, "open the pull request yourself", "gaia run 7 --restart\n", "gaia cancel 7"] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert!(!text.contains("gaia correct") && !text.contains("not sent"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | fix: theirs");

    // Someone else writes the branch again, without the commit of gaia.
    w.git("other", &["switch", "-qC", "work", "origin/main"]);
    w.git("other", &["commit", "-q", "--allow-empty", "-m", "fix: only theirs"]);
    w.git("other", &["push", "-qf", "origin", &format!("HEAD:{BRANCH}")]);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("may not have the change that was sent before them anymore. Look at it first"), "{text}");
    assert!(!text.contains("not sent") && !text.contains("already sent"), "{text}");
    assert_eq!(commits(&w), "fix: only theirs");
}

#[test]
fn a_correction_sent_before_the_pull_request_step_failed_is_not_asked_for_again() {
    let w = corrected("adjust-sent-fix", "touch \"$W/gh/no-edit\"");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(1), "plan execute execute"), "{text}");
    fs::remove_file(w.path("gh/no-edit")).unwrap();
    push_as_someone_else(&w, "fix: theirs");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
    assert!(text.contains(SENT) && text.contains("To have anything else done on top of them"), "{text}");
    assert!(text.contains(CORRECT) && !text.contains("not sent") && !text.contains("--restart"), "{text}");
    assert!(w.git("origin.git", &["ls-tree", "--name-only", BRANCH]).contains("fix.txt"));
}

#[test]
fn an_adjustment_keeps_a_limit_that_the_person_lowered() {
    let bye = format!("echo wrong > hello.txt\n{}", answer(&report()));
    let good = format!("echo bye > bye.txt\n{}", answer(&report()));
    for (limit, value, writes, uses, why) in [
        ("--attempts", "1", &bye, "plan execute", "The pull request stays open"),
        ("--minutes", "0", &good, "", "There is time without the lower --minutes"),
        ("--lines", "0", &good, "plan execute", "the limit is 0"),
    ] {
        let w = open(&format!("adjust-limits{limit}"));
        w.write("log", "");
        w.agent(&answer(&contract()), writes);
        // The task is done, so this only records the limit.
        assert_eq!((w.gaia(&["run", "7", limit, value]).0, w.log().as_str()), (Some(0), ""), "{limit}");
        let (code, text) = w.gaia(&ADJUST);
        assert_eq!((code, w.log().as_str()), (Some(3), uses), "{limit}: {text}");
        assert!(text.contains(why), "{limit}: {text}");
    }
}

#[test]
fn an_adjustment_of_a_task_with_unknown_limits_needs_a_run_first() {
    let w = open("adjust-unknown");
    rusqlite::Connection::open(w.path("state/gaia.db")).unwrap().execute("UPDATE tasks SET limits = NULL", []).unwrap();
    let (code, text) = w.gaia(&ADJUST);
    assert!(code == Some(3) && text.contains("did not record its lower limits"), "{text}");
    assert_eq!((w.gaia(&["run", "7"]).0, w.gaia(&ADJUST).0), (Some(0), Some(0)));
}

/// The person edits the settings in the branch of the pull request.
fn push_settings(w: &World, model: &str) {
    push_as_someone_else(w, "test: first");
    fs::create_dir_all(w.path("other/.claude")).unwrap();
    w.write("other/.claude/settings.json", &format!("{{\"model\":\"{model}\"}}\n"));
    w.git("other", &["add", "-A"]);
    w.git("other", &["commit", "-qm", &format!("chore: {model}")]);
    w.git("other", &["push", "-q", "origin", &format!("HEAD:{BRANCH}")]);
}

/// What to do about settings that the agent may not edit. A change in the issue would open another pull request.
fn assert_edit_in_the_branch(text: &str) {
    let edit = format!("Edit them yourself, in the branch {BRANCH} of https://");
    for part in ["writes over .claude/settings.json, which the project already has", &edit, "gaia correct 7"] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert!(text.contains("leave the issue as it is") && !text.contains("say so in the issue"), "{text}");
}

#[test]
fn a_correction_after_ci_that_writes_over_settings_goes_on_in_the_same_pull_request() {
    let w = World::new("adjust-fix-settings");
    w.write("repo/.claude/settings.json", "{}\n");
    w.commit("chore: settings");
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    let edit = "[ ! -e hello.txt ] || { mkdir -p .claude; echo '{}' > .claude/settings.json; }; echo hello > hello.txt";
    w.agent(&answer(CONTRACT), &format!("{edit}\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
    assert_edit_in_the_branch(&text);

    push_settings(&w, "edited");
    w.write("gh/checks", PASS);
    w.agent(&answer(&contract()), &format!("echo bye > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(commits(&w), "feat: say hello | test: first | chore: edited | feat: say bye");
    assert_eq!(w.branches(), format!("{BRANCH}\nmain"), "no other pull request");
}

#[test]
fn an_adjustment_does_not_write_over_settings_that_the_pull_request_has() {
    let w = open("adjust-settings");
    push_settings(&w, "theirs");
    let before = commits(&w);

    let edit = "[ ! -e .claude ] || exit 1; mkdir .claude; echo '{}' > .claude/settings.json; echo bye > bye.txt";
    w.agent(&answer(&contract()), &format!("{edit}\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!((code, commits(&w)), (Some(3), before.clone()), "{text}");
    assert_edit_in_the_branch(&text);

    // The person does what it says. Without touching them, the adjustment goes in, and they stay.
    w.write("other/.claude/settings.json", "{\"model\":\"edited\"}\n");
    w.git("other", &["commit", "-qam", "chore: edited"]);
    w.git("other", &["push", "-q", "origin", &format!("HEAD:{BRANCH}")]);
    w.agent(&answer(&contract()), &format!("echo bye > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!((code, commits(&w)), (Some(0), format!("{before} | chore: edited | feat: say bye")), "{text}");
    assert!(w.git("origin.git", &["show", &format!("{BRANCH}:.claude/settings.json")]).contains("edited"));
}

#[test]
fn two_wrong_contracts_of_an_adjustment_wait_until_another_one_is_asked_for() {
    let w = open("adjust-wrong-twice");
    w.agent(&answer(&contract().replace(r#""criteria":["it says bye"]"#, r#""criteria":[]"#)), "exit 1");
    for args in [&ADJUST[..], &["run", "7"], &["run", "7"]] {
        let (code, text) = w.gaia(args);
        assert_eq!((code, w.log().as_str()), (Some(3), "plan execute plan plan"), "{text}");
        for part in ["came out wrong twice", "stays open: https://github.com/o/r/pull/9\nTo go on, ask for the adj"] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert!(!text.contains("--restart") && !text.contains("approve it again"), "{text}");
    }
    w.agent(&answer(&contract()), &format!("echo bye > bye.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!((code, commits(&w).as_str()), (Some(0), "feat: say hello | feat: say bye"), "{text}");
}

#[test]
fn an_adjustment_that_makes_the_text_too_long_shows_less_of_the_review_or_waits_before_it_sends() {
    const LONGEST: usize = 65_536;
    let finding = |n| {
        format!(
            r#"{{"file":"bye.txt","line":1,"severity":"fix","problem":"Number {n}.","case":"C","proof":"read","evidence":"E","security":false}}"#
        )
    };
    let all = review(&format!("[{}]", (1..=5).map(finding).collect::<Vec<_>>().join(",")));
    let adjusted = |name: &str, before: &str, reviewer: &str| {
        let w = open(name);
        w.reviewer(reviewer);
        w.write("gh/body", before);
        let (code, text) = w.gaia(&ADJUST);
        (w, code, text)
    };
    let size = |w: &World| w.read("gh/body").chars().count();
    let (w, ..) = adjusted("adjust-size", "a", &review("[]"));
    let added = size(&w) - 1;

    let most = "a".repeat(LONGEST - added);
    let (w, code, text) = adjusted("adjust-size-limit", &most, &review("[]"));
    assert_eq!((code, size(&w)), (Some(0), LONGEST), "{text}");
    assert!(w.read("gh/body").starts_with(&most));

    // What was there stays whole, and the review gives way.
    let before = "a".repeat(LONGEST - added - 300);
    let (w, code, text) = adjusted("adjust-size-less", &before, &all);
    assert_eq!(code, Some(0), "{text}");
    let body = w.read("gh/body");
    let shown = body.matches("- **Finding").count();
    assert!(body.starts_with(&before) && size(&w) <= LONGEST && (1..5).contains(&shown), "{shown}");
    assert!(body.contains(&format!("\n- And {} more.\n", 5 - shown)));

    let over = format!("{most}a");
    let (w, code, text) = adjusted("adjust-size-over", &over, &review("[]"));
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("would have 65537 characters, and GitHub accepts 65536"), "{text}");
    assert!(text.contains("make the text of https://github.com/o/r/pull/9 shorter there"), "{text}");
    assert_eq!((w.read("gh/body") == over, commits(&w).as_str()), (true, "feat: say hello"), "nothing was sent");
    // The person makes room, and it goes on without the agent.
    w.write("gh/body", "Shorter.");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute plan execute"), "{text}");
    assert!(w.read("gh/body").starts_with("Shorter.\n\n<!-- adjustment after"));
    assert_eq!(commits(&w), "feat: say hello | feat: say bye");
}

#[test]
fn an_adjustment_adds_its_protected_files_to_the_top_before_its_commit() {
    let w = World::new("adjust-protected");
    w.write(
        "repo/gaia.toml",
        "checks = [\"sh check.sh\"]\nprotected = [\"scripts/\", \"bye.txt\"]\nask_protected = \"merge\"\n",
    );
    w.commit("chore: ask at the merge");
    let first = CONTRACT.replace("hello.txt", "hello.txt\",\"scripts/a.sh");
    w.agent(
        &answer(&first),
        &format!("echo hello > hello.txt; mkdir -p scripts; echo a > scripts/a.sh\n{}", answer(REPORT)),
    );
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    w.agent(&answer(&contract()), &format!("echo bye > bye.txt\n{}", answer(&report())));

    // Without the mark, nothing would hold the commit at the merge.
    w.write("gh/no-edit", "");
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!((code, commits(&w).as_str()), (Some(1), "feat: say hello"), "{text}");
    fs::remove_file(w.path("gh/no-edit")).unwrap();
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute plan execute"), "{text}");
    assert_eq!(commits(&w), "feat: say hello | feat: say bye");

    let body = w.read("gh/body");
    assert!(body.starts_with("<!-- gaia: protected files -->\n"), "{body}");
    assert!(
        body.contains("\n\n- `scripts/a.sh`\n- `bye.txt`\n<!-- end of protected files -->\n\nIt says hello"),
        "{body}"
    );
    assert_eq!((body.matches("## Protected files").count(), body.matches("## Adjustment").count()), (1, 1), "{body}");
    assert!(!w.read("gh/edits").contains("label"), "gaia never approves");

    // One that touches none of them leaves the mark there.
    let other = |text: String| text.replace("bye.txt", "later.txt");
    w.agent(&answer(&other(contract())), &format!("echo later > later.txt\n{}", answer(&report())));
    let (code, text) = w.gaia(&ADJUST);
    assert_eq!(code, Some(0), "{text}");
    assert!(w.read("gh/body").starts_with(body.split_once("It says").unwrap().0), "{}", w.read("gh/body"));
}
