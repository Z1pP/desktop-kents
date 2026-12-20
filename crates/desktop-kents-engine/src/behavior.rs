//! Behavior engine: finite-state machine, weighted action selection with anti-repetition, state
//! timers, walking, random work desire, begging, anger + virtual pranks, break offers and all
//! passive per-character timers.

use crate::layout::{FAKE_ICON_CELL_H_BASE, FAKE_ICON_CELL_W_BASE};
use crate::personality::{self as personality_sys, Observation, WeightFactors};
use crate::resources::{PointerState, RngRes, WorldClock};
use crate::util::{
    add_irritation, character_entities, definitions, emit, entities_with, geometry, item_def,
    item_entities, pack_id_of, say, set_need, set_state, show_bubble, spawn_item, SpawnItem,
};
use bevy_ecs::entity::Entity;
use bevy_ecs::world::World;
use desktop_kents_core::behavior::BehaviorProfile;
use desktop_kents_core::characters::CharacterPack;
use desktop_kents_core::components::{
    BreakOffer, Bubble, CharacterBrain, CharacterIdentity, Facing, FakeIcon, FakeIconStyle, Item,
    ItemSource, PendingTimerOffer, Position, Velocity, WalkPurpose,
};
use desktop_kents_core::geometry::{Rect, Vec2};
use desktop_kents_core::items::ItemDef;
use desktop_kents_core::needs::Needs;
use desktop_kents_core::personality::{
    CandidateTrace, DecisionTrace, Habits, MemoryBank, MoodState, Personality, Relationship,
    SocialState,
};
use desktop_kents_core::state::{CharacterState, InteractionKind, IrritationLevel, SpeechTone};
use desktop_kents_core::{GameEvent, GameSettings, WorldGeometry};

/// Fallback offer phrase used when a pack has no `break_offers` phrases.
pub const DEFAULT_BREAK_OFFER_PHRASE: &str = "Братишка, может, перерывчик?";

fn rng_f32(world: &mut World, lo: f32, hi: f32) -> f32 {
    world.resource_mut::<RngRes>().f32(lo, hi)
}

/// Uniform sample from a `[min, max]` pair, tolerant to malformed config values.
fn rng_range(world: &mut World, range: [f32; 2]) -> f32 {
    let a = if range[0].is_finite() { range[0] } else { 0.0 };
    let b = if range[1].is_finite() { range[1] } else { a };
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    let v = world.resource_mut::<RngRes>().f32(lo, hi);
    if v.is_finite() { v } else { lo }
}

/// Random float in `0..1`.
fn rng_unit(world: &mut World) -> f32 {
    world.resource_mut::<RngRes>().unit()
}

// ---------------------------------------------------------------------------------------------
// Passive timers
// ---------------------------------------------------------------------------------------------

/// Decrements every cooldown/timer, performs the random work-desire roll, idle mutter and
/// automatic break-offer interval.
pub fn passive_system(world: &mut World, dt: f32) {
    let settings = world.resource::<GameSettings>().clone();
    for entity in character_entities(world) {
        passive_character(world, entity, dt, &settings);
    }
}

