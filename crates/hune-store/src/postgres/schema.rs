// SPDX-License-Identifier: MIT OR Apache-2.0
//! The schema work at start: a process with a PostgreSQL store makes or upgrades its schema before it
//! opens the pool. The work runs on one direct session of the owner role, in one transaction, under
//! one advisory lock. It never repairs a schema.
//!
//! The statements of the owner session are named `O1` to `O25` in the doc comments of their constants.

mod fingerprint;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::time::{Duration, Instant};

use tokio_postgres::{Client, Row};

use super::PgOptions;
use super::conn::{self, describe};

/// The schema number of this binary (M).
pub const SCHEMA_VERSION: i32 = 6;

/// The lowest schema number that can use the schema that this binary makes (K). Steps 4 and 5 only add, so K stayed 3
/// for them. Step 6 changes two keys and drops a table that a binary of schema 5 reads, so K is 6 (5.24 item 12,
/// 26.4 rule 1, 26.17 rule 13).
pub const MIN_READER: i32 = 6;

/// The first schema number that has the column `min_reader`.
pub(super) const FIRST_WINDOW: i32 = 3;

/// The key of the advisory lock of the schema work.
const LOCK_KEY: i64 = 8_532_464_671_393_841_153;

/// The SQL of the full schema 6, for an empty database.
#[doc(hidden)]
pub const BASE_SQL: &str = include_str!("../../schema/base.sql");

/// The SQL of each step of this binary: the step number and its text.
#[doc(hidden)]
pub const STEP_SQL: &[(i32, &str)] = &[
    (2, include_str!("../../schema/step-0002.sql")),
    (3, include_str!("../../schema/step-0003.sql")),
    (4, include_str!("../../schema/step-0004.sql")),
    (5, include_str!("../../schema/step-0005.sql")),
    (6, include_str!("../../schema/step-0006.sql")),
];

/// The four rights of a table that the application role changes.
const ALL_RIGHTS: &[&str] = &["SELECT", "INSERT", "UPDATE", "DELETE"];
/// The rights of a table that only gets rows: the retention deletes them (26.7).
const APPEND_RIGHTS: &[&str] = &["SELECT", "INSERT", "DELETE"];

/// The tables of the schema: the schema number that adds the table, the schema number that drops it (or `None`), the
/// name, and the exact rights of the application role (5.25 step 5, 26.7). Step 6 drops
/// `hune_alert_channel_targets` (26.3b, D196).
const TABLES: &[(i32, Option<i32>, &str, &[&str])] = &[
    (1, None, "hune_schema", &["SELECT"]),
    (1, None, "hune_folders", ALL_RIGHTS),
    (1, None, "hune_dashboards", ALL_RIGHTS),
    (1, None, "hune_versions", ALL_RIGHTS),
    (4, None, "hune_alerts", ALL_RIGHTS),
    (4, None, "hune_alert_versions", APPEND_RIGHTS),
    (4, None, "hune_alert_runs", ALL_RIGHTS),
    (4, None, "hune_alert_run_log", APPEND_RIGHTS),
    (4, None, "hune_alert_series", ALL_RIGHTS),
    (4, None, "hune_alert_values", APPEND_RIGHTS),
    (4, None, "hune_alert_incidents", ALL_RIGHTS),
    (4, None, "hune_alert_members", ALL_RIGHTS),
    (4, None, "hune_alert_incident_channels", ALL_RIGHTS),
    (4, None, "hune_alert_outbox", ALL_RIGHTS),
    (4, None, "hune_alert_transitions", APPEND_RIGHTS),
    (4, None, "hune_alert_silences", ALL_RIGHTS),
    (5, Some(6), "hune_alert_channel_targets", ALL_RIGHTS),
];

/// The options of the owner role (`storage.postgres.owner`). The database name, the TLS settings and the
/// connect timeout are those of [`PgOptions`].
#[derive(Clone)]
pub struct PgOwnerOptions {
    /// `storage.postgres.owner.host`. This is a direct connection to the primary, never a pooler.
    pub host: String,
    /// `storage.postgres.owner.port`.
    pub port: u16,
    /// `storage.postgres.owner.user`.
    pub user: String,
    /// The password, read from `password_env` or `password_file` by the caller. `None` sends none.
    pub password: Option<String>,
    /// `storage.postgres.owner.statement_timeout`: the limit of each statement of the schema work.
    pub statement_timeout: Duration,
    /// `storage.postgres.schema_lock_timeout`: the longest wait for the schema lock and for each lock of
    /// the schema work.
    pub lock_timeout: Duration,
}

impl fmt::Debug for PgOwnerOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PgOwnerOptions")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "<hidden>"))
            .field("statement_timeout", &self.statement_timeout)
            .field("lock_timeout", &self.lock_timeout)
            .finish()
    }
}

/// A fact of the schema work. The caller writes each one as a log line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaEvent {
    /// The plan of the run, inside the transaction. It comes after the schema lock, the re-read of the version
    /// under the lock, the role checks and the object checks, and before the first change. `from` is the schema
    /// number that the run read under the lock, or 0 when the database has no schema. `steps` lists the steps that
    /// the run applies to an older schema, and is empty for a new schema and for a current schema
    /// (`store.schema.plan`). A run that a check refuses gives no plan.
    Plan {
        /// The schema number of the database under the lock, or 0.
        from: i32,
        /// The schema number of this binary.
        to: i32,
        /// The `min_reader` of this binary.
        min_reader: i32,
        /// The steps that the run applies to an older schema.
        steps: Vec<i32>,
        /// `pg_current_wal_lsn()` at the moment of the plan, before the first change.
        wal_lsn: String,
    },
    /// The owner role made the database of the block, which did not exist (`store.schema.database_created`).
    /// It comes before the plan.
    DatabaseCreated {
        /// The name of the database.
        database: String,
    },
    /// The run made the full schema in an empty database (`store.schema.created`).
    Created {
        /// The schema number that the run made.
        to: i32,
        /// The `min_reader` that the run wrote.
        min_reader: i32,
        /// The time of the transaction, in milliseconds.
        duration_ms: u64,
    },
    /// One step of an upgrade (`store.schema.migrated`). All the steps of a run, the version row and the grants are
    /// ONE transaction. The run gives the events of all its steps after the `COMMIT` of that transaction: when a
    /// step event exists, every step of the run is committed. `from` of the first event is the schema number that
    /// the run read under the lock.
    Migrated {
        /// The schema number before the step.
        from: i32,
        /// The schema number after the step.
        to: i32,
        /// The step number.
        step: i32,
        /// The time that the step took in the transaction, in milliseconds.
        duration_ms: u64,
    },
    /// The schema needed no change (`store.schema.current`).
    Current {
        /// The schema number of the database.
        version: i32,
        /// The `min_reader` of the database.
        min_reader: i32,
        /// The schema number of this binary.
        binary: i32,
        /// The time of the transaction, in milliseconds.
        duration_ms: u64,
    },
}

/// The cause class of a failure of the schema work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaErrorKind {
    /// A lock wait, a broken connection or a deadlock. The caller waits and tries again.
    Temporary,
    /// A wrong configuration or a schema that the work never repairs. The process stops.
    Refused,
}

/// A failure of the schema work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaError {
    /// The cause class.
    pub kind: SchemaErrorKind,
    /// The configuration key that the message names, for example `storage.postgres.owner.user`.
    pub key: &'static str,
    /// The complete text for the operator: the key, the value and the reason. It never holds the DETAIL of a
    /// PostgreSQL error.
    pub message: String,
    /// The SQLSTATE of the database error, when there is one.
    pub sqlstate: Option<String>,
}

impl SchemaError {
    fn refused(key: &'static str, message: String) -> Self {
        SchemaError { kind: SchemaErrorKind::Refused, key, message, sqlstate: None }
    }

    fn temporary(key: &'static str, message: String, sqlstate: Option<String>) -> Self {
        SchemaError { kind: SchemaErrorKind::Temporary, key, message, sqlstate }
    }

    /// Tells if the caller can wait and try again.
    pub fn is_temporary(&self) -> bool {
        self.kind == SchemaErrorKind::Temporary
    }
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SchemaError {}

const KEY_DATABASE: &str = "storage.postgres.database";
const KEY_OWNER: &str = "storage.postgres.owner.user";
const KEY_OWNER_HOST: &str = "storage.postgres.owner.host";
const KEY_OWNER_TIMEOUT: &str = "storage.postgres.owner.statement_timeout";
const KEY_APP: &str = "storage.postgres.user";
const KEY_TLS: &str = "storage.postgres.ca_file";

/// One step of a plan: the schema number that it makes and its SQL.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct SchemaStep {
    /// The schema number after the step.
    pub version: i32,
    /// The SQL of the step. It never writes the table `hune_schema`.
    pub sql: String,
}

/// One table of a plan.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct SchemaTable {
    /// The schema number that adds the table.
    pub since: i32,
    /// The schema number that drops the table, or `None`. The table exists from `since` up to the number before
    /// `until`.
    pub until: Option<i32>,
    /// The name of the table in the schema `public`.
    pub name: String,
    /// The exact rights of the application role on the table.
    pub app_privileges: Vec<String>,
}

/// The content of a schema for the schema work: the base, the steps, M and K. The tests use a changed
/// plan to run steps that the binary does not have.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct SchemaPlan {
    /// The SQL that makes the full schema M in an empty database.
    pub base: String,
    /// The steps, in the order of their numbers.
    pub steps: Vec<SchemaStep>,
    /// The schema number M of the binary.
    pub version: i32,
    /// The `min_reader` K of the binary.
    pub min_reader: i32,
    /// The tables of the schema, with the schema number that adds each one.
    pub tables: Vec<SchemaTable>,
    /// The functions of the schema, with the schema number that adds each one.
    pub functions: Vec<SchemaFunction>,
    /// The fingerprints of the tables. A table without a fingerprint is checked for its existence only.
    pub fingerprints: Vec<SchemaFingerprint>,
}

/// One function of a plan.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct SchemaFunction {
    /// The schema number that adds the function.
    pub since: i32,
    /// The signature as the server writes it (`regprocedure`), for example `public.hune_f(integer)`.
    pub signature: String,
    /// `true` when the application role has EXECUTE on the function. Otherwise it has no right on it.
    pub app_execute: bool,
}

/// The fingerprint of one table from one schema number (see the module `fingerprint`).
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct SchemaFingerprint {
    /// The first schema number for which the fingerprint holds.
    pub since: i32,
    /// The name of the table in the schema `public`.
    pub table: String,
    /// The lines of the fingerprint, one on each line of the text.
    pub lines: String,
}

impl SchemaPlan {
    /// The plan of this binary.
    pub fn current() -> SchemaPlan {
        SchemaPlan {
            base: BASE_SQL.to_owned(),
            steps: STEP_SQL.iter().map(|(v, s)| SchemaStep { version: *v, sql: (*s).to_owned() }).collect(),
            version: SCHEMA_VERSION,
            min_reader: MIN_READER,
            tables: TABLES
                .iter()
                .map(|(since, until, name, rights)| SchemaTable {
                    since: *since,
                    until: *until,
                    name: (*name).to_owned(),
                    app_privileges: rights.iter().map(|r| (*r).to_owned()).collect(),
                })
                .collect(),
            functions: Vec::new(),
            fingerprints: fingerprint::FINGERPRINTS
                .iter()
                .map(|(since, table, lines)| SchemaFingerprint {
                    since: *since,
                    table: (*table).to_owned(),
                    lines: (*lines).to_owned(),
                })
                .collect(),
        }
    }

    /// The tables of the schema number `version`: the tables that exist at this number (26.3b).
    pub fn tables_at(&self, version: i32) -> Vec<&SchemaTable> {
        self.tables.iter().filter(|t| t.since <= version && t.until.is_none_or(|u| version < u)).collect()
    }

    fn functions_at(&self, version: i32) -> Vec<&SchemaFunction> {
        self.functions.iter().filter(|f| f.since <= version).collect()
    }

    /// The fingerprint that a table has at a schema number: the last one that starts at or below it.
    fn fingerprint_at(&self, table: &str, version: i32) -> Option<&SchemaFingerprint> {
        self.fingerprints.iter().filter(|f| f.table == table && f.since <= version).max_by_key(|f| f.since)
    }
}

/// O1: recovery and read-only state of the session.
const O1: &str = "SELECT pg_is_in_recovery(), current_setting('transaction_read_only')";
/// O2: encoding of the database.
const O2: &str = "SHOW server_encoding";
/// O3: kind of the relation `public.hune_schema`, the column `min_reader`, and the owner of the relation. The
/// relation is found through the catalog, so the read needs no USAGE on the schema `public`.
const O3: &str = "SELECT c.relkind::text,
       EXISTS (SELECT 1 FROM pg_attribute a
                WHERE a.attrelid = c.oid AND a.attname = 'min_reader' AND a.attnum > 0 AND NOT a.attisdropped),
       c.relowner = (SELECT oid FROM pg_roles WHERE rolname = current_user),
       pg_get_userbyid(c.relowner)::text
  FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname = 'public' AND c.relname = 'hune_schema'";
