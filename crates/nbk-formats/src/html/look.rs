//! What a person would see of a piece of text, and keeping it where they see it.

use super::color::{self, BLACK, Color, WHITE};
use super::css::{self, Declared};
use super::tree::Element;

/// Text with less contrast than this looks like nothing. Pale text that can
/// still be made out is above it.
const FAINTEST: f32 = 1.12;
/// In pixels. Smaller than this is a dot.
const SMALLEST: f32 = 4.0;
/// Where small text inside small text stops getting smaller.
const READABLE: f32 = 6.0;
/// Less solid than this cannot be seen.
const FAINT: f32 = 0.1;
/// What browsers give a link.
const LINK: Color = Color([0.0, 0.0, 0.93, 1.0]);
/// How far everything around a piece of text may push it to the side together,
/// as a part of the page.
const PUSHED: f32 = 2.0 / 3.0;
/// How far one thing may push it down, in pixels.
const LOWERED: f32 = 2_000.0;

const SIDEWAYS: &[&str] = &[
    "margin",
    "margin-left",
    "margin-right",
    "padding",
    "padding-left",
    "padding-right",
    "border",
    "border-left",
    "border-left-width",
    "border-right",
    "border-right-width",
    "border-width",
    "border-spacing",
    "text-indent",
    "letter-spacing",
    "word-spacing",
];
const DOWNWARD: &[&str] = &[
    "margin-top",
    "margin-bottom",
    "padding-top",
    "padding-bottom",
    "border-top",
    "border-top-width",
    "border-bottom",
    "border-bottom-width",
    "min-height",
    "height",
];
/// The elements that can have a `bgcolor`. The body becomes a `div`, which
/// cannot, so it is written as a style.
const COLORED: &[&str] = &["body", "table", "tbody", "td", "tfoot", "th", "thead", "tr"];
/// These grow with what is in them, whatever height they are given.
const GROWING: &[&str] = &["table", "tbody", "td", "tfoot", "th", "thead", "tr"];

/// How things look at one place in a page.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// Something around it is not shown at all.
    gone: bool,
    /// Hidden, but something inside may be shown again.
    invisible: bool,
    /// How solid it is, from 0 to 1.
    solid: f32,
    /// The size of the text, in pixels.
    pub size: f32,
    color: Color,
    behind: Color,
    /// Whether spaces and line breaks count.
    pub spaces: bool,
    /// How wide the page is, in pixels.
    page: f32,
    /// How far it was pushed to the side already.
    pushed: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            gone: false,
            invisible: false,
            solid: 1.0,
            size: 16.0,
            color: BLACK,
            behind: WHITE,
            spaces: false,
            page: 600.0,
            pushed: 0.0,
        }
    }
}

impl Look {
    /// At the top of a page this many pixels wide.
    pub fn of(page: u32) -> Self {
        Self {
            page: page as f32,
            ..Self::default()
        }
    }

    /// How it looks inside an element. Takes out of its style whatever would
    /// put text where nobody looks, or lay something over it. Then the text
    /// simply shows up.
    pub fn inside(mut self, element: &Element, style: &mut Declared) -> Self {
        let name = element.name.as_str();
        if let Some(color) = element.get("bgcolor").and_then(color::attribute)
            && COLORED.contains(&name)
            && style.get("background-color").is_none()
        {
            style.set("background-color", color);
        }
        if name == "a"
            && element.get("href").and_then(super::address).is_some()
            && style.get("color").is_none()
        {
            // The page around ours may give links another color, such as that of
            // the text. On plain paper that makes no difference. Anywhere else
            // we say which one we mean.
            match self.color == BLACK && self.behind == WHITE {
                true => self.color = LINK,
                false => style.set("color", "#0000ee"),
            }
        }
        if name == "mark" {
            // Each browser has its own yellow.
            for (property, usual) in [("background-color", "#ff0"), ("color", "#000")] {
                if style.get(property).is_none() {
                    style.set(property, usual);
                }
            }
        }
        self.spaces |= matches!(name, "pre" | "listing" | "xmp" | "plaintext");
        if let Some(behind) = style.get("background-color").and_then(color::read) {
            self.behind = behind.over(self.behind);
        }
        let own = element.get("color").filter(|_| name == "font");
        let own = own.and_then(color::attribute).and_then(|c| color::read(&c));
        if let Some(color) = style.get("color").and_then(color::read).or(own) {
            self.color = color;
        }
        let around = self.size;
        self.size = usual_size(name, element, around);
        // Some browsers make small text larger, unless its size is in pixels.
        let own = style.get("font-size").and_then(|v| css::size(v, around));
        let tiny = (self.size < READABLE && self.size < around).then_some(READABLE);
        if let Some(size) = own.or(tiny) {
            self.size = (size * 100.0).round() / 100.0;
            style.set("font-size", format!("{}px", self.size));
        }
        // Something half solid lies over what comes before it, and can cover it.
        let solid = style.take("opacity").as_deref().and_then(css::opacity);
        if solid.is_some_and(|s| s < FAINT) {
            style.set("opacity", "0");
            self.solid = 0.0;
        }
        if let Some(value) = style.get("visibility") {
            self.invisible = !value.eq_ignore_ascii_case("visible");
        }
        if let Some(value) = style.get("white-space") {
            self.spaces = value.to_ascii_lowercase().starts_with("pre");
        }
        let display = style.get("display").map(str::to_ascii_lowercase);
        let none = display.as_deref() == Some("none")
            // The brackets around a reading, for browsers that cannot show one.
            || name == "rp" && display.is_none()
            || name != "img" && self.nothing_fits(style);
        if none {
            // Said in one way, so that it is true in every browser. How large a
            // picture wants to be is still worth knowing.
            if name != "img" {
                style.all.clear();
            }
            style.set("display", "none");
        } else {
            self.keep_in_place(name, style);
        }
        self.gone |= none;
        self
    }

