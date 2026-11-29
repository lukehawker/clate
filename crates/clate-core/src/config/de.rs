//! A serde deserializer that reads config types from a [`Node`] tree.
//!
//! It records, for every error, the path to the setting and where in which
//! file it is, so error messages can show both. It also:
//!
//! - reads numbers and booleans as text where text is expected, so
//!   `options: [1, 2]` or `default: 5` work;
//! - reads enums written as a map by their `type` key, so `{ type: date,
//!   format: "%d" }` picks the `Date` variant and the rest of the map is its
//!   settings. (serde's own `#[serde(tag = "type")]` loses error locations.)

use std::fmt;

use serde::de::{
    self, DeserializeOwned, DeserializeSeed, Deserializer, EnumAccess, IntoDeserializer, MapAccess,
    SeqAccess, Unexpected, VariantAccess, Visitor,
};

use super::tree::{Entry, Node, Seg, Spot, Value};

/// The key that picks the variant of an enum written as a map.
const TAG: &str = "type";

/// Separates a message from its help text in [`de::Error::custom`] messages.
const HELP_MARK: &str = "\n\x1fhelp: ";

/// A deserialization error, with where it happened once that's known. The
/// details are boxed to keep `Result`s small.
#[derive(Debug, Clone)]
pub(crate) struct DeError(Box<DeErrorDetails>);

#[derive(Debug, Clone)]
pub(crate) struct DeErrorDetails {
    /// What's wrong, without the setting's name.
    pub message: String,
    pub help: Option<String>,
    /// The path to the setting.
    pub path: Option<Vec<Seg>>,
    /// A setting name to add to the path, for missing settings.
    pub missing: Option<String>,
    pub spot: Option<Spot>,
}

impl std::ops::Deref for DeError {
    type Target = DeErrorDetails;
    fn deref(&self) -> &DeErrorDetails {
        &self.0
    }
}

impl std::ops::DerefMut for DeError {
    fn deref_mut(&mut self) -> &mut DeErrorDetails {
        &mut self.0
    }
}

impl DeError {
    pub fn new(message: impl Into<String>) -> DeError {
        DeError(Box::new(DeErrorDetails {
            message: message.into(),
            help: None,
            path: None,
            missing: None,
            spot: None,
        }))
    }

    pub fn with_help(mut self, help: impl Into<String>) -> DeError {
        self.help = Some(help.into());
        self
    }

    /// Record where the error happened, unless something closer to it
    /// already did.
    pub fn locate(mut self, spot: Spot, path: &[Seg]) -> DeError {
        if self.spot.is_none() {
            self.spot = Some(spot);
        }
        if self.path.is_none() {
            self.path = Some(path.to_vec());
        }
        self
    }

    /// The full path to the setting, including a missing setting's name.
    pub fn full_path(&self) -> Vec<Seg> {
        let mut path = self.path.clone().unwrap_or_default();
        if let Some(name) = &self.missing {
            path.push(Seg::Key(name.clone()));
        }
        path
    }
}

impl fmt::Display for DeError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DeError {}

/// An error with a help line, for use in `Deserialize` impls.
pub(crate) fn error_with_help<E: de::Error>(message: &str, help: &str) -> E {
    E::custom(format!("{message}{HELP_MARK}{help}"))
}

impl de::Error for DeError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        let msg = msg.to_string();
        match msg.split_once(HELP_MARK) {
            Some((message, help)) => DeError::new(message).with_help(help),
            None => DeError::new(msg),
        }
    }

    fn invalid_type(unexp: Unexpected, exp: &dyn de::Expected) -> Self {
        DeError::new(format!("expected {exp}, found {}", describe(&unexp)))
    }

    fn invalid_value(unexp: Unexpected, exp: &dyn de::Expected) -> Self {
        DeError::new(format!("{} isn't allowed here", describe(&unexp)))
            .with_help(format!("expected {exp}"))
    }

    fn invalid_length(len: usize, exp: &dyn de::Expected) -> Self {
        DeError::new(format!("expected {exp}, found {len} items"))
    }

    fn unknown_variant(variant: &str, expected: &'static [&'static str]) -> Self {
        DeError::new(format!("unknown value `{variant}`")).with_help(allowed(
            "allowed values",
            variant,
            expected,
        ))
    }

    fn unknown_field(field: &str, expected: &'static [&'static str]) -> Self {
        DeError::new(format!("unknown setting `{field}`")).with_help(allowed(
            "settings allowed here",
            field,
            expected,
        ))
    }

    fn missing_field(field: &'static str) -> Self {
        let mut e = DeError::new(format!("missing setting `{field}`"));
        e.missing = Some(field.to_string());
        e
    }

    fn duplicate_field(field: &'static str) -> Self {
        DeError::new(format!("`{field}` is set twice"))
    }
}

