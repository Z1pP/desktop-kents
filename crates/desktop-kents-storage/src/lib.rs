//! Persistence for Desktop Kents (section 14 of the specification).
//!
//! * SQLite database (`desktop-kents.sqlite3`, bundled SQLite, WAL journal) holds the latest
//!   world snapshot, one previous snapshot as a corruption fallback, the persistent event history,
//!   the settings JSON and the session liveness marker used for crash recovery.
//! * Every save is written in one transaction: either the snapshot and its events are both
//!   stored or neither is. Database schema changes are versioned migrations
//!   ([`migrations`]); snapshot payload upgrades are separate versioned functions ([`migrate`]).
//! * Crash recovery: [`Storage::begin_session`] reports whether the previous session ended
//!   without [`Storage::end_session_clean`]; [`Storage::load_latest_world`] transparently falls
//!   back to the previous snapshot when the newest payload is corrupt.
//! * User-editable JSON files (`settings.json`, `plugins.json`) are handled by [`config`] with
//!   atomic replace and quarantine of corrupt files.
//!
//! The storage layer is synchronous and single-threaded by design: the application calls it from
//! the background/autosave path of its event loop, never from the simulation systems.

pub mod config;
pub mod migrate;
pub mod migrations;

use desktop_kents_core::save::{SaveError, WorldSave, SAVE_FORMAT_VERSION};
use desktop_kents_core::settings::{GameSettings, SETTINGS_SCHEMA_VERSION};
use desktop_kents_core::EventLogEntry;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub use config::{
    load_plugins_config, load_settings_file, quarantine_file, read_json, save_plugins_config,
    save_settings_file, write_json_atomic, PluginsConfig, StoragePaths, DATA_DIR_ENV,
    DB_FILE_NAME, PLUGINS_FILE_NAME, SETTINGS_FILE_NAME,
};
pub use migrate::{migrate_save_payload, MigratedSave, LEGACY_SAVE_VERSION};
pub use migrations::{apply_migrations, schema_version, Migration, LATEST_SCHEMA_VERSION, MIGRATIONS};

/// Maximum number of events kept by default when pruning history.
pub const DEFAULT_EVENT_HISTORY_LIMIT: usize = 5_000;

/// Errors produced by the storage layer.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid save: {0}")]
    Save(#[from] SaveError),
    #[error("database schema version {found} is newer than supported version {supported}")]
    SchemaTooNew { found: u32, supported: u32 },
    #[error("stored world snapshot is corrupt: {0}")]
    CorruptSnapshot(String),
    #[error("invalid storage data: {0}")]
    InvalidData(String),
    #[error("settings use unsupported schema version {found} (supported: {supported})")]
    UnsupportedSettingsVersion { found: u32, supported: u32 },
}

/// Why a snapshot was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveKind {
    Autosave,
    Exit,
    Manual,
}

impl SaveKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SaveKind::Autosave => "autosave",
            SaveKind::Exit => "exit",
            SaveKind::Manual => "manual",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "autosave" => SaveKind::Autosave,
            "exit" => SaveKind::Exit,
            _ => SaveKind::Manual,
        }
    }
}

/// A world snapshot loaded from the database.
#[derive(Clone, Debug)]
pub struct StoredWorld {
    pub save: WorldSave,
    /// Kind of the save that produced this snapshot.
    pub kind: SaveKind,
    /// `saved_at_unix` stored next to the snapshot (equals `save.saved_at_unix`).
    pub stored_at_unix: u64,
    /// True when the newest payload was unreadable and the previous snapshot was restored.
    pub from_backup: bool,
    /// Snapshot format version the payload declared before migrations (0 = legacy payload).
    pub migrated_from_version: u32,
}

/// Outcome of [`Storage::begin_session`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionStart {
    /// True when the previous session crashed (started but never ended cleanly).
    pub crashed_last_session: bool,
    /// Start timestamp of the previous session (0 when none was recorded).
    pub previous_started_at: u64,
    /// Last heartbeat timestamp of the previous session (0 when none was recorded).
    pub previous_heartbeat_at: u64,
    /// Whether the previous session recorded a clean shutdown.
    pub previous_clean_shutdown: bool,
    /// Database schema version in use.
    pub schema_version: u32,
}

/// SQLite-backed storage. Cheap to keep alive for the whole application lifetime.
pub struct Storage {
    conn: Connection,
    schema_version: u32,
}

