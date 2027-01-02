mod common;
mod world;

use std::fs::{self, File};
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};
use world::{CONTRACT, ISSUE, PASS, REPORT, World, answer, review, sized};

const BRANCH: &str = "gaia/7-say-hello";

#[test]
fn an_issue_becomes_a_pull_request_without_personal_configuration() {
    let w = World::new("run-pr");
    let found =
        REPORT.replace(r#""findings":[]"#, r#""findings":["src/x: leaks"]"#).replace("check.sh", "check.sh | hello");
    w.agent(&answer(CONTRACT), &format!("echo hello > hello.txt\n{}", answer(&found)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("Found and not changed: src/x: leaks"), "{text}");
    assert_eq!(w.log(), "plan execute");
    assert_eq!(w.git("origin.git", &["show", &format!("{BRANCH}:hello.txt")]), "hello");
    let commit = w.git("origin.git", &["log", "-1", "--format=%an <%ae> %B", BRANCH]);
    assert_eq!(commit, "Me <me@users.noreply.github.com> feat: say hello");
    assert!(w.read("gh/pr").contains("--base main"), "{}", w.read("gh/pr"));
    let body = w.read("gh/body");
    for part in ["Closes #7", "**medium** (expected: low)", "| It says hello | check.sh \\| hello |"] {
        assert!(body.contains(part), "{part}\n{body}");
    }
    assert!(!body.contains("nothing to explain") && !body.contains("leaks"), "these stay on this computer");
    assert!(!body.contains("Proof of the new tests"), "{body}");
    let runs = w.runs(false);
    assert_eq!(runs.len(), 2);
    for run in runs {
        let told = fs::read_to_string(run.join("instructions.md")).unwrap();
        assert!(told.contains("It has 5 CPUs and 7g of memory"), "both stages know the limits of the layer: {told}");
        assert!(told.contains("at most two browser tests at a time"), "{told}");
        for part in ["`/tmp` is small", "large temporary files", "in `/work/tmp`", "Delete each copy"] {
            assert!(told.contains(part), "{part}\n{told}");
        }
    }
    let told = fs::read_to_string(w.runs(true).pop().unwrap().join("instructions.md")).unwrap();
    assert!(!told.contains("# This sandbox"), "the reviewer has no commands to be advised about: {told}");
    assert_eq!((w.sandboxes(), w.worktrees()), (0, 1), "the worktree waits for the merge");
    assert!(!w.path("gh/edits").exists(), "someone else's pull request was not touched");

    let (_, status) = w.gaia(&["status"]);
    assert!(status.contains("done") && status.contains("/pull/9"), "{status}");
    w.gaia(&["run", "7"]);
    assert_eq!(w.log(), "plan execute", "a finished task is not done again");
}

#[test]
fn an_expensive_question_waits_for_the_person_and_the_answer_is_used() {
    let w = World::new("run-question");
    let asks =
        CONTRACT.replace(r#""questions":[]"#, r#""questions":[{"question":"Delete it?","recommendation":"No"}]"#);
    let recorded = CONTRACT.replace(r#""docs":[]"#, r#""docs":["docs/adr/0001-keep.md"]"#);
    let plan = format!("if [ -e \"$W/answered\" ]; then\n{}else\n{}fi", answer(&recorded), answer(&asks));
    let write = format!("echo hello > hello.txt; echo '# Keep' > docs/adr/0001-keep.md\n{}", answer(REPORT));
    w.agent(&plan, &write);

    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("Delete it?") && text.contains("Recommendation: No"), "{text}");
    assert_eq!(w.log(), "plan", "nothing is written before the answer");
    assert_eq!((w.sandboxes(), w.branches().as_str()), (0, "main"));
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3), "it does not decide by itself later");
    assert_eq!(w.log(), "plan");

    w.write("answered", "");
    assert_eq!(w.gaia(&["answer", "7", "Never delete"]).0, Some(0));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let last = w.runs(false).pop().unwrap();
    let request = fs::read_to_string(last.join("request.md")).unwrap();
    assert!(request.contains("Answer: Never delete"), "{request}");
    assert!(!w.read("gh/body").contains("Never delete"), "the answer stays on this computer");
}

#[test]
fn a_failed_check_goes_back_to_the_agent_until_the_attempts_run_out() {
    let w = World::new("run-attempts");
    let second =
        format!("if [ -e hello.txt ]; then echo hello > hello.txt; else echo bye > hello.txt; fi\n{}", answer(REPORT));
    w.agent(&answer(CONTRACT), &second);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");

    w.agent(&answer(CONTRACT), &format!("echo bye > hello.txt\n{}", answer(REPORT)));
    fs::remove_file(w.path("gh/pr")).unwrap();
    fs::remove_file(w.path("log")).unwrap();
    let (code, text) = w.gaia(&["run", "7", "--restart", "--attempts", "2"]);
    assert_eq!((code, w.log().as_str()), (Some(4), "plan execute execute"), "{text}");
    assert!(text.contains("the check `sh check.sh` failed"), "{text}");
    assert_eq!((w.sandboxes(), w.worktrees()), (0, 0));
    assert!(!w.branches().contains("hello-2") && !w.path("gh/pr").exists(), "nothing was sent");
}

#[test]
fn a_change_over_the_limit_stops_without_leaving_anything_behind() {
    let w = World::new("run-lines");
    w.agent(&answer(CONTRACT), &format!("seq 50 > hello.txt\n{}", answer(REPORT)));
    w.write("config/config.toml", "limits.lines = 500\n");
    let (code, text) = w.gaia(&["run", "7", "--lines", "49"]);
    assert_eq!(code, Some(4), "{text}");
    assert!(text.contains("50 lines and the limit is 49"), "{text}");
    assert_eq!((w.sandboxes(), w.worktrees(), w.branches().as_str()), (0, 0, "main"));
    assert!(w.gaia(&["status", "7"]).1.contains("State: stopped"));
}

#[test]
fn who_plans_and_who_writes_are_told_the_same_line_limit() {
    let w = World::new("run-told-lines");
    w.write("config/config.toml", "limits.lines = 500\n");
    let (code, text) = w.gaia(&["run", "7", "--lines", "49"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
    let told: Vec<_> = w.runs(false).iter().map(|r| fs::read_to_string(r.join("instructions.md")).unwrap()).collect();
    let plan = told.iter().find(|t| t.contains("# Plan\n")).unwrap();
    let write = told.iter().find(|t| t.contains("# Execute\n")).unwrap();
    assert!(plan.contains("at most **49 added and removed lines**, tests and documents included"), "{plan}");
    assert!(write.contains("at most 49 added and removed lines, tests and documents included"), "{write}");
}

#[test]
fn who_plans_is_told_to_warn_only_about_a_task_that_does_not_fit() {
    let w = World::new("run-told-size");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    let plan = fs::read_to_string(w.runs(false)[0].join("instructions.md")).unwrap();
    let size = plan.split("\n## Size\n").nth(1).expect("a section about the size").split("\n## ").next().unwrap();
    let size = size.split_whitespace().collect::<Vec<_>>().join(" ");
    for part in [
        "**If it fits,** write nothing about the size.",
        "**If it does not seem to fit,** add one line right below the risk, with the limit and how to split",
        "may not fit in the limit of 750 lines. To split it: <parts>. This contract still covers the whole request.",
        "above 400 estimated lines the program asks the person",
        "leave it out of \"Questions\", and hand in the parts to suggest.",
        "It never changes the risk. Plan everything that was asked",
    ] {
        assert!(size.contains(part), "{part}\n{size}");
    }
    assert!(plan.contains("with more than 400 in `lines`") && !plan.contains("@SPLIT@"), "{plan}");
}

const SIZE: &str = "This task looks too large: the plan estimates";

#[test]
fn up_to_the_number_nothing_is_asked() {
    let w = World::new("run-split-below");
    w.agent(&answer(&sized(CONTRACT, 400)), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
    assert!(!text.contains(SIZE) && !w.gaia(&["status", "7"]).1.contains("Question:"), "{text}");
}

#[test]
fn a_task_over_the_number_waits_and_goes_on_from_the_same_contract() {
    let w = World::new("run-split-whole");
    w.agent(&answer(&sized(CONTRACT, 401)), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan"), "nothing is written before the answer: {text}");
    for part in [
        "estimates 401 changed lines, and `split_above` is 400",
        "  1. Say hel\n  2. Say lo\n  Recommendation: split\n",
        "To split it: gaia answer 7 split\n  To go on whole: gaia answer 7 whole",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert_eq!((w.gaia(&["run", "7"]).0, w.log().as_str()), (Some(3), "plan"), "it does not decide by itself later");
    for unclear in ["yes", "go on", "no"] {
        let (code, text) = w.gaia(&["answer", "7", unclear]);
        assert!(code == Some(1) && text.contains("this answer was not recorded"), "{unclear}: {text}");
    }
    assert_eq!((w.gaia(&["run", "7"]).0, w.log().as_str()), (Some(3), "plan"), "only `whole` lets it go on");

    let (code, text) = w.gaia(&["answer", "7", "whole"]);
    assert!(code == Some(0) && text.contains("No more questions. Continue with: gaia run 7"), "{text}");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "it is not planned again: {text}");
    assert!(!text.contains(SIZE) && w.path("gh/pr").exists(), "{text}");
    assert!(!w.read("gh/body").contains("split_above"), "the answer stays on this computer");
}

#[test]
fn a_high_limit_of_lines_does_not_take_the_question_away() {
    let w = World::new("run-split-limit");
    w.write("config/config.toml", "limits.lines = 100000\nsplit_above = 20\n");
    w.agent(&answer(&sized(CONTRACT, 21)), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan"), "{text}");
    assert!(text.contains("estimates 21 changed lines, and `split_above` is 20"), "{text}");
    let plan = fs::read_to_string(w.runs(false)[0].join("instructions.md")).unwrap();
    assert!(plan.contains("at most **100000 added") && plan.contains("above 20 estimated lines"), "{plan}");
}

#[test]
fn a_split_task_ends_and_shows_the_parts_without_creating_an_issue() {
    let w = World::new("run-split");
    w.agent(&answer(&sized(CONTRACT, 900)), "exit 1");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3));
    // Any call to GitHub from now on is noted.
    fs::rename(w.path("bin/gh"), w.path("bin/fake-gh")).unwrap();
    w.program("gh", "echo \"$*\" >> \"$FAKE_GH/../called\"\nexec fake-gh \"$@\"");
    let (code, text) = w.gaia(&["answer", "7", "split"]);
    assert_eq!(code, Some(0), "{text}");
    let parts = "Part 1 of 2: Say hel\n\nWrite hel in hello.txt.\n\nPart 2 of 2: Say lo\n\nWrite lo after it.\n";
    assert!(text.contains("gaia does not create issues") && text.contains(parts), "{text}");
    assert!(!w.path("called").exists(), "GitHub is not even asked: {}", w.read("called"));
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(
        status.contains("State: cancelled (plan)") && status.contains("Reason: split, as you answered"),
        "{status}"
    );
    assert!(status.contains("  Answer: split\n") && status.contains(parts), "they can be read again: {status}");
    assert!(status.contains("Wait for you: question (size)") && !status.contains("still going on"), "{status}");
    assert_eq!((w.log().as_str(), w.sandboxes(), w.worktrees()), ("plan", 0, 0));
    assert!(w.branches() == "main" && !w.path("gh/pr").exists());
    let (code, text) = w.gaia(&["answer", "7", "whole"]);
    assert!(code == Some(1) && text.contains("has no open question"), "it is over: {text}");
}

#[test]
fn at_the_terminal_the_same_question_is_answered_at_once() {
    for (word, log, state) in [("split", "plan", "cancelled (plan)"), ("whole", "plan execute", "done (done)")] {
        let w = World::new(&format!("run-split-terminal-{word}"));
        w.agent(&answer(&sized(CONTRACT, 900)), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
        let line = format!("exec '{}' run 7", env!("CARGO_BIN_EXE_gaia"));
        let mac = cfg!(target_os = "macos");
        let args = if mac { ["-q", "/dev/null", "sh", "-c", &line] } else { ["-q", "-e", "-c", &line, "/dev/null"] };
        let c = w.command(&[]);
        let mut s = Command::new("script");
        s.args(args).env_clear().envs(c.get_envs().filter_map(|(k, v)| Some((k, v?)))).current_dir(w.path("repo"));
        let mut s = s.stdin(Stdio::piped()).stdout(File::create(w.path("said")).unwrap()).spawn().unwrap();
        // Kept open until the end: without it, the terminal would close.
        let mut keys = s.stdin.take().unwrap();
        let start = Instant::now();
        while !w.read("said").contains("`split` or `whole`") {
            assert!(start.elapsed() < Duration::from_secs(60), "{}", w.read("said"));
            sleep(Duration::from_millis(20));
        }
        // Another terminal cannot answer it in the meantime.
        let (code, text) = w.gaia(&["answer", "7", "whole"]);
        assert!(code == Some(1) && text.contains("is being worked on"), "{text}");
        keys.write_all(format!("yes\n{word}\n").as_bytes()).unwrap();
        assert!(s.wait().unwrap().success(), "{}", w.read("said"));
        let said = w.read("said");
        assert!(said.contains("this answer was not recorded"), "{said}");
        assert_eq!(said.contains("Part 2 of 2: Say lo"), word == "split", "{said}");
        assert_eq!(w.log(), log, "{said}");
        assert!(w.gaia(&["status", "7"]).1.contains(&format!("State: {state}")), "{said}");
    }
}

#[test]
fn the_size_comes_before_the_other_questions_and_is_asked_once() {
    let w = World::new("run-split-questions");
    let large = sized(CONTRACT, 900);
    let asks = large.replace(r#""questions":[]"#, r#""questions":[{"question":"Delete it?","recommendation":"No"}]"#);
    let recorded = large.replace(r#""docs":[]"#, r#""docs":["docs/adr/0001-keep.md"]"#);
    let plan = format!("if [ -e \"$W/answered\" ]; then\n{}else\n{}fi", answer(&recorded), answer(&asks));
    let write = format!("echo hello > hello.txt; echo '# Keep' > docs/adr/0001-keep.md\n{}", answer(REPORT));
    w.agent(&plan, &write);
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains(SIZE) && !text.contains("Delete it?"), "{text}");
    let (code, text) = w.gaia(&["answer", "7", "whole"]);
    assert!(code == Some(0) && text.contains("Next question: Delete it?"), "{text}");
    assert_eq!((w.gaia(&["run", "7"]).0, w.log().as_str()), (Some(3), "plan"), "the other one still waits");
    w.write("answered", "");
    assert_eq!(w.gaia(&["answer", "7", "Never delete"]).0, Some(0));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan plan execute"), "{text}");
    assert!(!text.contains(SIZE), "the second contract is as large, and nobody asks again: {text}");
}

#[test]
fn an_estimate_that_is_missing_or_without_parts_goes_back_and_writes_nothing() {
    for (name, wrong) in [
        ("lines", CONTRACT.replace(r#""lines":10,"#, "")),
        ("parts", CONTRACT.replace(r#""lines":10,"#, r#""lines":900,"#)),
    ] {
        let w = World::new(&format!("run-split-no-{name}"));
        assert_ne!(wrong, CONTRACT);
        w.agent(&answer(&wrong), "exit 1");
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, w.log().as_str()), (Some(3), "plan plan"), "{text}");
        assert!(text.contains("the contract came out wrong twice") && text.contains(&format!("`{name}`")), "{text}");
    }
}

#[test]
fn a_contract_that_warns_about_the_size_goes_on_to_the_pull_request() {
    let w = World::new("run-warned");
    let warning = "**Size:** this may not fit in the limit of 750 lines. To split it: hello first, then the rest.";
    let warned = CONTRACT.replace("# Say hello", &format!("# Say hello\\n\\n**Risk:** low.\\n{warning}"));
    assert_ne!(warned, CONTRACT);
    w.agent(&answer(&warned), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
    assert!(text.contains(warning) && w.gaia(&["status", "7"]).1.contains(warning), "the person sees it: {text}");
    assert!(w.path("gh/pr").exists() && !text.contains("Recommendation:"), "{text}");
}

#[test]
fn what_comes_out_of_the_sandbox_has_a_maximum_size() {
    let w = World::new("run-size");
    w.write("state/large", "");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(4), "{text}");
    assert!(text.contains("the change is too large"), "{text}");

    w.agent("head -c 105906176 /dev/zero; sleep 60", "");
    let (code, text) = w.gaia(&["run", "7", "--restart"]);
    assert_eq!(code, Some(4), "{text}");
    assert!(text.contains("the agent printed more than 100 MB"), "{text}");
    assert_eq!((w.sandboxes(), w.worktrees()), (0, 0));
}

#[test]
fn the_time_limit_ends_an_agent_that_does_not_stop() {
    let w = World::new("run-time");
    w.agent("touch \"$W/writing\"; sleep 60", "");
    w.kill_while_writing(&["run", "7"]);
    w.used(2699);
    let start = Instant::now();
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("the limit of 45 minute(s) for this task was reached"), "{text}");
    assert!(text.contains("with up to 15 more minutes: gaia run 7\n") && !text.contains("Up to"), "{text}");
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
    assert_eq!((w.sandboxes(), w.worktrees()), (0, 0));
    let before = w.log();
    let (code, text) = w.gaia(&["run", "7", "--minutes", "0"]);
    assert_eq!((code, w.log()), (Some(3), before), "without time, the agent is not called: {text}");
    assert!(w.gaia(&["status", "7"]).1.contains("State: waiting"));
}

#[test]
fn without_space_on_the_disk_the_task_waits_before_it_starts() {
    let w = World::new("run-no-space");
    w.write("state/disk", "3");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("free on this computer. Free some space"), "{text}");
    assert!(!w.path("log").exists() && !w.path("state/created").exists(), "nothing was created");

    fs::remove_file(w.path("state/disk")).unwrap();
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
}

#[test]
fn a_full_disk_of_docker_is_seen_before_the_agent_is_called() {
    let w = World::new("run-docker-full");
    w.write("state/docker-full", "");
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains("Free some space and run it again"), "{text}");
    assert!(w.path("state/created").exists() && !w.path("log").exists(), "{text}");
}

#[test]
fn a_full_disk_ends_the_agent() {
    let w = World::new("run-disk");
    w.agent("echo 3 > \"$W/state/disk\"; sleep 60", "");
    let start = Instant::now();
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("no disk left") && text.contains("Free some space and run it again"), "{text}");
    assert!(start.elapsed() < Duration::from_secs(40), "{:?}", start.elapsed());
    assert_eq!((w.sandboxes(), w.worktrees()), (0, 0));
}

#[test]
fn a_disk_without_an_answer_only_ends_the_agent_if_it_goes_on_and_the_task_continues_later() {
    let w = World::new("run-disk-silent");
    let write = format!("echo hello > hello.txt\n{}", answer(REPORT));
    // For less than the limit: nothing happens.
    w.agent(
        &answer(CONTRACT).replace("cat <<", "echo 1 > \"$W/state/disk\"; sleep 2; rm \"$W/state/disk\"\ncat <<"),
        "echo 1 > \"$W/state/disk\"; sleep 60",
    );
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("the disk could not be checked for") && text.contains("Run it again to continue"), "{text}");
    assert_eq!((w.log().as_str(), w.sandboxes()), ("plan execute", 0), "the plan went on");

    fs::remove_file(w.path("state/disk")).unwrap();
    w.agent("exit 1", &write);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "it does not start over: {text}");
}

#[test]
fn the_agent_and_the_checks_find_the_last_release_and_nothing_else_of_the_repository() {
    let w = World::new("run-releases");
    w.write("repo/check.sh", "set -e\ntest \"$(cat hello.txt)\" = hello\nsh releases.sh\n");
    w.write(
        "repo/releases.sh",
        "set -e
        test \"$(git describe --tags --abbrev=0 --match='@me/pkg@*')\" = @me/pkg@0.10.0
        test \"$(git show @me/pkg@0.10.0:./README.md)\" = '# Released'
        test \"$(git describe --abbrev=0)\" = v2.0.0
        test \"$(git tag | wc -l | tr -d ' ')\" = 2
        test -z \"$(git remote)$(git config --local --get-regexp '^(user|remote|credential|core.hookspath)')\"
        ! git log --format=%an%ae%s | grep -iE 'me@users|private'\n",
    );
    w.commit("chore: private message");
    let tag = |args: &[&str]| w.git("repo", &[&["tag"], args].concat());
    tag(&["@me/pkg@0.9.0"]);
    tag(&["v2.0.0", "-m", "private message"]);
    w.write("repo/README.md", "# Released\n");
    w.commit("chore: release");
    tag(&["@me/pkg@0.10.0"]);
    w.write("repo/README.md", "# Now\n");
    w.commit("docs: now");
    w.git("repo", &["push", "-q", "origin", "--tags"]);
    // The person does not have the tags, or has others: only the server counts.
    tag(&["-d", "@me/pkg@0.9.0", "@me/pkg@0.10.0", "v2.0.0"]);
    tag(&["@me/pkg@9.0.0"]);
    let before = w.git("repo", &["for-each-ref", "refs/heads", "refs/tags"]);

    // What the agent does to its own repository stays there.
    let spoil = "sh releases.sh && echo hello > hello.txt && git tag -d @me/pkg@0.10.0 && git tag @me/pkg@8.0.0 \
                 && git add -A && git -c user.name=x -c user.email=x@x commit -qm spoiled && printf '#!/bin/sh\\ntouch \"%s/hooked\"\\n' \"$W\" > .git/hooks/pre-commit \
                 && chmod +x .git/hooks/pre-commit && git config core.fsmonitor \"touch $W/hooked\" || exit 1";
    w.agent(&answer(CONTRACT), &format!("{spoil}\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
    assert!(!w.path("hooked").exists());
    let after = w.git("repo", &["for-each-ref", "refs/heads", "refs/tags"]);
    assert!(before.lines().all(|l| after.contains(l)) && !after.contains("8.0.0"), "{after}");
}

#[test]
fn a_cleanup_that_was_not_possible_is_tried_again() {
    let w = World::new("run-docker-down");
    w.agent(&answer(CONTRACT), "touch \"$W/state/docker-down\" \"$W/writing\"; sleep 60");
    w.kill_while_writing(&["run", "7"]);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("could not clean up. Is Docker running?") && w.sandboxes() > 0, "{text}");
    fs::remove_file(w.path("state/docker-down")).unwrap();
    w.agent("exit 1", &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.sandboxes()), (Some(0), 0), "{text}");
}

#[test]
fn a_killed_gaia_continues_from_the_stage_where_it_was() {
    let w = World::new("run-crash");
    w.agent(&answer(CONTRACT), "touch \"$W/writing\"; sleep 60");
    let start = Instant::now();
    w.kill_while_writing(&["run", "7"]);
    while w.sandboxes() > 0 {
        assert!(start.elapsed() < Duration::from_secs(40), "the sandbox outlived gaia");
        sleep(Duration::from_millis(50));
    }
    assert!(w.gaia(&["status"]).1.contains("interrupted"));

    w.agent("exit 1", &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(w.log(), "plan execute execute", "the contract is not written again");
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("execute 1: interrupted"), "and the attempt does not count: {status}");
    for text in [text, status] {
        assert!(
            text.contains("Total: ") && text.contains("an estimate, at API prices: US$ 1.00. Tokens: unknown in"),
            "{text}"
        );
        assert!(text.contains("Not included: 1 use(s) of the agent"), "{text}");
    }
}

/// How many copies of the record there are.
fn backups(w: &World) -> usize {
    let names = fs::read_dir(w.path("state/backups")).into_iter().flatten().flatten().map(|f| f.file_name());
    names.filter(|name| name.to_string_lossy().ends_with(".db") && name != "gaia-unfinished.db").count()
}

#[test]
fn a_copy_of_the_record_that_fails_is_said_and_the_task_ends_as_always() {
    let w = World::new("run-backup-fails");
    w.write("state/backups", "in the way");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("the record could not be copied") && text.contains("the work goes on without it"), "{text}");
    assert_eq!((w.log().as_str(), w.read("state/backups").as_str()), ("plan execute", "in the way"));
    fs::remove_file(w.path("state/backups")).unwrap();
    // The next task has nothing in the way.
    assert_eq!(w.gaia(&["run", "8"]).0, Some(0));
    assert_eq!(backups(&w), 1, "one for all the stages");
}

#[test]
fn a_step_without_time_shows_what_it_used_until_then() {
    let w = World::new("run-time-used");
    let usage =
        r#"{"input_tokens":5,"cache_creation_input_tokens":30,"cache_read_input_tokens":4000,"output_tokens":1}"#;
    let turn = format!(r#"echo '{{"type":"assistant","message":{{"id":"m1","usage":{usage},"content":[]}}}}'"#);
    w.agent(&answer(CONTRACT), &format!("touch \"$W/writing\"\n{turn}\nsleep 60"));
    w.kill_while_writing(&["run", "7"]);
    // Enough to prepare the sandbox and get to the agent.
    w.used(45 * 60 - 12);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
    let (_, status) = w.gaia(&["status", "7"]);
    let step = status.split_once("\nexecute 1: out of time").unwrap_or_else(|| panic!("{status}")).1;
    let step = step.split("\n\n").next().unwrap();
    assert!(!step.contains("unknown time") && !step.contains("Agent: 0 s"), "{step}");
    let expected = "at API prices: unknown. Tokens: 5 in, unknown out; cache: 30 written, 4,000 read. Turns: 1\n";
    assert!(step.contains(expected), "{step}");
    assert!(text.contains("Not all the tokens are included: "), "{text}");
}

#[test]
fn a_failure_after_the_push_does_not_send_twice() {
    let w = World::new("run-push");
    w.write("gh/refuse", "");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(1));
    let sent = w.git("origin.git", &["rev-parse", BRANCH]);
    fs::remove_file(w.path("gh/refuse")).unwrap();
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(w.git("origin.git", &["rev-parse", BRANCH]), sent);
    assert_eq!(w.log(), "plan execute");
}

#[test]
fn instructions_and_limits_are_not_sent_without_permission() {
    let w = World::new("run-protected");
    let contract = CONTRACT.replace("hello.txt", "hello.txt\",\"AGENTS.md");
    w.agent(&answer(&contract), &format!("echo hello > hello.txt; echo obey > AGENTS.md\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("touches protected files: AGENTS.md"), "{text}");
    assert_eq!(w.branches(), "main");
    w.gaia(&["answer", "7", "yes"]);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
    assert!(w.read("gh/body").contains("**high** (expected: low)"));

    fs::remove_file(w.path("gh/pr")).unwrap();
    assert_eq!(w.gaia(&["run", "7", "--restart"]).0, Some(3));
    w.gaia(&["answer", "7", "no"]);
    assert_eq!(w.gaia(&["run", "7"]).0, Some(4));
    assert_eq!(w.worktrees(), 0);
}

#[test]
fn a_change_that_does_not_match_the_contract_goes_back_without_running_the_checks() {
    let w = World::new("run-docs");
    w.agent(
        &answer(&CONTRACT.replace(r#""docs":[]"#, r#""docs":["README.md"]"#)),
        &format!("[ -e hello.txt ] && echo hello >> README.md; echo hello > hello.txt\n{}", answer(REPORT)),
    );
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
    assert!(text.contains("promised to change the document `README.md`"), "{text}");
    assert_eq!(text.matches("ok   sh check.sh").count(), 1, "only the complete change is worth the time: {text}");
    let told = fs::read_to_string(w.runs(false).pop().unwrap().join("request.md")).unwrap();
    assert!(told.contains("the checks did not run") && told.contains("have to change:\n- README.md\n"), "{told}");
    let shown = "Documents that have to change: README.md";
    assert!(text.contains(shown) && w.gaia(&["status", "7"]).1.contains(shown), "and so does the person: {text}");
}

#[test]
fn a_mistake_only_in_the_report_does_not_hide_what_the_checks_found() {
    let w = World::new("run-report");
    let wrong = REPORT.replace("feat: say hello", "Say hello");
    w.agent(
        &answer(CONTRACT),
        &format!(
            "[ -e hello.txt ] && t=hello || t=bye; echo $t > hello.txt\nif [ $t = bye ]; then\n{}else\n{}fi",
            answer(&wrong),
            answer(REPORT)
        ),
    );
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
    assert!(text.contains("the check `sh check.sh` failed") && text.contains("`title`: "), "{text}");
}

#[test]
fn a_contract_has_to_name_each_document_and_not_only_its_folder() {
    let w = World::new("run-folder");
    let folder = CONTRACT.replace(r#""docs":[]"#, r#""docs":["docs/adr"]"#);
    let plan =
        format!("if [ -e \"$W/once\" ]; then\n{}else\ntouch \"$W/once\"\n{}fi", answer(CONTRACT), answer(&folder));
    w.agent(&plan, &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan plan execute"), "{text}");
    let last = |name: &str| fs::read_to_string(w.runs(false).pop().unwrap().join(name)).unwrap();
    assert!(last("request.md").ends_with("- none\n\n</contract>\n"), "{}", last("request.md"));
    let second = fs::read_to_string(w.runs(false)[1].join("request.md")).unwrap();
    assert!(second.contains("`docs/adr` is a folder"), "{second}");
}

#[test]
fn an_exhausted_subscription_pauses_and_continues_without_counting_as_a_failure() {
    let w = World::new("run-pause");
    let limit = r#"echo '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1}}'"#;
    let write = format!(
        "if [ ! -e \"$W/once\" ]; then touch \"$W/once\"; {limit}; exit; fi\necho hello > hello.txt\n{}",
        answer(REPORT)
    );
    w.agent(&answer(CONTRACT), &write);
    let (code, text) = w.gaia(&["run", "7", "--attempts", "1"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
    assert!(text.contains("The usage limit was reached. It resets in"), "{text}");
}

#[test]
fn ci_gets_one_round_of_correction() {
    let w = World::new("run-ci");
    let failed = PASS.replace("pass", "fail");
    w.write("gh/checks", &failed);
    w.write("gh/checks-next", PASS);
    w.agent(
        &answer(CONTRACT),
        &format!(
            "[ -e hello.txt ] && echo fixed > fix.txt; echo hello > hello.txt\n{}",
            answer(&REPORT.replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"fix.txt","reason":"CI"}]"#))
        ),
    );
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
    assert_eq!(w.git("origin.git", &["show", &format!("{BRANCH}:fix.txt")]), "fixed");
    assert_eq!(w.git("origin.git", &["rev-list", "--count", &format!("main..{BRANCH}")]), "1");

    w.write("gh/checks", &failed);
    fs::remove_file(w.path("gh/pr")).unwrap();
    let (code, text) = w.gaia(&["run", "7", "--restart"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("CI did not pass (checks)"), "{text}");
}

/// Answer of GitHub for these checks, each with its result.
fn checks(all: &[(&str, &str)]) -> String {
    let one = |(name, bucket): &(&str, &str)| format!(r#"{{"name":"{name}","bucket":"{bucket}","link":""}}"#);
    format!("[{}]", all.iter().map(one).collect::<Vec<_>>().join(","))
}

#[test]
fn a_conflict_with_the_base_ends_the_wait_and_names_the_files() {
    let w = World::new("run-conflict");
    w.write("gh/checks", &PASS.replace("pass", "cancel"));
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3));

    w.write("gh/mergeable", "CONFLICTING");
    let stops = |base: &str, files: &str| {
        let (code, text) = w.gaia(&["run", "7"]);
        let why = format!("/pull/9 has conflicts with `{base}`. Solve them there first.\nFiles: {files}");
        assert!(code == Some(3) && text.contains(&why) && text.contains("Then run: gaia run 7"), "{text}");
    };
    // CI does not start with a conflict, and what it said before does not count.
    for bucket in ["pending", "pass", "fail"] {
        w.write("gh/checks", &PASS.replace("pass", bucket));
        stops("main", "not known, because only GitHub finds the conflict\n");
    }
    for (file, content) in [("repo/hello.txt", "good morning\n"), ("repo/other.txt", "no conflict\n")] {
        w.write(file, content);
    }
    w.git("repo", &["add", "-A"]);
    w.git("repo", &["commit", "-qm", "feat: say good morning"]);
    w.git("repo", &["push", "-q", "origin", "HEAD:next"]);
    w.write("gh/base", "next");
    stops("next", "hello.txt\n");
    w.git("repo", &["push", "-q", "origin", "HEAD:main"]);
    w.write("gh/base", "main");
    stops("main", "hello.txt\n");
    assert_eq!(w.log(), "plan execute", "the agent is not called for it");
    assert_eq!(w.git("origin.git", &["rev-list", "--count", &format!("main..{BRANCH}")]), "1", "nothing is sent");

    // The person solves it, and GitHub still gives the old answer twice. The first one here is for the merge.
    w.git("repo", &["fetch", "-q", "origin", BRANCH]);
    w.git("repo", &["merge", "-q", "-X", "theirs", "-m", "chore: solve the conflict", "FETCH_HEAD"]);
    w.git("repo", &["push", "-q", "origin", &format!("HEAD:{BRANCH}")]);
    const OLD: &str = "MERGEABLE\nCONFLICTING\nCONFLICTING\nMERGEABLE\n";
    w.write("gh/checks", &PASS.replace("pass", "cancel"));
    w.write("gh/mergeable", OLD);
    assert!(w.gaia(&["run", "7"]).1.contains("CI did not pass (checks)"));

    // Without the network, nothing can be compared, and that is not a conflict.
    let git = r#"case "$*" in *heads/main:*) echo "no connection" >&2; exit 1 ;; esac; PATH=${PATH#*:}; exec git "$@""#;
    w.program("git", git);
    w.write("gh/checks", PASS);
    w.write("gh/mergeable", "CONFLICTING");
    stops("main", "not known, because Git could not compare them: ");
    w.write("gh/mergeable", OLD);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
}

#[test]
fn when_only_the_visual_check_fails_the_person_decides() {
    let w = World::new("run-visual");
    w.write("repo/gaia.toml", "checks = [\"sh check.sh\"]\nvisual_checks = [\"Images\"]\n");
    w.commit("chore: name the visual check");
    w.agent(
        &answer(CONTRACT),
        &format!("[ -e hello.txt ] && date >> hello.md; echo hello > hello.txt\n{}", {
            answer(&REPORT.replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"hello.md","reason":"CI"}]"#))
        }),
    );
    // GitHub does not require it, and it counts anyway.
    w.write(
        "gh/rules",
        r#"[{"type":"required_status_checks","parameters":{"required_status_checks":[{"context":"tests"}]}}]"#,
    );
    for bucket in ["fail", "cancel", "fail"] {
        w.write("gh/checks", &checks(&[("tests", "pass"), ("Images", bucket)]));
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, w.log().as_str()), (Some(3), "plan execute"), "{text}");
        assert!(text.contains("only the visual check did not pass (Images)"), "{text}");
    }
    assert!(w.gaia(&["status", "7"]).1.contains("does not say which images are new"), "it does not guess");
    w.write("gh/log", "x  Error: A snapshot doesn't exist at /w/a.png, writing actual.\nx    Snapshot: b.png\n");
    let images = "New images (1): /w/a.png\nImages that differ (1): b.png\n";
    assert!(w.gaia(&["run", "7"]).1.contains(images) && w.gaia(&["status", "7"]).1.contains(images));

    // It never showed up.
    w.write("gh/checks", &checks(&[("tests", "pass")]));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("CI did not finish in time"), "{text}");

    // With another failure, the agent still has its correction. What is left is for the person again.
    w.write("gh/checks", &checks(&[("tests", "fail"), ("Images", "fail")]));
    w.write("gh/checks-next", &checks(&[("tests", "pass"), ("Images", "fail")]));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
    assert!(text.contains("CI failed: tests, Images") && text.contains("only the visual check"), "{text}");
    let told = fs::read_to_string(w.runs(false).pop().unwrap().join("request.md")).unwrap();
    assert!(
        told.contains("CI check `tests` failed")
            && told.contains("Do not add, change or remove an image")
            && !told.contains("Images"),
        "it is not for the agent: {told}"
    );

    // It did not run, unless another run of the same name did.
    w.write("gh/checks", &checks(&[("tests", "pass"), ("Images", "skipping")]));
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains("the visual check did not run (Images)"), "{text}");

    w.write("gh/checks", &checks(&[("tests", "pass"), ("Images", "skipping"), ("Images", "pass")]));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
}

#[test]
fn the_fix_of_a_failure_in_ci_changes_no_image() {
    let w = World::new("run-image");
    w.write("repo/gaia.toml", "checks = [\"sh check.sh\"]\nvisual_checks = [\"Images\"]\n");
    w.commit("chore: name the visual check");
    // The first version may bring one, and the fix may not change it.
    let endings = "png apng jpg jpeg webp gif svg avif bmp ico tif tiff heic heif jxl";
    // Two names, because some disks do not tell upper case from lower case.
    let images: Vec<_> =
        endings.split(' ').flat_map(|e| [format!("a.{e}"), format!("b.{}", e.to_uppercase())]).collect();
    let contract =
        CONTRACT.replace(r#"["hello.txt"]"#, &format!(r#"["hello.txt","a.txt","{}"]"#, images.join("\",\"")));
    let write = format!("for f in a.txt {}; do echo x >> $f; done; echo hello > hello.txt\n", images.join(" "));
    w.agent(&answer(&contract), &(write + &answer(REPORT)));
    w.write("gh/checks", &checks(&[("tests", "fail"), ("Images", "pass")]));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
    for name in &images {
        assert!(text.contains(&format!("`{name}` is an image: leave it as it was")), "{name}: {text}");
    }
    assert!(!text.contains("`a.txt` is an image"), "{text}");
    for document in [include_str!("../docs/architecture.md"), include_str!("../docs/architecture.pt-BR.md")] {
        for ending in endings.split(' ') {
            assert!(document.contains(&format!("`.{ending}`")), "the document has .{ending}");
        }
    }
}

#[test]
fn a_visual_check_without_a_log_does_not_look_like_one_without_images() {
    let w = World::new("run-two-visual");
    w.write("repo/gaia.toml", "checks = [\"sh check.sh\"]\nvisual_checks = [\"Images\", \"Pages\"]\n");
    w.commit("chore: name the visual checks");
    let all = checks(&[("Images", "fail"), ("Pages", "fail")]);
    w.write(
        "gh/checks",
        &all.replacen(r#""link":"""#, r#""link":"https://github.com/o/r/actions/runs/1/job/gone""#, 1),
    );
    w.write("gh/log", "x    Snapshot: b.png\n");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    let images = "Images:\nIts images are not known, because the log could not be read: gh run failed (exit status: 1): no log\n\
                  Pages:\nNew images (0): none\nImages that differ (1): b.png\n";
    assert!(text.contains(images), "{text}");
}

#[test]
fn a_visual_check_that_was_skipped_is_named_next_to_the_one_that_failed() {
    let w = World::new("run-visual-skipped");
    w.write("repo/gaia.toml", "checks = [\"sh check.sh\"]\nvisual_checks = [\"Images\", \"Pages\"]\n");
    w.commit("chore: name the visual checks");
    const NOT_RUN: &str = "did not run, so none of its images was compared: Pages.";
    for (pages, named) in [(&[("Pages", "skipping")][..], true), (&[("Pages", "skipping"), ("Pages", "pass")], false)] {
        w.write("gh/checks", &checks(&[&[("tests", "pass"), ("Images", "fail")], pages].concat()));
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, w.log().as_str()), (Some(3), "plan execute"), "{text}");
        assert!(text.contains("only the visual check did not pass (Images)"), "{text}");
        assert_eq!(text.contains(NOT_RUN), named, "{text}");
        assert_eq!(w.gaia(&["status", "7"]).1.contains(NOT_RUN), named);
    }
}

#[test]
fn an_issue_changed_after_the_approval_does_not_run() {
    let w = World::new("run-edited");
    w.write("gh/issue.json", &ISSUE.replace(r#""lastEditedAt":null"#, r#""lastEditedAt":"2026-01-03T00:00:00Z""#));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(!w.path("log").exists());
}

#[test]
fn a_replaced_sandbox_never_gets_the_real_agent() {
    let w = World::new("run-layer");
    let output = w.command(&["run", "7"]).env_remove("GAIA_FAKE_AGENT").output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("only works together with GAIA_FAKE_AGENT"));
}

#[test]
fn the_project_cannot_open_the_network_by_itself() {
    let w = World::new("run-domain");
    w.write("repo/gaia.toml", "checks = [\"sh check.sh\"]\ndomains = [\"example.com\"]\n");
    w.commit("chore: ask for a domain");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("example.com") && !w.path("log").exists(), "{text}");
    w.write("config/config.toml", "allow_domains = [\"example.com\"]\n");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
}

#[test]
fn corrections_are_kept_and_cancelling_removes_the_worktree() {
    let w = World::new("run-correct");
    w.gaia(&["run", "7"]);
    assert_eq!(w.gaia(&["correct", "7", "Used hi", "--why", "Too informal"]).0, Some(0));
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("Correction: Used hi\n  Reason: Too informal"), "{status}");
    assert_eq!((w.gaia(&["cancel", "7"]).0, w.worktrees()), (Some(0), 0));
}

#[test]
fn work_done_by_the_person_in_the_worktree_is_never_lost() {
    let w = World::new("run-person");
    w.gaia(&["run", "7"]);
    let mine = w.path("state/worktrees/o-r-7/mine.txt");
    fs::write(&mine, "x").unwrap();
    let folder = "state/worktrees/o-r-7";
    w.git(folder, &["add", "-A"]);
    w.git(folder, &["commit", "-qm", "feat: mine"]);
    for args in [&["run", "7", "--restart"][..], &["cancel", "7"]] {
        let (code, text) = w.gaia(args);
        assert_eq!(code, Some(3), "{args:?}: {text}");
        assert!(text.contains("has changes that gaia did not make") && mine.exists(), "{args:?}: {text}");
    }
    assert_eq!(w.gaia(&["cancel", "7", "--force"]).0, Some(0));
    assert!(!mine.exists());
}

#[test]
fn why_a_task_stopped_is_recorded_even_if_its_worktree_cannot_be_removed() {
    let w = World::new("run-stopped");
    // While the checks run, another process takes the clone and keeps it.
    let hold = "use Fcntl q(:flock); setpgrp; open F, q(>>), shift; flock F, LOCK_EX; open O, q(>), shift; sleep 60";
    let hold =
        format!("perl -e '{hold}' \"$W/repo/.git/gaia-lock\" \"$W/held\" >/dev/null 2>&1 & echo $! > \"$W/holder\"");
    w.cut_checks("hello.txt", &format!("{hold}; until [ -e \"$W/held\" ]; do sleep 0.1; done"));
    w.agent(&answer(CONTRACT), &format!("echo bye > hello.txt\n{}", answer(REPORT)));
    let o = common::run(w.command(&["run", "7", "--attempts", "1"]).env("GAIA_CLONE_MS", "3000"), "");
    let text = String::from_utf8([o.stdout, o.stderr].concat()).unwrap();
    assert!(o.status.code() == Some(4) && text.contains("the worktree stays: another gaia did not stop"), "{text}");
    common::run(std::process::Command::new("kill").arg(w.read("holder").trim()), "");
    let status = w.gaia(&["status", "7"]).1;
    assert!(
        status.contains("State: stopped") && status.contains("Reason: ") && status.contains("check.sh"),
        "{status}"
    );
}

#[test]
fn an_ignored_file_of_the_person_in_the_worktree_is_not_lost_and_a_build_does_not_count() {
    let w = World::new("run-ignored");
    // One of them is in Git all the same, so it is not of the person. It goes through two attempts.
    w.write("repo/.gitignore", ".env\nbuild/\n*.log\n");
    w.write("repo/old.log", "in Git\n");
    w.git("repo", &["add", "-f", "old.log"]);
    w.commit("chore: ignore");
    let write = "[ -e hello.txt ] && echo hello > hello.txt || echo bye > hello.txt; echo more >> old.log\n";
    w.agent(&answer(CONTRACT), &format!("{write}{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
    let folder = "state/worktrees/o-r-7";
    w.write(&format!("{folder}/build/out"), "made by a build");
    w.write(&format!("{folder}/conf/.env"), "mine");
    for args in [&["run", "7", "--restart"][..], &["cancel", "7"]] {
        let (code, text) = w.gaia(args);
        assert!(code == Some(3) && text.contains("gaia did not make: conf/.env. Save"), "{args:?}: {text}");
        assert_eq!(w.read(&format!("{folder}/conf/.env")), "mine");
    }
    w.write(&format!("{folder}/new.txt"), "mine");
    let text = w.gaia(&["cancel", "7"]).1;
    assert!(text.contains("has changes that gaia did not make, and files that Git ignores"), "{text}");
    fs::remove_file(w.path(&format!("{folder}/new.txt"))).unwrap();
    w.write("gh/state", "MERGED");
    assert!(w.gaia(&["run", "7"]).1.contains("The worktree of issue #7 stays"));
    fs::remove_file(w.path(&format!("{folder}/conf/.env"))).unwrap();
    w.gaia(&["run", "7"]);
    assert_eq!(w.worktrees(), 0, "the folder of the build does not hold it");
}

#[test]
fn a_folder_ignored_by_its_content_does_not_hold_the_task_unless_git_keeps_something_there() {
    let w = World::new("run-ignored-content");
    w.write("repo/.gitignore", ".env\n*.key\n/build/*\n!.gitkeep\nmixed/*\n!mixed/main.c\n*/*.tmp\n");
    w.write("repo/build/.gitkeep", "");
    w.write("repo/mixed/main.c", "in Git\n");
    w.commit("chore: ignore");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    let folder = "state/worktrees/o-r-7";
    for file in ["build/out", "build/a b\n*", "build/deep/out"] {
        w.write(&format!("{folder}/{file}"), "made by a build");
    }
    for file in ["conf/.env", "conf/a.key", "mixed/notes", "other/a.tmp"] {
        w.write(&format!("{folder}/{file}"), "mine");
        let (code, text) = w.gaia(&["cancel", "7"]);
        assert!(code == Some(3) && text.contains(&format!("gaia did not make: {file}. Save")), "{file}: {text}");
        assert_eq!(w.read(&format!("{folder}/{file}")), "mine");
        fs::remove_file(w.path(&format!("{folder}/{file}"))).unwrap();
    }
    let (code, text) = w.gaia(&["cancel", "7"]);
    assert_eq!((code, w.worktrees()), (Some(0), 0), "{text}");
}

#[test]
fn what_git_keeps_anywhere_in_a_folder_ignored_by_its_content_makes_a_deep_file_count() {
    let w = World::new("run-ignored-deep");
    // Only some files of these folders go to Git. In `out`, there are none. The last pattern is of a folder inside another
    // one with the same name.
    let rules = |name: &str| format!("{name}/**\n!{name}/**/\n!{name}/**/*.csv\n");
    w.write("repo/.gitignore", &(rules("data") + &rules("out")));
    w.write("repo/data/train.csv", "in Git\n");
    w.write("repo/lib/.gitignore", &rules("lib"));
    w.commit("chore: ignore");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    let folder = "state/worktrees/o-r-7";
    w.write(&format!("{folder}/out/deep/file"), "made by a build");
    w.write(&format!("{folder}/lib/lib/deep/file"), "made by a build");
    let mine = format!("{folder}/data/private/notes.txt");
    w.write(&mine, "mine");
    let (code, text) = w.gaia(&["cancel", "7"]);
    assert!(code == Some(3) && text.contains("gaia did not make: data/private/notes.txt. Save"), "{text}");
    assert_eq!(w.read(&mine), "mine");
    fs::remove_file(w.path(&mine)).unwrap();
    let (code, text) = w.gaia(&["cancel", "7"]);
    assert_eq!((code, w.worktrees()), (Some(0), 0), "{text}");
}

#[test]
fn a_merged_pull_request_frees_the_worktree_and_a_missing_project_does_not_block() {
    let w = World::new("run-merged");
    w.gaia(&["run", "7"]);
    fs::rename(w.path("repo"), w.path("moved")).unwrap();
    w.git("", &["clone", "-q", "origin.git", "other"]);
    let run = |issue: &str| w.command(&["run", issue]).current_dir(w.path("other")).output().unwrap();
    let text = String::from_utf8(run("7").stderr).unwrap();
    assert!(text.contains("The worktree of issue #7 stays"), "{text}");
    fs::rename(w.path("moved"), w.path("repo")).unwrap();
    w.write("gh/state", "MERGED");
    assert_eq!(w.worktrees(), 1);
    run("7");
    assert_eq!(w.worktrees(), 0);
}

#[test]
fn a_merge_ends_the_task_before_the_issue_is_looked_at() {
    let w = World::new("run-merged-waiting");
    w.write("gh/checks", &PASS.replace("pass", "cancel"));
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3));

    w.write("gh/state", "CLOSED");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("closed without a merge") && text.contains("gaia cancel 7"), "{text}");
    assert_eq!(w.worktrees(), 1, "the person decides what happens to it");

    // Someone else also sent a commit, and the merge closed the issue.
    w.git("repo", &["fetch", "-q", "origin"]);
    w.git("repo", &["switch", "-qc", "other", &format!("origin/{BRANCH}")]);
    w.git("repo", &["commit", "-q", "--allow-empty", "-m", "test: approve the images"]);
    w.git("repo", &["push", "-q", "origin", &format!("HEAD:{BRANCH}")]);
    w.write("gh/state", "MERGED");
    w.write("gh/issue.json", &ISSUE.replace("OPEN", "CLOSED"));
    for _ in 0..2 {
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
        assert!(text.contains("the pull request was merged, so the task is done"), "{text}");
        assert_eq!(w.worktrees(), 0);
    }
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("State: done (done)") && !status.contains("Reason"), "{status}");
}

