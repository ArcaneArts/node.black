//! Real storage, with moments in it where a test can do something: right after
//! an edit is on disk and before whoever made it hears of it, right before
//! something is saved in a node, right after a folder was looked into, and right
//! before something is read that is kept beside the nodes.

use nbk_driver::{Blob, Moved, Query, Record, Tally, Time, Value};
use nbk_store::*;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

type Then = Box<dyn FnOnce() + Send>;

/// What to do at the next such moment. Once.
#[derive(Clone, Default)]
pub struct Hook(Arc<Mutex<Option<Then>>>);

impl Hook {
    pub fn set(&self, then: impl FnOnce() + Send + 'static) {
        *self.0.lock().unwrap() = Some(Box::new(then));
    }

    /// Whether the moment came.
    pub fn is_done(&self) -> bool {
        self.0.lock().unwrap().is_none()
    }

    fn now(&self) {
        let then = self.0.lock().unwrap().take();
        if let Some(then) = then {
            then();
        }
    }
}

#[derive(Clone, Default)]
pub struct Hooks {
    pub after_edit: Hook,
    pub before_save: Hook,
    /// Right after something is saved in a node, before whoever did it hears of it.
    pub after_save: Hook,
    /// After something was looked up in a folder, before whoever asked has it.
    pub after_look: Hook,
    /// Before something is read that is kept beside the nodes.
    pub before_kept: Hook,
    /// How often the shares, the settings or the contents of one node were asked
    /// for.
    pub asked: Arc<AtomicUsize>,
}

pub struct Hooked {
    pub store: Store,
    pub hooks: Hooks,
}

