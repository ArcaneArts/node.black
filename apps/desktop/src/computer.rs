//! What this computer says about itself.

use std::path::Path;

/// What people call this computer, such as "Sam's MacBook". It ends up in the name of a second
/// version of a file.
pub fn computer() -> Option<String> {
    #[cfg(target_os = "macos")]
    let name = {
        let mut ask = std::process::Command::new("/usr/sbin/scutil");
        let said = ask.args(["--get", "ComputerName"]).output().ok()?;
        String::from_utf8(said.stdout).ok()?
    };
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok()?;
    #[cfg(not(any(target_os = "macos", windows)))]
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").ok()?;
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// How many bytes are free where a folder is, or will be. Nothing if the system does not say.
pub fn free(folder: &Path) -> Option<u64> {
    let there = folder.ancestors().find(|one| one.exists())?;
    #[cfg(unix)]
    {
        let disk = rustix::fs::statvfs(there).ok()?;
        disk.f_bavail.checked_mul(disk.f_frsize)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let name: Vec<u16> = there.as_os_str().encode_wide().chain([0]).collect();
        let (mut free, none) = (0, std::ptr::null_mut());
        // SAFETY: the name ends with a zero and the number is ours. Both outlive the call, which
        // leaves out what it has no place for.
        let done = unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut free, none, none) };
        (done != 0).then_some(free)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_has_a_name_and_room() {
        assert!(computer().is_some());
        let folder = tempfile::tempdir().unwrap();
        // Also for a folder that is not there yet.
        let free = free(&folder.path().join("not/yet")).unwrap();
        assert!(free > 0 && free < 1 << 60, "{free}");
    }
}
