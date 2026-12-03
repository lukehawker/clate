//! Archiving: with an archive heading, a ticked item moves under it, under a
//! heading named after the section it came from, and moves back when it's
//! unticked.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use clate_core::Document;
use clate_core::config::{RowMode, Syntax};
use clate_core::writer::{Archive, EditError, InsertAt, NewItem};

fn parse_as(text: &str, rows: RowMode) -> Document {
    let syntax = Syntax {
        separator: "::".to_string(),
        rows,
        rows_without_database: RowMode::TopLevel,
        entry_level: None,
    };
    Document::parse(text, &syntax)
}

fn parse(text: &str) -> Document {
    parse_as(text, RowMode::TopLevel)
}

const ARCHIVE: Archive = Archive {
    heading: "Archive",
    section: None,
};

/// Tick or untick the item with this title, with the archive. Returns its
/// new index.
fn tick_in(doc: &mut Document, archive: &Archive, title: &str, done: bool) -> usize {
    let index = doc
        .items
        .iter()
        .position(|i| i.title == title)
        .unwrap_or_else(|| panic!("no item {title}"));
    doc.set_done(index, done, &[], Some(archive))
        .unwrap()
        .expect("still a row")
}

fn tick(doc: &mut Document, title: &str, done: bool) -> usize {
    tick_in(doc, &ARCHIVE, title, done)
}

const TODO: &str = "\
# Todo

## Website

- [ ] Write FAQ
- [ ] Fix form

## Admin

- [ ] Pay invoice
";

#[test]
fn a_ticked_item_moves_under_its_section_in_the_archive() {
    let mut doc = parse(TODO);
    let index = tick(&mut doc, "Fix form", true);
    assert_eq!(
        doc.to_text(),
        "\
# Todo

## Website

- [ ] Write FAQ

## Admin

- [ ] Pay invoice

## Archive

### Website

- [x] Fix form
"
    );
    let item = &doc.items[index];
    assert_eq!(item.title, "Fix form");
    assert_eq!(
        item.section.as_deref(),
        Some("Website"),
        "it keeps its section"
    );
    assert!(doc.is_archived(index, &ARCHIVE));
    assert!(!doc.is_archived(0, &ARCHIVE));
}

#[test]
fn more_items_go_under_the_headings_already_there() {
    let mut doc = parse(TODO);
    tick(&mut doc, "Fix form", true);
    tick(&mut doc, "Pay invoice", true);
    tick(&mut doc, "Write FAQ", true);
    assert_eq!(
        doc.to_text(),
        "\
# Todo

## Website

## Admin

## Archive

### Website

- [x] Fix form
- [x] Write FAQ

### Admin

- [x] Pay invoice
"
    );
}

#[test]
fn an_unticked_item_moves_back_and_the_empty_archive_goes() {
    let mut doc = parse(TODO);
    tick(&mut doc, "Fix form", true);
    let index = tick(&mut doc, "Fix form", false);
    assert_eq!(doc.to_text(), TODO, "ticking and unticking the last item");
    assert!(!doc.is_archived(index, &ARCHIVE));
    assert_eq!(doc.items[index].checkbox, Some(false));

    // An item goes back below the items under its heading.
    let mut doc = parse(TODO);
    tick(&mut doc, "Write FAQ", true);
    tick(&mut doc, "Write FAQ", false);
    assert_eq!(
        doc.to_text(),
        TODO.replace(
            "- [ ] Write FAQ\n- [ ] Fix form",
            "- [ ] Fix form\n- [ ] Write FAQ"
        )
    );
}

#[test]
fn an_archive_heading_with_items_left_stays() {
    let mut doc = parse(TODO);
    tick(&mut doc, "Fix form", true);
    tick(&mut doc, "Pay invoice", true);
    tick(&mut doc, "Fix form", false);
    assert_eq!(
        doc.to_text(),
        "\
# Todo

## Website

- [ ] Write FAQ
- [ ] Fix form

## Admin

## Archive

### Admin

- [x] Pay invoice
"
    );
}

#[test]
fn items_under_the_heading_the_archive_is_under_need_no_heading_of_their_own() {
    // A file with one top heading gets the archive under it.
    let mut doc = parse("## Tasks\n\n- [ ] a\n- [ ] b\n");
    tick(&mut doc, "a", true);
    assert_eq!(
        doc.to_text(),
        "## Tasks\n\n- [ ] b\n\n### Archive\n\n- [x] a\n"
    );
    tick(&mut doc, "a", false);
    assert_eq!(doc.to_text(), "## Tasks\n\n- [ ] b\n- [ ] a\n");
}

