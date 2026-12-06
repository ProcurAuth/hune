// SPDX-License-Identifier: MIT OR Apache-2.0
//! Helpers of the PostgreSQL tests: the connection data from the environment,
//! the databases that the owner role owns, and the configuration files for the binary.
//! A database is empty and has no grant. The start of `serve`, `import` or `copy-store` makes the schema.
//!
//! The file uses the standard library and `hune_store::Etag`. The integration test `tests/pg_cli.rs` includes it
//! with `#[path]`. The tests that use a server are ignored: `tests/ci/pgwire.sh` starts
//! PostgreSQL 15 and 18 in containers, sets the variables below and runs the ignored tests.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// The released SQL of the steps 1 and 2 of the schema, as 0.3.x made them.
const RELEASED_1: &str = include_str!("../../../../hune-store/tests/fixtures/released/0001.sql");
const RELEASED_2: &str = include_str!("../../../../hune-store/tests/fixtures/released/0002.sql");

/// A session of the administrator that holds a lock. The drop ends the session.
pub struct LockHolder {
    env: PgEnv,
    database: String,
    child: std::process::Child,
}

impl LockHolder {
    /// Ends the session of the lock and waits until the server has no such session.
    pub fn release(mut self) {
        self.end();
    }

    fn end(&mut self) {
        let sql = format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{}' \
             AND query LIKE '%pg_sleep(3600)%' AND pid <> pg_backend_pid()",
            self.database
        );
        let _ = Command::new(&self.env.docker)
            .args([
                "exec",
                "-i",
                &self.env.container,
                "psql",
                "-U",
                "postgres",
                "-X",
                "-q",
                "-d",
                "postgres",
                "-c",
                &sql,
            ])
            .output();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for LockHolder {
    fn drop(&mut self) {
        self.end();
    }
}

/// The SQL of the folder `transit` and the dashboard `nodes` as a store of 0.3.x holds them, and the etag. The document
/// is the file of the fixture, in the canonical form of the format 3, and the etag is the hash of its bytes.
pub fn legacy_rows() -> (String, String) {
    let document = include_str!("../../../../../tests/fixtures/dashboards/nodes.json").to_owned();
    let etag = hune_store::Etag::of(document.as_bytes()).to_hex();
    let sql = format!(
        "INSERT INTO hune_folders VALUES ('transit', 'Transit desk', '2026-01-02 03:04:05.678+00', '2026-01-02 03:04:05.678+00'); \
         INSERT INTO hune_dashboards (uid, folder_id, version, etag, format_version, title, document, updated_at, updated_by) \
         VALUES ('nodes', 'transit', 1, '{etag}', 3, 'Nodes', $doc${document}$doc$, '2026-01-02 03:04:05.678+00', 'alice'); \
         INSERT INTO hune_versions (uid, version, kind, folder_id, document, etag, saved_at, saved_by, message, save_id) \
         VALUES ('nodes', 1, 'create', 'transit', $doc${document}$doc$, '{etag}', '2026-01-02 03:04:05.678+00', 'alice', 'first', NULL)"
    );
    (sql, etag)
}

pub const ALL_ROWS: &str = "SELECT (SELECT string_agg(f::text, '|' ORDER BY f.id) FROM public.hune_folders f) || '#' || \
     (SELECT string_agg(d::text, '|' ORDER BY d.uid) FROM public.hune_dashboards d) || '#' || \
     (SELECT string_agg(v::text, '|' ORDER BY v.uid, v.version) FROM public.hune_versions v)";

/// The directory of the configuration fixtures.
pub const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/config");

fn var(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("the variable {name} is not set: run the PostgreSQL tests with tests/ci/pgwire.sh"))
}

/// The two roles of 5.25.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    /// The owner role: it owns the database and makes the schema. As `storage.postgres.user` it makes one role for both (5.25, item 2).
    Owner,
    /// The application role: `serve` and the other commands.
    App,
}

