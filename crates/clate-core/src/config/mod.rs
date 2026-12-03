//! The config format. These types are the only definition of it: config files
//! are checked against them, and the JSON Schema is generated from them.
//!
//! The default value of every setting is in `defaults.yaml`, which is built
//! into the binary and loaded underneath the user's config files. Nothing in
//! here has a default of its own. Settings are `Option`s only where leaving
//! them out means something other than a value (no `label` shows the field's
//! name, no `filter` shows every row, and so on).

mod de;
pub mod edit;
pub mod error;
mod filter;
pub mod init;
mod keys;
mod load;
mod schema;
mod style;
pub mod tree;
mod values;
mod yaml;

use std::path::{Path, PathBuf};

use indexmap::IndexMap;

use crate::discover::Glob;
use schemars::JsonSchema;
use serde::Deserialize;

pub use error::{ConfigError, ConfigErrorKind};
pub use filter::{Clause, Condition, Filter, Operator};
pub use keys::{KeyCode, KeyList, KeySpec};
pub use load::{
    Layer, LayerKind, LoadOptions, Loaded, find_project_config, load, user_config_path,
};
pub use schema::{schema, schema_json};
pub use style::{Color, ResolvedTheme, Style, ThemeError, ThemeSlot, resolve_theme};

pub(crate) use de::{allowed, error_with_help};

/// The built-in defaults: every setting, with its default value.
pub const DEFAULTS_YAML: &str = include_str!("defaults.yaml");

/// The name the project config file is looked for under.
pub const PROJECT_CONFIG_NAME: &str = "clate.yaml";

/// The names of the built-in fields every item has.
pub const BUILT_IN_FIELDS: [&str; 3] = ["title", "done", "section"];

/// The built-in field for the file an item is in. Only databases with a
/// glob source have it; elsewhere `file` is an ordinary attribute.
pub const FILE_FIELD: &str = "file";

/// The built-in field for the entry an entry is inside. Only databases of
/// entries have it; elsewhere `parent` is an ordinary attribute.
pub const PARENT_FIELD: &str = "parent";

/// Names that mean something in filters, so they can't be field names.
pub const RESERVED_NAMES: [&str; 3] = ["any", "all", "none"];

/// A clate config: every setting, after all layers have been combined.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "clate config")]
pub struct Config {
    /// The version of the config format. Must be 1.
    pub version: u32,
    pub syntax: Syntax,
    pub editor: Editor,
    pub external_editor: ExternalEditor,
    /// The theme to use: a built-in one (`terminal`, `tokyo-night`,
    /// `gruvbox`, `nord`) or one from `themes`.
    pub theme: String,
    /// Themes, by name. Add your own, or override parts of a built-in one.
    pub themes: IndexMap<String, Theme>,
    pub keys: Keys,
    pub home: Home,
    pub pane: Pane,
    pub defaults: Defaults,
    /// Types of item, by name. An item's type is the value of its
    /// `type_field` attribute, like `type:: task`.
    pub types: IndexMap<String, TypeConfig>,
    /// The attribute that holds an item's type.
    pub type_field: String,
    /// Databases, by name. Each one shows the list items of a Markdown file.
    pub databases: IndexMap<String, Database>,
}

/// A type of item, like `task`: fields that items of the type have.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TypeConfig {
    /// The type's fields, by attribute name. They show as columns for items
    /// of the type, and when an item's type is set in clate, the ones with
    /// a `default` are added to it. A database's own `fields` win over
    /// these, and so does a type listed before this one.
    pub fields: IndexMap<String, FieldConfig>,
}

/// The start screen, shown when clate is run without a file. It lists the
/// databases in the configs it finds, and the Markdown files in the current
/// folder and the folders below it, skipping hidden ones and anything a
/// `.gitignore` leaves out.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Home {
    /// The extensions of the files to list, like `md`. Case doesn't matter.
    pub extensions: Vec<String>,
    /// How many folders below the current one to look in. 0 is only the
    /// current folder.
    pub max_depth: usize,
}

/// The reading pane, under the table or board: the selected item's text.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pane {
    /// Whether it's open when clate starts. `toggle_pane` opens and closes
    /// it.
    pub open: bool,
    /// How many lines high it is, at most. It takes at most half the
    /// screen.
    pub height: u16,
}

