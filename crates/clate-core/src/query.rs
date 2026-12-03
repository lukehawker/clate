//! Running views: which rows a database's source includes, filtering,
//! sorting and grouping. Values are compared by their field's type: numbers
//! as numbers, dates as dates, select options by their order, and text
//! ignoring case. Rows without a value always sort last.

use std::cmp::Ordering;

use indexmap::IndexMap;
use jiff::civil::Date;

use crate::config::tree::{Seg, format_path};
use crate::config::{
    BUILT_IN_FIELDS, Clause, Color, Condition, Config, Database, FILE_FIELD, FieldType, Filter,
    ItemKind, PARENT_FIELD, SortKey, Source, ViewConfig, allowed,
};
use crate::dates::{DATE_HELP, DateExpr};
use crate::fields::{Field, Fields, InputError, Kind, Value, parse_bool, parse_number};
use crate::model::Item;
use crate::parser::is_valid_key;
use crate::writer::NewItem;

/// A board column.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// The value the rows have, or `None` for rows without one.
    pub value: Option<String>,
    /// The option's colour, for select fields.
    pub color: Option<Color>,
    /// Indexes into the items.
    pub rows: Vec<usize>,
}

/// The rows a view shows, in order: the database's source, then the view's
/// filter and `extra` (the filter bar), then the view's sort.
pub fn view_rows(
    items: &[Item],
    db: &Database,
    fields: &Fields,
    view: &ViewConfig,
    extra: Option<&Filter>,
    today: Date,
) -> Vec<usize> {
    let mut rows = source_rows(items, &db.source);
    for filter in view.filter().into_iter().chain(extra) {
        rows = filter_rows(items, fields, &rows, filter, today);
    }
    sort_rows(items, fields, &mut rows, view.sort());
    rows
}

/// The items a source includes: all of them, or only those under its
/// section's heading (including sub-headings).
pub fn source_rows(items: &[Item], source: &Source) -> Vec<usize> {
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| match &source.section {
            Some(section) => item.headings.iter().any(|h| h == section),
            None => true,
        })
        .map(|(i, _)| i)
        .collect()
}

/// A new item, with each field's `default`, and the values the filters ask
/// for with a plain `field: value`, so the item shows up in the view it was
/// added in. `done: true` or `false` sets the checkbox. Attributes are in
/// field order, then any that are only in the filters.
pub fn new_item(
    fields: &Fields,
    filters: &[&Filter],
    title: &str,
    checkbox: Option<bool>,
    today: Date,
) -> NewItem {
    let mut checkbox = checkbox;
    let mut attrs: Vec<(String, String)> = Vec::new();
    let set = |attrs: &mut Vec<(String, String)>, name: &str, value: String| {
        if value.is_empty() {
            return;
        }
        match attrs.iter_mut().find(|(k, _)| k == name) {
            Some(existing) => existing.1 = value,
            None => attrs.push((name.to_string(), value)),
        }
    };
    for field in fields.iter().filter(|f| f.is_attribute()) {
        if let Some(Ok(value)) = field.default.as_ref().map(|d| field.to_write(d, today)) {
            set(&mut attrs, &field.name, value);
        }
    }
    for filter in filters {
        for clause in &filter.clauses {
            let Clause::Field { field, conditions } = clause else {
                continue;
            };
            let [Condition::Eq(value)] = conditions.as_slice() else {
                continue;
            };
            match fields.get(field) {
                Some(f) if f.kind == Kind::Done => {
                    if let Some(done) = parse_bool(value.trim()) {
                        checkbox = Some(done);
                    }
                }
                Some(f) if f.is_attribute() => {
                    if let Ok(value) = f.to_write(value, today) {
                        set(&mut attrs, field, value);
                    }
                }
                Some(_) => {}
                None if is_valid_key(field) => set(&mut attrs, field, value.trim().to_string()),
                None => {}
            }
        }
    }
    let position = |name: &str| {
        fields
            .iter()
            .position(|f| f.name == name)
            .unwrap_or(usize::MAX)
    };
    attrs.sort_by_key(|(name, _)| position(name));
    NewItem {
        title: title.to_string(),
        checkbox,
        attrs,
    }
}

