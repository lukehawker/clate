//! Editing tests: each one works on its own copy of a project in a
//! temporary folder, and checks what's written to the file.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use clate::app::{Action, App, EditTarget, InputEdit, Mode, PickerKind, PromptKind};
use clate_core::config::LoadOptions;
use jiff::civil::{Date, date};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const TODAY: Date = date(2026, 11, 28);

const MARKDOWN: &str = "\
# Tasks

## Work

- [ ] Write report status:: todo priority:: high due:: 2026-12-01
- [x] Send invoice status:: done priority:: low cost:: 12.50
- Plan trip status:: doing tags:: home owner:: sam
  - Book hotel

## Home

- Fix tap status:: todo
";

const CONFIG: &str = "\
databases:
  tasks:
    source: todo.md
    fields:
      status: { type: select, options: [todo, doing, done], default: todo }
      priority: { type: select, strict: true, options: [low, medium, high] }
      due: { type: date }
      cost: { type: number }
      tags: { type: multi, options: [home, work] }
      owner: { type: text }
    views:
      - { name: All, columns: [title, done, status, priority, due, cost, tags, owner, section] }
      - { name: Open, filter: { done: false, status: { not: done } } }
      - { name: Board, type: board, group_by: status }
";

struct Project {
    dir: tempfile::TempDir,
    app: App,
}

impl Project {
    fn new() -> Project {
        Project::with(&[])
    }

    /// With `--set` arguments.
    fn with(sets: &[&str]) -> Project {
        Project::from(MARKDOWN, CONFIG, sets)
    }

    fn from(markdown: &str, config: &str, sets: &[&str]) -> Project {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("todo.md"), markdown).unwrap();
        std::fs::write(dir.path().join("clate.yaml"), config).unwrap();
        let options = LoadOptions {
            markdown: Some(PathBuf::from("todo.md")),
            cwd: dir.path().to_path_buf(),
            sets: sets.iter().map(|s| (*s).to_string()).collect(),
            ..LoadOptions::default()
        };
        let app = App::open(options, None, Some(Path::new("todo.md")), None, TODAY).unwrap();
        Project { dir, app }
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("todo.md")
    }

    /// The file as it is on disk.
    fn file(&self) -> String {
        std::fs::read_to_string(self.path()).unwrap()
    }

    /// Change the file from outside the app. With `notify`, tell the app,
    /// as the watcher would.
    fn change_on_disk(&mut self, text: &str, notify: bool) {
        std::fs::write(self.path(), text).unwrap();
        if notify {
            let path = self.path();
            self.app.update(Action::FilesChanged(vec![path]));
        }
    }

    fn press(&mut self, action: Action) {
        self.app.update(action);
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.app.update(Action::Input(InputEdit::Char(c)));
        }
    }

    /// Delete the edit bar's text.
    fn clear(&mut self) {
        self.press(Action::Input(InputEdit::End));
        for _ in 0..80 {
            self.press(Action::Input(InputEdit::Backspace));
        }
    }

    /// Select the row with this title.
    fn select(&mut self, title: &str) {
        self.press(Action::FirstRow);
        for _ in 0..self.app.rows.len() {
            if self.selected() == title {
                return;
            }
            self.press(Action::MoveDown);
        }
        panic!("no row {title}");
    }

    /// Select the column of this field.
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

    /// Select a cell and press `edit`.
    fn edit(&mut self, title: &str, field: &str) {
        self.select(title);
        self.column(field);
        self.press(Action::Edit);
    }

    fn selected(&self) -> String {
        self.app
            .selected_item()
            .map_or_else(String::new, |i| i.title.clone())
    }

    fn message(&self) -> String {
        self.app
            .message
            .as_ref()
            .map_or_else(String::new, |m| m.text.clone())
    }

    fn bar(&self) -> &clate::app::EditBar {
        match &self.app.mode {
            Mode::Edit(bar) => bar,
            other => panic!("not editing: {other:?}"),
        }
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

    /// Move down a list to the line with this label, then press `action`.
    fn pick(&mut self, label: &str, action: Action) {
        let labels = self.picker_labels();
        let index = labels
            .iter()
            .position(|l| l.ends_with(label))
            .unwrap_or_else(|| panic!("no {label} in {labels:?}"));
        self.press(Action::FirstRow);
        for _ in 0..index {
            self.press(Action::MoveDown);
        }
        self.press(action);
    }
}

/// The file with one line replaced.
fn with_line(from: &str, to: &str) -> String {
    assert!(MARKDOWN.contains(from), "{from}");
    MARKDOWN.replacen(from, to, 1)
}

// ---- text, numbers and dates ---------------------------------------------

#[test]
fn editing_a_text_field_saves_the_file() {
    let mut p = Project::new();
    p.edit("Plan trip", "owner");
    assert_eq!(p.bar().input.text(), "sam");
    assert_eq!(p.app.bar_prompt(p.bar()), "owner: ");
    p.clear();
    p.type_text("alex");
    p.press(Action::Confirm);
    assert_eq!(p.app.mode, Mode::Normal);
    assert_eq!(p.file(), with_line("owner:: sam", "owner:: alex"));
    assert!(!p.app.dirty);
    assert_eq!(p.selected(), "Plan trip");
}

#[test]
fn editing_the_title_keeps_the_rest_of_the_line() {
    let mut p = Project::new();
    p.edit("Write report", "title");
    assert_eq!(p.bar().input.text(), "Write report");
    p.type_text(" today");
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        with_line("Write report status", "Write report today status")
    );
    assert_eq!(p.selected(), "Write report today", "still selected");
}

