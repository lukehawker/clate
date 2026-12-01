//! A one-line text input, and the filter bar drawn with it.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::{Action, App, EditBar, FilterBar, InputEdit, Problem};
use crate::theme::Theme;

/// A line of text with a cursor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextInput {
    text: String,
    /// The cursor, as a number of characters from the start.
    cursor: usize,
}

impl TextInput {
    /// An input holding `text`, with the cursor at the end.
    pub fn new(text: &str) -> TextInput {
        TextInput {
            text: text.to_string(),
            cursor: text.chars().count(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn edit(&mut self, edit: InputEdit) {
        let len = self.text.chars().count();
        match edit {
            InputEdit::Char(c) => {
                let at = self.byte_index(self.cursor);
                self.text.insert(at, c);
                self.cursor += 1;
            }
            InputEdit::Backspace => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.remove_at(self.cursor);
                }
            }
            InputEdit::Delete => {
                if self.cursor < len {
                    self.remove_at(self.cursor);
                }
            }
            InputEdit::Left => self.cursor = self.cursor.saturating_sub(1),
            InputEdit::Right => self.cursor = (self.cursor + 1).min(len),
            InputEdit::Home => self.cursor = 0,
            InputEdit::End => self.cursor = len,
        }
    }

    fn byte_index(&self, chars: usize) -> usize {
        self.text
            .char_indices()
            .nth(chars)
            .map_or(self.text.len(), |(i, _)| i)
    }

    fn remove_at(&mut self, chars: usize) {
        let at = self.byte_index(chars);
        if at < self.text.len() {
            self.text.remove(at);
        }
    }

    /// The width on screen of the text before the cursor.
    fn cursor_column(&self) -> usize {
        let before: String = self.text.chars().take(self.cursor).collect();
        before.width()
    }
}

/// Draw the filter bar: `/` and the text being typed, with the cursor, and
/// what's wrong with the text above it.
pub fn render_filter(app: &App, bar: &FilterBar, frame: &mut Frame, area: Rect) {
    let notes = notes(&app.theme, bar.error.as_ref(), None, area.width);
    render_bar(&app.theme, "/ ", &bar.input, &notes, frame, area);
}

/// Draw the edit bar: what's being edited and the text, with what's wrong
/// with the text, or what will be written, above it, and right above the
/// text, the values `complete` can fill in.
pub fn render_edit(app: &App, bar: &EditBar, frame: &mut Frame, area: Rect) {
    let mut notes = notes(
        &app.theme,
        bar.error.as_ref(),
        bar.hint.as_deref(),
        area.width,
    );
    notes.extend(suggestion_line(app, bar, area.width));
    render_bar(
        &app.theme,
        &app.bar_prompt(bar),
        &bar.input,
        &notes,
        frame,
        area,
    );
}

/// How many lines the edit bar needs, notes and suggestions included.
pub fn edit_height(app: &App, bar: &EditBar, width: u16) -> u16 {
    let notes = notes(&app.theme, bar.error.as_ref(), bar.hint.as_deref(), width).len();
    let suggestions = usize::from(!bar.suggestions.is_empty());
    u16::try_from(notes + suggestions + 1).unwrap_or(u16::MAX)
}

/// The suggested values on one line, `Med · Low   tab`, with the one
/// `complete` fills in next in the accent colour, and `…` if they don't all
/// fit. `None` if there are none.
fn suggestion_line(app: &App, bar: &EditBar, width: u16) -> Option<Line<'static>> {
    if bar.suggestions.is_empty() {
        return None;
    }
    let next = bar
        .completing
        .as_ref()
        .map_or(0, |(_, index)| (index + 1) % bar.suggestions.len());
    let key = format!("   {}", app.keymap.keys_for(&Action::Complete));
    let room = usize::from(width).saturating_sub(2 + key.width());
    let mut spans = vec![Span::raw("  ")];
    let mut used = 0;
    for (i, value) in bar.suggestions.iter().enumerate() {
        let gap = if i == 0 { "" } else { " · " };
        if used + gap.width() + value.width() > room {
            spans.push(Span::styled(format!("{gap}…"), app.theme.muted));
            break;
        }
        used += gap.width() + value.width();
        spans.push(Span::styled(gap.to_string(), app.theme.muted));
        let style = if i == next {
            app.theme.accent
        } else {
            app.theme.muted
        };
        spans.push(Span::styled(value.clone(), style));
    }
    spans.push(Span::styled(key, app.theme.muted));
    Some(Line::from(spans))
}

/// Draw an input bar: the notes about the text, then the prompt and the
/// text, with the cursor.
pub fn render_bar(
    theme: &Theme,
    prompt: &str,
    input: &TextInput,
    notes: &[Line<'static>],
    frame: &mut Frame,
    area: Rect,
) {
    let [notes_area, line_area] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(area);
    frame.render_widget(Paragraph::new(notes.to_vec()), notes_area);

    let line = Line::from(vec![
        Span::styled(prompt.to_string(), theme.accent),
        Span::raw(input.text().to_string()),
    ]);
    frame.render_widget(Paragraph::new(line), line_area);

    let column = prompt.width() + input.cursor_column();
    let x = line_area
        .x
        .saturating_add(u16::try_from(column).unwrap_or(u16::MAX))
        .min(line_area.right().saturating_sub(1));
    frame.set_cursor_position(Position::new(x, line_area.y));
}

/// How many lines the filter bar needs, notes included.
pub fn filter_height(app: &App, bar: &FilterBar, width: u16) -> u16 {
    let notes = notes(&app.theme, bar.error.as_ref(), None, width).len();
    u16::try_from(notes + 1).unwrap_or(u16::MAX)
}

/// The lines above an input bar, wrapped to fit: what's wrong with the
/// text and how to fix it, or else a hint.
pub fn notes(
    theme: &Theme,
    problem: Option<&Problem>,
    hint: Option<&str>,
    width: u16,
) -> Vec<Line<'static>> {
    let width = usize::from(width).saturating_sub(2);
    let Some(problem) = problem else {
        return hint.map_or_else(Vec::new, |hint| {
            wrap(hint, width)
                .into_iter()
                .map(|l| Line::styled(format!("  {l}"), theme.muted))
                .collect()
        });
    };
    let mut lines: Vec<Line<'static>> = wrap(&problem.message, width)
        .into_iter()
        .map(|l| Line::styled(format!("  {l}"), theme.error))
        .collect();
    if let Some(help) = &problem.help {
        lines.extend(
            wrap(help, width)
                .into_iter()
                .map(|l| Line::styled(format!("  {l}"), theme.muted)),
        );
    }
    lines
}

/// Split text into lines at most `width` columns wide, between words where
/// possible. Words longer than a line are split.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut used = 0;
        for (n, word) in paragraph.split(' ').enumerate() {
            let w = word.width();
            if n > 0 {
                if used + 1 + w <= width {
                    line.push(' ');
                    used += 1;
                } else {
                    lines.push(std::mem::take(&mut line));
                    used = 0;
                }
            }
            for c in word.chars() {
                let cw = c.width().unwrap_or(0);
                if used + cw > width && used > 0 {
                    lines.push(std::mem::take(&mut line));
                    used = 0;
                }
                line.push(c);
                used += cw;
            }
        }
        lines.push(line);
    }
    lines
}
