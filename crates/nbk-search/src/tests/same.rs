//! What somebody cannot open changes nothing for them. Two organizations are
//! compared that differ only in things Lee cannot open, and every answer Lee
//! gets has to be the same, letter for letter.

use super::chance::Chance;
use super::world::*;
use crate::find::Far;
use crate::source::Gate;
use crate::{Ask, Suggest};
use nbk_core::{Level, Time};
use nbk_driver::{Fields, Piece};

const WORDS: [&str; 20] = [
    "harbor",
    "harbour",
    "plan",
    "plans",
    "planet",
    "budget",
    "boat",
    "boats",
    "invoice",
    "report",
    "reports",
    "summer",
    "crew",
    "hafenplan",
    "harborplan",
    "master",
    "meeting",
    "photo",
    "salary",
    "merger",
];
/// Words that are nearly the ones above, or that only hidden things have.
const HIDDEN: [&str; 14] = [
    "harbro",
    "harbors",
    "harborx",
    "plann",
    "budgets",
    "budgit",
    "boatz",
    "invoicing",
    "merger",
    "salary",
    "takeover",
    "masterplan",
    "reportz",
    "layoffs",
];

fn text(chance: &mut Chance, words: &[&str], most: usize) -> String {
    let count = 1 + chance.below(most);
    let all: Vec<&str> = (0..count).map(|_| *chance.pick(words)).collect();
    all.join(" ")
}

fn piece(chance: &mut Chance, words: &[&str], now: Time, from: &str) -> Piece {
    let mut facts = Fields::new();
    facts.insert("from".into(), from.into());
    Piece {
        title: text(chance, words, 2),
        text: text(chance, words, 14),
        when: Some(now),
        facts,
        ..Piece::default()
    }
}

/// Makes one of the two. `more` says whether the hidden things are in it.
fn make(seed: u64, more: bool) -> World {
    let world = World::new();
    for user in ["dana", "sam", "lee"] {
        world.user(user, &format!("{user} Reyes"), false);
    }
    world.share("top", "dana", Some(share(Level::Admin)));
    world.node("work", Some("top"), "work harbor", "folder");
    world.share("work", "lee", Some(share(Level::Write)));
    world.node("talk", Some("work"), "talk", "channel");
    // Each has chance of its own, so the hidden things do not move the others.
    let (mut open, mut hidden) = (Chance::new(seed), Chance::new(seed + 1000));
    let mut both: Vec<&str> = WORDS.to_vec();
    both.extend(HIDDEN);
    world.node("vault", Some("work"), "vault", "folder");
    world.node("plans", Some("work"), "plans", "folder");
    if more {
        // Closed folders with names that are asked for, and one in between.
        world.node("plans2", Some("vault"), "plans", "folder");
        world.node("plans3", Some("sam"), "plans archive", "folder");
        world.node("harbor2", Some("vault"), "harbor", "folder");
        world.node("inner", Some("plans"), "budget", "folder");
        world.edit("inner", |node| node.spot.gate = Gate::Limited);
    }
    world.edit("vault", |node| node.spot.gate = Gate::Limited);
    for nr in 0..120 {
        if more {
            for part in 0..hidden.below(4) {
                let (id, now) = (format!("h{nr}-{part}"), world.with(|state| state.now));
                let name = text(&mut hidden, &both, 3);
                match hidden.below(4) {
                    0 => {
                        // In a folder Lee sees greyed out.
                        world.node(&id, Some("vault"), &name, "file");
                        world.write(&id, &name, &text(&mut hidden, &both, 20));
                    }
                    1 => {
                        // Right where Lee works, with its own list of people.
                        world.node(&id, Some("work"), &name, "secret");
                        world.edit(&id, |node| node.spot.gate = Gate::Limited);
                        world.write(&id, &name, &text(&mut hidden, &both, 20));
                    }
                    2 => {
                        // Somebody else's own part of a channel Lee is in.
                        let piece = piece(&mut hidden, &both, now, "sam");
                        world.put("talk", &format!("#draft/{id}"), Some("sam"), piece);
                    }
                    _ => {
                        world.node(&id, Some("sam"), &name, "folder");
                        let piece = piece(&mut hidden, &both, now, "lee");
                        world.put(&id, "#message/x", None, piece);
                    }
                }
            }
        }
        let (id, now) = (format!("o{nr}"), world.with(|state| state.now));
        let name = text(&mut open, &WORDS, 3);
        match open.below(3) {
            0 => {
                let folder = *open.pick(&["work", "plans"]);
                world.node(&id, Some(folder), &name, "file");
                world.write(&id, &name, &text(&mut open, &WORDS, 20));
            }
            1 => {
                let from = *open.pick(&["dana", "sam", "lee"]);
                let when = now + (open.below(9) as Time - 4) * DAY;
                let piece = piece(&mut open, &WORDS, when, from);
                world.put("talk", &format!("#message/{id}"), None, piece);
            }
            _ => world.node(&id, Some("lee"), &name, "folder"),
        }
        world.wait(open.below(3) as Time * MINUTE);
    }
    world
}