/// Part of a filter that can't match anything, because of the field it's on:
/// a field that doesn't exist, a value that isn't one of a strict field's
/// options, or a value of the wrong type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterProblem {
    /// Where in the filter, like `any[1].priority.in[0]`.
    pub path: Vec<Seg>,
    pub message: String,
    pub help: Option<String>,
}

impl std::fmt::Display for FilterProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}: {}", format_path(&self.path), self.message)
    }
}

/// The fields an item gets when its type is set to `name`: the type's
/// fields with a `default` that the item doesn't `have` yet, written as
/// their field writes them (so `today` is a date), and a new ID for its
/// `id` fields, one that isn't `taken`. Empty if there's no type called
/// `name`, in any case.
pub fn type_defaults(
    config: &Config,
    name: &str,
    have: impl Fn(&str) -> bool,
    taken: impl Fn(&str) -> bool,
    today: Date,
) -> Vec<(String, String)> {
    let Some(fields) = Fields::of_type(config, name) else {
        return Vec::new();
    };
    fields
        .iter()
        .filter(|f| !have(&f.name))
        .filter_map(|f| {
            let value = match &f.kind {
                Kind::Id { .. } => crate::fields::new_id(&taken),
                _ => f.to_write(f.default.as_deref()?, today).ok()?,
            };
            (!value.is_empty()).then(|| (f.name.clone(), value))
        })
        .collect()
}

/// A value in `when_done` or `when_undone` that its field can't take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueProblem {
    pub field: String,
    pub message: String,
    pub help: Option<String>,
}

/// The attributes `values` (a database's `when_done` or `when_undone`)
/// write, as each field writes its values. A date like `today` or `+3d` is
/// written as the date for a date field, and for a field without a type in
/// the config, so `completed: today` works before any item has a
/// `completed`. An empty value stays empty: it removes the attribute.
pub fn values_to_write(
    fields: &Fields,
    db: &Database,
    values: &IndexMap<String, String>,
    today: Date,
) -> Result<Vec<(String, String)>, ValueProblem> {
    let mut out = Vec::with_capacity(values.len());
    for (name, value) in values {
        let problem = |message: String, help: Option<String>| ValueProblem {
            field: name.clone(),
            message,
            help,
        };
        let built_in = BUILT_IN_FIELDS.contains(&name.as_str())
            || (name == FILE_FIELD && db.source.is_glob())
            || (name == PARENT_FIELD && db.items == ItemKind::Entries);
        if built_in {
            let help = if name == "done" {
                "ticking the item sets `done` already"
            } else {
                "these are fields of an item's attributes, like `status`"
            };
            return Err(problem(
                format!("`{name}` is a built-in field, so it can't be set here"),
                Some(help.to_string()),
            ));
        }
        if !is_valid_key(name) {
            return Err(problem(
                format!("`{name}` can't be a field name"),
                Some(
                    "names start with a letter and contain only letters, digits, `_` and `-`"
                        .to_string(),
                ),
            ));
        }
        let text = value.trim();
        let typed = db
            .fields
            .get(name)
            .is_some_and(|f| f.field_type() != FieldType::Auto);
        let field = fields.get(name);
        let written = match field {
            _ if text.is_empty() => String::new(),
            Some(f) if typed || matches!(f.kind, Kind::Date { .. }) => f
                .to_write(text, today)
                .map_err(|e| problem(e.message, e.help))?,
            _ => match relative_date(text).and_then(|d| d.resolve(today)) {
                Some(date) => date.to_string(),
                None => text.to_string(),
            },
        };
        out.push((name.clone(), written));
    }
    Ok(out)
}

/// A date relative to today, like `today` or `+3d`, but not `3d`, which
/// could be something else.
fn relative_date(text: &str) -> Option<DateExpr> {
    let words = ["today", "yesterday", "tomorrow"];
    let looks_relative =
        text.starts_with(['+', '-']) || words.iter().any(|w| text.eq_ignore_ascii_case(w));
    match text.parse::<DateExpr>() {
        Ok(date @ DateExpr::Relative { .. }) if looks_relative => Some(date),
        _ => None,
    }
}