    /// Whether a box cuts off everything in it.
    fn nothing_fits(&self, style: &Declared) -> bool {
        let long = |name| {
            let value = style.get(name)?;
            // A share of something we do not know is not nothing.
            let share = value.ends_with('%') && css::size(value, 16.0) != Some(0.0);
            css::size(value, self.size).filter(|_| !share)
        };
        let flat = |most, least| {
            let small = |n: f32| n <= 2.0;
            long(most).is_some_and(small) && long(least).is_none_or(small)
        };
        let cuts = style.get("overflow");
        cuts.is_some_and(|v| !v.eq_ignore_ascii_case("visible"))
            && (flat("height", "min-height")
                || flat("max-height", "min-height")
                || flat("width", "min-width")
                || flat("max-width", "min-width"))
    }

    fn keep_in_place(&mut self, name: &str, style: &mut Declared) {
        for property in SIDEWAYS {
            let long = style.get(property);
            let mut long = long.map_or(0.0, |v| css::longest(v, self.size, self.page));
            if property.ends_with("-spacing") && *property != "border-spacing" {
                // Once for every letter.
                long *= 20.0;
            }
            if self.pushed + long > self.page * PUSHED {
                style.take(property);
            } else {
                self.pushed += long;
            }
        }
        for property in DOWNWARD {
            let long = style.get(property);
            if long.is_some_and(|v| css::longest(v, self.size, self.page) > LOWERED) {
                style.take(property);
            }
        }
        // Scrolled or cut off, some of it cannot be seen.
        style.take("overflow");
        if name == "img" {
            return;
        }
        // A box is as large as what is in it. Otherwise text hangs out, and
        // what comes next can cover it.
        style.take("max-height");
        if !(GROWING.contains(&name) && style.get("display").is_none())
            && let Some(height) = style.take("height")
            && !height.eq_ignore_ascii_case("auto")
        {
            style.set("min-height", height);
        }
        if style.get("width").is_some() || style.get("max-width").is_some() {
            style.set("min-width", "min-content");
        }
    }

    /// Whether something that is not text can be seen here.
    pub fn shown(&self) -> bool {
        !self.gone && !self.invisible && self.solid >= FAINT
    }

    /// Whether text can be seen here.
    pub fn seen(&self) -> bool {
        let Color([.., solid]) = self.color;
        self.shown()
            && self.size >= SMALLEST
            && solid >= FAINT
            && self.color.over(self.behind).contrast(self.behind) >= FAINTEST
    }
}

/// What browsers make of the size of text, if no style says anything.
fn usual_size(name: &str, element: &Element, around: f32) -> f32 {
    let times = match name {
        "small" | "sub" | "sup" => 1.0 / 1.2,
        "big" => 1.2,
        "h1" => 2.0,
        "h2" => 1.5,
        "h3" => 1.17,
        "h5" => 0.83,
        "h6" => 0.67,
        "rt" => 0.5,
        "font" => {
            let size = element.get("size").map(str::trim).unwrap_or_default();
            let step: Option<i32> = size.trim_start_matches('+').parse().ok();
            let step = match (step, size.starts_with(['+', '-'])) {
                (None, _) => return around,
                (Some(more), true) => 3 + more,
                (Some(step), false) => step,
            };
            let sizes = [10.0, 13.0, 16.0, 18.0, 24.0, 32.0, 48.0];
            return sizes[(step.clamp(1, 7) - 1) as usize];
        }
        _ => 1.0,
    };
    around * times
}

impl Declared {
    /// The value of a property.
    pub fn get(&self, name: &str) -> Option<&str> {
        let mut all = self.all.iter();
        all.find(|d| d.name == name).map(|d| d.value.as_str())
    }
}
