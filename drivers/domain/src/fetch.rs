//! Asking one other name server something: whether a domain has changed, all of a
//! domain, or what it says about a name. Always over TCP, which nobody can answer
//! in its place without being on the way.

use crate::signed::{Signs, Talk, signature};
use hickory_proto::op::{Message, Query, ResponseCode};
use hickory_proto::rr::rdata::SOA;
use hickory_proto::rr::{Name, RData, Record as Wire, RecordType};
use nbk_driver::{Cx, Error, Result, Server, Tls, Wire as Line, async_trait};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

/// How long the other one may say nothing.
const SILENCE: Duration = Duration::from_secs(20);
/// The most a whole domain may take, in bytes and in records.
const LARGEST: usize = 16 << 20;
const MOST: usize = 2 * crate::file::MOST;

/// A connection to another name server.
pub(crate) struct Other {
    line: Box<dyn Line>,
    called: String,
}

/// The key of a node, which only the core can use.
pub(crate) struct Kept<'a> {
    pub cx: &'a Cx,
    pub name: Name,
}

#[async_trait]
impl Signs for Kept<'_> {
    fn name(&self) -> &Name {
        &self.name
    }
    async fn mac(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        self.cx.mac("key", bytes).await
    }
}

/// Reads `ns1.example.org`, `192.0.2.1:5353` or `[2001:db8::1]:53`.
pub(crate) fn place(text: &str, port: u16) -> Result<Server> {
    let text = text.trim();
    let wrong = || Error::bad_input("address", "is not a name or an address, such as 192.0.2.1");
    let (host, port) = match text.parse::<std::net::IpAddr>() {
        Ok(ip) => (ip.to_string(), port),
        Err(_) => match text.rsplit_once(':') {
            Some((host, own)) => (
                host.trim_start_matches('[')
                    .trim_end_matches(']')
                    .to_owned(),
                own.parse().map_err(|_| wrong())?,
            ),
            None => (text.to_owned(), port),
        },
    };
    let fits = |c: char| c.is_alphanumeric() || "-_.:".contains(c);
    match !host.is_empty() && host.chars().all(fits) {
        true => Ok(Server {
            host,
            port,
            tls: Tls::Open,
        }),
        false => Err(wrong()),
    }
}

fn question(name: &Name, kind: RecordType) -> Message {
    let mut message = Message::query();
    message.metadata.recursion_desired = false;
    message.add_query(Query::query(name.clone(), kind));
    message
}

impl Other {
    pub async fn open(cx: &Cx, to: &Server) -> Result<Self> {
        Ok(Self {
            line: cx.connect(to).await?,
            called: to.host.clone(),
        })
    }

    fn gone(&self) -> Error {
        Error::Unavailable {
            what: self.called.clone(),
        }
    }

    /// It answers, and what it says is of no use.
    fn odd(&self, why: &str) -> Error {
        Error::bad_input("from", format!("{} {why}", self.called))
    }

    async fn say(&mut self, bytes: &[u8]) -> Result<()> {
        let long = u16::try_from(bytes.len()).map_err(|_| self.gone())?;
        let all = [&long.to_be_bytes()[..], bytes].concat();
        let sent = timeout(SILENCE, async {
            self.line.write_all(&all).await?;
            self.line.flush().await
        });
        match sent.await {
            Ok(Ok(())) => Ok(()),
            _ => Err(self.gone()),
        }
    }

    async fn hear(&mut self) -> Result<Vec<u8>> {
        let heard = timeout(SILENCE, async {
            let long = self.line.read_u16().await?;
            let mut bytes = vec![0; long.into()];
            self.line.read_exact(&mut bytes).await?;
            Ok::<_, std::io::Error>(bytes)
        });
        match heard.await {
            Ok(Ok(bytes)) => Ok(bytes),
            _ => Err(self.gone()),
        }
    }

    fn read(&self, bytes: &[u8], id: u16) -> Result<Message> {
        let message = Message::from_vec(bytes);
        let message = message.map_err(|_| self.odd("says something that makes no sense"))?;
        match message.metadata.id == id {
            true => Ok(message),
            false => Err(self.odd("answers another question")),
        }
    }

