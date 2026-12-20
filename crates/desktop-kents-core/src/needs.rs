//! Needs system data model (6.1): values in `0..=100` by default, decay/growth rates,
//! thresholds with hysteresis and threshold-crossing events.

use crate::state::CharacterState;
use bevy_ecs::prelude::Component;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn default_hysteresis() -> f32 {
    5.0
}

/// Direction of a threshold compared with the current need value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThresholdDirection {
    /// Triggers when the value falls to or below `value`.
    Below,
    /// Triggers when the value rises to or above `value`.
    Above,
}

/// A threshold on a need. When crossed, the engine emits a `NeedThreshold` event and, if a phrase
/// category with the same name as `event` exists, the character says a phrase from it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NeedThreshold {
    pub value: f32,
    pub direction: ThresholdDirection,
    /// Event / phrase category name, e.g. `"hungry"`, `"tired"`, `"very_irritated"`.
    pub event: String,
    /// Hysteresis in points before the threshold re-arms (prevents flapping at the boundary).
    #[serde(default = "default_hysteresis")]
    pub hysteresis: f32,
    /// Optional explicit phrase category; defaults to `event`.
    #[serde(default)]
    pub phrase: Option<String>,
}

/// Static definition of one need, stored in `character.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NeedDefinition {
    /// Stable identifier, e.g. `satiety`, `energy`, `irritation`, `work_desire`, `hydration`, `alcohol`.
    pub id: String,
    /// Display name for the character panel, e.g. `Сытость`.
    pub name: String,
    /// Starting value for a freshly spawned character.
    pub initial: f32,
    pub min: f32,
    pub max: f32,
    /// Base change per minute at rest (negative = decay, positive = growth).
    pub rate_per_minute: f32,
    /// Value thresholds that emit events.
    pub thresholds: Vec<NeedThreshold>,
}

impl Default for NeedDefinition {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            initial: 50.0,
            min: 0.0,
            max: 100.0,
            rate_per_minute: 0.0,
            thresholds: Vec::new(),
        }
    }
}

impl NeedDefinition {
    #[inline]
    pub fn clamp(&self, value: f32) -> f32 {
        value.clamp(self.min, self.max)
    }
}

/// A delta applied to a need by an item effect or an interaction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NeedDelta {
    pub need: String,
    pub amount: f32,
}

/// Need identifiers that the engine uses for generic behavior rules. A character pack must define
/// them (any pack may add more custom needs on top).
pub const STANDARD_NEEDS: [&str; 6] = [
    "satiety",
    "hydration",
    "energy",
    "irritation",
    "work_desire",
    "alcohol",
];

/// Mutable need state of one character (stored as an ECS component and serialised in saves).
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Needs {
    /// Current values keyed by need id.
    #[serde(default)]
    pub values: BTreeMap<String, f32>,
    /// Total number of alcoholic drinks consumed during the character's whole life.
    #[serde(default)]
    pub total_drinks: u32,
    /// Keys `"{need}#{threshold_index}"` of thresholds that are currently armed as "met".
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub threshold_met: BTreeSet<String>,
}

impl Needs {
    /// Creates need values from definitions (initial values).
    pub fn from_definitions(defs: &[NeedDefinition]) -> Self {
        let mut needs = Self::default();
        for def in defs {
            needs.values.insert(def.id.clone(), def.clamp(def.initial));
        }
        needs
    }

    /// Ensures every defined need exists (used after loading older saves or adding needs).
    pub fn ensure_definitions(&mut self, defs: &[NeedDefinition]) {
        for def in defs {
            let entry = needs_entry(&mut self.values, &def.id, def.initial);
            *entry = def.clamp(*entry);
        }
        // Remove values for needs that no longer exist? Keep them: they are harmless custom data.
    }

    #[inline]
    pub fn get(&self, id: &str) -> f32 {
        self.values.get(id).copied().unwrap_or(0.0)
    }

    #[inline]
    pub fn set(&mut self, id: &str, value: f32) {
        self.values.insert(id.to_string(), value);
    }

    /// Adds `delta` to the need and clamps it to the definition's `[min, max]`.
    pub fn add_clamped(&mut self, defs: &[NeedDefinition], id: &str, delta: f32) {
        let (min, max) = defs
            .iter()
            .find(|d| d.id == id)
            .map(|d| (d.min, d.max))
            .unwrap_or((0.0, 100.0));
        let entry = needs_entry(&mut self.values, id, 0.0);
        *entry = (*entry + delta).clamp(min, max);
    }

    /// Applies a list of deltas (item effects, interactions).
    pub fn apply_deltas(&mut self, defs: &[NeedDefinition], deltas: &[NeedDelta]) {
        for delta in deltas {
            self.add_clamped(defs, &delta.need, delta.amount);
        }
    }

    /// Clamps all values to their definitions.
    pub fn clamp_all(&mut self, defs: &[NeedDefinition]) {
        for def in defs {
            if let Some(v) = self.values.get_mut(&def.id) {
                *v = def.clamp(*v);
            }
        }
    }
}

fn needs_entry<'a>(
    values: &'a mut BTreeMap<String, f32>,
    id: &str,
    default: f32,
) -> &'a mut f32 {
    values.entry(id.to_string()).or_insert(default)
}

/// A threshold that has just become active.
#[derive(Clone, Debug, PartialEq)]
pub struct ThresholdTrigger {
    pub need: String,
    pub event: String,
    pub phrase_category: String,
    pub value: f32,
}