/// The connection data of the PostgreSQL container.
#[derive(Clone, Debug)]
pub struct PgEnv {
    pub docker: String,
    pub container: String,
    pub host: String,
    pub port: u16,
    pub owner_user: String,
    pub owner_password: String,
    pub app_user: String,
    pub app_password: String,
    pub ca_file: PathBuf,
    pub server_name: String,
}

impl PgEnv {
    /// Reads the variables of `tests/ci/pgwire.sh`. It panics when one is missing.
    pub fn from_env() -> PgEnv {
        PgEnv {
            docker: var("HUNE_PGW_DOCKER"),
            container: var("HUNE_PGW_CONTAINER"),
            host: var("HUNE_PGW_HOST"),
            port: var("HUNE_PGW_PORT").parse().expect("HUNE_PGW_PORT"),
            owner_user: var("HUNE_PGW_OWNER_USER"),
            owner_password: var("HUNE_PGW_OWNER_PASSWORD"),
            app_user: var("HUNE_PGW_APP_USER"),
            app_password: var("HUNE_PGW_APP_PASSWORD"),
            ca_file: PathBuf::from(var("HUNE_PGW_CA_FILE")),
            server_name: var("HUNE_PGW_SERVER_NAME"),
        }
    }

    /// The user and the password of a role.
    pub fn credentials(&self, role: Role) -> (&str, &str) {
        match role {
            Role::Owner => (&self.owner_user, &self.owner_password),
            Role::App => (&self.app_user, &self.app_password),
        }
    }

