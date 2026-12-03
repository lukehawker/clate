//! Screen tests: the app drawn on a test backend, compared with snapshots.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use clate::app::{Action, App, InputEdit};
use clate::ui;
use clate::ui::board::fit_cards;
use clate::ui::input::wrap;
use clate::ui::table::{fit, visible_columns};
use clate_core::config::LoadOptions;
use jiff::civil::date;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::Color;
use ratatui::text::Span;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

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
        date(2026, 11, 28),
    )
    .unwrap()
}

fn draw(app: &App, width: u16, height: u16) -> Terminal<TestBackend> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui::render(app, frame)).unwrap();
    terminal
}

fn screen(app: &App, width: u16, height: u16) -> String {
    draw(app, width, height).backend().to_string()
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.update(Action::Input(InputEdit::Char(c)));
    }
}

/// An app for `markdown` in `todo.md`, with `config` as its clate.yaml, in
/// a temporary folder that lives as long as the app is needed.
fn app_for(markdown: &str, config: &str) -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("todo.md"), markdown).unwrap();
    std::fs::write(dir.path().join("clate.yaml"), config).unwrap();
    let options = LoadOptions {
        markdown: Some(PathBuf::from("todo.md")),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    };
    let app = App::open(
        options,
        None,
        Some(Path::new("todo.md")),
        None,
        date(2026, 11, 28),
    )
    .unwrap();
    (dir, app)
}

const LONG_NOTES: &str = "\
- [ ] Short status:: todo
- [ ] Write the long report status:: doing notes:: a note far too long to show in full in a table column
";

const TABLE: &str = "databases:\n  db:\n    source: todo.md\n    views:\n      - { name: All, type: table, max_column_width: 24 }\n";

#[test]
fn the_edit_bar_shows_suggestions() {
    let markdown = "- a p:: Med\n- b p:: Low\n- c p:: med\n- d\n";
    let (_dir, mut app) = app_for(markdown, "databases:\n  db:\n    source: todo.md\n");
    draw(&app, 60, 9);
    app.update(Action::LastRow);
    let p = app.columns().iter().position(|c| c == "p").unwrap();
    for _ in 0..p {
        app.update(Action::MoveRight);
    }
    app.update(Action::Edit);
    insta::assert_snapshot!("suggestions", screen(&app, 60, 9));
    app.update(Action::Complete);
    insta::assert_snapshot!("suggestions_after_tab", screen(&app, 60, 9));
}

#[test]
fn long_values_are_cut_at_the_max_column_width() {
    let (_dir, mut app) = app_for(LONG_NOTES, TABLE);
    draw(&app, 90, 6);
    app.update(Action::LastRow);
    insta::assert_snapshot!(screen(&app, 90, 6));
}

#[test]
fn the_selected_rows_empty_cells_are_marked() {
    let (_dir, app) = app_for(LONG_NOTES, TABLE);
    // The first row has no notes, and is selected.
    insta::assert_snapshot!(screen(&app, 90, 6));
}

#[test]
fn expand_shows_a_cells_whole_value() {
    let (_dir, mut app) = app_for(LONG_NOTES, TABLE);
    draw(&app, 60, 12);
    app.update(Action::LastRow);
    let notes = app.columns().iter().position(|c| c == "notes").unwrap();
    for _ in 0..notes {
        app.update(Action::MoveRight);
    }
    app.update(Action::Expand);
    insta::assert_snapshot!(screen(&app, 60, 12));
    app.update(Action::Cancel);
    assert_eq!(app.mode, clate::app::Mode::Normal);
}

#[test]
fn table_view() {
    let app = example();
    insta::assert_snapshot!(screen(&app, 90, 14));
}

#[test]
fn narrow_screen_scrolls_to_the_selected_column() {
    let mut app = example();
    insta::assert_snapshot!("narrow_first_column", screen(&app, 50, 8));
    for _ in 0..3 {
        app.update(Action::MoveRight);
    }
    insta::assert_snapshot!("narrow_fourth_column", screen(&app, 50, 8));
}

#[test]
fn short_screen_scrolls_to_the_selected_row() {
    let mut app = example();
    draw(&app, 90, 8);
    app.update(Action::LastRow);
    insta::assert_snapshot!(screen(&app, 90, 8));
}

