//! Needs system: passive need rates (base + state modifiers + neglect), threshold evaluation with
//! hysteresis, threshold events/phrases and irritation level tracking.

use crate::util::{
    character_entities, definitions, emit, pack_id_of, say, tone_for_category,
};
use bevy_ecs::world::World;
use desktop_kents_core::components::{CharacterBrain, CharacterIdentity};
use desktop_kents_core::needs::{evaluate_thresholds, need_rate_per_minute, Needs};
use desktop_kents_core::state::IrritationLevel;
use desktop_kents_core::{GameEvent, WorldGeometry};

/// Converts the stored `u8` back into an irritation level.
pub fn level_from_u8(v: u8) -> IrritationLevel {
    match v {
        0 => IrritationLevel::Calm,
        1 => IrritationLevel::Displeased,
        2 => IrritationLevel::Irritated,
        _ => IrritationLevel::VeryIrritated,
    }
}

/// Advances all needs of all characters by `dt` seconds.
pub fn needs_system(world: &mut World, dt: f32) {
    let _ = world.resource::<WorldGeometry>();
    for entity in character_entities(world) {
        needs_character(world, entity, dt);
    }
}

fn needs_character(world: &mut World, entity: bevy_ecs::entity::Entity, dt: f32) {
    let defs = definitions(world);
    let Some(pack_id) = pack_id_of(world, entity) else {
        return;
    };
    let Some(pack) = defs.pack(&pack_id) else {
        return;
    };
    let need_defs = &pack.definition.needs;
    let profile = &pack.definition.behavior;
    let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
        return;
    };
    let Some((state, since_interaction)) = world
        .get::<CharacterBrain>(entity)
        .map(|b| (b.state, b.since_interaction))
    else {
        return;
    };

    // Extra irritation per minute caused by ignoring the character.
    let neglect_per_min = if profile.neglect.enabled {
        let grace = profile.neglect.grace_secs.max(0.0);
        let ramp = profile.neglect.ramp_secs.max(0.001);
        let t = ((since_interaction - grace) / ramp).clamp(0.0, 1.0);
        t * profile.neglect.irritation_per_min.max(0.0)
    } else {
        0.0
    };

    let triggers = match world.get_mut::<Needs>(entity) {
        Some(mut needs) => {
            for nd in need_defs {
                let mut rate = need_rate_per_minute(
                    need_defs,
                    &profile.state_need_rates,
                    state,
                    &nd.id,
                );
                if nd.id == "irritation" {
                    rate += neglect_per_min;
                }
                if rate != 0.0 && rate.is_finite() {
                    needs.add_clamped(need_defs, &nd.id, rate * dt / 60.0);
                }
            }
            evaluate_thresholds(need_defs, &mut needs)
        }
        None => Vec::new(),
    };

    for trig in triggers {
        emit(
            world,
            GameEvent::NeedThreshold {
                instance_id: identity.instance_id.clone(),
                need: trig.need.clone(),
                event: trig.event.clone(),
                value: trig.value,
            },
        );
        let tone = tone_for_category(&trig.phrase_category);
        let _ = say(
            world,
            entity,
            &trig.phrase_category,
            tone,
            false,
            Some(profile.threshold_speech_cooldown.max(0.0)),
        );
    }

    // Irritation level tracking.
    let irritation = world
        .get::<Needs>(entity)
        .map(|n| n.get("irritation"))
        .unwrap_or(0.0);
    let new_level = IrritationLevel::from_value(irritation, profile.irritation_thresholds);
    let old_level_u8 = world
        .get::<CharacterBrain>(entity)
        .map(|b| b.last_irritation_level)
        .unwrap_or(0);
    if new_level.as_u8() != old_level_u8 {
        if let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) {
            brain.last_irritation_level = new_level.as_u8();
        }
        emit(
            world,
            GameEvent::IrritationLevelChanged {
                instance_id: identity.instance_id.clone(),
                from: level_from_u8(old_level_u8),
                to: new_level,
            },
        );
    }
}
