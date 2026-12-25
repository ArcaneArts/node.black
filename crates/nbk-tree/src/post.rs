//! Whom something is for that comes with an address, and bringing it there.
//!
//! Everything about that is in two [`shapes`](nbk_driver::shapes): a node looks
//! after a domain, and in it are addresses with the node that each leads to. An
//! address only counts in the node that has the domain, and if two nodes say that
//! they have it, in the one that was made first. Otherwise anybody could make a
//! domain of the same name and read what is for others.

use crate::{Inner, Tree, stored};
use nbk_core::{Error, Result};
use nbk_driver::{Arrival, Is, Query, Value, When};
use std::sync::Arc;

/// Whose an address is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whose {
    /// Of a domain that takes nothing here.
    Nobodys,
    /// The domain is here, and there is no such address in it.
    Unknown,
    /// The node it leads to, by its ID.
    Node(String),
    /// It leads to something in the trash. Whoever brings it should come again,
    /// because somebody may take that out.
    Resting,
}

/// What stands for every address that nobody else has.
const ANY: &str = "*";
/// Everybody who has a domain has these, whether they made them or not. Others
/// write to them when something is wrong with it. (RFC 2142)
const ALWAYS: [&str; 2] = ["postmaster", "abuse"];

impl Tree {
    /// Whose an address is, in any letter case.
    pub async fn whose(&self, address: &str) -> Result<Whose> {
        let address = address.to_lowercase();
        self.wait(move |tree, _| tree.whose(&address)).await
    }
}

impl Inner {
    fn whose(&self, address: &str) -> Result<Whose> {
        let Some((front, domain)) = address.rsplit_once('@') else {
            return Ok(Whose::Nobodys);
        };
        let found = self.known("domains", "name", &domain.into())?;
        let has = found.first();
        match has.filter(|it| it.fields.get("mail").is_some_and(|mail| !mail.is_null())) {
            Some(it) => self.whose_in(&it.node, front, domain),
            None => Ok(Whose::Nobodys),
        }
    }

    /// The same in a node that has the domain.
    fn whose_in(&self, node: &str, front: &str, domain: &str) -> Result<Whose> {
        // What comes after a plus is for whoever reads it, and changes nothing.
        let front = front.split('+').next().unwrap_or_default();
        for front in [front, ANY] {
            let address = Value::from(format!("{front}@{domain}"));
            let found = self.known("addresses", "address", &address)?;
            if let Some(it) = found.iter().find(|it| it.node == node) {
                let to = it.fields.get("to").and_then(Value::as_str);
                return self.takes(to.unwrap_or_default());
            }
        }
        match ALWAYS.contains(&front) {
            true => self.first_in(node),
            false => Ok(Whose::Unknown),
        }
    }

    /// Where the first address of a domain leads to.
    fn first_in(&self, node: &str) -> Result<Whose> {
        let entry = self.storage.entry(node).map_err(|e| self.wrong(e))?;
        let kind = &self.drivers.get(&entry.kind)?.kind;
        for fits in kind.provides.iter().filter(|p| p.shape == "addresses") {
            let Some(to) = fits.fields.get("to") else {
                continue;
            };
            let query = Query::of(&fits.record, 1).only(to, Is::There, ());
            let found = self.storage.records(node, &query);
            if let Some(first) = found.map_err(|e| self.wrong(e))?.it.first() {
                return self.takes(first.text(to));
            }
        }
        Ok(Whose::Unknown)
    }

    /// Whether a node can take something, by its ref.
    fn takes(&self, to: &str) -> Result<Whose> {
        let id = to.strip_prefix("node:").and_then(|id| stored::id(id).ok());
        let Some(id) = id else {
            return Ok(Whose::Unknown);
        };
        let (place, entry) = match self.place(&id) {
            Ok(found) => found,
            Err(Error::NotFound { .. }) => return Ok(Whose::Unknown),
            Err(e) => return Err(e),
        };
        let known = self.drivers.get(&entry.kind)?;
        let mut runners = known.kind.runners.iter();
        if !runners.any(|def| def.when == When::Arrives) {
            return Ok(Whose::Unknown);
        }
        Ok(match place.in_trash() {
            Some(_) => Whose::Resting,
            None => Whose::Node(entry.id),
        })
    }

    /// Brings something from one node to an address in another one, which has the
    /// domain. Nothing goes over the network.
    pub fn leave_at(&self, node: &str, arrival: &Arrival, bytes: &Arc<Vec<u8>>) -> Result<()> {
        let nobody = || Error::not_found(format!("anybody at {}", arrival.to));
        let address = arrival.to.to_lowercase();
        let (front, domain) = address.rsplit_once('@').ok_or_else(nobody)?;
        let found = self.known("domains", "name", &domain.into())?;
        if found.first().is_none_or(|it| it.node != node) {
            return Err(nobody());
        }
        match self.whose_in(node, front, domain)? {
            Whose::Node(to) => self.arrives(&to, arrival, bytes),
            Whose::Resting => Err(Error::Unavailable {
                what: format!("whoever has {}", arrival.to),
            }),
            Whose::Nobodys | Whose::Unknown => Err(nobody()),
        }
    }
}
