//! A backup's place on another server.

use crate::host::{Mine, Out, random};
use nbk_driver::{Caller, Cx, Node, Value};
use nbk_mount::flat::{Flat, Wrong};
use nbk_reach::{Allowed, Limits, Reach};
use nbk_safe::{Doors, Error, Listed, Result, Target, Way};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::runtime::Runtime;

/// How long to wait before each new try. After the last one the whole backup is tried
/// again later.
const AGAIN: [u64; 5] = [1, 2, 4, 8, 15];
/// How often somebody looks whether the program wants to end.
const LOOK: Duration = Duration::from_millis(50);
/// The folders that a backup has at the top.
const TOP: [&str; 4] = ["packs", "states", "damaged", "new"];

/// Opens places on other servers.
pub struct Offsite {
    reach: Arc<Reach>,
    stop: Arc<AtomicBool>,
    /// One second, unless a test has no time for that.
    second: Duration,
    silence: Duration,
}

impl Offsite {
    /// Whatever is under way ends as soon as `stop` is true.
    pub fn new(stop: Arc<AtomicBool>) -> Self {
        Self {
            reach: Arc::new(Reach::new()),
            stop,
            second: Duration::from_secs(1),
            silence: Duration::from_secs(30),
        }
    }

    /// Waits for `second` where it would wait for a second, and not longer than
    /// `silence` for an answer. For tests.
    #[must_use]
    pub fn hurried(self, second: Duration, silence: Duration) -> Self {
        let limits = Limits {
            connect: silence,
            answer: silence,
            silence,
            ..Limits::default()
        };
        Self {
            reach: Arc::new(Reach::new().limits(limits)),
            second,
            silence,
            ..self
        }
    }

    fn away(&self, way: &Way, known: bool) -> Result<Away> {
        let flat = flat(way)?.hurried(self.silence);
        let (host, port) = flat.server();
        let server = match host.contains(':') {
            true => format!("[{host}]:{port}"),
            false => format!("{host}:{port}"),
        };
        // Whoever chose this server for the backups may use it for them, also one at
        // home. Drivers still may not.
        let allowed = Allowed::new([server]).map_err(|why| input("server", why))?;
        let out = Out {
            reach: self.reach.clone(),
            allowed,
            mine: Arc::new(Mine::new(host, &way.secrets)),
        };
        // Its own, so that it works from any thread, with a server running or without.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("offsite")
            .enable_all()
            .build();
        let runtime = runtime.map_err(|e| Error::Refused(format!("no threads are left: {e}")))?;
        Ok(Away {
            place: flat.is(),
            flat,
            out: Arc::new(out),
            runtime: Some(runtime),
            stop: self.stop.clone(),
            second: self.second,
            answered: AtomicBool::new(known),
        })
    }
}

fn input(field: &str, why: impl Into<String>) -> Error {
    Error::Input {
        field: field.into(),
        why: why.into(),
    }
}

/// The error of a client, for whoever typed something.
fn typed(e: nbk_driver::Error) -> Error {
    match e {
        nbk_driver::Error::BadInput { field, why } => {
            let field = if field == "host" { "server" } else { &*field };
            input(field, why)
        }
        nbk_driver::Error::Unavailable { .. } => input("server", "does not answer"),
        e => Error::Refused(e.to_string()),
    }
}

pub(crate) fn flat(way: &Way) -> Result<Flat> {
    Flat::read(&Value::Object(fields(way))).map_err(typed)
}

fn fields(way: &Way) -> nbk_driver::Fields {
    let all = way.settings.iter();
    let mut all: nbk_driver::Fields = all
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| (name.clone(), Value::from(value.as_str())))
        .collect();
    for (secret, has) in [("key", "has_key"), ("phrase", "has_phrase")] {
        if way.secrets.contains_key(secret) {
            all.insert(has.into(), true.into());
        }
    }
    all
}

