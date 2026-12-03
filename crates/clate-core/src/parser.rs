//! Line-based Markdown parsing. Turns text into a [`Document`]: the original
//! lines, untouched, plus the list items that count as rows.
//!
//! This deliberately isn't a full Markdown parser. It only needs to find list
//! items, headings, code blocks and front matter, and it must never change the
//! text, so that saving rewrites nothing but the lines that were edited.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::config::{RowMode, Syntax};
use crate::model::{Attr, Document, Entry, Item, Line, LineEnding};

/// The start of a list item: indent, bullet, then at least one space or tab.
#[allow(clippy::expect_used)] // A fixed pattern, compiled in every test run.
static ITEM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([ \t]*)([-*+]|[0-9]+[.)])[ \t]+").expect("valid item pattern"));

/// A checkbox right after the bullet: `[ ]`, `[x]` or `[X]`, then whitespace or
/// the end of the line.
#[allow(clippy::expect_used)] // A fixed pattern, compiled in every test run.
static CHECKBOX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[([ xX])\](?:[ \t]+|$)").expect("valid checkbox pattern"));

const BOM: char = '\u{feff}';

impl Document {
    /// Parse Markdown text. Parsing never fails: text that isn't a list item
    /// is kept as it is and ignored.
    pub fn parse(text: &str, syntax: &Syntax) -> Document {
        let lines = split_lines(text);
        let items = parse_items(&lines, syntax);
        Document {
            lines,
            items,
            syntax: syntax.clone(),
        }
    }

    /// Parse the lines again, after an edit.
    pub(crate) fn reparse(&mut self) {
        self.items = parse_items(&self.lines, &self.syntax);
    }

    /// What each line is, for showing the file as a page.
    pub fn line_roles(&self) -> Vec<LineRole> {
        let front = front_matter_end(&self.lines);
        // The fence of the code block a line is in.
        let mut fence: Option<(char, usize)> = None;
        let mut roles: Vec<LineRole> = classify(&self.lines, &self.syntax.separator)
            .into_iter()
            .enumerate()
            .map(|(i, kind)| {
                let (text, _) = line_body(i, &self.lines[i].text);
                if front.is_some_and(|end| i <= end) {
                    return LineRole::FrontMatter;
                }
                match kind {
                    Kind::Blank => LineRole::Blank,
                    Kind::Heading { level, .. } => LineRole::Heading { level },
                    Kind::Item(item) => LineRole::Item {
                        indent: item.indent,
                        bullet: item.bullet,
                        checkbox: item.checkbox,
                        content_start: item.content_start,
                    },
                    Kind::FenceOpen { .. } => {
                        fence = opens_fence(text);
                        LineRole::Fence {
                            info: text
                                .trim_start()
                                .trim_start_matches(['`', '~'])
                                .trim()
                                .to_string(),
                        }
                    }
                    Kind::Code => match fence {
                        Some((ch, len)) if closes_fence(text, ch, len) => {
                            fence = None;
                            LineRole::Fence {
                                info: String::new(),
                            }
                        }
                        _ => LineRole::Code,
                    },
                    Kind::Other { .. } if is_thematic_break(text) => LineRole::Rule,
                    Kind::Other { .. } => LineRole::Text,
                }
            })
            .collect();

        // A table: a line with a `|`, a rule like `|---|:--:|` under it, then
        // the lines with a `|` after that.
        let text = |i: usize| self.lines[i].text.as_str();
        let mut i = 0;
        while i + 1 < roles.len() {
            let starts = roles[i] == LineRole::Text
                && text(i).contains('|')
                && roles[i + 1] == LineRole::Text
                && is_table_rule(text(i + 1));
            if !starts {
                i += 1;
                continue;
            }
            roles[i] = LineRole::TableRow {
                cells: table_cells(text(i)),
                header: true,
            };
            roles[i + 1] = LineRole::TableRule;
            let mut j = i + 2;
            while j < roles.len() && roles[j] == LineRole::Text && text(j).contains('|') {
                roles[j] = LineRole::TableRow {
                    cells: table_cells(text(j)),
                    header: false,
                };
                j += 1;
            }
            i = j;
        }
        roles
    }

