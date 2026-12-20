//! Character panel, drink picker, context menu, tooltips and toast drawing.

use crate::data::{CharacterInfo, HoverInfo, UiData};
use crate::frame::{MenuAction, RegionId};
use crate::style::*;
use desktop_kents_core::geometry::{Rect, Vec2};
use desktop_kents_core::text;
use desktop_kents_core::view::TextAlign;

/// Panel width in UI base units.
pub const PANEL_W_BASE: f32 = 264.0;
const PAD: f32 = 10.0;
const TITLE_H: f32 = 20.0;
const SUBTITLE_H: f32 = 13.0;
const DRINKS_H: f32 = 14.0;
const PERSONA_ROW_H: f32 = 13.0;
const NEED_ROW_H: f32 = 17.0;
const PRIMARY_H: f32 = 24.0;
const SECONDARY_H: f32 = 22.0;
/// Row height of the drink picker in UI base units.
pub const PICKER_ROW_H_BASE: f32 = 22.0;

/// Geometry of the built character panel.
#[derive(Clone, Copy, Debug)]
pub struct PanelGeometry {
    pub rect: Rect,
    pub give_button: Rect,
}

/// Full compact personality block of the character panel: mood, relationship level, short
/// description, formed favorite drink and one memory/habit (in priority/display order).
pub fn panel_extra_lines(info: &CharacterInfo) -> Vec<String> {
    let mut lines = vec![
        format!("Настроение: {}", info.emotion_label),
        format!(
            "Отношения: {} · {:.0}",
            info.relationship_label, info.friendship
        ),
    ];
    let desc = info.short_description.trim();
    if !desc.is_empty() {
        lines.push(desc.to_string());
    }
    if let Some(fav) = &info.favorite_drink {
        if !fav.trim().is_empty() {
            lines.push(fav.clone());
        }
    }
    if let Some(mem) = &info.latest_memory {
        if !mem.trim().is_empty() {
            lines.push(format!("Помнит: {mem}"));
        }
    } else if let Some(habit) = info
        .formed_habits
        .iter()
        .find(|h| !h.key.starts_with("drink_preference:"))
    {
        lines.push(format!("Привычка: {}", habit.label));
    }
    lines
}

fn base_panel_height_base(info: &CharacterInfo, picker_rows: usize) -> f32 {
    let mut h = PAD + TITLE_H + SUBTITLE_H;
    if info.show_total_drinks {
        h += DRINKS_H;
    }
    if !info.needs.is_empty() {
        h += 4.0 + info.needs.len() as f32 * NEED_ROW_H + 2.0;
    }
    h += 6.0 + PRIMARY_H + 6.0 + SECONDARY_H;
    if picker_rows > 0 {
        h += 5.0 + picker_rows as f32 * PICKER_ROW_H_BASE + 8.0;
    }
    h += PAD;
    h
}

/// Height in world pixels for a panel with `extra_lines` personality rows and the picker.
pub fn panel_height_with_extras(
    info: &CharacterInfo,
    m: Metrics,
    picker_rows: usize,
    extra_lines: usize,
) -> f32 {
    let mut h = base_panel_height_base(info, picker_rows);
    if extra_lines > 0 {
        h += 2.0 + extra_lines as f32 * PERSONA_ROW_H;
    }
    m.px(h)
}

/// Height of the character panel in world pixels (full personality block), optionally expanded
/// by the drink picker.
pub fn panel_height(info: &CharacterInfo, m: Metrics, picker_rows: usize) -> f32 {
    panel_height_with_extras(info, m, picker_rows, panel_extra_lines(info).len())
}

/// Number of personality rows that fit on screen together with the panel and picker. The block is
/// a prefix of [`panel_extra_lines`] (mood and relationship first; description/favorite/memory
/// are hidden first when the panel is clamped by the desktop bounds at 2x UI + open picker).
pub fn panel_extra_count_for(info: &CharacterInfo, data: &UiData, m: Metrics, picker_rows: usize) -> usize {
    let bounds = data.geometry.bounds();
    let margin = m.px(6.0);
    let available = (bounds.h - margin * 2.0).max(m.px(80.0));
    let total = panel_extra_lines(info).len();
    for k in (0..=total).rev() {
        if panel_height_with_extras(info, m, picker_rows, k) <= available + 0.01 {
            return k;
        }
    }
    0
}

