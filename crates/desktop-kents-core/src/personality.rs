//! Personality, mood, relationship, memory, habits, daily routine and dialogue rules.
//!
//! This module contains only plain data structures and deterministic helper functions. All rules
//! that mutate the world live in `desktop-kents-engine::personality`; this crate stays OS- and
//! engine-independent so packs can describe personalities in `character.json`.

use crate::needs::Needs;
use crate::state::{CharacterState, SpeechTone};
use bevy_ecs::prelude::Component;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

// ---------------------------------------------------------------------------------------------
// Traits
// ---------------------------------------------------------------------------------------------

/// Stable identifiers of the ten personality traits.
pub const TRAIT_IDS: [&str; 10] = [
    "sociability",
    "laziness",
    "mischievousness",
    "irritability",
    "curiosity",
    "affection",
    "confidence",
    "persistence",
    "playfulness",
    "independence",
];

/// The ten personality traits, each in `0..=100`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersonalityTraits {
    pub sociability: f32,
    pub laziness: f32,
    pub mischievousness: f32,
    pub irritability: f32,
    pub curiosity: f32,
    pub affection: f32,
    pub confidence: f32,
    pub persistence: f32,
    pub playfulness: f32,
    pub independence: f32,
}

impl Default for PersonalityTraits {
    fn default() -> Self {
        Self {
            sociability: 50.0,
            laziness: 40.0,
            mischievousness: 40.0,
            irritability: 40.0,
            curiosity: 50.0,
            affection: 50.0,
            confidence: 50.0,
            persistence: 50.0,
            playfulness: 50.0,
            independence: 50.0,
        }
    }
}

impl PersonalityTraits {
    /// Value of a trait by its JSON name; `None` for an unknown name.
    pub fn get(&self, name: &str) -> Option<f32> {
        Some(match name {
            "sociability" => self.sociability,
            "laziness" => self.laziness,
            "mischievousness" => self.mischievousness,
            "irritability" => self.irritability,
            "curiosity" => self.curiosity,
            "affection" => self.affection,
            "confidence" => self.confidence,
            "persistence" => self.persistence,
            "playfulness" => self.playfulness,
            "independence" => self.independence,
            _ => return None,
        })
    }

    /// Mutable reference to a trait by its JSON name.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut f32> {
        Some(match name {
            "sociability" => &mut self.sociability,
            "laziness" => &mut self.laziness,
            "mischievousness" => &mut self.mischievousness,
            "irritability" => &mut self.irritability,
            "curiosity" => &mut self.curiosity,
            "affection" => &mut self.affection,
            "confidence" => &mut self.confidence,
            "persistence" => &mut self.persistence,
            "playfulness" => &mut self.playfulness,
            "independence" => &mut self.independence,
            _ => return None,
        })
    }

    pub fn set_clamped(&mut self, name: &str, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        if let Some(slot) = self.get_mut(name) {
            *slot = value.clamp(0.0, 100.0);
            true
        } else {
            false
        }
    }

    /// All traits in stable declaration order with their JSON names.
    pub fn iter(&self) -> [( &'static str, f32); 10] {
        [
            ("sociability", self.sociability),
            ("laziness", self.laziness),
            ("mischievousness", self.mischievousness),
            ("irritability", self.irritability),
            ("curiosity", self.curiosity),
            ("affection", self.affection),
            ("confidence", self.confidence),
            ("persistence", self.persistence),
            ("playfulness", self.playfulness),
            ("independence", self.independence),
        ]
    }

    pub fn is_valid(&self) -> bool {
        self.iter()
            .iter()
            .all(|(_, v)| v.is_finite() && (0.0..=100.0).contains(v))
    }
}

/// Human-readable Russian label of a trait.
pub fn trait_label_ru(name: &str) -> &'static str {
    match name {
        "sociability" => "Общительность",
        "laziness" => "Ленивость",
        "mischievousness" => "Озорство",
        "irritability" => "Раздражительность",
        "curiosity" => "Любопытство",
        "affection" => "Привязанность",
        "confidence" => "Уверенность",
        "persistence" => "Упорство",
        "playfulness" => "Игривость",
        "independence" => "Самостоятельность",
        _ => "Черта",
    }
}

/// One recorded change of a personality trait.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PersonalityChange {
    pub time: f64,
    pub trait_name: String,
    pub old: f32,
    pub new: f32,
}

/// Mutable personality component of one character.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Personality {
    /// Base traits from the character pack (also restored by "reset personal history").
    pub base: PersonalityTraits,
    /// Current (slightly adapted) traits.
    pub traits: PersonalityTraits,
    /// Last few recorded trait changes.
    pub changes: Vec<PersonalityChange>,
}

impl Default for Personality {
    fn default() -> Self {
        Self::from_traits(PersonalityTraits::default())
    }
}

impl Personality {
    pub fn from_traits(traits: PersonalityTraits) -> Self {
        Self {
            base: traits,
            traits,
            changes: Vec::new(),
        }
    }

    /// Applies a bounded trait adjustment (adaptation is slow and clamped to `0..=100`).
    pub fn adjust(&mut self, name: &str, delta: f32, time: f64) -> Option<(f32, f32)> {
        if !delta.is_finite() || delta == 0.0 {
            return None;
        }
        let old = self.traits.get(name)?;
        let new = (old + delta).clamp(0.0, 100.0);
        if (new - old).abs() < 0.01 {
            return None;
        }
        self.traits.set_clamped(name, new);
        self.changes.push(PersonalityChange {
            time,
            trait_name: name.to_string(),
            old,
            new,
        });
        if self.changes.len() > 16 {
            let overflow = self.changes.len() - 16;
            self.changes.drain(..overflow);
        }
        Some((old, new))
    }

    pub fn reset(&mut self) {
        self.traits = self.base;
        self.changes.clear();
    }
}

/// Config section `personality`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersonalityConfig {
    pub traits: PersonalityTraits,
}

// ---------------------------------------------------------------------------------------------
// Emotions and mood
// ---------------------------------------------------------------------------------------------

/// Ten basic emotions of the character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Emotion {
    Neutral,
    Happy,
    Sad,
    Annoyed,
    Angry,
    Excited,
    Lonely,
    Sleepy,
    Affectionate,
    Curious,
}

impl Default for Emotion {
    fn default() -> Self {
        Emotion::Neutral
    }
}

impl Emotion {
    pub const ALL: [Emotion; 10] = [
        Emotion::Neutral,
        Emotion::Happy,
        Emotion::Sad,
        Emotion::Annoyed,
        Emotion::Angry,
        Emotion::Excited,
        Emotion::Lonely,
        Emotion::Sleepy,
        Emotion::Affectionate,
        Emotion::Curious,
    ];

    pub fn label_ru(self) -> &'static str {
        match self {
            Emotion::Neutral => "Спокойный",
            Emotion::Happy => "Радостный",
            Emotion::Sad => "Грустный",
            Emotion::Annoyed => "Недовольный",
            Emotion::Angry => "Злой",
            Emotion::Excited => "Взбудораженный",
            Emotion::Lonely => "Одинокий",
            Emotion::Sleepy => "Сонный",
            Emotion::Affectionate => "Нежный",
            Emotion::Curious => "Любопытный",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Emotion::Neutral => "neutral",
            Emotion::Happy => "happy",
            Emotion::Sad => "sad",
            Emotion::Annoyed => "annoyed",
            Emotion::Angry => "angry",
            Emotion::Excited => "excited",
            Emotion::Lonely => "lonely",
            Emotion::Sleepy => "sleepy",
            Emotion::Affectionate => "affectionate",
            Emotion::Curious => "curious",
        }
    }
}

/// Six mood parameters in `0..=100`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoodValues {
    pub happiness: f32,
    pub stress: f32,
    pub loneliness: f32,
    pub excitement: f32,
    pub confidence: f32,
    pub affection: f32,
}

impl Default for MoodValues {
    fn default() -> Self {
        Self {
            happiness: 55.0,
            stress: 12.0,
            loneliness: 20.0,
            excitement: 45.0,
            confidence: 50.0,
            affection: 50.0,
        }
    }
}

impl MoodValues {
    pub fn get(&self, name: &str) -> Option<f32> {
        Some(match name {
            "happiness" => self.happiness,
            "stress" => self.stress,
            "loneliness" => self.loneliness,
            "excitement" => self.excitement,
            "confidence" => self.confidence,
            "affection" => self.affection,
            _ => return None,
        })
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut f32> {
        Some(match name {
            "happiness" => &mut self.happiness,
            "stress" => &mut self.stress,
            "loneliness" => &mut self.loneliness,
            "excitement" => &mut self.excitement,
            "confidence" => &mut self.confidence,
            "affection" => &mut self.affection,
            _ => return None,
        })
    }

    pub fn all(&self) -> [(&'static str, &'static str, f32); 6] {
        [
            ("happiness", "Радость", self.happiness),
            ("stress", "Стресс", self.stress),
            ("loneliness", "Одиночество", self.loneliness),
            ("excitement", "Возбуждение", self.excitement),
            ("confidence", "Уверенность", self.confidence),
            ("affection", "Привязанность", self.affection),
        ]
    }

    pub fn apply_delta(&mut self, delta: &MoodDelta) {
        for (name, amount) in delta.all() {
            if amount.is_finite() && amount != 0.0 {
                if let Some(v) = self.get_mut(name) {
                    *v = (*v + amount).clamp(0.0, 100.0);
                }
            }
        }
    }

    pub fn clamped(mut self) -> Self {
        for name in [
            "happiness",
            "stress",
            "loneliness",
            "excitement",
            "confidence",
            "affection",
        ] {
            if let Some(v) = self.get_mut(name) {
                if !v.is_finite() {
                    *v = 50.0;
                }
                *v = v.clamp(0.0, 100.0);
            }
        }
        self
    }

    pub fn is_valid(&self) -> bool {
        self.all()
            .iter()
            .all(|(_, _, v)| v.is_finite() && (0.0..=100.0).contains(v))
    }
}

/// Additive delta of the six mood parameters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoodDelta {
    pub happiness: f32,
    pub stress: f32,
    pub loneliness: f32,
    pub excitement: f32,
    pub confidence: f32,
    pub affection: f32,
}

