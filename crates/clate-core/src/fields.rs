//! A database's fields, each with a type: the built-in ones (`title`, `done`,
//! `section`, and `file` for a glob source), the ones in the config, and any
//! other attributes found in the file, whose type is guessed from their
//! values.

use jiff::civil::Date;

use crate::config::{
    BUILT_IN_FIELDS, Config, Database, FILE_FIELD, FieldConfig, ItemKind, PARENT_FIELD,
    SelectOption, TypeConfig, allowed,
};
use crate::dates::{DATE_HELP, DateExpr, parse_date};
use crate::model::Item;

/// A field's type, with its settings.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The built-in title: the text before the first attribute.
    Title,
    /// The built-in checkbox.
    Done,
    /// The built-in section: the nearest heading above the item. Sorts in the
    /// order the headings appear in the file.
    Section {
        order: Vec<String>,
    },
    /// The built-in file, for a glob source: the path of the file the item
    /// is in, from the source's folder.
    File,
    /// The built-in parent, for a database of entries: the title of the
    /// entry an entry is inside.
    Parent,
    Text,
    Number {
        decimals: Option<u8>,
    },
    Date {
        format: String,
    },
    Bool,
    Select {
        options: Vec<SelectOption>,
        strict: bool,
    },
    Multi {
        options: Vec<SelectOption>,
        strict: bool,
        separator: String,
    },
    /// A short ID. `repeated` are the IDs that more than one item has,
    /// sorted, which are shown as mistakes.
    Id {
        repeated: Vec<String>,
    },
}

/// The characters IDs are made of: lowercase letters and digits, without
/// ones that look alike (`0` and `o`, `1`, `i` and `l`).
const ID_CHARS: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";

/// How many characters an ID has.
const ID_LENGTH: usize = 6;

/// A new ID, like `t7k2m9`, that isn't `taken`. After a thousand taken
/// ones in a row it gives up and returns the last, which then shows as a
/// mistake, rather than trying for ever.
pub fn new_id(taken: impl Fn(&str) -> bool) -> String {
    let mut rng = fastrand::Rng::new();
    let mut id = String::new();
    for _ in 0..1000 {
        id = (0..ID_LENGTH)
            .map(|_| char::from(ID_CHARS[rng.usize(..ID_CHARS.len())]))
            .collect();
        if !taken(&id) {
            break;
        }
    }
    id
}

/// A field's value in an item.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    Date(Date),
    Bool(bool),
    Multi(Vec<String>),
    /// A value that doesn't fit the field's type, as written.
    Invalid(String),
}

/// A field, with everything needed to read and show its values.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    /// The column header.
    pub label: String,
    pub kind: Kind,
    pub width: Option<u16>,
    pub hidden: bool,
    /// The value given to new items.
    pub default: Option<String>,
    /// Whether the field is built in or in the config, rather than only found
    /// in the file.
    pub declared: bool,
}

/// Why text typed for a field can't be its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputError {
    pub message: String,
    pub help: Option<String>,
}

impl InputError {
    fn new(message: String, help: Option<String>) -> InputError {
        InputError { message, help }
    }
}

impl std::fmt::Display for InputError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for InputError {}

/// All the fields of a database, in order: `title`, `done`, the fields in the
/// config, other attributes in the order they first appear, then `section`,
/// and for a glob source, `file`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fields {
    list: Vec<Field>,
}

