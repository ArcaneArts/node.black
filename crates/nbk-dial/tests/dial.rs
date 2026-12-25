//! Programs that dial in to a real tree: good ones, and ones that lie.

mod stage;

use nbk_core::{Error, Level};
use nbk_driver::json;
use nbk_link::words::{Facts, Gives, Hello, Told, what};
use nbk_link::{Code, Error as Line, Heard, Link, Pair, Piece, Pipe, Public, Side, shake};
use stage::Stage;
use std::time::Duration;
use tokio::sync::mpsc::Receiver;
use tokio::time::timeout;

/// A program that behaves, unless a test says otherwise.
struct Program {
    key: Pair,
    server: Public,
    link: Link,
    heard: Receiver<Heard>,
}

fn hello() -> Hello {
    Hello {
        program: "0.0.0".into(),
        facts: Facts {
            host: "workshop".into(),
            system: "linux".into(),
            processor: "arm64".into(),
            cores: 8,
            memory: 16 << 30,
            containers: "docker 27.4.0".into(),
            ..Facts::default()
        },
        gives: Gives {
            cores: 4,
            tags: vec!["Office".into()],
            ..Gives::default()
        },
        jobs: vec![],
    }
}

fn dial(stage: &Stage) -> Pipe {
    let (here, there) = Pipe::pair();
    let dials = stage.dials.clone();
    tokio::spawn(async move { dials.came(there, || {}).await });
    here
}

impl Program {
    async fn join(stage: &Stage, code: &str) -> Result<Self, Line> {
        let key = Pair::new()?;
        let code = Code::parse(code).unwrap();
        let shaken = shake::join(dial(stage), &key, &code).await?;
        let server = shaken.them;
        Self::go_on(shaken, key, server).await
    }

    async fn back(stage: &Stage, key: &Pair, server: Public) -> Result<Self, Line> {
        let shaken = shake::come_back(dial(stage), key, &server).await?;
        Self::go_on(shaken, key.clone(), server).await
    }

    async fn go_on(shaken: nbk_link::Shaken, key: Pair, server: Public) -> Result<Self, Line> {
        let (link, mut heard) = nbk_link::link::start(shaken, Side::Computer, 16);
        link.say(&hello()).await?;
        match heard.recv().await {
            Some(Heard::Said(said)) => {
                let told: Told = serde_json::from_value(said).unwrap();
                let Told::Welcome { name, .. } = told;
                assert_eq!(name, "workshop");
            }
            Some(other) => panic!("{other:?}"),
            None => return Err(link.over().await),
        }
        Ok(Self {
            key,
            server,
            link,
            heard,
        })
    }

    /// Says yes to the next thing somebody wants.
    async fn accept(&mut self) -> (nbk_link::words::Open, nbk_link::Stream) {
        let Some(Heard::Opened(open, stream)) = self.heard.recv().await else {
            panic!("nobody wants anything");
        };
        stream.out.note(&json!({ "yes": true })).await.unwrap();
        (open, stream)
    }
}

async fn code(stage: &Stage, at: &str) -> String {
    let made = stage
        .ok(&stage.dana, "join_code", json!({ "ref": at }))
        .await;
    made["code"].as_str().unwrap().to_owned()
}

