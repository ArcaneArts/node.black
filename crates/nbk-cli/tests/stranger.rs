//! What somebody without an account can do to the real program, and how the
//! others are doing meanwhile.
#![cfg(unix)]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Server {
    child: Child,
    address: String,
    code: String,
    _folder: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts the program where it can have only so many open files.
fn start(files: u32) -> Server {
    let folder = tempfile::tempdir().unwrap();
    let mut command = Command::new("sh");
    command.args(["-c", "ulimit -n $0 && exec \"$@\""]);
    command.args([&files.to_string(), env!("CARGO_BIN_EXE_nbk"), "serve"]);
    command.args(["--listen", "127.0.0.1:0", "--person", "Sam Reed"]);
    command.arg("--folder").arg(folder.path());
    command.stdin(Stdio::null()).stdout(Stdio::piped());
    // A test is a place where running as root is nobody's mistake.
    command.env("NBK_ALLOW_ROOT", "1");
    let mut child = command.spawn().expect("nbk starts");
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut hear = |start: &str| loop {
        let line = lines.next().expect("it says more").unwrap();
        if let Some(rest) = line.split_once(start) {
            return rest.1.to_owned();
        }
    };
    Server {
        address: hear("node.black is at "),
        code: hear("/invite/"),
        child,
        _folder: folder,
    }
}

impl Server {
    /// One request on a connection of its own.
    fn post(&self, path: &str, key: &str, body: &Value) -> Result<(u16, Value), ureq::Error> {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(10)))
            .build()
            .new_agent();
        let mut ask = agent.post(format!("{}{path}", self.address));
        if !key.is_empty() {
            ask = ask.header("authorization", format!("Bearer {key}"));
        }
        let mut got = ask.send_json(body)?;
        Ok((got.status().as_u16(), got.body_mut().read_json()?))
    }
}

/// Every connection takes up an open file. Strangers who connect and say nothing
/// must not get all of them: people would not get in, and the store could not
/// save.
#[test]
fn strangers_who_say_nothing_do_not_stop_the_work() {
    let server = start(160);
    let accept = json!({ "code": server.code, "password": "a long sentence", "app": "A test" });
    let (status, sam) = server.post("/auth/accept", "", &accept).unwrap();
    assert_eq!(status, 200, "{sam}");
    let key = sam["key"].as_str().unwrap();

    let at = server.address.rsplit('/').next().unwrap();
    let strangers: Vec<_> = (0..200)
        .map_while(|_| TcpStream::connect(at).ok())
        .collect();
    assert!(strangers.len() > 150, "only {} came", strangers.len());
    for n in 0..5 {
        let new = json!({ "in": "/", "name": format!("{n}.md"), "text": "# Plan\n" });
        let made = server.post("/v1/create", key, &new);
        assert!(matches!(made, Ok((200, _))), "{made:?}");
    }
    drop(strangers);
}
