//! Style sheets and `style` attributes, cut down to what is safe.
//!
//! A rule is understood and applied by us, or it is gone. Nothing is passed on
//! that we did not understand, so what we say about hidden text is true of what
//! is shown.

use super::color;
use super::tree::Tree;
use std::cell::Cell;
use std::collections::HashMap;

/// `color: red`, already checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    pub name: &'static str,
    pub value: String,
    important: bool,
}

/// What a list of declarations comes to.
#[derive(Debug, Default)]
pub struct Declared {
    pub all: Vec<Declaration>,
    /// Addresses of background pictures.
    pub pictures: Vec<String>,
}

impl Declared {
    /// What the attribute `hidden` does. Any style about it is stronger.
    pub fn hide(&mut self) {
        if self.get("display").is_none() {
            self.all.push(Declaration {
                name: "display",
                value: "none".into(),
                important: false,
            });
        }
    }

    /// Puts a value in the place of the old one, or at the end.
    pub fn set(&mut self, name: &'static str, value: impl Into<String>) {
        let value = value.into();
        match self.all.iter_mut().find(|d| d.name == name) {
            Some(old) => old.value = value,
            None => self.all.push(Declaration {
                name,
                value,
                important: false,
            }),
        }
    }

    /// Takes a property out, and gives its value.
    pub fn take(&mut self, name: &str) -> Option<String> {
        let at = self.all.iter().position(|d| d.name == name)?;
        Some(self.all.remove(at).value)
    }
}

/// More than this many rules are ignored.
const RULES: usize = 5_000;
/// The same for selectors, since one rule can have any number.
const SELECTORS: usize = 50_000;
/// And for what one rule or one `style` attribute says.
const DECLARATIONS: usize = 1_000;
/// How much comparing one file may cause.
const PATIENCE: u64 = 5_000_000;

/// Reads declarations, as in a `style` attribute.
pub fn declarations(text: &str) -> Declared {
    let mut out = Declared::default();
    for one in split(text, b';').into_iter().take(DECLARATIONS) {
        let Some((name, value)) = one.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let (value, important) = match value.rsplit_once('!') {
            Some((value, word)) if word.trim().eq_ignore_ascii_case("important") => {
                (value.trim(), true)
            }
            _ => (value, false),
        };
        let name = name.trim().to_ascii_lowercase();
        // Escapes can spell anything, and nobody needs them here.
        if value.is_empty() || value.len() > 2_000 || value.contains(['\\', '<', '{', '}']) {
            continue;
        }
        let from = out.all.len();
        property(&name, value, &mut out);
        out.all[from..]
            .iter_mut()
            .for_each(|d| d.important = important);
    }
    out
}

fn property(name: &str, value: &str, out: &mut Declared) {
    let mut add = |name: &'static str, value: String| {
        out.all.push(Declaration {
            name,
            value,
            important: false,
        });
    };
    match name {
        "background" | "background-image" => {
            let words = words(value);
            for word in &words {
                if let Some(address) = address(word) {
                    out.pictures.push(address);
                }
            }
            if name == "background" {
                let mut colors = words.iter().filter(|w| color::read(w).is_some());
                let color = colors.next_back().and_then(|w| color::words(w));
                add(
                    "background-color",
                    color.unwrap_or_else(|| "transparent".into()),
                );
            }
        }
        "font" => {
            if let Some(all) = font(value) {
                all.into_iter().for_each(|(name, value)| add(name, value));
            }
        }
        "color" | "background-color" => {
            let name = match name {
                "color" => "color",
                _ => "background-color",
            };
            if let Some(color) = color::words(value) {
                add(name, color);
            }
        }
        _ => {
            let known = ALLOWED.iter().find(|(allowed, _)| *allowed == name);
            if let Some((name, fits)) = known
                && fits(value)
            {
                add(name, value.replace('"', "'"));
            }
        }
    }
}

type Fits = fn(&str) -> bool;

