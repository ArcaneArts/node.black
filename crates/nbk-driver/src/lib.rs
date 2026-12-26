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
mod elsewhere;
mod errand;
mod error;
mod jobs;
mod manifest;
mod outcome;
mod query;
mod report;
pub mod secret;
pub mod shapes;

pub use async_trait::async_trait;
pub use content::*;
pub use cx::*;
pub use elsewhere::*;
pub use errand::*;
pub use error::*;
pub use jobs::*;
pub use manifest::*;
pub use outcome::*;
pub use query::*;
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

    /// For a kind whose fields people define: the kind of one particular node.
    ///
    /// `defined` is every record of the type in
    /// [`Kind::defined_by`], by ID. The same records must always give the same
    /// kind. Only the fields of record types, the input of actions and what it
    /// provides may differ from `base`.
    fn kind(&self, base: &Kind, _defined: &[Record]) -> Result<Kind> {
        Ok(base.clone())
    }

    /// Someone made a new node of one of this driver's kinds. The input has been
    /// checked, if [`Kind::input`] says what it takes.
    async fn create(&self, _cx: &Cx, _input: Fields) -> Result<Outcome> {
        Ok(Outcome::default())
    }

    /// Someone used an action from the manifest. Their level has been checked.
    ///
    /// If somebody else saved something in the meantime, the core asks again,
    /// and throws away the first answer. For [`SyncWay::Own`] that cannot
    /// happen: actions, runners and [`settle`](Driver::settle) take turns there.
    async fn act(&self, _cx: &Cx, call: &Call) -> Result<Outcome> {
        Err(Error::unsupported(format!("action {}", call.action)))
    }

    /// Work that happens with nobody looking. `memo` is whatever the last run
    /// left in [`Outcome::memo`], or null the first time.
    ///
    /// The caller has no avatar, unless somebody asked for this run with
    /// [`Wake::mine`]. Then it is them, and there is no memo.
    ///
    /// One runner of a node never runs twice at once, apart from runs for
    /// different people. Different ones may run side by side, and a wake that
    /// arrives during a run leads to another. A run may take minutes and save on
    /// the way with [`Cx::save`]. When the program ends it is cut off, wherever
    /// it is.
    ///
    /// Nothing is saved over what somebody else changed since the run began.
    /// Then the save is refused, and the runner is asked again.
    async fn run(&self, _cx: &Cx, runner: &str, _memo: Value) -> Result<Outcome> {
        Err(Error::unsupported(format!("runner {runner}")))
    }

    /// A last look at a change before it is saved, whoever made it: an action,
    /// a form, or a device that was offline. Field types are already checked.
    /// `edits` is everything that is saved in this one step, each record once.
    /// Reading through `cx` still gives what was there before it.
    ///
    /// Undo asks too, with nobody as the caller. So a rule about who may do
    /// something should let nobody through, and a rule about what is valid
    /// should not. Before that, it asks as whoever takes the change back, and
    /// [`Error::NoAccess`] means that they may not. Any other error means that it
    /// is not valid, and does not stop them. So ask first whose it is, and then
    /// whether it is valid. An Admin of the node may take back anything.
    async fn check(&self, _cx: &Cx, _edits: &[Edit]) -> Result<()> {
        Ok(())
    }

    /// What else has to happen because of changes that did not come from an
    /// action, such as those of a device that was offline. The outcome is saved
    /// in the same step. For actions, the driver does this itself.
    async fn follow(&self, _cx: &Cx, _edits: &[Edit]) -> Result<Outcome> {
        Ok(Outcome::default())
    }

    /// Adds what is not stored but worked out, such as the result of a formula,
    /// to records on their way out to a person or a program. Only fields that are
    /// [`worked_out`](FieldDef::worked_out) may change.
    async fn show(&self, _cx: &Cx, records: Vec<Record>) -> Result<Vec<Record>> {
        Ok(records)
    }

    /// For actions with [`Undo::Driver`], and for what [`settle`](Driver::settle)
    /// found: takes back what happened in the folder. The caller is whoever takes
    /// it back, so rules that hold for them in the folder hold here too.
    ///
    /// `back` is what would put the records back. Return those changes, or others
    /// if that is what it takes, or [`Error::Conflict`] if something else has
    /// come to depend on it.
    async fn undo(&self, _cx: &Cx, _back: Vec<Change>) -> Result<Outcome> {
        Err(Error::unsupported("undo"))
    }

    /// Whether the caller wants to be told this.
    ///
    /// Asked for each person a notice is for, once the change is saved, with a
    /// [`Cx`] in which that person is the caller. So it can look at a
    /// [`personal`](RecordDef::personal) record where they chose, say, to hear
    /// only when they are mentioned. An error counts as yes. It has to be quick,
    /// because [`To::Everyone`] can be a lot of people.
    async fn wants(&self, _cx: &Cx, _notice: &Notice) -> Result<bool> {
        Ok(true)
    }

    /// What is below a path in this node, by path, without storing it. The top
    /// is an empty path. Starts after `after`, and gives at most `limit`.
    /// Records are listed by the core and do not belong here.
    async fn list(
        &self,
        _cx: &Cx,
        at: &str,
        _after: Option<&str>,
        _limit: usize,
    ) -> Result<Vec<Thing>> {
        if at.is_empty() {
            return Ok(Vec::new());
        }
        Err(Error::not_found(at))
    }

    /// Reads something this driver lists.
    async fn read(&self, _cx: &Cx, at: &str) -> Result<Body> {
        Err(Error::not_found(at))
    }

    /// The same from a byte on, for whoever wants a part of something large, such
    /// as the end of a film in an archive. [`Body::bytes`] still is how long all of
    /// it is. Without this it is read from the start, up to there.
    async fn read_from(&self, cx: &Cx, at: &str, from: u64) -> Result<Body> {
        let mut body = self.read(cx, at).await?;
        body.skip(from).await?;
        Ok(body)
    }

    /// What happened to something this driver lists, the last first. Starts after
    /// the one with the ID in `after`, and gives at most `limit`, so a page after
    /// the last one is empty.
    async fn past(
        &self,
        _cx: &Cx,
        _at: &str,
        _after: Option<&str>,
        _limit: usize,
    ) -> Result<Vec<Past>> {
        Err(Error::unsupported("history"))
    }

    /// The level someone needs for a request in a protocol of the driver's own,
    /// or `None` if it does not answer that. Looks at everything but the body.
    fn answers(&self, _ask: &Ask) -> Option<Level> {
        None
    }

    /// Answers a request in a protocol of the driver's own. The level has been
    /// checked. If that was Write or more, the core calls
    /// [`settle`](Driver::settle) with the same caller when the answer has been
    /// sent, or it went wrong, or whoever asked has gone away.
    ///
    /// These never wait for each other or for anything else, because one can
    /// take as long as a slow connection. The folder has to cope with that.
    async fn answer(&self, _cx: &Cx, _ask: Ask) -> Result<Answer> {
        Err(Error::unsupported("requests"))
    }

    /// For [`SyncWay::Own`]: looks at the folder and returns what the records
    /// have not heard yet, such as commits that were pushed.
    ///
    /// The folder and the records are not saved in one step. So this also runs
    /// at the start of the program, after a backup was restored, and after an
    /// action whose outcome could not be saved. It takes turns with actions and
    /// runners of the same node, and runs again if something was saved in the
    /// meantime. Doing it twice must change nothing the second time.
    async fn settle(&self, _cx: &Cx) -> Result<Outcome> {
        Ok(Outcome::default())
    }

    /// For a kind that is a folder [on another server](Kind::elsewhere): the way to
    /// what is over there.
    fn elsewhere(&self) -> Option<&dyn Elsewhere> {
        None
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

    /// The paths of files this driver lists that are worth finding by name, such
    /// as those on the main branch of a repository. All of them at once, so leave
    /// some out if there are very many. Asked again when something in the node
    /// changed: look at the records that say whether these did, and it is only
    /// asked again when one of those does.
    async fn names(&self, _cx: &Cx) -> Result<Vec<String>> {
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