/// Check that every part of a filter can match. With `unknown_fields_ok`,
/// fields that aren't in `fields` are skipped: the config's filters can name
/// fields that are only in the file.
pub fn check_filter(
    filter: &Filter,
    fields: &Fields,
    unknown_fields_ok: bool,
) -> Result<(), FilterProblem> {
    check_clauses(filter, fields, unknown_fields_ok, &mut Vec::new())
}

fn check_clauses(
    filter: &Filter,
    fields: &Fields,
    unknown_ok: bool,
    path: &mut Vec<Seg>,
) -> Result<(), FilterProblem> {
    for clause in &filter.clauses {
        let (key, filters) = match clause {
            Clause::Field { field, conditions } => {
                path.push(Seg::Key(field.clone()));
                check_conditions(field, conditions, fields, unknown_ok, path)?;
                path.pop();
                continue;
            }
            Clause::Any(filters) => ("any", filters),
            Clause::All(filters) => ("all", filters),
            Clause::None(filters) => ("none", filters),
        };
        path.push(Seg::Key(key.to_string()));
        for (i, filter) in filters.iter().enumerate() {
            path.push(Seg::Index(i));
            check_clauses(filter, fields, unknown_ok, path)?;
            path.pop();
        }
        path.pop();
    }
    Ok(())
}

fn check_conditions(
    name: &str,
    conditions: &[Condition],
    fields: &Fields,
    unknown_ok: bool,
    path: &mut Vec<Seg>,
) -> Result<(), FilterProblem> {
    let problem = |path: &[Seg], message: String, help: Option<String>| FilterProblem {
        path: path.to_vec(),
        message,
        help,
    };
    let Some(field) = fields.get(name) else {
        if unknown_ok {
            return Ok(());
        }
        let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
        return Err(problem(
            path,
            format!("there's no field `{name}`"),
            Some(allowed("fields", name, &names)),
        ));
    };
    for condition in conditions {
        // `eq` is usually written as the value alone, so it adds nothing to
        // the path.
        let (op, values): (Option<&str>, Vec<&String>) = match condition {
            Condition::Eq(x) => (None, vec![x]),
            Condition::Not(x) => (Some("not"), vec![x]),
            Condition::In(xs) => (Some("in"), xs.iter().collect()),
            Condition::NotIn(xs) => (Some("not_in"), xs.iter().collect()),
            Condition::Gt(x) => (Some("gt"), vec![x]),
            Condition::Gte(x) => (Some("gte"), vec![x]),
            Condition::Lt(x) => (Some("lt"), vec![x]),
            Condition::Lte(x) => (Some("lte"), vec![x]),
            Condition::Before(_) | Condition::After(_) => {
                let op = if matches!(condition, Condition::Before(_)) {
                    "before"
                } else {
                    "after"
                };
                if !matches!(field.kind, Kind::Date { .. }) {
                    path.push(Seg::Key(op.to_string()));
                    let err = problem(
                        path,
                        format!("`{op}` only works on date fields"),
                        Some(format!("`{name}` is {}", describe_kind(&field.kind))),
                    );
                    path.pop();
                    return Err(err);
                }
                continue;
            }
            Condition::Contains(_) | Condition::Empty(_) => continue,
        };
        if let Some(op) = op {
            path.push(Seg::Key(op.to_string()));
        }
        let is_list = matches!(condition, Condition::In(_) | Condition::NotIn(_));
        for (i, value) in values.into_iter().enumerate() {
            if let Err((message, help)) = check_value(field, value) {
                if is_list {
                    path.push(Seg::Index(i));
                }
                return Err(problem(path, message, help));
            }
        }
        if op.is_some() {
            path.pop();
        }
    }
    Ok(())
}

/// Whether text in a filter can be a value of the field.
fn check_value(field: &Field, text: &str) -> Result<(), (String, Option<String>)> {
    let text = text.trim();
    match &field.kind {
        Kind::Number { .. } if parse_number(text).is_none() => {
            Err((format!("`{text}` isn't a number"), None))
        }
        Kind::Date { .. } if text.parse::<DateExpr>().is_err() => Err((
            format!("`{text}` isn't a date"),
            Some(DATE_HELP.to_string()),
        )),
        Kind::Bool | Kind::Done if parse_bool(text).is_none() => {
            Err((format!("`{text}` isn't `true` or `false`"), None))
        }
        Kind::Select {
            options,
            strict: true,
        }
        | Kind::Multi {
            options,
            strict: true,
            ..
        } if !options.iter().any(|o| o.value.eq_ignore_ascii_case(text)) => {
            let values: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
            Err((
                format!("`{text}` isn't one of the options"),
                Some(allowed("options", text, &values)),
            ))
        }
        _ => Ok(()),
    }
}

