//! How large and how fast the index is with 2 million nodes and 200,000
//! messages. The tree is made up on the fly and never in memory.
//!
//! ```text
//! cargo run --release -p nbk-search --example measure -- build /tmp/x/search.db
//! cargo run --release -p nbk-search --example measure -- ask /tmp/x/search.db
//! cargo run --release -p nbk-search --example measure -- many /tmp/x/search.db
//! cargo run --release -p nbk-search --example measure -- change /tmp/x/search.db
//! ```
//!
//! The last one writes, and then the index no longer fits the made-up tree. So
//! give it a copy.
//!
//! On a busy computer the time on the clock says little. So the time the
//! processor worked is given next to it.

use nbk_core::{Level, NodeId, Part, Ref, Result, Share, Time};
use nbk_driver::{Fields, Piece};
use nbk_search::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const AREAS: u64 = 200;
const FOLDERS: u64 = 10_000;
const FILES: u64 = 1_990_000;
const MESSAGES: u64 = 200_000;
const NOW: Time = 1_798_113_600_000;
const HOUR: Time = 3_600_000;

const WORDS: [&str; 60] = [
    "harbor", "plan", "budget", "boat", "invoice", "summer", "crew", "master", "draft", "meeting",
    "photo", "table", "rope", "sail", "engine", "winter", "storage", "crane", "dock", "school",
    "ferry", "paint", "roof", "safety", "ticket", "letter", "contract", "survey", "design", "logo",
    "server", "client", "review", "release", "window", "garden", "kitchen", "travel", "hotel",
    "flight", "music", "video", "lesson", "recipe", "doctor", "school", "sport", "ticket", "phone",
    "camera", "market", "price", "order", "delivery", "customer", "partner", "offer", "stock",
    "repair", "manual",
];

/// Chance that is the same for the same number.
fn mix(n: u64, salt: u64) -> u64 {
    let mut x = (n ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 31;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 29)
}

fn word(n: u64, salt: u64) -> &'static str {
    WORDS[(mix(n, salt) % WORDS.len() as u64) as usize]
}

/// One of 40,000 words that are rarer.
fn rare(n: u64, salt: u64) -> String {
    let (consonants, vowels) = (b"bdfgklmnprstvz", b"aeiou");
    let mut left = mix(n, salt) % 40_000;
    let mut out = String::new();
    for at in 0..6 {
        let from: &[u8] = if at % 2 == 0 { consonants } else { vowels };
        out.push(char::from(from[(left % from.len() as u64) as usize]));
        left = left / from.len() as u64 + at * 7;
    }
    out
}

fn file_name(n: u64) -> String {
    match n % 4 {
        0 => format!("Report {} {}.pdf", word(n, 1), rare(n, 2)),
        1 => format!("IMG_{:06}.jpg", n % 1_000_000),
        2 => format!("{} {} {}.md", rare(n, 2), word(n, 1), n % 90),
        _ => format!("{}-{}-{}.xlsx", word(n, 1), word(n, 3), rare(n, 2)),
    }
}

fn text(n: u64, words: u64) -> String {
    let mut out = String::new();
    for at in 0..words {
        let salt = 10 + at;
        match mix(n, salt + 1000) % 5 {
            0 => out += &rare(n, salt),
            1 | 2 => out += word(n, salt),
            _ => {
                out +=
                    ["the", "a", "and", "is", "to", "for", "we", "it"][(mix(n, salt) % 8) as usize]
            }
        }
        out.push(if at % 12 == 11 { '\n' } else { ' ' });
    }
    out
}

/// The made-up tree, and what was changed in it.
#[derive(Default)]
struct Tree {
    changes: Mutex<Vec<Change>>,
    shares: Mutex<BTreeMap<String, BTreeMap<NodeId, Share>>>,
}

fn id(text: &str) -> NodeId {
    text.parse().unwrap()
}

fn number(id: &str) -> u64 {
    id[1..].parse().unwrap_or(0)
}

fn read() -> Share {
    Share {
        level: Level::Read,
        only_here: false,
        until: None,
    }
}

impl Tree {
    fn new() -> Self {
        let tree = Self::default();
        let mut shares = tree.shares.lock().unwrap();
        let mut give = |node: String, user: &str| {
            shares.entry(node).or_default().insert(id(user), read());
        };
        give("top".into(), "dana");
        for n in 0..100 {
            // A hundred folders without others in them.
            give(format!("s{}", n * 97 + 5), "lee");
            // A hundred with fifty more in each.
            give(format!("a{}", n * 2), "mia");
        }
        give("f1234567".into(), "sam");
        drop(shares);
        tree
    }

