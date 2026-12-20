//! Built-in character packs registered through the common character API (5.2).
//!
//! The built-in «Кент-алкаш» pack is embedded into the binary at compile time from
//! `characters/drunk-kent/` (sprites, sounds, manifest, character.json and config/items.json), so
//! the application works without any external files and uses exactly the same data format and
//! registry as external data-only packs placed in the `plugins/` directory.

use desktop_kents_core::characters::{
    AssetStore, CharacterDefinition, CharacterManifest, CharacterPack, CharacterRegistry,
    PackError, validate_manifest,
};
use desktop_kents_core::items::ItemDef;
use serde::Deserialize;

const MANIFEST: &str = include_str!("../../../characters/drunk-kent/manifest.json");
const CHARACTER: &str = include_str!("../../../characters/drunk-kent/character.json");
const ITEMS_CONFIG: &str = include_str!("../../../characters/drunk-kent/config/items.json");

const KENT_SPRITES: &[(&str, &[u8])] = &[
    ("sprites/kent/idle.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/idle.png")),
    ("sprites/kent/walk.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/walk.png")),
    ("sprites/kent/turn.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/turn.png")),
    ("sprites/kent/sit.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/sit.png")),
    ("sprites/kent/sleeping.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/sleeping.png")),
    ("sprites/kent/lying.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/lying.png")),
    ("sprites/kent/drink.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/drink.png")),
    ("sprites/kent/drink_beer.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/drink_beer.png")),
    ("sprites/kent/drink_vodka.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/drink_vodka.png")),
    ("sprites/kent/drink_cola.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/drink_cola.png")),
    ("sprites/kent/drink_water.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/drink_water.png")),
    ("sprites/kent/angry.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/angry.png")),
    ("sprites/kent/happy.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/happy.png")),
    ("sprites/kent/begging.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/begging.png")),
    ("sprites/kent/working.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/working.png")),
    ("sprites/kent/interacting.png", include_bytes!("../../../characters/drunk-kent/sprites/kent/interacting.png")),
];

const ITEM_SPRITES: &[(&str, &[u8])] = &[
    ("sprites/items/beer.png", include_bytes!("../../../characters/drunk-kent/sprites/items/beer.png")),
    ("sprites/items/vodka.png", include_bytes!("../../../characters/drunk-kent/sprites/items/vodka.png")),
    ("sprites/items/cola.png", include_bytes!("../../../characters/drunk-kent/sprites/items/cola.png")),
    ("sprites/items/water.png", include_bytes!("../../../characters/drunk-kent/sprites/items/water.png")),
    ("sprites/items/empty_bottle_beer.png", include_bytes!("../../../characters/drunk-kent/sprites/items/empty_bottle_beer.png")),
    ("sprites/items/empty_bottle_vodka.png", include_bytes!("../../../characters/drunk-kent/sprites/items/empty_bottle_vodka.png")),
    ("sprites/items/empty_bottle_cola.png", include_bytes!("../../../characters/drunk-kent/sprites/items/empty_bottle_cola.png")),
    ("sprites/items/empty_bottle_water.png", include_bytes!("../../../characters/drunk-kent/sprites/items/empty_bottle_water.png")),
    ("sprites/items/crumpled_paper.png", include_bytes!("../../../characters/drunk-kent/sprites/items/crumpled_paper.png")),
];

const SOUNDS: &[(&str, &[u8])] = &[
    ("sounds/gulp.wav", include_bytes!("../../../characters/drunk-kent/sounds/gulp.wav")),
    ("sounds/clink.wav", include_bytes!("../../../characters/drunk-kent/sounds/clink.wav")),
    ("sounds/trash.wav", include_bytes!("../../../characters/drunk-kent/sounds/trash.wav")),
];

/// UI sprites shipped with the built-in pack. Names are used as atlas keys `ui:{name}`.
pub const BUILTIN_UI_ASSETS: &[(&str, &[u8])] = &[
    ("bin", include_bytes!("../../../characters/drunk-kent/ui/bin.png")),
    ("fake_folder", include_bytes!("../../../characters/drunk-kent/ui/fake_folder.png")),
    ("fake_txt", include_bytes!("../../../characters/drunk-kent/ui/fake_txt.png")),
    ("fake_app", include_bytes!("../../../characters/drunk-kent/ui/fake_app.png")),
    ("fake_trash", include_bytes!("../../../characters/drunk-kent/ui/fake_trash.png")),
    ("tray_icon", include_bytes!("../../../characters/drunk-kent/ui/tray_icon.png")),
];

#[derive(Deserialize)]
struct ItemsFile {
    #[allow(dead_code)]
    schema_version: u32,
    items: Vec<ItemDef>,
}

