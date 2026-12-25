//! `nbk export`: everything somebody can open, or one folder of it, as plain files
//! that need no node.black to be read.
//!
//! It asks the server for nothing that the same person could not see in the app.
//! What each kind becomes is up to its driver: an event an `.ics`, a mail an
//! `.eml`. Whatever has no format of its own is in a JSON file, so that nothing is
//! left out quietly.

use crate::show::plain;
use crate::there::{There, ask, words};
use clap::Args;
use nbk_core::{Entry, Error, NodeId, Ref, Target, op};
use nbk_driver::{Kind, Query, RecordDef, SyncWay};
use nbk_remote::Remote;
use nbk_sync::Server as _;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, UNIX_EPOCH};

type Result<T> = std::result::Result<T, String>;

/// The file that says what is what.
const INDEX: &str = "export.json";
/// How many things are asked for at once.
const PAGE: usize = 500;
/// The longest name that every disk takes, in bytes.
const LONGEST: usize = 255;

#[derive(Args)]
pub struct Export {
    #[command(flatten)]
    there: There,
    /// What to take out: a folder, or / for everything you can open
    at: String,
    /// Where to put it. The folder must be new or empty
    to: PathBuf,
}

/// Something on its way out.
struct Exporting<'a> {
    remote: &'a Remote,
    /// The address, the name and the key, for Git.
    git: Option<(String, String, String)>,
    root: PathBuf,
    index: BufWriter<File>,
    lines: u64,
    /// Kinds that were described already.
    kinds: BTreeMap<String, Option<Kind>>,
    files: u64,
    bytes: u64,
    /// What is not in it, and why.
    left_out: Vec<String>,
}

