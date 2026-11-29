//! Watching the Markdown files and the config files for changes, and for a
//! glob source, its folder and the folders below it, for files being added
//! or removed.
//!
//! Folders are watched rather than files, because editors often save by
//! writing a new file and renaming it over the old one, which a watch on the
//! old file would miss.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

use notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{DebounceEventResult, Debouncer, new_debouncer};

/// Watches files until it's dropped.
pub struct Watcher {
    _debouncer: Debouncer<RecommendedWatcher>,
}

/// Watch `files`, and `folders` with the folders below them, and send the
/// files that change, `delay` after they stop changing. Paths in `files` are
/// sent as they were given; other files in `folders` with their symlinks
/// resolved. Files in folders that don't exist are skipped.
pub fn watch<F>(
    files: &[PathBuf],
    folders: &[PathBuf],
    delay: Duration,
    on_change: F,
) -> notify::Result<Watcher>
where
    F: Fn(Vec<PathBuf>) + Send + 'static,
{
    let trees: Vec<PathBuf> = folders
        .iter()
        .filter_map(|f| std::fs::canonicalize(f).ok())
        .collect();
    // The real path of each file, mapped to the path it was given as.
    let mut wanted: HashMap<PathBuf, PathBuf> = HashMap::new();
    let mut folders: Vec<PathBuf> = Vec::new();
    for file in files {
        let Some(real) = real_path(file) else {
            continue;
        };
        if let Some(folder) = real.parent()
            && !folders.iter().any(|f| f == folder)
        {
            folders.push(folder.to_path_buf());
        }
        wanted.insert(real, file.clone());
    }

    let under = trees.clone();
    let mut debouncer = new_debouncer(delay, move |result: DebounceEventResult| {
        let Ok(events) = result else {
            return;
        };
        let mut changed: Vec<PathBuf> = Vec::new();
        for event in events {
            let path = real_path(&event.path).unwrap_or(event.path);
            let report = match wanted.get(&path) {
                Some(original) => original.clone(),
                None if under.iter().any(|t| path.starts_with(t)) => path,
                None => continue,
            };
            if !changed.contains(&report) {
                changed.push(report);
            }
        }
        if !changed.is_empty() {
            on_change(changed);
        }
    })?;
    for folder in &folders {
        // A folder that can't be watched just isn't.
        let _ = debouncer
            .watcher()
            .watch(folder, RecursiveMode::NonRecursive);
    }
    for tree in &trees {
        let _ = debouncer.watcher().watch(tree, RecursiveMode::Recursive);
    }
    Ok(Watcher {
        _debouncer: debouncer,
    })
}

/// A file's path with its folder's symlinks resolved. The file itself may be
/// missing (it's being replaced, or doesn't exist yet), but its folder must
/// exist.
fn real_path(file: &Path) -> Option<PathBuf> {
    if let Ok(real) = std::fs::canonicalize(file) {
        return Some(real);
    }
    let folder = std::fs::canonicalize(file.parent()?).ok()?;
    Some(folder.join(file.file_name()?))
}

/// What the app is told about.
pub enum Event {
    Key(ratatui::crossterm::event::KeyEvent),
    Resize,
    Files(Vec<PathBuf>),
}

/// A sender for file changes.
pub fn file_events(tx: Sender<Event>) -> impl Fn(Vec<PathBuf>) + Send + 'static {
    move |paths| {
        let _ = tx.send(Event::Files(paths));
    }
}
