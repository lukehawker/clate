//! The start screen, shown when clate is run without a file: the databases
//! in the configs it finds, and the Markdown files in the current folder and
//! the folders below it. Choosing one asks the session to open it (see
//! [`crate::session`]). Nothing here touches the terminal.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use clate_core::config::init::{NEW_CONFIG, StarterSource, database_entry};
use clate_core::config::{
    self, Config, Home as Settings, LayerKind, LoadOptions, PROJECT_CONFIG_NAME, Source,
    SourceFiles, Syntax,
};
use clate_core::discover::Glob;
use clate_core::parser::is_valid_key;
use clate_core::writer::save_text;
use clate_core::{Document, discover, query};
use ratatui::crossterm::event::KeyEvent;

use crate::app::{Action, Message, Problem, Report, read_markdown, read_source, real_path};
use crate::external::External;
use crate::keymap::KeyMap;
use crate::theme::Theme;
use crate::ui::input::TextInput;

/// A line of the start screen's list.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// A database in a config.
    Database {
        name: String,
        /// The config it's in, or `None` for the config of this folder.
        config: Option<PathBuf>,
        /// Its source, to show: `notes.md`, or `notes.md › Admin`.
        source: String,
        /// How many items it has, or `None` if its file can't be read.
        items: Option<usize>,
        /// Its source's file, if it's one file.
        file: Option<PathBuf>,
        /// The config file it's in, and the line its name is on.
        defined_in: Option<(PathBuf, usize)>,
    },
    /// A Markdown file, relative to the current folder.
    File { path: PathBuf, items: Option<usize> },
    /// A config that has a mistake, and its file if it's known.
    BadConfig {
        name: String,
        path: Option<PathBuf>,
        report: Report,
    },
    /// Add a database to the folder's config.
    NewDatabase,
    /// Make a new Markdown file.
    NewFile,
}

impl Entry {
    /// The text the filter looks in.
    fn text(&self) -> String {
        match self {
            Entry::Database { name, source, .. } => format!("{name} {source}"),
            Entry::File { path, .. } => display(path),
            Entry::BadConfig { name, .. } => name.clone(),
            Entry::NewDatabase | Entry::NewFile => String::new(),
        }
    }
}

/// What the session should open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    /// A database by name, from a config (`None` for this folder's).
    Database {
        config: Option<PathBuf>,
        name: String,
    },
    File(PathBuf),
}

/// What the start screen is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum HomeMode {
    List,
    /// Typing in the filter bar.
    Filter(TextInput),
    /// Typing a new file's name.
    NewFile {
        input: TextInput,
        error: Option<Problem>,
    },
    /// Adding a database: typing its source, then its name.
    NewDatabase {
        step: NewDatabaseStep,
        input: TextInput,
        error: Option<Problem>,
        /// What the typed text will be, if that's worth saying.
        hint: Option<String>,
    },
    Help {
        scroll: usize,
    },
    /// Showing an error in full.
    Error {
        title: String,
        report: Report,
        scroll: usize,
    },
}

/// Where adding a database is up to.
#[derive(Clone, Debug, PartialEq)]
pub enum NewDatabaseStep {
    Source,
    Name { source: NewSource },
}

/// A new database's source, as typed.
#[derive(Clone, Debug, PartialEq)]
pub enum NewSource {
    /// A file, which is made if it isn't there.
    File { path: PathBuf, exists: bool },
    /// A glob, relative to the current folder.
    Glob { pattern: String },
}

pub struct Home {
    pub cwd: PathBuf,
    /// The current folder, as shown at the top: `~/notes`.
    pub place: String,
    pub theme: Theme,
    pub keymap: KeyMap,
    pub entries: Vec<Entry>,
    /// Only entries containing this text are shown, ignoring case.
    pub filter: String,
    /// The selected entry, as an index into [`Home::visible`].
    pub selected: usize,
    pub mode: HomeMode,
    pub message: Option<Message>,
    /// How many lines of the list fit on screen. Set when drawing.
    pub viewport: Cell<usize>,
    /// How far the open pop-up can scroll. Set when drawing.
    pub popup_end: Cell<usize>,
    pub should_quit: bool,
    /// From `editor.reload_delay_ms`, for the session.
    pub reload_delay_ms: u64,
    /// A file to open in the external editor, for the terminal loop.
    pub external: Option<External>,
    settings: Settings,
    open: Option<Open>,
    /// How configs are loaded, to check one after adding a database to it.
    base: LoadOptions,
    /// The settings for this folder.
    config: Config,
    /// This folder's config file, if there is one.
    project_config: Option<PathBuf>,
    /// Whether that file has a mistake.
    project_broken: bool,
}

