//! Releases, copies at another host, and work that is not finished.

use crate::support::*;
use crate::*;
use nbk_repository::git::{Door, Mirrored, Request, Service, Style};
use std::collections::BTreeMap;
use std::io::{Cursor, Read};

/// Carries the requests of a mirror to a repository on this computer, the way
/// they would travel to another host.
fn carry(
    to: &Repo,
    asked: &mut Vec<String>,
    request: Request,
) -> git::Result<(u16, Box<dyn Read + Send>)> {
    let door = Door::new(Style::Ask);
    asked.push(request.address.clone());
    if !request.address.starts_with("https://example.com/copy.git/") {
        return Ok((404, Box::new(Cursor::new(vec![]))));
    }
    let answer = match request.body {
        None => to.greet(Service::Push, &door)?,
        Some((kind, body)) => {
            assert_eq!(kind, "application/x-git-receive-pack-request");
            let mut answer = Vec::new();
            let no = |_: &Repo, change: &RefChange| match change.branch_name() {
                Some("locked") => Err("not here".to_owned()),
                _ => Ok(()),
            };
            to.push(&door, no)?.answer(body, &mut answer)?;
            answer
        }
    };
    Ok((200, Box::new(Cursor::new(answer))))
}

fn mirror(from: &Repo, to: &Repo, before: &Mirrored) -> git::Result<Mirrored> {
    let mut asked = Vec::new();
    from.mirror(
        "https://example.com/copy.git/",
        &before.there,
        &mut |request| carry(to, &mut asked, request),
    )
}

#[test]
fn a_copy_at_another_host() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "1", "one");
    work.git(["tag", "-a", "v1", "-m", "first"]);
    work.git(["branch", "feature/ü"]);
    let ours = lab.import("ours", &work);
    let theirs = lab.empty("theirs");
    let same = |all: &Mirrored| {
        assert_eq!(theirs.refs().unwrap(), ours.refs().unwrap());
        assert_eq!((&all.there, all.apart.len()), (&ours.refs().unwrap(), 0));
        whole(&theirs);
    };
    let first = mirror(&ours, &theirs, &Mirrored::default()).unwrap();
    same(&first);
    // Forward, back, away, and new. Nobody else was there, so all of it goes.
    let two = work.save("a", "2", "two");
    let to = ours.folder().to_str().unwrap().to_owned();
    work.git(["push", "-q", &to, "main", "main:more"]);
    ours.change(&[RefChange::branch("feature/ü", Some(one), None)], "x")
        .unwrap();
    let second = mirror(&ours, &theirs, &first).unwrap();
    same(&second);
    ours.change(&[RefChange::branch("main", Some(two), Some(one))], "x")
        .unwrap();
    let third = mirror(&ours, &theirs, &second).unwrap();
    same(&third);
    // With nothing to do, nothing is sent.
    let mut asked = Vec::new();
    let again = ours.mirror(
        "https://example.com/copy.git",
        &third.there,
        &mut |request| carry(&theirs, &mut asked, request),
    );
    assert_eq!((again.unwrap(), asked.len()), (third.clone(), 1));

    // Somebody works over there too. That is never overwritten.
    let clone = lab.work("clone");
    clone.git(["fetch", "-q", theirs.folder().to_str().unwrap(), "main"]);
    clone.git(["reset", "-q", "--hard", "FETCH_HEAD"]);
    let foreign = clone.save("b", "b", "from over there");
    clone.git([
        "push",
        "-q",
        theirs.folder().to_str().unwrap(),
        "main",
        "main:elsewhere",
    ]);
    ours.change(&[RefChange::branch("main", Some(one), Some(two))], "x")
        .unwrap();
    ours.change(&[RefChange::branch("locked", None, Some(two))], "x")
        .unwrap();
    let fourth = mirror(&ours, &theirs, &third).unwrap();
    let wanted = [
        ("refs/heads/locked", "not here"),
        ("refs/heads/main", "somebody changed it there"),
    ];
    assert_eq!(
        fourth.apart,
        wanted.map(|(n, w)| (n.to_owned(), w.to_owned())).into()
    );
    assert_eq!(theirs.branch("main").unwrap(), Some(foreign));
    // Not ours, so it stays. Neither does it go when we remove main.
    assert_eq!(theirs.branch("elsewhere").unwrap(), Some(foreign));
    ours.change(&[RefChange::branch("main", Some(two), None)], "x")
        .unwrap();
    mirror(&ours, &theirs, &fourth).unwrap();
    assert_eq!(theirs.branch("main").unwrap(), Some(foreign));
}

