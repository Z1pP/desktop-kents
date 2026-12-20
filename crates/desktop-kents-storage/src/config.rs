//! JSON configuration files with crash-safe atomic writes.
//!
//! Two user-editable JSON files live next to the SQLite database:
//!
//! * `settings.json` — mirror/import of [`GameSettings`] (the database is the primary copy, the
//!   file lets users inspect or reset settings by hand);
//! * `plugins.json` — which external character packs are disabled.
//!
//! Writes go to a temporary file, are flushed to disk and then atomically renamed over the target.
//! Corrupt files are reported as errors and can be quarantined (renamed to `*.corrupt-<unix>`)
//! so the application can continue with defaults without destroying the user's data.

use crate::StorageError;
use desktop_kents_core::settings::{GameSettings, SETTINGS_SCHEMA_VERSION};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Paths of the files in the application data directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoragePaths {
    data_dir: PathBuf,
}

/// Name of the SQLite database file.
pub const DB_FILE_NAME: &str = "desktop-kents.sqlite3";
/// Name of the JSON settings mirror.
pub const SETTINGS_FILE_NAME: &str = "settings.json";
/// Name of the external-pack configuration file.
pub const PLUGINS_FILE_NAME: &str = "plugins.json";
/// Environment variable overriding the data directory (portable installs, tests, demos).
pub const DATA_DIR_ENV: &str = "DESKTOP_KENTS_DATA_DIR";

impl StoragePaths {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    /// Resolves the data directory: explicit override first, then `DESKTOP_KENTS_DATA_DIR`,
    /// then the platform's per-user local application data directory, then a temp fallback.
    pub fn resolve(override_dir: Option<&Path>) -> Self {
        if let Some(dir) = override_dir {
            if !dir.as_os_str().is_empty() {
                return Self::new(dir);
            }
        }
        if let Ok(env_dir) = std::env::var(DATA_DIR_ENV) {
            let trimmed = env_dir.trim();
            if !trimmed.is_empty() {
                return Self::new(trimmed);
            }
        }
        if let Some(project) = directories::ProjectDirs::from("io", "DesktopKents", "DesktopKents") {
            return Self::new(project.data_local_dir());
        }
        Self::new(std::env::temp_dir().join("desktop-kents"))
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join(DB_FILE_NAME)
    }

    pub fn settings_file(&self) -> PathBuf {
        self.data_dir.join(SETTINGS_FILE_NAME)
    }

    pub fn plugins_file(&self) -> PathBuf {
        self.data_dir.join(PLUGINS_FILE_NAME)
    }

    /// Ensures the data directory exists.
    pub fn ensure_dir(&self) -> Result<(), StorageError> {
        fs::create_dir_all(&self.data_dir)?;
        Ok(())
    }
}

/// User configuration for external character packs (`plugins.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginsConfig {
    /// Pack ids the user has disabled (never loaded even when present on disk).
    pub disabled: BTreeSet<String>,
}

impl PluginsConfig {
    pub fn is_enabled(&self, pack_id: &str) -> bool {
        !self.disabled.contains(pack_id)
    }

    pub fn set_enabled(&mut self, pack_id: &str, enabled: bool) {
        if enabled {
            self.disabled.remove(pack_id);
        } else {
            self.disabled.insert(pack_id.to_string());
        }
    }
}

/// Builds the temporary sibling path used for atomic writes.
fn tmp_path_for(path: &Path) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Serialises `value` as pretty JSON and atomically replaces `path` (write temp, fsync, rename).
pub fn write_json_atomic<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), StorageError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    let tmp = tmp_path_for(path);
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

/// Reads and parses a JSON file. Returns `Ok(None)` when the file does not exist.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, StorageError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    Ok(Some(serde_json::from_str(&text)?))
}

/// Renames an unreadable file to `<name>.corrupt-<unix>` (adding a counter on collisions) so the
/// application can continue with defaults while the user's original file is preserved.
pub fn quarantine_file(path: &Path) -> Result<Option<PathBuf>, StorageError> {
    if !path.exists() {
        return Ok(None);
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut candidate = {
        let mut name: OsString = path.as_os_str().to_os_string();
        name.push(format!(".corrupt-{stamp}"));
        PathBuf::from(name)
    };
    let mut n = 1u32;
    while candidate.exists() {
        let mut name: OsString = path.as_os_str().to_os_string();
        name.push(format!(".corrupt-{stamp}-{n}"));
        candidate = PathBuf::from(name);
        n += 1;
    }
    fs::rename(path, &candidate)?;
    Ok(Some(candidate))
}

/// Loads `settings.json` (if present) and rejects future schema versions.
///
/// The stored values and `schema_version` are returned as written, so the caller can migrate
/// settings from older schemas (`GameSettings::migrated`) before sanitising them.
pub fn load_settings_file(path: &Path) -> Result<Option<GameSettings>, StorageError> {
    let Some(parsed) = read_json::<GameSettings>(path)? else {
        return Ok(None);
    };
    if parsed.schema_version > SETTINGS_SCHEMA_VERSION {
        return Err(StorageError::UnsupportedSettingsVersion {
            found: parsed.schema_version,
            supported: SETTINGS_SCHEMA_VERSION,
        });
    }
    Ok(Some(parsed))
}

/// Saves sanitised settings to `settings.json` using an atomic write.
pub fn save_settings_file(path: &Path, settings: &GameSettings) -> Result<(), StorageError> {
    write_json_atomic(path, &settings.clone().sanitized())
}

/// Loads `plugins.json`; a missing file is an empty (all-enabled) configuration.
pub fn load_plugins_config(path: &Path) -> Result<PluginsConfig, StorageError> {
    Ok(read_json::<PluginsConfig>(path)?.unwrap_or_default())
}

/// Saves `plugins.json` using an atomic write.
pub fn save_plugins_config(path: &Path, config: &PluginsConfig) -> Result<(), StorageError> {
    write_json_atomic(path, config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_config_toggle() {
        let mut cfg = PluginsConfig::default();
        assert!(cfg.is_enabled("p"));
        cfg.set_enabled("p", false);
        assert!(!cfg.is_enabled("p"));
        cfg.set_enabled("p", true);
        assert!(cfg.is_enabled("p"));
    }

    #[test]
    fn atomic_write_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!(
            "desktop-kents-config-unit-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        let path = dir.join("nested").join("x.json");
        let cfg = PluginsConfig {
            disabled: ["beta".to_string()].into_iter().collect(),
        };
        save_plugins_config(&path, &cfg).unwrap();
        assert!(!tmp_path_for(&path).exists());
        assert_eq!(load_plugins_config(&path).unwrap(), cfg);
        let _ = fs::remove_dir_all(&dir);
    }
}
