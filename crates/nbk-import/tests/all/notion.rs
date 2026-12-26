//! Pages and databases of Notion.

use crate::stage::Stage;
use nbk_core::ImportState;
use nbk_demo::exports::{self, pack};
use nbk_driver::{Value, json};
use std::collections::BTreeMap;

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
        ("rows with a page", 4),
        ("tables", 2),
        ("files", 3),
    ];
    assert_eq!(holds, expected);
    let done = stage
        .bring(&stage.dana, &seen.id, "/shared", json!({}))
        .await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    assert_eq!((done.done, done.total), (11, 11));

    // No IDs in the names, and everything where it was.
    let dana = &stage.dana;
    assert_eq!(stage.names(dana, TOP).await, ["Handbook", "Handbook.md"]);
    let inside = stage.names(dana, &format!("{TOP}/Handbook")).await;
    let expected = [
        "Boats",
        "Boats, files",
        "Glue and paint.md",
        "jetty.png",
        "Work",
        "Work, files",
    ];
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
        // Without the icon, which only Notion has.
        "> Ask Piet before you order wood.".into(),
        "- [x]  Buy masks".into(),
    ] {
        assert!(home.contains(&part), "no {part} in {home}");
    }
    assert!(!home.contains("<img"), "{home}");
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
    let kinds = columns(&stage, &boats).await;
    assert_eq!(kinds.len(), 8, "{kinds:?}");
    for (name, kind) in [
        ("Name", "text"),
        ("Status", "status"),
        ("Length", "number"),
        ("First row", "date"),
        ("Ready", "checkbox"),
        ("Work", "relation"),
    ] {
        assert_eq!(kinds[name].0, kind, "{name} in {kinds:?}");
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

/// The type and the ID of each column, by its name.
async fn columns(stage: &Stage, table: &str) -> BTreeMap<String, (String, String)> {
    let fields = stage.records(&stage.dana, table, "field", "pos").await;
    let text = |field: &Value, key: &str| field[key].as_str().unwrap().to_owned();
    let one = |field: &Value| {
        let kind = (text(field, "type"), text(field, "id"));
        (text(field, "name"), kind)
    };
    fields.iter().map(one).collect()
}

/// What one table says about another, and which page belongs to which row.
pub async fn what_rows_lead_to_comes_along() {
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let file = stage
        .put(dana, "/shared", exports::NOTION, exports::notion())
        .await;
    let seen = stage.look(dana, &file).await;
    let done = stage.bring(dana, &seen.id, "/shared", json!({})).await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));

    let boats = at(&stage, &format!("{TOP}/Handbook/Boats")).await;
    let work = at(&stage, &format!("{TOP}/Handbook/Work")).await;
    let boat_rows = stage.records(dana, &boats, "row", "pos").await;
    let rows = stage.records(dana, &work, "row", "pos").await;
    let field = columns(&stage, &work).await;
    let types: Vec<_> = ["Task", "Title", "When", "Boat", "Picture", "See also"]
        .iter()
        .map(|name| field[*name].0.as_str())
        .collect();
    assert_eq!(
        types,
        ["text", "text", "date", "relation", "link", "link"],
        "{field:?}"
    );
    let cell = |n: usize, name: &str| rows[n][&field[name].1].clone();

    // Both rows are called the same, and each has the page that is its own.
    let texts: Vec<_> = rows.iter().map(|row| row["text"].clone()).collect();
    let expected = [
        json!("With 120, along the grain."),
        json!("With 240, and wet."),
        Value::Null,
    ];
    assert_eq!(texts, expected);
    assert_eq!(cell(0, "Title"), "first round");

    // A morning in March, an hour ahead of UTC.
    let hour = 60 * 60 * 1000;
    let start: i64 = 1_740_990_600_000;
    assert_eq!(cell(0, "When"), start);
    let end = &rows[0][&format!("{}__end", field["When"].1)];
    assert_eq!(*end, start + hour * 3 / 2);

    let plover = format!("{boats}#row/{}", boat_rows[0]["id"].as_str().unwrap());
    assert_eq!(cell(0, "Boat"), json!([plover]));
    assert_eq!(cell(1, "Boat"), json!([plover]));
    assert!(cell(2, "Boat").is_null());
    // One side of the relation shows what the other one says.
    let fields = stage.records(dana, &boats, "field", "pos").await;
    let theirs = fields.iter().find(|field| field["name"] == "Work").unwrap();
    let ours = stage.records(dana, &work, "field", "pos").await;
    let ours = ours.iter().find(|field| field["name"] == "Boat").unwrap();
    let mirrors = [&ours["back"], &theirs["back"]];
    let mirrors = mirrors.iter().filter(|back| back.is_string()).count();
    assert_eq!(mirrors, 1, "{ours} {theirs}");

    let hull = at(
        &stage,
        &format!("{TOP}/Handbook/Work, files/Sand it/hull.png"),
    )
    .await;
    assert_eq!(cell(0, "Picture"), json!([hull]));
    let first = format!("{work}#row/{}", rows[0]["id"].as_str().unwrap());
    let tern = format!("{boats}#row/{}", boat_rows[1]["id"].as_str().unwrap());
    // They lead to rows of two tables, so it is a column of links.
    assert_eq!(cell(1, "See also"), json!([first]));
    assert_eq!(cell(2, "See also"), json!([tern]));
    // The prices are not in the file, and that is said.
    let gone = done
        .left
        .iter()
        .find(|left| left.what.contains("in a table"));
    assert_eq!(
        gone.map(|left| left.count),
        Some(Some(1)),
        "{:?}",
        done.left
    );
}

