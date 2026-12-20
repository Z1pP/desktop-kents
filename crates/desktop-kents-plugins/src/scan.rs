//! Discovery and registration of external data-only character packs from the `plugins/` folder.
//!
//! Every sub-directory of the plugins folder is a candidate pack. A broken pack never prevents
//! other packs (or the built-in character) from loading: each failure is collected in
//! [`ExternalPackScan::failed`] with its directory and a localized-ready error, and the scan
//! continues with the remaining packs.

use crate::limits::PackLimits;
use crate::loader::{PluginError, load_pack_from_dir};
use desktop_kents_core::characters::{CharacterPack, CharacterRegistry};
use serde::Deserialize;
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// A pack that passed validation and was loaded into memory together with its source directory.
#[derive(Clone, Debug)]
pub struct LoadedPack {
    pub dir: PathBuf,
    pub pack: CharacterPack,
}

/// A pack that could not be loaded or registered.
#[derive(Debug)]
pub struct PackFailure {
    /// Directory the pack was read from (or the candidate path that was rejected).
    pub dir: PathBuf,
    /// Pack id when the manifest could be parsed far enough to tell.
    pub pack_id: Option<String>,
    pub error: PluginError,
}

/// Result of scanning the plugins directory.
#[derive(Debug, Default)]
pub struct ExternalPackScan {
    pub plugins_dir: PathBuf,
    /// Packs that passed every check. After [`apply_external_packs`] only registered packs remain.
    pub loaded: Vec<LoadedPack>,
    /// Ids skipped because the user disabled them in `plugins.json`.
    pub disabled: Vec<String>,
    /// Packs rejected by validation; the application keeps running without them.
    pub failed: Vec<PackFailure>,
}

impl ExternalPackScan {
    pub fn loaded_ids(&self) -> Vec<String> {
        self.loaded
            .iter()
            .map(|p| p.pack.manifest.id.clone())
            .collect()
    }

    pub fn pack(&self, id: &str) -> Option<&CharacterPack> {
        self.loaded
            .iter()
            .find(|p| p.pack.manifest.id == id)
            .map(|p| &p.pack)
    }

    /// True when nothing was loaded, nothing failed and nothing was disabled.
    pub fn is_empty(&self) -> bool {
        self.loaded.is_empty() && self.disabled.is_empty() && self.failed.is_empty()
    }
}

/// Reads just enough of `manifest.json` to learn the pack id (used to honour `plugins.json`
/// before doing any heavy work). A missing or unparsable manifest returns `Ok(None)`; the full
/// loader will then report the exact problem.
fn peek_manifest_id(dir: &Path, limits: &PackLimits) -> Result<Option<String>, PluginError> {
    let path = dir.join("manifest.json");
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    if meta.file_type().is_symlink() {
        return Err(PluginError::UnsafePath {
            path: "manifest.json".into(),
            reason: "symbolic links are not allowed inside a pack".into(),
        });
    }
    if !meta.is_file() {
        return Ok(None);
    }
    if meta.len() > limits.max_manifest_bytes {
        return Err(PluginError::LimitExceeded {
            what: format!(
                "manifest.json is {} bytes (limit {} bytes)",
                meta.len(),
                limits.max_manifest_bytes
            ),
        });
    }
    #[derive(Deserialize)]
    struct IdOnly {
        id: String,
    }
    let bytes = fs::read(&path)?;
    Ok(serde_json::from_slice::<IdOnly>(&bytes)
        .ok()
        .map(|m| m.id))
}

