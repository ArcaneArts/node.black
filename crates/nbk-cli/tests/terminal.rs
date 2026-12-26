//! `nbk` as somebody uses it in a terminal, against a server that is `nbk` too.

mod common;

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

struct Server {
    child: Child,
    address: String,
    /// The key of Sam, who runs everything.
    sam: String,
    /// The codes that Sam keeps.
    codes: Value,
    folder: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What a command said, and whether it worked.
#[derive(Debug)]
struct Said {
    fine: bool,
    out: String,
    err: String,
}

impl Server {
    fn start() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
        command.args(["serve", "--listen", "127.0.0.1:0", "--person", "Sam"]);
        command.arg("--folder").arg(folder.path().join("server"));
        command.env("NBK_ALLOW_ROOT", "1");
        command.stdin(Stdio::null()).stdout(Stdio::piped());
        let mut child = command.spawn().expect("nbk starts");
        let out = child.stdout.take().expect("piped");
        let mut lines = BufReader::new(out).lines().map_while(Result::ok);
        let link = lines.find(|line| line.contains("/invite/"));
        let link = link.expect("a link for Sam").trim().to_owned();
        let (address, code) = link.split_once("/invite/").expect("just looked");
        std::thread::spawn(move || lines.for_each(drop));
        let got = common::let_in(address, code);
        Self {
            child,
            address: address.to_owned(),
            sam: got["key"].as_str().expect("a key").to_owned(),
            codes: got["codes"].clone(),
            folder,
        }
    }

    fn logins(&self) -> PathBuf {
        self.folder.path().join("own/logins.json")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
        command.args(args).current_dir(self.folder.path());
        command.env("NBK_LOGINS", self.logins()).env("TZ", "UTC");
        command.env_remove("NBK_SERVER").env_remove("NBK_KEY");
        command.stdin(Stdio::null());
        command
    }

    fn say(&self, args: &[&str]) -> Said {
        let out = self.command(args).output().expect("nbk runs");
        Said {
            fine: out.status.success(),
            out: String::from_utf8(out.stdout).expect("text"),
            err: String::from_utf8(out.stderr).expect("text"),
        }
    }

    #[track_caller]
    fn ok(&self, args: &[&str]) -> String {
        let said = self.say(args);
        assert!(said.fine, "{args:?}: {said:?}");
        said.out
    }

    #[track_caller]
    fn no(&self, args: &[&str]) -> String {
        let said = self.say(args);
        assert!(
            !said.fine && said.err.starts_with("nbk: "),
            "{args:?}: {said:?}"
        );
        said.err
    }

    /// Signs in with Sam's key, the way a script does.
    fn sign_in(&self) {
        let mut command = self.command(&["login", "--key", &self.address]);
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = command.spawn().expect("nbk runs");
        let mut to = child.stdin.take().expect("piped");
        writeln!(to, "{}", self.sam).expect("it listens");
        drop(to);
        let out = child.wait_with_output().expect("it ends");
        let said = String::from_utf8(out.stdout).expect("text");
        assert!(said.contains("as Sam"), "{said}");
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.folder.path().join(name), text).expect("a file");
    }
}

