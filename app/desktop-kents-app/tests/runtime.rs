//! Integration tests of the application runtime (`AppState`) driven with the mock platform:
//! boot, persistence, crash recovery, UI input routing, settings, autostart and external packs.

use desktop_kents_app::runtime::{now_unix, AppConfig, AppState};
use desktop_kents_core::components::{CharacterHidden, CharacterIdentity, Position};
use desktop_kents_core::geometry::Vec2;
use desktop_kents_engine::util;
use desktop_kents_platform::mock::MockPlatform;
use desktop_kents_platform::DesktopPlatform;
use desktop_kents_storage::config::{load_plugins_config, load_settings_file, PluginsConfig, StoragePaths};
use desktop_kents_storage::Storage;
use desktop_kents_ui::{RegionId, SettingsTab, UiCapture};
use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;

fn config(data_dir: &Path) -> AppConfig {
    AppConfig {
        data_dir: Some(data_dir.to_path_buf()),
        plugins_dir: Some(data_dir.join("plugins")),
        seed: Some(42),
        enable_audio: false,
        spawn_x: None,
        ..Default::default()
    }
}

fn boot(data_dir: &Path) -> (AppState, MockPlatform) {
    let platform = MockPlatform::default();
    let state = AppState::boot(config(data_dir), &platform);
    (state, platform)
}

/// Simulates a left click (press, then release on the next input poll) at `pos`.
fn click_at(state: &mut AppState, platform: &dyn DesktopPlatform, pos: Vec2) {
    state.process_input(Some(pos), true, false, false, 0.0, platform);
    state.process_input(Some(pos), false, true, false, 0.0, platform);
}

/// Clicks the centre of the currently visible region `id`.
fn click_region(state: &mut AppState, platform: &dyn DesktopPlatform, id: &RegionId) {
    let data = state.data();
    let frame = state.ui.build(&data);
    let region = frame
        .regions
        .iter()
        .find(|r| &r.id == id && r.enabled)
        .unwrap_or_else(|| panic!("region {id:?} is not clickable"));
    click_at(state, platform, region.rect.center());
}

// --- Boot ----------------------------------------------------------------------------------------

#[test]
fn first_boot_creates_persistent_files_and_spawns_kent_after_first_step() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    let (mut state, platform) = boot(data_dir);

    assert!(state.storage.is_some(), "database opened");
    let session = state.session.as_ref().expect("session started");
    assert!(!session.crashed_last_session, "fresh session is not a crash recovery");
    assert!(!state.recovered_from_crash);
    assert!(!state.loaded_from_save);
    assert_eq!(state.settings.character_scale, 3.0, "default scale for 100% DPI (bigger companion)");
    assert_eq!(state.settings.schema_version, desktop_kents_core::settings::SETTINGS_SCHEMA_VERSION);

    // Files exist: SQLite database, settings.json, plugins.json.
    let paths = StoragePaths::new(data_dir);
    assert!(paths.db_path().exists());
    assert!(paths.settings_file().exists());
    assert!(paths.plugins_file().exists());
    let file_settings = load_settings_file(&paths.settings_file()).unwrap().expect("settings.json written");
    assert_eq!(file_settings, state.settings);
    assert_eq!(state.env.packs.len(), 1);
    assert_eq!(state.env.packs[0].id, "drunk-kent");
    assert!(state.env.packs[0].builtin && state.env.packs[0].loaded);

    // The spawn command is queued and executed by the first simulation step.
    state.engine.advance(0.05);
    state.engine.run_for(0.1);
    let ids = state.character_ids();
    assert_eq!(ids.len(), 1, "default Kent spawned");
    let entity = util::character_by_instance(&state.engine.world, &ids[0]).unwrap();
    assert_eq!(state.engine.world.get::<CharacterIdentity>(entity).unwrap().name, "Кент");
    // The greeting phrase was logged into the event history pipeline.
    state.engine.run_for(0.1);
    state.flush_events();
    assert!(state.storage.as_ref().unwrap().event_count().unwrap() >= 1);
    assert_eq!(state.audio.cue_count(), 3, "gulp/clink/trash cues registered");
    assert!(state.audio.has_cue("gulp"));
    // Mock autostart was already false and settings default is false → no write.
    assert_eq!(platform.autostart_writes.load(Ordering::Relaxed), 0);
}

#[test]
fn boot_loads_monitor_geometry_and_default_scale_from_dpi() {
    let dir = tempfile::tempdir().unwrap();
    let mut platform = MockPlatform::default();
    // 150% primary monitor + a left monitor with negative coordinates.
    platform.monitors = vec![
        desktop_kents_platform::MonitorInfo {
            name: "left".into(),
            work_area: desktop_kents_core::WorkArea::new(-1920.0, 0.0, 1920.0, 1040.0),
            scale_factor: 1.0,
            primary: false,
        },
        desktop_kents_platform::MonitorInfo {
            name: "primary".into(),
            work_area: desktop_kents_core::WorkArea::new(0.0, 0.0, 2560.0, 1400.0),
            scale_factor: 1.5,
            primary: true,
        },
    ];
    let state = AppState::boot(config(dir.path()), &platform);
    // DPI level 2 (1.5 rounds to 2) → default scale 2.0, world scale = 2.0 * 2 = 4.0.
    assert_eq!(state.settings.character_scale, 2.0);
    let geo = state.engine.geometry();
    assert_eq!(geo.world_scale, 4.0);
    assert_eq!(geo.bounds().x, -1920.0);
    assert_eq!(geo.bounds().right(), 2560.0);
    assert_eq!(geo.monitors().len(), 2);
}

// --- Shutdown and crash recovery -------------------------------------------------------------------

