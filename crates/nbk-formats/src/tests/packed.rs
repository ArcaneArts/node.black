//! Reading parts of what is packed, and finding lines in it.

use crate::Error;
use crate::lines::{Finder, Found, Search};
use crate::packed::{Place, Walked, find, read, walk};
use flate2::Compression;
use flate2::write::{DeflateEncoder, GzEncoder};
use std::io::Write;

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut out = GzEncoder::new(Vec::new(), Compression::default());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

/// A log of about this many bytes, with a different number in every line.
fn log(bytes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut n = 0_u32;
    while out.len() < bytes {
        let odd = n.wrapping_mul(2_654_435_761);
        writeln!(
            out,
            "2026-12-25 14:03:{:02} INFO tide {n} at {odd:x}",
            n % 60
        )
        .unwrap();
        n += 1;
    }
    out
}

/// Every place there is, going on `step` packed bytes at a time.
fn places(packed: &[u8], mut from: Place, step: usize, every: u64) -> (Vec<Place>, Walked) {
    let mut all = vec![from.clone()];
    let mut long = step;
    loop {
        let start = from.packed as usize;
        let end = (start + long).min(packed.len());
        let last = end == packed.len();
        match walk(&packed[start..end], &from, last, every, u64::MAX) {
            // Not even one block. Take more.
            Err(Error::Unsupported { .. }) if !last => long *= 2,
            Err(e) => panic!("{e}"),
            Ok(walked) => {
                all.extend(walked.places.iter().cloned());
                if walked.done {
                    return (all, walked);
                }
                assert!(walked.reached == all.last().unwrap().at);
                from = all.last().unwrap().clone();
                long = step;
            }
        }
    }
}

#[test]
fn any_part_can_be_read_from_the_place_before_it() {
    let text = log(3 << 20);
    let mut bare = DeflateEncoder::new(Vec::new(), Compression::fast());
    bare.write_all(&text).unwrap();
    // Two of them one after the other are one, as with `cat a.gz b.gz`.
    let (first, second) = text.split_at(1_234_567);
    let two = [gzip(first), gzip(second), vec![0; 100]].concat();
    for (packed, start) in [
        (gzip(&text), Place::gzip()),
        (
            bare.finish().unwrap(),
            Place::deflate(crc32fast::hash(&text)),
        ),
        (two, Place::gzip()),
    ] {
        for step in [40_000, 300_000, usize::MAX / 2] {
            let (all, walked) = places(&packed, start.clone(), step, 200_000);
            assert_eq!(
                (walked.reached, walked.wrong),
                (text.len() as u64, None),
                "in steps of {step}"
            );
            assert!(all.len() > 8, "{} places", all.len());
            for (n, place) in all.iter().enumerate() {
                // What goes to another process and back is the same place.
                let sent = serde_json::to_string(place).unwrap();
                assert!(sent.len() < 100_000);
                assert_eq!(&serde_json::from_str::<Place>(&sent).unwrap(), place);
                let at = place.at as usize + 70 * n;
                let from = &packed[place.packed as usize..];
                let part = read(from, place, at as u64, 100_000).unwrap();
                let end = (at + 100_000).min(text.len());
                assert!(part == text[at.min(end)..end], "place {n}");
            }
        }
    }
}

#[test]
fn what_is_cut_short_or_damaged_gives_what_comes_before() {
    let text = log(2 << 20);
    let packed = gzip(&text);
    let half = &packed[..packed.len() / 2];
    let (all, walked) = places(half, Place::gzip(), 100_000, 200_000);
    assert_eq!(walked.wrong.as_deref(), Some("it stops halfway"));
    let reached = walked.reached as usize;
    assert!(reached > 900_000 && reached < 1_200_000, "{reached}");
    let last = all.last().unwrap();
    let end = read(&half[last.packed as usize..], last, last.at, usize::MAX).unwrap();
    assert!(end == text[last.at as usize..reached]);

    // One other byte in the sum at the end.
    let mut wrong = packed.clone();
    let sum = wrong.len() - 6;
    wrong[sum] ^= 1;
    let (_, walked) = places(&wrong, Place::gzip(), usize::MAX / 2, 1 << 20);
    assert_eq!(walked.reached, text.len() as u64);
    assert!(walked.wrong.unwrap().contains("not what it was"));

    for other in [
        &b"no gzip at all"[..],
        b"\x1f\x8b",
        b"\x1f\x8b\x08\0\0\0\0\0\0\x03\xff\xff",
    ] {
        let got = walk(other, &Place::gzip(), true, 1, 1);
        assert!(got.is_err() || got.unwrap().wrong.is_some());
    }
}

fn search(words: &str) -> Search {
    Search {
        words: words.into(),
        exact: false,
        from: 0,
        to: u64::MAX,
        most: usize::MAX,
        text: 0,
    }
}

/// Looks through a text that comes in pieces of this size.
fn look(text: &[u8], search: &Search, piece: usize) -> Found {
    let mut finder = Finder::new(search).unwrap();
    let start = search.from.saturating_sub(1) as usize;
    let mut at = start;
    for piece in text[start.min(text.len())..].chunks(piece) {
        if !finder.feed(at as u64, piece) {
            return finder.finish(false);
        }
        at += piece.len();
    }
    finder.finish(true)
}

