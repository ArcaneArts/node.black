//! Taking connections, and which address leads where.

use crate::contents::WORTH_IT;
use crate::crowd::Seated;
use crate::door::Door;
use crate::reply::Reply;
use crate::sign_in::SESSION_LASTS;
use crate::{
    connect, cookies, kinds, left, live, mcp, open, operations, programs, protocols, sign_in,
    texts, uploads,
};
use axum::extract::{Request, State};
use axum::http::{Extensions, HeaderMap, HeaderValue, header};
use axum::response::Response;
use axum::routing::{any, get, post};
use axum::{Extension, Router};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder;
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use nbk_core::{Error, Seat};
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::Predicate;

/// How long someone may take to say what they want.
const ASKING: Duration = Duration::from_secs(15);
/// How long requests that are being answered get when the program ends.
const ENDING: Duration = Duration::from_secs(10);
/// How often old uploads are looked for.
const TIDY: Duration = Duration::from_secs(3600);

/// The computer at the other end of the connection.
#[derive(Debug, Clone, Copy)]
struct Peer(SocketAddr);

/// Whether a program on this computer passed this on. Only a proxy does that.
pub(crate) fn through_proxy(extensions: &Extensions) -> bool {
    let peer = extensions.get::<Peer>();
    peer.is_some_and(|peer| peer.0.ip().to_canonical().is_loopback())
}

/// Where a request comes from. A proxy on this computer says for whom it asks,
/// and is believed. Anybody else could write anything there.
pub(crate) fn from(extensions: &Extensions, headers: &HeaderMap) -> IpAddr {
    let peer = extensions
        .get::<Peer>()
        .map(|peer| peer.0.ip().to_canonical());
    let peer = peer.unwrap_or(IpAddr::from([0, 0, 0, 0]));
    if !peer.is_loopback() {
        return peer;
    }
    let told = headers.get_all("x-forwarded-for").iter().next_back();
    let told = told.and_then(|all| all.to_str().ok()?.rsplit(',').next()?.trim().parse().ok());
    told.unwrap_or(peer)
}

/// Compresses what gets smaller by it, if there is enough of it.
#[derive(Clone, Copy)]
struct WorthIt;

impl Predicate for WorthIt {
    fn should_compress<B: hyper::body::Body>(&self, response: &Response<B>) -> bool {
        let mime = response.headers().get(header::CONTENT_TYPE);
        let mime = mime.and_then(|mime| mime.to_str().ok());
        // The length is not in the headers yet, so the body has to say.
        let bytes = response.body().size_hint().exact();
        mime.is_some_and(kinds::shrinks) && bytes.is_none_or(|bytes| bytes >= WORTH_IT)
    }
}

fn routes(door: Arc<Door>) -> Router {
    Router::new()
        .route("/v1/live", any(live::live))
        .route("/v1/text", any(texts::text))
        .route("/v1/program", any(programs::open))
        .route("/dial", any(programs::came))
        .route("/v1/{operation}", any(operations::operation))
        .route("/uploads/{id}", any(uploads::upload))
        .route("/open/{key}/v1/{operation}", any(open::operation))
        .route("/auth/authorize", get(connect::authorize))
        .route("/auth/register", post(connect::register))
        .route("/auth/token", post(connect::token))
        .route("/auth/app", get(connect::app))
        .route("/auth/app_key", post(connect::app_key))
        .route(
            "/.well-known/oauth-authorization-server",
            get(connect::about),
        )
        .route(
            "/.well-known/oauth-protected-resource",
            get(connect::protected),
        )
        .route(
            "/.well-known/oauth-protected-resource/{*path}",
            get(connect::protected),
        )
        .route("/mcp", any(mcp::on_an_account))
        .route("/mcp/{avatar}", any(mcp::as_an_avatar))
        .route("/auth/about", get(sign_in::about))
        .route("/auth/{step}", post(sign_in::step))
        .route("/git/{*rest}", any(protocols::git))
        .route("/dav", any(protocols::dav))
        .route("/dav/{*rest}", any(protocols::dav))
        .route("/dav/", any(protocols::dav))
        .route("/.well-known/caldav", any(protocols::well_known))
        .fallback(other)
        .layer(CompressionLayer::new().compress_when(WorthIt))
        .layer(axum::middleware::from_fn(left::take))
        .with_state(door)
}

