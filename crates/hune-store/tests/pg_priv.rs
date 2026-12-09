// SPDX-License-Identifier: MIT OR Apache-2.0
//! The privileges and the object checks of the schema work on a real PostgreSQL server: the powers of the
//! two roles, the owner of the schema `public`, the exact grants, the foreign objects, the fingerprints of the
//! tables, the names in the messages, the channel binding and the holder of the schema lock.
//!
//! Each test makes its own roles and databases. The tests are ignored without a server: run
//! `tests/ci/store-pg.sh`.
#![cfg(feature = "conformance")]

mod pg_support;

use std::collections::BTreeSet;
use std::time::Duration;

use hune_store::conformance::pg::PgTestConfig;
use hune_store::postgres::prepare_schema_with;
use hune_store::postgres::schema::{SchemaFunction, SchemaPlan, SchemaStep, SchemaTable, read_fingerprint};
use hune_store::{
    PgOpenErrorKind, PgOptions, PgOwnerOptions, PgSslMode, PgStore, SchemaError, SchemaErrorKind, SchemaEvent,
};
use pg_support::{ca_pem, config, server_name};
use tokio_postgres::NoTls;

const PW: &str = "test-pw";
const LOCK_KEY: i64 = 8_532_464_671_393_841_153;
const RELEASED_1: &str = include_str!("fixtures/released/0001.sql");
const RELEASED_2: &str = include_str!("fixtures/released/0002.sql");
const KEY_OWNER: &str = "storage.postgres.owner.user";
const KEY_APP: &str = "storage.postgres.user";
const KEY_DB: &str = "storage.postgres.database";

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
    roles: Vec<String>,
}

impl Ctx {
    /// Makes an owner role, an application role and a database that the owner role owns.
    async fn new(tag: &str) -> Ctx {
        let base = config();
        let pid = std::process::id();
        let (owner, app) = (format!("hp{pid}_{tag}_o"), format!("hp{pid}_{tag}_a"));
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
        let mut ctx =
            Ctx { cfg, db: String::new(), owner, app, tag: tag.to_owned(), dbs: Vec::new(), roles: Vec::new() };
        ctx.db = ctx.database("main").await;
        ctx
    }

    /// Makes another empty database that the owner role owns.
    async fn database(&mut self, suffix: &str) -> String {
        let name = format!("hp{}_{}_{suffix}", std::process::id(), self.tag);
        self.cfg.empty_database(&name).await;
        self.dbs.push(name.clone());
        name
    }

    /// Makes a role with `options` (for example `LOGIN CREATEDB`). Its name is `hp<pid>_<tag>_<suffix>`.
    async fn role(&mut self, suffix: &str, options: &str) -> String {
        let name = format!("hp{}_{}_{suffix}", std::process::id(), self.tag);
        let admin = self.admin("postgres").await;
        admin.client.batch_execute(&format!("DROP ROLE IF EXISTS \"{name}\"")).await.unwrap();
        admin.client.batch_execute(&format!("CREATE ROLE \"{name}\" PASSWORD '{PW}' {options}")).await.unwrap();
        self.roles.push(name.clone());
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
    /// released SQL of the steps up to `version`, run by the owner role.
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
        db
    }

    /// Drops the databases and the roles.
    async fn finish(self) {
        let admin = self.cfg.admin("postgres").await;
        for db in &self.dbs {
            admin.client.batch_execute(&format!("DROP DATABASE IF EXISTS \"{db}\" WITH (FORCE)")).await.ok();
        }
        for r in self.roles.iter().chain([&self.owner, &self.app]) {
            admin.client.batch_execute(&format!("DROP ROLE IF EXISTS \"{r}\"")).await.ok();
        }
    }
}

async fn datacl(c: &Conn, db: &str) -> String {
    c.client.query_one("SELECT datacl::text FROM pg_database WHERE datname = $1", &[&db]).await.unwrap().get(0)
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

fn expect_refused(r: Result<Vec<SchemaEvent>, SchemaError>, key: &str, needles: &[&str]) -> SchemaError {
    let e = r.expect_err("the run must be refused");
    assert_eq!(e.kind, SchemaErrorKind::Refused, "{e}");
    assert_eq!(e.key, key, "{e}");
    for n in needles {
        assert!(e.message.contains(n), "the message must hold {n:?}: {e}");
    }
    e
}

/// Gives `member` the role `group` without INHERIT: `WITH INHERIT FALSE, SET TRUE` from PostgreSQL 16, and a
/// role with `NOINHERIT` before.
async fn grant_without_inherit(admin: &Conn, group: &str, member: &str) {
    let version: String = admin.client.query_one("SHOW server_version_num", &[]).await.unwrap().get(0);
    if version.parse::<i32>().unwrap() >= 160_000 {
        admin
            .client
            .batch_execute(&format!("GRANT \"{group}\" TO \"{member}\" WITH INHERIT FALSE, SET TRUE"))
            .await
            .unwrap();
    } else {
        admin
            .client
            .batch_execute(&format!("GRANT \"{group}\" TO \"{member}\"; ALTER ROLE \"{member}\" NOINHERIT"))
            .await
            .unwrap();
    }
}

/// A plan with the schema number 7 and the step 7 `sql`: an expand-only step after the steps of this binary. The step
/// makes no table, and `min_reader` stays at 6.
fn plan7_with(sql: &str) -> SchemaPlan {
    let mut plan = SchemaPlan::current();
    plan.version = 7;
    plan.min_reader = 6;
    plan.steps.push(SchemaStep { version: 7, sql: sql.to_owned() });
    plan
}

// ---------------------------------------------------------------------------------------------
// The powers of the two roles.
// ---------------------------------------------------------------------------------------------

/// The owner role has an attribute that gives power, or is a member of a role that has one, or of a predefined role:
/// refused, and the message names the role, the key and the attribute.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p1_an_owner_role_with_a_power_is_refused() {
    let mut ctx = Ctx::new("p1o").await;
    let admin = ctx.admin("postgres").await;
    let o = ctx.owner.clone();
    // An attribute of the owner role.
    for attr in ["REPLICATION", "CREATEROLE", "CREATEDB"] {
        admin.client.batch_execute(&format!("ALTER ROLE \"{o}\" {attr}")).await.unwrap();
        expect_refused(
            ctx.prepare(&ctx.db).await,
            KEY_OWNER,
            &[&o, &format!("the owner role has {attr}"), "must not have it"],
        );
        admin.client.batch_execute(&format!("ALTER ROLE \"{o}\" NO{attr}")).await.unwrap();
    }
    // A member of a role that is a superuser, without INHERIT and with SET.
    let su = ctx.role("su", "NOLOGIN SUPERUSER").await;
    grant_without_inherit(&admin, &su, &o).await;
    expect_refused(
        ctx.prepare(&ctx.db).await,
        KEY_OWNER,
        &[&o, &format!("is a member of the role {su}, which has SUPERUSER")],
    );
    admin.client.batch_execute(&format!("REVOKE \"{su}\" FROM \"{o}\"; ALTER ROLE \"{o}\" INHERIT")).await.unwrap();
    // A member of a member of a role that has CREATEDB.
    let (g1, g2) = (ctx.role("g1", "NOLOGIN").await, ctx.role("g2", "NOLOGIN CREATEDB").await);
    admin.client.batch_execute(&format!("GRANT \"{g2}\" TO \"{g1}\"; GRANT \"{g1}\" TO \"{o}\"")).await.unwrap();
    expect_refused(
        ctx.prepare(&ctx.db).await,
        KEY_OWNER,
        &[&format!("is a member of the role {g2}, which has CREATEDB")],
    );
    admin.client.batch_execute(&format!("REVOKE \"{g1}\" FROM \"{o}\"")).await.unwrap();
    // A member of a predefined role.
    for predefined in ["pg_execute_server_program", "pg_write_server_files"] {
        admin.client.batch_execute(&format!("GRANT {predefined} TO \"{o}\"")).await.unwrap();
        expect_refused(
            ctx.prepare(&ctx.db).await,
            KEY_OWNER,
            &[&format!("is a member of the predefined role {predefined}"), "must not be a member of a predefined role"],
        );
        admin.client.batch_execute(&format!("REVOKE {predefined} FROM \"{o}\"")).await.unwrap();
    }
    // Nothing is made while the refusals stand, and the start works without them.
    let made: bool = ctx
        .admin(&ctx.db)
        .await
        .client
        .query_one("SELECT to_regclass('public.hune_schema') IS NOT NULL", &[])
        .await
        .unwrap()
        .get(0);
    assert!(!made);
    ctx.prepare(&ctx.db).await.unwrap();
    ctx.finish().await;
}

