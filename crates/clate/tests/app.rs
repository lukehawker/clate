//! Tests of `App::update` and key handling, without a terminal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use clate::app::{Action, App, InputEdit, Mode, PickerKind};
use clate::keymap;
use clate_core::config::{self, LoadOptions};
use jiff::civil::{Date, date};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const TODAY: Date = date(2026, 11, 28);

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The app on the example files.
fn example() -> App {
    // Autosave is off so that no test can change the example files. Tests
    // that edit use a copy in a temporary folder.
    let options = LoadOptions {
        markdown: Some(PathBuf::from("examples/sample.md")),
        cwd: repo(),
        sets: vec!["editor.autosave=false".to_string()],
        ..LoadOptions::default()
    };
    App::open(
        options,
        None,
        Some(Path::new("examples/sample.md")),
        None,
        TODAY,
    )
    .unwrap()
}

fn titles(app: &App) -> Vec<&str> {
    app.rows
        .iter()
        .map(|&r| app.items()[r].title.as_str())
        .collect()
}

fn selected_title(app: &App) -> &str {
    app.selected_item().map_or("", |i| i.title.as_str())
}

fn view_name(app: &App) -> &str {
    app.current_view().unwrap().name()
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.update(Action::Input(InputEdit::Char(c)));
    }
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn key_with(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

// ---- opening -------------------------------------------------------------

#[test]
fn opens_the_first_view() {
    let app = example();
    assert_eq!(app.db_name, "projects");
    assert_eq!(view_name(&app), "All");
    assert_eq!(app.total, 9);
    assert_eq!(titles(&app)[0], "Redesign landing page");
    assert_eq!(selected_title(&app), "Redesign landing page");
    assert_eq!(
        app.columns(),
        vec!["title", "status", "priority", "due", "section"]
    );
}

#[test]
fn opens_a_named_view_and_database() {
    // Autosave is off so that no test can change the example files. Tests
    // that edit use a copy in a temporary folder.
    let options = LoadOptions {
        markdown: Some(PathBuf::from("examples/sample.md")),
        cwd: repo(),
        sets: vec!["editor.autosave=false".to_string()],
        ..LoadOptions::default()
    };
    let app = App::open(
        options.clone(),
        None,
        Some(Path::new("examples/sample.md")),
        Some("Due soon"),
        TODAY,
    )
    .unwrap();
    assert_eq!(view_name(&app), "Due soon");
    assert_eq!(titles(&app), vec!["Redesign landing page"]);

    let app = App::open(options.clone(), Some("admin"), None, None, TODAY).unwrap();
    assert_eq!(app.db_name, "admin");
    assert_eq!(app.total, 4);

    assert!(
        App::open(
            options.clone(),
            None,
            Some(Path::new("examples/sample.md")),
            Some("Nope"),
            TODAY
        )
        .is_err()
    );
    assert!(App::open(options, Some("nope"), None, None, TODAY).is_err());
}

#[test]
fn opens_a_file_without_a_config() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("todo.md"), "- a k:: 1\n- b k:: 2\n").unwrap();
    let options = LoadOptions {
        markdown: Some(PathBuf::from("todo.md")),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    };
    let app = App::open(options, None, Some(Path::new("todo.md")), None, TODAY).unwrap();
    assert_eq!(app.db_name, "todo");
    assert_eq!(view_name(&app), "Table");
    assert_eq!(app.columns(), vec!["title", "done", "k", "section"]);
}

// ---- moving around -------------------------------------------------------

#[test]
fn moving_up_and_down_stops_at_the_ends() {
    let mut app = example();
    app.update(Action::MoveUp);
    assert_eq!(app.state().selected, 0);
    app.update(Action::MoveDown);
    app.update(Action::MoveDown);
    assert_eq!(selected_title(&app), "Fix booking form");
    app.update(Action::LastRow);
    assert_eq!(selected_title(&app), "Other numbered style");
    app.update(Action::MoveDown);
    assert_eq!(app.state().selected, 8);
    app.update(Action::FirstRow);
    assert_eq!(app.state().selected, 0);
}

#[test]
fn paging_moves_by_a_screen_and_scrolls() {
    let mut app = example();
    app.viewport.set(3);
    app.update(Action::PageDown);
    assert_eq!(app.state().selected, 3);
    assert_eq!(app.state().offset, 1);
    app.update(Action::PageDown);
    app.update(Action::PageDown);
    assert_eq!(app.state().selected, 8);
    assert_eq!(app.state().offset, 6);
    app.update(Action::PageUp);
    assert_eq!(app.state().selected, 5);
    assert_eq!(app.state().offset, 5);
}

