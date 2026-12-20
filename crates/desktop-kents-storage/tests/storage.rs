//! Integration tests for the SQLite storage layer: migrations, snapshots, backups, event history,
//! settings, crash recovery and JSON config files.

use desktop_kents_core::components::CharacterBrain;
use desktop_kents_core::needs::Needs;
use desktop_kents_core::save::{CharacterSave, SaveError, WorldSave, SAVE_FORMAT_VERSION};
use desktop_kents_core::settings::{BreakFrequency, GameSettings, SETTINGS_SCHEMA_VERSION};
use desktop_kents_core::EventLogEntry;
use desktop_kents_storage::*;
use rusqlite::params;
use std::path::PathBuf;

fn sample_save(name: &str, world_time: f64, saved_at: u64) -> WorldSave {
    let mut save = WorldSave::new(world_time, saved_at);
    let mut needs = Needs::default();
    needs.set("satiety", 55.5);
    needs.set("irritation", 12.0);
    let mut brain = CharacterBrain::default();
    brain.since_interaction = 3.5;
    brain.last_phrase = Some("Привет".into());
    save.characters.push(CharacterSave {
        instance_id: format!("kent-{name}"),
        pack_id: "drunk-kent".into(),
        x: 640.0,
        y: 1028.0,
        facing: Default::default(),
        needs,
        brain,
        ..Default::default()
    });
    save
}

fn event(seq: u64, time: f64, kind: &str) -> EventLogEntry {
    EventLogEntry {
        seq,
        time,
        kind: kind.into(),
        character: Some("kent-a".into()),
        message: format!("{kind} happened"),
        data_json: format!(r#"{{"seq":{seq}}}"#),
    }
}

fn temp_db() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join(DB_FILE_NAME);
    (dir, path)
}

// --- Migrations ---------------------------------------------------------------------------------

#[test]
fn fresh_database_runs_all_migrations_and_reopen_is_idempotent() {
    let (_dir, path) = temp_db();
    let st = Storage::open(&path).unwrap();
    assert_eq!(st.db_schema_version(), LATEST_SCHEMA_VERSION);
    assert_eq!(schema_version(st.connection()).unwrap(), LATEST_SCHEMA_VERSION);
    assert!(st.integrity_ok().unwrap());

    // All tables created by the migration chain exist.
    for table in ["saves", "events", "settings", "session"] {
        let n: i64 = st
            .connection()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                params![table],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "table {table} must exist");
    }
    // Columns added by migration v2 exist.
    let columns: Vec<String> = {
        let mut stmt = st.connection().prepare("PRAGMA table_info(saves)").unwrap();
        stmt.query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    };
    for col in ["prev_payload", "prev_saved_at_unix", "prev_kind", "payload", "kind"] {
        assert!(columns.iter().any(|c| c == col), "missing column {col}: {columns:?}");
    }
    let _ = st.connection().execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    drop(st);

    // Reopening the same file does not re-run migrations or lose data.
    let mut st2 = Storage::open(&path).unwrap();
    assert_eq!(st2.db_schema_version(), LATEST_SCHEMA_VERSION);
    st2.save_settings(&GameSettings::default()).unwrap();
    assert_eq!(st2.load_settings().unwrap(), Some(GameSettings::default()));
}

#[test]
fn migration_from_v1_database_applies_only_the_newer_step() {
    let (_dir, path) = temp_db();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(MIGRATIONS[0].sql).unwrap();
        conn.pragma_update(None, "user_version", 1i64).unwrap();
    }
    let mut st = Storage::open(&path).unwrap();
    assert_eq!(st.db_schema_version(), 2);
    // The v1 database is fully usable and the v2 columns work.
    let save = sample_save("a", 5.0, 1_700_000_000);
    st.autosave(&save, &[]).unwrap();
    st.autosave(&save, &[]).unwrap();
    let prev: Option<String> = st
        .connection()
        .query_row("SELECT prev_payload FROM saves WHERE id = 1", [], |r| r.get(0))
        .unwrap();
    assert!(prev.is_some(), "v2 backup column populated after migration");
}

