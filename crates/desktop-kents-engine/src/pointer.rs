//! Pointer handling on the virtual desktop: world-space hit testing, hover tracking, drag & drop
//! of items (including the virtual trash bin), clicks on characters and on the break-offer button.

use crate::behavior;
use crate::items;
use crate::layout;
use crate::resources::{DragState, HitTarget, PointerDown, PointerState, PointerUp};
use crate::util::{character_entities, definitions, geometry, item_entities};
use bevy_ecs::world::World;
use desktop_kents_core::components::{
    CharacterBrain, CharacterHidden, CharacterIdentity, Item, Position, Velocity,
};
use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::state::CharacterState;
use desktop_kents_core::WorldGeometry;

/// Finds the topmost interactive thing under a world-space point.
///
/// Priority: break-offer buttons -> floor items (dragged item first) -> characters.
pub fn hit_test(world: &World, cursor: Vec2) -> Option<HitTarget> {
    if !(cursor.x.is_finite() && cursor.y.is_finite()) {
        return None;
    }
    let geo = geometry(world);
    let defs = definitions(world);

    // 1. Break-offer buttons of characters currently offering a break.
    for e in character_entities(world).into_iter().rev() {
        if world.get::<CharacterHidden>(e).is_some() {
            continue;
        }
        let Some(brain) = world.get::<CharacterBrain>(e) else {
            continue;
        };
        if brain.break_offer.is_none() || brain.state != CharacterState::Interacting {
            continue;
        }
        let (Some(identity), Some(pos)) = (
            world.get::<CharacterIdentity>(e),
            world.get::<Position>(e).copied(),
        ) else {
            continue;
        };
        let Some(pack) = defs.pack(&identity.pack_id) else {
            continue;
        };
        let rect = layout::break_button_rect_at(
            &geo,
            pos.0,
            pack.definition.sprite.width,
            pack.definition.sprite.height,
        );
        if rect.contains(cursor) {
            return Some(HitTarget::BreakButton(e));
        }
    }

    // 2. Floor items; the dragged item is topmost.
    let dragging = world
        .get_resource::<PointerState>()
        .and_then(|p| p.dragging.as_ref().map(|d| d.item));
    let mut items = item_entities(world);
    if let Some(dragged) = dragging {
        items.retain(|e| *e != dragged);
        items.push(dragged);
    }
    let inflate = geo.px(4.0).max(3.0);
    for e in items.into_iter().rev() {
        let Some(item) = world.get::<Item>(e) else {
            continue;
        };
        if !item.is_active() {
            continue;
        }
        let Some(reg) = defs.item(&item.def_id) else {
            continue;
        };
        let Some(pos) = world.get::<Position>(e).copied() else {
            continue;
        };
        let rect = layout::item_rect(&geo, pos.x(), pos.y(), reg.def.size).inflate(inflate);
        if rect.contains(cursor) {
            return Some(HitTarget::Item(e));
        }
    }

    // 3. Characters (topmost = last spawned first).
    for e in character_entities(world).into_iter().rev() {
        if world.get::<CharacterHidden>(e).is_some() {
            continue;
        }
        let (Some(identity), Some(pos)) = (
            world.get::<CharacterIdentity>(e),
            world.get::<Position>(e).copied(),
        ) else {
            continue;
        };
        let Some(pack) = defs.pack(&identity.pack_id) else {
            continue;
        };
        let rect = layout::character_rect(
            &geo,
            pos.x(),
            pos.y(),
            pack.definition.sprite.width,
            pack.definition.sprite.height,
        );
        if rect.contains(cursor) {
            return Some(HitTarget::Character(e));
        }
    }
    None
}

/// Recomputes `PointerState.hover` from the current cursor position.
pub fn refresh_hover(world: &mut World) {
    let cursor = world.resource::<PointerState>().cursor;
    let hit = hit_test(world, cursor);
    world.resource_mut::<PointerState>().hover = hit;
}

