//! The program is killed at any moment, again and again. What is left has to be
//! right, or has to make itself right.

use super::access::Game;
use super::world::World;
use crate::{Ask, Index};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const FOLDER: &str = "NBK_SEARCH_KILL";
const NAME: &str = "tests::kill::one_that_is_killed";

/// Always the same tree, so that every program sees the same.
fn world(steps: usize) -> World {
    let mut game = Game::new(77);
    game.play(steps);
    game.world
}

const STEPS: usize = 900;

/// Only does something when the other test starts it.
#[test]
fn one_that_is_killed() {
    let Ok(folder) = std::env::var(FOLDER) else {
        return;
    };
    let world = world(STEPS);
    let index = Index::open(&Path::new(&folder).join("search.db")).unwrap();
    println!("ready");
    while index.work(&world).unwrap().waiting > 0 {}
    // Then the same over and over, with everything read again.
    loop {
        world.with(|state| {
            let again: Vec<_> = state.changes.iter().rev().take(40).cloned().collect();
            for mut change in again {
                change.number = state.changes.len() as i64 + 1;
                state.changes.push(change);
            }
        });
        index.work(&world).unwrap();
    }
}

fn answers(world: &World, index: &Index) -> Vec<String> {
    let mut out = Vec::new();
    for user in ["dana", "sam", "claude"] {
        for text in [
            "harbor",
            "plan",
            "invoice from:dana",
            "東京",
            "muller",
            "boat rope",
        ] {
            let ask = Ask {
                text: text.into(),
                limit: 200,
                ..Ask::default()
            };
            let page = world.page(index, user, &ask);
            out.push(format!("{user} {text}: {:?}", page.items));
        }
    }
    out
}

#[test]
fn killed_at_any_moment_it_is_right_afterwards() {
    let world = world(STEPS);
    let (_other, fresh) = super::world::empty();
    world.index(&fresh);
    let want = answers(&world, &fresh);
    let folder = tempfile::tempdir().unwrap();
    for round in 0..14 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact", "--nocapture", "--test-threads=1"])
            .env(FOLDER, folder.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut seen = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        while !line.contains("ready") {
            line.clear();
            assert!(
                std::io::BufRead::read_line(&mut seen, &mut line).unwrap() > 0,
                "it never began"
            );
        }
        std::thread::sleep(Duration::from_millis(
            [3, 11, 40, 90, 170, 7, 25][round % 7],
        ));
        child.kill().unwrap();
        child.wait().unwrap();
        if round % 3 == 2 {
            // The changes it had followed are not in this list, so it starts
            // over, or it goes on from where it was. Either way it is right.
            let index = Index::open(&folder.path().join("search.db")).unwrap();
            let _ = index.follow(&world);
            world.index(&index);
            assert_eq!(answers(&world, &index), want, "round {round}");
        }
        if round % 5 == 4 {
            std::fs::remove_file(folder.path().join("search.db")).unwrap();
            let _ = std::fs::remove_file(folder.path().join("search.db-wal"));
            let _ = std::fs::remove_file(folder.path().join("search.db-shm"));
        }
    }
}
