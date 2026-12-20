//! Character packs, manifests and the common character registry (5.1–5.3).
//!
//! A character is described by data files in its own directory:
//!
//! ```text
//! characters/drunk-kent/
//! ├── manifest.json      metadata + API version
//! ├── character.json     needs, behavior, animations, phrases, panel
//! ├── sprites/           sprite sheets (PNG)
//! └── config/            items and other tuning files referenced by the pack
//! ```
//!
//! Built-in characters and external data-only packs use the same [`CharacterPack`] type and are
//! registered through [`CharacterRegistry`]. The game engine never refers to a concrete character
//! id: it reads definitions from this registry.

use crate::behavior::{state_key, BehaviorProfile};
use crate::environment::CharacterEnvironmentProfile;
use crate::items::ItemDef;
use crate::needs::{NeedDefinition, STANDARD_NEEDS};
use crate::personality::{
    DialogueConfig, HabitsConfig, MemoryConfig, MoodConfig, PersonalityConfig, SocialConfig,
};
use crate::state::CharacterState;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// Version of the character pack API supported by this build.
pub const API_VERSION: &str = "1.0";
/// Major version of the character pack API supported by this build.
pub const SUPPORTED_API_MAJOR: u32 = 1;

/// Returns true when a pack's `api_version` is compatible with this build (same major version).
pub fn api_version_compatible(version: &str) -> bool {
    let mut parts = version.trim().split('.');
    let major = parts.next().and_then(|p| p.parse::<u32>().ok());
    matches!(major, Some(m) if m == SUPPORTED_API_MAJOR)
}

/// `manifest.json` of a character pack (5.3).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CharacterManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    /// Optional WASM behavior module. `None` = data-driven character using engine capabilities.
    #[serde(default)]
    pub entry: Option<String>,
    /// Directory inside the pack that holds assets; `"."` or `""` means the pack root.
    #[serde(default = "default_assets_dir")]
    pub assets: String,
    pub api_version: String,
    /// Declared permissions for future sandboxed modules. Data-only packs must not request any.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// Ids of other packs this pack depends on (informational in v1, validated by the loader).
    #[serde(default)]
    pub dependencies: Vec<String>,
}

fn default_assets_dir() -> String {
    ".".to_string()
}

/// One animation clip: a horizontal sprite sheet with `frames` frames of equal size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationDef {
    /// Path to the sprite sheet relative to the pack assets directory.
    pub sheet: String,
    pub frame_width: u32,
    pub frame_height: u32,
    pub frames: u32,
    pub fps: f32,
    #[serde(default = "default_true")]
    pub looping: bool,
}

fn default_true() -> bool {
    true
}

/// Base sprite metrics (scale 1) of a character.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpriteSpec {
    pub width: f32,
    pub height: f32,
    /// Width of the soft ground shadow in base pixels. `None` = 60% of width.
    #[serde(default)]
    pub shadow_width: Option<f32>,
}

/// Phrase categories (begging, talk, pet, angry, break_offers, ...) with candidate lines.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Phrases {
    #[serde(flatten)]
    pub categories: BTreeMap<String, Vec<String>>,
}

impl Phrases {
    pub fn get(&self, category: &str) -> Option<&[String]> {
        self.categories
            .get(category)
            .map(|v| v.as_slice())
            .filter(|v| !v.is_empty())
    }

    pub fn has_category(&self, category: &str) -> bool {
        self.get(category).is_some()
    }
}

fn default_drinks_label() -> String {
    "Выпито алкоголя".to_string()
}

/// Configuration of the character stats panel (12.2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelConfig {
    /// Ordered list of need ids shown in the panel. Empty = all defined needs in file order.
    pub needs: Vec<String>,
    pub show_total_drinks: bool,
    pub drinks_label: String,
}

impl Default for PanelConfig {
    fn default() -> Self {
        Self {
            needs: Vec::new(),
            show_total_drinks: true,
            drinks_label: default_drinks_label(),
        }
    }
}

/// Sound mapping entry (sound cue name → WAV file + volume).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SoundDef {
    pub file: String,
    #[serde(default = "default_one")]
    pub volume: f32,
}

fn default_one() -> f32 {
    1.0
}