#[test]
fn moving_left_and_right_stays_in_the_columns() {
    let mut app = example();
    app.update(Action::MoveLeft);
    assert_eq!(app.state().column, 0);
    for _ in 0..10 {
        app.update(Action::MoveRight);
    }
    assert_eq!(app.state().column, 4);
}

#[test]
fn switching_views_wraps_and_remembers_each_views_row() {
    let mut app = example();
    app.update(Action::MoveDown);
    app.update(Action::NextView);
    assert_eq!(view_name(&app), "Board");
    app.update(Action::PrevView);
    app.update(Action::PrevView);
    assert_eq!(view_name(&app), "High priority, not started");
    assert_eq!(titles(&app), vec!["Order supplies"]);
    app.update(Action::NextView);
    assert_eq!(view_name(&app), "All");
    assert_eq!(app.state().selected, 1);
}

#[test]
fn view_picker() {
    let mut app = example();
    app.update(Action::PickView);
    assert!(
        matches!(app.mode, Mode::Picker(ref p) if p.kind == PickerKind::View && p.selected == 0)
    );
    app.update(Action::MoveDown);
    app.update(Action::MoveDown);
    app.update(Action::Confirm);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(view_name(&app), "Due soon");

    app.update(Action::PickView);
    app.update(Action::MoveUp);
    app.update(Action::Cancel);
    assert_eq!(view_name(&app), "Due soon");
}

// ---- the filter bar ------------------------------------------------------

#[test]
fn filter_bar_filters_as_you_type() {
    let mut app = example();
    app.update(Action::Filter);
    type_text(&mut app, "status: todo");
    assert_eq!(
        titles(&app),
        vec!["Fix booking form", "Renew domain", "Numbered item"]
    );
    app.update(Action::Confirm);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.state().filter.as_ref().unwrap().text, "status: todo");
    assert_eq!(app.total, 9);
}

#[test]
fn filter_bar_keeps_the_last_valid_filter_while_typing() {
    let mut app = example();
    app.update(Action::Filter);
    type_text(&mut app, "priority: high, due: {bef");
    let Mode::Filter(bar) = &app.mode else {
        panic!()
    };
    assert!(bar.error.is_some());
    // The rows are still filtered by the last valid text, "priority: high,".
    assert_eq!(
        titles(&app),
        vec!["Redesign landing page", "Order supplies"]
    );
    app.update(Action::Confirm);
    assert!(
        matches!(app.mode, Mode::Filter(_)),
        "an invalid filter can't be confirmed"
    );
    type_text(&mut app, "ore: today}");
    let Mode::Filter(bar) = &app.mode else {
        panic!()
    };
    assert_eq!(bar.error, None);
    assert_eq!(titles(&app), Vec::<&str>::new());
    for _ in 0.."due: {before: today}".len() + 2 {
        app.update(Action::Input(InputEdit::Backspace));
    }
    assert_eq!(
        titles(&app),
        vec!["Redesign landing page", "Order supplies"]
    );
}

#[test]
fn filter_bar_says_when_a_filter_cant_match() {
    let mut app = example();
    app.update(Action::Filter);
    type_text(&mut app, "status: todo, priority: lw");
    let Mode::Filter(bar) = &app.mode else {
        panic!()
    };
    let error = bar.error.clone().unwrap();
    assert_eq!(error.message, "priority: `lw` isn't one of the options");
    assert_eq!(
        error.help.as_deref(),
        Some("options: `low`, `medium`, `high`. Did you mean `low`?")
    );
    // Still filtered by the last filter that could match.
    assert_eq!(titles(&app).len(), 3);
    app.update(Action::Input(InputEdit::Backspace));
    type_text(&mut app, "ow");
    assert!(matches!(&app.mode, Mode::Filter(bar) if bar.error.is_none()));
    assert_eq!(titles(&app), vec!["Fix booking form"]);

    app.update(Action::Cancel);
    app.update(Action::Filter);
    type_text(&mut app, "stauts: todo");
    let Mode::Filter(bar) = &app.mode else {
        panic!()
    };
    let error = bar.error.clone().unwrap();
    assert_eq!(error.message, "stauts: there's no field `stauts`");
    assert!(error.help.unwrap().ends_with("Did you mean `status`?"));
}