#[test]
fn a_file_without_headings_gets_an_archive_at_the_end() {
    let mut doc = parse("- [ ] a\n- [ ] b\n");
    tick(&mut doc, "a", true);
    assert_eq!(doc.to_text(), "- [ ] b\n\n## Archive\n\n- [x] a\n");
    tick(&mut doc, "a", false);
    assert_eq!(doc.to_text(), "- [ ] b\n- [ ] a\n");

    // With nothing above the archive, the item goes above it.
    let mut doc = parse("## Archive\n\n- [x] a\n");
    tick(&mut doc, "a", false);
    assert_eq!(doc.to_text(), "- [ ] a\n");
}

#[test]
fn a_file_with_several_top_headings_gets_an_archive_beside_them() {
    let mut doc = parse("# Work\n\n- [ ] a\n\n# Home\n\n- [ ] b\n");
    tick(&mut doc, "a", true);
    assert_eq!(
        doc.to_text(),
        "# Work\n\n# Home\n\n- [ ] b\n\n# Archive\n\n## Work\n\n- [x] a\n"
    );
}

#[test]
fn a_database_of_one_section_keeps_its_archive_in_that_section() {
    let text = "\
# Notes

## Tasks

- [ ] a

### Website

- [ ] w

## Ideas

- i
";
    let archive = Archive {
        heading: "Archive",
        section: Some("Tasks"),
    };
    let mut doc = parse(text);
    tick_in(&mut doc, &archive, "a", true);
    let one = "\
# Notes

## Tasks

### Website

- [ ] w

### Archive

- [x] a

## Ideas

- i
";
    assert_eq!(doc.to_text(), one);

    let index = tick_in(&mut doc, &archive, "w", true);
    assert_eq!(
        doc.to_text(),
        "\
# Notes

## Tasks

### Website

### Archive

- [x] a

#### Website

- [x] w

## Ideas

- i
"
    );
    assert_eq!(
        doc.items[index].headings,
        ["Notes", "Tasks", "Archive", "Website"]
    );

    tick_in(&mut doc, &archive, "w", false);
    assert_eq!(doc.to_text(), one);
}

#[test]
fn items_outside_the_databases_section_dont_move() {
    let text = "## Tasks\n\n- [ ] a\n\n## Ideas\n\n- [ ] i\n";
    let archive = Archive {
        heading: "Archive",
        section: Some("Tasks"),
    };
    let mut doc = parse(text);
    tick_in(&mut doc, &archive, "i", true);
    assert_eq!(doc.to_text(), text.replace("[ ] i", "[x] i"));
}

#[test]
fn an_archive_heading_thats_there_already_is_used() {
    let text = "\
## Archive

Old things.

## Tasks

- [ ] a
";
    let mut doc = parse(text);
    tick(&mut doc, "a", true);
    assert_eq!(
        doc.to_text(),
        "\
## Archive

Old things.

### Tasks

- [x] a

## Tasks
"
    );
    tick(&mut doc, "a", false);
    assert_eq!(doc.to_text(), text, "the archive has text, so it stays");
}

#[test]
fn an_item_whose_heading_has_gone_gets_it_back_above_the_archive() {
    let mut doc = parse(
        "\
# Todo

## Admin

- [ ] x

## Archive

### Website

- [x] Fix form
",
    );
    tick(&mut doc, "Fix form", false);
    assert_eq!(
        doc.to_text(),
        "\
# Todo

## Admin

- [ ] x

## Website

- [ ] Fix form
"
    );
}

#[test]
fn items_in_place_dont_move() {
    let mut doc = parse(TODO);
    // Not done, and not in the archive.
    assert_eq!(doc.set_done(0, false, &[], Some(&ARCHIVE)), Ok(Some(0)));
    assert_eq!(doc.to_text(), TODO);

    // Done, and in the archive: ticking it again changes nothing.
    let index = tick(&mut doc, "Fix form", true);
    let text = doc.to_text();
    assert_eq!(
        doc.set_done(index, true, &[], Some(&ARCHIVE)),
        Ok(Some(index))
    );
    assert_eq!(doc.to_text(), text);

    // Without an archive, nothing moves.
    let mut doc = parse(TODO);
    assert_eq!(doc.set_done(1, true, &[], None), Ok(Some(1)));
    assert_eq!(doc.to_text(), TODO.replace("[ ] Fix form", "[x] Fix form"));
}

