//! HTML from strangers, made safe to show and fair to read.
//!
//! [`clean`] builds a new page out of the few things on a list, and never
//! passes anything on because it looked harmless. Styles are applied by us and
//! written on each element, so there is no style sheet left. That also tells
//! what a person would see: text that is hidden from people, and may be meant
//! for an AI that reads along, comes apart from the rest.
//!
//! Show the result in a frame with `sandbox` all the same, and with a policy
//! that loads nothing. Two locks are better than one.

mod color;
mod css;
mod document;
mod look;
mod tree;
mod words;

use crate::{Error, Limit, Result, text};
use css::{Declared, Sheet};
pub use document::document;
use look::Look;
use serde::{Deserialize, Serialize};
use tree::{Element, Step, TOP, Tree, What};
use words::Words;

/// A page that is safe to show.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Clean {
    /// The page, as a piece of HTML to put in the body of a frame. Nothing in it
    /// loads anything, and there are no scripts, forms or style sheets.
    ///
    /// | Mark | Stands for |
    /// | --- | --- |
    /// | `data-outside="3"` | Picture 3 of [`outside`](Clean::outside). Replace the mark with `src="…"` to show it. |
    /// | `data-outside-background="3"` | The same, for a picture behind something |
    /// | `data-cid="pic@1"` | A picture that came with the mail, by its content ID. Replace it with `src="…"` as well. |
    /// | `data-link="3"` | Link 3 of [`links`](Clean::links) |
    ///
    /// Quotes in text are always written as `&quot;`, so a mark can be found by
    /// searching for it.
    pub html: String,
    /// The pictures that were taken out, in order.
    pub outside: Vec<Outside>,
    /// The links, in order.
    pub links: Vec<Link>,
    /// What a person would read.
    pub text: String,
    /// Text that is there and cannot be seen, for whatever reason. Often it is
    /// only the line a mailbox shows before a mail is opened.
    pub hidden: String,
}

/// A picture on somebody's server. Loading it tells them that the page was
/// opened.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Outside {
    /// Where it is. Always `http` or `https`.
    pub address: String,
    /// How wide it wants to be, in pixels, if it says so.
    pub width: Option<u32>,
    /// How high.
    pub height: Option<u32>,
    /// It cannot be seen: hidden by a style, or a single pixel. Such a picture
    /// only counts readers.
    pub hidden: bool,
    /// What to say in its place.
    pub alt: String,
    /// It is behind something, and not a picture by itself.
    pub background: bool,
}

/// A link.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Link {
    /// Where it really leads: `http`, `https`, `mailto` or `tel`.
    pub address: String,
    /// What a person sees. If that looks like another address, it lies.
    pub text: String,
}

/// Deeper than this, only the text is kept. Browsers stop at 512.
const DEEPEST: usize = 200;
/// A page of rules can grow far beyond its size.
const LONGEST: usize = 32 << 20;

/// The text of an HTML file, whatever its encoding.
pub fn decode(file: &[u8]) -> String {
    let start = String::from_utf8_lossy(&file[..file.len().min(2048)]).to_ascii_lowercase();
    let label = start.split_once("charset=").map(|(_, rest)| {
        let rest = rest.trim_start_matches(['"', '\'', ' ']);
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && !"-_:".contains(c));
        rest[..end.unwrap_or(rest.len())].to_owned()
    });
    // Valid UTF-8 is UTF-8, whatever the file says about itself.
    match label {
        Some(label) if std::str::from_utf8(file).is_err() => text::decode_as(file, &label).text,
        _ => text::decode(file).text,
    }
}

/// Makes a page safe, as it would look in a frame this many pixels wide. Pages
/// may hide and show things depending on that.
pub fn clean(html: &str, width: u32) -> Result<Clean> {
    let (mut made, smuggled) = pass(html, width, false)?;
    // Leaving something out can change how a browser puts the rest together,
    // and then what we say about it would be wrong. So the result is read
    // again, until it comes out as it went in. Nearly always it does at once.
    for _ in 0..4 {
        let (again, _) = pass(&made.html, width, true)?;
        if again.html == made.html {
            made.hidden = format!("{} {smuggled}", made.hidden).trim().to_owned();
            return Ok(made);
        }
        (made.html, made.text, made.hidden) = (again.html, again.text, again.hidden);
    }
    Err(Error::damaged("it reads differently each time"))
}