#[test]
fn filter_bar_cancel_puts_back_the_filter_from_before() {
    let mut app = example();
    app.update(Action::Filter);
    type_text(&mut app, "status: done");
    app.update(Action::Confirm);
    assert_eq!(app.rows.len(), 2);

    app.update(Action::Filter);
    let Mode::Filter(bar) = &app.mode else {
        panic!()
    };
    assert_eq!(bar.input.text(), "status: done");
    app.update(Action::Input(InputEdit::Home));
    for _ in 0..20 {
        app.update(Action::Input(InputEdit::Delete));
    }
    assert_eq!(app.rows.len(), 9, "an empty filter shows every row");
    app.update(Action::Cancel);
    assert_eq!(app.rows.len(), 2);
    assert_eq!(app.state().filter.as_ref().unwrap().text, "status: done");
}

#[test]
fn filter_bar_adds_to_the_views_own_filter() {
    let mut app = example();
    app.update(Action::NextView);
    app.update(Action::NextView);
    assert_eq!(view_name(&app), "Due soon");
    app.update(Action::Filter);
    type_text(&mut app, "status: todo");
    assert!(app.rows.is_empty());
    app.update(Action::Cancel);
    assert_eq!(titles(&app), vec!["Redesign landing page"]);
}

#[test]
fn filters_are_kept_per_view() {
    let mut app = example();
    app.update(Action::Filter);
    type_text(&mut app, "status: done");
    app.update(Action::Confirm);
    app.update(Action::NextView);
    assert!(app.state().filter.is_none());
    app.update(Action::PrevView);
    assert_eq!(app.rows.len(), 2);
}

// ---- sort and columns ----------------------------------------------------

#[test]
fn sort_picker_sorts_and_flips() {
    let mut app = example();
    let due = app.fields.iter().position(|f| f.name == "due").unwrap() + 1;
    app.update(Action::Sort);
    for _ in 0..due {
        app.update(Action::MoveDown);
    }
    app.update(Action::Confirm);
    assert_eq!(app.sort()[0].to_string(), "due");
    assert_eq!(titles(&app)[..2], ["Redesign landing page", "Renew domain"]);
    assert_eq!(
        selected_title(&app),
        "Redesign landing page",
        "the same item stays selected"
    );

    app.update(Action::Sort);
    for _ in 0..due {
        app.update(Action::MoveDown);
    }
    app.update(Action::Confirm);
    assert_eq!(app.sort()[0].to_string(), "-due");
    assert_eq!(titles(&app)[..2], ["Renew domain", "Redesign landing page"]);

    app.update(Action::Sort);
    app.update(Action::Confirm);
    assert_eq!(app.state().sort, None);
    assert_eq!(app.sort()[0].to_string(), "section");
}

#[test]
fn column_picker_hides_and_shows_columns() {
    let mut app = example();
    app.update(Action::Columns);
    let status = app.fields.iter().position(|f| f.name == "status").unwrap() + 1;
    let owner = app.fields.iter().position(|f| f.name == "owner").unwrap() + 1;
    for _ in 0..status {
        app.update(Action::MoveDown);
    }
    app.update(Action::ToggleDone);
    assert!(matches!(app.mode, Mode::Picker(_)), "the list stays open");
    for _ in status..owner {
        app.update(Action::MoveDown);
    }
    app.update(Action::Confirm);
    assert_eq!(
        app.columns(),
        vec!["title", "priority", "due", "section", "owner"]
    );
    let items = app.picker_items(&PickerKind::Columns);
    assert_eq!(items[status].mark, "[ ]");
    assert_eq!(items[owner].mark, "[x]");

    app.update(Action::FirstRow);
    app.update(Action::Confirm);
    assert_eq!(
        app.columns(),
        vec!["title", "status", "priority", "due", "section"]
    );
    app.update(Action::Cancel);
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn the_last_column_cant_be_hidden() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("todo.md"), "- a\n").unwrap();
    std::fs::write(
        dir.path().join("clate.yaml"),
        "databases:\n  t:\n    source: todo.md\n    views:\n      - { name: V, columns: [title] }\n",
    )
    .unwrap();
    let options = LoadOptions {
        markdown: Some(PathBuf::from("todo.md")),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    };
    let mut app = App::open(options, None, Some(Path::new("todo.md")), None, TODAY).unwrap();
    app.update(Action::Columns);
    app.update(Action::MoveDown);
    app.update(Action::Confirm);
    assert_eq!(app.columns(), vec!["title"]);
    assert!(app.message.is_some());
}

// ---- other actions -------------------------------------------------------

