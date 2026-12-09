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
const DML_4: &str = include_str!("fixtures/dml/schema-4.sql");
const DML_5: &str = include_str!("fixtures/dml/schema-5.sql");
const DML_6: &str = include_str!("fixtures/dml/schema-6.sql");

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

    /// Makes a database as the released steps made it: the grants of 5.25 with the default privileges, then the
    /// released SQL of the steps up to `version`, run by the owner role. It holds rows.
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
            SchemaEvent::DatabaseCreated { .. } => "database_created",
        })
        .collect()
}

/// A plan with the schema number 7 and the step 7 `sql`: an expand-only step after the steps of this binary. The step
/// makes the table `hune_sp`.
fn plan7(sql: &str, min_reader: i32) -> SchemaPlan {
    let mut plan = SchemaPlan::current();
    plan.version = 7;
    plan.min_reader = min_reader;
    plan.steps.push(SchemaStep { version: 7, sql: sql.to_owned() });
    plan.tables.push(SchemaTable { since: 7, until: None, name: "hune_sp".to_owned(), app_privileges: Vec::new() });
    plan
}

const STEP_7: &str = "CREATE TABLE public.hune_sp (id integer); CREATE INDEX hune_sp_id ON public.hune_sp (id)";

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

/// An empty database owned by the owner role: the full schema, the version row 6/6, the events Plan and Created (SP-20,
/// AL-T01).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn empty_store_is_created() {
    let ctx = Ctx::new("empty").await;
    let events = ctx.prepare(&ctx.db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "created"], "{events:?}");
    match &events[0] {
        SchemaEvent::Plan { from, to, min_reader, steps, wal_lsn } => {
            assert_eq!((*from, *to, *min_reader), (0, 6, 6));
            assert!(steps.is_empty(), "a new schema runs no step");
            let (hi, lo) = wal_lsn.split_once('/').expect("an LSN has a slash");
            assert!(u64::from_str_radix(hi, 16).is_ok() && u64::from_str_radix(lo, 16).is_ok(), "{wal_lsn}");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(events[1], SchemaEvent::Created { to: 6, min_reader: 6, .. }), "{events:?}");
    let admin = ctx.admin(&ctx.db).await;
    assert_eq!(version_row(&admin).await.0, 6);
    assert_eq!(version_row(&admin).await.1, Some(6));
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
    assert!(matches!(events[1], SchemaEvent::Current { version: 6, min_reader: 6, binary: 6, .. }), "{events:?}");
    let after = (version_row(&admin).await, catalog(&admin).await);
    assert_eq!(before, after, "the version row (with its xmin) and the catalog stay as they were");
    let acl = acl(&admin, &ctx.owner).await;
    assert!(!acl.contains(&format!("table hune_schema {app} INSERT")), "{acl:?}");
    assert!(!acl.iter().any(|a| a.contains("PUBLIC") && a.starts_with("table")), "{acl:?}");
    assert!(!acl.iter().any(|a| a.starts_with("column")), "{acl:?}");
    assert!(acl.contains(&format!("table hune_schema {app} SELECT")), "{acl:?}");
    ctx.finish().await;
}

/// An older store with rows, made by the released SQL, at version 1 and at version 2, and a store of a binary of schema
/// 3, 4 and 5: upgraded to 6, the rows byte-identical, the catalog the same as the one of a new store, the grants exact (SP-22).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn older_store_with_rows_is_upgraded() {
    for from in [1, 2, 3, 4, 5] {
        let mut ctx = Ctx::new(&format!("old{from}")).await;
        let db = if from >= 3 {
            // A store that a binary of schema 3, 4 or 5 made and wrote (26.17).
            let db = ctx.legacy("legacy", 2).await;
            ctx.prepare_with(&db, &pg_support::plan3()).await.unwrap();
            if from >= 4 {
                ctx.prepare_with(&db, &pg_support::plan4()).await.unwrap();
            }
            if from == 5 {
                ctx.prepare_with(&db, &pg_support::plan5()).await.unwrap();
            }
            db
        } else {
            ctx.legacy("legacy", from).await
        };
        let admin = ctx.admin(&db).await;
        let rows_before = rows(&admin).await;
        assert!(rows_before.len() >= 7, "{rows_before:?}");
        let events = ctx.prepare(&db).await.unwrap();
        let steps: Vec<i32> = ((from + 1)..=6).collect();
        let mut want: Vec<&str> = vec!["plan"];
        want.extend(steps.iter().map(|_| "migrated"));
        assert_eq!(kinds(&events), want, "{events:?}");
        match &events[0] {
            SchemaEvent::Plan { from: f, to, steps: s, .. } => {
                assert_eq!((*f, *to), (from, 6));
                assert_eq!(*s, steps);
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
        let want: Vec<(i32, i32, i32)> = steps.iter().map(|s| (s - 1, *s, *s)).collect();
        assert_eq!(migrated, want);
        assert_eq!(rows(&admin).await, rows_before, "the rows are byte-identical (from {from})");
        let vr = version_row(&admin).await;
        assert_eq!((vr.0, vr.1), (6, Some(6)));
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

/// The catalog of `base.sql` is the catalog of the released step 1, the released step 2, and the steps 3 to 6 (SP-23).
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
        let step4 = STEP_SQL.iter().find(|s| s.0 == 4).expect("step 4").1;
        owner.client.batch_execute(&format!("BEGIN; {step4}; COMMIT")).await.unwrap();
        let step5 = STEP_SQL.iter().find(|s| s.0 == 5).expect("step 5").1;
        owner.client.batch_execute(&format!("BEGIN; {step5}; COMMIT")).await.unwrap();
        let step6 = STEP_SQL.iter().find(|s| s.0 == 6).expect("step 6").1;
        owner.client.batch_execute(&format!("BEGIN; {step6}; COMMIT")).await.unwrap();
    }
    let made = ctx.database("made").await;
    ctx.prepare(&made).await.unwrap();
    let a = catalog(&ctx.admin(&released).await).await;
    let b = catalog(&ctx.admin(&made).await).await;
    assert!(a.len() > 300, "the catalog is read: {} lines", a.len());
    assert_eq!(a, b);
    // AL-T02: schema 6 has 16 tables, and step 4 has 12 indexes beside its keys (26.4 rule 1). Steps 5 and 6 have none.
    let admin = ctx.admin(&made).await;
    let tables: i64 =
        admin.client.query_one("SELECT count(*) FROM pg_tables WHERE schemaname = 'public'", &[]).await.unwrap().get(0);
    assert_eq!(tables, 16, "AL-T02");
    let indexes: i64 = admin
        .client
        .query_one(
            "SELECT count(*) FROM pg_index x JOIN pg_class i ON i.oid = x.indexrelid \
             JOIN pg_class t ON t.oid = x.indrelid \
             WHERE t.relnamespace = 'public'::regnamespace AND t.relname LIKE 'hune_alert%' \
               AND NOT EXISTS (SELECT 1 FROM pg_constraint c WHERE c.conindid = x.indexrelid)",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(indexes, 12, "AL-T02");
    let sequences: i64 = admin
        .client
        .query_one("SELECT count(*) FROM pg_class WHERE relnamespace = 'public'::regnamespace AND relkind = 'S'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(sequences, 0, "AL-T03: the step makes no sequence");
    ctx.finish().await;
}

/// A newer schema inside the window: a binary of M = 6 finds N = 7 and K = 6 (a step 7 that is expand-only). It
/// changes nothing, and it does not run the grants. A binary of M = 7 runs them (SP-24, AL-T05, 26.17 rule 2).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn newer_version_inside_the_window_is_current_without_grants() {
    let ctx = Ctx::new("window").await;
    let newer = plan7(STEP_7, 6);
    let events = ctx.prepare(&ctx.db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "created"], "{events:?}");
    let events = ctx.prepare_with(&ctx.db, &newer).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "migrated"], "{events:?}");
    let admin = ctx.admin(&ctx.db).await;
    let app = ctx.app.clone();
    admin.client.batch_execute(&format!("GRANT INSERT ON public.hune_schema TO \"{app}\"")).await.unwrap();
    let before = (version_row(&admin).await, catalog(&admin).await, acl(&admin, &ctx.owner).await);
    assert_eq!((before.0.0, before.0.1), (7, Some(6)));
    let events = ctx.prepare(&ctx.db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "current"], "{events:?}");
    assert!(matches!(events[1], SchemaEvent::Current { version: 7, min_reader: 6, binary: 6, .. }), "{events:?}");
    let after = (version_row(&admin).await, catalog(&admin).await, acl(&admin, &ctx.owner).await);
    assert_eq!(before, after, "an old binary changes neither the schema, nor the version row, nor the grants");
    assert!(after.2.contains(&format!("table hune_schema {app} INSERT")), "no grants run");
    // The binary of schema 6 opens the store with the application role, and saves a dashboard (AL-T05).
    let old = AnyStore::Postgres(
        PgStore::open_expecting(ctx.app_options(&ctx.db), 6).await.expect("M = 6 opens N = 7 with K = 6"),
    );
    old.create_folder(&fid("f"), &FolderTitle::parse("Folder").unwrap()).await.unwrap();
    let d = doc("d1", "First");
    old.create(&fid("f"), &d, VersionKind::Create, &meta(1)).await.unwrap();
    old.save(&doc("d1", "Second"), d.etag(), &fid("f"), VersionKind::Save, &meta(2)).await.unwrap();
    // A binary of M = 7 runs the grants again.
    let events = ctx.prepare_with(&ctx.db, &newer).await.unwrap();
    assert!(matches!(events[1], SchemaEvent::Current { version: 7, binary: 7, .. }), "{events:?}");
    assert!(!acl(&admin, &ctx.owner).await.contains(&format!("table hune_schema {app} INSERT")));
    ctx.finish().await;
}

