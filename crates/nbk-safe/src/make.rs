//! Making a backup: one more state.

use crate::backup::{Backup, Found};
use crate::sealed::{Kind, Name};
use crate::state::{Blobs, Counts, Database, FORMAT, InFolder, It, Lines, State, lines};
use crate::stream::{Stream, Writing};
use crate::{Error, Result};
use nbk_store::{DiskIs, Moment, Storage, Store};
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a piece of a database is: four pages. A small change touches a few
/// pages here and there, and each one brings the whole piece along.
const DATABASE: usize = 16 << 10;
/// How long a piece of any other file is. A blob up to this long is one piece.
const FILE: usize = 1 << 20;

/// Keeps the folder of a node still while it is read, so that no other program
/// writes there meanwhile.
pub trait StillFolders: Sync {
    /// Calls `read` once the folder is still, and lets others write again after
    /// that. An error means that `read` was not called.
    fn while_still(&self, node: &str, read: &mut dyn FnMut()) -> std::result::Result<(), String>;

    /// Names to read after everything else that is beside them, because the rest
    /// points at them. Some programs may write even while it is still, such as
    /// somebody's push to a repository. It adds commits first and moves the branch
    /// last, so whoever reads the branch first finds its commits.
    ///
    /// This counts in that folder and in every folder below it. A repository can
    /// have others in it, and somebody can push to those as well.
    fn copy_last(&self, node: &str) -> Vec<String> {
        let _ = node;
        Vec::new()
    }
}

/// For a store that nobody else has open, so every folder is still.
pub struct NoFolders;

impl StillFolders for NoFolders {
    fn while_still(&self, _: &str, read: &mut dyn FnMut()) -> std::result::Result<(), String> {
        read();
        Ok(())
    }
}

/// What came of making a backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    /// The newest state. It is the one from before if nothing changed since.
    pub state: Found,
    /// Whether that is a new one.
    pub new: bool,
    /// How many bytes had to be written.
    pub written: u64,
    /// What is wrong with the organization itself, in words. The rest is in the
    /// backup all the same.
    pub troubles: Vec<String>,
}

/// The last state, for what cannot be read any more. Only looked at if that
/// happens.
struct Old {
    state: Option<State>,
    databases: OnceCell<HashMap<String, Stream>>,
    folders: OnceCell<Vec<InFolder>>,
}

impl Old {
    fn new(state: Option<State>) -> Self {
        Self {
            state,
            databases: OnceCell::new(),
            folders: OnceCell::new(),
        }
    }

    fn databases(&self, backup: &Backup) -> Result<&HashMap<String, Stream>> {
        if self.databases.get().is_none() {
            let list = match &self.state {
                Some(state) => tolerate(lines::<Database>(backup, &state.databases))?,
                None => Vec::new(),
            };
            let list = list.into_iter().map(|db| (db.name, db.stream));
            let _ = self.databases.set(list.collect());
        }
        Ok(self.databases.get_or_init(HashMap::new))
    }

    fn folder(&self, backup: &Backup, node: &str) -> Result<Vec<InFolder>> {
        if self.folders.get().is_none() {
            let list = match &self.state {
                Some(state) => tolerate(lines::<InFolder>(backup, &state.folders))?,
                None => Vec::new(),
            };
            let _ = self.folders.set(list);
        }
        let all = self.folders.get_or_init(Vec::new).iter();
        Ok(all.filter(|line| line.node == node).cloned().collect())
    }
}

/// A list that is damaged is no help, and no reason to stop either.
fn tolerate<T>(list: Result<Vec<T>>) -> Result<Vec<T>> {
    match list {
        Err(e) if e.is_about_one_thing() => Ok(Vec::new()),
        list => list,
    }
}

/// A state on its way.
struct Making<'a> {
    moment: Moment<'a>,
    stop: &'a AtomicBool,
    counts: Counts,
    /// What is not in this state, or only as it was before, in words.
    troubles: Vec<String>,
    /// What is wrong and is no fault of this state, because it has all of it.
    made_good: Vec<String>,
    /// Files with their marks, for next time.
    files: Vec<(String, String, Stream)>,
}

