//! Loading and validating a single data-only character pack from a directory or an in-memory
//! [`AssetStore`].
//!
//! Loading is strictly read-only: nothing in the pack directory is ever executed, modified or
//! created. A pack that violates the data-only rules (WASM entry, declared permissions, executable
//! files, symlinks), exceeds [`PackLimits`] or contains malformed assets is rejected as a whole.

use crate::limits::PackLimits;
use desktop_kents_core::characters::{
    API_VERSION, AssetStore, CharacterDefinition, CharacterManifest, CharacterPack, PackError,
    validate_definition, validate_manifest,
};
use desktop_kents_core::items::ItemDef;
use serde::Deserialize;
use std::fs;
use std::path::Path;

/// PNG file signature.
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// File extensions that must never appear inside a data-only pack. The loader does not execute
/// pack files anyway; rejecting them keeps packs honest and prevents accidental "double-click"
/// style distribution of executables.
const FORBIDDEN_EXTENSIONS: &[&str] = &[
    "exe", "dll", "so", "dylib", "wasm", "bat", "cmd", "com", "ps1", "psm1", "vbs", "vbe", "js",
    "jse", "mjs", "cjs", "scr", "msi", "jar", "py", "pyc", "pyw", "sh", "bash", "elf", "lnk",
    "reg", "hta", "cpl", "sys", "application", "app", "pif", "wsf", "wsh", "inf",
];

/// Errors produced while loading or registering an external pack.
#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("unsafe path in pack: {path} ({reason})")]
    UnsafePath { path: String, reason: String },
    #[error("forbidden file in data-only pack: {path}")]
    ForbiddenFile { path: String },
    #[error("pack exceeds limit: {what}")]
    LimitExceeded { what: String },
    #[error("pack requires unsupported API version '{0}' (this build supports {1})")]
    ApiIncompatible(String, String),
    #[error(
        "pack '{pack_id}' declares WASM entry '{entry}', but executable modules are disabled in v1; only data-only packs are supported"
    )]
    WasmNotSupported { pack_id: String, entry: String },
    #[error(
        "pack '{pack_id}' requests permissions [{permissions}], but data-only packs must not request any permissions"
    )]
    PermissionsNotAllowed {
        pack_id: String,
        permissions: String,
    },
    #[error("invalid pack: {0}")]
    Invalid(String),
    #[error("pack validation failed: {}", .0.join("; "))]
    Validation(Vec<String>),
    #[error("pack '{pack_id}' has an invalid asset '{asset}': {reason}")]
    InvalidAsset {
        pack_id: String,
        asset: String,
        reason: String,
    },
    #[error("pack '{pack_id}' depends on unknown pack '{dependency}'")]
    UnknownDependency { pack_id: String, dependency: String },
    #[error("pack '{pack_id}' depends on itself")]
    SelfDependency { pack_id: String },
    #[error("pack id '{0}' is already registered")]
    DuplicateId(String),
}

impl PluginError {
    /// Short machine-friendly category used in logs and UI (`io`, `api`, `wasm`, `permissions`,
    /// `limit`, `path`, `forbidden_file`, `asset`, `validation`, `manifest`, `duplicate`,
    /// `dependency`).
    pub fn category(&self) -> &'static str {
        match self {
            PluginError::Io(_) => "io",
            PluginError::UnsafePath { .. } => "path",
            PluginError::ForbiddenFile { .. } => "forbidden_file",
            PluginError::LimitExceeded { .. } => "limit",
            PluginError::ApiIncompatible(_, _) => "api",
            PluginError::WasmNotSupported { .. } => "wasm",
            PluginError::PermissionsNotAllowed { .. } => "permissions",
            PluginError::Invalid(_) => "manifest",
            PluginError::Validation(_) => "validation",
            PluginError::InvalidAsset { .. } => "asset",
            PluginError::UnknownDependency { .. } | PluginError::SelfDependency { .. } => "dependency",
            PluginError::DuplicateId(_) => "duplicate",
        }
    }
}

impl From<PackError> for PluginError {
    fn from(err: PackError) -> Self {
        match err {
            PackError::ApiIncompatible(found, supported) => {
                PluginError::ApiIncompatible(found, supported)
            }
            PackError::DuplicateId(id) => PluginError::DuplicateId(id),
            PackError::Validation(errors) => PluginError::Validation(errors),
            PackError::DuplicateItem(item, pack) => {
                PluginError::Validation(vec![format!("item '{item}' is already registered by pack '{pack}'")])
            }
            PackError::Invalid(msg) => PluginError::Invalid(msg),
        }
    }
}

/// Item file format (`config/items.json`), the same format the built-in pack uses.
#[derive(Deserialize)]
struct ItemsFile {
    #[serde(default)]
    schema_version: Option<u32>,
    items: Vec<ItemDef>,
}

