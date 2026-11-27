-- Step 3 of the Hune schema: the window of the readers. The column min_reader holds the
-- lowest schema number that a binary can have to use this schema.
ALTER TABLE public.hune_schema ADD COLUMN min_reader integer CHECK (min_reader >= 1);