/// Everything a style may say. What could hide text must be fully understood.
/// Moving things over each other is not here, and neither is `position`. Colors
/// are read by [`property`].
const ALLOWED: &[(&str, Fits)] = &[
    ("border", plain),
    ("border-bottom", plain),
    ("border-bottom-color", plain),
    ("border-bottom-left-radius", plain),
    ("border-bottom-right-radius", plain),
    ("border-bottom-style", plain),
    ("border-bottom-width", plain),
    ("border-collapse", plain),
    ("border-color", plain),
    ("border-left", plain),
    ("border-left-color", plain),
    ("border-left-style", plain),
    ("border-left-width", plain),
    ("border-radius", plain),
    ("border-right", plain),
    ("border-right-color", plain),
    ("border-right-style", plain),
    ("border-right-width", plain),
    ("border-spacing", plain),
    ("border-style", plain),
    ("border-top", plain),
    ("border-top-color", plain),
    ("border-top-left-radius", plain),
    ("border-top-right-radius", plain),
    ("border-top-style", plain),
    ("border-top-width", plain),
    ("border-width", plain),
    ("box-sizing", plain),
    ("clear", plain),
    ("direction", |v| one_of(v, &["ltr", "rtl"])),
    ("display", |v| {
        one_of(
            v,
            &[
                "none",
                "block",
                "inline",
                "inline-block",
                "list-item",
                "table",
                "inline-table",
                "table-row",
                "table-cell",
                "table-row-group",
                "table-header-group",
                "table-footer-group",
                "table-caption",
            ],
        )
    }),
    ("empty-cells", plain),
    ("float", plain),
    ("font-family", fonts),
    ("font-size", |v| size(v, 16.0).is_some_and(|n| n <= 300.0)),
    ("font-style", plain),
    ("font-variant", plain),
    ("font-weight", plain),
    ("height", |v| {
        size(v, 16.0).is_some() || v.eq_ignore_ascii_case("auto")
    }),
    ("letter-spacing", plain),
    ("line-height", |v| {
        number(v).is_some_and(|n| (0.5..=20.0).contains(&n))
            || size(v, 16.0).is_some_and(|n| n > 6.0 && n <= 300.0)
            || v.eq_ignore_ascii_case("normal")
    }),
    ("list-style-type", plain),
    ("margin", plain),
    ("margin-bottom", plain),
    ("margin-left", plain),
    ("margin-right", plain),
    ("margin-top", plain),
    ("max-height", |v| {
        size(v, 16.0).is_some() || v.eq_ignore_ascii_case("none")
    }),
    ("max-width", |v| wide(v) || v.eq_ignore_ascii_case("none")),
    ("min-height", plain),
    ("min-width", |v| {
        wide(v) || v.eq_ignore_ascii_case("min-content")
    }),
    ("opacity", |v| opacity(v).is_some()),
    ("overflow", |v| {
        one_of(v, &["hidden", "visible", "auto", "scroll"])
    }),
    ("overflow-wrap", plain),
    ("padding", plain),
    ("padding-bottom", plain),
    ("padding-left", plain),
    ("padding-right", plain),
    ("padding-top", plain),
    ("text-align", plain),
    ("text-decoration", line),
    ("text-decoration-color", plain),
    ("text-decoration-line", plain),
    ("text-decoration-style", plain),
    ("text-indent", plain),
    ("text-transform", plain),
    ("vertical-align", |v| {
        plain(v) && size(v, 16.0).is_none_or(|n| n <= 100.0)
    }),
    ("visibility", |v| {
        one_of(v, &["hidden", "visible", "collapse"])
    }),
    ("white-space", plain),
    ("width", |v| wide(v) || v.eq_ignore_ascii_case("auto")),
    ("word-break", plain),
    ("word-spacing", plain),
    ("word-wrap", plain),
];

fn one_of(value: &str, all: &[&str]) -> bool {
    all.iter().any(|a| value.eq_ignore_ascii_case(a))
}

