//! What a door talks to. `nbk-tree` is the real thing behind these, and a test
//! may bring its own.

use crate::Target;
use crate::op::{Answer, Ask, Read, Watch, Write};
use crate::{Connection, ConnectionKind, Contents, Entry, Error, Event, Limits, Request, Result};
use crate::{NodeId, Time, User, UserId, WayIn};
use nbk_driver::{Value, async_trait};
use std::time::Duration;

/// Who is calling, as a door found out. A door makes one with
/// [`Accounts::enter`] and never by hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// The avatar whose access counts.
    pub user: UserId,
    /// The connection they came through.
    pub connection: Option<String>,
    /// Who it really is, if someone acts as that avatar. Checked again at every
    /// call, so it ends when their rights do.
    pub really: Option<UserId>,
    /// The time zone of the device they are at, such as `Europe/Berlin`, if it
    /// said so. A door passes on what it hears. One that nobody knows does not
    /// count, and is no error.
    pub zone: Option<String>,
    /// How long ago they showed through this connection who they are, as far as
    /// the door remembers. `None` for an AI and for a script, and for somebody who
    /// acts as someone else. See [`nbk_driver::Cx::proved`].
    pub proved: Option<Duration>,
}

/// Bytes on their way in or out. Reading them may wait, for the disk or for
/// whoever sends them, so do it on a thread that is allowed to.
pub type Bytes = Box<dyn std::io::Read + Send>;

/// Everything a signed-in caller can do. A door turns what it hears into a
/// [`Request`], hands it over, and turns the answer into its own language. It
/// decides nothing itself.
#[async_trait]
pub trait Core: Send + Sync {
    /// Does one operation, whichever it is. For one that takes bytes, this uses
    /// the text or blob in its input. For one that gives bytes, the answer has
    /// them as text if they are short text. Only [`Watch`] does not work here.
    async fn run(&self, caller: &Caller, request: Request) -> Result<Answer>;

    /// Does an operation that takes [`Body::BytesIn`](crate::Body), with the
    /// bytes. They are stored as they arrive and are never all in memory.
    async fn send(&self, caller: &Caller, request: Request, bytes: Bytes) -> Result<Answer>;

    /// Saves what somebody typed a moment ago, in a text that several people have
    /// open. The connection they typed through may have ended since. It still
    /// stands in the history, and its limits still count. What the person may do
    /// counts as it is now.
    ///
    /// Only for words that were taken from them while the connection worked.
    /// `id` is the [ID of the request](Request::id).
    async fn write_late(
        &self,
        caller: &Caller,
        write: Write,
        id: String,
        bytes: Bytes,
    ) -> Result<Entry>;

    /// Opens contents to read them bit by bit. If they turn out to be damaged,
    /// reading ends in an error.
    async fn open(&self, caller: &Caller, read: Read) -> Result<(Contents, Bytes)>;

    /// Passes on a request in a protocol of the node's own, such as cloning over
    /// HTTP or SSH. The driver says which level it needs. An error is about the
    /// request as a whole. Anything the protocol itself has to say is in the
    /// answer.
    ///
    /// `node` may go on below the node, as in `/team/code/info/refs`. What is
    /// below goes in front of the path in `ask`. So a door does not have to know
    /// where one ends, which would tell whether something is there.
    async fn answer(
        &self,
        caller: &Caller,
        node: &Target,
        ask: nbk_driver::Ask,
    ) -> Result<nbk_driver::Answer>;

    /// Starts watching.
    async fn watch(&self, caller: &Caller, watch: Watch) -> Result<Box<dyn Events>>;
}

/// Events, one after another. Drop it to stop.
#[async_trait]
pub trait Events: Send {
    /// Waits for the next one. `None` once there will be no more, because the
    /// caller was cut off or the program is ending.
    async fn next(&mut self) -> Option<Event>;
}

/// Does one operation and gives its own type of answer.
pub async fn ask<A: Ask + Send>(core: &dyn Core, caller: &Caller, ask: A) -> Result<A::Answer> {
    let answer = core.run(caller, Request::from(ask.into())).await?;
    A::answer(answer).ok_or_else(|| {
        let id = A::OPERATION.id;
        Error::broken(format!("{id} got the answer of another operation"))
    })
}

/// Changes how somebody signs in. It is done in one step, with nobody else in
/// between, and nothing is kept if it is an error.
pub type ChangeWayIn = Box<dyn FnOnce(&mut WayIn) -> Result<()> + Send>;

