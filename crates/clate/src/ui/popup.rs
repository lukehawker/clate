//! Pop-ups: the view, sort and column lists, help, and config errors.

use ratatui::Frame;
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::app::{Action, App, Picker, PickerKind, Prompt, Report};
use crate::keymap::KeyMap;
use crate::theme::{Theme, color};
use crate::ui::input::wrap;

/// What pop-ups are drawn with: the theme, and the keys for their hints.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub theme: &'a Theme,
    pub keymap: &'a KeyMap,
}

impl<'a> Look<'a> {
    pub fn of(app: &'a App) -> Look<'a> {
        Look {
            theme: &app.theme,
            keymap: &app.keymap,
        }
    }
}

/// A rectangle of at most `width` by `height`, in the middle of `area`.
pub fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let [row] = Layout::vertical([Constraint::Length(height.min(area.height))])
        .flex(Flex::Center)
        .areas(area);
    let [rect] = Layout::horizontal([Constraint::Length(width.min(area.width))])
        .flex(Flex::Center)
        .areas(row);
    rect
}

pub fn frame_block<'a>(look: Look, title: &'a str, hint: String) -> Block<'a> {
    Block::new()
        .borders(Borders::ALL)
        .border_style(look.theme.border)
        .style(look.theme.base)
        .title(Line::styled(format!(" {title} "), look.theme.header))
        .title_bottom(Line::styled(format!(" {hint} "), look.theme.muted))
}

/// `enter choose · esc close`, with the keys from the config.
fn hint(look: Look, confirm: &str) -> String {
    format!(
        "{} {confirm} · {} close",
        look.keymap.keys_for(&Action::Confirm),
        look.keymap.keys_for(&Action::Cancel)
    )
}

pub fn picker(app: &App, picker: &Picker, frame: &mut Frame, area: Rect) {
    let look = Look::of(app);
    let items = app.picker_items(&picker.kind);
    let label = |name: &str| {
        app.fields
            .get(name)
            .map_or_else(|| name.to_string(), |f| f.label.clone())
    };
    let (title, confirm) = match &picker.kind {
        PickerKind::View => ("Views".to_string(), "choose"),
        PickerKind::Sort => ("Sort by".to_string(), "choose (again to flip)"),
        PickerKind::Columns if app.is_board() => ("Card fields".to_string(), "show or hide"),
        PickerKind::Columns => ("Columns".to_string(), "show or hide"),
        PickerKind::Value { field, .. } => (label(field), "choose"),
        PickerKind::Multi { field, .. } => (label(field), "save"),
        PickerKind::AddField { .. } => ("Add a field".to_string(), "choose"),
        PickerKind::CardField { .. } => ("Edit a field".to_string(), "edit"),
        PickerKind::Section { .. } => ("Move to section".to_string(), "move"),
        PickerKind::File { .. } => ("Move to file".to_string(), "move"),
        PickerKind::Parent { .. } => ("Put inside".to_string(), "move"),
    };
    let title = title.as_str();
    let hint = match &picker.kind {
        PickerKind::Multi { .. } => format!(
            "{} on/off · {}",
            app.keymap.keys_for(&Action::ToggleDone),
            hint(look, confirm)
        ),
        _ => hint(look, confirm),
    };
    let mark_width = items.iter().map(|i| i.mark.width()).max().unwrap_or(0);
    // Labels with details are padded so the details line up.
    let label_width = items
        .iter()
        .filter(|i| i.detail.is_some())
        .map(|i| i.label.width())
        .max()
        .unwrap_or(0);
    let content_width = items
        .iter()
        .map(|i| match &i.detail {
            Some(detail) => mark_width + 1 + label_width + 2 + detail.width(),
            None => mark_width + 1 + i.label.width(),
        })
        .chain([title.width() + 2, hint.width() + 2])
        .max()
        .unwrap_or(0)
        .min(usize::from(area.width).saturating_sub(4));
    let height = u16::try_from(items.len() + 2).unwrap_or(u16::MAX);
    let width = u16::try_from(content_width + 4).unwrap_or(u16::MAX);
    let rect = centered(area, width, height);

    let inner_height = usize::from(rect.height.saturating_sub(2));
    let offset = (picker.selected + 1).saturating_sub(inner_height);
    let lines: Vec<Line> = items
        .iter()
        .enumerate()
        .skip(offset)
        .map(|(i, item)| {
            let value_style = item
                .color
                .map_or_else(Style::new, |c| Style::new().fg(color(c)));
            let mut spans = vec![Span::raw(format!(" {:<mark_width$} ", item.mark))];
            match &item.detail {
                Some(detail) => {
                    spans.push(Span::raw(format!("{:<label_width$}  ", item.label)));
                    let style = if item.color.is_some() {
                        value_style
                    } else {
                        app.theme.muted
                    };
                    spans.push(Span::styled(detail.clone(), style));
                }
                None => spans.push(Span::styled(item.label.clone(), value_style)),
            }
            spans.push(Span::raw(" "));
            let line = Line::from(spans);
            if i == picker.selected {
                line.style(app.theme.selection)
            } else {
                line
            }
        })
        .collect();

    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(lines).block(frame_block(look, title, hint)),
        rect,
    );
}

