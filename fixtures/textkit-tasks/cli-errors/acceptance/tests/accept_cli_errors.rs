use std::io::Write;
use std::process::{Command, Output, Stdio};

fn textkit(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_textkit"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The command may exit before reading its input, so a closed pipe is fine.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

fn assert_usage_error(args: &[&str]) {
    let output = textkit(args, "some text");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "exit code for {args:?}");
    assert!(output.stdout.is_empty(), "stdout for {args:?}");
    assert!(!stderr.trim().is_empty(), "no message on stderr for {args:?}");
    assert!(!stderr.contains("panicked"), "panicked for {args:?}: {stderr}");
}

#[test]
fn a_missing_command_is_a_usage_error() {
    assert_usage_error(&[]);
}

#[test]
fn an_unknown_command_is_a_usage_error() {
    assert_usage_error(&["shout"]);
}

#[test]
fn wrap_without_a_width_is_a_usage_error() {
    assert_usage_error(&["wrap"]);
}

#[test]
fn wrap_with_a_width_that_is_not_a_number_is_a_usage_error() {
    assert_usage_error(&["wrap", "wide"]);
}

#[test]
fn valid_commands_keep_their_output_and_exit_with_zero() {
    let slug = textkit(&["slug"], "Hello, World!\n");
    assert_eq!(slug.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&slug.stdout), "hello-world\n");

    let wrap = textkit(&["wrap", "7"], "aaa bbb ccc");
    assert_eq!(wrap.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&wrap.stdout), "aaa bbb\nccc\n");

    let stats = textkit(&["stats"], "one two\nthree");
    assert_eq!(stats.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&stats.stdout), "2 3 13\n");
}
