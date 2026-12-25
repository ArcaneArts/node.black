//! What the page of an account and every list of people need: a face, who can
//! connect AIs to an avatar, and where somebody opened things.

use crate::find::Found;
use crate::people::{Me, Person, Rights};
use crate::{Inner, hold, stored};
use jiff::tz::TimeZone;
use nbk_core::*;
use nbk_driver::{Blob, Change, Outcome, Record, Undo};
use nbk_store::{Base, By, Save};
use std::collections::BTreeMap;
use std::io::Read;

/// The record in an account that its picture is kept with.
pub(crate) const PICTURE: &str = "_picture";
/// The largest picture of a person, in bytes.
const LARGEST: u64 = 5 * 1024 * 1024;
/// The most lines of the access log that are added up at once.
const MOST_LINES: usize = 200_000;

/// What a picture is, by how it starts. Only what every browser shows, and
/// nothing that can have a program in it.
fn ending(start: &[u8]) -> Option<&'static str> {
    match start {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        _ => None,
    }
}

impl Inner {
    /// Somebody, the way everybody here sees them.
    pub fn user(&self, person: &Person) -> User {
        let mut user = person.user();
        let now = (self.clock)();
        if user.avatar {
            user.connects = self.admins_of(now, &person.id);
        }
        if user.state == UserState::On {
            user.status = self.status_of(&person.id, now);
            user.quiet = self.is_quiet(person, now);
        }
        user
    }

    /// Gives an account a picture, or takes it away.
    pub fn set_picture(&self, me: &Me, person: &Person, by: &By, picture: &str) -> Result<()> {
        let quiet = By {
            request: None,
            ..by.clone()
        };
        let mut new = None;
        if !picture.is_empty() {
            let held = self.uploads.find(me.id(), picture)?;
            let blob = held.blob().clone();
            if blob.bytes > LARGEST || self.picture_ending(&blob.id)?.is_none() {
                let why = "must be a PNG, JPEG, WebP or GIF of at most 5 MB";
                return Err(Error::bad_input("picture", why));
            }
            // An account keeps it like any node keeps what its records mention.
            let _along = self.along();
            let (_, entry) = self.place(&person.id)?;
            let known = self.drivers.get(&entry.kind)?;
            let record = Record::new(PICTURE, "now").with("blob", blob.id.clone());
            let saved = self.storage.save(Save {
                node: person.id.to_string(),
                kind: known.stored.clone(),
                by: quiet.clone(),
                base: Base::Touched(Rev::MAX),
                runner: None,
                woken: None,
                outcome: Outcome {
                    changes: vec![Change::Put(record)],
                    ..Outcome::default()
                },
                blobs: vec![held],
                tell: vec![],
                only_for: None,
                undo: Undo::Never,
                needs: None,
            });
            saved.map_err(|e| self.wrong(e))?;
            self.tell();
            new = Some(blob.id);
        }
        self.change_account(&person.id, &quiet, |account| {
            account.picture = new;
            Ok(())
        })?;
        Ok(())
    }

