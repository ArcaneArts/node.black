//! Colors, as far as needed to tell whether text can be seen.

use super::css::number;

/// Red, green, blue and how solid it is, each from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color(pub [f32; 4]);

pub const WHITE: Color = Color([1.0; 4]);
pub const BLACK: Color = Color([0.0, 0.0, 0.0, 1.0]);

impl Color {
    /// This color on top of another.
    pub fn over(self, under: Self) -> Self {
        let Self([r, g, b, a]) = self;
        let mix = |top: f32, below: f32| top * a + below * (1.0 - a);
        Self([
            mix(r, under.0[0]),
            mix(g, under.0[1]),
            mix(b, under.0[2]),
            1.0,
        ])
    }
    /// How well one can be read on the other, from 1 to 21. The formula of the
    /// web accessibility guidelines.
    pub fn contrast(self, other: Self) -> f32 {
        let light = |Self([r, g, b, _]): Self| {
            let part = |c: f32| match c <= 0.04045 {
                true => c / 12.92,
                false => ((c + 0.055) / 1.055).powf(2.4),
            };
            0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b)
        };
        let (a, b) = (light(self), light(other));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

/// Reads a color, or `None` if a browser would ignore it.
pub fn read(text: &str) -> Option<Color> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(hex) = text.strip_prefix('#') {
        return from_hex(hex);
    }
    if text == "transparent" {
        return Some(Color([0.0; 4]));
    }
    if let Some((kind, rest)) = text.split_once('(') {
        return from_numbers(kind, rest.strip_suffix(')')?);
    }
    let mut names = NAMES.split_ascii_whitespace();
    let mut hex = names.by_ref().skip_while(|n| *n != text).skip(1);
    from_hex(hex.next()?)
}

/// A color the way we write it. Names and `#` stay. Everything else is written
/// anew, so that a browser sees the color we saw, even where it would have
/// understood something else or nothing.
pub fn words(text: &str) -> Option<String> {
    let color = read(text)?;
    if !text.contains('(') {
        return Some(text.trim().to_owned());
    }
    let [r, g, b, solid] = color.0;
    let part = |c: f32| (c * 255.0).round() as u8;
    let solid = (solid * 1000.0).round() / 1000.0;
    Some(format!("rgba({},{},{},{solid})", part(r), part(g), part(b)))
}

/// The color in an old attribute such as `bgcolor`, as a style would have it.
/// Browsers make something of any text here, `hsl(0,0%,100%)` is nearly black,
/// so only what means the same in both is taken.
pub fn attribute(text: &str) -> Option<String> {
    let text = text.trim();
    let hex = text.strip_prefix('#').unwrap_or(text);
    let digits = hex.bytes().all(|b| b.is_ascii_hexdigit());
    match (digits, hex.len()) {
        (true, 6) => Some(format!("#{hex}")),
        (true, 3) if hex != text => Some(text.to_owned()),
        _ => {
            let name = text.bytes().all(|b| b.is_ascii_alphabetic()) && read(text).is_some();
            (name && !text.eq_ignore_ascii_case("transparent")).then(|| text.to_owned())
        }
    }
}

fn from_hex(hex: &str) -> Option<Color> {
    let digits: Option<Vec<u32>> = hex.chars().map(|c| c.to_digit(16)).collect();
    let digits = digits?;
    let mut out = [1.0; 4];
    match digits.len() {
        3 | 4 => digits
            .iter()
            .zip(&mut out)
            .for_each(|(d, o)| *o = *d as f32 / 15.0),
        6 | 8 => {
            let pairs = digits.chunks(2).map(|p| (p[0] * 16 + p[1]) as f32 / 255.0);
            pairs.zip(&mut out).for_each(|(d, o)| *o = d);
        }
        _ => return None,
    }
    Some(Color(out))
}

fn from_numbers(kind: &str, inside: &str) -> Option<Color> {
    let parts = inside.split([',', ' ', '/']).filter(|p| !p.is_empty());
    let parts: Vec<&str> = parts.collect();
    if !matches!(parts.len(), 3 | 4) {
        return None;
    }
    let share = |text: &str, whole: f32| match text.strip_suffix('%') {
        Some(share) => number(share).map(|n| n / 100.0),
        None => number(text).map(|n| n / whole),
    };
    let solid = parts.get(3).map_or(Some(1.0), |a| share(a, 1.0))?;
    let [r, g, b] = match kind.trim() {
        "rgb" | "rgba" => [
            share(parts[0], 255.0)?,
            share(parts[1], 255.0)?,
            share(parts[2], 255.0)?,
        ],
        "hsl" | "hsla" => {
            let turn = number(parts[0].strip_suffix("deg").unwrap_or(parts[0]))?;
            let (full, light) = (share(parts[1], 100.0)?, share(parts[2], 100.0)?);
            let (full, light) = (full.clamp(0.0, 1.0), light.clamp(0.0, 1.0));
            let one = |n: f32| {
                let k = (n + turn.rem_euclid(360.0) / 30.0) % 12.0;
                let a = full * light.min(1.0 - light);
                light - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
            };
            [one(0.0), one(8.0), one(4.0)]
        }
        _ => return None,
    };
    let all = [r, g, b, solid];
    let real = all.iter().all(|c| c.is_finite());
    real.then(|| Color(all.map(|c| c.clamp(0.0, 1.0))))
}

