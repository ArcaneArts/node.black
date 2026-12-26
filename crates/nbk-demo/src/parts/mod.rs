//! What happened at Tidewater, one file for each kind of thing.
//!
//! To add a kind: write a file with a `write` in it, and name it in [`write`]
//! below with the kind of node it needs. While no driver brings that kind, the
//! part is left out, and nothing else notices.

mod applets;
mod automation;
mod calendar;
mod chat;
mod comments;
pub mod domain;
mod files;
mod formats;
mod forms;
mod looks;
pub mod mail;
pub mod nas;
mod notices;
pub mod people;
mod places;
mod repository;
mod tables;
mod texts;
mod traces;
pub mod vault;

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
    let parts: &[Part] = &[
        ("file", files::write),
        ("file", formats::write),
        ("file", looks::write),
        ("channel", chat::write),
        ("calendar", calendar::write),
        ("repository", repository::write),
        ("table", tables::write),
        ("form", forms::write),
        ("domain", domain::write),
        ("applet", applets::write),
        ("automation", automation::write),
        ("vault", vault::write),
        ("file", comments::write),
        // Last, because it is about what the others made.
        ("file", traces::write),
        ("file", notices::write),
    ];
    for &(kind, write) in parts {
        if script.has(kind) {
            write(script);
        }
    }
}