    /// What it says about a name, whatever that is.
    pub async fn ask(&mut self, name: &Name, kind: RecordType) -> Result<Message> {
        let message = question(name, kind);
        self.say(&message.to_vec().map_err(|_| self.gone())?)
            .await?;
        let bytes = self.hear().await?;
        self.read(&bytes, message.metadata.id)
    }

    /// Says that a domain has changed, to a server that fetches it from here.
    pub async fn tell(&mut self, name: &Name) -> Result<()> {
        let mut message = question(name, RecordType::SOA);
        message.metadata.op_code = hickory_proto::op::OpCode::Notify;
        message.metadata.authoritative = true;
        self.say(&message.to_vec().map_err(|_| self.gone())?)
            .await?;
        let bytes = self.hear().await?;
        let answer = self.read(&bytes, message.metadata.id)?;
        match answer.metadata.response_code {
            ResponseCode::NoError => Ok(()),
            _ => Err(self.odd("does not look after this domain yet")),
        }
    }

    /// The number that goes up with every change.
    pub async fn serial(&mut self, name: &Name) -> Result<u32> {
        let answer = self.ask(name, RecordType::SOA).await?;
        let found = answer.answers.iter().find_map(|one| match &one.data {
            RData::SOA(soa) => Some(soa.serial),
            _ => None,
        });
        found.ok_or_else(|| self.odd("does not look after this domain"))
    }

    /// All of a domain. Every piece has to be signed with the key.
    pub async fn all(
        &mut self,
        name: &Name,
        key: &dyn Signs,
        now: u64,
    ) -> Result<(SOA, Vec<Wire>)> {
        let message = question(name, RecordType::AXFR);
        let mut talk = Talk::new(key);
        let bytes = talk.sign(&message, now).await?;
        self.say(&bytes).await?;
        let (mut start, mut all, mut read) = (None, Vec::new(), 0);
        loop {
            let bytes = self.hear().await?;
            read += bytes.len();
            if read > LARGEST {
                return Err(self.odd("sends more than fits"));
            }
            let sig = signature(&bytes).map_err(|_| self.odd("says something odd"))?;
            let answer = self.read(&bytes, message.metadata.id)?;
            match answer.metadata.response_code {
                ResponseCode::NoError => {}
                ResponseCode::NotAuth => return Err(self.why_not(sig.as_ref())),
                _ => return Err(self.odd("does not let us fetch this domain")),
            }
            let signed = sig.is_some();
            match sig {
                Some(sig) => {
                    let fine = talk.check(&bytes, &sig, now).await;
                    fine.map_err(|_| self.odd("does not have the same key"))?;
                }
                // The first one has to be signed, and so does the last.
                None if start.is_none() => {
                    return Err(self.odd("does not sign what it sends"));
                }
                None => talk.pass(&bytes),
            }
            for one in answer.answers {
                match (&one.data, &start) {
                    (RData::SOA(soa), None) if one.name == *name => start = Some(soa.clone()),
                    (_, None) => return Err(self.odd("begins in the middle")),
                    (RData::SOA(soa), Some(first)) if soa.serial == first.serial => {
                        return match signed {
                            true => Ok((first.clone(), all)),
                            false => Err(self.odd("does not sign what it sends")),
                        };
                    }
                    (RData::SOA(_), Some(_)) => {
                        return Err(self.odd("changed it while sending"));
                    }
                    _ if all.len() >= MOST => return Err(self.odd("sends more than fits")),
                    _ if name.zone_of(&one.name) => all.push(one),
                    _ => {}
                }
            }
        }
    }

    fn why_not(&self, sig: Option<&crate::signed::Signature>) -> Error {
        use hickory_proto::rr::rdata::tsig::TsigError;
        let why = match sig.and_then(|sig| sig.tsig.error) {
            Some(TsigError::BadTime) => {
                "has a clock that is more than five minutes away from this one"
            }
            Some(TsigError::BadKey) => "does not know a key with this name",
            _ => "does not have the same key",
        };
        self.odd(why)
    }
}