/// SP-90: the real step 6 runs on a store of schema 5. Then a binary of schema number 5, 4 and 3 does not open the
/// store: K is 6 (26.17 rule 13). The open gives `SchemaNewer`, the work refuses, and the rows do not change. A pod
/// that already runs stops at its poll.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn a_binary_below_k_is_refused_on_schema_6() {
    let ctx = Ctx::new("window5").await;
    let events = ctx.prepare_with(&ctx.db, &pg_support::plan5()).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "created"], "{events:?}");
    // A pod of schema number 5 runs before the step, and saves a dashboard.
    let pod = PgStore::open_expecting(ctx.app_options(&ctx.db), 5).await.expect("a pod of schema 5 opens schema 5");
    let store = AnyStore::Postgres(pod.clone());
    store.create_folder(&fid("f"), &FolderTitle::parse("Folder").unwrap()).await.unwrap();
    store.create(&fid("f"), &doc("d1", "First"), VersionKind::Create, &meta(1)).await.unwrap();
    pod.check_schema().await.expect("the poll before step 6");
    let events = ctx.prepare(&ctx.db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "migrated"], "{events:?}");
    assert!(matches!(events[1], SchemaEvent::Migrated { from: 5, to: 6, step: 6, .. }), "{events:?}");
    let admin = ctx.admin(&ctx.db).await;
    assert_eq!((version_row(&admin).await.0, version_row(&admin).await.1), (6, Some(6)), "26.17 rule 13");
    let before = rows(&admin).await;
    for (plan, n) in [(pg_support::plan5(), 5), (pg_support::plan4(), 4), (pg_support::plan3(), 3)] {
        let e = expect_refused(
            ctx.prepare_with(&ctx.db, &plan).await,
            "storage.postgres.database",
            &["outside the window", "database schema number is 6", "min_reader is 6", &format!("schema number {n}")],
        );
        assert!(e.message.contains("schema number 6 or newer"), "{e}");
        let open = PgStore::open_expecting(ctx.app_options(&ctx.db), n).await.unwrap_err();
        assert_eq!(open.kind, PgOpenErrorKind::SchemaNewer, "{open}");
        assert!(open.message.contains("min_reader is 6"), "{open}");
    }
    // The pod that runs stops at its poll.
    let e = pod.check_schema().await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Refused, "{e}");
    assert!(e.message.contains("min_reader 6") && e.message.contains("left the window"), "{e}");
    assert_eq!(rows(&admin).await, before, "no binary of schema 5 or lower writes a row");
    ctx.finish().await;
}

/// The schema is outside the window (K = 7 above M = 6): refused. The message gives N, K and M (SP-25).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn outside_the_window_is_refused() {
    let ctx = Ctx::new("outside").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let admin = ctx.admin(&ctx.db).await;
    admin.client.execute("UPDATE public.hune_schema SET version = 7, min_reader = 7", &[]).await.unwrap();
    let before = rows(&admin).await;
    let e = expect_refused(
        ctx.prepare(&ctx.db).await,
        "storage.postgres.database",
        &[
            "outside the window",
            "database schema number is 7",
            "min_reader is 7",
            "schema number 6",
            "schema number 7 or newer",
        ],
    );
    assert!(!e.message.contains("migrate-store"), "{e}");
    let open = PgStore::open(ctx.app_options(&ctx.db)).await.unwrap_err();
    assert_eq!(open.kind, PgOpenErrorKind::SchemaNewer, "{open}");
    assert!(open.message.contains("min_reader is 7") && open.message.contains("schema number 6"), "{open}");
    assert_eq!(rows(&admin).await, before);
    ctx.finish().await;
}

/// A partial schema: some `hune_*` tables without `hune_schema`; `min_reader` null at N = 3; a missing table;
/// a version row that is missing. Each one is refused, and nothing is repaired.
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
        &["schema 6 does not have", "relation public.foreign_y"],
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
    // The start took CONNECT from PUBLIC, and a new owner replaces the rights of the old one. The platform
    // gives CONNECT to the old owner role again, so that the role can still connect.
    ctx.admin("postgres")
        .await
        .client
        .batch_execute(&format!(
            "ALTER DATABASE \"{db}\" OWNER TO postgres; GRANT CONNECT ON DATABASE \"{db}\" TO \"{}\"",
            ctx.owner
        ))
        .await
        .unwrap();
    expect_refused(ctx.prepare(&db).await, "storage.postgres.owner.user", &["ownership of the database"]);
    ctx.finish().await;
}

/// A standby: the owner connection reaches a server in recovery. Refused with a clear message.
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
    let plan = plan7("CREATE TABLE public.hune_sp (id integer); SELECT pg_catalog.pg_sleep(8)", 3);
    let r = prepare_schema_with(&cfg.app_options(&db, 100), &cfg.owner_options(), &plan, &mut |_| {}).await;
    println!("child ended: {r:?}");
}

/// A process that dies with SIGKILL in the middle of a step: the version does not change, the lock goes with the
/// session, and the next run finishes the step.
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
    let events = ctx.prepare_with(&ctx.db, &plan7(STEP_7, 6)).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "migrated"], "{events:?}");
    assert_eq!(version_row(&admin).await.0, 7);
    let table: bool =
        admin.client.query_one("SELECT to_regclass('public.hune_sp') IS NOT NULL", &[]).await.unwrap().get(0);
    assert!(table);
    ctx.finish().await;
}

/// A foreign session holds the advisory lock of the schema: a temporary error with SQLSTATE 55P03 after the lock
/// timeout, the store unchanged; after the release, the run succeeds.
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
    assert_eq!(kinds(&events), ["plan", "migrated", "migrated", "migrated", "migrated"]);
    assert_eq!(version_row(&admin).await.0, 6);
    ctx.finish().await;
}

/// A long transaction holds a lock on `hune_schema` in a store at version 2: the DDL waits, the run gives a
/// temporary error after the lock timeout, and the store is unchanged. After the end of the transaction it succeeds.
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
    assert_eq!(kinds(&events), ["plan", "migrated", "migrated", "migrated", "migrated"]);
    assert_eq!(version_row(&admin).await.0, 6);
    ctx.finish().await;
}

