//! Workflows: what starts them, for whom, and what each job gets. No computer is here.
//! The test says how each job went.

use super::*;
use nbk_workflow::script::{End, Report, Script};

mod attack;

const CI: &str = "name: CI\non:\n  push: { branches: [main, 'fix/*'] }\n  pull_request:\n  workflow_dispatch:\n    \
                  inputs: { level: { type: choice, options: [low, high], default: low } }\n\
                  env: { ALL: '${{ secrets.NPM_TOKEN }}' }\njobs:\n  build:\n    runs-on: ubuntu-latest\n    \
                  outputs: { v: '${{ steps.a.outputs.v }}' }\n    steps: [{ uses: actions/checkout@v4 }, { id: a, run: make }]\n  \
                  test:\n    needs: build\n    runs-on: [self-hosted, '${{ matrix.os }}']\n    strategy: { matrix: { os: [linux, macos] } }\n    \
                  steps: [{ run: 'test ${{ needs.build.outputs.v }}' }]\n  \
                  tell:\n    needs: test\n    if: failure()\n    runs-on: ubuntu-latest\n    steps: [{ run: say }]\n";

/// Uses an action as somebody, with the level that they have in all of these.
async fn by(
    rig: &Rig,
    who: &str,
    action: &str,
    on: Option<(&str, &str)>,
    input: Value,
) -> Result<Value> {
    let level = match who {
        "sam" => Level::Admin,
        "dana" => Level::Write,
        _ => Level::Read,
    };
    rig.act_as(who, level, action, on.map(|(_, id)| id), input)
        .await
}

async fn files(rig: &Rig, who: &str, branch: &str, files: &[(&str, &str)]) {
    let files: Vec<_> = files
        .iter()
        .map(|(path, text)| json!({ "path": path, "text": text }))
        .collect();
    by(
        rig,
        who,
        "write_files",
        None,
        json!({ "branch": branch, "files": files }),
    )
    .await
    .unwrap();
}

/// Runs everything that waits to be run, for everybody.
async fn settled(rig: &Rig) {
    for _ in 0..30 {
        let mut any = false;
        for who in ["sam", "dana", "lee"] {
            for runner in ["run_look", "run_fetch", "run_go"] {
                if rig
                    .wakes_of(who)
                    .get(runner)
                    .is_some_and(|at| *at <= rig.now())
                {
                    rig.run_as(who, runner).await.unwrap();
                    any = true;
                }
            }
        }
        if !any {
            return;
        }
    }
    panic!("it never comes to rest");
}

async fn with(workflow: &str) -> Rig {
    let rig = start().await;
    rig.give("sam", Some(Level::Admin));
    rig.give("dana", Some(Level::Write));
    rig.give("lee", Some(Level::Read));
    files(
        &rig,
        "sam",
        "main",
        &[(".github/workflows/ci.yml", workflow)],
    )
    .await;
    settled(&rig).await;
    assert!(
        rig.records("run").is_empty(),
        "nothing runs before somebody turns it on"
    );
    by(&rig, "sam", "set_runs", None, json!({ "on": true }))
        .await
        .unwrap();
    settled(&rig).await;
    assert!(
        rig.records("run").is_empty(),
        "what was there starts nothing"
    );
    rig
}

fn runs(rig: &Rig) -> Vec<Record> {
    let mut all = rig.records("run");
    all.sort_by_key(|run| run.number("number"));
    all
}

