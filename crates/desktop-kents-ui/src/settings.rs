//! In-overlay settings window: general options, timers, event history and the character manager.

use crate::data::{CharacterInfo, UiData};
use crate::frame::{EnvToggleKind, RegionId, SettingsTab};
use crate::style::*;
use desktop_kents_core::environment::{
    display_name_for_process, process_key, ApplicationCategory, EnvironmentDialogueFrequency,
    EnvironmentSettings,
};
use desktop_kents_core::geometry::Rect;
use desktop_kents_core::settings::BreakFrequency;
use desktop_kents_core::view::{rgba, RectDraw, TextAlign};

/// Settings window size in UI base units (clamped to the desktop bounds).
pub const SETTINGS_W_BASE: f32 = 520.0;
pub const SETTINGS_H_BASE: f32 = 430.0;

/// Label choices for new timers.
pub const TIMER_LABELS: [&str; 3] = ["Перерыв", "Работа", "Обед"];
/// Quick duration presets in minutes.
pub const TIMER_PRESETS: [u32; 5] = [5, 15, 25, 45, 60];
pub const TIMER_MIN_MINUTES: u32 = 5;
pub const TIMER_MAX_MINUTES: u32 = 120;
pub const TIMER_STEP_MINUTES: u32 = 5;

const HISTORY_ROW_H_BASE: f32 = 15.0;
const HISTORY_HEADER_H_BASE: f32 = 20.0;

/// Mutable view state of the settings window (owned by [`crate::Ui`]).
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsView {
    pub tab: SettingsTab,
    pub timer_minutes: u32,
    pub timer_label_idx: usize,
    /// 0 = newest entry at the top; each step skips one visible page.
    pub history_scroll: usize,
    /// Selected character on the "Характер" tab (`None` = first character on screen).
    pub profile_selected: Option<String>,
    /// Two-step confirmation of the "Сбросить историю" action.
    pub reset_confirm: bool,
    /// Page of the "Окружение" tab (0 = main toggles/thresholds, 1 = categories/apps).
    pub env_page: usize,
}

impl SettingsView {
    pub fn new(tab: SettingsTab) -> Self {
        Self {
            tab,
            timer_minutes: 25,
            timer_label_idx: 0,
            history_scroll: 0,
            profile_selected: None,
            reset_confirm: false,
            env_page: 0,
        }
    }
}

impl Default for SettingsView {
    fn default() -> Self {
        Self::new(SettingsTab::Main)
    }
}

impl SettingsView {
    pub fn timer_label(&self) -> &'static str {
        TIMER_LABELS[self.timer_label_idx.min(TIMER_LABELS.len() - 1)]
    }
}

/// Window rectangle centred inside the virtual desktop.
pub fn settings_rect(data: &UiData, m: Metrics) -> Rect {
    let bounds = data.geometry.bounds();
    let margin = m.px(8.0);
    let w = m.px(SETTINGS_W_BASE).min((bounds.w - margin * 2.0).max(m.px(220.0)));
    let h = m.px(SETTINGS_H_BASE).min((bounds.h - margin * 2.0).max(m.px(220.0)));
    Rect::new(bounds.center().x - w * 0.5, bounds.center().y - h * 0.5, w, h)
}

/// Content area of the settings window (below header and tabs).
fn content_rect(data: &UiData, m: Metrics) -> Rect {
    let rect = settings_rect(data, m);
    let pad = m.px(10.0);
    let top = rect.y + pad + m.px(24.0) + m.px(22.0) + m.px(4.0) + m.px(1.0) + m.px(6.0);
    Rect::new(
        rect.x + pad,
        top,
        rect.w - pad * 2.0,
        (rect.bottom() - pad - top).max(0.0),
    )
}

/// List rectangle of the history tab.
pub fn history_list_rect(data: &UiData, m: Metrics) -> Rect {
    let content = content_rect(data, m);
    let header = m.px(HISTORY_HEADER_H_BASE);
    Rect::new(
        content.x,
        content.y + header,
        content.w,
        (content.h - header).max(0.0),
    )
}

/// Number of history rows visible at once.
pub fn history_visible_rows(data: &UiData, m: Metrics) -> usize {
    let list = history_list_rect(data, m);
    let row_h = m.px(HISTORY_ROW_H_BASE);
    (((list.h - m.px(10.0)) / row_h).floor() as isize).max(1) as usize
}

/// Maximum valid `history_scroll` value (in entries).
pub fn history_max_scroll(data: &UiData, m: Metrics) -> usize {
    data.history.len().saturating_sub(history_visible_rows(data, m))
}