fn default_state_animations() -> BTreeMap<CharacterState, String> {
    BTreeMap::from([
        (CharacterState::Idle, "idle".to_string()),
        (CharacterState::Walking, "walk".to_string()),
        (CharacterState::Drinking, "drink".to_string()),
        (CharacterState::Sleeping, "sleeping".to_string()),
        (CharacterState::Angry, "angry".to_string()),
        (CharacterState::Begging, "begging".to_string()),
        (CharacterState::Playing, "happy".to_string()),
        (CharacterState::Working, "working".to_string()),
        (CharacterState::Interacting, "interacting".to_string()),
        (CharacterState::Resting, "sit".to_string()),
    ])
}

/// Full definition of a character (`character.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharacterDefinition {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub sprite: SpriteSpec,
    #[serde(default)]
    pub animations: BTreeMap<String, AnimationDef>,
    /// Which animation clip plays in each FSM state.
    #[serde(default = "default_state_animations")]
    pub state_animations: BTreeMap<CharacterState, String>,
    #[serde(default)]
    pub needs: Vec<NeedDefinition>,
    #[serde(default)]
    pub behavior: BehaviorProfile,
    /// Personality & Memory System sections (all optional, safe defaults).
    #[serde(default)]
    pub personality: PersonalityConfig,
    #[serde(default)]
    pub mood: MoodConfig,
    #[serde(default)]
    pub social: SocialConfig,
    #[serde(default)]
    pub memory: MemoryConfig,
    #[serde(default)]
    pub habits: HabitsConfig,
    #[serde(default)]
    pub dialogue: DialogueConfig,
    /// Environment Awareness character preferences (interests, soft modifiers, window poses).
    #[serde(default)]
    pub environment: CharacterEnvironmentProfile,
    #[serde(default)]
    pub phrases: Phrases,
    #[serde(default)]
    pub panel: PanelConfig,
    /// Item definitions shipped with the pack.
    #[serde(default)]
    pub items: Vec<ItemDef>,
    #[serde(default)]
    pub sounds: BTreeMap<String, SoundDef>,
}

impl CharacterDefinition {
    /// Animation name for a state, falling back to `idle`.
    pub fn animation_for(&self, state: CharacterState) -> &str {
        self.state_animations
            .get(&state)
            .map(String::as_str)
            .filter(|name| self.animations.contains_key(*name))
            .unwrap_or("idle")
    }

    pub fn animation(&self, name: &str) -> Option<&AnimationDef> {
        self.animations.get(name)
    }

    pub fn need_defs(&self) -> &[NeedDefinition] {
        &self.needs
    }

    /// Ordered panel entries: `(need_id, display name)`.
    pub fn panel_needs(&self) -> Vec<(&str, &str)> {
        let wanted: Vec<&str> = if self.panel.needs.is_empty() {
            self.needs.iter().map(|n| n.id.as_str()).collect()
        } else {
            self.panel.needs.iter().map(String::as_str).collect()
        };
        wanted
            .into_iter()
            .filter_map(|id| {
                self.needs
                    .iter()
                    .find(|n| n.id == id)
                    .map(|n| (n.id.as_str(), n.name.as_str()))
            })
            .collect()
    }
}

/// All files of a pack (asset path → bytes). Paths use `/` separators and are relative.
#[derive(Clone, Debug, Default)]
pub struct AssetStore {
    pub files: BTreeMap<String, Vec<u8>>,
}

