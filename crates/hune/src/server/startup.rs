// SPDX-License-Identifier: MIT OR Apache-2.0
//! The steps 6 to 9 of the start sequence (14.12): open the store (the volume or PostgreSQL),
//! load the catalog and start the poller. The hook `open_store` is the one that `serve` runs.

use super::lifecycle::StartError;
use super::seed;
use super::state::{AppState, Services, StopStage};
use crate::config::{LogLevel, PostgresConfig, PostgresConnection, SslMode, StoreConfig};
use crate::log::StoreCounts;
use hune_store::{
    AnyStore, Catalog, OpenStore, PgOptions, PgOwnerOptions, PgSslMode, PgStore, SchemaError, SchemaErrorKind,
    StoreEvent, SyncTransition, VolumeOptions, VolumeStore, prepare_schema,
};
use std::sync::Arc;
use std::time::Instant;

/// The versions that a store keeps when the configuration has no `history_keep`: a read-only store, or a writable store
/// with `server.history = false`. The store then keeps the newest version only (13.10).
pub(crate) const NO_HISTORY_KEEP: u32 = 1;

/// The name of the block of the PostgreSQL store: the field `block` of the events `store.schema.*` (14.7).
const STORAGE_BLOCK: &str = "storage.postgres";

/// Builds the options of the PostgreSQL backend from the block `storage.postgres` (13.10, 5.23).
///
/// The password comes from the loaded configuration, so it already holds the value of
/// `password_env` or `password_file`. `check_role` is `true` for `serve` only (5.29, step 6).
/// The function changes no value: a configuration that cannot work gives an error.
pub(crate) fn pg_options(pg: &PostgresConfig, check_role: bool) -> Result<PgOptions, String> {
    let options = connection_options(&pg.connection, STORAGE_BLOCK, check_role)?;
    Ok(PgOptions {
        poll_interval: pg.poll_interval,
        history_keep: pg.history_keep.unwrap_or(NO_HISTORY_KEEP),
        ..options
    })
}

/// Builds the options of the state database of the block `alerting.postgres` (26.1a, 29.4a) for `serve`, with the
/// check of the role (5.29 step 6). The database is not a store: the catalog never polls it and no version goes into
/// it, so `poll_interval` and `history_keep` have no use. The function changes no value.
pub(crate) fn state_pg_options(conn: &PostgresConnection) -> Result<PgOptions, String> {
    connection_options(conn, "alerting.postgres", true)
}

/// The options of the connection keys of a Hune database (13.10, 29.4a). `poll_interval` is zero and `history_keep`
/// is `NO_HISTORY_KEEP`: the caller of a store sets its own keys.
fn connection_options(conn: &PostgresConnection, block: &str, check_role: bool) -> Result<PgOptions, String> {
    let sslmode = match (conn.sslmode, &conn.tls) {
        (SslMode::Disable, _) => PgSslMode::Disable,
        (SslMode::VerifyFull, Some(tls)) => {
            PgSslMode::VerifyFull { ca_pem: tls.ca_pem.clone(), server_name: tls.server_name.clone() }
        }
        (SslMode::VerifyFull, None) => {
            return Err(format!("{block}.ca_file: the key is necessary when tls_mode is \"verify-full\""));
        }
    };
    Ok(PgOptions {
        host: conn.host.clone(),
        port: conn.port,
        database: conn.database.clone(),
        user: conn.user.clone(),
        password: Some(conn.password.expose().to_owned()),
        sslmode,
        max_connections: conn.max_connections as usize,
        connect_timeout: conn.connect_timeout,
        statement_timeout: conn.statement_timeout,
        poll_interval: std::time::Duration::ZERO,
        history_keep: NO_HISTORY_KEEP,
        check_role,
        shared_owner: conn.owner.user == conn.user,
    })
}

/// Builds the options of the owner role from the block `owner` of a Hune database and the key `schema_lock_timeout` of
/// the database (13.10, 29.4a, 5.28). The function changes no value.
///
/// The database, the TLS settings and the connect timeout of the owner connection are those of [`pg_options`].
pub(crate) fn owner_options(conn: &PostgresConnection) -> PgOwnerOptions {
    PgOwnerOptions {
        host: conn.owner.host.clone(),
        port: conn.owner.port,
        user: conn.owner.user.clone(),
        password: Some(conn.owner.password.expose().to_owned()),
        statement_timeout: conn.owner.statement_timeout,
        lock_timeout: conn.schema_lock_timeout,
    }
}

