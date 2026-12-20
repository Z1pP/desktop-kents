//! Personality & Memory System engine: observations, mood, memory, habits, autonomous social
//! initiatives and the selection weight factors. Everything runs inside the single fixed-step
//! simulation loop (`step_world`).

use crate::resources::{RngRes, WorldClock};
use crate::util::{character_by_instance, character_entities, definitions, emit, pack_id_of, say};
use bevy_ecs::prelude::Resource;
use bevy_ecs::world::World;
use desktop_kents_core::characters::{CharacterDefinition, CharacterPack};
use desktop_kents_core::components::{CharacterBrain, CharacterHidden, CharacterIdentity};
use desktop_kents_core::environment::{ApplicationCategory, EnvironmentContextKind};
use desktop_kents_core::needs::Needs;
use desktop_kents_core::personality::{
    clamp_factor, habit_factor, memory_factor, mood_factor, personality_factor,
    relationship_factor, routine_factor, trait_bias, Emotion, EmotionEffect, Habit, Habits,
    HabitsConfig, MemoryBank, MemoryEntry, MemoryType, MoodDelta, MoodState, Personality,
    Relationship, RelationshipDelta, RelationshipLevel, SocialConfig, SocialState,
};
use desktop_kents_core::state::{CharacterState, InteractionKind};
use desktop_kents_core::GameEvent;
use std::collections::{BTreeMap, VecDeque};

// ---------------------------------------------------------------------------------------------
// Resources
// ---------------------------------------------------------------------------------------------

/// Pending observations created by commands and engine hooks; drained on the next fixed step.
#[derive(Resource, Clone, Debug, Default)]
pub struct ObservationBuffer {
    pub queue: VecDeque<PendingObservation>,
}

/// One observation addressed to a character instance.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingObservation {
    pub instance_id: String,
    pub observation: Observation,
}

/// Real gameplay facts fed into personality/mood/memory/habits.
#[derive(Clone, Debug, PartialEq)]
pub enum Observation {
    Interacted { kind: InteractionKind, detail: Option<String> },
    Pet,
    Talk,
    Feed,
    GiveDrink { def_id: String, item_name: String },
    DrinkConsumed { def_id: String, item_name: String, alcoholic: bool },
    Activity(CharacterState),
    WorkCompleted,
    Prank,
    BreakAccepted,
    Rejected { request: String },
    Ignored { request: String },
    /// Significant Environment Awareness context event (no window titles / input content).
    EnvironmentContext {
        context: EnvironmentContextKind,
        category: Option<ApplicationCategory>,
        returned_from_away: bool,
        long_session: bool,
        significance: f32,
        summary: String,
        remember: bool,
    },
}

/// Local wall-clock hour (`0..24`, fractional) used only for the daily routine. Updated by the
/// host from `DesktopPlatform::local_hour`; defaults to 12:00 in headless tests.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct LocalTime {
    pub hour: f32,
}

impl Default for LocalTime {
    fn default() -> Self {
        Self { hour: 12.0 }
    }
}

/// UI/drag suppression flag for autonomous social behavior.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SocialGate {
    pub suppressed: bool,
}

/// Personality diagnostics (trace logging) — disabled by default, especially in Release.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PersonalityDiagnostics {
    pub enabled: bool,
}

/// Accumulators for periodic memory/habit housekeeping.
#[derive(Resource, Clone, Debug, Default)]
pub struct PersonalityTimers {
    pub memory: f32,
    pub habits: f32,
}

/// Interval of the memory decay/aggregation pass.
pub const MEMORY_TICK_SECS: f32 = 1.0;
/// Interval of the habit decay pass.
pub const HABIT_TICK_SECS: f32 = 5.0;

pub fn diagnostics_enabled(world: &World) -> bool {
    world
        .get_resource::<PersonalityDiagnostics>()
        .map(|d| d.enabled)
        .unwrap_or(false)
}

pub fn local_hour(world: &World) -> f32 {
    world
        .get_resource::<LocalTime>()
        .map(|t| t.hour)
        .filter(|h| h.is_finite())
        .unwrap_or(12.0)
        .rem_euclid(24.0)
}

pub fn social_suppressed(world: &World) -> bool {
    world
        .get_resource::<SocialGate>()
        .map(|g| g.suppressed)
        .unwrap_or(false)
}

/// Queues an observation for the next fixed step.
pub fn enqueue_observation(world: &mut World, instance_id: &str, observation: Observation) {
    let pending = PendingObservation {
        instance_id: instance_id.to_string(),
        observation,
    };
    if let Some(mut buf) = world.get_resource_mut::<ObservationBuffer>() {
        // Hard cap so a paused/stopped observer loop can never grow this unboundedly.
        if buf.queue.len() > 512 {
            buf.queue.pop_front();
        }
        buf.queue.push_back(pending);
    } else {
        let mut buf = ObservationBuffer::default();
        buf.queue.push_back(pending);
        world.insert_resource(buf);
    }
}

// ---------------------------------------------------------------------------------------------
// Component construction / helpers
// ---------------------------------------------------------------------------------------------

/// Fresh personal components for a newly spawned character (from pack defaults).
pub fn fresh_components(
    def: &CharacterDefinition,
) -> (Personality, MoodState, Relationship, MemoryBank, Habits, SocialState) {
    (
        Personality::from_traits(def.personality.traits),
        MoodState::from_config(&def.mood),
        def.social.relationship.initial.clamped(),
        MemoryBank::default(),
        Habits::default(),
        SocialState::from_config(&def.social),
    )
}

/// Resets the personal history of one character to the pack defaults (explicit user action).
pub fn reset_character_history(world: &mut World, entity: bevy_ecs::entity::Entity) {
    let Some(pack_id) = pack_id_of(world, entity) else {
        return;
    };
    let Some(instance_id) = world
        .get::<CharacterIdentity>(entity)
        .map(|i| i.instance_id.clone())
    else {
        return;
    };
    let defs = definitions(world);
    let Some(pack) = defs.pack(&pack_id) else {
        return;
    };
    let def = pack.definition.clone();
    drop(defs);
    let (personality, mood, relationship, memories, habits, social) = fresh_components(&def);
    if let Some(mut p) = world.get_mut::<Personality>(entity) {
        *p = personality;
    }
    if let Some(mut m) = world.get_mut::<MoodState>(entity) {
        *m = mood;
    }
    if let Some(mut r) = world.get_mut::<Relationship>(entity) {
        *r = relationship;
    }
    if let Some(mut b) = world.get_mut::<MemoryBank>(entity) {
        *b = memories;
    }
    if let Some(mut h) = world.get_mut::<Habits>(entity) {
        *h = habits;
    }
    if let Some(mut s) = world.get_mut::<SocialState>(entity) {
        *s = social;
    }
    if let Some(mut t) = world.get_mut::<desktop_kents_core::personality::DecisionTrace>(entity) {
        *t = Default::default();
    }
    if let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) {
        brain.last_phrase = None;
        brain.phrase_cooldowns.clear();
    }
    if let Some(mut rs) = world.get_mut::<desktop_kents_core::EnvironmentReactionState>(entity) {
        rs.reset();
    }
    crate::environment::release_window_pose(world, entity);
    if let Some(mut buf) = world.get_resource_mut::<ObservationBuffer>() {
        buf.queue.retain(|p| p.instance_id != instance_id);
    }
}

// ---------------------------------------------------------------------------------------------
// Save data sanitisation
// ---------------------------------------------------------------------------------------------

fn pack_configs(world: &World, entity: bevy_ecs::entity::Entity) -> Option<CharacterDefinition> {
    let pack_id = pack_id_of(world, entity)?;
    let defs = definitions(world);
    defs.pack(&pack_id).map(|p| p.definition.clone())
}

/// Parses a lenient save field; malformed/missing data falls back to the pack default.
pub fn load_personality(value: Option<&serde_json::Value>, def: &CharacterDefinition) -> Personality {
    if let Some(v) = value {
        if let Ok(p) = serde_json::from_value::<Personality>(v.clone()) {
            if p.base.is_valid() && p.traits.is_valid() {
                return p;
            }
        }
    }
    Personality::from_traits(def.personality.traits)
}

pub fn load_mood(value: Option<&serde_json::Value>, def: &CharacterDefinition) -> MoodState {
    if let Some(v) = value {
        if let Ok(mut m) = serde_json::from_value::<MoodState>(v.clone()) {
            m.values = m.values.clamped();
            let limit = def.mood.max_active_effects.max(1);
            m.effects.retain(|e| e.remaining_secs.is_finite() && e.remaining_secs > 0.0);
            for e in &mut m.effects {
                if !e.intensity.is_finite() {
                    e.intensity = 20.0;
                }
                e.intensity = e.intensity.clamp(0.0, 100.0);
            }
            if m.effects.len() > limit {
                let overflow = m.effects.len() - limit;
                m.effects.drain(..overflow);
            }
            m.recompute_emotion();
            return m;
        }
    }
    MoodState::from_config(&def.mood)
}

