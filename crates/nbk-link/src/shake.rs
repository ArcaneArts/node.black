//! How both ends find out who the other one is.
//!
//! This is [Noise](https://noiseprotocol.org/noise.html), and nothing of our own.
//! It runs inside TLS where there is TLS. It is here as well because many servers
//! are at home without a certificate, and whoever stands in between there could
//! otherwise run programs on every computer.
//!
//! - **Joining** is `XXpsk0`: both send the key they will be known by, and both
//!   have to know the code.
//! - **Coming back** is `IK`: the computer knows the key of the server and sends
//!   its own, encrypted. Each has to have the other half of its key.
//!
//! The first message starts with a version and which of the two it is, so an old
//! program gets an answer it can show.

use crate::{Error, Pair, Pipe, Public, Result, SPEAKS};
use snow::{Builder, HandshakeState, StatelessTransportState};
use std::time::Duration;
use zeroize::Zeroizing;

pub(crate) const BACK: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
const JOIN: &str = "Noise_XXpsk0_25519_ChaChaPoly_BLAKE2s";
/// How long the other side may take for all of this.
const PATIENCE: Duration = Duration::from_secs(15);
/// No message in here is longer.
const LONG: usize = 1024;
/// How long the name of a code is.
const NAMED: usize = 4;

const COMES_BACK: u8 = 1;
const JOINS: u8 = 2;

/// Both know who the other one is, and have keys for this one connection.
pub struct Shaken {
    /// Who the other side is.
    pub them: Public,
    /// The same on both ends and in no other connection. For a log.
    pub id: String,
    pub(crate) keys: StatelessTransportState,
    pub(crate) pipe: Pipe,
}

impl std::fmt::Debug for Shaken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Shaken with {:?}", self.them)
    }
}

pub(crate) fn builder(how: &'static str) -> Result<Builder<'static>> {
    let how = how
        .parse()
        .map_err(|_| Error::Nonsense("no such pattern"))?;
    Ok(Builder::new(how))
}

/// What both must agree on before they start. A message that was meant for the
/// other way in, or for another code, does not open anything here.
fn before(way: u8, code: &str) -> Vec<u8> {
    [
        b"node.black link ".as_slice(),
        &[SPEAKS, way],
        code.as_bytes(),
    ]
    .concat()
}

fn stranger<E>(_: E) -> Error {
    Error::Stranger
}

struct Shaking {
    state: HandshakeState,
    pipe: Pipe,
}

impl Shaking {
    async fn say(&mut self, first: &[u8]) -> Result<()> {
        let mut out = vec![0; LONG];
        let long = self.state.write_message(&[], &mut out).map_err(stranger)?;
        out.truncate(long);
        let whole = [first, &out].concat();
        self.pipe.to.send(whole).await.map_err(|_| Error::Gone)
    }

    async fn hear(&mut self) -> Result<()> {
        let heard = self.pipe.from.recv().await.ok_or(Error::Gone)?;
        // The other side could not go on, and says why in the open. Nobody can
        // know who wrote that, so it is only passed on for a person to read.
        if let Some(why) = heard.strip_prefix(NO) {
            return Err(refusal(why));
        }
        self.take(&heard)
    }

    fn take(&mut self, heard: &[u8]) -> Result<()> {
        let mut out = vec![0; LONG];
        let read = self.state.read_message(heard, &mut out);
        read.map(drop).map_err(stranger)
    }

    fn done(self) -> Result<Shaken> {
        let them = Public::read(self.state.get_remote_static().ok_or(Error::Stranger)?)?;
        let id = crate::keys::hex(&self.state.get_handshake_hash()[..8]);
        let keys = self.state.into_stateless_transport_mode();
        Ok(Shaken {
            them,
            id,
            keys: keys.map_err(stranger)?,
            pipe: self.pipe,
        })
    }
}

/// How a refusal in the open starts. No message of the handshake is this short
/// or starts like this.
const NO: &[u8] = b"no:";

fn refusal(why: &[u8]) -> Error {
    match why {
        [b'v', version] => Error::Version(*version),
        b"code" => Error::Bye(
            "this code does not work. It may be too old, or somebody used it already".into(),
        ),
        _ => Error::Stranger,
    }
}

async fn in_time<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    let done = tokio::time::timeout(PATIENCE, work).await;
    done.unwrap_or(Err(Error::Gone))
}

