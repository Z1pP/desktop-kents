//! Command system: turns user/platform [`GameCommand`] messages into world changes.

use crate::behavior;
use crate::drinking;
use crate::personality::{self as personality_sys, Observation};
use crate::resources::{RngRes, Timers};
use crate::util;
use crate::util::{
    add_irritation, character_by_instance, character_entities, clamp_x, definitions, emit,
    geometry, item_by_instance, say, set_state, spawn_item, tone_for_category, SpawnItem,
};
use bevy_ecs::entity::Entity;
use bevy_ecs::message::Messages;
use bevy_ecs::world::World;
use desktop_kents_core::characters::CharacterDefinition;
use desktop_kents_core::components::{
    CharacterBrain, CharacterIdentity, Facing, Item, ItemSource, PendingDrinkPhase,
    PendingTimerOffer, Position, Velocity, WalkPurpose,
};
use desktop_kents_core::needs::Needs;
use desktop_kents_core::state::{CharacterState, InteractionKind, IrritationLevel, SpeechTone};
use desktop_kents_core::{GameCommand, GameEvent, GameSettings};

/// Maximum number of drinks a character can queue through repeated "Дать напиток" clicks.
pub const MAX_DRINK_QUEUE: usize = 8;

/// Drains all queued commands and executes them in order.
pub fn command_system(world: &mut World) {
    let commands: Vec<GameCommand> =
        world.resource_scope::<Messages<GameCommand>, _>(|_, mut msgs| msgs.drain().collect());
    for cmd in commands {
        handle_command(world, cmd);
    }
}

/// Executes a single command immediately.
pub fn handle_command(world: &mut World, cmd: GameCommand) {
    match cmd {
        GameCommand::SpawnCharacter { pack_id, x } => {
            if let Err(err) = spawn_character(world, &pack_id, x) {
                tracing::warn!("spawn character failed: {err}");
            }
        }
        GameCommand::RemoveCharacter { instance_id } => remove_character(world, &instance_id),
        GameCommand::GiveDrink {
            instance_id,
            item_def,
        } => give_drink(world, &instance_id, &item_def),
        GameCommand::Talk { instance_id } => social_interaction(world, &instance_id, SocialKind::Talk),
        GameCommand::Pet { instance_id } => social_interaction(world, &instance_id, SocialKind::Pet),
        GameCommand::Feed { instance_id } => social_interaction(world, &instance_id, SocialKind::Feed),
        GameCommand::MoveCharacter { instance_id, x } => move_character(world, &instance_id, x),
        GameCommand::StartTimer {
            label,
            duration_secs,
        } => start_timer(world, &label, duration_secs),
        GameCommand::CancelTimer { id } => cancel_timer(world, &id),
        GameCommand::AcceptBreakOffer { instance_id } => {
            if let Some(entity) = character_by_instance(world, &instance_id) {
                behavior::accept_break_offer(world, entity);
            }
        }
        GameCommand::TriggerAutoOffer { instance_id } => {
            if let Some(entity) = character_by_instance(world, &instance_id) {
                let defs = definitions(world);
                let timeout = match util::pack_id_of(world, entity) {
                    Some(id) => defs
                        .pack(&id)
                        .map(|p| p.definition.behavior.breaks.pending_timeout)
                        .unwrap_or(45.0),
                    None => 45.0,
                };
                if let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) {
                    if brain.break_offer.is_none() {
                        brain.pending_timer_offer = Some(PendingTimerOffer {
                            remaining: timeout,
                            label: None,
                        });
                    }
                }
            }
        }
        GameCommand::RejectRequest {
            instance_id,
            request,
        } => {
            if character_by_instance(world, &instance_id).is_some() {
                personality_sys::enqueue_observation(
                    world,
                    &instance_id,
                    Observation::Rejected { request },
                );
            }
        }
        GameCommand::ResetCharacterHistory { instance_id } => {
            if let Some(entity) = character_by_instance(world, &instance_id) {
                personality_sys::reset_character_history(world, entity);
            }
        }
        GameCommand::WindowInteraction { instance_id, mode } => {
            if let Some(entity) = character_by_instance(world, &instance_id) {
                crate::environment::request_window_interaction(world, entity, mode, true);
            }
        }
    }
}

