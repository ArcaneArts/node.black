//! One thing at a time.

use super::world::*;
use crate::source::Opened;
use crate::{Ask, Index, Suggest};
use nbk_core::{Level, Share};
use nbk_driver::{Fields, Piece, json};

/// A few things that Dana can open, and Sam not.
fn office() -> World {
    let world = World::new();
    world.user("dana", "Dana Reyes", false);
    world.user("sam", "Sam Okafor", false);
    world.share("top", "dana", Some(share(Level::Admin)));
    world.node("projects", Some("top"), "Projects", "folder");
    world.node("plan", Some("projects"), "Harbor plan.md", "file");
    world.write(
        "plan",
        "Harbor plan.md",
        "The crew paints the pier in summer.\nMüller brings the rope.",
    );
    world.node("talk", Some("projects"), "talk", "channel");
    world.say(
        "talk",
        "#message/m1",
        "sam",
        "Did anybody see the invoice for the crane?",
    );
    world
}

#[test]
fn it_finds_names_texts_and_records() {
    let world = office();
    let (_folder, index) = empty();
    let progress = world.index(&index);
    assert!(
        !progress.looking_around && progress.nodes == 7,
        "{progress:?}"
    );
    let find = |text: &str| world.find(&index, "dana", text);
    assert_eq!(
        find("harbor"),
        ["node:top", "node:plan"],
        "called just that comes first"
    );
    assert_eq!(find("plan harb"), ["node:plan"]);
    assert_eq!(find("pier crew"), ["node:plan"]);
    assert_eq!(find("mueller"), ["node:plan"]);
    assert_eq!(find("muller rope"), ["node:plan"]);
    assert_eq!(find("\"paints the pier\""), ["node:plan"]);
    assert!(find("\"pier the paints\"").is_empty());
    assert_eq!(find("invoice"), ["node:talk#message/m1"]);
    assert_eq!(find("crane from:sam"), ["node:talk#message/m1"]);
    assert_eq!(
        find("sam crane"),
        ["node:talk#message/m1"],
        "whoever wrote it counts as a word"
    );
    assert!(find("crane from:dana").is_empty());
    assert!(world.find(&index, "sam", "harbor").is_empty());
    let page = world.page(
        &index,
        "dana",
        &Ask {
            text: "crane".into(),
            limit: 5,
            ..Ask::default()
        },
    );
    let found = &page.items[0];
    assert_eq!(&found.text[found.marks[0].0..found.marks[0].1], "crane");
    assert_eq!((found.at, page.next), (Some(0), None));
}

#[test]
fn guesses_are_made_when_there_is_nothing_else() {
    let world = office();
    let (_folder, index) = empty();
    world.node("de", Some("projects"), "Hafenplan", "file");
    world.node("both", Some("projects"), "crane schedule", "file");
    world.index(&index);
    let find = |text: &str| world.find(&index, "dana", text);
    assert_eq!(find("harbro plan")[0], "node:plan", "two letters swapped");
    assert_eq!(find("invocie"), ["node:talk#message/m1"]);
    assert!(
        find("plan").contains(&"node:de".into()),
        "the second half of a compound"
    );
    assert_eq!(
        find("craneschedule")[0],
        "node:both",
        "two words written as one"
    );
    assert_eq!(
        find("crane schedule yesterdays")[0],
        "node:both",
        "one word too many"
    );
}

#[test]
fn hidden_words_do_not_push_out_a_guess() {
    let world = office();
    world.node("shed", Some("top"), "shed", "folder");
    // Far more words that are closer to what is typed than guesses are made.
    for letter in ('a'..='z').filter(|letter| !"sz".contains(*letter)) {
        for name in [format!("lighthou{letter}e"), format!("lighthouz{letter}")] {
            world.node(&format!("h{name}"), Some("shed"), &name, "file");
        }
    }
    world.node("mine", Some("sam"), "lighthouses", "file");
    let (_folder, index) = empty();
    world.index(&index);
    assert_eq!(world.find(&index, "sam", "lighthouze"), ["node:mine"]);
    assert!(world.find(&index, "dana", "lighthouze").len() > 20);
}

