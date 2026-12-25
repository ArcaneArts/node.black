//! What each person opens, so that they find it sooner the next time.
//!
//! It counts how often, and half of that is gone after three weeks. It also knows
//! when somebody was last at each, for the places they were at lately. It is only
//! ever read for the person it is about.

use crate::db::Result;
use crate::feed::rest;
use crate::hold;
use crate::map::Num;
use crate::source::Opened;
use nbk_core::{NodeId, Time, UserId};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

/// After this long, something counts half.
const HALF: f64 = 21.0 * 24.0 * 3600.0 * 1000.0;
/// How many things are remembered for each person.
const MOST: usize = 500;

/// What is not in the file yet.
#[derive(Default)]
pub(crate) struct Used(Mutex<Vec<Opened>>);

/// How much one person uses things, at one moment, and when each was last.
#[derive(Debug, Default)]
pub(crate) struct Uses {
    all: HashMap<(Num, String), Use>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Use {
    score: f64,
    last: Time,
    /// When they were there themselves, or 0.
    been: Time,
}

impl Use {
    /// How late it was. Where somebody was themselves comes before everything that
    /// was only read, however late that was.
    fn lateness(self) -> (Time, Time) {
        (self.been, self.last)
    }
}

/// Finds the number under which something is in the index, for one user.
type Finds<'a> = &'a dyn Fn(&Connection, &NodeId, &str, &UserId) -> Result<Option<Num>>;

fn faded(score: f64, last: Time, now: Time) -> f64 {
    score * 0.5_f64.powf((now - last).max(0) as f64 / HALF)
}

/// Everything one opening counts for: the thing, and a little for the node that
/// it is in.
fn counts(it: &Opened) -> Vec<(String, f64)> {
    let times = f64::from(it.times);
    match &it.part {
        None => vec![(String::new(), times)],
        Some(part) => vec![(rest(&it.node, part), times), (String::new(), times * 0.3)],
    }
}

impl Used {
    pub fn was_opened(&self, all: impl IntoIterator<Item = Opened>) {
        hold(&self.0).extend(all);
    }

    pub fn take(&self) -> Vec<Opened> {
        // They stay until they are written, because somebody may be looking.
        hold(&self.0).clone()
    }

    /// They are in the file now.
    pub fn written(&self, count: usize) {
        hold(&self.0).drain(..count);
    }

    pub fn forget(&self) {
        hold(&self.0).clear();
    }

    pub fn write(&self, conn: &Connection, all: &[Opened], find: Finds<'_>) -> Result<()> {
        let mut users = BTreeSet::new();
        for it in all {
            for (part, count) in counts(it) {
                let Some(num) = find(conn, &it.node, &part, &it.user)? else {
                    continue;
                };
                let user = it.user.as_str();
                let mut ask = conn.prepare_cached(
                    "SELECT score, last, been FROM used
                     WHERE user = ?1 AND num = ?2 AND part = ?3",
                )?;
                let old: Option<(f64, Time, Time)> = ask
                    .query_row((user, num, &part), |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                    })
                    .optional()?;
                let (score, last, been) = old.unwrap_or((0.0, it.at, 0));
                let now = last.max(it.at);
                let score = faded(score, last, now) + faded(count, it.at, now);
                let been = if it.been { been.max(it.at) } else { been };
                let mut put = conn.prepare_cached(
                    "INSERT OR REPLACE INTO used VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )?;
                put.execute((user, num, &part, score, now, been))?;
                users.insert(user);
            }
        }
        for user in users {
            clear_up(conn, user)?;
        }
        Ok(())
    }

    /// What one person used, as of now.
    pub fn of(&self, conn: &Connection, user: &UserId, now: Time, find: Finds<'_>) -> Result<Uses> {
        let mut ask =
            conn.prepare_cached("SELECT num, part, score, last, been FROM used WHERE user = ?1")?;
        let mut rows = ask.query([user.as_str()])?;
        let mut out = Uses::default();
        while let Some(row) = rows.next()? {
            let last = row.get(3)?;
            let it = Use {
                score: faded(row.get(2)?, last, now),
                last,
                been: row.get(4)?,
            };
            out.all.insert((row.get(0)?, row.get(1)?), it);
        }
        let new: Vec<Opened> = {
            let all = hold(&self.0);
            all.iter().filter(|it| it.user == *user).cloned().collect()
        };
        for it in new {
            for (part, count) in counts(&it) {
                if let Some(num) = find(conn, &it.node, &part, user)? {
                    let one = out.all.entry((num, part)).or_default();
                    one.score += faded(count, it.at, now);
                    one.last = it.at.max(one.last);
                    if it.been {
                        one.been = it.at.max(one.been);
                    }
                }
            }
        }
        Ok(out)
    }
}

/// Keeps what counts most.
fn clear_up(conn: &Connection, user: &str) -> Result<()> {
    let mut ask = conn.prepare_cached("SELECT num, part, score, last FROM used WHERE user = ?1")?;
    let rows = ask.query_map([user], |row| {
        let (score, last): (f64, Time) = (row.get(2)?, row.get(3)?);
        // Fades for all of them alike, so the time does not matter.
        Ok((score.log2() + last as f64 / HALF, row.get(0)?, row.get(1)?))
    })?;
    let mut all: Vec<(f64, Num, String)> = rows.collect::<rusqlite::Result<_>>()?;
    if all.len() > MOST + MOST / 4 {
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut remove =
            conn.prepare_cached("DELETE FROM used WHERE user = ?1 AND num = ?2 AND part = ?3")?;
        for (_, num, part) in &all[MOST..] {
            remove.execute((user, num, part))?;
        }
    }
    Ok(())
}

impl Uses {
    /// How much something counts: 0 if it was never opened, 1 after once.
    pub fn score(&self, num: Num, part: &str) -> f64 {
        // Looking it up without making a new text is not worth the trouble.
        self.all
            .get(&(num, part.to_owned()))
            .map_or(0.0, |it| it.score)
    }

    /// The higher, the later somebody was at a node. `None` if they never opened it,
    /// or anything in it.
    pub fn lateness(&self, num: Num) -> Option<f64> {
        let (been, last) = self.all.get(&(num, String::new()))?.lateness();
        // Later than any time there is.
        const THERE: f64 = 1e14;
        Some(if been > 0 {
            THERE + been as f64
        } else {
            last as f64
        })
    }

    /// The nodes, those first where somebody was last.
    pub fn lately(&self, count: usize) -> Vec<Num> {
        let all = self.all.iter().filter(|((_, part), _)| part.is_empty());
        let mut all: Vec<_> = all.map(|((num, _), it)| (it.lateness(), *num)).collect();
        all.sort_by(|a, b| b.cmp(a));
        all.truncate(count);
        all.into_iter().map(|(_, num)| num).collect()
    }

    /// Everything, most used first.
    pub fn most(&self, count: usize) -> Vec<(Num, &str)> {
        let mut all: Vec<_> = self.all.iter().collect();
        all.sort_by(|a, b| b.1.score.total_cmp(&a.1.score).then_with(|| a.0.cmp(b.0)));
        all.truncate(count);
        all.into_iter()
            .map(|((num, part), _)| (*num, part.as_str()))
            .collect()
    }
}
