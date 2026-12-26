//! Another server, in memory: a shed with folders and files in it. A test can
//! change things in there behind everybody's back, take the server away, let it
//! hang, and cut the connection right after something was done.

use crate::stage::Did;
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::AsyncReadExt;

/// Every shed there is, by its name. Each test has one of its own.
static SHEDS: Mutex<BTreeMap<String, Shed>> = Mutex::new(BTreeMap::new());

#[derive(Clone, Default)]
pub struct Shed(Arc<Mutex<Inside>>);

type Then = Box<dyn FnOnce(&mut Inside) + Send>;
type OnLook = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub struct Inside {
    /// Folders have no contents. The top is not in here.
    things: BTreeMap<String, Option<(Vec<u8>, u64)>>,
    count: u64,
    /// It does not answer at all.
    pub down: bool,
    /// Somebody changed the password.
    pub locked: bool,
    /// So long it takes until an answer arrives that was made at once.
    pub slow: Duration,
    /// It takes the question and never answers.
    pub hangs: bool,
    /// It does what it is told, and the answer gets lost. So many times.
    pub loses: usize,
    /// It keeps every version.
    pub keeps: Option<BTreeMap<(String, u64), Vec<u8>>>,
    /// Paths that nobody may write.
    pub forbidden: Vec<String>,
    /// What happens right before the next write, rename or removal.
    pub before: Option<Then>,
    /// What happens when somebody asks about this one thing.
    pub on_look: Option<(String, OnLook)>,
    /// How many things of a list come at once.
    pub page: usize,
    pub reads: usize,
    pub lists: usize,
    /// How often somebody asked about one thing.
    pub looks: usize,
    /// Other names that lead to the same thing, though no list has them: `work.` is
    /// `work` for Windows.
    pub also: BTreeMap<String, String>,
    /// When some files were written, if that matters.
    pub times: BTreeMap<String, i64>,
    /// A folder whose list comes back empty although everything is there.
    pub blank: Option<String>,
    /// Sends one page after the other with nothing in it.
    pub endless: bool,
    /// Every text that was ever in here.
    pub ever: BTreeSet<String>,
    /// Every text that node.black replaced or removed.
    pub taken: BTreeSet<String>,
}

impl Inside {
    pub fn put(&mut self, at: &str, text: &str) {
        self.count += 1;
        let mut folder = String::new();
        for name in at.split('/').rev().skip(1).collect::<Vec<_>>().iter().rev() {
            folder = join(&folder, name);
            self.things.entry(folder.clone()).or_insert(None);
        }
        if let Some(keeps) = &mut self.keeps {
            keeps.insert((at.into(), self.count), text.into());
        }
        self.ever.insert(text.into());
        let new = Some((text.as_bytes().to_vec(), self.count));
        self.things.insert(at.into(), new);
    }

    pub fn folder(&mut self, at: &str) {
        self.things.insert(at.into(), None);
    }

    pub fn remove(&mut self, at: &str) {
        let below = format!("{at}/");
        let gone = |path: &String| path == at || path.starts_with(&below);
        self.things.retain(|path, _| !gone(path));
    }

    pub fn rename(&mut self, from: &str, to: &str) {
        let below = format!("{from}/");
        let all = std::mem::take(&mut self.things);
        let new = |path: String| match path.strip_prefix(&below) {
            Some(rest) => format!("{to}/{rest}"),
            None if path == from => to.to_owned(),
            None => path,
        };
        self.things = all.into_iter().map(|(path, it)| (new(path), it)).collect();
    }

    /// Everything in there: files with their text, and folders with a `/` at the
    /// end.
    pub fn all(&self) -> Vec<String> {
        let one = |(path, it): (&String, &Option<(Vec<u8>, u64)>)| match it {
            Some((bytes, _)) => format!("{path}: {}", String::from_utf8_lossy(bytes)),
            None => format!("{path}/"),
        };
        self.things.iter().map(one).collect()
    }

    /// Every path, and whether it is a folder.
    pub fn paths(&self) -> Vec<(String, bool)> {
        let all = self.things.iter();
        all.map(|(path, it)| (path.clone(), it.is_none())).collect()
    }

    /// Notes what is about to go because we said so.
    fn takes(&mut self, at: &str) {
        if let Some(Some((bytes, _))) = self.things.get(at) {
            self.taken
                .insert(String::from_utf8_lossy(bytes).into_owned());
        }
    }

    /// The path that the server takes this one for.
    fn real(&self, at: &str) -> String {
        for (other, name) in &self.also {
            match at.strip_prefix(other.as_str()) {
                Some("") => return name.clone(),
                Some(rest) if rest.starts_with('/') => return format!("{name}{rest}"),
                _ => {}
            }
        }
        at.to_owned()
    }

