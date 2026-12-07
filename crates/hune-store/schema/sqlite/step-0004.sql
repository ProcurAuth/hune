-- Step 4 of the SQLite state schema: the ten state tables of the alerting module. The step has no table for the alert
-- documents (`hune_alerts`, `hune_alert_versions`): on a volume the documents are files (26.1b).
-- Hune makes every id of a state table (UUID version 7) and writes it as lower-case text with 36 characters.
-- A time is an integer: microseconds since 1970-01-01T00:00:00Z. A boolean is the integer 0 or 1.
-- SQLite has no regular expression, so the checks of a name use GLOB. A real number is never NaN (SQLite stores NaN
-- as null) and a CHECK refuses the infinities.
CREATE TABLE hune_alert_runs (
    uid             TEXT    PRIMARY KEY CHECK (length(uid) BETWEEN 1 AND 40 AND substr(uid, 1, 1) GLOB '[a-z0-9]'
                                               AND uid NOT GLOB '*[^a-z0-9-]*'),
    etag            TEXT    NOT NULL CHECK (length(etag) = 64 AND etag NOT GLOB '*[^0-9a-f]*'),
    last_run_at     INTEGER NOT NULL,
    duration_ms     INTEGER NOT NULL CHECK (duration_ms BETWEEN 0 AND 86400000),
    class           TEXT    NOT NULL CHECK (class IN ('decided', 'no_data', 'error', 'not_run')),
    code            TEXT    CHECK (length(code) BETWEEN 1 AND 64 AND substr(code, 1, 1) GLOB '[a-z]'
                                   AND code NOT GLOB '*[^a-z0-9_]*'),
    ref             TEXT    CHECK (length(ref) BETWEEN 1 AND 16 AND substr(ref, 1, 1) GLOB '[A-Za-z]'
                                   AND ref NOT GLOB '*[^A-Za-z0-9_]*'),
    reason          TEXT    CHECK (length(CAST(reason AS BLOB)) <= 256 AND length(reason) >= 1
                                   AND reason NOT GLOB '*[^ -~]*'),
    effect          TEXT    NOT NULL CHECK (effect IN ('decided', 'error', 'firing', 'ok', 'keep_state', 'not_run')),
    last_decided_at INTEGER,
    failing_since   INTEGER,
    items           INTEGER CHECK (items BETWEEN 0 AND 1000000),
    in_breach       INTEGER NOT NULL CHECK (in_breach BETWEEN 0 AND 1000000),
    firing          INTEGER NOT NULL CHECK (firing BETWEEN 0 AND 1000000),
    clearing        INTEGER NOT NULL CHECK (clearing BETWEEN 0 AND 1000000),
    worst_key       TEXT    CHECK (length(CAST(worst_key AS BLOB)) <= 512),
    worst_value     REAL    CHECK (abs(worst_value) <> 9e999),
    worst_level     TEXT    CHECK (worst_level IN ('info', 'warning', 'critical')),
    next_run_at     INTEGER NOT NULL,
    instance        TEXT    NOT NULL CHECK (instance GLOB '????????-????-????-????-????????????'
                                            AND instance NOT GLOB '*[^0-9a-f-]*'),
    CHECK ((class = 'decided') = (code IS NULL)),
    CHECK ((class = 'decided') = (reason IS NULL)),
    CHECK ((class = 'decided') = (effect = 'decided')),
    CHECK ((class = 'not_run') = (effect = 'not_run')),
    CHECK (class <> 'no_data' OR code = 'no_data'),
    CHECK (ref IS NULL OR code IS NOT NULL),
    CHECK (class <> 'decided' OR failing_since IS NULL),
    CHECK (class NOT IN ('no_data', 'error') OR failing_since IS NOT NULL),
    CHECK ((last_decided_at IS NULL) = (items IS NULL)),
    CHECK (worst_key IS NULL OR last_decided_at IS NOT NULL),
    CHECK ((worst_key IS NULL) = (worst_value IS NULL)),
    CHECK (worst_level IS NULL OR worst_key IS NOT NULL),
    CHECK (worst_key IS NULL OR worst_key = '' OR instr(worst_key, '=') > 0)
) STRICT;