/// O4: the version row, without `min_reader`.
const O4: &str = "SELECT version FROM public.hune_schema WHERE id";
/// O4b: the version row, with `min_reader`.
const O4B: &str = "SELECT version, min_reader FROM public.hune_schema WHERE id";
/// O5: the position in the write-ahead log.
const O5: &str = "SELECT pg_current_wal_lsn()::text";
/// O6: the lock wait of the transaction. The text holds the lock timeout in milliseconds.
const O6: &str = "SET LOCAL lock_timeout = ";
/// O7: the schema lock.
const O7: &str = "SELECT pg_advisory_xact_lock($1)";
/// O8: the powers of a role (`$1`): its own attributes and each role of which it is a member, at any depth and
/// with or without INHERIT. A role that has `SUPERUSER`, `BYPASSRLS`, `REPLICATION`, `CREATEROLE` or `CREATEDB`
/// has a power. A predefined role other than `pg_database_owner` is a power. The application role runs it at
/// open: the catalog `pg_roles` is public.
pub(super) const ROLE_POWERS: &str = "SELECT 'own'::text AS kind, r.rolname::text AS via, a.attr
  FROM pg_roles r,
       LATERAL (VALUES (1, 'SUPERUSER', r.rolsuper), (2, 'BYPASSRLS', r.rolbypassrls),
                       (3, 'REPLICATION', r.rolreplication), (4, 'CREATEROLE', r.rolcreaterole),
                       (5, 'CREATEDB', r.rolcreatedb)) a(n, attr, has)
 WHERE r.rolname = $1::name AND a.has
UNION ALL
SELECT 'member', g.rolname::text, a.attr
  FROM pg_roles g,
       LATERAL (VALUES (1, 'SUPERUSER', g.rolsuper), (2, 'BYPASSRLS', g.rolbypassrls),
                       (3, 'REPLICATION', g.rolreplication), (4, 'CREATEROLE', g.rolcreaterole),
                       (5, 'CREATEDB', g.rolcreatedb),
                       (6, 'predefined', g.oid < 16384 AND g.rolname ~ '^pg_' AND g.rolname <> 'pg_database_owner')) a(n, attr, has)
 WHERE g.rolname <> $1::name AND a.has AND pg_has_role($1::name, g.oid, 'MEMBER')
 ORDER BY 1 DESC, 3, 2";
/// O8b: the rights of a role (`$1`) that are not role attributes: an entry of `pg_parameter_acl` that the role has
/// directly, through PUBLIC or through any membership (kind `parameter`, the name of the parameter, the privilege and
/// the grantee), and an explicit EXECUTE on a function of `pg_catalog` that is not open to PUBLIC (kind `function`).
/// Such a right lets a role set a parameter that only a superuser sets, or read the files of the server. The function
/// ACLs are per database: the statement runs in the Hune database. The application role runs it at open: the
/// catalogs are public.
pub(super) const ROLE_RIGHTS: &str =
    "SELECT 'parameter'::text AS kind, p.parname::text AS name, a.privilege_type::text AS priv,
       CASE a.grantee WHEN 0 THEN NULL ELSE pg_get_userbyid(a.grantee)::text END AS via
  FROM pg_parameter_acl p, LATERAL aclexplode(p.paracl) a
 WHERE a.grantee = 0 OR pg_has_role($1::name, a.grantee, 'MEMBER')
UNION ALL
SELECT 'function', p.oid::regprocedure::text, a.privilege_type::text, pg_get_userbyid(a.grantee)::text
  FROM pg_proc p, LATERAL aclexplode(p.proacl) a
 WHERE p.pronamespace = 'pg_catalog'::regnamespace AND a.privilege_type = 'EXECUTE' AND a.grantee <> 0
   AND pg_has_role($1::name, a.grantee, 'MEMBER')
   AND NOT EXISTS (SELECT 1 FROM aclexplode(p.proacl) b WHERE b.grantee = 0 AND b.privilege_type = 'EXECUTE')
 ORDER BY 1, 2, 3, 4";
/// O8c: the roles that are members of the application role `$1`, directly. A member gets the rights of the role.
const O8C: &str = "SELECT r.rolname::text
  FROM pg_auth_members m JOIN pg_roles r ON r.oid = m.member
 WHERE m.roleid = (SELECT oid FROM pg_roles WHERE rolname = $1::name)
 ORDER BY 1";
/// O9: the application role, and the two directions of membership.
const O9: &str = "SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1),
       CASE WHEN EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1) THEN pg_has_role(current_user, $1, 'MEMBER') END,
       CASE WHEN EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1) THEN pg_has_role($1, current_user, 'MEMBER') END";
/// O10: owner of the database, and the right CREATE on the database.
const O10: &str =
    "SELECT pg_get_userbyid(d.datdba), d.datdba = (SELECT oid FROM pg_roles WHERE rolname = current_user),
       has_database_privilege(current_user, d.oid, 'CREATE')
  FROM pg_database d WHERE d.datname = current_database()";
/// O11: owner of the schema `public` (the name; the owner role or `pg_database_owner`; the owner role holds the
/// ownership by inheritance; the application role `$1` is a member of the owner of the schema), and the rights of
/// the owner role on it.
const O11: &str = "SELECT pg_get_userbyid(n.nspowner)::text,
       (n.nspowner = r.oid OR n.nspowner = 'pg_database_owner'::regrole),
       pg_has_role(current_user, n.nspowner, 'USAGE'),
       pg_has_role($1::name, n.nspowner, 'MEMBER'),
       has_schema_privilege(current_user, n.oid, 'CREATE'), has_schema_privilege(current_user, n.oid, 'USAGE')
  FROM pg_namespace n, pg_roles r WHERE n.nspname = 'public' AND r.rolname = current_user";
/// The namespaces that are not system schemas.
macro_rules! user_ns {
    () => {
        "n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'"
    };
}

/// O12: the user objects. These are the relations, the functions, the types (not the implicit array types), the
/// schemas, the non-internal triggers, the rules other than `_RETURN`, the policies, the tables with row level
/// security, the event triggers, the publications, the large objects, the foreign data wrappers, servers and user
/// mappings, the casts that a user made, the operators, the operator classes and families, the collations, the
/// conversions, the text search objects, the extended statistics and the extensions that a role other than a
/// superuser or the owner role made. An object that a trusted extension owns (`pg_depend` type `e`) does not count.
const O12: &str = concat!(
    "WITH o AS (
  SELECT 'relation' AS kind, n.nspname::text AS ns, c.relname::text AS name, c.relkind::text AS sub,
         pc.relname::text AS parent, NULL::text AS ident, c.oid AS oid, 'pg_class'::regclass AS cls
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    LEFT JOIN pg_index i ON i.indexrelid = c.oid LEFT JOIN pg_class pc ON pc.oid = i.indrelid
   WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'function', n.nspname::text, p.proname::text, p.prokind::text, NULL, p.oid::regprocedure::text, p.oid, 'pg_proc'::regclass
    FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
   WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'type', n.nspname::text, t.typname::text, t.typtype::text, NULL, NULL, t.oid, 'pg_type'::regclass
    FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace
   WHERE ", user_ns!(), " AND t.typtype <> 'c'
     AND NOT EXISTS (SELECT 1 FROM pg_type e WHERE e.typarray = t.oid)
     AND NOT EXISTS (SELECT 1 FROM pg_range r WHERE r.rngmultitypid = t.oid)
  UNION ALL
  SELECT 'schema', n.nspname::text, n.nspname::text, '', NULL, NULL, n.oid, 'pg_namespace'::regclass
    FROM pg_namespace n
   WHERE n.nspname !~ '^pg_' AND n.nspname NOT IN ('public', 'information_schema')
  UNION ALL
  SELECT 'trigger', n.nspname::text, g.tgname::text, '', c.relname::text, NULL, g.oid, 'pg_trigger'::regclass
    FROM pg_trigger g JOIN pg_class c ON c.oid = g.tgrelid JOIN pg_namespace n ON n.oid = c.relnamespace
   WHERE NOT g.tgisinternal AND ", user_ns!(), "
  UNION ALL
  SELECT 'rule', n.nspname::text, r.rulename::text, '', c.relname::text, NULL, r.oid, 'pg_rewrite'::regclass
    FROM pg_rewrite r JOIN pg_class c ON c.oid = r.ev_class JOIN pg_namespace n ON n.oid = c.relnamespace
   WHERE r.rulename <> '_RETURN' AND ", user_ns!(), "
  UNION ALL
  SELECT 'policy', n.nspname::text, p.polname::text, '', c.relname::text, NULL, p.oid, 'pg_policy'::regclass
    FROM pg_policy p JOIN pg_class c ON c.oid = p.polrelid JOIN pg_namespace n ON n.oid = c.relnamespace
   WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'row security', n.nspname::text, c.relname::text, '', c.relname::text, NULL, c.oid, 'pg_class'::regclass
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
   WHERE (c.relrowsecurity OR c.relforcerowsecurity) AND ", user_ns!(), "
  UNION ALL
  SELECT 'event trigger', e.evtname::text, e.evtname::text, '', NULL, NULL, e.oid, 'pg_event_trigger'::regclass
    FROM pg_event_trigger e
  UNION ALL
  SELECT 'publication', p.pubname::text, p.pubname::text, '', NULL, NULL, p.oid, 'pg_publication'::regclass
    FROM pg_publication p
  UNION ALL
  SELECT 'large object', m.oid::text, m.oid::text, '', NULL, pg_get_userbyid(m.lomowner)::text, m.oid, 'pg_largeobject_metadata'::regclass
    FROM pg_largeobject_metadata m
  UNION ALL
  SELECT 'foreign data wrapper', w.fdwname::text, w.fdwname::text, '', NULL, NULL, w.oid, 'pg_foreign_data_wrapper'::regclass
    FROM pg_foreign_data_wrapper w
  UNION ALL
  SELECT 'foreign server', s.srvname::text, s.srvname::text, '', NULL, NULL, s.oid, 'pg_foreign_server'::regclass
    FROM pg_foreign_server s
  UNION ALL
  SELECT 'user mapping', u.usename::text || ' on ' || u.srvname::text, u.usename::text || ' on ' || u.srvname::text,
         '', NULL, NULL, u.umid, 'pg_user_mapping'::regclass
    FROM pg_user_mappings u
  UNION ALL
  SELECT 'cast', format_type(c.castsource, NULL) || ' as ' || format_type(c.casttarget, NULL),
         format_type(c.castsource, NULL) || ' as ' || format_type(c.casttarget, NULL), '', NULL, NULL, c.oid, 'pg_cast'::regclass
    FROM pg_cast c WHERE c.oid >= 16384
  UNION ALL
  SELECT 'operator', n.nspname::text, o.oprname::text, '', NULL, NULL, o.oid, 'pg_operator'::regclass
    FROM pg_operator o JOIN pg_namespace n ON n.oid = o.oprnamespace WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'operator class', n.nspname::text, k.opcname::text, '', NULL, NULL, k.oid, 'pg_opclass'::regclass
    FROM pg_opclass k JOIN pg_namespace n ON n.oid = k.opcnamespace WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'operator family', n.nspname::text, f.opfname::text, '', NULL, NULL, f.oid, 'pg_opfamily'::regclass
    FROM pg_opfamily f JOIN pg_namespace n ON n.oid = f.opfnamespace WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'collation', n.nspname::text, k.collname::text, '', NULL, NULL, k.oid, 'pg_collation'::regclass
    FROM pg_collation k JOIN pg_namespace n ON n.oid = k.collnamespace WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'conversion', n.nspname::text, k.conname::text, '', NULL, NULL, k.oid, 'pg_conversion'::regclass
    FROM pg_conversion k JOIN pg_namespace n ON n.oid = k.connamespace WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'text search configuration', n.nspname::text, k.cfgname::text, '', NULL, NULL, k.oid, 'pg_ts_config'::regclass
    FROM pg_ts_config k JOIN pg_namespace n ON n.oid = k.cfgnamespace WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'text search dictionary', n.nspname::text, k.dictname::text, '', NULL, NULL, k.oid, 'pg_ts_dict'::regclass
    FROM pg_ts_dict k JOIN pg_namespace n ON n.oid = k.dictnamespace WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'text search parser', n.nspname::text, k.prsname::text, '', NULL, NULL, k.oid, 'pg_ts_parser'::regclass
    FROM pg_ts_parser k JOIN pg_namespace n ON n.oid = k.prsnamespace WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'text search template', n.nspname::text, k.tmplname::text, '', NULL, NULL, k.oid, 'pg_ts_template'::regclass
    FROM pg_ts_template k JOIN pg_namespace n ON n.oid = k.tmplnamespace WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'statistics', n.nspname::text, k.stxname::text, '', NULL, NULL, k.oid, 'pg_statistic_ext'::regclass
    FROM pg_statistic_ext k JOIN pg_namespace n ON n.oid = k.stxnamespace WHERE ", user_ns!(), "
  UNION ALL
  SELECT 'extension', x.extname::text, x.extname::text, '', NULL, NULL, x.oid, 'pg_extension'::regclass
    FROM pg_extension x JOIN pg_roles r ON r.oid = x.extowner WHERE NOT r.rolsuper AND r.rolname <> current_user)
SELECT kind, ns, name, sub, parent, ident FROM o
 WHERE NOT EXISTS (SELECT 1 FROM pg_depend d JOIN pg_extension x ON x.oid = d.refobjid AND d.refclassid = 'pg_extension'::regclass
                     JOIN pg_roles r ON r.oid = x.extowner
                    WHERE d.classid = o.cls AND d.objid = o.oid AND d.deptype = 'e' AND (r.rolsuper OR r.rolname = current_user))
 ORDER BY kind, ns, name"
);
/// O13: the expected tables that the owner role does not own.
const O13: &str = "SELECT c.relname::text, pg_get_userbyid(c.relowner)
  FROM pg_class c
 WHERE c.relnamespace = 'public'::regnamespace AND c.relname = ANY($1::text[])
   AND c.relowner <> (SELECT oid FROM pg_roles WHERE rolname = current_user)
 ORDER BY c.relname";
