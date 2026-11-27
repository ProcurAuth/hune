-- Step 2 of the Hune schema: a dashboard can have no folder.
ALTER TABLE public.hune_dashboards ALTER COLUMN folder_id DROP NOT NULL;
ALTER TABLE public.hune_versions ALTER COLUMN folder_id DROP NOT NULL;
