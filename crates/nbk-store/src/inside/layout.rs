use crate::db::{Layout, Step};

/// A node's own file. New versions add a step at the end. Never change a step
/// that has been released.
pub(super) const LAYOUT: Layout = Layout {
    steps: &[
        Step::Sql(
            "
-- One row: the revision of what is in here, and the number of the last note.
CREATE TABLE about (
  rev   INTEGER NOT NULL,
  noted INTEGER NOT NULL
) STRICT;
INSERT INTO about VALUES (0, 0);

-- Fields are JSON. Each indexed field gets an index when it is first needed.
CREATE TABLE records (
  kind   TEXT NOT NULL,
  id     TEXT NOT NULL,
  fields TEXT NOT NULL,
  PRIMARY KEY (kind, id)
) STRICT;

-- Who made each revision.
CREATE TABLE saves (
  rev     INTEGER PRIMARY KEY,
  at      INTEGER NOT NULL,
  user    TEXT,
  through TEXT
) STRICT;

-- What each revision did to each record. `before` has only the values that were
-- replaced, and null for a field that had none. Following this back from a
-- record gives every earlier state.
CREATE TABLE changes (
  kind   TEXT NOT NULL,
  id     TEXT NOT NULL,
  rev    INTEGER NOT NULL,
  did    TEXT NOT NULL, -- added, changed or removed
  before TEXT NOT NULL,
  PRIMARY KEY (kind, id, rev)
) STRICT;

-- Every blob this node mentions, or did once.
CREATE TABLE blobs (
  blob  BLOB PRIMARY KEY,
  label TEXT NOT NULL,
  bytes INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- Which records mention which blobs now.
CREATE TABLE uses (
  kind TEXT NOT NULL,
  id   TEXT NOT NULL,
  blob BLOB NOT NULL,
  PRIMARY KEY (kind, id, blob)
) STRICT, WITHOUT ROWID;
CREATE INDEX uses_by_blob ON uses (blob);

-- Bytes in use. `old` is what only history still has.
CREATE TABLE usage (
  label TEXT PRIMARY KEY,
  now   INTEGER NOT NULL,
  old   INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- What runners left for their next run.
CREATE TABLE memos (
  runner TEXT PRIMARY KEY,
  memo   TEXT NOT NULL
) STRICT;

-- Requests that were saved, with the answer they got.
CREATE TABLE requests (
  id    TEXT PRIMARY KEY,
  rev   INTEGER NOT NULL,
  reply TEXT NOT NULL
) STRICT, WITHOUT ROWID;

-- Notes the central database may not have heard yet.
CREATE TABLE outbox (
  number INTEGER PRIMARY KEY,
  note   TEXT NOT NULL
) STRICT;
",
        ),
        Step::Sql(
            "
-- The person behind it, when somebody acts as somebody else.
ALTER TABLE saves ADD COLUMN really TEXT;
",
        ),
        Step::Sql(
            "
-- For everything that one revision did.
CREATE INDEX changes_by_rev ON changes (rev);
",
        ),
        Step::Sql(
            "
-- For the records of one type that changed since a revision, in order.
CREATE INDEX changes_by_kind ON changes (kind, rev, id);
",
        ),
    ],
};