#[test]
fn filter_bar() {
    let mut app = example();
    app.update(Action::Filter);
    type_text(&mut app, "status: todo");
    insta::assert_snapshot!("filter_bar_valid", screen(&app, 90, 10));
    type_text(&mut app, ", due: {bfore: today}");
    insta::assert_snapshot!("filter_bar_invalid", screen(&app, 90, 10));
}

#[test]
fn filter_errors_wrap_on_a_narrow_screen() {
    let mut app = example();
    app.update(Action::Filter);
    type_text(&mut app, "due: {bfore: today}");
    insta::assert_snapshot!("narrow_filter_error", screen(&app, 44, 12));
    app.update(Action::Cancel);
    app.update(Action::Filter);
    type_text(&mut app, "priority: lw");
    insta::assert_snapshot!("narrow_filter_not_an_option", screen(&app, 44, 12));
}

#[test]
fn no_rows_match() {
    let mut app = example();
    app.update(Action::Filter);
    type_text(&mut app, "status: nothing-like-this");
    app.update(Action::Confirm);
    insta::assert_snapshot!(screen(&app, 70, 8));
}

#[test]
fn view_picker() {
    let mut app = example();
    app.update(Action::PickView);
    app.update(Action::MoveDown);
    insta::assert_snapshot!(screen(&app, 70, 14));
}

#[test]
fn sort_picker_and_sorted_header() {
    let mut app = example();
    app.update(Action::Sort);
    insta::assert_snapshot!("sort_picker", screen(&app, 70, 16));
    for _ in 0..5 {
        app.update(Action::MoveDown);
    }
    app.update(Action::Confirm);
    insta::assert_snapshot!("sorted_by_due", screen(&app, 90, 8));
}

#[test]
fn column_picker() {
    let mut app = example();
    app.update(Action::Columns);
    insta::assert_snapshot!(screen(&app, 70, 16));
}

#[test]
fn help() {
    let mut app = example();
    app.update(Action::Help);
    insta::assert_snapshot!(screen(&app, 70, 40));
}

#[test]
fn help_on_a_small_screen_says_theres_more() {
    let mut app = example();
    app.update(Action::Help);
    // Too narrow for the config names, and too short for the whole list.
    insta::assert_snapshot!("help_small_top", screen(&app, 44, 16));
    for _ in 0..100 {
        app.update(Action::MoveDown);
        draw(&app, 44, 16);
    }
    insta::assert_snapshot!("help_small_bottom", screen(&app, 44, 16));
    // Scrolling past the end doesn't count, so one step up moves.
    let bottom = screen(&app, 44, 16);
    app.update(Action::MoveUp);
    assert_ne!(screen(&app, 44, 16), bottom);
}

#[test]
fn help_lists_every_key_a_board_has() {
    let mut app = example();
    app.update(Action::NextView);
    let listed: Vec<Action> = ui::app_help(&app)
        .into_iter()
        .flat_map(|section| section.actions.into_iter().map(|(action, _)| action))
        .collect();
    for (name, action, _) in app.keymap.entries() {
        // These work in pop-ups and text inputs, the help itself, on the
        // start screen, and in tables.
        if matches!(
            action,
            Action::Confirm
                | Action::Cancel
                | Action::Help
                | Action::NewDatabase
                | Action::Expand
                | Action::Complete
        ) {
            continue;
        }
        assert!(listed.contains(action), "{name} isn't in the help");
    }
}

#[test]
fn help_for_a_table_leaves_out_moving_cards() {
    let app = example();
    let listed: Vec<Action> = ui::app_help(&app)
        .into_iter()
        .flat_map(|section| section.actions.into_iter().map(|(action, _)| action))
        .collect();
    assert!(!listed.contains(&Action::MoveCardLeft));
    assert!(!listed.contains(&Action::MoveCardRight));
    assert!(listed.contains(&Action::Expand), "a table has expand");
}

#[test]
fn board_view() {
    let mut app = example();
    app.update(Action::NextView);
    insta::assert_snapshot!(screen(&app, 90, 16));
}