#[test]
fn cancelling_an_edit_changes_nothing() {
    let mut p = Project::new();
    p.edit("Plan trip", "owner");
    p.type_text("xyz");
    p.press(Action::Cancel);
    assert_eq!(p.app.mode, Mode::Normal);
    assert_eq!(p.file(), MARKDOWN);
}

#[test]
fn numbers_are_checked_as_they_are_typed() {
    let mut p = Project::new();
    p.edit("Send invoice", "cost");
    assert_eq!(p.bar().input.text(), "12.50");
    p.type_text("x");
    assert_eq!(
        p.bar().error.as_ref().unwrap().message,
        "`12.50x` isn't a number"
    );
    p.press(Action::Confirm);
    assert!(matches!(p.app.mode, Mode::Edit(_)), "can't be confirmed");
    assert_eq!(p.file(), MARKDOWN);
    p.clear();
    p.type_text("13");
    assert_eq!(p.bar().error, None);
    p.press(Action::Confirm);
    assert_eq!(p.file(), with_line("cost:: 12.50", "cost:: 13"));
}

#[test]
fn dates_can_be_typed_relative_to_today() {
    let mut p = Project::new();
    p.edit("Write report", "due");
    p.clear();
    p.type_text("+1w");
    assert_eq!(p.bar().hint.as_deref(), Some("→ 2026-12-05"));
    p.press(Action::Confirm);
    assert_eq!(p.file(), with_line("due:: 2026-12-01", "due:: 2026-12-05"));

    p.edit("Write report", "due");
    p.clear();
    p.type_text("next week");
    assert_eq!(
        p.bar().error.as_ref().unwrap().message,
        "`next week` isn't a date"
    );
}

#[test]
fn an_empty_value_removes_the_attribute() {
    let mut p = Project::new();
    p.edit("Write report", "due");
    p.clear();
    assert_eq!(p.bar().hint.as_deref(), Some("Empty removes due."));
    p.press(Action::Confirm);
    assert_eq!(p.file(), with_line(" due:: 2026-12-01", ""));
}

#[test]
fn setting_a_field_the_item_doesnt_have_adds_it() {
    let mut p = Project::new();
    p.edit("Fix tap", "cost");
    assert_eq!(p.bar().input.text(), "");
    p.type_text("40");
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        with_line("Fix tap status:: todo", "Fix tap status:: todo cost:: 40")
    );
}

#[test]
fn edits_that_would_read_back_differently_are_refused() {
    let mut p = Project::new();
    p.edit("Write report", "title");
    p.type_text(" note:: x");
    p.press(Action::Confirm);
    let error = &p.bar().error.as_ref().unwrap().message;
    assert!(error.contains("can't be written"), "{error}");
    assert_eq!(p.file(), MARKDOWN);
}

#[test]
fn keys_type_in_the_edit_bar() {
    let mut p = Project::new();
    p.edit("Plan trip", "owner");
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    assert_eq!(
        p.app.action_for_key(&key(KeyCode::Char('q'))),
        Some(Action::Input(InputEdit::Char('q')))
    );
    assert_eq!(
        p.app.action_for_key(&key(KeyCode::Char(' '))),
        Some(Action::Input(InputEdit::Char(' ')))
    );
    assert_eq!(
        p.app.action_for_key(&key(KeyCode::Enter)),
        Some(Action::Confirm)
    );
    assert_eq!(
        p.app.action_for_key(&key(KeyCode::Esc)),
        Some(Action::Cancel)
    );
}

// ---- lists of values -----------------------------------------------------

#[test]
fn select_fields_are_chosen_from_a_list() {
    let mut p = Project::new();
    p.edit("Fix tap", "status");
    assert_eq!(
        p.picker_labels(),
        vec!["• todo", "doing", "done", "(none)", "Other…"]
    );
    p.pick("doing", Action::Confirm);
    assert_eq!(p.app.mode, Mode::Normal);
    assert_eq!(
        p.file(),
        with_line("Fix tap status:: todo", "Fix tap status:: doing")
    );
}

#[test]
fn strict_select_fields_only_offer_their_options() {
    let mut p = Project::new();
    p.edit("Fix tap", "priority");
    assert_eq!(p.picker_labels(), vec!["low", "medium", "high", "• (none)"]);
    p.pick("medium", Action::Confirm);
    assert_eq!(
        p.file(),
        with_line(
            "Fix tap status:: todo",
            "Fix tap status:: todo priority:: medium"
        )
    );
    p.edit("Fix tap", "priority");
    p.pick("(none)", Action::Confirm);
    assert_eq!(p.file(), MARKDOWN);
}

#[test]
fn other_values_can_be_typed_for_fields_that_arent_strict() {
    let mut p = Project::new();
    p.edit("Fix tap", "status");
    p.pick("Other…", Action::Confirm);
    assert_eq!(p.bar().input.text(), "todo");
    p.clear();
    p.type_text("blocked");
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        with_line("Fix tap status:: todo", "Fix tap status:: blocked")
    );
    // Values in the file are offered next time.
    p.edit("Fix tap", "status");
    assert_eq!(
        p.picker_labels(),
        vec!["todo", "doing", "done", "• blocked", "(none)", "Other…"]
    );
}