/// O14: the version row, written after an empty database.
const O14: &str = "INSERT INTO public.hune_schema (id, version, updated_at, min_reader) VALUES (true, $1, now(), $2)";
/// O15: the version row, written after the steps.
const O15: &str = "UPDATE public.hune_schema SET version = $1, min_reader = $2, updated_at = now() WHERE id";
/// O16: the name of the owner role.
const O16: &str = "SELECT current_user::text";
/// O17: the ACL entries of the schema `public`, of the database, of the relations, of the columns and of the
/// functions, for each grantee that is neither the owner of the object nor the owner role. The names are plain:
/// the caller quotes them. `by_owner` tells that the owner of the object gave the right.
const O17: &str = "WITH me AS (SELECT oid FROM pg_roles WHERE rolname = current_user),
 e AS (
  SELECT 'SCHEMA' AS kind, n.nspname::text AS name, NULL::text AS col, a.grantee, a.privilege_type AS priv,
         a.is_grantable AS grantable, a.grantor = n.nspowner AS by_owner
    FROM pg_namespace n, LATERAL aclexplode(COALESCE(n.nspacl, acldefault('n', n.nspowner))) a
   WHERE n.nspname = 'public' AND a.grantee <> n.nspowner
  UNION ALL
  SELECT 'DATABASE', d.datname::text, NULL, a.grantee, a.privilege_type, a.is_grantable, a.grantor = d.datdba
    FROM pg_database d, me, LATERAL aclexplode(COALESCE(d.datacl, acldefault('d', d.datdba))) a
   WHERE d.datname = current_database() AND d.datdba = me.oid AND a.grantee <> d.datdba
  UNION ALL
  SELECT CASE c.relkind WHEN 'S' THEN 'SEQUENCE' ELSE 'TABLE' END, c.relname::text, NULL, a.grantee, a.privilege_type,
         a.is_grantable, a.grantor = c.relowner
    FROM pg_class c, me,
         LATERAL aclexplode(COALESCE(c.relacl, acldefault((CASE c.relkind WHEN 'S' THEN 's' ELSE 'r' END)::\"char\", c.relowner))) a
   WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
     AND c.relowner = me.oid AND a.grantee <> c.relowner
     AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'e')
  UNION ALL
  SELECT 'TABLE', c.relname::text, t.attname::text, a.grantee, a.privilege_type, a.is_grantable, a.grantor = c.relowner
    FROM pg_class c, me, pg_attribute t, LATERAL aclexplode(t.attacl) a
   WHERE t.attrelid = c.oid AND t.attacl IS NOT NULL AND NOT t.attisdropped
     AND c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
     AND c.relowner = me.oid AND a.grantee <> c.relowner
     AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'e')
  UNION ALL
  SELECT 'FUNCTION', p.oid::regprocedure::text, NULL, a.grantee, a.privilege_type, a.is_grantable, a.grantor = p.proowner
    FROM pg_proc p, me, LATERAL aclexplode(COALESCE(p.proacl, acldefault('f', p.proowner))) a
   WHERE p.pronamespace = 'public'::regnamespace AND p.prokind IN ('f', 'p', 'a', 'w')
     AND p.proowner = me.oid AND a.grantee <> p.proowner
     AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_proc'::regclass AND d.objid = p.oid AND d.deptype = 'e'))
SELECT e.kind, e.name, e.col, CASE e.grantee WHEN 0 THEN NULL ELSE pg_get_userbyid(e.grantee)::text END, e.priv,
       e.grantable, e.by_owner
  FROM e, me WHERE e.grantee <> me.oid
 ORDER BY 1, 2, 3, 4, 5";
/// O18: the default privileges of the owner role in the schema `public`.
const O18: &str = "SELECT d.defaclobjtype::text, CASE a.grantee WHEN 0 THEN NULL ELSE pg_get_userbyid(a.grantee) END
  FROM pg_default_acl d, LATERAL aclexplode(d.defaclacl) a
 WHERE d.defaclrole = (SELECT oid FROM pg_roles WHERE rolname = current_user)
   AND d.defaclnamespace = 'public'::regnamespace AND a.grantee <> d.defaclrole";
/// O19: the fingerprint of the table `$1` of the schema `public`: one text for the table itself (persistence, access
/// method, storage options and replica identity), and one text for each column (with its collation and its storage),
/// each constraint (not the not-null constraints that PostgreSQL 18 stores) and each index. A not-null constraint that
/// PostgreSQL 18 holds as not validated shows as `notnull=unvalidated`: every other state of a column shows the same
/// text on PostgreSQL 15 and 18.
const O19: &str = "SELECT x FROM pg_class t, LATERAL (
  SELECT 'table persistence=' || t.relpersistence::text || ' am=' || COALESCE(am.amname::text, '-')
         || ' reloptions=' || COALESCE(array_to_string(t.reloptions, ','), '-')
         || ' replident=' || t.relreplident::text AS x
    FROM (VALUES (1)) one LEFT JOIN pg_am am ON am.oid = t.relam
  UNION ALL
  SELECT 'column ' || a.attname || ' ' || format_type(a.atttypid, a.atttypmod) || ' notnull='
         || CASE WHEN NOT a.attnotnull THEN 'false'
                 WHEN EXISTS (SELECT 1 FROM pg_constraint k
                               WHERE k.conrelid = a.attrelid AND k.contype = 'n' AND NOT k.convalidated
                                 AND a.attnum = ANY (k.conkey)) THEN 'unvalidated'
                 ELSE 'true' END
         || ' default=' || COALESCE(pg_get_expr(d.adbin, d.adrelid), '-')
         || CASE WHEN a.attidentity <> '' THEN ' identity=' || a.attidentity::text ELSE '' END
         || CASE WHEN a.attgenerated <> '' THEN ' generated=' || a.attgenerated::text ELSE '' END
         || ' collation=' || COALESCE(co.collnamespace::regnamespace::text || '.' || co.collname::text, '-')
         || ' storage=' || a.attstorage::text AS x
    FROM pg_attribute a LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
    LEFT JOIN pg_collation co ON co.oid = a.attcollation
   WHERE a.attrelid = t.oid AND a.attnum > 0 AND NOT a.attisdropped
  UNION ALL
  SELECT 'constraint ' || c.conname || ' ' || pg_get_constraintdef(c.oid)
    FROM pg_constraint c WHERE c.conrelid = t.oid AND c.contype <> 'n'
  UNION ALL
  SELECT 'index ' || i.relname || ' ' || pg_get_indexdef(x.indexrelid)
    FROM pg_index x JOIN pg_class i ON i.oid = x.indexrelid WHERE x.indrelid = t.oid) f
 WHERE t.relnamespace = 'public'::regnamespace AND t.relkind = 'r' AND t.relname = $1::name";
/// O20: the session that holds the advisory lock `$1` in this database: its pid and its role. Only these two facts are read.
const O20: &str = "SELECT l.pid, a.usename::text
  FROM pg_locks l JOIN pg_stat_activity a ON a.pid = l.pid
 WHERE l.locktype = 'advisory' AND l.granted AND l.objsubid = 1 AND l.pid <> pg_backend_pid()
   AND l.database = (SELECT oid FROM pg_database WHERE datname = current_database())
   AND l.classid = (($1::bigint >> 32) & 4294967295)::oid AND l.objid = ($1::bigint & 4294967295)::oid
 ORDER BY l.pid LIMIT 1";
/// O21: the Hune tables `$1` that exist in the schema `public`: name, relation kind, and whether the owner role owns
/// the relation. The read goes through the catalog, so it needs no USAGE on the schema `public`.
const O21: &str = "SELECT c.relname::text, c.relkind::text,
       c.relowner = (SELECT oid FROM pg_roles WHERE rolname = current_user)
  FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname = 'public' AND c.relname = ANY($1::text[])
 ORDER BY c.relname";
/// O22: the owner of the database, whether the owner role is that owner, and whether the owner role has USAGE on the
/// schema `public` (false when the schema does not exist).
const O22: &str =
    "SELECT pg_get_userbyid(d.datdba)::text, d.datdba = (SELECT oid FROM pg_roles WHERE rolname = current_user),
       COALESCE(has_schema_privilege(current_user, to_regnamespace('public'), 'USAGE'), false)
  FROM pg_database d WHERE d.datname = current_database()";

/// Where a failure happened. It decides the class of a statement timeout.
#[derive(Clone, Copy)]
enum Phase {
    Read,
    Lock,
    Check,
    Step(i32),
    Grants,
}

/// Quotes an identifier for a statement.
fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Replaces each unsafe character of a text from the database by its code, for example `\u{1b}`.
fn escape(text: &str) -> String {
    conn::escape(text)
}

/// Renders a name from the database for a message with the rule of `quote_ident`: a simple lowercase name stays
/// as it is, any other name is in double quotes with each double quote doubled. No unsafe character stays.
fn show_name(name: &str) -> String {
    let mut chars = name.chars();
    let simple = chars.next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '$');
    if simple { name.to_owned() } else { escape(&quote_ident(name)) }
}

fn ms_text(d: Duration) -> String {
    if d.subsec_millis() == 0 { format!("{} s", d.as_secs()) } else { format!("{} ms", d.as_millis()) }
}

/// Maps the error of a connection attempt.
fn connect_error(e: &tokio_postgres::Error, app: &PgOptions, owner: &PgOwnerOptions) -> SchemaError {
    let text = format!("cannot connect to {}:{} as {}: {}", owner.host, owner.port, owner.user, describe(e));
    let sqlstate = e.code().map(|c| c.code().to_owned());
    if conn::is_channel_binding_failure(e) {
        return SchemaError::refused(
            KEY_OWNER_HOST,
            format!(
                "{KEY_OWNER_HOST} = {host}: the server at {host}:{} did not use channel binding for the owner role {}; \
                 the owner connection must reach PostgreSQL directly and not a pooler, the server must offer SCRAM-SHA-256 \
                 with channel binding (SCRAM-SHA-256-PLUS) over TLS, so the method of pg_hba.conf for the owner role must \
                 be scram-sha-256 and not password, md5 or trust, and the certificate of the server (the CA is {KEY_TLS}) \
                 must have a signature algorithm with a channel binding digest: RSA with SHA-1, SHA-256, SHA-384 or \
                 SHA-512, or ECDSA with SHA-256 or SHA-384, and not Ed25519, RSA-PSS or ECDSA with SHA-512: {text}",
                owner.port,
                owner.user,
                host = owner.host,
            ),
        );
    }
    match conn::classify_connect(e) {
        super::PgOpenErrorKind::Permanent => {
            let code = sqlstate.as_deref().unwrap_or("");
            let (key, reason) = if code == "42501" {
                (
                    KEY_OWNER,
                    format!(
                        "{KEY_OWNER} = {}: the owner role lacks CONNECT on the database {}: {text}",
                        owner.user, app.database
                    ),
                )
            } else if code == "3D000" {
                (KEY_DATABASE, format!("{}: the database {} does not exist: {text}", KEY_DATABASE, app.database))
            } else if code.starts_with("28") {
                (KEY_OWNER, format!("{KEY_OWNER}: the server refused the owner role: {text}"))
            } else {
                (KEY_TLS, format!("{KEY_TLS}: the certificate check failed: {text}"))
            };
            SchemaError { kind: SchemaErrorKind::Refused, key, message: reason, sqlstate }
        }
        _ => SchemaError::temporary(KEY_OWNER_HOST, format!("storage.postgres.owner: {text}"), sqlstate),
    }
}

/// Maps the error of a statement.
fn db_error(e: &tokio_postgres::Error, phase: Phase, owner: &PgOwnerOptions) -> SchemaError {
    let sqlstate = e.code().map(|c| c.code().to_owned());
    let code = sqlstate.as_deref().unwrap_or("");
    let text = describe(e);
    let waits = matches!(phase, Phase::Lock | Phase::Read);
    if conn::is_broken(e)
        || matches!(code, "55P03" | "40P01" | "40001" | "25P03" | "25P04")
        || (code == "57014" && waits)
    {
        let reason = match code {
            "55P03" => format!(
                "storage.postgres.schema_lock_timeout: a lock of the schema work is not free after {}: {text}",
                ms_text(owner.lock_timeout)
            ),
            "40P01" | "40001" => format!("storage.postgres.owner: the schema work lost a lock conflict: {text}"),
            _ => format!("storage.postgres.owner: the owner session failed: {text}"),
        };
        let key =
            if code == "55P03" || code == "57014" { "storage.postgres.schema_lock_timeout" } else { KEY_OWNER_HOST };
        return SchemaError::temporary(key, reason, sqlstate);
    }
    if code == "57014" {
        let what = match phase {
            Phase::Step(k) => format!("the step {k}"),
            Phase::Grants => "the grants".to_owned(),
            _ => "a statement of the schema work".to_owned(),
        };
        return SchemaError {
            kind: SchemaErrorKind::Refused,
            key: KEY_OWNER_TIMEOUT,
            message: format!(
                "{KEY_OWNER_TIMEOUT} = {}: {what} exceeded the limit: {text}",
                ms_text(owner.statement_timeout)
            ),
            sqlstate,
        };
    }
    let (key, what) = match (code, phase) {
        ("42501", _) => (KEY_OWNER, "the owner role lacks a right".to_owned()),
        (_, Phase::Step(k)) => (KEY_DATABASE, format!("the step {k} failed and the transaction rolled back")),
        (_, Phase::Grants) => (KEY_DATABASE, "the grants failed and the transaction rolled back".to_owned()),
        _ => (KEY_DATABASE, "a statement of the schema work failed".to_owned()),
    };
    SchemaError { kind: SchemaErrorKind::Refused, key, message: format!("{key}: {what}: {text}"), sqlstate }
}

