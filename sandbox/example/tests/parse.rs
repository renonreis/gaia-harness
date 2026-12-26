use duration::{ParseError, parse};

#[test]
fn adds_up_the_units() {
    assert_eq!(parse("1h30m"), Ok(5400));
    assert_eq!(parse("45s"), Ok(45));
}

#[test]
fn rejects_invalid_text() {
    assert_eq!(parse(""), Err(ParseError::Empty));
    assert_eq!(parse("h"), Err(ParseError::MissingNumber('h')));
    assert_eq!(parse("2d"), Err(ParseError::Unit('d')));
}
