// SPDX-License-Identifier: MIT OR Apache-2.0
//! The schema work at start: a process with a PostgreSQL store makes or upgrades its schema before it
//! opens the pool. The work runs on one direct session of the owner role, in one transaction, under
//! one advisory lock. It never repairs a schema.
//!
//! The statements of the owner session are named `O1` to `O18` in the doc comments of their constants.

use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, Instant};

use tokio_postgres::Client;

use super::PgOptions;
use super::conn::{self, describe};

/// The schema number of this binary (M).
pub const SCHEMA_VERSION: i32 = 3;

/// The lowest schema number that can use the schema that this binary makes (K).
pub const MIN_READER: i32 = 3;

/// The first schema number that has the column `min_reader`.
pub(super) const FIRST_WINDOW: i32 = 3;

/// The key of the advisory lock of the schema work.
const LOCK_KEY: i64 = 8_532_464_671_393_841_153;

/// The SQL of the full schema 3, for an empty database.
#[doc(hidden)]
pub const BASE_SQL: &str = include_str!("../../schema/base.sql");

/// The SQL of each step of this binary: the step number and its text.
#[doc(hidden)]
pub const STEP_SQL: &[(i32, &str)] =
    &[(2, include_str!("../../schema/step-0002.sql")), (3, include_str!("../../schema/step-0003.sql"))];

/// The tables of the schema: the schema number that adds the table, the name, and the exact rights of the
/// application role.
const TABLES: &[(i32, &str, &[&str])] = &[
    (1, "hune_schema", &["SELECT"]),
    (1, "hune_folders", &["SELECT", "INSERT", "UPDATE", "DELETE"]),
    (1, "hune_dashboards", &["SELECT", "INSERT", "UPDATE", "DELETE"]),
    (1, "hune_versions", &["SELECT", "INSERT", "UPDATE", "DELETE"]),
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
const KEY_TLS: &str = "storage.postgres.tls.ca_file";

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
                .map(|(since, name, rights)| SchemaTable {
                    since: *since,
                    name: (*name).to_owned(),
                    app_privileges: rights.iter().map(|r| (*r).to_owned()).collect(),
                })
                .collect(),
        }
    }

    fn tables_at(&self, version: i32) -> Vec<&SchemaTable> {
        self.tables.iter().filter(|t| t.since <= version).collect()
    }
}

/// O1: recovery and read-only state of the session.
const O1: &str = "SELECT pg_is_in_recovery(), current_setting('transaction_read_only')";
/// O2: encoding of the database.
const O2: &str = "SHOW server_encoding";
/// O3: kind of the relation `public.hune_schema`, and the column `min_reader`.
const O3: &str = "SELECT c.relkind::text,
       EXISTS (SELECT 1 FROM pg_attribute a
                WHERE a.attrelid = c.oid AND a.attname = 'min_reader' AND a.attnum > 0 AND NOT a.attisdropped)
  FROM pg_class c WHERE c.oid = to_regclass('public.hune_schema')";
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
/// O8: flags of the owner role.
const O8: &str = "SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user";
/// O9: the application role, and the two directions of membership.
const O9: &str = "SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1),
       CASE WHEN EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1) THEN pg_has_role(current_user, $1, 'MEMBER') END,
       CASE WHEN EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1) THEN pg_has_role($1, current_user, 'MEMBER') END";
/// O10: owner of the database, and the right CREATE on the database.
const O10: &str =
    "SELECT pg_get_userbyid(d.datdba), d.datdba = (SELECT oid FROM pg_roles WHERE rolname = current_user),
       has_database_privilege(current_user, d.oid, 'CREATE')
  FROM pg_database d WHERE d.datname = current_database()";
/// O11: owner of the schema `public`, and the rights of the owner role on it.
const O11: &str = "SELECT pg_get_userbyid(n.nspowner), pg_has_role(current_user, n.nspowner, 'MEMBER'),
       has_schema_privilege(current_user, n.oid, 'CREATE'), has_schema_privilege(current_user, n.oid, 'USAGE')
  FROM pg_namespace n WHERE n.nspname = 'public'";
