//! Reading a file as a page: a file without tasks or fields opens that way,
//! and `r` switches any file between the page and the table.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use clate::app::{Action, App};
use clate::ui;
use clate_core::config::LoadOptions;
use jiff::civil::date;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

const README: &str = "\
# About

Some **bold** text, and [a link](https://example.com).

- A feature, described
  over two lines.
- Another

```
# code
```
";

fn open(markdown: &str, config: &str) -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.md"), markdown).unwrap();
    std::fs::write(dir.path().join("clate.yaml"), config).unwrap();
    let options = LoadOptions {
        markdown: Some(PathBuf::from("notes.md")),
        cwd: dir.path().to_path_buf(),
        ..LoadOptions::default()
    };
    let app = App::open(
        options,
        None,
        Some(Path::new("notes.md")),
        None,
        date(2026, 11, 28),
    )
    .unwrap();
    (dir, app)
}

fn screen(app: &App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui::render(app, frame)).unwrap();
    terminal.backend().to_string()
}

#[test]
fn a_file_without_tasks_or_fields_opens_as_a_page() {
    let (_dir, app) = open(README, "");
    assert!(app.page);
    let text = screen(&app, 60, 16);
    assert!(
        text.contains("About") && !text.contains("# About"),
        "{text}"
    );
    assert!(text.contains("Some bold text, and a link."), "{text}");
    assert!(text.contains("• A feature, described"), "{text}");
    assert!(text.contains("over two lines."), "{text}");
    assert!(text.contains("# code"), "code is shown as it is:\n{text}");
    assert!(text.contains("notes › page"), "{text}");
}

#[test]
fn r_switches_between_the_page_and_the_table() {
    let (_dir, mut app) = open(README, "");
    app.update(Action::TogglePage);
    assert!(!app.page);
    app.update(Action::TogglePage);
    assert!(app.page);

    // A file with tasks opens as the table, and can be read as a page too.
    let (_dir, mut app) = open("- [ ] a task\n", "");
    assert!(!app.page);
    app.update(Action::TogglePage);
    assert!(app.page);
}

#[test]
fn the_page_scrolls_and_opens_the_editor_where_it_is() {
    let long: String = (1..=50).map(|n| format!("line {n}\n")).collect();
    let (_dir, mut app) = open(&long, "");
    screen(&app, 40, 12);
    app.update(Action::MoveDown);
    assert_eq!(app.page_top, 1);
    app.update(Action::LastRow);
    assert!(app.page_top > 30 && app.page_top < 50, "{}", app.page_top);
    app.update(Action::MoveDown);
    let end = app.page_top;
    app.update(Action::MoveDown);
    assert_eq!(app.page_top, end, "it stops at the end");
    app.update(Action::FirstRow);
    assert_eq!(app.page_top, 0);
    app.update(Action::PageDown);
    assert!(app.page_top > 1);

    let top = app.page_top;
    app.update(Action::OpenFile);
    let external = app.take_external().unwrap();
    assert_eq!(external.line, top + 1, "the line at the top of the page");
}

#[test]
fn keys_for_rows_say_how_to_get_back_to_the_table() {
    let (_dir, mut app) = open(README, "");
    app.update(Action::NewItem);
    assert!(app.page);
    assert!(
        app.message
            .as_ref()
            .unwrap()
            .text
            .contains("r shows the table"),
        "{:?}",
        app.message
    );
}

#[test]
fn a_shows_the_list_items_as_rows_and_back() {
    let (_dir, mut app) = open(README, "");
    app.update(Action::ShowAllItems);
    assert!(!app.page);
    assert_eq!(app.rows.len(), 2);
    app.update(Action::ShowAllItems);
    assert!(app.page, "no rows again, so the page");
}

#[test]
fn code_tables_and_rules_are_drawn_without_their_marks() {
    let text = "---\ntitle: x\n---\n# Keys\n\n| Key | What |\n|---|---|\n| `q` | quit |\n\n***\n\n```sh\ncargo test\n```\n- [x] done\n- [ ] to do\n";
    let (_dir, mut app) = open(text, "");
    assert!(!app.page, "it has tasks, so it opens as the table");
    app.update(Action::TogglePage);
    let shown = screen(&app, 40, 14);
    assert!(shown.contains("Key │ What"), "{shown}");
    assert!(shown.contains("q   │ quit"), "{shown}");
    assert!(shown.contains("────┼─────"), "{shown}");
    assert!(shown.contains("│ cargo test"), "{shown}");
    assert!(
        shown.contains("☑ done") && shown.contains("☐ to do"),
        "{shown}"
    );
    assert!(
        shown.contains("──────────────────────"),
        "the rule:\n{shown}"
    );
    for hidden in ["```", "|---", "title: x", "***"] {
        assert!(!shown.contains(hidden), "{hidden} shows:\n{shown}");
    }
}
