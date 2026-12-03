//! Editing items: the edit bar, the lists of values for select, bool and
//! multi fields, and adding, deleting and checking off items.
//!
//! Every edit goes through [`App::apply`], which keeps a snapshot for undo.
//! Saving happens after the action is done (see `files.rs`).

use clate_core::collection::FileDoc;
use clate_core::config::{
    BUILT_IN_FIELDS, FILE_FIELD, FieldConfig, Filter, ItemKind, NewItemCheckbox, NewItemPlace,
    RESERVED_NAMES, SourceFiles, ViewConfig,
};
use clate_core::dates::DateExpr;
use clate_core::discover::Glob;
use clate_core::fields::{Field, Kind, new_id};
use clate_core::parser::is_valid_key;
use clate_core::query::GroupChange;
use clate_core::writer::{Archive, EditError, InsertAt, MoveTo};
use clate_core::{Document, Item, query};

use super::{
    Action, App, EditBar, EditTarget, Mode, Picker, PickerItem, PickerKind, Problem, PromptKind,
};
use crate::ui::input::TextInput;

/// What a line of a select or bool field's list does.
enum ValueChoice {
    Set(String),
    Clear,
    /// Type a value that isn't in the list.
    Other,
}

/// What a line of a multi field's list does.
enum MultiChoice {
    Toggle(String),
    Other,
}

/// What a line of the list of fields to add does.
enum AddChoice {
    Field(String),
    New,
}

impl App {
    // ---- the edit actions -------------------------------------------------

    /// The item the edit actions act on: the selected row's, or card's.
    fn target_item(&mut self) -> Option<usize> {
        let item = self.selected_index();
        if item.is_none() {
            self.info(if self.is_board() {
                "There's no card here."
            } else {
                "There's no item selected."
            });
        }
        item
    }

    /// The `edit` action: edit the selected cell. On a board, choose which
    /// of the card's fields to edit.
    pub(super) fn edit_selected(&mut self) {
        let Some(item) = self.target_item() else {
            return;
        };
        if self.is_board() {
            self.mode = Mode::Picker(Picker {
                kind: PickerKind::CardField { item },
                selected: 0,
            });
            return;
        }
        let columns = self.columns();
        let column = self.state().column.min(columns.len().saturating_sub(1));
        if let Some(field) = columns.get(column) {
            self.open_editor(item, field);
        }
    }

    pub(super) fn toggle_selected(&mut self) {
        if let Some(item) = self.target_item() {
            self.toggle_item(item);
        }
    }

    pub(super) fn start_new_item(&mut self) {
        self.open_bar(EditTarget::NewItem, "");
    }

    pub(super) fn delete_selected(&mut self) {
        let Some(item) = self.target_item() else {
            return;
        };
        let Some(line) = self.items().get(item).map(|i| i.line) else {
            return;
        };
        if self.config().editor.confirm_delete {
            self.ask(PromptKind::Delete { item, line });
        } else {
            self.delete_item(item);
        }
    }

    /// The `add_field` action: choose a field the item doesn't have, or a
    /// new one, then type its value.
    pub(super) fn add_field(&mut self) {
        let Some(item) = self.target_item() else {
            return;
        };
        if self.add_field_choices(item).len() == 1 {
            self.open_bar(EditTarget::NewField { item }, "");
        } else {
            self.mode = Mode::Picker(Picker {
                kind: PickerKind::AddField { item },
                selected: 0,
            });
        }
    }

    /// Start editing a field of an item, with the input that suits its type:
    /// a list for select, bool and multi fields, the edit bar for the rest.
    fn open_editor(&mut self, item: usize, name: &str) {
        let Some(it) = self.items().get(item) else {
            return;
        };
        let Some(field) = self.fields.get(name).cloned() else {
            // A field that's new to the database is text.
            let raw = it.value(name).unwrap_or_default().to_string();
            self.open_bar(field_target(item, name), &raw);
            return;
        };
        match &field.kind {
            Kind::Done => self.toggle_item(item),
            Kind::Section { .. } => {
                // The heading the item is under is marked, and selected.
                let line = it.line;
                let selected = self
                    .headings_of(item)
                    .iter()
                    .rposition(|h| h.line < line)
                    .unwrap_or(0);
                self.mode = Mode::Picker(Picker {
                    kind: PickerKind::Section { item },
                    selected,
                });
            }
            Kind::Select { .. } | Kind::Bool => {
                let current = field.raw(it).map(str::to_string);
                let selected = self
                    .value_choices(&field)
                    .iter()
                    .position(|choice| match (choice, &current) {
                        (ValueChoice::Set(v), Some(current)) => v.eq_ignore_ascii_case(current),
                        (ValueChoice::Clear, None) => true,
                        _ => false,
                    })
                    .unwrap_or(0);
                self.mode = Mode::Picker(Picker {
                    kind: PickerKind::Value {
                        item,
                        field: name.to_string(),
                    },
                    selected,
                });
            }
            Kind::Multi { .. } => {
                let chosen = multi_values(&field, it);
                self.open_multi(item, name.to_string(), chosen, 0);
            }
            Kind::Title => {
                let title = it.title.clone();
                self.open_bar(field_target(item, name), &title);
            }
            Kind::File => {
                // Its own file is marked, and selected.
                let selected = self.docs.place(item).map_or(0, |(file, _)| file);
                self.mode = Mode::Picker(Picker {
                    kind: PickerKind::File { item },
                    selected,
                });
            }
            Kind::Parent => {
                // Its own parent is marked, and selected.
                let parent = it.entry.as_ref().and_then(|e| e.parent.clone());
                let selected = self
                    .parent_choices(item)
                    .iter()
                    .position(|c| {
                        c.and_then(|p| self.items().get(p)).map(|p| p.title.clone()) == parent
                    })
                    .unwrap_or(0);
                self.mode = Mode::Picker(Picker {
                    kind: PickerKind::Parent { item },
                    selected,
                });
            }
            _ => {
                let raw = field.raw(it).unwrap_or_default().to_string();
                self.open_bar(field_target(item, name), &raw);
            }
        }
    }

    // ---- making edits -----------------------------------------------------

    /// Make an edit called `what` to file `file`'s document, which returns
    /// the line of the item to select after. If it works, it can be undone.
    /// Returns whether that item is one of the rows.
    fn apply_in(
        &mut self,
        what: String,
        file: usize,
        edit: impl FnOnce(&mut Document) -> Result<Option<usize>, EditError>,
    ) -> Result<bool, Problem> {
        let before = self.snapshot(what, &[file]);
        let line = self
            .docs
            .edit(file, edit)
            .ok_or_else(|| Problem::new("the file isn't there any more", None))?
            .map_err(|e| Problem::of(&e))?;
        self.undo.push(before);
        self.redo.clear();
        Ok(self.changed(line.map(|line| (file, line))))
    }

    /// Make an edit to an item, in its file. The edit is given the item's
    /// index in that file's document.
    fn apply(
        &mut self,
        what: String,
        item: usize,
        edit: impl FnOnce(&mut Document, usize) -> Result<Option<usize>, EditError>,
    ) -> Result<bool, Problem> {
        let Some((file, index)) = self.docs.place(item) else {
            return Err(Problem::new("the item isn't there any more", None));
        };
        self.apply_in(what, file, |d| edit(d, index))
    }

    /// Whether any item in the database has this value, in any field: for
    /// new IDs, which mustn't be.
    fn value_used(&self, value: &str) -> bool {
        self.items()
            .iter()
            .any(|i| i.attrs.iter().any(|a| a.value == value))
    }

