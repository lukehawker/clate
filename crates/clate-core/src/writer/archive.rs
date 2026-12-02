//! Archiving: with an archive heading, ticking an item moves it under that
//! heading, and unticking it moves it back. Everything about where it goes
//! is written as headings, so the file reads as if someone had sorted it by
//! hand.

use super::{EditError, Expected, InsertAt, MoveTo, first_item, heading_line, last_item, reindent};
use crate::model::Document;
use crate::parser::{HeadingLine, headings};

/// Where a database keeps its done items: under a heading with this text, in
/// each of its files, and inside its section if it's one section of them.
///
/// A ticked item moves to the end of the archive, under a heading named
/// after its own section, one level below the archive's, which is added if
/// it isn't there. An item from the section the archive is in goes right
/// under the archive heading, and so does an item above every heading. An
/// unticked item moves back below the items under the first heading
/// outside the archive with that name (added above the archive if it's
/// gone), and archive headings left with nothing under them are taken out.
///
/// The archive is added at the end of the database's section, one level
/// below its heading; or at the end of the file, below its only top-level
/// heading, or beside them if it has several, or as `##` if it has none.
/// Sub-items move with their item, and don't move on their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Archive<'a> {
    /// The archive heading's text.
    pub heading: &'a str,
    /// The database's section, if it's one section of the file.
    pub section: Option<&'a str>,
}

/// The part of a file a database's archive belongs to: the section heading
/// an item is under, by its place among the headings, or the whole file.
#[derive(Clone, Copy)]
struct Scope {
    section: Option<usize>,
}

impl Scope {
    /// The scope of line `line`. `None` if the database is one section of
    /// the file, and the line isn't in it.
    fn around(hs: &[HeadingLine], line: usize, archive: &Archive) -> Option<Scope> {
        match archive.section {
            None => Some(Scope { section: None }),
            Some(name) => hs
                .iter()
                .rposition(|h| h.text == name && h.line < line && line < h.end_line)
                .map(|i| Scope { section: Some(i) }),
        }
    }

    /// Whether heading `i` is in the scope, counting the section's own.
    fn has(self, hs: &[HeadingLine], i: usize) -> bool {
        match self.section {
            None => true,
            Some(s) => hs[s].line <= hs[i].line && hs[i].line < hs[s].end_line,
        }
    }
}

/// Where an item that leaves the archive goes.
enum Back {
    /// Under this heading, by its place among the headings.
    Heading(usize),
    /// Under a new heading with this text, above the archive.
    New(String),
    /// Above the first heading.
    Top,
}

/// The archive heading in the scope, by its place among the headings.
fn find_archive(hs: &[HeadingLine], scope: Scope, name: &str) -> Option<usize> {
    (0..hs.len()).find(|&i| hs[i].text == name && Some(i) != scope.section && scope.has(hs, i))
}

/// Heading `i`'s line in `after`, the headings once the item is taken out.
/// Taking an item out never takes out a heading, so it's there.
fn line_in(after: &[HeadingLine], hs: &[HeadingLine], i: usize) -> Result<usize, EditError> {
    after
        .get(i)
        .map(|h| h.line)
        .ok_or(EditError::NoSuchHeading {
            line: hs.get(i).map_or(0, |h| h.line),
        })
}

/// The heading that heading `i` is under.
fn parent(hs: &[HeadingLine], i: usize) -> Option<usize> {
    hs[..i].iter().rposition(|h| h.level < hs[i].level)
}

/// Whether line `line` is under heading `i`.
fn under(hs: &[HeadingLine], i: usize, line: usize) -> bool {
    hs[i].line < line && line < hs[i].end_line
}

/// The level of an archive added at the end of the file, and the heading it
/// ends up under: one level below the file's only top-level heading, beside
/// them if there are several, and `##` if there are none.
fn new_level(hs: &[HeadingLine]) -> (usize, Option<usize>) {
    let Some(top) = hs.iter().map(|h| h.level).min() else {
        return (2, None);
    };
    let mut tops = (0..hs.len()).filter(|&i| hs[i].level == top);
    match (tops.next(), tops.next()) {
        (Some(only), None) => (top + 1, Some(only)),
        _ => (top, None),
    }
}

