//! The screen of this computer, for whoever its settings give it.
//!
//! Whoever sits there always sees that somebody looks, in a bar at the top of the
//! screen, and can end it there. If that bar cannot be shown, nobody gets to look.
//!
//! Each person who looks has a [program](alone) of their own. It takes a picture only
//! once the ones before were drawn, so nobody is ever shown old ones.

mod alone;
mod tiles;

#[cfg(not(target_os = "linux"))]
mod apart;
#[cfg(debug_assertions)]
pub mod stand_in;
#[cfg(target_os = "linux")]
mod x11;

pub use alone::serve_if_asked;
pub use tiles::{Eye, Picture, Told};

use crate::{Asked, Gives, Result};
use async_trait::async_trait;
use nbk_link::screen::{AHEAD, Ask, Button, LONGEST_COPY, Monitor, Said, Shape, Tell};
use nbk_link::words::tidy;
use nbk_link::{Piece, Stream};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// How long between two pictures while something happens, and once nothing does.
const FAST: Duration = Duration::from_millis(33);
const CALM: Duration = Duration::from_millis(100);
const IDLE: Duration = Duration::from_millis(300);
/// After how long without a change it is calm, and idle.
const TO_CALM: Duration = Duration::from_secs(1);
const TO_IDLE: Duration = Duration::from_secs(10);
/// How often to look at the clipboard, and at which screens there are.
const SELDOM: Duration = Duration::from_secs(1);
/// How long the clipboard may take to say for the first time what is in it.
const FIRST_WORD: Duration = Duration::from_secs(4);
/// How long nobody gets the screen after whoever sits there ended it.
const PEACE: Duration = Duration::from_secs(60);
const ENDED_IT: &str = "whoever sits at that computer ended it";
/// How long a picture may take there before the next one is rougher.
const SLOW: Duration = Duration::from_millis(450);
const QUICK: Duration = Duration::from_millis(180);
/// The quality of what is not sharp yet, at worst and at best.
const WORST: u8 = 35;
const BEST: u8 = 80;

/// Something that is done with a mouse or a keyboard. Places are dots of one screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// The mouse goes there.
    Move(i32, i32),
    /// A button goes down or up.
    Button(Button, bool),
    /// The wheel turns so many steps to the right and down.
    Wheel(i32, i32),
    /// A key goes down or up, by the name that browsers have for it.
    Key(String, bool),
    /// A text is typed.
    Text(String),
}

/// What the system lets us do with its screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct May {
    /// Whether the mouse and the keyboard can be used.
    pub act: bool,
    /// What is missing, in words for whoever looks.
    pub lacks: Option<String>,
}

/// All screens of a computer, for one person who looks.
pub trait Screen {
    /// What the system allows, for somebody who may use it or only look.
    fn may(&mut self, _control: bool) -> May {
        May {
            act: true,
            lacks: None,
        }
    }
    /// Every screen there is right now.
    fn monitors(&mut self) -> Result<Vec<Monitor>>;
    /// What one of them shows.
    fn picture(&mut self, monitor: usize) -> Result<Picture>;
    /// Where the pointer is on it.
    fn pointer(&mut self, monitor: usize) -> Option<(i32, i32)>;
    /// What the pointer looks like, if it is not what it was the last time.
    fn shape(&mut self) -> Option<Option<Shape>>;
    /// Does something on it.
    fn act(&mut self, monitor: usize, act: &Act) -> Result<()>;
    /// The text in the clipboard.
    fn copied(&mut self) -> Option<String>;
    /// Puts a text into it.
    fn copy(&mut self, text: &str) -> Result<()>;
}

/// The bar that says that somebody looks. When it is dropped, it is gone.
pub trait Bar {
    /// Whether whoever sits there wants it to end. An error if it cannot be seen any
    /// more.
    fn ended(&mut self) -> Result<bool>;
}

/// Where screens come from.
pub trait Screens: Send + Sync {
    /// Opens all of them.
    fn open(&self) -> Result<Box<dyn Screen>>;
    /// Shows whoever sits there a line, and a way to end it. The row is how many are
    /// above it, one for each person who looks.
    fn bar(&self, text: &str, row: usize) -> Result<Box<dyn Bar>>;
}

