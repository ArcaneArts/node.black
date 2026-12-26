//! The operations about devices in the same network.

use crate::{ASKED, CHOICE, Conn, DEVICES, Device, Inner, LOOKS, NETWORKS, Nears, PERMITS};
use crate::{PIECE, Permit, Place, TOLD, hold, is_hex, plain, random};
use nbk_core::op::{self, Read};
use nbk_core::*;
use nbk_driver::{Blob, async_trait};
use std::time::Instant;

/// Smaller contents are never worth asking around for, so nobody is remembered for
/// having them.
const SMALL: u64 = 64 << 10;

/// Somebody to ask, before we know whether they may know of it.
struct Maybe {
    conn: Conn,
    device: Device,
    /// Those who have it for certain, or will before us. Then those who began later.
    /// Then those of whom nobody knows.
    rank: u8,
    load: usize,
    order: u64,
}

impl Inner {
    /// Whether an Admin lets devices do this at all.
    async fn is_on(&self) -> Result<bool> {
        let chosen = self.tree.chosen_for_all(CHOICE).await?;
        Ok(chosen != Some(false.into()))
    }

    async fn meet(&self, caller: &Caller, ask: op::Meet) -> Result<Met> {
        self.tree.is_somebody(caller).await?;
        let conn = match (&caller.connection, &caller.really) {
            (Some(conn), None) => conn.clone(),
            _ => return Err(Error::unsupported("this for anything but a device")),
        };
        if !is_hex(&ask.key) {
            return Err(Error::bad_input("key", "has 64 letters and digits"));
        }
        let on = self.is_on().await?;
        // One that is in no private network, or says something else than an address,
        // is simply not near anybody there.
        let at = ask.at.iter().filter_map(|text| Place::parse(text));
        let at: Vec<Place> = at.take(NETWORKS).collect();
        let mut known = hold(&self.known);
        known.tidy();
        if !on || at.is_empty() {
            known.devices.remove(&conn);
            return Ok(Met { on, near: false });
        }
        let near = known
            .devices
            .iter()
            .any(|(other, one)| *other != conn && common(&at, &one.at).next().is_some());
        if known.devices.len() < DEVICES || known.devices.contains_key(&conn) {
            let device = Device {
                caller: plain(caller),
                key: ask.key,
                at,
                port: ask.port.filter(|port| *port > 0),
                said: Instant::now(),
            };
            known.devices.insert(conn, device);
        }
        Ok(Met { on, near })
    }

    /// What is in a file now, if that is still what somebody means.
    async fn still(&self, caller: &Caller, node: &NodeId, hash: &str) -> Result<Option<Blob>> {
        let blob = self.tree.contents_for(caller, node).await?;
        Ok(blob.filter(|blob| blob.id == hash))
    }

    /// Everybody else in the same network, the best to ask first.
    fn others(&self, conn: &str, hash: &str) -> Option<(Device, Vec<Maybe>)> {
        let mut known = hold(&self.known);
        known.tidy();
        let mine = known.devices.get(conn)?.clone();
        let order = known.seen(conn, hash, false);
        let by = known.files.get(hash).map(|file| file.by.clone());
        let by = by.unwrap_or_default();
        let near = known.devices.iter().filter(|(other, one)| {
            *other != conn && one.port.is_some() && common(&mine.at, &one.at).next().is_some()
        });
        let mut all: Vec<Maybe> = near
            .map(|(other, one)| {
                let theirs = by.iter().find(|(conn, _)| conn == other).map(|(_, o)| *o);
                Maybe {
                    conn: other.clone(),
                    device: one.clone(),
                    rank: match theirs {
                        Some(theirs) if theirs < order => 0,
                        Some(_) => 1,
                        None => 2,
                    },
                    load: known.load(other),
                    order: theirs.unwrap_or_default(),
                }
            })
            .collect();
        // Whoever gives nothing right now comes first. So with many who want the same,
        // each gets it from the one before, and nobody has to give it to all of them.
        all.sort_by(|a, b| {
            let by = |it: &Maybe| (it.rank, it.load, it.order);
            by(a).cmp(&by(b)).then_with(|| a.conn.cmp(&b.conn))
        });
        all.truncate(LOOKS);
        Some((mine, all))
    }

