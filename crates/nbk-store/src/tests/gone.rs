//! The disk is taken away while the store is open, for real: a small disk that is
//! one file, detached by force. Every file that was open on it is of no use from
//! then on.
//!
//! Only a Mac can make a small disk without asking for a password.

use super::kinds::*;
use super::power::{SmallDisk, hdiutil, place_for_disks};
use crate::types::*;
use crate::{Error, Storage, Store};
use nbk_driver::{Change, Query, json};
use std::io::Read;
use std::time::{Duration, Instant};

/// So many that they are not all in memory.
const FILES: usize = 1500;

/// Everything there is to read, or the first thing that went wrong.
fn read_all(store: &Store) -> crate::Result<Vec<String>> {
    let mut out = vec![format!("{:?}", store.entry("top")?)];
    for entry in store.children("top", None, 9999)? {
        out.push(format!("{entry:?} {:?}", store.versions(&entry.id)?));
        if let Some(blob) = store.contents(&entry.id)?.it {
            let mut text = Vec::new();
            let mut from = store.read_blob(&blob.id)?;
            from.read_to_end(&mut text).map_err(|e| Error::Disk {
                file: blob.id,
                why: e.to_string(),
            })?;
            out.push(format!("{text:?}"));
        }
    }
    out.push(format!(
        "{:?}",
        store.records("list", &Query::of("thing", 9999))?
    ));
    out.push(format!("{:?}", store.changes(0, 9999)?));
    Ok(out)
}

/// Puts a thing in the list.
fn put(id: &str) -> Save {
    let one = Change::Put(thing(id, json!({ "title": id })));
    save(
        "list",
        things(),
        by(5, ""),
        Base::Touched(i64::MAX),
        vec![one],
    )
}

/// An error that says something about the organization would be a lie: that there is
/// no such thing, or that somebody may not.
#[track_caller]
fn is_about_the_disk<T: std::fmt::Debug>(answer: crate::Result<T>) {
    match answer {
        Err(Error::Disk { .. } | Error::Missing { .. } | Error::Damaged { .. }) => {}
        other => panic!("the disk is gone, and the answer is {other:?}"),
    }
}

#[test]
fn nothing_is_confirmed_and_nothing_is_wrong_while_the_disk_is_gone() {
    let home = place_for_disks();
    let image = home.path().join("disk.dmg");
    let on = image.to_str().unwrap();
    hdiutil(&[
        "create", "-size", "300m", "-fs", "APFS", "-volname", "small", on,
    ]);
    let at = home.path().join("disk");
    let disk = SmallDisk::mount(&image, at.clone());
    let folder = at.join("store");
    let store = Store::open(&folder).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    let files = (0..FILES).map(|n| create(&format!("n{n}"), Some("top"), page(), by(2, "")));
    store.create_all(files.collect()).unwrap();
    store
        .create(create("list", Some("top"), things(), by(3, "")))
        .unwrap();
    for n in 0..20 {
        let held = store.put_blob("text", &mut format!("text {n}").as_bytes());
        let (held, node) = (held.unwrap(), format!("n{n}"));
        let base = Base::Whole(store.entry(&node).unwrap().rev);
        let text = vec![Change::Contents(held.blob().clone())];
        let mut write = save(&node, page(), by(4, ""), base, text);
        write.blobs = vec![held];
        store.save(write).unwrap();
        store.save(put(&format!("t{n}"))).unwrap();
    }
    assert_eq!(store.disk(), DiskIs::There);
    let before = read_all(&store).unwrap();

    hdiutil(&["detach", "-force", at.to_str().unwrap()]);
    let began = Instant::now();
    for n in 0..50 {
        let new = create(&format!("late{n}"), Some("top"), page(), by(9, ""));
        is_about_the_disk(store.create(new));
        let new = create(&format!("later{n}"), Some("top"), things(), by(9, ""));
        is_about_the_disk(store.create(new));
        is_about_the_disk(store.save(put(&format!("late{n}"))));
        is_about_the_disk(store.put_blob("text", &mut &b"late"[..]));
        // What it still has in memory is right. Anything else is an error, and never
        // that there is less than there was.
        match read_all(&store) {
            Ok(now) => assert!(now == before, "it reads something else"),
            now => is_about_the_disk(now),
        }
        is_about_the_disk(store.clean_up());
        assert!(matches!(store.disk(), DiskIs::Gone { .. }));
    }
    assert!(
        began.elapsed() < Duration::from_secs(60),
        "it waits for something"
    );

    // Back at the same place. What was open does not work any more.
    std::fs::remove_dir(&at).ok();
    let again = SmallDisk::mount(&image, at);
    assert_eq!(store.disk(), DiskIs::Back);
    is_about_the_disk(store.put_blob("text", &mut &b"late"[..]).and_then(|_| {
        let new = create("late", Some("top"), page(), by(9, ""));
        store.create(new)
    }));
    drop(store);
    let store = Store::open(&folder).unwrap();
    assert_eq!(store.disk(), DiskIs::There);
    let now = read_all(&store).unwrap();
    assert!(now == before, "something else is there now");
    store
        .create(create("new", Some("top"), page(), by(10, "")))
        .unwrap();
    drop(store);
    drop((again, disk));
}