#[test]
fn clean_shutdown_saves_world_and_marks_session_and_next_boot_restores_it() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    let (mut state, _platform) = boot(data_dir);
    state.engine.run_for(0.2);
    let id = state.character_ids()[0].clone();
    // Give a vodka and let the whole drink flow finish.
    state.engine.send(desktop_kents_core::GameCommand::GiveDrink {
        instance_id: id.clone(),
        item_def: "vodka".into(),
    });
    state.engine.run_for(20.0);
    let total_before = state
        .data()
        .character(&id)
        .map(|c| c.total_drinks)
        .unwrap_or(0);
    assert!(total_before >= 1, "the drink was consumed: {total_before}");
    let world_time_before = state.engine.world_time();
    let position_before = {
        let entity = util::character_by_instance(&state.engine.world, &id).unwrap();
        state.engine.world.get::<Position>(entity).unwrap().0
    };
    state.shutdown();
    // Idempotent.
    state.shutdown();

    // Session was closed cleanly.
    let st = Storage::open(&StoragePaths::new(data_dir).db_path()).unwrap();
    let info = st.session_info().unwrap().unwrap();
    assert!(info.3, "clean_shutdown flag set");
    assert!(st.event_count().unwrap() > 0, "events were persisted");
    let events = st.load_events(1000).unwrap();
    assert!(events.iter().any(|e| e.kind == "drink_consumed"), "drink event in history");
    drop(st);

    // Second boot restores the saved world without crash recovery.
    let (mut state2, _p2) = boot(data_dir);
    assert!(state2.recovered_from_crash == false);
    assert!(state2.loaded_from_save);
    assert_eq!(state2.character_ids(), vec![id.clone()]);
    assert!((state2.engine.world_time() - world_time_before).abs() < 0.05);
    let info = state2.data();
    let ch = info.character(&id).expect("character restored");
    assert_eq!(ch.total_drinks, total_before);
    let entity = util::character_by_instance(&state2.engine.world, &id).unwrap();
    let pos = state2.engine.world.get::<Position>(entity).unwrap().0;
    assert!((pos.x - position_before.x).abs() < 0.01);
    // Still exactly one character: no duplicate default Kent was spawned.
    state2.engine.run_for(0.2);
    assert_eq!(state2.character_ids(), vec![id]);
}

#[test]
fn crash_after_autosave_is_detected_and_recovers_snapshot_and_history() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    let (mut state, _platform) = boot(data_dir);
    state.engine.run_for(0.3);
    let id = state.character_ids()[0].clone();
    state.engine.send(desktop_kents_core::GameCommand::Talk {
        instance_id: id.clone(),
    });
    state.engine.run_for(0.5);
    state.autosave();
    state.flush_events();
    let count_at_crash = state.storage.as_ref().unwrap().event_count().unwrap();
    let time_at_crash = state.engine.world_time();
    assert!(count_at_crash > 0);

    // Simulate a crash: drop the state without calling shutdown().
    drop(state);
    // The session row still says "running + not clean" → next boot detects the crash.
    let (mut state2, _p2) = boot(data_dir);
    assert!(state2.recovered_from_crash, "previous unclean session detected");
    assert!(state2.session.as_ref().unwrap().crashed_last_session);
    assert!(state2.loaded_from_save, "autosave snapshot restored");
    assert_eq!(state2.character_ids(), vec![id]);
    assert!((state2.engine.world_time() - time_at_crash).abs() < 0.05);
    // History from before the crash is still in the database.
    let events = state2.storage.as_ref().unwrap().load_events(1000).unwrap();
    assert!(events.len() >= count_at_crash as usize);
    assert!(events.iter().any(|e| e.kind == "character_interacted" || e.kind == "character_spawned"));
    state2.shutdown();
}

#[test]
fn autosave_interval_and_ticks_write_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    state.engine.run_for(0.2);
    let st = state.storage.as_ref().unwrap();
    assert!(!st.has_world().unwrap(), "no snapshot before the first autosave");
    // Tick with small steps: nothing is written before the interval elapses.
    for _ in 0..10 {
        state.tick(1.0, &platform);
    }
    assert!(!state.storage.as_ref().unwrap().has_world().unwrap());
    for _ in 0..25 {
        state.tick(1.0, &platform);
    }
    assert!(state.storage.as_ref().unwrap().has_world().unwrap(), "autosave written after 30 s");
    let stored = state.storage.as_ref().unwrap().load_latest_world().unwrap().unwrap();
    assert_eq!(stored.kind, desktop_kents_storage::SaveKind::Autosave);
    state.shutdown();
}

#[test]
fn corrupt_config_and_database_files_are_quarantined_not_fatal() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    let paths = StoragePaths::new(data_dir);
    // Corrupt settings.json and a bogus database file.
    fs::write(paths.settings_file(), b"{ this is not json").unwrap();
    fs::write(paths.db_path(), b"not a sqlite database at all").unwrap();

    let (mut state, _platform) = boot(data_dir);
    assert!(state.storage.is_some(), "database recreated after quarantine");
    assert_eq!(state.settings.character_scale, 3.0, "defaults used");
    let quarantined_settings = fs::read_dir(data_dir)
        .unwrap()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().starts_with("settings.json.corrupt-"));
    assert!(quarantined_settings, "corrupt settings.json preserved under .corrupt-*");
    let quarantined_db = fs::read_dir(data_dir)
        .unwrap()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().starts_with("desktop-kents.sqlite3.corrupt-"));
    assert!(quarantined_db, "corrupt database preserved under .corrupt-*");
    assert!(state.storage.as_ref().unwrap().integrity_ok().unwrap());
    state.engine.run_for(0.1);
    state.shutdown();
}

#[test]
fn settings_are_imported_from_json_when_database_is_empty_and_future_db_is_not_touched() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    // Only settings.json exists (no DB yet): it must be imported and then persisted to SQLite.
    let imported = desktop_kents_core::GameSettings {
        break_frequency: desktop_kents_core::BreakFrequency::Often,
        eco_mode: true,
        character_scale: 3.0,
        ..Default::default()
    };
    desktop_kents_storage::config::save_settings_file(&StoragePaths::new(data_dir).settings_file(), &imported).unwrap();
    let (mut state, _p) = boot(data_dir);
    assert_eq!(state.settings.break_frequency, desktop_kents_core::BreakFrequency::Often);
    assert!(state.settings.eco_mode);
    assert_eq!(state.settings.character_scale, 3.0);
    let stored = state.storage.as_ref().unwrap().load_settings().unwrap().unwrap();
    assert_eq!(stored, state.settings);
    state.shutdown();

    // A database from a newer build is left untouched and the app still boots without persistence.
    let dir2 = tempfile::tempdir().unwrap();
    let data_dir2 = dir2.path();
    let db = StoragePaths::new(data_dir2).db_path();
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(desktop_kents_storage::MIGRATIONS[0].sql).unwrap();
        conn.pragma_update(None, "user_version", 99i64).unwrap();
    }
    let (mut state2, _p2) = boot(data_dir2);
    assert!(state2.storage.is_none(), "future database is not opened");
    let conn = rusqlite::Connection::open(&db).unwrap();
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(version, 99, "future database was left untouched");
    drop(conn);
    let quarantined = fs::read_dir(data_dir2)
        .unwrap()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().contains(".corrupt-"));
    assert!(!quarantined, "a newer database must not be quarantined");
    // The app still works in-memory only.
    state2.engine.run_for(0.2);
    assert_eq!(state2.character_ids().len(), 1);
    state2.shutdown();
    let _ = state;
}

