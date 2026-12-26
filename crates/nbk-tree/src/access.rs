//! Changing who can open what, and showing it.

use crate::Inner;
use crate::find::Found;
use crate::people::Me;
use crate::place::Place;
use nbk_core::*;
use nbk_store::{By, To};
use std::collections::BTreeSet;

impl Inner {
    pub fn share(&self, me: &Me, by: &By, at: &Found, ask: op::Share) -> Result<Access> {
        at.whole()?;
        let person = self.person(&ask.user)?;
        if ask.only_here && !at.place.holds_nodes {
            let why = "only a folder can be shared without what is in it";
            return Err(Error::bad_input("only_here", why));
        }
        if ask.until.is_some_and(|until| until <= me.now) {
            return Err(Error::bad_input("until", "is over already"));
        }
        let share = Share {
            level: ask.level,
            only_here: ask.only_here,
            until: ask.until,
        };
        self.set_share(me, by, at, &person.id, Some(share))
    }

    pub fn unshare(&self, me: &Me, by: &By, at: &Found, ask: &op::Unshare) -> Result<Access> {
        at.whole()?;
        let person = self.person(&ask.user)?;
        self.set_share(me, by, at, &person.id, None)
    }

    fn set_share(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        user: &NodeId,
        share: Option<Share>,
    ) -> Result<Access> {
        let _alone = self.alone();
        let (me, at) = &self.again(me, &at.place.id, Level::Admin)?;
        at.in_use(me)?;
        let (place, entry) = (&at.place, &at.entry);
        let stays = share.is_some_and(is_steady_admin);
        if !stays {
            self.keeps_an_admin(place, |other| other != user)?;
        }
        let to = To::Share {
            user: user.to_string(),
            share: share.map(crate::stored::share),
        };
        let before = place.reach(user).here.level(me.now);
        let tell = self.shared_notice(me, user, entry, share, before)?;
        let told: Vec<_> = tell.iter().map(|tell| tell.user.clone()).collect();
        self.edit_told(place, by, entry.rev, to, tell)?;
        self.live.told(told);
        // Whatever they had asked for, this is the answer.
        self.answered(&place.id, user)?;
        self.access_now(me, &place.id)
    }

    pub fn refuse(&self, me: &Me, at: &Found, user: &str) -> Result<Access> {
        at.whole()?;
        self.answered(&at.place.id, &self.person(user)?.id)?;
        self.access_now(me, &at.place.id)
    }

    /// An error if nobody would be Admin of something any more. Below the top
    /// there is always an Admin above, except in the folder of an avatar.
    pub fn keeps_an_admin(&self, place: &Place, stays: impl Fn(&NodeId) -> bool) -> Result<()> {
        let is_avatar = place.bag.user.as_ref().is_some_and(|a| a.avatar);
        if place.above.is_some() && !is_avatar {
            return Ok(());
        }
        let everybody = self.everybody();
        let is_admin = |(user, share): (&NodeId, &Share)| {
            let person = everybody.all.get(user);
            // An avatar cannot let anybody in again, and neither can somebody
            // who was turned off, never came or has no way to sign in.
            let can = person.is_some_and(|p| !p.account.avatar && p.can_sign_in());
            can && is_steady_admin(*share)
        };
        let now = |(user, _): &(&NodeId, &Share)| stays(user);
        // If there is none now, it cannot get worse.
        if place.shares.iter().any(is_admin) && !place.shares.iter().filter(now).any(is_admin) {
            let why = format!("{} needs at least one Admin", place.name);
            return Err(Error::refused(why));
        }
        Ok(())
    }

    pub fn limit(&self, me: &Me, by: &By, at: &Found, on: bool) -> Result<Access> {
        at.whole()?;
        let _alone = self.alone();
        let (me, at) = &self.again(me, &at.place.id, Level::Admin)?;
        at.in_use(me)?;
        let place = &at.place;
        if place.above.is_none() || place.bag.user.is_some() {
            let why = format!("{} has its own list of people already", place.name);
            return Err(Error::refused(why));
        }
        if place.limited != on {
            self.edit(place, by, at.entry.rev, To::Limited(on))?;
        }
        self.access_now(me, &place.id)
    }

    pub fn access_now(&self, me: &Me, id: &NodeId) -> Result<Access> {
        let (place, entry) = self.place(id)?;
        let level = me.level(&place);
        let at = Found {
            place,
            entry,
            part: None,
            level,
        };
        self.get_access(me, &at)
    }

