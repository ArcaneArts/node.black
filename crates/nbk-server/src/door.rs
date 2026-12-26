//! What every request passes first: who is calling?

use crate::authenticator::Adding;
use crate::beside::Beside;
use crate::connect::Connecting;
use crate::cookies;
use crate::crowd::Crowd;
use crate::crowd::Seat;
use crate::guard::{Guard, fill};
use crate::origin;
use crate::passkeys::Passkeys;
use crate::programs::Programs;
use crate::protocols::Keys;
use crate::relay::Relay;
use crate::reply::{Fail, Reply};
use crate::sign_in::Proofs;
use crate::strangers::Strangers;
use crate::texts::Texts;
use crate::uploads::Uploads;
use crate::web::Web;
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode, header};
use nbk_core::OverSsh;
use nbk_core::op::Read;
use nbk_core::{Accounts, Answer, Bytes, Caller, Contents, Core, Error, Op, Request};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use url::Url;

/// What whoever runs the server can choose.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// The address people use, such as `https://files.example.org`. Only needed
    /// behind a proxy that does not pass on the host it was asked for.
    pub address: Option<Url>,
    /// A folder for uploads that are not finished. It belongs to the server
    /// alone.
    pub uploads: PathBuf,
    /// What seals those, the same at every start. Left out, it is another one each
    /// time, and then uploads that are not finished begin again after a start.
    pub uploads_key: Option<[u8; 32]>,
    /// A folder for what people are typing together and is not in its file yet. It
    /// belongs to the server alone.
    pub texts: PathBuf,
    /// The web app.
    pub web: Web,
    /// Passes calls on, if somebody wants that.
    pub relay: Option<Relay>,
    /// How many can be connected at once. Each takes up an open file, and the
    /// store needs some too, so this has to be well below what the system
    /// allows. Left out, there is no end.
    pub connections: Option<usize>,
    /// How Git gets in over SSH, for people to read. Whoever opens that door as well
    /// says it here.
    pub ssh: Option<OverSsh>,
    /// Whether everybody here is made up. Then the codes that the terminal printed
    /// work as often as somebody likes, and nobody has to show who they are again.
    /// Only `nbk demo` sets this.
    pub demo: bool,
}

/// Everything the doors share.
pub struct Door {
    pub(crate) core: Arc<dyn Core>,
    pub(crate) accounts: Arc<dyn Accounts>,
    pub(crate) settings: Settings,
    pub(crate) uploads: Uploads,
    pub(crate) texts: Texts,
    pub(crate) guard: Guard,
    pub(crate) strangers: Strangers,
    /// Everybody who is connected, whichever way they came.
    pub(crate) crowd: Arc<Crowd>,
    pub(crate) keys: Keys,
    pub(crate) passkeys: Passkeys,
    pub(crate) adding: Adding,
    pub(crate) beside: Beside,
    pub(crate) proofs: Proofs,
    pub(crate) connecting: Connecting,
    pub(crate) programs: OnceLock<Arc<dyn Programs>>,
    /// Held while the ways somebody signs in are read, changed and written.
    pub(crate) changing: tokio::sync::Mutex<()>,
}

/// The header with the time zone of the device that somebody is at.
const ZONE: &str = "nbk-zone";

/// A time zone as somebody sent it. Whether there is one like it is for the core
/// to say. The longest there are have about thirty letters.
pub(crate) fn short(zone: &str) -> Option<String> {
    Some(zone.trim().to_owned()).filter(|zone| !zone.is_empty() && zone.len() <= 64)
}

/// How someone showed who they are.
enum Key {
    /// A key they sent on purpose.
    Sent(String),
    /// A cookie, which a browser sends whether they want to or not.
    Cookie(String),
}

impl Door {
    /// Opens the doors of an organization. Has to be called inside a runtime.
    pub fn new(
        core: Arc<dyn Core>,
        accounts: Arc<dyn Accounts>,
        settings: Settings,
    ) -> io::Result<Arc<Self>> {
        Ok(Arc::new(Self {
            texts: Texts::open(&settings.texts, core.clone())?,
            core,
            accounts,
            uploads: Uploads::open(settings.uploads.clone(), settings.uploads_key)?,
            crowd: Crowd::new(settings.connections),
            settings,
            guard: Guard::default(),
            strangers: Strangers::default(),
            keys: Keys::default(),
            passkeys: Passkeys::default(),
            adding: Adding::default(),
            beside: Beside::default(),
            proofs: Proofs::default(),
            connecting: Connecting::default(),
            programs: OnceLock::new(),
            changing: tokio::sync::Mutex::default(),
        }))
    }

    /// Lets in programs that dial in and stand for a node. Without this, there is
    /// nobody for them to talk to. The first time counts.
    pub fn with_programs(&self, programs: Arc<dyn Programs>) {
        let _ = self.programs.set(programs);
    }

    pub(crate) fn address(&self) -> Option<&Url> {
        self.settings.address.as_ref()
    }

