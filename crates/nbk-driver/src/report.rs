use crate::{Fields, Record, Time};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Something to scrape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Item {
    /// The node's own contents, through [`Cx::contents`](crate::Cx::contents).
    Contents,
    /// One record.
    Record(Record),
}

/// Text worth finding. The core splits long text, indexes it, and applies the
/// node's access to every result, so a driver never has to.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Piece {
    /// What to show as the result's title.
    pub title: String,
    /// Plain text, with no markup. A form feed starts a new page, slide or sheet,
    /// and the line after it is what that is called. Then a result can say which
    /// one it is on.
    pub text: String,
    /// When it happened or was written, if that means something.
    pub when: Option<Time>,
    /// Extra facts to filter by, such as who an email is from.
    pub facts: Fields,
    /// Refs to nodes the text mentions. Fields that hold a node are found
    /// without this.
    pub links: Vec<String>,
}

/// A number only the driver knows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Stat {
    /// A permanent ID, such as `unread`.
    pub id: String,
    /// What people see.
    pub name: String,
    /// How many.
    pub count: u64,
}

/// Whether a node is working.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    /// Nothing to say.
    Fine,
    /// Busy with something that takes a while.
    Working {
        /// Such as `fetching mail`.
        what: String,
    },
    /// Needs attention.
    Stuck {
        /// What is wrong, written for the person who can fix it.
        why: String,
        /// The ID of an action that would fix it.
        fix: Option<String>,
    },
}
