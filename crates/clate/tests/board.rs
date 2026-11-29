//! Board tests: columns, moving around, moving cards between columns, and
//! editing cards. Each test works on its own copy of a project.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use clate::app::{Action, App, InputEdit, Mode, PickerKind};
use clate_core::config::LoadOptions;
use jiff::civil::{Date, date};

const TODAY: Date = date(2026, 11, 28);

const MARKDOWN: &str = "\
# Tasks

- [ ] Write report status:: todo priority:: high
- [ ] Fix tap status:: todo
- [ ] Plan trip status:: doing tags:: home, work
- [x] Send invoice status:: done
- No status yet
";

const CONFIG: &str = "\
databases:
  tasks:
    source: todo.md
    fields:
      status: { type: select, options: [todo, doing, done], default: todo }
      priority: { type: select, strict: true, options: [low, medium, high] }
      tags: { type: multi, options: [home, work, garden] }
    views:
      - { name: Status, type: board, group_by: status, card: [priority] }
      - { name: Tags, type: board, group_by: tags }
      - { name: Done, type: board, group_by: done }
      - { name: Busy, type: board, group_by: status, hide_empty_groups: true }
      - { name: Table }
";

struct Project {
    dir: tempfile::TempDir,
    app: App,
}

impl Project {
    fn new() -> Project {
        Project::from(MARKDOWN, CONFIG)
    }

    fn from(markdown: &str, config: &str) -> Project {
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

    /// Open a view by name.
    fn view(name: &str) -> Project {
        let mut p = Project::new();
        while p.app.current_view().unwrap().name() != name {
            p.press(Action::NextView);
        }
        p
    }

    fn file(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("todo.md")).unwrap()
    }

    fn press(&mut self, action: Action) {
        self.app.update(action);
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.app.update(Action::Input(InputEdit::Char(c)));
        }
    }

    /// Each column's value and its cards' titles.
    fn board(&self) -> Vec<(String, Vec<String>)> {
        self.app
            .groups
            .iter()
            .map(|g| {
                (
                    g.value.clone().unwrap_or_else(|| "(none)".to_string()),
                    g.rows
                        .iter()
                        .map(|&r| self.app.items()[r].title.clone())
                        .collect(),
                )
            })
            .collect()
    }

    /// The selected column's value and card.
    fn selected(&self) -> (String, String) {
        let column = self
            .app
            .groups
            .get(self.app.state().column)
            .and_then(|g| g.value.clone())
            .unwrap_or_else(|| "(none)".to_string());
        let card = self
            .app
            .selected_item()
            .map_or_else(String::new, |i| i.title.clone());
        (column, card)
    }

    /// Select the card with this title.
    fn select(&mut self, title: &str) {
        for _ in 0..10 {
            self.press(Action::MoveLeft);
        }
        for _ in 0..self.app.groups.len() {
            self.press(Action::FirstRow);
            for _ in 0..10 {
                if self.selected().1 == title {
                    return;
                }
                self.press(Action::MoveDown);
            }
            self.press(Action::MoveRight);
        }
        panic!("no card {title}");
    }

    fn picker_lines(&self) -> Vec<String> {
        let Mode::Picker(picker) = &self.app.mode else {
            panic!("no list: {:?}", self.app.mode)
        };
        self.app
            .picker_items(&picker.kind)
            .into_iter()
            .map(|i| {
                let text = format!("{} {} {}", i.mark, i.label, i.detail.unwrap_or_default());
                text.split_whitespace().collect::<Vec<_>>().join(" ")
            })
            .collect()
    }

    fn message(&self) -> String {
        self.app
            .message
            .as_ref()
            .map_or_else(String::new, |m| m.text.clone())
    }
}

fn s(text: &str) -> String {
    text.to_string()
}

fn column(value: &str, cards: &[&str]) -> (String, Vec<String>) {
    (s(value), cards.iter().map(|c| s(c)).collect())
}

// ---- columns -------------------------------------------------------------

#[test]
fn columns_follow_the_option_order_then_none() {
    let p = Project::new();
    assert_eq!(
        p.board(),
        vec![
            column("todo", &["Write report", "Fix tap"]),
            column("doing", &["Plan trip"]),
            column("done", &["Send invoice"]),
            column("(none)", &["No status yet"]),
        ]
    );
    assert_eq!(p.selected(), (s("todo"), s("Write report")));
}