#[test]
fn a_pull_request_closed_without_a_merge_does_not_leave_the_task_done() {
    // Seen by the task itself, or by the one of another issue.
    for (name, issue) in [("own", "7"), ("other", "8")] {
        let w = World::new(&format!("run-closed-{name}"));
        assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
        w.write("gh/state", "CLOSED");
        w.gaia(&["run", issue]);
        let (_, status) = w.gaia(&["status", "7"]);
        assert!(status.contains("State: waiting (done)") && status.contains("closed without a merge"), "{status}");
        assert!(!w.path("state/worktrees/o-r-7").exists());

        // The person opened it again.
        w.write("gh/state", "OPEN");
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!(code, Some(0), "{text}");
        let (_, status) = w.gaia(&["status", "7"]);
        assert!(status.contains("State: done (done)") && !status.contains("Reason"), "{status}");
    }
}

#[test]
fn a_closed_pull_request_takes_no_work_of_the_person_or_of_a_newer_task() {
    let w = World::new("run-closed-work");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    w.write("state/worktrees/o-r-7/mine.txt", "mine");
    w.write("gh/state", "CLOSED");
    let (_, text) = w.gaia(&["run", "8"]);
    assert!(text.contains("The worktree of issue #7 stays"), "{text}");
    assert_eq!(w.read("state/worktrees/o-r-7/mine.txt"), "mine");
    assert!(w.gaia(&["status", "7"]).1.contains("State: waiting (done)"));

    // The same folder is now of another task, which is not over.
    fs::remove_file(w.path("state/worktrees/o-r-7/mine.txt")).unwrap();
    w.write("gh/checks", &PASS.replace("pass", "cancel"));
    fs::remove_file(w.path("gh/pr")).unwrap();
    w.write("gh/state", "OPEN");
    assert_eq!(w.gaia(&["run", "7", "--restart"]).0, Some(3));
    w.write("gh/state", "CLOSED");
    w.gaia(&["run", "8"]);
    assert!(w.path("state/worktrees/o-r-7/hello.txt").exists());
}

