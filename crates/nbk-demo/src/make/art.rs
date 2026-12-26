//! Photographs of a harbor, painted by a formula. The same seed always gives the
//! same picture.

use jpeg_encoder::{ColorType, Encoder};

/// What is in a picture.
#[derive(Debug, Clone, Copy)]
pub struct Scene {
    /// Decides the hills, the ripples and the clouds.
    pub seed: u32,
    /// Which of the [`SKIES`].
    pub sky: usize,
    /// Where the sun is, from the left and from the top, each 0 to 1.
    pub sun: (f32, f32),
    /// How much fog there is, 0 to 1.
    pub fog: f32,
    /// Rowing boats: how far from the left, how near (1 fills the picture), and
    /// whether somebody is rowing.
    pub boats: &'static [(f32, f32, bool)],
    /// Whether there is a jetty on the left.
    pub jetty: bool,
}

type Color = [f32; 3];

/// From the top of the sky to the horizon.
const SKIES: [[Color; 3]; 6] = [
    [rgb(0x1b2440), rgb(0xb0604f), rgb(0xf3b27a)],
    [rgb(0x40607c), rgb(0x8fb0c0), rgb(0xe6e6d6)],
    [rgb(0x2a2038), rgb(0x8a4e6d), rgb(0xf0a48a)],
    [rgb(0x24505a), rgb(0x6fa89e), rgb(0xecdfb2)],
    [rgb(0x5b6070), rgb(0x9a9eac), rgb(0xd9d2c8)],
    [rgb(0x0f2747), rgb(0x3d74a6), rgb(0xf5d7a1)],
];

const fn rgb(hex: u32) -> Color {
    [
        ((hex >> 16) & 255) as f32 / 255.0,
        ((hex >> 8) & 255) as f32 / 255.0,
        (hex & 255) as f32 / 255.0,
    ]
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn times(a: Color, by: f32) -> Color {
    a.map(|c| c * by)
}

/// 0 below `a`, 1 above `b`, and smooth between them.
fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9e37_79b1)
        ^ (y as u32).wrapping_mul(0x85eb_ca77)
        ^ seed.wrapping_mul(0xc2b2_ae3d);
    n = (n ^ (n >> 15)).wrapping_mul(0x2c1b_3c6d);
    n = (n ^ (n >> 12)).wrapping_mul(0x297a_2d39);
    (n ^ (n >> 15)) as f32 / u32::MAX as f32
}

/// Smooth noise from 0 to 1.
fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (cx, cy) = (x.floor(), y.floor());
    let (fx, fy) = (step(0.0, 1.0, x - cx), step(0.0, 1.0, y - cy));
    let at = |dx: i32, dy: i32| hash(cx as i32 + dx, cy as i32 + dy, seed);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * fx;
    let low = at(0, 1) + (at(1, 1) - at(0, 1)) * fx;
    top + (low - top) * fy
}

/// Noise with finer noise on top of it.
fn rough(x: f32, y: f32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let (mut by, mut size) = (0.5, 1.0);
    for layer in 0..5 {
        sum += noise(x * size, y * size, seed + layer) * by;
        by *= 0.5;
        size *= 2.03;
    }
    sum
}

/// Where the water begins, from the top.
const HORIZON: f32 = 0.6;
/// How wide a picture is for its height.
const WIDE: f32 = 1.5;
const SUN: Color = rgb(0xfff4dc);

impl Scene {
    fn sky(&self, x: f32, y: f32) -> Color {
        let [top, middle, low] = SKIES[self.sky % SKIES.len()];
        let y = y / HORIZON;
        let mut color = match y < 0.6 {
            true => mix(top, middle, y / 0.6),
            false => mix(middle, low, (y - 0.6) / 0.4),
        };
        let cloud = rough(x * 1.6 + 7.0, y * 5.0, self.seed + 40);
        color = mix(color, mix(low, SUN, 0.35), step(0.5, 0.78, cloud) * 0.45);
        let (sx, sy) = (self.sun.0 * WIDE, self.sun.1);
        let far = ((x - sx).powi(2) + (y * HORIZON - sy).powi(2)).sqrt();
        color = mix(color, SUN, (-far * 7.0).exp() * 0.6);
        mix(color, SUN, 1.0 - step(0.030, 0.034, far))
    }