#[test]
fn another_host_that_says_no() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.save("a", "1", "one");
    let ours = lab.import("ours", &work);
    let answers: [(u16, &[u8], &str); 5] = [
        (401, b"", "name and password"),
        (404, b"", "no repository"),
        (502, b"", "502"),
        (200, b"<html>hello</html>", "no Git host"),
        (200, b"000ahello\n0000", "no Git host"),
    ];
    for (status, answer, why) in answers {
        let said = ours.mirror("https://example.com/x", &BTreeMap::new(), &mut |_| {
            Ok((status, Box::new(Cursor::new(answer))))
        });
        let said = said.unwrap_err().to_string();
        assert!(said.contains(why), "{said}");
    }
}

fn answer(status: u16, body: impl Into<Vec<u8>>) -> Answer {
    Answer {
        status,
        headers: vec![],
        body: Body::of(body),
    }
}

#[tokio::test]
async fn the_copy_runs_by_itself() {
    let rig = start().await;
    let set =
        json!({ "address": "https://example.com/copy.git/", "user": "sam", "password": "s3cret" });
    for level in [Level::Read, Level::Write] {
        let refused = rig.act(level, "set_mirror", None, set.clone()).await;
        assert!(matches!(refused, Err(Error::NoAccess { .. })));
    }
    for bad in [
        "",
        "example.com/x",
        "file:///etc",
        "https://sam:pw@example.com/x",
        "https://example.com/x?a=b",
    ] {
        let input = json!({ "address": bad });
        assert!(
            rig.act(Level::Admin, "set_mirror", None, input)
                .await
                .is_err(),
            "{bad}"
        );
    }
    // It is tried before anything is saved, because the core sends a password
    // only where it was tried.
    for (status, field) in [(401, "password"), (404, "address"), (500, "address")] {
        rig.will_answer(answer(status, String::new()));
        let refused = rig.act(Level::Admin, "set_mirror", None, set.clone()).await;
        let is = matches!(&refused, Err(Error::BadInput { field: f, .. }) if f == field);
        assert!(is && rig.records("mirror").is_empty(), "{refused:?}");
    }
    rig.will_answer(answer(200, String::new()));
    rig.act(Level::Admin, "set_mirror", None, set)
        .await
        .unwrap();
    let tried = rig.asked().pop().unwrap();
    let basic = "authorization: Basic c2FtOnMzY3JldA==";
    assert!(tried.contains(basic), "{tried}");
    let state = || rig.records("mirror")[0].clone();
    // The password is nowhere to be seen.
    assert!(!serde_json::to_string(&state()).unwrap().contains("s3cret"));

    // Nobody answers. Said once, and tried again later.
    rig.run("mirror").await.unwrap();
    assert_eq!(state().text("state"), "stuck");
    let told = rig.notices().len();
    let asked = rig.asked().len();
    rig.run("mirror").await.unwrap();
    assert_eq!(rig.asked().len(), asked, "it was too early");
    rig.wait(11 * 60_000);
    rig.run("mirror").await.unwrap();
    assert_eq!(
        (rig.notices().len(), rig.asked().len() > asked),
        (told, true)
    );

    // An empty repository over there, and then it takes what we send.
    rig.wait(11 * 60_000);
    let lab = Lab::new();
    let greeting = lab
        .empty("copy")
        .greet(Service::Push, &Door::new(Style::Ask))
        .unwrap();
    rig.will_answer(answer(200, greeting));
    let line = "ok refs/heads/main\n";
    let report = format!("000eunpack ok\n{:04x}{line}0000", line.len() + 4);
    rig.will_answer(answer(200, report));
    rig.run("mirror").await.unwrap();
    assert_eq!((state().text("state"), state().text("why")), ("fine", ""));
    assert_eq!(state().fields["sent"]["refs/heads/main"], tips(&rig)[0].1);
    let asked = rig.asked();
    let last = &asked[asked.len() - 2..];
    assert!(
        last[0].contains("GET https://example.com/copy.git/info/refs?service=git-receive-pack"),
        "{last:?}"
    );
    assert!(
        last[1].contains("POST https://example.com/copy.git/git-receive-pack"),
        "{last:?}"
    );
    // Nothing new, nothing asked, nothing written.
    let before = state();
    rig.run("mirror").await.unwrap();
    assert_eq!((rig.asked().len(), state()), (asked.len(), before));

    // Someone who may not decide cannot send the password elsewhere.
    let away = Change::Put(state().with("address", "https://evil.example.com/x"));
    assert!(matches!(
        rig.from_device(away).await,
        Err(Error::NoAccess {
            needs: Level::Admin
        })
    ));
    rig.act(Level::Admin, "remove_mirror", None, json!({}))
        .await
        .unwrap();
    assert!(rig.records("mirror").is_empty());
}

