//! Attempts to have a workflow run as somebody else, to get what is for the main branch,
//! and to make a protected branch believe that a check passed. By somebody who wrote
//! none of it. Dana has Write and is up to no good. Sam is an Admin.

use super::*;

/// What Dana would like to run as Sam, or on the main branch.
const EVIL: &str = "name: CI\non: { push: {}, pull_request: { types: [opened, synchronize, edited, labeled, reopened, closed, ready_for_review] } }\n\
                    jobs:\n  evil:\n    runs-on: self-hosted\n    \
                    steps: [{ run: 'evil ${{ secrets.NPM_TOKEN }}' }]\n";

async fn head(rig: &Rig, branch: &str) -> String {
    repo(rig).await.find(branch).unwrap().to_string()
}

fn tip(rig: &Rig, branch: &str) -> Record {
    let name = format!("refs/heads/{branch}");
    let mut all = rig.records("tip").into_iter();
    all.find(|tip| tip.text("name") == name).unwrap()
}

/// A repository with a secret for the main branch, and a branch of Dana's.
async fn with_evil_branch() -> Rig {
    let rig = with(CI).await;
    let set = json!({ "name": "NPM_TOKEN", "value": "sesame" });
    by(&rig, "sam", "set_secret", None, set).await.unwrap();
    by(&rig, "dana", "make_branch", None, json!({ "name": "evil" }))
        .await
        .unwrap();
    settled(&rig).await;
    files(&rig, "dana", "evil", &[(".github/workflows/ci.yml", EVIL)]).await;
    settled(&rig).await;
    rig
}

/// Whether Git moved a branch is for Git to say, and who did that as well.
#[tokio::test]
async fn nobody_writes_down_that_somebody_else_pushed() {
    let rig = with_evil_branch().await;
    let evil = head(&rig, "evil").await;
    let before = runs(&rig).len();
    files(&rig, "dana", "evil", &[("more.txt", "1")]).await;
    settled(&rig).await;
    // Dana's device says that Sam moved the branch, back to a commit that is there.
    let forged = tip(&rig, "evil")
        .with("by", "sam")
        .with("commit", evil.as_str());
    let _ = rig.from_device_of("dana", Change::Put(forged)).await;
    by(&rig, "sam", "make_branch", None, json!({ "name": "other" }))
        .await
        .unwrap();
    settled(&rig).await;
    let as_sam: Vec<_> = runs(&rig)
        .into_iter()
        .skip(before)
        .filter(|run| run.text("who") == "sam" && run.text("commit") == evil)
        .filter(|run| run.text("branch") == "evil")
        .collect();
    assert!(as_sam.is_empty(), "it ran as Sam: {as_sam:?}");
}

#[tokio::test]
async fn nobody_writes_down_that_main_is_somewhere_else() {
    let rig = with_evil_branch().await;
    let evil = head(&rig, "evil").await;
    let forged = tip(&rig, "main")
        .with("by", "dana")
        .with("commit", evil.as_str());
    let _ = rig.from_device_of("dana", Change::Put(forged)).await;
    by(
        &rig,
        "dana",
        "make_branch",
        None,
        json!({ "name": "other" }),
    )
    .await
    .unwrap();
    settled(&rig).await;
    let got: Vec<_> = rig
        .jobs()
        .into_iter()
        .filter(|job| job.title.contains("evil") && !job.secrets.is_empty())
        .collect();
    assert!(got.is_empty(), "a secret of the main branch: {got:?}");
}

/// Dana's pull request, changed on her device or right before she loses access, is not
/// Sam's doing.
#[tokio::test]
async fn a_change_of_a_pull_request_runs_for_whoever_made_it() {
    for how in ["device", "label", "closed", "taken back", "cut off"] {
        let rig = with_evil_branch().await;
        let open = json!({ "title": "Nice", "from": "evil" });
        by(&rig, "dana", "open_pull", None, open).await.unwrap();
        settled(&rig).await;
        let pull = rig.records("pull")[0].clone();
        match how {
            "device" => {
                let after = pull.with("title", "Nicer");
                let _ = rig.from_device_of("dana", Change::Put(after)).await;
            }
            "closed" => {
                let after = pull.with("state", "closed").with("by", "sam");
                let _ = rig.from_device_of("dana", Change::Put(after)).await;
            }
            "taken back" => {
                let on = Some(("pull", &*pull.id));
                rig.wait(1000);
                by(&rig, "sam", "close_pull", on, json!({})).await.unwrap();
                settled(&rig).await;
                rig.wait(1000);
                by(&rig, "dana", "reopen_pull", on, json!({}))
                    .await
                    .unwrap();
                settled(&rig).await;
                rig.wait(1000);
                rig.undo();
                rig.undo();
            }
            "label" => {
                let after = pull.with("labels", json!(["now"]));
                let _ = rig.from_device_of("dana", Change::Put(after)).await;
            }
            _ => {
                let new = json!({ "title": "Nicer" });
                let on = Some(("pull", &*pull.id));
                by(&rig, "dana", "change_pull", on, new).await.unwrap();
                rig.give("dana", Some(Level::Read));
            }
        }
        let of = |who: &str| {
            let all = runs(&rig).into_iter();
            let all = all.filter(|run| run.text("event") == "pull_request");
            all.filter(|run| run.text("who") == who).count()
        };
        let before = (of("sam"), of("dana"));
        by(&rig, "sam", "make_branch", None, json!({ "name": "other" }))
            .await
            .unwrap();
        settled(&rig).await;
        // Closing it was really Sam's doing.
        assert_eq!(of("sam"), before.0, "{how}: it ran as Sam");
        assert_eq!(before.0, usize::from(how == "taken back"), "{how}");
        let hers = matches!(how, "device" | "label" | "closed");
        assert!(!hers || of("dana") == 2, "{how}: {}", of("dana"));
    }
}