    /// Runs SQL as the administrator in a database of the container. It panics on an error.
    pub fn admin(&self, database: &str, sql: &str) {
        let out = Command::new(&self.docker)
            .args(["exec", "-i", &self.container, "psql", "-U", "postgres", "-X", "-q", "-v", "ON_ERROR_STOP=1"])
            .args(["-d", database, "-c", sql])
            .output()
            .expect("run docker exec psql");
        assert!(
            out.status.success(),
            "psql failed for {sql:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Runs SQL as the administrator and gives its output: one value for each field, the lines as the server gives
    /// them (`psql -At`). It panics on an error.
    pub fn query(&self, database: &str, sql: &str) -> String {
        let out = Command::new(&self.docker)
            .args(["exec", "-i", &self.container, "psql", "-U", "postgres", "-X", "-A", "-t", "-q"])
            .args(["-v", "ON_ERROR_STOP=1", "-d", database, "-c", sql])
            .output()
            .expect("run docker exec psql");
        assert!(
            out.status.success(),
            "psql failed for {sql:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim_end().to_owned()
    }

    /// Makes two roles that only this test uses and gives a copy of the environment that names them. A test that
    /// changes the rights or the membership of a role uses it: the roles `hune_owner` and `hune_app` are shared by
    /// the tests that run at the same time. The names hold the process id.
    pub fn with_roles(&self, label: &str) -> PgEnv {
        let owner = format!("o_{label}_{}", std::process::id());
        let app = format!("a_{label}_{}", std::process::id());
        for (role, password) in [(&owner, "ownerpw"), (&app, "apppw")] {
            self.admin("postgres", &format!("DROP ROLE IF EXISTS \"{role}\""));
            self.admin("postgres", &format!("CREATE ROLE \"{role}\" LOGIN PASSWORD '{password}'"));
        }
        PgEnv {
            owner_user: owner,
            owner_password: "ownerpw".to_owned(),
            app_user: app,
            app_password: "apppw".to_owned(),
            ..self.clone()
        }
    }

    /// Makes a database as 0.3.x made it: the grants of 5.25 with the default privileges, then the released SQL of
    /// the steps 1 and 2 (`version` is 1 or 2) run by the owner role, then the rows of `rows_sql`. The version row
    /// has no column `min_reader`.
    pub fn legacy_database(&self, label: &str, version: i32, rows_sql: &str) -> String {
        let db = self.fresh_database(label);
        let (o, a) = (&self.owner_user, &self.app_user);
        self.admin(
            &db,
            &format!(
                "GRANT CREATE, USAGE ON SCHEMA public TO \"{o}\"; GRANT USAGE ON SCHEMA public TO \"{a}\"; \
                 ALTER DEFAULT PRIVILEGES FOR ROLE \"{o}\" IN SCHEMA public \
                 GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO \"{a}\""
            ),
        );
        let released = [RELEASED_1, RELEASED_2];
        for step in &released[..usize::try_from(version).expect("version")] {
            self.admin(&db, &format!("SET ROLE \"{o}\"; BEGIN; {step}; COMMIT"));
        }
        self.admin(&db, rows_sql);
        db
    }

    /// Holds the advisory lock of the schema work (the key 8532464671393841153) in a session of the administrator,
    /// until the guard drops. The function returns when the session holds the lock.
    pub fn hold_schema_lock(&self, database: &str) -> LockHolder {
        self.hold(database, "SELECT pg_advisory_lock(8532464671393841153), pg_sleep(3600)")
    }

    /// Holds the session lock of the leader of the alerting module (the key 8532464671393841155, 26.2) in a session of
    /// the administrator, until the guard drops. The function returns when the session holds the lock.
    pub fn hold_leader_lock(&self, database: &str) -> LockHolder {
        self.hold(database, "SELECT pg_advisory_lock(8532464671393841155), pg_sleep(3600)")
    }

    /// Holds a lock on the table `hune_schema` in a session of the administrator, until the guard drops. A step
    /// that changes the table waits for it. The function returns when the session holds the lock.
    pub fn hold_schema_table(&self, database: &str) -> LockHolder {
        self.hold(database, "BEGIN; LOCK TABLE public.hune_schema IN ACCESS SHARE MODE; SELECT pg_sleep(3600)")
    }

    /// Holds `ACCESS EXCLUSIVE` on the table `hune_schema` in a session of the administrator, until the guard drops.
    /// Each read of the table waits for it. The function returns when the session holds the lock.
    pub fn hold_schema_table_exclusive(&self, database: &str) -> LockHolder {
        self.hold(database, "BEGIN; LOCK TABLE public.hune_schema IN ACCESS EXCLUSIVE MODE; SELECT pg_sleep(3600)")
    }

    /// Makes a role with a login that only this test uses. The name holds the label and the process id. A role of
    /// the same name is dropped first.
    pub fn plain_role(&self, label: &str, password: &str) -> String {
        let role = format!("t_{label}_{}", std::process::id());
        self.admin("postgres", &format!("DROP ROLE IF EXISTS \"{role}\""));
        self.admin("postgres", &format!("CREATE ROLE \"{role}\" LOGIN PASSWORD '{password}'"));
        role
    }

    /// Opens a session of `role` in `database` through the TCP port of the container and runs `SELECT 1`. It gives
    /// the error text of `psql` when the server refuses the session.
    pub fn connect_as(&self, role: &str, password: &str, database: &str) -> Result<(), String> {
        let out = Command::new(&self.docker)
            .args(["exec", "-i", "-e", &format!("PGPASSWORD={password}"), &self.container, "psql"])
            .args(["-h", "127.0.0.1", "-U", role, "-X", "-A", "-t", "-q", "-d", database, "-c", "SELECT 1"])
            .output()
            .expect("run docker exec psql");
        if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).into_owned()) }
    }

