//! Turning key presses into [`Action`]s, using the keys from the config.

use clate_core::config::{KeyCode, KeyList, KeySpec, Keys};
use ratatui::crossterm::event::{KeyCode as TermKey, KeyEvent, KeyEventKind, KeyModifiers};

use crate::app::{Action, InputEdit};

/// Every action that can have keys, with its name in the config.
pub fn bindings(keys: &Keys) -> Vec<(&'static str, Action, &KeyList)> {
    vec![
        ("move_up", Action::MoveUp, &keys.move_up),
        ("move_down", Action::MoveDown, &keys.move_down),
        ("move_left", Action::MoveLeft, &keys.move_left),
        ("move_right", Action::MoveRight, &keys.move_right),
        ("first_row", Action::FirstRow, &keys.first_row),
        ("last_row", Action::LastRow, &keys.last_row),
        ("page_up", Action::PageUp, &keys.page_up),
        ("page_down", Action::PageDown, &keys.page_down),
        ("edit", Action::Edit, &keys.edit),
        ("toggle_done", Action::ToggleDone, &keys.toggle_done),
        ("new_item", Action::NewItem, &keys.new_item),
        ("delete_item", Action::DeleteItem, &keys.delete_item),
        ("add_field", Action::AddField, &keys.add_field),
        ("sort", Action::Sort, &keys.sort),
        ("filter", Action::Filter, &keys.filter),
        ("columns", Action::Columns, &keys.columns),
        ("expand", Action::Expand, &keys.expand),
        ("toggle_pane", Action::TogglePane, &keys.toggle_pane),
        ("show_all_items", Action::ShowAllItems, &keys.show_all_items),
        ("toggle_page", Action::TogglePage, &keys.toggle_page),
        ("move_card_left", Action::MoveCardLeft, &keys.move_card_left),
        (
            "move_card_right",
            Action::MoveCardRight,
            &keys.move_card_right,
        ),
        ("back", Action::Back, &keys.back),
        ("open_file", Action::OpenFile, &keys.open_file),
        ("edit_config", Action::EditConfig, &keys.edit_config),
        ("new_database", Action::NewDatabase, &keys.new_database),
        ("next_view", Action::NextView, &keys.next_view),
        ("prev_view", Action::PrevView, &keys.prev_view),
        ("pick_view", Action::PickView, &keys.pick_view),
        ("save_view", Action::SaveView, &keys.save_view),
        ("undo", Action::Undo, &keys.undo),
        ("redo", Action::Redo, &keys.redo),
        ("save", Action::Save, &keys.save),
        ("confirm", Action::Confirm, &keys.confirm),
        ("cancel", Action::Cancel, &keys.cancel),
        ("complete", Action::Complete, &keys.complete),
        ("help", Action::Help, &keys.help),
        ("quit", Action::Quit, &keys.quit),
    ]
}

/// The keys of every action, in the order they're listed in the config.
#[derive(Clone, Debug)]
pub struct KeyMap {
    entries: Vec<(&'static str, Action, KeyList)>,
}

impl KeyMap {
    pub fn new(keys: &Keys) -> KeyMap {
        KeyMap {
            entries: bindings(keys)
                .into_iter()
                .map(|(name, action, list)| (name, action, list.clone()))
                .collect(),
        }
    }

    /// The action for a key, if it has one. If several actions share a key,
    /// the first one in the config's order wins.
    pub fn action(&self, key: &KeyEvent) -> Option<Action> {
        if key.kind == KeyEventKind::Release {
            return None;
        }
        self.entries
            .iter()
            .find(|(_, _, list)| list.0.iter().any(|spec| matches(spec, key)))
            .map(|(_, action, _)| action.clone())
    }

    /// The action for a key, out of `allowed` only. Keys can be shared by
    /// actions used in different places, like `enter` for `edit` in the
    /// table and `confirm` in a pop-up.
    pub fn action_among(&self, key: &KeyEvent, allowed: &[Action]) -> Option<Action> {
        if key.kind == KeyEventKind::Release {
            return None;
        }
        self.entries
            .iter()
            .filter(|(_, action, _)| allowed.contains(action))
            .find(|(_, _, list)| list.0.iter().any(|spec| matches(spec, key)))
            .map(|(_, action, _)| action.clone())
    }