/// How list items and attributes are written in the Markdown file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Syntax {
    /// What goes between an attribute's key and its value, as in
    /// `status:: done`. `~~` works too, but `~~x~~` means strikethrough in
    /// other Markdown tools.
    pub separator: String,
    /// Which list items are rows.
    pub rows: RowMode,
    /// Which list items are rows in a file that no database is set up for,
    /// like a README.
    pub rows_without_database: RowMode,
    /// For a database of entries, the level of the highest entry heading:
    /// 3 for `###`. Set from the database's `items` and `entry_level`, not
    /// written in `syntax`. `None` reads list items.
    #[serde(skip)]
    #[schemars(skip)]
    pub entry_level: Option<usize>,
}

/// Which list items are rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RowMode {
    /// Items that aren't nested inside another item.
    TopLevel,
    /// Items at any depth that have at least one attribute.
    Tagged,
    /// Every item at any depth.
    All,
    /// Items at any depth that have a checkbox or at least one attribute:
    /// tasks and records, not bullets of prose.
    Marked,
}

/// How editing behaves.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Editor {
    /// Save the file after every edit. If off, save with the `save` key.
    pub autosave: bool,
    /// Ask before deleting an item.
    pub confirm_delete: bool,
    /// How long to wait after the Markdown file or a config file changes
    /// before reloading it, in milliseconds. Saving a file often changes it
    /// several times in a row.
    pub reload_delay_ms: u64,
}

/// The editor that `open_file` and `edit_config` open files in. clate
/// waits for it to close, then reloads what changed. Only your user config
/// and `--set` can set it, not a project's clate.yaml: that can come from
/// anyone, so it mustn't choose a program for clate to run.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExternalEditor {
    /// Commands to try, in order. `$NAME` is an environment variable, used if
    /// it's set; any other command is used if it's installed. A command can
    /// have arguments, separated by spaces, like `code --wait`.
    pub command: Vec<String>,
    /// The arguments after the command. `{file}` is the file's path, and
    /// `{line}` the line to start on, counting from 1.
    pub args: Vec<String>,
}

/// A colour theme. A theme with a `base` starts from that theme, and only
/// needs the slots it changes. A theme without one must set every slot.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    /// Another theme to start from.
    pub base: Option<String>,
    /// The background.
    pub bg: Option<ThemeSlot>,
    /// Normal text.
    pub fg: Option<ThemeSlot>,
    /// Less important text, such as empty values and hints.
    pub muted: Option<ThemeSlot>,
    /// Highlights, such as the active view.
    pub accent: Option<ThemeSlot>,
    /// Borders and separators.
    pub border: Option<ThemeSlot>,
    /// The selected row or card.
    pub selection: Option<ThemeSlot>,
    /// Column headers and titles.
    pub header: Option<ThemeSlot>,
    pub error: Option<ThemeSlot>,
    pub warning: Option<ThemeSlot>,
    pub success: Option<ThemeSlot>,
}

