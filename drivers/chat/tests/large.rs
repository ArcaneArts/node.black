//! A channel with 100,000 messages, through the same operations a client uses.

mod stage;

use nbk_chat::Chat;
use nbk_driver::{
    Call, Cx, Driver, Edit, Fields, Manifest, Outcome, Record, Value, async_trait, json,
};
use stage::{NOW, Stage, call, send};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MANY: i64 = 100_000;
/// Far more than it takes, and less than looking at every message takes. The
/// computer that runs this may be busy.
const FAST: Duration = Duration::from_millis(150);
/// For what waits for the disk, which others may be using.
const SAVED: Duration = Duration::from_secs(3);
/// For what does look at every message.
const ALL: Duration = Duration::from_secs(15);

/// Whether a message is a reply in one of 50 threads and not in the channel.
fn replies(n: i64) -> bool {
    n % 10 == 5 && n > 5_000
}

/// The chat driver, with all of these messages in every new channel.
struct Full;

#[async_trait]
impl Driver for Full {
    fn manifest(&self) -> Manifest {
        Chat.manifest()
    }
    async fn create(&self, cx: &Cx, input: Fields) -> nbk_driver::Result<Outcome> {
        let who = |name: &str| input.get(name).cloned().unwrap_or_default();
        let (sam, lee, dana) = (who("sam"), who("lee"), who("dana"));
        let mut out = Chat.create(cx, Fields::new()).await?;
        for n in 1..=MANY {
            let from = if n % 3 == 0 { &lee } else { &sam };
            let text = "about as long as people write in a chat, sometimes a bit longer.";
            let mut m = Record::new("message", format!("m{n:07}"))
                .with("from", from.clone())
                .with("at", NOW - MANY + n)
                .with("n", n)
                .with("text", format!("Message {n}, {text}"));
            if replies(n) {
                let thread = format!("m{:07}", (n % 500) * 10 + 1);
                m = m
                    .with("spot", format!("{thread}/{n:012}"))
                    .with("thread", thread);
            } else {
                m = m.with("line", n);
            }
            if n % 50 == 0 {
                m = m.with("calls", vec![dana.clone()]);
            }
            if n < 5_000 && n % 100 == 51 {
                m = m
                    .with("last_n", MANY - 5_000 + n)
                    .with("people", vec![sam.clone()]);
            }
            out = out.put(m);
        }
        Ok(out)
    }
    async fn act(&self, cx: &Cx, call: &Call) -> nbk_driver::Result<Outcome> {
        Chat.act(cx, call).await
    }
    async fn check(&self, cx: &Cx, edits: &[Edit]) -> nbk_driver::Result<()> {
        if edits.len() > 1_000 {
            return Ok(());
        }
        Chat.check(cx, edits).await
    }
    async fn stats(&self, cx: &Cx) -> nbk_driver::Result<Vec<nbk_driver::Stat>> {
        Chat.stats(cx).await
    }
}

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

#[tokio::test(flavor = "multi_thread")]
async fn a_hundred_thousand_messages_open_without_waiting() {
    let stage = Stage::with(Arc::new(Full)).await;
    let (sam, lee, dana) = (&stage.sam, &stage.lee, &stage.dana);
    let people = json!({ "sam": sam.user, "lee": lee.user, "dana": dana.user });
    let at = stage.make(dana, "/", "channel", people).await;
    stage.share(dana, &at, "lee", "write").await;
    let page = async |only: Value, field: &str, down: bool| {
        let sort = json!([{ "field": field, "down": down }]);
        let query = json!({ "kind": "message", "limit": 50, "only": only, "sort": sort });
        let found = stage.ok(lee, "query", json!({ "ref": at, "query": query }));
        let all = found.await["items"].as_array().unwrap().clone();
        let numbers = all.iter().map(|m| m["fields"]["n"].as_i64().unwrap());
        numbers.collect::<Vec<_>>()
    };
    let test =
        |field: &str, is: &str, value: Value| json!({ "field": field, "is": is, "value": value });

    let there = json!([test("line", "there", Value::Null)]);
    let end = async || page(there.clone(), "line", true).await;
    let end = time("open at the end", FAST, end).await;
    assert_eq!((end.len(), end[0]), (50, MANY));

    // Where somebody stopped reading: some messages after it and some before.
    let half = MANY / 2;
    let after = json!([test("line", "at_least", half.into())]);
    let after = async || page(after.clone(), "line", false).await;
    let after = time("read on from the middle", FAST, after).await;
    assert_eq!((after.len(), after[0]), (50, half));
    let before = json!([test("line", "below", half.into())]);
    let before = async || page(before.clone(), "line", true).await;
    let before = time("read back from the middle", FAST, before).await;
    assert_eq!((before.len(), before[0]), (50, half - 1));

    let thread = json!([
        test("spot", "at_least", "m0000051/".into()),
        test("spot", "below", "m00000510".into()),
    ]);
    let thread = async || page(thread.clone(), "spot", false).await;
    let thread = time("open a thread", FAST, thread).await;
    assert_eq!((thread.len(), thread[0]), (50, 5_005));

    let read = json!({ "to": MANY - 200 });
    stage
        .ok(lee, "call", call(&at, "read", Value::Null, read))
        .await;
    let few = time("count 200 unread", FAST, async || {
        stage.unread(lee, &at).await
    })
    .await;
    // Lee wrote a third of them.
    let new = (MANY - 199..=MANY).filter(|n| !replies(*n) && n % 3 != 0);
    assert_eq!(few, new.count() as u64);

    // Somebody who has never been here. The worst case, once for each person.
    let status = async || stage.ok(dana, "get_status", json!({ "ref": at })).await;
    let status = time("count 100,000 unread", ALL, status).await;
    let counts = |i: usize| status["stats"][i]["count"].as_i64().unwrap();
    assert_eq!(
        counts(0),
        (1..=MANY).filter(|n| !replies(*n)).count() as i64
    );
    assert_eq!(counts(1), MANY / 50);

    let sent = async || stage.ok(lee, "call", send(&at, "One more")).await;
    let sent = time("send", SAVED, sent).await;
    assert_eq!(sent["reply"]["n"], MANY + 4);
}
