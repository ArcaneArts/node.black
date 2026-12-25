//! Archives: any part of what is in them, archives in archives, and those that
//! are made to hurt.

use flate2::{Compression, Crc, write::DeflateEncoder, write::GzEncoder};
use nbk_driver::*;
use nbk_driver_test::Rig;
use nbk_files::Files;
use std::io::Write;
use std::sync::Arc;
use tokio::io::AsyncReadExt;

/// A file for a zip: its name, what is in it, and whether it is packed.
struct In<'a>(&'a str, &'a [u8], bool);

fn zip(files: &[In<'_>]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for In(name, bytes, packs) in files {
        let mut packed = DeflateEncoder::new(Vec::new(), Compression::fast());
        let packed = match packs {
            true => {
                packed.write_all(bytes).unwrap();
                packed.finish().unwrap()
            }
            false => bytes.to_vec(),
        };
        let mut sum = Crc::new();
        sum.update(bytes);
        // Version, flags, method, time and day: 2026-12-24 12:30.
        let mut same = vec![
            20,
            0,
            0,
            8,
            if *packs { 8 } else { 0 },
            0,
            0xc0,
            0x63,
            0x98,
            0x5d,
        ];
        same.extend(sum.sum().to_le_bytes());
        same.extend((packed.len() as u32).to_le_bytes());
        same.extend((bytes.len() as u32).to_le_bytes());
        same.extend((name.len() as u16).to_le_bytes());
        let at = out.len() as u32;
        out.extend(b"PK\x03\x04");
        out.extend(&same);
        // The head of a file may hold more than the list says.
        out.extend([4, 0]);
        out.extend(name.as_bytes());
        out.extend([1, 2, 3, 4]);
        out.extend(packed);
        list.extend(b"PK\x01\x02\x14\0");
        list.extend(same);
        list.extend([0; 12]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let (at, count) = (out.len() as u32, files.len() as u16);
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, bytes) in files {
        let mut head = [0_u8; 512];
        head[..name.len()].copy_from_slice(name.as_bytes());
        head[124..135].copy_from_slice(format!("{:011o}", bytes.len()).as_bytes());
        head[156] = b'0';
        head[148..156].fill(b' ');
        let sum: u32 = head.iter().map(|b| u32::from(*b)).sum();
        head[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        out.extend(head);
        out.extend(*bytes);
        out.resize(out.len().next_multiple_of(512), 0);
    }
    out.resize(out.len() + 1024, 0);
    out
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut out = GzEncoder::new(Vec::new(), Compression::fast());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

/// Bytes that do not repeat, so that every place is known by what is there.
fn film(long: usize) -> Vec<u8> {
    let mut n = 1_u64;
    let next = || {
        n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (n >> 33).to_le_bytes()[..4].to_vec()
    };
    let mut bytes: Vec<u8> = std::iter::repeat_with(next)
        .take(long / 4 + 1)
        .flatten()
        .collect();
    bytes.truncate(long);
    bytes
}

struct Stage {
    rig: Rig,
    files: Files,
}

impl Stage {
    async fn with(bytes: Vec<u8>) -> Self {
        let rig = Rig::create(Arc::new(Files::default()), "file", Value::Null).await;
        let stage = Self {
            rig: rig.unwrap(),
            files: Files::default(),
        };
        stage.write(bytes).await;
        stage
    }

    async fn write(&self, bytes: Vec<u8>) {
        let cx = self.rig.cx("sam", Level::Write);
        let blob = cx.put_blob("", bytes).await.unwrap();
        let wrote = Outcome::default().change(Change::Contents(blob));
        self.rig.save_for_test(&cx, wrote).await.unwrap();
    }

    async fn part(&self, at: &str, from: usize, most: usize) -> Result<Vec<u8>> {
        let cx = self.rig.cx("sam", Level::Read);
        let body = self.files.read_from(&cx, at, from as u64).await?;
        let mut out = Vec::new();
        let read = body.from.take(most as u64).read_to_end(&mut out).await;
        read.map_err(|e| Error::broken(e.to_string()))?;
        Ok(out)
    }

    async fn names(&self, at: &str) -> Vec<String> {
        let cx = self.rig.cx("sam", Level::Read);
        let found = self.files.list(&cx, at, None, 1000).await.unwrap();
        found.into_iter().map(|one| one.path).collect()
    }
}

#[tokio::test]
async fn a_film_can_be_read_from_anywhere_in_an_archive_of_any_size() {
    // Larger than what is ever taken apart whole.
    let long = film(140 << 20);
    let packed = film(30 << 20);
    let all = zip(&[
        In("a/film.mp4", &long, false),
        In("a/song.wav", &packed, true),
        In("read me.txt", b"hello", true),
    ]);
    let stage = Stage::with(all).await;
    assert_eq!(
        stage.names("inside").await,
        ["inside/a", "inside/read me.txt"]
    );
    assert_eq!(
        stage.part("inside/read me.txt", 0, 99).await.unwrap(),
        b"hello"
    );
    for (at, whole) in [("inside/a/film.mp4", &long), ("inside/a/song.wav", &packed)] {
        for from in [
            0,
            1,
            10_000_000,
            whole.len() - 7,
            whole.len(),
            whole.len() + 9,
        ] {
            let part = stage.part(at, from, 3000).await.unwrap();
            let from = from.min(whole.len());
            let to = (from + 3000).min(whole.len());
            assert!(part == whole[from..to], "{at} from {from}");
        }
        let read = stage.part(at, 0, usize::MAX).await.unwrap();
        assert!(read == **whole, "{at}");
    }
    // Something made of a film would have to hold all of it.
    let made = stage.part("inside/a/film.mp4/text.md", 0, 9).await;
    assert!(made.is_err());
    // When it was packed, on the clock of whoever did it.
    let cx = stage.rig.cx("sam", Level::Read);
    let listed = stage.files.list(&cx, "inside/a", None, 9).await.unwrap();
    assert_eq!(
        (listed[0].bytes, listed[0].changed),
        (Some(long.len() as u64), Some(1_798_115_400_000))
    );
}

#[tokio::test]
async fn archives_in_archives_are_opened_without_unpacking_them() {
    let song = film(12 << 20);
    let zipped = zip(&[
        In("song.wav", &song, true),
        In("b.txt", b"deep down", false),
    ]);
    let packed = gzip(&tar(&[
        ("x/old.zip", &zipped),
        ("c.log", b"INFO one\nWARN two\n"),
    ]));
    let stage = Stage::with(zip(&[
        In("all.tar.gz", &packed, true),
        In("notes.log.gz", &gzip(b"INFO three\n"), false),
    ]))
    .await;
    let inner = "inside/all.tar.gz/inside";
    assert_eq!(
        stage.names(inner).await,
        [format!("{inner}/c.log"), format!("{inner}/x")]
    );
    let deep = format!("{inner}/x/old.zip/inside");
    assert_eq!(
        stage.part(&format!("{deep}/b.txt"), 5, 99).await.unwrap(),
        b"down"
    );
    let at = format!("{deep}/song.wav");
    assert!(stage.part(&at, 7_000_000, 1000).await.unwrap() == song[7_000_000..7_001_000]);
    // A log is one wherever it is.
    let found = stage
        .part(&format!("{inner}/c.log/log/find/0/99/TWO"), 0, 999)
        .await;
    assert_eq!(found.unwrap(), br#"{"hits":[14],"looked":99}"#);
    let log = "inside/notes.log.gz";
    assert_eq!(
        stage
            .part(&format!("{log}/inside/notes.log"), 5, 5)
            .await
            .unwrap(),
        b"three"
    );
    let about = stage
        .part(&format!("{log}/log.json"), 0, 999)
        .await
        .unwrap();
    assert!(String::from_utf8(about).unwrap().contains(r#""bytes":11"#));
}

#[tokio::test]
async fn what_is_not_what_it_says_is_never_given_as_good() {
    let text = b"hello hello hello hello hello".as_slice();
    let long = film(9 << 20);
    for (bytes, packs) in [(text, true), (text, false), (&long, true), (&long, false)] {
        let good = zip(&[In("a", bytes, packs)]);
        assert!(
            Stage::with(good.clone())
                .await
                .part("inside/a", 0, usize::MAX)
                .await
                .unwrap()
                == bytes
        );
        let list = good.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
        // Another sum, and then another length than it really has.
        for (at, why) in [(16, "sum"), (24, "length")] {
            let mut wrong = good.clone();
            wrong[list + at] ^= 1;
            if why == "length" && !packs {
                continue;
            }
            let stage = Stage::with(wrong).await;
            let read = stage.part("inside/a", 0, usize::MAX).await;
            assert!(read.is_err(), "{why}, {packs}, {} bytes", bytes.len());
        }
        let mut locked = good.clone();
        locked[list + 8] |= 1;
        assert!(matches!(
            Stage::with(locked).await.part("inside/a", 0, 9).await,
            Err(Error::Unsupported { .. })
        ));
        let mut unknown = good.clone();
        unknown[list + 10] = 99;
        assert!(matches!(
            Stage::with(unknown).await.part("inside/a", 0, 9).await,
            Err(Error::Unsupported { .. })
        ));
        // Cut in the middle, there is no list any more.
        assert!(
            Stage::with(good[..good.len() / 2].to_vec())
                .await
                .part("inside/a", 0, 9)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn an_archive_made_to_hurt_does_not() {
    // 400 MB of nothing in 400 KB, in one that says it has 5 bytes.
    let zeros = vec![0; 400 << 20];
    let bomb = zip(&[In("bomb.txt", &zeros, true)]);
    assert!(bomb.len() < 3 << 20);
    let mut lies = bomb.clone();
    let list = lies.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    lies[list + 24..list + 28].copy_from_slice(&5_u32.to_le_bytes());
    let stage = Stage::with(bomb).await;
    assert_eq!(
        stage.part("inside/bomb.txt", 399 << 20, 9).await.unwrap(),
        [0; 9]
    );
    let made = stage.part("inside/bomb.txt/text.md", 0, 9).await;
    assert!(made.unwrap_err().to_string().contains("too large"));
    let lied = Stage::with(lies)
        .await
        .part("inside/bomb.txt", 0, usize::MAX)
        .await;
    assert!(lied.is_err());

    // Ways out of the folder lead nowhere, and one that never ends is left out.
    let deep = "a/".repeat(9000) + "b.txt";
    let stage = Stage::with(zip(&[
        In(&deep, b"1", false),
        In("../../etc/passwd", b"2", false),
        In("..", b"3", false),
    ]))
    .await;
    assert_eq!(stage.names("inside").await, ["inside/etc"]);
    assert_eq!(stage.part("inside/etc/passwd", 0, 9).await.unwrap(), b"2");
    for out in [
        "inside/../../etc/passwd",
        "inside/..",
        "inside/a",
        &format!("inside/{deep}"),
    ] {
        assert!(stage.part(out, 0, 9).await.is_err());
    }
    let about = stage.part("about.json", 0, 999).await.unwrap();
    let about: Value = serde_json::from_slice(&about).unwrap();
    assert_eq!(about["archive"], json!({ "files": 1, "cut": true }));

    // An archive in itself, deeper than anybody packs.
    let mut inner = zip(&[In("a", b"the end", true)]);
    for _ in 0..12 {
        inner = zip(&[In("a", &inner, true)]);
    }
    let stage = Stage::with(inner).await;
    assert!(stage.part(&["inside/a"; 13].join("/"), 0, 9).await.is_err());
    assert!(stage.part(&["inside/a"; 3].join("/"), 0, 2).await.unwrap() == b"PK");
}

#[tokio::test]
async fn another_archive_in_its_place_is_never_mixed_with_it() {
    let stage = Stage::with(zip(&[In("a.txt", b"the first", false)])).await;
    assert_eq!(
        stage.part("inside/a.txt", 0, 99).await.unwrap(),
        b"the first"
    );
    let cx = stage.rig.cx("sam", Level::Read);
    let mut half = stage.files.read_from(&cx, "inside/a.txt", 0).await.unwrap();
    stage.write(zip(&[In("a.txt", b"another", true)])).await;
    assert_eq!(stage.part("inside/a.txt", 0, 99).await.unwrap(), b"another");
    // Whoever was reading the first one gets no bytes of the second.
    let mut out = Vec::new();
    let read = half.from.read_to_end(&mut out).await;
    assert!(read.is_err() || out == b"the first");
}

#[tokio::test]
async fn a_word_file_is_no_folder_and_a_book_is_one() {
    let word = zip(&[
        In("[Content_Types].xml", b"<x/>", true),
        In("word/document.xml", b"<x/>", true),
    ]);
    let stage = Stage::with(zip(&[
        In("a.docx", &word, true),
        In(
            "b.epub",
            &zip(&[
                In("mimetype", b"application/epub+zip", false),
                In("c.html", b"<p>", true),
            ]),
            false,
        ),
    ]))
    .await;
    assert!(
        !stage
            .names("inside/a.docx")
            .await
            .iter()
            .any(|name| name.ends_with("/inside"))
    );
    assert!(
        stage
            .part("inside/a.docx/inside/word/document.xml", 0, 9)
            .await
            .is_err()
    );
    assert_eq!(
        stage
            .part("inside/b.epub/inside/c.html", 0, 9)
            .await
            .unwrap(),
        b"<p>"
    );
}

/// Somebody saves it again and again. Whoever opens something in it meanwhile gets
/// what is there now, and never an error. If it changes once they are reading, that
/// ends, and two are never mixed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reading_goes_on_while_somebody_saves() {
    let version = |n: usize| {
        let text = format!("version {n} ").repeat(n % 7 * 400 + 1);
        (zip(&[In("note.txt", text.as_bytes(), true)]), text)
    };
    let stage = Arc::new(Stage::with(version(0).0).await);
    let saves = tokio::spawn({
        let stage = stage.clone();
        async move {
            for n in 1.. {
                stage.write(version(n).0).await;
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
            }
        }
    });
    let mut whole = 0;
    for _ in 0..400 {
        let cx = stage.rig.cx("sam", Level::Read);
        let opened = stage.files.read_from(&cx, "inside/note.txt", 0).await;
        let mut from = opened.expect("it opens").from;
        let mut text = Vec::new();
        if from.read_to_end(&mut text).await.is_err() {
            continue;
        }
        whole += 1;
        let text = String::from_utf8(text).unwrap();
        let n = text.split(' ').nth(1).unwrap().parse().unwrap();
        assert!(text == version(n).1, "a mix of two: {text:.60}");
        assert_eq!(stage.names("inside").await, ["inside/note.txt"]);
    }
    assert!(whole > 200, "only {whole} could be read");
    saves.abort();
}