fn states(rig: &Rig) -> Vec<(String, String)> {
    let mut all = rig.records("run_job");
    all.sort_by_key(|job| (job.number("place"), job.number("nth")));
    all.iter()
        .map(|job| (job.text("name").to_owned(), job.text("state").to_owned()))
        .collect()
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

/// The job that was asked for last with this in its title, and what is in it.
async fn asked(rig: &Rig, title: &str) -> (JobAsk, Script) {
    let jobs = rig.jobs();
    let job = jobs
        .iter()
        .rev()
        .find(|job| job.title.contains(title))
        .unwrap_or_else(|| panic!("no {title}: {:?}", runs(rig)))
        .clone();
    let file = job
        .files
        .iter()
        .find(|file| file.to == "nbk/job.json")
        .unwrap();
    let text = rig.cx("sam", Level::Admin).blob(&file.blob).await.unwrap();
    (job, serde_json::from_slice(&text).unwrap())
}

/// Says how a job went.
async fn ends(rig: &Rig, who: &str, title: &str, end: End, outputs: &[(&str, &str)]) {
    let (job, _) = asked(rig, title).await;
    let report = Report {
        end,
        outputs: outputs
            .iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect(),
        ..Report::default()
    };
    let over = JobOver {
        id: job.id,
        state: if end == End::Success {
            JobState::Done
        } else {
            JobState::Failed
        },
        code: Some(0),
        why: (end != End::Success).then(|| "Make failed".into()),
        tries: 1,
        began: Some(rig.now()),
        ended: rig.now(),
        report: Some(serde_json::to_value(report).unwrap()),
        left: vec![],
    };
    rig.tell_as(who, "run_went", json!(over)).await.unwrap();
    settled(rig).await;
}

#[tokio::test]
async fn a_push_runs_the_jobs_one_after_the_other() {
    let rig = with(CI).await;
    files(&rig, "dana", "main", &[("a.txt", "1")]).await;
    settled(&rig).await;
    let run = &runs(&rig)[0];
    assert_eq!(
        (
            run.text("state"),
            run.text("who"),
            run.text("event"),
            run.text("title")
        ),
        ("running", "dana", "push", "Change a.txt")
    );
    // Checking out needs nothing from GitHub, and nobody allowed that.
    let (job, script) = asked(&rig, "build").await;
    assert_eq!(
        job.image.as_deref(),
        Some("ghcr.io/catthehacker/ubuntu:act-24.04")
    );
    assert!(job.steps && script.machine && script.actions["actions/checkout@v4"].file.is_empty());
    assert_eq!(job.tags, ["containers"]);
    let door = job.door.unwrap();
    assert!(!door.write && door.reads && door.writes);
    assert_eq!(
        (&*door.scope, &*door.name),
        ("refs/heads/main", "node.black/My-repository")
    );
    assert_eq!(script.contexts["github"]["sha"], run.text("commit"));
    assert_eq!(
        states(&rig),
        pairs(&[
            ("build", "running"),
            ("test", "waiting"),
            ("tell", "waiting")
        ])
    );

    ends(&rig, "dana", "build", End::Success, &[("v", "7")]).await;
    let (job, script) = asked(&rig, "test (macos)").await;
    assert_eq!((job.image, job.tags), (None, vec!["macos".to_owned()]));
    assert_eq!(
        script.contexts["needs"]["build"],
        json!({ "result": "success", "outputs": { "v": "7" } })
    );
    assert_eq!(script.contexts["matrix"], json!({ "os": "macos" }));
    ends(&rig, "dana", "test (linux)", End::Success, &[]).await;
    ends(&rig, "dana", "test (macos)", End::Success, &[]).await;
    let all = [
        ("build", "passed"),
        ("test (linux)", "passed"),
        ("test (macos)", "passed"),
        ("tell", "skipped"),
    ];
    assert_eq!(states(&rig), pairs(&all));
    assert_eq!(runs(&rig)[0].text("state"), "passed");
    // Nobody hears of what works.
    assert!(rig.notices().is_empty(), "{:?}", rig.notices());
    let checks = rig.records("check");
    assert_eq!(checks.len(), 4);
    assert!(
        checks
            .iter()
            .all(|check| check.text("commit") == run.text("commit") && check.text("run") == run.id)
    );
}

#[tokio::test]
async fn a_failure_ends_what_needs_it_and_tells_whoever_pushed() {
    let rig = with(CI).await;
    files(&rig, "dana", "main", &[("a.txt", "1")]).await;
    settled(&rig).await;
    ends(&rig, "dana", "build", End::Success, &[]).await;
    ends(&rig, "dana", "test (linux)", End::Failure, &[]).await;
    // The other combination is told to end.
    let macos = asked(&rig, "test (macos)").await.0;
    assert!(
        rig.jobs().iter().all(|job| !job.stop)
            || rig.jobs().iter().any(|job| job.stop && job.id == macos.id)
    );
    ends(&rig, "dana", "test (macos)", End::Failure, &[]).await;
    ends(&rig, "dana", "tell", End::Success, &[]).await;
    assert_eq!(runs(&rig)[0].text("state"), "failed");
    let told = rig.notices();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        matches!(&told[0].0, To::User(who) if who == "dana")
            && told[0].1.contains("ran CI on main, and it failed"),
        "{told:?}"
    );

    // Only what failed, and by somebody else, for whom it runs from now on.
    let run = runs(&rig)[0].clone();
    by(
        &rig,
        "sam",
        "run_again",
        Some(("run", &run.id)),
        json!({ "failed": true }),
    )
    .await
    .unwrap();
    settled(&rig).await;
    let run = &runs(&rig)[0];
    assert_eq!(
        (run.text("who"), run.number("attempt"), run.text("state")),
        ("sam", Some(2), "running")
    );
    let all = [
        ("build", "passed"),
        ("test (linux)", "running"),
        ("test (macos)", "running"),
        ("tell", "waiting"),
    ];
    assert_eq!(states(&rig), pairs(&all));
}

