//! Terminals on this computer, over a real line. The test is the server, also one
//! that somebody took over.
#![cfg(unix)]

use nbk_link::terminal::{AHEAD, Ask, Said, Size, Tell};
use nbk_link::words::{Open, Told, Who, what};
use nbk_link::{Coming, Error as Line, Link, Pair, Piece, Pipe, Side, Stream, link, shake};
use nbk_worker::terminal::Terminals;
use nbk_worker::{Gives as _, Home, Joined, Worker};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

/// How long anything may take. The machine that runs this is busy.
const PATIENCE: Duration = Duration::from_secs(60);
const SIZE: Size = Size { rows: 24, cols: 80 };
const SETTINGS: &str = r#"
[terminal]
to = ["sam", "lee"]
full = ["sam"]
shell = "/bin/sh"
"#;

struct Rig {
    server: Pair,
    worker: Arc<Worker>,
    terminals: Arc<Terminals>,
    folder: tempfile::TempDir,
}

/// The line to it, for as long as this is there.
struct At {
    link: Link,
    on: JoinHandle<()>,
}

impl Drop for At {
    fn drop(&mut self) {
        self.link.hang_up();
        self.on.abort();
    }
}

fn who(name: &str) -> Who {
    Who {
        id: format!("id-of-{name}"),
        handle: name.into(),
        name: name.into(),
        person: Some(format!("person-{name}")),
    }
}

impl Rig {
    fn new(settings: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let home = Home::open(&folder.path().join("above/worker")).unwrap();
        std::fs::write(home.settings(), settings).unwrap();
        let (server, me) = (Pair::new().unwrap(), Pair::new().unwrap());
        let joined = Joined {
            server: "http://localhost:1".into(),
            key: server.public(),
            me,
        };
        home.set_joined(&joined).unwrap();
        let program = std::env::current_exe().unwrap();
        let terminals = Arc::new(Terminals::open(&home, program).unwrap());
        let worker = Worker::open(&home, Arc::new(|_: &str| {})).unwrap();
        let worker = Arc::new(worker.giving(what::TERMINAL, terminals.clone()));
        Self {
            server,
            worker,
            terminals,
            folder,
        }
    }

    fn home(&self) -> PathBuf {
        self.folder
            .path()
            .canonicalize()
            .unwrap()
            .join("above/worker")
    }

    fn set(&self, settings: &str) {
        std::fs::write(self.home().join("settings.toml"), settings).unwrap();
    }

    async fn dial(&self) -> At {
        let (here, there) = Pipe::pair();
        let worker = self.worker.clone();
        let on = tokio::spawn(async move {
            let _ = worker.on(there).await;
        });
        let Ok(Coming::Back(shaken)) = shake::answer(here, &self.server).await else {
            panic!("it does not come back");
        };
        let (link, mut heard) = link::start(shaken, Side::Server, 0);
        heard.recv().await.expect("it says hello");
        let welcome = Told::Welcome {
            node: "k29x".into(),
            name: "workshop".into(),
            organization: "Tidewater".into(),
            by: None,
        };
        link.say(&welcome).await.unwrap();
        tokio::spawn(async move { while heard.recv().await.is_some() {} });
        At { link, on }
    }
}

/// What somebody sees.
struct View {
    stream: Stream,
    id: Option<String>,
    quiet: u64,
    /// Everything that was printed, without what is only there to look right.
    text: String,
    at: u64,
    jumps: Vec<String>,
    titles: Vec<String>,
}

impl At {
    async fn try_open(&self, name: &str, ask: Value) -> Result<View, String> {
        self.try_as(who(name), ask).await
    }

    async fn try_as(&self, who: Who, ask: Value) -> Result<View, String> {
        let open = Open {
            what: what::TERMINAL.into(),
            who,
            ask,
        };
        let mut stream = self.link.open(&open).await.unwrap();
        let first = timeout(PATIENCE, stream.into.next()).await.unwrap();
        let first = match first {
            Ok(Piece::Note(first)) => serde_json::from_value(first).unwrap(),
            Err(e) => return Err(e.to_string()),
            other => panic!("{other:?}"),
        };
        let Said::Open { id, quiet } = first else {
            panic!("{first:?}")
        };
        Ok(View {
            stream,
            id,
            quiet,
            text: String::new(),
            at: 0,
            jumps: vec![],
            titles: vec![],
        })
    }

    async fn open(&self, name: &str, ask: Ask) -> View {
        let ask = serde_json::to_value(ask).unwrap();
        self.try_open(name, ask).await.expect("it opens")
    }