#[test]
fn multi_fields_turn_values_on_and_off_then_save() {
    let mut p = Project::new();
    p.edit("Plan trip", "tags");
    assert_eq!(p.picker_labels(), vec!["[x] home", "[ ] work", "Other…"]);
    p.pick("work", Action::ToggleDone);
    assert_eq!(p.picker_labels(), vec!["[x] home", "[x] work", "Other…"]);
    assert_eq!(p.file(), MARKDOWN, "nothing is saved until confirming");
    p.press(Action::Confirm);
    assert_eq!(p.file(), with_line("tags:: home", "tags:: home, work"));

    p.edit("Plan trip", "tags");
    p.pick("home", Action::ToggleDone);
    p.pick("Other…", Action::Confirm);
    assert_eq!(p.app.bar_prompt(p.bar()), "tags, another value: ");
    p.type_text("gar,den");
    assert!(
        p.bar().error.is_some(),
        "a value can't contain the separator"
    );
    p.clear();
    p.type_text("garden");
    p.press(Action::Confirm);
    assert_eq!(
        p.picker_labels(),
        vec!["[ ] home", "[x] work", "[x] garden", "Other…"],
        "back in the list, with the new value on"
    );
    p.press(Action::Confirm);
    assert_eq!(p.file(), with_line("tags:: home", "tags:: work, garden"));
}

// ---- sections ------------------------------------------------------------

/// The lines of the open list, as they're shown: mark and label.
fn list(p: &Project) -> Vec<String> {
    let Mode::Picker(picker) = &p.app.mode else {
        panic!("no list: {:?}", p.app.mode)
    };
    p.app
        .picker_items(&picker.kind)
        .into_iter()
        .map(|i| format!("{} {}", i.mark, i.label))
        .collect()
}

#[test]
fn the_section_is_chosen_from_the_headings() {
    let mut p = Project::new();
    p.edit("Fix tap", "section");
    assert_eq!(
        list(&p),
        vec!["  Tasks", "    Work", "•   Home", "  New section…"],
        "indented by level, with the item's own heading marked"
    );
    p.pick("Work", Action::Confirm);
    assert_eq!(p.app.mode, Mode::Normal);
    assert_eq!(
        p.file(),
        MARKDOWN
            .replacen("\n- Fix tap status:: todo\n", "", 1)
            .replacen(
                "  - Book hotel\n",
                "  - Book hotel\n- Fix tap status:: todo\n",
                1
            ),
        "below the last item under Work, without a blank line left at the end"
    );
    assert_eq!(p.selected(), "Fix tap", "still selected");

    p.press(Action::Undo);
    assert_eq!(p.message(), "Undid: move “Fix tap” to Work.");
    assert_eq!(p.file(), MARKDOWN);
}

#[test]
fn an_item_can_go_in_a_new_section_at_the_end() {
    let mut p = Project::new();
    p.edit("Send invoice", "section");
    p.pick("New section…", Action::Confirm);
    assert_eq!(p.app.bar_prompt(p.bar()), "New section: ");
    p.press(Action::Confirm);
    assert!(p.bar().error.is_some(), "it needs a name");
    p.type_text("Later ##");
    p.press(Action::Confirm);
    assert!(
        p.bar()
            .error
            .as_ref()
            .unwrap()
            .message
            .contains("can't be written"),
        "a closing `#` would be dropped"
    );
    p.clear();
    p.type_text("Later");
    p.press(Action::Confirm);
    assert_eq!(p.app.mode, Mode::Normal);
    assert_eq!(
        p.file(),
        format!(
            "{}\n## Later\n\n- [x] Send invoice status:: done priority:: low cost:: 12.50\n",
            MARKDOWN.replacen(
                "- [x] Send invoice status:: done priority:: low cost:: 12.50\n",
                "",
                1
            )
        ),
        "a heading at the level of the item's own"
    );
    assert_eq!(p.selected(), "Send invoice");
}

#[test]
fn moving_an_item_out_of_a_databases_section_hides_it() {
    let config = CONFIG.replace(
        "source: todo.md",
        "source: { file: todo.md, section: Work }",
    );
    let mut p = Project::from(MARKDOWN, &config, &[]);
    p.edit("Plan trip", "section");
    p.pick("Home", Action::Confirm);
    assert_eq!(
        p.message(),
        "Moved “Plan trip” to Home, which isn't part of this database, so it's hidden."
    );
    assert!(p.file().ends_with("- Fix tap status:: todo\n- Plan trip status:: doing tags:: home owner:: sam\n  - Book hotel\n"));
}

// ---- done ----------------------------------------------------------------

#[test]
fn toggling_done_writes_the_checkbox() {
    let mut p = Project::new();
    p.select("Write report");
    p.press(Action::ToggleDone);
    assert_eq!(
        p.file(),
        with_line("- [ ] Write report", "- [x] Write report")
    );
    // An item without a checkbox gets one.
    p.select("Plan trip");
    p.press(Action::ToggleDone);
    let expected = with_line("- [ ] Write report", "- [x] Write report").replacen(
        "- Plan trip",
        "- [x] Plan trip",
        1,
    );
    assert_eq!(p.file(), expected);
    // Editing the done column toggles it too.
    p.edit("Plan trip", "done");
    let expected = expected.replacen("- [x] Plan trip", "- [ ] Plan trip", 1);
    assert_eq!(p.file(), expected);
}