/// A heading in the help, and the actions under it with what they do.
pub struct HelpSection {
    pub heading: &'static str,
    pub actions: Vec<(Action, &'static str)>,
}

/// A line of the help: an action's keys, what it does and its config name.
struct HelpRow<'a> {
    keys: String,
    what: &'a str,
    name: &'a str,
}

/// The keys that work on this screen, under headings, with what they do
/// and, if there's room, their names in the config. Gives how far it can
/// scroll.
pub fn help(
    look: Look,
    sections: &[HelpSection],
    scroll: usize,
    frame: &mut Frame,
    area: Rect,
) -> usize {
    // An action with no keys can't be used, so it isn't listed.
    let sections: Vec<(&str, Vec<HelpRow>)> = sections
        .iter()
        .map(|section| {
            let rows = section
                .actions
                .iter()
                .filter_map(|(action, what)| {
                    let keys = look.keymap.keys_for(action);
                    let name = look
                        .keymap
                        .entries()
                        .find(|(_, a, _)| *a == action)
                        .map_or("", |(name, _, _)| name);
                    (!keys.is_empty()).then_some(HelpRow { keys, what, name })
                })
                .collect();
            (section.heading, rows)
        })
        .filter(|(_, rows): &(&str, Vec<_>)| !rows.is_empty())
        .collect();
    let widest = |column: fn(&HelpRow) -> usize| {
        sections
            .iter()
            .flat_map(|(_, rows)| rows.iter().map(column))
            .max()
            .unwrap_or(0)
    };
    let keys_width = widest(|row| row.keys.width());
    let what_width = widest(|row| row.what.width());
    let name_width = widest(|row| row.name.width());
    // Three spaces before the keys, two between columns, one at the end and
    // two for the borders.
    let with_names = 3 + keys_width + 2 + what_width + 2 + name_width + 1 + 2;
    let names = with_names <= usize::from(area.width);

    let mut lines: Vec<Line> = Vec::new();
    for (heading, rows) in &sections {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::styled(format!(" {heading}"), look.theme.header));
        for HelpRow { keys, what, name } in rows {
            let pad = keys_width.saturating_sub(keys.width());
            let mut spans = vec![Span::styled(
                format!("   {keys}{}  ", " ".repeat(pad)),
                look.theme.accent,
            )];
            if names {
                let pad = what_width.saturating_sub(what.width());
                spans.push(Span::raw(format!("{what}{}  ", " ".repeat(pad))));
                spans.push(Span::styled(name.to_string(), look.theme.muted));
            } else {
                spans.push(Span::raw(what.to_string()));
            }
            lines.push(Line::from(spans));
        }
    }
    lines.push(Line::default());
    let change = if names {
        "Change keys by these names under `keys:` in clate.yaml."
    } else {
        "Change keys under `keys:` in clate.yaml."
    };
    // Wrapped to fit inside the borders, with a space on each side.
    for line in wrap(change, usize::from(area.width).saturating_sub(4)) {
        lines.push(Line::styled(format!(" {line}"), look.theme.muted));
    }
    let width = lines.iter().map(Line::width).max().unwrap_or(0) + 3;
    let height = lines.len() + 2;
    scrolled(look, "Keys", lines, scroll, width, height, frame, area)
}