impl Export {
    pub fn run(self) -> Result<()> {
        let wrong = |e: io::Error| format!("{}: {e}", self.to.display());
        std::fs::create_dir_all(&self.to).map_err(wrong)?;
        if std::fs::read_dir(&self.to).map_err(wrong)?.next().is_some() {
            return Err(format!("{} is not empty", self.to.display()));
        }
        let remote = self.there.remote()?;
        let (address, key) = self.there.login()?;
        let me = ask(&remote, op::GetMe {}).map_err(words)?;
        let target: Target = self.at.parse().map_err(|e: Error| e.to_string())?;
        let index = File::create(self.to.join(INDEX)).map_err(wrong)?;
        let mut out = Exporting {
            remote: &remote,
            git: Some((crate::there::shown(&address), me.user.id.to_string(), key)),
            root: self.to.clone(),
            index: BufWriter::new(index),
            lines: 0,
            kinds: BTreeMap::new(),
            files: 0,
            bytes: 0,
            left_out: Vec::new(),
        };
        write!(out.index, "[").map_err(wrong)?;
        if self.at.trim_matches('/').is_empty() {
            match me.level {
                Some(_) => out.folder(&target, Path::new(""))?,
                None => out.given(&me.user.id)?,
            }
        } else {
            let entry = ask(&remote, op::Get { r#ref: target }).map_err(words)?;
            out.entry(&entry, Path::new(""), &mut HashSet::new())?;
        }
        writeln!(out.index, "\n]").map_err(wrong)?;
        out.index.flush().map_err(wrong)?;
        println!(
            "{} files, {} in {}. What is what is in {INDEX}.",
            out.files,
            crate::show::size(out.bytes),
            self.to.display()
        );
        match &out.left_out[..] {
            [] => Ok(()),
            left_out => {
                for one in left_out.iter().take(20) {
                    eprintln!("  not in it: {}", plain(one));
                }
                Err(format!(
                    "{} things are not in it, and {INDEX} says which",
                    left_out.len()
                ))
            }
        }
    }
}

impl Exporting<'_> {
    /// What somebody was given who cannot open the top: their own folder, and what
    /// is shared with them.
    fn given(&mut self, own: &NodeId) -> Result<()> {
        let mut taken = HashSet::from([INDEX.to_owned()]);
        let own = op::Get {
            r#ref: Ref::from(own.clone()).into(),
        };
        match ask(self.remote, own) {
            Ok(entry) => self.entry(&entry, Path::new(""), &mut taken)?,
            Err(Error::NoAccess { .. } | Error::NotFound { .. }) => {}
            Err(e) => return Err(words(e)),
        }
        let mut after = None;
        loop {
            let limit = Some(PAGE);
            let page = ask(self.remote, op::Shared { after, limit }).map_err(words)?;
            for entry in &page.items {
                self.entry(entry, Path::new(""), &mut taken)?;
            }
            after = page.next;
            if after.is_none() {
                return Ok(());
            }
        }
    }

    /// Everything in a folder of the tree.
    fn folder(&mut self, at: &Target, to: &Path) -> Result<()> {
        let mut taken = HashSet::new();
        if to == Path::new("") {
            taken.insert(INDEX.to_owned());
        }
        let mut after = None;
        loop {
            let list = op::List {
                r#ref: at.clone(),
                after,
                limit: Some(PAGE),
            };
            let page = ask(self.remote, list).map_err(words)?;
            for entry in &page.items {
                self.entry(entry, to, &mut taken)?;
            }
            after = page.next;
            if after.is_none() {
                return Ok(());
            }
        }
    }

    /// One thing in the tree, and everything in it. What goes wrong with it is
    /// written down, and the rest goes on. Only a disk that fails ends it.
    fn entry(&mut self, entry: &Entry, to: &Path, taken: &mut HashSet<String>) -> Result<()> {
        let at = &entry.r#ref;
        if entry.level.is_none() {
            // It is there, and that is all this person knows.
            return self.line(at, &entry.name, None, json!({ "closed": true }));
        }
        if let Some(leads) = &entry.link {
            return self.line(at, &entry.name, None, json!({ "link": leads }));
        }
        let path = to.join(on_disk(&entry.name, taken));
        let kind = match self.kind(entry) {
            Ok(kind) => kind,
            Err(e) => return self.leave_out(at, &path, &e),
        };
        let sync = kind.as_ref().map(|kind| kind.sync);
        let done = match sync {
            Some(SyncWay::File) if !entry.holds_nodes => self.file(at, &path, entry.changed),
            _ => self.make_folder(&path).map(Ok)?,
        };
        if let Err(e) = done {
            return self.leave_out(at, &path, &e);
        }
        self.line(at, &entry.name, Some(&path), json!({ "kind": entry.kind }))?;
        if entry.holds_nodes {
            self.folder(&at.clone().into(), &path)?;
        }
        let Some(kind) = kind else { return Ok(()) };
        if sync == Some(SyncWay::Own) {
            self.repository(at, &path)?;
        }
        // Records in a file are what people said about it, which has no place in a
        // plain folder.
        if sync != Some(SyncWay::File) {
            let mut taken = HashSet::new();
            for def in kind.records.iter().filter(|def| !def.closed) {
                self.records(at, def, &path, &mut taken)?;
            }
            if kind.records.iter().any(|def| def.closed) {
                let what = format!(
                    "what is in a {}. Take it out with its own actions",
                    kind.name
                );
                self.leave_out(at, &path, &Error::unsupported(what))?;
            }
        }
        Ok(())
    }

    /// What kind something is. Kinds whose fields people define are asked for each
    /// time.
    fn kind(&mut self, entry: &Entry) -> std::result::Result<Option<Kind>, Error> {
        if let Some(Some(known)) = self.kinds.get(&entry.kind)
            && known.defined_by.is_none()
        {
            return Ok(Some(known.clone()));
        }
        let describe = op::Describe {
            r#ref: entry.r#ref.clone().into(),
        };
        let kind = ask(self.remote, describe)?.kind;
        self.kinds.insert(entry.kind.clone(), kind.clone());
        Ok(kind)
    }

    /// The contents of something, as a file. An error of the disk ends everything.
    fn file(
        &mut self,
        at: &Ref,
        path: &Path,
        changed: Option<i64>,
    ) -> std::result::Result<(), Error> {
        let read = read(at.clone(), None);
        let (_, mut bytes) = self.remote.open(read)?;
        self.write(path, &mut bytes, changed)
    }

    fn write(
        &mut self,
        path: &Path,
        from: &mut dyn io::Read,
        changed: Option<i64>,
    ) -> std::result::Result<(), Error> {
        let whole = self.root.join(path);
        let mut write = || {
            let mut file = File::create(&whole)?;
            let bytes = io::copy(from, &mut file)?;
            if let Some(changed) = changed.and_then(|at| u64::try_from(at).ok()) {
                file.set_modified(UNIX_EPOCH + Duration::from_millis(changed))?;
            }
            Ok(bytes)
        };
        match write() {
            Ok(bytes) => {
                self.files += 1;
                self.bytes += bytes;
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_file(&whole);
                let e: io::Error = e;
                Err(Error::broken(format!("{}: {e}", whole.display())))
            }
        }
    }

    fn make_folder(&self, path: &Path) -> Result<()> {
        let whole = self.root.join(path);
        std::fs::create_dir_all(&whole).map_err(|e| format!("{}: {e}", whole.display()))
    }

    /// Every record of one type: as files if its driver makes some, and all of them
    /// with every field in one JSON file.
    fn records(
        &mut self,
        node: &Ref,
        def: &RecordDef,
        to: &Path,
        taken: &mut HashSet<String>,
    ) -> Result<()> {
        let json = to.join(on_disk(&format!("{}.json", def.id), taken));
        let whole = self.root.join(&json);
        let wrong = |e: io::Error| format!("{}: {e}", whole.display());
        let mut all: Option<BufWriter<File>> = None;
        let mut query = Query {
            kind: def.id.clone(),
            limit: PAGE,
            ..Query::default()
        };
        loop {
            let page = ask(
                self.remote,
                op::Records {
                    r#ref: node.clone().into(),
                    query: query.clone(),
                },
            );
            let page = match page {
                Err(e) => return self.leave_out(node, &json, &e),
                Ok(page) => page,
            };
            for record in &page.items {
                let out = match &mut all {
                    Some(out) => {
                        write!(out, ",").map_err(wrong)?;
                        out
                    }
                    None => {
                        let mut new = BufWriter::new(File::create(&whole).map_err(wrong)?);
                        write!(new, "[").map_err(wrong)?;
                        self.files += 1;
                        all.insert(new)
                    }
                };
                let line = json!({ "id": record.id, "fields": record.fields });
                write!(out, "\n{line}").map_err(wrong)?;
                let at = Ref::record(node.node.clone(), &*def.id, &*record.id);
                match &def.file {
                    Some(_) => self.record(&at, to, taken)?,
                    None => self.blobs(&at, def, record, to)?,
                }
            }
            query.after = page.items.last().map(|last| query.place(last));
            if !page.more || page.items.is_empty() {
                break;
            }
        }
        if let Some(mut out) = all {
            writeln!(out, "\n]").map_err(wrong)?;
            out.flush().map_err(wrong)?;
        }
        Ok(())
    }

    /// A record as the file its driver makes of it.
    fn record(&mut self, at: &Ref, to: &Path, taken: &mut HashSet<String>) -> Result<()> {
        let opened = self.remote.open(read(at.clone(), None));
        let (about, mut bytes) = match opened {
            Ok(opened) => opened,
            // Such as one day of an event that repeats, which is in the file of the
            // event. Every field is in the JSON file.
            Err(Error::Unsupported { .. }) => return Ok(()),
            Err(e) => return self.leave_out(at, to, &e),
        };
        let path = to.join(on_disk(&about.name, taken));
        match self.write(&path, &mut bytes, None) {
            Ok(()) => self.line(at, &about.name, Some(&path), json!({})),
            Err(e) => self.leave_out(at, &path, &e),
        }
    }

    /// The files that a record without a file of its own mentions.
    fn blobs(
        &mut self,
        at: &Ref,
        def: &RecordDef,
        record: &nbk_driver::Record,
        to: &Path,
    ) -> Result<()> {
        for blob in def.blobs(&record.fields) {
            // By their hash, which is what the JSON file calls them as well.
            let folder = to.join("files");
            self.make_folder(&folder)?;
            let path = folder.join(on_disk(blob, &mut HashSet::new()));
            if self.root.join(&path).exists() {
                continue;
            }
            let opened = self.remote.open(read(at.clone(), Some(blob.to_owned())));
            let done = opened.and_then(|(_, mut bytes)| self.write(&path, &mut bytes, None));
            if let Err(e) = done {
                self.leave_out(at, &path, &e)?;
            }
        }
        Ok(())
    }

    /// A repository with all its branches, the way Git keeps one on a server.
    fn repository(&mut self, at: &Ref, to: &Path) -> Result<()> {
        let Some((address, name, key)) = &self.git else {
            return Ok(());
        };
        let path = to.join("repository.git");
        // Through the environment, because everybody on this computer can read the
        // options of a running program.
        let secret = base64(format!("{name}:{key}").as_bytes());
        let mut git = Command::new("git");
        git.args(["clone", "--quiet", "--mirror"]);
        git.arg(format!("{address}/git/{at}.git"));
        git.arg(self.root.join(&path));
        git.env("GIT_CONFIG_COUNT", "1");
        git.env("GIT_CONFIG_KEY_0", "http.extraHeader");
        git.env(
            "GIT_CONFIG_VALUE_0",
            format!("Authorization: Basic {secret}"),
        );
        git.env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null());
        let why = match git.output() {
            Ok(out) if out.status.success() => {
                return self.line(at, "repository.git", Some(&path), json!({}));
            }
            Ok(out) => String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            Err(e) => format!("git cannot be started: {e}"),
        };
        self.leave_out(at, &path, &Error::broken(why))
    }