const WHEN_DONE: &str = "\
databases:
  db:
    source: todo.md
    when_done: { status: done, completed: today }
    when_undone: { status: todo, completed: \"\" }
";

#[test]
fn ticking_sets_the_fields_when_done_asks_for() {
    let mut p = Project::from("- [ ] a status:: doing\n- b\n", WHEN_DONE, &[]);
    p.select("a");
    p.press(Action::ToggleDone);
    assert_eq!(
        p.file(),
        "- [x] a status:: done completed:: 2026-11-28\n- b\n"
    );
    assert_eq!(
        p.message(),
        "“a” is done: status done, completed 2026-11-28."
    );

    p.press(Action::ToggleDone);
    assert_eq!(p.file(), "- [ ] a status:: todo\n- b\n");
    assert_eq!(p.message(), "“a” isn't done: status todo, no completed.");

    // An item without a checkbox or the fields gets them.
    p.select("b");
    p.press(Action::ToggleDone);
    assert_eq!(
        p.file(),
        "- [ ] a status:: todo\n- [x] b status:: done completed:: 2026-11-28\n"
    );
}

#[test]
fn one_undo_puts_back_the_tick_and_the_fields() {
    let text = "- [ ] a status:: doing\n";
    let mut p = Project::from(text, WHEN_DONE, &[]);
    p.press(Action::ToggleDone);
    assert_ne!(p.file(), text);
    p.press(Action::Undo);
    assert_eq!(p.file(), text);
}

#[test]
fn moving_a_card_to_done_sets_the_fields_too() {
    let config =
        format!("{WHEN_DONE}    views: [{{ name: Board, type: board, group_by: done }}]\n");
    // A column for each value there is: not done, then done.
    let mut p = Project::from("- [ ] a status:: doing\n- [x] b\n", &config, &[]);
    p.press(Action::MoveCardRight);
    assert_eq!(
        p.file(),
        "- [x] a status:: done completed:: 2026-11-28\n- [x] b\n"
    );
}

#[test]
fn when_undone_left_out_leaves_the_fields() {
    let config = "databases:\n  db:\n    source: todo.md\n    when_done: { status: done }\n";
    let mut p = Project::from("- [x] a status:: done\n", config, &[]);
    p.press(Action::ToggleDone);
    assert_eq!(p.file(), "- [ ] a status:: done\n");
    assert_eq!(p.message(), "“a” isn't done.");
}

#[test]
fn an_edited_item_that_no_longer_matches_the_filter_is_hidden() {
    let mut p = Project::new();
    p.press(Action::NextView);
    assert_eq!(p.app.current_view().unwrap().name(), "Open");
    p.select("Write report");
    p.press(Action::ToggleDone);
    assert!(
        p.message().contains("doesn't match the filter"),
        "{}",
        p.message()
    );
    assert!(
        !p.app
            .rows
            .iter()
            .any(|&r| p.app.items()[r].title == "Write report")
    );
    assert_eq!(p.selected(), "Plan trip", "the next row is selected");
}

// ---- archive ---------------------------------------------------------------

const ARCHIVE: &str = "\
databases:
  db:
    source: todo.md
    when_done: { status: done }
    when_undone: { status: todo }
    archive: Archive
";

const SECTIONS: &str = "\
# Todo

## Website

- [ ] Write FAQ status:: todo
- [ ] Fix form status:: todo

## Admin

- [ ] Pay invoice status:: todo
";

#[test]
fn ticking_moves_an_item_to_the_archive_and_unticking_moves_it_back() {
    let mut p = Project::from(SECTIONS, ARCHIVE, &[]);
    p.select("Write FAQ");
    p.press(Action::ToggleDone);
    assert_eq!(
        p.file(),
        "\
# Todo

## Website

- [ ] Fix form status:: todo

## Admin

- [ ] Pay invoice status:: todo

## Archive

### Website

- [x] Write FAQ status:: done
"
    );
    assert_eq!(
        p.message(),
        "“Write FAQ” is done, and moved to Archive: status done."
    );
    assert_eq!(p.selected(), "Fix form", "the selection stays where it was");

    p.select("Write FAQ");
    p.press(Action::ToggleDone);
    assert_eq!(
        p.file(),
        SECTIONS.replace(
            "- [ ] Write FAQ status:: todo\n- [ ] Fix form status:: todo",
            "- [ ] Fix form status:: todo\n- [ ] Write FAQ status:: todo"
        ),
        "it goes back below the items under its heading"
    );
    assert_eq!(
        p.message(),
        "“Write FAQ” isn't done, and moved back to Website: status todo."
    );
}

#[test]
fn one_undo_puts_back_the_tick_and_the_move() {
    let mut p = Project::from(SECTIONS, ARCHIVE, &[]);
    p.press(Action::ToggleDone);
    assert_ne!(p.file(), SECTIONS);
    p.press(Action::Undo);
    assert_eq!(p.file(), SECTIONS);
}

#[test]
fn without_an_archive_ticked_items_stay_put() {
    let config = ARCHIVE.replace("    archive: Archive\n", "");
    let mut p = Project::from(SECTIONS, &config, &[]);
    p.press(Action::ToggleDone);
    assert_eq!(
        p.file(),
        SECTIONS.replace(
            "- [ ] Write FAQ status:: todo",
            "- [x] Write FAQ status:: done"
        )
    );
    assert_eq!(p.message(), "“Write FAQ” is done: status done.");
}

#[test]
fn new_items_dont_go_in_the_archive() {
    let config = format!(
        "{ARCHIVE}    new_items: {{ without_selection: bottom }}\n    views: [{{ name: Open, filter: {{ done: false }} }}]\n"
    );
    let mut p = Project::from("# Todo\n\n## Archive\n\n- [x] a\n", &config, &[]);
    assert!(p.app.rows.is_empty());
    p.press(Action::NewItem);
    p.type_text("b");
    p.press(Action::Confirm);
    assert_eq!(p.file(), "# Todo\n\n- [ ] b\n\n## Archive\n\n- [x] a\n");
}

// ---- types -----------------------------------------------------------------

const TYPED: &str = "\
types:
  task:
    fields:
      status: { type: select, options: [todo, doing, done], default: todo }
      due: { type: date, default: +7d }
  meeting:
    fields:
      date: { type: date, default: today }
databases:
  db:
    source: todo.md
";

#[test]
fn setting_an_items_type_adds_its_defaults() {
    let mut p = Project::from("- a type:: note status:: doing\n- b\n", TYPED, &[]);
    p.edit("a", "type");
    assert_eq!(
        p.picker_labels()[..3],
        ["task", "meeting", "• note"],
        "the types are offered, then other values"
    );
    p.pick("task", Action::Confirm);
    assert_eq!(
        p.file(),
        "- a type:: task status:: doing due:: 2026-12-05\n- b\n",
        "a field it has already is kept"
    );
    assert_eq!(p.message(), "“a” is a task now: due 2026-12-05.");

    // Another type adds its own, and keeps the rest.
    p.edit("a", "type");
    p.pick("meeting", Action::Confirm);
    assert_eq!(
        p.file(),
        "- a type:: meeting status:: doing due:: 2026-12-05 date:: 2026-11-28\n- b\n"
    );

    // It's one edit.
    p.press(Action::Undo);
    assert_eq!(
        p.file(),
        "- a type:: task status:: doing due:: 2026-12-05\n- b\n"
    );
}

#[test]
fn new_items_of_a_type_get_its_defaults() {
    let config = format!("{TYPED}    views: [{{ name: Tasks, filter: {{ type: task }} }}]\n");
    let mut p = Project::from("- a type:: task status:: doing\n", &config, &[]);
    p.press(Action::NewItem);
    p.type_text("b");
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        "- a type:: task status:: doing\n- b type:: task status:: todo due:: 2026-12-05\n"
    );

    // Without a type, an item gets none of a type's defaults.
    let mut p = Project::from("- a type:: task\n", TYPED, &[]);
    p.press(Action::NewItem);
    p.type_text("b");
    p.press(Action::Confirm);
    assert_eq!(p.file(), "- a type:: task\n- b\n");
}

