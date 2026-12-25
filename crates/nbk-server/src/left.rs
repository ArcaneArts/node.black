//! What is left of a request that was answered before all of it was here.
//!
//! Whoever has no access gets their answer from the head alone. HTTP/1.1 takes one
//! request after the other from the same line, so the rest has to go first, or the
//! line has to end. Left to itself, `hyper` ends it without a word, and only if the
//! rest had not arrived yet. The next request of that program then fails, although
//! nothing is wrong with it.

use axum::body::{Body, HttpBody};
use axum::extract::Request;
use axum::http::{HeaderValue, Version, header};
use axum::middleware::Next;
use axum::response::Response;
use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::{Frame, SizeHint};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, ready};
use std::time::Duration;

/// Up to here, taking the rest is less work than a new line.
const SMALL: u64 = 64 << 10;
/// How long the rest may take. It is on its way already.
const SOON: Duration = Duration::from_secs(2);

/// Where a body goes that nobody read to its end.
type Slot = Arc<Mutex<Option<Body>>>;

struct Lent {
    body: Option<Body>,
    back: Slot,
}

impl HttpBody for Lent {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let Some(body) = &mut self.body else {
            return Poll::Ready(None);
        };
        let frame = ready!(Pin::new(body).poll_frame(cx));
        if !matches!(frame, Some(Ok(_))) {
            self.body = None;
        }
        Poll::Ready(frame)
    }

    fn is_end_stream(&self) -> bool {
        self.body.as_ref().is_none_or(HttpBody::is_end_stream)
    }

    fn size_hint(&self) -> SizeHint {
        let body = self.body.as_ref();
        body.map_or(SizeHint::with_exact(0), HttpBody::size_hint)
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        let left = self.body.take().filter(|body| !body.is_end_stream());
        *self.back.lock().unwrap_or_else(PoisonError::into_inner) = left;
    }
}

/// Takes the rest of a request before it is answered, or says that the line ends.
pub(crate) async fn take(request: Request, next: Next) -> Response {
    let whole = request.body().is_end_stream();
    if whole || request.version() != Version::HTTP_11 {
        return next.run(request).await;
    }
    // Asks first whether to send the rest at all, so it never will.
    let asks = request.headers().contains_key(header::EXPECT);
    let back = Slot::default();
    let lent = back.clone();
    let request = request.map(|body| {
        Body::new(Lent {
            body: Some(body),
            back: lent,
        })
    });
    let mut answer = next.run(request).await;
    let left = back.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(left) = left
        && (asks || !gone(left).await)
    {
        let ends = HeaderValue::from_static("close");
        answer.headers_mut().insert(header::CONNECTION, ends);
    }
    answer
}

/// Whether all of it could be taken.
async fn gone(mut left: Body) -> bool {
    if left.size_hint().lower() > SMALL {
        return false;
    }
    let all = async {
        let mut taken = 0;
        while let Some(frame) = left.frame().await {
            let Ok(frame) = frame else { return false };
            taken += frame.data_ref().map_or(0, |data| data.len() as u64);
            if taken > SMALL {
                return false;
            }
        }
        true
    };
    tokio::time::timeout(SOON, all).await.unwrap_or(false)
}
