//! A hundred searches at the made-up company, with what should come first.
//!
//! The list was written before anybody saw a result. If a change to the ranking
//! makes one better and another worse, the numbers below say so.

use super::office::office;
use super::world::*;
use crate::{Ask, Index, Suggest};

/// Who asks, what they type, and what they want. Any of several is fine if they
/// are separated by a space.
const SEARCHES: &[(&str, &str, &str)] = &[
    // Names, whole and in part.
    ("dana", "handbook", "handbook"),
    ("dana", "handb", "handbook"),
    ("dana", "budget 2026", "budget26"),
    ("dana", "2025 budget", "budget25"),
    ("dana", "budget", "budget26"),
    ("dana", "harbor lease", "lease lease_draft"),
    ("dana", "lease signed", "lease"),
    ("dana", "lease draft", "lease_draft"),
    ("dana", "q3 report", "q3"),
    ("dana", "q3", "q3"),
    ("sam", "payroll", "payroll"),
    ("sam", "pricing", "pricing"),
    ("mia", "readme", "readme"),
    ("claude", "deploy.sh", "deploy"),
    ("claude", "deploy", "deploy"),
    ("claude", "checkoutflow", "checkout"),
    ("claude", "checkout flow", "checkout"),
    ("claude", "harbormaster", "harbormaster"),
    ("claude", "harbor master", "harbormaster"),
    ("ana", "logo", "logo"),
    ("ana", "logo dark", "logo"),
    ("tom", "bluebird", "bluebird inbox#message/mast"),
    ("tom", "albatross", "albatross"),
    ("tom", "guest wifi", "wifi"),
    ("tom", "evacuation", "evac"),
    ("dana", "board minutes", "minutes"),
    ("dana", "vendor", "vendor"),
    ("dana", "website", "website"),
    ("dana", "inbox", "inbox"),
    ("dana", "calendar", "calendar"),
    ("dana", "weekly notes 100", "notes0"),
    ("dana", "IMG_9071", "beach"),
    // Words in a text.
    ("dana", "wifi password", "wifi"),
    ("tom", "sick leave", "handbook"),
    ("tom", "opening hours", "handbook"),
    ("tom", "red box", "general#message/keys"),
    ("tom", "crane keys", "general#message/keys"),
    (
        "sam",
        "electric ferry",
        "calendar#event/ferrydemo inbox#message/ferry",
    ),
    ("sam", "electric ferry offer", "inbox#message/ferry"),
    ("sam", "ferry forty seats", "inbox#message/ferry"),
    ("sam", "board approved purchase", "minutes"),
    (
        "jonas",
        "roof permit",
        "inbox#message/permit tasks#row/roof",
    ),
    ("jonas", "permit 2217", "inbox#message/permit"),
    ("jonas", "trusses", "tasks#row/roof"),
    ("claude", "voucher", "shop#message/voucher checkout"),
    ("claude", "voucher code bug", "shop#message/voucher"),
    ("claude", "certificate expired", "shop#message/outage"),
    ("claude", "applyVoucherCode", "checkout"),
    ("claude", "rsync", "deploy"),
    ("claude", "pnpm dev", "readme"),
    ("tom", "osmosis", "bluebird"),
    ("tom", "rack seven", "bluebird"),
    ("dana", "sail maker", "cv"),
    ("dana", "passport", "todo"),
    ("dana", "gothenburg flight", "inbox#message/flight"),
    ("dana", "QX7R2L", "inbox#message/flight"),
    ("dana", "88-1204", "inbox#message/claim"),
    ("dana", "storm damage", "inbox#message/claim"),
    ("mia", "swedish leaflet", "tasks#row/translate"),
    ("mia", "showers", "tasks#row/showers survey"),
    ("mia", "revenue twelve percent", "q3"),
    ("mia", "forty new customers", "q2"),
    ("ana", "vanilla sugar", "recipe"),
    ("sam", "surprise party", "dm#message/surprise"),
    ("dana", "christmas party", "general#message/party"),
    ("dana", "ask for agnes", "vendor"),
    // The newest, or the next.
    (
        "dana",
        "summer regatta",
        "calendar#event/regatta26 calendar#event/regatta25",
    ),
    ("dana", "crane inspection westport", "calendar#event/crane"),
    ("dana", "dentist", "calendar#event/dentist"),
    ("dana", "boat show gothenburg", "calendar#event/boatshow"),
    ("tom", "pontoon c", "tasks#row/pontoon yard#message/leak"),
    ("tom", "pontoon leaking", "yard#message/leak"),
    ("dana", "reset password", "inbox#message/reset"),
    // Typing mistakes.
    ("dana", "handbok", "handbook"),
    ("dana", "payrol", "payroll"),
    ("dana", "budgte 2026", "budget26"),
    ("dana", "evacuaton plan", "evac"),
    ("dana", "certifcate expired", "shop#message/outage"),
    ("dana", "albatros", "albatross"),
    ("dana", "bleubird", "bluebird inbox#message/mast"),
    ("dana", "dentsit", "calendar#event/dentist"),
    (
        "dana",
        "gotenburg",
        "inbox#message/flight calendar#event/boatshow",
    ),
    ("dana", "surpise party", "dm#message/surprise"),
    ("dana", "osmossis", "bluebird"),
    // Accents, compounds, other scripts.
    ("ana", "creme brulee", "recipe"),
    ("ana", "crème brûlée", "recipe"),
    ("mia", "smorgasbord", "smorgas"),
    ("mia", "smoergaasbord", "smorgas"),
    ("jonas", "hafenordnung", "hafen"),
    ("jonas", "gastliegeplätze", "hafen"),
    ("jonas", "liegeplatz verzeichnis", "hafen"),
    ("jonas", "winterlager", "winterplan"),
    ("jonas", "lagerplan", "winterplan"),
    ("lee", "東京", "tokyo"),
    ("lee", "ボートショー", "tokyo"),
    ("lee", "電動ボート", "tokyo"),
    ("dana", "zoe vandermeer", "cv"),
    // Facts and more.
    ("dana", "from:ingrid ferry", "inbox#message/ferry"),
    ("dana", "from:tom crane", "general#message/keys"),
    (
        "dana",
        "from:westport has:file roof",
        "inbox#message/permit",
    ),
    ("dana", "from:jonas has:file", "yard#message/leak"),
    ("dana", "has:picture", "general#message/baby"),
    ("dana", "status:done certificate", "tasks#row/certs"),
    ("dana", "who:tom pontoon", "tasks#row/pontoon"),
    ("dana", "\"spare keys\"", "general#message/keys"),
    ("dana", "in:finance lease -draft", "lease"),
    (
        "dana",
        "kind:calendar ferry electric",
        "calendar#event/ferrydemo",
    ),
    ("dana", "tom keys crane", "general#message/keys"),
    ("dana", "kim novak mast", "inbox#message/mast bluebird"),
    // One word that is nowhere.
    ("dana", "handbook expenses kilometers", "handbook"),
    (
        "dana",
        "electric ferry quotation nordic",
        "inbox#message/ferry",
    ),
];