impl Home {
    /// Look in `base.cwd` for configs and Markdown files. A config with a
    /// mistake is listed with its error; only the built-in defaults failing
    /// is an error here.
    pub fn new(base: &LoadOptions) -> miette::Result<Home> {
        // Config paths are found with symlinks resolved, so the folder is
        // too, for paths to compare.
        let cwd = std::fs::canonicalize(&base.cwd).unwrap_or_else(|_| base.cwd.clone());
        let mut entries = Vec::new();

        // The config for this folder sets the theme, the keys and `home`.
        let here_options = LoadOptions {
            markdown: None,
            ..base.clone()
        };
        let project = base
            .config
            .as_ref()
            .map(|c| base.cwd.join(c))
            .or_else(|| config::find_project_config(&base.cwd));
        let (loaded, here_config) = match config::load(&here_options) {
            Ok(loaded) => {
                let path = loaded
                    .layers
                    .iter()
                    .find(|l| l.kind == LayerKind::Project)
                    .and_then(|l| l.path.clone());
                (loaded, path)
            }
            Err(error) => {
                // Without the project config: if that works, the mistake is
                // in it, otherwise in the user config or `--set`.
                let skipped = LoadOptions {
                    skip_project: true,
                    ..here_options.clone()
                };
                let (fallback, name, report) = match config::load(&skipped) {
                    Ok(without) => {
                        let name = project.as_ref().map_or_else(
                            || config::PROJECT_CONFIG_NAME.to_string(),
                            |p| relative(p, &cwd),
                        );
                        (without, name, error)
                    }
                    Err(error) => {
                        let built_in = config::load(&LoadOptions {
                            skip_project: true,
                            ..LoadOptions::default()
                        })?;
                        (built_in, "your user config".to_string(), error)
                    }
                };
                let path = report.location().map(|(path, _)| path);
                entries.push(Entry::BadConfig {
                    name,
                    path,
                    report: Report::config(report),
                });
                // A broken project config isn't loaded again below.
                (fallback, None)
            }
        };
        let project_broken = here_config.is_none() && project.as_ref().is_some_and(|p| p.exists());
        let project_config = here_config.clone().or(project.clone());
        let skip_in_scan = here_config.clone().or(project);
        let settings = loaded.config.home.clone();
        let found = discover::scan(&cwd, &settings);

        // Each config, with the folder it applies to and its syntax.
        let mut configs: Vec<(PathBuf, Config)> = Vec::new();
        if let Some(path) = &here_config {
            configs.push((folder_of(path), loaded.config.clone()));
        }
        let mut databases: Vec<Entry> = Vec::new();
        let mut seen: Vec<(String, SourceFiles, Option<String>)> = Vec::new();
        add_databases(&loaded, None, &cwd, &mut databases, &mut seen);
        for relative in &found.configs {
            let path = cwd.join(relative);
            if skip_in_scan.as_ref().is_some_and(|h| same(h, &path)) {
                continue;
            }
            let options = LoadOptions {
                markdown: None,
                config: Some(path.clone()),
                ..base.clone()
            };
            match config::load(&options) {
                Ok(other) => {
                    add_databases(&other, Some(&path), &cwd, &mut databases, &mut seen);
                    configs.push((folder_of(&path), other.config));
                }
                Err(error) => entries.push(Entry::BadConfig {
                    name: display(relative),
                    path: Some(path.clone()),
                    report: Report::config(error),
                }),
            }
        }
        entries.extend(databases);
        entries.push(Entry::NewDatabase);

        let mut files = Vec::new();
        for relative in &found.files {
            let path = cwd.join(relative);
            // Counted as the file opens: with its database in the nearest
            // config above it, or if it has none, only the items with a
            // checkbox or fields.
            let path = std::fs::canonicalize(&path).unwrap_or(path);
            let config = configs
                .iter()
                .filter(|(dir, _)| path.starts_with(dir))
                .max_by_key(|(dir, _)| dir.components().count())
                .map_or(&loaded.config, |(_, c)| c);
            let (_, db) = config.database_for_file(&path);
            files.push(Entry::File {
                path: relative.clone(),
                items: count(&path, &config.syntax_for(&db)),
            });
        }
        // Files with nothing to show, like a README, go after the rest.
        files.sort_by_key(|f| matches!(f, Entry::File { items: Some(0), .. }));
        entries.extend(files);
        entries.push(Entry::NewFile);

        Ok(Home {
            place: place(&cwd),
            cwd,
            theme: Theme::new(&loaded.theme),
            keymap: KeyMap::new(&loaded.config.keys),
            entries,
            filter: String::new(),
            selected: 0,
            mode: HomeMode::List,
            message: None,
            viewport: Cell::new(0),
            popup_end: Cell::new(usize::MAX),
            should_quit: false,
            reload_delay_ms: loaded.config.editor.reload_delay_ms,
            external: None,
            settings,
            open: None,
            base: base.clone(),
            config: loaded.config,
            project_config,
            project_broken,
        })
    }

