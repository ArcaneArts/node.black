//! From text to the words it is found by.
//!
//! `Müller's HarborMaster_v2` becomes `muller s harbor master v2`, and also
//! `mueller`, `mullers` and `harbormaster`, so that it is found whichever way
//! somebody types it. What is written without spaces, such as Japanese or Thai,
//! becomes overlapping pairs of characters: `東京都` is `東京 京都 都`.
//!
//! Text and questions go through the same code, which is what makes them meet.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::{IsNormalized, is_nfc_quick};

/// Longer ones are cut off here. No word is that long, but keys and hashes are.
const LONGEST: usize = 40;

/// One word, and where it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Word {
    /// Where it is in the folded text.
    folded: (u32, u32),
    /// Its first byte in the text it came from.
    pub from: u32,
    /// The byte after its last.
    pub to: u32,
    /// Words with the same number were written without a space between them.
    pub unit: u32,
    /// Two characters, or the last one, of something written without spaces.
    pub wide: bool,
}

/// The words of a text.
#[derive(Debug, Clone, Default)]
pub(crate) struct Words {
    folded: String,
    all: Vec<Word>,
    /// Other ways to write some of them, by their place.
    others: Vec<(u32, String)>,
}

/// The way every text is kept: with accents and letters in one piece.
pub(crate) fn tidy(text: &str) -> String {
    match is_nfc_quick(text.chars()) {
        IsNormalized::Yes => text.to_owned(),
        _ => text.nfc().collect(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Letter,
    Digit,
    Wide,
    /// Belongs to the letter before it.
    Mark,
    /// Can hold two halves of a word together.
    Joins,
    Other,
}

fn class(c: char) -> Class {
    match c {
        'a'..='z' | 'A'..='Z' => Class::Letter,
        '0'..='9' => Class::Digit,
        '-' | '_' | '.' | '\'' | '\u{2019}' | '\u{2010}' | '\u{2011}' => Class::Joins,
        _ if c.is_ascii() => Class::Other,
        _ if is_mark(c) => Class::Mark,
        _ if is_wide(c) => Class::Wide,
        _ if c.is_numeric() => Class::Digit,
        _ if c.is_alphanumeric() => Class::Letter,
        _ => Class::Other,
    }
}

/// Accents, vowel signs that are often left out, and what nobody sees.
fn is_mark(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036f}' | '\u{0591}'..='\u{05c7}' | '\u{0610}'..='\u{061a}'
        | '\u{064b}'..='\u{065f}' | '\u{0670}' | '\u{00ad}' | '\u{200b}'..='\u{200d}'
        | '\u{2060}' | '\u{feff}' | '\u{fe00}'..='\u{fe0f}')
}

/// Letters of languages that put no spaces between words.
fn is_wide(c: char) -> bool {
    matches!(c,
        '\u{0e00}'..='\u{0eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}'
        | '\u{3005}'..='\u{3007}' | '\u{3040}'..='\u{30fa}' | '\u{30fc}'..='\u{30ff}'
        | '\u{31f0}'..='\u{31ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}' | '\u{ff66}'..='\u{ff9f}' | '\u{20000}'..='\u{3ffff}')
}

/// Adds a character the way it is looked up: small, without its accents.
fn fold(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
        return;
    }
    let whole = match c {
        'ß' | 'ẞ' => "ss",
        'æ' | 'Æ' => "ae",
        'œ' | 'Œ' => "oe",
        'ø' | 'Ø' => "o",
        'đ' | 'Đ' | 'ð' | 'Ð' => "d",
        'ł' | 'Ł' => "l",
        'ı' | 'İ' => "i",
        'þ' | 'Þ' => "th",
        _ => "",
    };
    if !whole.is_empty() {
        return out.push_str(whole);
    }
    let bare = std::iter::once(c).nfkd().filter(|c| !is_mark(*c)).nfc();
    for c in bare.flat_map(char::to_lowercase) {
        // The only letter with two small forms.
        let c = if c == 'ς' { 'σ' } else { c };
        // What a sign such as ½ falls apart into can have more than letters.
        if c.is_alphanumeric() || is_wide(c) {
            out.push(c);
        }
    }
}

/// The word that is being read.
struct Open {
    folded: usize,
    from: usize,
    to: usize,
    chars: usize,
    last: Class,
    upper: bool,
    /// How it is written where nobody has the letters for it, as `mueller`.
    other: Option<String>,
}

impl Words {
    pub fn of(text: &str) -> Self {
        let mut out = Self::default();
        out.folded.reserve(text.len() + text.len() / 8);
        out.read(text);
        out
    }

