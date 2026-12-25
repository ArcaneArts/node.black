//! The icon in the tray, drawn here. There is one for each [`Glance`], and they differ in shape,
//! because a Mac takes all color out of them.

use crate::Glance;

/// What it is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    /// For a Mac, which turns it into whatever fits.
    Black,
    /// White with a dark edge, which can be seen on any bar. The others do not tell us whether
    /// theirs is light or dark, and it can be the opposite of the windows.
    Edged,
}

/// How many pictures there are while something moves.
pub const FRAMES: usize = 3;

type Point = (f32, f32);

/// Our mark on a field of 18 by 18, the size of an icon in the menu bar of a Mac: one node above
/// two others.
const DOTS: [Point; 3] = [(9.0, 4.0), (4.2, 14.0), (13.8, 14.0)];
const MIDDLE: Point = (9.0, 9.2);
const DOT: f32 = 2.3;
const LINE: f32 = 0.7;
/// Where a small sign goes, over the dot on the right.
const SIGN: Point = (13.2, 13.2);
const SIGN_SIZE: f32 = 4.1;
/// How wide the edge around it is, and how dark.
const EDGE: f32 = 0.7;
const EDGE_ALPHA: f32 = 0.7;

/// Draws it, `size` by `size`, as red, green, blue and alpha. `frame` counts up while something
/// moves.
pub fn draw(glance: Glance, size: u32, ink: Ink, frame: usize) -> Vec<u8> {
    let scale = size as f32 / 18.0;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let at = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
            // Half a pixel to each side of the edge is where it gets softer.
            let soft = |far: f32| (0.5 - far * scale).clamp(0.0, 1.0);
            let mark = shape(glance, frame, at, &soft);
            let (color, alpha) = match ink {
                Ink::Black => (0.0, mark),
                Ink::Edged => {
                    let behind = behind(glance, at, &|far| soft(far - EDGE)) * EDGE_ALPHA;
                    let alpha = mark + behind * (1.0 - mark);
                    (if alpha > 0.0 { mark / alpha } else { 0.0 }, alpha)
                }
            };
            let color = (color * 255.0).round() as u8;
            out.extend([color, color, color, (alpha * 255.0).round() as u8]);
        }
    }
    out
}

/// How much of a point is covered, from 0 to 1. `soft` turns how far it is from an edge into that.
fn shape(glance: Glance, frame: usize, at: Point, soft: &dyn Fn(f32) -> f32) -> f32 {
    let dot = |of: Point, size: f32| soft(far(at, of) - size);
    let ring = |of: Point| soft((far(at, of) - (DOT - 0.45)).abs() - 0.45);
    let lines = DOTS
        .iter()
        .map(|&to| soft(to_line(at, MIDDLE, to) - LINE))
        .fold(0.0, f32::max);
    // The line ends where a ring begins, or it would show inside.
    let open = |of: Point, lines: f32| lines.min(1.0 - dot(of, DOT - 0.5));

    let tree = match glance {
        // No lines: they are not connected.
        Glance::Offline | Glance::SignedOut => DOTS.iter().map(|&of| ring(of)).fold(0.0, f32::max),
        // One filled dot goes round.
        Glance::Moving => {
            let full = frame % FRAMES;
            let hollow = |n: usize| n != full;
            let lines = (0..3)
                .filter(|&n| hollow(n))
                .fold(lines, |lines, n| open(DOTS[n], lines));
            let dots = (0..3).map(|n| {
                if hollow(n) {
                    ring(DOTS[n])
                } else {
                    dot(DOTS[n], DOT)
                }
            });
            dots.fold(lines, f32::max)
        }
        _ => DOTS.iter().map(|&of| dot(of, DOT)).fold(lines, f32::max),
    };
    let sign = match glance {
        // Two bars.
        Glance::Paused => {
            let bar = |x: f32| {
                soft(to_line(at, (SIGN.0 + x, SIGN.1 - 1.4), (SIGN.0 + x, SIGN.1 + 1.4)) - 0.65)
            };
            bar(-1.3).max(bar(1.3))
        }
        // An exclamation mark.
        Glance::Stuck => {
            let stroke = soft(to_line(at, (SIGN.0, SIGN.1 - 2.1), (SIGN.0, SIGN.1 + 0.3)) - 0.75);
            stroke.max(dot((SIGN.0, SIGN.1 + 2.2), 0.8))
        }
        _ => return tree,
    };
    // The sign is cut out of a disc, and the disc stands clear of the tree.
    let tree = tree * (1.0 - dot(SIGN, SIGN_SIZE + 1.0));
    tree.max(dot(SIGN, SIGN_SIZE) * (1.0 - sign))
}

/// What stands behind an edged one: all of it without holes. So what is cut out of the white is dark,
/// and not whatever color the bar has.
fn behind(glance: Glance, at: Point, soft: &dyn Fn(f32) -> f32) -> f32 {
    let dots = DOTS.iter().map(|&of| soft(far(at, of) - DOT));
    let lines = DOTS.iter().map(|&to| soft(to_line(at, MIDDLE, to) - LINE));
    let sign = soft(far(at, SIGN) - SIGN_SIZE);
    match glance {
        Glance::Offline | Glance::SignedOut => dots.fold(0.0, f32::max),
        Glance::Paused | Glance::Stuck => dots.chain(lines).fold(sign, f32::max),
        Glance::Moving | Glance::InStep => dots.chain(lines).fold(0.0, f32::max),
    }
}

