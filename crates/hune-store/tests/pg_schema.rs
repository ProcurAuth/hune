// SPDX-License-Identifier: MIT OR Apache-2.0
//! The tests of the schema work at start (`prepare_schema`) on a real PostgreSQL server: the
//! classification of a database, the refusals, the concurrency, the grants and the window of the
//! readers. Each test makes its own roles and its own databases, so the tests run in parallel and a
//! second run on the same server finds no leftover.
//!
//! The tests are ignored without a server: run `tests/ci/store-pg.sh`.
#![cfg(feature = "conformance")]

mod pg_support;

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use hune_store::conformance::pg::PgTestConfig;
use hune_store::conformance::{doc, fid, meta};
use hune_store::postgres::prepare_schema_with;
use hune_store::postgres::schema::{STEP_SQL, SchemaPlan, SchemaStep, SchemaTable};
use hune_store::{
    AnyStore, FolderTitle, PgOpenErrorKind, PgOptions, PgOwnerOptions, PgStore, SchemaError, SchemaErrorKind,
    SchemaEvent, Store, VersionKind, prepare_schema,
};
use pg_support::config;
use tokio_postgres::NoTls;

const PW: &str = "test-pw";
const LOCK_KEY: i64 = 8_532_464_671_393_841_153;
const RELEASED_1: &str = include_str!("fixtures/released/0001.sql");
const RELEASED_2: &str = include_str!("fixtures/released/0002.sql");
const DML_2: &str = include_str!("fixtures/dml/schema-2.sql");
const DML_3: &str = include_str!("fixtures/dml/schema-3.sql");

/// One session on a database, with the task of its connection.
struct Conn {
    client: tokio_postgres::Client,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn connect(cfg: &PgTestConfig, db: &str, user: &str, password: &str) -> Conn {
    let mut c = tokio_postgres::Config::new();
    c.host(&cfg.host).port(cfg.port).user(user).password(password).dbname(db);
    let (client, conn) = c.connect(NoTls).await.expect("connection");
    Conn { client, task: tokio::spawn(async move { drop(conn.await) }) }
}

/// The roles and the databases of one test.
struct Ctx {
    cfg: PgTestConfig,
    db: String,
    owner: String,
    app: String,
    tag: String,
    dbs: Vec<String>,
}

impl Ctx {
    /// Makes an owner role, an application role and a database that the owner role owns.
    async fn new(tag: &str) -> Ctx {
        let base = config();
        let pid = std::process::id();
        let (owner, app) = (format!("hs{pid}_{tag}_o"), format!("hs{pid}_{tag}_a"));
        let admin = base.admin("postgres").await;
        for r in [&owner, &app] {
            admin.client.batch_execute(&format!("DROP ROLE IF EXISTS \"{r}\"")).await.expect("drop stale role");
            admin.client.batch_execute(&format!("CREATE ROLE \"{r}\" LOGIN PASSWORD '{PW}'")).await.expect("role");
        }
        drop(admin);
        let cfg = PgTestConfig {
            owner_user: owner.clone(),
            owner_password: PW.to_owned(),
            app_user: app.clone(),
            app_password: PW.to_owned(),
            ..base
        };
        let mut ctx = Ctx { cfg, db: String::new(), owner, app, tag: tag.to_owned(), dbs: Vec::new() };
        ctx.db = ctx.database("main").await;
        ctx
    }

    /// Makes another empty database that the owner role owns.
    async fn database(&mut self, suffix: &str) -> String {
        let name = format!("hs{}_{}_{suffix}", std::process::id(), self.tag);
        self.cfg.empty_database(&name).await;
        self.dbs.push(name.clone());
        name
    }

    fn app_options(&self, db: &str) -> PgOptions {
        self.cfg.app_options(db, 100)
    }

    fn owner_options(&self) -> PgOwnerOptions {
        self.cfg.owner_options()
    }

    async fn admin(&self, db: &str) -> Conn {
        connect(&self.cfg, db, &self.cfg.admin_user, &self.cfg.admin_password).await
    }

    async fn as_owner(&self, db: &str) -> Conn {
        connect(&self.cfg, db, &self.owner, PW).await
    }

    async fn as_app(&self, db: &str) -> Conn {
        connect(&self.cfg, db, &self.app, PW).await
    }

    async fn prepare(&self, db: &str) -> Result<Vec<SchemaEvent>, SchemaError> {
        self.prepare_with(db, &SchemaPlan::current()).await
    }

    async fn prepare_with(&self, db: &str, plan: &SchemaPlan) -> Result<Vec<SchemaEvent>, SchemaError> {
        let mut events = Vec::new();
        prepare_schema_with(&self.app_options(db), &self.owner_options(), plan, &mut |e| events.push(e)).await?;
        Ok(events)
    }

    /// Makes a database as 0.3.4 made it: the grants of 5.25 with the default privileges, then the released
    /// SQL of the steps up to `version`, run by the owner role. It holds rows.
    async fn legacy(&mut self, suffix: &str, version: i32) -> String {
        let db = self.database(suffix).await;
        let admin = self.admin(&db).await;
        let (o, a) = (&self.owner, &self.app);
        admin
            .client
            .batch_execute(&format!(
                "GRANT CREATE, USAGE ON SCHEMA public TO \"{o}\"; GRANT USAGE ON SCHEMA public TO \"{a}\"; \
                 ALTER DEFAULT PRIVILEGES FOR ROLE \"{o}\" IN SCHEMA public \
                 GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO \"{a}\""
            ))
            .await
            .expect("grants of 5.25");
        let owner = self.as_owner(&db).await;
        owner.client.batch_execute(&format!("BEGIN; {RELEASED_1}; COMMIT")).await.expect("released step 1");
        if version >= 2 {
            owner.client.batch_execute(&format!("BEGIN; {RELEASED_2}; COMMIT")).await.expect("released step 2");
        }
        drop(owner);
        let h = "0123456789abcdef".repeat(4);
        let ts = "'2026-01-02 03:04:05.678+00'";
        let mut sql = format!(
            "INSERT INTO hune_folders VALUES ('f1', 'Folder 1', {ts}, {ts}), ('f2', 'Folder 2', {ts}, {ts});
             INSERT INTO hune_dashboards (uid, folder_id, version, etag, format_version, title, document, updated_at, updated_by)
               VALUES ('d1', 'f1', 2, '{h}', 3, 'D one', '{{\"a\":1}}', {ts}, 'alice'),
                      ('d2', 'f2', 1, '{h}', 3, 'D two', '{{\"b\":\"\u{e9}\"}}', {ts}, 'bob');
             INSERT INTO hune_versions (uid, version, kind, folder_id, document, etag, saved_at, saved_by, message, save_id)
               VALUES ('d1', 1, 'create', 'f1', '{{\"a\":0}}', '{h}', {ts}, 'alice', 'first', '11111111-1111-4111-8111-111111111111'),
                      ('d1', 2, 'save', 'f1', '{{\"a\":1}}', '{h}', {ts}, 'alice', '', NULL),
                      ('d2', 1, 'create', 'f2', '{{\"b\":\"\u{e9}\"}}', '{h}', {ts}, 'bob', 'm', NULL);"
        );
        if version >= 2 {
            sql.push_str(&format!(
                "INSERT INTO hune_dashboards (uid, folder_id, version, etag, format_version, title, document, updated_at, updated_by)
                   VALUES ('d3', NULL, 1, '{h}', 3, 'No folder', '{{}}', {ts}, 'carol');
                 INSERT INTO hune_versions (uid, version, kind, folder_id, document, etag, saved_at, saved_by, message, save_id)
                   VALUES ('d3', 1, 'create', NULL, '{{}}', '{h}', {ts}, 'carol', '', NULL),
                          ('d4', 1, 'delete', NULL, NULL, NULL, {ts}, 'carol', 'gone', NULL);"
            ));
        }
        admin.client.batch_execute(&sql).await.expect("rows");
        db
    }

