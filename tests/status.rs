mod common;
mod world;

use world::World;

#[test]
fn without_tasks_the_commands_say_so_and_do_nothing() {
    let w = World::new("status-empty");
    let (code, text) = w.gaia(&["status"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("No tasks yet. Start one with: gaia run <issue>"), "{text}");
    for args in [&["status", "7"][..], &["answer", "7", "yes"], &["correct", "7", "a", "--why", "b"], &["cancel", "7"]]
    {
        let (code, text) = w.gaia(args);
        assert_eq!(code, Some(1), "{args:?}: {text}");
        assert!(text.contains("there is no task for issue #7"), "{args:?}: {text}");
    }
}

#[test]
fn outside_a_project_the_error_is_clear() {
    let w = World::new("status-outside");
    let output = w.command(&["status", "7"]).current_dir("/").output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("git rev-parse failed"));
}
