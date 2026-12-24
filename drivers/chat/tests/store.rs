//! On the real store: one order when everybody writes at once, and a channel
//! with 100,000 messages.

use nbk_chat::{CHANNEL, Chat};
use nbk_driver::*;
use nbk_store::{Base, By, Create, Error as StoreError, Save, Storage, Store};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::{Duration, Instant};

static IDS: AtomicU64 = AtomicU64::new(0);

/// As much of the core as this needs: it reads for one person, and remembers
/// the oldest revision they saw.
struct Host1 {
    store: Arc<Store>,
    user: String,
    saw: AtomicI64,
}

fn personal(kind: &str) -> bool {
    let manifest = Chat.manifest();
    let def = manifest.kinds[0].record(kind);
    def.is_some_and(|d| d.personal)
}

impl Host1 {
    fn seen<T>(&self, seen: nbk_store::Result<nbk_store::Seen<T>>) -> Result<T> {
        let seen = seen.map_err(|e| Error::broken(e.to_string()))?;
        self.saw.fetch_min(seen.rev, Ordering::SeqCst);
        Ok(seen.it)
    }
    fn own(&self, mut record: Record) -> Option<Record> {
        if personal(&record.kind) {
            let id = record.id.strip_prefix(&format!("{}/", self.user))?;
            record.id = id.to_owned();
        }
        Some(record)
    }
}

#[async_trait]
impl Host for Host1 {
    async fn record(&self, node: &str, kind: &str, id: &str) -> Result<Option<Record>> {
        let id = match personal(kind) {
            true => format!("{}/{id}", self.user),
            false => id.to_owned(),
        };
        let found = self.seen(self.store.record(node, kind, &id))?;
        Ok(found.and_then(|r| self.own(r)))
    }
    async fn records(&self, node: &str, query: &Query) -> Result<Vec<Record>> {
        let found = self.seen(self.store.records(node, query))?;
        Ok(found.into_iter().filter_map(|r| self.own(r)).collect())
    }
    async fn tally(
        &self,
        node: &str,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Result<Vec<Tally>> {
        self.seen(self.store.tally(node, query, by, sums))
    }
    async fn everyones(&self, _node: &str, _query: &Query) -> Result<Vec<(String, Record)>> {
        Err(Error::unsupported("what is personal"))
    }
    async fn other(&self, node: &str) -> Result<(Node, Level, Arc<dyn Host>)> {
        Err(Error::not_found(node))
    }
    async fn people(&self, _text: &str) -> Result<Vec<Person>> {
        Ok(vec![])
    }
    async fn changed(
        &self,
        _node: &str,
        _kind: &str,
        _after: i64,
        _limit: usize,
    ) -> Result<Vec<Moved>> {
        Ok(vec![])
    }
    async fn save(&self, _node: &str, _outcome: Outcome) -> Result<()> {
        Err(Error::unsupported("saving on the way"))
    }
    async fn contents(&self, _node: &str) -> Result<Option<Body>> {
        Ok(None)
    }
    async fn put_blob(&self, _node: &str, _label: &str, _bytes: Body) -> Result<Blob> {
        Err(Error::unsupported("blobs"))
    }
    async fn blob(&self, _node: &str, id: &str) -> Result<Body> {
        Err(Error::not_found(id))
    }
    async fn settings(&self, _node: &str) -> Result<Value> {
        Ok(Value::Null)
    }
    async fn folder(&self, _node: &str) -> Result<PathBuf> {
        Err(Error::unsupported("a folder"))
    }
    async fn secret(&self, _node: &str, _name: &str) -> Result<Option<String>> {
        Ok(None)
    }
    async fn connect(&self, _node: &str, _to: &Server) -> Result<Box<dyn Wire>> {
        Err(Error::unsupported("connections"))
    }
    async fn fetch(&self, _node: &str, _ask: Ask, _most: Option<u64>) -> Result<Answer> {
        Err(Error::unsupported("requests"))
    }
    fn new_id(&self) -> String {
        format!("made{:08}", IDS.fetch_add(1, Ordering::SeqCst))
    }
}

struct Room {
    store: Arc<Store>,
    kind: Arc<Kind>,
    _folder: tempfile::TempDir,
}

fn by(user: &str) -> By {
    By {
        user: Some(user.into()),
        at: 1,
        ..By::default()
    }
}

impl Room {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(folder.path()).unwrap());
        let kind = Arc::new(Chat.manifest().kind(CHANNEL).unwrap().clone());
        let create = |id: &str, parent: Option<&str>| Create {
            id: id.into(),
            parent: parent.map(str::to_owned),
            name: id.into(),
            kind: kind.clone(),
            by: by("sam"),
            outcome: Outcome::default(),
            blobs: vec![],
            said: vec![],
            tell: vec![],
            also: vec![],
        };
        store.create(create("room", None)).unwrap();
        Self {
            store,
            kind,
            _folder: folder,
        }
    }

    fn cx(&self, user: &str) -> (Cx, Arc<Host1>) {
        let host = Arc::new(Host1 {
            store: self.store.clone(),
            user: user.into(),
            saw: AtomicI64::new(i64::MAX),
        });
        let node = Node {
            id: "room".into(),
            kind: CHANNEL.into(),
            name: "general".into(),
        };
        let caller = Caller {
            user: Some(user.into()),
            name: user.into(),
            ..Caller::nobody()
        };
        (Cx::new(node, caller, 1_798_128_000_000, host.clone()), host)
    }

    fn save(&self, user: &str, base: Base, mut outcome: Outcome) -> nbk_store::Result<()> {
        for change in &mut outcome.changes {
            if let Change::Put(r) | Change::Patch(r) = change
                && personal(&r.kind)
            {
                r.id = format!("{user}/{}", r.id);
            }
        }
        // The core works out who hears of it. Here nobody does.
        outcome.notices.clear();
        let save = Save {
            node: "room".into(),
            kind: self.kind.clone(),
            by: by(user),
            base,
            runner: None,
            outcome,
            blobs: vec![],
            tell: vec![],
            woken: None,
            only_for: None,
        };
        self.store.save(save).map(drop)
    }

    /// Uses an action, and asks the driver again if somebody else was first.
    /// Returns how often that happened.
    async fn act(&self, user: &str, action: &str, input: Value) -> u32 {
        for again in 0.. {
            let (cx, host) = self.cx(user);
            let call = Call {
                action: action.into(),
                input: input.as_object().cloned().unwrap_or_default(),
                ..Call::default()
            };
            let outcome = Chat.act(&cx, &call).await.unwrap();
            let new = outcome.changes.iter().filter_map(|change| match change {
                Change::Put(record) if !personal(&record.kind) => Some(Edit {
                    before: None,
                    after: Some(record.clone()),
                }),
                _ => None,
            });
            // The core has to take a conflict the way it takes a stale save.
            match Chat.check(&cx, &new.collect::<Vec<_>>()).await {
                Err(Error::Conflict { .. }) => continue,
                other => other.unwrap(),
            }
            let base = Base::Whole(host.saw.load(Ordering::SeqCst));
            match self.save(user, base, outcome) {
                Ok(()) => return again,
                Err(StoreError::Stale { .. }) => {}
                Err(e) => panic!("{e}"),
            }
        }
        unreachable!()
    }
}

