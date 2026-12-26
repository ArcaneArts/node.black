//! How long it takes. Only when somebody asks for it, and only a release build says
//! something:
//!
//! ```sh
//! cargo test -p nbk-offsite --release --test offsite -- --ignored --nocapture large
//! ```

use crate::org::*;
use crate::sea::*;
use nbk_safe::{Backup, Folder, NoFolders, restore};
use std::time::{Duration, Instant};

const MB: usize = 1 << 20;

fn timed<T>(what: &str, bytes: impl Fn(&T) -> u64, does: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let done = does();
    let (took, bytes) = (began.elapsed().as_secs_f64(), bytes(&done) as f64 / 1e6);
    println!(
        "{what:<44} {took:>7.2} s {bytes:>9.1} MB {:>7.0} MB/s",
        bytes / took
    );
    done
}

/// Bytes that do not get smaller, made quickly.
fn fast(seed: u64, long: usize) -> Vec<u8> {
    // Never zero, and never the same for two seeds, or the second file costs nothing.
    let mut state = seed * 2 + 1;
    let mut out = Vec::with_capacity(long + 8);
    while out.len() < long {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.extend_from_slice(&state.to_le_bytes());
    }
    out.truncate(long);
    out
}

/// 2 GB, as an organization of a few people has them: films, photos, notes, and the
/// code of a project.
fn fill(sea: &Sea) {
    for n in 0..8 {
        put(
            &sea.store,
            "inbox",
            &format!("film{n}"),
            &fast(n + 1, 100 * MB),
        );
    }
    for n in 0..350 {
        put(
            &sea.store,
            "calendar",
            &format!("photo{n}"),
            &fast(1000 + n, 2 * MB),
        );
    }
    for n in 0..2000 {
        put(
            &sea.store,
            "calendar",
            &format!("note{n}"),
            &fast(5000 + n, 8000),
        );
    }
    let code = sea.home.path().join("org/folders/code/objects");
    for n in 0..5 {
        std::fs::write(code.join(format!("pack{n}")), fast(9000 + n, 90 * MB)).unwrap();
    }
}

#[test]
#[ignore = "takes a minute, and is only worth it in a release build"]
fn large_first_backup_and_the_one_after_it() {
    let mut sea = Sea::s3();
    fill(&sea);
    let written = |made: &nbk_safe::Made| made.written;
    let copies = sea.home.path().join("copies");
    let folder = || Box::new(Folder::new(&copies));
    folder().make().unwrap();
    let remember = sea.home.path().join("beside");
    let mut here = Backup::begin(folder(), &sea.key, &remember).unwrap();
    timed("a folder, the first one", written, || {
        here.make(&sea.store, &NoFolders, NOW, &GO).unwrap()
    });
    drop(here);
    std::fs::remove_dir_all(&copies).unwrap();

    let mut backup = sea.open();
    timed("a bucket, the first one", written, || {
        backup.make(&sea.store, &NoFolders, NOW, &GO).unwrap()
    });
    let asked = |sea: &Sea| std::mem::take(&mut sea.bucket().now().asked).len();
    println!("  {} questions", asked(&sea));
    timed("the one after it, nothing changed", written, || {
        backup
            .make(&sea.store, &NoFolders, NOW + HOUR, &GO)
            .unwrap()
    });
    println!("  {} questions", asked(&sea));
    put(&sea.store, "calendar", "new", &fast(77, 3 * MB));
    for n in 0..50 {
        put(
            &sea.store,
            "calendar",
            &format!("note{n}"),
            &fast(8000 + n, 8000),
        );
    }
    timed("and one after an hour of work", written, || {
        backup
            .make(&sea.store, &NoFolders, NOW + 2 * HOUR, &GO)
            .unwrap()
    });
    println!("  {} questions", asked(&sea));

    // Each question takes a twentieth of a second, as over the internet.
    sea.bucket().now().delay = Duration::from_millis(50);
    let mut there = timed(
        "opened on another computer, 50 ms away",
        |_| 0,
        || sea.open_elsewhere(),
    );
    println!("  {} questions", asked(&sea));
    let into = sea.home.path().join("back");
    let came = timed(
        "restored from there",
        |came: &nbk_safe::Restored| came.bytes,
        || restore(&there, &sea.key, None, &into, NOW).unwrap(),
    );
    println!("  {} questions", asked(&sea));
    assert_eq!(came.troubles, Vec::<String>::new());
    let checked = timed(
        "every byte checked",
        |it: &nbk_safe::Checked| it.bytes,
        || there.check(true, &GO).unwrap(),
    );
    assert_eq!(checked.whole, checked.states);
    let back = nbk_store::Store::open(&into).unwrap();
    same(&everything(&back), &everything(&sea.store));
}
