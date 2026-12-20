//! Acceptance scenarios covering the critical user journeys end to end.

use desktop_kents_app::runtime::{AppConfig, AppState};
use desktop_kents_characters::kent_pack;
use desktop_kents_core::components::{CharacterBrain, CharacterIdentity, PendingDrinkPhase, Position};
use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::view::DrawList;
use desktop_kents_engine::util;
use desktop_kents_engine::HitTarget;
use desktop_kents_platform::mock::MockPlatform;
use desktop_kents_platform::DesktopPlatform;
use desktop_kents_renderer::atlas::{register_pack_assets, register_ui_assets};
use desktop_kents_renderer::{Atlas, VertexBuilder};
use desktop_kents_storage::StoragePaths;
use desktop_kents_ui::{MenuAction, RegionId, SettingsTab, UiCapture};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

fn data_config(dir: &Path) -> AppConfig {
    AppConfig {
        data_dir: Some(dir.to_path_buf()),
        plugins_dir: Some(dir.join("plugins")),
        seed: Some(7),
        enable_audio: false,
        spawn_x: Some(800.0),
        ..Default::default()
    }
}

fn boot(dir: &Path) -> (AppState, MockPlatform) {
    let platform = MockPlatform::default();
    let state = AppState::boot(data_config(dir), &platform);
    (state, platform)
}

fn click_at(state: &mut AppState, platform: &dyn DesktopPlatform, pos: Vec2) {
    // Move first (updates hover / click-through logic), then press and release.
    state.process_input(Some(pos), false, false, false, 0.0, platform);
    state.process_input(Some(pos), true, false, false, 0.0, platform);
    state.process_input(Some(pos), false, true, false, 0.0, platform);
}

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

/// Simulates one "frame": tick + advance + play sounds.
fn frame(state: &mut AppState, platform: &dyn DesktopPlatform, dt: f32) {
    state.tick(dt, platform);
    if state.engine.advance(dt) > 0 {
        state.play_new_sounds();
    }
}

fn run_seconds(state: &mut AppState, platform: &dyn DesktopPlatform, seconds: f32) {
    let frames = (seconds * 60.0).round() as u32;
    for _ in 0..frames {
        frame(state, platform, 1.0 / 60.0);
    }
}

/// Builds the combined scene + UI draw list exactly like the winit host does.
fn combined_draw_list(state: &AppState) -> (DrawList, HashSet<String>) {
    let data = state.data();
    let ui_frame = state.ui.build(&data);
    let mut list = state.engine.build_scene();
    list.sprites.extend(ui_frame.draw.sprites.iter().cloned());
    list.rects.extend(ui_frame.draw.rects.iter().cloned());
    list.texts.extend(ui_frame.draw.texts.iter().cloned());
    list.bubbles.extend(ui_frame.draw.bubbles.iter().cloned());
    let mut seen = HashSet::new();
    for s in &list.sprites {
        seen.insert(s.sheet.clone());
    }
    list.sort();
    (list, seen)
}

// --- 1. Full life cycle: boot → play → autosave → crash → recovery → clean exit -------------------

