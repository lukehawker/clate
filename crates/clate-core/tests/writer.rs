//! Writer tests: each edit changes only the lines it should, and refuses edits
//! that would read back differently.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use clate_core::Document;
use clate_core::config::{RowMode, Syntax};
use clate_core::writer::{EditError, InsertAt, MoveTo, NewItem};

fn syntax(rows: RowMode) -> Syntax {
    Syntax {
        separator: "::".to_string(),
        rows,
        rows_without_database: RowMode::TopLevel,
        entry_level: None,
    }
}

fn parse(text: &str) -> Document {
    Document::parse(text, &syntax(RowMode::TopLevel))
}

/// Apply an edit and return the new text.
fn edited(text: &str, edit: impl FnOnce(&mut Document)) -> String {
    let mut doc = parse(text);
    edit(&mut doc);
    doc.to_text()
}

/// Assert that `after` differs from `before` only on the given line numbers
/// (0-based, in `before`), when no lines were added or removed.
fn assert_only_lines_changed(before: &str, after: &str, changed: &[usize]) {
    let b: Vec<_> = before.split_inclusive('\n').collect();
    let a: Vec<_> = after.split_inclusive('\n').collect();
    assert_eq!(b.len(), a.len(), "line count changed:\n{after}");
    for (i, (x, y)) in b.iter().zip(&a).enumerate() {
        if changed.contains(&i) {
            assert_ne!(x, y, "line {i} should have changed");
        } else {
            assert_eq!(x, y, "line {i} should not have changed");
        }
    }
}

const SAMPLE: &str = "\
# Tasks

- Redesign status:: doing priority:: high
- [ ] Fix form status:: todo
  - sub-task
- Plain item

Some text.
";

// ---- set_attr ------------------------------------------------------------

#[test]
fn set_attr_replaces_existing_value() {
    let out = edited(SAMPLE, |d| d.set_attr(0, "status", "done").unwrap());
    assert!(out.contains("- Redesign status:: done priority:: high\n"));
    assert_only_lines_changed(SAMPLE, &out, &[2]);
}

#[test]
fn set_attr_adds_missing_attribute_at_end() {
    let out = edited(SAMPLE, |d| d.set_attr(1, "due", "2026-12-01").unwrap());
    assert!(out.contains("- [ ] Fix form status:: todo due:: 2026-12-01\n"));
    assert_only_lines_changed(SAMPLE, &out, &[3]);
}

#[test]
fn set_attr_on_plain_item() {
    let out = edited(SAMPLE, |d| d.set_attr(2, "status", "todo").unwrap());
    assert!(out.contains("- Plain item status:: todo\n"));
    assert_only_lines_changed(SAMPLE, &out, &[5]);
}

#[test]
fn set_attr_keeps_trailing_whitespace() {
    let out = edited("- Task  \n", |d| d.set_attr(0, "k", "v").unwrap());
    assert_eq!(out, "- Task k:: v  \n");
}

#[test]
fn set_attr_on_empty_item() {
    let out = edited("- \n", |d| d.set_attr(0, "k", "v").unwrap());
    assert_eq!(out, "- k:: v\n");
}

#[test]
fn set_attr_trims_the_value() {
    let out = edited("- T k:: a\n", |d| d.set_attr(0, "k", "  b  ").unwrap());
    assert_eq!(out, "- T k:: b\n");
}

#[test]
fn set_attr_to_empty_and_back() {
    let mut doc = parse("- T k:: a x:: 1\n");
    doc.set_attr(0, "k", "").unwrap();
    assert_eq!(doc.items[0].value("k"), Some(""));
    assert_eq!(doc.items[0].value("x"), Some("1"));
    doc.set_attr(0, "k", "b").unwrap();
    assert_eq!(doc.to_text(), "- T k:: b x:: 1\n");
}

#[test]
fn set_attr_fills_an_empty_value() {
    let out = edited("- T owner:: status:: todo\n", |d| {
        d.set_attr(0, "owner", "sam").unwrap()
    });
    assert_eq!(out, "- T owner:: sam status:: todo\n");
    let out = edited("- T owner::\n", |d| d.set_attr(0, "owner", "sam").unwrap());
    assert_eq!(out, "- T owner:: sam\n");
}

#[test]
fn set_attr_adds_empty_value() {
    let out = edited("- T\n", |d| d.set_attr(0, "owner", "").unwrap());
    assert_eq!(out, "- T owner::\n");
}

