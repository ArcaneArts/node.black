//! Computers in one room, with a real tree as their server and real connections
//! between them.

mod odd;
mod stage;

use nbk_core::op::{Answer, Near, Op};
use nbk_direct::Place;
use nbk_sync::Server;
use odd::hash_of;
use serde_json::json;
use stage::{Computer, Office, film, is_in, meet, wait};
use std::sync::atomic::Ordering;
use std::thread::sleep;
use std::time::{Duration, Instant};

const MB: usize = 1 << 20;

#[test]
fn a_film_comes_from_the_next_desk() {
    let office = Office::new();
    // More than one piece, and one that ends in the middle of one.
    let (long, short) = (film(9 * MB + 77), film(5000));
    office.film("long.mp4", &long);
    office.film("short.mp4", &short);
    let mac = Computer::new(&office, "mac", &office.dana, true);
    let sam = office.person("Sam");
    let pc = Computer::new(&office, "pc", &sam, true);
    mac.follow();
    wait("the first has it", || {
        mac.has("long.mp4", &long) && mac.has("short.mp4", &short)
    });
    let first = mac.line.came();
    assert!(first >= (long.len() + short.len()) as u64);

    meet(&[&mac, &pc]);
    pc.follow();
    wait("the second has it", || {
        pc.has("long.mp4", &long) && pc.has("short.mp4", &short)
    });
    assert_eq!(pc.line.came(), 0, "nothing of it came from the server");

    // And back: something that is new on the first goes to the server once.
    let new = film(3 * MB);
    std::fs::write(mac.folder.join("new.mp4"), &new).unwrap();
    wait("the new one is there too", || pc.has("new.mp4", &new));
    assert_eq!(pc.line.came(), 0);
    assert_eq!(mac.line.came(), first);
}

/// Many at once, and every one of them. Nobody runs out of places for them.
#[test]
fn a_hundred_files_come_from_the_next_desk() {
    let office = Office::new();
    let all: Vec<Vec<u8>> = (0..100).map(|i| film(20_000 + i)).collect();
    for (i, one) in all.iter().enumerate() {
        office.film(&format!("{i}.jpg"), one);
    }
    let everything = |of: &Computer| {
        let mut all = all.iter().enumerate();
        all.all(|(i, one)| of.has(&format!("{i}.jpg"), one))
    };
    let mac = Computer::new(&office, "mac", &office.dana, true);
    mac.follow();
    wait("the first has them", || everything(&mac));
    let pc = Computer::new(&office, "pc", &office.dana, true);
    meet(&[&mac, &pc]);
    pc.follow();
    wait("the second has them", || everything(&pc));
    assert_eq!(pc.line.came(), 0);
}

/// Everybody hears of it at the same moment, and nobody in the room has it.
#[test]
fn the_line_of_the_server_carries_it_once() {
    let office = Office::new();
    let all = ["one", "two", "three"].map(|name| Computer::new(&office, name, &office.dana, true));
    all.iter().for_each(Computer::follow);
    meet(&[&all[0], &all[1], &all[2]]);
    for one in &all {
        one.line.is.pace.store(4 * MB as u64, Ordering::Relaxed);
    }
    let film = film(12 * MB);
    office.film("film.mp4", &film);
    wait("all of them have it", || {
        all.iter().all(|one| one.has("film.mp4", &film))
    });
    let came: u64 = all.iter().map(|one| one.line.came()).sum();
    assert!(came < 13 * MB as u64, "{} MB came", came / MB as u64);
}

/// Somebody is alone and gets a film, and another computer comes in the middle of that.
/// Where nothing moves for seconds, because the computer has other things to do, it goes
/// to the server instead, as it should. So it has a few tries. A calm one needs the first.
#[test]
fn whoever_comes_later_follows_the_one_who_is_there() {
    let came: Vec<u64> = (0..4)
        .map(|_| comes_later())
        .scan(false, |done, came| {
            (!std::mem::replace(done, came == 0)).then_some(came)
        })
        .collect();
    assert_eq!(came.last(), Some(&0), "{came:?} bytes came from the server");
}

/// How much came to the second one from the server.
fn comes_later() -> u64 {
    let office = Office::new();
    let one = Computer::new(&office, "one", &office.dana, true);
    one.follow();
    wait("the server knows of it", || office.nears.users().len() == 1);
    one.line.is.pace.store(20 * MB as u64, Ordering::Relaxed);
    let film = film(50 * MB);
    let node = office.film("film.mp4", &film);
    wait("some of it is there", || one.line.came() > 5 * MB as u64);
    let two = Computer::new(&office, "two", &office.dana, true);
    meet(&[&one, &two]);
    // However busy it is: the server knows who was first, also of what began while nobody
    // else was there. Otherwise the second one never waits for the first.
    let first = Near {
        r#ref: node.into(),
        hash: hash_of(&film),
    };
    wait("the server names the first one", || {
        let Ok(Answer::Near(found)) = two.line.run(Op::from(first.clone()).into()) else {
            panic!("the second one may read it");
        };
        let all = found.from.iter();
        all.inspect(|one| assert!(!one.whole, "it began after us"))
            .count()
            == 1
    });
    two.follow();
    wait("both have it", || {
        one.has("film.mp4", &film) && two.has("film.mp4", &film)
    });
    two.line.came()
}