/// Spawns a character from a registered pack at `x` (or a random free spot). Returns the entity.
pub fn spawn_character(
    world: &mut World,
    pack_id: &str,
    x: Option<f32>,
) -> Result<Entity, String> {
    let defs = definitions(world);
    let pack = defs
        .pack(pack_id)
        .ok_or_else(|| format!("unknown character pack '{pack_id}'"))?;
    let definition: CharacterDefinition = pack.definition.clone();
    drop(defs);

    let geo = geometry(world);
    let settings = world.resource::<GameSettings>().clone();
    let scale = geo.world_scale;
    let half_w = definition.sprite.width * 0.5 * scale;

    let existing = character_entities(world);
    let is_first = existing.is_empty();

    // Random spot when no explicit x is given: spread across monitors, away from the bin and
    // (softly) from other characters.
    let x = match x {
        Some(x) if x.is_finite() => geo.clamp_x(x, half_w),
        _ => {
            let mut best = geo.bounds().center().x;
            let mut best_score = f32::NEG_INFINITY;
            let monitors: Vec<_> = geo.monitors().to_vec();
            for _ in 0..12 {
                let m = &monitors[{
                    let mut rng = world.resource_mut::<RngRes>();
                    rng.index(monitors.len())
                }];
                let lo = m.x + half_w + geo.px(18.0);
                let hi = m.x + m.w - half_w - geo.px(92.0);
                let candidate = if hi > lo {
                    let mut rng = world.resource_mut::<RngRes>();
                    rng.f32(lo, hi)
                } else {
                    m.x + m.w * 0.5
                };
                let mut min_dist = f32::INFINITY;
                for e in &existing {
                    if let Some(pos) = world.get::<Position>(*e) {
                        min_dist = min_dist.min((pos.x() - candidate).abs());
                    }
                }
                if min_dist > best_score {
                    best_score = min_dist;
                    best = candidate;
                }
                if min_dist > geo.px(90.0) {
                    break;
                }
            }
            geo.clamp_x(best, half_w)
        }
    };
    let y = geo.floor_y_at(x);

    // Unique display name: append a number when another character of the same name exists.
    let base_name = definition.name.clone();
    let mut name = base_name.clone();
    let existing_names: Vec<String> = existing
        .iter()
        .filter_map(|e| world.get::<CharacterIdentity>(*e).map(|i| i.name.clone()))
        .collect();
    if existing_names.iter().any(|n| n == &name) {
        let mut n = 2;
        loop {
            let candidate = format!("{base_name} {n}");
            if !existing_names.iter().any(|existing| existing == &candidate) {
                name = candidate;
                break;
            }
            n += 1;
        }
    }

    let profile = &definition.behavior;
    let mut brain = CharacterBrain::default();
    {
        let mut rng = world.resource_mut::<RngRes>();
        let idle_range = profile
            .state_durations
            .get(&CharacterState::Idle)
            .copied()
            .unwrap_or([2.0, 5.0]);
        brain.decision_timer = rng.f32(idle_range[0], idle_range[1]).clamp(0.3, 6.0);
        brain.idle_mutter_timer = rng.range(profile.idle_mutter_interval).max(2.0);
        brain.prank_timer = rng.range(profile.pranks.initial_delay).max(0.1);
        brain.work_roll_timer = profile.work_desire_initial.max(1.0);
        let tuning = settings.break_frequency.tuning(&profile.breaks);
        brain.auto_break_timer = tuning.auto_interval_secs.max(0.0);
    }
    brain.state_duration = brain.decision_timer;
    let mut needs = Needs::from_definitions(&definition.needs);
    needs.ensure_definitions(&definition.needs);
    let irritation = needs.get("irritation");
    brain.last_irritation_level =
        IrritationLevel::from_value(irritation, profile.irritation_thresholds).as_u8();

    let facing = {
        let mut rng = world.resource_mut::<RngRes>();
        if rng.chance(0.5) {
            Facing::Right
        } else {
            Facing::Left
        }
    };

    let identity = CharacterIdentity {
        instance_id: desktop_kents_core::new_instance_id("kent"),
        pack_id: pack_id.to_string(),
        name,
    };
    let instance_id = identity.instance_id.clone();
    let (personality, mood, relationship, memories, habits, social) =
        personality_sys::fresh_components(&definition);
    let (window_pose, environment_reaction) =
        crate::environment::fresh_environment_components();

    let entity = world
        .spawn((
            identity,
            Position::new(x, y),
            Velocity::default(),
            facing,
            brain,
            needs,
            personality,
            mood,
            relationship,
            memories,
            habits,
            social,
            desktop_kents_core::personality::DecisionTrace::default(),
            window_pose,
            environment_reaction,
        ))
        .id();

    emit(
        world,
        GameEvent::CharacterSpawned {
            instance_id,
            pack_id: pack_id.to_string(),
            name: definition.name.clone(),
        },
    );

    if is_first {
        let _ = say(world, entity, "greeting", SpeechTone::Happy, true, None);
    }
    Ok(entity)
}

