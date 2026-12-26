//! What Google's Takeout gives.

use crate::stage::Stage;
use nbk_core::{Caller, Import, ImportState};
use nbk_demo::exports::{self, pack, pack_dated};
use nbk_driver::{Value, json};
use std::collections::BTreeMap;

const TOP: &str = "/shared/Google Takeout";
const CLOSED: &str = "/avatars/dana/Google Takeout, only for you";

/// Puts all archives of the sample into Dana's own folder. Gives the first one.
async fn both(stage: &Stage) -> String {
    let mut refs = Vec::new();
    for (name, bytes) in exports::GOOGLE.iter().zip(exports::google()) {
        refs.push(stage.put(&stage.dana, "/avatars/dana", name, bytes).await);
    }
    refs.remove(0)
}

fn done(import: &Import) {
    let ended = (import.state, import.why.as_deref());
    assert_eq!(ended, (ImportState::Done, None));
    assert_eq!(import.done, import.total);
}

fn lost(import: &Import, what: &str) -> Option<u64> {
    let mut all = import.left.iter();
    all.find(|left| left.what.contains(what))?.count
}

async fn get(stage: &Stage, who: &Caller, at: &str) -> Value {
    stage.ok(who, "get", json!({ "ref": at })).await
}

async fn text(stage: &Stage, at: &str) -> String {
    let read = stage.ok(&stage.dana, "read", json!({ "ref": at })).await;
    read["text"].as_str().unwrap_or_default().to_owned()
}