pub fn load_relationship(
    value: Option<&serde_json::Value>,
    def: &CharacterDefinition,
) -> Relationship {
    if let Some(v) = value {
        if let Ok(r) = serde_json::from_value::<Relationship>(v.clone()) {
            return r.clamped();
        }
    }
    def.social.relationship.initial.clamped()
}

pub fn load_memories(value: Option<&serde_json::Value>, def: &CharacterDefinition) -> MemoryBank {
    if let Some(v) = value {
        if let Ok(mut bank) = serde_json::from_value::<MemoryBank>(v.clone()) {
            bank.trim_pool_short(def.memory.short_term_limit);
            bank.trim_pool_long(def.memory.long_term_limit);
            bank.trim_pool_episodic(def.memory.episodic_limit);
            if bank.next_id == 0 {
                bank.next_id = 1;
            }
            // Guarantee unique, monotonically increasing ids after hand-edited saves.
            let mut max_seen = bank.next_id.saturating_sub(1);
            for entry in bank
                .short_term
                .iter()
                .chain(bank.long_term.iter())
                .chain(bank.episodic.iter())
            {
                max_seen = max_seen.max(entry.id);
            }
            bank.next_id = max_seen.saturating_add(1);
            return bank;
        }
    }
    MemoryBank::default()
}

pub fn load_habits(value: Option<&serde_json::Value>, def: &CharacterDefinition) -> Habits {
    if let Some(v) = value {
        if let Ok(mut h) = serde_json::from_value::<Habits>(v.clone()) {
            h.habits.retain(|habit| {
                !habit.key.trim().is_empty()
                    && habit.strength.is_finite()
                    && habit.strength > 0.0
            });
            for habit in &mut h.habits {
                habit.strength = habit.strength.clamp(0.0, def.habits.max_strength.max(1.0));
                habit.repetitions = habit.repetitions.max(1);
            }
            trim_habits(&mut h, &def.habits);
            return h;
        }
    }
    Habits::default()
}

pub fn load_social(value: Option<&serde_json::Value>, def: &CharacterDefinition) -> SocialState {
    if let Some(v) = value {
        if let Ok(mut s) = serde_json::from_value::<SocialState>(v.clone()) {
            for cd in s.initiative_cooldowns.values_mut() {
                if !cd.is_finite() || *cd < 0.0 {
                    *cd = 0.0;
                }
            }
            for cd in s.rule_cooldowns.values_mut() {
                if !cd.is_finite() || *cd < 0.0 {
                    *cd = 0.0;
                }
            }
            for v in [
                &mut s.check_timer,
                &mut s.since_last_initiative,
                &mut s.suppress_grace,
                &mut s.quiet_timer,
                &mut s.play_boost,
                &mut s.attention_boost,
            ] {
                if !v.is_finite() || *v < 0.0 {
                    *v = 0.0;
                }
            }
            s.recent_phrases.truncate(32);
            s.recent_initiative_times
                .retain(|t| t.is_finite() && *t >= 0.0);
            if s.recent_initiative_times.len() > 256 {
                let overflow = s.recent_initiative_times.len() - 256;
                s.recent_initiative_times.drain(..overflow);
            }
            return s;
        }
    }
    SocialState::from_config(&def.social)
}

// ---------------------------------------------------------------------------------------------
// Observation system
// ---------------------------------------------------------------------------------------------

/// Drains [`ObservationBuffer`] and applies relationship, mood, memory, habit and personality
/// changes, emitting the corresponding events.
pub fn observation_system(world: &mut World) {
    let pending: Vec<PendingObservation> = match world.get_resource_mut::<ObservationBuffer>() {
        Some(mut buf) => buf.queue.drain(..).collect(),
        None => Vec::new(),
    };
    if pending.is_empty() {
        return;
    }
    let debug = diagnostics_enabled(world);
    for item in pending {
        let Some(entity) = character_by_instance(world, &item.instance_id) else {
            continue;
        };
        process_observation(world, entity, item.observation, debug);
    }
}

