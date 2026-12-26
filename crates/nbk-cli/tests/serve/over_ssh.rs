//! Attacks over SSH by somebody who has a key and wants more than it gives, with
//! the real `ssh` against the real program.

use crate::Server;
use crate::common::let_in;
use crate::git::{Computer, add, fine, main_of, make, refused, said, serving};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::process::{Child, Command, Output, Stdio};

const PUSH: &str = "git-receive-pack '/code'";
/// The SHA-1 at the end of a pack with nothing in it.
const EMPTY: [u8; 20] = [
    0x02, 0x9d, 0x08, 0x82, 0x3b, 0xd8, 0xa8, 0xea, 0xb5, 0x10, 0xad, 0x6a, 0xc7, 0x5c, 0x82, 0x3c,
    0xfd, 0x3e, 0xd3, 0x1e,
];

/// Somebody else in the organization, with a key for programs.
fn person(server: &Server, sam: &str, name: &str) -> (String, String) {
    let user = server.ok("/v1/add_avatar", sam, json!({ "name": name }));
    let id = user["id"].as_str().unwrap().to_owned();
    let invited = server.ok("/v1/invite", sam, json!({ "user": id }));
    let got = let_in(&server.address, invited["code"].as_str().unwrap());
    (id, got["key"].as_str().unwrap().to_owned())
}

fn share(server: &Server, sam: &str, at: &str, who: &str, level: &str) {
    let ask = json!({ "ref": at, "user": who, "level": level });
    server.ok("/v1/share", sam, ask);
}

/// A push that has begun: the server said what it has, and waits for the rest.
struct Push {
    ssh: Child,
    /// The commit that `main` is at.
    main: String,
}

/// One part of what Git says, with its length in front.
fn line(text: &str) -> Vec<u8> {
    format!("{:04x}{text}", text.len() + 4).into_bytes()
}

impl Push {
    fn begin(from: &Computer, key: &str) -> Self {
        let mut ssh = Command::new("ssh");
        ssh.args(from.options(key)).arg("-T").arg(&from.server);
        ssh.arg(PUSH).stdin(Stdio::piped());
        ssh.stdout(Stdio::piped()).stderr(Stdio::piped());
        let ssh = ssh.spawn().unwrap();
        let main = String::new();
        let mut push = Self { ssh, main };
        let out = push.ssh.stdout.as_mut().unwrap();
        loop {
            let mut length = [0; 4];
            out.read_exact(&mut length).unwrap();
            let length = std::str::from_utf8(&length).unwrap();
            let length = usize::from_str_radix(length, 16).unwrap();
            if length == 0 {
                return push;
            }
            let mut text = vec![0; length - 4];
            out.read_exact(&mut text).unwrap();
            let text = String::from_utf8_lossy(&text);
            if text.contains("refs/heads/main") {
                push.main = text[..40].to_owned();
            }
        }
    }

    /// Sends the rest: a new branch at a commit that is there already, and a pack
    /// with nothing in it.
    fn finish(mut self, branch: &str) -> String {
        let pack = [&b"PACK\0\0\0\x02\0\0\0\0"[..], &EMPTY].concat();
        let none = "0".repeat(40);
        let new = format!("{none} {} refs/heads/{branch}\0report-status", self.main);
        let all = [&line(&new)[..], b"0000", &pack].concat();
        let mut to = self.ssh.stdin.take().unwrap();
        // It may have hung up by now, and that is an answer as well.
        let _ = to.write_all(&all);
        drop(to);
        said(&self.ssh.wait_with_output().unwrap())
    }
}

fn branches(server: &Server, key: &str) -> usize {
    let query = json!({ "ref": "/code", "query": { "kind": "tip", "limit": 9 } });
    let tips = server.ok("/v1/query", key, query);
    tips["items"].as_array().unwrap().len()
}