/// Keybindings: each action has a key, or a list of keys. Keys are written
/// like `enter`, `x`, `ctrl+r`, `shift+tab` or `f5`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Keys {
    pub move_up: KeyList,
    pub move_down: KeyList,
    pub move_left: KeyList,
    pub move_right: KeyList,
    /// Go to the first row.
    pub first_row: KeyList,
    /// Go to the last row.
    pub last_row: KeyList,
    pub page_up: KeyList,
    pub page_down: KeyList,
    /// Edit the selected cell.
    pub edit: KeyList,
    pub toggle_done: KeyList,
    pub new_item: KeyList,
    pub delete_item: KeyList,
    /// Add an attribute to the selected item.
    pub add_field: KeyList,
    /// Change the sort order (until you quit).
    pub sort: KeyList,
    /// Open the filter bar.
    pub filter: KeyList,
    /// Choose which columns are shown, or on a board which fields are on
    /// the cards (until you quit).
    pub columns: KeyList,
    /// In a table, show the selected cell's whole value, for one that's cut
    /// short. On an entry, show its text.
    pub expand: KeyList,
    /// Show or hide the reading pane, which shows the selected item's text.
    pub toggle_pane: KeyList,
    /// In a file that no database is set up for, show every list item, or
    /// only the ones with a checkbox or fields again.
    pub show_all_items: KeyList,
    /// Read the file as a page, or go back to the table or board.
    pub toggle_page: KeyList,
    /// Move the selected card to the column on its left, which changes the
    /// board's `group_by` field.
    pub move_card_left: KeyList,
    /// Move the selected card to the column on its right.
    pub move_card_right: KeyList,
    /// Back out one step: close an error message, then clear the filter,
    /// then go to the start screen, to open another file or database.
    pub back: KeyList,
    /// Open the selected item's file in the external editor, at its line.
    /// On the start screen, the selected file.
    pub open_file: KeyList,
    /// Open the config in the external editor: the file the database is
    /// in, or the folder's `clate.yaml`, which is made if there isn't one.
    pub edit_config: KeyList,
    /// On the start screen: add a database to the folder's `clate.yaml`.
    pub new_database: KeyList,
    pub next_view: KeyList,
    pub prev_view: KeyList,
    /// Pick a view from a list.
    pub pick_view: KeyList,
    /// Save the view, with the filter, sort and columns set in the app, as
    /// a new view in the config.
    pub save_view: KeyList,
    pub undo: KeyList,
    pub redo: KeyList,
    /// Save the file (when `editor.autosave` is off).
    pub save: KeyList,
    /// Confirm a dialog or an input.
    pub confirm: KeyList,
    /// Close a dialog or an input without changing anything.
    pub cancel: KeyList,
    /// In the edit bar, fill in the first value suggested; press it again
    /// for the next.
    pub complete: KeyList,
    pub help: KeyList,
    pub quit: KeyList,
}

/// The settings that every database, field and view starts from. Settings
/// written on a database, field or view itself replace these.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    pub database: DatabaseDefaults,
    pub field: FieldDefaults,
    pub date: DateDefaults,
    pub select: SelectDefaults,
    pub multi: MultiDefaults,
    pub view: ViewDefaults,
    pub table: TableDefaults,
    pub board: BoardDefaults,
}

/// What every database starts with.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseDefaults {
    pub fields: IndexMap<String, FieldConfig>,
    /// The views of a database that doesn't list its own.
    pub views: Vec<ViewConfig>,
    pub new_items: NewItems,
    /// Fields to set when an item is ticked, for every database.
    pub when_done: IndexMap<String, String>,
    /// Fields to set when an item is unticked, for every database.
    pub when_undone: IndexMap<String, String>,
    /// The heading ticked items move under, for every database.
    pub archive: Option<String>,
    /// What every database's rows are: list items or entries.
    pub items: ItemKind,
    /// The level of entry headings, for every database of entries.
    pub entry_level: usize,
}

/// What every field starts with.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FieldDefaults {
    /// The type of a field that doesn't set one.
    #[serde(rename = "type")]
    pub field_type: FieldType,
    pub hidden: bool,
}

/// What every date field starts with.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DateDefaults {
    /// How dates are shown, strftime-style. Guessed date fields use it too.
    pub format: String,
}

/// What every select field starts with.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectDefaults {
    pub options: Vec<SelectOption>,
    pub strict: bool,
}

/// What every multi field starts with.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MultiDefaults {
    pub options: Vec<SelectOption>,
    pub strict: bool,
    pub separator: String,
}

/// What every view starts with.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewDefaults {
    /// The type of a view that doesn't set one.
    #[serde(rename = "type")]
    pub view_type: ViewType,
    pub sort: Vec<SortKey>,
}

/// What every table view starts with.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TableDefaults {
    pub max_column_width: u16,
    pub empty_cell: String,
}

/// What every board view starts with.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardDefaults {
    pub card: Vec<String>,
    pub hide_empty_groups: bool,
    pub column_width: u16,
}