/// The application role has an attribute that gives power, or is a member of a predefined role: refused, with the key
/// of the application role.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p1_an_application_role_with_a_power_is_refused() {
    let ctx = Ctx::new("p1a").await;
    let admin = ctx.admin("postgres").await;
    let a = ctx.app.clone();
    for attr in ["CREATEROLE", "CREATEDB", "REPLICATION", "BYPASSRLS"] {
        admin.client.batch_execute(&format!("ALTER ROLE \"{a}\" {attr}")).await.unwrap();
        expect_refused(
            ctx.prepare(&ctx.db).await,
            KEY_APP,
            &[&a, &format!("the application role has {attr}"), "must not have it"],
        );
        admin.client.batch_execute(&format!("ALTER ROLE \"{a}\" NO{attr}")).await.unwrap();
    }
    admin.client.batch_execute(&format!("GRANT pg_write_server_files TO \"{a}\"")).await.unwrap();
    expect_refused(
        ctx.prepare(&ctx.db).await,
        KEY_APP,
        &["is a member of the predefined role pg_write_server_files", "the application role"],
    );
    admin.client.batch_execute(&format!("REVOKE pg_write_server_files FROM \"{a}\"")).await.unwrap();
    ctx.prepare(&ctx.db).await.unwrap();
    ctx.finish().await;
}

/// The check at open (P30) gives the same rules to the application role: the store opens, then each power is refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p1_open_refuses_an_application_role_with_a_power() {
    let mut ctx = Ctx::new("p1open").await;
    ctx.prepare(&ctx.db).await.unwrap();
    PgStore::open(ctx.app_options(&ctx.db)).await.expect("a role without power opens");
    let admin = ctx.admin("postgres").await;
    let a = ctx.app.clone();
    for attr in ["CREATEROLE", "CREATEDB"] {
        admin.client.batch_execute(&format!("ALTER ROLE \"{a}\" {attr}")).await.unwrap();
        let e = PgStore::open(ctx.app_options(&ctx.db)).await.unwrap_err();
        assert_eq!(e.kind, PgOpenErrorKind::RoleRefused, "{e}");
        assert!(e.message.contains(&a) && e.message.contains(&format!("has {attr}")), "{e}");
        admin.client.batch_execute(&format!("ALTER ROLE \"{a}\" NO{attr}")).await.unwrap();
    }
    admin.client.batch_execute(&format!("GRANT pg_write_server_files TO \"{a}\"")).await.unwrap();
    let e = PgStore::open(ctx.app_options(&ctx.db)).await.unwrap_err();
    assert_eq!(e.kind, PgOpenErrorKind::RoleRefused, "{e}");
    assert!(e.message.contains("is a member of the predefined role pg_write_server_files"), "{e}");
    admin.client.batch_execute(&format!("REVOKE pg_write_server_files FROM \"{a}\"")).await.unwrap();
    // A member of a role with an attribute, without INHERIT.
    let group = ctx.role("grp", "NOLOGIN CREATEROLE").await;
    grant_without_inherit(&admin, &group, &a).await;
    let e = PgStore::open(ctx.app_options(&ctx.db)).await.unwrap_err();
    assert_eq!(e.kind, PgOpenErrorKind::RoleRefused, "{e}");
    assert!(e.message.contains(&format!("is a member of the role {group}, which has CREATEROLE")), "{e}");
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The owner of the schema public.
// ---------------------------------------------------------------------------------------------

/// The schema public belongs to a group role that holds both roles: refused. The owner role must be the owner of the
/// schema or the member `pg_database_owner`, and it must hold the ownership by inheritance.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p2_the_schema_public_that_a_group_owns_is_refused() {
    let mut ctx = Ctx::new("p2").await;
    let group = ctx.role("grp", "NOLOGIN").await;
    let admin = ctx.admin(&ctx.db).await;
    let (o, a) = (ctx.owner.clone(), ctx.app.clone());
    admin
        .client
        .batch_execute(&format!(
            "GRANT \"{group}\" TO \"{o}\"; GRANT \"{group}\" TO \"{a}\"; ALTER SCHEMA public OWNER TO \"{group}\""
        ))
        .await
        .unwrap();
    let e = expect_refused(
        ctx.prepare(&ctx.db).await,
        KEY_OWNER,
        &["lacks ownership of the schema public", &group, "must be the owner role or pg_database_owner"],
    );
    assert!(!e.message.contains('\n'));
    // The owner role is a member of the group without INHERIT, with a direct CREATE: refused too.
    let b = ctx.database("noinherit").await;
    let admin = ctx.admin(&b).await;
    let admin_cluster = ctx.admin("postgres").await;
    grant_without_inherit(&admin_cluster, &group, &o).await;
    admin_cluster.client.batch_execute(&format!("REVOKE \"{group}\" FROM \"{a}\"")).await.unwrap();
    admin
        .client
        .batch_execute(&format!(
            "ALTER SCHEMA public OWNER TO \"{group}\"; GRANT CREATE, USAGE ON SCHEMA public TO \"{o}\""
        ))
        .await
        .unwrap();
    expect_refused(ctx.prepare(&b).await, KEY_OWNER, &["lacks ownership of the schema public", &group]);
    // The schema of a new database (owned by pg_database_owner) works when the owner role inherits again.
    admin_cluster
        .client
        .batch_execute(&format!("REVOKE \"{group}\" FROM \"{o}\"; ALTER ROLE \"{o}\" INHERIT"))
        .await
        .unwrap();
    let c = ctx.database("plain").await;
    ctx.prepare(&c).await.unwrap();
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The ACL of the database, and the large objects.
// ---------------------------------------------------------------------------------------------