/// "allowed values: a, b, c (did you mean `b`?)"
pub(crate) fn allowed(what: &str, got: &str, expected: &[&str]) -> String {
    if expected.is_empty() {
        return "nothing can be set here".to_string();
    }
    let list = expected
        .iter()
        .map(|e| format!("`{e}`"))
        .collect::<Vec<_>>()
        .join(", ");
    match did_you_mean(got, expected.iter().copied()) {
        Some(close) => format!("{what}: {list}. Did you mean `{close}`?"),
        None => format!("{what}: {list}"),
    }
}

/// The closest of `candidates` to `got`, if it's close enough to be a typo.
pub(crate) fn did_you_mean<'a>(
    got: &str,
    candidates: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    let got_lower = got.to_lowercase();
    candidates
        .map(|c| (edit_distance(&got_lower, &c.to_lowercase()), c))
        .filter(|(d, c)| {
            let len = c.chars().count();
            *d < len && *d <= (len / 3).max(1)
        })
        .min_by_key(|(d, _)| *d)
        .map(|(_, c)| c)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut row = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            row[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(row[j] + 1);
        }
        prev = row;
    }
    prev[b.len()]
}

fn describe(unexp: &Unexpected) -> String {
    match unexp {
        Unexpected::Str(s) => format!("`{s}`"),
        Unexpected::Bool(b) => format!("`{b}`"),
        Unexpected::Signed(i) => format!("`{i}`"),
        Unexpected::Unsigned(u) => format!("`{u}`"),
        Unexpected::Float(f) => format!("`{f}`"),
        Unexpected::Char(c) => format!("`{c}`"),
        Unexpected::Unit => "nothing".to_string(),
        Unexpected::Seq => "a list".to_string(),
        Unexpected::Map => "a map".to_string(),
        other => other.to_string(),
    }
}

/// Deserialize a value from the root of a tree.
pub(crate) fn from_node<T: DeserializeOwned>(node: &Node) -> Result<T, DeError> {
    T::deserialize(NodeDe::new(node, Vec::new(), node.spot))
}

pub(crate) struct NodeDe<'a> {
    node: &'a Node,
    path: Vec<Seg>,
    /// Where to point for errors about this node as a whole.
    anchor: Spot,
    /// A key to leave out of a map (the `type` key of an enum).
    skip: Option<&'static str>,
}

impl<'a> NodeDe<'a> {
    fn new(node: &'a Node, path: Vec<Seg>, anchor: Spot) -> NodeDe<'a> {
        NodeDe {
            node,
            path,
            anchor,
            skip: None,
        }
    }

    fn unexpected(&self) -> Unexpected<'a> {
        match &self.node.value {
            Value::Null => Unexpected::Unit,
            Value::Bool(b) => Unexpected::Bool(*b),
            Value::Int(i) => Unexpected::Signed(*i),
            Value::Float(f) => Unexpected::Float(*f),
            Value::Str(s) => Unexpected::Str(s),
            Value::Seq(_) => Unexpected::Seq,
            Value::Map(_) => Unexpected::Map,
        }
    }

    fn wrong_type(&self, expected: &str) -> DeError {
        DeError::new(format!(
            "expected {expected}, found {}",
            describe(&self.unexpected())
        ))
        .locate(self.anchor, &self.path)
    }

    /// A scalar's text: strings as they are, numbers and booleans as written.
    fn text(&self) -> Option<String> {
        match &self.node.value {
            Value::Str(s) => Some(s.clone()),
            Value::Bool(b) => Some(self.node.raw.clone().unwrap_or_else(|| b.to_string())),
            Value::Int(i) => Some(self.node.raw.clone().unwrap_or_else(|| i.to_string())),
            Value::Float(f) => Some(self.node.raw.clone().unwrap_or_else(|| f.to_string())),
            Value::Null | Value::Seq(_) | Value::Map(_) => None,
        }
    }