    fn share(&self, node: &str, user: &str) {
        let mut shares = self.shares.lock().unwrap();
        shares
            .entry(node.into())
            .or_default()
            .insert(id(user), read());
        self.changed(node, Touched::Node);
    }

    fn changed(&self, node: &str, what: Touched) {
        let mut changes = self.changes.lock().unwrap();
        let number = changes.len() as i64 + 1;
        changes.push(Change {
            number,
            node: id(node),
            at: NOW,
            what,
        });
    }

    fn make(&self, node: &str) -> Spot {
        let n = number(node);
        let (parent, name, kind) = match (node, &node[..1]) {
            ("top", _) => (None, "Company".to_owned(), "folder"),
            ("users", _) => (Some("top".to_owned()), "users".into(), "folder"),
            ("inbox", _) => (Some("top".into()), "Office inbox".into(), "inbox"),
            (_, "a") => (Some("top".into()), format!("{} {n}", word(n, 5)), "folder"),
            (_, "s") => (
                Some(format!("a{}", n % AREAS)),
                format!("{} {}", rare(n, 6), word(n, 7)),
                "folder",
            ),
            (_, "f") => (Some(format!("s{}", n % FOLDERS)), file_name(n), "file"),
            _ => (Some("users".into()), node.to_owned(), "user"),
        };
        let user = kind == "user";
        Spot {
            id: id(node),
            parent: parent.map(|parent| id(&parent)),
            name,
            kind: kind.into(),
            holds_nodes: matches!(kind, "folder" | "user"),
            shares: self
                .shares
                .lock()
                .unwrap()
                .get(node)
                .cloned()
                .unwrap_or_default(),
            gate: if user {
                Gate::Personal { avatar: false }
            } else {
                Gate::Open
            },
            trashed: false,
            changed: NOW - (mix(n, 8) % 30_000) as Time * HOUR,
            people: if kind == "file" {
                vec![id(PEOPLE[(n % 4) as usize])]
            } else {
                vec![]
            },
            has_contents: kind == "file" && n.is_multiple_of(100),
            has_inside: kind == "inbox",
        }
    }
}

const PEOPLE: [&str; 4] = ["dana", "sam", "lee", "mia"];

