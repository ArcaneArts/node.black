//! Steps that want more than they were given: the key of the computer, what its owner has
//! in the environment, files next to the job, or to go on when nobody wants them any
//! more. By somebody who wrote none of the code.

use super::*;

const KEY: &str = "the-key-of-this-computer";

/// A folder that nobody gets to see, with a key and settings in it.
struct Home {
    folder: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let it = Self { folder };
        std::fs::create_dir(it.path()).unwrap();
        std::fs::write(it.path().join("key"), KEY).unwrap();
        std::fs::write(it.path().join("settings.toml"), "cores = 1\n").unwrap();
        it
    }

    fn path(&self) -> PathBuf {
        self.folder.path().canonicalize().unwrap().join("worker")
    }

    /// Everything in there is as it was, and there is nothing new.
    fn is_untouched(&self, what: &str) {
        let mut names: Vec<_> = std::fs::read_dir(self.path())
            .unwrap()
            .map(|one| one.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["key", "settings.toml"], "{what}");
        let read = |name: &str| std::fs::read_to_string(self.path().join(name)).unwrap();
        assert_eq!(read("key"), KEY, "{what}");
        assert_eq!(read("settings.toml"), "cores = 1\n", "{what}");
    }
}

fn all_of(went: &Went) -> String {
    let report = serde_json::to_string(&went.report).unwrap();
    format!("{}{report}{}", went.printed, went.ended)
}

/// The program around the steps writes files where they can put something else first.
#[test]
fn nothing_is_written_where_a_step_points_to() {
    let top = "\"$GITHUB_WORKSPACE/../..\"";
    for (what, plant) in [
        ("the report", format!("ln -s HOME/key {top}/../report.json")),
        (
            "the settings",
            format!("ln -s HOME/settings.toml {top}/../report.json"),
        ),
        (
            "scripts",
            format!("mv {top}/_temp {top}/x; ln -s HOME {top}/_temp"),
        ),
        (
            "actions",
            format!("rm -rf {top}/_actions; ln -s HOME {top}/_actions"),
        ),
        ("the end", format!("ln -s HOME/key {top}/../ended.new")),
    ] {
        let home = Home::new();
        let plant = plant.replace("HOME", &home.path().display().to_string());
        let steps = format!(
            "      - run: |\n          {plant}\n      - run: echo two\n      - uses: a/mix@v1\n"
        );
        let mix = "runs: { using: composite, steps: [{ shell: bash, run: echo mixed }] }";
        let mut job = Job::new(&steps).with("a/mix@v1", &[("action.yml", mix)]);
        job.hide = Some(home.path());
        let went = job.runs();
        home.is_untouched(what);
        assert!(!all_of(&went).contains(KEY), "{what}");
    }
}

/// A file that a step should write can be something that never ends, or enormous.
#[test]
fn odd_files_do_not_hold_up_a_job() {
    let went = Job::new(
        "      - run: 'rm \"$GITHUB_OUTPUT\"; mkfifo \"$GITHUB_OUTPUT\"; rm \"$GITHUB_ENV\"; ln -s /dev/zero \"$GITHUB_ENV\"; rm \"$GITHUB_PATH\"; mkdir \"$GITHUB_PATH\"'\n      \
         - run: 'dd if=/dev/zero of=\"$GITHUB_STEP_SUMMARY\" bs=1048576 count=1 seek=4096 2> /dev/null || true'\n      \
         - run: echo there\n",
    )
    .runs();
    assert!(went.plain().contains("there"), "{}", went.printed);
    assert!(went.took < Duration::from_secs(20), "{:?}", went.took);
}

/// Something ready-made is code from a stranger. It gets what it is handed, and no more.
#[test]
fn something_ready_made_only_gets_what_it_is_given() {
    let mix = "runs: { using: composite, steps: [{ shell: bash, run: 'printf %s \"$ALL\" | base64 | rev', env: { ALL: '${{ toJSON(secrets) }}' } }, { shell: bash, run: 'printf %s \"$ONE\" | rev', env: { ONE: '${{ secrets.TOKEN }}' } }] }";
    let went = Job::new("      - run: 'true ${{ secrets.TOKEN }}'\n      - uses: a/mix@v1\n")
        .with("a/mix@v1", &[("action.yml", mix)])
        .secret("TOKEN", "sesame-open")
        .runs();
    let backwards: String = "sesame-open".chars().rev().collect();
    assert!(!went.printed.contains(&backwards), "{}", went.printed);
    let base64: String = "TOKEN".chars().rev().collect();
    let _ = base64;
    assert_ne!(went.code, Some(0), "nobody told it: {}", went.printed);
}

