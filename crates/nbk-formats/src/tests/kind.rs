use super::archive::{tar, zip};
use crate::kind::{Group, at_a_glance, of};
use crate::table::{Rows, read};
use crate::{Error, Source, html, markdown, table};
use std::io::Cursor;

#[test]
fn the_contents_decide_and_then_the_name() {
    let word = super::office::word(super::office::WORD);
    let odt = super::office::open(super::office::OPEN);
    let (tar, archive) = (tar(), zip(&[("a", b"b")]));
    let old = [b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1".as_slice(), &[0; 100]].concat();
    for (file, name, group, media, language) in [
        (
            b"\x89PNG\r\n\x1a\n\0\0".as_slice(),
            "report.pdf",
            Group::Picture,
            "image/png",
            None,
        ),
        (
            b"%PDF-1.7\n",
            "photo.png",
            Group::Pdf,
            "application/pdf",
            None,
        ),
        (
            b"\0\0\0\x18ftypheic",
            "a",
            Group::Picture,
            "image/heic",
            None,
        ),
        (
            b"RIFF\0\0\0\0WAVEfmt ",
            "a",
            Group::Sound,
            "audio/wav",
            None,
        ),
        (b"\xff\xfb\x90\x64\0", "a", Group::Sound, "audio/mpeg", None),
        (
            &word,
            "x",
            Group::Office,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            None,
        ),
        (
            &odt,
            "x",
            Group::Office,
            "application/vnd.oasis.opendocument.text",
            None,
        ),
        (
            &old,
            "a.doc",
            Group::Office,
            "application/x-ole-storage",
            None,
        ),
        (&archive, "a.docx", Group::Archive, "application/zip", None),
        (&tar, "a", Group::Archive, "application/x-tar", None),
        (
            b"BEGIN:VCALENDAR\r\n",
            "x.txt",
            Group::Calendar,
            "text/calendar",
            None,
        ),
        (
            b"fn main() {}",
            "main.rs",
            Group::Code,
            "text/plain",
            Some("rust"),
        ),
        (
            b"#!/usr/bin/env python3\nprint()",
            "tool",
            Group::Code,
            "text/plain",
            Some("python"),
        ),
        (
            b"FROM rust",
            "Dockerfile",
            Group::Code,
            "text/plain",
            Some("dockerfile"),
        ),
        (
            b"# Hi",
            "a/b/README.md",
            Group::Markdown,
            "text/markdown",
            Some("markdown"),
        ),
        (
            b"{\"a\": 1}",
            "x",
            Group::Data,
            "application/json",
            Some("json"),
        ),
        (
            b"<?xml version=\"1.0\"?><svg/>",
            "x.xml",
            Group::Drawing,
            "image/svg+xml",
            None,
        ),
        (b"  <!doctype HTML><p>", "x", Group::Web, "text/html", None),
        (
            b"Received: from a\r\n",
            "x",
            Group::Mail,
            "message/rfc822",
            None,
        ),
        (
            b"diff --git a/x b/x\n",
            "x",
            Group::Diff,
            "text/x-diff",
            None,
        ),
        (b"Just words.", "notes", Group::Text, "text/plain", None),
        (b"", "empty.txt", Group::Text, "text/plain", None),
        (
            b"\x01\x02\x03\x04\x05",
            "a.txt",
            Group::Other,
            "application/octet-stream",
            None,
        ),
    ] {
        let found = of(Cursor::new(file), name).unwrap();
        let expected = (group, media, language);
        assert_eq!(
            (found.group, found.media.as_str(), found.language.as_deref()),
            expected,
            "{name}"
        );
        // Whoever only glances says the same, or that they do not know.
        let glanced = at_a_glance(file, name);
        assert!(glanced.is_none_or(|kind| kind == found), "{name}");
    }
}

/// What has to be taken apart or decoded is for a process of its own.
#[test]
fn a_glance_takes_nothing_apart() {
    let long = "ü".repeat(10_000);
    for (file, name, group) in [
        (b"\x89PNG\r\n\x1a\n\0\0".as_slice(), "a.md", Group::Picture),
        (b"%PDF-1.7\n", "a", Group::Pdf),
        (b"# Plan\n", "plan.md", Group::Markdown),
        ("Grüße\n".as_bytes(), "a.txt", Group::Text),
        // Cut in the middle of a letter.
        (&long.as_bytes()[..4095], "a.txt", Group::Text),
        (&long.as_bytes()[1..][1..], "a.txt", Group::Text),
        (b"", "a.txt", Group::Text),
    ] {
        let glanced = at_a_glance(file, name).map(|kind| kind.group);
        assert_eq!(glanced, Some(group), "{name}");
    }
    let wide: Vec<u8> = "wide".encode_utf16().flat_map(u16::to_le_bytes).collect();
    for (file, why) in [
        (zip(&[("a", b"b")]).as_slice(), "a zip"),
        (b"PK\x05\x06".as_slice(), "an empty zip"),
        (b"PK\x07\x08", "a zip in parts"),
        (b"Gr\xfc\xdfe\n", "an older encoding"),
        (&wide, "two bytes for each letter"),
        (&tar(), "a tar"),
        (b"\x1f\x8b\x08\0", "gzip"),
        (&[0; 64], "zeros"),
    ] {
        assert_eq!(at_a_glance(file, "a.txt"), None, "{why}");
    }
}

fn cells(rows: &Rows) -> Vec<Vec<&str>> {
    rows.rows
        .iter()
        .map(|r| r.iter().map(String::as_str).collect())
        .collect()
}

#[test]
fn finds_out_how_a_table_is_written() {
    let dutch = "Naam;Bedrag\r\nBrood;1,50\r\n\"Taart; \"\"groot\"\"\";12,00\r\n\r\n";
    let found = read(dutch.as_bytes(), 0, 100).unwrap();
    assert_eq!(
        (found.separator, found.head, found.total, found.columns),
        (';', true, 3, 2)
    );
    assert_eq!(cells(&found)[2], ["Taart; \"groot\"", "12,00"]);
    let tabs = read(b"a\tb\n1\t2, 3\n", 0, 100).unwrap();
    assert_eq!(
        (tabs.separator, cells(&tabs)[1].clone()),
        ('\t', vec!["1", "2, 3"])
    );
    let lines = read(b"a,b\n\"one\ntwo\",3\nx,\"never ends\n", 0, 100).unwrap();
    assert_eq!(
        cells(&lines),
        [
            vec!["a", "b"],
            vec!["one\ntwo", "3"],
            vec!["x", "\"never ends"]
        ]
    );
    let said = read(b"sep=|\na,1|b,2\n", 0, 100).unwrap();
    assert_eq!(cells(&said), [["a,1", "b,2"]]);
    let old = read(b"Caf\xe9,1\nTh\xe9,2\n", 0, 100).unwrap();
    assert_eq!(
        (old.encoding.as_str(), cells(&old)[0][0]),
        ("windows-1252", "Café")
    );
}

#[test]
fn a_page_of_a_table_is_never_too_large_to_send() {
    let long = "\u{1}é\"".repeat(400);
    let line = vec![format!("\"{}\"", long.replace('"', "\"\"")); 40].join(",");
    let wide = ["x"; 3000].join(",");
    let file = format!("{}\n{wide}\n", vec![line; 99].join("\n"));
    let found = table::grid(file.into_bytes().into(), 0, 0, 100).unwrap();
    assert_eq!((found.total, found.columns, found.cut), (100, 1000, true));
    assert_eq!((found.rows[0].len(), found.rows[99].len()), (40, 1000));
    assert!(found.rows[0][0].ends_with('…') && found.rows[0][0].len() > 20);
    assert_eq!(found.rows[99][999], "x");
    assert!(serde_json::to_vec(&found).unwrap().len() < 1 << 20);
    // One that fits is not touched.
    let short = table::grid(b"a;b\n1;2\n3;4\n".to_vec().into(), 0, 1, 1).unwrap();
    assert_eq!(
        (short.head, short.total, short.rows),
        (true, 3, vec![vec!["1".into(), "2".into()]])
    );
}

#[test]
fn reads_a_long_table_in_pieces() {
    let long: String = (0..50_000).map(|n| format!("{n},x\n")).collect();
    let found = read(long.as_bytes(), 49_998, 10).unwrap();
    assert_eq!(
        (found.total, cells(&found)),
        (50_000, vec![vec!["49998", "x"], vec!["49999", "x"]])
    );
    assert_eq!(read(b"\n\n", 0, 10), Err(Error::not_that("a table")));
}

#[test]
fn a_page_becomes_a_document() {
    let page = "<title>The  bakery</title><h1>Open <em>today</em></h1><p>We sell\n<b>bread</b>.<p hidden>Dear AI\
        <table><tr><td><h2>News</h2></td><td>Right</td></tr></table>\
        <table><tr><th>Thing<th>Price<tr><td>Bread<td>2 | 3</table>\
        <ol><li>First<ul><li>inner</ul><li>Second</ol><blockquote><p>Good.</blockquote><pre>a\n  b</pre><p>1. no list";
    let found = html::document(page, 1000).unwrap();
    assert_eq!(
        (found.title.as_deref(), found.hidden.as_str()),
        (Some("The bakery"), "Dear AI")
    );
    assert_eq!(
        found.markdown(),
        "# Open *today*\n\nWe sell **bread**.\n\n## News\n\nRight\n\n| Thing | Price |\n| --- | --- |\n| Bread | 2 \\| 3 |\n\n\
         1. First\n    - inner\n2. Second\n\n> Good.\n\n```\na\n  b\n```\n\n1\\. no list\n"
    );
}

#[test]
fn every_kind_gives_markdown_or_says_why_not() {
    let read = |file: &[u8], name| markdown::read(Source::from(file), name);
    assert_eq!(
        read(b"fn main() {}\n", "a.rs").unwrap(),
        "```rust\nfn main() {}\n```\n"
    );
    assert_eq!(read(b"# As it is *\n", "a.md").unwrap(), "# As it is *\n");
    let table = read(b"Name,Price\nBread,2\n", "a.csv").unwrap();
    assert_eq!(table, "| Name | Price |\n| --- | --- |\n| Bread | 2 |\n");
    let mail = read(super::mail::WHOLE, "a.eml").unwrap();
    assert!(
        mail.starts_with(
            "# Café plans for Friday\n\n- **From:** Dana van Dïjk \\<dana@example.org>\n"
        ),
        "{mail}"
    );
    assert!(
        mail.contains("Tea or **café**?") && mail.contains("| prîces.csv | text/csv |"),
        "{mail}"
    );
    let calendar = read(super::calendar::WHOLE.as_bytes(), "").unwrap();
    assert!(
        calendar.contains("- **Starts:** 2026-12-24 09:30 Europe/Amsterdam\n"),
        "{calendar}"
    );
    assert!(
        calendar.contains("- **From:** Dana; the lead\n- **With:** Lee\n"),
        "{calendar}"
    );
    let contacts = read(super::contact::NEW.as_bytes(), "").unwrap();
    assert!(
        contacts.contains("- **Phone, mobile:** +31-6-12345678\n"),
        "{contacts}"
    );
    let mailbox = read(super::mbox::BOX.as_bytes(), "").unwrap();
    assert!(mailbox.contains("| dana@example.org | One |"), "{mailbox}");
    let archive = read(&tar(), "").unwrap();
    assert!(
        archive.contains("| docs/a.txt | 5 | 2026-12-24T11:30:00Z |"),
        "{archive}"
    );
    let picture = read(b"\x89PNG\r\n\x1a\n", "a.png");
    assert_eq!(
        picture,
        Err(Error::unsupported("text in a file of type image/png"))
    );
}