    /// The headings of the file an item is in.
    /// The headings of the file an item is in. For an entry, only the
    /// sections: the headings above the entry level.
    fn headings_of(&self, item: usize) -> Vec<clate_core::Heading> {
        let is_entry = self.items().get(item).is_some_and(|i| i.entry.is_some());
        let mut headings = self
            .docs
            .place(item)
            .and_then(|(file, _)| self.docs.files().get(file))
            .map(|f| f.doc.headings())
            .unwrap_or_default();
        if is_entry {
            headings.retain(|h| h.level < self.db.entry_level);
        }
        headings
    }

    /// The file to add an item to under a heading: `preferred` if there is
    /// one, or the first file with that heading, or the first file.
    fn file_with_heading(&self, heading: &str, preferred: Option<usize>) -> usize {
        preferred
            .or_else(|| {
                self.docs
                    .files()
                    .iter()
                    .position(|f| f.doc.headings().iter().any(|h| h.text == heading))
            })
            .unwrap_or(0)
    }

    /// Write text typed or chosen for a field. Empty text removes the
    /// attribute.
    fn write_value(&mut self, item: usize, name: &str, text: &str) -> Result<(), Problem> {
        self.write_value_as(item, name, text, None)
    }

    /// Like [`App::write_value`], with what to call the edit when it's
    /// undone, instead of saying which field was set.
    fn write_value_as(
        &mut self,
        item: usize,
        name: &str,
        text: &str,
        what: Option<String>,
    ) -> Result<(), Problem> {
        let Some(it) = self.items().get(item) else {
            return Err(Problem::new("the item isn't there any more", None));
        };
        let (line, title) = (it.line, it.title.clone());
        let current = it.value(name).map(str::to_string);
        let has: Vec<String> = it
            .attrs
            .iter()
            .filter(|a| !a.value.is_empty())
            .map(|a| a.key.clone())
            .collect();
        let field = self.fields.get(name).cloned();
        let mut message = None;
        let label = field
            .as_ref()
            .map_or_else(|| name.to_string(), |f| f.label.clone());

        let visible = if field.as_ref().is_some_and(|f| f.kind == Kind::Title) {
            let new = text.trim().to_string();
            if new == title {
                return Ok(());
            }
            self.apply(format!("rename “{title}”"), item, |d, i| {
                d.set_title(i, &new).map(|()| Some(line))
            })?
        } else {
            let value = match &field {
                Some(f) => f
                    .to_write(text, self.today)
                    .map_err(|e| Problem::new(e.message, e.help))?,
                None => text.trim().to_string(),
            };
            if value.is_empty() {
                if current.is_none() {
                    return Ok(());
                }
                let what = what.unwrap_or_else(|| format!("remove {label} from “{title}”"));
                self.apply(what, item, |d, i| {
                    d.remove_attr(i, name).map(|()| Some(line))
                })?
            } else {
                if current.as_deref() == Some(value.as_str()) {
                    return Ok(());
                }
                // Giving an item a type adds the type's fields with a
                // default, that it doesn't have yet.
                let mut attrs = vec![(name.to_string(), value.clone())];
                if name == self.config().type_field {
                    let have = |field: &str| has.iter().any(|h| h == field);
                    let taken = |id: &str| self.value_used(id);
                    let added =
                        query::type_defaults(self.config(), &value, have, taken, self.today);
                    if !added.is_empty() {
                        let list: Vec<String> =
                            added.iter().map(|(k, v)| format!("{k} {v}")).collect();
                        message = Some(format!("“{title}” is a {value} now: {}.", list.join(", ")));
                    }
                    attrs.extend(added);
                }
                let what = what.unwrap_or_else(|| format!("set {label} of “{title}”"));
                self.apply(what, item, |d, i| {
                    d.set_attrs(i, &attrs).map(|()| Some(line))
                })?
            }
        };
        if !visible {
            self.note_hidden(&title);
        } else if let Some(message) = message {
            self.info(&message);
        }
        Ok(())
    }

    /// Tick or untick an item, set the fields the database's `when_done` or
    /// `when_undone` asks for, and move it into or out of its `archive`, as
    /// one edit.
    fn toggle_item(&mut self, item: usize) {
        let Some(it) = self.items().get(item) else {
            return;
        };
        if it.entry.is_some() {
            self.toggle_entry(item);
            return;
        }
        let (title, done) = (it.title.clone(), !it.is_done());
        let (setting, values) = if done {
            ("when_done", &self.db.when_done)
        } else {
            ("when_undone", &self.db.when_undone)
        };
        let attrs = match query::values_to_write(&self.fields, &self.db, values, self.today) {
            Ok(attrs) => attrs,
            Err(problem) => {
                self.error(&format!(
                    "`{setting}.{}` in the config: {}",
                    problem.field, problem.message
                ));
                return;
            }
        };
        // The fields that change, for the message: ones set, and ones
        // removed that the item had.
        let changes: Vec<String> = attrs
            .iter()
            .filter_map(|(key, value)| match (value.is_empty(), it.value(key)) {
                (false, _) => Some(format!("{key} {value}")),
                (true, Some(_)) => Some(format!("no {key}")),
                (true, None) => None,
            })
            .collect();
        let changes = if changes.is_empty() {
            String::new()
        } else {
            format!(": {}", changes.join(", "))
        };
        let what = format!("mark “{title}” {}", if done { "done" } else { "not done" });
        let state = if done { "is done" } else { "isn't done" };
        let heading = self.db.archive.clone();
        let section = self.db.source.section.clone();
        // If it moved into or out of the archive: the section it's in now.
        let mut moved: Option<Option<String>> = None;
        let (row, column) = (self.state().selected, self.state().column);
        let result = self.apply(what, item, |d, i| {
            let archive = heading.as_deref().map(|heading| Archive {
                heading,
                section: section.as_deref(),
            });
            let was = archive.as_ref().is_some_and(|a| d.is_archived(i, a));
            let index = d.set_done(i, done, &attrs, archive.as_ref())?;
            let Some((n, it)) = index.and_then(|n| d.items.get(n).map(|it| (n, it))) else {
                return Ok(None);
            };
            if archive.as_ref().is_some_and(|a| d.is_archived(n, a) != was) {
                moved = Some(it.section.clone());
            }
            Ok(Some(it.line))
        });
        match (result, moved) {
            (Ok(_), Some(now)) => {
                // Its row moved, so the selection stays where it was, on
                // the row after it, unless it followed a card to another
                // column of a board.
                if self.state().column == column {
                    self.select_row(row);
                }
                let heading = heading.unwrap_or_default();
                let to = match (done, now) {
                    (true, _) => format!("moved to {heading}"),
                    (false, Some(section)) => format!("moved back to {section}"),
                    (false, None) => format!("moved out of {heading}"),
                };
                self.info(&format!("“{title}” {state}, and {to}{changes}."));
            }
            // Said every time, since the `done` column may not be shown.
            (Ok(true), None) => self.info(&format!("“{title}” {state}{changes}.")),
            (Ok(false), None) => self.note_hidden(&title),
            (Err(problem), _) => self.error(&problem.message),
        }
    }