#[test]
fn database_from_a_newer_build_is_rejected_without_modification() {
    let (_dir, path) = temp_db();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(MIGRATIONS[0].sql).unwrap();
        conn.pragma_update(None, "user_version", (LATEST_SCHEMA_VERSION + 1) as i64)
            .unwrap();
    }
    let err = Storage::open(&path).err().expect("must reject newer schema");
    assert!(
        matches!(
            err,
            StorageError::SchemaTooNew { found, supported }
                if found == LATEST_SCHEMA_VERSION + 1 && supported == LATEST_SCHEMA_VERSION
        ),
        "unexpected error: {err}"
    );
    // Untouched: still reports the future version.
    let conn = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(schema_version(&conn).unwrap(), LATEST_SCHEMA_VERSION + 1);
}

// --- Snapshots, backup fallback and transactions ------------------------------------------------

#[test]
fn save_and_load_latest_world_with_previous_snapshot_fallback() {
    let mut st = Storage::open_in_memory().unwrap();
    assert!(!st.has_world().unwrap());
    assert!(st.load_latest_world().unwrap().is_none());

    let a = sample_save("a", 10.5, 1_700_000_100);
    let b = sample_save("b", 22.25, 1_700_000_200);
    st.save_world(&a, SaveKind::Autosave, &[event(1, 1.0, "spawn"), event(2, 2.0, "drink")])
        .unwrap();
    assert!(st.has_world().unwrap());
    assert_eq!(st.event_count().unwrap(), 2);

    let loaded = st.load_latest_world().unwrap().expect("snapshot A");
    assert_eq!(loaded.save, a);
    assert_eq!(loaded.kind, SaveKind::Autosave);
    assert_eq!(loaded.stored_at_unix, 1_700_000_100);
    assert!(!loaded.from_backup);
    assert_eq!(loaded.migrated_from_version, SAVE_FORMAT_VERSION);

    // Second save shifts A into the backup and appends its events in the same transaction.
    st.save_world(&b, SaveKind::Exit, &[event(3, 3.0, "exit")]).unwrap();
    let loaded = st.load_latest_world().unwrap().expect("snapshot B");
    assert_eq!(loaded.save, b);
    assert_eq!(loaded.kind, SaveKind::Exit);
    assert!(!loaded.from_backup);
    assert_eq!(st.event_count().unwrap(), 3);

    // Corrupt the newest payload: the loader transparently restores the previous snapshot.
    st.connection()
        .execute("UPDATE saves SET payload = '{not valid json' WHERE id = 1", [])
        .unwrap();
    let recovered = st.load_latest_world().unwrap().expect("backup recovered");
    assert_eq!(recovered.save, a);
    assert_eq!(recovered.kind, SaveKind::Autosave);
    assert_eq!(recovered.stored_at_unix, 1_700_000_100);
    assert!(recovered.from_backup);

    // If the backup is corrupt as well, loading fails and reports corruption.
    st.connection()
        .execute("UPDATE saves SET prev_payload = 'garbage' WHERE id = 1", [])
        .unwrap();
    let err = st.load_latest_world().unwrap_err();
    assert!(matches!(err, StorageError::CorruptSnapshot(_)), "got {err}");

    // A valid newer save repairs the row (new backup = still-corrupt payload is replaced by the
    // new "previous" = corrupt current; saving twice leaves a valid backup again).
    st.save_world(&a, SaveKind::Manual, &[]).unwrap();
    st.save_world(&b, SaveKind::Manual, &[]).unwrap();
    let loaded = st.load_latest_world().unwrap().unwrap();
    assert_eq!(loaded.save, b);
    assert!(!loaded.from_backup);

    st.clear_world().unwrap();
    assert!(!st.has_world().unwrap());
    assert!(st.load_latest_world().unwrap().is_none());
}