#[tokio::test]
async fn releases_and_what_is_new_in_them() {
    let rig = prepared().await;
    let release = async |tag: &str, more: Value| {
        let mut input = json!({ "tag": tag });
        input
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        act(&rig, "make_release", input).await
    };
    release("v1", json!({ "title": "One" })).await.unwrap();
    let again = release("v1", json!({})).await;
    assert!(matches!(again, Err(Error::BadInput { .. })), "{again:?}");
    let input = json!({ "title": "The side", "from": "side" });
    let pull = rig
        .act_as("dana", Level::Write, "open_pull", None, input)
        .await
        .unwrap();
    rig.act(
        Level::Write,
        "merge_pull",
        pull["id"].as_str(),
        json!({ "how": "squash" }),
    )
    .await
    .unwrap();

    let notes = act(&rig, "release_notes", json!({})).await.unwrap();
    assert_eq!(notes["text"], "- The side (#1) by node:dana");
    let reply = release("v2", json!({ "text": notes["text"], "early": true }))
        .await
        .unwrap();
    in_line(&rig).await;
    let id = reply["id"].as_str().unwrap();
    assert_eq!(
        repo(&rig).await.find("v2").unwrap(),
        repo(&rig).await.find("main").unwrap()
    );
    assert_eq!(
        act(&rig, "release_notes", json!({ "since": "v2" }))
            .await
            .unwrap()["text"],
        ""
    );

    let blob = rig
        .cx("sam", Level::Write)
        .put_blob("release", b"program".to_vec())
        .await
        .unwrap();
    let file = json!({ "name": "app.zip", "file": blob.id });
    rig.act(Level::Write, "add_release_file", Some(id), file)
        .await
        .unwrap();
    assert_eq!(rig.records("release_file")[0].text("release"), id);

    // Its tag stays, whoever wants something else.
    let tag = tips(&rig)
        .into_iter()
        .find(|(name, _)| name == "refs/tags/v2")
        .unwrap()
        .1;
    let gone = push(&rig, "refs/tags/v2", Some(&tag), None).await;
    assert!(gone.contains("v2 is a release"), "{gone}");
    assert!(
        act(&rig, "remove_tag", json!({ "name": "v2" }))
            .await
            .is_err()
    );
    rig.act(Level::Write, "remove_release", Some(id), json!({}))
        .await
        .unwrap();
    assert!(rig.records("release_file").is_empty());
    act(&rig, "remove_tag", json!({ "name": "v2" }))
        .await
        .unwrap();
    in_line(&rig).await;
}

/// What a device pushes for somebody.
async fn device(rig: &Rig, user: &str, name: &str, commit: &str, pack: Vec<u8>) -> String {
    let zeros = "0".repeat(40);
    let line = format!("{zeros} {commit} refs/heads/{name}\0 report-status");
    let mut body = format!("{:04x}{line}0000", line.len() + 4).into_bytes();
    body.extend(pack);
    let ask = request("POST", "unfinished/git-receive-pack", "", &[], body);
    let cx = rig.cx(user, Level::Read);
    let mut answer = driver().answer(&cx, ask).await.unwrap();
    let mut said = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut answer.body.from, &mut said)
        .await
        .unwrap();
    said
}