/// Evaluates all thresholds after need values changed.
///
/// * a threshold triggers once when its condition becomes true;
/// * it re-arms only when the value moves back past the threshold by `hysteresis`;
/// * thresholds are evaluated in definition order, so the returned triggers are deterministic.
pub fn evaluate_thresholds(
    defs: &[NeedDefinition],
    needs: &mut Needs,
) -> Vec<ThresholdTrigger> {
    let mut triggered = Vec::new();
    for def in defs {
        let value = needs.values.get(&def.id).copied().unwrap_or(def.initial);
        for (idx, th) in def.thresholds.iter().enumerate() {
            let key = format!("{}#{}", def.id, idx);
            let is_met = needs.threshold_met.contains(&key);
            match th.direction {
                ThresholdDirection::Below => {
                    if !is_met && value <= th.value {
                        needs.threshold_met.insert(key);
                        triggered.push(ThresholdTrigger {
                            need: def.id.clone(),
                            event: th.event.clone(),
                            phrase_category: th.phrase.clone().unwrap_or_else(|| th.event.clone()),
                            value,
                        });
                    } else if is_met && value > th.value + th.hysteresis {
                        needs.threshold_met.remove(&key);
                    }
                }
                ThresholdDirection::Above => {
                    if !is_met && value >= th.value {
                        needs.threshold_met.insert(key);
                        triggered.push(ThresholdTrigger {
                            need: def.id.clone(),
                            event: th.event.clone(),
                            phrase_category: th.phrase.clone().unwrap_or_else(|| th.event.clone()),
                            value,
                        });
                    } else if is_met && value < th.value - th.hysteresis {
                        needs.threshold_met.remove(&key);
                    }
                }
            }
        }
    }
    triggered
}

/// Total per-minute rate of a need in a given state: base rate + state modifier.
pub fn need_rate_per_minute(
    defs: &[NeedDefinition],
    state_rates: &BTreeMap<CharacterState, BTreeMap<String, f32>>,
    state: CharacterState,
    need_id: &str,
) -> f32 {
    let base = defs
        .iter()
        .find(|d| d.id == need_id)
        .map(|d| d.rate_per_minute)
        .unwrap_or(0.0);
    let extra = state_rates
        .get(&state)
        .and_then(|m| m.get(need_id))
        .copied()
        .unwrap_or(0.0);
    base + extra
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunger_def() -> NeedDefinition {
        NeedDefinition {
            id: "satiety".into(),
            name: "Сытость".into(),
            initial: 70.0,
            min: 0.0,
            max: 100.0,
            rate_per_minute: -1.0,
            thresholds: vec![NeedThreshold {
                value: 30.0,
                direction: ThresholdDirection::Below,
                event: "hungry".into(),
                hysteresis: 5.0,
                phrase: None,
            }],
        }
    }

    #[test]
    fn add_clamps_and_applies_deltas() {
        let defs = vec![hunger_def()];
        let mut needs = Needs::from_definitions(&defs);
        assert_eq!(needs.get("satiety"), 70.0);
        needs.add_clamped(&defs, "satiety", 100.0);
        assert_eq!(needs.get("satiety"), 100.0);
        needs.apply_deltas(
            &defs,
            &[NeedDelta {
                need: "satiety".into(),
                amount: -25.0,
            }],
        );
        assert_eq!(needs.get("satiety"), 75.0);
    }

    #[test]
    fn threshold_triggers_once_and_rearms_with_hysteresis() {
        let defs = vec![hunger_def()];
        let mut needs = Needs::from_definitions(&defs);
        needs.set("satiety", 40.0);
        assert!(evaluate_thresholds(&defs, &mut needs).is_empty());

        needs.set("satiety", 29.0);
        let trig = evaluate_thresholds(&defs, &mut needs);
        assert_eq!(trig.len(), 1);
        assert_eq!(trig[0].event, "hungry");

        // Still below: no duplicate trigger.
        needs.set("satiety", 10.0);
        assert!(evaluate_thresholds(&defs, &mut needs).is_empty());

        // Slightly above the threshold: still latched (hysteresis = 5).
        needs.set("satiety", 33.0);
        assert!(evaluate_thresholds(&defs, &mut needs).is_empty());
        needs.set("satiety", 28.0);
        assert!(evaluate_thresholds(&defs, &mut needs).is_empty());

        // Above 35: re-armed, crossing triggers again.
        needs.set("satiety", 36.0);
        assert!(evaluate_thresholds(&defs, &mut needs).is_empty());
        needs.set("satiety", 20.0);
        assert_eq!(evaluate_thresholds(&defs, &mut needs).len(), 1);
    }

    #[test]
    fn need_rates_combine_base_and_state() {
        let defs = vec![NeedDefinition {
            id: "energy".into(),
            rate_per_minute: -1.0,
            ..Default::default()
        }];
        let mut state_rates = BTreeMap::new();
        state_rates.insert(
            CharacterState::Sleeping,
            BTreeMap::from([("energy".to_string(), 15.0)]),
        );
        assert_eq!(
            need_rate_per_minute(&defs, &state_rates, CharacterState::Idle, "energy"),
            -1.0
        );
        assert_eq!(
            need_rate_per_minute(&defs, &state_rates, CharacterState::Sleeping, "energy"),
            14.0
        );
    }
}
