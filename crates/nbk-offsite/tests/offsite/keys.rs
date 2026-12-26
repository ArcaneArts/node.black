//! Who gets in, and that nobody hears the password.

use crate::org::*;
use crate::sea::*;
use nbk_mount::stand_in::PASSWORD;
use nbk_safe::{Error, Keeper, NoFolders, Way};
use nbk_store::Secret;
use std::cell::Cell;

fn keeper(sea: &Sea) -> Keeper {
    Keeper::new(&sea.home.path().join("org")).with(sea.doors())
}

#[test]
fn the_password_is_kept_sealed_and_never_said() {
    for mut sea in Sea::both() {
        let keeper = keeper(&sea);
        // Nothing is kept of one that is wrong.
        let mut wrong = sea.way.clone();
        let typed = Secret::new("not the right one");
        wrong.secrets.insert("password".into(), typed);
        let e = keeper.add_away(wrong, 60).unwrap_err();
        assert!(
            matches!(&e, Error::Input { field, .. } if field == "password"),
            "{e}"
        );
        assert!(!format!("{e} {e:?}").contains("not the right one"));
        assert_eq!(keeper.wishes().unwrap().places, []);

        let path = keeper.add_away(sea.way.clone(), 60).unwrap();
        let mut all = format!("{:?} {:?}", keeper.wishes(), sea.way);
        for one in std::fs::read_dir(sea.remember()).unwrap() {
            let bytes = std::fs::read(one.unwrap().path()).unwrap_or_default();
            all += &String::from_utf8_lossy(&bytes);
        }
        assert!(
            all.contains("127.0.0.1") && !all.contains(PASSWORD),
            "{all}"
        );
        assert!(!path.display().to_string().contains(PASSWORD));

        // The same place again without a password keeps the one it had, also a moment
        // after it was removed.
        let again = Way {
            settings: sea.way.settings.clone(),
            ..Way::default()
        };
        assert_eq!(keeper.add_away(again.clone(), 30).unwrap(), path);
        let places = keeper.wishes().unwrap().places;
        assert_eq!((places.len(), places[0].every), (1, 30));
        assert!(keeper.forget(&path).unwrap());
        let other = sea.home.path().join("copies");
        keeper.add(&other, 60).unwrap();
        assert!(keeper.forget(&other).unwrap());
        assert_eq!(keeper.wishes().unwrap().places, []);
        assert_eq!(keeper.add_away(again.clone(), 60).unwrap(), path);
        // Another program that starts later has forgotten it.
        keeper.forget(&path).unwrap();
        assert!(self::keeper(&sea).add_away(again, 60).is_err());
        sea.end();
    }
}

#[test]
fn another_server_in_its_place_gets_no_password() {
    let mut sea = Sea::sftp();
    let keeper = keeper(&sea);
    let path = keeper.add_away(sea.way.clone(), 60).unwrap();
    keeper.run(&sea.store, &NoFolders, &|| NOW, &GO).unwrap();
    // A new key, as if it was another computer with the same address.
    sea.end();
    sea.start();
    let Shelf::Disk(disk) = &sea.shelf else {
        unreachable!()
    };
    let before = disk.now().entered;
    keeper
        .run(&sea.store, &NoFolders, &|| NOW + HOUR, &GO)
        .unwrap();
    let status = keeper.status().unwrap().remove(&path).unwrap();
    let (_, why) = status.failing.unwrap();
    assert!(why.contains("another key than before"), "{why}");
    assert_eq!(disk.now().entered, before);
    // Somebody looked, and it is the right one.
    let mut way = sea.way.clone();
    way.settings.insert("server_key".into(), String::new());
    keeper.add_away(way, 60).unwrap();
    keeper
        .run(&sea.store, &NoFolders, &|| NOW + 2 * HOUR, &GO)
        .unwrap();
    assert_eq!(keeper.status().unwrap()[&path].failing, None);
}

/// A stolen key that cannot remove anything cannot destroy the backup either.
#[test]
fn a_key_that_may_not_remove_keeps_everything() {
    let sea = Sea::s3();
    sea.bucket().now().keeps_all = true;
    let keeper = keeper(&sea);
    let path = keeper.add_away(sea.way.clone(), 60).unwrap();
    let time = Cell::new(NOW);
    let mut news = Vec::new();
    for n in 0..40_i64 {
        time.set(NOW + n * 12 * HOUR);
        put(&sea.store, "inbox", "same", n.to_string().as_bytes());
        news.extend(
            keeper
                .run(&sea.store, &NoFolders, &|| time.get(), &GO)
                .unwrap(),
        );
    }
    assert_eq!(
        news,
        [],
        "that was somebody's choice, and is nothing to worry about"
    );
    let status = keeper.status().unwrap().remove(&path).unwrap();
    assert!(status.keeps_all && status.failing.is_none(), "{status:?}");
    assert_eq!(status.states, 40);
    assert_eq!(status.troubles, Vec::<String>::new());
}

#[test]
fn a_bucket_of_somebody_else_is_left_alone() {
    let (one, mut other) = (Sea::s3(), Sea::s3());
    keeper(&one).add_away(one.way.clone(), 60).unwrap();
    other.way = one.way.clone();
    let taken = keeper(&other).add_away(other.way.clone(), 60);
    assert_eq!(taken, Err(Error::WrongKey));
    let mut nowhere = one.way.clone();
    nowhere.settings.insert("folder".into(), "nothing".into());
    let e = keeper(&one).add_away(nowhere, 60).unwrap_err();
    assert!(e.to_string().contains("no bucket with this name"), "{e}");
}