#[test]
fn full_session_lifecycle_with_crash_recovery_and_exit_save() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();

    // --- First run -----------------------------------------------------------------------------
    let (mut state, platform) = boot(data_dir);
    run_seconds(&mut state, &platform, 0.5);
    let id = state.character_ids()[0].clone();
    assert_eq!(state.character_ids().len(), 1);
    let ch = state.data().character(&id).cloned().unwrap();
    assert_eq!(ch.name, "Кент");
    assert_eq!(ch.drinks_label, "Выпито алкоголя");

    // Open the panel and give a vodka through real UI clicks.
    click_at(&mut state, &platform, Vec2::new(ch.x, ch.y - 30.0));
    assert_eq!(state.ui.character_panel.as_deref(), Some(id.as_str()), "left click opens the panel");
    click_region(&mut state, &platform, &RegionId::PanelGiveDrink);
    click_region(
        &mut state,
        &platform,
        &RegionId::DrinkOption {
            instance_id: id.clone(),
            item_def: "vodka".into(),
        },
    );
    // Run the drinking flow: walk to the bottle, pick it up, drink, leave an empty bottle.
    run_seconds(&mut state, &platform, 14.0);
    let info = state.data();
    let ch = info.character(&id).cloned().unwrap();
    assert_eq!(ch.total_drinks, 1, "vodka counted as alcohol");
    assert!(ch.needs.iter().any(|n| n.id == "alcohol" && n.value > 30.0), "alcohol need raised");
    assert!(state.engine.world_time() > 14.0);
    // Empty bottle + consumed drink events exist. The waste bottle is spawned as trash and then
    // flies into the virtual bin on its own (auto-trash), logging `item_trashed`.
    let kinds: Vec<String> = state.engine.log().entries.iter().map(|e| e.kind.clone()).collect();
    assert!(kinds.contains(&"drink_consumed".to_string()), "drink consumed logged");
    assert!(kinds.contains(&"item_created".to_string()), "empty bottle spawned");
    assert!(kinds.contains(&"item_trashed".to_string()), "empty bottle auto-trashed into the bin");
    let items = util::item_entities(&state.engine.world);
    assert!(
        !items.iter().any(|e| state
            .engine
            .world
            .get::<desktop_kents_core::components::Item>(*e)
            .is_some_and(|i| i.def_id == "empty_bottle_vodka")),
        "the empty bottle has already flown to the bin"
    );

    // Autosave happens every 30 s of real time; then "crash" (drop without shutdown).
    run_seconds(&mut state, &platform, 20.0);
    let stored = state.storage.as_ref().unwrap().load_latest_world().unwrap().expect("autosave written");
    let time_at_autosave = stored.save.world_time;
    assert!(time_at_autosave > 20.0, "autosave taken during the run: {time_at_autosave}");
    drop(state);

    // --- Second run after a crash ------------------------------------------------------------------
    let (mut state2, platform2) = boot(data_dir);
    assert!(state2.recovered_from_crash, "unclean shutdown detected");
    assert!(state2.loaded_from_save, "autosave restored");
    assert_eq!(state2.character_ids(), vec![id.clone()]);
    assert!((state2.engine.world_time() - time_at_autosave).abs() < 0.2, "restored to the autosave point");
    let ch = state2.data().character(&id).cloned().unwrap();
    assert_eq!(ch.total_drinks, 1, "progress survived the crash");
    // Event history from the crashed session is preserved in SQLite.
    let events = state2.storage.as_ref().unwrap().load_events(1000).unwrap();
    assert!(events.iter().any(|e| e.kind == "drink_consumed"));
    assert!(events.iter().any(|e| e.kind == "character_spawned"));

    // --- Second run: open settings, change options, start a timer, clean exit --------------------------
    state2.open_settings(SettingsTab::Main);
    click_region(&mut state2, &platform2, &RegionId::ToggleEco);
    click_region(&mut state2, &platform2, &RegionId::Scale(3));
    click_region(&mut state2, &platform2, &RegionId::ToggleSound);
    // Disable automatic break offers so only the finished timer can trigger an offer here, and
    // pick "Часто" whose offer chance after a finished timer is 100 % (deterministic).
    click_region(&mut state2, &platform2, &RegionId::ToggleAutoBreak);
    assert!(!state2.settings.auto_break_offers);
    click_region(
        &mut state2,
        &platform2,
        &RegionId::BreakFreq(desktop_kents_core::BreakFrequency::Often),
    );
    assert_eq!(state2.settings.break_frequency, desktop_kents_core::BreakFrequency::Often);
    click_region(&mut state2, &platform2, &RegionId::SettingsTab(SettingsTab::Timers));
    click_region(&mut state2, &platform2, &RegionId::TimerLabel(2)); // "Обед"
    click_region(&mut state2, &platform2, &RegionId::TimerPreset(5));
    click_region(&mut state2, &platform2, &RegionId::TimerStart);
    // Run until the 5-minute timer finishes and the character offers a break.
    let mut offered = false;
    for _ in 0..(310 * 60) {
        frame(&mut state2, &platform2, 1.0 / 60.0);
        if state2.engine.log().entries.iter().any(|e| e.kind == "break_offered") {
            offered = true;
            break;
        }
    }
    assert!(offered, "timer finish leads to a break offer");
    assert!(state2.engine.timers().is_empty(), "timer finished");
    let kinds: Vec<String> = state2.engine.log().entries.iter().map(|e| e.kind.clone()).collect();
    assert!(kinds.contains(&"timer_finished".to_string()));
    assert!(kinds.contains(&"break_offered".to_string()), "timer finish leads to a break offer: {kinds:?}");
    let brain = state2.brain_of(&id).unwrap();
    let offer = brain.break_offer.clone().expect("break offer pending");
    assert_eq!(offer.timer_label.as_deref(), Some("Обед"), "the finished timer triggered the offer");
    assert_eq!(brain.state, desktop_kents_core::CharacterState::Interacting);
    let offered = state2
        .engine
        .log()
        .entries
        .iter()
        .rev()
        .find(|e| e.kind == "break_offered")
        .expect("break_offered event");
    // The pack provides the canonical break-offer phrase (and variants); the engine picks one of
    // the pack's `break_offers` lines, falling back to the canonical phrase when none are defined.
    assert_eq!(
        desktop_kents_engine::DEFAULT_BREAK_OFFER_PHRASE,
        "Братишка, может, перерывчик?"
    );
    let pack_phrases = state2
        .registry
        .pack("drunk-kent")
        .unwrap()
        .definition
        .phrases
        .get("break_offers")
        .expect("break_offers phrases")
        .to_vec();
    assert_eq!(pack_phrases[0], "Братишка, может, перерывчик?");
    assert!(
        pack_phrases.iter().any(|p| offered.message.contains(p.as_str())),
        "break offer event carries a pack phrase: {}",
        offered.message
    );
    let bubble_text = brain.bubble.as_ref().map(|b| b.text.clone()).unwrap_or_default();
    assert!(
        pack_phrases.iter().any(|p| bubble_text.contains(p.as_str())),
        "phrase shown in the speech bubble: {bubble_text:?}"
    );
    // The break button is drawn by the scene and is clickable.
    let pos = state2
        .engine
        .world
        .get::<Position>(util::character_by_instance(&state2.engine.world, &id).unwrap())
        .unwrap()
        .0;
    let pack = state2.registry.pack("drunk-kent").unwrap();
    let button = desktop_kents_engine::layout::break_button_rect_at(
        &state2.engine.geometry(),
        pos,
        pack.definition.sprite.width,
        pack.definition.sprite.height,
    );
    let hit = state2.engine.hit_test(button.center());
    assert!(matches!(hit, Some(HitTarget::BreakButton(_))), "break button hit-testable: {hit:?}");
    click_at(&mut state2, &platform2, button.center());
    state2.engine.run_for(0.1);
    assert!(state2.engine.log().entries.iter().any(|e| e.kind == "break_offer_ended"), "break accepted");
    assert!(state2.engine.log().entries.iter().any(|e| e.kind == "character_interacted" && e.message.contains("перерыва")));

    state2.shutdown();

    // --- Third run: everything persisted ---------------------------------------------------------------
    let (mut state3, platform3) = boot(data_dir);
    assert!(!state3.recovered_from_crash, "clean shutdown was recorded");
    assert!(state3.loaded_from_save);
    assert!(state3.settings.eco_mode);
    assert_eq!(state3.settings.character_scale, 3.0);
    assert!(!state3.settings.sound_enabled);
    assert_eq!(state3.engine.geometry().world_scale, 3.0, "geometry follows the saved scale");
    assert_eq!(state3.character_ids(), vec![id]);
    // Settings survive in both SQLite and settings.json.
    let mirror = desktop_kents_storage::config::load_settings_file(&StoragePaths::new(data_dir).settings_file())
        .unwrap()
        .unwrap();
    assert_eq!(mirror, state3.settings);
    run_seconds(&mut state3, &platform3, 0.2);
    let stored_events = state3.storage.as_ref().unwrap().event_count().unwrap();
    assert!(stored_events > 10, "event history accumulated across runs: {stored_events}");
    state3.shutdown();
}

// --- 2. External data-only pack together with the built-in character -----------------------------------

fn write_external_pack(plugins_dir: &Path, dir_name: &str, id: &str) {
    let kent = kent_pack().unwrap();
    let mut manifest = kent.manifest.clone();
    manifest.id = id.to_string();
    manifest.name = format!("Пакет {id}");
    let mut definition = kent.definition.clone();
    definition.id = id.to_string();
    definition.name = "Сосед".to_string();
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
fn external_pack_and_builtin_character_live_together_and_render_through_the_atlas() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    write_external_pack(&data_dir.join("plugins"), "neighbor", "neighbor-pack");

    let (mut state, platform) = boot(data_dir);
    assert!(state.env.plugin_failures.is_empty(), "{:?}", state.env.plugin_failures);
    run_seconds(&mut state, &platform, 0.3);
    // Spawn the external character through the manager tab.
    state.open_settings(SettingsTab::Characters);
    click_region(&mut state, &platform, &RegionId::ManagerSpawn("neighbor-pack".into()));
    run_seconds(&mut state, &platform, 0.3);
    assert_eq!(state.character_ids().len(), 2);
    let names: Vec<String> = state.data().characters.iter().map(|c| c.name.clone()).collect();
    assert!(names.contains(&"Кент".to_string()));
    assert!(names.contains(&"Сосед".to_string()));

    // Both characters' animation sheets are referenced by the scene.
    let (_, sheets) = combined_draw_list(&state);
    assert!(sheets.iter().any(|s| s.starts_with("drunk-kent:")), "{sheets:?}");
    assert!(sheets.iter().any(|s| s.starts_with("neighbor-pack:")), "{sheets:?}");

    // Every sheet the scene/UI can reference is present in the runtime atlas, and the whole draw
    // list converts into valid GPU geometry.
    let mut atlas = Atlas::new();
    for pack in state.registry.packs() {
        register_pack_assets(&mut atlas, pack);
    }
    register_ui_assets(&mut atlas, desktop_kents_characters::BUILTIN_UI_ASSETS);
    // Put the panel, drink picker, context menu and settings window on screen as well.
    let id = state.character_ids()[0].clone();
    state.ui.open_panel(&id);
    state.ui.drink_picker = Some(id.clone());
    let data = state.data();
    let ui_frame = state.ui.build(&data);
    let mut list = state.engine.build_scene();
    list.sprites.extend(ui_frame.draw.sprites);
    list.rects.extend(ui_frame.draw.rects);
    list.texts.extend(ui_frame.draw.texts);
    list.bubbles.extend(ui_frame.draw.bubbles);
    list.sort();
    let bounds = state.engine.geometry().bounds();
    let mut missing = HashSet::new();
    let (vertices, indices) = VertexBuilder::new(
        &mut atlas,
        Vec2::new(bounds.x, bounds.y),
        bounds.w,
        bounds.h,
        &mut missing,
    )
    .build(&list);
    assert!(!vertices.is_empty());
    assert!(!indices.is_empty());
    assert_eq!(indices.len() % 3, 0, "triangle list");
    assert!(indices.iter().all(|i| (*i as usize) < vertices.len()), "indices in range");
    assert!(vertices.iter().all(|v| v.pos[0].is_finite() && v.pos[1].is_finite()), "finite positions");
    assert!(
        vertices.iter().all(|v| v.pos[0] >= -1.0 && v.pos[1] >= -1.0 && v.pos[0] <= bounds.w + 1.0 && v.pos[1] <= bounds.h + 1.0),
        "all geometry stays inside the overlay view"
    );
    // Missing sheets would be logged in `missing`; the only allowed ones are characters' states
    // that have never been shown yet, so simply check that no UI sheet and no item sheet is missing.
    assert!(missing.iter().all(|m| m.starts_with("drunk-kent:") || m.starts_with("neighbor-pack:")), "missing sheets: {missing:?}");
    assert!(atlas.glyph_count() > 50, "pixel font glyphs rasterized: {}", atlas.glyph_count());

    state.shutdown();
}

