//! The scenes that the window of the tray is looked at and checked with. They are written by the
//! code that makes the real ones, so a picture has the words people get.
//!
//! After changing words, write them anew: `NBK_WRITE=1 cargo test -p nbk-desktop --test scenes`
#![cfg(unix)]

use nbk_desktop::{Scene, StandIn, tray};
use std::{collections::BTreeMap, env, fs, path::Path};

#[test]
fn the_page_is_looked_at_with_the_real_words() {
    let home = Some(Path::new("/Users/sam"));
    let mut all: BTreeMap<&str, _> = Scene::ALL
        .iter()
        .map(|(name, scene)| (*name, tray(&StandIn::new(*scene).now(), None, home)))
        .collect();
    let mut paused = StandIn::new(Scene::InStep).now();
    (paused.paused, paused.waiting) = (true, 2);
    all.insert("paused", tray(&paused, Some("at 15:00"), home));
    let mut crowd = StandIn::new(Scene::Moving).now();
    crowd.coming = 1_240;
    let long = "a name that somebody made far too long because nobody ever told them to stop ";
    crowd.moving[0].name = long.repeat(3);
    crowd.folders[0].name = long.repeat(3);
    crowd.lately[0].name = long.repeat(3);
    crowd.stuck = StandIn::new(Scene::Stuck).now().stuck;
    crowd.stuck[0].name = long.repeat(3);
    all.insert("crowd", tray(&crowd, None, home));

    let words = serde_json::to_string_pretty(&all).unwrap() + "\n";
    // The same file, wherever this runs.
    let words = words
        .replace("this computer", "this Mac")
        .replace("This computer", "This Mac");
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("web/scenes.json");
    if env::var_os("NBK_WRITE").is_some() {
        fs::write(&file, &words).unwrap();
    }
    let there = fs::read_to_string(&file)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        there == words,
        "web/scenes.json is old. Write it anew with NBK_WRITE=1"
    );
}