#[test]
fn set_attr_with_duplicate_keys_changes_the_first() {
    let out = edited("- T k:: 1 k:: 2\n", |d| d.set_attr(0, "k", "3").unwrap());
    assert_eq!(out, "- T k:: 3 k:: 2\n");
}

#[test]
fn set_attr_refuses_values_that_read_back_differently() {
    let mut doc = parse("- T k:: a\n");
    let err = doc.set_attr(0, "k", "x other:: y").unwrap_err();
    assert!(
        matches!(err, EditError::WouldChangeMeaning { .. }),
        "{err:?}"
    );
    assert_eq!(doc.to_text(), "- T k:: a\n", "nothing changes on error");
}

#[test]
fn set_attr_refuses_newlines() {
    let mut doc = parse("- T\n");
    let err = doc.set_attr(0, "k", "a\nb").unwrap_err();
    assert!(matches!(err, EditError::Multiline), "{err:?}");
}

#[test]
fn set_attr_refuses_invalid_keys() {
    let mut doc = parse("- T\n");
    for key in ["", "1st", "has space", "a:b", "_x"] {
        let err = doc.set_attr(0, key, "v").unwrap_err();
        assert!(
            matches!(err, EditError::InvalidKey { .. }),
            "{key}: {err:?}"
        );
    }
}

#[test]
fn edits_on_missing_items_fail() {
    let mut doc = parse("- T\n");
    assert!(matches!(
        doc.set_attr(5, "k", "v"),
        Err(EditError::NoSuchItem { index: 5 })
    ));
    assert!(matches!(
        doc.delete_item(1),
        Err(EditError::NoSuchItem { index: 1 })
    ));
}

// ---- remove_attr ---------------------------------------------------------

#[test]
fn remove_attr_in_the_middle() {
    let out = edited("- T a:: 1 b:: 2 c:: 3\n", |d| {
        d.remove_attr(0, "b").unwrap()
    });
    assert_eq!(out, "- T a:: 1 c:: 3\n");
}

#[test]
fn remove_attr_last() {
    let out = edited("- T a:: 1 b:: 2\n", |d| d.remove_attr(0, "b").unwrap());
    assert_eq!(out, "- T a:: 1\n");
}

#[test]
fn remove_attr_first_with_title() {
    let out = edited("- T a:: 1 b:: 2\n", |d| d.remove_attr(0, "a").unwrap());
    assert_eq!(out, "- T b:: 2\n");
}

#[test]
fn remove_attr_first_without_title() {
    let out = edited("- a:: 1 b:: 2\n", |d| d.remove_attr(0, "a").unwrap());
    assert_eq!(out, "- b:: 2\n");
    let out = edited("- [ ] a:: 1\n", |d| d.remove_attr(0, "a").unwrap());
    assert_eq!(out, "- [ ] \n");
}

#[test]
fn remove_attr_with_empty_value() {
    let out = edited("- T a:: b:: 2\n", |d| d.remove_attr(0, "a").unwrap());
    assert_eq!(out, "- T b:: 2\n");
}

#[test]
fn remove_missing_attr_fails() {
    let mut doc = parse("- T a:: 1\n");
    assert!(matches!(
        doc.remove_attr(0, "zz"),
        Err(EditError::NoSuchAttr { .. })
    ));
}

// ---- rename_attr ---------------------------------------------------------

#[test]
fn rename_attr_changes_only_the_key() {
    let out = edited("- T owner:: sam due:: x\n", |d| {
        d.rename_attr(0, "owner", "assignee").unwrap()
    });
    assert_eq!(out, "- T assignee:: sam due:: x\n");
}

#[test]
fn rename_attr_to_existing_key_fails() {
    let mut doc = parse("- T a:: 1 b:: 2\n");
    assert!(matches!(
        doc.rename_attr(0, "a", "b"),
        Err(EditError::DuplicateKey { .. })
    ));
    assert!(matches!(
        doc.rename_attr(0, "a", "not valid"),
        Err(EditError::InvalidKey { .. })
    ));
}

// ---- set_title -----------------------------------------------------------

#[test]
fn set_title_keeps_attributes() {
    let out = edited(SAMPLE, |d| d.set_title(0, "Redesign the site").unwrap());
    assert!(out.contains("- Redesign the site status:: doing priority:: high\n"));
    assert_only_lines_changed(SAMPLE, &out, &[2]);
}

#[test]
fn set_title_keeps_checkbox() {
    let out = edited(SAMPLE, |d| d.set_title(1, "Fix the form").unwrap());
    assert!(out.contains("- [ ] Fix the form status:: todo\n"));
}