    // ---- reading the state -----------------------------------------------

    /// The entries the filter lets through. Config errors and "New file…"
    /// are always shown, and "New database…" when there's no filter.
    pub fn visible(&self) -> Vec<&Entry> {
        let filter = self.filter.to_lowercase();
        self.entries
            .iter()
            .filter(|e| match e {
                Entry::BadConfig { .. } | Entry::NewFile => true,
                Entry::NewDatabase => filter.is_empty(),
                _ => e.text().to_lowercase().contains(&filter),
            })
            .collect()
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        self.visible().get(self.selected).copied()
    }

    /// How many databases and files there are, before filtering.
    pub fn counts(&self) -> (usize, usize) {
        let databases = self
            .entries
            .iter()
            .filter(|e| matches!(e, Entry::Database { .. }))
            .count();
        let files = self
            .entries
            .iter()
            .filter(|e| matches!(e, Entry::File { .. }))
            .count();
        (databases, files)
    }

    /// What to open, if something was chosen. Asking takes it.
    pub fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    // ---- keys and actions -------------------------------------------------

    pub fn action_for_key(&self, key: &KeyEvent) -> Option<Action> {
        use Action::*;
        match self.mode {
            HomeMode::List => self.keymap.action_among(
                key,
                &[
                    MoveUp,
                    MoveDown,
                    FirstRow,
                    LastRow,
                    PageUp,
                    PageDown,
                    Confirm,
                    Filter,
                    NewItem,
                    NewDatabase,
                    OpenFile,
                    EditConfig,
                    Help,
                    Cancel,
                    Quit,
                ],
            ),
            HomeMode::Filter(_) | HomeMode::NewFile { .. } | HomeMode::NewDatabase { .. } => {
                self.keymap.text_action(key)
            }
            HomeMode::Help { .. } | HomeMode::Error { .. } => self.keymap.action_among(
                key,
                &[
                    MoveUp, MoveDown, PageUp, PageDown, FirstRow, Confirm, Cancel, Help, Quit,
                ],
            ),
        }
    }

    pub fn update(&mut self, action: Action) {
        if self.message.as_ref().is_some_and(|m| !m.is_error) {
            self.message = None;
        }
        match self.mode {
            HomeMode::List => self.update_list(action),
            HomeMode::Filter(_) => self.update_filter(action),
            HomeMode::NewFile { .. } => self.update_new_file(action),
            HomeMode::NewDatabase { .. } => self.update_new_database(action),
            HomeMode::Help { .. } | HomeMode::Error { .. } => self.update_popup(action),
        }
    }

    /// Show an error in full, like a file that couldn't be opened.
    pub fn show_error(&mut self, title: &str, report: Report) {
        self.mode = HomeMode::Error {
            title: title.to_string(),
            report,
            scroll: 0,
        };
    }