    /// Drops the databases and the roles.
    async fn finish(self) {
        let admin = self.cfg.admin("postgres").await;
        for db in &self.dbs {
            admin.client.batch_execute(&format!("DROP DATABASE IF EXISTS \"{db}\" WITH (FORCE)")).await.ok();
        }
        for r in [&self.owner, &self.app] {
            admin.client.batch_execute(&format!("DROP ROLE IF EXISTS \"{r}\"")).await.ok();
        }
    }
}

/// The text of every row of the three data tables, in key order.
async fn rows(c: &Conn) -> Vec<String> {
    let mut out = Vec::new();
    for q in [
        "SELECT t::text FROM public.hune_folders t ORDER BY t.id COLLATE \"C\"",
        "SELECT t::text FROM public.hune_dashboards t ORDER BY t.uid COLLATE \"C\"",
        "SELECT t::text FROM public.hune_versions t ORDER BY t.uid COLLATE \"C\", t.version",
    ] {
        for r in c.client.query(q, &[]).await.expect("rows") {
            out.push(r.get::<_, String>(0));
        }
    }
    out
}

/// The version row: N, K, and the transaction id of the row (it changes when the row changes).
async fn version_row(c: &Conn) -> (i32, Option<i32>, String) {
    let has: bool = c
        .client
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM pg_attribute WHERE attrelid = 'public.hune_schema'::regclass \
             AND attname = 'min_reader' AND NOT attisdropped)",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    let q = if has {
        "SELECT version, min_reader, xmin::text FROM public.hune_schema"
    } else {
        "SELECT version, NULL::int, xmin::text FROM public.hune_schema"
    };
    let r = c.client.query_one(q, &[]).await.unwrap();
    (r.get(0), r.get(1), r.get(2))
}

/// The catalog of the schema `public`: tables with owners, columns, constraints and indexes.
async fn catalog(c: &Conn) -> Vec<String> {
    let mut out = Vec::new();
    let queries = [
        "SELECT 'table ' || c.relname || ' ' || c.relkind::text || ' ' || pg_get_userbyid(c.relowner)
           FROM pg_class c WHERE c.relnamespace = 'public'::regnamespace AND c.relkind NOT IN ('i', 'I') ORDER BY 1",
        "SELECT 'column ' || c.relname || ' ' || a.attnum || ' ' || a.attname || ' ' || format_type(a.atttypid, a.atttypmod)
                || ' notnull=' || a.attnotnull || ' default=' || COALESCE(pg_get_expr(d.adbin, d.adrelid), '-')
           FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
          WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r' AND a.attnum > 0 AND NOT a.attisdropped ORDER BY 1",
        "SELECT 'constraint ' || conrelid::regclass::text || ' ' || conname || ' ' || contype::text || ' ' || pg_get_constraintdef(oid)
           FROM pg_constraint WHERE connamespace = 'public'::regnamespace ORDER BY 1",
        "SELECT 'index ' || tablename || ' ' || indexname || ' ' || indexdef FROM pg_indexes WHERE schemaname = 'public' ORDER BY 1",
    ];
    for q in queries {
        for r in c.client.query(q, &[]).await.expect("catalog") {
            out.push(r.get::<_, String>(0));
        }
    }
    out
}

/// Every ACL entry of the schema `public`, of its tables, columns and default privileges, for each grantee
/// that is not the owner of the object. One text for each privilege.
async fn acl(c: &Conn, owner: &str) -> BTreeSet<String> {
    let q = "WITH me AS (SELECT COALESCE((SELECT oid FROM pg_roles WHERE rolname = $1), 0) AS oid)
             SELECT x FROM me, (SELECT a.grantee AS g, 'schema public ' || CASE a.grantee WHEN 0 THEN 'PUBLIC' ELSE pg_get_userbyid(a.grantee) END || ' ' || a.privilege_type
               FROM pg_namespace n, LATERAL aclexplode(COALESCE(n.nspacl, acldefault('n', n.nspowner))) a
              WHERE n.nspname = 'public' AND a.grantee <> n.nspowner
             UNION ALL
             SELECT a.grantee, 'table ' || c.relname || ' ' || CASE a.grantee WHEN 0 THEN 'PUBLIC' ELSE pg_get_userbyid(a.grantee) END || ' ' || a.privilege_type
               FROM pg_class c, LATERAL aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) a
              WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r' AND a.grantee <> c.relowner
             UNION ALL
             SELECT a.grantee, 'column ' || c.relname || '.' || t.attname || ' ' || CASE a.grantee WHEN 0 THEN 'PUBLIC' ELSE pg_get_userbyid(a.grantee) END || ' ' || a.privilege_type
               FROM pg_class c JOIN pg_attribute t ON t.attrelid = c.oid, LATERAL aclexplode(t.attacl) a
              WHERE c.relnamespace = 'public'::regnamespace AND t.attacl IS NOT NULL
             UNION ALL
             SELECT a.grantee, 'default ' || d.defaclobjtype::text || ' ' || CASE a.grantee WHEN 0 THEN 'PUBLIC' ELSE pg_get_userbyid(a.grantee) END || ' ' || a.privilege_type
               FROM pg_default_acl d, LATERAL aclexplode(d.defaclacl) a
              WHERE d.defaclnamespace = 'public'::regnamespace AND a.grantee <> d.defaclrole) t(g, x)
             WHERE t.g <> me.oid";
    c.client.query(q, &[&owner]).await.expect("acl").iter().map(|r| r.get::<_, String>(0)).collect()
}

fn kinds(events: &[SchemaEvent]) -> Vec<&'static str> {
    events
        .iter()
        .map(|e| match e {
            SchemaEvent::Plan { .. } => "plan",
            SchemaEvent::Created { .. } => "created",
            SchemaEvent::Migrated { .. } => "migrated",
            SchemaEvent::Current { .. } => "current",
        })
        .collect()
}

/// A plan with the schema number 4 and the step 4 `sql`. The step makes the table `hune_sp`.
fn plan4(sql: &str, min_reader: i32) -> SchemaPlan {
    let mut plan = SchemaPlan::current();
    plan.version = 4;
    plan.min_reader = min_reader;
    plan.steps.push(SchemaStep { version: 4, sql: sql.to_owned() });
    plan.tables.push(SchemaTable { since: 4, name: "hune_sp".to_owned(), app_privileges: Vec::new() });
    plan
}

const STEP_4: &str = "CREATE TABLE public.hune_sp (id integer); CREATE INDEX hune_sp_id ON public.hune_sp (id)";

fn expect_refused(r: Result<Vec<SchemaEvent>, SchemaError>, key: &str, needles: &[&str]) -> SchemaError {
    let e = r.expect_err("the run must be refused");
    assert_eq!(e.kind, SchemaErrorKind::Refused, "{e}");
    assert_eq!(e.key, key, "{e}");
    for n in needles {
        assert!(e.message.contains(n), "the message must hold {n:?}: {e}");
    }
    e
}

// ---------------------------------------------------------------------------------------------
// The four classes of a database with a Hune schema, and the empty database.
// ---------------------------------------------------------------------------------------------