/// The ones of this computer.
struct Own;

impl Screens for Own {
    #[cfg(target_os = "linux")]
    fn open(&self) -> Result<Box<dyn Screen>> {
        Ok(Box::new(x11::Desk::open()?))
    }

    #[cfg(target_os = "linux")]
    fn bar(&self, text: &str, row: usize) -> Result<Box<dyn Bar>> {
        Ok(Box::new(x11::Line::show(text, row)?))
    }

    #[cfg(not(target_os = "linux"))]
    fn open(&self) -> Result<Box<dyn Screen>> {
        Ok(Box::new(apart::Desk::open()?))
    }

    #[cfg(not(target_os = "linux"))]
    fn bar(&self, text: &str, row: usize) -> Result<Box<dyn Bar>> {
        Ok(Box::new(apart::Line::show(text, row)?))
    }
}

/// Gives the screen.
pub struct Desktop {
    place: Place,
    /// When whoever sits there last ended it.
    ended: Arc<Mutex<Option<Instant>>>,
    rows: Arc<Mutex<BTreeSet<usize>>>,
}

/// The place of somebody's bar, so that none is behind another.
struct Row(Arc<Mutex<BTreeSet<usize>>>, usize);

impl Row {
    fn free(rows: &Arc<Mutex<BTreeSet<usize>>>) -> Self {
        let mut all = rows.lock().unwrap_or_else(PoisonError::into_inner);
        let row = (0..).find(|row| !all.contains(row)).unwrap_or_default();
        all.insert(row);
        Self(rows.clone(), row)
    }
}

impl Drop for Row {
    fn drop(&mut self) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(&self.1);
    }
}

/// Where somebody's look happens.
#[derive(Clone)]
enum Place {
    /// In this program, started once more for each of them.
    Alone(PathBuf),
    /// In a thread, with these screens.
    Here(Arc<dyn Screens>),
}

/// What a look begins with.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Begin {
    /// What the bar says, and how many are above it.
    line: String,
    row: usize,
    control: bool,
    clipboard: bool,
    still: bool,
    monitor: usize,
}

impl Desktop {
    /// The screens of this computer. The program is one that calls [`serve_if_asked`]
    /// first of all.
    pub fn open(program: PathBuf) -> Self {
        Self {
            place: Place::Alone(program),
            ended: Arc::default(),
            rows: Arc::default(),
        }
    }

    /// Other screens, in this program.
    pub fn with(screens: Arc<dyn Screens>) -> Self {
        Self {
            place: Place::Here(screens),
            ended: Arc::default(),
            rows: Arc::default(),
        }
    }
}

/// Looks until it is over. Gives why, if somebody or something here ended it.
fn look(
    screens: &dyn Screens,
    begin: Begin,
    told: &Receiver<Tell>,
    out: &mpsc::Sender<Out>,
) -> Option<String> {
    let open = || {
        // First, so that there is no moment in which nobody knows.
        let bar = screens.bar(&begin.line, begin.row)?;
        let mut screen = screens.open()?;
        let monitors = screen.monitors()?;
        if monitors.is_empty() {
            return Err("this computer has no screen".to_owned());
        }
        let may = screen.may(begin.control);
        Ok(Look {
            screen,
            bar,
            control: begin.control && may.act,
            lacks: may.lacks,
            clipboard: begin.clipboard && may.act,
            still: begin.still,
            wanted: false,
            monitor: begin.monitor.min(monitors.len() - 1),
            monitors,
            eye: Eye::default(),
            away: VecDeque::new(),
            number: 0,
            quality: 60,
            busy: Instant::now(),
            pointer: None,
            copied: None,
            since: Instant::now(),
            keys: BTreeSet::new(),
            buttons: vec![],
            out: out.clone(),
        })
    };
    match open() {
        Ok(look) => {
            look.send(Out::Note(look.open())).ok()?;
            look.run(told)
        }
        Err(why) => {
            let _ = out.blocking_send(Out::Over(why.clone()));
            Some(why)
        }
    }
}

