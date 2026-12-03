//! Drawing the app. [`render`] draws the whole screen from the app's state,
//! and changes nothing but how many rows fit on screen and how far a pop-up
//! can scroll.

pub mod board;
pub mod home;
pub mod input;
pub mod page;
pub mod pane;
pub mod popup;
pub mod status;
pub mod table;

use clate_core::config::ViewConfig;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use crate::app::{Action, App, Mode};
use crate::session::{Screen, Session};
use crate::ui::popup::HelpSection;

/// Draw whatever's on screen: the start screen, or an open database.
pub fn render_session(session: &Session, frame: &mut Frame) {
    match &session.screen {
        Screen::Home(home) => home::render(home, frame),
        Screen::App(app) => render(app, frame),
    }
}

pub fn render(app: &App, frame: &mut Frame) {
    let area = frame.area();
    frame.render_widget(Block::new().style(app.theme.base), area);

    // The filter or edit bar takes at most half the screen.
    let bar_height = match &app.mode {
        Mode::Filter(bar) => input::filter_height(app, bar, area.width),
        Mode::Edit(bar) => input::edit_height(app, bar, area.width),
        _ => 0,
    }
    .min(area.height / 2);
    let [tabs, body, bar, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(bar_height),
        Constraint::Length(1),
    ])
    .areas(area);

    render_tabs(app, frame, tabs);
    let body = Rect {
        y: body.y.saturating_add(1),
        height: body.height.saturating_sub(1),
        ..body
    };
    // The reading pane takes at most half of what's left. A page has no
    // rows to show it for.
    let (body, pane) = if app.pane_open && !app.page {
        let height = app.config().pane.height.min(body.height / 2);
        let [body, pane] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(height)]).areas(body);
        (body, Some(pane))
    } else {
        (body, None)
    };
    match app.current_view() {
        _ if app.page => page::render(app, frame, body),
        Some(ViewConfig::Table(_)) | None => table::render(app, frame, body),
        Some(ViewConfig::Board(_)) => board::render(app, frame, body),
    }
    if let Some(pane) = pane {
        pane::render(app, frame, pane);
    }
    match &app.mode {
        Mode::Filter(filter) => input::render_filter(app, filter, frame, bar),
        Mode::Edit(edit) => input::render_edit(app, edit, frame, bar),
        _ => {}
    }
    status::render(app, frame, status);

    match &app.mode {
        Mode::Picker(picker) => popup::picker(app, picker, frame, area),
        Mode::Help { scroll } => {
            let end = popup::help(popup::Look::of(app), &app_help(app), *scroll, frame, area);
            app.popup_end.set(end);
        }
        Mode::Value {
            title,
            text,
            scroll,
        } => {
            let end = popup::value(popup::Look::of(app), title, text, *scroll, frame, area);
            app.popup_end.set(end);
        }
        Mode::ConfigError { report, scroll } => {
            let end = popup::error(
                popup::Look::of(app),
                "Config error",
                report,
                *scroll,
                frame,
                area,
            );
            app.popup_end.set(end);
        }
        Mode::Prompt(prompt) => popup::prompt(app, prompt, frame, area),
        Mode::Normal | Mode::Filter(_) | Mode::Edit(_) => {}
    }
}

/// The keys listed in the help for a table or board, and what they do.
pub fn app_help(app: &App) -> Vec<HelpSection> {
    use Action::*;
    let board = app.is_board();
    let mut editing = vec![
        (
            Edit,
            if board {
                "edit the card"
            } else {
                "edit the cell"
            },
        ),
        (ToggleDone, "tick or untick"),
        (NewItem, "new item"),
        (DeleteItem, "delete item"),
        (AddField, "add a field"),
    ];
    if board {
        editing.push((MoveCardLeft, "move card to the left"));
        editing.push((MoveCardRight, "move card to the right"));
    }
    editing.extend([(Undo, "undo"), (Redo, "redo"), (Save, "save now")]);
    let mut views = vec![
        (NextView, "next view"),
        (PrevView, "previous view"),
        (PickView, "choose a view"),
        (Filter, "filter"),
        (Sort, "sort"),
        (
            Columns,
            if board {
                "choose card fields"
            } else {
                "choose columns"
            },
        ),
    ];
    if !board {
        views.push((Expand, "show a cell or entry"));
    }
    views.push((TogglePane, "reading pane on/off"));
    views.push((ShowAllItems, "every list item"));
    views.push((TogglePage, "read as a page"));
    views.push((SaveView, "save as a new view"));
    vec![
        HelpSection {
            heading: "Moving around",
            actions: vec![
                (MoveUp, "up"),
                (MoveDown, "down"),
                (MoveLeft, "left"),
                (MoveRight, "right"),
                (FirstRow, "to the top"),
                (LastRow, "to the bottom"),
                (PageUp, "page up"),
                (PageDown, "page down"),
            ],
        },
        HelpSection {
            heading: "Editing",
            actions: editing,
        },
        HelpSection {
            heading: "Views",
            actions: views,
        },
        HelpSection {
            heading: "Files",
            actions: vec![
                (OpenFile, "open in your editor"),
                (EditConfig, "edit the config"),
            ],
        },
        HelpSection {
            heading: "Leaving",
            actions: vec![(Back, "back to the file list"), (Quit, "quit")],
        },
    ]
}

/// The database's views along the top, with the current one marked.
fn render_tabs(app: &App, frame: &mut Frame, area: Rect) {
    let mut spans = vec![Span::raw(" ")];
    for (i, view) in app.db.views.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" │ ", app.theme.border));
        }
        let name = view.name().to_string();
        if i == app.view {
            spans.push(Span::styled(
                name,
                app.theme
                    .accent
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            ));
        } else {
            spans.push(Span::styled(name, app.theme.muted));
        }
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}
