//! The sync engine: what this device holds for whoever is signed in.
//!
//! One for the whole process, because only one may work in a folder. Everybody has a folder of
//! their own at every server, since what is in it is what they can open.

use crate::line::{Fail, Reply, Server};
use nbk_core::{Error, NodeId, Target};
use nbk_remote::{How, Remote};
use nbk_sync::{Device, Heard, Keep, Settings};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tauri::{Url, async_runtime::spawn_blocking};

/// How many things it does at once.
const THREADS: usize = 4;
/// How long the last one may take to finish what it is asking the server.
const ENDS: Duration = Duration::from_secs(90);

static OPEN: Mutex<Option<Open>> = Mutex::new(None);
/// Held while one is opened, so that there are never two on the way.
static OPENING: Mutex<()> = Mutex::new(());

struct Open {
    folder: PathBuf,
    key: String,
    device: Device,
    threads: Vec<JoinHandle<()>>,
}

fn lock<T>(what: &'static Mutex<T>) -> MutexGuard<'static, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The engine, if somebody is signed in.
pub(crate) fn device() -> Option<Device> {
    lock(&OPEN).as_ref().map(|it| it.device.clone())
}

/// The folder of one person at one server.
fn folder(all: &Path, address: &Url, user: &str) -> PathBuf {
    let host = address.host_str().unwrap_or("server");
    let port = address.port().map(|p| format!("-{p}")).unwrap_or_default();
    let safe = |text: &str| -> String {
        let fine = |c: char| c.is_ascii_alphanumeric() || "-.".contains(c);
        text.chars()
            .map(|c| if fine(c) { c } else { '_' })
            .collect()
    };
    all.join("devices")
        .join(format!("{}{port}-{}", safe(host), safe(user)))
}

/// Opens it for whoever is signed in. Gives the one that is open already if it is theirs. This
/// waits for the disk, and for the last one to end if that was in the same folder.
pub(crate) fn open(
    all: &Path,
    server: &Server,
    user: &str,
    name: String,
) -> Result<Device, String> {
    let key = server.key.clone().ok_or("nobody is signed in")?;
    let folder = folder(all, &server.address, user);
    let _only = lock(&OPENING);
    if let Some(it) = &*lock(&OPEN)
        && it.folder == folder
        && it.key == key
    {
        return Ok(it.device.clone());
    }
    close();
    // Tauri has one, and work in the background without an app gets one here.
    let runtime = tauri::async_runtime::handle().inner().clone();
    let how = How {
        http: server.http.clone(),
        runtime: runtime.clone(),
        notes: Some(folder.clone()),
    };
    let remote: Arc<dyn nbk_sync::Server> =
        Arc::new(Remote::new(server.address.clone(), key.clone(), how));
    // Computers in the same network pass files to each other. Phones do not.
    #[cfg(desktop)]
    let remote = crate::desktop::near::around(remote, runtime)?;
    #[cfg(desktop)]
    let device_name = name.clone();
    let settings = Settings {
        name,
        ..Settings::default()
    };
    let began = Instant::now();
    let device = loop {
        match Device::open(&folder, remote.clone(), settings.clone()) {
            Err(nbk_sync::Error::InUse { .. }) if began.elapsed() < ENDS => {
                thread::sleep(Duration::from_millis(100));
            }
            done => break done.map_err(|e| e.to_string())?,
        }
    };
    // A repository is a checkout, and Git's business.
    #[cfg(desktop)]
    device.look_after(Arc::new(nbk_checkout::Checkouts::new(nbk_checkout::How {
        address: server.address.clone(),
        user: user.to_owned(),
        key: key.clone(),
        device: device_name,
        helper: crate::desktop::git::helper(all),
    })));
    *lock(&OPEN) = Some(Open {
        folder,
        key,
        device: device.clone(),
        threads: device.start(THREADS),
    });
    Ok(device)
}

/// Nobody is signed in any more. What this device holds stays, and is there again when the same
/// person signs in. Nobody waits for what is still being asked. This comes before the server hears
/// that somebody signs out, see [`Device::sign_out`].
pub(crate) fn close() {
    let Some(it) = lock(&OPEN).take() else { return };
    it.device.sign_out();
    #[cfg(desktop)]
    crate::desktop::near::over();
    thread::spawn(move || {
        for thread in it.threads {
            // One that ended in a panic has said so by itself.
            let _ = thread.join();
        }
    });
}

/// Tells the page what happens on this device, for as long as the engine runs.
pub(crate) fn tell(device: &Device, say: impl Fn(&'static str, Value) + Send + 'static) {
    let heard = device.hear();
    thread::spawn(move || {
        for it in heard {
            match it {
                Heard::Node(_) | Heard::Folder(_) | Heard::SignedOut(_) => {
                    say("changed", Value::Null);
                }
                Heard::Online(on) => say("online", on.into()),
                Heard::Notice(_) | Heard::Moving(_) | Heard::Trouble(_) => {}
            }
        }
    });
}

/// An error, the way the server says it.
fn said(error: &Error) -> Fail {
    if matches!(error, Error::Unavailable { .. }) {
        return Fail::Unreachable(error.to_string());
    }
    let mut out = serde_json::to_value(error).unwrap_or_else(|_| json!({"error": "broken"}));
    out["message"] = error.to_string().into();
    Fail::Said(out)
}

/// How much of each node is on this device: `online`, `here` or `always`. Refs that nobody knows
/// are left out.
#[tauri::command]
pub(crate) async fn keeps(refs: Vec<String>) -> Reply<BTreeMap<String, &'static str>> {
    let Some(device) = device() else {
        return Ok(BTreeMap::new());
    };
    let done = spawn_blocking(move || {
        let of = |text: String| {
            let node: NodeId = text.strip_prefix("node:")?.parse().ok()?;
            let keep = match device.keeps(&node).ok()? {
                Keep::Always => "always",
                Keep::Opened => "here",
                Keep::Online => "online",
            };
            Some((text, keep))
        };
        refs.into_iter().filter_map(of).collect()
    });
    done.await.map_err(Fail::here)
}

/// What somebody chose to always sync here.
#[tauri::command]
pub(crate) async fn chosen() -> Reply<Vec<String>> {
    let Some(device) = device() else {
        return Ok(Vec::new());
    };
    let done = spawn_blocking(move || device.chosen()).await;
    let all = done.map_err(Fail::here)?.map_err(|e| said(&e))?;
    Ok(all.into_iter().map(|it| it.r#ref.to_string()).collect())
}

/// Always syncs something here, or no longer.
#[tauri::command]
pub(crate) async fn always(r#ref: String, on: bool) -> Reply<()> {
    let Some(device) = device() else {
        return Err(Fail::here("there is no engine"));
    };
    let node: Target = r#ref.parse().map_err(|e: Error| said(&e))?;
    let done = spawn_blocking(move || device.always(&node, on)).await;
    done.map_err(Fail::here)?.map_err(|e| said(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_has_a_folder_of_their_own() {
        let all = Path::new("/data");
        let of = |address: &str, user: &str| folder(all, &Url::parse(address).unwrap(), user);
        let sam = of("https://files.example.org", "n1");
        assert_eq!(sam, Path::new("/data/devices/files.example.org-n1"));
        assert_ne!(sam, of("https://files.example.org", "n2"));
        assert_ne!(sam, of("https://files.example.org:8443", "n1"));
        assert_ne!(sam, of("https://other.example.org", "n1"));
        // Nothing a server says leads out of it.
        let odd = of("https://files.example.org", "../../n1");
        assert_eq!(odd.parent(), Some(Path::new("/data/devices")));
    }

    #[test]
    fn whoever_signs_in_again_finds_the_same_folder() {
        let all = tempfile::tempdir().unwrap();
        // Nobody answers there, and that is fine: opening asks nobody.
        let server = |key: &str| Server {
            http: crate::line::client(),
            address: Url::parse("http://127.0.0.1:9").unwrap(),
            key: Some(key.into()),
        };
        let open = |key: &str, user: &str| open(all.path(), &server(key), user, "test".into());
        let first = open("one", "n1").unwrap();
        assert!(device().is_some());
        // The same again is the same, and a new key opens the same folder once more. For that the
        // last one has to be gone from everywhere.
        drop(open("one", "n1").unwrap());
        drop(first);
        drop(open("two", "n1").unwrap());
        drop(open("two", "n2").unwrap());
        assert_eq!(all.path().join("devices").read_dir().unwrap().count(), 2);
        close();
        assert!(device().is_none());
    }
}
