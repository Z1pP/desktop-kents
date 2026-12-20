//! Integration tests for the external data-only character pack loader.

use desktop_kents_characters::{builtin_registry, kent_pack};
use desktop_kents_core::characters::{
    AssetStore, CharacterDefinition, CharacterManifest, CharacterPack, CharacterRegistry,
};
use desktop_kents_plugins::*;
use desktop_kents_storage::config::{load_plugins_config, save_plugins_config, PluginsConfig};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Writes a valid external pack derived from the built-in Kent pack under a new id, renaming its
/// item ids with an id-specific prefix so several such packs can coexist with the built-in pack
/// in one registry. `mutate` runs after the renaming, before the files are written.
fn write_valid_pack(
    root: &Path,
    dir_name: &str,
    id: &str,
    mutate: impl FnOnce(&mut CharacterManifest, &mut CharacterDefinition, &mut AssetStore),
) -> PathBuf {
    write_pack_raw(root, dir_name, id, |m, def, assets| {
        let prefix = format!("{}_", id.replace('-', "_"));
        for item in &mut def.items {
            item.id = format!("{prefix}{}", item.id);
            if let Some(c) = &mut item.consumable {
                if let Some(w) = &mut c.waste_item {
                    *w = format!("{prefix}{w}");
                }
            }
        }
        mutate(m, def, assets);
    })
}

/// Writes the pack files verbatim (items keep their original ids; callers may rename them).
fn write_pack_raw(
    root: &Path,
    dir_name: &str,
    id: &str,
    mutate: impl FnOnce(&mut CharacterManifest, &mut CharacterDefinition, &mut AssetStore),
) -> PathBuf {
    let kent = kent_pack().expect("built-in pack");
    let mut manifest = kent.manifest.clone();
    manifest.id = id.to_string();
    manifest.name = format!("Пакет {id}");
    let mut definition = kent.definition.clone();
    definition.id = id.to_string();
    let mut assets = AssetStore::new();
    for (path, bytes) in &kent.assets.files {
        // Manifest/definition/items are re-serialised below; built-in UI sprites and the tray
        // icon are not required from external packs.
        if matches!(path.as_str(), "manifest.json" | "character.json" | "config/items.json")
            || path.starts_with("ui/")
        {
            continue;
        }
        assets.files.insert(path.clone(), bytes.clone());
    }
    mutate(&mut manifest, &mut definition, &mut assets);

    let dir = root.join(dir_name);
    fs::create_dir_all(&dir).unwrap();
    // Items live in config/items.json like in the built-in pack.
    let items = std::mem::take(&mut definition.items);
    if !items.is_empty() {
        let items_json = serde_json::json!({ "schema_version": 1, "items": items });
        fs::create_dir_all(dir.join("config")).unwrap();
        fs::write(
            dir.join("config/items.json"),
            serde_json::to_vec_pretty(&items_json).unwrap(),
        )
        .unwrap();
    }
    fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    fs::write(
        dir.join("character.json"),
        serde_json::to_vec_pretty(&definition).unwrap(),
    )
    .unwrap();
    for (path, bytes) in &assets.files {
        let target = dir.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, bytes).unwrap();
    }
    dir
}

fn noop_mutate(_: &mut CharacterManifest, _: &mut CharacterDefinition, _: &mut AssetStore) {}

fn write_plain(root: &Path, dir_name: &str, id: &str) -> PathBuf {
    write_valid_pack(root, dir_name, id, noop_mutate)
}

fn scan(dir: &Path, disabled: &[&str]) -> ExternalPackScan {
    let disabled: BTreeSet<String> = disabled.iter().map(|s| s.to_string()).collect();
    scan_external_packs(dir, &disabled, &PackLimits::default(), &[])
}

fn failure_dir_names(scan: &ExternalPackScan) -> Vec<String> {
    scan.failed
        .iter()
        .map(|f| {
            f.dir.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        })
        .collect()
}

fn encode_png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 100, 50, 255]));
    let mut cursor = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .unwrap();
    cursor.into_inner()
}

// --- Happy path --------------------------------------------------------------------------------