    fn read(&mut self, text: &str) {
        let mut open: Option<Open> = None;
        // The last character of something without spaces, folded, and its place.
        let mut wide: Option<(String, usize, usize)> = None;
        let mut unit = 0;
        let mut joined = false;
        let mut chars = text.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            let (kind, end) = (class(c), at + c.len_utf8());
            if kind == Class::Mark {
                if let Some(open) = &mut open {
                    open.to = end;
                }
                continue;
            }
            if kind != Class::Wide {
                self.end_wide(&mut wide, unit);
            }
            match kind {
                Class::Letter | Class::Digit => {
                    let upper = c.is_uppercase();
                    let next = chars.peek().map(|(_, c)| *c);
                    if open
                        .as_ref()
                        .is_some_and(|o| o.ends_before(kind, upper, next))
                    {
                        self.close(&mut open, unit);
                        joined = true;
                    }
                    let new = open.is_none();
                    let o = open.get_or_insert(Open {
                        folded: self.folded.len(),
                        from: at,
                        to: end,
                        chars: 0,
                        last: kind,
                        upper,
                        other: None,
                    });
                    if new && !std::mem::take(&mut joined) {
                        unit += 1;
                    }
                    let already = self.folded.len();
                    if o.chars < LONGEST {
                        fold(c, &mut self.folded);
                    }
                    o.write_out(c, &self.folded[o.folded..already], &self.folded[already..]);
                    (o.to, o.last, o.upper) = (end, kind, upper);
                    o.chars += 1;
                }
                Class::Wide => {
                    self.close(&mut open, unit);
                    joined = false;
                    let mut one = String::new();
                    fold(c, &mut one);
                    if one.is_empty() {
                        one.push(c);
                    }
                    match &mut wide {
                        None => unit += 1,
                        Some((before, from, _)) => {
                            let start = self.folded.len();
                            self.folded.push_str(before);
                            self.folded.push_str(&one);
                            self.push(start, *from, end, unit, true);
                        }
                    }
                    wide = Some((one, at, end));
                }
                Class::Joins => {
                    joined = open.is_some();
                    self.close(&mut open, unit);
                }
                Class::Other | Class::Mark => {
                    joined = false;
                    self.close(&mut open, unit);
                }
            }
        }
        self.close(&mut open, unit);
        self.end_wide(&mut wide, unit);
    }

    fn push(&mut self, folded: usize, from: usize, to: usize, unit: u32, wide: bool) {
        let folded = (folded as u32, self.folded.len() as u32);
        let (from, to) = (from as u32, to as u32);
        self.all.push(Word {
            folded,
            from,
            to,
            unit,
            wide,
        });
    }

    fn close(&mut self, open: &mut Option<Open>, unit: u32) {
        let Some(open) = open.take() else { return };
        if self.folded.len() > open.folded {
            let place = self.all.len() as u32;
            self.others.extend(open.other.map(|other| (place, other)));
            self.push(open.folded, open.from, open.to, unit, false);
        }
    }

    fn end_wide(&mut self, wide: &mut Option<(String, usize, usize)>, unit: u32) {
        if let Some((last, from, to)) = wide.take() {
            let start = self.folded.len();
            self.folded.push_str(&last);
            self.push(start, from, to, unit, true);
        }
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn place(&self, at: usize) -> Word {
        self.all[at]
    }

    /// One word, folded.
    pub fn get(&self, at: usize) -> &str {
        let (from, to) = self.all[at].folded;
        &self.folded[from as usize..to as usize]
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        (0..self.len()).map(|at| self.get(at))
    }

    /// Another way to write the word at a place.
    pub fn other(&self, at: usize) -> Option<&str> {
        let found = self.others.binary_search_by_key(&(at as u32), |(p, _)| *p);
        found.ok().map(|found| self.others[found].1.as_str())
    }

    /// The places of the words that were written together, one after another.
    pub fn units(&self) -> impl Iterator<Item = std::ops::Range<usize>> {
        let mut at = 0;
        std::iter::from_fn(move || {
            let first = self.all.get(at)?;
            let rest = self.all[at..].iter();
            let end = at + rest.take_while(|w| w.unit == first.unit).count();
            Some(std::mem::replace(&mut at, end)..end)
        })
    }

    /// Some words in one piece.
    pub fn joined(&self, places: std::ops::Range<usize>) -> String {
        let mut out: String = places.map(|at| self.get(at)).collect();
        if let Some((cut, _)) = out.char_indices().nth(LONGEST) {
            out.truncate(cut);
        }
        out
    }

    /// Other ways to write some of the words.
    pub fn others(&self) -> impl Iterator<Item = &str> {
        self.others.iter().map(|(_, other)| other.as_str())
    }

    /// What was written together, in one piece, each with how many letters its
    /// first part has.
    pub fn joins(&self) -> Vec<(String, usize)> {
        let mut out = Vec::new();
        let digits = |at: usize| self.get(at).bytes().all(|b| b.is_ascii_digit());
        // `IMG_004711` is looked for as `img 004711`. Nobody leaves out what is
        // before a long number.
        let number = |at: usize| digits(at) && self.get(at).len() > 2;
        let mut join = |places: std::ops::Range<usize>| {
            let first = self.get(places.start).chars().count();
            out.push((self.joined(places), first));
        };
        for unit in self.units() {
            if unit.len() < 2 || self.all[unit.start].wide || unit.clone().all(digits) {
                continue;
            }
            for at in unit.start..unit.end - 1 {
                let beside = self.all[at].to == self.all[at + 1].from;
                if beside || !(number(at) || number(at + 1)) {
                    join(at..at + 2);
                }
            }
            if unit.len() > 2 && !unit.clone().any(number) {
                join(unit);
            }
        }
        out
    }

    /// Everything else the text is found by.
    #[cfg(test)]
    pub fn more(&self) -> Vec<String> {
        let others = self.others().map(str::to_owned);
        others
            .chain(self.joins().into_iter().map(|(join, _)| join))
            .collect()
    }
}

