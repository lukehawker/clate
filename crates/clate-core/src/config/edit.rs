//! Changing a config file's text, keeping everything else as it was,
//! comments included. YAML libraries can't do that, so this works on lines,
//! and only on the layout configs usually have: `databases:` at the start of
//! a line, with each database indented below it.

use super::{Defaults, ViewConfig, yaml};

/// Add a database to a config file's text, as the last one under
/// `databases:`, or in a new `databases:` at the end. `entry` is the
/// database's YAML, with its name at the start of the first line, like
/// `tasks:\n  source: tasks.md\n`. It's indented like the databases already
/// there. The file's line endings are kept.
///
/// Fails if `databases:` is written on one line with databases in it, like
/// `databases: { a: ... }`.
pub fn add_database(text: &str, entry: &str) -> Result<String, String> {
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.lines().collect();
    let entry_lines: Vec<&str> = entry.lines().collect();

    let Some(key) = lines
        .iter()
        .position(|l| top_level_key(l) == Some("databases"))
    else {
        // No databases yet: add them at the end.
        let mut out: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
        if !out.is_empty() {
            out.push(String::new());
        }
        out.push("databases:".to_string());
        out.extend(indented(&entry_lines, "  "));
        return Ok(join(&out, ending));
    };

    // What's after `databases:` on its line.
    let after = lines[key]
        .split_once(':')
        .map_or("", |(_, rest)| rest)
        .to_string();
    let value = strip_comment(&after).trim();
    let mut out: Vec<String> = lines[..key].iter().map(|l| (*l).to_string()).collect();
    match value {
        "" => out.push(lines[key].to_string()),
        "{}" => {
            // `databases: {}`: the braces go, and any comment stays.
            let rest = after.split_once("{}").map_or("", |(_, rest)| rest);
            out.push(format!("databases:{rest}"));
        }
        _ => {
            return Err(
                "`databases` is written on one line, so a database can't be added to it; add it by hand"
                    .to_string(),
            );
        }
    }

    // The list goes on while lines are indented, blank, or comments: it
    // ends at the next setting at the start of a line.
    let body = &lines[key + 1..];
    let end = body
        .iter()
        .position(|l| {
            let starts = l.chars().next().is_some_and(|c| !c.is_whitespace());
            starts && !l.trim_start().starts_with('#')
        })
        .unwrap_or(body.len());
    // The new database goes after the list's last indented line.
    let last = body[..end]
        .iter()
        .rposition(|l| l.starts_with([' ', '\t']) && !l.trim().is_empty());
    let indent = body[..end]
        .iter()
        .find(|l| {
            l.starts_with([' ', '\t']) && !l.trim().is_empty() && !l.trim_start().starts_with('#')
        })
        .map_or("  ".to_string(), |l| {
            l[..l.len() - l.trim_start().len()].to_string()
        });

    let split = last.map_or(0, |i| i + 1);
    out.extend(body[..split].iter().map(|l| (*l).to_string()));
    if last.is_some() {
        out.push(String::new());
    }
    out.extend(indented(&entry_lines, &indent));
    out.extend(body[split..].iter().map(|l| (*l).to_string()));
    Ok(join(&out, ending))
}

/// A view as YAML: its settings in order, each with its value on one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewEntry {
    settings: Vec<(&'static str, String)>,
}

impl ViewEntry {
    /// The settings that make the view what it is: its name and type, its
    /// columns, or its group and cards, its sort and filter, and any other
    /// settings that aren't the same as in `defaults`.
    pub fn new(view: &ViewConfig, defaults: &Defaults) -> ViewEntry {
        let list = |names: &[String]| {
            let names: Vec<String> = names.iter().map(|n| yaml::key(n)).collect();
            format!("[{}]", names.join(", "))
        };
        let mut settings = vec![
            ("name", yaml::text(view.name())),
            ("type", view.view_type().name().to_string()),
        ];
        match view {
            ViewConfig::Table(table) => {
                if let Some(columns) = &table.columns {
                    settings.push(("columns", list(columns)));
                }
            }
            ViewConfig::Board(board) => {
                settings.push(("group_by", yaml::key(&board.group_by)));
                if board.card != defaults.board.card {
                    settings.push(("card", list(&board.card)));
                }
            }
        }
        if view.sort() != defaults.view.sort.as_slice() {
            let keys: Vec<String> = view.sort().iter().map(ToString::to_string).collect();
            settings.push(("sort", list(&keys)));
        }
        if let Some(filter) = view.filter().filter(|f| !f.is_empty()) {
            settings.push(("filter", format!("{{ {} }}", filter.to_inline())));
        }
        match view {
            ViewConfig::Table(table) => {
                if table.max_column_width != defaults.table.max_column_width {
                    settings.push(("max_column_width", table.max_column_width.to_string()));
                }
                if table.empty_cell != defaults.table.empty_cell {
                    settings.push(("empty_cell", yaml::text(&table.empty_cell)));
                }
            }
            ViewConfig::Board(board) => {
                if board.hide_empty_groups != defaults.board.hide_empty_groups {
                    settings.push(("hide_empty_groups", board.hide_empty_groups.to_string()));
                }
                if board.column_width != defaults.board.column_width {
                    settings.push(("column_width", board.column_width.to_string()));
                }
            }
        }
        ViewEntry { settings }
    }

