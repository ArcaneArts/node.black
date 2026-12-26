//! What a person can do from a terminal. The short commands are for what comes up
//! every day. `nbk do` uses the actions of any node, which it learns from the
//! server, and `nbk op` does any operation there is, from the one list. So a new
//! driver and a new operation are there at once.

use crate::show::{self, plain};
use crate::there::{There, ask, run, words};
use clap::Args;
use nbk_core::op::{self, Answer, Op};
use nbk_core::{Description, Entry, Error, Level, OPERATIONS, Operation, Request, Target};
use nbk_driver::{ActionDef, FieldDef, Holds};
use nbk_remote::Remote;
use nbk_sync::Server as _;
use serde_json::{Map, Value};
use std::fs::File;
use std::io::{self, IsTerminal as _, Read as _, Write as _};
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, String>;

/// The most that is read as the input of an operation.
const LARGEST: u64 = 16 << 20;

/// Options that every command here has.
#[derive(Args, Clone)]
pub struct How {
    #[command(flatten)]
    pub(crate) there: There,
    /// Print the answer as JSON, for a program
    #[arg(long, global = true)]
    pub(crate) json: bool,
}

/// Something in the tree, by its path or its ref.
pub(crate) fn target(text: &str) -> Result<Target> {
    text.parse().map_err(|e: Error| e.to_string())
}

/// Prints what came of something, in words or as it was answered.
pub(crate) fn plain_or_json(
    answer: &Answer,
    json: bool,
    told: impl FnOnce() -> String,
) -> Result<()> {
    say(answer, json, told)
}

fn say(answer: &Answer, json: bool, told: impl FnOnce() -> String) -> Result<()> {
    let text = match json {
        true => serde_json::to_string_pretty(answer).map_err(|e| e.to_string())?,
        false => told(),
    };
    print(&text)
}

/// Prints a text. Whoever stops reading, such as `head`, has had enough.
fn print(text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    match writeln!(io::stdout().lock(), "{}", text.trim_end_matches('\n')) {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(e.to_string()),
        _ => Ok(()),
    }
}

#[derive(Args)]
pub struct Ls {
    #[command(flatten)]
    how: How,
    /// The folder. Left out, the top
    #[arg(default_value = "/")]
    at: String,
}

impl Ls {
    pub fn run(self) -> Result<()> {
        let remote = self.how.there.remote()?;
        if self.at == "/" {
            let me = ask(&remote, op::GetMe {}).map_err(words)?;
            if me.level.is_none() {
                return self.places(&remote, &me);
            }
        }
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let list = op::List {
                r#ref: target(&self.at)?,
                after,
                limit: Some(500),
            };
            let page = ask(&remote, list).map_err(words)?;
            all.extend(page.items);
            after = page.next;
            if after.is_none() {
                break;
            }
        }
        match self.how.json {
            true => print(&serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?),
            false => print(&show::entries(&all)),
        }
    }
}

