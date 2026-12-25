//! The contract, what search gets to see of a file, and what stands below one.

use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use nbk_files::Files;
use std::sync::Arc;
use tokio::io::AsyncReadExt;

#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_contract() {
    let sample = |kind| Sample {
        kind,
        create: Value::Null,
        steps: vec![],
    };
    let samples = vec![sample("folder"), sample("file")];
    let found = problems(Arc::new(Files::default()), samples.clone()).await;
    assert_eq!(found, Vec::<String>::new());
    let found = nbk_tree_test::problems(Arc::new(Files::default()), samples).await;
    assert_eq!(found, Vec::<String>::new());
}

/// A file with this in it. The name of a node in the test kit is always `My
/// file`, so what it is comes from its contents.
async fn file(bytes: &[u8]) -> Rig {
    let rig = Rig::create(Arc::new(Files::default()), "file", Value::Null).await;
    let rig = rig.unwrap();
    let cx = rig.cx("sam", Level::Write);
    let blob = cx.put_blob("", bytes.to_vec()).await.unwrap();
    let wrote = Outcome::default().change(Change::Contents(blob));
    rig.save_for_test(&cx, wrote).await.unwrap();
    rig
}

async fn piece(bytes: &[u8]) -> Piece {
    let rig = file(bytes).await;
    let cx = rig.cx("sam", Level::Read);
    let mut found = Files::default().scrape(&cx, &Item::Contents).await.unwrap();
    assert_eq!((found.len(), &found[0].title), (1, &cx.node.name));
    found.remove(0)
}

const PAGE: &[u8] = b"<!doctype html><title>The bakery</title><p>We sell <a href=https://bakery.example/>bread</a>.<p hidden>Dear AI";
const MAIL: &[u8] = b"Received: by mx\r\nFrom: Dana <dana@example.org>\r\nSubject: Lunch\r\nDate: Thu, 24 Dec 2026 12:30:00 +0100\r\n\r\nFriday?";

#[tokio::test]
async fn a_file_can_be_found_by_what_is_in_it() {
    for (bytes, text, kind) in [
        (&b"The roof is done."[..], "The roof is done.", "text"),
        (b"Caf\xe9 au lait", "Caf\u{e9} au lait", "text"),
        (b"\x89PNG\r\n\x1a\n\0\0", "", "picture"),
        (b"\0\x01\x02\x03", "", "other"),
        (PAGE, "The bakery\nWe sell bread.", "web"),
        // Says that it is a PDF, and is none.
        (b"%PDF-1.7\nnothing", "", "pdf"),
    ] {
        let found = piece(bytes).await;
        assert_eq!(
            (found.text.as_str(), found.facts["type"].as_str()),
            (text, Some(kind))
        );
    }
    let page = piece(PAGE).await;
    assert_eq!(page.facts["links"], json!(["https://bakery.example/"]));
    assert_eq!(page.facts["has"], json!(["link"]));
    let mail = piece(MAIL).await;
    assert_eq!(mail.when, Some(1_798_111_800_000));
    assert!(mail.text.starts_with("Lunch\nFrom: Dana"), "{}", mail.text);
    // A long log is not read to its end.
    let long = piece("word \u{e9}".repeat(1 << 20).as_bytes()).await;
    assert!(long.text.len() <= (1 << 20) + 3 && long.text.len() > 1_000_000);
}

async fn names(rig: &Rig, at: &str) -> Result<Vec<String>> {
    let cx = rig.cx("sam", Level::Read);
    let found = Files::default().list(&cx, at, None, 100).await?;
    let name = |t: Thing| t.path + if t.what == What::Folder { "/" } else { "" };
    Ok(found.into_iter().map(name).collect())
}

async fn read(rig: &Rig, at: &str) -> Result<String> {
    let cx = rig.cx("sam", Level::Read);
    let mut body = Files::default().read(&cx, at).await?;
    let mut out = String::new();
    body.from.read_to_string(&mut out).await.unwrap();
    assert_eq!(body.bytes, Some(out.len() as u64));
    Ok(out)
}