/// An empty database owned by the owner role: the full schema, the version row 3/3, the events Plan and Created.
/// Old code: `migrate_store` made version 2 without `min_reader` and without grants (the platform made them), and
/// `serve` stopped on an empty database. The API `prepare_schema` did not exist.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn empty_store_is_created() {
    let ctx = Ctx::new("empty").await;
    let events = ctx.prepare(&ctx.db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "created"], "{events:?}");
    match &events[0] {
        SchemaEvent::Plan { from, to, min_reader, steps, wal_lsn } => {
            assert_eq!((*from, *to, *min_reader), (0, 3, 3));
            assert!(steps.is_empty(), "a new schema runs no step");
            let (hi, lo) = wal_lsn.split_once('/').expect("an LSN has a slash");
            assert!(u64::from_str_radix(hi, 16).is_ok() && u64::from_str_radix(lo, 16).is_ok(), "{wal_lsn}");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(events[1], SchemaEvent::Created { to: 3, min_reader: 3, .. }), "{events:?}");
    let admin = ctx.admin(&ctx.db).await;
    assert_eq!(version_row(&admin).await.0, 3);
    assert_eq!(version_row(&admin).await.1, Some(3));
    let owner: String = admin
        .client
        .query_one("SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'public.hune_dashboards'::regclass", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(owner, ctx.owner, "the owner role owns the tables");
    // The application role starts, and the role check of serve passes.
    PgStore::open(ctx.app_options(&ctx.db)).await.expect("the application role opens the new schema");
    ctx.finish().await;
}

/// The same version: nothing changes in the schema or in the version row, and the grants run again.
/// Old code: no such start existed; `migrate_store` never touched the grants.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn same_version_is_current_and_the_grants_run_again() {
    let ctx = Ctx::new("same").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let admin = ctx.admin(&ctx.db).await;
    let before = (version_row(&admin).await, catalog(&admin).await);
    let app = &ctx.app;
    admin
        .client
        .batch_execute(&format!(
            "GRANT INSERT, UPDATE ON public.hune_schema TO \"{app}\"; GRANT SELECT ON public.hune_folders TO PUBLIC; \
             GRANT UPDATE (title) ON public.hune_folders TO \"{app}\""
        ))
        .await
        .unwrap();
    let events = ctx.prepare(&ctx.db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "current"], "{events:?}");
    assert!(matches!(events[1], SchemaEvent::Current { version: 3, min_reader: 3, binary: 3, .. }), "{events:?}");
    let after = (version_row(&admin).await, catalog(&admin).await);
    assert_eq!(before, after, "the version row (with its xmin) and the catalog stay as they were");
    let acl = acl(&admin, &ctx.owner).await;
    assert!(!acl.contains(&format!("table hune_schema {app} INSERT")), "{acl:?}");
    assert!(!acl.iter().any(|a| a.contains("PUBLIC") && a.starts_with("table")), "{acl:?}");
    assert!(!acl.iter().any(|a| a.starts_with("column")), "{acl:?}");
    assert!(acl.contains(&format!("table hune_schema {app} SELECT")), "{acl:?}");
    ctx.finish().await;
}

/// An older store with rows, made by the released SQL as 0.3.4 made it, at version 1 and at version 2: upgraded
/// to 3, the rows byte-identical, the catalog the same as the one of a new store, the grants exact.
/// Old code: `migrate_store` stopped at version 2; with `serve` of 0.3.4 a store at 3 is refused ("newer").
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn older_store_with_rows_is_upgraded() {
    for from in [1, 2] {
        let mut ctx = Ctx::new(&format!("old{from}")).await;
        let db = ctx.legacy("legacy", from).await;
        let admin = ctx.admin(&db).await;
        let rows_before = rows(&admin).await;
        assert!(rows_before.len() >= 7, "{rows_before:?}");
        let events = ctx.prepare(&db).await.unwrap();
        let want: Vec<&str> = if from == 1 { vec!["plan", "migrated", "migrated"] } else { vec!["plan", "migrated"] };
        assert_eq!(kinds(&events), want, "{events:?}");
        match &events[0] {
            SchemaEvent::Plan { from: f, to, steps, .. } => {
                assert_eq!((*f, *to), (from, 3));
                assert_eq!(*steps, if from == 1 { vec![2, 3] } else { vec![3] });
            }
            other => panic!("{other:?}"),
        }
        let migrated: Vec<(i32, i32, i32)> = events
            .iter()
            .filter_map(|e| match e {
                SchemaEvent::Migrated { from, to, step, .. } => Some((*from, *to, *step)),
                _ => None,
            })
            .collect();
        assert_eq!(migrated, if from == 1 { vec![(1, 2, 2), (2, 3, 3)] } else { vec![(2, 3, 3)] });
        assert_eq!(rows(&admin).await, rows_before, "the rows are byte-identical (from {from})");
        let vr = version_row(&admin).await;
        assert_eq!((vr.0, vr.1), (3, Some(3)));
        // The catalog is the one of a new store.
        let fresh = ctx.database("fresh").await;
        ctx.prepare(&fresh).await.unwrap();
        let fresh_admin = ctx.admin(&fresh).await;
        assert_eq!(catalog(&admin).await, catalog(&fresh_admin).await, "catalog after the upgrade from {from}");
        // The grants are the exact list: the default privileges of 5.25 are gone too.
        assert_eq!(
            acl(&admin, &ctx.owner).await,
            acl(&fresh_admin, &ctx.owner).await,
            "grants after the upgrade from {from}"
        );
        PgStore::open(ctx.app_options(&db)).await.expect("the new binary opens the upgraded store");
        drop((admin, fresh_admin));
        ctx.finish().await;
    }
}

/// The catalog of `base.sql` is the catalog of the released step 1, the released step 2 and the step 3.
/// Old code: `base.sql` did not exist.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn base_sql_makes_the_catalog_of_the_released_steps() {
    let mut ctx = Ctx::new("base").await;
    let released = ctx.database("released").await;
    {
        let owner = ctx.as_owner(&released).await;
        owner.client.batch_execute(&format!("BEGIN; {RELEASED_1}; COMMIT")).await.unwrap();
        owner.client.batch_execute(&format!("BEGIN; {RELEASED_2}; COMMIT")).await.unwrap();
        let step3 = STEP_SQL.iter().find(|s| s.0 == 3).expect("step 3").1;
        owner.client.batch_execute(&format!("BEGIN; {step3}; COMMIT")).await.unwrap();
    }
    let made = ctx.database("made").await;
    ctx.prepare(&made).await.unwrap();
    let a = catalog(&ctx.admin(&released).await).await;
    let b = catalog(&ctx.admin(&made).await).await;
    assert!(a.len() > 40, "the catalog is read: {} lines", a.len());
    assert_eq!(a, b);
    ctx.finish().await;
}

/// A newer schema inside the window: an old binary (M = 3, plan of this binary) finds N = 4, K = 3. It changes
/// nothing, and it does not run the grants. A binary of M = 4 runs them.
/// Old code: `serve` of 0.3.4 refused any schema above its own version.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn newer_version_inside_the_window_is_current_without_grants() {
    let ctx = Ctx::new("window").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let new_binary = plan4(STEP_4, 3);
    let events = ctx.prepare_with(&ctx.db, &new_binary).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "migrated"], "{events:?}");
    let admin = ctx.admin(&ctx.db).await;
    let app = ctx.app.clone();
    admin.client.batch_execute(&format!("GRANT INSERT ON public.hune_schema TO \"{app}\"")).await.unwrap();
    let before = (version_row(&admin).await, catalog(&admin).await, acl(&admin, &ctx.owner).await);
    assert_eq!((before.0.0, before.0.1), (4, Some(3)));
    let events = ctx.prepare(&ctx.db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "current"], "{events:?}");
    assert!(matches!(events[1], SchemaEvent::Current { version: 4, min_reader: 3, binary: 3, .. }), "{events:?}");
    let after = (version_row(&admin).await, catalog(&admin).await, acl(&admin, &ctx.owner).await);
    assert_eq!(before, after, "an old binary changes neither the schema, nor the version row, nor the grants");
    assert!(after.2.contains(&format!("table hune_schema {app} INSERT")), "no grants run");
    // The old binary opens the store with the application role.
    PgStore::open_expecting(ctx.app_options(&ctx.db), 3).await.expect("M = 3 opens N = 4 with K = 3");
    // A binary of M = 4 runs the grants again.
    let events = ctx.prepare_with(&ctx.db, &new_binary).await.unwrap();
    assert!(matches!(events[1], SchemaEvent::Current { version: 4, binary: 4, .. }), "{events:?}");
    assert!(!acl(&admin, &ctx.owner).await.contains(&format!("table hune_schema {app} INSERT")));
    ctx.finish().await;
}