/// A step that runs longer than the statement timeout of the owner block: refused, and the message names the key.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn a_step_over_the_statement_timeout_is_refused() {
    let ctx = Ctx::new("stmt").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let mut owner = ctx.owner_options();
    owner.statement_timeout = Duration::from_secs(1);
    let plan = plan7("CREATE TABLE public.hune_sp (id integer); SELECT pg_catalog.pg_sleep(4)", 3);
    let mut events = Vec::new();
    let e = prepare_schema_with(&ctx.app_options(&ctx.db), &owner, &plan, &mut |ev| events.push(ev)).await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Refused, "{e}");
    assert_eq!(e.key, "storage.postgres.owner.statement_timeout");
    assert_eq!(e.sqlstate.as_deref(), Some("57014"));
    assert!(e.message.contains("the step 7") && e.message.contains("1 s"), "{e}");
    assert_eq!(kinds(&events), ["plan"], "no step event after a rollback");
    assert_eq!(version_row(&ctx.admin(&ctx.db).await).await.0, 6);
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The roles.
// ---------------------------------------------------------------------------------------------

/// The owner role lacks a right: the message names the right.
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

/// The owner role is a member of the application role, or the application role is a member of the owner role: refused.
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
    // Without the memberships, the start works.
    ctx.prepare(&ctx.db).await.unwrap();
    ctx.finish().await;
}

/// One role for both (5.25, item 2): the owner role is the application role. The schema work passes and is idempotent.
/// The role keeps its rights as the owner of each table, and no other role has a right. `serve` opens only when the
/// options say that the owner is this role (5.29, step 6). A role that is a member of the shared role is refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn one_role_for_both_does_the_schema_work_and_serves() {
    let ctx = Ctx::new("onerole").await;
    let mut app = ctx.app_options(&ctx.db);
    app.user = ctx.owner.clone();
    app.password = Some(PW.to_owned());
    for _ in 0..2 {
        prepare_schema_with(&app, &ctx.owner_options(), &SchemaPlan::current(), &mut |_| {}).await.expect("one role");
    }
    // A grantee other than the role gets nothing, and the role keeps its rights.
    let admin = ctx.admin(&ctx.db).await;
    let rows = admin
        .client
        .query(
            "SELECT 1 FROM pg_class c, LATERAL aclexplode(c.relacl) a WHERE c.relname = 'hune_folders' AND a.grantee <> c.relowner",
            &[],
        )
        .await
        .unwrap();
    assert!(rows.is_empty(), "no other grantee on a table");
    let me = ctx.as_owner(&ctx.db).await;
    me.client.batch_execute("SELECT count(*) FROM hune_folders").await.expect("the owner reads its table");
    // `serve` with the options of a shared role.
    let e = PgStore::open(app.clone()).await.expect_err("the role owns the tables and the options say nothing");
    assert!(e.message.contains("owns the Hune tables"), "{e}");
    app.shared_owner = true;
    let store = AnyStore::Postgres(PgStore::open(app.clone()).await.expect("shared role"));
    store.create_folder(&fid("f"), &FolderTitle::parse("Folder").unwrap()).await.unwrap();
    store.create(&fid("f"), &doc("d1", "First"), VersionKind::Create, &meta(1)).await.unwrap();
    drop(store);
    // A member of the shared role gets its rights: refused.
    let member = format!("hs{}_onerole_m", std::process::id());
    let sql = format!("DROP ROLE IF EXISTS \"{member}\"; CREATE ROLE \"{member}\" LOGIN IN ROLE \"{}\"", ctx.owner);
    ctx.admin("postgres").await.client.batch_execute(&sql).await.unwrap();
    let r = prepare_schema_with(&app, &ctx.owner_options(), &SchemaPlan::current(), &mut |_| {}).await;
    expect_refused(r.map(|()| Vec::new()), "storage.postgres.user", &[&member, "member of the application role"]);
    ctx.admin("postgres").await.client.batch_execute(&format!("DROP ROLE \"{member}\"")).await.unwrap();
    drop(admin);
    drop(me);
    ctx.finish().await;
}

/// No application role: refused, and the message names the key of the role.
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

/// The owner role has BYPASSRLS: refused. A wrong password is refused with the key of the user.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn owner_bypassrls_and_wrong_password_are_refused() {
    let ctx = Ctx::new("super").await;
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

/// A superuser is accepted as the owner role, as the application role and as both (5.25, item 1). The two roles stay
/// two roles. A superuser has every power, so no check of a power applies to it. A role that is not a superuser and
/// is a member of a superuser role is still refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn a_superuser_is_accepted_as_owner_role_and_as_application_role() {
    let ctx = Ctx::new("susp").await;
    let alter = |role: &str, what: &str| format!("ALTER ROLE \"{role}\" {what}");
    let admin = ctx.admin("postgres").await;
    // The owner role is a superuser.
    admin.client.batch_execute(&alter(&ctx.owner, "SUPERUSER")).await.unwrap();
    ctx.prepare(&ctx.db).await.expect("a superuser owner role");
    // The application role is a superuser too.
    admin.client.batch_execute(&alter(&ctx.app, "SUPERUSER")).await.unwrap();
    ctx.prepare(&ctx.db).await.expect("two superusers");
    // Only the application role is a superuser, with the other power attributes of the bootstrap role.
    admin.client.batch_execute(&alter(&ctx.owner, "NOSUPERUSER")).await.unwrap();
    admin.client.batch_execute(&alter(&ctx.app, "CREATEROLE CREATEDB REPLICATION BYPASSRLS")).await.unwrap();
    ctx.prepare(&ctx.db).await.expect("a superuser application role with each attribute");
    // The two roles stay two roles.
    let mut same = ctx.owner_options();
    same.user = ctx.app.clone();
    same.password = Some(PW.to_owned());
    let e =
        prepare_schema_with(&ctx.app_options(&ctx.db), &same, &SchemaPlan::current(), &mut |_| {}).await.unwrap_err();
    assert_eq!((e.kind, e.key), (SchemaErrorKind::Refused, "storage.postgres.owner.user"), "{e}");
    // A role without SUPERUSER that is a member of a superuser role keeps the refusal.
    admin
        .client
        .batch_execute(&alter(&ctx.app, "NOSUPERUSER NOCREATEROLE NOCREATEDB NOREPLICATION NOBYPASSRLS"))
        .await
        .unwrap();
    let group = format!("hs{}_susp_g", std::process::id());
    admin.client.batch_execute(&format!("DROP ROLE IF EXISTS \"{group}\"")).await.unwrap();
    admin.client.batch_execute(&format!("CREATE ROLE \"{group}\" NOLOGIN SUPERUSER")).await.unwrap();
    admin.client.batch_execute(&format!("GRANT \"{group}\" TO \"{}\"", ctx.app)).await.unwrap();
    expect_refused(ctx.prepare(&ctx.db).await, "storage.postgres.user", &[&group, "SUPERUSER"]);
    admin.client.batch_execute(&format!("REVOKE \"{group}\" FROM \"{}\"", ctx.app)).await.unwrap();
    admin.client.batch_execute(&format!("DROP ROLE \"{group}\"")).await.unwrap();
    ctx.prepare(&ctx.db).await.unwrap();
    drop(admin);
    ctx.finish().await;
}

