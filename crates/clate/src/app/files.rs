//! Saving, reloading, undo and redo, and the prompts about unsaved edits.
//!
//! The app remembers each file's text as it was last read or saved
//! ([`FileDoc::disk`]). Before saving a file, it reads it again: if it
//! changed since, it asks what to do instead of overwriting it. When a file
//! changes on disk and it has no unsaved edits, it's loaded again. For a
//! glob source, files that start or stop matching are added or dropped.

use std::path::{Path, PathBuf};

use clate_core::collection::{Collection, FileDoc};
use clate_core::config::init::{StarterSource, database_entry, starter_config};
use clate_core::config::{self, LayerKind, PROJECT_CONFIG_NAME, SourceFiles};
use clate_core::writer::save_text;

use super::edit::capitalise;
use super::{
    Action, App, DbChoice, Mode, Prompt, PromptKind, PromptText, Report, Snapshot, Spot, file_name,
    glob_paths, read_markdown, real_path, same_file, skipped_message,
};
use crate::external::External;
use crate::keymap::KeyMap;
use crate::theme::Theme;

impl App {
    // ---- after every action -----------------------------------------------

    /// Things that wait until an action is done: saving (with autosave),
    /// and looking at files that changed while an edit was open.
    pub(super) fn after_update(&mut self) {
        if self.save_soon && !matches!(self.mode, Mode::Prompt(_)) {
            self.save_soon = false;
            if self.dirty {
                self.save(false);
            }
        }
        if !self.holds_item() && !self.pending_files.is_empty() {
            let paths = std::mem::take(&mut self.pending_files);
            self.files_changed(&paths);
        }
    }

    /// Whether the app is in the middle of an edit that refers to items by
    /// index, so the documents can't be replaced until it's done.
    pub(super) fn holds_item(&self) -> bool {
        match &self.mode {
            Mode::Edit(_) | Mode::Prompt(_) => true,
            Mode::Picker(picker) => !matches!(
                picker.kind,
                super::PickerKind::View | super::PickerKind::Sort | super::PickerKind::Columns
            ),
            _ => false,
        }
    }

    /// After a document changed: note whether there are unsaved edits, save
    /// soon if autosave is on, recompute the rows, and select the item at
    /// `spot`. Returns whether that item is one of the rows.
    pub(super) fn changed(&mut self, spot: Option<Spot>) -> bool {
        self.dirty = self.docs.has_edits();
        self.save_soon = self.dirty && self.config().editor.autosave;
        self.refresh(false);
        spot.is_none_or(|spot| self.select_spot(spot))
    }

    // ---- saving -----------------------------------------------------------

    /// The `save` action.
    pub(super) fn save_now(&mut self) {
        if !self.dirty {
            self.info("There are no edits to save.");
            return;
        }
        let name = self.edited_files_name();
        self.save(false);
        if !self.dirty {
            self.info(&format!("Saved {name}."));
        }
    }

    /// Save every file with edits, unless one changed on disk since it was
    /// read or saved: then ask first. With `then_quit`, quit once they're
    /// saved.
    pub(super) fn save(&mut self, then_quit: bool) {
        if !self.changed_on_disk().is_empty() {
            self.ask(PromptKind::FileChanged { then_quit });
            return;
        }
        if self.write_files() && then_quit {
            self.should_quit = true;
        }
    }

    /// The files with unsaved edits whose text on disk isn't what was last
    /// read or saved. A file that isn't there and was empty is a new one,
    /// made by moving an item to it, not one that's gone.
    fn changed_on_disk(&self) -> Vec<usize> {
        let changed = |f: &FileDoc| match std::fs::read(&f.path) {
            Ok(bytes) => bytes != f.disk.as_bytes(),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound && !f.disk.is_empty(),
        };
        self.docs
            .files()
            .iter()
            .enumerate()
            .filter(|(_, f)| f.has_edits() && changed(f))
            .map(|(i, _)| i)
            .collect()
    }

