use crate::Fields;
use serde::{Deserialize, Serialize};

/// One record inside a node, such as an event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

/// Which records to fetch. Sorted by `by` if given, otherwise by ID.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Query {
    /// The type of record.
    pub kind: String,
    /// An indexed field to filter and sort by.
    pub by: Option<String>,
    /// The lowest value of `by`, included.
    pub from: Option<i64>,
    /// The highest value of `by`, not included.
    pub to: Option<i64>,
    /// Skip everything up to and including this record ID in the results.
    pub after: Option<String>,
    /// How many at most.
    pub limit: usize,
}

/// A file as it is, or would be, on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Its name, with the ending.
    pub name: String,
    /// Its contents.
    pub bytes: Vec<u8>,
}

/// Saved bytes. Returned by [`Cx::put_blob`](crate::Cx::put_blob).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    /// The hash of the contents.
    pub id: String,
    /// How big it is.
    pub bytes: u64,
}
