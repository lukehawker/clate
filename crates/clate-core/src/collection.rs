//! Several Markdown files read as one list of items, for a database whose
//! source is more than one file. Each item knows its file, and each edit is
//! made to one file's document, so every file is saved like a single one:
//! only its edited lines change.

use std::path::{Path, PathBuf};

use crate::config::Syntax;
use crate::model::{Document, Item};

/// A Markdown file and its parsed document.
#[derive(Clone, Debug)]
pub struct FileDoc {
    pub path: PathBuf,
    /// What the file is called in the `file` field: its path from the
    /// source's folder.
    pub name: String,
    pub doc: Document,
    /// The file's text as it was last read or saved, to tell whether the
    /// document has edits, and whether the file changed on disk since.
    pub disk: String,
}

impl FileDoc {
    /// A file read from `text`, which is what's on disk.
    pub fn new(path: PathBuf, name: String, text: String, syntax: &Syntax) -> FileDoc {
        FileDoc {
            doc: Document::parse(&text, syntax),
            disk: text,
            path,
            name,
        }
    }

    /// Whether the document has edits that aren't saved.
    pub fn has_edits(&self) -> bool {
        self.doc.to_text() != self.disk
    }
}

/// The files of a source, in order, and every file's items as one list.
#[derive(Clone, Debug)]
pub struct Collection {
    files: Vec<FileDoc>,
    /// Every file's items, in file order, each with its file's name.
    items: Vec<Item>,
    /// For each item: its file, and its index in that file's document.
    places: Vec<(usize, usize)>,
}

impl Collection {
    pub fn new(files: Vec<FileDoc>) -> Collection {
        let mut collection = Collection {
            files,
            items: Vec::new(),
            places: Vec::new(),
        };
        collection.read_items();
        collection
    }

    pub fn files(&self) -> &[FileDoc] {
        &self.files
    }

    /// Every file's items, in order.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Where an item is: its file, and its index in that file's document.
    pub fn place(&self, item: usize) -> Option<(usize, usize)> {
        self.places.get(item).copied()
    }

    /// The item at `index` in file `file`'s document.
    pub fn index_of(&self, file: usize, index: usize) -> Option<usize> {
        self.places.iter().position(|&p| p == (file, index))
    }

    /// The file with this path.
    pub fn position(&self, path: &Path) -> Option<usize> {
        self.files.iter().position(|f| f.path == path)
    }

    /// Whether any file has edits that aren't saved.
    pub fn has_edits(&self) -> bool {
        self.files.iter().any(FileDoc::has_edits)
    }

    /// Change file `file`'s document, and read the items again. `None` if
    /// there's no such file.
    pub fn edit<T>(&mut self, file: usize, edit: impl FnOnce(&mut Document) -> T) -> Option<T> {
        let doc = &mut self.files.get_mut(file)?.doc;
        let result = edit(doc);
        self.read_items();
        Some(result)
    }

    /// Change two files' documents at once, like moving an item from one to
    /// the other, and read the items again. `None` if either file isn't
    /// there, or they're the same file.
    pub fn edit_two<T>(
        &mut self,
        a: usize,
        b: usize,
        edit: impl FnOnce(&mut Document, &mut Document) -> T,
    ) -> Option<T> {
        if a == b || a.max(b) >= self.files.len() {
            return None;
        }
        let (low, high) = self.files.split_at_mut(a.max(b));
        let (first, second) = (&mut low[a.min(b)].doc, &mut high[0].doc);
        let result = if a < b {
            edit(first, second)
        } else {
            edit(second, first)
        };
        self.read_items();
        Some(result)
    }

    /// Add a file, in order of path. Returns its index.
    pub fn add(&mut self, file: FileDoc) -> usize {
        let at = self.files.partition_point(|f| f.path < file.path);
        self.files.insert(at, file);
        self.read_items();
        at
    }

    /// Take out a file. `None` if there's no such file.
    pub fn remove(&mut self, file: usize) -> Option<FileDoc> {
        if file >= self.files.len() {
            return None;
        }
        let removed = self.files.remove(file);
        self.read_items();
        Some(removed)
    }

    /// Replace file `file`'s document with `text`, as it is on disk now.
    pub fn set_text(&mut self, file: usize, text: String, syntax: &Syntax) {
        if let Some(f) = self.files.get_mut(file) {
            f.doc = Document::parse(&text, syntax);
            f.disk = text;
            self.read_items();
        }
    }

    /// Replace file `file`'s document with `text`, leaving what's on disk
    /// as it was, as undoing an edit does.
    pub fn replace_doc(&mut self, file: usize, text: &str, syntax: &Syntax) {
        if let Some(f) = self.files.get_mut(file) {
            f.doc = Document::parse(text, syntax);
            self.read_items();
        }
    }

    /// Note that file `file` was saved: its text is what's on disk now.
    pub fn saved(&mut self, file: usize) {
        if let Some(f) = self.files.get_mut(file) {
            f.disk = f.doc.to_text();
        }
    }

    /// Parse every document again, with another syntax. Edits are kept.
    pub fn reparse(&mut self, syntax: &Syntax) {
        for f in &mut self.files {
            f.doc = Document::parse(&f.doc.to_text(), syntax);
        }
        self.read_items();
    }

    fn read_items(&mut self) {
        self.items.clear();
        self.places.clear();
        for (f, file) in self.files.iter().enumerate() {
            for (i, item) in file.doc.items.iter().enumerate() {
                let mut item = item.clone();
                item.file = Some(file.name.clone());
                self.items.push(item);
                self.places.push((f, i));
            }
        }
    }
}