#[test]
fn board_scrolls_sideways_to_the_selected_column() {
    let mut app = example();
    app.update(Action::NextView);
    for _ in 0..4 {
        app.update(Action::MoveRight);
    }
    insta::assert_snapshot!(screen(&app, 60, 12));
}

#[test]
fn board_columns_say_when_cards_are_cut_off() {
    let mut app = example();
    app.update(Action::NextView);
    insta::assert_snapshot!("board_short_top", screen(&app, 80, 9));
    app.update(Action::LastRow);
    insta::assert_snapshot!("board_short_bottom", screen(&app, 80, 9));
}

#[test]
fn board_card_field_list() {
    let mut app = example();
    app.update(Action::NextView);
    app.update(Action::Edit);
    insta::assert_snapshot!(screen(&app, 70, 16));
}

#[test]
fn start_screen() {
    use clate::session::{Screen, Session};
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in [
        (
            "clate.yaml",
            "theme: nord\ndatabases:\n  tasks:\n    source: todo.md\n  admin:\n    source: { file: todo.md, section: Admin }\n",
        ),
        ("todo.md", "- a\n- b\n## Admin\n- c\n"),
        ("notes/ideas.md", "- [ ] x\n"),
        ("README.md", "Nothing here.\n"),
    ] {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let options = LoadOptions {
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    };
    let mut session = Session::home(options, date(2026, 11, 28)).unwrap();
    if let Screen::Home(home) = &mut session.screen {
        // The folder is a temporary one; show a steady name instead.
        home.place = "~/notes".to_string();
    }
    let draw_at = |session: &Session, height: u16| {
        let mut terminal = Terminal::new(TestBackend::new(70, height)).unwrap();
        terminal
            .draw(|frame| ui::render_session(session, frame))
            .unwrap();
        terminal.backend().to_string()
    };
    let draw = |session: &Session| draw_at(session, 14);
    insta::assert_snapshot!("start_screen", draw(&session));
    session.update(Action::Help);
    insta::assert_snapshot!("start_screen_help", draw_at(&session, 24));
    session.update(Action::Cancel);
    session.update(Action::Filter);
    type_text_session(&mut session, "idea");
    insta::assert_snapshot!("start_screen_filtered", draw(&session));
}

fn type_text_session(session: &mut clate::session::Session, text: &str) {
    for c in text.chars() {
        session.update(Action::Input(InputEdit::Char(c)));
    }
}

#[test]
fn cards_that_fit() {
    // Three cards of two lines in 7 lines: two fit, with a line for "↓ more".
    assert_eq!(fit_cards(&[2, 2, 2], None, 7), (0, 2));
    assert_eq!(fit_cards(&[2, 2, 2], None, 8), (0, 3));
    // Scrolled to the last card, with a line for "↑ more".
    assert_eq!(fit_cards(&[2, 2, 2], Some(2), 7), (1, 3));
    // A card that doesn't fit is still shown.
    assert_eq!(fit_cards(&[10], Some(0), 3), (0, 1));
    assert_eq!(fit_cards(&[], None, 3), (0, 0));
}

#[test]
fn config_error_pop_up() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("todo.md"), "- a\n").unwrap();
    std::fs::write(dir.path().join("clate.yaml"), "theme: nord\n").unwrap();
    let options = LoadOptions {
        markdown: Some(PathBuf::from("todo.md")),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    };
    let mut app = App::open(
        options,
        None,
        Some(Path::new("todo.md")),
        None,
        date(2026, 11, 28),
    )
    .unwrap();
    let config = dir.path().join("clate.yaml");
    std::fs::write(&config, "theme: nrod\n").unwrap();
    app.update(Action::FilesChanged(vec![config]));
    insta::assert_snapshot!(screen(&app, 80, 16));
}

#[test]
fn config_errors_fit_a_narrow_screen() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("todo.md"), "- a\n").unwrap();
    std::fs::write(dir.path().join("clate.yaml"), "theme: nord\n").unwrap();
    let options = LoadOptions {
        markdown: Some(PathBuf::from("todo.md")),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    };
    let mut app = App::open(
        options,
        None,
        Some(Path::new("todo.md")),
        None,
        date(2026, 11, 28),
    )
    .unwrap();
    let config = dir.path().join("clate.yaml");
    std::fs::write(
        &config,
        "theme: tokyo-nite   # a comment long enough to go past the edge\n",
    )
    .unwrap();
    app.update(Action::FilesChanged(vec![config]));
    insta::assert_snapshot!(screen(&app, 50, 18));
}

