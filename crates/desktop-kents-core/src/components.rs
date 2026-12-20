//! ECS components of the Desktop Kents world (Bevy ECS).
//!
//! Components are deliberately plain data structures without behaviour. All rules live in engine
//! systems, all tuning lives in the character pack (`character.json`).

use crate::geometry::Vec2;
use crate::state::{CharacterState, SpeechTone};
pub use crate::needs::Needs;
use bevy_ecs::prelude::Component;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// Animation time of the "item swallowed by the trash bin" effect.
pub const TRASH_ANIM_SECS: f32 = 0.45;

/// Anchor position in world pixels. For characters it is the feet point (bottom-center), for
/// items the bottom-center of the sprite. `y` grows downwards.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Position(pub Vec2);

impl Position {
    #[inline]
    pub fn new(x: f32, y: f32) -> Self {
        Self(Vec2::new(x, y))
    }
    #[inline]
    pub fn x(&self) -> f32 {
        self.0.x
    }
    #[inline]
    pub fn y(&self) -> f32 {
        self.0.y
    }
}

/// Velocity in world pixels per second.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Velocity(pub Vec2);

impl Velocity {
    #[inline]
    pub fn new(x: f32, y: f32) -> Self {
        Self(Vec2::new(x, y))
    }
}

/// Facing direction. Sprites are drawn facing right and flipped horizontally for `Left`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Facing {
    #[default]
    Right,
    Left,
}

impl Facing {
    /// Horizontal sign: `+1` right, `-1` left.
    #[inline]
    pub fn dir(self) -> f32 {
        match self {
            Facing::Right => 1.0,
            Facing::Left => -1.0,
        }
    }

    #[inline]
    pub fn flip_x(self) -> bool {
        matches!(self, Facing::Left)
    }

    #[inline]
    pub fn from_dx(dx: f32) -> Option<Self> {
        if dx > 0.0 {
            Some(Facing::Right)
        } else if dx < 0.0 {
            Some(Facing::Left)
        } else {
            None
        }
    }
}

/// Identity of a spawned character. `pack_id` references a registered pack, `instance_id` is the
/// unique id of this particular character in the world (and in saves).
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct CharacterIdentity {
    pub instance_id: String,
    pub pack_id: String,
    pub name: String,
}

/// Marker component: the character still lives and simulates in the world, but is invisible on the
/// overlay and cannot be clicked until shown again ("Скрыть" / "Показать").
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CharacterHidden;

/// A visible speech bubble (transient, not persisted).
#[derive(Clone, Debug, PartialEq)]
pub struct Bubble {
    pub text: String,
    pub tone: SpeechTone,
    pub remaining: f32,
    pub total: f32,
}

impl Bubble {
    pub fn new(text: impl Into<String>, tone: SpeechTone, seconds: f32) -> Self {
        let total = seconds.max(0.5);
        Self {
            text: text.into(),
            tone,
            remaining: total,
            total,
        }
    }
}

/// What the character is currently walking for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WalkPurpose {
    /// Random stroll chosen by the behavior selector.
    #[default]
    Wander,
    /// Going to a drink item placed on the floor.
    FetchDrink,
    /// Going to the cursor to offer a break.
    BreakOffer,
    /// Approaching a window for visual Window Interaction (sit/observe/perch).
    WindowPerch,
}

/// Phase of the drinking flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingDrinkPhase {
    /// The drink item lies on the floor; the character seeks it.
    Placed,
    /// The item was picked up; the consumption animation is playing.
    Consuming,
}

/// In-progress drink: either seeking the item on the floor or consuming it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingDrink {
    pub def_id: String,
    /// Instance id of the floor item while `phase == Placed`.
    pub item_instance: String,
    pub phase: PendingDrinkPhase,
    /// Last known position of the item (for resuming / diagnostics).
    pub target_pos: Vec2,
    pub duration: f32,
    pub remaining: f32,
}

/// Metadata of an active break offer (the countdown is the `Interacting` state timer).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BreakOffer {
    /// Label of the timer that triggered the offer, `None` for auto offers.
    pub timer_label: Option<String>,
}

/// A finished timer waiting for a character to become available to offer a break.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingTimerOffer {
    pub remaining: f32,
    pub label: Option<String>,
}