#[test]
fn a_change_of_access_counts_at_once() {
    let world = office();
    let (_folder, index) = empty();
    world.index(&index);
    let sam = |text: &str| world.find(&index, "sam", text);
    assert!(sam("crane").is_empty());
    // From here on the index never gets to work.
    world.share("projects", "sam", Some(share(Level::Read)));
    assert_eq!(sam("crane"), ["node:talk#message/m1"]);
    assert_eq!(sam("harbor"), ["node:plan"]);
    world.edit("talk", |node| node.spot.gate = crate::Gate::Limited);
    assert!(sam("crane").is_empty());
    world.edit("plan", |node| node.spot.trashed = true);
    assert!(sam("harbor").is_empty());
    world.edit("plan", |node| node.spot.trashed = false);
    world.edit("plan", |node| node.spot.parent = Some(id("sam")));
    world.share("projects", "sam", None);
    assert_eq!(
        sam("harbor"),
        ["node:plan"],
        "it was moved into Sam's own folder"
    );
    assert!(
        world.find(&index, "dana", "harbor") == ["node:top"],
        "and out of what Dana sees"
    );
    let until = Share {
        until: Some(world.viewer("sam").now + MINUTE),
        ..share(Level::Read)
    };
    world.share("top", "sam", Some(until));
    assert_eq!(sam("projects"), ["node:projects"]);
    world.wait(MINUTE);
    assert!(sam("projects").is_empty(), "it ended by itself");
}

#[test]
fn personal_records_are_found_by_their_owner() {
    let world = office();
    world.share("talk", "sam", Some(share(Level::Admin)));
    let draft = Piece {
        text: "a raise for everybody".into(),
        ..Piece::default()
    };
    world.put("talk", "#draft/d1", Some("sam"), draft.clone());
    let (_folder, index) = empty();
    world.index(&index);
    assert_eq!(world.find(&index, "sam", "raise"), ["node:talk#draft/d1"]);
    assert!(world.find(&index, "dana", "raise").is_empty());
    // Two people can have a draft with the same ID.
    world.put("talk", "#draft/d1", Some("dana"), draft);
    world.index(&index);
    assert_eq!(world.find(&index, "dana", "raise"), ["node:talk#draft/d1"]);
    world.take("talk", "#draft/d1", Some("sam"));
    world.index(&index);
    assert!(world.find(&index, "sam", "raise").is_empty());
    assert_eq!(world.find(&index, "dana", "raise").len(), 1);
    // Without the channel, their own things in it are gone too.
    world.share("top", "dana", None);
    assert!(world.find(&index, "dana", "raise").is_empty());
}

#[test]
fn the_last_word_is_that_of_the_tree() {
    let world = office();
    let (_folder, index) = empty();
    world.index(&index);
    world.with(|state| state.refuses = true);
    let page = world.page(
        &index,
        "dana",
        &Ask {
            text: "harbor".into(),
            limit: 1,
            ..Ask::default()
        },
    );
    assert!(page.items.is_empty() && page.next.is_none());
}

#[test]
fn a_link_is_found_if_it_leads_somewhere_they_can_go() {
    let world = office();
    world.node("link", Some("sam"), "numbers for the harbor", "link");
    world.edit("link", |node| node.link = Some(id("plan")));
    let (_folder, index) = empty();
    world.index(&index);
    assert!(world.find(&index, "sam", "numbers").is_empty());
    world.share("plan", "sam", Some(share(Level::Read)));
    assert_eq!(world.find(&index, "sam", "numbers"), ["node:link"]);
}

