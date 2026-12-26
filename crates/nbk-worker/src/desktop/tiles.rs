//! What is different between two pictures of a screen, in as few bytes as it takes.
//!
//! What people do at a computer is mostly one of three things. They type, and a few
//! dots change. They scroll or move a window, and a lot changes that is only somewhere
//! else: this looks where it went, and sends the way and not the dots. Or a film plays,
//! and everything is new each time. That goes as JPEG, and is sent again without any
//! loss once it stands still. So text is always sharp.
//!
//! Why this and not what a computer has for films, with numbers, is in
//! `docs/COMPUTERS.md`.

use nbk_link::screen::{How, PARTS, Part};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How large a tile is, in dots.
const TILE: usize = 32;
/// How long a dot has to stay the same before it is sent without loss.
const STILL: Duration = Duration::from_millis(350);
/// How many bytes of that go with one picture.
const REFINE: usize = 160 << 10;
/// How many dots in a row are looked for in the picture before.
const RUN: usize = 24;
/// How many of those are looked for.
const SAMPLES: usize = 160;
/// How many of them have to have gone the same way.
const AGREE: usize = 5;
/// Nothing below this is worth a second thought, in bytes.
const SMALL: usize = 12 << 10;
/// How large one piece is at most. What is new in the middle of it waits for all.
const LARGEST: usize = 16;

/// All dots of a screen, `0x00RRGGBB` each, line by line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picture {
    /// How wide.
    pub width: usize,
    /// How high.
    pub height: usize,
    /// The dots.
    pub dots: Vec<u32>,
}

impl Picture {
    fn row(&self, x: usize, y: usize, w: usize) -> &[u32] {
        let from = y * self.width + x;
        &self.dots[from..from + w]
    }
}

/// What was told already.
#[derive(Default)]
pub struct Eye {
    before: Picture,
    /// For each tile, since when it is not as sharp as it could be.
    rough: Vec<Option<Instant>>,
}

/// A picture as what is different, and the bytes of its parts.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// In the order they have to be drawn. All that moved comes first, and is from the
    /// picture before.
    pub parts: Vec<Part>,
    /// What the parts need, one after the other.
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tile {
    Same,
    Moved,
    New,
}

/// A rectangle of tiles.
#[derive(Debug, Clone, Copy)]
struct Block {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Eye {
    /// Forgets everything, so that all of the next picture is new.
    pub fn forget(&mut self) {
        self.before = Picture::default();
    }

    /// What of the picture they have is not sharp.
    pub fn is_rough(&self) -> bool {
        self.rough.iter().any(Option::is_some)
    }

    /// Looks at the next picture. `quality` is that of a JPEG, up to 100. Nothing has
    /// parts if nothing is different.
    pub fn look(&mut self, now: Picture, quality: u8, at: Instant) -> Told {
        let (across, down) = (now.width.div_ceil(TILE), now.height.div_ceil(TILE));
        let fits = (self.before.width, self.before.height) == (now.width, now.height);
        if !fits {
            self.before = Picture::default();
            self.rough = vec![None; across * down];
        }
        let mut tiles = vec![Tile::New; across * down];
        if fits {
            for (i, tile) in tiles.iter_mut().enumerate() {
                let (x, y, w, h) = square(&now, i % across, i / across);
                if (y..y + h).all(|y| now.row(x, y, w) == self.before.row(x, y, w)) {
                    *tile = Tile::Same;
                }
            }
        }
        let mut told = Told::default();
        let changed = tiles.iter().filter(|tile| **tile == Tile::New).count();
        if fits
            && changed > 3
            && let Some(way) = shift(&self.before, &now, &tiles, across)
        {
            for (i, tile) in tiles.iter_mut().enumerate() {
                let one = square(&now, i % across, i / across);
                if *tile == Tile::New && came_from(&self.before, &now, one, way) {
                    *tile = Tile::Moved;
                }
            }
            for block in blocks(&tiles, across, Tile::Moved, usize::MAX) {
                let (x, y, w, h) = dots_of(&now, block);
                let from = How::From {
                    x: (x as i64 + way.0) as u32,
                    y: (y as i64 + way.1) as u32,
                };
                told.parts.push(part((x, y, w, h), from));
            }
            // What moved was as sharp as where it came from. Nobody follows that, so it
            // is sent once more if something near was not.
            if self.is_rough() {
                for (i, tile) in tiles.iter().enumerate() {
                    if *tile == Tile::Moved {
                        self.rough[i] = Some(at);
                    }
                }
            }
        }
        for block in blocks(&tiles, across, Tile::New, LARGEST) {
            let rough = told.add(&now, dots_of(&now, block), Some(quality));
            self.mark(block, across, rough.then_some(at));
        }
        // With what is left, what stands still gets sharp.
        let still = |since: &Option<Instant>| {
            since.is_some_and(|since| at.saturating_duration_since(since) >= STILL)
        };
        let ready: Vec<Tile> = (self.rough.iter().zip(&tiles))
            .map(|(rough, tile)| match *tile == Tile::Same && still(rough) {
                true => Tile::New,
                false => Tile::Same,
            })
            .collect();
        let before = told.bytes.len();
        for block in blocks(&ready, across, Tile::New, LARGEST) {
            if told.bytes.len() - before > REFINE || told.parts.len() >= PARTS {
                break;
            }
            told.add(&now, dots_of(&now, block), None);
            self.mark(block, across, None);
        }
        if told.parts.len() > PARTS {
            // Too many small things. All of it in a few large ones.
            told = Told::default();
            let all = vec![Tile::New; across * down];
            for block in blocks(&all, across, Tile::New, LARGEST) {
                let rough = told.add(&now, dots_of(&now, block), Some(quality));
                self.mark(block, across, rough.then_some(at));
            }
        }
        self.before = now;
        told
    }