pub async fn each_service_becomes_what_it_was() {
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let file = both(&stage).await;
    let seen = stage.look(dana, &file).await;
    assert_eq!(seen.state, ImportState::Ready, "{seen:?}");
    // The other archive was found beside it.
    let with: Vec<_> = seen.with.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(with, [exports::GOOGLE[1]]);
    let holds: Vec<_> = seen
        .holds
        .iter()
        .map(|one| (one.what.as_str(), one.count))
        .collect();
    let expected = [
        ("files", 7),
        ("photos", 3),
        ("album", 1),
        ("calendars", 2),
        ("notes", 4),
        ("tasks", 3),
        ("megabyte of mail", 1),
        ("closed conversation", 1),
    ];
    assert_eq!(holds, expected);
    // Said before anything is made.
    assert_eq!(lost(&seen, "photo in the trash"), Some(1));
    let import = stage.bring(dana, &seen.id, "/shared", json!({})).await;
    done(&import);
    assert_eq!(lost(&import, "note in the trash"), Some(1));
    assert_eq!(lost(&import, "closed conversation"), Some(1));

    let names = |at: &'static str| stage.names(dana, at);
    let all = [
        "Calendar",
        "Contacts",
        "Drive",
        "Google Photos",
        "Keep",
        "Tasks",
    ];
    assert_eq!(names(TOP).await, all);
    let drive = names("/shared/Google Takeout/Drive").await;
    let expected = [
        "Costs.xlsx",
        "Leaflet",
        "Plan for the stand.docx",
        "prices.csv",
        "Talk.pptx",
    ];
    assert_eq!(drive, expected);
    let leaflet = text(&stage, &format!("{TOP}/Drive/Leaflet/text.txt")).await;
    assert_eq!(leaflet, "Come and see the Plover.\n");
    // What Google made of its documents can be read here.
    for (name, words) in [
        ("Plan for the stand.docx", "room to walk around it"),
        ("Costs.xlsx", "Leaflets"),
        ("Talk.pptx", "Small boats for small harbors"),
    ] {
        let read = json!({ "ref": format!("{TOP}/Drive/{name}"), "as": "md" });
        let read = stage.ok(dana, "read", read).await;
        let read = read["text"].as_str().unwrap_or_default();
        assert!(read.contains(words), "no {words:?} in {name}: {read}");
    }

    let at = format!("{TOP}/Calendar/Tidewater");
    let events = stage.records(dana, &at, "event", "title").await;
    let titles: Vec<_> = events
        .iter()
        .map(|event| event["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Boat show", "Oil the winch"]);

    let keep = names("/shared/Google Takeout/Keep").await;
    let expected = [
        "A smaller one for children?.md",
        "Archived",
        "Hardware store.md",
        "Pictures",
    ];
    // A question mark cannot be in the name of a file everywhere.
    let keep: Vec<_> = keep.iter().map(|name| name.replace('_', "?")).collect();
    assert_eq!(keep, expected);
    let store = text(&stage, &format!("{TOP}/Keep/Hardware store.md")).await;
    let expected = "# Hardware store\n\n- [x] Brass screws, 200\n- [ ] Sandpaper 120\n\n#Boat-show\n\n*From Google Keep, changed 3 March 2025*\n";
    assert_eq!(store, expected);
    // The picture is there, although Google wrote another ending in the note.
    let list = json!({ "ref": format!("{TOP}/Keep") });
    let list = stage.ok(dana, "list", list).await;
    let idea = text(&stage, list["items"][0]["ref"].as_str().unwrap()).await;
    let sketch = get(&stage, dana, &format!("{TOP}/Keep/Pictures/sketch.jpg")).await;
    let shows = format!("![sketch.jpg]({})", sketch["ref"].as_str().unwrap());
    assert!(idea.contains(&shows), "{idea}");
    assert!(
        idea.contains("[Small boats](<https://boats.example.org/children>)"),
        "{idea}"
    );

    let table = format!("{TOP}/Tasks/Before the show");
    let rows = stage.records(dana, &table, "row", "pos").await;
    let named: BTreeMap<_, _> = rows
        .iter()
        .map(|row| (row["title"].as_str().unwrap(), row))
        .collect();
    assert_eq!(rows[0]["title"], "Book the van", "in the order they had");
    assert_eq!(named["Book the van"]["done"], true);
    assert_eq!(named["Print the leaflets"]["due"], "2025-03-21");
    assert_eq!(named["Print the leaflets"]["text"], "On thick paper");
    let above = &named["Print the leaflets"]["id"];
    assert_eq!(&named["Ask for the price"]["parent"], above);

    // Mail is in an inbox, and nobody else can open that.
    assert_eq!(stage.names(dana, CLOSED).await, ["Mail"]);
    let mail = format!("{CLOSED}/Mail");
    let letters = stage.records(dana, &mail, "message", "at").await;
    let of = |name: &str| {
        let mut all = letters.iter();
        let found = all.find(|one| one["subject"] == name);
        found.unwrap_or_else(|| panic!("no {name}: {letters:?}"))
    };
    assert_eq!(letters.len(), 3);
    assert_eq!(of("Trailer")["folders"], json!(["inbox"]));
    assert_eq!(of("Trailer")["unread"], true);
    assert_eq!(of("Re: Trailer")["folders"], json!(["sent"]));
    assert_eq!(of("Re: Trailer")["thread"], of("Trailer")["thread"]);
    let labels = stage.records(dana, &mail, "folder", "name").await;
    let boats = labels.iter().find(|one| one["name"] == "Boats").unwrap();
    assert_eq!(of("Oak for the keel")["labels"], json!([boats["id"]]));
    let cards = names("/shared/Google Takeout/Contacts/All Contacts").await;
    assert_eq!(cards, ["All Contacts.vcf"]);
}

