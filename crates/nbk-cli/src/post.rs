//! The mail server in `nbk serve`: the port, the name and the certificate for the
//! door in `nbk-mail`, and the way from there into the tree.

use nbk_driver::{Arrival, Error, Result as Answered, async_trait};
use nbk_mail::door::{self, Checks, Door, Letter, Limits, Office, Whose};
use nbk_reach::Names;
use nbk_tree::{Tree, Whose as Known};
use rustls::ServerConfig;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use std::collections::HashSet;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

/// The port of every mail server.
const PORT: u16 = 25;
/// How often at most a certificate is looked at, in case there is a new one.
const LOOK: Duration = Duration::from_secs(60);

/// What whoever runs the server says about its mail.
#[derive(Debug, Default, Clone)]
pub(crate) struct Way {
    /// Where to take mail.
    pub at: Option<SocketAddr>,
    /// What this server is called.
    pub name: Option<String>,
    /// Its certificate and the key for it, as files in PEM.
    pub cert: Option<(PathBuf, PathBuf)>,
    /// The port other servers are at. For tests, where none is on the real one.
    pub out: Option<u16>,
}

/// The port, before anybody is let in.
pub(crate) struct Socket {
    listener: TcpListener,
    /// Where that is.
    pub at: SocketAddr,
    pub name: Option<String>,
    tls: TlsAcceptor,
    checks: Checks,
}

impl Socket {
    /// Opens the port. `resolver` is whom to ask about whoever sends something.
    pub async fn open(way: &Way, resolver: Option<SocketAddr>) -> Result<Option<Self>, String> {
        let Some(at) = way.at else {
            return Ok(None);
        };
        let listener = TcpListener::bind(at).await.map_err(|e| {
            let mut why = format!("it cannot take mail at {at}: {e}");
            if e.kind() == io::ErrorKind::PermissionDenied {
                why += ". On Linux, a port below 1024 has to be allowed for the program:\n  \
                        sudo setcap cap_net_bind_service=+ep \"$(command -v nbk)\"";
            }
            why
        })?;
        let at = listener.local_addr().map_err(|e| e.to_string())?;
        let name = way.name.clone();
        let tls = acceptor(way.cert.as_ref(), name.as_deref().unwrap_or("localhost"))?;
        let checks = Checks::asking(resolver);
        let checks = checks.map_err(|e| format!("the name servers of this computer: {e}"))?;
        Ok(Some(Self {
            listener,
            at,
            name,
            tls,
            checks,
        }))
    }

    /// Takes mail for as long as this is awaited.
    pub async fn serve(self, tree: Tree) {
        let door = Door {
            name: self.name.unwrap_or_else(|| "localhost".into()),
            tls: Some(self.tls),
            checks: self.checks,
            limits: Limits::default(),
        };
        door::serve(self.listener, door, Arc::new(Desk(tree))).await;
    }
}

/// Brings letters into the tree.
struct Desk(Tree);

#[async_trait]
impl Office for Desk {
    async fn whose(&self, address: &str) -> Whose {
        match self.0.whose(address).await {
            Ok(Known::Nobodys) => Whose::Nobodys,
            Ok(Known::Unknown) => Whose::Unknown,
            Ok(Known::Node(node)) => Whose::Inbox(node),
            Ok(Known::Resting) => Whose::NotNow,
            Err(e) => {
                eprintln!("nbk: nobody knows whose a mail is: {e}");
                Whose::NotNow
            }
        }
    }

    async fn take(&self, inbox: &str, letter: Letter) -> Answered<()> {
        let arrival = Arrival {
            from: letter.from,
            to: letter.to,
            blob: String::new(),
            doubt: letter.junk,
        };
        let left = self.0.leave(inbox, arrival, letter.bytes).await;
        left.map_err(|e| match e {
            nbk_core::Error::BadInput { field, why } => Error::BadInput { field, why },
            other => {
                eprintln!("nbk: a mail could not be saved, and will come again: {other}");
                Error::Unavailable {
                    what: "the inbox".into(),
                }
            }
        })
    }
}

/// What it takes to encrypt. Without a certificate that others trust it makes one
/// for itself. That is enough for most servers, which only want that nobody on the
/// way can read along.
fn acceptor(cert: Option<&(PathBuf, PathBuf)>, name: &str) -> Result<TlsAcceptor, String> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = ServerConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth();
    let config = match cert {
        Some((cert, key)) => {
            let resolver = Renewed::read(cert, key, provider)?;
            config.with_cert_resolver(Arc::new(resolver))
        }
        None => {
            let made = rcgen::generate_simple_self_signed(vec![name.to_owned()]);
            let made = made.map_err(|e| format!("a certificate for {name}: {e}"))?;
            let key = PrivateKeyDer::try_from(made.signing_key.serialize_der());
            let key = key.map_err(|e| format!("a certificate for {name}: {e}"))?;
            let single = config.with_single_cert(vec![made.cert.der().clone()], key);
            single.map_err(|e| e.to_string())?
        }
    };
    Ok(TlsAcceptor::from(Arc::new(config)))
}

/// A certificate from files. Those are replaced every few weeks, and nobody wants to
/// start the server again for that.
#[derive(Debug)]
struct Renewed {
    cert: PathBuf,
    key: PathBuf,
    provider: Arc<CryptoProvider>,
    now: Mutex<Current>,
}

#[derive(Debug)]
struct Current {
    key: Arc<CertifiedKey>,
    /// When the file was written, and when we last looked.
    written: Option<SystemTime>,
    looked: Instant,
}

