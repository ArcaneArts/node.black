//! Who decides where backups go. A copy of everything goes there.

use crate::stage::Stage;
use nbk_core::op::AddBackup;
use nbk_core::{Backups, Error, Result};
use nbk_driver::json;
use nbk_tree::Safekeeping;
use std::sync::{Arc, Mutex};

/// Writes down what it was asked for.
#[derive(Default)]
struct Keeps(Mutex<Vec<String>>);

impl Safekeeping for Keeps {
    fn backups(&self) -> std::result::Result<Backups, String> {
        Ok(Backups {
            key_saved: true,
            key_at: "/srv/key".into(),
            key_apart: false,
            encrypting: false,
            places: vec![],
            troubles: vec![],
        })
    }
    fn make_one(&self) -> std::result::Result<(), String> {
        Ok(())
    }
    fn add(&self, place: AddBackup) -> Result<()> {
        // As it would end up in a log, if somebody wrote it there.
        self.0.lock().unwrap().push(format!("{place:?}"));
        Ok(())
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.0.lock().unwrap().push(format!("not {path}"));
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn where_backups_go_takes_an_admin_who_is_there() {
    let stage = Stage::new().await;
    let keeps = Arc::new(Keeps::default());
    stage.tree.is_kept_by(keeps.clone()).unwrap();
    let sam = stage.person("Sam").await;
    stage.share("/", "sam", "write").await;
    let place = json!({
        "way": "s3", "server": "https://s3.example.org", "folder": "harbor",
        "user": "KEY", "password": "hunter22 of course",
    });
    let all = [
        ("add_backup", place),
        (
            "remove_backup",
            json!({ "path": "s3://s3.example.org/harbor" }),
        ),
    ];
    let ai = stage.ai(&stage.dana, None).await;
    let script = stage.key(&stage.dana, "admin", None).await;
    for (op, input) in &all {
        let e = stage.run(&sam, op, input.clone()).await;
        assert!(matches!(e, Err(Error::NoAccess { .. })), "{e:?}");
        // A text can talk an AI into much, and a key can be stolen.
        for who in [&ai, &script] {
            let e = stage.run(who, op, input.clone()).await;
            assert_eq!(e, Err(Error::Prove));
        }
    }
    assert_eq!(*keeps.0.lock().unwrap(), Vec::<String>::new());
    // They cannot even see where they go. An AI of an Admin can.
    let e = stage.run(&sam, "get_backups", json!({})).await;
    assert!(matches!(e, Err(Error::NoAccess { .. })), "{e:?}");
    stage.ok(&ai, "get_backups", json!({})).await;

    for (op, input) in all {
        let said = stage.ok(&stage.dana, op, input).await;
        assert!(!said.to_string().contains("hunter22"));
    }
    let heard = keeps.0.lock().unwrap().join("\n");
    assert!(heard.contains("harbor") && heard.contains("not s3://"));
    assert!(!heard.contains("hunter22"), "{heard}");
}