    /// Write every file with edits, whatever is on disk. Returns whether it
    /// worked for all of them.
    fn write_files(&mut self) -> bool {
        let edited: Vec<usize> = (0..self.docs.files().len())
            .filter(|&i| self.docs.files()[i].has_edits())
            .collect();
        let mut ok = true;
        for i in edited {
            let file = &self.docs.files()[i];
            // A new file may be in folders that aren't there yet.
            if let Some(folder) = file.path.parent()
                && !folder.exists()
                && let Err(e) = std::fs::create_dir_all(folder)
            {
                let name = file.name.clone();
                self.error(&format!("Couldn't save {name}: {e}"));
                ok = false;
                continue;
            }
            match save_text(&file.path, &file.doc.to_text()) {
                Ok(()) => self.docs.saved(i),
                Err(e) => {
                    let name = file.name.clone();
                    self.error(&format!("Couldn't save {name}: {e}"));
                    ok = false;
                }
            }
        }
        self.dirty = self.docs.has_edits();
        ok
    }

    /// The `quit` action: asks first if there are unsaved edits.
    pub(super) fn quit(&mut self) {
        if self.dirty {
            self.ask(PromptKind::Quit);
        } else {
            self.should_quit = true;
        }
    }

    // ---- undo and redo ----------------------------------------------------

    /// Remember files as they are now, before an edit called `what`.
    pub(super) fn snapshot(&self, what: String, files: &[usize]) -> Snapshot {
        let path_of = |file: usize| self.docs.files().get(file).map(|f| f.path.clone());
        Snapshot {
            files: files
                .iter()
                .filter_map(|&i| {
                    let f = self.docs.files().get(i)?;
                    Some((f.path.clone(), f.doc.to_text()))
                })
                .collect(),
            selected: self
                .selected_spot()
                .and_then(|(file, line)| Some((path_of(file)?, line))),
            what,
        }
    }

    /// A snapshot of the same files as `other`, as they are now.
    fn snapshot_like(&self, other: &Snapshot) -> Snapshot {
        let files: Vec<usize> = other
            .files
            .iter()
            .filter_map(|(path, _)| self.docs.position(path))
            .collect();
        self.snapshot(other.what.clone(), &files)
    }

    pub(super) fn undo(&mut self) {
        let Some(snapshot) = self.undo.pop() else {
            self.info("There's nothing to undo.");
            return;
        };
        self.redo.push(self.snapshot_like(&snapshot));
        self.info(&format!("Undid: {}.", snapshot.what));
        self.restore(&snapshot);
    }

    pub(super) fn redo(&mut self) {
        let Some(snapshot) = self.redo.pop() else {
            self.info("There's nothing to redo.");
            return;
        };
        self.undo.push(self.snapshot_like(&snapshot));
        self.info(&format!("Redid: {}.", snapshot.what));
        self.restore(&snapshot);
    }

    fn restore(&mut self, snapshot: &Snapshot) {
        let syntax = self.config().syntax.clone();
        for (path, text) in &snapshot.files {
            if let Some(file) = self.docs.position(path) {
                self.docs.replace_doc(file, text, &syntax);
            }
        }
        let spot = snapshot
            .selected
            .as_ref()
            .and_then(|(path, line)| Some((self.docs.position(path)?, *line)));
        self.changed(spot);
    }

    // ---- the external editor ----------------------------------------------

    /// The `open_file` action: open the selected item's file at its line, or
    /// the first file. A file with unsaved edits is saved first, unless
    /// autosave is off.
    pub(super) fn open_file(&mut self) {
        let target = match self.selected_index() {
            Some(item) => self.spot(item).map(|(file, line)| (file, line + 1)),
            None => (!self.docs.files().is_empty()).then_some((0, 1)),
        };
        let Some((file, line)) = target else {
            self.info("There's no file to open.");
            return;
        };
        let f = &self.docs.files()[file];
        let path = f.path.clone();
        if f.has_edits() {
            if !self.config().editor.autosave {
                let keys = self.keymap.keys_for(&Action::Save);
                self.error(&format!(
                    "{} has edits that aren't saved: press {keys} to save them first.",
                    f.name
                ));
                return;
            }
            self.save(false);
            if self.docs.files().get(file).is_some_and(FileDoc::has_edits) {
                return;
            }
        }
        self.external = Some(External::markdown(path, line));
    }