/// Goes through a page once. `ours` says that we made it, so the marks in it
/// are real. Text spelled in invisible characters comes apart, since it is gone
/// the next time.
fn pass(html: &str, width: u32, ours: bool) -> Result<(Clean, String)> {
    let tree = Tree::read(html).ok_or_else(|| Error::too_much(Limit::Time))?;
    let mut sheet = Sheet::default();
    let mut step = Some(Step::Enter(TOP)).filter(|_| !ours);
    while let Some(now) = step {
        if let Step::Enter(at) = now
            && tree
                .element(at)
                .is_some_and(|e| e.name == "style" && !e.foreign)
        {
            sheet.add(&tree.text(at), width as f32);
        }
        step = tree.next(now, false);
    }
    let mut out = Cleaning {
        tree: &tree,
        sheet,
        ours,
        made: Clean::default(),
        open: vec![Open::default()],
        shown: Words::default(),
        hidden: Words::default(),
        smuggled: String::new(),
        link: None,
    };
    let mut step = tree.next(Step::Enter(TOP), false);
    while let Some(now) = step {
        let skip = match now {
            Step::Enter(at) => !out.enter(at),
            Step::Leave(_) => {
                out.leave();
                false
            }
        };
        if out.made.html.len() > LONGEST {
            return Err(Error::too_much(Limit::Output));
        }
        step = tree.next(now, skip);
    }
    out.made.text = out.shown.done();
    out.made.hidden = out.hidden.done();
    Ok((out.made, out.smuggled))
}

struct Cleaning<'a> {
    tree: &'a Tree,
    sheet: Sheet,
    ours: bool,
    made: Clean,
    /// What we are inside of.
    open: Vec<Open>,
    shown: Words,
    hidden: Words,
    smuggled: String,
    /// The link we are inside of, and where its text starts.
    link: Option<(usize, String)>,
}

#[derive(Debug, Clone, Default)]
struct Open {
    /// What to close on the way out.
    tag: Option<&'static str>,
    look: Look,
    /// Its name, for the text.
    name: String,
    link: bool,
}