/// Tells if two errors of the schema work have the same cause: the same SQLSTATE and the same message.
fn same_cause(a: &SchemaError, b: &SchemaError) -> bool {
    a.sqlstate == b.sqlstate && a.message == b.message
}

/// Does the schema work of 5.28 for `serve` (14.12 step 6). A temporary error writes `store.schema.waiting` one
/// time for each change of the cause, and the function waits `connect_timeout` and tries again with no limit. A
/// refusal writes `store.schema.refused` and stops the start. Each fact of the work becomes its log line.
async fn prepare_postgres(state: &AppState, pg: &PostgresConfig, options: &PgOptions) -> Result<(), StartError> {
    let owner = owner_options(&pg.connection);
    let log = state.logger.clone();
    let mut waiting: Option<SchemaError> = None;
    loop {
        let result = prepare_schema(options, &owner, &mut |event| log.store_schema_event(&event, STORAGE_BLOCK)).await;
        let error = match result {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        match error.kind {
            SchemaErrorKind::Refused => {
                log.store_schema_refused(error.key, &error.message, STORAGE_BLOCK);
                return Err(StartError::new("store.open", error.message));
            }
            SchemaErrorKind::Temporary => {
                if !waiting.as_ref().is_some_and(|w| same_cause(w, &error)) {
                    log.store_schema_waiting(&error.message, error.sqlstate.as_deref(), STORAGE_BLOCK);
                }
                state.metrics.store_up(false);
                waiting = Some(error);
                tokio::time::sleep(options.connect_timeout).await;
            }
        }
    }
}

/// Opens the PostgreSQL backend for `serve` (14.12 steps 6 and 7). The schema work runs first (5.28). Then a
/// temporary error of the open writes `store.sync_failed` one time and the function tries again. A permanent error
/// stops the start.
async fn open_postgres(state: &AppState, pg: &PostgresConfig) -> Result<PgStore, StartError> {
    let options = pg_options(pg, true).map_err(|e| StartError::new("store.open", e))?;
    prepare_postgres(state, pg, &options).await?;
    let log = state.logger.clone();
    let mut down_since: Option<Instant> = None;
    let result = PgStore::open_waiting(options, |e| {
        if down_since.is_none() {
            down_since = Some(Instant::now());
            log.store_sync_failed("postgres", &e.message);
            state.metrics.store_up(false);
        }
    })
    .await;
    match result {
        Ok(store) => {
            if let Some(since) = down_since {
                state.logger.store_sync_recovered("postgres", since.elapsed().as_secs());
            }
            Ok(store)
        }
        Err(e) => Err(StartError::new("store.open", e.message)),
    }
}

/// Writes the log lines for the events that the store holds (14.7).
pub fn log_store_events(state: &AppState, events: Vec<StoreEvent>) {
    let log = &state.logger;
    for event in events {
        match event {
            StoreEvent::EntryIgnored { path, reason } => {
                log.event(LogLevel::Warn, "store.entry_ignored").field("path", path).field("reason", reason).emit();
            }
            StoreEvent::ExternalChange { kind, uid, folder, etag_before, etag_after } => {
                // An alert file that the poll finds changed gives `alert.changed` (22.10 item 8, 26.19).
                let event = if kind == hune_store::DocKind::Alert { "alert.changed" } else { "dashboard.changed" };
                log.event(LogLevel::Info, event)
                    .opt_str("request_id", None)
                    .field("action", "external")
                    .field("uid", uid.as_str())
                    .field("folder", folder.as_str())
                    .opt_str("from_folder", None)
                    .opt_str("version", None)
                    .opt_str("etag_before", etag_before.map(|e| e.to_hex()).as_deref())
                    .opt_str("etag_after", etag_after.map(|e| e.to_hex()).as_deref())
                    .field("subject", "-")
                    .opt_str("save_id", None)
                    .opt_str("bytes", None)
                    .emit();
            }
            StoreEvent::LockUnsupported { path, errno } => {
                log.event(LogLevel::Warn, "store.lock_unsupported").field("path", path).field("errno", errno).emit();
            }
            StoreEvent::RescanRejected { store, path, reason } => log.store_rescan_rejected(&store, &path, &reason),
            // The store keeps the first entry that blocks a folder delete. The answer is 409.
            StoreEvent::FolderNotEmpty { .. } => {}
        }
    }
}

/// Step 5a of 14.12: reads and checks the seed directory of `storage.postgres.seed_path`, before any connection. It
/// gives `None` when the key is absent. A fault stops the start (5.45). The events of the scan are written here.
async fn read_seed(state: &AppState) -> Result<Option<seed::SeedFiles>, StartError> {
    let Some(pg) = state.config.storage.postgres() else { return Ok(None) };
    let Some(path) = &pg.seed_path else { return Ok(None) };
    let alerts = matches!(state.config.alerting, crate::config::AlertingConfig::Enabled(_));
    let files =
        seed::read(path, alerts, pg.poll_interval).await.map_err(|message| StartError::new("store.seed", message))?;
    log_store_events(state, files.events.clone());
    Ok(Some(files))
}

/// Step 6a of 14.12: makes in the store what it never held (5.45). The store does not answer: the function writes
/// `store.sync_failed` one time, waits `connect_timeout`, and plans again from a fresh read. The files are not read
/// again. A fault that no retry repairs stops the start.
async fn run_seed(state: &AppState, store: &OpenStore, files: &seed::SeedFiles) -> Result<(), StartError> {
    let Some(pg) = state.config.storage.postgres() else { return Ok(()) };
    let begin = Instant::now();
    let mut down = false;
    let report = loop {
        match seed::apply(store, files).await {
            Ok(report) => break report,
            Err(seed::SeedError::Refused(message)) => return Err(StartError::new("store.seed", message)),
            Err(seed::SeedError::Unavailable(message)) => {
                if !down {
                    down = true;
                    state.logger.store_sync_failed("postgres", &message);
                    state.metrics.store_up(false);
                }
                tokio::time::sleep(pg.connection.connect_timeout).await;
            }
        }
    };
    let elapsed = u64::try_from(begin.elapsed().as_millis()).unwrap_or(u64::MAX);
    state.logger.store_seed_done(&files.path.display().to_string(), files.files(), &report, elapsed);
    Ok(())
}

/// Sets the gauges `hune_documents` from the catalog.
pub fn update_document_metrics(state: &AppState, catalog: &Catalog) {
    let s = catalog.stats();
    state.metrics.documents("valid", s.dashboards as u64);
    state.metrics.documents("invalid", s.invalid as u64);
}

/// Opens the store, loads the catalog one time and starts the poller (14.12 steps 6 to 9).
///
/// The block `storage.volume` gives a volume store: one Hune process holds it, so the volume opens with its lock, a
/// read-only volume too (5.16). The first load checks the start rules of 5.43. With the key
/// `storage.postgres.seed_path`, the function reads and checks the seed directory before any connection (step 5a), and
/// it makes the documents that the store never held after the schema work and before the first load (step 6a, 5.45).
/// The state database of the alerts opens in the start of the module (26.1a, 26.1b): a SQLite file takes its lock there.
pub async fn open_store(state: Arc<AppState>) -> Result<Services, StartError> {
    let storage = &state.config.storage;
    let seed = read_seed(&state).await?;
    let (any, path, interval, pg_store) = match &storage.store {
        StoreConfig::Volume(v) => {
            let options = VolumeOptions {
                root: v.path.clone(),
                read_only: storage.read_only,
                rescan_interval: v.rescan_interval,
                history_keep: v.history_keep.unwrap_or(NO_HISTORY_KEEP),
                // The scan reads the alert files only with the module on (22.10 item 3).
                alerts: matches!(state.config.alerting, crate::config::AlertingConfig::Enabled(_)),
            };
            let volume = VolumeStore::open_exclusive(options)
                .await
                .map_err(|e| StartError::new("store.open", format!("storage.volume.path: {e}")))?;
            (AnyStore::Volume(volume), Some(v.path.clone()), v.rescan_interval, None)
        }
        StoreConfig::Postgres(pg) => {
            let store = open_postgres(&state, pg).await?;
            (AnyStore::Postgres(store.clone()), None, pg.poll_interval, Some(store))
        }
    };
    let store = OpenStore::new(any, path, interval, storage.read_only);
    if let Some(seed) = &seed {
        run_seed(&state, &store, seed).await?;
    }
    let begin = Instant::now();
    let report = store.open_checked().await.map_err(|e| StartError::new("store.open", e.to_string()))?;
    let catalog = Catalog::load(&store)
        .await
        .map_err(|e| StartError::new("catalog.load", format!("the first load of the catalog failed: {e}")))?;
    let catalog = Arc::new(catalog);
    log_store_events(&state, catalog.take_events());
    let elapsed = u64::try_from(begin.elapsed().as_millis()).unwrap_or(u64::MAX);
    let counts = StoreCounts {
        folders: report.folders as u64,
        dashboards: report.dashboards as u64,
        alerts: report.alerts as u64,
        invalid: report.invalid as u64,
        ignored: 0,
    };
    state.logger.store_loaded(store.backend_name(), &counts, elapsed);
    state.metrics.store_up(true);
    update_document_metrics(&state, &catalog);
    update_invalid_file_metrics(&state, &store);
    spawn_poller(state.clone(), store.clone(), catalog.clone(), pg_store);
    // Step 9: the leader loop of the alerting module. It never delays `/readyz` (26.16 rule 2).
    crate::alerting::start(state.clone(), store.clone(), catalog.clone()).await?;
    Ok(Services { store, catalog })
}

/// Sets the gauge `hune_store_invalid_files` of the store (5.44).
pub fn update_invalid_file_metrics(state: &AppState, store: &OpenStore) {
    state.metrics.store_invalid_files(store.invalid_files() as u64);
}

/// Reads the version of the schema again with the application role, before a poll of the catalog (5.30). A schema
/// that is missing or outside the window of the binary writes `store.schema.refused` and asks for the exit with the
/// code 1: no poll makes or repairs a schema. The function gives `true` in this case. A temporary error gives
/// `false`: the poll of the catalog that follows fails by itself and writes the usual lines.
async fn schema_left_the_window(state: &AppState, pg: &PgStore) -> bool {
    match pg.check_schema().await {
        Ok(()) => false,
        Err(e) if e.kind == SchemaErrorKind::Temporary => false,
        Err(e) => {
            state.logger.store_schema_refused(e.key, &e.message, STORAGE_BLOCK);
            state.request_failure_exit();
            true
        }
    }
}

/// Starts the task that polls the catalog every `poll_interval` (14.12 step 9). Before each poll the task checks the
/// schema of the PostgreSQL store (5.30). A refusal ends the task and asks for the exit with the code 1.
fn spawn_poller(state: Arc<AppState>, store: OpenStore, catalog: Arc<Catalog>, pg: Option<PgStore>) {
    let mut stop = state.stop_signal();
    tokio::spawn(async move {
        let interval = store.poll_interval();
        loop {
            tokio::select! {
                () = tokio::time::sleep(interval) => {}
                _ = stop.changed() => {
                    if *stop.borrow() != StopStage::Running { return; }
                    continue;
                }
            }
            if let Some(pg) = &pg
                && schema_left_the_window(&state, pg).await
            {
                return;
            }
            let result = catalog.poll(&store).await;
            log_store_events(&state, result.events);
            let backend = store.backend_name();
            let error = result.outcome.as_ref().err().map(ToString::to_string);
            match &result.outcome {
                Ok(summary) => {
                    let changed = summary.folders_changed
                        + summary.folders_removed
                        + summary.entries_changed
                        + summary.entries_removed;
                    state.metrics.store_poll_changes(changed as u64);
                    state.health.sync_ok();
                    state.metrics.store_up(true);
                    update_document_metrics(&state, &catalog);
                    update_invalid_file_metrics(&state, &store);
                }
                Err(_) => {
                    state.health.sync_failed();
                    state.metrics.store_up(false);
                }
            }
            match result.transition {
                Some(SyncTransition::Failed) => {
                    state.logger.store_sync_failed(backend, error.as_deref().unwrap_or("unknown"));
                }
                Some(SyncTransition::Recovered { down }) => {
                    state.logger.store_sync_recovered(backend, down.as_secs());
                }
                None => {}
            }
        }
    });
}
