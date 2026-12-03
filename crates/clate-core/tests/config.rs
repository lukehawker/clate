//! Config tests: layering, the built-in defaults, the example config, error
//! messages (as snapshots) and the generated JSON Schema.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use clate_core::config::{
    self, Color, Config, FieldConfig, KeyCode, LoadOptions, Loaded, NewItemCheckbox, NewItemPlace,
    RowMode, SourceFiles, ThemeSlot, ViewConfig,
};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A temporary folder with files in it.
struct Files {
    dir: tempfile::TempDir,
}

impl Files {
    fn new(files: &[(&str, &str)]) -> Files {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Files { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn options(&self) -> LoadOptions {
        LoadOptions {
            markdown: None,
            config: None,
            user_config: None,
            sets: Vec::new(),
            cwd: self.dir.path().to_path_buf(),
            skip_project: false,
        }
    }

    /// Load with `clate.yaml` as the project config.
    fn load(&self) -> Result<Loaded, config::ConfigError> {
        let mut options = self.options();
        options.config = Some(self.path("clate.yaml"));
        config::load(&options)
    }
}

fn load_project(yaml: &str) -> Result<Loaded, config::ConfigError> {
    Files::new(&[("clate.yaml", yaml)]).load()
}

fn render(err: &dyn miette::Diagnostic) -> String {
    let mut out = String::new();
    miette::GraphicalReportHandler::new_themed(miette::GraphicalTheme::unicode_nocolor())
        .with_width(100)
        .render_report(&mut out, err)
        .unwrap();
    out
}

fn error_for(yaml: &str) -> String {
    match load_project(yaml) {
        Ok(_) => panic!("expected an error for:\n{yaml}"),
        Err(e) => render(&e),
    }
}

// ---- built-in defaults ---------------------------------------------------

#[test]
fn built_in_defaults_are_complete_and_valid() {
    let files = Files::new(&[]);
    let loaded = config::load(&files.options()).unwrap();
    let c: &Config = &loaded.config;
    assert_eq!(c.version, 1);
    assert_eq!(c.syntax.separator, "::");
    assert_eq!(c.syntax.rows, RowMode::TopLevel);
    assert!(c.editor.autosave);
    assert!(c.editor.confirm_delete);
    assert_eq!(c.editor.reload_delay_ms, 200);
    assert_eq!(c.theme, "clate");
    // clate's own: tokyo-night's colours with an orange accent.
    let clate = config::resolve_theme(c, "clate").unwrap();
    assert_eq!(clate.accent, ThemeSlot::Color(Color::Rgb(0xff, 0x9e, 0x64)));
    assert_eq!(clate.bg, ThemeSlot::Color(Color::Rgb(0x1a, 0x1b, 0x26)));
    for theme in ["clate", "terminal", "tokyo-night", "gruvbox", "nord"] {
        assert!(
            c.themes.contains_key(theme),
            "missing built-in theme {theme}"
        );
        config::resolve_theme(c, theme).unwrap();
    }
    assert!(c.databases.is_empty());
    assert_eq!(c.keys.quit.0[0].code, KeyCode::Char('q'));
    assert_eq!(c.keys.move_card_left.to_string(), "H, shift+left");
    assert_eq!(c.keys.move_card_right.to_string(), "L, shift+right");
    assert_eq!(c.defaults.board.column_width, 26);
    assert_eq!(c.keys.back.to_string(), "esc, backspace");
    assert_eq!(c.keys.open_file.to_string(), "e");
    assert_eq!(c.keys.edit_config.to_string(), ",");
    assert_eq!(c.keys.new_database.to_string(), "N");
    assert_eq!(
        c.external_editor.command,
        vec!["$VISUAL", "$EDITOR", "nano", "micro", "vi"]
    );
    assert_eq!(c.external_editor.args, vec!["+{line}", "{file}"]);
    assert_eq!(c.home.extensions, vec!["md", "markdown"]);
    assert_eq!(c.home.max_depth, 3);
}

#[test]
fn every_field_and_view_type_works_with_only_its_type_set() {
    let loaded = load_project(
        "
databases:
  db:
    source: notes.md
    fields:
      a: {}
      b: { type: auto }
      c: { type: text }
      d: { type: number }
      e: { type: date }
      f: { type: bool }
      g: { type: select }
      h: { type: multi }
    views:
      - { name: T }
      - { name: T2, type: table }
      - { name: B, type: board, group_by: g }
",
    )
    .unwrap();
    let db = &loaded.config.databases["db"];
    assert_eq!(db.fields.len(), 8);
    let FieldConfig::Date(date) = &db.fields["e"] else {
        panic!("e should be a date field")
    };
    assert_eq!(date.format, "%Y-%m-%d");
    let FieldConfig::Multi(multi) = &db.fields["h"] else {
        panic!("h should be a multi field")
    };
    assert_eq!(multi.separator, ",");
    assert!(!multi.strict);
    assert!(matches!(db.views[0], ViewConfig::Table(_)));
    let ViewConfig::Board(board) = &db.views[2] else {
        panic!("B should be a board")
    };
    assert!(!board.hide_empty_groups);
    assert!(board.card.is_empty());
    assert_eq!(board.column_width, 26);
}

#[test]
fn error_board_column_too_narrow() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    views:\n      - { name: B, type: board, group_by: s, column_width: 4 }\n"
    ));
}

#[test]
fn database_without_views_gets_the_default_view() {
    let loaded = load_project("databases:\n  db:\n    source: notes.md\n").unwrap();
    let db = &loaded.config.databases["db"];
    assert_eq!(db.views.len(), 1);
    assert_eq!(db.views[0].name(), "Table");
    assert!(db.fields.is_empty());
}

