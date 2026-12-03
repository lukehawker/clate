//! The start screen: what it lists, filtering, opening, new files, and going
//! back to it. Each test has its own folder.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use clate::app::{Action, App, InputEdit, Message, Mode};
use clate::home::{Entry, Home, HomeMode};
use clate::session::{Screen, Session};
use clate_core::config::LoadOptions;
use jiff::civil::{Date, date};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const TODAY: Date = date(2026, 11, 28);

const CONFIG: &str = "\
databases:
  tasks:
    source: todo.md
  admin:
    source: { file: todo.md, section: Admin }
";

fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

/// The usual folder: a config with two databases, a subfolder with its own
/// config, and some files.
fn project() -> tempfile::TempDir {
    folder(&[
        ("clate.yaml", CONFIG),
        ("todo.md", "- a\n- b\n## Admin\n- c\n"),
        ("notes/ideas.md", "- [ ] x\n"),
        ("sub/clate.yaml", "databases:\n  sub:\n    source: s.md\n"),
        ("sub/s.md", "- s\n"),
        (".hidden/h.md", "- h\n"),
    ])
}

fn start(dir: &Path, sets: &[&str]) -> Session {
    let options = LoadOptions {
        cwd: dir.to_path_buf(),
        sets: sets.iter().map(|s| (*s).to_string()).collect(),
        ..LoadOptions::default()
    };
    Session::home(options, TODAY).unwrap()
}

fn home(session: &Session) -> &Home {
    match &session.screen {
        Screen::Home(home) => home,
        Screen::App(_) => panic!("not on the start screen"),
    }
}

fn app(session: &Session) -> &App {
    match &session.screen {
        Screen::App(app) => app,
        Screen::Home(home) => panic!("still on the start screen: {:?}", home.mode),
    }
}

/// The visible entries, written briefly.
fn listed(session: &Session) -> Vec<String> {
    home(session)
        .visible()
        .iter()
        .map(|e| match e {
            Entry::Database {
                name,
                source,
                items,
                ..
            } => format!("db {name}: {source} ({})", count(*items)),
            Entry::File { path, items } => {
                format!("file {} ({})", path.to_string_lossy(), count(*items))
            }
            Entry::BadConfig { name, .. } => format!("mistake in {name}"),
            Entry::NewDatabase => "new database".to_string(),
            Entry::NewFile => "new file".to_string(),
        })
        .collect()
}

fn count(items: Option<usize>) -> String {
    items.map_or_else(|| "can't read".to_string(), |n| n.to_string())
}

fn type_text(session: &mut Session, text: &str) {
    for c in text.chars() {
        session.update(Action::Input(InputEdit::Char(c)));
    }
}

/// Move down the list to the entry that starts with `text`, and open it.
fn choose(session: &mut Session, text: &str) {
    let index = listed(session)
        .iter()
        .position(|l| l.starts_with(text))
        .unwrap_or_else(|| panic!("no {text} in {:?}", listed(session)));
    session.update(Action::FirstRow);
    for _ in 0..index {
        session.update(Action::MoveDown);
    }
    session.update(Action::Confirm);
}

// ---- what's listed -------------------------------------------------------

#[test]
fn lists_the_databases_then_the_files() {
    let dir = project();
    let session = start(dir.path(), &[]);
    assert_eq!(
        listed(&session),
        vec![
            "db tasks: todo.md (3)",
            "db admin: todo.md › Admin (1)",
            "db sub: sub/s.md (1)",
            "new database",
            "file notes/ideas.md (1)",
            "file sub/s.md (1)",
            "file todo.md (3)",
            "new file",
        ],
        "databases from every config, files below the folder, hidden ones left out"
    );
    assert_eq!(home(&session).counts(), (3, 3));
}

#[test]
fn a_glob_database_is_listed_with_its_glob_and_every_files_items() {
    let dir = folder(&[
        (
            "clate.yaml",
            "databases:\n  notes:\n    source: { glob: \"notes/*.md\" }\n",
        ),
        ("notes/a.md", "- a\n- b\n"),
        ("notes/b.md", "- c\n"),
        (
            "sub/clate.yaml",
            "databases:\n  deep:\n    source: { glob: \"**/*.md\", section: X }\n",
        ),
        ("sub/x.md", "# X\n- d\n# Y\n- e\n"),
    ]);
    let mut session = start(dir.path(), &[]);
    let databases: Vec<String> = listed(&session)
        .into_iter()
        .filter(|l| l.starts_with("db "))
        .collect();
    assert_eq!(
        databases,
        vec!["db notes: notes/*.md (3)", "db deep: sub/**/*.md › X (1)"]
    );
    choose(&mut session, "db notes");
    assert_eq!(app(&session).rows.len(), 3);
}

