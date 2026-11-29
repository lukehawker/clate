//! Colours, styles and themes.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Deserialize;
use serde::de::{self, Deserializer, MapAccess, Visitor};

use super::de::{did_you_mean, error_with_help};
use super::{Config, Theme};

/// A colour: a terminal colour, a hex value, or the terminal's own colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    /// The terminal's own colour.
    Reset,
    /// One of the 16 terminal colours, numbered as in ANSI: 0 is black, 8 is
    /// bright black.
    Ansi(u8),
    Rgb(u8, u8, u8),
}

const COLOR_NAMES: [(&str, u8); 16] = [
    ("black", 0),
    ("red", 1),
    ("green", 2),
    ("yellow", 3),
    ("blue", 4),
    ("magenta", 5),
    ("cyan", 6),
    ("white", 7),
    ("bright-black", 8),
    ("bright-red", 9),
    ("bright-green", 10),
    ("bright-yellow", 11),
    ("bright-blue", 12),
    ("bright-magenta", 13),
    ("bright-cyan", 14),
    ("bright-white", 15),
];

/// Other names for colours.
const COLOR_ALIASES: [(&str, u8); 2] = [("gray", 8), ("grey", 8)];

const COLOR_HELP: &str = "a colour is a terminal colour name (black, red, green, yellow, blue, magenta, \
     cyan, white, gray, or bright- in front of any of them), a hex value like \"#ff9e64\" \
     (in quotes, because # starts a comment in YAML), or reset";

impl FromStr for Color {
    type Err = String;

    fn from_str(s: &str) -> Result<Color, String> {
        let lower = s.trim().to_ascii_lowercase();
        if lower == "reset" {
            return Ok(Color::Reset);
        }
        if let Some(hex) = lower.strip_prefix('#') {
            let valid = hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit());
            let byte = |i: usize| {
                hex.get(i..i + 2)
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
            };
            return match (valid, byte(0), byte(2), byte(4)) {
                (true, Some(r), Some(g), Some(b)) => Ok(Color::Rgb(r, g, b)),
                _ => Err(format!(
                    "`{s}` isn't a colour: hex colours have 6 digits, like #ff9e64"
                )),
            };
        }
        let found = COLOR_NAMES
            .iter()
            .chain(COLOR_ALIASES.iter())
            .find(|(name, _)| *name == lower);
        match found {
            Some((_, n)) => Ok(Color::Ansi(*n)),
            None => {
                let names = COLOR_NAMES
                    .iter()
                    .chain(COLOR_ALIASES.iter())
                    .map(|(n, _)| *n);
                Err(match did_you_mean(&lower, names) {
                    Some(close) => format!("unknown colour `{s}` (did you mean `{close}`?)"),
                    None => format!("unknown colour `{s}`"),
                })
            }
        }
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Color::Reset => f.write_str("reset"),
            Color::Ansi(n) => {
                let name = COLOR_NAMES
                    .iter()
                    .find(|(_, i)| i == n)
                    .map_or("reset", |(name, _)| name);
                f.write_str(name)
            }
            Color::Rgb(r, g, b) => write!(f, "#{r:02x}{g:02x}{b:02x}"),
        }
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ColorVisitor;
        impl Visitor<'_> for ColorVisitor {
            type Value = Color;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a colour")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Color, E> {
                v.parse()
                    .map_err(|m: String| error_with_help(&m, COLOR_HELP))
            }
        }
        deserializer.deserialize_str(ColorVisitor)
    }
}

impl JsonSchema for Color {
    fn schema_name() -> Cow<'static, str> {
        "Color".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let names: Vec<&str> = std::iter::once("reset")
            .chain(COLOR_NAMES.iter().map(|(n, _)| *n))
            .chain(COLOR_ALIASES.iter().map(|(n, _)| *n))
            .collect();
        json_schema!({
            "description": "A terminal colour name, a hex value like \"#ff9e64\", or `reset` for the terminal's own colour.",
            "anyOf": [
                { "type": "string", "enum": names },
                { "type": "string", "pattern": "^#[0-9a-fA-F]{6}$" }
            ]
        })
    }
}

/// A style: colours and text attributes. Attributes that aren't set are
/// left as they are.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Style {
    /// Text colour.
    pub fg: Option<Color>,
    /// Background colour.
    pub bg: Option<Color>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub dim: Option<bool>,
    /// Swap the text and background colours.
    pub reversed: Option<bool>,
}