impl AssetStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Normalises a relative asset path; returns `None` for absolute or parent-traversing paths.
    pub fn normalize_path(path: &str) -> Option<String> {
        let replaced = path.replace('\\', "/");
        let trimmed = replaced.trim_start_matches("./");
        if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains(':') {
            return None;
        }
        let mut parts = Vec::new();
        for comp in Path::new(trimmed).components() {
            match comp {
                Component::Normal(p) => parts.push(p.to_str()?.to_string()),
                Component::CurDir => {}
                _ => return None,
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("/"))
        }
    }

    pub fn insert(&mut self, path: &str, bytes: Vec<u8>) -> bool {
        if let Some(normalized) = Self::normalize_path(path) {
            self.files.insert(normalized, bytes);
            true
        } else {
            false
        }
    }

    /// Looks up a file with a safe normalised path.
    pub fn get(&self, path: &str) -> Option<&[u8]> {
        let normalized = Self::normalize_path(path)?;
        self.files.get(&normalized).map(Vec::as_slice)
    }

    pub fn contains(&self, path: &str) -> bool {
        self.get(path).is_some()
    }

    /// Loads all files below `dir` (recursively). Symlinks are skipped to avoid escaping the pack.
    pub fn from_dir(dir: &Path) -> std::io::Result<Self> {
        let mut store = Self::new();
        store.load_dir_recursive(dir, "")?;
        Ok(store)
    }

    fn load_dir_recursive(&mut self, dir: &Path, prefix: &str) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if file_type.is_dir() {
                self.load_dir_recursive(&entry.path(), &rel)?;
            } else if file_type.is_file() {
                if let Some(normalized) = Self::normalize_path(&rel) {
                    self.files.insert(normalized, std::fs::read(entry.path())?);
                }
            }
        }
        Ok(())
    }

    /// Builds a store from embedded `(path, bytes)` pairs.
    pub fn from_embedded(files: &[(&str, &[u8])]) -> Self {
        let mut store = Self::new();
        for (path, bytes) in files {
            store.insert(path, bytes.to_vec());
        }
        store
    }

    /// Resolves the directory prefix configured in the manifest (`"."` → pack root).
    pub fn resolve_asset_relative(&self, assets_dir: &str, path: &str) -> Option<String> {
        let dir = assets_dir.trim().trim_matches('/');
        let rel = path.trim().replace('\\', "/");
        let combined = if dir.is_empty() || dir == "." {
            rel
        } else {
            format!("{dir}/{rel}")
        };
        Self::normalize_path(&combined)
    }

    pub fn asset_bytes(&self, assets_dir: &str, path: &str) -> Option<&[u8]> {
        let key = self.resolve_asset_relative(assets_dir, path)?;
        self.files.get(&key).map(Vec::as_slice)
    }
}

/// A character pack: manifest + definition + packed assets. This is the unit registered in the
/// [`CharacterRegistry`] by built-in characters and by the external pack loader.
#[derive(Clone, Debug)]
pub struct CharacterPack {
    pub manifest: CharacterManifest,
    pub definition: CharacterDefinition,
    pub assets: AssetStore,
}

impl CharacterPack {
    pub fn from_embedded(
        manifest_json: &str,
        definition_json: &str,
        files: &[(&str, &[u8])],
    ) -> Result<Self, PackError> {
        let manifest: CharacterManifest = serde_json::from_str(manifest_json)
            .map_err(|e| PackError::Invalid(format!("manifest.json: {e}")))?;
        let definition: CharacterDefinition = serde_json::from_str(definition_json)
            .map_err(|e| PackError::Invalid(format!("character.json: {e}")))?;
        Ok(Self {
            manifest,
            definition,
            assets: AssetStore::from_embedded(files),
        })
    }

    /// Loads a pack from a directory. Item/config files are merged into the asset store by the
    /// caller (see the plugins crate, which enforces size limits and validates the manifest first).
    pub fn from_parts(
        manifest: CharacterManifest,
        definition: CharacterDefinition,
        assets: AssetStore,
    ) -> Self {
        Self {
            manifest,
            definition,
            assets,
        }
    }

    /// Asset bytes for a path relative to the manifest's `assets` directory.
    pub fn asset(&self, relative_path: &str) -> Option<&[u8]> {
        self.assets
            .asset_bytes(&self.manifest.assets, relative_path)
    }
}

/// Item definition together with the pack that registered it.
#[derive(Clone, Debug)]
pub struct RegisteredItem {
    pub pack_id: String,
    pub def: ItemDef,
}

/// Reason why a pack could not be registered.
#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("invalid character pack: {0}")]
    Invalid(String),
    #[error("character id '{0}' is already registered")]
    DuplicateId(String),
    #[error("item id '{0}' is already registered by pack '{1}'")]
    DuplicateItem(String, String),
    #[error("character pack requires unsupported API version '{0}' (this build supports {1})")]
    ApiIncompatible(String, String),
    #[error("character pack validation failed: {}", .0.join("; "))]
    Validation(Vec<String>),
}

/// Registry of all known characters and items. The UI and engine read definitions from here and
/// never hard-code a character id.
#[derive(Clone, Debug, Default)]
pub struct CharacterRegistry {
    packs: BTreeMap<String, CharacterPack>,
    items: BTreeMap<String, RegisteredItem>,
}

