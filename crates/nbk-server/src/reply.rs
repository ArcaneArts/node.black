//! Turning answers and errors into HTTP.

use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use nbk_core::Error;
use serde::Serialize;
use serde_json::Value;
use std::fmt;
use std::time::Duration;

/// An [`Error`] on its way out. The body is always the error from the one list,
/// with the same in words as `message`.
#[derive(Debug)]
pub(crate) struct Fail {
    error: Error,
    status: StatusCode,
    wait: Option<Duration>,
}

impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for Fail {}

/// What everything that answers over HTTP gives back.
pub(crate) type Reply<T = Response> = Result<T, Fail>;

impl Fail {
    /// The same error with another status, where HTTP has a better word for it.
    pub(crate) fn with(error: Error, status: StatusCode) -> Self {
        Self {
            status,
            ..error.into()
        }
    }

    /// The error alone, for a door with another way to send it.
    pub(crate) fn into_error(self) -> Error {
        self.error
    }

    /// Whether it is only that nobody is signed in any more.
    pub(crate) fn signed_out(&self) -> bool {
        is_out(&self.error)
    }

    /// The same for programs that do not know our errors and show what they get
    /// to a person. Whoever is not signed in is asked for a name and a key.
    pub(crate) fn in_words(self) -> Response {
        let words = match &self.error {
            Error::SignedOut => {
                "sign in with the name of your account, and with a key made for this app on its \
                 page. Your own password does not work here"
                    .to_owned()
            }
            Error::CutOff => "somebody cut this key off".to_owned(),
            other => other.to_string(),
        };
        let headers = [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ];
        let mut out = (self.status, headers, words + "\n").into_response();
        let set = out.headers_mut();
        if self.status == StatusCode::UNAUTHORIZED {
            let how = "Basic realm=\"node.black\", charset=\"UTF-8\"";
            set.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static(how));
        }
        self.say_when(set);
        out
    }

    /// How long to wait, if that is the problem.
    fn say_when(&self, headers: &mut HeaderMap) {
        if let Some(wait) = self.wait {
            let seconds = HeaderValue::from(wait.as_secs().max(1));
            headers.insert(header::RETRY_AFTER, seconds);
        }
    }

    /// Too many tries. Nothing was looked at.
    pub(crate) fn wait(wait: Duration) -> Self {
        let seconds = wait.as_secs().max(1);
        let why = format!("too many tries. Wait {seconds} seconds and try again");
        Self {
            wait: Some(wait),
            ..Self::with(Error::refused(why), StatusCode::TOO_MANY_REQUESTS)
        }
    }
}

/// Whether a key does not let anybody in any more, for whatever reason.
pub(crate) fn is_out(error: &Error) -> bool {
    matches!(error, Error::SignedOut | Error::CutOff)
}

/// Every error has one status. There is no catch-all, so a new error does not
/// compile until somebody has decided.
fn status(error: &Error) -> StatusCode {
    match error {
        Error::SignedOut | Error::CutOff => StatusCode::UNAUTHORIZED,
        Error::NotFound { .. } => StatusCode::NOT_FOUND,
        Error::NoAccess { .. } | Error::Prove => StatusCode::FORBIDDEN,
        Error::BadInput { .. } => StatusCode::BAD_REQUEST,
        Error::Refused { .. } | Error::Taken { .. } | Error::Conflict { .. } => {
            StatusCode::CONFLICT
        }
        Error::Full { .. } => StatusCode::INSUFFICIENT_STORAGE,
        Error::Unsupported { .. } => StatusCode::UNPROCESSABLE_ENTITY,
        Error::Unavailable { .. } => StatusCode::SERVICE_UNAVAILABLE,
        Error::Broken { .. } => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

impl From<Error> for Fail {
    fn from(error: Error) -> Self {
        Self {
            status: status(&error),
            error,
            wait: None,
        }
    }
}

/// The error as every door sends it: the fields from the list, and `message`.
pub(crate) fn error_json(error: &Error) -> Value {
    let mut out = serde_json::to_value(error).unwrap_or_default();
    if let Value::Object(out) = &mut out {
        out.insert("message".into(), error.to_string().into());
    }
    out
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        let mut body = error_json(&self.error);
        // Said twice, for whoever only knows the errors from before this one.
        if let (Error::Prove, Value::Object(body)) = (&self.error, &mut body) {
            body.insert("prove".into(), true.into());
        }
        let mut out = json(self.status, &body);
        self.say_when(out.headers_mut());
        out
    }
}

/// An answer as JSON. Never kept by a browser, because access can end. Never a
/// part of another page either: that page could see whether there was something.
pub(crate) fn json(status: StatusCode, body: &impl Serialize) -> Response {
    match serde_json::to_vec(body) {
        Ok(bytes) => {
            let headers = [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                (
                    header::CONTENT_SECURITY_POLICY,
                    "default-src 'none'; frame-ancestors 'none'",
                ),
                (
                    HeaderName::from_static("cross-origin-resource-policy"),
                    "same-origin",
                ),
            ];
            (status, headers, bytes).into_response()
        }
        Err(e) => Fail::from(Error::broken(format!("the answer is not JSON: {e}"))).into_response(),
    }
}

/// [`json`] for something that worked.
pub(crate) fn ok(body: &impl Serialize) -> Response {
    json(StatusCode::OK, body)
}
