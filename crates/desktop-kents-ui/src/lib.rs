//! In-overlay pixel UI (12): character panel, context menu, settings window with timers, event
//! history and the character manager, tooltips and toasts.
//!
//! The UI is an immediate-mode layer on top of [`desktop_kents_engine::GameWorld`]:
//!
//! 1. The host collects [`UiData`] (plain data, no world borrows) with [`UiData::collect`].
//! 2. [`Ui::build`] turns the current [`Ui`] state plus that data into a [`UiFrame`]: draw
//!    commands for the renderer (rectangles + text above everything else), enabled clickable
//!    regions and pointer-blocking rectangles.
//! 3. Pointer input is routed through [`Ui::pointer_move`], [`Ui::pointer_down`],
//!    [`Ui::pointer_up`], [`Ui::right_click`] and [`Ui::wheel`]; user intents come back as
//!    [`UiAction`]s (engine commands, settings changes, hide/show requests) via
//!    [`Ui::take_actions`].
//!
//! All sizes are authored in UI base units and multiplied by the integer DPI level (`1..=3`);
//! text metrics come from [`desktop_kents_core::text`], the same module the renderer uses.

pub mod data;
pub mod frame;
pub mod panel;
pub mod settings;
pub mod style;

pub use data::{
    character_info, timer_infos, CharacterInfo, DrinkInfo, HabitInfo, HoverInfo, HoverKind,
    NeedBarInfo, PackInfo, TimerInfo, UiData, UiEnv, DEFAULT_HISTORY_WINDOW,
};
pub use frame::{
    CursorHint, EnvToggleKind, MenuAction, Region, RegionId, SettingsTab, UiCapture, UiFrame,
};
pub use panel::{ContextMenuState, CONTEXT_MENU_ITEMS, PANEL_W_BASE, PICKER_ROW_H_BASE};
pub use settings::{
    SettingsView, TIMER_LABELS, TIMER_MAX_MINUTES, TIMER_MIN_MINUTES, TIMER_PRESETS,
    TIMER_STEP_MINUTES,
};
pub use style::{ButtonKind, FrameBuilder, Metrics, RowStyle};

use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::settings::GameSettings;
use desktop_kents_core::GameCommand;

/// Intents produced by UI clicks that the host application must execute.
#[derive(Clone, Debug, PartialEq)]
pub enum UiAction {
    /// Send a [`GameCommand`] to the engine.
    Command(GameCommand),
    /// Replace the current settings (apply, persist, sync autostart / audio).
    SettingsChanged(GameSettings),
    /// Hide a character on the overlay (it keeps simulating).
    HideCharacter(String),
    /// Show a previously hidden character again.
    ShowCharacter(String),
}

/// Transient toast notification shown at the bottom of the desktop.
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub text: String,
    pub remaining: f32,
    pub total: f32,
}

impl Toast {
    pub fn new(text: impl Into<String>, seconds: f32) -> Self {
        let total = seconds.max(0.3);
        Self {
            text: text.into(),
            remaining: total,
            total,
        }
    }
}

/// All mutable UI state of the overlay (open windows, popups, hover/press).
#[derive(Clone, Debug, Default)]
pub struct Ui {
    /// Instance id of the character whose panel is open.
    pub character_panel: Option<String>,
    /// Open right-click context menu.
    pub context_menu: Option<ContextMenuState>,
    /// Instance id of the character whose drink picker is expanded.
    pub drink_picker: Option<String>,
    /// Open settings window.
    pub settings: Option<SettingsView>,
    /// Instance id of the character being relocated ("Переместить").
    pub move_mode: Option<String>,
    pub hovered: Option<RegionId>,
    pub pressed: Option<RegionId>,
    consumed_down: bool,
    actions: Vec<UiAction>,
    pub toast: Option<Toast>,
    pub cursor: Vec2,
}

impl Ui {
    pub fn new() -> Self {
        Self::default()
    }

    // --- State helpers ------------------------------------------------------------------------

    /// Opens the character panel for `instance_id` and closes any context menu.
    pub fn open_panel(&mut self, instance_id: &str) {
        self.context_menu = None;
        self.character_panel = Some(instance_id.to_string());
        if self.drink_picker.as_deref() != Some(instance_id) {
            self.drink_picker = None;
        }
    }