    /// "Tick" an entry, which has no checkbox: write `when_done`, or
    /// `when_undone` if it already has the values `when_done` writes (apart
    /// from dates, like `completed: today`, which change from day to day).
    fn toggle_entry(&mut self, item: usize) {
        let Some(it) = self.items().get(item) else {
            return;
        };
        let title = it.title.clone();
        if self.db.when_done.is_empty() {
            let keys = self.keymap.keys_for(&Action::EditConfig);
            self.info(&format!(
                "“{title}” is an entry, so it has no checkbox: set the database's `when_done` to choose what ticking it writes ({keys} opens the config)."
            ));
            return;
        }
        let written = |values| query::values_to_write(&self.fields, &self.db, values, self.today);
        let done_values = match written(&self.db.when_done) {
            Ok(values) => values,
            Err(problem) => {
                self.error(&format!(
                    "`when_done.{}` in the config: {}",
                    problem.field, problem.message
                ));
                return;
            }
        };
        let fixed: Vec<&(String, String)> = done_values
            .iter()
            .filter(|(key, _)| {
                self.db.when_done.get(key).is_some_and(|raw| {
                    !raw.trim().is_empty() && raw.trim().parse::<DateExpr>().is_err()
                })
            })
            .collect();
        let is_done = !fixed.is_empty()
            && fixed
                .iter()
                .all(|(k, v)| it.value(k).is_some_and(|x| x.eq_ignore_ascii_case(v)));
        let (attrs, state) = if is_done {
            match written(&self.db.when_undone) {
                Ok(values) => (values, "isn't done"),
                Err(problem) => {
                    self.error(&format!(
                        "`when_undone.{}` in the config: {}",
                        problem.field, problem.message
                    ));
                    return;
                }
            }
        } else {
            (done_values, "is done")
        };
        if attrs.is_empty() {
            self.info(&format!(
                "“{title}” is done already: set `when_undone` to choose what unticking it writes."
            ));
            return;
        }
        let changes: Vec<String> = attrs
            .iter()
            .filter_map(|(key, value)| match (value.is_empty(), it.value(key)) {
                (false, _) => Some(format!("{key} {value}")),
                (true, Some(_)) => Some(format!("no {key}")),
                (true, None) => None,
            })
            .collect();
        let line = it.line;
        let what = format!(
            "mark “{title}” {}",
            if is_done { "not done" } else { "done" }
        );
        match self.apply(what, item, |d, i| {
            d.set_attrs(i, &attrs).map(|()| Some(line))
        }) {
            Ok(true) => self.info(&format!("“{title}” {state}: {}.", changes.join(", "))),
            Ok(false) => self.note_hidden(&title),
            Err(problem) => self.error(&capitalise(&problem.message)),
        }
    }

    pub(super) fn delete_item(&mut self, item: usize) {
        let Some(title) = self.items().get(item).map(|i| i.title.clone()) else {
            return;
        };
        match self.apply(format!("delete “{title}”"), item, |d, i| {
            d.delete_item(i).map(|()| None)
        }) {
            Ok(_) => {
                let keys = self.keymap.keys_for(&Action::Undo);
                let undo = if keys.is_empty() {
                    String::new()
                } else {
                    format!(" Press {keys} to undo.")
                };
                self.info(&format!("Deleted “{title}”.{undo}"));
            }
            Err(problem) => self.error(&problem.message),
        }
    }

    /// Add an item below the selected one, with the fields' defaults and the
    /// values the view's filters ask for, so it shows up in the view.
    fn add_item(&mut self, title: &str) -> Result<(), Problem> {
        if title.is_empty() {
            let cancel = self.keymap.keys_for(&Action::Cancel);
            return Err(Problem::new(
                "type a title for the new item",
                Some(format!("{cancel} cancels")),
            ));
        }
        if self.docs.files().is_empty() {
            return Err(Problem::new(
                "there's no file to add it to",
                Some("no files match the database's glob yet".to_string()),
            ));
        }
        // On a board, the item goes in the selected column, below its
        // selected card, or below the board's last card if it has none.
        let group = self.board_group();
        // On a board grouped by file, the column's file.
        let column_file = match &group {
            Some((field, Some(name))) if self.is_multi_file() && field == FILE_FIELD => {
                self.docs.files().iter().position(|f| &f.name == name)
            }
            _ => None,
        };
        let reference = self
            .selected_index()
            .or_else(|| group.as_ref().and_then(|_| self.rows.last().copied()))
            .filter(|&r| {
                column_file.is_none_or(|file| self.docs.place(r).map(|p| p.0) == Some(file))
            });
        let (file, at) = match (reference, &self.db.source.section, &group) {
            (_, _, Some((field, Some(heading))))
                if field == "section" && self.selected_index().is_none() =>
            {
                let file = self.file_with_heading(heading, column_file);
                (file, InsertAt::EndOfSection(heading.clone()))
            }
            (Some(index), _, _) => match self.docs.place(index) {
                Some((file, local)) => (file, InsertAt::After(local)),
                None => (0, InsertAt::End),
            },
            (None, Some(section), _) => (
                self.file_with_heading(section, column_file),
                match self.db.new_items.without_selection {
                    NewItemPlace::Top => InsertAt::StartOfSection(section.clone()),
                    NewItemPlace::Bottom => InsertAt::EndOfSection(section.clone()),
                },
            ),
            (None, None, _) => (
                column_file.unwrap_or(0),
                match self.db.new_items.without_selection {
                    NewItemPlace::Top => InsertAt::Start,
                    NewItemPlace::Bottom => InsertAt::End,
                },
            ),
        };
        let checkbox = match self.db.new_items.checkbox {
            NewItemCheckbox::Always => Some(false),
            NewItemCheckbox::Never => None,
            // A checkbox if the item it goes after has one.
            NewItemCheckbox::LikeAbove => reference
                .and_then(|i| self.items().get(i))
                .and_then(|i| i.checkbox)
                .map(|_| false),
        };
        let view_filter = self.current_view().and_then(ViewConfig::filter).cloned();
        let bar_filter = self.state().filter.as_ref().map(|f| f.filter.clone());
        let filters: Vec<&Filter> = view_filter.iter().chain(bar_filter.iter()).collect();
        let mut new = query::new_item(&self.fields, &filters, title, checkbox, self.today);
        if let Some((name, value)) = &group {
            self.put_in_group(&mut new, name, value.as_deref());
        }
        // An entry is a heading with at least one field under it, so a new
        // one without any gets an empty one: the first column that's an
        // attribute, or the type field.
        if self.db.items == ItemKind::Entries && new.attrs.is_empty() {
            let columns = self.columns();
            let name = columns
                .iter()
                .find(|c| self.fields.get(c).is_some_and(Field::is_attribute))
                .cloned()
                .unwrap_or_else(|| self.config().type_field.clone());
            new.attrs.push((name, String::new()));
        }
        // A new ID for each of the database's own ID fields.
        for (name, field) in &self.db.fields {
            if matches!(field, FieldConfig::Id(_)) && !new.attrs.iter().any(|(k, _)| k == name) {
                new.attrs
                    .push((name.clone(), new_id(|id| self.value_used(id))));
            }
        }
        let position = |name: &str| self.fields.iter().position(|f| f.name == name);
        new.attrs
            .sort_by_key(|(name, _)| position(name).unwrap_or(usize::MAX));
        // A new item of a type gets the type's defaults.
        let type_field = &self.config().type_field;
        if let Some((_, item_type)) = new.attrs.iter().find(|(k, _)| k == type_field) {
            let have = |field: &str| new.attrs.iter().any(|(k, _)| k == field);
            let taken = |id: &str| self.value_used(id);
            let added = query::type_defaults(self.config(), item_type, have, taken, self.today);
            new.attrs.extend(added);
        }

        let mut added = None;
        let heading = self.db.archive.clone();
        let section = self.db.source.section.clone();
        let visible = self.apply_in(format!("add “{title}”"), file, |d| {
            // Not in the archive, at the end of the file.
            let at = match heading.as_deref() {
                Some(heading) => d.outside_archive(
                    at,
                    &Archive {
                        heading,
                        section: section.as_deref(),
                    },
                ),
                None => at,
            };
            let index = d.add_item(at, &new)?;
            added = index.and_then(|i| d.items.get(i)).map(|i| i.line);
            Ok(added)
        })?;
        match added {
            None => self.info(&format!(
                "Added “{title}”, but it isn't a row: see `syntax.rows` in the config."
            )),
            Some(_) if !visible => self.note_hidden(title),
            // With nothing to put it next to, say which file it went in.
            Some(_) if reference.is_none() && self.is_multi_file() => {
                let name = self.docs.files().get(file).map(|f| f.name.clone());
                self.info(&format!("Added “{title}” to {}.", name.unwrap_or_default()));
            }
            Some(_) => {}
        }
        Ok(())
    }