impl CharacterRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates and registers a pack. On error the registry is left unchanged.
    pub fn register_pack(&mut self, pack: CharacterPack) -> Result<(), PackError> {
        let id = pack.manifest.id.clone();
        validate_manifest(&pack.manifest)?;
        if self.packs.contains_key(&id) {
            return Err(PackError::DuplicateId(id));
        }
        let mut errors = validate_definition(&pack);
        for item in &pack.definition.items {
            if let Some(existing) = self.items.get(&item.id) {
                errors.push(format!(
                    "item '{}' is already registered by pack '{}'",
                    item.id, existing.pack_id
                ));
            }
        }
        if !errors.is_empty() {
            return Err(PackError::Validation(errors));
        }
        for item in &pack.definition.items {
            self.items.insert(
                item.id.clone(),
                RegisteredItem {
                    pack_id: pack.manifest.id.clone(),
                    def: item.clone(),
                },
            );
        }
        self.packs.insert(id, pack);
        Ok(())
    }

    pub fn pack(&self, id: &str) -> Option<&CharacterPack> {
        self.packs.get(id)
    }

    pub fn packs(&self) -> impl Iterator<Item = &CharacterPack> {
        self.packs.values()
    }

    pub fn pack_ids(&self) -> Vec<String> {
        self.packs.keys().cloned().collect()
    }

    pub fn item(&self, def_id: &str) -> Option<&RegisteredItem> {
        self.items.get(def_id)
    }

    pub fn items(&self) -> impl Iterator<Item = &RegisteredItem> {
        self.items.values()
    }

    /// Items that can be handed to a character through "Дать напиток" (drinks only, in pack order).
    pub fn drink_items(&self) -> Vec<&RegisteredItem> {
        self.packs
            .values()
            .flat_map(|p| p.definition.items.iter())
            .filter(|d| d.is_drink() && d.can_be_given())
            .map(|d| self.items.get(&d.id).expect("registered item"))
            .collect()
    }
}

/// Validates manifest syntax/semantics independently of a registry.
pub fn validate_manifest(manifest: &CharacterManifest) -> Result<(), PackError> {
    let mut errors = Vec::new();
    if manifest.id.is_empty() || manifest.id.len() > 64 {
        errors.push("manifest.id must contain 1..=64 characters".to_string());
    }
    if !manifest
        .id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        || !manifest
            .id
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false)
    {
        errors.push(format!(
            "manifest.id '{}' must be lowercase latin letters, digits, '-' or '_' and start alphanumeric",
            manifest.id
        ));
    }
    if manifest.name.trim().is_empty() {
        errors.push("manifest.name must not be empty".to_string());
    }
    if manifest.version.trim().is_empty() {
        errors.push("manifest.version must not be empty".to_string());
    }
    if !api_version_compatible(&manifest.api_version) {
        return Err(PackError::ApiIncompatible(
            manifest.api_version.clone(),
            API_VERSION.to_string(),
        ));
    }
    if let Some(assets) = AssetStore::normalize_path(&manifest.assets) {
        if assets.contains("..") {
            errors.push("manifest.assets must stay inside the pack directory".to_string());
        }
    } else if !(manifest.assets.trim().is_empty() || manifest.assets.trim() == ".") {
        errors.push("manifest.assets is not a safe relative path".to_string());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(PackError::Validation(errors))
    }
}