/// Whoever pushes decides how long it takes. What counts is what they may do at the
/// end of it.
#[test]
fn a_push_that_is_going_on_ends_with_the_right_to_it() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let mine = Computer::new(&mut server);
    let sam = server.let_sam_in();
    make(&server, &sam, "code");
    let (dana, danas) = person(&server, &sam, "Dana");
    share(&server, &sam, "/code", &dana, "write");
    let added = add(
        &server,
        &danas,
        &mine.key("key", &["-t", "ed25519"]),
        json!({}),
    );

    // As it should be, or the rest would show nothing.
    let done = Push::begin(&mine, "key").finish("before");
    assert!(done.contains("ok refs/heads/before"), "{done}");
    assert_eq!(branches(&server, &sam), 2);

    let connection = |on: bool| json!({ "id": added["id"], "on": on });
    let turn = |on: bool| json!({ "user": dana, "on": on });
    let level = |level: &str| json!({ "ref": "/code", "user": dana, "level": level });
    let reads = |level: &str| json!({ "id": added["id"], "level": level });
    let take = json!({ "ref": "/code", "user": dana });
    for (what, who, op, before, after) in [
        (
            "the key",
            &danas,
            "set_connection",
            connection(false),
            connection(true),
        ),
        (
            "its level",
            &danas,
            "set_connection",
            reads("read"),
            reads("write"),
        ),
        ("the avatar", &sam, "turn_avatar", turn(false), turn(true)),
        ("Write", &sam, "share", level("read"), level("write")),
        ("all of it", &sam, "unshare", take, level("write")),
    ] {
        let push = Push::begin(&mine, "key");
        server.ok(&format!("/v1/{op}"), who, before);
        let said = push.finish("late");
        assert_eq!(branches(&server, &sam), 2, "without {what}: {said}");
        assert!(
            !said.contains("ok refs/heads/late"),
            "without {what}: {said}"
        );
        let back = if op == "unshare" { "share" } else { op };
        server.ok(&format!("/v1/{back}"), who, after);
    }
    let done = Push::begin(&mine, "key").finish("after");
    assert!(done.contains("ok refs/heads/after"), "{done}");

    // Dana signs in to another avatar, and somebody else comes to this one. What Dana
    // connected is not theirs, also not a push that began before.
    let push = Push::begin(&mine, "key");
    server.ok("/v1/add_avatar", &danas, json!({ "name": "Next" }));
    let to = json!({ "way": "person", "to": "next" });
    server.ok("/v1/take_way_in", &danas, to);
    let invited = server.ok("/v1/invite", &sam, json!({ "user": dana }));
    let_in(&server.address, invited["code"].as_str().unwrap());
    let said = push.finish("late");
    assert_eq!(branches(&server, &sam), 3, "{said}");
    assert!(!said.contains("ok refs/heads/late"), "{said}");
    refused(
        mine.clone("key", "/code", "stolen"),
        "Permission denied (publickey)",
    );
}

/// The public half is on the web. It says who somebody is, and opens nothing.
#[test]
fn the_public_half_of_somebody_else_opens_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let mine = Computer::new(&mut server);
    let sam = server.let_sam_in();
    make(&server, &sam, "code");
    let public = mine.key("sams", &["-t", "ed25519"]);
    add(&server, &sam, &public, json!({}));
    mine.key("eves", &["-t", "ed25519"]);
    // It is offered as if it were Eve's, and signed with what Eve has.
    std::fs::write(mine.at("eves.pub"), &public).unwrap();
    let why = "Permission denied (publickey)";
    refused(mine.clone("eves", "/code", "stolen"), why);
    fine(mine.clone("sams", "/code", "mine"));
}

#[test]
fn a_command_is_a_protocol_and_a_path_and_nothing_else() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let mine = Computer::new(&mut server);
    let sam = server.let_sam_in();
    for name in ["code", "closed"] {
        make(&server, &sam, name);
    }
    server.ok(
        "/v1/create",
        &sam,
        json!({ "in": "/", "name": "plain", "kind": "folder" }),
    );
    let limits = json!({ "only": ["/code", "/plain"] });
    add(&server, &sam, &mine.key("key", &["-t", "ed25519"]), limits);
    let open = open_connection(&mine);
    let run = |command: &str| {
        let open: Vec<&str> = open.iter().map(String::as_str).collect();
        mine.ssh_with("key", &open, &[command])
    };

    // The first time, `ssh` also says that it did not know the server.
    fine(run("git-upload-pack '/code'"));
    // One answer for what is closed, not there, no repository, or no path at all,
    // for reading and for writing.
    let not = [
        "/closed",
        "/nothing",
        "/plain",
        "/",
        "",
        "/code/main",
        "/code/../closed",
    ];
    let odd = [
        "/closed/main",
        "/./closed",
        "/node:",
        "/node:nothing",
        "/avatars/sam",
        "/code/HEAD",
    ];
    for service in ["git-upload-pack", "git-receive-pack"] {
        for path in not.iter().chain(&odd) {
            let got = run(&format!("{service} '{path}'"));
            let why =
                format!("node.black: there is no repository at {path}, or you cannot open it");
            let said = said(&got);
            assert_eq!(
                (said.trim(), got.status.success()),
                (&*why, false),
                "{service}"
            );
        }
    }
    // Nor does one that is closed say so by its ID.
    let closed = server.ok("/v1/get", &sam, json!({ "ref": "/closed" }));
    let id = closed["ref"].as_str().unwrap();
    refused(
        run(&format!("git-upload-pack '/{id}'")),
        "there is no repository at",
    );

    let marker = folder.path().join("it-ran");
    let touch = format!("touch {}", marker.display());
    for command in [
        &*format!("git-upload-pack '/code'; {touch}"),
        &format!("git-upload-pack '/code' && {touch}"),
        &format!("git-upload-pack \"$({touch})\""),
        &format!("git-upload-pack `{touch}`"),
        &format!("git-upload-pack '/code'\n{touch}"),
        &format!("git-upload-pack --upload-pack='{touch}' '/code'"),
        &format!("git -c core.sshCommand='{touch}' upload-pack '/code'"),
        &format!("git-receive-pack --exec='{touch}' '/code'"),
        "git-upload-pack --strict '/code'",
        "git-upload-pack --timeout=0 '/code'",
        "git-upload-archive '/code'",
        "git-shell -c 'git-upload-pack /code'",
        "git-lfs-authenticate '/code' download",
        "GIT_DIR=/ git-upload-pack '/code'",
        "../git-upload-pack '/code'",
        "/usr/bin/git-upload-pack '/code'",
        "info/refs '/code'",
        "unfinished '/code'",
        "scp -f /etc/passwd",
        "rsync --server --sender . /",
        "nc 127.0.0.1 22",
        "nbk serve",
    ] {
        let got = run(command);
        let said = said(&got);
        assert!(!got.status.success(), "{command}: {said}");
        let ours = said.starts_with("node.black: ") && said.lines().count() <= 2;
        assert!(ours, "{command}: {said}");
    }
    assert!(!marker.exists());
    assert!(run("git-upload-pack '/code'").stdout.starts_with(b"0"));
}

