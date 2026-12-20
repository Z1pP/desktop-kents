//! Item physics on the virtual desktop (gravity, floor, bounds, drag, item-item collisions) and
//! transient effects (speech bubble timers, fake icons TTL, trash shrink animation, item ages).

use crate::resources::{DragState, PointerState};
use crate::util::{character_entities, definitions, emit, entities_with, geometry, item_entities};
use bevy_ecs::entity::Entity;
use bevy_ecs::world::World;
use desktop_kents_core::characters::CharacterRegistry;
use desktop_kents_core::components::{
    CharacterBrain, FakeIcon, Item, ItemLifecycle, Position, Velocity, TRASH_ANIM_SECS,
};
use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::{GameEvent, WorldGeometry};

/// Fallback gravity in base pixels/s² when a pack does not define one.
const FALLBACK_GRAVITY: f32 = 2400.0;
/// Vertical speed (base px/s) above which a falling item bounces instead of landing.
const BOUNCE_MIN_SPEED: f32 = 70.0;
/// How long a trash item (category `trash`, e.g. an empty bottle or crumpled paper) has to rest
/// on the floor (seconds) before it flies into the bin on its own. Dragging the item resets the
/// timer, so the player can still play with it. Full drinks and other non-trash items are never
/// auto-trashed (they stay draggable to the bin manually).
pub const AUTO_TRASH_DELAY_SECS: f32 = 1.2;

/// Starts the fly-to-bin animation for an active floor item: the item becomes [`ItemLifecycle::BeingTrashed`]
/// (no physics, no pickup, no save), emits [`GameEvent::ItemTrashed`] and the pack's `trash` sound
/// cue when present. Returns `false` when the entity is not an active item or is already trashed.
pub fn trash_item(world: &mut World, entity: Entity) -> bool {
    let Some(item) = world.get::<Item>(entity).cloned() else {
        return false;
    };
    if !item.is_active() {
        return false;
    }
    let has_sound = {
        let defs = definitions(world);
        defs.item(&item.def_id).is_some_and(|reg| {
            defs.pack(&reg.pack_id)
                .is_some_and(|p| p.definition.sounds.contains_key("trash"))
        })
    };
    if let Some(mut it) = world.get_mut::<Item>(entity) {
        it.dragged = false;
        it.on_ground = false;
        it.age = 0.0;
        it.lifecycle = ItemLifecycle::BeingTrashed { elapsed: 0.0 };
    }
    if let Some(mut vel) = world.get_mut::<Velocity>(entity) {
        vel.0 = Vec2::ZERO;
    }
    emit(
        world,
        GameEvent::ItemTrashed {
            item_id: item.instance_id.clone(),
            def_id: item.def_id.clone(),
        },
    );
    if has_sound {
        emit(
            world,
            GameEvent::Sound {
                cue: "trash".to_string(),
            },
        );
    }
    true
}

fn pack_gravity(defs: &CharacterRegistry, pack_id: &str) -> f32 {
    defs.pack(pack_id)
        .map(|p| p.definition.behavior.movement.gravity)
        .filter(|g| g.is_finite() && *g > 0.0)
        .unwrap_or(FALLBACK_GRAVITY)
}

struct Body {
    entity: Entity,
    pos: Vec2,
    vel: Vec2,
    on_ground: bool,
    dragged: bool,
    half_w: f32,
    half_h: f32,
    mass: f32,
    solid: bool,
    restitution: f32,
}

/// Clamps a dragged item anchor position to the virtual desktop bounds.
fn clamp_drag_position(geo: &WorldGeometry, p: Vec2, half_w: f32, h: f32) -> Vec2 {
    let b = geo.bounds();
    let lo_x = b.x + half_w;
    let hi_x = (b.right() - half_w).max(lo_x);
    let lo_y = b.y + h;
    let hi_y = (b.bottom() - geo.px(2.0)).max(lo_y);
    Vec2::new(p.x.clamp(lo_x, hi_x), p.y.clamp(lo_y, hi_y))
}