#[test]
fn set_title_to_empty() {
    let out = edited("- T a:: 1\n", |d| d.set_title(0, "").unwrap());
    assert_eq!(out, "- a:: 1\n");
}

#[test]
fn set_title_from_empty() {
    let out = edited("- a:: 1\n", |d| d.set_title(0, "New").unwrap());
    assert_eq!(out, "- New a:: 1\n");
    let out = edited("- \n", |d| d.set_title(0, "New").unwrap());
    assert_eq!(out, "- New\n");
}

#[test]
fn set_title_refuses_text_that_reads_back_differently() {
    let mut doc = parse("- T a:: 1\n");
    for title in ["Fix x:: y", "[ ] boxed"] {
        let err = doc.set_title(0, title).unwrap_err();
        assert!(
            matches!(err, EditError::WouldChangeMeaning { .. }),
            "{title}: {err:?}"
        );
    }
    assert_eq!(doc.to_text(), "- T a:: 1\n");
}

// ---- toggle_done ---------------------------------------------------------

#[test]
fn toggle_done_flips_checkbox() {
    let mut doc = parse("- [ ] a\n- [x] b\n- [X] c\n");
    assert!(doc.toggle_done(0).unwrap());
    assert!(!doc.toggle_done(1).unwrap());
    assert!(!doc.toggle_done(2).unwrap());
    assert_eq!(doc.to_text(), "- [x] a\n- [ ] b\n- [ ] c\n");
}

#[test]
fn toggle_done_adds_checkbox() {
    let mut doc = parse("- a status:: x\n1. b\n");
    assert!(doc.toggle_done(0).unwrap());
    assert!(doc.toggle_done(1).unwrap());
    assert_eq!(doc.to_text(), "- [x] a status:: x\n1. [x] b\n");
}

// ---- set_done ------------------------------------------------------------

fn attrs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

#[test]
fn set_done_ticks_and_sets_attributes() {
    let mut doc = parse("- [ ] a status:: doing\n- b\n");
    doc.set_done(
        0,
        true,
        &attrs(&[("status", "done"), ("completed", "2026-11-30")]),
        None,
    )
    .unwrap();
    doc.set_done(1, true, &attrs(&[("status", "done")]), None)
        .unwrap();
    assert_eq!(
        doc.to_text(),
        "- [x] a status:: done completed:: 2026-11-30\n- [x] b status:: done\n"
    );
}

#[test]
fn set_done_false_unticks_and_removes_empty_values() {
    let mut doc = parse("- [x] a status:: done completed:: 2026-11-30\n- [x] b\n");
    doc.set_done(
        0,
        false,
        &attrs(&[("status", "todo"), ("completed", "")]),
        None,
    )
    .unwrap();
    doc.set_done(1, false, &attrs(&[("completed", "")]), None)
        .unwrap();
    assert_eq!(doc.to_text(), "- [ ] a status:: todo\n- [ ] b\n");
}

#[test]
fn set_done_without_attributes_is_toggle_done() {
    let mut doc = parse("- a\n- [x] b\n");
    doc.set_done(0, true, &[], None).unwrap();
    doc.set_done(1, false, &[], None).unwrap();
    assert_eq!(doc.to_text(), "- [x] a\n- [ ] b\n");
}

#[test]
fn set_done_changes_nothing_if_a_value_cant_be_written() {
    let text = "- [ ] a status:: doing\n";
    let mut doc = parse(text);
    let error = doc
        .set_done(
            0,
            true,
            &attrs(&[("status", "done"), ("bad key", "x")]),
            None,
        )
        .unwrap_err();
    assert!(matches!(error, EditError::InvalidKey { .. }), "{error:?}");
    assert_eq!(doc.to_text(), text);
    let error = doc
        .set_done(0, true, &attrs(&[("status", "two\nlines")]), None)
        .unwrap_err();
    assert!(matches!(error, EditError::Multiline), "{error:?}");
    assert_eq!(doc.to_text(), text);
    assert_eq!(doc.items[0].checkbox, Some(false));
}

