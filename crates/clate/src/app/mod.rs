//! The app's state, the actions that change it, and [`App::update`], which
//! applies them. Nothing here touches the terminal, so behaviour can be
//! tested by calling `update` directly.
//!
//! Editing is in [`edit`], saving, reloading and undo in [`files`], and
//! saving a view to the config in [`views`].

mod edit;
mod files;
mod views;

use std::cell::Cell;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clate_core::collection::{Collection, FileDoc};
use clate_core::config::{
    self, Color, Config, Database, Filter, LoadOptions, Loaded, SortKey, Source, SourceFiles,
    Syntax, ViewConfig,
};
use clate_core::discover;
use clate_core::fields::{Fields, Kind};
use clate_core::query::Group;
use clate_core::{Document, Item, query};
use jiff::civil::Date;
use miette::{Diagnostic, IntoDiagnostic, WrapErr, miette};
use ratatui::crossterm::event::KeyEvent;

use crate::external::External;
use crate::keymap::KeyMap;
use crate::theme::Theme;
use crate::ui::input::TextInput;

/// Something that changes the app's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    FirstRow,
    LastRow,
    PageUp,
    PageDown,
    Edit,
    ToggleDone,
    NewItem,
    DeleteItem,
    AddField,
    Sort,
    Filter,
    Columns,
    /// Show the selected cell's whole value.
    Expand,
    TogglePane,
    ShowAllItems,
    TogglePage,
    MoveCardLeft,
    MoveCardRight,
    /// Close an error message, clear the filter, or go to the start screen.
    Back,
    /// Open the selected item's file in the external editor.
    OpenFile,
    /// Open the config in the external editor.
    EditConfig,
    /// On the start screen: add a database to the folder's config.
    NewDatabase,
    NextView,
    PrevView,
    PickView,
    /// Save the view, with what's set in the app, as a new view in the
    /// config.
    SaveView,
    Undo,
    Redo,
    Save,
    Confirm,
    Cancel,
    /// In the edit bar: fill in a suggested value.
    Complete,
    Help,
    Quit,
    /// Typing in a text input.
    Input(InputEdit),
    /// These files changed on disk.
    FilesChanged(Vec<PathBuf>),
}

/// The actions used while moving around the table: all of them but
/// `confirm`, which is for pop-ups.
const NORMAL_ACTIONS: [Action; 34] = [
    Action::MoveUp,
    Action::MoveDown,
    Action::MoveLeft,
    Action::MoveRight,
    Action::FirstRow,
    Action::LastRow,
    Action::PageUp,
    Action::PageDown,
    Action::Edit,
    Action::ToggleDone,
    Action::NewItem,
    Action::DeleteItem,
    Action::AddField,
    Action::Sort,
    Action::Filter,
    Action::Columns,
    Action::Expand,
    Action::TogglePane,
    Action::ShowAllItems,
    Action::TogglePage,
    Action::MoveCardLeft,
    Action::MoveCardRight,
    Action::Back,
    Action::OpenFile,
    Action::EditConfig,
    Action::NextView,
    Action::PrevView,
    Action::PickView,
    Action::SaveView,
    Action::Undo,
    Action::Redo,
    Action::Save,
    Action::Help,
    Action::Quit,
];

/// A change to the text in a text input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEdit {
    Char(char),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
}

/// What the app is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    /// Moving around the table.
    Normal,
    /// Typing in the filter bar.
    Filter(FilterBar),
    /// Typing a value, a title, or a new item's title.
    Edit(EditBar),
    /// Choosing from a list in a pop-up.
    Picker(Picker),
    /// A question with a few answers, like whether to delete an item.
    Prompt(Prompt),
    /// Showing the keys.
    Help { scroll: usize },
    /// Showing a cell's whole value, under its field's name.
    Value {
        title: String,
        text: String,
        scroll: usize,
    },
    /// Showing a config error, in full.
    ConfigError { report: Report, scroll: usize },
}

/// What's wrong with some text that was typed, and how to fix it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    pub help: Option<String>,
}

impl Problem {
    pub fn new(message: impl Into<String>, help: Option<String>) -> Problem {
        Problem {
            message: message.into(),
            help,
        }
    }

    fn of(error: &dyn Diagnostic) -> Problem {
        Problem::new(error.to_string(), error.help().map(|h| h.to_string()))
    }
}

/// An error, like a config error, kept whole so it can be laid out to fit
/// the screen.
#[derive(Clone)]
pub struct Report(Arc<dyn Diagnostic + Send + Sync>, Option<(PathBuf, usize)>);

impl Report {
    pub fn config(error: config::ConfigError) -> Report {
        let location = error.location();
        Report(Arc::new(error), location)
    }

    pub fn from_report(report: miette::Report) -> Report {
        let boxed: Box<dyn Diagnostic + Send + Sync> = report.into();
        Report(Arc::from(boxed), None)
    }

    /// The file the error is in and its line, if it's in a file.
    pub fn location(&self) -> Option<(PathBuf, usize)> {
        self.1.clone()
    }

    /// The error as text, the way it's shown on the command line, with lines
    /// wrapped at `width` where they can be.
    pub fn render(&self, width: usize) -> String {
        let mut out = String::new();
        let handler =
            miette::GraphicalReportHandler::new_themed(miette::GraphicalTheme::unicode_nocolor())
                .with_width(width);
        if handler.render_report(&mut out, self.0.as_ref()).is_err() {
            out = self.0.to_string();
        }
        out
    }
}

impl PartialEq for Report {
    fn eq(&self, other: &Report) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for Report {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Report({})", self.0)
    }
}

/// The filter bar, while it's open.
#[derive(Clone, Debug, PartialEq)]
pub struct FilterBar {
    pub input: TextInput,
    /// The filter before the bar was opened, to go back to on cancel.
    pub before: Option<ActiveFilter>,
    /// Why the text isn't a valid filter, if it isn't.
    pub error: Option<Problem>,
}