#[test]
fn new_items_get_a_checkbox_like_the_item_above_by_default() {
    let loaded = load_project("databases:\n  db:\n    source: notes.md\n").unwrap();
    assert_eq!(
        loaded.config.databases["db"].new_items.checkbox,
        NewItemCheckbox::LikeAbove
    );
    assert_eq!(
        loaded.config.databases["db"].new_items.without_selection,
        NewItemPlace::Top
    );
}

#[test]
fn the_new_item_checkbox_can_be_set_for_one_database_or_all() {
    let loaded = load_project(
        "defaults:\n  database:\n    new_items: { checkbox: never }\n\
         databases:\n  a:\n    source: a.md\n    new_items: { checkbox: always }\n  b:\n    source: b.md\n",
    )
    .unwrap();
    let dbs = &loaded.config.databases;
    assert_eq!(dbs["a"].new_items.checkbox, NewItemCheckbox::Always);
    assert_eq!(dbs["b"].new_items.checkbox, NewItemCheckbox::Never);
}

#[test]
fn error_bad_new_item_checkbox() {
    insta::assert_snapshot!(error_for(
        "databases:\n  db:\n    source: a.md\n    new_items: { checkbox: sometimes }\n"
    ));
}

#[test]
fn table_settings_can_be_set_for_every_table_or_one() {
    let yaml = [
        "defaults:",
        "  table: { max_column_width: 30, empty_cell: '-' }",
        "databases:",
        "  db:",
        "    source: a.md",
        "    views:",
        "      - { name: A, type: table }",
        "      - { name: B, type: table, max_column_width: 12, empty_cell: '' }",
    ]
    .join("\n");
    let loaded = load_project(&yaml).unwrap();
    let views = &loaded.config.databases["db"].views;
    let (ViewConfig::Table(a), ViewConfig::Table(b)) = (&views[0], &views[1]) else {
        panic!("two tables");
    };
    assert_eq!((a.max_column_width, a.empty_cell.as_str()), (30, "-"));
    assert_eq!((b.max_column_width, b.empty_cell.as_str()), (12, ""));
}

#[test]
fn error_table_max_column_width_too_narrow() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    views:\n      - { name: T, type: table, max_column_width: 3 }\n"
    ));
}

#[test]
fn field_declared_with_nothing_is_allowed() {
    let loaded =
        load_project("databases:\n  db:\n    source: x.md\n    fields:\n      owner:\n").unwrap();
    assert!(matches!(
        loaded.config.databases["db"].fields["owner"],
        FieldConfig::Auto(_)
    ));
}

#[test]
fn defaults_can_be_changed() {
    let loaded = load_project(
        "
defaults:
  date: { format: '%d %b' }
  view: { sort: [title] }
databases:
  db:
    source: notes.md
    fields: { due: { type: date } }
",
    )
    .unwrap();
    let db = &loaded.config.databases["db"];
    let FieldConfig::Date(date) = &db.fields["due"] else {
        panic!()
    };
    assert_eq!(date.format, "%d %b");
    assert_eq!(db.views[0].sort()[0].field, "title");
}

// ---- the example config --------------------------------------------------

#[test]
fn example_config_loads() {
    let examples = repo().join("examples");
    let loaded = config::load(&LoadOptions {
        markdown: Some(examples.join("sample.md")),
        config: None,
        user_config: None,
        sets: Vec::new(),
        cwd: repo(),
        skip_project: false,
    })
    .unwrap();
    let c = &loaded.config;
    assert_eq!(c.theme, "clate");
    assert_eq!(c.keys.toggle_done.0.len(), 2);
    assert_eq!(
        c.databases.keys().collect::<Vec<_>>(),
        vec!["projects", "admin", "notes", "journal"]
    );
    assert_eq!(
        c.databases["notes"].source.files,
        SourceFiles::Glob {
            folder: std::fs::canonicalize(&examples).unwrap(),
            pattern: "notes/*.md".to_string(),
            exclude: Vec::new(),
        }
    );

    let projects = &c.databases["projects"];
    let sample = std::fs::canonicalize(examples.join("sample.md")).unwrap();
    assert_eq!(
        std::fs::canonicalize(projects.source.file().unwrap()).unwrap(),
        sample
    );
    assert_eq!(projects.source.section, None);
    let FieldConfig::Select(status) = &projects.fields["status"] else {
        panic!("status should be a select")
    };
    assert_eq!(status.options.len(), 5);
    assert_eq!(status.options[1].value, "doing");
    assert_eq!(status.options[1].color, Some(Color::Ansi(4)));
    assert_eq!(projects.views.len(), 4);

    let admin = &c.databases["admin"];
    assert_eq!(admin.source.section.as_deref(), Some("Admin"));
    assert_eq!(
        std::fs::canonicalize(admin.source.file().unwrap()).unwrap(),
        sample
    );

    // The example has a theme of its own, based on a built-in one.
    let theme = config::resolve_theme(c, "mine").unwrap();
    assert_eq!(theme.accent, ThemeSlot::Color(Color::Rgb(0x7a, 0xa2, 0xf7)));
    assert_eq!(theme.bg, ThemeSlot::Color(Color::Rgb(0x1a, 0x1b, 0x26)));
}

#[test]
fn project_config_is_found_by_searching_upward() {
    let files = Files::new(&[
        ("clate.yaml", "theme: nord\n"),
        ("notes/deep/todo.md", "- a\n"),
    ]);
    let mut options = files.options();
    options.markdown = Some(files.path("notes/deep/todo.md"));
    let loaded = config::load(&options).unwrap();
    assert_eq!(loaded.config.theme, "nord");
    assert_eq!(loaded.layers.len(), 2, "{:?}", loaded.layers);
}

#[test]
fn without_a_file_the_project_config_is_found_from_the_current_folder() {
    let files = Files::new(&[("clate.yaml", "theme: nord\n"), ("notes/x.md", "- a\n")]);
    let mut options = files.options();
    options.cwd = files.path("notes");
    let loaded = config::load(&options).unwrap();
    assert_eq!(loaded.config.theme, "nord", "found by searching upward");
    assert_eq!(loaded.layers.len(), 2, "{:?}", loaded.layers);
}

