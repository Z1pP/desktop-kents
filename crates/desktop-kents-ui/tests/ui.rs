//! Integration tests for the in-overlay UI: frames are built from a real engine world and driven
//! through the same pointer/take_actions API the application uses.

use desktop_kents_characters::builtin_registry;
use desktop_kents_core::components::CharacterBrain;
use desktop_kents_core::geometry::{Rect, Vec2, WorkArea};
use desktop_kents_core::settings::{BreakFrequency, GameSettings};
use desktop_kents_core::state::CharacterState;
use desktop_kents_core::{GameCommand, WorldGeometry};
use desktop_kents_engine::util;
use desktop_kents_engine::GameWorld;
use desktop_kents_ui::*;

fn geometry(scale: f32) -> WorldGeometry {
    WorldGeometry::from_work_areas(vec![WorkArea::new(0.0, 0.0, 1920.0, 1040.0)], scale)
}

fn engine() -> GameWorld {
    let mut settings = GameSettings::default();
    settings.character_scale = 2.0;
    settings.auto_break_offers = false;
    let geo = geometry(settings.world_scale(1.0));
    let mut w = GameWorld::new(builtin_registry().unwrap(), geo, settings, Some(7));
    w.set_paused(false);
    w
}

fn default_env() -> UiEnv {
    UiEnv {
        packs: vec![PackInfo {
            id: "drunk-kent".into(),
            name: "Кент-алкаш".into(),
            version: "1.0.0".into(),
            author: "Desktop Kents".into(),
            description: String::new(),
            builtin: true,
            loaded: true,
            disabled: false,
        }],
        disabled_packs: Vec::new(),
        plugin_failures: Vec::new(),
        history_limit: 0,
    }
}

fn data(engine: &GameWorld, env: &UiEnv) -> UiData {
    UiData::collect(engine, env)
}

fn spawn(engine: &mut GameWorld, x: f32) -> String {
    let e = engine.spawn_character_now("drunk-kent", Some(x)).expect("spawn");
    engine
        .world
        .get::<desktop_kents_core::components::CharacterIdentity>(e)
        .unwrap()
        .instance_id
        .clone()
}

fn texts(frame: &UiFrame) -> Vec<String> {
    frame.draw.texts.iter().map(|t| t.text.clone()).collect()
}

fn has_text(frame: &UiFrame, needle: &str) -> bool {
    frame.draw.texts.iter().any(|t| t.text.contains(needle))
}

fn region_rect(frame: &UiFrame, id: &RegionId) -> Rect {
    frame
        .regions
        .iter()
        .find(|r| &r.id == id && r.enabled)
        .unwrap_or_else(|| panic!("region {id:?} not found in {:?}", frame.regions.iter().map(|r| &r.id).collect::<Vec<_>>()))
        .rect
}

/// Simulates a full left click (press + release) on the centre of `id`.
fn click(ui: &mut Ui, data: &UiData, id: &RegionId) {
    let frame = ui.build(data);
    let region = frame
        .regions
        .iter()
        .find(|r| &r.id == id && r.enabled)
        .unwrap_or_else(|| panic!("region {id:?} not clickable"))
        .clone();
    let c = region.rect.center();
    let cap = ui.pointer_down(c, data);
    assert_eq!(cap, UiCapture::Consumed, "press on {id:?} must be consumed");
    let consumed = ui.pointer_up(c, data);
    assert!(consumed, "release of {id:?} must be consumed");
}

fn action_commands(actions: &[UiAction]) -> Vec<GameCommand> {
    actions
        .iter()
        .filter_map(|a| match a {
            UiAction::Command(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

// --- Empty state --------------------------------------------------------------------------------

#[test]
fn empty_ui_draws_nothing_and_is_click_through() {
    let w = engine();
    let env = default_env();
    let d = data(&w, &env);
    let ui = Ui::new();
    let frame = ui.build(&d);
    assert!(frame.draw.is_empty());
    assert!(frame.regions.is_empty());
    assert!(frame.blocks.is_empty());
    assert!(!frame.is_over_ui(Vec2::new(500.0, 500.0)));
    assert_eq!(ui.cursor_hint(&frame, Vec2::new(500.0, 500.0)), CursorHint::Default);
    assert!(!ui.wants_global_pointer());
}

// --- Character panel ----------------------------------------------------------------------------

#[test]
fn character_panel_shows_name_stats_need_bars_and_buttons() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 800.0);
    // Give one drink so the alcohol counter is non-zero.
    w.send(GameCommand::GiveDrink {
        instance_id: id.clone(),
        item_def: "beer".into(),
    });
    w.run_for(0.1);

    let d = data(&w, &env);
    let mut ui = Ui::new();
    ui.open_panel(&id);
    let frame = ui.build(&d);
    let tx = texts(&frame);

    // Title, state, irritation level.
    assert!(tx.iter().any(|t| t == "Кент"), "name in title: {tx:?}");
    assert!(tx.iter().any(|t| t.contains("Выпивает") || t.contains("Гуляет") || t.contains("Общается")), "state label");
    // Drinks counter label from the pack + value.
    assert!(tx.iter().any(|t| t == "Выпито алкоголя"), "drinks label: {tx:?}");
    // All six need names are shown.
    for need in ["Сытость", "Жажда", "Энергия", "Раздражение", "Желание работать", "Алкоголь"] {
        assert!(tx.iter().any(|t| t.contains(need)), "need label {need} missing in {tx:?}");
    }
    // Four action buttons.
    for label in ["Дать напиток", "Поговорить", "Покормить", "Погладить"] {
        assert!(has_text(&frame, label), "button {label} missing");
    }
    for region in [
        RegionId::PanelClose,
        RegionId::PanelGiveDrink,
        RegionId::PanelTalk,
        RegionId::PanelFeed,
        RegionId::PanelPet,
    ] {
        region_rect(&frame, &region);
    }
    // Need bars: 6 background rects (with borders) exist among the panel rectangles.
    let bordered = frame.draw.rects.iter().filter(|r| r.border.is_some()).count();
    assert!(bordered >= 6 + 1, "need bars + window border drawn: {bordered}");
    // Panel blocks the pointer and sits inside the desktop bounds.
    let panel_region = region_rect(&frame, &RegionId::PanelTalk);
    assert!(frame.blocks_point(panel_region.center()));
    for b in &frame.blocks {
        assert!(b.x >= 0.0 && b.y >= 0.0 && b.right() <= 1920.0 && b.bottom() <= 1040.0, "panel inside bounds: {b:?}");
    }
    assert_eq!(ui.cursor_hint(&frame, panel_region.center()), CursorHint::Hand);
    // Hovering a button updates hover state.
    assert!(ui.pointer_move(panel_region.center(), &d));
    assert_eq!(ui.hovered, Some(RegionId::PanelTalk));
}

#[test]
fn panel_buttons_send_talk_feed_pet_commands() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 800.0);
    w.run_for(0.3);
    let d = data(&w, &env);
    let mut ui = Ui::new();
    ui.open_panel(&id);

    for (region, expected) in [
        (RegionId::PanelTalk, GameCommand::Talk { instance_id: id.clone() }),
        (RegionId::PanelFeed, GameCommand::Feed { instance_id: id.clone() }),
        (RegionId::PanelPet, GameCommand::Pet { instance_id: id.clone() }),
    ] {
        click(&mut ui, &d, &region);
        let actions = ui.take_actions();
        assert_eq!(actions, vec![UiAction::Command(expected)]);
        for cmd in action_commands(&actions) {
            w.send(cmd);
        }
        w.run_for(0.1);
    }
    // All three interactions reached the engine and were logged.
    let log = &w.log().entries;
    assert!(
        log.iter().filter(|e| e.kind == "character_interacted").count() >= 3,
        "interactions logged: {log:?}"
    );
    let entity = util::character_by_instance(&w.world, &id).expect("character still exists");
    let brain = w.world.get::<CharacterBrain>(entity).unwrap();
    assert_eq!(brain.state, CharacterState::Interacting, "social interaction plays the reaction state");

    // Close button closes the panel without actions.
    let d2 = data(&w, &env);
    click(&mut ui, &d2, &RegionId::PanelClose);
    assert!(ui.character_panel.is_none());
    assert!(ui.take_actions().is_empty());
}

