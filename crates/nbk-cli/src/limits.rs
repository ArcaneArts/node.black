//! How many files the system lets us have open. Every connection counts as one.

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
        if setrlimit(Resource::Nofile, limit.clone()).is_ok() {
            return;
        }
        limit = getrlimit(Resource::Nofile);
    }
}

/// Windows has no such limit.
#[cfg(not(unix))]
pub fn raise_open_files() {}
