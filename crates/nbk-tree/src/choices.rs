//! What somebody chose for themselves, such as their colors. It goes with the
//! avatar and not with a device, and only they ever see it. It is over when somebody
//! else signs in to that avatar.
//!
//! Every name is kept by itself, with the moment it was chosen. So two devices
//! that were both away can each bring what they have, and for the same name the
//! later choice stays.

use crate::faces::speaks_for_them;
use crate::live::Bell;
use crate::people::Me;
use crate::{Inner, TOP, hold, stored};
use nbk_core::*;
use nbk_driver::Value;
use nbk_store::{By, Keep};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How storage calls them.
const CHOICE: &str = "choice";
/// The most choices somebody can have.
const MOST: usize = 500;
/// The longest name, in bytes.
const LONGEST_NAME: usize = 100;
/// The largest value, in bytes of JSON.
const LARGEST: usize = 4096;
/// How long it is remembered that a choice was taken back. A device that was away
/// for longer than this brings it back.
const REMEMBERED: Time = 90 * 24 * 60 * 60 * 1000;

/// One of them, the way storage keeps it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Chosen {
    /// Null if it was taken back.
    value: Value,
    at: Time,
}

/// What an Admin may choose for everybody. How bright it is and how strong the
/// contrast is are for each person alone.
const FOR_ALL: &[&str] = &["colors/accent", "colors/surface", DIRECT];
/// Whether devices in the same network may pass files to each other. False turns it
/// off for everybody, and nobody can turn it on for themselves then.
const DIRECT: &str = "files/direct";

/// Whether something we know by its name is what it should be, so that whoever
/// sets it hears so, and not nothing. Every other name is for whoever made it up.
fn check_known(name: &str, value: &Value) -> Result<()> {
    let wrong = |why: &str| {
        Err(Error::bad_input(
            "values",
            format!("need {name} to be {why}"),
        ))
    };
    let up_to = |value: Option<&Value>, most: f64| {
        let value = value.and_then(Value::as_f64);
        value.is_some_and(|it| (0.0..=most).contains(&it))
    };
    match (name, value) {
        (_, Value::Null) => Ok(()),
        ("colors/accent" | "colors/surface", value) => {
            let whole = value.as_object().is_some_and(|it| it.len() == 2)
                && up_to(value.get("hue"), 360.0)
                && up_to(value.get("saturation"), 100.0);
            match whole {
                true => Ok(()),
                false => wrong("a hue from 0 to 360 and a saturation from 0 to 100"),
            }
        }
        ("colors/contrast" | DIRECT, value) if !value.is_boolean() => wrong("true or false"),
        ("colors/brightness", value) if !["light", "dark"].iter().any(|it| value == it) => {
            wrong("light or dark")
        }
        (name, value) if name.starts_with("pins/") && !value.is_number() => {
            wrong("a number. Lower ones come first")
        }
        _ => Ok(()),
    }
}

fn check(name: &str, value: &Value) -> Result<()> {
    let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_./".contains(c);
    if name.is_empty() || name.len() > LONGEST_NAME || !name.chars().all(fits) {
        let why = "need names of lowercase letters, digits and -_./, of at most 100";
        return Err(Error::bad_input("values", why));
    }
    if value.to_string().len() > LARGEST {
        let why = format!("have more than {LARGEST} bytes for {name}");
        return Err(Error::bad_input("values", why));
    }
    check_known(name, value)
}

impl Inner {
    pub fn get_choices(&self, me: &Me) -> Result<Choices> {
        // They can name things outside of the folders that a small AI was given.
        if me.is_small() {
            let needs = Level::Read;
            return Err(Error::NoAccess { needs });
        }
        self.as_chosen(self.chosen(me.id())?)
    }

    /// What they see of it.
    fn as_chosen(&self, all: BTreeMap<String, Chosen>) -> Result<Choices> {
        let all = all.into_iter().filter(|(_, one)| !one.value.is_null());
        Ok(Choices {
            values: all.map(|(name, one)| (name, one.value)).collect(),
            defaults: self.top()?.bag.defaults.clone(),
        })
    }

