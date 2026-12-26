//! Signing in and out: `POST /auth/{step}`. And what anybody may know before
//! that: `GET /auth/about`.
//!
//! There are no passwords. Somebody comes in with a passkey, with a code from an
//! app, with one of the codes they kept for a bad day, with an invitation, or
//! because they say yes on a phone they are signed in on.
//!
//! Everything here ends in a connection, which the core keeps and can cut off.
//! A browser gets its key in a cookie that no script can read. An app that says
//! its name gets the key itself.

use crate::arriving::Arriving;
use crate::authenticator::{self, Tried, Typed, try_code};
use crate::beside::{self, Heard, Wants, Yes};
use crate::connect::{self, Picked};
use crate::cookies::{self, KNOWN, SESSION};
use crate::door::{Door, hex, random_id};
use crate::guard::{Network, Who};
use crate::reply::{Fail, Reply, ok};
use crate::{codes, origin, passkeys, picture, serve};
use axum::extract::{Path, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use nbk_core::op::{Connections, GetMe, SetConnection};
use nbk_core::{
    Admit, Caller, Connection, ConnectionKind, Error, Hidden, Limits, Passkey, SINCE, SPEAKS, Time,
    User, UserId, UserState, WayIn, name_key,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use url::Url;
use webauthn_rs::prelude::{PublicKeyCredential, RegisterPublicKeyCredential};

/// The most anybody may send here. Strangers do, and it is held in memory. The
/// answer of a passkey is the largest, with a few thousand bytes.
pub(crate) const LARGEST: usize = 64 << 10;
/// How long a browser stays signed in.
pub(crate) const SESSION_LASTS: Duration = Duration::from_secs(90 * 24 * 3600);
/// How long we remember a browser, which is as long as browsers allow.
const KNOWN_LASTS: Duration = Duration::from_secs(400 * 24 * 3600);
/// How many browsers we remember for one avatar.
const KNOWN_MOST: usize = 30;
/// How long after showing who they are someone may change how they sign in.
const FRESH: Duration = Duration::from_secs(10 * 60);
/// How long we remember that somebody showed who they are. A driver can ask for
/// as much. See [`nbk_driver::Cx::proved`].
const PROVED: Duration = Duration::from_secs(3600);
/// How long the answer to a wrong code takes. Always the same, so that nobody
/// learns from it who has an avatar.
const NO_TAKES: Duration = Duration::from_millis(250);

/// The browsers somebody signed in with before. The core stores this and shows it
/// to nobody.
const BROWSERS: &str = "browsers";

/// A browser that signed in before.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Browser {
    /// Of what is in its cookie.
    hash: String,
    until: Time,
}

pub(crate) fn now() -> Time {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as Time)
}

fn after(time: Duration) -> Time {
    now() + time.as_millis() as Time
}

fn hash(text: &str) -> String {
    hex(&Sha256::digest(text))
}

/// One request to sign in, from a page of ours or from an app.
struct Visit {
    door: Arc<Door>,
    parts: Parts,
    /// The page, if it comes from one.
    page: Option<Url>,
    ip: IpAddr,
}

/// `/auth/about`: that this is node.black, what it speaks, and how to sign in.
///
/// Anybody can ask, so it says nothing about whose server this is. It does say
/// whether nobody has come yet, because then the first page asks for the code from
/// the terminal.
pub(crate) async fn about(State(door): State<Arc<Door>>, request: Request) -> Response {
    let mut ways = Vec::new();
    // A passkey belongs to a name, and there are none for a number.
    if has_name(door.address(), &request) {
        ways.push("passkey");
    }
    ways.extend(["authenticator", "code", "phone"]);
    let mut out = json!({ "node_black": { "speaks": SPEAKS, "since": SINCE }, "ways": ways });
    if door.accounts.is_new().await {
        out["new"] = true.into();
    }
    if door.settings.demo {
        out["demo"] = true.into();
    }
    ok(&out)
}

/// Whether people reach this server by a name, such as `files.example.org` or
/// `localhost`, and not by `192.168.1.20`.
fn has_name(known: Option<&Url>, request: &Request) -> bool {
    if let Some(known) = known {
        return known.domain().is_some();
    }
    let host = request.headers().get(header::HOST);
    let host = host.and_then(|host| host.to_str().ok());
    // HTTP/2 has it in the address and not in a header.
    let host = host.or_else(|| request.uri().authority().map(|all| all.as_str()));
    let url = host.and_then(|host| Url::parse(&format!("http://{host}")).ok());
    url.is_some_and(|url| url.domain().is_some())
}