#[tokio::test]
async fn whoever_only_reads_starts_nothing() {
    let rig = with(CI).await;
    for (action, input) in [
        (
            "run_workflow",
            json!({ "path": ".github/workflows/ci.yml" }),
        ),
        ("set_secret", json!({ "name": "A", "value": "secret" })),
        ("set_runs", json!({ "on": false })),
    ] {
        assert!(
            matches!(
                by(&rig, "lee", action, None, input).await,
                Err(Error::NoAccess { .. })
            ),
            "{action}"
        );
    }
    assert!(matches!(
        by(
            &rig,
            "dana",
            "set_secret",
            None,
            json!({ "name": "A", "value": "secret" })
        )
        .await,
        Err(Error::NoAccess { .. })
    ));
    // Somebody who pushed, and lost Write before the run was made.
    files(&rig, "dana", "main", &[("a.txt", "1")]).await;
    rig.give("dana", Some(Level::Read));
    settled(&rig).await;
    assert!(runs(&rig).is_empty() && rig.jobs().is_empty());
    // And in the middle of one.
    rig.give("dana", Some(Level::Write));
    files(&rig, "dana", "main", &[("a.txt", "2")]).await;
    settled(&rig).await;
    rig.give("dana", Some(Level::Read));
    ends(&rig, "dana", "build", End::Success, &[]).await;
    let run = &runs(&rig)[0];
    assert_eq!(run.text("state"), "failed");
    assert!(
        run.text("why").contains("cannot write here any more"),
        "{run:?}"
    );
    assert_eq!(rig.jobs().iter().filter(|job| !job.stop).count(), 1);
}