    fn note_hidden(&mut self, title: &str) {
        self.info(&format!(
            "“{title}” doesn't match the filter now, so it's hidden."
        ));
    }

    // ---- the edit bar -----------------------------------------------------

    pub(super) fn open_bar(&mut self, target: EditTarget, text: &str) {
        self.mode = Mode::Edit(EditBar {
            target,
            input: TextInput::new(text),
            error: None,
            hint: None,
            suggestions: Vec::new(),
            completing: None,
        });
        self.check_bar();
    }

    /// What the edit bar starts with: `status: `.
    pub fn bar_prompt(&self, bar: &EditBar) -> String {
        let label = |name: &str| {
            self.fields
                .get(name)
                .map_or_else(|| name.to_string(), |f| f.label.clone())
        };
        match &bar.target {
            EditTarget::Field { field, .. } => format!("{}: ", label(field)),
            EditTarget::NewItem => "New item: ".to_string(),
            EditTarget::NewField { .. } => "New field: ".to_string(),
            EditTarget::NewSection { .. } => "New section: ".to_string(),
            EditTarget::NewFile { .. } => "New file: ".to_string(),
            EditTarget::NewView => "New view: ".to_string(),
            EditTarget::MultiOther { field, .. } => format!("{}, another value: ", label(field)),
        }
    }

    pub(super) fn update_edit(&mut self, action: Action) {
        match action {
            Action::Input(edit) => {
                if let Mode::Edit(bar) = &mut self.mode {
                    bar.input.edit(edit);
                    bar.completing = None;
                }
                self.check_bar();
            }
            Action::Complete => self.complete_bar(),
            Action::Confirm => self.commit_bar(),
            Action::Cancel | Action::Quit => self.cancel_bar(),
            _ => {}
        }
    }

    fn cancel_bar(&mut self) {
        let Mode::Edit(bar) = &self.mode else {
            return;
        };
        match bar.target.clone() {
            EditTarget::MultiOther {
                item,
                field,
                chosen,
            } => self.open_multi(item, field, chosen, usize::MAX),
            _ => self.mode = Mode::Normal,
        }
    }

    /// Check the text as it's typed: say what's wrong with it, or what will
    /// be written if that's different.
    fn check_bar(&mut self) {
        let Mode::Edit(bar) = &self.mode else {
            return;
        };
        let text = bar.input.text();
        let (error, hint) = match &bar.target {
            EditTarget::Field { item, field } => self.check_value(*item, field, text),
            EditTarget::NewItem => (None, None),
            EditTarget::NewField { .. } => {
                (check_field_name(text, self.is_multi_file()).err(), None)
            }
            EditTarget::NewSection { .. } => (None, None),
            EditTarget::NewFile { .. } => self.check_new_file(text),
            EditTarget::NewView => self.check_view_name(text),
            EditTarget::MultiOther { field, .. } => (self.check_other(field, text).err(), None),
        };
        // Suggested from the text as typed, so `complete` goes through the
        // same ones however many times it's pressed.
        let suggestions = match &bar.target {
            EditTarget::Field { field, .. } => {
                let typed = bar.completing.as_ref().map_or(text, |(typed, _)| typed);
                self.suggestions(field, typed)
            }
            _ => Vec::new(),
        };
        if let Mode::Edit(bar) = &mut self.mode {
            bar.error = error;
            bar.hint = hint;
            bar.suggestions = suggestions;
        }
    }

    /// The `complete` action: fill in the first suggestion, or after that,
    /// the next one, and round again.
    fn complete_bar(&mut self) {
        let Mode::Edit(bar) = &mut self.mode else {
            return;
        };
        if bar.suggestions.is_empty() {
            return;
        }
        let (typed, index) = match &bar.completing {
            Some((typed, index)) => (typed.clone(), (index + 1) % bar.suggestions.len()),
            None => (bar.input.text().to_string(), 0),
        };
        let Some(value) = bar.suggestions.get(index) else {
            return;
        };
        bar.input = TextInput::new(value);
        bar.completing = Some((typed, index));
        self.check_bar();
    }

    /// The values already used for a text field, to suggest in the edit bar:
    /// once each whatever their case, the most used first, and ones that
    /// start with `typed` before ones that only contain it, leaving out
    /// `typed` itself. Nothing for a field whose values don't repeat, like
    /// notes, so the bar only suggests where picking one is likely.
    fn suggestions(&self, name: &str, typed: &str) -> Vec<String> {
        let Some(field) = self.fields.get(name) else {
            return Vec::new();
        };
        if field.kind != Kind::Text {
            return Vec::new();
        }
        // Each value, as first written, and how often it's used.
        let mut used: Vec<(String, usize)> = Vec::new();
        let mut total = 0;
        for item in self.items() {
            let Some(value) = field.raw(item) else {
                continue;
            };
            total += 1;
            match used.iter_mut().find(|(v, _)| v.eq_ignore_ascii_case(value)) {
                Some((_, count)) => *count += 1,
                None => used.push((value.to_string(), 1)),
            }
        }
        if used.len() == total {
            return Vec::new();
        }
        // Stable, so equally used values keep the order they're first used in.
        used.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let typed = typed.trim().to_lowercase();
        let values = used.into_iter().map(|(value, _)| value);
        if typed.is_empty() {
            return values.collect();
        }
        let (starts, contains): (Vec<String>, Vec<String>) = values
            .filter(|v| {
                let v = v.to_lowercase();
                v != typed && v.contains(&typed)
            })
            .partition(|v| v.to_lowercase().starts_with(&typed));
        starts.into_iter().chain(contains).collect()
    }

    fn check_value(
        &self,
        item: usize,
        name: &str,
        text: &str,
    ) -> (Option<Problem>, Option<String>) {
        let Some(field) = self.fields.get(name) else {
            return (None, None);
        };
        if text.trim().is_empty() {
            let has_value = field.is_attribute()
                && self
                    .items()
                    .get(item)
                    .is_some_and(|i| i.value(name).is_some());
            return (
                None,
                has_value.then(|| format!("Empty removes {}.", field.label)),
            );
        }
        match field.to_write(text, self.today) {
            Ok(value) if value != text.trim() => (None, Some(format!("→ {value}"))),
            Ok(_) => (None, None),
            Err(e) => (Some(Problem::new(e.message, e.help)), None),
        }
    }