/// A theme slot: a colour, or a style. A colour on its own sets the
/// background for `bg` and `selection`, and the text colour for the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeSlot {
    Color(Color),
    Style(Style),
}

impl<'de> Deserialize<'de> for ThemeSlot {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SlotVisitor;
        impl<'de> Visitor<'de> for SlotVisitor {
            type Value = ThemeSlot;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a colour, or a style like `{ fg: red, bold: true }`")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<ThemeSlot, E> {
                v.parse()
                    .map(ThemeSlot::Color)
                    .map_err(|m: String| error_with_help(&m, COLOR_HELP))
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<ThemeSlot, A::Error> {
                Style::deserialize(de::value::MapAccessDeserializer::new(map)).map(ThemeSlot::Style)
            }
        }
        deserializer.deserialize_any(SlotVisitor)
    }
}

impl JsonSchema for ThemeSlot {
    fn schema_name() -> Cow<'static, str> {
        "ThemeSlot".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "A colour, or a style like `{ fg: red, bold: true }`. A colour on its own sets the background for `bg` and `selection`, and the text colour for the others.",
            "anyOf": [generator.subschema_for::<Color>(), generator.subschema_for::<Style>()]
        })
    }
}

/// A theme with every slot set, after following `base`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedTheme {
    pub bg: ThemeSlot,
    pub fg: ThemeSlot,
    pub muted: ThemeSlot,
    pub accent: ThemeSlot,
    pub border: ThemeSlot,
    pub selection: ThemeSlot,
    pub header: ThemeSlot,
    pub error: ThemeSlot,
    pub warning: ThemeSlot,
    pub success: ThemeSlot,
}

/// Why a theme can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeError {
    /// There's no theme with this name.
    Unknown { name: String },
    /// Themes' `base`s go round in a circle.
    Cycle { names: Vec<String> },
    /// Neither the theme nor any of its bases sets this slot.
    Missing { theme: String, slot: &'static str },
}

const SLOTS: [&str; 10] = [
    "bg",
    "fg",
    "muted",
    "accent",
    "border",
    "selection",
    "header",
    "error",
    "warning",
    "success",
];

fn slot<'a>(theme: &'a Theme, name: &str) -> Option<&'a ThemeSlot> {
    match name {
        "bg" => theme.bg.as_ref(),
        "fg" => theme.fg.as_ref(),
        "muted" => theme.muted.as_ref(),
        "accent" => theme.accent.as_ref(),
        "border" => theme.border.as_ref(),
        "selection" => theme.selection.as_ref(),
        "header" => theme.header.as_ref(),
        "error" => theme.error.as_ref(),
        "warning" => theme.warning.as_ref(),
        "success" => theme.success.as_ref(),
        _ => None,
    }
}

/// Resolve a theme by name, filling in slots it doesn't set from its `base`.
pub fn resolve_theme(config: &Config, name: &str) -> Result<ResolvedTheme, ThemeError> {
    // The chain of themes, from `name` down through its bases.
    let mut chain: Vec<(&str, &Theme)> = Vec::new();
    let mut next = Some(name);
    while let Some(current) = next {
        if chain.iter().any(|(n, _)| *n == current) {
            let mut names: Vec<String> = chain.iter().map(|(n, _)| n.to_string()).collect();
            names.push(current.to_string());
            return Err(ThemeError::Cycle { names });
        }
        let theme = config
            .themes
            .get(current)
            .ok_or_else(|| ThemeError::Unknown {
                name: current.to_string(),
            })?;
        chain.push((current, theme));
        next = theme.base.as_deref();
    }

    let find = |slot_name: &'static str| -> Result<ThemeSlot, ThemeError> {
        chain
            .iter()
            .find_map(|(_, t)| slot(t, slot_name))
            .cloned()
            .ok_or_else(|| ThemeError::Missing {
                theme: name.to_string(),
                slot: slot_name,
            })
    };
    let [
        bg,
        fg,
        muted,
        accent,
        border,
        selection,
        header,
        error,
        warning,
        success,
    ] = SLOTS;
    Ok(ResolvedTheme {
        bg: find(bg)?,
        fg: find(fg)?,
        muted: find(muted)?,
        accent: find(accent)?,
        border: find(border)?,
        selection: find(selection)?,
        header: find(header)?,
        error: find(error)?,
        warning: find(warning)?,
        success: find(success)?,
    })
}