    fn map_access(&self, entries: &'a indexmap::IndexMap<String, Entry>) -> MapDe<'a> {
        MapDe {
            iter: entries.iter(),
            current: None,
            path: self.path.clone(),
            skip: self.skip,
        }
    }

    fn seq_access(&self, items: &'a [Node]) -> SeqDe<'a> {
        SeqDe {
            iter: items.iter().enumerate(),
            path: self.path.clone(),
        }
    }
}

macro_rules! integer {
    ($($method:ident)*) => {$(
        fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
            let (anchor, path) = (self.anchor, self.path.clone());
            match &self.node.value {
                Value::Int(i) => visitor.visit_i64(*i),
                _ => Err(self.wrong_type("a whole number")),
            }
            .map_err(|e| e.locate(anchor, &path))
        }
    )*};
}

impl<'de> Deserializer<'de> for NodeDe<'_> {
    type Error = DeError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        let (anchor, path) = (self.anchor, self.path.clone());
        match &self.node.value {
            Value::Null => visitor.visit_unit(),
            Value::Bool(b) => visitor.visit_bool(*b),
            Value::Int(i) => visitor.visit_i64(*i),
            Value::Float(f) => visitor.visit_f64(*f),
            Value::Str(s) => visitor.visit_str(s),
            Value::Seq(items) => visitor.visit_seq(self.seq_access(items)),
            Value::Map(entries) => visitor.visit_map(self.map_access(entries)),
        }
        .map_err(|e| e.locate(anchor, &path))
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        let (anchor, path) = (self.anchor, self.path.clone());
        match &self.node.value {
            Value::Bool(b) => visitor.visit_bool(*b),
            _ => Err(self.wrong_type("`true` or `false`")),
        }
        .map_err(|e| e.locate(anchor, &path))
    }

    integer!(
        deserialize_i8 deserialize_i16 deserialize_i32 deserialize_i64 deserialize_i128
        deserialize_u8 deserialize_u16 deserialize_u32 deserialize_u64 deserialize_u128
    );

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.deserialize_f64(visitor)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        let (anchor, path) = (self.anchor, self.path.clone());
        match &self.node.value {
            Value::Int(i) => visitor.visit_i64(*i),
            Value::Float(f) => visitor.visit_f64(*f),
            _ => Err(self.wrong_type("a number")),
        }
        .map_err(|e| e.locate(anchor, &path))
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.deserialize_str(visitor)
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        let (anchor, path) = (self.anchor, self.path.clone());
        match self.text() {
            Some(text) => visitor.visit_str(&text),
            None => Err(self.wrong_type("text")),
        }
        .map_err(|e| e.locate(anchor, &path))
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.deserialize_str(visitor)
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.deserialize_str(visitor)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, DeError> {
        Err(self.wrong_type("text"))
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, DeError> {
        Err(self.wrong_type("text"))
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        match &self.node.value {
            Value::Null => visitor.visit_none(),
            _ => visitor.visit_some(self),
        }
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        match &self.node.value {
            Value::Null => visitor.visit_unit(),
            _ => Err(self.wrong_type("nothing")),
        }
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        self.deserialize_unit(visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        let (anchor, path) = (self.anchor, self.path.clone());
        match &self.node.value {
            Value::Seq(items) => visitor.visit_seq(self.seq_access(items)),
            _ => Err(self.wrong_type("a list")),
        }
        .map_err(|e| e.locate(anchor, &path))
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        let (anchor, path) = (self.anchor, self.path.clone());
        match &self.node.value {
            Value::Map(entries) => visitor.visit_map(self.map_access(entries)),
            _ => Err(self.wrong_type("a map")),
        }
        .map_err(|e| e.locate(anchor, &path))
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DeError> {
        let (anchor, path) = (self.anchor, self.path.clone());
        match &self.node.value {
            Value::Map(entries) => visitor.visit_map(self.map_access(entries)),
            _ => Err(self.wrong_type("a map of settings")),
        }
        .map_err(|e| e.locate(anchor, &path))
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DeError> {
        let (anchor, path) = (self.anchor, self.path.clone());
        let result =
            match &self.node.value {
                Value::Str(_) | Value::Bool(_) | Value::Int(_) | Value::Float(_) => {
                    let name = self.text().unwrap_or_default();
                    visitor.visit_enum(NamedVariant {
                        name,
                        spot: self.anchor,
                        path: self.path.clone(),
                    })
                }
                Value::Map(entries) => match entries.get(TAG) {
                    Some(tag) => {
                        let mut tag_path = self.path.clone();
                        tag_path.push(Seg::Key(TAG.to_string()));
                        let tag_de = NodeDe::new(
                            &tag.value,
                            tag_path.clone(),
                            tag.value.anchor(Some(tag.key_spot)),
                        );
                        let name = tag_de
                            .text()
                            .ok_or_else(|| tag_de.wrong_type("a type name"))?;
                        visitor.visit_enum(TaggedVariant {
                            name,
                            tag_spot: tag.value.anchor(Some(tag.key_spot)),
                            tag_path,
                            content: NodeDe {
                                skip: Some(TAG),
                                ..self
                            },
                        })
                    }
                    None => Err(DeError::new(format!("missing setting `{TAG}`"))
                        .with_help(allowed("allowed types", "", variants))),
                },
                _ => Err(self.wrong_type("a name, or a map with a `type`")),
            };
        result.map_err(|e| e.locate(anchor, &path))
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_unit()
    }
}

struct MapDe<'a> {
    iter: indexmap::map::Iter<'a, String, Entry>,
    current: Option<(&'a String, &'a Entry)>,
    path: Vec<Seg>,
    skip: Option<&'static str>,
}

impl MapDe<'_> {
    fn child_path(&self, key: &str) -> Vec<Seg> {
        let mut path = self.path.clone();
        path.push(Seg::Key(key.to_string()));
        path
    }
}

impl<'de> MapAccess<'de> for MapDe<'_> {
    type Error = DeError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, DeError> {
        for (key, entry) in self.iter.by_ref() {
            if self.skip == Some(key.as_str()) {
                continue;
            }
            self.current = Some((key, entry));
            let path = {
                let mut p = self.path.clone();
                p.push(Seg::Key(key.clone()));
                p
            };
            let key_de: de::value::StrDeserializer<DeError> = key.as_str().into_deserializer();
            return seed
                .deserialize(key_de)
                .map(Some)
                .map_err(|e| e.locate(entry.key_spot, &path));
        }
        Ok(None)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, DeError> {
        let (key, entry) = self
            .current
            .take()
            .ok_or_else(|| DeError::new("a value was read without its key"))?;
        let path = self.child_path(key);
        let anchor = entry.value.anchor(Some(entry.key_spot));
        seed.deserialize(NodeDe::new(&entry.value, path.clone(), anchor))
            .map_err(|e| e.locate(anchor, &path))
    }
}

struct SeqDe<'a> {
    iter: std::iter::Enumerate<std::slice::Iter<'a, Node>>,
    path: Vec<Seg>,
}