/// Validates a pack definition against its manifest and assets.
pub fn validate_definition(pack: &CharacterPack) -> Vec<String> {
    let mut errors = Vec::new();
    let def = &pack.definition;

    if def.id != pack.manifest.id {
        errors.push(format!(
            "character.json id '{}' does not match manifest id '{}'",
            def.id, pack.manifest.id
        ));
    }
    if def.name.trim().is_empty() {
        errors.push("character name must not be empty".to_string());
    }
    if def.sprite.width <= 0.0 || def.sprite.height <= 0.0 {
        errors.push("sprite.width and sprite.height must be positive".to_string());
    }

    // Animations referenced by states.
    for state in CharacterState::ALL {
        match def.state_animations.get(&state) {
            Some(anim_name) => {
                if !def.animations.contains_key(anim_name) {
                    errors.push(format!(
                        "state '{}' references missing animation '{anim_name}'",
                        state_key(state)
                    ));
                }
            }
            None => errors.push(format!(
                "state_animations has no entry for state '{}'",
                state_key(state)
            )),
        }
    }
    for (name, anim) in &def.animations {
        if anim.frame_width == 0 || anim.frame_height == 0 || anim.frames == 0 {
            errors.push(format!("animation '{name}' has zero frame size or frame count"));
        }
        if !(anim.fps.is_finite() && anim.fps > 0.0) {
            errors.push(format!("animation '{name}' has invalid fps"));
        }
        if pack.asset(&anim.sheet).is_none() {
            errors.push(format!(
                "animation '{name}' sheet '{}' is missing in pack assets",
                anim.sheet
            ));
        }
    }

    // Needs.
    let mut need_ids: BTreeSet<&str> = BTreeSet::new();
    for need in &def.needs {
        if need.id.trim().is_empty() {
            errors.push("need id must not be empty".to_string());
        }
        if !need_ids.insert(need.id.as_str()) {
            errors.push(format!("duplicate need id '{}'", need.id));
        }
        if need.min >= need.max {
            errors.push(format!("need '{}' has min >= max", need.id));
        }
        if need.initial < need.min || need.initial > need.max {
            errors.push(format!(
                "need '{}' initial value {} is outside [{}; {}]",
                need.id, need.initial, need.min, need.max
            ));
        }
        if !need.rate_per_minute.is_finite() {
            errors.push(format!("need '{}' has non-finite rate_per_minute", need.id));
        }
        for (i, th) in need.thresholds.iter().enumerate() {
            if !th.value.is_finite() || th.hysteresis < 0.0 {
                errors.push(format!("need '{}' threshold #{i} is invalid", need.id));
            }
        }
    }
    for required in STANDARD_NEEDS {
        if !need_ids.contains(required) {
            errors.push(format!(
                "standard need '{required}' is not defined in the character (see docs/CHARACTER_FORMAT.md)"
            ));
        }
    }
    let has_need = |id: &str| need_ids.contains(id);

    // Panel.
    for panel_need in &def.panel.needs {
        if !has_need(panel_need) {
            errors.push(format!(
                "panel.needs references unknown need '{panel_need}'"
            ));
        }
    }
    if def.panel.show_total_drinks && def.panel.drinks_label.trim().is_empty() {
        errors.push("panel.drinks_label must not be empty".to_string());
    }

    // Behavior.
    let behavior = &def.behavior;
    if behavior.options.is_empty() {
        errors.push("behavior.options must not be empty".to_string());
    }
    for (i, opt) in behavior.options.iter().enumerate() {
        if !opt.state.is_selectable() {
            errors.push(format!(
                "behavior option #{i} uses engine-managed state '{}'",
                state_key(opt.state)
            ));
        }
        if !(opt.weight.is_finite() && opt.weight >= 0.0) {
            errors.push(format!("behavior option #{i} has invalid weight"));
        }
        for cond in &opt.conditions {
            if !has_need(&cond.need) {
                errors.push(format!(
                    "behavior option #{i} condition references unknown need '{}'",
                    cond.need
                ));
            }
            if let (Some(min), Some(max)) = (cond.min, cond.max) {
                if min > max {
                    errors.push(format!("behavior option #{i} has condition min > max"));
                }
            }
        }
        for modifier in &opt.modifiers {
            if !has_need(&modifier.need) {
                errors.push(format!(
                    "behavior option #{i} modifier references unknown need '{}'",
                    modifier.need
                ));
            }
            if !(modifier.factor.is_finite() && modifier.factor >= 0.0) {
                errors.push(format!("behavior option #{i} has invalid modifier factor"));
            }
        }
        if let Some([min, max]) = opt.duration {
            if min < 0.0 || min > max || !min.is_finite() || !max.is_finite() {
                errors.push(format!("behavior option #{i} has invalid duration range"));
            }
        }
    }
    let mut last = f32::NEG_INFINITY;
    for (i, t) in behavior.irritation_thresholds.iter().enumerate() {
        if *t <= last {
            errors.push(format!(
                "behavior.irritation_thresholds must be strictly ascending (index {i})"
            ));
        }
        if *t < 0.0 || *t > 100.0 {
            errors.push(format!(
                "behavior.irritation_thresholds[{i}] must be within 0..=100"
            ));
        }
        last = *t;
    }
    if behavior.anger_exit_threshold < 0.0
        || behavior.anger_exit_threshold > behavior.irritation_thresholds[2]
    {
        errors.push(
            "behavior.anger_exit_threshold must be within [0; irritation_thresholds[2]]".to_string(),
        );
    }
    for (state, rates) in &behavior.state_need_rates {
        for need in rates.keys() {
            if !has_need(need) {
                errors.push(format!(
                    "state_need_rates for '{}' references unknown need '{need}'",
                    state_key(*state)
                ));
            }
        }
    }
    for (state, dur) in &behavior.state_durations {
        if dur[0] < 0.0 || dur[0] > dur[1] || !dur[0].is_finite() || !dur[1].is_finite() {
            errors.push(format!(
                "state_durations for '{}' is invalid",
                state_key(*state)
            ));
        }
    }
    for delta_list in [&behavior.feed_effect, &behavior.talk_effect, &behavior.pet_effect] {
        for d in delta_list {
            if !has_need(&d.need) {
                errors.push(format!(
                    "interaction effect references unknown need '{}'",
                    d.need
                ));
            }
        }
    }
    if behavior.pranks.weights.is_empty() {
        errors.push("behavior.pranks.weights must not be empty".to_string());
    }
    if behavior.pranks.interval[0] < 0.0 || behavior.pranks.interval[0] > behavior.pranks.interval[1] {
        errors.push("behavior.pranks.interval is invalid".to_string());
    }
    if behavior.work.chance < 0.0 || behavior.work.chance > 1.0 {
        errors.push("behavior.work.chance must be within 0..=1".to_string());
    }
    if behavior.breaks.chance_rare < 0.0
        || behavior.breaks.chance_rare > 1.0
        || behavior.breaks.chance_normal < 0.0
        || behavior.breaks.chance_normal > 1.0
        || behavior.breaks.chance_often < 0.0
        || behavior.breaks.chance_often > 1.0
    {
        errors.push("behavior.breaks chances must be within 0..=1".to_string());
    }
    if behavior.movement.walk_speed <= 0.0 {
        errors.push("behavior.movement.walk_speed must be positive".to_string());
    }

    // Personality, mood, social, memory, habits and dialogue sections.
    crate::personality::validate_sections(def, &mut errors);

    // Environment Awareness character profile.
    let animation_names: Vec<String> = def.animations.keys().cloned().collect();
    crate::environment::validate_character_environment_profile(
        &def.environment,
        &animation_names,
        &mut errors,
    );

    // Items.
    let mut item_ids: BTreeSet<&str> = BTreeSet::new();
    for item in &def.items {
        if item.id.trim().is_empty() {
            errors.push("item id must not be empty".to_string());
        }
        if !item_ids.insert(item.id.as_str()) {
            errors.push(format!("duplicate item id '{}' in pack", item.id));
        }
        if item.category.trim().is_empty() {
            errors.push(format!("item '{}' has empty category", item.id));
        }
        if item.size[0] <= 0.0 || item.size[1] <= 0.0 {
            errors.push(format!("item '{}' has non-positive size", item.id));
        }
        if pack.asset(&item.sprite).is_none() {
            errors.push(format!(
                "item '{}' sprite '{}' is missing in pack assets",
                item.id, item.sprite
            ));
        }
        if let Some(c) = &item.consumable {
            if !(c.duration_secs.is_finite() && c.duration_secs > 0.0) {
                errors.push(format!("item '{}' consumable duration must be positive", item.id));
            }
            if c.animation.trim().is_empty() {
                errors.push(format!("item '{}' consumable animation is empty", item.id));
            }
            for e in &c.effects {
                if !has_need(&e.need) {
                    errors.push(format!(
                        "item '{}' effect references unknown need '{}'",
                        item.id, e.need
                    ));
                }
            }
            if let Some(c) = &item.consumable {
                if c.waste_count > 10 && c.waste_item.is_some() {
                    errors.push(format!(
                        "item '{}' waste_count is unreasonably large",
                        item.id
                    ));
                }
            }
        }
    }
    // waste_item references are validated after the full id set is known (a waste item may be
    // declared after the drink that references it).
    for item in &def.items {
        if let Some(c) = &item.consumable {
            if let Some(waste) = &c.waste_item {
                if !item_ids.contains(waste.as_str()) {
                    let msg = format!(
                        "item '{}' references missing waste_item '{waste}'",
                        item.id
                    );
                    if !errors.contains(&msg) {
                        errors.push(msg);
                    }
                }
            }
        }
    }

    // Manifest entry (WASM) existence check.
    if let Some(entry) = &pack.manifest.entry {
        if !entry.trim().is_empty() && pack.asset(entry).is_none() {
            errors.push(format!("manifest.entry '{entry}' is missing in pack assets"));
        }
    }

    errors
}