#[test]
fn folders_kinds_people_and_times_narrow_it_down() {
    let world = office();
    world.node("old", Some("top"), "Old projects", "folder");
    world.node("api", Some("projects"), "api", "folder");
    world.node("deep", Some("api"), "harbor notes", "file");
    world.node("gone", Some("old"), "harbor list", "file");
    world.edit("gone", |node| node.spot.people = vec![id("sam")]);
    world.edit("gone", |node| node.spot.changed = NOW - 1000 * DAY);
    let (_folder, index) = empty();
    world.index(&index);
    let find = |text: &str| {
        let mut all = world.find(&index, "dana", text);
        all.sort();
        all
    };
    assert_eq!(find("harbor in:old"), ["node:gone"]);
    assert_eq!(find("harbor in:projects/api"), ["node:deep"]);
    assert_eq!(find("harbor in:api"), ["node:deep"]);
    assert_eq!(find("harbor kind:folder"), ["node:top"]);
    let kinds = |kinds: &[&str], text: &str| {
        let ask = Ask {
            text: text.into(),
            kinds: Some(kinds.iter().map(|&kind| kind.into()).collect()),
            limit: 9,
            ..Ask::default()
        };
        let found = world.page(&index, "dana", &ask).items;
        let mut all: Vec<_> = found.iter().map(|it| it.r#ref.to_string()).collect();
        all.sort();
        all
    };
    assert_eq!(kinds(&["folder", "file"], "harbor"), find("harbor"));
    assert_eq!(kinds(&["folder"], "harbor"), ["node:top"]);
    assert!(kinds(&["fold"], "harbor").is_empty(), "the whole ID");
    assert!(kinds(&["folder"], "harbor kind:file").is_empty());
    assert!(kinds(&[], "harbor").is_empty());
    assert_eq!(find("harbor from:sam"), ["node:gone"]);
    assert_eq!(find("harbor before:2025-01-01"), ["node:gone"]);
    assert_eq!(
        find("harbor -notes -kind:folder in:projects"),
        ["node:plan"]
    );
    assert_eq!(find("in:api kind:file"), ["node:deep"], "without any words");
    assert!(find("harbor in:nowhere").is_empty());
    let mut ask = Ask {
        text: "harbor in:projects".into(),
        under: Some(id("api")),
        limit: 9,
        ..Ask::default()
    };
    let refs = |ask: &Ask| -> Vec<String> {
        world
            .page(&index, "dana", ask)
            .items
            .iter()
            .map(|f| f.r#ref.to_string())
            .collect()
    };
    assert_eq!(refs(&ask), ["node:deep"]);
    ask.text = "crane".into();
    ask.under = Some(id("talk"));
    assert_eq!(
        refs(&ask),
        ["node:talk#message/m1"],
        "a record is in its node"
    );
    // Somebody who cannot see the folder is not told its name either.
    world.share("deep", "sam", Some(share(Level::Read)));
    assert_eq!(world.find(&index, "sam", "harbor"), ["node:deep"]);
    assert!(world.find(&index, "sam", "harbor in:api").is_empty());
}

#[test]
fn by_a_person_and_with_a_file() {
    let world = office();
    let said = |part: &str, from: &str, has: nbk_driver::Value| {
        let facts = json!({ "from": from, "has": has });
        let piece = Piece {
            title: format!("crane {part}"),
            facts: facts.as_object().unwrap().clone(),
            ..Piece::default()
        };
        world.put("talk", &format!("#message/{part}"), None, piece);
    };
    said("a", "sam", json!(["file", "link"]));
    said("b", "dana", json!(["file"]));
    said("c", "sam@harbor.example", json!([]));
    let (_folder, index) = empty();
    world.index(&index);
    let find = |by: Option<&str>, has: Option<&str>| {
        let ask = Ask {
            text: "crane".into(),
            by: by.map(id),
            has: has.map(str::to_owned),
            limit: 9,
            ..Ask::default()
        };
        let page = world.page(&index, "dana", &ask);
        let mut all: Vec<_> = page.items.iter().map(|it| it.title.clone()).collect();
        all.sort();
        all
    };
    assert_eq!(find(Some("dana"), None), ["crane b"]);
    assert_eq!(find(None, Some("file")), ["crane a", "crane b"]);
    assert_eq!(find(Some("sam"), Some("files")), ["crane a"]);
    // A mail from their own address is from them as well.
    assert_eq!(
        find(Some("sam"), None).len(),
        3,
        "a, c, and what office() has"
    );
}

#[test]
fn what_you_open_comes_first_for_you_only() {
    let world = World::new();
    for user in ["dana", "sam"] {
        world.user(user, user, false);
        world.share("top", user, Some(share(Level::Read)));
    }
    for nr in 0..400 {
        world.node(
            &format!("n{nr}"),
            Some("top"),
            &format!("report {nr}"),
            "file",
        );
        world.wait(MINUTE);
    }
    let (folder, index) = empty();
    world.index(&index);
    let first = |index: &Index, user: &str| world.find(index, user, "report")[0].clone();
    assert_eq!(first(&index, "dana"), "node:n399");
    for _ in 0..3 {
        index.opened(&id("dana"), &"node:n7".parse().unwrap(), NOW - 300 * DAY);
    }
    assert_eq!(first(&index, "dana"), "node:n7");
    assert_eq!(first(&index, "sam"), "node:n399");
    let top = |index: &Index, user: &str| {
        let ask = Suggest {
            text: "rep".into(),
            nodes: true,
            limit: 8,
            ..Suggest::default()
        };
        index.suggest(&world, &world.viewer(user), &ask).unwrap()[0]
            .r#ref
            .to_string()
    };
    assert_eq!(top(&index, "dana"), "node:n7");
    assert_eq!(top(&index, "sam"), "node:n399");
    world.index(&index);
    drop(index);
    let index = Index::open(&folder.path().join("search.db")).unwrap();
    assert_eq!(first(&index, "dana"), "node:n7", "it is remembered");
    // An index that is made again learns it from the log.
    let at = NOW - 300 * DAY;
    let opened = Opened {
        user: id("sam"),
        node: id("n9"),
        part: None,
        at,
        times: 4,
        been: false,
    };
    world.with(|state| state.openings.push(opened));
    let (_other, index) = empty();
    world.index(&index);
    assert_eq!(first(&index, "sam"), "node:n9");
}

/// A picture in a chat is read by the chat, and a folder that is kept on a device by
/// the device. Neither is a place where somebody was.
#[test]
fn where_somebody_was_comes_before_what_was_only_read() {
    let world = office();
    for name in ["list", "board", "photo"] {
        world.node(name, Some("top"), name, "file");
    }
    let (folder, index) = empty();
    world.index(&index);
    let lately = |index: &Index| -> Vec<String> {
        let ask = Suggest {
            nodes: true,
            limit: 8,
            ..Suggest::default()
        };
        let all = index.suggest(&world, &world.viewer("dana"), &ask).unwrap();
        all.into_iter().map(|it| it.name).collect()
    };
    let read =
        |what: &str, at| index.opened(&id("dana"), &format!("node:{what}").parse().unwrap(), at);
    index.was_at(&id("dana"), &id("list"), NOW - 50, true);
    read("photo", NOW - 40);
    read("board", NOW - 30);
    assert_eq!(lately(&index), ["list", "board", "photo"]);
    index.was_at(&id("dana"), &id("photo"), NOW - 20, false);
    read("list", NOW - 10);
    assert_eq!(lately(&index), ["photo", "list", "board"]);
    // Once it is in the file as well.
    world.index(&index);
    drop(index);
    let index = Index::open(&folder.path().join("search.db")).unwrap();
    assert_eq!(lately(&index), ["photo", "list", "board"]);
}

#[test]
fn names_while_typing() {
    let world = office();
    world.node("api", Some("projects"), "api", "folder");
    world.node("readme", Some("api"), "README.md", "file");
    world.node("other", Some("top"), "README.md", "file");
    let (_folder, index) = empty();
    world.index(&index);
    let ask = |user: &str, text: &str| -> Vec<String> {
        let ask = Suggest {
            text: text.into(),
            nodes: true,
            people: true,
            limit: 8,
            ..Suggest::default()
        };
        let all = index.suggest(&world, &world.viewer(user), &ask).unwrap();
        all.into_iter().map(|it| it.name).collect()
    };
    assert_eq!(ask("dana", "h"), ["Harbor", "Harbor plan.md"]);
    assert_eq!(ask("dana", "pl"), ["Harbor plan.md"]);
    assert_eq!(ask("dana", "sam"), ["Sam Okafor"]);
    assert_eq!(ask("sam", "da"), ["Dana Reyes"], "people know each other");
    assert!(ask("sam", "har").is_empty());
    assert_eq!(ask("dana", "projects/api/rea"), ["README.md"]);
    assert_eq!(ask("dana", "projects/read").len(), 1);
    assert_eq!(ask("dana", "read").len(), 2);
    assert_eq!(ask("dana", "api/"), ["README.md"]);
    assert!(ask("dana", "").is_empty(), "nothing was used yet");
    index.opened(&id("dana"), &"node:readme".parse().unwrap(), NOW);
    assert_eq!(ask("dana", ""), ["README.md"]);
    let of = |kinds: &[&str], text: &str| {
        let ask = Suggest {
            text: text.into(),
            kinds: Some(kinds.iter().map(|&kind| kind.into()).collect()),
            nodes: true,
            limit: 8,
            ..Suggest::default()
        };
        let all = index.suggest(&world, &world.viewer("dana"), &ask).unwrap();
        all.into_iter().map(|it| it.name).collect::<Vec<_>>()
    };
    assert_eq!(of(&["folder"], "h"), ["Harbor"]);
    assert_eq!(of(&["file", "folder"], "h"), ["Harbor", "Harbor plan.md"]);
    assert_eq!(of(&["file"], ""), ["README.md"]);
    assert!(of(&["folder"], "").is_empty());
    // Whoever cannot open the folder does not learn what it is called.
    world.share("readme", "sam", Some(share(Level::Read)));
    assert_eq!(ask("sam", "read"), ["README.md"]);
    assert!(ask("sam", "api/read").is_empty());
}

#[test]
fn small_changes_cost_little() {
    let world = office();
    for nr in 0..600 {
        world.say(
            "talk",
            &format!("#message/x{nr}"),
            "sam",
            &format!("message {nr}"),
        );
    }
    let (_folder, index) = empty();
    world.index(&index);
    let before = world.with(|state| std::mem::take(&mut state.asked));
    assert!(before >= 600);
    world.say("talk", "#message/x7", "sam", "something else entirely");
    world.index(&index);
    assert_eq!(
        world.with(|state| state.asked),
        1,
        "only that one was read again"
    );
    assert_eq!(
        world.find(&index, "dana", "entirely"),
        ["node:talk#message/x7"]
    );
    assert!(world.find(&index, "dana", "\"message 7\"").is_empty());
}

#[test]
fn many_things_in_one_minute() {
    let world = office();
    let now = world.with(|state| state.now);
    let piece = |nr: usize| Piece {
        title: format!("row {nr}"),
        when: Some(now),
        ..Piece::default()
    };
    for nr in 0..1700 {
        world.put("talk", &format!("#row/r{nr}"), None, piece(nr));
    }
    let (_folder, index) = empty();
    world.index(&index);
    assert_eq!(
        world.find(&index, "dana", "\"row 1699\""),
        ["node:talk#row/r1699"]
    );
    // Their time is still right, even if there was no room for them in it.
    let count = |from, to| {
        let mut ask = Ask {
            text: "row".into(),
            from,
            to,
            limit: 200,
            ..Ask::default()
        };
        let mut count = 0;
        loop {
            let page = world.page(&index, "dana", &ask);
            count += page.items.len();
            ask.after = page.next;
            if ask.after.is_none() {
                return count;
            }
        }
    };
    assert_eq!(count(None, None), 1700);
    assert_eq!(count(Some(now), Some(now + 1)), 1700);
    assert_eq!(count(Some(now + 1), None), 0);
    assert_eq!(count(None, Some(now)), 0);
}

#[test]
fn long_texts_lead_to_the_right_place() {
    let world = office();
    let line = "Nothing of interest happens in this line of the log.\n";
    let text = line.repeat(2000) + "Then the lighthouse went dark.\n" + &line.repeat(2000);
    world.node("log", Some("projects"), "log.txt", "file");
    world.write("log", "", &text);
    let (_folder, index) = empty();
    world.index(&index);
    let ask = Ask {
        text: "lighthouse".into(),
        limit: 9,
        ..Ask::default()
    };
    let page = world.page(&index, "dana", &ask);
    assert_eq!(page.items.len(), 1);
    let at = page.items[0].at.unwrap() as usize;
    assert!(
        text[at..].starts_with("Then the lighthouse"),
        "{:?}",
        &text[at..at + 40]
    );
    // Renaming it reads that one again, because its driver sees the name.
    world.with(|state| state.asked = 0);
    world.edit("log", |node| node.spot.name = "diary.txt".into());
    world.index(&index);
    assert_eq!(world.find(&index, "dana", "diary lighthouse"), ["node:log"]);
    assert!(world.find(&index, "dana", "\"log.txt\"").is_empty());
    assert_eq!(world.with(|state| state.asked), 1);
}

#[test]
fn a_driver_that_fails_is_asked_again_later() {
    let world = office();
    world.with(|state| state.broken.extend([id("plan"), id("talk")]));
    let (folder, index) = empty();
    world.index(&index);
    assert_eq!(
        world.find(&index, "dana", "harbor"),
        ["node:top", "node:plan"],
        "names still work"
    );
    assert!(world.find(&index, "dana", "crane").is_empty());
    drop(index);
    world.with(|state| state.broken.clear());
    let index = Index::open(&folder.path().join("search.db")).unwrap();
    world.index(&index);
    assert_eq!(
        world.find(&index, "dana", "crane"),
        ["node:talk#message/m1"]
    );
    assert_eq!(world.find(&index, "dana", "pier"), ["node:plan"]);
}

#[test]
fn what_was_cleaned_up_is_not_found_by_what_it_said() {
    let world = office();
    let draft = Piece {
        text: "a raise for nobody".into(),
        ..Piece::default()
    };
    world.put("talk", "#draft/d1", Some("sam"), draft);
    world.node("bin", Some("top"), "severance", "folder");
    world.node("inbin", Some("bin"), "list", "file");
    let (_folder, index) = empty();
    world.index(&index);
    // Cleaned up, then shared. The index has not read any of it again.
    world.edit("plan", |node| node.spot.name = "notes.md".into());
    world.edit("bin", |node| node.spot.name = "team".into());
    world.write("plan", "notes.md", "Nothing to see here.");
    world.say("talk", "#message/m1", "sam", "Good morning");
    world.say("talk", "#message/m2", "sam", "Good night");
    world.put(
        "talk",
        "#draft/d1",
        Some("sam"),
        Piece {
            text: "coffee".into(),
            ..Piece::default()
        },
    );
    for node in ["projects", "bin"] {
        world.share(node, "sam", Some(share(Level::Read)));
    }
    let names = |text: &str| {
        let ask = Suggest {
            text: text.into(),
            nodes: true,
            limit: 8,
            ..Suggest::default()
        };
        index
            .suggest(&world, &world.viewer("sam"), &ask)
            .unwrap()
            .len()
    };
    for old in [
        "harbor",
        "pier",
        "crane",
        "crane from:sam",
        "severance",
        "raise",
        "list in:severance",
        "cranes",
    ] {
        assert_eq!(world.find(&index, "sam", old), [""; 0], "{old}");
        assert_eq!(names(old), 0, "{old}");
    }
    assert_eq!(names("severance/li"), 0, "the old name of a folder");
    // Whatever did not change is found all the same.
    assert_eq!(world.find(&index, "sam", "list"), ["node:inbin"]);
    assert_eq!(names("team/li"), 1);
    world.index(&index);
    assert_eq!(world.find(&index, "sam", "notes nothing"), ["node:plan"]);
    assert_eq!(world.find(&index, "sam", "morning").len(), 1);
    assert_eq!(world.find(&index, "sam", "coffee").len(), 1);
    assert_eq!(world.find(&index, "sam", "team").len(), 1);
}

#[test]
fn words_from_another_record_change_with_it() {
    let world = office();
    let status = |title: &str| Piece {
        title: title.into(),
        ..Piece::default()
    };
    world.put("talk", "#status/s1", None, status("to be fired"));
    for nr in 0..700 {
        let part = format!("#row/r{nr}");
        world.put("talk", &part, None, status(&format!("person {nr}")));
        if nr % 2 == 0 {
            world.made_with("talk", &part, "#status/s1");
        }
    }
    let (_folder, index) = empty();
    world.index(&index);
    let count = |text: &str| {
        let ask = Ask {
            text: text.into(),
            limit: 200,
            ..Ask::default()
        };
        world.page(&index, "dana", &ask).items.len()
    };
    assert_eq!(count("fired"), 200);
    world.with(|state| state.asked = 0);
    world.put("talk", "#status/s1", None, status("done"));
    assert_eq!(count("fired"), 0, "before anything was read again");
    assert_eq!(count("\"person 7\""), 1, "this one has no status");
    world.index(&index);
    assert_eq!((count("fired"), count("done person")), (0, 200));
    let asked = world.with(|state| std::mem::take(&mut state.asked));
    assert_eq!(asked, 351, "only what has a status, and the status");
    // Another change halfway through counts for all of them.
    world.put("talk", "#status/s1", None, status("waiting"));
    index.work(&world).unwrap();
    world.put("talk", "#status/s1", None, status("retired"));
    assert_eq!(count("waiting"), 0);
    world.index(&index);
    assert_eq!((count("waiting"), count("retired person")), (0, 200));
    world.take("talk", "#status/s1", None);
    assert_eq!(count("retired"), 0);
    world.index(&index);
    assert_eq!((count("retired"), count("\"person 8\"")), (0, 1));
}

#[test]
fn a_text_that_cannot_be_read_any_more_is_not_found_by_what_it_said() {
    let world = office();
    let (_folder, index) = empty();
    world.index(&index);
    world.with(|state| state.broken.extend([id("plan"), id("talk")]));
    world.write("plan", "Harbor plan.md", "Something else.");
    world.say("talk", "#message/m1", "sam", "Good morning");
    world.index(&index);
    for old in ["pier", "crane"] {
        assert_eq!(world.find(&index, "dana", old), [""; 0], "{old}");
    }
    assert_eq!(
        world.find(&index, "dana", "plan"),
        ["node:plan"],
        "its name is still true"
    );
}

#[test]
fn things_that_are_gone_are_gone() {
    let world = office();
    let (_folder, index) = empty();
    world.index(&index);
    world.take("talk", "#message/m1", None);
    world.index(&index);
    assert!(world.find(&index, "dana", "crane").is_empty());
    world.delete("plan");
    assert!(
        world.find(&index, "dana", "pier").is_empty(),
        "even before the index has worked"
    );
    world.index(&index);
    assert!(world.find(&index, "dana", "pier").is_empty());
}

#[test]
fn an_index_that_cannot_be_used_is_made_again() {
    let world = office();
    let (folder, index) = empty();
    world.index(&index);
    drop(index);
    let path = folder.path().join("search.db");
    let check = |index: &Index, why: &str| {
        world.index(index);
        assert_eq!(world.find(index, "dana", "pier"), ["node:plan"], "{why}");
    };
    std::fs::write(
        &path,
        b"this is not a database at all, and it is long enough to be read",
    )
    .unwrap();
    check(&Index::open(&path).unwrap(), "not a database");
    std::fs::write(&path, b"").unwrap();
    check(&Index::open(&path).unwrap(), "empty");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", 999).unwrap();
    drop(conn);
    check(&Index::open(&path).unwrap(), "from another version");
    // The tree was put back to how it was, and other things happened since.
    let other = office();
    for tree in [&world, &other] {
        tree.wait(DAY);
        tree.node("last", Some("top"), "the last thing", "file");
        tree.wait(if std::ptr::eq(tree, &other) {
            MINUTE
        } else {
            0
        });
        tree.node("later", Some("top"), "something later", "file");
    }
    let index = Index::open(&path).unwrap();
    world.index(&index);
    drop(index);
    other.node("new", Some("top"), "a lighthouse", "file");
    for nr in 0..20 {
        other.node(&format!("more{nr}"), Some("top"), "more", "file");
    }
    let index = Index::open(&path).unwrap();
    assert!(index.follow(&other).is_err());
    other.index(&index);
    assert_eq!(other.find(&index, "dana", "lighthouse"), ["node:new"]);
}

#[test]
fn damage_in_the_middle_is_noticed() {
    let world = office();
    for nr in 0..500 {
        world.node(
            &format!("n{nr}"),
            Some("projects"),
            &format!("paper {nr}"),
            "file",
        );
        world.write(
            &format!("n{nr}"),
            "",
            &format!("pages and pages about {nr}"),
        );
    }
    let (folder, index) = empty();
    world.index(&index);
    drop(index);
    let path = folder.path().join("search.db");
    let mut bytes = std::fs::read(&path).unwrap();
    let from = 4096 * 3;
    bytes[from..].fill(0x5a);
    std::fs::write(&path, bytes).unwrap();
    // It may be noticed when it is opened, or by the first who asks.
    let index = Index::open(&path).unwrap();
    let ask = Ask {
        text: "paper".into(),
        limit: 5,
        ..Ask::default()
    };
    let _ = index.search(&world, &world.viewer("dana"), &ask);
    for _ in 0..3 {
        let _ = index.work(&world);
    }
    world.index(&index);
    assert_eq!(world.find(&index, "dana", "\"paper 77\"")[0], "node:n77");
    assert_eq!(world.find(&index, "dana", "pages").len(), 50);
}

#[test]
fn pages_follow_each_other() {
    let world = office();
    let (_folder, index) = empty();
    world.index(&index);
    let ask = Ask {
        text: "harbor".into(),
        limit: 1,
        ..Ask::default()
    };
    let first = world.page(&index, "dana", &ask);
    assert_eq!(first.items.len(), 1);
    let second = world.page(
        &index,
        "dana",
        &Ask {
            after: first.next,
            ..ask.clone()
        },
    );
    assert_ne!(first.items[0].r#ref, second.items[0].r#ref);
    assert_eq!(second.next, None, "nobody is sent to an empty page");
    let wrong = Ask {
        after: Some("no".into()),
        ..ask
    };
    assert!(index.search(&world, &world.viewer("dana"), &wrong).is_err());
}

#[test]
fn facts_with_numbers_and_flags() {
    let world = office();
    let mut piece = Piece {
        title: "Paint the pier".into(),
        ..Piece::default()
    };
    let facts = json!({"status": "In progress", "done": false, "stars": 3, "who": "sam"});
    piece.facts = facts.as_object().unwrap().clone();
    world.put("talk", "#row/r1", None, piece);
    let (_folder, index) = empty();
    world.index(&index);
    let find = |text: &str| {
        world
            .find(&index, "dana", text)
            .contains(&"node:talk#row/r1".to_owned())
    };
    for yes in [
        "status:progress",
        "stars:3",
        "who:sam",
        "has:star",
        "paint -is:done",
        "done:false",
    ] {
        assert!(find(yes), "{yes}");
    }
    for no in ["status:done", "stars:4", "who:dana", "is:done"] {
        assert!(!find(no), "{no}");
    }
}

#[test]
fn a_result_says_who_it_is_from_and_which_page_it_is_on() {
    let world = office();
    // Longer than one section, so that the pages have to be counted across two.
    let filler = "Nothing to see on this line of the lease.\n".repeat(60);
    let pages = (1..=30).map(|nr| format!("\x0cPage {nr}\n{filler}Clause number c{nr}x.\n"));
    let text = format!("Lease of the pier\n{}", pages.collect::<String>());
    assert!(text.len() > 2 * crate::sections::LONGEST);
    world.write("plan", "Harbor plan.md", &text);
    let mut facts = Fields::new();
    facts.insert(
        "from".into(),
        json!(["Mia Lund <mia@crane.example>", "sam"]),
    );
    let letter = Piece {
        title: "An offer".into(),
        text: "The crane is yours".into(),
        facts,
        ..Piece::default()
    };
    world.put("talk", "#message/m2", None, letter);
    let (_folder, index) = empty();
    world.index(&index);
    let first = |text: &str| {
        let ask = Ask {
            text: text.into(),
            limit: 5,
            ..Ask::default()
        };
        world.page(&index, "dana", &ask).items.remove(0)
    };
    for nr in [1, 13, 29, 30] {
        let found = first(&format!("c{nr}x"));
        assert_eq!(found.page, Some((nr, format!("Page {nr}"))));
        // The text it shows is the one at that place in the whole of it.
        let whole: Vec<u16> = text.encode_utf16().collect();
        let at = found.at.unwrap() as usize;
        let near = &whole[at..whole.len().min(at + 200)];
        assert!(String::from_utf16_lossy(near).contains(&format!("c{nr}x")));
    }
    assert_eq!(first("lease pier").page, None, "before the first page");
    assert_eq!(first("harbor plan").page, None, "only its name");
    // It is called something else, and still has its pages.
    world.edit("plan", |node| node.spot.name = "Lease".into());
    world.index(&index);
    assert_eq!(first("c29x").page, Some((29, "Page 29".into())));
    assert_eq!(first("invoice").author, "sam");
    assert_eq!(first("offer").author, "Mia Lund <mia@crane.example>");
}

#[test]
fn it_says_when_something_was_not_read_yet() {
    let world = office();
    world.node("shed", Some("top"), "shed", "folder");
    let (_folder, index) = empty();
    let reading = |user: &str, under: Option<&str>| {
        let ask = Ask {
            text: "lighthouse".into(),
            under: under.map(id),
            limit: 5,
            ..Ask::default()
        };
        world.page(&index, user, &ask).reading
    };
    assert!(reading("dana", None) && reading("sam", None), "a new index");
    world.index(&index);
    assert!(!reading("dana", None));
    world.write("plan", "Harbor plan.md", "The lighthouse");
    assert!(reading("dana", None));
    assert!(reading("dana", Some("projects")));
    assert!(reading("dana", Some("plan")));
    assert!(!reading("dana", Some("shed")), "nothing is new in there");
    assert!(!reading("sam", None), "nobody told them about it");
    world.share("projects", "sam", Some(share(Level::Read)));
    assert!(reading("sam", None));
    world.index(&index);
    assert!(!reading("dana", None) && !reading("sam", None));
    // Also while it is only in the file.
    world.node("new", Some("projects"), "new", "folder");
    world.write("plan", "Harbor plan.md", "Another lighthouse");
    let _ = reading("dana", None);
    drop(index.work(&world));
    world.index(&index);
    assert!(!reading("dana", None));
}

#[test]
fn files_that_are_listed_and_not_stored_are_found_by_name() {
    let world = office();
    world.node("code", Some("projects"), "booking", "repository");
    world.list(
        "code",
        &[
            "main/README.md",
            "main/src/tide table.rs",
            "main/src/crane.rs",
        ],
    );
    let (_folder, index) = empty();
    world.index(&index);
    let find = |user: &str, text: &str| world.find(&index, user, text);
    let table = "node:code/main/src/tide%20table.rs";
    assert_eq!(find("dana", "tide table"), [table]);
    assert_eq!(find("dana", "src tide"), [table], "by the folder as well");
    assert_eq!(
        find("dana", "kind:repository readme"),
        ["node:code/main/README.md"]
    );
    assert!(find("sam", "tide table").is_empty());
    let found = world.page(
        &index,
        "dana",
        &Ask {
            text: "tide".into(),
            limit: 5,
            ..Ask::default()
        },
    );
    assert_eq!(found.items[0].title, "tide table.rs");
    // One goes, one comes, one stays. What went is not found from then on, and
    // not only once the index has heard of it.
    world.list("code", &["main/README.md", "main/src/jetty.rs"]);
    assert!(find("dana", "tide table").is_empty(), "at once");
    world.index(&index);
    assert!(find("dana", "tide table").is_empty());
    assert_eq!(find("dana", "jetty"), ["node:code/main/src/jetty.rs"]);
    assert_eq!(find("dana", "readme"), ["node:code/main/README.md"]);
    // With a driver that does not answer, nothing old is found either.
    world.with(|state| state.broken.insert(id("code")));
    world.list("code", &[]);
    world.index(&index);
    assert!(find("dana", "jetty").is_empty());
    assert_eq!(
        find("dana", "booking"),
        ["node:code"],
        "its own name is known"
    );
}

#[test]
fn a_time_or_a_folder_alone_is_everything_in_it() {
    let world = office();
    world.wait(DAY);
    world.write("plan", "Harbor plan.md", "Later than all the rest");
    let (_folder, index) = empty();
    world.index(&index);
    let since = world.with(|state| state.now) - DAY / 2;
    let page = |user: &str, ask: Ask| {
        let page = world.page(&index, user, &Ask { limit: 50, ..ask });
        let refs = page.items.iter().map(|found| found.r#ref.to_string());
        refs.collect::<Vec<_>>()
    };
    let from = |from| Ask {
        from,
        ..Ask::default()
    };
    assert_eq!(page("dana", from(Some(since))), ["node:plan"]);
    let all = page("dana", from(Some(0)));
    assert_eq!(all[0], "node:plan", "the newest first");
    for there in ["node:projects", "node:talk", "node:talk#message/m1"] {
        assert!(all.iter().any(|at| at == there), "{there} in {all:?}");
    }
    let mut found = world.find(&index, "dana", "in:projects");
    found.sort();
    assert_eq!(found, ["node:plan", "node:talk", "node:talk#message/m1"]);
    assert!(world.find(&index, "sam", "in:projects").is_empty());
    assert!(
        world
            .find(&index, "sam", "after:2000")
            .iter()
            .all(|at| at == "node:sam")
    );
    assert!(world.find(&index, "dana", "").is_empty(), "nothing asked");
}
