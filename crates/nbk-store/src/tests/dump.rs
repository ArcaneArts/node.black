//! Looks at a store's files from outside, with nothing but SQLite: everything
//! that is in them, and whether it adds up.

use super::kinds::thing_def;
use crate::types::Usage;
use nbk_driver::{Fields, Value};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn open(path: &Path) -> Connection {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE;
    let conn = Connection::open_with_flags(path, flags).unwrap();
    conn.busy_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    conn
}

fn all<T>(
    conn: &Connection,
    sql: &str,
    read: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Vec<T> {
    let mut find = conn.prepare(sql).unwrap();
    let found = find.query_map([], read).unwrap();
    found.map(Result::unwrap).collect()
}

fn one<T: rusqlite::types::FromSql>(conn: &Connection, sql: &str) -> T {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Databases in a folder, by name.
fn databases(folder: &Path) -> BTreeMap<String, PathBuf> {
    let files = std::fs::read_dir(folder).unwrap();
    files
        .filter_map(|file| {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            let node = name.strip_suffix(".db")?.to_owned();
            Some((node, path))
        })
        .collect()
}

/// The months of the logs. One that was only being made when the program died has
/// nothing in it yet, and is finished when it is next used.
fn months(folder: &Path) -> BTreeMap<String, PathBuf> {
    let mut months = databases(&folder.join("logs"));
    months.retain(|_, path| one::<i64>(&open(path), "PRAGMA user_version") > 0);
    months
}

/// Every row of every table, as text. Without marks, and without notes that
/// were heard, because both are cleared later at a moment that does not matter.
pub fn everything(folder: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let central = open(&folder.join("org.db"));
    rows("org", &central, &["marks", "outbox", "secrets"], &mut out);
    // Sealed differently every time, so only which ones there are.
    let sql = "SELECT node || ' ' || name FROM secrets ORDER BY 1";
    let secrets = all(&central, sql, |r| r.get::<_, String>(0));
    out.extend(secrets.iter().map(|secret| format!("secret {secret}")));
    let mut folders = vec![folder.join("folders")];
    while let Some(inside) = folders.pop() {
        for entry in std::fs::read_dir(inside).unwrap() {
            let path = entry.unwrap().path();
            out.push(format!(
                "folder {}",
                path.strip_prefix(folder).unwrap().display()
            ));
            if path.is_dir() {
                folders.push(path);
            }
        }
    }
    out.sort();
    // A line is the same line on its way to the logs and in them.
    let sql = "SELECT number, entry FROM outbox";
    let mut lines = all(&central, sql, |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    });
    for (_, path) in months(folder) {
        let sql = "SELECT number, entry FROM activity";
        lines.extend(all(&open(&path), sql, |r| Ok((r.get(0)?, r.get(1)?))));
    }
    lines.sort();
    // For a moment it is in both, until it is removed from the first.
    lines.dedup();
    out.extend(
        lines
            .iter()
            .map(|(number, line)| format!("line {number}: {line}")),
    );
    // Files that no node knows are looked for in the recount.
    let known = all(&central, "SELECT id FROM nodes WHERE own_file = 1", |r| {
        r.get(0)
    });
    let known: BTreeSet<String> = known.into_iter().collect();
    let files = databases(&folder.join("nodes")).into_iter();
    for (node, path) in files.filter(|(node, _)| known.contains(node)) {
        let inside = open(&path);
        rows(&node, &inside, &["outbox"], &mut out);
        let told = format!("SELECT coalesce(max(told), 0) FROM nodes WHERE id = '{node}'");
        let waiting = format!(
            "SELECT count(*) FROM outbox WHERE number > {}",
            one::<i64>(&central, &told)
        );
        out.push(format!(
            "{node} notes waiting: {}",
            one::<i64>(&inside, &waiting)
        ));
    }
    out
}

fn rows(file: &str, conn: &Connection, skip: &[&str], out: &mut Vec<String>) {
    let sql = "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name";
    for table in all(conn, sql, |r| r.get::<_, String>(0)) {
        if skip.contains(&table.as_str()) {
            continue;
        }
        let sql = format!("SELECT name FROM pragma_table_info('{table}')");
        let mut columns = all(conn, &sql, |r| r.get::<_, String>(0));
        // Older versions did not write the first down, and the second only says
        // that somebody asked. The others are about the files on this disk, and
        // the key is another one in every store.
        let skip = [
            ("changes", "request"),
            ("wakes", "handed"),
            ("about", "sealed"),
            ("about", "key_mark"),
        ];
        columns.retain(|column| !skip.contains(&(&table, column)));
        let quoted: Vec<_> = columns.iter().map(|c| format!("quote({c})")).collect();
        let sql = format!("SELECT {} FROM {table}", quoted.join(" || ', ' || "));
        let mut found = all(conn, &sql, |r| r.get::<_, String>(0));
        found.sort();
        out.extend(
            found
                .into_iter()
                .map(|row| format!("{file} {table}: {row}")),
        );
    }
}

type Totals = BTreeMap<String, Usage>;

fn usage(conn: &Connection, sql: &str) -> Totals {
    let read = |r: &rusqlite::Row<'_>| {
        let (now, old): (i64, i64) = (r.get(1)?, r.get(2)?);
        let (now, old) = (now.try_into().unwrap(), old.try_into().unwrap());
        Ok((r.get(0)?, Usage { now, old }))
    };
    all(conn, sql, read).into_iter().collect()
}

