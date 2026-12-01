//! Filters, written in YAML:
//!
//! ```yaml
//! filter:
//!   priority: high                    # shorthand for { eq: high }
//!   status: { not_in: [done, waiting] }
//!   due: { before: +14d }
//!   any:                              # OR. Also: all (AND), none (NOT)
//!     - section: Website
//!     - title: { contains: urgent }
//! ```

use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Deserialize;
use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};

use super::de::{did_you_mean, error_with_help, from_node};
use super::error::ConfigError;
use super::tree::{self, SourceFile, Sources, Spot};
use super::yaml;
use crate::dates::DateExpr;

/// A filter. A row matches if every clause matches.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Filter {
    pub clauses: Vec<Clause>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Clause {
    /// The field's value meets every condition.
    Field {
        field: String,
        conditions: Vec<Condition>,
    },
    /// At least one of the filters matches.
    Any(Vec<Filter>),
    /// Every one of the filters matches.
    All(Vec<Filter>),
    /// None of the filters match.
    None(Vec<Filter>),
}

/// A condition on a field's value. Values are compared by the field's type:
/// numbers as numbers, dates as dates, select options by their order.
#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    Eq(String),
    Not(String),
    In(Vec<String>),
    NotIn(Vec<String>),
    /// The text contains this, ignoring case.
    Contains(String),
    Gt(String),
    Gte(String),
    Lt(String),
    Lte(String),
    Before(DateExpr),
    After(DateExpr),
    /// `true` matches rows without a value, `false` rows with one.
    Empty(bool),
}

/// The operators that conditions are written with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Eq,
    Not,
    In,
    NotIn,
    Contains,
    Gt,
    Gte,
    Lt,
    Lte,
    Before,
    After,
    Empty,
}

const OPERATORS: [(&str, Operator); 12] = [
    ("eq", Operator::Eq),
    ("not", Operator::Not),
    ("in", Operator::In),
    ("not_in", Operator::NotIn),
    ("contains", Operator::Contains),
    ("gt", Operator::Gt),
    ("gte", Operator::Gte),
    ("lt", Operator::Lt),
    ("lte", Operator::Lte),
    ("before", Operator::Before),
    ("after", Operator::After),
    ("empty", Operator::Empty),
];

impl Filter {
    /// Parse the one-line form used in the app's filter bar:
    /// `status: doing, due: {before: +7d}`.
    pub fn parse_inline(text: &str) -> Result<Filter, ConfigError> {
        let wrapped = format!("{{{text}}}");
        let mut sources = Sources::default();
        let id = sources.add(SourceFile {
            name: "filter".to_string(),
            path: None,
            text: Arc::from(wrapped.as_str()),
        });
        let start = Spot {
            source: id,
            offset: 0,
            len: 0,
        };
        let node = tree::parse(&wrapped, id, 0)
            .map_err(|e| ConfigError::from_syntax(&sources, start, e))?;
        from_node(&node).map_err(|e| ConfigError::from_de(&sources, e, start))
    }

    /// Whether the filter has no clauses, and so matches everything.
    pub fn is_empty(&self) -> bool {
        self.clauses.is_empty()
    }

    /// The filter in the one-line form [`Filter::parse_inline`] reads, which
    /// is also YAML once it's in braces: `status: { not: done }, due: {
    /// before: +7d }`.
    pub fn to_inline(&self) -> String {
        let clauses: Vec<String> = self.clauses.iter().map(clause_text).collect();
        clauses.join(", ")
    }

    /// Rows that match both filters. They're written as one, unless they
    /// both name a field or `any`, `all` or `none`: then as `all` of the two.
    pub fn and(&self, other: &Filter) -> Filter {
        if self.is_empty() {
            return other.clone();
        }
        if other.is_empty() {
            return self.clone();
        }
        let keys: Vec<&str> = self.clauses.iter().map(Clause::key).collect();
        if other.clauses.iter().any(|c| keys.contains(&c.key())) {
            return Filter {
                clauses: vec![Clause::All(vec![self.clone(), other.clone()])],
            };
        }
        let mut clauses = self.clauses.clone();
        clauses.extend(other.clauses.iter().cloned());
        Filter { clauses }
    }
}