#[test]
fn moving_around_a_board() {
    let mut p = Project::new();
    p.press(Action::MoveDown);
    assert_eq!(p.selected(), (s("todo"), s("Fix tap")));
    p.press(Action::MoveDown);
    assert_eq!(
        p.selected(),
        (s("todo"), s("Fix tap")),
        "stops at the last card"
    );
    p.press(Action::MoveRight);
    assert_eq!(
        p.selected(),
        (s("doing"), s("Plan trip")),
        "the column's last card, if it has fewer"
    );
    p.press(Action::MoveRight);
    p.press(Action::MoveRight);
    p.press(Action::MoveRight);
    assert_eq!(
        p.selected(),
        (s("(none)"), s("No status yet")),
        "stops at the last column"
    );
    p.press(Action::MoveLeft);
    p.press(Action::MoveLeft);
    p.press(Action::MoveLeft);
    p.press(Action::LastRow);
    assert_eq!(p.selected(), (s("todo"), s("Fix tap")));
    p.press(Action::FirstRow);
    assert_eq!(p.selected(), (s("todo"), s("Write report")));
}

#[test]
fn an_empty_column_can_be_selected() {
    let mut p = Project::new();
    p.select("Plan trip");
    p.press(Action::MoveCardRight);
    p.press(Action::MoveLeft);
    assert_eq!(p.selected(), (s("doing"), s("")));
    assert_eq!(p.app.selected_item(), None);
    p.press(Action::ToggleDone);
    assert_eq!(p.message(), "There's no card here.");
}

// ---- moving cards --------------------------------------------------------

#[test]
fn moving_a_card_changes_its_field() {
    let mut p = Project::new();
    p.select("Fix tap");
    p.press(Action::MoveCardRight);
    assert!(p.file().contains("- [ ] Fix tap status:: doing\n"));
    assert_eq!(
        p.selected(),
        (s("doing"), s("Fix tap")),
        "the card stays selected"
    );

    p.press(Action::MoveCardRight);
    p.press(Action::MoveCardRight);
    assert!(
        p.file().contains("- [ ] Fix tap\n"),
        "the column without a value removes it"
    );
    assert_eq!(p.selected(), (s("(none)"), s("Fix tap")));

    p.press(Action::MoveCardRight);
    assert_eq!(
        p.selected(),
        (s("(none)"), s("Fix tap")),
        "no column further right"
    );
    p.press(Action::MoveCardLeft);
    assert!(p.file().contains("- [ ] Fix tap status:: done\n"));
}

#[test]
fn moving_a_card_can_be_undone() {
    let mut p = Project::new();
    p.select("Write report");
    p.press(Action::MoveCardRight);
    p.press(Action::Undo);
    assert_eq!(p.message(), "Undid: move “Write report” to doing.");
    assert_eq!(p.file(), MARKDOWN);
    assert_eq!(p.selected(), (s("todo"), s("Write report")));
}

#[test]
fn moving_a_multi_value_replaces_its_first_value() {
    let mut p = Project::view("Tags");
    assert_eq!(
        p.board(),
        vec![
            column("home", &["Plan trip"]),
            column("work", &[]),
            column("garden", &[]),
            column(
                "(none)",
                &["Write report", "Fix tap", "Send invoice", "No status yet"]
            ),
        ]
    );
    p.select("Plan trip");
    p.press(Action::MoveCardRight);
    assert!(p.file().contains("tags:: work\n"), "{}", p.file());
    p.press(Action::MoveCardRight);
    assert!(p.file().contains("tags:: garden\n"), "{}", p.file());
}

#[test]
fn moving_between_done_columns_checks_the_item() {
    let mut p = Project::view("Done");
    assert_eq!(
        p.board(),
        vec![
            column(
                "false",
                &["Write report", "Fix tap", "Plan trip", "No status yet"]
            ),
            column("true", &["Send invoice"]),
            column("(none)", &[]),
        ]
    );
    p.select("Fix tap");
    p.press(Action::MoveCardRight);
    assert!(p.file().contains("- [x] Fix tap"));
    p.press(Action::MoveCardRight);
    assert!(
        p.message().contains("either done or not"),
        "{}",
        p.message()
    );
}

#[test]
fn hidden_empty_columns_can_be_moved_into() {
    let mut p = Project::view("Busy");
    p.select("Plan trip");
    p.press(Action::MoveCardRight);
    let values: Vec<String> = p.board().into_iter().map(|(v, _)| v).collect();
    assert_eq!(
        values,
        vec!["todo", "done", "(none)"],
        "doing is empty, so hidden"
    );
    p.select("Fix tap");
    p.press(Action::MoveCardRight);
    assert!(p.file().contains("- [ ] Fix tap status:: doing\n"));
    assert_eq!(
        p.selected(),
        (s("doing"), s("Fix tap")),
        "doing is back, with the card"
    );
}