// --- UI input routing -----------------------------------------------------------------------------

#[test]
fn panel_clicks_through_process_input_send_commands_and_settings_persist() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    state.engine.run_for(0.3);
    let id = state.character_ids()[0].clone();
    state.ui.open_panel(&id);

    // Click "Поговорить" through the real input path.
    click_region(&mut state, &platform, &RegionId::PanelTalk);
    state.engine.run_for(0.1);
    assert!(
        state.engine.log().entries.iter().any(|e| e.kind == "character_interacted"),
        "Talk command reached the engine"
    );

    // Open the drink picker and choose "Пиво".
    click_region(&mut state, &platform, &RegionId::PanelGiveDrink);
    assert_eq!(state.ui.drink_picker.as_deref(), Some(id.as_str()));
    click_region(
        &mut state,
        &platform,
        &RegionId::DrinkOption {
            instance_id: id.clone(),
            item_def: "beer".into(),
        },
    );
    state.engine.run_for(0.1);
    let brain = state.brain_of(&id).unwrap();
    assert!(
        brain.drink_queue.iter().any(|d| d == "beer") || brain.pending_drink.is_some(),
        "beer was queued"
    );

    // Open settings from the context menu ("Настроить") and toggle options.
    let ch = state.data().character(&id).cloned().unwrap();
    let char_pos = Vec2::new(ch.x - 6.0, ch.y - 24.0);
    // Right click on empty desktop first (not over UI) to make sure nothing breaks.
    state.process_input(Some(Vec2::new(400.0, 300.0)), false, false, true, 0.0, &platform);
    assert!(state.ui.context_menu.is_none());
    // Close the panel so the desktop point is free, then right-click on the character.
    click_region(&mut state, &platform, &RegionId::PanelClose);
    state.process_input(Some(char_pos), false, false, false, 0.0, &platform);
    state.process_input(Some(char_pos), false, false, true, 0.0, &platform);
    assert_eq!(
        state.ui.context_menu.as_ref().map(|m| m.instance_id.as_str()),
        Some(id.as_str()),
        "right click on the character opens the context menu"
    );
    click_region(
        &mut state,
        &platform,
        &RegionId::MenuAction {
            instance_id: id.clone(),
            action: desktop_kents_ui::MenuAction::Settings,
        },
    );
    assert!(state.ui.is_settings_open());

    // Eco mode on → persisted in SQLite and settings.json and applied to the engine.
    click_region(&mut state, &platform, &RegionId::ToggleEco);
    assert!(state.settings.eco_mode);
    assert!(state.engine.settings().eco_mode);
    assert!(load_settings_file(&StoragePaths::new(dir.path()).settings_file()).unwrap().unwrap().eco_mode);
    assert!(state.storage.as_ref().unwrap().load_settings().unwrap().unwrap().eco_mode);

    // Scale 3x → world scale follows.
    click_region(&mut state, &platform, &RegionId::Scale(3));
    assert_eq!(state.settings.character_scale, 3.0);
    assert_eq!(state.engine.geometry().world_scale, 3.0, "3.0 × DPI level 1");

    // Autostart toggle reaches the platform adapter and is stored.
    click_region(&mut state, &platform, &RegionId::ToggleAutostart);
    assert!(state.settings.launch_at_startup);
    assert!(platform.autostart.load(Ordering::Relaxed));
    assert_eq!(platform.autostart_writes.load(Ordering::Relaxed), 1);

    // Start a 25-minute timer for "Работа" (second label chip).
    click_region(&mut state, &platform, &RegionId::SettingsTab(desktop_kents_ui::SettingsTab::Timers));
    click_region(&mut state, &platform, &RegionId::TimerLabel(1));
    click_region(&mut state, &platform, &RegionId::TimerStart);
    state.engine.run_for(0.1);
    let timers = state.engine.timers();
    assert_eq!(timers.len(), 1);
    assert_eq!(timers[0].label, "Работа");
    assert!((timers[0].duration_secs - 25.0 * 60.0).abs() < 0.01);

    // Change sound volume via "-" and check audio volume follows.
    click_region(&mut state, &platform, &RegionId::SettingsTab(desktop_kents_ui::SettingsTab::Main));
    click_region(&mut state, &platform, &RegionId::VolumeDown);
    assert!((state.settings.sound_volume - 0.5).abs() < 1e-6);
    assert!((state.audio.volume - 0.5).abs() < 1e-6);

    state.shutdown();
    // Restart on the same "machine": the OS still has the autostart entry registered.
    let platform2 = MockPlatform::default();
    platform2.autostart.store(true, Ordering::Relaxed);
    let state2 = AppState::boot(config(dir.path()), &platform2);
    assert!(state2.loaded_from_save);
    assert!(state2.settings.eco_mode);
    assert_eq!(state2.settings.character_scale, 3.0);
    assert!(state2.settings.launch_at_startup);
    assert_eq!(state2.engine.settings().character_scale, 3.0);
    assert_eq!(state2.engine.timers().len(), 1, "timer restored from the exit save");
    assert!(platform2.autostart.load(Ordering::Relaxed), "autostart already enabled on boot");
    assert_eq!(platform2.autostart_writes.load(Ordering::Relaxed), 0, "no redundant write");
}