#[test]
fn give_drink_opens_picker_and_sends_give_drink_command() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 800.0);
    w.run_for(0.2);
    let d = data(&w, &env);
    let mut ui = Ui::new();
    ui.open_panel(&id);

    // Open the picker.
    click(&mut ui, &d, &RegionId::PanelGiveDrink);
    assert_eq!(ui.drink_picker.as_deref(), Some(id.as_str()));
    assert!(ui.take_actions().is_empty());
    let frame = ui.build(&d);
    for drink in ["Пиво", "Водка", "Кола", "Вода"] {
        assert!(has_text(&frame, drink), "drink {drink} offered");
    }
    assert!(has_text(&frame, "алк."));
    assert!(has_text(&frame, "б/а"));
    let vodka_region = RegionId::DrinkOption {
        instance_id: id.clone(),
        item_def: "vodka".into(),
    };
    let rect = region_rect(&frame, &vodka_region);
    // The expanded picker stays inside the desktop bounds.
    for b in &frame.blocks {
        assert!(b.y >= 0.0 && b.bottom() <= 1040.0, "expanded panel inside bounds: {b:?}");
    }
    assert!(rect.bottom() <= 1040.0);
    assert!(ui.wants_global_pointer(), "open picker captures desktop clicks");

    // Pick vodka.
    click(&mut ui, &d, &vodka_region);
    assert!(ui.drink_picker.is_none(), "picker closes after choosing");
    let actions = ui.take_actions();
    assert_eq!(
        actions,
        vec![UiAction::Command(GameCommand::GiveDrink {
            instance_id: id.clone(),
            item_def: "vodka".into()
        })]
    );
    assert!(ui.toast.as_ref().is_some_and(|t| t.text.contains("Водка")));

    // The engine accepts the command and queues the drink.
    for cmd in action_commands(&actions) {
        w.send(cmd);
    }
    w.step_once();
    w.step_once();
    let entity = util::character_by_instance(&w.world, &id).expect("character still exists");
    let brain = w.world.get::<CharacterBrain>(entity).unwrap();
    assert!(
        brain.drink_queue.iter().any(|d| d == "vodka") || brain.pending_drink.is_some(),
        "drink was queued: queue={:?} pending={:?}",
        brain.drink_queue,
        brain.pending_drink
    );

    // Clicking the primary button again toggles the picker closed.
    let d2 = data(&w, &env);
    click(&mut ui, &d2, &RegionId::PanelGiveDrink);
    assert!(ui.drink_picker.is_some());
    click(&mut ui, &d2, &RegionId::PanelGiveDrink);
    assert!(ui.drink_picker.is_none());
}

#[test]
fn panel_stays_inside_bounds_for_characters_near_screen_edges() {
    let mut w = engine();
    let env = default_env();
    let left = spawn(&mut w, 40.0);
    let right = spawn(&mut w, 1895.0);
    let d = data(&w, &env);
    for id in [left, right] {
        for picker in [false, true] {
            let mut ui = Ui::new();
            ui.open_panel(&id);
            if picker {
                ui.drink_picker = Some(id.clone());
            }
            let frame = ui.build(&d);
            assert!(!frame.blocks.is_empty());
            for b in &frame.blocks {
                assert!(b.x >= 0.0 && b.right() <= 1920.0, "x inside bounds: {b:?}");
                assert!(b.y >= 0.0 && b.bottom() <= 1040.0, "y inside bounds: {b:?}");
            }
        }
    }
}

// --- Context menu -------------------------------------------------------------------------------

#[test]
fn context_menu_lists_all_entries_and_executes_actions() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 800.0);
    let d = data(&w, &env);
    let mut ui = Ui::new();

    assert!(ui.right_click(Vec2::new(700.0, 400.0), Some(id.clone()), &d));
    let frame = ui.build(&d);
    for action in [
        MenuAction::Talk,
        MenuAction::Stats,
        MenuAction::Give,
        MenuAction::Pet,
        MenuAction::Move,
        MenuAction::Hide,
        MenuAction::Settings,
        MenuAction::Remove,
    ] {
        assert!(has_text(&frame, action.label_ru()), "menu entry {}", action.label_ru());
        region_rect(&frame, &RegionId::MenuAction { instance_id: id.clone(), action });
    }
    // Exact Russian labels required by the specification.
    for label in [
        "Поговорить",
        "Посмотреть характеристики",
        "Передать предмет",
        "Погладить",
        "Переместить",
        "Скрыть",
        "Настроить",
        "Удалить",
    ] {
        assert!(has_text(&frame, label), "label {label}");
    }
    let menu_blocks = frame.blocks.len();
    assert!(menu_blocks >= 1);
    let menu_action = |a: MenuAction| RegionId::MenuAction {
        instance_id: id.clone(),
        action: a,
    };

    // "Поговорить" sends Talk and closes the menu.
    click(&mut ui, &d, &menu_action(MenuAction::Talk));
    assert!(ui.context_menu.is_none());
    assert_eq!(
        ui.take_actions(),
        vec![UiAction::Command(GameCommand::Talk { instance_id: id.clone() })]
    );

    // "Посмотреть характеристики" opens the panel.
    ui.right_click(Vec2::new(700.0, 400.0), Some(id.clone()), &d);
    click(&mut ui, &d, &menu_action(MenuAction::Stats));
    assert_eq!(ui.character_panel.as_deref(), Some(id.as_str()));
    assert!(ui.drink_picker.is_none());

    // "Передать предмет" opens the panel with the drink picker expanded.
    ui.right_click(Vec2::new(700.0, 400.0), Some(id.clone()), &d);
    click(&mut ui, &d, &menu_action(MenuAction::Give));
    assert_eq!(ui.character_panel.as_deref(), Some(id.as_str()));
    assert_eq!(ui.drink_picker.as_deref(), Some(id.as_str()));
    let frame = ui.build(&d);
    region_rect(
        &frame,
        &RegionId::DrinkOption {
            instance_id: id.clone(),
            item_def: "beer".into(),
        },
    );

    // "Погладить" sends Pet.
    ui.right_click(Vec2::new(700.0, 400.0), Some(id.clone()), &d);
    click(&mut ui, &d, &menu_action(MenuAction::Pet));
    assert_eq!(
        ui.take_actions(),
        vec![UiAction::Command(GameCommand::Pet { instance_id: id.clone() })]
    );

    // "Настроить" opens the settings window.
    ui.right_click(Vec2::new(700.0, 400.0), Some(id.clone()), &d);
    click(&mut ui, &d, &menu_action(MenuAction::Settings));
    assert!(ui.is_settings_open());
    assert_eq!(ui.settings.as_ref().unwrap().tab, SettingsTab::Main);
    ui.close_settings();

    // "Переместить" arms the relocation mode; the next desktop click reports MoveCharacter.
    ui.right_click(Vec2::new(700.0, 400.0), Some(id.clone()), &d);
    click(&mut ui, &d, &menu_action(MenuAction::Move));
    assert_eq!(ui.move_mode.as_deref(), Some(id.as_str()));
    assert!(ui.wants_global_pointer());
    let target = Vec2::new(1234.0, 500.0);
    let frame = ui.build(&d);
    assert_eq!(ui.cursor_hint(&frame, target), CursorHint::Crosshair);
    match ui.pointer_down(target, &d) {
        UiCapture::MoveCharacter { instance_id, x } => {
            assert_eq!(instance_id, id);
            assert_eq!(x, 1234.0);
        }
        other => panic!("expected MoveCharacter, got {other:?}"),
    }
    assert!(ui.move_mode.is_none());
    assert!(ui.pointer_up(target, &d), "release of the placement click is consumed");
    assert!(ui.take_actions().is_empty());

    // "Скрыть" emits HideCharacter and closes the panel.
    ui.open_panel(&id);
    ui.right_click(Vec2::new(700.0, 400.0), Some(id.clone()), &d);
    click(&mut ui, &d, &menu_action(MenuAction::Hide));
    assert_eq!(ui.take_actions(), vec![UiAction::HideCharacter(id.clone())]);
    assert!(ui.character_panel.is_none());
    assert!(ui.context_menu.is_none());

    // "Удалить" sends RemoveCharacter and closes the panel.
    ui.open_panel(&id);
    ui.right_click(Vec2::new(700.0, 400.0), Some(id.clone()), &d);
    click(&mut ui, &d, &menu_action(MenuAction::Remove));
    assert_eq!(
        ui.take_actions(),
        vec![UiAction::Command(GameCommand::RemoveCharacter {
            instance_id: id.clone()
        })]
    );
    assert!(ui.character_panel.is_none());
}

#[test]
fn context_menu_is_clamped_inside_bounds_and_dismissed_by_outside_right_click() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 800.0);
    let d = data(&w, &env);
    let mut ui = Ui::new();
    // Open at the bottom-right corner: the menu must be clamped back inside the screen.
    ui.right_click(Vec2::new(1910.0, 1030.0), Some(id.clone()), &d);
    let frame = ui.build(&d);
    for b in &frame.blocks {
        assert!(b.right() <= 1920.0 && b.bottom() <= 1040.0, "menu inside bounds: {b:?}");
    }
    // Right click on empty desktop closes the menu and is consumed.
    assert!(ui.right_click(Vec2::new(500.0, 300.0), None, &d));
    assert!(ui.context_menu.is_none());
    // Without a menu the right click passes through.
    assert!(!ui.right_click(Vec2::new(500.0, 300.0), None, &d));
}