    fn there(&self, path: &str) -> Option<There> {
        let name = path.rsplit('/').next().unwrap_or_default();
        let it = self.things.get(&self.real(path))?;
        Some(There {
            name: name.into(),
            file: it.as_ref().map(|(bytes, version)| FileThere {
                bytes: bytes.len() as u64,
                changed: Some(match self.times.get(path) {
                    Some(at) => *at,
                    None => 1_700_000_000_000 + *version as i64 * 1000,
                }),
                version: format!("v{version}"),
            }),
        })
    }
}

fn join(folder: &str, name: &str) -> String {
    match folder {
        "" => name.into(),
        folder => format!("{folder}/{name}"),
    }
}

impl Shed {
    /// A new one, with files in it.
    pub fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let shed = Self::default();
        shed.now().page = 1000;
        for (at, text) in files {
            shed.now().put(at, text);
        }
        SHEDS.lock().unwrap().insert(name.into(), shed.clone());
        shed
    }

    pub fn now(&self) -> MutexGuard<'_, Inside> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    pub fn all(&self) -> Vec<String> {
        self.now().all()
    }
}

/// Adds folders in a shed.
pub struct Sheds;

/// What the settings lead to.
async fn enter(cx: &Cx) -> Did<Shed> {
    let settings = cx.settings().await?;
    let shed = find(settings["shed"].as_str().unwrap_or_default())?;
    knock(&shed).await?;
    Ok(shed)
}

fn find(name: &str) -> Did<Shed> {
    let found = SHEDS.lock().unwrap().get(name).cloned();
    found.ok_or_else(|| Error::bad_input("shed", "there is no such shed"))
}

async fn knock(shed: &Shed) -> Did<()> {
    let hangs = shed.now().hangs;
    if hangs {
        tokio::time::sleep(Duration::from_secs(3600)).await;
    }
    if shed.now().locked {
        let why = "shed.secret.example.org does not know this password";
        return Err(Error::bad_input("password", why));
    }
    match shed.now().down {
        true => Err(Error::unavailable("shed.secret.example.org")),
        false => Ok(()),
    }
}

impl Inside {
    fn may_write(&mut self, at: &str) -> Did<()> {
        if let Some(before) = self.before.take() {
            before(self);
        }
        match self.forbidden.iter().any(|path| path == at) {
            true => Err(Error::bad_input("file", "the server does not allow that")),
            false => Ok(()),
        }
    }

    /// Whether the answer arrives.
    fn answered(&mut self) -> Did<()> {
        if self.loses > 0 {
            self.loses -= 1;
            return Err(Error::unavailable("shed.secret.example.org"));
        }
        Ok(())
    }

    fn has_folder(&self, at: &str) -> bool {
        at.is_empty() || matches!(self.things.get(at), Some(None))
    }
}

#[async_trait]
impl Driver for Sheds {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "sheds".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                holds_nodes: true,
                elsewhere: true,
                settings: vec![
                    FieldDef::new("shed", "Shed", Holds::Text).required(),
                    FieldDef::new("password", "Password", Holds::Secret),
                    FieldDef::new("keep", "Keep", Holds::Number),
                    FieldDef::new("inside", "Look inside", Holds::Bool),
                ],
                ..Kind::file("shed", "Shed")
            }],
        }
    }

    fn elsewhere(&self) -> Option<&dyn Elsewhere> {
        Some(self)
    }
}

#[async_trait]
impl Elsewhere for Sheds {
    async fn meet(&self, _cx: &Cx, mut settings: Fields) -> Did<Fields> {
        let shed = find(settings["shed"].as_str().unwrap_or_default())?;
        knock(&shed).await?;
        settings.insert("seen".into(), "a key".into());
        Ok(settings)
    }

    fn promises(&self, settings: &Value) -> Promises {
        let shed = find(settings["shed"].as_str().unwrap_or_default());
        Promises {
            versions: shed.is_ok_and(|shed| shed.now().keeps.is_some()),
            guarded: true,
        }
    }

    fn place(&self, settings: &Value) -> String {
        settings["shed"].to_string()
    }

