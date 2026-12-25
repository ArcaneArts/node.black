//! Bytes from the page, in a file.
//!
//! A page has a picture somebody chose, or a text to save. It hands it over in pieces, and then
//! Rust has a file of any size without ever holding it in memory. On Android the pieces come
//! through `Handed.kt`, because there a page cannot send bytes to Rust the usual way.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use tauri::{AppHandle, Manager, ipc::InvokeBody, ipc::Request};

/// What nobody took after this long is thrown away.
const FORGOTTEN: Duration = Duration::from_secs(24 * 3600);

/// The folder. Android's half uses the same one.
pub(crate) fn folder(app: &AppHandle) -> tauri::Result<PathBuf> {
    let folder = app.path().app_cache_dir()?.join("handed");
    fs::create_dir_all(&folder)?;
    Ok(folder)
}

/// The file with that name, if it is a name and not a way out of the folder.
pub(crate) fn file(folder: &Path, name: &str) -> Option<PathBuf> {
    let good = (8..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    good.then(|| folder.join(name))
}

/// Takes a file into the folder that came from somewhere else, and says what it is called there.
#[cfg(any(mobile, test))]
pub(crate) fn take(folder: &Path, from: &Path) -> std::io::Result<String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let name = format!(
        "in-{}-{}",
        now.as_nanos(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let to = folder.join(&name);
    if fs::rename(from, &to).is_err() {
        fs::copy(from, &to)?;
        fs::remove_file(from)?;
    }
    // Its folder was made for it. If something else is still in there, this does nothing.
    if let Some(own) = from.parent() {
        let _ = fs::remove_dir(own);
    }
    Ok(name)
}

/// Adds a piece to a file. The name is in the header `name`.
#[tauri::command]
pub(crate) fn hand(app: AppHandle, request: Request<'_>) -> Result<(), String> {
    let name = request.headers().get("name").and_then(|n| n.to_str().ok());
    let folder = folder(&app).map_err(|e| e.to_string())?;
    let file = name
        .and_then(|name| file(&folder, name))
        .ok_or("this is not a name for a file")?;
    let InvokeBody::Raw(piece) = request.body() else {
        return Err("a piece is bytes".into());
    };
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .map_err(|e| e.to_string())?;
    file.write_all(piece).map_err(|e| e.to_string())
}

/// What arrived, for the page that tries everything.
#[cfg(debug_assertions)]
#[derive(serde::Serialize)]
pub(crate) struct Is {
    size: usize,
    sha256: String,
}

/// Looks at a file and throws it away. Only in builds for ourselves.
#[cfg(debug_assertions)]
#[tauri::command]
pub(crate) fn handed_is(app: AppHandle, name: &str) -> Result<Is, String> {
    let folder = folder(&app).map_err(|e| e.to_string())?;
    let file = file(&folder, name).ok_or("this is not a name for a file")?;
    let bytes = fs::read(&file).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(file);
    let hash = <sha2::Sha256 as sha2::Digest>::digest(&bytes);
    Ok(Is {
        size: bytes.len(),
        sha256: hash.iter().map(|b| format!("{b:02x}")).collect(),
    })
}

/// Throws away what nobody took.
pub(crate) fn tidy(folder: &Path) {
    let old = |at: SystemTime| at.elapsed().is_ok_and(|age| age > FORGOTTEN);
    for one in fs::read_dir(folder).into_iter().flatten().flatten() {
        if one.metadata().and_then(|m| m.modified()).is_ok_and(old) {
            let path = one.path();
            let _ = if path.is_dir() {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_stays_in_the_folder() {
        let folder = Path::new("/cache/handed");
        let good = "3f9c0a52-0c1e-4a55-9a7a-0f1de0a6a001";
        assert_eq!(file(folder, good), Some(folder.join(good)));
        for bad in [
            "",
            "short",
            "../../../etc/passwd",
            "a/b/c/d/e/f/g",
            "UPPERCASE",
            "........",
        ] {
            assert_eq!(file(folder, bad), None, "{bad}");
        }
        assert_eq!(file(folder, &"a".repeat(65)), None);
    }

    #[test]
    fn what_comes_from_outside_gets_a_name_of_its_own() {
        let (folder, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let own = outside.path().join("own");
        fs::create_dir(&own).unwrap();
        for one in ["a.txt", "b.txt"] {
            fs::write(own.join(one), one).unwrap();
        }
        let first = take(folder.path(), &own.join("a.txt")).unwrap();
        assert!(own.exists());
        let second = take(folder.path(), &own.join("b.txt")).unwrap();
        assert!(!own.exists());
        assert_ne!(first, second);
        let now = fs::read(file(folder.path(), &second).unwrap()).unwrap();
        assert_eq!(now, b"b.txt");
    }

    #[test]
    fn only_what_is_old_is_thrown_away() {
        let folder = tempfile::tempdir().unwrap();
        let (old, new) = (folder.path().join("old"), folder.path().join("new"));
        for one in [&old, &new] {
            fs::write(one, "x").unwrap();
        }
        let long_ago = SystemTime::now() - FORGOTTEN * 2;
        fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        tidy(folder.path());
        assert!(!old.exists() && new.exists());
    }
}
