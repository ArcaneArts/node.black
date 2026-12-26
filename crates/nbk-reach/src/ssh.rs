//! Signing in over SSH, and a channel to one subsystem.

use crate::dial::{To, gone, wrong};
use crate::{Allowed, How, Place, Reach, Secrets};
use nbk_driver::{Error, Result, Server, SignIn, Wire, async_trait};
use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse as Asked, Msg};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, decode_secret_key};
use russh::{ChannelMsg, ChannelStream, MethodKind};
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::timeout;
use zeroize::Zeroizing;

/// How often a server is asked whether it is still there, and how often it may not
/// answer.
const ALIVE: Duration = Duration::from_secs(20);
const MISSES: usize = 3;
/// How many times a server may ask something before it lets somebody in.
const QUESTIONS: usize = 5;

/// Looks at the key of the server, before anything secret goes there.
struct Look {
    known: Option<String>,
    shown: Arc<Mutex<Option<String>>>,
}

impl client::Handler for Look {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> std::result::Result<bool, Self::Error> {
        let print = match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.fingerprint(HashAlg::Sha256),
            PublicKeyOrCertificate::Certificate(cert) => {
                cert.public_key().fingerprint(HashAlg::Sha256)
            }
        };
        let print = print.to_string();
        let same = self.known.as_ref().is_none_or(|known| *known == print);
        *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = Some(print);
        Ok(same)
    }
}

/// `SHA256:abc`, also if somebody left out the beginning.
fn tidy(print: &str) -> String {
    let print = print.trim();
    match print.starts_with("SHA256:") {
        true => print.to_owned(),
        false => format!("SHA256:{print}"),
    }
}

pub(crate) async fn open(
    reach: &Reach,
    to: &Server,
    sign_in: &SignIn,
    allowed: &Allowed,
    secrets: &dyn Secrets,
) -> Result<(Box<dyn Wire>, String)> {
    let at = To {
        host: &to.host,
        port: to.port,
        shown: &to.host,
    };
    let patience = reach.limits.connect;
    let dialed = reach.dial(at, allowed).await?;
    let config = client::Config {
        keepalive_interval: Some(ALIVE),
        keepalive_max: MISSES,
        ..client::Config::default()
    };
    let shown = Arc::default();
    let look = Look {
        known: sign_in.known.as_deref().map(tidy),
        shown: Arc::clone(&shown),
    };
    let talk = client::connect_stream(Arc::new(config), dialed.stream, look);
    let talk = timeout(patience, talk).await.map_err(|_| gone(at.shown))?;
    let key = shown.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let mut talk = match talk {
        Ok(talk) => talk,
        Err(russh::Error::UnknownKey) => {
            return Err(Error::bad_input(
                "server_key",
                format!(
                    "{} shows another key than before: {}. If somebody set it up again, empty \
                     \"Key of the server\" to take the new one. If nobody did, it may be another \
                     server",
                    at.shown,
                    key.unwrap_or_default()
                ),
            ));
        }
        Err(russh::Error::NoCommonAlgo { .. }) => {
            return Err(wrong(format!(
                "{} and we found no encryption that both know",
                at.shown
            )));
        }
        Err(_) => return Err(gone(at.shown)),
    };
    let real = |text: &Option<String>| -> Result<Option<Zeroizing<String>>> {
        let Some(text) = text else { return Ok(None) };
        let place = Place {
            host: &to.host,
            safe: true,
        };
        let filled = secrets.fill(text.as_bytes(), place, How::Plain);
        let filled = filled.map_err(|e| Error::bad_input("password", e.to_string()))?;
        let filled = filled.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        Ok(filled.map(Zeroizing::new))
    };
    let let_in = async {
        if let Some(key) = real(&sign_in.key)? {
            let phrase = real(&sign_in.phrase)?;
            if with_key(&mut talk, &sign_in.user, &key, phrase.as_ref()).await? {
                return Ok(true);
            }
        }
        let password = real(&sign_in.password)?;
        with_password(&mut talk, &sign_in.user, password.as_ref()).await
    };
    let let_in = timeout(patience, let_in).await;
    if !let_in.map_err(|_| gone(at.shown))?? {
        let why = "the server does not know this name and password, or this key";
        return Err(Error::bad_input("password", why));
    }
    let begun = async {
        let mut channel = talk.channel_open_session().await?;
        let name = sign_in.subsystem.as_str();
        channel.request_subsystem(true, name).await?;
        loop {
            match channel.wait().await {
                Some(ChannelMsg::Success) => return Ok(Some(channel)),
                Some(ChannelMsg::Failure | ChannelMsg::Close | ChannelMsg::Eof) | None => {
                    return Ok(None);
                }
                Some(_) => {}
            }
        }
    };
    let begun: std::result::Result<_, russh::Error> =
        timeout(patience, begun).await.map_err(|_| gone(at.shown))?;
    let channel = begun.map_err(|_| gone(at.shown))?.ok_or_else(|| {
        let name = sign_in.subsystem.to_uppercase();
        wrong(format!("{} does not offer {name} to this user", at.shown))
    })?;
    let line = Line {
        stream: channel.into_stream(),
        _talk: talk,
    };
    Ok((Box::new(line), key.unwrap_or_default()))
}