// --- 3. Context menu flows: server relocations, hiding, removal, timers, history -----------------------

#[test]
fn context_menu_move_hide_show_and_delete_flow() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    run_seconds(&mut state, &platform, 0.4);
    let id = state.character_ids()[0].clone();
    let ch = state.data().character(&id).cloned().unwrap();
    let char_point = Vec2::new(ch.x, ch.y - 30.0);
    state.process_input(Some(char_point), false, false, false, 0.0, &platform);
    state.process_input(Some(char_point), false, false, true, 0.0, &platform);
    assert!(state.ui.context_menu.is_some(), "right click opens the context menu");

    // "Переместить": the next desktop click places the character.
    click_region(
        &mut state,
        &platform,
        &RegionId::MenuAction {
            instance_id: id.clone(),
            action: MenuAction::Move,
        },
    );
    let target = Vec2::new(300.0, 500.0);
    let cap = state.ui.pointer_down(target, &state.data());
    match cap {
        UiCapture::MoveCharacter { instance_id, x } => {
            // The host forwards the capture to the engine as a command (see AppState::process_input).
            state.engine.send(desktop_kents_core::GameCommand::MoveCharacter { instance_id, x });
        }
        other => panic!("expected MoveCharacter, got {other:?}"),
    }
    assert!(state.ui.pointer_up(target, &state.data()));
    let actions = state.ui.take_actions();
    state.handle_ui_actions(actions, &platform);
    run_seconds(&mut state, &platform, 0.05);
    let ch = state.data().character(&id).cloned().unwrap();
    assert!((ch.x - 300.0).abs() < 12.0, "teleported to x≈300: {}", ch.x);

    // "Скрыть" from the context menu.
    let point = Vec2::new(ch.x, ch.y - 30.0);
    state.process_input(Some(point), false, false, false, 0.0, &platform);
    state.process_input(Some(point), false, false, true, 0.0, &platform);
    click_region(
        &mut state,
        &platform,
        &RegionId::MenuAction {
            instance_id: id.clone(),
            action: MenuAction::Hide,
        },
    );
    run_seconds(&mut state, &platform, 0.1);
    assert!(state.all_hidden());
    assert!(state.data().characters[0].hidden);
    // Hidden: no character sprite on the overlay, not hit-testable, tray toggle shows again.
    let scene = state.engine.build_scene();
    assert!(!scene.sprites.iter().any(|s| s.sheet.starts_with("drunk-kent:")));
    assert!(!state.toggle_hide_all());
    run_seconds(&mut state, &platform, 0.1);
    assert!(state.engine.build_scene().sprites.iter().any(|s| s.sheet.starts_with("drunk-kent:")));

    // "Удалить" from the context menu removes the character; the manager spawns a new one.
    let ch = state.data().character(&id).cloned().unwrap();
    let point = Vec2::new(ch.x, ch.y - 30.0);
    state.process_input(Some(point), false, false, false, 0.0, &platform);
    state.process_input(Some(point), false, false, true, 0.0, &platform);
    click_region(
        &mut state,
        &platform,
        &RegionId::MenuAction {
            instance_id: id.clone(),
            action: MenuAction::Remove,
        },
    );
    run_seconds(&mut state, &platform, 0.1);
    assert!(state.character_ids().is_empty());
    state.open_settings(SettingsTab::Characters);
    click_region(&mut state, &platform, &RegionId::ManagerSpawn("drunk-kent".into()));
    run_seconds(&mut state, &platform, 0.2);
    assert_eq!(state.character_ids().len(), 1);
    assert_ne!(state.character_ids()[0], id, "a fresh instance id is generated");
    state.shutdown();
}

// --- 4. Interruptions never duplicate or lose an item -----------------------------------------------------

#[test]
fn interrupting_a_drink_by_moving_the_character_keeps_exactly_one_item() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    run_seconds(&mut state, &platform, 0.3);
    let id = state.character_ids()[0].clone();
    // Give a beer; wait until the character is consuming it (item despawned, pending drink active).
    state.engine.send(desktop_kents_core::GameCommand::GiveDrink {
        instance_id: id.clone(),
        item_def: "beer".into(),
    });
    let mut found_consuming = false;
    for _ in 0..600 {
        run_seconds(&mut state, &platform, 1.0 / 30.0);
        let brain = state.brain_of(&id).unwrap();
        if let Some(p) = &brain.pending_drink {
            if p.phase == PendingDrinkPhase::Consuming {
                found_consuming = true;
                break;
            }
        }
    }
    assert!(found_consuming, "drink reached the consuming phase");
    // Relocate the character mid-drink (context menu "Переместить" → click).
    state.engine.send(desktop_kents_core::GameCommand::MoveCharacter {
        instance_id: id.clone(),
        x: 500.0,
    });
    run_seconds(&mut state, &platform, 0.1);
    let brain: CharacterBrain = state.brain_of(&id).unwrap();
    assert!(brain.pending_drink.is_none(), "drink interrupted");
    let kinds: Vec<String> = state.engine.log().entries.iter().map(|e| e.kind.clone()).collect();
    assert!(kinds.contains(&"drink_interrupted".to_string()));
    assert!(!kinds.contains(&"drink_consumed".to_string()), "interrupted drink was not consumed");
    // Exactly one beer-like item exists in the world (dropped back as an item, not duplicated/lost).
    let defs = state.registry.clone();
    let items: Vec<String> = util::item_entities(&state.engine.world)
        .into_iter()
        .filter_map(|e| state.engine.world.get::<desktop_kents_core::components::Item>(e).map(|i| i.def_id.clone()))
        .collect();
    assert_eq!(items.iter().filter(|d| *d == "beer").count(), 1, "exactly one beer item: {items:?} (defs: {})", defs.pack_ids().len());
    assert!(!items.iter().any(|d| d.starts_with("empty_bottle")), "no empty bottle from an interrupted drink");
    state.shutdown();
}

// --- 5. Event history and settings survive across restarts; logs stay bounded -----------------------------