// --- Input routing ------------------------------------------------------------------------------

#[test]
fn desktop_clicks_pass_through_and_popups_capture_global_pointer() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 800.0);
    let d = data(&w, &env);
    let mut ui = Ui::new();

    // Empty desktop: not blocked, press passes to the engine.
    let empty = Vec2::new(300.0, 300.0);
    assert!(!ui.pointer_move(empty, &d));
    assert_eq!(ui.pointer_down(empty, &d), UiCapture::PassThrough);
    assert!(!ui.pointer_up(empty, &d));

    // Open the panel: clicks on the panel background are consumed (not desktop clicks).
    ui.open_panel(&id);
    let frame = ui.build(&d);
    let panel_bg = frame.blocks[0];
    // A point inside the panel but outside any button: just inside the top-left corner.
    let bg_point = Vec2::new(panel_bg.x + 4.0, panel_bg.y + 4.0);
    assert!(frame.region_at(bg_point).is_none());
    assert_eq!(ui.pointer_down(bg_point, &d), UiCapture::Consumed);
    assert!(ui.pointer_up(bg_point, &d));
    assert!(ui.take_actions().is_empty());

    // Clicking the desktop outside the panel passes through and keeps the panel open.
    assert_eq!(ui.pointer_down(empty, &d), UiCapture::PassThrough);
    assert!(ui.pointer_move(empty, &d) == false);
    assert!(ui.character_panel.is_some());

    // With the drink picker open, any desktop click only dismisses the picker.
    ui.drink_picker = Some(id.clone());
    assert!(ui.pointer_move(empty, &d), "open picker captures the pointer");
    assert_eq!(ui.pointer_down(empty, &d), UiCapture::Consumed);
    assert!(ui.drink_picker.is_none());
    assert!(ui.pointer_up(empty, &d));
    assert!(ui.take_actions().is_empty());

    // Release without a consumed press is not consumed.
    assert!(!ui.pointer_up(empty, &d));
}

#[test]
fn escape_closes_topmost_layer_first() {
    let mut w = engine();
    let id = spawn(&mut w, 800.0);
    let mut ui = Ui::new();
    assert!(!ui.key_escape());

    ui.open_panel(&id);
    ui.open_settings(SettingsTab::Main);
    ui.open_context_menu(&id, Vec2::new(80.0, 80.0));

    assert!(ui.key_escape());
    assert!(ui.context_menu.is_none());
    assert!(ui.is_settings_open());
    ui.drink_picker = Some(id.clone());
    assert!(ui.key_escape());
    assert!(ui.drink_picker.is_none());
    assert!(ui.key_escape());
    assert!(ui.character_panel.is_none());
    assert!(ui.is_settings_open(), "settings window is the last to close");
    assert!(ui.key_escape());
    assert!(!ui.is_settings_open());
    assert!(!ui.key_escape());
}

#[test]
fn sync_clears_ui_for_removed_or_hidden_characters() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 800.0);
    let d = data(&w, &env);
    let mut ui = Ui::new();
    ui.open_panel(&id);
    ui.sync(&d);
    assert!(ui.character_panel.is_some());

    // Hide the character: the panel disappears from both the frame and the state.
    w.set_character_hidden(&id, true);
    let d_hidden = data(&w, &env);
    assert!(d_hidden.character(&id).unwrap().hidden);
    // Even before sync, the frame does not draw a panel for a hidden character.
    let frame = ui.build(&d_hidden);
    assert!(frame.regions.is_empty());
    ui.sync(&d_hidden);
    assert!(ui.character_panel.is_none());

    // Show again, open the panel, then remove the character.
    w.set_character_hidden(&id, false);
    ui.open_panel(&id);
    w.send(GameCommand::RemoveCharacter {
        instance_id: id.clone(),
    });
    w.run_for(0.05);
    let d_removed = data(&w, &env);
    assert!(d_removed.characters.is_empty());
    ui.sync(&d_removed);
    assert!(ui.character_panel.is_none());
    assert!(ui.build(&d_removed).regions.is_empty());
}

// --- Settings window ----------------------------------------------------------------------------

#[test]
fn settings_main_tab_changes_settings() {
    let mut w = engine();
    let env = default_env();
    let d = data(&w, &env);
    let mut ui = Ui::new();
    ui.open_settings(SettingsTab::Main);
    let frame = ui.build(&d);
    assert!(has_text(&frame, "Настройки"));
    for tab in SettingsTab::ALL {
        assert!(has_text(&frame, tab.label_ru()));
        region_rect(&frame, &RegionId::SettingsTab(tab));
    }
    for label in [
        "Частота предложений перерыва",
        "Автоматические предложения перерыва",
        "Масштаб персонажа и предметов",
        "Масштаб интерфейса",
        "Эко-режим (лимит FPS, меньше нагрузки)",
        "Звук",
        "Громкость",
        "Запускать вместе с системой",
    ] {
        assert!(has_text(&frame, label), "missing settings label {label}");
    }
    for region in [RegionId::BreakFreq(BreakFrequency::Rare), RegionId::BreakFreq(BreakFrequency::Normal), RegionId::BreakFreq(BreakFrequency::Often), RegionId::Scale(1), RegionId::Scale(2), RegionId::Scale(3), RegionId::UiScale(10), RegionId::UiScale(15), RegionId::UiScale(20), RegionId::ToggleEco, RegionId::ToggleSound, RegionId::VolumeDown, RegionId::VolumeUp, RegionId::ToggleAutostart, RegionId::ToggleAutoBreak, RegionId::SettingsClose] {
        region_rect(&frame, &region);
    }
    // The window blocks the whole screen centre.
    assert!(frame.blocks_point(Vec2::new(960.0, 520.0)));

    // Break frequency.
    click(&mut ui, &d, &RegionId::BreakFreq(BreakFrequency::Often));
    let new_settings = match ui.take_actions().as_slice() {
        [UiAction::SettingsChanged(s)] => s.clone(),
        other => panic!("expected SettingsChanged, got {other:?}"),
    };
    assert_eq!(new_settings.break_frequency, BreakFrequency::Often);
    w.set_settings(new_settings.clone());
    let d = data(&w, &env);

    // The UI is stateless with respect to settings: like the application, every SettingsChanged
    // action is applied to the engine before the next snapshot is collected.
    let apply = |w: &mut GameWorld, ui: &mut Ui| -> GameSettings {
        let actions = ui.take_actions();
        match actions.as_slice() {
            [UiAction::SettingsChanged(s)] => {
                w.set_settings(s.clone());
                data(w, &env).settings
            }
            other => panic!("expected SettingsChanged, got {other:?}"),
        }
    };

    // Eco mode.
    click(&mut ui, &d, &RegionId::ToggleEco);
    let s = apply(&mut w, &mut ui);
    assert!(s.eco_mode);
    let d = data(&w, &env);

    // Scale.
    click(&mut ui, &d, &RegionId::Scale(3));
    let s = apply(&mut w, &mut ui);
    assert_eq!(s.character_scale, 3.0);
    let d = data(&w, &env);

    // Interface scale: 1.5x enlarges every UI element (text, panels, menus, tooltips).
    let base_ui = d.ui_scale();
    click(&mut ui, &d, &RegionId::UiScale(15));
    let s = apply(&mut w, &mut ui);
    assert_eq!(s.ui_scale, 1.5);
    let d = data(&w, &env);
    assert!((d.ui_scale() - base_ui * 1.5).abs() < 1e-3, "ui_scale multiplies the DPI density");
    // The enlarged settings window still fits inside the desktop with every control visible.
    let big = ui.build(&d);
    assert_eq!(big.ui_scale, d.ui_scale());
    for region in [RegionId::UiScale(10), RegionId::UiScale(15), RegionId::UiScale(20), RegionId::ToggleAutostart, RegionId::SettingsClose, RegionId::VolumeUp] {
        let r = region_rect(&big, &region);
        let bounds = d.geometry.bounds();
        assert!(
            r.x >= bounds.x && r.y >= bounds.y && r.right() <= bounds.right() && r.bottom() <= bounds.bottom(),
            "region {region:?} at {r:?} stays inside the desktop at 1.5x interface scale"
        );
    }
    // Back to 1x interface so the remaining checks use the compact window.
    click(&mut ui, &d, &RegionId::UiScale(10));
    let s = apply(&mut w, &mut ui);
    assert_eq!(s.ui_scale, 1.0);
    let d = data(&w, &env);

    // Volume down/up.
    let mut volume = d.settings.sound_volume;
    let mut d = d;
    for (region, delta) in [
        (RegionId::VolumeDown, -0.1_f32),
        (RegionId::VolumeUp, 0.1_f32),
        (RegionId::VolumeUp, 0.1_f32),
    ] {
        click(&mut ui, &d, &region);
        let s = apply(&mut w, &mut ui);
        volume = ((volume + delta) * 10.0).round() / 10.0;
        assert!((s.sound_volume - volume).abs() < 1e-6, "volume {} vs {}", s.sound_volume, volume);
        d = data(&w, &env);
    }

    // Toggles: sound, autostart, automatic break offers.
    click(&mut ui, &d, &RegionId::ToggleSound);
    let s = apply(&mut w, &mut ui);
    assert!(!s.sound_enabled);
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::ToggleAutostart);
    let s = apply(&mut w, &mut ui);
    assert!(s.launch_at_startup);
    let d = data(&w, &env);
    assert!(!d.settings.auto_break_offers, "test world starts with automatic offers disabled");
    click(&mut ui, &d, &RegionId::ToggleAutoBreak);
    let s = apply(&mut w, &mut ui);
    assert!(s.auto_break_offers);
    let d = data(&w, &env);

    // The persisted settings now carry every change; the break frequency set first is still there.
    assert_eq!(d.settings.break_frequency, BreakFrequency::Often);
    assert!(d.settings.eco_mode);
    assert_eq!(d.settings.character_scale, 3.0);
    assert!(!d.settings.sound_enabled);
    assert!(d.settings.launch_at_startup);
    assert!(d.settings.auto_break_offers);
    assert!((d.settings.sound_volume - 0.7).abs() < 1e-6);

    // Clicking the already selected option emits no action.
    click(&mut ui, &d, &RegionId::BreakFreq(BreakFrequency::Often));
    assert!(ui.take_actions().is_empty());

    // Close.
    click(&mut ui, &d, &RegionId::SettingsClose);
    assert!(!ui.is_settings_open());
    let _ = new_settings;
}