    pub fn get_access(&self, me: &Me, at: &Found) -> Result<Access> {
        at.whole()?;
        let place = &at.place;
        let mut named: BTreeSet<&NodeId> = place.up().flat_map(|p| p.shares.keys()).collect();
        named.extend(place.owner());
        let (mut users, mut kept_out) = (Vec::new(), Vec::new());
        for user in named {
            let Some(has) = self.has(me, place, user) else {
                continue;
            };
            match has {
                Ok(has) => users.push(has),
                Err(has) => kept_out.push(has),
            }
        }
        users.sort_by_key(|has: &Has| std::cmp::Reverse(has.level));
        Ok(Access {
            r#ref: place.id.clone().into(),
            rev: at.entry.rev,
            users,
            limited: place.limited,
            kept_out,
            asked: match at.level {
                Some(Level::Admin) => self.asked(&place.id)?,
                _ => vec![],
            },
            links: match at.level {
                Some(Level::Admin) => self.links(me, place),
                _ => vec![],
            },
        })
    }

    /// What somebody has at a node and why. An error is somebody who would have
    /// it if the node was not limited.
    fn has(&self, me: &Me, place: &Place, user: &NodeId) -> Option<std::result::Result<Has, Has>> {
        let everybody = self.everybody();
        let person = everybody.all.get(user)?;
        let level = place.reach(user).here.level(me.now);
        let here = place.shares.get(user).copied();
        let above = self.best_above(me, place, user, level.is_none());
        let connects = person.account.avatar.then(|| self.admins_of(me.now, user));
        let has = |level: Level, above| Has {
            user: person.name(),
            level,
            owner: place.owner() == Some(user),
            here: here.filter(|share| share.until.is_none_or(|end| me.now < end)),
            above,
            connects: connects.unwrap_or_default(),
        };
        match (level, above) {
            (Some(level), above) => {
                // A limited node lets only Admins in from above.
                let gets_in = |a: &Above| !place.limited || a.share.level == Level::Admin;
                Some(Ok(has(level, above.filter(gets_in))))
            }
            (None, Some(above)) if place.limited => Some(Err(has(above.share.level, Some(above)))),
            (None, _) => None,
        }
    }

    /// The best share somebody has from the folders above, before this node
    /// limits it. With `own`, what they have in their own folder counts as one.
    fn best_above(&self, me: &Me, place: &Place, user: &NodeId, own: bool) -> Option<Above> {
        if place.bag.user.is_some() {
            return None;
        }
        let above = place.above.as_deref()?;
        let mut best: Option<(Share, &Place)> = None;
        let mut admins_only = false;
        for (steps, up) in above.up().enumerate() {
            let account = up.bag.user.as_ref().filter(|_| own && up.id == *user);
            let theirs = account.map(|account| Share {
                level: if account.avatar {
                    Level::Write
                } else {
                    Level::Admin
                },
                only_here: false,
                until: None,
            });
            if let Some(share) = theirs.or(up.shares.get(user).copied()) {
                let near = steps == 0 && !place.holds_nodes;
                let counts = (!share.only_here || near)
                    && share.until.is_none_or(|end| me.now < end)
                    && (!admins_only || share.level == Level::Admin);
                if counts && best.as_ref().is_none_or(|(b, _)| share.level > b.level) {
                    best = Some((share, up));
                }
            }
            if up.bag.user.is_some() {
                break;
            }
            admins_only |= up.limited;
        }
        let (share, from) = best?;
        Some(Above {
            share,
            from: me.level(from).map(|_| from.crumb()),
        })
    }

    /// Who can connect AIs to an avatar.
    pub fn admins_of(&self, now: Time, avatar: &NodeId) -> Vec<UserName> {
        let Ok((place, _)) = self.place(avatar) else {
            return vec![];
        };
        let everybody = self.everybody();
        let admins = place
            .shares
            .keys()
            .filter(|user| place.reach(user).here.level(now) == Some(Level::Admin));
        let people = admins.filter_map(|user| everybody.all.get(user));
        people
            .filter(|p| !p.account.avatar)
            .map(|p| p.name())
            .collect()
    }
}

/// Admin, with everything in it, and for good.
pub(crate) fn is_steady_admin(share: Share) -> bool {
    share.level == Level::Admin && !share.only_here && share.until.is_none()
}