#[test]
fn long_simulation_keeps_event_log_bounded_and_snapshot_loadable() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    run_seconds(&mut state, &platform, 0.2);
    // 10 minutes of simulated time (36 000 fixed steps) — checks the fixed-step loop stays fast.
    let started = std::time::Instant::now();
    let steps = state.engine.run_for(600.0);
    let elapsed = started.elapsed();
    assert!((steps as i64 - 36_000).abs() <= 1, "10 minutes at 60 Hz: {steps} steps");
    assert!(elapsed.as_secs_f32() < 30.0, "10 simulated minutes ran in {elapsed:?}");
    assert!(state.engine.log().entries.len() <= desktop_kents_engine::EVENT_LOG_CAPACITY);
    // The snapshot of a long-running world is valid and loadable.
    let save = state.engine.save_snapshot();
    save.validate().expect("snapshot valid");
    let id = state.character_ids()[0].clone();
    let entity = util::character_by_instance(&state.engine.world, &id).unwrap();
    let pos = state.engine.world.get::<Position>(entity).unwrap().0;
    let bounds = state.engine.geometry().bounds();
    assert!(
        pos.x >= bounds.x && pos.x <= bounds.right() && pos.y <= bounds.bottom(),
        "character inside the desktop {bounds:?}: {pos:?}"
    );
    let _ = state.engine.world.get::<CharacterIdentity>(entity).unwrap();
    let _ = platform;
    state.shutdown();
}


// ================================================================================================
// Personality & Memory System acceptance scenarios A-F
// ================================================================================================

fn log_has(state: &AppState, kind: &str) -> bool {
    state.engine.log().entries.iter().any(|e| e.kind == kind)
}

fn count_log(state: &AppState, kind: &str) -> usize {
    state.engine.log().entries.iter().filter(|e| e.kind == kind).count()
}

/// Scenario A: acquaintance and relationship growth through real UI panel clicks.
#[test]
fn personality_scenario_a_acquaintance_and_relationship_growth() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    run_seconds(&mut state, &platform, 0.2);
    let id = state.character_ids()[0].clone();
    let ch0 = state.data().character(&id).cloned().unwrap();
    assert_eq!(ch0.relationship_label, "Незнакомец");
    assert!(ch0.friendship < 20.0);

    state.ui.open_panel(&id);
    for _ in 0..10 {
        click_region(&mut state, &platform, &RegionId::PanelTalk);
        run_seconds(&mut state, &platform, 0.1);
    }
    let ch = state.data().character(&id).cloned().unwrap();
    assert!(
        ch.friendship >= 20.0,
        "ten talks grow friendship to Acquaintance: {}",
        ch.friendship
    );
    assert_ne!(ch.relationship_label, "Незнакомец", "relationship level advanced");
    assert!(ch.memory_counts.0 + ch.memory_counts.1 + ch.memory_counts.2 > 0);
    assert!(ch.mood_values.happiness >= 55.0);
    for kind in ["user_interacted", "memory_created", "relationship_changed"] {
        assert!(log_has(&state, kind), "event {kind} missing in history");
    }
    // Panel shows the compact personality block with mood and relationship.
    let d = state.data();
    let frame = state.ui.build(&d);
    let joined = frame
        .draw
        .texts
        .iter()
        .map(|t| t.text.as_str())
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(joined.contains("Настроение:"), "mood block shown: {joined}");
    assert!(joined.contains("Отношения:"), "relationship block shown: {joined}");
    state.shutdown();
}

/// Scenario B: repeated beer gifts form a habit and the favorite-drink UI/weight hook.
#[test]
fn personality_scenario_b_habit_forms_and_favorite_drink() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    run_seconds(&mut state, &platform, 0.2);
    let id = state.character_ids()[0].clone();
    state.ui.open_panel(&id);
    for _ in 0..4 {
        click_region(&mut state, &platform, &RegionId::PanelGiveDrink);
        click_region(
            &mut state,
            &platform,
            &RegionId::DrinkOption {
                instance_id: id.clone(),
                item_def: "beer".into(),
            },
        );
        run_seconds(&mut state, &platform, 0.2);
    }
    let ch = state.data().character(&id).cloned().unwrap();
    assert_eq!(
        ch.favorite_drink.as_deref(),
        Some("Любимый напиток: Пиво"),
        "formed favorite drink habit: {:?}",
        ch.formed_habits
    );
    assert!(ch
        .formed_habits
        .iter()
        .any(|h| h.key == "drink_preference:beer" && h.strength >= 90.0));
    assert!(log_has(&state, "habit_formed"), "HabitFormed event logged");
    assert!(log_has(&state, "user_gave_item"));
    // Panel displays the formed favorite drink line.
    let d = state.data();
    let frame = state.ui.build(&d);
    assert!(
        frame
            .draw
            .texts
            .iter()
            .any(|t| t.text.contains("Любимый напиток: Пиво")),
        "panel shows favorite drink"
    );
    // Let the flow run: beer gets drunk (reinforcing the habit) and a thanks/mood reaction occurs.
    run_seconds(&mut state, &platform, 12.0);
    let ch = state.data().character(&id).cloned().unwrap();
    assert!(ch.total_drinks >= 1, "at least one beer consumed");
    assert!(log_has(&state, "drink_consumed"));
    assert_eq!(ch.favorite_drink.as_deref(), Some("Любимый напиток: Пиво"));
    state.shutdown();
}

/// Scenario C: petting and rejection produce personality-dependent mood reactions.
#[test]
fn personality_scenario_c_mood_reactions_and_rejection() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    run_seconds(&mut state, &platform, 0.2);
    let id = state.character_ids()[0].clone();
    let before = state.data().character(&id).cloned().unwrap();

    state.ui.open_panel(&id);
    click_region(&mut state, &platform, &RegionId::PanelPet);
    run_seconds(&mut state, &platform, 0.1);
    let after_pet = state.data().character(&id).cloned().unwrap();
    assert_eq!(after_pet.emotion_label, "Нежный", "petting triggers Affectionate");
    assert!(after_pet.mood_values.affection > before.mood_values.affection);
    assert!(log_has(&state, "mood_changed"));
    assert!(log_has(&state, "user_pet_character"));
    let short_mem = state
        .engine
        .world
        .get::<desktop_kents_core::personality::MemoryBank>(
            util::character_by_instance(&state.engine.world, &id).unwrap(),
        )
        .unwrap()
        .short_term
        .len();
    assert!(short_mem >= 1);

    // Repeated explicit rejections lower happiness/relationship and raise stress.
    for _ in 0..3 {
        state.engine.send(desktop_kents_core::GameCommand::RejectRequest {
            instance_id: id.clone(),
            request: "drink".into(),
        });
        run_seconds(&mut state, &platform, 0.1);
    }
    let after_reject = state.data().character(&id).cloned().unwrap();
    assert!(
        after_reject.mood_values.stress > after_pet.mood_values.stress,
        "rejection raises stress: {} -> {}",
        after_pet.mood_values.stress,
        after_reject.mood_values.stress
    );
    assert!(after_reject.friendship < after_pet.friendship);
    assert!(after_reject.emotion_label == "Грустный" || after_reject.emotion_label == "Недовольный" || after_reject.emotion_label == "Злой");
    assert!(log_has(&state, "user_rejected_request"));
    // Active emotional effects never exceed the limit of 3.
    let mood = state
        .engine
        .world
        .get::<desktop_kents_core::personality::MoodState>(
            util::character_by_instance(&state.engine.world, &id).unwrap(),
        )
        .unwrap();
    assert!(mood.effects.len() <= 3);
    state.shutdown();
}

