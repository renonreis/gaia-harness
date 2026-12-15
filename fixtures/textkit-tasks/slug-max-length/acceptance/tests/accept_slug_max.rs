use textkit::slug::slugify_max;

#[test]
fn a_slug_shorter_than_the_limit_is_unchanged() {
    assert_eq!(slugify_max("Hello, World!", 20), "hello-world");
}

#[test]
fn a_longer_slug_is_cut_at_the_limit() {
    assert_eq!(slugify_max("Hello, World!", 8), "hello-wo");
}

#[test]
fn the_cut_never_leaves_a_hyphen_at_the_end() {
    assert_eq!(slugify_max("Hello, World!", 6), "hello");
    assert_eq!(slugify_max("a-b-c", 2), "a");
}

#[test]
fn a_limit_of_zero_gives_an_empty_slug() {
    assert_eq!(slugify_max("Hello", 0), "");
}
