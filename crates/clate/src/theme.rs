//! The config's theme as ratatui styles.

use clate_core::config::{self, ResolvedTheme, ThemeSlot};
use ratatui::style::{Color, Modifier, Style};

/// The styles the UI is drawn with. Everything is drawn on `base`.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// The background and normal text.
    pub base: Style,
    pub muted: Style,
    pub accent: Style,
    pub border: Style,
    pub selection: Style,
    pub header: Style,
    pub error: Style,
    pub warning: Style,
    pub success: Style,
}

impl Theme {
    pub fn new(theme: &ResolvedTheme) -> Theme {
        Theme {
            base: slot(&theme.fg, false).patch(slot(&theme.bg, true)),
            muted: slot(&theme.muted, false),
            accent: slot(&theme.accent, false),
            border: slot(&theme.border, false),
            selection: slot(&theme.selection, true),
            header: slot(&theme.header, false),
            error: slot(&theme.error, false),
            warning: slot(&theme.warning, false),
            success: slot(&theme.success, false),
        }
    }
}

/// A theme slot as a style. A colour on its own is the background if
/// `background` is set, otherwise the text colour.
fn slot(slot: &ThemeSlot, background: bool) -> Style {
    match slot {
        ThemeSlot::Color(c) if background => Style::new().bg(color(*c)),
        ThemeSlot::Color(c) => Style::new().fg(color(*c)),
        ThemeSlot::Style(s) => {
            let mut style = Style::new();
            if let Some(fg) = s.fg {
                style = style.fg(color(fg));
            }
            if let Some(bg) = s.bg {
                style = style.bg(color(bg));
            }
            let modifiers = [
                (s.bold, Modifier::BOLD),
                (s.italic, Modifier::ITALIC),
                (s.underline, Modifier::UNDERLINED),
                (s.dim, Modifier::DIM),
                (s.reversed, Modifier::REVERSED),
            ];
            for (setting, modifier) in modifiers {
                style = match setting {
                    Some(true) => style.add_modifier(modifier),
                    Some(false) => style.remove_modifier(modifier),
                    None => style,
                };
            }
            style
        }
    }
}

/// A config colour as a ratatui colour.
pub fn color(c: config::Color) -> Color {
    match c {
        config::Color::Reset => Color::Reset,
        config::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
        config::Color::Ansi(n) => match n {
            0 => Color::Black,
            1 => Color::Red,
            2 => Color::Green,
            3 => Color::Yellow,
            4 => Color::Blue,
            5 => Color::Magenta,
            6 => Color::Cyan,
            7 => Color::Gray,
            8 => Color::DarkGray,
            9 => Color::LightRed,
            10 => Color::LightGreen,
            11 => Color::LightYellow,
            12 => Color::LightBlue,
            13 => Color::LightMagenta,
            14 => Color::LightCyan,
            15 => Color::White,
            other => Color::Indexed(other),
        },
    }
}