/// O12: the user objects: relations, functions, types and schemas that no extension owns.
const O12: &str = "WITH o AS (
  SELECT 'relation' AS kind, n.nspname::text AS ns, c.relname::text AS name, c.relkind::text AS sub,
         pc.relname::text AS parent, c.oid AS oid, 'pg_class'::regclass AS cls
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    LEFT JOIN pg_index i ON i.indexrelid = c.oid LEFT JOIN pg_class pc ON pc.oid = i.indrelid
   WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
  UNION ALL
  SELECT 'function', n.nspname::text, p.proname::text, p.prokind::text, NULL, p.oid, 'pg_proc'::regclass
    FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
   WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
  UNION ALL
  SELECT 'type', n.nspname::text, t.typname::text, t.typtype::text, NULL, t.oid, 'pg_type'::regclass
    FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace
   WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' AND t.typtype <> 'c' AND t.typcategory <> 'A'
  UNION ALL
  SELECT 'schema', n.nspname::text, n.nspname::text, '', NULL, n.oid, 'pg_namespace'::regclass
    FROM pg_namespace n
   WHERE n.nspname !~ '^pg_' AND n.nspname NOT IN ('public', 'information_schema'))
SELECT kind, ns, name, sub, parent FROM o
 WHERE NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = o.cls AND d.objid = o.oid AND d.deptype = 'e')
 ORDER BY kind, ns, name";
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
/// O17: the ACL entries of the schema `public`, of its relations, of its columns and of its functions, for
/// each grantee that is not the owner of the object and not the owner role.
const O17: &str = "WITH me AS (SELECT oid FROM pg_roles WHERE rolname = current_user),
 e AS (
  SELECT 'SCHEMA public' AS object, NULL::text AS col, a.grantee, a.privilege_type AS priv, a.is_grantable AS grantable
    FROM pg_namespace n, LATERAL aclexplode(COALESCE(n.nspacl, acldefault('n', n.nspowner))) a
   WHERE n.nspname = 'public' AND a.grantee <> n.nspowner
  UNION ALL
  SELECT CASE c.relkind WHEN 'S' THEN 'SEQUENCE ' ELSE 'TABLE ' END || 'public.' || quote_ident(c.relname),
         NULL, a.grantee, a.privilege_type, a.is_grantable
    FROM pg_class c, me,
         LATERAL aclexplode(COALESCE(c.relacl, acldefault((CASE c.relkind WHEN 'S' THEN 's' ELSE 'r' END)::\"char\", c.relowner))) a
   WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
     AND c.relowner = me.oid AND a.grantee <> c.relowner
     AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'e')
  UNION ALL
  SELECT 'TABLE public.' || quote_ident(c.relname), quote_ident(t.attname), a.grantee, a.privilege_type, a.is_grantable
    FROM pg_class c, me, pg_attribute t, LATERAL aclexplode(t.attacl) a
   WHERE t.attrelid = c.oid AND t.attacl IS NOT NULL AND NOT t.attisdropped
     AND c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
     AND c.relowner = me.oid AND a.grantee <> c.relowner
     AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'e')
  UNION ALL
  SELECT 'FUNCTION ' || p.oid::regprocedure::text, NULL, a.grantee, a.privilege_type, a.is_grantable
    FROM pg_proc p, me, LATERAL aclexplode(COALESCE(p.proacl, acldefault('f', p.proowner))) a
   WHERE p.pronamespace = 'public'::regnamespace AND p.prokind IN ('f', 'p', 'a', 'w')
     AND p.proowner = me.oid AND a.grantee <> p.proowner
     AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_proc'::regclass AND d.objid = p.oid AND d.deptype = 'e'))
SELECT e.object, e.col, CASE e.grantee WHEN 0 THEN NULL ELSE pg_get_userbyid(e.grantee) END, e.priv, e.grantable
  FROM e, me WHERE e.grantee <> me.oid
 ORDER BY 1, 2, 3, 4";
/// O18: the default privileges of the owner role in the schema `public`.
const O18: &str = "SELECT d.defaclobjtype::text, CASE a.grantee WHEN 0 THEN NULL ELSE pg_get_userbyid(a.grantee) END
  FROM pg_default_acl d, LATERAL aclexplode(d.defaclacl) a
 WHERE d.defaclrole = (SELECT oid FROM pg_roles WHERE rolname = current_user)
   AND d.defaclnamespace = 'public'::regnamespace AND a.grantee <> d.defaclrole";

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

fn ms_text(d: Duration) -> String {
    if d.subsec_millis() == 0 { format!("{} s", d.as_secs()) } else { format!("{} ms", d.as_millis()) }
}

/// Maps the error of a connection attempt.
fn connect_error(e: &tokio_postgres::Error, app: &PgOptions, owner: &PgOwnerOptions) -> SchemaError {
    let text = format!("cannot connect to {}:{} as {}: {}", owner.host, owner.port, owner.user, describe(e));
    let sqlstate = e.code().map(|c| c.code().to_owned());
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

/// Reads the version row. `with_lock_state` is not needed: the read is plain.
async fn read_stored(c: &Client, phase: Phase, owner: &PgOwnerOptions) -> Result<Stored, SchemaError> {
    let map = |e: tokio_postgres::Error| db_error(&e, phase, owner);
    let Some(row) = c.query_opt(O3, &[]).await.map_err(map)? else { return Ok(Stored::NoTable) };
    let kind: String = row.try_get(0).map_err(|e| internal("O3", &e))?;
    let has_column: bool = row.try_get(1).map_err(|e| internal("O3", &e))?;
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
}

impl Found {
    fn label(&self) -> String {
        if self.ns == self.name {
            format!("{} {}", self.kind, self.name)
        } else {
            format!("{} {}.{}", self.kind, self.ns, self.name)
        }
    }
}

async fn user_objects(c: &Client, owner: &PgOwnerOptions) -> Result<Vec<Found>, SchemaError> {
    let rows = c.query(O12, &[]).await.map_err(|e| db_error(&e, Phase::Check, owner))?;
    rows.iter()
        .map(|r| {
            let g = |i: usize| r.try_get::<_, String>(i).map_err(|e| internal("O12", &e));
            Ok(Found {
                kind: g(0)?,
                ns: g(1)?,
                name: g(2)?,
                sub: g(3)?,
                parent: r.try_get(4).map_err(|e| internal("O12", &e))?,
            })
        })
        .collect()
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
        .map(|f| format!("public.{}", f.name))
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

/// Checks that the objects of the database are the tables of schema `version` and their indexes.
/// With `exact` false, other objects are allowed (a newer binary made them).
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
    if !exact {
        return Ok(());
    }
    let foreign: Vec<String> = found
        .iter()
        .filter(|f| {
            let table = f.kind == "relation" && f.ns == "public" && f.sub == "r" && names.contains(&f.name.as_str());
            let index = f.kind == "relation"
                && f.ns == "public"
                && f.sub == "i"
                && f.parent.as_deref().is_some_and(|p| names.contains(&p));
            !(table || index)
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

/// The role checks of step 6 of the start sequence.
async fn check_roles(c: &Client, app: &PgOptions, owner: &PgOwnerOptions) -> Result<(), SchemaError> {
    let map = |e: tokio_postgres::Error| db_error(&e, Phase::Check, owner);
    let row = c.query_one(O8, &[]).await.map_err(map)?;
    let (superuser, bypass): (bool, bool) =
        (row.try_get(0).map_err(|e| internal("O8", &e))?, row.try_get(1).map_err(|e| internal("O8", &e))?);
    if superuser {
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!(
                "{KEY_OWNER} = {}: the owner role is a superuser; the owner role must not be a superuser",
                owner.user
            ),
        ));
    }
    if bypass {
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!("{KEY_OWNER} = {}: the owner role has BYPASSRLS; the owner role must not have it", owner.user),
        ));
    }
    if owner.user == app.user {
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!(
                "{KEY_OWNER} = {}: the owner role is the application role ({KEY_APP}); the two roles must differ",
                owner.user
            ),
        ));
    }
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
    let owner_in_app: Option<bool> = row.try_get(1).map_err(|e| internal("O9", &e))?;
    let app_in_owner: Option<bool> = row.try_get(2).map_err(|e| internal("O9", &e))?;
    if owner_in_app == Some(true) {
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!(
                "{KEY_OWNER} = {}: the owner role is a member of the application role {}; the two roles must be separate",
                owner.user, app.user
            ),
        ));
    }
    if app_in_owner == Some(true) {
        return Err(SchemaError::refused(
            KEY_APP,
            format!(
                "{KEY_APP} = {}: the application role is a member of the owner role {}; the two roles must be separate",
                app.user, owner.user
            ),
        ));
    }
    let row = c.query_one(O10, &[]).await.map_err(map)?;
    let dba: String = row.try_get(0).map_err(|e| internal("O10", &e))?;
    let owns: bool = row.try_get(1).map_err(|e| internal("O10", &e))?;
    let create_db: bool = row.try_get(2).map_err(|e| internal("O10", &e))?;
    if !owns {
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!(
                "{KEY_OWNER} = {}: the owner role lacks ownership of the database {}; its owner is {dba}",
                owner.user, app.database
            ),
        ));
    }
    if !create_db {
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!("{KEY_OWNER} = {}: the owner role lacks CREATE on the database {}", owner.user, app.database),
        ));
    }
    let Some(row) = c.query_opt(O11, &[]).await.map_err(map)? else {
        return Err(SchemaError::refused(
            KEY_DATABASE,
            format!("{KEY_DATABASE} = {}: the schema public does not exist", app.database),
        ));
    };
    let schema_owner: String = row.try_get(0).map_err(|e| internal("O11", &e))?;
    let own_schema: bool = row.try_get(1).map_err(|e| internal("O11", &e))?;
    let create_schema: bool = row.try_get(2).map_err(|e| internal("O11", &e))?;
    if !own_schema {
        return Err(SchemaError::refused(
            KEY_OWNER,
            format!(
                "{KEY_OWNER} = {}: the owner role lacks ownership of the schema public; its owner is {schema_owner}",
                owner.user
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
        items.push(format!("public.{table} (owner {by})"));
    }
    Err(SchemaError::refused(
        KEY_OWNER,
        format!(
            "{KEY_OWNER} = {}: the owner role does not own {}; the owner role must own each table of Hune",
            owner.user,
            list_names(&items)
        ),
    ))
}

/// One ACL entry that the grants must look at.
#[derive(Debug, Clone)]
struct AclRow {
    object: String,
    column: Option<String>,
    grantee: Option<String>,
    privilege: String,
    grantable: bool,
}

/// Builds the statements of the exact list of grants from the ACL entries. `wanted` maps an object to the
/// rights of the application role. It is pure, so the unit tests check it.
fn grant_statements(app: &str, rows: &[AclRow], wanted: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let who = |g: &Option<String>| g.as_ref().map_or_else(|| "PUBLIC".to_owned(), |n| quote_ident(n));
    let mut out = vec!["REVOKE CREATE ON SCHEMA public FROM PUBLIC".to_owned()];
    // Each grantee that is neither the owner nor the application role loses each right.
    let mut revoked = std::collections::BTreeSet::new();
    for r in rows.iter().filter(|r| r.grantee.as_deref() != Some(app)) {
        let key = (r.object.clone(), r.column.clone(), r.grantee.clone());
        if !revoked.insert(key) {
            continue;
        }
        let cols = r.column.as_ref().map_or_else(String::new, |c| format!(" ({c})"));
        out.push(format!("REVOKE ALL{cols} ON {} FROM {} CASCADE", r.object, who(&r.grantee)));
    }
    // The application role has its exact list.
    let app_q = quote_ident(app);
    let mut have: BTreeMap<&str, Vec<&AclRow>> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.grantee.as_deref() == Some(app)) {
        have.entry(r.object.as_str()).or_default().push(r);
    }
    for (object, rows) in &have {
        let list = wanted.get(*object);
        for r in rows {
            let cols = r.column.as_ref().map_or_else(String::new, |c| format!(" ({c})"));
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

/// The exact list of rights of the application role.
fn wanted_rights(plan: &SchemaPlan) -> BTreeMap<String, Vec<String>> {
    let mut wanted = BTreeMap::new();
    wanted.insert("SCHEMA public".to_owned(), vec!["USAGE".to_owned()]);
    for t in plan.tables_at(plan.version) {
        wanted.insert(format!("TABLE public.{}", quote_ident(&t.name)), t.app_privileges.clone());
    }
    wanted
}

/// Step 8: the grants as an exact list.
async fn apply_grants(
    c: &Client,
    plan: &SchemaPlan,
    app: &PgOptions,
    owner: &PgOwnerOptions,
) -> Result<(), SchemaError> {
    let map = |e: tokio_postgres::Error| db_error(&e, Phase::Grants, owner);
    let me: String = c.query_one(O16, &[]).await.map_err(map)?.try_get(0).map_err(|e| internal("O16", &e))?;
    let acl = c.query(O17, &[]).await.map_err(map)?;
    let mut rows = Vec::new();
    for r in &acl {
        rows.push(AclRow {
            object: r.try_get(0).map_err(|e| internal("O17", &e))?,
            column: r.try_get(1).map_err(|e| internal("O17", &e))?,
            grantee: r.try_get(2).map_err(|e| internal("O17", &e))?,
            privilege: r.try_get(3).map_err(|e| internal("O17", &e))?,
            grantable: r.try_get(4).map_err(|e| internal("O17", &e))?,
        });
    }
    let mut statements = grant_statements(&app.user, &rows, &wanted_rights(plan));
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
    c.batch_execute(&statements.join(";\n")).await.map_err(map)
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
    let direct = conn::connect_owner(app, owner, &tls).await.map_err(|e| connect_error(&e, app, owner))?;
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
    c.query_one(O7, &[&LOCK_KEY]).await.map_err(map(Phase::Lock))?;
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
            check_objects(plan, n.min(plan.version), &found, db, n <= plan.version)?;
            check_owned(c, plan, n.min(plan.version), owner).await?;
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

    fn row(object: &str, column: Option<&str>, grantee: Option<&str>, privilege: &str, grantable: bool) -> AclRow {
        AclRow {
            object: object.to_owned(),
            column: column.map(str::to_owned),
            grantee: grantee.map(str::to_owned),
            privilege: privilege.to_owned(),
            grantable,
        }
    }

    #[test]
    fn quote_ident_doubles_quotes() {
        assert_eq!(quote_ident("a\"b"), "\"a\"\"b\"");
        assert_eq!(quote_ident("hune_app"), "\"hune_app\"");
    }

    #[test]
    fn grants_are_the_exact_list() {
        let plan = SchemaPlan::current();
        let wanted = wanted_rights(&plan);
        // Nothing granted yet: one grant for each object.
        let s = grant_statements("app", &[], &wanted);
        assert_eq!(s[0], "REVOKE CREATE ON SCHEMA public FROM PUBLIC");
        assert!(s.contains(&"GRANT USAGE ON SCHEMA public TO \"app\"".to_owned()), "{s:?}");
        assert!(s.contains(&"GRANT SELECT ON TABLE public.\"hune_schema\" TO \"app\"".to_owned()), "{s:?}");
        assert!(
            s.contains(&"GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.\"hune_folders\" TO \"app\"".to_owned())
        );
        // Everything granted: only the revoke of the first statement stays.
        let mut rows = vec![row("SCHEMA public", None, Some("app"), "USAGE", false)];
        for (obj, rights) in &wanted {
            if obj.starts_with("TABLE") {
                for r in rights {
                    rows.push(row(obj, None, Some("app"), r, false));
                }
            }
        }
        assert_eq!(grant_statements("app", &rows, &wanted), vec!["REVOKE CREATE ON SCHEMA public FROM PUBLIC"]);
    }

    #[test]
    fn grants_remove_what_is_not_in_the_list() {
        let plan = SchemaPlan::current();
        let wanted = wanted_rights(&plan);
        let rows = vec![
            row("TABLE public.\"hune_schema\"", None, Some("app"), "SELECT", true),
            row("TABLE public.\"hune_schema\"", None, Some("app"), "INSERT", false),
            row("TABLE public.\"hune_folders\"", None, None, "SELECT", false),
            row("TABLE public.\"hune_folders\"", None, Some("other"), "SELECT", false),
            row("TABLE public.\"hune_folders\"", Some("\"title\""), Some("app"), "UPDATE", false),
            row("SCHEMA public", None, Some("app"), "CREATE", false),
        ];
        let s = grant_statements("app", &rows, &wanted);
        let has = |t: &str| s.iter().any(|x| x == t);
        assert!(has("REVOKE GRANT OPTION FOR SELECT ON TABLE public.\"hune_schema\" FROM \"app\" CASCADE"), "{s:?}");
        assert!(has("REVOKE INSERT ON TABLE public.\"hune_schema\" FROM \"app\" CASCADE"), "{s:?}");
        assert!(has("REVOKE ALL ON TABLE public.\"hune_folders\" FROM PUBLIC CASCADE"), "{s:?}");
        assert!(has("REVOKE ALL ON TABLE public.\"hune_folders\" FROM \"other\" CASCADE"), "{s:?}");
        assert!(has("REVOKE UPDATE (\"title\") ON TABLE public.\"hune_folders\" FROM \"app\" CASCADE"), "{s:?}");
        assert!(has("REVOKE CREATE ON SCHEMA public FROM \"app\" CASCADE"), "{s:?}");
        assert!(has("GRANT USAGE ON SCHEMA public TO \"app\""), "{s:?}");
    }

    const _: () = assert!(MIN_READER <= SCHEMA_VERSION);

    #[test]
    fn every_table_has_rights_and_a_step_number() {
        let plan = SchemaPlan::current();
        assert!(plan.tables.iter().all(|t| !t.app_privileges.is_empty()));
        assert_eq!(plan.steps.iter().map(|s| s.version).collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(plan.version, SCHEMA_VERSION);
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