    /// Chooses for everybody who did not. It is a setting of the top, so it is in
    /// the history there and can be undone.
    pub fn set_defaults(&self, me: &Me, by: &By, ask: op::SetDefaults) -> Result<Choices> {
        for (name, value) in &ask.values {
            if !FOR_ALL.contains(&name.as_str()) {
                let why = format!("can only be for {}", FOR_ALL.join(", "));
                return Err(Error::bad_input("values", why));
            }
            check(name, value)?;
        }
        let alone = self.alone();
        self.needs_top(&self.me(&me.caller)?)?;
        let (place, entry) = self.place(&stored::id(TOP)?)?;
        let mut bag = place.bag.clone();
        bag.defaults.extend(ask.values);
        bag.defaults.retain(|_, value| !value.is_null());
        self.set_bag(&place, by, entry.rev, &bag)?;
        drop(alone);
        self.get_choices(me)
    }

    pub fn set_choices(&self, me: &Me, ask: op::SetChoices) -> Result<Choices> {
        speaks_for_them(me)?;
        for (name, value) in &ask.values {
            check(name, value)?;
        }
        let one_at_a_time = hold(&self.choosing);
        let mut all = self.chosen(me.id())?;
        let mut keep = Vec::new();
        for (name, value) in ask.values {
            let before = all.get(&name);
            let at = match ask.ago {
                // Right now is always the latest, whatever the clock said before.
                None => before.map_or(me.now, |before| before.at.max(me.now)),
                Some(ago) => me.now.saturating_sub_unsigned(ago).max(0),
            };
            if before.is_some_and(|before| at < before.at) {
                continue;
            }
            let chosen = Chosen { value, at };
            keep.push(self.as_kept(me.id(), &name, Some(&chosen))?);
            all.insert(name, chosen);
        }
        if keep.is_empty() {
            return self.as_chosen(all);
        }
        if all.values().filter(|one| !one.value.is_null()).count() > MOST {
            return Err(Error::bad_input("values", "are too many"));
        }
        for name in forgotten(&all, me.now) {
            keep.push(self.as_kept(me.id(), &name, None)?);
            all.remove(&name);
        }
        self.storage.keep(keep).map_err(|e| self.wrong(e))?;
        drop(one_at_a_time);
        self.live.ring(Bell::Chose(me.id().clone()));
        self.as_chosen(all)
    }

    fn chosen(&self, user: &NodeId) -> Result<BTreeMap<String, Chosen>> {
        let kept = self.storage.kept_by(CHOICE, Some(user.as_str()));
        let kept = kept.map_err(|e| self.wrong(e))?.into_iter();
        let read = kept.filter_map(|kept| {
            let (_, name) = kept.key.split_once('/')?;
            Some((name.to_owned(), serde_json::from_value(kept.value).ok()?))
        });
        Ok(read.collect())
    }

    /// Somebody else signs in to an avatar now. What the one before liked is not
    /// theirs, and neither are the keys that only the passkeys of that one open.
    pub fn forget_choices(&self, user: &NodeId) -> Result<()> {
        let one_at_a_time = hold(&self.choosing);
        let all = self.chosen(user)?;
        let gone = all.keys().map(|name| self.as_kept(user, name, None));
        let gone = gone.collect::<Result<_>>()?;
        self.storage.keep(gone).map_err(|e| self.wrong(e))?;
        drop(one_at_a_time);
        self.live.ring(Bell::Chose(user.clone()));
        Ok(())
    }

    fn as_kept(&self, user: &NodeId, name: &str, chosen: Option<&Chosen>) -> Result<Keep> {
        let wrong = |e| Error::broken(format!("a choice cannot be written: {e}"));
        Ok(Keep {
            kind: CHOICE.into(),
            key: format!("{user}/{name}"),
            owner: Some(user.to_string()),
            value: chosen
                .map(serde_json::to_value)
                .transpose()
                .map_err(wrong)?,
        })
    }
}

/// Those that were taken back so long ago that nobody has to know any more, and
/// the oldest if there are very many.
fn forgotten(all: &BTreeMap<String, Chosen>, now: Time) -> Vec<String> {
    let gone = all.iter().filter(|(_, one)| one.value.is_null());
    let mut gone: Vec<_> = gone.map(|(name, one)| (one.at, name)).collect();
    gone.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let too_many = |i: usize, at: Time| i >= MOST || now - at > REMEMBERED;
    let gone = gone.into_iter().enumerate();
    let gone = gone.filter(|(i, (at, _))| too_many(*i, *at));
    gone.map(|(_, (_, name))| name.clone()).collect()
}
