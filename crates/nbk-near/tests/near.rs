//! Who hears of whom, and who may have what, at every moment.

use nbk_core::op::{self, Answer, Ask, Op};
use nbk_core::*;
use nbk_driver::Blob;
use nbk_near::{CHOICE, Nears, PIECE};
use nbk_tree::{Kinds, Setup, Tree};
use serde_json::{Value, json};
use std::io::{Cursor, Read as _};
use std::sync::Arc;
use std::time::Duration;

/// A key, as text. Nobody here looks whether it is one.
fn key(of: char) -> String {
    of.to_string().repeat(64)
}

/// The server, with Dana, who is Admin of everything.
struct Stage {
    tree: Tree,
    nears: Nears,
    dana: Caller,
    _folder: tempfile::TempDir,
}

impl Stage {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let tree = Tree::open(Setup {
            storage: Arc::new(nbk_store::Store::open(folder.path()).unwrap()),
            drivers: vec![
                Arc::new(nbk_files::Files::default()),
                Arc::new(nbk_users::Users),
            ],
            kinds: Kinds {
                top: "folder".into(),
                users: "folder".into(),
                user: "user".into(),
                file: "file".into(),
            },
            clock: Arc::new(|| {
                let since = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap();
                since.as_millis() as i64
            }),
            patience: Duration::from_secs(30),
            trouble: Arc::new(|text| eprintln!("the tree says: {text}")),
        })
        .unwrap();
        let code = tree.found("Tidewater", "Dana").await.unwrap().code;
        let user = tree
            .accept(&code, WayIn::with_codes(vec!["kept".into()]))
            .await
            .unwrap();
        let dana = Caller {
            // They did that a moment ago.
            proved: Some(Duration::ZERO),
            ..device(&tree, &user.id, Limits::NONE).await
        };
        let nears = Nears::new(Arc::new(tree.clone()), tree.clone()).unwrap();
        Self {
            tree,
            nears,
            dana,
            _folder: folder,
        }
    }

    async fn run(&self, who: &Caller, id: &str, input: Value) -> Result<Answer> {
        let op = Op::parse(id, input).unwrap();
        self.nears.run(who, op.into()).await
    }

    async fn ok(&self, who: &Caller, id: &str, input: Value) -> Value {
        let done = self.run(who, id, input).await;
        serde_json::to_value(done.unwrap_or_else(|e| panic!("{id}: {e}"))).unwrap()
    }

    async fn ask<A: Ask + Send>(&self, who: &Caller, ask: A) -> Result<A::Answer> {
        nbk_core::ask(&self.nears, who, ask).await
    }

    /// Somebody new, with a device of theirs.
    async fn person(&self, name: &str) -> Caller {
        let user = self
            .ok(&self.dana, "add_avatar", json!({ "name": name }))
            .await;
        let code = self
            .ok(&self.dana, "invite", json!({ "user": user["id"] }))
            .await;
        let code = code["code"].as_str().unwrap().to_owned();
        let user = self
            .tree
            .accept(&code, WayIn::with_codes(vec![name.to_owned()]))
            .await
            .unwrap();
        device(&self.tree, &user.id, Limits::NONE).await
    }

    async fn meet(&self, who: &Caller, of: char, at: &str, port: u16) -> Met {
        let ask = op::Meet {
            key: key(of),
            at: vec![at.into()],
            port: Some(port),
        };
        self.ask(who, ask).await.unwrap()
    }

    /// A film in a folder, which somebody put there.
    async fn film(&self, who: &Caller, folder: &str, long: usize) -> (NodeId, Blob) {
        let film: Vec<u8> = (0..long).map(|i| (i * 31 % 251) as u8).collect();
        let create = Op::parse("create", json!({ "in": folder, "name": "film.mp4" })).unwrap();
        let bytes = Box::new(Cursor::new(film));
        let made = self.nears.send(who, create.into(), bytes).await.unwrap();
        let Answer::Create(made) = made else {
            panic!("{made:?}")
        };
        let blob = Blob {
            id: made.entry.hash.unwrap(),
            bytes: made.entry.bytes.unwrap(),
        };
        (made.entry.r#ref.node, blob)
    }

    async fn near(&self, who: &Caller, node: &NodeId, hash: &str) -> Result<Nearby> {
        let ask = op::Near {
            r#ref: node.clone().into(),
            hash: hash.into(),
        };
        self.ask(who, ask).await
    }

    /// What a device may give to whoever comes with this key and permit.
    async fn may(&self, giver: &Caller, permit: &str, of: char) -> Option<Blob> {
        let shown = Shown {
            permit: permit.into(),
            key: key(of),
        };
        let ask = op::MayGive {
            permits: vec![shown],
        };
        self.ask(giver, ask).await.unwrap().permits.remove(0)
    }

    async fn share(&self, node: &str, user: &Caller, level: &str) {
        let ask = json!({ "ref": node, "user": user.user, "level": level });
        self.ok(&self.dana, "share", ask).await;
    }

    async fn unshare(&self, node: &str, user: &Caller) {
        let ask = json!({ "ref": node, "user": user.user });
        self.ok(&self.dana, "unshare", ask).await;
    }
}