impl Ls {
    /// Where somebody can begin who cannot open the top: their own folder, and
    /// what they were given.
    fn places(&self, remote: &Remote, me: &nbk_core::Me) -> Result<()> {
        let through = me.through.as_ref();
        let only = through.and_then(|through| through.limits.only.clone());
        let mut all = Vec::new();
        let own = only.clone().unwrap_or_else(|| [me.user.id.clone()].into());
        for id in own {
            let get = op::Get { r#ref: id.into() };
            all.extend(ask(remote, get).ok());
        }
        if only.is_none() {
            let shared = op::Shared {
                after: None,
                limit: Some(500),
            };
            all.extend(ask(remote, shared).map_err(words)?.items);
        }
        all.retain(|entry| entry.level.is_some());
        if self.how.json {
            return print(&serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?);
        }
        // Beside the list, so that a program that reads the list is not surprised.
        eprintln!("You cannot open the top. This is your own folder, and what you were given:");
        print(&show::entries(&all))
    }
}

#[derive(Args)]
pub struct Cat {
    #[command(flatten)]
    there: There,
    /// The file
    at: String,
}

/// Opens contents to read them.
fn open(remote: &Remote, at: &str) -> Result<nbk_core::Bytes> {
    let read = op::Read {
        r#ref: target(at)?,
        rev: None,
        blob: None,
        r#as: None,
        from: None,
        to: None,
    };
    Ok(remote.open(read).map_err(words)?.1)
}

impl Cat {
    pub fn run(self) -> Result<()> {
        let mut bytes = open(&self.there.remote()?, &self.at)?;
        match io::copy(&mut bytes, &mut io::stdout().lock()) {
            Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(format!("{}: {e}", self.at)),
            _ => Ok(()),
        }
    }
}

#[derive(Args)]
pub struct Get {
    #[command(flatten)]
    there: There,
    /// The file on the server
    at: String,
    /// Where to put it here. Left out, in this folder with its own name
    to: Option<PathBuf>,
    /// Replace a file that is there already
    #[arg(long)]
    force: bool,
}

impl Get {
    pub fn run(self) -> Result<()> {
        let remote = self.there.remote()?;
        let entry = ask(
            &remote,
            op::Get {
                r#ref: target(&self.at)?,
            },
        )
        .map_err(words)?;
        let own = Path::new(&entry.name);
        // The name comes from a server. It must not lead out of this folder.
        if own.components().count() != 1 || own.file_name().is_none() {
            return Err(format!("{} is no name for a file here", plain(&entry.name)));
        }
        let to = match self.to {
            Some(to) if to.is_dir() => to.join(own),
            Some(to) => to,
            None => own.to_owned(),
        };
        let wrong = |e: io::Error| format!("{}: {e}", to.display());
        if to.exists() && !self.force {
            let why = "is there already. Use --force to replace it";
            return Err(format!("{} {why}", to.display()));
        }
        let mut bytes = open(&remote, &self.at)?;
        // Under another name until all of it is here.
        let mut name = to.file_name().unwrap_or_default().to_owned();
        name.push(".part");
        let part = to.with_file_name(name);
        let done = File::create(&part).and_then(|mut file| {
            io::copy(&mut bytes, &mut file)?;
            file.sync_all()
        });
        if let Err(e) = done.and_then(|()| std::fs::rename(&part, &to)) {
            let _ = std::fs::remove_file(&part);
            return Err(wrong(e));
        }
        print(&to.display().to_string())
    }
}

#[derive(Args)]
pub struct Put {
    #[command(flatten)]
    how: How,
    /// The file here, or - for what comes in
    from: PathBuf,
    /// The file or the folder on the server
    to: String,
}

/// Where something new goes: the folder, and the name in it.
fn split(at: &str) -> Result<(String, String)> {
    let at = at.trim_end_matches('/');
    let (folder, name) = at
        .rsplit_once('/')
        .ok_or_else(|| format!("{at} is no path"))?;
    let folder = if folder.is_empty() { "/" } else { folder };
    Ok((folder.to_owned(), name.to_owned()))
}

impl Put {
    pub fn run(self) -> Result<()> {
        let remote = self.how.there.remote()?;
        let look = |at: &str| -> Result<Option<Entry>> {
            match ask(&remote, op::Get { r#ref: target(at)? }) {
                Ok(entry) => Ok(Some(entry)),
                Err(Error::NotFound { .. }) => Ok(None),
                Err(e) => Err(words(e)),
            }
        };
        let own = || {
            let name = self.from.file_name().and_then(|name| name.to_str());
            name.filter(|_| self.from.as_os_str() != "-")
                .ok_or("say what to call it: the path of a file, and not of a folder")
        };
        let mut to = self.to.clone();
        let mut there = look(&to)?;
        if there.as_ref().is_some_and(|there| there.holds_nodes) {
            to = format!("{}/{}", to.trim_end_matches('/'), own()?);
            // Inside a folder that was given by its ref there are no paths.
            if to.starts_with('/') {
                there = look(&to)?;
            } else {
                return Err("give the folder by its path, such as /projects".into());
            }
        }
        let done = match there {
            Some(there) => self.send(
                &remote,
                op::Write {
                    r#ref: there.r#ref.into(),
                    text: None,
                    blob: None,
                    base: None,
                }
                .into(),
            )?,
            None => {
                let (folder, name) = split(&to)?;
                self.send(
                    &remote,
                    op::Create {
                        r#in: target(&folder)?,
                        id: None,
                        name,
                        kind: None,
                        input: Default::default(),
                        text: None,
                        blob: None,
                        rename: false,
                        dated: None,
                    }
                    .into(),
                )?
            }
        };
        let name = match &done {
            Answer::Create(made) => &made.entry.name,
            Answer::Write(entry) => &entry.name,
            _ => &to,
        };
        let name = plain(name);
        say(&done, self.how.json, || format!("Saved {name}"))
    }

    fn send(&self, remote: &Remote, op: Op) -> Result<Answer> {
        let wrong = |e: io::Error| format!("{}: {e}", self.from.display());
        let bytes: nbk_core::Bytes = match self.from.as_os_str() == "-" {
            true => Box::new(io::stdin()),
            false => Box::new(File::open(&self.from).map_err(wrong)?),
        };
        remote.send(Request::from(op), bytes).map_err(words)
    }
}

#[derive(Args)]
pub struct Mkdir {
    #[command(flatten)]
    how: How,
    /// The new folder
    at: String,
}

impl Mkdir {
    pub fn run(self) -> Result<()> {
        let (folder, name) = split(&self.at)?;
        let new = op::Create {
            r#in: target(&folder)?,
            id: None,
            name,
            kind: Some("folder".into()),
            input: Default::default(),
            text: None,
            blob: None,
            rename: false,
            dated: None,
        };
        let done = run(&self.how.there.remote()?, new.into()).map_err(words)?;
        say(&done, self.how.json, || format!("Made {}", plain(&self.at)))
    }
}

#[derive(Args)]
pub struct Mv {
    #[command(flatten)]
    how: How,
    /// What to move
    at: String,
    /// The folder to move it to, or its new path
    to: String,
}

impl Mv {
    pub fn run(self) -> Result<()> {
        let remote = self.how.there.remote()?;
        let there = ask(
            &remote,
            op::Get {
                r#ref: target(&self.to)?,
            },
        );
        let (to, name) = match there {
            Ok(there) if there.holds_nodes => (self.to.clone(), None),
            Ok(_) => return Err(format!("{} is there already", plain(&self.to))),
            Err(Error::NotFound { .. }) => {
                let (folder, name) = split(&self.to)?;
                (folder, Some(name))
            }
            Err(e) => return Err(words(e)),
        };
        let mut input = Map::new();
        input.insert("ref".into(), self.at.as_str().into());
        input.insert("to".into(), to.into());
        if let Some(name) = name {
            input.insert("name".into(), name.into());
        }
        let op = Op::parse("move", Value::Object(input)).map_err(words)?;
        let done = run(&remote, op).map_err(words)?;
        say(&done, self.how.json, || {
            format!("Moved to {}", plain(&self.to))
        })
    }
}

#[derive(Args)]
pub struct Rm {
    #[command(flatten)]
    how: How,
    /// What to put in the trash
    at: String,
}

impl Rm {
    pub fn run(self) -> Result<()> {
        let trash = op::Trash {
            r#ref: target(&self.at)?,
            base: None,
        };
        let done = run(&self.how.there.remote()?, trash.into()).map_err(words)?;
        let how = "nbk op list_trash shows it, and nbk op restore brings it back";
        say(&done, self.how.json, || format!("In the trash. {how}"))
    }
}

#[derive(Args)]
pub struct Find {
    #[command(flatten)]
    how: How,
    /// The words to look for
    #[arg(required = true)]
    words: Vec<String>,
    /// Only below this folder
    #[arg(long)]
    under: Option<String>,
}

impl Find {
    pub fn run(self) -> Result<()> {
        let mut input = Map::new();
        input.insert("text".into(), self.words.join(" ").into());
        if let Some(under) = &self.under {
            input.insert("under".into(), under.as_str().into());
        }
        let op = Op::parse("search", Value::Object(input)).map_err(words)?;
        let done = run(&self.how.there.remote()?, op).map_err(words)?;
        let told = match &done {
            Answer::Search(page) => show::hits(&page.items),
            _ => String::new(),
        };
        say(&done, self.how.json, || told)
    }
}

#[derive(Args)]
pub struct Share {
    #[command(flatten)]
    how: How,
    /// What to share
    at: String,
    /// The name of their folder in /avatars, such as dana. Left out, it says who has
    /// access
    who: Option<String>,
    /// What they may do
    #[arg(long = "as", value_name = "LEVEL", value_parser = ["read", "write", "admin"], requires = "who", default_value_if("who", clap::builder::ArgPredicate::IsPresent, "read"))]
    level: Option<String>,
    /// When it ends by itself: 2027-01-08, friday, or a time
    #[arg(long, requires = "who")]
    until: Option<String>,
    /// Not the folders in it
    #[arg(long, requires = "who")]
    only_this_folder: bool,
}

impl Share {
    pub fn run(self) -> Result<()> {
        let remote = self.how.there.remote()?;
        let mut input = Map::new();
        input.insert("ref".into(), self.at.as_str().into());
        let op = match (&self.who, &self.level) {
            (Some(who), Some(level)) => {
                input.insert("user".into(), who.as_str().into());
                input.insert("level".into(), level.as_str().into());
                input.insert("only_here".into(), self.only_this_folder.into());
                if let Some(until) = &self.until {
                    let end = show::end(until)
                        .ok_or_else(|| format!("{until} is no day. Try friday, or 2027-01-08"))?;
                    input.insert("until".into(), end.into());
                }
                "share"
            }
            _ => "get_access",
        };
        let op = Op::parse(op, Value::Object(input)).map_err(words)?;
        tell_access(run(&remote, op).map_err(words)?, self.how.json)
    }
}

#[derive(Args)]
pub struct Link {
    #[command(flatten)]
    how: How,
    /// The file or folder that anybody with the link can look at
    at: String,
    /// When it ends by itself: 2027-01-08, friday, or a time
    #[arg(long)]
    until: Option<String>,
    /// A name to recognize it by, for those who are Admin there. Left out, "A link"
    #[arg(long)]
    name: Option<String>,
    /// End the link with this ID. nbk share shows them
    #[arg(long, value_name = "ID", conflicts_with_all = ["until", "name"])]
    end: Option<String>,
}

impl Link {
    pub fn run(self) -> Result<()> {
        let remote = self.how.there.remote()?;
        let at = target(&self.at)?;
        if let Some(id) = self.end {
            let end = op::EndLink { r#ref: at, id };
            let done = run(&remote, end.into()).map_err(words)?;
            return say(&done, self.how.json, || {
                "Nobody gets in with it any more".into()
            });
        }
        let until = match &self.until {
            None => None,
            Some(until) => Some(
                show::end(until)
                    .ok_or_else(|| format!("{until} is no day. Try friday, or 2027-01-08"))?,
            ),
        };
        let new = op::MakeLink {
            r#ref: at,
            name: self.name,
            until,
        };
        let made = ask(&remote, new).map_err(words)?;
        let (address, _) = self.how.there.login()?;
        let link = format!("{}/open/{}", crate::there::shown(&address), made.key);
        say(&Answer::MakeLink(made), self.how.json, || link)
    }
}

#[derive(Args)]
pub struct Unshare {
    #[command(flatten)]
    how: How,
    /// What was shared
    at: String,
    /// The name of their folder in /avatars, such as dana
    who: String,
}

impl Unshare {
    pub fn run(self) -> Result<()> {
        let unshare = op::Unshare {
            r#ref: target(&self.at)?,
            user: self.who,
        };
        let done = run(&self.how.there.remote()?, unshare.into()).map_err(words)?;
        tell_access(done, self.how.json)
    }
}

/// Who has access after that.
fn tell_access(done: Answer, json: bool) -> Result<()> {
    let told = match &done {
        Answer::Share(access) | Answer::Unshare(access) | Answer::GetAccess(access) => {
            show::access(access)
        }
        _ => String::new(),
    };
    say(&done, json, || told)
}

#[derive(Args)]
pub struct Do {
    #[command(flatten)]
    how: How,
    /// The node, such as a calendar
    at: String,
    /// What to do. Left out, it says what there is
    action: Option<String>,
    /// What the action asks for, as --name value or name=value. A file of this
    /// computer is @photo.jpg. The record to do it to is --on
    #[arg(
        value_name = "INPUT",
        trailing_var_arg = true,
        allow_hyphen_values = true
    )]
    input: Vec<String>,
}

/// What somebody typed after an action or an operation. It can have any name, so
/// clap does not know it.
#[derive(Default)]
struct Typed {
    /// In the order they were typed. No value is a yes.
    values: Vec<(String, Option<String>)>,
    json: bool,
}

impl Typed {
    fn read(all: &[String]) -> Result<Self> {
        let mut out = Self::default();
        let mut all = all.iter().peekable();
        while let Some(one) = all.next() {
            let (name, value) = match (one.strip_prefix("--"), one.split_once('=')) {
                (Some("json"), _) => {
                    out.json = true;
                    continue;
                }
                (Some(_), Some((name, value))) => (&name[2..], Some(value.to_owned())),
                (Some(name), None) => {
                    let value = all.next_if(|next| !next.starts_with("--"));
                    (name, value.cloned())
                }
                (None, Some((name, value))) => (name, Some(value.to_owned())),
                (None, None) => return Err(format!("{one} has no name. Write name={one}")),
            };
            if name.is_empty() {
                return Err(format!("{one} has no name"));
            }
            out.values.push((name.replace('-', "_"), value));
        }
        Ok(out)
    }

