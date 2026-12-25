//! A short film: somebody rows past. It is H.264 in an MP4, which every browser
//! and phone plays.
//!
//! A real encoder is a large thing. This one stores blocks of 16 by 16 points as
//! they are, which the format allows, and leaves out every block that did not
//! change. So it only fits a picture where little moves.

use super::art::{Picture, Scene};

/// Pictures a second.
const RATE: usize = 10;
const PICTURES: usize = 12 * RATE;
/// A whole picture this often, so one can jump ahead.
const WHOLE: usize = 2 * RATE;
/// Both can be divided by 16.
const HEIGHT: u16 = 192;
const BLOCK: usize = 16;

/// Where the boat is in every picture.
static WAY: [[(f32, f32, bool); 1]; PICTURES] = {
    let mut way = [[(0.0, 0.42, true)]; PICTURES];
    let mut n = 0;
    while n < PICTURES {
        way[n][0].0 = 0.14 + 0.72 * n as f32 / PICTURES as f32;
        n += 1;
    }
    way
};

/// Writes single bits, and numbers the way the format wants them.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    /// How many bits of the last byte are used, from 1 to 8.
    used: u8,
}

impl Bits {
    fn bit(&mut self, on: bool) {
        if self.used.is_multiple_of(8) {
            self.bytes.push(0);
            self.used = 0;
        }
        if let Some(last) = self.bytes.last_mut() {
            *last |= u8::from(on) << (7 - self.used);
        }
        self.used += 1;
    }
    fn bits(&mut self, value: u32, count: u32) {
        (0..count).rev().for_each(|n| self.bit(value >> n & 1 == 1));
    }
    /// Small numbers take few bits: as many zeros as there are bits after the
    /// first one.
    fn number(&mut self, value: u32) {
        let long = 32 - (value + 1).leading_zeros();
        self.bits(0, long - 1);
        self.bits(value + 1, long);
    }
    fn numbers(&mut self, values: &[u32]) {
        values.iter().for_each(|value| self.number(*value));
    }
    /// Goes on with the next whole byte.
    fn align(&mut self) {
        self.used = 8;
    }
    /// One part of the film. Three bytes that could be taken for the start of the
    /// next one are kept apart.
    fn part(mut self, kind: u8) -> Vec<u8> {
        self.bit(true);
        let mut out = vec![kind];
        let mut zeros = 0;
        for byte in self.bytes {
            if zeros == 2 && byte < 4 {
                out.push(3);
                zeros = 0;
            }
            zeros = if byte == 0 { zeros + 1 } else { 0 };
            out.push(byte);
        }
        out
    }
}

/// A block: how bright each point is, and two colors for every four of them.
type Block = [u8; BLOCK * BLOCK * 3 / 2];

fn blocks(picture: &Picture) -> Vec<Block> {
    let (wide, high) = picture.size();
    let (wide, high) = (usize::from(wide) / BLOCK, usize::from(high) / BLOCK);
    let one = |n: usize| {
        let (left, top) = (n % wide * BLOCK, n / wide * BLOCK);
        let mut out = [0; BLOCK * BLOCK * 3 / 2];
        let (light, colors) = out.split_at_mut(BLOCK * BLOCK);
        let mix = |[r, g, b]: [f32; 3], [x, y, z]: [f32; 3], from: f32| {
            (from + (r * x + g * y + b * z) / 255.0).round() as u8
        };
        for (n, light) in light.iter_mut().enumerate() {
            let at = picture.at(left + n % BLOCK, top + n / BLOCK);
            *light = mix(at.map(f32::from), [65.481, 128.553, 24.966], 16.0);
        }
        let half = BLOCK / 2;
        for n in 0..half * half {
            let (x, y) = (left + n % half * 2, top + n / half * 2);
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)];
            let mut color = [0.0; 3];
            for at in four.map(|(dx, dy)| picture.at(x + dx, y + dy)) {
                color = std::array::from_fn(|i| color[i] + f32::from(at[i]) / 4.0);
            }
            colors[n] = mix(color, [-37.797, -74.203, 112.0], 128.0);
            colors[n + half * half] = mix(color, [112.0, -93.786, -18.214], 128.0);
        }
        out
    };
    (0..wide * high).map(one).collect()
}

/// A picture as it is stored. With one `before` it, only what is different.
fn picture(n: usize, now: &[Block], before: Option<&[Block]>) -> Vec<u8> {
    let since = (n % WHOLE) as u32;
    let mut out = Bits::default();
    // It starts at the first block, and what kind it is.
    out.numbers(&[0, if before.is_some() { 5 } else { 7 }, 0]);
    out.bits(since % 16, 4);
    match before {
        // The same settings as always, and the picture before to compare with.
        Some(_) => out.bits(0, 3),
        None => {
            out.number((n / WHOLE % 2) as u32);
            out.bits(0, 2);
        }
    }
    // Nothing is made coarser, and no edges are made softer.
    out.numbers(&[0, 1]);
    let mut same = 0;
    for (n, block) in now.iter().enumerate() {
        if let Some(before) = before {
            if before[n] == *block {
                same += 1;
                continue;
            }
            out.number(same);
            same = 0;
        }
        // Points as they are.
        out.number(if before.is_some() { 30 } else { 25 });
        out.align();
        out.bytes.extend(block);
    }
    if same > 0 {
        out.number(same);
    }
    out.part(if before.is_some() { 0x41 } else { 0x65 })
}