    /// Every heading, in order, skipping code blocks and front matter.
    pub fn headings(&self) -> Vec<crate::model::Heading> {
        headings(&self.lines, &self.syntax.separator)
            .into_iter()
            .map(|h| crate::model::Heading {
                line: h.line,
                level: h.level,
                text: h.text,
            })
            .collect()
    }
}

/// Split text into lines, remembering each line's ending so that joining them
/// gives back exactly the same text.
pub fn split_lines(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        match rest.find('\n') {
            Some(pos) => {
                let (body, ending) = match rest[..pos].strip_suffix('\r') {
                    Some(body) => (body, LineEnding::CrLf),
                    None => (&rest[..pos], LineEnding::Lf),
                };
                lines.push(Line {
                    text: body.to_string(),
                    ending,
                });
                rest = &rest[pos + 1..];
            }
            None => {
                lines.push(Line {
                    text: rest.to_string(),
                    ending: LineEnding::None,
                });
                rest = "";
            }
        }
    }
    lines
}

/// What a line is, for showing a file as a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineRole {
    Blank,
    /// A heading: 1 for `#`, and so on.
    Heading {
        level: usize,
    },
    /// A list item's line: its indent, bullet and checkbox, and the byte its
    /// text starts at.
    Item {
        indent: String,
        bullet: String,
        checkbox: Option<bool>,
        content_start: usize,
    },
    /// A line in a code block.
    Code,
    /// A code block's opening or closing fence, with the language after an
    /// opening one, like `rust`.
    Fence {
        info: String,
    },
    /// YAML front matter at the top of the file.
    FrontMatter,
    /// A horizontal rule: `---`, `***` or `___`.
    Rule,
    /// A row of a table, with its cells' text.
    TableRow {
        cells: Vec<String>,
        header: bool,
    },
    /// The line under a table's header: `|---|---|`.
    TableRule,
    /// Any other text.
    Text,
}

/// Whether a line is the rule under a table's header, like `|:--|---:|`.
fn is_table_rule(text: &str) -> bool {
    let inner = text.trim();
    let inner = inner.strip_prefix('|').unwrap_or(inner);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner.contains('-')
        && inner.split('|').all(|cell| {
            let cell = cell.trim();
            let dashes = cell.trim_start_matches(':').trim_end_matches(':');
            !dashes.is_empty() && dashes.chars().all(|c| c == '-')
        })
}

/// The cells of a table row, without the outer `|`s, and with `\|` as `|`.
fn table_cells(text: &str) -> Vec<String> {
    let inner = text.trim();
    let inner = inner.strip_prefix('|').unwrap_or(inner);
    let inner = match inner.strip_suffix('|') {
        Some(rest) if !rest.ends_with('\\') => rest,
        _ => inner,
    };
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cell.push('|');
                chars.next();
            }
            '|' => cells.push(std::mem::take(&mut cell).trim().to_string()),
            _ => cell.push(c),
        }
    }
    cells.push(cell.trim().to_string());
    cells
}

/// What a line is, as far as finding items is concerned.
#[derive(Debug)]
enum Kind {
    Blank,
    Heading {
        level: usize,
        text: String,
    },
    Item(Box<Item>),
    /// The opening line of a fenced code block.
    FenceOpen {
        indent: usize,
    },
    /// Inside a fenced code block, its closing line, or front matter.
    Code,
    /// Any other text.
    Other {
        indent: usize,
    },
}

