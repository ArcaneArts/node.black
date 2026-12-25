//! What a person would see of a piece of text.

use super::color::{self, BLACK, Color, LINK, WHITE};
use super::css::{self, Declared};
use super::tree::Element;

/// Text with less contrast than this looks like nothing. Pale text that can
/// still be made out is above it.
const FAINTEST: f32 = 1.12;
/// In pixels. Smaller than this is a dot.
const SMALLEST: f32 = 4.0;

/// How things look at one place in a page.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// Something around it is not shown at all.
    gone: bool,
    /// Hidden, but something inside may be shown again.
    invisible: bool,
    solid: f32,
    /// The size of the text, in pixels.
    pub size: f32,
    color: Color,
    behind: Color,
    /// Whether spaces and line breaks count.
    pub spaces: bool,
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
        }
    }
}

impl Look {
    /// How it looks inside an element.
    pub fn inside(mut self, element: &Element, style: &Declared) -> Self {
        let name = element.name.as_str();
        let attribute = |name| element.get(name).and_then(color::read_attribute);
        if name == "a" && element.get("href").is_some() {
            self.color = LINK;
        }
        if name == "mark" {
            (self.color, self.behind) = (BLACK, Color([1.0, 1.0, 0.0, 1.0]));
        }
        self.spaces |= matches!(name, "pre" | "listing" | "xmp" | "plaintext");
        let behind = style.get("background-color").and_then(color::read);
        if let Some(behind) = behind.or_else(|| attribute("bgcolor")) {
            self.behind = behind.over(self.behind);
        }
        let own = attribute("color").filter(|_| name == "font");
        if let Some(color) = style.get("color").and_then(color::read).or(own) {
            self.color = color;
        }
        if let Some(size) = style.get("font-size").and_then(|v| css::size(v, self.size)) {
            self.size = size;
        }
        if let Some(solid) = style.get("opacity").and_then(css::opacity) {
            self.solid *= solid;
        }
        if let Some(value) = style.get("visibility") {
            self.invisible = !value.eq_ignore_ascii_case("visible");
        }
        if let Some(value) = style.get("white-space") {
            self.spaces = value.to_ascii_lowercase().starts_with("pre");
        }
        let is = |name, value: &str| {
            style
                .get(name)
                .is_some_and(|v| v.eq_ignore_ascii_case(value))
        };
        let flat = |name| {
            style
                .get(name)
                .and_then(|v| css::size(v, self.size))
                .is_some_and(|n| n <= 2.0)
        };
        let sides = ["height", "max-height", "width", "max-width"];
        let cut = style.get("overflow").is_some() && !is("overflow", "visible");
        self.gone |= is("display", "none") || cut && sides.into_iter().any(flat);
        self
    }

    /// Whether something that is not text can be seen here.
    pub fn shown(&self) -> bool {
        !self.gone && !self.invisible && self.solid >= 0.1
    }

    /// Whether text can be seen here.
    pub fn seen(&self) -> bool {
        let Color([.., solid]) = self.color;
        self.shown()
            && self.size >= SMALLEST
            && solid * self.solid >= 0.1
            && self.color.over(self.behind).contrast(self.behind) >= FAINTEST
    }
}

impl Declared {
    /// The value of a property.
    pub fn get(&self, name: &str) -> Option<&str> {
        let mut all = self.all.iter();
        all.find(|d| d.name == name).map(|d| d.value.as_str())
    }
}
