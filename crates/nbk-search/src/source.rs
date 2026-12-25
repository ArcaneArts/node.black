//! What the index is told, and by whom.

use nbk_core::{NodeId, Part, Result, Share, Time, UserId};
use nbk_driver::Piece;
use std::collections::{BTreeMap, BTreeSet};

/// Where the index gets everything from. `nbk-tree` is the real one.
///
/// Every answer is about how things are right now, not about how they were when
/// something was put on the list of changes. None of these may call the index.
pub trait Source {
    /// The number of the last change there is. 0 if nothing ever changed.
    fn last_change(&self) -> Result<i64>;
    /// The changes after a number, oldest first.
    fn changes(&self, after: i64, limit: usize) -> Result<Vec<Change>>;
    /// One node. `None` if it is gone for good.
    fn spot(&self, node: &NodeId) -> Result<Option<Spot>>;
    /// The top of the tree. `None` if there is nothing yet.
    fn top(&self) -> Result<Option<Spot>>;
    /// Everything straight in a node, also what is in the trash, sorted by ID,
    /// starting after one.
    fn inside(&self, node: &NodeId, after: Option<&NodeId>, limit: usize) -> Result<Vec<Spot>>;
    /// What changed in a node since a mark. The first time the mark is empty, and
    /// then this is everything there is.
    fn moved(&self, node: &NodeId, after: &str, limit: usize) -> Result<Moves>;
    /// The text worth finding in a node's own contents, or in something in it.
    /// `None` if there is no such thing any more. An error is remembered, and the
    /// same is asked again after the next start.
    fn scrape(&self, node: &NodeId, thing: Option<&Moved>) -> Result<Option<Scraped>>;
    /// The names of everything that is listed below a node and is no record, such
    /// as files in a folder of its own. `None` if they are the same as those that
    /// got this [`stamp`](Names::stamp). It is empty the first time.
    fn names(&self, node: &NodeId, stamp: &str) -> Result<Option<Names>>;
    /// Whether a node's own contents, or something in it, would still give the
    /// text that got this [`stamp`](Scraped::stamp). So nothing it was made from
    /// may have changed: the thing itself, other records the driver looked at, and
    /// for contents the name of the node, because the driver sees it.
    ///
    /// Asked about everything that may have changed since it was read, so it has
    /// to be quick, and must not ask a driver.
    fn still(&self, node: &NodeId, thing: Option<&Moved>, stamp: &str) -> Result<bool>;
    /// Everybody in the organization. Their names are no secret here.
    fn people(&self) -> Result<Vec<Person>>;
    /// What was opened lately, newest first, starting before a time. Only asked
    /// for when the index is made again.
    fn openings(&self, before: Time, limit: usize) -> Result<Vec<Opened>>;
    /// Whether somebody can open a node, and for a link also what it leads to.
    /// The last word on every result that is about to be shown.
    fn opens(&self, viewer: &Viewer, node: &NodeId) -> Result<bool>;
}

/// Who is looking, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Viewer {
    /// The user whose access counts.
    pub user: UserId,
    /// The only folders they may use, if they are connected through something
    /// that is limited to some.
    pub only: Option<BTreeSet<NodeId>>,
    /// The time, for shares that end.
    pub now: Time,
}

/// One entry in the list of changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Its number.
    pub number: i64,
    /// The node.
    pub node: NodeId,
    /// When.
    pub at: Time,
    /// What is different now.
    pub what: Touched,
}

/// What a change touched, as far as searching cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Touched {
    /// The node itself: made, moved, renamed, shared, limited, put in the trash,
    /// or removed for good.
    Node,
    /// Its contents.
    Contents,
    /// The records in it, or things its driver lists.
    Inside,
}

/// A node, as far as searching cares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    /// Its ID.
    pub id: NodeId,
    /// The node it is in. Only the top has none.
    pub parent: Option<NodeId>,
    /// Its name.
    pub name: String,
    /// Its kind.
    pub kind: String,
    /// Whether other nodes can be in it.
    pub holds_nodes: bool,
    /// Who was given access at this very node.
    pub shares: BTreeMap<UserId, Share>,
    /// What it lets in from above.
    pub gate: Gate,
    /// Whether it was put in the trash itself.
    pub trashed: bool,
    /// When it was made, or when its contents last changed. Not when something
    /// in it did.
    pub changed: Time,
    /// Users it is by, such as whoever made it.
    pub people: Vec<UserId>,
    /// Whether it has contents to scrape.
    pub has_contents: bool,
    /// Whether [`Source::moved`] has something to say about it.
    pub has_inside: bool,
}

/// What a node lets in from above. See [`nbk_core::Gate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gate {
    /// Everybody who has access above.
    #[default]
    Open,
    /// Only Admins.
    Limited,
    /// Nobody. It is the folder of the user with the same ID.
    Personal {
        /// Whether that is an avatar.
        avatar: bool,
    },
}

/// What moved in a node since the last time.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Moves {
    /// What to look at again.
    pub all: Vec<Moved>,
    /// Where to go on from, next time.
    pub mark: String,
    /// Whether there is more after this.
    pub more: bool,
}

/// One thing in a node that is new, different or gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// What.
    pub part: Part,
    /// The one person it belongs to, if it is personal. Nobody else ever finds
    /// it.
    pub owner: Option<UserId>,
    /// Whether it is gone.
    pub gone: bool,
}

/// What a driver said about one thing, and what the core knows about it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scraped {
    /// The driver's answer.
    pub pieces: Vec<Piece>,
    /// Users it is by or about.
    pub people: Vec<UserId>,
    /// When it last changed, for something that has no time of its own.
    pub changed: Option<Time>,
    /// What this was made from, in short, for [`Source::still`]. Never empty. If
    /// something changed between making this and reading the text, that does no
    /// harm.
    pub stamp: String,
    /// The types of other records in the same node that the driver looked at. If
    /// one of those changes, this is read again.
    pub needs: Vec<String>,
}

/// What is listed below a node.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Names {
    /// All paths. Whatever was there before and is not in here is gone.
    pub all: Vec<String>,
    /// What they were made from, for [`Source::still`] and for the next time.
    pub stamp: String,
}

/// Somebody in the organization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// Their ID, which is that of their folder as well.
    pub id: UserId,
    /// The name of their folder.
    pub handle: String,
    /// What people call them.
    pub name: String,
    /// Their mail address, if they gave one.
    pub email: Option<String>,
    /// Whether their account is turned off. What they wrote is still found, and
    /// nobody is offered their name.
    pub off: bool,
}

/// Somebody opened something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// Who.
    pub user: UserId,
    /// The node.
    pub node: NodeId,
    /// What in it.
    pub part: Option<Part>,
    /// When.
    pub at: Time,
    /// How often, around then. With 0 it only says when: somebody was there, and
    /// opening it is told by itself.
    pub times: u32,
    /// Whether they went there themselves. Otherwise something may only have read it
    /// for them: a picture in a chat, or a folder that is kept on a device.
    pub been: bool,
}
