//! From what a caller names to the node they mean.

use crate::Inner;
use crate::drivers::Work;
use crate::people::Me;
use crate::place::Place;
use nbk_core::{Error, Level, NodeId, Part, Ref, Result, Target, TreePath};
use nbk_store::Entry;
use std::sync::Arc;

/// What an operation is about.
pub(crate) struct Found {
    pub place: Arc<Place>,
    pub entry: Entry,
    /// What in it.
    pub part: Option<Part>,
    /// What the caller may do with it.
    pub level: Option<Level>,
}

impl Found {
    pub fn at(&self) -> Ref {
        Ref {
            node: self.place.id.clone(),
            part: self.part.clone(),
        }
    }

    /// The path of something its driver lists, or an empty one for the node.
    pub fn path(&self) -> Result<&str> {
        match &self.part {
            None => Ok(""),
            Some(Part::Path(path)) => Ok(path),
            Some(Part::Record { .. }) => {
                let why = "this is a record, and this needs a node or a path in one";
                Err(Error::bad_input("ref", why))
            }
        }
    }

    /// An error if this is in the trash, or in a folder that is.
    pub fn in_use(&self, me: &Me) -> Result<()> {
        match self.place.in_trash() {
            None => Ok(()),
            Some(thrown) => {
                let why = format!("{} is in the trash", me.calls(thrown));
                Err(Error::refused(why))
            }
        }
    }

    /// For what only works on a node as a whole.
    pub fn whole(&self) -> Result<()> {
        match self.part {
            None => Ok(()),
            Some(_) => Err(Error::bad_input(
                "ref",
                "this needs a node, not a part of one",
            )),
        }
    }
}

/// How many links may lead to each other. Two that lead to one another never
/// end.
const LINKS: usize = 8;

impl Inner {
    /// Finds what a caller names. If they cannot open it, `level` is `None`, and
    /// it is up to whoever asked not to tell them more. Something in the trash is
    /// not there for whoever cannot put it back.
    pub fn find(&self, me: &Me, target: &Target, follow: bool) -> Result<Found> {
        let mut found = match target {
            Target::Ref(at) => self.by_ref(me, at)?,
            // On its own, because this is asked before anything a driver does.
            Target::Path(path) => self.walk(me, path, &Work::new())?,
        };
        if follow {
            found = self.follow(me, found)?;
        }
        if found.level.is_some() && !me.sees(&found.place) {
            return Err(Error::not_found(target.to_string()));
        }
        Ok(found)
    }

    /// The same for something they have to be able to open.
    pub fn find_open(&self, me: &Me, target: &Target, follow: bool) -> Result<Found> {
        let found = self.find(me, target, follow)?;
        match found.level {
            Some(_) => Ok(found),
            None => {
                let needs = Level::Read;
                Err(Error::NoAccess { needs })
            }
        }
    }

    /// Every link on the way to where something leads, itself included.
    pub fn links_from(&self, me: &Me, target: &Target) -> Result<Vec<NodeId>> {
        let mut out = Vec::new();
        let mut found = self.find_open(me, target, false)?;
        while let Some(link) = found.place.link.clone().filter(|_| out.len() < LINKS) {
            out.push(found.place.id.clone());
            found = self.by_ref(me, &link)?;
        }
        Ok(out)
    }

    fn by_ref(&self, me: &Me, at: &Ref) -> Result<Found> {
        let (place, entry) = self.place(&at.node)?;
        Ok(Found {
            level: me.level(&place),
            place,
            entry,
            part: at.part.clone(),
        })
    }

    /// Goes where a link leads, if this is one. What it leads to decides who can
    /// open it.
    fn follow(&self, me: &Me, mut found: Found) -> Result<Found> {
        for _ in 0..LINKS {
            let Some(link) = &found.place.link else {
                return Ok(found);
            };
            let given = me.links.as_ref();
            let given = given.map(|links| links.contains(&found.place.id));
            // One that is not there for them leads nowhere, such as one that somebody
            // threw out. A node that acts for somebody may not see one it was given.
            let there =
                me.sees(&found.place) || given == Some(true) && found.place.in_trash().is_none();
            if !there {
                return Ok(found);
            }
            if given == Some(false) {
                // Somebody put it there who may have less where it leads.
                let why = "this is a link, and a node that acts for somebody follows only \
                           those it was given";
                return Err(Error::refused(why));
            }
            let further = found.part.take();
            found = self.by_ref(me, link)?;
            found.part = found.part.or(further);
        }
        Err(Error::refused("these links lead to each other"))
    }

    fn walk(&self, me: &Me, path: &TreePath, work: &Work) -> Result<Found> {
        // For somebody who only has a link, what it leads to is the top. They have
        // no use for a real path, and it would tell what is above.
        let top = match me.link() {
            Some(to) => to.clone(),
            None => self.top()?.id.clone(),
        };
        let mut at = self.by_ref(me, &top.into())?;
        let mut names = path.names().iter();
        while let Some(name) = names.next() {
            at = self.follow(me, at)?;
            if !at.place.holds_nodes {
                let rest = names.as_slice().iter();
                let rest: Vec<_> = std::iter::once(name).chain(rest).cloned().collect();
                if at.part.is_some() {
                    return Err(Error::not_found(path.to_string()));
                }
                at.part = Some(Part::Path(rest.join("/")));
                return Ok(at);
            }
            let child = match self.child(&at.place.id, name)? {
                Some(child) => Some(child),
                None => self.look_up(me, &at, name, work)?,
            };
            let child = match child {
                None => None,
                Some(entry) => {
                    let place = self.place_of(&entry)?;
                    let level = me.level(&place);
                    // Somebody with a link does not hear that something is closed. They
                    // could guess its name.
                    let told = level.is_some() || !me.is_link();
                    told.then_some(Found {
                        place,
                        entry,
                        part: None,
                        level,
                    })
                }
            };
            at = match child {
                Some(found) => found,
                // In a folder they cannot open, they are told the same whether or
                // not there is something.
                None if at.level.is_none() => {
                    let needs = Level::Read;
                    return Err(Error::NoAccess { needs });
                }
                None => return Err(Error::not_found(path.to_string())),
            };
        }
        Ok(at)
    }
}
