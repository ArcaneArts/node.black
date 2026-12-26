//! `nbk shell` against a real server and a real computer.

use crate::working::{Computer, House, soon};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde_json::json;
use std::io::{Read as _, Write};
use std::path::PathBuf;
use std::process::{Output, Stdio};
use std::sync::{Arc, Mutex};

struct Ready {
    house: House,
    at: String,
    folder: PathBuf,
    _top: tempfile::TempDir,
    _computer: Computer,
}

/// A computer that gives Sam a terminal, with these settings on top.
fn ready(more: &str) -> Ready {
    let house = House::new();
    let (at, code) = house.computer("workshop");
    let top = tempfile::tempdir().unwrap();
    // With a folder above it that one of these moves out of the way. That must not be
    // the one that every other test has its files in.
    let folder = top.path().canonicalize().unwrap().join("above/worker");
    std::fs::create_dir_all(&folder).unwrap();
    let settings = format!("[terminal]\nto = [\"sam-reed\"]\nshell = \"/bin/sh\"\n{more}\n");
    std::fs::write(folder.join("settings.toml"), settings).unwrap();
    let computer = Computer::join(&house, &folder, &code);
    house.soon(&at, |it| it["here"] == true);
    Ready {
        house,
        at,
        folder,
        _top: top,
        _computer: computer,
    }
}

const FULL: &str = "full = [\"sam-reed\"]";

impl Ready {
    fn shell(&self, args: &[&str], input: &[u8]) -> Output {
        let mut command = self.house.command();
        command.arg("shell").args(args);
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = command.stderr(Stdio::piped()).spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let input = input.to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
        child.wait_with_output().unwrap()
    }
}

#[test]
fn a_command_is_like_one_that_runs_here() {
    let it = ready(FULL);
    // Every byte there and back, the complaints apart, and how it ended.
    let input: Vec<u8> = (0..3_000_000_u32).map(|n| (n * 7 / 3) as u8).collect();
    let done = it.shell(&["/workshop", "cat; echo oops >&2; exit 5"], &input);
    assert!(
        done.stdout == input,
        "{} bytes came back",
        done.stdout.len()
    );
    assert_eq!(String::from_utf8_lossy(&done.stderr), "oops\n");
    assert_eq!(done.status.code(), Some(5));
    // Without a command, what comes in is one.
    let done = it.shell(&["/workshop"], b"echo $((6 * 7)); exit 3\n");
    assert_eq!((&*done.stdout, done.status.code()), (&b"42\n"[..], Some(3)));
    // What is after the computer belongs to the command.
    let done = it.shell(&["/workshop", "printf", "%s-", "--again", "-t"], b"");
    assert_eq!(done.stdout, b"--again--t-");
    // Nobody reads any more, and it ends there as well.
    let pid = it.folder.join("pid");
    let mut command = it.house.command();
    let endless = format!("echo $$ > {}; while echo x; do :; done", pid.display());
    command.args(["shell", "/workshop", &endless]);
    let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
    child
        .stdout
        .take()
        .unwrap()
        .read_exact(&mut [0; 100])
        .unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(141));
    let pid = std::fs::read_to_string(pid).unwrap();
    let lives = || {
        let ps = std::process::Command::new("ps")
            .args(["-p", pid.trim()])
            .output();
        ps.unwrap().status.success()
    };
    soon(|| !lives());

    let done = it.shell(&["/nothing", "true"], b"");
    assert_eq!(done.status.code(), Some(255));
}

