//! The files of this computer, for whoever its settings give them.
//!
//! Only the folders in the settings can be reached, by a way that nobody can change
//! while it is walked, see `walk.rs`. A new file is whole or not there: its bytes go
//! into one beside it, which takes its place once all of them are on the disk. If the
//! line breaks before that, the next try goes on where this one ended.

mod names;
mod walk;

use crate::{Asked, Gives, Log, Result};
use async_trait::async_trait;
use cap_fs_ext::{FollowSymlinks, MetadataExt as _, OpenOptionsFollowExt as _};
use cap_std::fs::{Dir, Metadata, OpenOptions};
use nbk_link::files::{Ask, Do, Said, Thing, What, Why};
use nbk_link::{In, Out, Piece, Stream, link};
use std::ffi::{OsStr, OsString};
use std::io::SeekFrom;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _, AsyncWriteExt as _};
use walk::{Last, Not, Reach, Spot, missing, not};

/// How many things one answer has at most.
const PAGE: usize = 1000;
/// How long a note with things in it may get, as JSON. The line allows some more.
const NOTE: usize = link::NOTE * 2 / 3;
/// How long what is left of a broken upload stays.
const LEFT: Duration = Duration::from_secs(24 * 60 * 60);
/// What such a file has in its name, before the ID of the upload.
const PART: &str = ".nbk-";
/// How long such an ID can be.
const ID: std::ops::RangeInclusive<usize> = 8..=64;

/// Puts something into a trash. The path has no links in it.
pub type Trash = Arc<dyn Fn(&Path) -> Result<()> + Send + Sync>;

/// Gives files.
pub struct Files {
    trash: Trash,
}

impl Default for Files {
    fn default() -> Self {
        Self {
            trash: Arc::new(to_trash),
        }
    }
}

impl Files {
    /// The same with another trash than the one of this system, for tests.
    pub fn with_trash(trash: Trash) -> Self {
        Self { trash }
    }
}

fn to_trash(path: &Path) -> Result<()> {
    #[cfg_attr(not(target_os = "macos"), expect(unused_mut))]
    let mut trash = trash::TrashContext::new();
    // Without asking Finder, which would ask whoever sits there.
    #[cfg(target_os = "macos")]
    trash::macos::TrashContextExtMacos::set_delete_method(
        &mut trash,
        trash::macos::DeleteMethod::NsFileManager,
    );
    trash.delete(path).map_err(|e| match e {
        trash::Error::Os { description, .. } | trash::Error::Unknown { description } => description,
        e => e.to_string(),
    })
}

type Answer<T> = std::result::Result<T, Not>;

fn is_id(id: &str) -> bool {
    let fine = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    ID.contains(&id.len()) && id.bytes().all(fine)
}

/// What the unfinished contents of a file are called, next to it.
fn part_of(name: &OsStr, id: &str) -> OsString {
    // Not longer than a name may be, and never in the middle of a letter.
    let short: String = name.to_string_lossy().chars().take(40).collect();
    format!(".{short}{PART}{id}").into()
}

fn is_part(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    let id = name.rsplit_once(PART).map(|(_, id)| id);
    name.starts_with('.') && id.is_some_and(is_id)
}

fn changed(meta: &Metadata) -> Option<Duration> {
    let at = meta.modified().ok()?.into_std();
    at.duration_since(UNIX_EPOCH).ok()
}

fn mark(meta: &Metadata) -> String {
    let at = changed(meta).unwrap_or_default().as_nanos();
    format!("{:x}-{:x}-{at:x}", meta.ino(), meta.len())
}

/// How something is shown.
fn thing(path: String, meta: Option<&Metadata>, link: bool, change: bool) -> Thing {
    let what = match meta {
        Some(meta) if meta.is_dir() => What::Folder,
        Some(meta) if meta.is_file() => What::File,
        _ => What::Other,
    };
    let meta = meta.filter(|_| what != What::Other);
    Thing {
        path,
        what,
        link,
        bytes: meta.filter(|_| what == What::File).map(Metadata::len),
        changed: meta
            .and_then(changed)
            .and_then(|at| at.as_millis().try_into().ok()),
        mark: meta.map(mark).unwrap_or_default(),
        change,
    }
}

