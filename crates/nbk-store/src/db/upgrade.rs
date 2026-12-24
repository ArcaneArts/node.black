use super::{Layout, Step};
use crate::{Error, Result};
use rusqlite::Connection;
use std::path::Path;

/// The file's version, unless a newer program made it.
pub(super) fn check(path: &Path, conn: &Connection, layout: Layout) -> Result<u32> {
    let version = version(conn).map_err(|e| e.about(path))?;
    let known = layout.steps.len() as u32;
    if version > known {
        let file = path.display().to_string();
        return Err(Error::Newer {
            file,
            version,
            known,
        });
    }
    Ok(version)
}

/// Takes every step the file has not had yet. This happens inside one write,
/// so a file is never between two versions.
pub(super) fn run(conn: &Connection, layout: Layout) -> Result<()> {
    let done = version(conn)? as usize;
    for step in layout.steps.iter().skip(done) {
        step!("upgrade a file by one version");
        match step {
            Step::Sql(sql) => conn.execute_batch(sql)?,
            Step::Code(code) => code(conn)?,
        }
        passed!("a file is one version further");
    }
    conn.pragma_update(None, "user_version", layout.steps.len() as u32)?;
    Ok(())
}

fn version(conn: &Connection) -> Result<u32> {
    Ok(conn.pragma_query_value(None, "user_version", |row| row.get(0))?)
}
