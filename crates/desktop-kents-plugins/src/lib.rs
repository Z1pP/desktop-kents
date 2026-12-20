//! External character packs: discovery, validation and registration (5.3, 19, ADR-0002).
//!
//! In v1 external packs are **data-only**: a folder inside `plugins/` with the same layout and
//! JSON format as the built-in `characters/drunk-kent/` pack (`manifest.json`, `character.json`,
//! optional `config/items.json`, PNG sprites, WAV sounds, optional `ui/*.png`). Executable WASM
//! behavior modules are deferred; packs that declare `entry` or `permissions` are rejected.
//!
//! The loader is strictly read-only and defensive:
//!
//! * the manifest (including `api_version` compatibility) is validated before any asset is read;
//! * symlinks, special files and executable-looking files are rejected;
//! * per-file, total-size, file-count, image, animation, item and phrase limits are enforced
//!   ([`PackLimits`]);
//! * every referenced PNG is decoded and checked against the declared frame geometry, every WAV
//!   is checked for a RIFF/WAVE header;
//! * a broken pack never blocks other packs or the built-in character — failures are collected
//!   per directory in [`ExternalPackScan::failed`];
//! * pack ids disabled in `plugins.json` are skipped without being read beyond `manifest.json`.
//!
//! Use [`apply_external_packs`] to scan a plugins directory and register everything valid in a
//! [`CharacterRegistry`](desktop_kents_core::characters::CharacterRegistry).

pub mod limits;
pub mod loader;
pub mod scan;

pub use limits::PackLimits;
pub use loader::{
    ITEMS_SCHEMA_VERSION, PluginError, load_pack_from_dir, load_pack_from_store,
    supported_api_version,
};
pub use scan::{
    ExternalPackScan, LoadedPack, PackFailure, apply_external_packs, scan_external_packs,
};
