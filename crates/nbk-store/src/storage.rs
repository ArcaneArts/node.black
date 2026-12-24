use crate::types::*;
use crate::{Held, Result};
use nbk_driver::{Blob, Query, Record, Tally, Value};
use std::collections::BTreeMap;
use std::io::Read;

/// Everything the core asks of storage. The core uses this and nothing else, so
/// another database could take the place of the central file.
///
/// - A change is on disk before its function returns.
/// - After a change returns, everybody who reads sees it. If the central
///   database could not be told, [`Saved::shown`] says so.
/// - Whether someone may do something is not checked here. That is for the
///   core, before it calls.
/// - Every function waits for the disk. Call it from a thread that may wait.
pub trait Storage: Send + Sync {
    /// Makes a node.
    fn create(&self, create: Create) -> Result<Saved>;
    /// Saves what a driver returned.
    fn save(&self, save: Save) -> Result<Saved>;
    /// Moves or renames a node, or changes its settings, access or account.
    fn edit(&self, edit: Edit) -> Result<Saved>;
    /// Removes an empty node for good.
    fn delete(&self, delete: Delete) -> Result<Saved>;

    /// Stores a blob and holds it, until a change mentions it or [`Held`] is
    /// dropped. The label is what its bytes are counted under.
    fn put_blob(&self, label: &str, from: &mut dyn Read) -> Result<Held>;
    /// Reads a blob from the start. Damage is an error at the end.
    fn read_blob(&self, id: &str) -> Result<Box<dyn Read + Send>>;

    /// One node.
    fn entry(&self, node: &str) -> Result<Entry>;
    /// What is in a node, by name, starting after a name.
    fn children(&self, node: &str, after: Option<&str>, limit: usize) -> Result<Vec<Entry>>;
    /// The settings of a node, or null.
    fn settings(&self, node: &str) -> Result<Value>;
    /// Who was given access at this very node, by user.
    fn shares(&self, node: &str) -> Result<BTreeMap<String, Share>>;
    /// Every user, by node.
    fn accounts(&self) -> Result<BTreeMap<String, Account>>;
    /// Bytes in use by a node, by label. What is in its children is not in it.
    fn usage(&self, node: &str) -> Result<BTreeMap<String, Usage>>;
    /// The list of changes, starting after a number.
    fn changes(&self, after: i64, limit: usize) -> Result<Vec<Changed>>;

    /// A node's contents, or `None` if it has none yet.
    fn contents(&self, node: &str) -> Result<Seen<Option<Blob>>>;
    /// Every version of a node's contents, newest first.
    fn versions(&self, node: &str) -> Result<Vec<Version>>;
    /// What a runner left for its next run, or null.
    fn memo(&self, node: &str, runner: &str) -> Result<Value>;
    /// One record inside a node.
    fn record(&self, node: &str, kind: &str, id: &str) -> Result<Seen<Option<Record>>>;
    /// Several records inside a node. Fast if a field it tests or sorts by is
    /// indexed.
    fn records(&self, node: &str, query: &Query) -> Result<Seen<Vec<Record>>>;
    /// Counts the records a query finds, whatever its limit, for each value of
    /// a field or all together, and adds up other fields.
    fn tally(
        &self,
        node: &str,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Result<Seen<Vec<Tally>>>;
    /// Everything that happened to a record, newest first. Following it back
    /// from the record as it is now gives every earlier state, and the revision
    /// that set each field.
    fn history(&self, node: &str, kind: &str, id: &str) -> Result<Vec<Was>>;

    /// Notes that something was opened. This is not a change, and it is not as
    /// safe as one: it is written down with the next [`tidy`](Storage::tidy) at
    /// the latest, and lost if the program dies before that.
    fn opened(&self, opened: Opened);
    /// The activity list. Everything that was saved is in it.
    fn activity(&self, ask: &Ask) -> Result<Vec<Logged>>;
    /// The access log.
    fn openings(&self, ask: &Ask) -> Result<Vec<Opening>>;

    /// Small upkeep, for every minute or so: writes down who opened what, tries
    /// again what did not work before, and closes files nobody uses.
    fn tidy(&self) -> Result<()>;
    /// Removes blobs that nothing mentions, in no node and no version. Takes a
    /// while with many blobs, so once a day is enough. Everybody else can go on.
    fn clean_up(&self) -> Result<Cleaned>;
}
