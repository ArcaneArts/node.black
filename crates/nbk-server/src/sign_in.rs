//! Signing in and out: `POST /auth/{step}`. And what anybody may know before
//! that: `GET /auth/about`.
//!
//! Everything here ends in a connection, which the core keeps and can cut off.
//! A browser gets its key in a cookie that no script can read. An app that says
//! its name gets the key itself.

use crate::arriving::Arriving;
use crate::connect::{self, Picked};
use crate::cookies::{self, KNOWN, SESSION};
use crate::door::{Door, hex, random_id};
use crate::guard::{Network, Who};
use crate::origin;
use crate::passkeys::Kept;
use crate::password::{self, Line};
use crate::reply::{Fail, Reply, ok};
use crate::serve;
use axum::extract::{Path, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use nbk_core::op::{Connections, GetMe, SetConnection};
use nbk_core::{
    Admit, Caller, Connection, ConnectionKind, Error, Hidden, Limits, SINCE, SPEAKS, Time, User,
    UserId, UserState, name_key,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use url::Url;
use webauthn_rs::prelude::{PublicKeyCredential, RegisterPublicKeyCredential};

/// The most anybody may send here. Strangers do, and it is held in memory. The
/// answer of a passkey is the largest, with a few thousand bytes.
pub(crate) const LARGEST: usize = 64 << 10;
/// How long a browser stays signed in.
const SESSION_LASTS: Duration = Duration::from_secs(90 * 24 * 3600);
/// How long we remember a browser, which is as long as browsers allow.
const KNOWN_LASTS: Duration = Duration::from_secs(400 * 24 * 3600);
/// How many browsers we remember for one user.
const KNOWN_MOST: usize = 30;
/// How long after signing in someone may change how they sign in.
const FRESH: Duration = Duration::from_secs(10 * 60);

/// What we keep about a user. The core stores these and shows them to nobody.
const PASSWORD: &str = "password";
const PASSKEYS: &str = "passkeys";
const BROWSERS: &str = "browsers";

/// A browser that signed in before.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Browser {
    /// Of what is in its cookie.
    hash: String,
    until: Time,
}

fn now() -> Time {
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
    from: Network,
}

/// `/auth/about`: that this is node.black, what it speaks, and how to sign in.
///
/// Anybody can ask, so it says nothing about whose server this is.
pub(crate) async fn about(State(door): State<Arc<Door>>, request: Request) -> Response {
    let mut ways = vec!["password"];
    // A passkey belongs to a name, and there are none for a number.
    if has_name(door.address(), &request) {
        ways.push("passkey");
    }
    ok(&json!({ "node_black": { "speaks": SPEAKS, "since": SINCE }, "ways": ways }))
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
        from: serve::from(&parts.extensions, &parts.headers).into(),
        door,
        parts,
    };
    let body = Arriving(body).small(LARGEST).await?;
    match step.as_str() {
        "password" => visit.password(read(&body)?).await,
        "passkey" => visit.passkey(read(&body)?).await,
        "passkey_answer" => visit.passkey_answer(read(&body)?).await,
        "invitation" => visit.invitation(read(&body)?).await,
        "accept" => visit.accept(read(&body)?).await,
        "ways" => visit.ways(read(&body)?).await,
        "prove" => visit.prove(read(&body)?).await,
        "set_password" => visit.set_password(read(&body)?).await,
        "new_passkey" => visit.new_passkey(read(&body)?).await,
        "new_passkey_answer" => visit.new_passkey_answer(read(&body)?).await,
        "remove_passkey" => visit.remove_passkey(read(&body)?).await,
        "connect_request" => visit.connect_request(read(&body)?).await,
        "connect_answer" => visit.connect_answer(read(&body)?).await,
        "link_password" => visit.link_password(read(&body)?).await,
        "sign_out" => visit.sign_out(read(&body)?).await,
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
struct WithPassword {
    /// The name of their folder.
    user: String,
    password: Hidden,
    /// For an app: what to call it. It gets a key and no cookie.
    app: Option<String>,
}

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
struct Code {
    code: Hidden,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Accept {
    code: Hidden,
    password: Hidden,
    app: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prove {
    password: Hidden,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetPassword {
    password: Hidden,
    /// Also sign out every other browser and device.
    #[serde(default)]
    sign_out_others: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewPasskey {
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
struct RemovePasskey {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkPassword {
    /// The connection that is the link.
    id: String,
    /// Left out, it needs none any more.
    password: Option<Hidden>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectRequest {
    id: String,
}

/// A person who is signed in, and may look after their own account.
struct Person {
    user: User,
    caller: Caller,
    through: Connection,
}

/// How somebody showed who they are. It can be taken away while they are on
/// their way in, so it is looked at again when they are let in.
enum Shown {
    /// A password, by the hash it was compared with.
    Password(String),
    /// A passkey, by its ID.
    Passkey(String),
}

/// The same words whatever was wrong, so nobody learns who has an account.
fn wrong() -> Fail {
    let error = Error::refused("the name or the password is wrong");
    Fail::with(error, StatusCode::UNAUTHORIZED)
}

fn damaged(e: serde_json::Error) -> Error {
    Error::broken(format!("how a user signs in: {e}"))
}

/// Uses an invitation up, with a new way to sign in. The only place that does.
///
/// Two people can have the same link open. The one who comes second must leave
/// nothing behind, or they could sign in as the first one later. So finding out
/// whether it still counts, storing the new way in and using the invitation up
/// are one step here, and it is finished even if the browser is gone.
async fn use_up(
    door: Arc<Door>,
    code: Hidden,
    what: &'static str,
    change: impl FnOnce(Value) -> serde_json::Result<Value> + Send + 'static,
) -> Reply<User> {
    let done = crate::see_through(async move {
        let _alone = door.changing.lock().await;
        let accounts = &door.accounts;
        let user = accounts.invited(code.reveal()).await?;
        if user.state == UserState::New {
            // Nobody has been in this account, so nobody can have a way in. What
            // is there was left by a server that died in the middle of this.
            for left in [PASSWORD, PASSKEYS] {
                accounts.set_secret(&user.id, left, Value::Null).await?;
            }
        }
        let before = accounts.secret(&user.id, what).await?;
        let after = change(before.clone()).map_err(damaged)?;
        accounts.set_secret(&user.id, what, after).await?;
        let accepted = accounts.accept(code.reveal()).await;
        if accepted.is_err() {
            accounts.set_secret(&user.id, what, before).await?;
        }
        accepted
    });
    Ok(done.await?.map_err(old_invitation)?)
}

/// A code nobody knows is a sign-in that failed, for the core. For whoever opens
/// an old link, "you have to sign in" would make no sense.
fn old_invitation(e: Error) -> Error {
    match e {
        Error::SignedOut => Error::not_found("this invitation"),
        other => other,
    }
}

impl Visit {
    fn headers(&self) -> &HeaderMap {
        &self.parts.headers
    }

    fn page(&self) -> Result<&Url, Error> {
        let page = self.page.as_ref();
        page.ok_or_else(|| Error::unsupported("passkeys outside a browser"))
    }

    // What we keep about a user.

    async fn kept<T: DeserializeOwned>(&self, user: &UserId, name: &str) -> Reply<Option<T>> {
        let value = self.door.accounts.secret(user, name).await?;
        serde_json::from_value(value)
            .map_err(|e| Error::broken(format!("the {name} of a user: {e}")).into())
    }

    async fn keep(&self, user: &UserId, name: &str, value: &impl Serialize) -> Reply<()> {
        let value = serde_json::to_value(value)
            .map_err(|e| Error::broken(format!("the {name} of a user: {e}")))?;
        Ok(self.door.accounts.set_secret(user, name, value).await?)
    }

    async fn passkeys(&self, user: &UserId) -> Reply<Vec<Kept>> {
        Ok(self.kept(user, PASSKEYS).await?.unwrap_or_default())
    }

    // Trying.

    /// What the tries of whoever this is are counted by.
    async fn counted(&self, name: &str, user: Option<&User>) -> Reply<Vec<Who>> {
        if let (Some(user), Some(hash)) = (user, self.known()) {
            let browsers: Option<Vec<Browser>> = self.kept(&user.id, BROWSERS).await?;
            let mut browsers = browsers.into_iter().flatten();
            if browsers.any(|one| one.hash == hash && one.until > now()) {
                return Ok(vec![Who::Known(format!("{} {hash}", user.id))]);
            }
        }
        // By ID if there is one, or both names of a user would count apart.
        let name = match user {
            Some(user) => user.id.to_string(),
            // And by what the core compares, or the count would tell whether two
            // spellings of a name are one account.
            None => hash(&name_key(name)),
        };
        Ok(vec![
            Who::Here(name.clone(), self.from),
            Who::From(self.from),
            Who::Account(name),
        ])
    }

    fn known(&self) -> Option<String> {
        let cookie = cookies::read(self.headers(), KNOWN, self.door.address());
        cookie.map(|cookie| hash(&cookie))
    }

    /// Checks a password. Takes the same time and says the same whether the
    /// name, the password or the account is wrong.
    ///
    /// `inside` is whether they are signed in already.
    async fn check(&self, name: &str, password: &Hidden, inside: bool) -> Reply<(User, Shown)> {
        let user = match self.door.accounts.account(name).await {
            Ok(user) => Some(user),
            Err(Error::NotFound { .. } | Error::BadInput { .. }) => None,
            Err(e) => return Err(e.into()),
        };
        let counted = self.counted(name, user.as_ref()).await?;
        let known = inside || matches!(counted[..], [Who::Known(_)]);
        let line = if known {
            Line::Known
        } else {
            Line::Strangers(self.from)
        };
        // Before the try is counted, because nothing is looked at if it is full.
        let turn = self.door.passwords.line_up(line).map_err(Fail::wait)?;
        let try_it = self.door.guard.may_try(&counted, Instant::now());
        try_it.map_err(Fail::wait)?;
        let hash: Option<String> = match &user {
            Some(user) if user.state == UserState::On && !user.avatar => {
                self.kept(&user.id, PASSWORD).await?
            }
            _ => None,
        };
        let checked = turn.check(password.reveal(), hash.clone());
        match (user, hash, checked.await?) {
            (Some(user), Some(hash), true) => {
                self.door.guard.was_right(&counted);
                Ok((user, Shown::Password(hash)))
            }
            _ => Err(wrong()),
        }
    }

    /// Codes are long, and still nobody gets to try them all day.
    async fn invited(&self, code: &Hidden) -> Reply<User> {
        let counted = [Who::From(self.from)];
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
        let counts = match shown {
            Shown::Password(hash) => {
                let now: Option<String> = self.kept(user, PASSWORD).await?;
                now.as_ref() == Some(hash)
            }
            Shown::Passkey(id) => {
                let have = self.passkeys(user).await?;
                have.iter().any(|one| one.id() == *id)
            }
        };
        if counts { Ok(()) } else { Err(wrong()) }
    }

    // Letting in.

    /// Makes the connection, if what they showed still counts at that moment.
    /// Otherwise somebody who signs in with an old password over and over would
    /// get past whoever is just changing it.
    async fn let_in(&self, user: User, shown: &Shown, app: Option<String>) -> Reply {
        let (name, kind, until) = match (app, &self.page) {
            (Some(app), _) => (app, ConnectionKind::Device, None),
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
        let (connection, key) = {
            let _alone = self.door.changing.lock().await;
            self.still_counts(&user.id, shown).await?;
            let made = self.door.accounts.admit(&user.id, new).await?;
            self.door.proofs.mark(&made.0.id);
            made
        };
        let page = match (&self.page, kind) {
            (Some(page), ConnectionKind::Browser) => page,
            _ => {
                let out = json!({"user": user, "connection": connection, "key": key});
                return Ok(ok(&out));
            }
        };
        let known = self.remember(&user.id).await?;
        let mut out = ok(&json!({"user": user, "connection": connection}));
        for (what, value, lasts) in [(SESSION, key, SESSION_LASTS), (KNOWN, known, KNOWN_LASTS)] {
            let cookie = cookies::set(what, Some((&value, lasts)), page, self.headers())?;
            out.headers_mut().append(header::SET_COOKIE, cookie);
        }
        Ok(out)
    }

    /// Remembers this browser for a user. Gives what goes in its cookie.
    async fn remember(&self, user: &UserId) -> Reply<String> {
        let cookie = cookies::read(self.headers(), KNOWN, self.door.address());
        // Only one that we could have made. Anything else could be a trap.
        let ours = cookie.filter(|c| c.len() == 32 && c.bytes().all(|b| b.is_ascii_hexdigit()));
        let cookie = match ours {
            Some(cookie) => cookie,
            None => random_id()?,
        };
        let _alone = self.door.changing.lock().await;
        let browsers: Option<Vec<Browser>> = self.kept(user, BROWSERS).await?;
        let mut browsers = browsers.unwrap_or_default();
        let hash = hash(&cookie);
        browsers.retain(|one| one.until > now() && one.hash != hash);
        browsers.push(Browser {
            hash,
            until: after(KNOWN_LASTS),
        });
        let over = browsers.len().saturating_sub(KNOWN_MOST);
        browsers.drain(..over);
        self.keep(user, BROWSERS, &browsers).await?;
        Ok(cookie)
    }

    // The steps.

    async fn password(&self, it: WithPassword) -> Reply {
        let (user, shown) = self.check(&it.user, &it.password, false).await?;
        self.let_in(user, &shown, it.app).await
    }

    async fn passkey(&self, _: Nothing) -> Reply {
        let (id, ask) = self.door.passkeys.begin_use(self.page()?)?;
        Ok(ok(&json!({"id": id, "ask": ask})))
    }

    async fn passkey_answer(&self, it: WithPasskey) -> Reply {
        let page = self.page()?;
        let whose = self.door.passkeys.whose(page, &it.answer)?;
        let user = match self.door.accounts.account(whose.as_str()).await {
            Ok(user) if user.state == UserState::On => user,
            Ok(_) | Err(Error::NotFound { .. }) => {
                return Err(Error::refused("this passkey was removed").into());
            }
            Err(e) => return Err(e.into()),
        };
        let shown = {
            let _alone = self.door.changing.lock().await;
            let mut have = self.passkeys(&user.id).await?;
            let passkeys = &self.door.passkeys;
            let (at, key) = passkeys.finish_use(page, &it.id, &it.answer, &have)?;
            have[at].key = key;
            self.keep(&user.id, PASSKEYS, &have).await?;
            Shown::Passkey(have[at].id())
        };
        if !it.prove {
            return self.let_in(user, &shown, None).await;
        }
        let person = self.person().await?;
        if person.user.id != user.id {
            return Err(Error::refused("this passkey belongs to somebody else").into());
        }
        self.is_fresh(&person, &shown).await?;
        Ok(ok(&json!({})))
    }

    async fn invitation(&self, it: Code) -> Reply {
        let user = self.invited(&it.code).await?;
        Ok(ok(&json!({"user": user})))
    }

    async fn accept(&self, it: Accept) -> Reply {
        password::check_new(it.password.reveal())?;
        // Says no before the long work, if it is a no already.
        self.invited(&it.code).await?;
        let hash = self.door.passwords.hash(it.password.reveal()).await?;
        let shown = Shown::Password(hash.clone());
        let new = |_| Ok(hash.into());
        let user = use_up(self.door.clone(), it.code, PASSWORD, new).await?;
        self.let_in(user, &shown, it.app).await
    }

    /// Who is signed in, if they may look after the account. An AI and a script
    /// may not, or whoever has their key could keep the account. Neither may
    /// somebody who acts as someone else.
    async fn person(&self) -> Reply<Person> {
        let caller = self.door.enter(&self.parts, None).await?;
        let me = nbk_core::ask(&*self.door.core, &caller, GetMe {}).await?;
        let kinds = [ConnectionKind::Browser, ConnectionKind::Device];
        let through = me.through.filter(|through| kinds.contains(&through.kind));
        match through {
            Some(through) if me.really.is_none() && !me.user.avatar => Ok(Person {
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
        if !self.door.proofs.fresh(&person.through.id) {
            return Err(Error::Prove.into());
        }
        Ok(person)
    }

    async fn ways(&self, _: Nothing) -> Reply {
        let person = self.person().await?;
        let password: Option<String> = self.kept(&person.user.id, PASSWORD).await?;
        let passkeys = self.passkeys(&person.user.id).await?;
        let passkeys = passkeys.iter();
        let passkeys =
            passkeys.map(|one| json!({"id": one.id(), "name": one.name, "made": one.made}));
        let passkeys: Vec<_> = passkeys.collect();
        Ok(ok(
            &json!({"password": password.is_some(), "passkeys": passkeys}),
        ))
    }

    /// Notes that somebody showed again who they are, if that still counts.
    async fn is_fresh(&self, person: &Person, shown: &Shown) -> Reply<()> {
        let _alone = self.door.changing.lock().await;
        self.still_counts(&person.user.id, shown).await?;
        self.door.proofs.mark(&person.through.id);
        Ok(())
    }

    async fn prove(&self, it: Prove) -> Reply {
        let person = self.person().await?;
        let checked = self.check(person.user.id.as_str(), &it.password, true);
        let (_, shown) = checked.await?;
        self.is_fresh(&person, &shown).await?;
        Ok(ok(&json!({})))
    }

    async fn set_password(&self, it: SetPassword) -> Reply {
        let person = self.fresh().await?;
        password::check_new(it.password.reveal())?;
        let hash = self.door.passwords.hash(it.password.reveal()).await?;
        // Until everybody else is out, so that nobody comes in between.
        let _alone = self.door.changing.lock().await;
        // Somebody may have cut this one off while it waited.
        self.fresh().await?;
        self.keep(&person.user.id, PASSWORD, &hash).await?;
        if it.sign_out_others {
            self.sign_out_others(&person).await?;
        }
        Ok(ok(&json!({})))
    }

    async fn sign_out_others(&self, person: &Person) -> Reply<()> {
        let all = Connections { user: None };
        for one in nbk_core::ask(&*self.door.core, &person.caller, all).await? {
            let signed_in = matches!(one.kind, ConnectionKind::Browser | ConnectionKind::Device);
            if signed_in && one.on && one.id != person.through.id {
                self.cut_off(&person.caller, one.id).await?;
            }
        }
        Ok(())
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

    async fn new_passkey(&self, it: NewPasskey) -> Reply {
        let user = match &it.code {
            Some(code) => self.invited(code).await?,
            None => self.fresh().await?.user,
        };
        let have = self.passkeys(&user.id).await?;
        let (id, ask) = self.door.passkeys.begin_new(self.page()?, &user, &have)?;
        Ok(ok(&json!({"id": id, "ask": ask})))
    }

    async fn new_passkey_answer(&self, it: NewPasskeyAnswer) -> Reply {
        let user = match &it.code {
            Some(code) => self.invited(code).await?,
            None => self.fresh().await?.user,
        };
        let key = self
            .door
            .passkeys
            .finish_new(self.page()?, &it.id, &user.id, &it.answer)?;
        let name = it.name.filter(|name| !name.trim().is_empty());
        let kept = Kept {
            name: name.unwrap_or_else(|| browser(self.headers())),
            made: now(),
            key,
        };
        let id = kept.id();
        let add = move |before| {
            let have: Option<Vec<Kept>> = serde_json::from_value(before)?;
            let mut have = have.unwrap_or_default();
            have.push(kept);
            serde_json::to_value(have)
        };
        if let Some(code) = it.code {
            let user = use_up(self.door.clone(), code, PASSKEYS, add).await?;
            return self.let_in(user, &Shown::Passkey(id), None).await;
        }
        let _alone = self.door.changing.lock().await;
        self.fresh().await?;
        let before = self.door.accounts.secret(&user.id, PASSKEYS).await?;
        let have = add(before).map_err(damaged)?;
        self.keep(&user.id, PASSKEYS, &have).await?;
        Ok(ok(&json!({"id": id})))
    }

    async fn remove_passkey(&self, it: RemovePasskey) -> Reply {
        let _alone = self.door.changing.lock().await;
        let person = self.fresh().await?;
        let user = &person.user.id;
        let password: Option<String> = self.kept(user, PASSWORD).await?;
        let mut have = self.passkeys(user).await?;
        let before = have.len();
        have.retain(|one| one.id() != it.id);
        if have.len() == before {
            return Err(Error::not_found("this passkey").into());
        }
        if have.is_empty() && password.is_none() {
            let why = "this is your only way in. Set a password or add another passkey first";
            return Err(Error::refused(why).into());
        }
        self.keep(user, PASSKEYS, &have).await?;
        Ok(ok(&json!({})))
    }

    /// Sets the password of a link they made, or takes it off.
    async fn link_password(&self, it: LinkPassword) -> Reply {
        let person = self.person().await?;
        let all = nbk_core::ask(&*self.door.core, &person.caller, Connections { user: None });
        let mut links = all.await?.into_iter();
        if !links.any(|one| one.kind == ConnectionKind::Link && one.id == it.id) {
            return Err(Error::not_found("this link").into());
        }
        let hash = match &it.password {
            Some(password) => {
                password::check_new(password.reveal())?;
                self.door.passwords.hash(password.reveal()).await?.into()
            }
            None => Value::Null,
        };
        let accounts = &self.door.accounts;
        let name = nbk_core::link_password(&it.id);
        accounts.set_secret(&person.user.id, &name, hash).await?;
        Ok(ok(&json!({})))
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

/// Which connections showed a moment ago who they are. Only in memory, so after
/// a restart everybody has to show it again.
#[derive(Default)]
pub(crate) struct Proofs(std::sync::Mutex<std::collections::HashMap<String, Instant>>);

impl Proofs {
    fn all(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, Instant>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn mark(&self, connection: &str) {
        let mut all = self.all();
        all.retain(|_, at| at.elapsed() < FRESH);
        all.insert(connection.to_owned(), Instant::now());
    }

    fn fresh(&self, connection: &str) -> bool {
        self.all()
            .get(connection)
            .is_some_and(|at| at.elapsed() < FRESH)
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
