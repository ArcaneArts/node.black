//! The life of a pull request.

use crate::support::*;
use crate::*;

/// Opens one from `side` as Dana, and gives its ID.
async fn opened(rig: &Rig) -> String {
    let input = json!({ "title": "Side", "from": "side" });
    let reply = rig
        .act_as("dana", Level::Write, "open_pull", None, input)
        .await
        .unwrap();
    reply["id"].as_str().unwrap().to_owned()
}

async fn on(rig: &Rig, pull: &str, action: &str, input: Value) -> Result<Value> {
    rig.act(Level::Write, action, Some(pull), input).await
}

async fn review(rig: &Rig, user: &str, level: Level, pull: &str, says: &str) -> Result<Value> {
    let input = json!({ "says": says, "text": "because" });
    rig.act_as(user, level, "review", Some(pull), input).await
}

fn pull(rig: &Rig) -> Record {
    rig.records("pull").pop().unwrap()
}

/// Changes a file on a branch, as a push would.
async fn commit(rig: &Rig, branch: &str, name: &str, text: &str) -> Id {
    let repo = repo(rig).await;
    let by = person("Lee");
    let seen = repo.branch(branch).unwrap();
    let edits = [git::Edit {
        path: name.parse().unwrap(),
        to: Content::Bytes(text.into()),
    }];
    let new = NewCommit {
        branch,
        seen,
        author: &by,
        committer: &by,
        message: name,
        edits: &edits,
    };
    let id = repo.commit_files(&new).unwrap();
    rig.settle().await.unwrap();
    id
}

async fn rule(rig: &Rig, rule: Value) {
    rig.act(Level::Admin, "add_rule", None, rule).await.unwrap();
}

async fn text_of(rig: &Rig, at: &str) -> String {
    ask(&repo(rig).await, ["show", at])
}

#[tokio::test]
async fn from_opening_to_merging() {
    for how in ["merge", "squash", "rebase"] {
        let rig = prepared().await;
        let id = opened(&rig).await;
        assert_eq!(
            (pull(&rig).number("number"), pull(&rig).text("into")),
            (Some(1), "main")
        );
        // Not twice, not from nowhere, and not with nothing in it.
        for (from, into) in [
            ("side", "main"),
            ("nope", "main"),
            ("side", "nope"),
            ("main", "main"),
        ] {
            let input = json!({ "title": "x", "from": from, "into": into });
            let refused = act(&rig, "open_pull", input).await;
            assert!(
                matches!(refused, Err(Error::BadInput { .. })),
                "{from} {into}: {refused:?}"
            );
        }
        // More commits on the branch belong to it.
        let head = commit(&rig, "side", "more", "x").await;
        assert_eq!(pull(&rig).text("head"), head.to_string());

        let state = on(&rig, &id, "pull_state", json!({ "how": how }))
            .await
            .unwrap();
        assert_eq!((&state["ahead"], &state["behind"]), (&json!(2), &json!(1)));
        assert_eq!(
            (&state["merges"], &state["missing"]),
            (&json!("clean"), &json!([]))
        );

        let late = json!({ "how": how, "seen": "1".repeat(40) });
        assert!(matches!(
            on(&rig, &id, "merge_pull", late).await,
            Err(Error::Conflict { .. })
        ));
        let input = json!({ "how": how, "seen": head });
        let reply = on(&rig, &id, "merge_pull", input.clone()).await.unwrap();
        in_line(&rig).await;
        // Taken back, and once more.
        let repo = repo(&rig).await;
        rig.undo_by_driver().await.unwrap();
        in_line(&rig).await;
        assert_eq!(pull(&rig).text("state"), "open");
        assert!(ask(&repo, ["ls-tree", "main", "side.txt"]).is_empty());
        drop(reply);
        let reply = on(&rig, &id, "merge_pull", input).await.unwrap();
        in_line(&rig).await;
        let merged = repo.commit(repo.find("main").unwrap()).unwrap();
        let after = pull(&rig);
        assert_eq!(reply["commit"], merged.id.to_string());
        for (field, value) in [
            ("state", "merged"),
            ("how", how),
            ("by", "sam"),
            ("merged", &merged.id.to_string()),
        ] {
            assert_eq!(after.text(field), value, "{how}");
        }
        let committer = if how == "rebase" { "Lee" } else { "sam" };
        match how {
            "merge" => assert_eq!(merged.title, "Merge pull request #1: Side"),
            "squash" => {
                assert_eq!(
                    (&merged.title[..], &merged.author.name[..]),
                    ("Side (#1)", "Dana")
                );
                // Dana wrote one of the commits, and Lee the other.
                assert_eq!(merged.body, "Co-authored-by: Lee <lee@example.com>");
            }
            _ => assert_eq!(
                (&merged.author.name[..], &merged.title[..]),
                (committer, "more")
            ),
        }
        assert_eq!(text_of(&rig, "main:side.txt").await, "one\ntwo\nthree");
        // It can still be shown the way it was.
        let state = on(&rig, &id, "pull_state", json!({})).await.unwrap();
        let input = json!({ "from": state["base"], "to": state["head"] });
        let changes = act(&rig, "changes", input.clone()).await.unwrap();
        assert_eq!(changes["total"], 2, "{input}");
        assert!(on(&rig, &id, "merge_pull", input).await.is_err());
        assert!(
            rig.activity()
                .contains(&"merged pull request 1, Side".to_owned())
        );
        assert!(
            rig.notices()
                .contains(&(To::User("dana".into()), "Side was merged".into()))
        );
    }
}