    fn hold(&self, database: &str, sql: &str) -> LockHolder {
        let child = Command::new(&self.docker)
            .args(["exec", "-i", &self.container, "psql", "-U", "postgres", "-X", "-q", "-d", database, "-c", sql])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("run docker exec psql");
        let holder = LockHolder { env: self.clone(), database: database.to_owned(), child };
        let find = format!(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = '{database}' AND state = 'active' \
             AND query LIKE '%pg_sleep(3600)%' AND pid <> pg_backend_pid()"
        );
        for _ in 0..200 {
            if self.query("postgres", &find) == "1" {
                return holder;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the lock holder does not start: {sql}");
    }

    /// Makes an empty database that the owner role owns. A database of the same name is dropped first.
    /// The name is unique for the run: it holds the process id.
    pub fn fresh_database(&self, label: &str) -> String {
        let name = format!("vgw_{label}_{}", std::process::id());
        self.admin("postgres", &format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)"));
        self.admin("postgres", &format!("CREATE DATABASE \"{name}\" OWNER \"{}\"", self.owner_user));
        name
    }

    /// Writes a complete configuration file for the binary. `tls` selects `verify-full`. The
    /// ports are those of `server.listen` and `server.ops_listen`, and 0 gives a free port to the
    /// server (the tests of the commands never bind them). The block `owner` names the owner role
    /// and `schema_lock_timeout` is 10 s.
    pub fn write_config(
        &self,
        dir: &Path,
        name: &str,
        database: &str,
        role: Role,
        tls: bool,
        ports: (u16, u16),
    ) -> PathBuf {
        self.write_config_lock(dir, name, database, role, tls, ports, "10s")
    }

    /// Like `write_config` with the value of `storage.postgres.schema_lock_timeout`. The statement
    /// timeout of the owner block is 60 s, so it is more than any lock timeout of the tests (C38).
    #[allow(clippy::too_many_arguments)]
    pub fn write_config_lock(
        &self,
        dir: &Path,
        name: &str,
        database: &str,
        role: Role,
        tls: bool,
        ports: (u16, u16),
        lock_timeout: &str,
    ) -> PathBuf {
        let (user, password) = self.credentials(role);
        let pw_file = dir.join(format!("{name}.pgpw"));
        std::fs::write(&pw_file, format!("{password}\n")).unwrap();
        let owner_pw_file = dir.join(format!("{name}.ownerpgpw"));
        std::fs::write(&owner_pw_file, format!("{}\n", self.owner_password)).unwrap();
        std::fs::write(dir.join("ch.pw"), "chpass-marker\n").unwrap();
        std::fs::copy(Path::new(FIXTURES).join("ca-a.pem"), dir.join("ch-ca.pem")).unwrap();
        let tls_block = if tls {
            let ca = dir.join("pg-ca.pem");
            std::fs::copy(&self.ca_file, &ca).unwrap();
            format!(
                "    tls {{\n      ca_file     = \"{}\"\n      server_name = \"{}\"\n    }}\n",
                ca.display(),
                self.server_name
            )
        } else {
            String::new()
        };
        let storage = format!(
            "storage {{\n  postgres {{\n    host              = \"{host}\"\n    \
             port              = {port}\n    database          = \"{database}\"\n    user              = \"{user}\"\n    \
             password_file     = \"{pw}\"\n    sslmode           = \"{mode}\"\n    max_connections   = 8\n    \
             connect_timeout   = \"5s\"\n    statement_timeout = \"10s\"\n    poll_interval     = \"1s\"\n    \
             schema_lock_timeout = \"{lock_timeout}\"\n    primary           = true\n    history_keep      = 100\n\
             {tls_block}    owner {{\n      host              = \"{host}\"\n      port              = {port}\n      \
             user              = \"{owner_user}\"\n      password_file     = \"{owner_pw}\"\n      \
             statement_timeout = \"60s\"\n    }}\n  }}\n}}\n\n",
            host = self.host,
            port = self.port,
            owner_user = self.owner_user,
            owner_pw = owner_pw_file.display(),
            pw = pw_file.display(),
            mode = if tls { "verify-full" } else { "disable" },
        );
        let text = std::fs::read_to_string(Path::new(FIXTURES).join("local.hcl")).unwrap();
        let (head, rest) = text.split_once("storage {").expect("the fixture has a block storage");
        let (_, tail) = rest.split_once("\naccess {").expect("the fixture has a block access");
        let text = format!("{head}@@STORAGE@@access {{{tail}")
            .replace("/run/secrets/clickhouse/password", &dir.join("ch.pw").display().to_string())
            .replace("/run/secrets/clickhouse/ca.pem", &dir.join("ch-ca.pem").display().to_string())
            .replace("0.0.0.0:8080", &format!("127.0.0.1:{}", ports.0))
            .replace("0.0.0.0:9090", &format!("127.0.0.1:{}", ports.1))
            .replace("\"30s\"", "\"8s\"")
            .replace("@@STORAGE@@", &storage);
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}
