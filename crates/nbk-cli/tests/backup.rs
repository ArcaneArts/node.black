//! Backups with the real program: while the server runs, when it is killed, and
//! back onto an empty machine.

mod common;

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

fn nbk() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
    // A test is a place where running as root is nobody's mistake.
    command.env("NBK_ALLOW_ROOT", "1").stdin(Stdio::null());
    command.env_remove("NBK_FOLDER");
    command
}

/// Runs a command to its end, and gives what it said.
#[track_caller]
fn done(command: &mut Command) -> String {
    let out = command.output().expect("nbk starts");
    assert!(out.status.success(), "{}", all_of(&out));
    String::from_utf8(out.stdout).unwrap()
}

fn all_of(out: &Output) -> String {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    text(&out.stdout) + &text(&out.stderr)
}

struct Server {
    child: Child,
    address: String,
    invite: Option<String>,
}

impl Server {
    /// Without waiting for a link that only comes the first time.
    fn start_quickly(folder: &Path) -> Self {
        Self::start_and_wait(folder, false)
    }

    fn start(folder: &Path) -> Self {
        Self::start_and_wait(folder, true)
    }

    fn start_and_wait(folder: &Path, for_link: bool) -> Self {
        let mut command = nbk();
        command.args(["serve", "--listen", "127.0.0.1:0", "--name", "Tidewater"]);
        command
            .args(["--person", "Sam Reed", "--folder"])
            .arg(folder);
        let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap()).lines();
        let first = out.next().unwrap().unwrap();
        let address = first.strip_prefix("node.black is at ").unwrap().to_owned();
        // The link comes a few lines later, and only the first time.
        let (to, said) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in out.map_while(Result::ok) {
                let _ = to.send(line);
            }
        });
        let start = format!("{address}/invite/");
        let mut invite = None;
        while for_link && let Ok(line) = said.recv_timeout(Duration::from_millis(1500)) {
            if let Some(code) = line.strip_prefix(&start) {
                invite = Some(code.to_owned());
                break;
            }
        }
        std::mem::forget(said);
        Self {
            child,
            address,
            invite,
        }
    }

    #[track_caller]
    fn ok(&self, path: &str, key: &str, body: &Value) -> Value {
        let (status, said) = self.ask(path, key, body);
        assert_eq!(status, 200, "{path} {body}: {said}");
        said
    }

    fn ask(&self, path: &str, key: &str, body: &Value) -> (u16, Value) {
        let config = ureq::Agent::config_builder().http_status_as_error(false);
        let config = config.timeout_global(Some(Duration::from_secs(60)));
        let mut ask = config
            .build()
            .new_agent()
            .post(format!("{}{path}", self.address));
        if !key.is_empty() {
            ask = ask.header("authorization", format!("Bearer {key}"));
        }
        let mut got = ask.send_json(body).unwrap();
        let said: Value = got.body_mut().read_json().unwrap();
        (got.status().as_u16(), said)
    }

    fn write(&self, key: &str, name: &str, text: &str) {
        let new = json!({"in": "/", "name": name, "text": text});
        self.ok("/v1/create", key, &new);
    }

    /// Every file at the top with what is in it, and every event.
    fn everything(&self, key: &str) -> Vec<String> {
        let list = self.ok("/v1/list", key, &json!({"ref": "/", "limit": 1000}));
        let mut out = Vec::new();
        for item in list["items"].as_array().unwrap() {
            let name = item["name"].as_str().unwrap();
            out.push(format!("{name} {} {}", item["kind"], item["rev"]));
            if name.ends_with(".md") {
                let ask = ureq::get(format!("{}/v1/read", self.address));
                let ask = ask.query("ref", format!("/{name}"));
                let ask = ask.header("authorization", format!("Bearer {key}"));
                let text = ask.call().unwrap().body_mut().read_to_string().unwrap();
                out.push(format!("  {text}"));
            }
        }
        let query = json!({"ref": "/Work", "query": {"kind": "event", "limit": 1000}});
        let events = self.ok("/v1/query", key, &query);
        let events = events["items"].as_array().unwrap().iter();
        out.extend(events.map(|event| event["fields"].to_string()));
        out.sort();
        out
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn an_organization_comes_back_on_an_empty_machine() {
    let home = tempfile::tempdir().unwrap();
    let (first, place) = (
        home.path().join("first"),
        home.path().join("other disk/tidewater"),
    );
    let server = Server::start(&first);
    let invite = server.invite.as_deref().expect("a link");
    let came = common::let_in(&server.address, invite);
    let key = came["key"].as_str().unwrap().to_owned();
    let new = json!({"in": "/", "name": "Work", "kind": "calendar"});
    server.ok("/v1/create", &key, &new);
    for n in 0..20 {
        server.write(
            &key,
            &format!("file {n}.md"),
            &format!("Number {n}\n").repeat(n + 1),
        );
        let event = json!({"title": format!("Event {n}"), "start": "2026-12-28T15:00"});
        let add = json!({"ref": "/Work", "action": "add", "input": event});
        server.ok("/v1/call", &key, &add);
    }

    // The server has the organization, so it makes the backup.
    let here = |command: &mut Command| done(command.arg("--folder").arg(&first));
    let said = here(nbk().args(["backup", "add"]).arg(&place));
    assert!(
        said.contains("The server is making it.") && said.contains("done,"),
        "{said}"
    );
    assert!(
        said.contains("only on this computer"),
        "nobody has the key yet: {said}"
    );
    server.write(&key, "after.md", "One more.\n");
    let said = here(nbk().args(["backup", "now"]));
    assert!(said.contains("done,"), "{said}");
    // The same from the app, for whoever runs the organization.
    let told = server.ok("/v1/get_backups", &key, &json!({}));
    let there = &told["places"][0];
    assert!(
        there["path"]
            .as_str()
            .unwrap()
            .ends_with("other disk/tidewater"),
        "{told}"
    );
    let known = (
        &there["states"],
        &there["failing"],
        &told["key_saved"],
        &told["troubles"],
    );
    assert_eq!(known, (&json!(2), &Value::Null, &json!(false), &json!([])));
    assert_eq!(server.ok("/v1/backup_now", &key, &json!({})), json!({}));
    let expected = server.everything(&key);

    // Killed while it makes one.
    server.write(
        &key,
        "too late.md",
        "Nobody asked for a backup of this yet.\n",
    );
    let mut asked = nbk();
    asked
        .args(["backup", "now", "--folder"])
        .arg(&first)
        .stdout(Stdio::null());
    let mut asked = asked.spawn().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    drop(server);
    let _ = (asked.kill(), asked.wait());
    let said = here(nbk().args(["backup", "check", "--all"]));
    assert!(said.contains("states are whole"), "{said}");

    let paper = here(nbk().arg("key"));
    let paper = paper.trim();
    assert!(
        paper.starts_with("NBK-") && paper.lines().count() == 1,
        "{paper}"
    );
    here(nbk().args(["key", "--saved"]));
    let said = here(nbk().args(["backup", "list"]));
    assert!(
        said.contains("last good one") && !said.contains("only on this computer"),
        "{said}"
    );

    // Everything here is gone but the other disk and a piece of paper.
    std::fs::remove_dir_all(&first).unwrap();
    let second = home.path().join("second");
    let restore = |state: &[&str], key: &str| {
        let mut command = nbk();
        command
            .arg("restore")
            .arg(&place)
            .arg("--folder")
            .arg(&second)
            .args(state);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        // It may have ended already, if it needs no key.
        let _ = child
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{key}\n").as_bytes());
        child
    };
    let wrong = restore(&[], &paper.replace("NBK-", "NBK-Z"))
        .wait_with_output()
        .unwrap();
    assert!(
        !wrong.status.success() && all_of(&wrong).contains("a key has 56"),
        "{wrong:?}"
    );
    let states = restore(&["--list"], paper).wait_with_output().unwrap();
    let states = String::from_utf8(states.stdout).unwrap();
    // The second one. The third may have been finished before it was killed.
    let states: Vec<&str> = states
        .lines()
        .filter_map(|line| line.split(' ').next())
        .collect();
    assert!((2..=3).contains(&states.len()), "{states:?}");
    let state = states[states.len() - 2];

    // Killed right after it began, nobody takes that for an organization.
    let mut child = restore(&["--state", state], paper);
    while !second.join("unfinished").exists() {
        assert!(
            child.try_wait().unwrap().is_none(),
            "it was too fast to be killed"
        );
        std::thread::yield_now();
    }
    child.kill().unwrap();
    child.wait().unwrap();
    if second.join("unfinished").exists() {
        let refused = nbk()
            .args(["serve", "--listen", "127.0.0.1:0", "--folder"])
            .arg(&second)
            .output();
        let refused = refused.unwrap();
        assert!(
            all_of(&refused).contains("never completed"),
            "{}",
            all_of(&refused)
        );
    }
    std::fs::remove_dir_all(&second).unwrap();

    let out = restore(&["--state", state], paper)
        .wait_with_output()
        .unwrap();
    let said = all_of(&out);
    assert!(
        out.status.success() && said.contains("Everything is as it was"),
        "{said}"
    );
    assert!(!said.contains("Except") && !said.contains("Lost"), "{said}");

    // It starts, the key of Sam's app still works, and so do the codes on paper.
    let server = Server::start(&second);
    assert_eq!(server.invite, None, "Sam is in already");
    assert_eq!(server.everything(&key), expected);
    let again = common::with_code(&server.address, &came["codes"][0], "Another");
    assert!(again["key"].is_string());
    server.write(&key, "later.md", "It goes on.\n");
}

/// Runs a command with lines that somebody would type.
fn typing(command: &mut Command, lines: &str) -> Output {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let mut to = child.stdin.take().unwrap();
    let _ = to.write_all(lines.as_bytes());
    drop(to);
    child.wait_with_output().unwrap()
}

/// The house burns down, and there is a bucket somewhere else. It is slow, and it
/// fails now and then.
#[test]
fn an_organization_in_a_bucket_outlives_its_computer() {
    use nbk_mount::stand_in::{Bucket, NAME, PASSWORD, USER, s3};
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let bucket = Bucket::new(&[]);
    let there = runtime.block_on(s3(bucket.clone())).unwrap();
    let address = format!("s3+http://{}/{NAME}/backup", there.at);
    let home = tempfile::tempdir().unwrap();
    let first = home.path().join("first");
    let server = Server::start(&first);
    let came = common::let_in(&server.address, server.invite.as_deref().unwrap());
    let key = came["key"].as_str().unwrap().to_owned();
    let new = json!({"in": "/", "name": "Work", "kind": "calendar"});
    server.ok("/v1/create", &key, &new);

    // From the app. What is wrong is about the field it was typed in.
    let mut place = json!({
        "way": "s3", "server": format!("http://{}", there.at), "folder": format!("{NAME}/backup"),
        "user": USER, "password": "not this one",
    });
    let (status, said) = server.ask("/v1/add_backup", &key, &place);
    assert_eq!(
        (status, &said["field"]),
        (400, &json!("password")),
        "{said}"
    );
    assert!(!said.to_string().contains("not this one"));
    place["password"] = PASSWORD.into();
    let told = server.ok("/v1/add_backup", &key, &place);
    assert_eq!(told["places"][0]["path"], json!(address), "{told}");
    assert!(!told.to_string().contains(PASSWORD));
    server.ok("/v1/remove_backup", &key, &json!({ "path": address }));

    // In a terminal, where the password is asked for.
    let mut all = Vec::new();
    let mut run = |args: &[&str], lines: &str| {
        let mut command = nbk();
        let out = typing(command.args(args), lines);
        all.push(all_of(&out));
        assert!(out.status.success(), "{args:?}: {}", all_of(&out));
        all_of(&out)
    };
    let folder = first.to_str().unwrap();
    let with_user = address.replace("://", &format!("://{USER}@"));
    run(
        &["backup", "add", &with_user, "--folder", folder],
        &format!("{PASSWORD}\n"),
    );
    let said = run(&["backup", "list", "--folder", folder], "");
    let restore = format!("nbk restore '{address}' --user '{USER}'");
    assert!(said.contains(&restore), "{said}");
    let paper = run(&["key", "--folder", folder], "");
    drop(server);

    // Killed again and again while it sends.
    bucket.now().trips = 7;
    bucket.now().speed = 24 << 20;
    let mut states = 0;
    for round in 0..8_u64 {
        let server = Server::start_quickly(&first);
        let mut large = vec![round as u8; 2_000_000];
        for (n, byte) in large.iter_mut().enumerate() {
            *byte ^=
                (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).to_be_bytes()[round as usize % 4];
        }
        let text: String = large
            .iter()
            .map(|byte| char::from(b'a' + byte % 26))
            .collect();
        server.write(&key, &format!("large {round}.md"), &text);
        server.ok("/v1/backup_now", &key, &json!({}));
        // It looks every five seconds, and then it takes a moment.
        std::thread::sleep(Duration::from_millis(4600 + round * 150));
        drop(server);
        states = bucket.now().names("backup/states/").len();
    }
    let server = Server::start_quickly(&first);
    server.write(&key, "last.md", "The last thing before the fire.\n");
    let said = run(&["backup", "now", "--folder", folder], "");
    assert!(said.contains("done,"), "{said}");
    let expected = server.everything(&key);
    drop(server);
    assert!(bucket.now().names("backup/states/").len() > states);

    // Everything here is gone. Somebody has the paper, and a password.
    std::fs::remove_dir_all(&first).unwrap();
    let lines = format!("{}\n{PASSWORD}\n", paper.lines().next().unwrap());
    let empty = home.path().join("nothing here");
    let empty = empty.to_str().unwrap();
    let said = run(
        &["backup", "check", "--all", &with_user, "--folder", empty],
        &lines,
    );
    assert!(said.contains("states are whole"), "{said}");
    let second = home.path().join("second");
    let to = second.to_str().unwrap();
    let said = run(
        &["restore", &address, "--user", USER, "--folder", to],
        &lines,
    );
    assert!(said.contains("Everything is as it was at"), "{said}");
    let server = Server::start(&second);
    assert_eq!(server.everything(&key), expected);
    drop(server);

    // Nobody ever heard the password, and the key is not over there.
    let all = all.join("\n");
    assert!(!all.contains(PASSWORD));
    let inside = bucket.all().join("\n");
    assert!(!inside.contains("NBK-") && !inside.contains("Tidewater"));
}

#[test]
fn what_is_wrong_is_said_in_words() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("tidewater");
    let fails = |command: &mut Command| {
        let out = command.arg("--folder").arg(&folder).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{}", all_of(&out));
        String::from_utf8(out.stderr).unwrap()
    };
    assert!(fails(nbk().args(["backup", "list"])).contains("no organization"));
    drop(Server::start(&folder));
    assert!(fails(nbk().args(["backup", "now"])).contains("no place for backups"));
    let inside = folder.join("backups");
    let said = fails(nbk().args(["backup", "add"]).arg(&inside));
    assert!(said.contains("another disk") && !inside.exists(), "{said}");
    // The disk was pulled out.
    let place = home.path().join("disk");
    done(
        nbk()
            .args(["backup", "add"])
            .arg(&place)
            .arg("--folder")
            .arg(&folder),
    );
    std::fs::rename(&place, home.path().join("away")).unwrap();
    let said = fails(nbk().args(["backup", "now"]));
    assert!(
        said.contains("is that connected?") && !place.exists(),
        "{said}"
    );
    let said = done(nbk().args(["backup", "list", "--folder"]).arg(&folder));
    assert!(said.contains("does not work since"), "{said}");
}