#[test]
fn everybody_writes_at_once_and_there_is_one_order() {
    let room = Arc::new(Room::new());
    let writers: Vec<_> = (0..6)
        .map(|w| {
            let room = room.clone();
            std::thread::spawn(move || {
                let run = tokio::runtime::Builder::new_current_thread()
                    .build()
                    .unwrap();
                run.block_on(async {
                    let mut again = 0;
                    for i in 0..20 {
                        let input = json!({ "text": format!("{w} says {i}") });
                        again += room.act(&format!("user{w}"), "send", input).await;
                    }
                    again
                })
            })
        })
        .collect();
    let again: u32 = writers.into_iter().map(|w| w.join().unwrap()).sum();
    assert!(again > 0, "nobody was ever second, so this shows nothing");
    let all = room
        .store
        .records("room", &Query::of("message", 1_000).up("n"));
    let all = all.unwrap().it;
    let numbers: Vec<_> = all.iter().filter_map(|m| m.number("n")).collect();
    assert_eq!(numbers, (1..=120).collect::<Vec<_>>());
    // Each person's own messages stay in the order they were sent.
    for w in 0..6 {
        let mine = all.iter().filter(|m| m.text("from") == format!("user{w}"));
        let mine: Vec<_> = mine.map(|m| m.text("text").to_owned()).collect();
        let sent: Vec<_> = (0..20).map(|i| format!("{w} says {i}")).collect();
        assert_eq!(mine, sent);
    }
}

const MANY: i64 = 100_000;
/// Far more than it takes, and less than looking at every message takes. The
/// computer that runs this may be busy.
const FAST: Duration = Duration::from_millis(100);
/// For what waits for the disk, which others may be using.
const SAVED: Duration = Duration::from_secs(2);

