//! Edits to a [`Document`], and saving it safely.
//!
//! Every edit changes the text of specific lines only, then parses the
//! document again. Before an edit is applied, the changed line is parsed on
//! its own and compared with what was asked for, so an edit that would read
//! back differently (say, a title containing `key:: value`) is refused
//! instead of quietly changing other fields.

use std::fs;
use std::io::{self, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::model::{Document, Item, Line, LineEnding};
use crate::parser::{is_valid_key, parse_line};

mod archive;
mod entries;

pub use archive::Archive;

/// Why an edit couldn't be made. Nothing is changed when an edit fails.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, miette::Diagnostic)]
pub enum EditError {
    #[error("there is no item {index}")]
    NoSuchItem { index: usize },

    #[error("the item has no `{key}` attribute")]
    NoSuchAttr { key: String },

    #[error("`{key}` can't be used as an attribute name")]
    #[diagnostic(help("names start with a letter and contain only letters, digits, `_` and `-`"))]
    InvalidKey { key: String },

    #[error("the item already has a `{key}` attribute")]
    DuplicateKey { key: String },

    #[error("there is no heading `{name}`")]
    NoSuchSection { name: String },

    #[error("there is no heading on line {}", .line + 1)]
    NoSuchHeading { line: usize },

    #[error("a heading needs some text")]
    EmptyHeading,

    #[error("an entry needs at least one field, or it's only a heading")]
    #[diagnostic(help("set another field first, or delete the entry"))]
    EntryNeedsAField,

    #[error("an entry has no checkbox")]
    #[diagnostic(help("set the database's `when_done` to choose what ticking an entry writes"))]
    NoCheckbox,

    #[error("an entry can't go inside itself or one of its own children")]
    ParentInside,

    #[error("there's no room for these headings: Markdown has no heading below ######")]
    TooDeep,

    #[error("there's no room for the archive's headings: Markdown has no heading below ######")]
    #[diagnostic(help("put an archive heading where it has room for one more level below it"))]
    ArchiveTooDeep,

    #[error("values can't contain line breaks")]
    Multiline,

    #[error("`{text}` can't be written as it is: it would read back as {read_back}")]
    #[diagnostic(help(
        "text can't contain the attribute separator after a word, and a title can't start with a checkbox"
    ))]
    WouldChangeMeaning { text: String, read_back: String },
}

/// Where to add a new item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertAt {
    /// Below the item with this index and its sub-items, at the same depth.
    After(usize),
    /// Below the last item directly under the first heading with this text,
    /// or right below the heading if it has no items.
    EndOfSection(String),
    /// Below the last top-level item, or at the end of the file if there are
    /// no items.
    End,
    /// Above the first top-level item, with its bullet, or at the end of the
    /// file if there are no items.
    Start,
    /// Above the first item directly under the first heading with this text,
    /// or right below the heading if it has no items.
    StartOfSection(String),
    /// Below the last top-level item above this line, or right above the
    /// line if there are none: above a heading, with a blank line between.
    Before(usize),
}

/// Where to move an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveTo {
    /// Under the heading on this line, below the items directly under it.
    Heading(usize),
    /// Under a new heading with this text, added at the end of the file. It
    /// has the level of the item's own heading, or of the file's last
    /// heading, or is a `#` heading if the file has none.
    NewHeading(String),
    /// Below the file's last top-level item, or at the end of the file if it
    /// has no items.
    End,
}

/// A new item to add.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewItem {
    pub title: String,
    /// `None` for no checkbox.
    pub checkbox: Option<bool>,
    pub attrs: Vec<(String, String)>,
}

/// What an item line must read back as after an edit.
#[derive(Debug, PartialEq, Eq)]
struct Expected {
    checkbox: Option<bool>,
    title: String,
    attrs: Vec<(String, String)>,
}

impl Expected {
    fn of(item: &Item) -> Expected {
        Expected {
            checkbox: item.checkbox,
            title: item.title.clone(),
            attrs: item
                .attrs
                .iter()
                .map(|a| (a.key.clone(), a.value.clone()))
                .collect(),
        }
    }