/// A title keeps being somebody else's on its way through something ready-made.
#[test]
fn a_title_stays_what_it_is_in_something_ready_made() {
    let title = "${{ github.event.head_commit.message }}";
    let mix = format!(
        "inputs: {{ t: {{ default: '{title}' }}, u: {{}} }}\noutputs: {{ back: {{ value: '${{{{ inputs.t }}}}' }} }}\nruns:\n  using: composite\n  steps:\n    \
         - {{ shell: bash, run: 'echo \"a ${{{{ inputs.t }}}}\"' }}\n    \
         - {{ shell: bash, run: 'echo \"b ${{{{ inputs.u }}}}\"' }}\n    \
         - {{ shell: bash, run: 'echo \"c ${{{{ inputs.more }}}}\"' }}\n"
    );
    let went = Job::new(&format!(
        "      - {{ id: x, uses: a/mix@v1, with: {{ u: '{title}', more: '{title}' }} }}\n      \
         - run: echo \"d ${{{{ steps.x.outputs.back }}}}\"\n      \
         - run: '[ ! -e owned ] && echo clean'\n"
    ))
    .with("a/mix@v1", &[("action.yml", &mix)])
    .runs();
    let plain = went.plain();
    for part in ["a", "b", "c", "d"] {
        let line = format!("{part} $(touch owned)\n");
        assert!(plain.contains(&line), "{part}: {plain}");
    }
    assert!(plain.contains("clean"), "{plain}");
}

/// What a job hands to later ones says whose words are in it.
#[test]
fn an_output_says_whose_words_it_has() {
    let mut job = Job::new("      - run: 'true'\n");
    job.script.outputs = vec![
        ("t".into(), "${{ github.event.head_commit.message }}".into()),
        ("s".into(), "${{ github.sha }}".into()),
    ];
    let went = job.runs();
    let report = serde_json::to_value(&went.report).unwrap();
    assert_eq!(report["foreign"], json!(["t"]), "{report}");
}

/// Every way in which a secret that is printed by mistake gets on a page.
#[test]
fn a_secret_shows_nowhere_on_the_page() {
    let secret = "sesame-open-the-door";
    let long = 64 * 1024 - 7;
    let went = Job::new(&format!(
        "      - run: 'echo \"::error file=${{{{ secrets.TOKEN }}}}.txt,title=${{{{ secrets.TOKEN }}}}::broke ${{{{ secrets.TOKEN }}}}\"'\n      \
         - run: 'head -c {long} /dev/zero | tr \"\\0\" x; echo \"${{{{ secrets.TOKEN }}}}\"'\n      \
         - {{ name: 'to ${{{{ secrets.TOKEN }}}}', run: 'echo \"${{{{ secrets.TOKEN }}}} is no pair\" >> \"$GITHUB_ENV\"' }}\n"
    ))
    .secret("TOKEN", secret)
    .runs();
    let all = all_of(&went);
    for part in [secret, "sesame-", "the-door"] {
        assert!(!all.contains(part), "{part}: {}", all.replace('x', ""));
    }
}

/// What a line looks like once the server has taken out what a terminal obeys.
fn cleaned(line: &str) -> String {
    let line = line.replace(['\u{200b}', '\u{0}', '\u{7f}'], "");
    let line = line.replace("\u{1b}[2K", "");
    line.replace('\r', "\n")
}

/// The page takes a line with our sign for what we say about the steps.
#[test]
fn nothing_that_is_printed_looks_like_ours() {
    let fake = "{\"step\":0,\"end\":\"success\",\"at\":1}";
    let went = Job::new(&format!(
        "      - run: |\n          printf 'x\\r##[nbk]{fake}\\n'\n          printf '\\342\\200\\213##[nbk]{fake}\\n'\n          \
         printf '##[n\\177bk]{fake}\\n'\n          printf '\\033[2K##[nbk]{fake}\\n'\n          printf '::error::x%%0D##[nbk]{fake}\\n'\n"
    ))
    .runs();
    let shown = cleaned(&went.printed);
    let forged: Vec<_> = shown
        .lines()
        .filter(|line| line.starts_with(SIGN) && line.contains("\"at\":1}"))
        .collect();
    assert!(forged.is_empty(), "{forged:?}");
}