    /// The action for a key while typing in a text input. Characters are
    /// typed, the usual editing keys edit, and only `confirm`, `cancel` and
    /// `quit` keys that aren't plain characters do anything else.
    pub fn text_action(&self, key: &KeyEvent) -> Option<Action> {
        if key.kind == KeyEventKind::Release {
            return None;
        }
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        if let (TermKey::Char(c), true) = (key.code, plain) {
            return Some(Action::Input(InputEdit::Char(c)));
        }
        let allowed = [
            Action::Confirm,
            Action::Cancel,
            Action::Complete,
            Action::Quit,
        ];
        if let Some(action) = self.action_among(key, &allowed) {
            return Some(action);
        }
        let edit = match key.code {
            TermKey::Backspace => InputEdit::Backspace,
            TermKey::Delete => InputEdit::Delete,
            TermKey::Left => InputEdit::Left,
            TermKey::Right => InputEdit::Right,
            TermKey::Home => InputEdit::Home,
            TermKey::End => InputEdit::End,
            _ => return None,
        };
        Some(Action::Input(edit))
    }

    /// The keys for an action, as written in the config: `q, ctrl+c`.
    pub fn keys_for(&self, action: &Action) -> String {
        self.entries
            .iter()
            .find(|(_, a, _)| a == action)
            .map(|(_, _, list)| list.to_string())
            .unwrap_or_default()
    }

    /// The first key for an action, for short hints: `esc`.
    pub fn key_for(&self, action: &Action) -> String {
        self.entries
            .iter()
            .find(|(_, a, _)| a == action)
            .and_then(|(_, _, list)| list.0.first())
            .map(ToString::to_string)
            .unwrap_or_default()
    }

    /// Every action's config name and keys, in order.
    pub fn entries(&self) -> impl Iterator<Item = (&'static str, &Action, &KeyList)> {
        self.entries.iter().map(|(n, a, l)| (*n, a, l))
    }
}

/// Whether a key press matches a key from the config.
///
/// Terminals report Shift with letters as an uppercase letter, and Shift+Tab
/// as its own key, so: `G` and `shift+g` both match an uppercase G, `g`
/// doesn't, and `shift+tab` matches Shift+Tab however it's reported. For
/// other characters, like `?`, Shift is ignored, because it's needed to type
/// them on some keyboards and not others.
pub fn matches(spec: &KeySpec, key: &KeyEvent) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    if spec.ctrl != ctrl || spec.alt != alt {
        return false;
    }
    match (spec.code, key.code) {
        (KeyCode::Char(want), TermKey::Char(got)) => {
            if want.is_alphabetic() {
                let want_upper = spec.shift || want.is_uppercase();
                let got_upper = got.is_uppercase() || shift;
                want.to_lowercase().eq(got.to_lowercase()) && want_upper == got_upper
            } else {
                want == got
            }
        }
        (KeyCode::Tab, TermKey::BackTab) => spec.shift,
        (KeyCode::Tab, TermKey::Tab) => spec.shift == shift,
        (code, got) => same_key(code, got) && spec.shift == shift,
    }
}

fn same_key(code: KeyCode, key: TermKey) -> bool {
    matches!(
        (code, key),
        (KeyCode::Enter, TermKey::Enter)
            | (KeyCode::Esc, TermKey::Esc)
            | (KeyCode::Backspace, TermKey::Backspace)
            | (KeyCode::Delete, TermKey::Delete)
            | (KeyCode::Insert, TermKey::Insert)
            | (KeyCode::Home, TermKey::Home)
            | (KeyCode::End, TermKey::End)
            | (KeyCode::PageUp, TermKey::PageUp)
            | (KeyCode::PageDown, TermKey::PageDown)
            | (KeyCode::Up, TermKey::Up)
            | (KeyCode::Down, TermKey::Down)
            | (KeyCode::Left, TermKey::Left)
            | (KeyCode::Right, TermKey::Right)
    ) || matches!((code, key), (KeyCode::F(a), TermKey::F(b)) if a == b)
}