#[test]
fn set_attrs_sets_several_at_once() {
    let mut doc = parse("- a status:: doing due:: 2026-12-01\n");
    doc.set_attrs(
        0,
        &attrs(&[("status", "todo"), ("owner", "sam"), ("due", "")]),
    )
    .unwrap();
    assert_eq!(doc.to_text(), "- a status:: todo owner:: sam\n");

    // All of them, or none.
    let text = doc.to_text();
    let error = doc
        .set_attrs(0, &attrs(&[("status", "done"), ("bad key", "x")]))
        .unwrap_err();
    assert!(matches!(error, EditError::InvalidKey { .. }), "{error:?}");
    assert_eq!(doc.to_text(), text);
}

// ---- add_item ------------------------------------------------------------

fn new_item(title: &str) -> NewItem {
    NewItem {
        title: title.to_string(),
        checkbox: None,
        attrs: Vec::new(),
    }
}

#[test]
fn add_item_after_goes_below_sub_items() {
    let mut doc = parse(SAMPLE);
    let index = doc.add_item(InsertAt::After(1), &new_item("New")).unwrap();
    assert_eq!(index, Some(2));
    assert_eq!(doc.items[2].title, "New");
    assert_eq!(
        doc.to_text(),
        SAMPLE.replace("  - sub-task\n", "  - sub-task\n- New\n")
    );
}

#[test]
fn add_item_with_checkbox_and_attributes() {
    let mut doc = parse("- a\n");
    let item = NewItem {
        title: "b".to_string(),
        checkbox: Some(false),
        attrs: vec![
            ("status".to_string(), "todo".to_string()),
            ("owner".to_string(), String::new()),
        ],
    };
    doc.add_item(InsertAt::After(0), &item).unwrap();
    assert_eq!(doc.to_text(), "- a\n- [ ] b status:: todo owner::\n");
}

#[test]
fn add_item_without_title() {
    let mut doc = parse("- a\n");
    let item = NewItem {
        title: String::new(),
        checkbox: None,
        attrs: vec![("k".to_string(), "v".to_string())],
    };
    doc.add_item(InsertAt::After(0), &item).unwrap();
    assert_eq!(doc.to_text(), "- a\n- k:: v\n");
}

#[test]
fn add_item_copies_bullet_and_numbers() {
    let mut doc = parse("* a\n9) b\n");
    doc.add_item(InsertAt::After(0), &new_item("x")).unwrap();
    doc.add_item(InsertAt::After(2), &new_item("y")).unwrap();
    assert_eq!(doc.to_text(), "* a\n* x\n9) b\n10) y\n");
}

#[test]
fn add_item_copies_indent() {
    let mut doc = Document::parse("- a\n  - b\n", &syntax(RowMode::All));
    doc.add_item(InsertAt::After(1), &new_item("c")).unwrap();
    assert_eq!(doc.to_text(), "- a\n  - b\n  - c\n");
}

#[test]
fn add_item_at_end_of_section() {
    let text = "## A\n\n- a1\n- a2\n\n## B\n\n- b1\n";
    let mut doc = parse(text);
    let index = doc
        .add_item(InsertAt::EndOfSection("A".to_string()), &new_item("a3"))
        .unwrap();
    assert_eq!(index, Some(2));
    assert_eq!(doc.to_text(), "## A\n\n- a1\n- a2\n- a3\n\n## B\n\n- b1\n");
}

#[test]
fn add_item_to_empty_section() {
    let mut doc = parse("## A\n\nText.\n\n## B\n- b\n");
    doc.add_item(InsertAt::EndOfSection("A".to_string()), &new_item("a"))
        .unwrap();
    assert_eq!(doc.to_text(), "## A\n\n- a\n\nText.\n\n## B\n- b\n");

    let mut doc = parse("## A\n## B\n");
    doc.add_item(InsertAt::EndOfSection("A".to_string()), &new_item("a"))
        .unwrap();
    assert_eq!(doc.to_text(), "## A\n\n- a\n\n## B\n");
}

#[test]
fn add_item_at_start() {
    let mut doc = parse("# T\n\nIntro.\n\n* a\n  * a.1\n* b\n");
    let index = doc.add_item(InsertAt::Start, &new_item("first")).unwrap();
    assert_eq!(index, Some(0));
    assert_eq!(
        doc.to_text(),
        "# T\n\nIntro.\n\n* first\n* a\n  * a.1\n* b\n",
        "above the first item, with its bullet"
    );

    let mut doc = parse("# Empty\n");
    doc.add_item(InsertAt::Start, &new_item("x")).unwrap();
    assert_eq!(doc.to_text(), "# Empty\n\n- x\n", "no items: at the end");
}