/// Formats world time (seconds) as `mm:ss` or `h:mm:ss`.
pub fn fmt_clock(secs: f64) -> String {
    let total = if secs.is_finite() { secs.max(0.0).floor() as u64 } else { 0 };
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Formats remaining timer time as `mm:ss` (rounded up so a running timer never shows 00:00 early).
pub fn fmt_remaining(secs: f32) -> String {
    let total = if secs.is_finite() { secs.max(0.0).ceil() as u64 } else { 0 };
    format!("{:02}:{:02}", total / 60, total % 60)
}

fn history_color(kind: &str) -> [f32; 4] {
    match kind {
        "character_angry" | "irritation_level_changed" | "refused_work" | "beg_ignored"
        | "drink_interrupted" | "character_removed" | "item_trashed" => rgba(246, 150, 136, 1.0),
        "break_offered" | "break_offer_ended" | "timer_finished" => COLOR_ACCENT,
        "drink_consumed" | "work_completed" | "character_spawned" => COLOR_SUCCESS,
        "prank_performed" | "virtual_icons_spawned" => rgba(206, 160, 240, 1.0),
        "environment_application_opened" | "environment_foreground_changed"
        | "environment_application_category_changed" | "environment_context_changed"
        | "environment_fullscreen_started" => COLOR_INFO,
        "environment_user_active" | "environment_fullscreen_ended" => COLOR_SUCCESS,
        "environment_user_away" => COLOR_WARN,
        "environment_application_closed" | "environment_user_idle" => COLOR_TEXT_MUTED,
        "character_interacted" | "item_created" | "item_picked_up" | "item_consumed"
        | "item_removed" => COLOR_INFO,
        _ => COLOR_TEXT,
    }
}

fn row_label(fb: &mut FrameBuilder, row: Rect, label: &str) {
    let m = fb.m;
    fb.text_in(row.x + m.px(4.0), row, label, FONT_BODY, COLOR_TEXT, TextAlign::Left);
}

/// Toggle button: amber "Вкл" when on, dark "Выкл" when off.
fn toggle(fb: &mut FrameBuilder, id: RegionId, rect: Rect, on: bool) {
    let m = fb.m;
    let hovered = fb.is_hovered(&id);
    let pressed = fb.is_pressed(&id);
    let (fill, border, text_color) = if on {
        let fill = if pressed {
            COLOR_ACCENT_PRESSED
        } else if hovered {
            COLOR_ACCENT_HOVER
        } else {
            COLOR_ACCENT
        };
        (fill, COLOR_TEXT_DARK, COLOR_TEXT_DARK)
    } else {
        let fill = if pressed {
            COLOR_BUTTON_PRESSED
        } else if hovered {
            COLOR_BUTTON_HOVER
        } else {
            COLOR_BUTTON
        };
        (fill, COLOR_BUTTON_BORDER, COLOR_TEXT)
    };
    fb.bordered(rect, fill, border, m.px(1.0).max(1.0));
    fb.text_centered(rect, if on { "Вкл" } else { "Выкл" }, FONT_BODY, text_color);
    fb.region(id, rect, true);
}

/// Segmented / chip option.
fn option(fb: &mut FrameBuilder, id: RegionId, rect: Rect, label: &str, active: bool) {
    let m = fb.m;
    let hovered = fb.is_hovered(&id);
    let pressed = fb.is_pressed(&id);
    let fill = if active {
        COLOR_BUTTON_ACTIVE
    } else if pressed {
        COLOR_BUTTON_PRESSED
    } else if hovered {
        COLOR_BUTTON_HOVER
    } else {
        COLOR_BUTTON
    };
    let border = if active {
        COLOR_BUTTON_ACTIVE_BORDER
    } else {
        COLOR_BUTTON_BORDER
    };
    let color = if active { COLOR_TEXT } else { COLOR_TEXT_MUTED };
    fb.bordered(rect, fill, border, m.px(1.0).max(1.0));
    fb.text_centered(rect, label, FONT_BODY, color);
    fb.region(id, rect, true);
}

fn draw_tabs(fb: &mut FrameBuilder, active: SettingsTab, x0: f32, y: f32, tab_h: f32) {
    let m = fb.m;
    let mut tx = x0;
    for tab in SettingsTab::ALL {
        let w = m.text_w(tab.label_ru(), FONT_BODY) + m.px(18.0);
        let r = Rect::new(tx, y, w, tab_h);
        option(fb, RegionId::SettingsTab(tab), r, tab.label_ru(), active == tab);
        tx += w + m.px(4.0);
    }
}

/// Builds the settings window at [`Z_UI_WINDOW`].
pub fn build_settings(fb: &mut FrameBuilder, view: &SettingsView) {
    let m = fb.m;
    fb.set_z(Z_UI_WINDOW);
    let rect = settings_rect(fb.data, m);
    fb.window(rect, COLOR_WINDOW_BORDER);
    let pad = m.px(10.0);
    let x0 = rect.x + pad;
    let inner_w = rect.w - pad * 2.0;
    let mut y = rect.y + pad;

    // Title + close.
    let close = m.px(16.0);
    let title_rect = Rect::new(x0, y, inner_w - close - m.px(4.0), m.px(20.0));
    fb.text_in(x0, title_rect, "Настройки", FONT_TITLE, COLOR_TEXT, TextAlign::Left);
    let close_rect = Rect::new(
        rect.right() - pad - close,
        y + (m.px(20.0) - close) * 0.5,
        close,
        close,
    );
    fb.button(RegionId::SettingsClose, close_rect, "X", ButtonKind::Normal, FONT_BODY, true);
    y += m.px(24.0);

    // Tabs.
    let tab_h = m.px(22.0);
    draw_tabs(fb, view.tab, x0, y, tab_h);
    y += tab_h + m.px(4.0);
    fb.separator(x0, y, inner_w);
    y += m.px(1.0) + m.px(6.0);

    let content = Rect::new(x0, y, inner_w, (rect.bottom() - pad - y).max(0.0));
    match view.tab {
        SettingsTab::Main => build_main_tab(fb, content),
        SettingsTab::Timers => build_timers_tab(fb, content, view),
        SettingsTab::History => build_history_tab(fb, content, view),
        SettingsTab::Characters => build_characters_tab(fb, content),
        SettingsTab::Character => build_character_tab(fb, content, view),
        SettingsTab::Environment => build_environment_tab(fb, content, view),
    }
}

// --- Main tab -----------------------------------------------------------------------------------

fn build_main_tab(fb: &mut FrameBuilder, content: Rect) {
    let m = fb.m;
    let settings = fb.data.settings.clone();
    let x = content.x;
    let w = content.w;
    let settings = &settings;
    // Eight rows + footer note. When the window is clamped by a small work area at a large UI
    // scale, rows are packed tighter and the note is dropped so every control stays visible.
    let content_h_base = content.h / m.scale();
    let with_note_base = 8.0 * 28.0 + 13.0 + 25.0;
    let (row_h_base, show_note) = if content_h_base >= with_note_base {
        (28.0, true)
    } else if content_h_base >= 8.0 * 18.0 + 13.0 + 25.0 {
        (((content_h_base - 13.0 - 25.0) / 8.0).clamp(18.0, 28.0), true)
    } else {
        (((content_h_base - 13.0) / 8.0).clamp(16.0, 28.0), false)
    };
    let rh = m.px(row_h_base);
    let ctrl_h = m.px((row_h_base - 2.0).min(20.0).max(12.0));
    let mut y = content.y;

    // 1. Break frequency: segmented control.
    {
        let row = Rect::new(x, y, w, rh);
        row_label(fb, row, "Частота предложений перерыва");
        let labels = BreakFrequency::ALL.map(|f| f.label_ru());
        let gap = m.px(4.0);
        let widths: Vec<f32> = labels.iter().map(|l| m.text_w(l, FONT_BODY) + m.px(14.0)).collect();
        let total: f32 = widths.iter().sum::<f32>() + gap * (labels.len() - 1) as f32;
        let mut cx = row.right() - total;
        for (i, freq) in BreakFrequency::ALL.into_iter().enumerate() {
            let r = Rect::new(cx, y + (rh - ctrl_h) * 0.5, widths[i], ctrl_h);
            option(
                fb,
                RegionId::BreakFreq(freq),
                r,
                labels[i],
                settings.break_frequency == freq,
            );
            cx += widths[i] + gap;
        }
        y += rh;
    }

    // 2. Auto break offers.
    {
        let row = Rect::new(x, y, w, rh);
        row_label(fb, row, "Автоматические предложения перерыва");
        let tw = m.px(74.0);
        let r = Rect::new(row.right() - tw, y + (rh - ctrl_h) * 0.5, tw, ctrl_h);
        toggle(fb, RegionId::ToggleAutoBreak, r, settings.auto_break_offers);
        y += rh;
    }

    // 3. Character / world scale: 1x / 2x / 3x (character, items, bin, bubbles, break button).
    {
        let row = Rect::new(x, y, w, rh);
        row_label(fb, row, "Масштаб персонажа и предметов");
        let gap = m.px(4.0);
        let sw = m.px(42.0);
        let total = sw * 3.0 + gap * 2.0;
        let mut cx = row.right() - total;
        for (i, v) in [1u32, 2, 3].into_iter().enumerate() {
            let r = Rect::new(cx, y + (rh - ctrl_h) * 0.5, sw, ctrl_h);
            let active = (settings.character_scale - v as f32).abs() < 0.01;
            option(fb, RegionId::Scale(v), r, &format!("{v}x"), active);
            cx += sw + gap;
            let _ = i;
        }
        y += rh;
    }

    // 4. Interface scale: 1x / 1.5x / 2x (panels, menus, settings, tooltips, all UI text).
    {
        let row = Rect::new(x, y, w, rh);
        row_label(fb, row, "Масштаб интерфейса");
        let gap = m.px(4.0);
        let sw = m.px(42.0);
        let total = sw * 3.0 + gap * 2.0;
        let mut cx = row.right() - total;
        for (v, label) in [(10u32, "1x"), (15, "1.5x"), (20, "2x")] {
            let r = Rect::new(cx, y + (rh - ctrl_h) * 0.5, sw, ctrl_h);
            let active = (settings.ui_scale - v as f32 / 10.0).abs() < 0.01;
            option(fb, RegionId::UiScale(v), r, label, active);
            cx += sw + gap;
        }
        y += rh;
    }

    // 5. Eco mode.
    {
        let row = Rect::new(x, y, w, rh);
        row_label(fb, row, "Эко-режим (лимит FPS, меньше нагрузки)");
        let tw = m.px(74.0);
        let r = Rect::new(row.right() - tw, y + (rh - ctrl_h) * 0.5, tw, ctrl_h);
        toggle(fb, RegionId::ToggleEco, r, settings.eco_mode);
        y += rh;
    }

    // 6. Sound.
    {
        let row = Rect::new(x, y, w, rh);
        row_label(fb, row, "Звук");
        let tw = m.px(74.0);
        let r = Rect::new(row.right() - tw, y + (rh - ctrl_h) * 0.5, tw, ctrl_h);
        toggle(fb, RegionId::ToggleSound, r, settings.sound_enabled);
        y += rh;
    }

    // 7. Volume: [-] [bar] [+].
    {
        let row = Rect::new(x, y, w, rh);
        row_label(fb, row, "Громкость");
        let btn_w = m.px(24.0);
        let bar_w = m.px(120.0);
        let gap = m.px(5.0);
        let total = btn_w * 2.0 + bar_w + gap * 2.0;
        let mut cx = row.right() - total;
        let by = y + (rh - ctrl_h) * 0.5;
        let minus = Rect::new(cx, by, btn_w, ctrl_h);
        fb.button(RegionId::VolumeDown, minus, "-", ButtonKind::Normal, FONT_BODY, true);
        cx += btn_w + gap;
        let bar = Rect::new(cx, by, bar_w, ctrl_h);
        let enabled_alpha = if settings.sound_enabled { 1.0 } else { 0.45 };
        let inset = m.px(1.0).max(1.0);
        fb.bordered(bar, COLOR_BAR_BG, COLOR_BAR_BORDER, inset);
        let fill_w = ((bar.w - inset * 2.0) * settings.sound_volume.clamp(0.0, 1.0)).max(0.0);
        if fill_w > 0.3 {
            fb.fill(
                Rect::new(bar.x + inset, bar.y + inset, fill_w, (bar.h - inset * 2.0).max(1.0)),
                [COLOR_ACCENT[0], COLOR_ACCENT[1], COLOR_ACCENT[2], enabled_alpha],
            );
        }
        let pct = format!("{:.0}%", settings.sound_volume.clamp(0.0, 1.0) * 100.0);
        fb.text_centered_shadow(bar, &pct, FONT_BODY, COLOR_TEXT);
        cx += bar_w + gap;
        let plus = Rect::new(cx, by, btn_w, ctrl_h);
        fb.button(RegionId::VolumeUp, plus, "+", ButtonKind::Normal, FONT_BODY, true);
        y += rh;
    }

    // 8. Autostart.
    {
        let row = Rect::new(x, y, w, rh);
        row_label(fb, row, "Запускать вместе с системой");
        let tw = m.px(74.0);
        let r = Rect::new(row.right() - tw, y + (rh - ctrl_h) * 0.5, tw, ctrl_h);
        toggle(fb, RegionId::ToggleAutostart, r, settings.launch_at_startup);
        y += rh;
    }

    if show_note {
        y += m.px(4.0);
        fb.separator(x, y, w);
        y += m.px(1.0) + m.px(8.0);
        fb.paragraph(
            x + m.px(4.0),
            y,
            "Изменения применяются и сохраняются автоматически. Скрыть или показать всех можно через меню в трее.",
            FONT_BODY,
            COLOR_TEXT_MUTED,
            w - m.px(8.0),
            2,
        );
    }
}

// --- Timers tab ---------------------------------------------------------------------------------

fn build_timers_tab(fb: &mut FrameBuilder, content: Rect, view: &SettingsView) {
    let m = fb.m;
    let x = content.x;
    let w = content.w;
    let mut y = content.y;
    let row_h = m.px(22.0);

    let header = Rect::new(x, y, w, m.px(16.0));
    fb.text_in(x + m.px(2.0), header, "Активные таймеры", FONT_BODY, COLOR_ACCENT, TextAlign::Left);
    y += m.px(18.0);

    let timers = fb.data.timers.clone();
    if timers.is_empty() {
        let r = Rect::new(x, y, w, row_h);
        fb.text_in(
            x + m.px(6.0),
            r,
            "Нет активных таймеров",
            FONT_BODY,
            COLOR_TEXT_MUTED,
            TextAlign::Left,
        );
        y += row_h;
    } else {
        for t in timers.iter().take(4) {
            let r = Rect::new(x, y, w, row_h);
            let cancel_w = m.px(72.0);
            let cancel = Rect::new(r.right() - cancel_w - m.px(2.0), y + m.px(1.0), cancel_w, row_h - m.px(2.0));
            let label = format!("{} — {}", t.label, fmt_remaining(t.remaining_secs));
            let label = m.truncate(&label, FONT_BODY, r.w - cancel_w - m.px(16.0));
            fb.text_in(x + m.px(4.0), r, &label, FONT_BODY, COLOR_TEXT, TextAlign::Left);
            fb.button(
                RegionId::TimerCancel(t.id.clone()),
                cancel,
                "Отмена",
                ButtonKind::Normal,
                FONT_BODY,
                true,
            );
            y += row_h;
        }
        if timers.len() > 4 {
            let r = Rect::new(x, y, w, m.px(16.0));
            fb.text_in(
                x + m.px(6.0),
                r,
                &format!("… и ещё {} (всего {})", timers.len() - 4, timers.len()),
                FONT_BODY,
                COLOR_TEXT_MUTED,
                TextAlign::Left,
            );
            y += m.px(16.0);
        }
    }

    y += m.px(4.0);
    fb.separator(x, y, w);
    y += m.px(1.0) + m.px(8.0);

    // New timer.
    let header = Rect::new(x, y, w, m.px(16.0));
    fb.text_in(x + m.px(2.0), header, "Новый таймер", FONT_BODY, COLOR_ACCENT, TextAlign::Left);
    y += m.px(18.0);

    // Label chips.
    let mut cx = x;
    for (i, label) in TIMER_LABELS.iter().enumerate() {
        let cw = m.text_w(label, FONT_BODY) + m.px(18.0);
        let r = Rect::new(cx, y + m.px(1.0), cw, m.px(20.0));
        option(fb, RegionId::TimerLabel(i), r, label, view.timer_label_idx == i);
        cx += cw + m.px(5.0);
    }
    y += m.px(26.0);

    // Duration adjuster: [-] 25 мин [+].
    let row = Rect::new(x, y, w, m.px(24.0));
    row_label(fb, row, "Длительность");
    let btn_w = m.px(26.0);
    let val_w = m.px(68.0);
    let gap = m.px(4.0);
    let group_w = btn_w * 2.0 + val_w + gap * 2.0;
    let mut gx = row.right() - group_w;
    let minus = Rect::new(gx, row.y + m.px(1.0), btn_w, m.px(22.0));
    fb.button(
        RegionId::TimerMinutesDown,
        minus,
        "-",
        ButtonKind::Normal,
        FONT_BODY,
        view.timer_minutes > TIMER_MIN_MINUTES,
    );
    gx += btn_w + gap;
    let val_rect = Rect::new(gx, row.y + m.px(1.0), val_w, m.px(22.0));
    fb.bordered(val_rect, COLOR_WINDOW_INNER, COLOR_BUTTON_BORDER, m.px(1.0).max(1.0));
    fb.text_centered(val_rect, &format!("{} мин", view.timer_minutes), FONT_BODY, COLOR_TEXT);
    gx += val_w + gap;
    let plus = Rect::new(gx, row.y + m.px(1.0), btn_w, m.px(22.0));
    fb.button(
        RegionId::TimerMinutesUp,
        plus,
        "+",
        ButtonKind::Normal,
        FONT_BODY,
        view.timer_minutes < TIMER_MAX_MINUTES,
    );
    y += m.px(28.0);

    // Presets.
    let mut cx = x + m.px(4.0);
    for preset in TIMER_PRESETS {
        let label = format!("{preset} мин");
        let cw = m.text_w(&label, FONT_BODY) + m.px(14.0);
        let r = Rect::new(cx, y + m.px(1.0), cw, m.px(20.0));
        option(fb, RegionId::TimerPreset(preset), r, &label, view.timer_minutes == preset);
        cx += cw + m.px(5.0);
    }
    y += m.px(28.0);

    // Start button.
    let start_w = m.px(190.0).min(w);
    let start = Rect::new(x, y, start_w, m.px(24.0));
    fb.button(
        RegionId::TimerStart,
        start,
        "Запустить таймер",
        ButtonKind::Primary,
        FONT_BODY,
        true,
    );
    y += m.px(30.0);

    fb.paragraph(
        x + m.px(2.0),
        y,
        "Когда таймер закончится, Кент предложит перерыв. Частота предложений настраивается на вкладке «Основные».",
        FONT_BODY,
        COLOR_TEXT_MUTED,
        w - m.px(4.0),
        3,
    );
}

// --- History tab --------------------------------------------------------------------------------

fn build_history_tab(fb: &mut FrameBuilder, content: Rect, view: &SettingsView) {
    let m = fb.m;
    let x = content.x;
    let top_h = m.px(HISTORY_HEADER_H_BASE);
    let top = Rect::new(x, content.y, content.w, top_h);
    let total = fb.data.history_total;
    let header = format!("Всего событий: {total}");
    fb.text_in(x + m.px(2.0), top, &header, FONT_BODY, COLOR_ACCENT, TextAlign::Left);

    let list = history_list_rect(fb.data, m);
    let visible = history_visible_rows(fb.data, m);
    let max_scroll = history_max_scroll(fb.data, m);
    let scroll = view.history_scroll.min(max_scroll);

    // Paging buttons, right to left: "К последним", "Старше >", "< Новее".
    let mut bx = top.right();
    let place = |fb: &mut FrameBuilder, bx: &mut f32, label: &str, id: RegionId, enabled: bool| {
        let bw = m.text_w(label, FONT_BODY) + m.px(14.0);
        let r = Rect::new(*bx - bw, top.y + m.px(1.0), bw, m.px(18.0));
        fb.button(id, r, label, ButtonKind::Normal, FONT_BODY, enabled);
        *bx -= bw + m.px(4.0);
    };
    place(fb, &mut bx, "К последним", RegionId::HistoryLatest, scroll > 0);
    place(fb, &mut bx, "Старше >", RegionId::HistoryOlder, scroll < max_scroll);
    place(fb, &mut bx, "< Новее", RegionId::HistoryNewer, scroll > 0);

    fb.bordered(list, COLOR_WINDOW_INNER, COLOR_BUTTON_BORDER, m.px(1.0).max(1.0));
    let row_h = m.px(HISTORY_ROW_H_BASE);
    let inner_pad = m.px(6.0);
    let font_px = m.font(FONT_BODY);

    if fb.data.history.is_empty() {
        let r = Rect::new(list.x, list.y + m.px(6.0), list.w, row_h);
        fb.text_in(
            list.x + inner_pad,
            r,
            "Событий пока нет",
            FONT_BODY,
            COLOR_TEXT_MUTED,
            TextAlign::Left,
        );
    } else {
        let len = fb.data.history.len();
        for row in 0..visible {
            let idx_from_newest = scroll + row;
            if idx_from_newest >= len {
                break;
            }
            let entry = &fb.data.history[len - 1 - idx_from_newest];
            let y = list.y + m.px(5.0) + row as f32 * row_h;
            let text = format!("[{}] {}", fmt_clock(entry.time), entry.message);
            let shown = m.truncate(&text, FONT_BODY, list.w - inner_pad * 2.0);
            fb.text(
                list.x + inner_pad,
                y,
                &shown,
                font_px,
                history_color(&entry.kind),
                TextAlign::Left,
            );
        }
    }
}

// --- Characters tab (character manager) ---------------------------------------------------------

/// Removes characters whose name ends with a hidden state suffix (helper for compact rows).
fn character_row_label(ch: &CharacterInfo) -> String {
    let mut s = format!("{} — {}", ch.name, ch.state_label);
    if ch.hidden {
        s.push_str(" (скрыт)");
    }
    s
}

fn build_characters_tab(fb: &mut FrameBuilder, content: Rect) {
    let m = fb.m;
    let x = content.x;
    let w = content.w;
    let row_h = m.px(22.0);
    let bottom = content.bottom();
    let mut y = content.y;

    // --- Add a character ----------------------------------------------------------------------
    let hdr = Rect::new(x, y, w, m.px(16.0));
    fb.text_in(x + m.px(2.0), hdr, "Добавить персонажа", FONT_BODY, COLOR_ACCENT, TextAlign::Left);
    y += m.px(18.0);

    let packs: Vec<_> = fb
        .data
        .packs
        .iter()
        .filter(|p| p.loaded && !p.disabled)
        .cloned()
        .collect();
    if packs.is_empty() {
        let r = Rect::new(x, y, w, row_h);
        fb.text_in(
            x + m.px(6.0),
            r,
            "Нет доступных персонажей",
            FONT_BODY,
            COLOR_TEXT_MUTED,
            TextAlign::Left,
        );
        y += row_h;
    } else {
        for pack in &packs {
            if y + row_h > bottom - m.px(2.0) {
                break;
            }
            let r = Rect::new(x, y, w, row_h);
            let btn_w = m.px(78.0);
            let btn = Rect::new(r.right() - btn_w - m.px(2.0), y + m.px(1.0), btn_w, row_h - m.px(2.0));
            let source = if pack.builtin { "встроенный" } else { "внешний пак" };
            let meta = format!("{}  ·  v{}  ·  {}", pack.name, pack.version, source);
            let meta = m.truncate(&meta, FONT_BODY, r.w - btn_w - m.px(16.0));
            fb.text_in(x + m.px(4.0), r, &meta, FONT_BODY, COLOR_TEXT, TextAlign::Left);
            fb.button(
                RegionId::ManagerSpawn(pack.id.clone()),
                btn,
                "Призвать",
                ButtonKind::Primary,
                FONT_BODY,
                true,
            );
            y += row_h;
        }
    }
    if !fb.data.disabled_packs.is_empty() {
        let note = format!("Отключены в plugins.json: {}", fb.data.disabled_packs.join(", "));
        let r = Rect::new(x, y, w, m.px(15.0));
        let note = m.truncate(&note, FONT_BODY, w - m.px(8.0));
        fb.text_in(x + m.px(4.0), r, &note, FONT_BODY, COLOR_TEXT_MUTED, TextAlign::Left);
        y += m.px(16.0);
    }

    y += m.px(3.0);
    fb.separator(x, y, w);
    y += m.px(1.0) + m.px(6.0);

    // --- Characters on the desktop ------------------------------------------------------------
    let chars = fb.data.characters.clone();
    let failures = fb.data.plugin_failures.clone();
    let reserved_failures = if failures.is_empty() { 0.0 } else { m.px(54.0) };
    let hdr = Rect::new(x, y, w, m.px(16.0));
    fb.text_in(
        x + m.px(2.0),
        hdr,
        &format!("На рабочем столе: {}", chars.len()),
        FONT_BODY,
        COLOR_ACCENT,
        TextAlign::Left,
    );
    y += m.px(18.0);
    if chars.is_empty() {
        let r = Rect::new(x, y, w, row_h);
        fb.text_in(
            x + m.px(6.0),
            r,
            "Пока никого. Нажмите «Призвать» выше.",
            FONT_BODY,
            COLOR_TEXT_MUTED,
            TextAlign::Left,
        );
        y += row_h;
    } else {
        let gap = m.px(4.0);
        let bw_panel = m.text_w("Панель", FONT_BODY) + m.px(14.0);
        let bw_hide_show = m.text_w("Показать", FONT_BODY) + m.px(14.0);
        let bw_remove = m.text_w("Удалить", FONT_BODY) + m.px(14.0);
        let buttons_w = bw_panel + bw_hide_show + bw_remove + gap * 2.0 + m.px(8.0);
        let mut shown_count = 0usize;
        for ch in &chars {
            let limit = bottom - reserved_failures - m.px(4.0);
            if y + row_h > limit {
                break;
            }
            let r = Rect::new(x, y, w, row_h);
            let mut bx = r.right() - m.px(2.0);
            let by = y + m.px(1.0);
            let bh = row_h - m.px(2.0);
            bx -= bw_remove;
            fb.button(
                RegionId::ManagerRemove(ch.instance_id.clone()),
                Rect::new(bx, by, bw_remove, bh),
                "Удалить",
                ButtonKind::Danger,
                FONT_BODY,
                true,
            );
            bx -= gap + bw_hide_show;
            let (hide_id, hide_label) = if ch.hidden {
                (RegionId::ManagerShow(ch.instance_id.clone()), "Показать")
            } else {
                (RegionId::ManagerHide(ch.instance_id.clone()), "Скрыть")
            };
            fb.button(hide_id, Rect::new(bx, by, bw_hide_show, bh), hide_label, ButtonKind::Normal, FONT_BODY, true);
            bx -= gap + bw_panel;
            fb.button(
                RegionId::ManagerPanel(ch.instance_id.clone()),
                Rect::new(bx, by, bw_panel, bh),
                "Панель",
                ButtonKind::Normal,
                FONT_BODY,
                true,
            );
            let label_w = (r.w - buttons_w - m.px(10.0)).max(0.0);
            let label = m.truncate(&character_row_label(ch), FONT_BODY, label_w);
            fb.text_in(x + m.px(4.0), r, &label, FONT_BODY, if ch.hidden { COLOR_TEXT_MUTED } else { COLOR_TEXT }, TextAlign::Left);
            y += row_h;
            shown_count += 1;
        }
        if shown_count < chars.len() {
            let r = Rect::new(x, y, w, m.px(15.0));
            fb.text_in(
                x + m.px(6.0),
                r,
                &format!("… и ещё {} — список прокручивается в окне «Персонажи» выше", chars.len() - shown_count),
                FONT_BODY,
                COLOR_TEXT_MUTED,
                TextAlign::Left,
            );
            y += m.px(15.0);
        }
    }

    // --- Plugin failures ------------------------------------------------------------------------
    if !failures.is_empty() {
        y += m.px(4.0);
        if y + m.px(28.0) <= bottom {
            let r = Rect::new(x, y, w, m.px(14.0));
            fb.text_in(x + m.px(2.0), r, "Ошибки внешних паков:", FONT_BODY, COLOR_DANGER_HOVER, TextAlign::Left);
            y += m.px(16.0);
            let max_items = 2usize;
            let listed = failures.len().min(max_items);
            for f in failures.iter().take(listed) {
                y = fb.paragraph(x + m.px(4.0), y, &format!("- {f}"), FONT_BODY, COLOR_TEXT_MUTED, w - m.px(8.0), 1);
            }
            if failures.len() > listed {
                let r = Rect::new(x, y, w, m.px(14.0));
                fb.text_in(
                    x + m.px(4.0),
                    r,
                    &format!("… и ещё {} ошибок (подробности в логе)", failures.len() - listed),
                    FONT_BODY,
                    COLOR_TEXT_MUTED,
                    TextAlign::Left,
                );
            }
        }
    }
}

// --- Character tab ("Характер") -----------------------------------------------------------------

/// Resolves the character whose profile is shown on the "Характер" tab.
pub fn selected_profile<'a>(data: &'a UiData, view: &SettingsView) -> Option<&'a CharacterInfo> {
    if let Some(id) = &view.profile_selected {
        if let Some(ch) = data.character(id) {
            return Some(ch);
        }
    }
    data.characters.first()
}

