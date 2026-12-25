//! Events as other calendars know them: `.ics`, RFC 5545.
//!
//! Between a file and our records stands a [`Sheet`]: all that a file says about
//! one event. Whatever we have no field for stays beside it, and goes back into
//! the file when it is written.

mod read;
mod write;
mod zone;

pub use read::{Found, read};
pub use write::{write, write_all};

use crate::series::Series;
use nbk_driver::Value;
use nbk_formats::component::{Component, Param, Property};
use serde_json::json;

/// Everything a file says about one event, with all times it was changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// What every calendar calls this event.
    pub uid: String,
    /// One part. Its keys are days as they are in the file.
    pub series: Series,
    pub private: bool,
    pub organizer: Option<Guest>,
    pub guests: Vec<Guest>,
    /// Guests who said something else about one time than about the rest.
    pub answers: Vec<(crate::series::Key, Guest)>,
    /// Minutes before it starts, for whoever has the file.
    pub reminders: Vec<i64>,
}

/// Somebody who was asked, or who asks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Guest {
    /// Their ID, if they have an account here.
    pub user: Option<String>,
    pub email: Option<String>,
    pub name: Option<String>,
    /// `yes`, `maybe` or `no`.
    pub answer: Option<String>,
    pub note: Option<String>,
    pub optional: bool,
    /// Parameters we have no place for.
    pub extra: Vec<Param>,
}

impl Guest {
    /// Whether this is the same person.
    pub fn is(&self, other: &Self) -> bool {
        let same = |a: &Option<String>, b: &Option<String>| a.is_some() && a == b;
        let address = |g: &Self| g.email.as_ref().map(|e| e.to_lowercase());
        same(&self.user, &other.user) || same(&address(self), &address(other))
    }
    /// What to call them, if all there is to know is on the list. Somebody here
    /// has a name of their own, which only the core knows.
    pub fn called(&self) -> &str {
        let known = self.name.as_ref().or(self.email.as_ref());
        known.map_or("somebody", String::as_str)
    }
}

/// The name of our own event in every other calendar, unless it came with one.
pub fn own_uid(part: &str, node: &str) -> String {
    format!("{part}.{node}@nbk")
}

/// Which properties have a field of their own. All others are kept as they are.
const OURS: [&str; 24] = [
    "UID",
    "DTSTAMP",
    "LAST-MODIFIED",
    "SEQUENCE",
    "DTSTART",
    "DTEND",
    "DURATION",
    "RRULE",
    "RDATE",
    "EXDATE",
    "RECURRENCE-ID",
    "SUMMARY",
    "LOCATION",
    "DESCRIPTION",
    "URL",
    "CATEGORIES",
    "TRANSP",
    "STATUS",
    "CLASS",
    "ORGANIZER",
    "ATTENDEE",
    "COLOR",
    "X-NBK-LINK",
    "METHOD",
];

/// What we keep of a file without understanding it, as a field.
fn keep(properties: Vec<Property>, components: Vec<Component>) -> Option<Value> {
    if properties.is_empty() && components.is_empty() {
        return None;
    }
    Some(json!({ "properties": properties, "components": components }))
}

/// The other way around. Somebody may have written anything there, so what makes
/// no sense is left out.
fn kept(extra: Option<&Value>) -> (Vec<Property>, Vec<Component>) {
    let of = |name: &str| {
        extra
            .and_then(|e| e.get(name))
            .cloned()
            .unwrap_or(json!([]))
    };
    let properties: Vec<Property> = serde_json::from_value(of("properties")).unwrap_or_default();
    let components = serde_json::from_value(of("components")).unwrap_or_default();
    let ours = |p: &Property| OURS.contains(&p.name.as_str());
    (
        properties.into_iter().filter(|p| !ours(p)).collect(),
        components,
    )
}