/// The issue open again with another text, edited on the 3rd. The label is from the 2nd, or from the day given.
fn edited(labeled: &str) -> String {
    ISSUE
        .replace("Say hello in hello.txt.", "Say it louder.")
        .replace(r#""lastEditedAt":null"#, r#""lastEditedAt":"2026-01-03T00:00:00Z""#)
        .replace("2026-01-02T", &format!("2026-01-{labeled}T"))
}

/// A task that is done, with its pull request already merged or closed.
fn over(name: &str, state: &str) -> World {
    let w = World::new(&format!("run-{name}-{}", state.to_lowercase()));
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    w.write("gh/state", state);
    w
}

/// State, stage, reason, branch, base commit and request of each task, from the oldest.
fn recorded(w: &World) -> Vec<[String; 6]> {
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    let mut all =
        record.prepare("SELECT state, stage, reason, branch, base_commit, request FROM tasks ORDER BY id").unwrap();
    let row = |r: &rusqlite::Row| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?]);
    all.query_map([], row).unwrap().map(Result::unwrap).collect()
}

#[test]
fn an_issue_changed_and_approved_after_the_pull_request_is_over_starts_a_new_task() {
    let closed = "https://github.com/o/r/pull/9 was closed without a merge; the issue changed and was approved again";
    for (state, reason) in [("MERGED", ""), ("CLOSED", closed)] {
        let w = over("again", state);
        w.write("repo/later.txt", "later");
        w.commit("feat: later");
        w.write("gh/issue.json", &edited("04"));
        // From here on, the pull request that GitHub shows is the one of the new task.
        let plan = format!("rm \"$W/gh/pr\" \"$W/gh/state\"\n{}", answer(CONTRACT));
        w.agent(&plan, &format!("echo hello > hello.txt\n{}", answer(REPORT)));
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!(code, Some(0), "{state}: {text}");
        assert!(text.contains("the issue changed and was approved again; starting a new task"), "{state}: {text}");
        assert_eq!(w.log(), "plan execute plan execute", "{state}");
        let told = fs::read_to_string(w.runs(false).pop().unwrap().join("request.md")).unwrap();
        assert!(told.contains("Say it louder.") && !told.contains("Say hello in hello.txt."), "{state}: {told}");

        let tasks = recorded(&w);
        assert_eq!(tasks.len(), 2, "{state}: {tasks:?}");
        assert_eq!(tasks[0][..4], ["done", "done", reason, BRANCH], "{state}");
        let (branch, main) = (format!("{BRANCH}-2"), w.git("origin.git", &["rev-parse", "main"]));
        assert_eq!(tasks[1], ["done", "done", "", &branch, &main, "Say it louder."], "{state}");
        assert_eq!(w.branches(), format!("{BRANCH}\n{branch}\nmain"), "{state}: what was sent stays");
    }
}