#[tokio::test]
async fn a_merge_that_was_cut_off_is_still_a_merge() {
    for how in ["merge", "squash", "rebase"] {
        let rig = prepared().await;
        let id = opened(&rig).await;
        let cx = rig.cx("lee", Level::Write);
        let call = Call {
            action: "merge_pull".into(),
            on: Some(pull(&rig)),
            input: json!({ "how": how }).as_object().unwrap().clone(),
            ..Call::default()
        };
        // The branch has moved, and then the program died.
        drop(driver().act(&cx, &call).await.unwrap());
        assert_eq!(pull(&rig).text("state"), "open");
        rig.settle().await.unwrap();
        in_line(&rig).await;
        let after = pull(&rig);
        assert_eq!(
            (after.id.as_str(), after.text("state")),
            (id.as_str(), "merged"),
            "{how}"
        );
        assert_eq!((after.text("how"), after.text("by")), (how, "lee"));
        let before = after.clone();
        rig.settle().await.unwrap();
        assert_eq!(pull(&rig), before);
    }
}

#[tokio::test]
async fn merged_by_hand_and_branches_that_go_away() {
    let rig = prepared().await;
    opened(&rig).await;
    // Somebody merged on their own computer, and pushed the result.
    let git = repo(&rig).await.used_by("lee");
    let (main, side) = (git.find("main").unwrap(), git.find("side").unwrap());
    let lee = person("Lee");
    let merge = git::Merge {
        into: "main",
        seen: main,
        from: side,
        how: git::How::Merge,
        author: &lee,
        by: &lee,
        message: "by hand",
        solved: &[],
        turned: false,
        why: "push",
    };
    git.merge(&merge).unwrap();
    rig.settle().await.unwrap();
    assert_eq!(
        (pull(&rig).text("state"), pull(&rig).text("by")),
        ("merged", "lee")
    );

    // Without its branch there is nothing left to merge.
    let rig = prepared().await;
    let id = opened(&rig).await;
    act(&rig, "remove_branch", json!({ "name": "side" }))
        .await
        .unwrap();
    assert_eq!(pull(&rig).text("state"), "closed");
    assert!(!pull(&rig).text("base").is_empty());
    assert!(matches!(
        on(&rig, &id, "reopen_pull", json!({})).await,
        Err(Error::BadInput { .. })
    ));
    rig.undo_by_driver().await.unwrap();
    assert_eq!(pull(&rig).text("state"), "open");
    in_line(&rig).await;

    on(&rig, &id, "close_pull", json!({})).await.unwrap();
    let newer = commit(&rig, "side", "later", "x").await;
    on(&rig, &id, "reopen_pull", json!({})).await.unwrap();
    assert_eq!(pull(&rig).text("head"), newer.to_string());
}