/// Helper for tests: builds a minimal registry from an embedded pack.
pub fn register_embedded_pack(
    registry: &mut CharacterRegistry,
    manifest_json: &str,
    definition_json: &str,
    files: &[(&str, &[u8])],
) -> Result<(), PackError> {
    let pack = CharacterPack::from_embedded(manifest_json, definition_json, files)?;
    registry.register_pack(pack)
}

/// Reads a pack from a directory without validating (used by the plugins crate after it has
/// validated the manifest and enforced file limits).
pub fn read_pack_dir(dir: &Path) -> Result<CharacterPack, PackError> {
    let manifest_path = dir.join("manifest.json");
    let definition_path = dir.join("character.json");
    let manifest_json = std::fs::read_to_string(&manifest_path)
        .map_err(|e| PackError::Invalid(format!("cannot read manifest.json: {e}")))?;
    let manifest: CharacterManifest = serde_json::from_str(&manifest_json)
        .map_err(|e| PackError::Invalid(format!("manifest.json: {e}")))?;
    validate_manifest(&manifest)?;
    let definition_json = std::fs::read_to_string(&definition_path)
        .map_err(|e| PackError::Invalid(format!("cannot read character.json: {e}")))?;
    let definition: CharacterDefinition = serde_json::from_str(&definition_json)
        .map_err(|e| PackError::Invalid(format!("character.json: {e}")))?;
    let assets = AssetStore::from_dir(dir)
        .map_err(|e| PackError::Invalid(format!("cannot read pack assets: {e}")))?;
    Ok(CharacterPack::from_parts(manifest, definition, assets))
}