CREATE TABLE hune_alert_run_log (
    uid         TEXT    NOT NULL CHECK (length(uid) BETWEEN 1 AND 40 AND substr(uid, 1, 1) GLOB '[a-z0-9]'
                                        AND uid NOT GLOB '*[^a-z0-9-]*'),
    run_at      INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL CHECK (duration_ms BETWEEN 0 AND 86400000),
    class       TEXT    NOT NULL CHECK (class IN ('decided', 'no_data', 'error', 'not_run')),
    code        TEXT    CHECK (length(code) BETWEEN 1 AND 64 AND substr(code, 1, 1) GLOB '[a-z]'
                               AND code NOT GLOB '*[^a-z0-9_]*'),
    ref         TEXT    CHECK (length(ref) BETWEEN 1 AND 16 AND substr(ref, 1, 1) GLOB '[A-Za-z]'
                               AND ref NOT GLOB '*[^A-Za-z0-9_]*'),
    effect      TEXT    NOT NULL CHECK (effect IN ('decided', 'error', 'firing', 'ok', 'keep_state', 'not_run')),
    PRIMARY KEY (uid, run_at),
    CHECK ((class = 'decided') = (code IS NULL)),
    CHECK ((class = 'decided') = (effect = 'decided')),
    CHECK ((class = 'not_run') = (effect = 'not_run')),
    CHECK (class <> 'no_data' OR code = 'no_data'),
    CHECK (ref IS NULL OR code IS NOT NULL)
) STRICT, WITHOUT ROWID;
CREATE INDEX hune_alert_run_log_run_at ON hune_alert_run_log (run_at);

CREATE TABLE hune_alert_series (
    uid          TEXT    NOT NULL CHECK (length(uid) BETWEEN 1 AND 40 AND substr(uid, 1, 1) GLOB '[a-z0-9]'
                                         AND uid NOT GLOB '*[^a-z0-9-]*'),
    kind         TEXT    NOT NULL CHECK (kind IN ('firing', 'error')),
    series_key   TEXT    NOT NULL CHECK (length(CAST(series_key AS BLOB)) <= 512),
    state        TEXT    NOT NULL CHECK (state IN ('breach', 'firing', 'clearing')),
    level        TEXT    NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    breach_since INTEGER NOT NULL,
    clear_since  INTEGER,
    last_value   REAL    CHECK (abs(last_value) <> 9e999),
    last_code    TEXT    CHECK (length(last_code) BETWEEN 1 AND 64 AND substr(last_code, 1, 1) GLOB '[a-z]'
                                AND last_code NOT GLOB '*[^a-z0-9_]*'),
    last_ref     TEXT    CHECK (length(last_ref) BETWEEN 1 AND 16 AND substr(last_ref, 1, 1) GLOB '[A-Za-z]'
                                AND last_ref NOT GLOB '*[^A-Za-z0-9_]*'),
    last_reason  TEXT    CHECK (length(CAST(last_reason AS BLOB)) <= 256 AND length(last_reason) >= 1
                                AND last_reason NOT GLOB '*[^ -~]*'),
    PRIMARY KEY (uid, kind, series_key),
    CHECK (series_key IN ('', 'run') OR instr(series_key, '=') > 0),
    CHECK ((kind = 'error') = (series_key = 'run')),
    CHECK ((state = 'clearing') = (clear_since IS NOT NULL)),
    CHECK (clear_since IS NULL OR clear_since >= breach_since),
    CHECK (kind = 'firing' OR last_value IS NULL),
    CHECK ((kind = 'error') = (last_code IS NOT NULL)),
    CHECK ((last_code IS NULL) = (last_reason IS NULL)),
    CHECK (last_ref IS NULL OR last_code IS NOT NULL)
) STRICT, WITHOUT ROWID;

CREATE TABLE hune_alert_values (
    uid         TEXT    NOT NULL CHECK (length(uid) BETWEEN 1 AND 40 AND substr(uid, 1, 1) GLOB '[a-z0-9]'
                                        AND uid NOT GLOB '*[^a-z0-9-]*'),
    run_at      INTEGER NOT NULL,
    series_key  TEXT    NOT NULL CHECK (length(CAST(series_key AS BLOB)) <= 512),
    input_value REAL    NOT NULL CHECK (abs(input_value) <> 9e999),
    level       TEXT    CHECK (level IN ('info', 'warning', 'critical')),
    PRIMARY KEY (uid, run_at, series_key),
    CHECK (series_key = '' OR instr(series_key, '=') > 0)
) STRICT, WITHOUT ROWID;
CREATE INDEX hune_alert_values_run_at ON hune_alert_values (run_at);