    /// The sky with the hills in front of it.
    fn land(&self, x: f32, y: f32) -> Color {
        let [top, middle, low] = SKIES[self.sky % SKIES.len()];
        let mut color = self.sky(x, y);
        for layer in 0..3_u8 {
            let near = f32::from(layer) / 2.0;
            let line = rough(x * (0.9 + near), 0.0, self.seed + u32::from(layer) * 9);
            let height = (0.24 - near * 0.10) * (0.25 + line);
            let ridge = HORIZON - height;
            let hill = mix(mix(middle, low, 0.35), times(top, 0.8), 0.3 + near * 0.6);
            let hill = mix(hill, low, self.fog * (1.0 - near * 0.5));
            color = mix(color, hill, step(ridge - 0.0012, ridge + 0.0012, y));
        }
        let mist = (1.0 - ((y - HORIZON).abs() * 9.0).min(1.0)) * (0.18 + self.fog * 0.8);
        mix(color, mix(low, SUN, 0.2), mist)
    }

    fn water(&self, x: f32, y: f32) -> Color {
        let [top, ..] = SKIES[self.sky % SKIES.len()];
        let deep = (y - HORIZON) / (1.0 - HORIZON);
        // Waves look smaller the farther away they are.
        let far = 1.0 / (deep + 0.06);
        let wave = rough(x * 5.0 * far.sqrt(), far * 7.0, self.seed + 77) - 0.5;
        let seen = HORIZON - (y - HORIZON) * 0.9 + wave * 0.10 * (0.25 + deep);
        let seen_x = x + wave * 0.05 * deep;
        let mut color = self.land(seen_x, seen.clamp(0.0, HORIZON - 0.002));
        color = mix(color, times(top, 0.75), 0.16 + deep * 0.42);
        let path = (x - self.sun.0 * WIDE).abs() / (0.03 + deep * 0.22);
        let glint = step(0.54, 0.66, rough(x * 16.0, far * 22.0, self.seed + 5));
        color = mix(color, SUN, glint * (1.0 - path).max(0.0) * 0.75);
        mix(color, rgb(0xd8d6d0), self.fog * 0.45 * (1.0 - deep))
    }

    /// A rowing boat, or its reflection. `None` where there is none.
    fn boat(&self, x: f32, y: f32) -> Option<Color> {
        let dark = times(SKIES[self.sky % SKIES.len()][0], 0.55);
        for &(at, near, rowed) in self.boats.iter().rev() {
            let sits = HORIZON + 0.05 + near * 0.26;
            let (long, high) = (near * 0.62, near * 0.115);
            let u = (x - at * WIDE) / long * 2.0;
            let mut v = (y - sits) / high;
            // Far from this boat and its oars.
            if u.abs() > 1.5 || !(-3.0..2.8).contains(&v) {
                continue;
            }
            // Below the water line it is seen upside down, and restless.
            let mirrored = v > 0.0;
            let mut u = u;
            if mirrored {
                let ripple = rough(x * 30.0, y * 90.0, self.seed + 3) - 0.5;
                u += ripple * 0.10;
                v = -v * 1.15 + ripple * 0.2;
            }
            let fade = |color: Color| match mirrored {
                true => mix(color, self.water(x, y), 0.45 + (-v).min(1.4) * 0.25),
                false => mix(color, rgb(0xd8d6d0), self.fog * 0.5 * (1.0 - near)),
            };
            // Higher at both ends, and more so at the bow.
            let rim = -0.62 - 0.55 * u.powi(2) - 0.16 * u.powi(3);
            let keel = -0.02 - 0.55 * u.abs().powi(5);
            let ends = 0.93 + 0.07 * (v / rim).clamp(0.0, 1.0);
            if u.abs() < ends && v > rim && v < keel.max(rim) {
                let down = (v - rim) / (keel - rim);
                let wood = mix(rgb(0xc98f55), rgb(0x7a4a28), down);
                let grain = noise(u * 9.0, down * 38.0, self.seed + 11);
                let mut color = mix(wood, rgb(0x5d371d), grain * 0.35);
                // The planks, and a painted line under the rim.
                let plank = (down * 5.0).fract();
                color = times(color, 1.0 - 0.38 * step(0.86, 0.97, plank));
                if down < 0.13 {
                    color = rgb(0xf0e7d2);
                }
                return Some(fade(times(color, 0.95 - 0.25 * down)));
            }
            if !rowed {
                continue;
            }
            let person = |u: f32, v: f32| {
                let head = ((u + 0.05) * long * 0.5).hypot((v + 2.55) * high) < near * 0.022;
                let lean = u + 0.08 + (v + 0.7) * 0.06;
                let body = v > -2.3 && v < rim && lean.abs() < 0.075 + (v + 2.3) * 0.025;
                head || body
            };
            if person(u, v) {
                return Some(fade(mix(
                    dark,
                    rgb(0x9c3b2e),
                    if v > -2.3 { 0.5 } else { 0.1 },
                )));
            }
            // Both oars, from the hands down to the water.
            for side in [-1.0, 1.0_f32] {
                let along = (u + 0.05) * side;
                let line = -1.35 + along * 1.05;
                let blade = along > 0.98 && along < 1.28;
                let thick = if blade { 0.13 } else { 0.035 };
                if (0.05..1.28).contains(&along) && (v - line).abs() < thick {
                    return Some(fade(mix(rgb(0xd9b27c), dark, 0.25)));
                }
            }
        }
        None
    }