/// Removes a character; an in-progress drink is interrupted without losing the item.
pub fn remove_character(world: &mut World, instance_id: &str) {
    let Some(entity) = character_by_instance(world, instance_id) else {
        return;
    };
    let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
        return;
    };
    let pending = world
        .get::<CharacterBrain>(entity)
        .and_then(|b| b.pending_drink.clone());
    let pos = world.get::<Position>(entity).copied().unwrap_or_default();
    let facing = world.get::<Facing>(entity).copied().unwrap_or_default();

    if let Some(pending) = pending {
        match pending.phase {
            PendingDrinkPhase::Placed => {
                if let Some(item_entity) = item_by_instance(world, &pending.item_instance) {
                    if let Some(mut item) = world.get_mut::<Item>(item_entity) {
                        item.given_for = None;
                    }
                }
            }
            PendingDrinkPhase::Consuming => {
                // The drink was already picked up (item despawned); put an equivalent item back.
                let geo = geometry(world);
                let x = geo.clamp_x(pos.x() + facing.dir() * geo.px(18.0), geo.px(10.0));
                let params = SpawnItem {
                    def_id: pending.def_id.clone(),
                    x,
                    y: geo.floor_y_at(x) - geo.px(6.0),
                    vx: facing.dir() * geo.px(35.0),
                    vy: -geo.px(110.0),
                    on_ground: false,
                    given_for: None,
                    source: ItemSource::Manual,
                };
                if let Some((_e, item_id)) = spawn_item(world, params) {
                    emit(
                        world,
                        GameEvent::ItemCreated {
                            item_id,
                            def_id: pending.def_id.clone(),
                            source: ItemSource::Manual.as_str().to_string(),
                        },
                    );
                }
            }
        }
        emit(
            world,
            GameEvent::DrinkInterrupted {
                instance_id: identity.instance_id.clone(),
                drink: pending.def_id,
                reason: "character_removed".to_string(),
            },
        );
    }

    world.despawn(entity);
    emit(
        world,
        GameEvent::CharacterRemoved {
            instance_id: identity.instance_id,
            name: identity.name,
        },
    );
}

