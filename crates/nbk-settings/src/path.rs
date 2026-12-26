//! The address of a value: `/server/ports/0`, as in a JSON Pointer. A `/` in a
//! name is `~1`, and a `~` is `~0`. Where one name is there several times, as in
//! XML, `dependency[2]` is the second.

use crate::{File, Key, Refused, Value};
use std::collections::HashMap;

/// Numbers the ones that have a name in common.
pub fn count(values: &mut [Value]) {
    let mut seen: HashMap<(usize, &str), (usize, usize)> = HashMap::new();
    let mut nths = Vec::new();
    for (at, one) in values.iter().enumerate() {
        let Key::Name(name) = &one.key else { continue };
        let (first, many) = seen.entry((one.parent, name)).or_insert((at, 0));
        *many += 1;
        if *many == 2 {
            nths.push((*first, 1));
        }
        if *many > 1 {
            nths.push((at, *many));
        }
    }
    for (at, nth) in nths {
        values[at].nth = nth;
    }
}

fn part(key: &Key, nth: usize) -> String {
    match key {
        Key::At(place) => place.to_string(),
        Key::Name(name) => {
            let name = name.replace('~', "~0").replace('/', "~1");
            match nth {
                0 => name,
                nth => format!("{name}[{nth}]"),
            }
        }
    }
}

impl File<'_> {
    /// The address of a value. The file itself has an empty one.
    pub fn path(&self, value: usize) -> String {
        let mut parts = Vec::new();
        let mut at = value;
        while at != 0 {
            let one = &self.values[at];
            parts.push(part(&one.key, one.nth));
            at = one.parent;
        }
        parts.iter().rev().flat_map(|part| ["/", part]).collect()
    }

    /// The value at an address.
    pub fn find(&self, path: &str) -> Result<usize, Refused> {
        let path = path.strip_suffix('/').unwrap_or(path);
        let mut at = 0;
        for wanted in path.split('/').skip(usize::from(path.starts_with('/'))) {
            if path.is_empty() {
                break;
            }
            at = self.step(at, wanted)?;
        }
        Ok(at)
    }

    fn step(&self, at: usize, wanted: &str) -> Result<usize, Refused> {
        // A name can end in `[2]` by itself.
        let (name, nth) = match wanted
            .strip_suffix(']')
            .and_then(|rest| rest.rsplit_once('['))
        {
            Some((name, nth)) => (Some(name), nth.parse::<usize>().ok()),
            None => (None, None),
        };
        let mut same = Vec::new();
        let mut counted = None;
        for one in self.inside(at) {
            let it = &self.values[one];
            let called = part(&it.key, 0);
            if called == wanted {
                same.push(one);
            }
            if nth == Some(it.nth.max(1)) && name == Some(&called) {
                counted = Some(one);
            }
        }
        match (same.as_slice(), counted) {
            ([one], _) => Ok(*one),
            ([], Some(one)) => Ok(one),
            ([], _) => Err(Refused::NotThere(self.missing(at, wanted))),
            _ => {
                let lines: Vec<_> = same.iter().map(|one| self.line(*one).to_string()).collect();
                let lines = lines.join(" and ");
                Err(Refused::NotThere(format!(
                    "There is more than one {wanted}, on lines {lines}. Say which, as in {wanted}[1]."
                )))
            }
        }
    }

    /// Names and never values, for whoever got one wrong.
    fn missing(&self, at: usize, wanted: &str) -> String {
        let here = match self.path(at) {
            path if path.is_empty() => "the file".to_owned(),
            path => path,
        };
        let name = |one: usize| part(&self.values[one].key, self.values[one].nth);
        let all: Vec<String> = self.inside(at).take(21).map(name).collect();
        match all.len() {
            0 => format!("There is no {wanted} in {here}, and nothing else."),
            21 => format!(
                "There is no {wanted} in {here}. It has {}, and more.",
                all[..20].join(", ")
            ),
            _ => format!("There is no {wanted} in {here}. It has {}.", all.join(", ")),
        }
    }
}