impl MoodDelta {
    pub fn all(&self) -> [(&'static str, f32); 6] {
        [
            ("happiness", self.happiness),
            ("stress", self.stress),
            ("loneliness", self.loneliness),
            ("excitement", self.excitement),
            ("confidence", self.confidence),
            ("affection", self.affection),
        ]
    }

    pub fn is_finite(&self) -> bool {
        self.all().iter().all(|(_, v)| v.is_finite())
    }
}

/// A temporary emotional effect (at most `max_active_effects`, default 3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EmotionEffect {
    pub emotion: Emotion,
    pub intensity: f32,
    pub remaining_secs: f32,
}

/// Data-driven reaction to a gameplay observation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoodReaction {
    pub delta: MoodDelta,
    #[serde(default)]
    pub emotion: Option<Emotion>,
    pub intensity: f32,
    pub duration_secs: f32,
    /// Trait influences: `(trait - 50) / 50 * influence` scales delta and intensity.
    #[serde(default)]
    pub trait_influence: BTreeMap<String, f32>,
}

impl Default for MoodReaction {
    fn default() -> Self {
        Self {
            delta: MoodDelta::default(),
            emotion: None,
            intensity: 20.0,
            duration_secs: 8.0,
            trait_influence: BTreeMap::new(),
        }
    }
}

/// Config section `mood`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoodConfig {
    pub initial: MoodValues,
    pub baseline: MoodValues,
    /// Per-minute movement of each parameter toward the baseline (fraction of the gap).
    pub recovery_per_min: f32,
    pub stress_decay_per_min: f32,
    pub excitement_decay_per_min: f32,
    pub loneliness_per_min: f32,
    pub max_active_effects: usize,
    /// Observations and interactions that trigger a mood reaction.
    pub event_reactions: BTreeMap<String, MoodReaction>,
}

impl Default for MoodConfig {
    fn default() -> Self {
        let reaction = |delta: MoodDelta, emotion: Option<Emotion>, intensity: f32| MoodReaction {
            delta,
            emotion,
            intensity,
            duration_secs: 10.0,
            trait_influence: BTreeMap::new(),
        };
        let mut event_reactions = BTreeMap::new();
        event_reactions.insert(
            "talk".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([("sociability".to_string(), 0.5)]),
                ..reaction(
                    MoodDelta {
                        happiness: 2.0,
                        loneliness: -4.0,
                        stress: -1.0,
                        excitement: 1.0,
                        confidence: 0.5,
                        affection: 0.5,
                    },
                    Some(Emotion::Happy),
                    18.0,
                )
            },
        );
        event_reactions.insert(
            "pet".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([("affection".to_string(), 0.6)]),
                ..reaction(
                    MoodDelta {
                        happiness: 3.0,
                        loneliness: -3.0,
                        stress: -2.0,
                        excitement: 1.0,
                        confidence: 1.0,
                        affection: 3.0,
                    },
                    Some(Emotion::Affectionate),
                    25.0,
                )
            },
        );
        event_reactions.insert(
            "feed".to_string(),
            reaction(
                MoodDelta {
                    happiness: 2.0,
                    stress: -1.0,
                    loneliness: -2.0,
                    excitement: 1.0,
                    confidence: 0.5,
                    affection: 1.0,
                },
                Some(Emotion::Happy),
                18.0,
            ),
        );
        event_reactions.insert(
            "give_drink".to_string(),
            reaction(
                MoodDelta {
                    happiness: 3.0,
                    stress: -2.0,
                    loneliness: -2.0,
                    excitement: 2.0,
                    confidence: 1.0,
                    affection: 1.0,
                },
                Some(Emotion::Happy),
                22.0,
            ),
        );
        event_reactions.insert(
            "drink_alcoholic".to_string(),
            reaction(
                MoodDelta {
                    happiness: 3.0,
                    stress: -3.0,
                    loneliness: -1.0,
                    excitement: 5.0,
                    confidence: 2.0,
                    affection: 0.0,
                },
                Some(Emotion::Excited),
                28.0,
            ),
        );
        event_reactions.insert(
            "drink_soft".to_string(),
            reaction(
                MoodDelta {
                    happiness: 1.5,
                    stress: -1.0,
                    loneliness: -1.0,
                    excitement: 1.0,
                    confidence: 0.5,
                    affection: 0.5,
                },
                Some(Emotion::Happy),
                14.0,
            ),
        );
        event_reactions.insert(
            "ignored".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([("irritability".to_string(), 0.8)]),
                ..reaction(
                    MoodDelta {
                        happiness: -3.0,
                        stress: 4.0,
                        loneliness: 3.0,
                        excitement: -2.0,
                        confidence: -1.0,
                        affection: -1.0,
                    },
                    Some(Emotion::Annoyed),
                    30.0,
                )
            },
        );
        event_reactions.insert(
            "rejected".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([
                    ("irritability".to_string(), 0.9),
                    ("affection".to_string(), -0.4),
                ]),
                ..reaction(
                    MoodDelta {
                        happiness: -4.0,
                        stress: 5.0,
                        loneliness: 2.0,
                        excitement: -3.0,
                        confidence: -2.0,
                        affection: -2.0,
                    },
                    Some(Emotion::Sad),
                    32.0,
                )
            },
        );
        event_reactions.insert(
            "work_done".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([("persistence".to_string(), 0.5)]),
                ..reaction(
                    MoodDelta {
                        happiness: 2.0,
                        stress: -2.0,
                        loneliness: 0.0,
                        excitement: 1.0,
                        confidence: 4.0,
                        affection: 0.0,
                    },
                    Some(Emotion::Happy),
                    20.0,
                )
            },
        );
        event_reactions.insert(
            "prank".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([
                    ("mischievousness".to_string(), 0.8),
                    ("playfulness".to_string(), 0.5),
                ]),
                ..reaction(
                    MoodDelta {
                        happiness: 4.0,
                        stress: -2.0,
                        loneliness: 0.0,
                        excitement: 4.0,
                        confidence: 2.0,
                        affection: 0.0,
                    },
                    Some(Emotion::Excited),
                    30.0,
                )
            },
        );
        event_reactions.insert(
            "play".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([("playfulness".to_string(), 0.5)]),
                ..reaction(
                    MoodDelta {
                        happiness: 3.0,
                        stress: -2.0,
                        loneliness: -2.0,
                        excitement: 3.0,
                        confidence: 1.0,
                        affection: 1.0,
                    },
                    Some(Emotion::Happy),
                    24.0,
                )
            },
        );
        event_reactions.insert(
            "break_accepted".to_string(),
            reaction(
                MoodDelta {
                    happiness: 2.0,
                    stress: -3.0,
                    loneliness: -2.0,
                    excitement: 1.0,
                    confidence: 1.0,
                    affection: 1.0,
                },
                Some(Emotion::Happy),
                18.0,
            ),
        );

        // Environment Awareness context reactions (curiosity / interest / return after absence).
        event_reactions.insert(
            "env_development".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([("curiosity".to_string(), 0.6)]),
                ..reaction(
                    MoodDelta {
                        happiness: 2.0,
                        stress: 0.0,
                        loneliness: -1.0,
                        excitement: 2.5,
                        confidence: 0.5,
                        affection: 0.5,
                    },
                    Some(Emotion::Curious),
                    18.0,
                )
            },
        );
        event_reactions.insert(
            "env_gaming".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([
                    ("playfulness".to_string(), 0.7),
                    ("curiosity".to_string(), 0.4),
                ]),
                ..reaction(
                    MoodDelta {
                        happiness: 4.0,
                        stress: -2.0,
                        loneliness: -2.0,
                        excitement: 4.0,
                        confidence: 0.5,
                        affection: 0.5,
                    },
                    Some(Emotion::Excited),
                    24.0,
                )
            },
        );
        event_reactions.insert(
            "env_communication".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([("sociability".to_string(), 0.6)]),
                ..reaction(
                    MoodDelta {
                        happiness: 2.0,
                        stress: -1.0,
                        loneliness: -2.0,
                        excitement: 2.0,
                        confidence: 1.0,
                        affection: 1.0,
                    },
                    Some(Emotion::Curious),
                    16.0,
                )
            },
        );
        event_reactions.insert(
            "env_media".to_string(),
            reaction(
                MoodDelta {
                    happiness: 2.0,
                    stress: -2.0,
                    loneliness: -1.0,
                    excitement: 1.0,
                    confidence: 0.0,
                    affection: 0.5,
                },
                Some(Emotion::Happy),
                14.0,
            ),
        );
        event_reactions.insert(
            "env_office".to_string(),
            reaction(
                MoodDelta {
                    happiness: 1.0,
                    stress: -0.5,
                    loneliness: -0.5,
                    excitement: 1.0,
                    confidence: 1.0,
                    affection: 0.0,
                },
                Some(Emotion::Curious),
                12.0,
            ),
        );
        event_reactions.insert(
            "env_creative".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([("curiosity".to_string(), 0.5)]),
                ..reaction(
                    MoodDelta {
                        happiness: 2.0,
                        stress: -1.0,
                        loneliness: -1.0,
                        excitement: 2.0,
                        confidence: 0.5,
                        affection: 0.0,
                    },
                    Some(Emotion::Curious),
                    16.0,
                )
            },
        );
        event_reactions.insert(
            "env_learning".to_string(),
            reaction(
                MoodDelta {
                    happiness: 1.5,
                    stress: -0.5,
                    loneliness: -0.5,
                    excitement: 1.5,
                    confidence: 0.5,
                    affection: 0.0,
                },
                Some(Emotion::Curious),
                14.0,
            ),
        );
        event_reactions.insert(
            "env_other".to_string(),
            reaction(
                MoodDelta {
                    happiness: 1.0,
                    stress: -0.5,
                    loneliness: -0.5,
                    excitement: 1.0,
                    confidence: 0.0,
                    affection: 0.0,
                },
                Some(Emotion::Curious),
                10.0,
            ),
        );
        event_reactions.insert(
            "env_long_work".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([
                    ("affection".to_string(), 0.5),
                    ("sociability".to_string(), 0.4),
                ]),
                ..reaction(
                    MoodDelta {
                        happiness: -0.5,
                        stress: 1.5,
                        loneliness: 2.0,
                        excitement: -1.0,
                        confidence: 0.0,
                        affection: 1.0,
                    },
                    Some(Emotion::Affectionate),
                    18.0,
                )
            },
        );
        event_reactions.insert(
            "env_return".to_string(),
            MoodReaction {
                trait_influence: BTreeMap::from([("sociability".to_string(), 0.5)]),
                ..reaction(
                    MoodDelta {
                        happiness: 5.0,
                        stress: -2.0,
                        loneliness: -8.0,
                        excitement: 3.0,
                        confidence: 1.0,
                        affection: 2.0,
                    },
                    Some(Emotion::Happy),
                    30.0,
                )
            },
        );
        event_reactions.insert(
            "env_idle".to_string(),
            reaction(
                MoodDelta {
                    happiness: 0.0,
                    stress: -1.0,
                    loneliness: 2.0,
                    excitement: -1.0,
                    confidence: 0.0,
                    affection: 0.0,
                },
                Some(Emotion::Sleepy),
                12.0,
            ),
        );
        event_reactions.insert(
            "env_away".to_string(),
            reaction(
                MoodDelta {
                    happiness: 0.0,
                    stress: -1.0,
                    loneliness: 4.0,
                    excitement: -1.0,
                    confidence: 0.0,
                    affection: 0.0,
                },
                Some(Emotion::Lonely),
                16.0,
            ),
        );
        Self {
            initial: MoodValues::default(),
            baseline: MoodValues {
                happiness: 55.0,
                stress: 10.0,
                loneliness: 18.0,
                excitement: 42.0,
                confidence: 50.0,
                affection: 50.0,
            },
            recovery_per_min: 0.015,
            stress_decay_per_min: 0.25,
            excitement_decay_per_min: 0.2,
            loneliness_per_min: 0.06,
            max_active_effects: 3,
            event_reactions,
        }
    }
}

