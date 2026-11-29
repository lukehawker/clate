//! Opening a file in the user's own editor. The app and the start screen ask
//! for it, and the terminal loop does it, since the editor needs the
//! terminal while it runs.

use std::path::PathBuf;

use clate_core::config::ExternalEditor;

/// A file to open in the external editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct External {
    pub file: PathBuf,
    /// The line to start on, counting from 1.
    pub line: usize,
    /// Whether the file is a config, so it's loaded again as one after.
    pub config: bool,
}

impl External {
    pub fn markdown(file: PathBuf, line: usize) -> External {
        External {
            file,
            line,
            config: false,
        }
    }

    pub fn config(file: PathBuf, line: usize) -> External {
        External {
            file,
            line,
            config: true,
        }
    }
}

/// What to run to open a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorCommand {
    pub program: String,
    pub args: Vec<String>,
    /// Whether it came from an environment variable, rather than being the
    /// first editor found, which the user may not know how to change.
    pub from_environment: bool,
}

/// What to run to open `external`: the first of `settings.command` that's
/// there, split at spaces, then `settings.args` with `{file}` and `{line}`
/// filled in. `$NAME` is an environment variable, looked up with `env`, and
/// used if it's set; any other command is used if `installed` finds its
/// program.
pub fn command(
    settings: &ExternalEditor,
    env: impl Fn(&str) -> Option<String>,
    installed: impl Fn(&str) -> bool,
    external: &External,
) -> Result<EditorCommand, String> {
    let words =
        |text: &str| -> Vec<String> { text.split_whitespace().map(str::to_string).collect() };
    let chosen = settings.command.iter().find_map(|candidate| {
        let (words, from_environment) = match candidate.strip_prefix('$') {
            Some(name) => (words(&env(name)?), true),
            None => {
                let words = words(candidate);
                if !words.first().is_some_and(|program| installed(program)) {
                    return None;
                }
                (words, false)
            }
        };
        (!words.is_empty()).then_some((words, from_environment))
    });
    let Some((mut words, from_environment)) = chosen else {
        return Err(format!(
            "there's no editor to open it in: set $EDITOR, or `external_editor.command` in your user config (~/.config/clate/config.yaml). None of these is set or installed: {}",
            settings.command.join(", ")
        ));
    };
    let program = words.remove(0);
    let file = external.file.to_string_lossy();
    let line = external.line.to_string();
    words.extend(
        settings
            .args
            .iter()
            .map(|arg| arg.replace("{file}", &file).replace("{line}", &line)),
    );
    Ok(EditorCommand {
        program,
        args: words,
        from_environment,
    })
}

/// Whether a program can be run: a path to a file, or a name found in a
/// folder on the `PATH` (on Windows, with one of `PATHEXT`'s extensions).
pub fn installed(program: &str) -> bool {
    let program = std::path::Path::new(program);
    if program.components().count() > 1 {
        return is_program(program);
    }
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".to_string())
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        Vec::new()
    };
    std::env::split_paths(&path).any(|folder| {
        let plain = folder.join(program);
        is_program(&plain)
            || extensions.iter().any(|ext| {
                let mut with = plain.clone().into_os_string();
                with.push(ext);
                is_program(std::path::Path::new(&with))
            })
    })
}

#[cfg(unix)]
fn is_program(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_program(path: &std::path::Path) -> bool {
    path.is_file()
}