    /// A value typed for a multi field can't contain its separator.
    fn check_other(&self, name: &str, text: &str) -> Result<(), Problem> {
        match self.fields.get(name).map(|f| &f.kind) {
            Some(Kind::Multi { separator, .. }) if text.contains(separator.as_str()) => {
                Err(Problem::new(
                    format!("a value can't contain `{separator}`"),
                    Some(format!("`{separator}` separates the values of {name}")),
                ))
            }
            _ => Ok(()),
        }
    }

    fn commit_bar(&mut self) {
        let Mode::Edit(bar) = &self.mode else {
            return;
        };
        if bar.error.is_some() {
            return;
        }
        let target = bar.target.clone();
        let text = bar.input.text().trim().to_string();
        let result = match target {
            EditTarget::Field { item, field } => self.write_value(item, &field, &text),
            EditTarget::NewItem => self.add_item(&text),
            EditTarget::NewSection { item } => {
                if text.is_empty() {
                    Err(Problem::new("type a name for the new section", None))
                } else {
                    self.move_to_section(item, MoveTo::NewHeading(text.clone()), &text)
                }
            }
            EditTarget::NewFile { item } => self.move_to_new_file(item, &text),
            // It shows the new view, or a config error, itself.
            EditTarget::NewView => match self.save_view(&text) {
                Ok(()) => return,
                Err(problem) => Err(problem),
            },
            EditTarget::NewField { item } => {
                if text.is_empty() {
                    Err(Problem::new("type a name for the new field", None))
                } else {
                    self.mode = Mode::Normal;
                    self.open_editor(item, &text);
                    return;
                }
            }
            EditTarget::MultiOther {
                item,
                field,
                mut chosen,
            } => {
                if !text.is_empty() && !chosen.iter().any(|c| c.eq_ignore_ascii_case(&text)) {
                    chosen.push(text.clone());
                }
                let selected = self
                    .fields
                    .get(&field)
                    .map(|f| self.multi_choices(f, &chosen))
                    .and_then(|choices| {
                        choices.iter().position(
                            |c| matches!(c, MultiChoice::Toggle(v) if v.eq_ignore_ascii_case(&text)),
                        )
                    })
                    .unwrap_or(usize::MAX);
                self.open_multi(item, field, chosen, selected);
                return;
            }
        };
        match result {
            Ok(()) => self.mode = Mode::Normal,
            Err(problem) => {
                if let Mode::Edit(bar) = &mut self.mode {
                    bar.error = Some(problem);
                }
            }
        }
    }

    // ---- lists of values --------------------------------------------------

    /// The lines of a select or bool field's list: its options, values in
    /// the file that aren't options (if it isn't strict), no value, and
    /// typing another value (if it isn't strict).
    fn value_choices(&self, field: &Field) -> Vec<ValueChoice> {
        let mut values: Vec<String> = match &field.kind {
            Kind::Bool => vec!["true".to_string(), "false".to_string()],
            _ => field.options().iter().map(|o| o.value.clone()).collect(),
        };
        let open = matches!(field.kind, Kind::Select { strict: false, .. });
        if open {
            for value in self.values_in_file(field) {
                if !values.iter().any(|v| v.eq_ignore_ascii_case(&value)) {
                    values.push(value);
                }
            }
        }
        let mut choices: Vec<ValueChoice> = values.into_iter().map(ValueChoice::Set).collect();
        choices.push(ValueChoice::Clear);
        if open {
            choices.push(ValueChoice::Other);
        }
        choices
    }

    /// The values a field has in the file, in the order they first appear.
    fn values_in_file(&self, field: &Field) -> Vec<String> {
        let mut values: Vec<String> = Vec::new();
        for item in self.items() {
            let found = match &field.kind {
                Kind::Multi { .. } => multi_values(field, item),
                _ => field.raw(item).map(str::to_string).into_iter().collect(),
            };
            for value in found {
                if !values.iter().any(|v| v.eq_ignore_ascii_case(&value)) {
                    values.push(value);
                }
            }
        }
        values
    }

    pub(super) fn value_items(&self, item: usize, name: &str) -> Vec<PickerItem> {
        let Some(field) = self.fields.get(name) else {
            return Vec::new();
        };
        let current = self.items().get(item).and_then(|i| field.raw(i));
        let mark = |on: bool| if on { "•" } else { " " }.to_string();
        self.value_choices(field)
            .into_iter()
            .map(|choice| match choice {
                ValueChoice::Set(value) => PickerItem {
                    mark: mark(current.is_some_and(|c| c.eq_ignore_ascii_case(&value))),
                    color: field.option(&value).and_then(|o| o.color),
                    label: value,
                    detail: None,
                },
                ValueChoice::Clear => PickerItem {
                    mark: mark(current.is_none()),
                    label: "(none)".to_string(),
                    detail: None,
                    color: None,
                },
                ValueChoice::Other => PickerItem {
                    mark: mark(false),
                    label: "Other…".to_string(),
                    detail: None,
                    color: None,
                },
            })
            .collect()
    }

    pub(super) fn choose_value(&mut self, item: usize, name: &str, selected: usize) {
        let Some(field) = self.fields.get(name).cloned() else {
            self.mode = Mode::Normal;
            return;
        };
        let value = match self.value_choices(&field).into_iter().nth(selected) {
            Some(ValueChoice::Set(value)) => value,
            Some(ValueChoice::Clear) => String::new(),
            Some(ValueChoice::Other) => {
                let raw = self
                    .items()
                    .get(item)
                    .and_then(|i| field.raw(i))
                    .unwrap_or_default()
                    .to_string();
                self.open_bar(field_target(item, name), &raw);
                return;
            }
            None => {
                self.mode = Mode::Normal;
                return;
            }
        };
        self.mode = Mode::Normal;
        if let Err(problem) = self.write_value(item, name, &value) {
            self.error(&problem.message);
        }
    }

    /// The lines of a multi field's list: its options, the item's other
    /// values, values in the file that aren't options (if it isn't strict),
    /// and typing another value (if it isn't strict).
    fn multi_choices(&self, field: &Field, chosen: &[String]) -> Vec<MultiChoice> {
        let strict = matches!(field.kind, Kind::Multi { strict: true, .. });
        let mut values: Vec<String> = field.options().iter().map(|o| o.value.clone()).collect();
        let mut extra = chosen.to_vec();
        if !strict {
            extra.extend(self.values_in_file(field));
        }
        for value in extra {
            if !values.iter().any(|v| v.eq_ignore_ascii_case(&value)) {
                values.push(value);
            }
        }
        let mut choices: Vec<MultiChoice> = values.into_iter().map(MultiChoice::Toggle).collect();
        if !strict {
            choices.push(MultiChoice::Other);
        }
        choices
    }

    pub(super) fn multi_items(&self, name: &str, chosen: &[String]) -> Vec<PickerItem> {
        let Some(field) = self.fields.get(name) else {
            return Vec::new();
        };
        self.multi_choices(field, chosen)
            .into_iter()
            .map(|choice| match choice {
                MultiChoice::Toggle(value) => {
                    let on = chosen.iter().any(|c| c.eq_ignore_ascii_case(&value));
                    PickerItem {
                        mark: if on { "[x]" } else { "[ ]" }.to_string(),
                        color: field.option(&value).and_then(|o| o.color),
                        label: value,
                        detail: None,
                    }
                }
                MultiChoice::Other => PickerItem {
                    mark: String::new(),
                    label: "Other…".to_string(),
                    detail: None,
                    color: None,
                },
            })
            .collect()
    }