/// Everything else is the web app, except where programs look for something.
async fn other(State(door): State<Arc<Door>>, request: Request) -> Reply {
    let path = request.uri().path();
    if [
        "/v1/",
        "/auth/",
        "/uploads/",
        "/mcp/",
        "/git/",
        "/.well-known/",
    ]
    .iter()
    .any(|ours| path.starts_with(ours))
    {
        return Err(Error::not_found(path).into());
    }
    let web = &door.settings.web;
    let page = web.send(request.method(), request.uri(), request.headers());
    let mut page = page.await?;
    let mime = page.headers().get(header::CONTENT_TYPE);
    if mime.is_some_and(|mime| mime.as_bytes().starts_with(b"text/html")) {
        // Somebody may have been cut off since they were here last. Then the page must
        // not begin as if they were still there.
        let (headers, address) = (request.headers(), door.address());
        let who = match cookies::read(headers, cookies::SESSION, address) {
            Some(key) => door.caller(&key, None, None).await.ok(),
            None => None,
        };
        let who = who.as_ref().map(|caller| caller.user.as_str());
        if let Some(set) = cookies::who(who, SESSION_LASTS, address, headers) {
            page.headers_mut().append(header::SET_COOKIE, set);
        }
    }
    if path.starts_with("/open/") {
        // Whoever has the link may look, and no search engine is to spread it.
        let not = HeaderValue::from_static("noindex");
        page.headers_mut().insert("x-robots-tag", not);
    }
    Ok(page)
}

/// Answers whoever connects, until `end` is done. Then it finishes what it is
/// doing.
pub async fn serve(
    listener: TcpListener,
    door: Arc<Door>,
    end: impl Future<Output = ()> + Send,
) -> io::Result<()> {
    serve_and_tell(listener, door, end, |_| {}).await
}

/// The same, and says from where each connection comes. `came` must be quick, because
/// everybody waits for it.
pub async fn serve_and_tell(
    listener: TcpListener,
    door: Arc<Door>,
    end: impl Future<Output = ()> + Send,
    mut came: impl FnMut(IpAddr) + Send,
) -> io::Result<()> {
    let app = routes(door.clone());
    let mut http = Builder::new(TokioExecutor::new());
    http.http1()
        .timer(TokioTimer::new())
        .header_read_timeout(ASKING)
        .max_buf_size(64 << 10);
    http.http2()
        .timer(TokioTimer::new())
        .keep_alive_interval(Duration::from_secs(30))
        .keep_alive_timeout(Duration::from_secs(20))
        .max_concurrent_streams(200)
        .max_header_list_size(64 << 10);
    // If somebody else has the port, that is worth ending for: whoever turned it on
    // would wonder why calls do not work.
    let _relay = match &door.settings.relay {
        Some(relay) => {
            let accounts = door.accounts.clone();
            let present = move |seat: &Seat| accounts.is_in_call(seat);
            Some(relay.open(Arc::new(present)).await?)
        }
        None => None,
    };
    let ending = GracefulShutdown::new();
    let mut tidy = tokio::time::interval(TIDY);
    let mut end = std::pin::pin!(end);
    loop {
        let (stream, peer) = tokio::select! {
            () = &mut end => break,
            _ = tidy.tick() => {
                let door = door.clone();
                // One that fails is tried again in an hour.
                tokio::task::spawn_blocking(move || door.uploads.tidy());
                continue;
            }
            next = listener.accept() => match next {
                Ok(next) => next,
                // Too many open files, or someone who hung up at once. The next
                // one may work, and stopping would throw everybody out.
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            },
        };
        // Full, and everybody in it belongs here.
        let Some(seat) = door.crowd.enter() else {
            continue;
        };
        came(peer.ip());
        // Small answers should not wait for more to come.
        let _ = stream.set_nodelay(true);
        let app = app.clone().layer(Extension(Peer(peer)));
        let service = TowerToHyperService::new(app.layer(Extension(seat.clone())));
        let stream = TokioIo::new(Seated::new(stream, seat.clone()));
        let connection = http.serve_connection_with_upgrades(stream, service);
        let connection = ending.watch(connection.into_owned());
        tokio::spawn(async move {
            tokio::select! {
                // Whoever broke it off does not want to hear about it.
                _ = connection => {}
                () = seat.has_to_leave() => {}
            }
        });
    }
    drop(listener);
    let _ = tokio::time::timeout(ENDING, ending.shutdown()).await;
    // What somebody is typing goes into its file now. If this is killed instead,
    // it goes there at the next start.
    let _ = crate::wait(move || door.texts.stop()).await;
    Ok(())
}