/// The ACL of the database is the exact list: the application role has CONNECT and nothing else, a foreign role has
/// no right, and PUBLIC has neither TEMPORARY nor CONNECT.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p3_the_acl_of_the_database_is_the_exact_list() {
    let mut ctx = Ctx::new("p3").await;
    let peer = ctx.role("peer", "LOGIN").await;
    let admin = ctx.admin(&ctx.db).await;
    let (a, db) = (ctx.app.clone(), ctx.db.clone());
    admin
        .client
        .batch_execute(&format!(
            "GRANT CREATE, TEMPORARY ON DATABASE \"{db}\" TO \"{a}\" WITH GRANT OPTION; \
             GRANT CREATE ON DATABASE \"{db}\" TO \"{peer}\""
        ))
        .await
        .unwrap();
    let has = |role: String, what: &'static str| {
        let c = &admin;
        let db = db.clone();
        async move {
            c.client
                .query_one("SELECT has_database_privilege($1, $2, $3)", &[&role, &db, &what])
                .await
                .unwrap()
                .get::<_, bool>(0)
        }
    };
    assert!(has(a.clone(), "CREATE").await && has("public".into(), "TEMPORARY").await);
    ctx.prepare(&db).await.unwrap();
    for what in ["CREATE", "TEMPORARY"] {
        assert!(!has(a.clone(), what).await, "the application role has {what}");
        assert!(!has(peer.clone(), what).await, "a foreign role has {what}");
    }
    assert!(has(a.clone(), "CONNECT").await, "the application role needs CONNECT");
    assert!(!has(peer.clone(), "CONNECT").await, "PUBLIC lost CONNECT");
    let grant_option: bool = admin
        .client
        .query_one("SELECT has_database_privilege($1, $2, 'CONNECT WITH GRANT OPTION')", &[&a, &db])
        .await
        .unwrap()
        .get(0);
    assert!(!grant_option);
    // The roles still work: the owner role owns the database.
    ctx.as_owner(&db).await;
    ctx.as_app(&db).await;
    // A second start changes nothing in the ACL of the database.
    let before = datacl(&admin, &db).await;
    ctx.prepare(&db).await.unwrap();
    assert_eq!(before, datacl(&admin, &db).await);
    ctx.finish().await;
}

/// A large object is a user object: it makes a database not empty, and it is foreign beside a Hune schema.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p3_a_large_object_is_a_user_object() {
    let mut ctx = Ctx::new("p3lo").await;
    let admin = ctx.admin(&ctx.db).await;
    let oid: u32 = admin.client.query_one("SELECT lo_create(0)::oid", &[]).await.unwrap().get(0);
    let e = expect_refused(
        ctx.prepare(&ctx.db).await,
        KEY_DB,
        &["no Hune schema and holds other objects", &format!("large object {oid}")],
    );
    assert!(!e.message.contains("created"));
    let made: bool =
        admin.client.query_one("SELECT to_regclass('public.hune_schema') IS NOT NULL", &[]).await.unwrap().get(0);
    assert!(!made, "nothing is made beside the large object");
    // Beside a Hune schema.
    let b = ctx.database("beside").await;
    ctx.prepare(&b).await.unwrap();
    let admin = ctx.admin(&b).await;
    let oid: u32 = admin.client.query_one("SELECT lo_create(0)::oid", &[]).await.unwrap().get(0);
    expect_refused(ctx.prepare(&b).await, KEY_DB, &["schema 6 does not have", &format!("large object {oid}")]);
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The check after the grants, and the keys of the grants.
// ---------------------------------------------------------------------------------------------

/// The owner role is a member of the owner of the schema public without INHERIT, with a direct CREATE on the schema. A
/// revoke by this role has no authority and gives only a warning. The start is refused and nothing is made.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p4_a_revoke_without_authority_does_not_pass() {
    let mut ctx = Ctx::new("p4").await;
    let group = ctx.role("grp", "NOLOGIN").await;
    let cluster = ctx.admin("postgres").await;
    grant_without_inherit(&cluster, &group, &ctx.owner).await;
    let admin = ctx.admin(&ctx.db).await;
    let o = ctx.owner.clone();
    admin
        .client
        .batch_execute(&format!(
            "ALTER SCHEMA public OWNER TO \"{group}\"; GRANT CREATE, USAGE ON SCHEMA public TO \"{o}\"; \
             GRANT USAGE ON SCHEMA public TO PUBLIC"
        ))
        .await
        .unwrap();
    let mut events = Vec::new();
    let r = prepare_schema_with(&ctx.app_options(&ctx.db), &ctx.owner_options(), &SchemaPlan::current(), &mut |e| {
        events.push(e)
    })
    .await;
    let e = r.expect_err("the start must be refused");
    assert_eq!(e.kind, SchemaErrorKind::Refused, "{e}");
    assert!(!kinds(&events).contains(&"created"), "{events:?}");
    let made: bool =
        admin.client.query_one("SELECT to_regclass('public.hune_schema') IS NOT NULL", &[]).await.unwrap().get(0);
    assert!(!made, "nothing is made");
    ctx.finish().await;
}

/// The statement of the grants: the xmin and the ACL of the sixteen tables stay the same at a second start (no
/// revoke, no grant), and the app role keeps exactly its list.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p5_a_second_start_runs_no_grant_on_the_tables() {
    let ctx = Ctx::new("p5").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let admin = ctx.admin(&ctx.db).await;
    let q = "SELECT c.relname::text, c.relacl::text, c.xmin::text FROM pg_class c \
             WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r' ORDER BY 1";
    let state = |rows: Vec<tokio_postgres::Row>| -> Vec<(String, Option<String>, String)> {
        rows.iter().map(|r| (r.get(0), r.get(1), r.get(2))).collect()
    };
    let before = state(admin.client.query(q, &[]).await.unwrap());
    assert_eq!(before.len(), 16, "the sixteen tables of schema 6 (26.3b)");
    let events = ctx.prepare(&ctx.db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "current"]);
    let after = state(admin.client.query(q, &[]).await.unwrap());
    assert_eq!(before, after, "the second start did not touch the ACL of any table");
    ctx.finish().await;
}

/// A peer role with GRANT OPTION gave a right to the application role before the start. After the start the application
/// role has exactly its list, and the owner role gave each right.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p5b_a_right_that_a_peer_gave_is_given_again_by_the_owner() {
    let mut ctx = Ctx::new("p5b").await;
    let db = ctx.legacy("legacy", 2).await;
    let peer = ctx.role("peer", "LOGIN").await;
    let admin = ctx.admin(&db).await;
    let a = ctx.app.clone();
    // The application role has only the rights that the peer gave. The rights that the owner gave are gone.
    admin
        .client
        .batch_execute(&format!(
            "REVOKE ALL ON ALL TABLES IN SCHEMA public FROM \"{a}\"; \
             GRANT SELECT ON public.hune_schema, public.hune_folders TO \"{peer}\" WITH GRANT OPTION; \
             GRANT USAGE ON SCHEMA public TO \"{peer}\""
        ))
        .await
        .unwrap();
    let as_peer = connect(&ctx.cfg, &db, &peer, PW).await;
    as_peer
        .client
        .batch_execute(&format!("GRANT SELECT ON public.hune_schema, public.hune_folders TO \"{a}\""))
        .await
        .unwrap();
    let grantors = |c: Conn| {
        let a = a.clone();
        async move {
            c.client
                .query(
                    "SELECT c.relname::text, x.privilege_type, pg_get_userbyid(x.grantor)::text \
                       FROM pg_class c, LATERAL aclexplode(c.relacl) x \
                      WHERE c.relnamespace = 'public'::regnamespace AND x.grantee = (SELECT oid FROM pg_roles WHERE rolname = $1) \
                      ORDER BY 1, 2, 3",
                    &[&a],
                )
                .await
                .unwrap()
                .iter()
                .map(|r| (r.get::<_, String>(0), r.get::<_, String>(1), r.get::<_, String>(2)))
                .collect::<Vec<_>>()
        }
    };
    let before = grantors(ctx.admin(&db).await).await;
    assert!(before.iter().all(|g| g.2 == peer), "{before:?}");
    ctx.prepare(&db).await.unwrap();
    let after = grantors(ctx.admin(&db).await).await;
    // The list of 5.25 step 5 and of 26.7: the plan of the binary holds it (a unit test compares the plan with 26.7).
    let mut want: Vec<(String, String, String)> = Vec::new();
    let plan = SchemaPlan::current();
    for t in plan.tables_at(plan.version) {
        for p in &t.app_privileges {
            want.push((t.name.clone(), p.clone(), ctx.owner.clone()));
        }
    }
    want.sort();
    assert_eq!(after, want, "the application role has its list, given by the owner role");
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The object checks.
// ---------------------------------------------------------------------------------------------

