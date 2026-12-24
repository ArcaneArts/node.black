//! The contract between node.black and the drivers that add kinds of node.
//!
//! A driver is asked questions and returns answers. It never writes anything
//! itself: it returns an [`Outcome`], and the core checks it and saves all of
//! it or none of it. That is what lets the core provide access, history, undo,
//! sync, logs and storage use for kinds of node it knows nothing about.
//!
//! `docs/DRIVERS.md` explains the reasoning. `drivers/example-calendar` is the
//! one to copy.

mod content;
mod cx;
mod error;
mod manifest;
mod outcome;
mod report;

pub use async_trait::async_trait;
pub use content::*;
pub use cx::*;
pub use error::*;
pub use manifest::*;
pub use outcome::*;
pub use report::*;
pub use serde_json::{Value, json};

/// The version of this contract. It stays 0, and may change freely, until
/// drivers for files, records and repositories have all been built on it.
pub const CONTRACT: u32 = 0;

/// The named values of a record, an action's input or an activity.
pub type Fields = serde_json::Map<String, Value>;

/// Milliseconds since 1970, UTC.
pub type Time = i64;

/// Adds one or more kinds of node.
///
/// Only [`manifest`](Driver::manifest) is required. Everything else has a
/// default that suits a kind which does not need it.
///
/// Rules the core relies on, checked by `nbk-driver-test`:
///
/// - Nothing is kept in `self` between calls. State belongs in records.
/// - The same call with the same [`Cx`] gives the same answer. Take the time
///   from [`Cx::now`] and new IDs from [`Cx::new_id`].
/// - Bad input is an [`Error`], never a panic.
#[async_trait]
pub trait Driver: Send + Sync + 'static {
    /// What this driver adds. Must not change while the program runs.
    fn manifest(&self) -> Manifest;

    /// Someone made a new node of one of this driver's kinds.
    async fn create(&self, _cx: &Cx, _input: Fields) -> Result<Outcome> {
        Ok(Outcome::default())
    }

    /// Someone used an action from the manifest. Their level has been checked.
    async fn act(&self, _cx: &Cx, call: &Call) -> Result<Outcome> {
        Err(Error::unsupported(format!("action {}", call.action)))
    }

    /// Work that happens with nobody looking. `memo` is whatever the last run
    /// left in [`Outcome::memo`], or null the first time.
    async fn run(&self, _cx: &Cx, runner: &str, _memo: Value) -> Result<Outcome> {
        Err(Error::unsupported(format!("runner {runner}")))
    }

    /// A last look at a change before it is saved, whoever made it: an action,
    /// a form, or a device that was offline. Field types are already checked.
    /// `after` is the record as it would be, or `None` if it is being removed.
    async fn check(&self, _cx: &Cx, _kind: &str, _after: Option<&Record>) -> Result<()> {
        Ok(())
    }

    /// Turn a record into the file that stands for it on disk.
    async fn export(&self, _cx: &Cx, _record: &Record) -> Result<File> {
        Err(Error::unsupported("export"))
    }

    /// A file for this node was added or edited on disk. `existing` is the
    /// record the file came from, if there is one.
    async fn import(&self, _cx: &Cx, _file: &File, _existing: Option<&Record>) -> Result<Outcome> {
        Err(Error::unsupported("import"))
    }

    /// The text worth finding in one item. The core decides when to ask, and
    /// uses the same answer for search now and embeddings later.
    async fn scrape(&self, _cx: &Cx, _item: &Item) -> Result<Vec<Piece>> {
        Ok(Vec::new())
    }

    /// Numbers only this driver knows, such as unread messages. Bytes and
    /// access counts are measured by the core and do not belong here.
    async fn stats(&self, _cx: &Cx) -> Result<Vec<Stat>> {
        Ok(Vec::new())
    }

    /// Whether this node is working.
    async fn health(&self, _cx: &Cx) -> Result<Health> {
        Ok(Health::Fine)
    }
}