#[test]
fn valid_external_pack_loads_and_registers_like_the_builtin() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    write_plain(&plugins, "my-kent", "my-kent");

    let mut registry = builtin_registry().unwrap();
    let report = apply_external_packs(
        &mut registry,
        &plugins,
        &BTreeSet::new(),
        &PackLimits::default(),
    );
    assert!(report.failed.is_empty(), "unexpected failures: {:?}", report.failed);
    assert!(report.disabled.is_empty());
    assert_eq!(report.loaded_ids(), vec!["my-kent".to_string()]);
    assert_eq!(report.loaded[0].dir, plugins.join("my-kent"));

    let pack = registry.pack("my-kent").expect("registered");
    assert_eq!(pack.manifest.id, "my-kent");
    assert_eq!(pack.definition.id, "my-kent");
    assert_eq!(pack.definition.name, "Кент");
    // Items came from config/items.json and were merged into the definition.
    let beer = registry.item("my_kent_beer").expect("external pack drink registered");
    assert_eq!(beer.pack_id, "my-kent");
    assert!(beer.def.is_drink());
    assert_eq!(registry.item("beer").unwrap().pack_id, "drunk-kent", "built-in item keeps its owner");
    assert_eq!(registry.item("my_kent_empty_bottle_beer").unwrap().pack_id, "my-kent");
    assert_eq!(pack.definition.items.len(), 9);
    let names: Vec<&str> = pack.definition.animations.keys().map(String::as_str).collect();
    assert!(names.contains(&"idle"));
    // "Дать напиток" lists drinks from both packs.
    let drinks: Vec<String> = registry.drink_items().iter().map(|r| r.def.id.clone()).collect();
    assert!(drinks.contains(&"beer".to_string()));
    assert!(drinks.contains(&"my_kent_beer".to_string()));
}

#[test]
fn external_pack_with_its_own_item_and_sprite_registers() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    // Replace item ids and the waste item with pack-specific ids so they do not clash with the
    // built-in Kent items, and add a pack-specific sprite sheet.
    write_pack_raw(&plugins, "soda", "soda-pack", |_m, def, assets| {
        let idle = def.animations.get("idle").unwrap().clone();
        let sheet = encode_png(idle.frame_width * idle.frames, idle.frame_height);
        assets
            .files
            .insert("sprites/pack/custom_idle.png".into(), sheet);
        let mut custom = idle;
        custom.sheet = "sprites/pack/custom_idle.png".into();
        def.animations.insert("idle".into(), custom);

        assets
            .files
            .insert("sprites/pack/soda_can.png".into(), encode_png(10, 22));

        for item in &mut def.items {
            item.id = format!("soda_{}", item.id);
            if let Some(c) = &mut item.consumable {
                if let Some(w) = &mut c.waste_item {
                    *w = format!("soda_{w}");
                }
            }
        }
        // Point one drink at the new sprite.
        for item in &mut def.items {
            if item.id == "soda_vodka" {
                item.sprite = "sprites/pack/soda_can.png".into();
            }
        }
    });

    let mut registry = builtin_registry().unwrap();
    let report = apply_external_packs(
        &mut registry,
        &plugins,
        &BTreeSet::new(),
        &PackLimits::default(),
    );
    assert!(report.failed.is_empty(), "unexpected failures: {:?}", report.failed);
    assert_eq!(report.loaded_ids(), vec!["soda-pack".to_string()]);
    let pack = registry.pack("soda-pack").unwrap();
    let vodka = pack.definition.items.iter().find(|i| i.id == "soda_vodka").unwrap();
    assert_eq!(vodka.sprite, "sprites/pack/soda_can.png");
    let beer = registry.item("soda_beer").unwrap();
    assert_eq!(beer.pack_id, "soda-pack");
    assert!(registry.item("soda_empty_bottle_beer").is_some());
    // "Дать напиток" now lists drinks from both packs.
    let drinks: Vec<&str> = registry.drink_items().iter().map(|r| r.def.id.as_str()).collect();
    assert!(drinks.contains(&"beer"));
    assert!(drinks.contains(&"soda_beer"));
}

// --- Disabled packs ----------------------------------------------------------------------------

#[test]
fn disabled_pack_is_skipped_before_its_assets_are_read() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    let dir = write_plain(&plugins, "broken-but-disabled", "off-pack");
    // Corrupt the definition and remove all sprites: loading would fail, but the pack is disabled.
    fs::write(dir.join("character.json"), b"{ not json").unwrap();
    fs::remove_dir_all(dir.join("sprites")).unwrap();

    let report = scan(&plugins, &["off-pack"]);
    assert_eq!(report.disabled, vec!["off-pack".to_string()]);
    assert!(report.failed.is_empty());
    assert!(report.loaded.is_empty());

    // Same result when the pack is fine: it stays disabled until enabled again.
    let dir2 = write_plain(&plugins, "fine-but-disabled", "off-pack-2");
    assert!(dir2.exists());
    let report = scan(&plugins, &["off-pack-2"]);
    assert_eq!(report.disabled, vec!["off-pack-2".to_string()]);
    assert!(report.loaded.is_empty());
}