#[test]
fn left_click_on_character_opens_panel_and_context_menu_actions_work() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    state.engine.run_for(0.2);
    let id = state.character_ids()[0].clone();
    let ch = state.data().character(&id).cloned().unwrap();
    let click_pos = Vec2::new(ch.x, ch.y - 30.0);
    // Move the cursor over the character: hover is registered by the engine.
    state.process_input(Some(click_pos), false, false, false, 0.0, &platform);
    assert!(state.engine.is_hovering_interactive(), "character under the cursor");

    // Left click on the character opens the panel.
    click_at(&mut state, &platform, click_pos);
    assert_eq!(state.ui.character_panel.as_deref(), Some(id.as_str()));

    // Close it, then use the context menu "Переместить": click on the desktop moves the character.
    state.ui.close_popups();
    state.ui.character_panel = None;
    state.process_input(Some(click_pos), false, false, true, 0.0, &platform);
    assert!(state.ui.context_menu.is_some());
    click_region(
        &mut state,
        &platform,
        &RegionId::MenuAction {
            instance_id: id.clone(),
            action: desktop_kents_ui::MenuAction::Move,
        },
    );
    assert!(state.ui.move_mode_active());
    let target = Vec2::new(620.0, 400.0);
    // First press places the character (MoveCharacter command) and is consumed.
    state.process_input(Some(target), true, false, false, 0.0, &platform);
    state.process_input(Some(target), false, true, false, 0.0, &platform);
    assert!(!state.ui.move_mode_active());
    state.engine.run_for(0.1);
    let ch = state.data().character(&id).cloned().unwrap();
    assert!((ch.x - 620.0).abs() < 0.5, "character moved to x=620: {}", ch.x);
    assert!(state.engine.log().entries.iter().any(|e| e.kind == "character_teleported"));

    // Hide via the context menu: the character disappears from the scene, all_hidden is true.
    let entity = util::character_by_instance(&state.engine.world, &id).unwrap();
    let pos = state.engine.world.get::<Position>(entity).unwrap().0;
    state.process_input(Some(pos - Vec2::new(0.0, 20.0)), false, false, true, 0.0, &platform);
    click_region(
        &mut state,
        &platform,
        &RegionId::MenuAction {
            instance_id: id.clone(),
            action: desktop_kents_ui::MenuAction::Hide,
        },
    );
    assert!(state.engine.world.get::<CharacterHidden>(entity).is_some());
    assert!(state.all_hidden());
    state.engine.run_for(0.2);
    let scene = state.engine.build_scene();
    assert!(!scene.sprites.iter().any(|s| s.sheet.starts_with("drunk-kent:")));
    // Tray "Показать всех" brings the character back.
    assert!(!state.toggle_hide_all(), "now visible again");
    assert!(!state.all_hidden());
    assert!(state.engine.world.get::<CharacterHidden>(entity).is_none());

    // Pause / resume through the tray toggle.
    assert!(!state.engine.is_paused());
    assert!(state.toggle_pause());
    let t = state.engine.world_time();
    state.engine.advance(0.5);
    assert_eq!(state.engine.world_time(), t, "paused simulation does not advance");
    assert!(!state.toggle_pause());
    state.engine.advance(0.1);
    assert!(state.engine.world_time() > t);

    // Remove via the menu: character gone, panel closed.
    state.ui.open_panel(&id);
    state.ui.open_context_menu(&id, Vec2::new(300.0, 300.0));
    click_region(
        &mut state,
        &platform,
        &RegionId::MenuAction {
            instance_id: id.clone(),
            action: desktop_kents_ui::MenuAction::Remove,
        },
    );
    state.engine.run_for(0.1);
    assert!(state.character_ids().is_empty());
    state.ui.sync(&state.data());
    assert!(state.ui.character_panel.is_none());
    state.shutdown();
}

#[test]
fn mouse_wheel_scrolls_history_only_over_the_list_and_popups_capture_clicks() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    state.engine.run_for(0.2);
    let id = state.character_ids()[0].clone();
    for _ in 0..30 {
        state.engine.send(desktop_kents_core::GameCommand::Talk { instance_id: id.clone() });
        state.engine.run_for(1.0);
    }
    state.ui.open_settings(desktop_kents_ui::SettingsTab::History);
    let data = state.data();
    let m = desktop_kents_ui::Metrics::new(data.ui_scale());
    let list = desktop_kents_ui::settings::history_list_rect(&data, m);
    let center = list.center();
    // Wheel up over the list scrolls to older entries.
    state.process_input(Some(center), false, false, false, 3.0, &platform);
    assert!(state.ui.settings.as_ref().unwrap().history_scroll > 0);
    // Wheel over the window header (outside the list) does nothing.
    let scroll = state.ui.settings.as_ref().unwrap().history_scroll;
    state.process_input(Some(Vec2::new(center.x, 10.0)), false, false, false, 3.0, &platform);
    assert_eq!(state.ui.settings.as_ref().unwrap().history_scroll, scroll);

    // With the context menu open, a left click outside the menu only dismisses it and is not
    // passed to the engine.
    state.ui.open_context_menu(&id, Vec2::new(350.0, 300.0));
    assert!(state.ui.wants_global_pointer());
    let press = state.ui.pointer_down(Vec2::new(50.0, 500.0), &state.data());
    assert_eq!(press, UiCapture::Consumed);
    assert!(state.ui.context_menu.is_none());
    state.shutdown();
}

// --- External packs -------------------------------------------------------------------------------

