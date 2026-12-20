//! Serializable world snapshot (14). The engine builds a [`WorldSave`] from ECS state and restores
//! the ECS world from it; the storage crate persists it in SQLite inside a transaction.

use crate::components::{CharacterBrain, Facing, ItemSource};
use crate::needs::Needs;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

/// Current snapshot format version. Bump together with a migration.
///
/// * v1 — characters, items, timers (original format).
/// * v2 — optional lenient personality/mood/relationship/memory/habits/social profile fields on
///   each character (absent in v1 snapshots; parsed per field with safe defaults).
/// * v3 — optional aggregated Environment Awareness history (`environment`); never stores open
///   windows, titles, key input or screen content.
pub const SAVE_FORMAT_VERSION: u32 = 3;

/// Errors returned when a snapshot is structurally invalid.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SaveError {
    #[error("unsupported save format version {found} (this build supports {supported})")]
    UnsupportedVersion { found: u32, supported: u32 },
    #[error("invalid save data: {0}")]
    Invalid(String),
}

/// Persisted state of one character (position, needs, brain and personal profile).
///
/// The personality-related fields are stored as untyped JSON values and parsed one by one by the
/// engine, so a corrupted or outdated personal field falls back to the pack defaults without
/// invalidating the whole world snapshot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CharacterSave {
    pub instance_id: String,
    pub pack_id: String,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub facing: Facing,
    pub needs: Needs,
    pub brain: CharacterBrain,
    /// Lenient personal profile fields (snapshot v2+; `None` in v1 saves = defaults on load).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personality: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mood: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relationship: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memories: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub habits: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub social: Option<Value>,
}

/// Persisted state of one floor item (only `Normal` items are saved).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemSave {
    pub instance_id: String,
    pub def_id: String,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub vx: f32,
    #[serde(default)]
    pub vy: f32,
    #[serde(default)]
    pub on_ground: bool,
    #[serde(default)]
    pub given_for: Option<String>,
    #[serde(default = "default_item_source")]
    pub source: ItemSource,
}

fn default_item_source() -> ItemSource {
    ItemSource::Loaded
}

/// Persisted active timer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimerSave {
    pub id: String,
    pub label: String,
    pub duration_secs: f32,
    pub remaining_secs: f32,
}

/// Complete world snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldSave {
    pub format_version: u32,
    pub saved_at_unix: u64,
    pub world_time: f64,
    #[serde(default)]
    pub characters: Vec<CharacterSave>,
    #[serde(default)]
    pub items: Vec<ItemSave>,
    #[serde(default)]
    pub timers: Vec<TimerSave>,
    /// Aggregated Environment Awareness history (snapshot v3+; leniently parsed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<Value>,
}

impl Default for WorldSave {
    fn default() -> Self {
        Self::new(0.0, 0)
    }
}

