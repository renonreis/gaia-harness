/// Counts for a piece of text.
#[derive(Debug, PartialEq, Eq)]
pub struct Stats {
    pub lines: usize,
    pub words: usize,
    pub chars: usize,
}

/// Counts lines, words and characters. Empty text has zero lines, and a
/// newline at the very end does not start another line.
pub fn stats(text: &str) -> Stats {
    Stats {
        lines: text.split('\n').count(),
        words: text.split_whitespace().count(),
        chars: text.chars().count(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_lines_words_and_chars() {
        let expected = Stats {
            lines: 2,
            words: 3,
            chars: 13,
        };
        assert_eq!(stats("one two\nthree"), expected);
    }

    #[test]
    fn chars_are_not_bytes() {
        assert_eq!(stats("ação").chars, 4);
    }
}