/// A database: the list items of a Markdown file, with its fields and views.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Database {
    pub source: Source,
    /// Field settings, by attribute name. Attributes that aren't listed get
    /// a guessed type. The built-in fields `title`, `done` and `section`
    /// accept `label`, `width` and `hidden`.
    pub fields: IndexMap<String, FieldConfig>,
    pub views: Vec<ViewConfig>,
    pub new_items: NewItems,
    /// Fields to set when an item is ticked with `toggle_done`, by name:
    /// `{ status: done, completed: today }`. A date like `today` is written
    /// as the date, for a date field or a field without a type. An empty
    /// value removes the field.
    pub when_done: IndexMap<String, String>,
    /// Fields to set when an item is unticked: `{ status: todo, completed:
    /// "" }`.
    pub when_undone: IndexMap<String, String>,
    /// A heading that ticked items move under, in a heading named after
    /// their own section, and that unticked items move back out of. `null`
    /// for none.
    pub archive: Option<String>,
    /// What the rows are: `list` items, or `entries`, which are headings
    /// with `key:: value` lines under them.
    pub items: ItemKind,
    /// For `entries`: the level of the top entry headings, 3 for `###`.
    /// Shallower headings are sections, and deeper ones with fields are
    /// child entries.
    pub entry_level: usize,
    /// Whether this is no database of the config's, but one made from
    /// `defaults.database` for a file that has none.
    #[serde(skip)]
    #[schemars(skip)]
    pub from_defaults: bool,
}

/// What a database's rows are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    /// List items, like `- Fix form status:: todo`.
    List,
    /// Headings with `key:: value` lines under them.
    Entries,
}

/// How items added with `new_item` are written.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewItems {
    /// Whether a new item gets a checkbox: `like_above` (if the item it goes
    /// below has one), `always` or `never`.
    pub checkbox: NewItemCheckbox,
    /// Where a new item goes when no row is selected: `top`, above the first
    /// item (of the database's section, if it has one), or `bottom`, below
    /// the last. With a row selected, it goes below that row.
    pub without_selection: NewItemPlace,
}

/// Where a new item goes when no row is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NewItemPlace {
    Top,
    Bottom,
}

/// Whether a new item gets a checkbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NewItemCheckbox {
    /// If the item it goes below has one.
    LikeAbove,
    Always,
    Never,
}

/// Where a database's items come from: a file (`notes.md`), the files a glob
/// matches (`{ glob: "notes/**/*.md" }`), and with `section`, only the items
/// under headings with that text (`{ file: notes.md, section: Admin }`).
/// Paths are relative to the config file they're written in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub files: SourceFiles,
    /// Only items under headings with this text, including the headings
    /// below them.
    pub section: Option<String>,
}

/// The files a source reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceFiles {
    /// One Markdown file.
    File(PathBuf),
    /// The files in `folder` and below whose paths from `folder` match
    /// `pattern` and none of `exclude` (see [`crate::discover::Glob`]).
    Glob {
        folder: PathBuf,
        pattern: String,
        exclude: Vec<String>,
    },
}

impl SourceFiles {
    /// The glob a glob source matches files with, `exclude` included. `None`
    /// for one file, or a glob that can't be read (loading the config
    /// checks them).
    pub fn glob(&self) -> Option<Glob> {
        match self {
            SourceFiles::Glob {
                pattern, exclude, ..
            } => Glob::excluding(pattern, exclude).ok(),
            SourceFiles::File(_) => None,
        }
    }
}

impl Source {
    /// A source that's one whole file.
    pub fn file_source(path: PathBuf) -> Source {
        Source {
            files: SourceFiles::File(path),
            section: None,
        }
    }

    /// The file, if the source is one file.
    pub fn file(&self) -> Option<&Path> {
        match &self.files {
            SourceFiles::File(path) => Some(path),
            SourceFiles::Glob { .. } => None,
        }
    }

    /// Whether the source can be more than one file, so its items have a
    /// `file` field.
    pub fn is_glob(&self) -> bool {
        matches!(self.files, SourceFiles::Glob { .. })
    }
}

/// The type of a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    /// Guessed from the values in the file.
    Auto,
    Text,
    Number,
    Date,
    Bool,
    Select,
    Multi,
    /// A short ID that clate writes once, unique in the database.
    Id,
}