    fn update_list(&mut self, action: Action) {
        let page = isize::try_from(self.viewport.get().max(1)).unwrap_or(1);
        match action {
            Action::MoveUp => self.move_by(-1),
            Action::MoveDown => self.move_by(1),
            Action::PageUp => self.move_by(-page),
            Action::PageDown => self.move_by(page),
            Action::FirstRow => self.select(0),
            Action::LastRow => self.select(usize::MAX),
            Action::Confirm | Action::Edit => self.choose(),
            Action::Filter => self.mode = HomeMode::Filter(TextInput::new(&self.filter)),
            Action::NewItem => self.start_new_file(),
            Action::NewDatabase => self.start_new_database(),
            Action::OpenFile => self.open_file(),
            Action::EditConfig => self.edit_config(),
            Action::Help => self.mode = HomeMode::Help { scroll: 0 },
            Action::Cancel => {
                if self.filter.is_empty() {
                    self.message = None;
                } else {
                    self.filter.clear();
                    self.select(0);
                }
            }
            Action::Quit => self.should_quit = true,
            _ => {}
        }
    }

    fn move_by(&mut self, delta: isize) {
        let current = isize::try_from(self.selected).unwrap_or(0);
        let target = usize::try_from(current.saturating_add(delta).max(0)).unwrap_or(0);
        self.select(target);
    }

    fn select(&mut self, index: usize) {
        self.selected = index.min(self.visible().len().saturating_sub(1));
    }

    fn choose(&mut self) {
        let Some(entry) = self.selected_entry().cloned() else {
            return;
        };
        match entry {
            Entry::Database { config, name, .. } => {
                self.open = Some(Open::Database { config, name });
            }
            Entry::File { path, .. } => self.open = Some(Open::File(self.cwd.join(path))),
            Entry::BadConfig { name, report, .. } => {
                self.show_error(&format!("Mistake in {name}"), report);
            }
            Entry::NewDatabase => self.start_new_database(),
            Entry::NewFile => self.start_new_file(),
        }
    }

    fn update_filter(&mut self, action: Action) {
        let HomeMode::Filter(input) = &mut self.mode else {
            return;
        };
        match action {
            Action::Input(edit) => {
                input.edit(edit);
                self.filter = input.text().trim().to_string();
                self.select(self.selected);
            }
            Action::Confirm => self.mode = HomeMode::List,
            Action::Cancel | Action::Quit => {
                self.filter.clear();
                self.mode = HomeMode::List;
                self.select(0);
            }
            _ => {}
        }
    }

    /// Ask for a new file's name, starting with the filter's text.
    fn start_new_file(&mut self) {
        self.mode = HomeMode::NewFile {
            input: TextInput::new(&self.filter),
            error: None,
        };
    }

    fn update_new_file(&mut self, action: Action) {
        let HomeMode::NewFile { input, error } = &mut self.mode else {
            return;
        };
        match action {
            Action::Input(edit) => {
                input.edit(edit);
                *error = None;
            }
            Action::Confirm => {
                let name = input.text().trim().to_string();
                match self.create_file(&name) {
                    Ok(path) => {
                        self.mode = HomeMode::List;
                        self.open = Some(Open::File(path));
                    }
                    Err(problem) => {
                        if let HomeMode::NewFile { error, .. } = &mut self.mode {
                            *error = Some(problem);
                        }
                    }
                }
            }
            Action::Cancel | Action::Quit => self.mode = HomeMode::List,
            _ => {}
        }
    }