fn passive_character(world: &mut World, entity: Entity, dt: f32, settings: &GameSettings) {
    let defs = definitions(world);
    let Some(pack_id) = pack_id_of(world, entity) else {
        return;
    };
    let Some(pack) = defs.pack(&pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
        return;
    };

    // Cooldowns and pending offer timeout.
    let offer_expired = {
        let Some(mut b) = world.get_mut::<CharacterBrain>(entity) else {
            return;
        };
        b.global_phrase_cooldown = (b.global_phrase_cooldown - dt).max(0.0);
        for v in b.phrase_cooldowns.values_mut() {
            *v = (*v - dt).max(0.0);
        }
        b.phrase_cooldowns.retain(|_, v| *v > 0.0);
        for v in b.state_cooldowns.values_mut() {
            *v = (*v - dt).max(0.0);
        }
        b.state_cooldowns.retain(|_, v| *v > 0.0);
        b.since_interaction = (b.since_interaction + dt).min(1_000_000.0);
        b.break_offer_cooldown = (b.break_offer_cooldown - dt).max(0.0);
        b.prank_lie_timer = (b.prank_lie_timer - dt).max(0.0);
        let mut expired = false;
        if let Some(p) = b.pending_timer_offer.as_mut() {
            p.remaining -= dt;
            if p.remaining <= 0.0 {
                expired = true;
            }
        }
        expired
    };
    if offer_expired {
        if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
            b.pending_timer_offer = None;
        }
    }

    // Work-desire roll (6.2).
    let roll = match world.get_mut::<CharacterBrain>(entity) {
        Some(mut b) => {
            b.work_roll_timer -= dt;
            b.work_roll_timer <= 0.0
        }
        None => false,
    };
    if roll {
        let interval = rng_range(world, profile.work.roll_interval).max(1.0);
        let wants = {
            let mut rng = world.resource_mut::<RngRes>();
            rng.chance(profile.work.chance)
        };
        let range = if wants {
            profile.work.want_range
        } else {
            profile.work.no_want_range
        };
        let desire = rng_range(world, range).clamp(0.0, 100.0);
        if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
            b.work_roll_timer = interval;
        }
        set_need(world, entity, "work_desire", desire);
        emit(
            world,
            GameEvent::WorkDesireRolled {
                instance_id: identity.instance_id.clone(),
                wants,
                desire,
            },
        );
    }

    // Idle mutter.
    let mutter = match world.get_mut::<CharacterBrain>(entity) {
        Some(mut b) => {
            b.idle_mutter_timer -= dt;
            b.idle_mutter_timer <= 0.0
        }
        None => false,
    };
    if mutter {
        let interval = rng_range(world, profile.idle_mutter_interval).max(3.0);
        let quiet = match world.get_mut::<CharacterBrain>(entity) {
            Some(mut b) => {
                b.idle_mutter_timer = interval;
                b.state == CharacterState::Idle
                    && b.pending_drink.is_none()
                    && b.break_offer.is_none()
                    && b.pending_timer_offer.is_none()
            }
            None => false,
        };
        if quiet {
            let _ = say(
                world,
                entity,
                "idle_mutter",
                SpeechTone::Normal,
                false,
                None,
            );
        }
    }

    // Automatic break offers.
    if settings.auto_break_offers {
        let tuning = settings.break_frequency.tuning(&profile.breaks);
        let interval = tuning.auto_interval_secs;
        if interval > 0.0 {
            let fire = match world.get_mut::<CharacterBrain>(entity) {
                Some(mut b) => {
                    b.auto_break_timer -= dt;
                    if b.auto_break_timer <= 0.0 {
                        b.auto_break_timer = interval;
                        true
                    } else {
                        false
                    }
                }
                None => false,
            };
            if fire {
                let free = world
                    .get::<CharacterBrain>(entity)
                    .map(|b| b.is_free_for_offer())
                    .unwrap_or(false);
                if free {
                    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                        b.pending_timer_offer = Some(PendingTimerOffer {
                            remaining: profile.breaks.pending_timeout.max(1.0),
                            label: None,
                        });
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Main behavior tick
// ---------------------------------------------------------------------------------------------

/// Advances the FSM of every character.
pub fn behavior_system(world: &mut World, dt: f32) {
    for entity in character_entities(world) {
        behavior_character(world, entity, dt);
    }
}

fn behavior_character(world: &mut World, entity: Entity, dt: f32) {
    let defs = definitions(world);
    let Some(pack_id) = pack_id_of(world, entity) else {
        return;
    };
    let Some(pack) = defs.pack(&pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
        return;
    };

    // Advance the state clock. Characters with a pending drink are driven by the drinking system.
    let (state, state_time, state_duration, has_offer, pending) =
        match world.get_mut::<CharacterBrain>(entity) {
            Some(mut b) => {
                b.state_time += dt;
                (
                    b.state,
                    b.state_time,
                    b.state_duration,
                    b.break_offer.is_some(),
                    b.pending_drink.is_some(),
                )
            }
            None => return,
        };
    if pending {
        return;
    }

    let irritation = world
        .get::<Needs>(entity)
        .map(|n| n.get("irritation"))
        .unwrap_or(0.0);
    let level = IrritationLevel::from_value(irritation, profile.irritation_thresholds);

    // Very irritated -> Angry (unless he is in the middle of an active break offer).
    if state != CharacterState::Angry
        && level == IrritationLevel::VeryIrritated
        && !(state == CharacterState::Interacting && has_offer)
    {
        enter_angry(world, entity, &identity, profile);
        return;
    }

    match state {
        CharacterState::Angry => {
            if irritation < profile.anger_exit_threshold {
                // Hysteresis: calm down only below `anger_exit_threshold`.
                let delay = rng_f32(world, 0.7, 1.4);
                if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                    b.walk_target = None;
                    b.walk_option = None;
                    b.current_option = None;
                    b.state_duration = 0.0;
                    b.decision_timer = delay;
                }
                set_state(world, entity, CharacterState::Idle);
                if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                    b.decision_timer = delay;
                    b.state_duration = 0.0;
                }
                return;
            }
            // Pranks are paused while he lies on the floor (`prank_lie_timer > 0`).
            let lying = world
                .get::<CharacterBrain>(entity)
                .map(|b| b.prank_lie_timer > 0.0)
                .unwrap_or(false);
            if lying {
                return;
            }
            let fire = match world.get_mut::<CharacterBrain>(entity) {
                Some(mut b) => {
                    b.prank_timer -= dt;
                    b.prank_timer <= 0.0
                }
                None => false,
            };
            if fire {
                let interval = rng_range(world, profile.pranks.interval).max(0.5);
                if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                    b.prank_timer = interval;
                }
                perform_prank(world, entity, &identity, &pack_id);
            }
            return;
        }
        CharacterState::Idle => {
            let decision = match world.get_mut::<CharacterBrain>(entity) {
                Some(mut b) => {
                    b.decision_timer -= dt;
                    b.decision_timer
                }
                None => return,
            };
            if decision <= 0.0 {
                choose_action(world, entity, &identity, &pack_id);
                let state_now = world
                    .get::<CharacterBrain>(entity)
                    .map(|b| b.state)
                    .unwrap_or(CharacterState::Idle);
                if state_now != CharacterState::Idle {
                    return;
                }
            }
        }
        CharacterState::Walking => {
            // Advanced by `movement_system` (wander / break offer) or the drinking system.
            return;
        }
        _ => {
            let expired = if state == CharacterState::Drinking {
                state_duration <= 0.0 || state_time >= state_duration
            } else {
                state_duration > 0.0 && state_time >= state_duration
            };
            if expired {
                finish_state(world, entity, &identity, &pack_id, state);
                return;
            }
        }
    }

    // Break offers start only from free states.
    maybe_launch_offer(world, entity, &identity, &pack_id);
}

/// `CharacterBrain::is_free_for_offer` helper (kept here to avoid polluting the core data model).
trait OfferAvailability {
    fn is_free_for_offer(&self) -> bool;
}

impl OfferAvailability for CharacterBrain {
    fn is_free_for_offer(&self) -> bool {
        self.pending_drink.is_none()
            && self.break_offer.is_none()
            && self.pending_timer_offer.is_none()
            && self.break_offer_cooldown <= 0.0
            && matches!(
                self.state,
                CharacterState::Idle
                    | CharacterState::Walking
                    | CharacterState::Playing
                    | CharacterState::Resting
                    | CharacterState::Begging
            )
    }
}

fn enter_angry(
    world: &mut World,
    entity: Entity,
    identity: &CharacterIdentity,
    profile: &BehaviorProfile,
) {
    let initial = rng_range(world, profile.pranks.initial_delay).max(0.1);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.begging_episode = false;
        b.walk_target = None;
        b.walk_option = None;
        b.current_option = None;
        b.state_duration = 0.0;
        b.decision_timer = 0.0;
        b.prank_timer = initial;
        b.break_offer = None;
    }
    set_state(world, entity, CharacterState::Angry);
    emit(
        world,
        GameEvent::CharacterAngry {
            instance_id: identity.instance_id.clone(),
            level: IrritationLevel::VeryIrritated,
        },
    );
    let _ = say(world, entity, "angry", SpeechTone::Angry, false, None);
}