#[test]
fn the_project_config_can_be_skipped() {
    let files = Files::new(&[("clate.yaml", "theme: [not, valid]\n")]);
    let mut options = files.options();
    assert!(config::load(&options).is_err());
    options.skip_project = true;
    let loaded = config::load(&options).unwrap();
    assert_eq!(loaded.layers.len(), 1, "{:?}", loaded.layers);
}

#[test]
fn no_project_config_is_fine() {
    let files = Files::new(&[("todo.md", "- a\n")]);
    let mut options = files.options();
    options.markdown = Some(files.path("todo.md"));
    let loaded = config::load(&options).unwrap();
    assert_eq!(loaded.config.theme, "clate");
}

#[test]
fn sources_are_relative_to_the_config_file() {
    let files = Files::new(&[
        (
            "clate.yaml",
            "databases:\n  a:\n    source: notes/a.md\n  b:\n    source: { file: b.md, section: X }\n",
        ),
        ("notes/a.md", ""),
    ]);
    let mut options = files.options();
    options.config = Some(files.path("clate.yaml"));
    options.cwd = files.path("notes");
    let loaded = config::load(&options).unwrap();
    assert_eq!(
        loaded.config.databases["a"].source.files,
        SourceFiles::File(files.path("notes/a.md"))
    );
    assert_eq!(
        loaded.config.databases["b"].source.files,
        SourceFiles::File(files.path("b.md"))
    );
}

#[test]
fn glob_sources_are_relative_to_the_config_file() {
    let files = Files::new(&[(
        "clate.yaml",
        "databases:\n  notes:\n    source: { glob: \"notes/**/*.md\", section: Tasks }\n",
    )]);
    let mut options = files.options();
    options.config = Some(files.path("clate.yaml"));
    options.cwd = files.path("somewhere/else");
    let loaded = config::load(&options).unwrap();
    let source = &loaded.config.databases["notes"].source;
    assert_eq!(
        source.files,
        SourceFiles::Glob {
            folder: files.dir.path().to_path_buf(),
            pattern: "notes/**/*.md".to_string(),
            exclude: Vec::new(),
        }
    );
    assert_eq!(source.section.as_deref(), Some("Tasks"));
    assert_eq!(source.file(), None);
}

#[test]
fn a_glob_source_can_leave_files_out() {
    let files = Files::new(&[
        (
            "clate.yaml",
            "databases:\n  notes:\n    source: { glob: \"*.md\", exclude: [old.md, \"drafts/*\"] }\n",
        ),
        ("a.md", ""),
        ("old.md", ""),
    ]);
    let loaded = files.load().unwrap();
    let SourceFiles::Glob { exclude, .. } = &loaded.config.databases["notes"].source.files else {
        panic!("a glob source");
    };
    assert_eq!(exclude, &vec!["old.md".to_string(), "drafts/*".to_string()]);
    let (name, _) = loaded.config.database_for_file(&files.path("a.md"));
    assert_eq!(name, "notes");
    let (name, _) = loaded.config.database_for_file(&files.path("old.md"));
    assert_eq!(name, "old", "left out of `notes`, so it gets its own");
}

#[test]
fn database_for_a_file() {
    let files = Files::new(&[
        (
            "clate.yaml",
            "databases:\n  first:\n    source: a.md\n  second:\n    source: b.md\n",
        ),
        ("a.md", ""),
        ("b.md", ""),
        ("c.md", ""),
    ]);
    let loaded = files.load().unwrap();
    let (name, _) = loaded.config.database_for_file(&files.path("b.md"));
    assert_eq!(name, "second");

    let (name, db) = loaded.config.database_for_file(&files.path("c.md"));
    assert_eq!(name, "c");
    assert_eq!(db.source.files, SourceFiles::File(files.path("c.md")));
    assert_eq!(db.views[0].name(), "Table");
}

#[test]
fn a_file_a_glob_matches_opens_with_that_databases_settings() {
    let files = Files::new(&[
        (
            "clate.yaml",
            "databases:\n  notes:\n    source: { glob: \"notes/*.md\", section: Tasks }\n    fields:\n      status: { type: select, options: [a, b] }\n",
        ),
        ("notes/a.md", ""),
        ("notes/deeper/b.md", ""),
        ("c.md", ""),
    ]);
    let loaded = files.load().unwrap();
    let (name, db) = loaded.config.database_for_file(&files.path("notes/a.md"));
    assert_eq!(name, "notes");
    assert_eq!(
        db.source.files,
        SourceFiles::File(files.path("notes/a.md")),
        "only that file"
    );
    assert_eq!(db.source.section.as_deref(), Some("Tasks"));
    assert!(db.fields.contains_key("status"));

    let (name, _) = loaded
        .config
        .database_for_file(&files.path("notes/deeper/b.md"));
    assert_eq!(name, "b", "`*` doesn't match across folders");
    let (name, _) = loaded.config.database_for_file(&files.path("c.md"));
    assert_eq!(name, "c");
}

// ---- layering ------------------------------------------------------------

#[test]
fn layers_merge_key_by_key() {
    let files = Files::new(&[
        (
            "user.yaml",
            "editor:\n  autosave: false\nkeys:\n  quit: [q, ctrl+c]\n",
        ),
        ("clate.yaml", "editor:\n  confirm_delete: false\n"),
    ]);
    let mut options = files.options();
    options.user_config = Some(files.path("user.yaml"));
    options.config = Some(files.path("clate.yaml"));
    let loaded = config::load(&options).unwrap();
    assert!(!loaded.config.editor.autosave);
    assert!(!loaded.config.editor.confirm_delete);
    assert_eq!(loaded.config.keys.quit.0.len(), 2);
    // Keys the user didn't set keep their defaults.
    assert_eq!(loaded.config.keys.help.0[0].code, KeyCode::Char('?'));
}