/// The schema is outside the window (K = 4 above M = 3): refused. The message gives N, K and M.
/// Old code: `migrate_store` gave "newer than this binary" for N alone; no window existed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn outside_the_window_is_refused() {
    let ctx = Ctx::new("outside").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let admin = ctx.admin(&ctx.db).await;
    admin.client.execute("UPDATE public.hune_schema SET version = 5, min_reader = 4", &[]).await.unwrap();
    let before = rows(&admin).await;
    let e = expect_refused(
        ctx.prepare(&ctx.db).await,
        "storage.postgres.database",
        &[
            "outside the window",
            "database schema number is 5",
            "min_reader is 4",
            "schema number 3",
            "schema number 4 or newer",
        ],
    );
    assert!(!e.message.contains("migrate-store"), "{e}");
    let open = PgStore::open(ctx.app_options(&ctx.db)).await.unwrap_err();
    assert_eq!(open.kind, PgOpenErrorKind::SchemaNewer, "{open}");
    assert!(open.message.contains("min_reader is 4") && open.message.contains("schema number 3"), "{open}");
    assert_eq!(rows(&admin).await, before);
    ctx.finish().await;
}

/// A partial schema: some `hune_*` tables without `hune_schema`; `min_reader` null at N = 3; a missing table;
/// a version row that is missing. Each one is refused, and nothing is repaired.
/// Old code: `migrate_store` made `hune_schema` and failed on "relation already exists" in the middle of step 1.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn partial_schema_is_refused() {
    let mut ctx = Ctx::new("partial").await;
    // Tables without the table of the version.
    let a = ctx.database("a").await;
    ctx.as_owner(&a)
        .await
        .client
        .batch_execute("CREATE TABLE public.hune_folders (id text PRIMARY KEY)")
        .await
        .unwrap();
    expect_refused(
        ctx.prepare(&a).await,
        "storage.postgres.database",
        &["partial Hune schema", "hune_folders", "hune_schema does not exist"],
    );
    let still: bool = ctx
        .admin(&a)
        .await
        .client
        .query_one("SELECT to_regclass('public.hune_schema') IS NULL", &[])
        .await
        .unwrap()
        .get(0);
    assert!(still, "nothing is repaired");
    // min_reader null at N = 3.
    let b = ctx.database("b").await;
    ctx.prepare(&b).await.unwrap();
    ctx.admin(&b).await.client.execute("UPDATE public.hune_schema SET min_reader = NULL", &[]).await.unwrap();
    expect_refused(
        ctx.prepare(&b).await,
        "storage.postgres.database",
        &["partial Hune schema", "min_reader is null or missing"],
    );
    // A table of the schema is missing.
    let c = ctx.database("c").await;
    ctx.prepare(&c).await.unwrap();
    ctx.admin(&c).await.client.batch_execute("DROP TABLE public.hune_versions").await.unwrap();
    expect_refused(
        ctx.prepare(&c).await,
        "storage.postgres.database",
        &["partial Hune schema", "hune_versions", "is missing"],
    );
    // The version row is missing.
    let d = ctx.database("d").await;
    ctx.prepare(&d).await.unwrap();
    ctx.admin(&d).await.client.batch_execute("DELETE FROM public.hune_schema").await.unwrap();
    expect_refused(ctx.prepare(&d).await, "storage.postgres.database", &["partial Hune schema", "no version row"]);
    ctx.finish().await;
}

/// A foreign object in the schema public, with or without a Hune schema: refused, and the message names it.
/// Old code: `migrate_store` made the Hune tables beside the foreign objects.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn foreign_objects_are_refused() {
    let mut ctx = Ctx::new("foreign").await;
    let cases = [
        ("CREATE TABLE public.foreign_x (id int)", "foreign_x"),
        ("CREATE VIEW public.foreign_v AS SELECT 1 AS one", "foreign_v"),
        ("CREATE SEQUENCE public.foreign_s", "foreign_s"),
        ("CREATE FUNCTION public.foreign_f() RETURNS int LANGUAGE sql AS 'SELECT 1'", "foreign_f"),
        ("CREATE TYPE public.foreign_t AS ENUM ('a')", "foreign_t"),
        ("CREATE SCHEMA foreign_n", "foreign_n"),
    ];
    for (i, (sql, name)) in cases.iter().enumerate() {
        let db = ctx.database(&format!("e{i}")).await;
        ctx.admin(&db).await.client.batch_execute(sql).await.unwrap();
        expect_refused(
            ctx.prepare(&db).await,
            "storage.postgres.database",
            &["no Hune schema and holds other objects", name],
        );
        let made: bool = ctx
            .admin(&db)
            .await
            .client
            .query_one("SELECT to_regclass('public.hune_schema') IS NOT NULL", &[])
            .await
            .unwrap()
            .get(0);
        assert!(!made, "nothing is made beside {name}");
    }
    // A foreign table beside a Hune schema.
    let db = ctx.database("beside").await;
    ctx.prepare(&db).await.unwrap();
    ctx.admin(&db).await.client.batch_execute("CREATE TABLE public.foreign_y (id int)").await.unwrap();
    expect_refused(
        ctx.prepare(&db).await,
        "storage.postgres.database",
        &["schema 3 does not have", "relation public.foreign_y"],
    );
    // A table of Hune that another role owns.
    let db = ctx.database("owned").await;
    ctx.prepare(&db).await.unwrap();
    ctx.admin(&db).await.client.batch_execute("ALTER TABLE public.hune_folders OWNER TO postgres").await.unwrap();
    expect_refused(
        ctx.prepare(&db).await,
        "storage.postgres.owner.user",
        &["does not own", "public.hune_folders", "owner postgres"],
    );
    ctx.finish().await;
}

/// A database that another role owns: refused, and the message names "ownership of the database".
/// Old code: `migrate_store` did not look at the owner of the database.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn database_owned_by_another_role_is_refused() {
    let mut ctx = Ctx::new("dbowner").await;
    let db = ctx.database("other").await;
    ctx.admin("postgres")
        .await
        .client
        .batch_execute(&format!("ALTER DATABASE \"{db}\" OWNER TO postgres"))
        .await
        .unwrap();
    expect_refused(
        ctx.prepare(&db).await,
        "storage.postgres.owner.user",
        &["ownership of the database", &db, "its owner is postgres"],
    );
    // An existing store in a database that the owner role lost.
    let db = ctx.database("lost").await;
    ctx.prepare(&db).await.unwrap();
    ctx.admin("postgres")
        .await
        .client
        .batch_execute(&format!("ALTER DATABASE \"{db}\" OWNER TO postgres"))
        .await
        .unwrap();
    expect_refused(ctx.prepare(&db).await, "storage.postgres.owner.user", &["ownership of the database"]);
    ctx.finish().await;
}