/// The edit bar, while it's open.
#[derive(Clone, Debug, PartialEq)]
pub struct EditBar {
    pub target: EditTarget,
    pub input: TextInput,
    /// Why the text can't be written, if it can't.
    pub error: Option<Problem>,
    /// What will be written, when it isn't the text as typed: `→ 2026-12-01`.
    pub hint: Option<String>,
    /// Values already used for the field that `complete` can fill in, for
    /// the text as typed.
    pub suggestions: Vec<String>,
    /// While `complete` is going through the suggestions: the text as it was
    /// typed, and which suggestion is filled in.
    pub completing: Option<(String, usize)>,
}

/// What the edit bar's text is for. Items are indexes into the document's
/// items, which can't change while the bar is open: changes on disk wait
/// until it's closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditTarget {
    /// A field of an item, the title included.
    Field { item: usize, field: String },
    /// The title of a new item.
    NewItem,
    /// The name of a field to add to an item.
    NewField { item: usize },
    /// A heading to add at the end of the file, to move an item under.
    NewSection { item: usize },
    /// A new file of a glob source, to move an item to.
    NewFile { item: usize },
    /// The name of a new view: the current one, with the filter, sort and
    /// columns set in the app.
    NewView,
    /// A value to add to a multi field that isn't one of its options. Goes
    /// back to the multi field's list after.
    MultiOther {
        item: usize,
        field: String,
        chosen: Vec<String>,
    },
}

/// A pop-up list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picker {
    pub kind: PickerKind,
    pub selected: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerKind {
    /// Switch to a view.
    View,
    /// Sort by a field, until the app is closed.
    Sort,
    /// Show or hide columns, until the app is closed.
    Columns,
    /// A value for a select or bool field.
    Value { item: usize, field: String },
    /// Values for a multi field, turned on and off one by one, then saved
    /// together.
    Multi {
        item: usize,
        field: String,
        chosen: Vec<String>,
    },
    /// A field to add to an item.
    AddField { item: usize },
    /// A field of a card to edit, on a board.
    CardField { item: usize },
    /// A heading to move an item under, or a new one.
    Section { item: usize },
    /// A file of a glob source to move an item to, or a new one.
    File { item: usize },
    /// An entry to put an entry inside, or none.
    Parent { item: usize },
}

/// One line of a pop-up list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerItem {
    pub label: String,
    /// A mark shown before the label, like `[x]` or `▲`.
    pub mark: String,
    /// Text shown after the label, like a field's value.
    pub detail: Option<String>,
    /// The colour of the value: the detail if there is one, otherwise the
    /// label. For a select or multi field's options.
    pub color: Option<Color>,
}

/// A question, with answers to choose from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub kind: PromptKind,
    pub selected: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptKind {
    /// Delete this item? `line` is checked before deleting, in case the
    /// document changed.
    Delete { item: usize, line: usize },
    /// Quit with unsaved edits?
    Quit,
    /// The file changed on disk since it was loaded or saved, and there are
    /// edits that aren't in it.
    FileChanged { then_quit: bool },
}

/// What a prompt says, and its answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptText {
    pub title: String,
    pub message: String,
    pub answers: Vec<String>,
}

/// The files an edit changed, as they were before it, for undo and redo.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    /// Each file's path and text.
    files: Vec<(PathBuf, String)>,
    /// The selected item: its file and line, to select it again.
    selected: Option<(PathBuf, usize)>,
    /// The edit, for the message after undoing it: "delete “x”".
    what: String,
}

impl Snapshot {
    fn touches(&self, path: &Path) -> bool {
        self.files.iter().any(|(p, _)| p == path)
    }
}

/// An item's place, to find it again after the rows change: its file (an
/// index into the collection's files) and its line in that file.
pub type Spot = (usize, usize);

/// What identifies an item, to select it again after the rows change.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Selection {
    title: String,
    file: Option<String>,
    line: usize,
}

/// A filter typed in the filter bar.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveFilter {
    pub text: String,
    pub filter: Filter,
}

/// A view's state while the app is open. Nothing here is saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewState {
    /// The selected row, as an index into [`App::rows`]. On a board, the
    /// selected card, as an index into its column's rows.
    pub selected: usize,
    /// The selected column, as an index into [`App::columns`]. On a board,
    /// the selected column of cards, as an index into [`App::groups`].
    pub column: usize,
    /// The first row on screen.
    pub offset: usize,
    /// A sort chosen in the app, instead of the view's.
    pub sort: Option<Vec<SortKey>>,
    /// Columns chosen in the app, instead of the view's. On a board, the
    /// fields shown on cards.
    pub columns: Option<Vec<String>>,
    /// The filter from the filter bar, on top of the view's own.
    pub filter: Option<ActiveFilter>,
}

/// A message in the status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    pub is_error: bool,
}

/// How the database was chosen, so it can be found again after the config
/// changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DbChoice {
    /// By name, with `--db` or as the first in the config.
    Named(String),
    /// The database whose source is the file that was opened.
    ForFile(PathBuf),
}

pub struct App {
    /// How the config was loaded, to load it again when it changes.
    pub options: LoadOptions,
    pub choice: DbChoice,
    pub loaded: Loaded,
    pub db_name: String,
    pub db: Database,
    /// The Markdown files of the database's source, and their items.
    pub docs: Collection,
    pub fields: Fields,
    pub keymap: KeyMap,
    pub theme: Theme,
    pub today: Date,
    /// Whether the reading pane is showing.
    pub pane_open: bool,
    /// In a file that no database is set up for, whether every list item is
    /// a row, rather than only those with a checkbox or fields.
    pub show_all: bool,
    /// Whether the file is shown as a page, to read, instead of the view.
    pub page: bool,
    /// The line at the top of the page.
    pub page_top: usize,
    /// The current view, as an index into the database's views.
    pub view: usize,
    pub views: Vec<ViewState>,
    /// The current view's rows, in order, as indexes into [`App::items`].
    pub rows: Vec<usize>,
    /// On a board, its columns of cards. Empty for a table.
    pub groups: Vec<Group>,
    /// How many items the database's source has, before filters.
    pub total: usize,
    pub mode: Mode,
    pub message: Option<Message>,
    /// How many rows fit on screen. Set when drawing.
    pub viewport: Cell<usize>,
    /// How far the open pop-up can scroll. Set when drawing.
    pub popup_end: Cell<usize>,
    pub should_quit: bool,
    /// A file to open in the external editor, for the terminal loop.
    pub external: Option<External>,
    /// With `should_quit`: go to the start screen instead of quitting.
    pub leave_home: bool,
    /// Whether any file has edits that aren't saved.
    pub dirty: bool,
    /// Whether the files to watch have changed since they were last asked for.
    watch_changed: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Files that changed while an edit was open, to look at once it's done.
    pending_files: Vec<PathBuf>,
    /// Save when the current action is done (autosave).
    save_soon: bool,
}