/// What the thread sends to whoever looks.
enum Out {
    Note(Said),
    Picture(Said, Vec<u8>),
    /// It is over, and why.
    Over(String),
}

/// One person who looks.
struct Look {
    screen: Box<dyn Screen>,
    bar: Box<dyn Bar>,
    control: bool,
    lacks: Option<String>,
    clipboard: bool,
    /// Whether pictures only go when they are asked for, and one is.
    still: bool,
    wanted: bool,
    monitors: Vec<Monitor>,
    monitor: usize,
    eye: Eye,
    /// Each picture on its way, with when it was sent.
    away: VecDeque<(u64, Instant)>,
    number: u64,
    quality: u8,
    /// When something last changed, or was done.
    busy: Instant,
    pointer: Option<(i32, i32)>,
    /// What was in the clipboard, so that only something new is told, and since when that
    /// is watched.
    copied: Option<String>,
    since: Instant,
    /// What is held down.
    keys: BTreeSet<String>,
    buttons: Vec<Button>,
    out: mpsc::Sender<Out>,
}

/// They are gone.
struct Gone;

impl Look {
    fn send(&self, out: Out) -> std::result::Result<(), Gone> {
        self.out.blocking_send(out).map_err(|_| Gone)
    }

    fn open(&self) -> Said {
        Said::Open {
            monitors: self.monitors.clone(),
            monitor: self.monitor,
            control: self.control,
            clipboard: self.clipboard,
            system: std::env::consts::OS.to_owned(),
            lacks: self.lacks.clone(),
        }
    }

    /// Does it until it is over. Gives why, if somebody or something here ended it.
    fn run(mut self, told: &Receiver<Tell>) -> Option<String> {
        let why = match self.go_on(told) {
            Ok(why) => Some(why),
            // They left just when somebody pressed the button. It counts.
            Err(Gone) => matches!(self.bar.ended(), Ok(true)).then(|| ENDED_IT.to_owned()),
        };
        // Whatever they held down would go on, and nobody there would know why.
        self.release();
        if let Some(why) = &why {
            let _ = self.send(Out::Over(why.clone()));
        }
        why
    }