#[test]
fn add_item_at_start_of_section() {
    let mut doc = parse("## A\n\n- a1\n\n## B\n\n- b1\n- b2\n");
    doc.add_item(InsertAt::StartOfSection("B".to_string()), &new_item("b0"))
        .unwrap();
    assert_eq!(doc.to_text(), "## A\n\n- a1\n\n## B\n\n- b0\n- b1\n- b2\n");

    let mut doc = parse("## A\n## B\n");
    doc.add_item(InsertAt::StartOfSection("A".to_string()), &new_item("a"))
        .unwrap();
    assert_eq!(doc.to_text(), "## A\n\n- a\n\n## B\n", "an empty section");
}

#[test]
fn add_item_to_missing_section_fails() {
    let mut doc = parse("## A\n");
    assert!(matches!(
        doc.add_item(InsertAt::EndOfSection("Nope".to_string()), &new_item("x")),
        Err(EditError::NoSuchSection { .. })
    ));
}

#[test]
fn add_item_at_end() {
    let mut doc = parse(SAMPLE);
    doc.add_item(InsertAt::End, &new_item("Last")).unwrap();
    assert_eq!(
        doc.to_text(),
        SAMPLE.replace("- Plain item\n", "- Plain item\n- Last\n")
    );
}

#[test]
fn add_item_to_empty_document() {
    let mut doc = parse("");
    assert_eq!(
        doc.add_item(InsertAt::End, &new_item("a")).unwrap(),
        Some(0)
    );
    assert_eq!(doc.to_text(), "- a\n");

    let mut doc = parse("# Title\nSome text");
    doc.add_item(InsertAt::End, &new_item("a")).unwrap();
    assert_eq!(doc.to_text(), "# Title\nSome text\n\n- a");
}

#[test]
fn add_item_after_last_line_without_newline() {
    let mut doc = parse("- a\n- b");
    doc.add_item(InsertAt::After(1), &new_item("c")).unwrap();
    assert_eq!(doc.to_text(), "- a\n- b\n- c");
}

#[test]
fn add_item_that_is_not_a_row() {
    let mut doc = Document::parse("- a k:: v\n", &syntax(RowMode::Tagged));
    let index = doc.add_item(InsertAt::End, &new_item("plain")).unwrap();
    assert_eq!(index, None);
    assert_eq!(doc.to_text(), "- a k:: v\n- plain\n");
}

#[test]
fn add_item_refuses_bad_input() {
    let mut doc = parse("- a\n");
    assert!(matches!(
        doc.add_item(InsertAt::End, &new_item("x k:: v")),
        Err(EditError::WouldChangeMeaning { .. })
    ));
    let bad_key = NewItem {
        title: "x".to_string(),
        checkbox: None,
        attrs: vec![("bad key".to_string(), "v".to_string())],
    };
    assert!(matches!(
        doc.add_item(InsertAt::End, &bad_key),
        Err(EditError::InvalidKey { .. })
    ));
    assert_eq!(doc.to_text(), "- a\n");
}

// ---- delete_item ---------------------------------------------------------

#[test]
fn delete_item_removes_its_sub_items() {
    let out = edited(SAMPLE, |d| d.delete_item(1).unwrap());
    assert_eq!(
        out,
        SAMPLE.replace("- [ ] Fix form status:: todo\n  - sub-task\n", "")
    );
}

#[test]
fn delete_item_keeps_blank_lines_after_it() {
    let out = edited(SAMPLE, |d| d.delete_item(2).unwrap());
    assert_eq!(out, SAMPLE.replace("- Plain item\n", ""));
}

#[test]
fn delete_item_with_continuation_lines() {
    let text = "- a\n  more about a\nlazy line\n\n  - child after blank\n- b\n";
    let out = edited(text, |d| d.delete_item(0).unwrap());
    assert_eq!(out, "- b\n");
}

#[test]
fn delete_item_with_fenced_code_inside() {
    let text = "- a\n  ```\n  - not an item\n  ```\n- b\n";
    let out = edited(text, |d| d.delete_item(0).unwrap());
    assert_eq!(out, "- b\n");
}

#[test]
fn delete_item_stops_at_heading() {
    let out = edited("- a\n# H\n- b\n", |d| d.delete_item(0).unwrap());
    assert_eq!(out, "# H\n- b\n");
}

// ---- line endings --------------------------------------------------------

#[test]
fn crlf_is_kept_for_edited_and_new_lines() {
    let text = "# H\r\n- a k:: 1\r\n";
    let mut doc = parse(text);
    doc.set_attr(0, "k", "2").unwrap();
    doc.add_item(InsertAt::End, &new_item("b")).unwrap();
    assert_eq!(doc.to_text(), "# H\r\n- a k:: 2\r\n- b\r\n");
}

