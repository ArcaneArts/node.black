//! What a phone app needs from the phone, and Tauri does not do: safe areas and the clock's color,
//! notices at the right time, the share sheet in both directions, and files from the page.
//!
//! The work is in `ios/` and `android/`. Pages use it through `apps/shell/web/phone.ts`. On a
//! computer this plugin does not exist.
#![cfg(mobile)]

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Manager, Runtime,
    plugin::{Builder, PluginHandle, TauriPlugin, mobile::PluginInvokeError},
};

/// What the phone answers. Tauri's own error has no place for a no from an iPhone.
pub type Result<T> = std::result::Result<T, PluginInvokeError>;

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_nbk_phone);

/// A notice at a time. The phone shows it whether or not the app runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    /// Whoever sets one with the same name replaces it.
    pub id: String,
    /// Milliseconds since 1970, in UTC.
    pub at: i64,
    /// The first line.
    pub title: String,
    /// More words, if any.
    #[serde(default)]
    pub body: String,
    /// Where a tap goes, as an address of the app: `/node/k29x`.
    #[serde(default)]
    pub link: String,
}

/// The phone, for Rust.
pub struct Phone<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> Phone<R> {
    /// These are all the reminders from now on. Earlier ones that are missing here are forgotten.
    ///
    /// # Errors
    ///
    /// If the phone refuses, for example because notices are turned off.
    pub fn remind(&self, all: &[Reminder]) -> Result<()> {
        #[derive(Serialize)]
        struct All<'a> {
            all: &'a [Reminder],
        }
        let done: Result<serde::de::IgnoredAny> = self.0.run_mobile_plugin("remind", All { all });
        done.map(drop)
    }
}

/// A file, where Rust can open it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct File {
    /// Where it is.
    pub path: std::path::PathBuf,
    /// What it was called.
    pub name: String,
    /// Such as `image/png`, if the phone knows.
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
}

/// What another app gave us through the share sheet.
#[derive(Debug, Clone, Deserialize)]
pub struct Shared {
    /// Words or an address.
    #[serde(default)]
    pub text: Option<String>,
    /// What it is about, if the other app says.
    #[serde(default)]
    pub title: Option<String>,
    /// Files, already copied. They are ours now.
    #[serde(default)]
    pub files: Vec<File>,
}

/// What came from outside since somebody last asked.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct Arrived {
    /// A link, or where a tapped notice leads. On the iPhone Tauri hears of links.
    #[serde(default)]
    pub link: Option<String>,
    /// From the share sheet.
    #[serde(default)]
    pub shared: Vec<Shared>,
}

/// The share sheet, in both directions. Only for Rust, because a page has no business with paths.
impl<R: Runtime> Phone<R> {
    /// What came from outside. Each thing is given out once.
    ///
    /// # Errors
    ///
    /// If the phone gives an answer nobody understands.
    pub async fn arrived(&self) -> Result<Arrived> {
        self.0.run_mobile_plugin_async("arrived", ()).await
    }

    /// Shows the share sheet. Says whether somebody went through with it, where the phone tells.
    ///
    /// # Errors
    ///
    /// If there is no screen to show it on.
    pub async fn share(
        &self,
        text: Option<&str>,
        url: Option<&str>,
        files: &[std::path::PathBuf],
    ) -> Result<bool> {
        #[derive(Serialize)]
        struct What<'a> {
            text: Option<&'a str>,
            url: Option<&'a str>,
            files: &'a [std::path::PathBuf],
        }
        #[derive(Deserialize)]
        struct Done {
            done: bool,
        }
        let what = What { text, url, files };
        let done = self.0.run_mobile_plugin_async::<Done>("share", what);
        done.await.map(|it| it.done)
    }
}