    fn picture_ending(&self, blob: &str) -> Result<Option<&'static str>> {
        let mut start = Vec::new();
        let from = self.storage.read_blob_from(blob, 0);
        let read = from
            .map_err(|e| self.wrong(e))?
            .take(16)
            .read_to_end(&mut start);
        read.map_err(|e| Error::broken(format!("reading stopped: {e}")))?;
        Ok(ending(&start))
    }

    /// The name of a picture as a file.
    pub fn picture_name(&self, at: &Found, blob: &Blob) -> Result<String> {
        let ending = self.picture_ending(&blob.id)?.unwrap_or("bin");
        Ok(format!("{}.{ending}", at.entry.name))
    }

    /// In which folders somebody opened things, and how often. Each folder counts
    /// with everything in it.
    pub fn opened_in(&self, me: &Me, ask: &op::OpenedIn) -> Result<Vec<OpenedIn>> {
        let person = self.account_of(me, ask.user.as_deref(), Rights::Look)?;
        // Whoever only manages users sees no more of it than what they can open
        // themselves.
        let mut query = nbk_store::Ask {
            user: Some(person.id.to_string()),
            through: ask.through.clone(),
            since: ask.since,
            limit: 1000,
            ..Default::default()
        };
        self.storage.tidy().map_err(|e| self.wrong(e))?;
        let mut nodes: BTreeMap<String, (u64, Time)> = BTreeMap::new();
        let mut lines = 0;
        while lines < MOST_LINES {
            let page = self.storage.openings(&query);
            let page = page.map_err(|e| self.wrong(e))?;
            let Some(last) = page.last() else { break };
            query.before = Some((last.first, last.number));
            lines += page.len();
            for opening in page {
                let known = nodes.entry(opening.node).or_default();
                known.0 += u64::try_from(opening.times).unwrap_or_default();
                known.1 = known.1.max(opening.last);
            }
        }
        let mut folders: BTreeMap<NodeId, OpenedIn> = BTreeMap::new();
        for (node, (times, last)) in nodes {
            let place = match self.place(&stored::id(&node)?) {
                Ok((place, _)) => place,
                Err(Error::NotFound { .. }) => continue,
                Err(e) => return Err(e),
            };
            if place.in_trash().is_some() {
                continue;
            }
            // As far up as whoever asks can see, and nothing about the rest.
            let seen = place.up().take_while(|up| me.level(up).is_some());
            for up in seen {
                let counts = folders.entry(up.id.clone()).or_insert_with(|| OpenedIn {
                    folder: up.crumb(),
                    times: 0,
                    last,
                });
                counts.times += times;
                counts.last = counts.last.max(last);
            }
        }
        let mut out: Vec<_> = folders.into_values().collect();
        out.sort_by_key(|one| std::cmp::Reverse(one.times));
        Ok(out)
    }
}

/// What somebody says about themselves, and when they want to have quiet.
const STATUS: &str = "status";

/// An AI that may only look, or only use some folders, does not speak for whoever
/// it belongs to.
pub(crate) fn speaks_for_them(me: &Me) -> Result<()> {
    let limits = me.connection.as_ref().map(|one| &one.limits);
    if limits.is_some_and(|limits| limits.level < Level::Write || limits.only.is_some()) {
        let needs = Level::Write;
        return Err(Error::NoAccess { needs });
    }
    Ok(())
}

/// Everybody's status. Not kept with the account, because every earlier one would
/// stay in its history.
pub(crate) type Statuses = std::sync::Mutex<BTreeMap<NodeId, UserStatus>>;

impl Inner {
    /// Reads every status. Once, when the program starts.
    pub fn read_statuses(&self) -> Result<()> {
        let kept = self.storage.kept_by(STATUS, None);
        let mut all = hold(&self.statuses);
        for kept in kept.map_err(|e| self.wrong(e))? {
            if let (Ok(user), Ok(status)) = (kept.key.parse(), serde_json::from_value(kept.value)) {
                all.insert(user, status);
            }
        }
        Ok(())
    }

    fn status_of(&self, user: &NodeId, now: Time) -> Option<UserStatus> {
        let status = hold(&self.statuses).get(user).cloned();
        // It ends by itself. Nothing has to run for that.
        status.filter(|status| status.until.is_none_or(|end| now < end))
    }

    pub fn set_status(&self, me: &Me, ask: op::SetStatus) -> Result<User> {
        speaks_for_them(me)?;
        let text = ask.text.trim().to_owned();
        let emoji = ask.emoji.trim().to_owned();
        if text.chars().count() > 100 || text.contains(char::is_control) {
            return Err(Error::bad_input(
                "text",
                "must fit on a line of 100 letters",
            ));
        }
        if emoji.len() > 64 || emoji.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Err(Error::bad_input("emoji", "must be one emoji"));
        }
        if ask.until.is_some_and(|until| until <= me.now) {
            return Err(Error::bad_input("until", "is over already"));
        }
        let until = ask.until;
        let status = UserStatus { text, emoji, until };
        let status = (!status.text.is_empty() || !status.emoji.is_empty()).then_some(status);
        let wrong = |e| Error::broken(format!("a status cannot be written: {e}"));
        let value = status.as_ref().map(serde_json::to_value);
        let value = value.transpose().map_err(wrong)?;
        self.keep(STATUS, me.id().to_string(), None, value)?;
        match status {
            Some(status) => hold(&self.statuses).insert(me.id().clone(), status),
            None => hold(&self.statuses).remove(me.id()),
        };
        self.live.people_changed();
        Ok(self.user(&me.person))
    }
}