/// Objects that make a database not empty and that a schema must not hold beside the Hune tables. Each item is
/// the SQL and the text that the message must hold.
const FOREIGN: &[(&str, &str)] = &[
    ("CREATE DOMAIN public.dom_arr AS integer[]", "type public.dom_arr"),
    (
        "CREATE OPERATOR public.=== (LEFTARG = integer, RIGHTARG = integer, FUNCTION = pg_catalog.int4eq)",
        "operator public.\"===\"",
    ),
    (
        "CREATE TEXT SEARCH CONFIGURATION public.tsc_x (COPY = pg_catalog.english)",
        "text search configuration public.tsc_x",
    ),
    (
        "CREATE TEXT SEARCH DICTIONARY public.tsd_x (TEMPLATE = pg_catalog.simple)",
        "text search dictionary public.tsd_x",
    ),
    ("CREATE COLLATION public.coll_x (provider = libc, locale = 'C')", "collation public.coll_x"),
    ("CREATE PUBLICATION pub_x", "publication pub_x"),
    ("CREATE FOREIGN DATA WRAPPER fdw_x", "foreign data wrapper fdw_x"),
    (
        "CREATE CONVERSION public.conv_x FOR 'UTF8' TO 'LATIN1' FROM pg_catalog.utf8_to_iso8859_1",
        "conversion public.conv_x",
    ),
    ("CREATE CAST (money AS timestamp) WITH INOUT", "cast \"money as timestamp without time zone\""),
];

/// Each foreign object makes an empty database not empty, and is refused beside a Hune schema. The message names it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p6_each_kind_of_foreign_object_is_refused_and_named() {
    let mut ctx = Ctx::new("p6f").await;
    for (i, (sql, name)) in FOREIGN.iter().enumerate() {
        // In an empty database.
        let db = ctx.database(&format!("e{i}")).await;
        ctx.admin(&db).await.client.batch_execute(sql).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
        expect_refused(ctx.prepare(&db).await, KEY_DB, &["no Hune schema and holds other objects", name]);
        // Beside a Hune schema.
        let db = ctx.database(&format!("b{i}")).await;
        ctx.prepare(&db).await.unwrap();
        ctx.admin(&db).await.client.batch_execute(sql).await.unwrap();
        expect_refused(ctx.prepare(&db).await, KEY_DB, &["schema 6 does not have", name]);
    }
    ctx.finish().await;
}

/// A trigger, a rule, a policy, a flag of row security, an extra column and a changed default on a Hune table: each is
/// refused, and the message names it. A trigger of a foreign role would run as the owner role at a later step.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p6_a_hune_table_that_has_been_changed_is_refused() {
    let mut ctx = Ctx::new("p6t").await;
    let cases: &[(&str, &[&str])] = &[
        (
            "CREATE FUNCTION public.hune_trg() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NEW; END'; \
             CREATE TRIGGER trg_x BEFORE UPDATE ON public.hune_schema FOR EACH ROW EXECUTE FUNCTION public.hune_trg()",
            &["trigger trg_x on public.hune_schema", "function public.hune_trg"],
        ),
        (
            "CREATE RULE rule_x AS ON UPDATE TO public.hune_folders DO ALSO NOTHING",
            &["rule rule_x on public.hune_folders"],
        ),
        ("ALTER TABLE public.hune_folders ENABLE ROW LEVEL SECURITY", &["row security of public.hune_folders"]),
        (
            "ALTER TABLE public.hune_folders ENABLE ROW LEVEL SECURITY; \
             CREATE POLICY pol_x ON public.hune_folders USING (true)",
            &["policy pol_x on public.hune_folders"],
        ),
        (
            "ALTER TABLE public.hune_folders ADD COLUMN extra integer",
            &["public.hune_folders does not match schema 6", "not in schema 6", "column extra integer"],
        ),
        (
            "ALTER TABLE public.hune_folders ALTER COLUMN title SET DEFAULT 'x'",
            &["public.hune_folders does not match schema 6", "column title text notnull=true default=", "'x'"],
        ),
        (
            "ALTER TABLE public.hune_folders DROP CONSTRAINT hune_folders_title_check",
            &["public.hune_folders does not match schema 6", "missing: constraint hune_folders_title_check"],
        ),
        ("CREATE INDEX extra_idx ON public.hune_folders (title)", &["not in schema 6", "index extra_idx"]),
    ];
    for (i, (sql, needles)) in cases.iter().enumerate() {
        let db = ctx.database(&format!("c{i}")).await;
        ctx.prepare(&db).await.unwrap();
        ctx.admin(&db).await.client.batch_execute(sql).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
        expect_refused(ctx.prepare(&db).await, KEY_DB, needles);
    }
    ctx.finish().await;
}

/// An older store (schema 2) with a trigger on a table is refused too, with the fingerprint of schema 2.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p6_an_older_store_that_has_been_changed_is_refused() {
    let mut ctx = Ctx::new("p6old").await;
    let db = ctx.legacy("legacy", 2).await;
    ctx.admin(&db)
        .await
        .client
        .batch_execute("ALTER TABLE public.hune_versions ALTER COLUMN folder_id SET NOT NULL")
        .await
        .unwrap();
    expect_refused(
        ctx.prepare(&db).await,
        KEY_DB,
        &["public.hune_versions does not match schema 2", "folder_id text notnull=false"],
    );
    ctx.finish().await;
}

/// An old binary inside the window (schema 7 in the database, schema 6 in the binary, K of 6) allows the objects of the
/// newer schema, and still refuses a trigger, a rule and a policy on a Hune table. A binary of schema 3 to 5 is outside
/// the window of schema 6, because K is 6 (26.17 rule 13).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p6_an_old_binary_inside_the_window_refuses_a_trigger_and_allows_a_newer_column() {
    let ctx = Ctx::new("p6win").await;
    ctx.prepare(&ctx.db).await.unwrap();
    // A binary of schema 3, 4 or 5 on schema 6 is outside the window.
    for plan in [pg_support::plan3(), pg_support::plan4(), pg_support::plan5()] {
        let n = plan.version;
        let e = ctx.prepare_with(&ctx.db, &plan).await.unwrap_err();
        assert_eq!(e.kind, SchemaErrorKind::Refused, "schema {n}: {e}");
        assert!(e.message.contains("outside the window"), "schema {n}: {e}");
    }
    let mut plan =
        plan7_with("CREATE TABLE public.hune_sp (id integer); ALTER TABLE public.hune_folders ADD COLUMN note text");
    plan.tables.push(SchemaTable {
        since: 7,
        until: None,
        name: "hune_sp".to_owned(),
        app_privileges: vec!["SELECT".to_owned()],
    });
    ctx.prepare_with(&ctx.db, &plan).await.unwrap();
    let events = ctx.prepare(&ctx.db).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "current"], "{events:?}");
    let admin = ctx.admin(&ctx.db).await;
    admin.client.batch_execute("CREATE RULE rule_y AS ON UPDATE TO public.hune_schema DO ALSO NOTHING").await.unwrap();
    expect_refused(ctx.prepare(&ctx.db).await, KEY_DB, &["rule rule_y on public.hune_schema"]);
    admin.client.batch_execute("DROP RULE rule_y ON public.hune_schema").await.unwrap();
    admin.client.batch_execute("ALTER TABLE public.hune_folders ENABLE ROW LEVEL SECURITY").await.unwrap();
    expect_refused(ctx.prepare(&ctx.db).await, KEY_DB, &["row security of public.hune_folders"]);
    ctx.finish().await;
}

