use textkit::wrap::wrap;

#[test]
fn width_is_measured_in_characters() {
    assert_eq!(wrap("ação ação", 9), ["ação ação"]);
}

#[test]
fn a_line_breaks_when_the_characters_exceed_the_width() {
    assert_eq!(wrap("ação ação ação", 9), ["ação ação", "ação"]);
}

#[test]
fn ascii_text_wraps_as_before() {
    assert_eq!(wrap("aaa bbb ccc", 7), ["aaa bbb", "ccc"]);
}