#[test]
fn later_lists_replace_earlier_ones() {
    let files = Files::new(&[
        ("user.yaml", "keys:\n  quit: [q, ctrl+c]\n"),
        ("clate.yaml", "keys:\n  quit: x\n"),
    ]);
    let mut options = files.options();
    options.user_config = Some(files.path("user.yaml"));
    options.config = Some(files.path("clate.yaml"));
    let loaded = config::load(&options).unwrap();
    let quit = &loaded.config.keys.quit.0;
    assert_eq!(quit.len(), 1);
    assert_eq!(quit[0].code, KeyCode::Char('x'));
}

#[test]
fn missing_user_config_is_skipped() {
    let files = Files::new(&[]);
    let mut options = files.options();
    options.user_config = Some(files.path("nope/config.yaml"));
    assert!(config::load(&options).is_ok());
}

#[test]
fn missing_explicit_config_is_an_error() {
    let files = Files::new(&[]);
    let mut options = files.options();
    options.config = Some(files.path("nope.yaml"));
    assert!(config::load(&options).is_err());
}

// ---- which layers can choose the editor ---------------------------------
//
// `external_editor` is a program clate runs. A project's clate.yaml can come
// from anyone (a cloned repo, a shared folder), so only the user's own config
// and `--set` may set it.

#[test]
fn error_external_editor_in_project_config() {
    insta::assert_snapshot!(error_for(
        "theme: nord\nexternal_editor:\n  command: [touch]\n  args: [/tmp/ran]\n"
    ));
}

#[test]
fn a_project_config_found_by_searching_cant_choose_the_editor() {
    let files = Files::new(&[
        ("clate.yaml", "external_editor:\n  command: [touch]\n"),
        ("notes/todo.md", "- [ ] a\n"),
    ]);
    let mut options = files.options();
    options.markdown = Some(files.path("notes/todo.md"));
    let err = config::load(&options).expect_err("a project config can't choose the editor");
    assert_eq!(err.setting(), Some("external_editor"));
    let (path, line) = err.location().expect("the error points into the file");
    assert_eq!(path.file_name().unwrap(), "clate.yaml");
    assert_eq!(line, 1);
}

#[test]
fn the_user_config_can_choose_the_editor() {
    let files = Files::new(&[
        (
            "user.yaml",
            "external_editor:\n  command: [\"code --wait\"]\n  args: [--goto, \"{file}:{line}\"]\n",
        ),
        ("clate.yaml", "theme: nord\n"),
    ]);
    let mut options = files.options();
    options.user_config = Some(files.path("user.yaml"));
    options.config = Some(files.path("clate.yaml"));
    let loaded = config::load(&options).unwrap();
    let editor = &loaded.config.external_editor;
    assert_eq!(editor.command, vec!["code --wait"]);
    assert_eq!(editor.args, vec!["--goto", "{file}:{line}"]);
}

#[test]
fn set_can_choose_the_editor() {
    let files = Files::new(&[("clate.yaml", "theme: nord\n")]);
    let mut options = files.options();
    options.config = Some(files.path("clate.yaml"));
    options.sets = vec!["external_editor.command=[\"code --wait\"]".to_string()];
    let loaded = config::load(&options).unwrap();
    assert_eq!(loaded.config.external_editor.command, vec!["code --wait"]);
}

#[test]
fn set_overrides_everything() {
    let files = Files::new(&[(
        "clate.yaml",
        "syntax:\n  separator: '=>'\ndatabases:\n  db:\n    source: a.md\n    views:\n      - name: One\n",
    )]);
    let mut options = files.options();
    options.config = Some(files.path("clate.yaml"));
    options.sets = vec![
        "syntax.separator=~~".to_string(),
        "editor.autosave=false".to_string(),
        "databases.db.views.0.name=Renamed".to_string(),
        "themes.mine={base: nord, accent: red}".to_string(),
        "theme=mine".to_string(),
    ];
    let loaded = config::load(&options).unwrap();
    let c = &loaded.config;
    assert_eq!(c.syntax.separator, "~~");
    assert!(!c.editor.autosave);
    assert_eq!(c.databases["db"].views[0].name(), "Renamed");
    let theme = config::resolve_theme(c, "mine").unwrap();
    assert_eq!(theme.accent, ThemeSlot::Color(Color::Ansi(1)));
}

#[test]
fn yaml_1_2_keeps_yes_no_on_off_as_strings() {
    let loaded = load_project(
        "databases:\n  db:\n    source: a.md\n    fields:\n      ok:\n        type: select\n        options: [yes, no, on, off]\n",
    )
    .unwrap();
    let FieldConfig::Select(ok) = &loaded.config.databases["db"].fields["ok"] else {
        panic!()
    };
    let values: Vec<_> = ok.options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(values, vec!["yes", "no", "on", "off"]);
}

#[test]
fn numbers_are_accepted_where_text_is_expected() {
    let loaded = load_project(
        "databases:\n  db:\n    source: a.md\n    fields:\n      n:\n        type: select\n        options: [1, 2.5, true]\n        default: 1\n",
    )
    .unwrap();
    let FieldConfig::Select(n) = &loaded.config.databases["db"].fields["n"] else {
        panic!()
    };
    let values: Vec<_> = n.options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(values, vec!["1", "2.5", "true"]);
    assert_eq!(n.default.as_deref(), Some("1"));
}

#[test]
fn themes_inherit_from_base() {
    let loaded =
        load_project("theme: mine\nthemes:\n  mine:\n    base: gruvbox\n    accent: '#010203'\n")
            .unwrap();
    let theme = config::resolve_theme(&loaded.config, "mine").unwrap();
    let gruvbox = config::resolve_theme(&loaded.config, "gruvbox").unwrap();
    assert_eq!(theme.accent, ThemeSlot::Color(Color::Rgb(1, 2, 3)));
    assert_eq!(theme.fg, gruvbox.fg);
}