#[test]
fn plugins_config_file_controls_loading() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    write_plain(&plugins, "a", "pack-a");
    write_plain(&plugins, "b", "pack-b");

    let cfg_path = tmp.path().join("plugins.json");
    let mut cfg = PluginsConfig::default();
    cfg.set_enabled("pack-b", false);
    save_plugins_config(&cfg_path, &cfg).unwrap();
    let loaded_cfg = load_plugins_config(&cfg_path).unwrap();

    let mut registry = builtin_registry().unwrap();
    let report = apply_external_packs(&mut registry, &plugins, &loaded_cfg.disabled, &PackLimits::default());
    assert_eq!(report.loaded_ids(), vec!["pack-a".to_string()]);
    assert_eq!(report.disabled, vec!["pack-b".to_string()]);
    assert!(registry.pack("pack-a").is_some());
    assert!(registry.pack("pack-b").is_none());
}

// --- Manifest / API / data-only rules ------------------------------------------------------------

#[test]
fn incompatible_api_version_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    write_valid_pack(&plugins, "future", "future-pack", |m, _d, _a| {
        m.api_version = "2.0".into();
    });
    let report = scan(&plugins, &[]);
    assert!(report.loaded.is_empty());
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].pack_id.as_deref(), Some("future-pack"));
    assert!(
        matches!(&report.failed[0].error, PluginError::ApiIncompatible(v, _) if v == "2.0"),
        "unexpected: {:?}",
        report.failed[0].error
    );
    assert_eq!(report.failed[0].error.category(), "api");
}

#[test]
fn wasm_entry_and_permissions_are_rejected_for_data_only_packs() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    write_valid_pack(&plugins, "wasm", "wasm-pack", |m, _d, _a| {
        m.entry = Some("behavior.wasm".into());
    });
    write_valid_pack(&plugins, "perms", "perm-pack", |m, _d, _a| {
        m.permissions = vec!["fs.read".into(), "network".into()];
    });
    let report = scan(&plugins, &[]);
    assert!(report.loaded.is_empty());
    assert_eq!(report.failed.len(), 2);
    let wasm = report.failed.iter().find(|f| f.pack_id.as_deref() == Some("wasm-pack")).unwrap();
    assert!(matches!(&wasm.error, PluginError::WasmNotSupported { entry, .. } if entry == "behavior.wasm"));
    let perms = report.failed.iter().find(|f| f.pack_id.as_deref() == Some("perm-pack")).unwrap();
    match &perms.error {
        PluginError::PermissionsNotAllowed { permissions, .. } => {
            assert!(permissions.contains("fs.read"));
            assert!(permissions.contains("network"));
        }
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn empty_entry_string_is_treated_as_no_entry() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    write_valid_pack(&plugins, "empty-entry", "empty-entry", |m, _d, _a| {
        m.entry = Some("  ".into());
    });
    let report = scan(&plugins, &[]);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(report.loaded_ids(), vec!["empty-entry".to_string()]);
}

#[test]
fn broken_manifest_and_definition_json_are_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    let a = write_plain(&plugins, "bad-manifest", "bad-manifest");
    fs::write(a.join("manifest.json"), b"{ nope").unwrap();
    let b = write_plain(&plugins, "bad-def", "bad-def");
    fs::write(b.join("character.json"), b"{ nope").unwrap();
    let c = plugins.join("missing-files");
    fs::create_dir_all(&c).unwrap();

    let report = scan(&plugins, &[]);
    assert!(report.loaded.is_empty());
    assert_eq!(report.failed.len(), 3);
    let by_name = |name: &str| {
        report
            .failed
            .iter()
            .find(|f| f.dir.file_name().unwrap().to_string_lossy() == name)
            .unwrap_or_else(|| panic!("no failure for {name}"))
    };
    assert!(matches!(&by_name("bad-manifest").error, PluginError::Invalid(_)));
    assert!(matches!(&by_name("bad-def").error, PluginError::Invalid(_)));
    assert!(by_name("bad-def").pack_id.as_deref() == Some("bad-def"));
    assert!(by_name("missing-files").error.to_string().contains("manifest.json"));
}

