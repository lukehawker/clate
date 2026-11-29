//! Finding the Markdown files and configs that the start screen lists.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use clate_core::config::{self, Home, LoadOptions};
use clate_core::discover;

fn folder(files: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in files {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = if name.ends_with(".gitignore") {
            "ignored/\n"
        } else {
            "- a\n"
        };
        std::fs::write(path, text).unwrap();
    }
    dir
}

fn home() -> Home {
    config::load(&LoadOptions::default()).unwrap().config.home
}

fn paths(list: &[PathBuf]) -> Vec<String> {
    list.iter()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .collect()
}

#[test]
fn finds_markdown_files_and_configs_below_the_folder() {
    let dir = folder(&[
        "b.md",
        "a.md",
        "README.MD",
        "notes/c.markdown",
        "notes/d.txt",
        "notes/clate.yaml",
        "one/two/three/e.md",
        "one/two/three/four/too-deep.md",
    ]);
    let found = discover::scan(dir.path(), &home());
    assert_eq!(
        paths(&found.files),
        vec![
            "README.MD",
            "a.md",
            "b.md",
            "notes/c.markdown",
            "one/two/three/e.md",
        ],
        "relative to the folder, sorted, ignoring the case of extensions"
    );
    assert_eq!(paths(&found.configs), vec!["notes/clate.yaml"]);
}

#[test]
fn skips_hidden_and_ignored_files() {
    let dir = folder(&[
        "kept.md",
        ".hidden.md",
        ".git/x.md",
        ".obsidian/y.md",
        ".gitignore",
        "ignored/z.md",
    ]);
    let found = discover::scan(dir.path(), &home());
    assert_eq!(paths(&found.files), vec!["kept.md"]);
}

#[test]
fn extensions_and_depth_come_from_the_config() {
    let dir = folder(&["a.md", "b.txt", "sub/c.txt"]);
    let home = Home {
        extensions: vec!["txt".to_string(), ".MD".to_string()],
        max_depth: 0,
    };
    let found = discover::scan(dir.path(), &home);
    assert_eq!(
        paths(&found.files),
        vec!["a.md", "b.txt"],
        "only this folder, and a leading dot is fine"
    );
}

#[test]
fn a_missing_folder_finds_nothing() {
    let found = discover::scan(std::path::Path::new("/no/such/folder"), &home());
    assert!(found.files.is_empty() && found.configs.is_empty());
}

// ---- glob sources ----------------------------------------------------------

#[test]
fn a_glob_finds_the_files_it_matches() {
    let dir = folder(&[
        "notes/b.md",
        "notes/a.md",
        "notes/sub/c.md",
        "notes/d.txt",
        "notes/.e.md",
        "notes/ignored/f.md",
        ".hidden/g.md",
        ".gitignore",
        "other.md",
    ]);
    let files = |pattern: &str| {
        let glob = discover::Glob::new(pattern).unwrap();
        paths(&discover::glob_files(dir.path(), &glob))
    };
    assert_eq!(
        files("notes/*.md"),
        vec!["notes/a.md", "notes/b.md"],
        "`*` stays in one folder"
    );
    assert_eq!(
        files("notes/**/*.md"),
        vec!["notes/a.md", "notes/b.md", "notes/sub/c.md"],
        "`**` goes into folders, but not hidden or ignored ones"
    );
    assert_eq!(
        files("**/*.md"),
        vec!["notes/a.md", "notes/b.md", "notes/sub/c.md", "other.md"]
    );
    assert_eq!(
        files("{other,notes/sub/*}.md"),
        vec!["notes/sub/c.md", "other.md"]
    );
    assert_eq!(files("nothing/*.md"), Vec::<String>::new());
}

#[test]
fn a_glob_matches_paths_relative_to_its_folder() {
    let glob = discover::Glob::new("notes/*.md").unwrap();
    assert!(glob.matches(std::path::Path::new("notes/a.md")));
    assert!(!glob.matches(std::path::Path::new("notes/sub/a.md")));
    assert!(!glob.matches(std::path::Path::new("a.md")));
}

#[test]
fn a_glob_can_leave_files_out() {
    let dir = folder(&[
        "notes/a.md",
        "notes/b.md",
        "notes/sub/c.md",
        "notes/sub/d.md",
    ]);
    let exclude = ["notes/b.md".to_string(), "notes/sub/*".to_string()];
    let glob = discover::Glob::excluding("notes/**/*.md", &exclude).unwrap();
    assert_eq!(
        paths(&discover::glob_files(dir.path(), &glob)),
        vec!["notes/a.md"]
    );
    assert!(!glob.matches(std::path::Path::new("notes/sub/c.md")));
    let error = discover::Glob::excluding("*.md", &["[a.md".to_string()]).unwrap_err();
    assert!(error.contains("unclosed"), "{error}");
}

#[test]
fn a_bad_glob_says_why() {
    let error = discover::Glob::new("notes/[a.md").unwrap_err();
    assert!(error.contains("unclosed"), "{error}");
}