#[test]
fn files_are_counted_with_the_config_for_their_folder() {
    // Neither file has a database, so `rows_without_database` decides.
    let text = "- plain\n- tagged k:: 1\n";
    let dir = folder(&[
        ("a.md", text),
        ("sub/clate.yaml", "syntax: { rows_without_database: all }\n"),
        ("sub/b.md", text),
    ]);
    let session = start(dir.path(), &[]);
    assert_eq!(
        listed(&session),
        vec![
            "new database",
            "file a.md (1)",
            "file sub/b.md (2)",
            "new file"
        ]
    );
}

#[test]
fn files_with_nothing_to_show_are_listed_last() {
    let dir = folder(&[
        ("README.md", "# About\n\n- **A feature.** Some prose\n"),
        ("todo.md", "- [ ] a task\n"),
    ]);
    let session = start(dir.path(), &[]);
    assert_eq!(
        listed(&session),
        vec![
            "new database",
            "file todo.md (1)",
            "file README.md (0)",
            "new file"
        ]
    );
}

#[test]
fn an_empty_folder_offers_a_new_database_and_file() {
    let dir = folder(&[]);
    let session = start(dir.path(), &[]);
    assert_eq!(listed(&session), vec!["new database", "new file"]);
}

#[test]
fn configs_with_mistakes_are_listed_with_them() {
    let dir = folder(&[
        ("clate.yaml", "theme: nope\n"),
        ("todo.md", "- [ ] a\n"),
        ("sub/clate.yaml", "databases: [oops]\n"),
    ]);
    let mut session = start(dir.path(), &[]);
    assert_eq!(
        listed(&session),
        vec![
            "mistake in clate.yaml",
            "mistake in sub/clate.yaml",
            "new database",
            "file todo.md (1)",
            "new file",
        ]
    );
    session.update(Action::Confirm);
    let HomeMode::Error { title, report, .. } = &home(&session).mode else {
        panic!("no error shown")
    };
    assert_eq!(title, "Mistake in clate.yaml");
    assert!(report.render(100).contains("unknown theme `nope`"));
    session.update(Action::Cancel);
    assert_eq!(home(&session).mode, HomeMode::List);
}

// ---- filtering -----------------------------------------------------------

#[test]
fn the_filter_narrows_the_list() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    session.update(Action::Filter);
    type_text(&mut session, "IDEA");
    assert_eq!(
        listed(&session),
        vec!["file notes/ideas.md (1)", "new file"],
        "ignoring case"
    );
    session.update(Action::Confirm);
    assert_eq!(home(&session).mode, HomeMode::List);
    assert_eq!(home(&session).filter, "IDEA", "kept");
    session.update(Action::Cancel);
    assert_eq!(listed(&session).len(), 8, "Esc clears it");

    session.update(Action::Filter);
    type_text(&mut session, "admin");
    assert_eq!(
        listed(&session),
        vec!["db admin: todo.md › Admin (1)", "new file"]
    );
    session.update(Action::Cancel);
    assert_eq!(home(&session).filter, "", "Esc in the bar clears it too");
}

// ---- opening -------------------------------------------------------------

#[test]
fn opening_a_database_and_going_back() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    choose(&mut session, "db admin");
    assert_eq!(app(&session).db_name, "admin");
    assert_eq!(app(&session).rows.len(), 1);
    assert!(
        session.take_watch_changed(),
        "the watcher starts on the file"
    );

    session.update(Action::Back);
    assert_eq!(listed(&session).len(), 8, "back on the start screen");
    assert!(!session.should_quit());
}

#[test]
fn opening_a_database_from_a_subfolders_config() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    choose(&mut session, "db sub");
    assert_eq!(app(&session).db_name, "sub");
    assert_eq!(app(&session).rows.len(), 1);
}

