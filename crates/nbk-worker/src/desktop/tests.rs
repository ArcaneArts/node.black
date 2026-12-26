//! A screen that is made up, over a real line. The test is whoever looks, and also a
//! server that somebody took over.

use super::stand_in::StandIn;
use super::*;
use crate::{Home, Joined, Worker};
use nbk_link::screen::{How, Part};
use nbk_link::words::{Open, Told as Word, Who, what};
use nbk_link::{Coming, Link, Pair, Pipe, Side, link, shake};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

const PATIENCE: Duration = Duration::from_secs(60);

struct Rig {
    screen: StandIn,
    link: Link,
    on: JoinHandle<()>,
    folder: tempfile::TempDir,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.link.hang_up();
        self.on.abort();
    }
}

/// Somebody who looks, with what is on their screen by now.
struct Looks {
    stream: Stream,
    screen: Picture,
    number: u64,
    monitors: Vec<Monitor>,
    copied: Vec<String>,
    pointer: Option<(i32, i32)>,
}

impl Rig {
    async fn new(settings: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let home = Home::open(&folder.path().join("worker")).unwrap();
        std::fs::write(
            home.settings(),
            format!("[desktop]\nto = [\"sam\"]\n{settings}"),
        )
        .unwrap();
        let (server, me) = (Pair::new().unwrap(), Pair::new().unwrap());
        let joined = Joined {
            server: "http://localhost:1".into(),
            key: server.public(),
            me,
        };
        home.set_joined(&joined).unwrap();
        let screen = StandIn::default();
        let desktop = Desktop::with(Arc::new(screen.clone()));
        let worker = Worker::open(&home, Arc::new(|_: &str| {})).unwrap();
        let worker = worker.giving(what::DESKTOP, Arc::new(desktop));
        let (here, there) = Pipe::pair();
        let on = tokio::spawn(async move {
            let _ = worker.on(there).await;
        });
        let Ok(Coming::Back(shaken)) = shake::answer(here, &server).await else {
            panic!("it does not come back");
        };
        let (link, mut heard) = link::start(shaken, Side::Server, 0);
        heard.recv().await.expect("it says hello");
        let welcome = Word::Welcome {
            node: "k29x".into(),
            name: "workshop".into(),
            organization: "Tidewater".into(),
            by: None,
        };
        link.say(&welcome).await.unwrap();
        tokio::spawn(async move { while heard.recv().await.is_some() {} });
        Self {
            screen,
            link,
            on,
            folder,
        }
    }

    async fn looks(&self, ask: Value) -> Result<Looks> {
        let open = Open {
            what: what::DESKTOP.into(),
            who: Who {
                id: "id-of-sam".into(),
                handle: "sam".into(),
                name: "Sam\nReed\u{202e}".into(),
                person: None,
            },
            ask,
        };
        let mut stream = self.link.open(&open).await.unwrap();
        match timeout(PATIENCE, stream.into.next()).await.unwrap() {
            Ok(Piece::Note(note)) => {
                let Said::Open { monitors, .. } = serde_json::from_value(note).unwrap() else {
                    panic!("something before the first word")
                };
                Ok(Looks {
                    stream,
                    screen: Picture::default(),
                    number: 0,
                    monitors,
                    copied: vec![],
                    pointer: None,
                })
            }
            Err(e) => Err(e.to_string()),
            other => panic!("{other:?}"),
        }
    }
}

impl Looks {
    async fn tells(&self, tell: Tell) {
        self.stream.out.note(&tell).await.unwrap();
    }