/// Waits until something is so. What a program says takes a moment to arrive.
async fn soon(what: impl AsyncFn() -> bool) {
    for _ in 0..100 {
        if what().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("it never happened");
}

async fn joined(stage: &Stage) -> (String, Program) {
    let at = stage.make("/work", "workshop", "computer").await;
    let program = Program::join(stage, &code(stage, &at).await).await.unwrap();
    (at, program)
}

#[tokio::test(flavor = "multi_thread")]
async fn it_joins_once_and_comes_back_with_its_key() {
    let stage = Stage::new().await;
    let at = stage.make("/work", "workshop", "computer").await;
    let code = code(&stage, &at).await;
    let program = Program::join(&stage, &code).await.unwrap();

    let one = async || {
        stage
            .ok(&stage.dana, "programs", json!({ "ref": at }))
            .await
    };
    soon(async || one().await[0]["here"] == true).await;
    let record = json!({ "ref": format!("{at}#about/it") });
    let about = async || {
        stage.ok(&stage.dana, "get_record", record.clone()).await["record"]["fields"].clone()
    };
    soon(async || about().await["system"] == "linux").await;
    let about = about().await;
    assert_eq!(
        about["own"],
        json!(["arm64", "containers", "docker", "linux", "office"])
    );
    assert_eq!(about["joined_by"], stage.dana.user.as_str());
    assert_eq!(about["key"], program.key.public().short());

    // The same code again, from somebody who saw it.
    let again = Program::join(&stage, &code).await;
    assert!(matches!(again.err(), Some(Line::Bye(_))));

    let (key, server) = (program.key.clone(), program.server);
    drop(program);
    soon(async || one().await[0]["here"] == false).await;
    assert_eq!(one().await[0]["joined"], true);
    let _back = Program::back(&stage, &key, server).await.unwrap();
    soon(async || one().await[0]["here"] == true).await;

    // Somebody else with a key of their own is nobody.
    let other = Program::back(&stage, &Pair::new().unwrap(), server).await;
    assert!(matches!(other.err(), Some(Line::Bye(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_code_ends_after_a_while_and_with_the_access_of_whoever_made_it() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let at = stage.make("/work", "workshop", "computer").await;
    let old = code(&stage, &at).await;
    stage.wait(16 * 60 * 1000);
    assert!(Program::join(&stage, &old).await.is_err());

    let sams = stage.ok(&sam, "join_code", json!({ "ref": at })).await;
    stage.unshare("/work", "sam").await;
    let sams = sams["code"].as_str().unwrap();
    assert!(Program::join(&stage, sams).await.is_err());
    let now = stage
        .ok(&stage.dana, "programs", json!({ "ref": at }))
        .await;
    assert_eq!(now[0]["joined"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_one_takes_the_place_of_the_old_one() {
    let stage = Stage::new().await;
    let (at, old) = joined(&stage).await;
    let _new = Program::join(&stage, &code(&stage, &at).await)
        .await
        .unwrap();
    assert!(matches!(old.link.over().await, Line::Bye(_)));
    let back = Program::back(&stage, &old.key, old.server).await;
    assert!(matches!(back.err(), Some(Line::Bye(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn read_sees_it_and_write_uses_it() {
    let stage = Stage::new().await;
    let (sam, lee, kim) = (
        stage.person("Sam").await,
        stage.person("Lee").await,
        stage.person("Kim").await,
    );
    stage.share("/work", "sam", "write").await;
    stage.share("/work", "lee", "read").await;
    let (at, mut program) = joined(&stage).await;
    let node = at.parse().unwrap();

    let open = |who| {
        stage
            .dials
            .open_to(who, &node, what::TERMINAL, json!({ "rows": 24 }))
    };
    for who in [&lee, &kim] {
        let no = open(who).await;
        assert!(matches!(no, Err(Error::NoAccess { .. })), "{no:?}");
    }
    let (session, (asked, mut stream)) = tokio::join!(open(&sam), program.accept());
    let mut session = session.unwrap();
    assert_eq!((&*asked.who.handle, &*asked.who.name), ("sam", "Sam"));
    assert_eq!(asked.ask, json!({ "rows": 24 }));

    // Both ways, in order.
    session.to.send(Piece::Bytes("ls\n".into())).await.unwrap();
    session
        .to
        .send(Piece::Note(json!({ "rows": 50 })))
        .await
        .unwrap();
    assert_eq!(stream.into.next().await, Ok(Piece::Bytes("ls\n".into())));
    assert_eq!(
        stream.into.next().await,
        Ok(Piece::Note(json!({ "rows": 50 })))
    );
    stream.out.send(b"notes.md\n").await.unwrap();
    let back = session.from.recv().await;
    assert_eq!(back, Some(Ok(Piece::Bytes("notes.md\n".into()))));

    // Who uses it is for those who could.
    let programs = async |who| stage.ok(who, "programs", json!({ "ref": at })).await;
    assert_eq!(
        programs(&stage.dana).await[0]["uses"][0]["who"]["user"]["name"],
        "Sam"
    );
    let lees = programs(&lee).await;
    assert_eq!(
        (&lees[0]["here"], &lees[0]["uses"]),
        (&json!(true), &json!([]))
    );
    for op in ["uses", "join_code", "cut_off"] {
        let no = stage.run(&lee, op, json!({ "ref": at })).await;
        assert!(
            matches!(
                no,
                Err(Error::NoAccess {
                    needs: Level::Write
                })
            ),
            "{op}: {no:?}"
        );
    }
    // Whoever has no access does not even learn that there is a computer.
    assert_eq!(stage.ok(&kim, "programs", json!({})).await, json!([]));
    let no = stage.run(&kim, "programs", json!({ "ref": at })).await;
    assert!(matches!(no, Err(Error::NoAccess { needs: Level::Read })));

    drop(session);
    assert!(matches!(stream.into.next().await, Err(Line::Stopped(_))));
    let uses = async || stage.ok(&sam, "uses", json!({ "ref": at })).await["items"].clone();
    soon(async || !uses().await[0]["ended"].is_null()).await;
    assert_eq!(uses().await[0]["what"], "terminal");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_computer_has_the_last_word() {
    let stage = Stage::new().await;
    let (at, mut program) = joined(&stage).await;
    let node = at.parse().unwrap();
    let refusing = async {
        let Some(Heard::Opened(open, stream)) = program.heard.recv().await else {
            panic!("nobody wants anything");
        };
        stream.stop(format!(
            "{} may not use the \u{1b}[31mterminal here",
            open.who.handle
        ));
    };
    let ask = stage
        .dials
        .open_to(&stage.dana, &node, what::TERMINAL, json!({}));
    let (no, ()) = tokio::join!(ask, refusing);
    let Err(Error::Refused { why }) = no else {
        panic!("{no:?}");
    };
    // In its own words, and nothing in them that a terminal would obey.
    assert_eq!(why, "dana may not use the [31mterminal here");
}

/// Sam has a terminal open, and then something happens.
async fn cut_off_by(happens: impl AsyncFn(&Stage, &str)) {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let (at, mut program) = joined(&stage).await;
    let node = at.parse().unwrap();
    let open = stage.dials.open_to(&sam, &node, what::TERMINAL, json!({}));
    let (session, (_, mut stream)) = tokio::join!(open, program.accept());
    let mut session = session.unwrap();
    // It goes on for as long as nothing happens.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    stream.out.send(b"$ ").await.unwrap();
    assert!(matches!(session.from.recv().await, Some(Ok(_))));

    happens(&stage, &at).await;
    let over = async {
        assert!(matches!(session.from.recv().await, Some(Err(_))));
        assert_eq!(session.from.recv().await, None);
        assert!(stream.into.next().await.is_err());
    };
    timeout(Duration::from_secs(8), over)
        .await
        .expect("cut off soon after");
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_loses_access_is_cut_off_in_the_middle() {
    cut_off_by(async |stage, _| stage.unshare("/work", "sam").await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_only_reads_from_now_on_is_too() {
    cut_off_by(async |stage, _| stage.share("/work", "sam", "read").await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn and_whoever_is_removed() {
    cut_off_by(async |stage, _| {
        let off = json!({ "user": "sam", "on": false });
        stage.ok(&stage.dana, "turn_avatar", off).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn and_whoever_uses_a_computer_that_goes_to_the_trash() {
    cut_off_by(async |stage, at| {
        stage.ok(&stage.dana, "trash", json!({ "ref": at })).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn and_whoever_somebody_with_write_ends() {
    cut_off_by(async |stage, at| {
        let now = stage
            .ok(&stage.dana, "programs", json!({ "ref": at }))
            .await;
        let id = now[0]["uses"][0]["id"].clone();
        stage
            .ok(&stage.dana, "end_use", json!({ "ref": at, "id": id }))
            .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_that_was_cut_off_stays_out() {
    let stage = Stage::new().await;
    let (at, program) = joined(&stage).await;
    stage.ok(&stage.dana, "cut_off", json!({ "ref": at })).await;
    let gone = timeout(Duration::from_secs(5), program.link.over()).await;
    assert!(matches!(gone, Ok(Line::Bye(_))));
    let back = Program::back(&stage, &program.key, program.server).await;
    assert!(matches!(back.err(), Some(Line::Bye(_))));
    let now = stage
        .ok(&stage.dana, "programs", json!({ "ref": at }))
        .await;
    assert_eq!(
        (&now[0]["joined"], &now[0]["here"]),
        (&json!(false), &json!(false))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_dials_in_to_a_folder() {
    let stage = Stage::new().await;
    let no = stage
        .run(&stage.dana, "join_code", json!({ "ref": "/work" }))
        .await;
    assert!(matches!(no, Err(Error::Unsupported { .. })), "{no:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn it_is_the_same_server_after_a_restart() {
    let stage = Stage::new().await;
    let (_, program) = joined(&stage).await;
    let (key, server) = (program.key.clone(), program.server);
    drop(program);
    let stage = stage.again().await;
    Program::back(&stage, &key, server).await.unwrap();
}