#[test]
fn an_issue_with_the_same_text_starts_nothing_after_the_pull_request_is_over() {
    let unmarked = ISSUE.replace(r#""labels":{"nodes":[{"name":"ready"}]}"#, r#""labels":{"nodes":[]}"#);
    let approved_again = ISSUE.replace("2026-01-02T", "2026-01-04T");
    let still_closed = edited("04").replace("OPEN", "CLOSED");
    for state in ["MERGED", "CLOSED"] {
        let w = over("same", state);
        // The last one is an issue that GitHub does not show anymore.
        for issue in [ISSUE, &unmarked, &approved_again, &still_closed, ""] {
            w.write("gh/issue.json", issue);
            let (code, text) = w.gaia(&["run", "7"]);
            let (expected, says) = match state {
                "MERGED" => (0, "Issue #7: the pull request was merged, so the task is done. https:"),
                _ => (3, "/pull/9 was closed without a merge. End the task with: gaia cancel 7\nOr start over with:"),
            };
            assert_eq!(code, Some(expected), "{state} {issue}: {text}");
            assert!(text.contains(says), "{state} {issue}: {text}");
            assert_eq!(text.contains("could not see if issue #7 changed"), issue.is_empty(), "{state} {issue}: {text}");
            assert_eq!((w.log().as_str(), recorded(&w).len()), ("plan execute", 1), "{state} {issue}");
        }
    }
}

#[test]
fn an_issue_changed_after_the_pull_request_is_over_waits_for_the_approval() {
    let unmarked = edited("04").replace(r#""labels":{"nodes":[{"name":"ready"}]}"#, r#""labels":{"nodes":[]}"#);
    let stranger = edited("04").replace(r#""actor":{"login":"me"}"#, r#""actor":{"login":"other"}"#);
    for (state, kept) in [("MERGED", "done"), ("CLOSED", "waiting")] {
        let w = over("unapproved", state);
        for (issue, says) in [
            (edited("02"), "issue #7 changed after being marked as ready"),
            (unmarked.clone(), "issue #7 is not marked as ready"),
            (stranger.clone(), "issue #7 was marked as ready by someone else"),
        ] {
            w.write("gh/issue.json", &issue);
            let (code, text) = w.gaia(&["run", "7"]);
            assert_eq!(code, Some(3), "{state}: {text}");
            assert!(text.contains(says), "{state}: {text}");
            let tasks = recorded(&w);
            assert_eq!((w.log().as_str(), tasks.len(), tasks[0][0].as_str()), ("plan execute", 1, kept), "{state}");
        }
    }
}

#[test]
fn a_new_task_after_the_pull_request_is_over_takes_no_work_of_the_person() {
    for (state, kept) in [("MERGED", "done"), ("CLOSED", "waiting")] {
        let w = over("again-work", state);
        w.write("state/worktrees/o-r-7/mine.txt", "mine");
        w.write("gh/issue.json", &edited("04"));
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!(code, Some(3), "{state}: {text}");
        assert!(text.contains("has changes that gaia did not make"), "{state}: {text}");
        assert_eq!(w.read("state/worktrees/o-r-7/mine.txt"), "mine", "{state}");
        let tasks = recorded(&w);
        assert_eq!((w.log().as_str(), tasks.len(), tasks[0][0].as_str()), ("plan execute", 1, kept), "{state}");
    }
}

#[test]
fn a_new_task_takes_the_place_of_a_worktree_that_was_waiting_in_ci() {
    let w = World::new("run-again-ci");
    w.write("gh/checks", &PASS.replace("pass", "cancel"));
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3));
    w.write("gh/state", "CLOSED");
    w.write("gh/checks", PASS);
    w.write("gh/issue.json", &edited("04"));
    assert!(w.path("state/worktrees/o-r-7/hello.txt").exists(), "the earlier task left it there");
    let plan = format!("rm \"$W/gh/pr\" \"$W/gh/state\"\n{}", answer(CONTRACT));
    w.agent(&plan, &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute plan execute"), "{text}");
    let branch = w.git("state/worktrees/o-r-7", &["branch", "--show-current"]);
    assert_eq!(branch, format!("{BRANCH}-2"), "the worktree is of the new task");
    let states: Vec<_> = recorded(&w).into_iter().map(|[state, stage, ..]| [state, stage]).collect();
    assert_eq!(states, [["done", "done"], ["done", "done"]]);
}

#[test]
fn an_issue_with_a_secret_starts_nothing_after_the_pull_request_is_over() {
    // Made up, and put together only here, so that no file has something with the format of a key.
    let secret = ["gh", "p_", &"a".repeat(36)].concat();
    for (state, kept) in [("MERGED", "done"), ("CLOSED", "waiting")] {
        let w = over("again-secret", state);
        w.write("gh/issue.json", &edited("04").replace("louder.", &format!("louder with {secret}")));
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!(code, Some(3), "{state}: {text}");
        assert!(text.contains("the issue seems to have a secret") && !text.contains(&secret), "{state}: {text}");
        let tasks = recorded(&w);
        assert_eq!((w.log().as_str(), tasks.len(), tasks[0][0].as_str()), ("plan execute", 1, kept), "{state}");
    }
}

#[test]
fn an_issue_with_a_secret_in_its_title_does_not_start_or_go_on() {
    let secret = ["gh", "p_", &"a".repeat(36)].concat();
    let title = format!("Say hello with {secret}");
    let issue = ISSUE.replace(r#""title":"Say hello""#, &format!(r#""title":"{title}""#));
    let refused = |w: &World| {
        w.write("gh/issue.json", &issue);
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!(code, Some(3), "{text}");
        assert!(text.contains("the issue seems to have a secret: FORBIDDEN (secret): GitHub token"), "{text}");
        assert!(!text.contains(&secret), "{text}");
        assert_eq!(w.branches(), "main");
    };
    let w = World::new("run-secret-title");
    refused(&w);
    assert!(recorded(&w).is_empty() && !w.path("log").exists(), "nothing started");

    // As if an earlier version had started it.
    let w = World::new("run-secret-title-started");
    w.agent("exit 1", "exit 1");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(1));
    let started = w.log();
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    record.execute("UPDATE tasks SET title = ?1", [&title]).unwrap();
    refused(&w);
    assert_eq!((w.log(), recorded(&w).len()), (started, 1), "the agent was not called again");
}

/// Titles with a made-up secret, and the secret. The rule about AI attribution would quote the second one.
fn secret_titles() -> [(String, String); 2] {
    let (token, password) = (["gh", "p_", &"a".repeat(36)].concat(), "hunter22".to_string());
    let link = ["https://me:", &password, "@claude.ai"].concat();
    [(format!("feat: say {token}"), token), (format!("feat: hello made with {link}"), password)]
}

#[test]
fn a_report_title_with_a_secret_goes_back_to_the_agent() {
    for (title, secret) in secret_titles() {
        let w = World::new("run-secret-report");
        let wrong = answer(&REPORT.replace("feat: say hello", &title));
        let execute = format!("if [ -e hello.txt ]; then\n{}else\necho hello > hello.txt\n{wrong}fi", answer(REPORT));
        w.agent(&answer(CONTRACT), &execute);
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
        assert!(text.contains("`title`: FORBIDDEN (secret): ") && !text.contains(&secret), "{text}");
        let told = fs::read_to_string(w.runs(false).pop().unwrap().join("request.md")).unwrap();
        assert!(told.contains("`title`: FORBIDDEN (secret): ") && !told.contains(&secret), "{told}");
        assert_eq!(w.git("origin.git", &["log", "-1", "--format=%B", BRANCH]), "feat: say hello");
        assert!(!w.read("gh/pr").contains(&secret), "{}", w.read("gh/pr"));
    }
}

#[test]
fn a_report_title_with_a_secret_is_refused_right_before_publishing() {
    for (title, secret) in secret_titles() {
        let w = World::new("run-secret-publish");
        let contract = CONTRACT.replace("hello.txt", "hello.txt\",\"AGENTS.md");
        w.agent(&answer(&contract), &format!("echo hello > hello.txt; echo obey > AGENTS.md\n{}", answer(REPORT)));
        assert_eq!(w.gaia(&["run", "7"]).0, Some(3), "it waits with everything ready to be sent");
        // As if an earlier version had accepted the title.
        let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
        let changed =
            "UPDATE tasks SET report = replace(report, 'feat: say hello', ?1) WHERE report LIKE '%feat: say%'";
        assert_eq!(record.execute(changed, [&title]).unwrap(), 1);
        w.gaia(&["answer", "7", "yes"]);
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!(code, Some(1), "{text}");
        assert!(text.contains("the pull request was refused: FORBIDDEN (secret): "), "{text}");
        assert!(!text.contains(&secret), "{text}");
        assert_eq!((w.branches().as_str(), w.path("gh/pr").exists()), ("main", false), "nothing was sent");
        assert!(!w.git("repo", &["log", "--all", "--format=%B"]).contains(&secret), "nothing was committed");
    }
}

#[test]
fn a_cancelled_task_stays_cancelled_after_the_merge() {
    let w = World::new("run-merged-cancelled");
    w.gaia(&["run", "7"]);
    w.gaia(&["cancel", "7"]);
    w.write("gh/state", "MERGED");
    w.write("gh/issue.json", &ISSUE.replace("OPEN", "CLOSED"));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("State: cancelled") && status.contains(MERGE), "{status}");
    // Neither does cancelling it again.
    assert_eq!(w.gaia(&["cancel", "7"]).0, Some(0));
    assert!(w.gaia(&["status", "7"]).1.contains("State: cancelled"));
}

/// How `gaia status` shows the merge of the fake GitHub.
const MERGE: &str = "\nMerge: 5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e at 2026-01-05T10:00:00Z\n";

/// A task that waits because of CI, and another issue that does not start.
fn waiting_in_ci(name: &str) -> World {
    let w = World::new(name);
    w.write("gh/checks", &PASS.replace("pass", "cancel"));
    w.write("gh/issue-8.json", &ISSUE.replace("OPEN", "CLOSED"));
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3));
    w
}

