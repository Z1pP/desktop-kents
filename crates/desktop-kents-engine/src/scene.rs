//! Scene builder: reads the ECS world and produces a renderer-agnostic [`DrawList`] (sprites,
//! rectangles, texts and speech bubbles). The scene is a pure function of world state, so it can
//! be tested without a GPU and rebuilt at any frame rate independent of the fixed simulation tick.

use crate::layout;
use crate::resources::PointerState;
use crate::util::{character_entities, definitions, entities_with, geometry, item_entities};
use bevy_ecs::entity::Entity;
use bevy_ecs::world::World;
use desktop_kents_core::components::{
    CharacterBrain, CharacterHidden, CharacterIdentity, Facing, FakeIcon, Item, ItemLifecycle,
    PendingDrinkPhase, Position, TRASH_ANIM_SECS,
};
use desktop_kents_core::WindowPose;
use desktop_kents_core::geometry::{Rect, Vec2};
use desktop_kents_core::state::CharacterState;
use desktop_kents_core::view::{
    rgba, BubbleDraw, DrawList, RectDraw, SpriteDraw, TextAlign, TextDraw,
};
use desktop_kents_core::{CharacterRegistry, WorldGeometry};

/// Painter's order constants (all sprites are drawn before rectangles, texts and bubbles).
pub const Z_TRASH_BIN: i32 = 50;
pub const Z_FAKE_ICON: i32 = 60;
pub const Z_FAKE_ICON_LABEL: i32 = 70;
pub const Z_ITEM_BASE: i32 = 100;
pub const Z_CHARACTER_BASE: i32 = 500;
pub const Z_ITEM_TRASHING: i32 = 2_500;
pub const Z_ITEM_DRAGGED: i32 = 3_000;
pub const Z_BUBBLE: i32 = 20_000;
pub const Z_BREAK_BUTTON: i32 = 20_500;
pub const Z_BREAK_BUTTON_TEXT: i32 = 20_600;

// Palette shared with the UI crate.
pub const COLOR_BREAK_BUTTON: [f32; 4] = rgba(247, 198, 64, 1.0);
pub const COLOR_BREAK_BUTTON_HOVER: [f32; 4] = rgba(255, 222, 110, 1.0);
pub const COLOR_BREAK_BUTTON_BORDER: [f32; 4] = rgba(38, 24, 10, 1.0);
pub const COLOR_BREAK_BUTTON_TEXT: [f32; 4] = rgba(30, 18, 8, 1.0);
pub const COLOR_ITEM_HOVER_TINT: [f32; 4] = [1.18, 1.16, 1.02, 1.0];
pub const COLOR_TRASH_HIGHLIGHT_TINT: [f32; 4] = [1.35, 1.18, 0.55, 1.0];

/// Builds the complete draw list for the current simulation state.
pub fn build_scene(world: &World) -> DrawList {
    let geo = geometry(world);
    let defs = definitions(world);
    let mut list = DrawList::new();

    let (cursor, hover, dragging) = world
        .get_resource::<PointerState>()
        .map(|p| (p.cursor, p.hover.clone(), p.dragging.clone()))
        .unwrap_or((Vec2::ZERO, None, None));

    // --- Virtual trash bin -------------------------------------------------------------------
    let trash_rect = layout::trash_bin_rect(&geo);
    let trash_drop = layout::trash_drop_rect(&geo);
    let dragging_trashable = dragging.as_ref().is_some_and(|d| {
        world
            .get::<Item>(d.item)
            .and_then(|it| defs.item(&it.def_id).map(|r| it.is_active() && r.def.trashable))
            .unwrap_or(false)
    });
    let over_trash = dragging_trashable && trash_drop.contains(cursor);
    let mut bin = SpriteDraw::new("ui:bin", 0, trash_rect.x, trash_rect.y, trash_rect.w, trash_rect.h)
        .with_z(Z_TRASH_BIN);
    if over_trash {
        bin = bin.with_tint(COLOR_TRASH_HIGHLIGHT_TINT);
    } else if dragging_trashable {
        bin = bin.with_tint([1.08, 1.08, 1.08, 1.0]);
    }
    list.sprite(bin);

    // --- Fake virtual shortcut icons (prank) --------------------------------------------------
    draw_fake_icons(world, &geo, &mut list);

    // --- Floor items -------------------------------------------------------------------------
    draw_items(world, &defs, &geo, &trash_rect, &cursor, &hover, dragging.as_ref().map(|d| d.item), &mut list);

    // --- Characters, bubbles and break buttons ------------------------------------------------
    draw_characters(world, &defs, &geo, &hover, &mut list);

    list.sort();
    list
}