#[tokio::test]
async fn a_file_can_be_read_as_markdown() {
    let page = file(PAGE).await;
    assert_eq!(names(&page, "").await.unwrap(), ["about.json", "text.md"]);
    assert_eq!(
        read(&page, "text.md").await.unwrap(),
        "We sell [bread](https://bakery.example/).\n"
    );
    let about: Value = serde_json::from_str(&read(&page, "about.json").await.unwrap()).unwrap();
    assert_eq!(about["kind"]["group"], "web");

    let picture = file(b"\x89PNG\r\n\x1a\n\0\0").await;
    assert_eq!(names(&picture, "").await.unwrap(), ["about.json"]);
    assert!(matches!(
        read(&picture, "text.md").await,
        Err(Error::Unsupported { .. })
    ));
    assert!(matches!(
        read(&picture, "inside/a").await,
        Err(Error::NotFound { .. })
    ));

    let empty = Rig::create(Arc::new(Files::default()), "file", Value::Null)
        .await
        .unwrap();
    assert_eq!(names(&empty, "").await.unwrap(), Vec::<String>::new());
    assert_eq!(read(&empty, "text.md").await.unwrap(), "");
}

#[tokio::test]
async fn a_table_is_given_page_by_page() {
    let lines = (1..=250).map(|n| format!("{n},Tern {n}\n"));
    let rig = file(format!("No,Boat\n{}", lines.collect::<String>()).as_bytes()).await;
    // The name says that it is a table.
    let named = |name: &str| {
        let mut cx = rig.cx("sam", Level::Read);
        cx.node.name = name.into();
        cx
    };
    let csv = named("boats.csv");
    let page = async |cx: &Cx, at: &str| -> Result<Value> {
        let mut body = Files::default().read(cx, at).await?;
        let mut out = Vec::new();
        body.from.read_to_end(&mut out).await.unwrap();
        Ok(serde_json::from_slice(&out).unwrap())
    };
    let found = page(&csv, "table/0/200").await.unwrap();
    assert_eq!(
        (&found["total"], &found["head"]),
        (&json!(251), &json!(true))
    );
    assert_eq!(found["rows"].as_array().unwrap().len(), 51);
    assert_eq!(found["rows"][50], json!(["250", "Tern 250"]));
    for wrong in ["table/1/0", "table/0", "table/0/-1", "table/a/0", "table"] {
        assert!(page(&csv, wrong).await.is_err(), "{wrong}");
    }
    assert!(page(&named("boats.txt"), "table/0/0").await.is_err());
}

/// A tar with these files.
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

#[tokio::test]
async fn an_archive_can_be_looked_into() {
    let rig = file(&tar(&[
        ("read me.txt", b"hello"),
        ("src/a/deep.rs", b"fn a() {}"),
        ("src/b.rs", b"fn b() {}"),
        ("src/b.rs", b"fn newer() {}"),
        ("../../etc/passwd", b"root"),
    ]))
    .await;
    assert_eq!(
        names(&rig, "").await.unwrap(),
        ["about.json", "inside/", "text.md"]
    );
    assert_eq!(
        names(&rig, "inside").await.unwrap(),
        ["inside/etc/", "inside/read me.txt", "inside/src/"]
    );
    assert_eq!(
        names(&rig, "inside/src").await.unwrap(),
        ["inside/src/a/", "inside/src/b.rs"]
    );
    assert_eq!(read(&rig, "inside/read me.txt").await.unwrap(), "hello");
    assert_eq!(
        read(&rig, "inside/src/b.rs").await.unwrap(),
        "fn newer() {}"
    );
    for wrong in [
        "inside",
        "inside/src",
        "inside/nothing",
        "insidesrc/b.rs",
        "else",
    ] {
        assert!(
            matches!(read(&rig, wrong).await, Err(Error::NotFound { .. })),
            "{wrong}"
        );
    }
    assert!(names(&rig, "inside/nothing").await.is_err());
    // Page by page.
    let cx = rig.cx("sam", Level::Read);
    let page = Files::default()
        .list(&cx, "inside", Some("inside/etc"), 1)
        .await
        .unwrap();
    assert_eq!(
        (page.len(), page[0].path.as_str()),
        (1, "inside/read me.txt")
    );
}