/// Finishes a timed state and returns the character to `Idle`.
fn finish_state(
    world: &mut World,
    entity: Entity,
    identity: &CharacterIdentity,
    pack_id: &str,
    old_state: CharacterState,
) {
    let defs = definitions(world);
    let Some(pack) = defs.pack(pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let settings = world.resource::<GameSettings>().clone();
    let tuning = settings.break_frequency.tuning(&profile.breaks);

    // Completed activity sessions feed the habits/memory system (Working is covered by
    // WorkCompleted below so it is not counted twice).
    if matches!(
        old_state,
        CharacterState::Playing
            | CharacterState::Resting
            | CharacterState::Sleeping
            | CharacterState::Begging
    ) {
        personality_sys::enqueue_observation(
            world,
            &identity.instance_id,
            Observation::Activity(old_state),
        );
    }

    if old_state == CharacterState::Working {
        personality_sys::enqueue_observation(
            world,
            &identity.instance_id,
            Observation::WorkCompleted,
        );
        emit(
            world,
            GameEvent::WorkCompleted {
                instance_id: identity.instance_id.clone(),
            },
        );
        set_need(world, entity, "work_desire", profile.work.completion_work_desire);
    }

    let (begging_episode, queue_empty, break_offer, current_option) =
        match world.get::<CharacterBrain>(entity) {
            Some(b) => (
                b.begging_episode,
                b.drink_queue.is_empty(),
                b.break_offer.clone(),
                b.current_option,
            ),
            None => return,
        };

    let mut say_beg_ignored = false;
    if old_state == CharacterState::Begging {
        if begging_episode && queue_empty {
            add_irritation(world, entity, profile.begging.ignored_irritation);
            emit(
                world,
                GameEvent::BegIgnored {
                    instance_id: identity.instance_id.clone(),
                },
            );
            personality_sys::enqueue_observation(
                world,
                &identity.instance_id,
                Observation::Ignored {
                    request: "drink".to_string(),
                },
            );
            say_beg_ignored = true;
        }
        if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
            b.begging_episode = false;
        }
    }

    let mut say_break_ignored = false;
    if old_state == CharacterState::Interacting && break_offer.is_some() {
        if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
            b.break_offer = None;
            b.break_offer_cooldown = tuning.cooldown_secs.max(0.0);
            b.clear_bubbles();
        }
        emit(
            world,
            GameEvent::BreakOfferEnded {
                instance_id: identity.instance_id.clone(),
                accepted: false,
            },
        );
        personality_sys::enqueue_observation(
            world,
            &identity.instance_id,
            Observation::Ignored {
                request: "break".to_string(),
            },
        );
        say_break_ignored = true;
    }

    let cooldown = current_option
        .and_then(|idx| profile.options.get(idx))
        .and_then(|opt| opt.cooldown_secs)
        .unwrap_or_else(|| {
            profile
                .cooldowns
                .get(&old_state)
                .copied()
                .unwrap_or(0.0)
        })
        .max(0.0);
    let delay = rng_f32(world, 0.6, 1.4);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        if cooldown > 0.0 {
            b.state_cooldowns.insert(old_state, cooldown);
        }
        b.current_option = None;
        b.walk_target = None;
        b.walk_option = None;
        b.walk_elapsed = 0.0;
        b.walk_purpose = WalkPurpose::Wander;
        b.state_duration = 0.0;
        b.decision_timer = delay;
    }
    set_state(world, entity, CharacterState::Idle);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.state_duration = 0.0;
        b.decision_timer = delay;
    }
    if say_beg_ignored {
        let _ = say(world, entity, "beg_ignored", SpeechTone::Angry, true, None);
    }
    if say_break_ignored {
        let _ = say(world, entity, "break_ignored", SpeechTone::Normal, true, None);
    }
}

// ---------------------------------------------------------------------------------------------
// Action selection
// ---------------------------------------------------------------------------------------------

struct FactorInputs<'a> {
    pack: &'a CharacterPack,
    personality: &'a Personality,
    mood: &'a MoodState,
    relationship: &'a Relationship,
    habits: &'a Habits,
    memories: &'a MemoryBank,
    social: &'a SocialState,
    environment_context: &'a desktop_kents_core::EnvironmentContext,
    environment_settings: &'a desktop_kents_core::EnvironmentSettings,
    pending_window_approach: bool,
    now: f64,
    hour: f32,
}

fn collect_weighted_candidates(
    profile: &BehaviorProfile,
    needs: &Needs,
    cooldowns: &std::collections::BTreeMap<CharacterState, f32>,
    recent: &[usize],
    inputs: Option<&FactorInputs<'_>>,
) -> (Vec<(usize, f32)>, Vec<CandidateTrace>, f32) {
    let mut candidates: Vec<(usize, f32)> = Vec::new();
    let mut traces: Vec<CandidateTrace> = Vec::new();
    let mut total = 0.0_f32;
    for (idx, opt) in profile.options.iter().enumerate() {
        if cooldowns.get(&opt.state).copied().unwrap_or(0.0) > 0.0 {
            continue;
        }
        if !opt
            .conditions
            .iter()
            .all(|c| c.is_satisfied(needs.get(&c.need)))
        {
            continue;
        }
        let mut w = opt.weight;
        if !w.is_finite() || w <= 0.0 {
            continue;
        }
        let mut need_mod = 1.0_f32;
        for m in &opt.modifiers {
            if m.applies(needs.get(&m.need)) {
                w *= m.factor;
                need_mod *= m.factor;
            }
        }
        let mut factors = match inputs {
            Some(inp) => {
                let mut f = personality_sys::state_factors(
                    inp.pack,
                    inp.personality,
                    inp.mood,
                    inp.relationship,
                    inp.habits,
                    inp.memories,
                    inp.social,
                    opt.state,
                    inp.now,
                    inp.hour,
                );
                f.environment = crate::environment::behavior_factor(
                    &inp.pack.definition,
                    inp.environment_context,
                    inp.environment_settings,
                    opt.state,
                    inp.pending_window_approach,
                );
                f
            }
            None => WeightFactors::neutral(),
        };
        if !factors.environment.is_finite() {
            factors.environment = 1.0;
        }
        w *= factors.total();
        let repeats = recent.iter().filter(|i| **i == idx).count() as i32;
        if repeats > 0 {
            w *= profile.repeat_penalty.max(0.0).powi(repeats);
        }
        if !need_mod.is_finite() {
            need_mod = 1.0;
        }
        if w.is_finite() && w > 0.0 {
            // Safe bounds: a final weight can never be zero/negative/infinite.
            w = w.clamp(1e-4, 1_000_000.0);
            traces.push(CandidateTrace {
                state: opt.state,
                base_weight: opt.weight,
                need_modifier: need_mod,
                personality: factors.personality,
                mood: factors.mood,
                relationship: factors.relationship,
                habit: factors.habit,
                memory: factors.memory,
                routine: factors.routine,
                social: factors.social,
                environment: factors.environment,
                final_weight: w,
                selected: false,
            });
            candidates.push((idx, w));
            total += w;
        }
    }
    (candidates, traces, total)
}