impl Backup {
    /// Copies everything that is new, and adds a state. People go on working. `now`
    /// is the time in milliseconds since 1970.
    ///
    /// If this fails or the program dies, the states from before are as good as they
    /// were, and next time it goes on with what was copied already.
    pub fn make(
        &mut self,
        store: &Store,
        folders: &dyn StillFolders,
        now: i64,
        stop: &AtomicBool,
    ) -> Result<Made> {
        self.compare()?;
        self.written = 0;
        let before = self.last_good()?;
        let moment = store.moment()?;
        let last_change = moment.last_change();
        let mut making = Making {
            moment,
            stop,
            counts: Counts::default(),
            troubles: Vec::new(),
            made_good: Vec::new(),
            files: Vec::new(),
        };
        if self.doubt {
            self.cache.set_files(&[])?;
        }
        for (pack, why) in &self.broken {
            making.made_good.push(format!(
                "A part of the backup itself is damaged. What was in it is copied again, as far \
                 as it is still here. ({pack}: {why})"
            ));
        }
        let old = Old::new(before.as_ref().map(|(_, state)| state.clone()));
        // First what every blob is needed for, and the blobs after the databases: a
        // blob is there before anything mentions it.
        let mentioned = making.moment.mentioned()?;
        let databases = self.databases(&mut making, &old)?;
        let blobs = self.blobs(&mut making, mentioned)?;
        let folders = self.folders(&mut making, folders, &old)?;
        // If the disk went away on the way, much of this only looks as if it was
        // damaged or gone.
        let why = match store.disk() {
            DiskIs::There => None,
            DiskIs::Gone { why } => Some(why),
            DiskIs::Back => Some("it is back by now, and has to be opened again".into()),
        };
        if let Some(why) = why {
            let why = format!("the disk with the organization went away: {why}");
            return Err(Error::Refused(why));
        }
        let Making {
            moment,
            counts,
            troubles: lacks,
            made_good: mut troubles,
            files,
            ..
        } = making;
        drop(moment);
        troubles.extend(lacks.iter().cloned());
        let mut state = State {
            format: FORMAT,
            at: now,
            made_by: env!("CARGO_PKG_VERSION").into(),
            last_change,
            databases,
            blobs,
            folders,
            counts,
            troubles: lacks,
        };
        if let Some((found, before)) = before {
            let same = State {
                at: before.at,
                made_by: before.made_by.clone(),
                ..state.clone()
            };
            if same == before && self.broken.is_empty() {
                self.flush()?;
                self.cache.set_files(&files)?;
                return Ok(Made {
                    state: found,
                    new: false,
                    written: self.written,
                    troubles,
                });
            }
            // If the clock was set back, this one is still the newest.
            state.at = state.at.max(before.at + 1);
        }
        let found = self.write_state(&state)?;
        // Only now. If a state is missing, nothing may count as copied because of it.
        self.cache.set_files(&files)?;
        for (pack, _) in std::mem::take(&mut self.broken) {
            self.cache.set_broken(&pack)?;
        }
        self.doubt = false;
        Ok(Made {
            state: found,
            new: true,
            written: self.written,
            troubles,
        })
    }

