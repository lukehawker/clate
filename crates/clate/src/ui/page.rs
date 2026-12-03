//! A file shown as a page, to read: rendered Markdown, from the line at the
//! top of the page down. Headings, lists, quotes, code, rules and tables are
//! drawn without their marks, and front matter and code fences are hidden.

use std::collections::HashMap;

use clate_core::inline;
use clate_core::parser::LineRole;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::ui::table::{fit, run_style, spans_width};

/// What goes between a table's columns.
const COLUMN_GAP: &str = " │ ";

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    app.viewport.set(usize::from(area.height));
    let Some(doc) = app.page_doc() else {
        let text = Line::styled("There's no file to read.", app.theme.muted);
        frame.render_widget(Paragraph::new(text), area);
        return;
    };
    let area = Rect {
        x: area.x.saturating_add(1),
        width: area.width.saturating_sub(2),
        ..area
    };
    let width = usize::from(area.width);
    let roles = doc.line_roles();
    let tables = table_widths(&roles, width);
    let top = app.page_top.min(doc.lines.len().saturating_sub(1));
    // Each shown line takes at least one row, so this is all that fits.
    let mut lines: Vec<Line<'static>> = Vec::new();
    for (i, (line, role)) in doc.lines.iter().zip(&roles).enumerate().skip(top) {
        if lines.len() >= usize::from(area.height) {
            break;
        }
        lines.extend(page_lines(app, &line.text, role, width, tables.get(&i)));
    }
    let page = Paragraph::new(lines)
        .style(app.theme.base)
        .wrap(Wrap { trim: false });
    frame.render_widget(page, area);
}

/// The rows one line of the file is drawn as: none for a hidden line.
fn page_lines(
    app: &App,
    text: &str,
    role: &LineRole,
    width: usize,
    columns: Option<&Vec<usize>>,
) -> Vec<Line<'static>> {
    let muted = app.theme.muted;
    let line = match role {
        LineRole::FrontMatter | LineRole::Fence { .. } => return Vec::new(),
        LineRole::Blank => Line::raw(""),
        LineRole::Code => Line::from(vec![
            Span::styled("│ ", muted),
            Span::styled(text.to_string(), app.theme.accent),
        ]),
        LineRole::Rule => Line::styled("─".repeat(width), muted),
        LineRole::Heading { level } => {
            let title = text
                .trim_start()
                .trim_start_matches('#')
                .trim()
                .trim_end_matches('#')
                .trim_end();
            let bold = Style::new().add_modifier(Modifier::BOLD);
            let style = match level {
                1 => app
                    .theme
                    .header
                    .patch(bold)
                    .add_modifier(Modifier::UNDERLINED),
                2 => app.theme.header.patch(bold),
                _ => bold,
            };
            Line::from(formatted(app, title, style))
        }
        LineRole::Item {
            indent,
            bullet,
            checkbox,
            content_start,
        } => {
            let marker = if matches!(bullet.as_str(), "-" | "*" | "+") {
                "•"
            } else {
                bullet.as_str()
            };
            let mut spans = vec![Span::raw(format!("{}{marker} ", " ".repeat(indent.len())))];
            let mut style = Style::new();
            match checkbox {
                Some(true) => {
                    spans.push(Span::styled("☑ ", muted));
                    style = muted;
                }
                Some(false) => spans.push(Span::raw("☐ ")),
                None => {}
            }
            spans.extend(formatted(
                app,
                text.get(*content_start..).unwrap_or(""),
                style,
            ));
            Line::from(spans)
        }
        LineRole::TableRow { cells, header } => {
            let style = if *header {
                Style::new().add_modifier(Modifier::BOLD)
            } else {
                Style::new()
            };
            let mut spans = Vec::new();
            for (n, column) in columns.into_iter().flatten().enumerate() {
                if n > 0 {
                    spans.push(Span::styled(COLUMN_GAP, muted));
                }
                let cell = cells.get(n).map_or("", String::as_str);
                spans.extend(padded(fit(formatted(app, cell, style), *column), *column));
            }
            Line::from(spans)
        }
        LineRole::TableRule => {
            let parts: Vec<String> = columns
                .into_iter()
                .flatten()
                .map(|w| "─".repeat(*w))
                .collect();
            Line::styled(parts.join("─┼─"), muted)
        }
        LineRole::Text => match text.trim_start().strip_prefix('>') {
            Some(quote) => {
                let mut spans = vec![Span::styled("│ ", muted)];
                spans.extend(formatted(app, quote.trim_start(), muted));
                Line::from(spans)
            }
            None => Line::from(formatted(app, text, Style::new())),
        },
    };
    vec![line]
}

/// Text with its inline formatting shown, on top of `base`.
fn formatted(app: &App, text: &str, base: Style) -> Vec<Span<'static>> {
    inline::runs(text)
        .into_iter()
        .map(|run| {
            let style = base.patch(run_style(app, &run));
            Span::styled(run.text, style)
        })
        .collect()
}

/// Spans with spaces after them to make `width`.
fn padded(mut spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    let used = spans_width(&spans);
    if used < width {
        spans.push(Span::raw(" ".repeat(width - used)));
    }
    spans
}

/// For every line of a table, its columns' widths: what fits each column's
/// widest cell, made narrower, widest first, until the table fits `width`.
fn table_widths(roles: &[LineRole], width: usize) -> HashMap<usize, Vec<usize>> {
    let mut out = HashMap::new();
    let mut i = 0;
    while i < roles.len() {
        let in_table = |r: &LineRole| matches!(r, LineRole::TableRow { .. } | LineRole::TableRule);
        if !in_table(&roles[i]) {
            i += 1;
            continue;
        }
        let end = (i..roles.len())
            .find(|&j| !in_table(&roles[j]))
            .unwrap_or(roles.len());
        let mut columns: Vec<usize> = Vec::new();
        for role in &roles[i..end] {
            if let LineRole::TableRow { cells, .. } = role {
                for (n, cell) in cells.iter().enumerate() {
                    let w = inline::plain(cell).width();
                    match columns.get_mut(n) {
                        Some(c) => *c = (*c).max(w),
                        None => columns.push(w),
                    }
                }
            }
        }
        let gaps = COLUMN_GAP.width() * columns.len().saturating_sub(1);
        while columns.iter().sum::<usize>() + gaps > width {
            let Some(widest) = columns.iter_mut().max().filter(|w| **w > 3) else {
                break;
            };
            *widest -= 1;
        }
        for line in i..end {
            out.insert(line, columns.clone());
        }
        i = end;
    }
    out
}