    fn jetty(&self, x: f32, y: f32) -> Option<Color> {
        if !self.jetty {
            return None;
        }
        let dark = times(SKIES[self.sky % SKIES.len()][0], 0.45);
        let wood = mix(rgb(0x6b5846), dark, 0.45);
        // It comes closer toward the left, and so gets larger.
        let close = 1.0 - x / 0.62;
        if close <= 0.0 {
            return None;
        }
        let deck = HORIZON + 0.035 + close * 0.20;
        let thick = 0.008 + close * 0.030;
        if y > deck && y < deck + thick {
            let gap = (close.powf(0.6) * 34.0).fract();
            return Some(times(wood, if gap < 0.12 { 0.6 } else { 1.15 }));
        }
        let post = (close.powf(0.7) * 5.0).fract();
        let below = y > deck + thick && y < deck + thick + 0.05 + close * 0.2;
        (below && post < 0.10 + close * 0.05).then(|| times(wood, 0.7))
    }

    fn thing(&self, x: f32, y: f32) -> Option<Color> {
        self.boat(x, y).or_else(|| self.jetty(x, y))
    }

    fn behind(&self, x: f32, y: f32) -> Color {
        match y < HORIZON {
            true => self.land(x, y),
            false => self.water(x, y),
        }
    }

    /// One point, which is `size` wide. Boats have hard edges, so where one is
    /// near it is looked at in four places. Everything else is soft.
    fn point(&self, x: f32, y: f32, size: f32) -> Color {
        let places = [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)];
        let places = places.map(|(dx, dy)| (x + dx * size, y + dy * size));
        let things = places.map(|(x, y)| self.thing(x, y));
        if things.iter().all(Option::is_none) {
            return self.behind(x, y);
        }
        let mut sum = [0.0; 3];
        for (thing, (x, y)) in things.into_iter().zip(places) {
            let color = thing.unwrap_or_else(|| self.behind(x, y));
            sum = std::array::from_fn(|i| sum[i] + color[i] / 4.0);
        }
        sum
    }

    fn dot(&self, x: usize, y: usize, height: u16) -> [u8; 3] {
        let at = |n: usize| (n as f32 + 0.5) / f32::from(height);
        let color = self.point(at(x), at(y), 1.0 / f32::from(height));
        let grain = (hash(x as i32, y as i32, self.seed + 99) - 0.5) * 0.02;
        color.map(|c| ((c + grain).clamp(0.0, 1.0) * 255.0) as u8)
    }

    /// Paints a strip of it over another picture: around a place from the left,
    /// 0 to 1, and so far to both sides, where 1 is the height.
    pub fn paint_over(&self, on: &mut Picture, at: f32, far: f32) {
        let high = f32::from(on.height);
        let edge = |x: f32| ((x * high) as usize).min(usize::from(on.width));
        let strip = edge((at * WIDE - far).max(0.0))..edge(at * WIDE + far);
        for y in 0..usize::from(on.height) {
            for x in strip.clone() {
                let to = (y * usize::from(on.width) + x) * 3;
                on.rgb[to..to + 3].copy_from_slice(&self.dot(x, y, on.height));
            }
        }
    }

    /// Paints it.
    pub fn paint(&self, height: u16) -> Picture {
        let width = (f32::from(height) * WIDE) as u16;
        let (w, h) = (usize::from(width), usize::from(height));
        let mut rgb = vec![0; w * h * 3];
        let row = |y: usize, out: &mut [u8]| {
            for (x, out) in out.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                *out = self.dot(x, y, height);
            }
        };
        std::thread::scope(|scope| {
            let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(8));
            let rows = h.div_ceil(threads);
            for (part, out) in rgb.chunks_mut(rows * w * 3).enumerate() {
                scope.spawn(move || {
                    for (y, out) in out.chunks_mut(w * 3).enumerate() {
                        row(part * rows + y, out);
                    }
                });
            }
        });
        Picture { width, height, rgb }
    }
}