fn internal(what: &str, e: &tokio_postgres::Error) -> SchemaError {
    SchemaError::refused(
        KEY_DATABASE,
        format!("{KEY_DATABASE}: the answer of the server to {what} is not readable: {e}"),
    )
}

/// The state of the table `hune_schema`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stored {
    /// No relation `public.hune_schema`.
    NoTable,
    /// The relation is not a table.
    NotATable(String),
    /// The table has no row.
    NoRow,
    /// The version row.
    Row {
        /// N.
        version: i32,
        /// K, null for a row of a schema below 3.
        min_reader: Option<i32>,
        /// The table has the column `min_reader`.
        has_column: bool,
    },
}

/// Reads the version row. A relation `public.hune_schema` that another role owns is refused before the read of the row:
/// a policy, a column expression or a trigger of that role would run as the owner role.
async fn read_stored(c: &Client, phase: Phase, owner: &PgOwnerOptions) -> Result<Stored, SchemaError> {
    let map = |e: tokio_postgres::Error| db_error(&e, phase, owner);
    let Some(row) = c.query_opt(O3, &[]).await.map_err(map)? else { return Ok(Stored::NoTable) };
    let kind: String = row.try_get(0).map_err(|e| internal("O3", &e))?;
    let has_column: bool = row.try_get(1).map_err(|e| internal("O3", &e))?;
    let mine: bool = row.try_get(2).map_err(|e| internal("O3", &e))?;
    if !mine {
        let by: String = row.try_get(3).map_err(|e| internal("O3", &e))?;
        return Err(not_owned(owner, &[format!("public.hune_schema (owner {})", show_name(&by))]));
    }
    if kind != "r" {
        return Ok(Stored::NotATable(kind));
    }
    let row =
        if has_column { c.query_opt(O4B, &[]).await.map_err(map)? } else { c.query_opt(O4, &[]).await.map_err(map)? };
    let Some(row) = row else { return Ok(Stored::NoRow) };
    let version: i32 = row.try_get(0).map_err(|e| internal("O4", &e))?;
    let min_reader: Option<i32> = if has_column { row.try_get(1).map_err(|e| internal("O4", &e))? } else { None };
    Ok(Stored::Row { version, min_reader, has_column })
}

/// A user object of the database.
#[derive(Debug, Clone)]
struct Found {
    kind: String,
    ns: String,
    name: String,
    sub: String,
    parent: Option<String>,
    /// For a function: its signature as the server writes it. For a large object: the name of its owner.
    ident: Option<String>,
}

impl Found {
    /// The text for a message. Each name is quoted when needed and holds no control character.
    fn label(&self) -> String {
        let name = show_name(&self.name);
        match (self.kind.as_str(), &self.parent) {
            ("trigger" | "rule" | "policy", Some(parent)) => {
                format!("{} {name} on {}.{}", self.kind, show_name(&self.ns), show_name(parent))
            }
            ("row security", _) => format!("row security of {}.{name}", show_name(&self.ns)),
            ("large object", _) => match &self.ident {
                Some(by) => format!("large object {} (owner {})", escape(&self.name), show_name(by)),
                None => format!("large object {}", escape(&self.name)),
            },
            _ if self.ns == self.name => format!("{} {name}", self.kind),
            _ => format!("{} {}.{name}", self.kind, show_name(&self.ns)),
        }
    }

    /// Tells if the object is a trigger, a rule, a policy or a row security flag of a table in `tables`.
    fn is_on_table_of(&self, tables: &[&str]) -> bool {
        matches!(self.kind.as_str(), "trigger" | "rule" | "policy" | "row security")
            && self.ns == "public"
            && self.parent.as_deref().is_some_and(|p| tables.contains(&p))
    }
}

async fn user_objects(c: &Client, owner: &PgOwnerOptions) -> Result<Vec<Found>, SchemaError> {
    let rows = c.query(O12, &[]).await.map_err(|e| db_error(&e, Phase::Check, owner))?;
    let mut found = rows
        .iter()
        .map(|r| {
            let g = |i: usize| r.try_get::<_, String>(i).map_err(|e| internal("O12", &e));
            Ok(Found {
                kind: g(0)?,
                ns: g(1)?,
                name: g(2)?,
                sub: g(3)?,
                parent: r.try_get(4).map_err(|e| internal("O12", &e))?,
                ident: r.try_get(5).map_err(|e| internal("O12", &e))?,
            })
        })
        .collect::<Result<Vec<Found>, SchemaError>>()?;
    // An extension of an untrusted role comes first: it is the cause of the objects that follow.
    found.sort_by_key(|f| f.kind != "extension");
    Ok(found)
}

fn list_names(items: &[String]) -> String {
    let shown: Vec<&str> = items.iter().take(5).map(String::as_str).collect();
    let more = items.len().saturating_sub(5);
    if more > 0 { format!("{} and {more} more", shown.join(", ")) } else { shown.join(", ") }
}

/// A schema that the work never repairs.
fn partial(database: &str, reason: &str) -> SchemaError {
    SchemaError::refused(
        KEY_DATABASE,
        format!(
            "{KEY_DATABASE} = {database}: the database holds a partial Hune schema: {reason}; Hune never repairs a schema"
        ),
    )
}

/// The refusal for a database that has no Hune schema and is not empty.
fn not_empty(database: &str, found: &[Found]) -> SchemaError {
    let hune: Vec<String> = found
        .iter()
        .filter(|f| f.kind == "relation" && f.ns == "public" && f.sub != "i" && f.name.starts_with("hune_"))
        .map(|f| format!("public.{}", show_name(&f.name)))
        .collect();
    if !hune.is_empty() {
        return partial(database, &format!("the table hune_schema does not exist but {} does", list_names(&hune)));
    }
    let labels: Vec<String> = found.iter().map(Found::label).collect();
    SchemaError::refused(
        KEY_DATABASE,
        format!(
            "{KEY_DATABASE} = {database}: the database has no Hune schema and holds other objects: {}; Hune makes its schema only in an empty database",
            list_names(&labels)
        ),
    )
}

/// Checks that the objects of the database are the tables of schema `version`, their indexes and its
/// functions. With `exact` false, other objects are allowed (a newer binary made them), except a trigger, a
/// rule, a policy or a row security flag on a Hune table.
fn check_objects(
    plan: &SchemaPlan,
    version: i32,
    found: &[Found],
    database: &str,
    exact: bool,
) -> Result<(), SchemaError> {
    let want = plan.tables_at(version);
    let names: Vec<&str> = want.iter().map(|t| t.name.as_str()).collect();
    let missing: Vec<String> = want
        .iter()
        .filter(|t| !found.iter().any(|f| f.kind == "relation" && f.ns == "public" && f.sub == "r" && f.name == t.name))
        .map(|t| t.name.clone())
        .collect();
    if !missing.is_empty() {
        return Err(partial(database, &format!("the table {} of schema {version} is missing", list_names(&missing))));
    }
    let functions = plan.functions_at(version);
    let is_function = |f: &Found, w: &SchemaFunction| {
        f.kind == "function" && f.ns == "public" && f.ident.as_deref() == Some(w.signature.as_str())
    };
    let lost: Vec<String> =
        functions.iter().filter(|w| !found.iter().any(|f| is_function(f, w))).map(|w| escape(&w.signature)).collect();
    if !lost.is_empty() {
        return Err(partial(database, &format!("the function {} of schema {version} is missing", list_names(&lost))));
    }
    let foreign: Vec<String> = found
        .iter()
        .filter(|f| {
            if !exact {
                return f.is_on_table_of(&names);
            }
            let table = f.kind == "relation" && f.ns == "public" && f.sub == "r" && names.contains(&f.name.as_str());
            let index = f.kind == "relation"
                && f.ns == "public"
                && f.sub == "i"
                && f.parent.as_deref().is_some_and(|p| names.contains(&p));
            let function = functions.iter().any(|w| is_function(f, w));
            !(table || index || function)
        })
        .map(Found::label)
        .collect();
    if foreign.is_empty() {
        return Ok(());
    }
    Err(SchemaError::refused(
        KEY_DATABASE,
        format!(
            "{KEY_DATABASE} = {database}: the database holds objects that schema {version} does not have: {}; Hune never removes them",
            list_names(&foreign)
        ),
    ))
}

/// Reads the fingerprint of a table of the schema `public` (statement O19). The session must have the search path
/// `pg_catalog, pg_temp`, so that the definitions name the schema of each table.
#[doc(hidden)]
pub async fn read_fingerprint(c: &Client, table: &str) -> Result<BTreeSet<String>, tokio_postgres::Error> {
    let rows = c.query(O19, &[&table]).await?;
    Ok(rows.iter().map(|r| r.get::<_, String>(0)).collect())
}

/// Checks the fingerprint of each table of schema `version`. An older or the same schema must match exactly. With
/// `exact` false (a newer schema made by a newer binary) each line of the fingerprint must be present.
async fn check_fingerprints(
    c: &Client,
    plan: &SchemaPlan,
    version: i32,
    database: &str,
    exact: bool,
    owner: &PgOwnerOptions,
) -> Result<(), SchemaError> {
    for table in plan.tables_at(version) {
        let Some(fp) = plan.fingerprint_at(&table.name, version) else { continue };
        let want = fingerprint::lines(&fp.lines);
        let have = read_fingerprint(c, &table.name).await.map_err(|e| db_error(&e, Phase::Check, owner))?;
        let absent: Vec<String> = want.difference(&have).map(|l| escape(l)).take(3).collect();
        let extra: Vec<String> =
            if exact { have.difference(&want).map(|l| escape(l)).take(3).collect() } else { Vec::new() };
        if absent.is_empty() && extra.is_empty() {
            continue;
        }
        let mut what = Vec::new();
        if !absent.is_empty() {
            what.push(format!("missing: {}", list_names(&absent)));
        }
        if !extra.is_empty() {
            what.push(format!("not in schema {version}: {}", list_names(&extra)));
        }
        return Err(partial(
            database,
            &format!(
                "the table public.{} does not match schema {version} ({})",
                show_name(&table.name),
                what.join("; ")
            ),
        ));
    }
    Ok(())
}

/// The shape of the Hune objects: the objects of schema `version` (and no other when `exact`), the owner of
/// each table, and the fingerprint of each table.
async fn check_schema_objects(
    c: &Client,
    plan: &SchemaPlan,
    version: i32,
    found: &[Found],
    database: &str,
    exact: bool,
    owner: &PgOwnerOptions,
) -> Result<(), SchemaError> {
    check_objects(plan, version, found, database, exact)?;
    check_owned(c, plan, version, owner).await?;
    check_fingerprints(c, plan, version, database, exact, owner).await
}

/// The text of the first power of a role and the rule that it breaks, from the rows of [`ROLE_POWERS`]. `None` when
/// the role has no power.
pub(super) fn first_power(rows: &[Row]) -> Option<(String, &'static str)> {
    let rank = |attr: &str| {
        ["SUPERUSER", "BYPASSRLS", "REPLICATION", "CREATEROLE", "CREATEDB", "predefined"]
            .iter()
            .position(|a| *a == attr)
            .unwrap_or(9)
    };
    let mut list: Vec<(bool, usize, String, String)> = rows
        .iter()
        .filter_map(|r| {
            let own = r.try_get::<_, String>(0).ok()? == "own";
            let attr: String = r.try_get(2).ok()?;
            Some((!own, rank(&attr), r.try_get::<_, String>(1).ok()?, attr))
        })
        .collect();
    list.sort();
    let (member, _, via, attr) = list.into_iter().next()?;
    Some(match (member, attr.as_str()) {
        (false, "SUPERUSER") => ("is a superuser".to_owned(), "must not be a superuser"),
        (false, a) => (format!("has {a}"), "must not have it"),
        (true, "predefined") => (
            format!("is a member of the predefined role {}", show_name(&via)),
            "must not be a member of a predefined role",
        ),
        (true, a) => (
            format!("is a member of the role {}, which has {a}", show_name(&via)),
            "must not be a member of such a role",
        ),
    })
}

/// The text of the first right of a role that is not a role attribute, from the rows of [`ROLE_RIGHTS`], and the rule
/// that it breaks. `user` is the role that the rows describe. `None` when the role has no such right.
pub(super) fn first_right(rows: &[Row], user: &str) -> Option<(String, &'static str)> {
    let row = rows.first()?;
    let kind: String = row.try_get(0).ok()?;
    let name: String = row.try_get(1).ok()?;
    let privilege: String = row.try_get(2).ok()?;
    let via: Option<String> = row.try_get(3).ok()?;
    let text = if kind == "parameter" {
        let through = match via.as_deref() {
            Some(g) if g == user => String::new(),
            Some(g) => format!(", through the role {}", show_name(g)),
            None => ", through PUBLIC".to_owned(),
        };
        format!("has {privilege} on the parameter {}{through}", show_name(&name))
    } else {
        let through = match via.as_deref() {
            Some(g) if g != user => format!(", through the role {}", show_name(g)),
            _ => String::new(),
        };
        format!("has {privilege} on the function pg_catalog.{}{through}", escape(&name))
    };
    Some((text, "must not have it"))
}

/// Whether the rows of [`ROLE_POWERS`] show that the role itself is a superuser. A superuser has every right, so the
/// other power checks have no meaning for it (5.25, item 1).
pub(super) fn is_superuser(rows: &[Row]) -> bool {
    rows.iter().any(|r| {
        r.try_get::<_, String>(0).is_ok_and(|k| k == "own") && r.try_get::<_, String>(2).is_ok_and(|a| a == "SUPERUSER")
    })
}