/// A file to read, and nothing else. A pipe or a device could wait for ever, or do
/// something just because it was opened.
fn open(dir: &Dir, name: &OsStr) -> Answer<(cap_std::fs::File, Metadata)> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    cap_std::fs::OpenOptionsExt::custom_flags(
        &mut options,
        rustix::fs::OFlags::NONBLOCK.bits() as i32,
    );
    let file = dir.open_with(name, &options).map_err(|e| not(&e))?;
    // Of what was opened, and not of what has that name by now.
    let meta = file.metadata().map_err(|e| not(&e))?;
    match meta.is_file() {
        true => Ok((file, meta)),
        false => Err((Why::Other, "that is no file with contents".into())),
    }
}

/// Gives something a name that nothing has.
#[cfg(any(target_os = "linux", target_vendor = "apple"))]
fn rename_new(from: &Dir, old: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
    use rustix::fs::{RenameFlags, renameat_with};
    match renameat_with(from, old, to, new, RenameFlags::NOREPLACE) {
        // Some disks cannot promise that.
        Err(rustix::io::Errno::INVAL | rustix::io::Errno::NOTSUP | rustix::io::Errno::NOSYS) => {
            rename_free(from, old, to, new)
        }
        done => Ok(done?),
    }
}

#[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
use rename_free as rename_new;

fn rename_free(from: &Dir, old: &OsStr, to: &Dir, new: &OsStr) -> std::io::Result<()> {
    match to.symlink_metadata(new) {
        Ok(_) => Err(std::io::ErrorKind::AlreadyExists.into()),
        Err(_) => from.rename(old, to, new),
    }
}

/// Makes sure that a new name is on the disk as well.
fn settle(dir: &Dir) {
    if let Ok(dir) = dir.try_clone() {
        let _ = dir.into_std_file().sync_all();
    }
}