/// Every name CSS has.
const NAMES: &str = "aliceblue f0f8ff antiquewhite faebd7 aqua 00ffff aquamarine 7fffd4 \
azure f0ffff beige f5f5dc bisque ffe4c4 black 000000 blanchedalmond ffebcd blue 0000ff \
blueviolet 8a2be2 brown a52a2a burlywood deb887 cadetblue 5f9ea0 chartreuse 7fff00 \
chocolate d2691e coral ff7f50 cornflowerblue 6495ed cornsilk fff8dc crimson dc143c \
cyan 00ffff darkblue 00008b darkcyan 008b8b darkgoldenrod b8860b darkgray a9a9a9 \
darkgreen 006400 darkgrey a9a9a9 darkkhaki bdb76b darkmagenta 8b008b darkolivegreen 556b2f \
darkorange ff8c00 darkorchid 9932cc darkred 8b0000 darksalmon e9967a darkseagreen 8fbc8f \
darkslateblue 483d8b darkslategray 2f4f4f darkslategrey 2f4f4f darkturquoise 00ced1 \
darkviolet 9400d3 deeppink ff1493 deepskyblue 00bfff dimgray 696969 dimgrey 696969 \
dodgerblue 1e90ff firebrick b22222 floralwhite fffaf0 forestgreen 228b22 fuchsia ff00ff \
gainsboro dcdcdc ghostwhite f8f8ff gold ffd700 goldenrod daa520 gray 808080 green 008000 \
greenyellow adff2f grey 808080 honeydew f0fff0 hotpink ff69b4 indianred cd5c5c \
indigo 4b0082 ivory fffff0 khaki f0e68c lavender e6e6fa lavenderblush fff0f5 \
lawngreen 7cfc00 lemonchiffon fffacd lightblue add8e6 lightcoral f08080 lightcyan e0ffff \
lightgoldenrodyellow fafad2 lightgray d3d3d3 lightgreen 90ee90 lightgrey d3d3d3 \
lightpink ffb6c1 lightsalmon ffa07a lightseagreen 20b2aa lightskyblue 87cefa \
lightslategray 778899 lightslategrey 778899 lightsteelblue b0c4de lightyellow ffffe0 \
lime 00ff00 limegreen 32cd32 linen faf0e6 magenta ff00ff maroon 800000 \
mediumaquamarine 66cdaa mediumblue 0000cd mediumorchid ba55d3 mediumpurple 9370db \
mediumseagreen 3cb371 mediumslateblue 7b68ee mediumspringgreen 00fa9a mediumturquoise 48d1cc \
mediumvioletred c71585 midnightblue 191970 mintcream f5fffa mistyrose ffe4e1 \
moccasin ffe4b5 navajowhite ffdead navy 000080 oldlace fdf5e6 olive 808000 \
olivedrab 6b8e23 orange ffa500 orangered ff4500 orchid da70d6 palegoldenrod eee8aa \
palegreen 98fb98 paleturquoise afeeee palevioletred db7093 papayawhip ffefd5 \
peachpuff ffdab9 peru cd853f pink ffc0cb plum dda0dd powderblue b0e0e6 purple 800080 \
rebeccapurple 663399 red ff0000 rosybrown bc8f8f royalblue 4169e1 saddlebrown 8b4513 \
salmon fa8072 sandybrown f4a460 seagreen 2e8b57 seashell fff5ee sienna a0522d \
silver c0c0c0 skyblue 87ceeb slateblue 6a5acd slategray 708090 slategrey 708090 \
snow fffafa springgreen 00ff7f steelblue 4682b4 tan d2b48c teal 008080 thistle d8bfd8 \
tomato ff6347 turquoise 40e0d0 violet ee82ee wheat f5deb3 white ffffff whitesmoke f5f5f5 \
yellow ffff00 yellowgreen 9acd32";