fn process_observation(
    world: &mut World,
    entity: bevy_ecs::entity::Entity,
    obs: Observation,
    debug: bool,
) {
    let Some(def) = pack_configs(world, entity) else {
        return;
    };
    let Some(instance_id) = world
        .get::<CharacterIdentity>(entity)
        .map(|i| i.instance_id.clone())
    else {
        return;
    };
    let now = world
        .get_resource::<WorldClock>()
        .map(|c| c.time)
        .unwrap_or(0.0);
    let hour = local_hour(world);

    // User rejections (explicit or ignored requests) are first-class events.
    if let Observation::Rejected { request } | Observation::Ignored { request } = &obs {
        emit(
            world,
            GameEvent::UserRejectedRequest {
                instance_id: instance_id.clone(),
                request: request.clone(),
            },
        );
    }

    let rel_cfg = &def.social.relationship;
    let rel_delta;
    let mood_key: Option<&'static str>;
    let memory_plan: Option<(
        MemoryType,
        &'static str,
        String,
        String,
        f32,
        Option<(&'static str, f32)>,
    )>;
    let habit_plan: Option<(String, String, Option<f32>, Option<CharacterState>)>;
    let trait_plan: Option<(&'static str, f32)>;
    let quiet_penalty;
    match &obs {
        Observation::Talk => {
            rel_delta = Some(rel_cfg.talk_gain);
            mood_key = Some("talk");
            memory_plan = Some((
                MemoryType::Interaction,
                "user",
                "talk".into(),
                "Разговор с пользователем".into(),
                24.0,
                Some(("sociability", 1.0)),
            ));
            habit_plan = Some((
                "interaction:talk".into(),
                "Привычка болтать".into(),
                Some(30.0),
                None,
            ));
            trait_plan = Some(("sociability", 0.10));
            quiet_penalty = false;
        }
        Observation::Pet => {
            rel_delta = Some(rel_cfg.pet_gain);
            mood_key = Some("pet");
            memory_plan = Some((
                MemoryType::Pet,
                "user",
                "pet".into(),
                "Пользователь погладил(а)".into(),
                58.0,
                Some(("affection", 1.0)),
            ));
            habit_plan = Some((
                "interaction:pet".into(),
                "Привычка к ласке".into(),
                Some(20.0),
                None,
            ));
            trait_plan = Some(("affection", 0.14));
            quiet_penalty = false;
        }
        Observation::Feed => {
            rel_delta = Some(rel_cfg.feed_gain);
            mood_key = Some("feed");
            memory_plan = Some((
                MemoryType::Gift,
                "user",
                "feed".into(),
                "Пользователь покормил(а)".into(),
                46.0,
                None,
            ));
            habit_plan = Some((
                "interaction:feed".into(),
                "Привычка подкрепляться".into(),
                None,
                None,
            ));
            trait_plan = Some(("sociability", 0.06));
            quiet_penalty = false;
        }
        Observation::GiveDrink { def_id, item_name } => {
            rel_delta = Some(rel_cfg.drink_gain);
            mood_key = Some("give_drink");
            memory_plan = Some((
                MemoryType::Gift,
                "user",
                def_id.clone(),
                memory_context_gift_owned(item_name),
                64.0,
                None,
            ));
            habit_plan = Some((
                format!("drink_preference:{def_id}"),
                format!("Любимый напиток: {item_name}"),
                None,
                None,
            ));
            trait_plan = Some(("sociability", 0.06));
            quiet_penalty = false;
        }
        Observation::DrinkConsumed {
            def_id,
            item_name,
            alcoholic,
        } => {
            rel_delta = None;
            mood_key = Some(if *alcoholic { "drink_alcoholic" } else { "drink_soft" });
            memory_plan = Some((
                MemoryType::Drink,
                "self",
                def_id.clone(),
                memory_context_drink_owned(item_name, *alcoholic),
                if *alcoholic { 62.0 } else { 44.0 },
                if *alcoholic { Some(("sociability", 1.0)) } else { None },
            ));
            habit_plan = Some((
                format!("drink_preference:{def_id}"),
                format!("Любимый напиток: {item_name}"),
                None,
                None,
            ));
            trait_plan = Some(("sociability", 0.05));
            quiet_penalty = false;
        }
        Observation::Activity(state) => {
            let state_key = state_key_str(*state);
            let habit = match state {
                CharacterState::Playing => {
                    Some(("play", MemoryType::Play, "Поиграл", "Привычка играть"))
                }
                CharacterState::Working => {
                    Some(("work", MemoryType::Work, "Поработал", "Привычка работать"))
                }
                CharacterState::Walking => {
                    Some(("walk", MemoryType::Routine, "Прогулялся", "Привычка гулять"))
                }
                CharacterState::Resting => {
                    Some(("rest", MemoryType::Rest, "Отдохнул", "Привычка отдыхать"))
                }
                CharacterState::Sleeping => {
                    Some(("sleep", MemoryType::Rest, "Поспал", "Привычка спать"))
                }
                CharacterState::Begging => {
                    Some(("beg", MemoryType::Social, "Попросил внимания", "Привычка клянчить"))
                }
                _ => None,
            };
            match habit {
                Some((obj, kind, ctx, label)) => {
                    rel_delta = if *state == CharacterState::Playing {
                        Some(rel_cfg.play_gain)
                    } else {
                        None
                    };
                    mood_key = if *state == CharacterState::Playing {
                        Some("play")
                    } else {
                        None
                    };
                    memory_plan = Some((
                        kind,
                        "self",
                        obj.to_string(),
                        ctx.to_string(),
                        40.0,
                        None,
                    ));
                    habit_plan = Some((
                        format!("activity:{state_key}"),
                        label.to_string(),
                        None,
                        Some(*state),
                    ));
                    trait_plan = if *state == CharacterState::Playing {
                        Some(("playfulness", 0.10))
                    } else if *state == CharacterState::Working {
                        Some(("persistence", 0.08))
                    } else {
                        None
                    };
                    quiet_penalty = false;
                }
                None => {
                    rel_delta = None;
                    mood_key = None;
                    memory_plan = None;
                    habit_plan = None;
                    trait_plan = None;
                    quiet_penalty = false;
                }
            }
        }
        Observation::WorkCompleted => {
            rel_delta = Some(rel_cfg.work_gain);
            mood_key = Some("work_done");
            memory_plan = Some((
                MemoryType::Work,
                "self",
                "work".into(),
                "Закончил работу".into(),
                42.0,
                Some(("persistence", 1.0)),
            ));
            habit_plan = Some((
                "activity:working".into(),
                "Привычка работать".into(),
                None,
                None,
            ));
            trait_plan = Some(("persistence", 0.16));
            quiet_penalty = false;
        }
        Observation::Prank => {
            rel_delta = None;
            mood_key = Some("prank");
            memory_plan = Some((
                MemoryType::Prank,
                "self",
                "prank".into(),
                "Устроил шалость".into(),
                50.0,
                None,
            ));
            habit_plan = None;
            trait_plan = Some(("mischievousness", 0.20));
            quiet_penalty = false;
        }
        Observation::BreakAccepted => {
            rel_delta = Some(rel_cfg.break_gain);
            mood_key = Some("break_accepted");
            memory_plan = Some((
                MemoryType::Social,
                "user",
                "break".into(),
                "Перерыв вместе с пользователем".into(),
                58.0,
                None,
            ));
            habit_plan = Some((
                "interaction:break".into(),
                "Привычка делать перерывы".into(),
                None,
                None,
            ));
            trait_plan = Some(("affection", 0.08));
            quiet_penalty = false;
        }
        Observation::Rejected { request } => {
            rel_delta = Some(rel_cfg.rejected_penalty);
            mood_key = Some("rejected");
            memory_plan = Some((
                MemoryType::Conflict,
                "user",
                "rejected".into(),
                memory_context_rejected(request, false),
                78.0,
                None,
            ));
            habit_plan = None;
            trait_plan = Some(("irritability", 0.22));
            quiet_penalty = true;
        }
        Observation::Ignored { request } => {
            rel_delta = Some(rel_cfg.ignored_penalty);
            mood_key = Some("ignored");
            memory_plan = Some((
                MemoryType::Conflict,
                "user",
                "ignored".into(),
                memory_context_rejected(request, true),
                68.0,
                None,
            ));
            habit_plan = None;
            trait_plan = Some(("irritability", 0.18));
            quiet_penalty = true;
        }
        Observation::EnvironmentContext {
            context,
            category,
            returned_from_away,
            long_session,
            significance,
            summary,
            remember,
        } => {
            rel_delta = None;
            mood_key = Some(environment_mood_key(*context, *returned_from_away));
            memory_plan = if *remember {
                let kind = MemoryType::Environment;
                let object = category
                    .map(|c| c.id().to_string())
                    .unwrap_or_else(|| context.id().to_string());
                let importance = if *returned_from_away {
                    55.0
                } else if *long_session {
                    48.0
                } else {
                    (significance.max(25.0) as f32).clamp(25.0, 50.0)
                };
                Some((
                    kind,
                    "user",
                    object,
                    summary.clone(),
                    importance,
                    None,
                ))
            } else {
                None
            };
            habit_plan = None;
            trait_plan = None;
            quiet_penalty = false;
        }
        Observation::Interacted { kind, detail } => {
            match kind {
                InteractionKind::Talk => {
                    rel_delta = Some(rel_cfg.talk_gain);
                    mood_key = Some("talk");
                    memory_plan = Some((
                        MemoryType::Interaction,
                        "user",
                        "talk".into(),
                        "Разговор с пользователем".into(),
                        24.0,
                        None,
                    ));
                    habit_plan = None;
                    trait_plan = Some(("sociability", 0.08));
                    quiet_penalty = false;
                }
                InteractionKind::Pet => {
                    rel_delta = Some(rel_cfg.pet_gain);
                    mood_key = Some("pet");
                    memory_plan = Some((
                        MemoryType::Pet,
                        "user",
                        "pet".into(),
                        "Пользователь погладил(а)".into(),
                        58.0,
                        None,
                    ));
                    habit_plan = None;
                    trait_plan = Some(("affection", 0.12));
                    quiet_penalty = false;
                }
                InteractionKind::Feed => {
                    rel_delta = Some(rel_cfg.feed_gain);
                    mood_key = Some("feed");
                    memory_plan = Some((
                        MemoryType::Gift,
                        "user",
                        "feed".into(),
                        "Пользователь покормил(а)".into(),
                        46.0,
                        None,
                    ));
                    habit_plan = None;
                    trait_plan = None;
                    quiet_penalty = false;
                }
                InteractionKind::GiveDrink => {
                    rel_delta = Some(rel_cfg.drink_gain);
                    mood_key = Some("give_drink");
                    memory_plan = Some((
                        MemoryType::Gift,
                        "user",
                        "drink".into(),
                        "Пользователь дал напиток".into(),
                        60.0,
                        None,
                    ));
                    habit_plan = None;
                    trait_plan = None;
                    quiet_penalty = false;
                }
                InteractionKind::Drag => {
                    rel_delta = None;
                    mood_key = None;
                    memory_plan = None;
                    habit_plan = None;
                    trait_plan = None;
                    quiet_penalty = false;
                }
                InteractionKind::BreakOffer => {
                    rel_delta = None;
                    mood_key = None;
                    memory_plan = Some((
                        MemoryType::Social,
                        "user",
                        "break_offer".into(),
                        "Пользователю предложили перерыв".into(),
                        18.0,
                        None,
                    ));
                    habit_plan = None;
                    trait_plan = None;
                    quiet_penalty = false;
                }
            }
            let _ = detail;
        }
    }
    // Silence an unused warning for detail (kept in the observation for diagnostics).
    if let Observation::Interacted { detail: Some(d), .. } = &obs {
        if debug {
            tracing::debug!(target: "personality", instance = %instance_id, "interaction detail: {d}");
        }
    }

    // 1. Relationship.
    let mut level_changed: Option<(RelationshipLevel, RelationshipLevel, f32)> = None;
    if let Some(delta) = rel_delta {
        let levels = rel_cfg.levels;
        let before = world
            .get::<Relationship>(entity)
            .cloned()
            .unwrap_or_else(|| def.social.relationship.initial.clamped());
        let old_level = before.level(levels);
        let mut after = before;
        after.apply_delta(&delta);
        let new_level = after.level(levels);
        if let Some(mut r) = world.get_mut::<Relationship>(entity) {
            *r = after;
        }
        if old_level != new_level {
            level_changed = Some((old_level, new_level, after.friendship));
        }
    }
    if let Some((from, to, friendship)) = level_changed {
        emit(
            world,
            GameEvent::RelationshipChanged {
                instance_id: instance_id.clone(),
                from,
                to,
                friendship,
            },
        );
    }

    // 2. Mood reaction (scaled by traits).
    if let Some(key) = mood_key {
        if let Some(reaction) = def.mood.event_reactions.get(key) {
            let traits = world
                .get::<Personality>(entity)
                .map(|p| p.traits)
                .unwrap_or(def.personality.traits);
            let mut scale = 1.0_f32;
            for (trait_name, influence) in &reaction.trait_influence {
                if let Some(v) = traits.get(trait_name) {
                    scale += trait_bias(v) * *influence;
                }
            }
            let scale = scale.clamp(0.2, 2.5);
            let mut mood = world
                .get::<MoodState>(entity)
                .cloned()
                .unwrap_or_else(|| MoodState::from_config(&def.mood));
            let before_emotion = mood.emotion;
            let d = &reaction.delta;
            mood.values.apply_delta(&MoodDelta {
                happiness: d.happiness * scale,
                stress: d.stress * scale,
                loneliness: d.loneliness * scale,
                excitement: d.excitement * scale,
                confidence: d.confidence * scale,
                affection: d.affection * scale,
            });
            if let Some(emotion) = reaction.emotion {
                mood.push_effect(
                    EmotionEffect {
                        emotion,
                        intensity: (reaction.intensity * scale).clamp(1.0, 100.0),
                        remaining_secs: reaction.duration_secs.max(0.1),
                    },
                    def.mood.max_active_effects,
                );
            }
            mood.recompute_emotion();
            let after_emotion = mood.emotion;
            if let Some(mut m) = world.get_mut::<MoodState>(entity) {
                *m = mood;
            }
            if before_emotion != after_emotion {
                emit(
                    world,
                    GameEvent::MoodChanged {
                        instance_id: instance_id.clone(),
                        from: before_emotion,
                        to: after_emotion,
                    },
                );
            }
        }
    }

    let emotion_now = world
        .get::<MoodState>(entity)
        .map(|m| m.emotion)
        .unwrap_or(Emotion::Neutral);

    // 3. Memory.
    if let Some((kind, subject, object, context, base_importance, trait_scale)) = memory_plan {
        let mut importance = base_importance;
        if let Some((trait_name, factor)) = trait_scale {
            let v = world
                .get::<Personality>(entity)
                .and_then(|p| p.traits.get(trait_name))
                .unwrap_or(50.0);
            importance *= (1.0 + trait_bias(v) * 0.2 * factor).clamp(0.7, 1.3);
        }
        importance = importance.clamp(1.0, def.memory.max_importance.max(1.0));
        let mut bank = world.get::<MemoryBank>(entity).cloned().unwrap_or_default();
        let id = bank.new_id();
        let entry = MemoryEntry {
            id,
            kind,
            time: now,
            subject: subject.to_string(),
            object,
            importance,
            emotion: emotion_now,
            context,
            repetitions: 1,
        };
        let summary = entry.summary();
        bank.push_short(entry, def.memory.short_term_limit);
        if let Some(mut b) = world.get_mut::<MemoryBank>(entity) {
            *b = bank;
        }
        emit(
            world,
            GameEvent::MemoryCreated {
                instance_id: instance_id.clone(),
                memory_type: memory_type_name(kind),
                summary,
                importance,
            },
        );
    }

    // 4. Habits.
    if let Some((key, label, custom_gain, activity)) = habit_plan {
        apply_habit(world, entity, &instance_id, &def.habits, &key, &label, custom_gain, activity, now, debug);
    }

    // 5. Slow personality adaptation (bounded around the base traits).
    if let Some((trait_name, delta)) = trait_plan {
        let mut personality = world
            .get::<Personality>(entity)
            .cloned()
            .unwrap_or_else(|| Personality::from_traits(def.personality.traits));
        let base_value = personality.base.get(trait_name).unwrap_or(50.0);
        let current = personality.traits.get(trait_name).unwrap_or(50.0);
        let target = (current + delta).clamp((base_value - 15.0).max(0.0), (base_value + 15.0).min(100.0));
        if let Some((old, new)) = personality.adjust(trait_name, target - current, now) {
            if let Some(mut p) = world.get_mut::<Personality>(entity) {
                *p = personality;
            }
            emit(
                world,
                GameEvent::PersonalityChanged {
                    instance_id: instance_id.clone(),
                    trait_name: trait_name.to_string(),
                    old,
                    new,
                },
            );
        }
    }

    // 6. Rejections/ignoring create a quiet pause (anti-nagging).
    if quiet_penalty {
        let pause = def.social.min_gap_secs.max(20.0);
        if let Some(mut s) = world.get_mut::<SocialState>(entity) {
            s.quiet_timer = s.quiet_timer.max(pause);
            s.attention_boost = 0.0;
            s.play_boost = 0.0;
        }
    }
    let _ = hour;
    if debug {
        tracing::info!(
            target: "personality",
            instance = %instance_id,
            observation = ?obs,
            "observation applied"
        );
    }
}

fn memory_context_gift_owned(item_name: &str) -> String {
    format!("Пользователь дал напиток: {item_name}")
}

fn memory_context_drink_owned(item_name: &str, alcoholic: bool) -> String {
    if alcoholic {
        format!("Выпил алкогольный напиток: {item_name}")
    } else {
        format!("Выпил безалкогольный напиток: {item_name}")
    }
}

fn state_key_str(state: CharacterState) -> String {
    serde_json::to_value(state)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{state:?}"))
}

/// Maps an environment context to its `mood.event_reactions` key.
fn environment_mood_key(context: EnvironmentContextKind, returned: bool) -> &'static str {
    if returned {
        return "env_return";
    }
    match context {
        EnvironmentContextKind::Development => "env_development",
        EnvironmentContextKind::Gaming => "env_gaming",
        EnvironmentContextKind::Communication => "env_communication",
        EnvironmentContextKind::Media => "env_media",
        EnvironmentContextKind::Office => "env_office",
        EnvironmentContextKind::Creative => "env_creative",
        EnvironmentContextKind::Education => "env_learning",
        EnvironmentContextKind::LongSession => "env_long_work",
        EnvironmentContextKind::Idle => "env_idle",
        EnvironmentContextKind::Away => "env_away",
        EnvironmentContextKind::Unknown
        | EnvironmentContextKind::Disabled
        | EnvironmentContextKind::Browsing
        | EnvironmentContextKind::SystemTools
        | EnvironmentContextKind::FrequentSwitching => "env_other",
    }
}

fn memory_context_rejected(request: &str, ignored: bool) -> String {
    if ignored {
        format!("Просьбу проигнорировали ({request})")
    } else {
        format!("Пользователь отказал ({request})")
    }
}

fn memory_type_name(kind: MemoryType) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| "observation".to_string())
}