/// Words, numbers and colors. No other functions, since some of them load
/// things, and nothing below zero, since that moves text out of sight.
fn plain(value: &str) -> bool {
    let fine = |c: char| c.is_ascii_alphanumeric() || " \t\r\n#.,%-+/()".contains(c);
    let functions = value.split('(').rev().skip(1).all(|before| {
        let name = before.rsplit([' ', ',', '\t', '\n', '\r', '(']).next();
        let name = name.unwrap_or_default().to_ascii_lowercase();
        matches!(name.as_str(), "rgb" | "rgba" | "hsl" | "hsla")
    });
    // Also in `0-5px`, which browsers read as two numbers.
    let below = |pair: &[u8]| pair[0] == b'-' && (pair[1].is_ascii_digit() || pair[1] == b'.');
    let below = value.as_bytes().windows(2).any(below);
    // One we cannot measure, such as `1e9px`, could be of any size.
    let known = |word: &str| {
        let word = word.strip_suffix("deg").unwrap_or(word);
        !word.starts_with(|c: char| c.is_ascii_digit() || "+.".contains(c))
            || number(word).is_some()
            || size(word, 16.0).is_some()
    };
    let known = value
        .split([' ', '\t', '\r', '\n', ',', '/', '(', ')'])
        .all(known);
    value.len() <= 300 && value.chars().all(fine) && functions && !below && known
}

/// A width that a page can really have.
fn wide(value: &str) -> bool {
    match value.strip_suffix('%').and_then(number) {
        Some(share) => (0.0..=200.0).contains(&share),
        None => size(value, 16.0).is_some_and(|n| n <= 2_000.0),
    }
}

/// How a line under or through text looks, but not how thick it is: a thick one
/// covers the text.
fn line(value: &str) -> bool {
    let thick = |word: &str| size(word, 16.0).is_some_and(|n| n > 0.0);
    plain(value) && !value.split_whitespace().any(thick)
}

/// The longest length in a value, in pixels. A share is one of the whole page.
pub fn longest(value: &str, em: f32, page: f32) -> f32 {
    let one = |word: &str| match word.strip_suffix('%').and_then(number) {
        Some(share) => share * page / 100.0,
        None => size(word, em).unwrap_or_default(),
    };
    let all = value.split_whitespace().map(one);
    all.fold(0.0, f32::max)
}

/// A number the way CSS writes it. Rust also takes `1.` and `inf`, which a
/// browser does not.
pub fn number(text: &str) -> Option<f32> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let fine = |c: char| c.is_ascii_digit() || c == '.';
    let fine = digits.chars().all(fine) && digits.ends_with(|c: char| c.is_ascii_digit());
    fine.then(|| text.parse().ok()).flatten()
}

fn fonts(value: &str) -> bool {
    let fine = |c: char| c.is_alphanumeric() || " ,-_.'\"".contains(c);
    let closed = |quote| value.matches(quote).count() % 2 == 0;
    // Both kinds of quotes become one, so only one kind may be used.
    let one_kind = !(value.contains('\'') && value.contains('"'));
    value.len() <= 300 && value.chars().all(fine) && closed('"') && closed('\'') && one_kind
}

/// How solid something is, from 0 to 1.
pub fn opacity(value: &str) -> Option<f32> {
    let (read, whole) = match value.trim().strip_suffix('%') {
        Some(share) => (number(share)?, 100.0),
        None => (number(value.trim())?, 1.0),
    };
    read.is_finite().then(|| (read / whole).clamp(0.0, 1.0))
}

/// A length in pixels, where `em` is the size of the text around it. Not below
/// zero.
pub fn size(value: &str, em: f32) -> Option<f32> {
    let value = value.trim().to_ascii_lowercase();
    let words = [
        ("xx-small", 9.0),
        ("x-small", 10.0),
        ("small", 13.0),
        ("medium", 16.0),
        ("large", 18.0),
        ("x-large", 24.0),
        ("xx-large", 32.0),
        ("smaller", em / 1.2),
        ("larger", em * 1.2),
    ];
    if let Some((_, size)) = words.iter().find(|(word, _)| *word == value) {
        return Some(*size);
    }
    let unit = value.find(|c: char| c.is_ascii_alphabetic() || c == '%');
    let (amount, unit) = value.split_at(unit.unwrap_or(value.len()));
    let amount = number(amount)?;
    let one = match unit {
        "px" => 1.0,
        "" if amount == 0.0 => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "em" => em,
        "rem" => 16.0,
        "ex" | "ch" => em / 2.0,
        "%" => em / 100.0,
        _ => return None,
    };
    let size = amount * one;
    (size.is_finite() && size >= 0.0).then_some(size)
}

