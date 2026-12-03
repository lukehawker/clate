//! Drawing the start screen.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::app::Action;
use crate::home::{Entry, Home, HomeMode, NewDatabaseStep};
use crate::ui::input::{TextInput, notes, render_bar};
use crate::ui::popup::{self, HelpSection, Look};
use crate::ui::table::fit;

pub fn render(home: &Home, frame: &mut Frame) {
    let area = frame.area();
    let theme = &home.theme;
    frame.render_widget(Block::new().style(theme.base), area);

    let bar_notes = match &home.mode {
        HomeMode::NewFile { error, .. } => notes(theme, error.as_ref(), None, area.width),
        HomeMode::NewDatabase { error, hint, .. } => {
            notes(theme, error.as_ref(), hint.as_deref(), area.width)
        }
        _ => Vec::new(),
    };
    let bar_height = match &home.mode {
        HomeMode::Filter(_) | HomeMode::NewFile { .. } | HomeMode::NewDatabase { .. } => {
            u16::try_from(bar_notes.len() + 1).unwrap_or(1)
        }
        _ => 0,
    };
    let [title, _gap, list, bar, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(bar_height),
        Constraint::Length(1),
    ])
    .areas(area);

    let heading = fit(
        vec![
            Span::styled(" clate", theme.accent.add_modifier(Modifier::BOLD)),
            Span::styled(format!(" › {}", home.place), theme.muted),
        ],
        usize::from(title.width),
    );
    frame.render_widget(Paragraph::new(Line::from(heading)), title);

    render_list(home, frame, list);

    let input = |input: &TextInput, prompt: &str, frame: &mut Frame| {
        render_bar(theme, prompt, input, &bar_notes, frame, bar);
    };
    match &home.mode {
        HomeMode::Filter(text) => input(text, "/ ", frame),
        HomeMode::NewFile { input: text, .. } => input(text, "New file: ", frame),
        HomeMode::NewDatabase {
            step, input: text, ..
        } => {
            let prompt = match step {
                NewDatabaseStep::Source => {
                    "New database from (a file, or a glob like notes/*.md): "
                }
                NewDatabaseStep::Name { .. } => "Name it: ",
            };
            input(text, prompt, frame);
        }
        _ => {}
    }
    render_status(home, frame, status);

    let look = Look {
        theme: &home.theme,
        keymap: &home.keymap,
    };
    match &home.mode {
        HomeMode::Help { scroll } => {
            home.popup_end
                .set(popup::help(look, &home_help(), *scroll, frame, area));
        }
        HomeMode::Error {
            title,
            report,
            scroll,
        } => {
            home.popup_end
                .set(popup::error(look, title, report, *scroll, frame, area));
        }
        _ => {}
    }
}

/// The keys listed in the help for the start screen, and what they do.
pub fn home_help() -> Vec<HelpSection> {
    use Action::*;
    vec![
        HelpSection {
            heading: "Moving around",
            actions: vec![
                (MoveUp, "up"),
                (MoveDown, "down"),
                (FirstRow, "to the top"),
                (LastRow, "to the bottom"),
                (PageUp, "page up"),
                (PageDown, "page down"),
            ],
        },
        HelpSection {
            heading: "Files",
            actions: vec![
                (Confirm, "open"),
                (Filter, "filter the list"),
                (Cancel, "clear the filter"),
                (NewItem, "new file"),
                (NewDatabase, "new database"),
                (OpenFile, "open in your editor"),
                (EditConfig, "edit the config"),
            ],
        },
        HelpSection {
            heading: "Leaving",
            actions: vec![(Quit, "quit")],
        },
    ]
}