fn parse_items(lines: &[Line], syntax: &Syntax) -> Vec<Item> {
    let kinds = classify(lines, &syntax.separator);
    if let Some(level) = syntax.entry_level {
        return parse_entries(lines, &kinds, &syntax.separator, level);
    }
    let mut items = Vec::new();
    let mut headings: Vec<(usize, String)> = Vec::new();
    // Indent widths of the items that enclose the current line.
    let mut parents: Vec<usize> = Vec::new();
    let mut prev_blank = true;

    for (i, kind) in kinds.iter().enumerate() {
        match kind {
            Kind::Heading { level, text } => {
                while headings.last().is_some_and(|(l, _)| l >= level) {
                    headings.pop();
                }
                headings.push((*level, text.clone()));
                parents.clear();
            }
            Kind::Item(item) => {
                let width = indent_width(&item.indent);
                while parents.last().is_some_and(|w| *w >= width) {
                    parents.pop();
                }
                let mut item = (**item).clone();
                item.depth = parents.len();
                item.headings = headings.iter().map(|(_, t)| t.clone()).collect();
                item.section = item.headings.last().cloned();
                item.end_line = item_end(&kinds, i, width);
                parents.push(width);
                let is_row = match syntax.rows {
                    RowMode::TopLevel => item.depth == 0,
                    RowMode::Tagged => !item.attrs.is_empty(),
                    RowMode::Marked => item.checkbox.is_some() || !item.attrs.is_empty(),
                    RowMode::All => true,
                };
                if is_row {
                    items.push(item);
                }
            }
            // Unindented text after a blank line, or an unindented code block,
            // ends any list. (Text right after an item, without a blank line,
            // continues that item.)
            Kind::Other { indent: 0 } if prev_blank => parents.clear(),
            Kind::FenceOpen { indent: 0 } => parents.clear(),
            Kind::Blank | Kind::Other { .. } | Kind::FenceOpen { .. } | Kind::Code => {}
        }
        prev_blank = matches!(kind, Kind::Blank);
    }
    items
}

/// The entries: headings at `level` or deeper with `key:: value` lines right
/// under them (after any blank lines). Shallower headings are sections.
fn parse_entries(lines: &[Line], kinds: &[Kind], separator: &str, level: usize) -> Vec<Item> {
    let hs = headings(lines, separator);
    let fields: Vec<Option<(Range<usize>, Vec<Attr>)>> = hs
        .iter()
        .map(|h| {
            (h.level >= level)
                .then(|| entry_fields(lines, kinds, h.line, h.end_line, separator))
                .flatten()
        })
        .collect();
    let mut items = Vec::new();
    // Every heading the current one is under, and the entries it's in.
    let mut path: Vec<(usize, String)> = Vec::new();
    let mut open: Vec<(usize, String)> = Vec::new();
    for (n, h) in hs.iter().enumerate() {
        while path.last().is_some_and(|(l, _)| *l >= h.level) {
            path.pop();
        }
        open.retain(|(end, _)| *end > h.line);
        if let Some((field_lines, attrs)) = &fields[n] {
            let end = trim_blank_end(kinds, h.line + 1, h.end_line);
            // The body goes up to the first child entry.
            let child = (n + 1..hs.len())
                .take_while(|&c| hs[c].line < end)
                .find(|&c| fields[c].is_some())
                .map_or(end, |c| hs[c].line);
            let body_start = (field_lines.end..child)
                .find(|&j| !matches!(kinds[j], Kind::Blank))
                .unwrap_or(child);
            let body = body_start..trim_blank_end(kinds, body_start, child);
            let text = &lines[h.line].text;
            let lead = text.len() - text.trim_start_matches(' ').len();
            let after = &text[lead + h.level..];
            let title_start = lead + h.level + (after.len() - after.trim_start().len());
            items.push(Item {
                line: h.line,
                end_line: end,
                indent: String::new(),
                bullet: "#".repeat(h.level),
                checkbox: None,
                title: h.text.clone(),
                attrs: attrs.clone(),
                section: path
                    .iter()
                    .rev()
                    .find(|(l, _)| *l < level)
                    .map(|(_, t)| t.clone()),
                headings: path.iter().map(|(_, t)| t.clone()).collect(),
                file: None,
                depth: open.len(),
                bullet_span: lead..lead + h.level,
                checkbox_span: None,
                content_start: title_start,
                title_span: title_start..title_start + h.text.len(),
                entry: Some(Entry {
                    level: h.level,
                    fields: field_lines.clone(),
                    body,
                    parent: open.last().map(|(_, t)| t.clone()),
                }),
            });
            open.push((end, h.text.clone()));
        }
        path.push((h.level, h.text.clone()));
    }
    items
}