/// SP-89: a database that does not exist is made by the owner role when it is a superuser. The owner role owns the
/// new database, the encoding is UTF8, the event comes before the plan, and a second run finds the database. An
/// owner role that is not a superuser, also one with `CREATEDB`, is refused before any change (5.28, step 1).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn a_missing_database_is_made_by_a_superuser_owner_role() {
    let mut ctx = Ctx::new("mkdb").await;
    let admin = ctx.admin("postgres").await;
    let exists = |name: String| {
        let admin = &admin;
        async move {
            let row =
                admin.client.query_one("SELECT count(*) FROM pg_database WHERE datname = $1", &[&name]).await.unwrap();
            row.get::<_, i64>(0) == 1
        }
    };
    // Not a superuser, with or without CREATEDB: refused, and nothing is made.
    let first = format!("hs{}_mkdb_first", std::process::id());
    ctx.dbs.push(first.clone());
    for attr in ["NOCREATEDB", "CREATEDB"] {
        admin.client.batch_execute(&format!("ALTER ROLE \"{}\" {attr}", ctx.owner)).await.unwrap();
        expect_refused(
            ctx.prepare(&first).await,
            "storage.postgres.owner.user",
            &["superuser owner role", &first, "does not exist"],
        );
        assert!(!exists(first.clone()).await, "a refused run makes no database ({attr})");
    }
    // A superuser: the database, then the plan and the schema.
    admin.client.batch_execute(&format!("ALTER ROLE \"{}\" NOCREATEDB SUPERUSER", ctx.owner)).await.unwrap();
    let events = ctx.prepare(&first).await.expect("the owner role makes the database");
    let names: Vec<&str> = events
        .iter()
        .map(|e| match e {
            SchemaEvent::DatabaseCreated { .. } => "database_created",
            SchemaEvent::Plan { .. } => "plan",
            SchemaEvent::Created { .. } => "created",
            _ => "other",
        })
        .collect();
    assert_eq!(names, ["database_created", "plan", "created"], "{events:?}");
    assert!(matches!(&events[0], SchemaEvent::DatabaseCreated { database } if *database == first), "{events:?}");
    let row = admin
        .client
        .query_one(
            "SELECT pg_get_userbyid(datdba), pg_encoding_to_char(encoding) FROM pg_database WHERE datname = $1",
            &[&first],
        )
        .await
        .unwrap();
    assert_eq!((row.get::<_, String>(0), row.get::<_, String>(1)), (ctx.owner.clone(), "UTF8".to_owned()));
    // The second run finds the database: no database event.
    let again = ctx.prepare(&first).await.expect("the second run");
    assert!(again.iter().all(|e| !matches!(e, SchemaEvent::DatabaseCreated { .. })), "{again:?}");
    // The application role works on the new database.
    let app = ctx.as_app(&first).await;
    app.client.query_one("SELECT count(*) FROM public.hune_dashboards", &[]).await.expect("the application role reads");
    drop(app);
    // A name that needs quotes.
    let odd = format!("hs{}_mkdb \"odd\"", std::process::id());
    ctx.dbs.push(odd.clone());
    let events = ctx.prepare(&odd).await.expect("a quoted name");
    assert!(matches!(&events[0], SchemaEvent::DatabaseCreated { database } if *database == odd), "{events:?}");
    assert!(exists(odd).await);
    drop(admin);
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The window, the application role, the grants, the extensions.
// ---------------------------------------------------------------------------------------------

/// An old binary (M = 3) keeps working while a new binary runs the step 4 of this binary, made slow, and the step 5, and
/// after them. The steps name no table of schema 3, so it takes no lock that the old binary waits for (26.17 rules 1 and 2). The window
/// holds. `check_schema` of the old binary refuses when K moves above 3 (SP-39, AL-T05).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn an_old_binary_keeps_working_during_and_after_step_4() {
    let ctx = Ctx::new("rolling").await;
    ctx.prepare_with(&ctx.db, &pg_support::plan3()).await.unwrap();
    let old = PgStore::open_expecting(ctx.app_options(&ctx.db), 3).await.unwrap();
    let store = AnyStore::Postgres(old.clone());
    store.create_folder(&fid("f"), &FolderTitle::parse("Folder").unwrap()).await.unwrap();
    store.create(&fid("f"), &doc("d1", "First"), VersionKind::Create, &meta(1)).await.unwrap();
    old.check_schema().await.expect("window before the step");
    // The binary of schema 5 (the steps 4 and 5): step 6 moves K to 6, so the old binary leaves the window after it.
    let mut plan = pg_support::plan5();
    for s in &mut plan.steps {
        if s.version == 4 {
            s.sql = format!("{}\nSELECT pg_catalog.pg_sleep(3);", s.sql);
        }
    }
    let (app, owner) = (ctx.app_options(&ctx.db), ctx.owner_options());
    let step = tokio::spawn(async move {
        let mut events = Vec::new();
        prepare_schema_with(&app, &owner, &plan, &mut |e| events.push(e)).await.map(|()| events)
    });
    // The old binary works while the step runs (the step holds the lock of the schema, not the tables of schema 3).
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
    let events = step.await.unwrap().expect("the step finishes");
    assert_eq!(kinds(&events), ["plan", "migrated", "migrated"], "{events:?}");
    let admin = ctx.admin(&ctx.db).await;
    assert_eq!((version_row(&admin).await.0, version_row(&admin).await.1), (5, Some(3)), "26.17 rule 1");
    old.check_schema().await.expect("window after the step");
    let current = store.get(&hune_store::conformance::uid("d1")).await.unwrap();
    // The number is far above the saves of the loop (each save of the loop has its own number): a fast run must not reuse one.
    store.save(&doc("d1", "After"), &current.etag, &fid("f"), VersionKind::Save, &meta(1_000_000)).await.unwrap();
    PgStore::open_expecting(ctx.app_options(&ctx.db), 3).await.expect("a new old-binary start inside the window");
    // K moves above 3: the old binary leaves the window.
    admin.client.execute("UPDATE public.hune_schema SET min_reader = 4", &[]).await.unwrap();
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
    assert!(e.message.contains("lower than the schema number 6"), "{e}");
    admin.client.batch_execute("DROP TABLE public.hune_schema").await.unwrap();
    let e = store.check_schema().await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Refused, "{e}");
    assert!(e.message.contains("hune_schema is missing"), "{e}");
    ctx.finish().await;
}