#[test]
fn byte_order_mark_is_kept() {
    let mut doc = parse("\u{feff}- a k:: 1\n");
    doc.set_attr(0, "k", "2").unwrap();
    doc.set_title(0, "b").unwrap();
    doc.toggle_done(0).unwrap();
    assert_eq!(doc.to_text(), "\u{feff}- [x] b k:: 2\n");
}

// ---- saving --------------------------------------------------------------

#[test]
fn save_replaces_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.md");
    std::fs::write(&path, "- a k:: 1\n").unwrap();

    let mut doc = parse(&std::fs::read_to_string(&path).unwrap());
    doc.set_attr(0, "k", "2").unwrap();
    doc.save(&path).unwrap();

    assert_eq!(std::fs::read_to_string(&path).unwrap(), "- a k:: 2\n");
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, vec!["notes.md"], "no temp files left behind");
}

#[test]
fn save_creates_a_new_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.md");
    parse("- a\n").save(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "- a\n");
}

#[cfg(unix)]
#[test]
fn save_keeps_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.md");
    std::fs::write(&path, "- a\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();

    parse("- b\n").save(&path).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
}

#[cfg(unix)]
#[test]
fn a_new_file_gets_the_usual_permissions() {
    // Like any file made in the folder, not the private ones of a temp file.
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let usual = dir.path().join("usual.md");
    std::fs::File::create(&usual).unwrap();
    let path = dir.path().join("new.md");
    parse("- a\n").save(&path).unwrap();
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&path), mode(&usual));
}

#[cfg(unix)]
#[test]
fn save_through_a_symlink_writes_the_target() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.md");
    let link = dir.path().join("link.md");
    std::fs::write(&real, "- a\n").unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();

    parse("- b\n").save(&link).unwrap();
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(std::fs::read_to_string(&real).unwrap(), "- b\n");
}

// ---- moving items between sections ---------------------------------------

const SECTIONS: &str = "\
# Tasks

## Work

- a k:: 1
  - a child
- b

## Home

- c

## Empty

Some text.
";

/// The line of the heading with this text.
fn heading_line(doc: &Document, text: &str) -> usize {
    doc.headings()
        .into_iter()
        .find(|h| h.text == text)
        .unwrap_or_else(|| panic!("no heading {text}"))
        .line
}

#[test]
fn headings_have_their_line_level_and_text() {
    let doc = parse("---\n# not: a heading\n---\n# One\n```\n# code\n```\n### Three ###\n");
    let headings: Vec<(usize, usize, String)> = doc
        .headings()
        .into_iter()
        .map(|h| (h.line, h.level, h.text))
        .collect();
    assert_eq!(
        headings,
        vec![(3, 1, "One".to_string()), (7, 3, "Three".to_string())]
    );
}

#[test]
fn move_item_goes_after_the_items_under_the_heading() {
    let mut doc = parse(SECTIONS);
    let home = heading_line(&doc, "Home");
    let index = doc.move_item(0, MoveTo::Heading(home)).unwrap().unwrap();
    assert_eq!(
        doc.to_text(),
        "# Tasks\n\n## Work\n\n- b\n\n## Home\n\n- c\n- a k:: 1\n  - a child\n\n## Empty\n\nSome text.\n",
        "with its sub-items"
    );
    assert_eq!(doc.items[index].title, "a");
    assert_eq!(doc.items[index].section.as_deref(), Some("Home"));
}

#[test]
fn move_item_to_a_heading_without_items() {
    let mut doc = parse(SECTIONS);
    let empty = heading_line(&doc, "Empty");
    doc.move_item(2, MoveTo::Heading(empty)).unwrap();
    assert_eq!(
        doc.to_text(),
        "# Tasks\n\n## Work\n\n- a k:: 1\n  - a child\n- b\n\n## Home\n\n## Empty\n\n- c\n\nSome text.\n",
        "Home doesn't keep two blank lines"
    );
}

#[test]
fn moving_an_item_there_and_back_gives_the_same_file() {
    let mut doc = parse(SECTIONS);
    let empty = heading_line(&doc, "Empty");
    let index = doc.move_item(2, MoveTo::Heading(empty)).unwrap().unwrap();
    let home = heading_line(&doc, "Home");
    doc.move_item(index, MoveTo::Heading(home)).unwrap();
    assert_eq!(doc.to_text(), SECTIONS);
}

