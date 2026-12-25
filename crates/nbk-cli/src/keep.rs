//! The folder where everything is kept. Whoever can read it can read everything
//! there is, past every access rule. So it is closed to everybody else who has an
//! account on this computer.

use std::io;
use std::path::Path;

/// Makes the folder for whoever runs this, and nobody else. One that is there
/// already stays as it is, because somebody may have opened it on purpose.
pub fn make(folder: &Path) -> io::Result<()> {
    if folder.is_dir() {
        return Ok(());
    }
    if let Some(above) = folder.parent() {
        std::fs::create_dir_all(above)?;
    }
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut new = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
    match new.create(folder) {
        // Another one of us made it at the same moment.
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && folder.is_dir() => Ok(()),
        done => done,
    }
}

/// Whether somebody else on this computer can look into it.
#[cfg(unix)]
pub fn is_open(folder: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Ok(folder) = folder.canonicalize() else {
        return false;
    };
    let way = folder.ancestors().filter_map(|one| one.metadata().ok());
    let modes: Vec<u32> = way.map(|one| one.permissions().mode()).collect();
    // On a Mac everybody is in one group. Elsewhere people have one of their own.
    lets_in(&modes, cfg!(target_os = "macos"))
}

/// On Windows what is in the folder of a person is theirs.
#[cfg(not(unix))]
pub fn is_open(_: &Path) -> bool {
    false
}

/// Whether these rights, of a folder and of all it is in, let others through.
/// One closed folder on the way is enough to keep them out.
#[cfg(unix)]
fn lets_in(modes: &[u32], group: bool) -> bool {
    let all = |bit: u32| modes.iter().all(|mode| mode & bit != 0);
    all(0o001) || (group && all(0o010))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn one_closed_folder_on_the_way_is_enough() {
        assert!(lets_in(&[0o755, 0o755, 0o755], false));
        assert!(!lets_in(&[0o755, 0o700, 0o755], false));
        assert!(!lets_in(&[0o700, 0o755, 0o755], false));
        assert!(!lets_in(&[0o755, 0o750, 0o755], false));
        // Where the group is everybody.
        assert!(lets_in(&[0o755, 0o750, 0o755], true));
        assert!(!lets_in(&[0o750, 0o700, 0o755], true));
    }
}