    fn describe(&self) -> String {
        let mut parts = vec![format!("the title `{}`", self.title)];
        if let Some(done) = self.checkbox {
            parts.push(format!(
                "a checkbox ({})",
                if done { "done" } else { "not done" }
            ));
        }
        for (k, v) in &self.attrs {
            parts.push(format!("`{k}` = `{v}`"));
        }
        parts.join(", ")
    }
}

impl Document {
    /// Set an attribute's value, adding the attribute at the end of the line
    /// if the item doesn't have it. With duplicate keys, the first one is set.
    pub fn set_attr(&mut self, index: usize, key: &str, value: &str) -> Result<(), EditError> {
        if self.item(index)?.entry.is_some() {
            return self.entry_set_attr(index, key, value);
        }
        check_key(key)?;
        let value = single_line(value)?.trim();
        let item = self.item(index)?;
        let text = &self.lines[item.line].text;
        let sep = &self.syntax.separator;

        let mut expected = Expected::of(item);
        let new_text = match item.attrs.iter().position(|a| a.key == key) {
            Some(pos) => {
                expected.attrs[pos].1 = value.to_string();
                let span = item.attrs[pos].value_span.clone();
                let needs_space = !value.is_empty()
                    && span.is_empty()
                    && !text[..span.start].ends_with(char::is_whitespace);
                let with = if needs_space {
                    format!(" {value}")
                } else {
                    value.to_string()
                };
                replace(text, span, &with)
            }
            None => {
                expected.attrs.push((key.to_string(), value.to_string()));
                let attr = format_attr(key, sep, value);
                let end = text.trim_end().len();
                if end <= item.content_start {
                    replace(text, item.content_start..item.content_start, &attr)
                } else {
                    replace(text, end..end, &format!(" {attr}"))
                }
            }
        };
        self.commit_line(index, new_text, &expected, value)
    }

    /// Remove an attribute. With duplicate keys, the first one is removed.
    pub fn remove_attr(&mut self, index: usize, key: &str) -> Result<(), EditError> {
        if self.item(index)?.entry.is_some() {
            return self.entry_remove_attr(index, key);
        }
        let item = self.item(index)?;
        let text = &self.lines[item.line].text;
        let pos = item
            .attrs
            .iter()
            .position(|a| a.key == key)
            .ok_or_else(|| EditError::NoSuchAttr {
                key: key.to_string(),
            })?;
        let attr = &item.attrs[pos];
        let range = if pos == 0 && item.title.is_empty() {
            // Nothing before it: remove up to the next attribute's key.
            let end = item
                .attrs
                .get(1)
                .map_or(attr.value_span.end, |next| next.key_span.start);
            attr.key_span.start..end
        } else {
            // Remove from the end of whatever comes before it.
            let start = match pos {
                0 => item.title_span.end,
                _ => item.attrs[pos - 1].value_span.end,
            };
            start..attr.value_span.end
        };
        let mut expected = Expected::of(item);
        expected.attrs.remove(pos);
        let new_text = replace(text, range, "");
        self.commit_line(index, new_text, &expected, key)
    }

    /// Rename an attribute's key, keeping its value.
    pub fn rename_attr(&mut self, index: usize, from: &str, to: &str) -> Result<(), EditError> {
        if self.item(index)?.entry.is_some() {
            return self.entry_rename_attr(index, from, to);
        }
        check_key(to)?;
        let item = self.item(index)?;
        if from != to && item.attr(to).is_some() {
            return Err(EditError::DuplicateKey {
                key: to.to_string(),
            });
        }
        let pos = item
            .attrs
            .iter()
            .position(|a| a.key == from)
            .ok_or_else(|| EditError::NoSuchAttr {
                key: from.to_string(),
            })?;
        let mut expected = Expected::of(item);
        expected.attrs[pos].0 = to.to_string();
        let new_text = replace(
            &self.lines[item.line].text,
            item.attrs[pos].key_span.clone(),
            to,
        );
        self.commit_line(index, new_text, &expected, to)
    }