fn draw_fake_icons(world: &World, geo: &WorldGeometry, list: &mut DrawList) {
    let icon_size = geo.px(layout::FAKE_ICON_SPRITE_BASE);
    let label_font = geo.px(7.5).max(9.0);
    let pad = geo.px(4.0);
    for (i, e) in entities_with::<FakeIcon>(world).into_iter().enumerate() {
        let (Some(icon), Some(pos)) = (world.get::<FakeIcon>(e), world.get::<Position>(e).copied()) else {
            continue;
        };
        let cell = layout::fake_icon_cell_rect(geo, pos.0);
        let fade = (icon.ttl / 0.7).clamp(0.0, 1.0);
        if fade <= 0.0 {
            continue;
        }
        let alpha = fade * fade * (3.0 - 2.0 * fade); // smoothstep fade-out
        let ix = cell.x + (cell.w - icon_size) * 0.5;
        let iy = cell.y + geo.px(2.0);
        let mut sprite = SpriteDraw::new(icon.style.sprite_key(), 0, ix, iy, icon_size, icon_size)
            .with_z(Z_FAKE_ICON + i as i32)
            .with_alpha(alpha);
        // Slight drop shadow so the fake icon reads as a desktop shortcut.
        sprite = sprite.with_tint([1.0, 1.0, 1.0, 1.0]);
        list.sprite(sprite);
        list.text(
            TextDraw::new(
                cell.center().x,
                iy + icon_size + geo.px(2.0),
                icon.label.clone(),
                label_font,
                [1.0, 1.0, 1.0, alpha],
            )
            .with_z(Z_FAKE_ICON_LABEL + i as i32)
            .with_align(TextAlign::Center)
            .with_shadow(true)
            .with_max_width(cell.w - pad),
        );
    }
}

fn draw_items(
    world: &World,
    defs: &CharacterRegistry,
    geo: &WorldGeometry,
    trash_rect: &Rect,
    _cursor: &Vec2,
    hover: &Option<crate::resources::HitTarget>,
    dragged: Option<Entity>,
    list: &mut DrawList,
) {
    let hovered_item = match hover {
        Some(crate::resources::HitTarget::Item(e)) => Some(*e),
        _ => None,
    };
    let mut index = 0i32;
    for e in item_entities(world) {
        let Some(item) = world.get::<Item>(e) else {
            continue;
        };
        let Some(pos) = world.get::<Position>(e).copied() else {
            continue;
        };
        let Some(reg) = defs.item(&item.def_id) else {
            continue;
        };
        let sheet = format!("{}:{}", reg.pack_id, reg.def.sprite);
        let w = geo.px(reg.def.size[0]);
        let h = geo.px(reg.def.size[1]);

        match &item.lifecycle {
            ItemLifecycle::BeingTrashed { elapsed } => {
                let t = (*elapsed / TRASH_ANIM_SECS).clamp(0.0, 1.0);
                let eased = t * t * (3.0 - 2.0 * t);
                let target = trash_rect.center();
                let anchor = pos.0.lerp(target, eased);
                let scale = 1.0 - 0.8 * eased;
                let alpha = (1.0 - eased * eased).clamp(0.0, 1.0);
                let sw = w * scale;
                let sh = h * scale;
                list.sprite(
                    SpriteDraw::new(&sheet, 0, anchor.x - sw * 0.5, anchor.y - sh * 0.5, sw, sh)
                        .with_z(Z_ITEM_TRASHING + index)
                        .with_alpha(alpha),
                );
            }
            ItemLifecycle::Normal => {
                let is_dragged = item.dragged || dragged == Some(e);
                let is_hovered = hovered_item == Some(e);
                let z = if is_dragged {
                    Z_ITEM_DRAGGED + index
                } else {
                    Z_ITEM_BASE + index
                };
                let mut sprite = SpriteDraw::new(&sheet, 0, pos.x() - w * 0.5, pos.y() - h, w, h)
                    .with_z(z)
                    .with_alpha(if is_dragged { 0.92 } else { 1.0 });
                if is_hovered && !is_dragged {
                    sprite = sprite.with_tint(COLOR_ITEM_HOVER_TINT);
                }
                list.sprite(sprite);
                if is_hovered && !is_dragged {
                    // Subtle highlight frame under the sprite (rectangles draw above sprites, so
                    // keep it as a thin ground marker instead of covering the bottle).
                    let marker = Rect::new(pos.x() - w * 0.6, pos.y() - geo.px(1.5).max(1.0), w * 1.2, geo.px(2.0).max(1.5));
                    list.rect(RectDraw::new(marker, rgba(255, 240, 190, 0.55)).with_z(Z_ITEM_BASE - 10));
                }
            }
        }
        index += 1;
    }
}

