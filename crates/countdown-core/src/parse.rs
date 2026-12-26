//! The custom time format: `ss`, `mm,ss` or `hh,mm,ss`.

use serde::Serialize;

/// Largest value a single time box can hold.
pub const BOX_MAX: u64 = 99;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Hms {
    pub hours: u32,
    pub minutes: u32,
    pub seconds: u32,
}

impl Hms {
    pub fn total_seconds(self) -> u64 {
        u64::from(self.hours) * 3600 + u64::from(self.minutes) * 60 + u64::from(self.seconds)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// Nothing was entered, which cancels the input.
    Empty,
    Format,
    Zero,
    TooLong,
}

impl ParseError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Empty => "",
            Self::Format => "Invalid format. Examples: 30 = 30s, 30,10 = 30m10s, 1,30,0 = 1h30m.",
            Self::Zero => "Duration must be greater than zero.",
            Self::TooLong => "Duration is too long. The most is 99 hours.",
        }
    }
}

/// Parses a typed or pasted time into the values of the three boxes.
///
/// Fields are kept as written when each fits in a box, so `90` stays 90 seconds.
/// Larger fields are carried into minutes and hours.
pub fn parse_time(text: &str) -> Result<Hms, ParseError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ParseError::Empty);
    }
    let replaced = text.replace(['/', ':'], ",");
    let cleaned = replaced.trim_end_matches(['-', 's']).trim();
    let mut fields: Vec<&str> = cleaned.split(',').map(str::trim).collect();
    let leading = fields
        .iter()
        .take(fields.len() - 1)
        .take_while(|f| f.is_empty())
        .count();
    fields.drain(..leading);

    if fields.len() > 3 || !fields.iter().all(|f| f.bytes().all(|b| b.is_ascii_digit())) {
        return Err(ParseError::Format);
    }

    let mut values = [0u64; 3];
    let offset = 3 - fields.len();
    for (slot, field) in values[offset..].iter_mut().zip(&fields) {
        if !field.is_empty() {
            *slot = field.parse().map_err(|_| ParseError::TooLong)?;
        }
    }

    let [hours, minutes, seconds] = values;
    let total = hours
        .checked_mul(3600)
        .and_then(|h| h.checked_add(minutes.checked_mul(60)?))
        .and_then(|t| t.checked_add(seconds))
        .ok_or(ParseError::TooLong)?;
    if total == 0 {
        return Err(ParseError::Zero);
    }
    if values.iter().all(|&v| v <= BOX_MAX) {
        return Ok(boxes(hours, minutes, seconds));
    }
    if total / 3600 > BOX_MAX {
        return Err(ParseError::TooLong);
    }
    Ok(boxes(total / 3600, total / 60 % 60, total % 60))
}

fn boxes(hours: u64, minutes: u64, seconds: u64) -> Hms {
    // Every caller has checked that the values are at most BOX_MAX.
    Hms {
        hours: hours as u32,
        minutes: minutes as u32,
        seconds: seconds as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(text: &str) -> Result<u64, ParseError> {
        parse_time(text).map(Hms::total_seconds)
    }

    #[test]
    fn prd_table() {
        for (text, seconds) in [
            ("30", 30),
            ("30s", 30),
            ("30,10", 1810),
            ("1:30:0", 5400),
            ("33,", 1980),
            ("1,,", 3600),
            (",,33", 33),
        ] {
            assert_eq!(total(text), Ok(seconds), "{text:?}");
        }
        assert_eq!(total("0"), Err(ParseError::Zero));
        assert_eq!(total("abc"), Err(ParseError::Format));
        assert_eq!(total("1,2,3,4"), Err(ParseError::Format));
    }

    #[test]
    fn separators_suffixes_and_blanks() {
        for (text, seconds) in [
            ("1/30/0", 5400),
            (" 1 , 30 , 0 ", 5400),
            ("30ss-", 30),
            ("10 s", 10),
            (",33,", 1980),
            ("33,,", 118_800),
            ("1,30,0s", 5400),
        ] {
            assert_eq!(total(text), Ok(seconds), "{text:?}");
        }
    }

    #[test]
    fn rejects_bad_input() {
        for text in [
            "1 30", "-5", "+5", "3s0", "1,,,", "1.5", "\u{b2}", "\u{663}0", "1h",
        ] {
            assert_eq!(total(text), Err(ParseError::Format), "{text:?}");
        }
        for text in ["-", "s", ",", ",,", "0,0,0"] {
            assert_eq!(total(text), Err(ParseError::Zero), "{text:?}");
        }
        assert_eq!(total(""), Err(ParseError::Empty));
        assert_eq!(total("   "), Err(ParseError::Empty));
    }

    #[test]
    fn values_above_59_and_box_limits() {
        assert_eq!(parse_time("90"), Ok(boxes(0, 0, 90)));
        assert_eq!(parse_time("99,99,99"), Ok(boxes(99, 99, 99)));
        assert_eq!(parse_time("200"), Ok(boxes(0, 3, 20)));
        assert_eq!(parse_time("100,0"), Ok(boxes(1, 40, 0)));
        assert_eq!(total("100,0,0"), Err(ParseError::TooLong));
        assert_eq!(total("100:40:39"), Err(ParseError::TooLong));
    }

    #[test]
    fn overflow_is_an_error() {
        assert_eq!(total("99999999999999999999999"), Err(ParseError::TooLong));
        assert_eq!(total("18446744073709551615,0,0"), Err(ParseError::TooLong));
        assert_eq!(total("18446744073709551615,1"), Err(ParseError::TooLong));
    }
}