/// Options for `ssh` that share one connection, because this Mac has better things
/// to do than to shake hands fifty times.
fn open_connection(mine: &Computer) -> Vec<String> {
    let socket = mine.at("one").display().to_string();
    let all = [
        "-T",
        "-o",
        "ControlMaster=auto",
        "-o",
        "ControlPersist=60",
        "-S",
        &socket,
    ];
    all.map(str::to_owned).to_vec()
}

/// No way through to anything else: not from here, not back, and no settings.
#[test]
fn nothing_is_forwarded_and_nothing_is_set() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let mine = Computer::new(&mut server);
    let sam = server.let_sam_in();
    make(&server, &sam, "code");
    add(
        &server,
        &sam,
        &mine.key("key", &["-t", "ed25519"]),
        json!({}),
    );
    let web = server
        .address
        .strip_prefix("http://")
        .unwrap()
        .replace("localhost", "127.0.0.1");
    refused(
        mine.ssh_with("key", &["-W", &web], &[]),
        "administratively prohibited",
    );
    let socket = mine.at("not-there").display().to_string();
    refused(
        mine.ssh_with("key", &["-W", &socket], &[]),
        "administratively prohibited",
    );
    let fails = ["-o", "ExitOnForwardFailure=yes", "-N", "-R"];
    let back = [&fails[..], &["0:127.0.0.1:22"]].concat();
    refused(
        mine.ssh_with("key", &back, &[]),
        "remote port forwarding failed",
    );
    let terminal = mine.ssh_with("key", &["-tt"], &["git-upload-pack '/code'"]);
    refused(terminal, "PTY allocation request failed");
    // An agent and settings are refused, and the command goes on
    // without them. The one that Git needs is there.
    for asks in [
        &["-T", "-A", "-X"][..],
        &["-T", "-o", "SetEnv=LD_PRELOAD=/x GIT_DIR=/ PATH=/x"],
    ] {
        let got = mine.ssh_with("key", asks, &["git-upload-pack '/code'"]);
        assert!(got.stdout.starts_with(b"0"), "{asks:?}: {}", said(&got));
    }
    let newer = ["-T", "-o", "SetEnv=GIT_PROTOCOL=version=2"];
    let got = mine.ssh_with("key", &newer, &["git-upload-pack '/code'"]);
    assert!(said(&got).contains("version 2"), "{}", said(&got));
}

/// Signatures and keys that are broken by now.
#[test]
fn nothing_old_gets_in() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let mine = Computer::new(&mut server);
    let sam = server.let_sam_in();
    make(&server, &sam, "code");
    add(
        &server,
        &sam,
        &mine.key("key", &["-t", "rsa", "-b", "2048"]),
        json!({}),
    );
    let old =
        |option: &str| mine.ssh_with("key", &["-T", "-o", option], &["git-upload-pack '/code'"]);
    for option in [
        "PubkeyAcceptedAlgorithms=ssh-rsa",
        "KexAlgorithms=diffie-hellman-group14-sha1",
        "KexAlgorithms=diffie-hellman-group18-sha512",
        "Ciphers=aes128-cbc",
        "HostKeyAlgorithms=ssh-rsa",
    ] {
        let got = old(option);
        assert!(!got.status.success(), "{option}: {}", said(&got));
    }
    // A MAC on its own only counts next to a cipher that needs one.
    let got = mine.ssh_with(
        "key",
        &["-T", "-c", "aes256-ctr", "-m", "hmac-sha1"],
        &["x"],
    );
    refused(got, "no matching MAC found");
    assert!(old("RekeyLimit=1G").stdout.starts_with(b"0"));
}