/// The value of `key` on the line of the item with this title, in `text`.
fn value_on_line(text: &str, title: &str, key: &str) -> String {
    let line = text
        .lines()
        .find(|l| l.starts_with(&format!("- {title} ")))
        .unwrap_or_else(|| panic!("no {title} in {text}"));
    let rest = line
        .split(&format!("{key}:: "))
        .nth(1)
        .unwrap_or_else(|| panic!("no {key} in {line}"));
    rest.split(' ').next().unwrap().to_string()
}

fn is_new_id(id: &str) -> bool {
    id.len() == 6
        && id
            .chars()
            .all(|c| "23456789abcdefghjkmnpqrstuvwxyz".contains(c))
}

#[test]
fn a_type_with_an_id_gives_the_item_a_new_one() {
    let config = "\
types:
  task:
    fields:
      id: { type: id }
      status: { type: select, options: [todo, done], default: todo }
databases:
  db:
    source: todo.md
";
    let mut p = Project::from("- a\n- b type:: task id:: k3x9mp\n", config, &[]);
    p.edit("a", "type");
    p.pick("task", Action::Confirm);
    let file = p.file();
    let id = value_on_line(&file, "a", "id");
    assert!(is_new_id(&id) && id != "k3x9mp", "{file}");
    assert_eq!(
        file,
        format!("- a type:: task id:: {id} status:: todo\n- b type:: task id:: k3x9mp\n")
    );

    // It's written once: changing the type again keeps it.
    p.edit("a", "type");
    p.pick("(none)", Action::Confirm);
    p.edit("a", "type");
    p.pick("task", Action::Confirm);
    assert_eq!(value_on_line(&p.file(), "a", "id"), id);
}

#[test]
fn new_items_get_an_id_when_the_database_has_an_id_field() {
    let config =
        "databases:\n  db:\n    source: todo.md\n    fields: { id: { type: id }, status: {} }\n";
    let mut p = Project::from("- a id:: k3x9mp status:: todo\n", config, &[]);
    p.press(Action::NewItem);
    p.type_text("b");
    p.press(Action::Confirm);
    let file = p.file();
    let id = value_on_line(&file, "b", "id");
    assert!(is_new_id(&id) && id != "k3x9mp", "{file}");
    assert_eq!(
        file,
        format!("- a id:: k3x9mp status:: todo\n- b id:: {id}\n")
    );
}

// ---- suggestions -----------------------------------------------------------

const PRIORITIES: &str = "- a p:: Med notes:: one\n- b p:: Low notes:: two\n- c p:: med\n- d\n";
const NO_FIELDS: &str = "databases:\n  db:\n    source: todo.md\n";

fn suggestions(p: &Project) -> Vec<String> {
    p.bar().suggestions.clone()
}

#[test]
fn the_edit_bar_suggests_values_already_used() {
    let mut p = Project::from(PRIORITIES, NO_FIELDS, &[]);
    p.edit("d", "p");
    assert_eq!(
        suggestions(&p),
        vec!["Med", "Low"],
        "once each whatever their case, the most used first"
    );
    p.type_text("l");
    assert_eq!(suggestions(&p), vec!["Low"]);
    p.type_text("ow");
    assert!(suggestions(&p).is_empty(), "not the value already typed");
}

