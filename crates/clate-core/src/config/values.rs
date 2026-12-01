//! Deserializing and describing the config types that can be written more
//! than one way, like a source that's a file name or `{ file, section }`.

use std::borrow::Cow;
use std::fmt;
use std::path::PathBuf;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Deserialize;
use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};

use super::de::error_with_help;
use super::{Color, SelectOption, SortKey, Source, SourceFiles};
use crate::parser::is_valid_key;

/// The schema for a value written as text, where numbers and booleans are
/// read as text too.
pub(crate) fn scalar_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({ "type": ["string", "number", "boolean", "null"] })
}

/// Text, or a list of it: `old.md` or `[old.md, drafts/*]`.
struct OneOrMore(Vec<String>);

impl<'de> Deserialize<'de> for OneOrMore {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OneOrMoreVisitor;
        impl<'de> Visitor<'de> for OneOrMoreVisitor {
            type Value = OneOrMore;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a name, or a list of them like `[old.md, \"drafts/*\"]`")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<OneOrMore, E> {
                Ok(OneOrMore(vec![v.to_string()]))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<OneOrMore, A::Error> {
                let mut all = Vec::new();
                while let Some(one) = seq.next_element::<String>()? {
                    all.push(one);
                }
                Ok(OneOrMore(all))
            }
        }
        deserializer.deserialize_any(OneOrMoreVisitor)
    }
}

impl<'de> Deserialize<'de> for Source {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Full {
            file: Option<PathBuf>,
            glob: Option<String>,
            exclude: Option<OneOrMore>,
            section: Option<String>,
        }

        struct SourceVisitor;
        impl<'de> Visitor<'de> for SourceVisitor {
            type Value = Source;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a file name, `{ file, section }` or `{ glob, exclude, section }`")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Source, E> {
                Ok(Source::file_source(PathBuf::from(v)))
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Source, A::Error> {
                let full = Full::deserialize(de::value::MapAccessDeserializer::new(map))?;
                if full.file.is_some() && full.exclude.is_some() {
                    return Err(error_with_help(
                        "`exclude` only goes with a `glob`",
                        "to leave files out of several, use `{ glob: \"*.md\", exclude: [old.md] }`",
                    ));
                }
                let files = match (full.file, full.glob) {
                    (Some(file), None) => SourceFiles::File(file),
                    // The folder is the config file's, filled in once it's
                    // known.
                    (None, Some(pattern)) => SourceFiles::Glob {
                        folder: PathBuf::new(),
                        pattern,
                        exclude: full.exclude.map(|e| e.0).unwrap_or_default(),
                    },
                    (Some(_), Some(_)) => {
                        return Err(error_with_help(
                            "a source has a `file` or a `glob`, not both",
                            "a glob can match one file too: `glob: notes.md`",
                        ));
                    }
                    (None, None) => {
                        return Err(error_with_help(
                            "a source needs a `file` or a `glob`",
                            "`file: notes.md` for one file, or `glob: \"notes/*.md\"` for several",
                        ));
                    }
                };
                Ok(Source {
                    files,
                    section: full.section,
                })
            }
        }
        deserializer.deserialize_any(SourceVisitor)
    }
}

impl JsonSchema for Source {
    fn schema_name() -> Cow<'static, str> {
        "Source".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Where the items come from: a Markdown file, `{ file, section }` for only the items under one heading, or `{ glob, section }` for the items of every file a glob matches. Paths are relative to the config file they're written in.",
            "anyOf": [
                { "type": "string" },
                {
                    "type": "object",
                    "properties": {
                        "file": { "type": "string", "description": "The Markdown file." },
                        "section": { "type": "string", "description": "Only items under headings with this text, including the headings below them." }
                    },
                    "required": ["file"],
                    "additionalProperties": false
                },
                {
                    "type": "object",
                    "properties": {
                        "glob": { "type": "string", "description": "The Markdown files whose paths match this glob, like `notes/**/*.md`. `*` stays within a folder, and `**` matches any number of folders. Hidden and gitignored files are skipped." },
                        "exclude": { "anyOf": [{ "type": "string" }, { "type": "array", "items": { "type": "string" } }], "description": "Globs for files to leave out, matched like `glob`: `old.md`, or a list like `[old.md, \"drafts/*\"]`." },
                        "section": { "type": "string", "description": "Only items under headings with this text, in each file, including the headings below them." }
                    },
                    "required": ["glob"],
                    "additionalProperties": false
                }
            ]
        })
    }
}

impl<'de> Deserialize<'de> for SelectOption {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Full {
            value: String,
            color: Option<Color>,
        }

        struct OptionVisitor;
        impl<'de> Visitor<'de> for OptionVisitor {
            type Value = SelectOption;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a value, or `{ value, color }`")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<SelectOption, E> {
                Ok(SelectOption {
                    value: v.to_string(),
                    color: None,
                })
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<SelectOption, E> {
                self.visit_str(&v.to_string())
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<SelectOption, E> {
                self.visit_str(&v.to_string())
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<SelectOption, E> {
                self.visit_str(&v.to_string())
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<SelectOption, A::Error> {
                let full = Full::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(SelectOption {
                    value: full.value,
                    color: full.color,
                })
            }
        }
        deserializer.deserialize_any(OptionVisitor)
    }
}

impl JsonSchema for SelectOption {
    fn schema_name() -> Cow<'static, str> {
        "SelectOption".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "An option: a value, or `{ value, color }`.",
            "anyOf": [
                { "type": ["string", "number", "boolean"] },
                {
                    "type": "object",
                    "properties": {
                        "value": { "type": ["string", "number", "boolean"] },
                        "color": generator.subschema_for::<Color>()
                    },
                    "additionalProperties": false
                }
            ]
        })
    }
}

impl std::str::FromStr for SortKey {
    type Err = String;

    fn from_str(s: &str) -> Result<SortKey, String> {
        let (field, descending) = match s.strip_prefix('-') {
            Some(rest) => (rest, true),
            None => (s.strip_prefix('+').unwrap_or(s), false),
        };
        if is_valid_key(field) {
            Ok(SortKey {
                field: field.to_string(),
                descending,
            })
        } else {
            Err(format!("`{s}` isn't a field to sort by"))
        }
    }
}

impl fmt::Display for SortKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.descending {
            f.write_str("-")?;
        }
        f.write_str(&self.field)
    }
}

impl<'de> Deserialize<'de> for SortKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SortVisitor;
        impl Visitor<'_> for SortVisitor {
            type Value = SortKey;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a field name, with a leading `-` to sort descending")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<SortKey, E> {
                v.parse().map_err(|m: String| {
                    error_with_help(&m, "write a field name, with a leading `-` to sort descending, like `-priority`")
                })
            }
        }
        deserializer.deserialize_str(SortVisitor)
    }
}

impl JsonSchema for SortKey {
    fn schema_name() -> Cow<'static, str> {
        "SortKey".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "A field name, with a leading `-` to sort descending, like `-priority`.",
            "type": "string",
            "pattern": "^[-+]?[A-Za-z][A-Za-z0-9_-]*$"
        })
    }
}