impl Document {
    /// Whether an item is under the archive heading.
    pub fn is_archived(&self, index: usize, archive: &Archive) -> bool {
        let Some(item) = self.items.get(index) else {
            return false;
        };
        let hs = headings(&self.lines, &self.syntax.separator);
        Scope::around(&hs, item.line, archive)
            .and_then(|scope| find_archive(&hs, scope, archive.heading))
            .is_some_and(|a| under(&hs, a, item.line))
    }

    /// Where a new item goes, so that it isn't added to the archive: `Start`
    /// and `End` become the place above the archive heading if they'd be in
    /// it. A database of one section adds items directly under its heading,
    /// which the archive isn't, so it keeps them where they are.
    pub fn outside_archive(&self, at: InsertAt, archive: &Archive) -> InsertAt {
        if archive.section.is_some() {
            return at;
        }
        let hs = headings(&self.lines, &self.syntax.separator);
        let Some(a) = find_archive(&hs, Scope { section: None }, archive.heading) else {
            return at;
        };
        let next_to = match at {
            InsertAt::Start => first_item(self.items.iter()),
            InsertAt::End => last_item(self.items.iter()),
            _ => return at,
        };
        match next_to {
            Some(item) if under(&hs, a, item.line) => InsertAt::Before(hs[a].line),
            _ => at,
        }
    }

    /// Move an item into the archive if it's done, or out of it if it
    /// isn't. Returns its new index, or `None` if it isn't a row there.
    pub(super) fn file_in_archive(
        &mut self,
        index: usize,
        archive: &Archive,
    ) -> Result<Option<usize>, EditError> {
        let item = self.item(index)?;
        let hs = headings(&self.lines, &self.syntax.separator);
        let scope = Scope::around(&hs, item.line, archive).filter(|_| item.depth == 0);
        let Some(scope) = scope else {
            return Ok(Some(index));
        };
        let found = find_archive(&hs, scope, archive.heading);
        let inside = found.is_some_and(|a| under(&hs, a, item.line));
        match (item.is_done(), found) {
            (true, _) if !inside => self.archive_item(index, &hs, scope, found, archive.heading),
            (false, Some(a)) if inside => self.unarchive_item(index, &hs, scope, a),
            _ => Ok(Some(index)),
        }
    }

    /// Move an item under the archive heading `found`, or a new one called
    /// `name`, under a heading named after its own section.
    fn archive_item(
        &mut self,
        index: usize,
        hs: &[HeadingLine],
        scope: Scope,
        found: Option<usize>,
        name: &str,
    ) -> Result<Option<usize>, EditError> {
        let item = self.item(index)?;
        let (start, end) = (item.line, item.end_line);
        let expected = Expected::of(item);
        let old_indent = item.indent.clone();
        let block = self.block(start, end);
        let own = hs.iter().rposition(|h| h.line < start);
        // The archive's level, and the heading it's under, whose items need
        // no heading of their own in it.
        let (level, above) = match (found, scope.section) {
            (Some(a), _) => (hs[a].level, parent(hs, a)),
            (None, Some(s)) => (hs[s].level + 1, Some(s)),
            (None, None) => new_level(hs),
        };
        let sub = own
            .filter(|&o| Some(o) != above)
            .map(|o| hs[o].text.clone());
        if level + usize::from(sub.is_some()) > 6 {
            return Err(EditError::ArchiveTooDeep);
        }
        // Both headings are checked before anything changes.
        let archive_heading = heading_line(level, name)?;
        let sub_heading = match &sub {
            Some(text) => Some((text.clone(), heading_line(level + 1, text)?)),
            None => None,
        };

        let mut doc = self.clone();
        doc.take_lines(start, end);
        doc.reparse();
        // Taking the item out removes lines, but never a heading, so the
        // headings are found again by their place among them.
        let after = headings(&doc.lines, &doc.syntax.separator);
        let archive_line = match found {
            Some(a) => line_in(&after, hs, a)?,
            None => {
                let at = match scope.section {
                    Some(s) => after.get(s).map(|h| h.end_line),
                    None => Some(doc.lines.len()),
                };
                let at = at.ok_or(EditError::NoSuchSection {
                    name: name.to_string(),
                })?;
                let line = doc.insert_above(at, vec![archive_heading]);
                doc.reparse();
                line
            }
        };
        let target = match sub_heading {
            None => archive_line,
            Some((text, heading)) => {
                let now = headings(&doc.lines, &doc.syntax.separator);
                let end = now
                    .iter()
                    .find(|h| h.line == archive_line)
                    .map_or(doc.lines.len(), |h| h.end_line);
                let existing = now.iter().find(|h| {
                    h.line > archive_line && h.line < end && h.level == level + 1 && h.text == text
                });
                match existing {
                    Some(h) => h.line,
                    None => {
                        let line = doc.insert_above(end, vec![heading]);
                        doc.reparse();
                        line
                    }
                }
            }
        };
        let item_line = doc.place_block(&block, &old_indent, MoveTo::Heading(target), None)?;
        doc.reparse();
        let new_index = doc.check_moved(item_line, &expected)?;
        *self = doc;
        Ok(new_index)
    }

