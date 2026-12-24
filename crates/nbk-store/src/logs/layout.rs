use crate::db::{Layout, Step};

/// One month of logs. New versions add a step at the end. Never change a step
/// that has been released.
pub(super) const LAYOUT: Layout = Layout {
    steps: &[
        Step::Sql(
            "
-- What changed, as people read it. The central database gives the numbers.
CREATE TABLE activity (
  number INTEGER NOT NULL,
  at     INTEGER NOT NULL,
  node   TEXT NOT NULL,
  user   TEXT,
  entry  TEXT NOT NULL
) STRICT;
CREATE INDEX activity_by_number ON activity (number);
CREATE INDEX activity_by_time ON activity (at, number);
CREATE INDEX activity_by_node ON activity (node, at, number);
CREATE INDEX activity_by_user ON activity (user, at, number);

-- Who opened what. Opening the same thing again within a few minutes makes the
-- line longer and does not add one.
CREATE TABLE opens (
  number  INTEGER PRIMARY KEY,
  node    TEXT NOT NULL,
  item    TEXT NOT NULL,
  user    TEXT,
  through TEXT,
  first   INTEGER NOT NULL,
  last    INTEGER NOT NULL,
  times   INTEGER NOT NULL
) STRICT;
CREATE INDEX opens_by_time ON opens (first, number);
CREATE INDEX opens_by_node ON opens (node, first, number);
CREATE INDEX opens_by_user ON opens (user, first, number);
",
        ),
        Step::Sql(
            "
-- The person behind it, when somebody acts as somebody else.
ALTER TABLE opens ADD COLUMN really TEXT;
",
        ),
        Step::Sql(
            "
ALTER TABLE activity ADD COLUMN through TEXT;
UPDATE activity SET through = json_extract(entry, '$.by.through');

-- Which lines belong to which folder, by where the node was at the time.
CREATE TABLE activity_below (
  folder TEXT NOT NULL,
  at     INTEGER NOT NULL,
  number INTEGER NOT NULL,
  line   INTEGER NOT NULL,  -- the row in activity
  PRIMARY KEY (folder, at, number, line)
) STRICT, WITHOUT ROWID;
CREATE TABLE opens_below (
  folder TEXT NOT NULL,
  first  INTEGER NOT NULL,
  number INTEGER NOT NULL,
  PRIMARY KEY (folder, first, number)
) STRICT, WITHOUT ROWID;
-- Where older lines were is not known any more, except for the node itself.
INSERT INTO activity_below SELECT node, at, number, rowid FROM activity;
INSERT INTO opens_below SELECT node, first, number FROM opens;
",
        ),
    ],
};