    /// Change an item's title, keeping its checkbox and attributes.
    pub fn set_title(&mut self, index: usize, title: &str) -> Result<(), EditError> {
        if self.item(index)?.entry.is_some() {
            return self.entry_set_title(index, title);
        }
        let title = single_line(title)?.trim();
        let item = self.item(index)?;
        let text = &self.lines[item.line].text;
        let span = item.title_span.clone();
        let next_attr = item.attrs.first().map(|a| a.key_span.start);

        let new_text = match (title.is_empty(), next_attr) {
            // Removing the title: also remove the space before the attributes.
            (true, Some(attr_start)) => replace(text, span.start..attr_start, ""),
            // Adding a title in front of attributes: add a space after it.
            (false, Some(attr_start)) if span.end == attr_start => {
                replace(text, span, &format!("{title} "))
            }
            _ => replace(text, span, title),
        };
        let mut expected = Expected::of(item);
        expected.title = title.to_string();
        self.commit_line(index, new_text, &expected, title)
    }

    /// Check or uncheck an item, adding a checkbox if it has none. Returns
    /// whether the item is now done.
    pub fn toggle_done(&mut self, index: usize) -> Result<bool, EditError> {
        let item = self.item(index)?;
        if item.entry.is_some() {
            return Err(EditError::NoCheckbox);
        }
        let text = &self.lines[item.line].text;
        let done = !item.is_done();
        let mark = if done { "x" } else { " " };
        let new_text = match &item.checkbox_span {
            Some(span) => replace(text, span.start + 1..span.start + 2, mark),
            None => {
                let at = item.content_start;
                replace(text, at..at, &format!("[{mark}] "))
            }
        };
        let mut expected = Expected::of(item);
        expected.checkbox = Some(done);
        self.commit_line(index, new_text, &expected, "[x]")?;
        Ok(done)
    }

    /// Set several attributes as one edit: all of them are written, or none.
    /// An empty value removes the attribute, if the item has it.
    pub fn set_attrs(&mut self, index: usize, attrs: &[(String, String)]) -> Result<(), EditError> {
        let mut doc = self.clone();
        for (key, value) in attrs {
            if !value.trim().is_empty() {
                doc.set_attr(index, key, value)?;
            } else if doc.item(index)?.attrs.iter().any(|a| &a.key == key) {
                doc.remove_attr(index, key)?;
            }
        }
        *self = doc;
        Ok(())
    }

    /// Tick or untick an item, adding a checkbox if it has none, and set
    /// attributes with it, as one edit: all of it is written, or none of it.
    /// An empty value removes the attribute, if the item has it. With an
    /// archive, a done item moves into it and one that isn't done moves out
    /// (see [`Archive`]). Returns the item's index, which changes if it
    /// moved, or `None` if it isn't a row where it went.
    pub fn set_done(
        &mut self,
        index: usize,
        done: bool,
        attrs: &[(String, String)],
        archive: Option<&Archive>,
    ) -> Result<Option<usize>, EditError> {
        let mut doc = self.clone();
        if doc.item(index)?.is_done() != done {
            doc.toggle_done(index)?;
        }
        doc.set_attrs(index, attrs)?;
        let index = match archive {
            Some(archive) => doc.file_in_archive(index, archive)?,
            None => Some(index),
        };
        *self = doc;
        Ok(index)
    }