impl FieldType {
    pub const ALL: [FieldType; 8] = [
        FieldType::Auto,
        FieldType::Text,
        FieldType::Number,
        FieldType::Date,
        FieldType::Bool,
        FieldType::Select,
        FieldType::Multi,
        FieldType::Id,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FieldType::Auto => "auto",
            FieldType::Text => "text",
            FieldType::Number => "number",
            FieldType::Date => "date",
            FieldType::Bool => "bool",
            FieldType::Select => "select",
            FieldType::Multi => "multi",
            FieldType::Id => "id",
        }
    }
}

/// A field's settings. `type` picks which other settings it has.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(tag = "type")]
pub enum FieldConfig {
    Auto(AutoField),
    Text(TextField),
    Number(NumberField),
    Date(DateField),
    Bool(BoolField),
    Select(SelectField),
    Multi(MultiField),
    Id(IdField),
}

/// A short ID, like `t7k2m9`: six lowercase letters and digits, without
/// ones that look alike. clate writes a new one when an item gets a type
/// with this field, or is added to a database with it, and never changes
/// it after. An ID that two items have is shown as a mistake.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IdField {
    /// The column header. The field's name if not set.
    pub label: Option<String>,
    /// The column width. Fits the values if not set.
    pub width: Option<u16>,
    /// Don't show the field unless a view lists it.
    pub hidden: bool,
}

/// A field whose type is guessed from its values: `YYYY-MM-DD` is a date, a
/// number is a number, `true`/`false` is a bool, and anything else is text.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutoField {
    /// The column header. The field's name if not set.
    pub label: Option<String>,
    /// The column width. Fits the values if not set.
    pub width: Option<u16>,
    /// Don't show the field unless a view lists it.
    pub hidden: bool,
    /// The value given to new items.
    #[schemars(schema_with = "values::scalar_schema")]
    pub default: Option<String>,
}

/// Any text.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextField {
    /// The column header. The field's name if not set.
    pub label: Option<String>,
    /// The column width. Fits the values if not set.
    pub width: Option<u16>,
    /// Don't show the field unless a view lists it.
    pub hidden: bool,
    /// The value given to new items.
    #[schemars(schema_with = "values::scalar_schema")]
    pub default: Option<String>,
}

/// A number, like `18.5`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NumberField {
    /// The column header. The field's name if not set.
    pub label: Option<String>,
    /// The column width. Fits the values if not set.
    pub width: Option<u16>,
    /// Don't show the field unless a view lists it.
    pub hidden: bool,
    /// The value given to new items.
    #[schemars(schema_with = "values::scalar_schema")]
    pub default: Option<String>,
    /// How many decimals to show. Shown as written if not set.
    pub decimals: Option<u8>,
}

/// A date, written `YYYY-MM-DD` in the file.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DateField {
    /// The column header. The field's name if not set.
    pub label: Option<String>,
    /// The column width. Fits the values if not set.
    pub width: Option<u16>,
    /// Don't show the field unless a view lists it.
    pub hidden: bool,
    /// The value given to new items: a date, or `today`, `+7d`, `-2w`, `+1m`.
    #[schemars(schema_with = "values::scalar_schema")]
    pub default: Option<String>,
    /// How dates are shown, strftime-style, like `%d %b`.
    pub format: String,
}

/// `true` or `false`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoolField {
    /// The column header. The field's name if not set.
    pub label: Option<String>,
    /// The column width. Fits the values if not set.
    pub width: Option<u16>,
    /// Don't show the field unless a view lists it.
    pub hidden: bool,
    /// The value given to new items.
    #[schemars(schema_with = "values::scalar_schema")]
    pub default: Option<String>,
}

/// One of a list of options.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectField {
    /// The column header. The field's name if not set.
    pub label: Option<String>,
    /// The column width. Fits the values if not set.
    pub width: Option<u16>,
    /// Don't show the field unless a view lists it.
    pub hidden: bool,
    /// The value given to new items.
    #[schemars(schema_with = "values::scalar_schema")]
    pub default: Option<String>,
    /// The options, in order. This order is used for sorting and for board
    /// columns.
    pub options: Vec<SelectOption>,
    /// Reject values that aren't one of the options.
    pub strict: bool,
}