/// Mutable mood component of one character.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoodState {
    pub values: MoodValues,
    pub emotion: Emotion,
    pub effects: Vec<EmotionEffect>,
}

impl Default for MoodState {
    fn default() -> Self {
        Self::from_config(&MoodConfig::default())
    }
}

impl MoodState {
    pub fn from_config(cfg: &MoodConfig) -> Self {
        let values = cfg.initial.clamped();
        let mut state = Self {
            values,
            emotion: Emotion::Neutral,
            effects: Vec::new(),
        };
        state.recompute_emotion();
        state
    }

    /// Adds an emotional effect, respecting the limit (weakest/oldest effect is replaced).
    pub fn push_effect(&mut self, effect: EmotionEffect, max_effects: usize) {
        let max_effects = max_effects.max(1);
        let intensity = if effect.intensity.is_finite() {
            effect.intensity.clamp(0.0, 100.0)
        } else {
            0.0
        };
        let remaining = if effect.remaining_secs.is_finite() {
            effect.remaining_secs.max(0.0)
        } else {
            0.0
        };
        if intensity <= 0.0 || remaining <= 0.0 {
            return;
        }
        // Refresh the same emotion instead of stacking duplicates.
        if let Some(existing) = self.effects.iter_mut().find(|e| e.emotion == effect.emotion) {
            existing.intensity = existing.intensity.max(intensity);
            existing.remaining_secs = existing.remaining_secs.max(remaining);
            return;
        }
        while self.effects.len() >= max_effects {
            // Remove the weakest effect (ties: oldest).
            let idx = self
                .effects
                .iter()
                .enumerate()
                .min_by(|(ia, a), (ib, b)| {
                    a.intensity
                        .partial_cmp(&b.intensity)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(ia.cmp(ib))
                })
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.effects.remove(idx);
        }
        self.effects.push(EmotionEffect {
            emotion: effect.emotion,
            intensity,
            remaining_secs: remaining,
        });
    }

    /// Strongest active effect, if any.
    pub fn dominant_effect(&self) -> Option<EmotionEffect> {
        self.effects
            .iter()
            .filter(|e| e.remaining_secs > 0.0 && e.intensity > 0.0)
            .max_by(|a, b| {
                a.intensity
                    .partial_cmp(&b.intensity)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .cloned()
    }

    /// Recomputes the dominant emotion from active effects and mood parameters.
    pub fn recompute_emotion(&mut self) -> Emotion {
        let previous = self.emotion;
        let effect = self.dominant_effect();
        let v = &self.values;
        // Candidate scores (strong active effects dominate weaker mood tints).
        let mut scores: [f32; 10] = [0.0; 10];
        let idx = |e: Emotion| e as usize;
        // Baseline neutral tint so that nothing extreme means Neutral.
        scores[idx(Emotion::Neutral)] = 22.0;
        scores[idx(Emotion::Happy)] = v.happiness * 0.55 + v.excitement * 0.1;
        scores[idx(Emotion::Sad)] = (100.0 - v.happiness) * 0.5 + v.loneliness * 0.25;
        scores[idx(Emotion::Annoyed)] = v.stress * 0.65;
        scores[idx(Emotion::Angry)] = v.stress * 0.6 + (100.0 - v.happiness) * 0.2 - 15.0;
        scores[idx(Emotion::Excited)] = v.excitement * 0.6 + v.happiness * 0.1;
        scores[idx(Emotion::Lonely)] = v.loneliness * 0.7;
        scores[idx(Emotion::Sleepy)] = 0.0;
        scores[idx(Emotion::Affectionate)] = v.affection * 0.55 + v.happiness * 0.1;
        scores[idx(Emotion::Curious)] = 15.0 + (v.excitement - 40.0).max(0.0) * 0.2;
        if let Some(e) = &effect {
            let boost = 25.0 + e.intensity * 0.75;
            scores[idx(e.emotion)] += boost;
        }
        // Thresholds prevent flickering: only change when the winner clearly beats the current.
        let (winner_idx, winner_score) = scores
            .iter()
            .enumerate()
            .max_by(|(ia, a), (ib, b)| {
                a.partial_cmp(b)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| ib.cmp(ia))
            })
            .map(|(i, s)| (i, *s))
            .unwrap_or((0, 0.0));
        let winner = Emotion::ALL[winner_idx];
        let current_score = scores[idx(previous)];
        let min_switch = if effect.is_some() { 0.5 } else { 5.0 };
        if winner == Emotion::Neutral || winner == previous || winner_score >= current_score + min_switch {
            self.emotion = winner;
        }
        previous
    }
}

// ---------------------------------------------------------------------------------------------
// Relationship
// ---------------------------------------------------------------------------------------------

/// Relationship level derived from the friendship value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipLevel {
    Stranger,
    Acquaintance,
    Friend,
    CloseFriend,
    BestFriend,
}

impl Default for RelationshipLevel {
    fn default() -> Self {
        RelationshipLevel::Stranger
    }
}

impl RelationshipLevel {
    pub const ALL: [RelationshipLevel; 5] = [
        RelationshipLevel::Stranger,
        RelationshipLevel::Acquaintance,
        RelationshipLevel::Friend,
        RelationshipLevel::CloseFriend,
        RelationshipLevel::BestFriend,
    ];

    pub fn from_friendship(friendship: f32, thresholds: [f32; 4]) -> Self {
        if friendship >= thresholds[3] {
            RelationshipLevel::BestFriend
        } else if friendship >= thresholds[2] {
            RelationshipLevel::CloseFriend
        } else if friendship >= thresholds[1] {
            RelationshipLevel::Friend
        } else if friendship >= thresholds[0] {
            RelationshipLevel::Acquaintance
        } else {
            RelationshipLevel::Stranger
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            RelationshipLevel::Stranger => "Незнакомец",
            RelationshipLevel::Acquaintance => "Знакомый",
            RelationshipLevel::Friend => "Друг",
            RelationshipLevel::CloseFriend => "Близкий друг",
            RelationshipLevel::BestFriend => "Лучший друг",
        }
    }
}

/// Relationship parameters in `0..=100`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Relationship {
    pub trust: f32,
    pub friendship: f32,
    pub familiarity: f32,
    pub attention: f32,
    pub affection: f32,
}

impl Default for Relationship {
    fn default() -> Self {
        Self {
            trust: 8.0,
            friendship: 4.0,
            familiarity: 8.0,
            attention: 55.0,
            affection: 8.0,
        }
    }
}

impl Relationship {
    pub fn get(&self, name: &str) -> Option<f32> {
        Some(match name {
            "trust" => self.trust,
            "friendship" => self.friendship,
            "familiarity" => self.familiarity,
            "attention" => self.attention,
            "affection" => self.affection,
            _ => return None,
        })
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut f32> {
        Some(match name {
            "trust" => &mut self.trust,
            "friendship" => &mut self.friendship,
            "familiarity" => &mut self.familiarity,
            "attention" => &mut self.attention,
            "affection" => &mut self.affection,
            _ => return None,
        })
    }

    pub fn apply_delta(&mut self, delta: &RelationshipDelta) {
        for (name, v) in delta.all() {
            if v.is_finite() {
                if let Some(slot) = self.get_mut(name) {
                    *slot = (*slot + v).clamp(0.0, 100.0);
                }
            }
        }
    }

    pub fn level(&self, thresholds: [f32; 4]) -> RelationshipLevel {
        RelationshipLevel::from_friendship(self.friendship, thresholds)
    }

    pub fn all(&self) -> [(&'static str, &'static str, f32); 5] {
        [
            ("trust", "Доверие", self.trust),
            ("friendship", "Дружба", self.friendship),
            ("familiarity", "Знакомство", self.familiarity),
            ("attention", "Внимание", self.attention),
            ("affection", "Привязанность", self.affection),
        ]
    }

    pub fn clamped(mut self) -> Self {
        for name in ["trust", "friendship", "familiarity", "attention", "affection"] {
            if let Some(v) = self.get_mut(name) {
                if !v.is_finite() {
                    *v = 0.0;
                }
                *v = v.clamp(0.0, 100.0);
            }
        }
        self
    }
}

/// Additive change of relationship parameters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RelationshipDelta {
    pub trust: f32,
    pub friendship: f32,
    pub familiarity: f32,
    pub attention: f32,
    pub affection: f32,
}