// --- Path safety and forbidden files -------------------------------------------------------------

#[test]
fn executable_files_inside_a_pack_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    let dir = write_plain(&plugins, "sneaky", "sneaky");
    fs::write(dir.join("payload.exe"), b"MZ fake").unwrap();
    let report = scan(&plugins, &[]);
    assert!(report.loaded.is_empty());
    assert_eq!(report.failed.len(), 1);
    assert!(
        matches!(&report.failed[0].error, PluginError::ForbiddenFile { path } if path == "payload.exe"),
        "unexpected: {:?}",
        report.failed[0].error
    );

    // Also nested and with different casing.
    let dir2 = write_plain(&plugins, "sneaky2", "sneaky2");
    fs::create_dir_all(dir2.join("tools")).unwrap();
    fs::write(dir2.join("tools").join("run.PS1"), b"Write-Host hi").unwrap();
    let report = scan(&plugins, &[]);
    assert!(report.failed.iter().any(|f| matches!(&f.error, PluginError::ForbiddenFile { path } if path == "tools/run.PS1")));
}

#[test]
fn symlinks_inside_a_pack_are_rejected_when_the_os_allows_creating_them() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    let dir = write_plain(&plugins, "linked", "linked-pack");
    let outside = tmp.path().join("outside.txt");
    fs::write(&outside, b"secret").unwrap();
    let link = dir.join("sprites").join("link.png");

    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&outside, &link).is_ok();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&outside, &link).is_ok();
    #[cfg(not(any(unix, windows)))]
    let made = false;

    if !made {
        // Windows without Developer Mode / privileges cannot create symlinks; nothing to test.
        return;
    }
    let report = scan(&plugins, &[]);
    assert!(report.loaded.is_empty());
    assert_eq!(report.failed.len(), 1);
    match &report.failed[0].error {
        PluginError::UnsafePath { path, .. } => assert!(path.contains("link.png"), "{path}"),
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn plugin_folder_entries_that_are_not_packs_are_ignored() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    fs::create_dir_all(&plugins).unwrap();
    fs::write(plugins.join("README.txt"), b"drop packs here").unwrap();
    write_plain(&plugins, "ok", "ok-pack");
    let report = scan(&plugins, &[]);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(report.loaded_ids(), vec!["ok-pack".to_string()]);
}

// --- Asset validation ----------------------------------------------------------------------------

#[test]
fn corrupt_or_mismatched_assets_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");

    // 1. Sheet replaced with non-PNG bytes.
    let a = write_plain(&plugins, "garbage-sheet", "garbage-sheet");
    fs::write(a.join("sprites/kent/idle.png"), b"not a png at all").unwrap();

    // 2. Sheet PNG is valid but has the wrong dimensions for the declared frames.
    let b = write_plain(&plugins, "wrong-size", "wrong-size");
    fs::write(b.join("sprites/kent/walk.png"), encode_png(16, 16)).unwrap();

    // 3. Valid PNG signature and header, but truncated/corrupt pixel data.
    let c = write_plain(&plugins, "truncated", "truncated");
    let png = encode_png(32, 32);
    let truncated = &png[..(png.len() * 2 / 3).max(40)];
    // Make sure the header (with full dimensions) survives truncation.
    let mut broken = truncated.to_vec();
    fs::write(c.join("sprites/kent/sit.png"), &broken).unwrap();
    let _ = &mut broken;

    // 4. Sound file is not RIFF/WAVE.
    let d = write_plain(&plugins, "bad-sound", "bad-sound");
    fs::write(d.join("sounds/gulp.wav"), b"ID3 not a wav file").unwrap();

    // 5. Item sprite missing: remove all item sprites.
    let e = write_plain(&plugins, "missing-item-sprite", "missing-item-sprite");
    for item in ["beer", "vodka", "cola", "water", "empty_bottle_beer", "empty_bottle_vodka", "empty_bottle_cola", "empty_bottle_water", "crumpled_paper"] {
        let _ = fs::remove_file(e.join(format!("sprites/items/{item}.png")));
    }

    let report = scan(&plugins, &[]);
    assert!(report.loaded.is_empty(), "loaded: {:?}", report.loaded_ids());
    assert_eq!(report.failed.len(), 5);
    for failure in &report.failed {
        let name = failure.dir.file_name().unwrap().to_string_lossy().to_string();
        match name.as_str() {
            "garbage-sheet" => match &failure.error {
                PluginError::InvalidAsset { asset, reason, .. } => {
                    assert_eq!(asset, "sprites/kent/idle.png");
                    assert!(reason.contains("PNG"), "{reason}");
                }
                other => panic!("{name}: unexpected {other:?}"),
            },
            "wrong-size" => match &failure.error {
                PluginError::InvalidAsset { asset, reason, .. } => {
                    assert!(asset.starts_with("sprites/kent/"), "{asset}");
                    assert!(reason.contains("expected"), "{reason}");
                }
                other => panic!("{name}: unexpected {other:?}"),
            },
            "truncated" => match &failure.error {
                PluginError::InvalidAsset { asset, reason, .. } => {
                    assert!(asset.starts_with("sprites/kent/"), "{asset}");
                    assert!(reason.contains("decode failed"), "{reason}");
                }
                other => panic!("{name}: unexpected {other:?}"),
            },
            "bad-sound" => match &failure.error {
                PluginError::InvalidAsset { asset, .. } => assert_eq!(asset, "sounds/gulp.wav"),
                other => panic!("{name}: unexpected {other:?}"),
            },
            "missing-item-sprite" => match &failure.error {
                // A missing sprite is already caught by the structural definition validation.
                PluginError::Validation(errors) => {
                    assert!(errors.iter().any(|e| e.contains("sprites/items/beer.png")), "{errors:?}")
                }
                other => panic!("{name}: unexpected {other:?}"),
            },
            other => panic!("unexpected failure dir {other}"),
        }
    }
}

