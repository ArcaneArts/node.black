//! The old one, with TLS if there is a certificate.
//!
//! With TLS it is as strict as vsftpd: nobody signs in in the open, and the second
//! connection has to go on with the TLS of the first, or it is hung up on.

use super::disk::{Disk, Inside, No, tidy};
use super::{PASSWORD, Running, USER};
use crate::words::join;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::rustls::{HandshakeKind, ServerConfig, crypto};

trait Both: AsyncRead + AsyncWrite + Send {}
impl<T: AsyncRead + AsyncWrite + Send> Both for T {}
type Line = BufReader<Pin<Box<dyn Both>>>;

/// A certificate for this computer.
pub struct Certificate {
    /// What somebody who connects has to trust.
    pub root: CertificateDer<'static>,
    config: Arc<ServerConfig>,
}

impl Certificate {
    /// A new one.
    pub fn new() -> io::Result<Self> {
        let made = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]);
        let made = made.map_err(io::Error::other)?;
        let root = made.cert.der().clone();
        let key = PrivateKeyDer::try_from(made.signing_key.serialize_der());
        let provider = Arc::new(crypto::aws_lc_rs::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_no_client_auth()
            .with_single_cert(vec![root.clone()], key.map_err(io::Error::other)?);
        let config = Arc::new(config.map_err(io::Error::other)?);
        Ok(Self { root, config })
    }
}

/// Starts a server with this disk.
pub async fn ftp(disk: Disk, certificate: Option<&Certificate>) -> io::Result<Running> {
    ftp_at(disk, certificate, 0).await
}

/// The same on a port of one's own.
pub async fn ftp_at(
    disk: Disk,
    certificate: Option<&Certificate>,
    port: u16,
) -> io::Result<Running> {
    let tls = certificate.map(|it| TlsAcceptor::from(it.config.clone()));
    Running::start_at(port, move |stream| {
        let visit = Visit {
            disk: disk.clone(),
            tls: tls.clone(),
            safe: false,
            user: String::new(),
            is_in: false,
            here: String::new(),
            begin: 0,
            from: None,
            door: None,
        };
        async move {
            // Whatever went wrong, it hangs up.
            let _ = visit.stay(stream).await;
        }
    })
    .await
}

/// One connection.
struct Visit {
    disk: Disk,
    tls: Option<TlsAcceptor>,
    safe: bool,
    user: String,
    is_in: bool,
    here: String,
    /// Where the next file begins.
    begin: usize,
    /// What gets another name.
    from: Option<String>,
    door: Option<TcpListener>,
}

fn why(no: No) -> &'static str {
    match no {
        No::Missing => "550 No such file or directory",
        No::There => "550 File exists",
        No::NotEmpty => "550 Directory not empty",
    }
}

fn done(how: Result<(), No>) -> String {
    how.map_or_else(why, |()| "250 Done").into()
}

fn digits(written: u32) -> String {
    let at = jiff::Timestamp::from_second(written.into()).unwrap_or_default();
    at.strftime("%Y%m%d%H%M%S").to_string()
}

fn for_programs(inside: &Inside, at: &str) -> Result<String, No> {
    let mut out = String::from("type=cdir;modify=20261224123000; .\r\n");
    for (name, thing) in inside.list(at)? {
        let time = digits(thing.written);
        out += &match thing.bytes {
            Some(bytes) => format!("type=file;size={};modify={time}; {name}\r\n", bytes.len()),
            None => format!("type=dir;modify={time}; {name}\r\n"),
        };
    }
    Ok(out)
}

fn for_people(inside: &Inside, at: &str) -> Result<String, No> {
    let mut out = String::from("total 1\r\n");
    for (name, thing) in inside.list(at)? {
        let time = jiff::Timestamp::from_second(thing.written.into()).unwrap_or_default();
        let time = time.strftime("%b %d %H:%M");
        let (kind, bytes) = match thing.bytes {
            Some(bytes) => ('-', bytes.len()),
            None => ('d', 4096),
        };
        out += &format!("{kind}rw-r--r--   1 sam  staff {bytes:>9} {time} {name}\r\n");
    }
    Ok(out)
}

impl Visit {
    /// The path of something, from the top or from where somebody is.
    fn path(&self, text: &str) -> String {
        match text.starts_with('/') {
            true => tidy(text),
            false => tidy(&join(&self.here, text)),
        }
    }

    async fn stay(mut self, stream: TcpStream) -> io::Result<()> {
        let mut line: Line = BufReader::new(Box::pin(stream));
        line.write_all(b"220-Welcome\r\n220 to the harbor\r\n")
            .await?;
        loop {
            let mut said = Vec::new();
            if line.read_until(b'\n', &mut said).await? == 0 {
                return Ok(());
            }
            let said = String::from_utf8_lossy(&said).trim_end().to_owned();
            let (word, rest) = said.split_once(' ').unwrap_or((&said, ""));
            let word = word.to_ascii_uppercase();
            if word == "AUTH"
                && let Some(tls) = &self.tls
            {
                line.write_all(b"234 Go on\r\n").await?;
                line = BufReader::new(Box::pin(tls.accept(line.into_inner()).await?));
                self.safe = true;
                continue;
            }
            let says = match &*word {
                "MLSD" | "LIST" | "RETR" | "STOR" | "APPE" if self.is_in => {
                    self.carry(&mut line, &word, rest).await?
                }
                word => self.answer(word, rest).await?,
            };
            line.write_all(format!("{says}\r\n").as_bytes()).await?;
            line.flush().await?;
        }
    }

