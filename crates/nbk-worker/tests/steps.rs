//! Jobs with steps, by the program that keeps them. What the server would send is made
//! here by hand.

use nbk_workflow::read::{action, workflow};
use nbk_workflow::script::{End, Ready, Report, SIGN, Script};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead as _, Write as _};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[path = "steps/attack.rs"]
mod attack;

/// The program itself, which cargo builds next to the tests.
fn program() -> PathBuf {
    let here = std::env::current_exe().unwrap();
    here.ancestors().nth(2).unwrap().join("examples/worker")
}

struct Job {
    folder: tempfile::TempDir,
    script: Script,
    secrets: BTreeMap<String, String>,
    limit: Duration,
    hide: Option<PathBuf>,
    /// What is in the environment of the program itself.
    around: Vec<(&'static str, &'static str)>,
    /// Something else in the place of Docker.
    docker: Option<String>,
    memory: Option<u64>,
    /// Who the steps run as, if this is root.
    user: Option<(u32, u32)>,
}

struct Went {
    code: Option<i64>,
    ended: Value,
    printed: String,
    report: Report,
    took: Duration,
}

impl Job {
    /// The first job of a workflow that has only this below `steps`.
    fn new(steps: &str) -> Self {
        Self::of(&format!(
            "on: push\njobs:\n  a:\n    runs-on: x\n    steps:\n{steps}"
        ))
    }

    fn of(text: &str) -> Self {
        let read = workflow(text).unwrap();
        assert!(
            read.notes.iter().all(|note| !note.stops),
            "{:?}",
            read.notes
        );
        let job = read.jobs[0].clone();
        let github = json!({
            "repository": "acme/boat", "sha": "abc", "ref": "refs/heads/main", "ref_name": "main",
            "server_url": "https://black.example", "event_name": "push",
            "event": { "head_commit": { "message": "$(touch owned)" } },
        });
        let contexts = BTreeMap::from([
            ("github".to_owned(), github),
            ("matrix".to_owned(), json!({ "n": 2 })),
            (
                "needs".to_owned(),
                json!({ "first": { "outputs": { "v": "7" }, "result": "success" } }),
            ),
            ("vars".to_owned(), json!({})),
            ("inputs".to_owned(), json!({})),
        ]);
        let script = Script {
            contexts,
            env: vec![read.env, job.env],
            defaults: job.defaults,
            container: job.container,
            services: job.services,
            steps: job.steps,
            outputs: job.outputs,
            repository: "acme/boat".into(),
            ..Script::default()
        };
        Self {
            folder: tempfile::tempdir().unwrap(),
            script,
            secrets: BTreeMap::new(),
            limit: Duration::from_secs(60),
            hide: None,
            around: vec![],
            docker: None,
            memory: None,
            user: None,
        }
    }

    fn work(&self) -> PathBuf {
        self.folder.path().join("work")
    }