/// A key that was pasted into a field for one line, or typed into a command, lost the
/// breaks between its lines. They are needed after the first one and before the last.
fn in_lines(key: &str) -> Zeroizing<String> {
    let key = key.trim();
    let parts = || {
        let rest = key.strip_prefix("-----BEGIN ")?;
        let (name, rest) = rest.split_once("-----")?;
        let (inside, end) = rest.split_once("-----END ")?;
        Some((name, inside, end))
    };
    match parts().filter(|_| !key.contains('\n')) {
        Some((name, inside, end)) => {
            let inside = Zeroizing::new(inside.split_whitespace().collect::<Vec<_>>().join("\n"));
            let inside = inside.as_str();
            Zeroizing::new(format!(
                "-----BEGIN {name}-----\n{inside}\n-----END {end}\n"
            ))
        }
        None => Zeroizing::new(format!("{key}\n")),
    }
}

fn hung_up(_: russh::Error) -> Error {
    Error::Unavailable {
        what: "the server".into(),
    }
}

async fn with_key(
    talk: &mut Handle<Look>,
    user: &str,
    key: &str,
    phrase: Option<&Zeroizing<String>>,
) -> Result<bool> {
    let key = in_lines(key);
    let key = decode_secret_key(&key, phrase.map(|phrase| phrase.as_str()));
    let key = key.map_err(|_| {
        let why = match phrase {
            None => "cannot be read. Is it locked with a password of its own?",
            Some(_) => "cannot be read. Is its password right?",
        };
        Error::bad_input("key", why)
    })?;
    let hash = talk.best_supported_rsa_hash().await.map_err(hung_up)?;
    let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash.flatten());
    let done = talk.authenticate_publickey(user, key).await;
    Ok(matches!(done.map_err(hung_up)?, AuthResult::Success))
}

async fn with_password(
    talk: &mut Handle<Look>,
    user: &str,
    password: Option<&Zeroizing<String>>,
) -> Result<bool> {
    let Some(password) = password else {
        let done = talk.authenticate_none(user).await;
        return Ok(matches!(done.map_err(hung_up)?, AuthResult::Success));
    };
    let done = talk.authenticate_password(user, password.as_str()).await;
    match done.map_err(hung_up)? {
        AuthResult::Success => return Ok(true),
        AuthResult::Failure {
            remaining_methods, ..
        } if remaining_methods.contains(&MethodKind::KeyboardInteractive) => {}
        AuthResult::Failure { .. } => return Ok(false),
    }
    // Many boxes at home ask for the password this way and no other.
    let begun = talk.authenticate_keyboard_interactive_start(user, None);
    let mut asked = begun.await.map_err(hung_up)?;
    for _ in 0..QUESTIONS {
        asked = match asked {
            Asked::Success => return Ok(true),
            Asked::Failure { .. } => return Ok(false),
            Asked::InfoRequest { prompts, .. } => {
                // What is not shown while somebody types it is the password.
                let answers = prompts.iter().map(|prompt| match prompt.echo {
                    true => String::new(),
                    false => password.to_string(),
                });
                let answers = answers.collect();
                let next = talk.authenticate_keyboard_interactive_respond(answers);
                next.await.map_err(hung_up)?
            }
        };
    }
    Ok(false)
}

/// The channel, with the connection that it is on.
struct Line {
    stream: ChannelStream<Msg>,
    /// It hangs up when this is dropped.
    _talk: Handle<Look>,
}

impl AsyncRead for Line {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, into)
    }
}

impl AsyncWrite for Line {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, bytes)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

#[async_trait]
impl Wire for Line {
    async fn protect(&mut self) -> Result<()> {
        Err(Error::broken("this connection is protected already"))
    }
}