    fn open_multi(&mut self, item: usize, field: String, chosen: Vec<String>, selected: usize) {
        let count = self
            .fields
            .get(&field)
            .map_or(0, |f| self.multi_choices(f, &chosen).len());
        self.mode = Mode::Picker(Picker {
            kind: PickerKind::Multi {
                item,
                field,
                chosen,
            },
            selected: selected.min(count.saturating_sub(1)),
        });
    }

    /// The toggle key turns the selected value on or off; confirming saves
    /// the values that are on.
    pub(super) fn choose_multi(
        &mut self,
        item: usize,
        name: String,
        mut chosen: Vec<String>,
        selected: usize,
        toggle: bool,
    ) {
        let Some(field) = self.fields.get(&name).cloned() else {
            self.mode = Mode::Normal;
            return;
        };
        match self
            .multi_choices(&field, &chosen)
            .into_iter()
            .nth(selected)
        {
            Some(MultiChoice::Other) => self.open_bar(
                EditTarget::MultiOther {
                    item,
                    field: name,
                    chosen,
                },
                "",
            ),
            Some(MultiChoice::Toggle(value)) if toggle => {
                match chosen.iter().position(|c| c.eq_ignore_ascii_case(&value)) {
                    Some(pos) => {
                        chosen.remove(pos);
                    }
                    None => chosen.push(value),
                }
                self.open_multi(item, name, chosen, selected);
            }
            _ => {
                // In the options' order, then the others as they were chosen.
                let order = |v: &String| {
                    field
                        .options()
                        .iter()
                        .position(|o| o.value.eq_ignore_ascii_case(v))
                        .unwrap_or(usize::MAX)
                };
                chosen.sort_by_key(order);
                let text = field.join(&chosen);
                self.mode = Mode::Normal;
                if let Err(problem) = self.write_value(item, &name, &text) {
                    self.error(&problem.message);
                }
            }
        }
    }

    // ---- adding a field ---------------------------------------------------

    /// The fields the item doesn't have yet, then a new field.
    fn add_field_choices(&self, item: usize) -> Vec<AddChoice> {
        let it = self.items().get(item);
        let mut choices: Vec<AddChoice> = self
            .fields
            .iter()
            .filter(|f| f.is_attribute() && it.is_some_and(|i| i.attr(&f.name).is_none()))
            .map(|f| AddChoice::Field(f.name.clone()))
            .collect();
        choices.push(AddChoice::New);
        choices
    }

    pub(super) fn add_field_items(&self, item: usize) -> Vec<PickerItem> {
        self.add_field_choices(item)
            .into_iter()
            .map(|choice| PickerItem {
                mark: String::new(),
                label: match choice {
                    AddChoice::Field(name) => {
                        self.fields.get(&name).map_or(name, |f| f.label.clone())
                    }
                    AddChoice::New => "New field…".to_string(),
                },
                detail: None,
                color: None,
            })
            .collect()
    }

    // ---- boards -----------------------------------------------------------

    /// On a board, its `group_by` field and the selected column's value
    /// (`None` for the column of cards without one).
    fn board_group(&self) -> Option<(String, Option<String>)> {
        let Some(ViewConfig::Board(board)) = self.current_view() else {
            return None;
        };
        let value = self
            .groups
            .get(self.state().column)
            .and_then(|g| g.value.clone());
        Some((board.group_by.clone(), value))
    }

    /// Give a new item the value of the board column it's added in.
    fn put_in_group(&self, new: &mut clate_core::writer::NewItem, name: &str, value: Option<&str>) {
        let field = self.fields.get(name);
        match (field.map(|f| &f.kind), value) {
            (Some(Kind::Done), Some(value)) => new.checkbox = Some(value == "true"),
            (Some(Kind::Title | Kind::Section { .. } | Kind::File | Kind::Done), _) => {}
            (_, None) => new.attrs.retain(|(k, _)| k != name),
            (_, Some(value)) => match new.attrs.iter_mut().find(|(k, _)| k == name) {
                Some(attr) => attr.1 = value.to_string(),
                None => new.attrs.push((name.to_string(), value.to_string())),
            },
        }
    }

    /// The fields of a card, for the list `edit` opens on a board.
    fn card_field_choices(&self) -> Vec<&Field> {
        self.fields.iter().collect()
    }

    pub(super) fn card_field_items(&self, item: usize) -> Vec<PickerItem> {
        let it = self.items().get(item);
        self.card_field_choices()
            .into_iter()
            .map(|field| {
                let value = it.and_then(|i| match field.kind {
                    Kind::Done => Some(if i.is_done() { "[x]" } else { "[ ]" }.to_string()),
                    _ => field.display(i),
                });
                let color = it
                    .and_then(|i| field.raw(i))
                    .and_then(|raw| field.option(raw))
                    .and_then(|o| o.color);
                PickerItem {
                    mark: String::new(),
                    label: field.label.clone(),
                    detail: Some(value.unwrap_or_default()),
                    color,
                }
            })
            .collect()
    }

    pub(super) fn choose_card_field(&mut self, item: usize, selected: usize) {
        let name = self
            .card_field_choices()
            .get(selected)
            .map(|f| f.name.clone());
        self.mode = Mode::Normal;
        if let Some(name) = name {
            self.open_editor(item, &name);
        }
    }

    /// Move the selected card to the next column on the left (`-1`) or right
    /// (`1`), by changing the board's `group_by` field. Columns that are
    /// hidden because they're empty count, so a card can be moved into one.
    pub(super) fn move_card(&mut self, delta: isize) {
        let Some(ViewConfig::Board(board)) = self.current_view() else {
            self.info("Only cards on a board can be moved.");
            return;
        };
        let group_by = board.group_by.clone();
        let Some(item) = self.target_item() else {
            return;
        };
        let all = query::group_rows(self.items(), &self.fields, &self.rows, &group_by, false);
        let Some(from) = all.iter().position(|g| g.rows.contains(&item)) else {
            return;
        };
        let Some(to) = from.checked_add_signed(delta).filter(|&to| to < all.len()) else {
            return;
        };
        let target = all[to].value.clone();
        let Some(it) = self.items().get(item) else {
            return;
        };
        // On a board grouped by file, the card moves to the file.
        if self
            .fields
            .get(&group_by)
            .is_some_and(|f| f.kind == Kind::File)
        {
            let file = target
                .as_ref()
                .and_then(|name| self.docs.files().iter().position(|f| &f.name == name));
            let result = match file {
                Some(file) => self.move_to_file(item, file),
                None => Err(Problem::new("every card is in a file", None)),
            };
            if let Err(problem) = result {
                self.error(&capitalise(&problem.message));
            }
            return;
        }
        // On a board grouped by section, the card moves to the heading.
        if self
            .fields
            .get(&group_by)
            .is_some_and(|f| matches!(f.kind, Kind::Section { .. }))
        {
            let heading = target
                .as_ref()
                .and_then(|text| self.headings_of(item).into_iter().find(|h| &h.text == text));
            let result = match (heading, &target) {
                (Some(heading), _) => {
                    self.move_to_section(item, MoveTo::Heading(heading.line), &heading.text)
                }
                // Another file has the heading, and this one doesn't yet.
                (None, Some(text)) => {
                    self.move_to_section(item, MoveTo::NewHeading(text.clone()), text)
                }
                (None, None) => Err(Problem::new(
                    "cards can't be moved out of every section",
                    Some("items without a section are above the file's first heading".to_string()),
                )),
            };
            if let Err(problem) = result {
                self.error(&capitalise(&problem.message));
            }
            return;
        }
        let change = match self.fields.get(&group_by) {
            Some(field) => query::group_change(field, it, target.as_deref()),
            // A field no card has yet: only the column without a value.
            None => Ok(GroupChange::Remove),
        };
        let is_done = it.is_done();
        let what = format!(
            "move “{}” to {}",
            it.title,
            target.as_deref().unwrap_or("(none)")
        );
        let result = match change {
            Ok(GroupChange::Done(done)) => {
                if done != is_done {
                    self.toggle_item(item);
                }
                Ok(())
            }
            Ok(GroupChange::Set(value)) => self.write_value_as(item, &group_by, &value, Some(what)),
            Ok(GroupChange::Remove) => self.write_value_as(item, &group_by, "", Some(what)),
            Err(e) => Err(Problem::new(e.message, e.help)),
        };
        if let Err(problem) = result {
            let text = match &problem.help {
                Some(help) => format!("{}: {help}", capitalise(&problem.message)),
                None => capitalise(&problem.message),
            };
            self.error(&text);
        }
    }