    /// Writes down that something is missing, and why.
    fn leave_out(&mut self, at: &Ref, path: &Path, why: &Error) -> Result<()> {
        let why = words(why.clone());
        self.left_out.push(format!("{}: {why}", path.display()));
        self.line(at, "", None, json!({ "path": path, "left_out": why }))
    }

    /// One line in the index.
    fn line(&mut self, at: &Ref, name: &str, path: Option<&Path>, more: Value) -> Result<()> {
        let mut line = json!({ "ref": at });
        let last = path.and_then(Path::file_name);
        if let Some(path) = path {
            line["path"] = json!(path);
        }
        if last.is_none_or(|last| last != name) && !name.is_empty() {
            // It is called something else here, or is not here.
            line["name"] = json!(name);
        }
        for (key, value) in more.as_object().into_iter().flatten() {
            line[key] = value.clone();
        }
        let comma = if self.lines == 0 { "" } else { "," };
        self.lines += 1;
        write!(self.index, "{comma}\n{line}").map_err(|e| format!("{INDEX}: {e}"))
    }
}

fn read(at: Ref, blob: Option<String>) -> op::Read {
    op::Read {
        r#ref: at.into(),
        rev: None,
        blob,
        r#as: None,
        from: None,
        to: None,
    }
}

/// A name that every disk takes and that nothing else in the folder has. Windows
/// forbids the most, so what it forbids is replaced everywhere: the folder may go
/// to another computer.
fn on_disk(name: &str, taken: &mut HashSet<String>) -> String {
    // The last dot of a name becomes another letter, so these two are looked for
    // before that.
    let mut good = match name {
        "." | ".." => String::new(),
        name => nbk_sync::name_anywhere(name),
    };
    if good.is_empty() {
        good = "_".into();
    }
    let (stem, ending) = match good.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() && ending.len() <= 16 => {
            (stem.to_owned(), format!(".{ending}"))
        }
        _ => (good.clone(), String::new()),
    };
    for n in 1.. {
        let more = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let mut stem = stem.clone();
        while stem.len() + more.len() + ending.len() > LONGEST {
            stem.pop();
        }
        let whole = format!("{stem}{more}{ending}");
        // Two names that differ only by letter case are one file on many disks.
        if taken.insert(nbk_core::name_key(&whole)) {
            return whole;
        }
    }
    unreachable!("there is always a number that is free")
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let all = three
            .iter()
            .fold(0_u32, |all, byte| all << 8 | u32::from(*byte));
        let all = all << (8 * (3 - three.len()));
        for i in 0..4 {
            match i <= three.len() {
                true => out.push(char::from(LETTERS[(all >> (18 - 6 * i) & 63) as usize])),
                false => out.push('='),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_fits_and_none_is_lost() {
        let mut taken = HashSet::new();
        let mut on_disk = |name: &str| super::on_disk(name, &mut taken);
        assert_eq!(on_disk("plan.md"), "plan.md");
        assert_eq!(on_disk("Plan.md"), "Plan (2).md");
        assert_eq!(on_disk("plan.md"), "plan (3).md");
        assert_eq!(on_disk("a/b"), "a／b");
        assert_eq!(on_disk("what?"), "what？");
        assert_eq!(on_disk(".."), "_");
        assert_eq!(on_disk("nul.txt"), "_nul.txt");
        let long = "é".repeat(200) + ".txt";
        let (one, two) = (on_disk(&long), on_disk(&long));
        assert!(one.len() <= LONGEST && one.ends_with("é.txt"), "{one}");
        assert!(two.len() <= LONGEST && two.ends_with("é (2).txt"), "{two}");
    }

    #[test]
    fn letters_for_git_are_right() {
        for (bytes, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes.as_bytes()), expected);
        }
    }
}