/// Moves the currently dragged item under the cursor (keeps velocity zero, grounded false).
pub fn sync_dragged_item(world: &mut World) {
    let Some(drag) = world.resource::<PointerState>().dragging.clone() else {
        return;
    };
    let cursor = world.resource::<PointerState>().cursor;
    if !(cursor.x.is_finite() && cursor.y.is_finite()) {
        return;
    }
    let Some(item) = world.get::<Item>(drag.item).cloned() else {
        // The item disappeared mid-drag: cancel the drag state.
        let mut ps = world.resource_mut::<PointerState>();
        if ps.dragging.as_ref().is_some_and(|d| d.item == drag.item) {
            ps.dragging = None;
        }
        return;
    };
    if !item.is_active() {
        return;
    }
    let defs = definitions(world);
    let Some(reg) = defs.item(&item.def_id) else {
        return;
    };
    let geo = geometry(world);
    let half_w = geo.px(reg.def.size[0] * 0.5);
    let h = geo.px(reg.def.size[1]);
    let target = clamp_drag_position(&geo, cursor - drag.offset, half_w, h);
    if let Some(mut p) = world.get_mut::<Position>(drag.item) {
        p.0 = target;
    }
    if let Some(mut v) = world.get_mut::<Velocity>(drag.item) {
        v.0 = Vec2::ZERO;
    }
    if let Some(mut it) = world.get_mut::<Item>(drag.item) {
        it.dragged = true;
        it.on_ground = false;
        it.age = 0.0; // holding an item resets its rest timer (auto-trash)
    }
}