#[tokio::test]
async fn what_a_protected_branch_asks_for() {
    let rig = prepared().await;
    let id = opened(&rig).await;
    rule(
        &rig,
        json!({
            "branches": "main", "through_pull": true, "approvals": 1, "fresh": true,
            "checks": ["tests"], "ways": ["squash"],
        }),
    )
    .await;
    let why = async |input: Value| match on(&rig, &id, "merge_pull", input).await {
        Err(Error::BadInput { why, .. }) => why,
        other => panic!("{other:?}"),
    };
    let missing = "0 of 1 approvals, tests is not reported";
    assert_eq!(why(json!({})).await, missing);
    assert_eq!(
        why(json!({ "how": "merge" })).await,
        format!("this branch only takes squash, {missing}")
    );

    // Nobody approves their own, and somebody who may only read does not count.
    assert!(
        review(&rig, "dana", Level::Write, &id, "approved")
            .await
            .is_err()
    );
    review(&rig, "claude", Level::Read, &id, "approved")
        .await
        .unwrap();
    assert_eq!(why(json!({})).await, missing);
    review(&rig, "sam", Level::Write, &id, "approved")
        .await
        .unwrap();
    review(&rig, "lee", Level::Write, &id, "changes")
        .await
        .unwrap();
    let report = async |state: &str| {
        let input = json!({ "commit": pull(&rig).text("head"), "name": "tests", "state": state });
        act(&rig, "report_check", input).await.unwrap();
    };
    report("failed").await;
    assert_eq!(
        why(json!({})).await,
        "somebody wants changes, tests is failed"
    );
    assert!(
        rig.notices()
            .contains(&(To::User("dana".into()), "reported that tests failed on Side".into()))
    );
    report("passed").await;
    assert_eq!(rig.records("check").len(), 1);
    // The last word counts.
    review(&rig, "lee", Level::Write, &id, "approved")
        .await
        .unwrap();
    assert_eq!(
        on(&rig, &id, "pull_state", json!({})).await.unwrap()["missing"],
        json!([])
    );

    // Something new, that nobody has looked at.
    commit(&rig, "side", "sneaky", "x").await;
    assert_eq!(why(json!({})).await, missing);
    review(&rig, "sam", Level::Write, &id, "approved")
        .await
        .unwrap();
    report("passed").await;
    on(&rig, &id, "change_pull", json!({ "draft": true }))
        .await
        .unwrap();
    assert_eq!(why(json!({})).await, "it is a draft");
    on(&rig, &id, "change_pull", json!({ "draft": false }))
        .await
        .unwrap();
    on(&rig, &id, "merge_pull", json!({})).await.unwrap();
    assert_eq!(pull(&rig).text("how"), "squash");
}

#[tokio::test]
async fn what_a_device_cannot_claim() {
    let rig = prepared().await;
    let id = opened(&rig).await;
    let with = |field: &str, value: Value| Change::Put(pull(&rig).with(field, value));
    for lie in [
        with("author", "sam".into()),
        with("number", 7.into()),
        with("state", "merged".into()),
    ] {
        assert!(
            rig.from_device_of("sam", lie.clone()).await.is_err(),
            "{lie:?}"
        );
    }
    // An older commit, which people had approved.
    let old = repo(&rig).await.find("v1").unwrap().to_string();
    let lie = rig.from_device_of("sam", with("head", old.into())).await;
    assert!(matches!(lie, Err(Error::Conflict { .. })), "{lie:?}");
    let forged = with("merged", pull(&rig).text("head").into());
    let Change::Put(forged) = forged else {
        panic!()
    };
    let forged = Change::Put(forged.with("state", "merged"));
    assert!(matches!(
        rig.from_device_of("sam", forged).await,
        Err(Error::Conflict { .. })
    ));
    let mut twin = pull(&rig).with("author", "sam");
    twin.id = "twin".into();
    assert!(matches!(
        rig.from_device_of("sam", Change::Put(twin)).await,
        Err(Error::Conflict { .. })
    ));

    // Someone who may only read says that their approval counts.
    let review = Record::new("review", "r1")
        .with("pull", id.as_str())
        .with("who", "claude")
        .with("says", "approved")
        .with("commit", "x")
        .with("at", 1)
        .with("counts", true);
    let reader = rig.cx("claude", Level::Read);
    let forged = Outcome::default()
        .say("approved", &pull(&rig))
        .put(review.clone());
    let refused = rig.save_for_test(&reader, forged).await;
    assert!(
        matches!(
            refused,
            Err(Error::NoAccess {
                needs: Level::Write
            })
        ),
        "{refused:?}"
    );
    let honest = Outcome::default()
        .say("approved", &pull(&rig))
        .put(review.with("counts", false));
    rig.save_for_test(&reader, honest).await.unwrap();
}

