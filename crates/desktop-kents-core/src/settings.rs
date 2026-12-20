//! User-facing settings persisted as JSON (14.1) and helper functions for UI scale / world scale.

use crate::behavior::BreakOfferConfig;
use crate::environment::EnvironmentSettings;
use bevy_ecs::prelude::Resource;
use serde::{Deserialize, Serialize};

/// Version of the settings JSON schema.
///
/// * v1 — initial settings;
/// * v2 — larger default character scale for fresh installs (migrated from v1 defaults on load);
/// * v3 — user-adjustable interface scale multiplier (`ui_scale`, default 1.0);
/// * v4 — Environment Awareness settings (`environment`, safe defaults, OCR/CV off).
pub const SETTINGS_SCHEMA_VERSION: u32 = 4;

/// Allowed character scale presets (base world pixels multiplier before DPI scaling).
pub const CHARACTER_SCALE_OPTIONS: [f32; 3] = [1.0, 2.0, 3.0];
/// Allowed interface scale multipliers relative to the DPI-based UI density (1.0 = default).
pub const UI_SCALE_OPTIONS: [f32; 3] = [1.0, 1.5, 2.0];

/// User-facing break request frequency (7.6). Maps onto the pack's `BreakOfferConfig`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreakFrequency {
    Rare,
    #[default]
    Normal,
    Often,
}

impl BreakFrequency {
    pub const ALL: [BreakFrequency; 3] = [
        BreakFrequency::Rare,
        BreakFrequency::Normal,
        BreakFrequency::Often,
    ];

    pub fn label_ru(self) -> &'static str {
        match self {
            BreakFrequency::Rare => "Редко",
            BreakFrequency::Normal => "Обычно",
            BreakFrequency::Often => "Часто",
        }
    }

    /// Resolves chance, cooldown and auto-offer interval from a behavior profile.
    pub fn tuning(self, cfg: &BreakOfferConfig) -> BreakTuning {
        match self {
            BreakFrequency::Rare => BreakTuning {
                chance: cfg.chance_rare,
                cooldown_secs: cfg.cooldown_rare,
                auto_interval_secs: cfg.auto_interval_rare,
            },
            BreakFrequency::Normal => BreakTuning {
                chance: cfg.chance_normal,
                cooldown_secs: cfg.cooldown_normal,
                auto_interval_secs: cfg.auto_interval_normal,
            },
            BreakFrequency::Often => BreakTuning {
                chance: cfg.chance_often,
                cooldown_secs: cfg.cooldown_often,
                auto_interval_secs: cfg.auto_interval_often,
            },
        }
    }
}

/// Concrete break-offer tuning derived from [`BreakFrequency`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreakTuning {
    /// Probability that a finished timer leads to an offer.
    pub chance: f32,
    /// Cooldown after an offer ends before the next offer is considered.
    pub cooldown_secs: f32,
    /// Interval of automatic offers (`<= 0` disables automatic offers).
    pub auto_interval_secs: f32,
}

/// Persistent application settings (`settings.json` / `settings` table in SQLite).
#[derive(Resource, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    pub schema_version: u32,
    /// Register the app for autostart on login (optional, Windows registry Run key).
    pub launch_at_startup: bool,
    pub break_frequency: BreakFrequency,
    /// Character scale preset: 1, 2 or 3 (scales the character, items, bin, bubbles and buttons).
    pub character_scale: f32,
    /// Interface scale multiplier relative to the DPI-based UI density: 1.0, 1.5 or 2.0
    /// (scales panels, menus, settings, tooltips, toasts and all UI text).
    pub ui_scale: f32,
    /// Low-activity mode: caps frame rate / skips idle redraws.
    pub eco_mode: bool,
    pub sound_enabled: bool,
    pub sound_volume: f32,
    /// Offer breaks automatically (in addition to timers).
    pub auto_break_offers: bool,
    /// Environment Awareness (Windows perception) settings.
    pub environment: EnvironmentSettings,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            launch_at_startup: false,
            break_frequency: BreakFrequency::Normal,
            character_scale: 2.0,
            ui_scale: 1.0,
            eco_mode: false,
            sound_enabled: true,
            sound_volume: 0.6,
            auto_break_offers: true,
            environment: EnvironmentSettings::default(),
        }
    }
}

