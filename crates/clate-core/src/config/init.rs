//! `clate config init`: a starter config with fields guessed from a file.

use crate::dates::parse_date;
use crate::fields::{parse_bool, parse_number};
use crate::model::{Document, Item};

/// What a field looks like, from its values.
enum Guess {
    Text,
    Number,
    Date,
    Bool,
    /// Text where values repeat: a select with these options, in the order
    /// they first appear.
    Select(Vec<String>),
}

/// Write a starter `clate.yaml` for a Markdown file. `source` is the file's
/// path relative to where the config will be.
pub fn starter_config(doc: &Document, source: &str, database: &str) -> String {
    let mut out = String::new();
    out.push_str("# clate config, made by `clate config init`.\n");
    out.push_str("# Every setting is optional: anything left out uses the built-in default.\n");
    out.push_str("# `clate config check` shows every setting with its value.\n\n");
    out.push_str("version: 1\n\n");
    out.push_str("databases:\n");
    for line in database_entry(&doc.items, database, StarterSource::File(source)).lines() {
        out.push_str(&format!("  {line}\n"));
    }
    out
}

/// Where a starter database's items come from.
#[derive(Clone, Copy, Debug)]
pub enum StarterSource<'a> {
    /// A file, as a path relative to the config.
    File(&'a str),
    /// A glob, relative to the config's folder.
    Glob(&'a str),
}

/// A starter database, as YAML with its name at the start of the first
/// line: its source, fields guessed from `items`, a table, and a board if a
/// field looks like a select.
pub fn database_entry(items: &[Item], database: &str, source: StarterSource) -> String {
    let mut keys: Vec<&str> = Vec::new();
    for item in items {
        for attr in &item.attrs {
            if !keys.contains(&attr.key.as_str()) {
                keys.push(&attr.key);
            }
        }
    }

    let fields: Vec<(&str, Guess)> = keys.iter().map(|k| (*k, guess(items, k))).collect();

    let mut out = String::new();
    out.push_str(&format!("{}:\n", yaml_key(database)));
    match source {
        StarterSource::File(file) => out.push_str(&format!("  source: {}\n", yaml_text(file))),
        StarterSource::Glob(glob) => {
            out.push_str(&format!("  source: {{ glob: {} }}\n", yaml_quoted(glob)));
        }
    }

    if !fields.is_empty() {
        out.push_str("  fields:\n");
        for (name, guess) in &fields {
            let line = match guess {
                Guess::Text => "{ type: text }".to_string(),
                Guess::Number => "{ type: number }".to_string(),
                Guess::Date => "{ type: date }".to_string(),
                Guess::Bool => "{ type: bool }".to_string(),
                Guess::Select(options) => {
                    let list: Vec<String> = options.iter().map(|o| yaml_text(o)).collect();
                    format!("{{ type: select, options: [{}] }}", list.join(", "))
                }
            };
            out.push_str(&format!("    {}: {line}\n", yaml_key(name)));
        }
    }

    out.push_str("  views:\n");
    out.push_str("    - name: All\n");
    out.push_str("      type: table\n");
    let select = fields.iter().find(|(_, g)| matches!(g, Guess::Select(_)));
    if let Some((group_by, _)) = select {
        let card: Vec<&str> = fields
            .iter()
            .filter(|(n, g)| n != group_by && matches!(g, Guess::Select(_) | Guess::Date))
            .map(|(n, _)| *n)
            .collect();
        out.push_str("    - name: Board\n");
        out.push_str("      type: board\n");
        out.push_str(&format!("      group_by: {}\n", yaml_key(group_by)));
        out.push_str(&format!("      card: [{}]\n", card.join(", ")));
    }
    out
}

fn guess(items: &[Item], key: &str) -> Guess {
    let values: Vec<&str> = items
        .iter()
        .filter_map(|i| i.value(key))
        .filter(|v| !v.is_empty())
        .collect();
    if values.is_empty() {
        return Guess::Text;
    }
    if values.iter().all(|v| parse_date(v).is_some()) {
        return Guess::Date;
    }
    if values.iter().all(|v| parse_number(v).is_some()) {
        return Guess::Number;
    }
    if values.iter().all(|v| parse_bool(v).is_some()) {
        return Guess::Bool;
    }
    let mut distinct: Vec<String> = Vec::new();
    for v in &values {
        if !distinct.iter().any(|d| d == v) {
            distinct.push((*v).to_string());
        }
    }
    if distinct.len() < values.len() {
        Guess::Select(distinct)
    } else {
        Guess::Text
    }
}

/// A key as YAML: attribute names never need quotes.
fn yaml_key(key: &str) -> String {
    if key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !key.is_empty()
    {
        key.to_string()
    } else {
        yaml_quoted(key)
    }
}

/// Text as YAML, quoted when it would otherwise read as something else.
fn yaml_text(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '/'))
        && !text.starts_with([' ', '-', '.'])
        && !text.ends_with(' ')
        && !matches!(
            text.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "~"
        )
        && parse_number(text).is_none();
    if plain {
        text.to_string()
    } else {
        yaml_quoted(text)
    }
}

fn yaml_quoted(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}