    fn go_on(&mut self, told: &Receiver<Tell>) -> std::result::Result<String, Gone> {
        let mut seldom = Instant::now();
        // Not what was copied before they came. It could be a password.
        self.copied = self.screen.copied();
        self.since = Instant::now();
        loop {
            let pace = match self.busy.elapsed() {
                _ if self.eye.is_rough() => CALM,
                since if since < TO_CALM => FAST,
                since if since < TO_IDLE => CALM,
                _ => IDLE,
            };
            let next = Instant::now() + pace;
            loop {
                let left = next.saturating_duration_since(Instant::now());
                match told.recv_timeout(left) {
                    Ok(tell) => {
                        if let Err(why) = self.hear(tell) {
                            return Ok(why);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return Err(Gone),
                }
                // Something was done, and they want to see what became of it.
                if self.busy.elapsed() < FAST && left > FAST {
                    break;
                }
            }
            match self.bar.ended() {
                Ok(false) => {}
                Ok(true) => return Ok(ENDED_IT.into()),
                Err(why) => return Ok(why),
            }
            if seldom.elapsed() > SELDOM {
                seldom = Instant::now();
                if let Err(why) = self.look_seldom()? {
                    return Ok(why);
                }
            }
            if let Err(why) = self.show()? {
                return Ok(why);
            }
        }
    }

    fn look_seldom(&mut self) -> std::result::Result<Result<()>, Gone> {
        let now = match self.screen.monitors() {
            Ok(now) if now.is_empty() => return Ok(Err("there is no screen any more".into())),
            Ok(now) => now,
            Err(why) => return Ok(Err(why)),
        };
        if now != self.monitors {
            self.monitor = self.monitor.min(now.len() - 1);
            self.monitors = now;
            self.eye.forget();
            self.send(Out::Note(self.open()))?;
        }
        if self.clipboard {
            // Nothing can mean that some other program has it open right now. What was
            // there before is still there then, and nothing new when it is back.
            let new = self
                .screen
                .copied()
                .filter(|now| self.copied.as_ref() != Some(now));
            if let Some(text) = new {
                let from_before = self.copied.is_none() && self.since.elapsed() < FIRST_WORD;
                self.copied = Some(text.clone());
                // Something long stays there, whole, and does not come in half.
                if !from_before && text.len() <= LONGEST_COPY {
                    self.send(Out::Note(Said::Copied(text)))?;
                }
            }
        }
        Ok(Ok(()))
    }

    /// One picture in one piece, if it is asked for.
    fn show_still(&mut self) -> std::result::Result<Result<()>, Gone> {
        if !std::mem::take(&mut self.wanted) {
            return Ok(Ok(()));
        }
        let picture = match self.screen.picture(self.monitor) {
            Ok(picture) => tiles::shrink(&picture),
            Err(why) => return Ok(Err(why)),
        };
        let png = tiles::whole(&picture);
        self.send(Out::Picture(Said::Still(png.len() as u32), png))?;
        Ok(Ok(()))
    }

    fn show(&mut self) -> std::result::Result<Result<()>, Gone> {
        if self.still {
            return self.show_still();
        }
        let pointer = self.screen.pointer(self.monitor);
        if pointer != self.pointer {
            self.pointer = pointer;
            if let Some((x, y)) = pointer {
                self.send(Out::Note(Said::Pointer { x, y }))?;
            }
        }
        if let Some(shape) = self.screen.shape() {
            self.send(Out::Note(Said::Shape(shape)))?;
        }
        if self.away.len() as u64 >= AHEAD {
            return Ok(Ok(()));
        }
        let picture = match self.screen.picture(self.monitor) {
            Ok(picture) => picture,
            Err(why) => return Ok(Err(why)),
        };
        let (width, height) = (picture.width as u32, picture.height as u32);
        let told = self.eye.look(picture, self.quality, Instant::now());
        if told.parts.is_empty() {
            return Ok(Ok(()));
        }
        self.busy = Instant::now();
        self.number += 1;
        self.away.push_back((self.number, Instant::now()));
        let said = Said::Picture {
            number: self.number,
            width,
            height,
            parts: told.parts,
        };
        self.send(Out::Picture(said, told.bytes))?;
        Ok(Ok(()))
    }

    fn hear(&mut self, tell: Tell) -> Result<()> {
        let act = match tell {
            Tell::Seen(number) => {
                while let Some((one, sent)) = self.away.front().copied() {
                    if one > number {
                        break;
                    }
                    self.away.pop_front();
                    match sent.elapsed() {
                        took if took > SLOW => self.quality = (self.quality - 5).max(WORST),
                        took if took < QUICK => self.quality = (self.quality + 2).min(BEST),
                        _ => {}
                    }
                }
                return Ok(());
            }
            Tell::Monitor(monitor) => {
                if monitor < self.monitors.len() {
                    self.release();
                    self.monitor = monitor;
                    self.eye.forget();
                    self.pointer = None;
                }
                self.busy = Instant::now();
                return Ok(());
            }
            Tell::Again {} => {
                self.wanted = true;
                self.eye.forget();
                return Ok(());
            }
            // Everything below changes something on that computer.
            _ if !self.control => return Ok(()),
            Tell::Copied(text) => {
                if self.clipboard && text.len() <= LONGEST_COPY {
                    // It is not told back to them.
                    self.copied = Some(text.clone());
                    self.screen.copy(&text)?;
                }
                return Ok(());
            }
            Tell::Release {} => {
                self.release();
                return Ok(());
            }
            Tell::Move { x, y } => Act::Move(x, y),
            Tell::Wheel { x, y } => Act::Wheel(x.clamp(-20, 20), y.clamp(-20, 20)),
            Tell::Button { button, down } => {
                self.buttons.retain(|one| *one != button);
                if down {
                    self.buttons.push(button);
                }
                Act::Button(button, down)
            }
            Tell::Key { key, down } => {
                match down {
                    true => self.keys.insert(key.clone()),
                    false => self.keys.remove(&key),
                };
                Act::Key(key, down)
            }
            Tell::Text(text) => Act::Text(text),
        };
        self.busy = Instant::now();
        self.screen.act(self.monitor, &act)
    }

    fn release(&mut self) {
        for key in std::mem::take(&mut self.keys) {
            let _ = self.screen.act(self.monitor, &Act::Key(key, false));
        }
        for button in std::mem::take(&mut self.buttons) {
            let _ = self.screen.act(self.monitor, &Act::Button(button, false));
        }
    }
}

#[async_trait]
impl Gives for Desktop {
    async fn give(&self, asked: Asked, stream: &mut Stream) -> Result<()> {
        let ask = serde_json::from_value::<Ask>(asked.open.ask.clone());
        let ask = ask.map_err(|_| "this program does not understand what you want")?;
        let settings = &asked.allowed.settings.desktop;
        let control = settings.control;
        let clipboard = control && settings.clipboard && !ask.still;
        let last = *self.ended.lock().unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|last| last.elapsed() < PEACE) {
            return Err(format!("{ENDED_IT} a moment ago"));
        }
        // Everybody chooses their own name, and nobody has the handle of somebody else.
        let handle = tidy(&asked.open.who.handle);
        let who = match &*tidy(&asked.open.who.name) {
            "" => handle,
            name if name.eq_ignore_ascii_case(&handle) => name.to_owned(),
            name => {
                let name: String = name.chars().take(40).collect();
                format!("{name} ({handle})")
            }
        };
        let does = if control { "controls" } else { "sees" };
        let row = Row::free(&self.rows);
        let begin = Begin {
            row: row.1,
            line: format!("{who} {does} this screen, over node.black"),
            control,
            clipboard,
            still: ask.still,
            monitor: ask.monitor,
        };

        let (to, told) = channel::<Tell>();
        let (out, mut from) = mpsc::channel(1);
        let (place, ended) = (self.place.clone(), self.ended.clone());
        std::thread::spawn(move || {
            let _row = row;
            let why = match place {
                Place::Alone(program) => alone::look_alone(&program, &begin, told, &out),
                Place::Here(screens) => look(&*screens, begin, &told, &out),
            };
            // Also if they hung up in the same moment.
            note(&ended, why.as_deref());
        });
        let done = pass_on(stream, to, &mut from).await;
        // Before they hear of it, because an app that tries again at once is quick.
        note(&self.ended, done.as_ref().err().map(String::as_str));
        done
    }
}

/// From now on nobody gets the screen for a while, if whoever sits there ended it.
fn note(ended: &Mutex<Option<Instant>>, why: Option<&str>) {
    if why == Some(ENDED_IT) {
        let mut ended = ended.lock().unwrap_or_else(PoisonError::into_inner);
        *ended = Some(Instant::now());
    }
}

/// Between the line and the thread, until one of them is over.
async fn pass_on(
    stream: &mut Stream,
    to: Sender<Tell>,
    from: &mut mpsc::Receiver<Out>,
) -> Result<()> {
    let Stream { out, into } = stream;
    let there = async {
        loop {
            match into.next().await {
                Ok(Piece::Note(note)) => {
                    // A newer app may tell more than we know.
                    let Ok(tell) = serde_json::from_value(note) else {
                        continue;
                    };
                    if to.send(tell).is_err() {
                        // The other direction says why.
                        return std::future::pending().await;
                    }
                }
                Ok(Piece::Bytes(_)) => {}
                Ok(Piece::End) => {
                    into.stopped().await;
                    return Ok(());
                }
                Err(_) => return Ok(()),
            }
        }
    };
    let back = async {
        while let Some(next) = from.recv().await {
            let sent = match next {
                Out::Note(said) => out.note(&said).await,
                Out::Picture(said, bytes) => match out.note(&said).await {
                    Ok(()) => out.send(&bytes).await,
                    gone => gone,
                },
                Out::Over(why) => return Err(why),
            };
            if sent.is_err() {
                return Ok(());
            }
        }
        Ok(())
    };
    tokio::select! {
        done = there => done,
        done = back => done,
    }
}

/// What a library has to say, in one line.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn words(e: impl std::fmt::Display) -> String {
    format!("the screen of this computer: {e}")
}

#[cfg(test)]
mod tests;
