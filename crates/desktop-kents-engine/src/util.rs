//! Shared helpers for the engine systems: entity lookup, speech bubbles, item spawning and
//! message emission.

use crate::resources::{Definitions, RngRes};
use bevy_ecs::component::Component;
use bevy_ecs::entity::Entity;
use bevy_ecs::world::World;
use desktop_kents_core::components::{
    Bubble, CharacterBrain, CharacterIdentity, Facing, Item, ItemLifecycle, ItemSource, Position,
    Velocity,
};
use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::items::ItemDef;
use desktop_kents_core::personality::{
    DialogueRule, Habits, MemoryBank, MemoryType, MoodState, Relationship, SocialState,
};
use desktop_kents_core::state::{CharacterState, SpeechTone};
use desktop_kents_core::{world::WorldGeometry, GameEvent, Needs};
use std::sync::Arc;

/// All entity ids that own a component of type `T`, sorted for deterministic simulation.
pub fn entities_with<T: Component>(world: &World) -> Vec<Entity> {
    let mut out: Vec<Entity> = world
        .iter_entities()
        .map(|e| e.id())
        .filter(|e| world.get::<T>(*e).is_some())
        .collect();
    // Bevy's `Entity: Ord` compares opaque bit patterns whose index encoding is reversed, so sort
    // by the explicit numeric index to get true spawn order (oldest first).
    out.sort_by_key(|e| e.index_u32());
    out
}

/// All character entities sorted by entity id (spawn order).
pub fn character_entities(world: &World) -> Vec<Entity> {
    entities_with::<CharacterBrain>(world)
}

/// All item entities sorted by entity id (spawn order).
pub fn item_entities(world: &World) -> Vec<Entity> {
    entities_with::<Item>(world)
}

pub fn definitions(world: &World) -> Arc<desktop_kents_core::CharacterRegistry> {
    world.resource::<Definitions>().0.clone()
}

pub fn geometry(world: &World) -> WorldGeometry {
    world.resource::<WorldGeometry>().clone()
}

/// Sends a game event on the event bus (logged into `EventLog` at the end of the step).
pub fn emit(world: &mut World, event: GameEvent) {
    let _ = world.write_message(event);
}

/// Finds a character entity by its persistent instance id.
pub fn character_by_instance(world: &World, instance_id: &str) -> Option<Entity> {
    character_entities(world)
        .into_iter()
        .find(|e| world.get::<CharacterIdentity>(*e).map(|i| i.instance_id.as_str()) == Some(instance_id))
}

/// Finds an item entity by its persistent instance id.
pub fn item_by_instance(world: &World, instance_id: &str) -> Option<Entity> {
    item_entities(world)
        .into_iter()
        .find(|e| world.get::<Item>(*e).map(|i| i.instance_id.as_str()) == Some(instance_id))
}

/// Instance id of a character entity.
pub fn instance_id_of(world: &World, entity: Entity) -> Option<String> {
    world.get::<CharacterIdentity>(entity).map(|i| i.instance_id.clone())
}

/// Pack id of a character entity.
pub fn pack_id_of(world: &World, entity: Entity) -> Option<String> {
    world.get::<CharacterIdentity>(entity).map(|i| i.pack_id.clone())
}

/// Tone heuristic for a phrase category when no explicit tone is supplied.
pub fn tone_for_category(category: &str) -> SpeechTone {
    match category {
        "angry" | "refuse_work" | "very_irritated" | "irritated" | "displeased" | "beg_ignored" => {
            SpeechTone::Angry
        }
        "begging" | "begging_hungry" | "hungry" | "very_hungry" | "thirsty" | "very_thirsty"
        | "tired" | "exhausted" => SpeechTone::Begging,
        "calm" | "tipsy" | "drunk" | "wants_work" | "work" | "greeting" | "break_accepted"
        | "play" | "thanks_drink" | "thanks_vodka" | "thanks_soda" | "thanks_water" => {
            SpeechTone::Happy
        }
        _ => SpeechTone::Normal,
    }
}

/// Bubble display duration for a line of text.
pub fn bubble_duration(text: &str) -> f32 {
    (2.4 + text.chars().count() as f32 * 0.045).clamp(2.4, 6.0)
}

/// Pushes a bubble on a character bypassing cooldown checks.
pub fn show_bubble(world: &mut World, entity: Entity, text: impl Into<String>, tone: SpeechTone) {
    let text = text.into();
    let secs = bubble_duration(&text);
    if let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) {
        brain.push_bubble(Bubble::new(text, tone, secs));
    }
}

