//! Files and folders in great numbers, and people who can open some of them.

use super::{Hand, Yard, each, mix, prose, rare, word};
use crate::Result;
use crate::make::art::Scene;
use crate::script::Stage;
use nbk_driver::json;
use std::sync::{Arc, Mutex, PoisonError};

/// Folders at the top, one for each part of a large company.
const AREAS: usize = 20;
const DEEPEST: usize = 9;
/// How many different texts there are. Two million blobs of their own would
/// say nothing more about the tree, and nobody could carry them around.
const TEXTS: usize = 20_000;
const PICTURES: usize = 24;
/// Over how long all of it was made.
const YEARS: i64 = 2 * 365 * 86_400_000;
/// What Vera was given, one by one.
const SMALL_SHARES: usize = 500;

/// Some of what is in the spread tree, for whoever gives access to it.
#[derive(Default)]
pub(super) struct Spread {
    /// The folders at the top.
    areas: Vec<String>,
    /// Every folder below them.
    folders: Vec<String>,
    /// A few hundred files from all over.
    files: Vec<String>,
}

/// One folder that is going to be made.
#[derive(Debug, Clone)]
struct Shelf {
    above: Option<usize>,
    depth: usize,
    files: usize,
}

/// Which folders there are, and how many files are in each, until there are this
/// many nodes. Half of them hold three files or fewer, and a few hold thousands.
fn plan(count: usize) -> Vec<Shelf> {
    let mut out: Vec<Shelf> = Vec::new();
    let mut left = count;
    while left > 0 {
        let n = out.len();
        let above = match n {
            0..AREAS => None,
            _ if mix(n, 1).is_multiple_of(12) => Some(mix(n, 2) % AREAS),
            // Most go near something that was made a moment ago.
            _ => {
                let near = n - 1 - mix(n, 2) % 8;
                match out[near].depth < DEEPEST {
                    true => Some(near),
                    false => out[near].above,
                }
            }
        };
        let part = (mix(n, 3) % 10_000 + 1) as f64 / 10_000.0;
        let files = (2.0 / part.powf(0.9)) as usize - 1;
        let files = files.min(left - 1);
        out.push(Shelf {
            above,
            depth: above.map_or(0, |above| out[above].depth + 1),
            files,
        });
        left -= files + 1;
    }
    out
}

/// Contents that many files share. Everybody who makes files has to have them.
struct Pool {
    hand: Hand,
    texts: Vec<String>,
    pictures: Vec<String>,
}

async fn pools(yard: &Yard, count: usize) -> Result<Arc<Vec<Pool>>> {
    let texts = (count / 20).clamp(1, TEXTS);
    let paint = |n: usize| {
        let scene = Scene {
            seed: n as u32,
            sky: n % 6,
            sun: (0.3, 0.4),
            fog: 0.2,
            boats: &[],
            jetty: n.is_multiple_of(2),
        };
        scene.paint(48).jpeg()
    };
    let pictures = 0..(count / 50).clamp(1, PICTURES);
    let painted: Vec<_> = pictures.map(paint).collect();
    let mut out = Vec::new();
    for hand in yard.hands() {
        let uploaded = Arc::new(Mutex::new(vec![String::new(); texts]));
        let (from, to) = (hand.clone(), uploaded.clone());
        each(texts, move |n| {
            let (hand, to) = (from.clone(), to.clone());
            async move {
                // Most are a few lines, and some are pages.
                let words = if n.is_multiple_of(20) {
                    400
                } else {
                    20 + n % 40
                };
                let id = hand.upload(prose(n, 100, words).into_bytes()).await?;
                to.lock().unwrap_or_else(PoisonError::into_inner)[n] = id;
                Ok(())
            }
        })
        .await?;
        let mut pictures = Vec::new();
        for picture in &painted {
            pictures.push(hand.upload(picture.clone()).await?);
        }
        let texts = std::mem::take(&mut *uploaded.lock().unwrap_or_else(PoisonError::into_inner));
        out.push(Pool {
            hand: hand.clone(),
            texts,
            pictures,
        });
    }
    Ok(Arc::new(out))
}

