//! Terminals of a real computer, and who may do what with them.
#![cfg(unix)]

mod stage;

use nbk_core::Error;
use nbk_dial::Session;
use nbk_driver::{Value, json};
use nbk_link::Piece;
use stage::{PATIENCE, Stage, soon};
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::time::timeout;

const SETTINGS: &str = r#"
[terminal]
to = ["sam", "dana"]
full = ["sam", "dana"]
shell = "/bin/sh"
"#;

fn shell() -> Value {
    json!({ "shell": { "size": { "rows": 24, "cols": 80 } } })
}

fn again(id: &str) -> Value {
    json!({ "again": { "id": id, "size": { "rows": 24, "cols": 80 } } })
}

fn id_of(it: &Session) -> String {
    it.ready["open"]["id"].as_str().unwrap().to_owned()
}

async fn types(it: &Session, text: &str) {
    let bytes = text.as_bytes().to_vec().into();
    it.to.send(Piece::Bytes(bytes)).await.unwrap();
}

/// Reads until something was printed, or until it is over. Gives everything.
async fn sees(it: &mut Session, what: &str) -> String {
    let mut text = String::new();
    let reading = async {
        while !text.contains(what) {
            match it.from.recv().await {
                Some(Ok(Piece::Bytes(bytes))) => text += &String::from_utf8_lossy(&bytes),
                Some(Ok(Piece::Note(note))) => text += &note.to_string(),
                Some(Ok(Piece::End)) => {}
                Some(Err(why)) => text += &format!("<{why}>"),
                None => {
                    text += "<gone>";
                    return;
                }
            }
        }
    };
    if timeout(PATIENCE, reading).await.is_err() {
        panic!("never {what:?}, only {text:?}");
    }
    text
}

fn lives(pid: &str) -> bool {
    let mut ps = std::process::Command::new("ps");
    let ps = ps.args(["-o", "stat=", "-p", pid.trim()]).output().unwrap();
    let said = String::from_utf8_lossy(&ps.stdout).into_owned();
    !said.trim().is_empty() && !said.trim().starts_with('Z')
}

