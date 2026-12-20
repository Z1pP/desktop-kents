//! Data-driven behavior profile (8.2): weighted options, conditions, modifiers, timers and
//! character-specific tuning. All values are read from `character.json` so that new characters
//! can be added without touching the engine.

use crate::needs::NeedDelta;
use crate::state::CharacterState;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Hard condition on a need: value must be within `[min, max]` when specified.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NeedCondition {
    pub need: String,
    #[serde(default)]
    pub min: Option<f32>,
    #[serde(default)]
    pub max: Option<f32>,
}

impl NeedCondition {
    pub fn is_satisfied(&self, value: f32) -> bool {
        if let Some(min) = self.min {
            if value < min {
                return false;
            }
        }
        if let Some(max) = self.max {
            if value > max {
                return false;
            }
        }
        true
    }
}

/// Multiplicative weight modifier that applies while a need is below/above a threshold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeightModifier {
    pub need: String,
    #[serde(default)]
    pub below: Option<f32>,
    #[serde(default)]
    pub above: Option<f32>,
    pub factor: f32,
}

impl WeightModifier {
    pub fn applies(&self, value: f32) -> bool {
        if let Some(below) = self.below {
            if value >= below {
                return false;
            }
        }
        if let Some(above) = self.above {
            if value <= above {
                return false;
            }
        }
        true
    }
}

/// One selectable action of the behavior selector.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BehaviorOption {
    pub state: CharacterState,
    pub weight: f32,
    #[serde(default)]
    pub conditions: Vec<NeedCondition>,
    #[serde(default)]
    pub modifiers: Vec<WeightModifier>,
    /// Optional override of the state duration `[min, max]` seconds.
    #[serde(default)]
    pub duration: Option<[f32; 2]>,
    /// Optional cooldown after this action ends; defaults to `BehaviorProfile::cooldowns`.
    #[serde(default)]
    pub cooldown_secs: Option<f32>,
}

/// Irritation growth caused by ignoring the character (7.5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NeglectConfig {
    pub enabled: bool,
    /// Time without interaction before neglect starts to irritate the character.
    pub grace_secs: f32,
    /// Time after `grace_secs` until neglect irritation reaches its maximum.
    pub ramp_secs: f32,
    /// Extra irritation per minute at maximum neglect.
    pub irritation_per_min: f32,
}

impl Default for NeglectConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            grace_secs: 90.0,
            ramp_secs: 240.0,
            irritation_per_min: 2.2,
        }
    }
}

/// Random desire-to-work mechanic (6.2): 80% of the time the character does not want to work,
/// in 20% of cases a desire to work appears. He may refuse if tired or irritated.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkConfig {
    pub roll_interval: [f32; 2],
    /// Probability of a "wants to work" roll (0.2 = 20%).
    pub chance: f32,
    /// Range of `work_desire` assigned when the character wants to work.
    pub want_range: [f32; 2],
    /// Range of `work_desire` assigned when he does not want to work.
    pub no_want_range: [f32; 2],
    /// Refuses to work when energy is below this value.
    pub refuse_energy_below: f32,
    /// Refuses to work when irritation is above this value.
    pub refuse_irritation_above: f32,
    /// `work_desire` assigned after a refusal.
    pub refuse_work_desire: f32,
    /// `work_desire` assigned after finishing a work session.
    pub completion_work_desire: f32,
    /// Min/max duration of a work session in seconds.
    pub duration: [f32; 2],
}

impl Default for WorkConfig {
    fn default() -> Self {
        Self {
            roll_interval: [50.0, 110.0],
            chance: 0.2,
            want_range: [55.0, 90.0],
            no_want_range: [0.0, 25.0],
            refuse_energy_below: 25.0,
            refuse_irritation_above: 60.0,
            refuse_work_desire: 15.0,
            completion_work_desire: 5.0,
            duration: [10.0, 18.0],
        }
    }
}

/// Timer break-offer settings (7.6). The user-facing frequency setting selects one of the three
/// profiles; `auto_interval` controls how often the character offers breaks on his own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BreakOfferConfig {
    pub chance_rare: f32,
    pub chance_normal: f32,
    pub chance_often: f32,
    pub cooldown_rare: f32,
    pub cooldown_normal: f32,
    pub cooldown_often: f32,
    pub auto_interval_rare: f32,
    pub auto_interval_normal: f32,
    pub auto_interval_often: f32,
    /// How long the character plays the offer animation.
    pub offer_duration: f32,
    /// Max time to reach the cursor before the offer is cancelled.
    pub walk_timeout: f32,
    /// How long a finished-timer offer stays pending while the character is busy.
    pub pending_timeout: f32,
}