impl Fields {
    /// The fields of `db`, with types guessed from `items` where the config
    /// doesn't give one.
    pub fn resolve(config: &Config, db: &Database, items: &[Item]) -> Fields {
        let glob = db.source.is_glob();
        let entries = db.items == ItemKind::Entries;
        let built_in = |name: &str| {
            BUILT_IN_FIELDS.contains(&name)
                || (glob && name == FILE_FIELD)
                || (entries && name == PARENT_FIELD)
        };
        let type_field = config.type_field.as_str();
        // The types the items have, in the order of `types`.
        let used: Vec<&TypeConfig> = config
            .types
            .iter()
            .filter(|(name, _)| {
                items.iter().any(|i| {
                    i.value(type_field)
                        .is_some_and(|v| v.trim().eq_ignore_ascii_case(name))
                })
            })
            .map(|(_, t)| t)
            .collect();
        // A field's settings: the database's own, or the first type's.
        let settings = |name: &str| {
            db.fields
                .get(name)
                .or_else(|| used.iter().find_map(|t| t.fields.get(name)))
        };

        // Entries have no checkbox, so no `done`.
        let first = if entries { 1 } else { 2 };
        let mut names: Vec<String> = BUILT_IN_FIELDS[..first]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut add = |name: &str| {
            if !names.iter().any(|n| n == name) && !built_in(name) {
                names.push(name.to_string());
            }
        };
        for name in db.fields.keys() {
            add(name);
        }
        // With types to choose from, the type field is there to set, but
        // hidden until an item has a type.
        let typed = items.iter().any(|i| i.attr(type_field).is_some());
        if typed || !config.types.is_empty() {
            add(type_field);
        }
        for name in used.iter().flat_map(|t| t.fields.keys()) {
            add(name);
        }
        for attr in items.iter().flat_map(|i| &i.attrs) {
            add(&attr.key);
        }
        names.push("section".to_string());
        if entries {
            names.push(PARENT_FIELD.to_string());
        }
        if glob {
            names.push(FILE_FIELD.to_string());
        }

        let list = names
            .into_iter()
            .map(|name| {
                let field_config = settings(&name);
                let kind = if glob && name == FILE_FIELD {
                    Kind::File
                } else if entries && name == PARENT_FIELD {
                    Kind::Parent
                } else if name == type_field && field_config.is_none() && !config.types.is_empty() {
                    // The types to choose from, and other values too.
                    Kind::Select {
                        options: config
                            .types
                            .keys()
                            .map(|value| SelectOption {
                                value: value.clone(),
                                color: None,
                            })
                            .collect(),
                        strict: false,
                    }
                } else {
                    kind_for(&name, field_config, config, items)
                };
                Field {
                    label: field_config
                        .and_then(FieldConfig::label)
                        .map_or_else(|| name.clone(), str::to_string),
                    width: field_config.and_then(FieldConfig::width),
                    hidden: field_config.map_or(name == type_field && !typed, FieldConfig::hidden),
                    // A type's defaults are for items of the type, given
                    // when the type is set, not for every new item.
                    default: db
                        .fields
                        .get(&name)
                        .and_then(FieldConfig::default_value)
                        .map(str::to_string),
                    declared: field_config.is_some() || built_in(&name),
                    kind,
                    name,
                }
            })
            .collect();
        Fields { list }
    }

    /// The fields of one type, as a database whose items all had it would
    /// have them. `None` if there's no type called `name`.
    pub fn of_type(config: &Config, name: &str) -> Option<Fields> {
        let (_, item_type) = config.type_named(name)?;
        let list = item_type
            .fields
            .iter()
            .map(|(name, field_config)| Field {
                label: field_config
                    .label()
                    .map_or_else(|| name.clone(), str::to_string),
                width: field_config.width(),
                hidden: field_config.hidden(),
                default: field_config.default_value().map(str::to_string),
                declared: true,
                kind: kind_for(name, Some(field_config), config, &[]),
                name: name.clone(),
            })
            .collect();
        Some(Fields { list })
    }