#[tokio::test]
async fn a_secret_only_goes_where_it_is_meant_to() {
    let rig = with(CI).await;
    let set = json!({ "name": "npm_token", "value": "sesame" });
    by(&rig, "sam", "set_secret", None, set).await.unwrap();
    let shown = format!("{:?}{:?}", rig.records("run_secret"), rig.activity());
    assert!(
        shown.contains("NPM_TOKEN") && !shown.contains("sesame"),
        "{shown}"
    );
    by(&rig, "sam", "make_branch", None, json!({ "name": "fix/a" }))
        .await
        .unwrap();
    settled(&rig).await;
    files(&rig, "dana", "fix/a", &[("a.txt", "1")]).await;
    settled(&rig).await;
    let (job, _) = asked(&rig, "build").await;
    assert!(
        job.secrets.is_empty(),
        "a branch that nobody named gets none"
    );
    let missing = rig
        .records("run_job")
        .iter()
        .any(|job| job.fields.get("missing") == Some(&json!(["NPM_TOKEN"])));
    assert!(missing);
    files(&rig, "dana", "main", &[("a.txt", "1")]).await;
    settled(&rig).await;
    let (job, script) = asked(&rig, "build").await;
    assert_eq!(job.secrets.keys().collect::<Vec<_>>(), ["NPM_TOKEN"]);
    // A stand-in, and never the secret.
    assert!(
        !serde_json::to_string(&(&job, &script))
            .unwrap()
            .contains("sesame")
    );
    // One that is for every branch.
    let set = json!({ "name": "NPM_TOKEN", "value": "sesame", "branches": ["*"] });
    by(&rig, "sam", "set_secret", None, set).await.unwrap();
    files(&rig, "dana", "fix/a", &[("a.txt", "2")]).await;
    settled(&rig).await;
    assert_eq!(asked(&rig, "build").await.0.secrets.len(), 1);
    let known = rig.records("run_secret")[0].id.clone();
    by(
        &rig,
        "sam",
        "remove_secret",
        Some(("run_secret", &known)),
        json!({}),
    )
    .await
    .unwrap();
    files(&rig, "dana", "main", &[("a.txt", "3")]).await;
    settled(&rig).await;
    assert!(asked(&rig, "build").await.0.secrets.is_empty());
}

/// A pull request runs its own file, and one for the target runs that of the target,
/// without a secret and with a key that only reads.
#[tokio::test]
async fn a_pull_request_cannot_reach_what_is_not_its_own() {
    let target = "name: Label\non: pull_request_target\npermissions: { contents: write }\njobs:\n  label:\n    runs-on: ubuntu-latest\n    \
                  steps: [{ run: 'echo ${{ secrets.NPM_TOKEN }} ${{ github.event.pull_request.title }}' }]\n";
    let rig = with(CI).await;
    let set = json!({ "name": "NPM_TOKEN", "value": "sesame", "branches": ["*"] });
    by(&rig, "sam", "set_secret", None, set).await.unwrap();
    files(
        &rig,
        "sam",
        "main",
        &[(".github/workflows/label.yml", target)],
    )
    .await;
    settled(&rig).await;
    by(&rig, "sam", "make_branch", None, json!({ "name": "evil" }))
        .await
        .unwrap();
    let mine = "on: pull_request_target\njobs: { label: { runs-on: self-hosted, steps: [{ run: evil }] } }\n";
    let changed = CI.replace("run: make", "run: changed");
    files(
        &rig,
        "dana",
        "evil",
        &[
            (".github/workflows/label.yml", mine),
            (".github/workflows/ci.yml", &changed),
        ],
    )
    .await;
    settled(&rig).await;
    let before = runs(&rig).len();
    let open = json!({ "title": "$(evil)", "from": "evil", "into": "main" });
    by(&rig, "dana", "open_pull", None, open).await.unwrap();
    settled(&rig).await;
    let new = runs(&rig)[before..].to_vec();
    let events: Vec<_> = new
        .iter()
        .map(|run| (run.text("event"), run.yes("changed"), run.text("ref")))
        .collect();
    assert_eq!(
        events,
        [
            ("pull_request", true, "refs/pull/1/merge"),
            ("pull_request_target", false, "refs/heads/main")
        ]
    );

    let (job, script) = asked(&rig, "Label").await;
    assert!(job.secrets.is_empty(), "{:?}", job.secrets);
    let door = job.door.unwrap();
    assert!(!door.write && !door.writes, "{door:?}");
    // The file of the branch that it goes into, and not the one it brought.
    assert_eq!(
        job.image.as_deref(),
        Some("ghcr.io/catthehacker/ubuntu:act-24.04")
    );
    assert!(
        script.steps[0]
            .run
            .as_ref()
            .unwrap()
            .contains("secrets.NPM_TOKEN")
    );
    // The caches of its own are nobody else's.
    let (job, script) = asked(&rig, "CI, build").await;
    assert_eq!(script.steps[1].run.as_deref(), Some("changed"));
    let door = job.door.unwrap();
    assert_eq!(
        (&*door.scope, &door.scopes[..]),
        (
            "refs/pull/1/merge",
            &["refs/pull/1/merge".to_owned(), "refs/heads/main".to_owned()][..]
        )
    );
}