    /// Add a new item. Its bullet and indent are copied from the item it goes
    /// after (numbered bullets count up), or `-` with no indent if there is no
    /// item to copy. Returns the new item's index, or `None` if it isn't a row
    /// (for example, an item without attributes when `syntax.rows` is
    /// `tagged`).
    pub fn add_item(&mut self, at: InsertAt, new: &NewItem) -> Result<Option<usize>, EditError> {
        if self.syntax.entry_level.is_some() {
            return self.add_entry(at, new);
        }
        let title = single_line(&new.title)?.trim();
        let mut attrs = Vec::with_capacity(new.attrs.len());
        for (key, value) in &new.attrs {
            check_key(key)?;
            attrs.push((key.clone(), single_line(value)?.trim().to_string()));
        }

        let (reference, position) = self.insert_position(&at)?;
        // Below an item, numbered bullets count up; above one, its bullet is
        // used as it is.
        let above = matches!(at, InsertAt::Start | InsertAt::StartOfSection(_));
        let (indent, bullet) = match reference {
            Some(item) if above => (item.indent.clone(), item.bullet.clone()),
            Some(item) => (item.indent.clone(), next_bullet(&item.bullet)),
            None => (String::new(), "-".to_string()),
        };

        let mut parts = Vec::new();
        if let Some(done) = new.checkbox {
            parts.push(if done { "[x]" } else { "[ ]" }.to_string());
        }
        if !title.is_empty() {
            parts.push(title.to_string());
        }
        for (key, value) in &attrs {
            parts.push(format_attr(key, &self.syntax.separator, value));
        }
        let text = format!("{indent}{bullet} {}", parts.join(" "));

        let expected = Expected {
            checkbox: new.checkbox,
            title: title.to_string(),
            attrs,
        };
        self.verify(0, &text, &expected, title)?;

        let new_lines = match position {
            Position::Line(line) => {
                self.insert_lines(line, vec![text]);
                line
            }
            Position::BelowHeading(heading) => self.insert_below_heading(heading, vec![text]),
            Position::AboveLine(line) => self.insert_above(line, vec![text]),
            Position::EndOfFile => {
                let mut lines = Vec::new();
                if self.lines.last().is_some_and(|l| !l.text.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push(text);
                let item_line = self.lines.len() + lines.len() - 1;
                self.insert_lines(self.lines.len(), lines);
                item_line
            }
        };
        self.reparse();
        Ok(self.items.iter().position(|i| i.line == new_lines))
    }

    /// Delete an item along with its sub-items and continuation lines.
    pub fn delete_item(&mut self, index: usize) -> Result<(), EditError> {
        if self.item(index)?.entry.is_some() {
            return self.entry_delete(index);
        }
        let item = self.item(index)?;
        let range = item.line..item.end_line;
        self.lines.drain(range);
        self.reparse();
        Ok(())
    }

    /// Move an item, with its sub-items and the text that continues it, to
    /// another section: below the last item directly under a heading (or
    /// right below the heading if it has none), under a new heading at the
    /// end of the file, or below the file's last item. The lines are kept as
    /// they are, except that their indent becomes that of the items they
    /// join. Moving an item to the section it's in changes nothing. Returns
    /// the item's new index, or `None` if it isn't a row where it went.
    pub fn move_item(&mut self, index: usize, to: MoveTo) -> Result<Option<usize>, EditError> {
        if self.item(index)?.entry.is_some() {
            return self.entry_move(index, to);
        }
        let item = self.item(index)?;
        let (start, end) = (item.line, item.end_line);
        let expected = Expected::of(item);
        let old_indent = item.indent.clone();
        let headings = crate::parser::headings(&self.lines, &self.syntax.separator);
        // The heading the item is directly under.
        let own = headings.iter().rfind(|h| h.line < start);
        let level = own.map(|h| h.level);
        let block = self.block(start, end);

        let mut doc = self.clone();
        let to = match to {
            MoveTo::Heading(line) => {
                // Taking the item out removes lines, but never a heading, so
                // the heading is found again by its place among them.
                let place = headings
                    .iter()
                    .position(|h| h.line == line)
                    .ok_or(EditError::NoSuchHeading { line })?;
                if own.is_some_and(|h| h.line == line) {
                    return Ok(Some(index));
                }
                doc.take_lines(start, end);
                doc.reparse();
                let after = crate::parser::headings(&doc.lines, &doc.syntax.separator);
                let heading = after
                    .get(place)
                    .map(|h| h.line)
                    .ok_or(EditError::NoSuchHeading { line })?;
                MoveTo::Heading(heading)
            }
            other => {
                doc.take_lines(start, end);
                doc.reparse();
                other
            }
        };
        let item_line = doc.place_block(&block, &old_indent, to, level)?;
        doc.reparse();
        let new_index = doc.check_moved(item_line, &expected)?;
        *self = doc;
        Ok(new_index)
    }

    /// Move an item, with its sub-items and the text that continues it, into
    /// another document: under one of its headings, under a new heading at
    /// its end (at the level of the item's own heading), or below its last
    /// item. The lines are kept as they are, except for their indent, and
    /// take the other document's line endings. Both documents change only if
    /// it works. Returns the item's index in the other document, or `None` if
    /// it isn't a row there.
    pub fn move_item_into(
        &mut self,
        index: usize,
        other: &mut Document,
        to: MoveTo,
    ) -> Result<Option<usize>, EditError> {
        let item = self.item(index)?;
        let (start, end) = (item.line, item.end_line);
        let expected = Expected::of(item);
        let old_indent = item.indent.clone();
        let level = crate::parser::headings(&self.lines, &self.syntax.separator)
            .iter()
            .rfind(|h| h.line < start)
            .map(|h| h.level);
        let block = self.block(start, end);

        let mut into = other.clone();
        let item_line = into.place_block(&block, &old_indent, to, level)?;
        into.reparse();
        let new_index = into.check_moved(item_line, &expected)?;
        let mut from = self.clone();
        from.take_lines(start, end);
        from.reparse();
        *self = from;
        *other = into;
        Ok(new_index)
    }

    /// The text of lines `start..end`.
    fn block(&self, start: usize, end: usize) -> Vec<String> {
        self.lines[start..end]
            .iter()
            .map(|l| l.text.clone())
            .collect()
    }

    /// Put an item's lines, indented by `old_indent`, where `to` says. A new
    /// heading has level `level` if it's given, or that of the last heading.
    /// Returns the item's line.
    fn place_block(
        &mut self,
        block: &[String],
        old_indent: &str,
        to: MoveTo,
        level: Option<usize>,
    ) -> Result<usize, EditError> {
        let headings = crate::parser::headings(&self.lines, &self.syntax.separator);
        match to {
            MoveTo::Heading(line) => {
                let place = headings
                    .iter()
                    .position(|h| h.line == line)
                    .ok_or(EditError::NoSuchHeading { line })?;
                // The heading's own lines go up to the next heading of any level.
                let next = headings.get(place + 1).map_or(self.lines.len(), |h| h.line);
                let reference =
                    last_item(self.items.iter().filter(|i| i.line > line && i.line < next))
                        .map(|r| (r.end_line, r.indent.clone()));
                Ok(match reference {
                    Some((at, indent)) => {
                        self.insert_lines(at, reindent(block, old_indent, &indent));
                        at
                    }
                    None => self.insert_below_heading(line, reindent(block, old_indent, "")),
                })
            }
            MoveTo::NewHeading(text) => {
                let level = level.or(headings.last().map(|h| h.level)).unwrap_or(1);
                let heading = heading_line(level, &text)?;
                Ok(self.append_lines(
                    vec![heading, String::new()],
                    reindent(block, old_indent, ""),
                ))
            }
            MoveTo::End => {
                let reference =
                    last_item(self.items.iter()).map(|r| (r.end_line, r.indent.clone()));
                Ok(match reference {
                    Some((at, indent)) => {
                        self.insert_lines(at, reindent(block, old_indent, &indent));
                        at
                    }
                    None => self.append_lines(Vec::new(), reindent(block, old_indent, "")),
                })
            }
        }
    }

    /// Add `before` then `block` at the end of the file, after a blank line
    /// if the file doesn't end with one. Returns the line `block` starts on.
    fn append_lines(&mut self, before: Vec<String>, block: Vec<String>) -> usize {
        let mut lines = Vec::new();
        if self.lines.last().is_some_and(|l| !l.text.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.extend(before);
        let item_line = self.lines.len() + lines.len();
        lines.extend(block);
        let at = self.lines.len();
        self.insert_lines(at, lines);
        item_line
    }

    /// After moving an item to `line`: its index, if it's a row, once it's
    /// checked to read back as it did.
    fn check_moved(&self, line: usize, expected: &Expected) -> Result<Option<usize>, EditError> {
        let new_index = self.items.iter().position(|i| i.line == line);
        if let Some(moved) = new_index.and_then(|i| self.items.get(i)) {
            let read_back = Expected::of(moved);
            if &read_back != expected {
                return Err(EditError::WouldChangeMeaning {
                    text: expected.title.clone(),
                    read_back: read_back.describe(),
                });
            }
        }
        Ok(new_index)
    }

    /// Insert lines right below a heading, with a blank line between, and
    /// one after if the next line isn't blank. Returns the first inserted
    /// line that isn't blank.
    fn insert_below_heading(&mut self, heading: usize, block: Vec<String>) -> usize {
        let mut line = heading + 1;
        let mut lines = Vec::new();
        if self.is_blank(line) {
            line += 1;
        } else {
            lines.push(String::new());
        }
        let first = line + lines.len();
        lines.extend(block);
        if line < self.lines.len() && !self.is_blank(line) {
            lines.push(String::new());
        }
        self.insert_lines(line, lines);
        first
    }

    /// Insert lines right above line `at`, with a blank line between, and
    /// one before if the line above isn't blank. Returns the first inserted
    /// line that isn't blank.
    fn insert_above(&mut self, at: usize, block: Vec<String>) -> usize {
        let at = at.min(self.lines.len());
        let mut lines = Vec::new();
        if at > 0 && !self.is_blank(at - 1) {
            lines.push(String::new());
        }
        let first = at + lines.len();
        lines.extend(block);
        if at < self.lines.len() && !self.is_blank(at) {
            lines.push(String::new());
        }
        self.insert_lines(at, lines);
        first
    }

    /// Take out lines `start..end`, for moving them, without leaving extra
    /// blank lines: if there are blank lines on both sides, the ones after
    /// go, and blank lines left at the start or end of the file go too. If
    /// the file didn't end with a newline, it still doesn't.
    fn take_lines(&mut self, start: usize, end: usize) {
        let no_newline = self
            .lines
            .last()
            .is_some_and(|l| l.ending == LineEnding::None);
        self.lines.drain(start..end);

        let blanks_from = |lines: &[Line], at: usize| {
            lines[at.min(lines.len())..]
                .iter()
                .take_while(|l| l.text.trim().is_empty())
                .count()
        };
        let blank_before = start > 0 && self.is_blank(start - 1);
        if blank_before || start == 0 {
            // The blank lines after the gap.
            let after = blanks_from(&self.lines, start);
            self.lines.drain(start..start + after);
        }
        if start >= self.lines.len() {
            // The gap is at the end: blank lines before it go.
            let before = self.lines[..start.min(self.lines.len())]
                .iter()
                .rev()
                .take_while(|l| l.text.trim().is_empty())
                .count();
            let len = self.lines.len();
            self.lines.truncate(len - before);
        }
        if no_newline && let Some(last) = self.lines.last_mut() {
            last.ending = LineEnding::None;
        }
    }

    /// Save the document to `path` safely: the text is written to a temporary
    /// file in the same folder, which is then renamed over the original.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        save_text(path, &self.to_text())
    }

    fn item(&self, index: usize) -> Result<&Item, EditError> {
        self.items.get(index).ok_or(EditError::NoSuchItem { index })
    }

    fn is_blank(&self, line: usize) -> bool {
        self.lines
            .get(line)
            .is_some_and(|l| l.text.trim().is_empty())
    }

    /// Check that `text` reads back as `expected` when parsed on its own.
    fn verify(
        &self,
        line: usize,
        text: &str,
        expected: &Expected,
        input: &str,
    ) -> Result<(), EditError> {
        let parsed = parse_line(line, text, &self.syntax.separator);
        let read_back = parsed.as_ref().map(Expected::of);
        if read_back.as_ref() == Some(expected) {
            return Ok(());
        }
        Err(EditError::WouldChangeMeaning {
            text: input.to_string(),
            read_back: read_back.map_or_else(
                || "something other than a list item".to_string(),
                |e| e.describe(),
            ),
        })
    }

    /// Replace the text of an item's line, if it reads back as expected.
    fn commit_line(
        &mut self,
        index: usize,
        text: String,
        expected: &Expected,
        input: &str,
    ) -> Result<(), EditError> {
        let line = self.item(index)?.line;
        self.verify(line, &text, expected, input)?;
        self.lines[line].text = text;
        self.reparse();
        Ok(())
    }

    /// Where a new item goes, and the item to copy its bullet and indent from.
    fn insert_position(&self, at: &InsertAt) -> Result<(Option<&Item>, Position), EditError> {
        match at {
            InsertAt::Start => {
                let first = first_item(self.items.iter());
                Ok(match first {
                    Some(item) => (Some(item), Position::Line(item.line)),
                    None => (None, Position::EndOfFile),
                })
            }
            InsertAt::StartOfSection(name) => {
                let heading = crate::parser::headings(&self.lines, &self.syntax.separator)
                    .into_iter()
                    .find(|h| &h.text == name)
                    .ok_or_else(|| EditError::NoSuchSection { name: name.clone() })?;
                let first = first_item(self.items.iter().filter(|i| {
                    i.line > heading.line
                        && i.line < heading.end_line
                        && i.section.as_deref() == Some(name.as_str())
                }));
                Ok(match first {
                    Some(item) => (Some(item), Position::Line(item.line)),
                    None => (None, Position::BelowHeading(heading.line)),
                })
            }
            InsertAt::After(index) => {
                let item = self.item(*index)?;
                Ok((Some(item), Position::Line(item.end_line)))
            }
            InsertAt::EndOfSection(name) => {
                let heading = crate::parser::headings(&self.lines, &self.syntax.separator)
                    .into_iter()
                    .find(|h| &h.text == name)
                    .ok_or_else(|| EditError::NoSuchSection { name: name.clone() })?;
                let last = last_item(self.items.iter().filter(|i| {
                    i.line > heading.line
                        && i.line < heading.end_line
                        && i.section.as_deref() == Some(name.as_str())
                }));
                Ok(match last {
                    Some(item) => (Some(item), Position::Line(item.end_line)),
                    None => (None, Position::BelowHeading(heading.line)),
                })
            }
            InsertAt::End => {
                let last = last_item(self.items.iter());
                Ok(match last {
                    Some(item) => (Some(item), Position::Line(item.end_line)),
                    None => (None, Position::EndOfFile),
                })
            }
            InsertAt::Before(line) => {
                let last = last_item(self.items.iter().filter(|i| i.line < *line));
                Ok(match last {
                    Some(item) => (Some(item), Position::Line(item.end_line)),
                    None => (None, Position::AboveLine(*line)),
                })
            }
        }
    }

    /// Insert lines before line `at` (or at the end of the file), keeping the
    /// file's line ending style, and whether its last line ends with one.
    fn insert_lines(&mut self, at: usize, texts: Vec<String>) {
        let ending = self.line_ending();
        let mut new: Vec<Line> = texts
            .into_iter()
            .map(|text| Line { text, ending })
            .collect();
        if at >= self.lines.len()
            && let Some(last) = self.lines.last_mut()
            && last.ending == LineEnding::None
        {
            last.ending = ending;
            if let Some(new_last) = new.last_mut() {
                new_last.ending = LineEnding::None;
            }
        }
        let at = at.min(self.lines.len());
        self.lines.splice(at..at, new);
    }
}

/// The first top-level item, or the first item of any depth if none are
/// top-level.
fn first_item<'a>(items: impl Iterator<Item = &'a Item> + Clone) -> Option<&'a Item> {
    items
        .clone()
        .find(|i| i.depth == 0)
        .or_else(|| items.into_iter().next())
}

