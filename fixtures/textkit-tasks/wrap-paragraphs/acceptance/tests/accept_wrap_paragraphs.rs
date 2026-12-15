use textkit::wrap::wrap_paragraphs;

#[test]
fn paragraphs_are_wrapped_apart_with_one_empty_line_between() {
    let wrapped = wrap_paragraphs("aaa bbb ccc\n\nddd eee", 7);
    assert_eq!(wrapped, ["aaa bbb", "ccc", "", "ddd eee"]);
}

#[test]
fn the_lines_of_a_paragraph_are_joined() {
    assert_eq!(wrap_paragraphs("aaa\nbbb\n\nccc", 7), ["aaa bbb", "", "ccc"]);
}

#[test]
fn several_blank_or_whitespace_lines_separate_once() {
    assert_eq!(wrap_paragraphs("aaa\n\n \t\n\nbbb", 7), ["aaa", "", "bbb"]);
}

#[test]
fn blank_lines_at_the_ends_add_nothing() {
    assert_eq!(wrap_paragraphs("\n\naaa\n\n", 7), ["aaa"]);
}

#[test]
fn empty_text_gives_an_empty_result() {
    assert!(wrap_paragraphs("", 7).is_empty());
    assert!(wrap_paragraphs(" \n\n ", 7).is_empty());
}