impl Storage {
    /// Opens (creating if needed) the database file at `path`, runs pending migrations and
    /// configures WAL journaling with `synchronous = NORMAL` (crash-safe for process crashes).
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        Self::configure_and_migrate(conn, true)
    }

    /// Opens a private in-memory database (tests, ephemeral demo sessions).
    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        Self::configure_and_migrate(conn, false)
    }

    fn configure_and_migrate(mut conn: Connection, on_disk: bool) -> Result<Self, StorageError> {
        conn.busy_timeout(std::time::Duration::from_millis(2_000))?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        if on_disk {
            // WAL keeps readers/writers from blocking each other and survives abrupt termination.
            conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        }
        let schema_version = apply_migrations(&mut conn)?;
        Ok(Self {
            conn,
            schema_version,
        })
    }

    /// Current database schema version.
    pub fn db_schema_version(&self) -> u32 {
        self.schema_version
    }

    /// Direct access to the connection (diagnostics, tests).
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    // --- Session liveness / crash recovery -----------------------------------------------------

    /// Marks the start of a session and reports whether the previous one crashed.
    pub fn begin_session(&mut self, now_unix: u64) -> Result<SessionStart, StorageError> {
        let prev: Option<(i64, i64, i64, i64)> = self
            .conn
            .query_row(
                "SELECT running, session_started_at, heartbeat_at, clean_shutdown FROM session WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let (crashed_last_session, previous_started_at, previous_heartbeat_at, previous_clean) =
            match prev {
                Some((running, started, heartbeat, clean)) => (
                    running != 0 && clean == 0,
                    started.max(0) as u64,
                    heartbeat.max(0) as u64,
                    clean != 0,
                ),
                None => (false, 0, 0, false),
            };
        let now = now_unix.min(i64::MAX as u64) as i64;
        self.conn.execute(
            "INSERT INTO session (id, running, session_started_at, heartbeat_at, clean_shutdown)
             VALUES (1, 1, ?1, ?1, 0)
             ON CONFLICT(id) DO UPDATE SET
                 running = 1,
                 session_started_at = excluded.session_started_at,
                 heartbeat_at = excluded.heartbeat_at,
                 clean_shutdown = 0",
            params![now],
        )?;
        Ok(SessionStart {
            crashed_last_session,
            previous_started_at,
            previous_heartbeat_at,
            previous_clean_shutdown: previous_clean,
            schema_version: self.schema_version,
        })
    }

    /// Updates the session heartbeat timestamp.
    pub fn heartbeat(&mut self, now_unix: u64) -> Result<(), StorageError> {
        let now = now_unix.min(i64::MAX as u64) as i64;
        self.conn.execute(
            "INSERT INTO session (id, running, session_started_at, heartbeat_at, clean_shutdown)
             VALUES (1, 1, ?1, ?1, 0)
             ON CONFLICT(id) DO UPDATE SET heartbeat_at = excluded.heartbeat_at",
            params![now],
        )?;
        Ok(())
    }

    /// Records a clean shutdown so the next [`Storage::begin_session`] does not report a crash.
    pub fn end_session_clean(&mut self, now_unix: u64) -> Result<(), StorageError> {
        let now = now_unix.min(i64::MAX as u64) as i64;
        self.conn.execute(
            "INSERT INTO session (id, running, session_started_at, heartbeat_at, clean_shutdown)
             VALUES (1, 0, ?1, ?1, 1)
             ON CONFLICT(id) DO UPDATE SET
                 running = 0,
                 heartbeat_at = excluded.heartbeat_at,
                 clean_shutdown = 1",
            params![now],
        )?;
        Ok(())
    }

    /// Raw session info: `(running, session_started_at, heartbeat_at, clean_shutdown)`.
    pub fn session_info(&self) -> Result<Option<(bool, u64, u64, bool)>, StorageError> {
        let row: Option<(i64, i64, i64, i64)> = self
            .conn
            .query_row(
                "SELECT running, session_started_at, heartbeat_at, clean_shutdown FROM session WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        Ok(row.map(|(r, s, h, c)| (r != 0, s.max(0) as u64, h.max(0) as u64, c != 0)))
    }

    // --- World snapshots -----------------------------------------------------------------------

    /// Validates and stores a world snapshot together with `events` in a single transaction.
    ///
    /// The previously stored snapshot is shifted into the backup columns so a corrupt newest
    /// payload can be recovered. Invalid snapshots are rejected before anything is written.
    pub fn save_world(
        &mut self,
        save: &WorldSave,
        kind: SaveKind,
        events: &[EventLogEntry],
    ) -> Result<(), StorageError> {
        save.validate()?;
        let payload = serde_json::to_string(save)?;
        let saved_at = save.saved_at_unix.min(i64::MAX as u64) as i64;
        let format_version = save.format_version as i64;

        let tx = self.conn.transaction()?;
        let existing: Option<(String, i64, f64, i64, String)> = tx
            .query_row(
                "SELECT payload, saved_at_unix, world_time, format_version, kind FROM saves WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
            )
            .optional()?;
        match existing {
            Some((cur_payload, cur_saved_at, cur_world_time, cur_version, cur_kind)) => {
                tx.execute(
                    "UPDATE saves SET
                         prev_payload = ?1, prev_saved_at_unix = ?2, prev_world_time = ?3,
                         prev_format_version = ?4, prev_kind = ?5,
                         payload = ?6, saved_at_unix = ?7, world_time = ?8,
                         format_version = ?9, kind = ?10
                     WHERE id = 1",
                    params![
                        cur_payload,
                        cur_saved_at,
                        cur_world_time,
                        cur_version,
                        cur_kind,
                        payload,
                        saved_at,
                        save.world_time,
                        format_version,
                        kind.as_str(),
                    ],
                )?;
            }
            None => {
                tx.execute(
                    "INSERT INTO saves (id, format_version, saved_at_unix, world_time, kind, payload)
                     VALUES (1, ?1, ?2, ?3, ?4, ?5)",
                    params![format_version, saved_at, save.world_time, kind.as_str(), payload],
                )?;
            }
        }
        insert_events(&tx, events)?;
        tx.commit()?;
        Ok(())
    }

    /// Convenience wrapper for an autosave tick (snapshot + new events in one transaction).
    pub fn autosave(
        &mut self,
        save: &WorldSave,
        events: &[EventLogEntry],
    ) -> Result<(), StorageError> {
        self.save_world(save, SaveKind::Autosave, events)
    }

    /// True when a snapshot row exists.
    pub fn has_world(&self) -> Result<bool, StorageError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM saves WHERE id = 1", [], |row| row.get(0))?;
        Ok(count > 0)
    }

    /// Loads the latest snapshot, migrating old payload formats and falling back to the previous
    /// snapshot when the newest one is unreadable. Returns `Ok(None)` when nothing was saved yet.
    pub fn load_latest_world(&self) -> Result<Option<StoredWorld>, StorageError> {
        type SaveRow = (
            String,
            i64,
            i64,
            String,
            Option<String>,
            Option<i64>,
            Option<String>,
        );
        let row: Option<SaveRow> = self
            .conn
            .query_row(
                "SELECT payload, saved_at_unix, format_version, kind,
                        prev_payload, prev_saved_at_unix, prev_kind
                 FROM saves WHERE id = 1",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .optional()?;
        let Some((payload, saved_at, _version, kind, prev_payload, prev_saved_at, prev_kind)) = row
        else {
            return Ok(None);
        };

        match migrate_save_payload(&payload) {
            Ok(migrated) => Ok(Some(StoredWorld {
                save: migrated.save,
                kind: SaveKind::parse(&kind),
                stored_at_unix: saved_at.max(0) as u64,
                from_backup: false,
                migrated_from_version: migrated.from_version,
            })),
            Err(primary_err) => {
                let Some(prev_payload) = prev_payload else {
                    return Err(StorageError::CorruptSnapshot(primary_err.to_string()));
                };
                match migrate_save_payload(&prev_payload) {
                    Ok(migrated) => {
                        tracing::warn!(
                            "latest snapshot is corrupt ({primary_err}); restored previous snapshot"
                        );
                        Ok(Some(StoredWorld {
                            save: migrated.save,
                            kind: prev_kind
                                .as_deref()
                                .map(SaveKind::parse)
                                .unwrap_or(SaveKind::Manual),
                            stored_at_unix: prev_saved_at.unwrap_or(0).max(0) as u64,
                            from_backup: true,
                            migrated_from_version: migrated.from_version,
                        }))
                    }
                    Err(backup_err) => Err(StorageError::CorruptSnapshot(format!(
                        "latest snapshot is corrupt ({primary_err}) and the backup is also unusable ({backup_err})"
                    ))),
                }
            }
        }
    }

    /// Removes the stored world snapshot (and its backup); event history and settings are kept.
    pub fn clear_world(&mut self) -> Result<(), StorageError> {
        self.conn.execute("DELETE FROM saves", [])?;
        Ok(())
    }

    // --- Settings ------------------------------------------------------------------------------

    /// Stores settings as JSON in the `settings` table (sanitised before writing).
    pub fn save_settings(&mut self, settings: &GameSettings) -> Result<(), StorageError> {
        let clean = settings.clone().sanitized();
        let json = serde_json::to_string(&clean)?;
        self.conn.execute(
            "INSERT INTO settings (id, schema_version, json) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET
                 schema_version = excluded.schema_version,
                 json = excluded.json",
            params![clean.schema_version as i64, json],
        )?;
        Ok(())
    }

    /// Loads settings from the `settings` table. Missing row → `Ok(None)`; a schema version newer
    /// than this build is reported as an error; loaded values are always sanitised.
    ///
    /// The stored `schema_version` is preserved in the returned value so the caller can migrate
    /// settings written by an older schema (`GameSettings::migrated`) before using them.
    pub fn load_settings(&self) -> Result<Option<GameSettings>, StorageError> {
        let row: Option<(i64, String)> = self
            .conn
            .query_row("SELECT schema_version, json FROM settings WHERE id = 1", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?;
        let Some((stored_version, json)) = row else {
            return Ok(None);
        };
        let parsed: GameSettings = serde_json::from_str(&json)?;
        let effective = parsed.schema_version.max(stored_version.max(0) as u32);
        if effective > SETTINGS_SCHEMA_VERSION {
            return Err(StorageError::UnsupportedSettingsVersion {
                found: effective,
                supported: SETTINGS_SCHEMA_VERSION,
            });
        }
        let mut loaded = parsed.sanitized();
        loaded.schema_version = effective;
        Ok(Some(loaded))
    }

    // --- Event history -------------------------------------------------------------------------

    /// Appends event-log entries to the persistent history (own transaction). Returns the number
    /// of appended rows.
    pub fn append_events(&mut self, events: &[EventLogEntry]) -> Result<usize, StorageError> {
        if events.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.transaction()?;
        insert_events(&tx, events)?;
        tx.commit()?;
        Ok(events.len())
    }

    /// Loads the newest `limit` events in chronological order (oldest first). `limit == 0` → empty.
    pub fn load_events(&self, limit: usize) -> Result<Vec<EventLogEntry>, StorageError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT log_seq, time, kind, character, message, data_json
             FROM events ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.min(i64::MAX as usize) as i64], |row| {
            Ok(EventLogEntry {
                seq: row.get::<_, i64>(0)?.max(0) as u64,
                time: row.get(1)?,
                kind: row.get(2)?,
                character: row.get(3)?,
                message: row.get(4)?,
                data_json: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out.reverse();
        Ok(out)
    }

    /// Loads the newest events recorded at or after `since_time` (chronological, oldest first).
    pub fn load_events_since(&self, since_time: f64, limit: usize) -> Result<Vec<EventLogEntry>, StorageError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT log_seq, time, kind, character, message, data_json
             FROM events WHERE time >= ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![since_time, limit.min(i64::MAX as usize) as i64], |row| {
            Ok(EventLogEntry {
                seq: row.get::<_, i64>(0)?.max(0) as u64,
                time: row.get(1)?,
                kind: row.get(2)?,
                character: row.get(3)?,
                message: row.get(4)?,
                data_json: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out.reverse();
        Ok(out)
    }

    /// Total number of stored events.
    pub fn event_count(&self) -> Result<u64, StorageError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))?;
        Ok(count.max(0) as u64)
    }

    /// Keeps only the newest `keep` events and deletes the rest. Returns the number of removed rows.
    pub fn prune_events(&mut self, keep: usize) -> Result<usize, StorageError> {
        let keep = keep.min(i64::MAX as usize) as i64;
        let removed = self.conn.execute(
            "DELETE FROM events WHERE id NOT IN (SELECT id FROM events ORDER BY id DESC LIMIT ?1)",
            params![keep],
        )?;
        Ok(removed)
    }

    /// Deletes the whole event history.
    pub fn clear_events(&mut self) -> Result<usize, StorageError> {
        Ok(self.conn.execute("DELETE FROM events", [])?)
    }

    /// Runs `PRAGMA integrity_check` and returns `true` when SQLite reports `ok`.
    pub fn integrity_ok(&self) -> Result<bool, StorageError> {
        let result: String = self
            .conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        Ok(result.eq_ignore_ascii_case("ok"))
    }

    /// Latest snapshot format version this build writes.
    pub fn supported_save_format() -> u32 {
        SAVE_FORMAT_VERSION
    }
}

fn insert_events(conn: &Connection, events: &[EventLogEntry]) -> Result<(), StorageError> {
    if events.is_empty() {
        return Ok(());
    }
    let mut stmt = conn.prepare_cached(
        "INSERT INTO events (log_seq, time, kind, character, message, data_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for ev in events {
        let seq = ev.seq.min(i64::MAX as u64) as i64;
        stmt.execute(params![
            seq,
            ev.time,
            ev.kind,
            ev.character,
            ev.message,
            ev.data_json
        ])?;
    }
    Ok(())
}
