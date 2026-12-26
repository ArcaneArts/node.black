//! Jobs on a real tree, with computers that vanish, lie, and come back.

mod stage;

use nbk_core::{Core as _, Error, Level};
use nbk_driver::{Value, json};
use nbk_link::words::Having;
use nbk_link::words::jobs::{Ask, Ended, Said};
use nbk_link::{Error as Line, Piece};
use stage::{GRACE, Stage, end, hello};
use std::time::Duration;

fn turns(job: &Value) -> Vec<(u64, bool, bool)> {
    let all = job["turns"].as_array().unwrap().iter();
    let is = |turn: &Value, what: &str| turn[what].as_bool().unwrap();
    all.map(|turn| {
        (
            turn["turn"].as_u64().unwrap(),
            is(turn, "lost"),
            is(turn, "refused"),
        )
    })
    .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_runs_and_everybody_who_may_reads_along() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    stage.share("/work", "sam", "write").await;
    stage.share("/work", "lee", "read").await;
    let mut computer = stage.computer("/work", "workshop", hello(4)).await;
    let script = "make\nmake test";
    let ask = json!({ "image": "alpine:3", "run": script, "env": { "A": "1" }, "cores": 2 });
    let id = stage.start(&sam, ask).await;
    let have = computer.take().await;
    assert_eq!(have.who, "sam");
    assert_eq!(have.spec.image.as_deref(), Some("alpine:3"));
    assert_eq!((have.spec.cores, have.spec.limit), (2, 3_600_000));

    // While it goes on.
    have.print("one\n").await;
    let ask = json!({ "id": id, "wait": 20 });
    let first = stage.ok(&lee, "job_output", ask).await;
    assert_eq!(
        (&first["text"], &first["over"]),
        (&json!("one\n"), &json!(false))
    );
    let ask = json!({ "id": id, "after": first["next"], "wait": 20 });
    let more = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        have.print("two\n").await;
    };
    let (second, ()) = tokio::join!(stage.ok(&lee, "job_output", ask), more);
    assert_eq!(second["text"], "two\n");
    let job = stage.job(&id).await;
    assert_eq!(
        (&job["state"], &job["title"]),
        (&json!("running"), &json!("make"))
    );
    assert_eq!(job["turns"][0]["computer"]["name"], "workshop");

    have.end(0).await;
    let job = stage.soon(&id, |job| job["state"] == "done").await;
    assert_eq!(turns(&job), [(1, false, false)]);
    assert_eq!(job["turns"][0]["code"], 0);
    assert_eq!(stage.printed(&lee, &id).await, "one\ntwo\n");
    // The computer has it in its list, for whoever has Write there.
    let uses = stage.ok(&sam, "uses", json!({ "ref": computer.at })).await;
    assert_eq!(uses["items"][0]["what"], "jobs");
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_has_no_access_learns_nothing() {
    let stage = Stage::new().await;
    let (sam, kim, lee) = (
        stage.person("Sam").await,
        stage.person("Kim").await,
        stage.person("Lee").await,
    );
    // The computer is somewhere that Lee cannot see.
    stage.make("/", "machines", "folder").await;
    stage.share("/machines", "sam", "write").await;
    stage.share("/work", "sam", "write").await;
    stage.share("/work", "lee", "read").await;
    let mut computer = stage.computer("/machines", "secret-box", hello(4)).await;
    let watch = serde_json::from_value(json!({})).unwrap();
    let mut heard = stage.jobs.watch(&kim, watch).await.unwrap();
    let id = stage
        .start(&sam, json!({ "image": "alpine", "run": "x" }))
        .await;
    let have = computer.take().await;
    have.print("hush").await;

    for op in ["get_job", "job_output", "stop_job", "run_job_again"] {
        let no = stage.run(&kim, op, json!({ "id": id })).await;
        // The same as for one that never was.
        assert_eq!(no, Err(Error::not_found(format!("job {id}"))), "{op}");
    }
    let none = stage.ok(&kim, "jobs", json!({})).await;
    assert_eq!(none, json!({ "items": [], "next": null }));
    let no = stage.run(&kim, "jobs", json!({ "ref": "/work" })).await;
    assert!(matches!(no, Err(Error::NoAccess { .. })), "{no:?}");
    let start = json!({ "ref": "/work", "image": "alpine" });
    let no = stage.run(&kim, "start_job", start.clone()).await;
    assert!(matches!(no, Err(Error::NoAccess { .. })), "{no:?}");

    // Lee sees the job, and not where it runs, and cannot do anything to it.
    let job = stage.ok(&lee, "get_job", json!({ "id": id })).await;
    assert_eq!(
        (&job["turns"][0]["computer"], &job["yours"]),
        (&Value::Null, &json!(false))
    );
    let all = serde_json::to_string(&job).unwrap();
    assert!(!all.contains("secret-box"), "{all}");
    for (op, input) in [("stop_job", json!({ "id": id })), ("start_job", start)] {
        let no = stage.run(&lee, op, input).await;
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
    have.end(0).await;
    stage.soon(&id, |job| job["state"] == "done").await;
    // Nothing about it was told to Kim either.
    while let Ok(event) = tokio::time::timeout(Duration::from_millis(300), heard.next()).await {
        let event = serde_json::to_string(&event).unwrap();
        assert!(
            !event.contains(&id) && !event.contains("\"job\""),
            "{event}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn work_goes_to_whoever_fits_and_has_room() {
    let stage = Stage::new().await;
    let mut small = stage.computer("/work", "small", hello(1)).await;
    let mut large = stage.computer("/work", "large", hello(8)).await;
    let tag = json!({ "ref": small.at, "action": "set_tags", "input": { "tags": ["GPU"] } });
    stage.ok(&stage.dana, "call", tag).await;

    let gpu = stage
        .start(&stage.dana, json!({ "run": "a", "tags": ["gpu", "linux"] }))
        .await;
    let have = small.take().await;
    assert_eq!(have.which.job, gpu);
    // It is full now. A second one waits for it, although the other is free.
    let second = stage
        .start(&stage.dana, json!({ "run": "b", "tags": ["gpu"] }))
        .await;
    let busy = stage.soon(&second, |job| !job["why"].is_null()).await;
    assert_eq!(busy["why"], "every computer that fits is busy");
    let anywhere = stage
        .start(&stage.dana, json!({ "run": "c", "cores": 6 }))
        .await;
    let other = large.take().await;
    assert_eq!(other.which.job, anywhere);
    have.end(0).await;
    assert_eq!(small.take().await.which.job, second);

    for (ask, why) in [
        (
            json!({ "run": "x", "tags": ["windows"] }),
            "no computer that is there has these tags",
        ),
        (
            json!({ "run": "x", "cores": 99 }),
            "every computer that fits is too small for it",
        ),
    ] {
        let id = stage.start(&stage.dana, ask).await;
        let job = stage.soon(&id, |job| !job["why"].is_null()).await;
        assert_eq!(
            (&job["why"], &job["state"]),
            (&json!(why), &json!("waiting"))
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_that_says_no_is_not_asked_twice_and_another_one_gets_it() {
    let stage = Stage::new().await;
    let mut picky = stage.computer("/work", "picky", hello(8)).await;
    let id = stage.start(&stage.dana, json!({ "run": "x" })).await;
    let (_, _, stream) = picky.asked(Duration::from_secs(20)).await.unwrap();
    stream.stop("this computer does not give jobs to dana");
    let job = stage
        .soon(&id, |job| {
            job["state"] == "waiting" && job["turns"][0]["refused"] == true
        })
        .await;
    assert_eq!(
        job["turns"][0]["why"],
        "this computer does not give jobs to dana"
    );
    assert!(picky.is_idle().await);
    let mut other = stage.computer("/work", "other", hello(1)).await;
    other.take().await.end(0).await;
    // Being refused is no try.
    let job = stage.soon(&id, |job| job["state"] == "done").await;
    assert_eq!(
        (turns(&job), &job["tries"]),
        (vec![(1, false, true), (2, false, false)], &json!(1))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_vanishes_keeps_its_job_until_it_is_certain() {
    let stage = Stage::new().await;
    let mut first = stage.computer("/work", "first", hello(8)).await;
    let id = stage
        .start(&stage.dana, json!({ "run": "x", "tries": 2, "wait": 0 }))
        .await;
    let have = first.take().await;
    have.print("half").await;
    stage
        .ok(&stage.dana, "job_output", json!({ "id": id, "wait": 20 }))
        .await;
    let mut second = stage.computer("/work", "second", hello(1)).await;
    let gone = stage.vanishes(first).await;
    // It may still run there, so nobody else gets it.
    stage.wait(GRACE - 5_000);
    assert!(second.is_idle().await);
    assert_eq!(stage.job(&id).await["state"], "running");
    stage.wait(10_000);
    let again = second.take().await;
    assert_eq!(
        again.which,
        Having {
            job: id.clone(),
            turn: 2
        }
    );
    let job = stage.job(&id).await;
    assert_eq!(turns(&job), [(1, true, false), (2, false, false)]);
    assert_eq!(
        job["turns"][0]["why"],
        "the computer went away in the middle of it"
    );

    // The first one is back after all, and still has it. It has to let go.
    let had = Having {
        job: id.clone(),
        turn: 1,
    };
    let mut first = stage.back(gone, vec![had]).await;
    let (_, ask, _stream) = first.asked(Duration::from_secs(20)).await.unwrap();
    assert_eq!(
        ask,
        Ask::Drop {
            job: id.clone(),
            turn: 1
        }
    );
    again.end(0).await;
    stage.soon(&id, |job| job["state"] == "done").await;
    assert_eq!(
        stage
            .ok(&stage.dana, "job_output", json!({ "id": id, "turn": 1 }))
            .await["text"],
        "half"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_comes_back_in_time_goes_on_where_it_was() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/work", "laptop", hello(8)).await;
    let id = stage.start(&stage.dana, json!({ "run": "x" })).await;
    let have = computer.take().await;
    have.print("before ").await;
    stage
        .ok(&stage.dana, "job_output", json!({ "id": id, "wait": 20 }))
        .await;
    let which = have.which.clone();
    let gone = stage.vanishes(computer).await;
    stage.wait(30_000);
    let mut computer = stage.back(gone, vec![which]).await;
    let (so_far, mut stream) = computer.go_on().await;
    assert_eq!(so_far, 7);
    stream.out.send(b"after").await.unwrap();
    end(&mut stream, 0).await;
    drop(stream);
    let job = stage.soon(&id, |job| job["state"] == "done").await;
    assert_eq!(turns(&job), [(1, false, false)]);
    assert_eq!(stage.printed(&stage.dana, &id).await, "before after");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_was_started_again_lost_it() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/work", "laptop", hello(8)).await;
    let id = stage
        .start(&stage.dana, json!({ "run": "x", "tries": 3, "wait": 0 }))
        .await;
    drop(computer.take().await);
    let mut computer = stage.back(stage.vanishes(computer).await, vec![]).await;
    // Right away, because it says itself that it does not have it.
    let have = computer.take().await;
    assert_eq!(have.which.turn, 2);
    // Ending with something else is a try as well.
    have.end(7).await;
    computer.take().await.end(7).await;
    let job = stage.soon(&id, |job| job["state"] == "failed").await;
    assert_eq!(
        turns(&job),
        [(1, true, false), (2, false, false), (3, false, false)]
    );
    assert_eq!(job["why"], "it ended with 7");
    assert!(computer.is_idle().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_waits_longer_each_time() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/work", "laptop", hello(8)).await;
    let ask = json!({ "run": "x", "tries": 3, "wait": 60 });
    let id = stage.start(&stage.dana, ask).await;
    for pause in [60_000, 120_000] {
        computer.take().await.end(1).await;
        let job = stage.soon(&id, |job| job["state"] == "waiting").await;
        assert!(!job["due"].is_null());
        stage.wait(pause - 2_000);
        assert!(computer.is_idle().await);
        stage.wait(4_000);
    }
    computer.take().await.end(0).await;
    stage.soon(&id, |job| job["state"] == "done").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_of_the_server_does_not_run_it_twice() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/work", "laptop", hello(8)).await;
    let id = stage
        .start(&stage.dana, json!({ "run": "x", "tries": 5, "wait": 0 }))
        .await;
    let have = computer.take().await;
    have.print("one ").await;
    stage
        .ok(&stage.dana, "job_output", json!({ "id": id, "wait": 20 }))
        .await;
    let which = have.which.clone();
    let gone = stage.vanishes(computer).await;
    let stage = stage.again().await;
    let mut other = stage.computer("/work", "other", hello(8)).await;
    assert!(other.is_idle().await);
    let mut computer = stage.back(gone, vec![which]).await;
    let (_, mut stream) = computer.go_on().await;
    stream.out.send(b"two").await.unwrap();
    end(&mut stream, 0).await;
    drop(stream);
    let job = stage.soon(&id, |job| job["state"] == "done").await;
    assert_eq!(turns(&job).len(), 1);
    assert_eq!(stage.printed(&stage.dana, &id).await, "one two");
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_ends_it_there_and_it_is_not_tried_again() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/work", "laptop", hello(1)).await;
    let ask = json!({ "run": "x", "tries": 9 });
    let id = stage.start(&stage.dana, ask.clone()).await;
    let mut have = computer.take().await;
    let waits = stage.start(&stage.dana, ask).await;
    for id in [&waits, &id] {
        let job = stage.ok(&stage.dana, "stop_job", json!({ "id": id })).await;
        assert_eq!(
            (&job["state"], &job["why"]),
            (&json!("stopped"), &json!("Dana stopped it"))
        );
    }
    let why = have.stream.into.next().await;
    assert_eq!(why, Err(Line::Stopped("Dana stopped it".into())));
    assert!(computer.is_idle().await);
}

/// Sam has a job running, and then something happens to Sam.
async fn stopped_by(happens: impl AsyncFn(&Stage)) {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "machines", "folder").await;
    for folder in ["/work", "/machines"] {
        stage.share(folder, "sam", "write").await;
    }
    let mut computer = stage.computer("/machines", "box", hello(1)).await;
    let id = stage.start(&sam, json!({ "run": "x", "tries": 9 })).await;
    let mut have = computer.take().await;
    happens(&stage).await;
    // Every two seconds, by the clock of the server.
    stage.wait(3_000);
    let ended = tokio::time::timeout(Duration::from_secs(20), have.stream.into.next()).await;
    assert!(matches!(ended, Ok(Err(Line::Stopped(_)))), "{ended:?}");
    let job = stage.soon(&id, |job| job["state"] == "stopped").await;
    assert!(
        job["why"]
            .as_str()
            .unwrap()
            .starts_with("whoever started it"),
        "{job}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_loses_the_folder_loses_the_job() {
    stopped_by(async |stage| stage.unshare("/work", "sam").await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_loses_the_computer_loses_the_job() {
    stopped_by(async |stage| stage.share("/machines", "sam", "read").await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_is_removed_leaves_nothing_running() {
    stopped_by(async |stage| {
        let off = json!({ "user": "sam", "on": false });
        stage.ok(&stage.dana, "turn_user", off).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn somebodys_own_computer_only_takes_what_is_meant_for_it() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let mut laptop = stage
        .computer_of(&sam, "/users/sam", "laptop", hello(8))
        .await;
    // Sam started it, and what it runs may be from somebody else.
    let shared = stage.start(&sam, json!({ "run": "x" })).await;
    assert!(laptop.is_idle().await);
    let job = stage.job(&shared).await;
    assert_eq!(job["why"], "no computer that you may use is there");
    // Named, or from the same folder, it is meant.
    let named = stage
        .start(&sam, json!({ "run": "x", "computer": laptop.at }))
        .await;
    let have = laptop.take().await;
    assert_eq!(have.which.job, named);
    have.end(0).await;
    stage
        .start(&sam, json!({ "ref": laptop.at, "run": "x" }))
        .await;
    laptop.take().await.end(0).await;
    stage
        .start(&sam, json!({ "ref": "/users/sam", "run": "x" }))
        .await;
    laptop.take().await.end(0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_secret_goes_to_the_computer_and_nowhere_else() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/work", "box", hello(8)).await;
    let ask = json!({ "run": "x", "secrets": { "TOKEN": "sesame-open" }, "tries": 2, "wait": 0 });
    let id = stage.start(&stage.dana, ask).await;
    let have = computer.take().await;
    assert_eq!(have.spec.secrets["TOKEN"], "sesame-open");
    let job = stage.job(&id).await;
    assert_eq!(job["secrets"], json!(["TOKEN"]));
    assert!(!job.to_string().contains("sesame"));
    let on_disk = |stage: &Stage| {
        let mut left = vec![stage.path().to_owned()];
        let mut found = Vec::new();
        while let Some(next) = left.pop() {
            for entry in std::fs::read_dir(next).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    left.push(path);
                } else if let Ok(bytes) = std::fs::read(&path)
                    && bytes.windows(11).any(|some| some == b"sesame-open")
                {
                    found.push(path);
                }
            }
        }
        found
    };
    assert_eq!(on_disk(&stage), Vec::<std::path::PathBuf>::new());
    have.end(1).await;
    // It is still there for the second try, and gone after that.
    let have = computer.take().await;
    assert_eq!(have.spec.secrets["TOKEN"], "sesame-open");
    have.end(0).await;
    stage.soon(&id, |job| job["state"] == "done").await;
    let no = stage
        .run(&stage.dana, "run_job_again", json!({ "id": id }))
        .await;
    assert!(matches!(no, Err(Error::Refused { .. })), "{no:?}");
    // Too short to be hidden, or no name for a variable.
    for secrets in [json!({ "T": "abc" }), json!({ "A B": "sesame" })] {
        let ask = json!({ "ref": "/work", "run": "x", "secrets": secrets });
        let no = stage.run(&stage.dana, "start_job", ask).await;
        assert!(matches!(no, Err(Error::BadInput { .. })), "{no:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn files_go_in_and_what_it_leaves_comes_out() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let new = json!({ "in": "/work", "name": "main.c", "text": "int main;" });
    stage.ok(&stage.dana, "create", new).await;
    let mut computer = stage.computer("/work", "box", hello(8)).await;
    let ask = json!({
        "run": "make", "title": "Build: all/of it",
        "files": [{ "to": "src/main.c", "from": "/work/main.c" }],
        "keep": ["dist", "log.txt"],
    });
    let id = stage.start(&sam, ask).await;
    let mut have = computer.take().await;
    assert_eq!(
        have.files,
        [("src/main.c".to_owned(), b"int main;".to_vec())]
    );
    let out = &have.stream.out;
    let ended = Ended {
        code: Some(0),
        ..Ended::default()
    };
    out.note(&Said::Over(ended)).await.unwrap();
    for (path, text) in [("dist/a/app", "binary"), ("log.txt", "fine")] {
        let bytes = text.len() as u64;
        out.note(&Said::File {
            path: path.into(),
            bytes,
        })
        .await
        .unwrap();
        out.send(text.as_bytes()).await.unwrap();
    }
    out.note(&Said::Done).await.unwrap();
    assert!(matches!(have.stream.into.next().await, Ok(Piece::Note(_))));
    let job = stage.soon(&id, |job| job["state"] == "done").await;
    let left = job["left"][0].as_str().unwrap();
    let entry = stage.ok(&sam, "get", json!({ "ref": left })).await;
    assert_eq!(entry["name"], "Build  all of it");
    let read = json!({ "ref": "/work/Build  all of it/dist/a/app" });
    let read = stage.ok(&stage.dana, "read", read).await;
    assert_eq!(read["text"], "binary");

    // A file that Sam cannot open does not get in that way.
    stage.make("/", "closed", "folder").await;
    let new = json!({ "in": "/closed", "name": "pay.txt", "text": "9000" });
    stage.ok(&stage.dana, "create", new).await;
    let ask =
        json!({ "ref": "/work", "run": "x", "files": [{ "to": "x", "from": "/closed/pay.txt" }] });
    let no = stage.run(&sam, "start_job", ask).await;
    assert!(matches!(no, Err(Error::NoAccess { .. })), "{no:?}");
    for to in ["../x", "/etc/x", "a/../../x", ""] {
        let ask =
            json!({ "ref": "/work", "run": "x", "files": [{ "to": to, "from": "/work/main.c" }] });
        let no = stage.run(&sam, "start_job", ask).await;
        assert!(matches!(no, Err(Error::BadInput { .. })), "{to}: {no:?}");
    }
}

/// Somebody wrote the program on the computer themselves.
#[tokio::test(flavor = "multi_thread")]
async fn a_computer_that_lies_harms_only_its_own_job() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/work", "box", hello(8)).await;
    let over = || {
        Said::Over(Ended {
            code: Some(0),
            ..Ended::default()
        })
    };
    let file = |path: &str, bytes| Said::File {
        path: path.into(),
        bytes,
    };
    for lies in [
        // A way out, something nobody asked for, and more than it said.
        vec![over(), file("dist/../../../../evil", 4)],
        vec![over(), file("/etc/passwd", 4)],
        vec![over(), file("other", 4)],
        vec![over(), file("dist", u64::MAX)],
        // Before the end, and the end twice.
        vec![file("dist/x", 1)],
        vec![over(), over()],
        vec![Said::Yes],
    ] {
        let id = stage
            .start(&stage.dana, json!({ "run": "x", "keep": ["dist"] }))
            .await;
        let have = computer.take().await;
        for lie in &lies {
            let _ = have.stream.out.note(lie).await;
        }
        let job = stage.soon(&id, |job| job["state"] == "failed").await;
        assert_eq!(job["left"], json!([]), "{lies:?}");
    }
    // Words that a terminal would obey.
    let id = stage.start(&stage.dana, json!({ "run": "x" })).await;
    let have = computer.take().await;
    have.print("fine \u{1b}]0;pwned\u{7}\u{1b}[2J\u{1b}[31mred\u{1b}[0m\n")
        .await;
    have.end(0).await;
    stage.soon(&id, |job| job["state"] == "done").await;
    let printed = stage.printed(&stage.dana, &id).await;
    assert_eq!(printed, "fine \u{1b}[31mred\u{1b}[0m\n");
    let plain = json!({ "id": id, "plain": true });
    assert_eq!(
        stage.ok(&stage.dana, "job_output", plain).await["text"],
        "fine red\n"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn asking_twice_with_the_same_id_starts_it_once() {
    let stage = Stage::new().await;
    let ask = nbk_core::Op::parse("start_job", json!({ "ref": "/work", "run": "x" })).unwrap();
    let request = nbk_core::Request {
        op: ask,
        id: Some("again".into()),
    };
    let one = stage.jobs.run(&stage.dana, request.clone()).await.unwrap();
    let two = stage.jobs.run(&stage.dana, request).await.unwrap();
    let id = |it| serde_json::to_value(it).unwrap()["id"].clone();
    assert_eq!(id(one), id(two));
    let all = stage.ok(&stage.dana, "jobs", json!({})).await;
    assert_eq!(all["items"].as_array().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_driver_starts_one_with_its_other_changes_and_hears_how_it_went() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let mut computer = stage.computer("/work", "box", hello(8)).await;
    let robot = stage.make("/work", "robot", "robot").await;
    let go = |input: Value| json!({ "ref": robot, "action": "go", "input": input });
    // What went wrong took the job with it.
    let no = stage
        .run(&sam, "call", go(json!({ "run": "x", "fail": true })))
        .await;
    assert!(no.is_err());
    assert!(computer.is_idle().await);

    let input = json!({ "run": "make", "token": "sesame-open" });
    let id = stage.ok(&sam, "call", go(input)).await["reply"]
        .as_str()
        .unwrap()
        .to_owned();
    let have = computer.take().await;
    assert_eq!((&have.which.job, &*have.who), (&id, "sam"));
    assert_eq!(
        have.files,
        [("in.txt".to_owned(), b"from the robot".to_vec())]
    );
    // The real one, and nobody else ever sees it.
    assert_eq!(have.spec.secrets["TOKEN"], "sesame-open");
    let job = stage.job(&id).await;
    assert_eq!(
        (&job["automatic"], &job["ref"]),
        (&json!(true), &json!(robot))
    );
    have.end(3).await;
    let went = async || {
        let at = json!({ "ref": format!("{robot}#went/{id}") });
        stage.ok(&stage.dana, "get_record", at).await["record"]["fields"].clone()
    };
    stage.soon(&id, |job| job["state"] == "failed").await;
    for _ in 0..100 {
        if went().await["state"] == "failed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        went().await,
        json!({ "state": "failed", "why": "it ended with 3", "code": 3 })
    );

    // Whoever only reads cannot start one through a driver either.
    let lee = stage.person("Lee").await;
    stage.share("/work", "lee", "read").await;
    let look = json!({ "ref": robot, "action": "look", "input": {} });
    assert!(stage.run(&lee, "call", look).await.is_err());
    assert!(computer.is_idle().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_in_the_trash_ends_and_one_that_is_gone_is_forgotten() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/", "box", hello(8)).await;
    let folder = stage.make("/work", "project", "folder").await;
    let id = stage
        .start(&stage.dana, json!({ "ref": folder, "run": "x" }))
        .await;
    let mut have = computer.take().await;
    stage
        .ok(&stage.dana, "trash", json!({ "ref": folder }))
        .await;
    stage.wait(3_000);
    let ended = tokio::time::timeout(Duration::from_secs(20), have.stream.into.next()).await;
    assert!(matches!(ended, Ok(Err(Line::Stopped(_)))), "{ended:?}");
    let gone = stage.run(&stage.dana, "get_job", json!({ "id": id })).await;
    assert!(gone.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_acts_for_somebody_starts_jobs_for_them_and_no_longer_than_that() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    for folder in ["machines", "others"] {
        stage.make("/", folder, "folder").await;
        stage.share(&format!("/{folder}"), "sam", "write").await;
    }
    stage.share("/work", "sam", "write").await;
    let mut given = stage.computer("/machines", "given", hello(1)).await;
    let mut not = stage.computer("/others", "not-given", hello(64)).await;
    let timer = stage.make("/work", "timer", "timer").await;
    let does = async |action: &str, input: Value| {
        // Whoever stands behind it says which version they have seen.
        let seen = json!({ "ref": timer, "query": { "kind": "rule" } });
        let seen = stage.ok(&sam, "query", seen).await["rev"].clone();
        let call = json!({ "ref": timer, "action": action, "input": input, "base": seen });
        stage.ok(&sam, "call", call).await;
    };
    // Nobody stands behind it yet, so nothing comes of it.
    does("now", json!({})).await;
    assert!(given.is_idle().await);

    // Only the computers in the places that Sam gave it.
    let places = stage.ok(&sam, "get", json!({ "ref": "/machines" })).await["ref"].clone();
    does("on", json!({ "places": [places] })).await;
    // A runner that failed waits a while before it is asked again.
    stage.wait(60_000);
    does("now", json!({})).await;
    let mut have = given.take().await;
    assert_eq!(have.who, "sam");
    let job = stage.job(&have.which.job).await;
    assert_eq!(
        (&job["automatic"], &job["who"]["user"]["name"]),
        (&json!(true), &json!("Sam"))
    );
    assert!(not.is_idle().await);
    // It goes on for as long as Sam stands behind it.
    stage.wait(3_000);
    have.print("still here").await;
    let ask = json!({ "id": have.which.job, "wait": 20 });
    assert_eq!(
        stage.ok(&sam, "job_output", ask).await["text"],
        "still here"
    );
    does("off", json!({})).await;
    stage.wait(3_000);
    let ended = tokio::time::timeout(Duration::from_secs(20), have.stream.into.next()).await;
    assert!(matches!(ended, Ok(Err(Line::Stopped(_)))), "{ended:?}");
}

/// The same request again gives the same job. Whoever lost their access to it in
/// between learns nothing from that.
#[tokio::test(flavor = "multi_thread")]
async fn asking_again_shows_nothing_to_somebody_who_lost_access() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "other", "folder").await;
    for folder in ["/work", "/other"] {
        stage.share(folder, "sam", "write").await;
    }
    let ask = async |folder: &str| {
        let ask = json!({ "ref": folder, "run": "x", "title": "hush" });
        let request = nbk_core::Request {
            op: nbk_core::Op::parse("start_job", ask).unwrap(),
            id: Some("one-and-the-same".into()),
        };
        stage.jobs.run(&sam, request).await
    };
    ask("/work").await.unwrap();
    stage.unshare("/work", "sam").await;
    let again = ask("/other").await;
    assert!(matches!(again, Err(Error::NotFound { .. })), "{again:?}");
}

/// Where a page ends is said without a number that counts the jobs of everybody.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_of_jobs_does_not_tell_how_many_others_there_are() {
    let stage = Stage::new().await;
    let lee = stage.person("Lee").await;
    stage.share("/work", "lee", "read").await;
    stage.make("/", "secret", "folder").await;
    let mut ids = Vec::new();
    for folder in ["/work", "/secret", "/secret", "/work", "/secret", "/work"] {
        let ask = json!({ "ref": folder, "run": "x" });
        ids.push((folder, stage.start(&stage.dana, ask).await));
    }
    let (mut after, mut seen) = (Value::Null, Vec::new());
    loop {
        let ask = json!({ "limit": 1, "after": after });
        let page = stage.ok(&lee, "jobs", ask).await;
        let items = page["items"].as_array().unwrap();
        seen.extend(items.iter().map(|it| it["id"].as_str().unwrap().to_owned()));
        after = page["next"].clone();
        let Some(next) = after.as_str() else { break };
        assert!(next.parse::<u64>().is_err(), "{next} is a number");
    }
    let visible = ids.iter().rev().filter(|(folder, _)| *folder == "/work");
    let visible: Vec<_> = visible.map(|(_, id)| id.clone()).collect();
    assert_eq!(seen, visible);
    // One that Lee cannot see is the same as one that never was.
    let hidden = json!({ "after": ids[1].1 });
    let never = json!({ "after": "0123456789abcdef01234567" });
    let hidden = stage.run(&lee, "jobs", hidden).await;
    assert!(hidden.is_err());
    assert_eq!(hidden, stage.run(&lee, "jobs", never).await);
}

/// Somebody waits with many jobs for a computer that is never there.
#[tokio::test(flavor = "multi_thread")]
async fn jobs_that_fit_nowhere_do_not_hold_up_the_others() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/work", "box", hello(8)).await;
    for _ in 0..210 {
        let ask = json!({ "run": "x", "tags": ["no-such-tag"] });
        stage.start(&stage.dana, ask).await;
    }
    let id = stage.start(&stage.dana, json!({ "run": "y" })).await;
    assert_eq!(computer.take().await.which.job, id);
}

/// What a computer gives back takes room here, also what is empty.
#[tokio::test(flavor = "multi_thread")]
async fn a_computer_cannot_give_back_files_without_an_end() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/work", "box", hello(8)).await;
    let ask = json!({ "run": "x", "keep": ["dist"] });
    let id = stage.start(&stage.dana, ask).await;
    let have = computer.take().await;
    let over = Said::Over(Ended {
        code: Some(1),
        ..Ended::default()
    });
    have.stream.out.note(&over).await.unwrap();
    for number in 0..10_100 {
        let path = format!("dist/{number}");
        let file = Said::File { path, bytes: 0 };
        if have.stream.out.note(&file).await.is_err() {
            break;
        }
    }
    let _ = have.stream.out.note(&Said::Done).await;
    let job = stage.soon(&id, |job| job["state"] == "failed").await;
    assert_eq!(job["why"], "the computer said something nobody understands");
}

/// The button next to what goes on at a computer.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_has_write_at_the_computer_can_end_a_job_there() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/work", "box", hello(8)).await;
    let ask = json!({ "run": "x", "tries": 5, "wait": 0 });
    let id = stage.start(&stage.dana, ask).await;
    let mut have = computer.take().await;
    let at = json!({ "ref": computer.at });
    let uses = stage.ok(&stage.dana, "programs", at).await[0]["uses"].clone();
    let end = json!({ "ref": computer.at, "id": uses[0]["id"] });
    stage.ok(&stage.dana, "end_use", end).await;
    let ended = tokio::time::timeout(Duration::from_secs(20), have.stream.into.next()).await;
    assert_eq!(ended, Ok(Err(Line::Stopped("Dana ended it".into()))));
    let job = stage.soon(&id, |job| job["state"] == "stopped").await;
    assert_eq!(job["why"], "Dana ended it");
}

/// A second computer joins in the place of the first, which has a job. That the
/// second does not have it says nothing about the first.
#[tokio::test(flavor = "multi_thread")]
async fn another_computer_in_its_place_cannot_speak_for_the_one_before() {
    let stage = Stage::new().await;
    let mut first = stage.computer("/work", "box", hello(8)).await;
    let ask = json!({ "run": "x", "tries": 2, "wait": 0 });
    stage.start(&stage.dana, ask).await;
    let _have = first.take().await;
    let at = first.at.clone();
    let mut second = stage.joins_at(&stage.dana, at, hello(8)).await;
    // The first ends it by itself a minute after it was thrown out.
    assert!(second.is_idle().await);
    stage.wait(GRACE + 5_000);
    assert_eq!(second.take().await.which.turn, 2);
}

/// A computer is back and does not go on with a job that it still has, such as
/// because too much is open there at once. It has to end first.
#[tokio::test(flavor = "multi_thread")]
async fn a_job_that_a_computer_still_has_is_ended_before_it_runs_again() {
    let stage = Stage::new().await;
    let mut computer = stage.computer("/work", "box", hello(8)).await;
    let ask = json!({ "run": "x", "tries": 2, "wait": 0 });
    let id = stage.start(&stage.dana, ask).await;
    let which = computer.take().await.which.clone();
    let mut computer = stage.back(stage.vanishes(computer).await, vec![which]).await;
    let soon = Duration::from_secs(20);
    let (_, ask, stream) = computer.asked(soon).await.unwrap();
    assert!(matches!(ask, Ask::Attach { .. }), "{ask:?}");
    stream.stop("too many things are open at once");
    let (_, ask, stream) = computer.asked(soon).await.unwrap();
    assert_eq!(
        ask,
        Ask::Drop {
            job: id.clone(),
            turn: 1
        }
    );
    // It takes its time to end.
    assert!(computer.is_idle().await);
    stream.out.note(&Said::Yes).await.unwrap();
    stream.out.end().await.unwrap();
    assert_eq!(computer.take().await.which.turn, 2);
}

/// An Admin who acts as somebody is not them, and gets nothing that a computer gives
/// to them alone.
#[tokio::test(flavor = "multi_thread")]
async fn an_admin_who_acts_as_somebody_starts_nothing_as_them() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let mut computer = stage.computer("/work", "box", hello(8)).await;
    let acting = nbk_core::Caller {
        user: sam.user.clone(),
        really: Some(stage.dana.user.clone()),
        ..stage.dana.clone()
    };
    let ask = json!({ "ref": "/work", "run": "id" });
    let not = stage.run(&acting, "start_job", ask.clone()).await;
    assert!(matches!(not, Err(Error::Refused { .. })), "{not:?}");
    let id = stage.start(&sam, ask).await;
    computer.take().await.end(0).await;
    stage.soon(&id, |job| job["state"] == "done").await;
    let again = stage.run(&acting, "run_job_again", json!({ "id": id })).await;
    assert!(matches!(again, Err(Error::Refused { .. })), "{again:?}");
    assert!(computer.is_idle().await);
}
