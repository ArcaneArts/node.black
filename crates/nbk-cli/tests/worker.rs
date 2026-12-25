//! The real server and real computers, as programs of their own on this one.

mod working;

use serde_json::json;
use working::{Computer, House};

#[test]
fn a_computer_joins_comes_back_and_is_cut_off() {
    let house = House::new();
    let (at, code) = house.computer("workshop");
    let folder = tempfile::tempdir().unwrap();
    let computer = Computer::join(&house, folder.path(), &code);
    house.soon(&at, |it| it["here"] == true);

    // What it is, and what it gives, came with it.
    let record = json!({ "ref": format!("{at}#about/it") });
    let about = || house.ok("get_record", &record)["record"]["fields"].clone();
    working::soon(|| about()["gives"]["to"]["terminal"] == json!(["sam-reed"]));
    assert_eq!(about()["system"], std::env::consts::OS);

    // Killed in the middle, it is gone, and it needs no code to come back.
    drop(computer);
    house.soon(&at, |it| it["here"] == false && it["joined"] == true);
    let computer = Computer::run(folder.path());
    house.soon(&at, |it| it["here"] == true);

    // Somebody else with the same code is late.
    let other = tempfile::tempdir().unwrap();
    let late = Computer::try_join(&house, other.path(), &code);
    assert!(late.contains("does not work"), "{late}");
    // The same folder twice is one too many.
    let twice = Computer::try_join(&house, folder.path(), &code);
    assert!(twice.contains("running already"), "{twice}");

    house.ok("cut_off", &json!({ "ref": at }));
    house.soon(&at, |it| it["here"] == false && it["joined"] == false);
    computer.hear("nobody knows this program here any more");
}