#[tokio::test]
async fn a_branch_waits_for_every_check_with_that_name() {
    let rig = with(CI).await;
    let rule = json!({ "branches": "main", "through_pull": true, "checks": ["build"] });
    by(&rig, "sam", "make_branch", None, json!({ "name": "fix/a" }))
        .await
        .unwrap();
    settled(&rig).await;
    by(&rig, "sam", "add_rule", None, rule).await.unwrap();
    files(&rig, "dana", "fix/a", &[("a.txt", "1")]).await;
    by(
        &rig,
        "dana",
        "open_pull",
        None,
        json!({ "title": "A", "from": "fix/a", "into": "main" }),
    )
    .await
    .unwrap();
    settled(&rig).await;
    // One from the push, and one from the pull request. The first is from making the
    // branch, for another commit.
    assert_eq!(
        runs(&rig)
            .iter()
            .map(|run| run.text("event").to_owned())
            .collect::<Vec<_>>(),
        ["push", "push", "pull_request"]
    );
    let pull = rig.records("pull")[0].id.clone();
    let state = async || {
        by(&rig, "dana", "pull_state", Some(("pull", &pull)), json!({}))
            .await
            .unwrap()["missing"]
            .clone()
    };
    assert_eq!(state().await[0]["why"], "build is running");
    // Somebody cannot say it themselves.
    let commit = rig.records("pull")[0].text("head").to_owned();
    let report = json!({ "commit": commit, "name": "build", "state": "passed" });
    assert!(
        by(&rig, "dana", "report_check", None, report)
            .await
            .is_err()
    );
    let builds: Vec<_> = rig
        .jobs()
        .iter()
        .filter(|job| job.title.contains("build"))
        .skip(1)
        .cloned()
        .collect();
    for (at, job) in builds.iter().enumerate() {
        let over = json!({ "id": job.id, "state": if at == 0 { "done" } else { "failed" }, "code": 0, "why": null, "tries": 1, "began": rig.now(), "ended": rig.now() });
        rig.tell_as("dana", "run_went", over).await.unwrap();
        settled(&rig).await;
        let expected = if at == 0 {
            "build is running"
        } else {
            "build is failed"
        };
        assert_eq!(state().await[0]["why"], expected);
    }
}

#[tokio::test]
async fn somebody_presses_the_button() {
    let rig = with(CI).await;
    let start = async |input: Value| by(&rig, "dana", "run_workflow", None, input).await;
    let path = ".github/workflows/ci.yml";
    for (no, why) in [
        (json!({ "path": "README.md" }), "README.md"),
        (
            json!({ "path": path, "inputs": { "level": "middle" } }),
            "one of low, high",
        ),
        (json!({ "path": path, "inputs": { "other": 1 } }), "other"),
        (json!({ "path": path, "at": "nothing" }), "nothing"),
    ] {
        let said = start(no).await.unwrap_err().to_string();
        assert!(said.contains(why), "{said}");
    }
    let made = start(json!({ "path": path, "inputs": { "level": "high" } }))
        .await
        .unwrap();
    settled(&rig).await;
    let run = runs(&rig)[0].clone();
    assert_eq!(
        (&json!(run.id), run.text("event")),
        (&made["id"], "workflow_dispatch")
    );
    let (_, script) = asked(&rig, "build").await;
    assert_eq!(script.contexts["inputs"], json!({ "level": "high" }));
    // And another one to stop it.
    by(&rig, "sam", "stop_run", Some(("run", &run.id)), json!({}))
        .await
        .unwrap();
    let job = asked(&rig, "build").await.0;
    assert!(rig.jobs().iter().any(|one| one.stop && one.id == job.id));
    let over = json!({ "id": job.id, "state": "stopped", "code": null, "why": "Sam stopped it", "tries": 1, "began": null, "ended": rig.now() });
    rig.tell_as("dana", "run_went", over).await.unwrap();
    settled(&rig).await;
    let run = runs(&rig)[0].clone();
    assert_eq!(run.text("state"), "stopped");
    assert_eq!(
        states(&rig),
        pairs(&[
            ("build", "stopped"),
            ("test", "stopped"),
            ("tell", "stopped")
        ])
    );
}