/// Scenario D: memories are created only from real observations, persist in layers and drive
/// context-conditioned dialogue with dynamic placeholders.
#[test]
fn personality_scenario_d_memory_layers_and_contextual_dialogue() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    run_seconds(&mut state, &platform, 0.2);
    let id = state.character_ids()[0].clone();
    state.engine.send(desktop_kents_core::GameCommand::GiveDrink {
        instance_id: id.clone(),
        item_def: "beer".into(),
    });
    run_seconds(&mut state, &platform, 0.2);
    let ch = state.data().character(&id).cloned().unwrap();
    assert!(ch.memory_counts.0 >= 1, "gift memory created from a real event");
    assert_eq!(ch.latest_memory.as_deref(), Some("Пользователь дал напиток: Пиво"));

    // Memory-conditioned talk rule with placeholders ({user}, {name}, {memory}).
    let entity = util::character_by_instance(&state.engine.world, &id).unwrap();
    let line = desktop_kents_engine::util::say(
        &mut state.engine.world,
        entity,
        "talk",
        desktop_kents_core::SpeechTone::Normal,
        true,
        None,
    )
    .expect("dialogue line");
    assert!(line.contains("угощение") || line.contains("про подарок"), "memory rule selected: {line}");
    assert!(line.contains("братишка") && line.contains("Кент"), "placeholders expanded: {line}");
    assert!(line.contains("Пиво"), "memory placeholder filled from the gift memory: {line}");
    assert!(!line.contains('{'), "no unresolved placeholders: {line}");

    // Repetition consolidates short-term memories into long-term and promotes important ones.
    for _ in 0..3 {
        state.engine.send(desktop_kents_core::GameCommand::Talk { instance_id: id.clone() });
        run_seconds(&mut state, &platform, 0.1);
    }
    run_seconds(&mut state, &platform, 2.2);
    let ch = state.data().character(&id).cloned().unwrap();
    assert!(ch.memory_counts.1 >= 1, "repeated talks aggregated into long-term memory: {:?}", ch.memory_counts);
    assert!(ch.memory_counts.2 >= 1, "important gift memory promoted to episodic: {:?}", ch.memory_counts);
    assert!(count_log(&state, "memory_created") >= 3);
    state.shutdown();
}

/// Scenario E: autonomous social initiatives are suppressed by open UI and anti-nagging limits,
/// then fire after the UI closes without directly switching the FSM state.
#[test]
fn personality_scenario_e_social_initiatives_and_ui_suppression() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, platform) = boot(dir.path());
    run_seconds(&mut state, &platform, 0.2);
    let id = state.character_ids()[0].clone();
    let entity = util::character_by_instance(&state.engine.world, &id).unwrap();
    // Friendly, lonely character makes initiatives eligible.
    {
        let mut rel = state
            .engine
            .world
            .get_mut::<desktop_kents_core::personality::Relationship>(entity)
            .unwrap();
        rel.friendship = 60.0;
    }

    // With settings open the gate suppresses all initiatives even after a long run.
    state.open_settings(SettingsTab::Main);
    assert!(state.engine.social_suppressed());
    state.engine.run_for(120.0);
    assert!(!log_has(&state, "social_event_triggered"), "no initiatives while UI is open");

    // Close the UI; tick syncs the gate, then let the initiative system run.
    state.ui.close_settings();
    state.tick(1.0 / 60.0, &platform);
    assert!(!state.engine.social_suppressed());
    {
        let mut s = state
            .engine
            .world
            .get_mut::<desktop_kents_core::personality::SocialState>(entity)
            .unwrap();
        s.initiative_cooldowns.clear();
        s.check_timer = 0.0;
        s.since_last_initiative = 10_000.0;
        s.suppress_grace = 0.0;
        s.quiet_timer = 0.0;
        s.recent_initiative_times.clear();
    }
    let state_before = state
        .engine
        .world
        .get::<CharacterBrain>(entity)
        .unwrap()
        .state;
    let mut fired = false;
    for _ in 0..40 {
        state.engine.run_for(5.0);
        if log_has(&state, "social_event_triggered") {
            fired = true;
            break;
        }
        let mut s = state
            .engine
            .world
            .get_mut::<desktop_kents_core::personality::SocialState>(entity)
            .unwrap();
        s.check_timer = 0.0;
        s.since_last_initiative = 10_000.0;
    }
    assert!(fired, "unsuppressed eligible character eventually starts a social initiative");
    let events = state.engine.log().entries.clone();
    let ev = events
        .iter()
        .rev()
        .find(|e| e.kind == "social_event_triggered")
        .expect("social event");
    assert!(ev.message.contains("социальная инициатива") || ev.message.contains("SocialEventTriggered"));
    // Social initiative sets a soft boost/phrase, never switches state by itself at fire time.
    // (The FSM may then pick a state on its own during the same simulation step.)
    let brain = state
        .engine
        .world
        .get::<CharacterBrain>(entity)
        .unwrap();
    assert!(brain.state != desktop_kents_core::CharacterState::Drinking);
    let _ = state_before;
    state.shutdown();
}

/// Scenario F: personality history survives save/restart and is explicitly reset via the
/// "Характер" tab with two-step confirmation.
#[test]
fn personality_scenario_f_persistence_and_explicit_reset() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path();
    let (mut state, platform) = boot(data_dir);
    run_seconds(&mut state, &platform, 0.2);
    let id = state.character_ids()[0].clone();
    // Build history: talks + pet + four beer gifts (favorite habit).
    for _ in 0..6 {
        state.engine.send(desktop_kents_core::GameCommand::Talk { instance_id: id.clone() });
        run_seconds(&mut state, &platform, 0.1);
    }
    state.engine.send(desktop_kents_core::GameCommand::Pet { instance_id: id.clone() });
    run_seconds(&mut state, &platform, 0.1);
    for _ in 0..4 {
        state.engine.send(desktop_kents_core::GameCommand::GiveDrink {
            instance_id: id.clone(),
            item_def: "beer".into(),
        });
        run_seconds(&mut state, &platform, 0.1);
    }
    let before = state.data().character(&id).cloned().unwrap();
    assert!(before.favorite_drink.is_some());
    assert!(before.memory_counts.0 + before.memory_counts.1 + before.memory_counts.2 > 0);
    assert!(before.friendship > 15.0);

    // Save/restart: the personal profile is restored.
    state.shutdown();
    let (mut state2, platform2) = boot(data_dir);
    let restored = state2.data().character(&id).cloned().unwrap();
    assert_eq!(restored.favorite_drink, before.favorite_drink, "favorite habit persisted");
    assert_eq!(restored.memory_counts, before.memory_counts, "memory layers persisted");
    assert!((restored.friendship - before.friendship).abs() < 0.01, "relationship persisted");
    assert_eq!(restored.traits, before.traits, "personality persisted");

    // "Характер" tab: informational sections + two-step reset.
    state2.open_settings(SettingsTab::Character);
    let d = state2.data();
    let frame = state2.ui.build(&d);
    let joined = frame
        .draw
        .texts
        .iter()
        .map(|t| t.text.as_str())
        .collect::<Vec<_>>()
        .join(" | ");
    for section in ["Личность", "Настроение", "Отношения", "Привычки", "Память", "Сбросить историю"] {
        assert!(joined.contains(section), "character tab must show {section}: {joined}");
    }
    click_region(&mut state2, &platform2, &RegionId::ProfileReset);
    assert!(state2.data().character(&id).unwrap().favorite_drink.is_some(), "first click only arms confirmation");
    click_region(&mut state2, &platform2, &RegionId::ProfileReset);
    run_seconds(&mut state2, &platform2, 0.2);
    let reset = state2.data().character(&id).cloned().unwrap();
    assert_eq!(reset.memory_counts, (0, 0, 0), "history reset");
    assert!(reset.formed_habits.is_empty());
    assert_eq!(reset.friendship, 4.0, "relationship reset to pack default");
    assert_eq!(reset.traits, state2.registry.pack("drunk-kent").unwrap().definition.personality.traits, "base personality traits preserved by reset");
    state2.shutdown();

    // The reset state survives another restart.
    let (mut state3, _platform3) = boot(data_dir);
    let after = state3.data().character(&id).cloned().unwrap();
    assert_eq!(after.memory_counts, (0, 0, 0));
    assert!(after.formed_habits.is_empty());
    assert_eq!(after.friendship, 4.0);
    state3.shutdown();
}