/// `/auth/{step}`
pub(crate) async fn step(
    State(door): State<Arc<Door>>,
    Path(step): Path<String>,
    request: Request,
) -> Reply {
    let (parts, body) = request.into_parts();
    // Another site could sign somebody in as someone else, and then read what
    // they type there.
    let browser = ["origin", "sec-fetch-site"].map(|name| parts.headers.contains_key(name));
    if browser.contains(&true) && !origin::from_us(&parts.headers, door.address()) {
        let error = Error::refused("this request came from another site");
        return Err(Fail::with(error, StatusCode::FORBIDDEN));
    }
    let visit = Visit {
        page: origin::page(&parts.headers, door.address()),
        ip: serve::from(&parts.extensions, &parts.headers),
        door,
        parts,
    };
    let body = Arriving(body).small(LARGEST).await?;
    match step.as_str() {
        "passkey" => visit.passkey(read(&body)?).await,
        "passkey_answer" => visit.passkey_answer(read(&body)?).await,
        "authenticator" => visit.authenticator(read(&body)?).await,
        "code" => visit.code(read(&body)?).await,
        "ask" => visit.ask(read(&body)?).await,
        "ask_answer" => visit.ask_answer(read(&body)?).await,
        "asked" => visit.asked(read(&body)?).await,
        "say" => visit.say(read(&body)?).await,
        "invitation" => visit.invitation(read(&body)?).await,
        "begin" => visit.begin(read(&body)?).await,
        "ways" => visit.ways(read(&body)?).await,
        "prove" => visit.prove(read(&body)?).await,
        "forget" => visit.forget(read(&body)?).await,
        "new_passkey" => visit.new_passkey(read(&body)?).await,
        "new_passkey_answer" => visit.new_passkey_answer(read(&body)?).await,
        "remove_passkey" => visit.remove_passkey(read(&body)?).await,
        "new_authenticator" => visit.new_authenticator(read(&body)?).await,
        "new_authenticator_answer" => visit.new_authenticator_answer(read(&body)?).await,
        "remove_authenticator" => visit.remove_authenticator(read(&body)?).await,
        "new_codes" => visit.new_codes(read(&body)?).await,
        "connect_request" => visit.connect_request(read(&body)?).await,
        "connect_answer" => visit.connect_answer(read(&body)?).await,
        "sign_out" => visit.sign_out(read(&body)?).await,
        "sign_out_others" => visit.sign_out_others(read(&body)?).await,
        _ => Err(Error::not_found(format!("/auth/{step}")).into()),
    }
}