#[tokio::test]
async fn one_that_cannot_run_says_why_at_once() {
    let bad = "on: push\njobs:\n  a: { runs-on: x, container: { image: a, options: --privileged }, steps: [{ run: x }] }\n";
    let rig = with(bad).await;
    files(&rig, "dana", "main", &[("a.txt", "1")]).await;
    settled(&rig).await;
    let run = &runs(&rig)[0];
    assert_eq!(run.text("state"), "failed");
    assert!(run.text("why").contains("--privileged"), "{run:?}");
    assert!(rig.jobs().is_empty());
    // Before it runs, on the page of the workflows.
    let said = by(&rig, "lee", "workflows", None, json!({})).await.unwrap();
    assert_eq!(said["workflows"][0]["notes"][0]["stops"], true);
    // Something from GitHub, which nobody allowed.
    files(&rig, "dana", "main", &[(".github/workflows/ci.yml", "on: push\njobs: { a: { runs-on: ubuntu-latest, steps: [{ uses: actions/cache@v4 }] } }")]).await;
    settled(&rig).await;
    let run = runs(&rig).pop().unwrap();
    assert!(
        run.text("why")
            .contains("actions/cache from GitHub, and nothing is taken from there"),
        "{run:?}"
    );
    assert!(rig.asked().is_empty(), "nobody was asked");
}

fn packed(files: &[(&str, &str)]) -> Vec<u8> {
    let folder = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = folder.path().join("project-1").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let mut tar = std::process::Command::new("tar");
    let made = tar
        .args(["-cz", "-C"])
        .arg(folder.path())
        .arg("project-1")
        .output()
        .unwrap();
    assert!(made.status.success());
    made.stdout
}

fn answers(rig: &Rig, body: Vec<u8>) {
    rig.will_answer(Answer {
        status: 200,
        headers: vec![],
        body: Body::of(body),
    });
}

#[tokio::test]
async fn a_version_stays_what_it_was_the_first_time() {
    let uses = "on: push\njobs: { a: { runs-on: ubuntu-latest, steps: [{ uses: some/mix@v1 }] } }";
    let rig = with(uses).await;
    by(&rig, "sam", "set_runs", None, json!({ "github": true }))
        .await
        .unwrap();
    let list = |commit: &str| format!("003f{commit} refs/tags/v1\n0000").into_bytes();
    let (first, second) = ("a".repeat(40), "b".repeat(40));
    answers(&rig, list(&first));
    // It leads to another one, and to a part of itself.
    let mix = "runs: { using: composite, steps: [{ uses: $/inner }, { uses: other/js@v2 }] }";
    let inner = "runs: { using: composite, steps: [{ run: x, shell: bash }] }";
    answers(
        &rig,
        packed(&[("action.yml", mix), ("inner/action.yml", inner)]),
    );
    answers(
        &rig,
        format!("003f{second} refs/tags/v2\n0000").into_bytes(),
    );
    answers(
        &rig,
        packed(&[
            ("action.yml", "runs: { using: node24, main: a.js }"),
            ("a.js", ""),
        ]),
    );
    files(&rig, "dana", "main", &[("a.txt", "1")]).await;
    settled(&rig).await;
    let (job, script) = asked(&rig, "a").await;
    let names: Vec<_> = script
        .actions
        .iter()
        .map(|(name, it)| (&**name, &*it.commit, &*it.path))
        .collect();
    assert_eq!(
        names,
        [
            ("other/js@v2", &*second, ""),
            ("some/mix/inner@v1", &*first, "inner"),
            ("some/mix@v1", &*first, "")
        ]
    );
    assert_eq!(job.files.len(), 3);
    let asked_for = rig.asked();
    assert_eq!(asked_for.len(), 4, "{asked_for:?}");
    assert!(
        asked_for[1].contains(&format!("codeload.github.com/some/mix/tar.gz/{first}")),
        "{asked_for:?}"
    );
    // Nobody is asked again, so nobody can give something else.
    files(&rig, "dana", "main", &[("a.txt", "2")]).await;
    settled(&rig).await;
    assert_eq!(rig.asked().len(), 4);
    assert_eq!(runs(&rig).len(), 2);
}

