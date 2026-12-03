//! Opening the Markdown file and the config in the user's own editor, and
//! what happens after it closes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use clate::app::{Action, App, Mode};
use clate::external::External;
use clate_core::config::LoadOptions;
use clate_core::fields::Kind;
use jiff::civil::{Date, date};

const TODAY: Date = date(2026, 11, 28);

fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

/// Open a file, as `clate FILE` does.
fn open(dir: &Path, file: &str, sets: &[&str]) -> App {
    let options = LoadOptions {
        markdown: Some(PathBuf::from(file)),
        cwd: dir.to_path_buf(),
        sets: sets.iter().map(|s| (*s).to_string()).collect(),
        ..LoadOptions::default()
    };
    App::open(options, None, Some(Path::new(file)), None, TODAY).unwrap()
}

fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap()
}

/// The external editor request, with its path's symlinks resolved.
fn asked(app: &mut App) -> (PathBuf, usize, bool) {
    let external = app.take_external().expect("the editor is asked for");
    (real(&external.file), external.line, external.config)
}

const TODO: &str = "# Tasks\n\n- a status:: todo\n- b status:: todo\n";

// ---- the Markdown file -----------------------------------------------------

#[test]
fn open_file_asks_for_the_selected_items_file_at_its_line() {
    let dir = folder(&[("todo.md", TODO)]);
    let mut app = open(dir.path(), "todo.md", &[]);
    app.update(Action::MoveDown);
    app.update(Action::OpenFile);
    assert_eq!(
        asked(&mut app),
        (real(&dir.path().join("todo.md")), 4, false)
    );
    assert!(app.take_external().is_none(), "asked for once");
}

#[test]
fn open_file_waits_for_unsaved_edits_to_be_saved() {
    let dir = folder(&[("todo.md", TODO)]);
    let mut app = open(dir.path(), "todo.md", &["editor.autosave=false"]);
    app.update(Action::ToggleDone);
    app.update(Action::OpenFile);
    assert!(app.take_external().is_none());
    assert!(app.message.as_ref().is_some_and(|m| m.is_error));
}

#[test]
fn after_the_editor_the_file_is_read_again() {
    let dir = folder(&[("todo.md", TODO)]);
    let mut app = open(dir.path(), "todo.md", &[]);
    app.update(Action::OpenFile);
    let external = app.take_external().unwrap();
    std::fs::write(dir.path().join("todo.md"), "- [ ] c\n").unwrap();
    app.external_done(&external, Ok(None));
    assert_eq!(app.rows.len(), 1);
    assert_eq!(app.items()[0].title, "c");
}

#[test]
fn an_editor_that_cant_run_says_so() {
    let dir = folder(&[("todo.md", TODO)]);
    let mut app = open(dir.path(), "todo.md", &[]);
    let external = External::markdown(dir.path().join("todo.md"), 1);
    app.external_done(&external, Err("couldn't run nope".to_string()));
    let message = app.message.unwrap();
    assert!(message.is_error);
    assert_eq!(message.text, "Couldn't run nope");
}

// ---- the config --------------------------------------------------------------

#[test]
fn edit_config_opens_the_config_at_the_database() {
    let dir = folder(&[
        (
            "clate.yaml",
            "theme: nord\n\ndatabases:\n  tasks:\n    source: todo.md\n",
        ),
        ("todo.md", TODO),
    ]);
    let mut app = open(dir.path(), "todo.md", &[]);
    app.update(Action::EditConfig);
    assert_eq!(
        asked(&mut app),
        (real(&dir.path().join("clate.yaml")), 4, true)
    );
}

#[test]
fn edit_config_without_a_config_makes_one_for_the_file() {
    let dir = folder(&[("todo.md", TODO)]);
    let mut app = open(dir.path(), "todo.md", &[]);
    assert_eq!(app.db_name, "todo", "default settings");
    app.update(Action::EditConfig);
    let config = dir.path().join("clate.yaml");
    let text = std::fs::read_to_string(&config).unwrap();
    assert!(text.contains("  todo:\n    source: todo.md\n"), "{text}");
    let (path, line, is_config) = asked(&mut app);
    assert_eq!((path, is_config), (real(&config), true));
    assert_eq!(text.lines().nth(line - 1), Some("  todo:"));
    assert_eq!(
        app.message.as_ref().unwrap().text,
        "Made clate.yaml, with a database for todo.md."
    );

    // Once the editor closes, the new config is used.
    app.external_done(&External::config(config, line), Ok(None));
    assert_eq!(app.db_name, "todo");
    assert!(matches!(
        app.fields.get("status").unwrap().kind,
        Kind::Select { .. }
    ));
}

#[test]
fn edit_config_adds_the_file_to_the_folders_config() {
    let dir = folder(&[
        ("clate.yaml", "# My settings\ntheme: nord\n"),
        ("todo.md", TODO),
    ]);
    let mut app = open(dir.path(), "todo.md", &[]);
    app.update(Action::EditConfig);
    let text = std::fs::read_to_string(dir.path().join("clate.yaml")).unwrap();
    assert!(
        text.starts_with(
            "# My settings\ntheme: nord\n\ndatabases:\n  todo:\n    source: todo.md\n"
        ),
        "{text}"
    );
    assert_eq!(
        app.message.as_ref().unwrap().text,
        "Added the database `todo` to clate.yaml."
    );
    let (_, line, _) = asked(&mut app);
    assert_eq!(line, 5);
}

#[test]
fn a_config_mistake_opens_at_its_line() {
    let dir = folder(&[
        ("clate.yaml", "databases:\n  tasks:\n    source: todo.md\n"),
        ("todo.md", TODO),
    ]);
    let mut app = open(dir.path(), "todo.md", &[]);
    let config = dir.path().join("clate.yaml");
    std::fs::write(
        &config,
        "databases:\n  tasks:\n    source: todo.md\ntheme: nrod\n",
    )
    .unwrap();
    app.update(Action::FilesChanged(vec![config.clone()]));
    assert!(matches!(app.mode, Mode::ConfigError { .. }));
    app.update(Action::EditConfig);
    assert!(matches!(app.mode, Mode::Normal));
    assert_eq!(asked(&mut app), (real(&config), 4, true));
}

#[test]
fn a_note_about_the_editor_shows_after_it() {
    let dir = folder(&[("todo.md", TODO)]);
    let mut app = open(dir.path(), "todo.md", &[]);
    app.update(Action::OpenFile);
    let external = app.take_external().unwrap();
    let note = "That was nano. To use another editor, set $EDITOR.".to_string();
    app.external_done(&external, Ok(Some(note.clone())));
    let message = app.message.unwrap();
    assert_eq!(message.text, note);
    assert!(!message.is_error);
}