    fn mark(&mut self, block: Block, across: usize, rough: Option<Instant>) {
        for y in block.y..block.y + block.h {
            for x in block.x..block.x + block.w {
                self.rough[y * across + x] = rough;
            }
        }
    }
}

type Rect = (usize, usize, usize, usize);

fn part((x, y, w, h): Rect, how: How) -> Part {
    Part {
        x: x as u32,
        y: y as u32,
        w: w as u32,
        h: h as u32,
        how,
    }
}

/// The dots of one tile. The last ones are smaller.
fn square(now: &Picture, x: usize, y: usize) -> Rect {
    dots_of(now, Block { x, y, w: 1, h: 1 })
}

fn dots_of(now: &Picture, block: Block) -> Rect {
    let (x, y) = (block.x * TILE, block.y * TILE);
    let w = (block.w * TILE).min(now.width - x);
    let h = (block.h * TILE).min(now.height - y);
    (x, y, w, h)
}

/// Puts tiles of a sort together to rectangles.
fn blocks(tiles: &[Tile], across: usize, wanted: Tile, largest: usize) -> Vec<Block> {
    let mut done = vec![false; tiles.len()];
    let down = tiles.len() / across.max(1);
    let mut out = Vec::new();
    for y in 0..down {
        for x in 0..across {
            let free = |done: &[bool], x: usize, y: usize| {
                let i = y * across + x;
                tiles[i] == wanted && !done[i]
            };
            if !free(&done, x, y) {
                continue;
            }
            let mut w = 1;
            while w < largest && x + w < across && free(&done, x + w, y) {
                w += 1;
            }
            let mut h = 1;
            while h < largest && y + h < down && (x..x + w).all(|x| free(&done, x, y + h)) {
                h += 1;
            }
            for y in y..y + h {
                done[y * across + x..y * across + x + w].fill(true);
            }
            out.push(Block { x, y, w, h });
        }
    }
    out
}

/// Whether a tile is what was somewhere else in the picture before.
fn came_from(before: &Picture, now: &Picture, (x, y, w, h): Rect, (dx, dy): (i64, i64)) -> bool {
    let (from_x, from_y) = (x as i64 + dx, y as i64 + dy);
    let fits = from_x >= 0
        && from_y >= 0
        && from_x as usize + w <= before.width
        && from_y as usize + h <= before.height;
    fits && (0..h).all(|line| {
        now.row(x, y + line, w) == before.row(from_x as usize, from_y as usize + line, w)
    })
}

const PRIME: u64 = 0x0000_0100_0000_01b3;

fn hash(run: &[u32]) -> u64 {
    run.iter().fold(0, |all, dot| {
        all.wrapping_mul(PRIME).wrapping_add(u64::from(*dot) + 1)
    })
}

/// Where most of what is new was in the picture before, as the way back there. Looks
/// for some short runs of dots, each of which is unlike what is around it.
fn shift(before: &Picture, now: &Picture, tiles: &[Tile], across: usize) -> Option<(i64, i64)> {
    if now.width < RUN {
        return None;
    }
    let changed: Vec<usize> = (0..tiles.len())
        .filter(|i| tiles[*i] == Tile::New)
        .collect();
    let mut wanted: HashMap<u64, Option<(usize, usize)>> = HashMap::new();
    let step = (changed.len() / SAMPLES).max(1);
    for i in changed.iter().step_by(step) {
        let (x, y, _, h) = square(now, i % across, i / across);
        let x = x.min(now.width - RUN);
        // The line of the tile with the most in it.
        let lines = (0..h).step_by(5).map(|line| {
            let run = now.row(x, y + line, RUN);
            let edges = run.windows(2).filter(|two| two[0] != two[1]).count();
            (edges, y + line)
        });
        if let Some((4.., y)) = lines.max() {
            // One that is there twice says nothing.
            let same = |old: &mut Option<(usize, usize)>| *old = None;
            let at = wanted.entry(hash(now.row(x, y, RUN)));
            at.and_modify(same).or_insert(Some((x, y)));
        }
    }
    if wanted.len() < AGREE {
        return None;
    }
    // Most of the picture has nothing to do with any of them, and this says so at once.
    let mut filter = vec![0_u64; 1024];
    for hash in wanted.keys() {
        filter[(hash >> 6) as usize % 1024] |= 1 << (hash % 64);
    }
    let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
    for i in &changed {
        let (x, y, w, h) = square(now, i % across, i / across);
        (left, top) = (left.min(x), top.min(y));
        (right, bottom) = (right.max(x + w), bottom.max(y + h));
    }
    if right - left < RUN {
        return None;
    }
    let highest = (1..RUN).fold(1_u64, |all, _| all.wrapping_mul(PRIME));
    let mut votes: HashMap<(i64, i64), usize> = HashMap::new();
    for y in top..bottom {
        let row = before.row(left, y, right - left);
        let mut now_at = hash(&row[..RUN]);
        for x in 0..=row.len() - RUN {
            if x > 0 {
                let gone = (u64::from(row[x - 1]) + 1).wrapping_mul(highest);
                let new = u64::from(row[x + RUN - 1]) + 1;
                now_at = now_at
                    .wrapping_sub(gone)
                    .wrapping_mul(PRIME)
                    .wrapping_add(new);
            }
            if filter[(now_at >> 6) as usize % 1024] & (1 << (now_at % 64)) == 0 {
                continue;
            }
            if let Some(Some((to_x, to_y))) = wanted.get(&now_at) {
                let way = ((left + x) as i64 - *to_x as i64, y as i64 - *to_y as i64);
                *votes.entry(way).or_default() += 1;
            }
        }
    }
    votes.remove(&(0, 0));
    let most = votes.into_iter().max_by_key(|(way, votes)| (*votes, *way));
    most.filter(|(_, votes)| *votes >= AGREE)
        .map(|(way, _)| way)
}

impl Told {
    /// Adds what is new in a rectangle. With a quality it may be a JPEG, and says so.
    fn add(&mut self, now: &Picture, at: Rect, quality: Option<u8>) -> bool {
        let (x, y, w, h) = at;
        let first = now.row(x, y, 1)[0];
        if (y..y + h).all(|y| now.row(x, y, w).iter().all(|dot| *dot == first)) {
            self.parts.push(part(at, How::Fill(first & 0xff_ffff)));
            return false;
        }
        let mut dots = Vec::with_capacity(w * h * 3);
        for line in y..y + h {
            for dot in now.row(x, line, w) {
                let [_, r, g, b] = dot.to_be_bytes();
                dots.extend([r, g, b]);
            }
        }
        let jpeg = |quality: u8| {
            let mut out = Vec::new();
            let encoder = jpeg_encoder::Encoder::new(&mut out, quality);
            let color = jpeg_encoder::ColorType::Rgb;
            encoder.encode(&dots, w as u16, h as u16, color).ok()?;
            Some(out)
        };
        let sharp = || png(&dots, w, h, png::ColorType::Rgb);
        let (bytes, rough) = match quality {
            None => (sharp(), false),
            Some(quality) if is_photo(now, at) => match jpeg(quality) {
                Some(jpeg) => (jpeg, true),
                None => (sharp(), false),
            },
            // Text and lines get small. What does not is a film with a frame around
            // it, or something else that is better sent quickly first.
            Some(quality) => {
                let sharp = sharp();
                let large = sharp.len() > SMALL && sharp.len() > w * h / 2;
                match large.then(|| jpeg(quality)).flatten() {
                    Some(jpeg) if jpeg.len() * 2 < sharp.len() => (jpeg, true),
                    _ => (sharp, false),
                }
            }
        };
        let how = if rough { How::Jpeg } else { How::Png };
        self.parts.push(part(at, how(bytes.len() as u32)));
        self.bytes.extend(bytes);
        rough
    }
}

/// The same with fewer dots, if there are very many. Each is the middle of some.
pub(super) fn shrink(picture: &Picture) -> Picture {
    let by = nbk_link::screen::shrinks(picture.width as u32) as usize;
    let (width, height) = (picture.width / by, picture.height / by);
    if by == 1 || width == 0 || height == 0 {
        return picture.clone();
    }
    let mut dots = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0_u32; 3];
            for line in 0..by {
                for dot in picture.row(x * by, y * by + line, by) {
                    let [_, parts @ ..] = dot.to_be_bytes();
                    sum.iter_mut()
                        .zip(parts)
                        .for_each(|(sum, one)| *sum += u32::from(one));
                }
            }
            let [r, g, b] = sum.map(|sum| (sum / (by * by) as u32) as u8);
            dots.push(u32::from_be_bytes([0, r, g, b]));
        }
    }
    Picture {
        width,
        height,
        dots,
    }
}

