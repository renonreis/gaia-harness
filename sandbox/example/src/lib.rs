//! Parses short durations, such as `1h30m`, and returns the total in seconds.

use thiserror::Error;

#[derive(Debug, PartialEq, Eq, Error)]
pub enum ParseError {
    #[error("empty duration")]
    Empty,
    #[error("unknown unit: {0}")]
    Unit(char),
    #[error("missing number before {0}")]
    MissingNumber(char),
    #[error("number too large")]
    TooLarge,
}

pub fn parse(text: &str) -> Result<u64, ParseError> {
    if text.is_empty() {
        return Err(ParseError::Empty);
    }
    let mut total: u64 = 0;
    let mut number: Option<u64> = None;
    for c in text.chars() {
        if let Some(digit) = c.to_digit(10) {
            let larger = number
                .unwrap_or(0)
                .checked_mul(10)
                .and_then(|n| n.checked_add(u64::from(digit)))
                .ok_or(ParseError::TooLarge)?;
            number = Some(larger);
            continue;
        }
        let factor = match c {
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return Err(ParseError::Unit(c)),
        };
        let n = number.take().ok_or(ParseError::MissingNumber(c))?;
        total = n
            .checked_mul(factor)
            .and_then(|part| total.checked_add(part))
            .ok_or(ParseError::TooLarge)?;
    }
    Ok(total)
}
