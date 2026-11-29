//! Databases whose source is a glob: rows from several files, each edit
//! written to its own file, and files that change, appear or go away.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use clate::app::{Action, App, InputEdit, Mode};
use clate_core::config::LoadOptions;
use jiff::civil::{Date, date};

const TODAY: Date = date(2026, 11, 28);

const CONFIG: &str = "\
databases:
  notes:
    source: { glob: \"notes/**/*.md\" }
    views:
      - { name: All, type: table, columns: [title, status, file] }
      - { name: By file, type: board, group_by: file }
      - { name: By section, type: board, group_by: section }
";

const A: &str = "- one status:: todo\n- two\n";
const B: &str = "# Tasks\n\n- three\n";

struct Project {
    dir: tempfile::TempDir,
    app: App,
}

impl Project {
    fn new(sets: &[&str]) -> Project {
        Project::with_files(
            &[
                ("notes/a.md", A),
                ("notes/sub/b.md", B),
                ("other.md", "- not in the glob\n"),
            ],
            sets,
        )
    }

    fn with_files(files: &[(&str, &str)], sets: &[&str]) -> Project {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("clate.yaml"), CONFIG).unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let app = open(dir.path(), sets);
        Project { dir, app }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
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
            .map(|&r| self.app.items()[r].title.clone())
            .collect()
    }

    /// Select the row with this title.
    fn select(&mut self, title: &str) {
        let row = self
            .titles()
            .iter()
            .position(|t| t == title)
            .unwrap_or_else(|| panic!("no row {title}"));
        self.press(Action::FirstRow);
        for _ in 0..row {
            self.press(Action::MoveDown);
        }
    }

    fn message(&self) -> String {
        self.app
            .message
            .as_ref()
            .map(|m| m.text.clone())
            .unwrap_or_default()
    }

    fn files_changed(&mut self, names: &[&str]) {
        let paths = names.iter().map(|n| self.path(n)).collect();
        self.press(Action::FilesChanged(paths));
    }
}

fn open(dir: &std::path::Path, sets: &[&str]) -> App {
    let options = LoadOptions {
        cwd: dir.to_path_buf(),
        sets: sets.iter().map(|s| (*s).to_string()).collect(),
        ..LoadOptions::default()
    };
    App::open(options, Some("notes"), None, None, TODAY).unwrap()
}

// ---- reading -------------------------------------------------------------

#[test]
fn rows_come_from_every_file_the_glob_matches() {
    let p = Project::new(&[]);
    assert_eq!(p.titles(), vec!["one", "two", "three"]);
    let files: Vec<Option<String>> = p
        .app
        .rows
        .iter()
        .map(|&r| p.app.items()[r].file.clone())
        .collect();
    assert_eq!(
        files,
        vec![
            Some("notes/a.md".to_string()),
            Some("notes/a.md".to_string()),
            Some("notes/sub/b.md".to_string())
        ]
    );
    assert!(p.app.fields.get("file").is_some());
    let real = |p: &std::path::Path| std::fs::canonicalize(p).unwrap();
    assert_eq!(
        p.app
            .watched_folders()
            .iter()
            .map(|f| real(f))
            .collect::<Vec<_>>(),
        vec![real(p.dir.path())]
    );
    let watched: Vec<PathBuf> = p.app.watched_files().iter().map(|f| real(f)).collect();
    assert!(watched.contains(&real(&p.path("notes/a.md"))));
    assert!(watched.contains(&real(&p.path("notes/sub/b.md"))));
}

#[test]
fn excluded_files_are_left_out() {
    let p = Project::new(&["databases.notes.source.exclude=[notes/sub/*]"]);
    assert_eq!(p.titles(), vec!["one", "two"], "notes/sub/b.md is excluded");
    let real = |p: &std::path::Path| std::fs::canonicalize(p).unwrap();
    let watched: Vec<PathBuf> = p.app.watched_files().iter().map(|f| real(f)).collect();
    assert!(!watched.contains(&real(&p.path("notes/sub/b.md"))));
}

#[test]
fn files_that_cant_be_read_are_left_out_and_named() {
    let p = Project::with_files(&[("notes/a.md", A)], &[]);
    std::fs::write(p.path("notes/bad.md"), [0xff, 0xfe, 0x00]).unwrap();
    let app = open(p.dir.path(), &[]);
    assert_eq!(app.rows.len(), 2);
    let message = app.message.unwrap();
    assert!(message.is_error);
    assert!(message.text.contains("notes/bad.md"), "{}", message.text);
}