    async fn near(&self, caller: &Caller, ask: op::Near) -> Result<Nearby> {
        let hash = ask.hash.clone();
        let node = self.tree.pass(caller, &ask.into()).await?.node;
        let mut found = Nearby {
            piece: PIECE,
            from: vec![],
        };
        let conn = match (&caller.connection, &caller.really) {
            (Some(conn), None) if is_hex(&hash) => conn,
            _ => return Ok(found),
        };
        if !self.is_on().await? {
            return Ok(found);
        }
        let Some(blob) = self.still(caller, &node, &hash).await? else {
            return Ok(found);
        };
        let Some((mine, others)) = self.others(conn, &hash) else {
            return Ok(found);
        };
        let mut told = Vec::new();
        for one in others {
            // Somebody who may not read it must not learn that it is there, which they
            // would by being asked.
            let theirs = self.still(&one.device.caller, &node, &hash).await?;
            if theirs.as_ref() == Some(&blob) {
                told.push(one);
            }
            if told.len() == TOLD {
                break;
            }
        }
        if told.is_empty() {
            return Ok(found);
        }
        // The same as reading it here: it is in the access log before anybody gets a
        // byte, and whoever may not open it is refused.
        let read = whole(&node);
        let (contents, bytes) = self.core.open(caller, read).await?;
        if contents.blob.as_ref() != Some(&blob) {
            return Ok(found);
        }
        if blob.bytes > PIECE {
            self.lists.begin(&hash, blob.bytes, bytes);
        }
        let mut known = hold(&self.known);
        if known.permits.len() + told.len() > PERMITS {
            return Ok(found);
        }
        for (i, one) in told.into_iter().enumerate() {
            let permit = random()?;
            let port = one.device.port.unwrap_or_default();
            let at = common(&mine.at, &one.device.at);
            found.from.push(Giver {
                key: one.device.key,
                at: at.map(|it| it.with_port(port).to_string()).collect(),
                permit: permit.clone(),
                // Also of whom nobody knows. They could begin at this very moment, and
                // then all of them would wait for each other.
                whole: one.rank > 0,
            });
            let new = Permit {
                giver: one.conn,
                taker: plain(caller),
                key: mine.key.clone(),
                node: node.clone(),
                hash: hash.clone(),
                used: Instant::now(),
                // This is the one who gives it, most likely. The others are only asked
                // if they have to be.
                asks: if i == 0 && one.rank == 0 { 2 } else { 0 },
            };
            known.permits.insert(permit, new);
        }
        Ok(found)
    }

    async fn piece_hashes(&self, caller: &Caller, ask: op::PieceHashes) -> Result<PieceList> {
        let (hash, after) = (ask.hash.clone(), ask.after);
        let node = self.tree.pass(caller, &ask.into()).await?.node;
        let other = || Error::not_found("those contents");
        let blob = self.still(caller, &node, &hash).await?;
        let blob = blob.ok_or_else(other)?;
        if blob.bytes <= PIECE {
            let hashes = if after == 0 { vec![hash] } else { vec![] };
            return Ok(PieceList {
                hashes,
                more: false,
            });
        }
        if self.lists.is_missing(&hash) {
            // Such as after a start of the server.
            let (contents, bytes) = self.core.open(caller, whole(&node)).await?;
            if contents.blob.as_ref() != Some(&blob) {
                return Err(other());
            }
            self.lists.begin(&hash, blob.bytes, bytes);
        }
        let found = self.lists.after(&hash, after).await;
        found.ok_or_else(|| Error::broken("those contents cannot be read"))
    }

    async fn may_give(&self, caller: &Caller, ask: op::MayGive) -> Result<Allowed> {
        self.tree.is_somebody(caller).await?;
        // Before anything is looked at, so that nobody takes this for newer than it is.
        let at = self.began.elapsed().as_millis() as u64;
        let on = self.is_on().await?;
        let mut permits = Vec::with_capacity(ask.permits.len().min(ASKED));
        for (i, shown) in ask.permits.iter().enumerate() {
            let yes = match on && i < ASKED {
                true => self.may_have(caller, shown).await?,
                false => None,
            };
            permits.push(yes);
        }
        Ok(Allowed {
            run: self.run.clone(),
            at,
            permits,
        })
    }

