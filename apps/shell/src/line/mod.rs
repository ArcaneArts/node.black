//! The line to the server. The page asks here, and never talks to the server itself: the key stays
//! in Rust, and the sync engine will answer in the same place later.

mod address;
mod http;
mod keys;
pub(crate) mod live;

use crate::{engine, handed};
use http::There;
pub(crate) use http::{Fail, Reply, Server, client};
#[cfg(debug_assertions)]
pub(crate) use keys::try_secret;
use reqwest::Client;
use serde_json::{Map, Value, json};
use std::{cmp::Ordering, fs, path::PathBuf};
use tauri::{
    AppHandle, Emitter, Manager, State, Url,
    async_runtime::spawn_blocking,
    http::{Request, Response, header},
};
use tokio::sync::RwLock;

/// The server this app belongs to. Somebody chose it once.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Place {
    address: Url,
    /// What the organization is called, if the server tells.
    name: Option<String>,
    /// The ID of whoever signed in last. What this device holds is theirs.
    #[serde(default)]
    user: Option<String>,
}

#[derive(Default)]
struct Now {
    place: Option<Place>,
    /// From the keychain. The page never sees it.
    key: Option<String>,
}

/// The line, for the whole app.
pub(crate) struct Line {
    http: Client,
    now: RwLock<Now>,
}

impl Default for Line {
    fn default() -> Self {
        Self {
            http: client(),
            now: RwLock::default(),
        }
    }
}

impl Line {
    fn stranger(&self, address: Url) -> Server {
        Server {
            http: self.http.clone(),
            address,
            key: None,
        }
    }

    /// The server, with the key if there is one.
    async fn server(&self) -> Reply<Server> {
        let now = self.now.read().await;
        let place = now.place.as_ref().ok_or_else(signed_out)?;
        Ok(Server {
            key: now.key.clone(),
            ..self.stranger(place.address.clone())
        })
    }
}

fn signed_out() -> Fail {
    Fail::Said(json!({"error": "signed_out"}))
}

fn file(app: &AppHandle) -> Reply<PathBuf> {
    let folder = app.path().app_data_dir().map_err(Fail::here)?;
    fs::create_dir_all(&folder).map_err(Fail::here)?;
    Ok(folder.join("place.json"))
}

/// Picks up where the app was.
pub(crate) fn begin(app: &AppHandle) {
    let read = || serde_json::from_slice(&fs::read(file(app).ok()?).ok()?).ok();
    let place: Option<Place> = read();
    // A key that cannot be read is no key, and neither is one of nobody knows whom. Then somebody
    // signs in again.
    let whose = place.as_ref().and_then(|place| place.user.as_ref());
    let key = whose.and_then(|_| keys::key(app).ok()?);
    *app.state::<Line>().now.blocking_write() = Now { place, key };
}

/// Opens what this device holds for whoever is signed in. Nothing that goes wrong with it keeps
/// them out: the page asks the server by itself.
pub(crate) async fn open_engine(app: &AppHandle) {
    // Nobody has tried it on a phone yet, and an app for one job has nothing to show it with.
    #[cfg(desktop)]
    let runs = crate::is_main(app);
    #[cfg(mobile)]
    let runs = false;
    if !runs {
        return;
    }
    let done = async {
        let line = app.state::<Line>();
        let user = line.now.read().await.place.as_ref()?.user.clone()?;
        let server = line.server().await.ok()?;
        server.key.as_ref()?;
        let all = app.path().app_data_dir();
        #[cfg(desktop)]
        let name = crate::desktop::computer().unwrap_or_else(|| here(app));
        #[cfg(mobile)]
        let name = here(app);
        #[cfg(desktop)]
        crate::desktop::follow(app, Ok(None));
        let open = move || engine::open(&all.map_err(|e| e.to_string())?, &server, &user, name);
        Some(
            spawn_blocking(open)
                .await
                .unwrap_or_else(|e| Err(e.to_string())),
        )
    };
    let Some(done) = done.await else { return };
    match &done {
        Ok(device) => {
            let app = app.clone();
            engine::tell(device, move |what, it| {
                let _ = app.emit(what, it);
            });
        }
        Err(why) => eprintln!("the sync engine did not start: {why}"),
    }
    #[cfg(desktop)]
    crate::desktop::follow(app, done.map(Some));
}

/// Nobody works for them any more. What this device holds stays, for when they are back.
fn close_engine(app: &AppHandle) {
    engine::close();
    #[cfg(desktop)]
    crate::desktop::follow(app, Ok(None));
    #[cfg(mobile)]
    let _ = app;
}