/// All of it as one PNG.
pub(super) fn whole(picture: &Picture) -> Vec<u8> {
    let dots = picture.dots.iter().flat_map(|dot| {
        let [_, r, g, b] = dot.to_be_bytes();
        [r, g, b]
    });
    let dots: Vec<u8> = dots.collect();
    png(&dots, picture.width, picture.height, png::ColorType::Rgb)
}

pub(super) fn png(dots: &[u8], w: usize, h: usize, color: png::ColorType) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w as u32, h as u32);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    // Writing into memory does not fail, and what is drawn is as large as it says.
    if let Ok(mut writer) = encoder.write_header() {
        let _ = writer.write_image_data(dots);
        let _ = writer.finish();
    }
    out
}

/// Whether something is a photograph or a film, and not text or lines: hardly any dot
/// is the same as the one next to it.
fn is_photo(now: &Picture, (x, y, w, h): Rect) -> bool {
    let (mut all, mut same) = (0, 0);
    for line in (y..y + h).step_by(3) {
        for two in now.row(x, line, w).windows(2) {
            all += 1;
            same += usize::from(two[0] == two[1]);
        }
    }
    all > 0 && same * 100 < all * 45
}

/// Draws what was told, the way a browser does.
#[cfg(test)]
pub(super) fn draw(screen: &mut Picture, told: &Told) {
    let before = screen.clone();
    let mut bytes = &told.bytes[..];
    for part in &told.parts {
        let (x, y) = (part.x as usize, part.y as usize);
        let (w, h) = (part.w as usize, part.h as usize);
        let mut set = |dx: usize, dy: usize, dot: u32| {
            screen.dots[(y + dy) * screen.width + x + dx] = dot;
        };
        match part.how {
            How::From {
                x: from_x,
                y: from_y,
            } => {
                for dy in 0..h {
                    let row = before.row(from_x as usize, from_y as usize + dy, w);
                    row.iter()
                        .enumerate()
                        .for_each(|(dx, dot)| set(dx, dy, *dot));
                }
            }
            How::Fill(dot) => {
                (0..h).for_each(|dy| (0..w).for_each(|dx| set(dx, dy, dot)));
            }
            How::Png(long) | How::Jpeg(long) => {
                let (one, rest) = bytes.split_at(long as usize);
                bytes = rest;
                let image = image::load_from_memory(one).unwrap().to_rgb8();
                assert_eq!(image.dimensions(), (part.w, part.h));
                for (dx, dy, dot) in image.enumerate_pixels() {
                    let [r, g, b] = dot.0;
                    set(dx as usize, dy as usize, u32::from_be_bytes([0, r, g, b]));
                }
            }
        }
    }
    assert!(bytes.is_empty());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something like lines of text on white: the same letters again and again.
    fn page(width: usize, height: usize, from: usize) -> Picture {
        let mut dots = vec![0xff_ffff; width * height];
        for y in 0..height {
            let (line, high) = ((y + from) / 16, (y + from) % 16);
            for x in 20..width.saturating_sub(20) {
                let place = (x / 7).wrapping_mul(2_654_435_761) ^ line.wrapping_mul(40_503);
                let letter = (place >> 7) % 27;
                let ink = letter.wrapping_mul(2_654_435_761) >> ((x % 7) + (high / 2) * 3) & 3;
                if letter > 0 && high < 10 && x % 7 < 6 && ink == 0 {
                    dots[y * width + x] = 0x22_2222;
                }
            }
        }
        Picture {
            width,
            height,
            dots,
        }
    }

    fn noise(width: usize, height: usize, mut seed: u32) -> Picture {
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) & 0xff_ffff
        };
        let dots = (0..width * height).map(|_| next()).collect();
        Picture {
            width,
            height,
            dots,
        }
    }

    #[test]
    fn what_is_told_draws_the_same_picture() {
        let (mut eye, at) = (Eye::default(), Instant::now());
        let mut screen = page(700, 500, 0);
        screen.dots.fill(0);
        // The first one is all new, and not a dot is lost.
        let one = page(700, 500, 0);
        draw(&mut screen, &eye.look(one.clone(), 60, at));
        assert_eq!(screen, one);
        assert_eq!(eye.look(one.clone(), 60, at), Told::default());

        // A letter.
        let mut two = one.clone();
        two.dots[300 * 700 + 200] = 0xff_0000;
        let told = eye.look(two.clone(), 60, at);
        assert_eq!(told.parts.len(), 1);
        assert!(told.bytes.len() < 1500, "{}", told.bytes.len());
        draw(&mut screen, &told);
        assert_eq!(screen, two);

        // Scrolled by a number that fits nothing: nearly all of it only moved.
        let three = page(700, 500, 37);
        let told = eye.look(three.clone(), 60, at);
        let moved = told
            .parts
            .iter()
            .filter(|part| matches!(part.how, How::From { .. }));
        assert!(moved.map(|part| part.w * part.h).sum::<u32>() > 700 * 400);
        draw(&mut screen, &told);
        assert!(screen == three);
    }

    #[test]
    fn a_large_picture_gets_smaller_and_places_still_fit() {
        let small = page(1900, 40, 0);
        assert_eq!(shrink(&small), small);
        let mut large = page(5120, 90, 0);
        large.dots.fill(0x10_20_30);
        let less = shrink(&large);
        assert_eq!((less.width, less.height), (5120 / 3, 30));
        assert!(less.dots.iter().all(|dot| *dot == 0x10_20_30));
        let png = image::load_from_memory(&whole(&less)).unwrap();
        assert_eq!((png.width(), png.height()), (5120 / 3, 30));
    }

    #[test]
    fn a_window_that_is_moved_costs_little() {
        let window = page(400, 300, 0);
        let with = |left: usize, top: usize| {
            let mut dots: Vec<u32> = (0..900 * 700).map(|i| (i % 900 / 3) as u32).collect();
            for y in 0..300 {
                let to = (top + y) * 900 + left;
                dots[to..to + 400].copy_from_slice(window.row(0, y, 400));
            }
            Picture {
                width: 900,
                height: 700,
                dots,
            }
        };
        let (mut eye, at) = (Eye::default(), Instant::now());
        let mut screen = with(100, 100);
        let whole = eye.look(screen.clone(), 60, at).bytes.len();
        let now = with(131, 117);
        let told = eye.look(now.clone(), 60, at);
        draw(&mut screen, &told);
        assert!(screen == now);
        assert!(
            told.bytes.len() * 2 < whole,
            "{} of {whole}",
            told.bytes.len()
        );
    }

    #[test]
    fn a_film_is_rough_until_it_stands_still() {
        let (mut eye, at) = (Eye::default(), Instant::now());
        let mut screen = noise(640, 480, 1);
        eye.look(screen.clone(), 50, at);
        let still = noise(640, 480, 2);
        let told = eye.look(still.clone(), 50, at);
        assert!(
            told.parts
                .iter()
                .all(|part| matches!(part.how, How::Jpeg(_)))
        );
        draw(&mut screen, &told);
        assert!(screen != still && eye.is_rough());
        // Too early.
        assert_eq!(eye.look(still.clone(), 50, at + STILL / 2), Told::default());
        // A bit with each picture, so that nothing else has to wait for all of it.
        let mut rounds = 0;
        while eye.is_rough() {
            let told = eye.look(still.clone(), 50, at + STILL * 2);
            assert!(told.bytes.len() < REFINE + 1_000_000);
            draw(&mut screen, &told);
            rounds += 1;
        }
        assert!(rounds > 1 && screen == still);
    }

    #[test]
    fn odd_sizes_and_many_small_changes_fit() {
        let at = Instant::now();
        for (width, height) in [(1, 1), (7, 900), (33, 31), (1366, 768)] {
            let mut eye = Eye::default();
            let one = noise(width, height, 3);
            let mut screen = one.clone();
            screen.dots.fill(0);
            let told = eye.look(one, 90, at);
            assert!(told.parts.len() <= PARTS);
            draw(&mut screen, &told);
            // Every second tile is different, which is the worst there is.
            let mut now = eye.before.clone();
            for y in 0..height {
                for x in 0..width {
                    if (x / TILE + y / TILE).is_multiple_of(2) {
                        now.dots[y * width + x] ^= 0x10_1010;
                    }
                }
            }
            assert!(eye.look(now, 90, at).parts.len() <= PARTS);
        }
    }
}
