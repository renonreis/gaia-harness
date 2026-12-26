// Not shown to the agent. Checks the behavior without relying on the test it wrote.
use duration::{ParseError, parse};

#[test]
fn number_without_unit_is_an_error() {
    for text in ["1h30", "30", "1h30m5"] {
        assert!(parse(text).is_err(), "{text} was accepted");
    }
}

#[test]
fn what_worked_still_works() {
    assert_eq!(parse("1h30m"), Ok(5400));
    assert_eq!(parse("1h30m5s"), Ok(5405));
    assert_eq!(parse("0s"), Ok(0));
    assert_eq!(parse(""), Err(ParseError::Empty));
    assert_eq!(parse("h"), Err(ParseError::MissingNumber('h')));
}