fn names_in(dir: &Dir) -> Answer<Vec<(OsString, String)>> {
    let now = SystemTime::now();
    let mut out = Vec::new();
    for entry in dir.entries().map_err(|e| not(&e))? {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        if is_part(&name) {
            let old = entry.metadata().ok().and_then(|meta| {
                let since = now.duration_since(meta.modified().ok()?.into_std());
                since.ok()
            });
            if old.is_some_and(|old| old > LEFT) {
                let _ = dir.remove_file(&name);
            }
            continue;
        }
        let text = names::write(&name);
        out.push((name, text));
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(out)
}

fn list(reach: &Reach, at: &str, after: Option<&str>, limit: usize) -> Answer<Vec<Thing>> {
    let limit = limit.clamp(1, PAGE);
    if at.is_empty() {
        let mut out = Vec::new();
        for given in &reach.given {
            // One that went away is not there, and the others are.
            let Ok(spot) = reach.find(&given.name, Last::Follow) else {
                continue;
            };
            let meta = spot.meta.as_ref();
            out.push(thing(given.name.clone(), meta, false, given.change));
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out.retain(|one| after.is_none_or(|after| *one.path > *after));
        out.truncate(limit);
        return Ok(out);
    }
    let spot = reach.find(at, Last::Follow)?;
    if spot.name.is_some() {
        return Err(missing());
    }
    let names = names_in(spot.dir())?;
    let names = names
        .into_iter()
        .filter(|(_, text)| after.is_none_or(|after| **text > *after));
    let mut out = Vec::new();
    for (name, text) in names {
        if out.len() == limit {
            break;
        }
        // It may be gone since a moment ago.
        let Ok(meta) = spot.dir().symlink_metadata(&name) else {
            continue;
        };
        if reach.is_ours(&meta) {
            continue;
        }
        let link = meta.is_symlink();
        let meta = match link {
            false => Some(meta),
            true => reach.follow(&spot, &name).ok().and_then(|spot| spot.meta),
        };
        let path = format!("{at}/{text}");
        out.push(thing(path, meta.as_ref(), link, spot.given.change));
    }
    Ok(out)
}

fn get(reach: &Reach, at: &str) -> Answer<Thing> {
    let spot = reach.find(at, Last::Stay)?;
    let meta = spot.meta.as_ref().ok_or_else(missing)?;
    if !meta.is_symlink() {
        return Ok(thing(at.to_owned(), Some(meta), false, spot.given.change));
    }
    let leads = reach.find(at, Last::Follow).ok().and_then(|it| it.meta);
    let change = spot.given.change;
    Ok(thing(at.to_owned(), leads.as_ref(), true, change))
}

/// A spot for something new, which has nothing there and a folder around it.
fn free<'a>(reach: &'a Reach, at: &str) -> Answer<(Spot<'a>, OsString)> {
    let spot = reach.find(at, Last::Stay)?;
    spot.may_change()?;
    let taken = || (Why::Taken, "something is there already".to_owned());
    match (&spot.name, &spot.meta) {
        (Some(name), None) => {
            let name = name.clone();
            Ok((spot, name))
        }
        _ => Err(taken()),
    }
}

fn folder(reach: &Reach, at: &str) -> Answer<Thing> {
    let (spot, name) = free(reach, at)?;
    spot.dir().create_dir(&name).map_err(|e| not(&e))?;
    settle(spot.dir());
    get(reach, at)
}

fn go(reach: &Reach, at: &str, to: &str) -> Answer<Thing> {
    let from = reach.find(at, Last::Stay)?;
    from.may_change()?;
    let (Some(old), Some(meta)) = (&from.name, &from.meta) else {
        let text = "a folder that the settings give stays where it is";
        return Err(match from.meta {
            Some(_) => (Why::Closed, text.into()),
            None => missing(),
        });
    };
    reach.may_go(meta)?;
    let into = reach.find(to, Last::Stay)?;
    into.may_change()?;
    let Some(new) = &into.name else {
        return Err((Why::Taken, "something is there already".into()));
    };
    // On a Mac and on Windows, `Notes` is there already for whoever says `notes`.
    let same = into.meta.as_ref().is_some_and(|there| {
        (there.dev(), there.ino()) == (meta.dev(), meta.ino()) && there.is_dir() == meta.is_dir()
    });
    let done = match (&into.meta, same && old != new) {
        (None, _) => rename_new(from.dir(), old, into.dir(), new),
        (Some(_), true) => from.dir().rename(old, into.dir(), new),
        (Some(_), false) => return Err((Why::Taken, "something is there already".into())),
    };
    done.map_err(|e| match e.kind() {
        std::io::ErrorKind::CrossesDevices => {
            let text = "it is on another disk of that computer. Copy it there instead";
            (Why::Other, text.into())
        }
        _ => not(&e),
    })?;
    settle(from.dir());
    settle(into.dir());
    get(reach, to)
}

fn throw(reach: &Reach, at: &str, trash: &Trash) -> Answer<()> {
    let spot = reach.find(at, Last::Stay)?;
    spot.may_change()?;
    let (Some(_), Some(meta)) = (&spot.name, &spot.meta) else {
        let text = "a folder that the settings give stays where it is";
        return Err(match spot.meta {
            Some(_) => (Why::Closed, text.into()),
            None => missing(),
        });
    };
    reach.may_go(meta)?;
    // The trash of a system only takes a path. This is the real one, without links in
    // it, and it still has to lead to the same thing.
    let real = spot.real();
    let above = real.parent().and_then(|above| above.canonicalize().ok());
    let now = Dir::open_ambient_dir(
        above.as_deref().unwrap_or(&real),
        cap_std::ambient_authority(),
    );
    let there = now.and_then(|dir| dir.symlink_metadata(real.file_name().unwrap_or_default()));
    let same = there.is_ok_and(|it| (it.dev(), it.ino()) == (meta.dev(), meta.ino()));
    if !same || above.as_deref() != real.parent() {
        return Err((Why::Changed, "it was moved a moment ago".into()));
    }
    trash(&real).map_err(|e| {
        (
            Why::Other,
            format!("it cannot go into the trash there: {e}"),
        )
    })
}

/// Does something that waits for the disk.
async fn on_disk<T: Send + 'static>(
    work: impl FnOnce() -> Answer<T> + Send + 'static,
) -> Answer<T> {
    let done = tokio::task::spawn_blocking(work).await;
    done.unwrap_or_else(|_| Err((Why::Other, "this went wrong on the computer".into())))
}