impl Storage for Hooked {
    fn create(&self, create: Create) -> Result<Saved> {
        self.store.create(create)
    }
    fn save(&self, save: Save) -> Result<Saved> {
        self.hooks.before_save.now();
        let saved = self.store.save(save);
        self.hooks.after_save.now();
        saved
    }
    fn disk(&self) -> DiskIs {
        self.store.disk()
    }
    fn edit(&self, edit: Edit) -> Result<Saved> {
        self.store.edit(edit)
    }
    fn edit_all(&self, edits: Vec<Edit>) -> Result<Vec<Saved>> {
        let saved = self.store.edit_all(edits);
        self.hooks.after_edit.now();
        saved
    }
    fn delete(&self, delete: Delete) -> Result<Saved> {
        self.store.delete(delete)
    }
    fn create_all(&self, all: Vec<Create>) -> Result<Vec<Saved>> {
        self.store.create_all(all)
    }
    fn mark(&self, label: &str, what: &str, bytes: u64) -> Held {
        self.store.mark(label, what, bytes)
    }
    fn settle(&self, node: &str, rev: Rev, to: Settled) -> Result<()> {
        self.store.settle(node, rev, to)
    }
    fn put_blob(&self, label: &str, from: &mut dyn Read) -> Result<Held> {
        self.store.put_blob(label, from)
    }
    fn read_blob(&self, id: &str) -> Result<Box<dyn Read + Send>> {
        self.store.read_blob(id)
    }
    fn blob_size(&self, id: &str) -> Result<u64> {
        self.store.blob_size(id)
    }
    fn read_blob_from(&self, id: &str, from: u64) -> Result<Box<dyn Read + Send>> {
        self.store.read_blob_from(id, from)
    }
    fn entry(&self, node: &str) -> Result<Entry> {
        self.store.entry(node)
    }
    fn children(&self, node: &str, after: Option<&str>, limit: usize) -> Result<Vec<Entry>> {
        let found = self.store.children(node, after, limit);
        self.hooks.after_look.now();
        found
    }
    fn all_children(&self, node: &str, after: Option<&str>, limit: usize) -> Result<Vec<Entry>> {
        self.store.all_children(node, after, limit)
    }
    fn ids_in(
        &self,
        node: &str,
        kinds: &[&str],
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<String>> {
        self.store.ids_in(node, kinds, after, limit)
    }
    fn child(&self, node: &str, name: &str) -> Result<Option<Entry>> {
        let found = self.store.child(node, name);
        self.hooks.after_look.now();
        found
    }
    fn trashed(&self, before: Option<(Time, String)>, limit: usize) -> Result<Vec<Entry>> {
        self.store.trashed(before, limit)
    }
    fn of_kinds(
        &self,
        kinds: &[&str],
        after: Option<(&str, &str)>,
        limit: usize,
    ) -> Result<Vec<Entry>> {
        self.store.of_kinds(kinds, after, limit)
    }
    fn all_limited(&self) -> Result<Vec<String>> {
        self.store.all_limited()
    }
    fn shared_with(&self, user: &str) -> Result<Vec<(String, Share)>> {
        self.store.shared_with(user)
    }
    fn settings(&self, node: &str) -> Result<Value> {
        self.hooks.asked.fetch_add(1, Ordering::SeqCst);
        self.store.settings(node)
    }
    fn shares(&self, node: &str) -> Result<BTreeMap<String, Share>> {
        self.hooks.asked.fetch_add(1, Ordering::SeqCst);
        self.store.shares(node)
    }
    fn accounts(&self) -> Result<BTreeMap<String, Account>> {
        self.store.accounts()
    }
    fn usage(&self, node: &str) -> Result<BTreeMap<String, Usage>> {
        self.store.usage(node)
    }
    fn total(&self, node: &str) -> Result<Usage> {
        self.store.total(node)
    }
    fn changes(&self, after: i64, limit: usize) -> Result<Vec<Changed>> {
        self.store.changes(after, limit)
    }
    fn changes_of(&self, node: &str, before: Option<i64>, limit: usize) -> Result<Vec<Changed>> {
        self.store.changes_of(node, before, limit)
    }
    fn moves(&self, node: &str) -> Result<Vec<Changed>> {
        self.store.moves(node)
    }
    fn changes_by(
        &self,
        user: &str,
        through: Option<&str>,
        since: Time,
        limit: usize,
    ) -> Result<Vec<Changed>> {
        self.store.changes_by(user, through, since, limit)
    }
    fn changed_by_request(&self, request: &str) -> Result<Vec<i64>> {
        self.store.changed_by_request(request)
    }
    fn keep(&self, all: Vec<Keep>) -> Result<()> {
        self.store.keep(all)
    }
    fn kept(&self, kind: &str, key: &str) -> Result<Option<Kept>> {
        self.hooks.before_kept.now();
        self.store.kept(kind, key)
    }
    fn kept_by(&self, kind: &str, owner: Option<&str>) -> Result<Vec<Kept>> {
        self.store.kept_by(kind, owner)
    }
    fn contents(&self, node: &str) -> Result<Seen<Option<Blob>>> {
        self.hooks.asked.fetch_add(1, Ordering::SeqCst);
        self.store.contents(node)
    }
    fn versions(&self, node: &str) -> Result<Vec<Version>> {
        self.store.versions(node)
    }
    fn memo(&self, node: &str, runner: &str) -> Result<Value> {
        self.store.memo(node, runner)
    }
    fn record(&self, node: &str, kind: &str, id: &str) -> Result<Seen<Option<Record>>> {
        self.store.record(node, kind, id)
    }
    fn records(&self, node: &str, query: &Query) -> Result<Seen<Vec<Record>>> {
        self.store.records(node, query)
    }
    fn tally(
        &self,
        node: &str,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Result<Seen<Vec<Tally>>> {
        self.store.tally(node, query, by, sums)
    }
    fn point(&self, from: &str, to: Vec<String>) -> Result<()> {
        self.store.point(from, to)
    }
    fn pointing_at(
        &self,
        node: &str,
        after: Option<&Pointer>,
        limit: usize,
    ) -> Result<Vec<Pointer>> {
        self.store.pointing_at(node, after, limit)
    }
    fn changed(
        &self,
        node: &str,
        kind: &str,
        after: Rev,
        limit: usize,
    ) -> Result<Seen<Vec<Moved>>> {
        self.store.changed(node, kind, after, limit)
    }
    fn mentions(&self, node: &str, blob: &str) -> Result<bool> {
        self.store.mentions(node, blob)
    }
    fn changed_in(&self, node: &str, rev: Rev) -> Result<Vec<(String, String, Was)>> {
        self.store.changed_in(node, rev)
    }
    fn history(&self, node: &str, kind: &str, id: &str) -> Result<Vec<Was>> {
        self.store.history(node, kind, id)
    }
    fn secret(&self, node: &str, name: &str) -> Result<Option<Secret>> {
        self.store.secret(node, name)
    }
    fn secrets(&self, node: &str) -> Result<Vec<String>> {
        self.store.secrets(node)
    }
    fn seal(&self, node: &str, about: &str, secret: &Secret) -> Result<Vec<u8>> {
        self.store.seal(node, about, secret)
    }
    fn unseal(&self, node: &str, about: &str, sealed: &[u8]) -> Result<Secret> {
        self.store.unseal(node, about, sealed)
    }
    fn folder(&self, node: &str) -> Result<PathBuf> {
        self.store.folder(node)
    }
    fn measure(&self, node: &str) -> Result<u64> {
        self.store.measure(node)
    }
    fn tell(&self, node: &str, by: By, tell: Vec<Tell>) -> Result<()> {
        self.store.tell(node, by, tell)
    }
    fn notices(
        &self,
        user: &str,
        unseen: bool,
        kinds: Option<&[String]>,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Vec<Notice>> {
        self.store.notices(user, unseen, kinds, before, limit)
    }
    fn count_unseen(&self, user: &str) -> Result<u64> {
        self.store.count_unseen(user)
    }
    fn see(&self, user: &str, which: Which, at: Time) -> Result<()> {
        self.store.see(user, which, at)
    }
    fn due(&self, by: Time, limit: usize) -> Result<Vec<Due>> {
        self.store.due(by, limit)
    }
    fn next_wake(&self) -> Result<Option<Time>> {
        self.store.next_wake()
    }
    fn opened(&self, opened: Opened) {
        self.store.opened(opened)
    }
    fn activity(&self, ask: &Ask) -> Result<Vec<Logged>> {
        self.store.activity(ask)
    }
    fn openings(&self, ask: &Ask) -> Result<Vec<Opening>> {
        self.store.openings(ask)
    }
    fn tidy(&self) -> Result<()> {
        self.store.tidy()
    }
    fn clean_up(&self) -> Result<Cleaned> {
        self.store.clean_up()
    }
    fn change(&self, number: i64) -> Result<Option<Changed>> {
        self.store.change(number)
    }
    fn answered(&self, node: &str, request: &str) -> Result<Option<Saved>> {
        self.store.answered(node, request)
    }
    fn last_change(&self) -> Result<i64> {
        self.store.last_change()
    }
}
