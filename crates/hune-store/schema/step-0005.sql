-- Step 5 of the Hune schema: the Discord channel that a person chooses in the page. One row for each
-- channel of the configuration. Hune writes the row; the file of the configuration can fix the channel instead.
CREATE TABLE public.hune_alert_channel_targets (
    channel      text        PRIMARY KEY CHECK (channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    target_id    text        NOT NULL CHECK (target_id ~ '^[0-9]{1,20}$'),
    target_label text        NOT NULL CHECK (char_length(target_label) BETWEEN 1 AND 256),
    changed_by   text        NOT NULL CHECK (char_length(changed_by) BETWEEN 1 AND 256),
    changed_at   timestamptz NOT NULL
);