fn apply_habit(
    world: &mut World,
    entity: bevy_ecs::entity::Entity,
    instance_id: &str,
    cfg: &HabitsConfig,
    key: &str,
    label: &str,
    custom_gain: Option<f32>,
    activity: Option<CharacterState>,
    now: f64,
    debug: bool,
) {
    let mut habits = world.get::<Habits>(entity).cloned().unwrap_or_default();
    let was_formed;
    let now_formed;
    let old_strength;
    let new_strength;
    {
        let idx = habits.habits.iter().position(|h| h.key == key);
        let gain = custom_gain.unwrap_or(cfg.strength_per_repetition).max(0.0);
        if let Some(i) = idx {
            let h = &mut habits.habits[i];
            was_formed = h.formed;
            old_strength = h.strength;
            h.repetitions = h.repetitions.saturating_add(1);
            h.last_time = now;
            h.label = label.to_string();
            if h.formed {
                h.strength = (h.strength + cfg.reinforce_strength).clamp(0.0, cfg.max_strength);
            } else {
                h.strength = (h.strength + gain).clamp(0.0, cfg.max_strength);
            }
            if !h.formed && h.repetitions >= cfg.formation_repetitions {
                h.formed = true;
            }
            new_strength = h.strength;
            now_formed = h.formed;
        } else {
            was_formed = false;
            old_strength = 0.0;
            let strength = gain.clamp(0.0, cfg.max_strength);
            let repetitions = 1u32;
            let formed = repetitions >= cfg.formation_repetitions;
            habits.habits.push(Habit {
                key: key.to_string(),
                label: label.to_string(),
                repetitions,
                strength,
                formed,
                last_time: now,
            });
            new_strength = strength;
            now_formed = formed;
        }
    }
    trim_habits(&mut habits, cfg);
    if let Some(mut h) = world.get_mut::<Habits>(entity) {
        *h = habits;
    }
    if !was_formed && now_formed {
        emit(
            world,
            GameEvent::HabitFormed {
                instance_id: instance_id.to_string(),
                habit: key.to_string(),
                label: label.to_string(),
            },
        );
        if debug {
            tracing::info!(target: "personality", instance = %instance_id, habit = %key, "habit formed");
        }
    } else if was_formed && (new_strength - old_strength).abs() >= 0.5 {
        emit(
            world,
            GameEvent::HabitChanged {
                instance_id: instance_id.to_string(),
                habit: key.to_string(),
                strength: new_strength,
            },
        );
    }
    let _ = activity;
}