/// The field lines right under the heading on line `heading` (after any
/// blank lines), and their attributes, if there are any before `end`.
fn entry_fields(
    lines: &[Line],
    kinds: &[Kind],
    heading: usize,
    end: usize,
    separator: &str,
) -> Option<(Range<usize>, Vec<Attr>)> {
    let start = (heading + 1..end).find(|&j| !matches!(kinds[j], Kind::Blank))?;
    let mut attrs = Vec::new();
    let mut j = start;
    while j < end && matches!(kinds[j], Kind::Other { indent: 0 }) {
        match field_line(j, &lines[j].text, separator) {
            Some(found) => attrs.extend(found),
            None => break,
        }
        j += 1;
    }
    (!attrs.is_empty()).then_some((start..j, attrs))
}

/// The attributes of a line that's only `key:: value` attributes, with no
/// text before the first.
pub(crate) fn field_line(line: usize, text: &str, separator: &str) -> Option<Vec<Attr>> {
    let (body, offset) = line_body(line, text);
    let found = find_attrs(body, separator);
    if found.first()?.key.start != 0 {
        return None;
    }
    Some(build_attrs(line, body, offset, &found))
}

/// The line after the last line in `start..end` that isn't blank, or
/// `start` if they all are.
fn trim_blank_end(kinds: &[Kind], start: usize, end: usize) -> usize {
    (start..end)
        .rev()
        .find(|&j| !matches!(kinds[j], Kind::Blank))
        .map_or(start, |j| j + 1)
}

/// The line after the last line that belongs to the item at `start`.
fn item_end(kinds: &[Kind], start: usize, width: usize) -> usize {
    let mut last = start;
    let mut in_fence = false;
    let mut prev_text = true; // the item line itself is text
    for (j, kind) in kinds.iter().enumerate().skip(start + 1) {
        let include = match kind {
            Kind::Blank => {
                prev_text = false;
                continue;
            }
            Kind::Code => in_fence,
            Kind::Heading { .. } => false,
            Kind::Item(item) => indent_width(&item.indent) > width,
            Kind::FenceOpen { indent } => {
                in_fence = *indent > width;
                in_fence
            }
            Kind::Other { indent } => *indent > width || prev_text,
        };
        if !include {
            break;
        }
        prev_text = matches!(kind, Kind::Item(_) | Kind::Other { .. });
        last = j;
    }
    last + 1
}

fn classify(lines: &[Line], separator: &str) -> Vec<Kind> {
    let front_matter_end = front_matter_end(lines);
    let mut fence: Option<(char, usize)> = None;
    let mut kinds = Vec::with_capacity(lines.len());

    for (i, line) in lines.iter().enumerate() {
        let (text, offset) = line_body(i, &line.text);

        if front_matter_end.is_some_and(|end| i <= end) {
            kinds.push(Kind::Code);
            continue;
        }
        if let Some((ch, len)) = fence {
            if closes_fence(text, ch, len) {
                fence = None;
            }
            kinds.push(Kind::Code);
            continue;
        }
        if let Some((ch, len)) = opens_fence(text) {
            fence = Some((ch, len));
            kinds.push(Kind::FenceOpen {
                indent: indent_width(leading_whitespace(text)),
            });
            continue;
        }

        let kind = if text.trim().is_empty() {
            Kind::Blank
        } else if let Some((level, title)) = heading(text) {
            Kind::Heading { level, text: title }
        } else if is_thematic_break(text) {
            Kind::Other {
                indent: indent_width(leading_whitespace(text)),
            }
        } else if let Some(item) = list_item(i, text, offset, separator) {
            Kind::Item(Box::new(item))
        } else {
            Kind::Other {
                indent: indent_width(leading_whitespace(text)),
            }
        };
        kinds.push(kind);
    }
    kinds
}

/// Parse one line on its own as a list item, ignoring the lines around it.
pub(crate) fn parse_line(line: usize, text: &str, separator: &str) -> Option<Item> {
    let (body, offset) = line_body(line, text);
    if heading(body).is_some() || is_thematic_break(body) || opens_fence(body).is_some() {
        return None;
    }
    list_item(line, body, offset, separator)
}

/// Whether `key` can be an attribute name: a letter, then letters, digits,
/// `_` or `-`.
pub fn is_valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A heading line.
#[derive(Debug, Clone)]
pub(crate) struct HeadingLine {
    pub line: usize,
    pub level: usize,
    pub text: String,
    /// The line of the next heading at the same or a higher level, or the
    /// number of lines if there is none.
    pub end_line: usize,
}