impl<'de> SeqAccess<'de> for SeqDe<'_> {
    type Error = DeError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, DeError> {
        let Some((index, node)) = self.iter.next() else {
            return Ok(None);
        };
        let mut path = self.path.clone();
        path.push(Seg::Index(index));
        let anchor = node.anchor(None);
        seed.deserialize(NodeDe::new(node, path.clone(), anchor))
            .map(Some)
            .map_err(|e| e.locate(anchor, &path))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.iter.len())
    }
}

/// An enum written as just its variant's name, like `top-level`.
struct NamedVariant {
    name: String,
    spot: Spot,
    path: Vec<Seg>,
}

impl<'de> EnumAccess<'de> for NamedVariant {
    type Error = DeError;
    type Variant = UnitOnly;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, UnitOnly), DeError> {
        let name_de: de::value::StrDeserializer<DeError> = self.name.as_str().into_deserializer();
        let value = seed
            .deserialize(name_de)
            .map_err(|e| e.locate(self.spot, &self.path))?;
        Ok((value, UnitOnly))
    }
}

struct UnitOnly;

impl<'de> VariantAccess<'de> for UnitOnly {
    type Error = DeError;

    fn unit_variant(self) -> Result<(), DeError> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, _seed: T) -> Result<T::Value, DeError> {
        Err(DeError::new("expected a map of settings with a `type`"))
    }

    fn tuple_variant<V: Visitor<'de>>(self, _len: usize, _visitor: V) -> Result<V::Value, DeError> {
        Err(DeError::new("expected a map of settings with a `type`"))
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        _visitor: V,
    ) -> Result<V::Value, DeError> {
        Err(DeError::new("expected a map of settings with a `type`"))
    }
}

/// An enum written as a map, with its variant picked by the `type` key.
struct TaggedVariant<'a> {
    name: String,
    tag_spot: Spot,
    tag_path: Vec<Seg>,
    /// The map, without its `type` key.
    content: NodeDe<'a>,
}

impl<'de, 'a> EnumAccess<'de> for TaggedVariant<'a> {
    type Error = DeError;
    type Variant = NodeDe<'a>;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, NodeDe<'a>), DeError> {
        let name_de: de::value::StrDeserializer<DeError> = self.name.as_str().into_deserializer();
        let value = seed
            .deserialize(name_de)
            .map_err(|e| e.locate(self.tag_spot, &self.tag_path))?;
        Ok((value, self.content))
    }
}

impl<'de> VariantAccess<'de> for NodeDe<'_> {
    type Error = DeError;

    fn unit_variant(self) -> Result<(), DeError> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, DeError> {
        seed.deserialize(self)
    }

    fn tuple_variant<V: Visitor<'de>>(self, _len: usize, visitor: V) -> Result<V::Value, DeError> {
        self.deserialize_seq(visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DeError> {
        self.deserialize_struct("", fields, visitor)
    }
}
