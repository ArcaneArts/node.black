//! What the server says in its log. Something that goes wrong again and again is
//! one line, and not so many that nobody finds the first one.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// For how long nobody hears the same thing again.
const QUIET: Duration = Duration::from_secs(10 * 60);
/// More different things than this are not remembered.
const MANY: usize = 1000;

#[derive(Default)]
pub struct Said(Mutex<HashMap<String, (Instant, u64)>>);

impl Said {
    /// Writes a line, unless the same one was just there.
    pub fn say(&self, text: &str) {
        if let Some(line) = self.line(text, Instant::now()) {
            eprintln!("nbk: {line}");
        }
    }

    /// The line to write at this moment, if any.
    fn line(&self, text: &str, now: Instant) -> Option<String> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if all.len() >= MANY {
            all.clear();
        }
        let known = all.get_mut(text);
        let Some((last, times)) = known else {
            all.insert(text.to_owned(), (now, 0));
            return Some(text.to_owned());
        };
        if now.duration_since(*last) < QUIET {
            *times += 1;
            return None;
        }
        let since = std::mem::replace(times, 0);
        *last = now;
        Some(match since {
            0 => text.to_owned(),
            1 => format!("{text} (once more since this was last said)"),
            _ => format!("{text} ({since} times more since this was last said)"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_thing_is_said_once_in_a_while() {
        let said = Said::default();
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        assert_eq!(said.line("one", at(0)).as_deref(), Some("one"));
        for second in 1..600 {
            assert_eq!(said.line("one", at(second)), None);
        }
        assert_eq!(said.line("two", at(5)).as_deref(), Some("two"));
        let again = "one (599 times more since this was last said)";
        assert_eq!(said.line("one", at(600)).as_deref(), Some(again));
        assert_eq!(said.line("one", at(601)), None);
        let once = "one (once more since this was last said)";
        assert_eq!(said.line("one", at(1300)).as_deref(), Some(once));
        assert_eq!(said.line("one", at(2000)).as_deref(), Some("one"));
        for n in 0..3 * MANY {
            assert!(said.line(&format!("{n}"), at(0)).is_some());
        }
        assert!(said.0.lock().unwrap().len() <= MANY);
    }
}
