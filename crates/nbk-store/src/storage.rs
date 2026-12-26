use crate::types::*;
use crate::{Held, Result, Secret};
use nbk_driver::{Blob, Moved, Query, Record, Tally, Time, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;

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
    /// Makes several edits in one step: all of them, or none. The request ID of
    /// the first is that of all. Two edits of one node are both based on its
    /// revision before any of this.
    fn edit_all(&self, edits: Vec<Edit>) -> Result<Vec<Saved>>;
    /// Makes several nodes that have no records, in one step: all of them, or
    /// none. For what somebody else has a lot of, such as a folder on another
    /// server.
    fn create_all(&self, all: Vec<Create>) -> Result<Vec<Saved>>;
    /// Removes an empty node for good. Something in the trash still counts as
    /// in it, see [`all_children`](Storage::all_children).
    fn delete(&self, delete: Delete) -> Result<Saved>;

    /// Stores a blob and holds it, until a change mentions it or [`Held`] is
    /// dropped. The label is what its bytes are counted under.
    fn put_blob(&self, label: &str, from: &mut dyn Read) -> Result<Held>;
    /// A mark for contents that are somewhere else and that nobody has read, to
    /// save as the contents of a node. `what` says which they are: another version
    /// of them has to get another mark, and so has the same in another place.
    fn mark(&self, label: &str, what: &str, bytes: u64) -> Held;
    /// Notes where the bytes of one version of a node's contents are by now. That
    /// is no change: the node keeps its revision, and nobody is told.
    fn settle(&self, node: &str, rev: Rev, to: Settled) -> Result<()>;
    /// Reads a blob from the start. Damage is an error at the end.
    fn read_blob(&self, id: &str) -> Result<Box<dyn Read + Send>>;
    /// How many bytes a blob has.
    fn blob_size(&self, id: &str) -> Result<u64>;
    /// Reads a blob after so many bytes. Damage is not noticed.
    fn read_blob_from(&self, id: &str, from: u64) -> Result<Box<dyn Read + Send>>;

    /// One node.
    fn entry(&self, node: &str) -> Result<Entry>;
    /// What is in a node, sorted by [name key](nbk_core::name_key), starting
    /// after a name. Not what is in the trash.
    fn children(&self, node: &str, after: Option<&str>, limit: usize) -> Result<Vec<Entry>>;
    /// Everything in a node, also what is in the trash, sorted by ID, starting
    /// after one.
    fn all_children(&self, node: &str, after: Option<&str>, limit: usize) -> Result<Vec<Entry>>;
    /// The IDs of everything in a node that is of some kinds, sorted, starting
    /// after one. Also what is in the trash. However much else is in there, this
    /// does not read it.
    fn ids_in(
        &self,
        node: &str,
        kinds: &[&str],
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<String>>;
    /// What has this name in a node, or one with the same key.
    fn child(&self, node: &str, name: &str) -> Result<Option<Entry>>;
    /// What is in the trash, the last first, starting after the time and ID of
    /// one.
    fn trashed(&self, before: Option<(Time, String)>, limit: usize) -> Result<Vec<Entry>>;
    /// Every node of some kinds, wherever it is, by kind and then ID, starting
    /// after one. Not what is itself in the trash.
    fn of_kinds(
        &self,
        kinds: &[&str],
        after: Option<(&str, &str)>,
        limit: usize,
    ) -> Result<Vec<Entry>>;
    /// Every node that is limited to its own list of who has access.
    fn all_limited(&self) -> Result<Vec<String>>;
    /// Every node at which a user was given access.
    fn shared_with(&self, user: &str) -> Result<Vec<(String, Share)>>;
    /// The settings of a node, or null.
    fn settings(&self, node: &str) -> Result<Value>;
    /// Who was given access at this very node, by user.
    fn shares(&self, node: &str) -> Result<BTreeMap<String, Share>>;
    /// Every user, by node.
    fn accounts(&self) -> Result<BTreeMap<String, Account>>;
    /// Bytes in use by a node, by label. What is in its children is not in it.
    fn usage(&self, node: &str) -> Result<BTreeMap<String, Usage>>;
    /// Bytes in use by a node and everything below it. Always up to date, so it
    /// can be asked at every save.
    fn total(&self, node: &str) -> Result<Usage>;
    /// The list of changes, starting after a number.
    ///
    /// If an older copy of the central database was put back, the list is shorter
    /// than it was. Then [`change`](Storage::change) knows nothing of the last
    /// number somebody has seen, and they have to start over.
    fn changes(&self, after: i64, limit: usize) -> Result<Vec<Changed>>;
    /// The number of the last change there is, or 0.
    fn last_change(&self) -> Result<i64>;
    /// One entry of that list.
    fn change(&self, number: i64) -> Result<Option<Changed>>;
    /// The answer that a request for this node got when it was first saved.
    /// Nothing is saved by asking. For an action that reaches outside, ask
    /// before letting the driver do its work again.
    fn answered(&self, node: &str, request: &str) -> Result<Option<Saved>>;
    /// The changes of one node, newest first, starting before a number.
    fn changes_of(&self, node: &str, before: Option<i64>, limit: usize) -> Result<Vec<Changed>>;
    /// The changes that moved or renamed one node, newest first. Fast, however
    /// much else happened in it.
    fn moves(&self, node: &str) -> Result<Vec<Changed>>;
    /// What a user changed since a time, newest first. If `through` is given,
    /// only what they did through that app or AI.
    fn changes_by(
        &self,
        user: &str,
        through: Option<&str>,
        since: Time,
        limit: usize,
    ) -> Result<Vec<Changed>>;
    /// The numbers of the changes that a request made. Something that is saved in
    /// several parts gives each its own request, which is that of the whole, a
    /// `U+001F` and the name of the part. Those are found by the whole as well.
    fn changed_by_request(&self, request: &str) -> Result<Vec<i64>>;

    /// Keeps or forgets things that are in no node, all in one step.
    fn keep(&self, all: Vec<Keep>) -> Result<()>;
    /// One of those.
    fn kept(&self, kind: &str, key: &str) -> Result<Option<Kept>>;
    /// All of one sort that go with a node, or with none.
    fn kept_by(&self, kind: &str, owner: Option<&str>) -> Result<Vec<Kept>>;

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
    /// Says where the text of something points: the contents of a node, or one
    /// record. Replaces what was said before. Fields that hold a node, and links,
    /// are followed without being told.
    fn point(&self, from: &str, to: Vec<String>) -> Result<()>;
    /// Everything that points at a node or something in it, starting after one.
    fn pointing_at(
        &self,
        node: &str,
        after: Option<&Pointer>,
        limit: usize,
    ) -> Result<Vec<Pointer>>;

    /// Records of one type that changed since a revision: each one once, with
    /// its last change, the earliest first. Never ends in the middle of a
    /// revision, so the next question can start after the last one here.
    fn changed(&self, node: &str, kind: &str, after: Rev, limit: usize)
    -> Result<Seen<Vec<Moved>>>;
    /// Whether a node has this blob, now or in any version.
    fn mentions(&self, node: &str, blob: &str) -> Result<bool>;
    /// Everything that one revision of the inside of a node did, as the kind and
    /// ID of each record and what happened to it.
    fn changed_in(&self, node: &str, rev: Rev) -> Result<Vec<(String, String, Was)>>;
    /// Everything that happened to a record, newest first. Following it back
    /// from the record as it is now gives every earlier state, and the revision
    /// that set each field.
    fn history(&self, node: &str, kind: &str, id: &str) -> Result<Vec<Was>>;

    /// A password or key for another service, to use and not to show. Kept with
    /// [`To::Secret`].
    fn secret(&self, node: &str, name: &str) -> Result<Option<Secret>>;
    /// What the secrets of a node are called.
    fn secrets(&self, node: &str) -> Result<Vec<String>>;
    /// Seals something with the same key, for whoever keeps it in a record. It
    /// only opens for the same node and with the same words in `about`.
    fn seal(&self, node: &str, about: &str, secret: &Secret) -> Result<Vec<u8>>;
    /// Opens it.
    fn unseal(&self, node: &str, about: &str, sealed: &[u8]) -> Result<Secret>;

    /// The folder of a node that syncs in its own way, made when it is first
    /// asked for and removed with the node. What is in it is up to the driver.
    fn folder(&self, node: &str) -> Result<PathBuf>;
    /// Adds up what is in that folder, for the totals. Call it after changing
    /// something there. Returns the bytes.
    fn measure(&self, node: &str) -> Result<u64>;

    /// Tells people something that did not come with a change, such as that
    /// somebody asked for access.
    fn tell(&self, node: &str, by: By, tell: Vec<Tell>) -> Result<()>;
    /// What a user was told, newest first, starting before a number. Everything,
    /// or only what they have not seen. `kinds` leaves out what happened in nodes
    /// of any other kind, and in nodes that are gone.
    fn notices(
        &self,
        user: &str,
        unseen: bool,
        kinds: Option<&[String]>,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Vec<Notice>>;
    /// How many notices a user has not seen.
    fn count_unseen(&self, user: &str) -> Result<u64>;
    /// Remembers that a user has seen notices.
    fn see(&self, user: &str, which: Which, at: Time) -> Result<()>;

    /// Runners that were asked to run by this time, longest waiting first. One
    /// stays in the list until a [`Save`] with its number in
    /// [`woken`](Save::woken) is saved. What is asked for after it was in this
    /// list is kept, and gets a number of its own.
    fn due(&self, by: Time, limit: usize) -> Result<Vec<Due>>;
    /// The next time any runner was asked to run, which may have passed.
    fn next_wake(&self) -> Result<Option<Time>>;

    /// Notes that something was opened. This is not a change, and it is not as
    /// safe as one: it is written down with the next [`tidy`](Storage::tidy) at
    /// the latest, and lost if the program dies before that.
    fn opened(&self, opened: Opened);
    /// The activity list. Everything that was saved is in it.
    ///
    /// There is a file for each month. If one is damaged, this gives what is
    /// newer than that month, and asking for what comes before gives the error.
    /// The lines of that month that are not in its file are kept.
    fn activity(&self, ask: &Ask) -> Result<Vec<Logged>>;
    /// The access log. A damaged month is the same as for the activity list.
    fn openings(&self, ask: &Ask) -> Result<Vec<Opening>>;

    /// Whether the disk still takes what is written. It really writes something, so
    /// ask after an error, and not before every change.
    fn disk(&self) -> DiskIs;
    /// Small upkeep, for every minute or so: writes down who opened what, tries
    /// again what did not work before, and closes files nobody uses.
    fn tidy(&self) -> Result<()>;
    /// Removes blobs that nothing mentions, in no node and no version. Takes a
    /// while with many blobs, so once a day is enough. Everybody else can go on.
    ///
    /// Refuses if it cannot be certain, and says why: a node file is damaged or
    /// belongs to no node, or an older copy of the central database was put
    /// back, see [`Store::is_older`](crate::Store::is_older).
    fn clean_up(&self) -> Result<Cleaned>;
}