#[test]
fn opening_a_file() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    choose(&mut session, "file todo.md");
    assert_eq!(
        app(&session).db_name,
        "tasks",
        "the database whose source it is"
    );
    session.update(Action::Back);
    choose(&mut session, "file notes/ideas.md");
    assert_eq!(app(&session).db_name, "ideas", "default settings");
}

#[test]
fn a_file_that_cant_be_opened_says_why() {
    let dir = folder(&[("bad.md", "")]);
    std::fs::write(dir.path().join("bad.md"), [0xff, 0xfe]).unwrap();
    let mut session = start(dir.path(), &[]);
    assert_eq!(
        listed(&session),
        vec!["new database", "file bad.md (can't read)", "new file"]
    );
    choose(&mut session, "file bad.md");
    let HomeMode::Error { title, report, .. } = &home(&session).mode else {
        panic!("no error shown")
    };
    assert_eq!(title, "Can't open it");
    assert!(report.render(100).contains("isn't UTF-8"));
}

// ---- new files -----------------------------------------------------------

#[test]
fn a_new_file_is_made_and_opened() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    session.update(Action::NewItem);
    session.update(Action::Confirm);
    let HomeMode::NewFile { error, .. } = &home(&session).mode else {
        panic!("not asking for a name")
    };
    assert!(error.is_some(), "a name is needed");
    type_text(&mut session, "lists/groceries");
    session.update(Action::Confirm);
    let path = dir.path().join("lists/groceries.md");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "", "made, empty");
    assert!(
        app(&session).docs.files()[0]
            .path
            .ends_with("lists/groceries.md")
    );
    assert!(app(&session).rows.is_empty());
}

#[test]
fn a_new_file_that_exists_is_opened_as_it_is() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    session.update(Action::NewItem);
    type_text(&mut session, "todo.md");
    session.update(Action::Confirm);
    assert_eq!(app(&session).db_name, "tasks");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("todo.md")).unwrap(),
        "- a\n- b\n## Admin\n- c\n"
    );
}

#[test]
fn a_new_file_starts_with_the_filters_text() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    session.update(Action::Filter);
    type_text(&mut session, "shopping");
    session.update(Action::Confirm);
    assert_eq!(listed(&session), vec!["new file"]);
    session.update(Action::Confirm);
    let HomeMode::NewFile { input, .. } = &home(&session).mode else {
        panic!("not asking for a name")
    };
    assert_eq!(input.text(), "shopping");
}

// ---- leaving a file ------------------------------------------------------

#[test]
fn leaving_a_file_with_unsaved_edits_asks() {
    let dir = project();
    let mut session = start(dir.path(), &["editor.autosave=false"]);
    choose(&mut session, "file todo.md");
    session.update(Action::ToggleDone);
    session.update(Action::Back);
    let Mode::Prompt(prompt) = &app(&session).mode else {
        panic!("no question")
    };
    assert_eq!(
        app(&session).prompt_text(&prompt.kind).answers,
        vec![
            "Save and open another",
            "Open another without saving",
            "Cancel"
        ]
    );
    session.update(Action::Cancel);
    assert!(!app(&session).leave_home, "staying");

    // Quitting after cancelling still asks about quitting.
    session.update(Action::Quit);
    let Mode::Prompt(prompt) = &app(&session).mode else {
        panic!("no question")
    };
    assert_eq!(
        app(&session).prompt_text(&prompt.kind).answers[0],
        "Save and quit"
    );
    session.update(Action::Cancel);

    session.update(Action::Back);
    session.update(Action::Confirm);
    assert_eq!(listed(&session).len(), 8, "saved, then back");
    assert!(
        std::fs::read_to_string(dir.path().join("todo.md"))
            .unwrap()
            .starts_with("- [x] a")
    );
}

#[test]
fn esc_and_backspace_go_back_from_a_file() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    choose(&mut session, "file todo.md");
    for code in [KeyCode::Esc, KeyCode::Backspace] {
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        assert_eq!(session.action_for_key(&key), Some(Action::Back));
    }
    session.update(Action::Back);
    assert_eq!(listed(&session).len(), 8, "back on the start screen");
}

#[test]
fn going_back_clears_a_filter_first() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    choose(&mut session, "file todo.md");
    session.update(Action::Filter);
    type_text(&mut session, "title: a");
    session.update(Action::Confirm);
    assert_eq!(app(&session).rows.len(), 1);

    session.update(Action::Back);
    assert!(app(&session).state().filter.is_none(), "the filter's gone");
    assert_eq!(app(&session).rows.len(), 3);
    session.update(Action::Back);
    assert_eq!(listed(&session).len(), 8, "then back");
}