    /// Make an empty Markdown file, adding the first of `home.extensions` if
    /// the name doesn't have one of them. A file that's already there is
    /// opened as it is.
    fn create_file(&self, name: &str) -> Result<PathBuf, Problem> {
        if name.is_empty() {
            let cancel = self.keymap.keys_for(&Action::Cancel);
            return Err(Problem::new(
                "type a name for the new file",
                Some(format!("{cancel} cancels")),
            ));
        }
        let path = self.with_extension(self.cwd.join(name));
        if path.is_dir() {
            return Err(Problem::new(
                format!("{} is a folder", display(&path)),
                None,
            ));
        }
        if !path.exists() {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| {
                    Problem::new(
                        format!("can't make the folder {}: {e}", dir.display()),
                        None,
                    )
                })?;
            }
            save_text(&path, "")
                .map_err(|e| Problem::new(format!("can't make {}: {e}", display(&path)), None))?;
        }
        Ok(path)
    }

    // ---- the external editor ----------------------------------------------

    /// The settings for the external editor.
    pub fn external_editor(&self) -> config::ExternalEditor {
        self.config.external_editor.clone()
    }

    /// The file to open in the external editor, if one was asked for.
    pub fn take_external(&mut self) -> Option<External> {
        self.external.take()
    }

    /// The `open_file` action: open the selected file, or a database's file,
    /// or a broken config at its mistake.
    fn open_file(&mut self) {
        let external = match self.selected_entry() {
            Some(Entry::File { path, .. }) => Some(External::markdown(self.cwd.join(path), 1)),
            Some(Entry::Database {
                file: Some(file), ..
            }) => Some(External::markdown(file.clone(), 1)),
            Some(Entry::Database { .. }) => {
                self.info("This database has several files: open it, and press e on an item.");
                None
            }
            Some(Entry::BadConfig { path, report, .. }) => {
                bad_config_location(path, report).map(|(path, line)| External::config(path, line))
            }
            _ => None,
        };
        self.external = external.or(self.external.take());
    }

    /// The `edit_config` action: open the config of the selected database at
    /// its line, or a broken config at its mistake, or the folder's config,
    /// which is made if there isn't one.
    fn edit_config(&mut self) {
        let chosen = match self.selected_entry() {
            Some(Entry::Database {
                defined_in: Some((path, line)),
                ..
            }) => Some((path.clone(), *line)),
            Some(Entry::BadConfig { path, report, .. }) => bad_config_location(path, report),
            _ => None,
        };
        if let Some((path, line)) = chosen {
            self.external = Some(External::config(path, line));
            return;
        }
        if let Some(path) = &self.project_config {
            self.external = Some(External::config(path.clone(), 1));
            return;
        }
        let path = self.cwd.join(PROJECT_CONFIG_NAME);
        match save_text(&path, NEW_CONFIG) {
            Ok(()) => {
                self.info(&format!("Made {PROJECT_CONFIG_NAME}."));
                self.external = Some(External::config(path, 1));
            }
            Err(e) => self.error(&format!("Couldn't make {PROJECT_CONFIG_NAME}: {e}")),
        }
    }

    // ---- adding a database ------------------------------------------------

    /// Ask for a new database's source: a file, starting with the selected
    /// one, or a glob.
    fn start_new_database(&mut self) {
        if self.project_broken {
            self.error(&format!(
                "{PROJECT_CONFIG_NAME} has a mistake: fix it first, so a database can be added to it."
            ));
            return;
        }
        let source = match self.selected_entry() {
            Some(Entry::File { path, .. }) => display(path),
            _ => String::new(),
        };
        self.mode = HomeMode::NewDatabase {
            step: NewDatabaseStep::Source,
            input: TextInput::new(&source),
            error: None,
            hint: None,
        };
        self.check_new_database();
    }

    fn update_new_database(&mut self, action: Action) {
        let HomeMode::NewDatabase { step, input, .. } = &mut self.mode else {
            return;
        };
        match action {
            Action::Input(edit) => {
                input.edit(edit);
                self.check_new_database();
            }
            Action::Confirm => {
                let text = input.text().trim().to_string();
                let step = step.clone();
                let result = match step {
                    NewDatabaseStep::Source => self.read_new_source(&text).map(|source| {
                        let name = self.suggested_name(&source);
                        self.mode = HomeMode::NewDatabase {
                            step: NewDatabaseStep::Name { source },
                            input: TextInput::new(&name),
                            error: None,
                            hint: None,
                        };
                        self.check_new_database();
                    }),
                    NewDatabaseStep::Name { source } => self
                        .check_new_name(&text)
                        .and_then(|()| self.add_database(&text, &source))
                        .map(|open| {
                            self.mode = HomeMode::List;
                            self.open = Some(open);
                        }),
                };
                if let (Err(problem), HomeMode::NewDatabase { error, .. }) =
                    (result, &mut self.mode)
                {
                    *error = Some(problem);
                }
            }
            Action::Cancel | Action::Quit => self.mode = HomeMode::List,
            _ => {}
        }
    }

    /// Check what's typed: say what's wrong with it, or what it will be.
    fn check_new_database(&mut self) {
        let HomeMode::NewDatabase { step, input, .. } = &self.mode else {
            return;
        };
        let text = input.text().trim().to_string();
        let (problem, hint) = match step {
            _ if text.is_empty() => (None, None),
            NewDatabaseStep::Source => match self.read_new_source(&text) {
                Ok(NewSource::Glob { pattern }) => {
                    let n = Glob::new(&pattern)
                        .map(|g| discover::glob_files(&self.cwd, &g).len())
                        .unwrap_or(0);
                    let hint = match n {
                        0 => "→ no files match yet".to_string(),
                        1 => "→ 1 file matches".to_string(),
                        n => format!("→ {n} files match"),
                    };
                    (None, Some(hint))
                }
                Ok(NewSource::File { path, exists }) => {
                    let name = self.shown(&path);
                    let hint = if !exists {
                        Some(format!("→ {name}, a new file"))
                    } else if name != text {
                        Some(format!("→ {name}"))
                    } else {
                        None
                    };
                    (None, hint)
                }
                Err(problem) => (Some(problem), None),
            },
            NewDatabaseStep::Name { .. } => (self.check_new_name(&text).err(), None),
        };
        if let HomeMode::NewDatabase { error, hint: h, .. } = &mut self.mode {
            *error = problem;
            *h = hint;
        }
    }

    /// A source as typed: a glob if it has `*`, `?`, `[` or `{` in it, or
    /// else a file, with the first of `home.extensions` added if it has none.
    fn read_new_source(&self, text: &str) -> Result<NewSource, Problem> {
        if text.is_empty() {
            return Err(Problem::new(
                "type a file, or a glob like notes/*.md",
                Some(format!("{} cancels", self.keymap.keys_for(&Action::Cancel))),
            ));
        }
        if text.contains(['*', '?', '[', '{']) {
            Glob::new(text).map_err(|e| {
                Problem::new(
                    format!("`{text}` isn't a glob that can be read: {e}"),
                    Some("`*` matches within a folder, `**` any number of folders".to_string()),
                )
            })?;
            return Ok(NewSource::Glob {
                pattern: text.to_string(),
            });
        }
        let path = self.with_extension(self.cwd.join(text));
        if path.is_dir() {
            return Err(Problem::new(
                format!("{} is a folder", display(Path::new(text))),
                Some(format!("for its files, use a glob like {text}/*.md")),
            ));
        }
        let exists = path.exists();
        Ok(NewSource::File { path, exists })
    }

    /// A name for a new database: its file's name, or the first folder in
    /// its glob, made different from the databases already there.
    fn suggested_name(&self, source: &NewSource) -> String {
        let base = match source {
            NewSource::File { path, .. } => path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            NewSource::Glob { pattern } => pattern
                .split('/')
                .find(|part| !part.contains(['*', '?', '[', '{']) && !part.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    self.cwd
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                })
                .unwrap_or_default(),
        };
        // Only the characters a name can have.
        let base: String = base
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let base = if base.chars().next().is_some_and(char::is_alphabetic) {
            base
        } else {
            format!("notes{base}")
        };
        (1..)
            .map(|n| {
                if n == 1 {
                    base.clone()
                } else {
                    format!("{base}-{n}")
                }
            })
            .find(|n| !self.config.databases.contains_key(n))
            .unwrap_or(base)
    }

    fn check_new_name(&self, name: &str) -> Result<(), Problem> {
        if name.is_empty() {
            Err(Problem::new("type a name for the database", None))
        } else if !is_valid_key(name) {
            Err(Problem::new(
                format!("`{name}` can't be a database name"),
                Some(
                    "names start with a letter and contain only letters, digits, `_` and `-`"
                        .to_string(),
                ),
            ))
        } else if self.config.databases.contains_key(name) {
            Err(Problem::new(
                format!("there's a database called `{name}` already"),
                None,
            ))
        } else {
            Ok(())
        }
    }

    /// Add a database to this folder's config, or a new `clate.yaml`, with
    /// fields guessed from its files. A file that isn't there is made. The
    /// config is loaded to check it, and put back as it was if that fails.
    fn add_database(&self, name: &str, source: &NewSource) -> Result<Open, Problem> {
        let config_path = self
            .project_config
            .clone()
            .unwrap_or_else(|| self.cwd.join(PROJECT_CONFIG_NAME));
        let config_name = display(config_path.file_name().map_or(Path::new(""), Path::new));
        let folder = real_path(config_path.parent().unwrap_or(&self.cwd));
        // Where this folder is from the config's.
        let here = real_path(&self.cwd)
            .strip_prefix(&folder)
            .map(display)
            .unwrap_or_default();

        let (items, entry_source) = match source {
            NewSource::File { path, exists } => {
                if !exists {
                    if let Some(dir) = path.parent() {
                        std::fs::create_dir_all(dir).map_err(|e| {
                            Problem::new(
                                format!("can't make the folder {}: {e}", dir.display()),
                                None,
                            )
                        })?;
                    }
                    save_text(path, "").map_err(|e| {
                        Problem::new(format!("can't make {}: {e}", self.shown(path)), None)
                    })?;
                }
                let text = read_markdown(path).map_err(|e| Problem::new(e.to_string(), None))?;
                let items = Document::parse(&text, &self.config.syntax).items;
                let real = real_path(path);
                let relative = real
                    .strip_prefix(&folder)
                    .map_or_else(|_| real.to_string_lossy().into_owned(), display);
                (items, relative)
            }
            NewSource::Glob { pattern } => {
                let source = Source {
                    files: SourceFiles::Glob {
                        folder: self.cwd.clone(),
                        pattern: pattern.clone(),
                        exclude: Vec::new(),
                    },
                    section: None,
                };
                let items = read_source(&source, &self.config.syntax)
                    .map(|(docs, _)| docs.items().to_vec())
                    .unwrap_or_default();
                let pattern = if here.is_empty() {
                    pattern.clone()
                } else {
                    format!("{}/{pattern}", escape_glob(&here))
                };
                (items, pattern)
            }
        };
        let starter = match source {
            NewSource::File { .. } => StarterSource::File(&entry_source),
            NewSource::Glob { .. } => StarterSource::Glob(&entry_source),
        };
        let entry = database_entry(&items, name, starter);

        let old = if config_path.exists() {
            Some(read_markdown(&config_path).map_err(|e| Problem::new(e.to_string(), None))?)
        } else {
            None
        };
        let text = config::edit::add_database(old.as_deref().unwrap_or(NEW_CONFIG), &entry)
            .map_err(|e| Problem::new(e, None))?;
        save_text(&config_path, &text)
            .map_err(|e| Problem::new(format!("couldn't save {config_name}: {e}"), None))?;
        // Check it loads, and put it back if it doesn't.
        let check = config::load(&LoadOptions {
            markdown: None,
            config: Some(config_path.clone()),
            ..self.base.clone()
        });
        if let Err(e) = check {
            let _ = match &old {
                Some(old) => save_text(&config_path, old),
                None => std::fs::remove_file(&config_path),
            };
            return Err(Problem::new(
                format!("the database couldn't be added: {e}"),
                None,
            ));
        }
        Ok(Open::Database {
            config: Some(config_path),
            name: name.to_string(),
        })
    }

    /// Add the first of `home.extensions` if the path doesn't have one of
    /// them.
    fn with_extension(&self, path: PathBuf) -> PathBuf {
        let has_extension = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            self.settings
                .extensions
                .iter()
                .any(|x| x.trim_start_matches('.').eq_ignore_ascii_case(e))
        });
        match self.settings.extensions.first() {
            Some(extension) if !has_extension => {
                let mut with = path.into_os_string();
                with.push(".");
                with.push(extension.trim_start_matches('.'));
                PathBuf::from(with)
            }
            _ => path,
        }
    }

    /// A path as shown: relative to the current folder if it's in it.
    fn shown(&self, path: &Path) -> String {
        display(path.strip_prefix(&self.cwd).unwrap_or(path))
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

    fn update_popup(&mut self, action: Action) {
        let scroll = match &mut self.mode {
            HomeMode::Help { scroll } | HomeMode::Error { scroll, .. } => scroll,
            _ => return,
        };
        let end = self.popup_end.get();
        match action {
            Action::MoveUp => *scroll = scroll.saturating_sub(1),
            Action::MoveDown => *scroll = scroll.saturating_add(1).min(end),
            Action::PageUp => *scroll = scroll.saturating_sub(10),
            Action::PageDown => *scroll = scroll.saturating_add(10).min(end),
            Action::FirstRow => *scroll = 0,
            Action::Cancel | Action::Confirm | Action::Help | Action::Quit => {
                self.mode = HomeMode::List;
            }
            _ => {}
        }
    }
}