/// `italic bold 12px/1.5 Arial, sans-serif`, taken apart, since the size in the
/// middle can hide text.
fn font(value: &str) -> Option<Vec<(&'static str, String)>> {
    let words = words(value);
    let is_size = |w: &String| size(w.split('/').next().unwrap_or_default(), 16.0).is_some();
    // `400` is a weight and not a size, since it has no unit.
    let at = words.iter().position(is_size)?;
    let mut out = Vec::new();
    for word in &words[..at] {
        match word.to_ascii_lowercase().as_str() {
            style @ ("italic" | "oblique") => out.push(("font-style", style.to_owned())),
            weight @ ("bold" | "bolder" | "lighter") => out.push(("font-weight", weight.into())),
            number if number.parse::<u16>().is_ok() => out.push(("font-weight", number.into())),
            _ => {}
        }
    }
    let (size, line) = words[at].split_once('/').unwrap_or((&words[at], ""));
    out.push(("font-size", size.to_owned()));
    if ALLOWED
        .iter()
        .any(|(n, fits)| *n == "line-height" && fits(line))
    {
        out.push(("line-height", line.to_owned()));
    }
    let family = words[at + 1..].join(" ");
    if !family.is_empty() && fonts(&family) {
        out.push(("font-family", family.replace('"', "'")));
    }
    Some(out)
}

/// Splits at spaces that are not inside brackets or quotes.
fn words(value: &str) -> Vec<String> {
    let (mut out, mut now, mut deep, mut quote) = (Vec::new(), String::new(), 0, None);
    for c in value.chars() {
        match (c, quote) {
            (c, Some(q)) => {
                if c == q {
                    quote = None;
                }
                now.push(c);
                continue;
            }
            ('"' | '\'', None) => quote = Some(c),
            ('(', None) => deep += 1,
            (')', None) => deep -= 1,
            _ => {}
        }
        match c.is_whitespace() && deep <= 0 && quote.is_none() {
            true if now.is_empty() => {}
            true => out.push(std::mem::take(&mut now)),
            false => now.push(c),
        }
    }
    if !now.is_empty() {
        out.push(now);
    }
    out
}

/// The address in `url(…)`.
fn address(word: &str) -> Option<String> {
    let start = word.get(..4)?;
    if !start.eq_ignore_ascii_case("url(") {
        return None;
    }
    let inside = word[4..].split(')').next()?.trim();
    let bare = inside.trim_matches(['"', '\'']).trim();
    (!bare.is_empty()).then(|| bare.to_owned())
}

/// Splits where nothing is open: no bracket, no quote.
fn split(text: &str, at: u8) -> Vec<&str> {
    let (mut out, mut from) = (Vec::new(), 0);
    let mut deep = 0_i32;
    let mut quote = None;
    for (i, b) in text.bytes().enumerate() {
        match (b, quote) {
            (b, Some(q)) => {
                if b == q {
                    quote = None;
                }
            }
            (b'"' | b'\'', None) => quote = Some(b),
            (b'(' | b'[' | b'{', None) => deep += 1,
            (b')' | b']' | b'}', None) => deep -= 1,
            (b, None) if b == at && deep <= 0 => {
                out.push(&text[from..i]);
                (from, deep) = (i + 1, 0);
            }
            _ => {}
        }
    }
    out.push(&text[from..]);
    out
}

/// The rules of every style sheet in a file.
#[derive(Debug, Default)]
pub struct Sheet {
    rules: Vec<Declared>,
    /// Selectors by the most telling thing about the element they are for.
    by: HashMap<String, Vec<Selector>>,
    selectors: usize,
    patience: Cell<u64>,
}

#[derive(Debug, Clone)]
struct Selector {
    /// The element first, then what has to be around it.
    parts: Vec<(Near, Compound)>,
    weight: (u32, u32, u32),
    rule: usize,
}

/// How far away the next part may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Near {
    Itself,
    Directly,
    Anywhere,
}

#[derive(Debug, Clone, Default)]
struct Compound {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
}

impl Sheet {
    /// Adds a style sheet, as seen on a screen this many pixels wide.
    pub fn add(&mut self, text: &str, width: f32) {
        self.patience.set(PATIENCE);
        let text = without_comments(text);
        self.rules_in(&text, width, 0);
    }