fn written(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

fn certified(
    cert: &Path,
    key: &Path,
    provider: &CryptoProvider,
) -> Result<Arc<CertifiedKey>, String> {
    let wrong = |path: &Path, e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let chain = CertificateDer::pem_file_iter(cert).map_err(|e| wrong(cert, &e))?;
    let chain: Result<Vec<_>, _> = chain.collect();
    let chain = chain.map_err(|e| wrong(cert, &e))?;
    let read = PrivateKeyDer::from_pem_file(key).map_err(|e| wrong(key, &e))?;
    let both = CertifiedKey::from_der(chain, read, provider);
    Ok(Arc::new(both.map_err(|e| wrong(cert, &e))?))
}

impl Renewed {
    fn read(cert: &Path, key: &Path, provider: Arc<CryptoProvider>) -> Result<Self, String> {
        let current = Current {
            key: certified(cert, key, &provider)?,
            written: written(cert),
            looked: Instant::now(),
        };
        Ok(Self {
            cert: cert.to_owned(),
            key: key.to_owned(),
            provider,
            now: Mutex::new(current),
        })
    }
}

impl ResolvesServerCert for Renewed {
    fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        if now.looked.elapsed() >= LOOK {
            now.looked = Instant::now();
            let is = written(&self.cert);
            if is != now.written {
                match certified(&self.cert, &self.key, &self.provider) {
                    Ok(key) => (now.key, now.written) = (key, is),
                    // The old one works for a while. The two files may also be on
                    // their way, one after the other.
                    Err(why) => eprintln!("nbk: the new certificate cannot be used: {why}"),
                }
            }
        }
        Some(now.key.clone())
    }
}

/// Names as before, except that this server does not go out to the internet to
/// find itself. At home that often does not work at all, because the box there does
/// not let anybody in who is inside already.
///
/// Only a name counts that whoever runs the server gave it, and only if the world
/// says that it has a public address. What somebody writes in a domain is not
/// enough, or they could have the mail of others brought to them.
pub(crate) struct AtHome {
    pub others: Arc<dyn Names>,
    pub name: String,
    pub at: SocketAddr,
    own: Mutex<HashSet<IpAddr>>,
}

impl AtHome {
    pub fn new(others: Arc<dyn Names>, name: &str, at: SocketAddr) -> Self {
        let ip = match at.ip() {
            ip if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
            ip => ip,
        };
        Self {
            others,
            name: name.trim_end_matches('.').to_lowercase(),
            at: SocketAddr::new(ip, at.port()),
            own: Mutex::default(),
        }
    }
}

#[async_trait]
impl Names for AtHome {
    async fn find(&self, host: &str, port: u16) -> io::Result<Vec<IpAddr>> {
        let found = self.others.find(host, port).await?;
        if port == PORT && host.trim_end_matches('.').eq_ignore_ascii_case(&self.name) {
            let mut own = self.own.lock().unwrap_or_else(PoisonError::into_inner);
            *own = found.iter().copied().collect();
        }
        Ok(found)
    }

    async fn ask(&self, name: &str, kind: &str) -> io::Result<Vec<String>> {
        self.others.ask(name, kind).await
    }

    fn door(&self, at: SocketAddr) -> SocketAddr {
        let own = self.own.lock().unwrap_or_else(PoisonError::into_inner);
        match at.port() == PORT && own.contains(&at.ip()) {
            true => self.at,
            false => self.others.door(at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct World;

    #[async_trait]
    impl Names for World {
        async fn find(&self, host: &str, _: u16) -> io::Result<Vec<IpAddr>> {
            Ok(vec![match host {
                "mail.x.test" => "192.0.2.1".parse().unwrap(),
                _ => "192.0.2.9".parse().unwrap(),
            }])
        }
    }

    #[tokio::test]
    async fn finds_itself_without_going_out() {
        let names = AtHome::new(
            Arc::new(World),
            "Mail.X.test",
            "0.0.0.0:2525".parse().unwrap(),
        );
        let at = |text: &str| text.parse::<SocketAddr>().unwrap();
        // Not before the world said where it is.
        assert_eq!(names.door(at("192.0.2.1:25")), at("192.0.2.1:25"));
        for host in ["mail.x.test", "other.test"] {
            names.find(host, 25).await.unwrap();
        }
        assert_eq!(names.door(at("192.0.2.1:25")), at("127.0.0.1:2525"));
        assert_eq!(names.door(at("192.0.2.1:443")), at("192.0.2.1:443"));
        assert_eq!(names.door(at("192.0.2.9:25")), at("192.0.2.9:25"));
    }

    #[test]
    fn a_certificate_is_read_again_when_it_is_new() {
        let folder = tempfile::tempdir().unwrap();
        let (cert, key) = (
            folder.path().join("cert.pem"),
            folder.path().join("key.pem"),
        );
        let make = || {
            let made = rcgen::generate_simple_self_signed(vec!["mail.x.test".into()]).unwrap();
            std::fs::write(&key, made.signing_key.serialize_pem()).unwrap();
            std::fs::write(&cert, made.cert.pem()).unwrap();
            made.cert.der().clone()
        };
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        assert!(Renewed::read(&cert, &key, provider.clone()).is_err());
        let first = make();
        let known = Renewed::read(&cert, &key, provider.clone()).unwrap();
        assert_eq!(known.now.lock().unwrap().key.cert[0], first);
        let second = make();
        let read = certified(&cert, &key, &provider).unwrap();
        assert_eq!(read.cert[0], second);
        assert!(acceptor(Some(&(cert, key)), "x").is_ok());
        assert!(acceptor(None, "mail.x.test").is_ok());
    }
}