fn describe_kind(kind: &Kind) -> &'static str {
    match kind {
        Kind::Title => "the built-in title",
        Kind::Done => "the built-in checkbox",
        Kind::Section { .. } => "the built-in section",
        Kind::File => "the built-in file",
        Kind::Parent => "the built-in parent",
        Kind::Text => "a text field",
        Kind::Id { .. } => "an ID field",
        Kind::Number { .. } => "a number field",
        Kind::Date { .. } => "a date field",
        Kind::Bool => "a bool field",
        Kind::Select { .. } => "a select field",
        Kind::Multi { .. } => "a multi field",
    }
}

/// The rows that match a filter, in the same order.
pub fn filter_rows(
    items: &[Item],
    fields: &Fields,
    rows: &[usize],
    filter: &Filter,
    today: Date,
) -> Vec<usize> {
    rows.iter()
        .copied()
        .filter(|&i| {
            items
                .get(i)
                .is_some_and(|item| matches(item, fields, filter, today))
        })
        .collect()
}

/// Whether an item matches a filter.
pub fn matches(item: &Item, fields: &Fields, filter: &Filter, today: Date) -> bool {
    filter.clauses.iter().all(|clause| match clause {
        Clause::Field { field, conditions } => {
            let field = fields.get(field);
            let value = field.and_then(|f| f.value(item));
            conditions
                .iter()
                .all(|c| condition_holds(field, value.as_ref(), c, today))
        }
        Clause::Any(filters) => filters.iter().any(|f| matches(item, fields, f, today)),
        Clause::All(filters) => filters.iter().all(|f| matches(item, fields, f, today)),
        Clause::None(filters) => !filters.iter().any(|f| matches(item, fields, f, today)),
    })
}

fn condition_holds(
    field: Option<&Field>,
    value: Option<&Value>,
    condition: &Condition,
    today: Date,
) -> bool {
    let (Some(field), Some(value)) = (field, value) else {
        // No value: only "not", "not in" and "empty: true" match.
        return match condition {
            Condition::Not(_) | Condition::NotIn(_) => true,
            Condition::Empty(empty) => *empty,
            _ => false,
        };
    };
    let order = |text: &str| compare_to(field, value, text, today);
    match condition {
        Condition::Eq(x) => equals(value, x, today),
        Condition::Not(x) => !equals(value, x, today),
        Condition::In(xs) => xs.iter().any(|x| equals(value, x, today)),
        Condition::NotIn(xs) => !xs.iter().any(|x| equals(value, x, today)),
        Condition::Contains(x) => {
            let needle = x.to_lowercase();
            match value {
                Value::Multi(values) => values.iter().any(|v| v.to_lowercase().contains(&needle)),
                other => text_of(other).to_lowercase().contains(&needle),
            }
        }
        Condition::Gt(x) => order(x) == Some(Ordering::Greater),
        Condition::Gte(x) => matches!(order(x), Some(Ordering::Greater | Ordering::Equal)),
        Condition::Lt(x) => order(x) == Some(Ordering::Less),
        Condition::Lte(x) => matches!(order(x), Some(Ordering::Less | Ordering::Equal)),
        Condition::Before(d) => date_cmp(value, *d, today) == Some(Ordering::Less),
        Condition::After(d) => date_cmp(value, *d, today) == Some(Ordering::Greater),
        Condition::Empty(empty) => !*empty,
    }
}

/// The text of a value, for text comparisons.
fn text_of(value: &Value) -> String {
    match value {
        Value::Text(t) | Value::Invalid(t) => t.clone(),
        Value::Number(n) => n.to_string(),
        Value::Date(d) => d.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Multi(values) => values.join(", "),
    }
}