/// `check_schema` gives a temporary error when the connection breaks.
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
    let mut want: BTreeSet<String> = [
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
    // The twelve tables of step 4 with the rights of 26.7 (AL-T03): the tables that only get rows have no UPDATE.
    for t in [
        "hune_alerts",
        "hune_alert_versions",
        "hune_alert_runs",
        "hune_alert_run_log",
        "hune_alert_series",
        "hune_alert_values",
        "hune_alert_incidents",
        "hune_alert_members",
        "hune_alert_incident_channels",
        "hune_alert_outbox",
        "hune_alert_transitions",
        "hune_alert_silences",
    ] {
        let append =
            matches!(t, "hune_alert_versions" | "hune_alert_run_log" | "hune_alert_values" | "hune_alert_transitions");
        for r in ["SELECT", "INSERT", "UPDATE", "DELETE"] {
            if !(append && r == "UPDATE") {
                want.insert(format!("table {t} {app} {r}"));
            }
        }
    }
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

/// The DML of schema 2 (the statements of the released binary, frozen), of schema 3, of schema 4, of schema 5 and of
/// schema 6 run as the application role against the schemas inside the window of their binary: schema 5 for the DML of
/// schema 5, schema 6 for the DML of schema 6, and a schema 7 that an expand-only step made (a table, a column with a
/// default, an index) for the DML of schema 6. The DML of the schemas 2 to 4 does not run on schema 6, because K is 6. The DML of 2 and 3 also runs against the schema 3 of a binary of schema 3, and the DML of 2
/// against the schema 2 that it was made for, so the fixtures are valid (SP-45, AL-T05, 26.17 rule 6).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_dml_of_the_previous_schemas_runs_on_the_new_schemas() {
    let mut ctx = Ctx::new("compat").await;
    // Schema 2 as the released steps made it, with the grants of 5.25.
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
    // Schema 3, as a binary of schema 3 makes it.
    let db3 = ctx.database("three").await;
    ctx.prepare_with(&db3, &pg_support::plan3()).await.unwrap();
    run_dml(&ctx, &db3, DML_2).await;
    run_dml(&ctx, &db3, DML_3).await;
    // Schema 4, as a binary of schema 4 makes it.
    let db4 = ctx.database("four").await;
    ctx.prepare_with(&db4, &pg_support::plan4()).await.unwrap();
    run_dml(&ctx, &db4, DML_2).await;
    run_dml(&ctx, &db4, DML_3).await;
    run_dml(&ctx, &db4, DML_4).await;
    // Schema 5, as a binary of schema 5 makes it. The DML of schema 4 runs on it, and so does the DML of schema 5.
    let db5 = ctx.database("five").await;
    ctx.prepare_with(&db5, &pg_support::plan5()).await.unwrap();
    run_dml(&ctx, &db5, DML_2).await;
    run_dml(&ctx, &db5, DML_3).await;
    run_dml(&ctx, &db5, DML_4).await;
    run_dml(&ctx, &db5, DML_5).await;
    // Schema 6: the real step 6. K is 6, so the DML of the schemas 2 to 4 does not run on it (26.17 rule 6). The DML of
    // schema 5 runs without the statements of the dropped table, and the DML of schema 6 runs (AL-T45).
    let db6 = ctx.database("six").await;
    ctx.prepare(&db6).await.unwrap();
    run_dml_on_6(&ctx, &db6, DML_5).await;
    run_dml(&ctx, &db6, DML_6).await;
    // The statements that name the dropped table fail on schema 6.
    let e = try_dml(&ctx, &db6, DML_5).await.expect_err("P27 of schema 5 names the dropped table");
    assert!(e.starts_with("P27 on"), "{e}");
    let old_p27 = dml_entries(DML_5).into_iter().find(|e| e.id == "P27").expect("P27");
    assert!(old_p27.gone_in_6);
    // An old INSERT of a pair and of an outbox row gives dest = the empty text, and an old UPDATE of a pair by
    // incident_id and channel changes that pair (AL-T45).
    let app = ctx.as_app(&db6).await;
    app.client
        .batch_execute(
            "INSERT INTO hune_alert_incidents (id, uid, kind, level, opened_at, closed_at, open_key) \
               VALUES ('00000000-0000-7000-8000-000000000001', 'a1', 'firing', 'warning', now(), NULL, 'a1|firing'); \
             INSERT INTO hune_alert_incident_channels (incident_id, channel, step, created_at, repeat_from, next_seq) \
               VALUES ('00000000-0000-7000-8000-000000000001', 'ops', 1, now(), NULL, 1); \
             INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, due_at, \
               attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) \
               VALUES ('00000000-0000-7000-8000-0000000000a1', '00000000-0000-7000-8000-000000000001', 'ops', 1, 'raised', 1, \
               'warning', NULL, 'pending', now(), now(), 0, NULL, NULL, false, NULL, NULL, NULL); \
             UPDATE hune_alert_incident_channels SET next_seq = 7 \
              WHERE incident_id = '00000000-0000-7000-8000-000000000001' AND channel = 'ops'",
        )
        .await
        .expect("the statements of schema 5 on schema 6");
    let admin6 = ctx.admin(&db6).await;
    let pair = admin6
        .client
        .query_one("SELECT dest, dest_label, next_seq FROM hune_alert_incident_channels", &[])
        .await
        .unwrap();
    assert_eq!(
        (pair.get::<_, String>(0), pair.get::<_, Option<String>>(1), pair.get::<_, i32>(2)),
        (String::new(), None, 7)
    );
    let outbox_dest: String = admin6.client.query_one("SELECT dest FROM hune_alert_outbox", &[]).await.unwrap().get(0);
    assert_eq!(outbox_dest, "");
    admin6
        .client
        .batch_execute(
            "DELETE FROM hune_alert_outbox; DELETE FROM hune_alert_incident_channels; DELETE FROM hune_alert_incidents",
        )
        .await
        .unwrap();
    // Schema 7: an expand-only step adds a table, a column with a default, and an index. The DML of schema 6 runs
    // on it, and so does the DML of schema 5 without the dropped table.
    let step = "CREATE TABLE public.hune_sp (id integer); \
                ALTER TABLE public.hune_dashboards ADD COLUMN extra text NOT NULL DEFAULT 'x'; \
                ALTER TABLE public.hune_folders ADD COLUMN note text; \
                CREATE INDEX hune_sp_id ON public.hune_sp (id)";
    let db7 = ctx.database("seven").await;
    ctx.prepare(&db7).await.unwrap();
    ctx.prepare_with(&db7, &plan7(step, 6)).await.unwrap();
    run_dml_on_6(&ctx, &db7, DML_5).await;
    run_dml(&ctx, &db7, DML_6).await;
    // The new objects hold rows: a row in the new table, and rows with a value in the new columns. The old
    // DML runs again, with rows that it does not know in the tables that it uses.
    let admin = ctx.admin(&db7).await;
    admin
        .client
        .batch_execute(
            "INSERT INTO public.hune_sp VALUES (1), (2); \
             INSERT INTO public.hune_folders (id, title, created_at, updated_at, note) \
               VALUES ('n9', 'Nine', now(), now(), 'a note'); \
             INSERT INTO public.hune_dashboards (uid, folder_id, version, etag, format_version, title, document, \
               updated_at, updated_by, extra) \
               VALUES ('n9', 'n9', 1, repeat('a', 64), 3, 'Nine', '{}', now(), 'fixture', 'other'), \
                      ('n8', NULL, 1, repeat('b', 64), 3, 'Eight', '{}', now(), 'fixture', 'other')",
        )
        .await
        .unwrap();
    run_dml_on_6(&ctx, &db7, DML_5).await;
    run_dml(&ctx, &db7, DML_6).await;
    ctx.finish().await;
}

/// The compat test binds and decodes the types of the old binary, not the types that the server infers. A scratch
/// schema where `format_version` is `bigint` makes the old binary fail at the write (it binds an `i32`), so the run
/// fails; a column of the answer that changes its type fails the decode in the same way.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_dml_run_fails_when_a_column_changes_its_type() {
    let mut ctx = Ctx::new("compat2").await;
    for (suffix, alter, needle) in [
        ("fv", "ALTER TABLE public.hune_dashboards ALTER COLUMN format_version TYPE bigint", "P16"),
        ("ver", "ALTER TABLE public.hune_versions ALTER COLUMN version TYPE integer", "P15"),
    ] {
        let db = ctx.database(suffix).await;
        ctx.prepare(&db).await.unwrap();
        ctx.admin(&db).await.client.batch_execute(alter).await.unwrap();
        let e = try_dml(&ctx, &db, DML_2).await.expect_err(alter);
        assert!(e.contains(needle), "{alter}: {e}");
    }
    ctx.finish().await;
}

/// One parameter of a fixture statement, from a `-- @param <kind>:<value>` line. The Rust type is the one that the
/// old binary binds: the test never takes the type that the server infers for the parameter.
fn param_of(kind: &str, value: &str) -> Box<dyn tokio_postgres::types::ToSql + Sync + Send> {
    match kind {
        "text" => Box::new(value.to_owned()),
        "text?" => Box::new((value != "NULL").then(|| value.to_owned())),
        "i32" => Box::new(value.parse::<i32>().unwrap()),
        "i64" => Box::new(value.parse::<i64>().unwrap()),
        "time" => Box::new(std::time::SystemTime::now()),
        "texts" => Box::new(value.split(',').map(str::to_owned).collect::<Vec<String>>()),
        other => panic!("unknown parameter kind {other:?}"),
    }
}

/// Decodes one column of a result row with exactly the Rust type of the fixture. A wrong column type is an error.
fn decode_column(row: &tokio_postgres::Row, column: &str, ty: &str) -> Result<(), String> {
    let by_index = column.strip_prefix('#').map(|i| i.parse::<usize>().unwrap());
    macro_rules! get {
        ($t:ty) => {
            match by_index {
                Some(i) => row.try_get::<_, $t>(i).map(drop),
                None => row.try_get::<_, $t>(column).map(drop),
            }
        };
    }
    let r = match ty {
        "text" => get!(String),
        "text?" => get!(Option<String>),
        "i32" => get!(i32),
        "i32?" => get!(Option<i32>),
        "i64" => get!(i64),
        "i64?" => get!(Option<i64>),
        "bool" => get!(bool),
        "time" => get!(std::time::SystemTime),
        other => panic!("unknown result type {other:?}"),
    };
    r.map_err(|e| format!("the column {column} as {ty}: {e}"))
}

/// One entry of a DML fixture: the id, the parameter sets, the columns to decode and the SQL text.
struct DmlEntry {
    id: String,
    sets: Vec<Vec<(String, String)>>,
    result: Vec<(String, String)>,
    sql: String,
    /// The statement names the table that step 6 dropped (`-- @gone-in 6`).
    gone_in_6: bool,
}

fn dml_entries(fixture: &str) -> Vec<DmlEntry> {
    let mut entries: Vec<DmlEntry> = Vec::new();
    for line in fixture.lines() {
        if let Some(id) = line.strip_prefix("-- @stmt ") {
            entries.push(DmlEntry {
                id: id.trim().to_owned(),
                sets: vec![Vec::new()],
                result: Vec::new(),
                sql: String::new(),
                gone_in_6: false,
            });
        } else if let Some(e) = entries.last_mut() {
            if let Some(p) = line.strip_prefix("-- @param ") {
                let (k, v) = p.split_once(':').expect("kind:value");
                e.sets.last_mut().unwrap().push((k.to_owned(), v.to_owned()));
            } else if line == "-- @gone-in 6" {
                e.gone_in_6 = true;
            } else if line == "-- @set" {
                e.sets.push(Vec::new());
            } else if let Some(r) = line.strip_prefix("-- @result ") {
                e.result = r
                    .split(',')
                    .map(|c| {
                        let (name, ty) = c.rsplit_once(':').expect("column:type");
                        (name.to_owned(), ty.to_owned())
                    })
                    .collect();
            } else {
                e.sql.push_str(line);
                e.sql.push('\n');
            }
        }
    }
    entries
}