#[test]
fn timers_tab_starts_and_cancels_timers() {
    let mut w = engine();
    let env = default_env();
    spawn(&mut w, 800.0);
    let d = data(&w, &env);
    let mut ui = Ui::new();
    ui.open_settings(SettingsTab::Timers);
    let frame = ui.build(&d);
    assert!(has_text(&frame, "Активные таймеры"));
    assert!(has_text(&frame, "Нет активных таймеров"));
    assert!(has_text(&frame, "Новый таймер"));
    assert!(has_text(&frame, "25 мин"));
    for preset in TIMER_PRESETS {
        region_rect(&frame, &RegionId::TimerPreset(preset));
    }
    region_rect(&frame, &RegionId::TimerStart);
    region_rect(&frame, &RegionId::TimerLabel(0));

    // Pick preset 15, bump to 20, choose label "Работа".
    click(&mut ui, &d, &RegionId::TimerPreset(15));
    assert_eq!(ui.settings.as_ref().unwrap().timer_minutes, 15);
    click(&mut ui, &d, &RegionId::TimerMinutesUp);
    assert_eq!(ui.settings.as_ref().unwrap().timer_minutes, 20);
    click(&mut ui, &d, &RegionId::TimerPreset(60));
    assert_eq!(ui.settings.as_ref().unwrap().timer_minutes, 60);
    for _ in 0..12 {
        click(&mut ui, &d, &RegionId::TimerMinutesUp);
    }
    assert_eq!(ui.settings.as_ref().unwrap().timer_minutes, TIMER_MAX_MINUTES, "clamped at max");
    // At the maximum the "+" button is disabled and no longer clickable.
    let frame = ui.build(&d);
    assert!(frame.regions.iter().all(|r| r.id != RegionId::TimerMinutesUp));
    click(&mut ui, &d, &RegionId::TimerPreset(15));
    click(&mut ui, &d, &RegionId::TimerLabel(1));
    assert_eq!(ui.settings.as_ref().unwrap().timer_label(), "Работа");
    assert!(ui.take_actions().is_empty(), "adjusting the timer form emits no actions");

    // Start: the form is disabled until the next action, so clamp check is not relevant here.
    let frame = ui.build(&d);
    let min_down = region_rect(&frame, &RegionId::TimerMinutesDown);
    assert!(min_down.w > 0.0);
    click(&mut ui, &d, &RegionId::TimerStart);
    let actions = ui.take_actions();
    assert_eq!(
        actions,
        vec![UiAction::Command(GameCommand::StartTimer {
            label: "Работа".into(),
            duration_secs: 15.0 * 60.0,
        })]
    );
    assert!(ui.toast.as_ref().is_some_and(|t| t.text.contains("Работа")));

    // Apply to the engine: the timer appears in the active list.
    for cmd in action_commands(&actions) {
        w.send(cmd);
    }
    w.run_for(0.2);
    let d2 = data(&w, &env);
    assert_eq!(d2.timers.len(), 1);
    let timer_id = d2.timers[0].id.clone();
    assert_eq!(d2.timers[0].label, "Работа");
    let frame = ui.build(&d2);
    assert!(has_text(&frame, "Работа — 14:5") || has_text(&frame, "Работа — 15:00"), "remaining time shown: {:?}", texts(&frame));
    let cancel_region = RegionId::TimerCancel(timer_id.clone());
    region_rect(&frame, &cancel_region);

    // Cancel it.
    click(&mut ui, &d2, &cancel_region);
    let actions = ui.take_actions();
    assert_eq!(actions, vec![UiAction::Command(GameCommand::CancelTimer { id: timer_id })]);
    for cmd in action_commands(&actions) {
        w.send(cmd);
    }
    w.run_for(0.05);
    assert!(data(&w, &env).timers.is_empty());
}

#[test]
fn history_tab_shows_newest_events_and_pages_through_older_ones() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 800.0);
    for _ in 0..30 {
        w.send(GameCommand::Talk { instance_id: id.clone() });
        w.run_for(1.0);
    }
    let d = data(&w, &env);
    assert!(d.history_total >= 30, "history total {}", d.history_total);
    assert_eq!(d.history.len().min(200), d.history.len());

    let mut ui = Ui::new();
    ui.open_settings(SettingsTab::History);
    let frame = ui.build(&d);
    assert!(has_text(&frame, &format!("Всего событий: {}", d.history_total)));
    let history_rows = |frame: &UiFrame| {
        frame
            .draw
            .texts
            .iter()
            .filter(|t| t.text.starts_with('['))
            .map(|t| t.text.clone())
            .collect::<Vec<_>>()
    };
    let rows = history_rows(&frame);
    let m = Metrics::new(d.ui_scale());
    let visible = desktop_kents_ui::settings::history_visible_rows(&d, m);
    assert_eq!(rows.len(), visible.min(d.history.len()));
    // Newest entry is the last one of the chronological history slice.
    let newest = &d.history[d.history.len() - 1];
    // The row may be truncated at the list width with an ellipsis; it must still begin with the
    // newest entry (time prefix + as much of its message as fits).
    let prefix = format!("[{}] ", desktop_kents_ui::settings::fmt_clock(newest.time));
    assert!(rows[0].starts_with(&prefix), "newest first: {} vs {}", rows[0], newest.message);
    let shown_msg = rows[0].trim_start_matches(&prefix).trim_end_matches("...");
    assert!(
        newest.message.starts_with(shown_msg),
        "newest first: {} vs {}",
        rows[0],
        newest.message
    );
    // "Новее" and "К последним" are disabled on the first page, "Старше" is available.
    assert!(frame
        .regions
        .iter()
        .all(|r| !(r.id == RegionId::HistoryNewer && r.enabled)));
    region_rect(&frame, &RegionId::HistoryOlder);

    // Next page (older events).
    click(&mut ui, &d, &RegionId::HistoryOlder);
    assert!(ui.settings.as_ref().unwrap().history_scroll > 0);
    let frame2 = ui.build(&d);
    let rows2 = history_rows(&frame2);
    assert_ne!(rows, rows2);
    assert!(rows2[0] != rows[0]);
    // "Новее" becomes available.
    region_rect(&frame2, &RegionId::HistoryNewer);

    // All the way back with "К последним".
    assert!(d.history.len() > visible, "enough events for paging: {} > {}", d.history.len(), visible);
    let max_scroll = desktop_kents_ui::settings::history_max_scroll(&d, m);
    let scroll_before = ui.settings.as_ref().unwrap().history_scroll;
    assert_eq!(scroll_before, visible.min(max_scroll));
    assert!(scroll_before > 0);
    click(&mut ui, &d, &RegionId::HistoryLatest);
    assert_eq!(ui.settings.as_ref().unwrap().history_scroll, 0);
    assert!(history_rows(&ui.build(&d)) == rows);

    // A page of "Новее" is disabled at the top; wheel scrolling over the list moves the page.
    let list = desktop_kents_ui::settings::history_list_rect(&d, m);
    let over_list = list.center();
    assert!(ui.wheel(over_list, 5.0, &d));
    assert_eq!(ui.settings.as_ref().unwrap().history_scroll, 2);
    assert!(ui.wheel(over_list, -5.0, &d));
    assert_eq!(ui.settings.as_ref().unwrap().history_scroll, 0);
    assert!(!ui.wheel(Vec2::new(10.0, 10.0), 5.0, &d), "wheel outside the list is ignored");
    assert!(ui.take_actions().is_empty());
}