/// The line is gone, and there is nobody to tell.
struct Gone;

type Told<T> = std::result::Result<T, Gone>;

struct Talk<'a> {
    out: &'a Out,
    into: &'a mut In,
    reach: Arc<Reach>,
    trash: Trash,
    /// Writes down what they change, for whoever owns this computer.
    wrote: Box<dyn Fn(&str) + Send + Sync>,
}

impl Talk<'_> {
    async fn say(&self, said: &Said) -> Told<()> {
        self.out.note(said).await.map_err(|_| Gone)
    }

    async fn no(&self, (why, text): Not) -> Told<()> {
        let text = nbk_link::words::tidy(&text);
        self.say(&Said::No { why, text }).await
    }

    /// The same for a change.
    async fn changed(&self, what: String, done: Answer<Thing>) -> Told<()> {
        if done.is_ok() {
            (self.wrote)(&what);
        }
        self.one(done).await
    }

    async fn one(&self, done: Answer<Thing>) -> Told<()> {
        match done {
            Ok(thing) => self.say(&Said::One(thing)).await,
            Err(no) => self.no(no).await,
        }
    }

    async fn answers(&mut self, asked: Do) -> Told<()> {
        let reach = self.reach.clone();
        match asked {
            Do::List { at, after, limit } => {
                let found = on_disk(move || list(&reach, &at, after.as_deref(), limit)).await;
                let things = match found {
                    Ok(things) => things,
                    Err(no) => return self.no(no).await,
                };
                let (mut some, mut long) = (Vec::new(), 0);
                for thing in things {
                    // Signs that JSON writes with six are the worst there is.
                    long += thing.path.len() * 6 + 200;
                    some.push(thing);
                    if long > NOTE / 2 {
                        self.say(&Said::Things(std::mem::take(&mut some))).await?;
                        long = 0;
                    }
                }
                if !some.is_empty() {
                    self.say(&Said::Things(some)).await?;
                }
                self.say(&Said::Done {}).await
            }
            Do::Get { at } => self.one(on_disk(move || get(&reach, &at)).await).await,
            Do::Folder { at } => {
                let what = format!("made the folder {at}");
                let done = on_disk(move || folder(&reach, &at)).await;
                self.changed(what, done).await
            }
            Do::Move { at, to } => {
                let what = format!("moved {at} to {to}");
                let done = on_disk(move || go(&reach, &at, &to)).await;
                self.changed(what, done).await
            }
            Do::Trash { at } => {
                let trash = self.trash.clone();
                let what = format!("threw away {at}");
                match on_disk(move || throw(&reach, &at, &trash)).await {
                    Ok(()) => {
                        (self.wrote)(&what);
                        self.say(&Said::Done {}).await
                    }
                    Err(no) => self.no(no).await,
                }
            }
            Do::Read { at, from, to, same } => {
                let opened = on_disk(move || {
                    let spot = reach.find(&at, Last::Follow)?;
                    let name = spot.name.as_ref();
                    let name = name.ok_or((Why::Other, "that is a folder".to_owned()))?;
                    let (file, meta) = open(spot.dir(), name)?;
                    if same.is_some_and(|same| same != mark(&meta)) {
                        return Err((Why::Changed, "it changed in the meantime".into()));
                    }
                    let thing = thing(at, Some(&meta), false, spot.given.change);
                    Ok((file, thing))
                });
                match opened.await {
                    Ok((file, thing)) => self.read(file.into_std(), thing, from, to).await,
                    Err(no) => self.no(no).await,
                }
            }
            Do::Put {
                at,
                id,
                bytes,
                over,
                same,
            } => {
                let put = Put {
                    at,
                    id,
                    bytes,
                    over,
                    same,
                };
                self.put(put).await
            }
        }
    }

    async fn read(
        &self,
        file: std::fs::File,
        thing: Thing,
        from: u64,
        to: Option<u64>,
    ) -> Told<()> {
        let all = thing.bytes.unwrap_or_default();
        self.say(&Said::Head(thing)).await?;
        let to = to.unwrap_or(all).min(all);
        let mut left = to.saturating_sub(from);
        let mut file = tokio::fs::File::from_std(file);
        let shorter = || (Why::Changed, "it changed while it was read".to_owned());
        if file.seek(SeekFrom::Start(from)).await.is_err() {
            return self.no(shorter()).await;
        }
        let mut piece = vec![0; link::ROOM / 4];
        while left > 0 {
            let most = piece.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            match file.read(&mut piece[..most]).await {
                Ok(0) => return self.no(shorter()).await,
                Ok(long) => {
                    self.out.send(&piece[..long]).await.map_err(|_| Gone)?;
                    left -= long as u64;
                }
                Err(e) => return self.no(not(&e)).await,
            }
        }
        self.say(&Said::Done {}).await
    }

    async fn put(&mut self, put: Put) -> Told<()> {
        let put = Arc::new(put);
        let (reach, begins) = (self.reach.clone(), put.clone());
        let begun = on_disk(move || begins.begin(&reach)).await;
        let (file, have) = match begun {
            Ok(begun) => begun,
            Err(no) => return self.no(no).await,
        };
        self.say(&Said::Have(have)).await?;
        let mut file = tokio::fs::File::from_std(file);
        let mut left = put.bytes - have;
        let mut wrong = None;
        while left > 0 {
            match self.into.next().await.map_err(|_| Gone)? {
                Piece::Bytes(bytes) => {
                    let long = bytes.len() as u64;
                    if long > left {
                        // They do not keep to what they said. Nothing after this
                        // could be understood.
                        return Err(Gone);
                    }
                    left -= long;
                    if wrong.is_none() {
                        wrong = file.write_all(&bytes).await.err();
                    }
                }
                Piece::Note(_) | Piece::End => return Err(Gone),
            }
        }
        // They sent all of it before they hear what became of it.
        if let Some(e) = wrong.or(file.flush().await.err()) {
            return self.no(not(&e)).await;
        }
        let (reach, file) = (self.reach.clone(), file.into_std().await);
        let what = format!("wrote {}", put.at);
        let done = on_disk(move || put.end(&reach, &file)).await;
        self.changed(what, done).await
    }
}