fn write_external_pack(plugins_dir: &Path, dir_name: &str, id: &str) {
    // Build a valid pack from the built-in Kent data: rename pack + items and rewrite JSON files.
    let kent = desktop_kents_characters::kent_pack().unwrap();
    let mut manifest = kent.manifest.clone();
    manifest.id = id.to_string();
    manifest.name = format!("Пакет {id}");
    let mut definition = kent.definition.clone();
    definition.id = id.to_string();
    definition.name = format!("Друг ({id})");
    let prefix = format!("{}_", id.replace('-', "_"));
    for item in &mut definition.items {
        item.id = format!("{prefix}{}", item.id);
        if let Some(c) = &mut item.consumable {
            if let Some(w) = &mut c.waste_item {
                *w = format!("{prefix}{w}");
            }
        }
    }
    let dir = plugins_dir.join(dir_name);
    fs::create_dir_all(dir.join("config")).unwrap();
    fs::write(dir.join("manifest.json"), serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    let items = serde_json::json!({ "schema_version": 1, "items": definition.items });
    definition.items.clear();
    fs::write(dir.join("config/items.json"), serde_json::to_vec_pretty(&items).unwrap()).unwrap();
    fs::write(dir.join("character.json"), serde_json::to_vec_pretty(&definition).unwrap()).unwrap();
    for (path, bytes) in &kent.assets.files {
        if path.starts_with("sprites/") || path.starts_with("sounds/") {
            let target = dir.join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(target, bytes).unwrap();
        }
    }
}

#[test]
fn external_pack_is_loaded_listed_and_can_be_spawned_from_the_manager() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    write_external_pack(&data_dir.join("plugins"), "friend", "friend-pack");

    let (mut state, platform) = boot(data_dir);
    assert!(state.env.plugin_failures.is_empty(), "{:?}", state.env.plugin_failures);
    let pack = state.env.packs.iter().find(|p| p.id == "friend-pack").expect("external pack listed");
    assert!(!pack.builtin && pack.loaded && !pack.disabled);
    assert!(state.registry.pack("friend-pack").is_some());
    // Built-in and external drinks are both offered by the character pack registry.
    let drinks: Vec<String> = state.registry.drink_items().iter().map(|r| r.def.id.clone()).collect();
    assert!(drinks.contains(&"beer".to_string()));
    assert!(drinks.contains(&"friend_pack_beer".to_string()));

    state.engine.run_for(0.2);
    // Spawn the external character from the character manager tab.
    state.ui.open_settings(desktop_kents_ui::SettingsTab::Characters);
    click_region(&mut state, &platform, &RegionId::ManagerSpawn("friend-pack".into()));
    state.engine.run_for(0.2);
    assert_eq!(state.character_ids().len(), 2, "built-in Kent + external character");
    let chars = state.data().characters;
    assert!(chars.iter().any(|c| c.pack_id == "friend-pack" && c.name == "Друг (friend-pack)"));
    state.shutdown();

    // Disabling the pack in plugins.json skips it on the next boot.
    let mut cfg = load_plugins_config(&StoragePaths::new(data_dir).plugins_file()).unwrap();
    cfg.set_enabled("friend-pack", false);
    desktop_kents_storage::config::save_plugins_config(&StoragePaths::new(data_dir).plugins_file(), &cfg).unwrap();
    let (mut state2, _p) = boot(data_dir);
    assert!(state2.registry.pack("friend-pack").is_none());
    let listed = state2.env.packs.iter().find(|p| p.id == "friend-pack").expect("disabled pack listed");
    assert!(listed.disabled && !listed.loaded);
    assert_eq!(state2.env.disabled_packs, vec!["friend-pack".to_string()]);
    // The saved world referenced the external character; the pack is gone, so only Kent is restored.
    state2.engine.run_for(0.2);
    let data = state2.data();
    assert!(data.characters.iter().all(|c| c.pack_id != "friend-pack"));
    state2.shutdown();
}

#[test]
fn broken_external_pack_is_reported_in_manager_but_does_not_block_builtin() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    let bad = data_dir.join("plugins").join("bad-pack");
    fs::create_dir_all(&bad).unwrap();
    fs::write(
        bad.join("manifest.json"),
        br#"{"id":"bad-pack","name":"Bad","version":"1.0.0","api_version":"2.0"}"#,
    )
    .unwrap();
    let (mut state, _p) = boot(data_dir);
    assert_eq!(state.env.plugin_failures.len(), 1, "{:?}", state.env.plugin_failures);
    assert!(state.env.plugin_failures[0].contains("bad-pack"), "{:?}", state.env.plugin_failures);
    assert!(state.registry.pack("drunk-kent").is_some());
    let bad_info = state.env.packs.iter().find(|p| p.id == "bad-pack").expect("failed pack listed");
    assert!(!bad_info.loaded);
    state.engine.run_for(0.1);
    assert_eq!(state.character_ids().len(), 1, "built-in character spawned normally");
    state.shutdown();
}

#[test]
fn legacy_settings_schema_v1_are_migrated_to_larger_default_scale() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    // Only a legacy settings.json (schema v1, old default scale 2.0 at 100% DPI) exists.
    fs::write(
        StoragePaths::new(data_dir).settings_file(),
        br#"{"schema_version": 1, "character_scale": 2.0, "break_frequency": "often", "eco_mode": true}"#,
    )
    .unwrap();
    let (mut state, _p) = boot(data_dir);
    assert_eq!(state.settings.schema_version, desktop_kents_core::settings::SETTINGS_SCHEMA_VERSION);
    assert_eq!(state.settings.character_scale, 3.0, "old default scale migrated to the new default");
    assert_eq!(state.settings.break_frequency, desktop_kents_core::BreakFrequency::Often, "other values kept");
    assert!(state.settings.eco_mode);
    assert_eq!(state.engine.geometry().world_scale, 3.0);
    // The migrated settings were written back to both the database and settings.json.
    assert_eq!(state.storage.as_ref().unwrap().load_settings().unwrap().unwrap(), state.settings);
    let mirror = desktop_kents_storage::config::load_settings_file(&StoragePaths::new(data_dir).settings_file())
        .unwrap()
        .unwrap();
    assert_eq!(mirror, state.settings);
    state.shutdown();

    // A legacy settings.json with an explicitly chosen non-default scale keeps that scale.
    let dir2 = tempfile::tempdir().unwrap();
    let data_dir2 = dir2.path();
    fs::write(
        StoragePaths::new(data_dir2).settings_file(),
        br#"{"schema_version": 1, "character_scale": 1.0}"#,
    )
    .unwrap();
    let (mut state2, _p2) = boot(data_dir2);
    assert_eq!(state2.settings.character_scale, 1.0, "explicit 1x choice preserved");
    assert_eq!(state2.settings.schema_version, desktop_kents_core::settings::SETTINGS_SCHEMA_VERSION);
    assert_eq!(state2.settings.ui_scale, 1.0, "interface scale defaults to 1x");
    state2.shutdown();

    // The same migration applies to legacy settings stored in the SQLite database.
    let dir3 = tempfile::tempdir().unwrap();
    let data_dir3 = dir3.path();
    {
        let st = Storage::open(&StoragePaths::new(data_dir3).db_path()).unwrap();
        st.connection()
            .execute(
                "INSERT INTO settings (id, schema_version, json) VALUES (1, 1, ?1)",
                [r#"{"schema_version": 1, "character_scale": 2.0, "break_frequency": "rare"}"#],
            )
            .unwrap();
    }
    let (mut state3, _p3) = boot(data_dir3);
    assert_eq!(state3.settings.character_scale, 3.0, "legacy DB default scale migrated");
    assert_eq!(state3.settings.break_frequency, desktop_kents_core::BreakFrequency::Rare);
    assert_eq!(state3.settings.schema_version, desktop_kents_core::settings::SETTINGS_SCHEMA_VERSION);
    let stored = state3.storage.as_ref().unwrap().load_settings().unwrap().unwrap();
    assert_eq!(
        stored.schema_version,
        desktop_kents_core::settings::SETTINGS_SCHEMA_VERSION,
        "migrated settings persisted back to the database"
    );
    assert_eq!(stored.character_scale, 3.0);
    state3.shutdown();
}

