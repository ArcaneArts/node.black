//! The program on a computer, and servers that want more than they get.

use async_trait::async_trait;
use nbk_link::words::{Hello, Open, Told, Who, what};
use nbk_link::{Error, Heard, Link, Pair, Piece, Pipe, Side, Stream, link, shake};
use nbk_worker::{Asked, Gives, Home, Joined, Rules, Settings, Worker};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::Receiver;
use tokio::time::timeout;

/// Says yes, and then the same as it hears.
struct Echo;

#[async_trait]
impl Gives for Echo {
    async fn give(&self, asked: Asked, stream: &mut Stream) -> Result<(), String> {
        let wrong = |e: Error| e.to_string();
        let yes = json!({ "commands": asked.allowed.commands });
        stream.out.note(&yes).await.map_err(wrong)?;
        loop {
            match stream.into.next().await.map_err(wrong)? {
                Piece::Bytes(bytes) => stream.out.send(&bytes).await.map_err(wrong)?,
                Piece::Note(_) => {}
                Piece::End => return stream.out.end().await.map_err(wrong),
            }
        }
    }
}

fn who(handle: &str) -> Who {
    Who {
        id: format!("id-{handle}"),
        handle: handle.into(),
        name: handle.to_uppercase(),
    }
}

fn open(what: &str, handle: &str) -> Open {
    Open {
        what: what.into(),
        who: who(handle),
        ask: Value::Null,
    }
}

/// A computer that joined, and the server it joined, which can do anything a
/// server can.
struct Both {
    link: Link,
    heard: Receiver<Heard>,
    folder: tempfile::TempDir,
}

fn write(folder: &Path, settings: &str) {
    std::fs::write(folder.join("settings.toml"), settings).unwrap();
}

impl Both {
    async fn new(settings: &str) -> Self {
        Self::with(settings, |worker| worker).await
    }

