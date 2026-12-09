// SPDX-License-Identifier: MIT OR Apache-2.0
//! The fingerprint of each table of the Hune schema, for each schema number that changes it.
//!
//! A fingerprint is the set of lines that the statement `O19` of the schema work reads from the catalog: the table
//! (persistence, access method, storage options, replica identity), the columns (name, type, not null, default,
//! collation, storage), the constraints (name and definition) and the indexes (name and definition). The constants
//! come from a database that the released SQL made (schema numbers 1 and 2) and from `schema/base.sql` (schema
//! numbers 3, 4, 5 and 6; schema 6 has no table `hune_alert_channel_targets`). A test of the crate checks each constant against a real database (SP-74).

const SCHEMA_1: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column id boolean notnull=true default=true collation=- storage=p
column updated_at timestamp with time zone notnull=true default=- collation=- storage=p
column version integer notnull=true default=- collation=- storage=p
constraint hune_schema_id_check CHECK (id)
constraint hune_schema_pkey PRIMARY KEY (id)
constraint hune_schema_version_check CHECK ((version >= 1))
index hune_schema_pkey CREATE UNIQUE INDEX hune_schema_pkey ON public.hune_schema USING btree (id)
"#;

const SCHEMA_3: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column id boolean notnull=true default=true collation=- storage=p
column min_reader integer notnull=false default=- collation=- storage=p
column updated_at timestamp with time zone notnull=true default=- collation=- storage=p
column version integer notnull=true default=- collation=- storage=p
constraint hune_schema_id_check CHECK (id)
constraint hune_schema_min_reader_check CHECK ((min_reader >= 1))
constraint hune_schema_pkey PRIMARY KEY (id)
constraint hune_schema_version_check CHECK ((version >= 1))
index hune_schema_pkey CREATE UNIQUE INDEX hune_schema_pkey ON public.hune_schema USING btree (id)
"#;

