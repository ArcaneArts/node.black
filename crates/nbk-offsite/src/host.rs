//! What the clients need from the core, without one: the way out, and passwords that
//! only go to the server they are for.

use async_trait::async_trait;
use nbk_driver::secret::reveal;
use nbk_driver::*;
use nbk_reach::{Allowed, How, Reach, Secrets};
use nbk_store::Secret;
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

/// A shorter one would be found in ordinary words.
const SHORT: usize = 6;

pub(crate) fn random() -> String {
    let mut bytes = [0; 16];
    // Without random numbers nothing could be sealed either.
    let _ = getrandom::fill(&mut bytes);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The passwords for one server. The clients only have stand-ins.
pub(crate) struct Mine {
    /// The name of the server, small.
    server: String,
    /// Each by its name, with its stand-in.
    all: BTreeMap<String, (String, Secret)>,
}

impl Mine {
    pub fn new(server: &str, secrets: &BTreeMap<String, Secret>) -> Self {
        let all = secrets.iter().map(|(name, secret)| {
            let fake = format!("nbk-secret-{}", random());
            (name.clone(), (fake, secret.clone()))
        });
        Self {
            server: tidy(server),
            all: all.collect(),
        }
    }

    /// Whether this is the server they are for. Amazon has the bucket in front of the
    /// name, and another name for each region.
    fn is_for(&self, host: &str) -> bool {
        const AMAZON: &str = ".amazonaws.com";
        let host = tidy(host);
        host == self.server || (host.ends_with(AMAZON) && self.server.ends_with(AMAZON))
    }
}

fn tidy(host: &str) -> String {
    host.trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_lowercase()
}

impl Secrets for Mine {
    fn fill(
        &self,
        bytes: &[u8],
        to: nbk_reach::Place<'_>,
        _: How,
    ) -> io::Result<Option<Vec<u8>>> {
        let mut out: Option<Vec<u8>> = None;
        for (fake, secret) in self.all.values() {
            let real = String::from_utf8_lossy(secret.reveal());
            let Some(filled) = reveal(out.as_deref().unwrap_or(bytes), fake, &real) else {
                continue;
            };
            let no = |why: &str| io::Error::new(io::ErrorKind::PermissionDenied, why.to_owned());
            if !to.safe {
                return Err(no(
                    "the password would go out before the connection is encrypted",
                ));
            }
            if !self.is_for(to.host) {
                return Err(no("the password is for another server"));
            }
            out = Some(filled);
        }
        Ok(out)
    }

    fn address(&self, _: &str) -> Option<String> {
        None
    }

    fn hide(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        let mut out: Option<Vec<u8>> = None;
        for (_, secret) in self.all.values() {
            let real = String::from_utf8_lossy(secret.reveal());
            if real.len() >= SHORT {
                let hidden = reveal(out.as_deref().unwrap_or(bytes), &real, "(hidden)");
                out = hidden.or(out);
            }
        }
        out
    }
}

/// The way out to one server. Nothing else that a client could ask for is here.
pub(crate) struct Out {
    pub reach: Arc<Reach>,
    /// Only this server, if it is in a private network.
    pub allowed: Allowed,
    pub mine: Arc<Mine>,
}

fn none<T>() -> Result<T> {
    Err(Error::unsupported("this without a node"))
}

#[async_trait]
impl Host for Out {
    async fn secret(&self, _: &str, name: &str) -> Result<Option<String>> {
        Ok(self.mine.all.get(name).map(|(fake, _)| fake.clone()))
    }
    async fn connect(&self, _: &str, to: &Server) -> Result<Box<dyn Wire>> {
        let secrets = self.mine.clone();
        self.reach.connect(to, &self.allowed, secrets).await
    }
    async fn connect_ssh(
        &self,
        _: &str,
        to: &Server,
        sign_in: &SignIn,
    ) -> Result<(Box<dyn Wire>, String)> {
        let secrets = self.mine.clone();
        self.reach
            .connect_ssh(to, sign_in, &self.allowed, secrets)
            .await
    }
    async fn mac_for(
        &self,
        _: &str,
        secret: &str,
        host: &str,
        before: &str,
        message: &[u8],
    ) -> Result<[u8; 32]> {
        nbk_reach::mac_for(&*self.mine, secret, host, before, message)
    }
    async fn fetch(&self, _: &str, ask: Ask, _: Option<u64>) -> Result<Answer> {
        let secrets = self.mine.clone();
        self.reach.fetch(ask, &self.allowed, secrets).await
    }
    fn new_id(&self) -> String {
        random()
    }

    async fn record(&self, _: &str, _: &str, _: &str) -> Result<Option<Record>> {
        none()
    }
    async fn records(&self, _: &str, _: &Query) -> Result<Vec<Record>> {
        none()
    }
    async fn everyones(&self, _: &str, _: &Query) -> Result<Vec<(String, Record)>> {
        none()
    }
    async fn tally(
        &self,
        _: &str,
        _: &Query,
        _: Option<&str>,
        _: &[&str],
    ) -> Result<Vec<Tally>> {
        none()
    }
    async fn other(&self, _: &str) -> Result<(Node, Level, Arc<dyn Host>)> {
        none()
    }
    async fn people(&self, _: &str) -> Result<Vec<Person>> {
        none()
    }
    async fn changed(&self, _: &str, _: &str, _: i64, _: usize) -> Result<Vec<Moved>> {
        none()
    }
    async fn save(&self, _: &str, _: Outcome) -> Result<()> {
        none()
    }
    async fn contents(&self, _: &str) -> Result<Option<Body>> {
        none()
    }
    async fn contents_from(&self, _: &str, _: u64) -> Result<Option<(Blob, Body)>> {
        none()
    }
    async fn put_blob(&self, _: &str, _: &str, _: Body) -> Result<Blob> {
        none()
    }
    async fn blob(&self, _: &str, _: &str) -> Result<Body> {
        none()
    }
    async fn settings(&self, _: &str) -> Result<Value> {
        none()
    }
    async fn folder(&self, _: &str) -> Result<PathBuf> {
        none()
    }
    async fn still(&self, _: &str, _: Level) -> Result<()> {
        none()
    }
    async fn lookup(&self, _: &str, _: &str, _: &str) -> Result<Vec<String>> {
        none()
    }
    async fn known(&self, _: &str, _: &str, _: &Value) -> Result<Vec<Known>> {
        none()
    }
    async fn mac(&self, _: &str, _: &str, _: &[u8]) -> Result<Vec<u8>> {
        none()
    }
    async fn key(&self, _: &str, _: &str) -> Result<Vec<u8>> {
        none()
    }
    async fn sign(&self, _: &str, _: &str, _: &[u8]) -> Result<Vec<u8>> {
        none()
    }
    async fn lent(&self, _: &str) -> Result<(Node, Arc<dyn Host>)> {
        none()
    }
    async fn leave(&self, _: &str, _: Arrival, _: Vec<u8>) -> Result<()> {
        none()
    }
    async fn memo(&self, _: &str, _: &str) -> Result<Value> {
        none()
    }
}