/// Advances floor item physics for one fixed step.
pub fn item_physics_system(world: &mut World, dt: f32) {
    if !(dt.is_finite() && dt > 0.0) {
        return;
    }
    let geo = geometry(world);
    let defs = definitions(world);
    let bounds = geo.bounds();
    let dragging: Option<DragState> = world.resource::<PointerState>().dragging.clone();
    let cursor = world.resource::<PointerState>().cursor;

    let mut bodies: Vec<Body> = Vec::new();
    for e in item_entities(world) {
        let Some(item) = world.get::<Item>(e).cloned() else {
            continue;
        };
        if !item.is_active() {
            continue; // trashed items only play their shrink animation (see `transient_system`)
        }
        let (Some(position), Some(velocity)) = (
            world.get::<Position>(e).copied(),
            world.get::<Velocity>(e).copied(),
        ) else {
            continue;
        };
        let Some(reg) = defs.item(&item.def_id) else {
            continue;
        };
        let def = &reg.def;
        let half_w = geo.px(def.size[0] * 0.5).max(1.0);
        let h = geo.px(def.size[1]).max(1.0);
        let restitution = if def.physics.restitution.is_finite() {
            def.physics.restitution.clamp(0.0, 1.0)
        } else {
            0.3
        };
        let friction = if def.physics.friction.is_finite() {
            def.physics.friction.max(0.0)
        } else {
            520.0
        };
        let mass = if def.physics.mass.is_finite() {
            def.physics.mass.max(0.05)
        } else {
            1.0
        };
        let is_dragged = item.dragged || dragging.as_ref().is_some_and(|d| d.item == e);
        let mut pos = position.0;
        let mut vel = velocity.0;
        let mut on_ground = item.on_ground;
        if !(pos.x.is_finite() && pos.y.is_finite()) {
            pos = Vec2::new(bounds.center().x, geo.floor_y_at(bounds.center().x) - h);
            vel = Vec2::ZERO;
            on_ground = false;
        }
        if !(vel.x.is_finite() && vel.y.is_finite()) {
            vel = Vec2::ZERO;
        }

        if is_dragged {
            let off = dragging
                .as_ref()
                .filter(|d| d.item == e)
                .map(|d| d.offset)
                .unwrap_or(item.drag_offset);
            let target = if cursor.x.is_finite() && cursor.y.is_finite() {
                cursor - off
            } else {
                pos
            };
            pos = clamp_drag_position(&geo, target, half_w, h);
            vel = Vec2::ZERO;
            on_ground = false;
        } else if on_ground {
            // Slide along the floor with friction, glued to the floor line under the item.
            pos.y = geo.floor_y_at(pos.x);
            vel.y = 0.0;
            let decel = geo.px(friction) * dt;
            if decel > 0.0 {
                if vel.x.abs() <= decel {
                    vel.x = 0.0;
                } else {
                    vel.x -= vel.x.signum() * decel;
                }
            }
            pos.x += vel.x * dt;
        } else {
            let gravity = geo.px(pack_gravity(&defs, &reg.pack_id) * def.physics.gravity_scale.clamp(0.05, 5.0));
            vel.y += gravity.max(1.0) * dt;
            pos.x += vel.x * dt;
            pos.y += vel.y * dt;
            let floor = geo.floor_y_at(pos.x);
            if pos.y >= floor {
                pos.y = floor;
                if vel.y > geo.px(BOUNCE_MIN_SPEED).max(40.0) {
                    vel.y = -vel.y * restitution;
                    vel.x *= 0.82;
                    on_ground = false;
                } else {
                    vel.y = 0.0;
                    on_ground = true;
                }
            }
        }

        // Horizontal world bounds with a small bounce for airborne items.
        let lo = bounds.x + half_w;
        let hi = (bounds.right() - half_w).max(lo);
        if pos.x < lo {
            pos.x = lo;
            if !on_ground && vel.x < 0.0 {
                vel.x = -vel.x * restitution;
                if vel.x.abs() < geo.px(20.0).max(20.0) {
                    vel.x = 0.0;
                }
            } else {
                vel.x = vel.x.max(0.0);
            }
        } else if pos.x > hi {
            pos.x = hi;
            if !on_ground && vel.x > 0.0 {
                vel.x = -vel.x * restitution;
                if vel.x.abs() < geo.px(20.0).max(20.0) {
                    vel.x = 0.0;
                }
            } else {
                vel.x = vel.x.min(0.0);
            }
        }

        bodies.push(Body {
            entity: e,
            pos,
            vel,
            on_ground,
            dragged: is_dragged,
            half_w,
            half_h: h,
            mass,
            solid: def.physics.solid,
            restitution,
        });
    }

    resolve_collisions(&mut bodies);

    for b in &bodies {
        if let Some(mut p) = world.get_mut::<Position>(b.entity) {
            p.0 = b.pos;
        }
        if let Some(mut v) = world.get_mut::<Velocity>(b.entity) {
            v.0 = b.vel;
        }
        if let Some(mut it) = world.get_mut::<Item>(b.entity) {
            it.on_ground = b.on_ground;
            it.dragged = b.dragged;
        }
    }
}