fn trim_habits(habits: &mut Habits, cfg: &HabitsConfig) {
    let limit = cfg.max_habits.max(1);
    if habits.habits.len() <= limit {
        return;
    }
    // Keep formed and strongest/recent habits first; stable deterministic order.
    habits.habits.sort_by(|a, b| {
        b.formed
            .cmp(&a.formed)
            .then(
                b.strength
                    .partial_cmp(&a.strength)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(b.repetitions.cmp(&a.repetitions))
            .then(a.key.cmp(&b.key))
    });
    habits.habits.truncate(limit);
}

// ---------------------------------------------------------------------------------------------
// Mood system
// ---------------------------------------------------------------------------------------------

/// Passive mood recovery/decay, need influence and emotion effect expiration.
pub fn mood_system(world: &mut World, dt: f32) {
    if !(dt.is_finite() && dt > 0.0) {
        return;
    }
    let ents = character_entities(world);
    for entity in ents {
        let Some(def) = pack_configs(world, entity) else {
            continue;
        };
        let Some(instance_id) = world
            .get::<CharacterIdentity>(entity)
            .map(|i| i.instance_id.clone())
        else {
            continue;
        };
        let needs = world.get::<Needs>(entity).cloned().unwrap_or_default();
        let mut mood = world
            .get::<MoodState>(entity)
            .cloned()
            .unwrap_or_else(|| MoodState::from_config(&def.mood));
        let before = mood.emotion;
        let dtm = dt / 60.0;
        let cfg = &def.mood;

        // Tick temporary effects.
        for e in &mut mood.effects {
            e.remaining_secs = (e.remaining_secs - dt).max(0.0);
        }
        mood.effects.retain(|e| e.remaining_secs > 0.0 && e.intensity > 0.0);

        // Need influence (physiological tint).
        let irritation = needs.get("irritation");
        let energy = needs.get("energy");
        let alcohol = needs.get("alcohol");
        let satiety = needs.get("satiety");
        let hydration = needs.get("hydration");
        if irritation > 50.0 {
            mood.values.stress += (irritation - 50.0) * 0.015 * dtm;
        }
        if satiety < 25.0 || hydration < 25.0 {
            mood.values.stress += 0.5 * dtm;
            mood.values.happiness -= 0.3 * dtm;
        }
        if alcohol > 30.0 {
            mood.values.excitement += 0.4 * dtm;
            mood.values.happiness += 0.2 * dtm;
        }
        if energy < 25.0 {
            mood.values.excitement -= 0.4 * dtm;
        }

        // Recovery toward baseline.
        let base = cfg.baseline;
        let rec = cfg.recovery_per_min.max(0.0) * dtm;
        let v = &mut mood.values;
        v.happiness += (base.happiness - v.happiness) * rec;
        v.confidence += (base.confidence - v.confidence) * rec;
        v.affection += (base.affection - v.affection) * rec;
        v.loneliness += (base.loneliness - v.loneliness) * rec;
        v.loneliness += cfg.loneliness_per_min.max(0.0) * dtm * (1.0 - v.loneliness.clamp(0.0, 100.0) / 100.0);
        v.stress += (base.stress - v.stress) * rec;
        if v.stress > base.stress {
            v.stress -= cfg.stress_decay_per_min.max(0.0) * dtm;
        }
        v.excitement += (base.excitement - v.excitement) * rec;
        if v.excitement > base.excitement {
            v.excitement -= cfg.excitement_decay_per_min.max(0.0) * dtm;
        }
        mood.values = mood.values.clamped();

        // Recompute dominant emotion, then apply strong physiological overrides when no active
        // emotional effect is present.
        mood.recompute_emotion();
        if mood.dominant_effect().is_none() {
            let forced = if irritation >= def.behavior.irritation_thresholds[2] {
                Some(Emotion::Angry)
            } else if energy <= 18.0 {
                Some(Emotion::Sleepy)
            } else if alcohol >= 60.0 {
                Some(Emotion::Excited)
            } else {
                None
            };
            if let Some(forced) = forced {
                mood.emotion = forced;
            }
        }
        let after = mood.emotion;
        if let Some(mut slot) = world.get_mut::<MoodState>(entity) {
            *slot = mood;
        }
        if before != after {
            emit(
                world,
                GameEvent::MoodChanged {
                    instance_id,
                    from: before,
                    to: after,
                },
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Memory system
// ---------------------------------------------------------------------------------------------

/// Periodic memory housekeeping: decay, forgetting, aggregation of repeated short-term memories
/// into long-term memory, and promotion of important memories to episodic memory.
pub fn memory_system(world: &mut World, dt: f32) {
    if !(dt.is_finite() && dt > 0.0) {
        return;
    }
    let elapsed = {
        let mut timers = world.resource_mut::<PersonalityTimers>();
        timers.memory += dt;
        if timers.memory < MEMORY_TICK_SECS {
            return;
        }
        let e = timers.memory;
        timers.memory = 0.0;
        e
    };
    let ents = character_entities(world);
    for entity in ents {
        let Some(def) = pack_configs(world, entity) else {
            continue;
        };
        let Some(instance_id) = world
            .get::<CharacterIdentity>(entity)
            .map(|i| i.instance_id.clone())
        else {
            continue;
        };
        let cfg = &def.memory;
        let mut bank = world.get::<MemoryBank>(entity).cloned().unwrap_or_default();
        let now = world
            .get_resource::<WorldClock>()
            .map(|c| c.time)
            .unwrap_or(0.0);
        let mut events: Vec<GameEvent> = Vec::new();
        let decay = cfg.importance_decay_per_hour.max(0.0) * (elapsed / 3600.0);
        for entry in bank
            .short_term
            .iter_mut()
            .chain(bank.long_term.iter_mut())
            .chain(bank.episodic.iter_mut())
        {
            if entry.importance.is_finite() {
                entry.importance = (entry.importance - decay).max(0.0);
            } else {
                entry.importance = 0.0;
            }
        }
        let threshold = cfg.forget_threshold.max(0.0);
        bank.short_term.retain(|e| e.importance > threshold);
        bank.long_term.retain(|e| e.importance > threshold);
        bank.episodic.retain(|e| e.importance > threshold);

        // Aggregate repeated similar short-term memories into long-term memory.
        let min_reps = cfg.aggregate_min_repetitions.max(2) as usize;
        let mut groups: BTreeMap<(MemoryType, String, String), Vec<usize>> = BTreeMap::new();
        for (i, e) in bank.short_term.iter().enumerate() {
            groups
                .entry((e.kind, e.subject.clone(), e.object.clone()))
                .or_default()
                .push(i);
        }
        let mut remove_short: Vec<usize> = Vec::new();
        for ((kind, subject, object), indices) in groups {
            if indices.len() < min_reps {
                continue;
            }
            let latest = *indices.last().unwrap_or(&0);
            let latest_entry = bank.short_term[latest].clone();
            let total_importance: f32 = indices
                .iter()
                .filter_map(|i| bank.short_term.get(*i))
                .map(|e| e.importance)
                .sum();
            let total_reps: u32 = indices
                .iter()
                .filter_map(|i| bank.short_term.get(*i))
                .map(|e| e.repetitions.max(1))
                .sum();
            let importance = (total_importance * 0.75).clamp(1.0, cfg.max_importance.max(1.0));
            remove_short.extend(indices.iter().copied());
            remove_short.sort_unstable();
            remove_short.dedup();
            // Merge into an existing long-term memory of the same kind/subject/object if present.
            if let Some(existing) = bank
                .long_term
                .iter_mut()
                .find(|e| e.kind == kind && e.subject == subject && e.object == object)
            {
                existing.importance =
                    (existing.importance + importance * 0.5).clamp(1.0, cfg.max_importance.max(1.0));
                existing.repetitions = existing.repetitions.max(1).saturating_add(total_reps);
                existing.time = latest_entry.time;
                existing.emotion = latest_entry.emotion;
                existing.context = latest_entry.context.clone();
            } else {
                let id = bank.new_id();
                let context = latest_entry.context.clone();
                bank.long_term.push(MemoryEntry {
                    id,
                    kind,
                    time: latest_entry.time,
                    subject: subject.clone(),
                    object: object.clone(),
                    importance,
                    emotion: latest_entry.emotion,
                    context: format!("Закрепилось: {context}"),
                    repetitions: total_reps,
                });
            }
            events.push(GameEvent::MemoryCreated {
                instance_id: instance_id.clone(),
                memory_type: "long_term".to_string(),
                summary: format!("Закрепилось: {}", latest_entry.summary()),
                importance,
            });
        }
        if !remove_short.is_empty() {
            let mut keep = vec![true; bank.short_term.len()];
            for i in &remove_short {
                if let Some(flag) = keep.get_mut(*i) {
                    *flag = false;
                }
            }
            let old = std::mem::take(&mut bank.short_term);
            bank.short_term = old
                .into_iter()
                .zip(keep)
                .filter_map(|(e, k)| k.then_some(e))
                .collect();
        }
        bank.trim_pool_long(cfg.long_term_limit);
        bank.trim_pool_short(cfg.short_term_limit);

        // Promote important memories from short-term to episodic memory (newest/highest first).
        let mut candidates: Vec<usize> = bank
            .short_term
            .iter()
            .enumerate()
            .filter(|(_, e)| e.importance >= cfg.episodic_importance_threshold)
            .map(|(i, _)| i)
            .collect();
        candidates.sort_by(|a, b| {
            bank.short_term[*b]
                .importance
                .partial_cmp(&bank.short_term[*a].importance)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.cmp(b))
        });
        let mut promoted_indices: Vec<usize> = Vec::new();
        for i in candidates {
            if let Some(entry) = bank.short_term.get(i).cloned() {
                let importance = entry.importance;
                let summary = entry.summary();
                bank.episodic.push(entry);
                promoted_indices.push(i);
                events.push(GameEvent::MemoryCreated {
                    instance_id: instance_id.clone(),
                    memory_type: "episodic".to_string(),
                    summary: format!("Яркое воспоминание: {summary}"),
                    importance,
                });
                if bank.episodic.len() >= cfg.episodic_limit.max(1) {
                    break;
                }
            }
        }
        if !promoted_indices.is_empty() {
            promoted_indices.sort_unstable();
            promoted_indices.dedup();
            let mut keep = vec![true; bank.short_term.len()];
            for i in &promoted_indices {
                if let Some(flag) = keep.get_mut(*i) {
                    *flag = false;
                }
            }
            let old = std::mem::take(&mut bank.short_term);
            bank.short_term = old
                .into_iter()
                .zip(keep)
                .filter_map(|(e, k)| k.then_some(e))
                .collect();
        }
        if bank.short_term.len() > cfg.short_term_limit {
            bank.trim_pool_short(cfg.short_term_limit);
        }
        bank.trim_pool_long(cfg.long_term_limit);
        bank.trim_pool_episodic(cfg.episodic_limit);
        if let Some(mut slot) = world.get_mut::<MemoryBank>(entity) {
            *slot = bank;
        }
        for event in events {
            emit(world, event);
        }
        let _ = now;
    }
}

// ---------------------------------------------------------------------------------------------
// Habit decay system
// ---------------------------------------------------------------------------------------------

/// Periodic habit decay and forgetting.
pub fn habits_system(world: &mut World, dt: f32) {
    if !(dt.is_finite() && dt > 0.0) {
        return;
    }
    let elapsed = {
        let mut timers = world.resource_mut::<PersonalityTimers>();
        timers.habits += dt;
        if timers.habits < HABIT_TICK_SECS {
            return;
        }
        let e = timers.habits;
        timers.habits = 0.0;
        e
    };
    let ents = character_entities(world);
    for entity in ents {
        let Some(def) = pack_configs(world, entity) else {
            continue;
        };
        let Some(instance_id) = world
            .get::<CharacterIdentity>(entity)
            .map(|i| i.instance_id.clone())
        else {
            continue;
        };
        let Some(mut habits) = world.get::<Habits>(entity).cloned() else {
            continue;
        };
        let cfg = &def.habits;
        let decay = cfg.decay_per_hour.max(0.0) * (elapsed / 3600.0);
        let mut forgotten: Vec<(String, String)> = Vec::new();
        for h in &mut habits.habits {
            if h.strength.is_finite() {
                h.strength = (h.strength - decay).max(0.0);
            } else {
                h.strength = 0.0;
            }
        }
        habits.habits.retain(|h| {
            if h.strength <= cfg.forget_threshold {
                if h.formed {
                    forgotten.push((h.key.clone(), h.label.clone()));
                }
                false
            } else {
                true
            }
        });
        trim_habits(&mut habits, cfg);
        if let Some(mut slot) = world.get_mut::<Habits>(entity) {
            *slot = habits;
        }
        for (key, _label) in forgotten {
            emit(
                world,
                GameEvent::HabitChanged {
                    instance_id: instance_id.clone(),
                    habit: key,
                    strength: 0.0,
                },
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Autonomous social initiatives
// ---------------------------------------------------------------------------------------------

fn free_for_social(brain: &CharacterBrain) -> bool {
    brain.pending_drink.is_none()
        && brain.break_offer.is_none()
        && brain.pending_timer_offer.is_none()
        && matches!(
            brain.state,
            CharacterState::Idle
                | CharacterState::Walking
                | CharacterState::Resting
                | CharacterState::Playing
        )
}

/// Evaluates autonomous social initiatives (greeting, attention request, observation, play) with
/// individual cooldowns, probability, sliding-hour anti-nagging limit, UI/drag suppression and
/// soft weight boosts instead of direct FSM state changes.
pub fn social_initiative_system(world: &mut World, dt: f32) {
    if !(dt.is_finite() && dt > 0.0) {
        return;
    }
    let now = world
        .get_resource::<WorldClock>()
        .map(|c| c.time)
        .unwrap_or(0.0);
    let suppressed = social_suppressed(world);
    let hour = local_hour(world);
    let debug = diagnostics_enabled(world);
    let ents = character_entities(world);

    for entity in ents {
        let Some(def) = pack_configs(world, entity) else {
            continue;
        };
        let Some(instance_id) = world
            .get::<CharacterIdentity>(entity)
            .map(|i| i.instance_id.clone())
        else {
            continue;
        };
        let Some(mut social) = world.get::<SocialState>(entity).cloned() else {
            continue;
        };
        let cfg: &SocialConfig = &def.social;

        // Tick cooldowns and timers regardless of suppression.
        for v in social.initiative_cooldowns.values_mut() {
            *v = (*v - dt).max(0.0);
        }
        for v in social.rule_cooldowns.values_mut() {
            *v = (*v - dt).max(0.0);
        }
        social.suppress_grace = (social.suppress_grace - dt).max(0.0);
        social.quiet_timer = (social.quiet_timer - dt).max(0.0);
        social.play_boost = (social.play_boost - dt).max(0.0);
        social.attention_boost = (social.attention_boost - dt).max(0.0);
        social.since_last_initiative += dt;
        social
            .recent_initiative_times
            .retain(|t| now - *t < 3600.0 && *t <= now + 1.0);

        if suppressed {
            social.suppress_grace = social.suppress_grace.max(cfg.ui_suppress_grace_secs.max(0.0));
            social.check_timer = social.check_timer.max(1.0);
            if let Some(mut slot) = world.get_mut::<SocialState>(entity) {
                *slot = social;
            }
            continue;
        }

        social.check_timer -= dt;
        let should_check = social.check_timer <= 0.0;
        if !should_check {
            if let Some(mut slot) = world.get_mut::<SocialState>(entity) {
                *slot = social;
            }
            continue;
        }
        social.check_timer = cfg.check_interval_secs.max(0.5);

        // Conditions that pause all initiatives.
        if social.suppress_grace > 0.0
            || social.quiet_timer > 0.0
            || social.since_last_initiative < cfg.min_gap_secs.max(0.0)
        {
            if let Some(mut slot) = world.get_mut::<SocialState>(entity) {
                *slot = social;
            }
            continue;
        }
        if world.get::<CharacterHidden>(entity).is_some() {
            if let Some(mut slot) = world.get_mut::<SocialState>(entity) {
                *slot = social;
            }
            continue;
        }
        let Some(brain) = world.get::<CharacterBrain>(entity).cloned() else {
            continue;
        };
        if !free_for_social(&brain) {
            if let Some(mut slot) = world.get_mut::<SocialState>(entity) {
                *slot = social;
            }
            continue;
        }
        if social.recent_initiative_times.len() as u32 >= cfg.max_per_hour.max(1) {
            if let Some(mut slot) = world.get_mut::<SocialState>(entity) {
                *slot = social;
            }
            continue;
        }
        let active = (social.play_boost > 0.0) as usize
            + (social.attention_boost > 0.0) as usize
            + (social.since_last_initiative < 20.0) as usize;
        if active >= cfg.max_active.max(1) {
            if let Some(mut slot) = world.get_mut::<SocialState>(entity) {
                *slot = social;
            }
            continue;
        }

        let rel = world
            .get::<Relationship>(entity)
            .cloned()
            .unwrap_or_else(|| cfg.relationship.initial.clamped());
        let mood = world.get::<MoodState>(entity).cloned().unwrap_or_default();
        let needs = world.get::<Needs>(entity).cloned().unwrap_or_default();

        // Deterministic priority order: highest priority first, then id.
        let mut candidates: Vec<(&String, &desktop_kents_core::personality::InitiativeConfig)> =
            cfg.initiatives.iter().collect();
        candidates.sort_by(|(ia, a), (ib, b)| {
            b.priority
                .partial_cmp(&a.priority)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(ia.cmp(ib))
        });

        let mut chosen: Option<(String, f32, f32)> = None;
        for (id, init) in candidates {
            if !init.enabled {
                continue;
            }
            if social
                .initiative_cooldowns
                .get(id)
                .copied()
                .unwrap_or(0.0)
                > 0.0
            {
                continue;
            }
            if let Some(min) = init.min_friendship {
                if rel.friendship < min {
                    continue;
                }
            }
            if let Some(max) = init.max_friendship {
                if rel.friendship > max {
                    continue;
                }
            }
            let eligible = match id.as_str() {
                "greeting" => true,
                "request_attention" => {
                    mood.values.loneliness >= 25.0
                        || matches!(mood.emotion, Emotion::Lonely | Emotion::Sad)
                }
                "observation" => needs.get("energy") > 5.0,
                "play" => {
                    !matches!(mood.emotion, Emotion::Angry | Emotion::Sleepy)
                        && needs.get("energy") > 15.0
                }
                _ => true,
            };
            if !eligible {
                continue;
            }
            let chance = init.chance.clamp(0.0, 1.0);
            let roll = world.resource_mut::<RngRes>().chance(chance);
            if !roll {
                continue;
            }
            chosen = Some((id.clone(), init.cooldown_secs.max(0.0), init.priority));
            break;
        }

        let Some((id, cooldown, _priority)) = chosen else {
            if let Some(mut slot) = world.get_mut::<SocialState>(entity) {
                *slot = social;
            }
            continue;
        };

        let categories: &[&str] = match id.as_str() {
            "greeting" => &["initiative_greeting", "greeting"],
            "request_attention" => &["initiative_request", "begging", "idle_mutter"],
            "observation" => &["initiative_observation", "idle_mutter"],
            "play" => &["initiative_play", "play", "greeting"],
            _ => &["idle_mutter"],
        };
        let phrase = categories
            .iter()
            .find_map(|cat| say(world, entity, cat, desktop_kents_core::SpeechTone::Normal, true, None));
        if let Some(phrase) = phrase {
            social.initiative_cooldowns.insert(id.clone(), cooldown);
            social.recent_initiative_times.push(now);
            social.since_last_initiative = 0.0;
            social.total_initiatives = social.total_initiatives.saturating_add(1);
            match id.as_str() {
                "play" => social.play_boost = 45.0,
                "request_attention" => social.attention_boost = 35.0,
                _ => {}
            }
            if let Some(mut slot) = world.get_mut::<SocialState>(entity) {
                *slot = social;
            }
            emit(
                world,
                GameEvent::SocialEventTriggered {
                    instance_id: instance_id.clone(),
                    initiative: id.clone(),
                    detail: phrase.clone(),
                },
            );
            if id == "request_attention" {
                emit(
                    world,
                    GameEvent::CharacterRequestedAttention {
                        instance_id: instance_id.clone(),
                        initiative: id.clone(),
                    },
                );
            }
            if debug {
                tracing::info!(
                    target: "personality",
                    instance = %instance_id,
                    initiative = %id,
                    hour,
                    "social initiative fired"
                );
            }
        } else if let Some(mut slot) = world.get_mut::<SocialState>(entity) {
            *slot = social;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Selection weight factors
// ---------------------------------------------------------------------------------------------

/// All non-need multipliers applied to a behavior option's base weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeightFactors {
    pub personality: f32,
    pub mood: f32,
    pub relationship: f32,
    pub habit: f32,
    pub memory: f32,
    pub routine: f32,
    pub social: f32,
    /// Environment Awareness context / window-approach modifier (1.0 when disabled/neutral).
    pub environment: f32,
}

impl WeightFactors {
    pub fn total(&self) -> f32 {
        self.personality
            * self.mood
            * self.relationship
            * self.habit
            * self.memory
            * self.routine
            * self.social
            * self.environment
    }

    pub fn neutral() -> Self {
        Self {
            personality: 1.0,
            mood: 1.0,
            relationship: 1.0,
            habit: 1.0,
            memory: 1.0,
            routine: 1.0,
            social: 1.0,
            environment: 1.0,
        }
    }
}

/// Computes the weight factors for a single candidate state.
#[allow(clippy::too_many_arguments)]
pub fn state_factors(
    pack: &CharacterPack,
    personality: &Personality,
    mood: &MoodState,
    relationship: &Relationship,
    habits: &Habits,
    memories: &MemoryBank,
    social: &SocialState,
    state: CharacterState,
    now: f64,
    hour: f32,
) -> WeightFactors {
    let def = &pack.definition;
    let social_factor = if state == CharacterState::Playing && social.play_boost > 0.0 {
        1.0 + 0.6 * (social.play_boost / 45.0).clamp(0.0, 1.0)
    } else if state == CharacterState::Begging && social.attention_boost > 0.0 {
        1.0 + 0.5 * (social.attention_boost / 35.0).clamp(0.0, 1.0)
    } else {
        1.0
    };
    WeightFactors {
        personality: clamp_factor(
            personality_factor(&personality.traits, state),
            0.05,
            8.0,
        ),
        mood: clamp_factor(mood_factor(mood, state), 0.05, 8.0),
        relationship: clamp_factor(
            relationship_factor(relationship, def.social.relationship.levels, state),
            0.05,
            8.0,
        ),
        habit: clamp_factor(habit_factor(habits, state), 0.05, 8.0),
        memory: clamp_factor(memory_factor(memories, state, now), 0.05, 8.0),
        routine: clamp_factor(routine_factor(&def.social, state, hour), 0.05, 8.0),
        social: clamp_factor(social_factor, 0.05, 8.0),
        environment: 1.0,
    }
}

/// Convenience helper used by tests and diagnostics: builds state factors from the world's
/// components for `entity`.
#[allow(clippy::too_many_arguments)]
pub fn factors_for_entity(
    world: &World,
    pack: &CharacterPack,
    entity: bevy_ecs::entity::Entity,
    state: CharacterState,
) -> WeightFactors {
    let def = &pack.definition;
    let personality = world
        .get::<Personality>(entity)
        .cloned()
        .unwrap_or_else(|| Personality::from_traits(def.personality.traits));
    let mood = world
        .get::<MoodState>(entity)
        .cloned()
        .unwrap_or_else(|| MoodState::from_config(&def.mood));
    let rel = world
        .get::<Relationship>(entity)
        .cloned()
        .unwrap_or_else(|| def.social.relationship.initial.clamped());
    let habits = world.get::<Habits>(entity).cloned().unwrap_or_default();
    let memories = world.get::<MemoryBank>(entity).cloned().unwrap_or_default();
    let social = world
        .get::<SocialState>(entity)
        .cloned()
        .unwrap_or_else(|| SocialState::from_config(&def.social));
    let now = world
        .get_resource::<WorldClock>()
        .map(|c| c.time)
        .unwrap_or(0.0);
    state_factors(
        pack,
        &personality,
        &mood,
        &rel,
        &habits,
        &memories,
        &social,
        state,
        now,
        local_hour(world),
    )
}

/// Helper for tests/tools: validates a relationship delta configuration is finite.
pub fn relationship_delta_is_finite(d: &RelationshipDelta) -> bool {
    d.is_finite()
}

/// Exposes a tiny helper for the UI: formatted relationship level from friendship.
pub fn relationship_level_label(friendship: f32, thresholds: [f32; 4]) -> &'static str {
    RelationshipLevel::from_friendship(friendship, thresholds).label_ru()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::{Definitions, WorldClock};
    use bevy_ecs::message::Messages;
    use desktop_kents_core::components::CharacterBrain;
    use desktop_kents_core::geometry::WorkArea;
    use desktop_kents_core::personality::{MoodConfig, PersonalityTraits};
    use desktop_kents_core::{GameSettings, WorldGeometry};
    use std::sync::Arc;

    fn world_with_kent() -> (World, bevy_ecs::entity::Entity) {
        let registry = desktop_kents_characters::builtin_registry().unwrap();
        let def = registry.pack("drunk-kent").unwrap().definition.clone();
        let mut world = World::new();
        world.insert_resource(Definitions(Arc::new(registry)));
        world.insert_resource(WorldClock::default());
        world.insert_resource(LocalTime::default());
        world.insert_resource(SocialGate::default());
        world.insert_resource(PersonalityDiagnostics::default());
        world.insert_resource(ObservationBuffer::default());
        world.insert_resource(PersonalityTimers::default());
        world.insert_resource(Messages::<GameEvent>::default());
        world.insert_resource(RngRes::new(7));
        world.insert_resource(GameSettings::default());
        world.insert_resource(WorldGeometry::from_work_areas(
            vec![WorkArea::new(0.0, 0.0, 1920.0, 1040.0)],
            1.0,
        ));
        let (p, m, r, b, h, s) = fresh_components(&def);
        let entity = world
            .spawn((
                CharacterIdentity {
                    instance_id: "kent-1".into(),
                    pack_id: "drunk-kent".into(),
                    name: "Кент".into(),
                },
                CharacterBrain::default(),
                Needs::default(),
                p,
                m,
                r,
                b,
                h,
                s,
            ))
            .id();
        (world, entity)
    }

    #[test]
    fn talk_observation_updates_relationship_mood_memory_and_personality() {
        let (mut world, entity) = world_with_kent();
        for _ in 0..10 {
            enqueue_observation(&mut world, "kent-1", Observation::Talk);
            observation_system(&mut world);
        }
        let rel = world.get::<Relationship>(entity).unwrap();
        assert!(rel.friendship > 15.0);
        assert!(world.get::<MemoryBank>(entity).unwrap().total_count() >= 10);
        let mood = world.get::<MoodState>(entity).unwrap();
        assert!(mood.values.happiness > 55.0);
        let before = world.get::<Personality>(entity).unwrap().traits.sociability;
        assert!(before > world.get::<Personality>(entity).unwrap().base.sociability);
        let queued: Vec<GameEvent> = world.resource_scope::<Messages<GameEvent>, _>(|_, mut m| m.drain().collect());
        assert!(queued.iter().any(|e| matches!(e, GameEvent::MemoryCreated { .. })));
        assert!(queued.iter().any(|e| matches!(e, GameEvent::PersonalityChanged { .. })));
    }

    #[test]
    fn repeated_drinks_form_favorite_drink_habit() {
        let (mut world, entity) = world_with_kent();
        for _ in 0..4 {
            enqueue_observation(
                &mut world,
                "kent-1",
                Observation::GiveDrink {
                    def_id: "beer".into(),
                    item_name: "Пиво".into(),
                },
            );
            observation_system(&mut world);
        }
        let habits = world.get::<Habits>(entity).unwrap();
        let fav = habits.favorite_drink().expect("favorite drink form");
        assert_eq!(fav.is_drink_preference(), Some("beer"));
        assert!(fav.formed);
        let queued: Vec<GameEvent> = world.resource_scope::<Messages<GameEvent>, _>(|_, mut m| m.drain().collect());
        assert!(queued.iter().any(|e| matches!(e, GameEvent::HabitFormed { habit, .. } if habit == "drink_preference:beer")));
    }

    #[test]
    fn rejection_and_ignoring_penalize_and_quiet_social() {
        let (mut world, entity) = world_with_kent();
        enqueue_observation(&mut world, "kent-1", Observation::Rejected { request: "drink".into() });
        observation_system(&mut world);
        let rel = world.get::<Relationship>(entity).unwrap();
        assert!(rel.friendship < 4.0);
        assert!(world.get::<MoodState>(entity).unwrap().values.stress > 12.0);
        assert!(world.get::<SocialState>(entity).unwrap().quiet_timer > 0.0);
        assert!(world.get::<MemoryBank>(entity).unwrap().has_tag("rejected"));
    }

    #[test]
    fn memory_aggregation_and_episodic_promotion() {
        let (mut world, entity) = world_with_kent();
        for _ in 0..3 {
            enqueue_observation(&mut world, "kent-1", Observation::Talk);
            observation_system(&mut world);
        }
        // Pet has importance > 55 so it gets promoted to episodic memory.
        enqueue_observation(&mut world, "kent-1", Observation::Pet);
        observation_system(&mut world);
        // Simulate enough memory ticks (6 seconds).
        for _ in 0..360 {
            memory_system(&mut world, 1.0 / 60.0);
        }
        let bank = world.get::<MemoryBank>(entity).unwrap();
        assert!(!bank.long_term.is_empty(), "3 talks should aggregate into long-term memory");
        assert!(!bank.episodic.is_empty(), "important memory should become episodic");
        assert!(bank.long_term.iter().any(|m| m.kind == MemoryType::Interaction));
    }

    #[test]
    fn habits_decay_and_forget_eventually() {
        let (mut world, entity) = world_with_kent();
        for _ in 0..4 {
            enqueue_observation(&mut world, "kent-1", Observation::Pet);
            observation_system(&mut world);
        }
        assert!(world.get::<Habits>(entity).unwrap().get("interaction:pet").is_some());
        // 24 hours of habit decay (5 s ticks).
        for _ in 0..(24 * 3600 / 5) {
            habits_system(&mut world, 5.0);
        }
        let habits = world.get::<Habits>(entity).unwrap();
        assert!(habits.get("interaction:pet").is_none());
        let queued: Vec<GameEvent> = world.resource_scope::<Messages<GameEvent>, _>(|_, mut m| m.drain().collect());
        assert!(queued.iter().any(|e| matches!(e, GameEvent::HabitChanged { strength, .. } if *strength == 0.0)));
    }

    #[test]
    fn social_initiative_respects_gate_and_emits_events() {
        let (mut world, _entity) = world_with_kent();
        // Remove initial cooldown so the first check can fire immediately.
        {
            let mut s = world.get_mut::<SocialState>(_entity).unwrap();
            s.check_timer = 0.0;
            s.since_last_initiative = 1000.0;
            s.initiative_cooldowns.clear();
        }
        // Suppressed: no initiative.
        world.insert_resource(SocialGate { suppressed: true });
        for _ in 0..600 {
            social_initiative_system(&mut world, 1.0 / 60.0);
        }
        let events: Vec<GameEvent> = world.resource_scope::<Messages<GameEvent>, _>(|_, mut m| m.drain().collect());
        assert!(!events.iter().any(|e| matches!(e, GameEvent::SocialEventTriggered { .. })));
        assert!(world.get::<SocialState>(_entity).unwrap().suppress_grace > 0.0);
        // Release gate and wait out the grace + min gap.
        world.insert_resource(SocialGate { suppressed: false });
        world.get_mut::<SocialState>(_entity).unwrap().suppress_grace = 0.0;
        world.get_mut::<SocialState>(_entity).unwrap().check_timer = 0.0;
        world.get_mut::<SocialState>(_entity).unwrap().since_last_initiative = 1000.0;
        let mut fired = false;
        for _ in 0..600 {
            social_initiative_system(&mut world, 1.0 / 60.0);
            let events: Vec<GameEvent> = world.resource_scope::<Messages<GameEvent>, _>(|_, mut m| m.drain().collect());
            if events.iter().any(|e| matches!(e, GameEvent::SocialEventTriggered { .. })) {
                fired = true;
                break;
            }
        }
        assert!(fired, "unsuppressed social initiative should fire");
        assert!(world.get::<SocialState>(_entity).unwrap().total_initiatives >= 1);
    }

    #[test]
    fn mood_factor_and_personality_factor_are_bounded_and_distinct() {
        let mut a = PersonalityTraits::default();
        a.playfulness = 95.0;
        let mut b = PersonalityTraits::default();
        b.playfulness = 5.0;
        let fa = personality_factor(&a, CharacterState::Playing);
        let fb = personality_factor(&b, CharacterState::Playing);
        assert!(fa > fb);
        assert!((0.05..=8.0).contains(&fa));
        let mut mood = MoodState::from_config(&MoodConfig::default());
        mood.emotion = Emotion::Happy;
        let happy = mood_factor(&mood, CharacterState::Playing);
        mood.emotion = Emotion::Sad;
        let sad = mood_factor(&mood, CharacterState::Playing);
        assert!(happy > sad);
    }
}