    pub fn get(&self, name: &str) -> Option<&Field> {
        self.list.iter().find(|f| f.name == name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Field> {
        self.list.iter()
    }

    /// The fields that aren't hidden.
    pub fn visible(&self) -> impl Iterator<Item = &Field> {
        self.list.iter().filter(|f| !f.hidden)
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

fn kind_for(name: &str, field: Option<&FieldConfig>, config: &Config, items: &[Item]) -> Kind {
    match name {
        "title" => return Kind::Title,
        "done" => return Kind::Done,
        "section" => {
            let mut order: Vec<String> = Vec::new();
            for section in items.iter().filter_map(|i| i.section.as_ref()) {
                if !order.contains(section) {
                    order.push(section.clone());
                }
            }
            return Kind::Section { order };
        }
        _ => {}
    }
    match field {
        Some(FieldConfig::Text(_)) => Kind::Text,
        Some(FieldConfig::Number(f)) => Kind::Number {
            decimals: f.decimals,
        },
        Some(FieldConfig::Date(f)) => Kind::Date {
            format: f.format.clone(),
        },
        Some(FieldConfig::Bool(_)) => Kind::Bool,
        Some(FieldConfig::Select(f)) => Kind::Select {
            options: f.options.clone(),
            strict: f.strict,
        },
        Some(FieldConfig::Multi(f)) => Kind::Multi {
            options: f.options.clone(),
            strict: f.strict,
            separator: f.separator.clone(),
        },
        Some(FieldConfig::Id(_)) => {
            let mut seen = std::collections::HashSet::new();
            let mut repeated: Vec<String> = items
                .iter()
                .filter_map(|i| i.value(name))
                .filter(|v| !v.is_empty() && !seen.insert(*v))
                .map(str::to_string)
                .collect();
            repeated.sort();
            repeated.dedup();
            Kind::Id { repeated }
        }
        Some(FieldConfig::Auto(_)) | None => guess(name, config, items),
    }
}

/// Guess a field's type from its values: dates if they're all `YYYY-MM-DD`,
/// numbers if they're all numbers, bools if they're all `true` or `false`,
/// otherwise text.
fn guess(name: &str, config: &Config, items: &[Item]) -> Kind {
    let values: Vec<&str> = items
        .iter()
        .filter_map(|i| i.value(name))
        .filter(|v| !v.is_empty())
        .collect();
    if values.is_empty() {
        Kind::Text
    } else if values.iter().all(|v| parse_date(v).is_some()) {
        Kind::Date {
            format: config.defaults.date.format.clone(),
        }
    } else if values.iter().all(|v| parse_number(v).is_some()) {
        Kind::Number { decimals: None }
    } else if values.iter().all(|v| parse_bool(v).is_some()) {
        Kind::Bool
    } else {
        Kind::Text
    }
}

/// A number written plainly: `12`, `-3`, `18.50`. Not `1e5`, `inf` or `.5`.
pub fn parse_number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, frac) = match digits.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (digits, None),
    };
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(whole) || frac.is_some_and(|f| !all_digits(f)) {
        return None;
    }
    text.parse().ok()
}

/// `true` or `false`, in any case.
pub fn parse_bool(text: &str) -> Option<bool> {
    if text.eq_ignore_ascii_case("true") {
        Some(true)
    } else if text.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

impl Field {
    /// The field's text in an item, as written. `None` if it's empty.
    pub fn raw<'a>(&self, item: &'a Item) -> Option<&'a str> {
        let text = match self.kind {
            Kind::Title => item.title.as_str(),
            Kind::Done => return None,
            Kind::Section { .. } => item.section.as_deref()?,
            Kind::File => item.file.as_deref()?,
            Kind::Parent => item.entry.as_ref()?.parent.as_deref()?,
            _ => item.value(&self.name)?,
        };
        (!text.is_empty()).then_some(text)
    }

    /// The field's value in an item. `None` if it has none.
    pub fn value(&self, item: &Item) -> Option<Value> {
        if self.kind == Kind::Done {
            return Some(Value::Bool(item.is_done()));
        }
        let raw = self.raw(item)?;
        Some(self.parse(raw))
    }

    /// Read text as a value of this field's type.
    pub fn parse(&self, raw: &str) -> Value {
        let invalid = || Value::Invalid(raw.to_string());
        match &self.kind {
            Kind::Title | Kind::Section { .. } | Kind::File | Kind::Parent | Kind::Text => {
                Value::Text(raw.to_string())
            }
            Kind::Id { repeated } => {
                if repeated.binary_search_by(|r| r.as_str().cmp(raw)).is_ok() {
                    invalid()
                } else {
                    Value::Text(raw.to_string())
                }
            }
            Kind::Number { .. } => parse_number(raw).map_or_else(invalid, Value::Number),
            Kind::Date { .. } => parse_date(raw).map_or_else(invalid, Value::Date),
            Kind::Bool | Kind::Done => parse_bool(raw).map_or_else(invalid, Value::Bool),
            Kind::Select { options, strict } => {
                if *strict && !options.iter().any(|o| o.value == raw) {
                    invalid()
                } else {
                    Value::Text(raw.to_string())
                }
            }
            Kind::Multi {
                options,
                strict,
                separator,
            } => {
                let values: Vec<String> = raw
                    .split(separator.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string)
                    .collect();
                if *strict
                    && values
                        .iter()
                        .any(|v| !options.iter().any(|o| &o.value == v))
                {
                    invalid()
                } else {
                    Value::Multi(values)
                }
            }
        }
    }

    /// How the field's value in an item is shown. `None` if it has none.
    pub fn display(&self, item: &Item) -> Option<String> {
        let value = self.value(item)?;
        Some(match (&self.kind, value) {
            (Kind::Number { decimals: Some(d) }, Value::Number(n)) => {
                format!("{n:.prec$}", prec = usize::from(*d))
            }
            (Kind::Date { format }, Value::Date(date)) => {
                jiff::fmt::strtime::format(format, date).unwrap_or_else(|_| date.to_string())
            }
            (_, Value::Bool(b)) => b.to_string(),
            (_, Value::Multi(values)) => values.join(", "),
            (_, Value::Text(t) | Value::Invalid(t)) => t,
            // Numbers without `decimals`, and dates in a field without a
            // format, are shown as written.
            (_, Value::Number(_) | Value::Date(_)) => {
                self.raw(item).unwrap_or_default().to_string()
            }
        })
    }