/// Something is lost before anybody makes a backup. Whoever restores it hears that
/// first, and which file it is by its name.
#[test]
fn a_restored_organization_names_what_it_lacks() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("first");
    let server = Server::start(&folder);
    let invite = server.invite.as_deref().expect("a link");
    let came = common::let_in(&server.address, invite);
    let key = came["key"].as_str().unwrap();
    server.write(key, "kept.md", "This stays.\n");
    server.write(key, "gone.md", "Nobody will read this again.\n");
    let gone = server.ok("/v1/get", key, &json!({"ref": "/gone.md"}));
    let hash = gone["hash"].as_str().unwrap().to_owned();
    drop(server);
    // Nothing on disk says which file it is. Only the store knows.
    let file = nbk_store::Store::open(&folder).unwrap().file_of(&hash);
    std::fs::remove_file(file.unwrap()).unwrap();

    let (place, again) = (home.path().join("disk"), home.path().join("again"));
    let here = |command: &mut Command| done(command.arg("--folder").arg(&folder));
    let said = here(nbk().args(["backup", "add"]).arg(&place));
    assert!(said.contains("this backup does not have it"), "{said}");
    // The backup itself is good, and still says so.
    let said = here(nbk().args(["backup", "check", "--all"]));
    assert!(
        said.contains("1 of 1 states are whole") && said.contains("this backup does not have it"),
        "{said}"
    );
    let mut restore = nbk();
    restore.arg("restore").arg(&place).arg("--key-file");
    let said = done(restore.arg(folder.join("key")).arg("--folder").arg(&again));
    assert!(said.contains("Not everything is as it was"), "{said}");
    assert!(said.contains("this backup does not have it"), "{said}");
    assert!(said.contains("Lost: Tidewater/gone.md"), "{said}");
    assert!(!said.contains("kept.md"), "{said}");
    // The same as for one that is new: nobody else on this computer looks into it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&again).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "anybody can look into it: {mode:o}");
    }
}

