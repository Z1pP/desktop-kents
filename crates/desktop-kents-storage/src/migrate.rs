//! Migrations of the stored world-snapshot JSON payload.
//!
//! The SQLite schema version ([`crate::migrations`]) and the snapshot payload format version
//! ([`desktop_kents_core::save::SAVE_FORMAT_VERSION`]) are independent: a snapshot written by an
//! older build can be upgraded here even when the database schema did not change.

use crate::StorageError;
use desktop_kents_core::save::{SaveError, WorldSave, SAVE_FORMAT_VERSION};
use serde_json::{json, Map, Value};

/// Version assumed for snapshots that predate the `format_version` field.
pub const LEGACY_SAVE_VERSION: u32 = 0;

/// Result of upgrading a stored snapshot payload to the current format.
#[derive(Clone, Debug)]
pub struct MigratedSave {
    pub save: WorldSave,
    /// Version the payload declared (0 for pre-versioned snapshots).
    pub from_version: u32,
    /// Version after migration (always the current [`SAVE_FORMAT_VERSION`] on success).
    pub to_version: u32,
}

/// Parses a JSON snapshot payload, applies snapshot-format migrations in order, validates the
/// result and returns the typed [`WorldSave`].
pub fn migrate_save_payload(payload: &str) -> Result<MigratedSave, StorageError> {
    let mut value: Value = serde_json::from_str(payload)
        .map_err(|e| StorageError::CorruptSnapshot(format!("invalid JSON: {e}")))?;
    let obj = value
        .as_object_mut()
        .ok_or_else(|| StorageError::CorruptSnapshot("snapshot root must be a JSON object".into()))?;

    let from_version = match obj.get("format_version") {
        None | Some(Value::Null) => LEGACY_SAVE_VERSION,
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| {
                StorageError::CorruptSnapshot("format_version must be a non-negative integer".into())
            })?,
    };

    if from_version > SAVE_FORMAT_VERSION {
        return Err(StorageError::Save(SaveError::UnsupportedVersion {
            found: from_version,
            supported: SAVE_FORMAT_VERSION,
        }));
    }

    let mut version = from_version;
    while version < SAVE_FORMAT_VERSION {
        match version {
            0 => migrate_v0_to_v1(obj)?,
            1 => migrate_v1_to_v2(obj)?,
            2 => migrate_v2_to_v3(obj)?,
            other => {
                return Err(StorageError::InvalidData(format!(
                    "no snapshot migration registered from format version {other}"
                )));
            }
        }
        version += 1;
    }

    let save: WorldSave = serde_json::from_value(value)
        .map_err(|e| StorageError::CorruptSnapshot(format!("snapshot schema mismatch: {e}")))?;
    save.validate()?;
    Ok(MigratedSave {
        save,
        from_version,
        to_version: version,
    })
}

/// v0 (pre-versioned prototype snapshots): no `format_version`, no `saved_at_unix`, possibly no
/// `world_time` or empty collections. The gameplay structure of characters/items/timers is already
/// the v1 structure, so the upgrade only fills in the metadata and missing collections.
fn migrate_v0_to_v1(obj: &mut Map<String, Value>) -> Result<(), StorageError> {
    if let Some(existing) = obj.get("format_version") {
        if !existing.is_null() {
            return Err(StorageError::CorruptSnapshot(
                "v0 snapshot unexpectedly declares a format_version".into(),
            ));
        }
    }
    obj.insert("format_version".into(), json!(1));
    if !obj.contains_key("saved_at_unix") || obj["saved_at_unix"].is_null() {
        obj.insert("saved_at_unix".into(), json!(0));
    }
    if !obj.contains_key("world_time") || obj["world_time"].is_null() {
        obj.insert("world_time".into(), json!(0.0));
    }
    for key in ["characters", "items", "timers"] {
        if !obj.contains_key(key) || obj[key].is_null() {
            obj.insert(key.into(), json!([]));
        }
    }
    Ok(())
}

/// v1 → v2: snapshot format v2 adds optional personal-profile fields (`personality`, `mood`,
/// `relationship`, `memories`, `habits`, `social`) to every character. The fields are lenient
/// and optional, so v1 saves simply upgrade their version and keep working with pack defaults
/// until the next save writes the profile. Any accidentally pre-existing null/absent fields are
/// left untouched (serde defaults handle them).
fn migrate_v1_to_v2(obj: &mut Map<String, Value>) -> Result<(), StorageError> {
    match obj.get("format_version") {
        Some(v) if v.as_u64() == Some(1) => {}
        _ => {
            return Err(StorageError::CorruptSnapshot(
                "v1 snapshot does not declare format_version 1".into(),
            ));
        }
    }
    obj.insert("format_version".into(), json!(2));
    Ok(())
}

/// v2 → v3: adds the optional aggregated Environment Awareness history (`environment`) at the
/// snapshot root. Absent/null means an empty aggregate; live windows/titles/input are never saved.
fn migrate_v2_to_v3(obj: &mut Map<String, Value>) -> Result<(), StorageError> {
    match obj.get("format_version") {
        Some(v) if v.as_u64() == Some(2) => {}
        _ => {
            return Err(StorageError::CorruptSnapshot(
                "v2 snapshot does not declare format_version 2".into(),
            ));
        }
    }
    obj.insert("format_version".into(), json!(3));
    if !obj.contains_key("environment") || obj["environment"].is_null() {
        obj.insert("environment".into(), Value::Null);
    }
    Ok(())
}