/// Makes the file with this number.
async fn file(pools: &[Pool], folder: &str, n: usize) -> nbk_core::Result<String> {
    let pool = &pools[mix(n, 4) % pools.len()];
    let text = || &pool.texts[mix(n, 5) % pool.texts.len()];
    let (name, blob) = match n % 10 {
        0 => (
            format!("IMG_{n:07}.jpg"),
            &pool.pictures[n / 10 % pool.pictures.len()],
        ),
        1..4 => (format!("{} {} {n}.md", word(n, 6), rare(n, 7)), text()),
        4..7 => (format!("{} {} {n}.txt", rare(n, 7), word(n, 6)), text()),
        7 => (format!("{n} {}.csv", word(n, 6)), text()),
        8 => (format!("{}-{}-{n}.md", word(n, 6), word(n, 8)), text()),
        _ => (format!("{}_{n}.log", rare(n, 7)), text()),
    };
    let new = json!({ "in": folder, "name": name, "blob": blob });
    let made = pool.hand.run("create", new).await?;
    Ok(made["entry"]["ref"].as_str().unwrap_or_default().to_owned())
}

pub(super) async fn files(yard: &Yard, count: usize) -> Result<String> {
    let folder = yard.dana.make(&yard.top, "one folder", "folder").await?;
    let pools = pools(yard, count).await?;
    let (at, clock, start) = (folder.clone(), yard.clock.clone(), yard.start);
    each(count, move |n| {
        let (at, pools) = (at.clone(), pools.clone());
        clock.set(start - YEARS + YEARS / count as i64 * n as i64);
        async move { file(&pools, &at, n).await.map(drop) }
    })
    .await?;
    Ok(folder)
}

pub(super) async fn nodes(yard: &Yard, count: usize) -> Result<Spread> {
    let shelves = plan(count);
    let largest = shelves.iter().map(|s| s.files).max().unwrap_or_default();
    println!(
        "{} folders, and {largest} files in the largest",
        shelves.len()
    );
    yard.clock.set(yard.start - YEARS);
    let top = yard.dana.make(&yard.top, "many folders", "folder").await?;
    let made = Arc::new(Mutex::new(vec![String::new(); shelves.len()]));
    let shelves = Arc::new(shelves);
    // From the top down, because a folder has to be there first.
    for depth in 0..=DEEPEST {
        let level = (0..shelves.len()).filter(|n| shelves[*n].depth == depth);
        let level: Arc<Vec<usize>> = Arc::new(level.collect());
        let (dana, top) = (yard.dana.clone(), top.clone());
        let (made, shelves) = (made.clone(), shelves.clone());
        each(level.len(), move |at| {
            let n = level[at];
            let above = shelves[n].above.map(|above| {
                let made = made.lock().unwrap_or_else(PoisonError::into_inner);
                made[above].clone()
            });
            let above = above.unwrap_or_else(|| top.clone());
            let (dana, made) = (dana.clone(), made.clone());
            async move {
                let name = format!("{} {} {n}", word(n, 9), rare(n, 10));
                let id = dana.make(&above, &name, "folder").await?;
                made.lock().unwrap_or_else(PoisonError::into_inner)[n] = id;
                Ok(())
            }
        })
        .await?;
    }
    let made = std::mem::take(&mut *made.lock().unwrap_or_else(PoisonError::into_inner));

    // Which folder each file goes in.
    let goes = shelves.iter().enumerate();
    let goes = goes.flat_map(|(n, shelf)| std::iter::repeat_n(n as u32, shelf.files));
    let goes: Arc<Vec<u32>> = Arc::new(goes.collect());
    let total = goes.len();
    let few = (total / SMALL_SHARES).max(1);
    let some = Arc::new(Mutex::new(Vec::new()));
    let pools = pools(yard, total).await?;
    let folders = Arc::new(made);
    let (clock, start) = (yard.clock.clone(), yard.start);
    let (into, kept) = (folders.clone(), some.clone());
    each(total, move |n| {
        clock.set(start - YEARS + YEARS / total as i64 * n as i64);
        let (goes, pools) = (goes.clone(), pools.clone());
        let (into, kept) = (into.clone(), kept.clone());
        async move {
            let made = file(&pools, &into[goes[n] as usize], n).await?;
            if n.is_multiple_of(few) {
                kept.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(made);
            }
            Ok(())
        }
    })
    .await?;
    let areas = AREAS.min(folders.len());
    let files = std::mem::take(&mut *some.lock().unwrap_or_else(PoisonError::into_inner));
    Ok(Spread {
        areas: folders[..areas].to_vec(),
        folders: folders[areas..].to_vec(),
        files,
    })
}