/// Computes where the character panel sits: beside the character, clamped inside the desktop.
pub fn panel_rect(info: &CharacterInfo, data: &UiData, m: Metrics, picker_rows: usize) -> Rect {
    let geo = &data.geometry;
    let bounds = geo.bounds();
    let sprite_w = geo.px(info.sprite_w);
    let sprite_h = geo.px(info.sprite_h);
    let w = m.px(PANEL_W_BASE);
    let extras = panel_extra_count_for(info, data, m, picker_rows);
    let h = panel_height_with_extras(info, m, picker_rows, extras);
    let margin = m.px(6.0);
    let gap = m.px(10.0);
    let mut x = info.x + sprite_w * 0.5 + gap;
    if x + w > bounds.right() - margin {
        x = info.x - sprite_w * 0.5 - gap - w;
    }
    let max_x = (bounds.right() - w - margin).max(bounds.x + margin);
    let x = x.clamp(bounds.x + margin, max_x);
    let max_y = (bounds.bottom() - h - margin).max(bounds.y + margin);
    let y = (info.y - sprite_h - m.px(4.0)).clamp(bounds.y + margin, max_y);
    Rect::new(x, y, w, h)
}

/// Number of rows the drink picker shows when open (`>= 1` even when no drinks exist).
pub fn picker_row_count(data: &UiData) -> usize {
    data.drinks.len().max(1)
}