/// Updates the cursor position (world pixels), moves a dragged item along and refreshes hover.
pub fn pointer_move(world: &mut World, cursor: Vec2) {
    if !(cursor.x.is_finite() && cursor.y.is_finite()) {
        return;
    }
    world.resource_mut::<PointerState>().cursor = cursor;
    if world.resource::<PointerState>().is_dragging() {
        items::sync_dragged_item(world);
    }
    refresh_hover(world);
}

/// Handles a left-button press at the current cursor position.
pub fn pointer_down(world: &mut World) -> PointerDown {
    if world.resource::<PointerState>().is_dragging() {
        return PointerDown::None;
    }
    let cursor = world.resource::<PointerState>().cursor;
    {
        let mut ps = world.resource_mut::<PointerState>();
        ps.pressed_character = None;
        ps.pressed_break_button = None;
        ps.press_cursor = cursor;
    }
    match hit_test(world, cursor) {
        Some(HitTarget::BreakButton(e)) => {
            world.resource_mut::<PointerState>().pressed_break_button = Some(e);
            PointerDown::BreakButton(e)
        }
        Some(HitTarget::Item(e)) => {
            let Some(item) = world.get::<Item>(e).cloned() else {
                return PointerDown::None;
            };
            let Some(pos) = world.get::<Position>(e).copied() else {
                return PointerDown::None;
            };
            if !item.is_active() || item.dragged {
                return PointerDown::None;
            }
            let offset = cursor - pos.0;
            if let Some(mut it) = world.get_mut::<Item>(e) {
                it.dragged = true;
                it.drag_offset = offset;
                it.on_ground = false;
            }
            if let Some(mut vel) = world.get_mut::<Velocity>(e) {
                vel.0 = Vec2::ZERO;
            }
            world.resource_mut::<PointerState>().dragging = Some(DragState {
                item: e,
                offset,
                start_cursor: cursor,
            });
            items::sync_dragged_item(world);
            refresh_hover(world);
            PointerDown::Item(e)
        }
        Some(HitTarget::Character(e)) => {
            let mut ps = world.resource_mut::<PointerState>();
            ps.pressed_character = Some(e);
            ps.press_cursor = cursor;
            PointerDown::Character(e)
        }
        None => PointerDown::None,
    }
}

/// Computes the resting position of a dropped item (clamped to bounds; grounded when at floor).
fn drop_position(world: &World, entity: bevy_ecs::entity::Entity, geo: &WorldGeometry) -> Option<(f32, f32, bool)> {
    let item = world.get::<Item>(entity)?;
    let defs = definitions(world);
    let reg = defs.item(&item.def_id)?;
    let pos = world.get::<Position>(entity)?.0;
    let half_w = geo.px(reg.def.size[0] * 0.5).max(1.0);
    let x = geo.clamp_x(pos.x, half_w);
    let floor = geo.floor_y_at(x);
    let y = pos.y.min(floor);
    let on_ground = y >= floor - 0.5;
    Some((x, if on_ground { floor } else { y }, on_ground))
}