#[test]
fn history_scroll_is_clamped_when_events_shrink() {
    let mut w = engine();
    let env = default_env();
    spawn(&mut w, 800.0);
    let d = data(&w, &env);
    let mut ui = Ui::new();
    ui.open_settings(SettingsTab::History);
    ui.settings.as_mut().unwrap().history_scroll = 5000;
    ui.sync(&d);
    assert_eq!(ui.settings.as_ref().unwrap().history_scroll, 0);
    assert!(ui.build(&d).regions.iter().all(|r| r.id != RegionId::HistoryOlder || !r.enabled));
}

// --- Characters tab (character manager) ---------------------------------------------------------

#[test]
fn characters_tab_spawns_hides_shows_and_removes_characters() {
    let mut w = engine();
    let env = default_env();
    let mut ui = Ui::new();
    ui.open_settings(SettingsTab::Characters);
    let d = data(&w, &env);
    let frame = ui.build(&d);
    assert!(has_text(&frame, "Добавить персонажа"));
    assert!(has_text(&frame, "Кент-алкаш  ·  v1.0.0  ·  встроенный"));
    assert!(has_text(&frame, "На рабочем столе: 0"));
    region_rect(&frame, &RegionId::ManagerSpawn("drunk-kent".into()));

    // Spawn from the manager.
    click(&mut ui, &d, &RegionId::ManagerSpawn("drunk-kent".into()));
    let actions = ui.take_actions();
    assert_eq!(
        actions,
        vec![UiAction::Command(GameCommand::SpawnCharacter {
            pack_id: "drunk-kent".into(),
            x: None
        })]
    );
    for cmd in action_commands(&actions) {
        w.send(cmd);
    }
    w.run_for(0.1);
    let d2 = data(&w, &env);
    assert_eq!(d2.characters.len(), 1);
    let id = d2.characters[0].instance_id.clone();
    let frame = ui.build(&d2);
    assert!(has_text(&frame, "На рабочем столе: 1"));
    assert!(has_text(&frame, "Кент — "));
    region_rect(&frame, &RegionId::ManagerPanel(id.clone()));
    region_rect(&frame, &RegionId::ManagerHide(id.clone()));
    region_rect(&frame, &RegionId::ManagerRemove(id.clone()));

    // Hide: action + engine apply → "(скрыт)" row and the "Показать" button.
    click(&mut ui, &d2, &RegionId::ManagerHide(id.clone()));
    assert_eq!(ui.take_actions(), vec![UiAction::HideCharacter(id.clone())]);
    assert!(w.set_character_hidden(&id, true));
    let d3 = data(&w, &env);
    let frame = ui.build(&d3);
    assert!(has_text(&frame, "(скрыт)"));
    region_rect(&frame, &RegionId::ManagerShow(id.clone()));
    assert!(frame.regions.iter().all(|r| r.id != RegionId::ManagerHide(id.clone())));

    // Show again.
    click(&mut ui, &d3, &RegionId::ManagerShow(id.clone()));
    assert_eq!(ui.take_actions(), vec![UiAction::ShowCharacter(id.clone())]);
    assert!(w.set_character_hidden(&id, false));
    let d4 = data(&w, &env);
    let frame = ui.build(&d4);
    assert!(!has_text(&frame, "(скрыт)"));

    // "Панель" closes settings and opens the character panel.
    click(&mut ui, &d4, &RegionId::ManagerPanel(id.clone()));
    assert!(!ui.is_settings_open());
    assert_eq!(ui.character_panel.as_deref(), Some(id.as_str()));
    ui.close_popups();
    ui.character_panel = None;

    // Remove through the manager.
    ui.open_settings(SettingsTab::Characters);
    click(&mut ui, &d4, &RegionId::ManagerRemove(id.clone()));
    let actions = ui.take_actions();
    assert_eq!(
        actions,
        vec![UiAction::Command(GameCommand::RemoveCharacter {
            instance_id: id.clone()
        })]
    );
    for cmd in action_commands(&actions) {
        w.send(cmd);
    }
    w.run_for(0.05);
    let d5 = data(&w, &env);
    assert!(d5.characters.is_empty());
    ui.sync(&d5);
    assert!(ui.is_settings_open(), "manager stays open after removing a character");
    assert!(has_text(&ui.build(&d5), "На рабочем столе: 0"));
}

#[test]
fn characters_tab_lists_disabled_packs_and_plugin_failures() {
    let w = engine();
    let mut env = default_env();
    env.packs.push(PackInfo {
        id: "broken-pack".into(),
        name: "Сломанный пакет".into(),
        version: "0.1.0".into(),
        author: String::new(),
        description: String::new(),
        builtin: false,
        loaded: false,
        disabled: false,
    });
    env.disabled_packs = vec!["old-pack".into()];
    env.plugin_failures = vec!["broken-pack: manifest.json: invalid API version 2.0".into()];
    let d = data(&w, &env);
    let mut ui = Ui::new();
    ui.open_settings(SettingsTab::Characters);
    let frame = ui.build(&d);
    // Only loaded packs can be spawned.
    assert!(frame.regions.iter().any(|r| r.id == RegionId::ManagerSpawn("drunk-kent".into())));
    assert!(frame.regions.iter().all(|r| r.id != RegionId::ManagerSpawn("broken-pack".into())));
    // Disabled ids and failures are reported in the manager.
    let joined = texts(&frame).join(" | ");
    assert!(joined.contains("old-pack"), "disabled packs listed: {joined}");
    assert!(joined.contains("Ошибки внешних паков"), "{joined}");
    assert!(joined.contains("invalid API version 2.0"), "{joined}");
}

// --- Toasts, scale, timers ----------------------------------------------------------------------

#[test]
fn toast_fades_after_its_duration() {
    let mut ui = Ui::new();
    ui.toast("Привет");
    let w = engine();
    let env = default_env();
    let d = data(&w, &env);
    let frame = ui.build(&d);
    assert!(has_text(&frame, "Привет"));
    ui.tick(1.0);
    assert!(ui.toast.is_some());
    ui.tick(10.0);
    assert!(ui.toast.is_none());
    assert!(!has_text(&ui.build(&d), "Привет"));
}

#[test]
fn ui_scale_follows_dpi_level_and_grows_regions() {
    // 150% scaling → dpi level 2; character_scale 1.0 keeps world scale at 2.0, UI level becomes 2.
    let mut settings = GameSettings::default();
    settings.character_scale = 1.0;
    let geo = geometry(settings.world_scale(GameSettings::dpi_level(1.5)));
    let mut w = GameWorld::new(builtin_registry().unwrap(), geo, settings, Some(3));
    let id = spawn(&mut w, 800.0);
    let env = default_env();
    let d = data(&w, &env);
    // DPI level 2 uses the UI density multiplier 2.5 (body text 25 px, titles 40 px).
    assert_eq!(d.ui_scale(), 2.5, "dpi level 2 density");
    let mut ui = Ui::new();
    ui.open_panel(&id);
    let frame = ui.build(&d);
    assert_eq!(frame.ui_scale, 2.5);
    let talk = region_rect(&frame, &RegionId::PanelTalk);
    // Button height is 22 base px × 2.5 = 55 world px.
    assert!(talk.h > 50.0 && talk.h < 60.0, "button scaled by UI density: {talk:?}");
    // Text uses the same scaled font size: title 16 base × 2.5 = 40 px, body 10 × 2.5 = 25 px.
    let title = frame.draw.texts.iter().find(|t| t.text == "Кент").expect("title");
    assert!((title.size - 40.0).abs() < 0.01, "title font 16 base × 2.5 = {}", title.size);
    let body = frame.draw.texts.iter().find(|t| t.text == "Погладить").expect("body label");
    assert!((body.size - 25.0).abs() < 0.01, "body font 10 base × 2.5 = {}", body.size);

    // At 100% DPI the UI density is 1.5: body 15 px, title 24 px — comfortably readable.
    let mut settings1 = GameSettings::default();
    settings1.character_scale = 3.0;
    let geo1 = geometry(settings1.world_scale(1.0));
    let mut w1 = GameWorld::new(builtin_registry().unwrap(), geo1, settings1, Some(3));
    let id1 = spawn(&mut w1, 800.0);
    let d1 = data(&w1, &env);
    assert_eq!(d1.ui_scale(), 1.5);
    ui.open_panel(&id1);
    let frame1 = ui.build(&d1);
    let title1 = frame1.draw.texts.iter().find(|t| t.text == "Кент").expect("title");
    assert!((title1.size - 24.0).abs() < 0.01, "title 16 × 1.5 = {}", title1.size);
    let body1 = frame1.draw.texts.iter().find(|t| t.text == "Погладить").expect("label");
    assert!((body1.size - 15.0).abs() < 0.01, "body 10 × 1.5 = {}", body1.size);
}