/// A standby: the owner connection reaches a server in recovery. Refused with a clear message.
/// Old code: `migrate_store` had no such check and failed on the first write ("read-only transaction").
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn standby_is_refused() {
    let cfg = config();
    let host = std::env::var("HUNE_TEST_PG_STANDBY_HOST").expect("HUNE_TEST_PG_STANDBY_HOST: run tests/ci/store-pg.sh");
    let port: u16 = std::env::var("HUNE_TEST_PG_STANDBY_PORT").expect("HUNE_TEST_PG_STANDBY_PORT").parse().unwrap();
    let mut owner = cfg.owner_options();
    owner.host = host.clone();
    owner.port = port;
    let mut app = cfg.app_options("postgres", 100);
    app.host = host;
    app.port = port;
    let e = prepare_schema(&app, &owner, &mut |_| {}).await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Refused, "{e}");
    assert_eq!(e.key, "storage.postgres.owner.host", "{e}");
    assert!(e.message.contains("in recovery") && e.message.contains("must reach the primary"), "{e}");
    // The replica really is a standby.
    let mut standby = tokio_postgres::Config::new();
    standby.host(&owner.host).port(port).user(&cfg.admin_user).password(&cfg.admin_password).dbname("postgres");
    let (client, conn) = standby.connect(NoTls).await.expect("admin on the standby");
    let task = tokio::spawn(async move { drop(conn.await) });
    let rec: bool = client.query_one("SELECT pg_is_in_recovery()", &[]).await.unwrap().get(0);
    assert!(rec, "the standby container must be in recovery");
    task.abort();
}

/// Four replicas start together on an empty database: one makes the schema, the three others find it current.
/// Old code: the second `migrate-store` stopped with "another hune migrate-store holds the lock".
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn replicas_start_together() {
    let ctx = Ctx::new("together").await;
    let mut plan = SchemaPlan::current();
    plan.base = format!("{} SELECT pg_catalog.pg_sleep(1);", plan.base);
    let mut tasks = Vec::new();
    for _ in 0..4 {
        let (app, owner, plan) = (ctx.app_options(&ctx.db), ctx.owner_options(), plan.clone());
        tasks.push(tokio::spawn(async move {
            let mut events = Vec::new();
            prepare_schema_with(&app, &owner, &plan, &mut |e| events.push(e)).await.map(|()| events)
        }));
    }
    let mut created = 0;
    let mut current = 0;
    for t in tasks {
        let events = t.await.unwrap().expect("each replica starts");
        created += usize::from(kinds(&events).contains(&"created"));
        current += usize::from(kinds(&events).contains(&"current"));
    }
    assert_eq!((created, current), (1, 3));
    ctx.finish().await;
}

/// The child of the test `kill_9_in_the_middle_of_a_step`: it runs the slow step. Without the variable it does nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "child of kill_9_in_the_middle_of_a_step"]
async fn kill_9_child() {
    let Ok(db) = std::env::var("HUNE_SCHEMA_CHILD_DB") else { return };
    let (owner, app) =
        (std::env::var("HUNE_SCHEMA_CHILD_OWNER").unwrap(), std::env::var("HUNE_SCHEMA_CHILD_APP").unwrap());
    let base = config();
    let cfg = PgTestConfig {
        owner_user: owner,
        owner_password: PW.to_owned(),
        app_user: app,
        app_password: PW.to_owned(),
        ..base
    };
    let plan = plan4("CREATE TABLE public.hune_sp (id integer); SELECT pg_catalog.pg_sleep(8)", 3);
    let r = prepare_schema_with(&cfg.app_options(&db, 100), &cfg.owner_options(), &plan, &mut |_| {}).await;
    println!("child ended: {r:?}");
}

/// A process that dies with SIGKILL in the middle of a step: the version does not change, the lock goes with the
/// session, and the next run finishes the step.
/// Old code: a session lock of `migrate-store` also went with the session, but each step was its own transaction
/// and `migrate-store` was a command that nobody ran again; the start routine with a retry did not exist.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn kill_9_in_the_middle_of_a_step() {
    let ctx = Ctx::new("kill9").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let admin = ctx.admin(&ctx.db).await;
    let before = (version_row(&admin).await, rows(&admin).await);
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "kill_9_child", "--include-ignored", "--nocapture", "--test-threads=1"])
        .env("HUNE_SCHEMA_CHILD_DB", &ctx.db)
        .env("HUNE_SCHEMA_CHILD_OWNER", &ctx.owner)
        .env("HUNE_SCHEMA_CHILD_APP", &ctx.app)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("start the child");
    // Wait until the step runs in the server.
    let t = Instant::now();
    loop {
        let n: i64 = admin
            .client
            .query_one(
                "SELECT count(*) FROM pg_stat_activity WHERE datname = $1 AND usename = $2 AND state = 'active' \
                 AND query LIKE '%pg_sleep(8)%' AND pid <> pg_backend_pid()",
                &[&ctx.db, &ctx.owner],
            )
            .await
            .unwrap()
            .get(0);
        if n > 0 {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(60), "the step does not run");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    child.kill().expect("SIGKILL");
    child.wait().unwrap();
    // The version has not changed, and the step is not visible.
    let seen = (version_row(&admin).await, rows(&admin).await);
    assert_eq!(before, seen);
    let table: bool =
        admin.client.query_one("SELECT to_regclass('public.hune_sp') IS NOT NULL", &[]).await.unwrap().get(0);
    assert!(!table, "the step is not committed");
    // The next run waits for the dead session to end, and then finishes the step.
    let events = ctx.prepare_with(&ctx.db, &plan4(STEP_4, 3)).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "migrated"], "{events:?}");
    assert_eq!(version_row(&admin).await.0, 4);
    let table: bool =
        admin.client.query_one("SELECT to_regclass('public.hune_sp') IS NOT NULL", &[]).await.unwrap().get(0);
    assert!(table);
    ctx.finish().await;
}

/// A foreign session holds the advisory lock of the schema: a temporary error with SQLSTATE 55P03 after the lock
/// timeout, the store unchanged; after the release, the run succeeds.
/// Old code: `migrate-store` gave "another hune migrate-store holds the lock" at once and never waited.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn lock_held_by_a_foreign_session_is_temporary() {
    let mut ctx = Ctx::new("lock").await;
    let db = ctx.legacy("legacy", 2).await;
    let admin = ctx.admin(&db).await;
    admin.client.query_one("SELECT pg_advisory_lock($1)", &[&LOCK_KEY]).await.unwrap();
    let mut owner = ctx.owner_options();
    owner.lock_timeout = Duration::from_secs(1);
    let t = Instant::now();
    let e = prepare_schema_with(&ctx.app_options(&db), &owner, &SchemaPlan::current(), &mut |_| {}).await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Temporary, "{e}");
    assert_eq!(e.sqlstate.as_deref(), Some("55P03"));
    assert!(e.message.contains("storage.postgres.schema_lock_timeout") && e.message.contains("1 s"), "{e}");
    assert!(t.elapsed() >= Duration::from_millis(900) && t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
    assert_eq!(version_row(&admin).await.0, 2, "the store is unchanged");
    admin.client.query_one("SELECT pg_advisory_unlock($1)", &[&LOCK_KEY]).await.unwrap();
    let events = ctx.prepare(&db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "migrated"]);
    assert_eq!(version_row(&admin).await.0, 3);
    ctx.finish().await;
}