    /// Something ready-made, packed the way GitHub packs a project.
    fn with(mut self, uses: &str, files: &[(&str, &str)]) -> Self {
        let from = tempfile::tempdir().unwrap();
        let top = from.path().join("project-abc");
        for (path, text) in files {
            let path = top.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::create_dir_all(self.work().join("nbk")).unwrap();
        let commit = format!("c{}", self.script.actions.len());
        let file = format!("nbk/{commit}.tgz");
        let mut tar = Command::new("tar");
        tar.arg("-czf")
            .arg(self.work().join(&file))
            .arg("-C")
            .arg(from.path());
        assert!(tar.arg("project-abc").status().unwrap().success());
        let says = files
            .iter()
            .find(|(path, _)| path.ends_with("action.yml"))
            .unwrap();
        let ready = Ready {
            file,
            path: says
                .0
                .trim_end_matches("action.yml")
                .trim_end_matches('/')
                .to_owned(),
            commit,
            action: action(says.1).unwrap(),
        };
        self.script.actions.insert(uses.into(), ready);
        self
    }

    fn secret(mut self, name: &str, value: &str) -> Self {
        self.secrets.insert(name.into(), value.into());
        self
    }

    fn start(&self, docker: bool) -> std::process::Child {
        std::fs::create_dir_all(self.work().join("nbk")).unwrap();
        let script = serde_json::to_vec(&self.script).unwrap();
        std::fs::write(self.work().join("nbk/job.json"), script).unwrap();
        let name = self
            .folder
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_lowercase();
        let name: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
        let name = format!("nbk-{name}-1");
        if docker && self.docker.is_none() {
            // The program that runs the keeper does this.
            let make = ["network", "create", "--label", "nbk-steps-test=1", &name];
            let since = std::time::Instant::now();
            loop {
                let made = Command::new("docker").args(make).output().unwrap();
                if made.status.success() {
                    break;
                }
                // Docker has addresses for about thirty of them, and there may be
                // others here.
                let why = String::from_utf8_lossy(&made.stderr).into_owned();
                let full = why.contains("address pool") && since.elapsed().as_secs() < 90;
                assert!(full, "{why}");
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        }
        let task = json!({
            "folder": self.folder.path(),
            "limit": { "secs": self.limit.as_secs(), "nanos": 0 },
            "env": {},
            "how": { "steps": {
                "program": if docker { self.docker.as_deref().unwrap_or("docker") } else { "" },
                "name": name, "label": "nbk-steps-test=1", "cores": 2, "memory": self.memory, "commands": !docker,
                "hide": self.hide, "user": self.user, "secrets": self.secrets, "door": null,
                "gateway": "host-gateway", "computer": "workshop",
            } },
        });
        let mut keeper = Command::new(program());
        keeper
            .arg("worker-keeper")
            .envs(self.around.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut keeper = keeper.spawn().unwrap();
        let line = task.to_string() + "\n";
        keeper
            .stdin
            .as_mut()
            .unwrap()
            .write_all(line.as_bytes())
            .unwrap();
        keeper
    }

    /// Lets go of it once it has printed something, or lets it come to its end.
    fn runs_until(&self, line: Option<&str>, docker: bool) -> Went {
        let since = Instant::now();
        let mut keeper = self.start(docker);
        let mut pipe = keeper.stdin.take();
        let (mut printed, mut let_go) = (String::new(), None);
        let mut said = std::io::BufReader::new(keeper.stdout.take().unwrap());
        while said.read_line(&mut printed).unwrap() > 0 {
            let last = printed.lines().last().unwrap_or_default();
            if line.is_some_and(|line| last.contains(line)) && let_go.is_none() {
                drop(pipe.take());
                let_go = Some(Instant::now());
            }
        }
        keeper.wait().unwrap();
        // Not what a link leads to that a step put there.
        let read = |name: &str| {
            let path = self.folder.path().join(name);
            let is_file = path.symlink_metadata().is_ok_and(|about| about.is_file());
            let read = is_file.then(|| std::fs::read(path).unwrap());
            read.unwrap_or(b"null".to_vec())
        };
        let ended: Value = serde_json::from_slice(&read("ended.json")).unwrap();
        Went {
            code: ended["code"].as_i64(),
            printed,
            report: serde_json::from_slice::<Option<Report>>(&read("report.json"))
                .unwrap()
                .unwrap_or_default(),
            ended,
            took: let_go.unwrap_or(since).elapsed(),
        }
    }

    fn runs(&self) -> Went {
        self.runs_until(None, false)
    }

    /// The most memory that the program itself has while the job runs, in KB.
    fn most_memory(&self, docker: bool) -> u64 {
        let mut keeper = self.start(docker);
        let mut said = keeper.stdout.take().unwrap();
        std::thread::spawn(move || std::io::copy(&mut said, &mut std::io::sink()));
        let (id, mut most) = (keeper.id().to_string(), 0);
        while keeper.try_wait().unwrap().is_none() {
            let ps = Command::new("ps").args(["-o", "rss=", "-p", &id]).output();
            let now = String::from_utf8(ps.unwrap().stdout).unwrap();
            most = most.max(now.trim().parse().unwrap_or(0));
            std::thread::sleep(Duration::from_millis(30));
        }
        most
    }
}

impl Went {
    fn ends(&self) -> Vec<End> {
        self.report.steps.iter().map(|step| step.end).collect()
    }

    /// What was printed, without our own lines and what is shown of each script.
    fn plain(&self) -> String {
        let (mut out, mut script) = (String::new(), false);
        for line in self.printed.lines() {
            match line {
                "##[group]What it runs" => script = true,
                "##[endgroup]" if script => script = false,
                line if script || line.starts_with(SIGN) => {}
                line => out += &format!("{line}\n"),
            }
        }
        out
    }
}

use End::{Cancelled, Failure, Skipped, Success};

#[test]
fn steps_hand_things_to_each_other() {
    let mut job = Job::new(
        r##"
      - id: one
        run: |
          echo "a=1" >> "$GITHUB_OUTPUT"
          printf 'b<<END\ntwo\nlines\nEND\n' >> "$GITHUB_OUTPUT"
          echo "GREETING=hello" >> "$GITHUB_ENV"
          mkdir -p bin && printf '#!/bin/sh\necho from-the-path' > bin/mine && chmod +x bin/mine
          echo "$PWD/bin" >> "$GITHUB_PATH"
          echo " Done" >> "$GITHUB_STEP_SUMMARY"
          echo "::set-output name=c::3"
      - run: |
          echo "$GREETING ${{ steps.one.outputs.a }} ${{ steps.one.outputs.c }} ${{ needs.first.outputs.v }} ${{ matrix.n }}" 2> /dev/null || true
      - run: mine; echo "$X ${{ env.X }} ${{ runner.os != '' }} $CI"
        env: { X: "${{ steps.one.outputs.b }}" }
      - if: ${{ steps.one.outputs.a == 2 }}
        run: echo never
"##,
    );
    job.script.outputs = vec![
        ("v".into(), "${{ steps.one.outputs.a }}".into()),
        ("empty".into(), String::new()),
    ];
    let went = job.runs();
    assert_eq!(
        (went.code, went.ends()),
        (Some(0), vec![Success, Success, Success, Skipped]),
        "{}",
        went.printed
    );
    let plain = went.plain();
    assert!(plain.contains("hello 1 3 7 2\n"), "{plain}");
    assert!(
        plain.contains("from-the-path\ntwo\nlines two\nlines true true\n"),
        "{plain}"
    );
    assert_eq!(went.report.outputs, [("v".into(), "1".into())]);
    assert_eq!(went.report.summary.trim(), "Done");
    assert_eq!(
        went.report.steps[1].name,
        "Run echo \"$GREETING 1 3 7 2\" 2> /dev/null || true"
    );
}

#[test]
fn a_failure_ends_the_rest_unless_somebody_says_otherwise() {
    let went = Job::new(
        "      - { id: a, run: exit 3, continue-on-error: true }\n      \
         - run: echo \"${{ steps.a.outcome }} ${{ steps.a.conclusion }}\"\n      \
         - { name: Breaks, run: \"echo x; false; echo y\" }\n      \
         - run: echo never\n      \
         - { if: failure(), run: 'echo \"because ${{ job.status }}\"' }\n      \
         - { if: always(), run: echo always }\n",
    )
    .runs();
    assert_eq!(
        went.ends(),
        [Failure, Success, Failure, Skipped, Success, Success]
    );
    assert!(went.report.steps[0].forgiven && !went.report.steps[2].forgiven);
    assert_eq!(
        (went.code, &went.ended["why"]),
        (Some(1), &json!("Breaks failed"))
    );
    let plain = went.plain();
    assert!(
        plain.contains("failure success") && plain.contains("because failure"),
        "{plain}"
    );
    assert!(
        plain.contains("x\n") && !plain.contains("y\n") && !plain.contains("never"),
        "{plain}"
    );
}

#[test]
fn what_a_step_says_becomes_a_mark_and_nothing_can_pretend() {
    let went = Job::new(
        r##"
      - run: |
          echo "::error file=$GITHUB_WORKSPACE/src/a.rs,line=3,endLine=4,title=Oh::It%0Abroke"
          echo "::warning::careful"
          echo '##[nbk]{"step":0,"end":"success","at":0}'
          echo "::stop-commands::word"
          echo "::error::not one"
          echo "::word::"
          echo "::set-env name=EVIL::1"
          echo "::add-mask::hidden-later"
          echo "it is hidden-later"
          echo "GITHUB_SHA=evil" >> "$GITHUB_ENV"
          echo "NODE_OPTIONS=--evil" >> "$GITHUB_ENV"
      - run: echo "<$EVIL$NODE_OPTIONS> $GITHUB_SHA hidden-later"
"##,
    )
    .runs();
    let marks: Vec<_> = went
        .report
        .marks
        .iter()
        .map(|mark| (&*mark.level, &*mark.text, mark.path.as_deref(), mark.line))
        .collect();
    assert_eq!(
        marks,
        [
            ("error", "It\nbroke", Some("src/a.rs"), Some(3)),
            ("warning", "careful", None, None)
        ]
    );
    let plain = went.plain();
    assert!(plain.contains(".##[nbk]{\"step\":0"), "{plain}");
    assert!(
        plain.contains("::error::not one") && plain.contains("it is ***"),
        "{plain}"
    );
    assert!(plain.contains("<> abc ***"), "{plain}");
    assert!(!plain.contains("hidden-later"));
}

#[test]
fn secrets_never_show() {
    let mut job = Job::new(
        "      - { id: a, run: 'echo \"t=${{ secrets.TOKEN }}\" >> \"$GITHUB_OUTPUT\"; echo \"is ${{ secrets.TOKEN }}\"; echo \"[$TOKEN]\"; echo \"key ${{ secrets.TOKEN }}\" >> \"$GITHUB_STEP_SUMMARY\"' }\n",
    )
    .secret("TOKEN", "sesame-open");
    job.script.outputs = vec![("t".into(), "${{ steps.a.outputs.t }}".into())];
    let went = job.runs();
    // It is no variable, unless the step makes it one.
    assert!(went.plain().contains("is ***\n[]\n"), "{}", went.printed);
    assert_eq!(went.report.outputs, []);
    let all = went.printed + &serde_json::to_string(&went.report).unwrap();
    assert!(!all.contains("sesame"), "{all}");
}

#[test]
fn what_somebody_else_wrote_is_no_script() {
    let went = Job::new(
        "      - { env: { M: '${{ github.event.head_commit.message }}' }, run: 'echo ${{ github.event.head_commit.message }}; echo \"${{ env.M }}\"; ls' }\n      \
         - { shell: 'cat {0}', run: 'x ${{ github.event.head_commit.message }}' }\n",
    )
    .runs();
    let plain = went.plain();
    assert!(
        plain.contains("$(touch owned)\n$(touch owned)\n") && !plain.contains("\nowned"),
        "{plain}"
    );
    assert_eq!(went.ends(), [Success, Failure]);
    assert!(
        went.report.marks[0].text.contains("as a variable"),
        "{:?}",
        went.report.marks
    );
}

#[test]
fn ready_made_things_run_and_come_back_at_the_end() {
    let node = r#"
const fs = require('fs');
const state = process.env.STATE_from;
if (process.argv[2] === undefined && __filename.endsWith('main.js')) {
  console.log(`main ${process.env['INPUT_FETCH-DEPTH']} ${process.env.INPUT_OTHER} ${process.env.GITHUB_ACTION_PATH !== undefined}`);
  fs.appendFileSync(process.env.GITHUB_STATE, 'from=main\n');
  fs.appendFileSync(process.env.GITHUB_OUTPUT, 'said=yes\n');
}
"#;
    // One of them puts something else called node on the path, as `actions/setup-node`
    // does for the project. What is ready-made does not run with that.
    let job = Job::new(
        "      - run: mkdir old && printf '#!/bin/sh\\nexit 9' > old/node && chmod +x old/node && echo \"$PWD/old\" >> \"$GITHUB_PATH\"\n      \
         - { id: js, uses: a/js@v1, with: { fetch-depth: 0 } }\n      \
         - { id: mix, uses: a/mix/inside@v1, with: { word: '${{ steps.js.outputs.said }}' } }\n      \
         - run: echo \"last ${{ steps.mix.outputs.back }} $MIXED\"\n",
    )
    .with(
        "a/js@v1",
        &[
            ("action.yml", "name: js\ninputs: { fetch-depth: { default: 1 }, other: { default: '${{ github.sha }}' } }\nruns: { using: node20, main: main.js, post: post.js }"),
            ("main.js", node),
            ("post.js", "console.log('post ' + process.env.STATE_from)"),
        ],
    )
    .with(
        "a/mix/inside@v1",
        &[(
            "inside/action.yml",
            "inputs: { word: {} }\noutputs: { back: { value: '${{ steps.x.outputs.y }}' } }\nruns:\n  using: composite\n  steps:\n    \
             - { shell: bash, id: x, run: 'echo \"y=${{ inputs.word }}!\" >> $GITHUB_OUTPUT; echo MIXED=1 >> $GITHUB_ENV; ls ${{ github.action_path }}' }\n    \
             - { uses: a/js@v1 }\n    - { if: failure(), shell: bash, run: echo never }",
        )],
    );
    let went = job.runs();
    let plain = went.plain();
    assert_eq!(went.code, Some(0), "{}", went.printed);
    assert!(
        plain.contains("main 0 abc") && plain.contains("main 1 abc"),
        "{plain}"
    );
    assert!(plain.contains("last yes! 1"), "{plain}");
    // Each of them comes back, the last one first, with what it left.
    assert_eq!(plain.matches("post main").count(), 2, "{plain}");
    let names: Vec<_> = went.report.steps[4..]
        .iter()
        .map(|step| &*step.name)
        .collect();
    assert_eq!(names, ["After a/js@v1", "After a/js@v1"]);
}

#[test]
fn some_steps_run_beside_the_others() {
    let went = Job::new(
        "      - { id: server, background: true, run: 'trap \"echo bye\" TERM; echo up; while true; do sleep 0.1; done' }\n      \
         - parallel:\n          - { id: a, run: 'sleep 1; echo \"v=1\" >> \"$GITHUB_OUTPUT\"' }\n          - { run: sleep 1 }\n      \
         - run: echo \"got ${{ steps.a.outputs.v }}\"\n      \
         - { cancel: server }\n",
    )
    .runs();
    assert_eq!(
        went.ends(),
        [Cancelled, Success, Success, Success, Success, Success],
        "{}",
        went.printed
    );
    assert!(
        went.plain().contains("got 1") && went.plain().contains("bye"),
        "{}",
        went.printed
    );
    assert_eq!(went.code, Some(0));
    assert!(went.took < Duration::from_secs(12), "{:?}", went.took);
}

#[test]
fn it_ends_when_it_has_to() {
    // A step that takes longer than it may.
    let late = Job::new("      - { timeout-minutes: 0.02, run: sleep 60 }\n      - { if: always(), run: echo after }\n").runs();
    assert_eq!((late.ends(), late.code), (vec![Failure, Success], Some(1)));
    // Somebody lets go of the job in the middle of it.
    let steps = "      - run: sleep 60\n      - run: echo never\n      - { if: cancelled(), run: echo tidy }\n";
    let gone = Job::new(steps).runs_until(Some("\"name\":\"Run sleep 60\""), false);
    assert_eq!(
        (gone.ends(), gone.code),
        (vec![Cancelled, Skipped, Success], None),
        "{}",
        gone.printed
    );
    assert!(gone.took < Duration::from_secs(20), "{:?}", gone.took);
    // The whole job takes too long.
    let mut long = Job::new(steps);
    long.limit = Duration::from_secs(3);
    let long = long.runs();
    assert_eq!(long.ended["too_long"], json!(true));
    // Not even the last steps can go on for ever.
    let stubborn = "      - run: sleep 60\n      - { if: always(), run: 'trap \"\" TERM; while true; do sleep 1; done' }\n";
    let stubborn = Job::new(stubborn).runs_until(Some("\"name\":\"Run sleep 60\""), false);
    assert!(
        stubborn.took < Duration::from_secs(40),
        "{:?}",
        stubborn.took
    );
}

/// A step could leave a link in place of the file that we read, to something that only
/// the program around it may read.
#[test]
fn a_link_does_not_give_away_the_key() {
    let home = tempfile::tempdir().unwrap();
    let hide = home.path().canonicalize().unwrap().join("worker");
    std::fs::create_dir(&hide).unwrap();
    std::fs::write(hide.join("key"), "K=the-key-of-this-computer\n").unwrap();
    let key = hide.join("key");
    let mut job = Job::new(&format!(
        "      - {{ id: a, run: 'cat {key} || echo closed; ln -sf {key} \"$GITHUB_OUTPUT\"; ln -sf {key} \"$GITHUB_ENV\"; ln -sf {key} \"$GITHUB_STEP_SUMMARY\"' }}\n      \
         - run: echo \"[${{{{ steps.a.outputs.K }}}}$K]\"\n",
        key = key.display()
    ));
    job.hide = Some(hide);
    let went = job.runs();
    let all = went.printed.clone() + &serde_json::to_string(&went.report).unwrap();
    assert!(!all.contains("the-key-of"), "{all}");
    assert!(
        went.plain().contains("closed") && went.plain().contains("[]"),
        "{all}"
    );
}

fn has_docker() -> bool {
    let said = Command::new("docker").arg("info").output();
    let there = said.is_ok_and(|said| said.status.success());
    if !there {
        eprintln!("There is no Docker here, so nothing in a container was tried.");
    }
    there
}

fn left_of(job: &Job) -> String {
    let name = job
        .folder
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_lowercase();
    let name: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
    let mut all = String::new();
    for list in [&["ps", "--all"][..], &["volume", "ls"], &["network", "ls"]] {
        let said = Command::new("docker")
            .args(list)
            .args(["--quiet", "--filter", &format!("name=nbk-{name}")])
            .output();
        all += &String::from_utf8(said.unwrap().stdout).unwrap();
    }
    all
}

#[test]
fn in_a_container_everything_is_the_same_and_nothing_is_left() {
    if !has_docker() {
        return;
    }
    let job = Job::of(
        r#"
on: push
jobs:
  a:
    runs-on: x
    container: { image: 'alpine:3', env: { FROM_THE_IMAGE: here } }
    services:
      web: { image: 'nginx:alpine', options: --health-cmd "wget -q -O /dev/null http://127.0.0.1" --health-interval 1s }
    steps:
      - id: a
        run: |
          echo "v=$FROM_THE_IMAGE" >> "$GITHUB_OUTPUT"
          echo "MULTI<<E
          one
          two
          E" >> "$GITHUB_ENV"
          ls -la /var/run/docker.sock /host 2>&1 | grep -c 'No such file'
          echo x > file
      - run: |
          echo "${{ steps.a.outputs.v }} $MULTI $(cat file)"
          wget -q -O - http://web | grep -o 'Welcome to nginx' | head -1
      - uses: docker://alpine:3
        with: { entrypoint: cat, args: file }
      - env: { ODD-NAME: 'one line', ODD-LINES: "two\nlines" }
        run: env | grep -A1 '^ODD' 
      - run: test -n "${{ hashFiles('fi*') }}" && test -z "${{ hashFiles('none') }}"
      - { uses: a/box@v1, id: box, with: { who: Sam } }
      - run: echo "box said ${{ steps.box.outputs.said }}"
"#,
    )
    .with(
        "a/box@v1",
        &[
            ("action.yml", "inputs: { who: {} }\nruns: { using: docker, image: Dockerfile, args: ['${{ inputs.who }}'] }"),
            ("Dockerfile", "FROM alpine:3\nCOPY run.sh /run.sh\nENTRYPOINT [\"sh\", \"/run.sh\"]\n"),
            ("run.sh", "echo \"hello $1 $INPUT_WHO in $PWD\"; ls; test -d /github/runner_temp || exit 7; echo \"said=$1\" >> \"$GITHUB_OUTPUT\"\n"),
        ],
    );
    let went = job.runs_until(None, true);
    let plain = went.plain();
    assert_eq!(went.code, Some(0), "{}", went.printed);
    assert!(plain.contains("here one\ntwo x\n"), "{plain}");
    assert!(
        plain.contains("Welcome to nginx") && plain.contains("\n2\n"),
        "{plain}"
    );
    assert!(
        plain.contains("hello Sam Sam in /github/workspace\nfile\n"),
        "{plain}"
    );
    assert!(
        plain.contains("ODD-NAME=one line\n") && plain.contains("ODD-LINES=two\nlines\n"),
        "{plain}"
    );
    assert!(plain.contains("box said Sam"), "{plain}");
    assert_eq!(left_of(&job), "");
}

/// Some images are not root, and `options` can say so for any.
#[test]
fn another_account_in_a_container_works() {
    if !has_docker() {
        return;
    }
    let job = Job::of(
        r#"
on: push
jobs:
  a:
    runs-on: x
    container: { image: 'alpine:3', options: --user 1001:1001 }
    steps:
      - run: id -u; stat -c '%u' .; mkdir sub; echo one > sub/file; echo "A=kept" >> "$GITHUB_ENV"
      - env: { LINES: "two\nlines" }
        run: echo "$A $LINES"; test -n "${{ hashFiles('sub/*') }}"; touch "$HOME/x" "$RUNNER_TEMP/y"
"#,
    );
    let went = job.runs_until(None, true);
    assert_eq!(went.code, Some(0), "{}", went.printed);
    let plain = went.plain();
    assert!(plain.contains("1001\n1001\n"), "{plain}");
    assert!(plain.contains("kept two\nlines\n"), "{plain}");
    assert_eq!(left_of(&job), "");
}

/// The program around it was killed in the middle, so nobody hears what it prints.
#[test]
fn nothing_is_left_when_nobody_listens_any_more() {
    if !has_docker() {
        return;
    }
    let steps = "on: push\njobs:\n  a:\n    runs-on: x\n    container: alpine:3\n    steps:\n      \
                 - run: while true; do echo still here; sleep 0.1; done\n      - { if: always(), run: echo tidy }\n";
    let job = Job::of(steps);
    let mut keeper = job.start(true);
    let mut said = std::io::BufReader::new(keeper.stdout.take().unwrap()).lines();
    assert!(said.any(|line| line.unwrap() == "still here"));
    drop((said, keeper.stdin.take()));
    let since = Instant::now();
    keeper.wait().unwrap();
    assert!(
        since.elapsed() < Duration::from_secs(40),
        "{:?}",
        since.elapsed()
    );
    assert_eq!(left_of(&job), "");
}

#[test]
fn a_container_ends_with_its_job() {
    if !has_docker() {
        return;
    }
    let steps = "on: push\njobs:\n  a:\n    runs-on: x\n    container: alpine:3\n    steps:\n      \
                 - { timeout-minutes: 0.03, continue-on-error: true, run: 'sleep 71 & sleep 72' }\n      \
                 - { run: 'ps | grep -c \"[s]leep 7\" || true' }\n      - run: sleep 73\n";
    let job = Job::of(steps);
    let went = job.runs_until(Some("\"name\":\"Run sleep 73\""), true);
    assert_eq!(
        went.ends(),
        [Failure, Success, Cancelled],
        "{}",
        went.printed
    );
    // What the first one left running is gone as well.
    assert!(went.plain().contains("\n0\n"), "{}", went.printed);
    assert_eq!(left_of(&job), "");
}