/// An error in full, like a config error, laid out to fit. Gives how far it
/// can scroll.
pub fn error(
    look: Look,
    title: &str,
    report: &Report,
    scroll: usize,
    frame: &mut Frame,
    area: Rect,
) -> usize {
    // Laid out to fit inside the borders, with a space on each side.
    let width = usize::from(area.width).saturating_sub(4);
    let text = report.render(width);
    let lines: Vec<Line> = text.lines().map(|l| Line::raw(format!(" {l}"))).collect();
    let width = lines.iter().map(Line::width).max().unwrap_or(0) + 4;
    let height = lines.len() + 2;
    scrolled(look, title, lines, scroll, width, height, frame, area)
}

/// A cell's whole value, wrapped, under its field's name. Gives how far it
/// can scroll.
pub fn value(
    look: Look,
    title: &str,
    text: &str,
    scroll: usize,
    frame: &mut Frame,
    area: Rect,
) -> usize {
    // At most 60 columns wide, or the screen less a margin, with a space on
    // each side inside the borders.
    let width = usize::from(area.width).saturating_sub(4).min(60);
    let lines: Vec<Line> = if text.is_empty() {
        vec![Line::styled(" (empty)", look.theme.muted)]
    } else {
        text.lines()
            .flat_map(|line| wrap(line, width.saturating_sub(2)))
            .map(|line| Line::raw(format!(" {line}")))
            .collect()
    };
    let width = lines.iter().map(Line::width).max().unwrap_or(0) + 3;
    let height = lines.len() + 2;
    scrolled(look, title, lines, scroll, width, height, frame, area)
}

/// Lines in a frame, scrolled. Gives how far they can scroll.
#[allow(clippy::too_many_arguments)]
fn scrolled(
    look: Look,
    title: &str,
    lines: Vec<Line>,
    scroll: usize,
    width: usize,
    height: usize,
    frame: &mut Frame,
    area: Rect,
) -> usize {
    let close = format!("{} close", look.keymap.keys_for(&Action::Cancel));
    let more = format!("↓ more · {close}");
    let width =
        u16::try_from(width.max(title.width() + 4).max(more.width() + 4)).unwrap_or(u16::MAX);
    let rect = centered(area, width, u16::try_from(height).unwrap_or(u16::MAX));
    let visible = usize::from(rect.height.saturating_sub(2));
    let last = lines.len().saturating_sub(visible);
    let scroll = scroll.min(last);
    // Say when there's more below, so it isn't missed.
    let hint = if scroll < last { more } else { close };
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(lines)
            .scroll((u16::try_from(scroll).unwrap_or(0), 0))
            .block(frame_block(look, title, hint)),
        rect,
    );
    last
}

/// A question, with its answers in a list.
pub fn prompt(app: &App, prompt: &Prompt, frame: &mut Frame, area: Rect) {
    let look = Look::of(app);
    let text = app.prompt_text(&prompt.kind);
    let hint = hint(look, "choose");
    // As wide as the longest answer, the title or the hint, and at most 56
    // columns or the screen, so the message wraps.
    let answers_width = text
        .answers
        .iter()
        .map(|a| a.width() + 3)
        .max()
        .unwrap_or(0);
    let content_width = answers_width
        .max(text.title.width() + 2)
        .max(hint.width() + 2)
        .max(text.message.width().min(56))
        .min(usize::from(area.width).saturating_sub(4));
    let mut lines: Vec<Line> = wrap(&text.message, content_width)
        .into_iter()
        .map(|l| Line::raw(format!(" {l}")))
        .collect();
    lines.push(Line::default());
    for (i, answer) in text.answers.iter().enumerate() {
        let selected = i == prompt.selected;
        let line = format!(" {} {answer} ", if selected { "›" } else { " " });
        lines.push(if selected {
            Line::styled(line, app.theme.selection)
        } else {
            Line::raw(line)
        });
    }
    let width = u16::try_from(content_width + 4).unwrap_or(u16::MAX);
    let height = u16::try_from(lines.len() + 2).unwrap_or(u16::MAX);
    let rect = centered(area, width, height);
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(lines).block(frame_block(look, &text.title, hint)),
        rect,
    );
}