/// Both branches change the same line of the same file.
async fn fighting() -> (Rig, String) {
    let rig = prepared().await;
    let id = opened(&rig).await;
    commit(&rig, "side", "README.md", "# theirs\n").await;
    commit(&rig, "main", "README.md", "# ours\n").await;
    (rig, id)
}

#[tokio::test]
async fn conflicts_are_shown_and_solved() {
    let answer = json!([{ "files": [{ "path": "README.md", "text": "# both\n" }] }]);
    for way in ["merge_pull", "catch_up_pull"] {
        let (rig, id) = fighting().await;
        let state = on(&rig, &id, "pull_state", json!({})).await.unwrap();
        assert_eq!(
            (&state["merges"], &state["conflicts"]),
            (&json!("conflicts"), &json!(1))
        );
        let found = on(&rig, &id, "conflicts", json!({})).await.unwrap();
        let file = &found["conflicts"]["files"][0];
        assert_eq!(
            (&file["paths"][0], &file["kind"]),
            (&json!("README.md"), &json!("contents"))
        );
        assert_eq!(file["parts"][0]["choice"]["theirs"], "# theirs\n");
        assert!(matches!(
            on(&rig, &id, way, json!({})).await,
            Err(Error::Conflict { .. })
        ));
        in_line(&rig).await;

        let solved = json!({ "solved": answer });
        let left = on(&rig, &id, "conflicts", solved.clone()).await.unwrap();
        assert_eq!(left["conflicts"], Value::Null);
        on(&rig, &id, way, solved).await.unwrap();
        in_line(&rig).await;
        if way == "merge_pull" {
            assert_eq!(text_of(&rig, "main:README.md").await, "# both");
        } else {
            // It is on the branch now, and merging is only a press.
            assert_eq!(text_of(&rig, "side:README.md").await, "# both");
            let state = on(&rig, &id, "pull_state", json!({})).await.unwrap();
            assert_eq!(
                (&state["merges"], &state["behind"]),
                (&json!("clean"), &json!(0))
            );
            assert!(matches!(
                on(&rig, &id, way, json!({})).await,
                Err(Error::BadInput { .. })
            ));
        }
        rig.undo_by_driver().await.unwrap();
        in_line(&rig).await;
    }
}