impl Source for Tree {
    fn last_change(&self) -> Result<i64> {
        Ok(self.changes.lock().unwrap().len() as i64)
    }
    fn changes(&self, after: i64, limit: usize) -> Result<Vec<Change>> {
        let changes = self.changes.lock().unwrap();
        Ok(changes
            .iter()
            .skip(after.max(0) as usize)
            .take(limit)
            .cloned()
            .collect())
    }
    fn spot(&self, node: &NodeId) -> Result<Option<Spot>> {
        Ok(Some(self.make(node.as_str())))
    }
    fn top(&self) -> Result<Option<Spot>> {
        Ok(Some(self.make("top")))
    }
    fn inside(&self, node: &NodeId, after: Option<&NodeId>, limit: usize) -> Result<Vec<Spot>> {
        // Not sorted by ID as the real one is, but always in the same order.
        let n = number(node.as_str());
        let of = |letter: &str, first: u64, step: u64, end: u64| -> Vec<Spot> {
            let from = after.map_or(first, |after| number(after.as_str()) + step);
            let all = (from..end).step_by(step as usize).take(limit);
            all.map(|n| self.make(&format!("{letter}{n}"))).collect()
        };
        Ok(match (node.as_str(), &node.as_str()[..1]) {
            ("top", _) => {
                let mut all = match after {
                    None => vec![self.make("users"), self.make("inbox")],
                    Some(_) => vec![],
                };
                all.extend(of("a", 0, 1, AREAS));
                all.truncate(limit);
                all
            }
            ("users", _) if after.is_none() => PEOPLE.iter().map(|user| self.make(user)).collect(),
            (_, "a") => of("s", n, AREAS, FOLDERS),
            (_, "s") => of("f", n, FOLDERS, FILES),
            _ => vec![],
        })
    }
    fn moved(&self, _: &NodeId, after: &str, limit: usize) -> Result<Moves> {
        let from: u64 = after.parse().unwrap_or(0);
        let to = (from + limit as u64).min(MESSAGES);
        let one = |n: u64| Moved {
            part: Part::Record {
                kind: "message".into(),
                id: format!("m{n}"),
            },
            owner: None,
            gone: false,
        };
        let mut all: Vec<Moved> = (from..to).map(one).collect();
        if from == MESSAGES {
            // One message was changed after all of them were read.
            all.push(one(77));
        }
        Ok(Moves {
            all,
            mark: to.to_string(),
            more: to < MESSAGES,
        })
    }
    fn scrape(&self, node: &NodeId, thing: Option<&Moved>) -> Result<Option<Scraped>> {
        let mut scraped = Scraped::default();
        let piece = match thing.map(|moved| &moved.part) {
            Some(Part::Record { id: message, .. }) => {
                let n = number(message);
                let from = PEOPLE[(mix(n, 9) % 4) as usize];
                let mut facts = Fields::new();
                facts.insert("from".into(), from.into());
                if n.is_multiple_of(5) {
                    facts.insert("has".into(), "file".into());
                }
                scraped.people = vec![id(from)];
                let changed = self.changes.lock().unwrap().len();
                let more = if n == 77 {
                    format!("changed {changed}")
                } else {
                    String::new()
                };
                Piece {
                    title: format!("{} {} {}", word(n, 1), rare(n, 2), word(n, 3)),
                    text: text(n, 40 + mix(n, 4) % 160) + &more,
                    when: Some(NOW - (n as Time) * HOUR / 10),
                    facts,
                    ..Piece::default()
                }
            }
            _ => {
                let n = number(node.as_str());
                Piece {
                    title: file_name(n),
                    text: text(n, 300),
                    ..Piece::default()
                }
            }
        };
        scraped.pieces = vec![piece];
        scraped.stamp = "1".into();
        Ok(Some(scraped))
    }
    fn names(&self, _: &NodeId, _: &str) -> Result<Option<nbk_search::Names>> {
        Ok(None)
    }
    fn still(&self, _: &NodeId, _: Option<&Moved>, _: &str) -> Result<bool> {
        Ok(true)
    }
    fn people(&self) -> Result<Vec<Person>> {
        let person = |user: &&str| Person {
            id: id(user),
            handle: (*user).into(),
            name: format!("{user} Reyes"),
            email: None,
            off: false,
        };
        Ok(PEOPLE.iter().map(person).collect())
    }
    fn openings(&self, _: Time, _: usize) -> Result<Vec<Opened>> {
        Ok(vec![])
    }
    fn opens(&self, _: &Viewer, _: &NodeId) -> Result<bool> {
        Ok(true)
    }
}

/// How long the processor has worked for this thread.
fn worked() -> Duration {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
}