/// Maximum supported `config/items.json` schema version.
pub const ITEMS_SCHEMA_VERSION: u32 = 1;

/// Loads a pack from a directory on disk, enforcing [`PackLimits`] and the data-only rules.
///
/// The directory must contain `manifest.json` and `character.json` at its root; optional
/// `config/items.json` is merged into the definition like in the built-in pack. All files are read
/// into memory once (bounded by `max_total_bytes`); nothing is written to the directory.
pub fn load_pack_from_dir(dir: &Path, limits: &PackLimits) -> Result<CharacterPack, PluginError> {
    let meta = fs::symlink_metadata(dir)?;
    if meta.file_type().is_symlink() {
        return Err(PluginError::UnsafePath {
            path: dir.display().to_string(),
            reason: "pack directory must not be a symbolic link".into(),
        });
    }
    if !meta.is_dir() {
        return Err(PluginError::Invalid(format!(
            "pack path '{}' is not a directory",
            dir.display()
        )));
    }
    let mut store = AssetStore::new();
    let mut walk = WalkStats::default();
    collect_dir(dir, "", limits, &mut store, &mut walk)?;
    load_pack_from_store(&store, limits)
}

#[derive(Default)]
struct WalkStats {
    files: usize,
    bytes: u64,
}

fn extension_lower(path: &str) -> Option<String> {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
}

fn collect_dir(
    dir: &Path,
    prefix: &str,
    limits: &PackLimits,
    store: &mut AssetStore,
    stats: &mut WalkStats,
) -> Result<(), PluginError> {
    let mut entries = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            return Err(PluginError::UnsafePath {
                path: rel,
                reason: "symbolic links are not allowed inside a pack".into(),
            });
        }
        if file_type.is_dir() {
            collect_dir(&entry.path(), &rel, limits, store, stats)?;
            continue;
        }
        if !file_type.is_file() {
            return Err(PluginError::UnsafePath {
                path: rel,
                reason: "special files (devices, pipes, sockets) are not allowed".into(),
            });
        }
        let Some(normalized) = AssetStore::normalize_path(&rel) else {
            return Err(PluginError::UnsafePath {
                path: rel,
                reason: "file name is not a safe relative path".into(),
            });
        };
        if let Some(ext) = extension_lower(&normalized) {
            if FORBIDDEN_EXTENSIONS.contains(&ext.as_str()) {
                return Err(PluginError::ForbiddenFile {
                    path: normalized,
                });
            }
        }
        stats.files += 1;
        if stats.files > limits.max_files {
            return Err(PluginError::LimitExceeded {
                what: format!("more than {} files in one pack", limits.max_files),
            });
        }
        let size = entry.metadata()?.len();
        if size > limits.max_file_bytes {
            return Err(PluginError::LimitExceeded {
                what: format!(
                    "file '{normalized}' is {size} bytes (limit {} bytes per file)",
                    limits.max_file_bytes
                ),
            });
        }
        stats.bytes = stats.bytes.saturating_add(size);
        if stats.bytes > limits.max_total_bytes {
            return Err(PluginError::LimitExceeded {
                what: format!(
                    "total pack size exceeds {} bytes",
                    limits.max_total_bytes
                ),
            });
        }
        let bytes = fs::read(entry.path())?;
        store.files.insert(normalized, bytes);
    }
    Ok(())
}