#[test]
fn complete_fills_in_a_suggestion_and_again_the_next() {
    let mut p = Project::from(PRIORITIES, NO_FIELDS, &[]);
    p.edit("d", "p");
    p.press(Action::Complete);
    assert_eq!(p.bar().input.text(), "Med");
    p.press(Action::Complete);
    assert_eq!(p.bar().input.text(), "Low");
    p.press(Action::Complete);
    assert_eq!(p.bar().input.text(), "Med", "round again");
    p.press(Action::Complete);
    p.press(Action::Confirm);
    assert!(p.file().contains("- d p:: Low\n"), "{}", p.file());
}

#[test]
fn typing_after_completing_starts_again() {
    let mut p = Project::from(PRIORITIES, NO_FIELDS, &[]);
    p.edit("d", "p");
    p.type_text("m");
    p.press(Action::Complete);
    assert_eq!(p.bar().input.text(), "Med");
    p.press(Action::Input(InputEdit::Backspace));
    assert_eq!(suggestions(&p), vec!["Med"], "suggested from `Me`");
}

#[test]
fn a_new_value_is_just_typed() {
    let mut p = Project::from(PRIORITIES, NO_FIELDS, &[]);
    p.edit("d", "p");
    p.type_text("High");
    p.press(Action::Confirm);
    assert!(p.file().contains("- d p:: High\n"), "{}", p.file());
}

#[test]
fn fields_whose_values_dont_repeat_suggest_nothing() {
    let mut p = Project::from(PRIORITIES, NO_FIELDS, &[]);
    p.edit("c", "notes");
    assert!(suggestions(&p).is_empty(), "notes are all different");
    p.press(Action::Cancel);
    p.edit("c", "title");
    assert!(suggestions(&p).is_empty(), "titles aren't suggested");
}

// ---- adding --------------------------------------------------------------

#[test]
fn new_items_go_below_the_selected_one_with_defaults() {
    let mut p = Project::new();
    p.select("Send invoice");
    p.press(Action::NewItem);
    assert_eq!(p.bar().target, EditTarget::NewItem);
    p.type_text("Call bank");
    p.press(Action::Confirm);
    assert_eq!(p.app.mode, Mode::Normal);
    assert_eq!(
        p.file(),
        with_line(
            "cost:: 12.50\n",
            "cost:: 12.50\n- [ ] Call bank status:: todo\n"
        ),
        "with a checkbox like the item above, and the default status"
    );
    assert_eq!(p.selected(), "Call bank");
}

#[test]
fn new_items_can_always_get_a_checkbox() {
    let mut p = Project::with(&["databases.tasks.new_items.checkbox=always"]);
    p.select("Fix tap");
    p.press(Action::NewItem);
    p.type_text("Paint fence");
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        format!("{MARKDOWN}- [ ] Paint fence status:: todo\n"),
        "a checkbox, although the item above has none"
    );
}

#[test]
fn new_items_can_never_get_a_checkbox() {
    let mut p = Project::with(&["databases.tasks.new_items.checkbox=never"]);
    p.select("Send invoice");
    p.press(Action::NewItem);
    p.type_text("Call bank");
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        with_line(
            "cost:: 12.50\n",
            "cost:: 12.50\n- Call bank status:: todo\n"
        ),
        "no checkbox, although the item above has one"
    );
}

#[test]
fn new_items_get_the_values_the_view_filters_for() {
    let mut p = Project::new();
    p.press(Action::Filter);
    p.type_text("priority: medium");
    p.press(Action::Confirm);
    assert!(p.app.rows.is_empty());
    p.press(Action::NewItem);
    p.type_text("Late one");
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        with_line(
            "## Work\n\n",
            "## Work\n\n- Late one status:: todo priority:: medium\n"
        ),
        "no row to go after, so it goes above the first item, and with nothing above it, no checkbox"
    );
    assert_eq!(
        p.selected(),
        "Late one",
        "it matches the filter, so it's shown"
    );
}

#[test]
fn new_items_without_a_selection_can_go_at_the_bottom() {
    let mut p = Project::with(&["databases.tasks.new_items.without_selection=bottom"]);
    p.press(Action::Filter);
    p.type_text("priority: medium");
    p.press(Action::Confirm);
    p.press(Action::NewItem);
    p.type_text("Late one");
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        format!("{MARKDOWN}- Late one status:: todo priority:: medium\n"),
        "after the last item, like it"
    );
}

#[test]
fn a_new_item_needs_a_title() {
    let mut p = Project::new();
    p.press(Action::NewItem);
    p.press(Action::Confirm);
    assert!(p.bar().error.is_some());
    p.press(Action::Cancel);
    assert_eq!(p.app.mode, Mode::Normal);
    assert_eq!(p.file(), MARKDOWN);
}

#[test]
fn adding_a_field_the_item_doesnt_have() {
    let mut p = Project::new();
    p.select("Fix tap");
    p.press(Action::AddField);
    assert_eq!(
        p.picker_labels(),
        vec!["priority", "due", "cost", "tags", "owner", "New field…"]
    );
    p.pick("due", Action::Confirm);
    assert_eq!(p.app.bar_prompt(p.bar()), "due: ");
    p.type_text("tomorrow");
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        with_line(
            "Fix tap status:: todo",
            "Fix tap status:: todo due:: 2026-11-29"
        )
    );
}

#[test]
fn adding_a_new_field() {
    let mut p = Project::new();
    p.select("Fix tap");
    p.press(Action::AddField);
    p.pick("New field…", Action::Confirm);
    p.type_text("title");
    assert!(p.bar().error.as_ref().unwrap().message.contains("built-in"));
    p.clear();
    p.type_text("any");
    assert!(p.bar().error.is_some());
    p.clear();
    p.type_text("2x");
    assert!(p.bar().error.is_some());
    p.clear();
    p.type_text("room");
    p.press(Action::Confirm);
    assert_eq!(p.app.bar_prompt(p.bar()), "room: ");
    p.type_text("kitchen");
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        with_line(
            "Fix tap status:: todo",
            "Fix tap status:: todo room:: kitchen"
        )
    );
}