/// Counts everything again from the records and versions themselves, and checks
/// that the files agree with each other. Returns what is wrong, in words.
pub fn recount(folder: &Path) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut expect = |ok: bool, what: String| {
        if !ok {
            wrong.push(what);
        }
    };
    let central = open(&folder.join("org.db"));
    let whole: String = one(&central, "PRAGMA integrity_check");
    expect(whole == "ok", format!("org.db is damaged: {whole}"));
    let mut mentioned: BTreeMap<String, u64> = BTreeMap::new();

    // Every node's list of changes goes up one by one, with nothing twice.
    let sql = "SELECT node, what, rev_before, rev_after FROM changes ORDER BY number";
    let mut last: BTreeMap<(String, bool), i64> = BTreeMap::new();
    let listed = all(&central, sql, |r| {
        let (node, what) = (r.get::<_, String>(0)?, r.get::<_, String>(1)?);
        Ok((node, what, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
    });
    for (node, what, before, after) in listed {
        let key = (node.clone(), what == "inside");
        let known = last.entry(key.clone()).or_default();
        let next = before == *known && after == before + 1;
        expect(
            next,
            format!("{key:?} went {before} to {after} after {known}"),
        );
        *known = after;
        if what == "deleted" {
            last.retain(|(gone, _), _| *gone != node);
        }
    }

    let mut names = BTreeSet::new();
    let sql = "SELECT parent, name, name_key, trashed IS NOT NULL FROM nodes";
    for (parent, name, key, trashed) in all(&central, sql, |r| {
        let (parent, name): (Option<String>, String) = (r.get(0)?, r.get(1)?);
        Ok((parent, name, r.get::<_, String>(2)?, r.get::<_, bool>(3)?))
    }) {
        expect(
            key == nbk_core::name_key(&name),
            format!("{name} has the key {key}"),
        );
        let free = trashed || names.insert((parent, key));
        expect(free, format!("{name} is there twice"));
    }

    // What each node says it uses with everything below it, and what that is.
    let sql = "WITH RECURSIVE below (top, id) AS (
                 SELECT id, id FROM nodes
                 UNION ALL SELECT top, nodes.id FROM below JOIN nodes ON nodes.parent = below.id
               ), own (node, now, old) AS (
                 SELECT node, now, old FROM usage UNION ALL SELECT node, bytes, 0 FROM folders
               )
               SELECT nodes.id, total_now = coalesce(sum(own.now), 0)
                            AND total_old = coalesce(sum(own.old), 0)
               FROM nodes JOIN below ON top = nodes.id LEFT JOIN own ON own.node = below.id
               GROUP BY nodes.id";
    for (node, right) in all(&central, sql, |r| Ok((r.get::<_, String>(0)?, r.get(1)?))) {
        expect(right, format!("the total of {node} is wrong"));
    }
    // And how much of that is in the trash. A folder in the trash is one thing.
    let sql = "WITH RECURSIVE gone (id, bytes, node) AS (
                 SELECT parent, total_now, id FROM nodes WHERE trashed IS NOT NULL
                 UNION ALL SELECT parent, bytes, node FROM gone JOIN nodes USING (id)
                 WHERE trashed IS NULL AND parent IS NOT NULL
               )
               SELECT nodes.id, total_trash = coalesce(sum(gone.bytes), 0)
               FROM nodes LEFT JOIN gone ON gone.id = nodes.id GROUP BY nodes.id";
    for (node, right) in all(&central, sql, |r| Ok((r.get::<_, String>(0)?, r.get(1)?))) {
        expect(right, format!("what is in the trash of {node} is wrong"));
    }
    let sql = "SELECT DISTINCT lower(hex(blob)), bytes FROM notices WHERE blob IS NOT NULL";
    let in_notices = all(&central, sql, |r| {
        Ok((r.get(0)?, r.get::<_, i64>(1)? as u64))
    });
    mentioned.extend(in_notices);
    let sql = "SELECT source FROM points WHERE node NOT IN (SELECT id FROM nodes)";
    for source in all(&central, sql, |r| r.get::<_, String>(0)) {
        expect(false, format!("{source} points somewhere and is gone"));
    }

    let sql = "SELECT id, own_file, rev, inside FROM nodes";
    let nodes = all(&central, sql, |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, bool>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    });
    let files = databases(&folder.join("nodes"));
    let with_file: BTreeSet<_> = nodes.iter().filter(|n| n.1).map(|n| &n.0).collect();
    let on_disk: BTreeSet<_> = files.keys().collect();
    expect(
        with_file == on_disk,
        format!("nodes with a file are {with_file:?}, files are {on_disk:?}"),
    );
    for folder in std::fs::read_dir(folder.join("folders")).unwrap() {
        let name = folder.unwrap().file_name().into_string().unwrap();
        let known = nodes.iter().any(|(node, ..)| *node == name);
        expect(
            known,
            format!("there is a folder for {name}, which is gone"),
        );
    }
    for (node, own_file, rev, inside) in &nodes {
        let listed = |inside| last.get(&(node.clone(), inside)).copied().unwrap_or(0);
        expect(
            listed(false) == *rev,
            format!("{node} is at {rev}, listed otherwise"),
        );
        expect(
            listed(true) == *inside,
            format!("{node} inside is at {inside}, listed otherwise"),
        );
        let known = |inside: u8| {
            let sql = "SELECT label, now, old FROM usage";
            usage(
                &central,
                &format!("{sql} WHERE node = '{node}' AND inside = {inside}"),
            )
        };
        let sql = format!(
            "SELECT lower(hex(blob)), label, bytes, away FROM contents
             WHERE node = '{node}' ORDER BY rev DESC"
        );
        let versions = all(&central, &sql, |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)? as u64,
                r.get::<_, i64>(3)?,
            ))
        });
        if *own_file {
            let Some(path) = files.get(node) else {
                continue; // Said above.
            };
            let conn = open(path);
            let (counted, blobs) = recount_inside(node, &conn, *inside, &mut expect);
            expect(
                known(1) == counted,
                format!("{node} uses {counted:?}, not {:?}", known(1)),
            );
            let sql = format!("SELECT lower(hex(blob)) FROM attached WHERE node = '{node}'");
            let attached: BTreeSet<String> =
                all(&central, &sql, |r| r.get(0)).into_iter().collect();
            let theirs: BTreeSet<_> = blobs.keys().cloned().collect();
            expect(
                attached == theirs,
                format!("{node} attached {attached:?}, has {theirs:?}"),
            );
            mentioned.extend(blobs);
        }
        let mut counted = Totals::new();
        let mut seen = BTreeSet::new();
        for (i, (blob, label, bytes, away)) in versions.iter().enumerate() {
            // Somebody else has it, so it is not counted and not looked for.
            if *away != 0 {
                continue;
            }
            if seen.insert(blob) {
                let count = counted.entry(label.clone()).or_default();
                *(if i == 0 {
                    &mut count.now
                } else {
                    &mut count.old
                }) += bytes;
            }
            mentioned.insert(blob.clone(), *bytes);
        }
        expect(
            known(0) == counted,
            format!("{node} uses {counted:?}, not {:?}", known(0)),
        );
    }
    // Every line went to the logs once, and to the right month.
    let mut lines = BTreeSet::new();
    let waiting: i64 = one(&central, "SELECT count(*) FROM outbox");
    for (month, path) in months(folder) {
        let conn = open(&path);
        let whole: String = one(&conn, "PRAGMA integrity_check");
        expect(
            whole == "ok",
            format!("the log of {month} is damaged: {whole}"),
        );
        let sql = "SELECT number, strftime('%Y-%m', at / 1000, 'unixepoch') FROM activity";
        for (number, its) in all(&conn, sql, |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        }) {
            expect(
                lines.insert(number),
                format!("line {number} is there twice"),
            );
            expect(
                its == month,
                format!("line {number} of {its} is in {month}"),
            );
        }
    }
    let last = "SELECT coalesce(max(seq), 0) FROM sqlite_sequence WHERE name = 'outbox'";
    let last: i64 = one(&central, last);
    let logged = lines.len() as i64 + waiting;
    expect(
        logged == last,
        format!("{last} lines were said, {logged} are there"),
    );

    for (blob, bytes) in mentioned {
        match super::sealed::left_in(folder, &blob) {
            Err(e) => expect(
                false,
                format!("blob {blob} is mentioned and not there: {e}"),
            ),
            Ok(found) => {
                let mut hasher = Sha256::new();
                hasher.update(&found);
                let hash = crate::Hash::from(hasher).to_string();
                let fine = hash == blob && found.len() as u64 == bytes;
                expect(fine, format!("blob {blob} has other bytes"));
            }
        }
    }
    wrong
}