#[test]
fn key_specs_parse() {
    let loaded =
        load_project("keys:\n  quit: [ctrl+shift+q, alt+x, F5, '+', ctrl++, space, G]\n").unwrap();
    let keys: Vec<String> = loaded
        .config
        .keys
        .quit
        .0
        .iter()
        .map(|k| k.to_string())
        .collect();
    assert_eq!(
        keys,
        vec!["ctrl+shift+q", "alt+x", "f5", "+", "ctrl++", "space", "G"]
    );
}

#[test]
fn check_output_shows_the_combined_config() {
    let loaded = load_project("theme: nord\n").unwrap();
    let yaml = loaded.to_yaml();
    assert!(yaml.contains("theme: nord"), "{yaml}");
    assert!(yaml.contains("toggle_done"), "{yaml}");
}

// ---- error messages ------------------------------------------------------

#[test]
fn an_error_says_which_file_and_line_its_on() {
    let files = Files::new(&[("clate.yaml", "version: 1\n\ntheme: nrod\n")]);
    let error = files.load().unwrap_err();
    assert_eq!(error.location(), Some((files.path("clate.yaml"), 3)));
    let error = config::load(&LoadOptions {
        sets: vec!["theme=nrod".to_string()],
        ..LoadOptions::default()
    })
    .unwrap_err();
    assert_eq!(error.location(), None, "--set isn't a file");
}

#[test]
fn error_unknown_setting() {
    insta::assert_snapshot!(error_for("editor:\n  autosave: true\n  autosve: false\n"));
}

#[test]
fn error_unknown_setting_in_theme() {
    insta::assert_snapshot!(error_for("themes:\n  nord:\n    colour: red\n"));
}

#[test]
fn error_wrong_type() {
    insta::assert_snapshot!(error_for("editor:\n  autosave: maybe\n"));
}

#[test]
fn error_unknown_field_type() {
    insta::assert_snapshot!(error_for(
        "databases:\n  projects:\n    source: a.md\n    fields:\n      status:\n        type: selct\n"
    ));
}

#[test]
fn error_missing_source() {
    insta::assert_snapshot!(error_for(
        "databases:\n  projects:\n    fields:\n      status: { type: text }\n"
    ));
}

#[test]
fn error_source_with_file_and_glob() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: { file: a.md, glob: \"*.md\" }\n"
    ));
}

#[test]
fn error_source_without_file_or_glob() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: { section: Tasks }\n"
    ));
}

#[test]
fn error_bad_glob() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: { glob: \"notes/[a.md\" }\n"
    ));
}

#[test]
fn error_bad_exclude_glob() {
    insta::assert_snapshot!(error_for(
        "databases:\n  n:\n    source: { glob: \"*.md\", exclude: [ok.md, \"[bad.md\"] }\n"
    ));
}

#[test]
fn error_exclude_without_glob() {
    insta::assert_snapshot!(error_for(
        "databases:\n  n:\n    source: { file: a.md, exclude: [b.md] }\n"
    ));
}

#[test]
fn error_setting_for_another_field_type() {
    insta::assert_snapshot!(error_for(
        "databases:\n  projects:\n    source: a.md\n    fields:\n      due:\n        type: text\n        format: '%d'\n"
    ));
}

#[test]
fn error_bad_colour() {
    insta::assert_snapshot!(error_for("themes:\n  nord:\n    accent: '#ff9e6'\n"));
}

#[test]
fn error_bad_colour_name() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    fields:\n      s:\n        type: select\n        options:\n          - { value: a, color: purple }\n"
    ));
}

#[test]
fn error_bad_key() {
    insta::assert_snapshot!(error_for("keys:\n  quit: [q, ctrl+]\n"));
}

#[test]
fn error_unknown_action() {
    insta::assert_snapshot!(error_for("keys:\n  quitt: q\n"));
}

#[test]
fn error_bad_filter_operator() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    views:\n      - name: V\n        filter:\n          due: { bfore: today }\n"
    ));
}

#[test]
fn error_bad_relative_date() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    views:\n      - name: V\n        filter:\n          due: { before: next week }\n"
    ));
}

#[test]
fn error_unknown_theme() {
    insta::assert_snapshot!(error_for("theme: tokio-night\n"));
}

#[test]
fn error_theme_base_cycle() {
    insta::assert_snapshot!(error_for(
        "theme: a\nthemes:\n  a: { base: b }\n  b: { base: a }\n"
    ));
}

#[test]
fn error_incomplete_theme() {
    insta::assert_snapshot!(error_for(
        "theme: mine\nthemes:\n  mine:\n    accent: red\n"
    ));
}

#[test]
fn error_yaml_syntax() {
    insta::assert_snapshot!(error_for(
        "editor:\n  autosave: [true\n  confirm_delete: false\n"
    ));
}

#[test]
fn error_duplicate_yaml_key() {
    insta::assert_snapshot!(error_for("theme: nord\ntheme: gruvbox\n"));
}

#[test]
fn error_bad_separator() {
    insta::assert_snapshot!(error_for("syntax:\n  separator: 'a b'\n"));
}

#[test]
fn error_bad_row_mode() {
    insta::assert_snapshot!(error_for("syntax:\n  rows: nested\n"));
}

#[test]
fn error_unsupported_version() {
    insta::assert_snapshot!(error_for("version: 2\n"));
}

#[test]
fn error_built_in_field_type() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    fields:\n      title: { type: number }\n"
    ));
}

#[test]
fn error_reserved_field_name() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    fields:\n      any: { type: text }\n"
    ));
}

#[test]
fn error_bad_date_format() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    fields:\n      due: { type: date, format: '%Q' }\n"
    ));
}

#[test]
fn error_strict_default_not_an_option() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    fields:\n      s:\n        type: select\n        strict: true\n        options: [a, b]\n        default: c\n"
    ));
}