/// The last top-level item, or the last item of any depth if none are
/// top-level.
fn last_item<'a>(items: impl DoubleEndedIterator<Item = &'a Item> + Clone) -> Option<&'a Item> {
    items
        .clone()
        .rfind(|i| i.depth == 0)
        .or_else(|| items.last())
}

enum Position {
    /// Insert before this line.
    Line(usize),
    /// Insert below the heading on this line, with blank lines around it.
    BelowHeading(usize),
    /// Append to the end of the file, after a blank line.
    EndOfFile,
    /// Insert right above this line, with a blank line between.
    AboveLine(usize),
}

/// Write `text` to `path` safely: write a temporary file in the same folder,
/// then rename it over the original. If `path` is a symlink, the file it
/// points to is replaced and the link is kept. The original file's
/// permissions are kept.
pub fn save_text(path: &Path, text: &str) -> io::Result<()> {
    let target = match fs::canonicalize(path) {
        Ok(real) => real,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // A new file: make it first, so it gets the permissions any new
            // file in the folder would, rather than a temp file's private
            // ones. If saving fails, it's taken away again.
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)?;
            return write_over(path, text).inspect_err(|_| {
                let _ = fs::remove_file(path);
            });
        }
        Err(e) => return Err(e),
    };
    write_over(&target, text)
}

