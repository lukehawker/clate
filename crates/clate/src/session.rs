//! What's on screen: the start screen, or an open database. Moving between
//! them happens here, so it can be tested without a terminal.

use std::path::PathBuf;
use std::time::Duration;

use clate_core::config::LoadOptions;
use jiff::civil::Date;
use ratatui::crossterm::event::KeyEvent;

use crate::app::{Action, App, Report};
use crate::external::External;
use crate::home::{Home, Open};

pub enum Screen {
    Home(Box<Home>),
    App(Box<App>),
}

pub struct Session {
    pub screen: Screen,
    /// The settings from the command line, for loading configs: `--config`,
    /// `--set`, the user config and the current folder.
    base: LoadOptions,
    today: Date,
    quit: bool,
    /// Whether the files to watch changed since they were last asked for.
    watch_changed: bool,
}

impl Session {
    /// Start on the start screen.
    pub fn home(base: LoadOptions, today: Date) -> miette::Result<Session> {
        let base = LoadOptions {
            markdown: None,
            ..base
        };
        let home = Home::new(&base)?;
        Ok(Session {
            screen: Screen::Home(Box::new(home)),
            base,
            today,
            quit: false,
            watch_changed: true,
        })
    }

    /// Start with a database open, from the command line.
    pub fn with_app(app: App, base: LoadOptions, today: Date) -> Session {
        Session {
            screen: Screen::App(Box::new(app)),
            base: LoadOptions {
                markdown: None,
                ..base
            },
            today,
            quit: false,
            watch_changed: true,
        }
    }

    pub fn should_quit(&self) -> bool {
        self.quit
    }

    pub fn action_for_key(&self, key: &KeyEvent) -> Option<Action> {
        match &self.screen {
            Screen::Home(home) => home.action_for_key(key),
            Screen::App(app) => app.action_for_key(key),
        }
    }

    pub fn update(&mut self, action: Action) {
        match &mut self.screen {
            Screen::App(app) => {
                app.update(action);
                if app.should_quit {
                    if app.leave_home {
                        self.go_home();
                    } else {
                        self.quit = true;
                    }
                }
            }
            Screen::Home(home) => {
                home.update(action);
                if home.should_quit {
                    self.quit = true;
                }
                if let Some(open) = home.take_open() {
                    self.open(open);
                }
            }
        }
    }

    /// Open a database or file from the start screen. If it can't be
    /// opened, the start screen shows why.
    fn open(&mut self, open: Open) {
        let (options, db, file) = match &open {
            Open::Database { config, name } => (
                LoadOptions {
                    config: config.clone().or_else(|| self.base.config.clone()),
                    ..self.base.clone()
                },
                Some(name.as_str()),
                None,
            ),
            Open::File(path) => (
                LoadOptions {
                    markdown: Some(path.clone()),
                    ..self.base.clone()
                },
                None,
                Some(path.as_path()),
            ),
        };
        match App::open(options, db, file, None, self.today) {
            Ok(app) => {
                self.screen = Screen::App(Box::new(app));
                self.watch_changed = true;
            }
            Err(report) => {
                if let Screen::Home(home) = &mut self.screen {
                    home.show_error("Can't open it", Report::from_report(report));
                }
            }
        }
    }

    /// The settings for the external editor.
    pub fn external_editor(&self) -> clate_core::config::ExternalEditor {
        match &self.screen {
            Screen::App(app) => app.config().external_editor.clone(),
            Screen::Home(home) => home.external_editor(),
        }
    }

    /// A file to open in the external editor, if one was asked for.
    pub fn take_external(&mut self) -> Option<External> {
        match &mut self.screen {
            Screen::App(app) => app.take_external(),
            Screen::Home(home) => home.take_external(),
        }
    }

    /// After the external editor closed: load again what it may have
    /// changed. The start screen looks at the folder again, keeping its
    /// filter and selection. `result` is a note to show, if there is one, or
    /// why the editor couldn't be run.
    pub fn external_done(&mut self, external: &External, result: Result<Option<String>, String>) {
        match &mut self.screen {
            Screen::App(app) => app.external_done(external, result),
            Screen::Home(old) => {
                let message = match result {
                    Ok(note) => note.map(|text| crate::app::Message {
                        text,
                        is_error: false,
                    }),
                    Err(text) => Some(crate::app::Message {
                        text,
                        is_error: true,
                    }),
                };
                match Home::new(&self.base) {
                    Ok(mut home) => {
                        home.filter = old.filter.clone();
                        home.selected = old.selected.min(home.visible().len().saturating_sub(1));
                        home.message = message.or(old.message.take());
                        self.screen = Screen::Home(Box::new(home));
                    }
                    Err(report) => {
                        old.message = Some(crate::app::Message {
                            text: format!("Can't look at the folder again: {report}"),
                            is_error: true,
                        });
                    }
                }
            }
        }
    }

    /// Go back to the start screen, looking at the folder again.
    fn go_home(&mut self) {
        match Home::new(&self.base) {
            Ok(home) => {
                self.screen = Screen::Home(Box::new(home));
                self.watch_changed = true;
            }
            Err(report) => self.quit_with(report),
        }
    }

    /// Only if even the built-in config can't be loaded: there's nothing to
    /// show.
    fn quit_with(&mut self, report: miette::Report) {
        if let Screen::App(app) = &mut self.screen {
            app.should_quit = false;
            app.leave_home = false;
            app.message = Some(crate::app::Message {
                text: format!("Can't show the start screen: {report}"),
                is_error: true,
            });
        }
    }

    /// Every file to watch for changes.
    pub fn watched_files(&self) -> Vec<PathBuf> {
        match &self.screen {
            Screen::App(app) => app.watched_files(),
            Screen::Home(_) => Vec::new(),
        }
    }

    /// Folders to watch with the folders below them: a glob source's.
    pub fn watched_folders(&self) -> Vec<PathBuf> {
        match &self.screen {
            Screen::App(app) => app.watched_folders(),
            Screen::Home(_) => Vec::new(),
        }
    }

    /// Whether the files to watch changed since this was last called.
    pub fn take_watch_changed(&mut self) -> bool {
        let changed = std::mem::take(&mut self.watch_changed);
        match &mut self.screen {
            Screen::App(app) => app.take_watch_changed() || changed,
            Screen::Home(_) => changed,
        }
    }

    /// How long to wait after a file changes before reloading it.
    pub fn reload_delay(&self) -> Duration {
        Duration::from_millis(match &self.screen {
            Screen::App(app) => app.config().editor.reload_delay_ms,
            Screen::Home(home) => home.reload_delay_ms,
        })
    }
}