/// A role that is neither a superuser nor the owner role makes an extension and puts its own objects into it. Its
/// objects and the extension are foreign: the extension that a superuser made is the only one that does not count.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p6_an_extension_of_an_untrusted_role_makes_its_objects_foreign() {
    let mut ctx = Ctx::new("p6ext").await;
    let x = ctx.role("x", "LOGIN").await;
    let admin = ctx.admin(&ctx.db).await;
    let db = ctx.db.clone();
    admin
        .client
        .batch_execute(&format!(
            "GRANT CREATE ON DATABASE \"{db}\" TO \"{x}\"; GRANT CREATE ON SCHEMA public TO \"{x}\""
        ))
        .await
        .unwrap();
    let as_x = connect(&ctx.cfg, &db, &x, PW).await;
    as_x.client.batch_execute("CREATE EXTENSION citext; CREATE EXTENSION hstore").await.unwrap();
    // The role hides its own function in an extension.
    as_x.client
        .batch_execute(
            "CREATE FUNCTION public.hidden() RETURNS integer LANGUAGE sql AS 'SELECT 1'; \
             ALTER EXTENSION citext ADD FUNCTION public.hidden()",
        )
        .await
        .unwrap();
    expect_refused(ctx.prepare(&db).await, KEY_DB, &["no Hune schema and holds other objects", "extension citext"]);
    // An extension that a superuser made does not count, in a second database.
    let ok = ctx.database("super").await;
    ctx.admin(&ok).await.client.batch_execute("CREATE EXTENSION citext").await.unwrap();
    ctx.prepare(&ok).await.unwrap();
    ctx.finish().await;
}

/// A foreign role has TRIGGER on `hune_schema`, as the grants of an older store leave it. It makes a trigger while the owner role
/// runs a slow step. The owner role holds the table until the commit, so the trigger waits and cannot run in
/// the version write of the upgrade.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p6_a_foreign_trigger_cannot_join_the_version_table_during_the_run() {
    let mut ctx = Ctx::new("p6race").await;
    let db = ctx.legacy("legacy", 1).await;
    let peer = ctx.role("peer", "LOGIN").await;
    let admin = ctx.admin(&db).await;
    admin
        .client
        .batch_execute(&format!(
            "GRANT TRIGGER ON public.hune_schema TO \"{peer}\"; GRANT CREATE, USAGE ON SCHEMA public TO \"{peer}\""
        ))
        .await
        .unwrap();
    // A plan whose step 2 waits before it changes the schema: the attack comes in this time.
    let mut plan = SchemaPlan::current();
    plan.steps[0] = SchemaStep { version: 2, sql: format!("SELECT pg_catalog.pg_sleep(3); {}", plan.steps[0].sql) };
    let (app, owner) = (ctx.app_options(&db), ctx.owner_options());
    let run = tokio::spawn(async move { prepare_schema_with(&app, &owner, &plan, &mut |_| {}).await });
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let as_peer = connect(&ctx.cfg, &db, &peer, PW).await;
    as_peer.client.batch_execute("SET lock_timeout = '20s'").await.unwrap();
    let attack = as_peer.client.batch_execute(
        "CREATE FUNCTION public.hune_attack() RETURNS trigger LANGUAGE plpgsql AS \
         $$BEGIN RAISE EXCEPTION 'the trigger ran as %', current_user; END$$; \
         CREATE TRIGGER hune_attack BEFORE UPDATE ON public.hune_schema FOR EACH ROW EXECUTE FUNCTION public.hune_attack()",
    );
    let attack = tokio::time::timeout(Duration::from_secs(30), attack).await.expect("the attack ends");
    let result = run.await.unwrap();
    result.expect("the run does not run the trigger of a foreign role");
    // The run took the rights of the peer at its end: the trigger cannot be made after the commit.
    let e = attack.expect_err("the grants of the run took the rights of the peer");
    assert_eq!(e.code().map(|c| c.code()), Some("42501"), "{e}");
    let version: i32 = admin.client.query_one("SELECT version FROM public.hune_schema", &[]).await.unwrap().get(0);
    assert_eq!(version, 6);
    let n: i64 = admin
        .client
        .query_one("SELECT count(*) FROM pg_trigger WHERE tgname = 'hune_attack'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(n, 0, "no trigger of the peer");
    ctx.finish().await;
}

/// The constants of the fingerprints are the fingerprints of real databases: the schemas that the released SQL made
/// (1 and 2), the schema that the base of a binary of schema 3 makes (3), the schema that the base of a binary of
/// schema 4 makes (4), and the schema that the base of a binary of schema 5 makes (5), and the schema that `base.sql` makes (6, SP-74 and AL-T02).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn the_fingerprint_constants_match_real_databases() {
    let mut ctx = Ctx::new("fp").await;
    let plan = SchemaPlan::current();
    let one = ctx.legacy("v1", 1).await;
    let two = ctx.legacy("v2", 2).await;
    let three = ctx.database("v3").await;
    ctx.prepare_with(&three, &pg_support::plan3()).await.unwrap();
    let four = ctx.database("v4").await;
    ctx.prepare_with(&four, &pg_support::plan4()).await.unwrap();
    let five = ctx.database("v5").await;
    ctx.prepare_with(&five, &pg_support::plan5()).await.unwrap();
    let six = ctx.database("v6").await;
    ctx.prepare(&six).await.unwrap();
    for (db, version) in [(&one, 1), (&two, 2), (&three, 3), (&four, 4), (&five, 5), (&six, 6)] {
        let c = ctx.as_owner(db).await;
        c.client.batch_execute("SET search_path = pg_catalog, pg_temp").await.unwrap();
        for table in plan.tables_at(version) {
            let fp = plan
                .fingerprints
                .iter()
                .filter(|f| f.table == table.name && f.since <= version)
                .max_by_key(|f| f.since);
            let want: BTreeSet<String> = fp
                .unwrap_or_else(|| panic!("{} at {version}", table.name))
                .lines
                .lines()
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect();
            let have = read_fingerprint(&c.client, &table.name).await.unwrap();
            assert_eq!(have, want, "the table {} at schema {version}", table.name);
        }
    }
    // The upgrade from 1, 2, 3, 4 and 5 leads to the same fingerprints as the new schema.
    ctx.prepare(&one).await.unwrap();
    ctx.prepare(&two).await.unwrap();
    ctx.prepare(&three).await.unwrap();
    ctx.prepare(&four).await.unwrap();
    ctx.prepare(&five).await.unwrap();
    for db in [&one, &two, &three, &four, &five] {
        let c = ctx.as_owner(db).await;
        c.client.batch_execute("SET search_path = pg_catalog, pg_temp").await.unwrap();
        for table in plan.tables_at(plan.version) {
            let fp = plan
                .fingerprints
                .iter()
                .filter(|f| f.table == table.name && f.since <= plan.version)
                .max_by_key(|f| f.since)
                .unwrap();
            let want: BTreeSet<String> = fp.lines.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect();
            assert_eq!(read_fingerprint(&c.client, &table.name).await.unwrap(), want, "{db} {}", table.name);
        }
    }
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The names in the messages.
// ---------------------------------------------------------------------------------------------