    /// The `edit_config` action: open the config file the database is in,
    /// at its line. A file with default settings gets a database in the
    /// folder's `clate.yaml` first, which is made if there isn't one.
    pub(super) fn edit_config(&mut self) {
        // In the config error pop-up, the mistake.
        if let Mode::ConfigError { report, .. } = &self.mode
            && let Some((path, line)) = report.location()
        {
            self.mode = Mode::Normal;
            self.external = Some(External::config(path, line));
            return;
        }
        if let Some((path, line)) = self.database_location() {
            self.external = Some(External::config(path, line));
            return;
        }
        match self.add_database_for_file() {
            Ok((path, line, message)) => {
                self.info(&message);
                self.external = Some(External::config(path, line));
            }
            Err(e) => self.error(&e),
        }
    }

    /// The config file the database is in, and the line its name is on.
    fn database_location(&self) -> Option<(PathBuf, usize)> {
        let entry = self
            .loaded
            .tree
            .get("databases")?
            .as_map()?
            .get(&self.db_name)?;
        let file = self.loaded.sources.get(entry.key_spot.source)?;
        let path = file.path.clone()?;
        let offset = entry.key_spot.offset.min(file.text.len());
        let line = file.text[..offset].matches('\n').count() + 1;
        Some((path, line))
    }

    /// Add a database for the file that's open to the folder's config: the
    /// project config, or a new `clate.yaml` next to the file. Its fields
    /// are guessed from the file, as `clate config init` does. Returns the
    /// config, the line the database starts on, and what was done.
    fn add_database_for_file(&mut self) -> Result<(PathBuf, usize, String), String> {
        let Some(file) = self.db.source.file().map(Path::to_path_buf) else {
            return Err("This database isn't in a config file.".to_string());
        };
        let project = self
            .loaded
            .layers
            .iter()
            .find(|l| l.kind == LayerKind::Project)
            .and_then(|l| l.path.clone());
        let config_path = project.clone().unwrap_or_else(|| {
            file.parent()
                .map_or_else(PathBuf::new, Path::to_path_buf)
                .join(PROJECT_CONFIG_NAME)
        });
        let folder = real_path(config_path.parent().unwrap_or(Path::new(".")));
        let real = real_path(&file);
        let source = real.strip_prefix(&folder).map_or_else(
            |_| real.to_string_lossy().into_owned(),
            |relative| relative.to_string_lossy().replace('\\', "/"),
        );
        // A name that isn't taken.
        let stem = self.db_name.clone();
        let taken = |name: &str| self.config().databases.contains_key(name);
        let name = (1..)
            .map(|n| {
                if n == 1 {
                    stem.clone()
                } else {
                    format!("{stem}-{n}")
                }
            })
            .find(|n| !taken(n))
            .unwrap_or(stem);
        let config_name = file_name(&config_path);

        let (text, message) = match &project {
            Some(path) => {
                let old = read_markdown(path).map_err(|e| format!("{e}"))?;
                let entry = database_entry(self.items(), &name, StarterSource::File(&source));
                let text = config::edit::add_database(&old, &entry).map_err(|e| capitalise(&e))?;
                (
                    text,
                    format!("Added the database `{name}` to {config_name}."),
                )
            }
            None => {
                let doc = self.docs.files().first().map(|f| f.doc.clone());
                let doc = doc.ok_or("There's no file open.")?;
                (
                    starter_config(&doc, &source, &name),
                    format!("Made {config_name}, with a database for {source}."),
                )
            }
        };
        save_text(&config_path, &text).map_err(|e| format!("Couldn't save {config_name}: {e}"))?;
        // The line the database's name is on.
        let first = format!("{}:", name);
        let line = text
            .lines()
            .position(|l| {
                l.trim_start() == first || l.trim_start().starts_with(&format!("\"{name}\":"))
            })
            .map_or(1, |i| i + 1);
        Ok((config_path, line, message))
    }

    /// The file to open in the external editor, if one was asked for.
    pub fn take_external(&mut self) -> Option<External> {
        self.external.take()
    }

    /// After the external editor closed: load again what it may have
    /// changed. `result` is a note to show, if there is one, or why the
    /// editor couldn't be run.
    pub fn external_done(&mut self, external: &External, result: Result<Option<String>, String>) {
        let note = match result {
            Ok(note) => note,
            Err(e) => {
                self.error(&capitalise(&e));
                return;
            }
        };
        if external.config {
            self.reload_config();
        } else {
            self.files_changed(std::slice::from_ref(&external.file));
        }
        if let Some(note) = note {
            self.info(&note);
        }
    }