fn choose_action(world: &mut World, entity: Entity, identity: &CharacterIdentity, pack_id: &str) {
    let defs = definitions(world);
    let Some(pack) = defs.pack(pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let def = &pack.definition;
    let (cooldowns, recent, needs) =
        match (world.get::<CharacterBrain>(entity), world.get::<Needs>(entity)) {
            (Some(b), Some(n)) => (b.state_cooldowns.clone(), b.recent_options.clone(), n.clone()),
            _ => return,
        };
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
    let memories = world.get::<MemoryBank>(entity).cloned().unwrap_or_default();
    let social = world
        .get::<SocialState>(entity)
        .cloned()
        .unwrap_or_else(|| SocialState::from_config(&def.social));
    let now = world
        .get_resource::<WorldClock>()
        .map(|c| c.time)
        .unwrap_or(0.0);
    let hour = personality_sys::local_hour(world);
    let diagnostics = personality_sys::diagnostics_enabled(world);
    let environment_context = world
        .get_resource::<desktop_kents_core::EnvironmentContext>()
        .cloned()
        .unwrap_or_default();
    let environment_settings = world.resource::<GameSettings>().environment.clone();
    let window_pose = world
        .get::<desktop_kents_core::WindowPose>(entity)
        .cloned()
        .unwrap_or_default();
    let pending_window_approach = window_pose.pending_approach && !window_pose.active;

    let inputs = FactorInputs {
        pack,
        personality: &personality,
        mood: &mood,
        relationship: &relationship,
        habits: &habits,
        memories: &memories,
        social: &social,
        environment_context: &environment_context,
        environment_settings: &environment_settings,
        pending_window_approach,
        now,
        hour,
    };
    let (mut candidates, mut trace_candidates, mut total) =
        collect_weighted_candidates(profile, &needs, &cooldowns, &recent, Some(&inputs));
    let mut fallback = false;
    if candidates.is_empty() || !(total.is_finite() && total > 0.0) {
        // Anti-zero fallback: retry with neutral personality/mood/memory/habit/routine factors
        // (needs conditions/modifiers, cooldowns and anti-repetition still apply).
        fallback = true;
        let retry = collect_weighted_candidates(profile, &needs, &cooldowns, &recent, None);
        candidates = retry.0;
        trace_candidates = retry.1;
        total = retry.2;
    }

    if candidates.is_empty() || !(total.is_finite() && total > 0.0) {
        let trace = DecisionTrace {
            time: now,
            chosen: None,
            fallback,
            candidates: trace_candidates,
        };
        if let Some(mut slot) = world.get_mut::<DecisionTrace>(entity) {
            *slot = trace;
        } else {
            world.entity_mut(entity).insert(trace);
        }
        let delay = rng_f32(world, 0.8, 1.6);
        if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
            b.decision_timer = delay;
            b.state_duration = 0.0;
            b.current_option = None;
        }
        return;
    }

    let mut roll = rng_unit(world) * total;
    let mut chosen_pos = candidates.len() - 1;
    for (pos, (_, w)) in candidates.iter().enumerate() {
        if roll < *w {
            chosen_pos = pos;
            break;
        }
        roll -= *w;
    }
    if let Some(t) = trace_candidates.get_mut(chosen_pos) {
        t.selected = true;
    }
    let chosen = candidates[chosen_pos].0;

    let trace = DecisionTrace {
        time: now,
        chosen: profile.options.get(chosen).map(|o| o.state),
        fallback,
        candidates: trace_candidates.clone(),
    };
    if let Some(mut slot) = world.get_mut::<DecisionTrace>(entity) {
        *slot = trace.clone();
    } else {
        world.entity_mut(entity).insert(trace.clone());
    }
    if diagnostics {
        if let Some(c) = trace.candidates.iter().find(|c| c.selected) {
            tracing::info!(
                target: "personality",
                instance = %identity.instance_id,
                state = ?c.state,
                base = c.base_weight,
                needs = c.need_modifier,
                personality = c.personality,
                mood = c.mood,
                relationship = c.relationship,
                habit = c.habit,
                memory = c.memory,
                routine = c.routine,
                social = c.social,
                environment = c.environment,
                final_weight = c.final_weight,
                fallback,
                "action chosen"
            );
        }
    }

    // Anti-repetition memory.
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.recent_options.push(chosen);
        let memory = profile.recent_memory;
        if memory == 0 {
            b.recent_options.clear();
        } else if b.recent_options.len() > memory {
            let overflow = b.recent_options.len() - memory;
            b.recent_options.drain(..overflow);
        }
    }

    let opt = &profile.options[chosen];
    let state = opt.state;
    let range = opt.duration.unwrap_or_else(|| {
        profile
            .state_durations
            .get(&state)
            .copied()
            .unwrap_or([2.0, 4.0])
    });
    let duration = rng_range(world, range).max(0.15);

    // Work refusal check (6.2): tired or irritated characters refuse to work.
    if state == CharacterState::Working {
        let energy = needs.get("energy");
        let irritation = needs.get("irritation");
        if energy < profile.work.refuse_energy_below
            || irritation > profile.work.refuse_irritation_above
        {
            set_need(world, entity, "work_desire", profile.work.refuse_work_desire);
            emit(
                world,
                GameEvent::RefusedWork {
                    instance_id: identity.instance_id.clone(),
                },
            );
            let cd = opt
                .cooldown_secs
                .unwrap_or_else(|| profile.cooldowns.get(&state).copied().unwrap_or(0.0))
                .max(0.0);
            let delay = rng_f32(world, 0.9, 1.6);
            if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                if cd > 0.0 {
                    b.state_cooldowns.insert(CharacterState::Working, cd);
                }
                b.current_option = None;
                b.decision_timer = delay;
                b.state_duration = 0.0;
            }
            let _ = say(world, entity, "refuse_work", SpeechTone::Angry, true, None);
            return;
        }
    }

    if state == CharacterState::Idle {
        if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
            b.state_time = 0.0;
            b.state_duration = duration;
            b.decision_timer = duration;
            b.current_option = Some(chosen);
        }
        return;
    }
    start_action(world, entity, pack_id, chosen, state, duration);
}