CREATE TABLE hune_alert_incidents (
    id        TEXT    PRIMARY KEY CHECK (id GLOB '????????-????-????-????-????????????' AND id NOT GLOB '*[^0-9a-f-]*'),
    uid       TEXT    NOT NULL CHECK (length(uid) BETWEEN 1 AND 40 AND substr(uid, 1, 1) GLOB '[a-z0-9]'
                                      AND uid NOT GLOB '*[^a-z0-9-]*'),
    kind      TEXT    NOT NULL CHECK (kind IN ('firing', 'error')),
    level     TEXT    NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    opened_at INTEGER NOT NULL,
    closed_at INTEGER,
    open_key  TEXT    UNIQUE,
    CHECK ((closed_at IS NULL) = (open_key IS NOT NULL)),
    CHECK (closed_at IS NULL OR closed_at >= opened_at),
    CHECK (open_key IS NULL OR open_key = uid || '|' || kind)
) STRICT;
CREATE INDEX hune_alert_incidents_uid ON hune_alert_incidents (uid, opened_at);
CREATE INDEX hune_alert_incidents_opened ON hune_alert_incidents (opened_at);
CREATE INDEX hune_alert_incidents_closed ON hune_alert_incidents (closed_at);

CREATE TABLE hune_alert_members (
    incident_id  TEXT    NOT NULL REFERENCES hune_alert_incidents (id) ON DELETE RESTRICT,
    series_key   TEXT    NOT NULL CHECK (length(CAST(series_key AS BLOB)) <= 512),
    level        TEXT    NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    last_value   REAL    CHECK (abs(last_value) <> 9e999),
    last_code    TEXT    CHECK (length(last_code) BETWEEN 1 AND 64 AND substr(last_code, 1, 1) GLOB '[a-z]'
                                AND last_code NOT GLOB '*[^a-z0-9_]*'),
    last_ref     TEXT    CHECK (length(last_ref) BETWEEN 1 AND 16 AND substr(last_ref, 1, 1) GLOB '[A-Za-z]'
                                AND last_ref NOT GLOB '*[^A-Za-z0-9_]*'),
    last_reason  TEXT    CHECK (length(CAST(last_reason AS BLOB)) <= 256 AND length(last_reason) >= 1
                                AND last_reason NOT GLOB '*[^ -~]*'),
    joined_at    INTEGER NOT NULL,
    left_at      INTEGER,
    leave_reason TEXT    CHECK (leave_reason IN ('recovered', 'disabled', 'deleted')),
    PRIMARY KEY (incident_id, series_key),
    CHECK (series_key IN ('', 'run') OR instr(series_key, '=') > 0),
    CHECK ((series_key = 'run') = (last_code IS NOT NULL)),
    CHECK (series_key <> 'run' OR last_value IS NULL),
    CHECK ((last_code IS NULL) = (last_reason IS NULL)),
    CHECK (last_ref IS NULL OR last_code IS NOT NULL),
    CHECK ((left_at IS NULL) = (leave_reason IS NULL)),
    CHECK (left_at IS NULL OR left_at >= joined_at)
) STRICT, WITHOUT ROWID;

CREATE TABLE hune_alert_incident_channels (
    incident_id TEXT    NOT NULL REFERENCES hune_alert_incidents (id) ON DELETE RESTRICT,
    channel     TEXT    NOT NULL CHECK (length(channel) BETWEEN 1 AND 40 AND substr(channel, 1, 1) GLOB '[a-z0-9]'
                                        AND channel NOT GLOB '*[^a-z0-9-]*'),
    step        INTEGER NOT NULL CHECK (step BETWEEN 1 AND 4),
    created_at  INTEGER NOT NULL,
    repeat_from INTEGER,
    next_seq    INTEGER NOT NULL CHECK (next_seq BETWEEN 1 AND 2147483647),
    PRIMARY KEY (incident_id, channel)
) STRICT, WITHOUT ROWID;