/// The fastest of a few tries, because this computer does other things too.
async fn time<T>(what: &str, most: Duration, run: impl AsyncFn() -> T) -> T {
    let mut best = Duration::MAX;
    let mut out = None;
    for _ in 0..4 {
        let start = Instant::now();
        out = Some(run().await);
        best = best.min(start.elapsed());
    }
    println!("{what}: {best:?}");
    assert!(best < most, "{what} took {best:?}, more than {most:?}");
    out.unwrap()
}

#[tokio::test]
async fn a_hundred_thousand_messages_open_without_waiting() {
    let room = Room::new();
    // One in ten is in one of 500 threads, one in fifty calls dana.
    let mut n = 0;
    while n < MANY {
        let mut outcome = Outcome::default();
        for _ in 0..5_000 {
            n += 1;
            let mut m = Record::new("message", format!("m{n:07}"))
                .with("from", if n % 3 == 0 { "lee" } else { "sam" })
                .with("at", n * 1_000)
                .with("n", n)
                .with("text", format!("Message {n}, about as long as people write in a chat, sometimes a bit longer."));
            if n % 10 == 5 && n > 5_000 {
                let thread = format!("m{:07}", (n % 500) * 10 + 1);
                m = m
                    .with("spot", format!("{thread}/{n:012}"))
                    .with("thread", thread);
            } else {
                m = m.with("line", n);
            }
            if n % 50 == 0 {
                m = m.with("calls", vec!["dana"]).with("mentions", vec!["dana"]);
            }
            if n < 5_000 && n % 10 == 1 {
                m = m
                    .with("last_n", MANY - 5_000 + n)
                    .with("replies", 19)
                    .with("people", vec!["sam"]);
            }
            outcome = outcome.put(m);
        }
        let rev = room.store.entry("room").unwrap().inside.unwrap();
        room.save("sam", Base::Whole(rev), outcome).unwrap();
    }
    let mark = |user: &'static str, n: i64| {
        let rev = room.store.entry("room").unwrap().inside.unwrap();
        let read = Outcome::default().put(Record::new("read", "channel").with("n", n));
        room.save(user, Base::Whole(rev), read).unwrap();
    };
    mark("lee", MANY - 200);
    let stats = async |user: &str| {
        let all = Chat.stats(&room.cx(user).0).await.unwrap();
        (all[0].count, all[1].count)
    };
    let newest = async || {
        let page = Query::of("message", 50)
            .only("line", Is::There, ())
            .down("line");
        room.cx("lee").0.records(&page).await.unwrap()
    };
    let page = time("open at the end", FAST, newest).await;
    assert_eq!(page[0].number("n"), Some(MANY));
    // Where somebody stopped reading: some messages before it and some after.
    let after = async || {
        let page = Query::of("message", 50).only("line", Is::AtLeast, MANY / 2);
        let cx = room.cx("lee").0;
        cx.records(&page.up("line")).await.unwrap()
    };
    let before = async || {
        let page = Query::of("message", 50).only("line", Is::Below, MANY / 2);
        let cx = room.cx("lee").0;
        cx.records(&page.down("line")).await.unwrap()
    };
    let page = time("read on from the middle", FAST, after).await;
    assert_eq!((page.len(), page[0].number("n")), (50, Some(MANY / 2)));
    let page = time("read back from the middle", FAST, before).await;
    assert_eq!((page.len(), page[0].number("n")), (50, Some(MANY / 2 - 1)));
    let thread = async || {
        let all = Query::of("message", 50)
            .only("spot", Is::AtLeast, "m0000051/")
            .only("spot", Is::Below, "m00000510")
            .up("spot");
        room.cx("lee").0.records(&all).await.unwrap()
    };
    let replies = time("open a thread", FAST, thread).await;
    assert_eq!((replies.len(), replies[0].number("n")), (50, Some(5_005)));
    let new = time("count 200 unread", FAST, async || stats("lee").await).await;
    // Lee wrote a third of them.
    let expected = (MANY - 199..=MANY)
        .filter(|n| n % 10 != 5 && n % 3 != 0)
        .count();
    assert_eq!(new.0, expected as u64);
    // Somebody who has never been here. The worst case, once for each person.
    let new = time(
        "count 100,000 unread",
        Duration::from_secs(10),
        async || stats("dana").await,
    )
    .await;
    assert_eq!(
        new.0,
        (1..=MANY).filter(|n| !(n % 10 == 5 && *n > 5_000)).count() as u64
    );
    assert_eq!(new.1, (MANY / 50) as u64);
    let sent = async || room.act("lee", "send", json!({ "text": "One more" })).await;
    time("send", SAVED, sent).await;
}
