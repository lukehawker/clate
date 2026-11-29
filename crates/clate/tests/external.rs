//! The command that opens a file in the user's own editor.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use clate::external::{EditorCommand, External, command};
use clate_core::config::{self, ExternalEditor, LoadOptions};

fn settings(command: &[&str], args: &[&str]) -> ExternalEditor {
    ExternalEditor {
        command: command.iter().map(|s| (*s).to_string()).collect(),
        args: args.iter().map(|s| (*s).to_string()).collect(),
    }
}

fn defaults() -> ExternalEditor {
    config::load(&LoadOptions::default())
        .unwrap()
        .config
        .external_editor
}

fn file() -> External {
    External::markdown(PathBuf::from("/notes/todo.md"), 12)
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn an_editor_set_in_the_environment_comes_first() {
    let env = |name: &str| match name {
        "EDITOR" => Some("hx".to_string()),
        "VISUAL" => Some(String::new()),
        _ => None,
    };
    assert_eq!(
        command(&defaults(), env, |_| true, &file()).unwrap(),
        EditorCommand {
            program: "hx".to_string(),
            args: strings(&["+12", "/notes/todo.md"]),
            from_environment: true,
        },
        "an empty variable doesn't count, and isn't looked for on the PATH"
    );
}

#[test]
fn without_one_the_first_editor_thats_installed_is_used() {
    let installed = |program: &str| program == "micro" || program == "vi";
    let chosen = command(&defaults(), |_| None, installed, &file()).unwrap();
    assert_eq!(chosen.program, "micro", "nano isn't installed here");
    assert!(!chosen.from_environment);

    let chosen = command(&defaults(), |_| None, |_| true, &file()).unwrap();
    assert_eq!(chosen.program, "nano", "nano is first");
}

#[test]
fn a_command_can_have_arguments() {
    let env = |_: &str| Some("code --wait".to_string());
    let code = settings(&["$VISUAL"], &["--goto", "{file}:{line}"]);
    assert_eq!(
        command(&code, env, |_| true, &file()).unwrap(),
        EditorCommand {
            program: "code".to_string(),
            args: strings(&["--wait", "--goto", "/notes/todo.md:12"]),
            from_environment: true,
        }
    );
    // A command written in the config is looked for by its program.
    let zed = settings(&["zed --wait", "nano"], &["{file}"]);
    let chosen = command(&zed, |_| None, |program| program == "zed", &file()).unwrap();
    assert_eq!(chosen.args, strings(&["--wait", "/notes/todo.md"]));
}

#[test]
fn no_editor_says_how_to_set_one() {
    let error = command(&defaults(), |_| None, |_| false, &file()).unwrap_err();
    assert!(error.contains("$EDITOR"), "{error}");
    assert!(error.contains("nano, micro, vi"), "{error}");
}