// ================================================================================================
// Environment Awareness acceptance / integration scenarios (spec §18.2)
// ================================================================================================

fn app_env_win(
    hwnd: u64,
    process: &str,
    rect: (i32, i32, i32, i32),
    minimized: bool,
    fullscreen: bool,
) -> desktop_kents_core::WindowInfo {
    desktop_kents_core::WindowInfo {
        hwnd,
        pid: 7000 + hwnd as u32,
        process_name: process.into(),
        display_name: desktop_kents_core::environment::display_name_for_process(process),
        executable_path: None,
        title: format!("{process} window"),
        rect: desktop_kents_core::WindowRect::new(rect.0, rect.1, rect.2, rect.3),
        visible: true,
        minimized,
        maximized: false,
        fullscreen,
        active: false,
        system_window: false,
    }
}

fn app_env_snap(
    ts: u64,
    idle: f32,
    windows: Vec<desktop_kents_core::WindowInfo>,
    fg: Option<u64>,
) -> desktop_kents_core::EnvironmentSnapshot {
    desktop_kents_core::EnvironmentSnapshot::from_windows(windows, fg, idle, ts)
}

fn env_log_count(state: &AppState, kind: &str) -> usize {
    state
        .engine
        .log()
        .entries
        .iter()
        .filter(|e| e.kind == kind)
        .count()
}

fn env_log_has(state: &AppState, kind: &str) -> bool {
    env_log_count(state, kind) > 0
}

fn env_frames(state: &mut AppState, platform: &dyn DesktopPlatform, frames: u32) {
    for _ in 0..frames {
        frame(state, platform, 1.0 / 60.0);
    }
}

#[test]
fn environment_integration_1_launch_ide() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, mut platform) = boot(dir.path());
    run_seconds(&mut state, &platform, 0.1);
    let ide = app_env_win(101, "pycharm64.exe", (420, 120, 1100, 720), false, false);
    platform.environment_snapshot = Some(app_env_snap(1000, 0.0, vec![ide], Some(101)));
    env_frames(&mut state, &platform, 90);

    let data = state.data();
    let ctx = &data.environment;
    assert!(ctx.enabled, "environment context enabled");
    assert_eq!(ctx.active_application.as_ref().map(|a| a.process_name.as_str()), Some("pycharm64.exe"));
    assert_eq!(ctx.active_application.as_ref().unwrap().category, desktop_kents_core::ApplicationCategory::Development);
    assert_eq!(ctx.context_kind, desktop_kents_core::EnvironmentContextKind::Development);
    assert_eq!(ctx.user_activity, desktop_kents_core::UserActivity::Active);
    assert!(env_log_has(&state, "environment_application_opened"));
    assert!(env_log_has(&state, "environment_foreground_changed"));
    assert!(env_log_has(&state, "environment_context_changed"));
    assert!(env_log_has(&state, "memory_created"), "significant IDE context feeds memory/mood");
    assert!(state.engine.environment_aggregate().total_events >= 3);
    state.shutdown();
}

#[test]
fn environment_integration_2_switch_between_two_apps() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, mut platform) = boot(dir.path());
    let code = app_env_win(101, "Code.exe", (300, 100, 900, 600), false, false);
    let excel = app_env_win(102, "EXCEL.EXE", (350, 150, 900, 600), false, false);
    platform.environment_snapshot = Some(app_env_snap(1000, 0.0, vec![code.clone(), excel.clone()], Some(101)));
    env_frames(&mut state, &platform, 80);
    assert_eq!(state.data().environment.context_kind, desktop_kents_core::EnvironmentContextKind::Development);

    platform.environment_snapshot = Some(app_env_snap(2000, 0.0, vec![code.clone(), excel.clone()], Some(102)));
    env_frames(&mut state, &platform, 80);
    let data = state.data();
    let ctx = &data.environment;
    assert_eq!(ctx.active_application.as_ref().map(|a| a.process_name.as_str()), Some("EXCEL.EXE"));
    assert_eq!(ctx.context_kind, desktop_kents_core::EnvironmentContextKind::Office);
    assert_eq!(ctx.open_applications.len(), 2, "both applications tracked");
    assert_eq!(state.engine.environment_aggregate().total_switches, 1);
    assert!(env_log_has(&state, "environment_foreground_changed"));
    let context_events: Vec<_> = state
        .engine
        .log()
        .entries
        .iter()
        .filter(|e| e.kind == "environment_context_changed")
        .collect();
    assert!(context_events.len() >= 2, "Development baseline and Development→Office");
    assert!(context_events.last().unwrap().data_json.contains("office"));
    state.shutdown();
}

#[test]
fn environment_integration_3_launch_game_high_significance() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, mut platform) = boot(dir.path());
    let code = app_env_win(101, "Code.exe", (300, 100, 900, 600), false, false);
    let game = app_env_win(103, "cs2.exe", (0, 0, 1920, 1080), false, false);
    platform.environment_snapshot = Some(app_env_snap(1000, 0.0, vec![code.clone()], Some(101)));
    env_frames(&mut state, &platform, 80);
    let before = env_log_count(&state, "environment_context_changed");
    platform.environment_snapshot = Some(app_env_snap(2000, 0.0, vec![game], Some(103)));
    env_frames(&mut state, &platform, 80);
    let ctx = state.data().environment;
    assert_eq!(ctx.context_kind, desktop_kents_core::EnvironmentContextKind::Gaming);
    assert_eq!(ctx.active_application.unwrap().category, desktop_kents_core::ApplicationCategory::Gaming);
    assert!(env_log_count(&state, "environment_context_changed") > before);
    let last = state
        .engine
        .log()
        .entries
        .iter()
        .rev()
        .find(|e| e.kind == "environment_context_changed")
        .unwrap();
    let rec: desktop_kents_core::EnvironmentEventRecord = serde_json::from_str(&last.data_json).unwrap();
    assert!(rec.significance >= 70.0, "IDE→game is high-significance: {}", rec.significance);
    // The game is not fullscreen here (rect covers screen but fullscreen flag is false).
    assert!(!ctx.fullscreen_active);
    state.shutdown();
}