#[test]
fn going_back_closes_an_error_first() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    choose(&mut session, "file todo.md");
    let Screen::App(app_mut) = &mut session.screen else {
        panic!("not open")
    };
    app_mut.message = Some(Message {
        text: "Something went wrong".to_string(),
        is_error: true,
    });

    session.update(Action::Back);
    assert!(app(&session).message.is_none(), "the error's gone");
    session.update(Action::Back);
    assert_eq!(listed(&session).len(), 8, "then back");
}

#[test]
fn quitting_from_the_start_screen() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    session.update(Action::Quit);
    assert!(session.should_quit());
}

#[test]
fn keys_on_the_start_screen() {
    let dir = project();
    let session = start(dir.path(), &[]);
    let key = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
    assert_eq!(session.action_for_key(&key('/')), Some(Action::Filter));
    assert_eq!(session.action_for_key(&key('n')), Some(Action::NewItem));
    assert_eq!(session.action_for_key(&key('q')), Some(Action::Quit));
    assert_eq!(session.action_for_key(&key('j')), Some(Action::MoveDown));
    assert_eq!(
        session.action_for_key(&KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        Some(Action::Confirm)
    );
    assert_eq!(
        session.action_for_key(&key(' ')),
        None,
        "editing keys do nothing here"
    );
}

// ---- adding a database -------------------------------------------------------

/// The text in the new database bar, its error and its hint.
fn bar(session: &Session) -> (String, Option<String>, Option<String>) {
    let HomeMode::NewDatabase {
        input, error, hint, ..
    } = &home(session).mode
    else {
        panic!("not adding a database: {:?}", home(session).mode)
    };
    (
        input.text().to_string(),
        error.as_ref().map(|e| e.message.clone()),
        hint.clone(),
    )
}

#[test]
fn a_new_database_from_a_file_makes_the_config() {
    let dir = folder(&[("todo.md", "- a status:: todo\n- b status:: todo\n")]);
    let mut session = start(dir.path(), &[]);
    choose(&mut session, "new database");
    type_text(&mut session, "todo");
    assert_eq!(
        bar(&session),
        ("todo".to_string(), None, Some("→ todo.md".to_string()))
    );
    session.update(Action::Confirm);
    assert_eq!(bar(&session).0, "todo", "named after the file");
    session.update(Action::Confirm);

    let text = std::fs::read_to_string(dir.path().join("clate.yaml")).unwrap();
    assert!(text.contains("version: 1\n"), "{text}");
    assert!(
        text.contains("  todo:\n    source: todo.md\n    fields:\n      status: { type: select"),
        "{text}"
    );
    assert_eq!(app(&session).db_name, "todo", "and it's open");
    assert_eq!(app(&session).rows.len(), 2);
}

#[test]
fn a_new_database_with_a_glob_is_added_to_the_folders_config() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    choose(&mut session, "new database");
    type_text(&mut session, "notes/*.md");
    assert_eq!(bar(&session).2.as_deref(), Some("→ 1 file matches"));
    session.update(Action::Confirm);
    assert_eq!(bar(&session).0, "notes");
    session.update(Action::Confirm);

    let text = std::fs::read_to_string(dir.path().join("clate.yaml")).unwrap();
    assert!(text.starts_with(CONFIG), "the rest is as it was:\n{text}");
    assert!(
        text.contains("\n  notes:\n    source: { glob: \"notes/*.md\" }\n"),
        "{text}"
    );
    assert_eq!(app(&session).db_name, "notes");
    assert_eq!(app(&session).rows.len(), 1);
}

#[test]
fn a_new_databases_name_must_be_free_and_valid() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    choose(&mut session, "new database");
    type_text(&mut session, "todo.md");
    session.update(Action::Confirm);
    // `todo` is free, but `tasks` is taken.
    for _ in 0..4 {
        session.update(Action::Input(InputEdit::Backspace));
    }
    type_text(&mut session, "tasks");
    assert_eq!(
        bar(&session).1.as_deref(),
        Some("there's a database called `tasks` already")
    );
    session.update(Action::Confirm);
    assert_eq!(bar(&session).0, "tasks", "still asking");
    for _ in 0..5 {
        session.update(Action::Input(InputEdit::Backspace));
    }
    type_text(&mut session, "9 lives");
    assert!(
        bar(&session)
            .1
            .unwrap()
            .contains("can't be a database name")
    );
}

