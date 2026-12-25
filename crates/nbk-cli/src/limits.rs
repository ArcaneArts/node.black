//! What the system lets us do: how many files we may have open, and whether we
//! are root.

/// Refuses to run as root, unless somebody says they know. A file from a
/// stranger is read in a process whose limits are set to nothing: no files, no
/// network, no other programs. But root may raise its own limits again, so as
/// root a reader that was taken over could undo all of that and reach the whole
/// computer. So the server will not start as root.
///
/// `NBK_ALLOW_ROOT=1` is the way out, for a container that has given up the
/// power to raise limits (no `CAP_SYS_RESOURCE`), where there is nothing to
/// gain by it.
#[cfg(unix)]
pub fn refuse_root() -> Result<(), String> {
    let root = rustix::process::geteuid().as_raw() == 0;
    let allowed = std::env::var_os("NBK_ALLOW_ROOT").is_some_and(|v| !v.is_empty());
    check_root(root, allowed)
}

/// Windows has no root, and the readers are not confined there anyway.
#[cfg(not(unix))]
pub fn refuse_root() -> Result<(), String> {
    Ok(())
}

#[cfg(unix)]
fn check_root(root: bool, allowed: bool) -> Result<(), String> {
    if root && !allowed {
        return Err(
            "it will not run as root. A file from a stranger is read in a \
            process that may open nothing, but as root that process could lift its \
            own limits and reach the whole computer. Run nbk as an ordinary user, \
            or set NBK_ALLOW_ROOT=1 if this is a container that cannot raise limits."
                .into(),
        );
    }
    Ok(())
}

/// Asks for as many as we can get. A Mac starts with 256 for some programs,
/// which a few people with the app open would use up.
///
/// It is not an error if this does not work. The server runs, and turns
/// connections away sooner.
#[cfg(unix)]
pub fn raise_open_files() {
    use rustix::process::{Resource, getrlimit, setrlimit};
    let mut limit = getrlimit(Resource::Nofile);
    let hard = limit.maximum.unwrap_or(u64::MAX);
    // macOS says "no limit" and then refuses more than it really allows.
    for most in [1 << 20, 200_000, 65_536, 10_240] {
        let most = hard.min(most);
        if limit.current.is_none_or(|now| now >= most) {
            return;
        }
        limit.current = Some(most);
        if setrlimit(Resource::Nofile, limit).is_ok() {
            return;
        }
        limit = getrlimit(Resource::Nofile);
    }
}

/// Windows has no such limit.
#[cfg(not(unix))]
pub fn raise_open_files() {}

/// How many can be connected at once: half as many as there can be open files.
/// The other half is for the store and for what people upload and download, or
/// whoever opens many connections would keep everybody else from saving.
#[cfg(unix)]
pub fn connections() -> Option<usize> {
    let most = rustix::process::getrlimit(rustix::process::Resource::Nofile).current?;
    usize::try_from(most / 2).ok()
}

/// Windows has no such limit.
#[cfg(not(unix))]
pub fn connections() -> Option<usize> {
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::check_root;

    #[test]
    fn root_is_refused_unless_it_is_allowed() {
        assert!(check_root(true, false).is_err());
        assert!(check_root(true, true).is_ok());
        assert!(check_root(false, false).is_ok());
        assert!(check_root(false, true).is_ok());
    }
}
