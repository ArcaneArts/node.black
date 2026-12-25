//! The people whose names come up in a table: by ID in the rows, and by name in
//! what somebody types or sees.

use nbk_driver::{Cx, Result};
use std::collections::{BTreeMap, BTreeSet};

/// Everybody who came up so far.
#[derive(Debug, Clone, Default)]
pub(crate) struct People {
    names: BTreeMap<String, String>,
    ids: BTreeMap<String, String>,
    /// Names that belong to nobody, so that a thousand rows with the same one
    /// ask once.
    nobody: BTreeSet<String>,
}

impl People {
    pub(crate) fn add(&mut self, id: &str, name: &str) {
        self.names.insert(id.into(), name.into());
        self.ids.insert(name.to_lowercase(), id.into());
    }
    /// Whoever is asking can also say "me".
    pub(crate) fn me(&mut self, id: &str, name: &str) {
        self.add(id, name);
        self.ids.insert("me".into(), id.into());
    }

    /// What people call somebody. Their ID if that is not known.
    pub(crate) fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.names.get(id).map_or(id, |name| name.as_str())
    }

    /// Somebody's ID, by that or by their name.
    pub(crate) fn find(&self, typed: &str) -> Option<String> {
        let typed = typed.trim().trim_start_matches('@');
        if self.names.contains_key(typed) {
            return Some(typed.to_owned());
        }
        self.ids.get(&typed.to_lowercase()).cloned()
    }

    /// Finds out who these are, by ID or by name.
    pub(crate) async fn meet(&mut self, cx: &Cx, typed: &[String]) -> Result<()> {
        for typed in typed {
            let typed = typed.trim().trim_start_matches('@');
            if typed.is_empty() || self.nobody.contains(typed) || self.find(typed).is_some() {
                continue;
            }
            if let Some(person) = cx.person(typed).await? {
                self.add(&person.id, &person.name);
                continue;
            }
            let found = cx.people(typed).await?;
            let low = typed.to_lowercase();
            let exact = |p: &&nbk_driver::Person| {
                p.name.to_lowercase() == low || p.email.to_lowercase() == low
            };
            // "Dana" is enough if there is only one.
            let one = found.iter().find(exact).or(match &found[..] {
                [one] => Some(one),
                _ => None,
            });
            match one {
                Some(person) => {
                    self.add(&person.id, &person.name);
                    self.ids.insert(low, person.id.clone());
                }
                None => {
                    self.nobody.insert(typed.to_owned());
                }
            }
        }
        Ok(())
    }
}