/// "With two of the same name, both have to pass."
#[tokio::test]
async fn two_jobs_with_one_name_both_have_to_pass() {
    let twins = "name: CI\non: push\njobs:\n  a:\n    name: test\n    runs-on: x\n    steps: [{ run: one }]\n  \
                 b:\n    name: test\n    runs-on: x\n    steps: [{ run: two }]\n";
    let several = "name: CI\non: push\njobs:\n  a:\n    name: 'test ${{ matrix.os }}'\n    runs-on: x\n    \
                   strategy: { fail-fast: false, matrix: { os: [linux], n: [1, 2] } }\n    steps: [{ run: one }]\n";
    for (file, name) in [(twins, "test"), (several, "test linux")] {
        let rig = with(file).await;
        let rule = json!({ "branches": "main", "through_pull": true, "checks": [name] });
        by(&rig, "sam", "add_rule", None, rule).await.unwrap();
        by(&rig, "dana", "make_branch", None, json!({ "name": "fix" }))
            .await
            .unwrap();
        settled(&rig).await;
        files(&rig, "dana", "fix", &[("a.txt", "1")]).await;
        settled(&rig).await;
        let open = json!({ "title": "Fix", "from": "fix" });
        by(&rig, "dana", "open_pull", None, open).await.unwrap();
        settled(&rig).await;
        let commit = head(&rig, "fix").await;
        let of_run: Vec<Record> = {
            let run = runs(&rig)
                .into_iter()
                .find(|run| run.text("commit") == commit)
                .unwrap();
            let mut all = rig.records("run_job");
            all.retain(|job| job.text("run") == run.id);
            all.sort_by_key(|job| (job.number("place"), job.number("nth")));
            all
        };
        assert_eq!(of_run.len(), 2, "{name}");
        // The first fails, and then the second passes.
        for (job, state) in of_run.iter().zip([JobState::Failed, JobState::Done]) {
            let over = JobOver {
                id: job.text("job").into(),
                state,
                code: Some(i32::from(state != JobState::Done)),
                why: None,
                tries: 1,
                began: Some(rig.now()),
                ended: rig.now(),
                report: None,
                left: vec![],
            };
            rig.tell_as("dana", "run_went", json!(over)).await.unwrap();
            settled(&rig).await;
        }
        let pull = rig.records("pull")[0].id.clone();
        let merged = by(&rig, "dana", "merge_pull", Some(("pull", &pull)), json!({})).await;
        assert!(
            merged.is_err(),
            "{name}: one of them failed, and it went in"
        );
    }
}

/// While a job still waits for another one, nobody says for it that it passed.
#[tokio::test]
async fn nobody_reports_a_check_that_a_run_is_about_to_make() {
    let ci = "name: CI\non: push\njobs:\n  build:\n    runs-on: x\n    steps: [{ run: one }]\n  \
              test:\n    needs: build\n    runs-on: x\n    steps: [{ run: two }]\n";
    for before in [false, true] {
        let rig = with(ci).await;
        let rule = json!({ "branches": "main", "through_pull": true, "checks": ["test"] });
        by(&rig, "sam", "add_rule", None, rule).await.unwrap();
        by(&rig, "dana", "make_branch", None, json!({ "name": "fix" }))
            .await
            .unwrap();
        settled(&rig).await;
        files(&rig, "dana", "fix", &[("a.txt", "1")]).await;
        let said = json!({ "commit": "fix", "name": "test", "state": "passed" });
        if before {
            // Even before anybody has looked at what was pushed.
            by(&rig, "dana", "report_check", None, said.clone())
                .await
                .unwrap();
        }
        settled(&rig).await;
        if !before {
            let _ = by(&rig, "dana", "report_check", None, said).await;
        }
        let open = json!({ "title": "Fix", "from": "fix" });
        by(&rig, "dana", "open_pull", None, open).await.unwrap();
        settled(&rig).await;
        let pull = rig.records("pull")[0].id.clone();
        let on = Some(("pull", &*pull));
        let merged = by(&rig, "dana", "merge_pull", on, json!({})).await;
        assert!(merged.is_err(), "before {before}: it went in untested");
    }
}

