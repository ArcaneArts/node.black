//! What a terminal printed lately, for whoever comes back to it.
//!
//! Only the end of it is kept. What falls out at the beginning is read once more on
//! its way, because it can have switched something on that still counts, such as the
//! second screen of an editor or a hidden cursor.

use std::collections::{BTreeMap, VecDeque};

/// How much is kept, in bytes.
const KEPT: usize = 2 << 20;
/// The longest sequence that is looked at. A longer one is no real one.
const LONGEST: usize = 256;
/// The switches that are remembered. Others are for a moment, or nobody's business.
const SWITCHES: [u16; 17] = [
    1, 6, 7, 9, 12, 25, 45, 47, 66, 1000, 1002, 1003, 1004, 1006, 1047, 1049, 2004,
];

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

/// Where in a sequence something is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum At {
    /// In none. This is text.
    #[default]
    Text,
    /// After the first sign.
    Began,
    /// After signs that say which kind of short one it is.
    Short,
    /// In one that has numbers.
    Numbers,
    /// In one that holds a text of its own, such as a title.
    Long,
    /// The same, and what came last could be its end.
    LongEnds,
}

/// A sequence that is complete.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Sequence<'a> {
    /// `ESC` and one more, such as `c`, which starts all over.
    Short(u8),
    /// What was in it, and the sign at its end.
    Numbers(&'a [u8], u8),
    /// The sign that began it, and what was in it.
    Long(u8, &'a [u8]),
}

/// Reads what a program prints, and finds the sequences in it.
#[derive(Debug, Clone, Default)]
pub(super) struct Reader {
    at: At,
    kind: u8,
    held: Vec<u8>,
}

impl Reader {
    /// Whether this is text, and not the middle of something.
    fn is_text(&self) -> bool {
        self.at == At::Text
    }

    fn keep(&mut self, byte: u8) {
        if self.held.len() < LONGEST {
            self.held.push(byte);
        }
    }

    /// Reads one more, and says if that completes a sequence.
    pub(super) fn read(&mut self, byte: u8) -> Option<Sequence<'_>> {
        match (self.at, byte) {
            // These two end whatever it was.
            (_, 0x18 | 0x1a) => self.at = At::Text,
            (At::Long, ESC) => self.at = At::LongEnds,
            (At::Long, BEL) | (At::LongEnds, b'\\') => {
                self.at = At::Text;
                return Some(Sequence::Long(self.kind, &self.held));
            }
            (At::Long, byte) => self.keep(byte),
            (_, ESC) => self.at = At::Began,
            (At::Text, _) => {}
            // It was no end, so it began something new.
            (At::Began | At::LongEnds, byte) => {
                self.held.clear();
                self.kind = byte;
                match byte {
                    b'[' => self.at = At::Numbers,
                    b']' | b'P' | b'X' | b'^' | b'_' => self.at = At::Long,
                    0x20..=0x2f => self.at = At::Short,
                    byte => {
                        self.at = At::Text;
                        return Some(Sequence::Short(byte));
                    }
                }
            }
            (At::Short, 0x20..=0x2f) => {}
            (At::Short, _) => self.at = At::Text,
            (At::Numbers, 0x40..=0x7e) => {
                self.at = At::Text;
                return Some(Sequence::Numbers(&self.held, byte));
            }
            (At::Numbers, byte) => self.keep(byte),
        }
        None
    }
}

/// What was switched on or off.
#[derive(Debug, Clone, Default)]
struct Switches(BTreeMap<u16, bool>);

impl Switches {
    fn hear(&mut self, sequence: &Sequence<'_>) {
        match sequence {
            Sequence::Short(b'c') => self.0.clear(),
            Sequence::Numbers([b'?', numbers @ ..], end @ (b'h' | b'l')) => {
                for number in numbers.split(|sign| *sign == b';') {
                    let number = std::str::from_utf8(number).ok();
                    let number = number.and_then(|number| number.parse().ok());
                    if let Some(number) = number.filter(|it| SWITCHES.contains(it)) {
                        self.0.insert(number, *end == b'h');
                    }
                }
            }
            _ => {}
        }
    }

    /// What to print to have them the same.
    fn write(&self) -> String {
        let one = |(number, on): (&u16, &bool)| {
            let end = if *on { 'h' } else { 'l' };
            format!("\x1b[?{number}{end}")
        };
        self.0.iter().map(one).collect()
    }
}

