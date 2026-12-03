//! The table view.

use clate_core::config::ViewConfig;
use clate_core::fields::{Field, Kind, Value};
use clate_core::{Item, inline};
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Row, Table};
use unicode_width::UnicodeWidthStr;

use crate::app::{Action, App};
use crate::theme::color;

/// Space between columns.
pub const GAP: usize = 1;

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let columns = app.columns();
    let fields: Vec<Option<&Field>> = columns.iter().map(|c| app.fields.get(c)).collect();
    let sort = app.sort();

    // Headers, with ▲ or ▼ on the fields being sorted by.
    let headers: Vec<String> = columns
        .iter()
        .zip(&fields)
        .map(|(name, field)| {
            let label = field.map_or(name.as_str(), |f| f.label.as_str());
            match sort.iter().find(|k| &k.field == name) {
                Some(k) if k.descending => format!("{label} ▼"),
                Some(_) => format!("{label} ▲"),
                None => label.to_string(),
            }
        })
        .collect();

    // Every cell of every row, so widths don't change while scrolling.
    let cells: Vec<Vec<Vec<Span>>> = app
        .rows
        .iter()
        .filter_map(|&r| app.items().get(r))
        .map(|item| fields.iter().map(|f| cell(app, item, *f)).collect())
        .collect();

    // A field's own width, or else what fits its values, up to the view's
    // `max_column_width`.
    let table = match app.current_view() {
        Some(ViewConfig::Table(table)) => Some(table),
        _ => None,
    };
    let max_width = table.map_or(usize::MAX, |t| usize::from(t.max_column_width));
    let widths: Vec<usize> = fields
        .iter()
        .enumerate()
        .map(|(i, field)| match field.and_then(|f| f.width) {
            Some(w) => usize::from(w),
            None => cells
                .iter()
                .map(|row| spans_width(&row[i]))
                .chain(std::iter::once(headers[i].width()))
                .max()
                .unwrap_or(0)
                .min(max_width),
        })
        .collect();
    let empty_cell = table.map_or("", |t| t.empty_cell.as_str());

    let selected_column = app.state().column.min(columns.len().saturating_sub(1));
    let shown = visible_columns(&widths, selected_column, usize::from(area.width));

    let body_height = usize::from(area.height.saturating_sub(1));
    app.viewport.set(body_height);

    let header = Row::new(
        shown
            .iter()
            .map(|&(i, w)| Line::from(fit(vec![Span::raw(headers[i].clone())], w))),
    )
    .style(app.theme.header);

    if app.rows.is_empty() {
        let table = Table::new(Vec::<Row>::new(), constraints(&shown)).header(header);
        frame.render_widget(table, area);
        let message = if app.state().filter.is_some()
            || app.current_view().and_then(|v| v.filter()).is_some()
        {
            "No rows match the filter.".to_string()
        } else if app.showing_marked_only() {
            let keys = app.keymap.keys_for(&Action::ShowAllItems);
            let page = app.keymap.key_for(&Action::TogglePage);
            format!(
                "No tasks or items with fields here. {keys} shows every list item, and {page} reads the file."
            )
        } else {
            "No rows.".to_string()
        };
        let body = Rect {
            y: area.y.saturating_add(1),
            height: area.height.saturating_sub(1),
            ..area
        };
        let paragraph =
            Paragraph::new(Line::styled(message, app.theme.muted)).alignment(Alignment::Center);
        frame.render_widget(paragraph, body);
        return;
    }

    // Keep the selected row on screen.
    let selected = app.state().selected.min(app.rows.len() - 1);
    let mut offset = app.state().offset.min(selected);
    if body_height > 0 && selected >= offset + body_height {
        offset = selected + 1 - body_height;
    }

    let rows = cells
        .into_iter()
        .enumerate()
        .skip(offset)
        .take(body_height)
        .map(|(index, row)| {
            let is_selected = index == selected;
            let row_style = if is_selected {
                app.theme.selection
            } else {
                Style::new()
            };
            let mut row = row;
            let line_cells = shown.iter().map(|&(i, w)| {
                let mut spans = std::mem::take(&mut row[i]);
                // The selected row shows which fields the item doesn't have.
                if is_selected && spans_width(&spans) == 0 && !empty_cell.is_empty() {
                    spans = vec![Span::styled(empty_cell.to_string(), app.theme.muted)];
                }
                let mut line = Line::from(fit_marked(spans, w, app));
                if is_selected && i == selected_column {
                    line = line.style(toggle_reversed(row_style));
                }
                line
            });
            Row::new(line_cells.collect::<Vec<_>>()).style(row_style)
        });

    let table = Table::new(rows, constraints(&shown))
        .header(header)
        .column_spacing(u16::try_from(GAP).unwrap_or(1));
    frame.render_widget(table, area);
}

fn constraints(shown: &[(usize, usize)]) -> Vec<Constraint> {
    shown
        .iter()
        .map(|&(_, w)| Constraint::Length(u16::try_from(w).unwrap_or(u16::MAX)))
        .collect()
}

/// The selected cell stands out from its row by swapping its colours.
fn toggle_reversed(style: Style) -> Style {
    if style.add_modifier.contains(Modifier::REVERSED) {
        style.remove_modifier(Modifier::REVERSED)
    } else {
        style.add_modifier(Modifier::REVERSED)
    }
}