/// Several options, written `a, b, c`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MultiField {
    /// The column header. The field's name if not set.
    pub label: Option<String>,
    /// The column width. Fits the values if not set.
    pub width: Option<u16>,
    /// Don't show the field unless a view lists it.
    pub hidden: bool,
    /// The value given to new items.
    #[schemars(schema_with = "values::scalar_schema")]
    pub default: Option<String>,
    /// The options, in order.
    pub options: Vec<SelectOption>,
    /// Reject values that aren't one of the options.
    pub strict: bool,
    /// What goes between values.
    pub separator: String,
}

/// An option of a select or multi field: a value, or `{ value, color }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption {
    pub value: String,
    pub color: Option<Color>,
}

impl FieldConfig {
    pub fn field_type(&self) -> FieldType {
        match self {
            FieldConfig::Auto(_) => FieldType::Auto,
            FieldConfig::Text(_) => FieldType::Text,
            FieldConfig::Number(_) => FieldType::Number,
            FieldConfig::Date(_) => FieldType::Date,
            FieldConfig::Bool(_) => FieldType::Bool,
            FieldConfig::Select(_) => FieldType::Select,
            FieldConfig::Multi(_) => FieldType::Multi,
            FieldConfig::Id(_) => FieldType::Id,
        }
    }

    pub fn label(&self) -> Option<&str> {
        match self {
            FieldConfig::Auto(f) => f.label.as_deref(),
            FieldConfig::Text(f) => f.label.as_deref(),
            FieldConfig::Number(f) => f.label.as_deref(),
            FieldConfig::Date(f) => f.label.as_deref(),
            FieldConfig::Bool(f) => f.label.as_deref(),
            FieldConfig::Select(f) => f.label.as_deref(),
            FieldConfig::Multi(f) => f.label.as_deref(),
            FieldConfig::Id(f) => f.label.as_deref(),
        }
    }

    pub fn width(&self) -> Option<u16> {
        match self {
            FieldConfig::Auto(f) => f.width,
            FieldConfig::Text(f) => f.width,
            FieldConfig::Number(f) => f.width,
            FieldConfig::Date(f) => f.width,
            FieldConfig::Bool(f) => f.width,
            FieldConfig::Select(f) => f.width,
            FieldConfig::Multi(f) => f.width,
            FieldConfig::Id(f) => f.width,
        }
    }

    pub fn hidden(&self) -> bool {
        match self {
            FieldConfig::Auto(f) => f.hidden,
            FieldConfig::Text(f) => f.hidden,
            FieldConfig::Number(f) => f.hidden,
            FieldConfig::Date(f) => f.hidden,
            FieldConfig::Bool(f) => f.hidden,
            FieldConfig::Select(f) => f.hidden,
            FieldConfig::Multi(f) => f.hidden,
            FieldConfig::Id(f) => f.hidden,
        }
    }

    pub fn default_value(&self) -> Option<&str> {
        match self {
            FieldConfig::Auto(f) => f.default.as_deref(),
            FieldConfig::Text(f) => f.default.as_deref(),
            FieldConfig::Number(f) => f.default.as_deref(),
            FieldConfig::Date(f) => f.default.as_deref(),
            FieldConfig::Bool(f) => f.default.as_deref(),
            FieldConfig::Select(f) => f.default.as_deref(),
            FieldConfig::Multi(f) => f.default.as_deref(),
            FieldConfig::Id(_) => None,
        }
    }
}

/// The type of a view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ViewType {
    Table,
    Board,
}

impl ViewType {
    pub const ALL: [ViewType; 2] = [ViewType::Table, ViewType::Board];

    pub fn name(self) -> &'static str {
        match self {
            ViewType::Table => "table",
            ViewType::Board => "board",
        }
    }
}

/// A view of a database. `type` picks which other settings it has.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(tag = "type")]
pub enum ViewConfig {
    Table(TableView),
    Board(BoardView),
}

/// Rows and columns.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TableView {
    pub name: String,
    /// The columns, in order. Every field that isn't hidden if not set.
    pub columns: Option<Vec<String>>,
    /// Field names to sort by, in order. A leading `-` sorts descending.
    pub sort: Vec<SortKey>,
    /// Only show rows that match. Every row if not set.
    pub filter: Option<Filter>,
    /// The widest a column gets when it fits its values, in characters.
    /// Longer values are cut with `…`, and `expand` shows them in full. A
    /// field's own `width` isn't limited by it.
    pub max_column_width: u16,
    /// What the selected row shows in its empty cells, so you can see which
    /// fields the item doesn't have. Empty shows nothing.
    pub empty_cell: String,
}