#[test]
fn files_go_there_and_come_back() {
    let server = Server::start();
    assert!(server.no(&["ls"]).contains("nbk login"));
    server.sign_in();
    server.write("plan.md", "# Plan\n");
    assert_eq!(server.ok(&["mkdir", "/projects"]), "Made /projects\n");
    // Into a folder, with its own name, and a second time over the first.
    server.ok(&["put", "plan.md", "/projects"]);
    server.write("plan.md", "# Better\n");
    server.ok(&["put", "plan.md", "/projects/plan.md"]);
    assert_eq!(server.ok(&["cat", "/projects/plan.md"]), "# Better\n");
    let past = server.ok(&["op", "history", "ref=/projects/plan.md"]);
    let past: Value = serde_json::from_str(&past).expect("JSON");
    assert_eq!(past["items"].as_array().map(Vec::len), Some(2), "{past}");

    let list = server.ok(&["ls", "/projects"]);
    assert!(
        list.starts_with("plan.md  ") && list.contains("  9 B  ") && list.contains("Sam"),
        "{list}"
    );
    let list: Value = serde_json::from_str(&server.ok(&["ls", "/projects", "--json"])).unwrap();
    assert_eq!(list[0]["name"], "plan.md");

    server.ok(&["mv", "/projects/plan.md", "/projects/launch.md"]);
    server.ok(&["get", "/projects/launch.md", "back.md"]);
    let back = std::fs::read_to_string(server.folder.path().join("back.md"));
    assert_eq!(back.expect("a file"), "# Better\n");
    let again = server.no(&["get", "/projects/launch.md", "back.md"]);
    assert!(again.contains("--force"), "{again}");
    server.ok(&["get", "/projects/launch.md", "back.md", "--force"]);

    server.ok(&["op", "add_avatar", "--name", "Dana"]);
    let who = server.ok(&[
        "share",
        "/projects",
        "dana",
        "--as",
        "write",
        "--until",
        "friday",
    ]);
    assert!(
        who.contains("Dana  write") && who.contains("Sam   admin"),
        "{who}"
    );
    assert_eq!(server.ok(&["share", "/projects"]), who);
    let who = server.ok(&["unshare", "/projects", "dana"]);
    assert!(!who.contains("Dana"), "{who}");
    assert!(
        server
            .no(&["share", "/projects", "dana", "--until", "soon"])
            .contains("no day")
    );

    let gone = server.ok(&["rm", "/projects/launch.md"]);
    assert!(gone.contains("restore"), "{gone}");
    let no = server.no(&["cat", "/projects/launch.md"]);
    assert!(no.contains("not found"), "{no}");
}

#[test]
fn a_link_lets_anybody_look() {
    let server = Server::start();
    server.sign_in();
    server.ok(&["mkdir", "/press"]);
    let link = server.ok(&[
        "link",
        "/press",
        "--name",
        "Papers",
        "--until",
        "2099-01-08",
    ]);
    let link = link.trim();
    assert!(
        link.starts_with(&format!("{}/open/link_", server.address)),
        "{link}"
    );
    let look = |link: &str| {
        let agent = ureq::Agent::config_builder().http_status_as_error(false);
        let ask = agent
            .build()
            .new_agent()
            .get(format!("{link}/v1/get?ref=/"));
        ask.call().expect("an answer").status().as_u16()
    };
    assert_eq!(look(link), 200);

    let who = server.ok(&["share", "/press"]);
    assert!(who.contains("Papers  a link by Sam"), "{who}");
    assert!(who.contains("until 2099"), "{who}");
    let line = who
        .lines()
        .find(|line| line.starts_with("Papers"))
        .expect("a line");
    let id = line.rsplit(' ').next().expect("an ID");
    server.ok(&["link", "/press", "--end", id]);
    assert_eq!(look(link), 404);
}