fn draw_characters(
    world: &World,
    defs: &CharacterRegistry,
    geo: &WorldGeometry,
    hover: &Option<crate::resources::HitTarget>,
    list: &mut DrawList,
) {
    let hovered_char = match hover {
        Some(crate::resources::HitTarget::Character(e)) => Some(*e),
        _ => None,
    };
    let bubble_font = layout::bubble_font_size(geo);
    let bubble_max_w = layout::bubble_max_width(geo);

    for (i, e) in character_entities(world).into_iter().enumerate() {
        if world.get::<CharacterHidden>(e).is_some() {
            // Hidden characters keep simulating but draw nothing (no sprite, bubble or button).
            continue;
        }
        let (Some(identity), Some(pos), Some(brain)) = (
            world.get::<CharacterIdentity>(e),
            world.get::<Position>(e).copied(),
            world.get::<CharacterBrain>(e),
        ) else {
            continue;
        };
        let Some(pack) = defs.pack(&identity.pack_id) else {
            continue;
        };
        let def = &pack.definition;
        let facing = world.get::<Facing>(e).copied().unwrap_or_default();
        let sprite_w = def.sprite.width;
        let sprite_h = def.sprite.height;
        let w = geo.px(sprite_w);
        let h = geo.px(sprite_h);
        let z = Z_CHARACTER_BASE + i as i32 * 10;

        // Pick the animation: lying prank override -> consumable animation -> state animation.
        let lying = brain.prank_lie_timer > 0.0 && brain.state == CharacterState::Angry;
        // Item currently being consumed (if any): its `consumable.animation` names the clip with
        // the matching bottle (e.g. drink_water / drink_cola), and its remaining time drives the
        // frame so the sip gesture plays once over the whole consumption.
        let consuming_drink = match (&brain.pending_drink, brain.state) {
            (Some(pending), CharacterState::Drinking) if pending.phase == PendingDrinkPhase::Consuming => {
                Some(pending)
            }
            _ => None,
        };
        let drink_anim = consuming_drink.and_then(|pending| {
            defs.item(&pending.def_id)
                .and_then(|r| r.def.consumable.as_ref())
                .map(|c| c.animation.clone())
                .filter(|name| def.animations.contains_key(name))
        });
        let state_anim = def.animation_for(brain.state).to_string();
        // Window Interaction pose override: purely visual clip from the character profile
        // (sit/lie/peek/observe) using existing pack animations by default.
        let pose_anim = world
            .get::<WindowPose>(e)
            .filter(|p| p.active && p.arrived)
            .and_then(|p| p.mode)
            .filter(|m| *m != desktop_kents_core::WindowPoseMode::StandNear)
            .and_then(|mode| {
                let fallback = match mode {
                    desktop_kents_core::WindowPoseMode::SitOnTop => "sit",
                    desktop_kents_core::WindowPoseMode::LieOnTop => "lying",
                    desktop_kents_core::WindowPoseMode::PeekFromSide => "interacting",
                    desktop_kents_core::WindowPoseMode::Observe => "idle",
                    desktop_kents_core::WindowPoseMode::StandNear => "idle",
                };
                let configured = def.environment.window_animation(mode.animation_key(), fallback);
                if def.animations.contains_key(&configured) {
                    Some(configured)
                } else if def.animations.contains_key(fallback) {
                    Some(fallback.to_string())
                } else {
                    None
                }
            });
        let anim_name = if lying && def.animations.contains_key("lying") {
            "lying".to_string()
        } else if let Some(name) = drink_anim.clone() {
            name
        } else if let Some(name) = pose_anim {
            name
        } else if def.animations.contains_key(&state_anim) {
            state_anim
        } else if def.animations.contains_key("idle") {
            "idle".to_string()
        } else {
            def.animations.keys().next().cloned().unwrap_or_default()
        };
        if let Some(anim) = def.animations.get(&anim_name) {
            let frames = anim.frames.max(1);
            let frame = match (consuming_drink, &drink_anim) {
                (Some(pending), Some(chosen)) if anim_name == *chosen => {
                    // Progress of the consumption (0 → 1) spread evenly over the clip's frames:
                    // raise → gulps → lower, exactly once per drink regardless of its duration.
                    let duration = pending.duration.max(0.05);
                    let progress = (1.0 - pending.remaining / duration).clamp(0.0, 1.0);
                    ((progress * frames as f32).floor() as u32).min(frames - 1)
                }
                _ => {
                    let fps = if anim.fps.is_finite() && anim.fps > 0.0 { anim.fps } else { 1.0 };
                    let tick = (brain.state_time.max(0.0) * fps).floor() as u32;
                    if anim.looping {
                        tick % frames
                    } else {
                        tick.min(frames - 1)
                    }
                }
            };
            let sheet = format!("{}:{}", identity.pack_id, anim_name);
            let mut sprite = SpriteDraw::new(&sheet, frame, pos.x() - w * 0.5, pos.y() - h, w, h)
                .with_z(z)
                .with_flip(facing.flip_x());
            if lying {
                // Lying on the floor: keep the sprite's feet anchor, alpha unchanged.
                sprite = sprite.with_z(z + 1);
            }
            if hovered_char == Some(e) {
                sprite = sprite.with_tint([1.06, 1.06, 1.02, 1.0]);
            }
            list.sprite(sprite);
        }

        // Break-offer button + speech bubble.
        let offer_active = brain.break_offer.is_some() && brain.state == CharacterState::Interacting;
        let (anchor_x, anchor_y, tail) = if offer_active {
            let btn = layout::break_button_rect(geo, pos.x(), pos.y(), sprite_w, sprite_h);
            let hovered_button = matches!(hover, Some(crate::resources::HitTarget::BreakButton(b)) if *b == e);
            let fill = if hovered_button {
                COLOR_BREAK_BUTTON_HOVER
            } else {
                COLOR_BREAK_BUTTON
            };
            let shadow = geo.px(2.0).max(2.0);
            list.rect(
                RectDraw::new(btn, fill)
                    .with_z(Z_BREAK_BUTTON)
                    .with_border(COLOR_BREAK_BUTTON_BORDER, geo.px(1.25).max(1.5))
                    .with_shadow(shadow, shadow),
            );
            let font = layout::break_button_font_size(geo);
            let line_h = layout::text_line_height(font);
            let text_y = btn.y + (btn.h - line_h) * 0.5;
            list.text(
                TextDraw::new(btn.center().x, text_y, layout::BREAK_BUTTON_LABEL, font, COLOR_BREAK_BUTTON_TEXT)
                    .with_z(Z_BREAK_BUTTON_TEXT)
                    .with_align(TextAlign::Center),
            );
            let gap = geo.px(5.0).max(5.0);
            (btn.center().x, btn.y - gap, Vec2::new(pos.x(), pos.y() - h * 0.72))
        } else {
            let gap = geo.px(5.0).max(5.0);
            (pos.x(), pos.y() - h - gap, Vec2::new(pos.x(), pos.y() - h * 0.72))
        };
        if let Some(bubble) = &brain.bubble {
            if bubble.remaining > 0.0 && !bubble.text.trim().is_empty() {
                let draw = BubbleDraw::new(
                    anchor_x,
                    anchor_y,
                    tail,
                    bubble.text.clone(),
                    bubble.tone,
                    bubble_font,
                    bubble_max_w,
                );
                list.bubble(draw);
            }
        }
    }
}

// Re-export layout constants used by tests / UI.
pub use layout::TEXT_LINE_HEIGHT;