/// The ID of whoever is signed in.
#[cfg(desktop)]
pub(crate) fn user(app: &AppHandle) -> Option<String> {
    let line = app.state::<Line>();
    let now = line.now.try_read().ok()?;
    now.key.as_ref()?;
    now.place.as_ref()?.user.clone()
}

/// Where that server is. Links to it are ours too.
#[cfg(desktop)]
pub(crate) fn address(app: &AppHandle) -> Option<Url> {
    let line = app.state::<Line>();
    let now = line.now.try_read().ok()?;
    now.place.as_ref().map(|place| place.address.clone())
}

/// The server this app belongs to, and whether somebody is signed in.
#[derive(serde::Serialize)]
pub(crate) struct Here {
    #[serde(flatten)]
    place: Place,
    signed_in: bool,
}

/// The server this app belongs to, or nothing yet.
#[tauri::command]
pub(crate) async fn place(line: State<'_, Line>) -> Reply<Option<Here>> {
    let now = line.now.read().await;
    Ok(now.place.clone().map(|place| Here {
        place,
        signed_in: now.key.is_some(),
    }))
}

/// A server, before this app belongs to it.
#[derive(serde::Serialize)]
pub(crate) struct Found {
    #[serde(flatten)]
    place: Place,
    /// Whether what we say to it is protected on the way.
    safe: bool,
    /// The code, if it was an invite link.
    invite: Option<String>,
}

/// What came of looking for one. `Answer` in `apps/desktop/web/first/where.tsx`.
#[derive(serde::Serialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum Looked {
    Found(Found),
    /// Nobody answers.
    Nobody {
        address: Url,
    },
    /// Somebody does, and it is not one of ours.
    Other {
        address: Url,
    },
    /// It is ours, and too old for this app.
    ServerOld {
        address: Url,
    },
    /// It is ours, and this app is too old for it.
    AppOld {
        address: Url,
    },
    /// What was typed is no address.
    NoAddress,
}

/// Finds the server somebody typed the address of.
#[tauri::command]
pub(crate) async fn find_server(line: State<'_, Line>, text: String) -> Reply<Looked> {
    let Some(typed) = address::read(&text) else {
        return Ok(Looked::NoAddress);
    };
    let mut last = Looked::NoAddress;
    for address in typed.try_these {
        last = match line.stranger(address.clone()).about().await {
            There::Ours { name, fits } => {
                return Ok(match fits {
                    Ordering::Equal => Looked::Found(Found {
                        safe: address.scheme() == "https",
                        place: Place {
                            address,
                            name,
                            user: None,
                        },
                        invite: typed.invite,
                    }),
                    Ordering::Less => Looked::ServerOld { address },
                    Ordering::Greater => Looked::AppOld { address },
                });
            }
            There::Other => Looked::Other { address },
            // Whatever was at the first address says more than that nobody is at the second.
            There::Nobody if matches!(last, Looked::Other { .. }) => last,
            There::Nobody => Looked::Nobody { address },
        };
    }
    Ok(last)
}

/// This app belongs to that server from now on. With nothing, it belongs to none, and forgets the
/// key of the last one.
#[tauri::command]
pub(crate) async fn belong(app: AppHandle, line: State<'_, Line>, to: Option<Place>) -> Reply<()> {
    let file = file(&app)?;
    let mut now = line.now.write().await;
    if now.key.take().is_some() {
        keys::keep(&app, None).map_err(Fail::here)?;
        close_engine(&app);
    }
    match &to {
        Some(place) => {
            fs::write(file, serde_json::to_vec(place).map_err(Fail::here)?).map_err(Fail::here)?;
        }
        None => {
            let _ = fs::remove_file(file);
        }
    }
    now.place = to;
    Ok(())
}

