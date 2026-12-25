//! Pages and databases of Notion.

use crate::stage::Stage;
use nbk_core::ImportState;
use nbk_demo::exports::{self, pack};
use nbk_driver::{Value, json};

const TOP: &str = "/shared/Notion";

/// A small export of our own: names and what is in them.
fn packed(files: &[(String, String)]) -> Vec<u8> {
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_bytes()))
        .collect();
    pack(&files)
}

fn id(n: usize) -> String {
    format!("{n:032x}")
}

async fn text(stage: &Stage, at: &str) -> String {
    let read = stage.ok(&stage.dana, "read", json!({ "ref": at })).await;
    let text = read["text"].as_str();
    text.unwrap_or_else(|| panic!("{at} has no text: {read}"))
        .to_owned()
}

async fn at(stage: &Stage, path: &str) -> String {
    let got = stage.ok(&stage.dana, "get", json!({ "ref": path })).await;
    got["ref"].as_str().unwrap().to_owned()
}

pub async fn pages_become_notes_and_databases_tables() {
    let stage = Stage::new().await;
    let file = stage
        .put(&stage.dana, "/shared", exports::NOTION, exports::notion())
        .await;
    let seen = stage.look(&stage.dana, &file).await;
    assert_eq!(seen.state, ImportState::Ready, "{seen:?}");
    assert_eq!(seen.service, "Notion");
    let holds: Vec<_> = seen
        .holds
        .iter()
        .map(|one| (one.what.as_str(), one.count))
        .collect();
    let expected = [
        ("pages", 2),
        ("pages of rows", 2),
        ("table", 1),
        ("files", 2),
    ];
    assert_eq!(holds, expected);
    let done = stage
        .bring(&stage.dana, &seen.id, "/shared", json!({}))
        .await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    assert_eq!((done.done, done.total), (7, 7));

    // No IDs in the names, and everything where it was.
    let dana = &stage.dana;
    assert_eq!(stage.names(dana, TOP).await, ["Handbook", "Handbook.md"]);
    let inside = stage.names(dana, &format!("{TOP}/Handbook")).await;
    let expected = ["Boats", "Boats, files", "Glue and paint.md", "jetty.png"];
    assert_eq!(inside, expected);

    let glue = at(&stage, &format!("{TOP}/Handbook/Glue and paint.md")).await;
    let boats = at(&stage, &format!("{TOP}/Handbook/Boats")).await;
    let jetty = at(&stage, &format!("{TOP}/Handbook/jetty.png")).await;
    let rows = stage.records(dana, &boats, "row", "pos").await;
    let titles: Vec<_> = rows
        .iter()
        .map(|row| row["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Plover", "Tern", "Gull"]);
    let row = |n: usize| format!("{boats}#row/{}", rows[n]["id"].as_str().unwrap());

    let home = text(&stage, &format!("{TOP}/Handbook.md")).await;
    for part in [
        format!("[Glue and paint]({glue})"),
        format!("[Boats]({boats})"),
        format!("![The jetty]({jetty})"),
        // By its ID, although it was a link to the web.
        format!("[Plover]({})", row(0)),
        "> 💡 Ask Piet before you order wood.".into(),
        "- [x]  Buy masks".into(),
    ] {
        assert!(home.contains(&part), "no {part} in {home}");
    }
    let glue = text(&stage, &format!("{TOP}/Handbook/Glue and paint.md")).await;
    let handbook = at(&stage, &format!("{TOP}/Handbook.md")).await;
    assert!(glue.contains(&format!("[handbook]({handbook})")), "{glue}");
    assert!(glue.contains(&format!("[Tern]({})", row(1))), "{glue}");
    assert!(glue.contains("| Epoxy | 24 |"), "{glue}");
    // What is not in the file still leads to Notion.
    assert!(
        glue.contains("[prices](<https://www.notion.so/Prices-"),
        "{glue}"
    );

    // All columns, although the other file only has two of them.
    let fields = stage.records(dana, &boats, "field", "pos").await;
    let kinds: Vec<_> = fields
        .iter()
        .map(|field| {
            (
                field["name"].as_str().unwrap(),
                field["type"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(kinds.len(), 7, "{kinds:?}");
    for fits in [
        ("Status", "status"),
        ("Length", "number"),
        ("First row", "date"),
        ("Ready", "checkbox"),
    ] {
        assert!(kinds.contains(&fits), "no {fits:?} in {kinds:?}");
    }
    // The page of a row, without what the columns say already.
    let plover = rows[0]["text"].as_str().unwrap();
    assert!(plover.starts_with("Note: 39 kilos"), "{plover}");
    let hull = at(
        &stage,
        &format!("{TOP}/Handbook/Boats, files/Plover/hull.png"),
    )
    .await;
    assert!(plover.contains(&format!("![Hull]({hull})")), "{plover}");
    let tern = rows[1]["text"].as_str().unwrap();
    assert_eq!(tern, format!("Sister of the [Plover]({})", row(0)));
    assert!(rows[2]["text"].is_null());
}

pub async fn it_goes_on_with_many_pages() {
    const ALL: usize = 600;
    let mut stage = Stage::new().await;
    // Each leads to the next one, so it shows if one is missing or changed.
    let mut files: Vec<_> = (0..ALL)
        .map(|n| {
            let next = (n + 1) % ALL;
            let text = format!(
                "# Page {n}\n\nGo to [the next](Page%20{next}%20{}.md)\n",
                id(next)
            );
            (format!("Export-1/Page {n} {}.md", id(n)), text)
        })
        .collect();
    let rows: String = (0..150).map(|n| format!("Row {},{n}\n", n / 2)).collect();
    files.push((
        format!("Export-1/List {}.csv", id(9000)),
        format!("Name,Number\n{rows}"),
    ));
    files.extend((0..150).map(|n| {
        let name = format!("Export-1/List/Row {} {}.md", n / 2, id(5000 + n));
        (
            name,
            format!("# Row {}\n\nNumber: {n}\n\nThis is {n}\n", n / 2),
        )
    }));
    let file = stage
        .put(&stage.dana, "/shared", "notion.zip", packed(&files))
        .await;
    let seen = stage.look(&stage.dana, &file).await;
    assert_eq!(seen.total, ALL as u64 + 151, "{:?}", seen.holds);
    let run = json!({ "id": seen.id, "to": "/shared" });
    stage.ok(&stage.dana, "run_import", run).await;
    let id = json!({ "id": seen.id });
    stage.ok(&stage.dana, "stop_import", id.clone()).await;
    // Once among the rows or right after, and once among the pages.
    for more in [100, 400] {
        stage = stage.killed(&seen.id, more).await;
    }
    stage.ok(&stage.dana, "run_import", id).await;
    let done = stage.wait(&stage.dana, &seen.id).await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    assert_eq!((done.done, done.total), (seen.total, seen.total));

    let rows = stage
        .records(&stage.dana, &format!("{TOP}/List"), "row", "pos")
        .await;
    assert_eq!(rows.len(), 150);
    // Two rows have each name, and each has a page of its own.
    let mut said: Vec<_> = rows
        .iter()
        .map(|row| row["text"].as_str().unwrap().to_owned())
        .collect();
    said.sort();
    said.dedup();
    assert_eq!(said.len(), 150);
    let list = json!({ "ref": TOP, "limit": 1000 });
    let list = stage.ok(&stage.dana, "list", list).await;
    let notes: Vec<&Value> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|one| one["kind"] == "note")
        .collect();
    assert_eq!(notes.len(), ALL);
    let of = |name: &str| {
        let found = notes.iter().find(|one| one["name"] == name).unwrap();
        found["ref"].as_str().unwrap().to_owned()
    };
    for n in [0, 299, ALL - 1] {
        let text = text(&stage, &of(&format!("Page {n}.md"))).await;
        let next = of(&format!("Page {}.md", (n + 1) % ALL));
        assert!(text.contains(&format!("[the next]({next})")), "{text}");
    }
}

pub async fn odd_exports_of_notion() {
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let bring = |name: &'static str, files: Vec<(String, String)>| {
        let stage = &stage;
        async move {
            let zip = format!("{name}.zip");
            let file = stage.put(dana, "/shared", &zip, packed(&files)).await;
            let seen = stage.look(dana, &file).await;
            if seen.state != ImportState::Ready {
                return seen;
            }
            stage
                .bring(dana, &seen.id, "/shared", json!({ "name": name }))
                .await
        }
    };
    // Another kind of export says what to choose there.
    let html = vec![(format!("Home {}.html", id(1)), "<html></html>".to_owned())];
    let html = bring("html", html).await;
    assert_eq!(html.state, ImportState::Failed);
    let why = html.why.unwrap();
    assert!(why.contains("Markdown & CSV"), "{why}");

    let page = |n: usize, text: &str| (format!("Page {n} {}.md", id(n)), text.to_owned());
    let done = bring(
        "odd",
        vec![
            page(
                1,
                "# One\n\n[@Dana](node:dana) [up](../../../../etc/passwd) [gone](Nothing.md) [x](node&colon;dana) [j](javascript:alert)",
            ),
            page(2, ""),
            page(3, "\u{feff}no title"),
            (format!("Empty {}.csv", id(4)), "Name,Tags\n".to_owned()),
            (format!("Nothing {}.csv", id(5)), String::new()),
            // The page of a row that is not in the table.
            (format!("Empty/Who {}.md", id(6)), "# Who\n\nhello".to_owned()),
            ("../../outside.txt".to_owned(), "x".to_owned()),
            (format!("Same {}.md", id(7)), "# a".to_owned()),
            (format!("same {}.md", id(8)), "# b".to_owned()),
        ],
    )
    .await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    let names = stage.names(dana, "/shared/odd").await;
    for name in [
        "Page 1.md",
        "Page 2.md",
        "Page 3.md",
        "Empty",
        "Empty, files",
        "outside.txt",
    ] {
        assert!(
            names.iter().any(|one| one == name),
            "no {name} in {names:?}"
        );
    }
    let both = names
        .iter()
        .filter(|one| one.to_lowercase().starts_with("same"));
    assert_eq!(both.count(), 2, "{names:?}");
    assert_eq!(
        stage.names(dana, "/shared/odd/Empty, files").await,
        ["Who.md"]
    );
    let one = text(&stage, "/shared/odd/Page 1.md").await;
    assert!(!one.contains("node:dana") && !one.contains("](.."), "{one}");
    assert!(one.contains(" gone "), "{one}");
    // Nothing was put anywhere else.
    assert!(
        !stage
            .names(dana, "/")
            .await
            .contains(&"outside.txt".to_owned())
    );
}