#[test]
fn a_bad_glob_is_explained() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    choose(&mut session, "new database");
    type_text(&mut session, "notes/[a.md");
    assert!(bar(&session).1.unwrap().contains("isn't a glob"));
}

#[test]
fn a_new_database_starts_from_the_selected_file() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    let index = listed(&session)
        .iter()
        .position(|l| l.starts_with("file notes/ideas.md"))
        .unwrap();
    session.update(Action::FirstRow);
    for _ in 0..index {
        session.update(Action::MoveDown);
    }
    session.update(Action::NewDatabase);
    assert_eq!(bar(&session).0, "notes/ideas.md");
    session.update(Action::Confirm);
    assert_eq!(bar(&session).0, "ideas");
}

#[test]
fn a_new_databases_file_is_made_if_its_not_there() {
    let dir = folder(&[]);
    let mut session = start(dir.path(), &[]);
    choose(&mut session, "new database");
    type_text(&mut session, "lists/shopping");
    assert_eq!(
        bar(&session).2.as_deref(),
        Some("→ lists/shopping.md, a new file")
    );
    session.update(Action::Confirm);
    session.update(Action::Confirm);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("lists/shopping.md")).unwrap(),
        ""
    );
    assert_eq!(app(&session).db_name, "shopping");
}

#[test]
fn a_config_with_a_mistake_isnt_added_to() {
    let dir = folder(&[("clate.yaml", "theme: nope\n"), ("todo.md", "- a\n")]);
    let mut session = start(dir.path(), &[]);
    session.update(Action::NewDatabase);
    assert!(matches!(home(&session).mode, HomeMode::List));
    assert!(home(&session).message.as_ref().is_some_and(|m| m.is_error));
}

// ---- the external editor -------------------------------------------------------

fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap()
}

#[test]
fn files_and_configs_open_in_the_editor() {
    let dir = project();
    let mut session = start(dir.path(), &[]);
    let select = |session: &mut Session, text: &str| {
        let index = listed(session)
            .iter()
            .position(|l| l.starts_with(text))
            .unwrap();
        session.update(Action::FirstRow);
        for _ in 0..index {
            session.update(Action::MoveDown);
        }
    };

    select(&mut session, "file notes/ideas.md");
    session.update(Action::OpenFile);
    let external = session.take_external().unwrap();
    assert_eq!(
        real(&external.file),
        real(&dir.path().join("notes/ideas.md"))
    );
    assert!(!external.config);

    // A database's config opens at the database.
    select(&mut session, "db admin");
    session.update(Action::EditConfig);
    let external = session.take_external().unwrap();
    assert_eq!(real(&external.file), real(&dir.path().join("clate.yaml")));
    assert_eq!(external.line, 4, "`  admin:`");
    assert!(external.config);

    // After the editor, the folder is looked at again.
    std::fs::write(dir.path().join("notes/more.md"), "- [ ] y\n").unwrap();
    session.external_done(&external, Ok(None));
    assert!(listed(&session).contains(&"file notes/more.md (1)".to_string()));
}

#[test]
fn edit_config_makes_one_if_theres_none() {
    let dir = folder(&[("todo.md", "- a\n")]);
    let mut session = start(dir.path(), &[]);
    session.update(Action::EditConfig);
    let external = session.take_external().unwrap();
    assert_eq!(real(&external.file), real(&dir.path().join("clate.yaml")));
    let text = std::fs::read_to_string(dir.path().join("clate.yaml")).unwrap();
    assert!(text.contains("version: 1"), "{text}");
}

#[test]
fn a_broken_config_opens_at_its_mistake() {
    let dir = folder(&[("clate.yaml", "version: 1\ntheme: nope\n")]);
    let mut session = start(dir.path(), &[]);
    session.update(Action::FirstRow);
    session.update(Action::OpenFile);
    let external = session.take_external().unwrap();
    assert_eq!(real(&external.file), real(&dir.path().join("clate.yaml")));
    assert_eq!(external.line, 2);
}
