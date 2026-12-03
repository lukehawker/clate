//! The status bar at the bottom.

use clate_core::config::SortKey;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::app::{Action, App};
use crate::ui::table::fit;

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let theme = &app.theme;
    let view = app.current_view().map_or("", |v| v.name());
    let mut left: Vec<Span<'static>> = if app.page {
        // The file to read, and how to get to the table.
        let keys = app.keymap.key_for(&Action::TogglePage);
        vec![
            Span::styled(format!(" {} › page ", app.db_name), theme.header),
            Span::raw("  "),
            Span::styled(format!("{keys} table"), theme.muted),
        ]
    } else {
        vec![
            Span::styled(format!(" {} › {view} ", app.db_name), theme.header),
            Span::raw("  "),
            Span::raw(format!(
                "{} of {} {}",
                app.rows.len(),
                app.total,
                if app.is_board() { "cards" } else { "rows" }
            )),
        ]
    };
    if app.dirty {
        left.push(Span::styled("  ● unsaved", theme.warning));
    }

    // A message takes over the bar. A filter that isn't valid yet is
    // explained above the filter bar.
    if let Some(message) = &app.message {
        let style = if message.is_error {
            theme.error
        } else {
            theme.success
        };
        left.push(Span::raw("  "));
        left.push(Span::styled(message.text.clone(), style));
    } else {
        if let Some(filter) = &app.state().filter {
            left.push(Span::styled("  filter: ", theme.muted));
            left.push(Span::raw(filter.text.clone()));
        }
        if app.state().sort.is_some() {
            left.push(Span::styled("  sort: ", theme.muted));
            left.push(Span::raw(describe_sort(&app.sort())));
        }
    }

    let help = format!(
        "{} back · {} help ",
        app.keymap.key_for(&Action::Back),
        app.keymap.key_for(&Action::Help)
    );
    // The hint is shown if there's room for it after the left side, so a
    // message is shown whole when it can be.
    let left_width: usize = left.iter().map(|s| s.content.width()).sum();
    let room = usize::from(area.width).saturating_sub(left_width + 1);
    let width = if help.width() <= room {
        u16::try_from(help.width()).unwrap_or(0)
    } else {
        0
    };
    let [left_area, _gap, right_area] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(width),
    ])
    .areas(area);
    let left = fit(left, usize::from(left_area.width));
    frame.render_widget(Paragraph::new(Line::from(left)), left_area);
    let help = fit(
        vec![Span::styled(help, theme.muted)],
        usize::from(right_area.width),
    );
    frame.render_widget(Paragraph::new(Line::from(help)), right_area);
}

fn describe_sort(sort: &[SortKey]) -> String {
    let keys: Vec<String> = sort.iter().map(ToString::to_string).collect();
    if keys.is_empty() {
        "none".to_string()
    } else {
        keys.join(", ")
    }
}
