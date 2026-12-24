use crate::db::Layout;

/// The central database, `org.db`. New versions add a step at the end. Never
/// change a step that has been released.
pub(super) const LAYOUT: Layout = Layout {
    steps: &["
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
"],
};