#[test]
fn second_boot_reads_disabled_packs_file_created_on_first_boot() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    let (mut state, _p) = boot(data_dir);
    state.shutdown();
    let cfg = load_plugins_config(&StoragePaths::new(data_dir).plugins_file()).unwrap();
    assert_eq!(cfg, PluginsConfig::default());
    // Timestamp helper sanity for the session logic.
    assert!(now_unix() > 1_600_000_000);
}

// --- Environment Awareness runtime tests --------------------------------------------------------

fn env_runtime_snapshot(ts: u64, process: &str, hwnd: u64) -> desktop_kents_core::EnvironmentSnapshot {
    use desktop_kents_core::{EnvironmentSnapshot, WindowInfo, WindowRect};
    let win = WindowInfo {
        hwnd,
        pid: 5000 + hwnd as u32,
        process_name: process.into(),
        display_name: desktop_kents_core::environment::display_name_for_process(process),
        executable_path: None,
        title: format!("{process} window"),
        rect: WindowRect::new(400, 150, 1000, 650),
        visible: true,
        minimized: false,
        maximized: false,
        fullscreen: false,
        active: true,
        system_window: false,
    };
    EnvironmentSnapshot::from_windows(vec![win], Some(hwnd), 0.0, ts)
}

#[test]
fn environment_polling_uses_interval_event_hint_privacy_and_pause() {
    use desktop_kents_core::EnvironmentContextKind;
    let dir = tempfile::tempdir().unwrap();
    let mut platform = MockPlatform::default();
    platform.environment_snapshot = Some(env_runtime_snapshot(1000, "Code.exe", 1));
    let mut state = AppState::boot(config(dir.path()), &platform);

    // First tick polls immediately; the next simulation step processes the snapshot.
    state.tick(1.0 / 60.0, &platform);
    state.engine.advance(1.0 / 60.0);
    let ctx = state.engine.environment_context();
    assert!(ctx.enabled);
    assert_eq!(ctx.active_application.as_ref().map(|a| a.process_name.as_str()), Some("Code.exe"));
    assert_eq!(ctx.context_kind, EnvironmentContextKind::Development);

    // Changing the platform snapshot does not reach the engine before the poll interval.
    platform.environment_snapshot = Some(env_runtime_snapshot(2000, "cs2.exe", 2));
    for _ in 0..6 {
        state.tick(1.0 / 60.0, &platform);
        state.engine.advance(1.0 / 60.0);
    }
    assert_eq!(state.engine.environment_context().context_kind, EnvironmentContextKind::Development);
    // An OS event hint polls earlier than the periodic interval (after a small debounce).
    platform.environment_event_flag.store(true, Ordering::Relaxed);
    for _ in 0..12 {
        state.tick(1.0 / 60.0, &platform);
        state.engine.advance(1.0 / 60.0);
    }
    let ctx = state.engine.environment_context();
    assert_eq!(ctx.context_kind, EnvironmentContextKind::Gaming, "event hint triggers early poll");

    // Periodic fallback: wait out the 1 s interval.
    platform.environment_snapshot = Some(env_runtime_snapshot(3000, "Code.exe", 3));
    for _ in 0..70 {
        state.tick(1.0 / 60.0, &platform);
        state.engine.advance(1.0 / 60.0);
    }
    assert_eq!(state.engine.environment_context().context_kind, EnvironmentContextKind::Development);

    // Privacy Mode: the host stops polling and the engine clears live context without events.
    let mut s = state.settings.clone();
    s.environment.privacy_mode = true;
    state.update_settings(s, &platform);
    platform.environment_snapshot = Some(env_runtime_snapshot(4000, "cs2.exe", 4));
    let env_events_before = state
        .engine
        .log()
        .entries
        .iter()
        .filter(|e| e.kind.starts_with("environment_"))
        .count();
    for _ in 0..70 {
        state.tick(1.0 / 60.0, &platform);
        state.engine.advance(1.0 / 60.0);
    }
    let ctx = state.engine.environment_context();
    assert!(ctx.privacy_mode && !ctx.enabled);
    assert!(ctx.active_application.is_none());
    assert_eq!(
        state.engine.log().entries.iter().filter(|e| e.kind.starts_with("environment_")).count(),
        env_events_before,
        "no environment events while privacy mode is active"
    );
    // Turn privacy off, verify polling resumes.
    s = state.settings.clone();
    s.environment.privacy_mode = false;
    state.update_settings(s, &platform);
    for _ in 0..30 {
        state.tick(1.0 / 60.0, &platform);
        state.engine.advance(1.0 / 60.0);
    }
    assert_eq!(state.engine.environment_context().context_kind, EnvironmentContextKind::Gaming);

    // Paused simulation: polling stops entirely (no queue growth / background work).
    state.toggle_pause();
    assert!(state.engine.is_paused());
    platform.environment_snapshot = Some(env_runtime_snapshot(5000, "Code.exe", 5));
    for _ in 0..120 {
        state.tick(1.0 / 60.0, &platform);
        let _ = state.engine.advance(1.0 / 60.0);
    }
    assert_eq!(state.engine.environment_context().context_kind, EnvironmentContextKind::Gaming);
    state.toggle_pause();
    for _ in 0..30 {
        state.tick(1.0 / 60.0, &platform);
        state.engine.advance(1.0 / 60.0);
    }
    assert_eq!(state.engine.environment_context().context_kind, EnvironmentContextKind::Development);
    state.shutdown();
}