impl Clause {
    /// The key the clause is written under.
    fn key(&self) -> &str {
        match self {
            Clause::Field { field, .. } => field,
            Clause::Any(_) => "any",
            Clause::All(_) => "all",
            Clause::None(_) => "none",
        }
    }
}

fn clause_text(clause: &Clause) -> String {
    let filters = |name: &str, filters: &[Filter]| {
        let list: Vec<String> = filters
            .iter()
            .map(|f| format!("{{ {} }}", f.to_inline()))
            .collect();
        format!("{name}: [{}]", list.join(", "))
    };
    match clause {
        Clause::Field { field, conditions } => {
            let value = match conditions.as_slice() {
                [Condition::Eq(value)] => yaml::value(value),
                _ => {
                    let list: Vec<String> = conditions.iter().map(condition_text).collect();
                    format!("{{ {} }}", list.join(", "))
                }
            };
            format!("{}: {value}", yaml::key(field))
        }
        Clause::Any(list) => filters("any", list),
        Clause::All(list) => filters("all", list),
        Clause::None(list) => filters("none", list),
    }
}

fn condition_text(condition: &Condition) -> String {
    let list = |values: &[String]| {
        let values: Vec<String> = values.iter().map(|v| yaml::value(v)).collect();
        format!("[{}]", values.join(", "))
    };
    let (op, value) = match condition {
        Condition::Eq(v) => ("eq", yaml::value(v)),
        Condition::Not(v) => ("not", yaml::value(v)),
        Condition::In(values) => ("in", list(values)),
        Condition::NotIn(values) => ("not_in", list(values)),
        Condition::Contains(v) => ("contains", yaml::value(v)),
        Condition::Gt(v) => ("gt", yaml::value(v)),
        Condition::Gte(v) => ("gte", yaml::value(v)),
        Condition::Lt(v) => ("lt", yaml::value(v)),
        Condition::Lte(v) => ("lte", yaml::value(v)),
        Condition::Before(date) => ("before", date.to_string()),
        Condition::After(date) => ("after", date.to_string()),
        Condition::Empty(empty) => ("empty", empty.to_string()),
    };
    format!("{op}: {value}")
}

impl<'de> Deserialize<'de> for Filter {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FilterVisitor;
        impl<'de> Visitor<'de> for FilterVisitor {
            type Value = Filter;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a map of field names to conditions")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Filter, A::Error> {
                let mut clauses = Vec::new();
                while let Some(key) = map.next_key::<String>()? {
                    let clause = match key.as_str() {
                        "any" => Clause::Any(map.next_value::<FilterList>()?.0),
                        "all" => Clause::All(map.next_value::<FilterList>()?.0),
                        "none" => Clause::None(map.next_value::<FilterList>()?.0),
                        _ => Clause::Field {
                            field: key,
                            conditions: map.next_value::<Conditions>()?.0,
                        },
                    };
                    clauses.push(clause);
                }
                Ok(Filter { clauses })
            }
        }
        deserializer.deserialize_map(FilterVisitor)
    }
}

/// The filters under `any`, `all` or `none`: a list, or a single filter.
struct FilterList(Vec<Filter>);

impl<'de> Deserialize<'de> for FilterList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ListVisitor;
        impl<'de> Visitor<'de> for ListVisitor {
            type Value = FilterList;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list of filters")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<FilterList, A::Error> {
                let mut filters = Vec::new();
                while let Some(filter) = seq.next_element()? {
                    filters.push(filter);
                }
                Ok(FilterList(filters))
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<FilterList, A::Error> {
                Filter::deserialize(de::value::MapAccessDeserializer::new(map))
                    .map(|f| FilterList(vec![f]))
            }
        }
        deserializer.deserialize_any(ListVisitor)
    }
}

/// The conditions on one field: a value (shorthand for `eq`), or a map of
/// operators.
struct Conditions(Vec<Condition>);