// ---- deleting ------------------------------------------------------------

#[test]
fn deleting_asks_first() {
    let mut p = Project::new();
    p.select("Send invoice");
    p.press(Action::DeleteItem);
    let Mode::Prompt(prompt) = &p.app.mode else {
        panic!("no prompt")
    };
    assert!(matches!(prompt.kind, PromptKind::Delete { .. }));
    let text = p.app.prompt_text(&prompt.kind);
    assert_eq!(text.message, "Delete “Send invoice”?");
    assert_eq!(text.answers, vec!["Delete", "Cancel"]);
    p.press(Action::MoveDown);
    p.press(Action::Confirm);
    assert_eq!(p.file(), MARKDOWN, "cancelled");

    p.press(Action::DeleteItem);
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        with_line(
            "- [x] Send invoice status:: done priority:: low cost:: 12.50\n",
            ""
        )
    );
    assert_eq!(p.message(), "Deleted “Send invoice”. Press u to undo.");
    assert_eq!(p.selected(), "Plan trip");
}

#[test]
fn deleting_an_item_deletes_its_sub_items_and_says_so() {
    let mut p = Project::new();
    p.select("Plan trip");
    p.press(Action::DeleteItem);
    let Mode::Prompt(prompt) = &p.app.mode else {
        panic!("no prompt")
    };
    assert_eq!(
        p.app.prompt_text(&prompt.kind).message,
        "Delete “Plan trip”? The line under it goes too."
    );
    p.press(Action::Confirm);
    assert_eq!(
        p.file(),
        with_line(
            "- Plan trip status:: doing tags:: home owner:: sam\n  - Book hotel\n",
            ""
        )
    );
}

#[test]
fn deleting_without_asking() {
    let mut p = Project::with(&["editor.confirm_delete=false"]);
    p.select("Fix tap");
    p.press(Action::DeleteItem);
    assert_eq!(p.app.mode, Mode::Normal);
    assert_eq!(p.file(), with_line("- Fix tap status:: todo\n", ""));
}

// ---- undo and redo -------------------------------------------------------

#[test]
fn undo_and_redo() {
    let mut p = Project::new();
    p.select("Write report");
    p.press(Action::ToggleDone);
    p.edit("Fix tap", "status");
    p.pick("done", Action::Confirm);
    p.select("Send invoice");
    p.press(Action::DeleteItem);
    p.press(Action::Confirm);
    let edited = p.file();

    p.press(Action::Undo);
    assert_eq!(p.message(), "Undid: delete “Send invoice”.");
    assert_eq!(
        p.selected(),
        "Send invoice",
        "the deleted item is back and selected"
    );
    p.press(Action::Undo);
    p.press(Action::Undo);
    assert_eq!(p.file(), MARKDOWN, "undone and saved");
    p.press(Action::Undo);
    assert_eq!(p.message(), "There's nothing to undo.");

    p.press(Action::Redo);
    p.press(Action::Redo);
    p.press(Action::Redo);
    assert_eq!(p.file(), edited);
    p.press(Action::Redo);
    assert_eq!(p.message(), "There's nothing to redo.");

    // A new edit forgets what could be redone.
    p.press(Action::Undo);
    p.select("Plan trip");
    p.press(Action::ToggleDone);
    assert_eq!(p.app.can_undo(), (true, false));
}

// ---- saving --------------------------------------------------------------

#[test]
fn without_autosave_edits_wait_for_save() {
    let mut p = Project::with(&["editor.autosave=false"]);
    p.select("Write report");
    p.press(Action::ToggleDone);
    assert!(p.app.dirty);
    assert_eq!(p.file(), MARKDOWN);
    p.press(Action::Save);
    assert!(!p.app.dirty);
    assert_eq!(p.message(), "Saved todo.md.");
    assert_eq!(
        p.file(),
        with_line("- [ ] Write report", "- [x] Write report")
    );
    p.press(Action::Save);
    assert_eq!(p.message(), "There are no edits to save.");

    // Undoing back to what's saved means there's nothing to save.
    p.press(Action::ToggleDone);
    assert!(p.app.dirty);
    p.press(Action::Undo);
    assert!(!p.app.dirty);
}

#[test]
fn quitting_with_unsaved_edits_asks() {
    let mut p = Project::with(&["editor.autosave=false"]);
    p.press(Action::Quit);
    assert!(p.app.should_quit, "nothing to save: quits");

    let mut p = Project::with(&["editor.autosave=false"]);
    p.press(Action::ToggleDone);
    p.press(Action::Quit);
    let Mode::Prompt(prompt) = &p.app.mode else {
        panic!("no prompt")
    };
    assert_eq!(
        p.app.prompt_text(&prompt.kind).answers,
        vec!["Save and quit", "Quit without saving", "Cancel"]
    );
    p.press(Action::Cancel);
    assert!(!p.app.should_quit);

    p.press(Action::Quit);
    p.press(Action::MoveDown);
    p.press(Action::Confirm);
    assert!(p.app.should_quit);
    assert_eq!(p.file(), MARKDOWN, "quit without saving");

    let mut p = Project::with(&["editor.autosave=false"]);
    p.press(Action::ToggleDone);
    p.press(Action::Quit);
    p.press(Action::Confirm);
    assert!(p.app.should_quit);
    assert_ne!(p.file(), MARKDOWN, "saved, then quit");
}

