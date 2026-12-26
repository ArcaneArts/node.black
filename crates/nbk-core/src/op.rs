//! Every operation there is, with its input. This is the one list that HTTP,
//! MCP, the command line and the clients are made from. A new driver never adds
//! to it.
//!
//! Where an input takes an avatar, it can be their ID or the name of their folder.
//! Times are in milliseconds since 1970, and say so, because an AI only sees the
//! description of the one field.

use crate::answers::*;
use crate::list::{Body, Does, Needs, Operation, read_input};
use crate::{Error, Hidden, Level, NodeId, Result, Rev, Target, Time, UserId};
use nbk_driver::{Blob, Change, Fields, JobState, Manifest, Query, Tally, Value};
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeMap;

/// The input of one operation, which knows the type of its answer.
pub trait Ask: Serialize + DeserializeOwned + Into<Op> {
    /// What the list says about it.
    const OPERATION: &'static Operation;
    /// What it answers.
    type Answer: Serialize + DeserializeOwned;
    /// Takes the answer out, if it belongs to this operation.
    fn answer(answer: Answer) -> Option<Self::Answer>;
}

macro_rules! operations {
    ($(
        $(#[doc = $about:literal])+
        $name:ident $id:literal
        ($does:ident, $needs:expr $(, of $of:ident)? $(, with $body:ident)?)
        -> $answer:ty
        { $( $(#[$field_about:meta])+ $field:ident: $type:ty, )* }
    )+) => {
        $(
            $(#[doc = $about])+
            #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
            #[serde(deny_unknown_fields)]
            pub struct $name { $( $(#[$field_about])+ pub $field: $type, )* }

            impl From<$name> for Op {
                fn from(it: $name) -> Self {
                    Self::$name(it)
                }
            }

            impl Ask for $name {
                const OPERATION: &'static Operation = &Operation {
                    id: $id,
                    about: concat!($($about),+).trim_ascii_start(),
                    does: Does::$does,
                    needs: $needs,
                    body: operations!(@body $($body)?),
                    input: <$name as JsonSchema>::json_schema,
                    answer: |generator| generator.subschema_for::<$answer>(),
                };
                type Answer = $answer;
                fn answer(answer: Answer) -> Option<$answer> {
                    match answer {
                        Answer::$name(it) => Some(it),
                        _ => None,
                    }
                }
            }
        )+

        /// The list. Its order is the order to show it in.
        pub const OPERATIONS: &[&Operation] = &[$($name::OPERATION),+];

        /// Any operation, with its input.
        #[derive(Debug, Clone, PartialEq)]
        #[allow(missing_docs, reason = "each is documented on its input")]
        #[allow(clippy::large_enum_variant, reason = "there is one at a time, on its way in")]
        pub enum Op { $( $name($name), )+ }

        /// The answer to any operation. Sent without saying which, because
        /// whoever asked knows.
        #[derive(Debug, Clone, PartialEq)]
        #[allow(missing_docs, reason = "each is documented on its input")]
        #[allow(clippy::large_enum_variant, reason = "there is one at a time, on its way out")]
        pub enum Answer { $( $name($answer), )+ }

        impl Op {
            /// Reads the input for an operation.
            pub fn parse(id: &str, input: Value) -> Result<Self> {
                match id {
                    $( $id => read_input(input).map(Self::$name), )+
                    _ => Err(Error::not_found(format!("operation {id}"))),
                }
            }

            /// What the list says about this operation.
            pub fn about(&self) -> &'static Operation {
                match self { $( Self::$name(_) => $name::OPERATION, )+ }
            }

            /// The node it is about, if it is about one. What the operation
            /// [needs](Operation::needs) is needed there.
            pub fn target(&self) -> Option<&Target> {
                match self { $( Self::$name(_it) => operations!(@of _it $($of)?), )+ }
            }

            /// The input, as it is sent.
            pub fn input(&self) -> serde_json::Result<Value> {
                match self { $( Self::$name(it) => serde_json::to_value(it), )+ }
            }
        }

        impl Answer {
            /// Reads the answer to an operation, for whoever talks to a server.
            /// Something else than it should be is [`Broken`](Error::Broken).
            pub fn from_json(id: &str, answer: Value) -> Result<Self> {
                let wrong = |e| Error::broken(format!("the answer to {id} is not one: {e}"));
                match id {
                    $( $id => serde_json::from_value(answer).map(Self::$name).map_err(wrong), )+
                    _ => Err(Error::not_found(format!("operation {id}"))),
                }
            }
        }

        impl Serialize for Answer {
            fn serialize<S: Serializer>(&self, to: S) -> std::result::Result<S::Ok, S::Error> {
                match self { $( Self::$name(it) => it.serialize(to), )+ }
            }
        }
    };
    (@body) => { Body::None };
    (@body $body:ident) => { Body::$body };
    (@of $it:ident) => { None };
    (@of $it:ident $of:ident) => { Some(&$it.$of) };
}

operations! {
    // Looking around.

    /// One node, or something a driver lists in one: what it is, where it is, and
    /// what you may do with it.
    Get "get" (Looks, Needs::Level(Level::Read), of r#ref) -> Entry {
        /// The node.
        r#ref: Target,
    }

    /// Everything about using one node: its records, its actions with the input
    /// they take, and which of them you may use. Read this before the first call
    /// on a kind you do not know.
    Describe "describe" (Looks, Needs::Level(Level::Read), of r#ref) -> Description {
        /// The node.
        r#ref: Target,
    }

    /// What is in a node, by name. Something you cannot open is listed without
    /// its details.
    List "list" (Looks, Needs::Level(Level::Read), of r#ref) -> Page<Entry> {
        /// The node, or a folder that its driver lists.
        r#ref: Target,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// Every node of one kind or shape that you can open, wherever it is. This
    /// is how an app finds what it shows.
    Find "find" (Looks, Needs::SignIn) -> Page<Entry> {
        /// Only this kind.
        kind: Option<String>,
        /// Only kinds with records of this shape, such as `events`.
        shape: Option<String>,
        /// Only what is somewhere below this.
        under: Option<Target>,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// Nodes, records and comments by their names and their text, best first.
    /// Finds only what you can open.
    Search "search" (Looks, Needs::SignIn) -> Hits {
        /// The words to look for. Also `"these after one another"`, `-without`,
        /// `from:dana`, `has:file`, `is:done`, `in:projects`, `kind:folder`,
        /// `before:2026-12-01`, `after:2026-11` and `on:yesterday`.
        text: String,
        /// Only what is somewhere below this.
        under: Option<Target>,
        /// Only in this kind of node.
        kind: Option<String>,
        /// Only in these kinds of node, with the comments there. `kind` leaves
        /// comments out.
        kinds: Option<Vec<String>>,
        /// Only what this avatar wrote, sent or made.
        by: Option<String>,
        /// Only what comes with something: `file`, `link`, `picture`.
        has: Option<String>,
        /// Only what happened or was written at this time or later, in
        /// milliseconds since 1970.
        from: Option<Time>,
        /// Only what happened or was written before this time, in milliseconds
        /// since 1970.
        to: Option<Time>,
        /// How far your clock is ahead of UTC, in minutes, for days in the
        /// text.
        ahead: Option<i32>,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// Names that fit what was typed so far, best first, with what you use often
    /// before the rest. For a link, a path, or choosing somebody.
    Suggest "suggest" (Looks, Needs::SignIn) -> Vec<Suggestion> {
        /// What was typed so far. Empty gives where you were last, the latest
        /// first, and `projects/ap` what is in a folder with that name.
        text: String,
        /// What to suggest. Left out, everything.
        what: Option<Suggested>,
        /// Only what is somewhere below this.
        under: Option<Target>,
        /// Only this kind of node.
        kind: Option<String>,
        /// Only one of these kinds of node.
        kinds: Option<Vec<String>>,
        /// How many at most. Left out, 8.
        limit: Option<usize>,
    }

    /// What points at a node: text that mentions it, records with a field that
    /// leads there, and links. Only what you can open.
    Backlinks "backlinks" (Looks, Needs::Level(Level::Read), of r#ref) -> Page<Backlink> {
        /// The node, or something in it.
        r#ref: Target,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// Every kind of node there is, with its records and actions.
    Kinds "kinds" (Looks, Needs::SignIn) -> Vec<Manifest> {}

    // Changing the tree.

    /// Makes a node. Send bytes, text or a blob to make a file that has them.
    Create "create" (Changes, Needs::Level(Level::Write), of r#in, with BytesIn) -> Made {
        /// The folder to make it in.
        r#in: Target,
        /// An ID for it, if a device made it without a connection and other
        /// things there point at it already. A random one, as long as a UUID.
        /// Refused if it is in use.
        id: Option<NodeId>,
        /// Its name.
        name: String,
        /// Its kind. Left out, the ending of the name decides.
        kind: Option<String>,
        /// What the kind asks for.
        #[serde(default)]
        input: Fields,
        /// Its contents, if they are short text.
        text: Option<String>,
        /// Its contents, if they were uploaded before.
        blob: Option<String>,
        /// If the name is taken, use a free one, such as `plan 2.md`.
        #[serde(default)]
        rename: bool,
        /// When it was last changed, if it comes from somewhere else and is older
        /// than today. Its history still says who brought it here and when.
        dated: Option<Time>,
    }

    /// Shows a node in a second place. The node itself still decides who can
    /// open it.
    Link "link" (Changes, Needs::Level(Level::Write), of r#in) -> Entry {
        /// The node to lead to. You need Read there.
        to: Target,
        /// The folder to put the link in.
        r#in: Target,
        /// Its name. Left out, the name of what it leads to.
        name: Option<String>,
        /// If the name is taken, use a free one.
        #[serde(default)]
        rename: bool,
        /// The day it has in lists, if what it leads to is older than today.
        dated: Option<Time>,
    }

    /// Moves or renames a node, with everything in it. Refs to it keep working.
    Move "move" (Changes, Needs::Level(Level::Write), of r#ref) -> Entry {
        /// The node.
        r#ref: Target,
        /// The folder to move it to. You need Write there.
        to: Option<Target>,
        /// Its new name.
        name: Option<String>,
        /// Refuse if the node is not at this revision any more.
        base: Option<Rev>,
        /// If the name is taken, use a free one.
        #[serde(default)]
        rename: bool,
    }

    /// Gives a node a color, and an emoji or a small picture in front of its name.
    /// Everybody who sees the node sees it that way. What is left out stays.
    Customize "customize" (Changes, Needs::Level(Level::Write), of r#ref) -> Entry {
        /// The node. For a link, the link itself.
        r#ref: Target,
        /// Its color. One with a saturation of 0 takes it away. How light it is, is up
        /// to whoever shows it.
        color: Option<Shade>,
        /// One emoji, in place of a picture. An empty text takes it away.
        emoji: Option<String>,
        /// A picture, as an uploaded blob, in place of an emoji: PNG, JPEG, WebP or GIF
        /// of at most 256 KB, and best a square. An empty text takes it away.
        picture: Option<String>,
    }

    /// Puts a node in the trash, with everything in it.
    Trash "trash" (Changes, Needs::Level(Level::Write), of r#ref) -> Done {
        /// The node.
        r#ref: Target,
        /// Refuse if the node is not at this revision any more, so that nobody
        /// throws away what they have not seen.
        base: Option<Rev>,
    }

    /// What is in the trash and yours to put back, newest first.
    ListTrash "list_trash" (Looks, Needs::SignIn) -> Page<Entry> {
        /// Only what was somewhere below this.
        under: Option<Target>,
        /// Only these kinds.
        kinds: Option<Vec<String>>,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// Takes a node out of the trash, back to where it was.
    Restore "restore" (Changes, Needs::Level(Level::Write), of r#ref) -> Entry {
        /// The node.
        r#ref: Target,
        /// Another folder to put it in, for when the old one is gone.
        to: Option<Target>,
    }

    /// Removes something in the trash for good, with everything in it and all
    /// of its history. This cannot be undone.
    Delete "delete" (Changes, Needs::Level(Level::Admin), of r#ref) -> Done {
        /// The node. It has to be in the trash.
        r#ref: Target,
    }

    /// The settings of a node.
    GetSettings "get_settings" (Looks, Needs::Level(Level::Read), of r#ref) -> Settings {
        /// The node.
        r#ref: Target,
    }

    /// Changes what a node's driver uses as its settings.
    SetSettings "set_settings" (Changes, Needs::Level(Level::Admin), of r#ref) -> Settings {
        /// The node.
        r#ref: Target,
        /// The new settings, all of them.
        own: Value,
        /// Refuse if the node is not at this revision any more.
        base: Option<Rev>,
    }

    /// Limits how much can be in a folder. An avatar's quota is the one on their
    /// folder.
    SetQuota "set_quota" (Changes, Needs::Above, of r#ref) -> Settings {
        /// The folder.
        r#ref: Target,
        /// The most it may take up, or null for no limit.
        bytes: Option<u64>,
    }

    /// Says which servers in private networks the drivers of this organization
    /// may connect to, such as one at home. They reach the public
    /// internet without this. A new one asks for proof that it is you.
    AllowServers "allow_servers" (Changes, Needs::Top) -> Settings {
        /// All of them, as names or addresses, with a port if only one service
        /// is meant: `nas.home.arpa`, `192.168.1.10:993`.
        servers: Vec<String>,
    }

    /// How the backups of this organization are doing, and where they go.
    GetBackups "get_backups" (Looks, Needs::Top) -> Backups {}

    /// Makes backups at a place from now on, and the first one right away. It signs in
    /// there before it answers, so an error says what is wrong with it. The same place
    /// again changes how it is reached. Asks for proof that it is you, because a copy
    /// of everything goes there. All of it is encrypted before it leaves.
    AddBackup "add_backup" (Changes, Needs::Top) -> Backups {
        /// What kind of place it is.
        way: BackupWay,
        /// The folder. On the computer that runs the server it is the whole path. For a
        /// bucket it is its name, and perhaps a folder in it: `harbor/backup`.
        folder: String,
        /// The server, with a port if it has another one than usual:
        /// `https://s3.example.org`, `nas.home:22`. For a bucket at Amazon, leave it out
        /// and say the region.
        server: Option<String>,
        /// The access key of a bucket, or the name to sign in with.
        user: Option<String>,
        /// The secret key or the password. Nobody can read it again. Left out for a
        /// place that is there already, it stays the same.
        password: Option<Hidden>,
        /// For SFTP, a private key in place of a password: all of its file.
        key: Option<Hidden>,
        /// The password of that private key, if it has one.
        phrase: Option<Hidden>,
        /// The region of a bucket. Usually it is found by itself.
        region: Option<String>,
        /// The key that the SFTP server has to show, as `SHA256:…`. Left out, it is the
        /// one that it showed the first time. With an empty text, a new one is taken.
        server_key: Option<String>,
        /// How many minutes there are between two backups. 60 if left out.
        every: Option<u32>,
    }

    /// Makes no more backups at a place. What is there stays. Within an hour,
    /// `add_backup` still knows its password. Asks for proof that it is you.
    RemoveBackup "remove_backup" (Changes, Needs::Top) -> Backups {
        /// Where it is, as `get_backups` says it.
        path: String,
    }

    /// Makes a backup now, in the background. `get_backups` says when it is done.
    BackupNow "backup_now" (Changes, Needs::Top) -> Done {}

    /// Keeps a password or key that a node uses for another server. Nobody can
    /// read it again, and neither can the node's driver.
    SetSecret "set_secret" (Changes, Needs::Level(Level::Admin), of r#ref) -> Done {
        /// The node.
        r#ref: Target,
        /// Which one, by the field that asks for it.
        name: String,
        /// The secret, or null to forget it.
        secret: Option<Hidden>,
    }

    // What is in a node.

    /// The contents of a node. Also of a record, as the file it would be on
    /// disk, and of something its driver lists.
    Read "read" (Looks, Needs::Level(Level::Read), of r#ref, with BytesOut) -> Contents {
        /// What to read.
        r#ref: Target,
        /// An earlier revision: of the node, or of the records in it.
        rev: Option<Rev>,
        /// A blob that the record or node mentions, such as an attachment, in
        /// place of the thing itself. The hash alone gives nothing.
        blob: Option<String>,
        /// Another format to have it in, by the ending of a file. `md` is text with
        /// headings and lists, whatever the file is, and the best one to read for
        /// an AI. An error says so if there is none.
        r#as: Option<String>,
        /// The first byte to send.
        from: Option<u64>,
        /// The byte to stop before.
        to: Option<u64>,
    }

    /// Replaces the contents of a node, or of a record as the file it is on
    /// disk. Send bytes, text or a blob. Every earlier version is kept. A record
    /// that is not there yet is made from the file, with the ID in the ref.
    Write "write" (Changes, Needs::Level(Level::Write), of r#ref, with BytesIn) -> Entry {
        /// What to write.
        r#ref: Target,
        /// The new contents, if they are short text.
        text: Option<String>,
        /// The new contents, if they were uploaded before or are an older version
        /// of this.
        blob: Option<String>,
        /// Refuse if the contents changed after this revision. Without it, the
        /// last one to write wins.
        base: Option<Rev>,
    }

    /// Stores bytes, to be mentioned in something that follows: a file field, an
    /// action, a new node. Bytes that nothing mentions are cleaned up.
    Upload "upload" (Changes, Needs::SignIn, with BytesIn) -> Blob {
        /// What people see when they ask what takes up the space.
        label: Option<String>,
    }

    /// Stores one part of something large, so that a cut connection does not
    /// start it over. Send the parts in order. Without bytes, this only says how
    /// much is there. Once all of it is, and the hash is right, it can be used
    /// like something that was uploaded in one go. Parts are kept for a week.
    UploadPart "upload_part" (Changes, Needs::SignIn, with BytesIn) -> Uploaded {
        /// The SHA-256 of the whole, in lowercase hex.
        hash: String,
        /// How big the whole is.
        bytes: u64,
        /// How many bytes come before this part. If that is not how many are
        /// there, nothing is stored.
        #[serde(default)]
        start: u64,
        /// What people see when they ask what takes up the space.
        label: Option<String>,
    }

    /// One record.
    GetRecord "get_record" (Looks, Needs::Level(Level::Read), of r#ref) -> Found {
        /// The record, such as `node:k29x#event/ev1`.
        r#ref: Target,
    }

    /// Records in a node, filtered and sorted.
    Records "query" (Looks, Needs::Level(Level::Read), of r#ref) -> crate::answers::Records {
        /// The node.
        r#ref: Target,
        /// Which ones.
        query: Query,
    }

    /// Records that changed after a revision, earliest change first, each once as
    /// it is now. A device that keeps a copy reads this to catch up, and to get
    /// all of them the first time.
    RecordChanges "record_changes" (Looks, Needs::Level(Level::Read), of r#ref) -> ChangedRecords {
        /// The node.
        r#ref: Target,
        /// The revision you have. With 0 you get every record there is.
        after: Rev,
        /// About how many. A page never ends in the middle of a revision, so it
        /// can have more.
        limit: Option<usize>,
    }

    /// Counts records, for each value of a field or all together, and adds up
    /// other fields.
    CountRecords "tally" (Looks, Needs::Level(Level::Read), of r#ref) -> Vec<Tally> {
        /// The node.
        r#ref: Target,
        /// Which ones. Sorting and the limit do not matter.
        query: Query,
        /// The field to count each value of. Left out, all together.
        by: Option<String>,
        /// Fields to add up.
        #[serde(default)]
        sums: Vec<String>,
    }

    /// Uses an action of a node. Which ones there are is in `describe`.
    Call "call" (Changes, Needs::Action, of r#ref) -> Called {
        /// The node, or something its driver lists.
        r#ref: Target,
        /// The action.
        action: String,
        /// The ID of the record to use it on, if it works on records.
        on: Option<String>,
        /// What the action asks for.
        #[serde(default)]
        input: Fields,
        /// Refuse if anything in the node changed after this revision. An action
        /// that lets the node act for you needs it, so that you turn on what you
        /// have seen. There it is only about what the node goes by.
        base: Option<Rev>,
    }

    /// Uses several actions of a node in one step: all of them, or none. It is one
    /// change in history, and one to take back. Each action finds what the ones
    /// before it did. For scripts, imports and AIs.
    CallAll "call_all" (Changes, Needs::Action, of r#ref) -> CalledAll {
        /// The node.
        r#ref: Target,
        /// What to do, in this order. At most 1000.
        calls: Vec<OneCall>,
        /// Refuse if anything in the node changed after this revision.
        base: Option<Rev>,
    }

    /// Saves changes to records that were made on a device, perhaps a while ago.
    /// They are merged field by field, and the later value stays. Records that
    /// are yours alone, such as how far you have read, need no more than Read.
    Merge "merge" (Changes, Needs::Action, of r#ref) -> Merged {
        /// The node.
        r#ref: Target,
        /// The revision the device had when it made them.
        base: Rev,
        /// Later revisions that this same device made, from the answers it got
        /// since. Whatever else changed after `base` is news to it. Left out,
        /// everything you did yourself counts as known.
        mine: Option<Vec<Rev>>,
        /// The changes, in order.
        changes: Vec<Change>,
        /// When they were made by the clock of the device, in milliseconds since
        /// 1970.
        at: Option<Time>,
    }

    /// Whether a node works, and the numbers its driver knows.
    GetStatus "get_status" (Looks, Needs::Level(Level::Read), of r#ref) -> Status {
        /// The node.
        r#ref: Target,
    }

    // Bringing things in from another service.

    /// Looks into a file that another service gave somebody, such as Google, Notion,
    /// Slack or Trello, and says what is in it, what would be made of it and what
    /// would be left out. Makes nothing yet. A large file is still being read when
    /// this answers. Then ask `imports` how far it is. If Google gave several, put
    /// all of them in one folder and give any of them.
    ReadExport "read_export" (Changes, Needs::Level(Level::Read), of r#ref) -> Import {
        /// The file.
        r#ref: Target,
    }

    /// The files from other services that you looked into or brought in, newest
    /// first, with how far each one is and what was left out.
    Imports "imports" (Looks, Needs::SignIn) -> Vec<Import> {
        /// Only this one.
        id: Option<String>,
    }

    /// Makes what `read_export` said, in a folder. Also goes on with one that was
    /// stopped, and nothing is made twice. To take all of it back, put what is in
    /// `made` in the trash.
    RunImport "run_import" (Changes, Needs::SignIn) -> Import {
        /// The ID of the import, from `read_export`.
        id: String,
        /// The folder to put it in. You need Write there. Not needed to go on.
        to: Option<Target>,
        /// What to call it there. Left out, the name in the answer to
        /// `read_export`.
        name: Option<String>,
        /// The IDs of parts to leave out.
        #[serde(default)]
        without: Vec<String>,
        /// Also bring in what was closed to others there, such as private
        /// conversations. It goes into a closed folder in your own folder, never
        /// where others can read it.
        #[serde(default)]
        closed: bool,
    }

    /// Stops an import. What was made so far stays, and `run_import` goes on.
    StopImport "stop_import" (Changes, Needs::SignIn) -> Import {
        /// The ID of the import.
        id: String,
    }

    // Who has access.

    /// Who can open a node, what they may do, and where that comes from.
    GetAccess "get_access" (Looks, Needs::Level(Level::Read), of r#ref) -> Access {
        /// The node.
        r#ref: Target,
    }

    /// Gives an avatar access to a node and to everything in it, or changes what
    /// they were given there. This cannot take away what they have from above.
    Share "share" (Changes, Needs::Level(Level::Admin), of r#ref) -> Access {
        /// The node.
        r#ref: Target,
        /// The avatar.
        user: String,
        /// What they may do.
        level: Level,
        /// Only this folder. Folders in it stay closed.
        #[serde(default)]
        only_here: bool,
        /// When it ends by itself, in milliseconds since 1970.
        until: Option<Time>,
    }

    /// Takes back what an avatar was given at a node.
    Unshare "unshare" (Changes, Needs::Level(Level::Admin), of r#ref) -> Access {
        /// The node.
        r#ref: Target,
        /// The avatar.
        user: String,
    }

    /// Limits a folder to its own list of people. Only Admins still come in from
    /// above. Everybody else there sees its name and nothing more.
    Limit "limit" (Changes, Needs::Level(Level::Admin), of r#ref) -> Access {
        /// The folder.
        r#ref: Target,
        /// Whether it is limited.
        on: bool,
    }

    /// Makes a link that shows a node, and what is in it, to anybody who has the
    /// link. They need no avatar, and can look and download. A folder in it with a
    /// list of its own stays closed. The answer has the secret part of the link,
    /// once: `/open/` and the key.
    MakeLink "make_link" (Changes, Needs::Level(Level::Admin), of r#ref) -> Connected {
        /// The node.
        r#ref: Target,
        /// A name to recognize it by. Admins of anything in the node read it. Left
        /// out, "A link".
        name: Option<String>,
        /// When it ends by itself, in milliseconds since 1970. Left out, never.
        until: Option<Time>,
    }

    /// Ends a link, whoever made it. Which ones there are is in `get_access`.
    EndLink "end_link" (Changes, Needs::Level(Level::Admin), of r#ref) -> Done {
        /// The node it leads to.
        r#ref: Target,
        /// The ID of the link.
        id: String,
    }

    /// Asks the Admins of something for access to it. However often this is
    /// used, they get one notice.
    AskAccess "ask_access" (Changes, Needs::SignIn) -> Done {
        /// What you would like to open.
        r#ref: Target,
        /// The level you need. Left out, Read.
        level: Option<Level>,
        /// A few words to go with it.
        #[serde(default)]
        message: String,
    }

    /// Says no to someone who asked for access. To say yes, share it with them.
    RefuseAccess "refuse_access" (Changes, Needs::Level(Level::Admin), of r#ref) -> Access {
        /// The node.
        r#ref: Target,
        /// Who asked.
        user: String,
    }

    /// Everything that was shared with you and is not in a folder you can open.
    Shared "shared" (Looks, Needs::SignIn) -> Page<Entry> {
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// What an avatar was given, one line for each place, with what they may do there.
    /// Whatever is in it goes with it, apart from folders with a list of people of
    /// their own. Only places that you can open too. An avatar can always open its
    /// own folder, and that is not in here.
    Given "given" (Looks, Needs::SignIn) -> Page<crate::answers::Given> {
        /// The avatar. Left out, you.
        user: Option<String>,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    // Avatars, and what lets somebody in to one.

    /// Who you are here, and what you are connected through.
    GetMe "me" (Looks, Needs::SignIn) -> Me {}

    /// Everybody in the organization, by name.
    Avatars "avatars" (Looks, Needs::SignIn) -> Page<User> {
        /// Only names with this in them.
        text: Option<String>,
        /// Also those that were removed, for the names in history.
        #[serde(default)]
        gone: bool,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// Adds an avatar, with a folder of its own and nothing else. It needs a way in
    /// next: an invitation for a person, or an AI that connects to it over MCP.
    /// Until a person signs in to it, whoever made it looks after it.
    AddAvatar "add_avatar" (Changes, Needs::SignIn) -> User {
        /// What people call it.
        name: String,
        /// The name of its folder, which a person also signs in with. Left out, it
        /// is made from the name.
        handle: Option<String>,
    }

    /// Changes the name, picture or time zone of an avatar. What is left out stays.
    SetAvatar "set_avatar" (Changes, Needs::Account) -> User {
        /// The avatar. Left out, you.
        user: Option<String>,
        /// What people call it.
        name: Option<String>,
        /// The name of its folder.
        handle: Option<String>,
        /// A picture, as an uploaded blob: PNG, JPEG, WebP or GIF. An empty text
        /// takes it away. Everybody here can read it, as the `blob` of the avatar.
        picture: Option<String>,
        /// The time zone for what happens while they are away, such as
        /// `Europe/Berlin`. An empty text lets it follow the device they used
        /// last, as it does until one is chosen. Only a person can set it.
        zone: Option<String>,
    }

    /// Says what you are up to, for everybody here to see: a few words, an emoji,
    /// or both. With nothing, it is gone.
    SetStatus "set_status" (Changes, Needs::SignIn) -> User {
        /// A few words, such as `On a boat`.
        #[serde(default)]
        text: String,
        /// One emoji.
        #[serde(default)]
        emoji: String,
        /// When it ends by itself, in milliseconds since 1970.
        until: Option<Time>,
    }

    /// Makes a link that lets a person in to an avatar, for the first time or
    /// because they lost every way in. It replaces an earlier link. If somebody signs
    /// in to it already, this needs Admin on the whole organization, because the link
    /// opens everything they have. Asks for proof that it is you.
    Invite "invite" (Changes, Needs::Users) -> Invitation {
        /// The avatar.
        user: String,
        /// How many days it works. Left out, 7.
        days: Option<u32>,
    }

    /// Turns an avatar off or back on. Nothing it has is lost.
    TurnAvatar "turn_avatar" (Changes, Needs::Users) -> User {
        /// The avatar.
        user: String,
        /// Whether it can be used.
        on: bool,
    }

    /// Removes an avatar and gives what it has to another one. Its folder arrives as
    /// "From Sam", and where it was Admin the other one is. Every way in to it and
    /// everything shared with it end at once. History keeps the name. `undo` brings
    /// it back.
    RemoveAvatar "remove_avatar" (Changes, Needs::Top) -> Removal {
        /// Who to remove.
        user: String,
        /// Who gets what it has.
        to: String,
        /// Only say what would happen.
        #[serde(default)]
        preview: bool,
    }

    /// The browsers, devices, keys and the one MCP connection that act as an avatar.
    Connections "connections" (Looks, Needs::Account) -> Vec<Connection> {
        /// The avatar. Left out, you.
        user: Option<String>,
    }

    /// Connects something to an avatar: an AI over MCP, or a key for a script or
    /// another program. The answer has its key, once. An avatar has one MCP
    /// connection, so the one before is cut off. Asks for proof that it is you.
    Connect "connect" (Changes, Needs::Account) -> Connected {
        /// The avatar. Left out, you.
        user: Option<String>,
        /// A name to recognize it by.
        name: String,
        /// What it is.
        kind: ConnectionKind,
        /// The most a key may do. Left out, everything the avatar can. MCP always
        /// can. For less, make another avatar.
        level: Option<Level>,
        /// The folders a key may use, with everything in them. Left out,
        /// everything the avatar can reach.
        only: Option<Vec<Target>>,
        /// When it ends by itself, in milliseconds since 1970.
        until: Option<Time>,
    }

    /// Takes a way in off an avatar: what a person signs in with, or MCP. It ends,
    /// or it goes to another avatar that you look after and that has none of that
    /// kind. Everything that was signed in or connected that way is out at once.
    /// Asks for proof that it is you.
    TakeWayIn "take_way_in" (Changes, Needs::Account) -> User {
        /// The avatar. Left out, you.
        user: Option<String>,
        /// Which one.
        way: WayKind,
        /// The avatar that gets it. Left out, nobody does.
        to: Option<String>,
    }

    /// Adds an SSH key to an avatar, with what it may use. Whoever has the
    /// private half of it gets in over SSH. From then on it is one of the
    /// connections. Asks for proof that it is you.
    AddSshKey "add_ssh_key" (Changes, Needs::Account) -> Connection {
        /// The avatar. Left out, you.
        user: Option<String>,
        /// A name to recognize it by. Left out, what is written at the end of the
        /// key.
        name: Option<String>,
        /// The public half: the one line in `id_ed25519.pub`.
        public_key: String,
        /// The most it may do. Left out, Write.
        level: Option<Level>,
        /// The folders it may use, with everything in them. Left out,
        /// everything the avatar can reach.
        only: Option<Vec<Target>>,
        /// When it ends by itself, in milliseconds since 1970.
        until: Option<Time>,
    }

    /// Changes a connection, cuts it off, or lets it back in. What is left out
    /// stays. Letting it back in or changing what it may do asks for proof that it
    /// is you. Cutting it off does not.
    SetConnection "set_connection" (Changes, Needs::Account) -> Connection {
        /// Its ID.
        id: String,
        /// Its new name.
        name: Option<String>,
        /// The most a key may do.
        level: Option<Level>,
        /// The folders a key may use, with everything in them. `/` is everything
        /// the avatar can reach.
        only: Option<Vec<Target>>,
        /// Whether it works.
        on: Option<bool>,
    }

    // What happened.

    /// Everything that was changed in one node or record, newest first.
    History "history" (Looks, Needs::Level(Level::Read), of r#ref) -> Page<Happened> {
        /// The node, or a record in it.
        r#ref: Target,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// Takes changes back. What somebody else changed afterwards stays, and is
    /// listed.
    Undo "undo" (Changes, Needs::SignIn) -> Undone {
        /// The changes, by number.
        #[serde(default)]
        changes: Vec<i64>,
        /// Everything these requests of yours changed, by the ID they were sent
        /// with. This works before an answer has arrived.
        #[serde(default)]
        requests: Vec<String>,
        /// Only say what would happen.
        #[serde(default)]
        preview: bool,
    }

    /// Takes back everything an avatar or one of its connections did since a
    /// moment. What somebody else changed afterwards stays, and is listed.
    UndoSince "undo_since" (Changes, Needs::SignIn) -> Undone {
        /// The moment, in milliseconds since 1970.
        since: Time,
        /// The avatar. Left out, you.
        user: Option<String>,
        /// Only through this connection.
        through: Option<String>,
        /// Only what is somewhere below this.
        under: Option<Target>,
        /// Only say what would happen.
        #[serde(default)]
        preview: bool,
    }

    /// What happened lately in everything you can open, newest first.
    Activity "activity" (Looks, Needs::SignIn) -> Page<Happened> {
        /// Only what is somewhere below this.
        under: Option<Target>,
        /// Only what this avatar did.
        user: Option<String>,
        /// Only through this connection.
        through: Option<String>,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// Who opened something in a folder, newest first.
    Opened "opened" (Looks, Needs::Level(Level::Admin), of r#ref) -> Page<crate::answers::Opened> {
        /// The folder or node.
        r#ref: Target,
        /// Only this avatar.
        user: Option<String>,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// What an avatar or one of its connections opened, newest first.
    OpenedBy "opened_by" (Looks, Needs::Account) -> Page<crate::answers::Opened> {
        /// The avatar. Left out, you.
        user: Option<String>,
        /// Only through this connection.
        through: Option<String>,
        /// Only since this moment, in milliseconds since 1970.
        since: Option<Time>,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// In which folders an avatar or one of their connections opened things, and how
    /// often. Each folder counts with everything in it, most used first.
    OpenedIn "opened_in" (Looks, Needs::Account) -> Vec<crate::answers::OpenedIn> {
        /// The avatar. Left out, you.
        user: Option<String>,
        /// Only through this connection.
        through: Option<String>,
        /// Only since this moment, in milliseconds since 1970.
        since: Option<Time>,
    }

    /// What a node takes up, by label and by what is in it.
    GetUsage "get_usage" (Looks, Needs::Level(Level::Admin), of r#ref) -> Usage {
        /// The node.
        r#ref: Target,
    }

    /// Every change to anything you can open, oldest first, and what it was done
    /// to as it is now. A device that was away reads this to catch up.
    Changes "changes" (Looks, Needs::SignIn) -> CaughtUp {
        /// The number of the last change you know. Left out, you get no changes
        /// and only learn the number of the last one there is.
        after: Option<i64>,
        /// What `mark` was in the answer that had this number. With it the server
        /// can tell whether it still has the same past as you.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seen: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    // Talking about it.

    /// What people wrote about a node, a record, or something its driver lists,
    /// oldest first. For a node, also about everything in it, except about other
    /// nodes.
    Comments "comments" (Looks, Needs::Level(Level::Read), of r#ref) -> Page<Thread> {
        /// The node, or something in it. Or one conversation, as in
        /// `node:k29x#_talk/t1`.
        r#ref: Target,
        /// Also conversations that were marked as done.
        #[serde(default)]
        resolved: bool,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// Writes a comment, or a reply. Whoever is mentioned gets a notice, if they
    /// can open the node. The answer names those who cannot.
    Comment "comment" (Changes, Needs::Level(Level::Write), of r#ref) -> Thread {
        /// The node, or something in it.
        r#ref: Target,
        /// The text. A link to an avatar in it mentions them: `[@Dana](node:dana)`.
        text: String,
        /// The conversation to reply in. Left out, this starts one.
        thread: Option<String>,
        /// Where in the contents it is about. In a text, `{"quote": "the words"}`
        /// or `{"line": 12}` or `{"from": 120, "to": 134}`, and it keeps its place
        /// when the text changes. Positions count like in JavaScript, with one
        /// for the end of a line. With `quote`, `from` says near where, if the
        /// words are there several times, and `line` can have a `to_line`.
        /// Anything else, such as a point in a picture, is kept as it is.
        #[serde(default)]
        place: Value,
        /// The revision of the contents that `place` is in. Left out, the newest.
        rev: Option<Rev>,
    }

    /// Changes something you wrote, or removes it. Admins can remove what others
    /// wrote. A conversation is gone with the last thing that was said in it.
    SetComment "set_comment" (Changes, Needs::Level(Level::Write), of r#ref) -> Done {
        /// The node, or something in it.
        r#ref: Target,
        /// The ID of the remark.
        id: String,
        /// The new text, or null to remove it.
        text: Option<String>,
    }

    /// Puts an emoji on a comment, or takes yours away again.
    React "react" (Changes, Needs::Level(Level::Write), of r#ref) -> Thread {
        /// The node, or something in it.
        r#ref: Target,
        /// The ID of the remark.
        id: String,
        /// One emoji.
        emoji: String,
        /// Whether it is there.
        on: bool,
    }

    /// Marks a conversation as done, or opens it again.
    Resolve "resolve" (Changes, Needs::Level(Level::Write), of r#ref) -> Thread {
        /// The node, or something in it.
        r#ref: Target,
        /// The conversation.
        thread: String,
        /// Whether it is done.
        on: bool,
    }

    /// What you should know: who shared something with you, mentioned you, or
    /// wants access. Newest first.
    Notices "notices" (Looks, Needs::SignIn) -> Page<Notice> {
        /// Only the ones you have not seen.
        #[serde(default)]
        unseen: bool,
        /// Only those with one of these as their `kind`, for an app that is about
        /// one thing.
        kinds: Option<Vec<String>>,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// Marks notices as seen.
    SeeNotices "see_notices" (Changes, Needs::SignIn) -> Done {
        /// Which ones. Left out, all of them.
        ids: Option<Vec<String>>,
        /// Only those with one of these as their `kind`. All others stay as they
        /// are.
        kinds: Option<Vec<String>>,
    }

    /// The file that came with a notice, as text. You may read it even if you
    /// cannot open what the notice is about.
    ReadNotice "read_notice" (Looks, Needs::SignIn) -> Contents {
        /// The notice.
        id: String,
    }

    /// What you are told about: your quiet hours, and the nodes you silenced.
    GetNoticeSettings "get_notice_settings" (Looks, Needs::SignIn) -> NoticeSettings {}

    /// Sets when your devices stay quiet. Notices still arrive, and say that they
    /// should make no sound. Others see that you are quiet now, and not when you
    /// will be. This sets both, so send the one that is to stay as well.
    SetQuiet "set_quiet" (Changes, Needs::SignIn) -> NoticeSettings {
        /// Every week at these times, in your time zone, or null for none.
        hours: Option<Vec<QuietHours>>,
        /// Quiet from now until this time, in milliseconds since 1970.
        until: Option<Time>,
    }

    /// Chooses what you are told about a node and everything in it.
    Silence "silence" (Changes, Needs::Level(Level::Read), of r#ref) -> NoticeSettings {
        /// The node.
        r#ref: Target,
        /// What still gets through. Null goes back to what applies above.
        tell: Option<Tell>,
    }

    /// What you chose for yourself, by name, the same on every device you use.
    /// Nobody else can see it. Also what holds here for whoever chose nothing.
    GetChoices "get_choices" (Looks, Needs::SignIn) -> Choices {}

    /// Chooses something for yourself. Every name is a choice of its own, and the
    /// ones you leave out stay as they are.
    SetChoices "set_choices" (Changes, Needs::SignIn) -> Choices {
        /// The new values, by name. Null takes a choice back. A name is made of
        /// lowercase letters, digits and `-_./`, such as `open/json`.
        ///
        /// Colors are `colors/accent` and `colors/surface`, each as
        /// `{"hue": 250, "saturation": 60}` with a hue up to 360 and a saturation
        /// up to 100, `colors/contrast` as `true` for pure black or white, and
        /// `colors/brightness` as `"light"` or `"dark"`. Without one it is as on
        /// the device.
        ///
        /// What is pinned in the sidebar is `pins/` and the ID of a node, as in
        /// `pins/k29x`, with a number. Lower ones come first.
        values: Fields,
        /// How long ago you chose this, in milliseconds, if it had to wait for a
        /// connection. What was chosen after that on another device stays.
        ago: Option<u64>,
    }

    /// Chooses for everybody here who has not chosen for themselves. What people
    /// chose stays, and whoever takes that back gets this.
    SetDefaults "set_defaults" (Changes, Needs::Top) -> Choices {
        /// The new values, by name, as in `set_choices`. Null takes one back. Only
        /// `colors/accent` and `colors/surface` can have one, and `files/direct`.
        /// If that is false, devices in the same network do not pass files to each
        /// other, whatever somebody chose on theirs.
        values: Fields,
    }

    // Right now.

    /// Who is looking at a node right now.
    Here "here" (Looks, Needs::Level(Level::Read), of r#ref) -> Vec<Present> {
        /// The node.
        r#ref: Target,
    }

    /// Says that you are looking at a node, and where in it. Say it again when
    /// the place changes, and at least once a minute.
    Arrive "arrive" (Changes, Needs::Level(Level::Read), of r#ref) -> Vec<Present> {
        /// The node.
        r#ref: Target,
        /// A name for this screen, because you can have several.
        screen: String,
        /// Where in it you are.
        #[serde(default)]
        place: Value,
    }

    /// Says that you stopped looking.
    Leave "leave" (Changes, Needs::SignIn) -> Done {
        /// The node.
        r#ref: Target,
        /// The name of the screen.
        screen: String,
    }

    /// Remembers that you were at a node just now. `suggest` with nothing typed
    /// lists where you were, the latest first, and after that what you only read.
    /// Say it when a person has the node in front of them. Nobody else can see it.
    Visit "visit" (Changes, Needs::Level(Level::Read), of r#ref) -> Done {
        /// The node.
        r#ref: Target,
    }

    /// Sends a message to everybody who is watching a node. It is not kept.
    Signal "signal" (Changes, Needs::Action, of r#ref) -> Done {
        /// The node.
        r#ref: Target,
        /// Which message, from the manifest.
        message: String,
        /// What it says.
        #[serde(default)]
        values: Fields,
    }

    // Calls.

    /// Every call that goes on right now in something you can open.
    Calls "calls" (Looks, Needs::SignIn) -> Vec<CallNow> {}

    /// Joins the call at a node, or starts one. Sound and pictures go from
    /// browser to browser, and this is how they learn of each other. Say it again
    /// every few seconds with the `id` of the call, or you are out of it.
    JoinCall "join_call" (Changes, Needs::Level(Level::Read), of r#ref) -> Joined {
        /// The node.
        r#ref: Target,
        /// A name for this screen. You are in a call with one at a time, and the
        /// last one you joined with counts.
        screen: String,
        /// The call you are in already. Left out, whichever goes on there now.
        id: Option<String>,
        /// When the call you are in started, in milliseconds since 1970. With this
        /// and `by` a call goes on after the server was started again.
        since: Option<Time>,
        /// Who started the call you are in, by ID.
        by: Option<UserId>,
        /// Whether others can hear you.
        #[serde(default)]
        sound: bool,
        /// Whether others can see you.
        #[serde(default)]
        camera: bool,
        /// Whether others can see your screen.
        #[serde(default)]
        sharing: bool,
    }

    /// Leaves a call. If you are not in it, this says that you will not come, and
    /// your devices stop ringing.
    LeaveCall "leave_call" (Changes, Needs::SignIn) -> Done {
        /// The node.
        r#ref: Target,
        /// The name of the screen. Left out, whichever you are in it with.
        screen: Option<String>,
    }

    /// Tells one screen in a call something, such as how to reach you. Nobody else
    /// hears it, and it is not kept. It arrives as the message `call`, with the
    /// name of your screen in `from`.
    SignalCall "signal_call" (Changes, Needs::Level(Level::Read), of r#ref) -> Done {
        /// The node.
        r#ref: Target,
        /// The name of your screen.
        screen: String,
        /// The name of theirs.
        to: String,
        /// What it says.
        #[serde(default)]
        values: Fields,
    }

    // Devices in the same network.

    /// For a device that keeps folders in step. Says where it is in its own
    /// networks, so that it and others there can pass each other what is in files,
    /// and it does not have to come through this server every time. Say it again
    /// twice a minute, or you are not there any more.
    Meet "meet" (Changes, Needs::SignIn) -> Met {
        /// The public half of the key it has for this, as 64 letters and digits.
        key: String,
        /// Its addresses in private networks, each with how much of it is the
        /// network, such as `192.168.1.20/24`. With none, it is not there.
        at: Vec<String>,
        /// The port it listens on there. Left out while it does not.
        port: Option<u16>,
    }

    /// Which devices in the same network may have what is in a file, with a permit
    /// for each. Only for a device that said where it is with `meet`.
    Near "near" (Looks, Needs::Level(Level::Read), of r#ref) -> Nearby {
        /// The file.
        r#ref: Target,
        /// The hash of what you look for. If something else is in the file by now,
        /// nobody has it.
        hash: String,
    }

    /// The hashes of the pieces of a file, to check what another device gives you.
    /// A large file is still being read, so ask again as long as there are more.
    PieceHashes "piece_hashes" (Looks, Needs::Level(Level::Read), of r#ref) -> PieceList {
        /// The file.
        r#ref: Target,
        /// The hash of all of it.
        hash: String,
        /// How many you know already.
        #[serde(default)]
        after: u64,
    }

    /// For a device that others ask for something: whether each of them may have it
    /// at this very moment. Ask this several times a second for as long as something
    /// is on its way, and stop when the answers stop.
    MayGive "may_give" (Looks, Needs::SignIn) -> Allowed {
        /// What they showed.
        permits: Vec<Shown>,
    }

    // Programs somewhere else.

    /// Makes a code that lets a program join and stand for a node, such as the one
    /// on a computer: `nbk worker join <address> <code>`. It works once and for
    /// fifteen minutes. If another program stood for the node, that one is out as
    /// soon as the new one is in.
    JoinCode "join_code" (Changes, Needs::Level(Level::Write), of r#ref) -> CodeToJoin {
        /// The node.
        r#ref: Target,
    }

    /// The programs that stand for nodes you can open, and whether each is there
    /// right now. Where you have Write, also who is using it for what.
    Programs "programs" (Looks, Needs::SignIn) -> Vec<Program> {
        /// Only this one.
        r#ref: Option<Target>,
    }

    /// Forgets the program that stands for a node, and hangs up on it. It has to
    /// join again with a new code.
    CutOff "cut_off" (Changes, Needs::Level(Level::Write), of r#ref) -> Done {
        /// The node.
        r#ref: Target,
    }

    /// Who used the program of a node and for what, newest first. Also what goes on
    /// right now. This is for whoever may use it, and not for everybody who sees
    /// that it is there.
    Uses "uses" (Looks, Needs::Level(Level::Write), of r#ref) -> Page<UseOf> {
        /// The node.
        r#ref: Target,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// Ends something that somebody is doing with a program, such as a terminal
    /// that is still open. Whoever does it can always end it themselves.
    EndUse "end_use" (Changes, Needs::Level(Level::Write), of r#ref) -> Done {
        /// The node.
        r#ref: Target,
        /// Which use, from `programs`.
        id: String,
    }

    // Jobs.

    /// Runs something on a computer: whichever has the tags, has room, and lets you.
    /// It is tried again if you say so, and never runs twice at once. The job belongs
    /// to the node: whoever can open that sees it, with all it prints.
    StartJob "start_job" (Changes, Needs::Level(Level::Write), of r#ref) -> Job {
        /// The node it belongs to, such as a folder. At a computer, it runs on that
        /// one.
        r#ref: Target,
        /// What to call it. Left out, the beginning of what it runs.
        title: Option<String>,
        /// The image of a container, such as `alpine:3`. Without one it runs on the
        /// computer itself, which few computers allow.
        image: Option<String>,
        /// A script for the shell. It stops at the first thing that fails.
        run: Option<String>,
        /// A program and what it gets, in place of a script. With neither, the image
        /// does what it does by itself.
        #[serde(default)]
        args: Vec<String>,
        /// What it finds in its environment. Whoever sees the job can read this.
        #[serde(default)]
        env: BTreeMap<String, String>,
        /// The same for what nobody may see. It is encrypted here, taken out of what
        /// the job prints, and gone once the job is over. Whoever owns the computer
        /// that runs it could see it.
        #[serde(default)]
        secrets: BTreeMap<String, Hidden>,
        /// Files for it. It finds them where it starts.
        #[serde(default)]
        files: Vec<FileForJob>,
        /// Which files it leaves to keep, by their paths, such as `dist/app.zip` or
        /// `dist`.
        #[serde(default)]
        keep: Vec<String>,
        /// The folder for them. They go in a new one in it. Left out, the node, if it
        /// is a folder.
        into: Option<Target>,
        /// Only on computers that have all of these. Every computer has `linux`,
        /// `macos` or `windows`, `x64` or `arm64`, and `containers` if it can.
        #[serde(default)]
        tags: Vec<String>,
        /// Only on this computer.
        computer: Option<Target>,
        /// How many cores it needs. Left out, one.
        cores: Option<u32>,
        /// How much memory it needs, in bytes.
        memory: Option<u64>,
        /// After how many seconds it is ended. Left out, an hour.
        limit: Option<u32>,
        /// How often it is tried, all in all. Left out, once.
        tries: Option<u32>,
        /// How many seconds to wait before the second try. After that it is twice as
        /// long each time. Left out, ten.
        wait: Option<u32>,
    }

    /// Jobs, newest first: all that you can see, or those of one node.
    Jobs "jobs" (Looks, Needs::SignIn) -> Page<Job> {
        /// Only what belongs to this node.
        r#ref: Option<Target>,
        /// Only what ran on this computer.
        computer: Option<Target>,
        /// Only what is waiting, running, done, failed or stopped.
        state: Option<JobState>,
        /// Where the last page ended.
        after: Option<String>,
        /// How many at most.
        limit: Option<usize>,
    }

    /// One job.
    GetJob "get_job" (Looks, Needs::SignIn) -> Job {
        /// The job.
        id: String,
    }

    /// What a job printed, bit by bit, also while it runs. Colors stay, and everything
    /// else that a terminal would obey is taken out.
    JobOutput "job_output" (Looks, Needs::SignIn) -> Printed {
        /// The job.
        id: String,
        /// Which try. Left out, the last one.
        turn: Option<u32>,
        /// Where the last piece ended. Left out, from the start.
        after: Option<u64>,
        /// Only about the last so many bytes, if there is no `after`.
        last: Option<u64>,
        /// If there is nothing new yet, how many seconds to wait for something, 25 at
        /// most.
        wait: Option<u32>,
        /// Leaves out the colors as well.
        #[serde(default)]
        plain: bool,
    }

    /// Stops a job. If it runs, it gets five seconds to end by itself.
    StopJob "stop_job" (Changes, Needs::SignIn) -> Job {
        /// The job.
        id: String,
    }

    /// Runs a job that is over once more, as a new one and as you. Not one with
    /// secrets, because those are gone.
    RunJobAgain "run_job_again" (Changes, Needs::SignIn) -> Job {
        /// The job.
        id: String,
    }

    // Using a computer.

    /// Runs a command on a computer, and gives back what it printed once it is over.
    /// This is for something short. A job is for what takes long, or has to be tried
    /// again. It counts as a terminal: the computer decides whether you get one.
    RunCommand "run_command" (Changes, Needs::Level(Level::Write), of r#ref) -> Ran {
        /// The computer.
        r#ref: Target,
        /// What to run, for the shell there.
        run: String,
        /// What it reads.
        input: Option<String>,
        /// After how many seconds it is ended, 600 at most. Left out, 60.
        seconds: Option<u32>,
    }

    /// The terminals that you have open on a computer, also those you do not look at
    /// right now. `end_use` ends one.
    Terminals "terminals" (Looks, Needs::Level(Level::Write), of r#ref) -> Vec<OpenTerminal> {
        /// The computer.
        r#ref: Target,
    }

    /// Takes a picture of the screen of a computer. Whoever sits there sees that
    /// somebody looks. Over MCP you get to see it.
    SeeScreen "see_screen" (Looks, Needs::Level(Level::Write), of r#ref) -> ScreenShot {
        /// The computer.
        r#ref: Target,
        /// Which screen, if there are several. Left out, 0, which is the first.
        #[serde(default)]
        screen: usize,
    }

    /// Uses the mouse and the keyboard of a computer, and takes a picture of what came
    /// of it. Whoever sits there sees that somebody does, and can end it.
    UseScreen "use_screen" (Changes, Needs::Level(Level::Write), of r#ref) -> ScreenShot {
        /// The computer.
        r#ref: Target,
        /// Which screen, if there are several. Left out, 0, which is the first.
        #[serde(default)]
        screen: usize,
        /// What to do, one after the other. Places are dots of the picture that
        /// `see_screen` gives.
        acts: Vec<ScreenAct>,
    }

    /// Copies files and folders, with everything in them: from a computer into the
    /// tree, from the tree to a computer, or anywhere else you may write. It goes on by
    /// itself, and `copies` says how far it is. A name that is taken gets a number.
    Copy "copy" (Changes, Needs::SignIn) -> Copying {
        /// What to copy. You need Read there, and Write for what is on a computer.
        from: Vec<Target>,
        /// The folder to copy it to. You need Write there.
        to: Target,
    }

    /// What you are copying from this device, and what you copied in the last hour.
    Copies "copies" (Looks, Needs::SignIn) -> Vec<Copying> {}

    /// Stops copying. What was copied already stays.
    StopCopy "stop_copy" (Changes, Needs::SignIn) -> Done {
        /// Its ID.
        id: String,
    }

    /// Tells you when something changes, as it happens.
    Watch "watch" (Looks, Needs::SignIn, with Events) -> Event {
        /// What to watch, each with everything in it. Left out, everything you
        /// can open. Who is there and messages come only for nodes named here.
        #[serde(default)]
        on: Vec<Target>,
        /// The number of the last change you know, to hear about later ones
        /// first.
        after: Option<i64>,
    }
}