fn start_action(
    world: &mut World,
    entity: Entity,
    pack_id: &str,
    option_idx: usize,
    state: CharacterState,
    duration: f32,
) {
    let defs = definitions(world);
    let Some(pack) = defs.pack(pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let geo = geometry(world);

    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.walk_target = None;
        b.walk_option = None;
        b.walk_elapsed = 0.0;
        b.walk_purpose = WalkPurpose::Wander;
        b.current_option = Some(option_idx);
        b.decision_timer = 0.0;
    }
    set_state(world, entity, state);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.state_duration = duration;
    }

    match state {
        CharacterState::Walking => {
            let half_w = pack.definition.sprite.width * 0.5 * geo.world_scale;
            let pos = world.get::<Position>(entity).copied().unwrap_or_default();
            // A pending Window Interaction request targets a specific window anchor, but only
            // the FSM's own choice of `Walking` starts the approach (no forced state change).
            if let Some((ax, _ay)) =
                crate::environment::take_window_approach_target(world, entity, pack_id)
            {
                let target = geo.clamp_x(ax, half_w);
                let speed = geo.px(profile.movement.walk_speed).max(1.0);
                let travel = ((target - pos.x()).abs() / speed + 1.5).max(1.5);
                if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                    b.walk_target = Some(target);
                    b.walk_purpose = WalkPurpose::WindowPerch;
                    b.walk_elapsed = 0.0;
                    b.walk_option = Some(option_idx);
                    // The approach must not time out before reaching a distant window.
                    b.state_duration = b.state_duration.max(travel);
                }
                return;
            }
            let range = [
                profile.movement.min_walk_distance,
                profile.movement.max_walk_distance,
            ];
            let dist = geo.px(rng_range(world, range).max(0.0));
            let dir = if {
                let mut rng = world.resource_mut::<RngRes>();
                rng.chance(0.5)
            } {
                1.0
            } else {
                -1.0
            };
            let mut target = geo.clamp_x(pos.x() + dir * dist, half_w);
            if (target - pos.x()).abs() < geo.px(6.0) {
                target = geo.clamp_x(pos.x() - dir * dist, half_w);
            }
            if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                b.walk_target = Some(target);
                b.walk_purpose = WalkPurpose::Wander;
                b.walk_elapsed = 0.0;
                b.walk_option = Some(option_idx);
            }
        }
        CharacterState::Begging => {
            let hungry = world
                .get::<Needs>(entity)
                .map(|n| n.get("satiety"))
                .unwrap_or(100.0)
                < profile.begging.hunger_threshold;
            let hungry_phrase = hungry
                && {
                    let mut rng = world.resource_mut::<RngRes>();
                    rng.chance(profile.begging.hungry_phrase_chance)
                };
            let first = if hungry_phrase {
                "begging_hungry"
            } else {
                "begging"
            };
            let said = say(world, entity, first, SpeechTone::Begging, true, None);
            if said.is_none() && hungry_phrase {
                let _ = say(world, entity, "begging", SpeechTone::Begging, true, None);
            }
            if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                b.begging_episode = true;
            }
        }
        CharacterState::Working => {
            let _ = say(world, entity, "work", SpeechTone::Happy, true, None);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------
// Walking & break offer flow
// ---------------------------------------------------------------------------------------------

/// Moves walking characters along the floor and resolves arrivals / timeouts.
pub fn movement_system(world: &mut World, dt: f32) {
    let geo = geometry(world);
    for entity in character_entities(world) {
        // Perched characters sit above a window top border; floor glue and walking do not apply.
        if crate::environment::window_pose_is_perched(world, entity) {
            continue;
        }
        // Everyone else stays glued to the floor of the monitor under their feet.
        if let Some(pos) = world.get::<Position>(entity).copied() {
            let floor = geo.floor_y_at(pos.x());
            if (pos.y() - floor).abs() > 0.001 {
                if let Some(mut p) = world.get_mut::<Position>(entity) {
                    p.0.y = floor;
                }
            }
        }
        let defs = definitions(world);
        let Some(pack_id) = pack_id_of(world, entity) else {
            continue;
        };
        let Some(pack) = defs.pack(&pack_id) else {
            continue;
        };
        let profile = &pack.definition.behavior;
        let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
            continue;
        };
        let Some(pos) = world.get::<Position>(entity).copied() else {
            continue;
        };
        let Some((state, pending, target, purpose, state_time, state_duration)) =
            world.get::<CharacterBrain>(entity).map(|b| {
                (
                    b.state,
                    b.pending_drink.is_some(),
                    b.walk_target,
                    b.walk_purpose,
                    b.state_time,
                    b.state_duration,
                )
            })
        else {
            continue;
        };
        if state != CharacterState::Walking || pending {
            continue;
        }
        let Some(target) = target else {
            finish_walk_to_idle(world, entity, &pack_id, false);
            continue;
        };
        let half_w = pack.definition.sprite.width * 0.5 * geo.world_scale;
        let dx = target - pos.x();
        let dist = dx.abs();
        let eps = geo.px(profile.movement.arrival_epsilon.max(0.5)).max(0.5);
        if dist <= eps {
            let nx = geo.clamp_x(target, half_w);
            let ny = geo.floor_y_at(nx);
            if let Some(mut p) = world.get_mut::<Position>(entity) {
                p.0.x = nx;
                p.0.y = ny;
            }
            if let Some(mut v) = world.get_mut::<Velocity>(entity) {
                v.0.x = 0.0;
            }
            match purpose {
                WalkPurpose::Wander => {
                    emit(
                        world,
                        GameEvent::CharacterMoved {
                            instance_id: identity.instance_id.clone(),
                            x: nx,
                            y: ny,
                        },
                    );
                    finish_walk_to_idle(world, entity, &pack_id, true);
                }
                WalkPurpose::BreakOffer => {
                    emit(
                        world,
                        GameEvent::CharacterMoved {
                            instance_id: identity.instance_id.clone(),
                            x: nx,
                            y: ny,
                        },
                    );
                    begin_break_offer(world, entity, &identity, &pack_id);
                }
                WalkPurpose::FetchDrink => {
                    finish_walk_to_idle(world, entity, &pack_id, false);
                }
                WalkPurpose::WindowPerch => {
                    emit(
                        world,
                        GameEvent::CharacterMoved {
                            instance_id: identity.instance_id.clone(),
                            x: nx,
                            y: ny,
                        },
                    );
                    finish_walk_to_idle(world, entity, &pack_id, false);
                    crate::environment::activate_window_pose(world, entity, &pack_id);
                }
            }
            continue;
        }

        let dir = dx.signum();
        let speed = geo.px(profile.movement.walk_speed).max(1.0);
        let mut nx = pos.x() + dir * speed * dt;
        if (dir > 0.0 && nx > target) || (dir < 0.0 && nx < target) {
            nx = target;
        }
        nx = geo.clamp_x(nx, half_w);
        let ny = geo.floor_y_at(nx);
        if let Some(mut p) = world.get_mut::<Position>(entity) {
            p.0.x = nx;
            p.0.y = ny;
        }
        if let Some(mut v) = world.get_mut::<Velocity>(entity) {
            v.0.x = dir * speed;
        }
        let current_facing = world.get::<Facing>(entity).copied().unwrap_or_default();
        let new_facing = Facing::from_dx(target - nx).unwrap_or(current_facing);
        if let Some(mut f) = world.get_mut::<Facing>(entity) {
            *f = new_facing;
        }
        if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
            b.walk_elapsed += dt;
        }

        let timeout = profile.movement.walk_timeout.max(0.5);
        let timed_out = world
            .get::<CharacterBrain>(entity)
            .map(|b| {
                b.walk_elapsed > timeout || (state_duration > 0.0 && state_time >= state_duration)
            })
            .unwrap_or(false);
        if timed_out {
            match purpose {
                WalkPurpose::WindowPerch => {
                    crate::environment::release_window_pose(world, entity);
                    finish_walk_to_idle(world, entity, &pack_id, false);
                }
                WalkPurpose::BreakOffer => {
                    let tuning = world
                        .resource::<GameSettings>()
                        .break_frequency
                        .tuning(&profile.breaks);
                    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                        b.break_offer = None;
                        b.break_offer_cooldown = tuning.cooldown_secs.max(1.0);
                        b.walk_target = None;
                        b.walk_purpose = WalkPurpose::Wander;
                        b.walk_elapsed = 0.0;
                        b.current_option = None;
                        b.state_duration = 0.0;
                        b.decision_timer = 0.8;
                    }
                    set_state(world, entity, CharacterState::Idle);
                    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                        b.decision_timer = 0.8;
                        b.state_duration = 0.0;
                    }
                    if let Some(mut v) = world.get_mut::<Velocity>(entity) {
                        v.0.x = 0.0;
                    }
                }
                _ => finish_walk_to_idle(world, entity, &pack_id, true),
            }
        }
    }
}