/// A film is not taken into memory, and does not have to be unpacked again for each
/// piece of it.
pub async fn large_files_come_along() {
    let stage = Stage::new().await;
    let dana = &stage.dana;
    // Cannot be packed any smaller.
    let mut seed: u32 = 7;
    let film: Vec<u8> = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    })
    .take(17 << 20)
    .collect();
    let home = format!("Private & Shared/Home {}.md", id(1));
    let mut inside = pack(&[
        (home.as_str(), b"# Home\n\n[the film](Home/the film.mp4)"),
        ("Private & Shared/Home/the film.mp4", &film),
        ("Private & Shared/Home/torn.mp4", &film),
    ]);
    // One wrong byte in the middle of the last one.
    let middle = inside.len() - film.len() / 2;
    inside[middle] ^= 1;
    let whole = pack(&[("Export-1-Part-1.zip", &inside)]);
    let file = stage.put(dana, "/shared", "film.zip", whole).await;
    let seen = stage.look(dana, &file).await;
    let done = stage.bring(dana, &seen.id, "/shared", json!({})).await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    let entry = json!({ "ref": format!("{TOP}/Home/the film.mp4") });
    let entry = stage.ok(dana, "get", entry).await;
    assert_eq!(entry["bytes"], film.len());
    let hash = <sha2::Sha256 as sha2::Digest>::digest(&film);
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(entry["hash"], hash);
    // The damaged one cost only itself, and that is said.
    let names = stage.names(dana, &format!("{TOP}/Home")).await;
    assert_eq!(names, ["the film.mp4"]);
    let lost = done
        .left
        .iter()
        .find(|left| left.what.contains("cannot be read"));
    assert_eq!(
        lost.map(|left| left.count),
        Some(Some(1)),
        "{:?}",
        done.left
    );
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

/// How long many pages and rows take, and that nothing of them is missing. Run with
/// `NBK_MANY=50000 cargo test -p nbk-import --test all many_pages`.
pub async fn many_pages() {
    let all = std::env::var("NBK_MANY").ok().and_then(|n| n.parse().ok());
    let all: usize = all.unwrap_or(300);
    let half = all / 2;
    let mut files: Vec<_> = (0..half)
        .map(|n| {
            let next = (n + 1) % half;
            let text = format!("# Page {n}\n\n[on](Page%20{next}%20{}.md)\n", id(next));
            (format!("Area {}/Page {n} {}.md", n % 40, id(n)), text)
        })
        .collect();
    let rows: String = (0..half)
        .map(|n| {
            let to = (n + 1) % half;
            format!(
                "Weekly,{n},\"Weekly (https://www.notion.so/Weekly-{}?pvs=21)\"\n",
                id(all + to)
            )
        })
        .collect();
    files.push((
        format!("Meetings {}.csv", id(3 * all)),
        format!("Name,Number,Next\n{rows}"),
    ));
    files.extend((0..half).map(|n| {
        let name = format!("Meetings/Weekly {}.md", id(all + n));
        (name, format!("# Weekly\n\nNumber: {n}\n\nThis is {n}\n"))
    }));
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let file = stage.put(dana, "/shared", "many.zip", packed(&files)).await;
    let start = std::time::Instant::now();
    let seen = stage.look(dana, &file).await;
    let looked = start.elapsed();
    let run = json!({ "id": seen.id, "to": "/shared" });
    stage.ok(dana, "run_import", run).await;
    let done = stage.wait_long(dana, &seen.id).await;
    println!(
        "{all} pages: looked at in {looked:.1?}, all there after {:.1?}",
        start.elapsed()
    );
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    assert_eq!((done.done, done.total), (all as u64 + 1, all as u64 + 1));
    let rows = stage
        .records(dana, &format!("{TOP}/Meetings"), "row", "pos")
        .await;
    assert_eq!(rows.len(), half);
    // All of them are called the same. Each has its own page, and leads to the one
    // after it.
    for (n, row) in rows.iter().enumerate() {
        assert_eq!(row["text"], format!("This is {n}"));
        let next = rows[(n + 1) % half]["id"].as_str().unwrap();
        assert_eq!(row["next"], json!([next]));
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
