//! Whole files: what is read from them, and what is said about them.

use nbk_workflow::read::{Runs, Uses, action, asks, secrets};
use nbk_workflow::when::{Happened, On};
use nbk_workflow::{Workflow, workflow};
use serde_json::json;

const WHOLE: &str = r#"
name: CI
run-name: CI for ${{ github.actor }}
on:
  push:
    branches: [main, 'release/**']
    paths-ignore: ['**.md']
  pull_request:
  workflow_dispatch:
    inputs:
      level: { type: choice, options: [low, high], default: low, description: How much }
      dry: { type: boolean }
  schedule:
    - cron: '30 5 * * 1'
permissions: { contents: write }
cache-mode: read
concurrency: { group: 'ci-${{ github.ref }}', cancel-in-progress: true }
env: { A: 1, B: two }
defaults: { run: { shell: bash, working-directory: app } }
jobs:
  build:
    runs-on: ${{ matrix.os }}
    strategy:
      fail-fast: false
      matrix: { os: [ubuntu-latest, macos-latest] }
    outputs: { version: '${{ steps.v.outputs.version }}' }
    services:
      db: { image: 'postgres:18', ports: ['5432:5432'], options: --health-cmd pg_isready }
    steps:
      - uses: actions/checkout@v4
        with: { fetch-depth: 0 }
      - id: v
        run: echo "version=1" >> "$GITHUB_OUTPUT"
        env: { TOKEN: '${{ secrets.NPM_TOKEN }}' }
      - parallel:
          - run: a
          - { id: b, run: b }
      - uses: $/.github/ready
  after:
    needs: build
    if: github.ref == 'refs/heads/main'
    uses: ./.github/workflows/deploy.yml
    with: { version: '${{ needs.build.outputs.version }}' }
    secrets: inherit
"#;

fn stops(of: &Workflow) -> Vec<String> {
    let all = of.notes.iter().filter(|note| note.stops);
    all.map(|note| format!("{}: {}", note.line, note.text))
        .collect()
}

#[test]
fn a_whole_workflow_is_read() {
    let it = workflow(WHOLE).unwrap();
    assert_eq!(it.notes, []);
    assert_eq!((it.name.as_deref(), it.pushes), (Some("CI"), Some(true)));
    assert_eq!(
        it.caches.map(|it| (it.reads, it.writes)),
        Some((true, false))
    );
    assert_eq!(
        it.env,
        [("A".into(), "1".into()), ("B".into(), "two".into())]
    );
    assert_eq!(it.on.len(), 4);
    let push = |name| {
        let files = || Some(vec!["src/a.rs".to_owned()]);
        it.on
            .iter()
            .any(|on| on.starts(&Happened::Branch(name), files))
    };
    assert!(push("main") && push("release/1/2") && !push("fix"));
    assert_eq!(it.inputs[0].take(None), Ok(json!("low")));
    assert!(it.inputs[0].take(Some(&json!("middle"))).is_err());
    assert_eq!(it.inputs[1].take(Some(&json!("true"))), Ok(json!(true)));
    let [build, after] = &it.jobs[..] else {
        panic!()
    };
    assert_eq!(build.services[0].1.image, "postgres:18");
    // Two at once, and one that waits for them.
    let ids: Vec<_> = build
        .steps
        .iter()
        .map(|step| (step.id.as_deref(), step.background))
        .collect();
    let group = [(Some("_36_0"), true), (Some("b"), true), (None, false)];
    assert_eq!(ids[2..5], group);
    assert_eq!(build.steps[4].waits, Some(vec!["_36_0".into(), "b".into()]));
    assert_eq!(after.needs, ["build"]);
    assert_eq!(after.calls.as_ref().unwrap().secrets, None);
}

#[test]
fn what_will_not_happen_is_said() {
    let job = "    runs-on: ubuntu-latest\n    steps: [{ run: x }]\n";
    for (text, line, why) in [
        ("on: push\njobs: {}", 1, "no jobs"),
        (
            "jobs:\n  a:\n    runs-on: x\n    steps: [{run: x}]",
            1,
            "when it runs",
        ),
        (
            "on: push\njobs:\n  a:\n    steps: [{run: x}]",
            4,
            "where it runs",
        ),
        ("on: push\njobs:\n  a:\n    runs-on: x", 4, "no steps"),
        (
            "on: push\njobs:\n  a:\n    runs-on: x\n    steps: [{name: x}]",
            5,
            "`run` or `uses`",
        ),
        (
            "on: push\njobs:\n  a:\n    runs-on: x\n    steps:\n      - run: echo ${{ nope() }}",
            6,
            "no function",
        ),
        (
            "on: push\njobs:\n  a:\n    runs-on: x\n    steps:\n      - run: echo ${{ github.sha",
            6,
            "no end",
        ),
        (
            "on: push\njobs:\n  a:\n    runs-on: x\n    steps:\n      - uses: checkout",
            6,
            "names nothing",
        ),
        (
            "on: push\njobs:\n  a:\n    runs-on: x\n    steps:\n      - uses: ./../x",
            6,
            "leads out",
        ),
        (
            "on: push\njobs:\n  a:\n    runs-on: x\n    steps:\n      - { run: x }\n      - wait: a",
            7,
            "in the background",
        ),
        (
            "on: push\njobs:\n  a:\n    runs-on: x\n    container: { image: x, options: --privileged }\n    steps: [{run: x}]",
            5,
            "--privileged",
        ),
        (
            "on: push\njobs:\n  a:\n    runs-on: x\n    container: { image: x, volumes: ['/:/x'] }\n    steps: [{run: x}]",
            5,
            "folder of the computer",
        ),
        (
            "on: { schedule: [{ cron: '* * *' }] }\njobs:\n  a:\n    runs-on: x\n    steps: [{run: x}]",
            1,
            "no schedule",
        ),
    ] {
        let said = stops(&workflow(text).unwrap());
        let found = said
            .iter()
            .any(|one| one.starts_with(&format!("{line}: ")) && one.contains(why));
        assert!(found, "{text}\n{said:?}");
    }
    let circle =
        format!("on: push\njobs:\n  a:\n    needs: b\n{job}  b:\n    needs: [a, c]\n{job}");
    let said = stops(&workflow(&circle).unwrap()).join("\n");
    assert!(
        said.contains("there is no such job") && said.contains("waits for it"),
        "{said}"
    );
}

