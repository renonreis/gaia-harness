mod common;
mod world;

use world::World;

#[test]
fn without_tasks_the_commands_say_so_and_do_nothing() {
    let w = World::new("status-empty");
    let (code, text) = w.gaia(&["status"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("No tasks yet. Start one with: gaia run <issue>"), "{text}");
    for args in [&["answer", "7", "yes"][..], &["correct", "7", "a", "--why", "b"], &["cancel", "7"]] {
        let (code, text) = w.gaia(args);
        assert_eq!(code, Some(1), "{args:?}: {text}");
        assert!(text.contains("there is no task for issue #7"), "{args:?}: {text}");
        assert!(!text.contains("Start one with"), "{args:?}: {text}");
    }
}

#[test]
fn status_of_an_issue_without_a_task_says_how_to_start_one() {
    let w = World::new("status-missing");
    let (code, text) = w.gaia(&["status", "99"]);
    assert_eq!(code, Some(1), "{text}");
    let expected = "there is no task for issue #99 in this project. Start one with: gaia run 99";
    assert!(text.contains(expected), "{text}");
    // It only suggests: nothing was started and the agent was never called.
    let (_, text) = w.gaia(&["status"]);
    assert!(text.contains("No tasks yet."), "{text}");
    assert!(!w.path("log").exists());
}

#[test]
fn outside_a_project_the_error_is_clear() {
    let w = World::new("status-outside");
    let output = w.command(&["status", "7"]).current_dir("/").output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("git rev-parse failed"));
}