    // ---- moving to another section ---------------------------------------

    /// The file's headings, indented by level, with the one the item is
    /// under marked, then a new section.
    pub(super) fn section_items(&self, item: usize) -> Vec<PickerItem> {
        let headings = self.headings_of(item);
        let line = self.items().get(item).map_or(0, |i| i.line);
        let own = headings.iter().rposition(|h| h.line < line);
        let top = headings.iter().map(|h| h.level).min().unwrap_or(1);
        headings
            .iter()
            .enumerate()
            .map(|(i, h)| PickerItem {
                mark: if Some(i) == own { "•" } else { " " }.to_string(),
                label: format!("{}{}", "  ".repeat(h.level - top), h.text),
                detail: None,
                color: None,
            })
            .chain(std::iter::once(PickerItem {
                mark: " ".to_string(),
                label: "New section…".to_string(),
                detail: None,
                color: None,
            }))
            .collect()
    }

    pub(super) fn choose_section(&mut self, item: usize, selected: usize) {
        let headings = self.headings_of(item);
        match headings.get(selected) {
            Some(heading) => {
                self.mode = Mode::Normal;
                let (line, text) = (heading.line, heading.text.clone());
                if let Err(problem) = self.move_to_section(item, MoveTo::Heading(line), &text) {
                    self.error(&capitalise(&problem.message));
                }
            }
            None => self.open_bar(EditTarget::NewSection { item }, ""),
        }
    }

    /// Move an item under another heading, called `name` in messages.
    fn move_to_section(&mut self, item: usize, to: MoveTo, name: &str) -> Result<(), Problem> {
        let Some(title) = self.items().get(item).map(|i| i.title.clone()) else {
            return Err(Problem::new("the item isn't there any more", None));
        };
        let mut moved = None;
        let visible = self.apply(format!("move “{title}” to {name}"), item, |d, i| {
            let index = d.move_item(i, to)?;
            moved = index.and_then(|i| d.items.get(i)).map(|i| i.line);
            Ok(moved)
        })?;
        match moved {
            // A database that's one section of the file doesn't have the
            // others.
            Some(_) if !visible && self.db.source.section.is_some() => self.info(&format!(
                "Moved “{title}” to {name}, which isn't part of this database, so it's hidden."
            )),
            Some(_) if !visible => self.note_hidden(&title),
            None => self.info(&format!(
                "Moved “{title}”, but it isn't a row there: see `syntax.rows` in the config."
            )),
            Some(_) => {}
        }
        Ok(())
    }

    // ---- putting an entry inside another ------------------------------------

    /// What an entry can go inside: no entry, then the entries in its file,
    /// apart from itself and its own children.
    fn parent_choices(&self, item: usize) -> Vec<Option<usize>> {
        let Some((file, _)) = self.docs.place(item) else {
            return vec![None];
        };
        let Some(it) = self.items().get(item) else {
            return vec![None];
        };
        let (start, end) = (it.line, it.end_line);
        let mut choices = vec![None];
        choices.extend(
            (0..self.items().len())
                .filter(|&i| self.docs.place(i).map(|p| p.0) == Some(file))
                .filter(|&i| {
                    self.items()
                        .get(i)
                        .is_some_and(|c| c.entry.is_some() && (c.line < start || c.line >= end))
                })
                .map(Some),
        );
        choices
    }

    /// The entries an entry can go inside, indented by depth, with the one
    /// it's in marked.
    pub(super) fn parent_items(&self, item: usize) -> Vec<PickerItem> {
        let parent = self
            .items()
            .get(item)
            .and_then(|i| i.entry.as_ref())
            .and_then(|e| e.parent.clone());
        self.parent_choices(item)
            .into_iter()
            .map(|choice| {
                let entry = choice.and_then(|c| self.items().get(c));
                let label = entry.map_or_else(
                    || "(none)".to_string(),
                    |e| format!("{}{}", "  ".repeat(e.depth), e.title),
                );
                let own = entry.map(|e| e.title.clone()) == parent;
                PickerItem {
                    mark: if own { "•" } else { " " }.to_string(),
                    label,
                    detail: None,
                    color: None,
                }
            })
            .collect()
    }

    pub(super) fn choose_parent(&mut self, item: usize, selected: usize) {
        let Some(choice) = self.parent_choices(item).get(selected).copied() else {
            return;
        };
        self.mode = Mode::Normal;
        let Some(title) = self.items().get(item).map(|i| i.title.clone()) else {
            return;
        };
        let parent =
            choice.and_then(|p| Some((self.docs.place(p)?.1, self.items().get(p)?.title.clone())));
        let what = match &parent {
            Some((_, name)) => format!("put “{title}” inside “{name}”"),
            None => format!("take “{title}” out of its parent"),
        };
        let local = parent.as_ref().map(|(index, _)| *index);
        let result = self.apply(what, item, |d, i| {
            let index = d.set_parent(i, local)?;
            Ok(index.and_then(|n| d.items.get(n)).map(|it| it.line))
        });
        match result {
            Ok(true) => match &parent {
                Some((_, name)) => self.info(&format!("“{title}” is inside “{name}” now.")),
                None => self.info(&format!("“{title}” isn't inside another entry now.")),
            },
            Ok(false) => self.note_hidden(&title),
            Err(problem) => self.error(&capitalise(&problem.message)),
        }
    }

    // ---- moving to another file --------------------------------------------

    /// A glob source's files, with the one the item is in marked, then a new
    /// file.
    pub(super) fn file_items(&self, item: usize) -> Vec<PickerItem> {
        let own = self.docs.place(item).map(|(file, _)| file);
        self.docs
            .files()
            .iter()
            .enumerate()
            .map(|(i, f)| PickerItem {
                mark: if Some(i) == own { "•" } else { " " }.to_string(),
                label: f.name.clone(),
                detail: None,
                color: None,
            })
            .chain(std::iter::once(PickerItem {
                mark: " ".to_string(),
                label: "New file…".to_string(),
                detail: None,
                color: None,
            }))
            .collect()
    }

