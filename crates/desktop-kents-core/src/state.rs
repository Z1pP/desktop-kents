//! Enumerations describing the character finite-state machine.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Finite-state machine states of a character.
///
/// The order is stable and used for deterministic iteration / serialisation of maps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CharacterState {
    /// Stands idle.
    Idle,
    /// Walks towards a target.
    Walking,
    /// Consumes a drink (managed by the drinking system).
    Drinking,
    /// Sleeps, restores energy.
    Sleeping,
    /// Very irritated: performs pranks (entered automatically at the top irritation level).
    Angry,
    /// Asks the user for a drink / food.
    Begging,
    /// Plays / has fun.
    Playing,
    /// Works (only with a sufficiently high work desire).
    Working,
    /// Short reaction to a user interaction (talk / pet / break offer).
    Interacting,
    /// Rests (sits), restores energy and calms down.
    Resting,
}

impl CharacterState {
    /// All states in declaration order.
    pub const ALL: [CharacterState; 10] = [
        CharacterState::Idle,
        CharacterState::Walking,
        CharacterState::Drinking,
        CharacterState::Sleeping,
        CharacterState::Angry,
        CharacterState::Begging,
        CharacterState::Playing,
        CharacterState::Working,
        CharacterState::Interacting,
        CharacterState::Resting,
    ];

    /// Human readable Russian label used in the character panel and settings.
    pub fn label_ru(self) -> &'static str {
        match self {
            CharacterState::Idle => "Простаивает",
            CharacterState::Walking => "Гуляет",
            CharacterState::Drinking => "Выпивает",
            CharacterState::Sleeping => "Спит",
            CharacterState::Angry => "Злится",
            CharacterState::Begging => "Клянчит",
            CharacterState::Playing => "Развлекается",
            CharacterState::Working => "Работает",
            CharacterState::Interacting => "Общается",
            CharacterState::Resting => "Отдыхает",
        }
    }

    /// States that the behavior selector is allowed to pick directly.
    pub fn is_selectable(self) -> bool {
        matches!(
            self,
            CharacterState::Idle
                | CharacterState::Walking
                | CharacterState::Sleeping
                | CharacterState::Begging
                | CharacterState::Playing
                | CharacterState::Working
                | CharacterState::Resting
        )
    }
}

impl fmt::Display for CharacterState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| format!("{self:?}"));
        f.write_str(&s)
    }
}

/// Kinds of user interactions tracked by the event bus and character panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionKind {
    Talk,
    Pet,
    Feed,
    GiveDrink,
    Drag,
    BreakOffer,
}

/// Tone of a speech bubble. Controls bubble colours in the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechTone {
    Normal,
    Happy,
    Angry,
    Begging,
}

/// Irritation levels (7.5): calm, displeased, irritated, very irritated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IrritationLevel {
    Calm = 0,
    Displeased = 1,
    Irritated = 2,
    VeryIrritated = 3,
}

impl IrritationLevel {
    /// Computes the level from the irritation value and three ascending thresholds
    /// (defaults: 25 / 50 / 75).
    pub fn from_value(value: f32, thresholds: [f32; 3]) -> Self {
        if value >= thresholds[2] {
            IrritationLevel::VeryIrritated
        } else if value >= thresholds[1] {
            IrritationLevel::Irritated
        } else if value >= thresholds[0] {
            IrritationLevel::Displeased
        } else {
            IrritationLevel::Calm
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            IrritationLevel::Calm => "Спокойный",
            IrritationLevel::Displeased => "Недовольный",
            IrritationLevel::Irritated => "Раздражённый",
            IrritationLevel::VeryIrritated => "Очень раздражённый",
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_serialization_roundtrip() {
        for state in CharacterState::ALL {
            let json = serde_json::to_string(&state).unwrap();
            let back: CharacterState = serde_json::from_str(&json).unwrap();
            assert_eq!(state, back);
        }
        assert_eq!(
            serde_json::to_string(&CharacterState::Idle).unwrap(),
            "\"idle\""
        );
    }

    #[test]
    fn irritation_levels() {
        let t = [25.0, 50.0, 75.0];
        assert_eq!(IrritationLevel::from_value(0.0, t), IrritationLevel::Calm);
        assert_eq!(IrritationLevel::from_value(25.0, t), IrritationLevel::Displeased);
        assert_eq!(IrritationLevel::from_value(50.0, t), IrritationLevel::Irritated);
        assert_eq!(
            IrritationLevel::from_value(75.0, t),
            IrritationLevel::VeryIrritated
        );
    }
}