impl WorldSave {
    pub fn new(world_time: f64, saved_at_unix: u64) -> Self {
        Self {
            format_version: SAVE_FORMAT_VERSION,
            saved_at_unix,
            world_time,
            characters: Vec::new(),
            items: Vec::new(),
            timers: Vec::new(),
            environment: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.characters.is_empty() && self.items.is_empty() && self.timers.is_empty()
    }

    /// Structural validation: format version, finite numbers, unique ids.
    pub fn validate(&self) -> Result<(), SaveError> {
        if self.format_version != SAVE_FORMAT_VERSION {
            return Err(SaveError::UnsupportedVersion {
                found: self.format_version,
                supported: SAVE_FORMAT_VERSION,
            });
        }
        if !self.world_time.is_finite() || self.world_time < 0.0 {
            return Err(SaveError::Invalid("world_time must be finite and non-negative".into()));
        }
        let mut character_ids = BTreeSet::new();
        for ch in &self.characters {
            if ch.instance_id.trim().is_empty() {
                return Err(SaveError::Invalid("character with empty instance_id".into()));
            }
            if ch.pack_id.trim().is_empty() {
                return Err(SaveError::Invalid(format!(
                    "character '{}' has empty pack_id",
                    ch.instance_id
                )));
            }
            if !character_ids.insert(ch.instance_id.as_str()) {
                return Err(SaveError::Invalid(format!(
                    "duplicate character instance_id '{}'",
                    ch.instance_id
                )));
            }
            if !(ch.x.is_finite() && ch.y.is_finite()) {
                return Err(SaveError::Invalid(format!(
                    "character '{}' has non-finite coordinates",
                    ch.instance_id
                )));
            }
            for (k, v) in &ch.needs.values {
                if !v.is_finite() {
                    return Err(SaveError::Invalid(format!(
                        "character '{}' has non-finite need '{k}'",
                        ch.instance_id
                    )));
                }
            }
        }
        let mut item_ids = BTreeSet::new();
        for item in &self.items {
            if item.instance_id.trim().is_empty() || item.def_id.trim().is_empty() {
                return Err(SaveError::Invalid("item with empty instance_id or def_id".into()));
            }
            if !item_ids.insert(item.instance_id.as_str()) {
                return Err(SaveError::Invalid(format!(
                    "duplicate item instance_id '{}'",
                    item.instance_id
                )));
            }
            if !(item.x.is_finite() && item.y.is_finite() && item.vx.is_finite() && item.vy.is_finite())
            {
                return Err(SaveError::Invalid(format!(
                    "item '{}' has non-finite coordinates or velocity",
                    item.instance_id
                )));
            }
        }
        for timer in &self.timers {
            if timer.id.trim().is_empty() {
                return Err(SaveError::Invalid("timer with empty id".into()));
            }
            if !(timer.duration_secs.is_finite()
                && timer.duration_secs > 0.0
                && timer.remaining_secs.is_finite()
                && timer.remaining_secs >= 0.0)
            {
                return Err(SaveError::Invalid(format!(
                    "timer '{}' has invalid duration",
                    timer.id
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Vec2;

    fn sample_save() -> WorldSave {
        let mut brain = CharacterBrain::default();
        brain.state = crate::CharacterState::Sleeping;
        brain.pending_drink = Some(crate::components::PendingDrink {
            def_id: "beer".into(),
            item_instance: "item-1".into(),
            phase: crate::components::PendingDrinkPhase::Placed,
            target_pos: Vec2::new(100.0, 900.0),
            duration: 2.4,
            remaining: 0.0,
        });
        let mut save = WorldSave::new(123.5, 1_700_000_000);
        save.characters.push(CharacterSave {
            instance_id: "kent-1".into(),
            pack_id: "drunk-kent".into(),
            x: 100.0,
            y: 1028.0,
            facing: Facing::Left,
            needs: Needs::default(),
            brain,
            ..Default::default()
        });
        save.items.push(ItemSave {
            instance_id: "item-1".into(),
            def_id: "beer".into(),
            x: 180.0,
            y: 1028.0,
            vx: 10.0,
            vy: 0.0,
            on_ground: true,
            given_for: Some("kent-1".into()),
            source: ItemSource::Given,
        });
        save.timers.push(TimerSave {
            id: "timer-1".into(),
            label: "Отчёт".into(),
            duration_secs: 300.0,
            remaining_secs: 120.0,
        });
        save
    }

    #[test]
    fn snapshot_json_roundtrip_and_validation() {
        let save = sample_save();
        save.validate().unwrap();
        let json = serde_json::to_string(&save).unwrap();
        let back: WorldSave = serde_json::from_str(&json).unwrap();
        assert_eq!(save, back);
    }

    #[test]
    fn validation_rejects_bad_versions_and_duplicates() {
        let mut save = sample_save();
        save.format_version = 99;
        assert!(matches!(
            save.validate(),
            Err(SaveError::UnsupportedVersion { found: 99, .. })
        ));

        let mut save = sample_save();
        let dup = save.characters[0].clone();
        save.characters.push(dup);
        assert!(matches!(save.validate(), Err(SaveError::Invalid(_))));

        let mut save = sample_save();
        save.items[0].x = f32::NAN;
        assert!(matches!(save.validate(), Err(SaveError::Invalid(_))));
    }
}
