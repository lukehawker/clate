//! Finding files: what the start screen lists (Markdown files, and project
//! configs, in a folder and the folders below it), and the files a glob
//! source matches.

use std::path::{Path, PathBuf};

use crate::config::{Home, PROJECT_CONFIG_NAME};

/// What was found, as paths relative to the folder, sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Files with one of `home.extensions`.
    pub files: Vec<PathBuf>,
    /// `clate.yaml` files.
    pub configs: Vec<PathBuf>,
}

/// Look in `root` and the folders below it, `home.max_depth` folders down.
/// Hidden files and folders are skipped, and so is anything that a
/// `.gitignore` or `.ignore` file leaves out, whether or not the folder is a
/// git repository. Folders that can't be read are skipped.
pub fn scan(root: &Path, home: &Home) -> Found {
    let extensions: Vec<String> = home
        .extensions
        .iter()
        .map(|e| e.trim_start_matches('.').to_lowercase())
        .collect();
    let mut found = Found::default();
    let walker = ignore::WalkBuilder::new(root)
        // Depth 0 is `root` itself, so its files are at depth 1.
        .max_depth(Some(home.max_depth.saturating_add(1)))
        .require_git(false)
        .build();
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        let is_config = path.file_name().is_some_and(|n| n == PROJECT_CONFIG_NAME);
        let is_markdown = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| extensions.contains(&e.to_lowercase()));
        if is_config {
            found.configs.push(relative.to_path_buf());
        } else if is_markdown {
            found.files.push(relative.to_path_buf());
        }
    }
    found.files.sort();
    found.configs.sort();
    found
}

/// A glob for the files of a source, like `notes/**/*.md`, matched against
/// paths relative to the source's folder. `*` and `?` stay within a folder,
/// `**` matches any number of folders, and `{a,b}` matches either. It can
/// leave out paths that other globs match.
#[derive(Clone, Debug)]
pub struct Glob {
    matcher: globset::GlobMatcher,
    exclude: Vec<globset::GlobMatcher>,
}

impl Glob {
    /// Read a glob. On failure, what's wrong with it.
    pub fn new(pattern: &str) -> Result<Glob, String> {
        Glob::excluding(pattern, &[])
    }

    /// Read a glob that leaves out the paths any of `exclude` match. On
    /// failure, what's wrong with the first glob that can't be read.
    pub fn excluding(pattern: &str, exclude: &[String]) -> Result<Glob, String> {
        Ok(Glob {
            matcher: matcher(pattern)?,
            exclude: exclude
                .iter()
                .map(|p| matcher(p))
                .collect::<Result<_, _>>()?,
        })
    }

    /// Whether a path, relative to the source's folder, matches and isn't
    /// left out.
    pub fn matches(&self, relative: &Path) -> bool {
        self.matcher.is_match(relative) && !self.exclude.iter().any(|e| e.is_match(relative))
    }
}

fn matcher(pattern: &str) -> Result<globset::GlobMatcher, String> {
    let glob = globset::GlobBuilder::new(pattern)
        .literal_separator(true)
        .backslash_escape(true)
        .build()
        .map_err(|e| e.kind().to_string())?;
    Ok(glob.compile_matcher())
}

/// The files in `folder` and below that `glob` matches, as paths relative to
/// `folder`, sorted. Hidden files and folders, and anything a `.gitignore`
/// or `.ignore` file leaves out, are skipped, as on the start screen.
pub fn glob_files(folder: &Path, glob: &Glob) -> Vec<PathBuf> {
    let walker = ignore::WalkBuilder::new(folder).require_git(false).build();
    let mut files: Vec<PathBuf> = walker
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
        .filter_map(|entry| {
            let relative = entry.path().strip_prefix(folder).ok()?.to_path_buf();
            glob.matches(&relative).then_some(relative)
        })
        .collect();
    files.sort();
    files
}