    /// Takes out what is not part of the input.
    fn take(&mut self, name: &str) -> Option<String> {
        let at = self.values.iter().position(|(known, _)| known == name)?;
        self.values.remove(at).1
    }
}

impl Do {
    pub fn run(self) -> Result<()> {
        let mut typed = Typed::read(&self.input)?;
        let json = self.how.json || typed.json;
        let remote = self.how.there.remote()?;
        let at = target(&self.at)?;
        let about = ask(&remote, op::Describe { r#ref: at.clone() }).map_err(words)?;
        let Some(wanted) = &self.action else {
            return match json {
                true => say(&Answer::Describe(about), true, String::new),
                false => print(&show::description(&about)),
            };
        };
        let action = action(&about, wanted)?;
        let on = action.on.as_ref().and_then(|_| typed.take("on"));
        let mut input = Map::new();
        for (name, text) in &typed.values {
            let name = name.as_str();
            let field = action.input.iter().find(|field| field.id == name);
            let field = field
                .ok_or_else(|| format!("{wanted} takes no {name}.\n\n{}", show::action(action)))?;
            let text = match (text, &field.holds) {
                (Some(text), _) => text,
                (None, Holds::Bool) => "yes",
                (None, _) => return Err(format!("{name} needs a value")),
            };
            let value = value(&remote, field, &field.holds, text)?;
            match (&field.holds, input.get_mut(name)) {
                (Holds::Many(_), Some(Value::Array(all))) => all.push(value),
                (Holds::Many(_), _) => {
                    input.insert(name.into(), Value::Array(vec![value]));
                }
                (_, Some(_)) => return Err(format!("{name} is there twice")),
                _ => {
                    input.insert(name.into(), value);
                }
            }
        }
        let mut missing = action.input.iter().filter(|field| field.required);
        if let Some(field) = missing.find(|field| !input.contains_key(&field.id)) {
            let how = show::action(action);
            return Err(format!("{wanted} needs {}.\n\n{how}", field.id));
        }
        if let (Some(on), None) = (&action.on, &on) {
            return Err(format!("say which {on} with --on. nbk op query lists them"));
        }
        let call = op::Call {
            r#ref: at,
            action: wanted.clone(),
            on,
            input: input.into_iter().collect(),
            base: None,
        };
        let done = run(&remote, call.into()).map_err(words)?;
        let told = match &done {
            Answer::Call(called) if !called.reply.is_null() => replied(&called.reply),
            _ => "Done".into(),
        };
        say(&done, json, || told)
    }
}

/// What an action answers with. If that is a text and nothing else, such as the
/// `.env` of a vault, it is printed as it is, so that `> .env` makes that file.
fn replied(reply: &Value) -> String {
    let only = reply.as_object().filter(|all| all.len() == 1);
    match only.and_then(|all| all.get("text")) {
        Some(Value::String(text)) if !io::stdout().is_terminal() => text.clone(),
        Some(text @ Value::String(_)) => show::value(text),
        _ => show::value(reply),
    }
}

/// The action with this name, or what there is.
fn action<'a>(about: &'a Description, wanted: &str) -> Result<&'a ActionDef> {
    let kind = about.kind.as_ref();
    let mut all = kind.into_iter().flat_map(|kind| &kind.actions);
    all.find(|action| action.id == wanted)
        .ok_or_else(|| format!("there is no {wanted} here.\n\n{}", show::description(about)))
}

/// What somebody typed, as the action wants it.
fn value(remote: &Remote, field: &FieldDef, holds: &Holds, text: &str) -> Result<Value> {
    let wrong = |why: &str| Err(format!("{} {why}", field.id));
    match holds {
        Holds::Number => match serde_json::from_str(text) {
            Ok(Value::Number(number)) => Ok(Value::Number(number)),
            _ => wrong("must be a number"),
        },
        Holds::Bool => match text {
            "true" | "yes" => Ok(true.into()),
            "false" | "no" => Ok(false.into()),
            _ => wrong("must be yes or no"),
        },
        Holds::Time => match show::moment(text) {
            Some(time) => Ok(time.into()),
            None => wrong("must be a time, such as 2027-01-08 09:00"),
        },
        Holds::Many(one) => value(remote, field, one, text),
        Holds::Any => serde_json::from_str(text).or_else(|e| wrong(&format!("must be JSON: {e}"))),
        Holds::Blob => match text.strip_prefix('@') {
            Some(path) => upload(remote, Path::new(path)),
            None => Ok(text.into()),
        },
        Holds::Text | Holds::Date | Holds::User | Holds::Node | Holds::OneOf(_) | Holds::Secret => {
            Ok(text.into())
        }
    }
}

/// Sends a file of this computer along, and gives what to mention it by.
pub(crate) fn upload(remote: &Remote, path: &Path) -> Result<Value> {
    let wrong = |e: io::Error| format!("{}: {e}", path.display());
    let file = File::open(path).map_err(wrong)?;
    let op = op::Upload { label: None };
    match remote.send(Request::from(Op::from(op)), Box::new(file)) {
        Ok(Answer::Upload(blob)) => Ok(blob.id.into()),
        Ok(_) => Err("the server answered something else".into()),
        Err(e) => Err(words(e)),
    }
}

#[derive(Args)]
pub struct Operate {
    #[command(flatten)]
    there: There,
    /// The operation. Left out, it lists all of them
    op: Option<String>,
    /// What it takes, as --name value or name=value. Without any, it says what
    /// there is. A - alone reads all of it as JSON
    #[arg(
        value_name = "INPUT",
        trailing_var_arg = true,
        allow_hyphen_values = true
    )]
    input: Vec<String>,
}

