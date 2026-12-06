-- The Hune schema, version 5, for an empty database.
-- Each name is qualified. The runner writes the version row of hune_schema and the grants.
CREATE TABLE public.hune_schema (
    id         boolean     PRIMARY KEY DEFAULT true CHECK (id),
    version    integer     NOT NULL CHECK (version >= 1),
    updated_at timestamptz NOT NULL,
    min_reader integer     CHECK (min_reader >= 1)
);

CREATE TABLE public.hune_folders (
    id         text        PRIMARY KEY CHECK (id ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    title      text        NOT NULL CHECK (char_length(title) BETWEEN 1 AND 256),
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE TABLE public.hune_dashboards (
    uid            text        PRIMARY KEY CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    folder_id      text        REFERENCES public.hune_folders (id) ON DELETE RESTRICT,
    version        bigint      NOT NULL CHECK (version >= 1),
    etag           text        NOT NULL CHECK (etag ~ '^[0-9a-f]{64}$'),
    format_version integer     NOT NULL,
    title          text        NOT NULL,
    document       text        NOT NULL CHECK (octet_length(document) <= 4194304),
    updated_at     timestamptz NOT NULL,
    updated_by     text        NOT NULL CHECK (char_length(updated_by) BETWEEN 1 AND 256)
);

CREATE TABLE public.hune_versions (
    uid        text        NOT NULL CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    version    bigint      NOT NULL CHECK (version >= 1),
    kind       text        NOT NULL CHECK (kind IN ('create', 'save', 'restore', 'move',
                                                    'delete', 'import', 'external', 'migrate')),
    folder_id  text        CHECK (folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    document   text        CHECK (octet_length(document) <= 4194304),
    etag       text        CHECK (etag ~ '^[0-9a-f]{64}$'),
    saved_at   timestamptz NOT NULL,
    saved_by   text        NOT NULL CHECK (char_length(saved_by) BETWEEN 1 AND 256),
    message    text        NOT NULL CHECK (char_length(message) <= 500),
    save_id    uuid,
    PRIMARY KEY (uid, version),
    UNIQUE (uid, save_id),
    CHECK ((kind IN ('delete', 'external')) OR document IS NOT NULL),
    CHECK (kind <> 'delete' OR document IS NULL),
    CHECK ((kind = 'delete') = (etag IS NULL))
);

-- Step 4 of the Hune schema: the alerting module. Two tables for the alert documents and ten
-- tables for the state. Hune makes every id of a state table (UUID version 7).
CREATE TABLE public.hune_alerts (
    uid            text        PRIMARY KEY CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    folder_id      text        NOT NULL CHECK (folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    version        bigint      NOT NULL CHECK (version >= 1),
    etag           text        NOT NULL CHECK (etag ~ '^[0-9a-f]{64}$'),
    format_version integer     NOT NULL CHECK (format_version >= 1),
    title          text        NOT NULL CHECK (char_length(title) BETWEEN 1 AND 128),
    document       text        NOT NULL CHECK (octet_length(document) <= 1048576),
    updated_at     timestamptz NOT NULL,
    updated_by     text        NOT NULL CHECK (char_length(updated_by) BETWEEN 1 AND 256)
);

CREATE TABLE public.hune_alert_versions (
    uid        text        NOT NULL CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    version    bigint      NOT NULL CHECK (version >= 1),
    kind       text        NOT NULL CHECK (kind IN ('create', 'save', 'restore', 'move',
                                                    'delete', 'enable', 'disable')),
    folder_id  text        NOT NULL CHECK (folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    document   text        CHECK (octet_length(document) <= 1048576),
    etag       text        CHECK (etag ~ '^[0-9a-f]{64}$'),
    saved_at   timestamptz NOT NULL,
    saved_by   text        NOT NULL CHECK (char_length(saved_by) BETWEEN 1 AND 256),
    message    text        NOT NULL CHECK (char_length(message) <= 500),
    save_id    uuid,
    PRIMARY KEY (uid, version),
    UNIQUE (uid, save_id),
    CHECK ((kind = 'delete') = (document IS NULL)),
    CHECK ((kind = 'delete') = (etag IS NULL))
);

CREATE TABLE public.hune_alert_runs (
    uid             text        PRIMARY KEY CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    etag            text        NOT NULL CHECK (etag ~ '^[0-9a-f]{64}$'),
    last_run_at     timestamptz NOT NULL,
    duration_ms     integer     NOT NULL CHECK (duration_ms BETWEEN 0 AND 86400000),
    class           text        NOT NULL CHECK (class IN ('decided', 'no_data', 'error', 'not_run')),
    code            text        CHECK (code ~ '^[a-z][a-z0-9_]{0,63}$'),
    ref             text        CHECK (ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'),
    reason          text        CHECK (octet_length(reason) <= 256 AND reason ~ '^[ -~]+$'),
    effect          text        NOT NULL CHECK (effect IN ('decided', 'error', 'firing', 'ok',
                                                           'keep_state', 'not_run')),
    last_decided_at timestamptz,
    failing_since   timestamptz,
    items           integer     CHECK (items BETWEEN 0 AND 1000000),
    in_breach       integer     NOT NULL CHECK (in_breach BETWEEN 0 AND 1000000),
    firing          integer     NOT NULL CHECK (firing BETWEEN 0 AND 1000000),
    clearing        integer     NOT NULL CHECK (clearing BETWEEN 0 AND 1000000),
    worst_key       text        CHECK (octet_length(worst_key) <= 512),
    worst_value     double precision CHECK (worst_value NOT IN ('NaN', 'Infinity', '-Infinity')),
    worst_level     text        CHECK (worst_level IN ('info', 'warning', 'critical')),
    next_run_at     timestamptz NOT NULL,
    instance        uuid        NOT NULL,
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
    CHECK (worst_key IS NULL OR worst_key = '' OR strpos(worst_key, '=') > 0)
);

CREATE TABLE public.hune_alert_run_log (
    uid         text        NOT NULL CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    run_at      timestamptz NOT NULL,
    duration_ms integer     NOT NULL CHECK (duration_ms BETWEEN 0 AND 86400000),
    class       text        NOT NULL CHECK (class IN ('decided', 'no_data', 'error', 'not_run')),
    code        text        CHECK (code ~ '^[a-z][a-z0-9_]{0,63}$'),
    ref         text        CHECK (ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'),
    effect      text        NOT NULL CHECK (effect IN ('decided', 'error', 'firing', 'ok',
                                                       'keep_state', 'not_run')),
    PRIMARY KEY (uid, run_at),
    CHECK ((class = 'decided') = (code IS NULL)),
    CHECK ((class = 'decided') = (effect = 'decided')),
    CHECK ((class = 'not_run') = (effect = 'not_run')),
    CHECK (class <> 'no_data' OR code = 'no_data'),
    CHECK (ref IS NULL OR code IS NOT NULL)
);
CREATE INDEX hune_alert_run_log_run_at ON public.hune_alert_run_log (run_at);

CREATE TABLE public.hune_alert_series (
    uid          text             NOT NULL CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    kind         text             NOT NULL CHECK (kind IN ('firing', 'error')),
    series_key   text             NOT NULL CHECK (octet_length(series_key) <= 512),
    state        text             NOT NULL CHECK (state IN ('breach', 'firing', 'clearing')),
    level        text             NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    breach_since timestamptz      NOT NULL,
    clear_since  timestamptz,
    last_value   double precision CHECK (last_value NOT IN ('NaN', 'Infinity', '-Infinity')),
    last_code    text             CHECK (last_code ~ '^[a-z][a-z0-9_]{0,63}$'),
    last_ref     text             CHECK (last_ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'),
    last_reason  text             CHECK (octet_length(last_reason) <= 256 AND last_reason ~ '^[ -~]+$'),
    PRIMARY KEY (uid, kind, series_key),
    CHECK (series_key IN ('', 'run') OR strpos(series_key, '=') > 0),
    CHECK ((kind = 'error') = (series_key = 'run')),
    CHECK ((state = 'clearing') = (clear_since IS NOT NULL)),
    CHECK (clear_since IS NULL OR clear_since >= breach_since),
    CHECK (kind = 'firing' OR last_value IS NULL),
    CHECK ((kind = 'error') = (last_code IS NOT NULL)),
    CHECK ((last_code IS NULL) = (last_reason IS NULL)),
    CHECK (last_ref IS NULL OR last_code IS NOT NULL)
);

CREATE TABLE public.hune_alert_values (
    uid         text             NOT NULL CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    run_at      timestamptz      NOT NULL,
    series_key  text             NOT NULL CHECK (octet_length(series_key) <= 512),
    input_value double precision NOT NULL CHECK (input_value NOT IN ('NaN', 'Infinity', '-Infinity')),
    level       text             CHECK (level IN ('info', 'warning', 'critical')),
    PRIMARY KEY (uid, run_at, series_key),
    CHECK (series_key = '' OR strpos(series_key, '=') > 0)
);
CREATE INDEX hune_alert_values_run_at ON public.hune_alert_values (run_at);

CREATE TABLE public.hune_alert_incidents (
    id           uuid        PRIMARY KEY,
    uid          text        NOT NULL CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    kind         text        NOT NULL CHECK (kind IN ('firing', 'error')),
    level        text        NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    opened_at    timestamptz NOT NULL,
    closed_at    timestamptz,
    open_key     text        UNIQUE,
    CHECK ((closed_at IS NULL) = (open_key IS NOT NULL)),
    CHECK (closed_at IS NULL OR closed_at >= opened_at),
    CHECK (open_key IS NULL OR open_key = uid || '|' || kind)
);
CREATE INDEX hune_alert_incidents_uid ON public.hune_alert_incidents (uid, opened_at);
CREATE INDEX hune_alert_incidents_opened ON public.hune_alert_incidents (opened_at);
CREATE INDEX hune_alert_incidents_closed ON public.hune_alert_incidents (closed_at);

CREATE TABLE public.hune_alert_members (
    incident_id   uuid             NOT NULL REFERENCES public.hune_alert_incidents (id) ON DELETE RESTRICT,
    series_key    text             NOT NULL CHECK (octet_length(series_key) <= 512),
    level         text             NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    last_value    double precision CHECK (last_value NOT IN ('NaN', 'Infinity', '-Infinity')),
    last_code     text             CHECK (last_code ~ '^[a-z][a-z0-9_]{0,63}$'),
    last_ref      text             CHECK (last_ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'),
    last_reason   text             CHECK (octet_length(last_reason) <= 256 AND last_reason ~ '^[ -~]+$'),
    joined_at     timestamptz      NOT NULL,
    left_at       timestamptz,
    leave_reason  text             CHECK (leave_reason IN ('recovered', 'disabled', 'deleted')),
    PRIMARY KEY (incident_id, series_key),
    CHECK (series_key IN ('', 'run') OR strpos(series_key, '=') > 0),
    CHECK ((series_key = 'run') = (last_code IS NOT NULL)),
    CHECK (series_key <> 'run' OR last_value IS NULL),
    CHECK ((last_code IS NULL) = (last_reason IS NULL)),
    CHECK (last_ref IS NULL OR last_code IS NOT NULL),
    CHECK ((left_at IS NULL) = (leave_reason IS NULL)),
    CHECK (left_at IS NULL OR left_at >= joined_at)
);

CREATE TABLE public.hune_alert_incident_channels (
    incident_id uuid        NOT NULL REFERENCES public.hune_alert_incidents (id) ON DELETE RESTRICT,
    channel     text        NOT NULL CHECK (channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    step        integer     NOT NULL CHECK (step BETWEEN 1 AND 4),
    created_at  timestamptz NOT NULL,
    repeat_from timestamptz,
    next_seq    integer     NOT NULL CHECK (next_seq BETWEEN 1 AND 2147483647),
    PRIMARY KEY (incident_id, channel)
);

CREATE TABLE public.hune_alert_outbox (
    id              uuid        PRIMARY KEY,
    incident_id     uuid        NOT NULL,
    channel         text        NOT NULL CHECK (channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    seq             integer     NOT NULL CHECK (seq BETWEEN 0 AND 2147483646),
    kind            text        NOT NULL CHECK (kind IN ('opened', 'raised', 'repeat', 'recovered')),
    step            integer     NOT NULL CHECK (step BETWEEN 1 AND 4),
    level           text        NOT NULL CHECK (level IN ('info', 'warning', 'critical')),
    word            text        CHECK (word IN ('FIRING', 'ERROR', 'RAISED', 'REPEAT', 'RECOVERED')),
    status          text        NOT NULL CHECK (status IN ('pending', 'sent', 'failed',
                                                           'cancelled', 'suppressed')),
    created_at      timestamptz NOT NULL,
    due_at          timestamptz NOT NULL,
    attempts        integer     NOT NULL CHECK (attempts BETWEEN 0 AND 6),
    first_attempt_at timestamptz,
    last_attempt_at timestamptz,
    last_status     integer     CHECK (last_status BETWEEN 100 AND 599),
    remote_code     text        CHECK (remote_code ~ '^([a-z][a-z0-9_]{0,63}|[1-9][0-9]{0,5}|[245][.][0-9]{1,3}[.][0-9]{1,3})$'),
    final_failure   boolean     NOT NULL,
    targets         integer     CHECK (targets BETWEEN 0 AND 1000000),
    detail          text        CHECK (detail ~ '^[a-z][a-z0-9_]{0,63}$'),
    body            text        CHECK (octet_length(body) <= 1048576),
    finished_at     timestamptz,
    UNIQUE (incident_id, channel, seq),
    FOREIGN KEY (incident_id, channel)
        REFERENCES public.hune_alert_incident_channels (incident_id, channel) ON DELETE RESTRICT,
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
    CHECK (NOT final_failure OR status = 'failed'),
    CHECK (remote_code IS NULL OR attempts >= 1),
    CHECK (targets IS NULL OR status = 'sent')
);
CREATE INDEX hune_alert_outbox_due ON public.hune_alert_outbox (status, due_at);
CREATE INDEX hune_alert_outbox_channel ON public.hune_alert_outbox (channel, finished_at);

CREATE TABLE public.hune_alert_transitions (
    id          uuid        PRIMARY KEY,
    incident_id uuid        NOT NULL REFERENCES public.hune_alert_incidents (id) ON DELETE RESTRICT,
    happened_at timestamptz NOT NULL,
    kind        text        NOT NULL CHECK (kind IN ('incident_open', 'incident_close', 'join', 'leave',
                                                     'level_rise', 'level_fall', 'message_created',
                                                     'message_sent', 'message_failed', 'message_cancelled',
                                                     'message_suppressed')),
    series_key  text        CHECK (octet_length(series_key) <= 512),
    channel     text        CHECK (channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    message_id  uuid,
    detail      text        CHECK (detail ~ '^[a-z][a-z0-9_]{0,63}$'),
    CHECK (series_key IS NULL OR series_key IN ('', 'run') OR strpos(series_key, '=') > 0),
    CHECK ((kind IN ('join', 'leave')) = (series_key IS NOT NULL)),
    CHECK ((kind IN ('message_created', 'message_sent', 'message_failed', 'message_cancelled',
                     'message_suppressed')) = (channel IS NOT NULL)),
    CHECK ((channel IS NULL) = (message_id IS NULL)),
    CHECK ((kind IN ('leave', 'level_rise', 'level_fall', 'message_created', 'message_failed',
                     'message_cancelled', 'message_suppressed')) = (detail IS NOT NULL))
);
CREATE INDEX hune_alert_transitions_incident ON public.hune_alert_transitions (incident_id, happened_at);
CREATE INDEX hune_alert_transitions_happened ON public.hune_alert_transitions (happened_at);

CREATE TABLE public.hune_alert_silences (
    id           uuid        PRIMARY KEY,
    uid          text        CHECK (uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    folder_id    text        CHECK (folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    series_key   text        CHECK (octet_length(series_key) <= 512),
    starts_at    timestamptz NOT NULL,
    ends_at      timestamptz NOT NULL,
    note         text        NOT NULL CHECK (char_length(note) BETWEEN 1 AND 500),
    created_by   text        NOT NULL CHECK (char_length(created_by) BETWEEN 1 AND 256),
    created_at   timestamptz NOT NULL,
    cancelled_at timestamptz,
    cancelled_by text        CHECK (char_length(cancelled_by) BETWEEN 1 AND 256),
    CHECK ((uid IS NULL) <> (folder_id IS NULL)),
    CHECK (series_key IS NULL OR uid IS NOT NULL),
    CHECK (series_key IS NULL OR series_key = '' OR strpos(series_key, '=') > 0),
    CHECK (ends_at > starts_at),
    CHECK ((cancelled_at IS NULL) = (cancelled_by IS NULL)),
    CHECK (cancelled_at IS NULL OR cancelled_at >= created_at)
);
CREATE INDEX hune_alert_silences_uid ON public.hune_alert_silences (uid);
CREATE INDEX hune_alert_silences_folder ON public.hune_alert_silences (folder_id);
CREATE INDEX hune_alert_silences_ends ON public.hune_alert_silences (ends_at);

-- Step 5 of the Hune schema: the Discord channel that a person chooses in the page. One row for each
-- channel of the configuration. Hune writes the row; the file of the configuration can fix the channel instead.
CREATE TABLE public.hune_alert_channel_targets (
    channel      text        PRIMARY KEY CHECK (channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'),
    target_id    text        NOT NULL CHECK (target_id ~ '^[0-9]{1,20}$'),
    target_label text        NOT NULL CHECK (char_length(target_label) BETWEEN 1 AND 256),
    changed_by   text        NOT NULL CHECK (char_length(changed_by) BETWEEN 1 AND 256),
    changed_at   timestamptz NOT NULL
);