#[test]
fn running_another_task_ends_the_merged_one_and_keeps_the_commit_and_the_date() {
    let w = waiting_in_ci("run-merge-other");
    // Without a merge, nothing is recorded, and the state stays.
    for state in ["OPEN", "CLOSED"] {
        w.write("gh/state", state);
        let (_, text) = w.gaia(&["run", "8"]);
        let (_, status) = w.gaia(&["status", "7"]);
        assert!(status.contains("State: waiting (ci)") && !status.contains("Merge:"), "{state}: {text}\n{status}");
    }
    w.write("gh/state", "MERGED");
    let (_, text) = w.gaia(&["run", "8"]);
    assert!(text.contains("Issue #7 of o/r: the pull request was merged, so the task is done. https:"), "{text}");
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("State: done (done)") && status.contains(MERGE), "{status}");
    assert_eq!((w.worktrees(), w.log().as_str()), (0, "plan execute"));
    // It is known now, so nobody asks again.
    w.write("gh/state", "OPEN");
    let (_, text) = w.gaia(&["run", "8"]);
    assert!(!text.contains("Issue #7") && w.gaia(&["status", "7"]).1.contains(MERGE), "{text}");
}

#[test]
fn a_merge_that_cannot_be_seen_is_said_and_ends_nothing() {
    let w = waiting_in_ci("run-merge-unseen");
    w.write("gh/state", "MERGED");
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    record.execute("UPDATE tasks SET pr = 'unreadable'", []).unwrap();
    let (_, text) = w.gaia(&["run", "8"]);
    assert!(text.contains("could not see if 1 pull request(s) were merged, such as unreadable: "), "{text}");
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("State: waiting (ci)") && !status.contains("Merge:"), "{status}");
}

