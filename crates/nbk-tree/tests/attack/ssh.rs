//! SSH keys, which are one more way into an account.

use crate::ground::*;
use nbk_core::{Accounts, Caller, Error};
use nbk_driver::{Value, json};

/// Made for a test, and thrown away. Whoever has the other half is somebody else.
const KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIArpYcwiQykRbGP6U4W4mYTlxO7Ns1Glr6jhit85WZmJ";
const PRINT: &str = "SHA256:5HBK/Vnm8tVVMBYyI7L5mn/VfTbdmm8oBkXKkdy3nbI";

async fn add(ground: &Ground, who: &Caller) -> Result<Value> {
    let key = json!({ "public_key": KEY, "kind": "key", "level": "write" });
    ground.run(who, "add_ssh_key", key).await
}

/// Whoever has the other half of the key comes to the door and proves it.
async fn enter(ground: &Ground) -> Result<Caller> {
    ground.tree.enter_by_ssh_key(PRINT, true).await
}

/// "Acting as somebody ends when your own rights do. Meanwhile you cannot connect
/// anything to their account." An SSH key is a connection.
#[tokio::test(flavor = "multi_thread")]
async fn acting_as_somebody_adds_no_ssh_key() {
    let ground = Ground::new().await;
    let (sam, kim) = (ground.person("Sam").await, ground.person("Kim").await);
    ground.share("/", "kim", "admin").await;
    let (_, key) = ground.tree.admit(&kim.user, browser()).await.unwrap();
    let as_sam = ground.tree.enter(&key, Some("sam")).await.unwrap();
    let added = add(&ground, &as_sam).await;
    ground.unshare("/", "kim").await;
    let still = enter(&ground).await;
    let is_sam = still.as_ref().is_ok_and(|one| one.user == sam.user);
    assert!(!is_sam, "Kim gets in as Sam for good: {added:?}");
}

/// "What a key that ends makes ends with it."
#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_ends_adds_no_ssh_key_that_does_not() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let end = ground.now() + 1000;
    let short = json!({ "name": "x", "kind": "key", "level": "admin", "until": end });
    let (_, script) = ground.connect(&sam, short).await.unwrap();
    let added = add(&ground, &script).await;
    ground.wait(1000);
    assert!(ground.run(&script, "me", json!({})).await.is_err());
    let still = enter(&ground).await;
    assert!(still.is_err(), "the key it added still works: {added:?}");
}

/// The public half of Dana's key is no secret. Eve puts it on their own account,
/// cuts it off, and lets it back in once Dana uses it. From then on whatever Dana
/// pushes would be from Eve.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_takes_over_the_ssh_key_of_somebody_else() {
    // Whoever comes first by their ID could be luck.
    for round in 0..6 {
        let ground = Ground::new().await;
        let eve = ground.person("Eve").await;
        let of_eve = add(&ground, &eve).await.unwrap()["id"].clone();
        let off = json!({ "id": of_eve, "on": false });
        ground.ok(&eve, "set_connection", off).await;
        add(&ground, &ground.dana).await.unwrap();
        assert_eq!(enter(&ground).await.unwrap().user, ground.dana.user);
        let on = json!({ "id": of_eve, "on": true });
        let back = ground.run(&eve, "set_connection", on).await;
        let who = enter(&ground).await;
        let is_dana = who.as_ref().is_ok_and(|one| one.user == ground.dana.user);
        assert!(is_dana, "round {round}: Dana gets in as Eve. {back:?}");
    }
}

/// What the door hears before somebody has proven anything lets nobody in, and
/// the public half is no key.
#[tokio::test(flavor = "multi_thread")]
async fn the_public_half_opens_nothing() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let id = add(&ground, &sam).await.unwrap()["id"].clone();
    for text in [PRINT, KEY] {
        let entered = ground.tree.enter(text, None).await;
        assert_eq!(entered, Err(Error::SignedOut), "{text}");
    }
    ground
        .ok(&sam, "set_connection", json!({ "id": id, "on": false }))
        .await;
    assert!(enter(&ground).await.is_err());
}