impl Open {
    /// Whether a new word starts here, though there is no space: `HarborMaster`,
    /// `HTMLPage`, `scan2024`.
    fn ends_before(&self, kind: Class, upper: bool, next: Option<char>) -> bool {
        if kind != self.last {
            return self.chars >= 2 && next.is_some_and(|c| class(c) == kind);
        }
        upper && (!self.upper || next.is_some_and(char::is_lowercase))
    }

    /// Follows along with `ae` for `ä`, once there is such a letter.
    fn write_out(&mut self, c: char, before: &str, folded: &str) {
        let long = match c {
            'ä' | 'Ä' => "ae",
            'ö' | 'Ö' => "oe",
            'ü' | 'Ü' => "ue",
            'å' | 'Å' => "aa",
            _ => "",
        };
        match &mut self.other {
            Some(other) if long.is_empty() => other.push_str(folded),
            Some(other) => other.push_str(long),
            None if long.is_empty() => {}
            None => self.other = Some(format!("{before}{long}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> String {
        Words::of(&tidy(text)).iter().collect::<Vec<_>>().join(" ")
    }

    fn more(text: &str) -> String {
        Words::of(&tidy(text)).more().join(" ")
    }

    #[test]
    fn words_are_small_and_bare() {
        assert_eq!(words("Crème Brûlée, twice!"), "creme brulee twice");
        assert_eq!(
            words("Straße ŁÓDŹ Ørsted Æther"),
            "strasse lodz orsted aether"
        );
        assert_eq!(words("ΟΔΟΣ Ёлка"), "οδοσ елка");
        // The same letter in one piece and in two, as a Mac writes file names.
        assert_eq!(words("caf\u{65}\u{301}"), words("caf\u{e9}"));
        assert_eq!(words("\u{304b}\u{3099}"), words("\u{304c}"));
        assert_eq!(words("ﬁn ＡＢＣ １２"), "fin abc 12");
    }

    #[test]
    fn what_is_written_together_is_found_apart_and_together() {
        assert_eq!(
            words("HarborMaster_v2.final.md"),
            "harbor master v2 final md"
        );
        assert_eq!(
            more("harbor-master.md"),
            "harbormaster mastermd harbormastermd"
        );
        assert_eq!(
            words("HTMLPage iPhone scan2024 v2"),
            "html page i phone scan 2024 v2"
        );
        assert_eq!(more("scan2024"), "scan2024");
        assert_eq!(more("IMG_004711.jpg"), "");
        assert_eq!(more("plan-v-2.md"), "planv v2 2md planv2md");
        assert_eq!(more("e-mail node.black don't"), "email nodeblack dont");
        assert_eq!(more("2026-12-24"), "", "a date is not a word");
        assert_eq!(more("two words"), "");
        assert_eq!(more("Müller"), "mueller");
        assert_eq!(more("Übergröße"), "uebergroesse");
    }

    #[test]
    fn languages_without_spaces_become_pairs() {
        assert_eq!(words("東京都 に"), "東京 京都 都 に");
        assert_eq!(words("第3章"), "第 3 章");
        assert_eq!(words("서울에서 만나요"), "서울에서 만나요");
        assert_eq!(words("ท่าเรือ").split(' ').count(), 7);
    }

    #[test]
    fn places_lead_back_to_the_text() {
        let text = "The Harbor-Master (Zoë) met 東京都";
        let words = Words::of(text);
        let of = |at: usize| &text[words.place(at).from as usize..words.place(at).to as usize];
        let all: Vec<_> = (0..words.len()).map(of).collect();
        let want = [
            "The", "Harbor", "Master", "Zoë", "met", "東京", "京都", "都",
        ];
        assert_eq!(all, want);
    }

    #[test]
    fn nothing_breaks_it() {
        for text in [
            "",
            " ",
            "\u{301}",
            "-",
            "'",
            "½ ﷺ ㎏",
            "a\u{301}\u{301}",
            "\u{0}",
            "🎉🏽",
        ] {
            let words = Words::of(&tidy(text));
            for at in 0..words.len() {
                let place = words.place(at);
                assert!(place.from <= place.to && place.to as usize <= tidy(text).len());
                assert!(!words.get(at).is_empty() && !words.get(at).contains(' '));
            }
        }
        let long = "x".repeat(10_000);
        assert_eq!(Words::of(&long).get(0).len(), LONGEST);
    }
}
