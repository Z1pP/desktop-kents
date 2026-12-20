//! Drinking flow (7.3): give -> item appears -> walk -> pick up -> consume animation -> need
//! effects -> empty bottle waste. Interruptions never duplicate or lose the item.

use crate::personality::{self as personality_sys, Observation};
use crate::resources::RngRes;
use crate::util::{
    character_entities, definitions, emit, geometry, item_by_instance, pack_id_of, say, set_state,
    spawn_item, SpawnItem,
};
use bevy_ecs::entity::Entity;
use bevy_ecs::world::World;
use desktop_kents_core::components::{
    CharacterBrain, CharacterIdentity, Facing, Item, ItemSource, PendingDrink, PendingDrinkPhase,
    Position, Velocity, WalkPurpose,
};
use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::needs::Needs;
use desktop_kents_core::state::{CharacterState, SpeechTone};
use desktop_kents_core::{GameEvent, GameSettings};

/// Starts the next queued drink for every character that is free and has one waiting.
pub fn drink_queue_system(world: &mut World, _dt: f32) {
    for entity in character_entities(world) {
        start_next_drink(world, entity);
    }
}

fn start_next_drink(world: &mut World, entity: Entity) {
    let Some(pack_id) = pack_id_of(world, entity) else {
        return;
    };
    let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
        return;
    };
    let defs = definitions(world);
    let Some(pack) = defs.pack(&pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let geo = geometry(world);

    let Some((busy, state, has_offer, queue_empty)) = world.get::<CharacterBrain>(entity).map(|b| {
        (
            b.pending_drink.is_some(),
            b.state,
            b.break_offer.is_some(),
            b.drink_queue.is_empty(),
        )
    }) else {
        return;
    };
    if busy || queue_empty {
        return;
    }
    if has_offer && state == CharacterState::Interacting {
        // Giving a drink cancels an unanswered break offer softly.
        let tuning = world
            .resource::<GameSettings>()
            .break_frequency
            .tuning(&profile.breaks);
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
    }

    // Pop entries until a valid giveable drink definition is found.
    let mut next_def: Option<(String, f32)> = None;
    loop {
        let def_id = match world.get_mut::<CharacterBrain>(entity) {
            Some(mut b) => b.drink_queue.pop_front(),
            None => None,
        };
        let Some(def_id) = def_id else {
            break;
        };
        let Some(reg) = defs.item(&def_id) else {
            continue;
        };
        if !(reg.def.is_drink() && reg.def.can_be_given()) {
            continue;
        }
        let Some(consumable) = &reg.def.consumable else {
            continue;
        };
        next_def = Some((reg.def.id.clone(), consumable.duration_secs.max(0.1)));
        break;
    }
    let Some((def_id, duration)) = next_def else {
        return;
    };

    let pos = world.get::<Position>(entity).copied().unwrap_or_default();
    let facing = world.get::<Facing>(entity).copied().unwrap_or_default();
    let item_half = defs
        .item(&def_id)
        .map(|r| r.def.size[0] * 0.5 * geo.world_scale)
        .unwrap_or(geo.px(5.0));
    let spawn_x = geo.clamp_x(
        pos.x() + facing.dir() * geo.px(profile.drinking.give_offset),
        item_half,
    );
    let floor = geo.floor_y_at(spawn_x);
    let spawn_y = floor - geo.px(18.0);
    let params = SpawnItem {
        def_id: def_id.clone(),
        x: spawn_x,
        y: spawn_y,
        vx: facing.dir() * geo.px(55.0),
        vy: -geo.px(170.0),
        on_ground: false,
        given_for: Some(identity.instance_id.clone()),
        source: ItemSource::Given,
    };
    let Some((_item_entity, item_id)) = spawn_item(world, params) else {
        return;
    };
    emit(
        world,
        GameEvent::ItemCreated {
            item_id: item_id.clone(),
            def_id: def_id.clone(),
            source: ItemSource::Given.as_str().to_string(),
        },
    );

    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.pending_drink = Some(PendingDrink {
            def_id,
            item_instance: item_id,
            phase: PendingDrinkPhase::Placed,
            target_pos: Vec2::new(spawn_x, floor),
            duration,
            remaining: duration,
        });
        b.walk_target = Some(spawn_x);
        b.walk_purpose = WalkPurpose::FetchDrink;
        b.walk_elapsed = 0.0;
        b.walk_option = None;
        b.current_option = None;
        b.decision_timer = 0.0;
        b.begging_episode = false;
        b.state_duration = 0.0;
    }
    set_state(world, entity, CharacterState::Walking);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.walk_target = Some(spawn_x);
        b.walk_purpose = WalkPurpose::FetchDrink;
        b.walk_elapsed = 0.0;
        b.state_duration = 0.0;
    }
}