#[test]
fn interface_scale_setting_resizes_panels_menus_settings_and_text() {
    let mut small = GameSettings::default();
    small.character_scale = 3.0;
    small.ui_scale = 1.0;
    let geo = geometry(small.world_scale(1.0));
    let env = default_env();
    let mut w1 = GameWorld::new(builtin_registry().unwrap(), geo.clone(), small, Some(3));
    let id1 = spawn(&mut w1, 800.0);
    let d1 = data(&w1, &env);
    let mut big = GameSettings::default();
    big.character_scale = 3.0;
    big.ui_scale = 2.0;
    let mut w2 = GameWorld::new(builtin_registry().unwrap(), geo, big, Some(3));
    let id2 = spawn(&mut w2, 800.0);
    let d2 = data(&w2, &env);
    assert!((d2.ui_scale() - 2.0 * d1.ui_scale()).abs() < 1e-3, "2x interface scale doubles the UI factor");

    // Character panel buttons and text.
    let mut a = Ui::new();
    a.open_panel(&id1);
    let mut b = Ui::new();
    b.open_panel(&id2);
    let fa = a.build(&d1);
    let fb = b.build(&d2);
    let ba = region_rect(&fa, &RegionId::PanelTalk);
    let bb = region_rect(&fb, &RegionId::PanelTalk);
    assert!((bb.h / ba.h - 2.0).abs() < 0.01, "panel button doubles: {} -> {}", ba.h, bb.h);
    let ta = fa.draw.texts.iter().find(|t| t.text == "Погладить").unwrap();
    let tb = fb.draw.texts.iter().find(|t| t.text == "Погладить").unwrap();
    assert!((tb.size / ta.size - 2.0).abs() < 0.01, "UI font doubles: {} -> {}", ta.size, tb.size);

    // Context menu window.
    let mut a = Ui::new();
    a.open_context_menu(&id1, Vec2::new(800.0, 900.0));
    let mut b = Ui::new();
    b.open_context_menu(&id2, Vec2::new(800.0, 900.0));
    let fa = a.build(&d1);
    let fb = b.build(&d2);
    let ma = *fa.blocks.first().expect("menu block");
    let mb = *fb.blocks.first().expect("menu block");
    assert!(
        (mb.w / ma.w - 2.0).abs() < 0.03 && (mb.h / ma.h - 2.0).abs() < 0.02,
        "menu doubles: {ma:?} -> {mb:?}"
    );

    // Settings window (clamped to the desktop at large scales) and its title font.
    let mut a = Ui::new();
    a.open_settings(SettingsTab::Main);
    let mut b = Ui::new();
    b.open_settings(SettingsTab::Main);
    let fa = a.build(&d1);
    let fb = b.build(&d2);
    let sa = *fa.blocks.first().expect("settings block");
    let sb = *fb.blocks.first().expect("settings block");
    assert!((sb.w / sa.w - 2.0).abs() < 0.02, "settings window doubles in width: {} -> {}", sa.w, sb.w);
    assert!(sb.h > sa.h && sb.bottom() <= d2.geometry.bounds().bottom(), "settings stays on screen: {sb:?}");
    let ta = fa.draw.texts.iter().find(|t| t.text == "Настройки").unwrap();
    let tb = fb.draw.texts.iter().find(|t| t.text == "Настройки").unwrap();
    assert!((tb.size / ta.size - 2.0).abs() < 0.01, "title font doubles: {} -> {}", ta.size, tb.size);

    // Toast text scales as well.
    let mut a = Ui::new();
    a.toast("Проверка");
    let mut b = Ui::new();
    b.toast("Проверка");
    let fa = a.build(&d1);
    let fb = b.build(&d2);
    let ta = fa.draw.texts.iter().find(|t| t.text == "Проверка").unwrap();
    let tb = fb.draw.texts.iter().find(|t| t.text == "Проверка").unwrap();
    assert!((tb.size / ta.size - 2.0).abs() < 0.01, "toast font doubles: {} -> {}", ta.size, tb.size);
}

#[test]
fn context_menu_opens_beside_the_character_not_over_it() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 800.0);
    w.run_for(0.05);
    let d = data(&w, &env);
    let ch = d.character(&id).cloned().unwrap();
    let geo = &d.geometry;
    // World rect of the character sprite.
    let sprite = Rect::new(
        ch.x - geo.px(ch.sprite_w) * 0.5,
        ch.y - geo.px(ch.sprite_h),
        geo.px(ch.sprite_w),
        geo.px(ch.sprite_h),
    );
    let mut ui = Ui::new();
    // Right click on the character's chest (cursor position on the character).
    ui.right_click(Vec2::new(ch.x, ch.y - geo.px(ch.sprite_h) * 0.5), Some(id.clone()), &d);
    let frame = ui.build(&d);
    assert_eq!(frame.blocks.len(), 1, "only the menu blocks the pointer");
    let menu = frame.blocks[0];
    assert!(!menu.intersects(&sprite), "menu {menu:?} must not overlap character {sprite:?}");
    assert!(menu.x >= sprite.right() || menu.right() <= sprite.x, "menu is beside the character");
    // Menu stays fully inside the desktop.
    assert!(menu.x >= 0.0 && menu.y >= 0.0 && menu.right() <= 1920.0 && menu.bottom() <= 1040.0);

    // Near the right screen edge the menu flips to the left side and still avoids the character.
    let mut w2 = engine();
    let id2 = spawn(&mut w2, 1880.0);
    w2.run_for(0.05);
    let d2 = data(&w2, &env);
    let ch2 = d2.character(&id2).cloned().unwrap();
    let sprite2 = Rect::new(
        ch2.x - geo.px(ch2.sprite_w) * 0.5,
        ch2.y - geo.px(ch2.sprite_h),
        geo.px(ch2.sprite_w),
        geo.px(ch2.sprite_h),
    );
    let mut ui2 = Ui::new();
    ui2.right_click(Vec2::new(ch2.x, ch2.y - 20.0), Some(id2.clone()), &d2);
    let frame2 = ui2.build(&d2);
    let menu2 = frame2.blocks[0];
    assert!(!menu2.intersects(&sprite2), "flipped menu {menu2:?} must not overlap {sprite2:?}");
    assert!(menu2.x >= 0.0 && menu2.right() <= 1920.0);
}

#[test]
fn hover_tooltip_is_placed_above_the_character_and_toast_at_the_top() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 800.0);
    w.run_for(0.05);
    let entity = util::character_by_instance(&w.world, &id).unwrap();
    let pos = w.world.get::<desktop_kents_core::components::Position>(entity).unwrap().0;
    // Hover the character so UiData carries hover info and the hint is shown.
    w.pointer_move(Vec2::new(pos.x, pos.y - 30.0));
    let d = data(&w, &env);
    assert!(matches!(d.hover, Some(desktop_kents_ui::HoverInfo::Character { .. })));
    let mut ui = Ui::new();
    let frame = ui.build(&d);
    let hint = frame
        .draw
        .texts
        .iter()
        .find(|t| t.text.contains("ЛКМ — открыть панель"))
        .expect("hover hint shown");
    let geo = &d.geometry;
    let head_top = pos.y - geo.px(44.0); // Kent's sprite is 44×44 world units now
    assert!(
        hint.y + 20.0 <= head_top + 1.0,
        "hint text at y={} is above the character head at {head_top}",
        hint.y
    );
    // With the panel open the hint is suppressed entirely.
    ui.open_panel(&id);
    let frame = ui.build(&d);
    assert!(frame.draw.texts.iter().all(|t| !t.text.contains("ЛКМ — открыть панель")));

    // Toasts are drawn at the top of the desktop, never on the floor where the character walks.
    ui.close_popups();
    ui.character_panel = None;
    ui.toast("Проверка уведомления");
    let frame = ui.build(&d);
    let toast = frame.draw.texts.iter().find(|t| t.text.contains("Проверка уведомления")).expect("toast text");
    assert!(toast.y < 80.0, "toast at the top of the screen: y={}", toast.y);
    let floor_area_top = d.geometry.bounds().bottom() - geo.px(140.0);
    assert!(toast.y + 30.0 < floor_area_top, "toast does not cover the floor area");
}

// --- Personality & Memory System UI -------------------------------------------------------------

