//! What an app does while nobody looks at it: finish what is moving when somebody leaves, and look
//! for news now and then. The phone decides when, and calls in here. A computer needs none of this,
//! because the app stays in the tray.
//!
//! There may be no page and no Tauri at all. Android starts a process for this alone.

use crate::{
    line,
    news::{self, News, Whose},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Why the phone lets us work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// Somebody just left the app.
    Left,
    /// It is a good moment, says the phone.
    Regular,
}

/// The time there is, and whether it is over.
#[derive(Debug, Clone, Copy)]
pub struct Moment {
    /// Why there is any.
    pub why: Why,
    until: Instant,
}

impl Moment {
    /// Ask before every step. After a yes there is about a second left.
    #[must_use]
    pub fn over(&self) -> bool {
        STOP.load(Ordering::Relaxed) || Instant::now() >= self.until
    }

    /// Comes back when the time is over.
    async fn ends(&self) {
        while !self.over() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
}

/// One time that we were let work, for "last looked 10 minutes ago".
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Looked {
    /// Milliseconds since 1970.
    pub at: u64,
    /// Why.
    pub why: Why,
    /// How long it took, in milliseconds.
    pub took: u64,
}

static STOP: AtomicBool = AtomicBool::new(false);
static FOLDER: OnceLock<PathBuf> = OnceLock::new();
const FILE: &str = "looked.json";
const KEPT: usize = 40;

/// Says where this app keeps its things. On an iPhone the work begins without being told.
pub(crate) fn lives_in(folder: PathBuf) {
    let _ = FOLDER.set(folder);
}

/// When we were last let work, newest last.
pub(crate) fn looked(folder: &Path) -> Vec<Looked> {
    let kept = fs::read(folder.join(FILE)).unwrap_or_default();
    serde_json::from_slice(&kept).unwrap_or_default()
}

/// What the native half knows and we do not. There may be no Tauri to ask.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
struct Told {
    /// The key to the server, if somebody is signed in.
    key: Option<String>,
    /// Which app this is: `main`, `calendar`.
    app: String,
    /// Which others are on the phone.
    others: Vec<String>,
    /// Where it looks for notices to show.
    tell: PathBuf,
}

/// Works for as long as it may, and returns early when there is nothing left to do. Notices to show
/// are in the file `told.tell` after that, for the native half.
fn work(folder: &Path, why: Why, most: Duration, told: &Told) {
    STOP.store(false, Ordering::Relaxed);
    let begun = Instant::now();
    let moment = Moment {
        why,
        until: begun + most,
    };
    // The sync engine goes here.
    if !moment.over() {
        news(folder, told, moment);
    }

    let mut all = looked(folder);
    let at = SystemTime::now().duration_since(UNIX_EPOCH);
    all.push(Looked {
        at: at.map_or(0, |at| at.as_millis() as u64),
        why,
        took: begun.elapsed().as_millis() as u64,
    });
    let old = all.len().saturating_sub(KEPT);
    // Only for people to look at, so nothing is lost if this fails.
    let _ = serde_json::to_vec(&all[old..]).map(|all| {
        let new = folder.join("looked.new");
        fs::write(&new, all).and_then(|()| fs::rename(&new, folder.join(FILE)))
    });
}

/// Asks the server what is new.
fn news(folder: &Path, told: &Told, moment: Moment) {
    let Some(server) = line::from_disk(folder, told.key.clone()) else {
        return;
    };
    let whose = Whose {
        app: &told.app,
        others: &told.others,
    };
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    let news = runtime.block_on(async {
        tokio::select! {
            news = news::all(&server, folder, whose) => news,
            () = moment.ends() => News::default(),
        }
    });
    if news != News::default() {
        let _ = serde_json::to_vec(&news).map(|all| fs::write(&told.tell, all));
    }
}

/// Called from `Work.swift`.
#[cfg(target_os = "ios")]
mod ios {
    use super::{Duration, FOLDER, Ordering, STOP, Why, work};
    use std::ffi::{CStr, c_char};

    // SAFETY: nothing else in the app has this name. `told` is text that ends with a zero and stays
    // until this returns, because Swift makes it for the call.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn nbk_work(why: i32, seconds: f64, told: *const c_char) {
        let why = if why == 0 { Why::Left } else { Why::Regular };
        // SAFETY: as above.
        let told = unsafe { CStr::from_ptr(told) };
        let told = serde_json::from_slice(told.to_bytes()).unwrap_or_default();
        if let Some(folder) = FOLDER.get() {
            work(
                folder,
                why,
                Duration::from_secs_f64(seconds.clamp(0.0, 600.0)),
                &told,
            );
        }
    }

    // SAFETY: as above.
    #[unsafe(no_mangle)]
    extern "C" fn nbk_work_stop() {
        STOP.store(true, Ordering::Relaxed);
    }
}

/// Called from `Work.kt`.
#[cfg(target_os = "android")]
mod android {
    use super::{Duration, Ordering, PathBuf, STOP, Why, work};
    use jni::{
        JNIEnv,
        objects::{JClass, JString},
        sys::jint,
    };

    /// Android stops a job after ten minutes, and tells us when it wants to earlier.
    const MOST: Duration = Duration::from_secs(9 * 60);

    // SAFETY: nothing else in the app has this name.
    #[unsafe(no_mangle)]
    extern "system" fn Java_black_node_phone_Work_run(
        mut env: JNIEnv<'_>,
        _: JClass<'_>,
        folder: JString<'_>,
        why: jint,
        told: JString<'_>,
    ) {
        let why = if why == 0 { Why::Left } else { Why::Regular };
        let told = env.get_string(&told).map(String::from).unwrap_or_default();
        let told = serde_json::from_str(&told).unwrap_or_default();
        if let Ok(folder) = env.get_string(&folder) {
            work(&PathBuf::from(String::from(folder)), why, MOST, &told);
        }
    }

    // SAFETY: as above.
    #[unsafe(no_mangle)]
    extern "system" fn Java_black_node_phone_Work_stop(_: JNIEnv<'_>, _: JClass<'_>) {
        STOP.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_the_last_times_and_no_more() {
        let folder = tempfile::tempdir().unwrap();
        for _ in 0..KEPT + 5 {
            work(
                folder.path(),
                Why::Regular,
                Duration::from_secs(1),
                &Told::default(),
            );
        }
        work(
            folder.path(),
            Why::Left,
            Duration::from_secs(1),
            &Told::default(),
        );
        let all = looked(folder.path());
        assert_eq!(all.len(), KEPT);
        assert_eq!(all.last().unwrap().why, Why::Left);
    }

    #[test]
    fn a_broken_file_is_not_the_end() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join(FILE), "{").unwrap();
        work(
            folder.path(),
            Why::Left,
            Duration::from_secs(1),
            &Told::default(),
        );
        assert_eq!(looked(folder.path()).len(), 1);
    }

    #[test]
    fn time_runs_out() {
        let moment = |most| Moment {
            why: Why::Left,
            until: Instant::now() + most,
        };
        STOP.store(false, Ordering::Relaxed);
        assert!(moment(Duration::ZERO).over());
        assert!(!moment(Duration::from_secs(60)).over());
    }
}
