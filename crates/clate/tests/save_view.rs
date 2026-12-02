//! Saving the view, with the filter, sort and columns set in the app, as a
//! new view in the config.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use clate::app::{Action, App, EditTarget, InputEdit, Mode};
use clate_core::config::{LoadOptions, SortKey};
use jiff::civil::{Date, date};

const TODAY: Date = date(2026, 11, 28);

const TODO: &str = "\
# Tasks

- a priority:: high status:: todo due:: 2026-12-01
- b priority:: low status:: done
- c priority:: high status:: done due:: 2026-11-30
";

struct Project {
    dir: tempfile::TempDir,
    app: App,
}

impl Project {
    /// `todo.md`, and a `clate.yaml` if there's a config.
    fn new(config: Option<&str>) -> Project {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("todo.md"), TODO).unwrap();
        if let Some(config) = config {
            std::fs::write(dir.path().join("clate.yaml"), config).unwrap();
        }
        let options = LoadOptions {
            markdown: Some(PathBuf::from("todo.md")),
            cwd: dir.path().to_path_buf(),
            ..LoadOptions::default()
        };
        let app = App::open(options, None, Some(Path::new("todo.md")), None, TODAY).unwrap();
        Project { dir, app }
    }

    fn config_path(&self) -> PathBuf {
        self.dir.path().join("clate.yaml")
    }

    fn config(&self) -> String {
        std::fs::read_to_string(self.config_path()).unwrap()
    }

    fn press(&mut self, action: Action) {
        self.app.update(action);
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.press(Action::Input(InputEdit::Char(c)));
        }
    }

    fn filter(&mut self, text: &str) {
        self.press(Action::Filter);
        self.type_text(text);
        self.press(Action::Confirm);
    }

    fn save_view(&mut self, name: &str) {
        self.press(Action::SaveView);
        self.type_text(name);
        self.press(Action::Confirm);
    }

    fn view_names(&self) -> Vec<String> {
        self.app
            .db
            .views
            .iter()
            .map(|v| v.name().to_string())
            .collect()
    }

    fn view(&self) -> String {
        self.app.current_view().unwrap().name().to_string()
    }

    fn titles(&self) -> Vec<String> {
        self.app
            .rows
            .iter()
            .map(|&i| self.app.items()[i].title.clone())
            .collect()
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
}

const CONFIG: &str = "\
# my config
databases:
  tasks:
    source: todo.md
    views:
      - name: All   # everything

theme: nord
";

#[test]
fn the_view_is_saved_to_the_config_and_shown() {
    let mut p = Project::new(Some(CONFIG));
    p.filter("priority: high");
    p.press(Action::SaveView);
    assert_eq!(p.bar().target, EditTarget::NewView);
    assert_eq!(p.app.bar_prompt(p.bar()), "New view: ");
    assert_eq!(
        p.bar().hint.as_deref(),
        Some("“All” with the filter you set.")
    );
    p.type_text("Urgent");
    p.press(Action::Confirm);

    assert_eq!(
        p.config(),
        "\
# my config
databases:
  tasks:
    source: todo.md
    views:
      - name: All   # everything
      - name: Urgent
        type: table
        filter: { priority: high }

theme: nord
"
    );
    assert_eq!(p.app.mode, Mode::Normal);
    assert_eq!(p.view_names(), ["All", "Urgent"]);
    assert_eq!(p.view(), "Urgent");
    assert_eq!(p.titles(), ["a", "c"]);
    assert!(
        p.app.state().filter.is_none(),
        "the filter is the view's own"
    );
    assert_eq!(p.message(), "Saved the view “Urgent” to clate.yaml.");

    // The view it was made from shows everything again.
    p.press(Action::PrevView);
    assert_eq!(p.view(), "All");
    assert_eq!(p.titles(), ["a", "b", "c"]);
}

#[test]
fn the_change_to_the_config_isnt_loaded_twice() {
    let mut p = Project::new(Some(CONFIG));
    p.save_view("Copy");
    let path = p.config_path();
    p.press(Action::FilesChanged(vec![path.clone()]));
    assert_eq!(p.message(), "Saved the view “Copy” to clate.yaml.");

    // A change made after that is.
    std::fs::write(&path, p.config().replace("theme: nord", "theme: gruvbox")).unwrap();
    p.press(Action::FilesChanged(vec![path]));
    assert_eq!(p.message(), "Reloaded the config.");
    assert_eq!(p.view(), "Copy");
}

#[test]
fn the_hint_says_what_the_new_view_keeps() {
    let mut p = Project::new(Some(CONFIG));
    p.press(Action::SaveView);
    assert_eq!(p.bar().hint.as_deref(), Some("A copy of “All”."));
    p.press(Action::Cancel);

    p.app.views[0].sort = Some(vec![SortKey {
        field: "due".to_string(),
        descending: false,
    }]);
    p.app.views[0].columns = Some(vec!["title".to_string(), "due".to_string()]);
    p.filter("status: todo");
    p.press(Action::SaveView);
    assert_eq!(
        p.bar().hint.as_deref(),
        Some("“All” with the filter, sort and columns you set.")
    );
}