    /// One setting a line: `name: All\ntype: table\n`.
    pub fn block(&self) -> String {
        self.settings
            .iter()
            .map(|(key, value)| format!("{key}: {value}\n"))
            .collect()
    }

    /// On one line: `{ name: All, type: table }`.
    pub fn flow(&self) -> String {
        let settings: Vec<String> = self
            .settings
            .iter()
            .map(|(key, value)| format!("{key}: {value}"))
            .collect();
        format!("{{ {} }}", settings.join(", "))
    }

    /// As an item of a list of views, with its dash at `indent`.
    fn item(&self, indent: &str) -> Vec<String> {
        self.block()
            .lines()
            .enumerate()
            .map(|(i, line)| {
                let mark = if i == 0 { "- " } else { "  " };
                format!("{indent}{mark}{line}")
            })
            .collect()
    }
}

/// A database for one file, as YAML with its name at the start of the first
/// line, like [`add_database`] takes: its source, a path relative to the
/// config, and its views, with `when_done` and `when_undone` commented out.
/// Nothing else, so its fields are guessed as before.
pub fn file_database(name: &str, source: &str, views: &[ViewEntry]) -> String {
    let mut out = format!("{}:\n  source: {}\n", yaml::key(name), yaml::text(source));
    for line in super::init::when_done_lines(None) {
        out.push_str(&format!("  {line}\n"));
    }
    if !views.is_empty() {
        out.push_str("  views:\n");
        for view in views {
            for line in view.item("    ") {
                out.push_str(&line);
                out.push('\n');
            }
        }
    }
    out
}

/// Add a view to a database in a config file's text, as the last of its
/// `views:`. A database that doesn't list its views gets a `views:` with
/// `others` first, the views it has now, so they don't go away. The file's
/// line endings are kept.
///
/// Fails if the database isn't in the text, or if it, `databases:` or its
/// views are written in a way this can't add to, like on one line over
/// several, or with an anchor.
pub fn add_view(
    text: &str,
    database: &str,
    view: &ViewEntry,
    others: &[ViewEntry],
) -> Result<String, String> {
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.lines().collect();
    let missing = || format!("there's no database `{database}` in this file");
    let by_hand = |what: &str| {
        format!("{what} is written on one line, so a view can't be added to it; add it by hand")
    };

    let key = lines
        .iter()
        .position(|l| top_level_key(l) == Some("databases"))
        .ok_or_else(missing)?;
    match rest_after_key(lines[key].trim_start()).map(value_of) {
        Some("") => {}
        Some("{}") => return Err(missing()),
        _ => return Err(by_hand("`databases`")),
    }
    // The databases go on until the next setting at the start of a line.
    let list_end = (key + 1..lines.len())
        .find(|&i| {
            let starts = lines[i].chars().next().is_some_and(|c| !c.is_whitespace());
            starts && !lines[i].starts_with('#')
        })
        .unwrap_or(lines.len());
    let db_indent = (key + 1..list_end)
        .find(|&i| is_content(lines[i]))
        .map_or(0, |i| indent(lines[i]).len());
    let at_indent = |i: usize, n: usize| is_content(lines[i]) && indent(lines[i]).len() == n;
    let db_line = (key + 1..list_end)
        .find(|&i| {
            at_indent(i, db_indent)
                && entry_key(lines[i].trim_start()).is_some_and(|(k, _)| k == database)
        })
        .ok_or_else(missing)?;
    match entry_key(lines[db_line].trim_start()).map(|(_, rest)| value_of(rest)) {
        Some("") => {}
        _ => return Err(by_hand(&format!("`{database}`"))),
    }

    // The database's settings: the lines indented more than its name.
    let body_end = (db_line + 1..list_end)
        .find(|&i| is_content(lines[i]) && indent(lines[i]).len() <= db_indent)
        .unwrap_or(list_end);
    let body_indent = (db_line + 1..body_end)
        .find(|&i| is_content(lines[i]))
        .map_or_else(
            || format!("{}  ", indent(lines[db_line])),
            |i| indent(lines[i]).to_string(),
        );
    let views = (db_line + 1..body_end).find(|&i| {
        at_indent(i, body_indent.len())
            && entry_key(lines[i].trim_start()).is_some_and(|(k, _)| k == "views")
    });

    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    let Some(views) = views else {
        // No views yet: they go after the database's last setting.
        let at = (db_line + 1..body_end)
            .rev()
            .find(|&i| is_content(lines[i]))
            .unwrap_or(db_line)
            + 1;
        let items = format!("{body_indent}  ");
        let mut added = vec![format!("{body_indent}views:")];
        for entry in others.iter().chain([view]) {
            added.extend(entry.item(&items));
        }
        out.splice(at..at, added);
        return Ok(join(&out, ending));
    };

    let line = lines[views];
    let rest = entry_key(line.trim_start()).map_or("", |(_, rest)| rest);
    let value = value_of(rest);
    if value.is_empty() {
        // A list below `views:`. Its dashes can line up with `views:`.
        let views_indent = body_indent.len();
        let end = (views + 1..body_end)
            .find(|&i| {
                let n = indent(lines[i]).len();
                is_content(lines[i])
                    && (n < views_indent || (n == views_indent && !is_item(lines[i])))
            })
            .unwrap_or(body_end);
        let items = (views + 1..end)
            .find(|&i| is_content(lines[i]) && is_item(lines[i]))
            .map_or_else(
                || format!("{body_indent}  "),
                |i| indent(lines[i]).to_string(),
            );
        let at = (views + 1..end)
            .rev()
            .find(|&i| is_content(lines[i]))
            .unwrap_or(views)
            + 1;
        out.splice(at..at, view.item(&items));
        return Ok(join(&out, ending));
    }
    if value.starts_with('[') && value.ends_with(']') {
        // A list on one line: the view goes before its `]`.
        let code = strip_comment(line);
        let (Some(open), Some(close)) = (code.find('['), code.rfind(']')) else {
            return Err(by_hand(&format!("`views` of `{database}`")));
        };
        let new = if code[open + 1..close].trim().is_empty() {
            format!("{}{}{}", &line[..=open], view.flow(), &line[close..])
        } else {
            let before = line[..close].trim_end();
            format!("{before}, {}{}", view.flow(), &line[close..])
        };
        out[views] = new;
        return Ok(join(&out, ending));
    }
    Err(format!(
        "the views of `{database}` aren't written as a list, so a view can't be added to them; add it by hand"
    ))
}