/// Whether a value equals text written in a filter, compared by type. Text
/// is compared ignoring case.
fn equals(value: &Value, text: &str, today: Date) -> bool {
    match value {
        Value::Number(n) => parse_number(text.trim()).is_some_and(|x| x == *n),
        Value::Date(d) => resolve_date(text, today) == Some(*d),
        Value::Bool(b) => parse_bool(text.trim()) == Some(*b),
        Value::Multi(values) => values.iter().any(|v| v.eq_ignore_ascii_case(text.trim())),
        Value::Text(t) | Value::Invalid(t) => t.to_lowercase() == text.trim().to_lowercase(),
    }
}

/// How a value compares to text written in a filter, by type. `None` if the
/// text can't be compared with it.
fn compare_to(field: &Field, value: &Value, text: &str, today: Date) -> Option<Ordering> {
    match value {
        Value::Number(n) => parse_number(text.trim()).map(|x| n.total_cmp(&x)),
        Value::Date(d) => resolve_date(text, today).map(|x| d.cmp(&x)),
        Value::Bool(b) => parse_bool(text.trim()).map(|x| b.cmp(&x)),
        Value::Text(_) | Value::Invalid(_) | Value::Multi(_) => {
            let other = field.parse(text.trim());
            Some(compare_values(field, value, &other))
        }
    }
}

fn resolve_date(text: &str, today: Date) -> Option<Date> {
    text.parse::<DateExpr>().ok()?.resolve(today)
}

fn date_cmp(value: &Value, expr: DateExpr, today: Date) -> Option<Ordering> {
    match value {
        Value::Date(d) => expr.resolve(today).map(|x| d.cmp(&x)),
        _ => None,
    }
}

/// Sort rows by several fields, in order. The sort is stable, so rows that
/// compare equal stay in file order.
pub fn sort_rows(items: &[Item], fields: &Fields, rows: &mut [usize], sort: &[SortKey]) {
    let keys: Vec<(&Field, bool)> = sort
        .iter()
        .filter_map(|k| fields.get(&k.field).map(|f| (f, k.descending)))
        .collect();
    if keys.is_empty() {
        return;
    }
    // Read every value once, rather than in every comparison.
    let values: Vec<Vec<Option<Value>>> = rows
        .iter()
        .map(|&i| {
            let item = items.get(i);
            keys.iter()
                .map(|(f, _)| item.and_then(|it| f.value(it)))
                .collect()
        })
        .collect();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        for (k, (field, descending)) in keys.iter().enumerate() {
            let ordering = match (&values[a][k], &values[b][k]) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(x), Some(y)) => {
                    let o = compare_values(field, x, y);
                    if *descending { o.reverse() } else { o }
                }
            };
            if ordering != Ordering::Equal {
                return ordering;
            }
        }
        Ordering::Equal
    });
    let sorted: Vec<usize> = order.iter().map(|&o| rows[o]).collect();
    rows.copy_from_slice(&sorted);
}

/// Compare two values of a field.
pub fn compare_values(field: &Field, a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.total_cmp(y),
        (Value::Date(x), Value::Date(y)) => x.cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Multi(x), Value::Multi(y)) => {
            for (p, q) in x.iter().zip(y) {
                let o = compare_text(field, p, q);
                if o != Ordering::Equal {
                    return o;
                }
            }
            x.len().cmp(&y.len())
        }
        // Valid values before invalid ones.
        (Value::Invalid(_), v) if !matches!(v, Value::Invalid(_)) => Ordering::Greater,
        (v, Value::Invalid(_)) if !matches!(v, Value::Invalid(_)) => Ordering::Less,
        (x, y) => compare_text(field, &text_of(x), &text_of(y)),
    }
}