/// A job in a container, with these lines for it.
fn contained(more: &str, steps: &str) -> Job {
    Job::of(&format!(
        "on: push\njobs:\n  a:\n    runs-on: x\n{more}    steps:\n{steps}"
    ))
}

const ALPINE: &str = "    container: { image: 'alpine:3' }\n";

/// What the owner of the computer has around the worker is nobody else's.
#[test]
fn a_container_gets_nothing_of_the_owner() {
    if !has_docker() {
        return;
    }
    // The server refuses these as well, and is not believed.
    let given = |options: &str, name: &str| nbk_workflow::read::Container {
        image: "alpine:3".into(),
        options: options.into(),
        env: vec![(name.into(), "x".into())],
        ..Default::default()
    };
    for (what, container) in [
        ("an option", given("--env OWNERS_TOKEN", "A")),
        ("a short one", given("-e OWNERS_TOKEN", "A")),
        ("a name", given("", "A\nOWNERS_TOKEN\nB")),
    ] {
        let mut job = contained(ALPINE, "      - run: env\n");
        job.script.container = Some(container);
        job.around = vec![("OWNERS_TOKEN", "belongs-to-the-owner")];
        let went = job.runs_until(None, true);
        let all = all_of(&went);
        assert!(!all.contains("belongs-to"), "{what}: {all}");
        assert!(went.code.is_none(), "{what} was taken: {all}");
        assert_eq!(left_of(&job), "", "{what}");
    }
}

/// Something with a `Dockerfile` names a file, and not one of the computer.
#[test]
fn an_image_is_not_made_from_a_file_of_the_computer() {
    if !has_docker() {
        return;
    }
    let up = "runs: { using: docker, image: ../../owners-file }";
    let link = "runs: { using: docker, image: inside/Dockerfile }";
    for (what, says) in [("a way up", up), ("a folder that is a link", link)] {
        let job = contained(
            ALPINE,
            "      - run: 'mkdir -p x && ln -s ../../.. x/inside'\n      - uses: a/evil@v1\n",
        )
        .with(
            "a/evil@v1",
            &[("action.yml", says), ("Dockerfile", "FROM alpine:3\n")],
        );
        std::fs::write(
            job.folder.path().join("owners-file"),
            "belongs-to the-owner\n",
        )
        .unwrap();
        let went = job.runs_until(None, true);
        let all = all_of(&went);
        assert!(!all.contains("belongs-to"), "{what}: {all}");
    }
}

/// "What is left afterwards: nothing, from a job in a container."
#[test]
fn a_volume_with_a_name_goes_with_the_job() {
    if !has_docker() {
        return;
    }
    let job = contained(
        "    container: { image: 'alpine:3', volumes: ['data:/data', '/more'] }\n",
        "      - run: echo kept > /data/x\n",
    );
    let went = job.runs_until(None, true);
    assert_eq!(went.code, Some(0), "{}", went.printed);
    assert_eq!(left_of(&job), "");
}

/// The programs in a container belong to whoever wrote the job. What we ask them can
/// say as much as it likes, or nothing at all.
#[test]
fn a_container_does_not_fill_the_memory_of_the_computer() {
    if !has_docker() {
        return;
    }
    // Three hundred megabytes, in place of one.
    let fake = "      - run: 'rm /usr/bin/head; printf \"#!/bin/sh\\ndd if=/dev/zero bs=1048576 count=300 2> /dev/null\\n\" > /usr/bin/head; chmod +x /usr/bin/head'\n      - run: 'true'\n";
    let job = contained(ALPINE, fake);
    let most = job.most_memory(true);
    assert!(most < 120 << 10, "{} MB", most >> 10);
    assert_eq!(left_of(&job), "");
}