    async fn shell(&self, name: &str) -> View {
        self.open(
            name,
            Ask::Shell {
                size: SIZE,
                run: None,
            },
        )
        .await
    }

    async fn again(&self, name: &str, id: &str, have: Option<u64>) -> Result<View, String> {
        let ask = Ask::Again {
            id: id.into(),
            size: SIZE,
            have,
            away: false,
        };
        let mut view = self
            .try_open(name, serde_json::to_value(ask).unwrap())
            .await?;
        view.at = have.unwrap_or(0);
        Ok(view)
    }
}

impl View {
    async fn types(&self, text: &str) {
        self.stream.out.send(text.as_bytes()).await.unwrap();
    }

    async fn tells(&self, tell: Tell) {
        self.stream.out.note(&tell).await.unwrap();
    }

    /// The next thing, unless it is only bytes.
    async fn next(&mut self, sees: bool) -> Result<Option<Said>, Line> {
        match self.stream.into.next().await? {
            Piece::Bytes(bytes) => {
                self.text += &String::from_utf8_lossy(&bytes);
                self.at += bytes.len() as u64;
                if sees {
                    let _ = self.stream.out.note(&Tell::Seen(self.at)).await;
                }
                Ok(None)
            }
            Piece::Note(note) => {
                let said = serde_json::from_value(note).unwrap();
                match &said {
                    Said::Jump { from, first } => {
                        self.at = *from;
                        self.text.clear();
                        self.jumps.push(first.clone());
                    }
                    Said::Title(title) => self.titles.push(title.clone()),
                    _ => {}
                }
                Ok(Some(said))
            }
            Piece::End => Err(Line::Left),
        }
    }

    #[track_caller]
    fn sees(&mut self, what: &str) -> impl Future<Output = ()> {
        let what = what.to_owned();
        async move {
            let seen = async {
                while !self.text.contains(&what) {
                    if let Err(e) = self.next(true).await {
                        panic!("{e}, after {:?}", self.text);
                    }
                }
            };
            if timeout(PATIENCE, seen).await.is_err() {
                panic!("never {what:?}, only {:?}", self.text);
            }
        }
    }