/// Absolute path of a pack file (for diagnostics).
pub fn pack_file_path(dir: &Path, relative: &str) -> PathBuf {
    dir.join(relative)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_version_compatibility() {
        assert!(api_version_compatible("1.0"));
        assert!(api_version_compatible("1.7"));
        assert!(!api_version_compatible("2.0"));
        assert!(!api_version_compatible("0.9"));
        assert!(!api_version_compatible("abc"));
    }

    #[test]
    fn asset_path_normalization_blocks_traversal() {
        assert_eq!(
            AssetStore::normalize_path("./sprites\\idle.png"),
            Some("sprites/idle.png".to_string())
        );
        assert_eq!(AssetStore::normalize_path("../secret.txt"), None);
        assert_eq!(AssetStore::normalize_path("/etc/passwd"), None);
        assert_eq!(AssetStore::normalize_path("C:\\Windows\\win.ini"), None);
        assert_eq!(AssetStore::normalize_path(""), None);
    }

    #[test]
    fn embedded_pack_lookup() {
        let store = AssetStore::from_embedded(&[("sprites/idle.png", b"abc")]);
        assert_eq!(store.asset_bytes(".", "sprites/idle.png"), Some(&b"abc"[..]));
        assert_eq!(store.asset_bytes(".", "../sprites/idle.png"), None);
    }

    #[test]
    fn manifest_validation() {
        let manifest = CharacterManifest {
            id: "drunk-kent".into(),
            name: "Кент".into(),
            version: "1.0.0".into(),
            author: "Desktop Kents".into(),
            description: String::new(),
            entry: None,
            assets: ".".into(),
            api_version: "1.0".into(),
            permissions: vec![],
            dependencies: vec![],
        };
        assert!(validate_manifest(&manifest).is_ok());
        let mut bad = manifest.clone();
        bad.id = "Bad Id!".into();
        assert!(validate_manifest(&bad).is_err());
        let mut bad_api = manifest.clone();
        bad_api.api_version = "2.0".into();
        assert!(matches!(
            validate_manifest(&bad_api),
            Err(PackError::ApiIncompatible(_, _))
        ));
    }
}