#[tokio::test]
async fn suggestions_find_their_lines_again() {
    let rig = prepared().await;
    let id = opened(&rig).await;
    let text = "one\ntwo\nthree\nfour\r\nfive\nsix\nseven";
    let old = commit(&rig, "side", "side.txt", text).await.to_string();
    // Since the comment, lines were added above and the file has another name.
    commit(
        &rig,
        "side",
        "side.txt",
        &format!("zero\nand a half\n{text}"),
    )
    .await;
    act_at(
        &rig,
        "move_file",
        "side/side.txt",
        json!({ "to": "src/new name.txt" }),
    )
    .await
    .unwrap();
    let place = |line: u32, count: u32, text: &str| json!({ "path": "side.txt", "commit": old, "line": line, "count": count, "text": text, "by": "lee" });
    let places = json!({ "places": [place(2, 2, ""), place(9, 1, ""), json!({}), json!({
        "path": "README.md", "commit": old, "line": 1, "side": "old",
    })] });
    let found = on(&rig, &id, "follow_lines", places).await.unwrap();
    let head = pull(&rig).text("head").to_owned();
    assert_eq!(
        found["places"][0],
        json!({ "path": "src/new name.txt", "commit": head, "line": 4, "count": 2 })
    );
    assert_eq!(
        (&found["places"][1], &found["places"][2]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(found["places"][3]["line"], 1);

    let apply = async |all: Value| {
        on(
            &rig,
            &id,
            "apply_suggestions",
            json!({ "suggestions": all }),
        )
        .await
    };
    let twice = apply(json!([place(1, 2, "x"), place(2, 1, "y")])).await;
    assert!(matches!(twice, Err(Error::BadInput { .. })), "{twice:?}");
    let now = |line: u32, text: &str| {
        json!({
            "path": "src/new name.txt", "commit": head, "line": line, "text": text,
        })
    };
    apply(json!([
        place(3, 1, ""),
        place(1, 1, "ONE\nand more"),
        now(6, "FOUR\nmore"),
        now(9, "SEVEN")
    ]))
    .await
    .unwrap();
    in_line(&rig).await;
    let repo = repo(&rig).await;
    let tip = repo.find("side").unwrap();
    let entry = repo.entry(tip, &path("src/new name.txt")).unwrap();
    let text = String::from_utf8(repo.read(entry.id, 1000).unwrap()).unwrap();
    assert_eq!(
        text,
        "zero\nand a half\nONE\nand more\ntwo\nFOUR\r\nmore\r\nfive\nsix\nSEVEN"
    );
    assert_eq!(
        repo.commit(tip).unwrap().body,
        "Co-authored-by: Lee <lee@example.com>"
    );
    assert_eq!(pull(&rig).text("head"), tip.to_string());
    // The line it was about is not what it was.
    let late = apply(json!([place(1, 1, "again")])).await;
    assert!(matches!(late, Err(Error::Conflict { .. })), "{late:?}");
}

#[tokio::test]
async fn people_hear_what_is_for_them() {
    let rig = prepared().await;
    let input = json!({
        "title": "Side", "from": "side", "draft": true, "reviewers": ["lee"],
        "text": "For node:claude, about node:sam#event/x and node:nobody.",
    });
    let reply = rig
        .act_as("dana", Level::Write, "open_pull", None, input)
        .await
        .unwrap();
    let id = reply["id"].as_str().unwrap();
    let told = |user: &str| {
        let all = rig
            .notices()
            .into_iter()
            .filter(|(to, _)| *to == To::User(user.into()));
        all.map(|(_, text)| text).collect::<Vec<_>>()
    };
    assert_eq!(told("claude").len(), 1);
    assert!(told("claude")[0].contains("mentioned you in Side: For node:claude"));
    assert_eq!(
        (told("lee").len(), told("sam").len(), told("nobody").len()),
        (0, 0, 0)
    );
    // A draft bothers nobody. Now it is ready.
    let dana = async |input| {
        rig.act_as("dana", Level::Write, "change_pull", Some(id), input)
            .await
    };
    dana(json!({ "draft": false })).await.unwrap();
    assert_eq!(told("lee").len(), 1);
    dana(json!({ "reviewers": ["lee", "sam"], "text": "For node:claude and node:lee" }))
        .await
        .unwrap();
    assert_eq!(
        (told("lee").len(), told("sam").len(), told("claude").len()),
        (2, 1, 1)
    );
    review(&rig, "lee", Level::Read, id, "changes")
        .await
        .unwrap();
    assert!(told("dana")[0].ends_with("wants changes to Side"));

    // What someone has looked at is theirs alone.
    let seen = json!({ "path": "side.txt", "contents": "abc", "on": true });
    rig.act_as("lee", Level::Read, "view_file", Some(id), seen)
        .await
        .unwrap();
    let mine = async |user: &str| {
        let cx = rig.cx(user, Level::Read);
        cx.records(&Query::of("viewed", 9)).await.unwrap().len()
    };
    assert_eq!((mine("lee").await, mine("dana").await), (1, 0));
}

#[tokio::test]
async fn an_approval_is_for_one_branch() {
    let rig = prepared().await;
    act(&rig, "make_branch", json!({ "name": "dev" }))
        .await
        .unwrap();
    rule(&rig, json!({ "branches": "main", "approvals": 1 })).await;
    let input = json!({ "title": "Side", "from": "side", "into": "dev" });
    let reply = rig
        .act_as("dana", Level::Write, "open_pull", None, input)
        .await
        .unwrap();
    let id = reply["id"].as_str().unwrap();
    review(&rig, "lee", Level::Write, id, "approved")
        .await
        .unwrap();
    // It was fine for dev. Nobody said anything about main.
    on(&rig, id, "change_pull", json!({ "into": "main" }))
        .await
        .unwrap();
    let refused = on(&rig, id, "merge_pull", json!({})).await;
    assert!(
        matches!(refused, Err(Error::BadInput { .. })),
        "{refused:?}"
    );
    review(&rig, "lee", Level::Write, id, "approved")
        .await
        .unwrap();
    on(&rig, id, "merge_pull", json!({})).await.unwrap();
}

/// Somebody chooses for a while, and others push. What they said is about the
/// commits they looked at, and about nothing else.
#[tokio::test]
async fn answers_are_about_the_commits_somebody_looked_at() {
    let solved = json!([{ "files": [{ "path": "README.md", "text": "# both\n" }] }]);
    for pushed_to in ["side", "main"] {
        let (rig, id) = fighting().await;
        let found = on(&rig, &id, "conflicts", json!({ "how": "merge" })).await;
        let found = found.unwrap();
        let answer = json!({
            "solved": solved, "seen": found["head"], "seen_into": found["into"],
        });
        // The same file, on either branch.
        commit(&rig, pushed_to, "README.md", "# newer, from Lee\n").await;
        for way in ["catch_up_pull", "merge_pull"] {
            let late = on(&rig, &id, way, answer.clone()).await;
            assert!(
                matches!(late, Err(Error::Conflict { .. })),
                "{way}: {late:?}"
            );
        }
        let at = format!("{pushed_to}:README.md");
        assert_eq!(text_of(&rig, &at).await, "# newer, from Lee");

        let found = on(&rig, &id, "conflicts", json!({ "how": "merge" })).await;
        let found = found.unwrap();
        let answer = json!({
            "solved": solved, "seen": found["head"], "seen_into": found["into"],
        });
        on(&rig, &id, "catch_up_pull", answer).await.unwrap();
        assert_eq!(text_of(&rig, "side:README.md").await, "# both");
        in_line(&rig).await;
    }
}

/// `into` and `from` are the branches of the pull request, whichever way it is
/// brought together.
#[tokio::test]
async fn a_side_is_named_after_its_branch() {
    for (way, branch) in [("merge_pull", "main"), ("catch_up_pull", "side")] {
        for (side, text) in [
            ("into", "# ours"),
            ("from", "# theirs"),
            ("both", "# ours\n# theirs"),
        ] {
            for solved in [
                json!([{ "files": [{ "path": "README.md", "take": side }] }]),
                json!([{ "rest": side }]),
            ] {
                let (rig, id) = fighting().await;
                let input = json!({ "solved": solved });
                let left = on(&rig, &id, "conflicts", input.clone()).await.unwrap();
                assert_eq!(
                    (&left["conflicts"], &left["total"]),
                    (&Value::Null, &json!(0))
                );
                on(&rig, &id, way, input).await.unwrap();
                let now = text_of(&rig, &format!("{branch}:README.md")).await;
                assert_eq!(now, text, "{way} {side} {solved}");
            }
        }
    }
    let (rig, id) = fighting().await;
    for wrong in [
        json!([{ "rest": "ours" }]),
        json!([{ "files": [{ "path": "README.md", "take": 1 }] }]),
    ] {
        let refused = on(&rig, &id, "catch_up_pull", json!({ "solved": wrong })).await;
        assert!(
            matches!(refused, Err(Error::BadInput { .. })),
            "{refused:?}"
        );
    }
}

#[tokio::test]
async fn conflicts_come_in_pages() {
    let (rig, id) = fighting().await;
    for (branch, text) in [("side", "theirs"), ("main", "ours")] {
        for name in ["a", "b", "c"] {
            commit(&rig, branch, name, text).await;
        }
    }
    let page = async |skip: u64, limit: u64| {
        let input = json!({ "skip": skip, "limit": limit });
        let found = on(&rig, &id, "conflicts", input).await.unwrap();
        let files = found["conflicts"]["files"].as_array().unwrap().clone();
        assert!(
            files.iter().all(|file| file["parts"].is_array()),
            "{files:?}"
        );
        let names: Vec<_> = files.iter().map(|file| file["paths"][0].clone()).collect();
        (json!(names), found["total"].clone(), found["more"].clone())
    };
    let (first, total, more) = page(0, 3).await;
    assert_eq!(
        (first, total, more),
        (json!(["README.md", "a", "b"]), json!(4), json!(true))
    );
    let (last, total, more) = page(3, 3).await;
    assert_eq!((last, total, more), (json!(["c"]), json!(4), json!(false)));
}
