//! Changing a config file's text: adding a database under `databases:`,
//! keeping everything else, comments included, as it was.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use clate_core::Document;
use clate_core::config::edit::add_database;
use clate_core::config::init::{StarterSource, database_entry};
use clate_core::config::{self, LoadOptions};

const ENTRY: &str = "tasks:\n  source: t.md\n";

#[test]
fn an_empty_file_gets_databases() {
    assert_eq!(
        add_database("", ENTRY).unwrap(),
        "databases:\n  tasks:\n    source: t.md\n"
    );
}

#[test]
fn a_file_without_databases_gets_them_at_the_end() {
    assert_eq!(
        add_database("version: 1\ntheme: nord\n", ENTRY).unwrap(),
        "version: 1\ntheme: nord\n\ndatabases:\n  tasks:\n    source: t.md\n"
    );
    assert_eq!(
        add_database("theme: nord", ENTRY).unwrap(),
        "theme: nord\n\ndatabases:\n  tasks:\n    source: t.md\n",
        "without a newline at the end"
    );
    assert_eq!(
        add_database("theme: nord\n# databases:\n#   x: y\n", ENTRY).unwrap(),
        "theme: nord\n# databases:\n#   x: y\n\ndatabases:\n  tasks:\n    source: t.md\n",
        "a commented-out `databases:` doesn't count"
    );
}

#[test]
fn a_database_goes_after_the_others_keeping_comments() {
    let text = "\
version: 1

databases:
  a:
    source: a.md   # the main one

    views: [{ name: All }]

# The keys I like
keys:
  quit: q
";
    assert_eq!(
        add_database(text, ENTRY).unwrap(),
        "\
version: 1

databases:
  a:
    source: a.md   # the main one

    views: [{ name: All }]

  tasks:
    source: t.md

# The keys I like
keys:
  quit: q
"
    );
}

#[test]
fn comments_between_databases_stay_in_the_list() {
    let text = "databases:\n  a:\n    source: a.md\n# about b\n  b:\n    source: b.md\nother: 1\n";
    assert_eq!(
        add_database(text, ENTRY).unwrap(),
        "databases:\n  a:\n    source: a.md\n# about b\n  b:\n    source: b.md\n\n  tasks:\n    source: t.md\nother: 1\n"
    );
}

#[test]
fn the_list_s_own_indent_is_used() {
    let text = "databases:\n    a:\n        source: a.md\n";
    assert_eq!(
        add_database(text, ENTRY).unwrap(),
        "databases:\n    a:\n        source: a.md\n\n    tasks:\n      source: t.md\n"
    );
}

#[test]
fn the_files_line_endings_are_kept() {
    assert_eq!(
        add_database("databases:\r\n  a:\r\n    source: a.md", ENTRY).unwrap(),
        "databases:\r\n  a:\r\n    source: a.md\r\n\r\n  tasks:\r\n    source: t.md\r\n"
    );
}

#[test]
fn an_empty_list_on_one_line_is_replaced() {
    assert_eq!(
        add_database("databases: {}   # none yet\ntheme: nord\n", ENTRY).unwrap(),
        "databases:   # none yet\n  tasks:\n    source: t.md\ntheme: nord\n"
    );
    assert_eq!(
        add_database("databases:\ntheme: nord\n", ENTRY).unwrap(),
        "databases:\n  tasks:\n    source: t.md\ntheme: nord\n",
        "or nothing at all"
    );
}

#[test]
fn a_list_written_on_one_line_cant_be_added_to() {
    let error = add_database("databases: { a: { source: a.md } }\n", ENTRY).unwrap_err();
    assert!(error.contains("one line"), "{error}");
}

// ---- what's added ----------------------------------------------------------

fn items(text: &str) -> Vec<clate_core::Item> {
    let syntax = config::load(&LoadOptions::default()).unwrap().config.syntax;
    Document::parse(text, &syntax).items
}

#[test]
fn a_database_entry_guesses_its_fields() {
    let entry = database_entry(
        &items("- a status:: todo due:: 2026-12-01\n- b status:: todo\n- c status:: done\n"),
        "tasks",
        StarterSource::File("notes/tasks.md"),
    );
    assert_eq!(
        entry,
        "\
tasks:
  source: notes/tasks.md
  fields:
    status: { type: select, options: [todo, done] }
    due: { type: date }
  views:
    - name: All
      type: table
    - name: Board
      type: board
      group_by: status
      card: [due]
"
    );
}

#[test]
fn a_database_entry_for_a_glob() {
    let entry = database_entry(&[], "my notes", StarterSource::Glob("notes/**/*.md"));
    assert_eq!(
        entry,
        "\"my notes\":\n  source: { glob: \"notes/**/*.md\" }\n  views:\n    - name: All\n      type: table\n"
    );
}

#[test]
fn an_added_database_loads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clate.yaml");
    let entry = database_entry(
        &items("- a status:: todo\n- b status:: todo\n"),
        "tasks",
        StarterSource::Glob("*.md"),
    );
    let text = add_database("version: 1\n# hello\ntheme: nord\n", &entry).unwrap();
    std::fs::write(&path, &text).unwrap();
    let loaded = config::load(&LoadOptions {
        config: Some(path),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    })
    .unwrap();
    assert!(loaded.config.databases["tasks"].source.is_glob());
    assert_eq!(loaded.config.databases["tasks"].views.len(), 2);
}
