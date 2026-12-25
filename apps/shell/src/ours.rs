//! Only in builds for ourselves: pages straight from `vite` on the Mac beside the phone, so that
//! changing a screen needs no new app, and what the pages that try a phone need. `docs/APPS.md`
//! says how to use them.

use tauri::{AppHandle, Builder, Wry, http::Response};

/// Where `pnpm --filter @node-black/shell dev` listens. An emulator gets there with `adb reverse`.
const VITE: &str = "http://localhost:5183";

/// Serves `nbk-dev://localhost/`. For Tauri such a page is one of our own, so it may ask Rust for
/// the same things as the page inside the app.
pub(crate) fn serve(builder: Builder<Wry>) -> Builder<Wry> {
    let http = crate::line::client();
    builder.register_asynchronous_uri_scheme_protocol("nbk-dev", move |_, request, answer| {
        let path = request.uri().path_and_query().map_or("/", |p| p.as_str());
        let mut ask = http.get(format!("{VITE}{path}"));
        // `vite` answers a script and a page differently.
        if let Some(accept) = request.headers().get("accept") {
            ask = ask.header("accept", accept);
        }
        tauri::async_runtime::spawn(async move {
            let done = async {
                let got = ask.send().await?;
                let mut out = Response::builder().status(got.status());
                if let Some(kind) = got.headers().get("content-type") {
                    out = out.header("content-type", kind);
                }
                Ok::<_, reqwest::Error>(out.body(got.bytes().await?.to_vec()))
            };
            let page = match done.await {
                Ok(Ok(page)) => page,
                Ok(Err(e)) => Response::new(e.to_string().into_bytes()),
                Err(e) => Response::new(format!("vite does not answer: {e}").into_bytes()),
            };
            answer.respond(page);
        });
    })
}

/// A line for the log of the phone, where a program can read it.
#[tauri::command]
pub(crate) fn said(line: &str) {
    println!("{line}");
}

/// Keeps a secret, reads it back and forgets it. True if all of that worked.
#[tauri::command]
pub(crate) async fn try_secret(app: AppHandle) -> Result<bool, String> {
    crate::line::try_secret(&app)
}