fn profile_pair_line(left: (&str, f32), right: Option<(&str, f32)>) -> String {
    match right {
        Some((rn, rv)) => format!("{} {:.0}   ·   {} {:.0}", left.0, left.1, rn, rv),
        None => format!("{} {:.0}", left.0, left.1),
    }
}

fn build_character_tab(fb: &mut FrameBuilder, content: Rect, view: &SettingsView) {
    use desktop_kents_core::personality::trait_label_ru;
    let m = fb.m;
    let x = content.x;
    let w = content.w;
    let bottom = content.bottom();
    let mut y = content.y;

    let chars = fb.data.characters.clone();
    let selected_id = selected_profile(fb.data, view).map(|c| c.instance_id.clone());
    if chars.is_empty() {
        let r = Rect::new(x, y, w, m.px(18.0));
        fb.text_in(
            x + m.px(4.0),
            r,
            "На рабочем столе нет персонажей — личность появится после призыва.",
            FONT_BODY,
            COLOR_TEXT_MUTED,
            TextAlign::Left,
        );
        return;
    }

    // Character selector chips.
    let mut cx = x;
    let chip_h = m.px(18.0);
    for ch in &chars {
        let label = ch.name.clone();
        let cw = m.text_w(&label, FONT_BODY) + m.px(16.0);
        if cx + cw > x + w + 0.5 {
            break;
        }
        let r = Rect::new(cx, y, cw, chip_h);
        let active = selected_id.as_deref() == Some(ch.instance_id.as_str());
        option(
            fb,
            RegionId::ProfileSelect(ch.instance_id.clone()),
            r,
            &label,
            active,
        );
        cx += cw + m.px(4.0);
    }
    y += m.px(22.0);

    // Fixed bottom action: reset personal history (two-step confirmation).
    let reset_h = m.px(22.0);
    let reset_rect = Rect::new(x, bottom - reset_h, w, reset_h);
    let reset_label = if view.reset_confirm {
        "Подтвердить сброс истории"
    } else {
        "Сбросить историю"
    };
    fb.button(
        RegionId::ProfileReset,
        reset_rect,
        reset_label,
        if view.reset_confirm {
            ButtonKind::Danger
        } else {
            ButtonKind::Normal
        },
        FONT_BODY,
        true,
    );
    let area = Rect::new(x, y, w, (reset_rect.y - m.px(5.0) - y).max(0.0));
    let selected = selected_profile(fb.data, view).cloned();
    let Some(info) = selected else {
        return;
    };
    let area_h_base = area.h / m.scale().max(0.01);
    let compact = area_h_base < 262.0;
    let row_h = if compact { 10.5 } else { 12.0 };
    let header_h = if compact { 13.0 } else { 15.0 };
    let section_gap = if compact { 1.5 } else { 4.0 };
    let mut sy = area.y;
    let draw_header = |fb: &mut FrameBuilder, sy: &mut f32, text: &str| {
        let r = Rect::new(x + m.px(2.0), *sy, w - m.px(4.0), m.px(header_h));
        fb.text_in(x + m.px(2.0), r, text, FONT_BODY, COLOR_ACCENT, TextAlign::Left);
        *sy += m.px(header_h);
    };
    let draw_line = |fb: &mut FrameBuilder, sy: &mut f32, text: &str| {
        if *sy + m.px(row_h) > area.bottom() + 0.5 {
            return;
        }
        let r = Rect::new(x + m.px(4.0), *sy, w - m.px(8.0), m.px(row_h));
        let shown = m.truncate(text, FONT_BODY, r.w);
        fb.text_in(r.x, r, &shown, FONT_BODY, COLOR_TEXT, TextAlign::Left);
        *sy += m.px(row_h);
    };
    let section_gap_px = m.px(section_gap);

    // --- Личность -----------------------------------------------------------------------------
    draw_header(fb, &mut sy, "Личность");
    let traits = info.traits.iter();
    let pairs: Vec<(&str, f32)> = traits
        .iter()
        .map(|(name, value)| (trait_label_ru(name), *value))
        .collect();
    for chunk in pairs.chunks(2) {
        let line = profile_pair_line(chunk[0], chunk.get(1).copied());
        draw_line(fb, &mut sy, &line);
    }
    sy += section_gap_px;

    // --- Настроение ---------------------------------------------------------------------------
    draw_header(fb, &mut sy, "Настроение");
    let mv = info.mood_values;
    let mood_line = format!("Эмоция: {}   ·   Радость {:.0}   ·   Стресс {:.0}", info.emotion_label, mv.happiness, mv.stress);
    draw_line(fb, &mut sy, &mood_line);
    if compact {
        let l2 = format!("Одиночество {:.0} · Возбуждение {:.0} · Уверенность {:.0} · Нежность {:.0}", mv.loneliness, mv.excitement, mv.confidence, mv.affection);
        draw_line(fb, &mut sy, &l2);
    } else {
        draw_line(fb, &mut sy, &profile_pair_line(("Одиночество", mv.loneliness), Some(("Возбуждение", mv.excitement))));
        draw_line(fb, &mut sy, &profile_pair_line(("Уверенность", mv.confidence), Some(("Нежность", mv.affection))));
    }
    sy += section_gap_px;

    // --- Отношения ----------------------------------------------------------------------------
    draw_header(fb, &mut sy, "Отношения");
    let rel = info.relationship;
    let rel_line = format!("Уровень: {}   ·   Дружба {:.0}", info.relationship_label, info.friendship);
    draw_line(fb, &mut sy, &rel_line);
    if compact {
        let r2 = format!("Доверие {:.0} · Знакомство {:.0} · Внимание {:.0} · Привязанность {:.0}", rel.trust, rel.familiarity, rel.attention, rel.affection);
        draw_line(fb, &mut sy, &r2);
    } else {
        draw_line(fb, &mut sy, &profile_pair_line(("Доверие", rel.trust), Some(("Знакомство", rel.familiarity))));
        draw_line(fb, &mut sy, &profile_pair_line(("Внимание", rel.attention), Some(("Привязанность", rel.affection))));
    }
    sy += section_gap_px;

    // --- Привычки -----------------------------------------------------------------------------
    draw_header(fb, &mut sy, "Привычки");
    if info.formed_habits.is_empty() {
        draw_line(fb, &mut sy, "Пока нет сформированных привычек");
    } else {
        let list = info
            .formed_habits
            .iter()
            .map(|h| format!("{} ({:.0})", h.label, h.strength))
            .collect::<Vec<_>>()
            .join(" · ");
        draw_line(fb, &mut sy, &list);
    }
    sy += section_gap_px;

    // --- Память -------------------------------------------------------------------------------
    draw_header(fb, &mut sy, "Память");
    let (short, long, episodic) = info.memory_counts;
    draw_line(fb, &mut sy, &format!("Краткосрочная {short} · Долгосрочная {long} · Эпизоды {episodic}"));
    if let Some(mem) = &info.latest_memory {
        draw_line(fb, &mut sy, &format!("Последнее: {mem}"));
    } else {
        draw_line(fb, &mut sy, "Воспоминаний пока нет");
    }
}

