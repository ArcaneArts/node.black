//! The letters on the bow, as a font. Each is made of small squares, five wide
//! and seven high, the way a stencil is cut.

use std::collections::BTreeMap;

/// Each letter, and its seven rows. `#` is a square.
const LETTERS: &str = "\
A .###. #...# #...# ##### #...# #...# #...#
B ####. #...# #...# ####. #...# #...# ####.
C .#### #.... #.... #.... #.... #.... .####
D ####. #...# #...# #...# #...# #...# ####.
E ##### #.... #.... ####. #.... #.... #####
F ##### #.... #.... ####. #.... #.... #....
G .#### #.... #.... #..## #...# #...# .###.
H #...# #...# #...# ##### #...# #...# #...#
I ##### ..#.. ..#.. ..#.. ..#.. ..#.. #####
J ..### ...#. ...#. ...#. ...#. #..#. .##..
K #...# #..#. #.#.. ##... #.#.. #..#. #...#
L #.... #.... #.... #.... #.... #.... #####
M #...# ##.## #.#.# #.#.# #...# #...# #...#
N #...# ##..# #.#.# #..## #...# #...# #...#
O .###. #...# #...# #...# #...# #...# .###.
P ####. #...# #...# ####. #.... #.... #....
Q .###. #...# #...# #...# #.#.# #..#. .##.#
R ####. #...# #...# ####. #.#.. #..#. #...#
S .#### #.... #.... .###. ....# ....# ####.
T ##### ..#.. ..#.. ..#.. ..#.. ..#.. ..#..
U #...# #...# #...# #...# #...# #...# .###.
V #...# #...# #...# #...# #...# .#.#. ..#..
W #...# #...# #...# #.#.# #.#.# ##.## #...#
X #...# #...# .#.#. ..#.. .#.#. #...# #...#
Y #...# #...# .#.#. ..#.. ..#.. ..#.. ..#..
Z ##### ....# ...#. ..#.. .#... #.... #####
Ä #...# ..... .###. #...# ##### #...# #...#
Ö #...# ..... .###. #...# #...# #...# .###.
Ü #...# ..... #...# #...# #...# #...# .###.
0 .###. #...# #..## #.#.# ##..# #...# .###.
1 ..#.. .##.. ..#.. ..#.. ..#.. ..#.. .###.
2 .###. #...# ....# ..##. .#... #.... #####
3 ####. ....# ....# .###. ....# ....# ####.
4 ...#. ..##. .#.#. #..#. ##### ...#. ...#.
5 ##### #.... ####. ....# ....# #...# .###.
6 .###. #.... #.... ####. #...# #...# .###.
7 ##### ....# ...#. ..#.. ..#.. ..#.. ..#..
8 .###. #...# #...# .###. #...# #...# .###.
9 .###. #...# #...# .#### ....# ....# .###.
. ..... ..... ..... ..... ..... ..... ..#..
, ..... ..... ..... ..... ..... ..#.. .#...
: ..... ..#.. ..... ..... ..... ..#.. .....
; ..... ..#.. ..... ..... ..#.. .#... .....
! ..#.. ..#.. ..#.. ..#.. ..#.. ..... ..#..
? .###. #...# ....# ..##. ..#.. ..... ..#..
' ..#.. ..#.. ..... ..... ..... ..... .....
- ..... ..... ..... ##### ..... ..... .....
+ ..... ..#.. ..#.. ##### ..#.. ..#.. .....
/ ....# ....# ...#. ..#.. .#... #.... #....
( ...#. ..#.. .#... .#... .#... ..#.. ...#.
) .#... ..#.. ...#. ...#. ...#. ..#.. .#...
& .##.. #..#. #.#.. .#... #.#.# #..#. .##.#
€ ..### .#... ####. .#... ####. .#... ..###";

const NAME: &str = "Tidewater Bow";
/// A letter is this high, in the units everything is measured in.
const FULL: i16 = 1000;
/// From one square to the next, and how large one is.
const STEP: i16 = 110;
const SQUARE: i16 = 98;
/// From one letter to the next.
const WIDE: i16 = 6 * STEP;