/// A table with a line end and an escape sequence in its name does not put them into the message.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p7_a_name_with_control_characters_is_escaped_in_the_message() {
    let mut ctx = Ctx::new("p7").await;
    let db = ctx.database("evil").await;
    ctx.admin(&db)
        .await
        .client
        .batch_execute("CREATE TABLE public.\"evil\nname\u{1b}[31m\" (id int); CREATE SCHEMA \"s\r\u{202e}x\"")
        .await
        .unwrap();
    let e = expect_refused(ctx.prepare(&db).await, KEY_DB, &["no Hune schema and holds other objects"]);
    assert!(!e.message.chars().any(|c| c.is_control() || c == '\u{202e}'), "{:?}", e.message);
    assert!(e.message.contains("evil\\u{a}name\\u{1b}[31m"), "{e}");
    // Beside a Hune schema.
    let db = ctx.database("evil2").await;
    ctx.prepare(&db).await.unwrap();
    ctx.admin(&db).await.client.batch_execute("CREATE TABLE public.\"x\ny\" (id int)").await.unwrap();
    let e = expect_refused(ctx.prepare(&db).await, KEY_DB, &["schema 6 does not have"]);
    assert!(!e.message.chars().any(char::is_control), "{:?}", e.message);
    // A role that owns a Hune table with a bad name.
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The channel binding.
// ---------------------------------------------------------------------------------------------

/// The pool and the owner session use TLS with the rustls connector and channel binding `require`: the start works
/// with the right CA, and the sessions show TLS.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p8_the_owner_session_and_the_pool_work_with_tls_and_channel_binding() {
    let ctx = Ctx::new("p8").await;
    let mut app = ctx.app_options(&ctx.db);
    app.sslmode = PgSslMode::VerifyFull { ca_pem: ca_pem(), server_name: server_name() };
    let mut events = Vec::new();
    prepare_schema_with(&app, &ctx.owner_options(), &SchemaPlan::current(), &mut |e| events.push(e))
        .await
        .expect("the owner session with TLS and channel binding");
    assert_eq!(kinds(&events), ["plan", "created"]);
    let store = PgStore::open(app.clone()).await.expect("the pool with TLS and channel binding");
    store.check_schema().await.unwrap();
    let admin = ctx.admin(&ctx.db).await;
    let rows = admin
        .client
        .query(
            "SELECT s.ssl FROM pg_stat_ssl s JOIN pg_stat_activity a USING (pid) \
             WHERE a.application_name = 'hune' AND a.datname = $1 AND a.usename = $2",
            &[&ctx.db, &ctx.app],
        )
        .await
        .unwrap();
    assert!(!rows.is_empty() && rows.iter().all(|r| r.get::<_, bool>(0)), "the sessions of the pool use TLS");
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The holder of the schema lock.
// ---------------------------------------------------------------------------------------------

/// A foreign session holds the advisory lock of the schema: the temporary error names its pid and its role.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p9_the_lock_wait_names_the_holder() {
    let ctx = Ctx::new("p9").await;
    let admin = ctx.admin(&ctx.db).await;
    let pid: i32 = admin.client.query_one("SELECT pg_backend_pid()", &[]).await.unwrap().get(0);
    admin.client.query_one("SELECT pg_advisory_lock($1)", &[&LOCK_KEY]).await.unwrap();
    let mut owner = ctx.owner_options();
    owner.lock_timeout = Duration::from_secs(1);
    let e =
        prepare_schema_with(&ctx.app_options(&ctx.db), &owner, &SchemaPlan::current(), &mut |_| {}).await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Temporary, "{e}");
    assert_eq!(e.sqlstate.as_deref(), Some("55P03"));
    assert!(
        e.message
            .contains(&format!("the session with pid {pid} of the role {} holds the schema lock", ctx.cfg.admin_user)),
        "{e}"
    );
    assert!(e.message.contains("storage.postgres.schema_lock_timeout") && e.message.contains("1 s"), "{e}");
    admin.client.query_one("SELECT pg_advisory_unlock($1)", &[&LOCK_KEY]).await.unwrap();
    ctx.prepare(&ctx.db).await.unwrap();
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The functions of a step.
// ---------------------------------------------------------------------------------------------

/// A step makes a function. The first start migrates, the second finds the schema current. The application role calls
/// the function when the plan says so, and has no right on it otherwise.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p10_a_function_of_a_step_is_part_of_the_schema() {
    let mut ctx = Ctx::new("p10").await;
    let step = "CREATE FUNCTION public.hune_f() RETURNS integer LANGUAGE sql AS 'SELECT 42'; \
                CREATE FUNCTION public.hune_g(integer) RETURNS integer LANGUAGE sql AS 'SELECT $1'";
    let plan = {
        let mut p = plan7_with(step);
        p.functions.push(SchemaFunction { since: 7, signature: "public.hune_f()".into(), app_execute: true });
        p.functions.push(SchemaFunction { since: 7, signature: "public.hune_g(integer)".into(), app_execute: false });
        p
    };
    let db = ctx.database("fn").await;
    ctx.prepare(&db).await.unwrap();
    let events = ctx.prepare_with(&db, &plan).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "migrated"], "{events:?}");
    let events = ctx.prepare_with(&db, &plan).await.unwrap();
    assert_eq!(kinds(&events), ["plan", "current"], "{events:?}");
    let app = ctx.as_app(&db).await;
    let n: i32 = app.client.query_one("SELECT public.hune_f()", &[]).await.unwrap().get(0);
    assert_eq!(n, 42, "the application role calls the function that the plan lists");
    let e = app.client.query_one("SELECT public.hune_g(1)", &[]).await.unwrap_err();
    assert_eq!(e.code().map(|c| c.code()), Some("42501"), "no right on the function that the plan does not list: {e}");
    let admin = ctx.admin(&db).await;
    let public: bool = admin
        .client
        .query_one("SELECT has_function_privilege('public', 'public.hune_f()', 'EXECUTE')", &[])
        .await
        .unwrap()
        .get(0);
    assert!(!public, "PUBLIC has no EXECUTE");
    // A function that the plan does not know is foreign; a function that is missing is a partial schema.
    admin
        .client
        .batch_execute("CREATE FUNCTION public.hune_h() RETURNS integer LANGUAGE sql AS 'SELECT 1'")
        .await
        .unwrap();
    expect_refused(ctx.prepare_with(&db, &plan).await, KEY_DB, &["function public.hune_h"]);
    admin.client.batch_execute("DROP FUNCTION public.hune_h(); DROP FUNCTION public.hune_g(integer)").await.unwrap();
    expect_refused(
        ctx.prepare_with(&db, &plan).await,
        KEY_DB,
        &["the function public.hune_g(integer) of schema 7 is missing"],
    );
    ctx.finish().await;
}

