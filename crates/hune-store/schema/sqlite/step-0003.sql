-- Step 3 of the SQLite state schema: the window of the readers. The column min_reader holds the
-- lowest schema number that a binary can have to use this schema.
ALTER TABLE hune_meta ADD COLUMN min_reader INTEGER CHECK (min_reader >= 1);