impl<'de> Deserialize<'de> for Conditions {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ConditionsVisitor;
        impl<'de> Visitor<'de> for ConditionsVisitor {
            type Value = Conditions;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a value, or a map of conditions like `{ not: done }`")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Conditions, E> {
                Ok(Conditions(vec![Condition::Eq(v.to_string())]))
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Conditions, E> {
                self.visit_str(&v.to_string())
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Conditions, E> {
                self.visit_str(&v.to_string())
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Conditions, E> {
                self.visit_str(&v.to_string())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, _seq: A) -> Result<Conditions, A::Error> {
                Err(error_with_help(
                    "a list isn't a condition",
                    "to match any of several values, write `{ in: [a, b] }`",
                ))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Conditions, E> {
                Err(error_with_help(
                    "a condition can't be empty",
                    "to match rows without a value, write `{ empty: true }`",
                ))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Conditions, A::Error> {
                let mut conditions = Vec::new();
                while let Some(op) = map.next_key::<Operator>()? {
                    conditions.push(match op {
                        Operator::Eq => Condition::Eq(map.next_value()?),
                        Operator::Not => Condition::Not(map.next_value()?),
                        Operator::In => Condition::In(map.next_value()?),
                        Operator::NotIn => Condition::NotIn(map.next_value()?),
                        Operator::Contains => Condition::Contains(map.next_value()?),
                        Operator::Gt => Condition::Gt(map.next_value()?),
                        Operator::Gte => Condition::Gte(map.next_value()?),
                        Operator::Lt => Condition::Lt(map.next_value()?),
                        Operator::Lte => Condition::Lte(map.next_value()?),
                        Operator::Before => Condition::Before(map.next_value()?),
                        Operator::After => Condition::After(map.next_value()?),
                        Operator::Empty => Condition::Empty(map.next_value()?),
                    });
                }
                Ok(Conditions(conditions))
            }
        }
        deserializer.deserialize_any(ConditionsVisitor)
    }
}

impl<'de> Deserialize<'de> for Operator {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OperatorVisitor;
        impl Visitor<'_> for OperatorVisitor {
            type Value = Operator;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an operator")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Operator, E> {
                if let Some((_, op)) = OPERATORS.iter().find(|(name, _)| *name == v) {
                    return Ok(*op);
                }
                let names: Vec<&str> = OPERATORS.iter().map(|(n, _)| *n).collect();
                let message = match did_you_mean(v, names.iter().copied()) {
                    Some(close) => format!("unknown operator `{v}` (did you mean `{close}`?)"),
                    None => format!("unknown operator `{v}`"),
                };
                Err(error_with_help(
                    &message,
                    &format!("operators: {}", names.join(", ")),
                ))
            }
        }
        deserializer.deserialize_str(OperatorVisitor)
    }
}

impl JsonSchema for Filter {
    fn schema_name() -> Cow<'static, str> {
        "Filter".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let list = json_schema!({
            "anyOf": [
                { "type": "array", "items": generator.subschema_for::<Filter>() },
                generator.subschema_for::<Filter>()
            ]
        });
        let text = json_schema!({ "type": ["string", "number", "boolean"] });
        let texts = json_schema!({ "type": "array", "items": text });
        let date = generator.subschema_for::<DateExpr>();
        let condition = json_schema!({
            "description": "A value (the same as `{ eq: value }`), or a map of operators.",
            "anyOf": [
                text,
                {
                    "type": "object",
                    "properties": {
                        "eq": text, "not": text,
                        "in": texts, "not_in": texts,
                        "contains": text,
                        "gt": text, "gte": text, "lt": text, "lte": text,
                        "before": date, "after": date,
                        "empty": { "type": "boolean" }
                    },
                    "additionalProperties": false
                }
            ]
        });
        json_schema!({
            "description": "Rows match if every key matches. Keys are field names, or `any` (OR), `all` (AND) and `none` (NOT) with a list of filters.",
            "type": "object",
            "properties": {
                "any": list,
                "all": list,
                "none": list
            },
            "additionalProperties": condition
        })
    }
}
