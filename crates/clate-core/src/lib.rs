//! The core of clate: parsing Markdown list items with `key:: value`
//! attributes, writing edits back, the config format, and queries.
//!
//! This crate has no terminal or UI dependencies.

pub mod collection;
pub mod config;
pub mod dates;
pub mod discover;
pub mod dump;
pub mod fields;
pub mod inline;
pub mod model;
pub mod parser;
pub mod query;

pub mod writer;

pub use model::{Attr, Document, Heading, Item, Line, LineEnding};