#[test]
fn a_glob_with_no_files_opens_empty() {
    let mut p = Project::with_files(&[], &[]);
    assert!(p.app.rows.is_empty());
    p.press(Action::NewItem);
    p.type_text("first");
    p.press(Action::Confirm);
    let Mode::Edit(bar) = &p.app.mode else {
        panic!("the bar closed")
    };
    assert_eq!(
        bar.error.as_ref().map(|e| e.message.as_str()),
        Some("there's no file to add it to")
    );
}

// ---- editing ---------------------------------------------------------------

#[test]
fn an_edit_is_saved_to_its_own_file() {
    let mut p = Project::new(&[]);
    p.select("three");
    p.press(Action::ToggleDone);
    assert_eq!(p.read("notes/sub/b.md"), "# Tasks\n\n- [x] three\n");
    assert_eq!(p.read("notes/a.md"), A, "untouched");
    assert!(!p.app.dirty);
}

#[test]
fn a_new_item_goes_in_the_file_of_the_row_above_it() {
    let mut p = Project::new(&[]);
    p.select("three");
    p.press(Action::NewItem);
    p.type_text("four");
    p.press(Action::Confirm);
    assert_eq!(p.read("notes/sub/b.md"), "# Tasks\n\n- three\n- four\n");
    assert_eq!(p.read("notes/a.md"), A);
    assert_eq!(p.app.selected_item().unwrap().title, "four");
}

#[test]
fn undo_and_redo_change_the_right_file() {
    let mut p = Project::new(&[]);
    p.select("one");
    p.press(Action::ToggleDone);
    p.select("three");
    p.press(Action::DeleteItem);
    p.press(Action::Confirm);
    assert_eq!(p.read("notes/sub/b.md"), "# Tasks\n\n");

    p.press(Action::Undo);
    assert_eq!(p.read("notes/sub/b.md"), B);
    assert_eq!(p.app.selected_item().unwrap().title, "three");
    p.press(Action::Undo);
    assert_eq!(p.read("notes/a.md"), A);
    p.press(Action::Redo);
    assert!(p.read("notes/a.md").starts_with("- [x] one"));
    assert_eq!(p.read("notes/sub/b.md"), B, "only a.md was redone");
}

/// Select the `file` cell of the row with this title, and edit it.
fn edit_file(p: &mut Project, title: &str) {
    p.select(title);
    p.press(Action::MoveRight);
    p.press(Action::MoveRight);
    p.press(Action::Edit);
}

#[test]
fn editing_the_file_lists_the_files_to_move_it_to() {
    let mut p = Project::new(&[]);
    edit_file(&mut p, "one");
    let Mode::Picker(picker) = &p.app.mode else {
        panic!("no list")
    };
    let items = p.app.picker_items(&picker.kind);
    let labels: Vec<(&str, &str)> = items
        .iter()
        .map(|i| (i.mark.as_str(), i.label.as_str()))
        .collect();
    assert_eq!(
        labels,
        vec![
            ("•", "notes/a.md"),
            (" ", "notes/sub/b.md"),
            (" ", "New file…")
        ]
    );
    assert_eq!(picker.selected, 0, "its own file is selected");

    p.press(Action::MoveDown);
    p.press(Action::Confirm);
    assert_eq!(p.read("notes/a.md"), "- two\n");
    assert_eq!(
        p.read("notes/sub/b.md"),
        "# Tasks\n\n- three\n- one status:: todo\n",
        "below the last item"
    );
    let selected = p.app.selected_item().unwrap();
    assert_eq!(selected.title, "one", "still selected");
    assert_eq!(selected.file.as_deref(), Some("notes/sub/b.md"));
    assert!(p.message().contains("notes/sub/b.md"), "{}", p.message());

    p.press(Action::Undo);
    assert_eq!(p.read("notes/a.md"), A, "undo puts back both files");
    assert_eq!(p.read("notes/sub/b.md"), B);
}

#[test]
fn moving_to_another_file_keeps_the_items_section_if_it_has_one() {
    let mut p = Project::with_files(
        &[
            ("notes/a.md", "# Tasks\n\n- one\n"),
            ("notes/b.md", "# Tasks\n\n- two\n\n# Later\n\n- three\n"),
        ],
        &[],
    );
    edit_file(&mut p, "one");
    p.press(Action::MoveDown);
    p.press(Action::Confirm);
    assert_eq!(
        p.read("notes/b.md"),
        "# Tasks\n\n- two\n- one\n\n# Later\n\n- three\n"
    );
}