/// The entries, under the headings "Databases" and "Files", scrolled to
/// keep the selected one on screen.
fn render_list(home: &Home, frame: &mut Frame, area: Rect) {
    let theme = &home.theme;
    let width = usize::from(area.width);
    let visible = home.visible();
    let name_width = visible
        .iter()
        .filter_map(|e| match e {
            Entry::Database { name, .. } => Some(name.width()),
            _ => None,
        })
        .max()
        .unwrap_or(0);

    // Lines, with the index of the entry each one is, if it's one.
    let mut lines: Vec<(Line<'static>, Option<usize>)> = Vec::new();
    let mut last_group = "";
    for (i, entry) in visible.iter().enumerate() {
        let group = match entry {
            Entry::BadConfig { .. } => "Problems",
            Entry::Database { .. } | Entry::NewDatabase => "Databases",
            Entry::File { .. } | Entry::NewFile => "Files",
        };
        if group != last_group {
            if !lines.is_empty() {
                lines.push((Line::default(), None));
            }
            lines.push((Line::styled(format!(" {group}"), theme.header), None));
            if group == "Files" && !visible.iter().any(|e| matches!(e, Entry::File { .. })) {
                let text = if home.filter.is_empty() {
                    "   No Markdown files here.".to_string()
                } else {
                    format!("   No files match “{}”.", home.filter)
                };
                lines.push((Line::styled(text, theme.muted), None));
            }
            last_group = group;
        }
        let (left, right) = match entry {
            Entry::Database {
                name,
                source,
                items,
                ..
            } => (
                vec![
                    Span::raw(format!("   {name:<name_width$}  ")),
                    Span::styled(source.clone(), theme.muted),
                ],
                items_text(*items),
            ),
            // A file with nothing to show is dimmed.
            Entry::File { path, items } => (
                vec![Span::styled(
                    format!("   {}", path.to_string_lossy()),
                    if *items == Some(0) {
                        theme.muted
                    } else {
                        Style::new()
                    },
                )],
                items_text(*items),
            ),
            Entry::BadConfig { name, .. } => (
                vec![
                    Span::raw(format!("   {name}  ")),
                    Span::styled("has a mistake", theme.error),
                ],
                String::new(),
            ),
            Entry::NewFile => (
                vec![Span::styled("   New file…", theme.accent)],
                String::new(),
            ),
            Entry::NewDatabase => (
                vec![Span::styled("   New database…", theme.accent)],
                String::new(),
            ),
        };
        lines.push((row(left, &right, width, theme), Some(i)));
    }

    let height = usize::from(area.height);
    home.viewport.set(height.max(1));
    let selected = home.selected.min(visible.len().saturating_sub(1));
    let selected_line = lines
        .iter()
        .position(|(_, i)| *i == Some(selected))
        .unwrap_or(0);
    let offset = (selected_line + 1).saturating_sub(height);
    let shown: Vec<Line> = lines
        .into_iter()
        .skip(offset)
        .take(height)
        .map(|(line, i)| {
            if i == Some(selected) {
                line.style(theme.selection)
            } else {
                line
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(shown), area);
}

/// A line with `left` on the left and `right` (muted) on the right, filling
/// `width`, so the selection's background fills it.
fn row(
    left: Vec<Span<'static>>,
    right: &str,
    width: usize,
    theme: &crate::theme::Theme,
) -> Line<'static> {
    let right_width = right.width() + usize::from(!right.is_empty()) * 2;
    let mut spans = fit(left, width.saturating_sub(right_width));
    let used: usize = spans.iter().map(|s| s.content.width()).sum();
    let gap = width.saturating_sub(used + right_width);
    spans.push(Span::raw(" ".repeat(gap)));
    if !right.is_empty() {
        spans.push(Span::styled(format!("{right}  "), theme.muted));
    }
    Line::from(spans)
}

fn items_text(items: Option<usize>) -> String {
    match items {
        None => "can't read".to_string(),
        Some(0) => "no items".to_string(),
        Some(1) => "1 item".to_string(),
        Some(n) => format!("{n} items"),
    }
}

fn render_status(home: &Home, frame: &mut Frame, area: Rect) {
    let theme = &home.theme;
    let left: Vec<Span<'static>> = match &home.message {
        Some(message) => {
            let style = if message.is_error {
                theme.error
            } else {
                theme.success
            };
            vec![Span::raw(" "), Span::styled(message.text.clone(), style)]
        }
        None => {
            let (databases, files) = home.counts();
            let plural = |n: usize, one: &str, many: &str| {
                format!("{n} {}", if n == 1 { one } else { many })
            };
            let mut spans = vec![Span::raw(format!(
                " {} · {}",
                plural(databases, "database", "databases"),
                plural(files, "file", "files")
            ))];
            if !home.filter.is_empty() {
                spans.push(Span::styled("  filter: ", theme.muted));
                spans.push(Span::raw(home.filter.clone()));
            }
            spans
        }
    };
    let keys = |action: &Action| home.keymap.keys_for(action);
    let hint = format!(
        "{} open · {} filter · {} new file · {} help ",
        keys(&Action::Confirm),
        keys(&Action::Filter),
        keys(&Action::NewItem),
        keys(&Action::Help)
    );
    // The hint is shown if there's room for it after the left side.
    let left_width: usize = left.iter().map(|s| s.content.width()).sum();
    let room = usize::from(area.width).saturating_sub(left_width + 1);
    let hint_width = if hint.width() <= room {
        u16::try_from(hint.width()).unwrap_or(0)
    } else {
        0
    };
    let [left_area, _gap, right_area] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(hint_width),
    ])
    .areas(area);
    let left = fit(left, usize::from(left_area.width));
    frame.render_widget(Paragraph::new(Line::from(left)), left_area);
    let hint = fit(
        vec![Span::styled(hint, theme.muted)],
        usize::from(right_area.width),
    );
    frame.render_widget(Paragraph::new(Line::from(hint)), right_area);
}