    /// What somebody who came to this caller with a permit may have from them now.
    async fn may_have(&self, caller: &Caller, shown: &Shown) -> Result<Option<Blob>> {
        let permit = hold(&self.known).permits.get(&shown.permit).cloned();
        let ours = |permit: &Permit| {
            caller.really.is_none()
                && caller.connection.as_ref() == Some(&permit.giver)
                && permit.key == shown.key
        };
        let Some(permit) = permit.filter(ours) else {
            return Ok(None);
        };
        let theirs = self
            .still(&permit.taker, &permit.node, &permit.hash)
            .await?;
        // Also whoever gives. If they lost access, their copy is about to go.
        let ours = self.still(caller, &permit.node, &permit.hash).await?;
        let yes = theirs.filter(|theirs| ours.as_ref() == Some(theirs));
        let mut known = hold(&self.known);
        match (&yes, known.permits.get_mut(&shown.permit)) {
            (Some(_), Some(permit)) => {
                permit.used = Instant::now();
                permit.asks = permit.asks.saturating_add(1);
            }
            // Whoever gets access back asks for a new one.
            (None, Some(_)) => drop(known.permits.remove(&shown.permit)),
            (_, None) => {}
        }
        Ok(yes)
    }

    /// Remembers who has something because they wrote it.
    fn wrote(&self, caller: &Caller, answer: &Answer) {
        let entry = match answer {
            Answer::Write(entry) => entry,
            Answer::Create(made) => &made.entry,
            _ => return,
        };
        let large = entry.bytes.is_some_and(|bytes| bytes >= SMALL);
        if let (true, Some(conn), Some(hash)) = (large, &caller.connection, &entry.hash) {
            hold(&self.known).seen(conn, hash, true);
        }
    }
}

/// Reading all of a file, as it is now.
fn whole(node: &NodeId) -> Read {
    Read {
        r#ref: node.clone().into(),
        rev: None,
        blob: None,
        r#as: None,
        from: None,
        to: None,
    }
}

/// Where the second of two is, in networks that the first is in as well.
fn common(mine: &[Place], theirs: &[Place]) -> impl Iterator<Item = Place> {
    let near = |it: &&Place| mine.iter().any(|mine| mine.is_near(it));
    theirs.iter().filter(near).copied()
}

#[async_trait]
impl Core for Nears {
    async fn run(&self, caller: &Caller, request: Request) -> Result<Answer> {
        let it = &self.0;
        Ok(match request.op {
            Op::Meet(ask) => Answer::Meet(it.meet(caller, ask).await?),
            Op::Near(ask) => Answer::Near(it.near(caller, ask).await?),
            Op::PieceHashes(ask) => Answer::PieceHashes(it.piece_hashes(caller, ask).await?),
            Op::MayGive(ask) => Answer::MayGive(it.may_give(caller, ask).await?),
            _ => {
                let answer = it.core.run(caller, request).await?;
                it.wrote(caller, &answer);
                answer
            }
        })
    }

    async fn send(&self, caller: &Caller, request: Request, bytes: Bytes) -> Result<Answer> {
        let answer = self.0.core.send(caller, request, bytes).await?;
        self.0.wrote(caller, &answer);
        Ok(answer)
    }

    async fn write_late(
        &self,
        caller: &Caller,
        write: op::Write,
        id: String,
        bytes: Bytes,
    ) -> Result<Entry> {
        self.0.core.write_late(caller, write, id, bytes).await
    }

    async fn open(&self, caller: &Caller, read: Read) -> Result<(Contents, Bytes)> {
        self.0.core.open(caller, read).await
    }

    async fn answer(
        &self,
        caller: &Caller,
        node: &Target,
        ask: nbk_driver::Ask,
    ) -> Result<nbk_driver::Answer> {
        self.0.core.answer(caller, node, ask).await
    }

    async fn watch(&self, caller: &Caller, watch: op::Watch) -> Result<Box<dyn Events>> {
        self.0.core.watch(caller, watch).await
    }
}