impl RelationshipDelta {
    pub fn all(&self) -> [(&'static str, f32); 5] {
        [
            ("trust", self.trust),
            ("friendship", self.friendship),
            ("familiarity", self.familiarity),
            ("attention", self.attention),
            ("affection", self.affection),
        ]
    }

    pub fn is_finite(&self) -> bool {
        self.all().iter().all(|(_, v)| v.is_finite())
    }
}

fn rel(trust: f32, friendship: f32, familiarity: f32, attention: f32, affection: f32) -> RelationshipDelta {
    RelationshipDelta {
        trust,
        friendship,
        familiarity,
        attention,
        affection,
    }
}

/// Relationship tuning inside `social.relationship`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RelationshipConfig {
    /// Friendship thresholds for Acquaintance / Friend / CloseFriend / BestFriend (0..100).
    pub levels: [f32; 4],
    pub initial: Relationship,
    pub talk_gain: RelationshipDelta,
    pub pet_gain: RelationshipDelta,
    pub feed_gain: RelationshipDelta,
    pub drink_gain: RelationshipDelta,
    pub play_gain: RelationshipDelta,
    pub work_gain: RelationshipDelta,
    pub break_gain: RelationshipDelta,
    pub rejected_penalty: RelationshipDelta,
    pub ignored_penalty: RelationshipDelta,
    /// Passive drift per hour (attention/familiarity slowly fade without contact).
    pub hourly_drift: RelationshipDelta,
}

impl Default for RelationshipConfig {
    fn default() -> Self {
        Self {
            levels: [20.0, 40.0, 60.0, 80.0],
            initial: Relationship::default(),
            talk_gain: rel(1.0, 2.0, 2.0, 6.0, 0.8),
            pet_gain: rel(1.2, 2.0, 1.5, 6.0, 2.5),
            feed_gain: rel(0.8, 1.2, 1.0, 4.0, 1.0),
            drink_gain: rel(1.0, 1.5, 1.0, 4.0, 1.0),
            play_gain: rel(1.0, 2.5, 1.5, 4.0, 1.5),
            work_gain: rel(0.8, 0.8, 1.0, 2.0, 0.5),
            break_gain: rel(1.5, 2.0, 1.0, 3.0, 1.5),
            rejected_penalty: rel(-1.2, -2.0, 0.0, -3.0, -1.0),
            ignored_penalty: rel(-0.6, -1.2, 0.0, -2.0, -0.5),
            hourly_drift: RelationshipDelta {
                trust: 0.0,
                friendship: 0.0,
                familiarity: -0.1,
                attention: -1.5,
                affection: 0.0,
            },
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Memory
// ---------------------------------------------------------------------------------------------

/// Kind of memory entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryType {
    Interaction,
    Gift,
    Drink,
    Pet,
    Play,
    Work,
    Rest,
    Prank,
    Conflict,
    Social,
    Routine,
    Habit,
    Observation,
    Preference,
    /// A significant real-world context event (no window titles or input content).
    Environment,
}

impl MemoryType {
    pub fn label_ru(self) -> &'static str {
        match self {
            MemoryType::Interaction => "Общение",
            MemoryType::Gift => "Подарок",
            MemoryType::Drink => "Напиток",
            MemoryType::Pet => "Ласка",
            MemoryType::Play => "Игра",
            MemoryType::Work => "Работа",
            MemoryType::Rest => "Отдых",
            MemoryType::Prank => "Шалость",
            MemoryType::Conflict => "Конфликт",
            MemoryType::Social => "Общество",
            MemoryType::Routine => "Распорядок",
            MemoryType::Habit => "Привычка",
            MemoryType::Observation => "Наблюдение",
            MemoryType::Preference => "Предпочтение",
            MemoryType::Environment => "Окружение",
        }
    }
}

fn default_one_u32() -> u32 {
    1
}

/// One memory record (`id/type/time/subject/object/importance/emotion/context`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryEntry {
    pub id: u64,
    #[serde(rename = "type")]
    pub kind: MemoryType,
    pub time: f64,
    pub subject: String,
    pub object: String,
    pub importance: f32,
    pub emotion: Emotion,
    pub context: String,
    #[serde(default = "default_one_u32")]
    pub repetitions: u32,
}

impl MemoryEntry {
    /// Short human-readable summary used in the UI and dialogue placeholders.
    pub fn summary(&self) -> String {
        if self.context.trim().is_empty() {
            if self.object.trim().is_empty() {
                format!("{}: {}", self.kind.label_ru(), self.subject)
            } else {
                format!("{}: {}", self.kind.label_ru(), self.object)
            }
        } else {
            self.context.clone()
        }
    }

    /// Matches a dialogue/memory tag such as `gift`, `drink:vodka`, `user`, `work`.
    pub fn matches_tag(&self, tag: &str) -> bool {
        let tag = tag.trim().to_lowercase();
        if tag.is_empty() {
            return true;
        }
        let kind = serde_json::to_value(self.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let candidates = [
            kind,
            self.subject.to_lowercase(),
            self.object.to_lowercase(),
            self.context.to_lowercase(),
        ];
        if let Some((prefix, value)) = tag.split_once(':') {
            let value = value.to_lowercase();
            match prefix {
                "type" | "kind" => candidates[0] == value,
                "object" | "subject" | "context" => candidates[1..]
                    .iter()
                    .any(|c| c == &value || c.contains(&value)),
                _ => candidates.iter().any(|c| c == &tag || c.contains(&tag)),
            }
        } else {
            candidates
                .iter()
                .any(|c| c == &tag || c.contains(&tag))
        }
    }
}

/// Config section `memory`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryConfig {
    pub short_term_limit: usize,
    pub long_term_limit: usize,
    pub episodic_limit: usize,
    pub importance_decay_per_hour: f32,
    pub forget_threshold: f32,
    /// Repeated similar short-term records are consolidated after this many copies.
    pub aggregate_min_repetitions: u32,
    /// A memory at or above this importance is promoted to episodic memory.
    pub episodic_importance_threshold: f32,
    pub max_importance: f32,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            short_term_limit: 32,
            long_term_limit: 100,
            episodic_limit: 50,
            importance_decay_per_hour: 1.6,
            forget_threshold: 4.0,
            aggregate_min_repetitions: 3,
            episodic_importance_threshold: 55.0,
            max_importance: 100.0,
        }
    }
}

/// Three-layer memory component: short-term, long-term and episodic.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryBank {
    pub short_term: Vec<MemoryEntry>,
    pub long_term: Vec<MemoryEntry>,
    pub episodic: Vec<MemoryEntry>,
    pub next_id: u64,
}

impl Default for MemoryBank {
    fn default() -> Self {
        Self {
            short_term: Vec::new(),
            long_term: Vec::new(),
            episodic: Vec::new(),
            next_id: 1,
        }
    }
}

impl MemoryBank {
    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        id
    }

    pub fn total_count(&self) -> usize {
        self.short_term.len() + self.long_term.len() + self.episodic.len()
    }

    /// All entries in stable order: short-term, long-term, episodic.
    pub fn iter_all(&self) -> impl Iterator<Item = &MemoryEntry> {
        self.short_term
            .iter()
            .chain(self.long_term.iter())
            .chain(self.episodic.iter())
    }

    /// Most recent entry by `time` (ties broken by id).
    pub fn latest(&self) -> Option<&MemoryEntry> {
        self.iter_all().max_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.id.cmp(&b.id))
        })
    }

    /// Best matching entry for a tag (used by dialogue conditions and placeholders).
    pub fn find_tag(&self, tag: &str) -> Option<&MemoryEntry> {
        self.iter_all()
            .filter(|e| e.matches_tag(tag))
            .max_by(|a, b| {
                a.importance
                    .partial_cmp(&b.importance)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal))
            })
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.iter_all().any(|e| e.matches_tag(tag))
    }

    /// Inserts a short-term memory, dropping the least important record when over the limit.
    pub fn push_short(&mut self, entry: MemoryEntry, limit: usize) {
        self.short_term.push(entry);
        self.trim_pool_short(limit.max(1));
    }

    pub fn trim_pool_short(&mut self, limit: usize) {
        let limit = limit.max(1);
        while self.short_term.len() > limit {
            let idx = lowest_value_index(&self.short_term);
            self.short_term.remove(idx);
        }
    }

    pub fn trim_pool_long(&mut self, limit: usize) {
        let limit = limit.max(1);
        while self.long_term.len() > limit {
            let idx = lowest_value_index(&self.long_term);
            self.long_term.remove(idx);
        }
    }

    pub fn trim_pool_episodic(&mut self, limit: usize) {
        let limit = limit.max(1);
        while self.episodic.len() > limit {
            let idx = lowest_value_index(&self.episodic);
            self.episodic.remove(idx);
        }
    }

    pub fn clear(&mut self) {
        self.short_term.clear();
        self.long_term.clear();
        self.episodic.clear();
    }
}

fn lowest_value_index(entries: &[MemoryEntry]) -> usize {
    entries
        .iter()
        .enumerate()
        .min_by(|(ia, a), (ib, b)| {
            a.importance
                .partial_cmp(&b.importance)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal))
                .then(ib.cmp(ia))
        })
        .map(|(i, _)| i)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// Habits
// ---------------------------------------------------------------------------------------------

/// A tracked habit or pre-habit candidate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Habit {
    /// Stable key, e.g. `drink_preference:beer`, `activity:working`.
    pub key: String,
    /// Display label, e.g. `Любимый напиток: Пиво`.
    pub label: String,
    pub repetitions: u32,
    pub strength: f32,
    pub formed: bool,
    pub last_time: f64,
}

impl Habit {
    pub fn is_drink_preference(&self) -> Option<&str> {
        self.key.strip_prefix("drink_preference:")
    }

    pub fn is_activity(&self) -> Option<&str> {
        self.key.strip_prefix("activity:")
    }
}

/// Config section `habits`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HabitsConfig {
    pub max_habits: usize,
    /// Number of repetitions needed to form a habit.
    pub formation_repetitions: u32,
    /// Strength added per repetition (capped at `max_strength`).
    pub strength_per_repetition: f32,
    pub max_strength: f32,
    /// Strength lost per hour without repetition.
    pub decay_per_hour: f32,
    /// Habit (and candidates) below this strength are forgotten.
    pub forget_threshold: f32,
    /// Strength modifier for newly reinforced habits (`0` = disabled).
    pub reinforce_strength: f32,
}