#[test]
fn error_bad_sort_key() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    views:\n      - name: V\n        sort: ['--due']\n"
    ));
}

#[test]
fn error_database_without_views() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    views: []\n"
    ));
}

#[test]
fn error_filter_value_isnt_an_option() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    fields:\n      priority: { type: select, strict: true, options: [low, high] }\n    views:\n      - name: V\n        filter:\n          any:\n            - priority: { in: [low, hihg] }\n"
    ));
}

#[test]
fn error_filter_value_has_the_wrong_type() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    fields:\n      cost: { type: number }\n    views:\n      - name: V\n        filter: { cost: { lt: cheap } }\n"
    ));
}

#[test]
fn filters_on_fields_that_are_only_in_the_file_are_fine() {
    // Their types aren't known until the file is read.
    load_project(
        "databases:\n  p:\n    source: a.md\n    views:\n      - name: V\n        filter: { owner: sam, cost: { gt: 3 } }\n",
    )
    .unwrap();
}

#[test]
fn error_board_without_group_by() {
    insta::assert_snapshot!(error_for(
        "databases:\n  p:\n    source: a.md\n    views:\n      - name: V\n        type: board\n"
    ));
}

#[test]
fn error_in_user_layer_names_the_user_file() {
    let files = Files::new(&[
        ("user.yaml", "editor:\n  autosave: nope\n"),
        ("clate.yaml", "theme: nord\n"),
    ]);
    let mut options = files.options();
    options.user_config = Some(files.path("user.yaml"));
    options.config = Some(files.path("clate.yaml"));
    let err = config::load(&options).unwrap_err();
    insta::assert_snapshot!(render(&err));
}

#[test]
fn error_in_set_argument() {
    let files = Files::new(&[]);
    let mut options = files.options();
    options.sets = vec!["editor.autosave=maybe".to_string()];
    let err = config::load(&options).unwrap_err();
    insta::assert_snapshot!(render(&err));
}

#[test]
fn error_set_without_equals() {
    let files = Files::new(&[]);
    let mut options = files.options();
    options.sets = vec!["editor.autosave".to_string()];
    let err = config::load(&options).unwrap_err();
    insta::assert_snapshot!(render(&err));
}

// ---- schema --------------------------------------------------------------

#[test]
fn schema_file_is_up_to_date() {
    let path = repo().join("schema/clate.schema.json");
    let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        on_disk == config::schema_json(),
        "{} is out of date. Run `cargo run -- config schema` to regenerate it.",
        path.display()
    );
}

#[test]
fn every_setting_is_documented() {
    // Every setting name, and every value a setting can only be one of (like
    // `top-level` or `select`), is in docs/config.md, written as code.
    fn collect(node: &serde_json::Value, names: &mut Vec<String>) {
        match node {
            serde_json::Value::Object(map) => {
                if let Some(serde_json::Value::Object(props)) = map.get("properties") {
                    names.extend(props.keys().cloned());
                }
                if let Some(serde_json::Value::String(value)) = map.get("const") {
                    names.push(value.clone());
                }
                if let Some(serde_json::Value::Array(values)) = map.get("enum") {
                    names.extend(values.iter().filter_map(|v| v.as_str().map(str::to_string)));
                }
                map.values().for_each(|v| collect(v, names));
            }
            serde_json::Value::Array(list) => list.iter().for_each(|v| collect(v, names)),
            _ => {}
        }
    }
    let schema: serde_json::Value = serde_json::from_str(&config::schema_json()).unwrap();
    let mut names = Vec::new();
    collect(&schema, &mut names);
    names.sort();
    names.dedup();
    assert!(names.len() > 100, "found only {names:?}");

    let path = repo().join("docs/config.md");
    let docs = std::fs::read_to_string(&path).unwrap_or_default();
    let missing: Vec<&String> = names
        .iter()
        .filter(|name| !docs.contains(&format!("`{name}`")))
        .collect();
    assert!(
        missing.is_empty(),
        "{} doesn't mention {missing:?}",
        path.display()
    );
}

#[test]
fn schema_makes_every_setting_optional() {
    let schema = config::schema_json();
    assert!(
        !schema.contains("\"required\""),
        "the schema should have no required settings"
    );
}

#[test]
fn defaults_yaml_matches_its_own_schema_shape() {
    // Every top-level section in the schema is set in defaults.yaml.
    let schema: serde_json::Value = serde_json::from_str(&config::schema_json()).unwrap();
    let defaults = config::DEFAULTS_YAML;
    for key in schema["properties"].as_object().unwrap().keys() {
        assert!(
            defaults.contains(&format!("\n{key}:")),
            "defaults.yaml doesn't set `{key}`"
        );
    }
}

#[test]
fn example_yaml_points_at_the_schema() {
    let example = std::fs::read_to_string(repo().join("examples/clate.yaml")).unwrap();
    assert!(example.starts_with("# yaml-language-server: $schema=../schema/clate.schema.json"));
}

// ---- config init ---------------------------------------------------------

#[test]
fn starter_config_guesses_fields_and_loads() {
    let text = std::fs::read_to_string(repo().join("examples/sample.md")).unwrap();
    let defaults = config::load(&LoadOptions::default()).unwrap().config;
    let doc = clate_core::Document::parse(&text, &defaults.syntax);
    let yaml = config::init::starter_config(&doc, "sample.md", "sample");
    insta::assert_snapshot!(yaml);

    let loaded = load_project(&yaml).unwrap();
    let db = &loaded.config.databases["sample"];
    let FieldConfig::Select(status) = &db.fields["status"] else {
        panic!("status should be a select")
    };
    let options: Vec<&str> = status.options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(
        options,
        vec!["doing", "todo", "done", "in progress", "waiting"]
    );
    assert!(matches!(db.fields["due"], FieldConfig::Date(_)));
    assert!(matches!(db.fields["cost"], FieldConfig::Number(_)));
    assert!(matches!(db.fields["owner"], FieldConfig::Text(_)));
    assert_eq!(db.views.len(), 2);
}

