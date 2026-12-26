//! Records as they were, and the bytes that go with them.
//!
//! Bytes are only ever given through the node or record that mentions them. The
//! hash of a file gives nothing by itself, so it can be in any answer.

use crate::Inner;
use crate::find::Found;
use crate::people::Me;
use nbk_core::*;
use nbk_driver::{Blob, Fields, Record, Value};
use nbk_store::{Did, Was};

/// What a record was at a revision. `history` is everything that happened to it,
/// newest first.
fn at_revision(now: Option<Fields>, history: Vec<Was>, rev: Rev) -> Option<Fields> {
    let mut state = now;
    for was in history.into_iter().take_while(|was| was.rev > rev) {
        match was.did {
            Did::Added => state = None,
            Did::Removed => state = Some(was.before),
            Did::Changed => {
                let fields = state.get_or_insert_default();
                fields.extend(was.before);
                fields.retain(|_, value| !value.is_null());
            }
        }
    }
    state
}

/// What a blob is called in a record: next to it, or in the list beside the one
/// it is in.
fn name_of(fields: &Fields, blob: &str) -> Option<String> {
    let named = |value: &Value| Some(value.get("name")?.as_str()?.to_owned());
    fn next_to(value: &Value, blob: &str) -> Option<String> {
        match value {
            Value::Object(fields) => {
                let here = fields.values().any(|value| value.as_str() == Some(blob));
                let name = fields.get("name").and_then(Value::as_str);
                name.filter(|_| here)
                    .map(str::to_owned)
                    .or_else(|| fields.values().find_map(|value| next_to(value, blob)))
            }
            Value::Array(all) => all.iter().find_map(|value| next_to(value, blob)),
            _ => None,
        }
    }
    let beside = || {
        let lists = || fields.values().filter_map(Value::as_array);
        let at = lists().find_map(|all| Some((all.len(), all.iter().position(|v| v == blob)?)));
        let (length, at) = at?;
        let mut others = lists().filter(|all| all.len() == length);
        others.find_map(|all| named(&all[at]))
    };
    let whole = Value::Object(fields.clone());
    let own = || Some(fields.get("name")?.as_str()?.to_owned());
    next_to(&whole, blob).or_else(beside).or_else(own)
}

impl Inner {
    /// A record as it is, or as it was at a revision.
    ///
    /// Somebody may have changed it so that others no longer see something: a
    /// password in a message, or an event that became private. No driver can say
    /// that about the past. So how it was is only for whoever made it that way and
    /// for whoever changed it from that, because they have seen it. That goes for
    /// Admins too. They can take the change back, and then everybody sees that.
    pub fn record_at(
        &self,
        me: &Me,
        at: &Found,
        kind: &str,
        id: &str,
        rev: Option<Rev>,
    ) -> Result<(Rev, Record)> {
        let eyes = self.eyes(me, at)?;
        let missing = || Error::not_found(format!("{kind} {id}"));
        self.kind_of(&at.place, &at.entry)?
            .record(kind)
            .ok_or_else(missing)?;
        let (now, record) = eyes.one(kind, id)?;
        let Some(rev) = rev.filter(|rev| *rev < now) else {
            return Ok((now, record.ok_or_else(missing)?));
        };
        if rev < self.records_since(me, at)? {
            return Err(missing());
        }
        let history = self.history_of(at, &eyes, kind, id)?;
        let since = history.iter().take_while(|was| was.rev > rev).count();
        if since == 0 {
            // It is still the same.
            return Ok((rev, record.ok_or_else(missing)?));
        }
        let mine = |was: &Was| was.by.user.as_deref() == Some(me.id().as_str());
        if !history[since - 1..].iter().take(2).any(mine) {
            return Err(missing());
        }
        let fields = at_revision(record.map(|record| record.fields), history, rev);
        let mut record = Record::new(kind, id);
        record.fields = fields.ok_or_else(missing)?;
        Ok((rev, record))
    }

    /// A blob that something mentions, and what it is called there. Asking for
    /// any other is like asking for one that is not there.
    pub fn blob_in(
        &self,
        me: &Me,
        at: &Found,
        blob: &str,
        rev: Option<Rev>,
    ) -> Result<(String, Blob)> {
        let missing = || Error::not_found(format!("blob {blob}"));
        let sized = |name: String| {
            let bytes = self.storage.blob_size(blob).map_err(|e| self.wrong(e))?;
            let id = blob.to_owned();
            Ok((name, Blob { id, bytes }))
        };
        match &at.part {
            Some(Part::Path(_)) => Err(missing()),
            Some(Part::Record { kind, id }) => {
                let (_, record) = self.record_at(me, at, kind, id, rev)?;
                let shape = self.kind_of(&at.place, &at.entry)?;
                let def = shape.record(kind).ok_or_else(missing)?;
                if !def.blobs(&record.fields).contains(blob) {
                    return Err(missing());
                }
                sized(name_of(&record.fields, blob).unwrap_or_else(|| "file".into()))
            }
            None => {
                let account = at.place.bag.user.as_ref();
                if account.is_some_and(|a| a.picture.as_deref() == Some(blob)) {
                    let (_, found) = sized(String::new())?;
                    return Ok((self.picture_name(at, &found)?, found));
                }
                // Whoever sees the node sees what it looks like. What it looked like
                // before is over.
                if at.place.look.picture.as_deref() == Some(blob) {
                    let (_, found) = sized(String::new())?;
                    return Ok((self.picture_name(at, &found)?, found));
                }
                // Its hash gives nobody a version that they cannot read anyway.
                let mut all = self.versions_for(me, at)?.into_iter();
                let found = all.find(|version| version.blob.id == blob);
                Ok((at.entry.name.clone(), found.ok_or_else(missing)?.blob))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_driver::json;

    fn fields(value: Value) -> Fields {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn a_record_can_be_followed_back() {
        let was = |rev, did, before| Was {
            rev,
            by: Default::default(),
            did,
            before: fields(before),
        };
        let history = || {
            vec![
                was(7, Did::Added, json!({})),
                was(5, Did::Removed, json!({ "title": "Boat" })),
                was(
                    4,
                    Did::Changed,
                    json!({ "place": "Harbor", "title": "Raft" }),
                ),
                was(2, Did::Added, json!({})),
            ]
        };
        let now = fields(json!({ "title": "Again" }));
        let at = |rev| at_revision(Some(now.clone()), history(), rev).map(Value::Object);
        assert_eq!(at(7), Some(json!({ "title": "Again" })));
        assert_eq!(at(6), None);
        assert_eq!(at(5), None);
        assert_eq!(at(4), Some(json!({ "title": "Boat" })));
        assert_eq!(at(3), Some(json!({ "title": "Raft", "place": "Harbor" })));
        assert_eq!(at(2), at(3));
        assert_eq!(at(1), None);
    }

    #[test]
    fn a_blob_has_the_name_it_was_given() {
        let name = |value: Value| name_of(&fields(value), "b");
        // Some drivers keep them together, and some in two lists.
        let together = json!({ "files": [{ "name": "a.pdf", "blob": "a" }, { "name": "b.pdf", "blob": "b" }] });
        assert_eq!(name(together).as_deref(), Some("b.pdf"));
        let apart =
            json!({ "blobs": ["a", "b"], "files": [{ "name": "a.png" }, { "name": "b.png" }] });
        assert_eq!(name(apart).as_deref(), Some("b.png"));
        assert_eq!(
            name(json!({ "file": "b", "name": "one.txt" })).as_deref(),
            Some("one.txt")
        );
        assert_eq!(name(json!({ "file": "b" })), None);
    }
}