#[test]
fn whoever_cannot_open_the_top_begins_with_what_they_have() {
    let server = Server::start();
    server.sign_in();
    server.ok(&["mkdir", "/press"]);
    server.ok(&["mkdir", "/legal"]);
    let new = [
        "op",
        "connect",
        "name=x",
        "kind=key",
        "level=read",
        "only=/press",
    ];
    let made: Value = serde_json::from_str(&server.ok(&new)).expect("JSON");
    let run = |words: &[&str]| {
        let mut command = server.command(words);
        command.env("NBK_SERVER", &server.address);
        command.env("NBK_KEY", made["key"].as_str().expect("a key"));
        let out = command.output().expect("nbk runs");
        let (said, beside) = (String::from_utf8(out.stdout), String::from_utf8(out.stderr));
        (said.expect("text"), beside.expect("text"))
    };
    let (said, beside) = run(&["ls"]);
    assert!(
        said.starts_with("press/") && !said.contains("legal"),
        "{said}"
    );
    assert!(beside.contains("cannot open the top"), "{beside}");

    // What it finds can be typed in the next command, by whoever found it.
    let new = ["op", "create", "in=/press", "name=kit.md", "text=Pennants"];
    server.ok(&new);
    // Something new is found a moment later (A93).
    let mut mine = String::new();
    for _ in 0..200 {
        mine = server.ok(&["find", "Pennants"]);
        if mine.contains("kit.md") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(mine.starts_with("/press/kit.md"), "{mine}");
    let (theirs, _) = run(&["find", "Pennants"]);
    let at = theirs.split_whitespace().next().expect("something");
    assert!(
        at.starts_with("node:") && theirs.contains("  press/kit.md"),
        "{theirs}"
    );
    assert_eq!(run(&["cat", at]).0.trim(), "Pennants");
}

#[test]
fn what_a_node_can_do_comes_from_the_node() {
    let server = Server::start();
    server.sign_in();
    server.ok(&["op", "create", "in=/", "name=Team", "kind=calendar"]);
    let about = server.ok(&["do", "/Team"]);
    assert!(
        about.contains("add  Add event") && about.contains("title="),
        "{about}"
    );
    let missing = server.no(&["do", "/Team", "add", "title=Launch"]);
    assert!(missing.contains("needs start"), "{missing}");
    let wrong = server.no(&["do", "/Team", "add", "colour=red"]);
    assert!(
        wrong.contains("takes no colour") && wrong.contains("title="),
        "{wrong}"
    );
    assert!(
        server
            .no(&["do", "/Team", "fly"])
            .contains("there is no fly here")
    );
    server.ok(&[
        "do",
        "/Team",
        "add",
        "title=Launch",
        "start=2027-01-08 09:00",
    ]);
    // The way it is in the design, too.
    let start = "2027-01-09T10:00:00Z";
    server.ok(&["do", "/Team", "add", "--title", "Party", "--start", start]);
    let query = r#"query={"kind":"event","only":[],"sort":[],"after":null,"limit":10}"#;
    let events = server.ok(&["op", "query", "ref=/Team", query]);
    assert!(
        events.contains("Launch") && events.contains("Party"),
        "{events}"
    );

    // Every operation says what it takes.
    let all = server.ok(&["op"]);
    assert!(nbk_core::OPERATIONS.iter().all(|op| all.contains(op.id)));
    let one = server.ok(&["op", "share"]);
    assert!(one.contains("user=") && one.contains("needed"), "{one}");
    assert!(server.no(&["op", "fly"]).contains("no operation fly"));
    for shell in ["bash", "zsh", "fish"] {
        assert!(server.ok(&["completion", shell]).contains("nbk"), "{shell}");
    }
}

#[test]
fn a_key_is_for_its_owner_alone() {
    let server = Server::start();
    server.sign_in();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |at: &Path| std::fs::metadata(at).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&server.logins()), 0o600);
        assert_eq!(mode(server.logins().parent().unwrap()), 0o700);
    }
    let out = server.ok(&["logout"]);
    assert!(out.contains("signed out"), "{out}");
    let kept = std::fs::read_to_string(server.logins()).expect("a file");
    assert!(!kept.contains(&server.sam), "{kept}");
    // And the server does not take it any more either.
    let mut command = server.command(&["ls"]);
    command
        .env("NBK_SERVER", &server.address)
        .env("NBK_KEY", &server.sam);
    let said = command.output().expect("nbk runs");
    let said = String::from_utf8(said.stderr).expect("text");
    assert!(said.contains("cut off"), "{said}");
}