const FOLDERS_1: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column created_at timestamp with time zone notnull=true default=- collation=- storage=p
column id text notnull=true default=- collation=pg_catalog.default storage=x
column title text notnull=true default=- collation=pg_catalog.default storage=x
column updated_at timestamp with time zone notnull=true default=- collation=- storage=p
constraint hune_folders_id_check CHECK ((id ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_folders_pkey PRIMARY KEY (id)
constraint hune_folders_title_check CHECK (((char_length(title) >= 1) AND (char_length(title) <= 256)))
index hune_folders_pkey CREATE UNIQUE INDEX hune_folders_pkey ON public.hune_folders USING btree (id)
"#;

const DASHBOARDS_1: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column document text notnull=true default=- collation=pg_catalog.default storage=x
column etag text notnull=true default=- collation=pg_catalog.default storage=x
column folder_id text notnull=true default=- collation=pg_catalog.default storage=x
column format_version integer notnull=true default=- collation=- storage=p
column title text notnull=true default=- collation=pg_catalog.default storage=x
column uid text notnull=true default=- collation=pg_catalog.default storage=x
column updated_at timestamp with time zone notnull=true default=- collation=- storage=p
column updated_by text notnull=true default=- collation=pg_catalog.default storage=x
column version bigint notnull=true default=- collation=- storage=p
constraint hune_dashboards_document_check CHECK ((octet_length(document) <= 4194304))
constraint hune_dashboards_etag_check CHECK ((etag ~ '^[0-9a-f]{64}$'::text))
constraint hune_dashboards_folder_id_fkey FOREIGN KEY (folder_id) REFERENCES public.hune_folders(id) ON DELETE RESTRICT
constraint hune_dashboards_pkey PRIMARY KEY (uid)
constraint hune_dashboards_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_dashboards_updated_by_check CHECK (((char_length(updated_by) >= 1) AND (char_length(updated_by) <= 256)))
constraint hune_dashboards_version_check CHECK ((version >= 1))
index hune_dashboards_pkey CREATE UNIQUE INDEX hune_dashboards_pkey ON public.hune_dashboards USING btree (uid)
"#;

const DASHBOARDS_2: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column document text notnull=true default=- collation=pg_catalog.default storage=x
column etag text notnull=true default=- collation=pg_catalog.default storage=x
column folder_id text notnull=false default=- collation=pg_catalog.default storage=x
column format_version integer notnull=true default=- collation=- storage=p
column title text notnull=true default=- collation=pg_catalog.default storage=x
column uid text notnull=true default=- collation=pg_catalog.default storage=x
column updated_at timestamp with time zone notnull=true default=- collation=- storage=p
column updated_by text notnull=true default=- collation=pg_catalog.default storage=x
column version bigint notnull=true default=- collation=- storage=p
constraint hune_dashboards_document_check CHECK ((octet_length(document) <= 4194304))
constraint hune_dashboards_etag_check CHECK ((etag ~ '^[0-9a-f]{64}$'::text))
constraint hune_dashboards_folder_id_fkey FOREIGN KEY (folder_id) REFERENCES public.hune_folders(id) ON DELETE RESTRICT
constraint hune_dashboards_pkey PRIMARY KEY (uid)
constraint hune_dashboards_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_dashboards_updated_by_check CHECK (((char_length(updated_by) >= 1) AND (char_length(updated_by) <= 256)))
constraint hune_dashboards_version_check CHECK ((version >= 1))
index hune_dashboards_pkey CREATE UNIQUE INDEX hune_dashboards_pkey ON public.hune_dashboards USING btree (uid)
"#;

const VERSIONS_1: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column document text notnull=false default=- collation=pg_catalog.default storage=x
column etag text notnull=false default=- collation=pg_catalog.default storage=x
column folder_id text notnull=true default=- collation=pg_catalog.default storage=x
column kind text notnull=true default=- collation=pg_catalog.default storage=x
column message text notnull=true default=- collation=pg_catalog.default storage=x
column save_id uuid notnull=false default=- collation=- storage=p
column saved_at timestamp with time zone notnull=true default=- collation=- storage=p
column saved_by text notnull=true default=- collation=pg_catalog.default storage=x
column uid text notnull=true default=- collation=pg_catalog.default storage=x
column version bigint notnull=true default=- collation=- storage=p
constraint hune_versions_check CHECK (((kind = ANY (ARRAY['delete'::text, 'external'::text])) OR (document IS NOT NULL)))
constraint hune_versions_check1 CHECK (((kind <> 'delete'::text) OR (document IS NULL)))
constraint hune_versions_check2 CHECK (((kind = 'delete'::text) = (etag IS NULL)))
constraint hune_versions_document_check CHECK ((octet_length(document) <= 4194304))
constraint hune_versions_etag_check CHECK ((etag ~ '^[0-9a-f]{64}$'::text))
constraint hune_versions_folder_id_check CHECK ((folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_versions_kind_check CHECK ((kind = ANY (ARRAY['create'::text, 'save'::text, 'restore'::text, 'move'::text, 'delete'::text, 'import'::text, 'external'::text, 'migrate'::text])))
constraint hune_versions_message_check CHECK ((char_length(message) <= 500))
constraint hune_versions_pkey PRIMARY KEY (uid, version)
constraint hune_versions_saved_by_check CHECK (((char_length(saved_by) >= 1) AND (char_length(saved_by) <= 256)))
constraint hune_versions_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_versions_uid_save_id_key UNIQUE (uid, save_id)
constraint hune_versions_version_check CHECK ((version >= 1))
index hune_versions_pkey CREATE UNIQUE INDEX hune_versions_pkey ON public.hune_versions USING btree (uid, version)
index hune_versions_uid_save_id_key CREATE UNIQUE INDEX hune_versions_uid_save_id_key ON public.hune_versions USING btree (uid, save_id)
"#;

const VERSIONS_2: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column document text notnull=false default=- collation=pg_catalog.default storage=x
column etag text notnull=false default=- collation=pg_catalog.default storage=x
column folder_id text notnull=false default=- collation=pg_catalog.default storage=x
column kind text notnull=true default=- collation=pg_catalog.default storage=x
column message text notnull=true default=- collation=pg_catalog.default storage=x
column save_id uuid notnull=false default=- collation=- storage=p
column saved_at timestamp with time zone notnull=true default=- collation=- storage=p
column saved_by text notnull=true default=- collation=pg_catalog.default storage=x
column uid text notnull=true default=- collation=pg_catalog.default storage=x
column version bigint notnull=true default=- collation=- storage=p
constraint hune_versions_check CHECK (((kind = ANY (ARRAY['delete'::text, 'external'::text])) OR (document IS NOT NULL)))
constraint hune_versions_check1 CHECK (((kind <> 'delete'::text) OR (document IS NULL)))
constraint hune_versions_check2 CHECK (((kind = 'delete'::text) = (etag IS NULL)))
constraint hune_versions_document_check CHECK ((octet_length(document) <= 4194304))
constraint hune_versions_etag_check CHECK ((etag ~ '^[0-9a-f]{64}$'::text))
constraint hune_versions_folder_id_check CHECK ((folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_versions_kind_check CHECK ((kind = ANY (ARRAY['create'::text, 'save'::text, 'restore'::text, 'move'::text, 'delete'::text, 'import'::text, 'external'::text, 'migrate'::text])))
constraint hune_versions_message_check CHECK ((char_length(message) <= 500))
constraint hune_versions_pkey PRIMARY KEY (uid, version)
constraint hune_versions_saved_by_check CHECK (((char_length(saved_by) >= 1) AND (char_length(saved_by) <= 256)))
constraint hune_versions_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_versions_uid_save_id_key UNIQUE (uid, save_id)
constraint hune_versions_version_check CHECK ((version >= 1))
index hune_versions_pkey CREATE UNIQUE INDEX hune_versions_pkey ON public.hune_versions USING btree (uid, version)
index hune_versions_uid_save_id_key CREATE UNIQUE INDEX hune_versions_uid_save_id_key ON public.hune_versions USING btree (uid, save_id)
"#;

// The twelve tables of step 4 (26.3), from `schema/step-0004.sql`.

const ALERTS_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column document text notnull=true default=- collation=pg_catalog.default storage=x
column etag text notnull=true default=- collation=pg_catalog.default storage=x
column folder_id text notnull=true default=- collation=pg_catalog.default storage=x
column format_version integer notnull=true default=- collation=- storage=p
column title text notnull=true default=- collation=pg_catalog.default storage=x
column uid text notnull=true default=- collation=pg_catalog.default storage=x
column updated_at timestamp with time zone notnull=true default=- collation=- storage=p
column updated_by text notnull=true default=- collation=pg_catalog.default storage=x
column version bigint notnull=true default=- collation=- storage=p
constraint hune_alerts_document_check CHECK ((octet_length(document) <= 1048576))
constraint hune_alerts_etag_check CHECK ((etag ~ '^[0-9a-f]{64}$'::text))
constraint hune_alerts_folder_id_check CHECK ((folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alerts_format_version_check CHECK ((format_version >= 1))
constraint hune_alerts_pkey PRIMARY KEY (uid)
constraint hune_alerts_title_check CHECK (((char_length(title) >= 1) AND (char_length(title) <= 128)))
constraint hune_alerts_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alerts_updated_by_check CHECK (((char_length(updated_by) >= 1) AND (char_length(updated_by) <= 256)))
constraint hune_alerts_version_check CHECK ((version >= 1))
index hune_alerts_pkey CREATE UNIQUE INDEX hune_alerts_pkey ON public.hune_alerts USING btree (uid)
"#;

const ALERT_VERSIONS_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column document text notnull=false default=- collation=pg_catalog.default storage=x
column etag text notnull=false default=- collation=pg_catalog.default storage=x
column folder_id text notnull=true default=- collation=pg_catalog.default storage=x
column kind text notnull=true default=- collation=pg_catalog.default storage=x
column message text notnull=true default=- collation=pg_catalog.default storage=x
column save_id uuid notnull=false default=- collation=- storage=p
column saved_at timestamp with time zone notnull=true default=- collation=- storage=p
column saved_by text notnull=true default=- collation=pg_catalog.default storage=x
column uid text notnull=true default=- collation=pg_catalog.default storage=x
column version bigint notnull=true default=- collation=- storage=p
constraint hune_alert_versions_check CHECK (((kind = 'delete'::text) = (document IS NULL)))
constraint hune_alert_versions_check1 CHECK (((kind = 'delete'::text) = (etag IS NULL)))
constraint hune_alert_versions_document_check CHECK ((octet_length(document) <= 1048576))
constraint hune_alert_versions_etag_check CHECK ((etag ~ '^[0-9a-f]{64}$'::text))
constraint hune_alert_versions_folder_id_check CHECK ((folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alert_versions_kind_check CHECK ((kind = ANY (ARRAY['create'::text, 'save'::text, 'restore'::text, 'move'::text, 'delete'::text, 'enable'::text, 'disable'::text])))
constraint hune_alert_versions_message_check CHECK ((char_length(message) <= 500))
constraint hune_alert_versions_pkey PRIMARY KEY (uid, version)
constraint hune_alert_versions_saved_by_check CHECK (((char_length(saved_by) >= 1) AND (char_length(saved_by) <= 256)))
constraint hune_alert_versions_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alert_versions_uid_save_id_key UNIQUE (uid, save_id)
constraint hune_alert_versions_version_check CHECK ((version >= 1))
index hune_alert_versions_pkey CREATE UNIQUE INDEX hune_alert_versions_pkey ON public.hune_alert_versions USING btree (uid, version)
index hune_alert_versions_uid_save_id_key CREATE UNIQUE INDEX hune_alert_versions_uid_save_id_key ON public.hune_alert_versions USING btree (uid, save_id)
"#;

const ALERT_RUNS_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column class text notnull=true default=- collation=pg_catalog.default storage=x
column clearing integer notnull=true default=- collation=- storage=p
column code text notnull=false default=- collation=pg_catalog.default storage=x
column duration_ms integer notnull=true default=- collation=- storage=p
column effect text notnull=true default=- collation=pg_catalog.default storage=x
column etag text notnull=true default=- collation=pg_catalog.default storage=x
column failing_since timestamp with time zone notnull=false default=- collation=- storage=p
column firing integer notnull=true default=- collation=- storage=p
column in_breach integer notnull=true default=- collation=- storage=p
column instance uuid notnull=true default=- collation=- storage=p
column items integer notnull=false default=- collation=- storage=p
column last_decided_at timestamp with time zone notnull=false default=- collation=- storage=p
column last_run_at timestamp with time zone notnull=true default=- collation=- storage=p
column next_run_at timestamp with time zone notnull=true default=- collation=- storage=p
column reason text notnull=false default=- collation=pg_catalog.default storage=x
column ref text notnull=false default=- collation=pg_catalog.default storage=x
column uid text notnull=true default=- collation=pg_catalog.default storage=x
column worst_key text notnull=false default=- collation=pg_catalog.default storage=x
column worst_level text notnull=false default=- collation=pg_catalog.default storage=x
column worst_value double precision notnull=false default=- collation=- storage=p
constraint hune_alert_runs_check CHECK (((class = 'decided'::text) = (code IS NULL)))
constraint hune_alert_runs_check1 CHECK (((class = 'decided'::text) = (reason IS NULL)))
constraint hune_alert_runs_check10 CHECK (((worst_key IS NULL) = (worst_value IS NULL)))
constraint hune_alert_runs_check11 CHECK (((worst_level IS NULL) OR (worst_key IS NOT NULL)))
constraint hune_alert_runs_check2 CHECK (((class = 'decided'::text) = (effect = 'decided'::text)))
constraint hune_alert_runs_check3 CHECK (((class = 'not_run'::text) = (effect = 'not_run'::text)))
constraint hune_alert_runs_check4 CHECK (((class <> 'no_data'::text) OR (code = 'no_data'::text)))
constraint hune_alert_runs_check5 CHECK (((ref IS NULL) OR (code IS NOT NULL)))
constraint hune_alert_runs_check6 CHECK (((class <> 'decided'::text) OR (failing_since IS NULL)))
constraint hune_alert_runs_check7 CHECK (((class <> ALL (ARRAY['no_data'::text, 'error'::text])) OR (failing_since IS NOT NULL)))
constraint hune_alert_runs_check8 CHECK (((last_decided_at IS NULL) = (items IS NULL)))
constraint hune_alert_runs_check9 CHECK (((worst_key IS NULL) OR (last_decided_at IS NOT NULL)))
constraint hune_alert_runs_class_check CHECK ((class = ANY (ARRAY['decided'::text, 'no_data'::text, 'error'::text, 'not_run'::text])))
constraint hune_alert_runs_clearing_check CHECK (((clearing >= 0) AND (clearing <= 1000000)))
constraint hune_alert_runs_code_check CHECK ((code ~ '^[a-z][a-z0-9_]{0,63}$'::text))
constraint hune_alert_runs_duration_ms_check CHECK (((duration_ms >= 0) AND (duration_ms <= 86400000)))
constraint hune_alert_runs_effect_check CHECK ((effect = ANY (ARRAY['decided'::text, 'error'::text, 'firing'::text, 'ok'::text, 'keep_state'::text, 'not_run'::text])))
constraint hune_alert_runs_etag_check CHECK ((etag ~ '^[0-9a-f]{64}$'::text))
constraint hune_alert_runs_firing_check CHECK (((firing >= 0) AND (firing <= 1000000)))
constraint hune_alert_runs_in_breach_check CHECK (((in_breach >= 0) AND (in_breach <= 1000000)))
constraint hune_alert_runs_items_check CHECK (((items >= 0) AND (items <= 1000000)))
constraint hune_alert_runs_pkey PRIMARY KEY (uid)
constraint hune_alert_runs_reason_check CHECK (((octet_length(reason) <= 256) AND (reason ~ '^[ -~]+$'::text)))
constraint hune_alert_runs_ref_check CHECK ((ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'::text))
constraint hune_alert_runs_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alert_runs_worst_key_check CHECK ((octet_length(worst_key) <= 512))
constraint hune_alert_runs_worst_key_check1 CHECK (((worst_key IS NULL) OR (worst_key = ''::text) OR (strpos(worst_key, '='::text) > 0)))
constraint hune_alert_runs_worst_level_check CHECK ((worst_level = ANY (ARRAY['info'::text, 'warning'::text, 'critical'::text])))
constraint hune_alert_runs_worst_value_check CHECK ((worst_value <> ALL (ARRAY['NaN'::double precision, 'Infinity'::double precision, '-Infinity'::double precision])))
index hune_alert_runs_pkey CREATE UNIQUE INDEX hune_alert_runs_pkey ON public.hune_alert_runs USING btree (uid)
"#;

const ALERT_RUN_LOG_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column class text notnull=true default=- collation=pg_catalog.default storage=x
column code text notnull=false default=- collation=pg_catalog.default storage=x
column duration_ms integer notnull=true default=- collation=- storage=p
column effect text notnull=true default=- collation=pg_catalog.default storage=x
column ref text notnull=false default=- collation=pg_catalog.default storage=x
column run_at timestamp with time zone notnull=true default=- collation=- storage=p
column uid text notnull=true default=- collation=pg_catalog.default storage=x
constraint hune_alert_run_log_check CHECK (((class = 'decided'::text) = (code IS NULL)))
constraint hune_alert_run_log_check1 CHECK (((class = 'decided'::text) = (effect = 'decided'::text)))
constraint hune_alert_run_log_check2 CHECK (((class = 'not_run'::text) = (effect = 'not_run'::text)))
constraint hune_alert_run_log_check3 CHECK (((class <> 'no_data'::text) OR (code = 'no_data'::text)))
constraint hune_alert_run_log_check4 CHECK (((ref IS NULL) OR (code IS NOT NULL)))
constraint hune_alert_run_log_class_check CHECK ((class = ANY (ARRAY['decided'::text, 'no_data'::text, 'error'::text, 'not_run'::text])))
constraint hune_alert_run_log_code_check CHECK ((code ~ '^[a-z][a-z0-9_]{0,63}$'::text))
constraint hune_alert_run_log_duration_ms_check CHECK (((duration_ms >= 0) AND (duration_ms <= 86400000)))
constraint hune_alert_run_log_effect_check CHECK ((effect = ANY (ARRAY['decided'::text, 'error'::text, 'firing'::text, 'ok'::text, 'keep_state'::text, 'not_run'::text])))
constraint hune_alert_run_log_pkey PRIMARY KEY (uid, run_at)
constraint hune_alert_run_log_ref_check CHECK ((ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'::text))
constraint hune_alert_run_log_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
index hune_alert_run_log_pkey CREATE UNIQUE INDEX hune_alert_run_log_pkey ON public.hune_alert_run_log USING btree (uid, run_at)
index hune_alert_run_log_run_at CREATE INDEX hune_alert_run_log_run_at ON public.hune_alert_run_log USING btree (run_at)
"#;

const ALERT_SERIES_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column breach_since timestamp with time zone notnull=true default=- collation=- storage=p
column clear_since timestamp with time zone notnull=false default=- collation=- storage=p
column kind text notnull=true default=- collation=pg_catalog.default storage=x
column last_code text notnull=false default=- collation=pg_catalog.default storage=x
column last_reason text notnull=false default=- collation=pg_catalog.default storage=x
column last_ref text notnull=false default=- collation=pg_catalog.default storage=x
column last_value double precision notnull=false default=- collation=- storage=p
column level text notnull=true default=- collation=pg_catalog.default storage=x
column series_key text notnull=true default=- collation=pg_catalog.default storage=x
column state text notnull=true default=- collation=pg_catalog.default storage=x
column uid text notnull=true default=- collation=pg_catalog.default storage=x
constraint hune_alert_series_check CHECK (((kind = 'error'::text) = (series_key = 'run'::text)))
constraint hune_alert_series_check1 CHECK (((state = 'clearing'::text) = (clear_since IS NOT NULL)))
constraint hune_alert_series_check2 CHECK (((clear_since IS NULL) OR (clear_since >= breach_since)))
constraint hune_alert_series_check3 CHECK (((kind = 'firing'::text) OR (last_value IS NULL)))
constraint hune_alert_series_check4 CHECK (((kind = 'error'::text) = (last_code IS NOT NULL)))
constraint hune_alert_series_check5 CHECK (((last_code IS NULL) = (last_reason IS NULL)))
constraint hune_alert_series_check6 CHECK (((last_ref IS NULL) OR (last_code IS NOT NULL)))
constraint hune_alert_series_kind_check CHECK ((kind = ANY (ARRAY['firing'::text, 'error'::text])))
constraint hune_alert_series_last_code_check CHECK ((last_code ~ '^[a-z][a-z0-9_]{0,63}$'::text))
constraint hune_alert_series_last_reason_check CHECK (((octet_length(last_reason) <= 256) AND (last_reason ~ '^[ -~]+$'::text)))
constraint hune_alert_series_last_ref_check CHECK ((last_ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'::text))
constraint hune_alert_series_last_value_check CHECK ((last_value <> ALL (ARRAY['NaN'::double precision, 'Infinity'::double precision, '-Infinity'::double precision])))
constraint hune_alert_series_level_check CHECK ((level = ANY (ARRAY['info'::text, 'warning'::text, 'critical'::text])))
constraint hune_alert_series_pkey PRIMARY KEY (uid, kind, series_key)
constraint hune_alert_series_series_key_check CHECK ((octet_length(series_key) <= 512))
constraint hune_alert_series_series_key_check1 CHECK (((series_key = ANY (ARRAY[''::text, 'run'::text])) OR (strpos(series_key, '='::text) > 0)))
constraint hune_alert_series_state_check CHECK ((state = ANY (ARRAY['breach'::text, 'firing'::text, 'clearing'::text])))
constraint hune_alert_series_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
index hune_alert_series_pkey CREATE UNIQUE INDEX hune_alert_series_pkey ON public.hune_alert_series USING btree (uid, kind, series_key)
"#;

const ALERT_VALUES_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column input_value double precision notnull=true default=- collation=- storage=p
column level text notnull=false default=- collation=pg_catalog.default storage=x
column run_at timestamp with time zone notnull=true default=- collation=- storage=p
column series_key text notnull=true default=- collation=pg_catalog.default storage=x
column uid text notnull=true default=- collation=pg_catalog.default storage=x
constraint hune_alert_values_input_value_check CHECK ((input_value <> ALL (ARRAY['NaN'::double precision, 'Infinity'::double precision, '-Infinity'::double precision])))
constraint hune_alert_values_level_check CHECK ((level = ANY (ARRAY['info'::text, 'warning'::text, 'critical'::text])))
constraint hune_alert_values_pkey PRIMARY KEY (uid, run_at, series_key)
constraint hune_alert_values_series_key_check CHECK ((octet_length(series_key) <= 512))
constraint hune_alert_values_series_key_check1 CHECK (((series_key = ''::text) OR (strpos(series_key, '='::text) > 0)))
constraint hune_alert_values_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
index hune_alert_values_pkey CREATE UNIQUE INDEX hune_alert_values_pkey ON public.hune_alert_values USING btree (uid, run_at, series_key)
index hune_alert_values_run_at CREATE INDEX hune_alert_values_run_at ON public.hune_alert_values USING btree (run_at)
"#;

const ALERT_INCIDENTS_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column closed_at timestamp with time zone notnull=false default=- collation=- storage=p
column id uuid notnull=true default=- collation=- storage=p
column kind text notnull=true default=- collation=pg_catalog.default storage=x
column level text notnull=true default=- collation=pg_catalog.default storage=x
column open_key text notnull=false default=- collation=pg_catalog.default storage=x
column opened_at timestamp with time zone notnull=true default=- collation=- storage=p
column uid text notnull=true default=- collation=pg_catalog.default storage=x
constraint hune_alert_incidents_check CHECK (((closed_at IS NULL) = (open_key IS NOT NULL)))
constraint hune_alert_incidents_check1 CHECK (((closed_at IS NULL) OR (closed_at >= opened_at)))
constraint hune_alert_incidents_check2 CHECK (((open_key IS NULL) OR (open_key = ((uid || '|'::text) || kind))))
constraint hune_alert_incidents_kind_check CHECK ((kind = ANY (ARRAY['firing'::text, 'error'::text])))
constraint hune_alert_incidents_level_check CHECK ((level = ANY (ARRAY['info'::text, 'warning'::text, 'critical'::text])))
constraint hune_alert_incidents_open_key_key UNIQUE (open_key)
constraint hune_alert_incidents_pkey PRIMARY KEY (id)
constraint hune_alert_incidents_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
index hune_alert_incidents_closed CREATE INDEX hune_alert_incidents_closed ON public.hune_alert_incidents USING btree (closed_at)
index hune_alert_incidents_open_key_key CREATE UNIQUE INDEX hune_alert_incidents_open_key_key ON public.hune_alert_incidents USING btree (open_key)
index hune_alert_incidents_opened CREATE INDEX hune_alert_incidents_opened ON public.hune_alert_incidents USING btree (opened_at)
index hune_alert_incidents_pkey CREATE UNIQUE INDEX hune_alert_incidents_pkey ON public.hune_alert_incidents USING btree (id)
index hune_alert_incidents_uid CREATE INDEX hune_alert_incidents_uid ON public.hune_alert_incidents USING btree (uid, opened_at)
"#;

const ALERT_MEMBERS_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column incident_id uuid notnull=true default=- collation=- storage=p
column joined_at timestamp with time zone notnull=true default=- collation=- storage=p
column last_code text notnull=false default=- collation=pg_catalog.default storage=x
column last_reason text notnull=false default=- collation=pg_catalog.default storage=x
column last_ref text notnull=false default=- collation=pg_catalog.default storage=x
column last_value double precision notnull=false default=- collation=- storage=p
column leave_reason text notnull=false default=- collation=pg_catalog.default storage=x
column left_at timestamp with time zone notnull=false default=- collation=- storage=p
column level text notnull=true default=- collation=pg_catalog.default storage=x
column series_key text notnull=true default=- collation=pg_catalog.default storage=x
constraint hune_alert_members_check CHECK (((series_key = 'run'::text) = (last_code IS NOT NULL)))
constraint hune_alert_members_check1 CHECK (((series_key <> 'run'::text) OR (last_value IS NULL)))
constraint hune_alert_members_check2 CHECK (((last_code IS NULL) = (last_reason IS NULL)))
constraint hune_alert_members_check3 CHECK (((last_ref IS NULL) OR (last_code IS NOT NULL)))
constraint hune_alert_members_check4 CHECK (((left_at IS NULL) = (leave_reason IS NULL)))
constraint hune_alert_members_check5 CHECK (((left_at IS NULL) OR (left_at >= joined_at)))
constraint hune_alert_members_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.hune_alert_incidents(id) ON DELETE RESTRICT
constraint hune_alert_members_last_code_check CHECK ((last_code ~ '^[a-z][a-z0-9_]{0,63}$'::text))
constraint hune_alert_members_last_reason_check CHECK (((octet_length(last_reason) <= 256) AND (last_reason ~ '^[ -~]+$'::text)))
constraint hune_alert_members_last_ref_check CHECK ((last_ref ~ '^[A-Za-z][A-Za-z0-9_]{0,15}$'::text))
constraint hune_alert_members_last_value_check CHECK ((last_value <> ALL (ARRAY['NaN'::double precision, 'Infinity'::double precision, '-Infinity'::double precision])))
constraint hune_alert_members_leave_reason_check CHECK ((leave_reason = ANY (ARRAY['recovered'::text, 'disabled'::text, 'deleted'::text])))
constraint hune_alert_members_level_check CHECK ((level = ANY (ARRAY['info'::text, 'warning'::text, 'critical'::text])))
constraint hune_alert_members_pkey PRIMARY KEY (incident_id, series_key)
constraint hune_alert_members_series_key_check CHECK ((octet_length(series_key) <= 512))
constraint hune_alert_members_series_key_check1 CHECK (((series_key = ANY (ARRAY[''::text, 'run'::text])) OR (strpos(series_key, '='::text) > 0)))
index hune_alert_members_pkey CREATE UNIQUE INDEX hune_alert_members_pkey ON public.hune_alert_members USING btree (incident_id, series_key)
"#;

const ALERT_INCIDENT_CHANNELS_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column channel text notnull=true default=- collation=pg_catalog.default storage=x
column created_at timestamp with time zone notnull=true default=- collation=- storage=p
column incident_id uuid notnull=true default=- collation=- storage=p
column next_seq integer notnull=true default=- collation=- storage=p
column repeat_from timestamp with time zone notnull=false default=- collation=- storage=p
column step integer notnull=true default=- collation=- storage=p
constraint hune_alert_incident_channels_channel_check CHECK ((channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alert_incident_channels_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.hune_alert_incidents(id) ON DELETE RESTRICT
constraint hune_alert_incident_channels_next_seq_check CHECK (((next_seq >= 1) AND (next_seq <= 2147483647)))
constraint hune_alert_incident_channels_pkey PRIMARY KEY (incident_id, channel)
constraint hune_alert_incident_channels_step_check CHECK (((step >= 1) AND (step <= 4)))
index hune_alert_incident_channels_pkey CREATE UNIQUE INDEX hune_alert_incident_channels_pkey ON public.hune_alert_incident_channels USING btree (incident_id, channel)
"#;

const ALERT_OUTBOX_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column attempts integer notnull=true default=- collation=- storage=p
column body text notnull=false default=- collation=pg_catalog.default storage=x
column channel text notnull=true default=- collation=pg_catalog.default storage=x
column created_at timestamp with time zone notnull=true default=- collation=- storage=p
column detail text notnull=false default=- collation=pg_catalog.default storage=x
column due_at timestamp with time zone notnull=true default=- collation=- storage=p
column final_failure boolean notnull=true default=- collation=- storage=p
column finished_at timestamp with time zone notnull=false default=- collation=- storage=p
column first_attempt_at timestamp with time zone notnull=false default=- collation=- storage=p
column id uuid notnull=true default=- collation=- storage=p
column incident_id uuid notnull=true default=- collation=- storage=p
column kind text notnull=true default=- collation=pg_catalog.default storage=x
column last_attempt_at timestamp with time zone notnull=false default=- collation=- storage=p
column last_status integer notnull=false default=- collation=- storage=p
column level text notnull=true default=- collation=pg_catalog.default storage=x
column remote_code text notnull=false default=- collation=pg_catalog.default storage=x
column seq integer notnull=true default=- collation=- storage=p
column status text notnull=true default=- collation=pg_catalog.default storage=x
column step integer notnull=true default=- collation=- storage=p
column targets integer notnull=false default=- collation=- storage=p
column word text notnull=false default=- collation=pg_catalog.default storage=x
constraint hune_alert_outbox_attempts_check CHECK (((attempts >= 0) AND (attempts <= 6)))
constraint hune_alert_outbox_body_check CHECK ((octet_length(body) <= 1048576))
constraint hune_alert_outbox_channel_check CHECK ((channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alert_outbox_check CHECK (((kind = 'opened'::text) = (seq = 0)))
constraint hune_alert_outbox_check1 CHECK (((status = 'pending'::text) = (finished_at IS NULL)))
constraint hune_alert_outbox_check10 CHECK (((NOT final_failure) OR (status = 'failed'::text)))
constraint hune_alert_outbox_check11 CHECK (((remote_code IS NULL) OR (attempts >= 1)))
constraint hune_alert_outbox_check12 CHECK (((targets IS NULL) OR (status = 'sent'::text)))
constraint hune_alert_outbox_check2 CHECK (((attempts = 0) = (first_attempt_at IS NULL)))
constraint hune_alert_outbox_check3 CHECK (((attempts = 0) = (last_attempt_at IS NULL)))
constraint hune_alert_outbox_check4 CHECK (((first_attempt_at IS NULL) OR (first_attempt_at <= last_attempt_at)))
constraint hune_alert_outbox_check5 CHECK (((attempts = 0) = (body IS NULL)))
constraint hune_alert_outbox_check6 CHECK (((body IS NULL) = (word IS NULL)))
constraint hune_alert_outbox_check7 CHECK (((word IS NULL) OR ((kind = 'opened'::text) AND (word = ANY (ARRAY['FIRING'::text, 'ERROR'::text]))) OR ((kind = 'raised'::text) AND (word = 'RAISED'::text)) OR ((kind = 'recovered'::text) AND (word = 'RECOVERED'::text)) OR ((kind = 'repeat'::text) AND (word = ANY (ARRAY['REPEAT'::text, 'FIRING'::text, 'ERROR'::text])))))
constraint hune_alert_outbox_check8 CHECK (((status <> 'sent'::text) OR (attempts >= 1)))
constraint hune_alert_outbox_check9 CHECK (((status <> ALL (ARRAY['failed'::text, 'cancelled'::text, 'suppressed'::text])) OR (detail IS NOT NULL)))
constraint hune_alert_outbox_detail_check CHECK ((detail ~ '^[a-z][a-z0-9_]{0,63}$'::text))
constraint hune_alert_outbox_incident_id_channel_fkey FOREIGN KEY (incident_id, channel) REFERENCES public.hune_alert_incident_channels(incident_id, channel) ON DELETE RESTRICT
constraint hune_alert_outbox_incident_id_channel_seq_key UNIQUE (incident_id, channel, seq)
constraint hune_alert_outbox_kind_check CHECK ((kind = ANY (ARRAY['opened'::text, 'raised'::text, 'repeat'::text, 'recovered'::text])))
constraint hune_alert_outbox_last_status_check CHECK (((last_status >= 100) AND (last_status <= 599)))
constraint hune_alert_outbox_level_check CHECK ((level = ANY (ARRAY['info'::text, 'warning'::text, 'critical'::text])))
constraint hune_alert_outbox_pkey PRIMARY KEY (id)
constraint hune_alert_outbox_remote_code_check CHECK ((remote_code ~ '^([a-z][a-z0-9_]{0,63}|[1-9][0-9]{0,5}|[245][.][0-9]{1,3}[.][0-9]{1,3})$'::text))
constraint hune_alert_outbox_seq_check CHECK (((seq >= 0) AND (seq <= 2147483646)))
constraint hune_alert_outbox_status_check CHECK ((status = ANY (ARRAY['pending'::text, 'sent'::text, 'failed'::text, 'cancelled'::text, 'suppressed'::text])))
constraint hune_alert_outbox_step_check CHECK (((step >= 1) AND (step <= 4)))
constraint hune_alert_outbox_targets_check CHECK (((targets >= 0) AND (targets <= 1000000)))
constraint hune_alert_outbox_word_check CHECK ((word = ANY (ARRAY['FIRING'::text, 'ERROR'::text, 'RAISED'::text, 'REPEAT'::text, 'RECOVERED'::text])))
index hune_alert_outbox_channel CREATE INDEX hune_alert_outbox_channel ON public.hune_alert_outbox USING btree (channel, finished_at)
index hune_alert_outbox_due CREATE INDEX hune_alert_outbox_due ON public.hune_alert_outbox USING btree (status, due_at)
index hune_alert_outbox_incident_id_channel_seq_key CREATE UNIQUE INDEX hune_alert_outbox_incident_id_channel_seq_key ON public.hune_alert_outbox USING btree (incident_id, channel, seq)
index hune_alert_outbox_pkey CREATE UNIQUE INDEX hune_alert_outbox_pkey ON public.hune_alert_outbox USING btree (id)
"#;

const ALERT_INCIDENT_CHANNELS_6: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column channel text notnull=true default=- collation=pg_catalog.default storage=x
column created_at timestamp with time zone notnull=true default=- collation=- storage=p
column dest text notnull=true default=''::text collation=pg_catalog.default storage=x
column dest_label text notnull=false default=- collation=pg_catalog.default storage=x
column incident_id uuid notnull=true default=- collation=- storage=p
column next_seq integer notnull=true default=- collation=- storage=p
column repeat_from timestamp with time zone notnull=false default=- collation=- storage=p
column step integer notnull=true default=- collation=- storage=p
constraint hune_alert_incident_channels_channel_check CHECK ((channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alert_incident_channels_dest_check CHECK ((dest ~ '^(-?[0-9]{1,20})?$'::text))
constraint hune_alert_incident_channels_dest_label_check CHECK (((dest_label IS NULL) OR ((dest <> ''::text) AND ((char_length(dest_label) >= 1) AND (char_length(dest_label) <= 100)))))
constraint hune_alert_incident_channels_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.hune_alert_incidents(id) ON DELETE RESTRICT
constraint hune_alert_incident_channels_next_seq_check CHECK (((next_seq >= 1) AND (next_seq <= 2147483647)))
constraint hune_alert_incident_channels_pkey PRIMARY KEY (incident_id, channel, dest)
constraint hune_alert_incident_channels_step_check CHECK (((step >= 1) AND (step <= 4)))
index hune_alert_incident_channels_pkey CREATE UNIQUE INDEX hune_alert_incident_channels_pkey ON public.hune_alert_incident_channels USING btree (incident_id, channel, dest)
"#;

const ALERT_OUTBOX_6: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column attempts integer notnull=true default=- collation=- storage=p
column body text notnull=false default=- collation=pg_catalog.default storage=x
column channel text notnull=true default=- collation=pg_catalog.default storage=x
column created_at timestamp with time zone notnull=true default=- collation=- storage=p
column dest text notnull=true default=''::text collation=pg_catalog.default storage=x
column detail text notnull=false default=- collation=pg_catalog.default storage=x
column due_at timestamp with time zone notnull=true default=- collation=- storage=p
column final_failure boolean notnull=true default=- collation=- storage=p
column finished_at timestamp with time zone notnull=false default=- collation=- storage=p
column first_attempt_at timestamp with time zone notnull=false default=- collation=- storage=p
column id uuid notnull=true default=- collation=- storage=p
column incident_id uuid notnull=true default=- collation=- storage=p
column kind text notnull=true default=- collation=pg_catalog.default storage=x
column last_attempt_at timestamp with time zone notnull=false default=- collation=- storage=p
column last_status integer notnull=false default=- collation=- storage=p
column level text notnull=true default=- collation=pg_catalog.default storage=x
column remote_code text notnull=false default=- collation=pg_catalog.default storage=x
column seq integer notnull=true default=- collation=- storage=p
column status text notnull=true default=- collation=pg_catalog.default storage=x
column step integer notnull=true default=- collation=- storage=p
column targets integer notnull=false default=- collation=- storage=p
column word text notnull=false default=- collation=pg_catalog.default storage=x
constraint hune_alert_outbox_attempts_check CHECK (((attempts >= 0) AND (attempts <= 6)))
constraint hune_alert_outbox_body_check CHECK ((octet_length(body) <= 1048576))
constraint hune_alert_outbox_channel_check CHECK ((channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alert_outbox_check CHECK (((kind = 'opened'::text) = (seq = 0)))
constraint hune_alert_outbox_check1 CHECK (((status = 'pending'::text) = (finished_at IS NULL)))
constraint hune_alert_outbox_check10 CHECK (((NOT final_failure) OR (status = 'failed'::text)))
constraint hune_alert_outbox_check11 CHECK (((remote_code IS NULL) OR (attempts >= 1)))
constraint hune_alert_outbox_check12 CHECK (((targets IS NULL) OR (status = 'sent'::text)))
constraint hune_alert_outbox_check2 CHECK (((attempts = 0) = (first_attempt_at IS NULL)))
constraint hune_alert_outbox_check3 CHECK (((attempts = 0) = (last_attempt_at IS NULL)))
constraint hune_alert_outbox_check4 CHECK (((first_attempt_at IS NULL) OR (first_attempt_at <= last_attempt_at)))
constraint hune_alert_outbox_check5 CHECK (((attempts = 0) = (body IS NULL)))
constraint hune_alert_outbox_check6 CHECK (((body IS NULL) = (word IS NULL)))
constraint hune_alert_outbox_check7 CHECK (((word IS NULL) OR ((kind = 'opened'::text) AND (word = ANY (ARRAY['FIRING'::text, 'ERROR'::text]))) OR ((kind = 'raised'::text) AND (word = 'RAISED'::text)) OR ((kind = 'recovered'::text) AND (word = 'RECOVERED'::text)) OR ((kind = 'repeat'::text) AND (word = ANY (ARRAY['REPEAT'::text, 'FIRING'::text, 'ERROR'::text])))))
constraint hune_alert_outbox_check8 CHECK (((status <> 'sent'::text) OR (attempts >= 1)))
constraint hune_alert_outbox_check9 CHECK (((status <> ALL (ARRAY['failed'::text, 'cancelled'::text, 'suppressed'::text])) OR (detail IS NOT NULL)))
constraint hune_alert_outbox_dest_check CHECK ((dest ~ '^(-?[0-9]{1,20})?$'::text))
constraint hune_alert_outbox_detail_check CHECK ((detail ~ '^[a-z][a-z0-9_]{0,63}$'::text))
constraint hune_alert_outbox_incident_id_channel_dest_fkey FOREIGN KEY (incident_id, channel, dest) REFERENCES public.hune_alert_incident_channels(incident_id, channel, dest) ON DELETE RESTRICT
constraint hune_alert_outbox_incident_id_channel_dest_seq_key UNIQUE (incident_id, channel, dest, seq)
constraint hune_alert_outbox_kind_check CHECK ((kind = ANY (ARRAY['opened'::text, 'raised'::text, 'repeat'::text, 'recovered'::text])))
constraint hune_alert_outbox_last_status_check CHECK (((last_status >= 100) AND (last_status <= 599)))
constraint hune_alert_outbox_level_check CHECK ((level = ANY (ARRAY['info'::text, 'warning'::text, 'critical'::text])))
constraint hune_alert_outbox_pkey PRIMARY KEY (id)
constraint hune_alert_outbox_remote_code_check CHECK ((remote_code ~ '^([a-z][a-z0-9_]{0,63}|[1-9][0-9]{0,5}|[245][.][0-9]{1,3}[.][0-9]{1,3})$'::text))
constraint hune_alert_outbox_seq_check CHECK (((seq >= 0) AND (seq <= 2147483646)))
constraint hune_alert_outbox_status_check CHECK ((status = ANY (ARRAY['pending'::text, 'sent'::text, 'failed'::text, 'cancelled'::text, 'suppressed'::text])))
constraint hune_alert_outbox_step_check CHECK (((step >= 1) AND (step <= 4)))
constraint hune_alert_outbox_targets_check CHECK (((targets >= 0) AND (targets <= 1000000)))
constraint hune_alert_outbox_word_check CHECK ((word = ANY (ARRAY['FIRING'::text, 'ERROR'::text, 'RAISED'::text, 'REPEAT'::text, 'RECOVERED'::text])))
index hune_alert_outbox_channel CREATE INDEX hune_alert_outbox_channel ON public.hune_alert_outbox USING btree (channel, finished_at)
index hune_alert_outbox_due CREATE INDEX hune_alert_outbox_due ON public.hune_alert_outbox USING btree (status, due_at)
index hune_alert_outbox_incident_id_channel_dest_seq_key CREATE UNIQUE INDEX hune_alert_outbox_incident_id_channel_dest_seq_key ON public.hune_alert_outbox USING btree (incident_id, channel, dest, seq)
index hune_alert_outbox_pkey CREATE UNIQUE INDEX hune_alert_outbox_pkey ON public.hune_alert_outbox USING btree (id)
"#;

const ALERT_TRANSITIONS_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column channel text notnull=false default=- collation=pg_catalog.default storage=x
column detail text notnull=false default=- collation=pg_catalog.default storage=x
column happened_at timestamp with time zone notnull=true default=- collation=- storage=p
column id uuid notnull=true default=- collation=- storage=p
column incident_id uuid notnull=true default=- collation=- storage=p
column kind text notnull=true default=- collation=pg_catalog.default storage=x
column message_id uuid notnull=false default=- collation=- storage=p
column series_key text notnull=false default=- collation=pg_catalog.default storage=x
constraint hune_alert_transitions_channel_check CHECK ((channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alert_transitions_check CHECK (((kind = ANY (ARRAY['join'::text, 'leave'::text])) = (series_key IS NOT NULL)))
constraint hune_alert_transitions_check1 CHECK (((kind = ANY (ARRAY['message_created'::text, 'message_sent'::text, 'message_failed'::text, 'message_cancelled'::text, 'message_suppressed'::text])) = (channel IS NOT NULL)))
constraint hune_alert_transitions_check2 CHECK (((channel IS NULL) = (message_id IS NULL)))
constraint hune_alert_transitions_check3 CHECK (((kind = ANY (ARRAY['leave'::text, 'level_rise'::text, 'level_fall'::text, 'message_created'::text, 'message_failed'::text, 'message_cancelled'::text, 'message_suppressed'::text])) = (detail IS NOT NULL)))
constraint hune_alert_transitions_detail_check CHECK ((detail ~ '^[a-z][a-z0-9_]{0,63}$'::text))
constraint hune_alert_transitions_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.hune_alert_incidents(id) ON DELETE RESTRICT
constraint hune_alert_transitions_kind_check CHECK ((kind = ANY (ARRAY['incident_open'::text, 'incident_close'::text, 'join'::text, 'leave'::text, 'level_rise'::text, 'level_fall'::text, 'message_created'::text, 'message_sent'::text, 'message_failed'::text, 'message_cancelled'::text, 'message_suppressed'::text])))
constraint hune_alert_transitions_pkey PRIMARY KEY (id)
constraint hune_alert_transitions_series_key_check CHECK ((octet_length(series_key) <= 512))
constraint hune_alert_transitions_series_key_check1 CHECK (((series_key IS NULL) OR (series_key = ANY (ARRAY[''::text, 'run'::text])) OR (strpos(series_key, '='::text) > 0)))
index hune_alert_transitions_happened CREATE INDEX hune_alert_transitions_happened ON public.hune_alert_transitions USING btree (happened_at)
index hune_alert_transitions_incident CREATE INDEX hune_alert_transitions_incident ON public.hune_alert_transitions USING btree (incident_id, happened_at)
index hune_alert_transitions_pkey CREATE UNIQUE INDEX hune_alert_transitions_pkey ON public.hune_alert_transitions USING btree (id)
"#;

const ALERT_SILENCES_4: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column cancelled_at timestamp with time zone notnull=false default=- collation=- storage=p
column cancelled_by text notnull=false default=- collation=pg_catalog.default storage=x
column created_at timestamp with time zone notnull=true default=- collation=- storage=p
column created_by text notnull=true default=- collation=pg_catalog.default storage=x
column ends_at timestamp with time zone notnull=true default=- collation=- storage=p
column folder_id text notnull=false default=- collation=pg_catalog.default storage=x
column id uuid notnull=true default=- collation=- storage=p
column note text notnull=true default=- collation=pg_catalog.default storage=x
column series_key text notnull=false default=- collation=pg_catalog.default storage=x
column starts_at timestamp with time zone notnull=true default=- collation=- storage=p
column uid text notnull=false default=- collation=pg_catalog.default storage=x
constraint hune_alert_silences_cancelled_by_check CHECK (((char_length(cancelled_by) >= 1) AND (char_length(cancelled_by) <= 256)))
constraint hune_alert_silences_check CHECK (((uid IS NULL) <> (folder_id IS NULL)))
constraint hune_alert_silences_check1 CHECK (((series_key IS NULL) OR (uid IS NOT NULL)))
constraint hune_alert_silences_check2 CHECK ((ends_at > starts_at))
constraint hune_alert_silences_check3 CHECK (((cancelled_at IS NULL) = (cancelled_by IS NULL)))
constraint hune_alert_silences_check4 CHECK (((cancelled_at IS NULL) OR (cancelled_at >= created_at)))
constraint hune_alert_silences_created_by_check CHECK (((char_length(created_by) >= 1) AND (char_length(created_by) <= 256)))
constraint hune_alert_silences_folder_id_check CHECK ((folder_id ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alert_silences_note_check CHECK (((char_length(note) >= 1) AND (char_length(note) <= 500)))
constraint hune_alert_silences_pkey PRIMARY KEY (id)
constraint hune_alert_silences_series_key_check CHECK ((octet_length(series_key) <= 512))
constraint hune_alert_silences_series_key_check1 CHECK (((series_key IS NULL) OR (series_key = ''::text) OR (strpos(series_key, '='::text) > 0)))
constraint hune_alert_silences_uid_check CHECK ((uid ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
index hune_alert_silences_ends CREATE INDEX hune_alert_silences_ends ON public.hune_alert_silences USING btree (ends_at)
index hune_alert_silences_folder CREATE INDEX hune_alert_silences_folder ON public.hune_alert_silences USING btree (folder_id)
index hune_alert_silences_pkey CREATE UNIQUE INDEX hune_alert_silences_pkey ON public.hune_alert_silences USING btree (id)
index hune_alert_silences_uid CREATE INDEX hune_alert_silences_uid ON public.hune_alert_silences USING btree (uid)
"#;

const ALERT_CHANNEL_TARGETS_5: &str = r#"
table persistence=p am=heap reloptions=- replident=d
column changed_at timestamp with time zone notnull=true default=- collation=- storage=p
column changed_by text notnull=true default=- collation=pg_catalog.default storage=x
column channel text notnull=true default=- collation=pg_catalog.default storage=x
column target_id text notnull=true default=- collation=pg_catalog.default storage=x
column target_label text notnull=true default=- collation=pg_catalog.default storage=x
constraint hune_alert_channel_targets_changed_by_check CHECK (((char_length(changed_by) >= 1) AND (char_length(changed_by) <= 256)))
constraint hune_alert_channel_targets_channel_check CHECK ((channel ~ '^[a-z0-9][a-z0-9-]{0,39}$'::text))
constraint hune_alert_channel_targets_pkey PRIMARY KEY (channel)
constraint hune_alert_channel_targets_target_id_check CHECK ((target_id ~ '^[0-9]{1,20}$'::text))
constraint hune_alert_channel_targets_target_label_check CHECK (((char_length(target_label) >= 1) AND (char_length(target_label) <= 256)))
index hune_alert_channel_targets_pkey CREATE UNIQUE INDEX hune_alert_channel_targets_pkey ON public.hune_alert_channel_targets USING btree (channel)
"#;

/// One fingerprint of a table: the first schema number for which it holds, the table and the lines.
pub(super) const FINGERPRINTS: &[(i32, &str, &str)] = &[
    (1, "hune_schema", SCHEMA_1),
    (3, "hune_schema", SCHEMA_3),
    (1, "hune_folders", FOLDERS_1),
    (1, "hune_dashboards", DASHBOARDS_1),
    (2, "hune_dashboards", DASHBOARDS_2),
    (1, "hune_versions", VERSIONS_1),
    (2, "hune_versions", VERSIONS_2),
    (4, "hune_alerts", ALERTS_4),
    (4, "hune_alert_versions", ALERT_VERSIONS_4),
    (4, "hune_alert_runs", ALERT_RUNS_4),
    (4, "hune_alert_run_log", ALERT_RUN_LOG_4),
    (4, "hune_alert_series", ALERT_SERIES_4),
    (4, "hune_alert_values", ALERT_VALUES_4),
    (4, "hune_alert_incidents", ALERT_INCIDENTS_4),
    (4, "hune_alert_members", ALERT_MEMBERS_4),
    (4, "hune_alert_incident_channels", ALERT_INCIDENT_CHANNELS_4),
    (4, "hune_alert_outbox", ALERT_OUTBOX_4),
    (6, "hune_alert_incident_channels", ALERT_INCIDENT_CHANNELS_6),
    (6, "hune_alert_outbox", ALERT_OUTBOX_6),
    (4, "hune_alert_transitions", ALERT_TRANSITIONS_4),
    (4, "hune_alert_silences", ALERT_SILENCES_4),
    (5, "hune_alert_channel_targets", ALERT_CHANNEL_TARGETS_5),
];

/// The lines of a fingerprint text, without the empty lines.
pub(super) fn lines(text: &str) -> std::collections::BTreeSet<String> {
    text.lines().map(str::trim_end).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}