// --- Environment Awareness tab ("Окружение") --------------------------------------------------

pub fn env_toggle_label(kind: EnvToggleKind) -> &'static str {
    match kind {
        EnvToggleKind::Enable => "Включить восприятие",
        EnvToggleKind::PrivacyMode => "Режим приватности",
        EnvToggleKind::TrackActiveWindow => "Активное окно",
        EnvToggleKind::TrackOpenApplications => "Открытые приложения",
        EnvToggleKind::TrackUserActivity => "Активность пользователя",
        EnvToggleKind::ContextDialogue => "Контекстные реплики",
        EnvToggleKind::WindowInteraction => "Взаимодействие с окнами",
        EnvToggleKind::FullscreenProtection => "Защита полноэкранного режима",
        EnvToggleKind::Ocr => "OCR (не подключён)",
        EnvToggleKind::ComputerVision => "Computer Vision (не подключён)",
    }
}

pub fn env_toggle_state(env: &EnvironmentSettings, kind: EnvToggleKind) -> bool {
    match kind {
        EnvToggleKind::Enable => env.enabled,
        EnvToggleKind::PrivacyMode => env.privacy_mode,
        EnvToggleKind::TrackActiveWindow => env.track_active_window,
        EnvToggleKind::TrackOpenApplications => env.track_open_applications,
        EnvToggleKind::TrackUserActivity => env.track_user_activity,
        EnvToggleKind::ContextDialogue => env.context_dialogue,
        EnvToggleKind::WindowInteraction => env.window_interaction,
        EnvToggleKind::FullscreenProtection => env.fullscreen_protection,
        EnvToggleKind::Ocr => env.ocr_enabled,
        EnvToggleKind::ComputerVision => env.computer_vision_enabled,
    }
}