/// Handles a left-button release: finishes a drag (possibly trashing the item), accepts a break
/// offer or registers a character click.
pub fn pointer_up(world: &mut World) -> PointerUp {
    let cursor = world.resource::<PointerState>().cursor;

    // --- Finish dragging an item -------------------------------------------------------------
    let dragging = world.resource::<PointerState>().dragging.clone();
    if let Some(drag) = dragging {
        {
            let mut ps = world.resource_mut::<PointerState>();
            ps.dragging = None;
            ps.pressed_character = None;
            ps.pressed_break_button = None;
        }
        let geo = geometry(world);
        let defs = definitions(world);
        let result = match world.get::<Item>(drag.item).cloned() {
            Some(item) if item.is_active() => {
                let reg = defs.item(&item.def_id).map(|r| r.def.clone());
                match reg {
                    Some(def) => {
                        let over_trash = layout::trash_drop_rect(&geo).contains(cursor);
                        if over_trash && def.trashable {
                            // Shared with the automatic fly-to-bin system: marks the item as
                            // `BeingTrashed` and emits `ItemTrashed` + the pack's trash sound.
                            items::trash_item(world, drag.item);
                            PointerUp::ItemDropped {
                                entity: drag.item,
                                trashed: true,
                            }
                        } else {
                            if let Some((x, y, on_ground)) = drop_position(world, drag.item, &geo) {
                                if let Some(mut p) = world.get_mut::<Position>(drag.item) {
                                    p.0 = Vec2::new(x, y);
                                }
                                if let Some(mut vel) = world.get_mut::<Velocity>(drag.item) {
                                    vel.0 = Vec2::ZERO;
                                }
                                if let Some(mut it) = world.get_mut::<Item>(drag.item) {
                                    it.dragged = false;
                                    it.on_ground = on_ground;
                                    it.age = 0.0; // dropped trash rests before flying to the bin
                                }
                            }
                            PointerUp::ItemDropped {
                                entity: drag.item,
                                trashed: false,
                            }
                        }
                    }
                    None => {
                        if let Some(mut it) = world.get_mut::<Item>(drag.item) {
                            it.dragged = false;
                        }
                        PointerUp::None
                    }
                }
            }
            Some(_) => {
                if let Some(mut it) = world.get_mut::<Item>(drag.item) {
                    it.dragged = false;
                }
                PointerUp::None
            }
            None => PointerUp::None,
        };
        refresh_hover(world);
        return result;
    }

    // --- Break-offer button click -------------------------------------------------------------
    let pressed_break = world.resource_mut::<PointerState>().pressed_break_button.take();
    if let Some(e) = pressed_break {
        world.resource_mut::<PointerState>().pressed_character = None;
        let still_on_button = hit_test(world, cursor) == Some(HitTarget::BreakButton(e));
        if still_on_button {
            behavior::accept_break_offer(world, e);
            refresh_hover(world);
            if world.get::<CharacterBrain>(e).is_some() {
                return PointerUp::BreakAccepted(e);
            }
        }
        refresh_hover(world);
        return PointerUp::None;
    }

    // --- Character click ------------------------------------------------------------------------
    let pressed_character = world.resource_mut::<PointerState>().pressed_character.take();
    world.resource_mut::<PointerState>().pressed_break_button = None;
    if let Some(e) = pressed_character {
        let press_cursor = world.resource::<PointerState>().press_cursor;
        let geo = geometry(world);
        let moved = (cursor - press_cursor).length();
        if world.get::<CharacterBrain>(e).is_some() && moved <= geo.px(6.0).max(6.0) {
            refresh_hover(world);
            return PointerUp::CharacterClicked(e);
        }
    }
    refresh_hover(world);
    PointerUp::None
}

/// Clears any pressed/dragging state (for example when the overlay loses the pointer or pauses).
pub fn cancel_pointer(world: &mut World) {
    let dragging = world.resource_mut::<PointerState>().dragging.take();
    if let Some(drag) = dragging {
        if let Some(mut it) = world.get_mut::<Item>(drag.item) {
            it.dragged = false;
        }
        if let Some((x, y, on_ground)) = drop_position(world, drag.item, &geometry(world)) {
            if let Some(mut p) = world.get_mut::<Position>(drag.item) {
                p.0 = Vec2::new(x, y);
            }
            if let Some(mut vel) = world.get_mut::<Velocity>(drag.item) {
                vel.0 = Vec2::ZERO;
            }
            if let Some(mut it) = world.get_mut::<Item>(drag.item) {
                it.on_ground = on_ground;
                it.age = 0.0;
            }
        }
    }
    let mut ps = world.resource_mut::<PointerState>();
    ps.pressed_character = None;
    ps.pressed_break_button = None;
    drop(ps);
    refresh_hover(world);
}