/// Validates an in-memory pack store: manifest, data-only rules, definition, referenced assets
/// and limits. Returns a ready-to-register [`CharacterPack`].
pub fn load_pack_from_store(
    store: &AssetStore,
    limits: &PackLimits,
) -> Result<CharacterPack, PluginError> {
    // --- Manifest ---------------------------------------------------------------------------
    let manifest_bytes = store
        .files
        .get("manifest.json")
        .ok_or_else(|| PluginError::Invalid("manifest.json is missing".into()))?;
    if manifest_bytes.len() as u64 > limits.max_manifest_bytes {
        return Err(PluginError::LimitExceeded {
            what: format!(
                "manifest.json is {} bytes (limit {} bytes)",
                manifest_bytes.len(),
                limits.max_manifest_bytes
            ),
        });
    }
    let manifest: CharacterManifest = serde_json::from_slice(manifest_bytes)
        .map_err(|e| PluginError::Invalid(format!("manifest.json: {e}")))?;
    let pack_id = manifest.id.clone();

    // API version first: an incompatible pack must not fail with a less specific error.
    validate_manifest(&manifest)?;

    // Data-only rules (v1 executes no pack code at all; see ADR-0002).
    if let Some(entry) = manifest.entry.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
        return Err(PluginError::WasmNotSupported {
            pack_id,
            entry: entry.to_string(),
        });
    }
    if !manifest.permissions.is_empty() {
        return Err(PluginError::PermissionsNotAllowed {
            pack_id,
            permissions: manifest.permissions.join(", "),
        });
    }

    // --- Definition -------------------------------------------------------------------------
    let def_bytes = store
        .files
        .get("character.json")
        .ok_or_else(|| PluginError::Invalid("character.json is missing".into()))?;
    check_definition_size(def_bytes.len() as u64, "character.json", limits)?;
    let mut definition: CharacterDefinition = serde_json::from_slice(def_bytes)
        .map_err(|e| PluginError::Invalid(format!("character.json: {e}")))?;

    // Optional `config/items.json`, merged exactly like the built-in pack does.
    if let Some(items_bytes) = store.files.get("config/items.json") {
        check_definition_size(items_bytes.len() as u64, "config/items.json", limits)?;
        let items_file: ItemsFile = serde_json::from_slice(items_bytes)
            .map_err(|e| PluginError::Invalid(format!("config/items.json: {e}")))?;
        if let Some(version) = items_file.schema_version {
            if version == 0 || version > ITEMS_SCHEMA_VERSION {
                return Err(PluginError::Invalid(format!(
                    "config/items.json schema_version {version} is not supported (supported: {ITEMS_SCHEMA_VERSION})"
                )));
            }
        }
        definition.items = items_file.items;
    }

    // --- Count limits and definition-level checks --------------------------------------------
    if definition.animations.len() > limits.max_animations {
        return Err(PluginError::LimitExceeded {
            what: format!(
                "{} animations (limit {})",
                definition.animations.len(),
                limits.max_animations
            ),
        });
    }
    if definition.items.len() > limits.max_items {
        return Err(PluginError::LimitExceeded {
            what: format!("{} items (limit {})", definition.items.len(), limits.max_items),
        });
    }
    for (name, anim) in &definition.animations {
        if anim.frames > limits.max_frames {
            return Err(PluginError::LimitExceeded {
                what: format!(
                    "animation '{name}' has {} frames (limit {})",
                    anim.frames, limits.max_frames
                ),
            });
        }
        if anim.frames as u64 * anim.frame_width as u64 > limits.max_image_dimension as u64
            || anim.frame_height > limits.max_image_dimension
        {
            return Err(PluginError::LimitExceeded {
                what: format!(
                    "animation '{name}' sheet dimensions exceed limit of {} px per side",
                    limits.max_image_dimension
                ),
            });
        }
    }
    for (category, lines) in &definition.phrases.categories {
        if lines.len() > limits.max_phrases_per_category {
            return Err(PluginError::LimitExceeded {
                what: format!(
                    "phrase category '{category}' has {} lines (limit {})",
                    lines.len(),
                    limits.max_phrases_per_category
                ),
            });
        }
        if lines.iter().any(|l| l.chars().count() > limits.max_phrase_chars) {
            return Err(PluginError::LimitExceeded {
                what: format!(
                    "phrase in category '{category}' is longer than {} characters",
                    limits.max_phrase_chars
                ),
            });
        }
    }
    for item in &definition.items {
        if let Some(consumable) = &item.consumable {
            if !definition.animations.contains_key(&consumable.animation) {
                return Err(PluginError::Invalid(format!(
                    "item '{}' uses consumption animation '{}' which is not defined in the character",
                    item.id, consumable.animation
                )));
            }
        }
    }
    for (cue, sound) in &definition.sounds {
        if !(sound.volume.is_finite() && (0.0..=1.0).contains(&sound.volume)) {
            return Err(PluginError::Invalid(format!(
                "sound '{cue}' volume must be within 0..=1"
            )));
        }
    }

    let pack = CharacterPack::from_parts(manifest, definition, store.clone());

    // Structural definition validation (core).
    let errors = validate_definition(&pack);
    if !errors.is_empty() {
        return Err(PluginError::Validation(errors));
    }

    // --- Referenced assets -------------------------------------------------------------------
    validate_assets(&pack, limits)?;
    Ok(pack)
}

fn check_definition_size(size: u64, name: &str, limits: &PackLimits) -> Result<(), PluginError> {
    if size > limits.max_definition_bytes {
        Err(PluginError::LimitExceeded {
            what: format!(
                "{name} is {size} bytes (limit {} bytes)",
                limits.max_definition_bytes
            ),
        })
    } else {
        Ok(())
    }
}

