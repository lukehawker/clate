//! Key notation in the config: `enter`, `x`, `G`, `ctrl+r`, `shift+tab`,
//! `alt+f5`. This is terminal-independent; the app maps it to its terminal
//! library's key events.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Deserialize, Deserializer, SeqAccess, Visitor};

use super::de::{did_you_mean, error_with_help};

/// A key, without modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyCode {
    /// A character key. `space` is `Char(' ')`.
    Char(char),
    Enter,
    Esc,
    Tab,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    /// A function key, `f1` to `f24`.
    F(u8),
}

/// A key with its modifiers, like `ctrl+r`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeySpec {
    pub code: KeyCode,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// One or more keys for an action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyList(pub Vec<KeySpec>);

const NAMED: [(&str, KeyCode); 15] = [
    ("enter", KeyCode::Enter),
    ("esc", KeyCode::Esc),
    ("tab", KeyCode::Tab),
    ("backspace", KeyCode::Backspace),
    ("delete", KeyCode::Delete),
    ("insert", KeyCode::Insert),
    ("home", KeyCode::Home),
    ("end", KeyCode::End),
    ("pageup", KeyCode::PageUp),
    ("pagedown", KeyCode::PageDown),
    ("up", KeyCode::Up),
    ("down", KeyCode::Down),
    ("left", KeyCode::Left),
    ("right", KeyCode::Right),
    ("space", KeyCode::Char(' ')),
];

const ALIASES: [(&str, &str); 6] = [
    ("return", "enter"),
    ("escape", "esc"),
    ("del", "delete"),
    ("ins", "insert"),
    ("pgup", "pageup"),
    ("pgdn", "pagedown"),
];

const KEY_HELP: &str = "a key is one character (`x`, `G`, `/`) or a name: enter, esc, tab, backspace, \
     delete, insert, home, end, pageup, pagedown, up, down, left, right, space, f1 to f24. \
     Modifiers go in front: `ctrl+`, `alt+`, `shift+`";

/// Why a key couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyError {
    pub message: String,
    pub help: String,
}

impl FromStr for KeySpec {
    type Err = KeyError;

    fn from_str(s: &str) -> Result<KeySpec, KeyError> {
        let error = |message: String| KeyError {
            message,
            help: KEY_HELP.to_string(),
        };
        if s.is_empty() {
            return Err(error("a key can't be empty".to_string()));
        }
        // The last part is the key; `+` itself is written `+` or `ctrl++`.
        let (mods, key) = if s == "+" {
            ("", "+")
        } else if let Some(mods) = s.strip_suffix("++") {
            (mods, "+")
        } else {
            match s.rsplit_once('+') {
                Some((mods, key)) => (mods, key),
                None => ("", s),
            }
        };
        if key.is_empty() {
            return Err(error(format!("`{s}` is missing a key after the last `+`")));
        }

        let mut spec = KeySpec {
            code: parse_code(key).ok_or_else(|| {
                let names = NAMED
                    .iter()
                    .map(|(n, _)| *n)
                    .chain(ALIASES.iter().map(|(a, _)| *a));
                let message = match did_you_mean(key, names) {
                    Some(close) => format!("unknown key `{key}` (did you mean `{close}`?)"),
                    None => format!("unknown key `{key}`"),
                };
                error(message)
            })?,
            ctrl: false,
            alt: false,
            shift: false,
        };
        for m in mods
            .split('+')
            .filter(|m| !mods.is_empty() || !m.is_empty())
        {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => spec.ctrl = true,
                "alt" | "option" | "meta" => spec.alt = true,
                "shift" => spec.shift = true,
                "" => return Err(error(format!("`{s}` has an empty modifier"))),
                other => return Err(error(format!("unknown modifier `{other}` in `{s}`"))),
            }
        }
        Ok(spec)
    }
}

fn parse_code(key: &str) -> Option<KeyCode> {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(KeyCode::Char(c));
    }
    let lower = key.to_ascii_lowercase();
    let name = ALIASES
        .iter()
        .find(|(alias, _)| *alias == lower)
        .map_or(lower.as_str(), |(_, name)| name);
    if let Some((_, code)) = NAMED.iter().find(|(n, _)| *n == name) {
        return Some(*code);
    }
    let n: u8 = name.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&n).then_some(KeyCode::F(n))
}

impl fmt::Display for KeySpec {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.ctrl {
            f.write_str("ctrl+")?;
        }
        if self.alt {
            f.write_str("alt+")?;
        }
        if self.shift {
            f.write_str("shift+")?;
        }
        match self.code {
            KeyCode::Char(' ') => f.write_str("space"),
            KeyCode::Char(c) => write!(f, "{c}"),
            KeyCode::F(n) => write!(f, "f{n}"),
            code => {
                let name = NAMED
                    .iter()
                    .find(|(_, c)| *c == code)
                    .map_or("?", |(n, _)| n);
                f.write_str(name)
            }
        }
    }
}

impl fmt::Display for KeyList {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let keys: Vec<String> = self.0.iter().map(ToString::to_string).collect();
        f.write_str(&keys.join(", "))
    }
}

impl<'de> Deserialize<'de> for KeySpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyVisitor;
        impl Visitor<'_> for KeyVisitor {
            type Value = KeySpec;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a key, like `enter` or `ctrl+r`")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<KeySpec, E> {
                v.parse()
                    .map_err(|e: KeyError| error_with_help(&e.message, &e.help))
            }
        }
        deserializer.deserialize_str(KeyVisitor)
    }
}

impl<'de> Deserialize<'de> for KeyList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ListVisitor;
        impl<'de> Visitor<'de> for ListVisitor {
            type Value = KeyList;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a key, or a list of keys")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<KeyList, E> {
                v.parse()
                    .map(|k| KeyList(vec![k]))
                    .map_err(|e: KeyError| error_with_help(&e.message, &e.help))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<KeyList, E> {
                self.visit_str(&v.to_string())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<KeyList, A::Error> {
                let mut keys = Vec::new();
                while let Some(key) = seq.next_element()? {
                    keys.push(key);
                }
                Ok(KeyList(keys))
            }
        }
        deserializer.deserialize_any(ListVisitor)
    }
}

impl JsonSchema for KeyList {
    fn schema_name() -> Cow<'static, str> {
        "KeyList".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let key = json_schema!({
            "type": "string",
            "description": "A key: one character, or a name like `enter`, with optional `ctrl+`, `alt+` or `shift+` in front."
        });
        json_schema!({
            "description": "A key, or a list of keys.",
            "anyOf": [key, { "type": "array", "items": key }]
        })
    }
}