/// Compare text: by option order for select fields and sections (values that
/// aren't options come after the options), otherwise ignoring case.
fn compare_text(field: &Field, a: &str, b: &str) -> Ordering {
    let rank = |v: &str| -> Option<usize> {
        match &field.kind {
            Kind::Select { options, .. } | Kind::Multi { options, .. } => {
                options.iter().position(|o| o.value == v)
            }
            Kind::Section { order } => order.iter().position(|s| s == v),
            _ => None,
        }
    };
    match (rank(a), rank(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

/// Group rows by a field's value, for a board. Select fields get a group for
/// every option, in order, then groups for other values in the order they
/// appear. Other fields get a group for every value, sorted. Rows without a
/// value go in a last group with no value, which the file field doesn't
/// have, since every item is in a file. Rows stay in the order given. With
/// `hide_empty`, groups without rows are left out.
pub fn group_rows(
    items: &[Item],
    fields: &Fields,
    rows: &[usize],
    group_by: &str,
    hide_empty: bool,
) -> Vec<Group> {
    let field = fields.get(group_by);
    let mut groups: Vec<Group> = field
        .map(|f| {
            f.options()
                .iter()
                .map(|o| Group {
                    value: Some(o.value.clone()),
                    color: o.color,
                    rows: Vec::new(),
                })
                .collect()
        })
        .unwrap_or_default();
    let declared = groups.len();
    let mut none = Group {
        value: None,
        color: None,
        rows: Vec::new(),
    };
    // The text each found value is grouped by, and a value to sort it by.
    let mut found: Vec<Value> = Vec::new();

    for &row in rows {
        let Some(item) = items.get(row) else {
            continue;
        };
        let value = field.and_then(|f| f.value(item));
        let key = match (&value, field) {
            (Some(Value::Multi(values)), _) => values.first().cloned(),
            (Some(_), Some(f)) if f.kind == Kind::Done => value.as_ref().map(text_of),
            (Some(_), Some(f)) => f.raw(item).map(str::to_string),
            _ => None,
        };
        let Some(key) = key else {
            none.rows.push(row);
            continue;
        };
        match groups
            .iter_mut()
            .find(|g| g.value.as_deref() == Some(key.as_str()))
        {
            Some(group) => group.rows.push(row),
            None => {
                groups.push(Group {
                    value: Some(key),
                    color: None,
                    rows: vec![row],
                });
                if let Some(v) = value {
                    found.push(v);
                }
            }
        }
    }

    // Fields without options: sort the groups by their values.
    if let Some(f) = field
        && declared == 0
        && found.len() == groups.len()
    {
        let mut paired: Vec<(Value, Group)> = found.into_iter().zip(groups).collect();
        paired.sort_by(|(a, _), (b, _)| compare_values(f, a, b));
        groups = paired.into_iter().map(|(_, g)| g).collect();
    }

    if field.is_none_or(|f| f.kind != Kind::File) {
        groups.push(none);
    }
    if hide_empty {
        groups.retain(|g| !g.rows.is_empty());
    }
    groups
}

/// What to change so that an item is grouped under another value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupChange {
    /// Set the field to this text.
    Set(String),
    /// Remove the field, for the group of items without a value.
    Remove,
    /// Check or uncheck the item.
    Done(bool),
}

/// How to move an item to the group with this value (`None` for the group
/// without a value), when grouping by `field`. A multi field is grouped by
/// its first value, so that value is replaced. The title and the section
/// can't be changed this way.
pub fn group_change(
    field: &Field,
    item: &Item,
    group: Option<&str>,
) -> Result<GroupChange, InputError> {
    let fixed = |why: &str| {
        Err(InputError {
            message: format!("cards can't be moved to another `{}`", field.name),
            help: Some(why.to_string()),
        })
    };
    match (&field.kind, group) {
        (Kind::Title, _) => fixed("each card has its own title"),
        (Kind::Section { .. }, _) => fixed("the section comes from the heading above the item"),
        (Kind::File, _) => fixed("the file is where the item is written"),
        (Kind::Done, Some(value)) => match parse_bool(value) {
            Some(done) => Ok(GroupChange::Done(done)),
            None => fixed("cards are either done or not"),
        },
        (Kind::Done, None) => fixed("cards are either done or not"),
        (_, None) => Ok(GroupChange::Remove),
        (Kind::Multi { separator, .. }, Some(value)) => {
            let mut values: Vec<String> = field
                .raw(item)
                .unwrap_or_default()
                .split(separator.as_str())
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
                .collect();
            if !values.is_empty() {
                values.remove(0);
            }
            values.retain(|v| !v.eq_ignore_ascii_case(value));
            values.insert(0, value.to_string());
            Ok(GroupChange::Set(field.join(&values)))
        }
        (_, Some(value)) => Ok(GroupChange::Set(value.to_string())),
    }
}