#[test]
fn invalid_save_is_rejected_and_nothing_is_written() {
    let mut st = Storage::open_in_memory().unwrap();
    let valid = sample_save("a", 1.0, 1_700_000_000);
    let mut invalid = valid.clone();
    invalid.characters.push(invalid.characters[0].clone()); // duplicate instance_id
    let err = st
        .save_world(&invalid, SaveKind::Autosave, &[event(1, 1.0, "should_not_persist")])
        .unwrap_err();
    assert!(matches!(err, StorageError::Save(SaveError::Invalid(_))), "got {err}");
    assert!(!st.has_world().unwrap());
    assert_eq!(st.event_count().unwrap(), 0);

    // A valid save still works afterwards.
    st.save_world(&valid, SaveKind::Autosave, &[]).unwrap();
    assert_eq!(st.load_latest_world().unwrap().unwrap().save, valid);
}

#[test]
fn corrupt_without_backup_reports_corruption() {
    let mut st = Storage::open_in_memory().unwrap();
    let save = sample_save("a", 1.0, 1_700_000_000);
    st.save_world(&save, SaveKind::Autosave, &[]).unwrap();
    st.connection()
        .execute("UPDATE saves SET payload = 'not json at all' WHERE id = 1", [])
        .unwrap();
    let err = st.load_latest_world().unwrap_err();
    assert!(matches!(err, StorageError::CorruptSnapshot(_)), "got {err}");

    // Valid JSON that violates the schema/validation is also reported as corrupt.
    st.connection()
        .execute("UPDATE saves SET payload = '{\"format_version\":1}' WHERE id = 1", [])
        .unwrap();
    let err = st.load_latest_world().unwrap_err();
    assert!(matches!(err, StorageError::CorruptSnapshot(_)), "got {err}");
}

// --- Snapshot payload migrations ----------------------------------------------------------------

#[test]
fn legacy_v0_snapshot_payload_is_migrated_to_current_format() {
    let save = sample_save("legacy", 42.0, 1_700_000_500);
    let mut value = serde_json::to_value(&save).unwrap();
    let obj = value.as_object_mut().unwrap();
    obj.remove("format_version");
    obj.remove("saved_at_unix");
    obj.remove("items");
    obj.remove("timers");
    let legacy = serde_json::to_string(&value).unwrap();

    let migrated = migrate_save_payload(&legacy).unwrap();
    assert_eq!(migrated.from_version, LEGACY_SAVE_VERSION);
    assert_eq!(migrated.to_version, SAVE_FORMAT_VERSION);
    assert_eq!(migrated.save.format_version, SAVE_FORMAT_VERSION);
    assert_eq!(migrated.save.saved_at_unix, 0);
    assert_eq!(migrated.save.world_time, 42.0);
    assert!(migrated.save.items.is_empty());
    assert!(migrated.save.timers.is_empty());
    assert_eq!(migrated.save.characters, save.characters);
    migrated.save.validate().unwrap();

    // The same legacy payload stored in the database loads through the migration path.
    let st = Storage::open_in_memory().unwrap();
    st.connection()
        .execute(
            "INSERT INTO saves (id, format_version, saved_at_unix, world_time, kind, payload)
             VALUES (1, 0, 0, 42.0, 'manual', ?1)",
            params![legacy],
        )
        .unwrap();
    let loaded = st.load_latest_world().unwrap().unwrap();
    assert_eq!(loaded.migrated_from_version, 0);
    assert_eq!(loaded.save.characters, save.characters);
    assert_eq!(loaded.kind, SaveKind::Manual);
    assert!(!loaded.from_backup);
}