impl GameSettings {
    /// Sets the default scale according to the primary monitor DPI factor.
    pub fn with_dpi(scale_factor: f64) -> Self {
        let dpi = Self::dpi_level(scale_factor);
        Self {
            character_scale: default_character_scale_for_dpi(dpi),
            ..Self::default()
        }
    }

    /// Upgrades settings saved by an older schema version. Settings that still carry an old
    /// default character scale for the current DPI level are moved to the new, larger default;
    /// explicitly chosen values stay untouched.
    pub fn migrated(mut self, dpi_level: f32) -> Self {
        if self.schema_version < 2 {
            let old_default = legacy_default_character_scale(dpi_level);
            if (self.character_scale - old_default).abs() < 1e-3 {
                self.character_scale = default_character_scale_for_dpi_level(dpi_level);
            }
        }
        // v1..v3 → v4: `environment` is filled by serde defaults when absent; keep explicit
        // values if present. All migrations just bump the schema version.
        self.schema_version = SETTINGS_SCHEMA_VERSION;
        self.sanitized()
    }

    /// Clamps all values into valid ranges (used after deserialising user-edited JSON).
    pub fn sanitized(mut self) -> Self {
        self.schema_version = SETTINGS_SCHEMA_VERSION;
        self.sound_volume = if self.sound_volume.is_finite() {
            self.sound_volume.clamp(0.0, 1.0)
        } else {
            Self::default().sound_volume
        };
        let fallback = default_character_scale_for_dpi_level(1.0);
        let nearest = if !self.character_scale.is_finite() {
            fallback
        } else {
            CHARACTER_SCALE_OPTIONS
                .iter()
                .copied()
                .min_by(|a, b| {
                    (a - self.character_scale)
                        .abs()
                        .partial_cmp(&(b - self.character_scale).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .unwrap_or(fallback)
        };
        self.character_scale = nearest;
        let ui_fallback = 1.0;
        self.ui_scale = if !self.ui_scale.is_finite() {
            ui_fallback
        } else {
            UI_SCALE_OPTIONS
                .iter()
                .copied()
                .min_by(|a, b| {
                    (a - self.ui_scale)
                        .abs()
                        .partial_cmp(&(b - self.ui_scale).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .unwrap_or(ui_fallback)
        };
        self.environment = self.environment.clone().sanitized();
        self
    }

    /// Integer UI scale level derived from the monitor DPI factor (13.x).
    ///
    /// `dpi_level = clamp(round(scale_factor), 1, 3)`.
    pub fn dpi_level(scale_factor: f64) -> f32 {
        if !scale_factor.is_finite() {
            return 1.0;
        }
        (scale_factor.round() as f32).clamp(1.0, 3.0)
    }

    /// World scale = character scale × UI (DPI) level. All base-pixel metrics in character packs
    /// are multiplied by this value.
    pub fn world_scale(&self, dpi_level: f32) -> f32 {
        self.character_scale * dpi_level.clamp(1.0, 3.0)
    }
}

/// Default character scale for a fresh install at the given integer DPI level (1..=3).
///
/// The world scale is `character_scale × dpi_level`; these defaults keep the companion at a
/// comfortable physical size: 120 px tall at 100 % (scale 3 × 1), 160 px at 150 % (scale 2 × 2)
/// and 240 px at 200 %+ (scale 2 × 3).
pub fn default_character_scale_for_dpi_level(dpi_level: f32) -> f32 {
    match dpi_level.round() as i32 {
        1 => 3.0,
        2 => 2.0,
        _ => 2.0,
    }
}

/// Default character scale used by settings schema v1 (kept for migration only).
fn legacy_default_character_scale(dpi_level: f32) -> f32 {
    match dpi_level.round() as i32 {
        1 => 2.0,
        _ => 1.0,
    }
}

fn default_character_scale_for_dpi(dpi_level: f32) -> f32 {
    default_character_scale_for_dpi_level(dpi_level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_level_is_integer_between_one_and_three() {
        assert_eq!(GameSettings::dpi_level(1.0), 1.0);
        assert_eq!(GameSettings::dpi_level(1.25), 1.0);
        assert_eq!(GameSettings::dpi_level(1.5), 2.0);
        assert_eq!(GameSettings::dpi_level(2.0), 2.0);
        assert_eq!(GameSettings::dpi_level(2.5), 3.0);
        assert_eq!(GameSettings::dpi_level(4.0), 3.0);
        assert_eq!(GameSettings::dpi_level(f64::NAN), 1.0);
    }

    #[test]
    fn sanitize_clamps_values() {
        let s = GameSettings {
            character_scale: 2.7,
            sound_volume: 9.0,
            ..GameSettings::default()
        }
        .sanitized();
        assert_eq!(s.character_scale, 3.0);
        assert_eq!(s.sound_volume, 1.0);
        let s = GameSettings {
            character_scale: f32::NAN,
            sound_volume: f32::NAN,
            ..GameSettings::default()
        }
        .sanitized();
        assert_eq!(s.character_scale, 3.0, "non-finite scale falls back to the 100% DPI default");
        assert_eq!(s.sound_volume, 0.6);
        // Interface scale snaps to the nearest preset (1x / 1.5x / 2x); non-finite → 1x.
        let ui = GameSettings { ui_scale: 1.3, ..GameSettings::default() }.sanitized();
        assert_eq!(ui.ui_scale, 1.5);
        let ui = GameSettings { ui_scale: 9.0, ..GameSettings::default() }.sanitized();
        assert_eq!(ui.ui_scale, 2.0);
        let ui = GameSettings { ui_scale: f32::NAN, ..GameSettings::default() }.sanitized();
        assert_eq!(ui.ui_scale, 1.0);
    }

    #[test]
    fn fresh_install_defaults_are_sized_for_readability() {
        // 100 % DPI: character_scale 3.0 → world scale 3.0 → sprite 32x40 base → 96x120 px.
        let s = GameSettings::with_dpi(1.0);
        assert_eq!(s.character_scale, 3.0);
        assert_eq!(s.world_scale(GameSettings::dpi_level(1.0)), 3.0);
        // 150 % DPI (level 2): scale 2.0 → world scale 4.0 → 128x160 physical px.
        let s = GameSettings::with_dpi(1.5);
        assert_eq!(s.character_scale, 2.0);
        assert_eq!(s.world_scale(GameSettings::dpi_level(1.5)), 4.0);
        // 250 % → DPI level 3: scale 2.0 → world scale 6.0 → 192x240 physical px.
        let s = GameSettings::with_dpi(2.5);
        assert_eq!(s.character_scale, 2.0);
        assert_eq!(s.world_scale(GameSettings::dpi_level(2.5)), 6.0);
    }

    #[test]
    fn migrated_settings_move_old_defaults_to_the_new_scale() {
        // Schema v1 default at 100 % DPI was 2.0 → migrated to 3.0.
        let legacy = GameSettings {
            schema_version: 1,
            character_scale: 2.0,
            ..GameSettings::default()
        };
        let migrated = legacy.clone().migrated(1.0);
        assert_eq!(migrated.character_scale, 3.0);
        assert_eq!(migrated.schema_version, SETTINGS_SCHEMA_VERSION);
        // v1 default at level 2 was 1.0 → migrated to 2.0.
        let legacy2 = GameSettings {
            schema_version: 1,
            character_scale: 1.0,
            ..GameSettings::default()
        };
        assert_eq!(legacy2.clone().migrated(2.0).character_scale, 2.0);
        // An explicitly chosen non-default scale is kept (1x at 100 % DPI).
        assert_eq!(legacy2.migrated(1.0).character_scale, 1.0);
        // Already current settings are never touched.
        let current = GameSettings {
            schema_version: SETTINGS_SCHEMA_VERSION,
            character_scale: 2.0,
            ..GameSettings::default()
        };
        assert_eq!(current.migrated(1.0).character_scale, 2.0);
        // v2 settings gain the interface scale field with the default 1x on the v3 upgrade.
        let v2 = GameSettings {
            schema_version: 2,
            character_scale: 3.0,
            ..GameSettings::default()
        };
        let upgraded = v2.migrated(1.0);
        assert_eq!(upgraded.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(upgraded.character_scale, 3.0);
        assert_eq!(upgraded.ui_scale, 1.0);
    }

    #[test]
    fn break_frequency_tuning_selects_profile() {
        let cfg = BreakOfferConfig::default();
        let rare = BreakFrequency::Rare.tuning(&cfg);
        let often = BreakFrequency::Often.tuning(&cfg);
        assert!(rare.chance < often.chance);
        assert!(rare.cooldown_secs > often.cooldown_secs);
        assert!(rare.auto_interval_secs > often.auto_interval_secs);
    }

    #[test]
    fn settings_json_roundtrip_with_defaults() {
        let json = r#"{ "character_scale": 3.0, "break_frequency": "often" }"#;
        let s: GameSettings = serde_json::from_str(json).unwrap();
        assert_eq!(s.character_scale, 3.0);
        assert_eq!(s.break_frequency, BreakFrequency::Often);
        assert_eq!(s.schema_version, SETTINGS_SCHEMA_VERSION);
        assert!(s.sound_enabled);
        // Environment Awareness defaults are safe: analysis on, OCR/CV/Privacy off.
        assert!(s.environment.enabled);
        assert!(!s.environment.privacy_mode);
        assert!(!s.environment.ocr_enabled);
        assert!(!s.environment.computer_vision_enabled);
        assert_eq!(s.environment.category_enabled.len(), 11);
    }

    #[test]
    fn environment_settings_survive_v3_to_v4_migration_and_sanitize() {
        // v3 settings JSON has no `environment` field → defaults are attached on deserialization.
        let v3 = r#"{"schema_version": 3, "character_scale": 3.0, "ui_scale": 1.5}"#;
        let parsed: GameSettings = serde_json::from_str(v3).unwrap();
        let migrated = parsed.migrated(1.0);
        assert_eq!(migrated.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(migrated.ui_scale, 1.5);
        assert!(migrated.environment.enabled);
        assert!(!migrated.environment.privacy_mode);
        assert!(!migrated.environment.ocr_enabled);
        assert!(!migrated.environment.computer_vision_enabled);

        // Explicit Environment values (including user rules/ignored apps) are preserved through
        // migration and JSON roundtrip, and sanitised bounds stay valid.
        let mut s = GameSettings::default();
        s.schema_version = 3;
        s.environment.track_active_window = false;
        s.environment.privacy_mode = true;
        s.environment.idle_threshold_secs = 90;
        s.environment.away_threshold_secs = 450;
        s.environment.cycle_category_override("my-tool.exe");
        s.environment.toggle_ignored("bank.exe");
        let json = serde_json::to_string(&s).unwrap();
        let back: GameSettings = serde_json::from_str(&json).unwrap();
        let back = back.migrated(1.0);
        assert_eq!(back.schema_version, SETTINGS_SCHEMA_VERSION);
        assert!(back.environment.privacy_mode);
        assert!(!back.environment.track_active_window);
        assert!(back.environment.is_ignored("bank.exe"));
        assert_eq!(back.environment.classify("my-tool.exe", None), crate::ApplicationCategory::Development);

        // Out-of-range values are clamped by sanitized().
        let bad = GameSettings {
            environment: crate::EnvironmentSettings {
                update_interval_ms: 1,
                idle_threshold_secs: 0,
                away_threshold_secs: 1,
                ..s.environment.clone()
            },
            ..GameSettings::default()
        }
        .sanitized();
        assert!(bad.environment.update_interval_ms >= 250);
        assert!(bad.environment.idle_threshold_secs >= 10);
        assert!(bad.environment.away_threshold_secs >= bad.environment.idle_threshold_secs + 10);
    }
}
