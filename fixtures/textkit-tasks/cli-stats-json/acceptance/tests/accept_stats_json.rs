use std::io::Write;
use std::process::{Command, Stdio};

fn textkit(args: &[&str], input: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_textkit"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn the_json_flag_prints_one_json_object() {
    let printed = textkit(&["stats", "--json"], "one two\nthree");
    assert_eq!(printed, "{\"lines\":2,\"words\":3,\"chars\":13}\n");
}

#[test]
fn without_the_flag_the_output_is_unchanged() {
    assert_eq!(textkit(&["stats"], "one two\nthree"), "2 3 13\n");
}