struct Result {
    first: usize,
    three: usize,
    ten: usize,
    wrong: Vec<String>,
}

fn places(world: &World, index: &Index) -> Result {
    let mut out = Result {
        first: 0,
        three: 0,
        ten: 0,
        wrong: vec![],
    };
    for (user, text, want) in SEARCHES {
        let ask = Ask {
            text: (*text).into(),
            limit: 10,
            ..Ask::default()
        };
        let page = world.page(index, user, &ask);
        let refs: Vec<String> = page.items.iter().map(|it| it.r#ref.to_string()).collect();
        let wants: Vec<String> = want.split(' ').map(|want| format!("node:{want}")).collect();
        let place = refs.iter().position(|found| wants.contains(found));
        out.first += usize::from(place == Some(0));
        out.three += usize::from(place.is_some_and(|place| place < 3));
        out.ten += usize::from(place.is_some());
        if place != Some(0) {
            let titles: Vec<_> = page
                .items
                .iter()
                .take(3)
                .map(|it| format!("{} ({})", it.title, it.r#ref))
                .collect();
            out.wrong.push(format!(
                "{user}: {text:?} wants {want}, at {place:?}, got {titles:?}"
            ));
        }
    }
    out
}

#[test]
fn what_people_look_for_comes_first() {
    let world = office();
    let (_folder, index) = empty();
    world.index(&index);
    let things = world.with(|state| {
        let things = state.nodes.values().map(|node| 1 + node.things.len());
        things.sum::<usize>()
    });
    let result = places(&world, &index);
    let all = SEARCHES.len();
    println!("{things} things, {all} searches");
    println!(
        "first: {}, in the first three: {}, in the first ten: {}",
        result.first, result.three, result.ten
    );
    for wrong in &result.wrong {
        println!("  {wrong}");
    }
    assert!(things > 2500 && all >= 100);
    assert!(
        result.first * 100 >= all * 95,
        "first: {} of {all}",
        result.first
    );
    assert!(
        result.three * 100 >= all * 98,
        "in the first three: {} of {all}",
        result.three
    );
}

#[test]
fn a_few_letters_are_enough_for_a_name() {
    let world = office();
    let (_folder, index) = empty();
    world.index(&index);
    let typed = [
        ("dana", "hand", "handbook"),
        ("dana", "bud", "budget26"),
        ("dana", "fin", "finance"),
        ("dana", "web", "website"),
        ("dana", "tom", "tom"),
        ("dana", "mull", "jonas"),
        ("dana", "ana", "ana"),
        ("dana", "lind", "mia"),
        ("dana", "pric", "pricing"),
        ("dana", "finance/pay", "payroll"),
        ("claude", "check", "checkout"),
        ("claude", "read", "readme"),
        ("jonas", "wint", "winterplan"),
        ("tom", "blue", "bluebird"),
        ("lee", "東京", "tokyo"),
    ];
    let mut wrong = Vec::new();
    for (user, text, want) in typed {
        let ask = Suggest {
            text: text.into(),
            nodes: true,
            people: true,
            limit: 8,
            ..Suggest::default()
        };
        let all = index.suggest(&world, &world.viewer(user), &ask).unwrap();
        let refs: Vec<String> = all.iter().map(|it| it.r#ref.to_string()).collect();
        if !refs.iter().take(3).any(|it| *it == format!("node:{want}")) {
            wrong.push(format!(
                "{text:?} wants {want}: {:?}",
                all.iter().map(|it| &it.name).collect::<Vec<_>>()
            ));
        }
    }
    println!("{wrong:#?}");
    assert!(wrong.len() <= 1, "{wrong:#?}");
}