struct Letter {
    /// The lower left corner of each square.
    squares: Vec<(i16, i16)>,
}

fn read(rows: &str) -> Letter {
    let mut squares = Vec::new();
    for (down, row) in rows.split(' ').enumerate() {
        for (along, _) in row.bytes().enumerate().filter(|(_, b)| *b == b'#') {
            squares.push((55 + along as i16 * STEP, (6 - down as i16) * STEP));
        }
    }
    Letter { squares }
}

/// A list of numbers with 16 bits each.
fn words(all: &[i32]) -> Vec<u8> {
    all.iter().flat_map(|n| (*n as u16).to_be_bytes()).collect()
}
fn longs(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|n| n.to_be_bytes()).collect()
}

/// What every square is: four corners, clockwise.
fn outline(letter: &Letter) -> Vec<u8> {
    let count = letter.squares.len();
    if count == 0 {
        return Vec::new();
    }
    let (mut x, mut y): (Vec<i16>, Vec<i16>) = (vec![], vec![]);
    for (left, low) in &letter.squares {
        x.extend([*left, *left, left + SQUARE, left + SQUARE]);
        y.extend([*low, low + SQUARE, low + SQUARE, *low]);
    }
    let edge = |all: &[i16], least: bool| {
        let all = all.iter().copied();
        i32::from(if least { all.min() } else { all.max() }.unwrap_or(0))
    };
    let size = [
        edge(&x, true),
        edge(&y, true),
        edge(&x, false),
        edge(&y, false),
    ];
    let mut out = words(&[count as i32]);
    out.extend(words(&size));
    out.extend(words(
        &(1..=count as i32).map(|n| n * 4 - 1).collect::<Vec<_>>(),
    ));
    out.extend(words(&[0]));
    // Every point is a corner.
    out.extend(vec![1; count * 4]);
    for all in [x, y] {
        let mut last = 0;
        for now in all {
            out.extend((now - last).to_be_bytes());
            last = now;
        }
    }
    out.resize(out.len().next_multiple_of(4), 0);
    out
}

/// Which letter stands for which character.
fn characters(at: &BTreeMap<u32, usize>) -> Vec<u8> {
    let count = at.len() as i32 + 1;
    let power = count.ilog2();
    let (reach, more) = (2 << power, power as i32);
    let last = 0xffff;
    let codes = || at.keys().map(|c| *c as i32).chain([last]);
    let ends: Vec<i32> = codes().collect();
    let away: Vec<i32> = at.iter().map(|(c, n)| *n as i32 - *c as i32).collect();
    let long = 16 + count * 8;
    let mut out = words(&[0, 1, 3, 1, 0, 12]);
    out.extend(words(&[
        4,
        long,
        0,
        count * 2,
        reach,
        more,
        count * 2 - reach,
    ]));
    out.extend(words(&ends));
    out.extend(words(&[0]));
    out.extend(words(&ends));
    out.extend(words(&away));
    out.extend(words(&[1]));
    out.extend(words(&vec![0; count as usize]));
    out
}

fn names() -> Vec<u8> {
    let full = NAME.replace(' ', "");
    let all = [
        (1, NAME),
        (2, "Regular"),
        (3, full.as_str()),
        (4, NAME),
        (5, "Version 1.0"),
        (6, full.as_str()),
    ];
    let (mut list, mut text) = (Vec::new(), Vec::new());
    for (id, name) in all {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
        // For Windows, in English, and everybody else reads that as well.
        let about = [3, 1, 0x409, id, name.len() as i32, text.len() as i32];
        list.extend(words(&about));
        text.extend(name);
    }
    let head = words(&[0, all.len() as i32, 6 + 12 * all.len() as i32]);
    [head, list, text].concat()
}

/// The sum of a table, as numbers with 32 bits.
fn sum(bytes: &[u8]) -> u32 {
    let four = |part: &[u8]| {
        let mut out = [0; 4];
        out[..part.len()].copy_from_slice(part);
        u32::from_be_bytes(out)
    };
    bytes.chunks(4).map(four).fold(0, u32::wrapping_add)
}

