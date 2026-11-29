//! Dates in the file (`YYYY-MM-DD`) and in filters and defaults, where they
//! can also be relative to today: `today`, `+7d`, `-2w`, `+1m`, `+1y`.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use jiff::civil::Date;
use jiff::{Span, ToSpan};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Deserialize, Deserializer, Visitor};

use crate::config::error_with_help;

/// A date, or a date relative to today.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateExpr {
    Date(Date),
    /// Today, plus or minus some days, weeks, months or years.
    Relative {
        amount: i32,
        unit: DateUnit,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateUnit {
    Day,
    Week,
    Month,
    Year,
}

impl DateUnit {
    fn letter(self) -> char {
        match self {
            DateUnit::Day => 'd',
            DateUnit::Week => 'w',
            DateUnit::Month => 'm',
            DateUnit::Year => 'y',
        }
    }
}

pub const DATE_HELP: &str =
    "a date is YYYY-MM-DD, or relative to today: today, yesterday, tomorrow, +7d, -2w, +1m, +1y";

/// Parse a date written `YYYY-MM-DD`, and nothing else.
pub fn parse_date(text: &str) -> Option<Date> {
    let b = text.as_bytes();
    let shape = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !shape {
        return None;
    }
    text.parse::<Date>().ok()
}

/// Today's date in the local time zone.
pub fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

impl DateExpr {
    /// The date this stands for, given today's date. `None` if it's out of
    /// range.
    pub fn resolve(self, today: Date) -> Option<Date> {
        match self {
            DateExpr::Date(d) => Some(d),
            DateExpr::Relative { amount, unit } => {
                let n = i64::from(amount);
                let span: Span = match unit {
                    DateUnit::Day => n.days(),
                    DateUnit::Week => n.weeks(),
                    DateUnit::Month => n.months(),
                    DateUnit::Year => n.years(),
                };
                today.checked_add(span).ok()
            }
        }
    }
}

impl FromStr for DateExpr {
    type Err = String;

    fn from_str(s: &str) -> Result<DateExpr, String> {
        let text = s.trim();
        let relative = |amount, unit| Ok(DateExpr::Relative { amount, unit });
        match text.to_ascii_lowercase().as_str() {
            "today" => return relative(0, DateUnit::Day),
            "yesterday" => return relative(-1, DateUnit::Day),
            "tomorrow" => return relative(1, DateUnit::Day),
            _ => {}
        }
        if let Some(date) = parse_date(text) {
            return Ok(DateExpr::Date(date));
        }
        let bad = || format!("`{s}` isn't a date");
        let unit = match text.chars().last() {
            Some('d' | 'D') => DateUnit::Day,
            Some('w' | 'W') => DateUnit::Week,
            Some('m' | 'M') => DateUnit::Month,
            Some('y' | 'Y') => DateUnit::Year,
            _ => return Err(bad()),
        };
        let number = &text[..text.len() - 1];
        let digits = number.strip_prefix(['+', '-']).unwrap_or(number);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        let amount: i32 = number.parse().map_err(|_| bad())?;
        relative(amount, unit)
    }
}

impl fmt::Display for DateExpr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            DateExpr::Date(d) => write!(f, "{d}"),
            DateExpr::Relative { amount: 0, .. } => f.write_str("today"),
            DateExpr::Relative { amount, unit } => write!(f, "{amount:+}{}", unit.letter()),
        }
    }
}

impl<'de> Deserialize<'de> for DateExpr {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct DateVisitor;
        impl Visitor<'_> for DateVisitor {
            type Value = DateExpr;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a date")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<DateExpr, E> {
                v.parse()
                    .map_err(|m: String| error_with_help(&m, DATE_HELP))
            }
        }
        deserializer.deserialize_str(DateVisitor)
    }
}

impl JsonSchema for DateExpr {
    fn schema_name() -> Cow<'static, str> {
        "DateExpr".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "A date (YYYY-MM-DD), or a date relative to today: today, yesterday, tomorrow, +7d, -2w, +1m, +1y.",
            "type": "string"
        })
    }
}