impl Default for HabitsConfig {
    fn default() -> Self {
        Self {
            max_habits: 32,
            formation_repetitions: 4,
            strength_per_repetition: 25.0,
            max_strength: 100.0,
            decay_per_hour: 8.0,
            forget_threshold: 5.0,
            reinforce_strength: 20.0,
        }
    }
}

/// Habits component: formed habits plus not-yet-formed candidates.
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habits {
    pub habits: Vec<Habit>,
}

impl Habits {
    pub fn get(&self, key: &str) -> Option<&Habit> {
        self.habits.iter().find(|h| h.key == key)
    }

    pub fn formed(&self, key: &str) -> bool {
        self.habits.iter().any(|h| h.key == key && h.formed)
    }

    /// Total strength of a habit (0 when absent or not yet formed).
    pub fn formed_strength(&self, key: &str) -> f32 {
        self.habits
            .iter()
            .find(|h| h.key == key && h.formed)
            .map(|h| h.strength)
            .unwrap_or(0.0)
    }

    /// True when a formed habit matches a dialogue tag (`drink_preference:beer`, `beer`,
    /// `activity:working`, `working`, label substring).
    pub fn has_formed_tag(&self, tag: &str) -> bool {
        let tag = tag.trim().to_lowercase();
        if tag.is_empty() {
            return false;
        }
        self.habits.iter().filter(|h| h.formed).any(|h| {
            let key = h.key.to_lowercase();
            let label = h.label.to_lowercase();
            key == tag
                || key.ends_with(&format!(":{tag}"))
                || key.contains(&tag)
                || label.contains(&tag)
        })
    }

    /// The favorite drink (formed `drink_preference` habit with the highest strength).
    pub fn favorite_drink(&self) -> Option<&Habit> {
        self.habits
            .iter()
            .filter(|h| h.formed && h.key.starts_with("drink_preference:"))
            .max_by(|a, b| {
                a.strength
                    .partial_cmp(&b.strength)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    }

    pub fn favorite_drink_key(&self) -> Option<&str> {
        self.favorite_drink().and_then(|h| h.is_drink_preference())
    }

    pub fn formed_habits(&self) -> Vec<&Habit> {
        let mut out: Vec<&Habit> = self.habits.iter().filter(|h| h.formed).collect();
        out.sort_by(|a, b| {
            b.strength
                .partial_cmp(&a.strength)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.key.cmp(&b.key))
        });
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Dialogue rules
// ---------------------------------------------------------------------------------------------

fn default_category_star() -> String {
    "*".to_string()
}

/// One context-conditioned dialogue rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DialogueRule {
    pub id: String,
    /// Phrase category this rule can satisfy, or `"*"` for any category.
    #[serde(default = "default_category_star")]
    pub category: String,
    pub mood: Option<Emotion>,
    pub relationship_min: Option<f32>,
    pub relationship_max: Option<f32>,
    pub required_memory: Option<String>,
    pub required_habit: Option<String>,
    pub hour_min: Option<f32>,
    pub hour_max: Option<f32>,
    pub cooldown_secs: Option<f32>,
    pub priority: f32,
    /// Explicit lines (may contain placeholders). Empty = use `phrases[category]`.
    pub lines: Vec<String>,
    pub tone: Option<SpeechTone>,
}

impl Default for DialogueRule {
    fn default() -> Self {
        Self {
            id: String::new(),
            category: default_category_star(),
            mood: None,
            relationship_min: None,
            relationship_max: None,
            required_memory: None,
            required_habit: None,
            hour_min: None,
            hour_max: None,
            cooldown_secs: None,
            priority: 0.0,
            lines: Vec::new(),
            tone: None,
        }
    }
}

impl DialogueRule {
    /// True when the local hour is in `[hour_min, hour_max)`, wrapping over midnight.
    pub fn hour_matches(&self, hour: f32) -> bool {
        if self.hour_min.is_none() && self.hour_max.is_none() {
            return true;
        }
        let hour = if hour.is_finite() { hour.rem_euclid(24.0) } else { 12.0 };
        let min = self.hour_min.unwrap_or(0.0).rem_euclid(24.0);
        let max = self.hour_max.unwrap_or(24.0).clamp(0.0, 24.0);
        if min <= max {
            hour >= min && hour < max
        } else {
            hour >= min || hour < max
        }
    }
}

/// Config section `dialogue`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DialogueConfig {
    pub rules: Vec<DialogueRule>,
    pub anti_repeat_window: usize,
    pub default_rule_cooldown_secs: f32,
}

impl Default for DialogueConfig {
    fn default() -> Self {
        Self {
            rules: Vec::new(),
            anti_repeat_window: 4,
            default_rule_cooldown_secs: 30.0,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Social configuration, routine and initiatives
// ---------------------------------------------------------------------------------------------

/// Daily routine slot (soft preferences by local hour).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoutineSlot {
    pub start_hour: f32,
    pub end_hour: f32,
    pub label: String,
    /// Multiplicative preference per FSM state (e.g. `sleeping: 1.35`).
    pub preferences: BTreeMap<CharacterState, f32>,
}

impl Default for RoutineSlot {
    fn default() -> Self {
        Self {
            start_hour: 0.0,
            end_hour: 24.0,
            label: String::new(),
            preferences: BTreeMap::new(),
        }
    }
}

impl RoutineSlot {
    pub fn contains_hour(&self, hour: f32) -> bool {
        let hour = if hour.is_finite() { hour.rem_euclid(24.0) } else { 12.0 };
        let start = self.start_hour.rem_euclid(24.0);
        let end = self.end_hour;
        if (end - 24.0).abs() < 1e-4 || (end - start).abs() < 1e-4 && end >= 24.0 {
            // 0..24 or full day.
            return true;
        }
        if (end - start).abs() < 1e-4 {
            // Equal bounds = 24h slot (also covers 23..23 semantics as full day).
            return true;
        }
        if start < end {
            hour >= start && hour < end
        } else {
            hour >= start || hour < end
        }
    }

    pub fn factor_for(&self, state: CharacterState) -> Option<f32> {
        self.preferences.get(&state).copied()
    }
}

/// One autonomous social initiative.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InitiativeConfig {
    pub enabled: bool,
    pub cooldown_secs: f32,
    /// Probability of firing when eligible and off cooldown.
    pub chance: f32,
    pub priority: f32,
    #[serde(default)]
    pub min_friendship: Option<f32>,
    #[serde(default)]
    pub max_friendship: Option<f32>,
}

impl Default for InitiativeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            cooldown_secs: 180.0,
            chance: 0.5,
            priority: 1.0,
            min_friendship: None,
            max_friendship: None,
        }
    }
}

/// Social configuration (`social` section).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SocialConfig {
    /// How often the initiative system evaluates candidates (seconds).
    pub check_interval_secs: f32,
    /// Delay after spawn before the first initiative check.
    pub initial_delay_secs: f32,
    /// Minimum quiet time between any two initiatives.
    pub min_gap_secs: f32,
    /// Sliding-window limit: no more than this many initiatives per hour.
    pub max_per_hour: u32,
    /// Hard limit of simultaneously active social initiatives/effects.
    pub max_active: usize,
    /// Pause after UI/drag suppression is lifted.
    pub ui_suppress_grace_secs: f32,
    pub max_route_factor: f32,
    pub min_route_factor: f32,
    pub initiatives: BTreeMap<String, InitiativeConfig>,
    pub relationship: RelationshipConfig,
    pub routine: Vec<RoutineSlot>,
}

impl Default for SocialConfig {
    fn default() -> Self {
        let mut initiatives = BTreeMap::new();
        initiatives.insert(
            "greeting".to_string(),
            InitiativeConfig {
                enabled: true,
                cooldown_secs: 240.0,
                chance: 0.6,
                priority: 1.0,
                min_friendship: None,
                max_friendship: None,
            },
        );
        initiatives.insert(
            "request_attention".to_string(),
            InitiativeConfig {
                enabled: true,
                cooldown_secs: 300.0,
                chance: 0.55,
                priority: 2.0,
                min_friendship: Some(15.0),
                max_friendship: None,
            },
        );
        initiatives.insert(
            "observation".to_string(),
            InitiativeConfig {
                enabled: true,
                cooldown_secs: 210.0,
                chance: 0.5,
                priority: 1.5,
                min_friendship: None,
                max_friendship: None,
            },
        );
        initiatives.insert(
            "play".to_string(),
            InitiativeConfig {
                enabled: true,
                cooldown_secs: 330.0,
                chance: 0.5,
                priority: 2.5,
                min_friendship: Some(20.0),
                max_friendship: None,
            },
        );
        Self {
            check_interval_secs: 5.0,
            initial_delay_secs: 25.0,
            min_gap_secs: 35.0,
            max_per_hour: 8,
            max_active: 8,
            ui_suppress_grace_secs: 10.0,
            max_route_factor: 1.35,
            min_route_factor: 0.75,
            initiatives,
            relationship: RelationshipConfig::default(),
            routine: vec![
                RoutineSlot {
                    start_hour: 23.0,
                    end_hour: 6.0,
                    label: "Ночь".to_string(),
                    preferences: BTreeMap::from([
                        (CharacterState::Sleeping, 1.35),
                        (CharacterState::Resting, 1.15),
                        (CharacterState::Playing, 0.8),
                        (CharacterState::Working, 0.8),
                    ]),
                },
                RoutineSlot {
                    start_hour: 6.0,
                    end_hour: 12.0,
                    label: "Утро".to_string(),
                    preferences: BTreeMap::from([
                        (CharacterState::Working, 1.15),
                        (CharacterState::Walking, 1.1),
                        (CharacterState::Sleeping, 0.85),
                    ]),
                },
                RoutineSlot {
                    start_hour: 12.0,
                    end_hour: 18.0,
                    label: "День".to_string(),
                    preferences: BTreeMap::from([
                        (CharacterState::Working, 1.1),
                        (CharacterState::Walking, 1.05),
                        (CharacterState::Sleeping, 0.8),
                    ]),
                },
                RoutineSlot {
                    start_hour: 18.0,
                    end_hour: 23.0,
                    label: "Вечер".to_string(),
                    preferences: BTreeMap::from([
                        (CharacterState::Playing, 1.2),
                        (CharacterState::Begging, 1.1),
                        (CharacterState::Working, 0.85),
                    ]),
                },
            ],
        }
    }
}

