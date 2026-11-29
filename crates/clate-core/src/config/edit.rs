//! Changing a config file's text, keeping everything else as it was,
//! comments included. YAML libraries can't do that, so this works on lines,
//! and only on the layout configs usually have: `databases:` at the start of
//! a line, with each database indented below it.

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
