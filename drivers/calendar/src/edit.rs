//! Changing this one, this and later, or all of them.
//!
//! Everything here turns one [`Series`] into another. What has to be saved is
//! the difference between the two, so an edit cannot forget a field.

use crate::days;
use crate::rule::{Ends, Rule};
use crate::series::{Key, Occurrence, Own, Series, is_empty};
use crate::timing::Timing;
use jiff::civil::DateTime;
use nbk_driver::{Error, Fields, Result};

/// How much of a series somebody means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    One,
    Later,
    All,
}

/// What somebody wants to be different.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Wish {
    /// New values. Null clears one.
    pub fields: Fields,
    pub timing: Option<Timing>,
    /// `Some(None)` stops it from repeating.
    pub rule: Option<Option<Rule>>,
}

/// How far to look for where a changed occurrence went.
const NEAR: i64 = 6 * days::DAY;

impl Series {
    /// The occurrence somebody means, which has to be there still.
    pub fn target(&self, key: Option<Key>) -> Result<Occurrence> {
        let found = match key {
            Some(key) if self.repeats() => self.find(key),
            _ => self.first(),
        };
        let what = || {
            let title = self
                .parts
                .first()
                .and_then(|p| p.fields.get("title")?.as_str());
            title.unwrap_or("this event").to_owned()
        };
        let one = found.ok_or_else(|| Error::not_found(format!("that time of {}", what())))?;
        if self.is_gone(&one) {
            return Err(Error::Conflict { what: what() });
        }
        Ok(one)
    }

    pub fn edit(&mut self, which: Which, one: &Occurrence, wish: &Wish) -> Result<()> {
        if !self.repeats() {
            return self.edit_from(0, one, wish);
        }
        match which {
            Which::One => self.edit_one(one, wish),
            Which::Later => {
                let first = self.split(one);
                self.edit_from(first, one, wish)
            }
            Which::All => self.edit_from(0, one, wish),
        }
    }

    fn edit_one(&mut self, one: &Occurrence, wish: &Wish) -> Result<()> {
        if wish.rule.is_some() {
            let why = "one of them cannot repeat by itself. Choose this and later, or all";
            return Err(Error::bad_input("which", why));
        }
        let Some(key) = one.changed.or(one.key) else {
            return Ok(());
        };
        let series = &self.parts[one.part].fields;
        let own = self.own.entry(key).or_default();
        for (field, value) in &wish.fields {
            own.set(field, value, series.get(field));
        }
        if let Some(timing) = &wish.timing {
            own.timing = (*timing != one.planned).then(|| timing.clone());
        }
        if own.is_nothing() {
            self.own.remove(&key);
        }
        Ok(())
    }

    /// Changes every part from one on. `one` is the occurrence somebody was
    /// looking at, which ends up exactly as they asked.
    fn edit_from(&mut self, first: usize, one: &Occurrence, wish: &Wish) -> Result<()> {
        let stops = wish.rule == Some(None) && self.repeats();
        if stops {
            self.stop(first, one);
        }
        let placed = self.placed(first);
        if let Some(own) = one.changed.and_then(|key| self.own.get_mut(&key)) {
            for field in wish.fields.keys() {
                own.fields.remove(field);
                own.blank.retain(|f| f != field);
            }
            if wish.timing.is_some() {
                own.timing = None;
            }
        }
        self.own.retain(|_, own| !own.is_nothing());
        for part in &mut self.parts[first..] {
            for (field, value) in &wish.fields {
                if is_empty(value) {
                    part.fields.remove(field);
                } else {
                    part.fields.insert(field.clone(), value.clone());
                }
            }
            if wish.rule.is_some() {
                part.rule = None;
                part.also.clear();
            }
        }
        let mut moved = 0;
        if let Some(after) = &wish.timing {
            let before = if stops {
                self.parts[first].timing.clone()
            } else {
                one.planned.clone()
            };
            moved = days::seconds(after.start()) - days::seconds(before.start());
            for part in &mut self.parts[first..] {
                part.follow(&before, after)?;
            }
        }
        if let Some(Some(rule)) = &wish.rule {
            self.follow_rule(first, rule);
        }
        self.settle(placed, moved, wish.rule.is_some());
        Ok(())
    }

