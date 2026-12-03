//! Entries: `###` headings with `key:: value` lines under them, read as rows
//! when a database has `items: entries`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use clate_core::Document;
use clate_core::config::{RowMode, Syntax};
use clate_core::writer::{EditError, InsertAt, MoveTo, NewItem};

fn parse(text: &str) -> Document {
    let syntax = Syntax {
        separator: "::".to_string(),
        rows: RowMode::TopLevel,
        rows_without_database: RowMode::TopLevel,
        entry_level: Some(3),
    };
    Document::parse(text, &syntax)
}

fn titles(doc: &Document) -> Vec<&str> {
    doc.items.iter().map(|i| i.title.as_str()).collect()
}

fn index(doc: &Document, title: &str) -> usize {
    doc.items
        .iter()
        .position(|i| i.title == title)
        .unwrap_or_else(|| panic!("no entry {title} in {:?}", titles(doc)))
}

fn attrs(doc: &Document, title: &str) -> Vec<(String, String)> {
    doc.items[index(doc, title)]
        .attrs
        .iter()
        .map(|a| (a.key.clone(), a.value.clone()))
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

const NOTES: &str = "\
# Notes

## Website

owner:: sam

### Fix booking form
type:: task
status:: todo

The form drops the phone number.

#### Check Safari
status:: todo

### Ideas

Not an entry: it has no fields.

- a list item status:: todo

## Admin

### Pay invoice

status:: todo due:: 2026-12-05
";

// ---- reading ---------------------------------------------------------------

#[test]
fn headings_with_fields_under_them_are_entries() {
    let doc = parse(NOTES);
    assert_eq!(
        titles(&doc),
        ["Fix booking form", "Check Safari", "Pay invoice"],
        "not `## Website`, which is a section, nor `### Ideas`, which has no fields, nor the list item"
    );
    assert_eq!(doc.to_text(), NOTES, "reading changes nothing");

    let fix = &doc.items[0];
    assert_eq!(fix.section.as_deref(), Some("Website"));
    assert_eq!(fix.headings, ["Notes", "Website"]);
    assert_eq!(fix.checkbox, None);
    assert_eq!(
        attrs(&doc, "Fix booking form"),
        pairs(&[("type", "task"), ("status", "todo")])
    );
    let entry = fix.entry.as_ref().unwrap();
    assert_eq!(entry.level, 3);
    assert_eq!(entry.parent, None);
    assert_eq!(doc.body(0), "The form drops the phone number.");

    // A child entry is a row too, inside its parent's block.
    let safari = &doc.items[1];
    assert_eq!(safari.entry.as_ref().unwrap().level, 4);
    assert_eq!(
        safari.entry.as_ref().unwrap().parent.as_deref(),
        Some("Fix booking form")
    );
    assert_eq!(safari.section.as_deref(), Some("Website"));
    assert!(fix.line < safari.line && safari.line < fix.end_line);

    // A blank line between the heading and its fields is fine, and a line
    // can have more than one field.
    assert_eq!(
        attrs(&doc, "Pay invoice"),
        pairs(&[("status", "todo"), ("due", "2026-12-05")])
    );
    assert_eq!(doc.items[2].section.as_deref(), Some("Admin"));
}

#[test]
fn a_list_items_body_is_the_lines_that_continue_it() {
    let syntax = Syntax {
        separator: "::".to_string(),
        rows: RowMode::TopLevel,
        rows_without_database: RowMode::TopLevel,
        entry_level: None,
    };
    let doc = Document::parse("- a\n  more about a\n  - a sub-item\n- b\n", &syntax);
    assert_eq!(doc.body(0), "more about a\n- a sub-item");
    assert_eq!(doc.body(1), "");
}

// ---- editing fields and titles ---------------------------------------------

#[test]
fn fields_are_edited_on_their_own_lines() {
    let mut doc = parse(NOTES);
    let fix = index(&doc, "Fix booking form");
    doc.set_attr(fix, "status", "doing").unwrap();
    doc.set_attr(fix, "due", "2026-12-09").unwrap();
    assert!(
        doc.to_text().contains(
            "### Fix booking form\ntype:: task\nstatus:: doing\ndue:: 2026-12-09\n\nThe form"
        ),
        "a new field goes below the others:\n{}",
        doc.to_text()
    );

    doc.remove_attr(fix, "type").unwrap();
    assert!(
        doc.to_text()
            .contains("### Fix booking form\nstatus:: doing\ndue:: 2026-12-09\n")
    );

    // On a line with more than one, only that one goes.
    let pay = index(&doc, "Pay invoice");
    doc.remove_attr(pay, "status").unwrap();
    assert!(
        doc.to_text()
            .ends_with("### Pay invoice\n\ndue:: 2026-12-05\n")
    );

    doc.rename_attr(pay, "due", "deadline").unwrap();
    assert!(
        doc.to_text()
            .ends_with("### Pay invoice\n\ndeadline:: 2026-12-05\n")
    );
}

#[test]
fn an_entry_keeps_at_least_one_field() {
    let text = "## A\n\n### x\nstatus:: todo\n";
    let mut doc = parse(text);
    assert_eq!(
        doc.remove_attr(0, "status"),
        Err(EditError::EntryNeedsAField)
    );
    assert_eq!(doc.to_text(), text);
}

#[test]
fn the_title_is_the_headings_text() {
    let mut doc = parse(NOTES);
    let fix = index(&doc, "Fix booking form");
    doc.set_title(fix, "Fix the booking form").unwrap();
    assert!(
        doc.to_text()
            .contains("\n### Fix the booking form\ntype:: task\n")
    );
    assert_eq!(doc.set_title(fix, " "), Err(EditError::EmptyHeading));
}

#[test]
fn entries_have_no_checkbox() {
    let mut doc = parse(NOTES);
    assert_eq!(doc.toggle_done(0), Err(EditError::NoCheckbox));
}

// ---- adding, deleting and moving -------------------------------------------

fn new_entry(title: &str, attrs: &[(&str, &str)]) -> NewItem {
    NewItem {
        title: title.to_string(),
        checkbox: None,
        attrs: pairs(attrs),
    }
}

#[test]
fn a_new_entry_goes_below_the_selected_one_at_its_level() {
    let mut doc = parse(NOTES);
    let fix = index(&doc, "Fix booking form");
    let new = doc
        .add_item(
            InsertAt::After(fix),
            &new_entry("Write FAQ", &[("status", "todo")]),
        )
        .unwrap()
        .unwrap();
    assert_eq!(doc.items[new].title, "Write FAQ");
    assert!(
        doc.to_text().contains(
            "#### Check Safari\nstatus:: todo\n\n### Write FAQ\nstatus:: todo\n\n### Ideas"
        ),
        "after the whole block, children and all:\n{}",
        doc.to_text()
    );

    // Below a child, it's a child too.
    let safari = index(&doc, "Check Safari");
    let new = doc
        .add_item(
            InsertAt::After(safari),
            &new_entry("Check Firefox", &[("status", "todo")]),
        )
        .unwrap()
        .unwrap();
    assert_eq!(doc.items[new].entry.as_ref().unwrap().level, 4);
    assert_eq!(
        doc.items[new].entry.as_ref().unwrap().parent.as_deref(),
        Some("Fix booking form")
    );
}

#[test]
fn a_new_entry_with_nothing_selected_is_a_level_3_heading() {
    let mut doc = parse("## Admin\n\n### Pay invoice\nstatus:: todo\n");
    doc.add_item(
        InsertAt::End,
        &new_entry("Renew domain", &[("status", "todo")]),
    )
    .unwrap();
    assert_eq!(
        doc.to_text(),
        "## Admin\n\n### Pay invoice\nstatus:: todo\n\n### Renew domain\nstatus:: todo\n"
    );
    doc.add_item(
        InsertAt::EndOfSection("Admin".to_string()),
        &new_entry("File taxes", &[("status", "todo")]),
    )
    .unwrap();
    assert!(
        doc.to_text()
            .ends_with("### Renew domain\nstatus:: todo\n\n### File taxes\nstatus:: todo\n")
    );

    let mut doc = parse("## Admin\n\n### Pay invoice\nstatus:: todo\n");
    doc.add_item(InsertAt::Start, &new_entry("First", &[("status", "todo")]))
        .unwrap();
    assert_eq!(
        doc.to_text(),
        "## Admin\n\n### First\nstatus:: todo\n\n### Pay invoice\nstatus:: todo\n"
    );
    assert_eq!(
        doc.add_item(InsertAt::End, &new_entry(" ", &[("status", "todo")])),
        Err(EditError::EmptyHeading)
    );
}

#[test]
fn deleting_an_entry_takes_its_block() {
    let mut doc = parse(NOTES);
    doc.delete_item(index(&doc, "Fix booking form")).unwrap();
    assert!(
        doc.to_text().contains("owner:: sam\n\n### Ideas\n"),
        "with its child, and no extra blank lines:\n{}",
        doc.to_text()
    );
    assert_eq!(titles(&doc), ["Pay invoice"]);
}

#[test]
fn moving_an_entry_to_another_section_takes_its_block_to_the_end() {
    let mut doc = parse(NOTES);
    let admin = doc
        .headings()
        .into_iter()
        .find(|h| h.text == "Admin")
        .unwrap();
    let fix = index(&doc, "Fix booking form");
    let moved = doc
        .move_item(fix, MoveTo::Heading(admin.line))
        .unwrap()
        .unwrap();
    assert_eq!(doc.items[moved].section.as_deref(), Some("Admin"));
    assert!(
        doc.to_text().ends_with(
            "status:: todo due:: 2026-12-05\n\n### Fix booking form\ntype:: task\nstatus:: todo\n\nThe form drops the phone number.\n\n#### Check Safari\nstatus:: todo\n"
        ),
        "{}",
        doc.to_text()
    );

    // A child moved to a section is a top-level entry there.
    let mut doc = parse(NOTES);
    let admin = doc
        .headings()
        .into_iter()
        .find(|h| h.text == "Admin")
        .unwrap();
    let safari = index(&doc, "Check Safari");
    let moved = doc
        .move_item(safari, MoveTo::Heading(admin.line))
        .unwrap()
        .unwrap();
    assert_eq!(doc.items[moved].entry.as_ref().unwrap().level, 3);
    assert!(
        doc.to_text()
            .ends_with("\n\n### Check Safari\nstatus:: todo\n")
    );
}

// ---- parents ---------------------------------------------------------------

#[test]
fn giving_an_entry_a_parent_moves_it_inside_one_level_down() {
    let mut doc = parse(NOTES);
    let pay = index(&doc, "Pay invoice");
    let fix = index(&doc, "Fix booking form");
    let moved = doc.set_parent(pay, Some(fix)).unwrap().unwrap();
    let entry = doc.items[moved].entry.clone().unwrap();
    assert_eq!(entry.level, 4);
    assert_eq!(entry.parent.as_deref(), Some("Fix booking form"));
    assert!(
        doc.to_text().contains(
            "#### Check Safari\nstatus:: todo\n\n#### Pay invoice\n\nstatus:: todo due:: 2026-12-05\n\n### Ideas"
        ),
        "at the end of the parent's block:\n{}",
        doc.to_text()
    );
    assert!(doc.to_text().ends_with("## Admin\n"));

    // Taking the parent away puts it back at the end of its section, as a
    // level 3 heading.
    let pay = index(&doc, "Pay invoice");
    let moved = doc.set_parent(pay, None).unwrap().unwrap();
    assert_eq!(doc.items[moved].entry.as_ref().unwrap().level, 3);
    assert_eq!(doc.items[moved].entry.as_ref().unwrap().parent, None);
    assert!(
        doc.to_text().contains(
            "Not an entry: it has no fields.\n\n- a list item status:: todo\n\n### Pay invoice\n"
        ),
        "{}",
        doc.to_text()
    );
}

#[test]
fn a_parents_children_move_with_it() {
    let mut doc = parse(NOTES);
    let fix = index(&doc, "Fix booking form");
    let pay = index(&doc, "Pay invoice");
    doc.set_parent(fix, Some(pay)).unwrap();
    assert!(
        doc.to_text().ends_with(
            "### Pay invoice\n\nstatus:: todo due:: 2026-12-05\n\n#### Fix booking form\ntype:: task\nstatus:: todo\n\nThe form drops the phone number.\n\n##### Check Safari\nstatus:: todo\n"
        ),
        "{}",
        doc.to_text()
    );
}

#[test]
fn an_entry_cant_go_inside_itself_or_below_level_6() {
    let mut doc = parse(NOTES);
    let fix = index(&doc, "Fix booking form");
    let safari = index(&doc, "Check Safari");
    assert_eq!(doc.set_parent(fix, Some(fix)), Err(EditError::ParentInside));
    assert_eq!(
        doc.set_parent(fix, Some(safari)),
        Err(EditError::ParentInside)
    );

    let text = "## A\n\n### a\nk:: 1\n\n## B\n\n###### deep\nk:: 1\n";
    let mut doc = parse(text);
    let a = index(&doc, "a");
    let deep = index(&doc, "deep");
    assert_eq!(doc.set_parent(a, Some(deep)), Err(EditError::TooDeep));
    assert_eq!(doc.to_text(), text);
}
