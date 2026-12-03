//! The parsed form of a Markdown file: its original lines, plus the list items
//! that count as rows.

use std::ops::Range;

use crate::config::Syntax;

/// How a line ended in the original file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    /// The last line of a file that doesn't end with a newline.
    None,
    Lf,
    CrLf,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::None => "",
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        }
    }
}

/// One line of the original file, kept exactly as it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The line's text, without its line ending.
    pub text: String,
    pub ending: LineEnding,
}

/// A `key:: value` attribute on an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attr {
    pub key: String,
    /// The value with surrounding whitespace removed. May be empty.
    pub value: String,
    /// Byte range of the key in the attribute's line.
    pub key_span: Range<usize>,
    /// Byte range of the value in the attribute's line (empty when the
    /// value is).
    pub value_span: Range<usize>,
    /// The attribute's line: the item's own for a list item, and one of the
    /// field lines under the heading for an entry.
    pub line: usize,
}

/// What makes an item an entry: a heading with `key:: value` lines under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// 3 for `###`, and so on.
    pub level: usize,
    /// The field lines under the heading.
    pub fields: Range<usize>,
    /// The entry's text: the lines after its fields, up to its first child
    /// entry or the end of its block, without blank lines at either end.
    pub body: Range<usize>,
    /// The title of the entry it's inside, if it's a child.
    pub parent: Option<String>,
}

/// A list item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Index of the item's line in [`Document::lines`] (0-based).
    pub line: usize,
    /// Index one past the last line that belongs to the item: the item's own
    /// line, its sub-items and continuation lines, without trailing blank lines.
    pub end_line: usize,
    /// The whitespace before the bullet.
    pub indent: String,
    /// The bullet as written: `-`, `*`, `+`, `1.` or `1)`.
    pub bullet: String,
    /// `Some(false)` for `[ ]`, `Some(true)` for `[x]`, `None` with no checkbox.
    pub checkbox: Option<bool>,
    /// The text before the first attribute, with surrounding whitespace removed.
    pub title: String,
    /// Attributes in the order they're written.
    pub attrs: Vec<Attr>,
    /// The text of the nearest heading above the item.
    pub section: Option<String>,
    /// Every heading the item is under, outermost first. The last one is
    /// [`Item::section`].
    pub headings: Vec<String>,
    /// The file the item is in, as a [`Collection`](crate::collection::Collection)
    /// names it. `None` for a document read on its own.
    pub file: Option<String>,
    /// 0 for a top-level item, 1 for a sub-item, and so on.
    pub depth: usize,
    /// Byte range of the bullet in the line.
    pub bullet_span: Range<usize>,
    /// Byte range of the checkbox (`[ ]`) in the line.
    pub checkbox_span: Option<Range<usize>>,
    /// Byte offset where the item's content (title, then attributes) starts.
    pub content_start: usize,
    /// Byte range of the title in the line.
    pub title_span: Range<usize>,
    /// For an entry, a heading with fields under it: where its parts are.
    /// `None` for a list item.
    pub entry: Option<Entry>,
}

impl Item {
    /// The first attribute with this key.
    pub fn attr(&self, key: &str) -> Option<&Attr> {
        self.attrs.iter().find(|a| a.key == key)
    }

    /// The value of the first attribute with this key.
    pub fn value(&self, key: &str) -> Option<&str> {
        self.attr(key).map(|a| a.value.as_str())
    }

    /// Whether the item is checked. An item without a checkbox isn't.
    pub fn is_done(&self) -> bool {
        self.checkbox.unwrap_or(false)
    }

    /// Whether there's more to the item than its own line: lines that
    /// continue a list item, or sub-items, or an entry's text.
    pub fn has_more(&self) -> bool {
        match &self.entry {
            Some(entry) => !entry.body.is_empty(),
            None => self.end_line > self.line + 1,
        }
    }
}

/// A heading in a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// The heading's line, counting from 0.
    pub line: usize,
    /// 1 for `#`, 2 for `##`, and so on.
    pub level: usize,
    pub text: String,
}

/// A parsed Markdown file.
#[derive(Clone, Debug)]
pub struct Document {
    /// Every line of the file, unchanged. Joining them gives back the file.
    pub lines: Vec<Line>,
    /// The list items that count as rows (see `syntax.rows`), in file order.
    pub items: Vec<Item>,
    /// The syntax the document was parsed with. Edits re-parse with it.
    pub syntax: Syntax,
}

impl Document {
    /// The full text of the document, including any edits.
    pub fn to_text(&self) -> String {
        let len = self
            .lines
            .iter()
            .map(|l| l.text.len() + l.ending.as_str().len())
            .sum();
        let mut out = String::with_capacity(len);
        for line in &self.lines {
            out.push_str(&line.text);
            out.push_str(line.ending.as_str());
        }
        out
    }

    /// The line ending to use for new lines: the first one in the file, or
    /// `\n` if the file has none.
    pub fn line_ending(&self) -> LineEnding {
        self.lines
            .iter()
            .map(|l| l.ending)
            .find(|e| *e != LineEnding::None)
            .unwrap_or(LineEnding::Lf)
    }
}