#[test]
fn moving_an_item_leaves_no_extra_blank_lines() {
    let moved = |text: &str, title: &str, to: &str| {
        edited(text, |d| {
            let index = d.items.iter().position(|i| i.title == title).unwrap();
            let line = heading_line(d, to);
            d.move_item(index, MoveTo::Heading(line)).unwrap();
        })
    };
    // At the end of the file.
    assert_eq!(
        moved("## A\n\n- x\n\n## B\n\n- y\n", "y", "A"),
        "## A\n\n- x\n- y\n\n## B\n"
    );
    assert_eq!(
        moved("## A\n\n- x\n\n## B\n\n- y", "y", "A"),
        "## A\n\n- x\n- y\n\n## B",
        "still without a newline at the end"
    );
    // At the start of the file.
    assert_eq!(
        moved("- x\n\n## A\n\n- y\n", "x", "A"),
        "## A\n\n- y\n- x\n"
    );
    // Only blank lines from both sides of the item are joined: other
    // spacing is kept.
    assert_eq!(
        moved("## A\n\n\n- x\n\n## B\n\n- y\n", "x", "B"),
        "## A\n\n\n## B\n\n- y\n- x\n"
    );
    assert_eq!(
        moved("## A\n\n- w\n- x\n\n## B\n\n- y\n", "x", "B"),
        "## A\n\n- w\n\n## B\n\n- y\n- x\n"
    );
}

#[test]
fn move_item_to_its_own_section_changes_nothing() {
    let mut doc = parse(SECTIONS);
    let work = heading_line(&doc, "Work");
    assert_eq!(doc.move_item(0, MoveTo::Heading(work)), Ok(Some(0)));
    assert_eq!(doc.to_text(), SECTIONS);
}

#[test]
fn move_item_to_a_new_heading_at_the_end() {
    // The new heading is at the level of the item's own heading.
    let mut doc = parse(SECTIONS);
    let index = doc
        .move_item(1, MoveTo::NewHeading("Garden".to_string()))
        .unwrap()
        .unwrap();
    assert_eq!(
        doc.to_text(),
        "# Tasks\n\n## Work\n\n- a k:: 1\n  - a child\n\n## Home\n\n- c\n\n## Empty\n\nSome text.\n\n## Garden\n\n- b\n"
    );
    assert_eq!(doc.items[index].section.as_deref(), Some("Garden"));

    // Without a newline at the end of the file, there still isn't one.
    assert_eq!(
        edited("## A\n\n- x\n- y", |d| {
            d.move_item(1, MoveTo::NewHeading("B".to_string())).unwrap();
        }),
        "## A\n\n- x\n\n## B\n\n- y"
    );

    // With no headings, it's a top-level heading.
    assert_eq!(
        edited("- x\n- y\n", |d| {
            d.move_item(1, MoveTo::NewHeading("Later".to_string()))
                .unwrap();
        }),
        "- x\n\n# Later\n\n- y\n"
    );
}

#[test]
fn moved_items_are_indented_like_the_items_they_join() {
    let mut doc = Document::parse(
        "## A\n\n- p\n  - q k:: 1\n    - r\n\n## B\n\n- s\n",
        &syntax(RowMode::All),
    );
    let b = heading_line(&doc, "B");
    let q = doc.items.iter().position(|i| i.title == "q").unwrap();
    doc.move_item(q, MoveTo::Heading(b)).unwrap();
    assert_eq!(
        doc.to_text(),
        "## A\n\n- p\n\n## B\n\n- s\n- q k:: 1\n  - r\n"
    );
}

#[test]
fn move_item_keeps_crlf() {
    let mut doc = parse("## A\r\n\r\n- x\r\n- y\r\n\r\n## B\r\n\r\n- z\r\n");
    let b = heading_line(&doc, "B");
    doc.move_item(0, MoveTo::Heading(b)).unwrap();
    assert_eq!(
        doc.to_text(),
        "## A\r\n\r\n- y\r\n\r\n## B\r\n\r\n- z\r\n- x\r\n"
    );
    let mut doc = parse("- x\r\n- y\r\n");
    doc.move_item(0, MoveTo::NewHeading("N".to_string()))
        .unwrap();
    assert_eq!(doc.to_text(), "- y\r\n\r\n# N\r\n\r\n- x\r\n");
}