impl Cleaning<'_> {
    /// Returns whether to go inside.
    fn enter(&mut self, at: usize) -> bool {
        let above = self.open.last().cloned().unwrap_or_default();
        let element = match self.tree.what(at) {
            What::Element(element) => element,
            What::Text(text) => {
                self.text(text, &above.look);
                self.open.push(Open::default());
                return false;
            }
            What::Other => {
                self.open.push(Open::default());
                return false;
            }
        };
        let name = element.name.as_str();
        if element.foreign || GONE.contains(&name) {
            self.open.push(Open::default());
            return false;
        }
        let own = css::declarations(element.get("style").unwrap_or_default());
        let mut style = self.sheet.style(self.tree, at, own);
        if element.get("hidden").is_some() {
            style.hide();
        }
        let mut open = Open {
            look: above.look,
            name: name.to_owned(),
            ..Open::default()
        };
        self.shown.enter(name, element);
        if name == "img" {
            open.look = above.look.inside(element, &style);
            self.picture(element, &style, &open.look);
        } else if let Some(tag) = self.tag(name, &style)
            && self.open.len() < DEEPEST
        {
            // How it looks counts only if we pass it on.
            open.look = above.look.inside(element, &style);
            self.made.html.extend(["<", tag]);
            if name == "a" {
                open.link = self.link(element);
            }
            self.background(element, &style, &open.look);
            self.attributes(element, &style);
            self.made.html.push('>');
            // Browsers skip one line break here.
            if tag == "pre" && self.tree.text(at).starts_with('\n') {
                self.made.html.push('\n');
            }
            open.tag = (!EMPTY.contains(&tag)).then_some(tag);
        }
        self.open.push(open);
        true
    }

    /// What to write for an element, or nothing if only its inside stays.
    fn tag(&self, name: &str, style: &Declared) -> Option<&'static str> {
        if self.ours && matches!(name, "html" | "body") {
            return None;
        }
        if let Some((_, tag)) = KEPT.iter().find(|(from, _)| *from == name) {
            return Some(tag);
        }
        // Its style may hide what is inside, or make it readable.
        let block = [
            "details", "dialog", "fieldset", "form", "html", "legend", "summary",
        ];
        match style.all.is_empty() && style.pictures.is_empty() {
            true => None,
            false if block.contains(&name) => Some("div"),
            false => Some("span"),
        }
    }

    /// Writes where a link leads. Returns whether it leads anywhere.
    fn link(&mut self, element: &Element) -> bool {
        let Some(address) = element.get("href").and_then(address) else {
            return false;
        };
        let number = match element.get("data-link").filter(|_| self.ours) {
            Some(number) => number.to_owned(),
            None => self.made.links.len().to_string(),
        };
        self.attribute("href", &address);
        self.attribute("target", "_blank");
        self.attribute("rel", "noopener noreferrer nofollow");
        self.attribute("data-link", &number);
        self.link = Some((self.made.links.len(), String::new()));
        self.made.links.push(Link {
            address,
            text: String::new(),
        });
        true
    }

    fn leave(&mut self) {
        let Some(open) = self.open.pop() else {
            return;
        };
        if let Some(tag) = open.tag {
            self.made.html.extend(["</", tag, ">"]);
        }
        if open.link
            && let Some((number, text)) = self.link.take()
        {
            let words: Vec<_> = text.split_whitespace().collect();
            self.made.links[number].text = words.join(" ");
        }
        if !open.name.is_empty() {
            self.shown.leave(&open.name);
        }
    }

    fn text(&mut self, text: &str, look: &Look) {
        let (seen, smuggled) = text::seen(text);
        escape(&seen, &mut self.made.html);
        match look.seen() {
            true => {
                self.shown.add(&seen, look.spaces);
                if let Some((_, link)) = &mut self.link {
                    link.push_str(&seen);
                }
            }
            false => self.hidden.add(&format!("{seen} "), false),
        }
        self.smuggled.push_str(&smuggled);
    }

    fn attribute(&mut self, name: &str, value: &str) {
        self.made.html.extend([" ", name, "=\""]);
        escape(value, &mut self.made.html);
        self.made.html.push('"');
    }

    fn attributes(&mut self, element: &Element, style: &Declared) {
        for (name, fits) in ATTRIBUTES {
            if let Some(value) = element.get(name).map(str::trim).filter(|v| fits(v)) {
                self.attribute(name, value);
            }
        }
        if !style.all.is_empty() {
            let all = style.all.iter().map(|d| format!("{}:{}", d.name, d.value));
            self.attribute("style", &all.collect::<Vec<_>>().join(";"));
        }
    }

    fn picture(&mut self, element: &Element, style: &Declared, look: &Look) {
        let source = element.get("src").unwrap_or_default().trim();
        let start = source.get(..4).unwrap_or_default().to_ascii_lowercase();
        self.made.html.push_str("<img");
        let mark = |name| element.get(name).filter(|_| self.ours);
        if let Some(number) = mark("data-outside") {
            self.attribute("data-outside", number);
        } else if let Some(id) = mark("data-cid") {
            self.attribute("data-cid", id);
        } else if start == "cid:" {
            self.attribute("data-cid", &source[4..]);
        } else if start == "data" && is_picture(source) {
            self.attribute("src", source);
        } else if let Some(address) = web_address(source) {
            self.attribute("data-outside", &self.made.outside.len().to_string());
            let side = |name: &'static str| {
                let asked = style.get(name).and_then(|v| css::size(v, look.size));
                let asked = asked.or_else(|| css::size(&format!("{}px", element.get(name)?), 16.0));
                asked.map(|n| n.min(100_000.0) as u32)
            };
            let (width, height) = (side("width"), side("height"));
            let dot = width.is_some_and(|w| w <= 1) || height.is_some_and(|h| h <= 1);
            self.made.outside.push(Outside {
                address,
                width,
                height,
                hidden: dot || !look.shown(),
                alt: text::seen(element.get("alt").unwrap_or_default()).0,
                background: false,
            });
        }
        self.attributes(element, style);
        self.made.html.push('>');
    }

    fn background(&mut self, element: &Element, style: &Declared, look: &Look) {
        if let Some(number) = element.get("data-outside-background")
            && self.ours
        {
            self.attribute("data-outside-background", number);
        }
        let address = style.pictures.first().map(String::as_str);
        let address = address.or_else(|| element.get("background"));
        if let Some(address) = address.and_then(web_address) {
            let number = self.made.outside.len().to_string();
            self.attribute("data-outside-background", &number);
            self.made.outside.push(Outside {
                address,
                hidden: !look.shown(),
                background: true,
                ..Outside::default()
            });
        }
    }
}

/// Left out with everything inside.
const GONE: &[&str] = &[
    "applet", "area", "audio", "base", "canvas", "datalist", "embed", "frame", "frameset", "head",
    "iframe", "input", "link", "map", "math", "meta", "noembed", "noframes", "object", "option",
    "param", "script", "select", "source", "style", "svg", "template", "textarea", "title",
    "track", "video",
];