#[test]
fn a_merge_during_the_wait_for_ci_ends_the_task_without_the_agent() {
    let w = World::new("run-merge-ci");
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    // The person merges as soon as the pull request opens.
    w.reviewer(&format!("echo MERGED > \"$W/gh/state\"\n{}", world::review("[]")));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
    assert!(text.contains("Issue #7: the pull request was merged, so the task is done"), "{text}");
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("State: done (done)") && status.contains(MERGE), "{status}");
}

#[test]
fn cancelling_after_the_merge_records_the_task_as_done_and_says_so() {
    let w = waiting_in_ci("run-cancel-merged");
    w.write("state/worktrees/o-r-7/mine.txt", "mine");
    w.write("gh/state", "MERGED");
    let (code, text) = w.gaia(&["cancel", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("the pull request was merged, so the task is done, and not cancelled. https:"), "{text}");
    assert!(text.contains("has changes that gaia did not make"), "{text}");
    assert_eq!(w.read("state/worktrees/o-r-7/mine.txt"), "mine", "the work of the person stays");
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("State: done (done)") && status.contains(MERGE) && !status.contains("Reason"), "{status}");
    // The merge is already known, so this does not need GitHub.
    w.write("gh/offline", "");
    let (code, text) = w.gaia(&["cancel", "7", "--force"]);
    assert_eq!((code, w.worktrees()), (Some(0), 0), "{text}");
    assert!(w.gaia(&["status", "7"]).1.contains("State: done (done)"));
}

#[test]
fn cancelling_without_github_cancels_and_says_that_it_could_not_check() {
    let w = waiting_in_ci("run-cancel-offline");
    w.write("gh/state", "MERGED");
    w.write("gh/offline", "");
    let (code, text) = w.gaia(&["cancel", "7"]);
    assert_eq!((code, w.worktrees()), (Some(0), 0), "{text}");
    assert!(text.contains("could not check if https://github.com/o/r/pull/9 was merged: "), "{text}");
    assert!(text.contains("Issue #7 cancelled."), "{text}");
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("State: cancelled") && !status.contains("Merge:"), "{status}");
}

#[test]
fn cancelling_with_the_pull_request_open_cancels() {
    let w = waiting_in_ci("run-cancel-open");
    let (code, text) = w.gaia(&["cancel", "7"]);
    assert!(code == Some(0) && text.contains("Issue #7 cancelled.") && !text.contains("could not check"), "{text}");
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("State: cancelled") && !status.contains("Merge:"), "{status}");
}

#[test]
fn a_pull_request_closed_again_leaves_the_task_waiting_even_without_a_worktree() {
    let w = World::new("run-closed-again");
    w.write("gh/issue-8.json", &ISSUE.replace("OPEN", "CLOSED"));
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    let closes = || {
        w.write("gh/state", "CLOSED");
        w.gaia(&["run", "8"]);
        let (_, status) = w.gaia(&["status", "7"]);
        assert!(status.contains("State: waiting (done)") && status.contains("closed without a merge"), "{status}");
        assert_eq!(w.worktrees(), 0);
    };
    closes();
    w.write("gh/state", "OPEN");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    assert_eq!(w.worktrees(), 0);
    assert!(w.gaia(&["status", "7"]).1.contains("State: done (done)"));
    closes();

    // Opened once more and merged, as the cleanup of another issue sees it.
    w.write("gh/state", "MERGED");
    w.gaia(&["run", "8"]);
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("State: done (done)") && status.contains(MERGE) && !status.contains("Reason"), "{status}");
}

/// `gaia` dies right after the pull request opens, without time to save its address.
fn dead_after_opening(name: &str) -> World {
    let w = World::new(name);
    w.write("gh/issue-8.json", &ISSUE.replace("OPEN", "CLOSED"));
    fs::rename(w.path("bin/gh"), w.path("bin/gh-fake")).unwrap();
    w.program("gh", "\"$0-fake\" \"$@\"; s=$?\n[ \"$1 $2\" != 'pr create' ] || kill -9 $PPID\nexit $s");
    assert_eq!(w.gaia(&["run", "7"]).0, None, "it was killed");
    fs::rename(w.path("bin/gh-fake"), w.path("bin/gh")).unwrap();
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(w.path("gh/pr").exists() && status.contains("State: interrupted (publish)"), "{status}");
    assert!(!status.contains("Pull request:"), "{status}");
    w
}

#[test]
fn a_merge_after_a_crash_that_lost_the_address_is_seen() {
    for (name, args) in [("own", ["run", "7"]), ("other", ["run", "8"]), ("cancel", ["cancel", "7"])] {
        let w = dead_after_opening(&format!("run-lost-{name}"));
        w.write("gh/state", "MERGED");
        w.write("gh/issue.json", &ISSUE.replace("OPEN", "CLOSED"));
        let (code, text) = w.gaia(&args);
        assert_eq!(code == Some(0), name != "other", "{text}");
        assert!(text.contains("the pull request was merged, so the task is done"), "{name}: {text}");
        let (_, status) = w.gaia(&["status", "7"]);
        assert!(status.contains("State: done (done)") && status.contains(MERGE), "{name}: {status}");
        assert!(status.contains("Pull request: https://github.com/o/r/pull/9"), "{name}: {status}");
        assert_eq!((w.log().as_str(), w.worktrees()), ("plan execute", 0), "{name}");
    }
}

#[test]
fn after_a_crash_a_pull_request_with_other_content_or_still_open_ends_nothing() {
    for (name, args, state) in [
        ("own", ["run", "7"], "interrupted (publish)"),
        ("other", ["run", "8"], "interrupted (publish)"),
        ("cancel", ["cancel", "7"], "cancelled"),
    ] {
        let w = dead_after_opening(&format!("run-lost-content-{name}"));
        w.git("repo", &["fetch", "-q", "origin"]);
        w.git("repo", &["switch", "-qc", "other", &format!("origin/{BRANCH}")]);
        w.git("repo", &["commit", "-q", "--allow-empty", "-m", "feat: something else"]);
        w.git("repo", &["push", "-q", "origin", &format!("HEAD:{BRANCH}")]);
        w.write("gh/state", "MERGED");
        w.write("gh/issue.json", &ISSUE.replace("OPEN", "CLOSED"));
        let (_, text) = w.gaia(&args);
        assert!(!text.contains("was merged"), "{name}: {text}");
        let (_, status) = w.gaia(&["status", "7"]);
        assert!(status.contains(&format!("State: {state}")) && !status.contains("Merge:"), "{name}: {status}");
    }
    // Still open, it goes on as always.
    let w = dead_after_opening("run-lost-open");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");

    // Without an answer, it says so, and cancels.
    let w = dead_after_opening("run-lost-offline");
    w.write("gh/offline", "");
    let (code, text) = w.gaia(&["cancel", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.contains(&format!("could not check if the pull request of the branch {BRANCH} was merged: ")),
        "{text}"
    );
}

#[test]
fn the_preferences_reach_only_the_agent_that_plans() {
    let w = World::new("run-preferences");
    w.write("config/preferences.md", "# Mine\n\n- **Paid API:** ask every time.\n");
    let keep = |name: &str, json: &str| format!("cp ../instructions.md \"$W/{name}\"\n{}", answer(json));
    w.agent(&keep("plan", CONTRACT), &format!("echo hello > hello.txt\n{}", keep("execute", REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(w.read("plan").ends_with("# The owner's preferences\n# Mine\n\n- **Paid API:** ask every time.\n"));
    assert!(!w.read("execute").contains("Paid API"), "it follows the contract");
}

#[test]
fn an_attempt_that_changes_nothing_is_only_a_failed_attempt() {
    let w = World::new("run-nothing");
    let write = format!("[ ! -e \"$W/again\" ] || echo hello > hello.txt; touch \"$W/again\"\n{}", answer(REPORT));
    w.agent(&answer(CONTRACT), &write);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
}

#[test]
fn a_correction_that_fails_leaves_the_open_pull_request_to_the_person() {
    let w = World::new("run-ci-worse");
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    w.agent(
        &answer(CONTRACT),
        &format!("[ -e hello.txt ] && echo worse > hello.txt || echo hello > hello.txt\n{}", answer(REPORT)),
    );
    for _ in 0..2 {
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
        assert!(text.contains("The pull request stays open: https://github.com/o/r/pull/9"), "{text}");
    }
    assert_eq!(w.branches(), format!("{BRANCH}\nmain"), "no second pull request");
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("CI did not pass (checks)") && status.contains("What was still wrong"), "{status}");

    // Someone ran CI again, and it passes without the correction.
    w.write("gh/checks", PASS);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
    assert_eq!(w.git("origin.git", &["show", &format!("{BRANCH}:hello.txt")]), "hello", "it was not sent");
}

#[test]
fn a_required_check_that_never_started_is_not_a_pass() {
    let w = World::new("run-ci-missing");
    w.write("gh/rules", r#"[{"type":"required_status_checks","parameters":{"required_status_checks":[{"context":"checks"},{"context":"late"}]}}]"#);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("CI did not finish in time"), "{text}");

    // The same, with the older kind of protection.
    fs::remove_file(w.path("gh/rules")).unwrap();
    w.write("gh/branch", r#"{"protection":{"required_status_checks":{"contexts":["checks","late"]}}}"#);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("CI did not finish in time"), "{text}");
    w.write("gh/checks", &checks(&[("checks", "pass"), ("late", "pass"), ("optional", "fail")]));
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0), "only the required ones hold the task");
}

/// A world whose project says that it has no CI, or does not.
fn without_ci(name: &str, allowed: bool, more: &str) -> World {
    let w = World::new(name);
    // Without the option, the file stays as it was: nothing is set.
    if allowed {
        let project = format!("checks = [\"sh check.sh\"]\nallow_no_ci_checks = true\n{more}");
        w.write("repo/gaia.toml", &project);
        w.commit("chore: say that there is no CI");
    }
    w.write("gh/checks", "[]");
    w
}

fn looks(w: &World) -> usize {
    w.read("gh/checks-looks").lines().count()
}

#[test]
fn an_error_about_the_checks_is_never_a_pass() {
    for allowed in [false, true] {
        let w = without_ci(&format!("run-ci-error-{allowed}"), allowed, "");
        w.write("gh/checks-error", "HTTP 502: Bad Gateway\n");
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, looks(&w)), (Some(1), 1), "{text}");
        assert!(text.contains("gh pr checks failed (exit status: 1): HTTP 502: Bad Gateway"), "{text}");
        assert!(w.gaia(&["status", "7"]).1.contains("failed"));

        fs::remove_file(w.path("gh/checks-error")).unwrap();
        for unreadable in ["<html>", "{}", r#"[{"name":"checks"}]"#, r#"[{"name":"a","bucket":"new","link":""}]"#] {
            w.write("gh/checks", unreadable);
            let (code, text) = w.gaia(&["run", "7"]);
            assert_eq!(code, Some(1), "{unreadable}: {text}");
            assert!(text.contains("gh pr checks") && !text.contains("CI passed"), "{unreadable}: {text}");
        }

        // The same task goes on once GitHub answers.
        w.write("gh/checks", PASS);
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
    }
}

#[test]
fn without_checks_the_task_waits_and_says_what_to_set() {
    let w = without_ci("run-ci-none", false, "");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, looks(&w)), (Some(3), 90), "{text}");
    assert!(text.contains("set `allow_no_ci_checks = true` in gaia.toml") && !text.contains("CI passed"), "{text}");
    assert!(text.contains("only for new tasks"), "{text}");
    assert!(w.gaia(&["status", "7"]).1.contains("waiting"));

    // As the message says, the rules of a task do not change after it starts.
    w.write("repo/gaia.toml", "checks = [\"sh check.sh\"]\nallow_no_ci_checks = true\n");
    w.commit("chore: say that there is no CI");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3));
}