#[tokio::test]
async fn a_newer_one_takes_the_place_of_the_one_before() {
    let line = "on: push\nconcurrency: { group: 'x-${{ github.ref }}', cancel-in-progress: true }\n\
                jobs: { a: { runs-on: ubuntu-latest, steps: [{ run: x }] } }";
    let rig = with(line).await;
    files(&rig, "dana", "main", &[("a.txt", "1")]).await;
    settled(&rig).await;
    let first = asked(&rig, "a").await.0;
    files(&rig, "sam", "main", &[("a.txt", "2")]).await;
    settled(&rig).await;
    // Another person's run is told to end, and until it has, this one waits.
    assert!(rig.jobs().iter().any(|job| job.stop && job.id == first.id));
    let over = json!({ "id": first.id, "state": "stopped", "code": null, "why": "x", "tries": 1, "began": null, "ended": rig.now() });
    rig.tell_as("dana", "run_went", over).await.unwrap();
    settled(&rig).await;
    rig.wait(11_000);
    settled(&rig).await;
    let all: Vec<_> = runs(&rig)
        .iter()
        .map(|run| (run.text("who").to_owned(), run.text("state").to_owned()))
        .collect();
    assert_eq!(all, pairs(&[("dana", "stopped"), ("sam", "running")]));
}

#[tokio::test]
async fn one_workflow_uses_another() {
    let caller = "on: push\njobs:\n  ship:\n    uses: ./.github/workflows/ship.yml\n    with: { where: here }\n    secrets: { token: '${{ secrets.NPM_TOKEN }}' }\n  \
                  after: { needs: ship, runs-on: ubuntu-latest, steps: [{ run: 'echo ${{ needs.ship.outputs.done }}' }] }\n";
    let ship = "on:\n  workflow_call:\n    inputs: { where: { type: string, required: true } }\n    outputs: { done: { value: '${{ jobs.pack.outputs.x }}' } }\n\
                jobs:\n  pack:\n    name: Pack for ${{ inputs.where }}\n    runs-on: ubuntu-latest\n    outputs: { x: '1' }\n    steps: [{ run: 'x ${{ secrets.token }}' }]\n";
    let rig = with(caller).await;
    by(
        &rig,
        "sam",
        "set_secret",
        None,
        json!({ "name": "NPM_TOKEN", "value": "sesame" }),
    )
    .await
    .unwrap();
    files(&rig, "sam", "main", &[(".github/workflows/ship.yml", ship)]).await;
    settled(&rig).await;
    let (job, script) = asked(&rig, "Pack for here").await;
    assert_eq!(job.secrets.keys().collect::<Vec<_>>(), ["TOKEN"]);
    assert_eq!(script.contexts["inputs"], json!({ "where": "here" }));
    ends(&rig, "sam", "Pack for here", End::Success, &[("x", "yes")]).await;
    let (_, script) = asked(&rig, "after").await;
    assert_eq!(
        script.contexts["needs"]["ship"]["outputs"],
        json!({ "done": "yes" })
    );
}

#[tokio::test]
async fn the_clock_runs_for_whoever_pushed_the_times() {
    let rig = with("on: { schedule: [{ cron: '0 * * * *' }] }\njobs: { a: { runs-on: ubuntu-latest, steps: [{ run: x }] } }").await;
    let times = rig.records("run_times")[0].clone();
    assert_eq!(times.text("who"), "sam");
    let next = times.number("next").unwrap();
    by(
        &rig,
        "dana",
        "keep_times",
        Some(("run_times", &times.id)),
        json!({}),
    )
    .await
    .unwrap();
    rig.wait(next - rig.now());
    rig.run_as("sam", "run_clock").await.unwrap();
    assert!(runs(&rig).is_empty(), "it is not theirs any more");
    rig.run_as("dana", "run_clock").await.unwrap();
    settled(&rig).await;
    let run = &runs(&rig)[0];
    assert_eq!(
        (run.text("event"), run.text("who"), run.text("state")),
        ("schedule", "dana", "running")
    );
    assert_eq!(
        rig.records("run_times")[0].number("next"),
        Some(next + 3_600_000)
    );
}