fn read<T: DeserializeOwned>(body: &[u8]) -> Reply<T> {
    let body = if body.is_empty() { b"{}" } else { body };
    serde_json::from_slice(body).map_err(|e| Error::bad_input("body", e.to_string()).into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WithPasskey {
    /// From the question.
    id: String,
    answer: PublicKeyCredential,
    /// Only show that it is still them, without signing in again.
    #[serde(default)]
    prove: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WithAuthenticator {
    /// The name of their folder.
    user: String,
    /// What their app shows.
    digits: Hidden,
    /// What it shows after that. Needed once somebody has been guessing.
    next: Option<Hidden>,
    /// For an app of ours: what to call it. It gets a key and no cookie.
    app: Option<String>,
}

/// With one of the codes they kept.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WithCode {
    code: Hidden,
    app: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Code {
    code: Hidden,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Begin {
    /// From the terminal.
    code: Hidden,
    organization: String,
    /// What to call whoever is here.
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    /// To show who they are, and not to sign in.
    #[serde(default)]
    prove: bool,
    app: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskAnswer {
    code: String,
    secret: Hidden,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Say {
    code: String,
    yes: bool,
}

/// One of them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prove {
    digits: Option<Hidden>,
    next: Option<Hidden>,
    /// One they kept.
    code: Option<Hidden>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewWay {
    /// An invitation, for someone who has no way in yet.
    code: Option<Hidden>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewPasskeyAnswer {
    id: String,
    answer: RegisterPublicKeyCredential,
    /// What to call it.
    name: Option<String>,
    code: Option<Hidden>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewAuthenticatorAnswer {
    id: String,
    digits: Hidden,
    code: Option<Hidden>,
    app: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemovePasskey {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectRequest {
    id: String,
}

/// A person who is signed in, and may look after their own avatar.
struct Person {
    user: User,
    caller: Caller,
    through: Connection,
}

/// How somebody showed who they are. It can be taken away while they are on
/// their way in, so it is looked at again when they are let in.
enum Shown {
    /// A passkey, by its ID.
    Passkey(String),
    /// An app, by when it was added.
    Authenticator(Time),
    /// A code, which is used up by now, with the hashes of the ones that were left.
    /// Somebody who makes new codes means that whoever has an old one stays out,
    /// also if they used it a moment ago.
    Code(Vec<String>),
    /// The button of a demo, where nobody has anything to lose.
    Nothing,
    /// Somebody said yes on another device.
    Phone(Box<Yes>),
}

/// The same words whatever was wrong, so nobody learns who has an avatar, and
/// whether a code was right that is not enough any more.
fn wrong() -> Fail {
    let why = "the name or the code is wrong. If both are right, somebody may have been guessing. \
               Then it takes two codes: this one and the next";
    Fail::with(Error::refused(why), StatusCode::UNAUTHORIZED)
}

fn over() -> Fail {
    let why = "this way in was taken away a moment ago";
    Fail::with(Error::refused(why), StatusCode::UNAUTHORIZED)
}

fn wrong_code() -> Fail {
    let error = Error::refused("this code is wrong, or was used already");
    Fail::with(error, StatusCode::UNAUTHORIZED)
}

/// A code nobody knows is a sign-in that failed, for the core. For whoever opens
/// an old link, "you have to sign in" would make no sense.
fn old_invitation(e: Error) -> Error {
    match e {
        Error::SignedOut => Error::not_found("this invitation"),
        other => other,
    }
}

/// Gives a way in its ID when the first thing is added to it. `id` is the one it
/// was going to have when somebody began.
fn is_for(way: &mut WayIn, id: String) -> nbk_core::Result<()> {
    if way.id.is_empty() {
        way.id = id;
    }
    Ok(())
}

impl Visit {
    fn headers(&self) -> &HeaderMap {
        &self.parts.headers
    }

    fn network(&self) -> Network {
        self.ip.into()
    }

    fn page(&self) -> Result<&Url, Error> {
        let page = self.page.as_ref();
        page.ok_or_else(|| Error::unsupported("passkeys outside a browser"))
    }

    // Trying.

    /// Whether this browser signed in as them before, and what the tries of
    /// whoever this is are counted by.
    async fn counted(&self, name: &str, user: Option<&User>) -> Reply<(bool, Vec<Who>)> {
        if let (Some(user), Some(hash)) = (user, self.known()) {
            let mut browsers = self.browsers(&user.id).await?.into_iter();
            if browsers.any(|one| one.hash == hash && one.until > now()) {
                let one = Who::Known(format!("{} {hash}", user.id));
                return Ok((true, vec![one]));
            }
        }
        // By ID if there is one, or both names of a user would count apart.
        let name = match user {
            Some(user) => user.id.to_string(),
            // And by what the core compares, or the count would tell whether two
            // spellings of a name are one account.
            None => hash(&name_key(name)),
        };
        Ok((false, vec![Who::From(self.network()), Who::Account(name)]))
    }

    fn known(&self) -> Option<String> {
        let cookie = cookies::read(self.headers(), KNOWN, self.door.address());
        cookie.map(|cookie| hash(&cookie))
    }

    async fn browsers(&self, user: &UserId) -> Reply<Vec<Browser>> {
        let value = self.door.accounts.secret(user, BROWSERS).await?;
        let all: Result<Option<_>, _> = serde_json::from_value(value);
        let all = all.map_err(|e| Error::broken(format!("the browsers of an avatar: {e}")))?;
        Ok(all.unwrap_or_default())
    }

    /// Checks a code from an app. Says the same whether the name, the code or the
    /// avatar is wrong, and as fast.
    ///
    /// `inside` is the connection of somebody who is signed in already.
    async fn check(
        &self,
        name: &str,
        typed: Typed<'_>,
        inside: Option<&Connection>,
    ) -> Reply<(User, Shown)> {
        let began = Instant::now();
        let user = match self.door.accounts.account(name).await {
            Ok(user) => Some(user),
            Err(Error::NotFound { .. } | Error::BadInput { .. }) => None,
            Err(e) => return Err(e.into()),
        };
        let (known, counted) = match inside {
            Some(through) => (true, vec![Who::Known(through.id.clone())]),
            None => self.counted(name, user.as_ref()).await?,
        };
        let try_it = self.door.guard.may_try(&counted, Instant::now());
        try_it.map_err(Fail::wait)?;
        if let Some(user) = user.filter(|user| user.state == UserState::On)
            && let Some(shown) = self.try_code(&user.id, typed, known).await?
        {
            self.door.guard.was_right(&counted);
            return Ok((user, shown));
        }
        tokio::time::sleep_until((began + NO_TAKES).into()).await;
        Err(wrong())
    }

    /// Tries a code, and remembers that it was used or was wrong, in one step. So
    /// two who send the same one at once do not both get in.
    async fn try_code(&self, user: &UserId, typed: Typed<'_>, known: bool) -> Reply<Option<Shown>> {
        let (code, next) = (typed.code.clone(), typed.next.cloned());
        let came = Arc::new(Mutex::new(None));
        let tell = came.clone();
        let change = Box::new(move |way: &mut WayIn| {
            if let Some(kept) = &mut way.authenticator {
                let next = next.as_ref();
                let tried = try_code(kept, &Typed { code: &code, next }, known, now());
                *tell.lock().unwrap_or_else(PoisonError::into_inner) = Some((tried, kept.made));
            }
            Ok(())
        });
        self.door.accounts.change_way_in(user, change).await?;
        let came = *came.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(match came {
            Some((Tried::Right, made)) => Some(Shown::Authenticator(made)),
            _ => None,
        })
    }

    /// Uses up a code that somebody kept, and says whose it was. With `only`, it has
    /// to be one of theirs, and nothing happens to one of somebody else's.
    async fn kept_code(&self, code: &Hidden, only: Option<&UserId>) -> Reply<(User, Shown)> {
        let counted = [Who::From(self.network())];
        let try_it = self.door.guard.may_try(&counted, Instant::now());
        try_it.map_err(Fail::wait)?;
        let hash = codes::hash(code.reveal());
        let user = match self.door.accounts.with_code(&hash).await {
            Ok(user) if user.state == UserState::On && only.is_none_or(|id| user.id == *id) => user,
            Ok(_) | Err(Error::SignedOut) => return Err(wrong_code()),
            Err(e) => return Err(e.into()),
        };
        self.door.guard.was_right(&counted);
        let stays = self.door.settings.demo;
        let left = Arc::new(Mutex::new(None));
        let tell = left.clone();
        let change = Box::new(move |way: &mut WayIn| {
            if !stays {
                way.use_code(&hash)?;
            }
            *tell.lock().unwrap_or_else(PoisonError::into_inner) = Some(way.codes.clone());
            Ok(())
        });
        let done = self.door.accounts.change_way_in(&user.id, change).await;
        let left = std::mem::take(&mut *left.lock().unwrap_or_else(PoisonError::into_inner));
        match (done, left) {
            (Ok(()), left) => Ok((user, Shown::Code(left.unwrap_or_default()))),
            // It was right, and nobody could let anybody in again without it.
            (Err(Error::Refused { .. }), Some(_)) => {
                let why = format!(
                    "this code is the last way in of the only Admin, so it is not used up. On the \
                     computer with the server, `nbk serve --let-in {}` makes a link that lets \
                     them in",
                    user.handle
                );
                Err(Error::refused(why).into())
            }
            (Err(Error::Refused { .. }), None) => Err(wrong_code()),
            (Err(e), _) => Err(e.into()),
        }
    }

    /// Codes are long, and still nobody gets to try them all day.
    async fn invited(&self, code: &Hidden) -> Reply<User> {
        let counted = [Who::From(self.network())];
        let try_it = self.door.guard.may_try(&counted, Instant::now());
        try_it.map_err(Fail::wait)?;
        let user = self.door.accounts.invited(code.reveal()).await;
        let user = user.map_err(old_invitation)?;
        self.door.guard.was_right(&counted);
        Ok(user)
    }

    /// Whether what somebody showed still counts. Only means something to whoever
    /// holds `changing`, and until they let go of it.
    async fn still_counts(&self, user: &UserId, shown: &Shown) -> Reply<()> {
        let way = self.door.accounts.way_in(user).await?;
        let counts = match shown {
            Shown::Passkey(id) => way.passkeys.iter().any(|one| one.id == *id),
            Shown::Authenticator(made) => way.authenticator.is_some_and(|one| one.made == *made),
            Shown::Code(left) => way.codes.iter().all(|code| left.contains(code)),
            Shown::Nothing => self.door.settings.demo,
            // The phone may have been cut off since.
            Shown::Phone(yes) => {
                let still = nbk_core::ask(&*self.door.core, &yes.by, GetMe {}).await;
                yes.by.user == *user && still.is_ok()
            }
        };
        if counts { Ok(()) } else { Err(over()) }
    }

    // Letting in.

    /// Makes the connection, if what they showed still counts at that moment.
    /// Otherwise somebody who comes in with an old passkey over and over would get
    /// past whoever is just removing it.
    ///
    /// `codes` are new ones to keep, which are shown this once.
    async fn let_in(
        &self,
        user: User,
        shown: &Shown,
        app: Option<String>,
        codes: Option<Vec<String>>,
    ) -> Reply {
        let (name, kind, until) = match (app, &self.page) {
            (Some(app), _) => (connect::said_name(app)?, ConnectionKind::Device, None),
            (None, Some(_)) => {
                let until = Some(after(SESSION_LASTS));
                (browser(self.headers()), ConnectionKind::Browser, until)
            }
            (None, None) => {
                let why = "is required outside a browser: a name to recognize this by";
                return Err(Error::bad_input("app", why).into());
            }
        };
        let new = Admit {
            name,
            kind,
            limits: Limits::NONE,
            until,
        };
        let proved = match shown {
            Shown::Phone(yes) => yes.proved,
            _ => Instant::now(),
        };
        let (connection, key) = {
            let _alone = self.door.changing.lock().await;
            self.still_counts(&user.id, shown).await?;
            let made = self.door.accounts.admit(&user.id, new).await?;
            self.door.proofs.mark(&made.0.id, proved);
            made
        };
        let mut said = json!({"user": user, "connection": connection});
        if let Some(codes) = codes {
            said["codes"] = json!(codes);
        }
        let page = match (&self.page, kind) {
            (Some(page), ConnectionKind::Browser) => page,
            _ => {
                said["key"] = key.into();
                return Ok(ok(&said));
            }
        };
        let known = self.remember(&user.id).await?;
        let mut out = ok(&said);
        for (what, value, lasts) in [(SESSION, key, SESSION_LASTS), (KNOWN, known, KNOWN_LASTS)] {
            let cookie = cookies::set(what, Some((&value, lasts)), page, self.headers())?;
            out.headers_mut().append(header::SET_COOKIE, cookie);
        }
        Ok(out)
    }

    /// Remembers this browser for an avatar. Gives what goes in its cookie.
    async fn remember(&self, user: &UserId) -> Reply<String> {
        let cookie = cookies::read(self.headers(), KNOWN, self.door.address());
        // Only one that we could have made. Anything else could be a trap.
        let ours = cookie.filter(|c| c.len() == 32 && c.bytes().all(|b| b.is_ascii_hexdigit()));
        let cookie = match ours {
            Some(cookie) => cookie,
            None => random_id()?,
        };
        let _alone = self.door.changing.lock().await;
        let mut browsers = self.browsers(user).await?;
        let hash = hash(&cookie);
        browsers.retain(|one| one.until > now() && one.hash != hash);
        browsers.push(Browser {
            hash,
            until: after(KNOWN_LASTS),
        });
        let over = browsers.len().saturating_sub(KNOWN_MOST);
        browsers.drain(..over);
        let browsers = serde_json::to_value(browsers)
            .map_err(|e| Error::broken(format!("the browsers of an avatar: {e}")))?;
        let accounts = &self.door.accounts;
        accounts.set_secret(user, BROWSERS, browsers).await?;
        Ok(cookie)
    }

    /// Changes how somebody signs in who showed a moment ago who they are.
    async fn change(
        &self,
        change: impl FnOnce(&mut WayIn) -> nbk_core::Result<()> + Send + 'static,
    ) -> Reply<Person> {
        let _alone = self.door.changing.lock().await;
        // Somebody may have cut this one off while it waited.
        let person = self.fresh().await?;
        let accounts = &self.door.accounts;
        let user = &person.user.id;
        accounts.change_way_in(user, Box::new(change)).await?;
        Ok(person)
    }

    /// Uses an invitation up, with a new way to sign in and codes to keep. The core
    /// does all of it or nothing, so two people with the same link leave nothing
    /// behind for each other. It is finished even if the browser is gone.
    async fn accept(
        &self,
        code: Hidden,
        shown: Shown,
        app: Option<String>,
        add: impl FnOnce(&mut WayIn) -> nbk_core::Result<()> + Send + 'static,
    ) -> Reply {
        let (codes, hashes) = codes::to_keep()?;
        let door = self.door.clone();
        let done = crate::see_through(async move {
            let _alone = door.changing.lock().await;
            let change = Box::new(move |way: &mut WayIn| {
                add(way)?;
                way.codes = hashes;
                Ok(())
            });
            door.accounts.accept(code.reveal(), change).await
        });
        let user = done.await?.map_err(old_invitation)?;
        self.let_in(user, &shown, app, Some(codes)).await
    }

    // The steps.

    async fn passkey(&self, _: Nothing) -> Reply {
        let (id, ask) = self.door.passkeys.begin_use(self.page()?, self.network())?;
        Ok(ok(&json!({"id": id, "ask": ask})))
    }

    async fn passkey_answer(&self, it: WithPasskey) -> Reply {
        let page = self.page()?;
        let whose = self.door.passkeys.whose(page, &it.answer)?;
        let user = match self.door.accounts.with_way_in(&whose).await {
            Ok(user) if user.state == UserState::On => user,
            Ok(_) | Err(Error::SignedOut) => {
                return Err(Error::refused("this passkey was removed").into());
            }
            Err(e) => return Err(e.into()),
        };
        let shown = {
            let _alone = self.door.changing.lock().await;
            let have = self.door.accounts.way_in(&user.id).await?.passkeys;
            let passkeys = &self.door.passkeys;
            let (at, key) = passkeys.finish_use(page, &it.id, &it.answer, &have)?;
            let (id, key) = (have[at].id.clone(), passkeys::value(&key)?);
            let used = id.clone();
            let change = Box::new(move |way: &mut WayIn| {
                let mut all = way.passkeys.iter_mut();
                let one = all.find(|one| one.id == used);
                one.ok_or_else(|| Error::refused("this passkey was removed"))?
                    .key = key;
                Ok(())
            });
            self.door.accounts.change_way_in(&user.id, change).await?;
            Shown::Passkey(id)
        };
        if !it.prove {
            return self.let_in(user, &shown, None, None).await;
        }
        let person = self.person().await?;
        if person.user.id != user.id {
            return Err(Error::refused("this passkey belongs to somebody else").into());
        }
        self.is_fresh(&person, &shown).await
    }

    async fn authenticator(&self, it: WithAuthenticator) -> Reply {
        self.has_a_name(it.app.as_ref())?;
        let typed = Typed {
            code: &it.digits,
            next: it.next.as_ref(),
        };
        let (user, shown) = self.check(&it.user, typed, None).await?;
        self.let_in(user, &shown, it.app, None).await
    }

    /// Whether somebody can come in this way at all, before what they show is used up.
    /// A code works once.
    fn has_a_name(&self, app: Option<&String>) -> Reply<()> {
        if let Some(app) = app {
            connect::said_name(app.clone())?;
        } else if self.page.is_none() {
            let why = "is required outside a browser: a name to recognize this by";
            return Err(Error::bad_input("app", why).into());
        }
        Ok(())
    }

    async fn code(&self, it: WithCode) -> Reply {
        self.has_a_name(it.app.as_ref())?;
        let (user, shown) = self.kept_code(&it.code, None).await?;
        self.let_in(user, &shown, it.app, None).await
    }

    /// Asks whoever is signed in on another device to say yes. For somebody who is
    /// signed in here already, that is only to show who they are.
    async fn ask(&self, it: Ask) -> Reply {
        let app = it.app.map(connect::said_name).transpose()?;
        let name = app.clone().unwrap_or_else(|| browser(self.headers()));
        let (wants, name) = if it.prove {
            let person = self.person().await?;
            let connection = person.through.id;
            let user = person.user.id;
            (Wants::Proof { user, connection }, person.through.name)
        } else {
            if app.is_none() && self.page.is_none() {
                let why = "is required outside a browser: a name to recognize this by";
                return Err(Error::bad_input("app", why).into());
            }
            (Wants::In { app }, name)
        };
        let (code, secret) = self.door.beside.ask(wants, name, self.ip)?;
        let link = format!(
            "{}/let-in?code={code}",
            connect::here(&self.door, &self.parts)?
        );
        Ok(ok(&json!({
            "code": code,
            "secret": secret,
            "link": link,
            "picture": picture::rows(&link)?,
            "lasts": beside::LASTS.as_secs(),
        })))
    }

    /// Whether somebody said yes. Then whoever asked is in.
    async fn ask_answer(&self, it: AskAnswer) -> Reply {
        let heard = self.door.beside.hear(&it.code, it.secret.reveal())?;
        let (wants, yes) = match heard {
            Heard::Nothing => return Ok(ok(&json!({"waiting": true}))),
            Heard::Yes(wants, yes) => (wants, yes),
        };
        let shown = Shown::Phone(Box::new(yes));
        let Shown::Phone(yes) = &shown else {
            return Err(over());
        };
        match wants {
            Wants::In { app } => {
                let user = self.door.accounts.account(yes.by.user.as_str()).await?;
                if user.state != UserState::On {
                    return Err(over());
                }
                self.let_in(user, &shown, app, None).await
            }
            Wants::Proof { user, connection } => {
                let _alone = self.door.changing.lock().await;
                self.still_counts(&user, &shown).await?;
                self.door.proofs.mark(&connection, yes.proved);
                Ok(ok(&json!({"proved": true})))
            }
        }
    }

    /// What is asking, for whoever scanned it. Only for people here, because it
    /// says where somebody is.
    async fn asked(&self, it: Asked) -> Reply {
        let person = self.person().await?;
        let one = self.door.beside.look(&it.code)?;
        let (proof, theirs) = match &one.wants {
            Wants::In { .. } => (false, true),
            Wants::Proof { user, .. } => (true, *user == person.user.id),
        };
        if !theirs {
            let why = "this is for the avatar of somebody else";
            return Err(Error::refused(why).into());
        }
        Ok(ok(&json!({
            "name": one.name,
            "proof": proof,
            "from": one.from.to_canonical().to_string(),
            "near": Network::from(one.from) == self.network(),
        })))
    }

    /// Says yes or no to it. A yes needs somebody who showed a moment ago who they
    /// are, or a phone that lies around would sign in whoever has it for good.
    async fn say(&self, it: Say) -> Reply {
        let yes = if it.yes {
            let person = self.fresh().await?;
            // Not somebody else's, also if they never looked.
            if let Wants::Proof { user, .. } = self.door.beside.look(&it.code)?.wants
                && user != person.user.id
            {
                let why = "this is for the avatar of somebody else";
                return Err(Error::refused(why).into());
            }
            let ago = self.door.proofs.ago(&person.through.id);
            let proved = ago.and_then(|ago| Instant::now().checked_sub(ago));
            Some(Yes {
                by: person.caller,
                proved: proved.ok_or(Error::Prove)?,
            })
        } else {
            self.person().await?;
            None
        };
        self.door.beside.answer(&it.code, yes)?;
        Ok(ok(&json!({})))
    }

    async fn invitation(&self, it: Code) -> Reply {
        let user = self.invited(&it.code).await?;
        let new = self.door.accounts.is_new().await;
        Ok(ok(&json!({"user": user, "first": new})))
    }

    /// Whoever has the code from the terminal names the organization and
    /// themselves. The code still works after that, for their first way in.
    async fn begin(&self, it: Begin) -> Reply {
        self.invited(&it.code).await?;
        let accounts = &self.door.accounts;
        let begun = accounts.begin(it.code.reveal(), &it.organization, &it.name);
        let user = begun.await.map_err(old_invitation)?;
        Ok(ok(&json!({"user": user})))
    }

    /// Who is signed in, if they may look after the avatar. An AI and a script
    /// may not, or whoever has their key could keep the avatar. Neither may
    /// somebody who acts as someone else.
    async fn person(&self) -> Reply<Person> {
        let caller = self.door.enter(&self.parts, None).await?;
        let me = nbk_core::ask(&*self.door.core, &caller, GetMe {}).await?;
        let kinds = [ConnectionKind::Browser, ConnectionKind::Device];
        let through = me.through.filter(|through| kinds.contains(&through.kind));
        match through {
            Some(through) if me.really.is_none() => Ok(Person {
                user: me.user,
                caller,
                through,
            }),
            _ => {
                let error = Error::refused("only a person who signed in can do this");
                Err(Fail::with(error, StatusCode::FORBIDDEN))
            }
        }
    }

    /// The same, for what would let a thief stay: they have to have shown who
    /// they are a moment ago.
    async fn fresh(&self) -> Reply<Person> {
        let person = self.person().await?;
        let ago = self.door.proofs.ago(&person.through.id);
        if ago.is_none_or(|ago| ago > FRESH) {
            return Err(Error::Prove.into());
        }
        Ok(person)
    }

    async fn ways(&self, _: Nothing) -> Reply {
        let person = self.person().await?;
        let way = self.door.accounts.way_in(&person.user.id).await?;
        let passkeys = way.passkeys.iter();
        let passkeys =
            passkeys.map(|one| json!({"id": one.id, "name": one.name, "made": one.made}));
        let passkeys: Vec<_> = passkeys.collect();
        let authenticator = way.authenticator.map(|one| json!({"made": one.made}));
        Ok(ok(&json!({
            "passkeys": passkeys,
            "authenticator": authenticator,
            "codes": way.codes.len(),
        })))
    }

    /// Notes that somebody showed again who they are, if that still counts.
    async fn is_fresh(&self, person: &Person, shown: &Shown) -> Reply {
        let _alone = self.door.changing.lock().await;
        self.still_counts(&person.user.id, shown).await?;
        self.door.proofs.mark(&person.through.id, Instant::now());
        Ok(ok(&json!({})))
    }

    async fn prove(&self, it: Prove) -> Reply {
        let person = self.person().await?;
        let shown = match (&it.digits, &it.code) {
            (Some(code), None) => {
                let next = it.next.as_ref();
                let user = person.user.id.as_str();
                let typed = Typed { code, next };
                self.check(user, typed, Some(&person.through)).await?.1
            }
            (None, Some(code)) => self.kept_code(code, Some(&person.user.id)).await?.1,
            // Nobody in a demo has anything to lose.
            (None, None) if self.door.settings.demo => Shown::Nothing,
            _ => {
                let why = "is needed: what your app shows, or a code you kept";
                return Err(Error::bad_input("digits", why).into());
            }
        };
        self.is_fresh(&person, &shown).await
    }

    /// Somebody locked what they had open, and may be about to leave. From now on
    /// nothing counts as shown any more, until they show it again.
    async fn forget(&self, _: Nothing) -> Reply {
        let person = self.person().await?;
        self.door.proofs.forget(&person.through.id);
        Ok(ok(&json!({})))
    }

    /// Who gets a new way in, and the ID that a passkey for it remembers.
    async fn whose_new(&self, code: Option<&Hidden>) -> Reply<(User, WayIn)> {
        let user = match code {
            Some(code) => self.invited(code).await?,
            None => self.fresh().await?.user,
        };
        let mut way = self.door.accounts.way_in(&user.id).await?;
        // Whoever comes to an avatar that nobody signs in to is somebody new.
        if user.state == UserState::New || !way.opens() || way.id.is_empty() {
            way = WayIn {
                id: random_id()?,
                ..WayIn::default()
            };
        }
        Ok((user, way))
    }

    async fn new_passkey(&self, it: NewWay) -> Reply {
        let page = self.page()?;
        let (user, way) = self.whose_new(it.code.as_ref()).await?;
        let passkeys = &self.door.passkeys;
        let from = self.network();
        let (id, ask) = passkeys.begin_new(page, from, &user, &way.id, &way.passkeys)?;
        Ok(ok(&json!({"id": id, "ask": ask})))
    }

    async fn new_passkey_answer(&self, it: NewPasskeyAnswer) -> Reply {
        let user = match &it.code {
            Some(code) => self.invited(code).await?,
            None => self.fresh().await?.user,
        };
        let page = self.page()?;
        let passkeys = &self.door.passkeys;
        let (way_id, key) = passkeys.finish_new(page, &it.id, &user.id, &it.answer)?;
        let name = it.name.filter(|name| !name.trim().is_empty());
        let id = passkeys::id(&key);
        let kept = Passkey {
            id: id.clone(),
            name: name.unwrap_or_else(|| browser(self.headers())),
            made: now(),
            key: passkeys::value(&key)?,
        };
        let add = move |way: &mut WayIn| {
            // It remembers one way in, and would open nothing in another.
            if !way.id.is_empty() && way.id != way_id {
                return Err(Error::refused("somebody else was faster. Try again"));
            }
            is_for(way, way_id)?;
            way.passkeys.push(kept);
            Ok(())
        };
        if let Some(code) = it.code {
            return self.accept(code, Shown::Passkey(id), None, add).await;
        }
        self.change(add).await?;
        Ok(ok(&json!({"id": id})))
    }

    async fn remove_passkey(&self, it: RemovePasskey) -> Reply {
        self.change(move |way| {
            let before = way.passkeys.len();
            way.passkeys.retain(|one| one.id != it.id);
            if way.passkeys.len() == before {
                return Err(Error::not_found("this passkey"));
            }
            stays_in(way)
        })
        .await?;
        Ok(ok(&json!({})))
    }

    async fn new_authenticator(&self, it: NewWay) -> Reply {
        let (user, _) = self.whose_new(it.code.as_ref()).await?;
        let (id, secret) = self.door.adding.begin(&user.id)?;
        let here = connect::here(&self.door, &self.parts)?;
        let place = here
            .split_once("://")
            .map_or(here.as_str(), |(_, host)| host);
        let link = authenticator::link(&secret, &user.handle, place);
        Ok(ok(&json!({
            "id": id,
            "secret": secret,
            "link": link,
            "picture": picture::rows(&link)?,
        })))
    }

    /// The app is added once it showed the right code. It takes the place of the
    /// one before, because there can be one.
    async fn new_authenticator_answer(&self, it: NewAuthenticatorAnswer) -> Reply {
        let user = match &it.code {
            Some(code) => self.invited(code).await?,
            None => self.fresh().await?.user,
        };
        let adding = &self.door.adding;
        let kept = adding.finish(&it.id, &user.id, &it.digits, now())?;
        let (made, id) = (kept.made, random_id()?);
        let add = move |way: &mut WayIn| {
            is_for(way, id)?;
            way.authenticator = Some(kept);
            Ok(())
        };
        if let Some(code) = it.code {
            let shown = Shown::Authenticator(made);
            return self.accept(code, shown, it.app, add).await;
        }
        self.change(add).await?;
        Ok(ok(&json!({})))
    }

    async fn remove_authenticator(&self, _: Nothing) -> Reply {
        self.change(|way| {
            if way.authenticator.take().is_none() {
                return Err(Error::not_found("an authenticator app"));
            }
            stays_in(way)
        })
        .await?;
        Ok(ok(&json!({})))
    }

    /// New codes to keep. The ones from before stop working.
    async fn new_codes(&self, _: Nothing) -> Reply {
        let (codes, hashes) = codes::to_keep()?;
        self.change(move |way| {
            way.codes = hashes;
            Ok(())
        })
        .await?;
        Ok(ok(&json!({"codes": codes})))
    }

    async fn sign_out_others(&self, _: Nothing) -> Reply {
        // Until everybody else is out, so that nobody comes in between.
        let _alone = self.door.changing.lock().await;
        let person = self.fresh().await?;
        let all = Connections { user: None };
        for one in nbk_core::ask(&*self.door.core, &person.caller, all).await? {
            let signed_in = matches!(one.kind, ConnectionKind::Browser | ConnectionKind::Device);
            if signed_in && one.on && one.id != person.through.id {
                self.cut_off(&person.caller, one.id).await?;
            }
        }
        Ok(ok(&json!({})))
    }

    async fn cut_off(&self, caller: &Caller, id: String) -> Reply<()> {
        let off = SetConnection {
            id,
            name: None,
            level: None,
            only: None,
            on: Some(false),
        };
        self.door
            .run(caller, nbk_core::Request::from(nbk_core::Op::from(off)))
            .await?;
        Ok(())
    }

    /// What a program wants that sent them here.
    async fn connect_request(&self, it: ConnectRequest) -> Reply {
        self.person().await?;
        connect::question(&self.door, &it.id).await
    }

    /// Lets it in, or not.
    async fn connect_answer(&self, it: Picked) -> Reply {
        let person = match it.yes {
            true => self.fresh().await?,
            false => self.person().await?,
        };
        connect::decide(&self.door, &self.parts, &person.caller, it).await
    }

    /// Cuts this connection off, and forgets it here even if it was cut off
    /// already.
    async fn sign_out(&self, _: Nothing) -> Reply {
        match self.person().await {
            Ok(person) => self.cut_off(&person.caller, person.through.id).await?,
            Err(e) if e.signed_out() => {}
            Err(e) => return Err(e),
        }
        let mut out = ok(&json!({}));
        if let Some(page) = &self.page {
            let gone = cookies::set(SESSION, None, page, self.headers())?;
            out.headers_mut().append(header::SET_COOKIE, gone);
        }
        Ok(out)
    }
}

/// An error if somebody could only come in with codes from now on, which run out.
fn stays_in(way: &WayIn) -> nbk_core::Result<()> {
    if way.lasts() {
        return Ok(());
    }
    let why = "this is your only way in. Add a passkey or an authenticator app first";
    Err(Error::refused(why))
}

/// When each connection last showed who they are. Only in memory, so after a
/// restart everybody has to show it again.
#[derive(Default)]
pub(crate) struct Proofs(Mutex<std::collections::HashMap<String, Instant>>);

impl Proofs {
    fn mark(&self, connection: &str, at: Instant) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, at| at.elapsed() < PROVED);
        all.insert(connection.to_owned(), at);
    }

    fn forget(&self, connection: &str) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(connection);
    }

    /// How long ago that was, if it was within the last hour.
    pub(crate) fn ago(&self, connection: &str) -> Option<Duration> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let ago = all.get(connection)?.elapsed();
        (ago <= PROVED).then_some(ago)
    }
}

/// What to call a browser: `Safari on a Mac`. Only for people to recognize it.
fn browser(headers: &HeaderMap) -> String {
    let agent = headers
        .get(header::USER_AGENT)
        .and_then(|a| a.to_str().ok());
    let agent = agent.unwrap_or_default();
    let find = |all: &[(&str, &'static str)]| {
        let found = all.iter().find(|(part, _)| agent.contains(part));
        found.map(|(_, name)| *name)
    };
    // Each one also names the ones it wants to be taken for, so the order
    // matters.
    let name = find(&[
        ("Edg", "Edge"),
        ("OPR/", "Opera"),
        ("Firefox/", "Firefox"),
        ("FxiOS/", "Firefox"),
        ("CriOS/", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]);
    let on = find(&[
        ("iPhone", "an iPhone"),
        ("iPad", "an iPad"),
        ("Android", "Android"),
        ("Macintosh", "a Mac"),
        ("Windows", "Windows"),
        ("CrOS", "a Chromebook"),
        ("Linux", "Linux"),
    ]);
    match (name, on) {
        (Some(name), Some(on)) => format!("{name} on {on}"),
        (Some(name), None) => name.into(),
        (None, Some(on)) => format!("A browser on {on}"),
        (None, None) => "A browser".into(),
    }
}