#[test]
fn move_item_refuses_bad_targets() {
    let mut doc = parse(SECTIONS);
    assert_eq!(
        doc.move_item(0, MoveTo::Heading(4)),
        Err(EditError::NoSuchHeading { line: 4 }),
        "line 4 is an item"
    );
    assert_eq!(
        doc.move_item(9, MoveTo::Heading(0)),
        Err(EditError::NoSuchItem { index: 9 })
    );
    assert_eq!(
        doc.move_item(0, MoveTo::NewHeading("  ".to_string())),
        Err(EditError::EmptyHeading)
    );
    assert_eq!(
        doc.move_item(0, MoveTo::NewHeading("a\nb".to_string())),
        Err(EditError::Multiline)
    );
    assert!(matches!(
        doc.move_item(0, MoveTo::NewHeading("Garden ##".to_string())),
        Err(EditError::WouldChangeMeaning { .. })
    ));
    assert_eq!(doc.to_text(), SECTIONS, "nothing changed");
}

// ---- moving an item to another file ----------------------------------------

/// Move item `index` of `from` into `into`, to where `to` says (given the
/// document it goes into). Returns both texts and the item's new index.
fn moved_into(
    from: &str,
    into: &str,
    index: usize,
    to: impl FnOnce(&Document) -> MoveTo,
) -> Result<(String, String, Option<usize>), EditError> {
    let mut a = parse(from);
    let mut b = parse(into);
    let to = to(&b);
    let new = a.move_item_into(index, &mut b, to)?;
    Ok((a.to_text(), b.to_text(), new))
}

#[test]
fn move_item_into_another_file_goes_below_its_last_item() {
    let (a, b, new) =
        moved_into("- one\n  - sub\n- two\n", "- three\n", 0, |_| MoveTo::End).unwrap();
    assert_eq!(a, "- two\n");
    assert_eq!(b, "- three\n- one\n  - sub\n", "with its sub-items");
    assert_eq!(new, Some(1));
}

#[test]
fn move_item_into_a_file_without_items() {
    let (a, b, new) = moved_into("- one\n", "", 0, |_| MoveTo::End).unwrap();
    assert_eq!(a, "");
    assert_eq!(b, "- one\n");
    assert_eq!(new, Some(0));

    let (_, b, _) = moved_into("- one\n", "Some notes.\n", 0, |_| MoveTo::End).unwrap();
    assert_eq!(b, "Some notes.\n\n- one\n", "after a blank line");
}

#[test]
fn move_item_into_another_file_under_a_heading() {
    let (a, b, _) = moved_into(
        "## Work\n\n- one\n- two\n",
        "# Work\n\n- x\n\n# Home\n\n- y\n",
        0,
        |d| MoveTo::Heading(heading_line(d, "Work")),
    )
    .unwrap();
    assert_eq!(a, "## Work\n\n- two\n");
    assert_eq!(b, "# Work\n\n- x\n- one\n\n# Home\n\n- y\n");
}

#[test]
fn move_item_into_another_file_under_a_new_heading() {
    // At the level of the item's own heading.
    let (_, b, _) = moved_into("## Work\n\n- one\n", "- y\n", 0, |_| {
        MoveTo::NewHeading("Work".to_string())
    })
    .unwrap();
    assert_eq!(b, "- y\n\n## Work\n\n- one\n");
}

#[test]
fn move_item_into_another_file_uses_its_line_endings() {
    let (_, b, _) = moved_into("- one\n", "- x\r\n", 0, |_| MoveTo::End).unwrap();
    assert_eq!(b, "- x\r\n- one\r\n");
    let (_, b, _) = moved_into("- one\r\n", "- x", 0, |_| MoveTo::End).unwrap();
    assert_eq!(b, "- x\n- one", "and whether it ends with a newline");
}

#[test]
fn move_item_into_a_heading_that_isnt_there_changes_neither_file() {
    let mut a = parse("- one\n");
    let mut b = parse("- x\n");
    assert_eq!(
        a.move_item_into(0, &mut b, MoveTo::Heading(5)),
        Err(EditError::NoSuchHeading { line: 5 })
    );
    assert_eq!(a.to_text(), "- one\n");
    assert_eq!(b.to_text(), "- x\n");
}

#[test]
fn move_item_to_the_end_of_its_own_file() {
    assert_eq!(
        edited("# A\n\n- one\n- two\n\n# B\n\n- three\n", |d| {
            d.move_item(0, MoveTo::End).unwrap();
        }),
        "# A\n\n- two\n\n# B\n\n- three\n- one\n"
    );
}