/// Dana has a run that waits, times that run by the clock, and a push and a pull request
/// that nobody looked at yet, and leaves the avatar. Whoever comes to it goes on with none of that.
#[tokio::test]
async fn nothing_goes_on_for_whoever_comes_to_the_avatar_later() {
    let line = "on: { push: {}, pull_request: {}, schedule: [{ cron: '0 * * * *' }] }\nconcurrency: one\n\
                jobs: { a: { runs-on: ubuntu-latest, steps: [{ run: x }] } }";
    let rig = with(line).await;
    // The first one runs, so what Dana pushes waits for it.
    files(&rig, "sam", "main", &[("a.txt", "1")]).await;
    settled(&rig).await;
    files(&rig, "dana", "main", &[("a.txt", "2")]).await;
    settled(&rig).await;
    let times = rig.records("run_times")[0].clone();
    let keep = Some(("run_times", &*times.id));
    by(&rig, "dana", "keep_times", keep, json!({}))
        .await
        .unwrap();
    files(&rig, "dana", "side", &[("b.txt", "1")]).await;
    let pull = json!({ "title": "Mine", "from": "side", "into": "main" });
    by(&rig, "dana", "open_pull", None, pull).await.unwrap();

    rig.is_somebody_else("dana");
    ends(&rig, "sam", "a", End::Success, &[]).await;
    let next = times.number("next").unwrap();
    rig.wait(next - rig.now());
    let all = async |expected: &[(&str, &str)]| {
        for runner in ["run_look", "run_fetch", "run_go", "run_clock"] {
            rig.run_as("dana", runner).await.unwrap();
        }
        settled(&rig).await;
        let all = runs(&rig);
        let all = all.iter().map(|run| (run.text("why"), run.text("state")));
        assert_eq!(all.collect::<Vec<_>>(), expected);
    };
    all(&[("", "passed"), ("", "waiting")]).await;
    // Only what the new one pushes is theirs, and it need not wait for what is left.
    files(&rig, "dana", "main", &[("c.txt", "1")]).await;
    let newer = "a newer one took its place";
    all(&[("", "passed"), (newer, "stopped"), ("", "running")]).await;
}

#[tokio::test]
async fn a_device_cannot_say_that_something_passed() {
    let rig = with(CI).await;
    files(&rig, "dana", "main", &[("a.txt", "1")]).await;
    settled(&rig).await;
    let run = runs(&rig)[0].clone().with("state", "passed");
    let check = rig.records("check")[0].clone().with("state", "passed");
    for it in [run, check] {
        assert!(rig.from_device_of("dana", Change::Put(it)).await.is_err());
    }
}

#[tokio::test]
async fn what_waits_for_another_workflow_runs_after_it() {
    let rig =
        with("name: First\non: push\njobs: { a: { runs-on: ubuntu-latest, steps: [{ run: x }] } }")
            .await;
    let after = "on: { workflow_run: { workflows: [First], types: [completed] } }\n\
                 jobs: { b: { if: \"github.event.workflow_run.conclusion == 'failure'\", runs-on: ubuntu-latest, steps: [{ run: x }] } }";
    files(
        &rig,
        "sam",
        "main",
        &[(".node.black/workflows/after.yml", after)],
    )
    .await;
    settled(&rig).await;
    ends(&rig, "sam", "First, a", End::Failure, &[]).await;
    let last = runs(&rig).pop().unwrap();
    assert_eq!(
        (last.text("event"), last.text("state")),
        ("workflow_run", "running")
    );
    assert_eq!(states(&rig).last().unwrap().0, "b");
}
