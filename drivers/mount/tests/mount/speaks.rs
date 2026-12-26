//! Each protocol on its own, with the real connections.

use crate::sea::{ALL, Sea, Shelf};
use nbk_driver::*;
use nbk_mount::Folders;
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use tokio::io::AsyncReadExt;

/// Speaks to one server.
struct Mouth {
    folders: Folders,
    cx: Cx,
    _world: crate::world::World,
}

/// Bytes to send, which may break off somewhere.
struct Bytes(Vec<u8>);

#[async_trait]
impl Source for Bytes {
    async fn open(&self, from: u64) -> Result<Body> {
        Ok(Body::of(self.0[from as usize..].to_vec()))
    }
}

#[derive(Default)]
struct Noted(Mutex<Value>);

#[async_trait]
impl Progress for Noted {
    async fn got(&self, so_far: Value) -> Result<()> {
        *self.0.lock().unwrap() = so_far;
        Ok(())
    }
}

impl Mouth {
    async fn new(sea: &Sea) -> Self {
        let world = sea.world().await;
        world.names(&world.dana, "/far").await;
        let cx = world.last.lock().unwrap().clone().unwrap();
        Self {
            folders: Folders::default(),
            cx,
            _world: world,
        }
    }

    async fn put(&self, at: &str, over: Over, bytes: Vec<u8>, note: &Arc<Noted>) -> Result<There> {
        let sha256 = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let put = Put {
            at: at.into(),
            over,
            bytes: bytes.len() as u64,
            sha256,
            from: Arc::new(Bytes(bytes)),
            before: note.0.lock().unwrap().clone(),
            progress: note.clone(),
        };
        self.folders.write(&self.cx, put).await
    }

    async fn write(&self, at: &str, over: Over, text: &str) -> Result<There> {
        self.put(at, over, text.into(), &Arc::default()).await
    }

    async fn read(&self, at: &str, version: &str, from: u64) -> Result<Vec<u8>> {
        let mut body = Elsewhere::read(&self.folders, &self.cx, at, version, from).await?;
        let mut out = Vec::new();
        let read = body.from.read_to_end(&mut out).await;
        read.map_err(|e| Error::unavailable(e.to_string()))?;
        Ok(out)
    }

    async fn all(&self, at: &str) -> Result<Vec<There>> {
        let (mut out, mut next) = (Vec::new(), None);
        loop {
            let page = Elsewhere::list(&self.folders, &self.cx, at, next.as_deref()).await?;
            out.extend(page.things);
            next = page.next;
            if next.is_none() {
                out.sort_by(|a, b| a.name.cmp(&b.name));
                return Ok(out);
            }
        }
    }

    /// Names, with a `/` after a folder.
    async fn names(&self, at: &str) -> Vec<String> {
        let all = self.all(at).await.unwrap();
        let one = |it: There| format!("{}{}", it.name, if it.file.is_none() { "/" } else { "" });
        all.into_iter().map(one).collect()
    }

    async fn look(&self, at: &str) -> Option<There> {
        self.folders.look(&self.cx, at).await.unwrap()
    }

    async fn version(&self, at: &str) -> String {
        let there = self.look(at).await.unwrap_or_else(|| panic!("no {at}"));
        there.file.unwrap().version
    }
}

fn is_conflict<T: std::fmt::Debug>(how: Result<T>) -> bool {
    match how {
        Err(Error::Conflict { .. }) => true,
        other => panic!("{other:?}"),
    }
}

fn is_missing<T: std::fmt::Debug>(how: Result<T>) -> bool {
    match how {
        Err(Error::NotFound { .. }) => true,
        other => panic!("{other:?}"),
    }
}

const FILES: &[(&str, &str)] = &[
    ("notes.txt", "one two three"),
    ("work/plan.txt", "the plan"),
    ("work/deep/far.txt", "far away"),
];

