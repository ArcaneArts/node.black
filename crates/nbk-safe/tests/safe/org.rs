//! A small organization with something of everything, and reading all of it.

use nbk_driver::{Change, FieldDef, Holds, Kind, Outcome, Query, Record, RecordDef, Undo, json};
use nbk_store::*;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

pub fn page() -> Arc<Kind> {
    Arc::new(Kind::file("page", "Page"))
}

pub fn list() -> Arc<Kind> {
    let mut kind = Kind::records("list", "List");
    let fields = vec![
        FieldDef::new("title", "Title", Holds::Text),
        FieldDef::new("rank", "Rank", Holds::Time).indexed(),
        FieldDef::new("cover", "Cover", Holds::Blob),
    ];
    kind.records = vec![RecordDef::new("thing", fields)];
    Arc::new(kind)
}

pub fn by(at: i64) -> By {
    By {
        user: Some("sam".into()),
        at,
        ..By::default()
    }
}

pub fn create(store: &Store, id: &str, parent: Option<&str>, kind: Arc<Kind>) {
    let new = Create {
        id: id.into(),
        parent: parent.map(Into::into),
        name: format!("My {id}"),
        kind,
        by: by(1),
        outcome: Outcome::default(),
        blobs: vec![],
        also: vec![],
        said: vec![],
        tell: vec![],
        dated: None,
    };
    store.create(new).unwrap();
}

fn save(node: &str, kind: Arc<Kind>, changes: Vec<Change>, blobs: Vec<Held>) -> Save {
    Save {
        node: node.into(),
        kind,
        by: by(5),
        base: Base::Touched(i64::MAX),
        runner: None,
        woken: None,
        outcome: Outcome {
            changes,
            ..Outcome::default()
        },
        blobs,
        tell: vec![],
        only_for: None,
        undo: Undo::Automatic,
        needs: None,
    }
}

/// Puts a thing with a file in a list. Returns the SHA-256 of the file.
pub fn put(store: &Store, node: &str, id: &str, bytes: &[u8]) -> String {
    let held = store.put_blob("files", &mut &*bytes).unwrap();
    let blob = held.blob().id.clone();
    let fields = json!({ "title": format!("{id} of {node}"), "rank": bytes.len(), "cover": blob });
    let thing = Record {
        kind: "thing".into(),
        id: id.into(),
        fields: fields.as_object().cloned().unwrap(),
    };
    let save = save(node, list(), vec![Change::Put(thing)], vec![held]);
    assert!(store.save(save).unwrap().shown);
    blob
}

/// Writes the contents of a page.
pub fn write(store: &Store, node: &str, bytes: &[u8]) -> String {
    let held = store.put_blob("text", &mut &*bytes).unwrap();
    let blob = held.blob().id.clone();
    let mut save = save(
        node,
        page(),
        vec![Change::Contents(held.blob().clone())],
        vec![held],
    );
    save.base = Base::Whole(store.entry(node).unwrap().rev);
    store.save(save).unwrap();
    blob
}

pub fn edit(store: &Store, node: &str, to: To) {
    let base = store.entry(node).unwrap().rev;
    let edit = Edit {
        node: node.into(),
        by: by(7),
        base,
        to,
        said: vec![Line {
            id: "changed".into(),
            text: "somebody changed {what}".into(),
            values: json!({ "what": node }).as_object().cloned().unwrap(),
            by: None,
        }],
        tell: vec![Tell {
            user: "sam".into(),
            group: None,
            value: json!({ "about": node }),
            blob: None,
        }],
    };
    store.edit(edit).unwrap();
}

/// Bytes that do not get smaller, the same ones every time.
pub fn noise(seed: u64, long: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let next = |_| {
        state = state.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
        (state >> 56) as u8
    };
    (0..long).map(next).collect()
}

