//! The disk in the boathouse, over the real server of the demo and the real driver:
//! what is on it, and that both sides see what the other one does.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Error, Limits, Op};
use nbk_demo::{Clock, Demo, Size};
use nbk_driver::{Value, json};
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::sync::Arc;
use std::time::Duration;

fn grow(storage: Arc<Store>, clock: &Clock) -> nbk_core::Result<Tree> {
    Tree::open(Setup {
        storage,
        drivers: vec![
            Arc::new(nbk_files::Files::default()),
            Arc::new(nbk_users::Users),
            Arc::new(nbk_mount::Folders::default()),
        ],
        kinds: Kinds {
            top: "folder".into(),
            users: "folder".into(),
            user: "user".into(),
            file: "file".into(),
        },
        clock: clock.tells(),
        patience: Duration::from_secs(300),
        trouble: Arc::new(|text| println!("trouble: {text}")),
    })
}

async fn start(demo: &mut Demo) -> Tree {
    // It comes back on the port it had, and another test may be using that one.
    let mut tried = 0;
    while let Err(e) = demo.open_disk().await {
        tried += 1;
        assert!(tried < 200, "{e}");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let clock = demo.clock().clone();
    let filled = demo.fill(|store| grow(store, &clock), str::to_owned).await;
    filled.unwrap_or_else(|e| panic!("{e}"));
    let store = Store::open(demo.folder()).unwrap();
    grow(Arc::new(store), demo.clock()).unwrap()
}

async fn enter(tree: &Tree, who: &str) -> Caller {
    let user = tree.account(who).await.unwrap();
    let browser = Admit {
        name: "A test".into(),
        kind: ConnectionKind::Browser,
        limits: Limits::NONE,
        until: None,
    };
    let (_, key) = tree.admit(&user.id, browser).await.unwrap();
    tree.enter(&key, None).await.unwrap()
}

async fn run(tree: &Tree, who: &Caller, op: &str, input: Value) -> Result<Value, Error> {
    let answer = tree.run(who, Op::parse(op, input)?.into()).await?;
    Ok(serde_json::to_value(answer).unwrap())
}

async fn names(tree: &Tree, who: &Caller, at: &str) -> Vec<String> {
    let page = run(tree, who, "list", json!({ "ref": at })).await.unwrap();
    let all = page["items"].as_array().unwrap().iter();
    all.map(|it| it["name"].as_str().unwrap().to_owned())
        .collect()
}

const DISK: &str = "/boathouse disk";

#[tokio::test(flavor = "multi_thread")]
async fn both_sides_see_what_the_other_one_does() {
    let folder = tempfile::tempdir().unwrap();
    let mut demo = Demo::open(folder.path(), Size::Tiny, &[]).unwrap();
    let tree = start(&mut demo).await;
    let (dana, sam) = (enter(&tree, "dana").await, enter(&tree, "sam").await);
    let all = names(&tree, &sam, DISK).await;
    let there = [
        "drawings",
        "old price list.csv",
        "photos",
        "read me first.txt",
        "wages",
    ];
    assert_eq!(all, there);
    let wages = format!("{DISK}/wages/first months.csv");
    let closed = run(&tree, &sam, "get", json!({ "ref": wages })).await;
    assert!(matches!(closed, Err(Error::NoAccess { .. })), "{closed:?}");
    run(&tree, &dana, "get", json!({ "ref": wages }))
        .await
        .unwrap();

    // An archive opens without being unpacked over there.
    let zip = format!("{DISK}/drawings/older hulls.zip");
    let inside = names(&tree, &sam, &format!("{zip}/inside")).await;
    assert_eq!(inside, ["hull 4"]);
    let read = json!({ "ref": format!("{zip}/inside/hull 4/what we changed.txt") });
    let read = run(&tree, &sam, "read", read).await.unwrap();
    assert!(
        read["text"].as_str().unwrap().contains("Lee said so"),
        "{read}"
    );

    // From here to the disk.
    let disk = demo.disk().unwrap();
    let list = format!("{DISK}/old price list.csv");
    let write = json!({ "ref": list, "text": "boat,price\nhull 1,sold\n" });
    run(&tree, &sam, "write", write).await.unwrap();
    let new = json!({ "in": DISK, "name": "keys.txt", "text": "On the nail." });
    run(&tree, &sam, "create", new).await.unwrap();
    assert!(tree.carry_everything().await.unwrap());
    let read = |name: &str| std::fs::read_to_string(disk.join(name)).unwrap();
    assert_eq!(read("old price list.csv"), "boat,price\nhull 1,sold\n");
    assert_eq!(read("keys.txt"), "On the nail.");
    // Somebody gives a folder another name on the disk. It is the same one here, with
    // what was said in it.
    let photo = "photos/hull 1 in the water.jpg";
    let said = json!({ "ref": format!("{DISK}/{photo}"), "text": "Who took this?" });
    run(&tree, &sam, "comment", said).await.unwrap();
    std::fs::rename(disk.join("photos"), disk.join("pictures")).unwrap();
    tree.look_everywhere().await.unwrap();
    let photo = photo.replace("photos", "pictures");
    let talks = json!({ "ref": format!("{DISK}/{photo}") });
    let talks = run(&tree, &sam, "comments", talks).await.unwrap();
    assert!(talks.to_string().contains("Who took this?"), "{talks}");
    std::fs::rename(disk.join("pictures"), disk.join("photos")).unwrap();
    // And from the disk to here, also after both were ended and started again.
    std::fs::write(disk.join("from the disk.txt"), "Hello").unwrap();
    std::fs::remove_file(disk.join("keys.txt")).unwrap();
    drop(tree);
    drop(demo);
    let mut demo = Demo::open(folder.path(), Size::Tiny, &[]).unwrap();
    let tree = start(&mut demo).await;
    let sam = enter(&tree, "sam").await;
    tree.look_everywhere().await.unwrap();
    let all = names(&tree, &sam, DISK).await;
    let there = [
        "drawings",
        "from the disk.txt",
        "old price list.csv",
        "photos",
        "read me first.txt",
        "wages",
    ];
    assert_eq!(all, there);
}