    async fn with(settings: &str, more: impl FnOnce(Worker) -> Worker) -> Self {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), settings);
        let home = Home::open(folder.path()).unwrap();
        let (server, me) = (Pair::new().unwrap(), Pair::new().unwrap());
        let joined = Joined {
            server: "http://127.0.0.1:1".into(),
            key: server.public(),
            me,
        };
        home.set_joined(&joined).unwrap();
        let worker = Worker::open(&home, Arc::new(|_| {})).unwrap();
        let worker = what::ALL
            .iter()
            .filter(|name| **name != what::DESKTOP)
            .fold(worker, |worker, name| worker.giving(name, Arc::new(Echo)));
        let worker = more(worker);
        let (here, there) = Pipe::pair();
        tokio::spawn(async move { worker.on(there).await });
        let Ok(nbk_link::Coming::Back(shaken)) = shake::answer(here, &server).await else {
            panic!("it did not come back");
        };
        let (link, heard) = link::start(shaken, Side::Server, 0);
        let mut both = Self {
            link,
            heard,
            folder,
        };
        both.hello().await;
        let welcome = Told::Welcome {
            node: "n1".into(),
            name: "workshop".into(),
            organization: "Tidewater".into(),
            by: None,
        };
        both.link.say(&welcome).await.unwrap();
        both
    }

    async fn hello(&mut self) -> Hello {
        match timeout(Duration::from_secs(30), self.heard.recv()).await {
            Ok(Some(Heard::Said(said))) => serde_json::from_value(said).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    /// What comes back first.
    async fn ask(&self, open: Open) -> Result<(Value, Stream), String> {
        let mut stream = self.link.open(&open).await.unwrap();
        match stream.into.next().await {
            Ok(Piece::Note(yes)) => Ok((yes, stream)),
            Err(Error::Stopped(why)) => Err(why),
            other => panic!("{other:?}"),
        }
    }
}

const SAM: &str = r#"
[jobs]
to = ["*"]
commands = ["sam"]
[terminal]
to = ["sam", "id-lee"]
[files]
on = false
to = ["*"]
"#;

#[tokio::test]
async fn a_server_gets_what_the_file_says_and_nothing_more() {
    let both = Both::new(SAM).await;
    let (_, mut stream) = both.ask(open(what::TERMINAL, "sam")).await.unwrap();
    stream.out.send(b"hello").await.unwrap();
    let back = stream.into.next().await;
    assert_eq!(back, Ok(Piece::Bytes("hello".into())));
    // By ID as well.
    both.ask(open(what::TERMINAL, "lee")).await.unwrap();

    for (what, handle, says) in [
        (what::TERMINAL, "dana", "does not give terminal to dana"),
        (what::FILES, "sam", "switched off"),
        // Not in the file at all.
        (what::DESKTOP, "sam", "does not give desktop to sam"),
        ("root", "sam", "does not know"),
        (what::JOBS, "", "nobody said who asks"),
        // Whoever puts everybody in the place of a name.
        (what::TERMINAL, "*", "does not give"),
    ] {
        let why = both.ask(open(what, handle)).await.unwrap_err();
        assert!(why.contains(says), "{what} for {handle:?}: {why}");
    }
}

#[tokio::test]
async fn commands_are_for_whoever_is_on_that_list_too() {
    let both = Both::new(SAM).await;
    let sam = both.ask(open(what::JOBS, "sam")).await.unwrap().0;
    let dana = both.ask(open(what::JOBS, "dana")).await.unwrap().0;
    assert_eq!(
        (sam, dana),
        (json!({"commands": true}), json!({"commands": false}))
    );
}

#[tokio::test]
async fn somebody_else_with_the_same_name_is_somebody_else() {
    let both = Both::new(SAM).await;
    both.ask(open(what::TERMINAL, "sam")).await.unwrap();
    let mut other = open(what::TERMINAL, "Sam");
    other.who.id = "id-another".into();
    let why = both.ask(other).await.unwrap_err();
    assert!(why.contains("somebody else"), "{why}");
}

#[tokio::test]
async fn closing_something_ends_what_is_open() {
    let mut both = Both::new(SAM).await;
    let (_, mut terminal) = both.ask(open(what::TERMINAL, "sam")).await.unwrap();
    let (_, mut job) = both.ask(open(what::JOBS, "dana")).await.unwrap();
    write(
        both.folder.path(),
        &SAM.replace("[\"sam\", \"id-lee\"]", "[]"),
    );
    let gone = timeout(Duration::from_secs(5), terminal.into.next()).await;
    assert!(matches!(gone, Ok(Err(Error::Stopped(_)))), "{gone:?}");
    // Everything else goes on, and the server hears what is given now.
    job.out.send(b"still").await.unwrap();
    assert_eq!(job.into.next().await, Ok(Piece::Bytes("still".into())));
    let gives = both.hello().await.gives;
    assert!(!gives.to.contains_key(what::TERMINAL));
    assert_eq!(gives.to[what::JOBS], ["*"]);

    // A mistake closes everything, until it is gone.
    write(
        both.folder.path(),
        "[terminal]\nto = [\"sam\"]\non = flase\n",
    );
    let gone = timeout(Duration::from_secs(5), job.into.next()).await;
    assert!(matches!(gone, Ok(Err(Error::Stopped(_)))), "{gone:?}");
    let why = both.ask(open(what::JOBS, "sam")).await.unwrap_err();
    // What is wrong is nobody's business there.
    assert!(why.contains("mistake") && !why.contains("flase"), "{why}");
    write(both.folder.path(), SAM);
    both.hello().await;
    let back = async {
        while both.ask(open(what::JOBS, "sam")).await.is_err() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    timeout(Duration::from_secs(5), back).await.unwrap();
}

#[test]
fn a_word_nobody_knows_is_an_error_and_never_left_out() {
    for wrong in [
        "[terminal]\ntoo = [\"sam\"]",
        "[terminals]\nto = [\"sam\"]",
        "[files]\nfolders = [{ path = \"/\", chnage = false }]",
        "memory = \"lots\"",
    ] {
        assert!(Settings::parse(wrong).is_err(), "{wrong}");
    }
    let some = Settings::parse("memory = \"1.5 GB\"\ncores = 2").unwrap();
    assert_eq!(some.memory.unwrap().0, 3 << 29);
    // Nothing in the file is nothing given.
    assert!(Settings::parse("").unwrap().terminal.to.is_empty());
}

#[test]
fn the_first_settings_give_everything_to_whoever_added_it() {
    let first = Settings::parse(&Settings::first("sam")).unwrap();
    assert_eq!(first.terminal.to, ["sam"]);
    assert_eq!(first.jobs.to, ["*"]);
    assert_eq!(first.jobs.commands, ["sam"]);
    assert!(first.files.folders[0].path.is_absolute());
    // A name that would be something else in the file.
    let odd = "x\"]\n[terminal]\nto = [\"*";
    let odd_one = Settings::parse(&Settings::first(odd)).unwrap();
    assert_eq!(odd_one.terminal.to, [odd]);
}

#[test]
fn two_programs_do_not_share_a_folder_and_nobody_else_reads_it() {
    let above = tempfile::tempdir().unwrap();
    let folder = above.path().join("new").join("worker");
    let home = Home::open(&folder).unwrap();
    let alone = home.alone().unwrap();
    assert!(home.alone().is_err());
    drop(alone);
    home.alone().unwrap();
    let (server, me) = (Pair::new().unwrap(), Pair::new().unwrap());
    let joined = Joined {
        server: "https://example.org".into(),
        key: server.public(),
        me: me.clone(),
    };
    home.set_joined(&joined).unwrap();
    assert_eq!(home.joined().unwrap().unwrap().me.public(), me.public());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&folder), 0o700);
        assert_eq!(mode(&folder.join("key")), 0o600);
    }
    home.leave().unwrap();
    assert!(home.joined().unwrap().is_none());
    assert!(Rules::open(&home).is_ok());
}

/// A folder with these settings, and whoever decides by them.
fn rules(settings: &str) -> (tempfile::TempDir, Home, Rules) {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), settings);
    let home = Home::open(folder.path()).unwrap();
    let rules = Rules::open(&home).unwrap();
    (folder, home, rules)
}

