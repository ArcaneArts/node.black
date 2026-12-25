//! What a page does, step by step, as far as it is about text.

use super::font::Font;
use super::object::{Dict, File, Object, Objects};
use crate::Result;
use std::collections::HashMap;
use std::rc::Rc;

/// Six numbers that turn, stretch and move.
type Matrix = [f64; 6];
const SAME: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// First one, then the other.
fn then([a, b, c, d, e, f]: Matrix, m: Matrix) -> Matrix {
    [
        a * m[0] + b * m[2],
        a * m[1] + b * m[3],
        c * m[0] + d * m[2],
        c * m[1] + d * m[3],
        e * m[0] + f * m[2] + m[4],
        e * m[1] + f * m[3] + m[5],
    ]
}

/// A piece of text that was drawn in one go.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Piece {
    pub text: String,
    /// Where it starts and ends along its line.
    pub from: f64,
    pub to: f64,
    /// How high its line is. Higher is further up.
    pub line: f64,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    /// In a font like that of a typewriter.
    pub even: bool,
    /// Drawn without color. Scanned pages do that with the words they found.
    pub unseen: bool,
    /// Which way it is written, in quarter turns.
    pub turned: u8,
}

/// Everything on a page. More than this is not a page of text.
const PIECES: usize = 200_000;
/// How many steps one page may take.
const STEPS: usize = 5_000_000;

pub(super) struct Page<'a, 'b> {
    file: &'a File<'b>,
    pub pieces: Vec<Piece>,
    /// Shapes that nobody can name.
    pub unknown: usize,
    /// Whether there is a picture on it.
    pub picture: bool,
    fonts: HashMap<u32, Rc<Font>>,
    steps: usize,
}

#[derive(Clone)]
struct State {
    place: Matrix,
    font: Option<Rc<Font>>,
    size: f64,
    letters: f64,
    words: f64,
    stretch: f64,
    line: f64,
    rise: f64,
    unseen: bool,
}

impl<'a, 'b> Page<'a, 'b> {
    pub fn new(file: &'a File<'b>) -> Self {
        Self {
            file,
            pieces: Vec::new(),
            unknown: 0,
            picture: false,
            fonts: HashMap::new(),
            steps: 0,
        }
    }

    /// Forgets the page before, and keeps the fonts.
    pub fn start(&mut self) {
        self.pieces.clear();
        (self.unknown, self.picture, self.steps) = (0, false, 0);
    }

    pub fn read(&mut self, contents: &[u8], resources: &Dict, turn: i64) -> Result<()> {
        let place = match turn.rem_euclid(360) {
            90 => [0.0, -1.0, 1.0, 0.0, 0.0, 0.0],
            180 => [-1.0, 0.0, 0.0, -1.0, 0.0, 0.0],
            270 => [0.0, 1.0, -1.0, 0.0, 0.0, 0.0],
            _ => SAME,
        };
        let state = State {
            place,
            font: None,
            size: 0.0,
            letters: 0.0,
            words: 0.0,
            stretch: 1.0,
            line: 0.0,
            rise: 0.0,
            unseen: false,
        };
        self.run(contents, resources, state, 0)
    }

    fn run(
        &mut self,
        contents: &[u8],
        resources: &Dict,
        mut now: State,
        deep: usize,
    ) -> Result<()> {
        let mut all = Objects::new(contents);
        let (mut held, mut kept): (Vec<Object>, Vec<State>) = (Vec::new(), Vec::new());
        // Where the next letter goes, and where its line began.
        let (mut at, mut start) = (SAME, SAME);
        while let Some(next) = all.next() {
            let Object::Do(what) = next else {
                if held.len() < 1000 {
                    held.push(next);
                }
                continue;
            };
            self.steps += 1;
            if self.steps > STEPS || self.pieces.len() > PIECES {
                break;
            }
            let number = |i: usize| match held.get(i) {
                Some(Object::Number(n)) => *n,
                _ => 0.0,
            };
            let six = || {
                [
                    number(0),
                    number(1),
                    number(2),
                    number(3),
                    number(4),
                    number(5),
                ]
            };
            let mut new_line = |x: f64, y: f64, at: &mut Matrix| {
                start = then([1.0, 0.0, 0.0, 1.0, x, y], start);
                *at = start;
            };
            match what.as_str() {
                "q" if kept.len() < 1000 => kept.push(now.clone()),
                "Q" => now = kept.pop().unwrap_or(now),
                "cm" => now.place = then(six(), now.place),
                "BT" => (at, start) = (SAME, SAME),
                "Tf" => {
                    now.size = number(1);
                    if let Some(Object::Name(name)) = held.first() {
                        now.font = self.font(resources, name)?;
                    }
                }
                "Tc" => now.letters = number(0),
                "Tw" => now.words = number(0),
                "Tz" => now.stretch = number(0) / 100.0,
                "TL" => now.line = number(0),
                "Ts" => now.rise = number(0),
                "Tr" => now.unseen = number(0) == 3.0,
                "Tm" => (at, start) = (six(), six()),
                "Td" => new_line(number(0), number(1), &mut at),
                "TD" => {
                    now.line = -number(1);
                    new_line(number(0), number(1), &mut at);
                }
                "T*" => new_line(0.0, -now.line, &mut at),
                "Tj" => self.show(&held, &now, &mut at),
                "TJ" => {
                    if let Some(Object::List(all)) = held.first() {
                        self.show(all, &now, &mut at);
                    }
                }
                "'" => {
                    new_line(0.0, -now.line, &mut at);
                    self.show(&held, &now, &mut at);
                }
                "\"" => {
                    (now.words, now.letters) = (number(0), number(1));
                    new_line(0.0, -now.line, &mut at);
                    self.show(held.get(2..).unwrap_or_default(), &now, &mut at);
                }
                "Do" => {
                    if let Some(Object::Name(name)) = held.first() {
                        self.drawing(resources, name, &now, deep)?;
                    }
                }
                // A small picture in the middle of everything.
                "BI" => {
                    self.picture = true;
                    let rest = &contents[all.at..];
                    let end = rest.windows(4).position(|w| {
                        w[0].is_ascii_whitespace()
                            && &w[1..3] == b"EI"
                            && w[3].is_ascii_whitespace()
                    });
                    all.at += end.map_or(rest.len(), |end| end + 3);
                }
                _ => {}
            }
            held.clear();
        }
        Ok(())
    }

