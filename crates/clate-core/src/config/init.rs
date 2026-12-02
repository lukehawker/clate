//! `clate config init`: a starter config with fields guessed from a file.

use super::yaml;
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

/// The start of every config clate makes: what a config is, then the
/// settings people most often want, commented out, then `version: 1`.
pub const NEW_CONFIG: &str = include_str!("new_config.yaml");

/// Write a starter `clate.yaml` for a Markdown file: [`NEW_CONFIG`], with a
/// database for the file. `source` is the file's path relative to where the
/// config will be.
pub fn starter_config(doc: &Document, source: &str, database: &str) -> String {
    let mut out = format!("{NEW_CONFIG}\ndatabases:\n");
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
    out.push_str(&format!("{}:\n", yaml::key(database)));
    match source {
        StarterSource::File(file) => out.push_str(&format!("  source: {}\n", yaml::text(file))),
        StarterSource::Glob(glob) => {
            out.push_str(&format!("  source: {{ glob: {} }}\n", yaml::quoted(glob)));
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
                    let list: Vec<String> = options.iter().map(|o| yaml::text(o)).collect();
                    format!("{{ type: select, options: [{}] }}", list.join(", "))
                }
            };
            out.push_str(&format!("    {}: {line}\n", yaml::key(name)));
        }
    }

    let select = fields.iter().find_map(|(name, guess)| match guess {
        Guess::Select(options) => Some((*name, options.as_slice())),
        _ => None,
    });
    for line in when_done_lines(select) {
        out.push_str(&format!("  {line}\n"));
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
        out.push_str(&format!("      group_by: {}\n", yaml::key(group_by)));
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

/// `when_done`, `when_undone` and `archive`, commented out, to show they're
/// there. For a select field (`select`, with its options) that has a done
/// option, they use it, and the option for not done; otherwise `status:
/// done`.
pub(crate) fn when_done_lines(select: Option<(&str, &[String])>) -> [String; 5] {
    let is = |option: &str, words: &[&str]| words.iter().any(|w| option.eq_ignore_ascii_case(w));
    let found = select.and_then(|(field, options)| {
        let done = options
            .iter()
            .find(|o| is(o, &["done", "complete", "completed", "finished"]))?;
        let undone = options
            .iter()
            .find(|o| is(o, &["todo", "to do", "open", "not started"]))
            .or_else(|| options.iter().find(|o| *o != done))?;
        Some((field, done.as_str(), undone.as_str()))
    });
    let (field, done, undone) = found.unwrap_or(("status", "done", "todo"));
    let field = yaml::key(field);
    [
        "# Remove the # to set fields when you tick or untick an item (space):".to_string(),
        format!(
            "# when_done: {{ {field}: {}, completed: today }}",
            yaml::text(done)
        ),
        format!(
            "# when_undone: {{ {field}: {}, completed: \"\" }}",
            yaml::text(undone)
        ),
        "# Remove the # to move ticked items under an Archive heading, and unticked ones back:"
            .to_string(),
        "# archive: Archive".to_string(),
    ]
}
