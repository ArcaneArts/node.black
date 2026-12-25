//! The TypeScript client, checked against the server it is made for. Needs
//! Node 24 or later, and nothing installed.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn client() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/client")
}

/// Its types are made from the list of operations. Whoever changes the list
/// makes them again, with the command at the top of `tools/generate.ts`.
#[test]
fn the_types_are_up_to_date() {
    let mut check = Command::new("node");
    check.arg(client().join("tools/generate.ts")).arg("--check");
    let mut check = check.stdin(Stdio::piped()).spawn().expect("node 24 runs");
    let mut to = check.stdin.take().expect("piped");
    write!(to, "{}", nbk_core::catalog()).expect("it listens");
    drop(to);
    assert!(check.wait().expect("it ends").success());
}

#[test]
fn it_works_against_the_real_server() {
    let mut test = Command::new("node");
    test.args(["--test", "--test-timeout=120000"]);
    test.arg(client().join("test/against-nbk.ts"));
    test.env("NBK", env!("CARGO_BIN_EXE_nbk"));
    test.env("NBK_ALLOW_ROOT", "1");
    assert!(test.status().expect("node 24 runs").success());
}