const ENV_TOGGLES: [EnvToggleKind; 10] = [
    EnvToggleKind::Enable,
    EnvToggleKind::PrivacyMode,
    EnvToggleKind::TrackActiveWindow,
    EnvToggleKind::TrackOpenApplications,
    EnvToggleKind::TrackUserActivity,
    EnvToggleKind::ContextDialogue,
    EnvToggleKind::WindowInteraction,
    EnvToggleKind::FullscreenProtection,
    EnvToggleKind::Ocr,
    EnvToggleKind::ComputerVision,
];

fn build_environment_tab(fb: &mut FrameBuilder, content: Rect, view: &SettingsView) {
    let m = fb.m;
    let x = content.x;
    let w = content.w;
    let mut y = content.y;
    let page_h = m.px(18.0);
    let mut cx = x;
    for (i, label) in ["Основное", "Приложения"].into_iter().enumerate() {
        let cw = m.text_w(label, FONT_BODY) + m.px(16.0);
        let r = Rect::new(cx, y, cw, page_h);
        option(fb, RegionId::EnvPage(i), r, label, view.env_page == i);
        cx += cw + m.px(4.0);
    }
    y += page_h + m.px(4.0);
    fb.separator(x, y, w);
    y += m.px(1.0) + m.px(4.4);
    let area = Rect::new(x, y, w, (content.bottom() - y).max(0.0));
    if view.env_page == 1 {
        build_env_apps_page(fb, area);
    } else {
        build_env_main_page(fb, area);
    }
}