#[test]
fn panel_shows_personality_block_and_hides_extras_when_clamped() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 800.0);
    // A few talks create memories and relationship; four beer gifts form the favorite drink.
    for _ in 0..5 {
        w.send(GameCommand::Talk { instance_id: id.clone() });
        w.run_for(0.2);
    }
    for _ in 0..4 {
        w.send(GameCommand::GiveDrink { instance_id: id.clone(), item_def: "beer".into() });
        w.run_for(0.2);
    }
    let d = data(&w, &env);
    let ch = d.character(&id).cloned().expect("character");
    assert!(ch.latest_memory.is_some());
    assert!(ch.favorite_drink.is_some(), "favorite drink habit formed");
    assert!(!ch.short_description.is_empty());
    let mut ui = Ui::new();
    ui.open_panel(&id);
    let frame = ui.build(&d);
    assert!(has_text(&frame, "Настроение:"));
    assert!(has_text(&frame, "Отношения:"));
    assert!(has_text(&frame, "Любимый напиток:"));
    assert!(has_text(&frame, "Помнит:"));
    let desc_prefix: String = ch.short_description.chars().take(12).collect();
    assert!(texts(&frame).iter().any(|t| t.contains(&desc_prefix)), "short description shown: {}", desc_prefix);
    let panel = *frame.blocks.first().unwrap();
    assert!(panel.y >= 0.0 && panel.bottom() <= 1040.0 && panel.x >= 0.0 && panel.right() <= 1920.0);

    // At 2x interface scale with the picker open the full block does not fit: extras are hidden
    // dynamically and the panel stays inside the screen.
    let mut s = d.settings.clone();
    s.ui_scale = 2.0;
    w.set_settings(s);
    let d_big = data(&w, &env);
    let ch_big = d_big.character(&id).cloned().unwrap();
    let m = Metrics::new(d_big.ui_scale());
    let full = panel::panel_extra_lines(&ch_big).len();
    let fit = panel::panel_extra_count_for(&ch_big, &d_big, m, 4);
    assert!(fit < full, "extras hidden when clamped: fit={fit}, full={full}");
    ui.drink_picker = Some(id.clone());
    // Position the character near the bottom so clamping matters.
    let frame_big = ui.build(&d_big);
    let panel_big = *frame_big.blocks.first().expect("panel");
    let bounds = d_big.geometry.bounds();
    assert!(
        panel_big.bottom() <= bounds.bottom() + 0.5 && panel_big.y >= bounds.y - 0.5,
        "clamped panel {panel_big:?} inside {bounds:?}"
    );
    // The core mood line still fits (at least one personality row) or the panel uses base height.
    assert!(panel::panel_height_with_extras(&ch_big, m, 4, fit) <= bounds.h);
}

#[test]
fn character_tab_shows_sections_selects_profile_and_confirms_reset() {
    let mut w = engine();
    let env = default_env();
    let id = spawn(&mut w, 700.0);
    for _ in 0..4 {
        w.send(GameCommand::Talk { instance_id: id.clone() });
        w.run_for(0.2);
    }
    let d = data(&w, &env);
    let mut ui = Ui::new();
    ui.open_settings(SettingsTab::Character);
    assert_eq!(ui.settings.as_ref().unwrap().tab, SettingsTab::Character);
    let frame = ui.build(&d);
    for header in ["Личность", "Настроение", "Отношения", "Привычки", "Память", "Общительность", "Сбросить историю"] {
        assert!(has_text(&frame, header), "character tab missing {header}");
    }
    let chip = region_rect(&frame, &RegionId::ProfileSelect(id.clone()));
    let reset = region_rect(&frame, &RegionId::ProfileReset);
    let bounds = d.geometry.bounds();
    for r in [chip, reset] {
        assert!(r.x >= bounds.x && r.y >= bounds.y && r.right() <= bounds.right() && r.bottom() <= bounds.bottom());
    }
    // First click arms the confirmation, does not emit a command yet.
    click(&mut ui, &d, &RegionId::ProfileReset);
    assert!(ui.settings.as_ref().unwrap().reset_confirm);
    assert!(ui.take_actions().is_empty());
    let frame_confirm = ui.build(&d);
    assert!(has_text(&frame_confirm, "Подтвердить сброс истории"));
    // Second click emits the reset command (explicit user action).
    click(&mut ui, &d, &RegionId::ProfileReset);
    assert!(!ui.settings.as_ref().unwrap().reset_confirm);
    let cmds = action_commands(&ui.take_actions());
    assert_eq!(cmds, vec![GameCommand::ResetCharacterHistory { instance_id: id.clone() }]);

    // Switching characters via chips targets the selected character on reset.
    let id2 = spawn(&mut w, 1100.0);
    let d2 = data(&w, &env);
    let frame2 = ui.build(&d2);
    region_rect(&frame2, &RegionId::ProfileSelect(id2.clone()));
    click(&mut ui, &d2, &RegionId::ProfileSelect(id2.clone()));
    assert_eq!(ui.settings.as_ref().unwrap().profile_selected.as_deref(), Some(id2.as_str()));
    click(&mut ui, &d2, &RegionId::ProfileReset);
    click(&mut ui, &d2, &RegionId::ProfileReset);
    let cmds = action_commands(&ui.take_actions());
    assert_eq!(cmds, vec![GameCommand::ResetCharacterHistory { instance_id: id2 }]);
}

#[test]
fn character_tab_stays_usable_at_2x_interface_scale() {
    let mut settings = GameSettings::default();
    settings.character_scale = 3.0;
    settings.ui_scale = 2.0;
    let geo = geometry(settings.world_scale(1.0));
    let mut w = GameWorld::new(builtin_registry().unwrap(), geo, settings, Some(3));
    let id = spawn(&mut w, 900.0);
    let env = default_env();
    let d = data(&w, &env);
    assert!(d.ui_scale() >= 2.99 && d.ui_scale() <= 3.01);
    let mut ui = Ui::new();
    ui.open_settings(SettingsTab::Character);
    let frame = ui.build(&d);
    assert!(has_text(&frame, "Сбросить историю"));
    for header in ["Личность", "Настроение", "Отношения", "Привычки", "Память"] {
        let shown = frame
            .draw
            .texts
            .iter()
            .find(|t| t.text == header)
            .unwrap_or_else(|| panic!("compact 2x character tab missing header {header}"));
        let reset_top = region_rect(&frame, &RegionId::ProfileReset).y;
        assert!(shown.y < reset_top, "header {header} must sit above the reset button");
    }
    let reset = region_rect(&frame, &RegionId::ProfileReset);
    let chip = region_rect(&frame, &RegionId::ProfileSelect(id));
    let bounds = d.geometry.bounds();
    for r in [reset, chip] {
        assert!(r.x >= bounds.x && r.y >= bounds.y && r.right() <= bounds.right() && r.bottom() <= bounds.bottom());
    }
    assert!(frame.blocks_point(reset.center()));
}

// --- Environment Awareness settings tab ---------------------------------------------------------

fn sample_env_snapshot(ts: u64) -> desktop_kents_core::EnvironmentSnapshot {
    use desktop_kents_core::{EnvironmentSnapshot, WindowInfo, WindowRect};
    let code = WindowInfo {
        hwnd: 100,
        pid: 4242,
        process_name: "Code.exe".into(),
        display_name: "Code".into(),
        executable_path: None,
        title: "main.rs - Visual Studio Code".into(),
        rect: WindowRect::new(500, 200, 900, 600),
        visible: true,
        minimized: false,
        maximized: false,
        fullscreen: false,
        active: true,
        system_window: false,
    };
    EnvironmentSnapshot::from_windows(vec![code], Some(100), 0.0, ts)
}