// ---------------------------------------------------------------------------------------------
// ECS state components
// ---------------------------------------------------------------------------------------------

/// Autonomous social state: cooldowns, anti-repeat window and per-hour counters.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SocialState {
    /// Cooldowns of social initiatives (`greeting`, `request_attention`, ...).
    pub initiative_cooldowns: BTreeMap<String, f32>,
    /// Per-dialogue-rule cooldowns.
    pub rule_cooldowns: BTreeMap<String, f32>,
    /// Anti-repeat window of recently spoken lines.
    pub recent_phrases: Vec<String>,
    /// Timestamps (world seconds) of recent initiatives for the sliding-hour limit.
    pub recent_initiative_times: Vec<f64>,
    /// Time since spawn / last check (for the periodic initiative evaluation).
    pub check_timer: f32,
    /// Quiet time since the last initiative ended (or spawn).
    pub since_last_initiative: f32,
    /// Grace timer after UI suppression is lifted.
    pub suppress_grace: f32,
    /// Extra pause requested by tests/events (e.g. after rejection, "no nagging").
    pub quiet_timer: f32,
    /// Soft boost for `Playing` (set by the `play` initiative; consumed by the FSM).
    pub play_boost: f32,
    /// Soft boost for `Begging`/attention seeking after a request.
    pub attention_boost: f32,
    /// Total initiatives emitted during this session (diagnostics).
    pub total_initiatives: u32,
}

impl Default for SocialState {
    fn default() -> Self {
        Self {
            initiative_cooldowns: BTreeMap::new(),
            rule_cooldowns: BTreeMap::new(),
            recent_phrases: Vec::new(),
            recent_initiative_times: Vec::new(),
            check_timer: 0.0,
            since_last_initiative: 0.0,
            suppress_grace: 0.0,
            quiet_timer: 0.0,
            play_boost: 0.0,
            attention_boost: 0.0,
            total_initiatives: 0,
        }
    }
}

impl SocialState {
    pub fn from_config(cfg: &SocialConfig) -> Self {
        let mut cooldowns = BTreeMap::new();
        for (id, init) in &cfg.initiatives {
            // Stagger initiative eligibility a little so everything does not fire at once.
            cooldowns.insert(id.clone(), (init.cooldown_secs * 0.25).max(0.0));
        }
        Self {
            initiative_cooldowns: cooldowns,
            check_timer: cfg.initial_delay_secs.max(0.0),
            since_last_initiative: cfg.initial_delay_secs.max(0.0),
            ..Self::default()
        }
    }
}

/// One candidate of the last action selection (diagnostics/tests).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CandidateTrace {
    pub state: CharacterState,
    pub base_weight: f32,
    pub need_modifier: f32,
    pub personality: f32,
    pub mood: f32,
    pub relationship: f32,
    pub habit: f32,
    pub memory: f32,
    pub routine: f32,
    /// Soft boost from an active autonomous initiative (`play` / attention request).
    pub social: f32,
    /// Soft modifier from the current environment context / window approach intent.
    #[serde(default = "default_one")]
    pub environment: f32,
    pub final_weight: f32,
    pub selected: bool,
}

/// Last action-selection trace of a character.
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecisionTrace {
    pub time: f64,
    pub chosen: Option<CharacterState>,
    pub fallback: bool,
    pub candidates: Vec<CandidateTrace>,
}

// ---------------------------------------------------------------------------------------------
// Helpers for personality effects
// ---------------------------------------------------------------------------------------------