/// Scans `plugins_dir` without touching `registry`.
///
/// * `disabled` — ids from `plugins.json` that must be skipped (reported in `disabled`);
/// * `known_pack_ids` — ids already registered elsewhere (built-ins and earlier packs);
/// * packs whose id is duplicated or whose `dependencies` cannot be satisfied are reported in
///   `failed`, as are all packs that violate the data-only rules or limits.
///
/// A missing plugins directory is not an error: the scan is simply empty.
pub fn scan_external_packs(
    plugins_dir: &Path,
    disabled: &BTreeSet<String>,
    limits: &PackLimits,
    known_pack_ids: &[String],
) -> ExternalPackScan {
    let mut scan = ExternalPackScan {
        plugins_dir: plugins_dir.to_path_buf(),
        ..ExternalPackScan::default()
    };

    let entries = match fs::read_dir(plugins_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return scan,
        Err(err) => {
            scan.failed.push(PackFailure {
                dir: plugins_dir.to_path_buf(),
                pack_id: None,
                error: PluginError::Io(err),
            });
            return scan;
        }
    };
    let mut entries: Vec<fs::DirEntry> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());

    let known: HashSet<&str> = known_pack_ids.iter().map(String::as_str).collect();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut pending: Vec<LoadedPack> = Vec::new();

    for entry in entries {
        let dir = entry.path();
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(err) => {
                scan.failed.push(PackFailure {
                    dir,
                    pack_id: None,
                    error: PluginError::Io(err),
                });
                continue;
            }
        };
        if file_type.is_symlink() {
            scan.failed.push(PackFailure {
                dir: dir.clone(),
                pack_id: None,
                error: PluginError::UnsafePath {
                    path: dir.display().to_string(),
                    reason: "pack directory must not be a symbolic link".into(),
                },
            });
            continue;
        }
        if !file_type.is_dir() {
            // Loose files (README, archives) in plugins/ are not packs and are ignored.
            continue;
        }

        // Honour plugins.json before loading anything heavy.
        let peeked = match peek_manifest_id(&dir, limits) {
            Ok(id) => id,
            Err(error) => {
                scan.failed.push(PackFailure {
                    dir,
                    pack_id: None,
                    error,
                });
                continue;
            }
        };
        if let Some(id) = &peeked {
            if disabled.contains(id) {
                scan.disabled.push(id.clone());
                continue;
            }
        }

        match load_pack_from_dir(&dir, limits) {
            Ok(pack) => {
                let id = pack.manifest.id.clone();
                if known.contains(id.as_str()) {
                    scan.failed.push(PackFailure {
                        dir,
                        pack_id: Some(id.clone()),
                        error: PluginError::DuplicateId(id),
                    });
                } else if !seen_ids.insert(id.clone()) {
                    scan.failed.push(PackFailure {
                        dir,
                        pack_id: Some(id.clone()),
                        error: PluginError::DuplicateId(id),
                    });
                } else {
                    pending.push(LoadedPack { dir, pack });
                }
            }
            Err(error) => scan.failed.push(PackFailure {
                dir,
                pack_id: peeked,
                error,
            }),
        }
    }

    // Dependency check to a fixpoint: a pack whose dependency failed is itself rejected.
    loop {
        let present: HashSet<String> = pending
            .iter()
            .map(|p| p.pack.manifest.id.clone())
            .collect();
        let mut keep = Vec::with_capacity(pending.len());
        let mut changed = false;
        for lp in pending {
            let own = lp.pack.manifest.id.clone();
            let mut problem: Option<PluginError> = None;
            for dep in &lp.pack.manifest.dependencies {
                if dep == &own {
                    problem = Some(PluginError::SelfDependency {
                        pack_id: own.clone(),
                    });
                    break;
                }
                if !known.contains(dep.as_str()) && !present.contains(dep) {
                    problem = Some(PluginError::UnknownDependency {
                        pack_id: own.clone(),
                        dependency: dep.clone(),
                    });
                    break;
                }
            }
            match problem {
                Some(error) => {
                    changed = true;
                    scan.failed.push(PackFailure {
                        dir: lp.dir,
                        pack_id: Some(own),
                        error,
                    });
                }
                None => keep.push(lp),
            }
        }
        pending = keep;
        if !changed {
            break;
        }
    }

    scan.loaded = pending;
    scan
}

/// Scans the plugins directory and registers every valid pack in `registry`.
///
/// Registration errors (for example an item id already taken by another pack) are reported in
/// `failed`; the registry is left unchanged for the packs that failed.
pub fn apply_external_packs(
    registry: &mut CharacterRegistry,
    plugins_dir: &Path,
    disabled: &BTreeSet<String>,
    limits: &PackLimits,
) -> ExternalPackScan {
    let known = registry.pack_ids();
    let mut scan = scan_external_packs(plugins_dir, disabled, limits, &known);
    let mut registered = Vec::new();
    for lp in scan.loaded.drain(..) {
        let dir = lp.dir;
        let pack_id = lp.pack.manifest.id.clone();
        match registry.register_pack(lp.pack) {
            Ok(()) => {
                if let Some(pack) = registry.pack(&pack_id) {
                    registered.push(LoadedPack {
                        dir,
                        pack: pack.clone(),
                    });
                }
            }
            Err(err) => scan.failed.push(PackFailure {
                dir,
                pack_id: Some(pack_id),
                error: err.into(),
            }),
        }
    }
    scan.loaded = registered;
    scan
}