    /// Takes in the next thing, and draws it.
    async fn next(&mut self, sees: bool) -> Result<()> {
        let next = timeout(PATIENCE, self.stream.into.next()).await.unwrap();
        let Piece::Note(note) = next.map_err(|e| e.to_string())? else {
            panic!("bytes that nobody announced")
        };
        match serde_json::from_value(note).unwrap() {
            Said::Picture {
                number,
                width,
                height,
                parts,
            } => {
                assert_eq!(number, self.number + 1);
                self.number = number;
                let long = |part: &Part| match part.how {
                    How::Png(long) | How::Jpeg(long) => long as usize,
                    _ => 0,
                };
                let all: usize = parts.iter().map(long).sum();
                let mut bytes = Vec::new();
                while bytes.len() < all {
                    match self.stream.into.next().await.unwrap() {
                        Piece::Bytes(some) => bytes.extend(some),
                        other => panic!("{other:?}"),
                    }
                }
                let (width, height) = (width as usize, height as usize);
                if (self.screen.width, self.screen.height) != (width, height) {
                    self.screen = Picture {
                        width,
                        height,
                        dots: vec![0; width * height],
                    };
                }
                super::tiles::draw(&mut self.screen, &Told { parts, bytes });
                if sees {
                    self.tells(Tell::Seen(number)).await;
                }
            }
            Said::Open { monitors, .. } => self.monitors = monitors,
            Said::Pointer { x, y } => self.pointer = Some((x, y)),
            Said::Copied(text) => self.copied.push(text),
            Said::Shape(_) => {}
            Said::Still(_) => panic!("nobody asked for that"),
        }
        Ok(())
    }

    /// Looks until the screen is what it is there.
    async fn sees(&mut self, there: &StandIn, monitor: usize) {
        let since = Instant::now();
        loop {
            let now = there.clone().picture(monitor).unwrap();
            if self.screen == now {
                return;
            }
            assert!(since.elapsed() < PATIENCE, "it never looked the same");
            self.next(true).await.unwrap();
        }
    }
}