/// The refusal of a role that has a power: the role, the key and the attribute. A superuser passes. The result is
/// `true` for a superuser.
async fn check_powers(
    c: &Client,
    who: &str,
    key: &'static str,
    user: &str,
    owner: &PgOwnerOptions,
) -> Result<bool, SchemaError> {
    let rows = c.query(ROLE_POWERS, &[&user]).await.map_err(|e| db_error(&e, Phase::Check, owner))?;
    if is_superuser(&rows) {
        return Ok(true);
    }
    if let Some((text, rule)) = first_power(&rows) {
        return Err(SchemaError::refused(key, format!("{key} = {user}: the {who} role {text}; the {who} role {rule}")));
    }
    let rows = c.query(ROLE_RIGHTS, &[&user]).await.map_err(|e| db_error(&e, Phase::Check, owner))?;
    match first_right(&rows, user) {
        Some((text, rule)) => {
            Err(SchemaError::refused(key, format!("{key} = {user}: the {who} role {text}; the {who} role {rule}")))
        }
        None => Ok(false),
    }
}

/// The role checks of step 6 of the start sequence. The powers of the owner role are checked in `lock_schema`.
async fn check_roles(c: &Client, app: &PgOptions, owner: &PgOwnerOptions) -> Result<(), SchemaError> {
    let map = |e: tokio_postgres::Error| db_error(&e, Phase::Check, owner);
    // One role can be both roles (5.25, item 2): no check of the membership between the two roles applies to it.
    let same = owner.user == app.user;
    let row = c.query_one(O9, &[&app.user]).await.map_err(map)?;
    let exists: bool = row.try_get(0).map_err(|e| internal("O9", &e))?;
    if !exists {
        return Err(SchemaError::refused(
            KEY_APP,
            format!(
                "{KEY_APP} = {}: the application role does not exist; the platform must make it before the start",
                app.user
            ),
        ));
    }
    let su_app = check_powers(c, "application", KEY_APP, &app.user, owner).await?;
    // `pg_has_role` is true for a superuser and any role, and for a role and itself. With one superuser, or with one
    // role for both, the membership between the two roles has no meaning: the superuser has the rights of the other
    // role anyway, and the one role is the owner.
    let su_owner =
        is_superuser(&c.query(ROLE_POWERS, &[&owner.user]).await.map_err(|e| db_error(&e, Phase::Check, owner))?);
    let skip_membership = su_app || su_owner || same;
    let owner_in_app: Option<bool> = row.try_get(1).map_err(|e| internal("O9", &e))?;
    let app_in_owner: Option<bool> = row.try_get(2).map_err(|e| internal("O9", &e))?;
    if owner_in_app == Some(true) && !skip_membership {
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!(
                "{KEY_OWNER} = {}: the owner role is a member of the application role {}; the two roles must be separate",
                owner.user, app.user
            ),
        ));
    }
    if app_in_owner == Some(true) && !skip_membership {
        return Err(SchemaError::refused(
            KEY_APP,
            format!(
                "{KEY_APP} = {}: the application role is a member of the owner role {}; the two roles must be separate",
                app.user, owner.user
            ),
        ));
    }
    let members = c.query(O8C, &[&app.user]).await.map_err(map)?;
    if !members.is_empty() {
        let names: Vec<String> = members
            .iter()
            .map(|r| r.try_get::<_, String>(0).map(|n| show_name(&n)).map_err(|e| internal("O8c", &e)))
            .collect::<Result<_, _>>()?;
        return Err(SchemaError::refused(
            KEY_APP,
            format!(
                "{KEY_APP} = {}: the role {} is a member of the application role; a member gets the rights of the application role; no role may be a member of it",
                app.user,
                list_names(&names)
            ),
        ));
    }
    let row = c.query_one(O10, &[]).await.map_err(map)?;
    let dba: String = row.try_get(0).map_err(|e| internal("O10", &e))?;
    let owns: bool = row.try_get(1).map_err(|e| internal("O10", &e))?;
    let create_db: bool = row.try_get(2).map_err(|e| internal("O10", &e))?;
    if !owns {
        return Err(not_database_owner(owner, &app.database, &dba));
    }
    if !create_db {
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!("{KEY_OWNER} = {}: the owner role lacks CREATE on the database {}", owner.user, app.database),
        ));
    }
    let Some(row) = c.query_opt(O11, &[&app.user]).await.map_err(map)? else {
        return Err(SchemaError::refused(
            KEY_DATABASE,
            format!("{KEY_DATABASE} = {}: the schema public does not exist", app.database),
        ));
    };
    let schema_owner: String = row.try_get(0).map_err(|e| internal("O11", &e))?;
    let allowed: bool = row.try_get(1).map_err(|e| internal("O11", &e))?;
    let inherits: bool = row.try_get(2).map_err(|e| internal("O11", &e))?;
    let app_member: bool = row.try_get(3).map_err(|e| internal("O11", &e))?;
    let create_schema: bool = row.try_get(4).map_err(|e| internal("O11", &e))?;
    if !allowed || !inherits {
        let who = show_name(&schema_owner);
        let reason = if allowed {
            "the owner role holds the ownership without INHERIT"
        } else {
            "the owner of the schema public must be the owner role or pg_database_owner"
        };
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!(
                "{KEY_OWNER} = {}: the owner role lacks ownership of the schema public; its owner is {who}; {reason}",
                owner.user
            ),
        ));
    }
    if app_member && !su_app && !same {
        return Err(SchemaError::refused(
            KEY_APP,
            format!(
                "{KEY_APP} = {}: the application role is a member of {}, the owner of the schema public; it must not be a member",
                app.user,
                show_name(&schema_owner)
            ),
        ));
    }
    if !create_schema {
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!("{KEY_OWNER} = {}: the owner role lacks CREATE on schema public", owner.user),
        ));
    }
    Ok(())
}

/// Checks that the owner role owns each table that the schema `version` has.
async fn check_owned(c: &Client, plan: &SchemaPlan, version: i32, owner: &PgOwnerOptions) -> Result<(), SchemaError> {
    let names: Vec<String> = plan.tables_at(version).iter().map(|t| t.name.clone()).collect();
    let rows = c.query(O13, &[&names]).await.map_err(|e| db_error(&e, Phase::Check, owner))?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut items = Vec::new();
    for r in &rows {
        let table: String = r.try_get(0).map_err(|e| internal("O13", &e))?;
        let by: String = r.try_get(1).map_err(|e| internal("O13", &e))?;
        items.push(format!("public.{} (owner {})", show_name(&table), show_name(&by)));
    }
    Err(not_owned(owner, &items))
}

/// The refusal of a Hune table that another role owns. `items` are the tables with their owners.
fn not_owned(owner: &PgOwnerOptions, items: &[String]) -> SchemaError {
    SchemaError::refused(
        KEY_OWNER,
        format!(
            "{KEY_OWNER} = {}: the owner role does not own {}; the owner role must own each table of Hune",
            owner.user,
            list_names(items)
        ),
    )
}

/// The refusal of a database that another role owns.
fn not_database_owner(owner: &PgOwnerOptions, database: &str, dba: &str) -> SchemaError {
    SchemaError::refused(
        KEY_OWNER,
        format!(
            "{KEY_OWNER} = {}: the owner role lacks ownership of the database {database}; its owner is {}",
            owner.user,
            show_name(dba)
        ),
    )
}

/// One ACL entry that the grants must look at.
#[derive(Debug, Clone)]
struct AclRow {
    /// The object as a statement names it, from [`acl_object`].
    object: String,
    column: Option<String>,
    grantee: Option<String>,
    privilege: String,
    grantable: bool,
    /// The owner of the object gave the right.
    by_owner: bool,
}

/// The key of a table in the list of grants and in the statements. One function builds it for the wanted list
/// and for the ACL entries that the server returns.
fn table_key(name: &str) -> String {
    format!("TABLE public.{}", quote_ident(name))
}

/// The key of an object from its kind and its plain name, as the statement O17 returns them. A function name is
/// the signature that the server writes: it is already a valid name.
fn acl_object(kind: &str, name: &str) -> String {
    match kind {
        "SCHEMA" => "SCHEMA public".to_owned(),
        "DATABASE" => format!("DATABASE {}", quote_ident(name)),
        "SEQUENCE" => format!("SEQUENCE public.{}", quote_ident(name)),
        "FUNCTION" => format!("FUNCTION {name}"),
        _ => table_key(name),
    }
}

/// Builds the statements of the exact list of grants from the ACL entries. `wanted` maps an object to the
/// rights of the application role. It is pure, so the unit tests check it. An entry that a role other than the
/// owner of the object gave to the application role does not count: the revoke of that role removes it, and
/// the statements give the right again.
fn grant_statements(app: &str, rows: &[AclRow], wanted: &BTreeMap<String, Vec<String>>, same: bool) -> Vec<String> {
    let who = |g: &Option<String>| g.as_ref().map_or_else(|| "PUBLIC".to_owned(), |n| quote_ident(n));
    let mut out = vec!["REVOKE CREATE ON SCHEMA public FROM PUBLIC".to_owned()];
    // Each grantee that is neither the owner nor the application role loses each right.
    let mut revoked = BTreeSet::new();
    for r in rows.iter().filter(|r| r.grantee.as_deref() != Some(app)) {
        let key = (r.object.clone(), r.column.clone(), r.grantee.clone());
        if !revoked.insert(key) {
            continue;
        }
        let cols = r.column.as_ref().map_or_else(String::new, |c| format!(" ({})", quote_ident(c)));
        out.push(format!("REVOKE ALL{cols} ON {} FROM {} CASCADE", r.object, who(&r.grantee)));
    }
    // With one role for both, the role owns each object and keeps its rights: it has no exact list.
    if same {
        return out;
    }
    // The application role has its exact list.
    let app_q = quote_ident(app);
    let mut have: BTreeMap<&str, Vec<&AclRow>> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.grantee.as_deref() == Some(app) && r.by_owner) {
        have.entry(r.object.as_str()).or_default().push(r);
    }
    for (object, rows) in &have {
        let list = wanted.get(*object);
        for r in rows {
            let cols = r.column.as_ref().map_or_else(String::new, |c| format!(" ({})", quote_ident(c)));
            let keep = r.column.is_none() && list.is_some_and(|l| l.contains(&r.privilege));
            if !keep {
                out.push(format!("REVOKE {}{cols} ON {object} FROM {app_q} CASCADE", r.privilege));
            } else if r.grantable {
                out.push(format!("REVOKE GRANT OPTION FOR {}{cols} ON {object} FROM {app_q} CASCADE", r.privilege));
            }
        }
    }
    for (object, list) in wanted {
        let missing: Vec<&str> = list
            .iter()
            .map(String::as_str)
            .filter(|p| {
                !have
                    .get(object.as_str())
                    .is_some_and(|rows| rows.iter().any(|r| r.column.is_none() && r.privilege == *p))
            })
            .collect();
        if !missing.is_empty() {
            out.push(format!("GRANT {} ON {object} TO {app_q}", missing.join(", ")));
        }
    }
    out
}

/// The problems of the ACL entries after the grants: a grantee that is neither the owner of the object, the owner
/// role nor the application role keeps a right, or the application role has a right outside its list, or has
/// a column right or a grant option, or has a right that another role gave, or lacks a right of its list.
/// An empty list means the exact list. With `same` (one role for both), only a grantee other than the role is a
/// problem, and there is no list for the role.
fn grant_problems(app: &str, rows: &[AclRow], wanted: &BTreeMap<String, Vec<String>>, same: bool) -> Vec<String> {
    let who = |g: &Option<String>| g.as_ref().map_or_else(|| "PUBLIC".to_owned(), |n| show_name(n));
    let mut out = Vec::new();
    for r in rows {
        let col = r.column.as_ref().map_or_else(String::new, |c| format!(" ({})", show_name(c)));
        if r.grantee.as_deref() != Some(app) {
            out.push(format!("{} keeps {}{col} on {}", who(&r.grantee), r.privilege, escape(&r.object)));
        } else if same {
            continue;
        } else if r.column.is_some()
            || r.grantable
            || !r.by_owner
            || !wanted.get(&r.object).is_some_and(|l| l.contains(&r.privilege))
        {
            out.push(format!("{} has {}{col} on {} outside its list", show_name(app), r.privilege, escape(&r.object)));
        }
    }
    if same {
        return out;
    }
    for (object, list) in wanted {
        for p in list {
            let present = rows.iter().any(|r| {
                r.grantee.as_deref() == Some(app)
                    && r.object == *object
                    && r.column.is_none()
                    && r.privilege == *p
                    && r.by_owner
            });
            if !present {
                out.push(format!("{} lacks {p} on {}", show_name(app), escape(object)));
            }
        }
    }
    out
}

/// The exact list of rights of the application role.
fn wanted_rights(plan: &SchemaPlan, database: &str) -> BTreeMap<String, Vec<String>> {
    let mut wanted = BTreeMap::new();
    wanted.insert("SCHEMA public".to_owned(), vec!["USAGE".to_owned()]);
    wanted.insert(acl_object("DATABASE", database), vec!["CONNECT".to_owned()]);
    for t in plan.tables_at(plan.version) {
        wanted.insert(table_key(&t.name), t.app_privileges.clone());
    }
    for f in plan.functions_at(plan.version).iter().filter(|f| f.app_execute) {
        wanted.insert(acl_object("FUNCTION", &f.signature), vec!["EXECUTE".to_owned()]);
    }
    wanted
}