/// Validates PNG/WAV assets referenced by the definition and any `ui/` PNG files shipped with
/// the pack. Only files inside the pack's asset store are inspected — nothing on disk.
fn validate_assets(pack: &CharacterPack, limits: &PackLimits) -> Result<(), PluginError> {
    let pack_id = pack.manifest.id.as_str();
    let def = &pack.definition;

    for (name, anim) in &def.animations {
        let bytes = pack.asset(&anim.sheet).ok_or_else(|| PluginError::InvalidAsset {
            pack_id: pack_id.to_string(),
            asset: anim.sheet.clone(),
            reason: format!("sheet of animation '{name}' is missing"),
        })?;
        let (w, h) = validate_png(bytes, pack_id, &anim.sheet, limits)?;
        let expected_w = anim.frame_width as u64 * anim.frames as u64;
        if w as u64 != expected_w || h != anim.frame_height {
            return Err(PluginError::InvalidAsset {
                pack_id: pack_id.to_string(),
                asset: anim.sheet.clone(),
                reason: format!(
                    "sheet is {w}x{h}, expected {}x{} ({} frames of {}x{})",
                    expected_w, anim.frame_height, anim.frames, anim.frame_width, anim.frame_height
                ),
            });
        }
    }

    for item in &def.items {
        let bytes = pack.asset(&item.sprite).ok_or_else(|| PluginError::InvalidAsset {
            pack_id: pack_id.to_string(),
            asset: item.sprite.clone(),
            reason: format!("sprite of item '{}' is missing", item.id),
        })?;
        validate_png(bytes, pack_id, &item.sprite, limits)?;
    }

    for (cue, sound) in &def.sounds {
        let bytes = pack.asset(&sound.file).ok_or_else(|| PluginError::InvalidAsset {
            pack_id: pack_id.to_string(),
            asset: sound.file.clone(),
            reason: format!("sound '{cue}' is missing"),
        })?;
        if bytes.len() as u64 > limits.max_sound_bytes {
            return Err(PluginError::LimitExceeded {
                what: format!(
                    "sound '{cue}' is {} bytes (limit {} bytes)",
                    bytes.len(),
                    limits.max_sound_bytes
                ),
            });
        }
        if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(PluginError::InvalidAsset {
                pack_id: pack_id.to_string(),
                asset: sound.file.clone(),
                reason: "not a RIFF/WAVE file".into(),
            });
        }
    }

    // Optional UI sprites (`ui/*.png` at the pack root) are decoded so a broken file is rejected
    // at load time instead of at render time.
    for (path, bytes) in &pack.assets.files {
        if let Some(rest) = path.strip_prefix("ui/") {
            if ext_is(rest, "png") {
                validate_png(bytes, pack_id, path, limits)?;
            }
        }
    }
    Ok(())
}

fn ext_is(path: &str, wanted: &str) -> bool {
    extension_lower(path).is_some_and(|e| e == wanted)
}

/// Checks PNG signature, header dimensions, limits and fully decodes the image to make sure it is
/// a valid PNG (file content is never trusted just by extension).
fn validate_png(
    bytes: &[u8],
    pack_id: &str,
    asset: &str,
    limits: &PackLimits,
) -> Result<(u32, u32), PluginError> {
    let bad = |reason: String| PluginError::InvalidAsset {
        pack_id: pack_id.to_string(),
        asset: asset.to_string(),
        reason,
    };
    if bytes.len() < PNG_MAGIC.len() || &bytes[..PNG_MAGIC.len()] != PNG_MAGIC {
        return Err(bad("not a PNG file (bad signature)".into()));
    }
    let reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let (w, h) = reader
        .into_dimensions()
        .map_err(|e| bad(format!("cannot read PNG header: {e}")))?;
    if w == 0 || h == 0 {
        return Err(bad("image has zero width or height".into()));
    }
    if w > limits.max_image_dimension
        || h > limits.max_image_dimension
        || w as u64 * h as u64 > limits.max_image_pixels
    {
        return Err(PluginError::LimitExceeded {
            what: format!(
                "image '{asset}' is {w}x{h} (limit {} px per side, {} pixels)",
                limits.max_image_dimension, limits.max_image_pixels
            ),
        });
    }
    image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|e| bad(format!("PNG decode failed: {e}")))?;
    Ok((w, h))
}

/// Human-readable summary of an API version constant for error messages in external crates.
pub fn supported_api_version() -> &'static str {
    API_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_categories_are_stable() {
        assert_eq!(PluginError::Io(std::io::Error::other("x")).category(), "io");
        assert_eq!(
            PluginError::ApiIncompatible("2.0".into(), "1.0".into()).category(),
            "api"
        );
        assert_eq!(
            PluginError::WasmNotSupported {
                pack_id: "p".into(),
                entry: "m.wasm".into()
            }
            .category(),
            "wasm"
        );
        assert_eq!(
            PluginError::LimitExceeded { what: "x".into() }.category(),
            "limit"
        );
    }

    #[test]
    fn pack_error_conversion_preserves_api_and_validation() {
        let e: PluginError = PackError::ApiIncompatible("2.1".into(), "1.0".into()).into();
        assert!(matches!(e, PluginError::ApiIncompatible(found, _) if found == "2.1"));
        let e: PluginError = PackError::Validation(vec!["a".into(), "b".into()]).into();
        assert!(matches!(e, PluginError::Validation(v) if v.len() == 2));
    }
}
