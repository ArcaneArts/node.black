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
    let mut file = sample("file");
    // A new file is empty, and the name of one here says nothing.
    file.steps = vec![
        (
            "set_value",
            json!({ "at": "", "typed": "80", "as": "yaml" }),
        ),
        (
            "set_value",
            json!({ "at": "", "value": "no", "as": "yaml" }),
        ),
    ];
    let samples = vec![sample("folder"), file];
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
        [
            "inside/red.png/about.json",
            "inside/red.png/preview.jpg",
            "inside/red.png/small.jpg"
        ]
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

/// A letter with a page, a picture in it, a counter of readers, and a file.
const LETTER: &str = "Received: by mx\r\nFrom: Dana Fox <dana@example.org>\r\nTo: lee@example.org\r\nSubject: Paint\r\nDate: Thu, 24 Dec 2026 12:30:00 +0100\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=x\r\n\r\n--x\r\nContent-Type: text/html\r\n\r\n<p onclick=a()>Look <img src='cid:roof&1'><img src='https://eve.test/big.png' width=300 height=99><img src='https://eve.test/1.gif' width=1 height=1></p>\r\n--x\r\nContent-Type: image/png\r\nContent-ID: <roof&1>\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n--x\r\nContent-Type: text/csv\r\nContent-Disposition: attachment; filename=\"costs.csv\"\r\n\r\nWhat,Euro\r\nPaint,3\r\n--x--\r\n";

#[tokio::test]
async fn a_letter_is_taken_apart() {
    let rig = file(LETTER.as_bytes()).await;
    assert_eq!(
        names(&rig, "").await.unwrap(),
        ["about.json", "parts/", "text.md"]
    );
    let parts = names(&rig, "parts").await.unwrap();
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert!(parts[0].ends_with("-picture.png") && parts[1].ends_with("-costs.csv"));
    let costs = read(&rig, &parts[1]).await.unwrap();
    assert!(costs.starts_with("What,Euro"), "{costs}");
    let table = read(&rig, &format!("{}/table/0/0", parts[1]))
        .await
        .unwrap();
    assert!(table.contains("Paint"), "{table}");

    let letter: Value = serde_json::from_str(&read(&rig, "letter.json").await.unwrap()).unwrap();
    assert_eq!(letter["subject"], "Paint");
    assert_eq!(
        letter["from"],
        json!([{ "name": "Dana Fox", "address": "dana@example.org" }])
    );
    assert_eq!(letter["at"], json!(1_798_111_800_000_i64));
    // The picture is in the page, and so it is not a file as well.
    assert_eq!(letter["files"].as_array().unwrap().len(), 1);
    assert_eq!(letter["files"][0]["path"], json!(parts[1]));
    let html = letter["html"].as_str().unwrap();
    assert!(
        html.contains(&format!("data-picture=\"{}\"", parts[0])),
        "{html}"
    );
    assert!(
        !html.contains("onclick") && !html.contains("eve.test"),
        "{html}"
    );
    // One picture from outside is worth a word. The other only counts readers.
    assert_eq!(letter["outside"], 1);
    assert_eq!(html.matches("data-outside").count(), 1, "{html}");

    for wrong in [
        "parts/99-a",
        "parts/x",
        "parts/1-a/",
        "mails/0.eml",
        "people.json",
    ] {
        assert!(read(&rig, wrong).await.is_err(), "{wrong}");
    }
    assert!(names(&rig, "mails").await.is_err());
}