impl Default for BreakOfferConfig {
    fn default() -> Self {
        Self {
            chance_rare: 0.45,
            chance_normal: 0.8,
            chance_often: 1.0,
            cooldown_rare: 600.0,
            cooldown_normal: 300.0,
            cooldown_often: 150.0,
            auto_interval_rare: 1500.0,
            auto_interval_normal: 800.0,
            auto_interval_often: 360.0,
            offer_duration: 3.2,
            walk_timeout: 14.0,
            pending_timeout: 45.0,
        }
    }
}

/// Prank weights and parameters (7.5). All pranks exist only in the virtual overlay layer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrankConfig {
    pub interval: [f32; 2],
    pub initial_delay: [f32; 2],
    pub lie_duration: [f32; 2],
    /// Prank weights keyed by prank id: `move_bottle`, `lie_down`, `bubble_storm`, `fake_icons`, `litter`.
    pub weights: BTreeMap<String, f32>,
    /// Item definitions spawned by the `litter` prank.
    pub litter_items: Vec<String>,
    /// Texts shown in the `bubble_storm` prank.
    pub bubble_texts: Vec<String>,
    /// Labels of virtual (fake) desktop shortcuts drawn by the `fake_icons` prank.
    pub icon_labels: Vec<String>,
    /// How long virtual shortcut images stay on screen.
    pub fake_icon_ttl: [f32; 2],
    /// Maximum number of simultaneously visible fake shortcut icons.
    pub max_fake_icons: u32,
}

impl Default for PrankConfig {
    fn default() -> Self {
        Self {
            interval: [5.0, 9.0],
            initial_delay: [2.0, 4.0],
            lie_duration: [4.0, 8.0],
            weights: BTreeMap::from([
                ("move_bottle".to_string(), 3.0),
                ("lie_down".to_string(), 2.0),
                ("bubble_storm".to_string(), 2.5),
                ("fake_icons".to_string(), 2.0),
                ("litter".to_string(), 3.0),
            ]),
            litter_items: vec!["crumpled_paper".to_string()],
            bubble_texts: vec![
                "ЫЫЫ!".to_string(),
                "Иди работай!".to_string(),
                "Налей лучше!".to_string(),
                "Скучно!".to_string(),
            ],
            icon_labels: vec![
                "Мои документы".to_string(),
                "Корзина".to_string(),
                "Отчёт.txt".to_string(),
                "Не трогать!".to_string(),
                "Секрет".to_string(),
            ],
            fake_icon_ttl: [6.0, 10.0],
            max_fake_icons: 5,
        }
    }
}

/// Begging behavior tuning.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BeggingConfig {
    /// Irritation added when a begging episode ends without a drink.
    pub ignored_irritation: f32,
    /// Irritation removed when the user gives a drink during begging / while angry.
    pub fulfilled_irritation: f32,
    /// Below this satiety the character rather complains about hunger.
    pub hunger_threshold: f32,
    /// Probability of a hungry phrase instead of a drink phrase when hungry.
    pub hungry_phrase_chance: f32,
}

impl Default for BeggingConfig {
    fn default() -> Self {
        Self {
            ignored_irritation: 8.0,
            fulfilled_irritation: 10.0,
            hunger_threshold: 38.0,
            hungry_phrase_chance: 0.6,
        }
    }
}

/// Drinking flow tuning.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrinkingConfig {
    /// Horizontal distance from the character at which a handed drink is placed on the floor.
    pub give_offset: f32,
    /// Distance at which the character picks up the drink.
    pub pickup_distance: f32,
    /// If the drink target is farther than this, the character ignores it (safety).
    pub max_fetch_distance: f32,
}

impl Default for DrinkingConfig {
    fn default() -> Self {
        Self {
            give_offset: 130.0,
            pickup_distance: 22.0,
            max_fetch_distance: 12_000.0,
        }
    }
}

/// Movement tuning; all distances/speeds are in base (scale 1) pixels and multiplied by the world
/// scale at runtime.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MovementConfig {
    pub walk_speed: f32,
    pub climb_speed: f32,
    pub gravity: f32,
    pub alcohol_wobble: f32,
    pub min_walk_distance: f32,
    pub max_walk_distance: f32,
    pub walk_timeout: f32,
    pub arrival_epsilon: f32,
    pub turn_anim_time: f32,
}

impl Default for MovementConfig {
    fn default() -> Self {
        Self {
            walk_speed: 85.0,
            climb_speed: 260.0,
            gravity: 2400.0,
            alcohol_wobble: 0.35,
            min_walk_distance: 120.0,
            max_walk_distance: 520.0,
            walk_timeout: 14.0,
            arrival_epsilon: 2.0,
            turn_anim_time: 0.25,
        }
    }
}

fn default_repeat_penalty() -> f32 {
    0.3
}
fn default_recent_memory() -> usize {
    3
}
fn default_irritation_thresholds() -> [f32; 3] {
    [25.0, 50.0, 75.0]
}
fn default_anger_exit() -> f32 {
    55.0
}
fn default_idle_mutter() -> [f32; 2] {
    [14.0, 30.0]
}
fn default_phrase_cooldown() -> f32 {
    45.0
}
fn default_threshold_speech_cooldown() -> f32 {
    60.0
}