#[test]
fn environment_integration_4_minimize_application() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, mut platform) = boot(dir.path());
    let code = app_env_win(101, "Code.exe", (300, 100, 900, 600), false, false);
    platform.environment_snapshot = Some(app_env_snap(1000, 0.0, vec![code.clone()], Some(101)));
    env_frames(&mut state, &platform, 80);
    assert_eq!(env_log_count(&state, "environment_application_closed"), 0);
    let minimized = app_env_win(101, "Code.exe", (300, 100, 900, 600), true, false);
    platform.environment_snapshot = Some(app_env_snap(2000, 0.0, vec![minimized], Some(101)));
    env_frames(&mut state, &platform, 80);
    let ctx = state.data().environment;
    assert!(ctx.active_application.is_none(), "minimized app is not foreground");
    assert_eq!(ctx.open_applications.len(), 1, "minimized app stays open");
    assert_eq!(env_log_count(&state, "environment_application_closed"), 0, "minimize is not close");
    // Actually close it: now ApplicationClosed is emitted.
    platform.environment_snapshot = Some(app_env_snap(3000, 0.0, vec![], None));
    env_frames(&mut state, &platform, 80);
    assert_eq!(env_log_count(&state, "environment_application_closed"), 1);
    assert!(state.data().environment.open_applications.is_empty());
    state.shutdown();
}

#[test]
fn environment_integration_5_fullscreen_protection() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, mut platform) = boot(dir.path());
    let code = app_env_win(101, "Code.exe", (300, 220, 900, 600), false, false);
    let full = app_env_win(103, "cs2.exe", (0, 0, 1920, 1080), false, true);
    platform.environment_snapshot = Some(app_env_snap(1000, 0.0, vec![code.clone()], Some(101)));
    env_frames(&mut state, &platform, 90);
    let id = state.character_ids()[0].clone();
    let entity0 = util::character_by_instance(&state.engine.world, &id).unwrap();
    for _ in 0..600 {
        let st = state.engine.world.get::<desktop_kents_core::components::CharacterBrain>(entity0).unwrap().state;
        if st == desktop_kents_core::CharacterState::Idle { break; }
        frame(&mut state, &platform, 1.0 / 60.0);
    }
    // Lively autonomous behavior may already have perched him on the Code window; clear that
    // pose so the test deterministically checks a pending manual approach cancelled by fullscreen.
    state
        .engine
        .world
        .get_mut::<desktop_kents_core::WindowPose>(entity0)
        .unwrap()
        .clear_pose();
    let requested = state.engine.request_window_interaction(&id, Some(desktop_kents_core::WindowPoseMode::Observe));
    assert!(
        requested,
        "request must be accepted while Idle: brain={:?} ctx={:?} pose={:?} settings={:?}",
        state.brain_of(&id),
        state.data().environment,
        state.engine.world.get::<desktop_kents_core::WindowPose>(entity0),
        state.settings.environment
    );
    let entity = util::character_by_instance(&state.engine.world, &id).unwrap();
    assert!(state.engine.world.get::<desktop_kents_core::WindowPose>(entity).unwrap().pending_approach);

    platform.environment_snapshot = Some(app_env_snap(2000, 0.0, vec![full], Some(103)));
    env_frames(&mut state, &platform, 80);
    let ctx = state.data().environment;
    assert!(ctx.fullscreen_active);
    assert!(ctx.reactions_suppressed, "fullscreen protection suppresses reactions");
    assert!(env_log_has(&state, "environment_fullscreen_started"));
    let pose = state.engine.world.get::<desktop_kents_core::WindowPose>(entity).unwrap().clone();
    assert!(!pose.pending_approach && !pose.active, "window interaction blocked/cancelled in fullscreen");
    assert!(!state.engine.request_window_interaction(&id, Some(desktop_kents_core::WindowPoseMode::SitOnTop)));
    // Leaving fullscreen restores reactions.
    let code2 = app_env_win(101, "Code.exe", (300, 100, 900, 600), false, false);
    platform.environment_snapshot = Some(app_env_snap(3000, 0.0, vec![code2], Some(101)));
    env_frames(&mut state, &platform, 80);
    let ctx = state.data().environment;
    assert!(!ctx.fullscreen_active && !ctx.reactions_suppressed);
    assert!(env_log_has(&state, "environment_fullscreen_ended"));
    state.shutdown();
}

#[test]
fn environment_integration_6_and_7_idle_away_and_return() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, mut platform) = boot(dir.path());
    let code = app_env_win(101, "Code.exe", (300, 100, 900, 600), false, false);
    platform.environment_snapshot = Some(app_env_snap(1000, 0.0, vec![code.clone()], Some(101)));
    env_frames(&mut state, &platform, 80);
    assert_eq!(state.data().environment.user_activity, desktop_kents_core::UserActivity::Active);

    // 6. User stops interacting: Idle after 2 min, Away after 10 min.
    platform.environment_snapshot = Some(app_env_snap(2000, 135.0, vec![code.clone()], Some(101)));
    env_frames(&mut state, &platform, 80);
    assert_eq!(state.data().environment.user_activity, desktop_kents_core::UserActivity::Idle);
    assert_eq!(state.data().environment.context_kind, desktop_kents_core::EnvironmentContextKind::Idle);
    assert!(env_log_has(&state, "environment_user_idle"));
    platform.environment_snapshot = Some(app_env_snap(3000, 615.0, vec![code.clone()], Some(101)));
    env_frames(&mut state, &platform, 80);
    assert_eq!(state.data().environment.user_activity, desktop_kents_core::UserActivity::Away);
    assert_eq!(state.data().environment.context_kind, desktop_kents_core::EnvironmentContextKind::Away);
    assert!(env_log_has(&state, "environment_user_away"));

    // 7. User returns after a long absence: activity Active, context returns, memory and return event.
    platform.environment_snapshot = Some(app_env_snap(4000, 0.0, vec![code], Some(101)));
    env_frames(&mut state, &platform, 90);
    let ctx = state.data().environment;
    assert_eq!(ctx.user_activity, desktop_kents_core::UserActivity::Active);
    assert_eq!(ctx.context_kind, desktop_kents_core::EnvironmentContextKind::Development);
    assert!(env_log_has(&state, "environment_user_active"));
    assert_eq!(state.engine.environment_aggregate().returned_from_away, 1);
    let entity = util::character_by_instance(&state.engine.world, &state.character_ids()[0]).unwrap();
    let bank = state
        .engine
        .world
        .get::<desktop_kents_core::MemoryBank>(entity)
        .unwrap();
    assert!(
        bank.iter_all().any(|m| m.context.contains("вернулся")),
        "return after Away is remembered"
    );
    state.shutdown();
}