#[test]
fn environment_aggregate_is_saved_and_restored_across_restart() {
    use desktop_kents_core::ApplicationCategory;
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    let mut platform = MockPlatform::default();
    platform.environment_snapshot = Some(env_runtime_snapshot(1000, "Code.exe", 1));
    let mut state = AppState::boot(config(data_dir), &platform);
    // Run ~2.2 simulated seconds through normal frames (tick + advance).
    for _ in 0..140 {
        state.tick(1.0 / 60.0, &platform);
        state.engine.advance(1.0 / 60.0);
    }
    assert!(state.engine.environment_context().enabled);
    let agg = state.engine.environment_aggregate();
    assert!(agg.total_events > 0);
    assert!(agg.category_seconds.get(&ApplicationCategory::Development).copied().unwrap_or(0) >= 1);
    assert!(agg.total_switches == 0);
    state.flush_events();
    state.shutdown();

    // Storage contains aggregated environment history only (no window titles/names).
    let stored = Storage::open(&StoragePaths::new(data_dir).db_path())
        .unwrap()
        .load_latest_world()
        .unwrap()
        .unwrap();
    let payload = stored.save.environment.as_ref().expect("environment aggregate saved");
    let text = payload.to_string();
    assert!(!text.contains("Code.exe"));
    assert!(!text.contains("process_name"));
    assert!(!text.contains("window_hwnd"));
    assert!(!text.contains("\"title\""));

    // Restart restores the aggregate, while live window context starts empty until the next poll.
    let platform2 = MockPlatform::default();
    let mut state2 = AppState::boot(config(data_dir), &platform2);
    assert!(state2.loaded_from_save);
    assert_eq!(state2.engine.environment_aggregate(), agg);
    let ctx = state2.engine.environment_context();
    assert!(ctx.active_application.is_none() && !ctx.enabled);
    state2.shutdown();
}


// --- Personality & Memory System runtime tests ---------------------------------------------------

#[test]
fn debug_personality_flag_hour_override_and_platform_local_hour_are_applied() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();

    // Explicit CLI-style options: diagnostics on, fixed local hour.
    let mut cfg = config(data_dir);
    cfg.debug_personality = true;
    cfg.local_hour_override = Some(2.5);
    let mut platform = MockPlatform::default();
    platform.local_hour = 12.0;
    let mut state = AppState::boot(cfg, &platform);
    assert!(state.engine.personality_diagnostics_enabled(), "diagnostics enabled by flag");
    assert!((state.engine.local_hour() - 2.5).abs() < 1e-4, "hour override applied");
    state.tick(1.0 / 60.0, &platform);
    assert!((state.engine.local_hour() - 2.5).abs() < 1e-4, "override survives ticks");
    state.shutdown();

    // Without the flag diagnostics are off; the local hour follows the platform each tick.
    let dir2 = tempfile::tempdir().unwrap();
    let mut platform2 = MockPlatform::default();
    platform2.local_hour = 3.25;
    let mut state2 = AppState::boot(config(dir2.path()), &platform2);
    assert!(!state2.engine.personality_diagnostics_enabled(), "diagnostics off by default");
    assert!((state2.engine.local_hour() - 3.25).abs() < 1e-4, "platform local hour used at boot");
    platform2.local_hour = 21.0;
    state2.tick(1.0 / 60.0, &platform2);
    assert!((state2.engine.local_hour() - 21.0).abs() < 1e-4, "platform local hour synced on tick");
    state2.shutdown();
}

#[test]
fn social_initiatives_are_suppressed_while_ui_is_open_or_item_is_dragged() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    state.engine.run_for(0.2);
    let id = state.character_ids()[0].clone();

    state.open_settings(SettingsTab::Main);
    assert!(state.engine.social_suppressed(), "open settings suppress social initiatives");
    state.tick(1.0 / 60.0, &platform);
    assert!(state.engine.social_suppressed());

    state.ui.close_settings();
    state.tick(1.0 / 60.0, &platform);
    assert!(!state.engine.social_suppressed(), "closing settings lifts suppression");

    state.ui.open_panel(&id);
    state.tick(1.0 / 60.0, &platform);
    assert!(state.engine.social_suppressed(), "open character panel suppresses");
    state.ui.close_popups();
    state.ui.character_panel = None;
    state.ui.open_context_menu(&id, Vec2::new(600.0, 500.0));
    state.tick(1.0 / 60.0, &platform);
    assert!(state.engine.social_suppressed(), "open context menu suppresses");
    state.ui.close_popups();
    state.tick(1.0 / 60.0, &platform);
    assert!(!state.engine.social_suppressed());

    // Active item drag (engine pointer state) also suppresses social initiatives.
    let entity = util::character_by_instance(&state.engine.world, &id).unwrap();
    {
        let mut ps = state
            .engine
            .world
            .resource_mut::<desktop_kents_engine::PointerState>();
        ps.dragging = Some(desktop_kents_engine::DragState {
            item: entity,
            offset: Vec2::new(0.0, 0.0),
            start_cursor: Vec2::new(0.0, 0.0),
        });
    }
    state.tick(1.0 / 60.0, &platform);
    assert!(state.engine.social_suppressed(), "dragging an item suppresses");
    state
        .engine
        .world
        .resource_mut::<desktop_kents_engine::PointerState>()
        .dragging = None;
    state.tick(1.0 / 60.0, &platform);
    assert!(!state.engine.social_suppressed());
    state.shutdown();
}