/// Runs each statement of a DML fixture, in order, as the application role, once for each parameter set. Each run
/// binds the parameters with the types of the fixture, and decodes each row with the types of the fixture. It gives
/// the first failure.
async fn try_dml(ctx: &Ctx, db: &str, fixture: &str) -> Result<(), String> {
    try_dml_on(ctx, db, fixture, false).await
}

/// The same, and `on_6` leaves out the statements that name the table that step 6 dropped.
async fn try_dml_on(ctx: &Ctx, db: &str, fixture: &str, on_6: bool) -> Result<(), String> {
    let app = ctx.as_app(db).await;
    app.client.batch_execute("SET search_path = public").await.unwrap();
    let entries = dml_entries(fixture);
    assert!(entries.len() >= 30);
    for e in entries.into_iter().filter(|e| !(on_6 && e.gone_in_6)) {
        let stmt = app.client.prepare(&e.sql).await.map_err(|err| format!("{} on {db}: prepare: {err}", e.id))?;
        for (n, set) in e.sets.iter().enumerate() {
            assert_eq!(stmt.params().len(), set.len(), "{}: the fixture gives the parameters", e.id);
            let values: Vec<_> = set.iter().map(|(k, v)| param_of(k, v)).collect();
            let refs: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> = values.iter().map(|b| &**b as _).collect();
            let rows = app.client.query(&stmt, &refs).await.map_err(|err| {
                format!(
                    "{} (set {n}) on {db}: {err}: {}",
                    e.id,
                    err.as_db_error().map_or_else(String::new, |d| d.message().to_owned())
                )
            })?;
            if !e.result.is_empty() {
                assert!(!rows.is_empty(), "{} (set {n}) on {db}: the statement gives no row to decode", e.id);
            }
            for row in &rows {
                for (column, ty) in &e.result {
                    decode_column(row, column, ty).map_err(|err| format!("{} (set {n}) on {db}: {err}", e.id))?;
                }
            }
        }
    }
    Ok(())
}

/// Runs a DML fixture and fails the test on the first failure.
async fn run_dml(ctx: &Ctx, db: &str, fixture: &str) {
    if let Err(e) = try_dml(ctx, db, fixture).await {
        panic!("{e}");
    }
}

/// Runs a DML fixture on schema 6 or newer: the statements that name the dropped table are left out.
async fn run_dml_on_6(ctx: &Ctx, db: &str, fixture: &str) {
    if let Err(e) = try_dml_on(ctx, db, fixture, true).await {
        panic!("{e}");
    }
}

// ---------------------------------------------------------------------------------------------
// Lot F2: the classification of lock waits, the owner session settings and the events.
// ---------------------------------------------------------------------------------------------

/// A TCP proxy that records the text of each Parse message that a client sends. It lets a test count the
/// statements that a store sends. `cut` closes each open connection.
struct SniffProxy {
    port: u16,
    parses: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    cut: tokio::sync::watch::Sender<u64>,
    task: tokio::task::JoinHandle<()>,
}

impl SniffProxy {
    async fn start(host: &str, port: u16) -> SniffProxy {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.expect("bind the proxy");
        let local = listener.local_addr().expect("proxy address").port();
        let target: std::net::SocketAddr = format!("{host}:{port}").parse().expect("target address");
        let parses = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (cut, _) = tokio::sync::watch::channel(0u64);
        let (log, tx) = (parses.clone(), cut.clone());
        let task = tokio::spawn(async move {
            loop {
                let Ok((inbound, _)) = listener.accept().await else { return };
                let (log, mut rx) = (log.clone(), tx.subscribe());
                tokio::spawn(async move {
                    let Ok(outbound) = tokio::net::TcpStream::connect(target).await else { return };
                    let (mut ci, mut co) = inbound.into_split();
                    let (mut si, mut so) = outbound.into_split();
                    let up = async move {
                        // The startup message has no type byte. Each later message is a type byte, a length
                        // that counts itself, and the body.
                        let (mut buf, mut started, mut chunk) = (Vec::<u8>::new(), false, vec![0u8; 8192]);
                        loop {
                            let Ok(n) = ci.read(&mut chunk).await else { return };
                            if n == 0 {
                                return;
                            }
                            buf.extend_from_slice(&chunk[..n]);
                            loop {
                                let skip = usize::from(started);
                                if buf.len() < skip + 4 {
                                    break;
                                }
                                let len = u32::from_be_bytes([buf[skip], buf[skip + 1], buf[skip + 2], buf[skip + 3]])
                                    as usize;
                                if buf.len() < skip + len {
                                    break;
                                }
                                if started && buf[0] == b'P' {
                                    let body = &buf[5..1 + len];
                                    let name_end = body.iter().position(|b| *b == 0).unwrap_or(0);
                                    let rest = &body[name_end + 1..];
                                    let end = rest.iter().position(|b| *b == 0).unwrap_or(rest.len());
                                    log.lock().unwrap().push(String::from_utf8_lossy(&rest[..end]).into_owned());
                                }
                                started = true;
                                buf.drain(..skip + len);
                            }
                            if so.write_all(&chunk[..n]).await.is_err() {
                                return;
                            }
                        }
                    };
                    let down = async move {
                        let _ = tokio::io::copy(&mut si, &mut co).await;
                    };
                    tokio::select! { _ = up => {} _ = down => {} _ = rx.changed() => {} }
                });
            }
        });
        SniffProxy { port: local, parses, cut, task }
    }

    /// The texts of the Parse messages since the last call.
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.parses.lock().unwrap())
    }

    fn cut(&self) {
        self.cut.send_modify(|n| *n += 1);
    }
}

impl Drop for SniffProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// An admin DDL waits behind a long reader, and the read of `check_schema` queues behind the DDL for longer than
/// the statement timeout of the pool. This is a wait, not a refusal: the process must not stop (L1).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn check_schema_lock_wait_is_temporary() {
    let ctx = Ctx::new("l1").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let mut o = ctx.app_options(&ctx.db);
    o.statement_timeout = Duration::from_secs(1);
    let store = PgStore::open(o).await.unwrap();
    store.check_schema().await.unwrap();
    let reader = ctx.admin(&ctx.db).await;
    reader.client.batch_execute("BEGIN; SELECT version FROM public.hune_schema").await.unwrap();
    let ddl = ctx.admin(&ctx.db).await;
    let ddl = tokio::spawn(async move {
        let r = ddl
            .client
            .batch_execute("BEGIN; SET LOCAL lock_timeout = '6s'; ALTER TABLE public.hune_schema ADD COLUMN rv integer")
            .await;
        drop(ddl);
        r
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    let r = store.check_schema().await;
    reader.client.batch_execute("ROLLBACK").await.unwrap();
    let _ = ddl.await;
    let e = r.expect_err("the read waits behind the DDL");
    assert_eq!(e.kind, SchemaErrorKind::Temporary, "a lock wait must not stop the process: {e:?}");
    assert_eq!(e.sqlstate.as_deref(), Some("57014"), "{e:?}");
    ctx.finish().await;
}

/// The same wait at the open of the store: a start check that waits behind a lock is a wait (L2).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn open_lock_wait_is_temporary() {
    let ctx = Ctx::new("l2").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let blocker = ctx.admin(&ctx.db).await;
    blocker.client.batch_execute("BEGIN; LOCK TABLE public.hune_schema IN ACCESS EXCLUSIVE MODE").await.unwrap();
    let mut o = ctx.app_options(&ctx.db);
    o.statement_timeout = Duration::from_secs(1);
    let r = PgStore::open(o).await;
    blocker.client.batch_execute("ROLLBACK").await.unwrap();
    let e = r.expect_err("the open waits");
    assert_eq!(e.kind, PgOpenErrorKind::Temporary, "{e:?}");
    ctx.finish().await;
}

