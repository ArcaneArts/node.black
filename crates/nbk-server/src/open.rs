//! Links that show one thing to anybody who has them: `/open/link_…`. The page
//! there is the web app, and what it asks for is below the same address:
//! `/open/link_…/v1/list`. So whatever knows how to talk to a server knows how to
//! talk to a link.
//!
//! The core decides what a link shows. This is the only place that takes the key
//! of one, and it asks for the password if there is one.

use crate::arriving::Arriving;
use crate::cookies;
use crate::door::{Door, hex};
use crate::guard::Who;
use crate::operations;
use crate::origin;
use crate::reply::{Fail, Reply, is_out, ok};
use crate::serve;
use axum::extract::{Path, Request, State};
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use nbk_core::{Caller, Error, Hidden, link_password};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the key of a link starts with.
const LINK: &str = "link_";
/// How long a browser does not have to type the password again.
const REMEMBERED: Duration = Duration::from_secs(12 * 3600);

/// Whether a key is the one of a link, which counts here and nowhere else.
pub(crate) fn is_link(key: &str) -> bool {
    key.starts_with(LINK)
}

/// A link that somebody opened.
struct Opened {
    caller: Caller,
    id: String,
    /// The hash of its password.
    password: Option<String>,
}

impl Opened {
    async fn find(door: &Door, key: &str) -> Reply<Self> {
        let gone = || Error::not_found("this link");
        if !is_link(key) {
            return Err(gone().into());
        }
        // Whether it ended, was taken back or never was one is nobody's business.
        let caller = door.accounts.enter(key, None).await;
        let caller = caller.map_err(|e| if is_out(&e) { gone() } else { e })?;
        let id = caller.connection.clone().ok_or_else(gone)?;
        let name = link_password(&id);
        let kept = door.accounts.secret(&caller.user, &name).await?;
        let password = kept.as_str().map(str::to_owned);
        Ok(Self {
            caller,
            id,
            password,
        })
    }

    fn cookie(&self) -> String {
        format!("nbk_open_{}", self.id)
    }

    /// What a browser gets that knew the password. Nobody can work it out without
    /// the hash, and it ends when there is another password.
    fn pass(&self, password: &str) -> String {
        hex(&Sha256::digest(format!("open {} {password}", self.id)))
    }

    /// Whether this browser knew the password, if there is one.
    fn may(&self, door: &Door, parts: &Parts) -> Reply<()> {
        let Some(password) = &self.password else {
            return Ok(());
        };
        let has = cookies::read(&parts.headers, &self.cookie(), door.address());
        match has == Some(self.pass(password)) {
            true => Ok(()),
            false => Err(Error::Prove.into()),
        }
    }
}

/// `/open/{key}/v1/{operation}`
pub(crate) async fn operation(
    State(door): State<Arc<Door>>,
    Path((key, id)): Path<(String, String)>,
    request: Request,
) -> Reply {
    let (parts, body) = request.into_parts();
    let opened = Opened::find(&door, &key).await?;
    opened.may(&door, &parts)?;
    operations::for_link(&door, &opened.caller, &id, parts, body).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Password {
    password: Hidden,
}

/// `/open/{key}/password`: somebody has the link, and types the password.
pub(crate) async fn password(
    State(door): State<Arc<Door>>,
    Path(key): Path<String>,
    request: Request,
) -> Reply {
    let (parts, body) = request.into_parts();
    let page = origin::page(&parts.headers, door.address());
    let page = page.ok_or_else(|| {
        let error = Error::refused("the password has to come from the page of the link");
        Fail::with(error, StatusCode::FORBIDDEN)
    })?;
    let opened = Opened::find(&door, &key).await?;
    let body = Arriving(body).small().await?;
    let said: Password =
        serde_json::from_slice(&body).map_err(|e| Error::bad_input("body", e.to_string()))?;
    let Some(hash) = &opened.password else {
        return Ok(ok(&json!({})));
    };
    let from = serve::from(&parts.extensions, &parts.headers).into();
    let name = link_password(&opened.id);
    let counted = [
        Who::Here(name.clone(), from),
        Who::From(from),
        Who::Account(name),
    ];
    let try_it = door.guard.may_try(&counted, Instant::now());
    try_it.map_err(Fail::wait)?;
    let checked = door
        .passwords
        .check(said.password.reveal(), Some(hash.clone()));
    if !checked.await? {
        let error = Error::refused("the password is wrong");
        return Err(Fail::with(error, StatusCode::UNAUTHORIZED));
    }
    door.guard.was_right(&counted);
    let value = opened.pass(hash);
    let value = Some((value.as_str(), REMEMBERED));
    let cookie = cookies::set(&opened.cookie(), value, &page, &parts.headers)?;
    let mut out = ok(&json!({}));
    out.headers_mut().append(header::SET_COOKIE, cookie);
    Ok(out)
}