/// The font.
pub fn bow() -> Vec<u8> {
    // The first one is shown for characters that are missing: an empty frame.
    let missing = "##### #...# #...# #...# #...# #...# #####";
    let mut letters = vec![read(missing), read("")];
    let mut at = BTreeMap::from([(32, 1), (0xa0, 1)]);
    for line in LETTERS.lines() {
        let (name, rows) = line.split_once(' ').unwrap_or_default();
        for c in name
            .chars()
            .flat_map(|c| [c].into_iter().chain(c.to_lowercase()))
        {
            at.insert(u32::from(c), letters.len());
        }
        letters.push(read(rows));
    }
    let (mut shapes, mut starts) = (Vec::new(), vec![0]);
    for letter in &letters {
        shapes.extend(outline(letter));
        starts.push(shapes.len() as u32);
    }
    let count = letters.len() as i32;
    let most = letters.iter().map(|l| l.squares.len()).max().unwrap_or(0) as i32;
    let (high, low) = (i32::from(7 * STEP), -200);
    let wide = i32::from(WIDE);
    let right = i32::from(55 + 4 * STEP + SQUARE);
    let top = i32::from(6 * STEP + SQUARE);

    let mut head = longs(&[0x10000, 0x10000, 0, 0x5f0f_3cf5]);
    head.extend(words(&[3, i32::from(FULL)]));
    head.extend([0; 16]);
    head.extend(words(&[55, 0, right, top, 0, 8, 2, 1, 0]));
    let mut hhea = longs(&[0x10000]);
    hhea.extend(words(&[high, low, 90, wide, 55, 0, right, 1]));
    hhea.extend(words(&[0; 7]));
    hhea.extend(words(&[count]));
    let mut maxp = longs(&[0x10000]);
    maxp.extend(words(&[count, most * 4, most, 0, 0, 2]));
    maxp.extend(words(&[0; 8]));
    let mut about = words(&[4, wide, 400, 5, 0]);
    // How large and where small letters above and below the line are.
    about.extend(words(&[650, 600, 0, 75, 650, 600, 0, 350, 50, 300, 0]));
    // Not sorted into any family of looks, with the letters of Western Europe.
    about.extend([0; 10]);
    about.extend(longs(&[1, 0, 0, 0]));
    about.extend(b"NBLK");
    let (first, last) = (32, 0x20ac);
    about.extend(words(&[0x40, first, last, high, low, 90, high, -low]));
    about.extend(longs(&[1, 0]));
    about.extend(words(&[high, high, 0, 32, 0]));
    let mut post = longs(&[0x30000, 0]);
    post.extend(words(&[-100, 50]));
    // Every letter is as wide as the others.
    post.extend(longs(&[1, 0, 0, 0, 0]));
    let step = |letter: &Letter| {
        let left = letter.squares.iter().map(|s| s.0).min().unwrap_or(0);
        words(&[wide, i32::from(left)])
    };

    // Sorted by name, with capitals first.
    let tables = [
        (*b"OS/2", about),
        (*b"cmap", characters(&at)),
        (*b"glyf", shapes),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", letters.iter().flat_map(step).collect()),
        (*b"loca", longs(&starts)),
        (*b"maxp", maxp),
        (*b"name", names()),
        (*b"post", post),
    ];
    let count = tables.len() as i32;
    let power = count.ilog2();
    let reach = 16 << power;
    let mut list = longs(&[0x10000]);
    list.extend(words(&[count, reach, power as i32, count * 16 - reach]));
    let (mut body, mut place) = (Vec::new(), 0);
    for (name, bytes) in tables {
        let start = 12 + 16 * count as usize + body.len();
        if &name == b"head" {
            place = start + 8;
        }
        list.extend(name);
        list.extend(longs(&[sum(&bytes), start as u32, bytes.len() as u32]));
        body.extend(bytes);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    let mut out = [list, body].concat();
    // One number makes the sum of the whole file come out right.
    let rest = 0xb1b0_afba_u32.wrapping_sub(sum(&out));
    out[place..place + 4].copy_from_slice(&rest.to_be_bytes());
    out
}
