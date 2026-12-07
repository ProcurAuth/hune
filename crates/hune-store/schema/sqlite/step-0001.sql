-- Step 1 of the SQLite state schema: the version row of the file. The runner writes the row.
-- The number of each step is the number of the PostgreSQL step with the same content (26.1b).
CREATE TABLE hune_meta (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    version    INTEGER NOT NULL CHECK (version >= 1),
    updated_at INTEGER NOT NULL
) STRICT;
