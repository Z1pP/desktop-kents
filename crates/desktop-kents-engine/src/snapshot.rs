//! Save snapshots: convert the ECS world to a [`WorldSave`] and restore it back, repairing
//! invariants that could have been broken by old or hand-edited saves (unknown packs/items,
//! missing drink items, impossible states, stale references).

use crate::commands::MAX_DRINK_QUEUE;
use crate::personality::{
    load_habits, load_memories, load_mood, load_personality, load_relationship, load_social,
};
use crate::resources::{ActiveTimer, Timers, WorldClock};
use crate::util::{
    character_entities, definitions, emit, entities_with, geometry, item_by_instance, item_entities,
    set_state,
};
use bevy_ecs::world::World;
use desktop_kents_core::behavior::BehaviorProfile;
use desktop_kents_core::characters::CharacterRegistry;
use desktop_kents_core::components::{
    CharacterBrain, CharacterIdentity, Facing, FakeIcon, Item, ItemLifecycle, PendingDrinkPhase,
    Position, Velocity, WalkPurpose,
};
use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::needs::Needs;
use desktop_kents_core::personality::{
    DecisionTrace, Habits, MemoryBank, MoodState, Personality, Relationship, SocialState,
};
use desktop_kents_core::save::{CharacterSave, ItemSave, SaveError, WorldSave};
use desktop_kents_core::state::{CharacterState, IrritationLevel};
use desktop_kents_core::GameEvent;
use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

fn lenient_value<T: serde::Serialize>(component: &T) -> Option<serde_json::Value> {
    // Round-trip through JSON text so stored numbers are canonical f64 representations; this
    // makes a snapshot equal to itself after a JSON/text persistence round-trip.
    let text = serde_json::to_string(component).ok()?;
    serde_json::from_str(&text).ok()
}

/// Builds a complete snapshot of the current world state (Normal items only, no transient
/// bubbles / fake icons / trash animation items).
pub fn build_save(world: &World) -> WorldSave {
    let world_time = world.resource::<WorldClock>().time;
    let saved_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut save = WorldSave::new(world_time, saved_at_unix);

    for e in character_entities(world) {
        let (Some(identity), Some(pos)) = (
            world.get::<CharacterIdentity>(e),
            world.get::<Position>(e).copied(),
        ) else {
            continue;
        };
        let Some(mut brain) = world.get::<CharacterBrain>(e).cloned() else {
            continue;
        };
        // Transient fields are skipped by serde anyway; clear them for clarity.
        brain.bubble = None;
        brain.bubble_queue.clear();
        let needs = world.get::<Needs>(e).cloned().unwrap_or_default();
        let facing = world.get::<Facing>(e).copied().unwrap_or_default();
        let personality = world.get::<Personality>(e).and_then(lenient_value);
        let mood = world.get::<MoodState>(e).and_then(lenient_value);
        let relationship = world.get::<Relationship>(e).and_then(lenient_value);
        let memories = world.get::<MemoryBank>(e).and_then(lenient_value);
        let habits = world.get::<Habits>(e).and_then(lenient_value);
        let social = world.get::<SocialState>(e).and_then(lenient_value);
        save.characters.push(CharacterSave {
            instance_id: identity.instance_id.clone(),
            pack_id: identity.pack_id.clone(),
            x: pos.x(),
            y: pos.y(),
            facing,
            needs,
            brain,
            personality,
            mood,
            relationship,
            memories,
            habits,
            social,
        });
    }

    for e in item_entities(world) {
        let (Some(item), Some(pos), Some(vel)) = (
            world.get::<Item>(e),
            world.get::<Position>(e).copied(),
            world.get::<Velocity>(e).copied(),
        ) else {
            continue;
        };
        if !item.is_active() {
            continue;
        }
        save.items.push(ItemSave {
            instance_id: item.instance_id.clone(),
            def_id: item.def_id.clone(),
            x: pos.x(),
            y: pos.y(),
            vx: vel.0.x,
            vy: vel.0.y,
            on_ground: item.on_ground,
            given_for: item.given_for.clone(),
            source: item.source,
        });
    }

    save.timers = world
        .resource::<Timers>()
        .active
        .iter()
        .map(ActiveTimer::to_save)
        .collect();
    // Aggregated environment history only (no open windows/titles/input/screen content).
    let aggregate = world
        .get_resource::<crate::environment::EnvironmentTracker>()
        .map(|t| t.aggregate.clone())
        .unwrap_or_default();
    save.environment = lenient_value(&aggregate);
    save
}