async fn device(tree: &Tree, user: &NodeId, limits: Limits) -> Caller {
    let new = Admit {
        name: "a computer".into(),
        kind: ConnectionKind::Device,
        limits,
        until: None,
    };
    let (_, key) = tree.admit(user, new).await.unwrap();
    tree.enter(&key, None).await.unwrap()
}

const HOME: &str = "192.168.1.20/24";
const NEXT: &str = "192.168.1.21/24";

/// A film of Dana's in a folder that Sam can read, and both are in the same room.
async fn two() -> (Stage, Caller, NodeId, Blob) {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage
        .ok(
            &stage.dana,
            "create",
            json!({ "in": "/", "name": "Work", "kind": "folder" }),
        )
        .await;
    stage.share("/Work", &sam, "read").await;
    let (film, blob) = stage.film(&stage.dana, "/Work", 300_000).await;
    stage.meet(&stage.dana, 'd', HOME, 1000).await;
    stage.meet(&sam, 'a', NEXT, 2000).await;
    (stage, sam, film, blob)
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_is_in_the_same_network_hears_of_each_other() {
    let (stage, sam, film, blob) = two().await;
    let found = stage.near(&sam, &film, &blob.id).await.unwrap();
    assert_eq!(found.piece, PIECE);
    let [giver] = &found.from[..] else {
        panic!("{found:?}")
    };
    // Dana's computer wrote it, so it is sure to have it.
    assert_eq!((&*giver.key, giver.whole), (&*key('d'), false));
    assert_eq!(giver.at, ["192.168.1.20:1000"]);
    // It is good for this giver and this key, and as often as somebody asks.
    for _ in 0..3 {
        let yes = stage.may(&stage.dana, &giver.permit, 'a').await;
        assert_eq!(yes, Some(blob.clone()));
    }
    assert_eq!(stage.may(&stage.dana, &giver.permit, 'x').await, None);
    assert_eq!(stage.may(&sam, &giver.permit, 'a').await, None);
    assert_eq!(stage.may(&stage.dana, "nonsense", 'a').await, None);
    // Sam looked at it, whichever way it came.
    let opened = stage
        .ok(&stage.dana, "opened", json!({ "ref": Ref::from(film) }))
        .await;
    let who = opened["items"].as_array().unwrap().iter();
    let mut who = who.map(|one| &one["who"]["user"]["id"]);
    assert!(who.any(|id| *id == json!(sam.user)), "{opened}");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_networks_are_not_one() {
    let (stage, sam, film, blob) = two().await;
    let met = stage.meet(&sam, 'a', "192.168.2.21/24", 2000).await;
    assert!(met.on && !met.near);
    let found = stage.near(&sam, &film, &blob.id).await.unwrap();
    assert_eq!(found.from, []);
    // Nobody can send others to an address on the internet, or claim to be everywhere.
    for wrong in [
        "8.8.8.8/24",
        "0.0.0.0/0",
        "192.168.1.21/0",
        "example.org/24",
    ] {
        let met = stage.meet(&sam, 'a', wrong, 2000).await;
        assert!(!met.near, "{wrong}");
        assert_eq!(stage.near(&sam, &film, &blob.id).await.unwrap().from, []);
    }
}

/// Somebody in the same room who may not read it: not told of it, not asked for it, and
/// not given it.
#[tokio::test(flavor = "multi_thread")]
async fn a_guest_in_the_same_room_learns_nothing() {
    let (stage, sam, film, blob) = two().await;
    let guest = stage.person("Lee").await;
    stage.meet(&guest, 'e', "192.168.1.22/24", 3000).await;
    // They know the hash and the ID, and nothing comes of it.
    let no = stage.near(&guest, &film, &blob.id).await.unwrap_err();
    let other = "nothing-like-it".parse().unwrap();
    let nothing = stage.near(&guest, &other, &blob.id).await.unwrap_err();
    assert!(
        matches!(no, Error::NoAccess { .. } | Error::NotFound { .. }),
        "{no}"
    );
    assert!(matches!(nothing, Error::NotFound { .. }), "{nothing}");
    let ask = op::PieceHashes {
        r#ref: film.clone().into(),
        hash: blob.id.clone(),
        after: 0,
    };
    assert!(stage.ask(&guest, ask).await.is_err());
    // Nor does Sam's computer hear that Lee's is there, or it would ask them.
    let found = stage.near(&sam, &film, &blob.id).await.unwrap();
    let keys: Vec<_> = found.from.iter().map(|one| one.key.clone()).collect();
    assert_eq!(keys, [key('d')]);
    // With a permit that was meant for Sam they get nothing either.
    let permit = &found.from[0].permit;
    assert_eq!(stage.may(&stage.dana, permit, 'e').await, None);
    assert_eq!(stage.may(&guest, permit, 'a').await, None);
}

/// Every way to lose it counts from the next question on, in the middle of a copy.
#[tokio::test(flavor = "multi_thread")]
async fn a_permit_is_worth_nothing_once_access_is_gone() {
    // What happens, and who does it.
    let ways = [
        "unshare", "trash", "write", "move", "off", "cut", "all off", "giver",
    ];
    for way in ways {
        let (stage, sam, film, blob) = two().await;
        let found = stage.near(&sam, &film, &blob.id).await.unwrap();
        let permit = found.from[0].permit.clone();
        let yes = stage.may(&stage.dana, &permit, 'a').await;
        assert_eq!(yes, Some(blob.clone()), "{way}");
        let (dana, at) = (&stage.dana, Ref::from(film.clone()));
        match way {
            "unshare" => stage.unshare("/Work", &sam).await,
            "trash" => drop(stage.ok(dana, "trash", json!({ "ref": at })).await),
            "write" => {
                let new = json!({ "ref": at, "text": "another one" });
                stage.ok(dana, "write", new).await;
            }
            "move" => {
                let own = json!({ "in": "/", "name": "Own", "kind": "folder" });
                stage.ok(dana, "create", own).await;
                let to = json!({ "ref": at, "to": "/Own" });
                stage.ok(dana, "move", to).await;
                stage
                    .ok(dana, "limit", json!({ "ref": "/Own", "on": true }))
                    .await;
            }
            "off" => {
                let off = json!({ "user": sam.user, "on": false });
                stage.ok(dana, "turn_avatar", off).await;
            }
            "cut" => {
                let off = json!({ "id": sam.connection, "on": false });
                stage.ok(&sam, "set_connection", off).await;
            }
            "all off" => {
                let off = json!({ "values": { CHOICE: false } });
                stage.ok(dana, "set_defaults", off).await;
            }
            "giver" => {
                let off = json!({ "id": dana.connection, "on": false });
                stage.ok(dana, "set_connection", off).await;
                let ask = op::MayGive { permits: vec![] };
                let no = stage.ask(dana, ask).await.unwrap_err();
                assert!(matches!(no, Error::CutOff | Error::SignedOut), "{no}");
                continue;
            }
            _ => unreachable!(),
        }
        assert_eq!(stage.may(dana, &permit, 'a').await, None, "{way}");
        // And nobody is told of anybody any more.
        if let Ok(found) = stage.near(&sam, &film, &blob.id).await {
            assert_eq!(found.from, [], "{way}");
        }
    }
}

/// An avatar that was only let into one folder below a shared one.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_inside_a_shared_one_counts_for_itself() {
    let (stage, sam, _, _) = two().await;
    let claude = stage.person("Claude").await;
    let part = json!({ "in": "/Work", "name": "Part", "kind": "folder" });
    stage.ok(&stage.dana, "create", part).await;
    stage.share("/Work/Part", &claude, "read").await;
    stage.meet(&claude, 'c', "192.168.1.30/24", 4000).await;
    let (part, inside) = stage.film(&stage.dana, "/Work/Part", 200_000).await;
    let (whole, outside) = stage.film_named("/Work", "other.mp4", 210_000).await;
    let keys = |found: Nearby| -> Vec<String> {
        let mut all: Vec<_> = found.from.into_iter().map(|one| one.key).collect();
        all.sort();
        all
    };
    let found = stage.near(&claude, &part, &inside.id).await.unwrap();
    assert_eq!(keys(found), [key('a'), key('d')]);
    assert!(stage.near(&claude, &whole, &outside.id).await.is_err());
    // Sam is told of Claude's computer for the one, and not for the other.
    let found = stage.near(&sam, &part, &inside.id).await.unwrap();
    assert_eq!(keys(found), [key('c'), key('d')]);
    let found = stage.near(&sam, &whole, &outside.id).await.unwrap();
    assert_eq!(keys(found), [key('d')]);
}

/// A key that may only open one folder is no more than that here either.
#[tokio::test(flavor = "multi_thread")]
async fn a_connection_with_limits_keeps_them() {
    let (stage, _, film, blob) = two().await;
    let own = json!({ "in": "/", "name": "Own", "kind": "folder" });
    let own = stage.ok(&stage.dana, "create", own).await;
    let own: Ref = serde_json::from_value(own["entry"]["ref"].clone()).unwrap();
    let limits = Limits {
        only: Some([own.node].into()),
        ..Limits::NONE
    };
    let small = device(&stage.tree, &stage.dana.user, limits).await;
    stage.meet(&small, 'f', "192.168.1.40/24", 5000).await;
    assert!(stage.near(&small, &film, &blob.id).await.is_err());
}

/// The first one gets it from the server, and everybody after that from somebody who
/// began before. So nobody waits in a circle, and nobody gives it to everybody.
#[tokio::test(flavor = "multi_thread")]
async fn each_takes_it_from_one_who_began_before() {
    let stage = Stage::new().await;
    // It came from far away.
    let (film, blob) = stage.film(&stage.dana, "/", 300_000).await;
    let mut all = Vec::new();
    for (i, of) in ['1', '2', '3', '4'].into_iter().enumerate() {
        let one = device(&stage.tree, &stage.dana.user, Limits::NONE).await;
        stage
            .meet(&one, of, &format!("10.0.0.{}/24", i + 1), 1000)
            .await;
        all.push(one);
    }
    let mut first = Vec::new();
    for (i, one) in all.iter().enumerate() {
        let found = stage.near(one, &film, &blob.id).await.unwrap();
        // Those who began before may still be getting it. From everybody else only all
        // of it counts, or two could wait for each other.
        let sure = found.from.iter().filter(|one| !one.whole).count();
        assert_eq!(sure, i, "{found:?}");
        first.push(found.from.first().map(|one| one.key.clone()));
        if let Some(best) = found.from.first().filter(|one| !one.whole) {
            let giver = all.iter().zip("1234".chars());
            let giver = giver.clone().find(|(_, of)| key(*of) == best.key).unwrap();
            let of = "1234".chars().nth(i).unwrap();
            assert!(stage.may(giver.0, &best.permit, of).await.is_some());
        }
    }
    let named = |of: char| Some(key(of));
    assert_eq!(first[1..], [named('1'), named('2'), named('3')]);
    // Whoever has to ask again only waits for somebody later if they have all of it.
    let again = stage.near(&all[0], &film, &blob.id).await.unwrap();
    assert!(!again.from.is_empty() && again.from.iter().all(|one| one.whole));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_film_has_its_pieces() {
    let (stage, sam, _, _) = two().await;
    let long = 2 * PIECE as usize + 5;
    let (film, blob) = stage.film_named("/Work", "large.mp4", long).await;
    let found = stage.near(&sam, &film, &blob.id).await.unwrap();
    assert_eq!(found.from.len(), 1);
    let mut hashes = Vec::new();
    loop {
        let ask = op::PieceHashes {
            r#ref: film.clone().into(),
            hash: blob.id.clone(),
            after: hashes.len() as u64,
        };
        let list = stage.ask(&sam, ask).await.unwrap();
        hashes.extend(list.hashes);
        if !list.more {
            break;
        }
    }
    let at = Ref::from(film.clone());
    let read = Op::parse("read", json!({ "ref": at })).unwrap();
    let Op::Read(read) = read else { unreachable!() };
    let (_, mut bytes) = stage.nears.open(&sam, read).await.unwrap();
    let hashed = tokio::task::spawn_blocking(move || {
        use sha2::{Digest, Sha256};
        let mut all = Vec::new();
        bytes.read_to_end(&mut all).unwrap();
        let pieces = all.chunks(PIECE as usize);
        let hex = |piece: &[u8]| -> String {
            let hash = Sha256::digest(piece);
            hash.iter().map(|b| format!("{b:02x}")).collect()
        };
        pieces.map(hex).collect::<Vec<_>>()
    });
    assert_eq!(hashes, hashed.await.unwrap());
    // Nobody hears them who asks about something else.
    let ask = op::PieceHashes {
        r#ref: film.into(),
        hash: key('0'),
        after: 0,
    };
    assert!(stage.ask(&sam, ask).await.is_err());
}

impl Stage {
    async fn film_named(&self, folder: &str, name: &str, long: usize) -> (NodeId, Blob) {
        let film: Vec<u8> = (0..long).map(|i| (i * 17 % 241) as u8).collect();
        let create = Op::parse("create", json!({ "in": folder, "name": name })).unwrap();
        let bytes = Box::new(Cursor::new(film));
        let made = self.nears.send(&self.dana, create.into(), bytes).await;
        let Ok(Answer::Create(made)) = made else {
            panic!("{made:?}")
        };
        let blob = Blob {
            id: made.entry.hash.unwrap(),
            bytes: made.entry.bytes.unwrap(),
        };
        (made.entry.r#ref.node, blob)
    }
}