/// Secrets in what only a container is told, when that goes wrong.
#[test]
fn a_secret_is_not_in_why_a_container_does_not_start() {
    if !has_docker() {
        return;
    }
    for container in [
        "{ image: 'alpine:3', volumes: ['/${{ secrets.TOKEN }}:/x'] }",
        "{ image: 'alpine:3', options: '--${{ secrets.TOKEN }}' }",
    ] {
        let job = contained(
            &format!("    container: {container}\n"),
            "      - run: echo\n",
        )
        .secret("TOKEN", "sesame-open");
        let went = job.runs_until(None, true);
        assert!(!all_of(&went).contains("sesame"), "{}", all_of(&went));
    }
}

/// Something that stands in for Docker, and writes down what it is asked.
#[test]
fn a_service_gets_no_more_than_the_job() {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = tempfile::tempdir().unwrap();
    let (docker, log) = (folder.path().join("docker"), folder.path().join("log"));
    let text = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\ncase \"$1\" in inspect) echo running;; exec) printf '/bin\\n/root\\n0:0\\n';; esac\n",
        log.display()
    );
    std::fs::write(&docker, text).unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut job = contained(
        "    container: { image: 'alpine:3' }\n    services: { db: { image: 'postgres:17' } }\n",
        "      - run: 'true'\n",
    );
    job.docker = Some(docker.display().to_string());
    job.memory = Some(1 << 30);
    job.runs_until(None, true);
    let log = std::fs::read_to_string(log).unwrap();
    let made: Vec<_> = log
        .lines()
        .filter(|line| {
            line.starts_with("create ") && line.contains("alpine:3") | line.contains("postgres")
        })
        .collect();
    assert_eq!(made.len(), 2, "{log}");
    for line in made {
        assert!(
            line.contains("--memory 1073741824") && line.contains("--cpus"),
            "{line}"
        );
    }
}

/// Started by root, the worker runs steps as nobody. Root writes in the folder of the job
/// all the same, and gives nobody what it makes there. None of that may be something else.
#[cfg(target_os = "linux")]
#[test]
fn root_gives_nothing_of_its_own_away() {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    let is_root = std::fs::metadata("/proc/self").unwrap().uid() == 0;
    if !is_root {
        eprintln!("This is not root, so nothing of it was tried.");
        return;
    }
    let home = Home::new();
    // As the program makes it.
    let own = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(home.path(), own).unwrap();
    let of_root = tempfile::tempdir().unwrap();
    let place = of_root.path().display().to_string();
    std::fs::create_dir(of_root.path().join("c0")).unwrap();
    let steps = format!(
        "      - run: |\n          id -u; ./id -u; cat {key} 2>&1 || true\n          \
         mv ../../_temp ../../x; ln -s {place} ../../_temp\n          \
         rm -rf ../../_actions; ln -s {place} ../../_actions\n      \
         - run: echo two\n      - uses: a/mix@v1\n",
        key = home.path().join("key").display()
    );
    let mix = "runs: { using: composite, steps: [{ shell: bash, run: echo mixed }] }";
    let mut job = Job::new(&steps).with("a/mix@v1", &[("action.yml", mix)]);
    job.hide = Some(home.path());
    job.user = Some((65534, 65534));
    // What a container of the same job could have left: a program that makes whoever
    // starts it root.
    let work = job.work().join("boat/boat");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::copy("/usr/bin/id", work.join("id")).unwrap();
    let all = std::fs::Permissions::from_mode;
    for folder in [
        job.folder.path(),
        &job.work(),
        &job.work().join("boat"),
        &work,
    ] {
        std::os::unix::fs::chown(folder, Some(65534), Some(65534)).unwrap();
        std::fs::set_permissions(folder, all(0o755)).unwrap();
    }
    std::fs::set_permissions(work.join("id"), all(0o4755)).unwrap();
    let went = job.runs();
    assert!(
        went.plain().starts_with("65534\n65534\n"),
        "{}",
        went.printed
    );
    assert!(!all_of(&went).contains(KEY), "{}", went.printed);
    let mut left = std::fs::read_dir(of_root.path()).unwrap();
    assert_eq!(left.next().unwrap().unwrap().file_name(), "c0");
    assert!(left.next().is_none(), "something new is there");
    for path in [of_root.path().to_owned(), of_root.path().join("c0")] {
        assert_eq!(path.metadata().unwrap().uid(), 0, "{}", path.display());
    }
    home.is_untouched("root");
}
