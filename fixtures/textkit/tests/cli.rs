use std::io::Write;
use std::process::{Command, Stdio};

fn textkit(args: &[&str], input: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_textkit"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn wrap_prints_one_line_per_wrapped_line() {
    assert_eq!(textkit(&["wrap", "7"], "aaa bbb ccc"), "aaa bbb\nccc\n");
}

#[test]
fn slug_prints_the_slug_of_the_input() {
    assert_eq!(textkit(&["slug"], "Hello, World!\n"), "hello-world\n");
}

#[test]
fn stats_prints_lines_words_and_chars() {
    assert_eq!(textkit(&["stats"], "one two\nthree"), "2 3 13\n");
}