#[test]
fn character_tab_reset_clears_history_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    let (mut state, platform) = boot(data_dir);
    state.engine.run_for(0.2);
    let id = state.character_ids()[0].clone();

    // Build up relationship, memories and a favorite-drink habit through real engine commands.
    for _ in 0..5 {
        state.engine.send(desktop_kents_core::GameCommand::Talk { instance_id: id.clone() });
        state.engine.run_for(0.1);
    }
    for _ in 0..4 {
        state.engine.send(desktop_kents_core::GameCommand::GiveDrink {
            instance_id: id.clone(),
            item_def: "beer".into(),
        });
        state.engine.run_for(0.1);
    }
    let ch = state.data().character(&id).cloned().unwrap();
    assert!(ch.memory_counts.0 + ch.memory_counts.1 + ch.memory_counts.2 > 0);
    assert!(ch.favorite_drink.is_some(), "habit formed before reset");
    assert!(ch.friendship > 10.0);

    // Open the "Характер" tab through the UI and reset via two clicks on the confirmation button.
    state.open_settings(SettingsTab::Character);
    click_region(&mut state, &platform, &RegionId::ProfileReset);
    assert!(state.ui.settings.as_ref().unwrap().reset_confirm);
    assert!(state.data().character(&id).unwrap().favorite_drink.is_some());
    click_region(&mut state, &platform, &RegionId::ProfileReset);
    state.engine.run_for(0.1);
    let ch = state.data().character(&id).cloned().unwrap();
    assert_eq!(ch.memory_counts, (0, 0, 0), "memories cleared");
    assert!(ch.formed_habits.is_empty(), "habits cleared");
    assert_eq!(ch.relationship_label, "Незнакомец", "relationship reset to default");
    assert!(ch.latest_memory.is_none());
    assert!(ch.favorite_drink.is_none());

    // The reset is persisted (normal exit save + restart).
    state.shutdown();
    let (mut state2, _p2) = boot(data_dir);
    let ch2 = state2.data().character(&id).cloned().unwrap();
    assert_eq!(ch2.memory_counts, (0, 0, 0), "reset history persisted");
    assert!(ch2.formed_habits.is_empty());
    assert!(ch2.friendship < 10.0);
    state2.shutdown();
}


#[test]
fn environment_async_worker_polling_is_non_blocking_and_reports_diagnostics() {
    use desktop_kents_core::EnvironmentContextKind;
    let dir = tempfile::tempdir().unwrap();
    let mut platform = MockPlatform::default();
    platform.environment_async = true;
    platform.environment_snapshot = Some(env_runtime_snapshot(1000, "Code.exe", 1));
    platform.environment_hold.store(true, Ordering::Relaxed);
    let mut state = AppState::boot(config(dir.path()), &platform);

    // First tick queues a background capture; while it is held no snapshot is submitted and
    // the tick does not wait for the worker.
    state.tick(1.0 / 60.0, &platform);
    state.engine.advance(1.0 / 60.0);
    assert!(platform.environment_requests.load(Ordering::Relaxed) >= 1);
    assert!(state.engine.environment_context().active_application.is_none());
    let diag = state.environment_diagnostics();
    assert_eq!(diag.submitted, 0);
    assert!(diag.platform.requests >= 1);
    assert!(diag.max_poll_us >= diag.last_poll_us);

    // Releasing the worker result: the next tick takes and submits it, the engine applies it.
    platform.environment_hold.store(false, Ordering::Relaxed);
    state.tick(1.0 / 60.0, &platform);
    state.engine.advance(1.0 / 60.0);
    let ctx = state.engine.environment_context();
    assert!(ctx.enabled);
    assert_eq!(
        ctx.active_application.as_ref().map(|a| a.process_name.as_str()),
        Some("Code.exe")
    );
    assert_eq!(ctx.context_kind, EnvironmentContextKind::Development);
    assert_eq!(state.environment_diagnostics().submitted, 1);
    assert_eq!(platform.environment_taken.load(Ordering::Relaxed), 1);

    // Next capture after the interval: the worker completes it and the host submits it.
    platform.environment_snapshot = Some(env_runtime_snapshot(2000, "cs2.exe", 2));
    for _ in 0..70 {
        state.tick(1.0 / 60.0, &platform);
        state.engine.advance(1.0 / 60.0);
    }
    let ctx = state.engine.environment_context();
    assert_eq!(ctx.context_kind, EnvironmentContextKind::Gaming);
    assert_eq!(
        ctx.active_application.as_ref().map(|a| a.process_name.as_str()),
        Some("cs2.exe")
    );
    let diag = state.environment_diagnostics();
    assert!(diag.submitted >= 2);
    assert!(diag.platform.requests >= 2);
    assert!(diag.platform.captures >= 2);

    // Privacy Mode: an in-flight completion is discarded and no new requests are queued.
    platform.environment_snapshot = Some(env_runtime_snapshot(3000, "Code.exe", 3));
    platform.environment_hold.store(true, Ordering::Relaxed);
    for _ in 0..70 {
        state.tick(1.0 / 60.0, &platform);
        state.engine.advance(1.0 / 60.0);
    }
    let requests_before_privacy = platform.environment_requests.load(Ordering::Relaxed);
    let mut s = state.settings.clone();
    s.environment.privacy_mode = true;
    state.update_settings(s, &platform);
    platform.environment_hold.store(false, Ordering::Relaxed);
    for _ in 0..70 {
        state.tick(1.0 / 60.0, &platform);
        state.engine.advance(1.0 / 60.0);
    }
    let ctx = state.engine.environment_context();
    assert!(ctx.privacy_mode && !ctx.enabled);
    assert!(ctx.active_application.is_none());
    assert_eq!(
        platform.environment_requests.load(Ordering::Relaxed),
        requests_before_privacy,
        "privacy mode queues no new captures"
    );
    let diag = state.environment_diagnostics();
    assert!(diag.discarded >= 1, "in-flight result is discarded in privacy mode");
    let submitted_in_privacy = diag.submitted;

    // Paused simulation also queues no new requests.
    let mut s = state.settings.clone();
    s.environment.privacy_mode = false;
    state.update_settings(s, &platform);
    state.toggle_pause();
    assert!(state.engine.is_paused());
    let requests_before_pause = platform.environment_requests.load(Ordering::Relaxed);
    for _ in 0..70 {
        state.tick(1.0 / 60.0, &platform);
        state.engine.advance(1.0 / 60.0);
    }
    assert_eq!(
        platform.environment_requests.load(Ordering::Relaxed),
        requests_before_pause
    );
    assert_eq!(state.environment_diagnostics().submitted, submitted_in_privacy);
    state.shutdown();
}