#[test]
fn what_is_different_does_not_stop_it() {
    let text = "on: [push, fork]\nfuture: 1\npermissions: { issues: write, id-token: write }\njobs:\n  a:\n    \
                runs-on: x\n    environment: production\n    steps: [{ run: x, shiny: 1 }]";
    let it = workflow(text).unwrap();
    assert_eq!(stops(&it), [""; 0]);
    let all: Vec<_> = it.notes.iter().map(|note| &*note.text).collect();
    let all = all.join("\n");
    for one in [
        "fork starts nothing",
        "`future`",
        "write issues",
        "id-token",
        "environment",
        "`shiny`",
    ] {
        assert!(all.contains(one), "{one}: {all}");
    }
    assert!(matches!(it.on[..], [On::Push { .. }]));
}

#[test]
fn only_the_secrets_that_are_named_go_anywhere() {
    let named =
        |of: serde_json::Value| secrets(&asks(&of)).map(|all| all.into_iter().collect::<Vec<_>>());
    let of = json!({ "a": "${{ secrets.npm_token }}", "if": "secrets.B != ''", "c": ["x ${{ secrets['C'] }}"] });
    assert_eq!(
        named(of),
        Some(vec!["B".into(), "C".into(), "NPM_TOKEN".into()])
    );
    assert_eq!(named(json!("secrets.X")), Some(vec![]));
    assert_eq!(named(json!("${{ toJSON(secrets) }}")), None);
    assert_eq!(named(json!("${{ secrets[matrix.name] }}")), None);
    assert_eq!(named(json!("${{ secrets.* }}")), None);
}

#[test]
fn actions_are_read() {
    let node = action("name: X\ninputs: { a: { default: 1 }, b: {} }\nruns: { using: node20, main: dist/a.js, post: dist/b.js, post-if: success() }").unwrap();
    assert_eq!(
        node.inputs,
        [("a".into(), Some("1".into())), ("b".into(), None)]
    );
    let post = Some(("dist/b.js".to_owned(), "success()".to_owned()));
    let Runs::Node {
        main, post: found, ..
    } = node.runs
    else {
        panic!()
    };
    assert_eq!((&*main, found), ("dist/a.js", post));
    let steps = action("runs:\n  using: composite\n  steps: [{ run: x, shell: bash }]\noutputs: { o: { value: '${{ steps.x.outputs.y }}' } }").unwrap();
    assert!(matches!(&steps.runs, Runs::Steps(all) if all.len() == 1));
    let docker =
        action("runs: { using: docker, image: Dockerfile, args: ['${{ inputs.a }}'] }").unwrap();
    assert!(matches!(&docker.runs, Runs::Docker { image, .. } if image == "Dockerfile"));
    assert!(action("runs: { using: cobol }").is_err());
    assert!(action("name: x").is_err());
}

#[test]
fn uses_names_a_place() {
    let there = |project: &str, path: &str, at: &str| Uses::There {
        project: project.into(),
        path: path.into(),
        at: at.into(),
    };
    assert_eq!(
        Uses::read("actions/checkout@v4"),
        Ok(there("actions/checkout", "", "v4"))
    );
    assert_eq!(
        Uses::read("a/b/c/d@feature/x"),
        Ok(there("a/b", "c/d", "feature/x"))
    );
    assert_eq!(
        Uses::read("./.github/ready/"),
        Ok(Uses::Here(".github/ready".into()))
    );
    assert_eq!(Uses::read("$/x"), Ok(Uses::Same("x".into())));
    assert_eq!(
        Uses::read("docker://alpine:3"),
        Ok(Uses::Image("alpine:3".into()))
    );
    for no in [
        "a@v1",
        "a/b",
        "a/b@",
        "../x",
        "$/../x",
        "a/../b@v1",
        "a/b/../../c@v1",
        "a b/c@v1",
        "a/b@v1 x",
        "-a/b?@x~1",
    ] {
        assert!(Uses::read(no).is_err(), "{no}");
    }
}