fn load() -> String {
    let out = std::process::Command::new("uptime").output();
    let out = out
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    out.rsplit("averages:")
        .next()
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn ms(time: Duration) -> String {
    format!("{:.1}", time.as_secs_f64() * 1000.0)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (what, path) = (args[1].as_str(), Path::new(&args[2]));
    let tree = Tree::new();
    println!("load: {}", load());
    let (start, cpu) = (Instant::now(), worked());
    let index = Index::open(path).unwrap();
    println!(
        "opened in {} ms, {} ms of work",
        ms(start.elapsed()),
        ms(worked() - cpu)
    );
    match what {
        "build" => build(&index, &tree, path),
        "ask" => ask(&index, &tree),
        "change" => change(&index, &tree),
        "many" => many(&index, &tree),
        _ => panic!("build, ask, change or many"),
    }
    println!("load: {}", load());
}

fn build(index: &Index, tree: &Tree, path: &Path) {
    let (start, cpu) = (Instant::now(), worked());
    let mut named = false;
    let mut said = Instant::now();
    loop {
        let progress = index.work(tree).unwrap();
        if !progress.looking_around && !named {
            named = true;
            println!(
                "every name after {:?}, {:?} of work",
                start.elapsed(),
                worked() - cpu
            );
        }
        if said.elapsed() > Duration::from_secs(20) {
            said = Instant::now();
            println!("  {progress:?}");
        }
        if progress.waiting == 0 {
            break;
        }
    }
    println!(
        "everything after {:?}, {:?} of work",
        start.elapsed(),
        worked() - cpu
    );
    println!("{} MB", std::fs::metadata(path).unwrap().len() / 1_000_000);
}

fn viewer(user: &str) -> Viewer {
    Viewer {
        user: id(user),
        only: None,
        now: NOW,
    }
}

/// The middle and the slowest of a few runs: work, and time on the clock.
fn time(mut work: impl FnMut() -> usize) -> String {
    let mut all = Vec::new();
    let mut found = 0;
    for _ in 0..7 {
        let (start, cpu) = (Instant::now(), worked());
        found = work();
        all.push((worked() - cpu, start.elapsed()));
    }
    all.sort();
    let (middle, slowest) = (all[all.len() / 2], all[all.len() - 1]);
    format!(
        "{:>7} ({:>6} on the clock), slowest {:>7}, {found:>3} found",
        ms(middle.0),
        ms(middle.1),
        ms(slowest.0)
    )
}

const VIEWERS: [(&str, &str); 4] = [
    ("dana", "everything"),
    ("lee", "100 folders"),
    ("mia", "100 with 50 in each"),
    ("sam", "one file"),
];

fn ask(index: &Index, tree: &Tree) {
    let rare_word = rare(1234567, 2);
    let texts = [
        ("a word in 500,000 names", "report".to_owned()),
        ("a word in every message", "the".into()),
        ("two common words", "harbor budget".into()),
        ("a rare word", rare_word.clone()),
        ("three letters", "har".into()),
        ("five letters", "repor".into()),
        ("a phrase", "\"harbor plan\"".into()),
        ("a sender and a word", "from:dana invoice".into()),
        ("a mistyped word", "harbro".into()),
        (
            "one word too many",
            format!("{rare_word} xylophones report"),
        ),
        ("nothing at all", "qqqqqq".into()),
    ];
    for (user, reach) in VIEWERS {
        println!("\n{user}, who can open {reach}. Milliseconds of work:");
        for (name, text) in &texts {
            let ask = Ask {
                text: text.clone(),
                limit: 20,
                ..Ask::default()
            };
            let line = time(|| index.search(tree, &viewer(user), &ask).unwrap().items.len());
            println!("  {name:<26} {line}");
        }
        for text in ["r", "re", "rep", "report", &rare_word[..4]] {
            let ask = Suggest {
                text: text.into(),
                nodes: true,
                people: true,
                limit: 8,
                ..Suggest::default()
            };
            let line = time(|| index.suggest(tree, &viewer(user), &ask).unwrap().len());
            println!("  names for {text:<16} {line}");
        }
    }
}

/// What a change costs. This writes, so give it a copy.
fn change(index: &Index, tree: &Tree) {
    println!("\nMilliseconds of work for a change:");
    for (what, text) in [("finding them", "budget"), ("finding none", "report")] {
        let line = time(|| {
            tree.share("a7", "sam");
            let ask = Ask {
                text: text.into(),
                limit: 20,
                ..Ask::default()
            };
            index
                .search(tree, &viewer("sam"), &ask)
                .unwrap()
                .items
                .len()
        });
        println!("  sharing 10,000 files, and {what}   {line}");
    }
    tree.changed("inbox", Touched::Inside);
    while index.work(tree).unwrap().waiting > 0 {}
    let line = time(|| {
        tree.changed("inbox", Touched::Inside);
        index.work(tree).unwrap().read as usize % 10
    });
    println!("  one message is different                 {line}");
    let at: Ref = "node:f1234567".parse().unwrap();
    index.opened(&id("sam"), &at, NOW);
    while index.work(tree).unwrap().waiting > 0 {}
}

/// Several people at once.
fn many(index: &Index, tree: &Tree) {
    for people in [1, 4, 8] {
        let start = Instant::now();
        let work: Duration = std::thread::scope(|all| {
            let one = |nr: usize| {
                let user = ["dana", "lee"][nr % 2];
                let cpu = worked();
                for n in 0..60 {
                    let text = format!("{} {}", word(n, nr as u64), word(n, 50));
                    let ask = Ask {
                        text,
                        limit: 20,
                        ..Ask::default()
                    };
                    index.search(tree, &viewer(user), &ask).unwrap();
                }
                worked() - cpu
            };
            let all: Vec<_> = (0..people).map(|nr| all.spawn(move || one(nr))).collect();
            all.into_iter().map(|one| one.join().unwrap()).sum()
        });
        let searches = people as u32 * 60;
        println!(
            "{people} at once: {:.0} searches a second, {} ms of work each",
            f64::from(searches) / start.elapsed().as_secs_f64(),
            ms(work / searches)
        );
    }
}
