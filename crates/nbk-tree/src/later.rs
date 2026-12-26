//! How whoever asked for something is found again, for what goes on without them:
//! a job, something that is sent later, a node that acts for them.
//!
//! What they may do is never kept, only who it was. Being on an avatar is not
//! enough for that. A person can leave one for another, and somebody else can sign
//! in to it after them. So what is kept is the way in, and what goes on without them
//! is over when that is taken off the avatar.
//!
//! An AI or a script is found by its connection. A person has many browsers, which
//! come and go, so for them it is the ID of what they sign in with.

use crate::errands::NODE;
use crate::people::Me;
use crate::{Inner, ids};
use nbk_core::{Error, NodeId, Result, Time, UserState};

/// What this starts with, in the place of a connection. No connection does.
const PERSON: char = '~';
/// Between the parts, if somebody acted as somebody else.
const THEN: char = '/';

/// Whether this is in the place of a connection, and not one that people can be told
/// the name of.
pub(crate) fn is_no_connection(through: &str) -> bool {
    through.starts_with([PERSON, NODE])
}

/// Whoever signs in to an avatar: `~k29x`. `~` is that nobody does. When Dana does it
/// as Sam, both count: `~k29x/n7f3/~m83q`.
struct Person<'a> {
    way: &'a str,
    /// Who it really was, and how that one came in.
    really: Option<(NodeId, &'a str)>,
}

impl<'a> Person<'a> {
    fn parse(kept: &'a str) -> Option<Self> {
        let mut parts = kept.strip_prefix(PERSON)?.splitn(3, THEN);
        let way = parts.next()?;
        let really = match (parts.next(), parts.next()) {
            (None, _) => None,
            (Some(id), Some(theirs)) => Some((id.parse().ok()?, theirs)),
            (Some(_), None) => return None,
        };
        Some(Self { way, really })
    }

    fn text(&self) -> String {
        let Self { way, really } = self;
        let really = really.iter();
        let really = really.map(|(id, theirs)| format!("{THEN}{id}{THEN}{theirs}"));
        format!("{PERSON}{way}{}", really.collect::<String>())
    }
}

/// A few letters that say nothing else.
fn mark(found_by: &str) -> String {
    ids::hash(found_by)[..16].to_owned()
}

impl crate::people::Person {
    /// How whoever signs in to it now is found.
    fn found_by(&self) -> String {
        let person = Person {
            way: &self.account.way_in.id,
            really: None,
        };
        person.text()
    }
}

impl Me {
    /// What to keep to find them again with [`Inner::myself`]. Nothing for somebody
    /// who only has a link, who asks for nothing that goes on.
    pub fn found_by(&self) -> Option<String> {
        if self.is_link() {
            return None;
        }
        self.way().or_else(|| self.by(None).through)
    }

    /// The same for a driver, which keeps it where others can read it. If somebody acts
    /// as somebody else, it is whom they act as.
    pub fn mark(&self) -> String {
        if self.is_link() {
            return String::new();
        }
        match self.by(None).through {
            Some(through) => mark(&through),
            None => mark(&self.person.found_by()),
        }
    }

    /// The same, if it is more than people are told about who it was.
    pub fn way(&self) -> Option<String> {
        if self.is_errand() {
            return self.caller.connection.clone();
        }
        if self.is_link() || self.is_named() {
            return None;
        }
        let person = Person {
            way: &self.person.account.way_in.id,
            really: match (&self.really, &self.acting) {
                (Some(id), Some(theirs)) => Some((id.clone(), theirs)),
                _ => None,
            },
        };
        Some(person.text())
    }
}

impl Inner {
    /// Whether somebody still comes in the way that left this [`mark`](Me::mark).
    pub fn still_in(&self, user: &str, left: &str) -> bool {
        let Ok(person) = self.person(user) else {
            return false;
        };
        let on = person.account.connections.iter();
        let mut on = on.filter(|one| mark(&one.id) == left);
        let is_person = mark(&person.found_by()) == left;
        // A connection has more that can end it, so it is looked up like at every call.
        is_person && person.account.state == UserState::On
            || on.any(|one| self.myself(&person.id, Some(&one.id)).is_ok())
    }

    /// The same for what is only known by its time, such as a change in the history.
    /// Whoever comes to an avatar later did not do it.
    pub fn as_then(&self, user: &NodeId, found_by: Option<&str>, at: Time) -> Result<Me> {
        let me = self.myself(user, found_by)?;
        match found_by.is_none() && at < me.person.account.came {
            true => Err(Error::SignedOut),
            false => Ok(me),
        }
    }

    /// Whoever that was, if they are still who signs in there.
    /// [`Error::SignedOut`] for everybody else. `None` if this is a connection.
    pub(crate) fn as_before(&self, user: &NodeId, kept: &str) -> Option<Result<Me>> {
        let person = kept
            .starts_with(PERSON)
            .then(|| Person::parse(kept).ok_or(Error::SignedOut));
        Some(person?.and_then(|person| self.still_signs_in(user, &person)))
    }

    fn still_signs_in(&self, user: &NodeId, kept: &Person<'_>) -> Result<Me> {
        let mut me = self.myself(user, None)?;
        let now = &me.person.account.way_in;
        if now.id != kept.way || (now.id.is_empty() && now.opens()) {
            return Err(Error::SignedOut);
        }
        if let Some((id, theirs)) = &kept.really {
            let really = self.myself(id, Some(theirs))?;
            // Being Sam for a while is only for whoever runs the organization.
            self.needs_top(&really).map_err(|e| match e {
                Error::NoAccess { .. } => Error::SignedOut,
                e => e,
            })?;
            me.really = Some(id.clone());
            me.acting = Some((*theirs).to_owned());
        }
        // So that they are found the same way when somebody looks once more.
        me.caller.connection = Some(kept.text());
        Ok(me)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_says_the_same_when_it_is_read() {
        for kept in [
            "~",
            "~k29x",
            "~k29x/n7f3/~m83q",
            "~/n7f3/c0a1",
            "~k29x/n7f3/~",
        ] {
            assert_eq!(Person::parse(kept).unwrap().text(), kept);
        }
        for wrong in ["k29x", "~k29x/n7f3", "=n7f3|0", ""] {
            assert!(Person::parse(wrong).is_none(), "{wrong}");
        }
    }
}