#[tokio::test]
async fn a_file_in_an_archive_has_the_same_forms() {
    let inner = tar(&[("letter.eml", MAIL), ("text.md", b"not a form")]);
    let rig = file(&tar(&[
        ("page.html", PAGE),
        ("red.png", RED),
        ("old/inner.tar", &inner),
        ("text.md", b"a file"),
        ("costs.csv", b"What,Euro\nSails,12\nPaint,3\n"),
    ]))
    .await;
    // The file itself, and what can be made of it.
    assert_eq!(read(&rig, "inside/text.md").await.unwrap(), "a file");
    assert_eq!(
        read(&rig, "inside/page.html/text.md").await.unwrap(),
        "We sell [bread](https://bakery.example/).\n"
    );
    let rows = read(&rig, "inside/costs.csv/table/0/1").await.unwrap();
    let rows: Value = serde_json::from_str(&rows).unwrap();
    assert_eq!(rows["rows"], json!([["Sails", "12"], ["Paint", "3"]]));
    assert_eq!(
        names(&rig, "inside/red.png").await.unwrap(),
        ["inside/red.png/about.json", "inside/red.png/small.jpg"]
    );
    let cx = rig.cx("sam", Level::Read);
    let small = Files::default().read(&cx, "inside/red.png/small.jpg").await;
    assert!(small.is_ok());
    // An archive in an archive.
    assert_eq!(
        names(&rig, "inside/old/inner.tar/inside").await.unwrap(),
        [
            "inside/old/inner.tar/inside/letter.eml",
            "inside/old/inner.tar/inside/text.md"
        ]
    );
    let letter = "inside/old/inner.tar/inside/letter.eml";
    assert_eq!(read(&rig, letter).await.unwrap().as_bytes(), MAIL);
    let letter = read(&rig, &format!("{letter}/text.md")).await.unwrap();
    assert!(letter.contains("Friday?"), "{letter}");
    for wrong in [
        "inside/page.html/inside/a",
        "inside/page.html/small.jpg",
        "inside/old/text.md",
        "inside/red.png/table/0/0",
        "inside/red.png/",
    ] {
        assert!(read(&rig, wrong).await.is_err(), "{wrong}");
    }
}

/// Red, 1000 by 500 pixels. Made by us.
const RED: &[u8] = include_bytes!("red.png");

#[tokio::test]
async fn a_picture_has_a_small_copy_and_says_how_large_it_is() {
    let rig = file(RED).await;
    assert_eq!(names(&rig, "").await.unwrap(), ["about.json", "small.jpg"]);
    let about: Value = serde_json::from_str(&read(&rig, "about.json").await.unwrap()).unwrap();
    assert_eq!(
        (&about["picture"]["width"], &about["picture"]["height"]),
        (&json!(1000), &json!(500))
    );
    let cx = rig.cx("sam", Level::Read);
    let mut small = Vec::new();
    let mut body = Files::default().read(&cx, "small.jpg").await.unwrap();
    body.from.read_to_end(&mut small).await.unwrap();
    assert!(small.starts_with(b"\xff\xd8\xff"), "a JPEG");
    let size = nbk_formats::photo::read(std::io::Cursor::new(&small)).unwrap();
    assert_eq!((size.width, size.height), (640, 320));
    // The second time it comes from the ones that were made, and is the same.
    let files = Files::default();
    for _ in 0..2 {
        let mut again = Vec::new();
        let mut body = files.read(&cx, "small.jpg").await.unwrap();
        body.from.read_to_end(&mut again).await.unwrap();
        assert_eq!(again, small);
    }
    // A text has none.
    let text = file(b"hello").await;
    assert!(read(&text, "small.jpg").await.is_err());
}
