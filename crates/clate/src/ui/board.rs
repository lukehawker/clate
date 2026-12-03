//! The board view: a column of cards for each value of the `group_by` field.
//!
//! Columns are `column_width` wide, and the board scrolls sideways as little
//! as needed to keep the selected column on screen. The selected column
//! scrolls down to keep the selected card on screen; the others start at
//! the top.

use clate_core::Item;
use clate_core::config::ViewConfig;
use clate_core::fields::{Field, Kind};
use clate_core::query::Group;
use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::theme::color;
use crate::ui::input::wrap;
use crate::ui::table::{GAP, MORE, cell, fit, visible_columns};

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let Some(ViewConfig::Board(board)) = app.current_view() else {
        return;
    };
    if app.groups.is_empty() {
        // Only when empty columns are hidden and there are no cards.
        let filtered = app.state().filter.is_some() || board.filter.is_some();
        let message = if filtered {
            "No cards match the filter."
        } else {
            "No cards."
        };
        frame.render_widget(
            Paragraph::new(Line::styled(message, app.theme.muted)).alignment(Alignment::Center),
            area,
        );
        return;
    }

    let widths = vec![usize::from(board.column_width); app.groups.len()];
    let selected = app.state().column.min(app.groups.len() - 1);
    let shown = visible_columns(&widths, selected, usize::from(area.width));
    // Cards always show their title first.
    let columns = app.columns();
    let card_fields: Vec<&Field> = columns
        .iter()
        .filter_map(|name| app.fields.get(name))
        .filter(|f| f.kind != Kind::Title)
        .collect();
    let group_field = app.fields.get(&board.group_by);

    let mut x = area.x;
    for (i, width) in shown {
        let w = u16::try_from(width).unwrap_or(u16::MAX);
        let rect = Rect {
            x,
            width: w.min(area.right().saturating_sub(x)),
            ..area
        };
        let column = Column {
            group: &app.groups[i],
            field: group_field,
            card_fields: &card_fields,
            card_width: usize::from(board.column_width),
            is_selected: i == selected,
        };
        render_column(app, &column, frame, rect);
        x = x.saturating_add(w.saturating_add(u16::try_from(GAP).unwrap_or(1)));
    }
}

/// One column of the board, and what it needs to be drawn.
struct Column<'a> {
    group: &'a Group,
    /// The board's `group_by` field, if there is one.
    field: Option<&'a Field>,
    card_fields: &'a [&'a Field],
    /// Cards are laid out at the full column width. A column cut off at the
    /// edge of the screen shows the left part of them.
    card_width: usize,
    is_selected: bool,
}