/// Read the files of a source. A file source that can't be read is an
/// error. Files a glob matches that can't be read are left out, and named in
/// the list that comes back with the collection.
pub fn read_source(source: &Source, syntax: &Syntax) -> miette::Result<(Collection, Vec<String>)> {
    match &source.files {
        SourceFiles::File(path) => {
            let text = read_markdown(path)?;
            let file = FileDoc::new(path.clone(), file_name(path), text, syntax);
            Ok((Collection::new(vec![file]), Vec::new()))
        }
        SourceFiles::Glob { folder, .. } => {
            let mut files = Vec::new();
            let mut skipped = Vec::new();
            for (path, name) in glob_paths(folder, &source.files) {
                match read_markdown(&path) {
                    Ok(text) => files.push(FileDoc::new(path, name, text, syntax)),
                    Err(_) => skipped.push(name),
                }
            }
            Ok((Collection::new(files), skipped))
        }
    }
}

/// The files a glob source matches now, leaving out its `exclude`, with the
/// names they're shown by: their paths from its folder, with `/` between
/// folders.
fn glob_paths(folder: &Path, files: &SourceFiles) -> Vec<(PathBuf, String)> {
    let Some(glob) = files.glob() else {
        // Checked when the config was loaded.
        return Vec::new();
    };
    discover::glob_files(folder, &glob)
        .into_iter()
        .map(|relative| {
            let name = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            (folder.join(relative), name)
        })
        .collect()
}

/// A message for files a glob matched that couldn't be read.
fn skipped_message(skipped: &[String]) -> Option<String> {
    match skipped {
        [] => None,
        [one] => Some(format!(
            "Couldn't read {one} (it isn't UTF-8 text), so its items aren't shown."
        )),
        many => Some(format!(
            "Couldn't read {} files (they aren't UTF-8 text), so their items aren't shown: {}.",
            many.len(),
            many.join(", ")
        )),
    }
}

/// Read a Markdown file.
pub fn read_markdown(path: &Path) -> miette::Result<String> {
    let bytes = std::fs::read(path)
        .into_diagnostic()
        .wrap_err_with(|| format!("can't read {}", path.display()))?;
    String::from_utf8(bytes).map_err(|_| miette!("{} isn't UTF-8 text", path.display()))
}

/// The error for a `--db` name that isn't in the config.
pub fn unknown_database(config: &Config, name: &str) -> miette::Report {
    let names: Vec<&str> = config.databases.keys().map(String::as_str).collect();
    if names.is_empty() {
        miette!("there's no database `{name}`: the config has no databases")
    } else {
        miette!(
            help = format!("databases: {}", names.join(", ")),
            "there's no database `{name}`"
        )
    }
}

impl App {
    /// Load the config and the Markdown file, and open a view.
    ///
    /// The database is the one named `db`, or the one whose source is
    /// `file`, or the first one in the config. The files are `file`, or the
    /// database's source.
    pub fn open(
        options: LoadOptions,
        db: Option<&str>,
        file: Option<&Path>,
        view: Option<&str>,
        today: Date,
    ) -> miette::Result<App> {
        let loaded = config::load(&options)?;
        let config = &loaded.config;
        let (choice, db_name, database) = match (db, file) {
            (Some(name), file) => {
                let mut database = config
                    .databases
                    .get(name)
                    .cloned()
                    .ok_or_else(|| unknown_database(config, name))?;
                if let Some(file) = file {
                    database.source.files = SourceFiles::File(options.cwd.join(file));
                }
                (
                    DbChoice::Named(name.to_string()),
                    name.to_string(),
                    database,
                )
            }
            (None, Some(file)) => {
                let path = options.cwd.join(file);
                let (name, database) = config.database_for_file(&path);
                (DbChoice::ForFile(path), name, database)
            }
            (None, None) => {
                let (name, database) = config.databases.first().ok_or_else(|| {
                    miette!(
                        help = "give a Markdown file, or add a database to clate.yaml",
                        "there's nothing to open"
                    )
                })?;
                (
                    DbChoice::Named(name.clone()),
                    name.clone(),
                    database.clone(),
                )
            }
        };

        let view_index = match view {
            Some(name) => database
                .views
                .iter()
                .position(|v| v.name() == name)
                .ok_or_else(|| {
                    let names: Vec<&str> = database.views.iter().map(ViewConfig::name).collect();
                    miette!(
                        help = format!("views: {}", names.join(", ")),
                        "there's no view `{name}`"
                    )
                })?,
            None => 0,
        };

        let (docs, skipped) = read_source(&database.source, &config.syntax_for(&database))?;
        let mut app = App {
            keymap: KeyMap::new(&config.keys),
            theme: Theme::new(&loaded.theme),
            fields: Fields::default(),
            views: vec![ViewState::default(); database.views.len()],
            view: view_index,
            rows: Vec::new(),
            groups: Vec::new(),
            total: 0,
            mode: Mode::Normal,
            message: None,
            viewport: Cell::new(0),
            popup_end: Cell::new(usize::MAX),
            should_quit: false,
            external: None,
            leave_home: false,
            dirty: false,
            watch_changed: false,
            undo: Vec::new(),
            pane_open: loaded.config.pane.open,
            show_all: false,
            page: false,
            page_top: 0,
            redo: Vec::new(),
            pending_files: Vec::new(),
            save_soon: false,
            options,
            choice,
            loaded,
            db_name,
            db: database,
            docs,
            today,
        };
        app.refresh(false);
        // A file with nothing to show as rows, like a README, is read as a
        // page.
        app.page = app.db.from_defaults && app.rows.is_empty();
        if let Some(message) = skipped_message(&skipped) {
            app.error(&message);
        }
        Ok(app)
    }

