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

/// Makes a file for writing, truncating one that is there, and never through a link
/// at its name. The job runs as the same account for a plain command, and could
/// plant a link where this program writes, such as to the key of the computer.
#[cfg(unix)]
pub(crate) fn make(path: &Path) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, open};
    let how = OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(File::from(open(path, how, Mode::RUSR | Mode::WUSR)?))
}

#[cfg(not(unix))]
pub(crate) fn make(path: &Path) -> io::Result<File> {
    let _ = std::fs::remove_file(path);
    File::create(path)
}

/// Opens an ordinary file for reading, without going through a link at its name.
#[cfg(unix)]
pub(crate) fn read(path: &Path) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, open};
    // One that waits for somebody to write in it would keep us here.
    let how = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    ordinary(File::from(open(path, how, Mode::empty())?))
}

fn ordinary(file: File) -> io::Result<File> {
    match file.metadata()?.is_file() {
        true => Ok(file),
        false => Err(io::Error::other("is no ordinary file")),
    }
}

#[cfg(not(unix))]
pub(crate) fn read(path: &Path) -> io::Result<File> {
    ordinary(File::open(path)?)
}

/// All of such a file, if it is not longer than this.
pub(crate) fn read_all(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    use io::Read as _;
    let mut out = Vec::new();
    read(path)?.take(most + 1).read_to_end(&mut out)?;
    match out.len() as u64 > most {
        true => Err(io::Error::other("is too large")),
        false => Ok(out),
    }
}

/// Makes the folders of a path below a base, never stepping through a link. A job
/// can leave a link in what it gives back, and following it would let what is
/// copied out land somewhere else on the computer.
#[cfg(unix)]
pub(crate) fn make_dirs(base: &Path, rel: &Path) -> io::Result<()> {
    std::fs::create_dir_all(base)?;
    enter(base, rel, 0o700, None).map(drop)
}

/// Whose something is, by numbers. Without that it is ours.
pub(crate) type Owner = Option<(u32, u32)>;

/// Opens a folder below another. What is missing on the way is made, and belongs to
/// `owner`.
#[cfg(unix)]
fn enter(
    base: &Path,
    rel: &Path,
    mode: rustix::fs::RawMode,
    owner: Owner,
) -> io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::{AtFlags, CWD, Mode, OFlags, mkdirat, openat, statat};
    use std::path::Component;
    let how = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::DIRECTORY;
    let mut at = openat(CWD, base, how, Mode::empty())?;
    for step in rel.components() {
        let step = match step {
            Component::Normal(step) => step,
            Component::CurDir => continue,
            _ => return Err(io::Error::other("leads out of the folder")),
        };
        // One that is there already must be a real folder, and no link.
        let new = statat(&at, step, AtFlags::SYMLINK_NOFOLLOW).is_err();
        if new {
            mkdirat(&at, step, Mode::from_raw_mode(mode))?;
        }
        at = openat(&at, step, how, Mode::empty())?;
        if new {
            give(&at, owner)?;
        }
    }
    Ok(at)
}

/// Gives something that is open to somebody. By its name, it could be something else by
/// now.
#[cfg(unix)]
fn give(of: impl rustix::fd::AsFd, owner: Owner) -> io::Result<()> {
    use rustix::fs::{Gid, Uid, fchown};
    let Some((user, group)) = owner else {
        return Ok(());
    };
    let (user, group) = (Uid::from_raw(user), Gid::from_raw(group));
    Ok(fchown(of, Some(user), Some(group))?)
}

/// Makes a folder below another, where a job can put links. It belongs to `owner`, also
/// if it was there.
#[cfg(unix)]
pub(crate) fn folder_below(base: &Path, rel: &Path, owner: Owner) -> io::Result<()> {
    give(enter(base, rel, 0o755, owner)?, owner)
}

#[cfg(not(unix))]
pub(crate) fn folder_below(base: &Path, rel: &Path, _: Owner) -> io::Result<()> {
    make_dirs(base, rel)
}

/// Writes a new file below a folder where a job can put links, and never through one.
/// `mode` says who may read it.
#[cfg(unix)]
pub(crate) fn put_new(
    base: &Path,
    rel: &Path,
    bytes: &[u8],
    mode: rustix::fs::RawMode,
    owner: Owner,
) -> io::Result<()> {
    use io::Write as _;
    use rustix::fs::{Mode, OFlags, openat};
    let nothing = || io::Error::other("has no name");
    let (above, name) = (rel.parent().ok_or_else(nothing)?, rel.file_name());
    let at = enter(base, above, 0o755, owner)?;
    let how = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mode = Mode::from_raw_mode(mode);
    let mut file = File::from(openat(&at, name.ok_or_else(nothing)?, how, mode)?);
    file.write_all(bytes)?;
    give(&file, owner)
}

#[cfg(not(unix))]
pub(crate) fn put_new(base: &Path, rel: &Path, bytes: &[u8], _: u16, _: Owner) -> io::Result<()> {
    use io::Write as _;
    make_dirs(base, rel.parent().unwrap_or(Path::new("")))?;
    File::create_new(base.join(rel))?.write_all(bytes)
}

#[cfg(not(unix))]
pub(crate) fn make_dirs(base: &Path, rel: &Path) -> io::Result<()> {
    let whole = base.join(rel);
    std::fs::create_dir_all(&whole)?;
    match whole.canonicalize()?.starts_with(base.canonicalize()?) {
        true => Ok(()),
        false => Err(io::Error::other("leads out of the folder")),
    }
}

/// Opens an ordinary file below a folder, without going through any link.
#[cfg(unix)]
pub(crate) fn open(folder: &Path, path: &str) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let look = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let folders = look | OFlags::DIRECTORY;
    let mut at = open(folder, folders, Mode::empty())?;
    // The folder above is no link, and still leads out.
    if path.split('/').any(|step| step == "..") {
        return Err(io::Error::other("leads out of the folder"));
    }
    let (above, name) = path.rsplit_once('/').unwrap_or(("", path));
    for step in above.split('/').filter(|step| !step.is_empty()) {
        at = openat(&at, step, folders, Mode::empty())?;
    }
    // One that waits for somebody to write in it would keep us here.
    ordinary(File::from(openat(
        &at,
        name,
        look | OFlags::NONBLOCK,
        Mode::empty(),
    )?))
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
            "dist/../../secret/key",
            "../secret/key",
            "dist/all/key",
            "again/in/app",
            "dist",
            "nothing",
        ] {
            assert!(open(&work, no).is_err(), "{no}");
        }
    }
}