/// A long transaction holds a lock on `hune_schema` in a store at version 2: the DDL waits, the run gives a
/// temporary error after the lock timeout, and the store is unchanged. After the end of the transaction it succeeds.
/// Old code: `migrate-store` had no lock timeout and waited until the statement timeout of the session (none).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn long_transaction_blocks_the_ddl() {
    let mut ctx = Ctx::new("long").await;
    let db = ctx.legacy("legacy", 2).await;
    let admin = ctx.admin(&db).await;
    let mut owner = ctx.owner_options();
    owner.lock_timeout = Duration::from_secs(1);
    for mode in ["ACCESS SHARE", "ACCESS EXCLUSIVE"] {
        let blocker = ctx.admin(&db).await;
        blocker.client.batch_execute(&format!("BEGIN; LOCK TABLE public.hune_schema IN {mode} MODE")).await.unwrap();
        let t = Instant::now();
        let e =
            prepare_schema_with(&ctx.app_options(&db), &owner, &SchemaPlan::current(), &mut |_| {}).await.unwrap_err();
        assert_eq!(e.kind, SchemaErrorKind::Temporary, "{mode}: {e}");
        assert_eq!(e.sqlstate.as_deref(), Some("55P03"), "{mode}: {e}");
        assert!(t.elapsed() >= Duration::from_millis(900), "{mode}");
        blocker.client.batch_execute("ROLLBACK").await.unwrap();
        assert_eq!(version_row(&admin).await.0, 2, "{mode}: unchanged");
    }
    let events = ctx.prepare(&db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "migrated"]);
    assert_eq!(version_row(&admin).await.0, 3);
    ctx.finish().await;
}

/// A step that runs longer than the statement timeout of the owner block: refused, and the message names the key.
/// Old code: no statement timeout of the migration existed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn a_step_over_the_statement_timeout_is_refused() {
    let ctx = Ctx::new("stmt").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let mut owner = ctx.owner_options();
    owner.statement_timeout = Duration::from_secs(1);
    let plan = plan4("CREATE TABLE public.hune_sp (id integer); SELECT pg_catalog.pg_sleep(4)", 3);
    let mut events = Vec::new();
    let e = prepare_schema_with(&ctx.app_options(&ctx.db), &owner, &plan, &mut |ev| events.push(ev)).await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Refused, "{e}");
    assert_eq!(e.key, "storage.postgres.owner.statement_timeout");
    assert_eq!(e.sqlstate.as_deref(), Some("57014"));
    assert!(e.message.contains("the step 4") && e.message.contains("1 s"), "{e}");
    assert_eq!(kinds(&events), ["plan"], "no step event after a rollback");
    assert_eq!(version_row(&ctx.admin(&ctx.db).await).await.0, 3);
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The roles.
// ---------------------------------------------------------------------------------------------

/// The owner role lacks a right: the message names the right.
/// Old code: `migrate_store` failed on the first DDL with "permission denied for schema public".
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn owner_without_a_right_is_refused() {
    let mut ctx = Ctx::new("rights").await;
    let a = ctx.database("nocreate_db").await;
    ctx.admin(&a)
        .await
        .client
        .batch_execute(&format!("REVOKE CREATE ON DATABASE \"{a}\" FROM \"{}\"", ctx.owner))
        .await
        .unwrap();
    expect_refused(ctx.prepare(&a).await, "storage.postgres.owner.user", &["lacks CREATE on the database", &a]);
    let b = ctx.database("nocreate_schema").await;
    ctx.admin(&b).await.client.batch_execute("REVOKE CREATE ON SCHEMA public FROM pg_database_owner").await.unwrap();
    expect_refused(ctx.prepare(&b).await, "storage.postgres.owner.user", &["lacks CREATE on schema public"]);
    let c = ctx.database("otherschema").await;
    ctx.admin(&c).await.client.batch_execute("ALTER SCHEMA public OWNER TO postgres").await.unwrap();
    expect_refused(ctx.prepare(&c).await, "storage.postgres.owner.user", &["lacks ownership of the schema public"]);
    ctx.finish().await;
}

/// The owner role is a member of the application role, the application role is a member of the owner role, or both
/// are one role: refused.
/// Old code: no check; `migrate-store` ran with any role.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn members_of_each_other_are_refused() {
    let ctx = Ctx::new("members").await;
    let admin = ctx.admin("postgres").await;
    let (o, a) = (&ctx.owner, &ctx.app);
    admin.client.batch_execute(&format!("GRANT \"{a}\" TO \"{o}\"")).await.unwrap();
    expect_refused(
        ctx.prepare(&ctx.db).await,
        "storage.postgres.owner.user",
        &["member of the application role", "must be separate"],
    );
    admin.client.batch_execute(&format!("REVOKE \"{a}\" FROM \"{o}\"; GRANT \"{o}\" TO \"{a}\"")).await.unwrap();
    expect_refused(
        ctx.prepare(&ctx.db).await,
        "storage.postgres.user",
        &["member of the owner role", "must be separate"],
    );
    admin.client.batch_execute(&format!("REVOKE \"{o}\" FROM \"{a}\"")).await.unwrap();
    // The two keys name one role.
    let mut app = ctx.app_options(&ctx.db);
    app.user = ctx.owner.clone();
    app.password = Some(PW.to_owned());
    let e = prepare_schema_with(&app, &ctx.owner_options(), &SchemaPlan::current(), &mut |_| {}).await.unwrap_err();
    assert_eq!((e.kind, e.key), (SchemaErrorKind::Refused, "storage.postgres.owner.user"), "{e}");
    assert!(e.message.contains("is the application role"), "{e}");
    // Without the memberships, the start works.
    ctx.prepare(&ctx.db).await.unwrap();
    ctx.finish().await;
}

/// No application role: refused, and the message names the key of the role.
/// Old code: no check; the start of `serve` failed later on a missing grant.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn no_application_role_is_refused() {
    let ctx = Ctx::new("noapp").await;
    let mut app = ctx.app_options(&ctx.db);
    app.user = format!("hs{}_missing_role", std::process::id());
    let e = prepare_schema_with(&app, &ctx.owner_options(), &SchemaPlan::current(), &mut |_| {}).await.unwrap_err();
    assert_eq!((e.kind, e.key), (SchemaErrorKind::Refused, "storage.postgres.user"), "{e}");
    assert!(e.message.contains("does not exist") && e.message.contains(&app.user), "{e}");
    let made: bool = ctx
        .admin(&ctx.db)
        .await
        .client
        .query_one("SELECT to_regclass('public.hune_schema') IS NOT NULL", &[])
        .await
        .unwrap()
        .get(0);
    assert!(!made, "nothing is made");
    ctx.finish().await;
}

/// The owner role is a superuser or has BYPASSRLS: refused. A wrong password is refused with the key of the user.
/// Old code: `migrate-store` ran with a superuser.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn owner_superuser_bypassrls_and_wrong_password_are_refused() {
    let ctx = Ctx::new("super").await;
    let mut owner = ctx.owner_options();
    owner.user = ctx.cfg.admin_user.clone();
    owner.password = Some(ctx.cfg.admin_password.clone());
    let e =
        prepare_schema_with(&ctx.app_options(&ctx.db), &owner, &SchemaPlan::current(), &mut |_| {}).await.unwrap_err();
    assert_eq!((e.kind, e.key), (SchemaErrorKind::Refused, "storage.postgres.owner.user"), "{e}");
    assert!(e.message.contains("superuser"), "{e}");
    ctx.admin("postgres").await.client.batch_execute(&format!("ALTER ROLE \"{}\" BYPASSRLS", ctx.owner)).await.unwrap();
    expect_refused(ctx.prepare(&ctx.db).await, "storage.postgres.owner.user", &["BYPASSRLS"]);
    ctx.admin("postgres")
        .await
        .client
        .batch_execute(&format!("ALTER ROLE \"{}\" NOBYPASSRLS", ctx.owner))
        .await
        .unwrap();
    let mut owner = ctx.owner_options();
    owner.password = Some("not the password".to_owned());
    let e =
        prepare_schema_with(&ctx.app_options(&ctx.db), &owner, &SchemaPlan::current(), &mut |_| {}).await.unwrap_err();
    assert_eq!((e.kind, e.key), (SchemaErrorKind::Refused, "storage.postgres.owner.user"), "{e}");
    assert!(!e.message.contains("not the password"), "{e}");
    ctx.prepare(&ctx.db).await.unwrap();
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The window, the application role, the grants, the extensions.
// ---------------------------------------------------------------------------------------------

