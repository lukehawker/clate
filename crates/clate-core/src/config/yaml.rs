//! Writing small pieces of YAML: keys and values, quoted only when they'd
//! otherwise read as something else.

use crate::fields::parse_number;

/// A key, or a field name: plain if it's letters, digits, `_` and `-`.
pub(crate) fn key(key: &str) -> String {
    if !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        key.to_string()
    } else {
        quoted(key)
    }
}

/// Text that must read back as text: quoted if it would read as a number,
/// a boolean or nothing.
pub(crate) fn text(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '/'))
        && !text.starts_with([' ', '-', '.'])
        && !text.ends_with(' ')
        && !is_null(text)
        && !text.eq_ignore_ascii_case("true")
        && !text.eq_ignore_ascii_case("false")
        && parse_number(text).is_none();
    if plain {
        text.to_string()
    } else {
        quoted(text)
    }
}

/// A value in a filter, which reads numbers and booleans as they're
/// written, so only text YAML can't read plainly is quoted: `+7d`, `10.50`
/// and `in progress` aren't.
pub(crate) fn value(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '/' | '+'))
        && !text.starts_with(' ')
        && !text.ends_with(' ')
        && text != "-"
        && !text.starts_with("- ")
        && !is_null(text);
    if plain {
        text.to_string()
    } else {
        quoted(text)
    }
}

/// Text that reads as nothing at all: `null` and `~`.
fn is_null(text: &str) -> bool {
    text == "~" || text.eq_ignore_ascii_case("null")
}

pub(crate) fn quoted(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}