/// Makes the files of an organization look as they were before they were encrypted.
/// Nobody may have it open.
fn as_it_was_before(folder: &Path) {
    let store = nbk_store::Store::open(folder).unwrap();
    let moment = store.moment().unwrap();
    for blob in moment.blobs().unwrap() {
        let name: String = blob.iter().map(|byte| format!("{byte:02x}")).collect();
        let mut from = moment.read_blob(blob).unwrap();
        let sealed = store.file_of(&name).unwrap();
        let open = folder.join("blobs").join(&name[..2]);
        std::fs::create_dir_all(&open).unwrap();
        let mut to = std::fs::File::create(open.join(&name[2..])).unwrap();
        std::io::copy(&mut from, &mut to).unwrap();
        std::fs::remove_file(sealed).unwrap();
    }
    drop(moment);
    drop(store);
    let conn = rusqlite::Connection::open(folder.join("org.db")).unwrap();
    let sql = "UPDATE about SET sealed = 0, key_mark = NULL";
    assert_eq!(conn.execute(sql, []).unwrap(), 1);
}

/// Every file of the store as it is on disk.
fn on_disk(folder: &Path) -> Vec<Vec<u8>> {
    let folders = std::fs::read_dir(folder.join("blobs")).unwrap();
    let files = folders.flat_map(|one| std::fs::read_dir(one.unwrap().path()).unwrap());
    files
        .map(|one| std::fs::read(one.unwrap().path()).unwrap())
        .collect()
}