/// Reads the ACL entries of the statement O17.
async fn read_acl(c: &Client, phase: Phase, owner: &PgOwnerOptions) -> Result<Vec<AclRow>, SchemaError> {
    let acl = c.query(O17, &[]).await.map_err(|e| db_error(&e, phase, owner))?;
    let mut rows = Vec::new();
    for r in &acl {
        let kind: String = r.try_get(0).map_err(|e| internal("O17", &e))?;
        let name: String = r.try_get(1).map_err(|e| internal("O17", &e))?;
        rows.push(AclRow {
            object: acl_object(&kind, &name),
            column: r.try_get(2).map_err(|e| internal("O17", &e))?,
            grantee: r.try_get(3).map_err(|e| internal("O17", &e))?,
            privilege: r.try_get(4).map_err(|e| internal("O17", &e))?,
            grantable: r.try_get(5).map_err(|e| internal("O17", &e))?,
            by_owner: r.try_get(6).map_err(|e| internal("O17", &e))?,
        });
    }
    Ok(rows)
}

/// Step 8: the grants as an exact list, and the check that the list is exact. The check reads the ACL entries again:
/// a revoke without authority gives only a warning, so the work trusts the catalog and not the statements.
async fn apply_grants(
    c: &Client,
    plan: &SchemaPlan,
    app: &PgOptions,
    owner: &PgOwnerOptions,
) -> Result<(), SchemaError> {
    let map = |e: tokio_postgres::Error| db_error(&e, Phase::Grants, owner);
    let me: String = c.query_one(O16, &[]).await.map_err(map)?.try_get(0).map_err(|e| internal("O16", &e))?;
    let rows = read_acl(c, Phase::Grants, owner).await?;
    let wanted = wanted_rights(plan, &app.database);
    let same = owner.user == app.user;
    let mut statements = grant_statements(&app.user, &rows, &wanted, same);
    // The default privileges of the owner role in the schema public give nothing to another role.
    for r in c.query(O18, &[]).await.map_err(map)? {
        let kind: String = r.try_get(0).map_err(|e| internal("O18", &e))?;
        let grantee: Option<String> = r.try_get(1).map_err(|e| internal("O18", &e))?;
        let target = match kind.as_str() {
            "r" => "TABLES",
            "S" => "SEQUENCES",
            "f" => "FUNCTIONS",
            "T" => "TYPES",
            _ => continue,
        };
        let who = grantee.map_or_else(|| "PUBLIC".to_owned(), |g| quote_ident(&g));
        statements.push(format!(
            "ALTER DEFAULT PRIVILEGES FOR ROLE {} IN SCHEMA public REVOKE ALL ON {target} FROM {who}",
            quote_ident(&me)
        ));
    }
    c.batch_execute(&statements.join(";\n")).await.map_err(map)?;
    let problems = grant_problems(&app.user, &read_acl(c, Phase::Grants, owner).await?, &wanted, same);
    if problems.is_empty() {
        return Ok(());
    }
    Err(SchemaError::refused(
        KEY_OWNER,
        format!(
            "{KEY_OWNER} = {}: the grants cannot make the exact list of rights: {}; the schema work stops and the transaction rolls back",
            owner.user,
            list_names(&problems)
        ),
    ))
}

/// Takes the schema lock, as the first query of the transaction (never a try-lock). When the wait ends with
/// 55P03, the error names the pid and the role of the session that holds the lock. Then it checks the powers of the
/// owner role and that the owner role owns the database, and takes each Hune table that the owner role owns in a mode that conflicts with a
/// writer of the catalog entries of the table (a trigger, a rule or a policy), so that no foreign role can join a
/// table until the commit. The version table has the mode `SHARE ROW EXCLUSIVE`, the other tables have
/// `SHARE UPDATE EXCLUSIVE`: the reads and the writes of the application role go on.
async fn lock_schema(
    c: &Client,
    plan: &SchemaPlan,
    app: &PgOptions,
    owner: &PgOwnerOptions,
) -> Result<(), SchemaError> {
    if let Err(e) = c.query_one(O7, &[&LOCK_KEY]).await {
        let mut err = db_error(&e, Phase::Lock, owner);
        if e.code().map(|c| c.code()) == Some("55P03")
            && c.batch_execute("ROLLBACK").await.is_ok()
            && let Ok(Some(row)) = c.query_opt(O20, &[&LOCK_KEY]).await
            && let (Ok(pid), Ok(role)) = (row.try_get::<_, i32>(0), row.try_get::<_, Option<String>>(1))
        {
            let role = role.map_or_else(|| "unknown".to_owned(), |r| show_name(&r));
            err.message.push_str(&format!("; the session with pid {pid} of the role {role} holds the schema lock"));
        }
        return Err(err);
    }
    let map = |e: tokio_postgres::Error| db_error(&e, Phase::Lock, owner);
    // The powers of the owner role come first: a superuser has every right and owns no database by default.
    check_powers(c, "owner", KEY_OWNER, &owner.user, owner).await?;
    // The ownership of the database comes next: a role that lost it can lose the right to use the schema.
    let row = c.query_one(O22, &[]).await.map_err(map)?;
    let dba: String = row.try_get(0).map_err(|e| internal("O22", &e))?;
    let owns: bool = row.try_get(1).map_err(|e| internal("O22", &e))?;
    let usage: bool = row.try_get(2).map_err(|e| internal("O22", &e))?;
    if !owns {
        return Err(not_database_owner(owner, &app.database, &dba));
    }
    // Without USAGE on the schema, a table cannot be named. The role checks refuse that case after this step.
    if !usage {
        return Ok(());
    }
    let mut names: Vec<String> = plan.tables.iter().map(|t| t.name.clone()).collect();
    names.sort_by_key(|n| (n != "hune_schema", n.clone()));
    names.dedup();
    let rows = c.query(O21, &[&names]).await.map_err(map)?;
    let mut mine: Vec<(String, bool)> = Vec::new();
    for r in &rows {
        let name: String = r.try_get(0).map_err(|e| internal("O21", &e))?;
        let kind: String = r.try_get(1).map_err(|e| internal("O21", &e))?;
        let owned: bool = r.try_get(2).map_err(|e| internal("O21", &e))?;
        if kind == "r" && owned {
            mine.push((name.clone(), name == "hune_schema"));
        }
    }
    mine.sort_by_key(|(n, version)| (!version, n.clone()));
    for (name, version) in mine {
        let mode = if version { "SHARE ROW EXCLUSIVE" } else { "SHARE UPDATE EXCLUSIVE" };
        c.batch_execute(&format!("LOCK TABLE public.{} IN {mode} MODE", quote_ident(&name))).await.map_err(map)?;
    }
    Ok(())
}

/// Gives the `Plan` event: the version that the run read under the lock, the steps that it will apply, and the
/// position in the write-ahead log at this moment.
async fn plan_event(
    c: &Client,
    plan: &SchemaPlan,
    owner: &PgOwnerOptions,
    (from, steps): (i32, Vec<i32>),
    on_event: &mut (dyn FnMut(SchemaEvent) + Send),
) -> Result<(), SchemaError> {
    let row = c.query_one(O5, &[]).await.map_err(|e| db_error(&e, Phase::Check, owner))?;
    let wal_lsn: String = row.try_get(0).map_err(|e| internal("O5", &e))?;
    on_event(SchemaEvent::Plan { from, to: plan.version, min_reader: plan.min_reader, steps, wal_lsn });
    Ok(())
}

fn millis(t: Instant) -> u64 {
    u64::try_from(t.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// The database that the owner role opens to make the database of the block (5.28, step 1).
const MAINTENANCE_DATABASE: &str = "postgres";
/// Tells if the owner session is a superuser.
const CREATE_DB_SUPERUSER: &str = "SELECT rolsuper FROM pg_catalog.pg_roles WHERE rolname = current_user";

/// Makes the database `app.database` with a session of the owner role on the maintenance database. The statement is
/// outside a transaction. A database that another process made at the same time (`42P04`) is not an error. Only a
/// superuser owner role makes the database: any other owner role is refused with a message that names the key.
async fn create_database(
    app: &PgOptions,
    owner: &PgOwnerOptions,
    tls: &conn::Tls,
    on_event: &mut (dyn FnMut(SchemaEvent) + Send),
) -> Result<(), SchemaError> {
    let mut maintenance = app.clone();
    maintenance.database = MAINTENANCE_DATABASE.to_owned();
    let direct = conn::connect_owner(&maintenance, owner, tls).await.map_err(|e| {
        let mut err = connect_error(&e, &maintenance, owner);
        if err.kind == SchemaErrorKind::Refused && err.key != KEY_TLS {
            err = SchemaError {
                kind: SchemaErrorKind::Refused,
                key: KEY_DATABASE,
                message: format!(
                    "{KEY_DATABASE} = {}: the database does not exist, and the owner role {} cannot open the database {MAINTENANCE_DATABASE} to make it: {}",
                    app.database,
                    owner.user,
                    describe(&e)
                ),
                sqlstate: err.sqlstate,
            };
        }
        err
    })?;
    // `CREATEDB` is a power that the check of 5.25 refuses for the owner role, so only a superuser role makes the
    // database. The refusal comes before any change.
    let row = direct.client.query_one(CREATE_DB_SUPERUSER, &[]).await.map_err(|e| db_error(&e, Phase::Read, owner))?;
    let superuser: bool = row.try_get(0).map_err(|e| internal("CREATE_DB_SUPERUSER", &e))?;
    if !superuser {
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!(
                "{KEY_OWNER} = {}: the database {} does not exist, and Hune makes a database only with a superuser owner role; make the database with the owner role as its owner (5.25)",
                owner.user,
                show_name(&app.database)
            ),
        ));
    }
    let sql = format!("CREATE DATABASE {} ENCODING 'UTF8' TEMPLATE template0", quote_ident(&app.database));
    match direct.client.batch_execute(&sql).await {
        Ok(()) => {
            on_event(SchemaEvent::DatabaseCreated { database: app.database.clone() });
            Ok(())
        }
        Err(e) if e.code().is_some_and(|c| c.code() == "42P04") => Ok(()),
        Err(e) => Err(db_error(&e, Phase::Read, owner)),
    }
}

/// Makes or upgrades the schema, with one attempt. It never retries: the caller tries again after a
/// `Temporary` error. The sequence is the one of the start of `serve`, `import` and `copy-store`.
pub async fn prepare_schema(
    app: &PgOptions,
    owner: &PgOwnerOptions,
    on_event: &mut (dyn FnMut(SchemaEvent) + Send),
) -> Result<(), SchemaError> {
    prepare_schema_with(app, owner, &SchemaPlan::current(), on_event).await
}

