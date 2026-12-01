//! A YAML tree that remembers where every value came from: which file, and
//! where in it. Config layers are parsed into trees, merged, and then turned
//! into [`Config`](super::Config). Because each value keeps its origin after
//! merging, errors can point at the file and line that set it.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use indexmap::IndexMap;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};
use serde_saphyr::{Location, Spanned};

/// Identifies a [`SourceFile`] in [`Sources`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceId(usize);

/// Some YAML text that config values were read from.
#[derive(Clone, Debug)]
pub struct SourceFile {
    /// How the source is named in error messages.
    pub name: String,
    /// The file it was read from, if any. Relative paths in it are relative
    /// to this file's folder.
    pub path: Option<PathBuf>,
    pub text: Arc<str>,
}

/// Every source that values in a tree came from.
#[derive(Clone, Debug, Default)]
pub struct Sources {
    files: Vec<SourceFile>,
}

impl Sources {
    pub fn add(&mut self, file: SourceFile) -> SourceId {
        self.files.push(file);
        SourceId(self.files.len() - 1)
    }

    pub fn get(&self, id: SourceId) -> Option<&SourceFile> {
        self.files.get(id.0)
    }

    /// Every source, in the order they were added.
    pub fn iter(&self) -> impl Iterator<Item = &SourceFile> {
        self.files.iter()
    }
}

/// Where a value is: a byte range in a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub source: SourceId,
    pub offset: usize,
    pub len: usize,
}

/// A YAML value with its location.
#[derive(Clone, Debug)]
pub struct Node {
    pub value: Value,
    pub spot: Spot,
    /// The text of a number or boolean as written, so it can be read as text.
    pub raw: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Seq(Vec<Node>),
    Map(IndexMap<String, Entry>),
}

/// A map entry: the value, plus where its key is.
#[derive(Clone, Debug)]
pub struct Entry {
    pub key_spot: Spot,
    pub value: Node,
}

/// One step in the path to a setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seg {
    Key(String),
    Index(usize),
}

/// Write a path as `databases.projects.views[0].name`.
pub fn format_path(path: &[Seg]) -> String {
    let mut out = String::new();
    for seg in path {
        match seg {
            Seg::Key(k) => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(k);
            }
            Seg::Index(i) => out.push_str(&format!("[{i}]")),
        }
    }
    out
}

impl Node {
    pub fn new(value: Value, spot: Spot) -> Node {
        Node {
            value,
            spot,
            raw: None,
        }
    }

    pub fn empty_map(spot: Spot) -> Node {
        Node::new(Value::Map(IndexMap::new()), spot)
    }

    pub fn is_map(&self) -> bool {
        matches!(self.value, Value::Map(_))
    }