#[test]
fn sub_items_move_with_their_item_and_stay_with_it() {
    let text = "## Tasks\n\n- [ ] a\n  - [ ] a1\n    more about a1\n- [ ] b\n";
    let mut doc = parse_as(text, RowMode::All);
    tick(&mut doc, "a1", true);
    assert_eq!(
        doc.to_text(),
        text.replace("[ ] a1", "[x] a1"),
        "a ticked sub-item stays with its item"
    );
    tick(&mut doc, "a", true);
    assert_eq!(
        doc.to_text(),
        "## Tasks\n\n- [ ] b\n\n### Archive\n\n- [x] a\n  - [x] a1\n    more about a1\n"
    );
}

#[test]
fn fields_are_set_in_the_same_edit() {
    let mut doc = parse("- [ ] a status:: doing\n");
    doc.set_done(
        0,
        true,
        &[("status".to_string(), "done".to_string())],
        Some(&ARCHIVE),
    )
    .unwrap();
    assert_eq!(doc.to_text(), "## Archive\n\n- [x] a status:: done\n");
}

#[test]
fn nothing_changes_if_the_archive_cant_be_made() {
    // There's no heading below ######.
    let text = "###### Deep\n\n- [ ] a\n";
    let mut doc = parse(text);
    let error = doc.set_done(0, true, &[], Some(&ARCHIVE)).unwrap_err();
    assert_eq!(error, EditError::ArchiveTooDeep);
    assert_eq!(doc.to_text(), text);

    // A heading that wouldn't read back as itself.
    let odd = Archive {
        heading: "Done #",
        section: None,
    };
    let text = "- [ ] a\n";
    let mut doc = parse(text);
    let error = doc.set_done(0, true, &[], Some(&odd)).unwrap_err();
    assert!(
        matches!(error, EditError::WouldChangeMeaning { .. }),
        "{error:?}"
    );
    assert_eq!(doc.to_text(), text);
}

#[test]
fn line_endings_and_a_missing_last_newline_are_kept() {
    let mut doc = parse("## Tasks\r\n\r\n- [ ] a\r\n- [ ] b\r\n");
    tick(&mut doc, "a", true);
    assert_eq!(
        doc.to_text(),
        "## Tasks\r\n\r\n- [ ] b\r\n\r\n### Archive\r\n\r\n- [x] a\r\n"
    );

    let mut doc = parse("- [ ] a\n- [ ] b");
    tick(&mut doc, "a", true);
    assert_eq!(doc.to_text(), "- [ ] b\n\n## Archive\n\n- [x] a");
    tick(&mut doc, "a", false);
    assert_eq!(doc.to_text(), "- [ ] b\n- [ ] a");
}

// ---- new items -----------------------------------------------------------

fn add(text: &str, at: InsertAt) -> String {
    let mut doc = parse(text);
    let at = doc.outside_archive(at, &ARCHIVE);
    let new = NewItem {
        title: "new".to_string(),
        checkbox: Some(false),
        attrs: Vec::new(),
    };
    doc.add_item(at, &new).unwrap();
    doc.to_text()
}

#[test]
fn new_items_dont_go_in_the_archive() {
    let text = "# Todo\n\n- [ ] b\n\n## Archive\n\n- [x] a\n";
    assert_eq!(
        add(text, InsertAt::End),
        "# Todo\n\n- [ ] b\n- [ ] new\n\n## Archive\n\n- [x] a\n"
    );
    assert_eq!(
        add(text, InsertAt::Start),
        "# Todo\n\n- [ ] new\n- [ ] b\n\n## Archive\n\n- [x] a\n"
    );

    // With every item archived, they go above it.
    let text = "## Archive\n\n- [x] a\n";
    let expected = "- [ ] new\n\n## Archive\n\n- [x] a\n";
    assert_eq!(add(text, InsertAt::End), expected);
    assert_eq!(add(text, InsertAt::Start), expected);

    // Without an archive, they go where they would.
    assert_eq!(add("- [ ] b\n", InsertAt::End), "- [ ] b\n- [ ] new\n");
}