fn compare(seed: u64) {
    let (without, with) = (make(seed, false), make(seed, true));
    let ((_a, small), (_b, large)) = (empty(), empty());
    without.index(&small);
    with.index(&large);
    for index in [&small, &large] {
        for nr in [3, 9, 14, 14, 14, 50] {
            let at = format!("node:o{nr}").parse().unwrap();
            index.opened(&id("lee"), &at, NOW - 400 * DAY);
            // What others open is nobody's business either.
            index.opened(
                &id("sam"),
                &format!("node:o{}", nr + 1).parse().unwrap(),
                NOW,
            );
        }
    }
    let mut chance = Chance::new(seed + 5);
    let mut asks: Vec<String> = Vec::new();
    for word in WORDS.iter().chain(&HIDDEN) {
        asks.extend([
            word.to_string(),
            word[..word.len().min(4)].into(),
            format!("{word} {}", chance.pick(&WORDS)),
        ]);
        asks.extend([
            format!("in:plans {word}"),
            format!("in:harbor {word}"),
            format!("in:budget {word}"),
            format!("from:sam {word}"),
            format!("{word} -plan"),
            format!("kind:secret {word}"),
        ]);
    }
    let caps = [
        Far::default(),
        Far {
            newest: 8,
            to_come: 3,
            enough: 5,
            guesses: 6,
            folders: 3,
        },
        Far {
            newest: 8,
            to_come: 3,
            enough: 5,
            guesses: 6,
            folders: 500,
        },
    ];
    for _ in 0..60 {
        let text = chance.pick(&asks).clone();
        let mut viewer = without.viewer("lee");
        if chance.one_in(4) {
            viewer.only = Some([id("work"), id("vault")].into());
        }
        let under = chance.one_in(4).then(|| id("work"));
        for far in caps {
            let mut ask = Ask {
                text: text.clone(),
                under: under.clone(),
                limit: 7,
                ..Ask::default()
            };
            for _ in 0..4 {
                let one = small.search_as_far(&without, &viewer, &ask, far).unwrap();
                let two = large.search_as_far(&with, &viewer, &ask, far).unwrap();
                assert_eq!(one, two, "{text:?} with {far:?}, seed {seed}");
                match one.next {
                    Some(next) => ask.after = Some(next),
                    None => break,
                }
            }
        }
        for before in ["", "plans/", "budget/", "vault/plans/"] {
            let ask = Suggest {
                text: format!("{before}{text}"),
                under: under.clone(),
                folders: before.is_empty() && chance.one_in(3),
                nodes: true,
                people: true,
                limit: 8,
                ..Suggest::default()
            };
            let one = small.suggest(&without, &viewer, &ask).unwrap();
            let two = large.suggest(&with, &viewer, &ask).unwrap();
            assert_eq!(one, two, "suggestions for {ask:?}, seed {seed}");
        }
    }
}

#[test]
fn hidden_things_change_nothing_1() {
    compare(1);
}

#[test]
fn hidden_things_change_nothing_2() {
    compare(2);
}

#[test]
fn hidden_things_change_nothing_3() {
    compare(3);
}

#[test]
fn hidden_things_change_nothing_4() {
    compare(4);
}