/// Which columns fit on screen, with their widths. The selected column is
/// always shown: the table scrolls sideways as little as needed to show it.
/// If there's room left after the columns that fit, the next one is shown
/// cut to fit it, and a column wider than the screen is cut to the screen.
pub fn visible_columns(widths: &[usize], selected: usize, available: usize) -> Vec<(usize, usize)> {
    if widths.is_empty() || available == 0 {
        return Vec::new();
    }
    let selected = selected.min(widths.len() - 1);
    let span = |from: usize, to: usize| -> usize {
        widths[from..=to].iter().sum::<usize>() + GAP * (to - from)
    };
    let start = (0..=selected)
        .find(|&s| span(s, selected) <= available)
        .unwrap_or(selected);

    let mut shown = Vec::new();
    let mut used = 0;
    for (i, &w) in widths.iter().enumerate().skip(start) {
        let gap = if shown.is_empty() { 0 } else { GAP };
        if used + gap + w <= available {
            shown.push((i, w));
            used += gap + w;
        } else {
            // Enough room for a character and the ellipsis.
            let room = available.saturating_sub(used + gap);
            if room >= 2 || shown.is_empty() {
                shown.push((i, room.max(1).min(available)));
            }
            break;
        }
    }
    shown
}

/// The text of a cell, in pieces with their own styles.
pub fn cell(app: &App, item: &Item, field: Option<&Field>) -> Vec<Span<'static>> {
    // `app` is only needed for the theme's warning style.
    let Some(field) = field else {
        return Vec::new();
    };
    match &field.kind {
        Kind::Title => {
            let mut spans: Vec<Span<'static>> = inline::runs(&item.title)
                .into_iter()
                .map(|run| {
                    let style = run_style(app, &run);
                    Span::styled(run.text, style)
                })
                .collect();
            // There's more to read: the pane or `z` shows it.
            if item.has_more() {
                spans.push(Span::styled(MORE, app.theme.muted));
            }
            spans
        }
        Kind::Done => {
            let mark = match item.checkbox {
                Some(true) => "[x]",
                Some(false) => "[ ]",
                None => "",
            };
            vec![Span::raw(mark)]
        }
        Kind::Select { .. } | Kind::Multi { .. } => match field.value(item) {
            Some(Value::Text(text)) => vec![option_span(field, text)],
            Some(Value::Multi(values)) => {
                let mut spans = Vec::new();
                for (n, value) in values.into_iter().enumerate() {
                    if n > 0 {
                        spans.push(Span::raw(", "));
                    }
                    spans.push(option_span(field, value));
                }
                spans
            }
            Some(Value::Invalid(raw)) => vec![Span::styled(raw, app.theme.warning)],
            _ => Vec::new(),
        },
        _ => match (field.value(item), field.display(item)) {
            (Some(Value::Invalid(raw)), _) => vec![Span::styled(raw, app.theme.warning)],
            (_, Some(text)) => vec![Span::raw(text)],
            (_, None) => Vec::new(),
        },
    }
}

/// An option's value, in its colour if it has one.
fn option_span(field: &Field, value: String) -> Span<'static> {
    match field.option(&value).and_then(|o| o.color) {
        Some(c) => Span::styled(value, Style::new().fg(color(c))),
        None => Span::raw(value),
    }
}

pub fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|s| s.content.width()).sum()
}

/// Cut spans to fit `width`, ending with `…` if anything was cut.
/// The mark after a title whose item has more text than its own line.
pub const MORE: &str = " ¶";

/// How a run of a title is shown: bold, italic, struck out, a link, or code.
pub fn run_style(app: &App, run: &inline::Run) -> Style {
    let mut style = if run.code {
        app.theme.accent
    } else {
        Style::new()
    };
    if run.bold {
        style = style.add_modifier(Modifier::BOLD);
    }
    if run.italic {
        style = style.add_modifier(Modifier::ITALIC);
    }
    if run.strike {
        style = style.add_modifier(Modifier::CROSSED_OUT);
    }
    if run.link {
        style = style.add_modifier(Modifier::UNDERLINED);
    }
    style
}

/// Like [`fit`], but a [`MORE`] mark at the end stays when the rest is cut.
fn fit_marked(mut spans: Vec<Span<'static>>, width: usize, app: &App) -> Vec<Span<'static>> {
    let marked = spans.last().is_some_and(|s| s.content == MORE);
    if !marked || spans_width(&spans) <= width {
        return fit(spans, width);
    }
    spans.pop();
    let mut out = fit(spans, width.saturating_sub(MORE.width()));
    out.push(Span::styled(MORE, app.theme.muted));
    out
}

pub fn fit(spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    if spans_width(&spans) <= width {
        return spans;
    }
    if width == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut room = width - 1; // leave space for the ellipsis
    for span in spans {
        let mut text = String::new();
        for c in span.content.chars() {
            let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
            if w > room {
                room = 0;
                break;
            }
            room -= w;
            text.push(c);
        }
        out.push(Span::styled(text, span.style));
        if room == 0 {
            break;
        }
    }
    out.push(Span::raw("…"));
    out
}
