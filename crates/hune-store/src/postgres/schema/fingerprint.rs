// SPDX-License-Identifier: MIT OR Apache-2.0
//! The fingerprint of each table of the Hune schema, for each schema number that changes it.
//!
//! A fingerprint is the set of lines that the statement `O19` of the schema work reads from the catalog: the table
//! (persistence, access method, storage options, replica identity), the columns (name, type, not null, default,
//! collation, storage), the constraints (name and definition) and the indexes (name and definition). The constants
//! come from a database that the released SQL made (schema numbers 1 and 2) and from `schema/base.sql` (schema
//! number 3). A test of the crate checks each constant against a real database.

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

/// One fingerprint of a table: the first schema number for which it holds, the table and the lines.
pub(super) const FINGERPRINTS: &[(i32, &str, &str)] = &[
    (1, "hune_schema", SCHEMA_1),
    (3, "hune_schema", SCHEMA_3),
    (1, "hune_folders", FOLDERS_1),
    (1, "hune_dashboards", DASHBOARDS_1),
    (2, "hune_dashboards", DASHBOARDS_2),
    (1, "hune_versions", VERSIONS_1),
    (2, "hune_versions", VERSIONS_2),
];

/// The lines of a fingerprint text, without the empty lines.
pub(super) fn lines(text: &str) -> std::collections::BTreeSet<String> {
    text.lines().map(str::trim_end).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}