/// A permission error and a missing table at the open are not waits: the open gives a permanent error (L2).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn open_permission_error_is_permanent() {
    let ctx = Ctx::new("l2p").await;
    ctx.prepare(&ctx.db).await.unwrap();
    ctx.admin(&ctx.db)
        .await
        .client
        .batch_execute(&format!("REVOKE SELECT ON public.hune_schema FROM \"{}\"", ctx.app))
        .await
        .unwrap();
    let e = PgStore::open(ctx.app_options(&ctx.db)).await.expect_err("no right to read the version");
    assert_ne!(e.kind, PgOpenErrorKind::Temporary, "{e:?}");
    ctx.finish().await;
}

/// The open and `check_schema` read N and K with one statement, so the two numbers come from one snapshot (L3).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn open_and_check_schema_read_the_version_with_one_statement() {
    let ctx = Ctx::new("l3").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let proxy = SniffProxy::start(&ctx.cfg.host, ctx.cfg.port).await;
    let mut o = ctx.app_options(&ctx.db);
    o.host = "127.0.0.1".to_owned();
    o.port = proxy.port;
    let store = PgStore::open(o).await.unwrap();
    // The statements that read the version row, and the statements that look at the column in the catalog.
    let reads = |texts: Vec<String>| {
        let version_reads = texts.iter().filter(|t| t.contains("FROM hune_schema")).count();
        let catalog_reads = texts.iter().filter(|t| t.contains("pg_attribute")).count();
        let one = texts.iter().filter(|t| t.contains("FROM hune_schema")).all(|t| t.contains("min_reader"));
        (version_reads, catalog_reads, one)
    };
    assert_eq!(reads(proxy.take()), (1, 0, true), "open");
    // A new connection has no cached statement: the check shows every statement that it sends.
    proxy.cut();
    tokio::time::sleep(Duration::from_millis(300)).await;
    store.check_schema().await.unwrap();
    assert_eq!(reads(proxy.take()), (1, 0, true), "check_schema");
    ctx.finish().await;
}

/// The platform sets `default_transaction_isolation = 'repeatable read'` on the owner role. Two replicas upgrade a
/// schema-2 store together: one migrates, the other finds the schema current (L4).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn repeatable_read_default_concurrent_upgrade() {
    let mut ctx = Ctx::new("l4a").await;
    let db = ctx.legacy("legacy", 2).await;
    let admin = ctx.admin("postgres").await;
    admin
        .client
        .batch_execute(&format!("ALTER ROLE \"{}\" SET default_transaction_isolation = 'repeatable read'", ctx.owner))
        .await
        .unwrap();
    let mut plan = SchemaPlan::current();
    for s in &mut plan.steps {
        if s.version == 3 {
            s.sql = format!("SELECT pg_catalog.pg_sleep(2); {}", s.sql);
        }
    }
    let out = two_replicas(&ctx, &db, &plan).await;
    for r in &out {
        assert!(r.is_ok(), "each replica starts: {r:?}");
    }
    let names: Vec<_> = out.iter().map(|r| kinds(r.as_ref().unwrap())).collect();
    assert!(
        names.contains(&vec!["plan", "migrated", "migrated", "migrated", "migrated"])
            && names.contains(&vec!["plan", "current"]),
        "{names:?}"
    );
    ctx.finish().await;
}

/// The same with an empty database: one replica creates the schema, the other finds it current (L4).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn repeatable_read_default_concurrent_create() {
    let ctx = Ctx::new("l4b").await;
    ctx.admin("postgres")
        .await
        .client
        .batch_execute(&format!("ALTER ROLE \"{}\" SET default_transaction_isolation = 'repeatable read'", ctx.owner))
        .await
        .unwrap();
    let mut plan = SchemaPlan::current();
    plan.base = format!("{} SELECT pg_catalog.pg_sleep(2);", plan.base);
    let out = two_replicas(&ctx, &ctx.db, &plan).await;
    for r in &out {
        assert!(r.is_ok(), "each replica starts: {r:?}");
    }
    let names: Vec<_> = out.iter().map(|r| kinds(r.as_ref().unwrap())).collect();
    assert!(names.contains(&vec!["plan", "created"]) && names.contains(&vec!["plan", "current"]), "{names:?}");
    ctx.finish().await;
}

/// Two replicas start with 300 ms between them. Each result is the list of events, or the error.
async fn two_replicas(ctx: &Ctx, db: &str, plan: &SchemaPlan) -> Vec<Result<Vec<SchemaEvent>, SchemaError>> {
    let mut tasks = Vec::new();
    for i in 0..2 {
        let (app, owner, plan) = (ctx.app_options(db), ctx.owner_options(), plan.clone());
        tasks.push(tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300 * i)).await;
            let mut events = Vec::new();
            prepare_schema_with(&app, &owner, &plan, &mut |e| events.push(e)).await.map(|()| events)
        }));
    }
    let mut out = Vec::new();
    for t in tasks {
        out.push(t.await.unwrap());
    }
    out
}

/// The platform sets `transaction_timeout = '1s'` on the owner role (PostgreSQL 17 and later). A step that runs
/// longer than that still works: the owner session sets its own value (L4).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn transaction_timeout_on_the_owner_role_does_not_stop_the_start() {
    let ctx = Ctx::new("l4c").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let admin = ctx.admin("postgres").await;
    let version: i32 =
        admin.client.query_one("SELECT current_setting('server_version_num')::int", &[]).await.unwrap().get(0);
    if version < 170_000 {
        println!("transaction_timeout does not exist before PostgreSQL 17: the case does not apply");
        ctx.finish().await;
        return;
    }
    admin.client.batch_execute(&format!("ALTER ROLE \"{}\" SET transaction_timeout = '1s'", ctx.owner)).await.unwrap();
    let plan = plan7("CREATE TABLE public.hune_sp (id integer); SELECT pg_catalog.pg_sleep(2.5)", 3);
    let events = ctx.prepare_with(&ctx.db, &plan).await.expect("the step runs longer than the role timeout");
    assert_eq!(kinds(&events), ["plan", "migrated"], "{events:?}");
    ctx.finish().await;
}

/// The owner session sets the values of the schema work: a step reads them from the session (L4).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_owner_session_has_the_settings_of_the_schema_work() {
    let ctx = Ctx::new("l4d").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let admin = ctx.admin(&ctx.db).await;
    let version: i32 =
        admin.client.query_one("SELECT current_setting('server_version_num')::int", &[]).await.unwrap().get(0);
    admin
        .client
        .batch_execute(&format!("ALTER ROLE \"{}\" SET default_transaction_isolation = 'repeatable read'", ctx.owner))
        .await
        .unwrap();
    let step = "CREATE TABLE public.hune_sp AS SELECT name::text AS name, setting::text AS setting FROM pg_catalog.pg_settings \
                WHERE name IN ('client_connection_check_interval', 'tcp_keepalives_idle', 'tcp_keepalives_interval', \
                'tcp_keepalives_count', 'tcp_user_timeout', 'idle_in_transaction_session_timeout', 'transaction_isolation', \
                'statement_timeout', 'lock_timeout', 'transaction_timeout')";
    ctx.prepare_with(&ctx.db, &plan7(step, 3)).await.expect("step 6");
    let rows = admin.client.query("SELECT name, setting FROM public.hune_sp", &[]).await.unwrap();
    let get = |n: &str| rows.iter().find(|r| r.get::<_, String>(0) == n).map(|r| r.get::<_, String>(1));
    assert_eq!(get("client_connection_check_interval").as_deref(), Some("1000"));
    assert_eq!(get("tcp_keepalives_idle").as_deref(), Some("10"));
    assert_eq!(get("tcp_keepalives_interval").as_deref(), Some("5"));
    assert_eq!(get("tcp_keepalives_count").as_deref(), Some("3"));
    assert_eq!(get("tcp_user_timeout").as_deref(), Some("10000"));
    assert_eq!(get("idle_in_transaction_session_timeout").as_deref(), Some("5000"), "the connect timeout");
    assert_eq!(get("transaction_isolation").as_deref(), Some("read committed"));
    assert_eq!(get("statement_timeout").as_deref(), Some("60000"));
    assert_eq!(get("lock_timeout").as_deref(), Some("30000"));
    if version >= 170_000 {
        assert_eq!(get("transaction_timeout").as_deref(), Some("0"));
    }
    ctx.finish().await;
}