    /// Opens the settings window on `tab`.
    pub fn open_settings(&mut self, tab: SettingsTab) {
        self.context_menu = None;
        self.drink_picker = None;
        self.move_mode = None;
        self.settings = Some(SettingsView::new(tab));
    }

    pub fn close_settings(&mut self) {
        self.settings = None;
    }

    pub fn is_settings_open(&self) -> bool {
        self.settings.is_some()
    }

    pub fn move_mode_active(&self) -> bool {
        self.move_mode.is_some()
    }

    pub fn open_context_menu(&mut self, instance_id: &str, pos: Vec2) {
        self.context_menu = Some(ContextMenuState {
            instance_id: instance_id.to_string(),
            pos,
        });
        self.drink_picker = None;
        self.move_mode = None;
        self.pressed = None;
    }

    pub fn close_popups(&mut self) {
        self.context_menu = None;
        self.drink_picker = None;
        self.move_mode = None;
        self.pressed = None;
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast::new(text, 3.2));
    }

    /// Advances transient UI timers (toast fade). Call once per rendered frame with real `dt`.
    pub fn tick(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        if let Some(toast) = &mut self.toast {
            toast.remaining -= dt;
            if toast.remaining <= 0.0 {
                self.toast = None;
            }
        }
    }

    /// Drops references to characters that no longer exist or became hidden.
    pub fn sync(&mut self, data: &UiData) {
        let alive = |id: &str| data.character(id).is_some_and(|c| !c.hidden);
        if self.character_panel.as_deref().is_some_and(|id| !alive(id)) {
            self.character_panel = None;
            self.drink_picker = None;
        }
        if self.context_menu.as_ref().is_some_and(|m| !alive(&m.instance_id)) {
            self.context_menu = None;
        }
        if self.drink_picker.as_deref().is_some_and(|id| !alive(id)) {
            self.drink_picker = None;
        }
        if self.move_mode.as_deref().is_some_and(|id| !alive(id)) {
            self.move_mode = None;
        }
        if self.drink_picker.is_some() && self.character_panel.is_none() {
            self.drink_picker = None;
        }
        if let Some(view) = &mut self.settings {
            let m = Metrics::new(data.ui_scale());
            view.history_scroll = view.history_scroll.min(settings::history_max_scroll(data, m));
        }
    }

    /// True while the UI wants to receive pointer input anywhere on the desktop (open menu,
    /// drink picker or "Переместить" mode): the overlay must not be click-through then.
    pub fn wants_global_pointer(&self) -> bool {
        self.context_menu.is_some() || self.drink_picker.is_some() || self.move_mode.is_some()
    }

    // --- Actions ------------------------------------------------------------------------------

    /// Drains intents produced since the last call.
    pub fn take_actions(&mut self) -> Vec<UiAction> {
        std::mem::take(&mut self.actions)
    }

    fn close_for_character(&mut self, instance_id: &str) {
        if self.character_panel.as_deref() == Some(instance_id) {
            self.character_panel = None;
        }
        if self.drink_picker.as_deref() == Some(instance_id) {
            self.drink_picker = None;
        }
        if self.context_menu.as_ref().is_some_and(|m| m.instance_id == instance_id) {
            self.context_menu = None;
        }
        if self.move_mode.as_deref() == Some(instance_id) {
            self.move_mode = None;
        }
    }

    fn change_settings(&mut self, data: &UiData, f: impl FnOnce(&mut GameSettings)) {
        let mut s = data.settings.clone();
        f(&mut s);
        let s = s.sanitized();
        if s != data.settings {
            self.actions.push(UiAction::SettingsChanged(s));
        }
    }

    fn scroll_history(&mut self, data: &UiData, pages: i32) {
        let m = Metrics::new(data.ui_scale());
        let max = settings::history_max_scroll(data, m);
        let visible = settings::history_visible_rows(data, m).max(1) as isize;
        if let Some(view) = &mut self.settings {
            let cur = view.history_scroll.min(max) as isize;
            view.history_scroll = (cur + pages as isize * visible).clamp(0, max as isize) as usize;
        }
    }

    // --- Frame building -----------------------------------------------------------------------

    /// Builds the frame for the current state and data.
    pub fn build(&self, data: &UiData) -> UiFrame {
        let mut fb = FrameBuilder::new(data, self.hovered.as_ref(), self.pressed.as_ref());

        // 1. Character panel (+ expanded drink picker).
        if let Some(cid) = &self.character_panel {
            if let Some(info) = data.character(cid) {
                if !info.hidden {
                    fb.set_z(style::Z_UI_PANEL);
                    let picker_open = self.drink_picker.as_deref() == Some(cid.as_str());
                    panel::build_panel(&mut fb, info, picker_open);
                }
            }
        }

        // 2. Settings window.
        if let Some(view) = &self.settings {
            settings::build_settings(&mut fb, view);
        }

        // 3. Context menu (always on top of windows).
        if let Some(menu) = &self.context_menu {
            if data.character(&menu.instance_id).is_some_and(|c| !c.hidden) {
                panel::build_context_menu(&mut fb, menu);
            }
        }

        // 4. Cursor hint tooltip for desktop targets / relocation mode. Suppressed while a panel,
        //    settings window or menu is open so it never covers UI controls.
        let cursor_over_ui = fb.blocks.iter().any(|r| r.contains(data.cursor));
        if self.character_panel.is_none()
            && self.context_menu.is_none()
            && self.settings.is_none()
            && !cursor_over_ui
        {
            if let Some(hint) = panel::hint_text(self.move_mode.is_some(), data) {
                panel::build_tooltip(&mut fb, &hint);
            }
        }

        // 5. Toast.
        if let Some(toast) = &self.toast {
            let alpha = (toast.remaining / 0.35).clamp(0.0, 1.0);
            panel::build_toast(&mut fb, &toast.text, alpha);
        }

        fb.finish()
    }

    // --- Pointer input ------------------------------------------------------------------------

    /// Updates hover state for `cursor`; returns true when the cursor is over UI (windows,
    /// regions or an active global popup) and must not be treated as desktop input.
    pub fn pointer_move(&mut self, cursor: Vec2, data: &UiData) -> bool {
        self.cursor = cursor;
        let frame = self.build(data);
        self.hovered = frame.region_at(cursor).map(|r| r.id.clone());
        self.wants_global_pointer() || frame.blocks_point(cursor)
    }

    /// Handles a left-button press. UI element clicks are consumed; "Переместить" placement is
    /// reported as [`UiCapture::MoveCharacter`]; everything else passes through to the engine.
    pub fn pointer_down(&mut self, cursor: Vec2, data: &UiData) -> UiCapture {
        self.cursor = cursor;
        let frame = self.build(data);

        if let Some(region) = frame.region_at(cursor) {
            let id = region.id.clone();
            self.pressed = Some(id.clone());
            self.hovered = Some(id);
            self.consumed_down = true;
            return UiCapture::Consumed;
        }

        if frame.blocks_point(cursor) {
            // Click on a window background: dismiss dropdowns / menus, keep windows open.
            self.pressed = None;
            self.drink_picker = None;
            self.context_menu = None;
            self.move_mode = None;
            self.consumed_down = true;
            return UiCapture::Consumed;
        }

        // --- Desktop area (outside all windows) ------------------------------------------------
        self.pressed = None;

        if let Some(id) = self.move_mode.clone() {
            self.move_mode = None;
            self.consumed_down = true;
            return UiCapture::MoveCharacter {
                instance_id: id,
                x: cursor.x,
            };
        }

        let had_popup = self.context_menu.is_some() || self.drink_picker.is_some();
        self.context_menu = None;
        self.drink_picker = None;
        if had_popup {
            // The first click outside an open menu / dropdown only dismisses it.
            self.consumed_down = true;
            return UiCapture::Consumed;
        }

        self.consumed_down = false;
        UiCapture::PassThrough
    }

    /// Handles a left-button release. Returns true when the matching press was consumed by the
    /// UI (the engine must not receive `pointer_up`).
    pub fn pointer_up(&mut self, cursor: Vec2, data: &UiData) -> bool {
        self.cursor = cursor;
        let consumed = self.consumed_down;
        self.consumed_down = false;
        if let Some(id) = self.pressed.take() {
            let frame = self.build(data);
            if let Some(region) = frame.region_at(cursor) {
                if region.id == id {
                    self.handle_click(id, data);
                }
            }
            let frame = self.build(data);
            self.hovered = frame.region_at(cursor).map(|r| r.id.clone());
        }
        consumed
    }

    /// Handles a right-button press. `character` is the instance id of the character under the
    /// cursor (if any). Returns true when the click was consumed by the UI.
    pub fn right_click(&mut self, cursor: Vec2, character: Option<String>, data: &UiData) -> bool {
        self.cursor = cursor;
        let frame = self.build(data);
        if frame.blocks_point(cursor) {
            return false;
        }
        match character {
            Some(instance_id) => {
                self.open_context_menu(&instance_id, cursor);
                true
            }
            None => {
                let had_menu = self.context_menu.take().is_some();
                let had_move = self.move_mode.take().is_some();
                had_menu || had_move
            }
        }
    }

    /// Mouse wheel over the history list scrolls it (`delta_lines > 0` = wheel up = older).
    pub fn wheel(&mut self, cursor: Vec2, delta_lines: f32, data: &UiData) -> bool {
        if delta_lines.abs() < 0.01 {
            return false;
        }
        let Some(view) = &mut self.settings else {
            return false;
        };
        if view.tab != SettingsTab::History {
            return false;
        }
        let m = Metrics::new(data.ui_scale());
        let list = settings::history_list_rect(data, m);
        if !list.contains(cursor) {
            return false;
        }
        let max = settings::history_max_scroll(data, m);
        let step = if delta_lines > 0.0 { 2isize } else { -2isize };
        let cur = view.history_scroll.min(max) as isize;
        view.history_scroll = (cur + step).clamp(0, max as isize) as usize;
        true
    }

    /// Escape closes the topmost transient element. Returns true when something was closed.
    pub fn key_escape(&mut self) -> bool {
        if self.context_menu.take().is_some() {
            return true;
        }
        if self.move_mode.take().is_some() {
            return true;
        }
        if self.drink_picker.take().is_some() {
            return true;
        }
        if self.character_panel.take().is_some() {
            return true;
        }
        if self.settings.take().is_some() {
            return true;
        }
        false
    }

    /// Cursor hint for the current pointer position using an already built frame.
    pub fn cursor_hint(&self, frame: &UiFrame, cursor: Vec2) -> CursorHint {
        if frame.region_at(cursor).is_some() {
            CursorHint::Hand
        } else if self.move_mode.is_some() {
            CursorHint::Crosshair
        } else {
            CursorHint::Default
        }
    }

    fn handle_click(&mut self, id: RegionId, data: &UiData) {
        match id {
            RegionId::PanelClose => {
                self.character_panel = None;
                self.drink_picker = None;
            }
            RegionId::PanelTalk => {
                if let Some(instance_id) = self.character_panel.clone() {
                    self.actions.push(UiAction::Command(GameCommand::Talk { instance_id }));
                }
            }
            RegionId::PanelFeed => {
                if let Some(instance_id) = self.character_panel.clone() {
                    self.actions.push(UiAction::Command(GameCommand::Feed { instance_id }));
                }
            }
            RegionId::PanelPet => {
                if let Some(instance_id) = self.character_panel.clone() {
                    self.actions.push(UiAction::Command(GameCommand::Pet { instance_id }));
                }
            }
            RegionId::PanelGiveDrink => {
                if let Some(instance_id) = self.character_panel.clone() {
                    if self.drink_picker.as_deref() == Some(instance_id.as_str()) {
                        self.drink_picker = None;
                    } else {
                        self.drink_picker = Some(instance_id);
                    }
                }
            }
            RegionId::DrinkOption {
                instance_id,
                item_def,
            } => {
                let name = data
                    .drinks
                    .iter()
                    .find(|d| d.def_id == item_def)
                    .map(|d| d.name.clone())
                    .unwrap_or_else(|| item_def.clone());
                self.actions.push(UiAction::Command(GameCommand::GiveDrink {
                    instance_id,
                    item_def,
                }));
                self.drink_picker = None;
                self.toast(format!("Передано: {name}"));
            }
            RegionId::MenuAction { instance_id, action } => {
                self.context_menu = None;
                match action {
                    MenuAction::Talk => self.actions.push(UiAction::Command(GameCommand::Talk {
                        instance_id,
                    })),
                    MenuAction::Stats => {
                        self.character_panel = Some(instance_id);
                        self.drink_picker = None;
                    }
                    MenuAction::Give => {
                        self.character_panel = Some(instance_id.clone());
                        self.drink_picker = Some(instance_id);
                    }
                    MenuAction::Pet => self.actions.push(UiAction::Command(GameCommand::Pet {
                        instance_id,
                    })),
                    MenuAction::Move => {
                        self.move_mode = Some(instance_id);
                    }
                    MenuAction::Hide => {
                        let name = data
                            .character(&instance_id)
                            .map(|c| c.name.clone())
                            .unwrap_or_else(|| instance_id.clone());
                        self.actions.push(UiAction::HideCharacter(instance_id.clone()));
                        self.close_for_character(&instance_id);
                        self.toast(format!(
                            "{name} скрыт. Вернуть — вкладка «Персонажи» или меню в трее"
                        ));
                    }
                    MenuAction::Settings => {
                        self.open_settings(SettingsTab::Main);
                    }
                    MenuAction::Remove => {
                        self.actions.push(UiAction::Command(GameCommand::RemoveCharacter {
                            instance_id: instance_id.clone(),
                        }));
                        self.close_for_character(&instance_id);
                    }
                }
            }
            RegionId::SettingsClose => {
                self.settings = None;
            }
            RegionId::SettingsTab(tab) => {
                if let Some(view) = &mut self.settings {
                    view.tab = tab;
                    view.reset_confirm = false;
                }
            }
            RegionId::ProfileSelect(instance_id) => {
                if let Some(view) = &mut self.settings {
                    view.profile_selected = Some(instance_id);
                    view.reset_confirm = false;
                }
            }
            RegionId::EnvPage(page) => {
                if let Some(view) = &mut self.settings {
                    view.env_page = page.min(1);
                }
            }
            RegionId::EnvToggle(kind) => {
                let current = settings::env_toggle_state(&data.settings.environment, kind);
                self.change_settings(data, |s| {
                    let e = &mut s.environment;
                    match kind {
                        EnvToggleKind::Enable => e.enabled = !current,
                        EnvToggleKind::PrivacyMode => e.privacy_mode = !current,
                        EnvToggleKind::TrackActiveWindow => e.track_active_window = !current,
                        EnvToggleKind::TrackOpenApplications => e.track_open_applications = !current,
                        EnvToggleKind::TrackUserActivity => e.track_user_activity = !current,
                        EnvToggleKind::ContextDialogue => e.context_dialogue = !current,
                        EnvToggleKind::WindowInteraction => e.window_interaction = !current,
                        EnvToggleKind::FullscreenProtection => e.fullscreen_protection = !current,
                        EnvToggleKind::Ocr => e.ocr_enabled = !current,
                        EnvToggleKind::ComputerVision => e.computer_vision_enabled = !current,
                    }
                });
                match kind {
                    EnvToggleKind::Enable => {
                        self.toast(if current {
                            "Восприятие окружения выключено"
                        } else {
                            "Восприятие окружения включено"
                        });
                    }
                    EnvToggleKind::PrivacyMode => {
                        self.toast(if current {
                            "Режим приватности выключен"
                        } else {
                            "Режим приватности включён: сбор данных остановлен"
                        });
                    }
                    _ => {}
                }
            }
            RegionId::EnvDialogueFrequency(freq) => {
                self.change_settings(data, |s| s.environment.dialogue_frequency = freq);
                self.toast(format!("Частота контекстных реплик: {}", freq.label_ru()));
            }
            RegionId::EnvCategory(cat) => {
                let enabled = !data.settings.environment.is_category_enabled(cat);
                self.change_settings(data, |s| s.environment.set_category_enabled(cat, enabled));
                self.toast(format!(
                    "Категория «{}»: {}",
                    cat.label_ru(),
                    if enabled { "включена" } else { "выключена" }
                ));
            }
            RegionId::EnvIgnoreApp(process) => {
                let was_ignored = data.settings.environment.is_ignored(&process);
                self.change_settings(data, |s| {
                    s.environment.toggle_ignored(&process);
                });
                self.toast(if was_ignored {
                    format!("Приложение {process} снова отслеживается")
                } else {
                    format!("Приложение {process} добавлено в исключения")
                });
            }
            RegionId::EnvCycleAppCategory(process) => {
                let mut preview = data.settings.environment.clone();
                preview.cycle_category_override(&process);
                let new_cat = preview.classify(&process, None);
                self.change_settings(data, |s| {
                    s.environment.cycle_category_override(&process);
                });
                self.toast(format!("Категория {process}: {}", new_cat.label_ru()));
            }
            RegionId::EnvToggleAppInteraction(process) => {
                let was_allowed = data.settings.environment.interaction_allowed(&process);
                self.change_settings(data, |s| {
                    s.environment.toggle_interaction_allowed(&process);
                });
                self.toast(if was_allowed {
                    format!("Взаимодействие с окнами {process} запрещено")
                } else {
                    format!("Взаимодействие с окнами {process} разрешено")
                });
            }
            RegionId::EnvIdleDown => {
                self.change_settings(data, |s| {
                    s.environment.idle_threshold_secs =
                        s.environment.idle_threshold_secs.saturating_sub(30).max(30);
                });
            }
            RegionId::EnvIdleUp => {
                self.change_settings(data, |s| {
                    s.environment.idle_threshold_secs =
                        (s.environment.idle_threshold_secs.saturating_add(30)).min(1800);
                });
            }
            RegionId::EnvAwayDown => {
                self.change_settings(data, |s| {
                    s.environment.away_threshold_secs =
                        s.environment.away_threshold_secs.saturating_sub(60).max(60);
                });
            }
            RegionId::EnvAwayUp => {
                self.change_settings(data, |s| {
                    s.environment.away_threshold_secs =
                        (s.environment.away_threshold_secs.saturating_add(60)).min(7200);
                });
            }
            RegionId::EnvLongDown => {
                self.change_settings(data, |s| {
                    s.environment.long_activity_threshold_minutes = s
                        .environment
                        .long_activity_threshold_minutes
                        .saturating_sub(15)
                        .max(15);
                });
            }
            RegionId::EnvLongUp => {
                self.change_settings(data, |s| {
                    s.environment.long_activity_threshold_minutes = (s
                        .environment
                        .long_activity_threshold_minutes
                        .saturating_add(15))
                    .min(480);
                });
            }
            RegionId::ProfileReset => {
                let selected = self.settings.as_ref().and_then(|view| {
                    view.profile_selected
                        .as_ref()
                        .filter(|id| data.character(id).is_some())
                        .cloned()
                        .or_else(|| data.characters.first().map(|c| c.instance_id.clone()))
                });
                let Some(instance_id) = selected else {
                    return;
                };
                let confirm_now = self
                    .settings
                    .as_mut()
                    .map(|view| {
                        if view.reset_confirm {
                            view.reset_confirm = false;
                            true
                        } else {
                            view.reset_confirm = true;
                            false
                        }
                    })
                    .unwrap_or(false);
                if confirm_now {
                    self.actions
                        .push(UiAction::Command(GameCommand::ResetCharacterHistory {
                            instance_id,
                        }));
                    self.toast("Личная история сброшена");
                } else {
                    self.toast("Нажмите «Подтвердить сброс истории» ещё раз");
                }
            }
            RegionId::BreakFreq(freq) => {
                self.change_settings(data, |s| s.break_frequency = freq);
                self.toast(format!("Частота перерывов: {}", freq.label_ru()));
            }
            RegionId::ToggleAutoBreak => {
                self.change_settings(data, |s| s.auto_break_offers = !s.auto_break_offers);
            }
            RegionId::Scale(v) => {
                self.change_settings(data, |s| s.character_scale = v as f32);
                self.toast(format!("Масштаб персонажа: {v}x"));
            }
            RegionId::UiScale(v) => {
                let value = v as f32 / 10.0;
                self.change_settings(data, |s| s.ui_scale = value);
                self.toast(format!("Масштаб интерфейса: {}x", if v % 10 == 0 { format!("{}", v / 10) } else { format!("{:.1}", value) }));
            }
            RegionId::ToggleEco => {
                self.change_settings(data, |s| s.eco_mode = !s.eco_mode);
                self.toast(if data.settings.eco_mode {
                    "Эко-режим выключен"
                } else {
                    "Эко-режим включён"
                });
            }
            RegionId::ToggleSound => {
                self.change_settings(data, |s| s.sound_enabled = !s.sound_enabled);
            }
            RegionId::VolumeDown => {
                self.change_settings(data, |s| {
                    s.sound_volume = ((s.sound_volume - 0.1) * 10.0).round().clamp(0.0, 10.0) / 10.0;
                });
            }
            RegionId::VolumeUp => {
                self.change_settings(data, |s| {
                    s.sound_volume = ((s.sound_volume + 0.1) * 10.0).round().clamp(0.0, 10.0) / 10.0;
                });
            }
            RegionId::ToggleAutostart => {
                self.change_settings(data, |s| s.launch_at_startup = !s.launch_at_startup);
                self.toast(if data.settings.launch_at_startup {
                    "Автозапуск выключен"
                } else {
                    "Автозапуск включён"
                });
            }
            RegionId::TimerLabel(i) => {
                if let Some(view) = &mut self.settings {
                    view.timer_label_idx = i.min(TIMER_LABELS.len() - 1);
                }
            }
            RegionId::TimerMinutesDown => {
                if let Some(view) = &mut self.settings {
                    view.timer_minutes = view
                        .timer_minutes
                        .saturating_sub(TIMER_STEP_MINUTES)
                        .max(TIMER_MIN_MINUTES);
                }
            }
            RegionId::TimerMinutesUp => {
                if let Some(view) = &mut self.settings {
                    view.timer_minutes = (view.timer_minutes + TIMER_STEP_MINUTES).min(TIMER_MAX_MINUTES);
                }
            }
            RegionId::TimerPreset(minutes) => {
                if let Some(view) = &mut self.settings {
                    view.timer_minutes = minutes.clamp(TIMER_MIN_MINUTES, TIMER_MAX_MINUTES);
                }
            }
            RegionId::TimerStart => {
                if let Some(view) = self.settings.clone() {
                    let minutes = view.timer_minutes.clamp(TIMER_MIN_MINUTES, TIMER_MAX_MINUTES);
                    let label = view.timer_label().to_string();
                    self.actions.push(UiAction::Command(GameCommand::StartTimer {
                        label: label.clone(),
                        duration_secs: (minutes * 60) as f32,
                    }));
                    self.toast(format!("Таймер «{label}» запущен на {minutes} мин"));
                }
            }
            RegionId::TimerCancel(id) => {
                self.actions.push(UiAction::Command(GameCommand::CancelTimer { id }));
            }
            RegionId::HistoryOlder => self.scroll_history(data, 1),
            RegionId::HistoryNewer => self.scroll_history(data, -1),
            RegionId::HistoryLatest => {
                if let Some(view) = &mut self.settings {
                    view.history_scroll = 0;
                }
            }
            RegionId::ManagerSpawn(pack_id) => {
                let name = data
                    .packs
                    .iter()
                    .find(|p| p.id == pack_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| pack_id.clone());
                self.actions.push(UiAction::Command(GameCommand::SpawnCharacter {
                    pack_id,
                    x: None,
                }));
                self.toast(format!("{name} появился на рабочем столе"));
            }
            RegionId::ManagerPanel(instance_id) => {
                self.settings = None;
                self.character_panel = Some(instance_id);
                self.drink_picker = None;
            }
            RegionId::ManagerHide(instance_id) => {
                let name = data
                    .character(&instance_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| instance_id.clone());
                self.actions.push(UiAction::HideCharacter(instance_id));
                self.toast(format!("{name} скрыт"));
            }
            RegionId::ManagerShow(instance_id) => {
                self.actions.push(UiAction::ShowCharacter(instance_id));
            }
            RegionId::ManagerRemove(instance_id) => {
                self.actions.push(UiAction::Command(GameCommand::RemoveCharacter {
                    instance_id: instance_id.clone(),
                }));
                self.close_for_character(&instance_id);
            }
        }
    }
}
