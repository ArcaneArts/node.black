//! The files of a real computer, with the commands that work on the whole tree.

use crate::working::{Computer, House};
use serde_json::json;
use std::fs;

#[test]
fn the_usual_commands_work_on_a_computer() {
    let house = House::new();
    let (at, code) = house.computer("workshop");
    let top = tempfile::tempdir().unwrap();
    let (home, worker, here) = (
        top.path().join("sam"),
        top.path().join("sam/apps/worker"),
        top.path().join("here"),
    );
    for folder in [
        &home.join("notes/deep"),
        &worker,
        &here,
        &top.path().join("data"),
    ] {
        fs::create_dir_all(folder).unwrap();
    }
    fs::write(home.join("notes/a.md"), "hello\n").unwrap();
    fs::write(home.join("notes/deep/b.txt"), "deep").unwrap();
    let settings = format!("[files]\nto = [\"sam-reed\"]\nfolders = [{home:?}]\n");
    fs::write(worker.join("settings.toml"), settings).unwrap();
    // The trash of this one is a folder of the test, on Linux.
    let data = top.path().join("data").display().to_string();
    let _computer = Computer::join_with(&house, &worker, &code, ("XDG_DATA_HOME", &data));
    house.soon(&at, |it| it["here"] == true);
    #[track_caller]
    fn nbk(house: &House, args: &[&str]) -> String {
        let (said, code) = house.nbk(args, &[]);
        assert_eq!(code, 0, "{args:?}: {said}");
        said
    }

    let said = nbk(&house, &["ls", "/workshop/sam"]);
    assert!(said.contains("notes/") && said.contains("apps/"), "{said}");
    assert_eq!(nbk(&house, &["cat", "/workshop/sam/notes/a.md"]), "hello\n");
    // The folder of the program is not there, by any name.
    let said = nbk(&house, &["ls", "/workshop/sam/apps"]);
    assert!(!said.contains("worker"), "{said}");
    let (_, code) = house.nbk(&["cat", "/workshop/sam/apps/worker/key"], &[]);
    assert_ne!(code, 0);

    let large: Vec<u8> = (0..9_000_000_u32).map(|n| (n / 7) as u8).collect();
    let file = here.join("large.bin");
    fs::write(&file, &large).unwrap();
    let file = file.display().to_string();
    nbk(&house, &["put", &file, "/workshop/sam/notes"]);
    assert!(fs::read(home.join("notes/large.bin")).unwrap() == large);
    let back = here.join("back.bin").display().to_string();
    nbk(&house, &["get", "/workshop/sam/notes/large.bin", &back]);
    assert!(fs::read(&back).unwrap() == large);
    nbk(&house, &["mkdir", "/workshop/sam/new"]);
    nbk(
        &house,
        &["mv", "/workshop/sam/notes/large.bin", "/workshop/sam/new"],
    );
    assert!(home.join("new/large.bin").exists());

    // Between the computer and the tree, folders too.
    house.ok(
        "create",
        &json!({ "in": "/", "name": "harbor", "kind": "folder" }),
    );
    nbk(&house, &["cp", "/workshop/sam/notes", "/harbor"]);
    assert_eq!(nbk(&house, &["cat", "/harbor/notes/deep/b.txt"]), "deep");
    nbk(&house, &["cp", "/harbor/notes", "/workshop/sam/new"]);
    assert_eq!(fs::read(home.join("new/notes/a.md")).unwrap(), b"hello\n");
    let (said, code) = house.nbk(&["mv", "/harbor/notes", "/workshop/sam"], &[]);
    assert!(code != 0 && said.contains("Copy it"), "{said}");

    // On a Mac this would end up in the trash of whoever runs the test.
    if cfg!(target_os = "linux") {
        nbk(&house, &["rm", "/workshop/sam/new"]);
        assert!(!home.join("new").exists());
        assert!(top.path().join("data/Trash/files/new/large.bin").exists());
    }
    // What happened is on the computer, for whoever owns it.
    let log = fs::read_to_string(worker.join("log.jsonl")).unwrap();
    assert!(log.contains("sam/new/large.bin"), "{log}");
}

/// A file on a computer has the same ways in as everything else. None of them leads out of
/// the folder that is given.
#[test]
fn no_way_in_leads_out_of_a_folder() {
    let house = House::new();
    let (at, code) = house.computer("workshop");
    let top = tempfile::tempdir().unwrap();
    let (home, worker) = (top.path().join("sam"), top.path().join("sam/apps/worker"));
    fs::create_dir_all(&worker).unwrap();
    fs::write(home.join("near"), "near").unwrap();
    fs::write(top.path().join("far"), "sesame").unwrap();
    std::os::unix::fs::symlink("../far", home.join("link")).unwrap();
    let settings = format!("[files]\nto = [\"sam-reed\"]\nfolders = [{home:?}]\n");
    fs::write(worker.join("settings.toml"), settings).unwrap();
    let _computer = Computer::join(&house, &worker, &code);
    house.soon(&at, |it| it["here"] == true);
    let sesame = |said: &str| said.contains("sesame") || said.contains("server_key");

    let ai = json!({ "name": "Claude", "kind": "ai", "level": "write" });
    let ai = house.ok("connect", &ai)["key"].as_str().unwrap().to_owned();
    let mcp = |name: &str, given: serde_json::Value| {
        let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": given } });
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .new_agent();
        let mut said = agent
            .post(format!("{}/mcp", house.address))
            .header("authorization", format!("Bearer {ai}"))
            .header("accept", "application/json, text/event-stream")
            .send_json(&call)
            .unwrap();
        said.body_mut().read_to_string().unwrap()
    };
    // Otherwise the rest of this shows nothing.
    let near = json!({ "ref": "/workshop/sam/near" });
    assert_eq!(house.ok("read", &near)["text"], "near");
    let said = mcp("node_read", near);
    assert!(said.contains("near"), "{said}");
    assert_eq!(house.nbk(&["cat", "/workshop/sam/near"], &[]).0, "near");
    for out in [
        "sam/../far",
        "sam/%2e%2e/far",
        "sam/..%2ffar",
        "sam/link",
        "sam/link/",
        "far",
        "../far",
        "sam/apps/worker/key",
        "sam/apps/Worker/key",
        "sam/apps/./worker/key",
        "sam/apps/worker/settings.toml",
    ] {
        let path = format!("/workshop/{out}");
        for ask in [
            json!({ "ref": path }),
            json!({ "ref": format!("{at}/{out}") }),
        ] {
            let said = house.try_to("read", &ask);
            assert!(said.is_err(), "{ask}: {said:?}");
            let said = format!("{said:?}{}", mcp("node_read", ask.clone()));
            assert!(!sesame(&said), "{ask}: {said}");
        }
        let (said, code) = house.nbk(&["cat", &path], &[]);
        assert!(code != 0 && !sesame(&said), "{path}: {said}");
        // It may become a new file in the folder, and nothing else.
        let said = mcp("node_write", json!({ "ref": path, "text": "x" }));
        assert!(!sesame(&said), "{said}");
    }
    assert_eq!(
        fs::read_to_string(top.path().join("far")).unwrap(),
        "sesame"
    );
    assert_eq!(fs::read_dir(top.path()).unwrap().count(), 2);
    let settings = fs::read_to_string(worker.join("settings.toml")).unwrap();
    assert!(settings.starts_with("[files]"), "{settings}");
}