fn default_state_durations() -> BTreeMap<CharacterState, [f32; 2]> {
    BTreeMap::from([
        (CharacterState::Idle, [2.0, 5.0]),
        (CharacterState::Walking, [3.0, 8.0]),
        (CharacterState::Sleeping, [18.0, 32.0]),
        (CharacterState::Resting, [3.0, 6.0]),
        (CharacterState::Begging, [4.0, 7.0]),
        (CharacterState::Playing, [3.0, 5.0]),
        (CharacterState::Working, [10.0, 18.0]),
        (CharacterState::Interacting, [1.6, 2.4]),
        (CharacterState::Angry, [5.0, 9.0]),
    ])
}

/// Complete behavior profile of a character. Every field has a sensible default, so a pack only
/// needs to specify what makes it unique.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BehaviorProfile {
    /// Weight factor applied when the same action is still in recent memory (anti-repetition).
    pub repeat_penalty: f32,
    /// Number of recent actions remembered for `repeat_penalty`.
    pub recent_memory: usize,
    /// Selectable actions with weights, conditions and modifiers.
    pub options: Vec<BehaviorOption>,
    /// Fallback duration ranges per state.
    pub state_durations: BTreeMap<CharacterState, [f32; 2]>,
    /// Extra per-minute rates per state, added to each need's base rate.
    pub state_need_rates: BTreeMap<CharacterState, BTreeMap<String, f32>>,
    /// Cooldown in seconds after a state finishes (overridden by option.cooldown_secs).
    pub cooldowns: BTreeMap<CharacterState, f32>,
    /// Irritation thresholds for Displeased / Irritated / VeryIrritated.
    pub irritation_thresholds: [f32; 3],
    /// The Angry state ends when irritation drops below this value (hysteresis).
    pub anger_exit_threshold: f32,
    pub neglect: NeglectConfig,
    pub work: WorkConfig,
    pub breaks: BreakOfferConfig,
    pub pranks: PrankConfig,
    pub begging: BeggingConfig,
    pub drinking: DrinkingConfig,
    pub movement: MovementConfig,
    /// Effects applied by the "Feed" button.
    pub feed_effect: Vec<NeedDelta>,
    /// Effects applied by "Talk".
    pub talk_effect: Vec<NeedDelta>,
    /// Effects applied by "Pet".
    pub pet_effect: Vec<NeedDelta>,
    /// Irritation reduction when a drink is given while the character is angry.
    pub give_while_angry_irritation: f32,
    /// Interval between random idle phrases.
    pub idle_mutter_interval: [f32; 2],
    /// Global speech cooldown after any phrase (seconds).
    pub phrase_cooldown: f32,
    /// Cooldown for need-threshold phrases.
    pub threshold_speech_cooldown: f32,
    /// Inactivity after which the work-desire roll happens.
    pub work_desire_initial: f32,
}

impl Default for BehaviorProfile {
    fn default() -> Self {
        Self {
            repeat_penalty: default_repeat_penalty(),
            recent_memory: default_recent_memory(),
            options: Vec::new(),
            state_durations: default_state_durations(),
            state_need_rates: BTreeMap::new(),
            cooldowns: BTreeMap::new(),
            irritation_thresholds: default_irritation_thresholds(),
            anger_exit_threshold: default_anger_exit(),
            neglect: NeglectConfig::default(),
            work: WorkConfig::default(),
            breaks: BreakOfferConfig::default(),
            pranks: PrankConfig::default(),
            begging: BeggingConfig::default(),
            drinking: DrinkingConfig::default(),
            movement: MovementConfig::default(),
            feed_effect: vec![
                NeedDelta {
                    need: "satiety".into(),
                    amount: 45.0,
                },
                NeedDelta {
                    need: "hydration".into(),
                    amount: 5.0,
                },
                NeedDelta {
                    need: "irritation".into(),
                    amount: -10.0,
                },
            ],
            talk_effect: vec![NeedDelta {
                need: "irritation".into(),
                amount: -7.0,
            }],
            pet_effect: vec![NeedDelta {
                need: "irritation".into(),
                amount: -13.0,
            }],
            give_while_angry_irritation: 12.0,
            idle_mutter_interval: default_idle_mutter(),
            phrase_cooldown: default_phrase_cooldown(),
            threshold_speech_cooldown: default_threshold_speech_cooldown(),
            work_desire_initial: 10.0,
        }
    }
}

/// Converts a `CharacterState` key into its JSON/serde name (used in config validation messages).
pub fn state_key(state: CharacterState) -> String {
    serde_json::to_value(state)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{state:?}"))
}
