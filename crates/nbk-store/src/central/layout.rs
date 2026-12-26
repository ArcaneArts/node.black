use super::point::{Found, point};
use crate::Result;
use crate::db::{Layout, Step};
use nbk_core::name_key;
use rusqlite::Connection;

/// The central database, `org.db`. New versions add a step at the end. Never
/// change a step that has been released.
pub(super) const LAYOUT: Layout = Layout {
    steps: &[
        Step::Sql(
            "
CREATE TABLE nodes (
  id         TEXT PRIMARY KEY,
  parent     TEXT REFERENCES nodes (id),
  name       TEXT NOT NULL,
  kind       TEXT NOT NULL,
  own_file   INTEGER NOT NULL, -- 1 if what is inside has a file of its own
  rev        INTEGER NOT NULL, -- of its place, settings, access and contents
  contents   INTEGER,          -- the revision that set its contents
  inside     INTEGER NOT NULL, -- the revision of what is inside, as last heard
  told       INTEGER NOT NULL, -- the number of the last note from its file
  made_at    INTEGER NOT NULL,
  changed_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX nodes_by_name ON nodes (parent, name);
CREATE INDEX nodes_by_kind ON nodes (kind) WHERE own_file = 1;

-- Every version of every node's contents.
CREATE TABLE contents (
  node  TEXT NOT NULL,
  rev   INTEGER NOT NULL,
  blob  BLOB NOT NULL,
  label TEXT NOT NULL,
  bytes INTEGER NOT NULL,
  PRIMARY KEY (node, rev)
) STRICT, WITHOUT ROWID;
CREATE INDEX contents_by_blob ON contents (blob);

-- Blobs that a node's own file mentions, now or in its history.
CREATE TABLE attached (
  node TEXT NOT NULL,
  blob BLOB NOT NULL,
  PRIMARY KEY (node, blob)
) STRICT, WITHOUT ROWID;
CREATE INDEX attached_by_blob ON attached (blob);

-- Bytes in use. `old` is what only older versions still have.
CREATE TABLE usage (
  node  TEXT NOT NULL,
  label TEXT NOT NULL,
  now   INTEGER NOT NULL,
  old   INTEGER NOT NULL,
  PRIMARY KEY (node, label)
) STRICT, WITHOUT ROWID;

CREATE TABLE settings (
  node  TEXT PRIMARY KEY,
  value TEXT NOT NULL
) STRICT;

CREATE TABLE access (
  node      TEXT NOT NULL,
  user      TEXT NOT NULL,
  level     TEXT NOT NULL,
  only_here INTEGER NOT NULL,
  until     INTEGER,
  PRIMARY KEY (node, user)
) STRICT, WITHOUT ROWID;
CREATE INDEX access_by_user ON access (user);

CREATE TABLE users (
  node     TEXT PRIMARY KEY,
  avatar   INTEGER NOT NULL,
  disabled INTEGER
) STRICT, WITHOUT ROWID;

-- What runners left for their next run, for nodes without a file.
CREATE TABLE memos (
  node   TEXT NOT NULL,
  runner TEXT NOT NULL,
  memo   TEXT NOT NULL,
  PRIMARY KEY (node, runner)
) STRICT;

-- Everything that changed, in order. Syncing reads this.
CREATE TABLE changes (
  number     INTEGER PRIMARY KEY AUTOINCREMENT,
  node       TEXT NOT NULL,
  at         INTEGER NOT NULL,
  user       TEXT,
  through    TEXT,
  what       TEXT NOT NULL,
  rev_before INTEGER NOT NULL,
  rev_after  INTEGER NOT NULL,
  was        TEXT NOT NULL     -- what it replaced
) STRICT;
CREATE INDEX changes_by_node ON changes (node, number);

-- Requests that were saved, with the answer they got.
CREATE TABLE requests (
  id    TEXT PRIMARY KEY,
  node  TEXT NOT NULL,
  rev   INTEGER NOT NULL,
  reply TEXT NOT NULL
) STRICT, WITHOUT ROWID;

-- Node files that may hold notes nobody has heard yet, or that are only half
-- made or half removed. Looked at when the store opens.
CREATE TABLE marks (
  node TEXT PRIMARY KEY
) STRICT, WITHOUT ROWID;

-- Lines on their way to the logs.
CREATE TABLE outbox (
  number INTEGER PRIMARY KEY AUTOINCREMENT,
  at     INTEGER NOT NULL,
  entry  TEXT NOT NULL
) STRICT;
",
        ),
        Step::Sql(
            "
-- A node can have contents and, since this version, also a file for what is
-- inside. Those are counted by two different writers.
ALTER TABLE usage RENAME TO usage_before;
CREATE TABLE usage (
  node   TEXT NOT NULL,
  inside INTEGER NOT NULL, -- 1 if this was counted by the node's own file
  label  TEXT NOT NULL,
  now    INTEGER NOT NULL,
  old    INTEGER NOT NULL,
  PRIMARY KEY (node, inside, label)
) STRICT, WITHOUT ROWID;
INSERT INTO usage
  SELECT node, own_file, label, now, old
  FROM usage_before JOIN nodes ON nodes.id = usage_before.node;
DROP TABLE usage_before;

-- Nodes with a folder on disk, and its size when it was last measured.
CREATE TABLE folders (
  node  TEXT PRIMARY KEY,
  bytes INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- Passwords and keys for other services. Encrypted, with a key that is not in
-- this file.
CREATE TABLE secrets (
  node   TEXT NOT NULL,
  name   TEXT NOT NULL,
  sealed BLOB NOT NULL,
  PRIMARY KEY (node, name)
) STRICT, WITHOUT ROWID;

-- What people are told, until some time after they have seen it.
CREATE TABLE notices (
  number  INTEGER PRIMARY KEY AUTOINCREMENT,
  user    TEXT NOT NULL,    -- who is told
  node    TEXT NOT NULL,
  grouped TEXT,             -- the same again before it was seen counts up
  times   INTEGER NOT NULL,
  value   TEXT NOT NULL,
  because TEXT NOT NULL,    -- who did it, and when
  seen    INTEGER           -- when it was seen
) STRICT;
CREATE INDEX notices_by_user ON notices (user, number);
CREATE INDEX notices_by_node ON notices (node);
CREATE INDEX notices_not_seen ON notices (user, node, grouped) WHERE seen IS NULL;

-- When runners were asked to run again.
CREATE TABLE wakes (
  number INTEGER PRIMARY KEY AUTOINCREMENT,
  node   TEXT NOT NULL,
  runner TEXT NOT NULL,
  at     INTEGER NOT NULL
) STRICT;
CREATE INDEX wakes_by_runner ON wakes (node, runner, number);
CREATE INDEX wakes_by_time ON wakes (at);

-- The person behind it, when somebody acts as somebody else.
ALTER TABLE changes ADD COLUMN really TEXT;
",
        ),
        Step::Sql(
            "
-- What the tree shows for each node, and finds it by.
ALTER TABLE nodes ADD COLUMN name_key TEXT NOT NULL DEFAULT ''; -- see nbk_core::name_key
ALTER TABLE nodes ADD COLUMN trashed INTEGER;                   -- when, if it is in the trash
ALTER TABLE nodes ADD COLUMN limited INTEGER NOT NULL DEFAULT 0;
ALTER TABLE nodes ADD COLUMN link TEXT;                         -- where a link leads
ALTER TABLE nodes ADD COLUMN changed_user TEXT;
ALTER TABLE nodes ADD COLUMN changed_through TEXT;
ALTER TABLE nodes ADD COLUMN changed_really TEXT;
UPDATE nodes SET (changed_user, changed_through, changed_really) =
  (SELECT user, through, really FROM changes WHERE node = nodes.id ORDER BY number DESC LIMIT 1);
DROP INDEX nodes_by_name;
DROP INDEX nodes_by_kind;
-- Not unique, because something in the trash keeps its name and does not take it
-- up. Whoever gives a node its name checks that, in the same write.
CREATE INDEX nodes_by_name ON nodes (parent, name_key);
CREATE INDEX nodes_by_kind ON nodes (kind);
CREATE INDEX nodes_trashed ON nodes (trashed) WHERE trashed IS NOT NULL;
CREATE INDEX nodes_limited ON nodes (id) WHERE limited = 1;

-- A change that is only about one person's own records says whose.
ALTER TABLE changes ADD COLUMN only_for TEXT;
ALTER TABLE changes ADD COLUMN request TEXT;
CREATE INDEX changes_by_user ON changes (user, number);
CREATE INDEX changes_by_request ON changes (request) WHERE request IS NOT NULL;

-- Answers to a request that changed several nodes.
ALTER TABLE requests ADD COLUMN others TEXT;

-- What the core keeps that is in no node, such as invitations.
CREATE TABLE kept (
  kind  TEXT NOT NULL,
  key   TEXT NOT NULL,
  owner TEXT,           -- the node it goes with
  value TEXT NOT NULL,
  PRIMARY KEY (kind, key)
) STRICT;
CREATE INDEX kept_by_owner ON kept (owner, kind);
",
        ),
        Step::Code(give_names_their_keys),
        Step::Sql(
            "
-- What a node uses together with everything below it. Kept up with every change,
-- because a quota is checked at every save.
ALTER TABLE nodes ADD COLUMN total_now INTEGER NOT NULL DEFAULT 0;
ALTER TABLE nodes ADD COLUMN total_old INTEGER NOT NULL DEFAULT 0;

-- What points at what. Both ends are refs, see nbk_core::Ref.
CREATE TABLE points (
  node   TEXT NOT NULL,    -- the node in `source`
  source TEXT NOT NULL,
  found  TEXT NOT NULL,    -- field, text or link
  target TEXT NOT NULL,
  leads  TEXT NOT NULL,    -- the node in `target`
  PRIMARY KEY (node, source, found, target)
) STRICT, WITHOUT ROWID;
CREATE INDEX points_by_target ON points (leads, source, target);

-- A wake can be somebody's own, next to those of the node.
ALTER TABLE wakes ADD COLUMN user TEXT;
DROP INDEX wakes_by_runner;
CREATE INDEX wakes_by_runner ON wakes (node, runner, user, number);

-- A file that goes with a notice, which stays as long as the notice does.
ALTER TABLE notices ADD COLUMN blob BLOB;
ALTER TABLE notices ADD COLUMN bytes INTEGER;
CREATE INDEX notices_by_blob ON notices (blob) WHERE blob IS NOT NULL;
",
        ),
        Step::Code(count_all),
        Step::Sql(
            "
-- How a change can be taken back: automatic, driver or never.
ALTER TABLE changes ADD COLUMN undo TEXT NOT NULL DEFAULT 'automatic';
",
        ),
        Step::Sql(
            "
-- Why a node that is not in the tree is marked: 1 if it was deleted, and 0 if it
-- was only being made.
ALTER TABLE marks ADD COLUMN gone INTEGER NOT NULL DEFAULT 0;
UPDATE marks SET gone = 1
  WHERE node NOT IN (SELECT id FROM nodes)
    AND node IN (SELECT node FROM changes WHERE what = 'deleted');

-- 1 once a runner may have been started for it.
ALTER TABLE wakes ADD COLUMN handed INTEGER NOT NULL DEFAULT 0;

-- One row. `older` is 1 if this file was put back from a backup, and what is
-- around it is newer.
CREATE TABLE about (older INTEGER NOT NULL) STRICT;
INSERT INTO about VALUES (0);
",
        ),
        Step::Sql(
            "
-- A wake that is somebody's own remembers the app or AI they used, because that
-- may have been allowed less than they are.
ALTER TABLE wakes ADD COLUMN through TEXT;
DROP INDEX wakes_by_runner;
CREATE INDEX wakes_by_runner ON wakes (node, runner, user, through, number);

-- Where a node was before, without reading everything that happened in it.
CREATE INDEX changes_of_place ON changes (node, number) WHERE what = 'place';
",
        ),
        // The keys know more names that are one file on some computers.
        Step::Code(give_names_their_keys),
        Step::Sql(
            "
-- Everything in a folder by ID, a page at a time. Without it, each page reads and
-- sorts the whole folder, and one with 50,000 things takes a hundred pages. With
-- the kind, looking for folders among them reads nothing but this.
CREATE INDEX nodes_by_parent ON nodes (parent, id, kind);
",
        ),
        Step::Sql(
            "
-- How many of the bytes in total_now are in the trash, for whoever is not to know
-- of it. What is in the trash itself does not count that way for itself.
ALTER TABLE nodes ADD COLUMN total_trash INTEGER NOT NULL DEFAULT 0;
",
        ),
        Step::Code(super::total::count_trash),
        Step::Sql(
            "
-- The level that somebody needed for a change, if the action that made it says
-- so. Taking it back needs the same. NULL for what came before this was known.
ALTER TABLE changes ADD COLUMN needs TEXT;
",
        ),
        Step::Sql(
            "
-- Where the bytes of a version are: 0 for here. 1 if they are somewhere else, so
-- nobody needs them here. 2 if nobody has read them there, and `blob` is only a
-- mark for them and not their hash.
ALTER TABLE contents ADD COLUMN away INTEGER NOT NULL DEFAULT 0;
",
        ),
        Step::Sql(
            "
-- Whether files are sealed: 0 if none is, 1 if every new one is, 2 if all are.
-- Nothing until the first start decides, which a store with changes in it had
-- long ago. `key_mark` tells the key from others, and nothing else about it.
ALTER TABLE about ADD COLUMN sealed INTEGER;
ALTER TABLE about ADD COLUMN key_mark BLOB;
UPDATE about SET sealed = 0 WHERE EXISTS (SELECT 1 FROM changes);
",
        ),
        Step::Sql(
            "
-- How a node looks for everybody, as JSON. NULL if nobody said.
ALTER TABLE nodes ADD COLUMN look TEXT;

-- Every picture that a node was given to look like, now or before. They are counted
-- in `usage` with a 2 under `inside`.
CREATE TABLE pictured (
  node  TEXT NOT NULL,
  blob  BLOB NOT NULL,
  bytes INTEGER NOT NULL,
  PRIMARY KEY (node, blob)
) STRICT, WITHOUT ROWID;
CREATE INDEX pictured_by_blob ON pictured (blob);

-- Whoever looks for a name never means what is in the trash. Without that in here,
-- finding out whether a folder is empty costs nothing, however much of it was thrown
-- away.
DROP INDEX nodes_by_name;
CREATE INDEX nodes_by_name ON nodes (parent, name_key) WHERE trashed IS NULL;
",
        ),
    ],
};

fn give_names_their_keys(conn: &Connection) -> Result<()> {
    let mut find = conn.prepare("SELECT id, name FROM nodes")?;
    let mut give = conn.prepare("UPDATE nodes SET name_key = ?2 WHERE id = ?1")?;
    let found = find.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    // All of them first, because the table must not change while it is read.
    for (id, name) in found.collect::<rusqlite::Result<Vec<_>>>()? {
        give.execute([id, name_key(&name)])?;
    }
    Ok(())
}

fn count_all(conn: &Connection) -> Result<()> {
    super::total::count_all(conn)?;
    let mut find = conn.prepare("SELECT id, link FROM nodes WHERE link IS NOT NULL")?;
    let found = find.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?;
    for (id, link) in found.collect::<rusqlite::Result<Vec<_>>>()? {
        point(conn, &format!("node:{id}"), Found::Link, &[link])?;
    }
    Ok(())
}
