//! Item definitions (11): drinks, food, waste, decorations, tools, special items.
//!
//! Categories are plain strings (with a documented vocabulary) so new categories can be added
//! without changing the core architecture.

use crate::needs::NeedDelta;
use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}
fn default_one() -> f32 {
    1.0
}
fn default_item_size() -> [f32; 2] {
    [16.0, 22.0]
}
fn default_restitution() -> f32 {
    0.3
}
fn default_friction() -> f32 {
    520.0
}
fn default_consume_duration() -> f32 {
    2.4
}
fn default_consume_animation() -> String {
    "drink".to_string()
}
fn default_waste_count() -> u32 {
    1
}

/// Documented item categories. Any other string is accepted as a custom category.
pub mod categories {
    pub const FOOD: &str = "food";
    pub const DRINK: &str = "drink";
    pub const TRASH: &str = "trash";
    pub const GAME: &str = "game";
    pub const DECOR: &str = "decor";
    pub const TOOL: &str = "tool";
    pub const SPECIAL: &str = "special";
}

/// Physical parameters of an item on the virtual desktop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemPhysicsDef {
    /// Multiplier for the world gravity.
    pub gravity_scale: f32,
    /// Bounce coefficient (`0..=1`).
    pub restitution: f32,
    /// Sliding deceleration on the floor in base pixels/s².
    pub friction: f32,
    /// Mass used for item-item collisions.
    pub mass: f32,
    /// Solid items collide with each other.
    pub solid: bool,
}

impl Default for ItemPhysicsDef {
    fn default() -> Self {
        Self {
            gravity_scale: default_one(),
            restitution: default_restitution(),
            friction: default_friction(),
            mass: default_one(),
            solid: true,
        }
    }
}

/// Defines how an item is consumed by a character.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConsumableDef {
    /// Need changes applied when consumption completes.
    #[serde(default)]
    pub effects: Vec<NeedDelta>,
    /// Duration of the consumption animation in seconds.
    #[serde(default = "default_consume_duration")]
    pub duration_secs: f32,
    /// Character animation played during consumption (must exist in the character's animations).
    #[serde(default = "default_consume_animation")]
    pub animation: String,
    /// Item created after consumption (empty bottle, can, ...). `None` = no waste.
    #[serde(default)]
    pub waste_item: Option<String>,
    /// How many waste items are created (when `waste_item` is set).
    #[serde(default = "default_waste_count")]
    pub waste_count: u32,
    /// Counts toward the "alcohol consumed" stat.
    #[serde(default)]
    pub is_alcoholic: bool,
    /// Phrase category spoken after consuming (e.g. `drink_thanks`).
    #[serde(default)]
    pub thanks_phrase: Option<String>,
    /// Sound cue name emitted on completion.
    #[serde(default)]
    pub sound: Option<String>,
}

/// Static definition of an item, stored in a character pack config.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemDef {
    /// Globally unique item definition id, e.g. `beer`, `empty_bottle_beer`.
    pub id: String,
    pub name: String,
    /// Category string; see [`categories`].
    pub category: String,
    /// Relative path of the item sprite inside the pack assets, e.g. `sprites/items/beer.png`.
    pub sprite: String,
    /// Rendered size at scale 1 in base pixels.
    #[serde(default = "default_item_size")]
    pub size: [f32; 2],
    #[serde(default)]
    pub physics: ItemPhysicsDef,
    #[serde(default)]
    pub consumable: Option<ConsumableDef>,
    /// Can be handed to a character through the "Give drink" UI.
    #[serde(default = "default_true")]
    pub giveable: bool,
    /// Can be dragged into the virtual trash bin.
    #[serde(default = "default_true")]
    pub trashable: bool,
    /// Free-form tags for pack authors / future mechanics.
    #[serde(default)]
    pub tags: Vec<String>,
}

impl ItemDef {
    pub fn is_drink(&self) -> bool {
        self.category == categories::DRINK
    }

    pub fn is_food(&self) -> bool {
        self.category == categories::FOOD
    }

    pub fn is_trash(&self) -> bool {
        self.category == categories::TRASH
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }

    /// True when the item can be handed to a character (giveable + has consumption behaviour).
    pub fn can_be_given(&self) -> bool {
        self.giveable && self.consumable.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_def_deserializes_with_defaults() {
        let json = r#"{
            "id": "beer",
            "name": "Пиво",
            "category": "drink",
            "sprite": "sprites/items/beer.png",
            "consumable": {
                "effects": [{"need": "alcohol", "amount": 20}],
                "is_alcoholic": true,
                "waste_item": "empty_bottle_beer"
            }
        }"#;
        let def: ItemDef = serde_json::from_str(json).unwrap();
        assert_eq!(def.size, [16.0, 22.0]);
        assert_eq!(def.physics.friction, 520.0);
        assert!(def.can_be_given());
        let c = def.consumable.unwrap();
        assert_eq!(c.duration_secs, 2.4);
        assert_eq!(c.waste_count, 1);
        assert_eq!(c.animation, "drink");
    }
}