#[test]
fn edit_bar_shows_what_a_date_will_be_written_as() {
    let mut app = example();
    // Redesign landing page's `due`, the fourth column.
    for _ in 0..3 {
        app.update(Action::MoveRight);
    }
    app.update(Action::Edit);
    for _ in 0..10 {
        app.update(Action::Input(InputEdit::Backspace));
    }
    type_text(&mut app, "+1w");
    insta::assert_snapshot!("edit_bar_date", screen(&app, 90, 10));
    type_text(&mut app, "x");
    insta::assert_snapshot!("edit_bar_bad_date", screen(&app, 60, 12));
}

#[test]
fn select_values_are_chosen_from_a_list_in_their_colours() {
    let mut app = example();
    app.update(Action::MoveRight);
    app.update(Action::Edit);
    let terminal = draw(&app, 70, 16);
    insta::assert_snapshot!(terminal.backend().to_string());
    // `waiting` is yellow in the example config.
    let buffer = terminal.backend().buffer();
    let (x, y) = (0..16u16)
        .find_map(|y| {
            let row: String = (0..70)
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect();
            row.find("waiting")
                .map(|i| (u16::try_from(row[..i].chars().count()).unwrap(), y))
        })
        .unwrap();
    assert_eq!(buffer[(x, y)].fg, Color::Yellow);
}

#[test]
fn section_list() {
    let mut app = example();
    // Redesign landing page's `section`, the fifth column.
    for _ in 0..4 {
        app.update(Action::MoveRight);
    }
    app.update(Action::Edit);
    insta::assert_snapshot!(screen(&app, 70, 14));
}

#[test]
fn delete_prompt() {
    let mut app = example();
    app.update(Action::DeleteItem);
    insta::assert_snapshot!(screen(&app, 70, 12));
}

#[test]
fn unsaved_edits_are_marked() {
    // The example has autosave off.
    let mut app = example();
    app.update(Action::ToggleDone);
    insta::assert_snapshot!(screen(&app, 90, 8));
}

#[test]
fn select_values_use_their_colours() {
    let app = example();
    let terminal = draw(&app, 90, 14);
    let buffer = terminal.backend().buffer();
    // Row 3 of the screen is the first row: "Redesign landing page", status
    // `doing`, which is blue in the example config.
    let row: String = (0..90)
        .map(|x| buffer[(x, 3)].symbol().to_string())
        .collect();
    let x = u16::try_from(row.find("doing").unwrap()).unwrap();
    assert_eq!(buffer[(x, 3)].fg, Color::Blue);
    // The selected row has the theme's selection background (clate's).
    assert_eq!(buffer[(0, 3)].bg, Color::Rgb(0x28, 0x34, 0x57));
    // Other rows have the theme's background.
    assert_eq!(buffer[(0, 4)].bg, Color::Rgb(0x1a, 0x1b, 0x26));
}

#[test]
fn columns_that_fit() {
    // Everything fits.
    assert_eq!(
        visible_columns(&[5, 5, 5], 0, 20),
        vec![(0, 5), (1, 5), (2, 5)]
    );
    // Only the first two fit.
    assert_eq!(visible_columns(&[5, 5, 5], 0, 12), vec![(0, 5), (1, 5)]);
    // Scrolls as little as needed to show the selected column.
    assert_eq!(visible_columns(&[5, 5, 5, 5], 3, 12), vec![(2, 5), (3, 5)]);
    // A column wider than the screen is cut.
    assert_eq!(visible_columns(&[30, 5], 0, 10), vec![(0, 10)]);
    assert!(visible_columns(&[], 0, 10).is_empty());
}

#[test]
fn text_is_cut_with_an_ellipsis() {
    let text = |spans: Vec<Span>| {
        spans
            .iter()
            .map(|s| s.content.to_string())
            .collect::<String>()
    };
    assert_eq!(text(fit(vec![Span::raw("hello")], 10)), "hello");
    assert_eq!(text(fit(vec![Span::raw("hello world")], 6)), "hello…");
    assert_eq!(
        text(fit(vec![Span::raw("ab"), Span::raw("cdef")], 4)),
        "abc…"
    );
    assert_eq!(text(fit(vec![Span::raw("日本語")], 5)), "日本…");
    assert_eq!(text(fit(vec![Span::raw("x")], 0)), "");
}

