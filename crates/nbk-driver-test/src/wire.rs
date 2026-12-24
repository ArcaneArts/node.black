use nbk_driver::{Error, Result, Server, Tls, Wire, async_trait};
use std::collections::BTreeMap;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;

/// A connection to a server that a test started. It swaps secrets in on the way
/// out like the core does. It does no TLS: asking for it only counts as
/// protected.
struct Plain {
    to: TcpStream,
    safe: bool,
    secrets: BTreeMap<String, String>,
    /// What still has to go out, and how much of the caller's bytes it is.
    pending: Option<(Vec<u8>, usize, usize)>,
}

pub(crate) async fn open(
    to: &Server,
    secrets: BTreeMap<String, String>,
) -> std::io::Result<Box<dyn Wire>> {
    let stream = TcpStream::connect((to.host.as_str(), to.port)).await?;
    Ok(Box::new(Plain {
        to: stream,
        safe: to.tls != Tls::Later,
        secrets,
        pending: None,
    }))
}

fn replace(bytes: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at..].starts_with(from) {
            out.extend(to);
            at += from.len();
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    out
}

fn base64(bytes: &[u8]) -> Vec<u8> {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    for three in bytes.chunks(3) {
        let n = three.iter().fold(0, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        for i in 0..4 {
            let digit = DIGITS[(n >> (18 - 6 * i)) as usize & 63];
            out.push(if i <= three.len() { digit } else { b'=' });
        }
    }
    out
}

impl Plain {
    fn filled(&self, bytes: &[u8]) -> std::io::Result<Vec<u8>> {
        let mut out = bytes.to_vec();
        for (name, real) in &self.secrets {
            let fake = crate::rig::stand_in(name);
            let pairs = [
                (fake.clone().into_bytes(), real.clone().into_bytes()),
                (base64(fake.as_bytes()), base64(real.as_bytes())),
            ];
            for (fake, real) in pairs {
                let next = replace(&out, &fake, &real);
                if next != out && !self.safe {
                    let why = "a secret would go out before the connection is protected";
                    return Err(std::io::Error::other(why));
                }
                out = next;
            }
        }
        Ok(out)
    }
}

impl AsyncRead for Plain {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.to).poll_read(cx, buf)
    }
}

impl AsyncWrite for Plain {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = &mut *self;
        if this.pending.is_none() {
            this.pending = Some((this.filled(bytes)?, 0, bytes.len()));
        }
        while let Some((out, sent, all)) = &mut this.pending {
            if *sent == out.len() {
                let all = *all;
                this.pending = None;
                return Poll::Ready(Ok(all));
            }
            match Pin::new(&mut this.to).poll_write(cx, &out[*sent..]) {
                Poll::Ready(Ok(n)) => *sent += n,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Pending => return Poll::Pending,
            }
        }
        Poll::Pending
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.to).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.to).poll_shutdown(cx)
    }
}

#[async_trait]
impl Wire for Plain {
    async fn protect(&mut self) -> Result<()> {
        if self.safe {
            return Err(Error::broken("this connection is protected already"));
        }
        self.safe = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn a_secret_goes_out_only_when_protected() {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = server.local_addr().unwrap().port();
        let heard = tokio::spawn(async move {
            let mut all = Vec::new();
            let (mut client, _) = server.accept().await.unwrap();
            client.read_to_end(&mut all).await.unwrap();
            String::from_utf8(all).unwrap()
        });
        let to = Server {
            host: "127.0.0.1".into(),
            port,
            tls: Tls::Later,
        };
        let secrets = [("password".to_owned(), "hunter2".to_owned())].into();
        let mut wire = open(&to, secrets).await.unwrap();
        let fake = crate::rig::stand_in("password");
        wire.write_all(b"hello ").await.unwrap();
        assert!(wire.write_all(fake.as_bytes()).await.is_err());
        wire.protect().await.unwrap();
        wire.write_all(format!("{fake} ").as_bytes()).await.unwrap();
        wire.write_all(&base64(fake.as_bytes())).await.unwrap();
        drop(wire);
        assert_eq!(heard.await.unwrap(), "hello hunter2 aHVudGVyMg==");
    }
}
