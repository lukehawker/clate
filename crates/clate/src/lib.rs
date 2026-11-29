//! The clate app: an open database's state and logic (`app`), the start
//! screen (`home`), moving between them (`session`), how they're drawn
//! (`ui`), and the terminal and file watching around them (`tui`, `watch`),
//! including handing the terminal to the user's editor (`external`).
//!
//! Behaviour lives in [`app::App::update`], [`home::Home::update`] and
//! [`session::Session::update`], and drawing in [`ui`], so both can be
//! tested without a terminal.

pub mod app;
pub mod external;
pub mod home;
pub mod keymap;
pub mod session;
pub mod theme;
pub mod tui;
pub mod ui;
pub mod watch;