/// The one that everybody follows is closed in the middle.
#[test]
fn whoever_breaks_off_leaves_the_rest_to_the_server() {
    let office = Office::new();
    let (one, two) = (
        Computer::new(&office, "one", &office.dana, true),
        Computer::new(&office, "two", &office.dana, true),
    );
    one.follow();
    two.follow();
    meet(&[&one, &two]);
    one.line.is.pace.store(3 * MB as u64, Ordering::Relaxed);
    two.line.is.pace.store(30 * MB as u64, Ordering::Relaxed);
    let film = film(16 * MB);
    office.film("film.mp4", &film);
    wait("the first got some", || {
        one.line.came() + two.line.came() > 5 * MB as u64
    });
    // Whichever was first, both ends of the way are gone.
    one.device.stop();
    wait("the second has all of it", || two.has("film.mp4", &film));
}

#[test]
fn whoever_does_not_want_this_is_left_alone() {
    let office = Office::new();
    let film = film(2 * MB);
    office.film("film.mp4", &film);
    let (on, off) = (
        Computer::new(&office, "on", &office.dana, true),
        Computer::new(&office, "off", &office.dana, false),
    );
    sleep(Duration::from_secs(1));
    // By itself in the room, it does not listen either.
    assert_eq!(on.direct.state().listens, []);
    on.follow();
    wait("it has it", || on.has("film.mp4", &film));
    off.follow();
    wait("so does the other", || off.has("film.mp4", &film));
    assert_eq!(off.line.came(), film.len() as u64);
    assert_eq!(on.direct.state().listens, []);

    // Somebody turns it on, and then an Admin turns it off for everybody.
    off.direct.turn(true);
    meet(&[&on, &off]);
    let all_off = json!({ "values": { "files/direct": false } });
    office.ok("set_defaults", all_off);
    on.direct.turn(true);
    off.direct.turn(true);
    wait("both are closed", || {
        let state = [on.direct.state(), off.direct.state()];
        state
            .iter()
            .all(|it| it.off_for_all && it.listens.is_empty())
    });
    let second = stage::film(2 * MB + 1);
    office.film("second.mp4", &second);
    wait("both have it", || {
        on.has("second.mp4", &second) && off.has("second.mp4", &second)
    });
    assert_eq!(on.line.came(), (film.len() + second.len()) as u64);
    assert_eq!(off.line.came(), (film.len() + second.len()) as u64);
}

/// Their computer is in the same room when somebody takes the folder away from them,
/// with a film half way there.
#[test]
fn access_that_is_taken_away_ends_a_copy_in_the_middle() {
    let office = Office::new();
    let sam = office.person("Sam");
    let mac = Computer::new(&office, "mac", &office.dana, true);
    let pc = Computer::new(&office, "pc", &sam, true);
    mac.follow();
    pc.follow();
    meet(&[&mac, &pc]);
    for one in [&mac, &pc] {
        one.line.is.pace.store(2 * MB as u64, Ordering::Relaxed);
    }
    let film = film(24 * MB);
    office.film("film.mp4", &film);
    let half = || mac.line.came() + pc.line.came();
    wait("some of it is there", || half() > 6 * MB as u64);
    office.ok("unshare", json!({ "ref": "/Work", "user": sam }));
    wait("the first has it all", || mac.has("film.mp4", &film));
    let state = office.place("pc-state");
    // The device hears of it as well, and lets go of what it had.
    wait("nothing of it is left", || !is_in(&state, &film[..1000]));
    assert!(!pc.folder.join("film.mp4").exists());
}

/// Somebody takes their computer to another network, or it was never the same one:
/// the addresses are, and somebody else is there.
#[test]
fn another_network_with_the_same_addresses_costs_a_moment() {
    let office = Office::new();
    let film = film(2 * MB);
    office.film("film.mp4", &film);
    let mac = Computer::new(&office, "mac", &office.dana, true);
    mac.follow();
    wait("the first has it", || mac.has("film.mp4", &film));
    let pc = Computer::new(&office, "pc", &office.dana, true);
    meet(&[&mac, &pc]);
    // Now it is somewhere else, and the server does not know that yet.
    let elsewhere = Place {
        ip: "10.9.8.7".parse().unwrap(),
        bits: 24,
    };
    *mac.at.lock().unwrap() = vec![elsewhere];
    mac.direct.turn(true);
    wait("nothing listens there any more", || {
        mac.direct.state().listens.is_empty()
    });
    let began = Instant::now();
    pc.follow();
    wait("the second has it", || pc.has("film.mp4", &film));
    assert_eq!(pc.line.came(), film.len() as u64);
    assert!(
        began.elapsed() < Duration::from_secs(12),
        "{:?}",
        began.elapsed()
    );
}