    /// Whether the field's value can be changed by editing the item. The
    /// section comes from the heading above the item, and the file is where
    /// it's written, so they can't: the item is moved instead.
    pub fn is_editable(&self) -> bool {
        !matches!(self.kind, Kind::Section { .. } | Kind::File)
    }

    /// Whether the field is an attribute, rather than a built-in field.
    pub fn is_attribute(&self) -> bool {
        !matches!(
            self.kind,
            Kind::Title | Kind::Done | Kind::Section { .. } | Kind::File | Kind::Parent
        )
    }

    /// Check text typed as the field's value, and turn it into the text to
    /// write in the file. Dates like `+3d` are written as `YYYY-MM-DD`,
    /// options the way the config spells them, and several values of a multi
    /// field are joined with its separator. Empty text gives an empty string.
    pub fn to_write(&self, typed: &str, today: Date) -> Result<String, InputError> {
        let text = typed.trim();
        if text.is_empty() {
            return Ok(String::new());
        }
        match &self.kind {
            Kind::Title | Kind::Text | Kind::Id { .. } => Ok(text.to_string()),
            Kind::Section { .. } => Err(InputError::new(
                format!("`{}` can't be edited", self.name),
                Some("it comes from the heading above the item".to_string()),
            )),
            Kind::File => Err(InputError::new(
                format!("`{}` can't be edited", self.name),
                Some("it's the file the item is written in".to_string()),
            )),
            Kind::Parent => Err(InputError::new(
                format!("`{}` can't be typed", self.name),
                Some("choose the entry it goes inside from the list".to_string()),
            )),
            Kind::Number { .. } => match parse_number(text) {
                Some(_) => Ok(text.to_string()),
                None => Err(InputError::new(
                    format!("`{text}` isn't a number"),
                    Some("numbers are written like 12, -3 or 18.50".to_string()),
                )),
            },
            Kind::Date { .. } => {
                let date = text.parse::<DateExpr>().ok().and_then(|d| d.resolve(today));
                match date {
                    Some(date) => Ok(date.to_string()),
                    None => Err(InputError::new(
                        format!("`{text}` isn't a date"),
                        Some(DATE_HELP.to_string()),
                    )),
                }
            }
            Kind::Bool | Kind::Done => match parse_bool(text) {
                Some(b) => Ok(b.to_string()),
                None => Err(InputError::new(
                    format!("`{text}` isn't `true` or `false`"),
                    None,
                )),
            },
            Kind::Select { options, strict } => option_value(text, options, *strict),
            Kind::Multi {
                options,
                strict,
                separator,
            } => {
                let mut values = Vec::new();
                for value in text.split(separator.as_str()).map(str::trim) {
                    if !value.is_empty() {
                        values.push(option_value(value, options, *strict)?);
                    }
                }
                Ok(self.join(&values))
            }
        }
    }

    /// Several values of a multi field, as written in the file: `a, b`. The
    /// separator gets a space after it if it's `,` or `;`, and a space on
    /// each side otherwise, unless it already has spaces.
    pub fn join(&self, values: &[String]) -> String {
        let separator = match &self.kind {
            Kind::Multi { separator, .. } => separator.as_str(),
            _ => ",",
        };
        let glue = if separator.starts_with(char::is_whitespace)
            || separator.ends_with(char::is_whitespace)
        {
            separator.to_string()
        } else if matches!(separator, "," | ";") {
            format!("{separator} ")
        } else {
            format!(" {separator} ")
        };
        values.join(&glue)
    }

    /// The options of a select or multi field.
    pub fn options(&self) -> &[SelectOption] {
        match &self.kind {
            Kind::Select { options, .. } | Kind::Multi { options, .. } => options,
            _ => &[],
        }
    }

    /// The option with this value, if the field has one.
    pub fn option(&self, value: &str) -> Option<&SelectOption> {
        self.options().iter().find(|o| o.value == value)
    }
}

/// The option matching `text`, ignoring case, spelled the way the config
/// spells it. Other text is only allowed if the field isn't strict.
fn option_value(text: &str, options: &[SelectOption], strict: bool) -> Result<String, InputError> {
    match options.iter().find(|o| o.value.eq_ignore_ascii_case(text)) {
        Some(option) => Ok(option.value.clone()),
        None if !strict => Ok(text.to_string()),
        None => {
            let values: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
            Err(InputError::new(
                format!("`{text}` isn't one of the options"),
                Some(allowed("options", text, &values)),
            ))
        }
    }
}