/// Write `text` to a temp file next to `target`, with its permissions, then
/// rename it over `target`.
fn write_over(target: &Path, text: &str) -> io::Result<()> {
    let dir = match target.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let mut temp = tempfile::Builder::new()
        .prefix(".clate-")
        .suffix(".tmp")
        .tempfile_in(&dir)?;
    temp.write_all(text.as_bytes())?;
    temp.as_file().sync_all()?;
    if let Ok(meta) = fs::metadata(target) {
        fs::set_permissions(temp.path(), meta.permissions())?;
    }
    temp.persist(target).map_err(|e| e.error)?;
    Ok(())
}

fn check_key(key: &str) -> Result<(), EditError> {
    if is_valid_key(key) {
        Ok(())
    } else {
        Err(EditError::InvalidKey {
            key: key.to_string(),
        })
    }
}

/// Lines with the indent `from` changed to `to`. Lines that don't start
/// with `from`, like blank lines, are kept as they are.
fn reindent(lines: &[String], from: &str, to: &str) -> Vec<String> {
    lines
        .iter()
        .map(|line| match line.strip_prefix(from) {
            Some(rest) if from != to && !line.trim().is_empty() => format!("{to}{rest}"),
            _ => line.clone(),
        })
        .collect()
}

/// A heading at `level` with this text, if it reads back as that.
pub(crate) fn heading_line(level: usize, text: &str) -> Result<String, EditError> {
    let text = single_line(text)?.trim();
    if text.is_empty() {
        return Err(EditError::EmptyHeading);
    }
    let heading = format!("{} {text}", "#".repeat(level));
    match crate::parser::heading(&heading) {
        Some((l, t)) if l == level && t == text => Ok(heading),
        other => Err(EditError::WouldChangeMeaning {
            text: text.to_string(),
            read_back: match other {
                Some((_, t)) => format!("the heading `{t}`"),
                None => "something that isn't a heading".to_string(),
            },
        }),
    }
}

fn single_line(text: &str) -> Result<&str, EditError> {
    if text.contains(['\n', '\r']) {
        Err(EditError::Multiline)
    } else {
        Ok(text)
    }
}

fn format_attr(key: &str, separator: &str, value: &str) -> String {
    if value.is_empty() {
        format!("{key}{separator}")
    } else {
        format!("{key}{separator} {value}")
    }
}

fn replace(text: &str, range: Range<usize>, with: &str) -> String {
    let mut out = String::with_capacity(text.len() + with.len());
    out.push_str(&text[..range.start]);
    out.push_str(with);
    out.push_str(&text[range.end..]);
    out
}

/// The bullet for an item below one with `bullet`: the same, or the next
/// number for numbered lists.
fn next_bullet(bullet: &str) -> String {
    let digits: String = bullet.chars().take_while(char::is_ascii_digit).collect();
    match digits.parse::<u64>() {
        Ok(n) => format!("{}{}", n.saturating_add(1), &bullet[digits.len()..]),
        Err(_) => bullet.to_string(),
    }
}
