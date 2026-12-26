//! From a name to a connection: looking it up, checking where that leads, and
//! TLS.

use crate::address::{is_ours, is_public};
use crate::allowed::tidy;
use crate::pipe::Pipe;
use crate::{Allowed, Reach, Roots};
use async_trait::async_trait;
use nbk_driver::{Error, Result};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme,
};
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::OnceCell;
use tokio::time::{Instant, timeout, timeout_at};
use tokio_rustls::TlsConnector;

/// Finds out which addresses a name has.
#[async_trait]
pub trait Names: Send + Sync {
    /// All of them, the best one first.
    async fn find(&self, host: &str, port: u16) -> io::Result<Vec<IpAddr>>;

    /// What the name servers of the world say about a name, as a zone file writes
    /// it: `10 mail.example.org.` for an `MX`. Empty if there is nothing. An error
    /// if nobody could be asked, which is what this says by itself.
    async fn ask(&self, _name: &str, _kind: &str) -> io::Result<Vec<String>> {
        Err(io::ErrorKind::NotConnected.into())
    }

    /// Where to connect for an address that was checked. A test that plays the
    /// internet on this computer says so here.
    fn door(&self, at: SocketAddr) -> SocketAddr {
        at
    }
}

/// How long one address may take, if there are others to try.
const EACH: Duration = Duration::from_secs(4);

/// A server, and what to call it when something goes wrong.
#[derive(Clone, Copy)]
pub(crate) struct To<'a> {
    pub host: &'a str,
    pub port: u16,
    /// Not its name, if that came out of a secret.
    pub shown: &'a str,
}

/// Something about a server that somebody has to change. The field is the one a
/// person would look at.
pub(crate) fn wrong(why: impl Into<String>) -> Error {
    Error::bad_input("host", why)
}

pub(crate) fn gone(shown: &str) -> Error {
    Error::Unavailable { what: shown.into() }
}

impl To<'_> {
    fn is_private(&self) -> Error {
        wrong(format!(
            "{} is in a private network. An Admin of the organization has to allow it first, under Settings",
            self.shown
        ))
    }
}

/// A connection without TLS, and whether it stays in a private network.
pub(crate) struct Dialed {
    pub stream: TcpStream,
    pub private: bool,
}

impl Reach {
    /// Connects to one of the addresses that a name has right now, and to none
    /// that was not checked.
    pub(crate) async fn dial(&self, to: To<'_>, allowed: &Allowed) -> Result<Dialed> {
        let end = Instant::now() + self.limits.connect;
        let host = tidy(to.host);
        let found = match host.parse::<IpAddr>() {
            Ok(ip) => vec![ip],
            Err(_) => {
                let found = timeout_at(end, self.names.find(&host, to.port)).await;
                let found = found.map_err(|_| gone(to.shown))?;
                found.map_err(|_| gone(to.shown))?
            }
        };
        if found.is_empty() {
            return Err(gone(to.shown));
        }
        let mut fits: Vec<(IpAddr, bool)> = Vec::new();
        for ip in found {
            let private = !is_public(ip) || is_ours(ip);
            if (!private || allowed.has(&host, ip, to.port)) && !fits.contains(&(ip, private)) {
                fits.push((ip, private));
            }
        }
        if fits.is_empty() {
            return Err(to.is_private());
        }
        let last = fits.len() - 1;
        for (n, (ip, private)) in fits.into_iter().enumerate() {
            let until = if n == last {
                end
            } else {
                end.min(Instant::now() + EACH)
            };
            let at = self.names.door(SocketAddr::new(ip, to.port));
            let stream = TcpStream::connect(at);
            if let Ok(Ok(stream)) = timeout_at(until, stream).await {
                // Short lines should go out at once.
                let _ = stream.set_nodelay(true);
                return Ok(Dialed { stream, private });
            }
        }
        Err(gone(to.shown))
    }
}

/// Everything TLS needs, read once.
#[derive(Default)]
pub(crate) struct Tls {
    roots: Roots,
    config: OnceCell<Arc<ClientConfig>>,
    /// The same that takes any certificate.
    anybody: OnceCell<Arc<ClientConfig>>,
}

