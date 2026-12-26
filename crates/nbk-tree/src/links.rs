//! What points at something: links, fields that hold a node, and refs in texts.
//!
//! Storage keeps who points where. It sees links and fields by itself. Refs in a
//! text are found here, whenever the index for searching reads that text.

use crate::find::Found;
use crate::people::Me;
use crate::{Inner, limit, talks};
use nbk_core::{Backlink, Error, NodeId, Page, Part, Ref, Result, op};
use nbk_driver::{Fields, Piece, Value};
use nbk_store::Pointer;
use std::collections::BTreeSet;
use std::io::Read;

/// How many are looked at in one go.
const SOME: usize = 500;
/// After every target of a source, because no ref has this in it.
const END: &str = "\u{10ffff}";
/// The longest text that is looked through for refs, in bytes.
const LONGEST: u64 = 8 << 20;

impl Inner {
    pub fn backlinks(&self, me: &Me, at: &Found, ask: &op::Backlinks) -> Result<Page<Backlink>> {
        let limit = limit(ask.limit);
        let target = at.at();
        let node = target.node.as_str();
        // After everything that the last source on the page before points at.
        let mut after = ask.after.clone().map(|from| Pointer {
            from,
            to: END.into(),
        });
        // Each source counts once, however many places it points at.
        let mut last = None;
        let mut items = Vec::new();
        let mut shown = BTreeSet::new();
        loop {
            let page = self.storage.pointing_at(node, after.as_ref(), SOME);
            let page = page.map_err(|e| self.wrong(e))?;
            let full = page.len() == SOME;
            for pointer in &page {
                let fits =
                    at.part.is_none() || pointer.to.parse().is_ok_and(|to: Ref| to == target);
                if !fits || last.as_ref() == Some(&pointer.from) {
                    continue;
                }
                last = Some(pointer.from.clone());
                let found = self.pointing(me, at, &pointer.from)?;
                // Two remarks in one conversation are one place to go to.
                let Some(found) = found.filter(|it| shown.insert(it.r#ref.clone())) else {
                    continue;
                };
                items.push(found);
                if items.len() == limit {
                    return Ok(Page { items, next: last });
                }
            }
            if !full {
                return Ok(Page { items, next: None });
            }
            after = page.into_iter().next_back();
        }
    }

    /// Something that points at a node, the way somebody may see it. `None` if they
    /// cannot, or if it is no news: a node is full of refs to itself.
    fn pointing(&self, me: &Me, at: &Found, source: &str) -> Result<Option<Backlink>> {
        let mut from: Ref = source.parse()?;
        if from.node == at.place.id && at.part.is_none() {
            return Ok(None);
        }
        let (place, entry) = match self.place(&from.node) {
            Ok(found) => found,
            Err(Error::NotFound { .. }) => return Ok(None),
            Err(e) => return Err(e),
        };
        // What is in the trash is no place to go to, also for whoever can take it
        // out again.
        if !me.sees(&place) || place.in_trash().is_some() {
            return Ok(None);
        }
        if let Some(Part::Record { kind, id }) = &from.part {
            let shown = if talks::is_ours(kind) {
                self.talk_with(&from.node, kind, id)?
            } else {
                self.for_its_owner(me, &entry.kind, kind, id)
            };
            let Some((kind, id)) = shown else {
                return Ok(None);
            };
            from.part = Some(Part::Record { kind, id });
        }
        Ok(Some(Backlink {
            r#ref: from,
            entry: self.entry(me, &place, &entry),
        }))
    }

    /// A record of a driver, by the ID that people know it by. A personal one is
    /// only there for whoever it belongs to, and starts with who that is.
    fn for_its_owner(
        &self,
        me: &Me,
        node_kind: &str,
        kind: &str,
        id: &str,
    ) -> Option<(String, String)> {
        let known = self.drivers.find(node_kind)?;
        let def = known.kind.open_record(kind)?;
        let id = match def.personal {
            false => id,
            true => {
                let (owner, id) = id.split_once('/')?;
                (owner == me.id().as_str()).then_some(id)?
            }
        };
        Some((kind.to_owned(), id.to_owned()))
    }

    /// The contents of a node, if they are text and not very long.
    pub fn plain_text(&self, entry: &nbk_store::Entry) -> Result<Option<String>> {
        if entry.bytes.is_none_or(|bytes| bytes > LONGEST) {
            return Ok(None);
        }
        let contents = self.storage.contents(&entry.id);
        let Some(blob) = contents.map_err(|e| self.wrong(e))?.it else {
            return Ok(None);
        };
        // What is on another server is not read only to find out where it points.
        if self.is_only_there(&crate::stored::id(&entry.id)?, &blob.id) {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        let from = match self.brought_lately(&blob.id, 0)? {
            Some(from) => from,
            None => {
                let from = self.storage.read_blob(&blob.id);
                from.map_err(|e| self.wrong(e))?
            }
        };
        let read = from.take(LONGEST).read_to_end(&mut bytes);
        read.map_err(|e| Error::broken(format!("reading stopped: {e}")))?;
        Ok(String::from_utf8(bytes).ok())
    }

    /// Remembers where the text of something points: the contents of a node, or one
    /// record. `id` is the one it has in storage.
    pub fn text_points(
        &self,
        node: &NodeId,
        record: Option<(&str, &str)>,
        text: Option<&str>,
        fields: Option<&Fields>,
        pieces: &[Piece],
    ) -> Result<()> {
        let mut found = BTreeSet::new();
        let mut look = |text: &str| {
            let refs = Ref::all_in(text);
            found.extend(refs.iter().map(Ref::to_string));
        };
        text.into_iter().for_each(&mut look);
        fields
            .into_iter()
            .flat_map(Fields::values)
            .for_each(|value| texts_in(value, &mut look));
        // What a driver says, for a text that names things in a way of its own.
        pieces
            .iter()
            .flat_map(|piece| &piece.links)
            .for_each(|link| look(link));
        let from = match record {
            None => Ref::from(node.clone()),
            Some((kind, id)) => Ref::record(node.clone(), kind, id),
        };
        let pointed = self
            .storage
            .point(&from.to_string(), found.into_iter().collect());
        match pointed {
            // It was removed a moment ago.
            Err(nbk_store::Error::NotFound { .. }) => Ok(()),
            pointed => pointed.map_err(|e| self.wrong(e)),
        }
    }
}

/// Every text in a value, however deep.
fn texts_in(value: &Value, look: &mut impl FnMut(&str)) {
    match value {
        Value::String(text) => look(text),
        Value::Array(all) => all.iter().for_each(|one| texts_in(one, look)),
        Value::Object(all) => all.values().for_each(|one| texts_in(one, look)),
        _ => {}
    }
}