#[test]
fn v1_snapshot_payload_migrates_to_v2_with_optional_profile_fields() {
    // A real v1 save: format_version = 1 and no personal-profile fields on characters.
    let save = sample_save("v1", 77.0, 1_700_000_600);
    let mut value = serde_json::to_value(&save).unwrap();
    value["format_version"] = serde_json::json!(1);
    for ch in value["characters"].as_array_mut().unwrap() {
        let obj = ch.as_object_mut().unwrap();
        for key in ["personality", "mood", "relationship", "memories", "habits", "social"] {
            assert!(!obj.contains_key(key), "fresh v2 sample should omit empty profile fields");
            obj.remove(key);
        }
    }
    let v1 = value.to_string();
    let migrated = migrate_save_payload(&v1).unwrap();
    assert_eq!(migrated.from_version, 1);
    assert_eq!(migrated.to_version, SAVE_FORMAT_VERSION);
    assert_eq!(migrated.save.format_version, SAVE_FORMAT_VERSION);
    assert_eq!(migrated.save.characters.len(), 1);
    assert_eq!(migrated.save.characters[0].instance_id, "kent-v1");
    let cs = &migrated.save.characters[0];
    assert!(cs.personality.is_none() && cs.mood.is_none() && cs.relationship.is_none());
    assert!(cs.memories.is_none() && cs.habits.is_none() && cs.social.is_none());
    migrated.save.validate().unwrap();

    // Stored v1 row loads through migration; the character itself is preserved.
    let st = Storage::open_in_memory().unwrap();
    st.connection()
        .execute(
            "INSERT INTO saves (id, format_version, saved_at_unix, world_time, kind, payload)
             VALUES (1, 1, 1_700_000_600, 77.0, 'manual', ?1)",
            params![v1],
        )
        .unwrap();
    let loaded = st.load_latest_world().unwrap().unwrap();
    assert_eq!(loaded.migrated_from_version, 1);
    assert_eq!(loaded.save.format_version, SAVE_FORMAT_VERSION);
    assert_eq!(loaded.save.characters[0].instance_id, "kent-v1");
}

#[test]
fn v2_snapshot_payload_migrates_to_v3_with_optional_environment_history() {
    let save = sample_save("v2", 91.0, 1_700_000_800);
    let mut value = serde_json::to_value(&save).unwrap();
    value["format_version"] = serde_json::json!(2);
    assert!(value.as_object_mut().unwrap().remove("environment").is_none());
    let v2 = value.to_string();
    let migrated = migrate_save_payload(&v2).unwrap();
    assert_eq!(migrated.from_version, 2);
    assert_eq!(migrated.to_version, SAVE_FORMAT_VERSION);
    assert_eq!(migrated.save.format_version, SAVE_FORMAT_VERSION);
    assert!(migrated.save.environment.is_none());
    assert_eq!(migrated.save.characters, save.characters);
    migrated.save.validate().unwrap();

    let st = Storage::open_in_memory().unwrap();
    st.connection()
        .execute(
            "INSERT INTO saves (id, format_version, saved_at_unix, world_time, kind, payload)
             VALUES (1, 2, 1_700_000_800, 91.0, 'manual', ?1)",
            params![v2],
        )
        .unwrap();
    let loaded = st.load_latest_world().unwrap().unwrap();
    assert_eq!(loaded.migrated_from_version, 2);
    assert_eq!(loaded.save.format_version, SAVE_FORMAT_VERSION);
    assert_eq!(loaded.save.characters[0].instance_id, "kent-v2");
}

#[test]
fn environment_history_persists_aggregated_only_and_corrupt_values_are_lenient() {
    let mut st = Storage::open_in_memory().unwrap();
    let mut save = sample_save("env", 33.0, 1_700_000_900);
    save.environment = Some(serde_json::json!({
        "category_seconds": {"development": 3600, "gaming": 1200},
        "category_sessions": {"development": 4},
        "context_visits": {"long_session": 1},
        "total_switches": 17,
        "total_events": 42,
        "returned_from_away": 2,
        "comments_spoken": 5,
        "window_interactions": 1
    }));
    st.save_world(&save, SaveKind::Autosave, &[]).unwrap();
    let loaded = st.load_latest_world().unwrap().unwrap();
    assert_eq!(loaded.save, save);
    let env_json = loaded.save.environment.as_ref().unwrap().to_string();
    assert!(!env_json.contains("exe"), "no process names or windows are stored");
    assert!(!env_json.contains("title"));

    // Personal structure is opaque JSON to storage; the engine sanitises corrupt fields.
    let mut weird = save.clone();
    weird.environment = Some(serde_json::json!({"category_seconds": "not-a-map"}));
    st.save_world(&weird, SaveKind::Autosave, &[]).unwrap();
    let loaded = st.load_latest_world().unwrap().unwrap();
    assert_eq!(loaded.save, weird);
}