/// Builds the character panel (and the expanded drink picker inside it when `picker_open`).
/// Caller must have set the builder layer to [`Z_UI_PANEL`].
pub fn build_panel(
    fb: &mut FrameBuilder,
    info: &CharacterInfo,
    picker_open: bool,
) -> PanelGeometry {
    let m = fb.m;
    let picker_rows = if picker_open { picker_row_count(fb.data) } else { 0 };
    let rect = panel_rect(info, fb.data, m, picker_rows);
    fb.set_z(Z_UI_PANEL);
    fb.window(rect, COLOR_WINDOW_BORDER);

    let x0 = rect.x + m.px(PAD);
    let inner_w = rect.w - 2.0 * m.px(PAD);
    let mut y = rect.y + m.px(PAD);

    // --- Title row ---------------------------------------------------------------------------
    let close_size = m.px(16.0);
    let title_rect = Rect::new(x0, y, inner_w - close_size - m.px(4.0), m.px(TITLE_H));
    let title = m.truncate(&info.name, FONT_TITLE, title_rect.w);
    fb.text_in(x0, title_rect, &title, FONT_TITLE, COLOR_TEXT, TextAlign::Left);
    let close_rect = Rect::new(
        rect.right() - m.px(PAD) - close_size,
        y + (m.px(TITLE_H) - close_size) * 0.5,
        close_size,
        close_size,
    );
    fb.button(RegionId::PanelClose, close_rect, "X", ButtonKind::Normal, FONT_BODY, true);
    y += m.px(TITLE_H);

    // --- Subtitle: state + irritation level ---------------------------------------------------
    let sub = format!("{} · {}", info.state_label, info.irritation_level.label_ru());
    let sub_rect = Rect::new(x0, y, inner_w, m.px(SUBTITLE_H));
    let sub = m.truncate(&sub, FONT_BODY, inner_w);
    fb.text_in(x0, sub_rect, &sub, FONT_BODY, COLOR_TEXT_MUTED, TextAlign::Left);
    y += m.px(SUBTITLE_H);

    // --- Compact personality block (mood, relationship, description, favorite, memory) -------
    let extra_count = panel_extra_count_for(info, fb.data, m, picker_rows);
    let extra_lines = panel_extra_lines(info);
    if extra_count > 0 {
        y += m.px(2.0);
        for line in extra_lines.iter().take(extra_count) {
            let row = Rect::new(x0, y, inner_w, m.px(PERSONA_ROW_H));
            let shown = m.truncate(line, FONT_BODY, inner_w);
            fb.text_in(x0, row, &shown, FONT_BODY, COLOR_TEXT_MUTED, TextAlign::Left);
            y += m.px(PERSONA_ROW_H);
        }
    }

    // --- Drinks counter -----------------------------------------------------------------------
    if info.show_total_drinks {
        let row = Rect::new(x0, y, inner_w, m.px(DRINKS_H));
        let label = m.truncate(&info.drinks_label, FONT_BODY, inner_w - m.px(48.0));
        fb.text_in(x0, row, &label, FONT_BODY, COLOR_TEXT_MUTED, TextAlign::Left);
        fb.text_in(
            row.right(),
            row,
            &info.total_drinks.to_string(),
            FONT_BODY,
            COLOR_ACCENT,
            TextAlign::Right,
        );
        y += m.px(DRINKS_H);
    }

    // --- Need bars ----------------------------------------------------------------------------
    if !info.needs.is_empty() {
        y += m.px(2.0);
        let label_w = m.px(98.0);
        let value_w = m.px(28.0);
        let bar_h = m.px(9.0);
        let inset = m.px(1.0).max(1.0);
        for need in &info.needs {
            let row = Rect::new(x0, y, inner_w, m.px(NEED_ROW_H));
            let label = m.truncate(&need.name, FONT_BODY, label_w - m.px(2.0));
            fb.text_in(x0, row, &label, FONT_BODY, COLOR_TEXT, TextAlign::Left);

            let bar_x = x0 + label_w + m.px(2.0);
            let bar_w = (inner_w - label_w - value_w - m.px(6.0)).max(m.px(8.0));
            let bar = Rect::new(bar_x, row.y + (row.h - bar_h) * 0.5, bar_w, bar_h);
            fb.bordered(bar, COLOR_BAR_BG, COLOR_BAR_BORDER, inset);
            let fill_w = ((bar.w - inset * 2.0) * need.fraction).max(0.0);
            if fill_w > 0.3 {
                fb.fill(
                    Rect::new(bar.x + inset, bar.y + inset, fill_w, (bar.h - inset * 2.0).max(1.0)),
                    need_color(&need.id),
                );
            }
            fb.text_in(row.right(), row, &format!("{:.0}", need.value), FONT_BODY, COLOR_TEXT, TextAlign::Right);
            y += m.px(NEED_ROW_H);
        }
        y += m.px(2.0);
    }

    // --- Divider + action buttons -------------------------------------------------------------
    y += m.px(4.0);
    fb.separator(x0, y, inner_w);
    y += m.px(1.0) + m.px(5.0);

    let give_rect = Rect::new(x0, y, inner_w, m.px(PRIMARY_H));
    let give_label = if picker_open { "Выберите напиток" } else { "Дать напиток" };
    fb.button(
        RegionId::PanelGiveDrink,
        give_rect,
        give_label,
        ButtonKind::Primary,
        FONT_BODY,
        true,
    );
    y += m.px(PRIMARY_H) + m.px(6.0);

    let gap = m.px(5.0);
    let w3 = (inner_w - 2.0 * gap) / 3.0;
    let secondary: [(&str, RegionId); 3] = [
        ("Поговорить", RegionId::PanelTalk),
        ("Покормить", RegionId::PanelFeed),
        ("Погладить", RegionId::PanelPet),
    ];
    for (i, (label, id)) in secondary.into_iter().enumerate() {
        let r = Rect::new(x0 + i as f32 * (w3 + gap), y, w3, m.px(SECONDARY_H));
        fb.button(id, r, label, ButtonKind::Normal, FONT_BODY, true);
    }
    y += m.px(SECONDARY_H);

    // --- Drink picker (expanded inside the panel) ---------------------------------------------
    if picker_open {
        y += m.px(5.0);
        let row_h = m.px(PICKER_ROW_H_BASE);
        let list = Rect::new(x0, y, inner_w, picker_rows as f32 * row_h);
        fb.bordered(list, COLOR_WINDOW_INNER, COLOR_BUTTON_BORDER, m.px(1.0).max(1.0));
        if fb.data.drinks.is_empty() {
            let row = Rect::new(list.x + m.px(2.0), list.y, list.w - m.px(4.0), row_h);
            fb.text_in(
                row.x + m.px(6.0),
                row,
                "Нет доступных напитков",
                FONT_BODY,
                COLOR_TEXT_MUTED,
                TextAlign::Left,
            );
        } else {
            for (i, drink) in fb.data.drinks.iter().enumerate() {
                let row = Rect::new(list.x + m.px(2.0), list.y + i as f32 * row_h, list.w - m.px(4.0), row_h);
                let id = RegionId::DrinkOption {
                    instance_id: info.instance_id.clone(),
                    item_def: drink.def_id.clone(),
                };
                fb.row(Some(id), row, &drink.name, FONT_BODY, RowStyle::Normal, true);
                let tag = if drink.alcoholic { "алк." } else { "б/а" };
                let tag_color = if drink.alcoholic { COLOR_WARN } else { COLOR_INFO };
                fb.text_in(row.right() - m.px(6.0), row, tag, FONT_BODY, tag_color, TextAlign::Right);
            }
        }
    }

    PanelGeometry {
        rect,
        give_button: give_rect,
    }
}

