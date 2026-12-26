//! Where the key to a server is kept: the keychain of an iPhone or a Mac, the keystore of Android,
//! and what Windows and Linux have for it. The page never sees one.

use tauri::AppHandle;

/// The name of the key in there.
const KEY: &str = "server";

#[cfg(mobile)]
mod place {
    use tauri::AppHandle;
    use tauri_plugin_nbk_phone::PhoneExt;

    pub(super) fn get(app: &AppHandle, name: &str) -> Result<Option<String>, String> {
        app.phone().secret(name).map_err(|e| e.to_string())
    }
    pub(super) fn set(app: &AppHandle, name: &str, value: Option<&str>) -> Result<(), String> {
        app.phone()
            .keep_secret(name, value)
            .map_err(|e| e.to_string())
    }
}

#[cfg(desktop)]
mod place {
    use keyring::{Entry, Error};
    use tauri::AppHandle;

    fn entry(app: &AppHandle, name: &str) -> Result<Entry, String> {
        Entry::new(&app.config().identifier, name).map_err(|e| e.to_string())
    }
    /// Without an app, for a program that Git starts.
    pub(super) fn of(app: &str, name: &str) -> Option<String> {
        Entry::new(app, name).ok()?.get_password().ok()
    }
    pub(super) fn get(app: &AppHandle, name: &str) -> Result<Option<String>, String> {
        match entry(app, name)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    pub(super) fn set(app: &AppHandle, name: &str, value: Option<&str>) -> Result<(), String> {
        let entry = entry(app, name)?;
        match value {
            Some(value) => entry.set_password(value).map_err(|e| e.to_string()),
            None => match entry.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(e) => Err(e.to_string()),
            },
        }
    }
}

pub(crate) fn key(app: &AppHandle) -> Result<Option<String>, String> {
    place::get(app, KEY)
}

/// The key of the app with this identifier.
#[cfg(desktop)]
pub(crate) fn key_of(app: &str) -> Option<String> {
    place::of(app, KEY)
}

pub(crate) fn keep(app: &AppHandle, key: Option<&str>) -> Result<(), String> {
    place::set(app, KEY, key)
}

/// Whether a secret comes back as it was, and is gone when it was forgotten.
#[cfg(debug_assertions)]
pub(crate) fn try_secret(app: &AppHandle) -> Result<bool, String> {
    let secret = "k\u{fc}ste \u{1f6a2} 0123456789abcdef";
    place::set(app, "try", Some(secret))?;
    let came_back = place::get(app, "try")?.as_deref() == Some(secret);
    place::set(app, "try", None)?;
    Ok(came_back && place::get(app, "try")?.is_none())
}