/// Per-character brain: FSM state, timers, cooldowns, intents and queues.
///
/// Everything except the transient speech bubble fields is serialisable, so a save snapshot can
/// embed the whole brain.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharacterBrain {
    pub state: CharacterState,
    pub state_time: f32,
    pub state_duration: f32,
    /// Time to wait in `Idle` before choosing the next action.
    pub decision_timer: f32,
    /// Index of the behavior option that started the current state (for duration/cooldown).
    pub current_option: Option<usize>,
    /// Recently used option indices for the anti-repetition penalty.
    pub recent_options: Vec<usize>,
    /// Per-state cooldowns in seconds (keyed by state).
    pub state_cooldowns: BTreeMap<CharacterState, f32>,

    // Walking
    pub walk_target: Option<f32>,
    pub walk_purpose: WalkPurpose,
    pub walk_elapsed: f32,
    pub walk_option: Option<usize>,

    // Drinking
    pub pending_drink: Option<PendingDrink>,
    pub drink_queue: VecDeque<String>,

    // Speech
    pub phrase_cooldowns: BTreeMap<String, f32>,
    pub global_phrase_cooldown: f32,
    pub last_phrase: Option<String>,
    #[serde(skip)]
    pub bubble: Option<Bubble>,
    #[serde(skip)]
    pub bubble_queue: VecDeque<Bubble>,

    // Passive timers
    pub idle_mutter_timer: f32,
    pub prank_timer: f32,
    pub prank_lie_timer: f32,
    pub work_roll_timer: f32,
    pub since_interaction: f32,

    // Break offers
    pub break_offer_cooldown: f32,
    pub auto_break_timer: f32,
    pub pending_timer_offer: Option<PendingTimerOffer>,
    pub break_offer: Option<BreakOffer>,

    // Begging
    pub begging_episode: bool,
    /// Irritation level at the previous tick, used to detect level changes.
    pub last_irritation_level: u8,
}

impl Default for CharacterBrain {
    fn default() -> Self {
        Self {
            state: CharacterState::Idle,
            state_time: 0.0,
            state_duration: 0.0,
            decision_timer: 0.8,
            current_option: None,
            recent_options: Vec::new(),
            state_cooldowns: BTreeMap::new(),
            walk_target: None,
            walk_purpose: WalkPurpose::Wander,
            walk_elapsed: 0.0,
            walk_option: None,
            pending_drink: None,
            drink_queue: VecDeque::new(),
            phrase_cooldowns: BTreeMap::new(),
            global_phrase_cooldown: 0.0,
            last_phrase: None,
            bubble: None,
            bubble_queue: VecDeque::new(),
            idle_mutter_timer: 15.0,
            prank_timer: 3.0,
            prank_lie_timer: 0.0,
            work_roll_timer: 60.0,
            since_interaction: 0.0,
            break_offer_cooldown: 0.0,
            auto_break_timer: 600.0,
            pending_timer_offer: None,
            break_offer: None,
            begging_episode: false,
            last_irritation_level: 0,
        }
    }
}

impl CharacterBrain {
    /// True while a drink is being fetched or consumed (the brain is in an engine-managed state).
    pub fn is_drinking_busy(&self) -> bool {
        self.pending_drink.is_some()
    }

    /// Queues a speech bubble. If another bubble is already visible the new one waits in a short
    /// queue (dropping the oldest queued bubble when the queue is full).
    pub fn push_bubble(&mut self, bubble: Bubble) {
        match &self.bubble {
            Some(current) if current.remaining > 0.35 => {
                if self.bubble_queue.len() >= 6 {
                    self.bubble_queue.pop_front();
                }
                self.bubble_queue.push_back(bubble);
            }
            _ => self.bubble = Some(bubble),
        }
    }

    pub fn clear_bubbles(&mut self) {
        self.bubble = None;
        self.bubble_queue.clear();
    }
}

/// Why an item exists in the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemSource {
    /// Drink handed to a character through the "Дать напиток" UI.
    Given,
    /// Waste spawned after consuming a drink (empty bottle, ...).
    Waste,
    /// Item spawned by a prank (crumpled paper, ...).
    Prank,
    /// Item restored from a save.
    Loaded,
    /// Item spawned directly by a system / test.
    Manual,
}

impl ItemSource {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemSource::Given => "given",
            ItemSource::Waste => "waste",
            ItemSource::Prank => "prank",
            ItemSource::Loaded => "loaded",
            ItemSource::Manual => "manual",
        }
    }
}