/// Amazon has a server for each region, and only the one that a bucket is in takes
/// files for it. Whichever was typed, the region that was found says which.
fn at_amazon(settings: &mut BTreeMap<String, String>) {
    let is_s3 = settings.get("way").is_some_and(|way| way == "s3");
    let server = settings.get("server").map_or("", String::as_str);
    let host = server.trim_start_matches("https://").trim_end_matches('/');
    let amazon = host.is_empty() || host.ends_with(".amazonaws.com");
    let region = settings.get("region").filter(|region| !region.is_empty());
    if let (true, true, Some(region)) = (is_s3, amazon, region) {
        let server = format!("https://s3.{region}.amazonaws.com");
        settings.insert("server".into(), server);
    }
}

impl Offsite {
    /// Signs in for the first time and changes nothing there, for whoever only wants to
    /// read. Also gives the settings with what it found out.
    pub fn look(&self, way: &Way) -> Result<(BTreeMap<String, String>, Box<dyn Target>)> {
        let (settings, away) = self.sign_in(way)?;
        Ok((settings, Box::new(away)))
    }

    fn sign_in(&self, way: &Way) -> Result<(BTreeMap<String, String>, Away)> {
        let first = self.away(way, false)?;
        let cx = first.cx();
        let found = first.wait(Flat::meet(&cx, fields(way)));
        let mut settings = way.settings.clone();
        for (name, value) in found?.map_err(typed)? {
            if let (Value::String(value), false) = (value, name.starts_with("has_")) {
                settings.insert(name, value);
            }
        }
        at_amazon(&mut settings);
        // From here on with what was found out.
        let way = Way {
            settings,
            secrets: way.secrets.clone(),
        };
        let away = self.away(&way, true)?;
        Ok((way.settings, away))
    }
}

impl Doors for Offsite {
    fn name(&self, way: &Way) -> Result<String> {
        Ok(flat(way)?.is())
    }

    fn meet(&self, way: &Way) -> Result<(BTreeMap<String, String>, Box<dyn Target>)> {
        let (settings, away) = self.sign_in(way)?;
        away.again("make a folder", || async {
            away.flat.make(&away.cx(), &TOP).await
        })?;
        Ok((settings, Box::new(away)))
    }

    fn open(&self, way: &Way) -> Result<Box<dyn Target>> {
        Ok(Box::new(self.away(way, false)?))
    }
}

struct Away {
    place: String,
    flat: Flat,
    out: Arc<Out>,
    /// Only empty while this is being dropped.
    runtime: Option<Runtime>,
    stop: Arc<AtomicBool>,
    second: Duration,
    /// Whether it has said anything since this began. If not, it is away, and waiting
    /// for it here would only keep the other places waiting.
    answered: AtomicBool,
}

impl Drop for Away {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            let within = runtime.enter();
            self.flat.hang_up();
            drop(within);
            runtime.shutdown_background();
        }
    }
}