    async fn list(&self, cx: &Cx, at: &str, next: Option<&str>) -> Did<Listed> {
        let its = enter(cx).await?;
        let (listed, slow) = {
            let mut shed = its.now();
            shed.lists += 1;
            if shed.endless {
                let next = Some(format!("{}", shed.lists));
                return Ok(Listed {
                    next,
                    ..Listed::default()
                });
            }
            if shed.blank.as_deref() == Some(at) {
                return Ok(Listed::default());
            }
            let at = &*shed.real(at);
            if !shed.has_folder(at) {
                return Err(Error::not_found("the folder"));
            }
            let below = match at {
                "" => String::new(),
                at => format!("{at}/"),
            };
            let inside = |path: &&String| {
                let rest = path.strip_prefix(&below);
                rest.is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))
            };
            let all = shed.things.keys().filter(inside);
            let rest = all.filter(|path| next.is_none_or(|next| path.as_str() > next));
            let page: Vec<_> = rest.take(shed.page).cloned().collect();
            let listed = Listed {
                next: page.last().filter(|_| page.len() == shed.page).cloned(),
                things: page.iter().filter_map(|path| shed.there(path)).collect(),
                unsure: vec![],
            };
            (listed, shed.slow)
        };
        tokio::time::sleep(slow).await;
        Ok(listed)
    }

    async fn look(&self, cx: &Cx, at: &str) -> Did<Option<There>> {
        let its = enter(cx).await?;
        let (there, slow) = {
            let mut shed = its.now();
            shed.looks += 1;
            if let Some((_, then)) = shed.on_look.take_if(|(path, _)| path == at) {
                then();
            }
            (shed.there(at), shed.slow)
        };
        tokio::time::sleep(slow).await;
        Ok(there)
    }

    async fn read(&self, cx: &Cx, at: &str, version: &str, from: u64) -> Did<Body> {
        let shed = enter(cx).await?;
        let mut shed = shed.now();
        shed.reads += 1;
        let number: u64 = version.strip_prefix('v').unwrap().parse().unwrap();
        let kept = shed
            .keeps
            .as_ref()
            .and_then(|all| all.get(&(at.to_owned(), number)));
        let bytes = match (kept, shed.things.get(&shed.real(at))) {
            (Some(bytes), _) => bytes.clone(),
            (None, Some(Some((bytes, now)))) if *now == number => bytes.clone(),
            (None, Some(Some(_))) => return Err(Error::conflict("the file")),
            _ => return Err(Error::not_found("the file")),
        };
        Ok(Body::of(&bytes[(from as usize).min(bytes.len())..]))
    }

    async fn write(&self, cx: &Cx, put: Put) -> Did<There> {
        let shed = enter(cx).await?;
        let mut bytes = Vec::new();
        let read = put.from.open(0).await?.from.read_to_end(&mut bytes).await;
        read.map_err(|e| Error::broken(e.to_string()))?;
        assert_eq!(bytes.len() as u64, put.bytes);
        let mut shed = shed.now();
        shed.may_write(&put.at)?;
        let folder = put.at.rsplit_once('/').map_or("", |(folder, _)| folder);
        if !shed.has_folder(folder) {
            return Err(Error::not_found("the folder"));
        }
        let now = shed.there(&put.at);
        let fits = match (&put.over, &now) {
            (Over::Nothing, None) => true,
            (
                Over::Version(version),
                Some(There {
                    file: Some(file), ..
                }),
            ) => file.version == *version,
            _ => false,
        };
        if !fits {
            return Err(Error::conflict("the file"));
        }
        shed.takes(&put.at);
        shed.put(&put.at, &String::from_utf8(bytes).unwrap());
        shed.answered()?;
        Ok(shed.there(&put.at).unwrap())
    }

    async fn make_folder(&self, cx: &Cx, at: &str) -> Did<()> {
        let shed = enter(cx).await?;
        let mut shed = shed.now();
        shed.may_write(at)?;
        if !shed.has_folder(at.rsplit_once('/').map_or("", |(folder, _)| folder)) {
            return Err(Error::not_found("the folder"));
        }
        match shed.things.get(&shed.real(at)) {
            Some(Some(_)) => return Err(Error::conflict("the folder")),
            Some(None) => {}
            None => shed.folder(at),
        }
        shed.answered()
    }

    async fn rename(&self, cx: &Cx, from: &str, to: &str, what: Seen<'_>) -> Did<()> {
        let shed = enter(cx).await?;
        let mut shed = shed.now();
        shed.may_write(from)?;
        let there = shed.there(from);
        let is_it = there.is_some_and(|there| match (what, there.file) {
            (Seen::Folder, None) => true,
            (Seen::File(version), Some(file)) => file.version == version,
            _ => false,
        });
        match (is_it, shed.things.contains_key(to)) {
            (false, _) => return Err(Error::not_found("it")),
            (true, true) => return Err(Error::conflict("it")),
            (true, false) => {
                if !shed.has_folder(to.rsplit_once('/').map_or("", |(folder, _)| folder)) {
                    return Err(Error::not_found("the folder"));
                }
                if format!("{to}/").starts_with(&format!("{from}/")) {
                    return Err(Error::bad_input("file", "is inside itself"));
                }
                shed.rename(from, to);
            }
        }
        shed.answered()
    }

    async fn remove(&self, cx: &Cx, at: &str, what: Seen<'_>) -> Did<()> {
        let shed = enter(cx).await?;
        let mut shed = shed.now();
        shed.may_write(at)?;
        let below = format!("{at}/");
        match (what, shed.there(at)) {
            (_, None) => {}
            (Seen::Folder, Some(There { file: None, .. })) => {
                if shed.things.keys().any(|path| path.starts_with(&below)) {
                    return Err(Error::conflict("the folder"));
                }
                shed.remove(at);
            }
            (
                Seen::File(version),
                Some(There {
                    file: Some(file), ..
                }),
            ) if file.version == version => {
                shed.takes(at);
                shed.remove(at);
            }
            _ => return Err(Error::conflict("the file")),
        }
        shed.answered()
    }
}