/// Whether quiet hours are on at a moment, by the clock where somebody lives.
fn are_on(hours: &[QuietHours], zone: &TimeZone, at: Time) -> bool {
    let Ok(at) = jiff::Timestamp::from_millisecond(at) else {
        return false;
    };
    let here = zone.to_datetime(at);
    let minute =
        u16::from(here.hour().unsigned_abs()) * 60 + u16::from(here.minute().unsigned_abs());
    let today = here.weekday().to_monday_zero_offset().unsigned_abs();
    let on = |hours: &QuietHours, day: u8| hours.days.iter().any(|one| *one as u8 == day);
    hours.iter().any(|one| {
        if one.from < one.to {
            return on(one, today) && (one.from..one.to).contains(&minute);
        }
        // They end the next morning, and belong to the evening before.
        let yesterday = (today + 6) % 7;
        (on(one, today) && minute >= one.from) || (on(one, yesterday) && minute < one.to)
    })
}

/// Quiet hours.
impl Inner {
    /// Whether somebody wants to have quiet at a moment.
    pub fn is_quiet(&self, person: &Person, at: Time) -> bool {
        let Ok(choices) = self.choices(&person.id) else {
            return false;
        };
        let zone = TimeZone::get(&person.zone()).unwrap_or(TimeZone::UTC);
        choices.until.is_some_and(|until| at < until) || are_on(&choices.hours, &zone, at)
    }

    pub fn set_quiet(&self, me: &Me, ask: op::SetQuiet) -> Result<NoticeSettings> {
        speaks_for_them(me)?;
        for hours in ask.hours.iter().flatten() {
            let day = 24 * 60;
            if hours.from >= day || hours.to >= day {
                let why = "from and to are minutes after midnight, up to 1439";
                return Err(Error::bad_input("hours", why));
            }
            if hours.days.is_empty() {
                return Err(Error::bad_input("hours", "say on which days"));
            }
        }
        if ask.hours.as_ref().is_some_and(|hours| hours.len() > 50) {
            return Err(Error::bad_input("hours", "are too many"));
        }
        let settings = self.choose(me, |choices| {
            choices.hours = ask.hours.unwrap_or_default();
            choices.until = ask.until.filter(|until| me.now < *until);
        })?;
        self.live.people_changed();
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2027-03-26 is a Friday. In Berlin the clocks go forward on the 28th.
    #[test]
    fn quiet_hours_go_by_the_clock_where_somebody_lives() {
        let evenings = QuietHours {
            days: vec![Day::Friday, Day::Saturday],
            from: 22 * 60,
            to: 7 * 60,
        };
        let sunday = QuietHours {
            days: vec![Day::Sunday],
            from: 0,
            to: 0,
        };
        let on = |zone: &str, at: &str| {
            let zone = TimeZone::get(zone).unwrap();
            let at: jiff::civil::DateTime = at.parse().unwrap();
            let at = at.to_zoned_datetime(zone.clone()).unwrap().timestamp();
            let all = [evenings.clone(), sunday.clone()];
            are_on(&all, &zone, at.as_millisecond())
        };
        for zone in ["Europe/Berlin", "America/New_York", "Asia/Kathmandu"] {
            for (at, quiet) in [
                ("2027-03-26T21:59", false),
                ("2027-03-26T22:00", true),
                // The night still belongs to Friday.
                ("2027-03-27T06:59", true),
                ("2027-03-27T07:00", false),
                ("2027-03-27T23:00", true),
                ("2027-03-28T12:00", true),
                ("2027-03-28T23:59", true),
                ("2027-03-29T00:00", false),
                ("2027-03-29T23:00", false),
            ] {
                assert_eq!(on(zone, at), quiet, "{at} in {zone}");
            }
        }
    }

    #[test]
    fn a_picture_is_known_by_how_it_starts() {
        assert_eq!(ending(b"\x89PNG\r\n\x1a\n"), Some("png"));
        assert_eq!(ending(b"\xff\xd8\xff\xe0"), Some("jpg"));
        assert_eq!(ending(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(ending(b"GIF89a"), Some("gif"));
        for other in [&b"<svg xmlns"[..], b"", b"RIFF\0\0\0\0WAVE", b"<html>"] {
            assert_eq!(ending(other), None);
        }
    }
}