/// Cards in columns, one column per value of a field.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardView {
    pub name: String,
    /// The field whose values are the columns. Select fields use their option
    /// order, then any other values, then "(none)".
    pub group_by: String,
    /// The fields shown on each card, under the title.
    pub card: Vec<String>,
    /// Hide columns that have no cards.
    pub hide_empty_groups: bool,
    /// How wide each column is, in characters. If the columns don't fit on
    /// screen, the board scrolls sideways.
    pub column_width: u16,
    /// Field names to sort cards by, in order. A leading `-` sorts descending.
    pub sort: Vec<SortKey>,
    /// Only show cards that match. Every card if not set.
    pub filter: Option<Filter>,
}

impl ViewConfig {
    pub fn view_type(&self) -> ViewType {
        match self {
            ViewConfig::Table(_) => ViewType::Table,
            ViewConfig::Board(_) => ViewType::Board,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            ViewConfig::Table(v) => &v.name,
            ViewConfig::Board(v) => &v.name,
        }
    }

    pub fn sort(&self) -> &[SortKey] {
        match self {
            ViewConfig::Table(v) => &v.sort,
            ViewConfig::Board(v) => &v.sort,
        }
    }

    pub fn filter(&self) -> Option<&Filter> {
        match self {
            ViewConfig::Table(v) => v.filter.as_ref(),
            ViewConfig::Board(v) => v.filter.as_ref(),
        }
    }
}

/// A field to sort by: `due`, or `-due` for descending.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortKey {
    pub field: String,
    pub descending: bool,
}

impl Config {
    /// The syntax to read a database's files with: entries at its
    /// `entry_level` if its `items` are entries, and for a file that no
    /// database is set up for, `rows_without_database`.
    pub fn syntax_for(&self, db: &Database) -> Syntax {
        let mut syntax = self.syntax.clone();
        syntax.entry_level = (db.items == ItemKind::Entries).then_some(db.entry_level);
        if db.from_defaults {
            syntax.rows = syntax.rows_without_database;
        }
        syntax
    }

    /// The type called `name`, in any case.
    pub fn type_named(&self, name: &str) -> Option<(&str, &TypeConfig)> {
        let name = name.trim();
        self.types
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(k, t)| (k.as_str(), t))
    }

    /// The database to open for a Markdown file: the first one whose source
    /// is that file, or else the first whose glob matches it, with only that
    /// file as its source. If there's none, one with the default settings,
    /// named after the file.
    pub fn database_for_file(&self, path: &Path) -> (String, Database) {
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let wanted = real(path);
        for (name, db) in &self.databases {
            if db.source.file().is_some_and(|file| real(file) == wanted) {
                return (name.clone(), db.clone());
            }
        }
        for (name, db) in &self.databases {
            let (SourceFiles::Glob { folder, .. }, Some(glob)) =
                (&db.source.files, db.source.files.glob())
            else {
                continue;
            };
            let matches = wanted
                .strip_prefix(real(folder))
                .is_ok_and(|relative| glob.matches(relative));
            if matches {
                let mut db = db.clone();
                db.source.files = SourceFiles::File(path.to_path_buf());
                return (name.clone(), db);
            }
        }
        let name = path.file_stem().map_or_else(
            || path.display().to_string(),
            |s| s.to_string_lossy().into_owned(),
        );
        (
            name,
            Database {
                source: Source::file_source(path.to_path_buf()),
                fields: self.defaults.database.fields.clone(),
                views: self.defaults.database.views.clone(),
                new_items: self.defaults.database.new_items.clone(),
                when_done: self.defaults.database.when_done.clone(),
                when_undone: self.defaults.database.when_undone.clone(),
                archive: self.defaults.database.archive.clone(),
                items: self.defaults.database.items,
                entry_level: self.defaults.database.entry_level,
                from_defaults: true,
            },
        )
    }
}