CREATE TABLE hune_alert_outbox (
    id               TEXT    PRIMARY KEY CHECK (id GLOB '????????-????-????-????-????????????'
                                                AND id NOT GLOB '*[^0-9a-f-]*'),
    incident_id      TEXT    NOT NULL,
    channel          TEXT    NOT NULL CHECK (length(channel) BETWEEN 1 AND 40 AND substr(channel, 1, 1) GLOB '[a-z0-9]'
                                             AND channel NOT GLOB '*[^a-z0-9-]*'),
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
    UNIQUE (incident_id, channel, seq),
    FOREIGN KEY (incident_id, channel)
        REFERENCES hune_alert_incident_channels (incident_id, channel) ON DELETE RESTRICT,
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
CREATE INDEX hune_alert_outbox_due ON hune_alert_outbox (status, due_at);
CREATE INDEX hune_alert_outbox_channel ON hune_alert_outbox (channel, finished_at);

CREATE TABLE hune_alert_transitions (
    id          TEXT    PRIMARY KEY CHECK (id GLOB '????????-????-????-????-????????????'
                                           AND id NOT GLOB '*[^0-9a-f-]*'),
    incident_id TEXT    NOT NULL REFERENCES hune_alert_incidents (id) ON DELETE RESTRICT,
    happened_at INTEGER NOT NULL,
    kind        TEXT    NOT NULL CHECK (kind IN ('incident_open', 'incident_close', 'join', 'leave', 'level_rise',
                                                 'level_fall', 'message_created', 'message_sent', 'message_failed',
                                                 'message_cancelled', 'message_suppressed')),
    series_key  TEXT    CHECK (length(CAST(series_key AS BLOB)) <= 512),
    channel     TEXT    CHECK (length(channel) BETWEEN 1 AND 40 AND substr(channel, 1, 1) GLOB '[a-z0-9]'
                               AND channel NOT GLOB '*[^a-z0-9-]*'),
    message_id  TEXT    CHECK (message_id GLOB '????????-????-????-????-????????????'
                               AND message_id NOT GLOB '*[^0-9a-f-]*'),
    detail      TEXT    CHECK (length(detail) BETWEEN 1 AND 64 AND substr(detail, 1, 1) GLOB '[a-z]'
                               AND detail NOT GLOB '*[^a-z0-9_]*'),
    CHECK (series_key IS NULL OR series_key IN ('', 'run') OR instr(series_key, '=') > 0),
    CHECK ((kind IN ('join', 'leave')) = (series_key IS NOT NULL)),
    CHECK ((kind IN ('message_created', 'message_sent', 'message_failed', 'message_cancelled',
                     'message_suppressed')) = (channel IS NOT NULL)),
    CHECK ((channel IS NULL) = (message_id IS NULL)),
    CHECK ((kind IN ('leave', 'level_rise', 'level_fall', 'message_created', 'message_failed',
                     'message_cancelled', 'message_suppressed')) = (detail IS NOT NULL))
) STRICT;
CREATE INDEX hune_alert_transitions_incident ON hune_alert_transitions (incident_id, happened_at);
CREATE INDEX hune_alert_transitions_happened ON hune_alert_transitions (happened_at);

CREATE TABLE hune_alert_silences (
    id           TEXT    PRIMARY KEY CHECK (id GLOB '????????-????-????-????-????????????'
                                            AND id NOT GLOB '*[^0-9a-f-]*'),
    uid          TEXT    CHECK (length(uid) BETWEEN 1 AND 40 AND substr(uid, 1, 1) GLOB '[a-z0-9]'
                                AND uid NOT GLOB '*[^a-z0-9-]*'),
    folder_id    TEXT    CHECK (length(folder_id) BETWEEN 1 AND 40 AND substr(folder_id, 1, 1) GLOB '[a-z0-9]'
                                AND folder_id NOT GLOB '*[^a-z0-9-]*'),
    series_key   TEXT    CHECK (length(CAST(series_key AS BLOB)) <= 512),
    starts_at    INTEGER NOT NULL,
    ends_at      INTEGER NOT NULL,
    note         TEXT    NOT NULL CHECK (length(note) BETWEEN 1 AND 500),
    created_by   TEXT    NOT NULL CHECK (length(created_by) BETWEEN 1 AND 256),
    created_at   INTEGER NOT NULL,
    cancelled_at INTEGER,
    cancelled_by TEXT    CHECK (length(cancelled_by) BETWEEN 1 AND 256),
    CHECK ((uid IS NULL) <> (folder_id IS NULL)),
    CHECK (series_key IS NULL OR uid IS NOT NULL),
    CHECK (series_key IS NULL OR series_key = '' OR instr(series_key, '=') > 0),
    CHECK (ends_at > starts_at),
    CHECK ((cancelled_at IS NULL) = (cancelled_by IS NULL)),
    CHECK (cancelled_at IS NULL OR cancelled_at >= created_at)
) STRICT;
CREATE INDEX hune_alert_silences_uid ON hune_alert_silences (uid);
CREATE INDEX hune_alert_silences_folder ON hune_alert_silences (folder_id);
CREATE INDEX hune_alert_silences_ends ON hune_alert_silences (ends_at);
