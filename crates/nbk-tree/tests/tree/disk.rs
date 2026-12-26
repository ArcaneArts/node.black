//! The folder with everything in it goes away while people work, and comes back. A
//! cable that is pulled looks like that, apart from what the store tries with a real
//! disk (`gone.rs` there).

use crate::stage::*;
use nbk_core::Error;
use nbk_driver::json;
use std::time::Duration;

/// What everybody hears who asks for something that needs the disk.
fn not_answering() -> Error {
    Error::Unavailable {
        what: "the disk of this server".into(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn everybody_hears_that_the_disk_is_gone_and_the_log_once() {
    let stage = Stage::new().await;
    let new = |name: &str| json!({ "in": "/", "name": name, "kind": "list" });
    stage
        .run(&stage.dana, "create", new("before"))
        .await
        .unwrap();
    let (here, away) = (stage.path().to_owned(), stage.path().with_extension("away"));
    let tree = stage.tree.clone();
    let tending = tokio::spawn(async move { tree.tend().await });

    std::fs::rename(&here, &away).unwrap();
    for n in 0..20 {
        let late = stage
            .run(&stage.dana, "create", new(&format!("late {n}")))
            .await;
        assert_eq!(late.unwrap_err(), not_answering());
    }
    assert!(stage.tree.is_the_disk_gone());
    // It goes on trying by itself, and says nothing more.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let said = stage.trouble.lock().unwrap().clone();
    assert_eq!(said.len(), 1, "{said:#?}");
    assert!(said[0].contains("the disk with this organization is gone"));
    assert!(said[0].contains("Nothing can be saved"), "{said:?}");

    // The very same files are there again, so nothing has to be opened anew.
    std::fs::rename(&away, &here).unwrap();
    let back = async {
        while stage.tree.is_the_disk_gone() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let waited = tokio::time::timeout(Duration::from_secs(20), back).await;
    waited.expect("nobody noticed that it is back");
    stage
        .run(&stage.dana, "create", new("after"))
        .await
        .unwrap();
    let list = stage
        .run(&stage.dana, "list", json!({ "ref": "/" }))
        .await
        .unwrap();
    let names = list["items"].as_array().unwrap().iter();
    let names: Vec<_> = names.map(|it| it["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"before") && names.contains(&"after"));
    assert!(
        !names.iter().any(|name| name.starts_with("late")),
        "{names:?}"
    );
    let said = stage.trouble.lock().unwrap().clone();
    assert_eq!(said.len(), 2, "{said:#?}");
    assert!(said[1].contains("is back"), "{said:?}");
    tending.abort();
}

/// The files that are there now are others. Then only opening them helps, and
/// whoever runs the tree hears that.
#[tokio::test(flavor = "multi_thread")]
async fn what_came_back_as_something_else_has_to_be_opened_again() {
    let stage = Stage::new().await;
    let (here, away) = (stage.path().to_owned(), stage.path().with_extension("away"));
    let tree = stage.tree.clone();
    let tending = tokio::spawn(async move { tree.tend().await });
    std::fs::rename(&here, &away).unwrap();
    let new = json!({ "in": "/", "name": "late", "kind": "list" });
    let late = stage.run(&stage.dana, "create", new).await;
    assert_eq!(late.unwrap_err(), not_answering());
    // Not yet, for as long as nothing is there.
    let back = tokio::time::timeout(
        Duration::from_millis(1500),
        stage.tree.until_the_disk_is_back(),
    );
    assert!(back.await.is_err());
    std::fs::create_dir(&here).unwrap();
    std::fs::copy(away.join("org.db"), here.join("org.db")).unwrap();
    let back = stage.tree.until_the_disk_is_back();
    let back = tokio::time::timeout(Duration::from_secs(20), back).await;
    back.expect("nobody noticed that it is back");
    // Until then nothing is saved in either.
    let new = json!({ "in": "/", "name": "later", "kind": "list" });
    let later = stage.run(&stage.dana, "create", new).await;
    assert_eq!(later.unwrap_err(), not_answering());
    tending.abort();
    std::fs::remove_dir_all(&here).unwrap();
    std::fs::rename(&away, &here).unwrap();
}