/// Advances all in-progress drinks (seeking the item on the floor and consuming it).
pub fn drinking_system(world: &mut World, dt: f32) {
    for entity in character_entities(world) {
        drinking_character(world, entity, dt);
    }
}

fn drinking_character(world: &mut World, entity: Entity, dt: f32) {
    let Some(pack_id) = pack_id_of(world, entity) else {
        return;
    };
    let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
        return;
    };
    let defs = definitions(world);
    let Some(pack) = defs.pack(&pack_id) else {
        return;
    };
    let profile = &pack.definition.behavior;
    let geo = geometry(world);
    let Some(pending) = world
        .get::<CharacterBrain>(entity)
        .and_then(|b| b.pending_drink.clone())
    else {
        return;
    };

    match pending.phase {
        PendingDrinkPhase::Placed => {
            let Some(item_entity) = item_by_instance(world, &pending.item_instance) else {
                interrupt_drink(world, entity, "lost", false);
                return;
            };
            let Some((active, item_pos, dragged, on_ground)) =
                (match (world.get::<Item>(item_entity), world.get::<Position>(item_entity)) {
                    (Some(it), Some(p)) => Some((it.is_active(), p.0, it.dragged, it.on_ground)),
                    _ => None,
                })
            else {
                interrupt_drink(world, entity, "lost", false);
                return;
            };
            if !active {
                // The user threw the drink into the trash bin while the character was walking.
                interrupt_drink(world, entity, "trashed", false);
                return;
            }
            if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                if let Some(p) = b.pending_drink.as_mut() {
                    p.target_pos = item_pos;
                }
            }
            let Some(pos) = world.get::<Position>(entity).copied() else {
                return;
            };
            let facing = world.get::<Facing>(entity).copied().unwrap_or_default();
            let half_w = pack.definition.sprite.width * 0.5 * geo.world_scale;
            let pickup_r = geo.px(profile.drinking.pickup_distance.max(6.0)).max(6.0);

            // Keep the FSM consistent: fetching a drink is a `Walking` state.
            if world.get::<CharacterBrain>(entity).map(|b| b.state) != Some(CharacterState::Walking)
            {
                set_state(world, entity, CharacterState::Walking);
                if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                    b.state_duration = 0.0;
                    b.walk_purpose = WalkPurpose::FetchDrink;
                }
            }

            let dx = item_pos.x - pos.x();
            let dist = dx.abs();

            if dragged {
                // Wait until the user puts the item down; face it.
                let nf = Facing::from_dx(dx).unwrap_or(facing);
                if let Some(mut f) = world.get_mut::<Facing>(entity) {
                    *f = nf;
                }
                if let Some(mut v) = world.get_mut::<Velocity>(entity) {
                    v.0.x = 0.0;
                }
                return;
            }

            if on_ground && dist <= pickup_r {
                // Pick the item up: it leaves the world and becomes the pending consumption.
                world.despawn(item_entity);
                emit(
                    world,
                    GameEvent::ItemPickedUp {
                        item_id: pending.item_instance.clone(),
                        def_id: pending.def_id.clone(),
                        by: identity.instance_id.clone(),
                    },
                );
                let duration = pending.duration.max(0.05);
                if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                    if let Some(p) = b.pending_drink.as_mut() {
                        p.phase = PendingDrinkPhase::Consuming;
                        p.remaining = duration;
                        p.duration = duration;
                        p.target_pos = item_pos;
                    }
                    b.walk_target = None;
                    b.walk_elapsed = 0.0;
                    b.walk_purpose = WalkPurpose::FetchDrink;
                    b.state_duration = duration;
                    b.decision_timer = 0.0;
                }
                set_state(world, entity, CharacterState::Drinking);
                if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                    b.state_duration = duration;
                    b.state_time = 0.0;
                }
                if let Some(mut v) = world.get_mut::<Velocity>(entity) {
                    v.0.x = 0.0;
                }
                return;
            }

            if dist > geo.px(profile.drinking.max_fetch_distance.max(100.0)) {
                interrupt_drink(world, entity, "unreachable", false);
                return;
            }

            if !on_ground && dist <= pickup_r {
                // Within reach but the item is still flying / bouncing: wait for it to land.
                let nf = Facing::from_dx(dx).unwrap_or(facing);
                if let Some(mut f) = world.get_mut::<Facing>(entity) {
                    *f = nf;
                }
                if let Some(mut v) = world.get_mut::<Velocity>(entity) {
                    v.0.x = 0.0;
                }
                // Still count the walk timeout so a stuck item cannot hold the character forever.
                let timeout = profile.movement.walk_timeout.max(0.5);
                let timed_out = match world.get_mut::<CharacterBrain>(entity) {
                    Some(mut b) => {
                        b.walk_elapsed += dt;
                        b.walk_elapsed > timeout
                    }
                    None => false,
                };
                if timed_out {
                    interrupt_drink(world, entity, "unreachable", false);
                }
                return;
            }

            // Walk towards the item, stopping within pickup range.
            let dir = if dx > 0.0 { 1.0 } else { -1.0 };
            let speed = geo.px(profile.movement.walk_speed).max(1.0);
            let stop_dist = pickup_r * 0.55;
            let target_x = item_pos.x - dir * stop_dist;
            let remaining = (target_x - pos.x()) * dir;
            let nx = if remaining > 0.0 {
                let mut step_x = pos.x() + dir * speed * dt;
                if (step_x - target_x) * dir > 0.0 {
                    step_x = target_x;
                }
                geo.clamp_x(step_x, half_w)
            } else {
                geo.clamp_x(pos.x(), half_w)
            };
            let ny = geo.floor_y_at(nx);
            if let Some(mut p) = world.get_mut::<Position>(entity) {
                p.0.x = nx;
                p.0.y = ny;
            }
            if let Some(mut v) = world.get_mut::<Velocity>(entity) {
                v.0.x = if remaining > 0.0 { dir * speed } else { 0.0 };
            }
            let fallback_facing = if dir > 0.0 {
                Facing::Right
            } else {
                Facing::Left
            };
            let nf = Facing::from_dx(item_pos.x - nx).unwrap_or(fallback_facing);
            if let Some(mut f) = world.get_mut::<Facing>(entity) {
                *f = nf;
            }
            let timeout = profile.movement.walk_timeout.max(0.5);
            let timed_out = match world.get_mut::<CharacterBrain>(entity) {
                Some(mut b) => {
                    b.walk_elapsed += dt;
                    b.walk_elapsed > timeout
                }
                None => false,
            };
            if timed_out {
                interrupt_drink(world, entity, "unreachable", false);
            }
        }
        PendingDrinkPhase::Consuming => {
            let duration = pending.duration.max(0.05);
            let new_remaining = (pending.remaining - dt).max(0.0);
            let state_now = world.get::<CharacterBrain>(entity).map(|b| b.state);
            if state_now != Some(CharacterState::Drinking) {
                set_state(world, entity, CharacterState::Drinking);
            }
            if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
                if let Some(p) = b.pending_drink.as_mut() {
                    p.remaining = new_remaining;
                    if pending.remaining > duration {
                        p.duration = duration;
                    }
                    p.duration = duration;
                }
                b.state_duration = duration;
                b.state_time = duration - new_remaining;
            }
            if new_remaining > 0.0 {
                return;
            }
            complete_drink(world, entity, &identity, &pack_id, &pending.def_id, &pending.item_instance);
        }
    }
}

