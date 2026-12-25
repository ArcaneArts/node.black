//! Keeping a copy at another Git host, over HTTP.
//!
//! Git can do this by itself, but then it would open its own connection and
//! would have to be told the password. So we speak the protocol for pushing,
//! which is short, and whoever calls carries the requests.
//!
//! What others did at the other host is never overwritten. A branch there only
//! moves if it is where we last put it, or if nothing is lost by moving it.

use super::run::{self, Pieces, word};
use super::serve::{packet, packets};
use super::{Error, Id, Repo, Result, Service};
use gix_object::bstr::ByteSlice;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};

/// A request to the other host.
pub struct Request {
    /// The whole address.
    pub address: String,
    /// For a `POST`: the type of what is sent, and the bytes. Otherwise it is a
    /// `GET`.
    pub body: Option<(String, Box<dyn Read + Send>)>,
}

/// Sends a request and gives the status and the body of the answer.
pub type Carry<'a> = dyn FnMut(Request) -> Result<(u16, Box<dyn Read + Send>)> + 'a;

/// What happened to the copies of branches and tags.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mirrored {
    /// Where each of them is at the other host now, as far as it came from us.
    /// To be handed in the next time.
    pub there: BTreeMap<String, Id>,
    /// Those that are not in step, and why.
    pub apart: BTreeMap<String, String>,
}

impl Repo {
    /// Brings the branches and tags at another host in step with ours. `before`
    /// is what this gave the last time.
    pub fn mirror(
        &self,
        address: &str,
        before: &BTreeMap<String, Id>,
        carry: &mut Carry<'_>,
    ) -> Result<Mirrored> {
        let address = address.trim_end_matches('/');
        let service = Service::Push.name();
        let theirs = self.listed(&format!("{address}/info/refs?service={service}"), carry)?;
        let ours = self.refs()?;
        let mut out = Mirrored::default();
        let mut moves = Vec::new();
        for (name, id) in &ours {
            let there = theirs.get(name).copied();
            if there == Some(*id) {
                out.there.insert(name.clone(), *id);
            } else if self.may_move(name, there, before.get(name).copied(), *id)? {
                moves.push((name.clone(), there, Some(*id)));
            } else {
                let why = "somebody changed it there";
                out.apart.insert(name.clone(), why.into());
            }
        }
        // Gone here, and there it is still what we made of it.
        for (name, id) in before.iter().filter(|(name, _)| !ours.contains_key(*name)) {
            if theirs.get(name) == Some(id) {
                moves.push((name.clone(), Some(*id), None));
            }
        }
        if moves.is_empty() {
            return Ok(out);
        }
        let body = self.push_of(&moves, theirs.values().copied())?;
        let (status, answer) = carry(Request {
            address: format!("{address}/{service}"),
            body: Some((Service::Push.question_type(), body)),
        })?;
        expect_fine(status)?;
        let said = report(answer)?;
        for (name, _, new) in moves {
            match (said.get(&name), new) {
                (Some(Ok(())), Some(new)) => drop(out.there.insert(name, new)),
                (Some(Ok(())), None) => {}
                (Some(Err(why)), _) => drop(out.apart.insert(name, why.clone())),
                (None, _) => drop(
                    out.apart
                        .insert(name, "there was no answer about it".into()),
                ),
            }
        }
        Ok(out)
    }

    /// Whether a branch at the other host can go to `new` without losing what
    /// somebody else did.
    fn may_move(&self, name: &str, there: Option<Id>, ours: Option<Id>, new: Id) -> Result<bool> {
        let Some(there) = there else {
            return Ok(true);
        };
        if Some(there) == ours {
            return Ok(true);
        }
        // Tags do not move forward. They are the same or not.
        let branch = name.starts_with("refs/heads/");
        Ok(branch && self.contains(there) && self.is_part_of(there, new)?)
    }

    /// The branches and tags of the other host.
    fn listed(&self, address: &str, carry: &mut Carry<'_>) -> Result<BTreeMap<String, Id>> {
        let (status, mut answer) = carry(Request {
            address: address.into(),
            body: None,
        })?;
        expect_fine(status)?;
        let strange = || Error::Connection {
            why: "there is no Git host at this address".into(),
        };
        let mut lines = packets(&mut answer).map_err(|_| strange())?;
        if lines
            .first()
            .is_some_and(|line| line.starts_with(b"# service="))
        {
            lines = packets(&mut answer).map_err(|_| strange())?;
        }
        let mut refs = BTreeMap::new();
        for line in lines {
            let mut parts = Pieces::of(line.trim_end());
            let about = parts.next().unwrap_or_default();
            let able = parts.next().unwrap_or_default();
            if able.contains_str("object-format=sha256") {
                let why = "the other host uses another kind of ID".into();
                return Err(Error::Connection { why });
            }
            let Some((id, name)) = about.split_once_str(b" ") else {
                return Err(strange());
            };
            let kept = name.starts_with(b"refs/heads/") || name.starts_with(b"refs/tags/");
            if let (true, Ok(name), Some(id)) = (kept, name.to_str(), Id::from_git(id)?) {
                refs.insert(name.to_owned(), id);
            }
        }
        Ok(refs)
    }

    /// What to send: which names move, and every object that is needed for it.
    fn push_of(
        &self,
        moves: &[(String, Option<Id>, Option<Id>)],
        theirs: impl Iterator<Item = Id>,
    ) -> Result<Box<dyn Read + Send>> {
        let mut head = Vec::new();
        let mut wanted = String::new();
        for (nth, (name, old, new)) in moves.iter().enumerate() {
            let mut line = format!("{} {} {name}", Id::or_zeros(*old), Id::or_zeros(*new));
            if nth == 0 {
                line += "\0report-status delete-refs agent=node.black";
            }
            head.extend(packet(line.as_bytes()));
            wanted.extend(new.map(|id| format!("{id}\n")));
        }
        head.extend(b"0000");
        if wanted.is_empty() {
            return Ok(Box::new(Cursor::new(head)));
        }
        wanted += "--not\n";
        for id in theirs.filter(|id| self.contains(*id)) {
            wanted += &format!("{id}\n");
        }
        let pack = self.run("pack-objects").within(run::LONG).args([
            "--revs",
            "--stdout",
            "--delta-base-offset",
            "--quiet",
        ]);
        let pack = pack.input(wanted.into_bytes()).stream()?;
        Ok(Box::new(Cursor::new(head).chain(pack)))
    }
}

fn expect_fine(status: u16) -> Result<()> {
    let why = match status {
        200 => return Ok(()),
        401 | 403 => "the other host does not accept this name and password".into(),
        404 => "there is no repository at this address".into(),
        other => format!("the other host answered with {other}"),
    };
    Err(Error::Connection { why })
}

/// What the other host says became of each name.
fn report(
    mut answer: Box<dyn Read + Send>,
) -> Result<BTreeMap<String, std::result::Result<(), String>>> {
    let lines = packets(&mut answer).map_err(|e| Error::Connection { why: e.to_string() })?;
    let mut said = BTreeMap::new();
    for line in lines {
        let line = word(&line).to_owned();
        if let Some(why) = line.strip_prefix("unpack ").filter(|why| *why != "ok") {
            let why = format!("the other host could not read it: {why}");
            return Err(Error::Connection { why });
        } else if let Some(name) = line.strip_prefix("ok ") {
            said.insert(name.to_owned(), Ok(()));
        } else if let Some((name, why)) = line.strip_prefix("ng ").and_then(|l| l.split_once(' ')) {
            said.insert(name.to_owned(), Err(why.to_owned()));
        }
    }
    Ok(said)
}