/// Trait factor: `(value - 50) / 50`, in `-1..=1`.
pub fn trait_bias(value: f32) -> f32 {
    if value.is_finite() {
        ((value - 50.0) / 50.0).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Clamp a multiplicative factor into safe bounds.
pub fn clamp_factor(factor: f32, min: f32, max: f32) -> f32 {
    if !factor.is_finite() {
        return 1.0;
    }
    factor.clamp(min, max)
}

/// Computes the mood multiplier for an FSM state from current emotion and mood parameters.
pub fn mood_factor(mood: &MoodState, state: CharacterState) -> f32 {
    let mut f = 1.0_f32;
    f *= match mood.emotion {
        Emotion::Happy => match state {
            CharacterState::Playing => 1.25,
            CharacterState::Working => 1.1,
            CharacterState::Begging => 0.95,
            CharacterState::Sleeping => 0.9,
            _ => 1.0,
        },
        Emotion::Sad => match state {
            CharacterState::Playing => 0.65,
            CharacterState::Begging => 1.15,
            CharacterState::Sleeping => 1.15,
            CharacterState::Resting => 1.1,
            _ => 1.0,
        },
        Emotion::Annoyed => match state {
            CharacterState::Playing => 0.75,
            CharacterState::Working => 0.7,
            CharacterState::Resting => 1.1,
            CharacterState::Begging => 0.85,
            _ => 1.0,
        },
        Emotion::Angry => match state {
            CharacterState::Playing => 0.6,
            CharacterState::Working => 0.55,
            CharacterState::Resting => 1.05,
            CharacterState::Begging => 0.9,
            _ => 1.0,
        },
        Emotion::Excited => match state {
            CharacterState::Playing => 1.3,
            CharacterState::Walking => 1.15,
            CharacterState::Sleeping => 0.75,
            CharacterState::Resting => 0.85,
            _ => 1.0,
        },
        Emotion::Lonely => match state {
            CharacterState::Begging => 1.25,
            CharacterState::Playing => 0.85,
            CharacterState::Sleeping => 0.95,
            _ => 1.0,
        },
        Emotion::Sleepy => match state {
            CharacterState::Sleeping => 1.45,
            CharacterState::Resting => 1.2,
            CharacterState::Working => 0.65,
            CharacterState::Walking => 0.8,
            _ => 1.0,
        },
        Emotion::Affectionate => match state {
            CharacterState::Playing => 1.1,
            CharacterState::Begging => 1.05,
            CharacterState::Working => 1.05,
            CharacterState::Resting => 1.05,
            _ => 1.0,
        },
        Emotion::Curious => match state {
            CharacterState::Walking => 1.2,
            CharacterState::Playing => 1.1,
            CharacterState::Sleeping => 0.9,
            _ => 1.0,
        },
        Emotion::Neutral => 1.0,
    };
    // Parameter tints (small, bounded).
    let v = &mood.values;
    let high_energy = (v.excitement - 50.0) / 50.0;
    let lonely = (v.loneliness - 35.0) / 65.0;
    let happy = (v.happiness - 50.0) / 50.0;
    match state {
        CharacterState::Playing => f *= 1.0 + 0.12 * high_energy + 0.08 * happy,
        CharacterState::Sleeping => f *= 1.0 - 0.10 * high_energy + 0.05 * (v.stress / 100.0),
        CharacterState::Begging => f *= 1.0 + 0.15 * lonely + 0.05 * (v.stress / 100.0),
        CharacterState::Walking => f *= 1.0 + 0.08 * high_energy,
        _ => {}
    }
    clamp_factor(f, 0.25, 3.0)
}

/// Personality multiplier for an FSM state. Traits are read from the *current* traits.
pub fn personality_factor(traits: &PersonalityTraits, state: CharacterState) -> f32 {
    let sociability = trait_bias(traits.sociability);
    let laziness = trait_bias(traits.laziness);
    let mischief = trait_bias(traits.mischievousness);
    let irritability = trait_bias(traits.irritability);
    let curiosity = trait_bias(traits.curiosity);
    let affection = trait_bias(traits.affection);
    let confidence = trait_bias(traits.confidence);
    let persistence = trait_bias(traits.persistence);
    let playfulness = trait_bias(traits.playfulness);
    let independence = trait_bias(traits.independence);
    let f = match state {
        CharacterState::Idle => 1.0 + 0.10 * laziness,
        CharacterState::Walking => 1.0 - 0.25 * laziness + 0.18 * curiosity + 0.08 * playfulness,
        CharacterState::Sleeping => 1.0 + 0.28 * laziness - 0.10 * playfulness,
        CharacterState::Resting => 1.0 + 0.35 * laziness - 0.08 * curiosity,
        CharacterState::Begging => {
            1.0 + 0.25 * sociability + 0.12 * laziness + 0.08 * affection - 0.08 * independence
        }
        CharacterState::Playing => {
            1.0 + 0.30 * playfulness + 0.18 * mischief + 0.10 * curiosity - 0.08 * persistence
        }
        CharacterState::Working => {
            1.0 + 0.28 * persistence + 0.15 * confidence - 0.30 * laziness + 0.05 * independence
        }
        CharacterState::Angry | CharacterState::Drinking | CharacterState::Interacting => {
            1.0 + 0.05 * irritability
        }
    };
    clamp_factor(f.max(0.15), 0.2, 3.0)
}

/// Relationship multiplier for an FSM state.
pub fn relationship_factor(rel: &Relationship, thresholds: [f32; 4], state: CharacterState) -> f32 {
    let level = rel.level(thresholds);
    let friendship = (rel.friendship / 100.0).clamp(0.0, 1.0);
    let f = match state {
        CharacterState::Playing => match level {
            RelationshipLevel::Stranger => 0.85,
            RelationshipLevel::Acquaintance => 0.95,
            RelationshipLevel::Friend => 1.08,
            RelationshipLevel::CloseFriend => 1.18,
            RelationshipLevel::BestFriend => 1.28,
        },
        CharacterState::Begging => match level {
            RelationshipLevel::Stranger => 0.72,
            RelationshipLevel::Acquaintance => 0.86,
            RelationshipLevel::Friend => 1.0,
            RelationshipLevel::CloseFriend => 1.1,
            RelationshipLevel::BestFriend => 1.2,
        },
        CharacterState::Working => 1.0 + 0.12 * friendship,
        CharacterState::Resting => 1.05 - 0.08 * friendship,
        _ => 1.0,
    };
    clamp_factor(f, 0.4, 2.0)
}

/// Habit multiplier for an FSM state. Formed activity habits directly boost their state;
/// a formed favorite drink makes the character ask for it more often.
pub fn habit_factor(habits: &Habits, state: CharacterState) -> f32 {
    let mut f = 1.0_f32;
    let state_key = serde_json::to_value(state)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    let key = format!("activity:{state_key}");
    if let Some(h) = habits.get(&key).filter(|h| h.formed) {
        let s = (h.strength / 100.0).clamp(0.0, 1.0);
        f *= 1.0 + 0.35 * s;
    }
    if state == CharacterState::Begging {
        if let Some(fav) = habits.favorite_drink() {
            let s = (fav.strength / 100.0).clamp(0.0, 1.0);
            f *= 1.0 + 0.22 * s;
        }
    }
    clamp_factor(f, 0.5, 2.0)
}

/// Memory multiplier: recent important memories associated with a state's theme.
pub fn memory_factor(bank: &MemoryBank, state: CharacterState, now: f64) -> f32 {
    let mut positive = 0.0_f32;
    let mut negative = 0.0_f32;
    for m in bank.iter_all() {
        if !m.importance.is_finite() || m.importance <= 4.0 {
            continue;
        }
        let age_hours = ((now - m.time).max(0.0) / 3600.0) as f32;
        let recency = 1.0 / (1.0 + age_hours * 0.6);
        let weight = (m.importance / 100.0) * recency;
        let kind_match = match state {
            CharacterState::Playing => matches!(m.kind, MemoryType::Play | MemoryType::Prank),
            CharacterState::Working => m.kind == MemoryType::Work,
            CharacterState::Begging => matches!(m.kind, MemoryType::Gift | MemoryType::Drink | MemoryType::Preference),
            CharacterState::Resting | CharacterState::Sleeping => m.kind == MemoryType::Rest,
            _ => false,
        };
        let text_match = match state {
            CharacterState::Playing => m.matches_tag("play") || m.matches_tag("игр"),
            CharacterState::Working => m.matches_tag("work") || m.matches_tag("работ"),
            CharacterState::Begging => m.matches_tag("drink") || m.matches_tag("напит"),
            _ => false,
        };
        if kind_match || text_match {
            if m.emotion == Emotion::Happy
                || m.emotion == Emotion::Excited
                || m.emotion == Emotion::Affectionate
                || m.kind == MemoryType::Gift
            {
                positive += weight;
            } else if m.kind == MemoryType::Conflict || m.emotion == Emotion::Angry {
                negative += weight;
            }
        }
    }
    let f = 1.0 + (positive - negative) * 0.30;
    clamp_factor(f, 0.6, 1.5)
}

/// Routine multiplier for an FSM state at `local_hour` (`0..24`).
pub fn routine_factor(cfg: &SocialConfig, state: CharacterState, local_hour: f32) -> f32 {
    let mut f = 1.0_f32;
    let hour = if local_hour.is_finite() {
        local_hour.rem_euclid(24.0)
    } else {
        12.0
    };
    for slot in &cfg.routine {
        if slot.contains_hour(hour) {
            if let Some(pref) = slot.factor_for(state) {
                f *= pref.clamp(0.25, 4.0);
            }
        }
    }
    clamp_factor(
        f,
        cfg.min_route_factor.clamp(0.1, 1.0),
        cfg.max_route_factor.clamp(1.0, 4.0),
    )
}

// ---------------------------------------------------------------------------------------------
// Validation helpers
// ---------------------------------------------------------------------------------------------

/// Validates the personality-related sections of a character definition, appending Russian
/// error messages. Called from `characters::validate_definition`.
pub fn validate_sections(def: &crate::characters::CharacterDefinition, errors: &mut Vec<String>) {
    // Personality traits.
    for (name, value) in def.personality.traits.iter() {
        if !value.is_finite() || !(0.0..=100.0).contains(&value) {
            errors.push(format!(
                "personality.traits.{name} must be within 0..=100 (got {value})"
            ));
        }
    }

    // Mood.
    let mood = &def.mood;
    if !mood.initial.is_valid() {
        errors.push("mood.initial must contain finite values within 0..=100".to_string());
    }
    if !mood.baseline.is_valid() {
        errors.push("mood.baseline must contain finite values within 0..=100".to_string());
    }
    for (name, value) in [
        ("recovery_per_min", mood.recovery_per_min),
        ("stress_decay_per_min", mood.stress_decay_per_min),
        ("excitement_decay_per_min", mood.excitement_decay_per_min),
        ("loneliness_per_min", mood.loneliness_per_min),
    ] {
        if !value.is_finite() || value < 0.0 {
            errors.push(format!("mood.{name} must be finite and non-negative"));
        }
    }
    if mood.max_active_effects == 0 || mood.max_active_effects > 8 {
        errors.push("mood.max_active_effects must be within 1..=8".to_string());
    }
    for (key, reaction) in &mood.event_reactions {
        if !reaction.delta.is_finite() {
            errors.push(format!("mood.event_reactions.{key}.delta contains non-finite values"));
        }
        if !(reaction.intensity.is_finite() && (0.0..=100.0).contains(&reaction.intensity)) {
            errors.push(format!("mood.event_reactions.{key}.intensity must be within 0..=100"));
        }
        if !(reaction.duration_secs.is_finite() && reaction.duration_secs >= 0.0) {
            errors.push(format!("mood.event_reactions.{key}.duration_secs must be non-negative"));
        }
        for (trait_name, influence) in &reaction.trait_influence {
            if !TRAIT_IDS.contains(&trait_name.as_str()) {
                errors.push(format!(
                    "mood.event_reactions.{key}.trait_influence references unknown trait '{trait_name}'"
                ));
            }
            if !influence.is_finite() {
                errors.push(format!(
                    "mood.event_reactions.{key}.trait_influence.{trait_name} must be finite"
                ));
            }
        }
    }

    // Social.
    let social = &def.social;
    if !(social.check_interval_secs.is_finite() && social.check_interval_secs >= 0.5) {
        errors.push("social.check_interval_secs must be finite and >= 0.5".to_string());
    }
    if !(social.initial_delay_secs.is_finite() && social.initial_delay_secs >= 0.0) {
        errors.push("social.initial_delay_secs must be finite and non-negative".to_string());
    }
    if !(social.min_gap_secs.is_finite() && social.min_gap_secs >= 0.0) {
        errors.push("social.min_gap_secs must be finite and non-negative".to_string());
    }
    if social.max_per_hour == 0 {
        errors.push("social.max_per_hour must be positive".to_string());
    }
    if social.max_active == 0 || social.max_active > 64 {
        errors.push("social.max_active must be within 1..=64".to_string());
    }
    if !(social.ui_suppress_grace_secs.is_finite() && social.ui_suppress_grace_secs >= 0.0) {
        errors.push("social.ui_suppress_grace_secs must be finite and non-negative".to_string());
    }
    if !(social.min_route_factor.is_finite()
        && social.min_route_factor > 0.0
        && social.min_route_factor <= 1.0)
    {
        errors.push("social.min_route_factor must be within (0; 1]".to_string());
    }
    if !(social.max_route_factor.is_finite()
        && social.max_route_factor >= 1.0
        && social.max_route_factor <= 4.0)
        || social.max_route_factor < social.min_route_factor
    {
        errors.push("social.max_route_factor must be within [1; 4] and >= min_route_factor".to_string());
    }
    for (id, init) in &social.initiatives {
        if !(init.cooldown_secs.is_finite() && init.cooldown_secs >= 0.0) {
            errors.push(format!("social.initiatives.{id}.cooldown_secs must be non-negative"));
        }
        if !(init.chance.is_finite() && (0.0..=1.0).contains(&init.chance)) {
            errors.push(format!("social.initiatives.{id}.chance must be within 0..=1"));
        }
        if !init.priority.is_finite() {
            errors.push(format!("social.initiatives.{id}.priority must be finite"));
        }
    }
    let rel_cfg = &social.relationship;
    let mut last_lvl = f32::NEG_INFINITY;
    for (i, t) in rel_cfg.levels.iter().enumerate() {
        if !t.is_finite() || *t <= last_lvl || *t > 100.0 {
            errors.push(format!(
                "social.relationship.levels[{i}] must be strictly ascending within 0..=100"
            ));
        }
        last_lvl = *t;
    }
    for (name, delta) in [
        ("talk_gain", &rel_cfg.talk_gain),
        ("pet_gain", &rel_cfg.pet_gain),
        ("feed_gain", &rel_cfg.feed_gain),
        ("drink_gain", &rel_cfg.drink_gain),
        ("play_gain", &rel_cfg.play_gain),
        ("work_gain", &rel_cfg.work_gain),
        ("break_gain", &rel_cfg.break_gain),
        ("rejected_penalty", &rel_cfg.rejected_penalty),
        ("ignored_penalty", &rel_cfg.ignored_penalty),
        ("hourly_drift", &rel_cfg.hourly_drift),
    ] {
        if !delta.is_finite() {
            errors.push(format!("social.relationship.{name} contains non-finite values"));
        }
    }
    if !rel_cfg.initial.clamped().eq(&rel_cfg.initial) {
        errors.push("social.relationship.initial values must be within 0..=100".to_string());
    }
    for (i, slot) in social.routine.iter().enumerate() {
        if !(slot.start_hour.is_finite() && (0.0..=24.0).contains(&slot.start_hour)) {
            errors.push(format!("social.routine[{i}].start_hour must be within 0..=24"));
        }
        if !(slot.end_hour.is_finite() && (0.0..=24.0).contains(&slot.end_hour)) {
            errors.push(format!("social.routine[{i}].end_hour must be within 0..=24"));
        }
        for (state, factor) in &slot.preferences {
            if !(factor.is_finite() && *factor > 0.0 && *factor <= 4.0) {
                errors.push(format!(
                    "social.routine[{i}].preferences.{} must be within (0; 4]",
                    state_key_of(*state)
                ));
            }
        }
    }

    // Memory.
    let memory = &def.memory;
    if memory.short_term_limit == 0 || memory.long_term_limit == 0 || memory.episodic_limit == 0 {
        errors.push("memory limits must be positive".to_string());
    }
    if memory.short_term_limit > 4096 || memory.long_term_limit > 4096 || memory.episodic_limit > 4096 {
        errors.push("memory limits are unreasonably large (max 4096)".to_string());
    }
    if !(memory.importance_decay_per_hour.is_finite() && memory.importance_decay_per_hour >= 0.0) {
        errors.push("memory.importance_decay_per_hour must be non-negative".to_string());
    }
    if !(memory.forget_threshold.is_finite() && memory.forget_threshold >= 0.0) {
        errors.push("memory.forget_threshold must be non-negative".to_string());
    }
    if memory.aggregate_min_repetitions < 2 {
        errors.push("memory.aggregate_min_repetitions must be >= 2".to_string());
    }
    if !(memory.episodic_importance_threshold.is_finite()
        && (0.0..=100.0).contains(&memory.episodic_importance_threshold))
    {
        errors.push("memory.episodic_importance_threshold must be within 0..=100".to_string());
    }
    if !(memory.max_importance.is_finite() && memory.max_importance > 0.0 && memory.max_importance <= 100.0) {
        errors.push("memory.max_importance must be within (0; 100]".to_string());
    }

    // Habits.
    let habits = &def.habits;
    if habits.max_habits == 0 || habits.max_habits > 128 {
        errors.push("habits.max_habits must be within 1..=128".to_string());
    }
    if habits.formation_repetitions == 0 {
        errors.push("habits.formation_repetitions must be positive".to_string());
    }
    if !(habits.strength_per_repetition.is_finite() && habits.strength_per_repetition > 0.0) {
        errors.push("habits.strength_per_repetition must be positive".to_string());
    }
    if !(habits.max_strength.is_finite() && habits.max_strength > 0.0 && habits.max_strength <= 1000.0) {
        errors.push("habits.max_strength must be within (0; 1000]".to_string());
    }
    if !(habits.decay_per_hour.is_finite() && habits.decay_per_hour >= 0.0) {
        errors.push("habits.decay_per_hour must be non-negative".to_string());
    }
    if !(habits.forget_threshold.is_finite() && habits.forget_threshold >= 0.0) {
        errors.push("habits.forget_threshold must be non-negative".to_string());
    }
    if !(habits.reinforce_strength.is_finite() && habits.reinforce_strength >= 0.0) {
        errors.push("habits.reinforce_strength must be non-negative".to_string());
    }

    // Dialogue.
    let dialogue = &def.dialogue;
    if dialogue.anti_repeat_window > 64 {
        errors.push("dialogue.anti_repeat_window must be <= 64".to_string());
    }
    if !(dialogue.default_rule_cooldown_secs.is_finite() && dialogue.default_rule_cooldown_secs >= 0.0) {
        errors.push("dialogue.default_rule_cooldown_secs must be non-negative".to_string());
    }
    let mut rule_ids = BTreeSet::new();
    for (i, rule) in dialogue.rules.iter().enumerate() {
        let rid = if rule.id.trim().is_empty() {
            format!("#{i}")
        } else {
            rule.id.clone()
        };
        if rule.id.trim().is_empty() {
            errors.push(format!("dialogue.rules[{i}].id must not be empty"));
        } else if !rule_ids.insert(rule.id.as_str()) {
            errors.push(format!("duplicate dialogue rule id '{}'", rule.id));
        }
        if rule.category.trim().is_empty() {
            errors.push(format!("dialogue.rules[{rid}].category must not be empty"));
        }
        if !rule.priority.is_finite() {
            errors.push(format!("dialogue.rules[{rid}].priority must be finite"));
        }
        if let (Some(min), Some(max)) = (rule.relationship_min, rule.relationship_max) {
            if min > max {
                errors.push(format!(
                    "dialogue.rules[{rid}] relationship_min > relationship_max"
                ));
            }
        }
        for v in [rule.relationship_min, rule.relationship_max] {
            if let Some(v) = v {
                if !(v.is_finite() && (0.0..=100.0).contains(&v)) {
                    errors.push(format!("dialogue.rules[{rid}] relationship bounds must be within 0..=100"));
                }
            }
        }
        if let Some(cd) = rule.cooldown_secs {
            if !(cd.is_finite() && cd >= 0.0) {
                errors.push(format!("dialogue.rules[{rid}].cooldown_secs must be non-negative"));
            }
        }
        for v in [rule.hour_min, rule.hour_max] {
            if let Some(v) = v {
                if !(v.is_finite() && (0.0..=24.0).contains(&v)) {
                    errors.push(format!("dialogue.rules[{rid}] hour bounds must be within 0..=24"));
                }
            }
        }
        if rule.lines.is_empty() {
            if rule.category == "*" {
                errors.push(format!(
                    "dialogue.rules[{rid}] has no lines and wildcard category '*'"
                ));
            } else if !def.phrases.has_category(&rule.category) {
                errors.push(format!(
                    "dialogue.rules[{rid}] has no lines and phrases category '{}' is missing",
                    rule.category
                ));
            }
        }
    }
}

fn state_key_of(state: CharacterState) -> String {
    serde_json::to_value(state)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{state:?}"))
}

use std::collections::BTreeSet;

/// Convenience: check whether a need value is within an optional `[min, max]` range.
pub fn need_in_range(needs: &Needs, id: &str, min: Option<f32>, max: Option<f32>) -> bool {
    let v = needs.get(id);
    min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m)
}

/// Re-exported default for JSON configs that omit fields.
pub fn unit_default() -> f32 {
    1.0
}

#[allow(dead_code)]
fn _keep_helpers_used(_: fn() -> f32) {
    let _ = default_true;
    let _ = default_one;
    let _ = unit_default;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trait_iteration_and_validation() {
        let t = PersonalityTraits::default();
        assert!(t.is_valid());
        assert_eq!(t.iter().len(), 10);
        assert_eq!(t.get("sociability"), Some(50.0));
        assert!(t.get("unknown").is_none());
        let mut bad = t;
        bad.laziness = 120.0;
        assert!(!bad.is_valid());
    }

    #[test]
    fn relationship_levels_follow_thresholds() {
        let t = [20.0, 40.0, 60.0, 80.0];
        assert_eq!(RelationshipLevel::from_friendship(0.0, t), RelationshipLevel::Stranger);
        assert_eq!(RelationshipLevel::from_friendship(19.9, t), RelationshipLevel::Stranger);
        assert_eq!(RelationshipLevel::from_friendship(20.0, t), RelationshipLevel::Acquaintance);
        assert_eq!(RelationshipLevel::from_friendship(40.0, t), RelationshipLevel::Friend);
        assert_eq!(RelationshipLevel::from_friendship(60.0, t), RelationshipLevel::CloseFriend);
        assert_eq!(RelationshipLevel::from_friendship(80.0, t), RelationshipLevel::BestFriend);
        assert_eq!(RelationshipLevel::from_friendship(100.0, t), RelationshipLevel::BestFriend);
        for (i, lvl) in RelationshipLevel::ALL.iter().enumerate() {
            assert!(!lvl.label_ru().is_empty());
            assert_eq!(*lvl as usize, i);
        }
        assert_eq!(Emotion::ALL.len(), 10);
    }

    #[test]
    fn mood_effects_limited_and_emotion_changes() {
        let mut mood = MoodState::from_config(&MoodConfig::default());
        for (i, emotion) in [Emotion::Happy, Emotion::Excited, Emotion::Angry, Emotion::Lonely, Emotion::Curious]
            .into_iter()
            .enumerate()
        {
            mood.push_effect(
                EmotionEffect {
                    emotion,
                    intensity: 40.0 + i as f32 * 10.0,
                    remaining_secs: 10.0,
                },
                3,
            );
            assert!(mood.effects.len() <= 3);
        }
        let dom = mood.dominant_effect().unwrap();
        assert_eq!(dom.emotion, Emotion::Curious);
        let before = mood.emotion;
        let prev = mood.recompute_emotion();
        assert_eq!(prev, before);
        assert_eq!(mood.emotion, Emotion::Curious);
    }

    #[test]
    fn memory_bank_limits_and_tags() {
        let mut bank = MemoryBank::default();
        for i in 0..5 {
            let id = bank.new_id();
            bank.push_short(
                MemoryEntry {
                    id,
                    kind: MemoryType::Gift,
                    time: i as f64,
                    subject: "user".into(),
                    object: "beer".into(),
                    importance: 10.0 + i as f32,
                    emotion: Emotion::Happy,
                    context: format!("Подарок #{i}"),
                    repetitions: 1,
                },
                3,
            );
        }
        assert_eq!(bank.short_term.len(), 3);
        assert!(bank.short_term.iter().all(|m| m.importance >= 12.0));
        assert!(bank.has_tag("gift"));
        assert!(bank.has_tag("beer"));
        assert!(bank.has_tag("user"));
        assert!(!bank.has_tag("work"));
        assert!(bank.find_tag("gift").is_some());
        assert_eq!(bank.short_term[0].summary(), bank.short_term[0].summary());
    }

    #[test]
    fn habit_matching_and_favorite_drink() {
        let mut h = Habits::default();
        h.habits.push(Habit {
            key: "drink_preference:beer".into(),
            label: "Любимый напиток: Пиво".into(),
            repetitions: 4,
            strength: 90.0,
            formed: true,
            last_time: 10.0,
        });
        assert!(h.formed("drink_preference:beer"));
        assert!(h.has_formed_tag("beer"));
        assert!(h.has_formed_tag("drink_preference:beer"));
        assert!(!h.has_formed_tag("vodka"));
        assert_eq!(h.favorite_drink_key(), Some("beer"));
    }

    #[test]
    fn routine_wraps_midnight_and_clamps() {
        let cfg = SocialConfig::default();
        let night = routine_factor(&cfg, CharacterState::Sleeping, 2.0);
        let noon = routine_factor(&cfg, CharacterState::Sleeping, 12.0);
        assert!(night > noon);
        let wrapped = RoutineSlot {
            start_hour: 22.0,
            end_hour: 5.0,
            label: "Ночь".into(),
            preferences: BTreeMap::from([(CharacterState::Sleeping, 1.3)]),
        };
        assert!(wrapped.contains_hour(23.0));
        assert!(wrapped.contains_hour(4.5));
        assert!(!wrapped.contains_hour(5.0));
        assert!(!wrapped.contains_hour(12.0));
        let rule = DialogueRule {
            hour_min: Some(22.0),
            hour_max: Some(6.0),
            ..DialogueRule::default()
        };
        assert!(rule.hour_matches(23.0));
        assert!(rule.hour_matches(1.0));
        assert!(!rule.hour_matches(12.0));
    }
}