    fn rules_in(&mut self, mut rest: &str, width: f32, deep: usize) {
        while self.rules.len() < RULES {
            let Some(end) = find(rest, |b| matches!(b, b'{' | b';')) else {
                return;
            };
            let head = rest[..end].trim();
            if rest.as_bytes()[end] == b';' {
                // `@import` and `@charset`.
                rest = &rest[end + 1..];
                continue;
            }
            let inside = &rest[end + 1..];
            let close = closing(inside);
            let body = &inside[..close];
            rest = inside.get(close + 1..).unwrap_or_default();
            if let Some(rule) = head.strip_prefix('@') {
                let media = rule.get(..5).filter(|m| m.eq_ignore_ascii_case("media"));
                if media.is_some() && deep < 4 && applies(&rule[5..], width) {
                    self.rules_in(body, width, deep + 1);
                }
                continue;
            }
            let rule = self.rules.len();
            let selectors = head.split(',').filter_map(|s| selector(s, rule));
            let room = SELECTORS.saturating_sub(self.selectors);
            for selector in selectors.take(room).collect::<Vec<_>>() {
                self.selectors += 1;
                let first = &selector.parts[0].1;
                let key = match (&first.id, first.classes.first(), &first.tag) {
                    (Some(id), ..) => format!("#{id}"),
                    (_, Some(class), _) => format!(".{class}"),
                    (_, _, Some(tag)) => tag.clone(),
                    _ => "*".into(),
                };
                self.by.entry(key).or_default().push(selector);
            }
            self.rules.push(declarations(body));
        }
    }

    /// Everything that is said about an element, the strongest last. `own` is
    /// its `style` attribute.
    pub fn style(&self, tree: &Tree, at: usize, own: Declared) -> Declared {
        let mut found: Vec<(&Selector, &Declared)> = Vec::new();
        if let Some(element) = tree.element(at)
            && !self.rules.is_empty()
        {
            let mut keys = vec!["*".to_owned(), element.name.clone()];
            keys.extend(element.get("id").map(|id| format!("#{id}")));
            keys.extend(element.classes.iter().map(|c| format!(".{c}")));
            keys.sort();
            keys.dedup();
            for selector in keys.iter().filter_map(|k| self.by.get(k)).flatten() {
                if self.patience.get() == 0 {
                    break;
                }
                if self.matches(tree, at, &selector.parts) {
                    let declared = &self.rules[selector.rule];
                    let left = self.patience.get();
                    self.patience
                        .set(left.saturating_sub(declared.all.len() as u64));
                    found.push((selector, declared));
                }
            }
        }
        found.sort_by_key(|(s, _)| (s.weight, s.rule));
        let mut out = Declared::default();
        let sheets = found.iter().map(|(_, declared)| *declared);
        for important in [false, true] {
            for declared in sheets.clone().chain([&own]) {
                let all = declared.all.iter().filter(|d| d.important == important);
                for one in all {
                    // The last one wins, and stands after everything it beats.
                    out.all.retain(|d| d.name != one.name);
                    out.all.push(one.clone());
                }
            }
        }
        let mut pictures = sheets.chain([&own]).flat_map(|d| &d.pictures);
        out.pictures = pictures.next_back().cloned().into_iter().collect();
        out
    }

    fn matches(&self, tree: &Tree, at: usize, parts: &[(Near, Compound)]) -> bool {
        let Some(((near, compound), rest)) = parts.split_first() else {
            return true;
        };
        let mut at = match near {
            Near::Itself => Some(at),
            _ => tree.above(at),
        };
        while let Some(here) = at {
            let left = self.patience.get();
            if left == 0 {
                return false;
            }
            self.patience.set(left - 1);
            if fits(tree, here, compound) && self.matches(tree, here, rest) {
                return true;
            }
            if *near != Near::Anywhere {
                return false;
            }
            at = tree.above(here);
        }
        false
    }
}