    /// Leaves only this one of a series, with whatever it had of its own.
    fn stop(&mut self, first: usize, one: &Occurrence) {
        let fields = self.fields(one);
        let part = &mut self.parts[first];
        (part.rule, part.fields, part.timing) = (None, fields, one.timing.clone());
        part.also.clear();
        let since = part.since;
        self.parts.truncate(first + 1);
        self.own
            .retain(|key, _| since.is_some_and(|since| *key < since));
    }

    /// Gives every part from one on a new rule. A count goes over all of them.
    fn follow_rule(&mut self, first: usize, rule: &Rule) {
        let mut left = match rule.ends {
            Ends::After(count) => Some(count),
            _ => None,
        };
        let mut i = first;
        while i < self.parts.len() {
            let mut own = rule.clone();
            if let Some(left) = left {
                own.ends = Ends::After(left);
            }
            self.parts[i].rule = Some(own);
            self.parts[i].snap();
            let ends_before = |part: &crate::series::Part| {
                let start = part.timing.start();
                match rule.ends {
                    Ends::Until(until) => {
                        until.on_clock(part.timing.zone().rules(&crate::zones::Zone::utc())) < start
                    }
                    _ => false,
                }
            };
            if i > first && (left == Some(0) || ends_before(&self.parts[i])) {
                self.parts.truncate(i);
                break;
            }
            self.cut(i);
            if let Some(left) = &mut left {
                *left = left.saturating_sub(self.count(i, *left));
            }
            i += 1;
        }
    }

    /// Where every changed occurrence is now, from one part on.
    fn placed(&self, first: usize) -> Vec<(Key, DateTime)> {
        let from = self.parts.get(first).and_then(|p| p.since);
        let mine = self
            .own
            .keys()
            .filter(|key| from.is_none_or(|from| **key >= from));
        let at = |key: &Key| Some((*key, self.find(*key)?.planned.start()));
        mine.filter_map(at).collect()
    }

    /// Takes changed occurrences along after the series moved. One that has no
    /// place in a new rule goes, since the rule was changed for all of them.
    fn settle(&mut self, placed: Vec<(Key, DateTime)>, moved: i64, new_rule: bool) {
        for (key, was) in placed {
            let still = self.part_of(key).is_some_and(|part| self.is_at(part, key));
            if still || !self.own.contains_key(&key) {
                continue;
            }
            let to = days::seconds(was) + moved;
            let found = (!new_rule).then(|| self.nearest(key, to)).flatten();
            let own = self.own.remove(&key);
            match (found, own) {
                (Some(near), Some(own)) => {
                    self.own.insert(near, own);
                }
                // Somebody gave it a time by hand, so it stays where it is.
                (None, Some(own)) if !new_rule && own.timing.is_some() => {
                    self.own.insert(key, own);
                }
                _ => {}
            }
        }
    }

    /// The occurrence closest to a time that nobody changed yet.
    fn nearest(&self, key: Key, to: i64) -> Option<Key> {
        let part = self.part_of(key)?;
        let clock = |seconds| days::clock(seconds);
        let all = self.planned(part, clock(to - NEAR)?, clock(to + NEAR)?);
        let free = all
            .into_iter()
            .filter(|(key, _)| !self.own.contains_key(key));
        free.min_by_key(|(_, at)| (days::seconds(*at) - to).abs())
            .map(|(key, _)| key)
    }

    /// Takes one, later ones or all of them out. Without any part left, nothing
    /// is.
    pub fn remove(&mut self, which: Which, one: &Occurrence) {
        match which {
            Which::One if self.repeats() => {
                if let Some(key) = one.changed.or(one.key) {
                    let gone = Own {
                        gone: true,
                        ..Own::default()
                    };
                    self.own.insert(key, gone);
                }
            }
            Which::Later if self.repeats() => {
                let first = self.split(one);
                let from = self.parts[first].since;
                self.parts.truncate(first);
                self.own
                    .retain(|key, _| from.is_some_and(|from| *key < from));
            }
            _ => {
                self.parts.clear();
                self.own.clear();
            }
        }
    }
}