fn far(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// How far a point is from a line between two others.
fn to_line(at: Point, from: Point, to: Point) -> f32 {
    let (x, y) = (to.0 - from.0, to.1 - from.1);
    let along = ((at.0 - from.0) * x + (at.1 - from.1) * y) / (x * x + y * y);
    let along = along.clamp(0.0, 1.0);
    far(at, (from.0 + along * x, from.1 + along * y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Glance; 6] = [
        Glance::SignedOut,
        Glance::Paused,
        Glance::Stuck,
        Glance::Offline,
        Glance::Moving,
        Glance::InStep,
    ];

    /// How much of the picture is different, from 0 to 1.
    fn differ(a: &[u8], b: &[u8]) -> f32 {
        let alpha = |of: &[u8], n: usize| f32::from(of[n * 4 + 3]) / 255.0;
        let all = a.len() / 4;
        (0..all)
            .map(|n| (alpha(a, n) - alpha(b, n)).abs())
            .sum::<f32>()
            / all as f32
    }

    #[test]
    fn each_is_told_apart_by_its_shape() {
        for size in [18, 32, 36] {
            for (n, a) in ALL.iter().enumerate() {
                for b in &ALL[n + 1..] {
                    // These two are the same on purpose. Nothing is synced, and the words say why.
                    if (*a, *b) == (Glance::SignedOut, Glance::Offline) {
                        continue;
                    }
                    let much = differ(
                        &draw(*a, size, Ink::Black, 0),
                        &draw(*b, size, Ink::Black, 0),
                    );
                    assert!(much > 0.02, "{a:?} and {b:?} at {size}: {much}");
                }
            }
        }
    }

    #[test]
    fn it_fills_the_size_it_is_asked_for_and_nothing_touches_the_edge() {
        for glance in ALL {
            let size = 36;
            let picture = draw(glance, size, Ink::Black, 1);
            assert_eq!(picture.len(), (size * size * 4) as usize);
            assert!(picture.chunks(4).all(|p| p[..3] == [0; 3]));
            for n in 0..size {
                for (x, y) in [(n, 0), (n, size - 1), (0, n), (size - 1, n)] {
                    assert_eq!(
                        picture[((y * size + x) * 4 + 3) as usize],
                        0,
                        "{glance:?} {x} {y}"
                    );
                }
            }
        }
    }

    /// How bright a pixel is on a bar of this brightness, both from 0 to 1.
    fn on_bar(pixel: &[u8], bar: f32) -> f32 {
        let (color, alpha) = (f32::from(pixel[0]) / 255.0, f32::from(pixel[3]) / 255.0);
        color * alpha + bar * (1.0 - alpha)
    }

    /// As far as somebody can see any of it.
    fn stands_out(picture: &[u8], bar: f32) -> f32 {
        let far = |pixel: &[u8]| (on_bar(pixel, bar) - bar).abs();
        picture.chunks(4).map(far).fold(0.0, f32::max)
    }

    /// The exclamation mark and the two bars are what somebody has to notice.
    #[test]
    fn the_sign_can_be_read_on_any_bar() {
        let size = 36;
        let pixel = |picture: &[u8], (x, y): Point| {
            let at = |of: f32| (of * size as f32 / 18.0) as usize;
            let start = (at(y) * size as usize + at(x)) * 4;
            picture[start..start + 4].to_vec()
        };
        for (glance, in_sign) in [
            (Glance::Stuck, (SIGN.0, SIGN.1 - 1.0)),
            (Glance::Paused, (SIGN.0 - 1.3, SIGN.1)),
        ] {
            let picture = draw(glance, size, Ink::Edged, 0);
            let around = pixel(&picture, (SIGN.0 + 3.0, SIGN.1));
            let sign = pixel(&picture, in_sign);
            for bar in [0.0, 0.13, 0.5, 0.87, 1.0] {
                let much = on_bar(&around, bar) - on_bar(&sign, bar);
                assert!(much > 0.5, "{glance:?} on {bar}: {much}");
            }
        }
    }

    #[test]
    fn outside_of_a_mac_it_can_be_seen_on_any_bar() {
        for glance in ALL {
            let picture = draw(glance, 36, Ink::Edged, 0);
            for bar in [0.0, 0.13, 0.5, 0.87, 1.0] {
                let much = stands_out(&picture, bar);
                assert!(much > 0.4, "{glance:?} on {bar}: {much}");
            }
        }
        // What it was before, on the dark panel of a Linux desktop.
        assert!(stands_out(&draw(Glance::InStep, 36, Ink::Black, 0), 0.13) < 0.2);
    }

    #[test]
    fn it_moves_only_while_something_moves() {
        let frames = |glance| [0, 1, 2].map(|n| draw(glance, 36, Ink::Black, n));
        let moving = frames(Glance::Moving);
        assert!(moving[0] != moving[1] && moving[1] != moving[2] && moving[0] != moving[2]);
        let still = frames(Glance::Stuck);
        assert!(still[0] == still[1] && still[1] == still[2]);
    }
}
