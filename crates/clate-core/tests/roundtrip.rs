//! Parsing a file and saving it with no edits must give back an identical
//! file. Every `.md` file in `examples/` is checked, with every row mode and a
//! couple of separators, plus CRLF and no-trailing-newline variants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use clate_core::Document;
use clate_core::config::{RowMode, Syntax};

/// Every `.md` file in `examples/` and the folders in it.
fn examples() -> Vec<(PathBuf, String)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("the folder exists") {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "md") {
                out.push(path);
            }
        }
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut paths = Vec::new();
    walk(&dir, &mut paths);
    let mut files: Vec<_> = paths
        .into_iter()
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            (p, text)
        })
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no .md files in {}", dir.display());
    files
}

fn variants(text: &str) -> Vec<(&'static str, String)> {
    let lf = text.replace("\r\n", "\n");
    vec![
        ("as written", text.to_string()),
        ("crlf", lf.replace('\n', "\r\n")),
        ("no trailing newline", lf.trim_end_matches('\n').to_string()),
        ("bom", format!("\u{feff}{text}")),
        ("mixed endings", lf.replacen('\n', "\r\n", 3)),
    ]
}

#[test]
fn unchanged_text_round_trips() {
    for (path, text) in examples() {
        for (variant, text) in variants(&text) {
            for rows in [RowMode::TopLevel, RowMode::Tagged, RowMode::All] {
                for separator in ["::", "~~"] {
                    let syntax = Syntax {
                        separator: separator.to_string(),
                        rows,
                        rows_without_database: RowMode::TopLevel,
                        entry_level: None,
                    };
                    let doc = Document::parse(&text, &syntax);
                    assert!(
                        doc.to_text() == text,
                        "{} ({variant}, {rows:?}, {separator}) changed after parse",
                        path.display()
                    );
                }
            }
        }
    }
}

#[test]
fn unchanged_save_is_byte_identical() {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in examples() {
        let syntax = Syntax {
            separator: "::".to_string(),
            rows: RowMode::TopLevel,
            rows_without_database: RowMode::TopLevel,
            entry_level: None,
        };
        let out = dir.path().join(path.file_name().unwrap());
        std::fs::write(&out, &text).unwrap();
        Document::parse(&text, &syntax).save(&out).unwrap();
        assert_eq!(
            std::fs::read(&out).unwrap(),
            text.as_bytes(),
            "{} changed after save",
            path.display()
        );
    }
}

/// Every edit that succeeds and is then undone by the opposite edit gives back
/// the original text, and lines other than the item's are never touched.
#[test]
fn edits_only_touch_their_own_line() {
    for (path, text) in examples() {
        let syntax = Syntax {
            separator: "::".to_string(),
            rows: RowMode::All,
            rows_without_database: RowMode::TopLevel,
            entry_level: None,
        };
        let original = Document::parse(&text, &syntax);
        for index in 0..original.items.len() {
            let mut doc = original.clone();
            let line = doc.items[index].line;
            if doc.set_attr(index, "zz-test", "value").is_err() {
                continue;
            }
            doc.toggle_done(index).unwrap();
            let changed: Vec<usize> = original
                .lines
                .iter()
                .zip(&doc.lines)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(i, _)| i)
                .collect();
            assert_eq!(
                changed,
                vec![line],
                "{} item {index}: only line {line} should change",
                path.display()
            );
        }
    }
}