#[test]
fn profile_fields_survive_storage_roundtrip_and_corrupt_values_stay_lenient() {
    let mut st = Storage::open_in_memory().unwrap();
    let mut save = sample_save("profile", 12.0, 1_700_000_700);
    save.characters[0].personality = Some(serde_json::json!({"base": {"sociability": 75.0}}));
    save.characters[0].mood = Some(serde_json::json!({"emotion": "happy"}));
    save.characters[0].relationship = Some(serde_json::json!({"friendship": 42.0}));
    save.characters[0].memories = Some(serde_json::json!({"short_term": [], "next_id": 1}));
    save.characters[0].habits = Some(serde_json::json!({"habits": []}));
    save.characters[0].social = Some(serde_json::json!({"total_initiatives": 3}));
    st.save_world(&save, SaveKind::Autosave, &[]).unwrap();
    let loaded = st.load_latest_world().unwrap().unwrap();
    assert_eq!(loaded.save, save);

    // Storage treats personal fields as opaque JSON: even nonsensical shapes load (the engine
    // sanitizes each field individually), so a corrupted profile cannot invalidate the world.
    let mut weird = save.clone();
    weird.characters[0].mood = Some(serde_json::json!("broken"));
    weird.characters[0].memories = Some(serde_json::json!({"short_term": "nope"}));
    st.save_world(&weird, SaveKind::Autosave, &[]).unwrap();
    let loaded = st.load_latest_world().unwrap().unwrap();
    assert_eq!(loaded.save, weird);
}