/// How large the film is, and how it is stored.
fn about(blocks_wide: u32, blocks_high: u32) -> (Vec<u8>, Vec<u8>) {
    let mut size = Bits::default();
    // The simplest kind there is, for up to 1280 by 720.
    size.bits(0x42_c0_1f, 24);
    size.numbers(&[0, 0, 2, 1]);
    size.bit(false);
    size.numbers(&[blocks_wide - 1, blocks_high - 1]);
    size.bits(0b1100, 4);
    let mut way = Bits::default();
    way.numbers(&[0, 0]);
    way.bits(0, 2);
    way.numbers(&[0, 0, 0]);
    way.bits(0, 3);
    way.numbers(&[0, 0, 0]);
    way.bits(0b100, 3);
    (size.part(0x67), way.part(0x68))
}

/// One box of an MP4. Everything in it is in one.
fn pack(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let size = 8 + parts.iter().map(|part| part.len()).sum::<usize>();
    let mut out = (size as u32).to_be_bytes().to_vec();
    out.extend(name);
    parts.iter().for_each(|part| out.extend(*part));
    out
}

fn numbers(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|n| n.to_be_bytes()).collect()
}

/// Nothing is turned or made larger.
const STRAIGHT: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];

/// Somebody rows past in the evening.
pub fn rowing_past() -> Vec<u8> {
    let scene = |n: usize| Scene {
        seed: 14,
        sky: 0,
        sun: (0.36, 0.50),
        fog: 0.0,
        boats: &WAY[n],
        jetty: false,
    };
    let empty = Scene {
        boats: &[],
        ..scene(0)
    }
    .paint(HEIGHT);
    let mut before: Vec<Block> = Vec::new();
    let mut film = Vec::new();
    for (n, way) in WAY.iter().enumerate() {
        let mut now = empty.clone();
        let (at, near, _) = way[0];
        // The boat with its oars, and a little on both sides.
        scene(n).paint_over(&mut now, at, near * 0.5);
        let now = blocks(&now);
        let whole = n % WHOLE == 0;
        film.push(picture(n, &now, (!whole).then_some(&before)));
        before = now;
    }
    let (wide, high) = empty.size();
    mp4(u32::from(wide), u32::from(high), &film)
}

fn mp4(wide: u32, high: u32, film: &[Vec<u8>]) -> Vec<u8> {
    let count = film.len() as u32;
    let each = 1000 / RATE as u32;
    let long = count * each;
    let (size, way) = about(wide / 16, high / 16);
    let mut how = vec![1, size[1], size[2], size[3], 0xff, 0xe1];
    how.extend((size.len() as u16).to_be_bytes());
    how.extend(&size);
    how.push(1);
    how.extend((way.len() as u16).to_be_bytes());
    how.extend(&way);
    let mut look = numbers(&[0, 1, 0, 0, 0, 0, wide << 16 | high]);
    look.extend(numbers(&[0x48_0000, 0x48_0000, 0]));
    // One picture at a time, no name, and 24 bits of color.
    look.extend([0, 1]);
    look.extend([0; 32]);
    look.extend([0, 24, 0xff, 0xff]);
    let look = pack(b"avc1", &[&look, &pack(b"avcC", &[&how])]);

    let wholes: Vec<u32> = (0..count).step_by(WHOLE).map(|n| n + 1).collect();
    let sizes: Vec<u32> = film.iter().map(|one| one.len() as u32 + 4).collect();
    let film: Vec<u8> = film
        .iter()
        .flat_map(|one| [&(one.len() as u32).to_be_bytes(), one.as_slice()].concat())
        .collect();
    let front = pack(b"ftyp", &[b"isom\0\0\x02\0isomiso2avc1mp41"]);
    // Everything about the film comes first, so it plays while it arrives. Where
    // the film starts depends on how long that is, which is always the same.
    let front = |starts: u32| {
        let list = |name, head: &[u32], all: &[u32]| {
            pack(name, &[&numbers(&[0]), &numbers(head), &numbers(all)])
        };
        let table = pack(
            b"stbl",
            &[
                &pack(b"stsd", &[&numbers(&[0, 1]), &look]),
                &list(b"stts", &[1], &[count, each]),
                &list(b"stss", &[wholes.len() as u32], &wholes),
                &list(b"stsc", &[1], &[1, count, 1]),
                &list(b"stsz", &[0, count], &sizes),
                &list(b"stco", &[1], &[starts]),
            ],
        );
        let here = pack(b"url ", &[&numbers(&[1])]);
        let here = pack(b"dref", &[&numbers(&[0, 1]), &here]);
        let what = pack(
            b"minf",
            &[
                &pack(b"vmhd", &[&numbers(&[1, 0, 0])]),
                &pack(b"dinf", &[&here]),
                &table,
            ],
        );
        let media = pack(
            b"mdia",
            &[
                // The language is not known.
                &pack(b"mdhd", &[&numbers(&[0, 0, 0, 1000, long, 0x55c4_0000])]),
                &pack(b"hdlr", &[&numbers(&[0, 0]), b"vide", &[0; 12], b"film\0"]),
                &what,
            ],
        );
        let mut track = numbers(&[7, 0, 0, 1, 0, long, 0, 0, 0, 0]);
        track.extend(numbers(&STRAIGHT));
        track.extend(numbers(&[wide << 16, high << 16]));
        let mut all = numbers(&[0, 0, 0, 1000, long, 0x10000, 0x100_0000, 0, 0]);
        all.extend(numbers(&STRAIGHT));
        all.extend(numbers(&[0, 0, 0, 0, 0, 0, 2]));
        let track = pack(b"trak", &[&pack(b"tkhd", &[&track]), &media]);
        let about = pack(b"moov", &[&pack(b"mvhd", &[&all]), &track]);
        [front.clone(), about].concat()
    };
    let starts = front(0).len() as u32 + 8;
    [front(starts), pack(b"mdat", &[&film])].concat()
}