fn complete_drink(
    world: &mut World,
    entity: Entity,
    identity: &CharacterIdentity,
    pack_id: &str,
    def_id: &str,
    item_id: &str,
) {
    let defs = definitions(world);
    let Some(pack) = defs.pack(pack_id) else {
        return;
    };
    let geo = geometry(world);
    let Some(reg) = defs.item(def_id) else {
        // The definition vanished; finish the flow gracefully.
        finish_after_drink(world, entity);
        return;
    };
    let def = &reg.def;
    let Some(consumable) = &def.consumable else {
        finish_after_drink(world, entity);
        return;
    };

    // Need effects + alcohol counter.
    let mut total_drinks = 0u32;
    if let Some(mut needs) = world.get_mut::<Needs>(entity) {
        needs.apply_deltas(&pack.definition.needs, &consumable.effects);
        if consumable.is_alcoholic {
            needs.total_drinks = needs.total_drinks.saturating_add(1);
        }
        total_drinks = needs.total_drinks;
    }

    emit(
        world,
        GameEvent::DrinkConsumed {
            instance_id: identity.instance_id.clone(),
            drink: def.id.clone(),
            alcoholic: consumable.is_alcoholic,
            total_drinks,
        },
    );
    emit(
        world,
        GameEvent::ItemConsumed {
            item_id: item_id.to_string(),
            def_id: def.id.clone(),
            by: identity.instance_id.clone(),
        },
    );
    personality_sys::enqueue_observation(
        world,
        &identity.instance_id,
        Observation::DrinkConsumed {
            def_id: def.id.clone(),
            item_name: def.name.clone(),
            alcoholic: consumable.is_alcoholic,
        },
    );

    // Waste items (empty bottles etc.).
    let pos = world.get::<Position>(entity).copied().unwrap_or_default();
    let facing = world.get::<Facing>(entity).copied().unwrap_or_default();
    if let Some(waste_def_id) = &consumable.waste_item {
        let count = consumable.waste_count.min(10);
        let waste_half = defs
            .item(waste_def_id)
            .map(|r| r.def.size[0] * 0.5 * geo.world_scale)
            .unwrap_or(geo.px(5.0));
        for _ in 0..count {
            let (jitter, vx_abs, vy_abs) = {
                let mut rng = world.resource_mut::<RngRes>();
                (
                    rng.f32(-4.0, 4.0),
                    rng.f32(45.0, 120.0),
                    rng.f32(170.0, 270.0),
                )
            };
            let x = geo.clamp_x(pos.x() + facing.dir() * geo.px(6.0) + geo.px(jitter), waste_half);
            let y = geo.floor_y_at(x) - geo.px(10.0);
            let params = SpawnItem {
                def_id: waste_def_id.clone(),
                x,
                y,
                vx: facing.dir() * geo.px(vx_abs),
                vy: -geo.px(vy_abs),
                on_ground: false,
                given_for: None,
                source: ItemSource::Waste,
            };
            if let Some((_e, waste_item_id)) = spawn_item(world, params) {
                emit(
                    world,
                    GameEvent::ItemCreated {
                        item_id: waste_item_id,
                        def_id: waste_def_id.clone(),
                        source: ItemSource::Waste.as_str().to_string(),
                    },
                );
            }
        }
    }

    if let Some(cue) = &consumable.sound {
        if pack.definition.sounds.contains_key(cue) {
            emit(
                world,
                GameEvent::Sound {
                    cue: cue.clone(),
                },
            );
        }
    }

    finish_after_drink(world, entity);

    let category = consumable
        .thanks_phrase
        .as_deref()
        .unwrap_or("thanks_drink");
    let _ = say(world, entity, category, SpeechTone::Happy, true, None);
}

