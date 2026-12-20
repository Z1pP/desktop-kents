//! Fixed-step simulation orchestration: runs every engine system in a deterministic order, turns
//! finished timers into break-offer requests and drains the event bus into the event log.

use crate::behavior;
use crate::commands;
use crate::drinking;
use crate::environment;
use crate::items;
use crate::needs_sys;
use crate::personality;
use crate::pointer;
use crate::resources::{Timers, WorldClock};
use crate::util::{character_entities, definitions, emit, pack_id_of};
use bevy_ecs::entity::Entity;
use bevy_ecs::message::Messages;
use bevy_ecs::world::World;
use desktop_kents_core::components::{CharacterBrain, PendingTimerOffer};
use desktop_kents_core::state::CharacterState;
use desktop_kents_core::{EventLog, GameEvent};

/// Runs one simulation step of length `dt` seconds.
pub fn step_world(world: &mut World, dt: f32) {
    if !(dt.is_finite() && dt > 0.0) {
        return;
    }
    world.resource_mut::<WorldClock>().time += dt as f64;

    commands::command_system(world);
    timers_system(world, dt);
    environment::environment_system(world, dt);
    personality::observation_system(world);
    personality::mood_system(world, dt);
    personality::memory_system(world, dt);
    personality::habits_system(world, dt);
    environment::environment_reaction_system(world, dt);
    behavior::passive_system(world, dt);
    drinking::drink_queue_system(world, dt);
    needs_sys::needs_system(world, dt);
    personality::social_initiative_system(world, dt);
    behavior::behavior_system(world, dt);
    behavior::movement_system(world, dt);
    environment::window_interaction_system(world, dt);
    drinking::drinking_system(world, dt);
    items::item_physics_system(world, dt);
    items::transient_system(world, dt);
    pointer::refresh_hover(world);
    event_log_system(world);
}

/// Ticks user timers; each finished timer emits `TimerFinished` and requests a break offer from
/// the first available character (in deterministic entity order).
pub fn timers_system(world: &mut World, dt: f32) {
    let finished = world.resource_mut::<Timers>().tick(dt);
    for timer in finished {
        emit(
            world,
            GameEvent::TimerFinished {
                id: timer.id.clone(),
                label: timer.label.clone(),
            },
        );
        assign_timer_offer(world, timer.label);
    }
}

fn is_available_for_timer_offer(brain: &CharacterBrain) -> bool {
    brain.break_offer.is_none()
        && brain.pending_drink.is_none()
        && brain.state != CharacterState::Angry
        && brain.state != CharacterState::Drinking
        && brain.walk_purpose != desktop_kents_core::components::WalkPurpose::BreakOffer
}

fn assign_timer_offer(world: &mut World, label: String) {
    for e in character_entities(world) {
        let available = world
            .get::<CharacterBrain>(e)
            .map(is_available_for_timer_offer)
            .unwrap_or(false);
        if !available {
            continue;
        }
        let timeout = pending_timeout_for(world, e);
        if let Some(mut brain) = world.get_mut::<CharacterBrain>(e) {
            brain.pending_timer_offer = Some(PendingTimerOffer {
                remaining: timeout,
                label: Some(label),
            });
        }
        return;
    }
}

fn pending_timeout_for(world: &World, entity: Entity) -> f32 {
    let defs = definitions(world);
    let Some(pack_id) = pack_id_of(world, entity) else {
        return 45.0;
    };
    defs.pack(&pack_id)
        .map(|p| p.definition.behavior.breaks.pending_timeout.max(1.0))
        .unwrap_or(45.0)
}

/// Drains all queued `GameEvent` messages into the bounded [`EventLog`] resource.
pub fn event_log_system(world: &mut World) {
    let events: Vec<GameEvent> =
        world.resource_scope::<Messages<GameEvent>, _>(|_, mut msgs| msgs.drain().collect());
    if events.is_empty() {
        return;
    }
    let time = world.resource::<WorldClock>().time;
    let mut log = world.resource_mut::<EventLog>();
    for event in &events {
        log.push(time, event);
    }
}