/// Makes an organization in a new folder.
pub fn make(folder: &Path) -> Store {
    let store = Store::open(folder).unwrap();
    create(&store, "top", None, page());
    for id in ["calendar", "inbox", "code"] {
        create(&store, id, Some("top"), list());
    }
    for id in ["notes", "photo"] {
        create(&store, id, Some("top"), page());
    }
    for n in 0..60 {
        let text = format!("Event {n}. ").repeat(n + 1);
        put(&store, "calendar", &format!("e{n}"), text.as_bytes());
        put(
            &store,
            "inbox",
            &format!("m{}", n % 20),
            &noise(n as u64, 900),
        );
    }
    write(&store, "notes", b"First version");
    write(&store, "notes", b"Second version");
    // One that is several pieces long.
    write(&store, "photo", &noise(7, 3 << 20));
    let name = "password".to_owned();
    let secret = Some(Secret::new("very secret"));
    edit(&store, "inbox", To::Secret { name, secret });
    edit(&store, "notes", To::Settings(json!({ "color": "blue" })));

    let folder = store.folder("code").unwrap();
    std::fs::create_dir_all(folder.join("objects/pack")).unwrap();
    std::fs::create_dir(folder.join("empty")).unwrap();
    std::fs::write(folder.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(folder.join("objects/pack/one"), noise(3, 1_500_000)).unwrap();
    std::fs::write(folder.join("objects/nothing"), "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::os::unix::fs::symlink("HEAD", folder.join("link")).unwrap();
        std::fs::write(folder.join("hook"), "#!/bin/sh\n").unwrap();
        let rights = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(folder.join("hook"), rights).unwrap();
    }
    store.measure("code").unwrap();
    store.tidy().unwrap();
    store
}

fn hash(mut from: impl Read) -> String {
    let mut bytes = Vec::new();
    match from.read_to_end(&mut bytes) {
        Ok(_) => format!("{:x?}", Sha256::digest(&bytes).as_slice()),
        Err(e) => format!("cannot be read: {e}"),
    }
}

fn walk(root: &Path, folder: &Path, out: &mut Vec<String>) {
    for one in std::fs::read_dir(folder).unwrap() {
        let path = one.unwrap().path();
        let about = path.symlink_metadata().unwrap();
        let name = path.strip_prefix(root).unwrap().display().to_string();
        if about.is_symlink() {
            let to = std::fs::read_link(&path).unwrap();
            out.push(format!("  link {name} to {}", to.display()));
        } else if about.is_dir() {
            out.push(format!("  folder {name}"));
            walk(root, &path, out);
        } else {
            #[cfg(unix)]
            let runs = std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o100 != 0;
            #[cfg(not(unix))]
            let runs = false;
            let hash = hash(std::fs::File::open(&path).unwrap());
            out.push(format!("  file {name} {runs} {hash}"));
        }
    }
}

/// Everything anybody can read, one line each.
pub fn everything(store: &Store) -> Vec<String> {
    let mut out = Vec::new();
    let mut nodes = vec!["top".to_owned()];
    while let Some(node) = nodes.pop() {
        let entry = store.entry(&node).unwrap();
        out.push(format!("{entry:?}"));
        out.push(format!("  {:?}", store.settings(&node).unwrap()));
        out.push(format!("  {:?}", store.shares(&node).unwrap()));
        out.push(format!("  {:?}", store.usage(&node).unwrap()));
        out.push(format!("  {:?}", store.total(&node).unwrap()));
        for version in store.versions(&node).unwrap() {
            let bytes = store.read_blob(&version.blob.id).map(hash);
            out.push(format!("  {version:?} {bytes:?}"));
        }
        let records = store.records(&node, &Query::of("thing", 9999));
        for record in records.as_ref().map(|seen| &*seen.it).unwrap_or_default() {
            let bytes = record.text("cover");
            let bytes = store.read_blob(bytes).map(hash);
            let history = store.history(&node, "thing", &record.id);
            out.push(format!("  {record:?} {bytes:?} {history:?}"));
        }
        if let Err(e) = records {
            out.push(format!("  {e}"));
        }
        for name in store.secrets(&node).unwrap() {
            let secret = store
                .secret(&node, &name)
                .map(|s| s.unwrap().reveal().to_vec());
            out.push(format!("  {name}: {secret:?}"));
        }
        if node == "code" {
            let folder = store.folder(&node).unwrap();
            let mut files = Vec::new();
            walk(&folder, &folder, &mut files);
            files.sort();
            out.extend(files);
        }
        let below = store.all_children(&node, None, 9999).unwrap();
        nodes.extend(below.into_iter().map(|entry| entry.id));
    }
    out.push(format!("{:?}", store.changes(0, 99999).unwrap()));
    out.push(format!(
        "{:?}",
        store.notices("sam", false, None, None, 999).unwrap()
    ));
    let ask = Ask {
        limit: 9999,
        ..Ask::default()
    };
    out.push(format!("{:?}", store.activity(&ask).unwrap()));
    out
}

/// The lines that are different, short enough to read.
#[track_caller]
pub fn same(found: &[String], expected: &[String]) {
    let differs = |a: &[String], b: &[String]| -> Vec<String> {
        let only = a.iter().filter(|line| !b.contains(line));
        only.take(5)
            .map(|line| line.chars().take(400).collect())
            .collect()
    };
    let (more, less) = (differs(found, expected), differs(expected, found));
    assert!(
        more.is_empty() && less.is_empty(),
        "new: {more:#?}\ngone: {less:#?}"
    );
}