fn give_drink(world: &mut World, instance_id: &str, item_def: &str) {
    let Some(entity) = character_by_instance(world, instance_id) else {
        return;
    };
    let defs = definitions(world);
    let Some(registered) = defs.item(item_def) else {
        tracing::warn!("GiveDrink: unknown item '{item_def}'");
        return;
    };
    if !(registered.def.is_drink() && registered.def.can_be_given()) {
        tracing::warn!("GiveDrink: item '{item_def}' is not a giveable drink");
        return;
    }
    let item_name = registered.def.name.clone();
    let def_id = registered.def.id.clone();
    drop(defs);

    let defs = crate::util::definitions(world);
    let Some(pack_id) = util::pack_id_of(world, entity) else {
        return;
    };
    let Some(pack) = defs.pack(&pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;

    let state = {
        let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) else {
            return;
        };
        if brain.drink_queue.len() >= MAX_DRINK_QUEUE {
            return;
        }
        brain.drink_queue.push_back(def_id.clone());
        brain.since_interaction = 0.0;
        brain.state
    };

    emit(
        world,
        GameEvent::CharacterInteracted {
            instance_id: instance_id.to_string(),
            kind: InteractionKind::GiveDrink,
            detail: Some(item_name.clone()),
        },
    );
    emit(
        world,
        GameEvent::UserInteracted {
            instance_id: instance_id.to_string(),
            kind: InteractionKind::GiveDrink,
            detail: Some(item_name.clone()),
        },
    );
    emit(
        world,
        GameEvent::UserGaveItem {
            instance_id: instance_id.to_string(),
            item_def: def_id.clone(),
            item_name: item_name.clone(),
        },
    );
    personality_sys::enqueue_observation(
        world,
        instance_id,
        Observation::GiveDrink {
            def_id: def_id.clone(),
            item_name: item_name.clone(),
        },
    );

    // Calming effect when a drink is given to a begging / angry character.
    let mut reduction = 0.0_f32;
    {
        let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) else {
            return;
        };
        if brain.state == CharacterState::Angry {
            reduction += profile.begging.fulfilled_irritation
                + profile.give_while_angry_irritation;
        }
        if brain.state == CharacterState::Begging || brain.begging_episode {
            reduction += profile.begging.fulfilled_irritation;
            brain.begging_episode = false;
        }
        // An unanswered break offer is cancelled softly by `drink_queue_system` on the next step
        // (it clears the offer and emits `BreakOfferEnded`).
    }
    if state == CharacterState::Angry || reduction > 0.0 {
        add_irritation(world, entity, -reduction);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SocialKind {
    Talk,
    Pet,
    Feed,
}

fn social_interaction(world: &mut World, instance_id: &str, kind: SocialKind) {
    let Some(entity) = character_by_instance(world, instance_id) else {
        return;
    };
    let defs = crate::util::definitions(world);
    let Some(pack_id) = util::pack_id_of(world, entity) else {
        return;
    };
    let Some(pack) = defs.pack(&pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let (effects, category, interaction) = match kind {
        SocialKind::Talk => (&profile.talk_effect, "talk", InteractionKind::Talk),
        SocialKind::Pet => (&profile.pet_effect, "pet", InteractionKind::Pet),
        SocialKind::Feed => (&profile.feed_effect, "feed", InteractionKind::Feed),
    };

    if let Some(mut needs) = world.get_mut::<Needs>(entity) {
        needs.apply_deltas(&pack.definition.needs, effects);
    }
    emit(
        world,
        GameEvent::CharacterInteracted {
            instance_id: instance_id.to_string(),
            kind: interaction,
            detail: None,
        },
    );
    emit(
        world,
        GameEvent::UserInteracted {
            instance_id: instance_id.to_string(),
            kind: interaction,
            detail: None,
        },
    );
    let observation = match kind {
        SocialKind::Talk => Observation::Talk,
        SocialKind::Pet => {
            emit(
                world,
                GameEvent::UserPetCharacter {
                    instance_id: instance_id.to_string(),
                },
            );
            Observation::Pet
        }
        SocialKind::Feed => Observation::Feed,
    };
    personality_sys::enqueue_observation(world, instance_id, observation);

    let tone = tone_for_category(category);
    let _ = say(world, entity, category, tone, true, None);

    // Feeding ends a begging episode without the "ignored" penalty; any direct interaction also
    // acknowledges the character so he does not feel ignored.
    let interacting_range = profile
        .state_durations
        .get(&CharacterState::Interacting)
        .copied()
        .unwrap_or([1.6, 2.4]);
    let duration = {
        let mut rng = world.resource_mut::<RngRes>();
        rng.f32(interacting_range[0], interacting_range[1]).max(0.3)
    };
    // A direct interaction acknowledges the character, so a begging episode ends without the
    // "ignored" penalty. Without an in-progress drink or break offer he plays the reaction
    // animation (Interacting) and the behavior selector resumes afterwards.
    let can_react = match world.get_mut::<CharacterBrain>(entity) {
        Some(mut brain) => {
            brain.since_interaction = 0.0;
            brain.begging_episode = false;
            let can = brain.pending_drink.is_none() && brain.break_offer.is_none();
            if can {
                brain.walk_target = None;
                brain.walk_option = None;
                brain.current_option = None;
            }
            can
        }
        None => false,
    };
    if can_react {
        set_state(world, entity, CharacterState::Interacting);
        if let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) {
            brain.state_duration = duration;
            brain.decision_timer = duration;
        }
    }
}

fn move_character(world: &mut World, instance_id: &str, x: f32) {
    if !x.is_finite() {
        return;
    }
    let Some(entity) = character_by_instance(world, instance_id) else {
        return;
    };
    let defs = crate::util::definitions(world);
    let Some(pack_id) = util::pack_id_of(world, entity) else {
        return;
    };
    let Some(pack) = defs.pack(&pack_id) else {
        return;
    };
    let geo = geometry(world);
    let half_w = pack.definition.sprite.width * 0.5 * geo.world_scale;
    let nx = geo.clamp_x(x, half_w);
    let ny = geo.floor_y_at(nx);

    // Relocating interrupts a drink without losing the item.
    drinking::interrupt_drink(world, entity, "moved", true);

    if let Some(mut pos) = world.get_mut::<Position>(entity) {
        pos.0.x = nx;
        pos.0.y = ny;
    }
    if let Some(mut vel) = world.get_mut::<Velocity>(entity) {
        vel.0 = desktop_kents_core::geometry::Vec2::ZERO;
    }
    if let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) {
        brain.walk_target = None;
        brain.walk_elapsed = 0.0;
        brain.walk_purpose = WalkPurpose::Wander;
        brain.since_interaction = 0.0;
        if brain.state == CharacterState::Walking {
            brain.state = CharacterState::Idle;
            brain.state_time = 0.0;
            brain.state_duration = 0.0;
            brain.decision_timer = 0.8;
        }
        if let Some(offer) = brain.break_offer.take() {
            let _ = offer;
            brain.break_offer_cooldown = pack.definition.behavior.breaks.cooldown_normal.max(1.0);
        }
    }
    emit(
        world,
        GameEvent::CharacterTeleported {
            instance_id: instance_id.to_string(),
            x: nx,
            y: ny,
        },
    );
    emit(
        world,
        GameEvent::CharacterInteracted {
            instance_id: instance_id.to_string(),
            kind: InteractionKind::Drag,
            detail: None,
        },
    );
    emit(
        world,
        GameEvent::UserInteracted {
            instance_id: instance_id.to_string(),
            kind: InteractionKind::Drag,
            detail: None,
        },
    );
    personality_sys::enqueue_observation(
        world,
        instance_id,
        Observation::Interacted {
            kind: InteractionKind::Drag,
            detail: None,
        },
    );
}

fn start_timer(world: &mut World, label: &str, duration_secs: f32) {
    let (id, normalized_label, duration) = {
        let mut timers = world.resource_mut::<Timers>();
        let id = timers.add(label, duration_secs);
        let timer = timers
            .active
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .expect("just added timer");
        (id, timer.label, timer.duration_secs)
    };
    emit(
        world,
        GameEvent::TimerStarted {
            id,
            label: normalized_label,
            duration_secs: duration,
        },
    );
}

fn cancel_timer(world: &mut World, id: &str) {
    let removed = world.resource_mut::<Timers>().cancel(id);
    if let Some(timer) = removed {
        emit(
            world,
            GameEvent::TimerCancelled {
                id: timer.id,
                label: timer.label,
            },
        );
    }
}

/// Helper for tests and UI: clamps a character x to the world bounds using its sprite width.
pub fn clamp_character_x(world: &World, pack_id: &str, x: f32) -> Option<f32> {
    let defs = definitions(world);
    let pack = defs.pack(pack_id)?;
    let half_w =
        pack.definition.sprite.width * 0.5 * world.resource::<desktop_kents_core::WorldGeometry>().world_scale;
    Some(clamp_x(world, x, half_w))
}

