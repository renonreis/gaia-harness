use textkit::stats::stats;

#[test]
fn empty_text_has_no_lines() {
    assert_eq!(stats("").lines, 0);
}

#[test]
fn a_newline_at_the_end_does_not_start_a_line() {
    assert_eq!(stats("a\nb\n").lines, 2);
}

#[test]
fn a_last_line_without_a_newline_counts() {
    assert_eq!(stats("a\nb").lines, 2);
}

#[test]
fn blank_lines_count() {
    assert_eq!(stats("a\n\nb\n").lines, 3);
}
