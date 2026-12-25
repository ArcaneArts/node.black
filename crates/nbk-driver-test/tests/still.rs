//! A request that takes as long as somebody likes, in a protocol of the driver's
//! own. By the time all of it has arrived, they may have lost their access.

use nbk_driver::*;
use nbk_driver_test::Rig;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// A folder that files are put in with `PUT`.
struct Shelf;

#[async_trait]
impl Driver for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shelf".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind::new("shelf", "Shelf", SyncWay::Own)],
        }
    }

    fn answers(&self, ask: &Ask) -> Option<Level> {
        (ask.method == "PUT").then_some(Level::Write)
    }

    async fn answer(&self, cx: &Cx, mut ask: Ask) -> Result<Answer> {
        let wrong = |e: std::io::Error| Error::broken(e.to_string());
        let mut bytes = Vec::new();
        ask.body.from.read_to_end(&mut bytes).await.map_err(wrong)?;
        // The last moment. Once it is written, it cannot be taken back.
        cx.still(Level::Write).await?;
        std::fs::write(cx.folder().await?.join(&ask.path), bytes).map_err(wrong)?;
        Ok(Answer {
            status: 200,
            headers: vec![],
            body: Body::empty(),
        })
    }

    async fn settle(&self, _cx: &Cx) -> Result<Outcome> {
        Ok(Outcome::default())
    }
}

#[tokio::test]
async fn a_request_does_not_outlast_access() {
    for (what, now) in [
        ("nothing", Some(Level::Write)),
        ("only Read is left", Some(Level::Read)),
        ("all of it is gone", None),
    ] {
        let rig = Rig::create(Arc::new(Shelf), "shelf", Value::Null).await;
        let rig = rig.unwrap();
        rig.give("sam", Some(Level::Write));
        let (mut send, hear) = tokio::io::duplex(4);
        let put = Ask {
            method: "PUT".into(),
            path: "a".into(),
            query: String::new(),
            headers: vec![],
            body: Body {
                bytes: None,
                from: Box::new(hear),
            },
        };
        let slowly = async {
            send.write_all(b"half of it, ").await.unwrap();
            rig.give("sam", now);
            send.write_all(b"and the rest").await.unwrap();
            drop(send);
        };
        let (answer, ()) = tokio::join!(rig.ask(Level::Write, put), slowly);
        let folder = rig.cx("sam", Level::Read).folder().await.unwrap();
        let there = folder.join("a").exists();
        if now == Some(Level::Write) {
            assert!(answer.is_ok() && there, "{what}: {answer:?}");
        } else {
            let needs = Level::Write;
            assert_eq!(answer.err(), Some(Error::NoAccess { needs }), "{what}");
            assert!(!there, "{what}: it was written");
        }
    }
}