fn build_env_main_page(fb: &mut FrameBuilder, area: Rect) {
    let m = fb.m;
    let env = fb.data.settings.environment.clone();
    let area_base = area.h / m.scale().max(0.01);
    let compact = area_base < 245.0;
    let row_h_base = if compact { 15.5 } else { 20.0 };
    let ctrl_base = if compact { 11.0 } else { 14.0 };
    let row_h = m.px(row_h_base);
    let ctrl_h = m.px(ctrl_base);
    let gap = m.px(8.0);
    let col_w = ((area.w - gap) * 0.5).max(m.px(60.0));
    let mut y = area.y;
    for (i, kind) in ENV_TOGGLES.into_iter().enumerate() {
        let col = i % 2;
        let row_i = i / 2;
        let rx = area.x + col as f32 * (col_w + gap);
        let ry = area.y + row_i as f32 * row_h;
        let row = Rect::new(rx, ry, col_w, row_h);
        let tw = m.px(if compact { 38.0 } else { 46.0 });
        let tr = Rect::new(
            row.right() - tw,
            ry + (row.h - ctrl_h) * 0.5,
            tw,
            ctrl_h,
        );
        let label = env_toggle_label(kind);
        let max_w = (row.w - tw - m.px(4.0)).max(0.0);
        let shown = m.truncate(label, FONT_BODY, max_w);
        let active = env.enabled && !env.privacy_mode;
        let color = if active || matches!(kind, EnvToggleKind::Enable | EnvToggleKind::PrivacyMode) {
            COLOR_TEXT
        } else {
            COLOR_TEXT_MUTED
        };
        fb.text_in(rx, row, &shown, FONT_BODY, color, TextAlign::Left);
        toggle(fb, RegionId::EnvToggle(kind), tr, env_toggle_state(&env, kind));
    }
    y += 5.0 * row_h + m.px(1.0);

    if env.privacy_mode || !env.enabled {
        let note = if env.privacy_mode {
            "Режим приватности: сбор данных окружения остановлен."
        } else {
            "Восприятие окружения выключено."
        };
        if y + m.px(14.0) <= area.bottom() {
            let r = Rect::new(area.x + m.px(2.0), y, area.w - m.px(4.0), m.px(13.0));
            fb.text_in(area.x + m.px(2.0), r, note, FONT_BODY, COLOR_WARN, TextAlign::Left);
            y += m.px(15.0);
        }
    }

    // Contextual dialogue frequency.
    let freq_h = m.px(if compact { 17.0 } else { 20.0 });
    if y + freq_h <= area.bottom() + 0.5 {
        let row = Rect::new(area.x, y, area.w, freq_h);
        let label = if compact { "Реплики" } else { "Частота контекстных реплик" };
        fb.text_in(area.x + m.px(2.0), row, label, FONT_BODY, COLOR_TEXT, TextAlign::Left);
        let gapx = m.px(3.0);
        let widths: Vec<f32> = EnvironmentDialogueFrequency::ALL
            .iter()
            .map(|f| m.text_w(f.label_ru(), FONT_BODY) + m.px(10.0))
            .collect();
        let total: f32 = widths.iter().sum::<f32>() + gapx * 3.0;
        let mut fx = (row.right() - total).max(row.x);
        let fh = (row.h - m.px(2.0)).max(m.px(10.0));
        for (i, f) in EnvironmentDialogueFrequency::ALL.into_iter().enumerate() {
            let r = Rect::new(fx, y + (row.h - fh) * 0.5, widths[i], fh);
            option(
                fb,
                RegionId::EnvDialogueFrequency(f),
                r,
                f.label_ru(),
                env.dialogue_frequency == f,
            );
            fx += widths[i] + gapx;
        }
        y += freq_h + m.px(2.0);
    }

    // Thresholds: idle/away seconds and long-session minutes.
    let th_h = m.px(if compact { 16.0 } else { 19.0 });
    let rows: [(&str, String, RegionId, RegionId); 3] = [
        (
            if compact { "Бездействие" } else { "Порог бездействия" },
            format!("{} с", env.idle_threshold_secs),
            RegionId::EnvIdleDown,
            RegionId::EnvIdleUp,
        ),
        (
            if compact { "Отсутствие" } else { "Порог отсутствия" },
            format!("{} с", env.away_threshold_secs),
            RegionId::EnvAwayDown,
            RegionId::EnvAwayUp,
        ),
        (
            if compact { "Долгая работа" } else { "Долгая работа (порог)" },
            format!("{} мин", env.long_activity_threshold_minutes),
            RegionId::EnvLongDown,
            RegionId::EnvLongUp,
        ),
    ];
    for (label, value, down, up) in rows {
        if y + th_h > area.bottom() + 0.5 {
            break;
        }
        let row = Rect::new(area.x, y, area.w, th_h);
        let shown = m.truncate(label, FONT_BODY, row.w - m.px(150.0));
        fb.text_in(area.x + m.px(2.0), row, &shown, FONT_BODY, COLOR_TEXT, TextAlign::Left);
        let btn_w = m.px(22.0);
        let val_w = m.px(66.0);
        let g = m.px(3.0);
        let total = btn_w * 2.0 + val_w + g * 2.0;
        let mut bx = row.right() - total;
        let bh = (row.h - m.px(2.0)).max(m.px(10.0));
        let by = y + (row.h - bh) * 0.5;
        fb.button(down, Rect::new(bx, by, btn_w, bh), "-", ButtonKind::Normal, FONT_BODY, true);
        bx += btn_w + g;
        let vr = Rect::new(bx, by, val_w, bh);
        fb.bordered(vr, COLOR_WINDOW_INNER, COLOR_BUTTON_BORDER, m.px(1.0).max(1.0));
        fb.text_centered(vr, &value, FONT_BODY, COLOR_TEXT);
        bx += val_w + g;
        fb.button(up, Rect::new(bx, by, btn_w, bh), "+", ButtonKind::Normal, FONT_BODY, true);
        y += th_h;
    }
}