    // ---- reading the state -----------------------------------------------

    pub fn config(&self) -> &Config {
        &self.loaded.config
    }

    pub fn current_view(&self) -> Option<&ViewConfig> {
        self.db.views.get(self.view)
    }

    pub fn state(&self) -> &ViewState {
        static EMPTY: ViewState = ViewState {
            selected: 0,
            column: 0,
            offset: 0,
            sort: None,
            columns: None,
            filter: None,
        };
        self.views.get(self.view).unwrap_or(&EMPTY)
    }

    fn state_mut(&mut self) -> Option<&mut ViewState> {
        self.views.get_mut(self.view)
    }

    /// Whether the current view is a board.
    pub fn is_board(&self) -> bool {
        matches!(self.current_view(), Some(ViewConfig::Board(_)))
    }

    /// The rows that moving up and down goes through: the table's, or on a
    /// board, the selected column's cards.
    pub fn current_rows(&self) -> &[usize] {
        if self.is_board() {
            self.groups
                .get(self.state().column)
                .map_or(&[], |g| g.rows.as_slice())
        } else {
            &self.rows
        }
    }

    /// The selected item, as an index into the document's items.
    pub fn selected_index(&self) -> Option<usize> {
        self.current_rows().get(self.state().selected).copied()
    }

    /// Every item of every file of the source, in order. Rows are indexes
    /// into this.
    pub fn items(&self) -> &[Item] {
        self.docs.items()
    }

    /// The selected item, if there are any rows.
    pub fn selected_item(&self) -> Option<&Item> {
        self.items().get(self.selected_index()?)
    }

    /// Where an item is: its file and line.
    fn spot(&self, item: usize) -> Option<Spot> {
        let (file, _) = self.docs.place(item)?;
        Some((file, self.items().get(item)?.line))
    }

    /// The selected item's file and line.
    fn selected_spot(&self) -> Option<Spot> {
        self.spot(self.selected_index()?)
    }

    /// Whether the source can be more than one file.
    pub fn is_multi_file(&self) -> bool {
        self.db.source.is_glob()
    }

    /// What to call the files with unsaved edits: a file's name, or "3
    /// files".
    fn edited_files_name(&self) -> String {
        let edited: Vec<&FileDoc> = self.docs.files().iter().filter(|f| f.has_edits()).collect();
        match edited.as_slice() {
            [one] => one.name.clone(),
            many => format!("{} files", many.len()),
        }
    }

    /// The syntax to read the database's files with: as entries, if its
    /// items are entries.
    pub(super) fn syntax(&self) -> Syntax {
        let mut syntax = self.config().syntax_for(&self.db);
        if self.show_all && self.db.from_defaults {
            syntax.rows = self.config().syntax.rows;
        }
        syntax
    }

    /// Whether this is a file that no database is set up for, showing only
    /// the items with a checkbox or fields.
    pub fn showing_marked_only(&self) -> bool {
        self.db.from_defaults && !self.show_all
    }

    /// The `show_all_items` action: in a file that no database is set up
    /// for, show every list item, or only tasks and items with fields again.
    fn toggle_all_items(&mut self) {
        if !self.db.from_defaults {
            self.info("This database's rows are set by `syntax.rows` in its config.");
            return;
        }
        self.show_all = !self.show_all;
        let syntax = self.syntax();
        self.docs.reparse(&syntax);
        self.refresh(true);
        // The rows, if there are any now; the page if there are none.
        self.page = !self.show_all && self.rows.is_empty();
        let keys = self.keymap.keys_for(&Action::ShowAllItems);
        if self.show_all {
            self.info(&format!(
                "Showing every list item. {keys} shows only tasks and items with fields again."
            ));
        } else {
            self.info(&format!(
                "Showing only items with a checkbox or fields. {keys} shows every list item."
            ));
        }
    }

    /// Whether there are edits to undo, and to redo.
    pub fn can_undo(&self) -> (bool, bool) {
        (!self.undo.is_empty(), !self.redo.is_empty())
    }

    /// The columns shown: chosen in the app, or the view's, or every field
    /// that isn't hidden. On a board, the fields shown on cards under the
    /// title.
    pub fn columns(&self) -> Vec<String> {
        if let Some(columns) = &self.state().columns {
            return columns.clone();
        }
        match self.current_view() {
            Some(ViewConfig::Table(t)) if t.columns.is_some() => {
                t.columns.clone().unwrap_or_default()
            }
            Some(ViewConfig::Board(b)) => b.card.clone(),
            _ => self.fields.visible().map(|f| f.name.clone()).collect(),
        }
    }

    /// The fields the column list offers: every field, or on a board every
    /// field but the title, which cards always show.
    fn column_choices(&self) -> Vec<&clate_core::fields::Field> {
        let board = self.is_board();
        self.fields
            .iter()
            .filter(|f| !(board && f.name == "title"))
            .collect()
    }

    /// The sort in use: chosen in the app, or the view's.
    pub fn sort(&self) -> Vec<SortKey> {
        match &self.state().sort {
            Some(sort) => sort.clone(),
            None => self
                .current_view()
                .map(|v| v.sort().to_vec())
                .unwrap_or_default(),
        }
    }