/// The number of sessions of a role on a database, without the session of the caller.
async fn owner_backends(admin: &Conn, db: &str, owner: &str) -> i64 {
    admin
        .client
        .query_one(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = $1 AND usename = $2 AND pid <> pg_backend_pid()",
            &[&db, &owner],
        )
        .await
        .unwrap()
        .get(0)
}

/// The child of the test `a_dead_client_frees_the_owner_backend_in_a_lock_wait`: its step waits for a lock.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "child of a_dead_client_frees_the_owner_backend_in_a_lock_wait"]
async fn kill_9_lock_child() {
    let Ok(db) = std::env::var("HUNE_SCHEMA_CHILD_DB") else { return };
    let (owner, app) =
        (std::env::var("HUNE_SCHEMA_CHILD_OWNER").unwrap(), std::env::var("HUNE_SCHEMA_CHILD_APP").unwrap());
    let cfg = PgTestConfig {
        owner_user: owner,
        owner_password: PW.to_owned(),
        app_user: app,
        app_password: PW.to_owned(),
        ..config()
    };
    let plan = plan7("CREATE TABLE public.hune_sp (id integer); ALTER TABLE public.hune_folders ADD COLUMN lw text", 3);
    let r = prepare_schema_with(&cfg.app_options(&db, 100), &cfg.owner_options(), &plan, &mut |_| {}).await;
    println!("child ended: {r:?}");
}

/// A client that dies with SIGKILL while its step waits for a lock: the server notices the closed connection and
/// ends the owner backend within seconds, so the backend does not hold its place in the lock queue (L4).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn a_dead_client_frees_the_owner_backend_in_a_lock_wait() {
    let ctx = Ctx::new("l4e").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let admin = ctx.admin(&ctx.db).await;
    let blocker = ctx.admin(&ctx.db).await;
    blocker.client.batch_execute("BEGIN; LOCK TABLE public.hune_folders IN ACCESS SHARE MODE").await.unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "kill_9_lock_child", "--include-ignored", "--nocapture", "--test-threads=1"])
        .env("HUNE_SCHEMA_CHILD_DB", &ctx.db)
        .env("HUNE_SCHEMA_CHILD_OWNER", &ctx.owner)
        .env("HUNE_SCHEMA_CHILD_APP", &ctx.app)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("start the child");
    // Wait until the owner backend waits for the lock.
    let t = Instant::now();
    loop {
        let n: i64 = admin
            .client
            .query_one(
                "SELECT count(*) FROM pg_stat_activity WHERE datname = $1 AND usename = $2 AND wait_event_type = 'Lock' \
                 AND wait_event = 'relation'",
                &[&ctx.db, &ctx.owner],
            )
            .await
            .unwrap()
            .get(0);
        if n > 0 {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(60), "the step does not wait");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    child.kill().expect("SIGKILL");
    child.wait().unwrap();
    let killed = Instant::now();
    loop {
        if owner_backends(&admin, &ctx.db, &ctx.owner).await == 0 {
            break;
        }
        assert!(killed.elapsed() < Duration::from_secs(3), "the owner backend stays after the death of its client");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    blocker.client.batch_execute("ROLLBACK").await.unwrap();
    ctx.finish().await;
}

/// The Plan event comes after the lock: the version moves between the first attempt and the lock, and `Migrated`
/// starts from the version that the run read under the lock (L5).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_plan_and_migrated_start_from_the_locked_version() {
    let mut ctx = Ctx::new("l5a").await;
    let db = ctx.legacy("legacy", 2).await;
    let admin = ctx.admin(&db).await;
    admin.client.query_one("SELECT pg_advisory_lock($1)", &[&LOCK_KEY]).await.unwrap();
    let (app, owner) = (ctx.app_options(&db), ctx.owner_options());
    let run = tokio::spawn(async move {
        let mut events = Vec::new();
        prepare_schema_with(&app, &owner, &plan7(STEP_7, 6), &mut |e| events.push(e)).await.map(|()| events)
    });
    // Wait until the run waits for the advisory lock.
    let t = Instant::now();
    loop {
        let n: i64 = admin
            .client
            .query_one(
                "SELECT count(*) FROM pg_stat_activity WHERE datname = $1 AND usename = $2 AND wait_event_type = 'Lock' \
                 AND wait_event = 'advisory'",
                &[&db, &ctx.owner],
            )
            .await
            .unwrap()
            .get(0);
        if n > 0 {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // Another binary (M = 3) upgrades 2 to 3 while it holds the lock. The run then applies the steps 4 to 7.
    let step3 = STEP_SQL.iter().find(|(v, _)| *v == 3).unwrap().1;
    admin
        .client
        .batch_execute(&format!("{step3}; UPDATE public.hune_schema SET version = 3, min_reader = 3"))
        .await
        .unwrap();
    admin.client.query_one("SELECT pg_advisory_unlock($1)", &[&LOCK_KEY]).await.unwrap();
    let events = run.await.unwrap().unwrap();
    assert_eq!(kinds(&events), ["plan", "migrated", "migrated", "migrated", "migrated"], "{events:?}");
    assert!(
        matches!(&events[0], SchemaEvent::Plan { from: 3, to: 7, steps, .. } if steps == &[4, 5, 6, 7]),
        "{events:?}"
    );
    assert!(matches!(events[1], SchemaEvent::Migrated { from: 3, to: 4, step: 4, .. }), "{events:?}");
    assert!(matches!(events[2], SchemaEvent::Migrated { from: 4, to: 5, step: 5, .. }), "{events:?}");
    assert!(matches!(events[3], SchemaEvent::Migrated { from: 5, to: 6, step: 6, .. }), "{events:?}");
    assert!(matches!(events[4], SchemaEvent::Migrated { from: 6, to: 7, step: 7, .. }), "{events:?}");
    ctx.finish().await;
}

/// A replica that waited for the lock finds the schema made: its Plan says from = M and has no step (L5).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_plan_of_a_replica_that_waited_has_no_step() {
    let mut ctx = Ctx::new("l5b").await;
    let db = ctx.legacy("legacy", 2).await;
    let mut plan = SchemaPlan::current();
    for s in &mut plan.steps {
        if s.version == 3 {
            s.sql = format!("SELECT pg_catalog.pg_sleep(2); {}", s.sql);
        }
    }
    let out = two_replicas(&ctx, &db, &plan).await;
    let second = out[1].as_ref().expect("the second replica starts");
    assert_eq!(kinds(second), ["plan", "current"], "{second:?}");
    assert!(matches!(&second[0], SchemaEvent::Plan { from: 6, to: 6, steps, .. } if steps.is_empty()), "{second:?}");
    let first = out[0].as_ref().expect("the first replica starts");
    assert!(
        matches!(&first[0], SchemaEvent::Plan { from: 2, to: 6, steps, .. } if steps == &[3, 4, 5, 6]),
        "{first:?}"
    );
    ctx.finish().await;
}

/// The owner role lacks CONNECT on the database: the schema work is refused and names the key and the right. The
/// application role without CONNECT gives a permanent error at the open (L6). The start gave the application role an
/// explicit CONNECT, so the revoke names it, the owner role and PUBLIC.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn a_role_without_connect_is_refused() {
    let ctx = Ctx::new("l6").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let admin = ctx.admin(&ctx.db).await;
    admin
        .client
        .batch_execute(&format!(
            "REVOKE CONNECT ON DATABASE \"{}\" FROM PUBLIC, \"{}\", \"{}\"",
            ctx.db, ctx.owner, ctx.app
        ))
        .await
        .unwrap();
    let e = expect_refused(
        ctx.prepare(&ctx.db).await,
        "storage.postgres.owner.user",
        &["storage.postgres.owner.user", &ctx.owner, "lacks CONNECT on the database", &ctx.db],
    );
    assert_eq!(e.sqlstate.as_deref(), Some("42501"));
    let e = PgStore::open(ctx.app_options(&ctx.db)).await.expect_err("no CONNECT right");
    assert_eq!(e.kind, PgOpenErrorKind::Permanent, "{e:?}");
    ctx.finish().await;
}
