//! Breaks good files at random and feeds them to every reader. An error is
//! right. A crash or a file that takes long is not.
//!
//! Runs for a moment by default. `NBK_MUTATIONS=100000` looks longer, and
//! `NBK_SEED` repeats a run. `NBK_READER=html` looks at one reader only.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

/// Numbers that look random and can be repeated.
pub struct Chance(u64);

impl Chance {
    pub fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most.max(1) as u64) as usize
    }
}

fn setting(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

/// Cuts, repeats, swaps and overwrites a few places.
fn damage(good: &[u8], words: &[&[u8]], chance: &mut Chance) -> Vec<u8> {
    let mut file = good.to_vec();
    for _ in 0..=chance.below(4) {
        let at = chance.below(file.len());
        let long = chance.below(40).min(file.len() - at);
        match chance.below(8) {
            0 => file.truncate(at),
            1 => drop(file.drain(at..at + long)),
            2 => {
                let piece = file[at..at + long].to_vec();
                for _ in 0..=chance.below(50) {
                    file.splice(at..at, piece.iter().copied());
                }
            }
            3 => {
                let word = words[chance.below(words.len())];
                file.splice(at..at, word.iter().copied());
            }
            4 => file[at..at + long].fill(chance.below(256) as u8),
            5 => file[at..at + long].reverse(),
            _ if at < file.len() => file[at] = chance.below(256) as u8,
            _ => {}
        }
        if file.is_empty() {
            break;
        }
    }
    file
}

/// Feeds damaged copies of `good` to a reader. `words` are bits that mean
/// something in this format and are worth putting in odd places.
pub fn mutate(name: &str, good: &[&[u8]], words: &[&[u8]], read: impl Fn(&[u8])) {
    if std::env::var("NBK_READER").is_ok_and(|only| only != name) {
        return;
    }
    let seed = setting("NBK_SEED").unwrap_or_else(|| {
        let now = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap();
        now.as_nanos() as u64 | 1
    });
    let mut chance = Chance(seed);
    let started = Instant::now();
    let asked = setting("NBK_MUTATIONS");
    for round in 0..asked.unwrap_or(4000) {
        if asked.is_none() && started.elapsed() > Duration::from_secs(4) {
            break;
        }
        let file = damage(good[round as usize % good.len()], words, &mut chance);
        let before = Instant::now();
        let fine = catch_unwind(AssertUnwindSafe(|| read(&file))).is_ok();
        // Generous, since this also runs on busy computers in a debug build.
        if fine && before.elapsed() < Duration::from_secs(3) {
            continue;
        }
        let kept = std::env::temp_dir().join(format!("nbk-{name}-{seed}-{round}"));
        std::fs::write(&kept, &file).unwrap();
        let what = if fine { "is slow" } else { "crashed" };
        panic!("{name} {what} with NBK_SEED={seed}, on {}", kept.display());
    }
}

#[test]
fn every_reader_survives_damaged_files() {
    // One test per reader would hide which ones are missing. The readers run
    // side by side.
    std::thread::scope(|all| {
        all.spawn(|| {
            let words: [&[u8]; 6] = [
                b"\xef\xbb\xbf",
                b"\xff\xfe",
                b"\xfe\xff",
                b"\0",
                b"\x1b$B",
                b"\xe2\x82",
            ];
            let good = "Grüße, 世界 and plain words\r\n".repeat(4);
            let latin = b"Caf\xe9 na\xefve d\xe9j\xe0 vu, na und?".as_slice();
            mutate("text", &[good.as_bytes(), latin], &words, |file| {
                crate::text::decode(file);
            });
        });
        all.spawn(|| {
            let words: [&[u8]; 9] = [
                b"BEGIN:VEVENT\r\n",
                b"END:VEVENT\r\n",
                b"BEGIN:X\n",
                b"\r\n ",
                b"\"",
                b";",
                b":",
                b"=\r\n",
                b"VALUE=PERIOD:",
            ];
            mutate(
                "calendar",
                &[super::calendar::WHOLE.as_bytes()],
                &words,
                |file| {
                    if let Ok(found) = crate::ics::read(file) {
                        super::calendar::look_at_everything(&found.components);
                        // Control characters are left out, so compare what is
                        // written.
                        let written = crate::ics::write(&found.components);
                        let again = crate::ics::read(written.as_bytes()).unwrap();
                        assert_eq!(crate::ics::write(&again.components), written);
                    }
                },
            );
        });
        all.spawn(|| {
            let words: [&[u8]; 8] = [
                b"BEGIN:VCARD\r\n",
                b"END:VCARD\r\n",
                b";ENCODING=QUOTED-PRINTABLE",
                b"=C3=",
                b"=\r\n",
                b";ENCODING=b",
                b"\\",
                b"item1.",
            ];
            let good = [
                super::contact::NEW.as_bytes(),
                super::contact::OLD,
                super::contact::APPLE.as_bytes(),
            ];
            mutate("contact", &good, &words, |file| {
                let _ = crate::vcf::contacts(file);
                if let Ok(found) = crate::vcf::read(file) {
                    super::calendar::look_at_everything(&found.components);
                }
            });
        });
        all.spawn(|| {
            let words: [&[u8]; 14] = [
                b"<style>",
                b"</style>",
                b"<!--",
                b"-->",
                b"<table>",
                b"<svg>",
                b"<math>",
                b"<b><i>",
                b"</p>",
                b"\"",
                b"'",
                b" style=\"",
                b"url(",
                b"@media screen{",
            ];
            mutate("html", &[super::html::WHOLE.as_bytes()], &words, |file| {
                let html = crate::html::decode(file);
                let made = crate::html::clean(&html, 600).unwrap();
                super::html::is_safe(&made.html);
                // What is safe stays as it is, and reads the same.
                let again = crate::html::clean(&made.html, 600).unwrap();
                super::html::is_safe(&again.html);
                assert_eq!(again.text, made.text);
            });
        });
        all.spawn(|| {
            let words: [&[u8]; 9] = [
                b"--outer\r\n",
                b"--outer--\r\n",
                b"--inner\r\n",
                b"\r\n\r\n",
                b"=?utf-8?Q?",
                b"?=",
                b"Content-Type: message/rfc822\r\n\r\n",
                b"Content-Transfer-Encoding: base64\r\n",
                b"Content-Type: multipart/mixed; boundary=\"outer\"\r\n",
            ];
            mutate("mail", &[super::mail::WHOLE], &words, |file| {
                let _ = crate::mail::head(file);
                if let Ok(mail) = crate::mail::read(file) {
                    for part in &mail.parts {
                        let _ = crate::mail::part(file, part.index);
                    }
                }
            });
        });
        all.spawn(|| {
            use super::office::{OPEN, SHEET, SLIDE, WORD, excel, open, slides, word};
            let words: [&[u8]; 9] = [
                b"<w:tbl>",
                b"</w:tbl>",
                b"<w:tr>",
                b"<w:tc>",
                b"</w:p>",
                b"<a:p>",
                b"&#x110000;",
                b"<table:table-row table:number-rows-repeated=\"999999999999\">",
                b"-9223372036854775808",
            ];
            type Pack = fn(&str) -> Vec<u8>;
            let all: [(&str, &str, Pack); 4] = [
                ("word", WORD, word),
                ("excel", SHEET, excel),
                ("slides", SLIDE, slides),
                ("open", OPEN, open),
            ];
            for (name, good, pack) in all {
                // Damaged before it is packed, or the sums would stop it early.
                mutate(name, &[good.as_bytes()], &words, |text| {
                    let file = pack(&String::from_utf8_lossy(text));
                    let _ = crate::table::grid(file.clone().into(), 0, 0, 5);
                    if let Ok(found) = crate::office::read(std::io::Cursor::new(file)) {
                        let _ = (found.markdown(), found.text());
                    }
                });
            }
        });
        all.spawn(|| {
            let words: [&[u8]; 10] = [
                b"BT ",
                b" ET",
                b" Tj",
                b" TJ",
                b"[",
                b"<<",
                b"/F 1e30 Tf ",
                b" 0 0 0 0 0 0 cm ",
                b" q ",
                b" -99999999999 0 Td ",
            ];
            // Damaged before it is packed, and then the file around it as well.
            mutate("pdf", &[super::pdf::PAGE.as_bytes()], &words, |text| {
                let file = super::pdf::pages(&[&String::from_utf8_lossy(text)]);
                if let Ok(found) = crate::pdf::read(&file) {
                    let _ = found.markdown();
                }
            });
            let words: [&[u8]; 7] = [
                b"endobj",
                b" 0 obj",
                b"stream\n",
                b"endstream",
                b"<<",
                b"2 0 R",
                b"/Kids[2 0 R]",
            ];
            mutate(
                "pdf file",
                &[&super::pdf::pages(&["BT /F 9 Tf 9 9 Td (a) Tj ET"])],
                &words,
                |file| {
                    let _ = crate::pdf::read(file);
                },
            );
        });
        all.spawn(|| {
            let words: [&[u8]; 5] = [
                b"\xff\xe1",
                b"\xff\xff\xff\xff",
                b"\0\0\0\0",
                b"moov",
                b"trak",
            ];
            let good = [super::photo::photo(), super::photo::film()];
            mutate("photo", &[&good[0], &good[1]], &words, |file| {
                let _ = crate::photo::read(std::io::Cursor::new(file));
                let _ = crate::media::read(std::io::Cursor::new(file));
                let _ = crate::photo::thumbnail(std::io::Cursor::new(file), 32);
            });
        });
        all.spawn(|| {
            let words: [&[u8]; 5] = [
                b"\xff\xd8\xff",
                b"\xff\xff\xff\xff",
                b"\0\0\0\0",
                b"ispe",
                b"iloc",
            ];
            let flat = include_bytes!("../../tests/two.heic").to_vec();
            let turned = include_bytes!("../../tests/turned.heic").to_vec();
            let good = [
                flat,
                turned,
                super::photo::raw(6),
                super::photo::photoshop(),
            ];
            let good: Vec<&[u8]> = good.iter().map(Vec::as_slice).collect();
            mutate("preview", &good, &words, |file| {
                let _ = crate::photo::read(std::io::Cursor::new(file));
                let _ = crate::photo::preview(std::io::Cursor::new(file), 64);
            });
        });
        all.spawn(|| {
            let text = b"2026-12-25 INFO tide 1\n2026-12-25 INFO tide 22\n".repeat(40);
            let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            std::io::Write::write_all(&mut packed, &text).unwrap();
            let packed = packed.finish().unwrap();
            let words: [&[u8]; 3] = [b"\x1f\x8b\x08", b"\0\0\xff\xff", b"\xff\xff\xff\xff"];
            let search = crate::lines::Search {
                words: "tide 22".into(),
                exact: false,
                from: 3,
                to: 900,
                most: 5,
                text: 9,
            };
            mutate("packed", &[&packed], &words, |file| {
                use crate::packed::{Place, find, read, walk};
                let _ = find(file, &Place::gzip(), true, &search);
                if let Ok(walked) = walk(file, &Place::gzip(), true, 100, u64::MAX) {
                    for place in walked.places {
                        let rest = &file[place.packed as usize..];
                        let _ = read(rest, &place, place.at, 1 << 20);
                    }
                }
            });
        });
        all.spawn(|| {
            let (zip, tar) = (
                super::archive::zip(&[("a/b.txt", b"hello"), ("c", b"")]),
                super::archive::tar(),
            );
            let words: [&[u8]; 6] = [
                b"PK\x01\x02",
                b"PK\x05\x06",
                b"PK\x03\x04",
                b"\xff\xff\xff\xff",
                b"\0\0\0\0",
                b"77777777777",
            ];
            mutate("archive", &[&zip, &tar], &words, |file| {
                if let Ok(end) = crate::archive::zip_end(file, file.len() as u64) {
                    let _ = crate::archive::zip_list(file, &end);
                }
                if let Ok(found) = crate::archive::list(std::io::Cursor::new(file)) {
                    for entry in found.entries.iter().take(5) {
                        let _ =
                            crate::archive::one(std::io::Cursor::new(file), entry.index, 1 << 20);
                    }
                }
            });
        });
        all.spawn(|| {
            let words: [&[u8]; 14] = [
                b"{",
                b"}",
                b"\\",
                b"\\'",
                b"\\u-9",
                b"\\uc3 ",
                b"\\bin9 ",
                b"\\cell",
                b"\\row",
                b"\\par ",
                b"\\*",
                b"\\fldrslt ",
                b"\\ilvl9 ",
                b"\\pard ",
            ];
            mutate("rtf", &[super::rtf::NOTE.as_bytes()], &words, |file| {
                if let Ok(found) = crate::rtf::read(file) {
                    let _ = (found.markdown(), found.text());
                }
            });
        });
        all.spawn(|| {
            let words: [&[u8]; 6] = [b"\"", b"\"\"", b";", b"\t", b"\r", b"sep="];
            mutate(
                "table",
                &[b"Name;Price\n\"a;\"\"b\"\"\";1,5\nc;2\n"],
                &words,
                |file| {
                    let _ = crate::table::grid(file.into(), 0, 1, 2);
                    let _ = crate::markdown::read(file.into(), "a.csv");
                },
            );
        });
        all.spawn(|| {
            let words: [&[u8]; 5] = [
                b"\nFrom ",
                b"\n\nFrom a@b 12:00:00 2026\n",
                b"\n>From ",
                b"\n\n",
                b"\r",
            ];
            mutate("mbox", &[super::mbox::BOX.as_bytes()], &words, |file| {
                let mut from = 0;
                while let Ok(page) = crate::mbox::list(std::io::Cursor::new(file), from, 2) {
                    for entry in &page.messages {
                        let whole = crate::mbox::one(std::io::Cursor::new(file), entry.at, 1 << 20);
                        assert_eq!(whole.unwrap().len() as u64, entry.length);
                    }
                    match page.next {
                        Some(next) => {
                            assert!(next > from, "a page has to move on");
                            from = next;
                        }
                        None => break,
                    }
                }
                // Cut into pieces it has the same messages.
                let whole = crate::mbox::letters(file, false, 1 << 20);
                let (mut from, mut found) = (0, 0);
                while let Ok(cut) = crate::mbox::cut(std::io::Cursor::new(file), from, 2, 400) {
                    let piece = &file[from as usize..cut.end as usize];
                    let read = crate::mbox::letters(piece, true, 1 << 20);
                    assert_eq!(read.unwrap().list.len(), cut.messages);
                    found += cut.messages;
                    if !cut.more {
                        assert_eq!(found, whole.unwrap().list.len());
                        break;
                    }
                    assert!(cut.end > from, "a piece has to move on");
                    from = cut.end;
                }
            });
        });
    });
}