/// Secrets, in the keychain or the keystore. Only for Rust: no page may ask for these.
impl<R: Runtime> Phone<R> {
    /// Keeps one, or forgets it.
    ///
    /// # Errors
    ///
    /// If the phone cannot keep it.
    pub fn keep_secret(&self, name: &str, value: Option<&str>) -> Result<()> {
        #[derive(Serialize)]
        struct Keep<'a> {
            name: &'a str,
            value: Option<&'a str>,
        }
        let keep = Keep { name, value };
        let done: Result<serde::de::IgnoredAny> = self.0.run_mobile_plugin("keepSecret", keep);
        done.map(drop)
    }

    /// The one with that name.
    ///
    /// # Errors
    ///
    /// If the phone does not give it out, such as before it was unlocked for the first time.
    pub fn secret(&self, name: &str) -> Result<Option<String>> {
        #[derive(Serialize)]
        struct Ask<'a> {
            name: &'a str,
        }
        #[derive(Deserialize)]
        struct Found {
            value: Option<String>,
        }
        let found: Found = self.0.run_mobile_plugin("secret", Ask { name })?;
        Ok(found.value)
    }
}

/// Gives Rust the phone.
pub trait PhoneExt<R: Runtime> {
    /// The phone.
    fn phone(&self) -> &Phone<R>;
}

impl<R: Runtime, T: Manager<R>> PhoneExt<R> for T {
    fn phone(&self) -> &Phone<R> {
        self.state::<Phone<R>>().inner()
    }
}

/// Call this before Tauri begins. What started the app, a tapped notice and work in the background
/// are all over before a plugin hears of anything. `ios/Sources/Early.swift` has the other half.
#[cfg(target_os = "ios")]
pub fn early() {
    unsafe extern "C" {
        fn nbk_early();
    }
    // SAFETY: it takes nothing and returns nothing, and only leaves word with iOS.
    unsafe { nbk_early() }
}

/// How it is with a computer in the same network.
#[cfg(target_os = "ios")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Near {
    /// It answers.
    There,
    /// The system does not let this app into the network.
    Closed,
    /// Nobody answers.
    Nobody,
}

/// Connects once, and lets iOS ask whether this app may. `ios/Sources/Near.swift` has the other
/// half. It takes as long as somebody thinks about it, so it needs a thread of its own.
#[cfg(target_os = "ios")]
pub fn near(host: &str, port: u16) -> Near {
    unsafe extern "C" {
        fn nbk_near(host: *const std::ffi::c_char, port: u16) -> i32;
    }
    let Ok(host) = std::ffi::CString::new(host) else {
        return Near::Nobody;
    };
    // SAFETY: the name is there until it returns, and it only reads it.
    match unsafe { nbk_near(host.as_ptr(), port) } {
        0 => Near::There,
        1 => Near::Closed,
        _ => Near::Nobody,
    }
}

/// Keeps something for our other apps on this phone, or forgets it. `ios/Sources/Together.swift` has
/// the other half. It does nothing in a build that may not.
#[cfg(target_os = "ios")]
pub fn keep_together(value: Option<&str>) {
    unsafe extern "C" {
        fn nbk_together_keep(value: *const std::ffi::c_char);
    }
    let value = value.and_then(|value| std::ffi::CString::new(value).ok());
    let value = value
        .as_ref()
        .map_or(std::ptr::null(), |value| value.as_ptr());
    // SAFETY: it is there until it returns, and it only reads it.
    unsafe { nbk_together_keep(value) }
}

/// What one of our other apps kept.
#[cfg(target_os = "ios")]
#[must_use]
pub fn together() -> Option<String> {
    unsafe extern "C" {
        fn nbk_together() -> *mut std::ffi::c_char;
        fn free(it: *mut std::ffi::c_void);
    }
    // SAFETY: it is either nothing or a text of its own that ends, and it is ours to free, once.
    unsafe {
        let found = nbk_together();
        if found.is_null() {
            return None;
        }
        let text = std::ffi::CStr::from_ptr(found)
            .to_str()
            .ok()
            .map(str::to_owned);
        free(found.cast());
        text
    }
}

/// The plugin.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("nbk-phone")
        .setup(|app: &AppHandle<R>, api| {
            #[cfg(target_os = "ios")]
            let handle = api.register_ios_plugin(init_plugin_nbk_phone)?;
            #[cfg(target_os = "android")]
            let handle = api.register_android_plugin("black.node.phone", "PhonePlugin")?;
            app.manage(Phone(handle));
            Ok(())
        })
        .build()
}
