//! A collection: several Markdown files read as one list of items, with each
//! edit going to the file its item is in.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use clate_core::collection::{Collection, FileDoc};
use clate_core::config::Syntax;

fn syntax() -> Syntax {
    clate_core::config::load(&clate_core::config::LoadOptions::default())
        .unwrap()
        .config
        .syntax
}

fn two_files() -> Collection {
    let syntax = syntax();
    Collection::new(vec![
        FileDoc::new(
            PathBuf::from("/n/a.md"),
            "a.md".to_string(),
            "- one\n- two\n".to_string(),
            &syntax,
        ),
        FileDoc::new(
            PathBuf::from("/n/sub/b.md"),
            "sub/b.md".to_string(),
            "# Heading\n\n- three\n".to_string(),
            &syntax,
        ),
    ])
}

fn titles(c: &Collection) -> Vec<&str> {
    c.items().iter().map(|i| i.title.as_str()).collect()
}

#[test]
fn every_files_items_in_order() {
    let c = two_files();
    assert_eq!(titles(&c), vec!["one", "two", "three"]);
    let three = &c.items()[2];
    assert_eq!(three.file.as_deref(), Some("sub/b.md"));
    assert_eq!(three.line, 2, "its line in its own file");
    assert_eq!(three.section.as_deref(), Some("Heading"));
}

#[test]
fn where_each_item_is() {
    let c = two_files();
    assert_eq!(c.place(0), Some((0, 0)));
    assert_eq!(c.place(2), Some((1, 0)));
    assert_eq!(c.place(3), None);
    assert_eq!(c.index_of(1, 0), Some(2));
    assert_eq!(c.index_of(1, 1), None);
    assert_eq!(c.position(Path::new("/n/sub/b.md")), Some(1));
    assert_eq!(c.position(Path::new("/n/c.md")), None);
}

#[test]
fn an_edit_changes_only_its_file() {
    let mut c = two_files();
    assert!(!c.has_edits());
    c.edit(1, |doc| doc.set_attr(0, "status", "done"))
        .unwrap()
        .unwrap();
    assert_eq!(c.items()[2].value("status"), Some("done"));
    assert_eq!(
        c.files()[1].doc.to_text(),
        "# Heading\n\n- three status:: done\n"
    );
    assert!(c.files()[1].has_edits());
    assert!(!c.files()[0].has_edits());
    assert!(c.has_edits());
    assert!(c.edit(2, |_| ()).is_none(), "no third file");

    c.saved(1);
    assert!(!c.files()[1].has_edits(), "saved: what's on disk now");
}

#[test]
fn a_file_can_be_read_again() {
    let mut c = two_files();
    c.edit(0, |doc| doc.delete_item(0)).unwrap().unwrap();
    c.set_text(0, "- new\n".to_string(), &syntax());
    assert_eq!(titles(&c), vec!["new", "three"]);
    assert!(!c.has_edits(), "the text is what's on disk");
}

#[test]
fn a_document_can_be_put_back_without_saving_it() {
    // For undo: the text goes back, but what's on disk doesn't change.
    let mut c = two_files();
    c.replace_doc(1, "# Heading\n\n- three again\n", &syntax());
    assert_eq!(titles(&c), vec!["one", "two", "three again"]);
    assert!(c.files()[1].has_edits());
}

#[test]
fn an_edit_can_change_two_files() {
    let mut c = two_files();
    let moved = c
        .edit_two(0, 1, |a, b| {
            a.move_item_into(0, b, clate_core::writer::MoveTo::End)
        })
        .unwrap()
        .unwrap();
    assert_eq!(moved, Some(1));
    assert_eq!(titles(&c), vec!["two", "three", "one"]);
    assert!(c.files()[0].has_edits() && c.files()[1].has_edits());
    assert!(
        c.edit_two(0, 0, |_, _| ()).is_none(),
        "not the same file twice"
    );
}

#[test]
fn a_file_can_be_added() {
    let mut c = two_files();
    let file = FileDoc::new(
        PathBuf::from("/n/m.md"),
        "m.md".to_string(),
        String::new(),
        &syntax(),
    );
    assert_eq!(c.add(file), 1, "in order of path");
    let names: Vec<&str> = c.files().iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, vec!["a.md", "m.md", "sub/b.md"]);

    let removed = c.remove(1).unwrap();
    assert_eq!(removed.name, "m.md");
    assert_eq!(titles(&c), vec!["one", "two", "three"]);
    assert!(c.remove(5).is_none());
}