#[test]
fn a_save_that_fails_says_so_and_keeps_the_edits() {
    let mut p = Project::new();
    // A folder where the file should be: it can't be read or written.
    std::fs::remove_file(p.path()).unwrap();
    std::fs::create_dir(p.path()).unwrap();
    p.press(Action::ToggleDone);
    assert!(
        p.message().starts_with("Couldn't save todo.md"),
        "{}",
        p.message()
    );
    assert!(p.app.dirty);
    assert!(
        p.app.docs.files()[0]
            .doc
            .to_text()
            .contains("- [x] Write report"),
        "the edit is kept"
    );
}

// ---- changes on disk -----------------------------------------------------

#[test]
fn a_change_on_disk_is_loaded_if_nothing_is_unsaved() {
    let mut p = Project::new();
    p.select("Write report");
    p.press(Action::ToggleDone);
    let changed = format!("{MARKDOWN}- Added elsewhere\n");
    p.change_on_disk(&changed, true);
    assert_eq!(p.app.docs.files()[0].doc.to_text(), changed);
    assert_eq!(p.message(), "Reloaded todo.md.");
    p.press(Action::Undo);
    assert_eq!(
        p.message(),
        "There's nothing to undo.",
        "undo would put back what was there before the change"
    );
}

#[test]
fn a_change_on_disk_with_unsaved_edits_asks() {
    let changed = format!("{MARKDOWN}- Added elsewhere\n");

    // Load the version on disk.
    let mut p = Project::with(&["editor.autosave=false"]);
    p.press(Action::ToggleDone);
    p.change_on_disk(&changed, true);
    let Mode::Prompt(prompt) = &p.app.mode else {
        panic!("no prompt")
    };
    assert!(matches!(
        prompt.kind,
        PromptKind::FileChanged { then_quit: false }
    ));
    assert!(
        !p.app.docs.files()[0]
            .doc
            .to_text()
            .contains("Added elsewhere")
    );
    p.press(Action::MoveDown);
    p.press(Action::Confirm);
    assert_eq!(p.app.docs.files()[0].doc.to_text(), changed);
    assert!(!p.app.dirty);

    // Save my version over it.
    let mut p = Project::with(&["editor.autosave=false"]);
    p.press(Action::ToggleDone);
    let mine = p.app.docs.files()[0].doc.to_text();
    p.change_on_disk(&changed, true);
    p.press(Action::Confirm);
    assert_eq!(p.file(), mine);
    assert!(!p.app.dirty);

    // Decide later: nothing is written or loaded.
    let mut p = Project::with(&["editor.autosave=false"]);
    p.press(Action::ToggleDone);
    p.change_on_disk(&changed, true);
    p.press(Action::LastRow);
    p.press(Action::Confirm);
    assert_eq!(p.file(), changed);
    assert!(p.app.dirty);
    assert_eq!(p.message(), "Your edits aren't saved yet.");
}

#[test]
fn saving_checks_whether_the_file_changed_on_disk() {
    // Even if the watcher didn't say so.
    let mut p = Project::new();
    let changed = format!("{MARKDOWN}- Added elsewhere\n");
    p.change_on_disk(&changed, false);
    p.select("Fix tap");
    p.press(Action::ToggleDone);
    assert!(matches!(p.app.mode, Mode::Prompt(_)));
    assert_eq!(p.file(), changed, "not overwritten");
    p.press(Action::Confirm);
    assert_eq!(p.file(), with_line("- Fix tap", "- [x] Fix tap"));
}

#[test]
fn the_apps_own_save_doesnt_reload_or_clear_the_message() {
    let mut p = Project::new();
    p.select("Write report");
    p.press(Action::ToggleDone);
    assert_eq!(p.message(), "“Write report” is done.");
    // The watcher sees the save.
    let path = p.path();
    p.press(Action::FilesChanged(vec![path]));
    assert_eq!(p.message(), "“Write report” is done.");
    assert_eq!(p.app.can_undo(), (true, false), "not reloaded");
}

#[test]
fn changes_on_disk_wait_until_an_edit_is_done() {
    let mut p = Project::new();
    p.edit("Plan trip", "owner");
    let changed = format!("{MARKDOWN}- Added elsewhere\n");
    p.change_on_disk(&changed, true);
    assert!(matches!(p.app.mode, Mode::Edit(_)), "still editing");
    assert_eq!(p.app.docs.files()[0].doc.to_text(), MARKDOWN);
    p.press(Action::Cancel);
    assert_eq!(
        p.app.docs.files()[0].doc.to_text(),
        changed,
        "loaded once the edit is done"
    );
}

#[test]
fn an_edit_finished_after_a_change_on_disk_asks_before_saving() {
    let mut p = Project::new();
    p.edit("Plan trip", "owner");
    let changed = format!("{MARKDOWN}- Added elsewhere\n");
    p.change_on_disk(&changed, true);
    p.type_text("2");
    p.press(Action::Confirm);
    assert!(matches!(
        p.app.mode,
        Mode::Prompt(ref prompt) if matches!(prompt.kind, PromptKind::FileChanged { .. })
    ));
    assert_eq!(p.file(), changed);
}

#[test]
fn the_list_of_a_value_shows_which_kind_it_is() {
    let mut p = Project::new();
    p.edit("Plan trip", "tags");
    let Mode::Picker(picker) = &p.app.mode else {
        panic!()
    };
    assert!(matches!(picker.kind, PickerKind::Multi { .. }));
}