fn finish_walk_to_idle(world: &mut World, entity: Entity, pack_id: &str, apply_cooldown: bool) {
    let defs = definitions(world);
    let Some(pack) = defs.pack(pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let (option, purpose) = match world.get::<CharacterBrain>(entity) {
        Some(b) => (b.walk_option.or(b.current_option), b.walk_purpose),
        None => return,
    };
    let cooldown = if apply_cooldown && purpose == WalkPurpose::Wander {
        option
            .and_then(|i| profile.options.get(i))
            .and_then(|o| o.cooldown_secs)
            .unwrap_or_else(|| {
                profile
                    .cooldowns
                    .get(&CharacterState::Walking)
                    .copied()
                    .unwrap_or(0.0)
            })
            .max(0.0)
    } else {
        0.0
    };
    let delay = rng_f32(world, 0.6, 1.3);
    if apply_cooldown && purpose == WalkPurpose::Wander {
        let iid = world
            .get::<CharacterIdentity>(entity)
            .map(|i| i.instance_id.clone());
        if let Some(iid) = iid {
            personality_sys::enqueue_observation(
                world,
                &iid,
                Observation::Activity(CharacterState::Walking),
            );
        }
    }
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        if cooldown > 0.0 && purpose == WalkPurpose::Wander {
            b.state_cooldowns
                .insert(CharacterState::Walking, cooldown);
        }
        b.current_option = None;
        b.walk_option = None;
        b.walk_target = None;
        b.walk_purpose = WalkPurpose::Wander;
        b.walk_elapsed = 0.0;
        b.state_duration = 0.0;
        b.decision_timer = delay;
    }
    set_state(world, entity, CharacterState::Idle);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.state_duration = 0.0;
        b.decision_timer = delay;
    }
    if let Some(mut v) = world.get_mut::<Velocity>(entity) {
        v.0.x = 0.0;
    }
}

fn maybe_launch_offer(
    world: &mut World,
    entity: Entity,
    identity: &CharacterIdentity,
    pack_id: &str,
) {
    let defs = definitions(world);
    let Some(pack) = defs.pack(pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let geo = geometry(world);
    let Some((state, offer, cooldown, busy, offer_active, pos)) =
        world.get::<CharacterBrain>(entity).map(|b| {
            (
                b.state,
                b.pending_timer_offer.clone(),
                b.break_offer_cooldown,
                b.pending_drink.is_some(),
                b.break_offer.is_some(),
                world.get::<Position>(entity).copied().unwrap_or_default().0,
            )
        })
    else {
        return;
    };
    if offer_active || busy || cooldown > 0.0 {
        return;
    }
    let Some(offer) = offer else {
        return;
    };
    if !matches!(
        state,
        CharacterState::Idle
            | CharacterState::Playing
            | CharacterState::Resting
            | CharacterState::Begging
    ) {
        return;
    }
    if offer.remaining <= 0.0 {
        if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
            b.pending_timer_offer = None;
        }
        return;
    }
    let label = offer.label.clone();
    if label.is_some() {
        let tuning = world
            .resource::<GameSettings>()
            .break_frequency
            .tuning(&profile.breaks);
        let ok = {
            let mut rng = world.resource_mut::<RngRes>();
            rng.chance(tuning.chance)
        };
        if !ok {
            if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                b.pending_timer_offer = None;
            }
            return;
        }
    }
    let cursor_x = world.resource::<PointerState>().cursor.x;
    let half_w = pack.definition.sprite.width * 0.5 * geo.world_scale;
    let target = if cursor_x.is_finite() {
        geo.clamp_x(cursor_x, half_w)
    } else {
        pos.x
    };
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.pending_timer_offer = None;
        b.break_offer = Some(BreakOffer { timer_label: label });
        b.begging_episode = false;
        b.walk_target = Some(target);
        b.walk_purpose = WalkPurpose::BreakOffer;
        b.walk_elapsed = 0.0;
        b.walk_option = None;
        b.current_option = None;
        b.decision_timer = 0.0;
    }
    set_state(world, entity, CharacterState::Walking);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.state_duration = profile.breaks.walk_timeout.max(1.0);
    }
    let _ = identity;
}

fn begin_break_offer(
    world: &mut World,
    entity: Entity,
    identity: &CharacterIdentity,
    pack_id: &str,
) {
    let defs = definitions(world);
    let Some(pack) = defs.pack(pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let Some(offer) = world
        .get::<CharacterBrain>(entity)
        .and_then(|b| b.break_offer.clone())
    else {
        return;
    };
    let duration = profile.breaks.offer_duration.max(1.0);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.walk_target = None;
        b.walk_option = None;
        b.walk_elapsed = 0.0;
        b.walk_purpose = WalkPurpose::Wander;
        b.current_option = None;
        b.decision_timer = 0.0;
        b.begging_episode = false;
        b.clear_bubbles();
    }
    set_state(world, entity, CharacterState::Interacting);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.state_duration = duration;
    }
    if let Some(mut v) = world.get_mut::<Velocity>(entity) {
        v.0.x = 0.0;
    }
    let phrase = say(
        world,
        entity,
        "break_offers",
        SpeechTone::Normal,
        true,
        None,
    )
    .unwrap_or_else(|| {
        let fallback = DEFAULT_BREAK_OFFER_PHRASE.to_string();
        show_bubble(world, entity, fallback.clone(), SpeechTone::Normal);
        fallback
    });
    emit(
        world,
        GameEvent::BreakOffered {
            instance_id: identity.instance_id.clone(),
            timer_label: offer.timer_label,
            phrase,
        },
    );
}

