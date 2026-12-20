//! Immutable per-frame snapshot of everything the overlay UI displays.
//!
//! The UI crate never touches the ECS world directly while drawing: the host calls
//! [`UiData::collect`] (usually once per frame / per input event), then all widgets render from
//! this plain data. This keeps the UI deterministic and unit-testable without a window.

use bevy_ecs::world::World;
use desktop_kents_core::components::{CharacterBrain, CharacterHidden, CharacterIdentity, Position};
use desktop_kents_core::environment::EnvironmentContext;
use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::needs::Needs;
use desktop_kents_core::personality::{
    Emotion, Habits, MemoryBank, MoodState, MoodValues, Personality, PersonalityTraits,
    Relationship, RelationshipLevel,
};
use desktop_kents_core::state::{CharacterState, IrritationLevel};
use desktop_kents_core::{EventLogEntry, GameSettings, WorldGeometry};
use desktop_kents_engine::resources::{HitTarget, PointerState};
use desktop_kents_engine::util;
use desktop_kents_engine::{GameWorld, Timers};

/// Default number of most recent history entries copied into [`UiData::history`].
pub const DEFAULT_HISTORY_WINDOW: usize = 200;

/// UI density multiplier per integer DPI level (1..=3). Body text is 10 base units, so it renders
/// at 15 px (100 %), 25 px (150 %) and 35 px (200 %+); titles (16 base units) at 24/40/56 px.
pub const UI_DENSITY_BY_DPI: [f32; 3] = [1.5, 2.5, 3.5];

/// One need row of the character panel.
#[derive(Clone, Debug, PartialEq)]
pub struct NeedBarInfo {
    pub id: String,
    pub name: String,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    /// Value normalised to `0..=1` for the bar fill.
    pub fraction: f32,
}

/// One formed habit shown on the "Характер" tab.
#[derive(Clone, Debug, PartialEq)]
pub struct HabitInfo {
    pub key: String,
    pub label: String,
    pub strength: f32,
}

/// Everything the UI shows about one character.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterInfo {
    pub instance_id: String,
    pub pack_id: String,
    pub name: String,
    pub state: CharacterState,
    pub state_label: String,
    pub needs: Vec<NeedBarInfo>,
    pub total_drinks: u32,
    pub drinks_label: String,
    pub show_total_drinks: bool,
    pub hidden: bool,
    pub x: f32,
    pub y: f32,
    pub sprite_w: f32,
    pub sprite_h: f32,
    pub irritation_level: IrritationLevel,
    pub drink_queue_len: usize,
    pub pending_drink: Option<String>,
    pub break_offer: bool,
    pub bubble: Option<String>,
    // --- Personality & Memory System (panel compact block + "Характер" tab) ------------------
    pub emotion: Emotion,
    pub emotion_label: String,
    pub mood_values: MoodValues,
    pub traits: PersonalityTraits,
    pub relationship: Relationship,
    pub relationship_level: RelationshipLevel,
    pub relationship_label: String,
    pub friendship: f32,
    pub short_description: String,
    /// Label of the formed favorite-drink habit (if any).
    pub favorite_drink: Option<String>,
    /// Formed habits sorted by strength.
    pub formed_habits: Vec<HabitInfo>,
    /// Latest memory summary (if any).
    pub latest_memory: Option<String>,
    /// Counts of memories in short-term, long-term and episodic layers.
    pub memory_counts: (usize, usize, usize),
}

/// One active timer for the "Таймеры" tab.
#[derive(Clone, Debug, PartialEq)]
pub struct TimerInfo {
    pub id: String,
    pub label: String,
    pub remaining_secs: f32,
    pub duration_secs: f32,
}

/// A registered character pack as shown in the character manager.
#[derive(Clone, Debug, PartialEq)]
pub struct PackInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    /// Shipped with the application (true) or loaded from `plugins/` (false).
    pub builtin: bool,
    /// Registered in the engine registry.
    pub loaded: bool,
    /// Disabled in `plugins.json`.
    pub disabled: bool,
}

/// A drink that can be handed to a character through the panel / "Передать предмет".
#[derive(Clone, Debug, PartialEq)]
pub struct DrinkInfo {
    pub def_id: String,
    pub name: String,
    pub pack_id: String,
    pub alcoholic: bool,
}

/// What the engine pointer is currently hovering (for tooltips and cursor hints).
#[derive(Clone, Debug, PartialEq)]
pub enum HoverInfo {
    Character { instance_id: String, name: String },
    Item { name: String, trashable: bool },
    BreakButton,
}

impl HoverInfo {
    pub fn kind(&self) -> HoverKind {
        match self {
            HoverInfo::Character { .. } => HoverKind::Character,
            HoverInfo::Item { .. } => HoverKind::Item,
            HoverInfo::BreakButton => HoverKind::BreakButton,
        }
    }
}

/// Coarse hover category (independent of ids).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverKind {
    Character,
    Item,
    BreakButton,
}