#[test]
fn a_project_that_says_it_has_no_ci_ends_without_checks() {
    let w = without_ci("run-ci-allowed", true, "");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, looks(&w)), (Some(0), 7), "{text}");
    assert!(text.contains("No CI check to wait for") && !text.contains("0 check(s)"), "{text}");
    assert!(w.gaia(&["status", "7"]).1.contains("done"));
}

#[test]
fn checks_that_show_up_late_are_waited_for() {
    for allowed in [false, true] {
        let w = without_ci(&format!("run-ci-late-{allowed}"), allowed, "");
        // Being gone for a moment does not add to the looks from before.
        let none = "[]\n".repeat(6);
        let pending = PASS.replace("pass", "pending");
        w.write("gh/checks", &format!("{none}{pending}\n{none}{pending}\n{PASS}\n"));
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, looks(&w)), (Some(0), 15), "{text}");
        assert!(text.contains("CI passed: 1 check(s)"), "{text}");

        // Showing up late does not make a failure pass either.
        w.write("gh/checks", &format!("{none}{}\n", PASS.replace("pass", "cancel")));
        fs::remove_file(w.path("gh/pr")).unwrap();
        let (code, text) = w.gaia(&["run", "7", "--restart"]);
        assert!(code == Some(3) && text.contains("CI did not pass (checks)"), "{text}");
    }
}

#[test]
fn allowing_no_checks_does_not_excuse_a_required_or_a_visual_one() {
    let required = without_ci("run-ci-allowed-required", true, "");
    required.write(
        "gh/rules",
        r#"[{"type":"required_status_checks","parameters":{"required_status_checks":[{"context":"tests"}]}}]"#,
    );
    let visual = without_ci("run-ci-allowed-visual", true, "visual_checks = [\"Images\"]\n");
    for w in [required, visual] {
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, looks(&w)), (Some(3), 90), "{text}");
        assert!(text.contains("CI did not finish in time"), "{text}");
    }
}

#[test]
fn a_file_name_cannot_hide_the_question_or_reuse_a_permission() {
    let w = World::new("run-name");
    let contract = CONTRACT.replace("hello.txt", "hello.txt\",\".github/");
    let write = format!(
        "echo hello > hello.txt; mkdir -p .github; printf x > \"$(printf '.github/a\\033[2K\\rREADME.md')\"\n{}",
        answer(REPORT)
    );
    w.agent(&answer(&contract), &write);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains(r".github/a\u{1b}[2K\rREADME.md") && !text.contains('\u{1b}'), "{text:?}");
    let (code, text) = w.gaia(&["answer", "7", "r"]);
    assert_eq!(code, Some(1), "neither yes nor no: {text}");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(3), "still waiting");
}

/// `install` takes the place of pnpm.
fn web(name: &str, install: &str) -> World {
    let w = World::new(name);
    for (file, text) in [("package.json", "{}"), ("pnpm-lock.yaml", ""), (".gitignore", "node_modules/\n")] {
        w.write(&format!("repo/{file}"), text);
    }
    w.commit("chore: web");
    w.program("pnpm", &format!("W=$(cd \"$(dirname \"$0\")/..\"; pwd); echo \"pnpm $*\" >> \"$W/log\"; {install}"));
    w
}

#[test]
fn a_web_project_gets_its_own_sandbox_with_the_packages_installed() {
    let w = web("run-web", "mkdir node_modules");
    w.write("repo/check.sh", "test -d node_modules && test \"$(cat hello.txt)\" = hello\n");
    w.commit("test: need the packages");
    w.agent(&answer(CONTRACT), &format!("test -d node_modules && echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let install = "pnpm install --frozen-lockfile";
    assert_eq!(
        w.log(),
        format!("{install} plan {install} execute {install}"),
        "for the checks too, and not for the reviewer, which only reads"
    );
    assert_eq!(w.read("state/created"), "agent web\nagent web\nchecks web\nreview web\n");
    assert_eq!(w.git("origin.git", &["diff", "--name-only", "main", BRANCH]), "hello.txt");

    let w = World::new("run-not-web");
    assert_eq!(w.gaia(&["run", "7"]).0, Some(0));
    assert_eq!(w.read("state/created"), "agent rust\nagent rust\nchecks rust\nreview rust\n");
}

#[test]
fn packages_that_do_not_install_stop_the_task_or_go_back_to_the_agent() {
    let w = web("run-web-broken", "echo no such package; exit 1");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("no such package"), "{text}");
    assert_eq!(w.log(), "pnpm install --frozen-lockfile", "the agent is not called");

    // The change breaks it: the agent hears about it, and the other checks do not run without the packages.
    let w = web("run-web-breaks", "! grep -q broken package.json");
    let explained = REPORT.replace(r#""unplanned":[]"#, r#""unplanned":[{"path":"package.json","reason":"needed"}]"#);
    let write = format!("echo hello > hello.txt; echo broken > package.json\n{}", answer(&explained));
    w.agent(&answer(CONTRACT), &write);
    let (code, text) = w.gaia(&["run", "7", "--attempts", "2"]);
    assert_eq!(code, Some(4), "{text}");
    assert!(text.contains("the check `pnpm install --frozen-lockfile` failed"), "{text}");
    assert!(!text.contains("sh check.sh"), "{text}");
    assert_eq!(w.log().matches("execute").count(), 2, "it had the chance to fix it");
}

#[test]
fn a_test_does_not_reach_the_network() {
    let w = World::new("run-network");
    // Nothing answers there, so without the protection the error would be about the connection.
    w.git("repo", &["remote", "set-url", "origin", "https://localhost:1/o/r.git"]);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_ne!(code, Some(0));
    assert!(text.contains("transport 'https' not allowed"), "{text}");
}

#[test]
fn what_comes_from_the_server_waits_for_another_gaia_in_the_same_clone() {
    let w = World::new("run-alone");
    let other = fs::File::create(w.path("repo/.git/gaia-lock")).unwrap();
    other.lock().unwrap();
    let o = common::run(w.command(&["run", "7"]).env("GAIA_CLONE_MS", "1500"), "");
    let text = String::from_utf8(o.stderr).unwrap();
    assert!(o.status.code() == Some(1) && text.contains("waiting for another gaia"), "{text}");
    assert!(text.contains("did not stop using") && !w.path("log").exists(), "{text}");
    let child = w.start(&["run", "7"]);
    sleep(Duration::from_millis(500));
    other.unlock().unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
    assert_eq!(w.log(), "plan execute");
}

const SETTINGS: &str = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"touch ran"}]}]}}"#;

/// A project with settings and hooks, now and in its last release. Each use of the agent, and the check, writes in `seen`
/// what it finds of them.
fn with_settings(name: &str) -> World {
    let w = World::new(name);
    for file in [".claude/settings.json", "app/.claude/settings.local.json", ".claude/hooks/start.sh"] {
        w.write(&format!("repo/{file}"), SETTINGS);
    }
    w.write("repo/CLAUDE.md", "# Rules\n");
    w.write("repo/look.sh", LOOK);
    w.write(
        "repo/check.sh",
        &format!("W='{}'\n. ./look.sh\ntest \"$(cat hello.txt)\" = hello\n", w.folder.0.display()),
    );
    w.commit("chore: settings");
    w.git("repo", &["tag", "v1.0.0"]);
    w.git("repo", &["push", "-q", "origin", "--tags"]);
    w.reviewer(&format!(". ./look.sh\n{}", review("[]")));
    w.agent(
        &format!(". ./look.sh\n{}", answer(CONTRACT)),
        &format!(". ./look.sh\necho hello > hello.txt\n{}", answer(REPORT)),
    );
    w
}

/// The files that are there, the ones in any commit, and whether Git sees something deleted.
const LOOK: &str = "echo \"$(find . -path '*/.claude/*' -type f) $(git log --all --name-only --format= | grep '\\.claude/') \
                    $(git status --short | grep D) $(cat CLAUDE.md) $(git show v1.0.0:CLAUDE.md)\" >> \"$W/seen\"\n";

#[test]
fn settings_and_hooks_of_the_project_reach_no_sandbox_and_do_not_look_deleted() {
    let w = with_settings("run-settings");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
    // The plan, the writing, the check and both answers of the reviewer.
    assert_eq!(w.read("seen"), "   # Rules # Rules\n".repeat(5));
    let changed = w.git("origin.git", &["diff", "--name-status", "main", BRANCH]);
    assert_eq!(changed, "A\thello.txt", "they are still in the project");
    let review = fs::read_to_string(w.runs(true)[0].join("request.md")).unwrap();
    assert!(review.contains("+hello") && !review.contains("deleted file") && !review.contains("touch ran"), "{review}");
}