#[test]
fn an_item_can_be_moved_to_a_new_file() {
    let mut p = Project::new(&[]);
    edit_file(&mut p, "two");
    p.press(Action::LastRow);
    p.press(Action::Confirm);
    let Mode::Edit(bar) = &p.app.mode else {
        panic!("no bar")
    };
    assert_eq!(p.app.bar_prompt(bar), "New file: ");

    // It has to be a file the glob matches.
    p.type_text("other/c");
    let Mode::Edit(bar) = &p.app.mode else {
        panic!("no bar")
    };
    assert!(bar.error.is_some(), "other/ isn't in the glob");
    for _ in 0.."other/c".len() {
        p.press(Action::Input(InputEdit::Backspace));
    }
    p.type_text("notes/later/c");
    let Mode::Edit(bar) = &p.app.mode else {
        panic!("no bar")
    };
    assert_eq!(bar.error, None);
    assert_eq!(bar.hint.as_deref(), Some("→ notes/later/c.md"));
    p.press(Action::Confirm);

    assert_eq!(p.read("notes/later/c.md"), "- two\n");
    assert_eq!(p.read("notes/a.md"), "- one status:: todo\n");
    assert_eq!(p.titles(), vec!["one", "two", "three"]);
    assert_eq!(
        p.app.selected_item().unwrap().file.as_deref(),
        Some("notes/later/c.md")
    );
}

#[test]
fn a_new_file_that_exists_already_is_refused() {
    let mut p = Project::new(&[]);
    edit_file(&mut p, "two");
    p.press(Action::LastRow);
    p.press(Action::Confirm);
    p.type_text("notes/sub/b.md");
    p.press(Action::Confirm);
    let Mode::Edit(bar) = &p.app.mode else {
        panic!("the bar closed")
    };
    assert!(bar.error.is_some());
    assert_eq!(p.read("notes/a.md"), A);
}

#[test]
fn a_filter_on_the_file() {
    let mut p = Project::new(&[]);
    p.press(Action::Filter);
    p.type_text("file: notes/sub/b.md");
    p.press(Action::Confirm);
    assert_eq!(p.titles(), vec!["three"]);
}

// ---- saving ----------------------------------------------------------------

#[test]
fn edits_to_several_files_are_saved_together() {
    let mut p = Project::new(&["editor.autosave=false"]);
    p.select("one");
    p.press(Action::ToggleDone);
    p.select("three");
    p.press(Action::ToggleDone);
    assert!(p.app.dirty);
    assert_eq!(p.read("notes/a.md"), A, "not saved yet");

    p.press(Action::Quit);
    let Mode::Prompt(prompt) = &p.app.mode else {
        panic!("no question")
    };
    assert_eq!(
        p.app.prompt_text(&prompt.kind).message,
        "2 files have edits that aren't saved."
    );
    p.press(Action::Cancel);

    p.press(Action::Save);
    assert_eq!(p.message(), "Saved 2 files.");
    assert!(p.read("notes/a.md").starts_with("- [x] one"));
    assert_eq!(p.read("notes/sub/b.md"), "# Tasks\n\n- [x] three\n");
    assert!(!p.app.dirty);
}

#[test]
fn a_file_changed_on_disk_with_edits_asks_first() {
    let mut p = Project::new(&["editor.autosave=false"]);
    p.select("three");
    p.press(Action::ToggleDone);
    p.write("notes/sub/b.md", "# Tasks\n\n- three\n- added elsewhere\n");
    p.press(Action::Save);
    let Mode::Prompt(prompt) = &p.app.mode else {
        panic!("no question")
    };
    assert!(
        p.app
            .prompt_text(&prompt.kind)
            .message
            .starts_with("notes/sub/b.md changed on disk")
    );
    // Load the version on disk.
    p.press(Action::MoveDown);
    p.press(Action::Confirm);
    assert!(p.titles().contains(&"added elsewhere".to_string()));
    assert!(!p.app.dirty);
}

// ---- files changing on disk ------------------------------------------------

#[test]
fn a_file_changed_on_disk_is_reloaded_on_its_own() {
    let mut p = Project::new(&["editor.autosave=false"]);
    p.select("one");
    p.press(Action::ToggleDone);
    p.write("notes/sub/b.md", "- three\n- four\n");
    p.files_changed(&["notes/sub/b.md"]);
    assert_eq!(p.titles(), vec!["one", "two", "three", "four"]);
    assert_eq!(p.message(), "Reloaded notes/sub/b.md.");
    assert!(p.app.dirty, "the edit to a.md is kept");
    p.press(Action::Undo);
    assert!(
        !p.app.dirty,
        "undo still works for the file that didn't change"
    );
}