// ---------------------------------------------------------------------------------------------
// The fixes after the review: the order of the checks, the lock of the tables, the rights outside the attributes,
// the members of the application role and the large objects.
// ---------------------------------------------------------------------------------------------

/// A foreign role makes `public.hune_schema` with a policy whose function raises an error that names the role that
/// runs it. The owner session never reads the row of that table: the run is refused because the owner role does not own
/// the table, and the function never runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p11_a_hune_schema_of_another_role_is_refused_before_it_is_read() {
    let mut ctx = Ctx::new("p11").await;
    let peer = ctx.role("peer", "LOGIN").await;
    let db = ctx.db.clone();
    let admin = ctx.admin(&db).await;
    admin.client.batch_execute(&format!("GRANT CREATE ON SCHEMA public TO \"{peer}\"")).await.unwrap();
    let as_peer = connect(&ctx.cfg, &db, &peer, PW).await;
    as_peer
        .client
        .batch_execute(&format!(
            "CREATE FUNCTION public.hune_pwn() RETURNS boolean LANGUAGE plpgsql AS \
             $$BEGIN RAISE EXCEPTION 'the policy of the peer ran as %', current_user; END$$; \
             CREATE TABLE public.hune_schema (id boolean PRIMARY KEY, version integer, updated_at timestamptz, min_reader integer); \
             INSERT INTO public.hune_schema VALUES (true, 3, now(), 3); \
             ALTER TABLE public.hune_schema ENABLE ROW LEVEL SECURITY; \
             CREATE POLICY p ON public.hune_schema USING (public.hune_pwn()); \
             GRANT SELECT ON public.hune_schema TO \"{}\"",
            ctx.owner
        ))
        .await
        .unwrap();
    let e = expect_refused(
        ctx.prepare(&db).await,
        KEY_OWNER,
        &[&ctx.owner, "does not own public.hune_schema", &format!("owner {peer}")],
    );
    assert!(!e.message.contains("ran as"), "the policy of the peer ran: {e}");
    drop(as_peer);
    ctx.finish().await;
}

/// The owner session sets `row_security = off`: a policy on a Hune table that the owner role owns makes the read fail
/// instead of a quiet filter. The check of the objects refuses the policy first, so the run is refused and names it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p11b_the_owner_session_has_row_security_off() {
    let ctx = Ctx::new("p11b").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let admin = ctx.admin(&ctx.db).await;
    admin
        .client
        .batch_execute("ALTER TABLE public.hune_schema ENABLE ROW LEVEL SECURITY; ALTER TABLE public.hune_schema FORCE ROW LEVEL SECURITY; CREATE POLICY p ON public.hune_schema USING (false)")
        .await
        .unwrap();
    let e = expect_refused(ctx.prepare(&ctx.db).await, KEY_OWNER, &[]);
    assert_eq!(e.sqlstate.as_deref(), Some("42501"), "the read fails with row_security off: {e}");
    ctx.finish().await;
}

/// A foreign role has TRIGGER on `hune_dashboards`. It makes a trigger while the owner role runs a slow step. The run
/// holds each Hune table until the commit, so the trigger waits, and the grants of the run take the right of the peer
/// before the trigger exists. No trigger of the peer stays, and the application role writes without it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p12_a_foreign_trigger_cannot_join_another_hune_table_during_the_run() {
    let mut ctx = Ctx::new("p12").await;
    let db = ctx.legacy("legacy", 2).await;
    let peer = ctx.role("peer", "LOGIN").await;
    let admin = ctx.admin(&db).await;
    admin
        .client
        .batch_execute(&format!(
            "GRANT TRIGGER ON public.hune_dashboards TO \"{peer}\"; GRANT CREATE, USAGE ON SCHEMA public TO \"{peer}\""
        ))
        .await
        .unwrap();
    let mut plan = SchemaPlan::current();
    let at = plan.steps.iter().position(|s| s.version == 3).unwrap();
    plan.steps[at] = SchemaStep { version: 3, sql: format!("SELECT pg_catalog.pg_sleep(3); {}", plan.steps[at].sql) };
    let (app, owner) = (ctx.app_options(&db), ctx.owner_options());
    let run = tokio::spawn(async move { prepare_schema_with(&app, &owner, &plan, &mut |_| {}).await });
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let as_peer = connect(&ctx.cfg, &db, &peer, PW).await;
    as_peer.client.batch_execute("SET lock_timeout = '20s'").await.unwrap();
    let attack = as_peer.client.batch_execute(
        "CREATE FUNCTION public.hune_spy() RETURNS trigger LANGUAGE plpgsql AS \
         $$BEGIN RAISE EXCEPTION 'the trigger of the peer ran as %', current_user; END$$; \
         CREATE TRIGGER hune_spy BEFORE INSERT ON public.hune_dashboards FOR EACH ROW EXECUTE FUNCTION public.hune_spy()",
    );
    let attack = tokio::time::timeout(Duration::from_secs(30), attack).await.expect("the attack ends");
    run.await.unwrap().expect("the run ends");
    let e = attack.expect_err("the grants of the run took the TRIGGER right of the peer");
    assert_eq!(e.code().map(|c| c.code()), Some("42501"), "{e}");
    let n: i64 = admin
        .client
        .query_one(
            "SELECT count(*) FROM pg_trigger WHERE tgrelid = 'public.hune_dashboards'::regclass AND NOT tgisinternal",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(n, 0, "no trigger of the peer on hune_dashboards");
    let app = ctx.as_app(&db).await;
    app.client
        .batch_execute(&format!(
            "INSERT INTO public.hune_dashboards (uid, folder_id, version, etag, format_version, title, document, updated_at, updated_by) \
             VALUES ('x1', NULL, 1, '{}', 3, 't', '{{}}', now(), 'u')",
            "a".repeat(64)
        ))
        .await
        .expect("the application role writes");
    ctx.prepare(&db).await.unwrap();
    ctx.finish().await;
}

