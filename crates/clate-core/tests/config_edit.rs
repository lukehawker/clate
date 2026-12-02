//! Changing a config file's text: adding a database under `databases:`, or
//! a view to a database, keeping everything else, comments included, as it
//! was. Also filters and views written as YAML.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use clate_core::Document;
use clate_core::config::edit::{ViewEntry, add_database, add_view, file_database};
use clate_core::config::init::{StarterSource, database_entry};
use clate_core::config::{self, Filter, LoadOptions, ViewConfig};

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
  # Remove the # to set fields when you tick or untick an item (space):
  # when_done: { status: done, completed: today }
  # when_undone: { status: todo, completed: \"\" }
  # Remove the # to move ticked items under an Archive heading, and unticked ones back:
  # archive: Archive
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
        "\
\"my notes\":
  source: { glob: \"notes/**/*.md\" }
  # Remove the # to set fields when you tick or untick an item (space):
  # when_done: { status: done, completed: today }
  # when_undone: { status: todo, completed: \"\" }
  # Remove the # to move ticked items under an Archive heading, and unticked ones back:
  # archive: Archive
  views:
    - name: All
      type: table
"
    );
}

#[test]
fn the_commented_when_done_uses_the_files_own_field() {
    let entry = database_entry(
        &items("- a state:: open\n- b state:: open\n- c state:: Done\n"),
        "tasks",
        StarterSource::File("t.md"),
    );
    assert!(
        entry.contains("  # when_done: { state: Done, completed: today }\n"),
        "{entry}"
    );
    assert!(
        entry.contains("  # when_undone: { state: open, completed: \"\" }\n"),
        "{entry}"
    );

    // Taking out the # gives a config that loads.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clate.yaml");
    let uncommented = entry
        .replace("# when_", "when_")
        .replace("# archive", "archive");
    let text = add_database("", &uncommented).unwrap();
    std::fs::write(&path, &text).unwrap();
    let loaded = config::load(&LoadOptions {
        config: Some(path),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    })
    .unwrap();
    let db = &loaded.config.databases["tasks"];
    assert_eq!(db.when_done["state"], "Done");
    assert_eq!(db.when_undone["state"], "open");
    assert_eq!(db.when_undone["completed"], "");
    assert_eq!(db.archive.as_deref(), Some("Archive"));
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

// ---- a filter as text ------------------------------------------------------

fn filter(text: &str) -> Filter {
    Filter::parse_inline(text).unwrap()
}

#[test]
fn a_filter_is_written_on_one_line() {
    for (text, written) in [
        ("priority: high", "priority: high"),
        ("status: {not: done}", "status: { not: done }"),
        (
            "status: {not_in: [done, waiting]}, owner: {empty: false}",
            "status: { not_in: [done, waiting] }, owner: { empty: false }",
        ),
        (
            "due: {after: today, before: +7d}",
            "due: { after: today, before: +7d }",
        ),
        ("due: {before: yesterday}", "due: { before: -1d }"),
        ("due: {lt: 2026-12-01}", "due: { lt: 2026-12-01 }"),
        ("cost: {gt: 10.50}", "cost: { gt: 10.50 }"),
        ("done: true", "done: true"),
        ("status: in progress", "status: in progress"),
        (
            "any: [{priority: high}, {title: {contains: urgent}}]",
            "any: [{ priority: high }, { title: { contains: urgent } }]",
        ),
        ("none: {status: done}", "none: [{ status: done }]"),
        ("all: [{a: 1}, {b: 2}]", "all: [{ a: 1 }, { b: 2 }]"),
    ] {
        assert_eq!(filter(text).to_inline(), written, "{text}");
    }
}

#[test]
fn values_are_quoted_when_they_need_it() {
    for (text, written) in [
        (
            r#"title: {contains: "a, b"}"#,
            r#"title: { contains: "a, b" }"#,
        ),
        (r#"title: "x: y""#, r#"title: "x: y""#),
        (r#"title: "null""#, r#"title: "null""#),
        (r#"title: "~""#, r#"title: "~""#),
        (r#"title: """#, r#"title: """#),
        (r#"title: "say \"hi\"""#, r#"title: "say \"hi\"""#),
        (r##"title: "#tag""##, r##"title: "#tag""##),
        (r#"title: "- x""#, r#"title: "- x""#),
        (
            r#""due date": {before: +7d}"#,
            r#""due date": { before: +7d }"#,
        ),
    ] {
        assert_eq!(filter(text).to_inline(), written, "{text}");
    }
}

#[test]
fn a_written_filter_reads_back_the_same() {
    for text in [
        "priority: high, status: {not_in: [done, waiting]}",
        "due: {after: -2w, before: +1m}, owner: {empty: true}",
        "any: [{section: Website}, {none: [{title: {contains: \"a, b\"}}]}]",
        "cost: {gte: 3, lte: 7}",
        "tags: {in: [\"x y\", \"#z\", \"null\"]}",
        "title: {eq: \"x: y\", not: \"'q'\"}",
    ] {
        let f = filter(text);
        assert_eq!(Filter::parse_inline(&f.to_inline()).unwrap(), f, "{text}");
    }
}

#[test]
fn two_filters_together() {
    let both = filter("status: {not: done}").and(&filter("due: {before: +7d}"));
    assert_eq!(
        both.to_inline(),
        "status: { not: done }, due: { before: +7d }"
    );

    let same_field = filter("status: {not: done}").and(&filter("status: todo"));
    assert_eq!(
        same_field.to_inline(),
        "all: [{ status: { not: done } }, { status: todo }]",
        "a field can only be named once"
    );

    assert_eq!(Filter::default().and(&filter("a: 1")), filter("a: 1"));
    assert_eq!(filter("a: 1").and(&Filter::default()), filter("a: 1"));
}

// ---- a view as YAML --------------------------------------------------------

/// The config's defaults, and its views of a database `d`, from YAML.
fn views_of(yaml: &str) -> (config::Defaults, Vec<ViewConfig>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clate.yaml");
    std::fs::write(
        &path,
        format!("databases:\n  d:\n    source: t.md\n    views:\n{yaml}"),
    )
    .unwrap();
    let mut loaded = config::load(&LoadOptions {
        config: Some(path),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    })
    .unwrap();
    let db = loaded.config.databases.shift_remove("d").unwrap();
    (loaded.config.defaults, db.views)
}

#[test]
fn a_table_is_written_with_what_it_sets() {
    let (defaults, views) = views_of(
        "      - name: Urgent\n        columns: [title, due]\n        sort: [-priority, due]\n        filter: { priority: high, due: { before: +7d } }\n",
    );
    let entry = ViewEntry::new(&views[0], &defaults);
    assert_eq!(
        entry.block(),
        "\
name: Urgent
type: table
columns: [title, due]
sort: [-priority, due]
filter: { priority: high, due: { before: +7d } }
"
    );
    assert_eq!(
        entry.flow(),
        "{ name: Urgent, type: table, columns: [title, due], sort: [-priority, due], filter: { priority: high, due: { before: +7d } } }"
    );
}

#[test]
fn settings_left_at_their_defaults_are_left_out() {
    let (defaults, views) = views_of("      - name: All\n");
    assert_eq!(
        ViewEntry::new(&views[0], &defaults).block(),
        "name: All\ntype: table\n"
    );
    let (defaults, views) =
        views_of("      - name: Wide\n        max_column_width: 60\n        empty_cell: \"\"\n");
    assert_eq!(
        ViewEntry::new(&views[0], &defaults).block(),
        "name: Wide\ntype: table\nmax_column_width: 60\nempty_cell: \"\"\n"
    );
}

#[test]
fn a_board_is_written_with_its_group() {
    let (defaults, views) = views_of(
        "      - name: Board\n        type: board\n        group_by: status\n        card: [due]\n        column_width: 30\n        hide_empty_groups: true\n",
    );
    assert_eq!(
        ViewEntry::new(&views[0], &defaults).block(),
        "\
name: Board
type: board
group_by: status
card: [due]
hide_empty_groups: true
column_width: 30
"
    );
}

#[test]
fn names_are_quoted_when_they_need_it() {
    let (defaults, views) =
        views_of("      - name: \"Due: soon\"\n      - name: \"2026\"\n      - name: Due soon\n");
    let names: Vec<String> = views
        .iter()
        .map(|v| ViewEntry::new(v, &defaults).block())
        .collect();
    assert_eq!(
        names,
        [
            "name: \"Due: soon\"\ntype: table\n",
            "name: \"2026\"\ntype: table\n",
            "name: Due soon\ntype: table\n"
        ]
    );
}

// ---- adding a view ---------------------------------------------------------

fn urgent() -> ViewEntry {
    let (defaults, views) = views_of("      - name: Urgent\n        filter: { priority: high }\n");
    ViewEntry::new(&views[0], &defaults)
}

fn table(name: &str) -> ViewEntry {
    let (defaults, views) = views_of(&format!("      - name: {name}\n"));
    ViewEntry::new(&views[0], &defaults)
}

#[test]
fn a_view_goes_after_the_last_one_keeping_comments() {
    let text = "\
version: 1

databases:
  tasks:
    source: t.md   # the main one
    views:
      - name: All
      # the board
      - name: Board
        type: board
        group_by: status

  other:
    source: o.md
";
    assert_eq!(
        add_view(text, "tasks", &urgent(), &[]).unwrap(),
        "\
version: 1

databases:
  tasks:
    source: t.md   # the main one
    views:
      - name: All
      # the board
      - name: Board
        type: board
        group_by: status
      - name: Urgent
        type: table
        filter: { priority: high }

  other:
    source: o.md
"
    );
}

#[test]
fn a_view_goes_in_the_right_database() {
    let text = "\
databases:
  a:
    source: a.md
    views:
      - { name: All }
  tasks:
    views:
    - name: All
    source: t.md
keys:
  quit: q
";
    assert_eq!(
        add_view(text, "tasks", &urgent(), &[]).unwrap(),
        "\
databases:
  a:
    source: a.md
    views:
      - { name: All }
  tasks:
    views:
    - name: All
    - name: Urgent
      type: table
      filter: { priority: high }
    source: t.md
keys:
  quit: q
",
        "a list whose dashes line up with `views:`"
    );
}

#[test]
fn a_view_is_added_to_a_list_on_one_line() {
    assert_eq!(
        add_view(
            "databases:\n  tasks:\n    views: [{ name: All }]   # one\n",
            "tasks",
            &urgent(),
            &[]
        )
        .unwrap(),
        "databases:\n  tasks:\n    views: [{ name: All }, { name: Urgent, type: table, filter: { priority: high } }]   # one\n"
    );
    assert_eq!(
        add_view(
            "databases:\n  tasks:\n    views: []\n",
            "tasks",
            &urgent(),
            &[]
        )
        .unwrap(),
        "databases:\n  tasks:\n    views: [{ name: Urgent, type: table, filter: { priority: high } }]\n"
    );
}

#[test]
fn a_database_without_views_gets_its_views_and_the_new_one() {
    let text = "databases:\n  tasks:\n    source: t.md   # x\n\n  other:\n    source: o.md\n";
    assert_eq!(
        add_view(text, "tasks", &urgent(), &[table("Table")]).unwrap(),
        "\
databases:
  tasks:
    source: t.md   # x
    views:
      - name: Table
        type: table
      - name: Urgent
        type: table
        filter: { priority: high }

  other:
    source: o.md
"
    );
    assert_eq!(
        add_view("databases:\n  tasks:\n", "tasks", &table("A"), &[]).unwrap(),
        "databases:\n  tasks:\n    views:\n      - name: A\n        type: table\n",
        "a database with nothing in it"
    );
}

#[test]
fn quoted_names_and_line_endings() {
    assert_eq!(
        add_view(
            "databases:\r\n  \"my notes\":\r\n    views:\r\n      - name: All\r\n",
            "my notes",
            &table("B"),
            &[]
        )
        .unwrap(),
        "databases:\r\n  \"my notes\":\r\n    views:\r\n      - name: All\r\n      - name: B\r\n        type: table\r\n"
    );
    assert_eq!(
        add_view(
            "databases:\n  'it''s':\n    views:\n      - name: All\n",
            "it's",
            &table("B"),
            &[]
        )
        .unwrap(),
        "databases:\n  'it''s':\n    views:\n      - name: All\n      - name: B\n        type: table\n"
    );
}

#[test]
fn layouts_that_cant_be_added_to() {
    for (text, says) in [
        (
            "databases:\n  a:\n    source: a.md\n",
            "no database `tasks`",
        ),
        ("theme: nord\n", "no database `tasks`"),
        ("databases: { tasks: { source: t.md } }\n", "one line"),
        ("databases:\n  tasks: { source: t.md }\n", "one line"),
        (
            "databases:\n  tasks:\n    views: [\n      { name: All },\n    ]\n",
            "by hand",
        ),
        ("databases:\n  tasks:\n    views: *shared\n", "by hand"),
    ] {
        let error = add_view(text, "tasks", &urgent(), &[]).unwrap_err();
        assert!(error.contains(says), "{text}: {error}");
    }
}

#[test]
fn an_added_view_loads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clate.yaml");
    let text = add_view(
        "version: 1\ndatabases:\n  tasks:\n    source: t.md\n    views: [{ name: All }]\n",
        "tasks",
        &urgent(),
        &[],
    )
    .unwrap();
    std::fs::write(&path, &text).unwrap();
    let loaded = config::load(&LoadOptions {
        config: Some(path),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    })
    .unwrap();
    let views = &loaded.config.databases["tasks"].views;
    assert_eq!(views.len(), 2);
    assert_eq!(views[1].name(), "Urgent");
    assert_eq!(views[1].filter(), Some(&filter("priority: high")));
}

#[test]
fn a_database_for_a_file_with_its_views() {
    let entry = file_database("my notes", "notes/todo.md", &[table("Table"), urgent()]);
    assert_eq!(
        entry,
        "\
\"my notes\":
  source: notes/todo.md
  # Remove the # to set fields when you tick or untick an item (space):
  # when_done: { status: done, completed: today }
  # when_undone: { status: todo, completed: \"\" }
  # Remove the # to move ticked items under an Archive heading, and unticked ones back:
  # archive: Archive
  views:
    - name: Table
      type: table
    - name: Urgent
      type: table
      filter: { priority: high }
"
    );
    let text = add_database("version: 1\n", &entry).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clate.yaml");
    std::fs::write(&path, &text).unwrap();
    let loaded = config::load(&LoadOptions {
        config: Some(path),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    })
    .unwrap();
    assert_eq!(loaded.config.databases["my notes"].views.len(), 2);
}

// ---- a new config ----------------------------------------------------------

/// A config with its commented-out examples turned on: `# ` taken out of
/// every line that's a setting, not a sentence.
fn uncommented(text: &str) -> String {
    text.lines()
        .map(|line| match line.strip_prefix("# ") {
            Some(rest) if rest.starts_with(' ') || is_setting(rest) => rest,
            _ => line,
        })
        .map(|line| format!("{line}\n"))
        .collect()
}

/// Whether a line starts with a setting's name and a `:`.
fn is_setting(line: &str) -> bool {
    line.split_once(':').is_some_and(|(key, _)| {
        !key.is_empty() && key.chars().all(|c| c.is_ascii_lowercase() || c == '_')
    })
}

#[test]
fn a_new_configs_examples_all_load() {
    let text = config::init::NEW_CONFIG;
    let on = uncommented(text);
    assert!(on.contains("\ntheme: nord"), "{on}");
    assert!(on.contains("\ndatabases:\n  tasks:\n"), "{on}");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clate.yaml");
    std::fs::write(&path, &on).unwrap();
    let loaded = config::load(&LoadOptions {
        config: Some(path),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    })
    .unwrap();
    assert_eq!(loaded.config.theme, "nord");
    assert!(!loaded.config.editor.autosave);
    let db = &loaded.config.databases["tasks"];
    assert_eq!(db.views.len(), 2);
    assert_eq!(db.when_done["status"], "done");

    // As it is, it's only `version: 1`.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clate.yaml");
    std::fs::write(&path, text).unwrap();
    let loaded = config::load(&LoadOptions {
        config: Some(path),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    })
    .unwrap();
    assert!(loaded.config.databases.is_empty());
}

#[test]
fn a_database_goes_below_a_new_configs_examples() {
    let text = add_database(config::init::NEW_CONFIG, ENTRY).unwrap();
    assert!(
        text.ends_with("version: 1\n\ndatabases:\n  tasks:\n    source: t.md\n"),
        "{text}"
    );
    assert!(text.starts_with(config::init::NEW_CONFIG));
}
