//! `nbk import`: brings in what another service gave somebody. The server does
//! it. This sends the file, says what is in it, and shows how far it is.

use crate::show::plain;
use crate::there::{There, words};
use clap::Args;
use nbk_core::{Ask, Entry, Import as Told, ImportCount, ImportState, Request, Target, op};
use nbk_remote::Remote;
use nbk_sync::Server as _;
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{IsTerminal as _, Read as _, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

type Result<T> = std::result::Result<T, String>;

/// How often to ask how far it is.
const OFTEN: Duration = Duration::from_millis(500);

#[derive(Args)]
pub struct Import {
    /// The file you got from Google, Notion, Slack or Trello. If it came in several,
    /// all of them
    #[arg(required = true)]
    files: Vec<PathBuf>,
    /// The folder at the server to put it in, such as /projects
    #[arg(required = true)]
    folder: Target,
    /// What to call it there
    #[arg(long)]
    name: Option<String>,
    /// Also bring in what was closed to others, such as private conversations. It
    /// goes into a folder that only you can open
    #[arg(long)]
    closed: bool,
    /// Only say what is in it
    #[arg(long)]
    look: bool,
    #[command(flatten)]
    there: There,
}

fn ask<A: Ask>(server: &Remote, ask: A) -> Result<A::Answer> {
    crate::there::ask(server, ask).map_err(words)
}

/// 4,310
fn number(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (n, digit) in digits.chars().enumerate() {
        if n > 0 && (digits.len() - n).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn listed(all: &[ImportCount]) -> String {
    let all = all
        .iter()
        .map(|one| format!("{} {}", number(one.count), one.what));
    all.collect::<Vec<_>>().join(", ")
}

/// Something out of the file, on one line. A file can have anything in it, also a
/// name that looks like the lines around it.
fn line(text: &str) -> String {
    plain(text).replace(['\n', '\t'], " ")
}

/// What is in it, what comes along and what does not.
fn describe(import: &Told) -> String {
    let mut out = format!("{} gave you {}.\n", import.service, listed(&import.holds));
    out += "\nComes along:\n";
    for part in import.parts.iter().filter(|part| part.on) {
        out += &format!("  {}  {}\n", line(&part.name), listed(&part.holds));
    }
    out + &left(import)
}

fn left(import: &Told) -> String {
    let mut out = String::new();
    let closed = import.parts.iter().filter(|part| part.closed && !part.on);
    let closed = closed.count();
    // Once it is done, this is in the list below.
    if closed > 0 && import.state == ImportState::Ready {
        out += &format!("  {closed} closed: only with --closed, and only for you\n");
    }
    for left in &import.left {
        let count = left.count.map(|count| format!("{} ", number(count)));
        let count = count.unwrap_or_default();
        out += &format!("  {count}{}: {}\n", line(&left.what), line(&left.why));
    }
    match out.is_empty() {
        true => out,
        false => format!("\nDoes not come along:\n{out}"),
    }
}

impl Import {
    pub fn run(self) -> Result<()> {
        let server = self.there.remote()?;
        let mut import = match self.known(&server)? {
            Some(import) => import,
            None => self.send(&server)?,
        };
        if import.state == ImportState::Reading {
            say("Looking into it.")?;
        }
        while import.state == ImportState::Reading {
            std::thread::sleep(OFTEN);
            import = self.now(&server, &import.id)?;
        }
        if import.state == ImportState::Failed {
            return Err(import.why.unwrap_or_else(|| "it cannot be read".into()));
        }
        if import.state == ImportState::Ready {
            say(&describe(&import))?;
        }
        if self.look {
            return Ok(());
        }
        if import.state != ImportState::Running {
            let run = op::RunImport {
                id: import.id.clone(),
                to: Some(self.folder.clone()),
                name: self.name.clone(),
                without: vec![],
                closed: self.closed,
            };
            import = ask(&server, run)?;
        }
        import = self.follow(&server, import)?;
        if import.state != ImportState::Done {
            let why = import.why.unwrap_or_else(|| "Somebody stopped it.".into());
            return Err(format!("{why} The same command goes on with it"));
        }
        let mut out = String::from("All of it is here:\n");
        for made in &import.made {
            let get = op::Get {
                r#ref: made.r#ref.clone().into(),
            };
            out += &format!("  {}\n", line(&path(&ask(&server, get)?)));
        }
        say(&(out + &left(&import)))
    }

    /// One of this very file that is not over yet, so that the same command goes
    /// on with it.
    fn known(&self, server: &Remote) -> Result<Option<Told>> {
        let mut hash = None;
        for import in ask(server, op::Imports { id: None })? {
            // One that nobody started is looked into again. Something may have been
            // added to it.
            if !matches!(
                import.state,
                ImportState::Running | ImportState::Stopped | ImportState::Reading
            ) {
                continue;
            }
            let get = op::Get {
                r#ref: import.file.r#ref.clone().into(),
            };
            // The file may be gone by now, and it may be another one.
            let Ok(file) = ask(server, get) else {
                continue;
            };
            let mine = match &hash {
                Some(hash) => hash,
                None => hash.insert(hash_of(self.first()?)?),
            };
            if file.hash.as_ref() == Some(mine) {
                return Ok(Some(import));
            }
        }
        Ok(None)
    }

    /// The one that the others belong to.
    fn first(&self) -> Result<&Path> {
        let first = self.files.iter().min();
        first
            .map(PathBuf::as_path)
            .ok_or_else(|| "which file?".into())
    }

    /// Sends what is not there yet, into their own folder: it can have more in it
    /// than others in the folder it is for may see.
    fn send(&self, server: &Remote) -> Result<Told> {
        let me = ask(server, op::GetMe {})?;
        let mut there: BTreeMap<String, Entry> = BTreeMap::new();
        let mut after = None;
        loop {
            let list = op::List {
                r#ref: me.user.id.clone().into(),
                after,
                limit: Some(1000),
            };
            let page = ask(server, list)?;
            there.extend(page.items.into_iter().map(|it| (it.name.clone(), it)));
            after = page.next;
            if after.is_none() {
                break;
            }
        }
        let mut files = self.files.clone();
        files.sort();
        let mut first = None;
        for path in &files {
            let sent = send_one(server, &me.user.id, path, &there)?;
            first.get_or_insert(sent);
        }
        let file = first.ok_or("which file?")?;
        ask(server, op::ReadExport { r#ref: file })
    }

    fn now(&self, server: &Remote, id: &str) -> Result<Told> {
        let ask_for = op::Imports {
            id: Some(id.to_owned()),
        };
        let all = ask(server, ask_for)?;
        all.into_iter()
            .next()
            .ok_or_else(|| "the server does not know this import any more".into())
    }

    /// Shows how far it is until nothing happens any more.
    fn follow(&self, server: &Remote, mut import: Told) -> Result<Told> {
        let terminal = std::io::stdout().is_terminal();
        say("It goes on at the server if you leave. The same command shows how far it is.")?;
        let mut last = u64::MAX;
        while import.state == ImportState::Running {
            // In a file, a line for each tenth is enough.
            let tenth = import.total.div_ceil(10).max(1);
            if terminal || import.done / tenth != last / tenth {
                let far = format!("{} of {}", number(import.done), number(import.total));
                match terminal {
                    true => show(&format!("\r{far}   "))?,
                    false => say(&far)?,
                }
                last = import.done;
            }
            std::thread::sleep(OFTEN);
            import = self.now(server, &import.id)?;
        }
        if terminal {
            show("\r                              \r")?;
        }
        Ok(import)
    }
}

/// Sends one file, unless it is there from an earlier try.
fn send_one(
    server: &Remote,
    me: &nbk_core::UserId,
    path: &Path,
    there: &BTreeMap<String, Entry>,
) -> Result<Target> {
    let mut file = open(path)?;
    let size = file.seek(std::io::SeekFrom::End(0));
    let size = size
        .and_then(|size| file.rewind().map(|()| size))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if let Some(known) = there.get(&*name)
        && known.bytes == Some(size)
        && known.hash.as_ref() == Some(&hash_of(path)?)
    {
        say(&format!("{name} is in your own folder already."))?;
        return Ok(known.r#ref.clone().into());
    }
    say(&format!(
        "Sending {name}, {} MB, into your own folder.",
        number(size.div_ceil(1 << 20))
    ))?;
    let create = op::Create {
        r#in: me.clone().into(),
        id: None,
        name: name.into_owned(),
        kind: None,
        input: Default::default(),
        text: None,
        blob: None,
        rename: true,
        dated: None,
    };
    let sent = server.send(Request::from(op::Op::from(create)), Box::new(file));
    let made = op::Create::answer(sent.map_err(words)?);
    let made = made.ok_or("the server gave another answer")?;
    Ok(made.entry.r#ref.into())
}

fn open(path: &Path) -> Result<File> {
    File::open(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn hash_of(path: &Path) -> Result<String> {
    let mut file = open(path)?;
    let mut hash = Sha256::new();
    let mut some = vec![0; 1 << 20];
    loop {
        let read = file.read(&mut some);
        let read = read.map_err(|e| format!("{}: {e}", path.display()))?;
        if read == 0 {
            let hash = hash.finalize();
            return Ok(hash.iter().map(|b| format!("{b:02x}")).collect());
        }
        hash.update(&some[..read]);
    }
}

/// Where something is, for people.
fn path(entry: &Entry) -> String {
    let above = entry.above.iter().skip(1).map(|one| one.name.as_str());
    let names: Vec<_> = above.chain([entry.name.as_str()]).collect();
    format!("/{}", names.join("/"))
}

fn say(text: &str) -> Result<()> {
    show(&format!("{}\n", plain(text.trim_end())))
}

fn show(text: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    let done = out.write_all(text.as_bytes()).and_then(|()| out.flush());
    match done {
        // Nobody reads it any more. The server goes on.
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => std::process::exit(0),
        Err(e) => Err(e.to_string()),
        Ok(()) => Ok(()),
    }
}

#[test]
fn a_name_in_a_file_cannot_draw_on_the_terminal() {
    let part = serde_json::json!({
        "id": "1", "name": "wood\u{1b}[2J\nAll of it is here:", "kind": "channel",
        "closed": false, "on": true, "holds": [], "done": 0, "total": 0, "made": null,
    });
    let import = serde_json::json!({
        "id": "1", "file": { "ref": "node:1", "name": "a.zip" }, "service": "Slack",
        "state": "ready", "why": null, "name": "a", "holds": [], "parts": [part], "left": [],
        "done": 0, "total": 0, "to": null, "made": [], "began": 0, "ended": null,
    });
    let said = describe(&serde_json::from_value(import).unwrap());
    assert!(!said.contains('\u{1b}'), "{said:?}");
    assert!(
        said.contains("wood\u{fffd}[2J All of it is here:"),
        "{said:?}"
    );
}

#[test]
fn numbers_people_can_read() {
    for (count, shown) in [
        (0, "0"),
        (999, "999"),
        (4_310, "4,310"),
        (1_000_000, "1,000,000"),
    ] {
        assert_eq!(number(count), shown);
    }
}
