/// Turns `text` into a URL slug: ASCII letters and digits in lowercase,
/// every other run of characters replaced by a single hyphen, with no hyphen
/// at either end.
pub fn slugify(text: &str) -> String {
    let mut slug = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    slug
}

/// The slug of `text` cut to at most `max` characters. The cut never leaves
/// a hyphen at the end.
pub fn slugify_max(text: &str, max: usize) -> String {
    let mut slug: String = slugify(text).chars().take(max).collect();
    if slug.ends_with('-') {
        slug.pop();
    }
    slug
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowercases_and_joins_with_hyphens() {
        assert_eq!(slugify("Hello, World!"), "hello-world");
    }

    #[test]
    fn collapses_runs_and_trims_the_ends() {
        assert_eq!(slugify("  --A  &  B--  "), "a-b");
    }

    #[test]
    fn text_without_letters_or_digits_is_empty() {
        assert_eq!(slugify("!?"), "");
    }
}