/// Tells the same story to every kind of server at once.
async fn each<F: Future<Output = ()> + Send + 'static>(story: fn(Sea) -> F) {
    let all = ALL.map(|name| {
        (
            name,
            tokio::spawn(async move { story(Sea::new(name, FILES).await).await }),
        )
    });
    for (name, told) in all {
        assert!(told.await.is_ok(), "{name}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn looks_and_reads() {
    each(|sea| async move {
        let to = Mouth::new(&sea).await;
        assert_eq!(to.names("").await, ["notes.txt", "work/"]);
        assert_eq!(to.names("work").await, ["deep/", "plan.txt"]);
        assert!(is_missing(to.all("nothing").await));
        assert!(is_missing(to.all("notes.txt").await));

        assert_eq!(to.look("").await.unwrap().file, None);
        assert_eq!(to.look("work").await, Some(There::folder("work")));
        assert_eq!(to.look("nothing").await, None);
        assert_eq!(to.look("nothing/at/all").await, None);
        let file = to.look("work/deep/far.txt").await.unwrap();
        assert_eq!(
            (&*file.name, file.file.as_ref().unwrap().bytes),
            ("far.txt", 8)
        );
        // The same, however somebody looks.
        let listed = to.all("work/deep").await.unwrap();
        let version = file.file.unwrap().version;
        assert_eq!(listed[0].file.as_ref().unwrap().version, version);

        assert_eq!(
            to.read("work/deep/far.txt", &version, 0).await.unwrap(),
            b"far away"
        );
        assert_eq!(
            to.read("work/deep/far.txt", &version, 4).await.unwrap(),
            b"away"
        );
        assert_eq!(
            to.read("work/deep/far.txt", &version, 8).await.unwrap(),
            b""
        );
        // Somebody else writes to it.
        sea.put("work/deep/far.txt", "farther");
        assert!(is_conflict(to.read("work/deep/far.txt", &version, 0).await));
        assert!(to.read("nothing", &version, 0).await.is_err());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn writes_only_over_what_was_seen() {
    each(|sea| async move {
        let to = Mouth::new(&sea).await;
        let new = to
            .write("work/new.txt", Over::Nothing, "hello")
            .await
            .unwrap();
        assert_eq!((&*new.name, new.file.unwrap().bytes), ("new.txt", 5));
        assert!(is_conflict(
            to.write("work/new.txt", Over::Nothing, "x").await
        ));
        assert!(is_conflict(to.write("work", Over::Nothing, "x").await));
        assert_eq!(to.names("work").await, ["deep/", "new.txt", "plan.txt"]);

        let seen = to.version("notes.txt").await;
        let now = to
            .write("notes.txt", Over::Version(seen.clone()), "four")
            .await
            .unwrap();
        let now = now.file.unwrap().version;
        assert_ne!(now, seen);
        assert_eq!(to.version("notes.txt").await, now);
        assert_eq!(to.read("notes.txt", &now, 0).await.unwrap(), b"four");
        assert!(is_conflict(
            to.write("notes.txt", Over::Version(seen), "five").await
        ));
        sea.remove("notes.txt");
        assert!(is_conflict(
            to.write("notes.txt", Over::Version(now), "six").await
        ));
        assert_eq!(
            sea.files(),
            [
                "work/deep/far.txt: far away",
                "work/new.txt: hello",
                "work/plan.txt: the plan"
            ]
        );
        // Nothing is as good as something.
        to.write("empty", Over::Nothing, "").await.unwrap();
        let version = to.version("empty").await;
        assert_eq!(to.read("empty", &version, 0).await.unwrap(), b"");
        if !sea.is("s3") {
            assert!(is_missing(to.write("no/where", Over::Nothing, "x").await));
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn copes_with_every_name() {
    each(|sea| async move {
        let to = Mouth::new(&sea).await;
        let names = [
            "100% [a] #1?.txt",
            "a  b",
            "a&b=c+d;e.txt",
            "ü 日本.md",
            "\"it's\" <b>",
        ];
        for name in names {
            let at = format!("work/{name}");
            to.write(&at, Over::Nothing, name).await.unwrap();
            let version = to.version(&at).await;
            assert_eq!(
                to.read(&at, &version, 0).await.unwrap(),
                name.as_bytes(),
                "{name}"
            );
            let other = format!("work/deep/{name}");
            to.folders
                .rename(&to.cx, &at, &other, Seen::File(&version))
                .await
                .unwrap();
            assert_eq!(to.look(&at).await, None, "{name}");
        }
        let mut all: Vec<_> = names.map(str::to_owned).into();
        all.push("far.txt".into());
        all.sort();
        assert_eq!(to.names("work/deep").await, all);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moves_and_removes_only_what_was_seen() {
    each(|sea| async move {
        let to = Mouth::new(&sea).await;
        let rename = async |from: &str, new: &str, what: Seen<'_>| {
            to.folders.rename(&to.cx, from, new, what).await
        };
        let remove = async |at: &str, what: Seen<'_>| to.folders.remove(&to.cx, at, what).await;
        let make = async |at: &str| to.folders.make_folder(&to.cx, at).await;

        make("empty").await.unwrap();
        make("empty").await.unwrap();
        assert!(is_conflict(make("notes.txt").await));
        assert_eq!(to.names("").await, ["empty/", "notes.txt", "work/"]);
        assert_eq!(to.names("empty").await, [""; 0]);

        let notes = to.version("notes.txt").await;
        assert!(is_missing(
            rename("notes.txt", "n.txt", Seen::File("other")).await
        ));
        assert!(is_missing(
            rename("nothing", "n.txt", Seen::File(&notes)).await
        ));
        assert!(is_missing(rename("notes.txt", "n", Seen::Folder).await));
        assert!(is_conflict(
            rename("notes.txt", "work/plan.txt", Seen::File(&notes)).await
        ));
        assert!(is_conflict(
            rename("notes.txt", "empty", Seen::File(&notes)).await
        ));
        rename("notes.txt", "empty/n.txt", Seen::File(&notes))
            .await
            .unwrap();
        assert_eq!(to.version("empty/n.txt").await, notes);

        assert!(is_conflict(rename("work", "empty", Seen::Folder).await));
        assert!(is_missing(rename("nothing", "x", Seen::Folder).await));
        rename("work", "empty/job", Seen::Folder).await.unwrap();
        assert_eq!(to.names("").await, ["empty/"]);
        assert_eq!(
            sea.files(),
            [
                "empty/job/deep/far.txt: far away",
                "empty/job/plan.txt: the plan",
                "empty/n.txt: one two three"
            ]
        );

        assert!(is_conflict(
            remove("empty/n.txt", Seen::File("other")).await
        ));
        assert!(is_conflict(remove("empty/n.txt", Seen::Folder).await));
        assert!(is_conflict(remove("empty/job", Seen::Folder).await));
        remove("empty/n.txt", Seen::File(&notes)).await.unwrap();
        remove("empty/n.txt", Seen::File(&notes)).await.unwrap();
        let far = to.version("empty/job/deep/far.txt").await;
        remove("empty/job/deep/far.txt", Seen::File(&far))
            .await
            .unwrap();
        // It stays without anything in it.
        assert_eq!(to.names("empty/job").await, ["deep/", "plan.txt"]);
        remove("empty/job/deep", Seen::Folder).await.unwrap();
        remove("empty/job/deep", Seen::Folder).await.unwrap();
        assert_eq!(sea.files(), ["empty/job/plan.txt: the plan"]);
    })
    .await;
}

/// Twenty megabytes that are never the same.
fn large() -> Vec<u8> {
    let mut seed = 7_u32;
    let next = |_| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    };
    (0..20 << 20).map(next).collect()
}

/// A connection breaks in the middle of a large file, in both directions.
#[tokio::test(flavor = "multi_thread")]
async fn goes_on_after_a_break() {
    each(|sea| async move {
        let to = Mouth::new(&sea).await;
        let bytes = large();
        let note = Arc::default();
        match &sea.shelf {
            // After the first part.
            Shelf::Bucket(bucket) => bucket.now().full_after = Some(1),
            Shelf::Disk(_) if sea.is("webdav") => {}
            Shelf::Disk(disk) => disk.now().breaks_after = Some(18 << 20),
        }
        let write = async || to.put("big", Over::Nothing, bytes.clone(), &note).await;
        // WebDAV has no way to go on with half of a file.
        if !sea.is("webdav") {
            let broken = write().await;
            assert!(
                matches!(broken, Err(Error::Unavailable { .. })),
                "{broken:?}"
            );
            // Nobody sees half of it.
            assert_eq!(to.look("big").await, None);
            assert_eq!(to.names("").await, ["notes.txt", "work/"]);
        }
        let there = write().await.unwrap();
        // It did not send everything again.
        match &sea.shelf {
            Shelf::Bucket(bucket) => {
                assert_eq!(bucket.unfinished(), 0);
                assert_eq!(bucket.now().came, 20 << 20);
            }
            Shelf::Disk(disk) if !sea.is("webdav") => {
                let came = disk.now().came;
                assert!(came < 24 << 20, "{came}");
            }
            Shelf::Disk(_) => {}
        }
        let version = there.file.unwrap().version;
        assert!(to.read("big", &version, 0).await.unwrap() == bytes);

        match &sea.shelf {
            Shelf::Bucket(bucket) => bucket.now().breaks = true,
            Shelf::Disk(disk) => disk.now().breaks_after = Some(5 << 20),
        }
        // Too little is an error, and never the end of the file.
        assert!(to.read("big", &version, 0).await.is_err());
        let from = 15 << 20;
        assert!(to.read("big", &version, from).await.unwrap() == bytes[from as usize..]);
    })
    .await;
}