/// Clears the pending drink and schedules the next decision after a completed drink.
fn finish_after_drink(world: &mut World, entity: Entity) {
    let delay = {
        let mut rng = world.resource_mut::<RngRes>();
        rng.f32(0.5, 1.1)
    };
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.pending_drink = None;
        b.walk_target = None;
        b.walk_option = None;
        b.walk_elapsed = 0.0;
        b.walk_purpose = WalkPurpose::Wander;
        b.current_option = None;
        b.state_duration = 0.0;
        b.decision_timer = delay;
    }
    set_state(world, entity, CharacterState::Idle);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.state_duration = 0.0;
        b.decision_timer = delay;
    }
}

/// Interrupts an in-progress drink. When the drink was already picked up and `respawn_held` is
/// true, an equivalent item is placed on the floor so nothing is duplicated or lost.
pub fn interrupt_drink(world: &mut World, entity: Entity, reason: &str, respawn_held: bool) {
    let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
        return;
    };
    let Some(pending) = world
        .get_mut::<CharacterBrain>(entity)
        .and_then(|mut b| b.pending_drink.take())
    else {
        return;
    };
    let geo = geometry(world);
    let pos = world.get::<Position>(entity).copied().unwrap_or_default();
    let facing = world.get::<Facing>(entity).copied().unwrap_or_default();

    match pending.phase {
        PendingDrinkPhase::Placed => {
            if let Some(item_entity) = item_by_instance(world, &pending.item_instance) {
                if let Some(mut item) = world.get_mut::<Item>(item_entity) {
                    item.given_for = None;
                }
            }
        }
        PendingDrinkPhase::Consuming => {
            if respawn_held {
                let x = geo.clamp_x(pos.x() + facing.dir() * geo.px(18.0), geo.px(10.0));
                let params = SpawnItem {
                    def_id: pending.def_id.clone(),
                    x,
                    y: geo.floor_y_at(x) - geo.px(6.0),
                    vx: facing.dir() * geo.px(30.0),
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
    }

    emit(
        world,
        GameEvent::DrinkInterrupted {
            instance_id: identity.instance_id.clone(),
            drink: pending.def_id.clone(),
            reason: reason.to_string(),
        },
    );

    let delay = {
        let mut rng = world.resource_mut::<RngRes>();
        rng.f32(0.7, 1.3)
    };
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.pending_drink = None;
        b.walk_target = None;
        b.walk_option = None;
        b.walk_elapsed = 0.0;
        b.walk_purpose = WalkPurpose::Wander;
        b.current_option = None;
        b.state_duration = 0.0;
        b.decision_timer = delay;
    }
    set_state(world, entity, CharacterState::Idle);
    if let Some(mut b) = world.get_mut::<CharacterBrain>(entity) {
        b.decision_timer = delay;
        b.state_duration = 0.0;
    }
    if let Some(mut v) = world.get_mut::<Velocity>(entity) {
        v.0.x = 0.0;
    }
}