/// One step of signing in or out, as in `POST /auth/{step}`. If the server gives a key it is kept
/// here, and the page hears everything else.
#[tauri::command]
pub(crate) async fn auth(
    app: AppHandle,
    line: State<'_, Line>,
    step: String,
    mut with: Map<String, Value>,
) -> Reply {
    if step.is_empty() || !step.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        return Err(Fail::here("this is no step"));
    }
    let server = line.server().await?;
    if step == "sign_out" {
        // Without a connection the server hears nothing, and the key is gone from here all the same.
        let _ = server.auth(&step, &json!({})).await;
        close_engine(&app);
        forget(&app, &line).await?;
        return Ok(Value::Null);
    }
    if ["password", "accept"].contains(&step.as_str()) {
        with.insert("app".into(), here(&app).into());
    }
    let mut answer = server.auth(&step, &Value::Object(with)).await?;
    if let Some(Value::String(key)) = answer.as_object_mut().and_then(|a| a.remove("key")) {
        keys::keep(&app, Some(&key)).map_err(Fail::here)?;
        let place = {
            let mut now = line.now.write().await;
            now.key = Some(key);
            if let Some(place) = &mut now.place {
                place.user = answer["user"]["id"].as_str().map(str::to_owned);
            }
            serde_json::to_vec(&now.place).map_err(Fail::here)?
        };
        fs::write(file(&app)?, place).map_err(Fail::here)?;
        open_engine(&app).await;
        let _ = app.emit("signed-in", ());
    }
    Ok(answer)
}

/// Nobody is signed in any more. If the server said so, the engine hears it as well, and stays to
/// put away what is not theirs to keep.
async fn forget(app: &AppHandle, line: &Line) -> Reply<()> {
    let had = line.now.write().await.key.take();
    keys::keep(app, None).map_err(Fail::here)?;
    if had.is_some() {
        let _ = app.emit("signed-out", ());
    }
    Ok(())
}

/// What this is called in the list of what is connected to an account.
fn here(app: &AppHandle) -> String {
    let name = app.config().product_name.clone().unwrap_or_default();
    // Somebody with two Macs has to know which one to cut off.
    #[cfg(desktop)]
    if let Some(computer) = crate::desktop::computer() {
        return format!("{name} on {computer}");
    }
    let on = match std::env::consts::OS {
        "ios" => "iPhone",
        "android" => "Android",
        "macos" => "a Mac",
        "windows" => "Windows",
        _ => "Linux",
    };
    format!("{name} on {on}")
}

/// Does one operation. `handed` is the name of a file from the page with the contents.
#[tauri::command]
pub(crate) async fn run(
    app: AppHandle,
    line: State<'_, Line>,
    op: String,
    mut input: Map<String, Value>,
    request: Option<String>,
    handed: Option<String>,
) -> Reply {
    if op.is_empty() || !op.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        return Err(Fail::here("this is no operation"));
    }
    if let Some(request) = &request {
        input.insert("request".into(), request.as_str().into());
    }
    let server = line.server().await?;
    if server.key.is_none() {
        return Err(signed_out());
    }
    let done = match handed {
        None if op == "read" => server.text(&input).await,
        None => server.run(&op, &input).await,
        Some(name) => {
            let folder = handed::folder(&app).map_err(Fail::here)?;
            let file = handed::file(&folder, &name)
                .ok_or_else(|| Fail::here("this is no name for a file"))?;
            let tell = |sent, all| {
                let _ = app.emit(
                    "sent",
                    json!({"request": request, "sent": sent, "all": all}),
                );
            };
            let done = server.send(&op, &input, &file, tell).await;
            // If nobody answered, the page tries again with the same file.
            if !matches!(done, Err(Fail::Unreachable(_))) {
                let _ = fs::remove_file(file);
            }
            done
        }
    };
    // Somebody cut this app off. The first screen comes back.
    if matches!(&done, Err(e) if e.signed_out()) {
        forget(&app, &line).await?;
    }
    done
}

/// Contents for the page, at `nbk://localhost/read?ref=…`: pictures, films, downloads.
pub(crate) async fn contents(app: AppHandle, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let plain = |status: u16| {
        let mut out = Response::new(Vec::new());
        *out.status_mut() = status.try_into().unwrap_or_default();
        out
    };
    let line = app.state::<Line>();
    let Ok(server) = line.server().await else {
        return plain(401);
    };
    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|r| r.to_str().ok());
    let query = request.uri().query().unwrap_or_default();
    let Ok(answer) = server.contents(query, range).await else {
        return plain(504);
    };
    let mut out = plain(answer.status().as_u16());
    for name in [
        header::CONTENT_TYPE,
        header::CONTENT_RANGE,
        header::CONTENT_DISPOSITION,
        header::CONTENT_SECURITY_POLICY,
        header::ACCEPT_RANGES,
        header::ETAG,
        header::X_CONTENT_TYPE_OPTIONS,
    ] {
        if let Some(value) = answer.headers().get(&name) {
            out.headers_mut().insert(name, value.clone());
        }
    }
    match answer.bytes().await {
        Ok(bytes) => {
            *out.body_mut() = bytes.into();
            out
        }
        Err(_) => plain(504),
    }
}