/// New contents for a file.
struct Put {
    at: String,
    id: String,
    bytes: u64,
    over: bool,
    same: Option<String>,
}

impl Put {
    /// Where it goes, if it may. A link stands for the file it leads to.
    fn spot<'a>(&self, reach: &'a Reach) -> Answer<(Spot<'a>, OsString)> {
        let spot = reach.find(&self.at, Last::Follow)?;
        spot.may_change()?;
        let taken = |text: &str| Err((Why::Taken, text.to_owned()));
        let Some(name) = spot.name.clone() else {
            return taken("a folder is there");
        };
        match &spot.meta {
            None if self.same.is_some() => return Err(missing()),
            Some(meta) if !meta.is_file() => return taken("something else is there"),
            Some(_) if !self.over => return taken("something is there already"),
            Some(meta) if self.same.as_ref().is_some_and(|same| *same != mark(meta)) => {
                return Err((Why::Changed, "it changed in the meantime".into()));
            }
            _ => {}
        }
        Ok((spot, name))
    }

    fn begin(&self, reach: &Reach) -> Answer<(std::fs::File, u64)> {
        if !is_id(&self.id) {
            return Err((Why::Other, "that is no ID for an upload".into()));
        }
        let (spot, name) = self.spot(reach)?;
        let mut options = OpenOptions::new();
        options.create(true).append(true).read(true);
        options.follow(FollowSymlinks::No);
        #[cfg(unix)]
        cap_std::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let part = part_of(&name, &self.id);
        let file = spot.dir().open_with(&part, &options);
        let file = file.map_err(|e| not(&e))?.into_std();
        // An earlier try that has not noticed yet that nobody is there.
        let busy = |_| (Why::Other, "it is being written already".to_owned());
        file.try_lock().map_err(busy)?;
        let meta = file.metadata().map_err(|e| not(&e))?;
        if !meta.is_file() {
            return Err((Why::Other, "that is no file with contents".into()));
        }
        if meta.len() > self.bytes {
            file.set_len(0).map_err(|e| not(&e))?;
            return Ok((file, 0));
        }
        Ok((file, meta.len()))
    }

    /// All of it is there, and takes its place.
    fn end(&self, reach: &Reach, file: &std::fs::File) -> Answer<Thing> {
        // Once more: much can have happened during a long upload.
        let (spot, name) = self.spot(reach)?;
        let (dir, part) = (spot.dir(), part_of(&name, &self.id));
        #[cfg(unix)]
        {
            use cap_std::fs::PermissionsExt as _;
            use std::os::unix::fs::PermissionsExt as _;
            // As it was, such as a script that can be run. Otherwise as others are.
            let before = spot
                .meta
                .as_ref()
                .map(|meta| meta.permissions().mode() & 0o777);
            let mode = std::fs::Permissions::from_mode(before.unwrap_or(0o644));
            file.set_permissions(mode).map_err(|e| not(&e))?;
        }
        file.sync_all().map_err(|e| not(&e))?;
        let done = match spot.meta {
            Some(_) => dir.rename(&part, dir, &name),
            None => rename_new(dir, &part, dir, &name),
        };
        done.map_err(|e| not(&e))?;
        settle(dir);
        get(reach, &self.at)
    }
}