fn render_column(app: &App, column: &Column, frame: &mut Frame, area: Rect) {
    let width = usize::from(area.width);
    let group = column.group;

    // The value, in its colour, and how many cards there are.
    let name = group_name(group, column.field);
    let mut style = group
        .color
        .map_or(app.theme.header, |c| Style::new().fg(color(c)))
        .add_modifier(Modifier::BOLD);
    if column.is_selected {
        style = style.add_modifier(Modifier::UNDERLINED);
    }
    let header = fit(
        vec![
            Span::styled(name, style),
            Span::styled(format!(" {}", group.rows.len()), app.theme.muted),
        ],
        width,
    );
    let rule_style = if column.is_selected {
        app.theme.accent
    } else {
        app.theme.border
    };
    let mut lines = vec![
        Line::from(header),
        Line::styled("─".repeat(width), rule_style),
    ];
    let body_height = usize::from(area.height).saturating_sub(lines.len());

    if group.rows.is_empty() {
        let style = if column.is_selected {
            app.theme.selection
        } else {
            app.theme.muted
        };
        lines.push(padded(vec![Span::raw(" No cards")], column.card_width).style(style));
        if column.is_selected {
            app.viewport.set(1);
        }
    } else {
        let cards: Vec<Vec<Line<'static>>> = group
            .rows
            .iter()
            .filter_map(|&r| app.items().get(r))
            .map(|item| card_lines(app, item, column.card_fields, column.card_width))
            .collect();
        let selected = column
            .is_selected
            .then(|| app.state().selected.min(cards.len().saturating_sub(1)));
        let heights: Vec<usize> = cards.iter().map(Vec::len).collect();
        let (first, end) = fit_cards(&heights, selected, body_height);
        if column.is_selected {
            app.viewport.set((end - first).max(1));
        }

        if first > 0 {
            lines.push(Line::styled(format!(" ↑ {first} more"), app.theme.muted));
        }
        for (i, card) in cards.into_iter().enumerate().take(end).skip(first) {
            if i > first {
                lines.push(Line::default());
            }
            let is_selected = Some(i) == selected;
            lines.extend(card.into_iter().map(|line| {
                if is_selected {
                    line.style(app.theme.selection)
                } else {
                    line
                }
            }));
        }
        if end < group.rows.len() {
            let more = group.rows.len() - end;
            lines.push(Line::styled(format!(" ↓ {more} more"), app.theme.muted));
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
}

/// A column's heading: its value, or `(none)` for cards without one. For
/// the built-in `done`, `done` and `not done`.
fn group_name(group: &Group, field: Option<&Field>) -> String {
    match (&group.value, field.map(|f| &f.kind)) {
        (Some(v), Some(Kind::Done)) if v == "true" => "done".to_string(),
        (Some(v), Some(Kind::Done)) if v == "false" => "not done".to_string(),
        (Some(v), _) => v.clone(),
        (None, _) => "(none)".to_string(),
    }
}

/// A card: its title, wrapped, then a line for each card field that has a
/// value. Every line is the column's width, so the selected card's
/// background fills it.
fn card_lines(app: &App, item: &Item, fields: &[&Field], width: usize) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(2).max(1);
    let plain = clate_core::inline::plain(&item.title);
    let (title, style) = if plain.is_empty() {
        ("(no title)", app.theme.muted)
    } else {
        (plain.as_str(), Style::new().add_modifier(Modifier::BOLD))
    };
    // The title, with a mark after it if there's more to read.
    let more = if item.has_more() { MORE } else { "" };
    let wrapped = wrap(&format!("{title}{more}"), inner);
    let last = wrapped.len().saturating_sub(1);
    let mut lines: Vec<Line<'static>> = wrapped
        .into_iter()
        .enumerate()
        .map(|(n, l)| {
            let spans = match l.strip_suffix(MORE.trim_start()) {
                Some(text) if n == last && !more.is_empty() => vec![
                    Span::raw(" "),
                    Span::styled(text.to_string(), style),
                    Span::styled(MORE.trim_start(), app.theme.muted),
                ],
                _ => vec![Span::raw(" "), Span::styled(l, style)],
            };
            padded(spans, width)
        })
        .collect();
    for field in fields {
        let value = cell(app, item, Some(field));
        if value.is_empty() {
            continue;
        }
        let mut spans = vec![
            Span::raw(" "),
            Span::styled(format!("{} ", field.label), app.theme.muted),
        ];
        spans.extend(value);
        lines.push(padded(spans, width));
    }
    lines
}

/// Spans cut or padded with spaces to exactly `width`.
fn padded(spans: Vec<Span<'static>>, width: usize) -> Line<'static> {
    let mut spans = fit(spans, width);
    let used: usize = spans.iter().map(|s| s.content.width()).sum();
    if used < width {
        spans.push(Span::raw(" ".repeat(width - used)));
    }
    Line::from(spans)
}

/// Which cards fit in `height` lines, given each card's height: from
/// `first` up to, but not including, `end`. Cards are separated by a blank
/// line, and a line is kept for "↑ N more" above and "↓ N more" below when
/// cards are cut off. The selected card is always shown, and at least one
/// card is, even if it doesn't fit.
pub fn fit_cards(heights: &[usize], selected: Option<usize>, height: usize) -> (usize, usize) {
    let end_from = |first: usize| {
        let mut used = usize::from(first > 0);
        let mut end = first;
        while end < heights.len() {
            let gap = usize::from(end > first);
            let more_below = usize::from(end + 1 < heights.len());
            if end > first && used + gap + heights[end] + more_below > height {
                break;
            }
            used += gap + heights[end];
            end += 1;
        }
        end
    };
    let target = selected.unwrap_or(0).min(heights.len().saturating_sub(1));
    let mut first = 0;
    while first < target && end_from(first) <= target {
        first += 1;
    }
    (first, end_from(first))
}
