//! Databases of entries: `###` headings with `key:: value` lines under them,
//! edited in the app.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use clate::app::{Action, App, InputEdit, Mode};
use clate_core::config::LoadOptions;
use jiff::civil::{Date, date};

const TODAY: Date = date(2026, 11, 28);

const NOTES: &str = "\
## Website

### Fix booking form
type:: task
status:: todo

The form drops the phone number.

#### Check Safari
status:: todo

## Admin

### Pay invoice
status:: todo
";

const CONFIG: &str = "\
databases:
  notes:
    source: notes.md
    items: entries
    when_done: { status: done }
    when_undone: { status: todo }
";

struct Project {
    dir: tempfile::TempDir,
    app: App,
}

impl Project {
    fn new(markdown: &str, config: &str) -> Project {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.md"), markdown).unwrap();
        std::fs::write(dir.path().join("clate.yaml"), config).unwrap();
        let options = LoadOptions {
            markdown: Some(PathBuf::from("notes.md")),
            cwd: dir.path().to_path_buf(),
            ..LoadOptions::default()
        };
        let app = App::open(options, None, Some(Path::new("notes.md")), None, TODAY).unwrap();
        Project { dir, app }
    }

    fn file(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("notes.md")).unwrap()
    }

    fn press(&mut self, action: Action) {
        self.app.update(action);
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.press(Action::Input(InputEdit::Char(c)));
        }
    }

    fn titles(&self) -> Vec<String> {
        self.app
            .rows
            .iter()
            .map(|&i| self.app.items()[i].title.clone())
            .collect()
    }

    fn select(&mut self, title: &str) {
        self.press(Action::FirstRow);
        for _ in 0..self.app.rows.len() {
            if self.app.selected_item().is_some_and(|i| i.title == title) {
                return;
            }
            self.press(Action::MoveDown);
        }
        panic!("no row {title}");
    }

    fn column(&mut self, field: &str) {
        let index = self
            .app
            .columns()
            .iter()
            .position(|c| c == field)
            .unwrap_or_else(|| panic!("no column {field}"));
        for _ in 0..20 {
            self.press(Action::MoveLeft);
        }
        for _ in 0..index {
            self.press(Action::MoveRight);
        }
    }

    fn message(&self) -> String {
        self.app
            .message
            .as_ref()
            .map_or_else(String::new, |m| m.text.clone())
    }

    fn picker_labels(&self) -> Vec<String> {
        let Mode::Picker(picker) = &self.app.mode else {
            panic!("no list: {:?}", self.app.mode)
        };
        self.app
            .picker_items(&picker.kind)
            .into_iter()
            .map(|i| format!("{} {}", i.mark, i.label).trim().to_string())
            .collect()
    }

    fn pick(&mut self, label: &str) {
        let labels = self.picker_labels();
        let index = labels
            .iter()
            .position(|l| l.ends_with(label))
            .unwrap_or_else(|| panic!("no {label} in {labels:?}"));
        self.press(Action::FirstRow);
        for _ in 0..index {
            self.press(Action::MoveDown);
        }
        self.press(Action::Confirm);
    }
}

#[test]
fn entries_are_the_rows() {
    let p = Project::new(NOTES, CONFIG);
    assert_eq!(
        p.titles(),
        ["Fix booking form", "Check Safari", "Pay invoice"]
    );
    assert_eq!(
        p.app.columns(),
        ["title", "type", "status", "section", "parent"],
        "no `done`, since entries have no checkbox"
    );
}

#[test]
fn a_field_is_edited_on_its_own_line() {
    let mut p = Project::new(NOTES, CONFIG);
    p.select("Pay invoice");
    p.column("status");
    p.press(Action::Edit);
    for _ in 0..10 {
        p.press(Action::Input(InputEdit::Backspace));
    }
    p.type_text("doing");
    p.press(Action::Confirm);
    assert!(
        p.file().ends_with("### Pay invoice\nstatus:: doing\n"),
        "{}",
        p.file()
    );
}