#[test]
fn text_wraps_between_words() {
    assert_eq!(wrap("one two three", 7), vec!["one two", "three"]);
    assert_eq!(wrap("one two three", 20), vec!["one two three"]);
    assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
    assert_eq!(wrap("a\nb", 10), vec!["a", "b"]);
    assert_eq!(wrap("日本語 です", 6), vec!["日本語", "です"]);
    assert_eq!(wrap("", 5), vec![""]);
    assert_eq!(wrap("x y", 0), vec!["x", "y"]);
}

#[test]
fn watcher_reports_new_files_in_watched_folders() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("notes/deeper")).unwrap();
    let (tx, rx) = mpsc::channel();
    let _watcher = clate::watch::watch(
        &[],
        &[dir.path().to_path_buf()],
        Duration::from_millis(50),
        move |paths| {
            let _ = tx.send(paths);
        },
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    std::fs::write(dir.path().join("notes/deeper/new.md"), "- x\n").unwrap();
    // The folders being made may be reported first.
    let found = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(10)).ok())
        .take(10)
        .any(|changed| changed.iter().any(|p| p.ends_with("notes/deeper/new.md")));
    assert!(found, "the new file is reported");
}

#[test]
fn watcher_reports_changed_files() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("todo.md");
    let other = dir.path().join("other.md");
    std::fs::write(&file, "- a\n").unwrap();
    let (tx, rx) = mpsc::channel();
    let _watcher = clate::watch::watch(
        std::slice::from_ref(&file),
        &[],
        Duration::from_millis(50),
        move |paths| {
            let _ = tx.send(paths);
        },
    )
    .unwrap();
    // Give the watcher a moment to start.
    std::thread::sleep(Duration::from_millis(300));
    std::fs::write(&other, "- x\n").unwrap();
    std::fs::write(&file, "- b\n").unwrap();
    let changed = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("a change is reported");
    assert_eq!(
        changed,
        vec![file],
        "only watched files are reported, as given"
    );
}

// ---- files that no database is set up for --------------------------------------

#[test]
fn titles_show_their_formatting_without_the_marks() {
    let (_dir, app) = app_for(
        "- [ ] **Fix** the [booking form](https://example.com) `now`\n  more about it\n- [ ] ~~old~~ task\n",
        "",
    );
    let text = screen(&app, 60, 6);
    assert!(text.contains("Fix the booking form now ¶"), "{text}");
    assert!(text.contains("old task"), "{text}");
    assert!(
        !text.contains("**") && !text.contains("~~") && !text.contains("]("),
        "{text}"
    );
}

#[test]
fn a_file_without_tasks_or_fields_says_so_and_can_show_every_item() {
    let (_dir, mut app) = app_for("# About\n\n- **A feature.** Some prose\n- Another\n", "");
    assert!(app.rows.is_empty());
    assert!(app.page, "it opens as a page to read");
    app.update(Action::TogglePage);
    let text = screen(&app, 100, 5);
    assert!(
        text.contains(
            "No tasks or items with fields here. A shows every list item, and r reads the file."
        ),
        "{text}"
    );

    app.update(Action::ShowAllItems);
    assert_eq!(app.rows.len(), 2);
    assert_eq!(
        app.message.as_ref().unwrap().text,
        "Showing every list item. A shows only tasks and items with fields again."
    );
    app.update(Action::ShowAllItems);
    assert!(app.rows.is_empty());
}

#[test]
fn a_set_up_database_keeps_its_own_rows() {
    let (_dir, mut app) = app_for("- plain\n", "databases:\n  todo:\n    source: todo.md\n");
    assert_eq!(app.rows.len(), 1, "`syntax.rows` is top-level");
    app.update(Action::ShowAllItems);
    assert_eq!(app.rows.len(), 1);
    assert!(app.message.as_ref().unwrap().text.contains("`syntax.rows`"));
}