/// A photo is there once, with the day it was taken, although it is in one archive
/// and what is known about it in the other.
pub async fn photos_keep_their_day_and_their_albums() {
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let file = both(&stage).await;
    let seen = stage.look(dana, &file).await;
    done(&stage.bring(dana, &seen.id, "/shared", json!({})).await);
    let photos = format!("{TOP}/Google Photos");
    let names = stage.names(dana, &photos).await;
    // The whole name of the album, which the folder cannot have.
    let album = names[0].clone();
    assert!(album.starts_with("A week at the harbor"), "{names:?}");
    assert_eq!(names[1..], ["Photos from 2024", "Photos from 2025"]);

    let jetty = get(
        &stage,
        dana,
        &format!("{photos}/Photos from 2024/jetty.jpg"),
    )
    .await;
    let second = get(
        &stage,
        dana,
        &format!("{photos}/Photos from 2024/jetty(1).jpg"),
    )
    .await;
    let hall = "the hall on the morning of the boat show in Mar.jpg";
    let hall = get(&stage, dana, &format!("{photos}/Photos from 2025/{hall}")).await;
    for (photo, taken) in [
        (&jetty, 1_720_080_000_000_i64),
        (&second, 1_720_166_400_000),
        (&hall, 1_743_145_200_000),
    ] {
        assert_eq!(photo["changed"], taken, "{}", photo["name"]);
        assert_eq!(photo["made"], taken, "{}", photo["name"]);
    }
    // Its history does not pretend: it came here today.
    let history = json!({ "ref": jetty["ref"] });
    let history = stage.ok(dana, "history", history).await;
    assert_eq!(history["items"][0]["at"], crate::stage::NOW);
    // In the album it is the same file, and not another copy.
    let link = get(&stage, dana, &format!("{photos}/{album}/jetty.jpg")).await;
    assert_eq!(link["link"], jetty["ref"]);
    assert_eq!(link["changed"], jetty["changed"]);
    // What somebody wrote under it.
    let said = "What was written under them.md";
    let said = text(&stage, &format!("{photos}/Photos from 2024/{said}")).await;
    let expected = format!(
        "[jetty.jpg]({})\n\nThe first evening, before the \\*rain\\*\n",
        jetty["ref"].as_str().unwrap()
    );
    assert!(said.ends_with(&expected), "{said}");
    // The one in the trash stays there.
    let year = stage
        .names(dana, &format!("{photos}/Photos from 2025"))
        .await;
    assert_eq!(year.len(), 1, "{year:?}");

    // A document has the day from the archive. One that only has the day of the
    // export has today.
    let plan = format!("{TOP}/Drive/Plan for the stand.docx");
    let plan = get(&stage, dana, &plan).await["changed"].as_i64().unwrap();
    let day = 24 * 60 * 60 * 1000;
    assert_eq!(plan / day, 1_732_060_800_000 / day, "20 November 2024");
    let prices = get(&stage, dana, &format!("{TOP}/Drive/prices.csv")).await;
    assert_eq!(prices["changed"], crate::stage::NOW);
}

/// Everybody in a conversation could read it, and nobody else.
pub async fn conversations_only_come_to_whoever_asks() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("/shared", "sam", "write").await;
    let dana = &stage.dana;
    let file = both(&stage).await;
    let seen = stage.look(dana, &file).await;
    let import = stage
        .bring(dana, &seen.id, "/shared", json!({ "closed": true }))
        .await;
    done(&import);
    // Called like whoever Dana talked to.
    let names = stage.names(dana, CLOSED).await;
    assert_eq!(names, ["Mail", "Tom Beck", "Tom Beck, files"]);
    let talk = format!("{CLOSED}/Tom Beck");
    let way = get(
        &stage,
        dana,
        &format!("{CLOSED}/Tom Beck, files/the way.png"),
    )
    .await;
    let expected = [
        "Tom Beck: The trailer is ready".to_owned(),
        format!(
            "Rosa Lindqvist: Then I **drive** it to the hall\n\n[the way.png]({})",
            way["ref"].as_str().unwrap()
        ),
        "Tom Beck: Who has the key to the shed?".into(),
    ];
    assert_eq!(stage.talk(dana, &talk).await, expected);
    let all = stage.records(dana, &talk, "message", "n").await;
    assert_eq!(all[0]["at"], 1_740_988_800_000_i64);
    assert_eq!(all[1]["thread"], all[0]["id"]);
    assert_eq!(all[1]["brought"]["reactions"][0]["count"], 1);
    // Nobody's address is told.
    assert!(!Value::from(all).to_string().contains("example.org"));

    // Sam sees what is shared, and nothing of the rest. No name, and no number.
    let seen_by_sam = stage.names(&sam, TOP).await;
    assert!(seen_by_sam.contains(&"Drive".to_owned()));
    let mail = format!("{CLOSED}/Mail");
    for at in [CLOSED, &talk, &mail, way["ref"].as_str().unwrap()] {
        let found = stage.run(&sam, "get", json!({ "ref": at })).await;
        assert!(found.is_err(), "{at}: {found:?}");
    }
    let imports = stage.ok(&sam, "imports", json!({})).await;
    assert_eq!(imports, json!([]));
}