impl Operate {
    pub fn run(self) -> Result<()> {
        let Some(wanted) = &self.op else {
            return print(&show::operations(OPERATIONS));
        };
        let op = Operation::find(wanted);
        let op = op.ok_or_else(|| format!("there is no operation {wanted}. nbk op lists them"))?;
        let input = if self.input == ["-"] {
            let mut all = String::new();
            let read = io::stdin().lock().take(LARGEST).read_to_string(&mut all);
            read.map_err(|e| format!("the input: {e}"))?;
            serde_json::from_str(&all).map_err(|e| format!("the input is not JSON: {e}"))?
        } else {
            let typed = Typed::read(&self.input)?;
            if typed.values.is_empty() && nbk_server::needs_input(op) {
                return print(&show::operation(op));
            }
            let pairs = typed.values.iter().map(|(name, value)| {
                // Alone it means yes, and what cannot be a yes says so.
                (name.as_str(), value.as_deref().unwrap_or("true"))
            });
            let pairs: Vec<_> = pairs.collect();
            Value::Object(nbk_server::read_input(op, &pairs).map_err(words)?)
        };
        let request = Op::parse(op.id, input).map_err(words)?;
        let done = run(&self.there.remote()?, request).map_err(words)?;
        // A program reads this, so it is always JSON.
        say(&done, true, String::new)
    }
}

/// What somebody may do, in the order of the list.
pub fn level(level: Option<Level>) -> &'static str {
    match level {
        None => "closed",
        Some(Level::Read) => "read",
        Some(Level::Write) => "write",
        Some(Level::Admin) => "admin",
    }
}
