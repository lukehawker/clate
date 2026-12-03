//! A file shown as a page, to read: headings, lists and formatting without
//! the Markdown marks, from the line at the top of the page down.

use clate_core::inline;
use clate_core::parser::LineRole;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::app::App;
use crate::ui::table::run_style;

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    app.viewport.set(usize::from(area.height));
    let Some(doc) = app.page_doc() else {
        let text = Line::styled("There's no file to read.", app.theme.muted);
        frame.render_widget(Paragraph::new(text), area);
        return;
    };
    let roles = doc.line_roles();
    let top = app.page_top.min(doc.lines.len().saturating_sub(1));
    // Each line takes at least one row, so this is all that can show.
    let lines: Vec<Line<'static>> = doc
        .lines
        .iter()
        .zip(&roles)
        .skip(top)
        .take(usize::from(area.height))
        .map(|(line, role)| page_line(app, &line.text, role))
        .collect();
    let area = Rect {
        x: area.x.saturating_add(1),
        width: area.width.saturating_sub(2),
        ..area
    };
    let page = Paragraph::new(lines)
        .style(app.theme.base)
        .wrap(Wrap { trim: false });
    frame.render_widget(page, area);
}

/// One line of the file, as it reads.
fn page_line(app: &App, text: &str, role: &LineRole) -> Line<'static> {
    match role {
        LineRole::Blank => Line::raw(""),
        LineRole::Code => Line::styled(text.to_string(), app.theme.accent),
        LineRole::Heading { level } => {
            let title = text
                .trim_start()
                .trim_start_matches('#')
                .trim()
                .trim_end_matches('#')
                .trim_end();
            let mut style = Style::new().add_modifier(Modifier::BOLD);
            if *level <= 2 {
                style = style.patch(app.theme.header);
            }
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
            match checkbox {
                Some(true) => spans.push(Span::styled("[x] ", app.theme.muted)),
                Some(false) => spans.push(Span::styled("[ ] ", app.theme.muted)),
                None => {}
            }
            let content = text.get(*content_start..).unwrap_or("");
            spans.extend(formatted(app, content, Style::new()));
            Line::from(spans)
        }
        LineRole::Text => match text.trim_start().strip_prefix('>') {
            Some(quote) => {
                let mut spans = vec![Span::styled("│ ", app.theme.muted)];
                spans.extend(formatted(app, quote.trim_start(), app.theme.muted));
                Line::from(spans)
            }
            None => Line::from(formatted(app, text, Style::new())),
        },
    }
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