/// Every heading in the file, skipping code blocks and front matter.
pub(crate) fn headings(lines: &[Line], separator: &str) -> Vec<HeadingLine> {
    let found: Vec<(usize, usize, String)> = classify(lines, separator)
        .into_iter()
        .enumerate()
        .filter_map(|(i, k)| match k {
            Kind::Heading { level, text } => Some((i, level, text)),
            _ => None,
        })
        .collect();
    found
        .iter()
        .enumerate()
        .map(|(n, (line, level, text))| HeadingLine {
            line: *line,
            level: *level,
            text: text.clone(),
            end_line: found[n + 1..]
                .iter()
                .find(|(_, l, _)| l <= level)
                .map_or(lines.len(), |(i, _, _)| *i),
        })
        .collect()
}

/// The text to parse for a line, and the byte offset it starts at. Only the
/// first line can start with a byte order mark, which is skipped.
fn line_body(index: usize, text: &str) -> (&str, usize) {
    if index == 0
        && let Some(rest) = text.strip_prefix(BOM)
    {
        return (rest, BOM.len_utf8());
    }
    (text, 0)
}

/// If the file starts with YAML front matter (`---` ... `---` or `...`), the
/// index of its closing line.
fn front_matter_end(lines: &[Line]) -> Option<usize> {
    let first = lines.first()?;
    if line_body(0, &first.text).0.trim_end() != "---" {
        return None;
    }
    lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, l)| matches!(l.text.trim_end(), "---" | "..."))
        .map(|(i, _)| i)
}

/// A fence opening: at least three backticks or tildes. A backtick fence's
/// info string can't contain backticks.
fn opens_fence(text: &str) -> Option<(char, usize)> {
    let trimmed = text.trim_start();
    let ch = trimmed.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let len = trimmed.chars().take_while(|c| *c == ch).count();
    if len < 3 {
        return None;
    }
    if ch == '`' && trimmed[len..].contains('`') {
        return None;
    }
    Some((ch, len))
}

/// A fence closing: at least as many of the same character, then only spaces.
fn closes_fence(text: &str, ch: char, len: usize) -> bool {
    let trimmed = text.trim();
    let run = trimmed.chars().take_while(|c| *c == ch).count();
    run >= len && run == trimmed.chars().count()
}

/// An ATX heading (`## Title`, optionally closed with `##`): its level and text.
pub(crate) fn heading(text: &str) -> Option<(usize, String)> {
    let lead = text.len() - text.trim_start_matches(' ').len();
    if lead > 3 {
        return None;
    }
    let rest = &text[lead..];
    let level = rest.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let after = &rest[level..];
    if !after.is_empty() && !after.starts_with([' ', '\t']) {
        return None;
    }
    let mut title = after.trim();
    // Remove a closing sequence of `#`s, if it's separated by a space.
    let without_hashes = title.trim_end_matches('#');
    if without_hashes.is_empty() {
        title = "";
    } else if without_hashes.ends_with([' ', '\t']) {
        title = without_hashes.trim_end();
    }
    Some((level, title.to_string()))
}

/// `---`, `***`, `___`, `- - -` and so on: a horizontal rule, not a list.
fn is_thematic_break(text: &str) -> bool {
    let trimmed = text.trim();
    let Some(ch) = trimmed.chars().next() else {
        return false;
    };
    if !matches!(ch, '-' | '*' | '_') {
        return false;
    }
    let mut count = 0;
    for c in trimmed.chars() {
        if c == ch {
            count += 1;
        } else if c != ' ' && c != '\t' {
            return false;
        }
    }
    count >= 3
}

fn leading_whitespace(text: &str) -> &str {
    let trimmed = text.trim_start_matches([' ', '\t']);
    &text[..text.len() - trimmed.len()]
}

/// Indent width in columns, with tabs stopping every 4 columns.
fn indent_width(indent: &str) -> usize {
    indent.chars().fold(0, |col, c| match c {
        '\t' => col + 4 - col % 4,
        _ => col + 1,
    })
}