#[test]
fn help_and_quit() {
    let mut app = example();
    app.update(Action::Help);
    assert!(matches!(app.mode, Mode::Help { .. }));
    app.update(Action::Quit);
    assert_eq!(app.mode, Mode::Normal, "quit closes a pop-up first");
    assert!(!app.should_quit);
    app.update(Action::Quit);
    assert!(app.should_quit);
}

// ---- keys ----------------------------------------------------------------

#[test]
fn keys_map_to_actions() {
    let app = example();
    let action = |k: KeyEvent| app.action_for_key(&k);
    assert_eq!(action(key(KeyCode::Char('j'))), Some(Action::MoveDown));
    assert_eq!(action(key(KeyCode::Down)), Some(Action::MoveDown));
    assert_eq!(action(key(KeyCode::Char('g'))), Some(Action::FirstRow));
    assert_eq!(
        action(key_with(KeyCode::Char('G'), KeyModifiers::SHIFT)),
        Some(Action::LastRow)
    );
    assert_eq!(action(key(KeyCode::Tab)), Some(Action::NextView));
    assert_eq!(
        app.keymap.text_action(&key(KeyCode::Tab)),
        Some(Action::Complete),
        "in the edit bar, tab fills in a suggestion"
    );
    assert_eq!(
        action(key_with(KeyCode::BackTab, KeyModifiers::SHIFT)),
        Some(Action::PrevView)
    );
    assert_eq!(
        action(key_with(KeyCode::Char('r'), KeyModifiers::CONTROL)),
        Some(Action::Redo)
    );
    assert_eq!(
        action(key_with(KeyCode::Char('?'), KeyModifiers::SHIFT)),
        Some(Action::Help)
    );
    assert_eq!(action(key(KeyCode::Char('?'))), Some(Action::Help));
    // The example config adds `x` to toggle_done.
    assert_eq!(action(key(KeyCode::Char('x'))), Some(Action::ToggleDone));
    assert_eq!(action(key(KeyCode::Char(' '))), Some(Action::ToggleDone));
    assert_eq!(
        action(key_with(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        Some(Action::Quit)
    );
    assert_eq!(action(key(KeyCode::Char('z'))), Some(Action::Expand));
    assert_eq!(action(key(KeyCode::Char('w'))), None);
    assert_eq!(
        action(key_with(KeyCode::Char('j'), KeyModifiers::ALT)),
        None
    );
}

#[test]
fn enter_means_edit_in_the_table_and_confirm_in_pop_ups() {
    let mut app = example();
    let enter = key(KeyCode::Enter);
    assert_eq!(app.action_for_key(&enter), Some(Action::Edit));
    app.update(Action::PickView);
    assert_eq!(app.action_for_key(&enter), Some(Action::Confirm));
    assert_eq!(
        app.action_for_key(&key(KeyCode::Char('j'))),
        Some(Action::MoveDown)
    );
    assert_eq!(app.action_for_key(&key(KeyCode::Char('/'))), None);
    app.update(Action::Cancel);
    app.update(Action::Help);
    assert_eq!(app.action_for_key(&enter), Some(Action::Confirm));
}

#[test]
fn keys_in_the_filter_bar_type_text() {
    let mut app = example();
    app.update(Action::Filter);
    let action = |app: &App, k: KeyEvent| app.action_for_key(&k);
    assert_eq!(
        action(&app, key(KeyCode::Char('q'))),
        Some(Action::Input(InputEdit::Char('q')))
    );
    assert_eq!(
        action(&app, key(KeyCode::Char('/'))),
        Some(Action::Input(InputEdit::Char('/')))
    );
    assert_eq!(
        action(&app, key_with(KeyCode::Char('S'), KeyModifiers::SHIFT)),
        Some(Action::Input(InputEdit::Char('S')))
    );
    assert_eq!(
        action(&app, key(KeyCode::Backspace)),
        Some(Action::Input(InputEdit::Backspace))
    );
    assert_eq!(
        action(&app, key(KeyCode::Left)),
        Some(Action::Input(InputEdit::Left))
    );
    assert_eq!(action(&app, key(KeyCode::Enter)), Some(Action::Confirm));
    assert_eq!(action(&app, key(KeyCode::Esc)), Some(Action::Cancel));
    assert_eq!(
        action(&app, key_with(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        Some(Action::Quit)
    );
    assert_eq!(action(&app, key(KeyCode::Tab)), None);
}

#[test]
fn every_configurable_action_has_a_binding() {
    let schema = config::schema();
    let keys = schema["$defs"]["Keys"]["properties"].as_object().unwrap();
    let defaults = config::load(&LoadOptions::default()).unwrap().config;
    let names: Vec<&str> = keymap::bindings(&defaults.keys)
        .iter()
        .map(|(n, _, _)| *n)
        .collect();
    let mut expected: Vec<&str> = keys.keys().map(String::as_str).collect();
    let mut got = names.clone();
    expected.sort_unstable();
    got.sort_unstable();
    assert_eq!(got, expected);
}

// ---- reloading -----------------------------------------------------------

/// A folder with a Markdown file and a config, and the app open on it.
struct Project {
    dir: tempfile::TempDir,
    app: App,
}

impl Project {
    fn new(markdown: &str, config: &str) -> Project {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("todo.md"), markdown).unwrap();
        std::fs::write(dir.path().join("clate.yaml"), config).unwrap();
        let options = LoadOptions {
            markdown: Some(PathBuf::from("todo.md")),
            cwd: dir.path().to_path_buf(),
            ..LoadOptions::default()
        };
        let app = App::open(options, None, Some(Path::new("todo.md")), None, TODAY).unwrap();
        Project { dir, app }
    }

    fn write(&mut self, name: &str, text: &str) {
        let path = self.dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        self.app.update(Action::FilesChanged(vec![path]));
    }
}

const CONFIG: &str = "databases:\n  t:\n    source: todo.md\n    views:\n      - { name: All }\n      - { name: Done, filter: { done: true } }\n";

#[test]
fn reloads_when_the_markdown_file_changes() {
    let mut p = Project::new("- a\n- b\n- c\n", CONFIG);
    p.app.update(Action::MoveDown);
    assert_eq!(selected_title(&p.app), "b");
    p.write("todo.md", "- new first\n- a\n- b\n- c\n");
    assert_eq!(p.app.rows.len(), 4);
    assert_eq!(
        selected_title(&p.app),
        "b",
        "the selected item stays selected"
    );
    assert!(p.app.message.as_ref().unwrap().text.contains("todo.md"));
}

#[test]
fn reloads_when_the_config_changes() {
    let mut p = Project::new("- a k:: 1\n- [x] b k:: 2\n", CONFIG);
    p.app.update(Action::NextView);
    assert_eq!(view_name(&p.app), "Done");
    p.write(
        "clate.yaml",
        &CONFIG
            .replace("{ name: All }", "{ name: All, columns: [k] }")
            .replace("Done", "Finished"),
    );
    assert_eq!(p.app.mode, Mode::Normal);
    assert_eq!(
        view_name(&p.app),
        "All",
        "the view was renamed, so the first view is shown"
    );
    assert_eq!(p.app.columns(), vec!["k"]);
    assert!(p.app.take_watch_changed());
}

#[test]
fn a_broken_config_keeps_the_previous_one() {
    let mut p = Project::new("- a\n", CONFIG);
    p.write(
        "clate.yaml",
        "databases:\n  t:\n    source: todo.md\n    views: [{ name: All, sort: [--x] }]\n",
    );
    let Mode::ConfigError { report, .. } = &p.app.mode else {
        panic!("expected the config error to be shown")
    };
    let report = report.render(100);
    assert!(report.contains("isn't a field to sort by"), "{report}");
    assert!(report.contains("clate.yaml"), "{report}");
    assert!(p.app.message.as_ref().unwrap().is_error);
    assert_eq!(
        p.app.db.views.len(),
        2,
        "the previous config is still in use"
    );

    // Fixing it closes the error.
    p.write("clate.yaml", CONFIG);
    assert_eq!(p.app.mode, Mode::Normal);
    assert!(!p.app.message.as_ref().unwrap().is_error);
}

#[test]
fn a_missing_markdown_file_is_reported() {
    let mut p = Project::new("- a\n", CONFIG);
    let path = p.dir.path().join("todo.md");
    std::fs::remove_file(&path).unwrap();
    p.app.update(Action::FilesChanged(vec![path]));
    assert!(p.app.message.as_ref().unwrap().is_error);
    assert_eq!(p.app.rows.len(), 1, "the rows already shown stay");
}

#[test]
fn changes_to_other_files_are_ignored() {
    let mut p = Project::new("- a\n", CONFIG);
    p.write("other.md", "- x\n- y\n");
    assert_eq!(p.app.rows.len(), 1);
    assert_eq!(p.app.message, None);
}