/// What `git` gets over HTTP and over SSH, with the same rights each time.
#[test]
fn both_ways_in_have_the_same_rules() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let mine = Computer::new(&mut server);
    let sam = server.let_sam_in();
    for name in ["code", "other"] {
        make(&server, &sam, name);
    }
    let (dana, danas) = person(&server, &sam, "Dana");
    let public = mine.key("key", &["-t", "ed25519"]);
    let first = main_of(&server, &sam);
    // What Dana has, the most the key may do, and which folders it may use.
    let mut n = 0;
    for has in ["", "read", "write", "admin"] {
        if !has.is_empty() {
            share(&server, &sam, "/code", &dana, has);
        }
        for (level, only) in [
            ("read", Value::Null),
            ("write", Value::Null),
            ("admin", Value::Null),
            ("write", json!(["/code"])),
            ("write", json!(["/avatars/dana"])),
        ] {
            // Nobody names a folder that they cannot open.
            if has.is_empty() && only == json!(["/code"]) {
                continue;
            }
            let limits = json!({ "level": level, "only": only });
            let over_ssh = add(&server, &danas, &public, limits);
            let ask = json!({ "name": "x", "kind": "key", "level": level, "only": only });
            let over_http = server.ok("/v1/connect", &danas, ask);
            let host = server.address.strip_prefix("http://").unwrap();
            let key = over_http["key"].as_str().unwrap();
            let http = format!("http://dana:{key}@{host}/git/code.git");
            let ssh = format!("{}/code.git", mine.server);
            let both = [http, ssh].map(|at| {
                n += 1;
                let here = &format!("copy-{n}");
                let got: Output = mine.git("key", folder.path(), &["clone", "-q", &at, here]);
                if !got.status.success() {
                    return (false, false);
                }
                let push = format!("{first}:refs/heads/new-{n}");
                let at = folder.path().join(here);
                let pushed = mine.git("key", &at, &["push", "-q", "origin", &push]);
                (true, pushed.status.success())
            });
            let may = !has.is_empty() && only != json!(["/avatars/dana"]);
            let expected = (may, may && has != "read" && level != "read");
            let what = format!("{has:?} with a key for {level} in {only}");
            assert_eq!(both, [expected, expected], "{what}");
            let off = json!({ "id": over_ssh["id"], "on": false });
            server.ok("/v1/set_connection", &danas, off);
        }
    }
}

/// Compared where they trust what they read, nobody can stand in between.
#[test]
fn people_can_check_the_key_of_the_server() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let printed = server.hear("Its key is ")["Its key is ".len()..].to_owned();
    let sam = server.let_sam_in();
    let told = server.ok("/v1/me", &sam, json!({}))["ssh"].clone();
    assert_eq!(told["fingerprint"], json!(printed));
    // What `ssh` itself says it is.
    let port = told["port"].as_u64().unwrap();
    let known = folder.path().join("known");
    let line = format!("[127.0.0.1]:{port} {}\n", told["key"].as_str().unwrap());
    std::fs::write(&known, line).unwrap();
    let mut show = Command::new("ssh-keygen");
    let shown = fine(show.arg("-lf").arg(&known).output().unwrap());
    assert!(shown.contains(&printed), "{shown}");
    let mut ssh = Command::new("ssh");
    ssh.args([
        "-F",
        "/dev/null",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
    ]);
    ssh.args([
        "-o",
        "IdentityAgent=none",
        "-o",
        "HostKeyAlgorithms=ssh-ed25519",
    ]);
    ssh.arg("-o")
        .arg(format!("UserKnownHostsFile={}", known.display()));
    ssh.args(["-p", &port.to_string(), "git@127.0.0.1"])
        .stdin(Stdio::null());
    // It knows the server, and has no key to get in with.
    refused(ssh.output().unwrap(), "Permission denied (publickey)");
    // Nobody else on this computer reads the private half.
    use std::os::unix::fs::PermissionsExt;
    let file = std::fs::metadata(folder.path().join("ssh/host_key")).unwrap();
    assert_eq!(file.permissions().mode() & 0o077, 0);
}

/// The address as the app shows it, for a name that a shell and an address both
/// read in their own way.
#[test]
fn a_name_with_a_space_and_a_quote_is_cloned_by_its_address() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let mine = Computer::new(&mut server);
    let sam = server.let_sam_in();
    make(&server, &sam, "Sam's old boat é");
    add(
        &server,
        &sam,
        &mine.key("key", &["-t", "ed25519"]),
        json!({}),
    );
    fine(mine.clone("key", "/Sam%27s%20old%20boat%20%C3%A9.git", "boat"));
}
