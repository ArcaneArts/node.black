//! The disk with the index goes away and comes back, for real: a small disk that is
//! one file. Only a Mac can make one without asking for a password.

use crate::db::{Db, Fault};
use std::path::Path;
use std::process::Command;

fn run(program: &str, args: &[&str]) -> String {
    let done = Command::new(program).args(args).output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{program} {args:?}: {said}");
    String::from_utf8(done.stdout).unwrap()
}

/// Lets go of the disk, whatever happened.
struct Disk(String);

impl Drop for Disk {
    fn drop(&mut self) {
        let mut detach = Command::new("hdiutil");
        let _ = detach.args(["detach", "-force", &self.0]).output();
    }
}

/// SQLite takes the file for the one it knows, as it has the same numbers. Another
/// computer may have changed it by then.
#[test]
fn nothing_is_read_from_a_disk_that_was_gone() {
    // Not where tests usually are: that may be a disk in memory, and the system does
    // not mount a disk that is a file on such a one.
    let home = tempfile::tempdir_in("/private/tmp").unwrap();
    let path = |name: &str| home.path().join(name).to_str().unwrap().to_owned();
    let (image, at) = (path("disk.dmg"), path("disk"));
    std::fs::create_dir(&at).unwrap();
    run(
        "hdiutil",
        &[
            "create", "-size", "100m", "-fs", "APFS", "-volname", "small", &image,
        ],
    );
    run(
        "hdiutil",
        &["attach", "-nobrowse", "-mountpoint", &at, &image],
    );
    let line = run("df", &[&at]).lines().nth(1).unwrap().to_owned();
    let disk = Disk(line.split(' ').next().unwrap().to_owned());

    let db = Db::open(&Path::new(&at).join("search.db")).unwrap();
    let count = |db: &Db| {
        db.read(|c| Ok(c.query_row("SELECT count(*) FROM words", [], |r| r.get::<_, i64>(0))?))
    };
    db.write(|c| Ok(c.execute("INSERT INTO words VALUES ('boat')", [])?))
        .unwrap();
    assert_eq!(count(&db), Ok(1));

    run("diskutil", &["unmount", "force", &disk.0]);
    std::fs::create_dir_all(&at).unwrap();
    run(
        "diskutil",
        &["mount", "nobrowse", "-mountPoint", &at, &disk.0],
    );
    for _ in 0..5 {
        // And not that it is damaged, because then it would be made again.
        let said = count(&db);
        assert!(matches!(said, Err(Fault::Broken(_))), "{said:?}");
    }
    drop(db);
    assert_eq!(
        count(&Db::open(&Path::new(&at).join("search.db")).unwrap()),
        Ok(1)
    );
    drop(disk);
}