    /// The lines of a pop-up list.
    pub fn picker_items(&self, kind: &PickerKind) -> Vec<PickerItem> {
        let item = |mark: &str, label: String| PickerItem {
            mark: mark.to_string(),
            label,
            detail: None,
            color: None,
        };
        match kind {
            PickerKind::View => self
                .db
                .views
                .iter()
                .enumerate()
                .map(|(i, v)| item(if i == self.view { "•" } else { " " }, v.name().to_string()))
                .collect(),
            PickerKind::Sort => {
                let sort = self.sort();
                let own = if self.state().sort.is_none() {
                    "•"
                } else {
                    " "
                };
                std::iter::once(item(own, "The view's own sort".to_string()))
                    .chain(self.fields.iter().map(|f| {
                        let mark = match sort.first() {
                            Some(k) if k.field == f.name && k.descending => "▼",
                            Some(k) if k.field == f.name => "▲",
                            _ => " ",
                        };
                        item(mark, f.label.clone())
                    }))
                    .collect()
            }
            PickerKind::Columns => {
                let columns = self.columns();
                let own = if self.state().columns.is_none() {
                    "•"
                } else {
                    " "
                };
                let own_label = if self.is_board() {
                    "The view's own card fields"
                } else {
                    "The view's own columns"
                };
                std::iter::once(item(own, own_label.to_string()))
                    .chain(self.column_choices().into_iter().map(|f| {
                        let mark = if columns.contains(&f.name) {
                            "[x]"
                        } else {
                            "[ ]"
                        };
                        item(mark, f.label.clone())
                    }))
                    .collect()
            }
            PickerKind::Value { item, field } => self.value_items(*item, field),
            PickerKind::Multi { field, chosen, .. } => self.multi_items(field, chosen),
            PickerKind::AddField { item } => self.add_field_items(*item),
            PickerKind::CardField { item } => self.card_field_items(*item),
            PickerKind::Section { item } => self.section_items(*item),
            PickerKind::File { item } => self.file_items(*item),
            PickerKind::Parent { item } => self.parent_items(*item),
        }
    }

