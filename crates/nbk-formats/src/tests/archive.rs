use crate::archive::{Packing, TAIL, list, one, zip_end, zip_list};
use crate::{Error, Limit};
use flate2::write::{DeflateEncoder, GzEncoder};
use flate2::{Compression, Crc};
use std::io::{Cursor, Write};

/// A zip file as other programs write it.
pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let mut packed = DeflateEncoder::new(Vec::new(), Compression::fast());
        packed.write_all(bytes).unwrap();
        let packed = packed.finish().unwrap();
        let mut sum = Crc::new();
        sum.update(bytes);
        // Version, flags, method, time and day: 2026-12-24 12:30.
        let mut same = vec![20, 0, 0, 8, 8, 0, 0xc0, 0x63, 0x98, 0x5d];
        same.extend(sum.sum().to_le_bytes());
        same.extend((packed.len() as u32).to_le_bytes());
        same.extend((bytes.len() as u32).to_le_bytes());
        same.extend((name.len() as u16).to_le_bytes());
        same.extend([0, 0]);
        let at = out.len() as u32;
        out.extend(b"PK\x03\x04");
        out.extend(&same);
        out.extend(name.as_bytes());
        out.extend(packed);
        list.extend(b"PK\x01\x02\x14\0");
        list.extend(same);
        list.extend([0; 10]);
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