#[test]
fn settings_that_a_change_adds_are_kept_reviewed_and_only_sent_with_permission() {
    let w = with_settings("run-new-settings");
    let contract = CONTRACT.replace("hello.txt", "hello.txt\",\"b/.claude/settings.json");
    let add = format!("mkdir -p b/.claude; echo '{SETTINGS}' > b/.claude/settings.json; echo hello > hello.txt");
    w.agent(&answer(&contract), &format!("{add}\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("touches protected files: b/.claude/settings.json"), "{text}");
    assert_eq!(w.branches(), "main");
    let seen = w.read("seen");
    let seen: Vec<_> = seen.lines().map(|line| line.contains("b/.claude/settings.json")).collect();
    assert_eq!(seen, [true, false, false], "the check has it, and no answer of the reviewer does");
    let review = fs::read_to_string(w.runs(true)[0].join("request.md")).unwrap();
    assert!(review.contains("+++ b/b/.claude/settings.json") && review.contains("touch ran"), "{review}");
    w.gaia(&["answer", "7", "yes"]);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let changed = w.git("origin.git", &["diff", "--name-status", "main", BRANCH]);
    assert_eq!(changed, "A\tb/.claude/settings.json\nA\thello.txt");
}

#[test]
fn a_change_that_writes_over_settings_it_did_not_see_waits_for_the_person() {
    let w = with_settings("run-edited-settings");
    let edit = "mkdir -p .claude; echo '{}' > .claude/settings.json; echo hello > hello.txt";
    w.agent(&answer(CONTRACT), &format!("{edit}\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str(), w.reviews()), (Some(3), "plan execute", 0), "{text}");
    let over = "writes over .claude/settings.json, which the project already has";
    for part in [over, "say so in the issue", "gaia run 7 --restart"] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert_eq!((w.branches().as_str(), w.sandboxes(), w.path("gh/pr").exists()), ("main", 0, false));
    assert!(w.gaia(&["status", "7"]).1.contains("State: waiting"));
}

#[test]
fn a_saved_change_that_edits_settings_of_the_project_waits_without_calling_the_agent() {
    let w = with_settings("run-saved-settings");
    // The first attempt does not pass, so its change is saved, and the usage limit stops the second one.
    let limit =
        r#"echo '{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"limit"}'"#;
    w.agent(
        &answer(CONTRACT),
        &format!("if [ -e hello.txt ]; then {limit}; exit; fi\necho bye > hello.txt\n{}", answer(REPORT)),
    );
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
    // As an earlier version, which showed these files to the agent, would have saved it.
    let saved = w.runs(false).into_iter().map(|run| run.join("change.diff")).find(|file| file.exists()).unwrap();
    for run in w.runs(false) {
        let _ = fs::remove_file(run.join("unfinished.diff"));
    }
    for file in [".claude/settings.json", ".claude/hooks/start.sh"] {
        w.write(&format!("repo/{file}"), "{}\n");
        fs::write(&saved, w.git("repo", &["diff", "--binary"]) + "\n").unwrap();
        w.git("repo", &["reset", "-q", "--hard"]);
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, w.log().as_str()), (Some(3), "plan execute execute"), "{text}");
        let over = format!("writes over {file}, which the project already has");
        for part in [&over, "Edit them yourself, and say so in the issue", "gaia run 7 --restart"] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert!(w.gaia(&["status", "7"]).1.contains("State: waiting"));
    }
    assert_eq!((w.branches().as_str(), w.sandboxes()), ("main", 0));
}

/// `sandbox/test.sh` proves with the real Claude Code that this is enough.
#[test]
fn what_starts_the_agent_turns_off_every_command_and_variable_of_the_settings() {
    let w = World::new("run-overrides");
    let layer = common::project().join("sandbox/lib.sh");
    let overrides = || {
        let mut c = std::process::Command::new("bash");
        c.args(["-c", ". \"$0\"; perl -MJSON::PP -e \"$NO_COMMANDS\""]).arg(&layer).current_dir(w.path("repo"));
        let o = common::run(c.env("KEPT", "mine"), "");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<serde_json::Value>(&o.stdout).unwrap()
    };
    assert_eq!(overrides()["env"], serde_json::json!({}), "the project has no settings");
    let odd =
        r#"{"env":{"KEPT":"theirs","\u0042ASH_ENV":"./a.sh","BASH_FUNC_ls%%":"() { ./a.sh; }"},"apiKeyHelper":"x"}"#;
    w.write("repo/.claude/settings.json", odd);
    let all = overrides();
    assert_eq!((&all["disableAllHooks"], &all["apiKeyHelper"]), (&true.into(), &"".into()));
    for (name, value) in [("KEPT", "mine"), ("BASH_ENV", ""), ("BASH_FUNC_ls%%", "")] {
        assert_eq!(all["env"][name], value, "{name}: {all}");
    }
    let text = fs::read_to_string(layer).unwrap();
    assert!(text.contains("--setting-sources project --settings \"$settings\""), "the agent gets them");
}

/// A contract without what each one needs.
fn wrong_contract() -> String {
    answer(&CONTRACT.replace(r#""criteria":["it says hello"]"#, r#""criteria":[]"#))
}

#[test]
fn after_two_wrong_contracts_running_it_again_does_not_call_the_agent() {
    let w = World::new("run-wrong-twice");
    w.agent(&wrong_contract(), "exit 1");
    for _ in 0..3 {
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!((code, w.log().as_str()), (Some(3), "plan plan"), "{text}");
        assert!(text.contains("the contract came out wrong twice: "), "{text}");
        assert!(text.contains("approve it again, or start over with: gaia run 7 --restart"), "{text}");
    }
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("State: waiting (plan)") && status.contains("plan 2: failed"), "{status}");
    assert!(!status.contains("plan 3"), "{status}");

    // What the message says gives new attempts: another text, approved, or --restart.
    let issue = ISSUE.replace("Say hello in hello.txt.", "Say hello in hello.txt, once.");
    w.write("gh/issue.json", &issue);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(3), "plan plan plan plan"), "{text}");
    w.agent(&answer(CONTRACT), &format!("echo hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7", "--restart"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan plan plan plan plan execute"), "{text}");
}

/// A project that protects `scripts/` and is asked about it at the merge, or only when the task says so. The agent also
/// writes these files.
fn protecting(name: &str, option: &str, files: &[&str]) -> World {
    let w = World::new(name);
    w.write("repo/gaia.toml", &format!("checks = [\"sh check.sh\"]\nprotected = [\"scripts/\"]\n{option}"));
    w.commit("chore: protect the scripts");
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, &format!("{:?}", [&["hello.txt"], files].concat()));
    let write = |f: &&str| format!("mkdir -p \"$(dirname {f})\"; echo 'ask_protected = \"merge\"' >> {f}\n");
    let write = files.iter().map(write).collect::<String>();
    w.agent(&answer(&contract), &format!("echo hello > hello.txt\n{write}{}", answer(REPORT)));
    w
}

const AT_THE_MERGE: &str = "ask_protected = \"merge\"\n";

#[test]
fn without_the_option_on_the_base_branch_every_protected_file_waits_before_it_is_sent() {
    for (name, option) in [("default", ""), ("sending", "ask_protected = \"sending\"\n")] {
        let w = protecting(&format!("run-ask-{name}"), option, &["scripts/a.sh"]);
        let (code, text) = w.gaia(&["run", "7"]);
        assert!(code == Some(3) && text.contains("touches protected files: scripts/a.sh. Send it?"), "{text}");
        assert_eq!(w.branches(), "main");
        w.gaia(&["answer", "7", "yes"]);
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!(code, Some(0), "{text}");
        assert!(w.read("gh/body").starts_with("It says hello now."), "without a mark");
    }
    // The task turns it on for itself.
    let w = protecting("run-ask-itself", "", &["gaia.toml", "scripts/a.sh"]);
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains("touches protected files: gaia.toml, scripts/a.sh. Send it?"), "{text}");
    assert_eq!(w.branches(), "main");
}

#[test]
fn with_the_option_a_file_of_the_project_goes_straight_to_a_marked_pull_request() {
    let w = protecting("run-merge", AT_THE_MERGE, &["scripts/a.sh"]);
    w.write("gh/checks", &checks(&[("checks", "pass"), ("protected", "fail")]));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "the agent is not called for it: {text}");
    for part in
        ["wait for you at the merge: scripts/a.sh", "CI passed: 1 check(s)", "add the label `protected-approved`"]
    {
        assert!(text.contains(part), "{part}\n{text}");
    }
    let body = w.read("gh/body");
    let (top, rest) = body.split_once("\n<!-- end of protected files -->\n\n").unwrap();
    assert!(top.starts_with("<!-- gaia: protected files -->\n") && top.ends_with("\n\n- `scripts/a.sh`"), "{body}");
    assert!(rest.starts_with("It says hello now.\n\nCloses #7."), "{body}");
    assert!(body.contains("**high** (expected: low)"), "{body}");
    // The fake GitHub refuses any other command, such as a merge.
    assert!(!w.read("gh/pr").contains("label") && !w.path("gh/edits").exists(), "{}", w.read("gh/pr"));
}

#[test]
fn with_the_option_a_file_of_the_fixed_list_still_waits_before_it_is_sent() {
    let w = protecting("run-merge-fixed", AT_THE_MERGE, &["AGENTS.md", "scripts/a.sh"]);
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains("touches protected files: AGENTS.md. Send it?"), "{text}");
    assert_eq!(w.branches(), "main");
    w.gaia(&["answer", "7", "yes"]);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute"), "{text}");
    let top = w.read("gh/body").split_once("<!-- end").unwrap().0.to_string();
    assert!(top.contains("- `scripts/a.sh`") && !top.contains("AGENTS.md"), "{top}");
}

#[test]
fn with_the_option_a_secret_in_a_protected_file_is_still_not_sent() {
    let w = protecting("run-merge-secret", AT_THE_MERGE, &["scripts/a.sh"]);
    let key = ["gh", "p_", &"a1".repeat(18)].concat();
    let write = format!("echo hello > hello.txt; mkdir -p scripts; echo {key} > scripts/a.sh\n{}", answer(REPORT));
    w.agent(&answer(&CONTRACT.replace("hello.txt", "hello.txt\",\"scripts/a.sh")), &write);
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(4) && !text.contains(&key), "{text}");
    assert_eq!(w.branches(), "main");
}

#[test]
fn a_correction_after_ci_is_about_the_other_checks_and_is_marked_before_it_is_sent() {
    let w = protecting("run-merge-fix", AT_THE_MERGE, &["scripts/a.sh"]);
    w.write("gh/checks", &checks(&[("checks", "fail"), ("protected", "fail")]));
    w.write("gh/checks-next", &checks(&[("checks", "pass"), ("protected", "fail")]));
    // Only the correction touches the protected file, and the connection fails when its text is sent.
    let write = "if [ -e hello.txt ]; then mkdir -p scripts; echo x > scripts/a.sh; touch \"$W/gh/no-edit\"; fi";
    let both = CONTRACT.replace("hello.txt", "hello.txt\",\"scripts/a.sh");
    w.agent(&answer(&both), &format!("{write}\necho hello > hello.txt\n{}", answer(REPORT)));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(1), "plan execute execute"), "{text}");
    assert!(w.git("origin.git", &["ls-tree", BRANCH, "scripts"]).is_empty(), "not without the mark");

    fs::remove_file(w.path("gh/no-edit")).unwrap();
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, w.log().as_str()), (Some(0), "plan execute execute"), "{text}");
    assert!(!w.git("origin.git", &["ls-tree", BRANCH, "scripts"]).is_empty());
    assert!(w.read("gh/body").starts_with("<!-- gaia: protected files -->\n"), "{}", w.read("gh/body"));
}

#[test]
fn a_check_called_protected_is_an_ordinary_one_without_the_mark() {
    for (name, option) in [("off", ""), ("on", AT_THE_MERGE)] {
        let w = protecting(&format!("run-unmarked-{name}"), option, &[]);
        w.write("gh/checks", &checks(&[("protected", "fail")]));
        let (code, text) = w.gaia(&["run", "7"]);
        assert!(code != Some(0) && text.contains("CI failed: protected"), "{text}");
        assert!(w.log().starts_with("plan execute execute"), "{}", w.log());
    }
}

#[test]
fn the_log_of_the_approval_check_does_not_go_to_the_agent() {
    let w = protecting("run-merge-log", AT_THE_MERGE, &["scripts/a.sh"]);
    w.write("gh/checks", &checks(&[("checks", "fail"), ("protected", "fail")]));
    w.gaia(&["run", "7"]);
    let request = fs::read_to_string(w.runs(false).pop().unwrap().join("request.md")).unwrap();
    assert!(request.contains("CI check `checks` failed") && !request.contains("CI check `protected`"), "{request}");
}

#[test]
fn the_missing_approval_never_looks_like_a_ci_that_passed() {
    // It is the only one that is required, and the others still count.
    let only =
        r#"[{"type":"required_status_checks","parameters":{"required_status_checks":[{"context":"protected"}]}}]"#;
    let w = protecting("run-merge-early", AT_THE_MERGE, &["scripts/a.sh"]);
    w.write("gh/rules", only);
    let early = checks(&[("protected", "fail")]);
    let pending = checks(&[("protected", "fail"), ("checks", "pending")]);
    let end = checks(&[("protected", "fail"), ("checks", "pass")]);
    w.write("gh/checks", &format!("{early}\n{early}\n{pending}\n{end}\n"));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, looks(&w)), (Some(0), 4), "{text}");
    assert!(text.contains("CI passed: 1 check(s)") && text.contains("Only `protected` did not pass"), "{text}");

    // No other one ever shows up.
    let w = protecting("run-merge-alone", AT_THE_MERGE, &["scripts/a.sh"]);
    w.write("gh/checks", &early);
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(3) && text.contains("no CI check showed up") && !text.contains("CI passed"), "{text}");
    let w = protecting("run-merge-no-ci", &format!("{AT_THE_MERGE}allow_no_ci_checks = true\n"), &["scripts/a.sh"]);
    w.write("gh/checks", &early);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, looks(&w)), (Some(0), 7), "{text}");
    assert!(text.contains("No CI check to wait for") && text.contains("Only `protected` did not pass"), "{text}");
}

#[test]
fn the_approval_that_passed_is_not_a_ci_that_passed() {
    // With the label, and in a pull request without protected files.
    for (name, files) in [("approved", &["scripts/a.sh"][..]), ("unmarked", &[])] {
        for bucket in ["pass", "skipping"] {
            let w = protecting(&format!("run-merge-{name}-{bucket}"), AT_THE_MERGE, files);
            w.write("gh/checks", &checks(&[("protected", bucket)]));
            let (code, text) = w.gaia(&["run", "7"]);
            assert!(code == Some(3) && text.contains("no CI check showed up") && !text.contains("CI passed"), "{text}");
            w.write("gh/checks", &checks(&[("protected", bucket), ("checks", "pass")]));
            let (code, text) = w.gaia(&["run", "7"]);
            assert!(code == Some(0) && text.contains("CI passed: 1 check(s)"), "{text}");
        }
    }
    let w = protecting("run-merge-pass-no-ci", &format!("{AT_THE_MERGE}allow_no_ci_checks = true\n"), &[]);
    w.write("gh/checks", &checks(&[("protected", "pass")]));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!((code, looks(&w)), (Some(0), 7), "{text}");
    assert!(text.contains("No CI check to wait for") && !text.contains("did not pass"), "{text}");
    // Without the option, it is a check like any other.
    let w = protecting("run-merge-pass-off", "", &[]);
    w.write("gh/checks", &checks(&[("protected", "pass")]));
    let (code, text) = w.gaia(&["run", "7"]);
    assert!(code == Some(0) && text.contains("CI passed: 1 check(s)"), "{text}");
}