/// An old binary (M = 3) keeps working while a new binary runs a slow expand-only step 4, and after it. The window
/// holds. `check_schema` of the old binary refuses when K moves above 3.
/// Old code: `serve` of 0.3.4 refused each schema above its own number, and `migrate-store` ran with the pods stopped.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn an_old_binary_keeps_working_during_and_after_step_4() {
    let ctx = Ctx::new("rolling").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let old = PgStore::open_expecting(ctx.app_options(&ctx.db), 3).await.unwrap();
    let store = AnyStore::Postgres(old.clone());
    store.create_folder(&fid("f"), &FolderTitle::parse("Folder").unwrap()).await.unwrap();
    store.create(&fid("f"), &doc("d1", "First"), VersionKind::Create, &meta(1)).await.unwrap();
    old.check_schema().await.expect("window before the step");
    let plan = plan4("CREATE TABLE public.hune_sp (id integer); SELECT pg_catalog.pg_sleep(3)", 3);
    let (app, owner) = (ctx.app_options(&ctx.db), ctx.owner_options());
    let step = tokio::spawn(async move { prepare_schema_with(&app, &owner, &plan, &mut |_| {}).await });
    // The old binary works while the step runs (the step holds the lock of the schema, not the tables).
    let t = Instant::now();
    let mut n: u64 = 0;
    while !step.is_finished() {
        let d = doc("d1", &format!("Round {n}"));
        let current = store.get(&hune_store::conformance::uid("d1")).await.unwrap();
        store.save(&d, &current.etag, &fid("f"), VersionKind::Save, &meta(10 + n)).await.unwrap();
        old.check_schema().await.expect("window during the step");
        n += 1;
        assert!(t.elapsed() < Duration::from_secs(30));
    }
    assert!(n >= 2, "the old binary made {n} saves during the step");
    step.await.unwrap().expect("the step finishes");
    old.check_schema().await.expect("window after the step");
    let current = store.get(&hune_store::conformance::uid("d1")).await.unwrap();
    store.save(&doc("d1", "After"), &current.etag, &fid("f"), VersionKind::Save, &meta(99)).await.unwrap();
    PgStore::open_expecting(ctx.app_options(&ctx.db), 3).await.expect("a new old-binary start inside the window");
    // K moves above 3: the old binary leaves the window.
    ctx.admin(&ctx.db).await.client.execute("UPDATE public.hune_schema SET min_reader = 4", &[]).await.unwrap();
    let e = old.check_schema().await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Refused, "{e}");
    assert!(
        e.message.contains("min_reader 4")
            && e.message.contains("schema number 3")
            && e.message.contains("left the window"),
        "{e}"
    );
    ctx.finish().await;
}

/// `check_schema` refuses a missing table and a version that is below the binary; a broken connection is temporary.
/// Old code: `check_schema` did not exist; the poll of the catalog never looked at the schema.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn check_schema_refuses_a_missing_table_and_an_older_schema() {
    let ctx = Ctx::new("check").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let store = PgStore::open(ctx.app_options(&ctx.db)).await.unwrap();
    store.check_schema().await.unwrap();
    let admin = ctx.admin(&ctx.db).await;
    admin.client.execute("UPDATE public.hune_schema SET version = 2, min_reader = NULL", &[]).await.unwrap();
    let e = store.check_schema().await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Refused, "{e}");
    assert!(e.message.contains("lower than the schema number 3"), "{e}");
    admin.client.batch_execute("DROP TABLE public.hune_schema").await.unwrap();
    let e = store.check_schema().await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Refused, "{e}");
    assert!(e.message.contains("hune_schema is missing"), "{e}");
    ctx.finish().await;
}

/// `check_schema` gives a temporary error when the connection breaks.
/// Old code: `check_schema` did not exist.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn check_schema_is_temporary_when_the_connection_breaks() {
    let ctx = Ctx::new("checkt").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let proxy = pg_support::Proxy::start(&ctx.cfg.host, ctx.cfg.port, 0).await;
    let mut o = ctx.app_options(&ctx.db);
    o.host = "127.0.0.1".to_owned();
    o.port = proxy.port();
    let store = PgStore::open(o).await.unwrap();
    store.check_schema().await.unwrap();
    proxy.stop();
    let e = store.check_schema().await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Temporary, "{e}");
    ctx.finish().await;
}

/// The application role tries DDL: CREATE TABLE, ALTER TABLE and DROP TABLE each fail with 42501, and it cannot
/// write the table of the version.
/// Old code: the same grants were made by hand; no test showed the exact failure. (This test passes on the old
/// schema too when the grants of 5.25 are made; it guards the new exact grants.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_application_role_cannot_do_ddl() {
    let ctx = Ctx::new("ddl").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let app = ctx.as_app(&ctx.db).await;
    for sql in [
        "CREATE TABLE public.mine (id int)",
        "CREATE SCHEMA mine",
        "ALTER TABLE public.hune_folders ADD COLUMN x int",
        "DROP TABLE public.hune_folders",
        "TRUNCATE public.hune_folders",
        "UPDATE public.hune_schema SET version = 9",
        "INSERT INTO public.hune_schema (id, version, updated_at) VALUES (false, 1, now())",
        "DELETE FROM public.hune_schema",
    ] {
        let e = app.client.batch_execute(sql).await.expect_err(sql);
        assert_eq!(e.code().map(|c| c.code()), Some("42501"), "{sql}: {e}");
    }
    // It does what it needs.
    app.client.batch_execute("SELECT version FROM public.hune_schema").await.unwrap();
    app.client
        .batch_execute(
            "INSERT INTO public.hune_folders VALUES ('f', 'F', now(), now()); DELETE FROM public.hune_folders",
        )
        .await
        .unwrap();
    ctx.finish().await;
}

/// Objects that an extension owns do not count as user objects: the start makes the schema in a database that holds
/// `citext` and `hstore` in the schema public, and a second start finds it current.
/// Old code: `migrate_store` did not look at the content of the database, so this passed; the test guards S1.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn extension_objects_are_not_user_objects() {
    let ctx = Ctx::new("ext").await;
    let admin = ctx.admin(&ctx.db).await;
    admin.client.batch_execute("CREATE EXTENSION citext; CREATE EXTENSION hstore").await.unwrap();
    let n: i64 = admin
        .client
        .query_one("SELECT count(*) FROM pg_proc WHERE pronamespace = 'public'::regnamespace", &[])
        .await
        .unwrap()
        .get(0);
    assert!(n > 20, "the extensions hold functions in public: {n}");
    let events = ctx.prepare(&ctx.db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "created"], "{events:?}");
    let events = ctx.prepare(&ctx.db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "current"], "{events:?}");
    // The functions of the extensions keep their rights: the start never changes an object that it does not own.
    let exec: bool = admin
        .client
        .query_one("SELECT has_function_privilege('public', 'public.hstore(text, text)', 'EXECUTE')", &[])
        .await
        .unwrap()
        .get(0);
    assert!(exec, "an extension object is not touched");
    // The same objects of a user do count (see foreign_objects_are_refused).
    ctx.finish().await;
}

