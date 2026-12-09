-- Step 6 of the SQLite state schema: the destination of a message. The runner turns foreign keys off for
-- this step and checks them after it (PRAGMA foreign_key_check). A time is an integer: microseconds since 1970.
CREATE TABLE hune_alert_incident_channels_new (
    incident_id TEXT    NOT NULL REFERENCES hune_alert_incidents (id) ON DELETE RESTRICT,
    channel     TEXT    NOT NULL CHECK (length(channel) BETWEEN 1 AND 40 AND substr(channel, 1, 1) GLOB '[a-z0-9]'
                                        AND channel NOT GLOB '*[^a-z0-9-]*'),
    dest        TEXT    NOT NULL DEFAULT '' CHECK (dest = ''
                                                        OR (length(dest) BETWEEN 1 AND 20 AND dest NOT GLOB '*[^0-9]*')
                                                        OR (length(dest) BETWEEN 2 AND 21 AND dest GLOB '-[0-9]*'
                                                            AND substr(dest, 2) NOT GLOB '*[^0-9]*')),
    dest_label  TEXT    CHECK (dest_label IS NULL OR (dest <> '' AND length(dest_label) BETWEEN 1 AND 100)),
    step        INTEGER NOT NULL CHECK (step BETWEEN 1 AND 4),
    created_at  INTEGER NOT NULL,
    repeat_from INTEGER,
    next_seq    INTEGER NOT NULL CHECK (next_seq BETWEEN 1 AND 2147483647),
    PRIMARY KEY (incident_id, channel, dest)
) STRICT, WITHOUT ROWID;
INSERT INTO hune_alert_incident_channels_new (incident_id, channel, dest, dest_label, step, created_at, repeat_from, next_seq)
    SELECT incident_id, channel, '', NULL, step, created_at, repeat_from, next_seq FROM hune_alert_incident_channels;

CREATE TABLE hune_alert_outbox_new (
    id               TEXT    PRIMARY KEY CHECK (id GLOB '????????-????-????-????-????????????'
                                                AND id NOT GLOB '*[^0-9a-f-]*'),
    incident_id      TEXT    NOT NULL,
    channel          TEXT    NOT NULL CHECK (length(channel) BETWEEN 1 AND 40 AND substr(channel, 1, 1) GLOB '[a-z0-9]'
                                             AND channel NOT GLOB '*[^a-z0-9-]*'),
    dest             TEXT    NOT NULL DEFAULT '' CHECK (dest = ''
                                                        OR (length(dest) BETWEEN 1 AND 20 AND dest NOT GLOB '*[^0-9]*')
                                                        OR (length(dest) BETWEEN 2 AND 21 AND dest GLOB '-[0-9]*'
                                                            AND substr(dest, 2) NOT GLOB '*[^0-9]*')),
    seq              INTEGER NOT NULL CHECK (seq BETWEEN 0 AND 2147483646),
    kind             TEXT    NOT NULL CHECK (kind IN ('opened', 'raised', 'repeat', 'recovered')),
    step             INTEGER NOT NULL CHECK (step BETWEEN 1 AND 4),
    level            TEXT    NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    word             TEXT    CHECK (word IN ('FIRING', 'ERROR', 'RAISED', 'REPEAT', 'RECOVERED')),
    status           TEXT    NOT NULL CHECK (status IN ('pending', 'sent', 'failed', 'cancelled', 'suppressed')),
    created_at       INTEGER NOT NULL,
    due_at           INTEGER NOT NULL,
    attempts         INTEGER NOT NULL CHECK (attempts BETWEEN 0 AND 6),
    first_attempt_at INTEGER,
    last_attempt_at  INTEGER,
    last_status      INTEGER CHECK (last_status BETWEEN 100 AND 599),
    remote_code      TEXT    CHECK ((length(remote_code) BETWEEN 1 AND 64 AND substr(remote_code, 1, 1) GLOB '[a-z]'
                                     AND remote_code NOT GLOB '*[^a-z0-9_]*')
                                    OR (length(remote_code) BETWEEN 1 AND 6 AND substr(remote_code, 1, 1) GLOB '[1-9]'
                                        AND remote_code NOT GLOB '*[^0-9]*')
                                    OR remote_code GLOB '[245].[0-9].[0-9]' OR remote_code GLOB '[245].[0-9].[0-9][0-9]'
                                    OR remote_code GLOB '[245].[0-9].[0-9][0-9][0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9].[0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9].[0-9][0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9].[0-9][0-9][0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9][0-9].[0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9][0-9].[0-9][0-9]'
                                    OR remote_code GLOB '[245].[0-9][0-9][0-9].[0-9][0-9][0-9]'),
    final_failure    INTEGER NOT NULL CHECK (final_failure IN (0, 1)),
    targets          INTEGER CHECK (targets BETWEEN 0 AND 1000000),
    detail           TEXT    CHECK (length(detail) BETWEEN 1 AND 64 AND substr(detail, 1, 1) GLOB '[a-z]'
                                    AND detail NOT GLOB '*[^a-z0-9_]*'),
    body             TEXT    CHECK (length(CAST(body AS BLOB)) <= 1048576),
    finished_at      INTEGER,
    UNIQUE (incident_id, channel, dest, seq),
    FOREIGN KEY (incident_id, channel, dest)
        REFERENCES hune_alert_incident_channels_new (incident_id, channel, dest) ON DELETE RESTRICT,
    CHECK ((kind = 'opened') = (seq = 0)),
    CHECK ((status = 'pending') = (finished_at IS NULL)),
    CHECK ((attempts = 0) = (first_attempt_at IS NULL)),
    CHECK ((attempts = 0) = (last_attempt_at IS NULL)),
    CHECK (first_attempt_at IS NULL OR first_attempt_at <= last_attempt_at),
    CHECK ((attempts = 0) = (body IS NULL)),
    CHECK ((body IS NULL) = (word IS NULL)),
    CHECK (word IS NULL OR (kind = 'opened' AND word IN ('FIRING', 'ERROR'))
           OR (kind = 'raised' AND word = 'RAISED') OR (kind = 'recovered' AND word = 'RECOVERED')
           OR (kind = 'repeat' AND word IN ('REPEAT', 'FIRING', 'ERROR'))),
    CHECK (status <> 'sent' OR attempts >= 1),
    CHECK (status NOT IN ('failed', 'cancelled', 'suppressed') OR detail IS NOT NULL),
    CHECK (final_failure = 0 OR status = 'failed'),
    CHECK (remote_code IS NULL OR attempts >= 1),
    CHECK (targets IS NULL OR status = 'sent')
) STRICT;
INSERT INTO hune_alert_outbox_new (id, incident_id, channel, dest, seq, kind, step, level, word, status, created_at, due_at, attempts, first_attempt_at, last_attempt_at, last_status, remote_code, final_failure, targets, detail, body, finished_at)
    SELECT id, incident_id, channel, '', seq, kind, step, level, word, status, created_at, due_at, attempts, first_attempt_at, last_attempt_at, last_status, remote_code, final_failure, targets, detail, body, finished_at FROM hune_alert_outbox;

DROP TABLE hune_alert_outbox;
DROP TABLE hune_alert_incident_channels;
DROP TABLE hune_alert_channel_targets;
ALTER TABLE hune_alert_incident_channels_new RENAME TO hune_alert_incident_channels;
ALTER TABLE hune_alert_outbox_new RENAME TO hune_alert_outbox;
CREATE INDEX hune_alert_outbox_due ON hune_alert_outbox (status, due_at);
CREATE INDEX hune_alert_outbox_channel ON hune_alert_outbox (channel, finished_at);