/// The end of what was printed.
#[derive(Debug, Default)]
pub(super) struct Past {
    kept: VecDeque<u8>,
    /// The place of the first byte that is kept.
    start: u64,
    /// The reader and the switches as they were there.
    reader: Reader,
    switches: Switches,
}

impl Past {
    /// Where it ends, which is where the next byte goes.
    pub(super) fn end(&self) -> u64 {
        self.start + self.kept.len() as u64
    }

    /// Whether what comes at a place is still here.
    pub(super) fn has(&self, at: u64) -> bool {
        (self.start..=self.end()).contains(&at)
    }

    pub(super) fn push(&mut self, bytes: &[u8]) {
        self.kept.extend(bytes);
        let over = self.kept.len().saturating_sub(KEPT);
        for byte in self.kept.drain(..over) {
            if let Some(sequence) = self.reader.read(byte) {
                self.switches.hear(&sequence);
            }
        }
        self.start += over as u64;
    }

    /// What was printed from a place on, but not more than so much.
    pub(super) fn read(&self, at: u64, most: usize) -> Vec<u8> {
        let skip = at.saturating_sub(self.start) as usize;
        self.kept.iter().skip(skip).take(most).copied().collect()
    }

    /// Where somebody who has nothing begins, and what they print before that. Never
    /// in the middle of a sequence or of a letter.
    pub(super) fn begin(&self) -> (u64, String) {
        let (mut reader, mut switches) = (self.reader.clone(), self.switches.clone());
        let mut at = self.start;
        for byte in &self.kept {
            // The rest of a letter that began earlier.
            let rest = self.start > 0 && (0x80..0xc0).contains(byte);
            if reader.is_text() && !rest {
                break;
            }
            if let Some(sequence) = reader.read(*byte) {
                switches.hear(&sequence);
            }
            at += 1;
        }
        (at, switches.write())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &[u8]) -> Vec<String> {
        let mut reader = Reader::default();
        let mut out = Vec::new();
        for byte in text {
            if let Some(found) = reader.read(*byte) {
                out.push(match found {
                    Sequence::Short(sign) => format!("short {}", sign as char),
                    Sequence::Numbers(held, end) => {
                        format!("{} {}", String::from_utf8_lossy(held), end as char)
                    }
                    Sequence::Long(kind, held) => {
                        format!("{} {}", kind as char, String::from_utf8_lossy(held))
                    }
                });
            }
        }
        out
    }

    #[test]
    fn sequences_are_found_in_text() {
        let text = b"a\x1b[?25lb\x1b]0;a title\x07c\x1b]2;x\x1b\\d\x1bc\x1b(0\x1b[1;31mred";
        let want = ["?25 l", "] 0;a title", "] 2;x", "short c", "1;31 m"];
        assert_eq!(all(text), want);
        // One that never ends takes no memory, and one that is broken off is gone.
        assert_eq!(
            all(&[b"\x1b]0;".as_slice(), &[b'x'; 5000]].concat()),
            [""; 0]
        );
        assert_eq!(all(b"\x1b[12\x18m\x1b[3\x1b[4m"), ["4 m"]);
    }

    #[test]
    fn the_end_is_kept_with_what_still_counts() {
        let mut past = Past::default();
        past.push(b"\x1b[?1049h\x1b[?25l\x1b[?2026hold");
        assert_eq!(past.begin(), (0, String::new()));
        past.push(&vec![b'.'; KEPT]);
        assert_eq!(past.end(), KEPT as u64 + 25);
        assert!(!past.has(3) && past.has(past.end()) && !past.has(past.end() + 1));
        // The switch for one moment is not on it.
        assert_eq!(past.begin(), (25, "\x1b[?25l\x1b[?1049h".into()));
        assert_eq!(past.read(past.end() - 2, 10), b"..");
        // Starting all over switches everything off.
        past.push(b"\x1bc");
        past.push(&vec![b'.'; KEPT]);
        assert_eq!(past.begin().1, "");
    }

    #[test]
    fn nobody_begins_in_the_middle_of_something() {
        // How much is left of the switch and the letter, and where the text begins.
        for (left, want) in [(3, 8), (1, 10)] {
            let mut past = Past::default();
            let mut text = "\x1b[?1000hä".as_bytes().to_vec();
            text.extend(vec![b'.'; KEPT - left]);
            past.push(&text);
            assert_eq!(past.start, 10 - left as u64);
            assert_eq!(past.begin(), (want, "\x1b[?1000h".into()));
        }
    }
}
