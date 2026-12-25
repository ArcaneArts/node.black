//! What Google's Takeout gives.

use crate::stage::Stage;
use nbk_core::ImportState;
use nbk_demo::exports::{self, pack};
use nbk_driver::json;

const TOP: &str = "/shared/Google Takeout";

pub async fn each_service_becomes_what_it_was() {
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let file = stage
        .put(dana, "/users/dana", exports::GOOGLE, exports::google())
        .await;
    let seen = stage.look(dana, &file).await;
    assert_eq!(seen.state, ImportState::Ready, "{seen:?}");
    let holds: Vec<_> = seen
        .holds
        .iter()
        .map(|one| (one.what.as_str(), one.count))
        .collect();
    assert_eq!(holds, [("files", 5), ("calendars", 2), ("notes", 4)]);
    assert!(seen.left.iter().any(|left| left.what == "an inbox"));
    let done = stage.bring(dana, &seen.id, "/shared", json!({})).await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    assert_eq!((done.done, done.total), (11, 11));
    let trash = done.left.iter().find(|left| left.what.contains("trash"));
    assert_eq!(trash.and_then(|left| left.count), Some(1));

    let names = |at: &'static str| stage.names(dana, at);
    let all = ["Calendar", "Contacts", "Drive", "Keep", "Mail"];
    assert_eq!(names("/shared/Google Takeout").await, all);
    let drive = names("/shared/Google Takeout/Drive").await;
    assert_eq!(drive, ["Leaflet", "prices.csv"]);
    let read = json!({ "ref": format!("{TOP}/Drive/Leaflet/text.txt") });
    let read = stage.ok(dana, "read", read).await;
    assert_eq!(read["text"], "Come and see the Plover.\n");

    let calendars = names("/shared/Google Takeout/Calendar").await;
    assert_eq!(calendars, ["Family", "Tidewater"]);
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
    let store = json!({ "ref": format!("{TOP}/Keep/Hardware store.md") });
    let store = stage.ok(dana, "read", store).await["text"].clone();
    let expected = "# Hardware store\n\n- [x] Brass screws, 200\n- [ ] Sandpaper 120\n\n#Boat-show\n\n*From Google Keep, changed 3 March 2025*\n";
    assert_eq!(store, expected);
    // The picture is there, although Google wrote another ending in the note.
    let list = json!({ "ref": format!("{TOP}/Keep") });
    let list = stage.ok(dana, "list", list).await;
    let idea = &list["items"][0]["ref"];
    let idea = stage.ok(dana, "read", json!({ "ref": idea })).await["text"].clone();
    let sketch = json!({ "ref": format!("{TOP}/Keep/Pictures/sketch.jpg") });
    let sketch = stage.ok(dana, "get", sketch).await["ref"].clone();
    let shows = format!("![sketch.jpg]({})", sketch.as_str().unwrap());
    let idea = idea.as_str().unwrap();
    assert!(idea.contains(&shows), "{idea}");
    assert!(
        idea.contains("[Small boats](<https://boats.example.org/children>)"),
        "{idea}"
    );

    // Mail and contacts are the files they were.
    let mail = names("/shared/Google Takeout/Mail").await;
    assert_eq!(mail, ["All mail Including Spam and Trash.mbox"]);
    let cards = names("/shared/Google Takeout/Contacts/All Contacts").await;
    assert_eq!(cards, ["All Contacts.vcf"]);
}

pub async fn it_goes_on_with_many_files() {
    const ALL: usize = 700;
    let mut stage = Stage::new().await;
    let files: Vec<(String, String)> = (0..ALL)
        .map(|n| {
            (
                format!("Takeout/Drive/{}/file {n}.txt", n % 7),
                format!("this is {n}"),
            )
        })
        .collect();
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_bytes()))
        .collect();
    let file = stage
        .put(&stage.dana, "/shared", "takeout.zip", pack(&files))
        .await;
    let seen = stage.look(&stage.dana, &file).await;
    let run = json!({ "id": seen.id, "to": "/shared" });
    stage.ok(&stage.dana, "run_import", run).await;
    let id = json!({ "id": seen.id });
    stage.ok(&stage.dana, "stop_import", id.clone()).await;
    for more in [150, 400] {
        stage = stage.killed(&seen.id, more).await;
    }
    stage.ok(&stage.dana, "run_import", id).await;
    let done = stage.wait(&stage.dana, &seen.id).await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    let mut all = 0;
    for n in 0..7 {
        let list = json!({ "ref": format!("{TOP}/Drive/{n}"), "limit": 1000 });
        let list = stage.ok(&stage.dana, "list", list).await;
        all += list["items"].as_array().unwrap().len();
    }
    assert_eq!(all, ALL);
    let read = json!({ "ref": format!("{TOP}/Drive/5/file 699.txt") });
    let read = stage.run(&stage.dana, "read", read).await;
    // 699 is in the folder 699 % 7.
    assert!(read.is_err());
    let read = json!({ "ref": format!("{TOP}/Drive/6/file 699.txt") });
    let read = stage.ok(&stage.dana, "read", read).await;
    assert_eq!(read["text"], "this is 699");
}

pub async fn odd_files_of_google_cost_only_themselves() {
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let mut zip = pack(&[
        ("Takeout/Drive/good.txt", b"good"),
        ("Takeout/Drive/bad.txt", b"this one is damaged"),
        ("Takeout/Drive/../../../up.txt", b"up"),
        ("Takeout/Kalender/kaputt.ics", b"BEGIN:VCALENDAR\r\nnonsense"),
        ("Takeout/Notizen/a.json", b"{\"isTrashed\":false,\"isPinned\":false,\"textContent\":\"[@D](node:dana) <b>x</b>\\n# no heading\"}"),
        ("Takeout/Notizen/a.html", b""),
        ("Takeout/Notizen/b.json", b"{\"something\":\"else\"}"),
        ("Takeout/Notizen/b.html", b""),
    ]);
    // Another sum than the one it was packed with.
    let name = b"Takeout/Drive/bad.txt";
    let list = zip.windows(name.len()).rposition(|w| w == name).unwrap();
    zip[list - 46 + 16] ^= 1;
    let file = stage.put(dana, "/shared", "takeout.zip", zip).await;
    let seen = stage.look(dana, &file).await;
    let done = stage.bring(dana, &seen.id, "/shared", json!({})).await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    let lost = done
        .left
        .iter()
        .find(|left| left.what.contains("cannot be read"));
    assert_eq!(lost.and_then(|left| left.count), Some(2), "{:?}", done.left);
    // A path that wants to lead out of the archive leads nowhere.
    assert_eq!(
        stage.names(dana, &format!("{TOP}/Drive")).await,
        ["good.txt", "up.txt"]
    );
    for above in ["/", "/shared", TOP] {
        let names = stage.names(dana, above).await;
        assert!(!names.contains(&"up.txt".to_owned()), "{above}: {names:?}");
    }
    let notes = stage.names(dana, &format!("{TOP}/Notizen")).await;
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes.contains(&"b.json".to_owned()));
    let list = json!({ "ref": format!("{TOP}/Notizen") });
    let list = stage.ok(dana, "list", list).await;
    let note = list["items"].as_array().unwrap().iter();
    let note = note.clone().find(|one| one["kind"] == "note").unwrap()["ref"].clone();
    let text = stage.ok(dana, "read", json!({ "ref": note })).await["text"].clone();
    let text = text.as_str().unwrap();
    assert!(
        !text.contains("node:dana") && text.contains("\\# no heading"),
        "{text}"
    );
}