/// The server encrypts what is there from before, people go on working, and it is
/// killed again and again in the middle of that. Nothing that was confirmed is lost.
#[test]
fn an_older_organization_is_encrypted_while_people_work_and_the_server_dies() {
    const WORDS: &str = "The tide is in at noon.";
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("first");
    let server = Server::start(&folder);
    let invite = server.invite.as_deref().expect("a link");
    let came = common::let_in(&server.address, invite);
    let key = came["key"].as_str().unwrap().to_owned();
    let new = json!({"in": "/", "name": "Work", "kind": "calendar"});
    server.ok("/v1/create", &key, &new);
    let text = |n: usize| format!("{WORDS}\nNumber {n}\n").repeat(n + 1);
    for n in 0..80 {
        server.write(&key, &format!("before {n}.md"), &text(n));
    }
    let mut expected = server.everything(&key);
    drop(server);
    as_it_was_before(&folder);
    let there = |folder: &Path| nbk_store::not_sealed(folder).unwrap();
    assert!(there(&folder) >= 80);
    let open = on_disk(&folder);
    assert!(open.iter().any(|file| file.starts_with(WORDS.as_bytes())));

    let mut left = Vec::new();
    for round in 0..40 {
        let server = Server::start_quickly(&folder);
        let name = format!("during {round}.md");
        server.write(&key, &name, &text(round));
        // What was there before is read while it is being encrypted.
        let read = ureq::get(format!("{}/v1/read", server.address))
            .query("ref", format!("/before {}.md", (round * 7) % 80))
            .header("authorization", format!("Bearer {key}"))
            .call();
        let read = read.unwrap().body_mut().read_to_string().unwrap();
        assert_eq!(read, text((round * 7) % 80));
        // Later each time, so it dies somewhere else.
        std::thread::sleep(Duration::from_millis(round as u64 * 13));
        drop(server);
        expected.push(format!("{name} \"note\" 1"));
        expected.push(format!("  {}", text(round)));
        left.push(there(&folder));
        if there(&folder) == 0 && round > 5 {
            break;
        }
    }
    assert_eq!(left.last(), Some(&0), "{left:?}");
    assert!(left.iter().any(|left| (1..80).contains(left)), "{left:?}");

    let server = Server::start(&folder);
    expected.sort();
    assert_eq!(server.everything(&key), expected);
    let told = server.ok("/v1/get_backups", &key, &json!({}));
    let mut waited = 0;
    while told["encrypting"] != json!(false) && waited < 50 {
        std::thread::sleep(Duration::from_millis(100));
        waited += 1;
    }
    let told = server.ok("/v1/get_backups", &key, &json!({}));
    let is = (&told["encrypting"], &told["key_apart"], &told["key_saved"]);
    assert_eq!(is, (&json!(false), &json!(false), &json!(false)), "{told}");
    assert_eq!(told["key_at"], json!(folder.join("key")));
    drop(server);
    let sealed = on_disk(&folder);
    assert!(sealed.len() >= 80);
    for file in &sealed {
        assert!(file.starts_with(b"nbkblob1"));
        assert!(
            !file
                .windows(WORDS.len())
                .any(|some| some == WORDS.as_bytes())
        );
    }
}
