//! The JSON Schema for config files, generated from the config types. Editors
//! use it for autocomplete and checking.

use serde_json::Value;

use super::Config;

/// The schema, as JSON. Every setting is optional, since a config file only
/// sets what it changes.
pub fn schema() -> Value {
    let mut schema = schemars::SchemaGenerator::default()
        .into_root_schema_for::<Config>()
        .to_value();
    make_optional(&mut schema);
    schema
}

/// The schema as pretty-printed JSON, as written to `schema/clate.schema.json`.
pub fn schema_json() -> String {
    let mut text = serde_json::to_string_pretty(&schema()).unwrap_or_default();
    text.push('\n');
    text
}

/// Remove every `required` list, and turn `oneOf` into `anyOf`: without
/// `required`, a field with no `type` matches several variants, which is fine.
fn make_optional(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if map.get("required").is_some_and(Value::is_array) {
                map.remove("required");
            }
            if let Some(one_of) = map.remove("oneOf") {
                map.insert("anyOf".to_string(), one_of);
            }
            for child in map.values_mut() {
                make_optional(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(make_optional),
        _ => {}
    }
}
