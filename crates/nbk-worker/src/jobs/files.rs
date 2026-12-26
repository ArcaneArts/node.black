//! Reading what a job left behind.
//!
//! A job can leave a link that leads to the key of this computer, or to anything
//! else that this program may read and the job may not. So no link is ever
//! followed here, in no part of a path.

use nbk_link::words::jobs::is_below;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// How many files one job can give back.
const MOST: usize = 10_000;

/// Opens an ordinary file below a folder, without going through any link.
#[cfg(unix)]
pub(crate) fn open(folder: &Path, path: &str) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let look = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let folders = look | OFlags::DIRECTORY;
    let mut at = open(folder, folders, Mode::empty())?;
    let (above, name) = path.rsplit_once('/').unwrap_or(("", path));
    for step in above.split('/').filter(|step| !step.is_empty()) {
        at = openat(&at, step, folders, Mode::empty())?;
    }
    // One that waits for somebody to write in it would keep us here.
    let file = File::from(openat(&at, name, look | OFlags::NONBLOCK, Mode::empty())?);
    match file.metadata()?.is_file() {
        true => Ok(file),
        false => Err(io::Error::other("is no ordinary file")),
    }
}

#[cfg(not(unix))]
pub(crate) fn open(folder: &Path, path: &str) -> io::Result<File> {
    let whole = folder.join(path).canonicalize()?;
    match whole.starts_with(folder.canonicalize()?) && whole.is_file() {
        true => File::open(whole),
        false => Err(io::Error::other("is no ordinary file")),
    }
}

/// Every ordinary file below a folder, by its path from there. No link is followed.
pub(crate) fn all_below(folder: &Path) -> Vec<String> {
    let (mut out, mut left) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(next) = left.pop() {
        let inside = std::fs::read_dir(folder.join(&next));
        for one in inside.into_iter().flatten().flatten() {
            let path = next.join(one.file_name());
            match one.file_type() {
                Ok(kind) if kind.is_dir() => left.push(path),
                Ok(kind) if kind.is_file() => {
                    let name = path.to_str().map(str::to_owned);
                    out.extend(name.map(|name| name.replace(std::path::MAIN_SEPARATOR, "/")));
                }
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// Every ordinary file at a path or below it, sorted. Links are left out.
pub(crate) fn below(folder: &Path, path: &str) -> Vec<String> {
    let (mut out, mut left) = (Vec::new(), vec![PathBuf::from(path)]);
    while let Some(next) = left.pop() {
        let whole = folder.join(&next);
        let Ok(about) = whole.symlink_metadata() else {
            continue;
        };
        if about.is_dir() {
            let inside = std::fs::read_dir(&whole).into_iter().flatten().flatten();
            left.extend(inside.map(|one| next.join(one.file_name())));
        } else if let Some(name) = next.to_str().filter(|_| about.is_file()) {
            let name = name.replace(std::path::MAIN_SEPARATOR, "/");
            if is_below(&name) && out.len() < MOST {
                out.push(name);
            }
        }
    }
    out.sort();
    out
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::Read;
    use std::os::unix::fs::symlink;

    #[test]
    fn no_link_leads_out() {
        let above = tempfile::tempdir().unwrap();
        let (work, secret) = (above.path().join("work"), above.path().join("secret"));
        std::fs::create_dir_all(work.join("dist/in")).unwrap();
        std::fs::create_dir(&secret).unwrap();
        std::fs::write(secret.join("key"), "secret").unwrap();
        std::fs::write(work.join("dist/in/app"), "fine").unwrap();
        symlink(secret.join("key"), work.join("dist/key")).unwrap();
        symlink(&secret, work.join("dist/all")).unwrap();
        symlink(work.join("dist"), work.join("again")).unwrap();

        assert_eq!(below(&work, "dist"), ["dist/in/app"]);
        assert_eq!(below(&work, "again"), [""; 0]);
        let mut text = String::new();
        let file = open(&work, "dist/in/app")
            .unwrap()
            .read_to_string(&mut text);
        assert_eq!((file.unwrap(), &*text), (4, "fine"));
        for no in [
            "dist/key",
            "dist/all/key",
            "again/in/app",
            "dist",
            "nothing",
        ] {
            assert!(open(&work, no).is_err(), "{no}");
        }
    }
}