#[test]
fn the_sort_and_columns_are_saved_and_both_filters() {
    let config = "\
databases:
  tasks:
    source: todo.md
    views:
      - name: Open
        filter: { status: { not: done } }
";
    let mut p = Project::new(Some(config));
    p.app.views[0].sort = Some(vec![SortKey {
        field: "due".to_string(),
        descending: true,
    }]);
    p.app.views[0].columns = Some(vec!["title".to_string(), "due".to_string()]);
    p.filter("priority: high");
    p.save_view("Mine");
    assert_eq!(
        p.config(),
        "\
databases:
  tasks:
    source: todo.md
    views:
      - name: Open
        filter: { status: { not: done } }
      - name: Mine
        type: table
        columns: [title, due]
        sort: [-due]
        filter: { status: { not: done }, priority: high }
"
    );
    assert_eq!(p.view(), "Mine");
    assert_eq!(p.titles(), ["a"]);
    assert_eq!(p.app.columns(), ["title", "due"]);
}

#[test]
fn a_board_is_saved_with_its_group_and_cards() {
    let config = "\
databases:
  tasks:
    source: todo.md
    views: [{ name: Board, type: board, group_by: status, card: [due] }]
";
    let mut p = Project::new(Some(config));
    p.app.views[0].columns = Some(vec!["priority".to_string()]);
    p.save_view("By status");
    assert_eq!(
        p.config(),
        "\
databases:
  tasks:
    source: todo.md
    views: [{ name: Board, type: board, group_by: status, card: [due] }, { name: By status, type: board, group_by: status, card: [priority] }]
"
    );
    assert_eq!(p.view(), "By status");
    assert!(p.app.is_board());
}

#[test]
fn a_database_without_views_keeps_the_one_it_had() {
    let mut p = Project::new(Some("databases:\n  tasks:\n    source: todo.md\n"));
    p.filter("status: done");
    p.save_view("Done");
    assert_eq!(
        p.config(),
        "\
databases:
  tasks:
    source: todo.md
    views:
      - name: Table
        type: table
      - name: Done
        type: table
        filter: { status: done }
"
    );
    assert_eq!(p.view_names(), ["Table", "Done"]);
}

#[test]
fn a_file_without_a_config_gets_one() {
    let mut p = Project::new(None);
    p.filter("priority: high");
    p.save_view("Urgent");
    let config = p.config();
    let rest = config
        .strip_prefix(clate_core::config::init::NEW_CONFIG)
        .expect("a new config starts with the examples");
    assert_eq!(
        rest,
        "
databases:
  todo:
    source: todo.md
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
    assert_eq!(p.message(), "Made clate.yaml, with the view “Urgent”.");
    assert_eq!(p.view_names(), ["Table", "Urgent"]);
    assert_eq!(p.view(), "Urgent");
    assert_eq!(p.titles(), ["a", "c"]);
}

#[test]
fn a_file_with_its_own_database_in_the_folders_config() {
    let mut p = Project::new(Some("version: 1\ntheme: nord\n"));
    p.save_view("Copy");
    assert_eq!(
        p.config(),
        "\
version: 1
theme: nord

databases:
  todo:
    source: todo.md
    # Remove the # to set fields when you tick or untick an item (space):
    # when_done: { status: done, completed: today }
    # when_undone: { status: todo, completed: \"\" }
    # Remove the # to move ticked items under an Archive heading, and unticked ones back:
    # archive: Archive
    views:
      - name: Table
        type: table
      - name: Copy
        type: table
"
    );
    assert_eq!(
        p.message(),
        "Saved the view “Copy” to clate.yaml, with a database for todo.md."
    );
}

#[test]
fn a_name_must_be_new() {
    let mut p = Project::new(Some(CONFIG));
    p.press(Action::SaveView);
    p.type_text("All");
    let error = p.bar().error.clone().expect("the name is taken");
    assert_eq!(error.message, "there's already a view called “All”");
    p.press(Action::Confirm);
    assert!(matches!(p.app.mode, Mode::Edit(_)), "the bar stays open");
    assert_eq!(p.config(), CONFIG);

    p.press(Action::Input(InputEdit::Backspace));
    p.press(Action::Input(InputEdit::Backspace));
    p.press(Action::Input(InputEdit::Backspace));
    p.press(Action::Confirm);
    assert!(
        p.bar()
            .error
            .as_ref()
            .is_some_and(|e| e.message.contains("type a name")),
        "or there at all"
    );
    assert_eq!(p.config(), CONFIG);
}

#[test]
fn a_config_it_cant_add_to_says_so() {
    let config = "databases: { tasks: { source: todo.md } }\n";
    let mut p = Project::new(Some(config));
    p.save_view("Copy");
    let error = p.bar().error.clone().expect("it can't be added");
    assert!(error.message.contains("add it by hand"), "{error:?}");
    assert_eq!(p.config(), config);
    p.press(Action::Cancel);
    assert_eq!(p.view_names(), ["Table"]);
}
