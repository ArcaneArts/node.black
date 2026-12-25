//! For doors at which nobody signs in, such as a name server that answers the
//! whole world: what they need to know, and nothing that changes anything.
//!
//! Whoever asks at such a door has no account, so there is no access to check in
//! here. The door decides what a stranger may hear, which is why it only gets the
//! types of record it asks for by name.

use crate::{Inner, Tree, hold, live};
use nbk_core::{Error, Hidden, Result, Time};
use nbk_driver::{Known, Query, Record, Value};

/// How many nodes or records to read at a time.
const PAGE: usize = 500;

/// A node that a door without an account answers for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    /// Its ID.
    pub node: String,
    /// When it was made.
    pub made: Time,
    /// When it, or something in it, last changed.
    pub changed: Time,
}

/// Rings when something in the organization changed.
pub struct News(live::Changes);

impl News {
    /// Waits for the next change, whatever it is.
    pub async fn next(&mut self) {
        self.0.next().await;
    }
}

impl Tree {
    /// Every node with a record of this shape that is not in the trash, the one
    /// that was made first in front.
    pub async fn served(&self, shape: &str) -> Result<Vec<Served>> {
        let shape = shape.to_owned();
        self.wait(move |tree, _| tree.served(&shape)).await
    }

    /// All records of one type in a node. Never for a personal type.
    pub async fn records_for_strangers(&self, node: &str, kind: &str) -> Result<Vec<Record>> {
        let (node, kind) = (node.to_owned(), kind.to_owned());
        self.wait(move |tree, _| tree.plain_records(&node, &kind))
            .await
    }

    /// Signs with a secret somebody typed for a node, for a door that has to prove
    /// that it knows it. The secret itself stays in here. `None` if there is none.
    /// See [`Cx::mac`](nbk_driver::Cx::mac).
    pub async fn mac_for_door(
        &self,
        node: &str,
        secret: &str,
        bytes: &[u8],
    ) -> Result<Option<Vec<u8>>> {
        let (node, name, bytes) = (node.to_owned(), secret.to_owned(), bytes.to_owned());
        self.wait(move |tree, _| {
            let secret = tree.owned(&node, &name)?.secret;
            secret.map(|secret| mac(&secret, &bytes)).transpose()
        })
        .await
    }

    /// Hears of every change from here on.
    pub fn news(&self) -> News {
        News(self.0.live.listen())
    }

    /// Has a runner of a node run soon, because somebody outside said that there
    /// is something new. Nothing happens if there is no such runner.
    pub fn run_soon(&self, node: &str, runner: &str) {
        self.0.run_soon(node, runner);
    }
}

impl Inner {
    /// Goes through every node of the kinds that are known to have a shape, apart
    /// from what is in the trash.
    fn each_with(
        &self,
        shape: &str,
        mut each: impl FnMut(&nbk_store::Entry) -> Result<()>,
    ) -> Result<()> {
        let kinds = self.drivers.with_shape(shape);
        let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
        if kinds.is_empty() {
            return Ok(());
        }
        let mut after: Option<(String, String)> = None;
        loop {
            let from = after.as_ref().map(|(k, id)| (k.as_str(), id.as_str()));
            let page = self.storage.of_kinds(&kinds, from, PAGE);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else {
                return Ok(());
            };
            after = Some((last.kind.clone(), last.id.clone()));
            for entry in &page {
                if self.place_of(entry)?.in_trash().is_none() {
                    each(entry)?;
                }
            }
        }
    }

    fn served(&self, shape: &str) -> Result<Vec<Served>> {
        let mut out = Vec::new();
        self.each_with(shape, |entry| {
            out.push(Served {
                node: entry.id.clone(),
                made: entry.made,
                changed: entry.changed,
            });
            Ok(())
        })?;
        out.sort_by(|a, b| (a.made, &a.node).cmp(&(b.made, &b.node)));
        Ok(out)
    }

    fn plain_records(&self, node: &str, kind: &str) -> Result<Vec<Record>> {
        let entry = self.storage.entry(node).map_err(|e| self.wrong(e))?;
        let known = self.drivers.get(&entry.kind)?;
        let def = known.kind.open_record(kind);
        if def.is_none_or(|def| def.personal) {
            return Err(Error::broken(format!("{kind} is not for a door")));
        }
        let mut query = Query::of(kind, PAGE);
        let mut out = Vec::new();
        loop {
            let page = self.storage.records(node, &query);
            let page = page.map_err(|e| self.wrong(e))?.it;
            query.after = page.last().map(|last| query.place(last));
            let full = page.len() == PAGE;
            out.extend(page);
            if !full {
                return Ok(out);
            }
        }
    }

    /// Records of a shape with this value in a field, wherever they are. For
    /// drivers, see [`Cx::known`](nbk_driver::Cx::known).
    pub fn known(&self, shape: &str, field: &str, value: &Value) -> Result<Vec<Known>> {
        let mut out = Vec::new();
        self.each_with(shape, |entry| {
            let kind = &self.drivers.get(&entry.kind)?.kind;
            for fits in kind.provides.iter().filter(|p| p.shape == shape) {
                let Some(ours) = fits.fields.get(field) else {
                    continue;
                };
                let query = Query::of(&fits.record, PAGE);
                let query = query.only(ours, nbk_driver::Is::Equal, value.clone());
                let found = self.storage.records(&entry.id, &query);
                for record in found.map_err(|e| self.wrong(e))?.it {
                    let value = |(theirs, ours): (&String, &String)| {
                        Some((theirs.clone(), record.fields.get(ours)?.clone()))
                    };
                    out.push(Known {
                        node: entry.id.clone(),
                        fields: fits.fields.iter().filter_map(value).collect(),
                        id: record.id,
                    });
                }
            }
            Ok(())
        })?;
        Ok(out)
    }

    fn run_soon(&self, node: &str, runner: &str) {
        let Ok(entry) = self.storage.entry(node) else {
            return;
        };
        let known = self.drivers.find(&entry.kind);
        if known.is_some_and(|known| known.kind.runners.iter().any(|def| def.id == runner)) {
            hold(&self.runs.asked).insert((node.to_owned(), runner.to_owned()));
        }
    }
}

/// The key that a secret stands for: what Base64 says, or the text itself.
pub(crate) fn key_of(secret: &Hidden) -> Vec<u8> {
    use base64::Engine as _;
    let text = secret.reveal().trim();
    let read = base64::engine::general_purpose::STANDARD.decode(text);
    read.unwrap_or_else(|_| text.as_bytes().to_vec())
}

pub(crate) fn mac(secret: &Hidden, bytes: &[u8]) -> Result<Vec<u8>> {
    use hmac::{Hmac, KeyInit, Mac};
    let wrong = |_| Error::broken("a key that cannot sign");
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(&key_of(secret)).map_err(wrong)?;
    mac.update(bytes);
    Ok(mac.finalize().into_bytes().to_vec())
}