#[test]
fn payload_migration_rejects_future_versions_and_malformed_data() {
    let save = sample_save("x", 1.0, 1);
    let mut value = serde_json::to_value(&save).unwrap();
    value["format_version"] = serde_json::json!(SAVE_FORMAT_VERSION + 5);
    let err = migrate_save_payload(&value.to_string()).unwrap_err();
    assert!(
        matches!(
            err,
            StorageError::Save(SaveError::UnsupportedVersion { found, supported })
                if found == SAVE_FORMAT_VERSION + 5 && supported == SAVE_FORMAT_VERSION
        ),
        "got {err}"
    );

    // Malformed JSON.
    assert!(matches!(
        migrate_save_payload("{oops").unwrap_err(),
        StorageError::CorruptSnapshot(_)
    ));
    // Root must be an object.
    assert!(matches!(
        migrate_save_payload("[1,2,3]").unwrap_err(),
        StorageError::CorruptSnapshot(_)
    ));
    // Invalid format_version type.
    assert!(matches!(
        migrate_save_payload(r#"{"format_version":"one"}"#).unwrap_err(),
        StorageError::CorruptSnapshot(_)
    ));
    // Structurally wrong content (characters is not an array).
    let mut wrong = serde_json::to_value(&save).unwrap();
    wrong["characters"] = serde_json::json!("nope");
    assert!(matches!(
        migrate_save_payload(&wrong.to_string()).unwrap_err(),
        StorageError::CorruptSnapshot(_)
    ));
    // Valid JSON, schema-valid types, but fails semantic validation (negative world_time).
    let mut invalid = serde_json::to_value(&save).unwrap();
    invalid["world_time"] = serde_json::json!(-1.0);
    assert!(matches!(
        migrate_save_payload(&invalid.to_string()).unwrap_err(),
        StorageError::Save(SaveError::Invalid(_))
    ));
}

// --- Event history ------------------------------------------------------------------------------

#[test]
fn event_history_append_query_since_and_prune() {
    let mut st = Storage::open_in_memory().unwrap();
    let events: Vec<EventLogEntry> = (1..=5)
        .map(|i| event(i, i as f64 * 10.0, if i % 2 == 0 { "drink" } else { "spawn" }))
        .collect();
    assert_eq!(st.append_events(&[]).unwrap(), 0);
    assert_eq!(st.append_events(&events[..2]).unwrap(), 2);
    assert_eq!(st.append_events(&events[2..]).unwrap(), 3);
    assert_eq!(st.event_count().unwrap(), 5);

    let last3 = st.load_events(3).unwrap();
    assert_eq!(last3.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![3, 4, 5]);
    assert_eq!(last3[0], events[2]);
    assert!(st.load_events(0).unwrap().is_empty());
    assert_eq!(st.load_events(100).unwrap().len(), 5);

    // Events at or after a world time, still chronological.
    let since = st.load_events_since(30.0, 10).unwrap();
    assert_eq!(since.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![3, 4, 5]);
    let limited = st.load_events_since(0.0, 2).unwrap();
    assert_eq!(limited.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![4, 5]);

    // Prune keeps only the newest N events.
    assert_eq!(st.prune_events(2).unwrap(), 3);
    let remaining = st.load_events(10).unwrap();
    assert_eq!(remaining.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![4, 5]);
    assert_eq!(st.prune_events(10).unwrap(), 0);
    assert_eq!(st.clear_events().unwrap(), 2);
    assert_eq!(st.event_count().unwrap(), 0);

    // Optional character field round-trips as NULL for session-level events.
    let mut no_char = event(99, 100.0, "timer_finished");
    no_char.character = None;
    st.append_events(&[no_char.clone()]).unwrap();
    assert_eq!(st.load_events(1).unwrap(), vec![no_char]);
}

// --- Settings -----------------------------------------------------------------------------------

#[test]
fn settings_roundtrip_sanitisation_and_version_checks() {
    let mut st = Storage::open_in_memory().unwrap();
    assert!(st.load_settings().unwrap().is_none());

    let weird = GameSettings {
        launch_at_startup: true,
        break_frequency: BreakFrequency::Often,
        character_scale: 2.7,
        eco_mode: true,
        sound_enabled: false,
        sound_volume: 4.2,
        auto_break_offers: false,
        ..GameSettings::default()
    };
    st.save_settings(&weird).unwrap();
    let loaded = st.load_settings().unwrap().expect("settings saved");
    assert_eq!(loaded.character_scale, 3.0);
    assert_eq!(loaded.sound_volume, 1.0);
    assert_eq!(loaded.break_frequency, BreakFrequency::Often);
    assert!(loaded.eco_mode);
    assert!(!loaded.sound_enabled);
    assert!(!loaded.auto_break_offers);
    assert!(loaded.launch_at_startup);
    assert_eq!(loaded.schema_version, SETTINGS_SCHEMA_VERSION);

    // The stored JSON mirrors the sanitised values.
    let raw: String = st
        .connection()
        .query_row("SELECT json FROM settings WHERE id = 1", [], |r| r.get(0))
        .unwrap();
    let parsed: GameSettings = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed.character_scale, 3.0);

    // A row whose version is newer than this build is reported, not silently overwritten.
    st.connection()
        .execute("UPDATE settings SET schema_version = 999 WHERE id = 1", [])
        .unwrap();
    assert!(matches!(
        st.load_settings().unwrap_err(),
        StorageError::UnsupportedSettingsVersion { found: 999, supported } if supported == SETTINGS_SCHEMA_VERSION
    ));

    // Same for a payload declaring a future schema_version.
    st.connection()
        .execute(
            "UPDATE settings SET schema_version = 1, json = ?1 WHERE id = 1",
            params![r#"{"schema_version": 77, "character_scale": 1.0}"#],
        )
        .unwrap();
    assert!(matches!(
        st.load_settings().unwrap_err(),
        StorageError::UnsupportedSettingsVersion { found: 77, .. }
    ));

    // Missing fields fall back to defaults and are sanitised.
    st.connection()
        .execute(
            "UPDATE settings SET schema_version = 1, json = ?1 WHERE id = 1",
            params![r#"{"character_scale": 9.5, "sound_volume": -3.0}"#],
        )
        .unwrap();
    let partial = st.load_settings().unwrap().unwrap();
    assert_eq!(partial.character_scale, 3.0);
    assert_eq!(partial.sound_volume, 0.0);
    assert_eq!(partial.break_frequency, BreakFrequency::Normal);
    assert!(partial.sound_enabled);

    // Settings written by an older schema keep their stored schema_version (so the application
    // can migrate them) while their values are still sanitised.
    st.connection()
        .execute(
            "UPDATE settings SET schema_version = 1, json = ?1 WHERE id = 1",
            params![r#"{"schema_version": 1, "character_scale": 2.0, "sound_volume": 7.0}"#],
        )
        .unwrap();
    let legacy = st.load_settings().unwrap().unwrap();
    assert_eq!(legacy.schema_version, 1, "stored schema version preserved for migration");
    assert_eq!(legacy.character_scale, 2.0, "stored scale is not changed by sanitisation");
    assert_eq!(legacy.sound_volume, 1.0, "out-of-range values are still clamped");
}

// --- Crash recovery -----------------------------------------------------------------------------

#[test]
fn session_liveness_detects_crash_and_clean_exit() {
    let (_dir, path) = temp_db();
    let save = sample_save("crash", 7.0, 1_700_000_700);
    {
        let mut st = Storage::open(&path).unwrap();
        let first = st.begin_session(1_000).unwrap();
        assert!(!first.crashed_last_session);
        assert_eq!(first.previous_started_at, 0);
        assert!(!first.previous_clean_shutdown);
        assert_eq!(first.schema_version, LATEST_SCHEMA_VERSION);

        st.heartbeat(1_060).unwrap();
        st.autosave(&save, &[event(1, 1.0, "character_spawned")]).unwrap();
        // Simulated crash: the Storage is dropped without end_session_clean.
    }
    {
        let mut st = Storage::open(&path).unwrap();
        let second = st.begin_session(2_000).unwrap();
        assert!(second.crashed_last_session, "previous session did not end cleanly");
        assert_eq!(second.previous_started_at, 1_000);
        assert_eq!(second.previous_heartbeat_at, 1_060);
        assert!(!second.previous_clean_shutdown);
        // Data written before the crash is intact and loadable.
        let loaded = st.load_latest_world().unwrap().unwrap();
        assert_eq!(loaded.save, save);
        assert_eq!(loaded.kind, SaveKind::Autosave);
        assert_eq!(st.load_events(10).unwrap().len(), 1);

        st.heartbeat(2_030).unwrap();
        assert_eq!(st.session_info().unwrap(), Some((true, 2_000, 2_030, false)));
        st.end_session_clean(2_100).unwrap();
        assert_eq!(st.session_info().unwrap(), Some((false, 2_000, 2_100, true)));
    }
    {
        let mut st = Storage::open(&path).unwrap();
        let third = st.begin_session(3_000).unwrap();
        assert!(!third.crashed_last_session, "clean exit must not be reported as crash");
        assert_eq!(third.previous_started_at, 2_000);
        assert_eq!(third.previous_heartbeat_at, 2_100);
        assert!(third.previous_clean_shutdown);
    }
}

#[test]
fn simulated_crash_keeps_last_autosave_recoverable_with_events() {
    let (_dir, path) = temp_db();
    let a = sample_save("a", 3.0, 1_700_000_300);
    let b = sample_save("b", 8.0, 1_700_000_800);
    {
        let mut st = Storage::open(&path).unwrap();
        st.begin_session(100).unwrap();
        st.autosave(&a, &[event(1, 1.0, "spawn")]).unwrap();
        // The process dies right after the second autosave's transaction committed.
        st.autosave(&b, &[event(2, 2.0, "drink")]).unwrap();
    }
    let mut st = Storage::open(&path).unwrap();
    let start = st.begin_session(1_000).unwrap();
    assert!(start.crashed_last_session);
    let loaded = st.load_latest_world().unwrap().unwrap();
    assert_eq!(loaded.save, b);
    assert_eq!(st.load_events(10).unwrap().len(), 2);
    assert!(st.integrity_ok().unwrap());
}

// --- JSON config files --------------------------------------------------------------------------

#[test]
fn json_settings_and_plugins_files_roundtrip_with_quarantine() {
    let dir = tempfile::tempdir().unwrap();
    let paths = StoragePaths::resolve(Some(&dir.path().join("data")));
    assert_eq!(paths.data_dir(), dir.path().join("data"));
    assert_eq!(paths.settings_file(), dir.path().join("data").join(SETTINGS_FILE_NAME));
    assert_eq!(paths.plugins_file(), dir.path().join("data").join(PLUGINS_FILE_NAME));
    assert_eq!(paths.db_path(), dir.path().join("data").join(DB_FILE_NAME));

    // Missing files: settings → None, plugins → defaults.
    assert!(load_settings_file(&paths.settings_file()).unwrap().is_none());
    assert_eq!(load_plugins_config(&paths.plugins_file()).unwrap(), PluginsConfig::default());

    // settings.json round-trip with sanitisation.
    let settings = GameSettings {
        character_scale: 1.0,
        break_frequency: BreakFrequency::Rare,
        sound_volume: 0.35,
        ..GameSettings::default()
    };
    save_settings_file(&paths.settings_file(), &settings).unwrap();
    assert_eq!(
        load_settings_file(&paths.settings_file()).unwrap(),
        Some(settings.clone().sanitized())
    );
    let raw = std::fs::read_to_string(paths.settings_file()).unwrap();
    let raw_json: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(raw_json["break_frequency"], "rare");
    assert_eq!(raw_json["character_scale"], 1.0);
    // No temp files left behind.
    assert!(!paths.settings_file().with_extension("json.tmp").exists());

    // A file with a future schema_version is rejected.
    let mut future = raw_json.clone();
    future["schema_version"] = serde_json::json!(SETTINGS_SCHEMA_VERSION + 1);
    write_json_atomic(&paths.settings_file(), &future).unwrap();
    assert!(matches!(
        load_settings_file(&paths.settings_file()).unwrap_err(),
        StorageError::UnsupportedSettingsVersion { .. }
    ));

    // Corrupt JSON: error, then quarantine renames the file so the app can continue.
    std::fs::write(paths.settings_file(), "{ definitely not json").unwrap();
    assert!(matches!(
        load_settings_file(&paths.settings_file()).unwrap_err(),
        StorageError::Json(_)
    ));
    let quarantined = quarantine_file(&paths.settings_file()).unwrap().expect("quarantined");
    assert!(!paths.settings_file().exists());
    assert_eq!(std::fs::read_to_string(&quarantined).unwrap(), "{ definitely not json");
    assert!(quarantined.file_name().unwrap().to_string_lossy().contains(".corrupt-"));
    assert!(quarantine_file(&paths.settings_file()).unwrap().is_none());

    // plugins.json round-trip.
    let mut cfg = PluginsConfig::default();
    cfg.set_enabled("cat-pack", false);
    cfg.set_enabled("robot-pack", false);
    cfg.set_enabled("robot-pack", true);
    save_plugins_config(&paths.plugins_file(), &cfg).unwrap();
    let loaded = load_plugins_config(&paths.plugins_file()).unwrap();
    assert!(!loaded.is_enabled("cat-pack"));
    assert!(loaded.is_enabled("robot-pack"));
    assert_eq!(loaded.disabled.len(), 1);

    // Missing plugin file after deletion → empty config again.
    std::fs::remove_file(paths.plugins_file()).unwrap();
    assert_eq!(load_plugins_config(&paths.plugins_file()).unwrap(), PluginsConfig::default());

    // The data directory is created on demand.
    paths.ensure_dir().unwrap();
    assert!(paths.data_dir().is_dir());
}