#[test]
fn definition_semantic_errors_are_rejected_by_the_loader() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");

    // Item references an unknown consumption animation.
    write_valid_pack(&plugins, "bad-anim", "bad-anim", |_m, def, _a| {
        for item in &mut def.items {
            if let Some(c) = &mut item.consumable {
                c.animation = "dance".into();
            }
        }
    });
    // Missing required standard need.
    write_valid_pack(&plugins, "no-needs", "no-needs", |_m, def, _a| {
        def.needs.retain(|n| n.id != "satiety");
    });
    // Sound volume outside 0..=1.
    write_valid_pack(&plugins, "loud", "loud", |_m, def, _a| {
        for s in def.sounds.values_mut() {
            s.volume = 7.0;
        }
    });
    // Future items config schema.
    let items_dir = write_plain(&plugins, "future-items", "future-items");
    let mut items: serde_json::Value =
        serde_json::from_slice(&fs::read(items_dir.join("config/items.json")).unwrap()).unwrap();
    items["schema_version"] = serde_json::json!(99);
    fs::write(items_dir.join("config/items.json"), serde_json::to_vec(&items).unwrap()).unwrap();

    let report = scan(&plugins, &[]);
    assert!(report.loaded.is_empty());
    assert_eq!(report.failed.len(), 4, "{:?}", failure_dir_names(&report));
    for failure in &report.failed {
        match failure.error {
            PluginError::Invalid(_) | PluginError::Validation(_) => {}
            ref other => panic!("{}: unexpected {other:?}", failure.dir.display()),
        }
    }
}

// --- Limits --------------------------------------------------------------------------------------

#[test]
fn limits_are_enforced() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    write_plain(&plugins, "limit", "limit-pack");

    let expect_limit = |limits: &PackLimits, needle: &str| {
        let report = scan_external_packs(&plugins, &BTreeSet::new(), limits, &[]);
        assert!(report.loaded.is_empty(), "pack must be rejected for {needle}");
        assert_eq!(report.failed.len(), 1);
        match &report.failed[0].error {
            PluginError::LimitExceeded { what } => {
                assert!(what.contains(needle), "limit message '{what}' should mention '{needle}'")
            }
            other => panic!("expected limit error for {needle}, got {other:?}"),
        }
    };

    expect_limit(&PackLimits { max_files: 3, ..PackLimits::default() }, "files");
    expect_limit(&PackLimits { max_file_bytes: 100, ..PackLimits::default() }, "per file");
    expect_limit(&PackLimits { max_total_bytes: 1024, ..PackLimits::default() }, "total pack size");
    expect_limit(&PackLimits { max_manifest_bytes: 16, ..PackLimits::default() }, "manifest.json");
    expect_limit(&PackLimits { max_definition_bytes: 16, ..PackLimits::default() }, "character.json");
    expect_limit(&PackLimits { max_animations: 2, ..PackLimits::default() }, "animations");
    expect_limit(&PackLimits { max_items: 2, ..PackLimits::default() }, "items");
    expect_limit(&PackLimits { max_frames: 2, ..PackLimits::default() }, "frames");
    expect_limit(&PackLimits { max_phrases_per_category: 1, ..PackLimits::default() }, "phrase category");
    expect_limit(&PackLimits { max_phrase_chars: 5, ..PackLimits::default() }, "characters");
    expect_limit(&PackLimits { max_image_dimension: 32, ..PackLimits::default() }, "limit");
}