/// State of the open context menu.
#[derive(Clone, Debug, PartialEq)]
pub struct ContextMenuState {
    pub instance_id: String,
    /// World-space point where the menu was requested.
    pub pos: Vec2,
}

/// Order of context menu entries; `None` inserts a separator.
pub const CONTEXT_MENU_ITEMS: [Option<MenuAction>; 10] = [
    Some(MenuAction::Talk),
    Some(MenuAction::Stats),
    Some(MenuAction::Give),
    Some(MenuAction::Pet),
    None,
    Some(MenuAction::Move),
    Some(MenuAction::Hide),
    Some(MenuAction::Settings),
    None,
    Some(MenuAction::Remove),
];

/// Builds the right-click context menu at [`Z_UI_MENU`].
pub fn build_context_menu(fb: &mut FrameBuilder, menu: &ContextMenuState) {
    let m = fb.m;
    fb.set_z(Z_UI_MENU);
    let pad_x = m.px(12.0);
    let max_w = CONTEXT_MENU_ITEMS
        .iter()
        .flatten()
        .map(|a| m.text_w(a.label_ru(), FONT_BODY))
        .fold(0.0_f32, f32::max);
    let w = (max_w + pad_x * 2.0 + m.px(8.0)).max(m.px(160.0));
    let row_h = m.px(22.0);
    let sep_h = m.px(7.0);
    let content_h: f32 = CONTEXT_MENU_ITEMS
        .iter()
        .map(|i| if i.is_some() { row_h } else { sep_h })
        .sum();
    let h = content_h + m.px(8.0);
    let bounds = fb.bounds();
    let margin = m.px(4.0);
    let max_x = (bounds.right() - w - margin).max(bounds.x + margin);
    let max_y = (bounds.bottom() - h - margin).max(bounds.y + margin);
    // The menu opens beside the character (not at the cursor) so it never covers him:
    // preferred position is to the right of the sprite with its top near the head; if there is
    // no room on the right it flips to the left side.
    let (anchor_x, anchor_y) = match fb.data.character(&menu.instance_id) {
        Some(info) => {
            let geo = &fb.data.geometry;
            let sw = geo.px(info.sprite_w);
            let sh = geo.px(info.sprite_h);
            let gap = m.px(8.0);
            let mut x = info.x + sw * 0.5 + gap;
            if x + w > bounds.right() - margin {
                x = info.x - sw * 0.5 - gap - w;
            }
            (x, info.y - sh - m.px(6.0))
        }
        None => (menu.pos.x, menu.pos.y),
    };
    let x = anchor_x.clamp(bounds.x + margin, max_x);
    let y = anchor_y.clamp(bounds.y + margin, max_y);
    let rect = Rect::new(x, y, w, h);
    fb.window(rect, COLOR_BUTTON_BORDER);

    let mut cy = rect.y + m.px(4.0);
    for item in CONTEXT_MENU_ITEMS {
        match item {
            None => {
                fb.separator(rect.x + m.px(6.0), cy + sep_h * 0.5, rect.w - m.px(12.0));
                cy += sep_h;
            }
            Some(action) => {
                let r = Rect::new(rect.x + m.px(2.0), cy, rect.w - m.px(4.0), row_h);
                let style = if action == MenuAction::Remove {
                    RowStyle::Danger
                } else {
                    RowStyle::Normal
                };
                let id = RegionId::MenuAction {
                    instance_id: menu.instance_id.clone(),
                    action,
                };
                fb.row(Some(id), r, action.label_ru(), FONT_BODY, style, true);
                cy += row_h;
            }
        }
    }
}