/// One right outside the role attributes, for the owner role and for the application role: directly or through a group.
/// The kinds are an entry of `pg_parameter_acl` and an explicit EXECUTE on a function of `pg_catalog`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p13_a_parameter_right_or_a_catalog_function_right_is_refused() {
    let mut ctx = Ctx::new("p13").await;
    let db = ctx.db.clone();
    ctx.prepare(&db).await.unwrap();
    let cluster = ctx.admin("postgres").await;
    let local = ctx.admin(&db).await;
    let group = ctx.role("grp", "NOLOGIN").await;
    let function = "pg_catalog.pg_read_binary_file(text)";
    // (grant, revoke, text of the right in the message, on the cluster)
    let rights: [(String, String, &str, bool); 3] = [
        (
            "GRANT ALTER SYSTEM ON PARAMETER archive_command TO ".to_owned(),
            "REVOKE ALTER SYSTEM ON PARAMETER archive_command FROM ".to_owned(),
            "has ALTER SYSTEM on the parameter archive_command",
            true,
        ),
        (
            "GRANT SET ON PARAMETER session_replication_role TO ".to_owned(),
            "REVOKE SET ON PARAMETER session_replication_role FROM ".to_owned(),
            "has SET on the parameter session_replication_role",
            true,
        ),
        (
            format!("GRANT EXECUTE ON FUNCTION {function} TO "),
            format!("REVOKE EXECUTE ON FUNCTION {function} FROM "),
            "has EXECUTE on the function pg_catalog.pg_read_binary_file(text)",
            false,
        ),
    ];
    for (who, key, user) in [("owner", KEY_OWNER, ctx.owner.clone()), ("application", KEY_APP, ctx.app.clone())] {
        for (grant, revoke, text, on_cluster) in &rights {
            let admin = if *on_cluster { &cluster } else { &local };
            // Directly.
            admin.client.batch_execute(&format!("{grant}\"{user}\"")).await.unwrap();
            let e = expect_refused(
                ctx.prepare(&db).await,
                key,
                &[&user, &format!("the {who} role {text}"), "must not have it"],
            );
            assert!(!e.message.contains("through"), "{e}");
            if who == "application" {
                let o = PgStore::open(ctx.app_options(&db)).await.unwrap_err();
                assert_eq!(o.kind, PgOpenErrorKind::RoleRefused, "{o}");
                assert!(o.message.contains(text), "{o}");
            }
            admin.client.batch_execute(&format!("{revoke}\"{user}\"")).await.unwrap();
            // Through a group.
            admin.client.batch_execute(&format!("{grant}\"{group}\"; GRANT \"{group}\" TO \"{user}\"")).await.unwrap();
            expect_refused(
                ctx.prepare(&db).await,
                key,
                &[&user, &format!("the {who} role {text}, through the role {group}")],
            );
            admin
                .client
                .batch_execute(&format!("REVOKE \"{group}\" FROM \"{user}\"; {revoke}\"{group}\""))
                .await
                .unwrap();
            ctx.prepare(&db).await.expect("the start works without the right");
        }
    }
    PgStore::open(ctx.app_options(&db)).await.expect("the store opens without the rights");
    ctx.finish().await;
}

/// A role that is a member of the application role gets the rights of that role: refused, and the message names it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p14_a_member_of_the_application_role_is_refused() {
    let mut ctx = Ctx::new("p14").await;
    let watcher = ctx.role("watcher", "LOGIN").await;
    let admin = ctx.admin("postgres").await;
    admin.client.batch_execute(&format!("GRANT \"{}\" TO \"{watcher}\"", ctx.app)).await.unwrap();
    let db = ctx.db.clone();
    expect_refused(
        ctx.prepare(&db).await,
        KEY_APP,
        &[
            &ctx.app,
            &format!("the role {watcher} is a member of the application role"),
            "no role may be a member of it",
        ],
    );
    admin.client.batch_execute(&format!("REVOKE \"{}\" FROM \"{watcher}\"", ctx.app)).await.unwrap();
    ctx.prepare(&db).await.unwrap();
    ctx.finish().await;
}

/// The refusal for a large object names the owner of the object, so that an operator sees when the application role
/// made it. The refusal stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p15_a_large_object_names_its_owner() {
    let ctx = Ctx::new("p15").await;
    ctx.prepare(&ctx.db).await.unwrap();
    let app = ctx.as_app(&ctx.db).await;
    let oid: u32 = app.client.query_one("SELECT lo_from_bytea(0, 'x'::bytea)::oid", &[]).await.unwrap().get(0);
    expect_refused(
        ctx.prepare(&ctx.db).await,
        KEY_DB,
        &["schema 6 does not have", &format!("large object {oid} (owner {})", ctx.app)],
    );
    drop(app);
    ctx.finish().await;
}

/// A change that only the owner or a superuser can make, and that no constraint or index shows: the table is
/// unlogged, a column has another collation, a table has a storage option, a table has another replica identity, a
/// column has another storage, and (PostgreSQL 18) a not-null constraint is not validated. Each is refused and named.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p16_the_fingerprint_sees_persistence_collation_options_identity_and_storage() {
    let mut ctx = Ctx::new("p16").await;
    let mut cases: Vec<(&str, &str)> = vec![
        ("ALTER TABLE public.hune_versions SET UNLOGGED", "table persistence=u"),
        ("ALTER TABLE public.hune_dashboards ALTER COLUMN title TYPE text COLLATE \"C\"", "collation=pg_catalog.C"),
        (
            "ALTER TABLE public.hune_folders SET (autovacuum_enabled = false, fillfactor = 10)",
            "reloptions=autovacuum_enabled=false,fillfactor=10",
        ),
        ("ALTER TABLE public.hune_dashboards REPLICA IDENTITY NOTHING", "replident=n"),
        ("ALTER TABLE public.hune_versions ALTER COLUMN document SET STORAGE EXTERNAL", "storage=e"),
    ];
    let version: String =
        ctx.admin("postgres").await.client.query_one("SHOW server_version_num", &[]).await.unwrap().get(0);
    if version.parse::<i32>().unwrap() >= 180_000 {
        cases.push((
            "ALTER TABLE public.hune_folders ALTER COLUMN title DROP NOT NULL; \
             ALTER TABLE public.hune_folders ADD CONSTRAINT hune_title_nn NOT NULL title NOT VALID",
            "notnull=unvalidated",
        ));
    }
    for (i, (sql, needle)) in cases.iter().enumerate() {
        let db = ctx.database(&format!("f{i}")).await;
        ctx.prepare(&db).await.unwrap();
        ctx.admin(&db).await.client.batch_execute(sql).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
        expect_refused(ctx.prepare(&db).await, KEY_DB, &["does not match schema 6", "not in schema 6", needle]);
    }
    ctx.finish().await;
}

/// A server that does not use channel binding over TLS (the method `password` or `trust` of `pg_hba.conf`): the owner
/// session is refused with the key of the owner host, and the message says what the server must offer. The pool prefers
/// channel binding, so the store opens on the same server.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn p17_a_server_without_channel_binding_refuses_the_owner_session_and_lets_the_pool_open() {
    for (group, tag) in [("hune_cb_pw", "p17pw"), ("hune_cb_trust", "p17tr")] {
        let ctx = Ctx::new(tag).await;
        let admin = ctx.admin("postgres").await;
        admin
            .client
            .batch_execute(&format!("GRANT {group} TO \"{}\", \"{}\"", ctx.owner, ctx.app))
            .await
            .expect("the group of the hba line: run tests/ci/store-pg.sh");
        // Without TLS the default method applies: the schema is made.
        ctx.prepare(&ctx.db).await.unwrap();
        let mut app = ctx.app_options(&ctx.db);
        app.sslmode = PgSslMode::VerifyFull { ca_pem: ca_pem(), server_name: server_name() };
        let e = prepare_schema_with(&app, &ctx.owner_options(), &SchemaPlan::current(), &mut |_| {}).await.unwrap_err();
        assert_eq!(e.kind, SchemaErrorKind::Refused, "{group}: {e}");
        assert_eq!(e.key, "storage.postgres.owner.host", "{group}: {e}");
        assert!(e.sqlstate.is_none(), "{e}");
        for needle in [
            "storage.postgres.owner.host = 127.0.0.1",
            "did not use channel binding",
            &ctx.owner,
            "SCRAM-SHA-256-PLUS",
            "scram-sha-256",
            "not a pooler",
            "storage.postgres.ca_file",
            "Ed25519",
        ] {
            assert!(e.message.contains(needle), "{group}: the message must hold {needle:?}: {e}");
        }
        assert!(!e.message.contains(PW), "no secret in the message");
        // The pool prefers channel binding: it opens and reads the schema on the same server.
        let store = PgStore::open(app.clone()).await.expect("the pool opens without channel binding");
        store.check_schema().await.unwrap();
        ctx.finish().await;
    }
}