    /// Finds out who is calling. The only way to get a [`Caller`], so a request
    /// that relies on a cookie cannot skip the question where it came from.
    pub(crate) async fn enter(&self, parts: &Parts, act_as: Option<&str>) -> Reply<Caller> {
        let key = match self.key(&parts.headers)? {
            Key::Sent(key) => key,
            Key::Cookie(key) => {
                let looks = matches!(parts.method, Method::GET | Method::HEAD);
                let ours = if looks {
                    !origin::inside_another(&parts.headers)
                } else {
                    origin::from_us(&parts.headers, self.address())
                };
                if !ours {
                    let error = Error::refused("this request came from another site");
                    return Err(Fail::with(error, StatusCode::FORBIDDEN));
                }
                key
            }
        };
        self.let_in(parts, &key, act_as).await
    }

    /// Finds out whose key it is. A connection with one that works belongs here,
    /// and does not have to make room for anybody.
    async fn let_in(&self, parts: &Parts, key: &str, act_as: Option<&str>) -> Reply<Caller> {
        let zone = parts.headers.get(ZONE).and_then(|zone| zone.to_str().ok());
        let caller = self.caller(key, act_as, zone.and_then(short)).await?;
        if let Some(seat) = parts.extensions.get::<Seat>() {
            seat.belongs();
        }
        Ok(caller)
    }

    /// Whoever has this key, with everything we know about them.
    pub(crate) async fn caller(
        &self,
        key: &str,
        act_as: Option<&str>,
        zone: Option<String>,
    ) -> Result<Caller, Error> {
        let mut caller = self.accounts.enter(key, act_as).await?;
        let through = caller.connection.as_deref();
        let proved = through.and_then(|through| self.proofs.ago(through));
        // Whoever acts as somebody else is not them.
        caller.proved = proved.filter(|_| caller.really.is_none());
        caller.zone = zone;
        Ok(caller)
    }

    /// The key for a connection that stays open. Opening one is a `GET`, and a
    /// browser lets any site do that and sends our cookie along. So with a cookie
    /// it has to come from a page of ours, although it only looks.
    pub(crate) async fn key_for_live(&self, parts: &Parts) -> Reply<String> {
        let key = match self.key(&parts.headers)? {
            Key::Sent(key) => key,
            Key::Cookie(key) if origin::from_us(&parts.headers, self.address()) => key,
            Key::Cookie(_) => {
                let error = Error::refused("this request came from another site");
                return Err(Fail::with(error, StatusCode::FORBIDDEN));
            }
        };
        self.let_in(parts, &key, None).await?;
        Ok(key)
    }

    /// A key that was sent counts before a cookie, even if it is wrong.
    fn key(&self, headers: &HeaderMap) -> Result<Key, Error> {
        if let Some(sent) = headers.get(header::AUTHORIZATION) {
            let sent = sent.to_str().ok().and_then(|text| text.split_once(' '));
            return match sent {
                Some((how, key)) if how.eq_ignore_ascii_case("bearer") => {
                    Ok(Key::Sent(key.trim().to_owned()))
                }
                _ => Err(Error::SignedOut),
            };
        }
        let cookie = cookies::read(headers, cookies::SESSION, self.address());
        cookie.map(Key::Cookie).ok_or(Error::SignedOut)
    }

    /// Does an operation to the end, even if the caller hangs up.
    pub(crate) async fn run(&self, caller: &Caller, request: Request) -> Result<Answer, Error> {
        self.texts.settle(&*self.core, caller, &request.op).await;
        let screen = match (&self.settings.relay, &request.op) {
            (Some(relay), Op::JoinCall(join)) => Some((relay, join.screen.clone())),
            _ => None,
        };
        let (core, caller) = (self.core.clone(), caller.clone());
        let done = crate::see_through(async move { core.run(&caller, request).await });
        let mut answer = done.await??;
        // Only the core knows who is in a call, and only a door how to pass it on.
        if let (Some((relay, screen)), Answer::JoinCall(joined)) = (screen, &mut answer) {
            joined.relay = Some(relay.told(&joined.call, &screen));
        }
        // Where people trust what they read, so they can compare it with what `ssh`
        // shows them the first time.
        if let Answer::GetMe(me) = &mut answer {
            me.ssh.clone_from(&self.settings.ssh);
        }
        Ok(answer)
    }

    /// The same for one that takes contents.
    pub(crate) async fn send(
        &self,
        caller: &Caller,
        request: Request,
        bytes: Bytes,
    ) -> Result<Answer, Error> {
        self.texts.settle(&*self.core, caller, &request.op).await;
        let (core, caller) = (self.core.clone(), caller.clone());
        crate::see_through(async move { core.send(&caller, request, bytes).await }).await?
    }

    /// Opens contents, with what somebody is typing in them right now.
    pub(crate) async fn open(
        &self,
        caller: &Caller,
        read: Read,
    ) -> Result<(Contents, Bytes), Error> {
        let op = read.clone().into();
        self.texts.settle(&*self.core, caller, &op).await;
        self.core.open(caller, read).await
    }
}

/// 128 bits nobody can guess, as 32 letters and digits.
pub(crate) fn random_id() -> Result<String, Error> {
    let mut bytes = [0; 16];
    fill(&mut bytes)?;
    Ok(hex(&bytes))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