fn build_env_apps_page(fb: &mut FrameBuilder, area: Rect) {
    let m = fb.m;
    let env = fb.data.settings.environment.clone();
    let ctx = fb.data.environment.clone();
    let base_h = area.h / m.scale().max(0.01);
    let compact = base_h < 245.0;
    let chip_h_base = if compact { 14.0 } else { 18.0 };
    let chip_h = m.px(chip_h_base);
    let mut y = area.y;

    // Categories.
    let hdr = Rect::new(area.x + m.px(2.0), y, area.w - m.px(4.0), m.px(if compact { 12.0 } else { 14.0 }));
    fb.text_in(
        area.x + m.px(2.0),
        hdr,
        "Категории приложений (нажмите, чтобы включить/выключить)",
        FONT_BODY,
        COLOR_ACCENT,
        TextAlign::Left,
    );
    y += hdr.h + m.px(1.0);
    let gap = m.px(3.0);
    let mut cx = area.x;
    for cat in ApplicationCategory::ALL {
        let label = cat.label_ru();
        let cw = m.text_w(label, FONT_BODY) + m.px(11.0);
        if cx + cw > area.right() + 0.5 && cx > area.x {
            cx = area.x;
            y += chip_h + m.px(2.0);
        }
        if y + chip_h > area.bottom() + 0.5 {
            break;
        }
        let r = Rect::new(cx, y, cw, chip_h);
        option(
            fb,
            RegionId::EnvCategory(cat),
            r,
            label,
            env.is_category_enabled(cat),
        );
        cx += cw + gap;
    }
    y += chip_h + m.px(5.0);
    if y + m.px(2.0) > area.bottom() {
        return;
    }
    fb.separator(area.x, y, area.w);
    y += m.px(4.0);

    // Current context line.
    let status = if !env.enabled {
        "Восприятие выключено".to_string()
    } else if env.privacy_mode {
        "Режим приватности: данные не собираются".to_string()
    } else if let Some(app) = &ctx.active_application {
        format!(
            "Сейчас: {} · {} · {}",
            app.display_name,
            app.category.label_ru(),
            ctx.user_activity.label_ru()
        )
    } else if ctx.enabled {
        "Активное приложение не отслеживается".to_string()
    } else {
        "Ожидание данных окружения...".to_string()
    };
    let sr = Rect::new(area.x + m.px(2.0), y, area.w - m.px(4.0), m.px(12.0));
    let status_shown = m.truncate(&status, FONT_BODY, sr.w);
    fb.text_in(area.x + m.px(2.0), sr, &status_shown, FONT_BODY, COLOR_TEXT_MUTED, TextAlign::Left);
    y += sr.h + m.px(2.0);

    // Applications list (open apps + user rules/rules for ignored apps).
    let mut apps: Vec<(String, String, ApplicationCategory, bool, bool)> = Vec::new();
    let mut add_app = |process: &str, display: Option<&str>| {
        let key = process_key(process);
        if key.is_empty() || apps.iter().any(|a| process_key(&a.0) == key) {
            return;
        }
        let display_name = display
            .map(str::to_string)
            .filter(|d| !d.trim().is_empty())
            .or_else(|| {
                env.rule_for(process)
                    .and_then(|r| r.display_name.clone())
            })
            .unwrap_or_else(|| display_name_for_process(process));
        let category = env.classify(process, None);
        let ignored = env.is_ignored(process);
        let allow = env.interaction_allowed(process);
        apps.push((process.to_string(), display_name, category, ignored, allow));
    };
    for app in &ctx.open_applications {
        add_app(&app.process_name, Some(&app.display_name));
    }
    if let Some(app) = &ctx.active_application {
        add_app(&app.process_name, Some(&app.display_name));
    }
    for rule in &env.applications {
        add_app(&rule.process_name, rule.display_name.as_deref());
    }
    if apps.is_empty() {
        if y + m.px(14.0) <= area.bottom() {
            let r = Rect::new(area.x + m.px(4.0), y, area.w - m.px(8.0), m.px(13.0));
            fb.text_in(
                area.x + m.px(4.0),
                r,
                "Нет приложений для настройки (откройте приложение и обновите вкладку)",
                FONT_BODY,
                COLOR_TEXT_MUTED,
                TextAlign::Left,
            );
        }
        return;
    }
    let row_h_base = if compact { 15.0 } else { 20.0 };
    let row_h = m.px(row_h_base);
    let rows_fit = ((area.bottom() - y) / row_h).floor().max(0.0) as usize;
    let reserve_note = apps.len() > rows_fit && rows_fit > 0;
    let limit = if reserve_note { rows_fit.saturating_sub(1) } else { rows_fit };
    let gapx = m.px(3.0);
    let bw_ignore = m.px(if compact { 50.0 } else { 64.0 });
    let bw_allow = m.px(if compact { 38.0 } else { 50.0 });
    let bw_cat = m.px(if compact { 78.0 } else { 104.0 });
    for (process, display, category, ignored, allow) in apps.iter().take(limit) {
        let row = Rect::new(area.x, y, area.w, row_h);
        let bh = (row.h - m.px(2.0)).max(m.px(10.0));
        let by = y + (row.h - bh) * 0.5;
        let mut bx = row.right();
        bx -= bw_ignore;
        let label_ignore = if *ignored { "Вернуть" } else { "Игнор" };
        option(
            fb,
            RegionId::EnvIgnoreApp(process.clone()),
            Rect::new(bx, by, bw_ignore, bh),
            label_ignore,
            *ignored,
        );
        bx -= gapx + bw_allow;
        option(
            fb,
            RegionId::EnvToggleAppInteraction(process.clone()),
            Rect::new(bx, by, bw_allow, bh),
            "Окно",
            *allow,
        );
        bx -= gapx + bw_cat;
        let cat_label = category.label_ru();
        let cat_short = m.truncate(cat_label, FONT_BODY, bw_cat - m.px(6.0));
        option(
            fb,
            RegionId::EnvCycleAppCategory(process.clone()),
            Rect::new(bx, by, bw_cat, bh),
            &cat_short,
            false,
        );
        let label_w = (bx - row.x - m.px(8.0)).max(0.0);
        let text = format!("{display}  ({process})");
        let shown = m.truncate(&text, FONT_BODY, label_w);
        let color = if *ignored { COLOR_TEXT_MUTED } else { COLOR_TEXT };
        fb.text_in(row.x + m.px(2.0), row, &shown, FONT_BODY, color, TextAlign::Left);
        y += row_h;
    }
    if apps.len() > limit {
        if y + m.px(12.0) <= area.bottom() + 0.5 {
            let r = Rect::new(area.x + m.px(4.0), y, area.w - m.px(8.0), m.px(12.0));
            fb.text_in(
                area.x + m.px(4.0),
                r,
                &format!("… и ещё {} (список пополняется по мере открытия приложений)", apps.len() - limit),
                FONT_BODY,
                COLOR_TEXT_MUTED,
                TextAlign::Left,
            );
        }
    }
}

/// Draws a tiny accent line under the active tab (reserved for future styling tweaks).
#[allow(dead_code)]
fn accent_line(fb: &mut FrameBuilder, r: Rect) {
    let m = fb.m;
    fb.draw.rect(
        RectDraw::new(Rect::new(r.x, r.bottom() - m.px(2.0), r.w, m.px(2.0)), COLOR_ACCENT),
    );
}