#[test]
fn environment_tab_toggles_privacy_thresholds_categories_and_apps() {
    use desktop_kents_core::environment::{
        ApplicationCategory, EnvironmentDialogueFrequency, EnvironmentSettings,
    };
    let mut w = engine();
    let env = default_env();
    let _id = spawn(&mut w, 300.0);
    w.submit_environment_snapshot(sample_env_snapshot(1000));
    w.run_for(0.1);
    let d = data(&w, &env);
    assert_eq!(
        d.environment.active_application.as_ref().map(|a| a.process_name.as_str()),
        Some("Code.exe")
    );
    assert_eq!(d.environment.context_kind, desktop_kents_core::EnvironmentContextKind::Development);

    let mut ui = Ui::new();
    ui.open_settings(SettingsTab::Environment);
    let frame = ui.build(&d);
    for label in [
        "Включить восприятие",
        "Режим приватности",
        "Активное окно",
        "Открытые приложения",
        "Активность пользователя",
        "Контекстные реплики",
        "Взаимодействие с окнами",
        "Защита полноэкранного режима",
        "OCR (не подключён)",
        "Computer Vision (не подключён)",
        "Частота контекстных реплик",
        "Порог бездействия",
        "Порог отсутствия",
        "Долгая работа (порог)",
    ] {
        assert!(has_text(&frame, label), "environment tab missing label {label}");
    }
    let bounds = d.geometry.bounds();
    for kind in [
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
    ] {
        let r = region_rect(&frame, &RegionId::EnvToggle(kind));
        assert!(r.x >= bounds.x && r.right() <= bounds.right() && r.bottom() <= bounds.bottom(), "{kind:?} at {r:?}");
    }
    for freq in EnvironmentDialogueFrequency::ALL {
        region_rect(&frame, &RegionId::EnvDialogueFrequency(freq));
    }
    for region in [
        RegionId::EnvIdleDown,
        RegionId::EnvIdleUp,
        RegionId::EnvAwayDown,
        RegionId::EnvAwayUp,
        RegionId::EnvLongDown,
        RegionId::EnvLongUp,
        RegionId::EnvPage(1),
    ] {
        let r = region_rect(&frame, &region);
        assert!(r.bottom() <= bounds.bottom());
    }

    let apply = |w: &mut GameWorld, ui: &mut Ui| -> EnvironmentSettings {
        let actions = ui.take_actions();
        match actions.as_slice() {
            [UiAction::SettingsChanged(s)] => {
                w.set_settings(s.clone());
                data(w, &env).settings.environment
            }
            other => panic!("expected SettingsChanged, got {other:?}"),
        }
    };

    // Privacy Mode toggle → setting changed, collection stopped after the next step.
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvToggle(EnvToggleKind::PrivacyMode));
    let e = apply(&mut w, &mut ui);
    assert!(e.privacy_mode);
    w.run_for(0.05);
    let d = data(&w, &env);
    assert!(d.environment.privacy_mode && !d.environment.enabled);
    assert!(d.environment.open_applications.is_empty());
    // Toggle it back off and feed a fresh snapshot.
    click(&mut ui, &d, &RegionId::EnvToggle(EnvToggleKind::PrivacyMode));
    let e = apply(&mut w, &mut ui);
    assert!(!e.privacy_mode);
    w.submit_environment_snapshot(sample_env_snapshot(2000));
    w.run_for(0.05);
    let d = data(&w, &env);
    assert!(d.environment.active_application.is_some());

    // Context dialogue frequency.
    click(&mut ui, &d, &RegionId::EnvDialogueFrequency(EnvironmentDialogueFrequency::Off));
    let e = apply(&mut w, &mut ui);
    assert_eq!(e.dialogue_frequency, EnvironmentDialogueFrequency::Off);
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvDialogueFrequency(EnvironmentDialogueFrequency::Often));
    let e = apply(&mut w, &mut ui);
    assert_eq!(e.dialogue_frequency, EnvironmentDialogueFrequency::Often);

    // Threshold adjusters (sanitised ranges).
    let d = data(&w, &env);
    let idle0 = d.settings.environment.idle_threshold_secs;
    click(&mut ui, &d, &RegionId::EnvIdleUp);
    let e = apply(&mut w, &mut ui);
    assert_eq!(e.idle_threshold_secs, idle0 + 30);
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvIdleDown);
    let e = apply(&mut w, &mut ui);
    assert_eq!(e.idle_threshold_secs, idle0);
    let d = data(&w, &env);
    let away0 = d.settings.environment.away_threshold_secs;
    click(&mut ui, &d, &RegionId::EnvAwayUp);
    let e = apply(&mut w, &mut ui);
    assert_eq!(e.away_threshold_secs, away0 + 60);
    let d = data(&w, &env);
    let long0 = d.settings.environment.long_activity_threshold_minutes;
    click(&mut ui, &d, &RegionId::EnvAwayUp);
    let _ = apply(&mut w, &mut ui);
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvLongDown);
    let e = apply(&mut w, &mut ui);
    assert_eq!(e.long_activity_threshold_minutes, long0 - 15);

    // Other toggles persist.
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvToggle(EnvToggleKind::TrackOpenApplications));
    let e = apply(&mut w, &mut ui);
    assert!(!e.track_open_applications);
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvToggle(EnvToggleKind::WindowInteraction));
    let e = apply(&mut w, &mut ui);
    assert!(!e.window_interaction);
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvToggle(EnvToggleKind::FullscreenProtection));
    let e = apply(&mut w, &mut ui);
    assert!(!e.fullscreen_protection);
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvToggle(EnvToggleKind::Ocr));
    let e = apply(&mut w, &mut ui);
    assert!(e.ocr_enabled, "OCR flag is user-controlled (module not built in)");
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvToggle(EnvToggleKind::ComputerVision));
    let e = apply(&mut w, &mut ui);
    assert!(e.computer_vision_enabled);
    // Restore for the apps page.
    for kind in [EnvToggleKind::TrackOpenApplications, EnvToggleKind::WindowInteraction, EnvToggleKind::FullscreenProtection] {
        let d = data(&w, &env);
        click(&mut ui, &d, &RegionId::EnvToggle(kind));
        let _ = apply(&mut w, &mut ui);
    }

    // Applications page: categories + current app management.
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvPage(1));
    let d = data(&w, &env);
    let frame1 = ui.build(&d);
    assert!(has_text(&frame1, "Категории приложений"));
    assert!(has_text(&frame1, "Code  (Code.exe)"), "active app listed");
    for cat in ApplicationCategory::ALL {
        region_rect(&frame1, &RegionId::EnvCategory(cat));
    }
    for region in [
        RegionId::EnvIgnoreApp("Code.exe".into()),
        RegionId::EnvCycleAppCategory("Code.exe".into()),
        RegionId::EnvToggleAppInteraction("Code.exe".into()),
    ] {
        region_rect(&frame1, &region);
    }
    // Toggle a category off.
    click(&mut ui, &d, &RegionId::EnvCategory(ApplicationCategory::Gaming));
    let e = apply(&mut w, &mut ui);
    assert!(!e.is_category_enabled(ApplicationCategory::Gaming));
    // Cycle category override: None → Development → Browser.
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvCycleAppCategory("Code.exe".into()));
    let e = apply(&mut w, &mut ui);
    assert_eq!(e.classify("Code.exe", None), ApplicationCategory::Development);
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvCycleAppCategory("Code.exe".into()));
    let e = apply(&mut w, &mut ui);
    assert_eq!(e.classify("Code.exe", None), ApplicationCategory::Browser, "user override");
    // Interaction permission toggle.
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvToggleAppInteraction("Code.exe".into()));
    let e = apply(&mut w, &mut ui);
    assert!(!e.interaction_allowed("Code.exe"));
    // Ignore app (added to the exclusion list; the rule stays visible in settings).
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvIgnoreApp("Code.exe".into()));
    let e = apply(&mut w, &mut ui);
    assert!(e.is_ignored("Code.exe"));
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvPage(0));
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvToggle(EnvToggleKind::PrivacyMode));
    let e = apply(&mut w, &mut ui);
    assert!(e.privacy_mode);
    // Privacy toast is announced.
    assert!(ui.toast.as_ref().is_some_and(|t| t.text.contains("приватности")));
}

#[test]
fn environment_tab_stays_usable_at_2x_interface_scale() {
    let mut settings = GameSettings::default();
    settings.character_scale = 3.0;
    settings.ui_scale = 2.0;
    let geo = geometry(settings.world_scale(1.0));
    let mut w = GameWorld::new(builtin_registry().unwrap(), geo, settings, Some(3));
    let _id = spawn(&mut w, 900.0);
    let env = default_env();
    let d = data(&w, &env);
    let mut ui = Ui::new();
    ui.open_settings(SettingsTab::Environment);
    let frame = ui.build(&d);
    assert!(has_text(&frame, "Включить восприятие"));
    assert!(has_text(&frame, "Режим приватности"));
    let bounds = d.geometry.bounds();
    for region in [
        RegionId::EnvToggle(EnvToggleKind::Enable),
        RegionId::EnvToggle(EnvToggleKind::PrivacyMode),
        RegionId::EnvToggle(EnvToggleKind::TrackActiveWindow),
        RegionId::EnvToggle(EnvToggleKind::ContextDialogue),
        RegionId::EnvPage(1),
        RegionId::EnvLongUp,
    ] {
        let r = region_rect(&frame, &region);
        assert!(
            r.x >= bounds.x && r.y >= bounds.y && r.right() <= bounds.right() && r.bottom() <= bounds.bottom(),
            "compact 2x environment control {region:?} at {r:?} inside screen"
        );
    }
    let d = data(&w, &env);
    click(&mut ui, &d, &RegionId::EnvPage(1));
    let frame1 = ui.build(&d);
    assert!(has_text(&frame1, "Категории приложений"));
    region_rect(&frame1, &RegionId::EnvPage(0));
    region_rect(&frame1, &RegionId::EnvCategory(desktop_kents_core::ApplicationCategory::Development));
}