/// Accepts an active break offer, rewarding the character with a `Resting` session.
pub fn accept_break_offer(world: &mut World, entity: Entity) {
    let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
        return;
    };
    let defs = definitions(world);
    let Some(pack) = defs.pack(&identity.pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let Some((state, offer)) = world
        .get::<CharacterBrain>(entity)
        .map(|b| (b.state, b.break_offer.clone()))
    else {
        return;
    };
    if state != CharacterState::Interacting {
        return;
    }
    let Some(offer) = offer else {
        return;
    };
    let tuning = world
        .resource::<GameSettings>()
        .break_frequency
        .tuning(&profile.breaks);
    let range = profile
        .state_durations
        .get(&CharacterState::Resting)
        .copied()
        .unwrap_or([4.0, 7.0]);
    let duration = rng_range(world, range).max(0.5);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.break_offer = None;
        b.break_offer_cooldown = tuning.cooldown_secs.max(0.0);
        b.since_interaction = 0.0;
        b.begging_episode = false;
        b.walk_target = None;
        b.current_option = None;
        b.state_duration = duration;
        b.decision_timer = 0.0;
        b.clear_bubbles();
    }
    emit(
        world,
        GameEvent::BreakOfferEnded {
            instance_id: identity.instance_id.clone(),
            accepted: true,
        },
    );
    emit(
        world,
        GameEvent::CharacterInteracted {
            instance_id: identity.instance_id.clone(),
            kind: InteractionKind::BreakOffer,
            detail: offer.timer_label,
        },
    );
    personality_sys::enqueue_observation(
        world,
        &identity.instance_id,
        Observation::BreakAccepted,
    );
    set_state(world, entity, CharacterState::Resting);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.state_duration = duration;
    }
    let _ = say(
        world,
        entity,
        "break_accepted",
        SpeechTone::Happy,
        true,
        None,
    );
}

// ---------------------------------------------------------------------------------------------
// Pranks (Angry state) — everything below is purely virtual overlay content
// ---------------------------------------------------------------------------------------------

fn perform_prank(world: &mut World, entity: Entity, identity: &CharacterIdentity, pack_id: &str) {
    let defs = definitions(world);
    let Some(pack) = defs.pack(pack_id) else {
        return;
    };
    let pranks = &pack.definition.behavior.pranks;
    let geo = geometry(world);

    let existing_icons = entities_with::<FakeIcon>(world).len() as u32;
    let fake_slots = pranks.max_fake_icons.saturating_sub(existing_icons);
    let can_fake = fake_slots > 0 && !pranks.icon_labels.is_empty();

    let mut candidates: Vec<(&str, f32)> = Vec::new();
    let mut total = 0.0_f32;
    for (key, weight) in &pranks.weights {
        if !(weight.is_finite() && *weight > 0.0) {
            continue;
        }
        if key == "fake_icons" && !can_fake {
            continue;
        }
        candidates.push((key.as_str(), *weight));
        total += *weight;
    }
    if candidates.is_empty() || total <= 0.0 {
        return;
    }
    let mut acc = rng_unit(world) * total;
    let mut chosen = candidates[candidates.len() - 1].0;
    for (key, weight) in &candidates {
        if acc < *weight {
            chosen = key;
            break;
        }
        acc -= *weight;
    }

    match chosen {
        "move_bottle" => prank_move_bottles(world, entity, identity, &pack_id, &geo),
        "lie_down" => prank_lie_down(world, entity, identity, pranks.lie_duration),
        "bubble_storm" => prank_bubble_storm(world, entity, identity, &pranks.bubble_texts),
        "fake_icons" => {
            prank_fake_icons(world, entity, identity, pack_id, fake_slots, &geo);
        }
        "litter" => prank_litter(world, entity, identity, pack_id, &pack.definition.behavior.pranks.litter_items, &geo),
        _ => {}
    }
    if matches!(
        chosen,
        "move_bottle" | "lie_down" | "bubble_storm" | "fake_icons" | "litter"
    ) {
        personality_sys::enqueue_observation(
            world,
            &identity.instance_id,
            Observation::Prank,
        );
    }
}

fn prank_move_bottles(
    world: &mut World,
    entity: Entity,
    identity: &CharacterIdentity,
    _pack_id: &str,
    geo: &WorldGeometry,
) {
    let mut bottles: Vec<Entity> = Vec::new();
    for ie in item_entities(world) {
        let Some(item) = world.get::<Item>(ie) else {
            continue;
        };
        if !item.is_active() || item.dragged {
            continue;
        }
        let Some((_pack, def)) = item_def(world, &item.def_id) else {
            continue;
        };
        if def.has_tag("bottle") {
            bottles.push(ie);
        }
    }
    if bottles.is_empty() {
        for ie in item_entities(world) {
            let Some(item) = world.get::<Item>(ie) else {
                continue;
            };
            if !item.is_active() || item.dragged {
                continue;
            }
            let Some((_pack, def)) = item_def(world, &item.def_id) else {
                continue;
            };
            if def.is_trash() {
                bottles.push(ie);
            }
        }
    }
    let count = bottles.len().min(3);
    let mut picked = Vec::with_capacity(count);
    let mut pool = bottles;
    for _ in 0..count {
        let idx = {
            let mut rng = world.resource_mut::<RngRes>();
            rng.index(pool.len())
        };
        picked.push(pool.remove(idx));
    }
    let mut moved = 0u32;
    for ie in picked {
        let (dir, vx, vy) = {
            let mut rng = world.resource_mut::<RngRes>();
            let dir = if rng.chance(0.5) { 1.0 } else { -1.0 };
            (dir, rng.f32(120.0, 260.0), rng.f32(260.0, 420.0))
        };
        if let Some(mut v) = world.get_mut::<Velocity>(ie) {
            v.0.x = dir * geo.px(vx);
            v.0.y = -geo.px(vy);
        }
        if let Some(mut item) = world.get_mut::<Item>(ie) {
            item.on_ground = false;
        }
        moved += 1;
    }
    emit(
        world,
        GameEvent::PrankPerformed {
            instance_id: identity.instance_id.clone(),
            prank: "move_bottle".to_string(),
            details: format!("бутылок: {moved}"),
        },
    );
    if moved > 0 {
        let _ = say(world, entity, "prank_bottles", SpeechTone::Happy, false, None);
    }
}

fn prank_lie_down(
    world: &mut World,
    entity: Entity,
    identity: &CharacterIdentity,
    lie_duration: [f32; 2],
) {
    let lie = rng_range(world, lie_duration).max(0.5);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.prank_lie_timer = lie;
    }
    emit(
        world,
        GameEvent::PrankPerformed {
            instance_id: identity.instance_id.clone(),
            prank: "lie_down".to_string(),
            details: format!("{lie:.1} с"),
        },
    );
    let _ = say(world, entity, "prank_lie", SpeechTone::Normal, false, None);
}