    async fn answer(&mut self, word: &str, rest: &str) -> io::Result<String> {
        let is_old = self.disk.now().is_old;
        Ok(match word {
            "USER" if self.tls.is_some() && !self.safe => "530 Not in the open".into(),
            "USER" => {
                self.user = rest.into();
                "331 And the password?".into()
            }
            "PASS" => {
                self.is_in = (&*self.user, rest) == (USER, PASSWORD);
                self.disk.now().entered += usize::from(self.is_in);
                match self.is_in {
                    true => "230 Come in".into(),
                    false => "530 Login incorrect".into(),
                }
            }
            "NOOP" => "200 Still here".into(),
            "PBSZ" | "PROT" if self.safe => "200 Fine".into(),
            _ if !self.is_in => "530 Who are you?".into(),
            "FEAT" if is_old => "500 What?".into(),
            "FEAT" => {
                "211-Can do\r\n EPSV\r\n MLST type*;size*;modify*;\r\n UTF8\r\n211 End".into()
            }
            "OPTS" | "TYPE" => "200 Fine".into(),
            "PWD" => format!("257 \"/{}\" is where you are", self.here),
            "CWD" => {
                let to = self.path(rest);
                let there = self.disk.now().get(&to);
                match there.is_some_and(|it| it.bytes.is_none()) {
                    true => {
                        self.here = to;
                        "250 There".into()
                    }
                    false => "550 Failed to change directory".into(),
                }
            }
            "EPSV" if !is_old => {
                let door = TcpListener::bind(("127.0.0.1", 0)).await?;
                let port = door.local_addr()?.port();
                self.door = Some(door);
                format!("229 Entering Extended Passive Mode (|||{port}|)")
            }
            "PASV" => {
                let door = TcpListener::bind(("127.0.0.1", 0)).await?;
                let port = door.local_addr()?.port();
                self.door = Some(door);
                // Many say where they are in their own network, or worse.
                format!(
                    "227 Entering Passive Mode (10,0,0,5,{},{})",
                    port >> 8,
                    port & 255
                )
            }
            "REST" => {
                self.begin = rest.parse().unwrap_or_default();
                "350 From there".into()
            }
            "DELE" => {
                let (path, mut disk) = (self.path(rest), self.disk.now());
                match disk.get(&path) {
                    Some(it) if it.bytes.is_none() => "550 Is a directory".into(),
                    _ => done(disk.remove(&path)),
                }
            }
            "RMD" => done(self.disk.now().remove(&self.path(rest))),
            "MKD" => done(self.disk.now().make_folder(&self.path(rest))),
            "RNFR" => {
                let path = self.path(rest);
                let there = self.disk.now().get(&path);
                self.from = there.is_some().then_some(path);
                match self.from {
                    Some(_) => "350 And to?".into(),
                    None => why(No::Missing).into(),
                }
            }
            "RNTO" => match self.from.take() {
                Some(from) => done(self.disk.now().rename(&from, &self.path(rest), !is_old)),
                None => "503 What?".into(),
            },
            _ => "502 Never heard of it".into(),
        })
    }

    /// Something that goes over the second connection.
    async fn carry(&mut self, line: &mut Line, word: &str, rest: &str) -> io::Result<String> {
        let (path, begin) = (self.path(rest), std::mem::take(&mut self.begin));
        let Some(door) = self.door.take() else {
            return Ok("425 Where to?".into());
        };
        let sends = {
            let disk = self.disk.now();
            match word {
                "MLSD" if disk.is_old => return Ok("500 What?".into()),
                "MLSD" => for_programs(&disk, &self.here).map(|all| Some(all.into_bytes())),
                "LIST" => for_people(&disk, &self.here).map(|all| Some(all.into_bytes())),
                "RETR" => match disk.get(&path).and_then(|it| it.bytes) {
                    Some(bytes) => Ok(Some(bytes[begin.min(bytes.len())..].to_vec())),
                    None => Err(No::Missing),
                },
                _ => Ok(None),
            }
        };
        let sends = match sends {
            Ok(sends) => sends,
            Err(no) => return Ok(why(no).into()),
        };
        if sends.is_none() && (word == "STOR" || self.disk.now().get(&path).is_none()) {
            let begun = self.disk.now().write(&path, vec![]);
            if let Err(no) = begun {
                return Ok(why(no).into());
            }
        }
        line.write_all(b"150 Here it comes\r\n").await?;
        line.flush().await?;
        let (stream, _) = door.accept().await?;
        let mut data: Pin<Box<dyn Both>> = match &self.tls {
            Some(tls) => {
                let stream = tls.accept(stream).await?;
                if stream.get_ref().1.handshake_kind() != Some(HandshakeKind::Resumed) {
                    return Ok("522 Go on with the TLS from before".into());
                }
                Box::pin(stream)
            }
            None => Box::pin(stream),
        };
        let gone = || io::Error::from(io::ErrorKind::ConnectionReset);
        match sends {
            Some(bytes) => {
                for some in bytes.chunks(16 * 1024) {
                    data.write_all(some).await?;
                    if word == "RETR" && self.disk.now().breaks(some.len()) {
                        return Err(gone());
                    }
                }
                data.flush().await?;
                data.shutdown().await?;
            }
            None => {
                let mut some = vec![0; 16 * 1024];
                loop {
                    let read = data.read(&mut some).await?;
                    if read == 0 {
                        break;
                    }
                    let mut disk = self.disk.now();
                    let end = disk.long(&path);
                    let _ = disk.write_at(&path, end, &some[..read]);
                    if disk.breaks(read) {
                        return Err(gone());
                    }
                }
            }
        }
        Ok("226 That was all".into())
    }
}