impl Tls {
    pub fn new(roots: Roots) -> Self {
        Self {
            roots,
            ..Self::default()
        }
    }

    /// Turns on TLS, and makes sure that this is the server it claims to be.
    pub async fn protect(&self, stream: TcpStream, to: To<'_>, patience: Duration) -> Result<Pipe> {
        let config = self.config.get_or_try_init(|| self.read()).await?.clone();
        connect(config, stream, to, patience).await
    }

    /// Turns on TLS with whoever is there, so that others on the way cannot read
    /// along. Whoever sits in the middle still can. It is what mail servers do with
    /// each other, because few of them can prove who they are.
    pub async fn cover(&self, stream: TcpStream, to: To<'_>, patience: Duration) -> Result<Pipe> {
        let make = async || {
            let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
            let anybody = Arc::new(Anybody(provider.clone()));
            let config = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|e| Error::broken(e.to_string()))?
                .dangerous()
                .with_custom_certificate_verifier(anybody)
                .with_no_client_auth();
            Ok::<_, Error>(Arc::new(config))
        };
        let config = self.anybody.get_or_try_init(make).await?.clone();
        connect(config, stream, to, patience).await
    }

    async fn read(&self) -> Result<Arc<ClientConfig>> {
        let mut roots = RootCertStore::empty();
        match &self.roots {
            Roots::These(these) => {
                roots.add_parsable_certificates(these.iter().cloned());
            }
            Roots::System => {
                let found = tokio::task::spawn_blocking(rustls_native_certs::load_native_certs);
                let found = found.await.map_err(|e| Error::broken(e.to_string()))?;
                roots.add_parsable_certificates(found.certs);
            }
        }
        if roots.is_empty() {
            return Err(wrong(
                "cannot be checked, because this computer knows no certificate authorities. \
                 On Linux, install ca-certificates",
            ));
        }
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| Error::broken(e.to_string()))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Arc::new(config))
    }
}

async fn connect(
    config: Arc<ClientConfig>,
    stream: TcpStream,
    to: To<'_>,
    patience: Duration,
) -> Result<Pipe> {
    let name = ServerName::try_from(tidy(to.host));
    let name = name.map_err(|_| wrong(format!("{} is not the name of a server", to.shown)))?;
    let talk = TlsConnector::from(config).connect(name, stream);
    match timeout(patience, talk).await {
        Ok(Ok(stream)) => Ok(Pipe::Safe(Box::new(stream))),
        Ok(Err(e)) => Err(why_not(&e, to.shown)),
        Err(_) => Err(gone(to.shown)),
    }
}

/// Believes everybody. Only for connections that would be open to all otherwise,
/// and that no secret goes out on.
#[derive(Debug)]
struct Anybody(Arc<CryptoProvider>);

impl ServerCertVerifier for Anybody {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        let known = &self.0.signature_verification_algorithms;
        rustls::crypto::verify_tls12_signature(message, cert, signed, known)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        let known = &self.0.signature_verification_algorithms;
        rustls::crypto::verify_tls13_signature(message, cert, signed, known)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// Why TLS did not work, in words.
fn why_not(e: &io::Error, shown: &str) -> Error {
    let inner = e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>());
    let Some(inner) = inner else {
        return gone(shown);
    };
    use CertificateError as Bad;
    wrong(match inner {
        rustls::Error::InvalidCertificate(bad) => match bad {
            Bad::Expired | Bad::ExpiredContext { .. } => {
                format!("{shown} has a certificate that has run out")
            }
            Bad::NotValidYet | Bad::NotValidYetContext { .. } => {
                format!("{shown} has a certificate that is not valid yet. Is the clock right?")
            }
            Bad::NotValidForName | Bad::NotValidForNameContext { .. } => {
                format!("{shown} has the certificate of another server")
            }
            Bad::UnknownIssuer => {
                format!("{shown} has a certificate from somebody this computer does not trust")
            }
            Bad::Revoked => format!("{shown} has a certificate that was taken back"),
            _ => format!("{shown} has a certificate that is not valid"),
        },
        rustls::Error::InvalidMessage(_) => {
            format!("{shown} does not speak TLS here. Is the port right?")
        }
        _ => format!("{shown} and we found no encryption that both know"),
    })
}