/// One file or folder of a tar.
fn tar_entry(name: &str, kind: u8, bytes: &[u8]) -> Vec<u8> {
    let mut head = [0_u8; 512];
    head[..name.len()].copy_from_slice(name.as_bytes());
    head[124..135].copy_from_slice(format!("{:011o}", bytes.len()).as_bytes());
    head[136..147].copy_from_slice(format!("{:011o}", 1_798_111_800).as_bytes());
    head[156] = kind;
    head[257..262].copy_from_slice(b"ustar");
    head[148..156].fill(b' ');
    let sum: u32 = head.iter().map(|b| u32::from(*b)).sum();
    head[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    let mut out = head.to_vec();
    out.extend(bytes);
    out.resize(out.len().next_multiple_of(512), 0);
    out
}

pub fn tar() -> Vec<u8> {
    let long = format!("{}/end.txt", "folder/".repeat(30).trim_end_matches('/'));
    let note = format!("path={long}\n");
    // The length counts itself.
    let note = format!("{} {note}", note.len() + 4);
    [
        tar_entry("docs/", b'5', b""),
        tar_entry("docs/a.txt", b'0', b"hello"),
        tar_entry("pax", b'x', note.as_bytes()),
        tar_entry("cut off", b'0', b"far down"),
        tar_entry("../../etc/passwd", b'0', b"root"),
        vec![0; 1024],
    ]
    .concat()
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut out = GzEncoder::new(Vec::new(), Compression::fast());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

fn paths(file: &[u8]) -> Vec<String> {
    let found = list(Cursor::new(file)).unwrap();
    assert!(!found.cut);
    found.entries.into_iter().map(|e| e.path).collect()
}

#[test]
fn lists_a_zip_and_reads_one_file() {
    let file = zip(&[
        ("docs/", b""),
        ("docs/a.txt", b"hello"),
        ("b\\c.txt", b"there"),
    ]);
    let found = list(Cursor::new(&file)).unwrap();
    let all: Vec<_> = found
        .entries
        .iter()
        .map(|e| (e.path.as_str(), e.folder, e.bytes))
        .collect();
    assert_eq!(
        all,
        [
            ("docs", true, 0),
            ("docs/a.txt", false, 5),
            ("b/c.txt", false, 5)
        ]
    );
    assert_eq!(
        found.entries[1].modified.as_deref(),
        Some("2026-12-24T12:30:00")
    );
    assert_eq!(one(Cursor::new(&file), 1, 100).unwrap(), b"hello");
    assert_eq!(
        one(Cursor::new(&file), 9, 100),
        Err(Error::missing("entry 9"))
    );
    // A program that unpacks itself has something in front.
    let file = [b"MZ this runs".as_slice(), &file].concat();
    assert_eq!(one(Cursor::new(&file), 2, 100).unwrap(), b"there");
}

#[test]
fn lists_a_tar_packed_or_not() {
    let long = format!("{}/end.txt", "folder/".repeat(30).trim_end_matches('/'));
    for file in [tar(), gzip(&tar())] {
        assert_eq!(paths(&file), ["docs", "docs/a.txt", &long, "etc/passwd"]);
        assert_eq!(one(Cursor::new(&file), 1, 100).unwrap(), b"hello");
        assert_eq!(one(Cursor::new(&file), 2, 100).unwrap(), b"far down");
    }
    let found = list(Cursor::new(tar())).unwrap();
    assert_eq!(
        found.entries[1].modified.as_deref(),
        Some("2026-12-24T11:30:00Z")
    );
    let plain = gzip(b"only text");
    assert_eq!(one(Cursor::new(&plain), 0, 100).unwrap(), b"only text");
}

#[test]
fn no_path_leads_out_of_the_folder() {
    let file = zip(&[
        ("../../a", b""),
        ("/etc/b", b""),
        ("C:\\Windows\\c", b""),
        ("..", b""),
    ]);
    assert_eq!(paths(&file), ["a", "etc/b", "C_/Windows/c"]);
}

#[test]
fn a_file_that_unpacks_to_far_more_is_stopped() {
    let bomb = vec![0; 20_000_000];
    let file = zip(&[("bomb", &bomb)]);
    assert!(file.len() < 200_000);
    let too_much = Err(Error::too_much(Limit::Output));
    assert_eq!(one(Cursor::new(&file), 0, 1_000_000), too_much);
    assert_eq!(one(Cursor::new(gzip(&bomb)), 0, 1_000_000), too_much);
    // Also if it says that it is small.
    let mut lying = file;
    let at = lying.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    lying[at + 24..at + 28].copy_from_slice(&5_u32.to_le_bytes());
    assert_eq!(one(Cursor::new(&lying), 0, 1_000_000), too_much);
}

#[test]
fn damaged_and_locked_files_say_so() {
    let good = zip(&[("a.txt", b"hello hello hello")]);
    let mut wrong_sum = good.clone();
    let at = good.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    wrong_sum[at + 16] ^= 1;
    assert!(matches!(
        one(Cursor::new(&wrong_sum), 0, 100),
        Err(Error::Damaged { .. })
    ));
    let mut locked = good.clone();
    locked[at + 8] |= 1;
    assert!(list(Cursor::new(&locked)).unwrap().entries[0].locked);
    assert!(matches!(
        one(Cursor::new(&locked), 0, 100),
        Err(Error::Unsupported { .. })
    ));
    // The last two bytes only say that there is no note.
    for end in 0..good.len() - 2 {
        assert!(list(Cursor::new(&good[..end])).is_err(), "at {end}");
    }
    // A tar has no list, so its first files are still there.
    let tar = tar();
    let found = list(Cursor::new(&tar[..1700])).unwrap();
    assert!(found.cut);
    assert_eq!(found.entries.len(), 2);
    assert!(list(Cursor::new(b"nothing of the kind")).is_err());
}

/// A size that has no next full block.
#[test]
fn a_tar_with_the_largest_number_there_is() {
    for kind in *b"0xLgK" {
        let mut file = tar_entry("a", kind, b"b");
        file[124..136].copy_from_slice(b"\x80\0\0\0\xff\xff\xff\xff\xff\xff\xff\xff");
        file[148..156].fill(b' ');
        let sum: u32 = file[..512].iter().map(|b| u32::from(*b)).sum();
        file[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        // Whatever it says, as long as it says something.
        let _ = list(Cursor::new(&file));
        assert!(one(Cursor::new(&file), 0, 1000).is_err());
    }
}

#[test]
fn a_zip_is_listed_from_its_end_alone() {
    let long = vec![7; 300_000];
    let mut file = zip(&[("a.txt", b"hello"), ("deep/b.bin", &long)]);
    file.splice(..0, *b"MZ this runs");
    let from = file.len().saturating_sub(TAIL as usize);
    let end = zip_end(&file[from..], file.len() as u64).unwrap();
    let list_at = end.at as usize;
    let found = zip_list(&file[list_at..list_at + end.long as usize], &end).unwrap();
    assert_eq!(found, list(Cursor::new(&file)).unwrap());
    // Each file is where it says, behind a head of its own.
    let kept = found.entries[1].kept.clone().unwrap();
    assert_eq!(kept.packing, Packing::Deflate);
    assert!(file[kept.at as usize..].starts_with(b"PK\x03\x04"));
    assert_eq!(kept.sum, crc32fast::hash(&long));
    // Whatever is cut off or wrong gives an error and nothing worse.
    for end in 0..200 {
        let _ = zip_end(&file[file.len() - end..], file.len() as u64);
    }
    assert!(zip_end(&file, 5).is_err());
    // A tar says where its files are, also if it is packed.
    for file in [tar(), gzip(&tar())] {
        let found = list(Cursor::new(&file)).unwrap();
        assert_eq!(found.packed, file.starts_with(b"\x1f\x8b"));
        let kept = found.entries[1].kept.clone().unwrap();
        let at = kept.at as usize;
        assert_eq!(&tar()[at..at + kept.long as usize], b"hello");
    }
}

#[test]
fn a_path_that_never_ends_is_left_out() {
    let deep = "a/".repeat(5000) + "b.txt";
    let long = "x".repeat(60_000);
    let file = zip(&[(&deep, b"1"), ("c/d.txt", b"2"), (&long, b"3")]);
    let found = list(Cursor::new(&file)).unwrap();
    assert_eq!((found.entries.len(), found.cut), (2, true));
    assert_eq!(found.entries[0].path, "c/d.txt");
    // A name that is only long is made shorter.
    assert!(found.entries[1].path.len() < 300);
}