    /// The newest state that can be read.
    pub(crate) fn last_good(&self) -> Result<Option<(Found, State)>> {
        for found in self.states()? {
            match self.state(&found.name) {
                Ok(state) => return Ok(Some((found, state))),
                Err(e) if e.is_about_one_thing() => {}
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    fn databases(&mut self, making: &mut Making<'_>, old: &Old) -> Result<Stream> {
        let mut list = Vec::new();
        for db in making.moment.databases()? {
            making.go_on()?;
            let mark = db.mark.unwrap_or_default();
            let same = match mark.is_empty() {
                true => None,
                false => self.cache.unchanged(&db.name, &mark)?,
            };
            let stream = match same {
                Some(stream) if self.has_all(&stream)? => Ok(stream),
                _ => self.database(making, &db.name),
            };
            let stream = match stream {
                Ok(stream) => {
                    if !mark.is_empty() {
                        making.files.push((db.name.clone(), mark, stream.clone()));
                    }
                    stream
                }
                // Somebody was only about to put something in it, and never had before.
                Err(Error::Store(nbk_store::Error::Missing { .. }))
                    if !db.expected && !old.databases(self)?.contains_key(&db.name) =>
                {
                    continue;
                }
                Err(Error::Store(e)) if db.name != "org.db" => {
                    // One damaged calendar does not keep everything else from being
                    // safe. What was good last time stays in the backup.
                    let kept = old.databases(self)?.get(&db.name);
                    let rest = match kept {
                        Some(_) => "The backup keeps it as it was before.",
                        None => "No backup has it.",
                    };
                    making.troubles.push(format!("{}: {e}. {rest}", db.name));
                    match kept {
                        Some(stream) => stream.clone(),
                        None => continue,
                    }
                }
                Err(e) => return Err(e),
            };
            making.counts.databases += 1;
            making.counts.bytes += stream.bytes;
            let name = db.name;
            list.push(Database { name, stream });
        }
        list.sort_by(|a, b| a.name.cmp(&b.name));
        let mut lines = Lines::new();
        for db in &list {
            lines.add(self, &db.name, db)?;
        }
        lines.finish(self)
    }

    fn database(&mut self, making: &Making<'_>, name: &str) -> Result<Stream> {
        making.moment.check_database(name)?;
        let mut writing = Writing::new(DATABASE);
        // The store only knows its own errors, so one of ours waits outside.
        let mut wrong = None;
        let read = making.moment.read_database(name, &mut |page| {
            let went = making.go_on().and_then(|()| writing.write(self, page));
            went.map_err(|e| {
                wrong = Some(e);
                nbk_store::Error::Interrupted
            })
        });
        match (read, wrong) {
            (_, Some(wrong)) => Err(wrong),
            (Err(e), None) => Err(e.into()),
            (Ok(()), None) => writing.finish(self),
        }
    }

    /// Whether a blob is there with every piece of it.
    fn is_whole(&self, name: Name) -> Result<bool> {
        let (kind, bytes) = match self.any_piece(name) {
            Err(e) if e.is_about_one_thing() => return Ok(false),
            found => found?,
        };
        if kind != Kind::LongBlob {
            return Ok(true);
        }
        let mut whole = true;
        let walked = self.long_blob(&bytes)?.walk(self, &mut |name, _| {
            whole &= self.has(name)?;
            Ok(whole)
        });
        match walked {
            Err(e) if e.is_about_one_thing() => Ok(false),
            walked => walked.map(|()| whole),
        }
    }

    /// Whether the pieces a stream begins with are there. If they are, so is all of
    /// it: it was in the last state, and that one is still there.
    fn has_all(&self, stream: &Stream) -> Result<bool> {
        for name in &stream.pieces {
            if !self.has(*name)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn blobs(&mut self, making: &mut Making<'_>, mentioned: Vec<[u8; 32]>) -> Result<Stream> {
        let mut list = Blobs::new();
        let mut mentioned = mentioned.into_iter().peekable();
        let (mut saved, mut lost) = (0, 0);
        for start in 0..=255 {
            let here = making.moment.blobs(start)?;
            let mut here = here.into_iter().peekable();
            loop {
                making.go_on()?;
                // Both are sorted, so this goes through them side by side.
                let wanted = mentioned.next_if(|blob| {
                    blob[0] == start && here.peek().is_none_or(|here| blob <= here)
                });
                let on_disk = match wanted {
                    Some(wanted) => here.next_if_eq(&wanted),
                    None => here.next(),
                };
                let Some(blob) = wanted.or(on_disk) else {
                    break;
                };
                let name = self.seals.name(Kind::Blob, &blob);
                let known = self.has(name)? && (!self.doubt || self.is_whole(name)?);
                if on_disk.is_none() {
                    // Something mentions it, and it is gone.
                    if !known {
                        lost += 1;
                        continue;
                    }
                    saved += 1;
                } else if !known {
                    match self.blob(&making.moment, blob, name) {
                        Err(Error::Store(e)) => {
                            making.troubles.push(format!("a file is damaged: {e}"));
                            continue;
                        }
                        kept => kept?,
                    }
                }
                making.counts.blobs += 1;
                list.add(self, blob)?;
            }
        }
        if saved > 0 {
            making.made_good.push(match saved {
                1 => "1 file is missing here, and is safe in the backup".into(),
                _ => format!("{saved} files are missing here, and are safe in the backup"),
            });
        }
        if lost > 0 {
            making.troubles.push(match lost {
                1 => "1 file is missing here, and no backup has it".into(),
                _ => format!("{lost} files are missing here, and no backup has them"),
            });
        }
        list.finish(self)
    }

    fn blob(&mut self, moment: &Moment<'_>, blob: [u8; 32], name: Name) -> Result<()> {
        let mut from = moment.read_blob(blob)?;
        let mut start = Vec::new();
        // The hash is compared at the end, and what is damaged gives an error there.
        let wrong = |e: std::io::Error| {
            let (file, why) = (crate::sealed::hex(&blob), e.to_string());
            Error::Store(nbk_store::Error::Damaged { file, why })
        };
        let long = (&mut from).take(FILE as u64 + 1).read_to_end(&mut start);
        if long.map_err(wrong)? <= FILE {
            return self.keep_as(name, Kind::Blob, &start);
        }
        let mut writing = Writing::new(FILE);
        writing.write(self, &start)?;
        drop(start);
        let mut buffer = vec![0; FILE];
        loop {
            match from.read(&mut buffer) {
                Ok(0) => break,
                Ok(some) => writing.write(self, &buffer[..some])?,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(wrong(e)),
            }
        }
        let stream = writing.finish(self)?;
        let text = serde_json::to_vec(&stream).unwrap_or_default();
        self.keep_as(name, Kind::LongBlob, &text)
    }

    fn folders(
        &mut self,
        making: &mut Making<'_>,
        still: &dyn StillFolders,
        old: &Old,
    ) -> Result<Stream> {
        let folders: Vec<_> = making.moment.folders();
        let mut lines = Lines::new();
        for (node, folder) in folders {
            let mut read = Ok(Vec::new());
            let last = still.copy_last(&node);
            let went = still.while_still(&node, &mut || {
                read = self.folder(making, &node, &folder, &last, old);
            });
            if let Err(why) = went {
                // One folder that is always busy does not keep the rest from being
                // safe.
                let kept = old.folder(self, &node)?;
                let rest = match kept.is_empty() {
                    true => "No backup has it.",
                    false => "The backup keeps it as it was before.",
                };
                making.troubles.push(format!(
                    "The folder of node {node} was never still: {why}. {rest}"
                ));
                read = Ok(kept);
            }
            for line in read? {
                lines.add(self, &format!("{node}/{}", line.path), &line)?;
            }
        }
        lines.finish(self)
    }

    /// Everything in the folder of a node, sorted.
    fn folder(
        &mut self,
        making: &mut Making<'_>,
        node: &str,
        root: &Path,
        last: &[String],
        old: &Old,
    ) -> Result<Vec<InFolder>> {
        let mut out = Vec::new();
        // What comes later is further down.
        let mut later = vec![root.to_owned()];
        while let Some(folder) = later.pop() {
            let (inside, is_file) = match names_in(&folder) {
                // Something to read last that is a file.
                Err(e) if e.kind() == ErrorKind::NotADirectory => (vec![folder.clone()], true),
                // Something that was only there for a moment.
                Err(e) if e.kind() == ErrorKind::NotFound && folder != *root => continue,
                inside => (inside.map_err(|e| Error::io(&folder, &e))?, false),
            };
            // Names that come last are below all others from here, in the order they
            // are listed.
            let is_last = |path: &PathBuf| {
                let name = path.file_name();
                last.iter().position(|last| name == Some(last.as_ref()))
            };
            let mut at_the_end: Vec<_> = match is_file {
                true => Vec::new(),
                false => inside
                    .iter()
                    .filter(|path| is_last(path).is_some())
                    .collect(),
            };
            at_the_end.sort_by_key(|path| std::cmp::Reverse(is_last(path)));
            later.extend(at_the_end.into_iter().cloned());
            for path in inside {
                making.go_on()?;
                let put_off = !is_file && is_last(&path).is_some();
                let about = |e| Error::io(&path, &e);
                let inside = path.strip_prefix(root).unwrap_or(&path);
                let line = |it| InFolder {
                    node: node.to_owned(),
                    path: inside.to_string_lossy().into_owned(),
                    raw: raw(inside),
                    it,
                };
                let file = match path.symlink_metadata() {
                    Err(e) if e.kind() == ErrorKind::NotFound => continue,
                    file => file.map_err(about)?,
                };
                let kind = file.file_type();
                if put_off && !kind.is_dir() {
                    continue; // Its turn comes, and then it is alone.
                }
                let it = if kind.is_dir() {
                    if !put_off {
                        later.push(path.clone());
                    }
                    It::Folder
                } else if kind.is_symlink() {
                    let to = match std::fs::read_link(&path) {
                        Err(e) if e.kind() == ErrorKind::NotFound => continue,
                        to => to.map_err(about)?,
                    };
                    It::Link(to.to_string_lossy().into_owned())
                } else if kind.is_file() {
                    let stream = match self.file(making, node, root, &path, &file)? {
                        Ok(stream) => stream,
                        // Gone between looking and reading.
                        Err(e) if e.kind() == ErrorKind::NotFound => continue,
                        Err(why) => {
                            let name = format!("{} in node {node}", inside.display());
                            let kept = old.folder(self, node)?.into_iter();
                            let this = line(It::Folder);
                            let mut kept =
                                kept.filter(|old| (&old.path, &old.raw) == (&this.path, &this.raw));
                            let Some(kept) = kept.next() else {
                                making.troubles.push(format!(
                                    "{name} cannot be read: {why}. No backup has it."
                                ));
                                continue;
                            };
                            making.troubles.push(format!(
                                "{name} cannot be read: {why}. The backup keeps it as it was \
                                 before."
                            ));
                            out.push(kept);
                            continue;
                        }
                    };
                    making.counts.files += 1;
                    making.counts.bytes += stream.bytes;
                    let runs = runs(&file);
                    It::File { stream, runs }
                } else {
                    continue; // A socket or a pipe holds nothing.
                };
                out.push(line(it));
            }
        }
        // If the disk went away, everything on it looks as if it had only been there
        // for a moment.
        root.symlink_metadata().map_err(|e| Error::io(root, &e))?;
        // A folder comes before what is in it.
        out.sort_by(|a, b| (&a.path, &a.raw).cmp(&(&b.path, &b.raw)));
        Ok(out)
    }

    /// Copies a file. The inner error is about the file itself. The outer one is
    /// about the backup, and nothing that is wrong there may look like a file that
    /// is gone.
    fn file(
        &mut self,
        making: &mut Making<'_>,
        node: &str,
        root: &Path,
        path: &Path,
        file: &std::fs::Metadata,
    ) -> Result<std::io::Result<Stream>> {
        let inside = path.strip_prefix(root).unwrap_or(path);
        let key = format!("folders/{node}/{inside:?}");
        let mark = mark(file);
        if let Some(mark) = &mark
            && let Some(stream) = self.cache.unchanged(&key, mark)?
            && self.has_all(&stream)?
        {
            making.files.push((key, mark.clone(), stream.clone()));
            return Ok(Ok(stream));
        }
        let mut from = match std::fs::File::open(path) {
            Ok(from) => from,
            Err(e) => return Ok(Err(e)),
        };
        let mut writing = Writing::new(FILE);
        let mut buffer = vec![0; 128 << 10];
        loop {
            making.go_on()?;
            match from.read(&mut buffer) {
                Ok(0) => break,
                Ok(some) => writing.write(self, &buffer[..some])?,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Ok(Err(e)),
            }
        }
        let stream = writing.finish(self)?;
        if let Some(mark) = mark {
            making.files.push((key, mark, stream.clone()));
        }
        Ok(Ok(stream))
    }
}

/// How often a folder is listed at most.
const LISTS: usize = 10;

/// Everything in a folder, also if somebody works in it meanwhile. Some systems
/// leave out a file that is replaced by another one while they list its folder. So
/// if anything changed there, it is listed again until nothing is new.
fn names_in(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = BTreeSet::new();
    for _ in 0..LISTS {
        let about = folder.symlink_metadata()?;
        if !about.is_dir() {
            // A link to a folder is a link, and what it leads to is not in here.
            return Err(ErrorKind::NotADirectory.into());
        }
        let before = mark(&about);
        let many = found.len();
        for one in std::fs::read_dir(folder)? {
            found.insert(one?.path());
        }
        let still = before.is_some() && before == mark(&folder.symlink_metadata()?);
        if still || (many > 0 && found.len() == many) {
            break;
        }
    }
    Ok(found.into_iter().collect())
}

impl Making<'_> {
    fn go_on(&self) -> Result<()> {
        match self.stop.load(Ordering::Relaxed) {
            true => Err(Error::Stopped),
            false => Ok(()),
        }
    }
}

/// Changes whenever a file does. Nothing if it was changed so recently that nobody
/// can tell.
fn mark(file: &std::fs::Metadata) -> Option<String> {
    let at = file.modified().ok()?;
    if at > SystemTime::now() - Duration::from_secs(2) {
        return None;
    }
    let at = at.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{at}/{}{}", file.len(), number(file)))
}

/// A file that was put in the place of another has another number.
#[cfg(unix)]
fn number(file: &std::fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    format!("/{}/{}", file.ino(), file.ctime_nsec())
}

#[cfg(not(unix))]
fn number(_: &std::fs::Metadata) -> String {
    String::new()
}

#[cfg(unix)]
fn runs(file: &std::fs::Metadata) -> bool {
    std::os::unix::fs::PermissionsExt::mode(&file.permissions()) & 0o100 != 0
}

#[cfg(not(unix))]
fn runs(_: &std::fs::Metadata) -> bool {
    false
}

/// The bytes of a path that is not text.
fn raw(path: &Path) -> Option<String> {
    if path.to_str().is_some() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Some(crate::sealed::hex(path.as_os_str().as_bytes()))
    }
    #[cfg(not(unix))]
    None
}