/// Lifecycle of a floor item. Items being trashed are already removed from the simulation
/// (no pickup, no collisions, not saved) and are only waiting for the shrink/fade animation.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemLifecycle {
    Normal,
    BeingTrashed { elapsed: f32 },
}

/// A concrete item instance lying on / dragged over the virtual desktop.
#[derive(Component, Clone, Debug)]
pub struct Item {
    pub instance_id: String,
    pub def_id: String,
    /// Character instance id this item was handed to (if any).
    pub given_for: Option<String>,
    pub lifecycle: ItemLifecycle,
    pub dragged: bool,
    pub on_ground: bool,
    pub age: f32,
    /// Cursor offset from the item anchor while dragging (cursor position minus anchor).
    pub drag_offset: Vec2,
    pub source: ItemSource,
}

impl Item {
    pub fn is_trashed(&self) -> bool {
        matches!(self.lifecycle, ItemLifecycle::BeingTrashed { .. })
    }

    /// Items in `Normal` state participate in physics, pickup and hit-testing.
    pub fn is_active(&self) -> bool {
        matches!(self.lifecycle, ItemLifecycle::Normal)
    }
}

/// Visual style of a virtual (fake) desktop shortcut created by the `fake_icons` prank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FakeIconStyle {
    Folder,
    TextFile,
    Trash,
    App,
}

impl FakeIconStyle {
    /// Chooses a style from the fake label so the set looks varied but deterministic.
    pub fn from_label(label: &str) -> Self {
        let lower = label.to_lowercase();
        if lower.contains("корзин") {
            FakeIconStyle::Trash
        } else if lower.contains(".txt") || lower.contains("отчёт") || lower.contains("отчет") {
            FakeIconStyle::TextFile
        } else if lower.contains("документ") || lower.contains("папк") || lower.contains("секрет")
        {
            FakeIconStyle::Folder
        } else {
            FakeIconStyle::App
        }
    }

    /// Atlas sprite key of the icon picture.
    pub fn sprite_key(self) -> &'static str {
        match self {
            FakeIconStyle::Folder => "ui:fake_folder",
            FakeIconStyle::TextFile => "ui:fake_txt",
            FakeIconStyle::Trash => "ui:fake_trash",
            FakeIconStyle::App => "ui:fake_app",
        }
    }
}

/// Temporary virtual shortcut drawn only by the overlay renderer. It never touches the real
/// desktop: no files, no icons, no registry entries.
#[derive(Component, Clone, Debug)]
pub struct FakeIcon {
    pub label: String,
    pub style: FakeIconStyle,
    pub ttl: f32,
    pub total_ttl: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brain_roundtrip_skips_transient_bubbles() {
        let mut brain = CharacterBrain::default();
        brain.state = CharacterState::Walking;
        brain.state_duration = 3.5;
        brain.drink_queue.push_back("vodka".into());
        brain.push_bubble(Bubble::new("Привет", SpeechTone::Happy, 2.0));
        let json = serde_json::to_string(&brain).unwrap();
        let back: CharacterBrain = serde_json::from_str(&json).unwrap();
        assert_eq!(back.state, CharacterState::Walking);
        assert_eq!(back.state_duration, 3.5);
        assert_eq!(back.drink_queue.len(), 1);
        assert!(back.bubble.is_none());
    }

    #[test]
    fn bubble_queue_keeps_active_bubble() {
        let mut brain = CharacterBrain::default();
        brain.push_bubble(Bubble::new("первое", SpeechTone::Normal, 3.0));
        brain.push_bubble(Bubble::new("второе", SpeechTone::Normal, 3.0));
        assert_eq!(brain.bubble.as_ref().unwrap().text, "первое");
        assert_eq!(brain.bubble_queue.len(), 1);
    }

    #[test]
    fn fake_icon_style_by_label() {
        assert_eq!(FakeIconStyle::from_label("Корзина"), FakeIconStyle::Trash);
        assert_eq!(FakeIconStyle::from_label("Отчёт.txt"), FakeIconStyle::TextFile);
        assert_eq!(FakeIconStyle::from_label("Мои документы"), FakeIconStyle::Folder);
        assert_eq!(FakeIconStyle::from_label("Не трогать!"), FakeIconStyle::App);
    }
}