#[test]
fn defaults_accept_the_builtin_pack_assets_and_are_reasonable() {
    let limits = PackLimits::default();
    let kent = kent_pack().unwrap();
    let total: u64 = kent.assets.files.values().map(|b| b.len() as u64).sum();
    assert!(total < limits.max_total_bytes);
    assert!(kent.assets.files.len() <= limits.max_files);
    for (path, bytes) in &kent.assets.files {
        assert!(bytes.len() as u64 <= limits.max_file_bytes, "{path} too big");
    }
    // A strict image dimension limit rejects a pack whose sheet is larger than allowed.
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    write_plain(&plugins, "big-img", "big-img");
    let limits = PackLimits { max_image_dimension: 128, ..PackLimits::default() };
    let report = scan_external_packs(&plugins, &BTreeSet::new(), &limits, &[]);
    assert_eq!(report.failed.len(), 1);
    assert!(matches!(report.failed[0].error, PluginError::LimitExceeded { .. }));
}

// --- Isolation between packs, duplicates, dependencies --------------------------------------------

#[test]
fn broken_packs_do_not_block_valid_ones_and_duplicates_are_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");

    // Broken pack.
    let broken = write_plain(&plugins, "a-broken", "broken-pack");
    fs::write(broken.join("character.json"), b"{ definitely not json").unwrap();
    // Valid pack.
    write_plain(&plugins, "b-good", "good-pack");
    // Duplicate of the valid pack id.
    write_plain(&plugins, "c-duplicate", "good-pack");
    // Claims the built-in pack id.
    write_plain(&plugins, "d-builtin", "drunk-kent");

    let mut registry = builtin_registry().unwrap();
    let report = apply_external_packs(&mut registry, &plugins, &BTreeSet::new(), &PackLimits::default());
    assert_eq!(report.loaded_ids(), vec!["good-pack".to_string()]);
    let mut dirs = failure_dir_names(&report);
    dirs.sort();
    assert_eq!(dirs, vec!["a-broken", "c-duplicate", "d-builtin"]);
    // Duplicates report DuplicateId.
    let dup = report.failed.iter().find(|f| f.dir.ends_with("c-duplicate")).unwrap();
    assert!(matches!(&dup.error, PluginError::DuplicateId(id) if id == "good-pack"));
    let builtin = report.failed.iter().find(|f| f.dir.ends_with("d-builtin")).unwrap();
    assert!(matches!(&builtin.error, PluginError::DuplicateId(id) if id == "drunk-kent"));
    // Built-in pack still intact and the valid external pack registered.
    assert!(registry.pack("drunk-kent").is_some());
    assert!(registry.pack("good-pack").is_some());

    // Scanning again on the same registry reports good-pack as a duplicate now.
    let report2 = apply_external_packs(&mut registry, &plugins, &BTreeSet::new(), &PackLimits::default());
    assert!(report2.loaded.is_empty());
    assert!(report2.failed.iter().any(|f| f.dir.ends_with("b-good")));
}

#[test]
fn item_id_conflict_leaves_registry_unchanged_for_the_failed_pack() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    // The pack keeps Kent's item ids, which are already owned by the built-in pack.
    write_pack_raw(&plugins, "clash", "clash-pack", noop_mutate);

    let mut registry = builtin_registry().unwrap();
    let before = registry.pack_ids();
    let report = apply_external_packs(&mut registry, &plugins, &BTreeSet::new(), &PackLimits::default());
    assert!(report.loaded.is_empty());
    assert_eq!(report.failed.len(), 1);
    match &report.failed[0].error {
        PluginError::Validation(errors) => {
            assert!(errors.iter().any(|e| e.contains("beer") && e.contains("drunk-kent")), "{errors:?}")
        }
        other => panic!("unexpected: {other:?}"),
    }
    assert_eq!(registry.pack_ids(), before, "registry must be unchanged");
    assert_eq!(registry.item("beer").unwrap().pack_id, "drunk-kent");
}