    // ---- prompts ----------------------------------------------------------

    pub(super) fn ask(&mut self, kind: PromptKind) {
        self.mode = Mode::Prompt(Prompt { kind, selected: 0 });
    }

    /// What a prompt says, and its answers, in order.
    pub fn prompt_text(&self, kind: &PromptKind) -> PromptText {
        let text = |title: &str, message: String, answers: &[&str]| PromptText {
            title: title.to_string(),
            message,
            answers: answers.iter().map(|a| (*a).to_string()).collect(),
        };
        let edited = self.docs.files().iter().filter(|f| f.has_edits()).count();
        let unsaved = if edited > 1 {
            format!("{} have edits that aren't saved.", self.edited_files_name())
        } else {
            format!("{} has edits that aren't saved.", self.edited_files_name())
        };
        match kind {
            PromptKind::Delete { item, .. } => {
                // The lines under it that belong to it: sub-items, and text
                // that continues it.
                let (title, under) = match self.items().get(*item) {
                    Some(it) => (it.title.clone(), it.end_line - it.line - 1),
                    None => (String::new(), 0),
                };
                let also = match under {
                    0 => String::new(),
                    1 => " The line under it goes too.".to_string(),
                    n => format!(" The {n} lines under it go too."),
                };
                text(
                    "Delete",
                    format!("Delete “{title}”?{also}"),
                    &["Delete", "Cancel"],
                )
            }
            PromptKind::Quit if self.leave_home => text(
                "Unsaved edits",
                unsaved,
                &[
                    "Save and open another",
                    "Open another without saving",
                    "Cancel",
                ],
            ),
            PromptKind::Quit => text(
                "Unsaved edits",
                unsaved,
                &["Save and quit", "Quit without saving", "Cancel"],
            ),
            PromptKind::FileChanged { .. } => {
                let changed = self.changed_on_disk();
                let message = match changed.as_slice() {
                    [one] => format!(
                        "{} changed on disk since it was loaded, and your edits aren't in it.",
                        self.docs.files()[*one].name
                    ),
                    many => format!(
                        "{} files changed on disk since they were loaded, and your edits aren't in them.",
                        many.len()
                    ),
                };
                text(
                    "Changed on disk",
                    message,
                    &[
                        "Save my version over it",
                        "Load the version on disk (my edits are lost)",
                        "Decide later",
                    ],
                )
            }
        }
    }

    pub(super) fn update_prompt(&mut self, action: Action) {
        let Mode::Prompt(prompt) = &self.mode else {
            return;
        };
        let mut prompt = prompt.clone();
        let last = self
            .prompt_text(&prompt.kind)
            .answers
            .len()
            .saturating_sub(1);
        let current = prompt.selected;
        let select = |prompt: &mut Prompt, index: usize| prompt.selected = index.min(last);
        match action {
            Action::MoveUp => select(&mut prompt, current.saturating_sub(1)),
            Action::MoveDown => select(&mut prompt, current + 1),
            Action::FirstRow => select(&mut prompt, 0),
            Action::LastRow => select(&mut prompt, last),
            Action::Cancel | Action::Quit => {
                self.mode = Mode::Normal;
                self.leave_home = false;
                if matches!(prompt.kind, PromptKind::FileChanged { .. }) {
                    self.info("Your edits aren't saved yet.");
                }
                return;
            }
            Action::Confirm => {
                self.mode = Mode::Normal;
                self.answer(&prompt.kind, prompt.selected);
                if !self.should_quit {
                    // Not leaving after all.
                    self.leave_home = false;
                }
                return;
            }
            _ => {}
        }
        self.mode = Mode::Prompt(prompt);
    }