/// The same for the inside of one node. Returns what it uses, and its blobs.
fn recount_inside(
    node: &str,
    conn: &Connection,
    heard: i64,
    expect: &mut impl FnMut(bool, String),
) -> (Totals, BTreeMap<String, u64>) {
    let whole: String = one(conn, "PRAGMA integrity_check");
    expect(whole == "ok", format!("{node} is damaged: {whole}"));
    let rev: i64 = one(conn, "SELECT rev FROM about");
    expect(
        rev == heard,
        format!("{node} is at {rev}, and org.db heard {heard}"),
    );
    let saves: i64 = one(conn, "SELECT count(*) FROM saves");
    expect(
        saves == rev,
        format!("{node} is at {rev} after {saves} saves"),
    );

    let sql = "SELECT lower(hex(blob)), label, bytes FROM blobs";
    let blobs: BTreeMap<String, (String, u64)> = all(conn, sql, |r| {
        Ok((r.get(0)?, (r.get(1)?, r.get::<_, i64>(2)? as u64)))
    })
    .into_iter()
    .collect();
    let mut counted = Totals::new();
    let mut now = BTreeSet::new();
    let mut uses = BTreeSet::new();
    let sql = "SELECT id, fields FROM records WHERE kind = 'thing'";
    for (id, text) in all(conn, sql, |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    }) {
        counted.entry("records".into()).or_default().now += text.len() as u64;
        let fields: Fields = serde_json::from_str(&text).unwrap();
        for blob in thing_def().blobs(&fields) {
            uses.insert((id.clone(), blob.to_owned()));
            now.insert(blob.to_owned());
            match blobs.get(blob) {
                Some((label, bytes)) => counted.entry(label.clone()).or_default().now += bytes,
                None => expect(false, format!("{node} does not know its blob {blob}")),
            }
        }
    }
    let sql = "SELECT did, before FROM changes";
    for (did, text) in all(conn, sql, |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    }) {
        if did != "added" {
            counted.entry("records".into()).or_default().old += text.len() as u64;
        }
        let before: Value = serde_json::from_str(&text).unwrap();
        for blob in thing_def().blobs(before.as_object().unwrap()) {
            expect(
                blobs.contains_key(blob),
                format!("{node} forgot its old blob {blob}"),
            );
        }
    }
    for (blob, (label, bytes)) in &blobs {
        if !now.contains(blob) {
            counted.entry(label.clone()).or_default().old += bytes;
        }
    }
    counted.retain(|_, usage| *usage != Usage::default());
    let own = usage(conn, "SELECT label, now, old FROM usage");
    expect(
        own == counted,
        format!("{node} says it uses {own:?}, and it is {counted:?}"),
    );
    let known: BTreeSet<(String, String)> =
        all(conn, "SELECT id, lower(hex(blob)) FROM uses", |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .into_iter()
        .collect();
    expect(
        known == uses,
        format!("{node} counts {known:?}, and it is {uses:?}"),
    );
    let blobs = blobs.into_iter().map(|(blob, (_, bytes))| (blob, bytes));
    (counted, blobs.collect())
}