/// Resolves solid item-item collisions along the axis of least overlap with mass-weighted
/// separation and a small restitution impulse.
fn resolve_collisions(bodies: &mut [Body]) {
    let n = bodies.len();
    if n < 2 {
        return;
    }
    for i in 0..n {
        if !bodies[i].solid || bodies[i].dragged {
            continue;
        }
        for j in (i + 1)..n {
            if !bodies[j].solid || bodies[j].dragged {
                continue;
            }
            let dx = bodies[j].pos.x - bodies[i].pos.x;
            let overlap_x = bodies[i].half_w + bodies[j].half_w - dx.abs();
            if overlap_x <= 0.0 {
                continue;
            }
            // Vertical spans: item rects are [y - h, y].
            let top_i = bodies[i].pos.y - bodies[i].half_h;
            let top_j = bodies[j].pos.y - bodies[j].half_h;
            let overlap_y = bodies[i].pos.y.min(bodies[j].pos.y) - top_i.max(top_j);
            if overlap_y <= 0.0 {
                continue;
            }

            let inv_i = 1.0 / bodies[i].mass;
            let inv_j = 1.0 / bodies[j].mass;
            let inv_sum = inv_i + inv_j;
            let e = bodies[i].restitution.min(bodies[j].restitution) * 0.8;

            if overlap_x < overlap_y {
                let nx = if dx >= 0.0 { 1.0 } else { -1.0 };
                let push = overlap_x.max(0.0);
                let wi = inv_i / inv_sum;
                let wj = inv_j / inv_sum;
                bodies[i].pos.x -= nx * push * wi;
                bodies[j].pos.x += nx * push * wj;
                let rel = (bodies[j].vel.x - bodies[i].vel.x) * nx;
                if rel < 0.0 {
                    let impulse = -(1.0 + e) * rel / inv_sum;
                    bodies[i].vel.x -= nx * impulse * inv_i;
                    bodies[j].vel.x += nx * impulse * inv_j;
                }
            } else {
                let ny = if bodies[j].pos.y >= bodies[i].pos.y { 1.0 } else { -1.0 };
                let push = overlap_y.max(0.0);
                let wi = inv_i / inv_sum;
                let wj = inv_j / inv_sum;
                bodies[i].pos.y -= ny * push * wi;
                bodies[j].pos.y += ny * push * wj;
                let rel = (bodies[j].vel.y - bodies[i].vel.y) * ny;
                if rel < 0.0 {
                    let impulse = -(1.0 + e) * rel / inv_sum;
                    bodies[i].vel.y -= ny * impulse * inv_i;
                    bodies[j].vel.y += ny * impulse * inv_j;
                }
                if bodies[i].on_ground && bodies[i].vel.y > 0.0 {
                    bodies[i].vel.y = 0.0;
                }
                if bodies[j].on_ground && bodies[j].vel.y > 0.0 {
                    bodies[j].vel.y = 0.0;
                }
            }
        }
    }
}

/// Advances transient effects: trash shrink animation, bubble timers, fake icon TTL and item age.
pub fn transient_system(world: &mut World, dt: f32) {
    if !(dt.is_finite() && dt > 0.0) {
        return;
    }

    // Items: rest timer, automatic fly-to-bin for trash and trash shrink animation.
    let defs = definitions(world);
    for e in item_entities(world) {
        let lifecycle = match world.get::<Item>(e) {
            Some(item) => item.lifecycle.clone(),
            None => continue,
        };
        match lifecycle {
            ItemLifecycle::Normal => {
                // `age` is the time the item has been resting on the floor (not dragged / airborne).
                let mut auto_trash = false;
                if let Some(mut item) = world.get_mut::<Item>(e) {
                    if item.on_ground && !item.dragged {
                        item.age += dt;
                        if item.age >= AUTO_TRASH_DELAY_SECS
                            && defs
                                .item(&item.def_id)
                                .is_some_and(|r| r.def.trashable && r.def.is_trash())
                        {
                            auto_trash = true;
                        }
                    }
                }
                if auto_trash {
                    trash_item(world, e);
                }
            }
            ItemLifecycle::BeingTrashed { elapsed } => {
                let next = elapsed + dt;
                if next >= TRASH_ANIM_SECS {
                    let _ = world.despawn(e);
                } else if let Some(mut item) = world.get_mut::<Item>(e) {
                    item.lifecycle = ItemLifecycle::BeingTrashed { elapsed: next };
                }
            }
        }
    }

    // Characters: bubble timers and queued bubbles.
    for e in character_entities(world) {
        let Some(mut brain) = world.get_mut::<CharacterBrain>(e) else {
            continue;
        };
        if let Some(bubble) = brain.bubble.as_mut() {
            bubble.remaining -= dt;
            if bubble.remaining <= 0.0 {
                brain.bubble = None;
            }
        }
        while brain.bubble.is_none() {
            match brain.bubble_queue.pop_front() {
                Some(next) if next.remaining > 0.0 => {
                    brain.bubble = Some(next);
                }
                Some(_) => continue,
                None => break,
            }
        }
    }

    // Fake virtual shortcut icons disappear after their TTL.
    for e in entities_with::<FakeIcon>(world) {
        let dead = {
            let Some(mut icon) = world.get_mut::<FakeIcon>(e) else {
                continue;
            };
            icon.ttl -= dt;
            icon.ttl <= 0.0
        };
        if dead {
            let _ = world.despawn(e);
        }
    }
}