/// Hint text shown next to the cursor for the current mode / engine hover target.
pub fn hint_text(move_mode_active: bool, data: &UiData) -> Option<String> {
    if move_mode_active {
        return Some("Кликните, куда переместить · ПКМ — отмена".to_string());
    }
    match &data.hover {
        Some(HoverInfo::Character { .. }) => Some("ЛКМ — открыть панель · ПКМ — действия".to_string()),
        Some(HoverInfo::Item { trashable: true, .. }) => {
            Some("Перетащите предмет в корзину, чтобы выбросить".to_string())
        }
        Some(HoverInfo::Item { trashable: false, .. }) => Some("Предмет можно перетащить".to_string()),
        Some(HoverInfo::BreakButton) => Some("ЛКМ — согласиться на перерыв".to_string()),
        None => None,
    }
}

/// Builds a small tooltip near the cursor at [`Z_UI_TOOLTIP`].
pub fn build_tooltip(fb: &mut FrameBuilder, text: &str) {
    if text.is_empty() {
        return;
    }
    let m = fb.m;
    fb.set_z(Z_UI_TOOLTIP);
    let cursor = fb.data.cursor;
    let bounds = fb.bounds();
    let pad_x = m.px(7.0);
    let pad_y = m.px(4.0);
    let tw = m.text_w(text, FONT_BODY);
    let w = tw + pad_x * 2.0;
    let h = m.line_h(FONT_BODY) + pad_y * 2.0;
    let margin = m.px(4.0);
    // Hovering a character: show the hint above his head, never on top of him. Otherwise show it
    // just above the cursor (falls back below when there is no room at the top).
    let (desired_x, desired_y) = match &fb.data.hover {
        Some(HoverInfo::Character { instance_id, .. }) => match fb.data.character(instance_id) {
            Some(info) => (
                info.x - w * 0.5,
                info.y - fb.data.geometry.px(info.sprite_h) - m.px(10.0) - h,
            ),
            None => (cursor.x - w * 0.5, cursor.y - h - m.px(14.0)),
        },
        _ => {
            let y = cursor.y - h - m.px(14.0);
            if y < bounds.y + margin {
                (cursor.x - w * 0.5, cursor.y + m.px(18.0))
            } else {
                (cursor.x - w * 0.5, y)
            }
        }
    };
    let max_x = (bounds.right() - w - margin).max(bounds.x + margin);
    let max_y = (bounds.bottom() - h - margin).max(bounds.y + margin);
    let x = desired_x.clamp(bounds.x + margin, max_x);
    let y = desired_y.clamp(bounds.y + margin, max_y);
    let rect = Rect::new(x, y, w, h);
    fb.bordered(rect, COLOR_TOOLTIP_BG, COLOR_TOOLTIP_BORDER, m.px(1.0).max(1.0));
    fb.text_centered(rect, text, FONT_BODY, COLOR_TEXT);
}

/// Builds the transient toast notification at the bottom centre of the desktop.
pub fn build_toast(fb: &mut FrameBuilder, text: &str, alpha: f32) {
    if text.is_empty() || alpha <= 0.0 {
        return;
    }
    let m = fb.m;
    fb.set_z(Z_UI_TOAST);
    let bounds = fb.bounds();
    let pad_x = m.px(12.0);
    let pad_y = m.px(7.0);
    let tw = (m.text_w(text, FONT_BODY) + pad_x * 2.0).min(bounds.w - m.px(16.0));
    let w = tw.max(m.px(60.0));
    let h = m.line_h(FONT_BODY) + pad_y * 2.0;
    // Toasts appear at the top centre so they never cover the character walking on the floor.
    let x = bounds.center().x - w * 0.5;
    let y = bounds.y + m.px(16.0);
    let rect = Rect::new(x, y, w, h);
    let mut rd = desktop_kents_core::view::RectDraw::new(rect, [COLOR_TOOLTIP_BG[0], COLOR_TOOLTIP_BG[1], COLOR_TOOLTIP_BG[2], COLOR_TOOLTIP_BG[3] * alpha])
        .with_z(fb.z())
        .with_border([COLOR_ACCENT[0], COLOR_ACCENT[1], COLOR_ACCENT[2], alpha], m.px(1.0).max(1.0));
    fb.draw.rect({
        rd.z = fb.z();
        rd
    });
    let shown = m.truncate(text, FONT_BODY, w - pad_x * 2.0);
    let font_px = m.font(FONT_BODY);
    let line_h = text::line_height(font_px);
    fb.text(
        rect.center().x,
        rect.y + (rect.h - line_h) * 0.5,
        &shown,
        font_px,
        [COLOR_TEXT[0], COLOR_TEXT[1], COLOR_TEXT[2], alpha],
        TextAlign::Center,
    );
}