fn finite_pos(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

fn finite_nonneg(v: f32) -> f32 {
    if v.is_finite() && v >= 0.0 { v } else { 0.0 }
}

fn sanitize_cooldowns(map: &mut std::collections::BTreeMap<String, f32>) {
    map.retain(|_, v| {
        if v.is_finite() && *v > 0.0 {
            true
        } else {
            false
        }
    });
}

/// Restores basic numeric invariants of a character brain. Structural checks that need the
/// registry (item defs, packs) are done by the caller.
fn sanitize_brain_numbers(brain: &mut CharacterBrain) {
    brain.state_time = finite_nonneg(brain.state_time);
    brain.state_duration = finite_nonneg(brain.state_duration);
    brain.decision_timer = finite_pos(brain.decision_timer);
    brain.walk_elapsed = finite_nonneg(brain.walk_elapsed);
    brain.idle_mutter_timer = finite_pos(brain.idle_mutter_timer);
    brain.prank_timer = finite_pos(brain.prank_timer);
    brain.prank_lie_timer = finite_nonneg(brain.prank_lie_timer).min(60.0);
    brain.work_roll_timer = finite_pos(brain.work_roll_timer);
    brain.since_interaction = finite_nonneg(brain.since_interaction).min(1_000_000.0);
    brain.break_offer_cooldown = finite_nonneg(brain.break_offer_cooldown);
    brain.auto_break_timer = finite_nonneg(brain.auto_break_timer);
    brain.global_phrase_cooldown = finite_nonneg(brain.global_phrase_cooldown);
    sanitize_cooldowns(&mut brain.phrase_cooldowns);
    brain
        .state_cooldowns
        .retain(|_, v| v.is_finite() && *v > 0.0);
    if let Some(pending) = brain.pending_timer_offer.as_mut() {
        pending.remaining = finite_nonneg(pending.remaining);
    }
    if brain.pending_timer_offer.as_ref().is_some_and(|p| p.remaining <= 0.0) {
        brain.pending_timer_offer = None;
    }
    if let Some(target) = brain.walk_target {
        if !target.is_finite() {
            brain.walk_target = None;
        }
    }
}

/// Sanitises a restored brain against the pack definition and the restored world.
fn sanitize_brain_for_pack(brain: &mut CharacterBrain, profile: &BehaviorProfile, defs: &CharacterRegistry) {
    // Drink queue: keep only known giveable consumable drinks.
    let mut queue = std::collections::VecDeque::new();
    for id in brain.drink_queue.drain(..) {
        if queue.len() >= MAX_DRINK_QUEUE {
            break;
        }
        if let Some(reg) = defs.item(&id) {
            if reg.def.is_drink() && reg.def.can_be_given() {
                queue.push_back(id);
            }
        }
    }
    brain.drink_queue = queue;

    // Pending drink: validate the def and clamp timings.
    let mut drop_pending = false;
    if let Some(pending) = brain.pending_drink.as_mut() {
        let default_duration = defs
            .item(&pending.def_id)
            .filter(|r| r.def.consumable.is_some())
            .and_then(|r| r.def.consumable.as_ref())
            .map(|c| c.duration_secs.max(0.05));
        match default_duration {
            Some(default_duration) => {
                if !pending.duration.is_finite() || pending.duration <= 0.0 {
                    pending.duration = default_duration;
                }
                if !pending.remaining.is_finite() {
                    pending.remaining = pending.duration;
                }
                if !(pending.target_pos.x.is_finite() && pending.target_pos.y.is_finite()) {
                    pending.target_pos = Vec2::new(0.0, 0.0);
                }
            }
            None => drop_pending = true,
        }
    }
    if drop_pending {
        finish_pending_drop(brain, profile);
        return;
    }

    if brain.state == CharacterState::Angry && !brain.prank_timer.is_finite() {
        brain.prank_timer = 2.0;
    }

    let pending_phase = brain.pending_drink.as_ref().map(|p| p.phase);
    match pending_phase {
        Some(PendingDrinkPhase::Consuming) => {
            // Consuming drinks are engine-managed: state Drinking with matching timers.
            if let Some(p) = brain.pending_drink.as_mut() {
                p.remaining = p.remaining.clamp(0.0, p.duration);
                let elapsed = p.duration - p.remaining;
                brain.state = CharacterState::Drinking;
                brain.state_time = elapsed;
                brain.state_duration = p.duration;
            }
            brain.walk_target = None;
            brain.walk_purpose = WalkPurpose::Wander;
            brain.walk_option = None;
            brain.current_option = None;
            brain.break_offer = None;
            brain.begging_episode = false;
        }
        Some(PendingDrinkPhase::Placed) => {
            // Walking is enforced by the caller after items are restored (relink step).
            brain.break_offer = None;
            brain.begging_episode = false;
        }
        None => {
            // No pending drink: the brain may not be in an engine-managed state.
            if brain.state == CharacterState::Drinking {
                brain.state = CharacterState::Idle;
                brain.state_time = 0.0;
                brain.state_duration = 0.0;
                brain.decision_timer = brain.decision_timer.max(0.8);
            }
        }
    }

    // Break offer invariants.
    if brain.break_offer.is_some() {
        let valid = match brain.state {
            CharacterState::Interacting => brain.pending_drink.is_none(),
            CharacterState::Walking => {
                brain.walk_purpose == WalkPurpose::BreakOffer && brain.walk_target.is_some()
            }
            _ => false,
        };
        if !valid {
            brain.break_offer = None;
        }
    }
    if brain.break_offer.is_none() && brain.state == CharacterState::Walking && brain.walk_purpose == WalkPurpose::BreakOffer
    {
        brain.walk_purpose = WalkPurpose::Wander;
        brain.walk_target = None;
    }
    if brain.break_offer.is_none() && brain.walk_purpose == WalkPurpose::BreakOffer {
        brain.walk_purpose = WalkPurpose::Wander;
    }

    // Interacting reactions need a positive duration, otherwise they finish immediately.
    if brain.state == CharacterState::Interacting && brain.state_duration <= 0.0 {
        let range = profile
            .state_durations
            .get(&CharacterState::Interacting)
            .copied()
            .unwrap_or([1.6, 2.4]);
        brain.state_duration = (range[0] + range[1]) * 0.5;
    }

    // Walking invariants.
    if brain.state == CharacterState::Walking && brain.walk_target.is_none() {
        if brain.pending_drink.is_some() {
            // The relink step will fix the target; keep walking.
        } else {
            brain.state = CharacterState::Idle;
            brain.state_time = 0.0;
            brain.state_duration = 0.0;
            brain.decision_timer = brain.decision_timer.max(0.8);
            brain.walk_purpose = WalkPurpose::Wander;
            brain.walk_option = None;
            brain.current_option = None;
        }
    }
    if brain.walk_purpose != WalkPurpose::BreakOffer
        && brain.pending_drink.is_none()
        && brain.state != CharacterState::Walking
    {
        brain.walk_target = None;
        brain.walk_purpose = WalkPurpose::Wander;
    }
    if !brain.begging_episode || brain.state != CharacterState::Begging {
        // A begging episode only makes sense while begging; a pending drink was already handled.
        if brain.state != CharacterState::Begging {
            brain.begging_episode = false;
        }
    }

    // Guarantee a sane auto-offer timer (0 is valid only when auto offers are off; the behavior
    // system will simply fire immediately otherwise, which is acceptable).
    brain.auto_break_timer = finite_nonneg(brain.auto_break_timer);
}

fn finish_pending_drop(brain: &mut CharacterBrain, profile: &BehaviorProfile) {
    brain.pending_drink = None;
    if brain.state == CharacterState::Drinking || brain.state == CharacterState::Walking {
        brain.state = CharacterState::Idle;
        brain.state_time = 0.0;
        brain.state_duration = 0.0;
        brain.decision_timer = brain.decision_timer.max(0.8);
        brain.walk_target = None;
        brain.walk_purpose = WalkPurpose::Wander;
        brain.walk_option = None;
        brain.current_option = None;
    }
    let _ = profile;
}

/// Restores the world from a snapshot. On validation error the world is left untouched.
pub fn apply_save(world: &mut World, save: &WorldSave) -> Result<(), SaveError> {
    save.validate()?;

    let geo = geometry(world);
    let defs = definitions(world);

    // 1. Remove all existing dynamic entities.
    for e in character_entities(world) {
        let _ = world.despawn(e);
    }
    for e in item_entities(world) {
        let _ = world.despawn(e);
    }
    for e in entities_with::<FakeIcon>(world) {
        let _ = world.despawn(e);
    }

    // 2. Reset pointer interaction state (keep cursor position).
    {
        let mut ps = world.resource_mut::<crate::resources::PointerState>();
        ps.dragging = None;
        ps.pressed_character = None;
        ps.pressed_break_button = None;
        ps.hover = None;
    }
    // Environment live state is never restored from saves; only aggregated history is loaded.
    {
        let aggregate =
            crate::environment::load_environment_aggregate(save.environment.as_ref());
        if let Some(mut buf) = world.get_resource_mut::<crate::environment::EnvironmentInputBuffer>() {
            buf.snapshots.clear();
        }
        let mut tracker = crate::environment::EnvironmentTracker::default();
        tracker.aggregate = aggregate;
        world.insert_resource(tracker);
        world.insert_resource(desktop_kents_core::EnvironmentContext::default());
    }
    // 3. Timers and clock.
    {
        let mut seen = BTreeSet::new();
        let mut active = Vec::new();
        for t in &save.timers {
            if !seen.insert(t.id.clone()) {
                continue;
            }
            let duration = t.duration_secs.clamp(0.5, 86_400.0);
            active.push(ActiveTimer {
                id: t.id.clone(),
                label: if t.label.trim().is_empty() {
                    "Таймер".to_string()
                } else {
                    t.label.clone()
                },
                duration_secs: duration,
                remaining_secs: t.remaining_secs.clamp(0.0, duration),
            });
        }
        world.resource_mut::<Timers>().active = active;
    }
    world.resource_mut::<WorldClock>().time = save.world_time;

    // 4. Characters.
    for ch in &save.characters {
        let Some(pack) = defs.pack(&ch.pack_id) else {
            tracing::warn!("apply_save: unknown character pack '{}', skipped", ch.pack_id);
            continue;
        };
        let def = &pack.definition;
        let half_w = def.sprite.width * 0.5 * geo.world_scale;
        let x = geo.clamp_x(if ch.x.is_finite() { ch.x } else { geo.bounds().center().x }, half_w);
        let y = geo.floor_y_at(x);

        let mut needs = ch.needs.clone();
        needs.ensure_definitions(&def.needs);
        needs.clamp_all(&def.needs);

        let mut brain = ch.brain.clone();
        brain.bubble = None;
        brain.bubble_queue.clear();
        sanitize_brain_numbers(&mut brain);
        sanitize_brain_for_pack(&mut brain, &def.behavior, &defs);
        // The saved state may have been switched to Idle by the sanitizer above.
        let irritation = needs.get("irritation");
        brain.last_irritation_level =
            IrritationLevel::from_value(irritation, def.behavior.irritation_thresholds).as_u8();

        let identity = CharacterIdentity {
            instance_id: ch.instance_id.clone(),
            pack_id: ch.pack_id.clone(),
            name: def.name.clone(),
        };
        let name = def.name.clone();
        // Personal profile components are parsed leniently one by one; missing or corrupted
        // fields fall back to pack defaults while the rest of the world is preserved.
        let personality = load_personality(ch.personality.as_ref(), def);
        let mood = load_mood(ch.mood.as_ref(), def);
        let relationship = load_relationship(ch.relationship.as_ref(), def);
        let memories = load_memories(ch.memories.as_ref(), def);
        let habits = load_habits(ch.habits.as_ref(), def);
        let social = load_social(ch.social.as_ref(), def);
        let (window_pose, environment_reaction) =
            crate::environment::fresh_environment_components();
        world.spawn((
            identity,
            Position::new(x, y),
            Velocity::default(),
            ch.facing,
            brain,
            needs,
            personality,
            mood,
            relationship,
            memories,
            habits,
            social,
            DecisionTrace::default(),
            window_pose,
            environment_reaction,
        ));
        emit(
            world,
            GameEvent::CharacterSpawned {
                instance_id: ch.instance_id.clone(),
                pack_id: ch.pack_id.clone(),
                name,
            },
        );
    }

    // 5. Items.
    let mut restored_items: Vec<(bevy_ecs::entity::Entity, String, Option<String>)> = Vec::new();
    for it in &save.items {
        let Some(reg) = defs.item(&it.def_id) else {
            tracing::warn!("apply_save: unknown item '{}', skipped", it.def_id);
            continue;
        };
        let half_w = geo.px(reg.def.size[0] * 0.5).max(1.0);
        let x = geo.clamp_x(it.x, half_w);
        let floor = geo.floor_y_at(x);
        let mut y = it.y;
        let mut vy = it.vy;
        let mut vx = it.vx;
        let mut on_ground = it.on_ground;
        if !y.is_finite() {
            y = floor;
            on_ground = true;
        }
        if on_ground {
            y = floor;
            vy = 0.0;
        } else {
            y = y.min(floor);
            if y >= floor - 0.5 {
                y = floor;
                on_ground = true;
                vy = 0.0;
            }
        }
        let max_speed = geo.px(4000.0).max(1000.0);
        vx = vx.clamp(-max_speed, max_speed);
        vy = vy.clamp(-max_speed, max_speed);
        let item = Item {
            instance_id: it.instance_id.clone(),
            def_id: it.def_id.clone(),
            given_for: it.given_for.clone(),
            lifecycle: ItemLifecycle::Normal,
            dragged: false,
            on_ground,
            age: 0.0,
            drag_offset: Vec2::ZERO,
            source: it.source,
        };
        let entity = world
            .spawn((item, Position::new(x, y), Velocity::new(vx, vy)))
            .id();
        restored_items.push((entity, it.instance_id.clone(), it.given_for.clone()));
    }

    // 6. Relink pending "Placed" drinks with their floor items.
    let mut linked_items: BTreeSet<String> = BTreeSet::new();
    let mut relink_events: Vec<(bevy_ecs::entity::Entity, bool)> = Vec::new(); // (entity, to_idle)
    for e in character_entities(world) {
        let pending = world
            .get::<CharacterBrain>(e)
            .and_then(|b| b.pending_drink.clone());
        let Some(pending) = pending else {
            continue;
        };
        if pending.phase != PendingDrinkPhase::Placed {
            continue;
        }
        let item_entity = item_by_instance(world, &pending.item_instance);
        let valid = item_entity.and_then(|ie| {
            let item = world.get::<Item>(ie)?;
            let pos = world.get::<Position>(ie).copied()?;
            if item.is_active() {
                Some((ie, item.instance_id.clone(), pos.0))
            } else {
                None
            }
        });
        match valid {
            Some((ie, _id, item_pos)) => {
                linked_items.insert(pending.item_instance.clone());
                let char_instance = world_instance_id(world, e);
                if let Some(mut item) = world.get_mut::<Item>(ie) {
                    item.given_for = char_instance;
                }
                if let Some(mut brain) = world.get_mut::<CharacterBrain>(e) {
                    if let Some(p) = brain.pending_drink.as_mut() {
                        p.target_pos = item_pos;
                        p.remaining = p.duration;
                    }
                    brain.walk_target = Some(item_pos.x);
                    brain.walk_purpose = WalkPurpose::FetchDrink;
                    brain.walk_elapsed = 0.0;
                    brain.walk_option = None;
                    brain.current_option = None;
                    brain.decision_timer = 0.0;
                    brain.state_duration = 0.0;
                    brain.begging_episode = false;
                }
                relink_events.push((e, false));
            }
            None => {
                // Item lost: cancel the pending drink silently and return to Idle.
                if let Some(mut brain) = world.get_mut::<CharacterBrain>(e) {
                    brain.pending_drink = None;
                    brain.walk_target = None;
                    brain.walk_purpose = WalkPurpose::Wander;
                    brain.walk_elapsed = 0.0;
                    brain.walk_option = None;
                    brain.current_option = None;
                    brain.decision_timer = 0.8;
                    brain.state_duration = 0.0;
                }
                relink_events.push((e, true));
            }
        }
    }
    for (e, to_idle) in relink_events {
        if to_idle {
            set_state(world, e, CharacterState::Idle);
            if let Some(mut brain) = world.get_mut::<CharacterBrain>(e) {
                brain.state_time = 0.0;
                brain.state_duration = 0.0;
                brain.decision_timer = 0.8;
            }
        } else {
            set_state(world, e, CharacterState::Walking);
            if let Some(mut brain) = world.get_mut::<CharacterBrain>(e) {
                brain.state_time = 0.0;
                brain.state_duration = 0.0;
                brain.walk_purpose = WalkPurpose::FetchDrink;
            }
        }
    }

    // 7. Clear stale `given_for` links on restored items (item without a matching Placed drink).
    for (ie, instance_id, given_for) in restored_items {
        if given_for.is_none() {
            continue;
        }
        let still_linked = linked_items.contains(&instance_id);
        if !still_linked {
            if let Some(mut item) = world.get_mut::<Item>(ie) {
                item.given_for = None;
            }
        }
    }

    // 8. Hover refresh so the UI reacts to the restored scene.
    crate::pointer::refresh_hover(world);
    Ok(())
}

fn world_instance_id(world: &World, entity: bevy_ecs::entity::Entity) -> Option<String> {
    world
        .get::<CharacterIdentity>(entity)
        .map(|i| i.instance_id.clone())
}