    fn answer(&mut self, kind: &PromptKind, answer: usize) {
        match (kind, answer) {
            (PromptKind::Delete { item, line }, 0) => {
                if self.items().get(*item).is_some_and(|i| i.line == *line) {
                    self.delete_item(*item);
                }
            }
            (PromptKind::Quit, 0) => self.save(true),
            (PromptKind::Quit, 1) => self.should_quit = true,
            (PromptKind::FileChanged { then_quit }, 0) => {
                let name = self.edited_files_name();
                if self.write_files() {
                    self.info(&format!("Saved {name}."));
                    if *then_quit {
                        self.should_quit = true;
                    }
                }
            }
            (PromptKind::FileChanged { .. }, 1) => {
                for file in self.changed_on_disk() {
                    let path = self.docs.files()[file].path.clone();
                    match read_markdown(&path) {
                        Ok(text) => {
                            self.load_from_disk(file, text);
                            let name = self.docs.files()[file].name.clone();
                            self.info(&format!("Loaded {name} from disk."));
                        }
                        Err(e) => self.error(&format!("{e}")),
                    }
                }
                // A file that's gone is dropped.
                self.reread_source();
            }
            (PromptKind::FileChanged { .. }, _) => self.info("Your edits aren't saved yet."),
            _ => {}
        }
    }

    // ---- reloading --------------------------------------------------------

    pub(super) fn files_changed(&mut self, paths: &[PathBuf]) {
        if self.holds_item() {
            for path in paths {
                if !self.pending_files.contains(path) {
                    self.pending_files.push(path.clone());
                }
            }
            return;
        }
        let config_files = self.config_files();
        let is = |a: &Path, b: &Path| same_file(a, b);
        if paths.iter().any(|p| config_files.iter().any(|c| is(p, c))) {
            self.reload_config();
        }
        let changed: Vec<usize> = (0..self.docs.files().len())
            .filter(|&i| paths.iter().any(|p| is(p, &self.docs.files()[i].path)))
            .collect();
        for file in changed {
            self.check_disk(file);
        }
        if paths.iter().any(|p| self.may_change_glob(p)) {
            self.reread_source();
        }
    }

    /// Whether a change to a path may change which files a glob source
    /// has: a file the glob matches, or a folder in the source's folder (one
    /// moved in or out is reported without the files in it). A path that's
    /// gone may have been either.
    fn may_change_glob(&self, path: &Path) -> bool {
        let SourceFiles::Glob { folder, pattern } = &self.db.source.files else {
            return false;
        };
        let Ok(glob) = clate_core::discover::Glob::new(pattern) else {
            return false;
        };
        let path = real_path(path);
        path.strip_prefix(real_path(folder))
            .is_ok_and(|relative| !path.is_file() || glob.matches(relative))
    }

    /// Load file `file` again if it changed on disk. If it has unsaved
    /// edits, ask first.
    fn check_disk(&mut self, file: usize) {
        let Some(path) = self.docs.files().get(file).map(|f| f.path.clone()) else {
            return;
        };
        let text = match read_markdown(&path) {
            Ok(text) => text,
            // A file a glob matched may be gone: that's looked at with the
            // glob.
            Err(_) if self.is_multi_file() => return,
            Err(e) => {
                self.error(&format!("{e}"));
                return;
            }
        };
        let f = &self.docs.files()[file];
        if text == f.disk {
            // Nothing new, or the app's own save.
            return;
        }
        if f.has_edits() {
            self.ask(PromptKind::FileChanged { then_quit: false });
            return;
        }
        let name = f.name.clone();
        self.load_from_disk(file, text);
        self.info(&format!("Reloaded {name}."));
    }

    /// Replace a file's document with its text from disk. Undo and redo of
    /// edits to it are forgotten: undoing would put back edits from before
    /// the change on disk, and with autosave, overwrite it.
    fn load_from_disk(&mut self, file: usize, text: String) {
        let keep = self.selection();
        let syntax = self.config().syntax.clone();
        if let Some(path) = self.docs.files().get(file).map(|f| f.path.clone()) {
            self.undo.retain(|s| !s.touches(&path));
            self.redo.retain(|s| !s.touches(&path));
        }
        self.docs.set_text(file, text, &syntax);
        self.dirty = self.docs.has_edits();
        self.refresh_keeping(keep);
    }

    /// The files the source has now, with the names they're shown by.
    fn source_paths(&self) -> Vec<(PathBuf, String)> {
        match &self.db.source.files {
            SourceFiles::File(path) => vec![(path.clone(), file_name(path))],
            SourceFiles::Glob { folder, pattern } => glob_paths(folder, pattern),
        }
    }

