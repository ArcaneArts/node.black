//! What happened at Tidewater, one file for each kind of thing.
//!
//! To add a kind: write a file with a `write` in it, and name it in [`write`]
//! below with the kind of node it needs. While no driver brings that kind, the
//! part is left out, and nothing else notices.

mod calendar;
mod chat;
mod files;
pub mod people;
mod places;
mod repository;
mod texts;
mod traces;

use crate::script::Script;

/// The text of a file in `content`.
macro_rules! content {
    ($name:literal) => {
        include_str!(concat!("../../content/", $name))
    };
}
use content;

/// A kind of node, and what writes down everything about it.
type Part = (&'static str, fn(&mut Script));

/// Writes down everything that happened.
pub fn write(script: &mut Script) {
    people::write(script);
    places::write(script);
    texts::write(script);
    let parts: [Part; 5] = [
        ("file", files::write),
        ("channel", chat::write),
        ("calendar", calendar::write),
        ("repository", repository::write),
        // Last, because it is about what the others made.
        ("file", traces::write),
    ];
    for (kind, write) in parts {
        if script.has(kind) {
            write(script);
        }
    }
}
