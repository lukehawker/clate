//! The reading pane, under the table or board: the selected item's text.
//! For an entry, that's its body; for a list item, the lines that continue
//! it and its sub-items.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

use crate::app::App;

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let selected = app
        .selected_index()
        .and_then(|i| Some((i, clate_core::inline::plain(&app.items().get(i)?.title))));
    let (title, body) = match &selected {
        Some((index, title)) => (title.as_str(), app.body_of(*index)),
        None => ("", String::new()),
    };
    let block = Block::new()
        .borders(Borders::TOP)
        .border_style(app.theme.border)
        .title(Line::styled(format!(" {title} "), app.theme.header));
    let text = if selected.is_none() {
        Paragraph::new(Line::styled("No row is selected.", app.theme.muted))
    } else if body.is_empty() {
        Paragraph::new(Line::styled("Nothing more to read here.", app.theme.muted))
    } else {
        Paragraph::new(body).style(app.theme.base)
    };
    frame.render_widget(text.block(block).wrap(Wrap { trim: false }), area);
}
