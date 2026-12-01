//! Saving the view, with the filter, sort and columns set in the app, as a
//! new view in the config.

use std::path::{Path, PathBuf};

use clate_core::config::edit::{ViewEntry, add_database, add_view, file_database};
use clate_core::config::init::NEW_CONFIG;
use clate_core::config::{Filter, LayerKind, PROJECT_CONFIG_NAME, ViewConfig};
use clate_core::writer::save_text;

use super::edit::capitalise;
use super::{App, EditTarget, Mode, Problem, file_name, read_markdown, real_path};

/// Where a database for the file that's open goes: the folder's config,
/// which may not be there yet, the file's path from it, and a name for the
/// database that isn't taken.
pub(super) struct FileConfig {
    pub path: PathBuf,
    pub exists: bool,
    pub source: String,
    pub name: String,
}

impl App {
    /// The `save_view` action: ask for the new view's name.
    pub(super) fn start_save_view(&mut self) {
        if self.current_view().is_none() {
            return;
        }
        self.open_bar(EditTarget::NewView, "");
    }

    /// Check a new view's name as it's typed. The hint says what the new
    /// view will be.
    pub(super) fn check_view_name(&self, text: &str) -> (Option<Problem>, Option<String>) {
        let name = text.trim();
        if self.db.views.iter().any(|v| v.name() == name) {
            return (
                Some(Problem::new(
                    format!("there's already a view called “{name}”"),
                    Some("each view needs its own name".to_string()),
                )),
                None,
            );
        }
        let Some(view) = self.current_view() else {
            return (None, None);
        };
        let state = self.state();
        let columns = if self.is_board() {
            "card fields"
        } else {
            "columns"
        };
        let set: Vec<&str> = [
            (state.filter.is_some(), "filter"),
            (state.sort.is_some(), "sort"),
            (state.columns.is_some(), columns),
        ]
        .into_iter()
        .filter_map(|(is_set, what)| is_set.then_some(what))
        .collect();
        let hint = match set.as_slice() {
            [] => format!("A copy of “{}”.", view.name()),
            [one] => format!("“{}” with the {one} you set.", view.name()),
            [rest @ .., last] => format!(
                "“{}” with the {} and {last} you set.",
                view.name(),
                rest.join(", ")
            ),
        };
        (None, Some(hint))
    }

    /// The current view as it's shown, named `name`: with the columns and
    /// sort chosen in the app, and the filter bar's filter added to its own.
    fn view_as_shown(&self, name: &str) -> Option<ViewConfig> {
        let mut view = self.current_view()?.clone();
        let state = self.state();
        let with_bar = |own: &Option<Filter>| match (own, &state.filter) {
            (Some(own), Some(bar)) => Some(own.and(&bar.filter)),
            (None, Some(bar)) => Some(bar.filter.clone()),
            (own, None) => own.clone(),
        };
        match &mut view {
            ViewConfig::Table(t) => {
                t.name = name.to_string();
                if let Some(chosen) = &state.columns {
                    t.columns = Some(chosen.clone());
                }
                if let Some(chosen) = &state.sort {
                    t.sort.clone_from(chosen);
                }
                t.filter = with_bar(&t.filter);
            }
            ViewConfig::Board(b) => {
                b.name = name.to_string();
                if let Some(chosen) = &state.columns {
                    b.card.clone_from(chosen);
                }
                if let Some(chosen) = &state.sort {
                    b.sort.clone_from(chosen);
                }
                b.filter = with_bar(&b.filter);
            }
        }
        Some(view)
    }

    /// Save the view as it's shown as a new view called `name`, in the
    /// config file the database is in. A file with default settings gets a
    /// database in the folder's config first, which is made if there isn't
    /// one. Then the new view is shown, and the one it was made from goes
    /// back to its own settings.
    pub(super) fn save_view(&mut self, name: &str) -> Result<(), Problem> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Problem::new("type a name for the new view", None));
        }
        if let (Some(problem), _) = self.check_view_name(name) {
            return Err(problem);
        }
        let Some(view) = self.view_as_shown(name) else {
            return Err(Problem::new("there's no view to save", None));
        };
        let defaults = &self.config().defaults;
        let entry = ViewEntry::new(&view, defaults);
        let views: Vec<ViewEntry> = self
            .db
            .views
            .iter()
            .map(|v| ViewEntry::new(v, defaults))
            .collect();
        let problem = |e: String| Problem::new(capitalise(&e), None);

        let (path, text, message) = match self.database_location() {
            Some((path, _)) => {
                let old = read_markdown(&path).map_err(|e| problem(e.to_string()))?;
                let text = add_view(&old, &self.db_name, &entry, &views).map_err(problem)?;
                let message = format!("Saved the view “{name}” to {}.", file_name(&path));
                (path, text, message)
            }
            None => {
                let file = self.config_for_file().map_err(problem)?;
                let mut all = views;
                all.push(entry);
                let database = file_database(&file.name, &file.source, &all);
                let old = if file.exists {
                    read_markdown(&file.path).map_err(|e| problem(e.to_string()))?
                } else {
                    NEW_CONFIG.to_string()
                };
                let text = add_database(&old, &database).map_err(problem)?;
                let message = if file.exists {
                    format!(
                        "Saved the view “{name}” to {}, with a database for {}.",
                        file_name(&file.path),
                        file.source
                    )
                } else {
                    format!("Made {}, with the view “{name}”.", file_name(&file.path))
                };
                (file.path, text, message)
            }
        };
        save_text(&path, &text)
            .map_err(|e| problem(format!("couldn't save {}: {e}", file_name(&path))))?;

        // The view it was made from goes back to its own settings.
        if let Some(state) = self.views.get_mut(self.view) {
            state.sort = None;
            state.columns = None;
            state.filter = None;
        }
        self.mode = Mode::Normal;
        self.reload_config();
        if matches!(self.mode, Mode::ConfigError { .. }) {
            return Ok(());
        }
        if let Some(index) = self.db.views.iter().position(|v| v.name() == name) {
            self.view = index;
            self.refresh(false);
        }
        self.info(&message);
        Ok(())
    }

    /// Where a database for the file that's open goes: the project config,
    /// or a new `clate.yaml` next to the file.
    pub(super) fn config_for_file(&self) -> Result<FileConfig, String> {
        let Some(file) = self.db.source.file().map(Path::to_path_buf) else {
            return Err("this database isn't in a config file".to_string());
        };
        let project = self
            .loaded
            .layers
            .iter()
            .find(|l| l.kind == LayerKind::Project)
            .and_then(|l| l.path.clone());
        let exists = project.is_some();
        let path = project.unwrap_or_else(|| {
            file.parent()
                .map_or_else(PathBuf::new, Path::to_path_buf)
                .join(PROJECT_CONFIG_NAME)
        });
        let folder = real_path(path.parent().unwrap_or(Path::new(".")));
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
        Ok(FileConfig {
            path,
            exists,
            source,
            name,
        })
    }
}