async fn soon(fine: impl Fn() -> bool) {
    let since = Instant::now();
    while !fine() {
        assert!(since.elapsed() < PATIENCE, "it never happened");
        sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn somebody_sees_the_screen_and_uses_it() {
    let rig = Rig::new("").await;
    let mut it = rig.looks(json!({})).await.unwrap();
    assert_eq!(it.monitors.len(), 2);
    it.sees(&rig.screen, 0).await;
    // Whoever sits there reads who it is, in one line.
    let bars = rig.screen.state().bars.clone();
    assert_eq!(
        bars,
        ["SamReed (sam) controls this screen, over node.black"]
    );

    it.tells(Tell::Move { x: 200, y: 150 }).await;
    for down in [true, false] {
        it.tells(Tell::Button {
            button: Button::Left,
            down,
        })
        .await;
        it.tells(Tell::Key {
            key: "h".into(),
            down,
        })
        .await;
    }
    it.tells(Tell::Text("i there".into())).await;
    it.tells(Tell::Wheel { x: 0, y: 3 }).await;
    soon(|| rig.screen.state().acts.len() == 7).await;
    assert_eq!(rig.screen.state().text, "hi there");
    it.sees(&rig.screen, 0).await;
    while it.pointer != Some((200, 150)) {
        it.next(true).await.unwrap();
    }
    it.tells(Tell::Monitor(1)).await;
    it.sees(&rig.screen, 1).await;
    // One that is not there changes nothing.
    it.tells(Tell::Monitor(9)).await;

    // They go in the middle of holding something down.
    it.tells(Tell::Key {
        key: "Control".into(),
        down: true,
    })
    .await;
    it.tells(Tell::Button {
        button: Button::Right,
        down: true,
    })
    .await;
    soon(|| rig.screen.state().acts.len() == 9).await;
    drop(it);
    soon(|| rig.screen.state().bars.is_empty()).await;
    let acts = rig.screen.state().acts.split_off(9);
    assert!(acts.contains(&Act::Key("Control".into(), false)));
    assert!(acts.contains(&Act::Button(Button::Right, false)));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_picture_comes_when_it_is_asked_for() {
    let rig = Rig::new("").await;
    let mut it = rig.looks(json!({ "still": true })).await.unwrap();
    it.tells(Tell::Text("typed first".into())).await;
    it.tells(Tell::Again {}).await;
    loop {
        let next = timeout(PATIENCE, it.stream.into.next()).await.unwrap();
        let Piece::Note(note) = next.unwrap() else {
            panic!("bytes that nobody announced")
        };
        let Said::Still(long) = serde_json::from_value(note).unwrap() else {
            continue;
        };
        let mut all = Vec::new();
        while all.len() < long as usize {
            let Piece::Bytes(some) = it.stream.into.next().await.unwrap() else {
                panic!("less than it said")
            };
            all.extend(some);
        }
        let there = rig.screen.clone().picture(0).unwrap();
        let shown = image::load_from_memory(&all).unwrap().to_rgb8();
        let dots = shown.pixels().map(|dot| {
            let [r, g, b] = dot.0;
            u32::from_be_bytes([0, r, g, b])
        });
        assert!(dots.eq(there.dots.iter().copied()));
        return;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_may_only_look_changes_nothing() {
    let rig = Rig::new("control = false").await;
    rig.screen.state().clipboard = Some("a password".into());
    let mut it = rig.looks(json!({})).await.unwrap();
    it.sees(&rig.screen, 0).await;
    assert_eq!(
        rig.screen.state().bars,
        ["SamReed (sam) sees this screen, over node.black"]
    );
    for tell in [
        Tell::Move { x: 1, y: 1 },
        Tell::Button {
            button: Button::Left,
            down: true,
        },
        Tell::Key {
            key: "a".into(),
            down: true,
        },
        Tell::Text("rm".into()),
        Tell::Wheel { x: 1, y: 1 },
        Tell::Copied("x".into()),
        Tell::Release {},
    ] {
        it.tells(tell).await;
    }
    it.tells(Tell::Monitor(1)).await;
    it.sees(&rig.screen, 1).await;
    // Nor do they get what somebody copies there.
    rig.screen.state().clipboard = Some("another password".into());
    sleep(SELDOM * 2).await;
    let _ = timeout(Duration::from_millis(500), it.next(true)).await;
    let state = rig.screen.state();
    assert_eq!((&state.acts, &it.copied), (&vec![], &Vec::<String>::new()));
    assert_eq!(state.clipboard.as_deref(), Some("another password"));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_is_copied_while_they_look_goes_over() {
    let rig = Rig::new("").await;
    rig.screen.state().clipboard = Some("a password from before".into());
    let mut it = rig.looks(json!({})).await.unwrap();
    it.sees(&rig.screen, 0).await;
    sleep(SELDOM * 2).await;
    it.tells(Tell::Copied("from the phone".into())).await;
    soon(|| rig.screen.state().clipboard.as_deref() == Some("from the phone")).await;
    sleep(SELDOM * 2).await;
    // Too long for a note, and it does not break anything.
    rig.screen.state().clipboard = Some("x".repeat(LONGEST_COPY + 1));
    sleep(SELDOM * 2).await;
    let odd = "\u{1}".repeat(LONGEST_COPY);
    rig.screen.state().clipboard = Some(odd.clone());
    while it.copied.is_empty() {
        it.next(true).await.unwrap();
    }
    assert_eq!(it.copied, [odd]);

    let closed = Rig::new("clipboard = false").await;
    let mut it = closed.looks(json!({})).await.unwrap();
    it.sees(&closed.screen, 0).await;
    it.tells(Tell::Copied("x".into())).await;
    closed.screen.state().clipboard = Some("secret".into());
    sleep(SELDOM * 2).await;
    let _ = timeout(Duration::from_millis(500), it.next(true)).await;
    assert!(it.copied.is_empty());
    assert_eq!(closed.screen.state().clipboard.as_deref(), Some("secret"));
}

/// Another program can have the clipboard open for a moment. What was in it before is no
/// news after that.
#[tokio::test(flavor = "multi_thread")]
async fn a_clipboard_that_is_busy_gives_nothing_away() {
    for busy_at_first in [true, false] {
        let rig = Rig::new("").await;
        rig.screen.state().clipboard = Some("a password from before".into());
        rig.screen.state().busy = busy_at_first;
        let mut it = rig.looks(json!({})).await.unwrap();
        it.sees(&rig.screen, 0).await;
        sleep(SELDOM + SELDOM / 2).await;
        rig.screen.state().busy = !busy_at_first;
        sleep(SELDOM + SELDOM / 2).await;
        rig.screen.state().busy = false;
        sleep(SELDOM * 2).await;
        rig.screen.state().clipboard = Some("copied just now".into());
        while it.copied.is_empty() {
            it.next(true).await.unwrap();
        }
        assert_eq!(it.copied, ["copied just now"], "{busy_at_first}");
    }
}

/// Settings that take something away end what is open with more than that.
#[tokio::test(flavor = "multi_thread")]
async fn taking_away_the_mouse_or_the_clipboard_ends_a_look() {
    for less in ["control = false", "clipboard = false"] {
        let rig = Rig::new("").await;
        let mut it = rig.looks(json!({})).await.unwrap();
        it.sees(&rig.screen, 0).await;
        let settings = rig.folder.path().join("worker/settings.toml");
        std::fs::write(settings, format!("[desktop]\nto = [\"sam\"]\n{less}\n")).unwrap();
        sleep(Duration::from_secs(3)).await;
        let _ = it.stream.out.note(&Tell::Text("x".into())).await;
        let _ = it.stream.out.note(&Tell::Copied("x".into())).await;
        sleep(Duration::from_millis(500)).await;
        let state = rig.screen.state();
        assert!(
            less.starts_with("clip") || state.text.is_empty(),
            "{less}: {:?}",
            state.acts
        );
        assert_eq!(state.clipboard, None, "{less}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_sits_there_ends_it_and_has_peace() {
    let rig = Rig::new("").await;
    let mut it = rig.looks(json!({})).await.unwrap();
    it.sees(&rig.screen, 0).await;
    rig.screen.state().ended = true;
    let why = loop {
        if let Err(why) = it.next(true).await {
            break why;
        }
    };
    assert!(
        why.contains("whoever sits at that computer ended it"),
        "{why}"
    );
    rig.screen.state().ended = false;
    let again = rig.looks(json!({})).await.err().unwrap();
    assert!(again.contains("a moment ago"), "{again}");
    assert!(rig.screen.state().bars.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_does_not_keep_up_is_not_shown_old_pictures() {
    let rig = Rig::new("").await;
    let mut it = rig.looks(json!({})).await.unwrap();
    // Draws nothing for a while, and a lot happens there.
    for _ in 0..30 {
        rig.screen.state().text.push('x');
        sleep(Duration::from_millis(20)).await;
    }
    while timeout(Duration::from_millis(400), it.next(false))
        .await
        .is_ok()
    {}
    assert!(it.number <= AHEAD, "{}", it.number);
    it.tells(Tell::Seen(it.number)).await;
    it.sees(&rig.screen, 0).await;
    assert!(it.number <= AHEAD + 2, "{}", it.number);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_ends_with_the_settings_and_with_nonsense() {
    let rig = Rig::new("").await;
    for ask in [
        json!({ "monitor": -1 }),
        json!({ "bar": false }),
        json!("x"),
    ] {
        assert!(rig.looks(ask).await.is_err());
    }
    let mut it = rig.looks(json!({ "monitor": 77 })).await.unwrap();
    it.sees(&rig.screen, 1).await;
    // Far away, and none of it is a place.
    it.tells(Tell::Move {
        x: i32::MIN,
        y: i32::MAX,
    })
    .await;
    it.tells(Tell::Wheel {
        x: i32::MAX,
        y: i32::MIN,
    })
    .await;
    it.tells(Tell::Seen(u64::MAX)).await;
    soon(|| rig.screen.state().acts.contains(&Act::Wheel(20, -20))).await;
    // It is only to look at from now on.
    let settings = "[desktop]\nto = [\"sam\"]\ncontrol = false\n";
    std::fs::write(rig.folder.path().join("worker/settings.toml"), settings).unwrap();
    let why = loop {
        if let Err(why) = it.next(true).await {
            break why;
        }
    };
    assert!(why.contains("settings"), "{why}");
    soon(|| rig.screen.state().bars.is_empty()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn each_who_looks_has_a_bar_of_their_own() {
    let rig = Rig::new("").await;
    let one = rig.looks(json!({})).await.unwrap();
    let _two = rig.looks(json!({})).await.unwrap();
    assert_eq!(rig.screen.state().rows, [0, 1]);
    drop(one);
    soon(|| rig.screen.state().bars.len() == 1).await;
    // The place of the first one is free a moment after its bar is gone.
    sleep(Duration::from_millis(200)).await;
    let _three = rig.looks(json!({})).await.unwrap();
    assert_eq!(rig.screen.state().rows, [0, 1, 0]);
}
