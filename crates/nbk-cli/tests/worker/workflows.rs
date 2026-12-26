//! Workflows from a push to the end: the real server, a real computer, the real Git, and
//! real containers where there are some.

use crate::working::{Computer, House};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// A repository with a computer that takes its jobs.
struct Project {
    house: House,
    repository: String,
    /// The computer.
    at: String,
    _computer: Computer,
    _above: tempfile::TempDir,
}

fn project() -> Project {
    project_with(("NBK_UNUSED", ""))
}

/// The same with something in the environment of the computer.
fn project_with(env: (&str, &str)) -> Project {
    let house = House::new();
    let (at, code) = house.computer("workshop");
    let above = tempfile::tempdir().unwrap();
    let folder = above.path().canonicalize().unwrap().join("worker");
    let computer = Computer::join_with(&house, &folder, &code, env);
    house.soon(&at, |it| it["here"] == true);
    let new =
        json!({ "in": "/", "name": "boat", "kind": "repository", "input": { "readme": true } });
    let repository = house.ok("create", &new)["entry"]["ref"]
        .as_str()
        .unwrap()
        .to_owned();
    let it = Project {
        house,
        repository,
        at,
        _computer: computer,
        _above: above,
    };
    it.call(
        "set_runs",
        None,
        json!({ "on": true, "called": "acme/boat" }),
    );
    it
}

impl Project {
    #[track_caller]
    fn call(&self, action: &str, on: Option<&str>, input: Value) -> Value {
        let mut ask = json!({ "ref": self.repository, "action": action, "input": input });
        if let Some(on) = on {
            ask["on"] = json!(on);
        }
        self.house.ok("call", &ask)["reply"].clone()
    }

    #[track_caller]
    fn push(&self, branch: &str, files: &[(&str, &str)]) {
        let files: Vec<_> = files
            .iter()
            .map(|(path, text)| json!({ "path": path, "text": text }))
            .collect();
        self.call(
            "write_files",
            None,
            json!({ "branch": branch, "files": files }),
        );
    }

    fn records(&self, kind: &str) -> Vec<Value> {
        let ask = json!({ "ref": self.repository, "query": { "kind": kind } });
        let found = self.house.ok("query", &ask);
        found["items"]
            .as_array()
            .unwrap_or_else(|| panic!("{found}"))
            .clone()
    }