    /// Every file to watch: the Markdown files and the config files.
    pub fn watched_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = self.docs.files().iter().map(|f| f.path.clone()).collect();
        files.extend(self.config_files());
        files
    }

    /// Folders to watch, with the folders below them, for files a glob
    /// source matches being added or removed.
    pub fn watched_folders(&self) -> Vec<PathBuf> {
        match &self.db.source.files {
            SourceFiles::Glob { folder, .. } => vec![folder.clone()],
            SourceFiles::File(_) => Vec::new(),
        }
    }

    /// Whether the files to watch changed since this was last called.
    pub fn take_watch_changed(&mut self) -> bool {
        std::mem::take(&mut self.watch_changed)
    }

    fn config_files(&self) -> Vec<PathBuf> {
        let mut files = self.loaded.files();
        for extra in [&self.options.user_config, &self.options.config]
            .into_iter()
            .flatten()
        {
            let path = self.options.cwd.join(extra);
            if !files.contains(&path) {
                files.push(path);
            }
        }
        files
    }

    // ---- keys and actions -------------------------------------------------

    /// The action for a key press, which depends on what the app is doing.
    pub fn action_for_key(&self, key: &KeyEvent) -> Option<Action> {
        use Action::*;
        match self.mode {
            Mode::Normal => self.keymap.action_among(key, &NORMAL_ACTIONS),
            // Only the edit bar has suggestions to fill in.
            Mode::Filter(_) => self
                .keymap
                .text_action(key)
                .filter(|a| *a != Action::Complete),
            Mode::Edit(_) => self.keymap.text_action(key),
            Mode::Picker(_) => self.keymap.action_among(
                key,
                &[
                    MoveUp, MoveDown, FirstRow, LastRow, Confirm, ToggleDone, Cancel, Quit,
                ],
            ),
            Mode::Prompt(_) => self.keymap.action_among(
                key,
                &[MoveUp, MoveDown, FirstRow, LastRow, Confirm, Cancel, Quit],
            ),
            Mode::Help { .. } => self.keymap.action_among(
                key,
                &[
                    MoveUp, MoveDown, PageUp, PageDown, FirstRow, Confirm, Cancel, Help, Quit,
                ],
            ),
            Mode::Value { .. } => self.keymap.action_among(
                key,
                &[
                    MoveUp, MoveDown, PageUp, PageDown, FirstRow, Confirm, Cancel, Expand, Quit,
                ],
            ),
            // The config can be opened at the mistake.
            Mode::ConfigError { .. } => self.keymap.action_among(
                key,
                &[
                    MoveUp, MoveDown, PageUp, PageDown, FirstRow, Confirm, Cancel, Help, Quit,
                    EditConfig,
                ],
            ),
        }
    }

    pub fn update(&mut self, action: Action) {
        // A message stays until the next key press. Files changing (the
        // app's own saves included) don't count.
        let key_press = !matches!(action, Action::FilesChanged(_));
        if key_press && self.message.as_ref().is_some_and(|m| !m.is_error) {
            self.message = None;
        }
        if let Action::FilesChanged(paths) = &action {
            self.files_changed(paths);
        } else {
            match self.mode {
                Mode::Normal => self.update_normal(action),
                Mode::Filter(_) => self.update_filter(action),
                Mode::Edit(_) => self.update_edit(action),
                Mode::Picker(_) => self.update_picker(action),
                Mode::Prompt(_) => self.update_prompt(action),
                Mode::Help { .. } | Mode::Value { .. } | Mode::ConfigError { .. } => {
                    self.update_popup(action)
                }
            }
        }
        self.after_update();
    }

    fn update_normal(&mut self, action: Action) {
        if self.page && self.update_page(&action) {
            return;
        }
        match action {
            Action::MoveUp => self.move_row(-1),
            Action::MoveDown => self.move_row(1),
            Action::PageUp => self.move_row(-self.page()),
            Action::PageDown => self.move_row(self.page()),
            Action::FirstRow => self.select_row(0),
            Action::LastRow => self.select_row(self.current_rows().len().saturating_sub(1)),
            Action::MoveLeft => self.move_column(-1),
            Action::MoveRight => self.move_column(1),
            Action::NextView => self.switch_view(1),
            Action::PrevView => self.switch_view(-1),
            Action::PickView => self.open_picker(PickerKind::View, self.view),
            Action::SaveView => self.start_save_view(),
            Action::Sort => self.open_picker(PickerKind::Sort, 0),
            Action::Columns => self.open_picker(PickerKind::Columns, 0),
            Action::Expand => self.expand_selected(),
            Action::TogglePane => self.pane_open = !self.pane_open,
            Action::ShowAllItems => self.toggle_all_items(),
            Action::TogglePage => self.page = !self.page,
            Action::MoveCardLeft => self.move_card(-1),
            Action::MoveCardRight => self.move_card(1),
            Action::Filter => self.open_filter(),
            Action::Help => self.mode = Mode::Help { scroll: 0 },
            Action::Quit => {
                self.leave_home = false;
                self.quit();
            }
            Action::Back => self.go_back(),
            Action::Cancel => self.message = None,
            Action::Edit => self.edit_selected(),
            Action::ToggleDone => self.toggle_selected(),
            Action::NewItem => self.start_new_item(),
            Action::DeleteItem => self.delete_selected(),
            Action::AddField => self.add_field(),
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::Save => self.save_now(),
            Action::OpenFile => self.open_file(),
            Action::EditConfig => self.edit_config(),
            // New databases are made on the start screen.
            Action::Confirm
            | Action::Complete
            | Action::Input(_)
            | Action::FilesChanged(_)
            | Action::NewDatabase => {}
        }
    }

    /// A key press while the file is shown as a page: scrolling is handled
    /// here, and keys that work on the page anyway go on to the usual
    /// handling. Returns whether it was handled.
    fn update_page(&mut self, action: &Action) -> bool {
        let lines = self.page_doc().map_or(0, |d| d.lines.len());
        let screen = self.viewport.get().max(1);
        let end = lines.saturating_sub(screen);
        match action {
            Action::MoveUp => self.page_top = self.page_top.saturating_sub(1),
            Action::MoveDown => self.page_top = (self.page_top + 1).min(end),
            Action::PageUp => self.page_top = self.page_top.saturating_sub(screen),
            Action::PageDown => self.page_top = (self.page_top + screen).min(end),
            Action::FirstRow => self.page_top = 0,
            Action::LastRow => self.page_top = end,
            Action::TogglePage
            | Action::ShowAllItems
            | Action::Back
            | Action::Quit
            | Action::Help
            | Action::OpenFile
            | Action::EditConfig
            | Action::Save
            | Action::Undo
            | Action::Redo
            | Action::Cancel
            | Action::FilesChanged(_) => return false,
            _ => {
                let keys = self.keymap.keys_for(&Action::TogglePage);
                self.info(&format!(
                    "This is the file to read: {keys} shows the table."
                ));
            }
        }
        true
    }

    /// The file shown as a page: the selected item's, or the first.
    pub fn page_file(&self) -> usize {
        self.selected_index()
            .and_then(|i| self.docs.place(i))
            .map_or(0, |(file, _)| file)
    }

    /// The document shown as a page.
    pub fn page_doc(&self) -> Option<&Document> {
        self.docs.files().get(self.page_file()).map(|f| &f.doc)
    }

    /// The text of an item, apart from its own line: an entry's body, or the
    /// lines that continue a list item. Empty if there's none.
    pub fn body_of(&self, item: usize) -> String {
        self.docs
            .place(item)
            .and_then(|(file, index)| Some(self.docs.files().get(file)?.doc.body(index)))
            .unwrap_or_default()
    }

    /// The `expand` action: show the selected cell's whole value, for one
    /// that's cut short in its column, or an entry's text.
    fn expand_selected(&mut self) {
        if let Some(index) = self.selected_index()
            && let Some(item) = self.items().get(index).filter(|i| i.entry.is_some())
        {
            let title = clate_core::inline::plain(&item.title);
            let body = self.body_of(index);
            let text = if body.is_empty() {
                let keys = self.keymap.keys_for(&Action::OpenFile);
                format!("There's no text under “{title}” yet: {keys} opens it in your editor.")
            } else {
                body
            };
            self.mode = Mode::Value {
                title,
                text,
                scroll: 0,
            };
            return;
        }
        if self.is_board() {
            let keys = self.keymap.keys_for(&Action::Edit);
            self.info(&format!(
                "Cards show their values in full: {keys} edits one."
            ));
            return;
        }
        let Some(item) = self.selected_item().cloned() else {
            self.info("There's no row to show.");
            return;
        };
        let columns = self.columns();
        let Some(name) = columns.get(self.state().column.min(columns.len().saturating_sub(1)))
        else {
            return;
        };
        let field = self.fields.get(name);
        let title = field.map_or_else(|| name.clone(), |f| f.label.clone());
        let text = match field {
            Some(f) if f.kind == Kind::Done => match item.checkbox {
                Some(true) => "[x]".to_string(),
                Some(false) => "[ ]".to_string(),
                None => String::new(),
            },
            Some(f) => f.display(&item).unwrap_or_default(),
            None => String::new(),
        };
        self.mode = Mode::Value {
            title,
            text,
            scroll: 0,
        };
    }

    /// Back out one step: close an error message, then clear the filter,
    /// then go to the start screen.
    fn go_back(&mut self) {
        if self.message.take().is_some() {
            return;
        }
        if self.state().filter.is_some() {
            if let Some(state) = self.state_mut() {
                state.filter = None;
            }
            self.refresh(true);
            return;
        }
        self.leave_home = true;
        self.quit();
    }

    fn update_popup(&mut self, action: Action) {
        let scroll = match &mut self.mode {
            Mode::Help { scroll }
            | Mode::Value { scroll, .. }
            | Mode::ConfigError { scroll, .. } => scroll,
            _ => return,
        };
        let end = self.popup_end.get();
        match action {
            Action::MoveUp => *scroll = scroll.saturating_sub(1),
            Action::MoveDown => *scroll = scroll.saturating_add(1).min(end),
            Action::PageUp => *scroll = scroll.saturating_sub(10),
            Action::PageDown => *scroll = scroll.saturating_add(10).min(end),
            Action::FirstRow => *scroll = 0,
            Action::Cancel | Action::Confirm | Action::Help | Action::Expand | Action::Quit => {
                self.mode = Mode::Normal
            }
            Action::EditConfig => {
                // It looks at the error before closing it.
                self.edit_config();
                self.mode = Mode::Normal;
            }
            _ => {}
        }
    }

    // ---- moving around ----------------------------------------------------

    /// How many rows Page Up and Page Down move.
    fn page(&self) -> isize {
        isize::try_from(self.viewport.get().max(1)).unwrap_or(1)
    }

    fn move_row(&mut self, delta: isize) {
        let current = isize::try_from(self.state().selected).unwrap_or(0);
        let target = usize::try_from(current.saturating_add(delta).max(0)).unwrap_or(0);
        self.select_row(target);
    }

    fn select_row(&mut self, index: usize) {
        let last = self.current_rows().len().saturating_sub(1);
        let height = self.viewport.get().max(1);
        if let Some(state) = self.state_mut() {
            state.selected = index.min(last);
            if state.selected < state.offset {
                state.offset = state.selected;
            } else if state.selected >= state.offset + height {
                state.offset = state.selected + 1 - height;
            }
        }
    }

    fn move_column(&mut self, delta: isize) {
        let count = if self.is_board() {
            self.groups.len()
        } else {
            self.columns().len()
        };
        let last = count.saturating_sub(1);
        if let Some(state) = self.state_mut() {
            let current = isize::try_from(state.column).unwrap_or(0);
            let target = usize::try_from(current.saturating_add(delta).max(0)).unwrap_or(0);
            state.column = target.min(last);
        }
        if self.is_board() {
            // The same place in the new column, or its last card.
            self.select_row(self.state().selected);
        }
    }

    fn switch_view(&mut self, delta: isize) {
        let count = self.db.views.len();
        if count == 0 {
            return;
        }
        let count_i = isize::try_from(count).unwrap_or(1);
        let current = isize::try_from(self.view).unwrap_or(0);
        self.view = usize::try_from((current + delta).rem_euclid(count_i)).unwrap_or(0);
        self.refresh(false);
    }

    // ---- pop-up lists -----------------------------------------------------

    fn open_picker(&mut self, kind: PickerKind, selected: usize) {
        self.mode = Mode::Picker(Picker { kind, selected });
    }

    fn update_picker(&mut self, action: Action) {
        let Mode::Picker(picker) = &self.mode else {
            return;
        };
        let picker = picker.clone();
        let count = self.picker_items(&picker.kind).len();
        let select = |app: &mut App, index: usize| {
            if let Mode::Picker(p) = &mut app.mode {
                p.selected = index.min(count.saturating_sub(1));
            }
        };
        match action {
            Action::MoveUp => select(self, picker.selected.saturating_sub(1)),
            Action::MoveDown => select(self, picker.selected + 1),
            Action::FirstRow => select(self, 0),
            Action::LastRow => select(self, count),
            Action::Cancel | Action::Quit => self.mode = Mode::Normal,
            Action::Confirm => self.choose(picker, false),
            Action::ToggleDone => self.choose(picker, true),
            _ => {}
        }
    }

    /// Choose the selected line of a list. `toggle` is for the toggle key,
    /// which turns a multi field's value on or off instead of saving.
    fn choose(&mut self, picker: Picker, toggle: bool) {
        match picker.kind {
            PickerKind::Value { item, field } => self.choose_value(item, &field, picker.selected),
            PickerKind::Multi {
                item,
                field,
                chosen,
            } => self.choose_multi(item, field, chosen, picker.selected, toggle),
            PickerKind::AddField { item } => self.choose_field_to_add(item, picker.selected),
            PickerKind::CardField { item } => self.choose_card_field(item, picker.selected),
            PickerKind::Section { item } => self.choose_section(item, picker.selected),
            PickerKind::File { item } => self.choose_file(item, picker.selected),
            PickerKind::Parent { item } => self.choose_parent(item, picker.selected),
            PickerKind::View => {
                self.mode = Mode::Normal;
                if picker.selected < self.db.views.len() && picker.selected != self.view {
                    self.view = picker.selected;
                    self.refresh(false);
                }
            }
            PickerKind::Sort => {
                self.mode = Mode::Normal;
                let field = picker
                    .selected
                    .checked_sub(1)
                    .and_then(|i| self.fields.iter().nth(i))
                    .map(|f| f.name.clone());
                let current = self.sort();
                let new_sort = field.map(|field| {
                    let descending = match current.first() {
                        // Choosing the field that's already first flips it.
                        Some(k) if k.field == field => !k.descending,
                        _ => false,
                    };
                    vec![SortKey { field, descending }]
                });
                if let Some(state) = self.state_mut() {
                    state.sort = new_sort;
                }
                self.refresh(true);
            }
            PickerKind::Columns => {
                // The list stays open, so several columns can be changed.
                let field = picker
                    .selected
                    .checked_sub(1)
                    .and_then(|i| self.column_choices().into_iter().nth(i))
                    .map(|f| f.name.clone());
                let mut columns = self.columns();
                match field {
                    None => {
                        if let Some(state) = self.state_mut() {
                            state.columns = None;
                        }
                    }
                    Some(name) => {
                        if let Some(pos) = columns.iter().position(|c| *c == name) {
                            // Cards always show their title, so a board can
                            // have no card fields.
                            if columns.len() == 1 && !self.is_board() {
                                self.info("At least one column has to be shown.");
                                return;
                            }
                            columns.remove(pos);
                        } else {
                            columns.push(name);
                        }
                        if let Some(state) = self.state_mut() {
                            state.columns = Some(columns);
                        }
                    }
                }
                self.move_column(0);
            }
        }
    }

    // ---- the filter bar ---------------------------------------------------

    fn open_filter(&mut self) {
        let before = self.state().filter.clone();
        let text = before.as_ref().map(|f| f.text.clone()).unwrap_or_default();
        self.mode = Mode::Filter(FilterBar {
            input: TextInput::new(&text),
            before,
            error: None,
        });
    }

    fn update_filter(&mut self, action: Action) {
        let Mode::Filter(bar) = &mut self.mode else {
            return;
        };
        match action {
            Action::Input(edit) => {
                bar.input.edit(edit);
                self.preview_filter();
            }
            Action::Confirm => {
                if bar.error.is_none() {
                    self.mode = Mode::Normal;
                }
            }
            Action::Cancel | Action::Quit => {
                let before = bar.before.clone();
                if let Some(state) = self.state_mut() {
                    state.filter = before;
                }
                self.mode = Mode::Normal;
                self.refresh(true);
            }
            _ => {}
        }
    }

    /// Apply the filter bar's text as it's typed. If it isn't a valid filter
    /// yet, keep the last one that was.
    fn preview_filter(&mut self) {
        let Mode::Filter(bar) = &mut self.mode else {
            return;
        };
        let text = bar.input.text().trim().to_string();
        let filter = if text.is_empty() {
            bar.error = None;
            None
        } else {
            let checked = Filter::parse_inline(&text)
                .map_err(|e| Problem::of(&e))
                .and_then(
                    |filter| match query::check_filter(&filter, &self.fields, false) {
                        Ok(()) => Ok(filter),
                        Err(p) => Err(Problem::new(p.to_string(), p.help)),
                    },
                );
            match checked {
                Ok(filter) => {
                    bar.error = None;
                    Some(ActiveFilter { text, filter })
                }
                Err(problem) => {
                    bar.error = Some(problem);
                    return;
                }
            }
        };
        if let Some(state) = self.state_mut() {
            state.filter = filter;
        }
        self.refresh(true);
    }

    // ---- recomputing rows -------------------------------------------------

    /// What identifies the selected item, so it can be selected again after
    /// the rows change: its title, file and line.
    fn selection(&self) -> Option<Selection> {
        let item = self.selected_item()?;
        Some(Selection {
            title: item.title.clone(),
            file: item.file.clone(),
            line: item.line,
        })
    }

    /// Recompute the fields and the current view's rows. With `keep_item`,
    /// the same item stays selected if it's still there.
    fn refresh(&mut self, keep_item: bool) {
        let keep = if keep_item { self.selection() } else { None };
        self.refresh_keeping(keep);
    }

    /// Recompute the fields and rows, and select the item `keep` identifies
    /// if it's still there.
    fn refresh_keeping(&mut self, keep: Option<Selection>) {
        self.fields = Fields::resolve(&self.loaded.config, &self.db, self.docs.items());
        let source = query::source_rows(self.docs.items(), &self.db.source);
        self.total = source.len();

        let mut rows = source;
        let view_filter = self.current_view().and_then(|v| v.filter()).cloned();
        let bar_filter = self.state().filter.as_ref().map(|f| f.filter.clone());
        for filter in view_filter.iter().chain(bar_filter.iter()) {
            rows = query::filter_rows(self.docs.items(), &self.fields, &rows, filter, self.today);
        }
        query::sort_rows(self.docs.items(), &self.fields, &mut rows, &self.sort());
        self.rows = rows;
        self.groups = match self.current_view() {
            Some(ViewConfig::Board(board)) => query::group_rows(
                self.docs.items(),
                &self.fields,
                &self.rows,
                &board.group_by,
                board.hide_empty_groups,
            ),
            _ => Vec::new(),
        };

        // The same title in the same file, nearest the old line, in case it
        // moved.
        let found = keep.and_then(|keep| {
            self.find(
                |it| it.title == keep.title && it.file == keep.file,
                |it| it.line.abs_diff(keep.line),
            )
        });
        match found {
            Some((column, row)) => self.select_at(column, row),
            None => {
                self.move_column(0);
                self.select_row(self.state().selected);
            }
        }
        self.move_column(0);
    }

    /// Where an item that `matches` is: its column (on a board) and row.
    /// If several match, the one with the lowest `distance`.
    fn find(
        &self,
        matches: impl Fn(&Item) -> bool,
        distance: impl Fn(&Item) -> usize,
    ) -> Option<(Option<usize>, usize)> {
        let items = self.items();
        let lists: Vec<(Option<usize>, &[usize])> = if self.is_board() {
            self.groups
                .iter()
                .enumerate()
                .map(|(i, g)| (Some(i), g.rows.as_slice()))
                .collect()
        } else {
            vec![(None, self.rows.as_slice())]
        };
        lists
            .into_iter()
            .flat_map(|(column, rows)| {
                rows.iter()
                    .enumerate()
                    .map(move |(row, &item)| (column, row, item))
            })
            .filter_map(|(column, row, item)| items.get(item).map(|it| (column, row, it)))
            .filter(|(_, _, it)| matches(it))
            .min_by_key(|(_, _, it)| distance(it))
            .map(|(column, row, _)| (column, row))
    }

    /// Select a row, and on a board its column first.
    fn select_at(&mut self, column: Option<usize>, row: usize) {
        if let (Some(column), Some(state)) = (column, self.state_mut()) {
            state.column = column;
        }
        self.select_row(row);
    }

    /// Select the item on a line of a file. Returns whether it's one of the
    /// rows.
    fn select_spot(&mut self, (file, line): Spot) -> bool {
        let name = self.docs.files().get(file).map(|f| f.name.clone());
        match self.find(|it| it.line == line && it.file == name, |_| 0) {
            Some((column, row)) => {
                self.select_at(column, row);
                true
            }
            None => false,
        }
    }

    fn info(&mut self, text: &str) {
        self.message = Some(Message {
            text: text.to_string(),
            is_error: false,
        });
    }

    fn error(&mut self, text: &str) {
        self.message = Some(Message {
            text: text.to_string(),
            is_error: true,
        });
    }
}

/// Whether two paths are the same file, even if one is written differently
/// or the file was just replaced.
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || real_path(a) == real_path(b)
}

/// A path with its symlinks resolved. The file may be missing (it's being
/// replaced, or it's gone), so then just its folder's are.
pub fn real_path(p: &Path) -> PathBuf {
    if let Ok(c) = std::fs::canonicalize(p) {
        return c;
    }
    match (
        p.parent().and_then(|d| std::fs::canonicalize(d).ok()),
        p.file_name(),
    ) {
        (Some(dir), Some(name)) => dir.join(name),
        _ => p.to_path_buf(),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}
