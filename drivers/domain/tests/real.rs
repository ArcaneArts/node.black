//! A domain on the real core, with a real store: access, undo, a restart. And
//! what the way out knows about names, asked at our own name server.

mod common;

use common::Town;
use nbk_domain::Domains;
use nbk_driver::{Error, json};
use nbk_driver_test::Sample;
use nbk_reach::{Limits, Reach, Through};
use std::sync::Arc;
use std::time::Duration;

#[tokio::test(flavor = "multi_thread")]
async fn passes_the_life_on_the_real_core() {
    // What talks to another server is tried with two whole programs, in
    // `crates/nbk-cli/tests/domain.rs`.
    let sample = Sample {
        kind: "domain",
        create: json!({ "name": "example.test" }),
        steps: vec![
            (
                "add",
                json!({ "name": "www", "type": "A", "value": "192.0.2.1" }),
            ),
            ("change", json!({ "ttl": 300 })),
            ("change", json!({ "off": true })),
            (
                "save_server",
                json!({ "host": "ns.other.test", "ipv4": "192.0.2.53" }),
            ),
            (
                "details",
                json!({ "runs_out": "2028-06-30", "cost": 12.5, "currency": "EUR" }),
            ),
            (
                "bring_in",
                json!({ "text": "@ MX 10 mail\nmail A 192.0.2.2" }),
            ),
            ("hints", json!({})),
            ("remove", json!({})),
            ("remove_server", json!({})),
        ],
    };
    let found = nbk_tree_test::problems(Arc::new(Domains::default()), vec![sample]).await;
    assert_eq!(found, [""; 0]);
}

#[tokio::test]
async fn names_are_only_looked_up_where_somebody_said() {
    let town = Town::start().await;
    let long = "x".repeat(3000);
    let records = [
        ("@", "MX", "20 second"),
        ("@", "MX", "10 mail"),
        ("mail", "A", "192.0.2.25"),
        ("mail", "AAAA", "2001:db8::25"),
        ("long", "TXT", long.as_str()),
        ("other", "CNAME", "mail"),
    ];
    town.has("example.test", &records, 1);
    let reach = Reach::new().names(Arc::new(Through::new(town.at).unwrap()));
    let look = |name: &'static str, kind: &'static str| {
        let reach = &reach;
        async move {
            let mut found = reach.lookup(name, kind).await.unwrap();
            found.sort();
            found
        }
    };
    let mx = ["10 mail.example.test.", "20 second.example.test."];
    assert_eq!(look("example.test", "MX").await, mx);
    assert_eq!(look("Example.TEST.", "MX").await, mx);
    assert_eq!(look("other.example.test", "A").await, ["192.0.2.25"]);
    // Too long for a packet, so it comes over TCP.
    assert_eq!(
        look("long.example.test", "TXT").await[0]
            .replace(['"', ' '], "")
            .len(),
        3000
    );
    // There, without this type, and not there at all.
    assert_eq!(look("mail.example.test", "MX").await, [""; 0]);
    assert_eq!(look("nobody.example.test", "A").await, [""; 0]);
    for (name, kind) in [("example.test", "NONSENSE"), ("a..b", "A")] {
        let e = reach.lookup(name, kind).await.unwrap_err();
        assert!(matches!(e, Error::BadInput { .. }), "{e}");
    }
    // It does not know this one, and nobody else is asked.
    let e = reach.lookup("example.org", "A").await.unwrap_err();
    assert!(matches!(e, Error::Unavailable { .. }), "{e}");
    let limits = Limits {
        connect: Duration::from_millis(500),
        ..Limits::default()
    };
    town.stop();
    let e = reach.limits(limits).lookup("example.test", "A").await;
    assert!(matches!(e, Err(Error::Unavailable { .. })), "{e:?}");
}