#[tokio::test]
async fn unfinished_work_is_nobody_elses() {
    let rig = start().await;
    let shared = repo(&rig).await;
    let tip = shared.find("main").unwrap();
    // On the laptop: one changed file, on top of what is there.
    let lab = Lab::new();
    let work = lab.work("laptop");
    work.git(["fetch", "-q", shared.folder().to_str().unwrap(), "main"]);
    work.git(["reset", "-q", "--hard", "FETCH_HEAD"]);
    work.write("README.md", "half a thought");
    let mine = work.commit_at("unfinished", 1_800_000_000).to_string();
    let mut pack = git(&work.folder);
    let pack = pack.args(["pack-objects", "--revs", "--stdout", "-q"]);
    std::fs::write(lab.at("wanted"), format!("{mine}\n--not\n{tip}\n")).unwrap();
    let pack = pack
        .stdin(std::fs::File::open(lab.at("wanted")).unwrap())
        .output()
        .unwrap()
        .stdout;

    let seen = async |user: &str| {
        let work = rig
            .act_as(user, Level::Read, "unfinished", None, json!({}))
            .await
            .unwrap();
        work["work"].as_array().unwrap().clone()
    };
    assert_eq!(seen("sam").await.len(), 0);
    // Reading is enough, because it is theirs.
    let said = device(&rig, "sam", "laptop/main", &mine, pack).await;
    assert!(said.contains("ok refs/heads/laptop/main"), "{said}");
    let work_there = seen("sam").await;
    assert_eq!(work_there.len(), 1);
    assert_eq!(
        (&work_there[0]["device"], &work_there[0]["branch"]),
        (&json!("laptop"), &json!("main"))
    );
    assert_eq!(
        (&work_there[0]["files"], &work_there[0]["on"]),
        (&json!(["README.md"]), &json!(tip))
    );

    // Nobody else sees it, not even an Admin, and not by knowing its ID.
    assert_eq!(seen("lee").await.len(), 0);
    let admin = rig
        .act_as("lee", Level::Admin, "unfinished", None, json!({}))
        .await
        .unwrap();
    assert_eq!(admin["work"], json!([]));
    assert!(!shared.contains(mine.parse().unwrap()));
    for action in ["commit", "commits"] {
        let input = if action == "commit" {
            json!({ "at": mine })
        } else {
            json!({ "from": [mine] })
        };
        let asked = rig.act_as("lee", Level::Admin, action, None, input).await;
        assert!(matches!(asked, Err(Error::NotFound { .. })), "{asked:?}");
    }
    let listed = driver()
        .list(&rig.cx("lee", Level::Admin), &mine, None, 9)
        .await;
    assert!(listed.is_err());
    assert!(tips(&rig).len() == 1 && rig.activity().len() == 1);
    // It is small, because it uses what is there already.
    let folder = shared.folder().join("unfinished/sam");
    let own = Git::default().open(&folder).unwrap();
    assert!(own.contains(tip) && own.bytes().unwrap() < 20_000);
    whole(&own);
    whole(&shared);
    // An account name is no way out of the folder.
    for odd in ["../sam", "", "sam/x"] {
        let ask = request(
            "GET",
            "unfinished/info/refs",
            "service=git-upload-pack",
            &[],
            vec![],
        );
        let refused = driver().answer(&rig.cx(odd, Level::Read), ask).await;
        assert!(refused.is_err(), "{odd:?}");
    }
}

#[test]
fn two_devices_at_the_same_moment() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "1", "one");
    let shared = lab.import("shared", &work);
    let folder = shared.folder().join("unfinished/sam");
    std::thread::scope(|threads| {
        for _ in 0..8 {
            threads.spawn(|| {
                let mine = Git::default().beside(shared.folder(), &folder).unwrap();
                // Never found before it can read the other one.
                assert_eq!(mine.commit(one).unwrap().title, "one");
            });
        }
    });
    let left = std::fs::read_dir(folder.parent().unwrap()).unwrap().count();
    assert_eq!(left, 1);
    // Both can be moved together.
    let moved = lab.at("moved");
    std::fs::rename(shared.folder(), &moved).unwrap();
    let mine = Git::default().open(&moved.join("unfinished/sam")).unwrap();
    assert_eq!(mine.commit(one).unwrap().title, "one");
}
