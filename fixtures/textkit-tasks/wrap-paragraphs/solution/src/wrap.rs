/// Wraps `text` into lines of at most `width` characters, breaking only
/// between words. Words are separated by whitespace. A word longer than
/// `width` stays whole on a line of its own.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if line.is_empty() {
            line.push_str(word);
        } else if line.len() + 1 + word.len() <= width {
            line.push(' ');
            line.push_str(word);
        } else {
            lines.push(std::mem::take(&mut line));
            line.push_str(word);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Wraps each paragraph of `text` with [`wrap`]. Paragraphs are separated by
/// one or more blank lines; the result has one empty string between two
/// paragraphs and none at either end.
pub fn wrap_paragraphs(text: &str, width: usize) -> Vec<String> {
    let mut wrapped = Vec::new();
    let mut paragraph = String::new();
    for line in text.lines().chain(std::iter::once("")) {
        if line.trim().is_empty() {
            if !paragraph.is_empty() {
                if !wrapped.is_empty() {
                    wrapped.push(String::new());
                }
                wrapped.extend(wrap(&paragraph, width));
                paragraph.clear();
            }
        } else {
            if !paragraph.is_empty() {
                paragraph.push(' ');
            }
            paragraph.push_str(line);
        }
    }
    wrapped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaks_between_words() {
        assert_eq!(wrap("aaa bbb ccc", 7), ["aaa bbb", "ccc"]);
    }

    #[test]
    fn a_long_word_stays_whole() {
        assert_eq!(wrap("a bbbbbbbb c", 3), ["a", "bbbbbbbb", "c"]);
    }

    #[test]
    fn empty_text_has_no_lines() {
        assert!(wrap("  \n ", 10).is_empty());
    }
}