    fn font(&mut self, resources: &Dict, name: &str) -> Result<Option<Rc<Font>>> {
        let fonts = resources.get("Font").and_then(|f| self.file.dict(f));
        let Some(font) = fonts.as_ref().and_then(|f| f.get(name)) else {
            return Ok(None);
        };
        if let Object::Ref(number) = font
            && let Some(known) = self.fonts.get(number)
        {
            return Ok(Some(known.clone()));
        }
        let Some(dict) = self.file.dict(font) else {
            return Ok(None);
        };
        let read = Rc::new(Font::read(self.file, &dict)?);
        if let Object::Ref(number) = font {
            self.fonts.insert(*number, read.clone());
        }
        Ok(Some(read))
    }

    fn drawing(&mut self, resources: &Dict, name: &str, now: &State, deep: usize) -> Result<()> {
        let all = resources.get("XObject").and_then(|x| self.file.dict(x));
        let Some(Object::Ref(number)) = all.as_ref().and_then(|x| x.get(name)) else {
            return Ok(());
        };
        let Some(dict) = self.file.dict(&Object::Ref(*number)) else {
            return Ok(());
        };
        if self.file.name(dict.get("Subtype")).as_deref() != Some("Form") {
            self.picture = true;
            return Ok(());
        }
        if deep >= 8 {
            return Ok(());
        }
        let Some(contents) = self.file.stream(*number)? else {
            return Ok(());
        };
        let mut state = now.clone();
        let matrix = self.file.list(dict.get("Matrix"));
        if matrix.len() == 6 {
            let mut six = SAME;
            for (to, from) in six.iter_mut().zip(&matrix) {
                *to = self.file.number(Some(from)).unwrap_or(0.0);
            }
            state.place = then(six, state.place);
        }
        let own = dict.get("Resources").and_then(|r| self.file.dict(r));
        self.run(
            &contents,
            own.as_ref().unwrap_or(resources),
            state,
            deep + 1,
        )
    }

    /// Draws texts, with steps to the side between them.
    fn show(&mut self, all: &[Object], now: &State, at: &mut Matrix) {
        let Some(font) = &now.font else { return };
        let mut open: Option<Piece> = None;
        for one in all {
            let bytes = match one {
                Object::Text(bytes) => bytes,
                Object::Number(back) => {
                    let step = -back / 1000.0 * now.size * now.stretch;
                    *at = then([1.0, 0.0, 0.0, 1.0, step, 0.0], *at);
                    // A step this wide is a space that nobody wrote.
                    if back.abs() > 150.0 {
                        self.pieces.extend(open.take());
                    }
                    continue;
                }
                _ => continue,
            };
            for glyph in font.glyphs(bytes) {
                let whole = then(
                    [now.size * now.stretch, 0.0, 0.0, now.size, 0.0, now.rise],
                    then(*at, now.place),
                );
                let step = glyph.width * now.size
                    + now.letters
                    + if glyph.space { now.words } else { 0.0 };
                *at = then([1.0, 0.0, 0.0, 1.0, step * now.stretch, 0.0], *at);
                let Some(text) = glyph.text else {
                    self.unknown += 1;
                    continue;
                };
                let after = then(*at, now.place);
                let size = (whole[2].powi(2) + whole[3].powi(2)).sqrt();
                let turned = (whole[1].atan2(whole[0]).to_degrees() / 90.0)
                    .round()
                    .rem_euclid(4.0);
                // Along the line, and up from it.
                let seen_from = |x: f64, y: f64| match turned as u8 {
                    0 => (x, y),
                    1 => (y, -x),
                    2 => (-x, -y),
                    _ => (-y, x),
                };
                let (from, line) = seen_from(whole[4], whole[5]);
                let (to, _) = seen_from(after[4], after[5]);
                if !(size.is_finite() && from.is_finite() && to.is_finite() && line.is_finite()) {
                    continue;
                }
                let new = Piece {
                    text,
                    from,
                    to: to.max(from),
                    line,
                    size,
                    bold: font.bold,
                    italic: font.italic,
                    even: font.even,
                    unseen: now.unseen,
                    turned: turned as u8,
                };
                match &mut open {
                    // Letters that were pushed apart may be words.
                    Some(piece) if now.letters.abs() < 0.15 * now.size.abs() => {
                        piece.text.push_str(&new.text);
                        piece.to = new.to;
                    }
                    _ => self.pieces.extend(open.replace(new)),
                }
            }
        }
        self.pieces.extend(open);
    }
}