    /// Look at which files the source has again: new ones are read, ones
    /// that are gone are dropped (unless they have unsaved edits), and the
    /// others are kept as they are, edits and all.
    pub(super) fn reread_source(&mut self) {
        let wanted = self.source_paths();
        let current: Vec<(&Path, &str)> = self
            .docs
            .files()
            .iter()
            .map(|f| (f.path.as_path(), f.name.as_str()))
            .collect();
        let same = wanted.len() == current.len()
            && wanted
                .iter()
                .zip(&current)
                .all(|((path, name), (p, n))| path == p && name == n);
        if same {
            return;
        }

        let keep = self.selection();
        let syntax = self.config().syntax.clone();
        let mut files: Vec<FileDoc> = Vec::new();
        let mut added: Vec<String> = Vec::new();
        let mut skipped: Vec<String> = Vec::new();
        for (path, name) in wanted {
            match self.docs.position(&path) {
                Some(i) => {
                    let mut file = self.docs.files()[i].clone();
                    file.name = name;
                    files.push(file);
                }
                None => match read_markdown(&path) {
                    Ok(text) => {
                        added.push(name.clone());
                        files.push(FileDoc::new(path, name, text, &syntax));
                    }
                    Err(_) => skipped.push(name),
                },
            }
        }
        let mut gone: Vec<String> = Vec::new();
        for old in self.docs.files() {
            if files.iter().any(|f| f.path == old.path) {
                continue;
            }
            if old.has_edits() {
                files.push(old.clone());
            } else {
                gone.push(old.name.clone());
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        self.docs = Collection::new(files);
        self.dirty = self.docs.has_edits();
        self.watch_changed = true;
        self.refresh_keeping(keep);

        if let Some(message) = skipped_message(&skipped) {
            self.error(&message);
        } else {
            let message = match (added.as_slice(), gone.as_slice()) {
                ([], []) => None,
                ([one], []) => Some(format!("Found {one}.")),
                (many, []) => Some(format!("Found {} new files.", many.len())),
                ([], [one]) => Some(format!("{one} is gone.")),
                ([], many) => Some(format!("{} files are gone.", many.len())),
                (new, old) => Some(format!(
                    "Found {} new files, and {} are gone.",
                    new.len(),
                    old.len()
                )),
            };
            if let Some(message) = message {
                self.info(&message);
            }
        }
    }

    pub(super) fn reload_config(&mut self) {
        let loaded = match config::load(&self.options) {
            Ok(loaded) => loaded,
            Err(e) => {
                self.mode = Mode::ConfigError {
                    report: Report::config(e),
                    scroll: 0,
                };
                self.error("The config has a mistake, so the previous settings are still in use.");
                return;
            }
        };
        let (db_name, db) = match &self.choice {
            DbChoice::Named(name) => match loaded.config.databases.get(name) {
                Some(db) => (name.clone(), db.clone()),
                None => {
                    self.error(&format!(
                        "The config no longer has a database `{name}`, so the previous settings are still in use."
                    ));
                    return;
                }
            },
            DbChoice::ForFile(path) => loaded.config.database_for_file(path),
        };

        // Keep each view's state, by name, and the selected item.
        let keep = self.selection();
        let current = self.current_view().map(|v| v.name().to_string());
        let mut views = Vec::with_capacity(db.views.len());
        for view in &db.views {
            let old = self.db.views.iter().position(|v| v.name() == view.name());
            views.push(
                old.and_then(|i| self.views.get(i).cloned())
                    .unwrap_or_default(),
            );
        }
        self.view = current
            .and_then(|name| db.views.iter().position(|v| v.name() == name))
            .unwrap_or(0);
        self.views = views;

        self.keymap = KeyMap::new(&loaded.config.keys);
        self.theme = Theme::new(&loaded.theme);
        // The syntax may have changed. The text is the documents' own, so
        // unsaved edits are kept; changes on disk are looked at separately.
        self.docs.reparse(&loaded.config.syntax);
        self.loaded = loaded;
        self.db_name = db_name;
        self.db = db;
        self.watch_changed = true;
        if matches!(self.mode, Mode::ConfigError { .. }) {
            self.mode = Mode::Normal;
        }
        self.message = None;
        self.refresh_keeping(keep);
        self.info("Reloaded the config.");
        // The source may have changed.
        self.reread_source();
    }
}