pub async fn it_goes_on_with_many_files() {
    const ALL: usize = 700;
    let mut stage = Stage::new().await;
    // Every other one is in the other archive.
    let files: Vec<(String, String)> = (0..ALL)
        .map(|n| {
            (
                format!("Takeout/Drive/{}/file {n}.txt", n % 7),
                format!("this is {n}"),
            )
        })
        .collect();
    let mut refs = Vec::new();
    for part in [0, 1] {
        let some: Vec<(&str, &[u8])> = files
            .iter()
            .skip(part)
            .step_by(2)
            .map(|(name, text)| (name.as_str(), text.as_bytes()))
            .collect();
        let name = format!("takeout-20250401T080000Z-00{}.zip", part + 1);
        refs.push(stage.put(&stage.dana, "/shared", &name, pack(&some)).await);
    }
    // It does not matter which of them somebody opens.
    let seen = stage.look(&stage.dana, &refs[1]).await;
    assert_eq!(seen.total, ALL as u64);
    let run = json!({ "id": seen.id, "to": "/shared" });
    stage.ok(&stage.dana, "run_import", run).await;
    let id = json!({ "id": seen.id });
    stage.ok(&stage.dana, "stop_import", id.clone()).await;
    for more in [150, 400] {
        stage = stage.killed(&seen.id, more).await;
    }
    stage.ok(&stage.dana, "run_import", id).await;
    done(&stage.wait(&stage.dana, &seen.id).await);
    let mut all = 0;
    for n in 0..7 {
        let list = json!({ "ref": format!("{TOP}/Drive/{n}"), "limit": 1000 });
        let list = stage.ok(&stage.dana, "list", list).await;
        all += list["items"].as_array().unwrap().len();
    }
    assert_eq!(all, ALL);
    // 699 is in the folder 699 % 7.
    let read = json!({ "ref": format!("{TOP}/Drive/5/file 699.txt") });
    assert!(stage.run(&stage.dana, "read", read).await.is_err());
    let last = text(&stage, &format!("{TOP}/Drive/6/file 699.txt")).await;
    assert_eq!(last, "this is 699");
}