/// The grants are the exact list after the start: PUBLIC has no right on the schema; a foreign role loses its right on
/// a table; the application role has exactly its list; `hune_schema` is SELECT only; the default privileges of 5.25
/// and the column rights are gone.
/// Old code: no grant was made by the binary, and the default privileges of 5.25 stayed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn grants_are_the_exact_list() {
    let mut ctx = Ctx::new("grants").await;
    let db = ctx.legacy("legacy", 2).await;
    let admin = ctx.admin(&db).await;
    let peer = format!("hs{}_grants_peer", std::process::id());
    admin.client.batch_execute(&format!("DROP ROLE IF EXISTS \"{peer}\"; CREATE ROLE \"{peer}\"")).await.unwrap();
    let app = ctx.app.clone();
    admin
        .client
        .batch_execute(&format!(
            "GRANT SELECT ON public.hune_folders TO \"{peer}\"; GRANT USAGE, CREATE ON SCHEMA public TO \"{peer}\"; \
             GRANT ALL ON SCHEMA public TO PUBLIC; GRANT TRUNCATE, REFERENCES ON public.hune_dashboards TO \"{app}\"; \
             GRANT UPDATE (title) ON public.hune_folders TO \"{peer}\"; GRANT SELECT ON public.hune_versions TO PUBLIC; \
             GRANT SELECT ON public.hune_schema TO \"{app}\" WITH GRANT OPTION"
        ))
        .await
        .unwrap();
    let before = acl(&admin, &ctx.owner).await;
    assert!(before.contains(&format!("table hune_folders {peer} SELECT")), "{before:?}");
    assert!(before.iter().any(|a| a.starts_with("default r")), "the legacy default privileges exist: {before:?}");
    ctx.prepare(&db).await.unwrap();
    let got = acl(&admin, &ctx.owner).await;
    let want: BTreeSet<String> = [
        format!("schema public {app} USAGE"),
        format!("table hune_schema {app} SELECT"),
        format!("table hune_folders {app} SELECT"),
        format!("table hune_folders {app} INSERT"),
        format!("table hune_folders {app} UPDATE"),
        format!("table hune_folders {app} DELETE"),
        format!("table hune_dashboards {app} SELECT"),
        format!("table hune_dashboards {app} INSERT"),
        format!("table hune_dashboards {app} UPDATE"),
        format!("table hune_dashboards {app} DELETE"),
        format!("table hune_versions {app} SELECT"),
        format!("table hune_versions {app} INSERT"),
        format!("table hune_versions {app} UPDATE"),
        format!("table hune_versions {app} DELETE"),
    ]
    .into_iter()
    .collect();
    assert_eq!(got, want);
    // PUBLIC has neither USAGE nor CREATE on the schema, and the grant option of the application role is gone.
    let usage: bool =
        admin.client.query_one("SELECT has_schema_privilege($1, 'public', 'USAGE')", &[&peer]).await.unwrap().get(0);
    assert!(!usage, "a foreign role has no USAGE on public");
    let option: bool = admin
        .client
        .query_one("SELECT has_table_privilege($1, 'public.hune_schema', 'SELECT WITH GRANT OPTION')", &[&app])
        .await
        .unwrap()
        .get(0);
    assert!(!option, "no grant option");
    let app_conn = ctx.as_app(&db).await;
    app_conn.client.batch_execute("SELECT * FROM public.hune_folders").await.unwrap();
    admin.client.batch_execute(&format!("DROP OWNED BY \"{peer}\"; DROP ROLE \"{peer}\"")).await.unwrap();
    ctx.finish().await;
}

/// The DML of schema 2 (the statements of 0.3.4, frozen) and of schema 3 run as the application role against schema 3
/// and against a schema 4 that an expand-only step made (a table, a column with a default, an index). They also run
/// against the schema 2 that they were made for, so the fixtures are valid.
/// Old code: the compat test did not exist.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_dml_of_the_previous_schemas_runs_on_the_new_schemas() {
    let mut ctx = Ctx::new("compat").await;
    // Schema 2 as 0.3.4 made it, with the grants of 5.25.
    let legacy = ctx.legacy("legacy", 2).await;
    ctx.admin(&legacy)
        .await
        .client
        .batch_execute(
            "DELETE FROM public.hune_versions; DELETE FROM public.hune_dashboards; DELETE FROM public.hune_folders",
        )
        .await
        .unwrap();
    run_dml(&ctx, &legacy, DML_2).await;
    // Schema 3.
    let db3 = ctx.database("three").await;
    ctx.prepare(&db3).await.unwrap();
    run_dml(&ctx, &db3, DML_2).await;
    run_dml(&ctx, &db3, DML_3).await;
    // Schema 4: the step adds a table, a column with a default, and an index.
    let step = "CREATE TABLE public.hune_sp (id integer); \
                ALTER TABLE public.hune_dashboards ADD COLUMN extra text NOT NULL DEFAULT 'x'; \
                ALTER TABLE public.hune_folders ADD COLUMN note text; \
                CREATE INDEX hune_sp_id ON public.hune_sp (id)";
    let db4 = ctx.database("four").await;
    ctx.prepare(&db4).await.unwrap();
    ctx.prepare_with(&db4, &plan4(step, 3)).await.unwrap();
    run_dml(&ctx, &db4, DML_2).await;
    run_dml(&ctx, &db4, DML_3).await;
    ctx.finish().await;
}

/// A parameter of a fixture statement, from a `-- @param <kind>:<value>` line.
fn param_of(
    kind: &str,
    value: &str,
    ty: &tokio_postgres::types::Type,
) -> Box<dyn tokio_postgres::types::ToSql + Sync + Send> {
    use tokio_postgres::types::Type;
    match (kind, ty) {
        ("text", _) => Box::new(value.to_owned()),
        ("int", t) if *t == Type::INT4 => Box::new(value.parse::<i32>().unwrap()),
        ("int", _) => Box::new(value.parse::<i64>().unwrap()),
        ("time", _) => Box::new(std::time::SystemTime::now()),
        ("texts", _) => Box::new(value.split(',').map(str::to_owned).collect::<Vec<String>>()),
        other => panic!("unknown parameter kind {other:?}"),
    }
}

/// Runs each statement of a DML fixture, in order, as the application role. Each one must pass.
async fn run_dml(ctx: &Ctx, db: &str, fixture: &str) {
    let app = ctx.as_app(db).await;
    app.client.batch_execute("SET search_path = public").await.unwrap();
    let mut entries: Vec<(String, Vec<(String, String)>, Vec<String>)> = Vec::new();
    for line in fixture.lines() {
        if let Some(id) = line.strip_prefix("-- @stmt ") {
            entries.push((id.trim().to_owned(), Vec::new(), Vec::new()));
        } else if let Some((_, params, sql)) = entries.last_mut() {
            if let Some(p) = line.strip_prefix("-- @param ") {
                let (k, v) = p.split_once(':').expect("kind:value");
                params.push((k.to_owned(), v.to_owned()));
            } else {
                sql.push(line.to_owned());
            }
        }
    }
    assert!(entries.len() >= 30);
    for (id, params, sql) in entries {
        let text = sql.join("\n");
        let stmt = app.client.prepare(&text).await.unwrap_or_else(|e| panic!("{id} on {db}: prepare: {e}"));
        assert_eq!(stmt.params().len(), params.len(), "{id}: the fixture gives the parameters");
        let values: Vec<_> = params.iter().zip(stmt.params()).map(|((k, v), t)| param_of(k, v, t)).collect();
        let refs: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> = values.iter().map(|b| &**b as _).collect();
        app.client.query(&stmt, &refs).await.unwrap_or_else(|e| panic!("{id} on {db}: {e}"));
    }
}