/// Whether a line has a setting or a value on it: it isn't blank or a
/// comment.
fn is_content(line: &str) -> bool {
    let trimmed = line.trim_start();
    !trimmed.is_empty() && !trimmed.starts_with('#')
}

/// Whether a line starts an item of a list: `- name: All`.
fn is_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed == "-" || trimmed.starts_with("- ")
}

/// A line's indent.
fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// What a setting's value is on its line, without the comment after it.
fn value_of(rest: &str) -> &str {
    strip_comment(rest).trim()
}

/// What's after a line's first `:`.
fn rest_after_key(line: &str) -> Option<&str> {
    line.split_once(':').map(|(_, rest)| rest)
}

/// The key a line starts with, which may be quoted, and what's after its
/// `:`. `None` if the line doesn't start with a key.
fn entry_key(line: &str) -> Option<(String, &str)> {
    let (key, after) = if let Some(quoted) = line.strip_prefix('"') {
        // Up to the first `"` that isn't escaped.
        let mut key = String::new();
        let mut chars = quoted.char_indices();
        let mut end = None;
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' => {
                    if let Some((_, next)) = chars.next() {
                        key.push(next);
                    }
                }
                '"' => {
                    end = Some(i + 1);
                    break;
                }
                _ => key.push(c),
            }
        }
        (key, &quoted[end?..])
    } else if let Some(quoted) = line.strip_prefix('\'') {
        // Up to the first `'` that isn't doubled.
        let mut key = String::new();
        let mut rest = quoted;
        loop {
            let at = rest.find('\'')?;
            key.push_str(&rest[..at]);
            if rest[at + 1..].starts_with('\'') {
                key.push('\'');
                rest = &rest[at + 2..];
            } else {
                rest = &rest[at + 1..];
                break;
            }
        }
        (key, rest)
    } else {
        // Up to a `:` followed by a space or the end of the line.
        let at = line
            .char_indices()
            .find(|&(i, c)| {
                c == ':' && line[i + 1..].chars().next().is_none_or(char::is_whitespace)
            })
            .map(|(i, _)| i)?;
        return Some((line[..at].trim_end().to_string(), &line[at + 1..]));
    };
    let rest = after.trim_start().strip_prefix(':')?;
    Some((key, rest))
}

/// The key of a line like `databases:` or `databases: {}` at the start of a
/// line, not in a comment.
fn top_level_key(line: &str) -> Option<&str> {
    if line.starts_with([' ', '\t', '#']) {
        return None;
    }
    let (key, _) = line.split_once(':')?;
    let key = key.trim();
    (!key.is_empty()
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-'))
    .then_some(key)
}

/// A line's text before a `#` comment.
fn strip_comment(text: &str) -> &str {
    match text
        .find(" #")
        .or_else(|| text.starts_with('#').then_some(0))
    {
        Some(at) => &text[..at],
        None => text,
    }
}

fn indented(lines: &[&str], indent: &str) -> Vec<String> {
    lines
        .iter()
        .map(|l| {
            if l.is_empty() {
                String::new()
            } else {
                format!("{indent}{l}")
            }
        })
        .collect()
}

fn join(lines: &[String], ending: &str) -> String {
    let mut out = lines.join(ending);
    out.push_str(ending);
    out
}