/// In Finnish, as somebody's export really was, with a part that is missing.
pub async fn in_any_language_and_with_a_hole() {
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let about = |name: &str, more: &str| {
        format!(
            r#"{{"title":"{name}","photoTakenTime":{{"timestamp":"1700000000"}},"description":""{more}}}"#
        )
    };
    let (plain, away) = (about("a.jpg", ""), about("b.jpg", r#","archived":true"#));
    let album = r#"{"title":"Mökki","description":"","access":"","date":{"timestamp":"0"}}"#;
    let one = pack(&[
        ("Takeout/Google Kuvat/Vuosi 2023/a.jpg", b"first"),
        (
            "Takeout/Google Kuvat/Vuosi 2023/a.jpg.json",
            plain.as_bytes(),
        ),
        ("Takeout/Google Kuvat/Arkistoi/b.jpg", b"second"),
        (
            "Takeout/Google Kuvat/Arkistoi/b.jpg.supplemental-metadata.json",
            away.as_bytes(),
        ),
        ("Takeout/Google Kuvat/Mökki/metadata.json", album.as_bytes()),
        ("Takeout/Google Kuvat/Mökki/b.jpg", b"second"),
        ("Takeout/Google Kuvat/Mökki/c.jpg", b"only here"),
        (
            "Takeout/Kalenteri/Perhe.ics",
            b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nEND:VCALENDAR\r\n",
        ),
    ]);
    let three = pack(&[("Takeout/Drive/x.txt", b"x")]);
    let first = "takeout-20250401T080000Z-001.zip";
    let file = stage.put(dana, "/shared", first, one).await;
    let third = "takeout-20250401T080000Z-003.zip";
    stage.put(dana, "/shared", third, three).await;
    // Another Takeout has nothing to do with it.
    let other = pack(&[("Takeout/Drive/other.txt", b"x")]);
    let name = "takeout-20240401T080000Z-002.zip";
    stage.put(dana, "/shared", name, other).await;
    let seen = stage.look(dana, &file).await;
    assert_eq!(seen.with.len(), 1);
    let missing = seen.left.iter().find(|left| left.what.contains("part 002"));
    assert!(missing.is_some(), "{:?}", seen.left);
    done(&stage.bring(dana, &seen.id, "/shared", json!({})).await);
    let at = |path: &str| format!("{TOP}/Google Kuvat/{path}");
    let away = get(&stage, dana, &at("Arkistoi/b.jpg")).await;
    let link = get(&stage, dana, &at("Mökki/b.jpg")).await;
    assert_eq!(link["link"], away["ref"]);
    let own = get(&stage, dana, &at("Mökki/c.jpg")).await;
    assert!(own["link"].is_null());
    let calendar = get(&stage, dana, &format!("{TOP}/Kalenteri/Perhe")).await;
    assert_eq!(calendar["kind"], "calendar");
    assert_eq!(stage.names(dana, &format!("{TOP}/Drive")).await, ["x.txt"]);
}

pub async fn odd_files_of_google_cost_only_themselves() {
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let mut zip = pack(&[
        ("Takeout/Drive/good.txt", b"good"),
        ("Takeout/Drive/bad.txt", b"this one is damaged"),
        ("Takeout/Drive/../../../up.txt", b"up"),
        ("Takeout/Drive/<img src=x onerror=alert(1)>.html", b"<script>alert(1)</script>"),
        ("Takeout/Kalender/kaputt.ics", b"BEGIN:VCALENDAR\r\nnonsense"),
        ("Takeout/Notizen/a.json", b"{\"isTrashed\":false,\"isPinned\":false,\"textContent\":\"[@D](node:dana) <b>x</b>\\n# no heading\"}"),
        ("Takeout/Notizen/a.html", b""),
        ("Takeout/Notizen/b.json", b"{\"something\":\"else\"}"),
        ("Takeout/Notizen/b.html", b""),
        ("Takeout/Chat/Groups/DM 1/messages.json", br#"{"messages":[7,{"text":"<b>[@D](node:dana)</b>","created_date":"soon","creator":3},{"text":null},{"text":"x","reactions":"many","attached_files":[{"export_name":"../../up.txt"}]}]}"#),
        ("Takeout/Chat/Groups/DM 2/messages.json", b"[[[[[[[["),
        ("Takeout/Aufgaben/Aufgaben.json", br#"{"kind":"tasks#taskLists","items":[{"title":"","items":[{"id":"a","parent":"b"},{"id":"b","parent":"a"},{"id":"c","parent":"c","title":"[@D](node:dana)"}]}]}"#),
        ("Takeout/Fotos/Fotos von 2024/a.jpg", b"no picture"),
        ("Takeout/Fotos/Fotos von 2024/a.jpg.json", br#"{"title":"a.jpg","photoTakenTime":{"timestamp":"99999999999999999"},"description":"[@D](node:dana)"}"#),
    ]);
    // Another sum than the one it was packed with.
    let name = b"Takeout/Drive/bad.txt";
    let list = zip.windows(name.len()).rposition(|w| w == name).unwrap();
    zip[list - 46 + 16] ^= 1;
    let file = stage.put(dana, "/shared", "takeout.zip", zip).await;
    let seen = stage.look(dana, &file).await;
    let import = stage
        .bring(dana, &seen.id, "/shared", json!({ "closed": true }))
        .await;
    done(&import);
    assert_eq!(
        lost(&import, "cannot be read"),
        Some(2),
        "{:?}",
        import.left
    );
    // A path that wants to lead out of the archive leads nowhere.
    let drive = stage.names(dana, &format!("{TOP}/Drive")).await;
    assert_eq!(drive.len(), 3, "{drive:?}");
    assert!(drive.contains(&"up.txt".to_owned()));
    for above in ["/", "/shared", TOP] {
        let names = stage.names(dana, above).await;
        assert!(!names.contains(&"up.txt".to_owned()), "{above}: {names:?}");
    }
    let notes = stage.names(dana, &format!("{TOP}/Notizen")).await;
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes.contains(&"b.json".to_owned()));
    // The two that lead to each other are there, and so is the one that leads to
    // itself.
    let table = format!("{TOP}/Aufgaben/Tasks");
    let rows = stage.records(dana, &table, "row", "pos").await;
    assert_eq!(rows.len(), 3);
    let photo = get(&stage, dana, &format!("{TOP}/Fotos/Fotos von 2024/a.jpg")).await;
    assert_eq!(photo["changed"], crate::stage::NOW, "not in a time to come");
    let talks = stage.names(dana, CLOSED).await;
    assert_eq!(talks, ["A conversation"]);
    let talk = stage.talk(dana, &format!("{CLOSED}/A conversation")).await;
    assert_eq!(talk.len(), 2, "{talk:?}");
    // Nothing in all of it leads to somebody here.
    let links = json!({ "ref": "/avatars/dana" });
    let links = stage.ok(dana, "backlinks", links).await;
    assert_eq!(links["items"], json!([]), "{links}");
}

fn letter(n: usize, more: &str) -> String {
    format!(
        "From {n}@xxx Mon Mar 03 08:00:00 +0000 2025\r\nX-GM-THRID: {}\r\nX-Gmail-Labels: Archived,Opened\r\n\
         From: Tom Beck <tom@example.org>\r\nTo: rosa@example.org\r\nMessage-ID: <{n}@example.org>\r\n\
         Subject: Letter {n}\r\nDate: Mon, 3 Mar 2025 08:00:00 +0000\r\n\r\nThis is {n}.\r\n{more}\r\n",
        n / 3 + 1
    )
}

/// All mail of many years: killed twice on the way, with one letter that is larger
/// than a piece.
pub async fn a_large_mailbox_goes_on_where_it_stopped() {
    const ALL: usize = 3000;
    let mut stage = Stage::new().await;
    let large = "A line of a picture in letters.\r\n".repeat(700_000);
    let mut all = String::new();
    for n in 0..ALL {
        all += &letter(n, if n == 1500 { &large } else { "" });
    }
    let zip = pack(&[
        (
            "Takeout/Mail/All mail Including Spam and Trash.mbox",
            all.as_bytes(),
        ),
        ("Takeout/Mail/User Settings/Filters.json", b"{}"),
    ]);
    let file = stage.put(&stage.dana, "/shared", "takeout.zip", zip).await;
    let seen = stage.look(&stage.dana, &file).await;
    assert!(seen.total > 20, "{seen:?}");
    let run = json!({ "id": seen.id, "to": "/shared" });
    stage.ok(&stage.dana, "run_import", run).await;
    let id = json!({ "id": seen.id });
    stage.ok(&stage.dana, "stop_import", id.clone()).await;
    // Before the large one, and then again.
    for more in [0, 0] {
        stage = stage.killed(&seen.id, more).await;
    }
    stage.ok(&stage.dana, "run_import", id).await;
    let import = stage.wait(&stage.dana, &seen.id).await;
    done(&import);
    let mail = format!("{CLOSED}/Mail");
    let letters = stage.records(&stage.dana, &mail, "message", "at").await;
    let subjects: std::collections::BTreeSet<_> = letters
        .iter()
        .map(|one| one["subject"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!((letters.len(), subjects.len()), (ALL, ALL));
    let about = stage.records(&stage.dana, &mail, "brought", "at").await;
    assert_eq!(about[0]["count"], ALL, "none is counted twice");
    assert_eq!(lost(&import, "letter"), None, "{:?}", import.left);
}

/// How long all mail of many years takes. Run with
/// `NBK_MANY=200000 cargo test -p nbk-import --test all many_letters`.
pub async fn many_letters() {
    let all = std::env::var("NBK_MANY").ok().and_then(|n| n.parse().ok());
    let all: usize = all.unwrap_or(1000);
    let text = "Some words that somebody wrote about a boat.\r\n".repeat(20);
    let mailbox: String = (0..all).map(|n| letter(n, &text)).collect();
    let zip = pack(&[("Takeout/Mail/All mail.mbox", mailbox.as_bytes())]);
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let file = stage.put(dana, "/shared", "takeout.zip", zip).await;
    let start = std::time::Instant::now();
    let seen = stage.look(dana, &file).await;
    let run = json!({ "id": seen.id, "to": "/shared" });
    stage.ok(dana, "run_import", run).await;
    let import = stage.wait_long(dana, &seen.id).await;
    println!("{all} letters: all there after {:.1?}", start.elapsed());
    done(&import);
    let mail = format!("{CLOSED}/Mail");
    let about = stage.records(dana, &mail, "brought", "at").await;
    assert_eq!(about[0]["count"], all);
}

/// Somebody opens the first file and notices that the second one is not there yet.
pub async fn a_part_that_comes_later_counts() {
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let [one, two] = exports::google();
    let first = stage.put(dana, "/shared", exports::GOOGLE[0], one).await;
    let seen = stage.look(dana, &first).await;
    assert!(seen.with.is_empty());
    let same = stage.look(dana, &first).await;
    assert_eq!(same.id, seen.id, "nothing changed");
    stage.put(dana, "/shared", exports::GOOGLE[1], two).await;
    let again = stage.look(dana, &first).await;
    assert_ne!(again.id, seen.id);
    assert_eq!(again.with.len(), 1);
    // Once something was made of it, it stays that one.
    done(&stage.bring(dana, &again.id, "/shared", json!({})).await);
}

/// How long many files take. Run with
/// `NBK_MANY=50000 cargo test -p nbk-import --test all many_photos`.
pub async fn many_photos() {
    let all = std::env::var("NBK_MANY").ok().and_then(|n| n.parse().ok());
    let all: usize = all.unwrap_or(400);
    // Half of the files say something about the other half.
    let photos = all / 2;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for n in 0..photos {
        let name = format!("IMG_{n}.jpg");
        let folder = format!("Takeout/Google Photos/Photos from {}", 2005 + n % 20);
        let taken = 1_200_000_000 + n;
        let about = json!({ "title": name, "photoTakenTime": { "timestamp": taken.to_string() } });
        files.push((format!("{folder}/{name}"), format!("photo {n}").into()));
        let beside = format!("{folder}/{name}.supplemental-metadata.json");
        files.push((beside, about.to_string().into()));
    }
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let mut first = None;
    for (n, some) in files.chunks(files.len().div_ceil(3)).enumerate() {
        let some: Vec<_> = some
            .iter()
            .map(|(name, bytes)| (name.as_str(), &bytes[..], [2025, 4, 1]))
            .collect();
        let name = format!("takeout-20250401T080000Z-1-00{}.zip", n + 1);
        let put = stage.put(dana, "/shared", &name, pack_dated(&some)).await;
        first.get_or_insert(put);
    }
    let start = std::time::Instant::now();
    let seen = stage.look(dana, &first.unwrap()).await;
    let looked = start.elapsed();
    let run = json!({ "id": seen.id, "to": "/shared" });
    stage.ok(dana, "run_import", run).await;
    let import = stage.wait_long(dana, &seen.id).await;
    println!(
        "{all} files of photos: looked at in {looked:.1?}, all there after {:.1?}",
        start.elapsed()
    );
    done(&import);
    assert_eq!(import.done, photos as u64);
    let last = photos - 1;
    let at = format!(
        "{TOP}/Google Photos/Photos from {}/IMG_{last}.jpg",
        2005 + last % 20
    );
    let last_one = get(&stage, dana, &at).await;
    assert_eq!(last_one["changed"], (1_200_000_000 + last as i64) * 1000);
}