/// Add a config's databases, skipping ones already listed (the user
/// config's databases are in every config).
fn add_databases(
    loaded: &config::Loaded,
    path: Option<&Path>,
    cwd: &Path,
    out: &mut Vec<Entry>,
    seen: &mut Vec<(String, SourceFiles, Option<String>)>,
) {
    let config = &loaded.config;
    for (name, db) in &config.databases {
        let key = (
            name.clone(),
            db.source.files.clone(),
            db.source.section.clone(),
        );
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let shown = |path: &Path| display(path.strip_prefix(cwd).unwrap_or(path));
        let mut source = match &db.source.files {
            SourceFiles::File(file) => shown(&cwd.join(file)),
            SourceFiles::Glob {
                folder, pattern, ..
            } => {
                let folder = shown(folder);
                if folder.is_empty() {
                    pattern.clone()
                } else {
                    format!("{folder}/{pattern}")
                }
            }
        };
        if let Some(section) = &db.source.section {
            source.push_str(&format!(" › {section}"));
        }
        out.push(Entry::Database {
            name: name.clone(),
            config: path.map(Path::to_path_buf),
            source,
            items: count_source(&db.source, &config.syntax_for(db)),
            file: db.source.file().map(Path::to_path_buf),
            defined_in: defined_in(loaded, name),
        });
    }
}

