//! Versioned SQLite schema migrations for the storage database.
//!
//! The database keeps its schema version in `PRAGMA user_version`. Every migration is applied
//! exactly once, inside its own transaction, in ascending version order. A database created by a
//! newer build (user_version > [`LATEST_SCHEMA_VERSION`]) is rejected instead of being modified.

use crate::StorageError;
use rusqlite::Connection;

/// One ordered schema migration.
#[derive(Clone, Copy, Debug)]
pub struct Migration {
    pub version: u32,
    pub description: &'static str,
    pub sql: &'static str,
}

/// Schema version produced by the latest migration in [`MIGRATIONS`].
pub const LATEST_SCHEMA_VERSION: u32 = 2;

/// All schema migrations, in ascending version order with no gaps.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        description: "initial schema: saves, events, settings, session",
        sql: r#"
            CREATE TABLE saves (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                format_version INTEGER NOT NULL,
                saved_at_unix INTEGER NOT NULL,
                world_time REAL NOT NULL,
                kind TEXT NOT NULL,
                payload TEXT NOT NULL
            );

            CREATE TABLE events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                log_seq INTEGER NOT NULL,
                time REAL NOT NULL,
                kind TEXT NOT NULL,
                character TEXT,
                message TEXT NOT NULL,
                data_json TEXT NOT NULL DEFAULT '{}'
            );

            CREATE TABLE settings (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                schema_version INTEGER NOT NULL,
                json TEXT NOT NULL
            );

            CREATE TABLE session (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                running INTEGER NOT NULL DEFAULT 0,
                session_started_at INTEGER NOT NULL DEFAULT 0,
                heartbeat_at INTEGER NOT NULL DEFAULT 0,
                clean_shutdown INTEGER NOT NULL DEFAULT 0
            );
        "#,
    },
    Migration {
        version: 2,
        description: "previous-snapshot backup columns and event history indexes",
        sql: r#"
            ALTER TABLE saves ADD COLUMN prev_payload TEXT;
            ALTER TABLE saves ADD COLUMN prev_saved_at_unix INTEGER;
            ALTER TABLE saves ADD COLUMN prev_world_time REAL;
            ALTER TABLE saves ADD COLUMN prev_format_version INTEGER;
            ALTER TABLE saves ADD COLUMN prev_kind TEXT;

            CREATE INDEX idx_events_kind ON events(kind);
            CREATE INDEX idx_events_time ON events(time);
        "#,
    },
];

/// Reads the current schema version stored in `PRAGMA user_version`.
pub fn schema_version(conn: &Connection) -> Result<u32, StorageError> {
    let v: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    Ok(v.max(0) as u32)
}

/// Applies all pending migrations and returns the resulting schema version.
pub fn apply_migrations(conn: &mut Connection) -> Result<u32, StorageError> {
    let mut current = schema_version(conn)?;
    if current > LATEST_SCHEMA_VERSION {
        return Err(StorageError::SchemaTooNew {
            found: current,
            supported: LATEST_SCHEMA_VERSION,
        });
    }
    for migration in MIGRATIONS {
        if migration.version <= current {
            continue;
        }
        if migration.version != current + 1 {
            return Err(StorageError::InvalidData(format!(
                "migration gap: database is at version {current}, next migration is {}",
                migration.version
            )));
        }
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql)?;
        tx.pragma_update(None, "user_version", migration.version as i64)?;
        tx.commit()?;
        current = migration.version;
        tracing::debug!(
            version = migration.version,
            "applied storage migration: {}",
            migration.description
        );
    }
    Ok(current)
}