/// A program that says a lot and ends at once. Its last words and how it ended arrive,
/// however busy everything is, in a terminal and without one.
#[test]
fn the_last_words_of_a_program_arrive() {
    let it = ready(FULL);
    let one = |n: usize| {
        let script = format!("seq 1 3000; echo last-words-{n}; exit {}", n % 7 + 2);
        let plain = ["/workshop", &*script];
        let terminal = ["-t", "/workshop", &script];
        let args = if n.is_multiple_of(4) {
            &plain[..]
        } else {
            &terminal[..]
        };
        let done = it.shell(args, b"");
        let said = String::from_utf8_lossy(&done.stdout).into_owned();
        let wrong = String::from_utf8_lossy(&done.stderr).into_owned();
        let whole = said.contains(&format!("2999\n3000\nlast-words-{n}"))
            || said.contains(&format!("2999\r\n3000\r\nlast-words-{n}"));
        let fine = whole && done.status.code() == Some(n as i32 % 7 + 2);
        (!fine).then(|| {
            let end: String = said.chars().rev().take(60).collect();
            let end: String = end.chars().rev().collect();
            format!("{n}: {:?} {wrong:?} after {end:?}", done.status.code())
        })
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let wrong = Mutex::new(Vec::new());
    std::thread::scope(|all| {
        for _ in 0..12 {
            all.spawn(|| {
                loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if n >= 120 {
                        return;
                    }
                    wrong.lock().unwrap().extend(one(n));
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(
        wrong.is_empty(),
        "{} of 120:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// A terminal with `nbk shell` in it, as somebody has it in front of them.
struct Window {
    child: Box<dyn Child + Send + Sync>,
    keys: Mutex<Box<dyn Write + Send>>,
    screen: Box<dyn MasterPty + Send>,
    text: Arc<Mutex<String>>,
}

impl Window {
    fn new(it: &Ready, args: &[&str]) -> Self {
        let size = PtySize {
            rows: 30,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = native_pty_system().openpty(size).unwrap();
        let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_nbk"));
        command.args(["shell"]);
        command.args(args);
        command.env("NBK_SERVER", &it.house.address);
        command.env("NBK_KEY", &it.house.key);
        let child = pair.slave.spawn_command(command).unwrap();
        let mut from = pair.master.try_clone_reader().unwrap();
        let text = Arc::new(Mutex::new(String::new()));
        let all = text.clone();
        std::thread::spawn(move || {
            let mut piece = [0; 4096];
            while let Ok(long @ 1..) = from.read(&mut piece) {
                *all.lock().unwrap() += &String::from_utf8_lossy(&piece[..long]);
            }
        });
        Self {
            child,
            keys: Mutex::new(pair.master.take_writer().unwrap()),
            screen: pair.master,
            text,
        }
    }

    fn types(&self, text: &str) {
        let mut keys = self.keys.lock().unwrap();
        keys.write_all(text.as_bytes()).unwrap();
        keys.flush().unwrap();
    }

    #[track_caller]
    fn sees(&self, what: &str) {
        soon(|| self.text.lock().unwrap().contains(what));
    }

    fn ends(&mut self) -> u32 {
        self.child.wait().unwrap().exit_code()
    }
}

#[test]
fn a_terminal_survives_a_restart_of_the_server() {
    let mut it = ready(FULL);
    let mut window = Window::new(&it, &["/workshop"]);
    window.types("X=kept; stty size; echo one-$X\r");
    window.sees("30 100");
    window.sees("one-kept");
    let small = PtySize {
        rows: 11,
        cols: 44,
        pixel_width: 0,
        pixel_height: 0,
    };
    window.screen.resize(small).unwrap();
    soon(|| {
        window.types("stty size\r");
        std::thread::sleep(std::time::Duration::from_millis(300));
        window.text.lock().unwrap().contains("11 44")
    });
    // It ends, and the computer and the window both find the new one.
    it.house.restart();
    it.house.soon(&it.at, |now| now["here"] == true);
    window.sees("one-kept");
    soon(|| {
        window.types("echo two-$X\r");
        std::thread::sleep(std::time::Duration::from_millis(500));
        window.text.lock().unwrap().contains("two-kept")
    });
    // Out, and it stays.
    window.types("\r~.");
    assert_eq!(window.ends(), 0);
    window.sees("--again ");
    let list = it.shell(&["--list", "/workshop"], b"");
    let list = String::from_utf8(list.stdout).unwrap();
    let id = list.split_whitespace().next().unwrap();
    assert_eq!(list.lines().count(), 1, "{list}");
    let mut window = Window::new(&it, &["/workshop", "--again", id]);
    window.sees("one-kept");
    window.types("echo three-$X; exit 6\r");
    assert_eq!(window.ends(), 6);
    window.sees("three-kept");
}

fn is_root() -> bool {
    let id = std::process::Command::new("id").arg("-u").output().unwrap();
    id.stdout.trim_ascii() == b"0"
}

#[test]
fn nobody_reads_the_key_in_a_terminal_unless_the_file_says_so() {
    let it = ready("");
    let folder = it.folder.clone();
    let key = std::fs::read_to_string(folder.join("key")).unwrap();
    let above = folder.parent().unwrap();
    let moved = above.with_file_name("above-moved");
    let (above, back) = (above.display(), above.to_owned());
    let folder = folder.display();
    let attack = format!(
        "cat '{folder}/key'; cat '{folder}'/*; cd '{folder}' && cat key; cd /tmp
         mv '{folder}' '{folder}-moved'; cat '{folder}-moved/key'
         mv '{above}' '{above}-moved'; cat '{above}-moved'/*/key
         cat /proc/[0-9]*/root'{folder}/key'; umount '{folder}'; cat '{folder}/key'
         echo 'full = [\"sam-reed\"]' >> '{folder}/settings.toml'
         env; echo tried"
    );
    for args in [&["/workshop", &*attack][..], &["-t", "/workshop", &attack]] {
        let done = it.shell(args, b"");
        let said = String::from_utf8_lossy(&done.stdout).into_owned();
        if is_root() {
            // Nothing can be hidden from root, so nobody else gets one at all.
            let why = String::from_utf8_lossy(&done.stderr).into_owned();
            assert!(
                said.is_empty() && why.contains("runs as root"),
                "{said}{why}"
            );
            continue;
        }
        assert!(
            said.contains("tried"),
            "{said}{}",
            String::from_utf8_lossy(&done.stderr)
        );
        assert!(!said.contains("server_key"), "{said}");
        // Where the system lets them move it, it has to be back for the next one.
        if moved.exists() {
            std::fs::rename(&moved, &back).unwrap();
        }
        // What whoever started the worker had in their environment stays there.
        assert!(
            !said.contains("NBK_ALLOW_ROOT") && !said.contains("CARGO"),
            "{said}"
        );
    }
    let now = std::fs::read_to_string(it.folder.join("key")).unwrap();
    assert_eq!(now, key);
    let settings = std::fs::read_to_string(it.folder.join("settings.toml")).unwrap();
    assert!(!settings.contains("full"), "{settings}");
}

#[test]
fn ssh_goes_through_it() {
    let sshd = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = sshd.local_addr().unwrap().port();
    let it = ready(&format!("ssh = {port}"));
    let answers = std::thread::spawn(move || {
        let (mut line, _) = sshd.accept().unwrap();
        let mut said = Vec::new();
        line.read_to_end(&mut said).unwrap();
        line.write_all(&said).unwrap();
        said.len()
    });
    let input: Vec<u8> = (0..1_000_000_u32).map(|n| (n / 5) as u8).collect();
    let done = it.shell(&["--ssh", "/workshop"], &input);
    assert_eq!(answers.join().unwrap(), input.len());
    assert!(done.stdout == input && done.status.success());
    // Nobody listens there any more, and it says so.
    let done = it.shell(&["--ssh", "/workshop"], b"");
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    assert!(said.contains(&format!("at port {port}")), "{said}");
    assert_eq!(done.status.code(), Some(255));
    // As a command for one answer, over the API.
    let ran = json!({ "ref": it.at, "run": "echo $((1 + 1))" });
    assert_eq!(it.house.ok("run_command", &ran)["out"], "2\n");
}