/// Extra host-provided data that does not live in the ECS world.
#[derive(Clone, Debug, Default)]
pub struct UiEnv {
    /// All known packs (built-in + external loaded + disabled).
    pub packs: Vec<PackInfo>,
    /// Pack ids disabled in `plugins.json`.
    pub disabled_packs: Vec<String>,
    /// Human-readable errors of external packs that failed to load.
    pub plugin_failures: Vec<String>,
    /// How many recent event-log entries to copy into [`UiData::history`]
    /// (`0` = [`DEFAULT_HISTORY_WINDOW`]).
    pub history_limit: usize,
}

/// Complete UI data for one build.
#[derive(Clone, Debug)]
pub struct UiData {
    pub geometry: WorldGeometry,
    pub settings: GameSettings,
    pub paused: bool,
    pub world_time: f64,
    pub characters: Vec<CharacterInfo>,
    pub timers: Vec<TimerInfo>,
    /// Event history in chronological order (oldest first), limited to the newest entries.
    pub history: Vec<EventLogEntry>,
    /// Total number of entries in the engine's event log.
    pub history_total: usize,
    pub packs: Vec<PackInfo>,
    pub disabled_packs: Vec<String>,
    pub plugin_failures: Vec<String>,
    pub drinks: Vec<DrinkInfo>,
    pub hover: Option<HoverInfo>,
    pub cursor: Vec2,
    /// Unified Environment Awareness context (for the "Окружение" settings tab).
    pub environment: EnvironmentContext,
}

impl UiData {
    /// Collects a fresh snapshot from the engine world and host environment.
    pub fn collect(engine: &GameWorld, env: &UiEnv) -> Self {
        let world = &engine.world;
        let geometry = engine.geometry();
        let settings = engine.settings();
        let defs = util::definitions(world);

        let mut characters = Vec::new();
        for entity in util::character_entities(world) {
            if let Some(info) = character_info(world, entity) {
                characters.push(info);
            }
        }

        let timers = engine
            .timers()
            .into_iter()
            .map(|t| TimerInfo {
                id: t.id,
                label: t.label,
                remaining_secs: t.remaining_secs,
                duration_secs: t.duration_secs,
            })
            .collect();

        let log = engine.log();
        let history_total = log.entries.len();
        let limit = if env.history_limit == 0 {
            DEFAULT_HISTORY_WINDOW
        } else {
            env.history_limit
        };
        let history: Vec<EventLogEntry> = log
            .entries
            .iter()
            .rev()
            .take(limit)
            .rev()
            .cloned()
            .collect();

        let drinks = defs
            .drink_items()
            .into_iter()
            .map(|r| DrinkInfo {
                def_id: r.def.id.clone(),
                name: r.def.name.clone(),
                pack_id: r.pack_id.clone(),
                alcoholic: r
                    .def
                    .consumable
                    .as_ref()
                    .map(|c| c.is_alcoholic)
                    .unwrap_or(false),
            })
            .collect();

        let hover = world
            .get_resource::<PointerState>()
            .and_then(|ps| ps.hover.clone())
            .and_then(|hit| hover_info(world, &hit));
        let environment = world
            .get_resource::<EnvironmentContext>()
            .cloned()
            .unwrap_or_default();

        Self {
            geometry,
            settings,
            paused: engine.is_paused(),
            world_time: engine.world_time(),
            characters,
            timers,
            history,
            history_total,
            packs: env.packs.clone(),
            disabled_packs: env.disabled_packs.clone(),
            plugin_failures: env.plugin_failures.clone(),
            drinks,
            hover,
            cursor: engine.cursor(),
            environment,
        }
    }

    pub fn character(&self, instance_id: &str) -> Option<&CharacterInfo> {
        self.characters
            .iter()
            .find(|c| c.instance_id == instance_id)
    }

    /// UI scale factor: UI base units × this factor = world pixels.
    ///
    /// Derived from the integer DPI level (`world_scale / character_scale`, rounded to 1..=3), a
    /// per-level density multiplier so that body text (10 base units) renders at 15 / 25 / 35 px
    /// and panel controls stay comfortable to read and click, and the user's interface-scale
    /// multiplier (`GameSettings::ui_scale`: 1x / 1.5x / 2x).
    pub fn ui_scale(&self) -> f32 {
        let raw = self.geometry.world_scale / self.settings.character_scale.max(0.01);
        let dpi = if raw.is_finite() {
            raw.round().clamp(1.0, 3.0) as usize
        } else {
            1
        };
        let ui = if self.settings.ui_scale.is_finite() {
            self.settings.ui_scale.clamp(1.0, 2.0)
        } else {
            1.0
        };
        UI_DENSITY_BY_DPI[dpi - 1] * ui
    }
}