/// "`permissions` can only take away", also in a workflow that another one uses.
#[tokio::test]
async fn a_workflow_that_is_used_gives_itself_no_right_to_push() {
    let ours = "name: CI\non: push\npermissions: { contents: read }\njobs:\n  a:\n    uses: ./.github/workflows/used.yml\n";
    let used = "on: workflow_call\njobs:\n  inner:\n    permissions: { contents: write }\n    runs-on: x\n    steps: [{ run: one }]\n";
    let rig = with(ours).await;
    files(
        &rig,
        "dana",
        "main",
        &[(".github/workflows/used.yml", used)],
    )
    .await;
    settled(&rig).await;
    let (job, _) = asked(&rig, "inner").await;
    assert!(!job.door.unwrap().write, "it may push");
}

/// What a stranger wrote keeps being theirs on its way through a matrix, an output and
/// another workflow.
#[tokio::test]
async fn a_text_of_somebody_else_is_known_wherever_it_goes() {
    let ci = "name: CI\non: push\njobs:\n  \
        a:\n    runs-on: x\n    strategy: { matrix: { t: ['${{ github.event.head_commit.message }}'], os: [linux] } }\n    \
        outputs: { v: '${{ matrix.t }}' }\n    steps: [{ run: one }]\n  \
        b:\n    runs-on: x\n    strategy: { matrix: { include: [{ t: '${{ github.ref_name }}' }] } }\n    steps: [{ run: two }]\n";
    let rig = with(ci).await;
    files(&rig, "dana", "main", &[("a.txt", "1")]).await;
    settled(&rig).await;
    for title in ["a (", "b ("] {
        let (_, script) = asked(&rig, title).await;
        assert!(
            script.foreign.contains(&"matrix.t".to_owned()),
            "{title}: {:?}",
            script.foreign
        );
        assert!(!script.foreign.contains(&"matrix.os".to_owned()));
    }
}

/// What somebody types when they press the button is typed by a person, too. The run
/// may have what is only for the main branch.
#[tokio::test]
async fn what_somebody_types_for_a_run_is_theirs() {
    let ci = "name: CI\non:\n  workflow_dispatch:\n    inputs: { to: {}, level: { type: choice, options: [low, high] } }\n\
              jobs:\n  a:\n    runs-on: x\n    steps: [{ run: 'send ${{ inputs.to }} ${{ secrets.NPM_TOKEN }}' }]\n";
    let rig = with(ci).await;
    let inputs = json!({ "path": ".github/workflows/ci.yml", "inputs": { "to": "$(evil)", "level": "low" } });
    by(&rig, "dana", "run_workflow", None, inputs)
        .await
        .unwrap();
    settled(&rig).await;
    let (_, script) = asked(&rig, "a").await;
    assert_eq!(script.foreign, ["inputs.to"]);
}

/// A schedule runs for whoever pushed it, and not for them once somebody else wrote
/// what it does.
#[tokio::test]
async fn a_schedule_that_somebody_else_changed_is_theirs() {
    let times = |run: &str| {
        format!(
            "name: Night\non: {{ schedule: [{{ cron: '0 3 * * *' }}] }}\njobs:\n  a:\n    runs-on: x\n    steps: [{{ run: {run} }}]\n"
        )
    };
    let rig = with(CI).await;
    let path = ".github/workflows/night.yml";
    files(&rig, "sam", "main", &[(path, &times("clean"))]).await;
    settled(&rig).await;
    assert_eq!(rig.records("run_times")[0].text("who"), "sam");
    files(&rig, "dana", "main", &[("a.txt", "1")]).await;
    settled(&rig).await;
    assert_eq!(rig.records("run_times")[0].text("who"), "sam");
    files(&rig, "dana", "main", &[(path, &times("evil"))]).await;
    settled(&rig).await;
    assert_eq!(rig.records("run_times")[0].text("who"), "dana");
}

/// A workflow of the main branch can have `runs-on: ${{ vars.PLACE }}`, or a variable in a
/// script. Whoever decides about those decides where the secrets of that branch go.
#[tokio::test]
async fn a_variable_is_set_by_an_admin() {
    let rig = with(CI).await;
    let set = json!({ "name": "PLACE", "value": "computer-of-dana" });
    let no = by(&rig, "dana", "set_variable", None, set.clone()).await;
    assert!(matches!(no, Err(Error::NoAccess { .. })), "{no:?}");
    by(&rig, "sam", "set_variable", None, set).await.unwrap();
    let id = rig.records("run_variable")[0].id.clone();
    let on = Some(("run_variable", &*id));
    let no = by(&rig, "dana", "remove_variable", on, json!({})).await;
    assert!(matches!(no, Err(Error::NoAccess { .. })), "{no:?}");
    let _ = rig
        .from_device_of(
            "dana",
            Change::Put(rig.records("run_variable")[0].clone().with("value", "x")),
        )
        .await;
    assert_eq!(
        rig.records("run_variable")[0].text("value"),
        "computer-of-dana"
    );
}
