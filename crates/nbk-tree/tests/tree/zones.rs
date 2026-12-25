//! What day it is depends on where somebody is.

use crate::stage::{Stage, browser};
use nbk_core::{Accounts, Caller, Error, Level};
use nbk_driver::{Value, json};

/// The first of the world to have a new day, and nearly the last.
const EAST: &str = "Pacific/Kiritimati";
const WEST: &str = "Pacific/Pago_Pago";

fn at(who: &Caller, zone: &str) -> Caller {
    Caller {
        zone: Some(zone.into()),
        ..who.clone()
    }
}

/// Waits until a moment, such as `2027-03-28T00:59Z`.
fn wait_until(stage: &Stage, moment: &str) {
    let moment: jiff::Timestamp = moment.parse().unwrap();
    stage.wait(moment.as_millisecond() - stage.now());
}

/// What a driver takes for today.
async fn today(stage: &Stage, who: &Caller) -> String {
    let ask = json!({ "ref": "/list", "action": "today" });
    let answer = stage.ok(who, "call", ask).await;
    answer["reply"].as_str().unwrap().to_owned()
}

async fn zone(stage: &Stage, who: &Caller) -> (String, bool) {
    let me = stage.ok(who, "me", json!({})).await;
    let zone = me["zone"].as_str().unwrap().to_owned();
    (zone, me["zone_chosen"].as_bool().unwrap())
}

async fn list() -> (Stage, Caller) {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "list", "list").await;
    stage.share("/list", "sam", "write").await;
    (stage, sam)
}