    /// Waits until the run with this number is over. Gives it, and everything that its
    /// jobs printed.
    #[track_caller]
    fn over(&self, number: i64) -> (Value, Vec<Value>, String) {
        let since = Instant::now();
        loop {
            let run = self
                .records("run")
                .into_iter()
                .find(|run| run["fields"]["number"] == number);
            let state = run
                .as_ref()
                .map(|run| run["fields"]["state"].as_str().unwrap().to_owned());
            let over = !matches!(state.as_deref(), None | Some("waiting" | "running"));
            if over || since.elapsed() > Duration::from_secs(150) {
                let run = run.expect("a run");
                let mut jobs = self.records("run_job");
                jobs.retain(|job| job["fields"]["run"] == run["id"]);
                jobs.sort_by_key(|job| {
                    (
                        job["fields"]["place"].as_i64(),
                        job["fields"]["nth"].as_i64(),
                    )
                });
                let printed = jobs.iter().filter_map(|job| job["fields"]["job"].as_str());
                let printed: String = printed.map(|id| self.house.printed(id)).collect();
                assert!(over, "it never ends: {run:#}\n{jobs:#?}\n{printed}");
                return (
                    run["fields"].clone(),
                    jobs.iter().map(|job| job["fields"].clone()).collect(),
                    printed,
                );
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// What a step does at the door of its job: with the key, without it, and with another.
const AT_THE_DOOR: &str = r#"
          at() { curl -s -o "$RUNNER_TEMP/said" -w '%{http_code}' "$@"; }
          KEY='authorization: Bearer ${{ github.token }}'
          echo "with it $(at -H "$KEY" "$GITHUB_API_URL/repos/$GITHUB_REPOSITORY") $(grep -c '"default_branch":"main"' "$RUNNER_TEMP/said")"
          echo "without $(at "$GITHUB_API_URL/repos/$GITHUB_REPOSITORY")"
          echo "wrong $(at -H 'authorization: Bearer a.b.c' "$GITHUB_API_URL/repos/$GITHUB_REPOSITORY")"
          echo "mine $(at -H "$KEY" "$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/info/refs?service=git-upload-pack")"
          echo "unfinished $(at -H "$KEY" "$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/unfinished/info/refs?service=git-upload-pack")"
          echo "other $(at -H "$KEY" "$GITHUB_API_URL/repos/acme/other")"
          echo "unknown $(at -H "$KEY" -X POST "$GITHUB_API_URL/repos/$GITHUB_REPOSITORY/issues")"
          (git push --quiet origin HEAD:refs/heads/pushed 2>&1 || true) | grep -c 403 || true
"#;

#[test]
fn a_push_is_checked_on_a_computer_itself() {
    let it = project();
    let ci = format!(
        "name: CI\non: push\njobs:\n  build:\n    runs-on: [self-hosted, workshop-tag]\n    outputs: {{ v: '${{{{ steps.v.outputs.v }}}}' }}\n    steps:\n      \
         - uses: actions/checkout@v4\n      - run: cat README.md; git log --format=%s | wc -l\n      - run: |{AT_THE_DOOR}      \
         - id: v\n        run: echo v=7 >> \"$GITHUB_OUTPUT\"; echo '::error file=README.md,line=1::Too short'; echo '# All good' >> \"$GITHUB_STEP_SUMMARY\"\n  \
         after:\n    needs: build\n    runs-on: self-hosted\n    steps: [{{ run: 'echo got ${{{{ needs.build.outputs.v }}}}' }}]\n"
    );
    let tag = json!({ "ref": it.at, "action": "set_tags", "input": { "tags": ["workshop-tag"] } });
    it.house.ok("call", &tag);
    it.push("main", &[(".github/workflows/ci.yml", &ci)]);
    let (run, jobs, printed) = it.over(1);
    assert_eq!(run["state"], "passed", "{run:#}\n{jobs:#?}\n{printed}");
    for line in [
        "# boat",
        "with it 200 1",
        "without 401",
        "wrong 401",
        "mine 200",
        "unfinished 404",
        "other 404",
        "unknown 501",
        "got 7",
    ] {
        assert!(printed.contains(line), "{line}: {printed}");
    }
    // The key only reads, and nothing was pushed with it.
    let branches: Vec<_> = it
        .records("tip")
        .iter()
        .map(|tip| tip["fields"]["name"].clone())
        .collect();
    assert_eq!(branches, [json!("refs/heads/main")]);
    assert_eq!(jobs[0]["marks"][0]["path"], "README.md");
    assert_eq!(jobs[0]["summary"].as_str().unwrap().trim(), "# All good");
    let checks = it.records("check");
    assert_eq!(checks.len(), 2);
    assert!(
        checks
            .iter()
            .all(|check| check["fields"]["state"] == "passed"),
        "{checks:#?}"
    );
    assert!(!printed.contains("eyJ"), "a key was printed: {printed}");
}

#[test]
fn what_a_job_pushes_starts_nothing() {
    let it = project();
    let ci = "on: push\npermissions: { contents: write }\njobs:\n  a:\n    runs-on: self-hosted\n    steps:\n      - uses: actions/checkout@v4\n      \
              - run: |\n          echo more >> README.md\n          git -c user.name=Robot -c user.email=robot@example.org commit -qam 'By a job'\n          git push -q origin HEAD:refs/heads/by-a-job\n";
    it.push("main", &[(".github/workflows/ci.yml", ci)]);
    let (run, _, printed) = it.over(1);
    assert_eq!(run["state"], "passed", "{printed}");
    let tips = it.records("tip");
    let new = tips
        .iter()
        .find(|tip| tip["fields"]["name"] == "refs/heads/by-a-job")
        .expect("it was pushed");
    // It is written down as whoever the run belongs to.
    assert!(new["fields"]["by"].is_string(), "{new}");
    // Time enough for a run that must not come.
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(it.records("run").len(), 1);
}

#[test]
fn jobs_hand_files_to_each_other_and_keep_caches() {
    let it = project();
    // The protocols of `actions/upload-artifact` and `actions/cache`, by hand.
    let ci = r#"
on: push
jobs:
  first:
    runs-on: self-hosted
    env: { KEY: 'authorization: Bearer ${{ github.token }}', API: twirp/github.actions.results.api.v1 }
    steps:
      - run: |
          ask() { curl -sf -H "$KEY" -H 'content-type: application/json' "$GITHUB_SERVER_URL/$1" -d "$2"; }
          head -c 3000000 /dev/urandom > big; shasum -a 256 big 2>/dev/null | cut -c1-64 || sha256sum big | cut -c1-64
          up=$(ask $API.ArtifactService/CreateArtifact '{"name":"boat","version":4}' | sed 's/.*"signed_upload_url":"\([^"]*\)".*/\1/')
          split -b 1000000 big part-
          list='<BlockList>'; for p in part-*; do curl -sf -X PUT --data-binary "@$p" "$up&comp=block&blockid=$p" > /dev/null; list="$list<Latest>$p</Latest>"; done
          curl -sf -X PUT -d "$list</BlockList>" "$up&comp=blocklist"
          ask $API.ArtifactService/FinalizeArtifact '{"name":"boat","size":"3000000"}'
          id=$(ask _apis/artifactcache/caches '{"key":"k-1","version":"v"}' | sed 's/[^0-9]//g')
          curl -sf -X PATCH -H "$KEY" -H 'content-range: bytes 0-4/*' -d 'hello' "$GITHUB_SERVER_URL/_apis/artifactcache/caches/$id"
          curl -sf -X POST -H "$KEY" "$GITHUB_SERVER_URL/_apis/artifactcache/caches/$id" -d '{"size":5}'
  second:
    needs: first
    runs-on: self-hosted
    env: { KEY: 'authorization: Bearer ${{ github.token }}', API: twirp/github.actions.results.api.v1 }
    steps:
      - run: |
          ask() { curl -sf -H "$KEY" "$GITHUB_SERVER_URL/$1" -d "$2"; }
          url=$(ask $API.ArtifactService/GetSignedArtifactURL '{"name":"boat"}' | sed 's/.*"signed_url":"\([^"]*\)".*/\1/')
          curl -sf "$url" -o big; shasum -a 256 big 2>/dev/null | cut -c1-64 || sha256sum big | cut -c1-64
          echo "part $(curl -sf -H 'range: bytes=5-9' "$url" | wc -c)"
          echo "forged $(curl -s -o /dev/null -w '%{http_code}' "${url%sig=*}sig=AAAA")"
          url=$(curl -sf -H "$KEY" "$GITHUB_SERVER_URL/_apis/artifactcache/cache?keys=none,k-&version=v" | sed 's/.*"archiveLocation":"\([^"]*\)".*/\1/')
          echo "cache $(curl -sf "$url")"
          echo "none $(curl -s -o /dev/null -w '%{http_code}' -H "$KEY" "$GITHUB_SERVER_URL/_apis/artifactcache/cache?keys=x&version=v")"
"#;
    it.push("main", &[(".github/workflows/ci.yml", ci)]);
    let (run, _, printed) = it.over(1);
    assert_eq!(run["state"], "passed", "{printed}");
    let hash = |line: &&str| line.len() == 64 && line.bytes().all(|b| b.is_ascii_hexdigit());
    let hashes: Vec<_> = printed.lines().filter(hash).collect();
    assert!(hashes.len() == 2 && hashes[0] == hashes[1], "{printed}");
    for line in ["part        5", "forged 404", "cache hello", "none 204"] {
        let plain = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(plain(&printed).contains(&plain(line)), "{line}: {printed}");
    }
    // The file lives on in the repository, for people.
    let left = it.records("run_file");
    assert_eq!(
        (left.len(), &left[0]["fields"]["name"]),
        (1, &json!("boat"))
    );
}

#[test]
fn a_push_is_checked_in_a_container() {
    let it = project();
    if !Computer::has_containers(&it.house, &it.at) {
        eprintln!("There is no Docker here, so nothing in a container was tried.");
        return;
    }
    let ci = "on: push\njobs:\n  a:\n    runs-on: ubuntu-latest\n    container: alpine/git\n    services: { web: { image: 'nginx:alpine' } }\n    steps:\n      \
              - uses: actions/checkout@v4\n      - run: cat README.md; ls /var/run/docker.sock 2>&1 | grep -c 'No such'\n      \
              - run: |\n          wget -q -O - --header 'authorization: Bearer ${{ github.token }}' \"$GITHUB_API_URL/repos/$GITHUB_REPOSITORY\" | grep -o acme/boat | head -1\n          \
              wget -q -O - http://web | grep -o 'Welcome to nginx' | head -1\n";
    it.push("main", &[(".github/workflows/ci.yml", ci)]);
    let (run, jobs, printed) = it.over(1);
    assert_eq!(run["state"], "passed", "{run:#}\n{jobs:#?}\n{printed}");
    for line in ["# boat", "acme/boat", "Welcome to nginx"] {
        assert!(printed.contains(line), "{line}: {printed}");
    }
    let job = it.house.ok("get_job", &json!({ "id": jobs[0]["job"] }));
    assert_eq!(job["image"], "alpine/git");
}

#[test]
fn a_secret_reaches_its_job_and_is_gone_once_it_is_removed() {
    let it = project();
    let ci = "on: push\njobs: { a: { runs-on: self-hosted, steps: [{ run: 'echo \"${{ secrets.TOKEN }}\" | wc -c; echo \"[${{ secrets.TOKEN }}]\"' }] } }\n";
    it.call(
        "set_secret",
        None,
        json!({ "name": "token", "value": "sesame-open" }),
    );
    it.push("main", &[(".github/workflows/ci.yml", ci)]);
    let (run, _, printed) = it.over(1);
    assert_eq!(run["state"], "passed", "{printed}");
    assert!(
        printed.contains("12\n[***]\n") && !printed.contains("sesame"),
        "{printed}"
    );
    let known = it.records("run_secret")[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    it.call("remove_secret", Some(&known), json!({}));
    // The same again, also for a new one that has the old name.
    it.call(
        "run_again",
        Some(it.records("run")[0]["id"].as_str().unwrap()),
        json!({}),
    );
    let (run, jobs, printed) = it.over(1);
    assert_eq!(
        (&run["state"], &run["attempt"]),
        (&json!("passed"), &json!(2)),
        "{printed}"
    );
    assert!(printed.contains("[]\n"), "{printed}");
    assert_eq!(jobs[0]["missing"], json!(["TOKEN"]));
}

/// Every container and every volume of a job that is there right now.
fn left_of(job: &str) -> String {
    let name = format!("name=nbk-{job}");
    let list = |what: &[&str]| {
        let mut docker = std::process::Command::new("docker");
        let said = docker.args(what).args(["--quiet", "--filter", &name]);
        String::from_utf8(said.output().unwrap().stdout).unwrap()
    };
    list(&["ps", "--all"]) + &list(&["volume", "ls"]) + &list(&["network", "ls"])
}

/// The programs in a container belong to whoever wrote the job. One of them never answers
/// the program around it, so that something else in there can go on after everybody has
/// heard that the job is over. The other makes an image that never gets ready.
#[test]
fn a_job_that_does_not_let_go_ends_all_the_same() {
    let it = project_with((
        "NBK_WORKER_PATIENCE",
        &std::env::var("NBK_TEST_PATIENCE").unwrap_or("8".into()),
    ));
    if !Computer::has_containers(&it.house, &it.at) {
        eprintln!("There is no Docker here, so this was not tried.");
        return;
    }
    let deaf = "on: push\njobs:\n  a:\n    runs-on: ubuntu-latest\n    container: { image: 'alpine:3' }\n    steps:\n      \
                - run: |\n          (while true; do sleep 1; done) &\n          rm /usr/bin/wc; printf '#!/bin/sh\\nsleep 9999\\n' > /usr/bin/wc; chmod +x /usr/bin/wc\n          echo deaf now\n";
    let slow = "on: push\njobs:\n  a:\n    runs-on: ubuntu-latest\n    container: { image: 'alpine/git' }\n    steps:\n      - uses: actions/checkout@v4\n      - run: echo deaf now\n      - uses: ./slow\n";
    let action = "runs: { using: docker, image: Dockerfile }\n";
    let file = "FROM alpine:3\nRUN sleep 9999\n";
    for (number, files) in [
        (1, vec![(".github/workflows/ci.yml", deaf)]),
        (
            2,
            vec![
                (".github/workflows/ci.yml", slow),
                ("slow/action.yml", action),
                ("slow/Dockerfile", file),
            ],
        ),
    ] {
        it.push("main", &files);
        let id = {
            let since = Instant::now();
            loop {
                let run = it.records("run").into_iter();
                let run = run
                    .filter(|run| run["fields"]["number"] == number)
                    .find_map(|run| run["id"].as_str().map(str::to_owned));
                let job = it.records("run_job").into_iter().find(|job| {
                    run.as_deref() == job["fields"]["run"].as_str()
                        && job["fields"]["job"].is_string()
                });
                let id = job.and_then(|job| job["fields"]["job"].as_str().map(str::to_owned));
                // It can be asked for before any computer has heard of it.
                let printed = |id: &String| {
                    let said = it.house.try_to("job_output", &json!({ "id": id }));
                    said.is_ok_and(|said| said.to_string().contains("deaf now"))
                };
                if let Some(id) = id.filter(printed) {
                    break id;
                }
                assert!(since.elapsed() < Duration::from_secs(90), "it never began");
                std::thread::sleep(Duration::from_millis(200));
            }
        };
        std::thread::sleep(Duration::from_secs(2));
        assert_ne!(left_of(&id), "", "{number}");
        it.house.ok("stop_job", &json!({ "id": id }));
        let since = Instant::now();
        while !left_of(&id).is_empty() {
            assert!(
                since.elapsed() < Duration::from_secs(45),
                "{number}: it goes on"
            );
            std::thread::sleep(Duration::from_millis(500));
        }
        // And there is room for the next one.
        it.house.soon(&it.at, |now| now["here"] == true);
    }
}