/// Everything but the browser itself, which is played here.
#[test]
fn somebody_signs_in_through_the_browser() {
    let server = Server::start();
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .new_agent();
    let mut command = server.command(&["login", "--no-browser", &server.address]);
    let mut child = command.stdout(Stdio::piped()).spawn().expect("nbk runs");
    let mut said = BufReader::new(child.stdout.take().expect("piped"));
    let mut link = String::new();
    while !link.starts_with("http") {
        link.clear();
        said.read_line(&mut link).expect("a link");
    }

    // Sam is signed in there, and says yes.
    let bearer = format!("Bearer {}", server.sam);
    let got = agent.get(link.trim()).call().expect("an answer");
    let to = got.headers()["location"].to_str().expect("text").to_owned();
    let id = to
        .strip_prefix("/connect?request=")
        .expect("the page that asks");
    let post = |path: &str, body: Value| -> Value {
        let ask = agent.post(format!("{}{path}", server.address));
        let ask = ask.header("authorization", &bearer);
        let mut got = ask.send_json(body).expect("an answer");
        got.body_mut().read_json().expect("JSON")
    };
    let asked = post("/auth/connect_request", json!({"id": id}));
    assert_eq!(
        (&asked["kind"], &asked["goes_to"]),
        (&json!("device"), &Value::Null)
    );
    let go = post("/auth/connect_answer", json!({"id": id, "yes": true}));
    let go = go["go"].as_str().expect("an address").to_owned();
    assert!(go.starts_with("http://127.0.0.1:"), "{go}");
    // Something else on this computer knocks first, and is not heard.
    let wrong = go.split("code=").next().expect("a start").to_owned() + "code=x&state=y";
    let _ = agent.get(wrong).call();
    let mut page = agent.get(go).call().expect("an answer");
    let page = page.body_mut().read_to_string().expect("a page");
    assert!(page.contains("You are signed in"), "{page}");

    let mut rest = String::new();
    said.read_to_string(&mut rest).expect("text");
    assert!(child.wait().expect("it ends").success(), "{rest}");
    assert!(rest.contains("as Sam"), "{rest}");
    let me: Value = serde_json::from_str(&server.ok(&["op", "me"])).expect("JSON");
    assert_eq!(me["through"]["kind"], "device");
}

/// A computer without a browser. Sam scans the picture in the terminal with a phone
/// and says yes there. Later the terminal has to know whether it is still Sam.
#[test]
fn a_phone_signs_the_terminal_in_and_shows_who_it_is() {
    let server = Server::start();
    let config = ureq::Agent::config_builder().http_status_as_error(false);
    let agent = config.build().new_agent();
    // Sam's phone, signed in a moment ago.
    let phone = common::with_code(&server.address, &server.codes[0], "Sam's phone");
    let phone = format!("Bearer {}", phone["key"].as_str().expect("a key"));
    let post = |path: &str, key: &str, body: Value| -> Value {
        let ask = agent.post(format!("{}{path}", server.address));
        let mut got = ask.header("authorization", key).send_json(body);
        let got = got.as_mut().expect("an answer");
        got.body_mut().read_json().expect("JSON")
    };
    // Starts a command, says yes to what it asks for, and gives what it said.
    let says_yes = |args: &[&str], name: &str, proof: bool| -> String {
        let mut child = server.command(args).stdout(Stdio::piped()).spawn();
        let child = child.as_mut().expect("nbk runs");
        let mut said = BufReader::new(child.stdout.take().expect("piped"));
        let mut link = String::new();
        while !link.contains("/let-in?code=") {
            link.clear();
            assert!(said.read_line(&mut link).expect("a link") > 0, "it ended");
        }
        let (_, code) = link.trim().split_once("code=").expect("just looked");
        let asked = post("/auth/asked", &phone, json!({ "code": code }));
        assert!(asked["name"].as_str().unwrap().starts_with(name), "{asked}");
        assert_eq!(asked["proof"], proof, "{asked}");
        post("/auth/say", &phone, json!({ "code": code, "yes": true }));
        let mut rest = String::new();
        said.read_to_string(&mut rest).expect("text");
        assert!(child.wait().expect("it ends").success(), "{rest}");
        rest
    };
    let rest = says_yes(&["login", "--phone", &server.address], "nbk on ", false);
    assert!(rest.contains("as Sam"), "{rest}");
    let me: Value = serde_json::from_str(&server.ok(&["op", "me"])).expect("JSON");
    assert_eq!(me["through"]["kind"], "device");

    let rest = says_yes(&["prove", "--no-browser"], "nbk on ", true);
    assert!(rest.contains("You showed that it is you"), "{rest}");
    let wrong = server.no(&["prove", "--code", "000000"]);
    assert!(wrong.contains("wrong"), "{wrong}");
}