#[test]
fn cards_only_move_on_boards() {
    let mut p = Project::view("Table");
    p.press(Action::MoveCardRight);
    assert_eq!(p.message(), "Only cards on a board can be moved.");
    assert_eq!(p.file(), MARKDOWN);
}

// ---- editing cards -------------------------------------------------------

#[test]
fn new_cards_go_in_the_selected_column() {
    let mut p = Project::new();
    p.select("Plan trip");
    p.press(Action::NewItem);
    p.type_text("Pack");
    p.press(Action::Confirm);
    assert!(
        p.file()
            .contains("tags:: home, work\n- [ ] Pack status:: doing\n"),
        "{}",
        p.file()
    );
    assert_eq!(p.selected(), (s("doing"), s("Pack")));

    // In the column without a value, the default is left out.
    p.select("No status yet");
    p.press(Action::NewItem);
    p.type_text("Idea");
    p.press(Action::Confirm);
    assert!(
        p.file().ends_with("- No status yet\n- Idea\n"),
        "{}",
        p.file()
    );
    assert_eq!(p.selected(), (s("(none)"), s("Idea")));
}

#[test]
fn new_cards_in_an_empty_column_get_its_value() {
    let mut p = Project::view("Tags");
    p.press(Action::MoveRight);
    assert_eq!(p.selected(), (s("work"), s("")));
    p.press(Action::NewItem);
    p.type_text("Desk");
    p.press(Action::Confirm);
    assert!(
        p.file().contains("- Desk status:: todo tags:: work\n"),
        "{}",
        p.file()
    );
    assert_eq!(p.selected(), (s("work"), s("Desk")));
}

#[test]
fn editing_a_card_opens_a_list_of_its_fields() {
    let mut p = Project::new();
    p.press(Action::Edit);
    assert_eq!(
        p.picker_lines(),
        vec![
            "title Write report",
            "done [ ]",
            "status todo",
            "priority high",
            "tags",
            "section Tasks",
        ]
    );
    for _ in 0..3 {
        p.press(Action::MoveDown);
    }
    p.press(Action::Confirm);
    // The list of priorities, with high chosen.
    assert!(matches!(
        &p.app.mode,
        Mode::Picker(picker) if matches!(picker.kind, PickerKind::Value { .. })
    ));
    p.press(Action::FirstRow);
    p.press(Action::Confirm);
    assert!(
        p.file()
            .contains("- [ ] Write report status:: todo priority:: low\n")
    );
}

#[test]
fn checking_off_and_deleting_cards() {
    let mut p = Project::new();
    p.press(Action::ToggleDone);
    assert!(p.file().contains("- [x] Write report"));
    p.press(Action::DeleteItem);
    p.press(Action::Confirm);
    assert!(!p.file().contains("Write report"));
    assert_eq!(p.selected(), (s("todo"), s("Fix tap")));
}

#[test]
fn the_column_list_chooses_the_fields_on_cards() {
    let mut p = Project::new();
    p.press(Action::Columns);
    assert_eq!(
        p.picker_lines(),
        vec![
            "• The view's own card fields",
            "[ ] done",
            "[ ] status",
            "[x] priority",
            "[ ] tags",
            "[ ] section",
        ],
        "the title is always on cards"
    );
    p.press(Action::MoveDown);
    p.press(Action::MoveDown);
    p.press(Action::MoveDown);
    p.press(Action::Confirm);
    assert_eq!(
        p.app.columns(),
        Vec::<String>::new(),
        "a card can show only its title"
    );
}

#[test]
fn cards_move_between_sections_on_a_board_grouped_by_section() {
    let mut p = Project::from(
        "## Work\n\n- a\n- b\n\n## Home\n\n- c\n",
        "databases:\n  t:\n    source: todo.md\n    views:\n      - { name: S, type: board, group_by: section }\n",
    );
    assert_eq!(
        p.board(),
        vec![
            column("Work", &["a", "b"]),
            column("Home", &["c"]),
            column("(none)", &[]),
        ]
    );
    p.select("a");
    p.press(Action::MoveCardRight);
    assert_eq!(p.file(), "## Work\n\n- b\n\n## Home\n\n- c\n- a\n");
    assert_eq!(p.selected(), (s("Home"), s("a")));
    p.press(Action::MoveCardRight);
    assert!(
        p.message().contains("out of every section"),
        "{}",
        p.message()
    );
}