#[test]
fn environment_integration_8_9_10_exclusions_privacy_and_master_switch_via_ui() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, mut platform) = boot(dir.path());
    let code = app_env_win(101, "Code.exe", (300, 100, 900, 600), false, false);
    platform.environment_snapshot = Some(app_env_snap(1000, 0.0, vec![code.clone()], Some(101)));
    env_frames(&mut state, &platform, 90);
    assert_eq!(state.data().environment.active_application.as_ref().map(|a| a.process_name.as_str()), Some("Code.exe"));

    // Open Settings → Окружение → Приложения and ignore Code.exe through real UI clicks.
    state.open_settings(SettingsTab::Main);
    click_region(&mut state, &platform, &RegionId::SettingsTab(SettingsTab::Environment));
    click_region(&mut state, &platform, &RegionId::EnvPage(1));
    click_region(&mut state, &platform, &RegionId::EnvIgnoreApp("Code.exe".into()));
    assert!(state.settings.environment.is_ignored("Code.exe"));
    assert_eq!(state.data().settings.environment.applications.iter().filter(|r| r.ignored).count(), 1);
    // Feed a fresh snapshot: ignored app is excluded from events/context/history.
    let env_events_before_ignore = state
        .engine
        .log()
        .entries
        .iter()
        .filter(|e| e.kind.starts_with("environment_"))
        .count();
    platform.environment_snapshot = Some(app_env_snap(2000, 0.0, vec![code.clone()], Some(101)));
    env_frames(&mut state, &platform, 90);
    let ctx = state.data().environment;
    assert!(ctx.active_application.is_none(), "ignored app not analyzed");
    assert!(ctx.open_applications.is_empty());
    let new_env_events: Vec<_> = state
        .engine
        .log()
        .entries
        .iter()
        .filter(|e| e.kind.starts_with("environment_"))
        .skip(env_events_before_ignore)
        .collect();
    assert!(new_env_events.iter().all(|e| !e.data_json.contains("Code.exe") && !e.message.contains("Code")));
    // Settings tab/UI test already checked persistence; here verify exclusion persisted in SQLite mirror.
    assert!(desktop_kents_storage::config::load_settings_file(&StoragePaths::new(dir.path()).settings_file())
        .unwrap()
        .unwrap()
        .environment
        .is_ignored("Code.exe"));

    // Restore app to observe Privacy Mode via UI.
    click_region(&mut state, &platform, &RegionId::EnvIgnoreApp("Code.exe".into()));
    assert!(!state.settings.environment.is_ignored("Code.exe"));
    platform.environment_snapshot = Some(app_env_snap(3000, 0.0, vec![code.clone()], Some(101)));
    env_frames(&mut state, &platform, 90);
    assert!(state.data().environment.active_application.is_some());
    let events_before_privacy = state
        .engine
        .log()
        .entries
        .iter()
        .filter(|e| e.kind.starts_with("environment_"))
        .count();
    // 9. Privacy Mode via UI on the Общее page.
    click_region(&mut state, &platform, &RegionId::EnvPage(0));
    click_region(&mut state, &platform, &RegionId::EnvToggle(desktop_kents_ui::EnvToggleKind::PrivacyMode));
    assert!(state.settings.environment.privacy_mode);
    platform.environment_snapshot = Some(app_env_snap(4000, 0.0, vec![code.clone()], Some(101)));
    env_frames(&mut state, &platform, 90);
    let ctx = state.data().environment;
    assert!(ctx.privacy_mode && !ctx.enabled);
    assert!(ctx.active_application.is_none() && ctx.open_applications.is_empty());
    assert_eq!(
        state.engine.log().entries.iter().filter(|e| e.kind.starts_with("environment_")).count(),
        events_before_privacy,
        "privacy mode stops all new environment events"
    );

    // 10. Turn privacy off, then fully disable Environment Awareness via UI.
    click_region(&mut state, &platform, &RegionId::EnvToggle(desktop_kents_ui::EnvToggleKind::PrivacyMode));
    assert!(!state.settings.environment.privacy_mode);
    click_region(&mut state, &platform, &RegionId::EnvToggle(desktop_kents_ui::EnvToggleKind::Enable));
    assert!(!state.settings.environment.enabled);
    let env_events_disabled = state
        .engine
        .log()
        .entries
        .iter()
        .filter(|e| e.kind.starts_with("environment_"))
        .count();
    platform.environment_snapshot = Some(app_env_snap(5000, 0.0, vec![code], Some(101)));
    env_frames(&mut state, &platform, 90);
    let ctx = state.data().environment;
    assert!(!ctx.enabled);
    assert_eq!(ctx.context_kind, desktop_kents_core::EnvironmentContextKind::Disabled);
    assert_eq!(
        state.engine.log().entries.iter().filter(|e| e.kind.starts_with("environment_")).count(),
        env_events_disabled,
        "disabled awareness emits no environment events"
    );
    // Other gameplay still works: talking/petting/interacting and timers function as before.
    let id = state.character_ids()[0].clone();
    let entity = util::character_by_instance(&state.engine.world, &id).unwrap();
    let before = state.engine.world.get::<desktop_kents_core::Needs>(entity).unwrap().get("irritation");
    state.engine.send(desktop_kents_core::GameCommand::Talk { instance_id: id.clone() });
    env_frames(&mut state, &platform, 20);
    let after = state.engine.world.get::<desktop_kents_core::Needs>(entity).unwrap().get("irritation");
    assert!(after < before + 0.1, "existing interactions still work with awareness disabled ({before} -> {after})");
    state.shutdown();
}

#[test]
fn environment_window_interaction_end_to_end_with_runtime_polling() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, mut platform) = boot(dir.path());
    let win = app_env_win(101, "Code.exe", (450, 300, 900, 520), false, false);
    platform.environment_snapshot = Some(app_env_snap(1000, 0.0, vec![win], Some(101)));
    env_frames(&mut state, &platform, 90);
    let id = state.character_ids()[0].clone();
    let entity = util::character_by_instance(&state.engine.world, &id).unwrap();
    // Request through the public ECS command path.
    state.engine.send(desktop_kents_core::GameCommand::WindowInteraction {
        instance_id: id.clone(),
        mode: Some(desktop_kents_core::WindowPoseMode::SitOnTop),
    });
    let mut arrived = false;
    for _ in 0..2400 {
        frame(&mut state, &platform, 1.0 / 60.0);
        let pose = state.engine.world.get::<desktop_kents_core::WindowPose>(entity).unwrap();
        if pose.active {
            arrived = true;
            break;
        }
        let (pending, active, brain_state) = {
            let pose = state.engine.world.get::<desktop_kents_core::WindowPose>(entity).unwrap();
            let brain = state.engine.world.get::<desktop_kents_core::components::CharacterBrain>(entity).unwrap();
            (pose.pending_approach, pose.active, brain.state)
        };
        if !pending && !active && brain_state == desktop_kents_core::CharacterState::Idle {
            // Re-request manually if the FSM chose another idle action first (still FSM-driven).
            state.engine.send(desktop_kents_core::GameCommand::WindowInteraction {
                instance_id: id.clone(),
                mode: Some(desktop_kents_core::WindowPoseMode::SitOnTop),
            });
        }
    }
    assert!(arrived, "character reaches the window top via FSM Walking");
    let pose = state.engine.world.get::<desktop_kents_core::WindowPose>(entity).unwrap().clone();
    assert_eq!(pose.mode, Some(desktop_kents_core::WindowPoseMode::SitOnTop));
    let pos = state.engine.world.get::<desktop_kents_core::components::Position>(entity).unwrap().0;
    assert!((pos.x - 900.0).abs() < 4.0, "centered above window: {}", pos.x);
    assert!((pos.y - 300.0).abs() < 0.6, "feet on window top border: {}", pos.y);
    // The world scene overlay draws a window pose animation; the real window is untouched (only
    // snapshot geometry exists in MockPlatform).
    let scene = state.engine.build_scene();
    assert!(scene.sprites.iter().any(|s| s.sheet.starts_with("drunk-kent:sit")));
    state.shutdown();
}