    /// Goes on until it is over, and says how.
    async fn ends(&mut self) -> Result<Said, String> {
        let end = async {
            loop {
                match self.next(true).await {
                    Ok(Some(said @ (Said::Over { .. } | Said::Taken {}))) => {
                        let _ = self.stream.out.note(&Tell::Known {}).await;
                        return Ok(said);
                    }
                    Ok(_) => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
        };
        timeout(PATIENCE, end).await.expect("it ends")
    }
}

fn over(code: i32) -> Result<Said, String> {
    Ok(Said::Over {
        code: Some(code),
        why: None,
    })
}

/// Whether a process with this number is there.
fn lives(pid: &str) -> bool {
    let mut ps = std::process::Command::new("ps");
    let ps = ps.args(["-o", "stat=", "-p", pid.trim()]).output().unwrap();
    let said = String::from_utf8_lossy(&ps.stdout).into_owned();
    !said.trim().is_empty() && !said.trim().starts_with('Z')
}

async fn soon(what: impl Fn() -> bool) {
    let since = Instant::now();
    while !what() {
        assert!(since.elapsed() < PATIENCE, "it never happened");
        sleep(Duration::from_millis(50)).await;
    }
}

async fn read(file: &Path) -> String {
    soon(|| std::fs::read_to_string(file).is_ok_and(|text| text.ends_with('\n'))).await;
    std::fs::read_to_string(file).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_does_what_is_typed_and_says_how_it_ended() {
    let rig = Rig::new(SETTINGS);
    let at = rig.dial().await;
    let mut it = at.shell("sam").await;
    it.types("stty size; echo \"$TERM in $((40 + 2))\"\n").await;
    it.sees("24 80").await;
    it.sees("xterm-256color in 42").await;
    it.tells(Tell::Size(Size { rows: 9, cols: 33 })).await;
    it.types("stty size; printf '\\033]0;tide\\342\\200\\256line \\007'\n")
        .await;
    it.sees("9 33").await;
    it.types("exit 7\n").await;
    assert_eq!(it.ends().await, over(7));
    // A title is for the top of a window, and nothing in it turns that around.
    assert_eq!(it.titles, ["tideline"]);
    // It is gone, and not there for anybody to come back to, once the computer knows
    // that its end has arrived.
    let (id, since) = (it.id.unwrap(), Instant::now());
    let gone = loop {
        assert!(since.elapsed() < PATIENCE, "it is still there");
        match at.again("sam", &id, None).await {
            Err(why) => break why,
            // Coming back was faster than saying so. Then it ends once more.
            Ok(mut it) => assert_eq!(it.ends().await, over(7)),
        }
        sleep(Duration::from_millis(50)).await;
    };
    assert!(gone.contains("not there any more"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_is_still_there_after_the_line_was_gone() {
    let rig = Rig::new(SETTINGS);
    let at = rig.dial().await;
    let mut it = at.shell("sam").await;
    it.types("X=kept; echo one-$X\n").await;
    it.sees("one-kept").await;
    it.types("sleep 0.5; echo two-$X\n").await;
    it.sees("echo two").await;
    let (id, have) = (it.id.clone().unwrap(), it.at);
    drop(it);
    drop(at);
    sleep(Duration::from_secs(1)).await;

    let at = rig.dial().await;
    // Not somebody else's, not even with its name.
    let not = at.again("lee", &id, None).await;
    assert!(not.err().unwrap().contains("not there any more"));
    let mut it = at.again("sam", &id, Some(have)).await.unwrap();
    it.sees("two-kept").await;
    assert!(!it.text.contains("one-kept"), "{:?}", it.text);
    assert!(it.jumps.is_empty());
    // Another device begins with nothing, and gets all of it. What was shown before
    // is marked, so that nothing in there is answered a second time.
    let shown = it.at;
    let mut other = at.again("sam", &id, None).await.unwrap();
    assert_eq!(other.quiet, shown);
    other.sees("two-kept").await;
    assert!(other.text.contains("one-kept"));
    assert_eq!(it.ends().await, Ok(Said::Taken {}));
    other.types("echo three-$X; exit\n").await;
    assert_eq!(other.ends().await, over(0));
    assert!(other.text.contains("three-kept"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_words_wait_for_whoever_has_not_heard_them() {
    let rig = Rig::new(SETTINGS);
    let at = rig.dial().await;
    let mut it = at.shell("sam").await;
    it.sees("$ ").await;
    let (id, have) = (it.id.clone().unwrap(), it.at);
    it.types("echo last-$((1 + 1)); exit 5\n").await;
    // All of it was on the line, and nobody says that it arrived.
    while !matches!(it.next(true).await, Ok(Some(Said::Over { .. }))) {}
    drop(it);
    drop(at);
    let at = rig.dial().await;
    for _ in 0..2 {
        let mut it = at.again("sam", &id, Some(have)).await.unwrap();
        while !matches!(
            it.next(true).await,
            Ok(Some(Said::Over { code: Some(5), .. }))
        ) {}
        assert!(it.text.contains("last-2"), "{:?}", it.text);
    }
    let mut it = at.again("sam", &id, Some(have)).await.unwrap();
    assert_eq!(it.ends().await, over(5));
    // Now they know, and it is gone.
    let gone = async || at.again("sam", &id, None).await.is_err();
    let since = Instant::now();
    while !gone().await {
        assert!(since.elapsed() < Duration::from_secs(5));
        sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_is_cut_off_leaves_nothing_behind() {
    let rig = Rig::new(SETTINGS);
    let at = rig.dial().await;
    let file = |name: &str| rig.folder.path().join(name);
    let mut first = at.shell("sam").await;
    // Left running on purpose, which `exit` does not end.
    let left = file("left").display().to_string();
    let nohup = format!("nohup sh -c 'echo $$ > {left}; sleep 600' >/dev/null 2>&1 &\nexit\n");
    first.types(&nohup).await;
    let left = read(&file("left")).await;
    assert!(first.ends().await.is_ok());
    assert!(lives(&left));

    let mut it = at.shell("sam").await;
    let (usual, deaf, ran) = (file("usual"), file("deaf"), file("ran"));
    let script = format!(
        "sh -c 'echo $$ > {}; sleep 600' &\n\
         sh -c 'trap \"\" HUP TERM INT; echo $$ > {}; while :; do sleep 1; done' &\n\
         echo ready-$((1 + 1))\n",
        usual.display(),
        deaf.display()
    );
    it.types(&script).await;
    it.sees("ready-2").await;
    let (usual, deaf) = (read(&usual).await, read(&deaf).await);
    // Half a line that nobody finished. Letting go of a terminal must not run it.
    it.types(&format!("touch {}", ran.display())).await;
    it.sees("touch").await;
    // They say that nothing more comes from them, to be forgotten about.
    it.stream.out.end().await.unwrap();
    sleep(Duration::from_millis(200)).await;
    it.stream.stop("access was taken away");
    soon(|| !lives(&usual) && !lives(&deaf) && !lives(&left)).await;
    let gone = at.again("sam", &it.id.unwrap(), None).await;
    assert!(gone.err().unwrap().contains("not there any more"));
    sleep(Duration::from_millis(500)).await;
    assert!(!ran.exists());
}

/// Ending one terminal is about that one. Somebody has others open next to it.
#[tokio::test(flavor = "multi_thread")]
async fn ending_one_terminal_leaves_the_others_alone() {
    let rig = Rig::new(SETTINGS);
    let at = rig.dial().await;
    let mut other = at.shell("sam").await;
    other.types("X=kept; echo one-$X\n").await;
    other.sees("one-kept").await;
    let mut it = at.shell("sam").await;
    it.tells(Tell::End {}).await;
    let _ = it.ends().await;
    other.types("echo two-$X\n").await;
    other.sees("two-kept").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_does_not_look_does_not_get_everything_at_once() {
    let rig = Rig::new(SETTINGS);
    let at = rig.dial().await;
    let mut it = at.shell("sam").await;
    it.types("printf '\\033[?25l'; seq 1 900000; echo all-$((1 + 1))\n")
        .await;
    // Takes everything in, and never says so.
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(2) {
        let _ = timeout(Duration::from_millis(100), it.next(false)).await;
    }
    let most = AHEAD + link::PIECE as u64;
    assert!((AHEAD..=most).contains(&it.at), "{}", it.at);
    // After a while the program goes on without them. They get the end of it, with
    // what was switched on before that.
    it.tells(Tell::Seen(it.at)).await;
    sleep(Duration::from_secs(8)).await;
    it.tells(Tell::Seen(it.at)).await;
    it.sees("all-2").await;
    assert_eq!(it.jumps.last().map(String::as_str), Some("\x1b[?25l"));
    assert!(it.text.contains("\r\n899999\r\n900000\r\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_is_what_it_is_without_a_terminal() {
    let rig = Rig::new(SETTINGS);
    let at = rig.dial().await;
    let run = |run: &str| Ask::Run { run: run.into() };
    let mut it = at
        .open("sam", run("tr a-z A-Z; echo oops >&2; exit 3"))
        .await;
    assert_eq!(it.id, None);
    it.types("fish\n").await;
    it.stream.out.end().await.unwrap();
    let (mut out, mut errors, mut which) = (String::new(), String::new(), false);
    let end = loop {
        match timeout(PATIENCE, it.next(false)).await.unwrap().unwrap() {
            Some(Said::Errors(now)) => which = now,
            Some(end) => break end,
            None => *(if which { &mut errors } else { &mut out }) += &std::mem::take(&mut it.text),
        }
    };
    assert_eq!((&*out, &*errors), ("FISH\n", "oops\n"));
    assert_eq!(Ok(end), over(3));

    // It ends with the stream, also after they said that nothing more comes.
    for cut in [true, false] {
        let file = rig.folder.path().join(format!("pid-{cut}"));
        let it = at
            .open(
                "sam",
                run(&format!("echo $$ > {}; sleep 600", file.display())),
            )
            .await;
        it.stream.out.end().await.unwrap();
        let pid = read(&file).await;
        assert!(lives(&pid));
        if cut {
            it.stream.stop("access was taken away");
        } else {
            drop(it);
        }
        soon(|| !lives(&pid)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_settings_close_what_nobody_looks_at() {
    let rig = Rig::new(SETTINGS);
    let at = rig.dial().await;
    let file = rig.folder.path().join("pid");
    let mut it = at.shell("sam").await;
    it.types(&format!(
        "sh -c 'echo $$ > {}; sleep 600' &\n",
        file.display()
    ))
    .await;
    let pid = read(&file).await;
    // Seen, so that the first look finds the shell with all that came from it.
    it.sees("sleep 600").await;
    let id = it.id.take().unwrap();
    drop(it);
    drop(at);
    rig.set("[terminal]\nto = [\"lee\"]\nshell = \"/bin/sh\"\n");
    // The server is not there, and nobody dials. It ends all the same.
    let since = Instant::now();
    while lives(&pid) {
        rig.terminals.look();
        assert!(since.elapsed() < PATIENCE);
        sleep(Duration::from_millis(100)).await;
    }
    rig.set(SETTINGS);
    let at = rig.dial().await;
    assert!(at.again("sam", &id, None).await.is_err());
}

/// The computer was away while Sam left the avatar. Whoever signs in to that one now
/// may use the computer as well, and does not get the shell that Sam left there.
#[tokio::test(flavor = "multi_thread")]
async fn a_shell_is_only_for_the_person_who_opened_it() {
    let rig = Rig::new("[terminal]\nto = [\"*\"]\nfull = [\"id-of-sam\"]\n");
    let at = rig.dial().await;
    let id = at.shell("sam").await.id.unwrap();
    drop(at);
    let at = rig.dial().await;
    let ask = json!({ "again": { "id": id, "size": SIZE } });
    let next = Who {
        person: Some("somebody else".into()),
        ..who("sam")
    };
    let got = at.try_as(next, ask.clone()).await.err().unwrap();
    assert!(got.contains("not there any more"), "{got}");
    at.try_as(who("sam"), ask).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_gets_no_more_than_the_file_gives() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let other = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let other_port = other.local_addr().unwrap().port();
    let rig = Rig::new(&format!("{SETTINGS}ssh = {port}\n"));
    let at = rig.dial().await;
    // Somebody who is not in the file, whatever else is said about them.
    let shell = json!({ "shell": { "size": SIZE } });
    let not = at.try_open("dana", shell.clone()).await;
    assert!(
        not.err()
            .unwrap()
            .contains("does not give terminal to dana")
    );
    // Somebody else who says that they are Sam now.
    let sam = at.shell("sam").await;
    drop(sam);
    let open = Open {
        what: what::TERMINAL.into(),
        who: Who {
            id: "another".into(),
            ..who("sam")
        },
        ask: shell,
    };
    let mut stream = at.link.open(&open).await.unwrap();
    assert!(
        matches!(stream.into.next().await, Err(Line::Stopped(why)) if why.contains("somebody else"))
    );

    // To the one place that the file names, and to no other.
    let elsewhere = json!({ "ssh": { "port": other_port, "host": "192.0.2.1" } });
    assert!(at.try_open("sam", elsewhere).await.is_err());
    let mut it = at.open("sam", Ask::Ssh {}).await;
    let (mut came, _) = timeout(PATIENCE, listener.accept()).await.unwrap().unwrap();
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    it.types("SSH-2.0-a\r\n").await;
    let mut said = [0; 11];
    came.read_exact(&mut said).await.unwrap();
    assert_eq!(&said, b"SSH-2.0-a\r\n");
    came.write_all(b"SSH-2.0-b\r\n").await.unwrap();
    it.sees("SSH-2.0-b").await;
    it.stream.stop("access was taken away");
    assert_eq!(
        timeout(PATIENCE, came.read(&mut said))
            .await
            .unwrap()
            .unwrap(),
        0
    );

    // Nonsense is refused, and nothing falls over.
    for ask in [
        json!(null),
        json!({}),
        json!({ "shell": { "size": { "rows": -1, "cols": 80 } } }),
        json!({ "shell": { "size": SIZE, "env": { "LD_PRELOAD": "x" } } }),
        json!({ "again": { "id": "../../key", "size": SIZE } }),
    ] {
        assert!(at.try_open("sam", ask.clone()).await.is_err(), "{ask}");
    }
    let mut it = at
        .open(
            "sam",
            Ask::Shell {
                size: Size { rows: 0, cols: 0 },
                run: None,
            },
        )
        .await;
    let id = it.id.clone().unwrap();
    it.tells(Tell::Seen(u64::MAX)).await;
    it.types("echo fine-$((1 + 1))\n").await;
    it.sees("fine-2").await;
    let mut it = at.again("sam", &id, Some(u64::MAX)).await.unwrap();
    it.tells(Tell::Seen(3)).await;
    it.sees("fine-2").await;
}

/// On Linux the shell has to be started by the real program, so that is tried with
/// the whole of it, in `nbk-cli`.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn the_key_is_only_there_for_whoever_has_all_of_it() {
    let rig = Rig::new(SETTINGS);
    let at = rig.dial().await;
    let (home, above) = (rig.home(), rig.folder.path().canonicalize().unwrap());
    let look = format!("cat {}/key; echo done-$((1 + 1))\n", home.display());
    let mut sam = at.shell("sam").await;
    sam.types(&look).await;
    sam.sees("done-2").await;
    assert!(sam.text.contains("server_key"));
    let mut lee = at.shell("lee").await;
    lee.types(&look).await;
    lee.sees("done-2").await;
    let moves = format!(
        "mv {0}/above {0}/z; cat {0}/z/worker/key; echo 'x' > {0}/above/worker/settings.toml; \
         echo done-$((1 + 2))\n",
        above.display()
    );
    lee.types(&moves).await;
    lee.sees("done-3").await;
    assert!(!lee.text.contains("server_key"), "{}", lee.text);
    assert!(home.join("key").exists());
    assert_eq!(
        std::fs::read_to_string(home.join("settings.toml")).unwrap(),
        SETTINGS
    );
}