    /// Move an item out of the archive heading `a`, back under the heading
    /// it came from, and take out the archive headings it leaves empty.
    fn unarchive_item(
        &mut self,
        index: usize,
        hs: &[HeadingLine],
        scope: Scope,
        a: usize,
    ) -> Result<Option<usize>, EditError> {
        let item = self.item(index)?;
        let (start, end) = (item.line, item.end_line);
        let expected = Expected::of(item);
        let old_indent = item.indent.clone();
        let block = self.block(start, end);
        // The archive heading, or one in the archive.
        let own = hs.iter().rposition(|h| h.line < start).filter(|&o| o != a);
        let back = match own {
            Some(o) => {
                let text = &hs[o].text;
                let home = (0..hs.len()).find(|&i| {
                    hs[i].text == *text && i != a && !under(hs, a, hs[i].line) && scope.has(hs, i)
                });
                home.map_or_else(|| Back::New(text.clone()), Back::Heading)
            }
            None => parent(hs, a).map_or(Back::Top, Back::Heading),
        };
        let new_heading = match &back {
            Back::New(text) => Some(heading_line(hs[a].level, text)?),
            _ => None,
        };

        let mut doc = self.clone();
        doc.take_lines(start, end);
        doc.reparse();
        let after = headings(&doc.lines, &doc.syntax.separator);
        // A heading added above the archive moves it down the list.
        let mut shift = 0;
        let item_line = match back {
            Back::Heading(i) => {
                let line = line_in(&after, hs, i)?;
                doc.place_block(&block, &old_indent, MoveTo::Heading(line), None)?
            }
            Back::New(_) => {
                let at = line_in(&after, hs, a)?;
                let line = doc.insert_above(at, new_heading.into_iter().collect());
                doc.reparse();
                shift = 1;
                doc.place_block(&block, &old_indent, MoveTo::Heading(line), None)?
            }
            Back::Top => {
                // Below the last top-level item above the first heading, or
                // right above it.
                let first = after.first().map_or(doc.lines.len(), |h| h.line);
                let reference = last_item(doc.items.iter().filter(|i| i.line < first))
                    .map(|r| (r.end_line, r.indent.clone()));
                match reference {
                    Some((at, indent)) => {
                        doc.insert_lines(at, reindent(&block, &old_indent, &indent));
                        at
                    }
                    None => doc.insert_above(first, reindent(&block, &old_indent, "")),
                }
            }
        };
        doc.reparse();

        // The item's heading in the archive, then the archive's own, if
        // they're left with nothing under them.
        let mut item_line = item_line;
        for i in own.into_iter().chain([a]).map(|i| i + shift) {
            let now = headings(&doc.lines, &doc.syntax.separator);
            let Some(h) = now.get(i) else {
                break;
            };
            let empty = doc.lines[h.line + 1..h.end_line]
                .iter()
                .all(|l| l.text.trim().is_empty());
            if !empty {
                break;
            }
            let before = doc.lines.len();
            doc.take_lines(h.line, h.end_line);
            if h.line < item_line {
                item_line -= before - doc.lines.len();
            }
            doc.reparse();
        }
        let new_index = doc.check_moved(item_line, &expected)?;
        *self = doc;
        Ok(new_index)
    }
}