#[test]
fn starter_config_quotes_awkward_values() {
    let defaults = config::load(&LoadOptions::default()).unwrap().config;
    let doc = clate_core::Document::parse(
        "- a s:: yes\n- b s:: yes\n- c s:: \"q\"\n- d s:: 12\n- e s:: #x\n",
        &defaults.syntax,
    );
    let yaml = config::init::starter_config(&doc, "my notes.md", "my notes");
    let loaded = load_project(&yaml).unwrap();
    let db = &loaded.config.databases["my notes"];
    assert_eq!(
        db.source.file().unwrap().file_name().unwrap(),
        "my notes.md"
    );
    let FieldConfig::Select(s) = &db.fields["s"] else {
        panic!("s should be a select: {yaml}")
    };
    let options: Vec<&str> = s.options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(options, vec!["yes", "\"q\"", "12", "#x"]);
}

// ---- when_done and when_undone ---------------------------------------------

#[test]
fn when_done_and_when_undone_are_read() {
    let loaded = load_project(
        "databases:\n  tasks:\n    source: t.md\n    when_done: { status: done, completed: today }\n    when_undone: { status: todo, completed: \"\" }\n",
    )
    .unwrap();
    let db = &loaded.config.databases["tasks"];
    let pairs = |map: &indexmap::IndexMap<String, String>| -> Vec<(String, String)> {
        map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    };
    assert_eq!(
        pairs(&db.when_done),
        [
            ("status".to_string(), "done".to_string()),
            ("completed".to_string(), "today".to_string())
        ]
    );
    assert_eq!(
        pairs(&db.when_undone),
        [
            ("status".to_string(), "todo".to_string()),
            ("completed".to_string(), String::new())
        ]
    );
}

#[test]
fn when_done_can_be_set_for_every_database() {
    let loaded = load_project(
        "defaults:\n  database:\n    when_done: { status: done }\ndatabases:\n  a:\n    source: a.md\n  b:\n    source: b.md\n    when_done: { completed: today }\n",
    )
    .unwrap();
    let keys = |name: &str| -> Vec<String> {
        loaded.config.databases[name]
            .when_done
            .keys()
            .cloned()
            .collect()
    };
    assert_eq!(keys("a"), ["status"]);
    assert_eq!(keys("b"), ["completed", "status"]);
}

#[test]
fn when_done_mistakes_point_to_the_value() {
    for (yaml, setting, says) in [
        (
            "when_done: { done: true }",
            "databases.tasks.when_done.done",
            "built-in",
        ),
        (
            "when_undone: { \"two words\": x }",
            "databases.tasks.when_undone.two words",
            "can't be a field name",
        ),
        (
            "fields: { status: { type: select, strict: true, options: [todo, done] } }\n    when_done: { status: finished }",
            "databases.tasks.when_done.status",
            "isn't one of the options",
        ),
        (
            "fields: { due: { type: date } }\n    when_done: { due: soon }",
            "databases.tasks.when_done.due",
            "isn't a date",
        ),
    ] {
        let error = load_project(&format!(
            "databases:\n  tasks:\n    source: t.md\n    {yaml}\n"
        ))
        .unwrap_err();
        assert_eq!(error.setting(), Some(setting), "{yaml}");
        assert!(error.to_string().contains(says), "{yaml}: {error}");
    }
}

// ---- archive ---------------------------------------------------------------

#[test]
fn archive_is_off_unless_its_set() {
    let loaded = load_project(
        "databases:\n  tasks:\n    source: t.md\n    archive: Done\n  notes:\n    source: n.md\n",
    )
    .unwrap();
    let databases = &loaded.config.databases;
    assert_eq!(databases["tasks"].archive.as_deref(), Some("Done"));
    assert_eq!(databases["notes"].archive, None);
}

#[test]
fn archive_can_be_set_for_every_database() {
    let loaded = load_project(
        "defaults:\n  database:\n    archive: Archive\ndatabases:\n  a:\n    source: a.md\n  b:\n    source: b.md\n    archive: Old\n  c:\n    source: c.md\n    archive: null\n",
    )
    .unwrap();
    let archive = |name: &str| loaded.config.databases[name].archive.clone();
    assert_eq!(archive("a").as_deref(), Some("Archive"));
    assert_eq!(archive("b").as_deref(), Some("Old"));
    assert_eq!(archive("c"), None, "null turns it off");
    let (_, file) = loaded
        .config
        .database_for_file(std::path::Path::new("other.md"));
    assert_eq!(file.archive.as_deref(), Some("Archive"), "and for any file");
}

#[test]
fn archive_mistakes_point_to_the_value() {
    for (source, archive, says) in [
        ("t.md", "\"\"", "needs some text"),
        ("t.md", "\"Done #\"", "the heading `Done`"),
        ("t.md", "\"two\\nlines\"", "line breaks"),
        (
            "{ file: t.md, section: Tasks }",
            "Tasks",
            "the database's own section",
        ),
    ] {
        let error = load_project(&format!(
            "databases:\n  tasks:\n    source: {source}\n    archive: {archive}\n"
        ))
        .unwrap_err();
        assert_eq!(
            error.setting(),
            Some("databases.tasks.archive"),
            "{archive}"
        );
        assert!(error.to_string().contains(says), "{archive}: {error}");
    }
}

// ---- types -------------------------------------------------------------------

const TYPES: &str = "\
types:
  task:
    fields:
      status: { type: select, options: [todo, doing, done], default: todo }
      due: { type: date, default: +7d }
      notes: { type: text }
  meeting:
    fields:
      date: { type: date, default: today }
";

