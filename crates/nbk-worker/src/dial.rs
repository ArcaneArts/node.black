//! The way to the server: one WebSocket, that carries whole messages.

use crate::Result;
use futures_util::{SinkExt, StreamExt};
use nbk_link::Pipe;
use reqwest::{Client, Version, header};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use url::Url;

/// How long it may take to get there.
const OPENING: Duration = Duration::from_secs(20);
/// How long one message may take to go out.
const TAKING: Duration = Duration::from_secs(30);

/// An address the way somebody types it, as that of a server.
pub fn address(text: &str) -> Result<Url> {
    let whole = match text.contains("://") {
        true => text.to_owned(),
        false if text.starts_with("localhost") || text.starts_with("127.") => {
            format!("http://{text}")
        }
        false => format!("https://{text}"),
    };
    let url = Url::parse(&whole).map_err(|e| format!("{text} is no address: {e}"))?;
    match (url.scheme(), url.host_str()) {
        ("http" | "https", Some(_)) => {
            Url::parse(&url.origin().ascii_serialization()).map_err(|e| e.to_string())
        }
        _ => Err(format!("{text} is no address of a server")),
    }
}

fn client() -> &'static Client {
    static ONE: OnceLock<Client> = OnceLock::new();
    ONE.get_or_init(|| {
        let roots = webpki_roots::TLS_SERVER_ROOTS.iter().cloned();
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("this speaks every version of TLS we allow")
            .with_root_certificates(rustls::RootCertStore::from_iter(roots))
            .with_no_client_auth();
        Client::builder()
            .http1_only()
            .tls_backend_preconfigured(tls)
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("node.black/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("nothing in here depends on the computer")
    })
}

/// Dials. What comes back carries messages until either side is done.
pub(crate) async fn dial(server: &Url) -> Result<Pipe> {
    let there = server.as_str().trim_end_matches('/').to_owned();
    let open = async {
        let ours = generate_key();
        let place = server.join("/dial").map_err(|e| e.to_string())?;
        let ask = client()
            .get(place)
            .version(Version::HTTP_11)
            .header(header::CONNECTION, "Upgrade")
            .header(header::UPGRADE, "websocket")
            .header(header::SEC_WEBSOCKET_VERSION, "13")
            .header(header::SEC_WEBSOCKET_KEY, &ours);
        let answer = ask.send().await;
        let answer = answer.map_err(|_| format!("{there} does not answer"))?;
        let accepts = answer.headers().get(header::SEC_WEBSOCKET_ACCEPT);
        let right = derive_accept_key(ours.as_bytes());
        if answer.status().as_u16() != 101
            || accepts.map(|it| it.as_bytes()) != Some(right.as_bytes())
        {
            let status = answer.status().as_u16();
            return Err(format!(
                "{there} answered with {status}, and does not let computers in"
            ));
        }
        let raw = answer.upgrade().await;
        raw.map_err(|_| format!("{there} hung up"))
    };
    let raw = timeout(OPENING, open).await;
    let raw = raw.unwrap_or_else(|_| Err(format!("{there} does not answer")))?;
    let limits = WebSocketConfig::default()
        .max_message_size(Some(nbk_link::LARGEST))
        .max_frame_size(Some(nbk_link::LARGEST));
    let mut line = WebSocketStream::from_raw_socket(raw, Role::Client, Some(limits)).await;
    let (ours, theirs) = Pipe::pair();
    tokio::spawn(async move {
        let Pipe { to, mut from } = theirs;
        loop {
            tokio::select! {
                // As long as nobody takes anything in here, we do not either.
                place = to.reserve() => {
                    let Ok(place) = place else { break };
                    tokio::select! {
                        said = line.next() => match said {
                            Some(Ok(Message::Binary(bytes))) => place.send(bytes.into()),
                            // Pings are answered with the next thing that goes out.
                            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                            _ => return,
                        },
                        out = from.recv() => {
                            let Some(out) = out else { break };
                            let sent = line.send(Message::Binary(out.into()));
                            if !matches!(timeout(TAKING, sent).await, Ok(Ok(()))) {
                                return;
                            }
                        }
                    }
                }
                out = from.recv() => {
                    let Some(out) = out else { break };
                    let sent = line.send(Message::Binary(out.into()));
                    if !matches!(timeout(TAKING, sent).await, Ok(Ok(()))) {
                        return;
                    }
                }
            }
        }
        let _ = timeout(TAKING, line.close(None)).await;
    });
    Ok(ours)
}