fn prank_bubble_storm(
    world: &mut World,
    entity: Entity,
    identity: &CharacterIdentity,
    texts: &[String],
) {
    if texts.is_empty() {
        return;
    }
    let count = 3 + {
        let mut rng = world.resource_mut::<RngRes>();
        rng.index(3)
    };
    let mut bubbles = Vec::with_capacity(count);
    for _ in 0..count {
        let text = {
            let mut rng = world.resource_mut::<RngRes>();
            texts[rng.index(texts.len())].clone()
        };
        let secs = crate::util::bubble_duration(&text);
        bubbles.push(Bubble::new(text, SpeechTone::Angry, secs));
    }
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.clear_bubbles();
        for bubble in bubbles {
            b.push_bubble(bubble);
        }
    }
    emit(
        world,
        GameEvent::PrankPerformed {
            instance_id: identity.instance_id.clone(),
            prank: "bubble_storm".to_string(),
            details: format!("реплик: {count}"),
        },
    );
}

fn prank_fake_icons(
    world: &mut World,
    entity: Entity,
    identity: &CharacterIdentity,
    pack_id: &str,
    free_slots: u32,
    geo: &WorldGeometry,
) {
    let defs = definitions(world);
    let Some(pack) = defs.pack(pack_id) else {
        return;
    };
    let pranks = &pack.definition.behavior.pranks;
    if pranks.icon_labels.is_empty() || free_slots == 0 {
        return;
    }
    let labels = &pranks.icon_labels;
    let ttl_range = pranks.fake_icon_ttl;
    let char_x = world
        .get::<Position>(entity)
        .map(|p| p.x())
        .unwrap_or_else(|| geo.monitors()[0].x);
    let monitor = &geo.monitors()[geo.monitor_index_at(char_x)];
    let cell_w = geo.px(FAKE_ICON_CELL_W_BASE);
    let cell_h = geo.px(FAKE_ICON_CELL_H_BASE);
    let area_x0 = monitor.x + geo.px(8.0);
    let area_x1 = (monitor.x + monitor.w - geo.px(8.0) - cell_w).max(area_x0);
    let area_y0 = monitor.y + geo.px(10.0);
    let area_y1 = (monitor.y + geo.px(10.0) + geo.px(250.0).min(monitor.h * 0.4))
        .min(monitor.y + monitor.h - cell_h - geo.px(10.0))
        .max(area_y0);

    let existing: Vec<Vec2> = entities_with::<FakeIcon>(world)
        .into_iter()
        .filter_map(|e| world.get::<Position>(e).map(|p| p.0))
        .collect();

    let want = 1 + {
        let mut rng = world.resource_mut::<RngRes>();
        rng.index(2)
    };
    let count = (want as u32).min(free_slots) as usize;
    let mut added: Vec<Vec2> = Vec::with_capacity(count);
    let mut used_labels: Vec<String> = Vec::new();
    for _ in 0..count {
        let label = {
            let mut rng = world.resource_mut::<RngRes>();
            labels[rng.index(labels.len())].clone()
        };
        let ttl = rng_range(world, ttl_range).clamp(1.0, 60.0);
        let mut spot = Vec2::new((area_x0 + area_x1) * 0.5, area_y0);
        for _attempt in 0..12 {
            let candidate = {
                let mut rng = world.resource_mut::<RngRes>();
                Vec2::new(rng.f32(area_x0, area_x1), rng.f32(area_y0, area_y1))
            };
            spot = candidate;
            let clash_old = existing.iter().any(|e| {
                (e.x - candidate.x).abs() < cell_w * 0.9 && (e.y - candidate.y).abs() < cell_h * 0.9
            });
            let clash_new = added.iter().any(|e| {
                (e.x - candidate.x).abs() < cell_w * 0.9 && (e.y - candidate.y).abs() < cell_h * 0.9
            });
            if !clash_old && !clash_new {
                break;
            }
        }
        added.push(spot);
        used_labels.push(label.clone());
        let style = FakeIconStyle::from_label(&label);
        world.spawn((
            FakeIcon {
                label,
                style,
                ttl,
                total_ttl: ttl,
            },
            Position::new(spot.x, spot.y),
        ));
    }
    let spawned = added.len() as u32;
    emit(
        world,
        GameEvent::VirtualIconsSpawned {
            instance_id: identity.instance_id.clone(),
            count: spawned,
        },
    );
    emit(
        world,
        GameEvent::PrankPerformed {
            instance_id: identity.instance_id.clone(),
            prank: "fake_icons".to_string(),
            details: used_labels.join(", "),
        },
    );
    let _ = say(world, entity, "prank_icons", SpeechTone::Happy, false, None);
}

fn prank_litter(
    world: &mut World,
    entity: Entity,
    identity: &CharacterIdentity,
    _pack_id: &str,
    litter_items: &[String],
    geo: &WorldGeometry,
) {
    let defs = definitions(world);
    let valid: Vec<ItemDef> = litter_items
        .iter()
        .filter_map(|id| defs.item(id).map(|r| r.def.clone()))
        .collect();
    if valid.is_empty() {
        return;
    }
    let pos = world.get::<Position>(entity).copied().unwrap_or_default();
    let count = 1 + {
        let mut rng = world.resource_mut::<RngRes>();
        rng.index(2)
    };
    let mut spawned_defs = Vec::new();
    for _ in 0..count {
        let (def_id, dx, vx_abs, vy_abs) = {
            let mut rng = world.resource_mut::<RngRes>();
            let def = &valid[rng.index(valid.len())];
            let dx = rng.f32(-14.0, 14.0);
            let vx = rng.f32(30.0, 90.0);
            let vy = rng.f32(130.0, 230.0);
            let dir = if rng.chance(0.5) { 1.0 } else { -1.0 };
            (def.id.clone(), dx, dir * vx, vy)
        };
        let x = geo.clamp_x(pos.x() + geo.px(dx), geo.px(8.0));
        let y = geo.floor_y_at(x) - geo.px(16.0);
        let params = SpawnItem {
            def_id: def_id.clone(),
            x,
            y,
            vx: geo.px(vx_abs),
            vy: -geo.px(vy_abs),
            on_ground: false,
            given_for: None,
            source: ItemSource::Prank,
        };
        if let Some((_e, item_id)) = spawn_item(world, params) {
            emit(
                world,
                GameEvent::ItemCreated {
                    item_id,
                    def_id: def_id.clone(),
                    source: ItemSource::Prank.as_str().to_string(),
                },
            );
            spawned_defs.push(def_id);
        }
    }
    emit(
        world,
        GameEvent::PrankPerformed {
            instance_id: identity.instance_id.clone(),
            prank: "litter".to_string(),
            details: format!("предметов: {}", spawned_defs.len()),
        },
    );
    if !spawned_defs.is_empty() {
        let _ = say(world, entity, "prank_litter", SpeechTone::Normal, false, None);
    }
}

// Keep imports referenced so warning noise stays low across feature edits.
#[allow(dead_code)]
fn _unused(_: &Rect, _: &CharacterBrain) {}