#[test]
fn dependencies_are_validated_to_a_fixpoint() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");

    // Depends on the built-in pack: allowed when the registry has it.
    write_valid_pack(&plugins, "a-on-builtin", "on-builtin", |m, _d, _a| {
        m.dependencies = vec!["drunk-kent".into()];
    });
    // Depends on on-builtin: allowed.
    write_valid_pack(&plugins, "b-on-a", "on-a", |m, _d, _a| {
        m.dependencies = vec!["on-builtin".into()];
    });
    // Depends on a missing pack: rejected.
    write_valid_pack(&plugins, "c-missing", "missing-dep", |m, _d, _a| {
        m.dependencies = vec!["ghost".into()];
    });
    // Depends on the rejected pack: rejected too (cascading).
    write_valid_pack(&plugins, "d-chain", "chain-dep", |m, _d, _a| {
        m.dependencies = vec!["missing-dep".into()];
    });
    // Depends on itself: rejected.
    write_valid_pack(&plugins, "e-self", "self-dep", |m, _d, _a| {
        m.dependencies = vec!["self-dep".into()];
    });

    let mut registry = builtin_registry().unwrap();
    let report = apply_external_packs(&mut registry, &plugins, &BTreeSet::new(), &PackLimits::default());
    let mut loaded = report.loaded_ids();
    loaded.sort();
    assert_eq!(loaded, vec!["on-a".to_string(), "on-builtin".to_string()]);
    let get = |name: &str| report.failed.iter().find(|f| f.dir.ends_with(name)).unwrap();
    match &get("c-missing").error {
        PluginError::UnknownDependency { dependency, .. } => assert_eq!(dependency, "ghost"),
        other => panic!("unexpected: {other:?}"),
    }
    match &get("d-chain").error {
        PluginError::UnknownDependency { dependency, .. } => assert_eq!(dependency, "missing-dep"),
        other => panic!("unexpected: {other:?}"),
    }
    assert!(matches!(&get("e-self").error, PluginError::SelfDependency { .. }));
    assert_eq!(report.failed.len(), 3);
}

// --- Entry points --------------------------------------------------------------------------------

#[test]
fn missing_plugins_directory_is_an_empty_scan() {
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("does-not-exist");
    let report = scan(&missing, &[]);
    assert!(report.is_empty());
    assert!(report.failed.is_empty());

    let mut registry = CharacterRegistry::new();
    let report = apply_external_packs(&mut registry, &missing, &BTreeSet::new(), &PackLimits::default());
    assert!(report.is_empty());
}

#[test]
fn load_pack_from_an_in_memory_store_matches_directory_loading() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    let dir = write_plain(&plugins, "mem", "mem-pack");
    let pack = load_pack_from_dir(&dir, &PackLimits::default()).unwrap();
    assert_eq!(pack.manifest.id, "mem-pack");
    let store = AssetStore::from_dir(&dir).unwrap();
    let from_store = load_pack_from_store(&store, &PackLimits::default()).unwrap();
    assert_eq!(from_store.manifest, pack.manifest);
    assert_eq!(from_store.definition, pack.definition);

    // Loading a regular file instead of a directory is an error, not a panic.
    let file = tmp.path().join("file.txt");
    fs::write(&file, b"x").unwrap();
    assert!(matches!(load_pack_from_dir(&file, &PackLimits::default()), Err(PluginError::Invalid(_))));
}

#[test]
fn loaded_pack_can_be_converted_into_an_embedded_registry_pack() {
    // The pack type is the same for built-in and external characters.
    let tmp = tempfile::tempdir().unwrap();
    let plugins = tmp.path().join("plugins");
    let dir = write_plain(&plugins, "same", "same-type");
    let pack: CharacterPack = load_pack_from_dir(&dir, &PackLimits::default()).unwrap();
    let mut registry = CharacterRegistry::new();
    registry.register_pack(pack.clone()).unwrap();
    assert!(registry.pack("same-type").is_some());
    // Re-registering the same pack is rejected and leaves the registry intact.
    assert!(matches!(registry.register_pack(pack), Err(desktop_kents_core::characters::PackError::DuplicateId(_))));
    assert_eq!(report_id("same-type"), "same-type");
}

fn report_id(id: &str) -> String {
    id.to_string()
}