/// Result of the internal speech routine: `Some(phrase)` when something was said.
///
/// * `force = true` bypasses the global and per-category cooldowns (reactions to direct user
///   actions must always be visible) but still refreshes them.
/// * `cooldown_override` replaces the per-category cooldown duration (threshold phrases use
///   `behavior.threshold_speech_cooldown`).
pub fn say(
    world: &mut World,
    entity: Entity,
    category: &str,
    tone: SpeechTone,
    force: bool,
    cooldown_override: Option<f32>,
) -> Option<String> {
    let pack_id = world.get::<CharacterIdentity>(entity)?.pack_id.clone();
    let character_name = world
        .get::<CharacterIdentity>(entity)
        .map(|i| i.name.clone())
        .unwrap_or_default();
    let defs = definitions(world);
    let pack = defs.pack(&pack_id)?;
    let def = &pack.definition;
    let profile_phrase_cd = def.behavior.phrase_cooldown.max(0.0);

    // Cooldown checks (category/global). Rules additionally have their own cooldowns below.
    {
        let brain = world.get::<CharacterBrain>(entity)?;
        if !force {
            if brain.global_phrase_cooldown > 0.0 {
                return None;
            }
            if brain
                .phrase_cooldowns
                .get(category)
                .copied()
                .unwrap_or(0.0)
                > 0.0
            {
                return None;
            }
        }
    }

    // Context for dialogue rules and placeholders.
    let hour = crate::personality::local_hour(world);
    let brain_state = world
        .get::<CharacterBrain>(entity)
        .map(|b| b.state)
        .unwrap_or(CharacterState::Idle);
    let mood = world
        .get::<MoodState>(entity)
        .cloned()
        .unwrap_or_else(|| MoodState::from_config(&def.mood));
    let relationship = world
        .get::<Relationship>(entity)
        .cloned()
        .unwrap_or_else(|| def.social.relationship.initial.clamped());
    let rel_level = relationship.level(def.social.relationship.levels);
    let memories = world.get::<MemoryBank>(entity).cloned().unwrap_or_default();
    let habits = world.get::<Habits>(entity).cloned().unwrap_or_default();
    let needs = world.get::<Needs>(entity).cloned().unwrap_or_default();
    let social = world
        .get::<SocialState>(entity)
        .cloned()
        .unwrap_or_else(|| SocialState::from_config(&def.social));
    let last_phrase = world
        .get::<CharacterBrain>(entity)
        .and_then(|b| b.last_phrase.clone());

    // Choose the highest-priority eligible dialogue rule for this category.
    let mut chosen_rule: Option<&DialogueRule> = None;
    for rule in &def.dialogue.rules {
        if rule.category != "*" && rule.category != category {
            continue;
        }
        if let Some(required) = rule.mood {
            if mood.emotion != required {
                continue;
            }
        }
        if let Some(min) = rule.relationship_min {
            if relationship.friendship < min {
                continue;
            }
        }
        if let Some(max) = rule.relationship_max {
            if relationship.friendship > max {
                continue;
            }
        }
        if let Some(tag) = &rule.required_memory {
            if !memories.has_tag(tag) {
                continue;
            }
        }
        if let Some(tag) = &rule.required_habit {
            if !habits.has_formed_tag(tag) {
                continue;
            }
        }
        if !rule.hour_matches(hour) {
            continue;
        }
        if !rule.id.trim().is_empty() {
            let cd_key = format!("rule:{}", rule.id);
            if social.rule_cooldowns.get(&cd_key).copied().unwrap_or(0.0) > 0.0 {
                continue;
            }
        }
        match chosen_rule {
            Some(current) if rule.priority <= current.priority => {}
            _ => chosen_rule = Some(rule),
        }
    }

    let (raw_candidates, effective_tone, rule_id): (Vec<String>, SpeechTone, Option<String>) =
        if let Some(rule) = chosen_rule {
            let lines = if !rule.lines.is_empty() {
                rule.lines.clone()
            } else if let Some(list) = def
                .phrases
                .get(&rule.category)
                .or_else(|| def.phrases.get(category))
            {
                list.to_vec()
            } else {
                Vec::new()
            };
            (lines, rule.tone.unwrap_or(tone), Some(rule.id.clone()))
        } else {
            let list = def.phrases.get(category)?.to_vec();
            (list, tone, None)
        };
    if raw_candidates.is_empty() {
        return None;
    }

    // Context values for dynamic placeholders.
    let favorite_drink_key = habits.favorite_drink_key().map(str::to_owned);
    let favorite_drink_name = favorite_drink_key
        .as_deref()
        .and_then(|id| defs.item(id))
        .map(|r| r.def.name.clone());
    let latest_drink_name = memories
        .iter_all()
        .filter(|m| matches!(m.kind, MemoryType::Drink | MemoryType::Gift))
        .max_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.id.cmp(&b.id))
        })
        .and_then(|m| defs.item(&m.object))
        .map(|r| r.def.name.clone());
    let drink_name = favorite_drink_name
        .clone()
        .or(latest_drink_name)
        .unwrap_or_else(|| "напиток".to_string());
    let favorite_label = favorite_drink_name.unwrap_or_else(|| "пока нет".to_string());
    let memory_summary = memories
        .latest()
        .map(|m| m.summary())
        .unwrap_or_else(|| "пока ничего".to_string());
    let habit_label = habits
        .formed_habits()
        .first()
        .map(|h| h.label.clone())
        .unwrap_or_else(|| "пока никаких".to_string());
    let time_of_day = def
        .social
        .routine
        .iter()
        .find(|s| s.contains_hour(hour))
        .map(|s| s.label.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "день".to_string());
    let resolve = |key: &str| -> Option<String> {
        let key = key.trim();
        Some(match key {
            "name" | "character" => character_name.clone(),
            "user" => "братишка".to_string(),
            "drink" | "drink_name" => drink_name.clone(),
            "favorite_drink" => favorite_label.clone(),
            "state" => brain_state.label_ru().to_string(),
            "mood" | "emotion" => mood.emotion.label_ru().to_string(),
            "relationship_level" => rel_level.label_ru().to_string(),
            "friendship" => format!("{:.0}", relationship.friendship),
            "trust" => format!("{:.0}", relationship.trust),
            "habit" | "favorite_habit" => habit_label.clone(),
            "memory" | "last_memory" => memory_summary.clone(),
            "time_of_day" => time_of_day.clone(),
            "hour" => format!("{:.0}", hour.floor() as i32),
            other => {
                if let Some(need) = other.strip_prefix("need:") {
                    format!("{:.0}", needs.get(need.trim()))
                } else if let Some(param) = other.strip_prefix("mood.") {
                    mood.values
                        .get(param.trim())
                        .map(|v| format!("{v:.0}"))
                        .unwrap_or_default()
                } else if let Some(stat) = other.strip_prefix("relationship.") {
                    relationship
                        .get(stat.trim())
                        .map(|v| format!("{v:.0}"))
                        .unwrap_or_default()
                } else {
                    return None;
                }
            }
        })
    };
    let expand = |template: &str| -> String {
        let mut out = String::new();
        let mut rest = template;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            if let Some(close) = after.find('}') {
                let key = &after[..close];
                if let Some(value) = resolve(key) {
                    out.push_str(&value);
                } else {
                    out.push('{');
                    out.push_str(key);
                    out.push('}');
                }
                rest = &after[close + 1..];
            } else {
                out.push_str(&rest[open..]);
                rest = "";
                break;
            }
        }
        out.push_str(rest);
        out
    };
    let rendered: Vec<String> = raw_candidates.iter().map(|c| expand(c)).collect();

    // Anti-repeat: avoid recent phrases (and the immediately previous phrase) when possible.
    let window = def.dialogue.anti_repeat_window;
    let recent: Vec<&str> = social
        .recent_phrases
        .iter()
        .rev()
        .take(window.max(1))
        .map(String::as_str)
        .collect();
    let mut pool: Vec<&String> = rendered
        .iter()
        .filter(|c| {
            Some(c.as_str()) != last_phrase.as_deref() && !recent.contains(&c.as_str())
        })
        .collect();
    if pool.is_empty() {
        pool = rendered
            .iter()
            .filter(|c| Some(c.as_str()) != last_phrase.as_deref())
            .collect();
    }
    if pool.is_empty() {
        pool = rendered.iter().collect();
    }
    let idx = {
        let mut rng = world.resource_mut::<RngRes>();
        rng.index(pool.len())
    };
    let phrase = pool[idx].clone();

    let secs = bubble_duration(&phrase);
    if let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) {
        brain.push_bubble(Bubble::new(phrase.clone(), effective_tone, secs));
        brain.last_phrase = Some(phrase.clone());
        brain.global_phrase_cooldown = profile_phrase_cd.max(1.0);
        let cd = cooldown_override.unwrap_or(profile_phrase_cd).max(0.0);
        // Drop stale cooldown entries, then set this category's cooldown.
        brain.phrase_cooldowns.retain(|_, v| *v > 0.0);
        brain.phrase_cooldowns.insert(category.to_string(), cd);
    }
    // Record rule cooldown and anti-repeat history.
    if let Some(mut social_state) = world.get_mut::<SocialState>(entity) {
        if let Some(rid) = rule_id {
            let rule_def = def.dialogue.rules.iter().find(|r| r.id == rid);
            let cd = rule_def
                .and_then(|r| r.cooldown_secs)
                .unwrap_or(def.dialogue.default_rule_cooldown_secs)
                .max(0.0);
            social_state.rule_cooldowns.retain(|_, v| *v > 0.0);
            social_state.rule_cooldowns.insert(format!("rule:{rid}"), cd);
        }
        social_state.recent_phrases.push(phrase.clone());
        let window = window.max(1);
        if social_state.recent_phrases.len() > window {
            let overflow = social_state.recent_phrases.len() - window;
            social_state.recent_phrases.drain(..overflow);
        }
    }
    Some(phrase)
}