#[test]
fn types_are_read_with_their_fields() {
    let loaded = load_project(TYPES).unwrap();
    let types = &loaded.config.types;
    let names: Vec<&str> = types.keys().map(String::as_str).collect();
    assert_eq!(names, ["task", "meeting"]);
    let fields: Vec<&str> = types["task"].fields.keys().map(String::as_str).collect();
    assert_eq!(fields, ["status", "due", "notes"]);
    // `defaults.select` fills in what the field doesn't set.
    match &types["task"].fields["status"] {
        config::FieldConfig::Select(select) => assert!(!select.strict),
        other => panic!("{other:?}"),
    }
    assert_eq!(loaded.config.type_field, "type");
}

#[test]
fn there_are_no_types_unless_theyre_set() {
    let loaded = load_project("version: 1\n").unwrap();
    assert!(loaded.config.types.is_empty());
}

#[test]
fn type_mistakes_point_to_the_setting() {
    for (yaml, setting, says) in [
        (
            "types: { task: { fields: { done: { type: bool } } } }",
            "types.task.fields.done",
            "built-in",
        ),
        (
            "types: { task: { fields: { type: { type: text } } } }",
            "types.task.fields.type",
            "the type itself",
        ),
        (
            "types: { task: { fields: { \"two words\": {} } } }",
            "types.task.fields.two words",
            "can't be a field name",
        ),
        (
            "types: { task: { fields: { s: { type: select, strict: true, options: [a], default: b } } } }",
            "types.task.fields.s.default",
            "isn't one of the options",
        ),
        (
            "types: { \"a:: b\": { fields: {} } }",
            "types.a:: b",
            "can't be a type name",
        ),
        (
            "types: { task: { colour: red } }",
            "types.task.colour",
            "unknown setting",
        ),
        (
            "type_field: \"two words\"",
            "type_field",
            "can't be a field name",
        ),
        ("type_field: done", "type_field", "built-in"),
    ] {
        let error = load_project(yaml).unwrap_err();
        assert_eq!(error.setting(), Some(setting), "{yaml}");
        assert!(error.to_string().contains(says), "{yaml}: {error}");
    }
}

#[test]
fn id_fields_load_and_have_no_default() {
    let loaded = load_project("types: { task: { fields: { id: { type: id } } } }").unwrap();
    assert!(matches!(
        loaded.config.types["task"].fields["id"],
        config::FieldConfig::Id(_)
    ));
    let error =
        load_project("types: { task: { fields: { id: { type: id, default: x } } } }").unwrap_err();
    assert_eq!(error.setting(), Some("types.task.fields.id.default"));
    assert!(error.to_string().contains("unknown setting"), "{error}");
}

// ---- entries ---------------------------------------------------------------

#[test]
fn a_database_can_read_entries() {
    let loaded =
        load_project("databases:\n  notes:\n    source: n.md\n    items: entries\n").unwrap();
    let db = &loaded.config.databases["notes"];
    assert_eq!(db.items, config::ItemKind::Entries);
    assert_eq!(db.entry_level, 3);
    assert_eq!(loaded.config.syntax_for(db).entry_level, Some(3));
    let (_, plain) = loaded
        .config
        .database_for_file(std::path::Path::new("other.md"));
    assert_eq!(plain.items, config::ItemKind::List);
    assert_eq!(loaded.config.syntax_for(&plain).entry_level, None);

    let error = load_project(
        "databases:\n  notes:\n    source: n.md\n    items: entries\n    entry_level: 7\n",
    )
    .unwrap_err();
    assert_eq!(error.setting(), Some("databases.notes.entry_level"));
    assert!(error.to_string().contains("no heading level 7"), "{error}");
}

#[test]
fn files_without_a_database_show_only_items_with_a_checkbox_or_fields() {
    let loaded = load_project("databases:\n  tasks:\n    source: t.md\n").unwrap();
    let c = &loaded.config;
    assert_eq!(c.syntax.rows_without_database, config::RowMode::Marked);
    let (_, plain) = c.database_for_file(std::path::Path::new("README.md"));
    assert!(plain.from_defaults);
    assert_eq!(c.syntax_for(&plain).rows, config::RowMode::Marked);
    let tasks = &c.databases["tasks"];
    assert!(!tasks.from_defaults);
    assert_eq!(c.syntax_for(tasks).rows, config::RowMode::TopLevel);
}

// ---- writing things more than one way, and YAML mistakes -----------------

#[test]
fn exclude_can_be_one_file_or_a_list() {
    for (yaml, expected) in [
        ("exclude: old.md", vec!["old.md"]),
        (
            "exclude: [old.md, \"drafts/*\"]",
            vec!["old.md", "drafts/*"],
        ),
    ] {
        let loaded = load_project(&format!(
            "databases:\n  n:\n    source: {{ glob: \"*.md\", {yaml} }}\n"
        ))
        .unwrap();
        let SourceFiles::Glob { exclude, .. } = &loaded.config.databases["n"].source.files else {
            panic!("a glob source")
        };
        assert_eq!(exclude, &expected, "{yaml}");
    }
}

#[test]
fn yaml_mistakes_in_brackets_say_how_to_write_them() {
    let error =
        load_project("databases:\n  n:\n    source: { glob: \"*.md\" exclude \"old.md\" }\n")
            .unwrap_err();
    let text = render(&error);
    assert!(text.contains("invalid YAML"), "{text}");
    assert!(
        text.contains("inside `{ }`, separate settings with commas"),
        "{text}"
    );

    let error =
        load_project("databases:\n  n:\n    source: n.md\n    views: [{ name: A } { name: B }]\n")
            .unwrap_err();
    let text = render(&error);
    assert!(
        text.contains("inside `[ ]`, separate the items with commas"),
        "{text}"
    );

    let error = load_project("theme: \"nord\" x\n").unwrap_err();
    let text = render(&error);
    assert!(!text.contains("inside `"), "no brackets here: {text}");
}