/// The computer joins, with a code. The answer has the key of the server, to
/// remember and to insist on from then on.
pub async fn join(pipe: Pipe, me: &Pair, code: &crate::Code) -> Result<Shaken> {
    in_time(async {
        let (shared, before) = (code.shared(), before(JOINS, code.name()));
        let state = builder(JOIN)?
            .local_private_key(me.secret())
            .and_then(|it| it.prologue(&before))
            .and_then(|it| it.psk(0, &shared))
            .and_then(Builder::build_initiator)
            .map_err(stranger)?;
        let mut shaking = Shaking { state, pipe };
        let first = [&[SPEAKS, JOINS], code.name().as_bytes()].concat();
        shaking.say(&first).await?;
        shaking.hear().await?;
        shaking.say(&[]).await?;
        shaking.done()
    })
    .await
}

/// The computer comes back to a server it knows.
pub async fn come_back(pipe: Pipe, me: &Pair, server: &Public) -> Result<Shaken> {
    in_time(async {
        let before = before(COMES_BACK, "");
        let state = builder(BACK)?
            .local_private_key(me.secret())
            .and_then(|it| it.prologue(&before))
            .and_then(|it| it.remote_public_key(server.bytes()))
            .and_then(Builder::build_initiator)
            .map_err(stranger)?;
        let mut shaking = Shaking { state, pipe };
        shaking.say(&[SPEAKS, COMES_BACK]).await?;
        shaking.hear().await?;
        shaking.done()
    })
    .await
}

/// What a computer wants that just called.
#[derive(Debug)]
pub enum Coming {
    /// It wants to join, with the code of this name. Whether it knows the rest
    /// of the code shows in [`Joining::let_in`].
    Join(Joining),
    /// It says that it is one we know. It showed that it has the key.
    Back(Shaken),
}

/// A computer that wants to join.
#[derive(Debug)]
pub struct Joining {
    /// The [name](crate::Code::name) of the code it has.
    pub code: String,
    first: Vec<u8>,
    pipe: Pipe,
}

/// The server listens to a computer that just called.
pub async fn answer(mut pipe: Pipe, me: &Pair) -> Result<Coming> {
    in_time(async {
        let heard = pipe.from.recv().await.ok_or(Error::Gone)?;
        let [version, way, rest @ ..] = &*heard else {
            return Err(Error::Nonsense("that is no beginning"));
        };
        if *version != SPEAKS {
            let _ = pipe.to.send([NO, &[b'v', SPEAKS]].concat()).await;
            return Err(Error::Version(*version));
        }
        match *way {
            JOINS => {
                let (code, first) = rest.split_at_checked(NAMED).ok_or(Error::Stranger)?;
                let code = std::str::from_utf8(code).map_err(stranger)?.to_owned();
                let first = first.to_owned();
                Ok(Coming::Join(Joining { code, first, pipe }))
            }
            COMES_BACK => {
                let before = before(COMES_BACK, "");
                let state = builder(BACK)?
                    .local_private_key(me.secret())
                    .and_then(|it| it.prologue(&before))
                    .and_then(Builder::build_responder)
                    .map_err(stranger)?;
                let mut shaking = Shaking { state, pipe };
                shaking.take(rest)?;
                shaking.say(&[]).await?;
                shaking.done().map(Coming::Back)
            }
            _ => Err(Error::Nonsense("that is no way to begin")),
        }
    })
    .await
}

impl Joining {
    /// Lets it in if it knows the whole code. Whoever only knows its name fails
    /// here.
    pub async fn let_in(self, me: &Pair, shared: &Zeroizing<[u8; 32]>) -> Result<Shaken> {
        in_time(async {
            let before = before(JOINS, &self.code);
            let state = builder(JOIN)?
                .local_private_key(me.secret())
                .and_then(|it| it.prologue(&before))
                .and_then(|it| it.psk(0, shared))
                .and_then(Builder::build_responder)
                .map_err(stranger)?;
            let pipe = self.pipe;
            let mut shaking = Shaking { state, pipe };
            if shaking.take(&self.first).is_err() {
                let _ = shaking.pipe.to.send([NO, b"code"].concat()).await;
                return Err(Error::Stranger);
            }
            shaking.say(&[]).await?;
            shaking.hear().await?;
            shaking.done()
        })
        .await
    }

    /// Tells it that there is no such code. The same answer as for a wrong one, so
    /// nobody learns which codes there are.
    pub async fn refuse(self) {
        let _ = self.pipe.to.send([NO, b"code"].concat()).await;
    }
}