/// More of them than anybody at Tidewater knows.
const NAMES: [&str; 50] = [
    "Abel", "Bo", "Cleo", "Dev", "Edda", "Finn", "Gail", "Hugo", "Ivy", "Jens", "Kai", "Lotte",
    "Milo", "Nell", "Otto", "Pia", "Quin", "Rosa", "Sven", "Tess", "Uma", "Vito", "Wanda", "Xenia",
    "Yara", "Zeno", "Arlo", "Britt", "Cato", "Dora", "Emil", "Freya", "Gus", "Hedda", "Igor",
    "Juno", "Knut", "Lena", "Max", "Nora", "Olaf", "Petra", "Rolf", "Silja", "Timo", "Ulla",
    "Viggo", "Wim", "Ylva", "Zora",
];

/// Colleagues with a part of the tree each, and Vera with hundreds of small
/// things and the large ones one by one. She is the hard case for whatever has to
/// find out who can open what.
pub(super) async fn people(
    stage: &mut Stage,
    yard: &Yard,
    spread: &Spread,
    whole: &[(&str, String)],
    count: usize,
) -> Result<()> {
    let dana = &yard.dana;
    let of = |what: &str| whole.iter().find(|(name, _)| *name == what);
    for (n, name) in NAMES.iter().take(count).enumerate() {
        stage.welcome("dana", name).await?;
        let who = name.to_lowercase();
        if !spread.areas.is_empty() {
            let area = |by: usize| &spread.areas[(n + by) % spread.areas.len()];
            dana.share(area(0), &who, "write", false).await?;
            dana.share(area(7), &who, "read", false).await?;
        }
        for (_, at) in ["messages", "rows"].into_iter().filter_map(of) {
            dana.share(at, &who, "write", false).await?;
        }
    }
    stage.welcome("dana", "Vera").await?;
    for (what, at) in whole {
        // Only the folder itself, which makes the server find out whether there
        // are others in it.
        let level = if *what == "commits" { "read" } else { "write" };
        dana.share(at, "vera", level, *what == "files").await?;
    }
    for (n, file) in spread.files.iter().take(SMALL_SHARES * 2 / 5).enumerate() {
        let level = if n.is_multiple_of(3) { "write" } else { "read" };
        dana.share(file, "vera", level, false).await?;
    }
    let every = (spread.folders.len() / (SMALL_SHARES * 3 / 5)).max(1);
    let folders = spread.folders.iter().step_by(every);
    for (n, folder) in folders.take(SMALL_SHARES * 3 / 5).enumerate() {
        dana.share(folder, "vera", "read", n.is_multiple_of(3))
            .await?;
    }
    // Something new for Dana in many places.
    let text = format!("[@Dana](node:{}) is this still right?", dana.who.user);
    for file in spread.files.iter().take(300) {
        let comment = json!({ "ref": file, "text": text });
        yard.sam.run("comment", comment).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_is_spread_like_a_real_one() {
        let shelves = plan(200_000);
        let files: usize = shelves.iter().map(|s| s.files).sum();
        assert_eq!(files + shelves.len(), 200_000);
        let mut sizes: Vec<_> = shelves.iter().map(|s| s.files).collect();
        sizes.sort_unstable();
        assert!(sizes[sizes.len() / 2] <= 4, "{}", sizes[sizes.len() / 2]);
        assert!(sizes[sizes.len() - 1] > 1_000);
        let deep = shelves.iter().filter(|s| s.depth >= 4).count();
        assert!(deep > shelves.len() / 10, "{deep} of {}", shelves.len());
        assert!(shelves.iter().all(|s| s.depth <= DEEPEST));
        for (n, shelf) in shelves.iter().enumerate() {
            assert!(shelf.above.is_none_or(|above| above < n));
        }
    }
}