    pub fn as_str(&self) -> Option<&str> {
        match &self.value {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_map(&self) -> Option<&IndexMap<String, Entry>> {
        match &self.value {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_map_mut(&mut self) -> Option<&mut IndexMap<String, Entry>> {
        match &mut self.value {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_seq_mut(&mut self) -> Option<&mut Vec<Node>> {
        match &mut self.value {
            Value::Seq(s) => Some(s),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Node> {
        self.as_map()?.get(key).map(|e| &e.value)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Node> {
        self.as_map_mut()?.get_mut(key).map(|e| &mut e.value)
    }

    /// The node at a path of keys.
    pub fn at(&self, keys: &[&str]) -> Option<&Node> {
        keys.iter().try_fold(self, |node, key| node.get(key))
    }

    pub fn at_mut(&mut self, keys: &[&str]) -> Option<&mut Node> {
        keys.iter().try_fold(self, |node, key| node.get_mut(key))
    }

    /// Merge `over` into this node. Maps are merged key by key; anything
    /// else, lists included, is replaced.
    pub fn merge(&mut self, over: Node) {
        let Node { value, spot, raw } = over;
        match (&mut self.value, value) {
            (Value::Map(base), Value::Map(over)) => {
                for (key, entry) in over {
                    match base.get_mut(&key) {
                        Some(existing) => {
                            existing.key_spot = entry.key_spot;
                            existing.value.merge(entry.value);
                        }
                        None => {
                            base.insert(key, entry);
                        }
                    }
                }
            }
            (slot, value) => {
                *slot = value;
                self.raw = raw;
            }
        }
        self.spot = spot;
    }

    /// Fill in settings this node doesn't have from `defaults`. Maps are
    /// filled key by key, and the node's own keys stay first. Anything the
    /// node sets itself, lists included, is kept.
    pub fn fill_from(&mut self, defaults: &Node) {
        let (Value::Map(own), Value::Map(fallback)) = (&mut self.value, &defaults.value) else {
            return;
        };
        for (key, entry) in fallback {
            match own.get_mut(key) {
                Some(existing) => existing.value.fill_from(&entry.value),
                None => {
                    own.insert(key.clone(), entry.clone());
                }
            }
        }
    }

    /// The best place to point at for an error at `path`: the value at that
    /// path if it's a scalar, otherwise the key that holds it. If the path
    /// doesn't exist, the deepest part of it that does.
    pub fn spot_for(&self, path: &[Seg]) -> Spot {
        let mut node = self;
        let mut key_spot = None;
        for seg in path {
            let next = match (seg, &node.value) {
                (Seg::Key(k), Value::Map(m)) => m.get(k).map(|e| (e.key_spot, &e.value)),
                (Seg::Index(i), Value::Seq(s)) => s.get(*i).map(|n| (n.spot, n)),
                _ => None,
            };
            match next {
                Some((spot, child)) => {
                    key_spot = Some(spot);
                    node = child;
                }
                None => break,
            }
        }
        node.anchor(key_spot)
    }

    /// Where to point at this node: its own text for a scalar, otherwise
    /// the key it's under.
    pub(crate) fn anchor(&self, key_spot: Option<Spot>) -> Spot {
        let scalar = !matches!(self.value, Value::Seq(_) | Value::Map(_));
        if scalar && self.spot.len > 0 {
            self.spot
        } else {
            key_spot.unwrap_or(self.spot)
        }
    }
}

impl Serialize for Node {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.value {
            Value::Null => serializer.serialize_unit(),
            Value::Bool(b) => serializer.serialize_bool(*b),
            Value::Int(i) => serializer.serialize_i64(*i),
            Value::Float(f) => serializer.serialize_f64(*f),
            Value::Str(s) => serializer.serialize_str(s),
            Value::Seq(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Value::Map(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (key, entry) in entries {
                    map.serialize_entry(key, &entry.value)?;
                }
                map.end()
            }
        }
    }
}

/// A YAML syntax error: what's wrong, and the byte offset where.
#[derive(Clone, Debug)]
pub struct SyntaxError {
    pub message: String,
    pub offset: usize,
}

/// Parse YAML text into a tree. `base` is added to every offset, for text
/// that is part of a longer source (like the value in `--set key=value`).
pub fn parse(text: &str, source: SourceId, base: usize) -> Result<Node, SyntaxError> {
    let options = serde_saphyr::options! {
        strict_booleans: true,
        with_snippet: false,
    };
    let raw: Spanned<Raw> = serde_saphyr::from_str_with_options(text, options).map_err(|e| {
        let offset = e
            .location()
            .map_or(0, |loc| offset_of(&loc, text))
            .min(text.len());
        SyntaxError {
            message: clean_message(&e.to_string()),
            offset: base + offset,
        }
    })?;
    Ok(convert(raw, text, source, base))
}

/// Tidy a serde-saphyr message: the location is shown separately, and some
/// messages include advice for programmers.
fn clean_message(message: &str) -> String {
    let mut message = message.trim().trim_start_matches("error: ");
    if let Some((prefix, rest)) = message.split_once(": ")
        && prefix.starts_with("line ")
    {
        message = rest;
    }
    message = message.lines().next().unwrap_or(message).trim();
    if let Some(pos) = message.rfind(" at line ") {
        message = &message[..pos];
    }
    if let Some(rest) = message.strip_prefix("duplicate mapping key: ") {
        let key = rest.split(", set ").next().unwrap_or(rest);
        return format!("`{key}` is set twice");
    }
    message.to_string()
}

/// The byte offset of a location in the text.
fn offset_of(loc: &Location, text: &str) -> usize {
    if let Some(offset) = loc.span().byte_offset() {
        return usize::try_from(offset).unwrap_or(text.len());
    }
    // Fall back to counting lines and columns (both 1-based, columns in chars).
    let line = usize::try_from(loc.line()).unwrap_or(1).max(1);
    let column = usize::try_from(loc.column()).unwrap_or(1).max(1);
    let line_start: usize = text
        .split_inclusive('\n')
        .take(line - 1)
        .map(str::len)
        .sum();
    let rest = &text[line_start.min(text.len())..];
    let in_line = rest
        .char_indices()
        .nth(column - 1)
        .map_or(rest.len(), |(i, _)| i);
    line_start + in_line
}

fn spot(loc: &Location, text: &str, source: SourceId, base: usize) -> Spot {
    let offset = offset_of(loc, text).min(text.len());
    let len = loc
        .span()
        .byte_len()
        .and_then(|l| usize::try_from(l).ok())
        .unwrap_or(0)
        .min(text.len() - offset);
    Spot {
        source,
        offset: base + offset,
        len,
    }
}

fn convert(raw: Spanned<Raw>, text: &str, source: SourceId, base: usize) -> Node {
    let spot = spot(&raw.referenced, text, source, base);
    let raw_text = || {
        let start = spot.offset - base;
        text.get(start..start + spot.len).map(str::to_string)
    };
    match raw.value {
        Raw::Null => Node::new(Value::Null, spot),
        Raw::Bool(b) => Node {
            raw: raw_text(),
            ..Node::new(Value::Bool(b), spot)
        },
        Raw::Int(i) => Node {
            raw: raw_text(),
            ..Node::new(Value::Int(i), spot)
        },
        Raw::Float(f) => Node {
            raw: raw_text(),
            ..Node::new(Value::Float(f), spot)
        },
        Raw::Str(s) => Node::new(Value::Str(s), spot),
        Raw::Seq(items) => Node::new(
            Value::Seq(
                items
                    .into_iter()
                    .map(|i| convert(i, text, source, base))
                    .collect(),
            ),
            spot,
        ),
        Raw::Map(entries) => {
            let mut map = IndexMap::with_capacity(entries.len());
            for (key, value) in entries {
                let key_spot = self::spot(&key.referenced, text, source, base);
                map.insert(
                    key.value,
                    Entry {
                        key_spot,
                        value: convert(value, text, source, base),
                    },
                );
            }
            Node::new(Value::Map(map), spot)
        }
    }
}

/// What serde-saphyr reads YAML into, before it's turned into [`Node`]s.
enum Raw {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Seq(Vec<Spanned<Raw>>),
    Map(Vec<(Spanned<String>, Spanned<Raw>)>),
}

impl<'de> Deserialize<'de> for Raw {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(RawVisitor)
    }
}

struct RawVisitor;

impl<'de> Visitor<'de> for RawVisitor {
    type Value = Raw;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any YAML value")
    }

    fn visit_unit<E>(self) -> Result<Raw, E> {
        Ok(Raw::Null)
    }

    fn visit_none<E>(self) -> Result<Raw, E> {
        Ok(Raw::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Raw, D::Error> {
        d.deserialize_any(RawVisitor)
    }

    fn visit_bool<E>(self, v: bool) -> Result<Raw, E> {
        Ok(Raw::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Raw, E> {
        Ok(Raw::Int(v))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Raw, E> {
        Ok(match i64::try_from(v) {
            Ok(i) => Raw::Int(i),
            Err(_) => Raw::Float(v as f64),
        })
    }

    fn visit_i128<E>(self, v: i128) -> Result<Raw, E> {
        Ok(match i64::try_from(v) {
            Ok(i) => Raw::Int(i),
            Err(_) => Raw::Float(v as f64),
        })
    }

    fn visit_u128<E>(self, v: u128) -> Result<Raw, E> {
        Ok(match i64::try_from(v) {
            Ok(i) => Raw::Int(i),
            Err(_) => Raw::Float(v as f64),
        })
    }

    fn visit_f64<E>(self, v: f64) -> Result<Raw, E> {
        Ok(Raw::Float(v))
    }

    fn visit_str<E>(self, v: &str) -> Result<Raw, E> {
        Ok(Raw::Str(v.to_string()))
    }

    fn visit_string<E>(self, v: String) -> Result<Raw, E> {
        Ok(Raw::Str(v))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Raw, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(Raw::Seq(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Raw, A::Error> {
        let mut entries = Vec::new();
        while let Some(entry) = map.next_entry()? {
            entries.push(entry);
        }
        Ok(Raw::Map(entries))
    }

    fn visit_bytes<E: de::Error>(self, _: &[u8]) -> Result<Raw, E> {
        Err(E::custom("binary values aren't supported"))
    }
}