async fn read(file: &Path) -> String {
    let read = || std::fs::read_to_string(file).unwrap_or_default();
    soon(async || read().ends_with('\n')).await;
    read()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_goes_on_while_nobody_looks_and_ends_with_the_access() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("sam", "write").await;
    let mut computer = stage.computer(SETTINGS).await;
    let at = computer.at.clone();
    let file = stage.path("pid");

    let mut it = stage.open(&sam, &at, shell()).await.unwrap();
    let id = id_of(&it);
    let work = format!(
        "printf '\\033]0;tide\\007'; X=kept; sh -c 'echo $$ > {}; sleep 600' &\necho one-$X\n",
        file.display()
    );
    types(&it, &work).await;
    sees(&mut it, "one-kept").await;
    let pid = read(&file).await;
    let list = async || stage.ok(&sam, "terminals", json!({ "ref": at })).await;
    let now = list().await;
    assert_eq!(
        (&now[0]["id"], &now[0]["title"], &now[0]["looking"]),
        (&json!(id), &json!("tide"), &json!(true))
    );
    // Nobody else reads what Sam has open, not even an Admin.
    assert_eq!(
        stage
            .ok(&stage.dana, "terminals", json!({ "ref": at }))
            .await,
        json!([])
    );

    // The phone is gone. It says so to nobody.
    drop(it);
    soon(async || list().await[0]["looking"] == false).await;
    // And now the computer as well, for a while.
    computer.hang_up();
    stage.is_here(&computer, false).await;
    stage.connect(&mut computer).await;
    // Somebody holds it again, without anybody having come back.
    let uses = async || stage.ok(&sam, "programs", json!({ "ref": at })).await[0]["uses"].clone();
    soon(async || uses().await[0]["what"] == "terminal").await;
    assert!(lives(&pid));

    // From another device, with everything that was on it.
    let phone = stage.device(&sam).await;
    let mut it = stage.open(&phone, &at, again(&id)).await.unwrap();
    types(&it, "echo two-$X\n").await;
    assert!(sees(&mut it, "two-kept").await.contains("one-kept"));
    assert_eq!(list().await.as_array().unwrap().len(), 1);
    // Not for others, whatever they know.
    let not = stage.open(&stage.dana, &at, again(&id)).await;
    assert!(not.unwrap_err().to_string().contains("not there any more"));

    // Nobody looks, and Sam loses it. All of it ends.
    drop(it);
    soon(async || list().await[0]["looking"] == false).await;
    stage.unshare("sam").await;
    let since = Instant::now();
    soon(async || !lives(&pid)).await;
    assert!(since.elapsed() < Duration::from_secs(20));
    stage.share("sam", "write").await;
    assert!(stage.open(&sam, &at, again(&id)).await.is_err());
    soon(async || list().await == json!([])).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_device_takes_it_and_somebody_can_end_it() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("sam", "write").await;
    let computer = stage.computer(SETTINGS).await;
    let at = &computer.at;
    let mut one = stage.open(&sam, at, shell()).await.unwrap();
    let id = id_of(&one);
    let phone = stage.device(&sam).await;
    let mut other = stage.open(&phone, at, again(&id)).await.unwrap();
    assert!(sees(&mut one, "<gone>").await.contains("taken"));
    types(&other, "echo still-$((1 + 1))\n").await;
    sees(&mut other, "still-2").await;
    let list = stage.ok(&sam, "terminals", json!({ "ref": at })).await;
    assert_eq!(
        (list.as_array().unwrap().len(), &list[0]["looking"]),
        (1, &json!(true))
    );

    let end = json!({ "ref": at, "id": list[0]["use"] });
    stage.ok(&stage.dana, "end_use", end).await;
    assert!(sees(&mut other, "<gone>").await.contains("Dana ended it"));
    assert!(stage.open(&sam, at, again(&id)).await.is_err());
    // Nobody hides a terminal from the list by saying that nobody looks.
    let mut hidden = again(&id);
    hidden["again"]["away"] = true.into();
    let hidden = stage.open(&sam, at, hidden).await;
    assert!(matches!(hidden, Err(Error::BadInput { .. })));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_runs_once_and_says_what_it_printed() {
    let stage = Stage::new().await;
    let (sam, lee, kim) = (
        stage.person("Sam").await,
        stage.person("Lee").await,
        stage.person("Kim").await,
    );
    stage.share("sam", "write").await;
    stage.share("lee", "write").await;
    stage.share("kim", "read").await;
    let computer = stage.computer(SETTINGS).await;
    let at = &computer.at;
    let file = stage.path("ran");
    let run = format!(
        "echo x >> {}; tr a-z A-Z; echo no >&2; exit 4",
        file.display()
    );
    let ask = json!({ "ref": at, "run": run, "input": "fish" });
    // Sent twice at the same moment, and once more later.
    let once = async || {
        stage
            .run_as(&sam, "run_command", ask.clone(), Some("r1"))
            .await
    };
    let (one, two) = tokio::join!(once(), once());
    let want = json!({ "code": 4, "out": "FISH", "errors": "no\n", "cut": false, "why": null });
    assert_eq!((one.unwrap(), two.unwrap()), (want.clone(), want.clone()));
    assert_eq!(once().await.unwrap(), want);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "x\n");
    // After a while nobody asks a second time.
    stage.wait(11 * 60 * 1000);
    once().await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "x\nx\n");

    // It takes too long, and ends.
    let pid = stage.path("pid");
    let long = format!("echo $$ > {}; echo begun; sleep 600", pid.display());
    let long = json!({ "ref": at, "run": long, "seconds": 2 });
    let ran = stage.ok(&sam, "run_command", long).await;
    assert_eq!(
        (&ran["code"], &ran["out"]),
        (&json!(null), &json!("begun\n"))
    );
    assert!(
        ran["why"]
            .as_str()
            .unwrap()
            .contains("longer than 2 seconds")
    );
    let pid = read(&pid).await;
    soon(async || !lives(&pid)).await;

    // The organization lets Lee, and the computer does not. Kim may only look.
    let ask = json!({ "ref": at, "run": "echo secret" });
    let not = stage
        .run(&lee, "run_command", ask.clone())
        .await
        .unwrap_err();
    assert!(
        not.to_string().contains("does not give terminal to lee"),
        "{not}"
    );
    for (op, input) in [("run_command", ask), ("terminals", json!({ "ref": at }))] {
        let not = stage.run(&kim, op, input).await.unwrap_err();
        assert!(matches!(not, Error::NoAccess { .. }), "{op}: {not}");
    }
    assert!(matches!(
        stage.open(&kim, at, shell()).await.unwrap_err(),
        Error::NoAccess { .. }
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_loses_access_does_not_get_the_answer_of_a_command() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("sam", "write").await;
    let computer = stage.computer(SETTINGS).await;
    let file = stage.path("pid");
    let run = format!("echo secret; echo $$ > {}; sleep 600", file.display());
    let ask = json!({ "ref": computer.at, "run": run });
    let running = stage.run_as(&sam, "run_command", ask.clone(), Some("r1"));
    let taking = async {
        let pid = read(&file).await;
        stage.unshare("sam").await;
        soon(async || !lives(&pid)).await;
    };
    let (ran, ()) = tokio::join!(running, taking);
    let ran = ran.unwrap_err().to_string();
    assert!(ran.contains("access was taken away"), "{ran}");
    // Also not by asking for the same once more.
    let again = stage.run_as(&sam, "run_command", ask, Some("r1")).await;
    assert!(matches!(
        again,
        Err(Error::NotFound { .. } | Error::NoAccess { .. })
    ));
}

/// Whoever wrote the settings of a computer wins, also over an Admin. An Admin who
/// acts as somebody is not them, and the computer could not know.
#[tokio::test(flavor = "multi_thread")]
async fn an_admin_who_acts_as_somebody_does_not_get_their_terminal() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("sam", "write").await;
    let only_sam = "[terminal]\nto = [\"sam\"]\nfull = [\"sam\"]\nshell = \"/bin/sh\"\n";
    let computer = stage.computer(only_sam).await;
    let at = &computer.at;
    let mut it = stage.open(&sam, at, shell()).await.unwrap();
    types(&it, "echo secret-$((1 + 1))\n").await;
    sees(&mut it, "secret-2").await;
    let id = id_of(&it);

    let acting = nbk_core::Caller {
        user: sam.user.clone(),
        really: Some(stage.dana.user.clone()),
        ..stage.dana.clone()
    };
    // It is Dana who acts as Sam, and otherwise that works.
    stage.ok(&acting, "get", json!({ "ref": at })).await;
    for ask in [shell(), again(&id), json!({ "run": { "run": "id" } })] {
        let not = stage.open(&acting, at, ask).await.unwrap_err();
        assert!(matches!(not, Error::Refused { .. }), "{not}");
    }
    let run = json!({ "ref": at, "run": "echo hello" });
    for (op, ask) in [("run_command", run), ("terminals", json!({ "ref": at }))] {
        let not = stage.run(&acting, op, ask).await.unwrap_err();
        assert!(matches!(not, Error::Refused { .. }), "{op}: {not}");
    }
    // Sam noticed nothing.
    types(&it, "echo still-$((1 + 1))\n").await;
    assert!(!sees(&mut it, "still-2").await.contains("taken"));
}

/// An ID for a request belongs to what it asked for. The same one for another
/// computer is another request.
#[tokio::test(flavor = "multi_thread")]
async fn the_answer_of_one_computer_is_not_given_for_another() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("sam", "write").await;
    let computer = stage.computer(SETTINGS).await;
    let ask = json!({ "ref": computer.at, "run": "echo from-the-first" });
    let ran = stage.run_as(&sam, "run_command", ask, Some("r1")).await;
    assert_eq!(ran.unwrap()["out"], "from-the-first\n");
    let new = json!({ "in": "/work", "name": "another", "kind": "computer" });
    let other = stage.ok(&stage.dana, "create", new).await["entry"]["ref"].clone();
    let ask = json!({ "ref": other, "run": "echo from-the-second" });
    let not = stage.run_as(&sam, "run_command", ask, Some("r1")).await;
    assert!(matches!(not, Err(Error::Unavailable { .. })), "{not:?}");
}