/// An ID in the settings is there because it never belongs to anybody else. People
/// can call themselves anything, also like that.
#[test]
fn somebody_who_is_called_like_an_id_is_not_whoever_has_it() {
    let id = "n3f8k2m9x0v7q1wz";
    let settings = format!("[terminal]\nto = [\"{id}\"]\nfull = [\"{id}\"]\n");
    let (_folder, _, rules) = rules(&settings);
    let thief = Open {
        who: Who {
            id: "n000000000000000".into(),
            handle: id.into(),
            name: "Dana".into(),
        },
        ..open(what::TERMINAL, "x")
    };
    assert!(rules.may(&thief).is_err());
    let dana = Open {
        who: Who {
            id: id.into(),
            handle: "dana".into(),
            name: "Dana".into(),
        },
        ..open(what::TERMINAL, "x")
    };
    assert!(rules.may(&dana).unwrap().full);
}

/// Two parts of the program look at the same file, and each remembers people. What
/// one of them knows must not be lost when the other writes.
#[test]
fn whoever_was_here_is_remembered_by_all_of_the_program() {
    let settings = "[terminal]\nto = [\"dana\", \"lee\"]\n";
    let (_folder, home, one) = rules(settings);
    let other = Rules::open(&home).unwrap();
    one.may(&open(what::TERMINAL, "dana")).unwrap();
    other.may(&open(what::TERMINAL, "lee")).unwrap();
    // After a start of the program, somebody else is called Dana.
    let later = Rules::open(&home).unwrap();
    let mut thief = open(what::TERMINAL, "dana");
    thief.who.id = "id-thief".into();
    let why = later.may(&thief).unwrap_err();
    assert!(why.contains("somebody else"), "{why}");
    // Also not in the part that did not see the first one.
    assert!(other.may(&thief).is_err());
}

/// The server gives a job up while the line is broken, such as because somebody
/// stopped it. Once the computer is back, it says that the job has to end, and
/// nobody in particular asks for that.
#[test]
fn a_job_that_nobody_wants_any_more_can_be_ended_by_nobody() {
    let (_folder, _, rules) = rules(SAM);
    let nobody = |ask: Value| Open {
        what: what::JOBS.into(),
        who: Who::default(),
        ask,
    };
    let drop = json!({ "do": "drop", "job": "j1", "turn": 1 });
    assert!(rules.may(&nobody(drop.clone())).is_ok());
    let attach = json!({ "do": "attach", "job": "j1", "turn": 1, "have": 0 });
    assert!(rules.may(&nobody(attach)).is_err());
    let start = json!({ "do": "start", "job": "j1", "turn": 1, "spec": { "run": "x" } });
    assert!(rules.may(&nobody(start)).is_err());
    let terminal = Open {
        what: what::TERMINAL.into(),
        ..nobody(drop)
    };
    assert!(rules.may(&terminal).is_err());
}

/// Whoever has other accounts on this computer could give themselves everything.
#[cfg(unix)]
#[test]
fn a_file_that_others_can_change_is_said_and_not_kept_quiet() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let set = |path: &Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let (folder, home, _) = rules(SAM);
    let file = home.settings();
    set(folder.path(), 0o700);
    set(&file, 0o600);
    assert_eq!(home.open_to_others(), None);
    set(&file, 0o666);
    assert_eq!(home.open_to_others(), Some(file.clone()));
    // A link, to a file that others can change.
    let elsewhere = folder.path().join("elsewhere.toml");
    std::fs::rename(&file, &elsewhere).unwrap();
    symlink(&elsewhere, &file).unwrap();
    assert_eq!(home.open_to_others(), Some(file.clone()));
    set(&elsewhere, 0o644);
    assert_eq!(home.open_to_others(), None);
    // The folder itself, where they could put another file in its place.
    set(folder.path(), 0o777);
    assert_eq!(home.open_to_others(), Some(home.path().to_owned()));
}

/// The settings change while the line is broken, and the server asks for the rest of
/// something once it is back. It is refused, and must not go on without anybody
/// knowing.
#[tokio::test]
async fn what_is_refused_later_is_ended_as_well() {
    struct Told(tokio::sync::mpsc::UnboundedSender<String>);
    #[async_trait]
    impl Gives for Told {
        async fn give(&self, _: Asked, _: &mut Stream) -> Result<(), String> {
            Ok(())
        }
        async fn closed(&self, open: &Open, _why: &str) {
            let _ = self.0.send(open.who.handle.clone());
        }
    }
    let (told, mut hears) = tokio::sync::mpsc::unbounded_channel();
    let both = Both::with(SAM, |worker| worker.giving(what::JOBS, Arc::new(Told(told)))).await;
    write(both.folder.path(), "[jobs]\nto = [\"sam\"]\n");
    let refused = async {
        while both.ask(open(what::JOBS, "dana")).await.is_err_and(|why| !why.contains("does not give")) {}
    };
    let _ = timeout(Duration::from_secs(5), refused).await;
    let closed = timeout(Duration::from_secs(5), hears.recv()).await;
    assert_eq!(closed, Ok(Some("dana".into())));
}