#[tokio::test]
async fn a_mailbox_is_a_list_of_letters() {
    let one = |n: u32| {
        format!(
            "From a@b Thu Dec 24 12:00:0{n} 2026\nFrom: Sam <sam@example.org>\nSubject: Letter {n}\nDate: Thu, 24 Dec 2026 12:0{n}:00 +0000\n\nHello {n}\n\n"
        )
    };
    let rig = file((0..5).map(one).collect::<String>().as_bytes()).await;
    assert_eq!(
        names(&rig, "").await.unwrap(),
        ["about.json", "mails/", "text.md"]
    );
    let cx = rig.cx("sam", Level::Read);
    // Two at a time, each page from where the last one ended.
    let (mut all, mut after) = (Vec::new(), None::<String>);
    loop {
        let page = Files::default()
            .list(&cx, "mails", after.as_deref(), 2)
            .await;
        let page = page.unwrap();
        let Some(last) = page.last() else { break };
        after = Some(last.path.clone());
        all.extend(page);
    }
    let subjects: Vec<_> = all.iter().map(|one| one.facts["subject"].clone()).collect();
    assert_eq!(
        subjects,
        (0..5)
            .map(|n| json!(format!("Letter {n}")))
            .collect::<Vec<_>>()
    );
    assert_eq!(all[1].facts["from"], "Sam");
    assert_eq!(all[1].changed, Some(1_798_113_660_000));
    let letter = read(&rig, &format!("{}/letter.json", all[3].path))
        .await
        .unwrap();
    assert!(letter.contains("Hello 3"), "{letter}");
    let text = read(&rig, &format!("{}/text.md", all[4].path))
        .await
        .unwrap();
    assert!(text.contains("Hello 4"), "{text}");
    assert!(read(&rig, "mails/999999.eml").await.is_err());
}

#[tokio::test]
async fn contacts_are_people() {
    let rig = file(
        b"BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Lee Park\r\nTEL;TYPE=CELL:+1 555 0100\r\nEND:VCARD\r\n",
    )
    .await;
    let people: Value = serde_json::from_str(&read(&rig, "people.json").await.unwrap()).unwrap();
    assert_eq!(people[0]["name"], "Lee Park");
    assert_eq!(people[0]["phones"][0]["value"], "+1 555 0100");
}

/// Red, 1000 by 500 pixels. Made by us.
const RED: &[u8] = include_bytes!("red.png");

#[tokio::test]
async fn a_picture_has_a_small_copy_and_says_how_large_it_is() {
    let rig = file(RED).await;
    let all = ["about.json", "preview.jpg", "small.jpg"];
    assert_eq!(names(&rig, "").await.unwrap(), all);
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

/// A photo as iPhones take them, red and blue, 192 by 64 pixels. Made by us.
const HEIC: &[u8] = include_bytes!("../../../crates/nbk-formats/tests/two.heic");

#[tokio::test]
async fn what_a_browser_cannot_show_has_a_copy_and_stays_what_it_is() {
    let rig = file(HEIC).await;
    let bytes = async |rig: &Rig, at: &str| -> Result<Vec<u8>> {
        let cx = rig.cx("sam", Level::Read);
        let mut body = Files::default().read(&cx, at).await?;
        let mut out = Vec::new();
        body.from.read_to_end(&mut out).await.unwrap();
        Ok(out)
    };
    let copy = bytes(&rig, "preview.jpg").await.unwrap();
    let size = nbk_formats::photo::read(std::io::Cursor::new(&copy)).unwrap();
    assert_eq!((size.width, size.height), (192, 64));
    // In an archive as well, and the same.
    let packed = file(&tar(&[("jetty.heic", HEIC)])).await;
    let inside = bytes(&packed, "inside/jetty.heic/preview.jpg").await;
    assert_eq!(inside.unwrap(), copy);
    let cx = rig.cx("sam", Level::Read);
    assert_eq!(cx.contents().await.unwrap().unwrap(), HEIC);

    // Without a program for films there are no copies of them, and it says so.
    let film = file(b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom").await;
    let said = bytes(&film, "plays.json").await;
    assert!(matches!(said, Err(Error::Unsupported { .. })), "{said:?}");
    let about = String::from_utf8(bytes(&film, "about.json").await.unwrap()).unwrap();
    assert!(!about.contains("copies"), "{about}");
    for at in ["plays.mp4", "plays.m4a", "preview.jpg"] {
        let got = bytes(&film, at).await;
        assert!(matches!(got, Err(Error::NotFound { .. })), "{at}: {got:?}");
    }
}
