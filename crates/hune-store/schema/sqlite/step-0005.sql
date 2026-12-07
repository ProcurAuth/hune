-- Step 5 of the SQLite state schema: the Discord channel that a person chooses in the page. One row for each
-- channel of the configuration. Hune writes the row; the file of the configuration can fix the channel instead.
-- A time is an integer: microseconds since 1970-01-01T00:00:00Z.
CREATE TABLE hune_alert_channel_targets (
    channel      TEXT    PRIMARY KEY CHECK (length(channel) BETWEEN 1 AND 40 AND substr(channel, 1, 1) GLOB '[a-z0-9]'
                                            AND channel NOT GLOB '*[^a-z0-9-]*'),
    target_id    TEXT    NOT NULL CHECK (length(target_id) BETWEEN 1 AND 20 AND target_id NOT GLOB '*[^0-9]*'),
    target_label TEXT    NOT NULL CHECK (length(target_label) BETWEEN 1 AND 256),
    changed_by   TEXT    NOT NULL CHECK (length(changed_by) BETWEEN 1 AND 256),
    changed_at   INTEGER NOT NULL
) STRICT;