/// Like [`prepare_schema`] with another plan. For the tests of steps that the binary does not have.
#[doc(hidden)]
pub async fn prepare_schema_with(
    app: &PgOptions,
    owner: &PgOwnerOptions,
    plan: &SchemaPlan,
    on_event: &mut (dyn FnMut(SchemaEvent) + Send),
) -> Result<(), SchemaError> {
    let tls = conn::build_tls(&app.sslmode).map_err(|e| SchemaError::refused(KEY_TLS, e.message))?;
    // Step 1: one direct session of the owner role.
    // A database that does not exist (3D000) is made by the owner role, then the session opens again (5.28, step 1).
    let direct = match conn::connect_owner(app, owner, &tls).await {
        Ok(direct) => direct,
        Err(e) if e.code().is_some_and(|c| c.code() == "3D000") => {
            create_database(app, owner, &tls, on_event).await?;
            conn::connect_owner(app, owner, &tls).await.map_err(|e| connect_error(&e, app, owner))?
        }
        Err(e) => return Err(connect_error(&e, app, owner)),
    };
    let c = &direct.client;
    let map = |phase: Phase| move |e: tokio_postgres::Error| db_error(&e, phase, owner);
    // Step 2 (S2): a primary that takes writes.
    let row = c.query_one(O1, &[]).await.map_err(map(Phase::Read))?;
    let recovery: bool = row.try_get(0).map_err(|e| internal("O1", &e))?;
    let read_only: String = row.try_get(1).map_err(|e| internal("O1", &e))?;
    if recovery || read_only != "off" {
        let why = if recovery { "a server in recovery (a standby)" } else { "a session that is read only" };
        return Err(SchemaError::refused(
            KEY_OWNER_HOST,
            format!(
                "{KEY_OWNER_HOST} = {}: the owner connection to port {} reaches {why}; the owner connection must reach the primary",
                owner.host, owner.port
            ),
        ));
    }
    // Step 3: the encoding.
    let row = c.query_one(O2, &[]).await.map_err(map(Phase::Read))?;
    let encoding: String = row.try_get(0).map_err(|e| internal("O2", &e))?;
    if !encoding.eq_ignore_ascii_case("UTF8") {
        return Err(SchemaError::refused(
            KEY_DATABASE,
            format!("{KEY_DATABASE} = {}: the database encoding is {encoding}; Hune needs UTF8", app.database),
        ));
    }
    // Step 4: the transaction and the lock. The isolation level is explicit: a role setting of `repeatable read`
    // would take the snapshot before the lock and hide the work of a replica that held the lock.
    let started = Instant::now();
    c.batch_execute("BEGIN ISOLATION LEVEL READ COMMITTED").await.map_err(map(Phase::Read))?;
    let lock_ms = owner.lock_timeout.as_millis().max(1);
    c.batch_execute(&format!("{O6}{lock_ms}")).await.map_err(map(Phase::Read))?;
    lock_schema(c, plan, app, owner).await?;
    // Step 5: the roles and the rights.
    check_roles(c, app, owner).await?;
    // Step 6: the version under the lock, and the classification.
    let stored = read_stored(c, Phase::Check, owner).await?;
    let db = app.database.as_str();
    let found = user_objects(c, owner).await?;
    let mut done: Vec<(i32, u64)> = Vec::new();
    let (created, from);
    let mut grants = true;
    let (version_now, reader_now);
    match stored {
        Stored::NotATable(kind) => {
            return Err(partial(db, &format!("public.hune_schema is not a table (relation kind {kind})")));
        }
        Stored::NoRow => return Err(partial(db, "the table hune_schema has no version row")),
        Stored::NoTable => {
            if !found.is_empty() {
                return Err(not_empty(db, &found));
            }
            plan_event(c, plan, owner, (0, Vec::new()), on_event).await?;
            c.batch_execute(&plan.base).await.map_err(map(Phase::Step(plan.version)))?;
            c.execute(O14, &[&plan.version, &plan.min_reader]).await.map_err(map(Phase::Step(plan.version)))?;
            (created, from) = (true, 0);
            (version_now, reader_now) = (plan.version, plan.min_reader);
        }
        Stored::Row { version: n, min_reader, has_column } => {
            (created, from) = (false, n);
            if n < 1 {
                return Err(partial(db, &format!("the version row holds the schema number {n}")));
            }
            if n >= FIRST_WINDOW && (!has_column || min_reader.is_none()) {
                return Err(partial(db, &format!("the schema number is {n} but min_reader is null or missing")));
            }
            if n < FIRST_WINDOW && has_column {
                return Err(partial(db, &format!("the schema number is {n} but the column min_reader exists")));
            }
            let k = min_reader.unwrap_or(plan.min_reader);
            if n >= FIRST_WINDOW && k > n {
                return Err(partial(db, &format!("min_reader {k} is above the schema number {n}")));
            }
            if n > plan.version && k > plan.version {
                return Err(SchemaError::refused(
                    KEY_DATABASE,
                    format!(
                        "{KEY_DATABASE} = {db}: the schema is outside the window of this binary: the database schema number is {n}, its min_reader is {k} and this binary has schema number {}; use a binary of schema number {k} or newer",
                        plan.version
                    ),
                ));
            }
            check_schema_objects(c, plan, n.min(plan.version), &found, db, n <= plan.version, owner).await?;
            let steps: Vec<i32> =
                plan.steps.iter().filter(|s| s.version > n && s.version <= plan.version).map(|s| s.version).collect();
            plan_event(c, plan, owner, (n, steps), on_event).await?;
            if n > plan.version {
                grants = false;
                (version_now, reader_now) = (n, k);
            } else {
                for step in plan.steps.iter().filter(|s| s.version > n && s.version <= plan.version) {
                    let t = Instant::now();
                    c.batch_execute(&step.sql).await.map_err(map(Phase::Step(step.version)))?;
                    done.push((step.version, millis(t)));
                }
                let reached = done.last().map_or(n, |d| d.0);
                if reached != plan.version {
                    return Err(SchemaError::refused(
                        KEY_DATABASE,
                        format!(
                            "{KEY_DATABASE} = {db}: this binary has no step {} to reach the schema number {}",
                            reached + 1,
                            plan.version
                        ),
                    ));
                }
                let new_k = if n >= FIRST_WINDOW { k.max(plan.min_reader) } else { plan.min_reader };
                if n < plan.version {
                    c.execute(O15, &[&plan.version, &new_k]).await.map_err(map(Phase::Step(plan.version)))?;
                }
                (version_now, reader_now) = (plan.version, if n < plan.version { new_k } else { k });
            }
        }
    }
    // Step 7: the grants.
    if grants {
        apply_grants(c, plan, app, owner).await?;
    }
    // Step 8: commit, then the events.
    c.batch_execute("COMMIT").await.map_err(map(Phase::Grants))?;
    let duration_ms = millis(started);
    if created {
        on_event(SchemaEvent::Created { to: plan.version, min_reader: plan.min_reader, duration_ms });
    } else if done.is_empty() {
        on_event(SchemaEvent::Current {
            version: version_now,
            min_reader: reader_now,
            binary: plan.version,
            duration_ms,
        });
    } else {
        let mut prev = from;
        for (step, ms) in &done {
            on_event(SchemaEvent::Migrated { from: prev, to: *step, step: *step, duration_ms: *ms });
            prev = *step;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ACL entry as the statement O17 returns it: the kind and the plain name of the object.
    fn row(
        kind: &str,
        name: &str,
        column: Option<&str>,
        grantee: Option<&str>,
        privilege: &str,
        grantable: bool,
    ) -> AclRow {
        AclRow {
            object: acl_object(kind, name),
            column: column.map(str::to_owned),
            grantee: grantee.map(str::to_owned),
            privilege: privilege.to_owned(),
            grantable,
            by_owner: true,
        }
    }

    fn wanted() -> BTreeMap<String, Vec<String>> {
        wanted_rights(&SchemaPlan::current(), "hune")
    }

    /// The entries of a complete and exact state: what the server returns after the grants.
    fn exact_rows() -> Vec<AclRow> {
        let mut rows = vec![
            row("SCHEMA", "public", None, Some("app"), "USAGE", false),
            row("DATABASE", "hune", None, Some("app"), "CONNECT", false),
        ];
        let plan = SchemaPlan::current();
        for t in plan.tables_at(plan.version) {
            for r in &t.app_privileges {
                rows.push(row("TABLE", &t.name, None, Some("app"), r, false));
            }
        }
        rows
    }

    #[test]
    fn quote_ident_doubles_quotes() {
        assert_eq!(quote_ident("a\"b"), "\"a\"\"b\"");
        assert_eq!(quote_ident("hune_app"), "\"hune_app\"");
    }

    #[test]
    fn one_role_for_both_has_no_list_and_only_other_grantees_count() {
        let wanted = wanted();
        // The role keeps its rights as the owner: no revoke and no grant for it.
        let own = vec![row("TABLE", "hune_schema", None, Some("app"), "INSERT", false)];
        assert_eq!(grant_statements("app", &own, &wanted, true), vec!["REVOKE CREATE ON SCHEMA public FROM PUBLIC"]);
        assert!(grant_problems("app", &own, &wanted, true).is_empty());
        // Another grantee still loses each right, and still counts as a problem.
        let other = vec![row("TABLE", "hune_schema", None, Some("other"), "SELECT", false)];
        let s = grant_statements("app", &other, &wanted, true);
        assert!(s.contains(&"REVOKE ALL ON TABLE public.\"hune_schema\" FROM \"other\" CASCADE".to_owned()), "{s:?}");
        assert_eq!(grant_problems("app", &other, &wanted, true).len(), 1);
    }

    #[test]
    fn grants_are_the_exact_list() {
        let wanted = wanted();
        // Nothing granted yet: one grant for each object.
        let s = grant_statements("app", &[], &wanted, false);
        assert_eq!(s[0], "REVOKE CREATE ON SCHEMA public FROM PUBLIC");
        assert!(s.contains(&"GRANT USAGE ON SCHEMA public TO \"app\"".to_owned()), "{s:?}");
        assert!(s.contains(&"GRANT CONNECT ON DATABASE \"hune\" TO \"app\"".to_owned()), "{s:?}");
        assert!(s.contains(&"GRANT SELECT ON TABLE public.\"hune_schema\" TO \"app\"".to_owned()), "{s:?}");
        assert!(
            s.contains(&"GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.\"hune_folders\" TO \"app\"".to_owned())
        );
        // Everything granted: only the revoke of the first statement stays.
        assert_eq!(
            grant_statements("app", &exact_rows(), &wanted, false),
            vec!["REVOKE CREATE ON SCHEMA public FROM PUBLIC"]
        );
    }

    /// The server returns the plain name `hune_folders`, and the wanted list quotes it. Both keys come from one
    /// function, so a complete state needs no statement.
    #[test]
    fn the_key_of_a_table_is_the_same_for_the_server_form_and_the_wanted_list() {
        assert_eq!(acl_object("TABLE", "hune_folders"), table_key("hune_folders"));
        assert!(wanted().contains_key(&acl_object("TABLE", "hune_folders")));
        let rows = exact_rows();
        assert!(rows.iter().any(|r| r.object == "TABLE public.\"hune_folders\""), "{rows:?}");
        assert!(grant_problems("app", &rows, &wanted(), false).is_empty());
        // A name with a quote or an upper case letter stays the same key.
        assert_eq!(acl_object("TABLE", "A\"b"), "TABLE public.\"A\"\"b\"");
    }

    #[test]
    fn grants_remove_what_is_not_in_the_list() {
        let wanted = wanted();
        let rows = vec![
            row("TABLE", "hune_schema", None, Some("app"), "SELECT", true),
            row("TABLE", "hune_schema", None, Some("app"), "INSERT", false),
            row("TABLE", "hune_folders", None, None, "SELECT", false),
            row("TABLE", "hune_folders", None, Some("other"), "SELECT", false),
            row("TABLE", "hune_folders", Some("title"), Some("app"), "UPDATE", false),
            row("SCHEMA", "public", None, Some("app"), "CREATE", false),
            row("DATABASE", "hune", None, None, "CONNECT", false),
            row("DATABASE", "hune", None, Some("app"), "CREATE", false),
        ];
        let s = grant_statements("app", &rows, &wanted, false);
        let has = |t: &str| s.iter().any(|x| x == t);
        assert!(has("REVOKE GRANT OPTION FOR SELECT ON TABLE public.\"hune_schema\" FROM \"app\" CASCADE"), "{s:?}");
        assert!(has("REVOKE INSERT ON TABLE public.\"hune_schema\" FROM \"app\" CASCADE"), "{s:?}");
        assert!(has("REVOKE ALL ON TABLE public.\"hune_folders\" FROM PUBLIC CASCADE"), "{s:?}");
        assert!(has("REVOKE ALL ON TABLE public.\"hune_folders\" FROM \"other\" CASCADE"), "{s:?}");
        assert!(has("REVOKE UPDATE (\"title\") ON TABLE public.\"hune_folders\" FROM \"app\" CASCADE"), "{s:?}");
        assert!(has("REVOKE CREATE ON SCHEMA public FROM \"app\" CASCADE"), "{s:?}");
        assert!(has("REVOKE ALL ON DATABASE \"hune\" FROM PUBLIC CASCADE"), "{s:?}");
        assert!(has("REVOKE CREATE ON DATABASE \"hune\" FROM \"app\" CASCADE"), "{s:?}");
        assert!(has("GRANT USAGE ON SCHEMA public TO \"app\""), "{s:?}");
        assert!(has("GRANT CONNECT ON DATABASE \"hune\" TO \"app\""), "{s:?}");
    }

    /// A right that a third role gave to the application role does not count: the statements give it
    /// again, and they revoke the third role first.
    #[test]
    fn a_right_that_a_third_role_gave_does_not_count() {
        let wanted = wanted();
        let mut rows = exact_rows();
        let at = rows.iter().position(|r| r.object.ends_with("\"hune_schema\"")).unwrap();
        rows[at].by_owner = false;
        rows.push(row("TABLE", "hune_schema", None, Some("peer"), "SELECT", true));
        let s = grant_statements("app", &rows, &wanted, false);
        let revoke = s.iter().position(|x| x == "REVOKE ALL ON TABLE public.\"hune_schema\" FROM \"peer\" CASCADE");
        let grant = s.iter().position(|x| x == "GRANT SELECT ON TABLE public.\"hune_schema\" TO \"app\"");
        assert!(revoke.is_some() && grant.is_some() && revoke < grant, "{s:?}");
        assert!(
            grant_problems("app", &rows[..rows.len() - 1], &wanted, false)
                .iter()
                .any(|p| p.contains("outside its list"))
        );
    }

    /// The check after the grants names each right that stays.
    #[test]
    fn the_check_after_the_grants_finds_each_right_that_stays() {
        let wanted = wanted();
        assert!(grant_problems("app", &exact_rows(), &wanted, false).is_empty());
        let mut rows = exact_rows();
        rows.push(row("SCHEMA", "public", None, None, "USAGE", false));
        rows.push(row("TABLE", "hune_folders", Some("title"), Some("peer"), "UPDATE", false));
        rows.push(row("TABLE", "hune_schema", None, Some("app"), "INSERT", false));
        rows.push(row("TABLE", "hune_schema", None, Some("app"), "TRUNCATE", false));
        rows.push(row("DATABASE", "hune", None, Some("app"), "CREATE", false));
        let p = grant_problems("app", &rows, &wanted, false);
        assert!(p.iter().any(|x| x == "PUBLIC keeps USAGE on SCHEMA public"), "{p:?}");
        assert!(p.iter().any(|x| x.starts_with("peer keeps UPDATE (title)")), "{p:?}");
        assert!(p.iter().any(|x| x.contains("INSERT on TABLE public.\"hune_schema\" outside its list")), "{p:?}");
        assert!(p.iter().any(|x| x.contains("TRUNCATE on TABLE public.\"hune_schema\" outside its list")), "{p:?}");
        assert!(p.iter().any(|x| x.contains("CREATE on DATABASE \"hune\" outside its list")), "{p:?}");
        // A missing right and a grant option.
        let mut rows = exact_rows();
        rows.retain(|r| !(r.object.contains("hune_versions") && r.privilege == "DELETE"));
        rows.iter_mut().find(|r| r.object.contains("hune_schema")).unwrap().grantable = true;
        let p = grant_problems("app", &rows, &wanted, false);
        assert!(p.iter().any(|x| x.contains("lacks DELETE on TABLE public.\"hune_versions\"")), "{p:?}");
        assert!(p.iter().any(|x| x.contains("SELECT on TABLE public.\"hune_schema\" outside its list")), "{p:?}");
    }

    #[test]
    fn a_function_of_the_plan_has_a_right_only_when_it_says_so() {
        let mut plan = SchemaPlan::current();
        plan.functions.push(SchemaFunction { since: 3, signature: "public.hune_a(integer)".into(), app_execute: true });
        plan.functions.push(SchemaFunction { since: 3, signature: "public.hune_b()".into(), app_execute: false });
        let w = wanted_rights(&plan, "hune");
        assert_eq!(w.get("FUNCTION public.hune_a(integer)"), Some(&vec!["EXECUTE".to_owned()]));
        assert!(!w.contains_key("FUNCTION public.hune_b()"));
        let rows = vec![row("FUNCTION", "public.hune_b()", None, None, "EXECUTE", false)];
        let s = grant_statements("app", &rows, &w, false);
        assert!(s.contains(&"REVOKE ALL ON FUNCTION public.hune_b() FROM PUBLIC CASCADE".to_owned()), "{s:?}");
        assert!(s.contains(&"GRANT EXECUTE ON FUNCTION public.hune_a(integer) TO \"app\"".to_owned()), "{s:?}");
    }

    /// A name from the database never puts a line end or an escape sequence into a message.
    #[test]
    fn a_name_from_the_database_is_quoted_and_has_no_control_character() {
        assert_eq!(show_name("hune_folders"), "hune_folders");
        assert_eq!(show_name("Folders"), "\"Folders\"");
        assert_eq!(show_name("a b"), "\"a b\"");
        assert_eq!(show_name("a\"b"), "\"a\"\"b\"");
        assert_eq!(show_name("x\ny"), "\"x\\u{a}y\"");
        assert_eq!(show_name("x\u{1b}[31my"), "\"x\\u{1b}[31my\"");
        assert_eq!(show_name("a\u{202e}b\u{200b}"), "\"a\\u{202e}b\\u{200b}\"");
        assert_eq!(show_name("tab\there\r"), "\"tab\\u{9}here\\u{d}\"");
        assert_eq!(show_name(""), "\"\"");
        assert_eq!(escape("a\nb"), "a\\u{a}b");
        // The label of an object and the grant text use it too.
        let f = Found {
            kind: "relation".into(),
            ns: "public".into(),
            name: "t\nx".into(),
            sub: "r".into(),
            parent: None,
            ident: None,
        };
        assert!(!f.label().contains('\n') && f.label().contains("\\u{a}"), "{}", f.label());
        let t = Found {
            kind: "trigger".into(),
            ns: "public".into(),
            name: "g\u{1b}".into(),
            sub: String::new(),
            parent: Some("hune_schema".into()),
            ident: None,
        };
        assert_eq!(t.label(), "trigger \"g\\u{1b}\" on public.hune_schema");
        let p = grant_problems(
            "app",
            &[row("TABLE", "hune_schema", None, Some("pe\ner"), "SELECT", false)],
            &BTreeMap::new(),
            false,
        );
        assert!(p.iter().all(|x| !x.contains('\n')), "{p:?}");
    }

    #[test]
    fn the_foreign_objects_of_a_hune_table_are_named() {
        let plan = SchemaPlan::current();
        let tables = ["hune_schema", "hune_folders"];
        let mk = |kind: &str, parent: &str| Found {
            kind: kind.into(),
            ns: "public".into(),
            name: "x".into(),
            sub: String::new(),
            parent: Some(parent.into()),
            ident: None,
        };
        assert!(mk("trigger", "hune_schema").is_on_table_of(&tables));
        assert!(mk("rule", "hune_folders").is_on_table_of(&tables));
        assert!(mk("policy", "hune_folders").is_on_table_of(&tables));
        assert!(mk("row security", "hune_schema").is_on_table_of(&tables));
        assert!(!mk("trigger", "other").is_on_table_of(&tables));
        assert!(!mk("relation", "hune_schema").is_on_table_of(&tables));
        // An older binary inside the window refuses them and allows the objects of a newer schema.
        let tbl = |n: &str| Found {
            kind: "relation".into(),
            ns: "public".into(),
            name: n.into(),
            sub: "r".into(),
            parent: None,
            ident: None,
        };
        let mut found: Vec<Found> = plan.tables.iter().map(|t| tbl(&t.name)).collect();
        found.push(tbl("hune_newer"));
        assert!(check_objects(&plan, 3, &found, "db", false).is_ok());
        found.push(mk("trigger", "hune_schema"));
        let e = check_objects(&plan, 3, &found, "db", false).unwrap_err();
        assert!(e.message.contains("trigger x on public.hune_schema"), "{e}");
    }

    const _: () = assert!(MIN_READER <= SCHEMA_VERSION);

    #[test]
    fn every_table_has_rights_and_a_step_number() {
        let plan = SchemaPlan::current();
        assert!(plan.tables.iter().all(|t| !t.app_privileges.is_empty()));
        assert_eq!(plan.steps.iter().map(|s| s.version).collect::<Vec<_>>(), vec![2, 3, 4, 5, 6]);
        assert_eq!(plan.version, SCHEMA_VERSION);
    }

    #[test]
    fn each_table_has_a_fingerprint_for_each_schema_number() {
        let plan = SchemaPlan::current();
        for v in 1..=SCHEMA_VERSION {
            for t in plan.tables_at(v) {
                let fp = plan.fingerprint_at(&t.name, v).unwrap_or_else(|| panic!("{} at {v}", t.name));
                assert!(fingerprint::lines(&fp.lines).len() >= 6, "{} at {v}", t.name);
            }
        }
        assert_ne!(
            plan.fingerprint_at("hune_dashboards", 1).unwrap().lines,
            plan.fingerprint_at("hune_dashboards", 2).unwrap().lines
        );
        assert_eq!(
            plan.fingerprint_at("hune_dashboards", 3).unwrap().lines,
            plan.fingerprint_at("hune_dashboards", 2).unwrap().lines
        );
        assert_ne!(
            plan.fingerprint_at("hune_schema", 2).unwrap().lines,
            plan.fingerprint_at("hune_schema", 3).unwrap().lines
        );
        // Steps 4 and 5 change no table of schema 3 (26.17 rule 2).
        for t in ["hune_schema", "hune_folders", "hune_dashboards", "hune_versions"] {
            assert_eq!(plan.fingerprint_at(t, 4).unwrap().lines, plan.fingerprint_at(t, 3).unwrap().lines, "{t}");
            assert_eq!(plan.fingerprint_at(t, 5).unwrap().lines, plan.fingerprint_at(t, 3).unwrap().lines, "{t}");
        }
    }

    /// AL-T01 and AL-T03: schema 4 has the 16 tables of 26.4 rule 1, and the twelve tables of step 4 have the rights of
    /// the table of 26.7. A table that only gets rows has no `UPDATE`.
    #[test]
    fn al_t03_the_rights_of_the_tables_of_step_4() {
        let plan = SchemaPlan::current();
        assert_eq!(plan.tables_at(3).len(), 4);
        assert_eq!(plan.tables_at(4).len(), 16);
        assert_eq!(plan.tables_at(5).len(), 17);
        assert_eq!(plan.tables_at(6).len(), 16);
        let all = ["SELECT", "INSERT", "UPDATE", "DELETE"];
        let append = ["SELECT", "INSERT", "DELETE"];
        let want: &[(&str, &[&str])] = &[
            ("hune_alerts", &all),
            ("hune_alert_versions", &append),
            ("hune_alert_runs", &all),
            ("hune_alert_run_log", &append),
            ("hune_alert_series", &all),
            ("hune_alert_values", &append),
            ("hune_alert_incidents", &all),
            ("hune_alert_members", &all),
            ("hune_alert_incident_channels", &all),
            ("hune_alert_outbox", &all),
            ("hune_alert_transitions", &append),
            ("hune_alert_silences", &all),
        ];
        let step4: Vec<(&str, Vec<&str>)> = plan
            .tables
            .iter()
            .filter(|t| t.since == 4)
            .map(|t| (t.name.as_str(), t.app_privileges.iter().map(String::as_str).collect()))
            .collect();
        let want: Vec<(&str, Vec<&str>)> = want.iter().map(|(n, r)| (*n, r.to_vec())).collect();
        assert_eq!(step4, want);
        // Each table of step 4 is in the step, and the step names no other table (26.5).
        let step = &STEP_SQL.iter().find(|s| s.0 == 4).unwrap().1;
        for (name, _) in &want {
            assert!(step.contains(&format!("CREATE TABLE public.{name} (")), "{name}");
        }
        assert_eq!(step.matches("CREATE TABLE ").count(), 12);
        assert_eq!(step.matches("CREATE INDEX ").count(), 12);
        assert!(!step.contains("hune_folders") && !step.contains("hune_dashboards") && !step.contains("hune_versions"));
    }

    /// Step 5 makes one table, `hune_alert_channel_targets`, with the rights of the other state tables of 26.7, and
    /// no index beside its key (26.4 rule 1).
    #[test]
    fn the_rights_and_the_step_of_the_table_of_step_5() {
        let plan = SchemaPlan::current();
        let step5: Vec<(&str, Vec<&str>)> = plan
            .tables
            .iter()
            .filter(|t| t.since == 5)
            .map(|t| (t.name.as_str(), t.app_privileges.iter().map(String::as_str).collect()))
            .collect();
        assert_eq!(step5, vec![("hune_alert_channel_targets", vec!["SELECT", "INSERT", "UPDATE", "DELETE"])]);
        let step = &STEP_SQL.iter().find(|s| s.0 == 5).unwrap().1;
        assert!(step.contains("CREATE TABLE public.hune_alert_channel_targets ("));
        assert_eq!(step.matches("CREATE TABLE ").count(), 1);
        assert_eq!(step.matches("CREATE INDEX ").count(), 0);
        assert!(!step.contains("hune_folders") && !step.contains("hune_alert_outbox"));
    }

    /// AL-T01: schema 6 has the 16 tables of schema 4 and no table of step 5. Step 6 changes the two tables of the
    /// pairs and of the outbox, and drops the table of step 5. It makes no table and no index (26.3b).
    #[test]
    fn al_t01_schema_6_has_16_tables_and_step_6_drops_the_table_of_step_5() {
        let plan = SchemaPlan::current();
        let at6: Vec<&str> = plan.tables_at(6).iter().map(|t| t.name.as_str()).collect();
        assert_eq!(at6.len(), 16);
        assert!(!at6.contains(&"hune_alert_channel_targets"));
        assert!(plan.tables_at(5).iter().any(|t| t.name == "hune_alert_channel_targets"));
        assert!(!plan.tables.iter().any(|t| t.since == 6), "step 6 makes no table");
        assert_eq!((plan.version, plan.min_reader), (6, 6));
        let step = &STEP_SQL.iter().find(|s| s.0 == 6).unwrap().1;
        assert_eq!(step.matches("CREATE ").count(), 0);
        assert_eq!(step.matches("DROP TABLE ").count(), 1);
        assert!(step.contains("DROP TABLE public.hune_alert_channel_targets;"));
        // The base of schema 6 has the 16 tables, with the keys of step 6.
        let base = BASE_SQL;
        assert_eq!(base.matches("CREATE TABLE ").count(), 16);
        assert!(!base.contains("hune_alert_channel_targets"));
        assert!(base.contains("PRIMARY KEY (incident_id, channel, dest)"));
        assert!(base.contains("UNIQUE (incident_id, channel, dest, seq)"));
        // The fingerprints of schema 6 for the two tables differ from the fingerprints of schema 4.
        for t in ["hune_alert_incident_channels", "hune_alert_outbox"] {
            assert_ne!(plan.fingerprint_at(t, 6).unwrap().lines, plan.fingerprint_at(t, 5).unwrap().lines, "{t}");
            assert_eq!(plan.fingerprint_at(t, 5).unwrap().lines, plan.fingerprint_at(t, 4).unwrap().lines, "{t}");
        }
    }

    /// With `verify-full`, the owner session requires channel binding and the pool prefers it. Without TLS, both
    /// prefer it.
    #[test]
    fn channel_binding_is_required_for_the_owner_session_with_tls_only() {
        use tokio_postgres::config::ChannelBinding;
        let owner = PgOwnerOptions {
            host: "h".into(),
            port: 1,
            user: "u".into(),
            password: None,
            statement_timeout: Duration::from_secs(1),
            lock_timeout: Duration::from_secs(1),
        };
        let mut app = PgOptions {
            host: "h".into(),
            port: 1,
            database: "d".into(),
            user: "u".into(),
            password: None,
            sslmode: crate::postgres::PgSslMode::Disable,
            max_connections: 1,
            connect_timeout: Duration::from_secs(1),
            statement_timeout: Duration::from_secs(1),
            poll_interval: Duration::from_secs(1),
            history_keep: 1,
            check_role: false,
            shared_owner: false,
        };
        assert_eq!(conn::build_config(&app).get_channel_binding(), ChannelBinding::Prefer);
        assert_eq!(conn::build_owner_config(&app, &owner).get_channel_binding(), ChannelBinding::Prefer);
        app.sslmode = crate::postgres::PgSslMode::VerifyFull { ca_pem: Vec::new(), server_name: "h".into() };
        assert_eq!(conn::build_config(&app).get_channel_binding(), ChannelBinding::Prefer);
        assert_eq!(conn::build_owner_config(&app, &owner).get_channel_binding(), ChannelBinding::Require);
    }

    #[test]
    fn owner_options_debug_hides_the_password() {
        let o = PgOwnerOptions {
            host: "h".into(),
            port: 1,
            user: "u".into(),
            password: Some("secret-owner-pw".into()),
            statement_timeout: Duration::from_secs(1),
            lock_timeout: Duration::from_secs(1),
        };
        let text = format!("{o:?}");
        assert!(!text.contains("secret-owner-pw") && text.contains("<hidden>"), "{text}");
    }
}