    pub(super) fn choose_file(&mut self, item: usize, selected: usize) {
        if selected < self.docs.files().len() {
            self.mode = Mode::Normal;
            if let Err(problem) = self.move_to_file(item, selected) {
                self.error(&capitalise(&problem.message));
            }
        } else {
            self.open_bar(EditTarget::NewFile { item }, "");
        }
    }

    /// Move an item, with its sub-items and the text that continues it, to
    /// another file of the source, as one edit to undo. In a database that's
    /// one section of each file, it goes under that section's heading
    /// (added if the file hasn't got one). Otherwise it goes under a heading
    /// like its own if the file has one, or below the file's last item.
    pub(super) fn move_to_file(&mut self, item: usize, target: usize) -> Result<(), Problem> {
        let gone = || Problem::new("the item isn't there any more", None);
        let (file, index) = self.docs.place(item).ok_or_else(gone)?;
        if file == target {
            return Ok(());
        }
        let it = self.items().get(item).ok_or_else(gone)?;
        let title = it.title.clone();
        let into = self
            .docs
            .files()
            .get(target)
            .ok_or_else(|| Problem::new("the file isn't there any more", None))?;
        let name = into.name.clone();
        let headings = into.doc.headings();
        let to = match (&self.db.source.section, &it.section) {
            (Some(section), _) => match headings.iter().find(|h| &h.text == section) {
                Some(h) => MoveTo::Heading(h.line),
                None => MoveTo::NewHeading(section.clone()),
            },
            (None, Some(own)) => headings
                .iter()
                .find(|h| &h.text == own)
                .map_or(MoveTo::End, |h| MoveTo::Heading(h.line)),
            (None, None) => MoveTo::End,
        };

        let before = self.snapshot(format!("move “{title}” to {name}"), &[file, target]);
        let moved = self
            .docs
            .edit_two(file, target, |from, into| {
                from.move_item_into(index, into, to)
            })
            .ok_or_else(|| Problem::new("the file isn't there any more", None))?
            .map_err(|e| Problem::of(&e))?;
        self.undo.push(before);
        self.redo.clear();
        let line = moved.and_then(|i| {
            let doc = &self.docs.files().get(target)?.doc;
            doc.items.get(i).map(|it| it.line)
        });
        let visible = self.changed(line.map(|line| (target, line)));
        match line {
            Some(_) if visible => self.info(&format!("Moved “{title}” to {name}.")),
            Some(_) => self.note_hidden(&title),
            None => self.info(&format!(
                "Moved “{title}” to {name}, but it isn't a row there: see `syntax.rows` in the config."
            )),
        }
        Ok(())
    }

    /// The path and name of a new file of a glob source, from what's typed:
    /// relative to the source's folder, with the first of `home.extensions`
    /// added if it has no extension. It has to be a file the glob matches
    /// that isn't there yet.
    fn new_file_path(&self, text: &str) -> Result<(std::path::PathBuf, String), Problem> {
        let SourceFiles::Glob {
            folder, pattern, ..
        } = &self.db.source.files
        else {
            return Err(Problem::new(
                "only a database with a glob has several files",
                None,
            ));
        };
        let text = text.trim();
        if text.is_empty() {
            return Err(Problem::new("type a name for the new file", None));
        }
        let typed = std::path::Path::new(text);
        let inside = typed
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
        if !inside {
            return Err(Problem::new(
                "the file has to be in the database's folder",
                Some(format!("names are relative to it, like `{pattern}`")),
            ));
        }
        let mut name = text.replace('\\', "/");
        if typed.extension().is_none()
            && let Some(ext) = self.config().home.extensions.first()
        {
            name = format!("{name}.{}", ext.trim_start_matches('.'));
        }
        let path = std::path::Path::new(&name);
        if !Glob::new(pattern).is_ok_and(|g| g.matches(path)) {
            return Err(Problem::new(
                format!("`{name}` isn't a file the database's glob matches"),
                Some(format!("its glob is `{pattern}`")),
            ));
        }
        if !self.db.source.files.glob().is_some_and(|g| g.matches(path)) {
            return Err(Problem::new(
                format!("`{name}` is left out of the database by its `exclude`"),
                None,
            ));
        }
        let path = folder.join(&name);
        if path.exists() || self.docs.position(&path).is_some() {
            return Err(Problem::new(
                format!("{name} is there already"),
                Some("choose it from the list, if it's one of the database's files".to_string()),
            ));
        }
        Ok((path, name))
    }

    /// Check a new file's name as it's typed: what's wrong with it, or the
    /// name it will have if that's different.
    fn check_new_file(&self, text: &str) -> (Option<Problem>, Option<String>) {
        if text.trim().is_empty() {
            return (None, None);
        }
        match self.new_file_path(text) {
            Ok((_, name)) if name != text.trim() => (None, Some(format!("→ {name}"))),
            Ok(_) => (None, None),
            Err(problem) => (Some(problem), None),
        }
    }

    /// Move an item to a new file. The file is made when it's saved, along
    /// with its folders.
    fn move_to_new_file(&mut self, item: usize, text: &str) -> Result<(), Problem> {
        let (path, name) = self.new_file_path(text)?;
        let syntax = self.syntax();
        let target = self
            .docs
            .add(FileDoc::new(path, name, String::new(), &syntax));
        self.watch_changed = true;
        let result = self.move_to_file(item, target);
        if result.is_err() {
            // Nothing was moved, so there's no new file after all.
            self.docs.remove(target);
            self.changed(None);
        }
        result
    }

    pub(super) fn choose_field_to_add(&mut self, item: usize, selected: usize) {
        match self.add_field_choices(item).into_iter().nth(selected) {
            Some(AddChoice::Field(name)) => {
                self.mode = Mode::Normal;
                self.open_editor(item, &name);
            }
            Some(AddChoice::New) => self.open_bar(EditTarget::NewField { item }, ""),
            None => self.mode = Mode::Normal,
        }
    }
}

fn field_target(item: usize, field: &str) -> EditTarget {
    EditTarget::Field {
        item,
        field: field.to_string(),
    }
}

/// A multi field's values in an item, as written, whether or not they're
/// options.
fn multi_values(field: &Field, item: &Item) -> Vec<String> {
    let Kind::Multi { separator, .. } = &field.kind else {
        return Vec::new();
    };
    field.raw(item).map_or_else(Vec::new, |raw| {
        raw.split(separator.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .collect()
    })
}

/// Whether a name can be a new field's name.
/// Check the name typed for a new field. A glob source has a `file` field
/// too.
fn check_field_name(text: &str, multi_file: bool) -> Result<(), Problem> {
    let name = text.trim();
    if name.is_empty() {
        Ok(())
    } else if BUILT_IN_FIELDS.contains(&name) || (multi_file && name == FILE_FIELD) {
        let built_in = if multi_file {
            "`title`, `done`, `section` and `file` are columns already"
        } else {
            "`title`, `done` and `section` are columns already"
        };
        Err(Problem::new(
            format!("`{name}` is a built-in field"),
            Some(built_in.to_string()),
        ))
    } else if RESERVED_NAMES.contains(&name) {
        Err(Problem::new(
            format!("`{name}` can't be a field name"),
            Some("`any`, `all` and `none` combine conditions in filters".to_string()),
        ))
    } else if !is_valid_key(name) {
        Err(Problem::new(
            format!("`{name}` can't be a field name"),
            Some(
                "names start with a letter and contain only letters, digits, `_` and `-`"
                    .to_string(),
            ),
        ))
    } else {
        Ok(())
    }
}

/// The text with its first letter in upper case, for a message.
pub(super) fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