fn fits(tree: &Tree, at: usize, compound: &Compound) -> bool {
    let Some(element) = tree.element(at) else {
        return false;
    };
    let has = |class: &String| element.classes.contains(class);
    compound.tag.as_ref().is_none_or(|t| *t == element.name)
        && compound
            .id
            .as_deref()
            .is_none_or(|id| element.get("id") == Some(id))
        && compound.classes.iter().all(has)
}

/// Tags, classes and IDs, inside each other. A selector with anything else, such
/// as `:hover`, is left out.
fn selector(text: &str, rule: usize) -> Option<Selector> {
    let spaced = text.replace('>', " > ");
    let (mut parts, mut near) = (Vec::new(), Near::Itself);
    let mut weight = (0, 0, 0);
    for word in spaced.split_ascii_whitespace().rev() {
        if word == ">" {
            if near != Near::Anywhere {
                return None;
            }
            near = Near::Directly;
            continue;
        }
        let one = compound(word)?;
        weight.0 += u32::from(one.id.is_some());
        weight.1 += one.classes.len() as u32;
        weight.2 += u32::from(one.tag.is_some());
        parts.push((near, one));
        near = Near::Anywhere;
    }
    let whole = near == Near::Anywhere && parts.len() <= 8;
    whole.then_some(Selector {
        parts,
        weight,
        rule,
    })
}

fn compound(word: &str) -> Option<Compound> {
    let mut out = Compound::default();
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
    let end = |text: &str| text.find(['.', '#']).unwrap_or(text.len());
    let (tag, mut rest) = word.split_at(end(word));
    if !tag.is_empty() && tag != "*" {
        out.tag = Some(tag.to_ascii_lowercase());
    }
    let mut names = vec![if tag == "*" { "" } else { tag }];
    while let Some(kind) = rest.chars().next() {
        let (name, after) = rest[1..].split_at(end(&rest[1..]));
        if name.is_empty() {
            return None;
        }
        match kind {
            '#' => out.id = Some(name.to_owned()),
            _ => out.classes.push(name.to_owned()),
        }
        names.push(name);
        rest = after;
    }
    names.iter().all(|n| n.chars().all(plain)).then_some(out)
}

/// Whether a rule for some screens is for this one. Anything not understood
/// means no.
fn applies(query: &str, width: f32) -> bool {
    query.split(',').any(|one| {
        let one = one.trim().to_ascii_lowercase();
        let mut parts = one.split(" and ").map(str::trim);
        parts.all(|part| {
            if let Some(feature) = part.strip_prefix('(').and_then(|p| p.strip_suffix(')')) {
                let Some((name, value)) = feature.split_once(':') else {
                    return false;
                };
                let long = || size(value, 16.0);
                return match name.trim() {
                    "min-width" | "min-device-width" => long().is_some_and(|w| width >= w),
                    "max-width" | "max-device-width" => long().is_some_and(|w| width <= w),
                    "prefers-color-scheme" => value.trim() == "light",
                    _ => false,
                };
            }
            matches!(part, "all" | "screen" | "only screen" | "only all")
        })
    })
}

fn without_comments(text: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some((before, after)) = rest.split_once("/*") {
        out.push_str(before);
        out.push(' ');
        rest = after.split_once("*/").map_or("", |(_, after)| after);
    }
    out.push_str(rest);
    // Old pages hide their style sheets from even older browsers.
    out.replace("<!--", " ").replace("-->", " ")
}

/// The first byte that fits and is not inside quotes.
fn find(text: &str, fits: impl Fn(u8) -> bool) -> Option<usize> {
    let mut quote = None;
    for (i, b) in text.bytes().enumerate() {
        match (b, quote) {
            // A quote cannot go on in the next line.
            (b, Some(q)) if b == q || b == b'\n' => quote = None,
            (_, Some(_)) => {}
            (b'"' | b'\'', None) => quote = Some(b),
            (b, None) if fits(b) => return Some(i),
            _ => {}
        }
    }
    None
}

/// Where the bracket closes that was opened just before, or the end.
fn closing(text: &str) -> usize {
    let deep = Cell::new(1);
    let end = find(text, |b| {
        deep.set(match b {
            b'{' => deep.get() + 1,
            b'}' => deep.get() - 1,
            _ => deep.get(),
        });
        deep.get() == 0
    });
    end.unwrap_or(text.len())
}
