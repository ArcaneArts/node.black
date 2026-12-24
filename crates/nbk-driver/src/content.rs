use crate::Fields;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One record inside a node, such as an event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Record {
    /// The type of record, from the manifest.
    pub kind: String,
    /// Unique inside the node.
    pub id: String,
    /// Its values.
    pub fields: Fields,
}

impl Record {
    /// A field's text, or an empty string.
    pub fn text(&self, field: &str) -> &str {
        self.fields
            .get(field)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
    }
    /// A field's number or time.
    pub fn number(&self, field: &str) -> Option<i64> {
        self.fields.get(field).and_then(|v| v.as_i64())
    }
}

/// Which records to fetch. Sorted by `by` and then by ID, or by ID alone.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Query {
    /// The type of record.
    pub kind: String,
    /// An indexed field to filter and sort by.
    pub by: Option<String>,
    /// The lowest value of `by`, included.
    pub from: Option<i64>,
    /// The highest value of `by`, not included.
    pub to: Option<i64>,
    /// Skip everything up to and including this place. For the next page, use
    /// the [`place`](Query::place) of the last record on this one.
    pub after: Option<Place>,
    /// How many at most.
    pub limit: usize,
}

/// Where a record stood in sorted results. It stays valid when that record is
/// changed or removed, so reading page by page never starts over, and never
/// skips or repeats a record that stayed where it was.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize, JsonSchema,
)]
pub struct Place {
    /// The value of the field the results are sorted by, if there is one.
    pub value: Option<i64>,
    /// The record's ID.
    pub id: String,
}

impl Query {
    /// Where a record stands in the results of this query.
    pub fn place(&self, record: &Record) -> Place {
        Place {
            value: self.by.as_ref().and_then(|by| record.number(by)),
            id: record.id.clone(),
        }
    }
}

/// A file as it is, or would be, on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct File {
    /// Its name, with the ending.
    pub name: String,
    /// Its contents.
    pub bytes: Vec<u8>,
}

/// Saved bytes. Returned by [`Cx::put_blob`](crate::Cx::put_blob).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Blob {
    /// The hash of the contents.
    pub id: String,
    /// How big it is.
    pub bytes: u64,
}