/// Changes the FSM state of a character, emits `CharacterStateChanged` when the state differs and
/// resets `state_time`.
pub fn set_state(world: &mut World, entity: Entity, new_state: CharacterState) {
    let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
        return;
    };
    let old = {
        let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) else {
            return;
        };
        let old = brain.state;
        brain.state = new_state;
        brain.state_time = 0.0;
        old
    };
    if old != new_state {
        emit(
            world,
            GameEvent::CharacterStateChanged {
                instance_id: identity.instance_id,
                from: old,
                to: new_state,
            },
        );
    }
}

/// Applies an irritation delta (clamped to the need definition) to a character.
pub fn add_irritation(world: &mut World, entity: Entity, delta: f32) {
    if !delta.is_finite() {
        return;
    }
    let defs = definitions(world);
    let Some(pack_id) = pack_id_of(world, entity) else {
        return;
    };
    let Some(pack) = defs.pack(&pack_id) else {
        return;
    };
    if let Some(mut needs) = world.get_mut::<Needs>(entity) {
        needs.add_clamped(&pack.definition.needs, "irritation", delta);
    }
}

/// Sets the absolute value of a need (clamped to its definition).
pub fn set_need(world: &mut World, entity: Entity, need: &str, value: f32) {
    if !value.is_finite() {
        return;
    }
    let defs = definitions(world);
    let Some(pack_id) = pack_id_of(world, entity) else {
        return;
    };
    let Some(pack) = defs.pack(&pack_id) else {
        return;
    };
    let def = pack.definition.needs.iter().find(|n| n.id == need);
    let (min, max) = def.map(|d| (d.min, d.max)).unwrap_or((0.0, 100.0));
    if let Some(mut needs) = world.get_mut::<Needs>(entity) {
        needs.set(need, value.clamp(min, max));
    }
}