#[test]
fn ticking_an_entry_writes_when_done_and_back() {
    let mut p = Project::new(NOTES, CONFIG);
    p.select("Pay invoice");
    p.press(Action::ToggleDone);
    assert!(p.file().ends_with("### Pay invoice\nstatus:: done\n"));
    assert_eq!(p.message(), "“Pay invoice” is done: status done.");
    p.press(Action::ToggleDone);
    assert_eq!(p.file(), NOTES);
    assert_eq!(p.message(), "“Pay invoice” isn't done: status todo.");

    // Without `when_done`, there's nothing to write.
    let mut p = Project::new(
        NOTES,
        "databases:\n  notes:\n    source: notes.md\n    items: entries\n",
    );
    p.press(Action::ToggleDone);
    assert_eq!(p.file(), NOTES);
    assert!(p.message().contains("no checkbox"), "{}", p.message());
}

#[test]
fn a_new_entry_is_a_heading_at_the_selected_ones_level() {
    let mut p = Project::new(NOTES, CONFIG);
    p.select("Fix booking form");
    p.press(Action::NewItem);
    p.type_text("Write FAQ");
    p.press(Action::Confirm);
    assert!(
        p.file()
            .contains("#### Check Safari\nstatus:: todo\n\n### Write FAQ\ntype::\n\n## Admin"),
        "after the whole block, with an empty field so it's an entry:\n{}",
        p.file()
    );

    // Below a child, it's a child too.
    p.select("Check Safari");
    p.press(Action::NewItem);
    p.type_text("Check Firefox");
    p.press(Action::Confirm);
    assert!(
        p.file()
            .contains("#### Check Safari\nstatus:: todo\n\n#### Check Firefox\ntype::\n"),
        "{}",
        p.file()
    );
}

#[test]
fn the_parent_column_puts_an_entry_inside_another() {
    let mut p = Project::new(NOTES, CONFIG);
    p.select("Pay invoice");
    p.column("parent");
    p.press(Action::Edit);
    assert_eq!(
        p.picker_labels(),
        ["• (none)", "Fix booking form", "Check Safari"],
        "the other entries, indented by depth"
    );
    p.pick("Fix booking form");
    assert_eq!(
        p.message(),
        "“Pay invoice” is inside “Fix booking form” now."
    );
    assert_eq!(
        p.file(),
        "\
## Website

### Fix booking form
type:: task
status:: todo

The form drops the phone number.

#### Check Safari
status:: todo

#### Pay invoice
status:: todo

## Admin
"
    );

    p.press(Action::Undo);
    assert_eq!(p.file(), NOTES);
}

#[test]
fn an_entry_moves_between_sections() {
    let mut p = Project::new(NOTES, CONFIG);
    p.select("Check Safari");
    p.column("section");
    p.press(Action::Edit);
    assert_eq!(
        p.picker_labels(),
        ["• Website", "Admin", "New section…"],
        "only the sections, not the entries"
    );
    p.pick("Admin");
    assert!(
        p.file()
            .ends_with("### Pay invoice\nstatus:: todo\n\n### Check Safari\nstatus:: todo\n"),
        "a top-level entry there:\n{}",
        p.file()
    );
}

#[test]
fn z_shows_an_entrys_text() {
    let mut p = Project::new(NOTES, CONFIG);
    p.select("Fix booking form");
    p.press(Action::Expand);
    match &p.app.mode {
        Mode::Value { title, text, .. } => {
            assert_eq!(title, "Fix booking form");
            assert_eq!(text, "The form drops the phone number.");
        }
        other => panic!("no pop-up: {other:?}"),
    }

    p.press(Action::Cancel);
    p.select("Pay invoice");
    p.press(Action::Expand);
    match &p.app.mode {
        Mode::Value { text, .. } => assert!(text.contains("no text"), "{text}"),
        other => panic!("no pop-up: {other:?}"),
    }
}

#[test]
fn the_reading_pane_opens_and_closes() {
    let mut p = Project::new(NOTES, CONFIG);
    assert!(!p.app.pane_open);
    p.press(Action::TogglePane);
    assert!(p.app.pane_open);
    p.press(Action::TogglePane);
    assert!(!p.app.pane_open);

    let p = Project::new(NOTES, &format!("{CONFIG}pane: {{ open: true }}\n"));
    assert!(p.app.pane_open, "the config can open it from the start");
}