#[tokio::test(flavor = "multi_thread")]
async fn today_is_the_day_the_device_shows() {
    let (stage, sam) = list().await;
    for (moment, zone, here) in [
        // Midnight, on both sides of the world.
        ("2027-01-01T09:59Z", EAST, "2027-01-01 23:59"),
        ("2027-01-01T10:00Z", EAST, "2027-01-02 00:00"),
        ("2027-01-01T10:00Z", WEST, "2026-12-31 23:00"),
        ("2027-01-01T11:00Z", WEST, "2027-01-01 00:00"),
        ("2027-01-01T11:00Z", "UTC", "2027-01-01 11:00"),
        // The clocks go forward, and back again in the fall.
        ("2027-03-28T00:59Z", "Europe/Berlin", "2027-03-28 01:59"),
        ("2027-03-28T01:00Z", "Europe/Berlin", "2027-03-28 03:00"),
        ("2027-10-31T00:59Z", "Europe/Berlin", "2027-10-31 02:59"),
        ("2027-10-31T01:00Z", "Europe/Berlin", "2027-10-31 02:00"),
        // Half an hour, for once.
        ("2027-10-31T18:29Z", "Asia/Kolkata", "2027-10-31 23:59"),
        ("2027-10-31T18:30Z", "Asia/Kolkata", "2027-11-01 00:00"),
    ] {
        wait_until(&stage, moment);
        assert_eq!(
            today(&stage, &at(&sam, zone)).await,
            here,
            "{moment} {zone}"
        );
    }
    // One that nobody knows does not stop anything.
    for odd in ["Mars/Base", "", "../../etc", "+14:00"] {
        let answer = today(&stage, &at(&sam, odd)).await;
        assert_eq!(
            answer, "2027-11-01 00:00",
            "{odd}: the account has the last one"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_account_follows_the_device_somebody_uses() {
    let (stage, sam) = list().await;
    assert_eq!(zone(&stage, &sam).await, ("UTC".into(), false));
    // The first device that says anything counts at once, also by looking.
    let home = at(&sam, "Europe/Berlin");
    assert_eq!(zone(&stage, &home).await, ("Europe/Berlin".into(), false));

    // Sam travels. Looking at something on the phone is not enough, and neither
    // is a screen that says by itself that it is still open.
    let phone = at(&sam, EAST);
    assert_eq!(zone(&stage, &phone).await.0, "Europe/Berlin");
    let screen = json!({ "ref": "/list", "screen": "1" });
    stage.ok(&phone, "arrive", screen).await;
    assert_eq!(zone(&stage, &phone).await.0, "Europe/Berlin");
    let add = json!({ "ref": "/list", "action": "add", "input": { "title": "a" } });
    stage.ok(&phone, "call", add.clone()).await;
    assert_eq!(zone(&stage, &sam).await, (EAST.into(), false));

    // Nobody else moves it: not an AI, not a script, not Dana as Sam.
    let ai = stage.connected(&sam, None, "write", None).await;
    let script = json!({ "name": "Script", "kind": "key", "level": "write" });
    let script = stage.ok(&sam, "connect", script).await["key"].clone();
    let script = stage
        .tree
        .enter(script.as_str().unwrap(), None)
        .await
        .unwrap();
    let (_, key) = stage.tree.admit(&stage.dana.user, browser()).await.unwrap();
    let as_sam = stage.tree.enter(&key, Some("sam")).await.unwrap();
    for (who, caller) in [("an AI", ai), ("a script", script), ("Dana", as_sam)] {
        stage.ok(&at(&caller, WEST), "call", add.clone()).await;
        assert_eq!(zone(&stage, &sam).await.0, EAST, "{who} moved it");
        // For what they do themselves, their own counts.
        let here = today(&stage, &at(&caller, WEST)).await;
        assert_eq!(here, "2026-12-24 05:00", "{who}");
        assert_eq!(today(&stage, &caller).await, "2026-12-25 06:00", "{who}");
        // And they do not choose one for Sam.
        let set = json!({ "zone": WEST });
        let no = stage.run(&caller, "set_avatar", set).await;
        assert_eq!(
            no,
            Err(Error::NoAccess {
                needs: Level::Admin
            }),
            "{who}"
        );
    }
    let stage = stage.again();
    assert_eq!(zone(&stage, &sam).await.0, EAST);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_zone_that_was_chosen_stays() {
    let (stage, sam) = list().await;
    let home = at(&sam, "Europe/Berlin");
    let set = |zone: &str| json!({ "zone": zone });
    stage.ok(&home, "set_avatar", set("america/new_york")).await;
    assert_eq!(zone(&stage, &home).await, ("America/New_York".into(), true));
    let add = json!({ "ref": "/list", "action": "add", "input": { "title": "a" } });
    stage.ok(&home, "call", add).await;
    assert_eq!(zone(&stage, &home).await, ("America/New_York".into(), true));
    // What Sam does by hand still goes by the device.
    assert_eq!(today(&stage, &home).await, "2026-12-24 17:00");
    assert_eq!(today(&stage, &sam).await, "2026-12-24 11:00");

    for wrong in ["Mars/Base", "+01:00", "Berlin"] {
        let answer = stage.run(&home, "set_avatar", set(wrong)).await;
        let named = matches!(&answer, Err(Error::BadInput { field, .. }) if field == "zone");
        assert!(named, "{wrong}: {answer:?}");
    }
    // Whoever manages users corrects a name, and does not say where Sam lives.
    let other = json!({ "user": "sam", "zone": "UTC" });
    let no = stage.run(&stage.dana, "set_avatar", other).await;
    assert_eq!(
        no,
        Err(Error::NoAccess {
            needs: Level::Admin
        })
    );

    // Taken back, it follows the device again, starting with this one.
    stage.ok(&home, "set_avatar", set("")).await;
    assert_eq!(zone(&stage, &home).await, ("Europe/Berlin".into(), false));
}

/// A reminder that Sam asked for on the phone comes while the phone is off. Then
/// the account says what day it is.
#[tokio::test(flavor = "multi_thread")]
async fn what_happens_later_goes_by_the_account() {
    let (stage, sam) = list().await;
    wait_until(&stage, "2027-03-27T12:00Z");
    let when: jiff::Timestamp = "2027-03-28T01:00Z".parse().unwrap();
    let later = json!({ "runner": "today", "at": when.as_millisecond(), "mine": true });
    let ask = json!({ "ref": "/list", "action": "later", "input": later });
    stage.ok(&at(&sam, "Europe/Berlin"), "call", ask).await;
    wait_until(&stage, "2027-03-28T01:00Z");
    stage.tree.tend_once().await.unwrap();
    let query = json!({ "ref": "/list", "query": { "kind": "thing" } });
    let all: Value = stage.ok(&stage.dana, "query", query).await;
    assert_eq!(all["items"][0]["fields"]["title"], "2027-03-28 03:00");
}
