//! Inline Markdown in titles: shown with its formatting, without the marks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use clate_core::inline::{Run, plain, runs};

fn run(text: &str) -> Run {
    Run {
        text: text.to_string(),
        ..Run::default()
    }
}

#[test]
fn plain_text_is_one_run() {
    assert_eq!(runs("Fix the form"), [run("Fix the form")]);
    assert!(runs("").is_empty());
}

#[test]
fn bold_italic_and_struck_text_lose_their_marks() {
    assert_eq!(
        runs("**Saving** never *damages* the ~~file~~"),
        [
            Run {
                bold: true,
                ..run("Saving")
            },
            run(" never "),
            Run {
                italic: true,
                ..run("damages")
            },
            run(" the "),
            Run {
                strike: true,
                ..run("file")
            },
        ]
    );
    assert_eq!(plain("__bold__ and _italic_"), "bold and italic");
}

#[test]
fn code_and_links_show_their_text() {
    assert_eq!(
        runs("See [the guide](docs/guide.md) and `clate --help`"),
        [
            run("See "),
            Run {
                link: true,
                ..run("the guide")
            },
            run(" and "),
            Run {
                code: true,
                ..run("clate --help")
            },
        ]
    );
    assert_eq!(
        plain("[[Website plan]] and [[notes/sam|Sam]]"),
        "Website plan and Sam"
    );
    assert_eq!(plain("**[Bold link](x)**"), "Bold link");
}

#[test]
fn marks_that_arent_formatting_are_kept() {
    for text in [
        "snake_case_name",
        "2 * 3 * 4",
        "a lone * star",
        "an [unclosed link",
        "a `lone backtick",
        "**never closed",
        "price: $5_000",
    ] {
        assert_eq!(plain(text), text, "{text}");
    }
    assert_eq!(plain(r"not \*italic\*"), "not *italic*");
}

#[test]
fn images_show_their_alt_text() {
    assert_eq!(
        runs("See ![the board](board.png) here"),
        [
            run("See "),
            Run {
                link: true,
                ..run("the board")
            },
            run(" here"),
        ]
    );
}