/// Parse a list item line. `offset` is where `text` starts within the line.
fn list_item(line: usize, text: &str, offset: usize, separator: &str) -> Option<Item> {
    let caps = ITEM_RE.captures(text)?;
    let indent = caps.get(1)?;
    let bullet = caps.get(2)?;
    let mut pos = caps.get(0)?.end();

    let mut checkbox = None;
    let mut checkbox_span = None;
    if let Some(cb) = CHECKBOX_RE.captures(&text[pos..]) {
        let mark = cb.get(1)?;
        checkbox = Some(mark.as_str() != " ");
        checkbox_span = Some(offset + pos..offset + pos + 3);
        pos += cb.get(0)?.end();
    }

    let content = &text[pos..];
    let found = find_attrs(content, separator);
    let title_end = found.first().map_or(content.len(), |a| a.start);
    let title = content[..title_end].trim();
    let title_start = pos + (content.len() - content.trim_start().len()).min(title_end);
    let title_span = offset + title_start..offset + title_start + title.len();

    let attrs = build_attrs(line, content, offset + pos, &found);

    Some(Item {
        line,
        end_line: line + 1,
        indent: indent.as_str().to_string(),
        bullet: bullet.as_str().to_string(),
        checkbox,
        title: title.to_string(),
        attrs,
        section: None,
        headings: Vec::new(),
        file: None,
        depth: 0,
        bullet_span: offset + bullet.start()..offset + bullet.end(),
        checkbox_span,
        content_start: offset + pos,
        title_span,
        entry: None,
    })
}

/// The attributes `found` in `content`, on line `line`, where `content`
/// starts at byte `start` of the line.
fn build_attrs(line: usize, content: &str, start: usize, found: &[FoundAttr]) -> Vec<Attr> {
    found
        .iter()
        .enumerate()
        .map(|(n, a)| {
            let value_end = found.get(n + 1).map_or(content.len(), |next| next.start);
            let raw = &content[a.value_start..value_end.max(a.value_start)];
            let value = raw.trim();
            let lead = raw.len() - raw.trim_start().len();
            let value_start = start + a.value_start + lead;
            Attr {
                key: content[a.key.clone()].to_string(),
                value: value.to_string(),
                key_span: start + a.key.start..start + a.key.end,
                value_span: value_start..value_start + value.len(),
                line,
            }
        })
        .collect()
}

/// Where an attribute was found in an item's content.
struct FoundAttr {
    /// Where the attribute starts: the whitespace before its key, or the key
    /// itself at the start of the content. The previous value ends here.
    start: usize,
    key: Range<usize>,
    /// Just after the separator.
    value_start: usize,
}

/// Find every `key<sep>` in an item's content. A key starts at the start of
/// the content or after whitespace, matches `[A-Za-z][A-Za-z0-9_-]*`, and the
/// separator after it is followed by whitespace or the end of the line.
fn find_attrs(content: &str, separator: &str) -> Vec<FoundAttr> {
    let mut found = Vec::new();
    if separator.is_empty() {
        return found;
    }
    let bytes = content.as_bytes();
    let mut prev: Option<char> = None;
    for (i, c) in content.char_indices() {
        let at_boundary = prev.is_none_or(char::is_whitespace);
        prev = Some(c);
        if !at_boundary || !c.is_ascii_alphabetic() {
            continue;
        }
        let key_end = i + bytes[i..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_' || **b == b'-')
            .count();
        let Some(after) = content[key_end..].strip_prefix(separator) else {
            continue;
        };
        if !after.is_empty() && !after.starts_with(char::is_whitespace) {
            continue;
        }
        let start = content[..i]
            .char_indices()
            .next_back()
            .map_or(i, |(p, _)| p);
        found.push(FoundAttr {
            start,
            key: i..key_end,
            value_start: key_end + separator.len(),
        });
    }
    // A value can't contain the start of the next attribute, so drop matches
    // that begin inside the key or separator of the one before.
    let mut kept: Vec<FoundAttr> = Vec::with_capacity(found.len());
    for f in found {
        if kept
            .last()
            .is_none_or(|last| f.key.start >= last.value_start)
        {
            kept.push(f);
        }
    }
    kept
}
