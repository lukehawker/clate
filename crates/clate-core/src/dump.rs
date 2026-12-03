//! `clate dump`: the parsed items as JSON, with values typed by their
//! field's type.

use serde_json::{Map, Value as Json, json};

use crate::fields::{Field, Fields, Kind, Value};
use crate::model::Item;

/// The fields and the given rows as JSON.
pub fn to_json(items: &[Item], fields: &Fields, rows: &[usize]) -> Json {
    let field_list: Vec<Json> = fields
        .iter()
        .map(|f| {
            json!({
                "name": f.name,
                "label": f.label,
                "type": type_name(f),
                "declared": f.declared,
            })
        })
        .collect();

    let items: Vec<Json> = rows
        .iter()
        .filter_map(|&i| items.get(i))
        .map(|item| {
            let mut attrs = Map::new();
            for attr in &item.attrs {
                if attrs.contains_key(&attr.key) {
                    continue; // the first one wins, as everywhere else
                }
                let value = fields
                    .get(&attr.key)
                    .and_then(|f| f.value(item))
                    .map_or(Json::Null, to_json_value);
                attrs.insert(attr.key.clone(), value);
            }
            let mut out = json!({
                "line": item.line + 1,
                "depth": item.depth,
                "checkbox": item.checkbox,
                "title": item.title,
                "section": item.section,
                "attrs": attrs,
            });
            // An entry also has the entry it's inside.
            if let (Some(entry), Some(map)) = (&item.entry, out.as_object_mut()) {
                map.insert("parent".to_string(), json!(entry.parent));
            }
            out
        })
        .collect();

    json!({ "fields": field_list, "items": items })
}

fn type_name(field: &Field) -> &'static str {
    match field.kind {
        Kind::Title => "title",
        Kind::Done => "done",
        Kind::Section { .. } => "section",
        Kind::File => "file",
        Kind::Parent => "parent",
        Kind::Text => "text",
        Kind::Id { .. } => "id",
        Kind::Number { .. } => "number",
        Kind::Date { .. } => "date",
        Kind::Bool => "bool",
        Kind::Select { .. } => "select",
        Kind::Multi { .. } => "multi",
    }
}

fn to_json_value(value: Value) -> Json {
    match value {
        Value::Text(t) => Json::String(t),
        // Whole numbers as integers, so `3` doesn't come out as `3.0`.
        Value::Number(n) if n.fract() == 0.0 && n.abs() < 9e15 => json!(n as i64),
        Value::Number(n) => json!(n),
        Value::Date(d) => Json::String(d.to_string()),
        Value::Bool(b) => Json::Bool(b),
        Value::Multi(values) => json!(values),
        Value::Invalid(raw) => json!({ "invalid": raw }),
    }
}
