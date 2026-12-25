//! From the numbers in a page to letters. A PDF stores which shape to draw, and
//! which letter that is stands somewhere else, if it stands anywhere.

use super::object::{Dict, File, Object, Objects};
use crate::Result;
use std::collections::HashMap;

/// One font of a page.
#[derive(Debug, Default)]
pub(super) struct Font {
    /// Numbers are two bytes long.
    wide: bool,
    letters: HashMap<u32, String>,
    widths: HashMap<u32, f64>,
    /// Where nothing is said, in parts of the size.
    width: f64,
    pub bold: bool,
    pub italic: bool,
    /// Every letter is as wide as the next, as on a typewriter.
    pub even: bool,
}

/// One shape.
pub(super) struct Glyph {
    /// Its letters, or nothing if nobody knows.
    pub text: Option<String>,
    /// How far it moves on, in parts of the size.
    pub width: f64,
    /// It is a single byte that means a space, which can be made wider.
    pub space: bool,
}

impl Font {
    pub fn read(file: &File<'_>, dict: &Dict) -> Result<Self> {
        let kind = file.name(dict.get("Subtype")).unwrap_or_default();
        let name = file
            .name(dict.get("BaseFont"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let mut out = Self {
            wide: kind == "Type0",
            width: 0.5,
            bold: ["bold", "black", "heavy", "semibold"]
                .iter()
                .any(|w| name.contains(w)),
            italic: ["italic", "oblique"].iter().any(|w| name.contains(w)),
            even: ["mono", "courier", "consolas", "menlo", "typewriter", "cmtt"]
                .iter()
                .any(|w| name.contains(w)),
            ..Self::default()
        };
        match out.wide {
            true => out.read_wide(file, dict)?,
            false => {
                out.standard(&name);
                out.read_simple(file, dict, &kind);
            }
        }
        if let Some(Object::Ref(number)) = dict.get("ToUnicode")
            && let Some(map) = file.stream(*number)?
        {
            out.letters.extend(letters(&map));
        }
        Ok(out)
    }

    /// The fonts that every program has. Files that use them do not say how wide
    /// their letters are.
    fn standard(&mut self, name: &str) {
        let (table, more) = match name {
            _ if self.even => {
                self.width = 0.6;
                return;
            }
            n if n.contains("times") => (&TIMES, 1.04),
            n if n.contains("helvetica") || n.contains("arial") => (&HELVETICA, 1.06),
            _ => return,
        };
        let more = if self.bold { more } else { 1.0 };
        for (code, width) in (32..).zip(table) {
            self.widths.insert(code, f64::from(*width) * 0.001 * more);
        }
    }

    fn read_simple(&mut self, file: &File<'_>, dict: &Dict, kind: &str) {
        let first = file.number(dict.get("FirstChar")).unwrap_or(0.0) as u32;
        // In a font that is drawn by the file itself, the size is its own.
        let part = match kind {
            "Type3" => {
                let matrix = file.list(dict.get("FontMatrix"));
                file.number(matrix.first()).unwrap_or(0.001).abs()
            }
            _ => 0.001,
        };
        for (at, width) in file.list(dict.get("Widths")).iter().take(256).enumerate() {
            let width = file.number(Some(width)).unwrap_or(0.0) * part;
            self.widths.insert(first.saturating_add(at as u32), width);
        }
        let about = dict
            .get("FontDescriptor")
            .and_then(|d| file.dict(d))
            .unwrap_or_default();
        if let Some(missing) = file.number(about.get("MissingWidth")).filter(|w| *w > 0.0) {
            self.width = missing * 0.001;
        }
        let encoding = dict
            .get("Encoding")
            .map(|e| file.get(e))
            .unwrap_or_default();
        let (base, changes) = match &encoding {
            Object::Name(name) => (name.clone(), Vec::new()),
            Object::Dict(dict) => (
                file.name(dict.get("BaseEncoding")).unwrap_or_default(),
                file.list(dict.get("Differences")),
            ),
            _ => (String::new(), Vec::new()),
        };
        let table = match base.as_str() {
            "MacRomanEncoding" => encoding_rs::MACINTOSH,
            _ => encoding_rs::WINDOWS_1252,
        };
        for code in 32..=255_u8 {
            let (text, _) = table.decode_without_bom_handling(std::slice::from_ref(&code));
            self.letters.insert(code.into(), text.into_owned());
        }
        let mut at = 0;
        for change in changes {
            match change {
                Object::Number(n) => at = n as u32,
                Object::Name(name) => {
                    match named(&name) {
                        Some(text) => self.letters.insert(at, text),
                        None => self.letters.remove(&at),
                    };
                    at = at.saturating_add(1);
                }
                _ => {}
            }
        }
    }

    fn read_wide(&mut self, file: &File<'_>, dict: &Dict) -> Result<()> {
        let inside = file.list(dict.get("DescendantFonts"));
        let inside = inside
            .first()
            .and_then(|f| file.dict(f))
            .unwrap_or_default();
        self.width = file.number(inside.get("DW")).unwrap_or(1000.0) * 0.001;
        // `10 [500 600] 20 30 700`: one by one, or many with the same.
        let all: Vec<Object> = file
            .list(inside.get("W"))
            .iter()
            .map(|o| file.get(o))
            .collect();
        let mut rest = all.as_slice();
        while let [Object::Number(from), next, after @ ..] = rest {
            let from = *from as u32;
            match (next, after) {
                (Object::List(widths), _) => {
                    for (at, width) in widths.iter().enumerate() {
                        let width = file.number(Some(width)).unwrap_or(0.0) * 0.001;
                        self.widths.insert(from.saturating_add(at as u32), width);
                    }
                    rest = after;
                }
                (Object::Number(to), [Object::Number(width), more @ ..]) => {
                    for code in from..=(*to as u32).min(0xffff) {
                        self.widths.insert(code, width * 0.001);
                    }
                    rest = more;
                }
                _ => break,
            }
        }
        // Some fonts are numbered like Unicode, and say so in their name.
        let coded = file.name(dict.get("Encoding")).unwrap_or_default();
        if coded.contains("UCS2") || coded.contains("UTF16") {
            for code in 32..=0xffff_u32 {
                self.letters
                    .extend(char::from_u32(code).map(|c| (code, c.to_string())));
            }
        }
        Ok(())
    }

    pub fn glyphs(&self, bytes: &[u8]) -> Vec<Glyph> {
        let step = if self.wide { 2 } else { 1 };
        let one = |part: &[u8]| {
            let code = part.iter().fold(0, |n, b| n << 8 | u32::from(*b));
            Glyph {
                text: self.letters.get(&code).cloned(),
                width: self.widths.get(&code).copied().unwrap_or(self.width),
                space: !self.wide && code == 32,
            }
        };
        // Half a letter at the end is none.
        bytes.chunks_exact(step).map(one).collect()
    }
}

/// The list that goes from shapes to letters, made for searching and copying.
fn letters(map: &[u8]) -> HashMap<u32, String> {
    let (mut out, mut all) = (HashMap::new(), Objects::new(map));
    let mut held: Vec<Object> = Vec::new();
    let code = |bytes: &[u8]| bytes.iter().fold(0_u32, |n, b| n << 8 | u32::from(*b));
    let text = |bytes: &[u8]| {
        let wide: Vec<u16> = bytes.chunks(2).map(|p| code(p) as u16).collect();
        String::from_utf16_lossy(&wide)
    };
    while let Some(next) = all.next() {
        let Object::Do(word) = &next else {
            held.push(next);
            continue;
        };
        match word.as_str() {
            "endbfchar" => {
                for pair in held.chunks(2) {
                    if let [Object::Text(from), Object::Text(to)] = pair {
                        out.insert(code(from), text(to));
                    }
                }
            }
            "endbfrange" => {
                for three in held.chunks(3) {
                    let [Object::Text(from), Object::Text(last), to] = three else {
                        continue;
                    };
                    let (from, last) = (code(from), code(last));
                    for (n, at) in (from..=last).take(0x1_0000).enumerate() {
                        let found = match to {
                            Object::List(all) => match all.get(n) {
                                Some(Object::Text(to)) => text(to),
                                _ => break,
                            },
                            // The last letter counts up.
                            Object::Text(to) => {
                                let mut to = to.clone();
                                let mut more = n as u32;
                                for b in to.iter_mut().rev() {
                                    more += u32::from(*b);
                                    *b = more as u8;
                                    more >>= 8;
                                }
                                text(&to)
                            }
                            _ => break,
                        };
                        out.insert(at, found);
                    }
                }
            }
            _ => {}
        }
        held.clear();
    }
    // What stands for nothing, or for the end of a text, is no letter.
    out.retain(|_, text| !text.is_empty() && !text.contains(['\0', '\u{fffd}', '\u{ffff}']));
    out
}

/// What a shape is called: `eacute`, `f_i`, `uni20AC`, `A.small`.
fn named(name: &str) -> Option<String> {
    let bare = name.split('.').next().filter(|n| !n.is_empty())?;
    if bare.contains('_') {
        return bare.split('_').map(named).collect();
    }
    if bare.len() == 1 {
        return Some(bare.to_owned());
    }
    let mut known = NAMES.split_ascii_whitespace();
    if let Some(at) = known.by_ref().position(|n| n == bare)
        && at % 2 == 0
    {
        return known.next().map(str::to_owned);
    }
    let hex = bare
        .strip_prefix("uni")
        .or_else(|| bare.strip_prefix('u'))?;
    let units: Option<Vec<u32>> = match hex.len() {
        4..=6 if !bare.starts_with("uni") || hex.len() == 4 => {
            Some(vec![u32::from_str_radix(hex, 16).ok()?])
        }
        n if n % 4 == 0 && hex.is_ascii() => (0..n / 4)
            .map(|i| u32::from_str_radix(&hex[i * 4..i * 4 + 4], 16).ok())
            .collect(),
        _ => None,
    };
    units?.into_iter().map(char::from_u32).collect()
}

/// From the space to `~`.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
const TIMES: [u16; 95] = [
    250, 333, 408, 500, 500, 833, 778, 180, 333, 333, 500, 564, 250, 333, 250, 278, 500, 500, 500,
    500, 500, 500, 500, 500, 500, 500, 278, 278, 564, 564, 564, 444, 921, 722, 667, 667, 722, 611,
    556, 722, 722, 333, 389, 722, 611, 889, 722, 722, 556, 722, 667, 556, 611, 722, 722, 944, 722,
    722, 611, 333, 278, 333, 469, 500, 333, 444, 500, 444, 500, 444, 333, 500, 500, 278, 278, 500,
    278, 778, 500, 500, 500, 500, 333, 389, 278, 500, 500, 722, 500, 500, 444, 480, 200, 480, 541,
];

/// Names that fonts for European languages use.
const NAMES: &str = "zero 0 one 1 two 2 three 3 four 4 five 5 six 6 seven 7 eight 8 nine 9 \
exclam ! quotedbl \" numbersign # dollar $ percent % ampersand & quotesingle ' quoteright ’ \
parenleft ( parenright ) asterisk * plus + comma , hyphen - minus − period . slash / colon : \
semicolon ; less < equal = greater > question ? at @ bracketleft [ backslash \\ bracketright ] \
asciicircum ^ underscore _ grave ` quoteleft ‘ braceleft { bar | braceright } asciitilde ~ \
exclamdown ¡ cent ¢ sterling £ currency ¤ yen ¥ brokenbar ¦ section § dieresis ¨ copyright © \
ordfeminine ª guillemotleft « logicalnot ¬ registered ® macron ¯ degree ° plusminus ± \
twosuperior ² threesuperior ³ acute ´ mu µ paragraph ¶ periodcentered · cedilla ¸ onesuperior ¹ \
ordmasculine º guillemotright » onequarter ¼ onehalf ½ threequarters ¾ questiondown ¿ \
Agrave À Aacute Á Acircumflex Â Atilde Ã Adieresis Ä Aring Å AE Æ Ccedilla Ç Egrave È Eacute É \
Ecircumflex Ê Edieresis Ë Igrave Ì Iacute Í Icircumflex Î Idieresis Ï Eth Ð Ntilde Ñ Ograve Ò \
Oacute Ó Ocircumflex Ô Otilde Õ Odieresis Ö multiply × Oslash Ø Ugrave Ù Uacute Ú Ucircumflex Û \
Udieresis Ü Yacute Ý Thorn Þ germandbls ß agrave à aacute á acircumflex â atilde ã adieresis ä \
aring å ae æ ccedilla ç egrave è eacute é ecircumflex ê edieresis ë igrave ì iacute í \
icircumflex î idieresis ï eth ð ntilde ñ ograve ò oacute ó ocircumflex ô otilde õ odieresis ö \
divide ÷ oslash ø ugrave ù uacute ú ucircumflex û udieresis ü yacute ý thorn þ ydieresis ÿ \
Amacron Ā amacron ā Abreve Ă abreve ă Aogonek Ą aogonek ą Cacute Ć cacute ć Ccaron Č ccaron č \
Dcaron Ď dcaron ď Dcroat Đ dcroat đ Emacron Ē emacron ē Eogonek Ę eogonek ę Ecaron Ě ecaron ě \
Gbreve Ğ gbreve ğ Idotaccent İ dotlessi ı Lslash Ł lslash ł Nacute Ń nacute ń Ncaron Ň ncaron ň \
Ohungarumlaut Ő ohungarumlaut ő OE Œ oe œ Rcaron Ř rcaron ř Sacute Ś sacute ś Scedilla Ş \
scedilla ş Scaron Š scaron š Tcaron Ť tcaron ť Uring Ů uring ů Uhungarumlaut Ű uhungarumlaut ű \
Ydieresis Ÿ Zacute Ź zacute ź Zdotaccent Ż zdotaccent ż Zcaron Ž zcaron ž florin ƒ \
circumflex ˆ caron ˇ breve ˘ dotaccent ˙ ring ˚ ogonek ˛ tilde ˜ hungarumlaut ˝ endash – \
emdash — quotesinglbase ‚ quotedblleft “ quotedblright ” quotedblbase „ dagger † daggerdbl ‡ \
bullet • ellipsis … perthousand ‰ guilsinglleft ‹ guilsinglright › fraction ⁄ Euro € euro € \
trademark ™ fi fi fl fl ff ff ffi ffi ffl ffl partialdiff ∂ summation ∑ product ∏ radical √ \
infinity ∞ integral ∫ approxequal ≈ notequal ≠ lessequal ≤ greaterequal ≥ arrowleft ← \
arrowright → arrowup ↑ arrowdown ↓ Alpha Α Beta Β Gamma Γ Delta Δ Epsilon Ε Theta Θ Lambda Λ \
Pi Π Sigma Σ Phi Φ Psi Ψ Omega Ω alpha α beta β gamma γ delta δ epsilon ε zeta ζ eta η theta θ \
iota ι kappa κ lambda λ nu ν xi ξ pi π rho ρ sigma σ tau τ phi φ chi χ psi ψ omega ω";