impl Away {
    fn cx(&self) -> Cx {
        let node = Node {
            id: "backup".into(),
            kind: "mount".into(),
            name: "backup".into(),
        };
        // Every question is signed with the time, so it has to be the right one.
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |now| now.as_millis() as i64);
        Cx::new(node, Caller::nobody(), now, self.out.clone())
    }

    /// Waits for something, unless the program ends.
    fn wait<T>(&self, what: impl Future<Output = T>) -> Result<T> {
        let runtime = self.runtime.as_ref().ok_or(Error::Stopped)?;
        runtime.block_on(async {
            tokio::pin!(what);
            loop {
                if self.stop.load(Ordering::Relaxed) {
                    return Err(Error::Stopped);
                }
                if let Ok(done) = tokio::time::timeout(LOOK, &mut what).await {
                    return Ok(done);
                }
            }
        })
    }

    /// Tries something, and again if the server was only busy. Everything that is
    /// asked here can be asked twice: a file is always the same under its name.
    fn again<T, F: Future<Output = std::result::Result<T, Wrong>>>(
        &self,
        what: &str,
        ask: impl Fn() -> F,
    ) -> Result<T> {
        let mut waits = AGAIN.into_iter();
        loop {
            let wrong = match self.wait(ask())? {
                Ok(done) => {
                    self.answered.store(true, Ordering::Relaxed);
                    return Ok(done);
                }
                Err(wrong) => wrong,
            };
            let place = || self.place.clone();
            let name = || {
                what.split_once(' ')
                    .map_or(what, |(_, name)| name)
                    .to_owned()
            };
            match wrong {
                Wrong::Silent => {
                    let known = self.answered.load(Ordering::Relaxed);
                    if let Some(wait) = waits.next().filter(|_| known) {
                        // Not everybody comes back in the same moment.
                        let late = u32::from(random().as_bytes()[0]) * 4;
                        let wait = self.second * wait as u32 + self.second * late / 1000;
                        self.wait(async { tokio::time::sleep(wait).await })?;
                        continue;
                    }
                    let why = "the server does not answer".into();
                    let place = place();
                    return Err(Error::Server { place, why });
                }
                Wrong::Missing => return Err(Error::Missing { what: name() }),
                Wrong::Full => {
                    let (place, why) = (place(), "the server is full".into());
                    return Err(Error::Server { place, why });
                }
                Wrong::NotAllowed => {
                    let (place, what) = (place(), what.to_owned());
                    return Err(Error::NotAllowed { place, what });
                }
                Wrong::Says(why) => {
                    let place = place();
                    return Err(Error::Server { place, why });
                }
            }
        }
    }

    fn keep(&self, name: &str, bytes: &[u8], new: bool) -> Result<()> {
        let put = || self.flat_put(name, bytes, new);
        match self.again(&format!("write {name}"), put) {
            // Then it is not about this one file, and the others will not work either.
            Err(Error::Missing { what }) => Err(Error::Server {
                place: self.place.clone(),
                why: format!("{what} cannot be written, because its folder is gone"),
            }),
            put => put,
        }
    }

    async fn flat_put(
        &self,
        name: &str,
        bytes: &[u8],
        new: bool,
    ) -> std::result::Result<(), Wrong> {
        self.flat.put(&self.cx(), name, bytes, new).await
    }
}

impl Target for Away {
    fn put(&self, name: &str, bytes: &[u8]) -> Result<()> {
        self.keep(name, bytes, false)
    }

    fn put_new(&self, name: &str, bytes: &[u8]) -> Result<()> {
        self.keep(name, bytes, true)
    }

    fn get(&self, name: &str, from: u64, bytes: usize) -> Result<Vec<u8>> {
        self.again(&format!("read {name}"), || async move {
            self.flat.get(&self.cx(), name, from, bytes).await
        })
    }

    fn list(&self, folder: &str) -> Result<Vec<Listed>> {
        let listed = self.again(&format!("list {folder}"), || async move {
            self.flat.list(&self.cx(), folder).await
        })?;
        let listed = listed.into_iter().map(|it| Listed {
            name: it.name,
            bytes: it.bytes,
            at: it.at,
        });
        Ok(listed.collect())
    }

    fn remove(&self, name: &str) -> Result<()> {
        self.again(&format!("remove {name}"), || async move {
            self.flat.remove(&self.cx(), name).await
        })
    }

    fn place(&self) -> String {
        self.place.clone()
    }

    fn is_far(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amazon_has_a_server_for_each_region() {
        let server = |way: &str, server: &str, region: &str| {
            let all = [("way", way), ("server", server), ("region", region)];
            let all = all.map(|(name, value)| (name.to_owned(), value.to_owned()));
            let mut all = BTreeMap::from(all);
            at_amazon(&mut all);
            all["server"].clone()
        };
        let north = "https://s3.eu-north-1.amazonaws.com";
        assert_eq!(server("s3", "", "eu-north-1"), north);
        let wrong = "https://s3.us-east-1.amazonaws.com";
        assert_eq!(server("s3", wrong, "eu-north-1"), north);
        // Nobody else has that.
        let own = "https://s3.example.org";
        assert_eq!(server("s3", own, "eu-north-1"), own);
        assert_eq!(server("s3", wrong, ""), wrong);
        assert_eq!(server("sftp", "nas.home", ""), "nas.home");
    }
}