/// Builds [`CharacterInfo`] from the ECS components of one character entity.
pub fn character_info(world: &World, entity: bevy_ecs::entity::Entity) -> Option<CharacterInfo> {
    let identity = world.get::<CharacterIdentity>(entity)?;
    let brain = world.get::<CharacterBrain>(entity)?;
    let needs = world.get::<Needs>(entity)?;
    let pos = world.get::<Position>(entity).copied().unwrap_or_default();
    let defs = util::definitions(world);
    let pack = defs.pack(&identity.pack_id)?;
    let def = &pack.definition;

    let mut bars = Vec::new();
    for (need_id, need_name) in def.panel_needs() {
        if let Some(need_def) = def.needs.iter().find(|n| n.id == need_id) {
            let value = needs.get(need_id);
            let span = (need_def.max - need_def.min).max(f32::EPSILON);
            bars.push(NeedBarInfo {
                id: need_id.to_string(),
                name: need_name.to_string(),
                value,
                min: need_def.min,
                max: need_def.max,
                fraction: ((value - need_def.min) / span).clamp(0.0, 1.0),
            });
        }
    }
    let irritation = needs.get("irritation");
    let level = IrritationLevel::from_value(irritation, def.behavior.irritation_thresholds);
    let bubble = brain
        .bubble
        .as_ref()
        .filter(|b| b.remaining > 0.0 && !b.text.trim().is_empty())
        .map(|b| b.text.clone());

    let personality = world
        .get::<Personality>(entity)
        .cloned()
        .unwrap_or_else(|| Personality::from_traits(def.personality.traits));
    let mood = world
        .get::<MoodState>(entity)
        .cloned()
        .unwrap_or_else(|| MoodState::from_config(&def.mood));
    let relationship = world
        .get::<Relationship>(entity)
        .cloned()
        .unwrap_or_else(|| def.social.relationship.initial.clamped());
    let habits = world.get::<Habits>(entity).cloned().unwrap_or_default();
    let bank = world.get::<MemoryBank>(entity).cloned().unwrap_or_default();
    let relationship_level = relationship.level(def.social.relationship.levels);
    let formed_habits: Vec<HabitInfo> = habits
        .formed_habits()
        .into_iter()
        .map(|h| HabitInfo {
            key: h.key.clone(),
            label: h.label.clone(),
            strength: h.strength,
        })
        .collect();
    let favorite_drink = habits.favorite_drink().map(|h| h.label.clone());
    let latest_memory = bank.latest().map(|m| m.summary());
    let memory_counts = (
        bank.short_term.len(),
        bank.long_term.len(),
        bank.episodic.len(),
    );

    Some(CharacterInfo {
        instance_id: identity.instance_id.clone(),
        pack_id: identity.pack_id.clone(),
        name: identity.name.clone(),
        state: brain.state,
        state_label: brain.state.label_ru().to_string(),
        needs: bars,
        total_drinks: needs.total_drinks,
        drinks_label: def.panel.drinks_label.clone(),
        show_total_drinks: def.panel.show_total_drinks,
        hidden: world.get::<CharacterHidden>(entity).is_some(),
        x: pos.x(),
        y: pos.y(),
        sprite_w: def.sprite.width,
        sprite_h: def.sprite.height,
        irritation_level: level,
        drink_queue_len: brain.drink_queue.len(),
        pending_drink: brain.pending_drink.as_ref().map(|p| p.def_id.clone()),
        break_offer: brain.break_offer.is_some() && brain.state == CharacterState::Interacting,
        bubble,
        emotion: mood.emotion,
        emotion_label: mood.emotion.label_ru().to_string(),
        mood_values: mood.values,
        traits: personality.traits,
        relationship,
        relationship_level,
        relationship_label: relationship_level.label_ru().to_string(),
        friendship: relationship.friendship,
        short_description: short_description(&def.description),
        favorite_drink,
        formed_habits,
        latest_memory,
        memory_counts,
    })
}

/// Short character description for the panel: the first sentence (up to ~90 characters).
fn short_description(full: &str) -> String {
    let trimmed = full.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let first_sentence = trimmed
        .split_once(". ")
        .map(|(head, _)| head)
        .unwrap_or(trimmed);
    let mut out: String = first_sentence.chars().take(88).collect();
    if first_sentence.chars().count() > 88 {
        out.push('…');
    } else if !out.ends_with('.') && first_sentence.len() < trimmed.len() {
        out.push('.');
    }
    out
}

fn hover_info(world: &World, hit: &HitTarget) -> Option<HoverInfo> {
    let defs = util::definitions(world);
    match hit {
        HitTarget::Character(entity) => world.get::<CharacterIdentity>(*entity).map(|identity| {
            HoverInfo::Character {
                instance_id: identity.instance_id.clone(),
                name: identity.name.clone(),
            }
        }),
        HitTarget::Item(entity) => {
            let item = world.get::<desktop_kents_core::components::Item>(*entity)?;
            let reg = defs.item(&item.def_id)?;
            Some(HoverInfo::Item {
                name: reg.def.name.clone(),
                trashable: reg.def.trashable,
            })
        }
        HitTarget::BreakButton(_) => Some(HoverInfo::BreakButton),
    }
}

/// Current active timers as plain data (used by hosts and tests).
pub fn timer_infos(engine: &GameWorld) -> Vec<TimerInfo> {
    let world = &engine.world;
    world
        .get_resource::<Timers>()
        .map(|t| {
            t.active
                .iter()
                .map(|a| TimerInfo {
                    id: a.id.clone(),
                    label: a.label.clone(),
                    remaining_secs: a.remaining_secs,
                    duration_secs: a.duration_secs,
                })
                .collect()
        })
        .unwrap_or_default()
}
