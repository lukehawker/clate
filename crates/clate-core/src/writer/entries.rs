//! Edits to entries: headings with `key:: value` lines under them. An
//! entry's fields are on their own lines, and it's a block of lines (its
//! heading, fields, body and child entries) that moves as one.

use super::{
    EditError, Expected, InsertAt, MoveTo, NewItem, check_key, format_attr, heading_line, replace,
    single_line,
};
use crate::model::{Document, Entry, Item};
use crate::parser::headings;

/// Where an entry's block goes when it moves.
enum Place {
    /// At the end of the block of the heading on this line.
    EndOf(usize),
    /// At the end of the file.
    EndOfFile,
    /// Under a new heading at this level, at the end of the file.
    NewHeading(String, usize),
}

impl Document {
    fn entry(&self, index: usize) -> Result<(&Item, &Entry), EditError> {
        let item = self.item(index)?;
        let entry = item.entry.as_ref().ok_or(EditError::NoSuchItem { index })?;
        Ok((item, entry))
    }

    /// The level of new entries that aren't inside another: 3 for `###`.
    fn entry_level(&self) -> usize {
        self.syntax.entry_level.unwrap_or(3)
    }

    /// The text of an item, apart from its own line: an entry's body, or the
    /// lines that continue a list item and its sub-items, without the indent
    /// they share.
    pub fn body(&self, index: usize) -> String {
        let Some(item) = self.items.get(index) else {
            return String::new();
        };
        let range = match &item.entry {
            Some(entry) => entry.body.clone(),
            None => item.line + 1..item.end_line,
        };
        let lines: Vec<&str> = self.lines[range].iter().map(|l| l.text.as_str()).collect();
        let indent = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        lines
            .iter()
            .map(|l| l.get(indent..).unwrap_or("").trim_end())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Make an edit to a copy, and keep it if the entry whose heading is on
    /// line `heading` reads back as `expected`.
    fn commit_entry(
        &mut self,
        mut doc: Document,
        heading: usize,
        expected: &Expected,
        input: &str,
    ) -> Result<(), EditError> {
        doc.reparse();
        match doc.items.iter().find(|i| i.line == heading) {
            Some(item) if &Expected::of(item) == expected => {
                *self = doc;
                Ok(())
            }
            other => Err(EditError::WouldChangeMeaning {
                text: input.to_string(),
                read_back: other.map_or_else(
                    || "a heading without fields".to_string(),
                    |i| Expected::of(i).describe(),
                ),
            }),
        }
    }

    pub(super) fn entry_set_attr(
        &mut self,
        index: usize,
        key: &str,
        value: &str,
    ) -> Result<(), EditError> {
        check_key(key)?;
        let value = single_line(value)?.trim();
        let (item, entry) = self.entry(index)?;
        let mut expected = Expected::of(item);
        let mut doc = self.clone();
        match item.attrs.iter().position(|a| a.key == key) {
            Some(pos) => {
                expected.attrs[pos].1 = value.to_string();
                let attr = &item.attrs[pos];
                let text = &self.lines[attr.line].text;
                let span = attr.value_span.clone();
                let needs_space = !value.is_empty()
                    && span.is_empty()
                    && !text[..span.start].ends_with(char::is_whitespace);
                let with = if needs_space {
                    format!(" {value}")
                } else {
                    value.to_string()
                };
                doc.lines[attr.line].text = replace(text, span, &with);
            }
            None => {
                expected.attrs.push((key.to_string(), value.to_string()));
                let line = format_attr(key, &self.syntax.separator, value);
                doc.insert_lines(entry.fields.end, vec![line]);
            }
        }
        self.commit_entry(doc, item.line, &expected, value)
    }

    pub(super) fn entry_remove_attr(&mut self, index: usize, key: &str) -> Result<(), EditError> {
        let (item, _) = self.entry(index)?;
        let pos = item
            .attrs
            .iter()
            .position(|a| a.key == key)
            .ok_or_else(|| EditError::NoSuchAttr {
                key: key.to_string(),
            })?;
        if item.attrs.len() == 1 {
            return Err(EditError::EntryNeedsAField);
        }
        let attr = &item.attrs[pos];
        let on_line: Vec<&crate::model::Attr> =
            item.attrs.iter().filter(|a| a.line == attr.line).collect();
        let mut doc = self.clone();
        if on_line.len() == 1 {
            doc.lines.remove(attr.line);
        } else {
            let at = on_line
                .iter()
                .position(|a| a.key_span == attr.key_span)
                .unwrap_or(0);
            let range = match at {
                // The first on its line: up to the next one's key.
                0 => attr.key_span.start..on_line[1].key_span.start,
                // From the end of the one before.
                _ => on_line[at - 1].value_span.end..attr.value_span.end,
            };
            doc.lines[attr.line].text = replace(&self.lines[attr.line].text, range, "");
        }
        let mut expected = Expected::of(item);
        expected.attrs.remove(pos);
        self.commit_entry(doc, item.line, &expected, key)
    }

    pub(super) fn entry_rename_attr(
        &mut self,
        index: usize,
        from: &str,
        to: &str,
    ) -> Result<(), EditError> {
        check_key(to)?;
        let (item, _) = self.entry(index)?;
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
        let attr = &item.attrs[pos];
        let mut doc = self.clone();
        doc.lines[attr.line].text = replace(&self.lines[attr.line].text, attr.key_span.clone(), to);
        let mut expected = Expected::of(item);
        expected.attrs[pos].0 = to.to_string();
        self.commit_entry(doc, item.line, &expected, to)
    }

    pub(super) fn entry_set_title(&mut self, index: usize, title: &str) -> Result<(), EditError> {
        let title = single_line(title)?.trim();
        if title.is_empty() {
            return Err(EditError::EmptyHeading);
        }
        let (item, _) = self.entry(index)?;
        let mut doc = self.clone();
        doc.lines[item.line].text =
            replace(&self.lines[item.line].text, item.title_span.clone(), title);
        let mut expected = Expected::of(item);
        expected.title = title.to_string();
        self.commit_entry(doc, item.line, &expected, title)
    }

    /// Add an entry: below the item `at` names, at its level, or at the end
    /// or start of the file or a section, as `###`.
    pub(super) fn add_entry(
        &mut self,
        at: InsertAt,
        new: &NewItem,
    ) -> Result<Option<usize>, EditError> {
        let title = single_line(&new.title)?.trim();
        if title.is_empty() {
            return Err(EditError::EmptyHeading);
        }
        let mut lines = Vec::with_capacity(new.attrs.len() + 1);
        let mut attrs = Vec::with_capacity(new.attrs.len());
        for (key, value) in &new.attrs {
            check_key(key)?;
            let value = single_line(value)?.trim().to_string();
            lines.push(format_attr(key, &self.syntax.separator, &value));
            attrs.push((key.clone(), value));
        }
        let hs = headings(&self.lines, &self.syntax.separator);
        let section = |name: &str| {
            hs.iter()
                .find(|h| h.text == name)
                .ok_or_else(|| EditError::NoSuchSection {
                    name: name.to_string(),
                })
        };
        let level = self.entry_level();
        let (line, level) = match &at {
            InsertAt::After(index) => {
                let item = self.item(*index)?;
                let level = item.entry.as_ref().map_or(level, |e| e.level);
                (item.end_line, level)
            }
            InsertAt::End => (self.lines.len(), level),
            InsertAt::Start => (
                self.items.first().map_or(self.lines.len(), |i| i.line),
                level,
            ),
            InsertAt::EndOfSection(name) => (section(name)?.end_line, level),
            InsertAt::StartOfSection(name) => {
                let h = section(name)?;
                let first = hs.iter().find(|s| s.line > h.line && s.line < h.end_line);
                (first.map_or(h.end_line, |s| s.line), level)
            }
            InsertAt::Before(line) => (*line, level),
        };
        lines.insert(0, heading_line(level, title)?);

        let mut doc = self.clone();
        let heading = doc.insert_above(line, lines);
        doc.reparse();
        let index = doc.items.iter().position(|i| i.line == heading);
        if let Some(item) = index.and_then(|i| doc.items.get(i)) {
            let expected = Expected {
                checkbox: None,
                title: title.to_string(),
                attrs,
            };
            if Expected::of(item) != expected {
                return Err(EditError::WouldChangeMeaning {
                    text: title.to_string(),
                    read_back: Expected::of(item).describe(),
                });
            }
        }
        *self = doc;
        Ok(index)
    }

    pub(super) fn entry_delete(&mut self, index: usize) -> Result<(), EditError> {
        let (item, _) = self.entry(index)?;
        let (start, end) = (item.line, item.end_line);
        self.take_lines(start, end);
        self.reparse();
        Ok(())
    }

    /// Move an entry to another section, as an entry of the top level.
    pub(super) fn entry_move(
        &mut self,
        index: usize,
        to: MoveTo,
    ) -> Result<Option<usize>, EditError> {
        let (item, _) = self.entry(index)?;
        let level = self.entry_level();
        let place = match to {
            MoveTo::Heading(line) => {
                let own = headings(&self.lines, &self.syntax.separator)
                    .into_iter()
                    .rfind(|h| h.line < item.line && h.level < level);
                if own.is_some_and(|h| h.line == line) && item.depth == 0 {
                    return Ok(Some(index));
                }
                Place::EndOf(line)
            }
            MoveTo::NewHeading(text) => Place::NewHeading(text, level.saturating_sub(1).max(1)),
            MoveTo::End => Place::EndOfFile,
        };
        self.relocate(index, place, level)
    }

    /// Put an entry inside another, at the end of its block and one level
    /// below it, or with `None`, back at the end of its section as an entry
    /// of the top level. Its children go with it. Returns its new index.
    pub fn set_parent(
        &mut self,
        index: usize,
        parent: Option<usize>,
    ) -> Result<Option<usize>, EditError> {
        let (item, entry) = self.entry(index)?;
        match parent {
            Some(p) => {
                let (target, target_entry) = self.entry(p)?;
                if target.line >= item.line && target.line < item.end_line {
                    return Err(EditError::ParentInside);
                }
                if entry.parent.as_deref() == Some(target.title.as_str())
                    && entry.level == target_entry.level + 1
                {
                    return Ok(Some(index));
                }
                let (line, level) = (target.line, target_entry.level + 1);
                self.relocate(index, Place::EndOf(line), level)
            }
            None => {
                if entry.parent.is_none() {
                    return Ok(Some(index));
                }
                let level = self.entry_level();
                let section = headings(&self.lines, &self.syntax.separator)
                    .into_iter()
                    .rfind(|h| h.line < item.line && h.level < level);
                let place = section.map_or(Place::EndOfFile, |h| Place::EndOf(h.line));
                self.relocate(index, place, level)
            }
        }
    }

    /// Move an entry's block to `place`, with its heading at `level` and its
    /// children's headings moved by as many levels.
    fn relocate(
        &mut self,
        index: usize,
        place: Place,
        level: usize,
    ) -> Result<Option<usize>, EditError> {
        let (item, entry) = self.entry(index)?;
        let (start, end) = (item.line, item.end_line);
        let expected = Expected::of(item);
        let delta = level as isize - entry.level as isize;
        let in_block: Vec<(usize, usize)> = headings(&self.lines, &self.syntax.separator)
            .into_iter()
            .filter(|h| h.line >= start && h.line < end)
            .map(|h| (h.line, h.level))
            .collect();
        if in_block.iter().any(|(_, l)| *l as isize + delta > 6) {
            return Err(EditError::TooDeep);
        }
        let mut block = self.block(start, end);
        for (line, old) in &in_block {
            let text = &block[line - start];
            let lead = text.len() - text.trim_start_matches(' ').len();
            let new = (*old as isize + delta).max(1) as usize;
            block[line - start] = format!(
                "{}{}{}",
                &text[..lead],
                "#".repeat(new),
                &text[lead + old..]
            );
        }
        if let Place::EndOf(line) = place
            && line >= start
            && line < end
        {
            return Err(EditError::ParentInside);
        }

        let mut doc = self.clone();
        let before = doc.lines.len();
        doc.take_lines(start, end);
        let removed = before - doc.lines.len();
        doc.reparse();
        let heading = match place {
            Place::EndOf(line) => {
                let line = if line > start { line - removed } else { line };
                let region_end = headings(&doc.lines, &doc.syntax.separator)
                    .into_iter()
                    .find(|h| h.line == line)
                    .ok_or(EditError::NoSuchHeading { line })?
                    .end_line;
                doc.insert_above(region_end, block)
            }
            Place::EndOfFile => doc.append_lines(Vec::new(), block),
            Place::NewHeading(text, heading_level) => {
                let heading = heading_line(heading_level, &text)?;
                doc.append_lines(vec![heading, String::new()], block)
            }
        };
        doc.reparse();
        let new_index = doc.check_moved(heading, &expected)?;
        *self = doc;
        Ok(new_index)
    }
}