#[test]
fn new_files_are_found_and_removed_ones_dropped() {
    let mut p = Project::new(&[]);
    p.write("notes/c.md", "- five\n");
    p.files_changed(&["notes/c.md"]);
    assert_eq!(p.titles(), vec!["one", "two", "five", "three"]);
    assert_eq!(p.message(), "Found notes/c.md.");

    std::fs::remove_file(p.path("notes/a.md")).unwrap();
    p.files_changed(&["notes/a.md"]);
    assert_eq!(p.titles(), vec!["five", "three"]);
    assert_eq!(p.message(), "notes/a.md is gone.");

    // Files the glob doesn't match don't count.
    p.write("notes/c.txt", "- six\n");
    p.write("elsewhere.md", "- seven\n");
    p.files_changed(&["notes/c.txt", "elsewhere.md"]);
    assert_eq!(p.titles(), vec!["five", "three"]);
}

#[test]
fn a_removed_file_with_unsaved_edits_is_kept() {
    let mut p = Project::new(&["editor.autosave=false"]);
    p.select("one");
    p.press(Action::ToggleDone);
    std::fs::remove_file(p.path("notes/a.md")).unwrap();
    p.files_changed(&["notes/a.md"]);
    assert_eq!(p.titles(), vec!["one", "two", "three"]);
    assert!(p.app.dirty);
}

// ---- boards ----------------------------------------------------------------

#[test]
fn a_board_by_file_adds_cards_to_the_columns_file() {
    let mut p = Project::new(&[]);
    p.press(Action::NextView);
    let columns: Vec<Option<String>> = p.app.groups.iter().map(|g| g.value.clone()).collect();
    assert_eq!(
        columns,
        vec![
            Some("notes/a.md".to_string()),
            Some("notes/sub/b.md".to_string())
        ],
        "every item has a file, so there's no column without one"
    );
    p.press(Action::MoveRight);
    p.press(Action::NewItem);
    p.type_text("four");
    p.press(Action::Confirm);
    assert_eq!(p.read("notes/sub/b.md"), "# Tasks\n\n- three\n- four\n");

    // Move it back to the first column's file.
    p.press(Action::MoveCardLeft);
    assert_eq!(p.read("notes/sub/b.md"), B);
    assert_eq!(p.read("notes/a.md"), "- one status:: todo\n- two\n- four\n");
    assert_eq!(p.app.state().column, 0, "the selection goes with it");
    assert_eq!(p.app.selected_item().unwrap().title, "four");
}

#[test]
fn a_folder_moved_in_brings_its_files() {
    let mut p = Project::new(&[]);
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("c.md"), "- five\n").unwrap();
    std::fs::rename(outside.path(), p.path("notes/moved")).unwrap();
    // Only the folder may be reported.
    p.files_changed(&["notes/moved"]);
    assert_eq!(p.titles(), vec!["one", "two", "five", "three"]);
}

#[test]
fn moving_a_card_to_a_section_its_file_doesnt_have_adds_the_heading() {
    let mut p = Project::new(&[]);
    p.press(Action::NextView);
    p.press(Action::NextView);
    let columns: Vec<Option<String>> = p.app.groups.iter().map(|g| g.value.clone()).collect();
    assert_eq!(columns, vec![Some("Tasks".to_string()), None]);
    p.press(Action::MoveRight);
    assert_eq!(p.app.selected_item().unwrap().title, "one");
    p.press(Action::MoveCardLeft);
    let a = p.read("notes/a.md");
    assert!(a.contains("# Tasks"), "{a}");
    assert!(a.find("# Tasks") < a.find("- one"), "{a}");
    assert_eq!(p.read("notes/sub/b.md"), B, "untouched");
}

#[test]
fn in_a_database_of_one_section_a_moved_item_stays_in_it() {
    let mut p = Project::with_files(
        &[
            ("notes/a.md", "# Tasks\n\n- one\n"),
            ("notes/b.md", "- not a task\n"),
        ],
        &["databases.notes.source={glob: \"notes/**/*.md\", section: Tasks}"],
    );
    assert_eq!(p.titles(), vec!["one"]);
    edit_file(&mut p, "one");
    p.press(Action::MoveDown);
    p.press(Action::Confirm);
    assert_eq!(
        p.read("notes/b.md"),
        "- not a task\n\n# Tasks\n\n- one\n",
        "under a new Tasks heading"
    );
    assert_eq!(p.titles(), vec!["one"]);
}

#[test]
fn a_new_file_is_made_when_its_saved() {
    let mut p = Project::new(&["editor.autosave=false"]);
    edit_file(&mut p, "two");
    p.press(Action::LastRow);
    p.press(Action::Confirm);
    p.type_text("notes/later/c");
    p.press(Action::Confirm);
    assert!(!p.path("notes/later").exists(), "not yet");
    assert!(p.app.dirty);
    p.press(Action::Save);
    assert_eq!(p.read("notes/later/c.md"), "- two\n");
    assert!(!p.app.dirty);
}