/// Builds the built-in Kent pack from embedded files (manifest + character.json + config/items.json
/// + assets). The pack is validated when registered in a [`CharacterRegistry`].
pub fn kent_pack() -> Result<CharacterPack, PackError> {
    let manifest: CharacterManifest = serde_json::from_str(MANIFEST)
        .map_err(|e| PackError::Invalid(format!("manifest.json: {e}")))?;
    validate_manifest(&manifest)?;
    let mut definition: CharacterDefinition = serde_json::from_str(CHARACTER)
        .map_err(|e| PackError::Invalid(format!("character.json: {e}")))?;
    // Items live in config/items.json; merge them into the definition (single source of truth).
    let items_file: ItemsFile = serde_json::from_str(ITEMS_CONFIG)
        .map_err(|e| PackError::Invalid(format!("config/items.json: {e}")))?;
    definition.items = items_file.items;

    let mut assets = AssetStore::new();
    assets.insert("manifest.json", MANIFEST.as_bytes().to_vec());
    assets.insert("character.json", CHARACTER.as_bytes().to_vec());
    assets.insert("config/items.json", ITEMS_CONFIG.as_bytes().to_vec());
    for (path, bytes) in KENT_SPRITES.iter().chain(ITEM_SPRITES).chain(SOUNDS) {
        assets.insert(path, bytes.to_vec());
    }
    for (name, bytes) in BUILTIN_UI_ASSETS {
        assets.insert(&format!("ui/{name}.png"), bytes.to_vec());
    }
    Ok(CharacterPack::from_parts(manifest, definition, assets))
}

/// Creates a registry with all built-in character packs registered.
pub fn builtin_registry() -> Result<CharacterRegistry, PackError> {
    let mut registry = CharacterRegistry::new();
    registry.register_pack(kent_pack()?)?;
    Ok(registry)
}

/// PNG bytes of the tray / window icon (32×32, generated by `tools/gen_assets.py`).
pub fn tray_icon_png() -> &'static [u8] {
    BUILTIN_UI_ASSETS
        .iter()
        .find(|(name, _)| *name == "tray_icon")
        .map(|(_, bytes)| *bytes)
        .expect("tray_icon.png is embedded")
}

#[cfg(test)]
mod tests {
    use super::*;
    use desktop_kents_core::items::categories;
    use desktop_kents_core::state::CharacterState;

    #[test]
    fn builtin_pack_registers_and_validates() {
        let registry = builtin_registry().expect("Kent pack must validate");
        let pack = registry.pack("drunk-kent").expect("pack registered");
        assert_eq!(pack.manifest.name, "Кент-алкаш");
        assert_eq!(pack.manifest.api_version, "1.0");
        let def = &pack.definition;
        assert_eq!(def.name, "Кент");
        for state in CharacterState::ALL {
            let anim = def.animation_for(state);
            assert!(def.animations.contains_key(anim), "missing animation {anim}");
        }
        assert!(def.animations.contains_key("lying"));
    }

    #[test]
    fn drinks_are_registered_and_giveable() {
        let registry = builtin_registry().unwrap();
        let drinks = registry.drink_items();
        let ids: Vec<&str> = drinks.iter().map(|r| r.def.id.as_str()).collect();
        assert_eq!(ids, vec!["beer", "vodka", "cola", "water"]);
        for d in drinks {
            let c = d.def.consumable.as_ref().unwrap();
            assert_eq!(d.def.category, categories::DRINK);
            assert!(c.duration_secs > 0.0);
            let waste = c.waste_item.as_ref().unwrap();
            let w = registry.item(waste).expect("waste item registered");
            assert_eq!(w.def.category, categories::TRASH);
        }
        let beer = registry.item("beer").unwrap();
        assert!(beer.def.consumable.as_ref().unwrap().is_alcoholic);
        let cola = registry.item("cola").unwrap();
        assert!(!cola.def.consumable.as_ref().unwrap().is_alcoholic);
        assert!(registry.item("crumpled_paper").is_some());
    }

    #[test]
    fn embedded_assets_are_present() {
        let registry = builtin_registry().unwrap();
        let pack = registry.pack("drunk-kent").unwrap();
        for (name, anim) in &pack.definition.animations {
            let bytes = pack.asset(&anim.sheet).unwrap_or_else(|| panic!("sheet {name} missing"));
            assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        }
        for (cue, sound) in &pack.definition.sounds {
            let bytes = pack.asset(&sound.file).unwrap_or_else(|| panic!("sound {cue} missing"));
            assert_eq!(&bytes[..4], b"RIFF");
        }
        assert_eq!(&tray_icon_png()[..4], &[0x89, b'P', b'N', b'G']);
    }
}