/// What stays, and as what. Of everything else, only what is inside stays.
const KEPT: &[(&str, &str)] = &[
    ("a", "a"),
    ("abbr", "abbr"),
    ("address", "address"),
    ("article", "div"),
    ("aside", "div"),
    ("b", "b"),
    ("bdi", "bdi"),
    ("big", "big"),
    ("blockquote", "blockquote"),
    ("body", "div"),
    ("br", "br"),
    ("caption", "caption"),
    ("center", "center"),
    ("cite", "cite"),
    ("code", "code"),
    ("col", "col"),
    ("colgroup", "colgroup"),
    ("dd", "dd"),
    ("del", "del"),
    ("dfn", "dfn"),
    ("div", "div"),
    ("dl", "dl"),
    ("dt", "dt"),
    ("em", "em"),
    ("figcaption", "div"),
    ("figure", "div"),
    ("font", "font"),
    ("footer", "div"),
    ("h1", "h1"),
    ("h2", "h2"),
    ("h3", "h3"),
    ("h4", "h4"),
    ("h5", "h5"),
    ("h6", "h6"),
    ("header", "div"),
    ("hr", "hr"),
    ("i", "i"),
    ("ins", "ins"),
    ("kbd", "kbd"),
    ("li", "li"),
    ("listing", "pre"),
    ("main", "div"),
    ("mark", "mark"),
    ("nav", "div"),
    ("ol", "ol"),
    ("p", "p"),
    ("plaintext", "pre"),
    ("pre", "pre"),
    ("q", "q"),
    ("rp", "rp"),
    ("rt", "rt"),
    ("ruby", "ruby"),
    ("s", "s"),
    ("samp", "samp"),
    ("section", "div"),
    ("small", "small"),
    ("span", "span"),
    ("strike", "strike"),
    ("strong", "strong"),
    ("sub", "sub"),
    ("sup", "sup"),
    ("table", "table"),
    ("tbody", "tbody"),
    ("td", "td"),
    ("tfoot", "tfoot"),
    ("th", "th"),
    ("thead", "thead"),
    ("time", "time"),
    ("tr", "tr"),
    ("tt", "tt"),
    ("u", "u"),
    ("ul", "ul"),
    ("var", "var"),
    ("wbr", "wbr"),
    ("xmp", "pre"),
];

/// These have no end.
const EMPTY: &[&str] = &["br", "col", "hr", "wbr"];

type Fits = fn(&str) -> bool;

const ATTRIBUTES: &[(&str, Fits)] = &[
    ("align", word),
    ("alt", |v| v.len() < 10_000),
    ("bgcolor", |v| color::read_attribute(v).is_some()),
    ("border", number),
    ("cellpadding", number),
    ("cellspacing", number),
    ("color", |v| color::read_attribute(v).is_some()),
    ("colspan", |v| v.parse().is_ok_and(|n: u32| n <= 1000)),
    ("dir", |v| {
        matches!(v.to_ascii_lowercase().as_str(), "ltr" | "rtl" | "auto")
    }),
    ("height", number),
    ("lang", word),
    ("nowrap", |_| true),
    ("rowspan", |v| v.parse().is_ok_and(|n: u32| n <= 1000)),
    ("size", |v| {
        v.trim_start_matches(['+', '-'])
            .parse()
            .is_ok_and(|n: u8| n < 8)
    }),
    ("start", |v| v.parse::<i32>().is_ok()),
    ("type", word),
    ("valign", word),
    ("value", |v| v.parse::<i32>().is_ok()),
    ("width", number),
];

fn word(value: &str) -> bool {
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '-';
    !value.is_empty() && value.len() <= 40 && value.chars().all(fine)
}

fn number(value: &str) -> bool {
    let digits = value.strip_suffix('%').unwrap_or(value);
    let digits = digits.strip_suffix("px").unwrap_or(digits);
    digits.len() <= 6 && digits.parse().is_ok_and(|n: f32| n >= 0.0)
}

/// An address a link may lead to. Browsers skip line breaks and tabs in one, so
/// `java\nscript:` is no way around this.
fn address(raw: &str) -> Option<String> {
    let clean: String = raw
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let clean = clean.trim_matches(|c: char| c.is_control() || c == ' ');
    let (scheme, rest) = clean.split_once(':')?;
    let known = ["http", "https", "mailto", "tel"];
    let known = known.iter().any(|k| scheme.eq_ignore_ascii_case(k));
    (known && !rest.is_empty() && clean.len() <= 20_000).then(|| clean.to_owned())
}

fn web_address(raw: &str) -> Option<String> {
    if let Some(rest) = raw.trim().strip_prefix("//") {
        return address(&format!("https://{rest}"));
    }
    let web = |a: &String| a.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("http"));
    address(raw).filter(web)
}

/// A picture inside the page itself. Not SVG, which is a page of its own.
fn is_picture(source: &str) -> bool {
    let Some((kind, data)) = source.split_once(',') else {
        return false;
    };
    let kinds = ["png", "jpeg", "jpg", "gif", "webp", "bmp"];
    let kind = kind.to_ascii_lowercase();
    let coded = |b: u8| b.is_ascii_alphanumeric() || b"+/=\r\n \t%".contains(&b);
    kinds
        .iter()
        .any(|k| kind == format!("data:image/{k};base64"))
        && data.bytes().all(coded)
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // The parser reads these as something else the next time.
            '\0' | '\r' => {}
            c => out.push(c),
        }
    }
}