/// Where a broken config's mistake is, or the start of its file.
fn bad_config_location(path: &Option<PathBuf>, report: &Report) -> Option<(PathBuf, usize)> {
    report
        .location()
        .or_else(|| path.clone().map(|path| (path, 1)))
}

/// A path with the characters a glob gives meaning to escaped.
fn escape_glob(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            let escape = matches!(c, '*' | '?' | '[' | ']' | '{' | '}' | '\\');
            escape.then_some('\\').into_iter().chain(std::iter::once(c))
        })
        .collect()
}

/// The config file a database is in, and the line its name is on.
fn defined_in(loaded: &config::Loaded, name: &str) -> Option<(PathBuf, usize)> {
    let entry = loaded.tree.get("databases")?.as_map()?.get(name)?;
    let file = loaded.sources.get(entry.key_spot.source)?;
    let path = file.path.clone()?;
    let offset = entry.key_spot.offset.min(file.text.len());
    Some((path, file.text[..offset].matches('\n').count() + 1))
}

/// How many rows a database's source has. `None` if it can't be read.
fn count_source(source: &config::Source, syntax: &Syntax) -> Option<usize> {
    let (docs, _) = read_source(source, syntax).ok()?;
    Some(query::source_rows(docs.items(), source).len())
}

/// How many rows a file has. `None` if it can't be read.
fn count(path: &Path, syntax: &Syntax) -> Option<usize> {
    let text = read_markdown(path).ok()?;
    Some(Document::parse(&text, syntax).items.len())
}

/// A path as shown, relative to the current folder if it's inside it.
fn relative(path: &Path, cwd: &Path) -> String {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    display(path.strip_prefix(cwd).unwrap_or(&path))
}

fn folder_of(path: &Path) -> PathBuf {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    path.parent().map_or_else(PathBuf::new, Path::to_path_buf)
}

fn same(a: &Path, b: &Path) -> bool {
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canonical(a) == canonical(b)
}

/// A path as shown, with `/` between folders.
fn display(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The current folder as shown at the top, with `~` for the home folder.
fn place(cwd: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home.as_ref().and_then(|h| cwd.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", display(rest)),
        None => display(cwd),
    }
}