/// What a door needs to let people in. These are not operations, because
/// whoever is at the door is nobody yet.
///
/// There are no passwords. Passkeys and codes are checked by the door, and what
/// it needs for that is the [`WayIn`] of an avatar. No operation ever shows it.
/// Everything that is signed in is a [`Connection`] with a key.
#[async_trait]
pub trait Accounts: Send + Sync {
    /// Finds out who a key belongs to. [`Error::CutOff`] if somebody turned the
    /// connection or the avatar off, and [`Error::SignedOut`] if the key ended by
    /// itself or never was one.
    ///
    /// `act_as` is somebody to act as. It needs Admin on the whole organization,
    /// and never works for an AI.
    async fn enter(&self, key: &str, act_as: Option<&str>) -> Result<Caller>;

    /// Finds out who an SSH key belongs to, by its fingerprint: `SHA256:…`. The
    /// public half is no secret, so [`enter`](Accounts::enter) never lets anybody
    /// in with it.
    ///
    /// Without `proven`, this only says who it would be. A door must not let
    /// anybody in before it has seen proof of the private half, and then asks
    /// again.
    async fn enter_by_ssh_key(&self, fingerprint: &str, proven: bool) -> Result<Caller>;

    /// Finds out what the key of a link opens. [`enter`](Accounts::enter) refuses
    /// such a key, because anybody can have it. Whatever is wrong with a link, it is
    /// [`Error::SignedOut`].
    async fn open_link(&self, key: &str) -> Result<Caller>;

    /// Finds an avatar by the name of its folder or by its ID, for signing in.
    async fn account(&self, handle: &str) -> Result<User>;

    /// Whether nobody has signed in here yet. Whoever has the code from the
    /// terminal makes the organization then.
    async fn is_new(&self) -> bool;

    /// Whose invitation a code is for. It stays valid.
    async fn invited(&self, code: &str) -> Result<User>;

    /// Names the organization and its first person, as long as
    /// [nobody has signed in](Accounts::is_new). The code is the one from the
    /// terminal, and stays valid.
    async fn begin(&self, code: &str, organization: &str, person: &str) -> Result<User>;

    /// Uses an invitation up, and gives its owner the way to sign in that they
    /// chose. Both happen or neither does. If they never signed in before,
    /// `change` begins with nothing.
    async fn accept(&self, code: &str, change: ChangeWayIn) -> Result<User>;

    /// Makes a connection for an avatar the door has just checked, and gives its
    /// key.
    async fn admit(&self, user: &UserId, new: Admit) -> Result<(Connection, String)>;

    /// How somebody signs in. Empty if they cannot.
    async fn way_in(&self, user: &UserId) -> Result<WayIn>;

    /// Changes it. An error if the last Admin of the organization could not sign
    /// in any more, or if one of the passkeys opens another avatar.
    async fn change_way_in(&self, user: &UserId, change: ChangeWayIn) -> Result<()>;

    /// Whose way in has this [ID](WayIn::id).
    async fn with_way_in(&self, id: &str) -> Result<User>;

    /// Who kept a code for a bad day, by its [hash](WayIn::codes).
    async fn with_code(&self, hash: &str) -> Result<User>;

    /// Something the door keeps about an avatar, such as the browsers they used
    /// before. No operation ever shows it. Null if there is nothing.
    async fn secret(&self, user: &UserId, name: &str) -> Result<Value>;

    /// Keeps something about an avatar, or forgets it if it is null.
    async fn set_secret(&self, user: &UserId, name: &str, value: Value) -> Result<()>;

    /// Whether a screen is in a call at this moment. Whoever passes a call on asks
    /// this before every packet. So it is quick, and never waits for the disk.
    fn is_in_call(&self, seat: &Seat) -> bool;
}

/// The place of one screen in one call.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Seat {
    /// Where the call is.
    pub node: NodeId,
    /// The ID of the call.
    pub call: String,
    /// The screen, as it called itself when it joined.
    pub screen: String,
}

/// A connection to make for someone who was let in.
#[derive(Debug, Clone, PartialEq)]
pub struct Admit {
    /// A name to recognize it by, such as `Safari on a Mac`.
    pub name: String,
    /// What it is.
    pub kind: ConnectionKind,
    /// What it may use.
    pub limits: Limits,
    /// When it ends by itself.
    pub until: Option<Time>,
}