/// Parameters for spawning a floor item.
pub struct SpawnItem {
    pub def_id: String,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub on_ground: bool,
    pub given_for: Option<String>,
    pub source: ItemSource,
}

/// Spawns an item entity. Returns `(entity, instance_id)` or `None` when the definition is
/// unknown. Does not emit `ItemCreated` (callers decide).
pub fn spawn_item(world: &mut World, params: SpawnItem) -> Option<(Entity, String)> {
    let defs = definitions(world);
    defs.item(&params.def_id)?;
    let instance_id = desktop_kents_core::new_instance_id("item");
    let item = Item {
        instance_id: instance_id.clone(),
        def_id: params.def_id,
        given_for: params.given_for,
        lifecycle: ItemLifecycle::Normal,
        dragged: false,
        on_ground: params.on_ground,
        age: 0.0,
        drag_offset: Vec2::ZERO,
        source: params.source,
    };
    let entity = world
        .spawn((
            item,
            Position::new(params.x, params.y),
            Velocity::new(params.vx, params.vy),
        ))
        .id();
    Some((entity, instance_id))
}

/// Looks up an item definition together with its owning pack id.
pub fn item_def(world: &World, def_id: &str) -> Option<(String, ItemDef)> {
    let defs = definitions(world);
    let reg = defs.item(def_id)?;
    Some((reg.pack_id.clone(), reg.def.clone()))
}

/// Snaps a character to the floor of the monitor under its current x.
pub fn ground_character(world: &mut World, entity: Entity) {
    let Some(pos) = world.get::<Position>(entity).copied() else {
        return;
    };
    let geo = geometry(world);
    let y = geo.floor_y_at(pos.x());
    if let Some(mut p) = world.get_mut::<Position>(entity) {
        p.0.y = y;
    }
}

/// Horizontal velocity/position helper: clamps x inside the world bounds for a half width.
pub fn clamp_x(world: &World, x: f32, half_width: f32) -> f32 {
    world.resource::<WorldGeometry>().clamp_x(x, half_width)
}

/// Facing helper for a horizontal delta.
pub fn facing_from_dx(dx: f32, fallback: Facing) -> Facing {
    Facing::from_dx(dx).unwrap_or(fallback)
}