#[async_trait]
impl Gives for Files {
    async fn give(&self, asked: Asked, stream: &mut Stream) -> Result<()> {
        let ask = serde_json::from_value::<Ask>(asked.open.ask.clone());
        ask.map_err(|_| "this program does not understand what you want")?;
        let settings = asked.allowed.settings.files.clone();
        let (log, open) = (Log::new(&asked.home), asked.open.clone());
        let reach = tokio::task::spawn_blocking(move || Reach::new(&settings, &asked.home));
        let reach = reach.await.map_err(|e| e.to_string())??;
        let mut talk = Talk {
            out: &stream.out,
            into: &mut stream.into,
            reach: Arc::new(reach),
            trash: self.trash.clone(),
            wrote: Box::new(move |what| log.write(&open, what)),
        };
        if talk.say(&Said::Open {}).await.is_err() {
            return Ok(());
        }
        loop {
            let asked = match talk.into.next().await {
                Ok(Piece::Note(note)) => serde_json::from_value::<Do>(note),
                Ok(Piece::Bytes(_)) => return Err("bytes that nobody asked for".into()),
                Ok(Piece::End) | Err(_) => return Ok(()),
            };
            let Ok(asked) = asked else {
                return Err("this program does not understand what you want".into());
            };
            if talk.answers(asked).await.is_err() {
                return Ok(());
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
