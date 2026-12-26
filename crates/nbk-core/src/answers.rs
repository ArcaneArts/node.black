//! What operations answer. Every type here is sent as it is, by every door.

use crate::{Level, Limits, NodeId, Ref, Rev, Share, Target, Time, UserId};
use nbk_driver::{Blob, Fields, Health, Holds, JobState, Kind, Record, Stat, Value};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Gives an answer the same traits as all the others.
macro_rules! answers {
    ($($(#[$about:meta])* $what:ident $name:ident $body:tt)*) => {$(
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
        $(#[$about])*
        pub $what $name $body
    )*};
}

/// One part of a long list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "{T}Page")]
pub struct Page<T> {
    /// What is on this page.
    pub items: Vec<T>,
    /// Send this as `after` to get the next page. Null at the end.
    pub next: Option<String>,
}

answers! {
    /// It worked, and there is nothing more to say.
    struct Done {}

    /// An avatar, by name.
    struct UserName {
        /// Its ID.
        pub id: UserId,
        /// What people call it.
        pub name: String,
    }

    /// A connection, by name.
    struct Through {
        /// The connection.
        pub id: String,
        /// The name it was given, such as `Claude on my laptop`.
        pub name: String,
    }

    /// Who did something: "Sam", "Sam, through Claude" or "Dana, as Sam".
    struct Who {
        /// The avatar. Null when a node did it by itself.
        pub user: Option<UserName>,
        /// The AI, script or device they used, if it has a name.
        pub through: Option<Through>,
        /// Who it really was, if someone acted as this avatar.
        pub really: Option<UserName>,
        /// What they are called if they have no avatar here, such as the author of
        /// something that was brought in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub name: Option<String>,
    }

    /// A node, by name.
    struct Crumb {
        /// The node.
        pub r#ref: Ref,
        /// Its name.
        pub name: String,
    }

    /// A color without how light it is. That is for whoever shows it to work out, so
    /// that it can be seen on what is behind it.
    #[derive(Copy, Eq, Default)]
    struct Shade {
        /// The hue in degrees, up to 359, as in OKLCH: 30 is red, 145 green and 260 blue.
        pub hue: u16,
        /// How much of it there is, up to 100. With 0 there is no color.
        pub saturation: u8,
    }

    /// How a node looks to everybody who sees it, where somebody chose that. It has an
    /// emoji or a picture, and never both.
    #[derive(Eq, Default)]
    struct Look {
        /// Its color.
        pub color: Option<Shade>,
        /// One emoji, in front of its name.
        pub emoji: Option<String>,
        /// A small picture, as a blob. Read it with `read`, the node as `ref` and this
        /// as `blob`.
        pub picture: Option<String>,
    }

    /// A node, or something a driver lists inside one.
    struct Entry {
        /// What to point at it with.
        pub r#ref: Ref,
        /// Its name.
        pub name: String,
        /// Its kind, from a driver's manifest. For something a driver lists,
        /// `folder`, `file` or a word of the driver's own.
        pub kind: String,
        /// Whether other nodes can be in it.
        pub holds_nodes: bool,
        /// What you may do with it. Null if you can only see that it is there.
        /// Then everything below is empty as well.
        pub level: Option<Level>,
        /// The way to it, starting at the highest folder you can open. Names
        /// above that are not told.
        pub above: Vec<Crumb>,
        /// The revision of its place, settings, access and contents. Null for
        /// something a driver lists.
        pub rev: Option<Rev>,
        /// The revision of the records in it, if it keeps any.
        pub inside: Option<Rev>,
        /// The size of its contents, if it has any.
        pub bytes: Option<u64>,
        /// The hash of its contents, so that a device knows whether it has them.
        pub hash: Option<String>,
        /// Its size with everything in it. Null if there is something in it that
        /// you may not open, because the number would tell.
        pub total: Option<u64>,
        /// When it was made.
        pub made: Option<Time>,
        /// When it, or something in it, last changed.
        pub changed: Option<Time>,
        /// Who changed it last.
        pub changed_by: Option<Who>,
        /// Whether it is limited to its own list of people.
        pub limited: bool,
        /// Where it leads, if it is a link.
        pub link: Option<Ref>,
        /// How it looks, if somebody chose that. See `customize`.
        pub look: Option<Look>,
        /// For a folder: whether you would find anything in it. Null if that is not
        /// known, because nobody has looked into it on another server yet, and for
        /// what a driver lists.
        pub filled: Option<bool>,
        /// Set if it is in the trash, by itself or with a folder it is in.
        pub trashed: Option<Trashed>,
        /// What else its driver says about it. Only for something a driver
        /// lists.
        pub facts: Fields,
        /// How it is doing over there, if it is in a folder that is on another
        /// server, or is such a folder.
        pub away: Option<Away>,
    }

    /// Something in a folder on another server, and how that and the tree are in
    /// line.
    #[derive(Eq, Default)]
    struct Away {
        /// When somebody last looked at what is in this folder over there. Null for
        /// a file, and for a folder nobody has looked into.
        pub looked: Option<Time>,
        /// Whether something about it was changed here that is not over there yet.
        pub waiting: bool,
        /// What is in the way of that, or of looking there, if something is.
        pub trouble: Option<String>,
        /// For a file that nobody has read since it was found over there: a mark in
        /// place of `hash`. With other contents it is another one.
        pub mark: Option<String>,
        /// Whether a file as it is now would be gone for good if somebody replaced it.
        /// It is larger than what is kept of this folder. For the same reason it
        /// cannot go to the trash, and only an Admin can delete it.
        pub no_way_back: bool,
    }

    /// How something got into the trash.
    struct Trashed {
        /// Who put it there.
        pub by: Who,
        /// When.
        pub at: Time,
    }

    /// Everything there is to know about using a node.
    struct Description {
        /// The node.
        pub entry: Entry,
        /// Its kind: records, actions with their input, and shapes. Null if the
        /// driver is gone.
        pub kind: Option<Kind>,
        /// The operations you may use on it.
        pub operations: Vec<String>,
        /// The actions you may use on it.
        pub actions: Vec<String>,
    }

    /// Something that was made.
    struct Made {
        /// The new node.
        pub entry: Entry,
        /// What its driver had to say.
        pub reply: Value,
    }

    /// What a search found.
    struct Hits {
        /// Best first.
        pub items: Vec<Hit>,
        /// Send this as `after` to get the next page. Null at the end.
        pub next: Option<String>,
        /// Whether something that you can open, in the place you asked about, was
        /// not read yet. Then nothing found does not mean that nothing is there.
        /// Ask again in a moment.
        pub reading: bool,
    }

    /// Something that was found by its text.
    struct Hit {
        /// Where it is. For a comment, the conversation it is in.
        pub r#ref: Ref,
        /// The node it is in, or is.
        pub entry: Entry,
        /// What to show as its title.
        pub title: String,
        /// Where in the title the words are, counted as in `marks`.
        pub title_marks: Vec<(usize, usize)>,
        /// The text around what was found, in one line.
        pub text: String,
        /// Where in that text the words are: the first character of each, and
        /// the one after its last. Counted in units of UTF-16, as browsers do.
        pub marks: Vec<(usize, usize)>,
        /// How many characters of its whole text come before that piece, counted
        /// the same way. Null if it has no text.
        pub at: Option<u64>,
        /// When it happened or was written, if that means something.
        pub when: Option<Time>,
        /// Who wrote or sent it, or changed it last, if that is somebody here.
        pub by: Option<UserName>,
        /// Who it is from, if that is nobody here: a name, an address, or both.
        pub from: Option<String>,
        /// Which page, slide or sheet the words are on, if it has any.
        pub page: Option<OnPage>,
    }

    /// A page, slide or sheet of something long.
    struct OnPage {
        /// Counted from 1.
        pub number: u32,
        /// What it is called, such as `Page 4` or `Costs`.
        pub name: String,
    }

    /// What to suggest names of.
    #[derive(Copy, Eq)]
    #[serde(rename_all = "snake_case")]
    enum Suggested {
        /// Nodes and people.
        All,
        /// Only nodes.
        Nodes,
        /// Only what others can be put in.
        Folders,
        /// Only avatars.
        People,
    }

    /// A name that fits what was typed.
    struct Suggestion {
        /// The node. For a person, their folder.
        pub r#ref: Ref,
        /// Its name, or what people call them.
        pub name: String,
        /// Its kind. Empty for a person.
        pub kind: String,
        /// How it looks, if somebody chose that.
        pub look: Option<Look>,
        /// For a folder: whether you would find anything in it.
        pub filled: Option<bool>,
        /// Who it is, if it is an avatar.
        pub user: Option<UserName>,
        /// The way to it, starting at the highest folder you can open. Empty for
        /// a person.
        pub above: Vec<Crumb>,
        /// Where in the name the letters are that were typed. The first of each,
        /// and the one after its last, in units of UTF-16.
        pub marks: Vec<(usize, usize)>,
    }

    /// Something that points at a node.
    struct Backlink {
        /// The exact place, such as one record.
        pub r#ref: Ref,
        /// The node it is in, or is.
        pub entry: Entry,
    }

    /// The settings of a node.
    struct Settings {
        /// The revision they belong to.
        pub rev: Rev,
        /// The most that may be in it, in bytes. Null for no limit of its own.
        pub quota: Option<u64>,
        /// Servers in private networks that drivers may connect to. Only the top
        /// of the organization has them, and only its Admins see them.
        pub servers: Vec<String>,
        /// What its driver uses.
        pub own: Value,
    }

    /// How the backups of an organization are doing.
    #[derive(Eq)]
    struct Backups {
        /// Whether somebody said that the key is written down somewhere else.
        /// Without it nobody can read the files or open a backup.
        pub key_saved: bool,
        /// The file with the key, on the computer that runs the server. The key
        /// itself is only shown there, with `nbk key`.
        pub key_at: String,
        /// Whether that is on another disk than everything else. If it is not,
        /// whoever has the disk has both.
        pub key_apart: bool,
        /// Whether files from before they were encrypted are still being encrypted.
        pub encrypting: bool,
        /// Where backups go.
        pub places: Vec<BackupPlace>,
        /// What is damaged in the organization itself, in words. The backups keep it
        /// as it was before.
        pub troubles: Vec<String>,
    }

    /// A place that backups go to.
    #[derive(Eq)]
    struct BackupPlace {
        /// The folder on the computer that runs the server, or an address such as
        /// `sftp://sam@nas.home/srv/backup`. The same one works with `nbk restore`.
        pub path: String,
        /// What kind of place it is.
        pub way: BackupWay,
        /// The server, if it is another one.
        pub server: Option<String>,
        /// The folder there, or the bucket. For a folder here it is the same as `path`.
        pub folder: String,
        /// The access key of a bucket, or the name to sign in with. The password is
        /// never shown.
        pub user: Option<String>,
        /// The region of a bucket.
        pub region: Option<String>,
        /// The key that an SFTP server showed the first time.
        pub server_key: Option<String>,
        /// Whether it is on the same disk as the organization, so that one broken disk
        /// takes both.
        pub same_disk: bool,
        /// Whether nothing can be removed there, because whoever signs in may not. Then
        /// old moments stay, and it only grows.
        pub keeps_all: bool,
        /// How many minutes there are between two backups.
        pub every: u32,
        /// Everything until then is safe. Null if there is no backup yet.
        pub good: Option<Time>,
        /// How many moments the organization can be brought back to.
        pub states: u64,
        /// Set if it does not work.
        pub failing: Option<Failing>,
    }

    /// What kind of place backups go to.
    #[derive(Copy, Eq)]
    #[serde(rename_all = "snake_case")]
    enum BackupWay {
        /// A folder on the computer that runs the server, best on another disk.
        Folder,
        /// A bucket at Amazon, or at any other service that speaks S3.
        S3,
        /// A folder on another server, over SSH.
        Sftp,
    }

    /// Something that does not work any more.
    #[derive(Eq)]
    struct Failing {
        /// Since when.
        pub since: Time,
        /// Why, in words.
        pub why: String,
    }

    /// The contents of a node, or of something in one.
    struct Contents {
        /// A name for it as a file, with the ending.
        pub name: String,
        /// The revision these are from.
        pub rev: Option<Rev>,
        /// The hash and full size, if they are stored as they are.
        pub blob: Option<Blob>,
        /// How many bytes follow.
        pub bytes: Option<u64>,
        /// The contents, if they are text, were not too long, and are not sent
        /// next to this.
        pub text: Option<String>,
    }

    /// One record, and when it was that way.
    struct Found {
        /// The record.
        pub record: Record,
        /// The revision of the records it is from.
        pub rev: Rev,
    }

    /// Some records.
    struct Records {
        /// The records.
        pub items: Vec<Record>,
        /// The revision they are from.
        pub rev: Rev,
        /// Whether there are more after the last one.
        pub more: bool,
    }

    /// What a device hears that said where it is.
    struct Met {
        /// Whether devices may pass anything to each other here. An Admin can turn
        /// that off for everybody.
        pub on: bool,
        /// Whether somebody else is in the same network. Otherwise there is no
        /// reason to listen.
        pub near: bool,
    }

    /// Who may have what is in a file.
    struct Nearby {
        /// How long each piece is, in bytes. The last one is shorter.
        pub piece: u64,
        /// Whom to ask, the best first.
        pub from: Vec<Giver>,
    }

    /// Another device in the same network.
    struct Giver {
        /// The public half of its key. Whoever answers has to have the other half.
        pub key: String,
        /// Where it listens, in networks that both are in.
        pub at: Vec<String>,
        /// What to show it. It is for this file, you and that device, and worth
        /// nothing to anybody else.
        pub permit: String,
        /// Take it only if it has all of it. Otherwise it may have begun to look for
        /// it after you did, and be waiting for you.
        pub whole: bool,
    }

    /// The hashes of some pieces, in order.
    struct PieceList {
        /// SHA-256 of each, as 64 letters and digits.
        pub hashes: Vec<String>,
        /// Whether there are more, now or in a moment.
        pub more: bool,
    }

    /// What somebody showed a device, to get something from it.
    #[derive(Eq)]
    struct Shown {
        /// The permit.
        pub permit: String,
        /// The public half of the key they came with.
        pub key: String,
    }

    /// Who may have something at this moment.
    struct Allowed {
        /// Another one after every start of the server. `at` counts from there.
        pub run: String,
        /// When the server looked, in milliseconds since it was started.
        pub at: u64,
        /// For each that was asked about, what to give, or nothing. Nobody says why
        /// not.
        pub permits: Vec<Option<Blob>>,
    }

    /// Records that changed, for a device that keeps a copy.
    struct ChangedRecords {
        /// The records.
        pub items: Vec<ChangedRecord>,
        /// The revision this has everything up to. Send it as `after` for what
        /// comes next.
        pub rev: Rev,
        /// Whether there is more already.
        pub more: bool,
    }

    /// A record that changed.
    struct ChangedRecord {
        /// The type of record.
        pub kind: String,
        /// Its ID.
        pub id: String,
        /// The revision that changed it last.
        pub rev: Rev,
        /// What it is now. Null if it was removed.
        pub record: Option<Record>,
    }

    /// How far an upload in parts has come.
    struct Uploaded {
        /// How many bytes are there. Send what comes after them.
        pub have: u64,
        /// What to mention it by, once all of it is there.
        pub blob: Option<Blob>,
    }

    /// What an action did.
    struct Called {
        /// The driver's answer.
        pub reply: Value,
        /// The revision now.
        pub rev: Rev,
        /// The number of the change, for taking it back. Null if nothing
        /// changed.
        pub change: Option<i64>,
    }

    /// One of several actions in one step.
    #[serde(deny_unknown_fields)]
    struct OneCall {
        /// The action.
        pub action: String,
        /// The ID of the record to use it on, if it works on records.
        #[serde(default)]
        pub on: Option<String>,
        /// What the action asks for.
        #[serde(default)]
        pub input: Fields,
        /// A name for what it answers, such as `list`. A later call can say
        /// `@list` in place of a text, or `@list.id` for a part of the answer.
        #[serde(default)]
        pub name: Option<String>,
    }

    /// What several actions did in one step.
    struct CalledAll {
        /// What the driver answered to each.
        pub replies: Vec<Value>,
        /// The revision now.
        pub rev: Rev,
        /// The number of the change, for taking it back. Null if nothing changed.
        pub change: Option<i64>,
    }

    /// What came of changes that were made somewhere else.
    struct Merged {
        /// The revision now.
        pub rev: Rev,
        /// Values that somebody else had changed in the meantime. The ones that
        /// were sent took their place, because they came last.
        pub replaced: Vec<Replaced>,
        /// Records that were to be removed and are still there, because somebody
        /// had changed them since. An edit is worth more than a removal by a
        /// device that did not know of it.
        pub kept: Vec<Ref>,
    }

    /// A value that gave way to a later one.
    struct Replaced {
        /// The record.
        pub r#ref: Ref,
        /// The field.
        pub field: String,
        /// What it was.
        pub was: Value,
        /// Who had set it.
        pub by: Who,
    }

    /// How a node is doing.
    struct Status {
        /// Whether it works.
        pub health: Health,
        /// Numbers its driver knows, such as how much is unread.
        pub stats: Vec<Stat>,
    }

    /// A file from another service, and what becomes of it here.
    struct Import {
        /// Its ID.
        pub id: String,
        /// The file.
        pub file: Crumb,
        /// The other files that belong to it, if it came in several.
        #[serde(default)]
        pub with: Vec<Crumb>,
        /// The service it is from, such as `Slack`. Empty while that is not known.
        pub service: String,
        /// How far it is.
        pub state: ImportState,
        /// Why it stopped or cannot be read, in words. Null if nothing is wrong.
        pub why: Option<String>,
        /// What it will be called here, or is.
        pub name: String,
        /// What is in the file, all together.
        pub holds: Vec<ImportCount>,
        /// What each thing in it becomes.
        pub parts: Vec<ImportPart>,
        /// What does not come along, and why.
        pub left: Vec<ImportLeft>,
        /// How much is done, out of `total`.
        pub done: u64,
        /// How much there is to do.
        pub total: u64,
        /// The folder it goes into, once that is chosen.
        pub to: Option<Ref>,
        /// What was made. Everything else is in one of these.
        pub made: Vec<Crumb>,
        /// When somebody last looked into it, started it or went on with it.
        pub began: Time,
        /// When all of it was done.
        pub ended: Option<Time>,
    }

    /// How far an import is.
    #[derive(Copy, Eq)]
    #[serde(rename_all = "snake_case")]
    enum ImportState {
        /// The file is being read. Nothing is made yet.
        Reading,
        /// It is known what is in the file. `run_import` starts it.
        Ready,
        /// It is under way.
        Running,
        /// It stopped halfway. `run_import` goes on.
        Stopped,
        /// All of it is here.
        Done,
        /// The file cannot be read.
        Failed,
    }

    /// How many there are of something, in words: 4,310 `messages`.
    #[derive(Eq)]
    struct ImportCount {
        /// What.
        pub what: String,
        /// How many.
        pub count: u64,
    }

    /// One thing in a file from another service.
    struct ImportPart {
        /// Its ID, to leave it out.
        pub id: String,
        /// Its name.
        pub name: String,
        /// The kind of node it becomes.
        pub kind: String,
        /// Whether it was closed to others there. Then it only comes along if
        /// somebody asks for it, and never where others can read it.
        pub closed: bool,
        /// Whether it comes along, by what was chosen so far.
        pub on: bool,
        /// What is in it.
        pub holds: Vec<ImportCount>,
        /// How much of it is done, out of `total`.
        pub done: u64,
        /// How much there is to do.
        pub total: u64,
        /// What it became.
        pub made: Option<Ref>,
    }

    /// Something that is left out.
    #[derive(Eq)]
    struct ImportLeft {
        /// What, in words.
        pub what: String,
        /// How many of them, if somebody counted.
        pub count: Option<u64>,
        /// Why, or what happens with it instead.
        pub why: String,
    }

    /// Who can open a node, and why.
    struct Access {
        /// The node.
        pub r#ref: Ref,
        /// Its revision.
        pub rev: Rev,
        /// Everybody who has access, highest level first.
        pub users: Vec<Has>,
        /// Whether only Admins come in from above.
        pub limited: bool,
        /// Who would come in from above if it was not limited.
        pub kept_out: Vec<Has>,
        /// Who asked for access. Only told to Admins.
        pub asked: Vec<Asked>,
        /// Links that show this to anybody who has them. Only told to Admins.
        pub links: Vec<OpenLink>,
    }

    /// A link that shows something to anybody who has it.
    struct OpenLink {
        /// Its ID. The link itself was only shown once.
        pub id: String,
        /// The name it was given.
        pub name: String,
        /// What it leads to: this node, or a folder that this is in. Null for a
        /// folder above that whoever asks cannot open.
        pub to: Option<Crumb>,
        /// Who made it. It ends when they are not an Admin there any more.
        pub by: UserName,
        /// When.
        pub made: Time,
        /// When somebody last used it.
        pub used: Option<Time>,
        /// When it ends by itself.
        pub until: Option<Time>,
    }

    /// Someone who has access.
    struct Has {
        /// Who.
        pub user: UserName,
        /// What they may do, all things together.
        pub level: Level,
        /// This is their own folder, or is in it.
        pub owner: bool,
        /// What they were given at this very node.
        pub here: Option<Share>,
        /// What they have from above.
        pub above: Option<Above>,
        /// Who looks after this avatar as long as nobody signs in to it. They can
        /// connect to it, and so see what it sees.
        pub connects: Vec<UserName>,
    }

    /// A place that an avatar was given.
    struct Given {
        /// The place.
        pub entry: Entry,
        /// What they were given there.
        pub share: Share,
    }

    /// Access that comes from a folder above.
    struct Above {
        /// What was given there.
        pub share: Share,
        /// The folder. Null if you cannot open it.
        pub from: Option<Crumb>,
    }

    /// Someone who would like access.
    struct Asked {
        /// Who.
        pub user: UserName,
        /// The level that would be enough.
        pub level: Level,
        /// What they wrote, if they did.
        pub message: String,
        /// When they last tried.
        pub at: Time,
        /// How often.
        pub times: u32,
    }

    /// An avatar: somebody in the organization. A person signs in to it, or an AI
    /// connects to it over MCP, or both. That makes no difference to anything
    /// else.
    struct User {
        /// Its ID. Its folder is the node with the same ID.
        pub id: UserId,
        /// The name of its folder, which a person also signs in with.
        pub handle: String,
        /// What people call it.
        pub name: String,
        /// Whether a person can sign in to it.
        pub person: bool,
        /// Since when it is the person who signs in to it now, if one does. Before
        /// that it was somebody else, or nobody.
        pub since: Option<Time>,
        /// Whether something is connected to it over MCP.
        pub mcp: bool,
        /// Whether it can be used.
        pub state: UserState,
        /// A picture, as a blob. Read it with `read`, the avatar as `ref` and this
        /// as `blob`.
        pub picture: Option<String>,
        /// What they say they are up to, until it ends.
        pub status: Option<UserStatus>,
        /// Whether they want to have quiet right now. Notices reach them without
        /// a sound.
        pub quiet: bool,
        /// Who looks after it as long as nobody signs in to it. They can connect to
        /// it, and so see what it sees.
        pub connects: Vec<UserName>,
        /// When it was made.
        pub made: Time,
    }

    /// What somebody says they are up to.
    struct UserStatus {
        /// A few words, or nothing.
        pub text: String,
        /// An emoji, or nothing.
        pub emoji: String,
        /// When it ends by itself.
        pub until: Option<Time>,
    }

    /// Whether an avatar can be used.
    #[derive(Copy, Eq)]
    #[serde(rename_all = "snake_case")]
    enum UserState {
        /// It was made, and has never had a way in.
        New,
        /// Everything is as usual.
        On,
        /// It was turned off.
        Off,
        /// It was removed. Its name is kept for history.
        Gone,
    }

    /// What removing an avatar did, or would do.
    struct Removal {
        /// Who was removed.
        pub user: UserName,
        /// Who has their things now.
        pub to: UserName,
        /// The folder with their things. Null if there were none, and in a
        /// preview.
        pub folder: Option<Entry>,
        /// How many things are straight in it.
        pub things: u64,
        /// What all of it takes up.
        pub bytes: u64,
        /// Where they were Admin, and the other person is now. Not at the top and
        /// not in the folders of other people.
        pub admin_of: Vec<Crumb>,
        /// How many more of those there are that you cannot open.
        pub closed: u64,
        /// How many things had been shared with them. All of that has ended.
        pub shares: u64,
        /// How many browsers, devices and keys were cut off. Also what they had
        /// connected to avatars they looked after, because they still have those
        /// keys.
        pub connections: u64,
        /// The avatars that lost something that way.
        pub avatars: Vec<UserName>,
    }

    /// Who you are here.
    struct Me {
        /// Your avatar.
        pub user: User,
        /// What you are using.
        pub through: Option<Connection>,
        /// Who you really are, while you act as someone else.
        pub really: Option<UserName>,
        /// The top of the tree.
        pub top: Crumb,
        /// What you may do at the top. Null if you can only open things deeper.
        pub level: Option<Level>,
        /// The folder everybody's avatar is in.
        pub users: Ref,
        /// Notices you have not seen.
        pub unseen: u64,
        /// The time zone of your avatar, such as `Europe/Berlin`. It counts for
        /// what happens while you are away, such as reminders. For what you do
        /// yourself, that of your device counts.
        pub zone: String,
        /// Whether you chose it. If not, it follows the device you used last.
        pub zone_chosen: bool,
        /// How programs get in over SSH. Null if this server does not listen for it.
        pub ssh: Option<OverSsh>,
    }

    /// How programs get in over SSH.
    struct OverSsh {
        /// The port, at the same name as everything else.
        pub port: u16,
        /// What `ssh` shows the first time, to compare: `SHA256:…`.
        pub fingerprint: String,
        /// The public key of the server, for a `known_hosts` file.
        pub key: String,
    }

    /// A way in for someone who cannot sign in yet.
    struct Invitation {
        /// Whose avatar it opens.
        pub user: User,
        /// The secret part of the link. It is shown once and works once.
        pub code: String,
        /// When it stops working.
        pub until: Time,
    }

    /// Something that acts as an avatar: a browser, a device, a key or MCP.
    struct Connection {
        /// Its ID.
        pub id: String,
        /// Whose avatar it uses.
        pub user: UserName,
        /// The name it was given.
        pub name: String,
        /// What it is.
        pub kind: ConnectionKind,
        /// What it may use.
        pub limits: Limits,
        /// Who connected it, which can be whoever looks after the avatar.
        pub made_by: UserName,
        /// When.
        pub made: Time,
        /// When it was last used.
        pub used: Option<Time>,
        /// When it ends by itself.
        pub until: Option<Time>,
        /// Whether it works. One that was cut off can be let in again.
        pub on: bool,
        /// For an SSH key, how `ssh-keygen -l` shows it: `SHA256:…`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fingerprint: Option<String>,
    }

    /// What a connection is.
    #[derive(Copy, Eq)]
    #[serde(rename_all = "snake_case")]
    enum ConnectionKind {
        /// What an AI app comes through. An avatar has one, and it can do what the
        /// avatar can.
        #[serde(alias = "ai")]
        Mcp,
        /// A key for a script.
        Key,
        /// A computer or phone that keeps copies.
        Device,
        /// Someone signed in with a browser.
        Browser,
        /// A link that shows one thing to anybody who has it. Only `make_link`
        /// makes one.
        Link,
    }

    /// One of the two ways in that an avatar can have.
    #[derive(Copy, Eq)]
    #[serde(rename_all = "snake_case")]
    enum WayKind {
        /// What a person signs in with: passkeys, an authenticator app and the
        /// codes they keep.
        Person,
        /// The one MCP connection.
        Mcp,
    }

    /// A new connection, with the key to use it.
    struct Connected {
        /// The connection.
        pub connection: Connection,
        /// The key. It is shown once.
        pub key: String,
    }

    /// Something that happened: one entry in the history of a node, in the list
    /// of activity, and in what a device reads to catch up.
    struct Happened {
        /// The number of the change, which only goes up. Null if something was
        /// said and nothing changed.
        pub change: Option<i64>,
        /// What it happened to.
        pub r#ref: Ref,
        /// What that was called.
        pub name: String,
        /// Who did it.
        pub who: Who,
        /// When.
        pub at: Time,
        /// What was changed.
        pub what: What,
        /// The revision it made, for looking at how things were.
        pub rev: Option<Rev>,
        /// The same in words.
        pub said: Vec<Said>,
        /// Whether you can take it back.
        pub can_undo: bool,
    }

    /// What happened while a device was away.
    struct CaughtUp {
        /// What happened.
        pub items: Vec<Happened>,
        /// Every node in `items`, once, as it is now. One that is missing is
        /// gone, or closed to you. Also the folders that something came into or went
        /// out of, because they may be empty now, or not any more.
        pub entries: Vec<Entry>,
        /// The number this has everything up to, also if the last ones are not
        /// for you to see. Send it as `after` for what comes next.
        pub last: i64,
        /// Whether there is more already.
        pub more: bool,
        /// Whether what you may open or change may be different since, also
        /// because time ran out, or because something was moved or put in the
        /// trash together with a folder you cannot see. `items` cannot say what,
        /// so look again at everything you keep.
        pub access: bool,
        /// Stands for the change with the number `last`. Send it as `seen`,
        /// together with that number.
        #[serde(default)]
        pub mark: String,
        /// Whether the server was put back from a backup that does not have the
        /// change you know. Then nothing is listed, and every revision you were told
        /// may mean something else now. Look again at everything you keep. What is
        /// missing here may be only on your device.
        #[serde(default)]
        pub restored: bool,
        /// Whether somebody else may have lost access to something you can open. A
        /// server that is put back from a backup from before this has forgotten it,
        /// and lets them in again. So whatever is missing there then must not go
        /// back by itself, or they would see what they never could.
        #[serde(default)]
        pub lost_access: bool,
        /// Another one each time the server starts. If it is not the one you know,
        /// the same goes for what other answers told you since you last asked for
        /// changes, because no number stands for that yet.
        #[serde(default)]
        pub started: String,
    }

    /// What a change changed.
    #[derive(Copy, Eq)]
    #[serde(rename_all = "snake_case")]
    enum What {
        /// It was made.
        Made,
        /// Its contents.
        Contents,
        /// Records in it.
        Records,
        /// Its name, or the folder it is in.
        Place,
        /// Its settings.
        Settings,
        /// Who has access.
        Access,
        /// Its color, its emoji or its picture.
        Look,
        /// The avatar it is.
        Account,
        /// It was put in the trash.
        Trashed,
        /// It was taken out of the trash.
        Restored,
        /// It was removed for good.
        Deleted,
        /// Nothing. Something was only said.
        Nothing,
    }

    /// A sentence about something that happened, in parts, so that every reader
    /// sees times in their own time zone and people by their name now.
    #[derive(Default)]
    struct Said {
        /// Which sentence, for programs.
        pub id: String,
        /// What follows after the name of whoever did it, with places for
        /// values: `moved {title} to {start}`.
        pub text: String,
        /// The values.
        pub values: Fields,
        /// What the values are, where that is known and not plain text.
        pub holds: BTreeMap<String, Holds>,
        /// Who did it, if that is somebody else than who the whole change is by.
        /// It happens when two people change what is in one folder at the same
        /// moment.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub who: Option<Who>,
    }

    /// What came of taking changes back.
    struct Undone {
        /// The changes that were taken back, by number.
        pub changes: Vec<i64>,
        /// The changes this made in turn. Undoing those puts everything back.
        /// Empty if it was only a preview.
        pub by: Vec<i64>,
        /// What was left as it is, and why.
        pub skipped: Vec<Skipped>,
    }

    /// Something that was not undone.
    struct Skipped {
        /// The change.
        pub change: i64,
        /// What it had changed.
        pub r#ref: Ref,
        /// What that is called.
        pub name: String,
        /// Why it was left alone.
        pub why: Skip,
    }

    /// Why something was not undone.
    #[serde(tag = "why", rename_all = "snake_case")]
    enum Skip {
        /// Someone else changed the same thing afterwards.
        ChangedSince {
            /// Who.
            who: Who,
            /// When.
            at: Time,
        },
        /// It reached something outside, or it is not kept what was there.
        CannotBeUndone,
        /// You may not change this.
        NoAccess,
        /// It is gone.
        Gone,
    }

    /// Someone opened something. Opening it again within a few minutes counts
    /// in the same line.
    struct Opened {
        /// What was opened.
        pub r#ref: Ref,
        /// What it is called.
        pub name: String,
        /// Who opened it.
        pub who: Who,
        /// What they did with it, such as `copied something`, if that is more than
        /// opening it.
        pub did: Option<String>,
        /// When first.
        pub at: Time,
        /// When last.
        pub last: Time,
        /// How often.
        pub times: u32,
    }

    /// A folder in which somebody opened things.
    struct OpenedIn {
        /// The folder, or something else that holds more than one thing.
        pub folder: Crumb,
        /// How often they opened it, or anything in it.
        pub times: u64,
        /// When last.
        pub last: Time,
    }

    /// What a node takes up, with everything in it.
    struct Usage {
        /// The node.
        pub r#ref: Ref,
        /// What is there now, in bytes.
        pub now: u64,
        /// What only older versions still have.
        pub old: u64,
        /// What is in the trash.
        pub trash: u64,
        /// The same by label, such as `attachments`, largest first.
        pub labels: Vec<Label>,
        /// The most it may take up. Null for no limit of its own.
        pub quota: Option<u64>,
        /// What is straight inside, largest first.
        pub inside: Vec<Size>,
    }

    /// Bytes under one label.
    struct Label {
        /// What the driver called them.
        pub label: String,
        /// What is there now.
        pub now: u64,
        /// What only older versions still have.
        pub old: u64,
    }

    /// Something in a folder, and what it takes up.
    struct Size {
        /// The node.
        pub r#ref: Ref,
        /// Its name.
        pub name: String,
        /// Everything in it together, old versions too.
        pub bytes: u64,
    }

    /// A conversation about a node, or about a place in one. A ref to it is
    /// `node:k29x#_talk/` and its ID.
    struct Thread {
        /// Its ID.
        pub id: String,
        /// What it is about.
        pub r#ref: Ref,
        /// Where in the contents, as it was sent: a passage, a point in a picture.
        /// Its meaning is agreed between the screens that show this kind.
        pub place: Value,
        /// The words it is about, if it is about some, and where they are now.
        pub passage: Option<Passage>,
        /// The revision of the contents it was written about.
        pub rev: Option<Rev>,
        /// What was said, oldest first.
        pub remarks: Vec<Remark>,
        /// Set once somebody marked it as done.
        pub resolved: Option<Resolved>,
    }

    /// Words in a text that somebody wrote about.
    struct Passage {
        /// The words, as they were then.
        pub quote: String,
        /// Where they are now. Null if they are gone. They are found again if
        /// somebody puts them back.
        pub at: Option<Span>,
        /// The revision of the contents that this is true for. Null for something
        /// a driver lists.
        pub rev: Option<Rev>,
    }

    /// A part of a text. Positions count like in JavaScript, with one for the end
    /// of a line.
    #[derive(Copy, Eq)]
    struct Span {
        /// Where it starts.
        pub from: usize,
        /// Where it ends.
        pub to: usize,
        /// The line it starts in, from 1.
        pub line: usize,
        /// The line it ends in.
        pub to_line: usize,
        /// Whether the words are different from what they were.
        pub changed: bool,
    }

    /// One thing somebody said.
    struct Remark {
        /// Its ID.
        pub id: String,
        /// Who said it.
        pub who: Who,
        /// When.
        pub at: Time,
        /// When it was last changed.
        pub edited: Option<Time>,
        /// The text. Refs in it are links, and a ref to an avatar mentions them.
        pub text: String,
        /// Avatars it mentions who cannot open this. They were not told.
        pub cannot_open: Vec<UserName>,
        /// Emojis people put on it, in the order they were first used.
        pub reactions: Vec<Reaction>,
    }

    /// One emoji on something somebody said.
    struct Reaction {
        /// The emoji.
        pub emoji: String,
        /// Who put it there, the first one first.
        pub who: Vec<UserName>,
    }

    /// Who marked a conversation as done.
    struct Resolved {
        /// Who.
        pub who: Who,
        /// When.
        pub at: Time,
    }

    /// Something you should know.
    struct Notice {
        /// Its ID.
        pub id: String,
        /// Who caused it, if someone did.
        pub who: Option<Who>,
        /// What it is about.
        pub r#ref: Option<Ref>,
        /// What that is called.
        pub name: Option<String>,
        /// The kind of node that is. Null for what is about no kind in particular: who asks for access, and what you cannot open any
        /// more. An app for one job shows those of its own kinds, and the app with
        /// everything shows all.
        pub kind: Option<String>,
        /// What happened.
        pub what: NoticeKind,
        /// The same in words.
        pub said: Said,
        /// A file that came with it, such as an invitation. Read it with
        /// `read_notice`.
        pub file: Option<Blob>,
        /// When it last happened.
        pub at: Time,
        /// How often. Ten times the same is one notice.
        pub times: u32,
        /// Whether you have seen it.
        pub seen: bool,
        /// It came while you wanted to have quiet. Show it, and make no sound.
        pub quiet: bool,
    }

    /// What someone is told about, and when.
    struct NoticeSettings {
        /// The hours that are quiet every week.
        pub hours: Vec<QuietHours>,
        /// The time zone they are in. `UTC` until an app has said another one.
        pub zone: String,
        /// Quiet until then.
        pub until: Option<Time>,
        /// Nodes with a choice of their own.
        pub nodes: Vec<Silenced>,
    }

    /// What somebody chose for themselves.
    struct Choices {
        /// The values, by name. What was never chosen is not in here.
        pub values: Fields,
        /// What an Admin chose for everybody. It holds where `values` has nothing.
        #[serde(default)]
        pub defaults: Fields,
    }

    /// Hours that are quiet every week.
    #[derive(Eq)]
    struct QuietHours {
        /// The days on which they start.
        pub days: Vec<Day>,
        /// When they start, in minutes after midnight.
        pub from: u16,
        /// When they end. Earlier than `from` means the next morning.
        pub to: u16,
    }

    /// A day of the week.
    #[derive(Copy, Eq)]
    #[serde(rename_all = "snake_case")]
    enum Day {
        /// The first one.
        Monday,
        /// The second one.
        Tuesday,
        /// The third one.
        Wednesday,
        /// The fourth one.
        Thursday,
        /// The fifth one.
        Friday,
        /// The sixth one.
        Saturday,
        /// The last one.
        Sunday,
    }

    /// A choice about one node and everything in it.
    struct Silenced {
        /// The node.
        pub node: Crumb,
        /// What still gets through.
        pub tell: Tell,
    }

    /// What someone is told about a node.
    #[derive(Copy, Eq)]
    #[serde(rename_all = "snake_case")]
    enum Tell {
        /// Everything it has to say.
        All,
        /// Only what is for them in person, such as being mentioned.
        Mine,
        /// Nothing.
        Nothing,
    }

    /// What a notice is about.
    #[derive(Copy, Eq)]
    #[serde(rename_all = "snake_case")]
    enum NoticeKind {
        /// Someone wants access to something you are Admin of.
        Asked,
        /// Something was shared with you.
        Shared,
        /// Someone mentioned you.
        Mentioned,
        /// Someone wrote in a conversation you are in, or about something you
        /// made.
        Commented,
        /// Someone acted as you.
        Impersonated,
        /// You were given what someone else had.
        Transferred,
        /// A folder is nearly full.
        Filling,
        /// A node does not work and needs somebody.
        Stuck,
        /// Something you did in a folder on another server did not work out over
        /// there.
        Away,
        /// Its driver says so.
        Driver,
    }

    /// Someone who is looking at a node right now.
    struct Present {
        /// Who.
        pub user: UserName,
        /// The AI, script or device, if it has a name.
        pub through: Option<Through>,
        /// One screen. The same person can have two.
        pub screen: String,
        /// Where in it they are, such as a place in a text.
        pub place: Value,
        /// Since when.
        pub since: Time,
    }

    /// Somebody who is in a call.
    struct InCall {
        /// Who.
        pub user: UserName,
        /// The AI, script or device, if it has a name.
        pub through: Option<Through>,
        /// The screen they are in it with.
        pub screen: String,
        /// Since when.
        pub since: Time,
        /// Whether others can hear them.
        pub sound: bool,
        /// Whether others can see them.
        pub camera: bool,
        /// Whether others can see their screen.
        pub sharing: bool,
    }

    /// A call that goes on.
    struct CallNow {
        /// Where.
        pub r#ref: Ref,
        /// Its ID. The next call there has another.
        pub id: String,
        /// Goes up with every change, so that older news can be told from newer.
        pub turn: i64,
        /// Who started it.
        pub by: UserId,
        /// When it started.
        pub started: Time,
        /// Until when it rings. Null if it does not.
        pub rings: Option<Time>,
        /// Who is in it, in the order they came.
        pub who: Vec<InCall>,
        /// Who said that they will not come, or left.
        pub away: Vec<UserId>,
    }

    /// You are in a call.
    struct Joined {
        /// The call, with you in it.
        pub call: CallNow,
        /// A way through this server, for people who cannot reach each other
        /// directly. Null if whoever runs it did not turn that on.
        pub relay: Option<Relay>,
    }

    /// How to pass sound and pictures through this server. This is what browsers
    /// call a TURN server. It works for as long as you are in the call.
    struct Relay {
        /// Its addresses, such as `turn:black.example:3478?transport=udp`.
        pub urls: Vec<String>,
        /// The name to use, only for you and this call.
        pub username: String,
        /// The password that goes with it.
        pub credential: String,
    }

    /// A code that lets a program join.
    struct CodeToJoin {
        /// The code, such as `7K3Q-M2ZD-81VX-R9TA-CW5E`. It is not shown again.
        pub code: String,
        /// Until when it works.
        pub until: Time,
        /// Something short to know the server by. The program shows the same.
        pub server: String,
    }

    /// A program that stands for a node.
    struct Program {
        /// The node.
        pub r#ref: Ref,
        /// Whether one has joined. Without that, it waits for a code to be used.
        pub joined: bool,
        /// Whether it is connected right now.
        pub here: bool,
        /// Since when it is connected, or when it was last heard of. Null if it
        /// never was.
        pub since: Option<Time>,
        /// Why it is not there, if that is known.
        pub why: Option<String>,
        /// What people are doing with it right now. Empty without Write.
        pub uses: Vec<UseOf>,
    }

    /// Something that somebody does or did with a program.
    struct UseOf {
        /// Its ID, for `end_use`.
        pub id: String,
        /// What for, such as `terminal`.
        pub what: String,
        /// Who.
        pub who: Who,
        /// When it began.
        pub at: Time,
        /// When it was over. Null while it goes on.
        pub ended: Option<Time>,
        /// How it ended, if there is something to say about that.
        pub how: Option<String>,
        /// What it was for, if that is something you can look at.
        pub about: Option<String>,
    }

    /// A file for a job.
    struct FileForJob {
        /// Where the job finds it, such as `src/main.rs`.
        pub to: String,
        /// The file. You need Read there.
        pub from: Target,
    }

    /// Something that runs on a computer, or did, or will.
    struct Job {
        /// Its ID.
        pub id: String,
        /// The node it belongs to.
        pub r#ref: Ref,
        /// What it is called.
        pub title: String,
        /// Where it is.
        pub state: JobState,
        /// Why it waits, or what went wrong.
        pub why: Option<String>,
        /// Whom it runs for.
        pub who: Who,
        /// Whether its node started it by itself, such as after a change, and not a
        /// person.
        pub automatic: bool,
        /// When it was started.
        pub asked: Time,
        /// When it will be tried again, if it waits for that.
        pub due: Option<Time>,
        /// When it was over.
        pub ended: Option<Time>,
        /// The image it runs in.
        pub image: Option<String>,
        /// Its script.
        pub run: Option<String>,
        /// Its program, if it has no script.
        pub args: Vec<String>,
        /// What it finds in its environment.
        pub env: BTreeMap<String, String>,
        /// What its secrets are called.
        pub secrets: Vec<String>,
        /// Its files, by where it finds them.
        pub files: Vec<String>,
        /// Which files it leaves to keep.
        pub keep: Vec<String>,
        /// Where those are, once it worked.
        pub left: Vec<Ref>,
        /// The tags it needs.
        pub tags: Vec<String>,
        /// The only computer it may run on, if you can see that.
        pub computer: Option<Crumb>,
        /// How many cores it needs.
        pub cores: u32,
        /// How much memory it needs, in bytes.
        pub memory: Option<u64>,
        /// After how many seconds it is ended.
        pub limit: u32,
        /// How often it is tried, all in all.
        pub tries: u32,
        /// Each time that a computer tried, the first one first.
        pub turns: Vec<JobTurn>,
        /// Whether you may stop it and run it again.
        pub yours: bool,
    }

    /// One time that a computer tried a job.
    struct JobTurn {
        /// Its number, from 1.
        pub turn: u32,
        /// Where, if you can see that computer.
        pub computer: Option<Crumb>,
        /// When it began.
        pub began: Time,
        /// When it was over.
        pub ended: Option<Time>,
        /// What the program gave back at its end. 0 means that it worked.
        pub code: Option<i32>,
        /// What there is to say about it.
        pub why: Option<String>,
        /// Whether the computer went away in the middle.
        pub lost: bool,
        /// Whether the computer did not want it, which does not count as a try.
        pub refused: bool,
    }

    /// A piece of what a job printed.
    struct Printed {
        /// Which try it is from. 0 if there was none yet.
        pub turn: u32,
        /// The text.
        pub text: String,
        /// Where it begins. 0 is the very first letter.
        pub from: u64,
        /// Send this as `after` to go on.
        pub next: u64,
        /// Whether there is nothing more to come.
        pub over: bool,
        /// Where the job is by now.
        pub state: JobState,
    }

    /// What became of a command.
    struct Ran {
        /// What it gave back at its end. 0 means that it worked. Null if it was ended.
        pub code: Option<i32>,
        /// What it printed.
        pub out: String,
        /// What it printed as complaints.
        pub errors: String,
        /// Whether there was more than fits. Then a part in the middle is missing.
        pub cut: bool,
        /// What there is to say about its end.
        pub why: Option<String>,
    }

    /// A terminal that somebody has open.
    struct OpenTerminal {
        /// Its ID, for coming back to it.
        pub id: String,
        /// What the program in it calls itself.
        pub title: String,
        /// When it was opened.
        pub at: Time,
        /// When somebody last typed in it.
        pub used: Time,
        /// Whether somebody looks at it right now.
        pub looking: bool,
        /// Its ID for `end_use`.
        pub r#use: String,
    }

    /// A picture of a screen.
    struct ScreenShot {
        /// What all the screens are called.
        pub screens: Vec<String>,
        /// Which one this is.
        pub screen: usize,
        /// How wide the picture is, in dots.
        pub width: u32,
        /// How high.
        pub height: u32,
        /// The picture, as a PNG in Base64.
        pub picture: String,
        /// What is missing over there, such as something that macOS does not allow yet.
        pub lacks: Option<String>,
    }

    /// Something to do with the mouse or the keyboard of a computer.
    #[serde(tag = "do", rename_all = "snake_case")]
    enum ScreenAct {
        /// Presses a button of the mouse at a place, and lets go of it.
        Click {
            /// From the left.
            x: i32,
            /// From the top.
            y: i32,
            /// `left`, `middle` or `right`. Left out, the left one.
            button: Option<String>,
            /// How many times, such as 2. Left out, once.
            times: Option<u32>,
        },
        /// Only moves the mouse there.
        Move {
            /// From the left.
            x: i32,
            /// From the top.
            y: i32,
        },
        /// Holds the left button, and moves the mouse to another place.
        Drag {
            /// Where it begins, from the left.
            x: i32,
            /// From the top.
            y: i32,
            /// Where it ends, from the left.
            to_x: i32,
            /// From the top.
            to_y: i32,
        },
        /// Turns the wheel over a place.
        Scroll {
            /// From the left.
            x: i32,
            /// From the top.
            y: i32,
            /// How many steps down, or up if it is less than 0.
            down: i32,
        },
        /// Types a text.
        Type {
            /// The text.
            text: String,
        },
        /// Presses a key, or several at once.
        Press {
            /// Such as `Enter`, `Control+c` or `Alt+Shift+Tab`.
            keys: String,
        },
        /// Waits.
        Wait {
            /// So many milliseconds, 10,000 at most.
            milliseconds: u32,
        },
    }

    /// Something that is copied.
    struct Copying {
        /// Its ID.
        pub id: String,
        /// The names of what is copied.
        pub names: Vec<String>,
        /// The folder it goes to.
        pub to: Ref,
        /// What that is called.
        pub to_name: String,
        /// Whether it goes on.
        pub busy: bool,
        /// How many files are there already.
        pub files: u64,
        /// How many bytes were copied.
        pub bytes: u64,
        /// What is on its way right now.
        pub now: Option<String>,
        /// What was left out, and why. The first hundred.
        pub left_out: Vec<LeftOut>,
        /// Why it ended before everything was copied.
        pub why: Option<String>,
        /// When it began.
        pub at: Time,
    }

    /// Something that could not be copied.
    struct LeftOut {
        /// Its path, from what was copied.
        pub path: String,
        /// Why.
        pub why: String,
    }

    /// Something that happens while you watch.
    #[serde(tag = "type", rename_all = "snake_case")]
    enum Event {
        /// Something changed. Ask again for whatever you show of it. If you were
        /// away, and it is gone or closed to you by now, it has no name: you may
        /// never have known it.
        Changed {
            /// The change.
            it: Box<Happened>,
            /// The folder it is in now, if you can open that.
            parent: Option<NodeId>,
            /// The folder it was in before, if it went to another one and was there for
            /// you. There may be nothing left in that.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            from: Option<NodeId>,
        },
        /// Someone came, moved or left. This is everybody who is there now.
        Here {
            /// Where.
            r#ref: Ref,
            /// Who.
            who: Vec<Present>,
        },
        /// A message that is not kept, such as that somebody is typing.
        Live {
            /// Where.
            r#ref: Ref,
            /// Who sent it.
            who: Box<Who>,
            /// Which message, from the manifest.
            message: String,
            /// What it says.
            values: Fields,
        },
        /// A call started or ended, or somebody came or left. You hear this for
        /// everything you can open, also without naming it.
        Call {
            /// Where.
            r#ref: Ref,
            /// The call, or null if it is over.
            call: Option<CallNow>,
        },
        /// A program that stands for a node came or left, or somebody began or
        /// stopped using it. Ask again for `programs`. You hear this for everything
        /// you can open, also without naming it.
        Program {
            /// The node.
            r#ref: Ref,
        },
        /// The server that a connected folder is on stopped answering, or answers
        /// again. Ask again for whatever you show of what is in there. You hear this
        /// for everything you can open, also without naming it.
        Away {
            /// The connected folder.
            r#ref: Ref,
        },
        /// Something about a job is different, such as that a computer has it now.
        /// Ask again for it. Not for what it prints. You hear this for everything you
        /// can open, also without naming it.
        Job {
            /// The node it belongs to.
            r#ref: Ref,
            /// The job.
            id: String,
        },
        /// There is a new notice for you.
        Notice {
            /// The notice.
            it: Box<Notice>,
        },
        /// What you can open has changed. Ask again for every list you show.
        Access,
        /// An avatar has another name, picture or status, came or left. Ask again for
        /// `avatars`.
        People,
        /// You chose something for yourself, on this device or another one, or an
        /// Admin did for everybody. Ask again for `get_choices`.
        Choices,
        /// Too much happened at once and some of it was left out. Ask again for
        /// everything you show.
        Behind,
    }
}

impl Said {
    /// The sentence in one piece. `show` turns a value into words, and gets what
    /// the value holds if that is known. A value that is missing leaves its
    /// name.
    pub fn read(&self, show: impl Fn(&Value, Option<&Holds>) -> String) -> String {
        let mut out = String::new();
        let mut rest = self.text.as_str();
        while let Some((before, after)) = rest.split_once('{') {
            let Some((name, after)) = after.split_once('}') else {
                break;
            };
            out.push_str(before);
            match self.values.get(name) {
                Some(value) => out.push_str(&show(value, self.holds.get(name))),
                None => out.push_str(name),
            }
            rest = after;
        }
        out + rest
    }
}