/// The slow way that is certainly right.
fn slowly(text: &[u8], words: &str) -> Vec<u64> {
    let (mut at, mut out) = (0, Vec::new());
    for line in text.split_inclusive(|b| *b == b'\n') {
        let lower = String::from_utf8_lossy(line).to_lowercase();
        if let Some(hit) = lower.find(&words.to_lowercase()) {
            out.push((at + hit) as u64);
        }
        at += line.len();
    }
    out
}

#[test]
fn every_line_is_found_once_however_it_is_cut() {
    let text = log(1 << 20);
    for words in ["TIDE 77", "a", "9f", "14:03:59", "nothing like it"] {
        let all = slowly(&text, words);
        for piece in [977, 65_536, 1 << 22] {
            let found = look(&text, &search(words), piece);
            assert_eq!((&found.hits, found.looked), (&all, u64::MAX), "{words}");
        }
        // Parts beside each other find the same, wherever they are cut.
        let mut parts = Vec::new();
        for from in (0..text.len()).step_by(99_991) {
            let part = Search {
                from: from as u64,
                to: (from + 99_991) as u64,
                ..search(words)
            };
            parts.extend(look(&text, &part, 30_000).hits);
        }
        assert_eq!(parts, all, "{words} in parts");
        // So does going on after a few at a time.
        let (mut few, mut from) = (Vec::new(), 0);
        while from < text.len() as u64 {
            let most = if all.len() > 10_000 { 4000 } else { 7 };
            let to = text.len() as u64;
            let found = look(
                &text,
                &Search {
                    from,
                    to,
                    most,
                    ..search(words)
                },
                65_536,
            );
            assert!(found.looked > from);
            few.extend(found.hits);
            from = found.looked;
        }
        assert_eq!(few, all, "{words}, a few at a time");
    }
}

#[test]
fn a_line_is_found_whatever_it_is_like() {
    let found = |text: &[u8], words: &str| look(text, &search(words), 100_000).hits;
    // The letter case of other alphabets, bytes that are no text, no last end.
    assert_eq!(found("eins\nGRÖSSE\n".as_bytes(), "größe").len(), 0);
    assert_eq!(found("eins\nÜBER ΑΒΓ\n".as_bytes(), "über αβγ"), [5]);
    assert_eq!(found(b"\xff\xfe\nbad \xff timeout", "Timeout"), [9]);
    // Colors for a terminal can stand in the middle.
    let text = b"\x1b[1;31mERR\x1b[0mOR: no\nnext \x1b[32merror: yes\x1b[0m\n";
    assert_eq!(found(text, "error: "), [7, 31]);
    let exact = Search {
        exact: true,
        ..search("ERROR")
    };
    assert_eq!(look(text, &exact, 9).hits, [7]);
    // These are words, and no pattern.
    assert_eq!(found(b"a.b\na+b (c)\naxb\n", "a.b"), [0]);
    assert_eq!(found(b"a.b\na+b (c)\naxb\n", "+b (c"), [5]);
    // A line far longer than what is held at once, with the words across a cut.
    let mut long = vec![b'x'; 9 << 20];
    long[(4 << 20) - 3..(4 << 20) + 3].copy_from_slice(b"needle");
    long[8 << 20..(8 << 20) + 6].copy_from_slice(b"needle");
    long.extend(b"\nneedle\n");
    let hits = found(&long, "needle");
    assert_eq!(hits, [(4 << 20) - 3, (9 << 20) + 1]);
    for wrong in ["", "a\nb"] {
        assert!(Finder::new(&search(wrong)).is_err());
    }
    let lines = Search {
        text: 6,
        ..search("o")
    };
    let lines = look(b"one two\r\nthree\r\nfour\r\n", &lines, 5).lines;
    let colored = look(
        b"\x1b[31mone\n\x1b[31mtwo\n",
        &Search {
            text: 9,
            ..search("two")
        },
        99,
    );
    assert_eq!((colored.hits, colored.lines[0].at), (vec![14], 9));
    let lines: Vec<_> = lines.iter().map(|l| (l.at, l.text.as_str())).collect();
    assert_eq!(lines, [(0, "one tw"), (16, "four")]);
}

#[test]
fn lines_are_found_while_it_is_unpacked() {
    let text = log(2 << 20);
    let packed = gzip(&text);
    let (all, _) = places(&packed, Place::gzip(), usize::MAX / 2, 300_000);
    let expected = slowly(&text, "tide 1");
    // From one place to the next but one, so that the last line has its end.
    let mut hits = Vec::new();
    for (n, place) in all.iter().enumerate() {
        let to = all.get(n + 1).map_or(u64::MAX, |next| next.at);
        let end = all
            .get(n + 2)
            .map_or(packed.len(), |next| next.packed as usize);
        // A line may start right here, which only the byte before can tell.
        let from = if place.at == 0 { 0 } else { place.at + 1 };
        let part = Search {
            from,
            to: if to == u64::MAX { to } else { to + 1 },
            ..search("tide 1")
        };
        let given = &packed[place.packed as usize..end];
        let found = find(given, place, end == packed.len(), &part).unwrap();
        assert_eq!(found.looked, part.to);
        hits.extend(found.hits);
    }
    assert_eq!(hits, expected);
}