/// A picture that was painted.
#[derive(Clone)]
pub struct Picture {
    width: u16,
    height: u16,
    /// Red, green and blue of every point, row by row.
    rgb: Vec<u8>,
}

impl Picture {
    /// How wide and how high it is.
    pub fn size(&self) -> (u16, u16) {
        (self.width, self.height)
    }

    /// The color of one point.
    pub fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let from = (y * usize::from(self.width) + x) * 3;
        [self.rgb[from], self.rgb[from + 1], self.rgb[from + 2]]
    }

    /// The middle of it, as a square.
    pub fn middle(&self) -> Self {
        let side = self.width.min(self.height);
        let left = usize::from((self.width - side) / 2) * 3;
        let top = usize::from((self.height - side) / 2);
        let (wide, long) = (usize::from(self.width) * 3, usize::from(side) * 3);
        let rows = self.rgb.chunks(wide).skip(top).take(usize::from(side));
        Self {
            width: side,
            height: side,
            rgb: rows
                .flat_map(|row| &row[left..left + long])
                .copied()
                .collect(),
        }
    }

    /// As a photograph.
    pub fn jpeg(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let encoder = Encoder::new(&mut out, 84);
        let done = encoder.encode(&self.rgb, self.width, self.height, ColorType::Rgb);
        done.expect("memory takes every picture");
        out
    }

    /// Without any loss, and larger.
    pub fn png(&self) -> Vec<u8> {
        let row = usize::from(self.width) * 3;
        let mut raw = Vec::with_capacity(self.rgb.len() + usize::from(self.height));
        for line in self.rgb.chunks(row) {
            // Each point as the difference to its left neighbor.
            raw.push(1);
            let left = [0; 3].iter().chain(line);
            raw.extend(
                line.iter()
                    .zip(left)
                    .map(|(now, left)| now.wrapping_sub(*left)),
            );
        }
        let mut head = Vec::new();
        head.extend(u32::from(self.width).to_be_bytes());
        head.extend(u32::from(self.height).to_be_bytes());
        // 8 bits for each of three colors.
        head.extend([8, 2, 0, 0, 0]);
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        for (name, body) in [(b"IHDR", head), (b"IDAT", zlib(&raw)), (b"IEND", vec![])] {
            out.extend((body.len() as u32).to_be_bytes());
            let mut crc = flate2::Crc::new();
            crc.update(name);
            crc.update(&body);
            out.extend(name);
            out.extend(body);
            out.extend(crc.sum().to_be_bytes());
        }
        out
    }
}

/// Compresses bytes the way PNG and PDF want them.
pub fn zlib(bytes: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut to = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    to.write_all(bytes)
        .and_then(|()| to.finish())
        .expect("memory takes every byte")
}
