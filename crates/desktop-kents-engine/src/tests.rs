//! Engine integration tests: every test drives the real Bevy ECS world through the same
//! `step_world` pipeline the application uses, with a deterministic RNG seed.

use crate::layout;
use crate::resources::{Definitions, HitTarget, PointerDown, PointerUp};
use crate::util::{self, SpawnItem};
use crate::*;
use bevy_ecs::entity::Entity;
use desktop_kents_characters::{builtin_registry, kent_pack};
use desktop_kents_core::characters::CharacterRegistry;
use desktop_kents_core::components::{
    CharacterBrain, CharacterIdentity, FakeIcon, Item, ItemLifecycle, ItemSource, PendingDrink,
    PendingDrinkPhase, Position, WalkPurpose,
};
use desktop_kents_core::geometry::{Vec2, WorkArea};
use desktop_kents_core::needs::Needs;
use desktop_kents_core::save::{ItemSave, SaveError, TimerSave, WorldSave};
use desktop_kents_core::settings::BreakFrequency;
use desktop_kents_core::state::{CharacterState, SpeechTone};
use desktop_kents_core::{GameCommand, GameSettings, WorldGeometry};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Floor line of the default test geometry: 1040 - 6 * 2.
const FLOOR: f32 = 1028.0;

fn base_geometry() -> WorldGeometry {
    WorldGeometry::from_work_areas(vec![WorkArea::new(0.0, 0.0, 1920.0, 1040.0)], 2.0)
}

fn test_settings() -> GameSettings {
    GameSettings {
        auto_break_offers: false,
        ..GameSettings::default()
    }
}

fn world_with(settings: GameSettings, geometry: WorldGeometry, seed: u64) -> GameWorld {
    GameWorld::new(
        builtin_registry().expect("builtin registry"),
        geometry,
        settings,
        Some(seed),
    )
}

fn test_world(seed: u64) -> GameWorld {
    world_with(test_settings(), base_geometry(), seed)
}

fn spawn(world: &mut GameWorld, x: f32) -> Entity {
    world
        .spawn_character_now("drunk-kent", Some(x))
        .expect("spawn character")
}

#[track_caller]
fn spawn_ok(world: &mut GameWorld, x: f32) -> Entity {
    match world.spawn_character_now("drunk-kent", Some(x)) {
        Some(e) => e,
        None => panic!("character pack 'drunk-kent' must be registered"),
    }
}

fn brain(world: &GameWorld, e: Entity) -> CharacterBrain {
    world.world.get::<CharacterBrain>(e).expect("brain").clone()
}

fn needs(world: &GameWorld, e: Entity) -> Needs {
    world.world.get::<Needs>(e).expect("needs").clone()
}

fn pos(world: &GameWorld, e: Entity) -> Vec2 {
    world.world.get::<Position>(e).expect("position").0
}

fn id_of(world: &GameWorld, e: Entity) -> String {
    world
        .world
        .get::<CharacterIdentity>(e)
        .expect("identity")
        .instance_id
        .clone()
}

fn set_brain(world: &mut GameWorld, e: Entity, f: impl FnOnce(&mut CharacterBrain)) {
    let mut b = world.world.get_mut::<CharacterBrain>(e).expect("brain");
    f(&mut b);
}

fn set_need(world: &mut GameWorld, e: Entity, need: &str, value: f32) {
    util::set_need(&mut world.world, e, need, value);
}

fn steps(world: &mut GameWorld, n: u32) {
    for _ in 0..n {
        world.step_once();
    }
}

fn step_until(world: &mut GameWorld, max_secs: f32, mut pred: impl FnMut(&GameWorld) -> bool) -> bool {
    let max_steps = (max_secs * 60.0).ceil() as u32 + 2;
    for _ in 0..max_steps {
        if pred(world) {
            return true;
        }
        world.step_once();
    }
    pred(world)
}

fn count_events(world: &GameWorld, kind: &str) -> usize {
    world.log().entries.iter().filter(|e| e.kind == kind).count()
}

fn has_event(world: &GameWorld, kind: &str) -> bool {
    count_events(world, kind) > 0
}

fn events_json(world: &GameWorld, kind: &str) -> Vec<serde_json::Value> {
    world
        .log()
        .entries
        .iter()
        .filter(|e| e.kind == kind)
        .map(|e| serde_json::from_str(&e.data_json).expect("event json"))
        .collect()
}

fn items_with_def(world: &GameWorld, def_id: &str) -> Vec<Entity> {
    util::item_entities(&world.world)
        .into_iter()
        .filter(|e| {
            world
                .world
                .get::<Item>(*e)
                .map(|i| i.def_id == def_id)
                .unwrap_or(false)
        })
        .collect()
}

fn selectable_states() -> [CharacterState; 7] {
    [
        CharacterState::Idle,
        CharacterState::Walking,
        CharacterState::Sleeping,
        CharacterState::Resting,
        CharacterState::Begging,
        CharacterState::Playing,
        CharacterState::Working,
    ]
}

/// Clears speech bubbles and phrase cooldowns so a test can observe the next phrase directly.
fn quiet(world: &mut GameWorld, e: Entity) {
    set_brain(world, e, |b| {
        b.clear_bubbles();
        b.global_phrase_cooldown = 0.0;
        b.phrase_cooldowns.clear();
        b.last_phrase = None;
    });
}

/// Disables random decision making: the character stays in `Idle` indefinitely.
fn freeze_idle(world: &mut GameWorld, e: Entity) {
    set_brain(world, e, |b| {
        b.decision_timer = 1.0e9;
        b.work_roll_timer = 1.0e9;
        b.idle_mutter_timer = 1.0e9;
        b.prank_timer = 1.0e9;
    });
}

/// Puts huge cooldowns on every selectable option except `allowed`, so the next decision can only
/// pick one of the allowed options.
fn force_only(world: &mut GameWorld, e: Entity, allowed: &[CharacterState]) {
    set_brain(world, e, |b| {
        b.state_cooldowns.clear();
        for s in selectable_states() {
            if !allowed.contains(&s) {
                b.state_cooldowns.insert(s, 1.0e9);
            }
        }
        b.decision_timer = 0.001;
        b.recent_options.clear();
        b.work_roll_timer = 1.0e9;
        b.idle_mutter_timer = 1.0e9;
        b.prank_timer = 1.0e9;
    });
}

/// Replaces the registry definitions with a copy of the Kent pack whose prank weights contain only
/// `key`, making prank selection deterministic.
fn force_prank_only(world: &mut GameWorld, key: &str) {
    let mut pack = kent_pack().expect("kent pack");
    pack.definition.behavior.pranks.weights = BTreeMap::from([(key.to_string(), 1.0)]);
    let mut registry = CharacterRegistry::new();
    registry.register_pack(pack).expect("modified pack registers");
    world.world.resource_mut::<Definitions>().0 = Arc::new(registry);
}

fn all_character_texts(world: &GameWorld, e: Entity) -> Vec<String> {
    let b = brain(world, e);
    let mut out = Vec::new();
    if let Some(bubble) = b.bubble {
        out.push(bubble.text);
    }
    for bubble in b.bubble_queue {
        out.push(bubble.text);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Lifecycle, timing, pause
// ---------------------------------------------------------------------------------------------

#[test]
fn spawn_places_character_on_floor_and_greets() {
    let mut w = test_world(1);
    let e = spawn_ok(&mut w, 960.0);
    assert_eq!(pos(&w, e), Vec2::new(960.0, FLOOR));
    let b = brain(&w, e);
    assert_eq!(b.state, CharacterState::Idle);
    let bubble = b.bubble.expect("greeting bubble");
    assert!(!bubble.text.is_empty());
    assert_eq!(bubble.tone, SpeechTone::Happy);
    // Events are drained into the EventLog at the end of a fixed step.
    w.step_once();
    assert!(has_event(&w, "character_spawned"));

    let scene = w.build_scene();
    assert!(scene.sprites.iter().any(|s| s.sheet == "ui:bin"));
    assert!(scene.sprites.iter().any(|s| s.sheet == "drunk-kent:idle"));
    assert_eq!(scene.bubbles.len(), 1);

    // A second character gets a unique name and the same floor line.
    let e2 = w.spawn_character_now("drunk-kent", None).unwrap();
    let name2 = w.world.get::<CharacterIdentity>(e2).unwrap().name.clone();
    assert_eq!(name2, "Кент 2");
    assert_eq!(pos(&w, e2).y, FLOOR);
    assert!(util::character_entities(&w.world).len() == 2);
    // Unknown packs are rejected without spawning anything.
    assert!(w.spawn_character_now("ghost", Some(100.0)).is_none());
}

#[test]
fn advance_is_fixed_step_and_respects_pause() {
    let mut w = test_world(2);
    assert_eq!(w.advance(1.0 / 60.0), 1);
    let second = w.advance(0.1);
    assert!((5..=6).contains(&second), "unexpected step count {second}");
    assert_eq!(w.step_count, 1 + second as u64);

    w.set_paused(true);
    assert_eq!(w.advance(0.1), 0);
    assert!(w.is_paused());
    w.set_paused(false);

    let steps_run = w.advance(10.0);
    assert!(steps_run >= 14 && steps_run <= MAX_STEPS_PER_ADVANCE);
    assert_eq!(w.step_count, 1 + second as u64 + steps_run as u64);
    assert_eq!(w.advance(f32::NAN), 0);
    assert_eq!(w.advance(-1.0), 0);
    assert_eq!(w.advance(0.0), 0);

    // `run_for` ignores pause (tests/tooling).
    w.set_paused(true);
    let ran = w.run_for(1.0);
    assert_eq!(ran, 60);
}

// ---------------------------------------------------------------------------------------------
// Drinking flow
// ---------------------------------------------------------------------------------------------

#[test]
fn full_drink_flow_creates_waste_and_updates_stats() {
    let mut w = test_world(3);
    let e = spawn_ok(&mut w, 600.0);
    freeze_idle(&mut w, e);
    let id = id_of(&w, e);
    let before = needs(&w, e);

    w.send(GameCommand::GiveDrink {
        instance_id: id.clone(),
        item_def: "vodka".into(),
    });
    w.step_once();

    let items = items_with_def(&w, "vodka");
    assert_eq!(items.len(), 1);
    let b = brain(&w, e);
    assert_eq!(b.state, CharacterState::Walking);
    assert_eq!(b.walk_purpose, WalkPurpose::FetchDrink);
    assert!(b.pending_drink.is_some());
    assert!(has_event(&w, "item_created"));
    assert_eq!(
        events_json(&w, "character_interacted").last().unwrap()["kind"],
        "give_drink"
    );

    assert!(
        step_until(&mut w, 25.0, |w| count_events(w, "drink_consumed") == 1),
        "vodka should be consumed"
    );
    let after = needs(&w, e);
    assert_eq!(after.total_drinks, before.total_drinks + 1);
    assert!(
        after.get("alcohol") >= before.get("alcohol") + 41.5,
        "alcohol should rise by 42: {} -> {}",
        before.get("alcohol"),
        after.get("alcohol")
    );
    assert!(after.get("irritation") <= 1.0);
    let consumed = events_json(&w, "drink_consumed");
    assert_eq!(consumed[0]["drink"], "vodka");
    assert_eq!(consumed[0]["alcoholic"], true);
    assert_eq!(consumed[0]["total_drinks"], 1);
    assert_eq!(events_json(&w, "sound").last().unwrap()["cue"], "gulp");
    assert!(count_events(&w, "item_picked_up") == 1);
    assert!(count_events(&w, "item_consumed") == 1);

    // The drink becomes an empty bottle; the character is idle with no pending drink.
    assert!(items_with_def(&w, "vodka").is_empty());
    let waste = items_with_def(&w, "empty_bottle_vodka");
    assert_eq!(waste.len(), 1);
    let b = brain(&w, e);
    assert!(b.pending_drink.is_none());
    assert_eq!(b.state, CharacterState::Idle);
    assert_eq!(b.drink_queue.len(), 0);

    // The bottle lands on the floor under gravity, rests for AUTO_TRASH_DELAY_SECS and then
    // flies into the trash bin on its own (no dragging needed).
    w.run_for(0.6);
    let item = w.world.get::<Item>(waste[0]).expect("bottle is still resting on the floor");
    assert!(item.is_active(), "bottle rests before the auto-trash delay elapses");
    assert!(item.on_ground);
    let p = pos(&w, waste[0]);
    assert!((p.y - FLOOR).abs() < 0.01, "bottle rests on floor, y={}", p.y);
    assert!(
        step_until(&mut w, 3.0, |w| has_event(w, "item_trashed")),
        "the empty bottle must fly to the bin by itself"
    );
    assert!(w
        .world
        .get::<Item>(waste[0])
        .is_none_or(|it| matches!(it.lifecycle, ItemLifecycle::BeingTrashed { .. })));
    w.run_for(0.6);
    assert!(items_with_def(&w, "empty_bottle_vodka").is_empty(), "trashed bottle despawns");
}

#[test]
fn interrupted_consuming_respawns_single_item_without_loss_or_duplication() {
    let mut w = test_world(4);
    let e = spawn_ok(&mut w, 600.0);
    freeze_idle(&mut w, e);
    let id = id_of(&w, e);

    w.send(GameCommand::GiveDrink {
        instance_id: id.clone(),
        item_def: "beer".into(),
    });
    w.step_once();
    assert!(
        step_until(&mut w, 15.0, |w| {
            brain(w, e)
                .pending_drink
                .as_ref()
                .is_some_and(|p| p.phase == PendingDrinkPhase::Consuming)
                && brain(w, e).state == CharacterState::Drinking
        }),
        "beer should be picked up and start being consumed"
    );
    // The floor item is gone while it is being consumed.
    assert!(items_with_def(&w, "beer").is_empty());

    // Relocating the character interrupts the consumption.
    w.send(GameCommand::MoveCharacter {
        instance_id: id.clone(),
        x: 300.0,
    });
    w.step_once();

    let p = pos(&w, e);
    assert_eq!(p.x, 300.0);
    assert!((p.y - FLOOR).abs() < 0.01);
    let b = brain(&w, e);
    assert!(b.pending_drink.is_none());
    assert_eq!(b.state, CharacterState::Idle);
    let id_events = events_json(&w, "drink_interrupted");
    assert_eq!(id_events.len(), 1);
    assert_eq!(id_events[0]["reason"], "moved");
    assert_eq!(id_events[0]["drink"], "beer");
    assert_eq!(needs(&w, e).total_drinks, 0);
    // Exactly one beer item returned to the floor.
    assert_eq!(items_with_def(&w, "beer").len(), 1);

    w.run_for(2.0);
    assert_eq!(items_with_def(&w, "beer").len(), 1);
    assert_eq!(count_events(&w, "drink_consumed"), 0);

    // A second beer is given and consumed; the leftover one is untouched, nothing is duplicated.
    w.send(GameCommand::GiveDrink {
        instance_id: id.clone(),
        item_def: "beer".into(),
    });
    assert!(
        step_until(&mut w, 25.0, |w| count_events(w, "drink_consumed") == 1),
        "second beer should be consumed"
    );
    assert_eq!(needs(&w, e).total_drinks, 1);
    assert_eq!(items_with_def(&w, "beer").len(), 1);
    assert_eq!(items_with_def(&w, "empty_bottle_beer").len(), 1);
}

#[test]
fn remove_character_during_consuming_respawns_item_and_clears_links() {
    let mut w = test_world(5);
    let e = spawn_ok(&mut w, 600.0);
    freeze_idle(&mut w, e);
    let id = id_of(&w, e);

    w.send(GameCommand::GiveDrink {
        instance_id: id.clone(),
        item_def: "cola".into(),
    });
    assert!(
        step_until(&mut w, 15.0, |w| {
            brain(w, e)
                .pending_drink
                .as_ref()
                .is_some_and(|p| p.phase == PendingDrinkPhase::Consuming)
        }),
        "cola should start being consumed"
    );

    w.send(GameCommand::RemoveCharacter {
        instance_id: id.clone(),
    });
    w.step_once();
    assert!(util::character_entities(&w.world).is_empty());
    assert!(has_event(&w, "character_removed"));
    let ev = events_json(&w, "drink_interrupted");
    assert_eq!(ev.last().unwrap()["reason"], "character_removed");
    let cola = items_with_def(&w, "cola");
    assert_eq!(cola.len(), 1, "held drink must be put back on the floor");
    let item = w.world.get::<Item>(cola[0]).unwrap();
    assert!(item.given_for.is_none());

    // Respawning yields a fresh character with a new instance id.
    let e2 = spawn_ok(&mut w, 500.0);
    let id2 = id_of(&w, e2);
    assert_ne!(id, id2);
    assert_eq!(w.world.get::<CharacterIdentity>(e2).unwrap().name, "Кент");

    // `given_for` links are cleared when the linked character is removed while the item is placed.
    let id3 = id2.clone();
    // Wait: the leftover cola is not linked; give a fresh drink and remove during the seek phase.
    w.send(GameCommand::GiveDrink {
        instance_id: id3.clone(),
        item_def: "water".into(),
    });
    w.step_once();
    let water = items_with_def(&w, "water");
    assert_eq!(water.len(), 1);
    assert_eq!(
        w.world.get::<Item>(water[0]).unwrap().given_for.as_deref(),
        Some(id3.as_str())
    );
    w.send(GameCommand::RemoveCharacter { instance_id: id3 });
    w.step_once();
    assert!(w.world.get::<Item>(water[0]).unwrap().given_for.is_none());
    assert_eq!(items_with_def(&w, "water").len(), 1);
}

// ---------------------------------------------------------------------------------------------
// Pointer: drag & drop, trash bin, character click
// ---------------------------------------------------------------------------------------------

#[test]
fn placed_drink_can_be_dragged_into_trash_and_interrupts_seeking() {
    let mut w = test_world(6);
    let e = spawn_ok(&mut w, 600.0);
    freeze_idle(&mut w, e);
    let id = id_of(&w, e);
    w.send(GameCommand::GiveDrink {
        instance_id: id,
        item_def: "water".into(),
    });
    w.step_once();
    let item_entity = items_with_def(&w, "water")[0];
    // Let the bottle land in front of the character, but not yet be picked up.
    w.run_for(0.35);
    let b = brain(&w, e);
    assert_eq!(b.state, CharacterState::Walking);
    assert!(b.pending_drink.is_some());

    let geo = w.geometry();
    let p = pos(&w, item_entity);
    let center = layout::item_rect(&geo, p.x, p.y, [10.0, 22.0]).center();
    w.pointer_move(center);
    assert_eq!(w.hit_test(center), Some(HitTarget::Item(item_entity)));
    assert!(w.is_hovering_interactive());

    assert_eq!(w.pointer_down(), PointerDown::Item(item_entity));
    assert!(w.is_dragging());
    let trash_center = layout::trash_drop_rect(&geo).center();
    w.pointer_move(trash_center);
    assert_eq!(w.pointer_up(), PointerUp::ItemDropped { entity: item_entity, trashed: true });

    assert!(matches!(
        w.world.get::<Item>(item_entity).unwrap().lifecycle,
        ItemLifecycle::BeingTrashed { .. }
    ));
    // Events emitted by pointer input are logged on the next fixed step; the trash animation
    // (TRASH_ANIM_SECS) is much longer than one 1/60 s step.
    w.step_once();
    assert!(has_event(&w, "item_trashed"));
    assert_eq!(events_json(&w, "sound").last().unwrap()["cue"], "trash");

    // The character notices the drink is gone: interruption, not a stuck pending drink.
    steps(&mut w, 3);
    let b = brain(&w, e);
    assert!(b.pending_drink.is_none());
    assert_eq!(b.state, CharacterState::Idle);
    let ev = events_json(&w, "drink_interrupted");
    assert_eq!(ev.last().unwrap()["reason"], "trashed");

    // Trash animation finishes and the item is despawned.
    w.run_for(0.6);
    assert!(util::item_entities(&w.world).is_empty());
}

#[test]
fn drag_drop_normal_item_and_character_click() {
    let mut w = test_world(7);
    let e = spawn_ok(&mut w, 1500.0);
    freeze_idle(&mut w, e);
    let geo = w.geometry();

    // Create a water bottle resting on the floor.
    let (item, _) = util::spawn_item(
        &mut w.world,
        SpawnItem {
            def_id: "water".into(),
            x: 700.0,
            y: FLOOR,
            vx: 0.0,
            vy: 0.0,
            on_ground: true,
            given_for: None,
            source: ItemSource::Manual,
        },
    )
    .unwrap();
    w.step_once();

    let center = layout::item_rect(&geo, 700.0, FLOOR, [10.0, 22.0]).center();
    w.pointer_move(center);
    assert_eq!(w.hit_test(center), Some(HitTarget::Item(item)));
    assert_eq!(w.pointer_down(), PointerDown::Item(item));
    assert!(w.is_dragging());

    // Drag it up into the air and release.
    w.pointer_move(Vec2::new(820.0, 380.0));
    let scene = w.build_scene();
    assert!(scene.sprites.iter().any(|s| s.sheet == "drunk-kent:sprites/items/water.png"));
    assert_eq!(w.pointer_up(), PointerUp::ItemDropped { entity: item, trashed: false });
    assert!(!w.is_dragging());
    let after_drop = pos(&w, item);
    assert!((after_drop.x - 820.0).abs() < 0.01);
    assert!(after_drop.y < FLOOR - 100.0);
    assert!(!w.world.get::<Item>(item).unwrap().on_ground);
    if let Some(bin) = scene.sprites.iter().find(|s| s.sheet == "ui:bin") {
        assert_eq!(bin.z, 50);
    } else {
        panic!("bin always drawn");
    }

    // Physics returns it to the floor.
    w.run_for(2.0);
    let landed = pos(&w, item);
    assert!((landed.y - FLOOR).abs() < 0.01);
    assert!(w.world.get::<Item>(item).unwrap().on_ground);
    assert!(!w.is_dragging());

    // Drag to the trash bin.
    let grab = layout::item_rect(&geo, landed.x, landed.y, [10.0, 22.0]).center();
    w.pointer_move(grab);
    assert_eq!(w.pointer_down(), PointerDown::Item(item));
    w.pointer_move(layout::trash_drop_rect(&geo).center());
    // While dragging a trashable item over the bin, the bin sprite is highlighted.
    let scene = w.build_scene();
    let bin = scene.sprites.iter().find(|s| s.sheet == "ui:bin").unwrap();
    assert!(bin.tint[0] > 1.2);
    assert_eq!(w.pointer_up(), PointerUp::ItemDropped { entity: item, trashed: true });
    w.run_for(0.6);
    assert!(w.world.get::<Item>(item).is_none());

    // Character click: press + release without movement.
    let char_center = layout::character_rect(&geo, 1500.0, FLOOR, 44.0, 44.0).center();
    w.pointer_move(Vec2::new(100.0, 100.0));
    assert_eq!(w.hit_test(Vec2::new(100.0, 100.0)), None);
    assert!(!w.is_hovering_interactive());
    assert_eq!(w.pointer_down(), PointerDown::None);
    assert_eq!(w.pointer_up(), PointerUp::None);

    w.pointer_move(char_center);
    assert_eq!(w.hit_test(char_center), Some(HitTarget::Character(e)));
    assert_eq!(w.pointer_down(), PointerDown::Character(e));
    assert_eq!(w.pointer_up(), PointerUp::CharacterClicked(e));

    // Moving too far between press and release cancels the click.
    w.pointer_down();
    w.pointer_move(Vec2::new(char_center.x + 25.0, char_center.y));
    assert_eq!(w.pointer_up(), PointerUp::None);

    // Cancel pointer mid-drag puts the item back safely.
    w.pointer_move(char_center); // inside the character, not an item -> nothing at (100,100)
    let (item2, _) = util::spawn_item(
        &mut w.world,
        SpawnItem {
            def_id: "cola".into(),
            x: 400.0,
            y: FLOOR,
            vx: 0.0,
            vy: 0.0,
            on_ground: true,
            given_for: None,
            source: ItemSource::Manual,
        },
    )
    .unwrap();
    w.step_once();
    let grab2 = layout::item_rect(&geo, 400.0, FLOOR, [10.0, 22.0]).center();
    w.pointer_move(grab2);
    assert_eq!(w.pointer_down(), PointerDown::Item(item2));
    w.pointer_move(Vec2::new(500.0, 300.0));
    w.cancel_pointer();
    assert!(!w.is_dragging());
    let cancelled = w.world.get::<Item>(item2).unwrap();
    assert!(!cancelled.dragged);
    w.run_for(2.0);
    assert!(w.world.get::<Item>(item2).unwrap().on_ground);
    assert!((pos(&w, item2).y - FLOOR).abs() < 0.01);
}

// ---------------------------------------------------------------------------------------------
// Behavior: pranks, work, sleep, begging, needs
// ---------------------------------------------------------------------------------------------

fn make_angry(world: &mut GameWorld, e: Entity) {
    freeze_idle(world, e);
    set_need(world, e, "irritation", 100.0);
    world.step_once();
    assert_eq!(brain(world, e).state, CharacterState::Angry);
    assert!(has_event(world, "character_angry"));
}

#[test]
fn prank_fake_icons_are_virtual_ttl_limited_and_expire() {
    let mut w = test_world(8);
    let e = spawn_ok(&mut w, 900.0);
    make_angry(&mut w, e);
    force_prank_only(&mut w, "fake_icons");

    let items_before = util::item_entities(&w.world).len();
    // The prank fires on the next Angry tick.
    set_brain(&mut w, e, |b| b.prank_timer = 0.001);
    w.step_once();
    let icons = util::entities_with::<FakeIcon>(&w.world);
    assert!(!icons.is_empty(), "at least one fake icon must be spawned");
    assert!(icons.len() <= 2);
    let ev = events_json(&w, "prank_performed");
    assert_eq!(ev.last().unwrap()["prank"], "fake_icons");
    assert!(has_event(&w, "virtual_icons_spawned"));
    // Pranks never create real items or touch anything outside the overlay.
    assert_eq!(util::item_entities(&w.world).len(), items_before);
    let scene = w.build_scene();
    assert!(scene.sprites.iter().any(|s| s.sheet.starts_with("ui:fake_")));
    assert!(scene
        .texts
        .iter()
        .any(|t| !t.text.is_empty() && t.shadow));

    // Further pranks respect the pack's `max_fake_icons` cap.
    for _ in 0..8 {
        set_brain(&mut w, e, |b| b.prank_timer = 0.001);
        w.step_once();
    }
    let icons = util::entities_with::<FakeIcon>(&w.world);
    assert!(
        (1..=5).contains(&icons.len()),
        "fake icon count {} should stay within max_fake_icons = 5",
        icons.len()
    );

    // All fake icons vanish after their TTL (6..10 s); the character stays Angry.
    set_brain(&mut w, e, |b| {
        b.prank_timer = 1.0e9;
        let _ = &b;
    });
    w.run_for(10.2);
    assert!(util::entities_with::<FakeIcon>(&w.world).is_empty());
    assert_eq!(brain(&w, e).state, CharacterState::Angry);
    assert_eq!(count_events(&w, "drink_consumed"), 0);
}

#[test]
fn prank_lying_bubble_storm_bottles_and_litter() {
    let mut w = test_world(9);
    let e = spawn_ok(&mut w, 900.0);
    make_angry(&mut w, e);
    let reg = builtin_registry().unwrap();
    let pranks = reg.pack("drunk-kent").unwrap().definition.behavior.pranks.clone();

    // --- lie_down -----------------------------------------------------------------------------
    force_prank_only(&mut w, "lie_down");
    set_brain(&mut w, e, |b| b.prank_timer = 0.001);
    w.step_once();
    let b = brain(&w, e);
    assert!(b.prank_lie_timer > 0.5);
    assert_eq!(
        events_json(&w, "prank_performed").last().unwrap()["prank"],
        "lie_down"
    );
    let scene = w.build_scene();
    assert!(
        scene.sprites.iter().any(|s| s.sheet == "drunk-kent:lying"),
        "lying prank must override the angry animation"
    );
    set_brain(&mut w, e, |b| b.prank_timer = 1.0e9);
    w.run_for(8.5);
    assert_eq!(brain(&w, e).prank_lie_timer, 0.0);
    assert_eq!(brain(&w, e).state, CharacterState::Angry);
    let scene = w.build_scene();
    assert!(scene.sprites.iter().any(|s| s.sheet == "drunk-kent:angry"));

    // --- bubble_storm -------------------------------------------------------------------------
    force_prank_only(&mut w, "bubble_storm");
    set_brain(&mut w, e, |b| b.prank_timer = 0.001);
    w.step_once();
    let b = brain(&w, e);
    let bubble_count = usize::from(b.bubble.is_some()) + b.bubble_queue.len();
    assert!((3..=5).contains(&bubble_count), "storm produced {bubble_count} bubbles");
    for text in all_character_texts(&w, e) {
        assert!(pranks.bubble_texts.contains(&text), "unexpected storm text {text}");
    }
    assert_eq!(
        events_json(&w, "prank_performed").last().unwrap()["prank"],
        "bubble_storm"
    );

    // --- move_bottle --------------------------------------------------------------------------
    let (bottle, _) = util::spawn_item(
        &mut w.world,
        SpawnItem {
            def_id: "empty_bottle_beer".into(),
            x: 400.0,
            y: FLOOR,
            vx: 0.0,
            vy: 0.0,
            on_ground: true,
            given_for: None,
            source: ItemSource::Manual,
        },
    )
    .unwrap();
    w.step_once();
    assert_eq!(w.world.get::<desktop_kents_core::components::Velocity>(bottle).unwrap().0, Vec2::ZERO);
    force_prank_only(&mut w, "move_bottle");
    set_brain(&mut w, e, |b| b.prank_timer = 0.001);
    w.step_once();
    let v = w.world.get::<desktop_kents_core::components::Velocity>(bottle).unwrap().0;
    assert!(v.length() > 10.0, "bottle must be kicked, velocity = {v:?}");
    let ev = events_json(&w, "prank_performed");
    assert_eq!(ev.last().unwrap()["prank"], "move_bottle");
    let item = w.world.get::<Item>(bottle).unwrap();
    assert!(item.is_active(), "kicked bottle stays a normal item");

    // --- litter -------------------------------------------------------------------------------
    force_prank_only(&mut w, "litter");
    set_brain(&mut w, e, |b| b.prank_timer = 0.001);
    w.step_once();
    let litter = items_with_def(&w, "crumpled_paper");
    assert!((1..=2).contains(&litter.len()));
    for item_e in &litter {
        let item = w.world.get::<Item>(*item_e).unwrap();
        assert_eq!(item.source, ItemSource::Prank);
    }
    let ev = events_json(&w, "prank_performed");
    assert_eq!(ev.last().unwrap()["prank"], "litter");
    // The litter lands, rests for a moment and then flies into the bin automatically.
    w.run_for(0.6);
    let trashed_before = count_events(&w, "item_trashed");
    for item_e in &litter {
        let item = w.world.get::<Item>(*item_e).expect("litter is still resting on the floor");
        assert!(item.is_active(), "litter rests before its auto-trash timer");
        assert!(item.on_ground);
    }
    w.run_for(2.5);
    for item_e in &litter {
        assert!(w.world.get::<Item>(*item_e).is_none(), "litter was trashed and despawned");
    }
    assert!(
        count_events(&w, "item_trashed") >= trashed_before + litter.len(),
        "each piece of litter logs item_trashed when it flies to the bin"
    );
}

#[test]
fn work_refusal_and_completion() {
    let mut w = test_world(11);
    let e = spawn_ok(&mut w, 800.0);
    freeze_idle(&mut w, e);
    set_need(&mut w, e, "energy", 80.0);
    set_need(&mut w, e, "irritation", 62.0);
    set_need(&mut w, e, "work_desire", 80.0);
    set_need(&mut w, e, "satiety", 80.0);
    set_need(&mut w, e, "hydration", 80.0);

    // 1. Working is available (desire >= 40, energy >= 25, irritation <= 65) but irritation > 60
    //    makes the character refuse.
    force_only(&mut w, e, &[CharacterState::Working]);
    steps(&mut w, 3);
    assert_eq!(brain(&w, e).state, CharacterState::Idle);
    assert_eq!(count_events(&w, "refused_work"), 1);
    let n = needs(&w, e);
    assert!((n.get("work_desire") - 12.0).abs() < 0.01, "desire = {}", n.get("work_desire"));
    assert!(brain(&w, e).state_cooldowns.get(&CharacterState::Working).copied().unwrap_or(0.0) > 20.0);
    let b = brain(&w, e);
    let texts = all_character_texts(&w, e);
    assert!(
        texts.iter().any(|t| t == "refuse_work" || !t.is_empty()),
        "a phrase must be shown"
    );
    assert_eq!(b.last_phrase.is_some(), true);

    // 2. Without enough desire the option is filtered out entirely: no refusal event.
    set_need(&mut w, e, "irritation", 30.0);
    set_need(&mut w, e, "work_desire", 10.0);
    force_only(&mut w, e, &[CharacterState::Working]);
    steps(&mut w, 3);
    assert_eq!(brain(&w, e).state, CharacterState::Idle);
    assert_eq!(count_events(&w, "refused_work"), 1);

    // 3. Calm and rested: the character works and completes the task.
    set_need(&mut w, e, "energy", 89.0);
    set_need(&mut w, e, "irritation", 50.0);
    set_need(&mut w, e, "work_desire", 80.0);
    force_only(&mut w, e, &[CharacterState::Working]);
    steps(&mut w, 3);
    assert_eq!(brain(&w, e).state, CharacterState::Working, "should start working");
    assert!(step_until(&mut w, 22.0, |w| brain(w, e).state == CharacterState::Idle));
    assert_eq!(count_events(&w, "work_completed"), 1);
    let n = needs(&w, e);
    assert!((n.get("work_desire") - 6.0).abs() < 0.01, "desire after work = {}", n.get("work_desire"));
    let transitions: Vec<(String, String)> = events_json(&w, "character_state_changed")
        .iter()
        .map(|v| {
            (
                v["from"].as_str().unwrap_or("").to_string(),
                v["to"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    assert!(transitions.contains(&("idle".into(), "working".into())));
    assert!(transitions.contains(&("working".into(), "idle".into())));
}

#[test]
fn sleeping_restores_energy() {
    let mut w = test_world(12);
    let e = spawn_ok(&mut w, 800.0);
    freeze_idle(&mut w, e);
    set_need(&mut w, e, "energy", 30.0);
    set_need(&mut w, e, "irritation", 20.0);
    set_need(&mut w, e, "satiety", 80.0);
    set_need(&mut w, e, "hydration", 80.0);
    force_only(&mut w, e, &[CharacterState::Sleeping]);
    steps(&mut w, 2);
    assert_eq!(brain(&w, e).state, CharacterState::Sleeping);
    let before = needs(&w, e).get("energy");
    w.run_for(5.0);
    let after = needs(&w, e).get("energy");
    assert_eq!(brain(&w, e).state, CharacterState::Sleeping);
    assert!(
        after > before + 0.8,
        "sleeping should restore energy: {before} -> {after}"
    );
}

#[test]
fn begging_ignored_adds_irritation_and_a_drink_fulfills_it() {
    // --- ignored --------------------------------------------------------------------------------
    let mut w = test_world(13);
    let e = spawn_ok(&mut w, 800.0);
    freeze_idle(&mut w, e);
    quiet(&mut w, e);
    set_need(&mut w, e, "energy", 80.0);
    set_need(&mut w, e, "irritation", 10.0);
    set_need(&mut w, e, "satiety", 60.0);
    set_need(&mut w, e, "hydration", 60.0);
    force_only(&mut w, e, &[CharacterState::Begging]);
    steps(&mut w, 2);
    let b = brain(&w, e);
    assert_eq!(b.state, CharacterState::Begging);
    assert!(b.begging_episode);
    let bubble = b.bubble.as_ref().expect("begging phrase");
    assert_eq!(bubble.tone, SpeechTone::Begging);
    let before = needs(&w, e).get("irritation");
    let ended = step_until(&mut w, 9.0, |w| brain(w, e).state == CharacterState::Idle);
    assert!(ended, "begging must end by timeout");
    assert_eq!(count_events(&w, "beg_ignored"), 1);
    let after = needs(&w, e).get("irritation");
    assert!(
        after >= before + 7.5,
        "ignored begging adds ~8 irritation: {before} -> {after}"
    );
    let reg = builtin_registry().unwrap();
    let phrases = &reg.pack("drunk-kent").unwrap().definition.phrases;
    let ignored_phrases = phrases.get("beg_ignored").unwrap();
    let texts = all_character_texts(&w, e);
    assert!(
        texts.iter().any(|t| ignored_phrases.contains(t)),
        "beg_ignored phrase must be shown, got {texts:?}"
    );

    // --- fulfilled ------------------------------------------------------------------------------
    let mut w = test_world(14);
    let e = spawn_ok(&mut w, 800.0);
    freeze_idle(&mut w, e);
    quiet(&mut w, e);
    set_need(&mut w, e, "energy", 80.0);
    set_need(&mut w, e, "irritation", 40.0);
    set_need(&mut w, e, "satiety", 60.0);
    set_need(&mut w, e, "hydration", 60.0);
    force_only(&mut w, e, &[CharacterState::Begging]);
    steps(&mut w, 2);
    assert_eq!(brain(&w, e).state, CharacterState::Begging);
    let before = needs(&w, e).get("irritation");
    let id = id_of(&w, e);
    w.send(GameCommand::GiveDrink {
        instance_id: id,
        item_def: "vodka".into(),
    });
    w.step_once();
    let after_give = needs(&w, e).get("irritation");
    assert!(
        before - after_give >= 9.5,
        "giving a drink while begging calms by 10: {before} -> {after_give}"
    );
    assert!(!brain(&w, e).begging_episode);
    assert!(
        step_until(&mut w, 25.0, |w| count_events(w, "drink_consumed") == 1),
        "vodka should be consumed"
    );
    assert_eq!(count_events(&w, "beg_ignored"), 0);
    assert_eq!(needs(&w, e).total_drinks, 1);
}

#[test]
fn needs_thresholds_hysteresis_and_neglect() {
    let mut w = test_world(15);
    let e = spawn_ok(&mut w, 900.0);
    freeze_idle(&mut w, e);
    quiet(&mut w, e);

    // --- threshold with hysteresis ------------------------------------------------------------
    set_need(&mut w, e, "satiety", 40.0);
    w.step_once();
    assert_eq!(count_events(&w, "need_threshold"), 0);
    set_need(&mut w, e, "satiety", 34.9);
    w.step_once();
    let ev = events_json(&w, "need_threshold");
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0]["need"], "satiety");
    assert_eq!(ev[0]["event"], "hungry");
    let reg = builtin_registry().unwrap();
    let hungry_phrases = reg.pack("drunk-kent").unwrap().definition.phrases.get("hungry").unwrap();
    assert!(
        all_character_texts(&w, e).iter().any(|t| hungry_phrases.contains(t)),
        "hungry phrase should be queued/shown"
    );

    // Above threshold but inside hysteresis (<= 35 + 6): stays latched, no new event below.
    set_need(&mut w, e, "satiety", 36.0);
    w.step_once();
    set_need(&mut w, e, "satiety", 40.5);
    w.step_once();
    set_need(&mut w, e, "satiety", 25.0);
    w.step_once();
    assert_eq!(count_events(&w, "need_threshold"), 1);

    // Move clearly above 35 + 6 => re-armed; dropping again triggers a second time.
    set_need(&mut w, e, "satiety", 43.0);
    w.step_once();
    set_need(&mut w, e, "satiety", 30.0);
    w.step_once();
    let ev = events_json(&w, "need_threshold");
    assert_eq!(ev.len(), 2);
    assert_eq!(ev[1]["need"], "satiety");
    assert_eq!(ev[1]["event"], "hungry");

    // --- neglect raises irritation after the grace period --------------------------------------
    set_brain(&mut w, e, |b| b.since_interaction = 255.0);
    set_need(&mut w, e, "irritation", 10.0);
    let before = needs(&w, e).get("irritation");
    w.run_for(60.0);
    assert_eq!(brain(&w, e).state, CharacterState::Idle);
    let after = needs(&w, e).get("irritation");
    let delta = after - before;
    // base -0.2/min + full neglect +2.4/min = +2.2 per minute.
    assert!(
        (delta - 2.2).abs() < 0.12,
        "neglect should add ~2.2 irritation per minute, got {delta}"
    );

    // Within the grace period neglect is not applied yet (only the base -0.2/min).
    let mut w2 = test_world(16);
    let e2 = spawn_ok(&mut w2, 900.0);
    freeze_idle(&mut w2, e2);
    set_need(&mut w2, e2, "irritation", 10.0);
    let before = needs(&w2, e2).get("irritation");
    w2.run_for(60.0);
    let delta = needs(&w2, e2).get("irritation") - before;
    assert!(
        (-0.25..=-0.15).contains(&delta),
        "before the grace period only the base rate applies, got {delta}"
    );
}

#[test]
fn anger_enters_at_high_irritation_and_exits_with_hysteresis() {
    let mut w = test_world(17);
    let e = spawn_ok(&mut w, 800.0);
    freeze_idle(&mut w, e);
    set_need(&mut w, e, "irritation", 80.0);
    w.step_once();
    assert_eq!(brain(&w, e).state, CharacterState::Angry);
    assert_eq!(count_events(&w, "character_angry"), 1);
    let lvl = events_json(&w, "irritation_level_changed");
    assert_eq!(lvl.last().unwrap()["to"], "very_irritated");
    // Angry behaviour: prank timer counts down, no instant prank yet.
    assert!(brain(&w, e).prank_timer > 0.5);
    assert_eq!(count_events(&w, "prank_performed"), 0);

    // Just below the entry threshold (75) but above the exit threshold (55): still Angry.
    set_brain(&mut w, e, |b| b.prank_timer = 1.0e9);
    set_need(&mut w, e, "irritation", 60.0);
    steps(&mut w, 30);
    assert_eq!(brain(&w, e).state, CharacterState::Angry);

    // Below 55: calms down.
    set_need(&mut w, e, "irritation", 54.5);
    assert!(step_until(&mut w, 1.0, |w| brain(w, e).state == CharacterState::Idle));
    let transitions = events_json(&w, "character_state_changed");
    assert!(transitions
        .iter()
        .any(|v| v["from"] == "angry" && v["to"] == "idle"));
    let lvl = events_json(&w, "irritation_level_changed");
    assert_eq!(lvl.last().unwrap()["to"], "irritated");
}

#[test]
fn work_desire_roll_sets_value_in_pack_range() {
    let mut w = test_world(18);
    let e = spawn_ok(&mut w, 800.0);
    freeze_idle(&mut w, e);
    let reg = builtin_registry().unwrap();
    let work = reg.pack("drunk-kent").unwrap().definition.behavior.work.clone();
    let mut saw_want = false;
    let mut saw_no_want = false;
    for _ in 0..30 {
        set_brain(&mut w, e, |b| b.work_roll_timer = 0.001);
        w.step_once();
        let roll = events_json(&w, "work_desire_rolled").last().cloned().unwrap();
        let wants = roll["wants"].as_bool().unwrap();
        let desire = roll["desire"].as_f64().unwrap() as f32;
        if wants {
            saw_want = true;
            assert!((work.want_range[0]..=work.want_range[1]).contains(&desire), "desire {desire}");
        } else {
            saw_no_want = true;
            assert!(
                (work.no_want_range[0]..=work.no_want_range[1]).contains(&desire),
                "desire {desire}"
            );
        }
        let current = needs(&w, e).get("work_desire");
        assert!((current - desire).abs() < 0.01);
    }
    assert!(saw_want && saw_no_want, "30 rolls should include both outcomes");
    let timer = brain(&w, e).work_roll_timer;
    assert!((45.0..=100.0).contains(&timer), "next roll interval {timer}");
}

// ---------------------------------------------------------------------------------------------
// Timers and break offers
// ---------------------------------------------------------------------------------------------

fn offer_world(seed: u64, frequency: BreakFrequency) -> GameWorld {
    let settings = GameSettings {
        break_frequency: frequency,
        auto_break_offers: false,
        ..GameSettings::default()
    };
    world_with(settings, base_geometry(), seed)
}

fn arm_auto_offer(world: &mut GameWorld, e: Entity, cursor_x: f32) {
    freeze_idle(world, e);
    quiet(world, e);
    world.pointer_move(Vec2::new(cursor_x, 300.0));
    let id = id_of(world, e);
    world.send(GameCommand::TriggerAutoOffer { instance_id: id });
    world.step_once();
    assert_eq!(brain(world, e).state, CharacterState::Walking, "offer walk should start");
    assert_eq!(brain(world, e).walk_purpose, WalkPurpose::BreakOffer);
}

#[test]
fn timer_finishes_offer_walks_to_cursor_and_accept_rests() {
    let mut w = offer_world(21, BreakFrequency::Often);
    let e = spawn_ok(&mut w, 960.0);
    freeze_idle(&mut w, e);
    quiet(&mut w, e);
    w.pointer_move(Vec2::new(1300.0, 300.0));

    w.send(GameCommand::StartTimer {
        label: "Отчёт".into(),
        duration_secs: 1.0,
    });
    w.step_once();
    assert_eq!(w.timers().len(), 1);
    assert!(has_event(&w, "timer_started"));
    assert_eq!(events_json(&w, "timer_started")[0]["label"], "Отчёт");

    // After one second the timer finishes, emits TimerFinished and arms an offer.
    assert!(step_until(&mut w, 2.0, |w| {
        w.log().entries.iter().any(|e| e.kind == "timer_finished")
    }));
    assert!(w.timers().is_empty());
    assert_eq!(count_events(&w, "timer_finished"), 1);

    // With "Often" the offer chance is 100%: he walks to the cursor.
    assert!(step_until(&mut w, 0.5, |w| brain(w, e).state == CharacterState::Walking));
    let b = brain(&w, e);
    assert_eq!(b.walk_purpose, WalkPurpose::BreakOffer);
    let offer = b.break_offer.clone().expect("break offer armed");
    assert_eq!(offer.timer_label.as_deref(), Some("Отчёт"));
    assert!((b.walk_target.unwrap() - 1300.0).abs() < 0.01);
    assert!(b.pending_timer_offer.is_none());

    // He arrives and shows the phrase + accept button.
    assert!(
        step_until(&mut w, 4.0, |w| brain(w, e).state == CharacterState::Interacting),
        "should reach the cursor"
    );
    let b = brain(&w, e);
    assert!((b.state_duration - 5.0).abs() < 0.01);
    assert!((pos(&w, e).x - 1300.0).abs() < 1.0);
    assert!((pos(&w, e).y - FLOOR).abs() < 0.01);
    let offered = events_json(&w, "break_offered");
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0]["timer_label"], "Отчёт");
    let reg = builtin_registry().unwrap();
    let phrases = &reg.pack("drunk-kent").unwrap().definition.phrases;
    let offer_phrases = phrases.get("break_offers").expect("break_offers phrases");
    assert!(offer_phrases.contains(&offered[0]["phrase"].as_str().unwrap().to_string()));
    let bubble = b.bubble.clone().expect("offer phrase in a bubble");
    assert!(offer_phrases.contains(&bubble.text));

    // The accept button is clickable exactly where it is drawn.
    let geo = w.geometry();
    let btn = layout::break_button_rect_at(&geo, pos(&w, e), 44.0, 44.0);
    let center = btn.center();
    let scene = w.build_scene();
    assert!(scene.rects.iter().any(|r| r.rect == btn && r.z == scene::Z_BREAK_BUTTON));
    assert!(scene
        .texts
        .iter()
        .any(|t| t.text == layout::BREAK_BUTTON_LABEL && t.z == scene::Z_BREAK_BUTTON_TEXT));
    w.pointer_move(center);
    assert_eq!(w.hit_test(center), Some(HitTarget::BreakButton(e)));
    assert!(w.is_hovering_interactive());
    // Hovering only changes the button tint, not the hit area.
    assert_eq!(w.pointer_down(), PointerDown::BreakButton(e));
    assert_eq!(w.pointer_up(), PointerUp::BreakAccepted(e));

    // Pointer-up emits events immediately; they reach the log on the next fixed step.
    w.step_once();
    let b = brain(&w, e);
    assert_eq!(b.state, CharacterState::Resting);
    assert!(b.break_offer.is_none());
    assert!((b.break_offer_cooldown - 150.0).abs() < 0.05);
    assert!((4.0..=7.5).contains(&b.state_duration));
    let ended = events_json(&w, "break_offer_ended");
    assert_eq!(ended.last().unwrap()["accepted"], true);
    let interacted = events_json(&w, "character_interacted");
    assert_eq!(interacted.last().unwrap()["kind"], "break_offer");
    let phrases_accepted = phrases.get("break_accepted").unwrap();
    assert!(all_character_texts(&w, e)
        .iter()
        .any(|t| phrases_accepted.contains(t)));
    // The button is gone after acceptance.
    assert_ne!(w.hit_test(center), Some(HitTarget::BreakButton(e)));

    // Resting ends on its own and the cooldown blocks immediate re-offers.
    assert!(step_until(&mut w, 9.0, |w| brain(w, e).state != CharacterState::Resting));
    assert!(brain(&w, e).break_offer_cooldown > 100.0);
}

#[test]
fn unanswered_offer_times_out_with_ignored_phrase_and_cooldown() {
    let mut w = offer_world(22, BreakFrequency::Normal);
    let e = spawn_ok(&mut w, 960.0);
    arm_auto_offer(&mut w, e, 1100.0);
    assert!(brain(&w, e).break_offer.as_ref().unwrap().timer_label.is_none());
    assert!(
        step_until(&mut w, 3.0, |w| brain(w, e).state == CharacterState::Interacting),
        "should arrive at the cursor"
    );
    let geo = w.geometry();
    let btn_center = layout::break_button_rect_at(&geo, pos(&w, e), 44.0, 44.0).center();
    assert_eq!(w.hit_test(btn_center), Some(HitTarget::BreakButton(e)));
    // The offer lasts 5 seconds; the character is otherwise frozen.
    assert!(
        step_until(&mut w, 6.0, |w| brain(w, e).state == CharacterState::Idle),
        "offer must time out"
    );
    let b = brain(&w, e);
    assert!(b.break_offer.is_none());
    assert!((b.break_offer_cooldown - 300.0).abs() < 1.0);
    let ended = events_json(&w, "break_offer_ended");
    assert_eq!(ended.last().unwrap()["accepted"], false);
    let reg = builtin_registry().unwrap();
    let phrases = &reg.pack("drunk-kent").unwrap().definition.phrases;
    let ignored = phrases.get("break_ignored").unwrap();
    assert!(
        all_character_texts(&w, e).iter().any(|t| ignored.contains(t)),
        "break_ignored phrase must be said after a timeout"
    );
    assert_ne!(w.hit_test(btn_center), Some(HitTarget::BreakButton(e)));
    // No second offer fires while the cooldown is active.
    let offers_before = count_events(&w, "break_offered");
    steps(&mut w, 60);
    assert_eq!(offers_before, 1);
    assert_eq!(count_events(&w, "break_offered"), offers_before);
}

#[test]
fn giving_a_drink_cancels_an_active_offer_and_satisfies_it() {
    let mut w = offer_world(23, BreakFrequency::Normal);
    let e = spawn_ok(&mut w, 900.0);
    arm_auto_offer(&mut w, e, 1020.0);
    assert!(step_until(&mut w, 3.0, |w| brain(w, e).state == CharacterState::Interacting));
    let id = id_of(&w, e);
    w.send(GameCommand::GiveDrink {
        instance_id: id,
        item_def: "vodka".into(),
    });
    w.step_once();
    let ended = events_json(&w, "break_offer_ended");
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0]["accepted"], false);
    let b = brain(&w, e);
    assert!(b.break_offer.is_none());
    assert!((b.break_offer_cooldown - 300.0).abs() < 0.01);
    assert_eq!(b.state, CharacterState::Walking);
    assert_eq!(b.walk_purpose, WalkPurpose::FetchDrink);
    assert!(b.pending_drink.is_some());
    assert!(
        step_until(&mut w, 25.0, |w| count_events(w, "drink_consumed") == 1),
        "vodka should be consumed after the offer was cancelled"
    );
    assert_eq!(needs(&w, e).total_drinks, 1);
}

#[test]
fn timer_offer_is_skipped_while_no_character_is_available() {
    let mut w = offer_world(24, BreakFrequency::Often);
    let e = spawn_ok(&mut w, 900.0);
    freeze_idle(&mut w, e);
    let id = id_of(&w, e);
    w.send(GameCommand::GiveDrink {
        instance_id: id,
        item_def: "vodka".into(),
    });
    w.step_once();
    assert!(brain(&w, e).pending_drink.is_some());
    w.send(GameCommand::StartTimer {
        label: "Чай".into(),
        duration_secs: 0.5,
    });
    w.run_for(0.7);
    assert!(has_event(&w, "timer_finished"));
    assert!(
        brain(&w, e).pending_timer_offer.is_none(),
        "busy characters must not receive a timer offer"
    );
    assert_eq!(count_events(&w, "break_offered"), 0);
    assert_eq!(count_events(&w, "break_offer_ended"), 0);
    // And the drink still completes normally.
    assert!(step_until(&mut w, 25.0, |w| count_events(w, "drink_consumed") == 1));
}

// ---------------------------------------------------------------------------------------------
// Social interactions, queue cap, settings
// ---------------------------------------------------------------------------------------------

#[test]
fn talk_pet_and_feed_apply_effects_phrases_and_reaction_state() {
    let mut w = test_world(31);
    let e = spawn_ok(&mut w, 800.0);
    freeze_idle(&mut w, e);
    let id = id_of(&w, e);
    // Make sure a smooth baseline: full-ish needs, mid irritation.
    set_need(&mut w, e, "satiety", 40.0);
    set_need(&mut w, e, "hydration", 50.0);
    set_need(&mut w, e, "energy", 50.0);
    set_need(&mut w, e, "irritation", 40.0);
    set_need(&mut w, e, "work_desire", 30.0);
    set_need(&mut w, e, "alcohol", 0.0);

    // Feed: +42 satiety, +4 hydration, -10 irritation; reaction state Interacting.
    let before = needs(&w, e);
    w.send(GameCommand::Feed { instance_id: id.clone() });
    w.step_once();
    let after = needs(&w, e);
    assert!((after.get("satiety") - before.get("satiety") - 42.0).abs() < 0.05);
    assert!((after.get("hydration") - before.get("hydration") - 4.0).abs() < 0.05);
    assert!((after.get("irritation") - before.get("irritation") + 10.0).abs() < 0.05);
    let b = brain(&w, e);
    assert_eq!(b.state, CharacterState::Interacting);
    assert!((1.6..=2.4).contains(&b.state_duration));
    let bubble = b.bubble.as_ref().expect("feed phrase");
    assert!(!bubble.text.is_empty());
    assert_eq!(events_json(&w, "character_interacted").last().unwrap()["kind"], "feed");

    // The reaction ends by itself.
    assert!(step_until(&mut w, 3.0, |w| brain(w, e).state == CharacterState::Idle));

    // Talk: -7 irritation, +3 work_desire.
    let before = needs(&w, e);
    w.send(GameCommand::Talk { instance_id: id.clone() });
    w.step_once();
    let after = needs(&w, e);
    assert!((after.get("irritation") - before.get("irritation") + 7.0).abs() < 0.05);
    assert!((after.get("work_desire") - before.get("work_desire") - 3.0).abs() < 0.05);
    assert_eq!(brain(&w, e).state, CharacterState::Interacting);
    assert_eq!(events_json(&w, "character_interacted").last().unwrap()["kind"], "talk");
    assert!(step_until(&mut w, 3.0, |w| brain(w, e).state == CharacterState::Idle));

    // Pet: -13 irritation, +1 energy.
    let before = needs(&w, e);
    w.send(GameCommand::Pet { instance_id: id.clone() });
    w.step_once();
    let after = needs(&w, e);
    assert!((after.get("irritation") - before.get("irritation") + 13.0).abs() < 0.05);
    assert!((after.get("energy") - before.get("energy") - 1.0).abs() < 0.05);
    assert_eq!(brain(&w, e).state, CharacterState::Interacting);
    assert_eq!(events_json(&w, "character_interacted").last().unwrap()["kind"], "pet");
}

#[test]
fn drink_queue_cap_and_invalid_items() {
    let mut w = test_world(32);
    let e = spawn_ok(&mut w, 900.0);
    freeze_idle(&mut w, e);
    let id = id_of(&w, e);
    for _ in 0..12 {
        w.send(GameCommand::GiveDrink {
            instance_id: id.clone(),
            item_def: "water".into(),
        });
    }
    w.send(GameCommand::GiveDrink {
        instance_id: id.clone(),
        item_def: "empty_bottle_beer".into(),
    });
    w.send(GameCommand::GiveDrink {
        instance_id: id.clone(),
        item_def: "does_not_exist".into(),
    });
    w.step_once();
    let b = brain(&w, e);
    // 8 requests fit into the queue; the first one is already promoted to the active pending drink.
    assert_eq!(b.drink_queue.len(), commands::MAX_DRINK_QUEUE - 1);
    assert_eq!(b.drink_queue.len(), 7);
    assert_eq!(b.pending_drink.as_ref().unwrap().def_id, "water");
    assert_eq!(b.state, CharacterState::Walking);
    // Only the 8 accepted requests emitted interaction events.
    assert_eq!(count_events(&w, "character_interacted"), 8);
    // Only the started drink item exists so far.
    assert_eq!(items_with_def(&w, "water").len(), 1);
}

#[test]
fn set_settings_rearms_auto_offer_timers_only_when_relevant() {
    let mut w = test_world(33);
    let e = spawn_ok(&mut w, 800.0);
    freeze_idle(&mut w, e);
    // auto_break_offers = false: the timer is initialised to the normal interval (800 s).
    assert!((brain(&w, e).auto_break_timer - 800.0).abs() < 0.01);

    let mut s = w.settings();
    s.auto_break_offers = true;
    s.break_frequency = BreakFrequency::Often;
    w.set_settings(s.clone());
    assert!((brain(&w, e).auto_break_timer - 360.0).abs() < 0.01);

    // Force the automatic timer to fire: it arms a pending offer without a timer label, which is
    // launched on the next behavior tick without a chance roll.
    w.pointer_move(Vec2::new(1000.0, 300.0));
    set_brain(&mut w, e, |b| b.auto_break_timer = 0.05);
    assert!(step_until(&mut w, 0.5, |w| brain(w, e).state == CharacterState::Walking));
    let b = brain(&w, e);
    assert_eq!(b.walk_purpose, WalkPurpose::BreakOffer);
    assert!(b.break_offer.as_ref().unwrap().timer_label.is_none());
    assert!((b.auto_break_timer - 360.0).abs() < 1.0);
    // Break-frequency tuning also sets the cooldown used after the offer resolves.
    assert!(step_until(&mut w, 3.0, |w| brain(w, e).state == CharacterState::Interacting));
    w.send(GameCommand::AcceptBreakOffer {
        instance_id: id_of(&w, e),
    });
    w.step_once();
    assert_eq!(brain(&w, e).state, CharacterState::Resting);
    // One fixed step (1/60 s) already ran, so the cooldown is a tiny bit below 150 s.
    assert!((brain(&w, e).break_offer_cooldown - 150.0).abs() < 0.05);

    // Unrelated change (eco mode) must not re-arm the auto timer.
    steps(&mut w, 120);
    let before = brain(&w, e).auto_break_timer;
    s.eco_mode = true;
    w.set_settings(s.clone());
    assert!((brain(&w, e).auto_break_timer - before).abs() < 0.001);

    // Changing frequency re-arms with the rare interval.
    s.break_frequency = BreakFrequency::Rare;
    w.set_settings(s);
    assert!((brain(&w, e).auto_break_timer - 1500.0).abs() < 0.01);
}

// ---------------------------------------------------------------------------------------------
// Multi-monitor geometry, item physics
// ---------------------------------------------------------------------------------------------

#[test]
fn multi_monitor_geometry_floor_clamping_and_trash_bin() {
    let geometry = WorldGeometry::from_work_areas(
        vec![
            WorkArea::new(-1280.0, 0.0, 1280.0, 1000.0),
            WorkArea::new(0.0, 0.0, 1920.0, 1040.0),
        ],
        2.0,
    );
    let mut w = world_with(test_settings(), geometry, 41);
    let left = spawn_ok(&mut w, -600.0);
    let main = spawn_ok(&mut w, 800.0);
    // Negative coordinates and per-monitor floor lines.
    assert_eq!(pos(&w, left), Vec2::new(-600.0, 1000.0 - 12.0));
    assert_eq!(pos(&w, main), Vec2::new(800.0, 1040.0 - 12.0));
    let geo = w.geometry();
    assert_eq!(geo.bounds().x, -1280.0);
    // Trash bin sits on the rightmost monitor.
    let bin = layout::trash_bin_rect(&geo);
    assert_eq!(bin.right(), 1920.0 - 28.0);
    assert!(bin.x > 1700.0);

    // Hot-plugging a third monitor on the right with a taller work area.
    let geometry3 = WorldGeometry::from_work_areas(
        vec![
            WorkArea::new(-1280.0, 0.0, 1280.0, 1000.0),
            WorkArea::new(0.0, 0.0, 1920.0, 1040.0),
            WorkArea::new(1920.0, 0.0, 1280.0, 1400.0),
        ],
        2.0,
    );
    w.set_geometry(geometry3);
    assert!((pos(&w, left).y - 988.0).abs() < 0.01);
    assert!((pos(&w, main).y - 1028.0).abs() < 0.01);

    // Relocating to the third monitor lands on its floor line.
    w.send(GameCommand::MoveCharacter {
        instance_id: id_of(&w, main),
        x: 2500.0,
    });
    w.step_once();
    assert_eq!(pos(&w, main).x, 2500.0);
    assert!((pos(&w, main).y - (1400.0 - 12.0)).abs() < 0.01);
    assert!(has_event(&w, "character_teleported"));

    // Out-of-bounds relocation is clamped to the world bounds (keeping half a sprite inside:
    // half of the 44-unit sprite × world_scale 2.0 = 44).
    w.send(GameCommand::MoveCharacter {
        instance_id: id_of(&w, left),
        x: -99999.0,
    });
    w.step_once();
    assert_eq!(pos(&w, left).x, -1280.0 + 44.0);
    assert!((pos(&w, left).y - 988.0).abs() < 0.01);

    // The trash bin moved to the new rightmost monitor.
    let geo = w.geometry();
    let bin = layout::trash_bin_rect(&geo);
    assert_eq!(bin.right(), 3200.0 - 28.0);
    // Scene still builds with the new geometry.
    assert!(!w.build_scene().sprites.is_empty());
}

#[test]
fn item_physics_falls_lands_and_separates_overlapping_items() {
    let mut w = test_world(42);
    let _char = spawn_ok(&mut w, 100.0);
    freeze_idle(&mut w, _char);

    // Airborne item falls under gravity, bounces and comes to rest on the floor.
    let (a, _) = util::spawn_item(
        &mut w.world,
        SpawnItem {
            def_id: "beer".into(),
            x: 600.0,
            y: 300.0,
            vx: 0.0,
            vy: 0.0,
            on_ground: false,
            given_for: None,
            source: ItemSource::Manual,
        },
    )
    .unwrap();
    w.step_once();
    assert!(pos(&w, a).y > 300.0, "gravity must pull the item down");
    assert!(!w.world.get::<Item>(a).unwrap().on_ground);
    assert!(step_until(&mut w, 2.5, |w| w.world.get::<Item>(a).unwrap().on_ground));
    let p = pos(&w, a);
    assert!((p.y - FLOOR).abs() < 0.01, "item rests exactly on the floor: {}", p.y);

    // A second solid item dropped on the same spot is pushed aside by collision resolution.
    let (b, _) = util::spawn_item(
        &mut w.world,
        SpawnItem {
            def_id: "vodka".into(),
            x: 602.0,
            y: FLOOR - 1.0,
            vx: 0.0,
            vy: 0.0,
            on_ground: true,
            given_for: None,
            source: ItemSource::Manual,
        },
    )
    .unwrap();
    w.run_for(0.5);
    let pa = pos(&w, a);
    let pb = pos(&w, b);
    assert!(
        (pa.x - pb.x).abs() >= 19.9,
        "overlapping solid items must separate: {} vs {}",
        pa.x,
        pb.x
    );
    assert!(((pa.x + pb.x) * 0.5 - 601.0).abs() < 1.0);
    assert!(w.world.get::<Item>(a).unwrap().on_ground);
    assert!(w.world.get::<Item>(b).unwrap().on_ground);
}

// ---------------------------------------------------------------------------------------------
// Save snapshots
// ---------------------------------------------------------------------------------------------

#[test]
fn snapshot_roundtrip_restores_pending_drinks_items_timers_and_continues() {
    let mut w = test_world(51);
    let a = spawn_ok(&mut w, 500.0);
    let b = spawn_ok(&mut w, 1100.0);
    freeze_idle(&mut w, a);
    freeze_idle(&mut w, b);
    let ida = id_of(&w, a);
    let idb = id_of(&w, b);

    // B starts a vodka and reaches the consuming phase.
    w.send(GameCommand::GiveDrink {
        instance_id: idb.clone(),
        item_def: "vodka".into(),
    });
    assert!(
        step_until(&mut w, 15.0, |w| {
            brain(w, b)
                .pending_drink
                .as_ref()
                .is_some_and(|p| p.phase == PendingDrinkPhase::Consuming)
        }),
        "B should start consuming vodka"
    );

    // A is given a beer: placed on the floor, still walking towards it.
    w.send(GameCommand::GiveDrink {
        instance_id: ida.clone(),
        item_def: "beer".into(),
    });
    w.step_once();
    assert_eq!(brain(&w, a).state, CharacterState::Walking);
    assert_eq!(
        brain(&w, a).pending_drink.as_ref().unwrap().phase,
        PendingDrinkPhase::Placed
    );
    assert_eq!(brain(&w, b).state, CharacterState::Drinking);

    // A loose water bottle and a timer.
    util::spawn_item(
        &mut w.world,
        SpawnItem {
            def_id: "water".into(),
            x: 1400.0,
            y: FLOOR,
            vx: 0.0,
            vy: 0.0,
            on_ground: true,
            given_for: None,
            source: ItemSource::Manual,
        },
    )
    .unwrap();
    w.send(GameCommand::StartTimer {
        label: "Чай".into(),
        duration_secs: 120.0,
    });
    w.step_once();
    assert_eq!(w.timers().len(), 1);

    // Build, validate and JSON-roundtrip the snapshot.
    let save = w.save_snapshot();
    assert_eq!(save.characters.len(), 2);
    assert_eq!(save.characters[0].instance_id, ida);
    assert_eq!(save.characters[1].instance_id, idb);
    assert_eq!(save.items.len(), 2, "placed beer + loose water; consumed vodka item is gone");
    assert_eq!(save.timers.len(), 1);
    assert_eq!(save.timers[0].label, "Чай");
    save.validate().expect("valid snapshot");
    let json = serde_json::to_string(&save).unwrap();
    let restored: WorldSave = serde_json::from_str(&json).unwrap();
    // `world_time` is an f64; JSON round-tripping may differ in the last ulp, everything else
    // (f32 fields use shortest round-trip formatting) must be identical.
    assert!((restored.world_time - save.world_time).abs() < 1e-6);
    assert_eq!(restored.format_version, save.format_version);
    assert_eq!(restored.saved_at_unix, save.saved_at_unix);
    assert_eq!(restored.characters, save.characters);
    assert_eq!(restored.items, save.items);
    assert_eq!(restored.timers, save.timers);

    // Load into a fresh world that already contains junk which must be cleared.
    let mut w2 = test_world(99);
    let dummy = spawn_ok(&mut w2, 300.0);
    w2.run_for(0.1);
    assert!(w2.world.get::<CharacterBrain>(dummy).is_some());
    w2.load_snapshot(&restored).expect("snapshot loads");

    assert_eq!(util::character_entities(&w2.world).len(), 2);
    assert!((w2.world_time() - restored.world_time).abs() < 1e-6);
    let ea = util::character_by_instance(&w2.world, &ida).expect("A restored");
    let eb = util::character_by_instance(&w2.world, &idb).expect("B restored");
    let ba = brain(&w2, ea);
    let bb = brain(&w2, eb);
    assert_eq!(ba.state, CharacterState::Walking);
    assert_eq!(ba.walk_purpose, WalkPurpose::FetchDrink);
    let pa = ba.pending_drink.clone().expect("A keeps pending beer");
    assert_eq!(pa.phase, PendingDrinkPhase::Placed);
    assert_eq!(pa.def_id, "beer");
    assert_eq!(bb.state, CharacterState::Drinking);
    let pb = bb.pending_drink.clone().expect("B keeps consuming vodka");
    assert_eq!(pb.phase, PendingDrinkPhase::Consuming);
    assert!(pb.remaining > 0.0 && pb.remaining <= pb.duration);

    // The placed beer item is linked back to A.
    let beer = util::item_by_instance(&w2.world, &pa.item_instance).expect("beer restored");
    assert_eq!(
        w2.world.get::<Item>(beer).unwrap().given_for.as_deref(),
        Some(ida.as_str())
    );
    assert_eq!(w2.world.get::<Position>(beer).unwrap().0.x, ba.walk_target.unwrap());
    assert_eq!(w2.timers().len(), 1);
    assert!((w2.timers()[0].remaining_secs - w.timers()[0].remaining_secs).abs() < 0.05);
    assert_eq!(items_with_def(&w2, "water").len(), 1);

    // Continuing the restored world finishes both drinks and produces both empty bottles.
    assert!(
        step_until(&mut w2, 30.0, |w| count_events(w, "drink_consumed") == 2),
        "both restored drinks should be consumed"
    );
    // The second (beer) bottle has just been spawned; the first (vodka) bottle already flew
    // into the bin on its own while the other character was still drinking.
    assert_eq!(items_with_def(&w2, "empty_bottle_beer").len(), 1);
    assert!(count_events(&w2, "item_trashed") >= 1, "first empty bottle auto-trashed");
    assert_eq!(needs(&w2, ea).total_drinks, 1);
    assert_eq!(needs(&w2, eb).total_drinks, 1);
    assert!(items_with_def(&w2, "water").len() == 1, "loose item untouched");
    assert!(needs(&w2, ea).get("alcohol") > 20.0);
    assert!(needs(&w2, eb).get("alcohol") > 40.0);
    // After a short while all trash has flown into the bin; the non-trashable water stays.
    w2.run_for(4.0);
    assert!(items_with_def(&w2, "empty_bottle_beer").is_empty());
    assert!(items_with_def(&w2, "empty_bottle_vodka").is_empty());
    assert_eq!(items_with_def(&w2, "water").len(), 1);
}

#[test]
fn trash_items_fly_into_the_bin_automatically_but_other_items_stay() {
    let mut w = test_world(57);
    let e = spawn_ok(&mut w, 1500.0);
    freeze_idle(&mut w, e);
    let geo = w.geometry();

    // Trashable (crumpled paper) and non-trashable (water bottle) items resting on the floor.
    let (paper, _) = util::spawn_item(
        &mut w.world,
        SpawnItem {
            def_id: "crumpled_paper".into(),
            x: 500.0,
            y: FLOOR,
            vx: 0.0,
            vy: 0.0,
            on_ground: true,
            given_for: None,
            source: ItemSource::Manual,
        },
    )
    .unwrap();
    let (water, _) = util::spawn_item(
        &mut w.world,
        SpawnItem {
            def_id: "water".into(),
            x: 620.0,
            y: FLOOR,
            vx: 0.0,
            vy: 0.0,
            on_ground: true,
            given_for: None,
            source: ItemSource::Manual,
        },
    )
    .unwrap();
    w.step_once();
    let first_age = w.world.get::<Item>(paper).unwrap().age;
    assert!(first_age > 0.0 && first_age <= 1.0 / 60.0 + 1e-4, "age counts only resting time: {first_age}");

    // Resting time accumulates up to AUTO_TRASH_DELAY_SECS, then the paper starts flying.
    w.run_for(items::AUTO_TRASH_DELAY_SECS - 0.2);
    assert!(w.world.get::<Item>(paper).unwrap().is_active(), "still resting before the delay");
    let scene = w.build_scene();
    let paper_before = scene
        .sprites
        .iter()
        .find(|s| s.sheet == "drunk-kent:sprites/items/crumpled_paper.png")
        .expect("paper drawn");
    assert!(paper_before.x < layout::trash_bin_rect(&geo).x);
    assert!(!has_event(&w, "item_trashed"));

    w.run_for(0.35);
    let item = w.world.get::<Item>(paper).expect("paper in flight");
    assert!(matches!(item.lifecycle, ItemLifecycle::BeingTrashed { .. }), "auto-trash started");
    assert!(has_event(&w, "item_trashed"));
    assert_eq!(events_json(&w, "sound").last().unwrap()["cue"], "trash");
    // While flying to the bin the sprite moves toward the bin and shrinks.
    let scene = w.build_scene();
    let paper_fly = scene
        .sprites
        .iter()
        .find(|s| s.sheet == "drunk-kent:sprites/items/crumpled_paper.png")
        .expect("flying paper drawn");
    assert!(paper_fly.x > paper_before.x, "sprite moves toward the bin on the right");
    assert!(paper_fly.w < paper_before.w, "sprite shrinks while flying");

    // The trash animation finishes and the item despawns; the water stays untouched.
    w.run_for(0.6);
    assert!(w.world.get::<Item>(paper).is_none(), "trashed item despawns");
    let water_item = w.world.get::<Item>(water).expect("water is not trashable");
    assert!(water_item.is_active());
    assert!(water_item.age > items::AUTO_TRASH_DELAY_SECS, "water rests longer than the auto-trash delay");
    w.run_for(3.0);
    assert!(w.world.get::<Item>(water).is_some(), "water never auto-trashes");
}

#[test]
fn dragging_trash_resets_the_auto_trash_timer() {
    let mut w = test_world(58);
    let e = spawn_ok(&mut w, 1500.0);
    freeze_idle(&mut w, e);
    let geo = w.geometry();
    let (paper, _) = util::spawn_item(
        &mut w.world,
        SpawnItem {
            def_id: "crumpled_paper".into(),
            x: 500.0,
            y: FLOOR,
            vx: 0.0,
            vy: 0.0,
            on_ground: true,
            given_for: None,
            source: ItemSource::Manual,
        },
    )
    .unwrap();
    w.step_once();

    // Pick the paper up: it must never be trashed while held, no matter how long we wait.
    let center = layout::item_rect(&geo, 500.0, FLOOR, [8.0, 8.0]).center();
    w.pointer_move(center);
    assert_eq!(w.pointer_down(), PointerDown::Item(paper));
    w.pointer_move(Vec2::new(700.0, 700.0));
    w.run_for(3.0);
    let item = w.world.get::<Item>(paper).expect("held paper stays alive");
    assert!(item.is_active(), "held trash is not auto-trashed");
    assert_eq!(item.age, 0.0, "holding resets the rest timer");
    assert!(!has_event(&w, "item_trashed"));

    // Drop it in the air away from the bin: it lands, rests for the delay and only then flies.
    w.pointer_move(Vec2::new(700.0, 500.0));
    assert_eq!(w.pointer_up(), PointerUp::ItemDropped { entity: paper, trashed: false });
    w.run_for(0.7);
    let item = w.world.get::<Item>(paper).expect("paper landed");
    assert!(item.is_active(), "rest timer restarts after the drop");
    assert!(!has_event(&w, "item_trashed"));
    assert!(step_until(&mut w, 2.5, |w| has_event(w, "item_trashed")), "then it flies to the bin");
    assert!(matches!(
        w.world.get::<Item>(paper).map(|it| it.lifecycle.clone()),
        Some(ItemLifecycle::BeingTrashed { .. }) | None
    ));
}

#[test]
fn snapshot_validation_errors_leave_world_untouched_and_bad_data_is_repaired() {
    let mut w = test_world(52);
    let _a = spawn_ok(&mut w, 400.0);
    let _b = spawn_ok(&mut w, 1000.0);
    let good = w.save_snapshot();
    let time_before = w.world_time();

    // --- validation errors never mutate the world ---------------------------------------------
    let mut bad = good.clone();
    bad.characters.push(bad.characters[0].clone());
    let err = w.load_snapshot(&bad).unwrap_err();
    assert!(matches!(err, SaveError::Invalid(_)));
    assert_eq!(util::character_entities(&w.world).len(), 2);
    assert_eq!(w.world_time(), time_before);

    let mut bad_version = good.clone();
    bad_version.format_version = 999;
    let err = w.load_snapshot(&bad_version).unwrap_err();
    assert_eq!(
        err,
        SaveError::UnsupportedVersion {
            found: 999,
            supported: desktop_kents_core::save::SAVE_FORMAT_VERSION
        }
    );
    assert_eq!(util::character_entities(&w.world).len(), 2);
    assert_eq!(w.world_time(), time_before);

    // --- repairs of inconsistent / old / hand-edited data ---------------------------------------
    let mut s = WorldSave::new(77.5, 1_700_000_000);
    // A: "Drinking" without any pending drink -> must be repaired to Idle.
    let mut ba = CharacterBrain::default();
    ba.state = CharacterState::Drinking;
    ba.state_time = 1.0;
    ba.state_duration = 2.0;
    ba.decision_timer = 0.0;
    s.characters.push(desktop_kents_core::save::CharacterSave {
        instance_id: "kent-a".into(),
        pack_id: "drunk-kent".into(),
        x: 400.0,
        y: 10.0,
        facing: Default::default(),
        needs: Needs::from_definitions(&builtin_registry().unwrap().pack("drunk-kent").unwrap().definition.needs),
        brain: ba,
        ..Default::default()
    });
    // B: pending Placed drink whose item is missing; queue contains bad entries.
    let mut bb = CharacterBrain::default();
    bb.state = CharacterState::Walking;
    bb.state_duration = 3.0;
    bb.walk_target = Some(1200.0);
    bb.walk_purpose = WalkPurpose::FetchDrink;
    bb.pending_drink = Some(PendingDrink {
        def_id: "beer".into(),
        item_instance: "item-that-vanished".into(),
        phase: PendingDrinkPhase::Placed,
        target_pos: Vec2::new(1200.0, FLOOR),
        duration: 2.6,
        remaining: 0.0,
    });
    bb.drink_queue = [
        "vodka",
        "bogus_item",
        "empty_bottle_beer",
        "beer",
        "",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    s.characters.push(desktop_kents_core::save::CharacterSave {
        instance_id: "kent-b".into(),
        pack_id: "drunk-kent".into(),
        x: 1000.0,
        y: FLOOR,
        facing: Default::default(),
        needs: Needs::from_definitions(&builtin_registry().unwrap().pack("drunk-kent").unwrap().definition.needs),
        brain: bb,
        ..Default::default()
    });
    // Unknown pack: skipped.
    let mut ghost = s.characters[0].clone();
    ghost.instance_id = "ghost-1".into();
    ghost.pack_id = "ghost-pack".into();
    s.characters.push(ghost);

    // A valid beer with a stale link + an item with unknown definition (skipped).
    s.items = vec![
        ItemSave {
            instance_id: "beer-1".into(),
            def_id: "beer".into(),
            x: 700.0,
            y: FLOOR,
            vx: 0.0,
            vy: 0.0,
            on_ground: true,
            given_for: Some("kent-a".into()),
            source: ItemSource::Given,
        },
        ItemSave {
            instance_id: "mystery-1".into(),
            def_id: "mystery_item".into(),
            x: 800.0,
            y: FLOOR,
            vx: 0.0,
            vy: 0.0,
            on_ground: true,
            given_for: None,
            source: ItemSource::Manual,
        },
    ];
    // Timers: duplicate id deduplicated, blank label sanitised, remaining clamped.
    s.timers = vec![
        TimerSave {
            id: "t1".into(),
            label: "   ".into(),
            duration_secs: 60.0,
            remaining_secs: 999.0,
        },
        TimerSave {
            id: "t1".into(),
            label: "Дубликат".into(),
            duration_secs: 60.0,
            remaining_secs: 10.0,
        },
    ];

    let mut w2 = test_world(53);
    w2.load_snapshot(&s).expect("repaired snapshot loads");
    assert_eq!(util::character_entities(&w2.world).len(), 2, "unknown pack skipped");
    let ea = util::character_by_instance(&w2.world, "kent-a").unwrap();
    let eb = util::character_by_instance(&w2.world, "kent-b").unwrap();
    let ba = brain(&w2, ea);
    let bb = brain(&w2, eb);
    assert_eq!(ba.state, CharacterState::Idle, "Drinking without pending is repaired");
    assert!(ba.pending_drink.is_none());
    assert_eq!(bb.state, CharacterState::Idle, "missing placed item cancels the pending drink");
    assert!(bb.pending_drink.is_none());
    assert_eq!(bb.walk_purpose, WalkPurpose::Wander);
    assert_eq!(bb.drink_queue.len(), 2);
    assert_eq!(bb.drink_queue[0], "vodka");
    assert_eq!(bb.drink_queue[1], "beer");
    assert!((pos(&w2, ea).y - FLOOR).abs() < 0.01, "characters are placed on the floor");
    assert!((w2.world_time() - 77.5).abs() < 1e-6);

    let beer = util::item_by_instance(&w2.world, "beer-1").expect("beer restored");
    assert!(w2.world.get::<Item>(beer).unwrap().given_for.is_none(), "stale link cleared");
    assert!(util::item_by_instance(&w2.world, "mystery-1").is_none());
    assert_eq!(util::item_entities(&w2.world).len(), 1);

    let timers = w2.timers();
    assert_eq!(timers.len(), 1);
    assert_eq!(timers[0].label, "Таймер");
    assert_eq!(timers[0].remaining_secs, 60.0);

    // The repaired queue immediately starts the next valid drink on the following step.
    w2.step_once();
    let bb = brain(&w2, eb);
    assert_eq!(bb.pending_drink.as_ref().unwrap().def_id, "vodka");
    assert_eq!(bb.drink_queue.len(), 1);
    assert_eq!(bb.state, CharacterState::Walking);
}

// --- Hidden characters ("Скрыть" / "Показать") --------------------------------------------------

#[test]
fn hidden_character_is_not_drawn_or_clickable_but_keeps_simulating() {
    let mut w = test_world(101);
    let e = spawn(&mut w, 800.0);
    let id = id_of(&w, e);
    w.run_for(0.5);
    let scene_before = w.build_scene();
    assert!(scene_before.sprites.iter().any(|s| s.sheet.starts_with("drunk-kent:")));
    let hits_before = w.hit_test(pos(&w, e) - Vec2::new(0.0, 20.0));
    assert_eq!(hits_before, Some(HitTarget::Character(e)));

    assert!(w.set_character_hidden(&id, true));
    assert!(w.is_character_hidden(&id));
    assert_eq!(w.hidden_character_ids(), vec![id.clone()]);

    // Not drawn, not clickable while hidden.
    let scene = w.build_scene();
    assert!(!scene.sprites.iter().any(|s| s.sheet.starts_with("drunk-kent:")));
    assert!(scene.bubbles.is_empty());
    assert_eq!(w.hit_test(pos(&w, e) - Vec2::new(0.0, 20.0)), None);
    assert!(!w.is_hovering_interactive());

    // Simulation continues: world time advances and state changes still happen.
    let t0 = w.world_time();
    w.send(GameCommand::Talk {
        instance_id: id.clone(),
    });
    w.run_for(0.2);
    assert!(w.world_time() > t0);
    assert_eq!(brain(&w, e).state, CharacterState::Interacting);
    let total = w.log().entries.len();
    assert!(total > 0);

    // Shown again: drawn and clickable.
    assert!(w.set_character_hidden(&id, false));
    assert!(!w.is_character_hidden(&id));
    let scene = w.build_scene();
    assert!(scene.sprites.iter().any(|s| s.sheet.starts_with("drunk-kent:")));
    assert_eq!(w.hit_test(pos(&w, e) - Vec2::new(0.0, 20.0)), Some(HitTarget::Character(e)));

    // Unknown ids are reported, not panics.
    assert!(!w.set_character_hidden("ghost", true));
    assert!(!w.is_character_hidden("ghost"));
}

#[test]
fn hide_all_and_show_all_cover_every_character() {
    let mut w = test_world(102);
    let a = spawn(&mut w, 500.0);
    let b = spawn(&mut w, 1100.0);
    let ids = vec![id_of(&w, a), id_of(&w, b)];
    assert_eq!(w.set_all_characters_hidden(true), 2);
    assert_eq!(w.hidden_character_ids(), ids);
    for id in &ids {
        assert!(w.is_character_hidden(id));
    }
    let scene = w.build_scene();
    assert!(!scene.sprites.iter().any(|s| s.sheet.starts_with("drunk-kent:")));
    assert_eq!(w.hit_test(pos(&w, a) - Vec2::new(0.0, 20.0)), None);
    assert_eq!(w.hit_test(pos(&w, b) - Vec2::new(0.0, 20.0)), None);

    // Hiding only one of them again works independently.
    assert!(w.set_character_hidden(&ids[0], false));
    assert_eq!(w.hidden_character_ids(), vec![ids[1].clone()]);
    assert_eq!(w.set_all_characters_hidden(false), 2);
    assert!(w.hidden_character_ids().is_empty());
    assert_eq!(w.hit_test(pos(&w, a) - Vec2::new(0.0, 20.0)), Some(HitTarget::Character(a)));
    assert_eq!(w.hit_test(pos(&w, b) - Vec2::new(0.0, 20.0)), Some(HitTarget::Character(b)));
}

// --- Per-drink animations and progress-driven frames ---------------------------------------------

#[test]
fn every_drink_plays_its_own_sip_animation_exactly_once() {
    // Each beverage has its own clip (bottle colour/label matches the item being drunk).
    for (def_id, anim_name, expected_frames) in [
        ("beer", "drink_beer", 8u32),
        ("vodka", "drink_vodka", 8),
        ("cola", "drink_cola", 8),
        ("water", "drink_water", 8),
    ] {
        let mut w = test_world(200 + def_id.len() as u64);
        let e = spawn(&mut w, 800.0);
        let id = id_of(&w, e);
        w.run_for(0.2);
        // Sanity: the pack maps the drink to its own animation clip.
        {
            let defs = util::definitions(&w.world);
            let reg = defs.item(def_id).expect("drink registered");
            assert_eq!(reg.def.consumable.as_ref().unwrap().animation, anim_name, "{def_id}");
            let pack = defs.pack("drunk-kent").unwrap();
            assert_eq!(pack.definition.animations[anim_name].frames, expected_frames);
        }
        w.send(GameCommand::GiveDrink {
            instance_id: id.clone(),
            item_def: def_id.into(),
        });
        // Run until the character has picked the drink up and started consuming it.
        let mut started = false;
        for _ in 0..1200 {
            w.step_once();
            if brain(&w, e)
                .pending_drink
                .as_ref()
                .is_some_and(|p| p.phase == PendingDrinkPhase::Consuming)
            {
                started = true;
                break;
            }
        }
        assert!(started, "{def_id}: consumption started");
        let character_sprite = |w: &GameWorld| -> Option<(String, u32)> {
            w.build_scene()
                .sprites
                .into_iter()
                .find(|s| s.sheet.starts_with("drunk-kent:"))
                .map(|s| (s.sheet, s.frame))
        };
        let (sheet, frame) = character_sprite(&w).expect("character sprite drawn");
        assert_eq!(sheet, format!("drunk-kent:{anim_name}"), "{def_id}: item-specific sheet");
        assert_eq!(frame, 0, "{def_id}: the sip starts from the first frame");

        let duration = brain(&w, e).pending_drink.as_ref().unwrap().duration;
        let mut prev_frame = frame;
        let mut mid_checked = false;
        let mut max_frame = frame;
        let mut steps = 0;
        // Follow the whole consumption; the frame must only move forward (no looping) and reach
        // the last frame only by the end of the drink.
        while let Some(pending) = brain(&w, e).pending_drink.clone() {
            if pending.phase != PendingDrinkPhase::Consuming {
                break;
            }
            let Some((sheet_now, f)) = character_sprite(&w) else { break };
            assert_eq!(sheet_now, format!("drunk-kent:{anim_name}"), "{def_id}: sheet stays {anim_name}");
            assert!(f >= prev_frame, "{def_id}: frame must not jump back ({prev_frame} -> {f})");
            assert!(f < expected_frames, "{def_id}: frame {f} out of range");
            prev_frame = f;
            max_frame = max_frame.max(f);
            let progress = 1.0 - pending.remaining / duration;
            if !mid_checked && progress >= 0.5 {
                // Middle of the drink: the clip is around its middle frames (not reset to 0).
                assert!((3..=5).contains(&f), "{def_id}: mid-drink frame {f} at progress {progress:.2}");
                mid_checked = true;
            }
            w.step_once();
            steps += 1;
            assert!(steps < 1000, "{def_id}: consumption must finish");
        }
        assert!(mid_checked, "{def_id}: reached the middle of the drink");
        assert_eq!(prev_frame, expected_frames - 1, "{def_id}: last frame at the end of the sip");
        assert_eq!(max_frame, expected_frames - 1);
        // After the drink the character returns to a normal state animation, not a drink clip.
        w.step_once();
        let (sheet_after, _) = character_sprite(&w).expect("character sprite after the drink");
        assert!(!sheet_after.contains("drink"), "{def_id}: no drink clip after finishing, got {sheet_after}");
    }
}

#[test]
fn queued_drinks_play_each_their_own_animation_without_repeating_a_previous_one() {
    let mut w = test_world(77);
    let e = spawn(&mut w, 800.0);
    let id = id_of(&w, e);
    w.run_for(0.2);
    for def_id in ["water", "cola"] {
        w.send(GameCommand::GiveDrink { instance_id: id.clone(), item_def: def_id.into() });
    }
    // First drink: water → drink_water sheet.
    let mut sheets_seen: Vec<String> = Vec::new();
    let mut last_sheet = String::new();
    for _ in 0..3000 {
        w.step_once();
        let s = w
            .build_scene()
            .sprites
            .into_iter()
            .find(|s| s.sheet.starts_with("drunk-kent:drink"))
            .map(|s| s.sheet);
        if let Some(s) = s {
            if s != last_sheet {
                sheets_seen.push(s.clone());
                last_sheet = s;
            }
        }
        if sheets_seen.len() == 2 {
            break;
        }
    }
    assert_eq!(
        sheets_seen,
        vec!["drunk-kent:drink_water".to_string(), "drunk-kent:drink_cola".to_string()],
        "water is drunk with the water clip, then cola with the cola clip"
    );
}


// ================================================================================================
// Personality & Memory System tests
// ================================================================================================

use desktop_kents_core::personality::{
    DecisionTrace, Emotion, Habit, Habits, MemoryBank, MemoryEntry, MemoryType, MoodState,
    Personality, Relationship, SocialState,
};

#[test]
fn talk_command_updates_relationship_mood_memory_and_emits_events() {
    let mut w = test_world(101);
    let e = spawn(&mut w, 800.0);
    let id = id_of(&w, e);
    for _ in 0..8 {
        w.send(GameCommand::Talk { instance_id: id.clone() });
        w.step_once();
    }
    let friend = w.world.get::<Relationship>(e).unwrap().friendship;
    assert!(friend >= 20.0, "8 talks should reach Acquaintance (friendship {friend})");
    for kind in [
        "user_interacted",
        "memory_created",
        "personality_changed",
        "relationship_changed",
    ] {
        assert!(has_event(&w, kind), "event {kind} missing");
    }
    assert!(w.world.get::<MoodState>(e).unwrap().values.happiness > 55.0);
    let p = w.world.get::<Personality>(e).unwrap();
    assert!(p.traits.sociability > 75.0, "slow adaptation from repeated talks");
    assert!(w.world.get::<MemoryBank>(e).unwrap().total_count() >= 8);

    // Pet triggers an Affectionate emotion effect, which changes the dominant emotion.
    w.send(GameCommand::Pet { instance_id: id.clone() });
    w.step_once();
    assert!(has_event(&w, "user_pet_character"));
    assert!(has_event(&w, "mood_changed"), "pet reaction changes the mood");
    let mood = w.world.get::<MoodState>(e).unwrap();
    assert!(mood.effects.len() <= 3, "active emotional effects capped at 3");
    assert!(mood.values.affection > 48.0);
}

#[test]
fn pet_reaction_strength_depends_on_personality() {
    let mut w = test_world(102);
    let e1 = spawn(&mut w, 500.0);
    let e2 = spawn(&mut w, 1300.0);
    let id1 = id_of(&w, e1);
    let id2 = id_of(&w, e2);
    w.world.get_mut::<Personality>(e1).unwrap().traits.affection = 100.0;
    w.world.get_mut::<Personality>(e2).unwrap().traits.affection = 0.0;
    for e in [e1, e2] {
        let mut m = w.world.get_mut::<MoodState>(e).unwrap();
        m.effects.clear();
        m.emotion = Emotion::Neutral;
    }
    w.send(GameCommand::Pet { instance_id: id1 });
    w.send(GameCommand::Pet { instance_id: id2 });
    w.step_once();
    let m1 = w.world.get::<MoodState>(e1).unwrap().clone();
    let m2 = w.world.get::<MoodState>(e2).unwrap().clone();
    let i1 = m1
        .effects
        .iter()
        .find(|e| e.emotion == Emotion::Affectionate)
        .map(|e| e.intensity)
        .unwrap_or(0.0);
    let i2 = m2
        .effects
        .iter()
        .find(|e| e.emotion == Emotion::Affectionate)
        .map(|e| e.intensity)
        .unwrap_or(0.0);
    assert!(i1 > i2 * 2.0, "affectionate character reacts stronger: {i1} vs {i2}");
    assert!(
        m1.values.affection > m2.values.affection + 2.0,
        "mood delta scales by trait: {} vs {}",
        m1.values.affection,
        m2.values.affection
    );
    assert!(m1.values.happiness > m2.values.happiness + 0.5);
}

#[test]
fn dialogue_rules_use_conditions_priority_cooldowns_placeholders_and_anti_repeat() {
    use crate::personality::{enqueue_observation, Observation};
    let mut w = test_world(103);
    let e = spawn(&mut w, 800.0);
    let id = id_of(&w, e);

    // talk_friend rule: mood Happy + relationship_min 25, lines contain placeholders.
    {
        let mut rel = w.world.get_mut::<Relationship>(e).unwrap();
        rel.friendship = 50.0;
        let mut mood = w.world.get_mut::<MoodState>(e).unwrap();
        mood.emotion = Emotion::Happy;
        mood.effects.clear();
        w.world.get_mut::<SocialState>(e).unwrap().recent_phrases.clear();
    }
    let p1 = util::say(&mut w.world, e, "talk", SpeechTone::Normal, true, None).expect("rule phrase");
    assert!(
        p1.contains("рад тебя видеть") || p1.contains("работать не так лень"),
        "talk_friend rule chosen: {p1}"
    );
    assert!(p1.contains("Кент") || p1.contains("братишка"), "placeholders expanded: {p1}");
    assert!(!p1.contains('{'), "no unresolved placeholders: {p1}");
    // Anti-repeat: clearing the rule cooldown allows the rule again, but not the same line twice.
    let mut last = p1;
    for _ in 0..4 {
        w.world.get_mut::<SocialState>(e).unwrap().rule_cooldowns.clear();
        let next = util::say(&mut w.world, e, "talk", SpeechTone::Normal, true, None).unwrap();
        assert_ne!(next, last, "anti-repeat avoids the previous phrase");
        assert!(next.contains("Кент") || next.contains("братишка"));
        assert!(!next.contains('{'));
        last = next;
    }

    // Required memory: a gift memory selects talk_remembers_gift when higher-priority rules fail.
    w.world.get_mut::<Relationship>(e).unwrap().friendship = 10.0;
    enqueue_observation(
        &mut w.world,
        &id,
        Observation::GiveDrink {
            def_id: "beer".into(),
            item_name: "Пиво".into(),
        },
    );
    w.step_once();
    {
        let mut mood = w.world.get_mut::<MoodState>(e).unwrap();
        mood.emotion = Emotion::Happy;
        mood.effects.clear();
        w.world.get_mut::<SocialState>(e).unwrap().rule_cooldowns.clear();
    }
    let gift = util::say(&mut w.world, e, "talk", SpeechTone::Normal, true, None).unwrap();
    assert!(
        gift.contains("угощение") || gift.contains("про подарок"),
        "memory-conditioned rule chosen: {gift}"
    );
    assert!(gift.contains("Пиво"), "memory placeholder contains the gift: {gift}");

    // Required habit: formed favorite drink selects begging_favorite with {favorite_drink}.
    let now = w.world_time();
    w.world.get_mut::<Habits>(e).unwrap().habits.push(Habit {
        key: "drink_preference:beer".into(),
        label: "Любимый напиток: Пиво".into(),
        repetitions: 4,
        strength: 100.0,
        formed: true,
        last_time: now,
    });
    w.world.get_mut::<SocialState>(e).unwrap().rule_cooldowns.clear();
    let fav1 = util::say(&mut w.world, e, "begging", SpeechTone::Normal, true, None).unwrap();
    assert!(
        fav1.contains("любимый напиток") || fav1.contains("ждёт"),
        "habit-conditioned rule chosen: {fav1}"
    );
    assert!(fav1.contains("Пиво") && !fav1.contains('{'), "favorite drink expanded: {fav1}");
    // The rule cooldown applies even to forced speech: the same rule cannot repeat immediately.
    let fav2 = util::say(&mut w.world, e, "begging", SpeechTone::Normal, true, None).unwrap();
    assert_ne!(fav2, fav1);
    assert!(!fav2.contains("любимый напиток") && !fav2.contains("ждёт"), "rule is on cooldown: {fav2}");

    // Local-hour condition: idle_night at 01:30, but not at noon.
    w.set_local_time(1.5);
    w.world.get_mut::<SocialState>(e).unwrap().rule_cooldowns.clear();
    let night = util::say(&mut w.world, e, "idle_mutter", SpeechTone::Normal, true, None).unwrap();
    assert!(
        night.contains("Ночь на дворе") || night.contains("Тихо-то как"),
        "night rule chosen: {night}"
    );
    assert!(night.contains("Кент") || night.contains("братишка"));
    w.set_local_time(12.0);
    w.world.get_mut::<SocialState>(e).unwrap().rule_cooldowns.clear();
    let day = util::say(&mut w.world, e, "idle_mutter", SpeechTone::Normal, true, None).unwrap();
    assert!(!day.contains("Ночь на дворе") && !day.contains("Тихо-то как"), "hour condition filters the rule: {day}");
}

#[test]
fn decision_trace_and_weight_factors_cover_all_personality_inputs() {
    let mut w = test_world(104);
    let e = spawn(&mut w, 800.0);
    set_brain(&mut w, e, |b| {
        b.state = CharacterState::Idle;
        b.decision_timer = 0.0;
        b.state_duration = 0.0;
    });
    w.step_once();
    let trace = w.world.get::<DecisionTrace>(e).cloned().expect("decision trace stored");
    assert!(!trace.candidates.is_empty(), "candidates traced");
    assert!(trace.chosen.is_some());
    assert!(trace.candidates.iter().any(|c| c.selected));
    for c in &trace.candidates {
        assert!(c.final_weight.is_finite() && c.final_weight > 0.0);
        assert!(c.personality.is_finite() && c.personality > 0.0);
        assert!(c.mood.is_finite() && c.mood > 0.0);
        assert!(c.personality <= 8.0 && c.final_weight <= 1_000_000.0);
    }

    let reg = w.registry();
    let pack = reg.pack("drunk-kent").expect("builtin pack");
    let base_play = personality::factors_for_entity(&w.world, pack, e, CharacterState::Playing);
    let base_beg = personality::factors_for_entity(&w.world, pack, e, CharacterState::Begging);
    let base_sleep = personality::factors_for_entity(&w.world, pack, e, CharacterState::Sleeping);

    // Habit: formed activity boosts its state; favorite drink boosts Begging.
    let now = w.world_time();
    {
        let mut h = w.world.get_mut::<Habits>(e).unwrap();
        h.habits.push(Habit {
            key: "activity:playing".into(),
            label: "Привычка играть".into(),
            repetitions: 5,
            strength: 100.0,
            formed: true,
            last_time: now,
        });
        h.habits.push(Habit {
            key: "drink_preference:beer".into(),
            label: "Любимый напиток: Пиво".into(),
            repetitions: 5,
            strength: 100.0,
            formed: true,
            last_time: now,
        });
    }
    let habit_play = personality::factors_for_entity(&w.world, pack, e, CharacterState::Playing);
    let habit_beg = personality::factors_for_entity(&w.world, pack, e, CharacterState::Begging);
    assert!(habit_play.habit > base_play.habit, "activity habit boosts Playing weight");
    assert!(habit_beg.habit > base_beg.habit, "favorite drink boosts Begging weight");

    // Memory: a happy play memory boosts Playing.
    {
        let mut bank = w.world.get_mut::<MemoryBank>(e).unwrap();
        let mid = bank.new_id();
        bank.push_short(
            MemoryEntry {
                id: mid,
                kind: MemoryType::Play,
                time: now,
                subject: "self".into(),
                object: "play".into(),
                importance: 90.0,
                emotion: Emotion::Happy,
                context: "Игра".into(),
                repetitions: 1,
            },
            32,
        );
    }
    let mem_play = personality::factors_for_entity(&w.world, pack, e, CharacterState::Playing);
    assert!(mem_play.memory > base_play.memory, "play memory boosts Playing weight");

    // Routine: night vs noon soft preference for Sleeping.
    w.set_local_time(2.0);
    let night_sleep = personality::factors_for_entity(&w.world, pack, e, CharacterState::Sleeping);
    w.set_local_time(12.0);
    let noon_sleep = personality::factors_for_entity(&w.world, pack, e, CharacterState::Sleeping);
    assert!(
        night_sleep.routine > noon_sleep.routine,
        "night routine prefers Sleeping: {} vs {}",
        night_sleep.routine,
        noon_sleep.routine
    );
    assert!(night_sleep.routine <= 1.35 && noon_sleep.routine >= 0.75);

    // Relationship: close friendship boosts Playing.
    w.world.get_mut::<Relationship>(e).unwrap().friendship = 100.0;
    let close_play = personality::factors_for_entity(&w.world, pack, e, CharacterState::Playing);
    assert!(
        close_play.relationship > base_play.relationship,
        "close friend Playing factor {} vs {}",
        close_play.relationship,
        base_play.relationship
    );

    // Personality: lowering playfulness reduces the Playing factor.
    w.world.get_mut::<Personality>(e).unwrap().traits.playfulness = 0.0;
    let dull_play = personality::factors_for_entity(&w.world, pack, e, CharacterState::Playing);
    assert!(
        dull_play.personality < base_play.personality,
        "low playfulness lowers Playing factor: {} vs {}",
        dull_play.personality,
        base_play.personality
    );
    assert!(base_sleep.personality > 0.0);
}

#[test]
fn reset_history_clears_one_character_only_and_keeps_others() {
    let mut w = test_world(105);
    let e1 = spawn(&mut w, 600.0);
    let e2 = spawn(&mut w, 1200.0);
    let id1 = id_of(&w, e1);
    let id2 = id_of(&w, e2);
    for _ in 0..6 {
        w.send(GameCommand::Talk { instance_id: id1.clone() });
        w.send(GameCommand::Pet { instance_id: id2.clone() });
        w.step_once();
    }
    let rel2_before = w.world.get::<Relationship>(e2).unwrap().clone();
    assert!(w.world.get::<MemoryBank>(e1).unwrap().total_count() > 0);
    assert!(w.world.get::<MemoryBank>(e2).unwrap().total_count() > 0);
    w.send(GameCommand::ResetCharacterHistory { instance_id: id1.clone() });
    w.step_once();
    let def = builtin_registry().unwrap().pack("drunk-kent").unwrap().definition.clone();
    let e1_after = util::character_by_instance(&w.world, &id1).unwrap();
    assert_eq!(w.world.get::<MemoryBank>(e1_after).unwrap().total_count(), 0);
    assert!(w.world.get::<Habits>(e1_after).unwrap().habits.is_empty());
    assert_eq!(
        *w.world.get::<Relationship>(e1_after).unwrap(),
        def.social.relationship.initial.clamped()
    );
    let p = w.world.get::<Personality>(e1_after).unwrap();
    assert_eq!(p.traits, p.base);
    assert_eq!(p.base, def.personality.traits);
    assert_eq!(w.world.get::<Habits>(e1).unwrap().habits.len(), 0);
    // The other character keeps the personal history.
    assert!(w.world.get::<MemoryBank>(e2).unwrap().total_count() > 0);
    assert_eq!(*w.world.get::<Relationship>(e2).unwrap(), rel2_before);
}

#[test]
fn snapshot_roundtrips_profile_and_corrupt_fields_fall_back_per_field() {
    let mut w = test_world(106);
    let e = spawn(&mut w, 800.0);
    let id = id_of(&w, e);
    for _ in 0..3 {
        w.send(GameCommand::Talk { instance_id: id.clone() });
        w.step_once();
    }
    w.send(GameCommand::Pet { instance_id: id.clone() });
    w.step_once();
    w.send(GameCommand::GiveDrink { instance_id: id.clone(), item_def: "beer".into() });
    w.step_once();
    let save = w.save_snapshot();
    let cs = &save.characters[0];
    assert!(cs.personality.is_some() && cs.mood.is_some() && cs.relationship.is_some());
    assert!(cs.memories.is_some() && cs.habits.is_some() && cs.social.is_some());

    let json = serde_json::to_string(&save).unwrap();
    let restored: WorldSave = serde_json::from_str(&json).unwrap();
    let mut w2 = test_world(206);
    w2.load_snapshot(&restored).expect("profile snapshot loads");
    let e2 = util::character_by_instance(&w2.world, &id).unwrap();
    assert_eq!(
        w2.world.get::<Personality>(e2),
        w.world.get::<Personality>(e)
    );
    assert_eq!(w2.world.get::<MoodState>(e2), w.world.get::<MoodState>(e));
    assert_eq!(
        w2.world.get::<Relationship>(e2),
        w.world.get::<Relationship>(e)
    );
    assert_eq!(w2.world.get::<MemoryBank>(e2), w.world.get::<MemoryBank>(e));
    assert_eq!(w2.world.get::<Habits>(e2), w.world.get::<Habits>(e));
    assert_eq!(w2.world.get::<SocialState>(e2), w.world.get::<SocialState>(e));

    // Corrupt profile fields: each one falls back to its default, valid ones survive.
    let rel_saved = w.world.get::<Relationship>(e).unwrap().clone();
    let mut bad = restored.clone();
    bad.characters[0].mood = Some(serde_json::json!("definitely-not-a-mood"));
    bad.characters[0].memories = Some(serde_json::json!({"short_term": 5}));
    bad.characters[0].personality = Some(serde_json::json!({
        "base": {"sociability": 999},
        "traits": {}
    }));
    bad.characters[0].habits = Some(serde_json::json!({"habits": [{"key": "", "strength": "x"}]}));
    bad.characters[0].social = Some(serde_json::json!(42));
    let mut w3 = test_world(207);
    w3.load_snapshot(&bad).expect("corrupt profile fields must not invalidate the world");
    let e3 = util::character_by_instance(&w3.world, &id).expect("character preserved");
    let def = builtin_registry().unwrap().pack("drunk-kent").unwrap().definition.clone();
    assert_eq!(
        w3.world.get::<MoodState>(e3).unwrap().emotion,
        MoodState::from_config(&def.mood).emotion
    );
    assert_eq!(w3.world.get::<MemoryBank>(e3).unwrap().total_count(), 0);
    assert_eq!(
        w3.world.get::<Personality>(e3).unwrap().traits,
        def.personality.traits
    );
    assert!(w3.world.get::<Habits>(e3).unwrap().habits.is_empty());
    assert_eq!(*w3.world.get::<Relationship>(e3).unwrap(), rel_saved);

    // Old (v1-style) character saves without profile fields load with defaults.
    let mut old = restored.clone();
    old.characters[0].personality = None;
    old.characters[0].mood = None;
    old.characters[0].relationship = None;
    old.characters[0].memories = None;
    old.characters[0].habits = None;
    old.characters[0].social = None;
    let mut w4 = test_world(208);
    w4.load_snapshot(&old).expect("profile-less character loads");
    let e4 = util::character_by_instance(&w4.world, &id).unwrap();
    assert_eq!(*w4.world.get::<Relationship>(e4).unwrap(), def.social.relationship.initial.clamped());
    assert_eq!(w4.world.get::<MemoryBank>(e4).unwrap().total_count(), 0);
    assert_eq!(w4.world.get::<Personality>(e4).unwrap().traits, def.personality.traits);
}

#[test]
fn social_initiatives_respect_hourly_limit_grace_pause_and_do_not_switch_state() {
    let mut w = test_world(107);
    let e = spawn(&mut w, 800.0);
    // Make all conditions friendly for initiatives.
    {
        let mut rel = w.world.get_mut::<Relationship>(e).unwrap();
        rel.friendship = 60.0;
        let mut s = w.world.get_mut::<SocialState>(e).unwrap();
        s.check_timer = 0.0;
        s.since_last_initiative = 10_000.0;
        s.initiative_cooldowns.clear();
        s.quiet_timer = 0.0;
        s.suppress_grace = 0.0;
        s.recent_initiative_times.clear();
    }
    // Sliding-hour limit: 8 initiatives already happened -> no new one.
    let now = w.world_time();
    {
        let mut s = w.world.get_mut::<SocialState>(e).unwrap();
        s.recent_initiative_times = (0..8).map(|i| now - i as f64).collect();
    }
    for _ in 0..20 {
        personality::social_initiative_system(&mut w.world, 5.0);
        let mut s = w.world.get_mut::<SocialState>(e).unwrap();
        s.check_timer = 0.0;
        s.since_last_initiative = 10_000.0;
    }
    assert_eq!(w.world.get::<SocialState>(e).unwrap().total_initiatives, 0, "max_per_hour respected");

    // Clear the window and let an initiative fire.
    {
        let mut s = w.world.get_mut::<SocialState>(e).unwrap();
        s.recent_initiative_times.clear();
        s.check_timer = 0.0;
        s.since_last_initiative = 10_000.0;
    }
    let state_before = brain(&w, e).state;
    let mut fired = false;
    for _ in 0..80 {
        {
            let mut s = w.world.get_mut::<SocialState>(e).unwrap();
            s.check_timer = 0.0;
            if s.total_initiatives == 0 {
                s.since_last_initiative = 10_000.0;
            }
        }
        personality::social_initiative_system(&mut w.world, 5.0);
        if w.world.get::<SocialState>(e).unwrap().total_initiatives > 0 {
            fired = true;
            break;
        }
    }
    assert!(fired, "an eligible initiative should fire");
    assert_eq!(brain(&w, e).state, state_before, "social initiative does not switch FSM state directly");
    let events: Vec<GameEvent> = w
        .world
        .resource_scope::<bevy_ecs::message::Messages<GameEvent>, _>(|_, mut m| m.drain().collect());
    assert!(events.iter().any(|ev| matches!(ev, GameEvent::SocialEventTriggered { .. })));

    // Minimum gap: forced checks right after firing must not spam another initiative.
    let total_after = w.world.get::<SocialState>(e).unwrap().total_initiatives;
    for _ in 0..60 {
        let mut s = w.world.get_mut::<SocialState>(e).unwrap();
        s.check_timer = 0.0;
        drop(s);
        personality::social_initiative_system(&mut w.world, 1.0 / 60.0);
    }
    assert_eq!(
        w.world.get::<SocialState>(e).unwrap().total_initiatives,
        total_after,
        "min_gap prevents nagging"
    );

    // UI suppression: gate blocks initiatives and arms the grace pause after release.
    w.set_social_suppressed(true);
    {
        let mut s = w.world.get_mut::<SocialState>(e).unwrap();
        s.check_timer = 0.0;
        s.since_last_initiative = 10_000.0;
        s.initiative_cooldowns.clear();
        s.recent_initiative_times.clear();
        s.suppress_grace = 0.0;
    }
    for _ in 0..30 {
        personality::social_initiative_system(&mut w.world, 1.0);
    }
    assert_eq!(w.world.get::<SocialState>(e).unwrap().total_initiatives, total_after);
    assert!(w.world.get::<SocialState>(e).unwrap().suppress_grace > 0.0);
    w.set_social_suppressed(false);
    let grace_before = w.world.get::<SocialState>(e).unwrap().suppress_grace;
    personality::social_initiative_system(&mut w.world, 1.0);
    assert!(w.world.get::<SocialState>(e).unwrap().suppress_grace < grace_before);
    assert_eq!(w.world.get::<SocialState>(e).unwrap().total_initiatives, total_after);
}

#[test]
fn mood_system_recovers_decays_effects_and_uses_needs() {
    let mut w = test_world(108);
    let e = spawn(&mut w, 800.0);
    {
        let mut mood = w.world.get_mut::<MoodState>(e).unwrap();
        mood.effects.clear();
        mood.values.stress = 80.0;
        mood.values.happiness = 10.0;
        mood.effects.push(desktop_kents_core::personality::EmotionEffect {
            emotion: Emotion::Angry,
            intensity: 80.0,
            remaining_secs: 2.0,
        });
    }
    personality::mood_system(&mut w.world, 1.0);
    assert_eq!(w.world.get::<MoodState>(e).unwrap().effects.len(), 1);
    assert_eq!(w.world.get::<MoodState>(e).unwrap().emotion, Emotion::Angry);
    {
        let mut mood = w.world.get_mut::<MoodState>(e).unwrap();
        mood.values.stress = 20.0;
        mood.values.happiness = 60.0;
    }
    personality::mood_system(&mut w.world, 1.5);
    let mood = w.world.get::<MoodState>(e).unwrap().clone();
    assert!(mood.effects.is_empty(), "temporary effect expired");
    assert_ne!(mood.emotion, Emotion::Angry);
    assert!(mood.values.stress > 0.0 || mood.values.happiness > 0.0);
    // Long recovery moves stress toward the baseline.
    let stress_before = mood.values.stress;
    for _ in 0..60 {
        personality::mood_system(&mut w.world, 60.0);
    }
    let mood = w.world.get::<MoodState>(e).unwrap().clone();
    assert!(mood.values.stress < stress_before, "stress recovers: {stress_before} -> {}", mood.values.stress);
    assert!(mood.values.is_valid());
    // Exhausted character becomes Sleepy via the need influence.
    set_need(&mut w, e, "energy", 5.0);
    {
        let mut mood = w.world.get_mut::<MoodState>(e).unwrap();
        mood.effects.clear();
    }
    personality::mood_system(&mut w.world, 0.05);
    assert_eq!(w.world.get::<MoodState>(e).unwrap().emotion, Emotion::Sleepy);
}

#[test]
fn long_simulation_24h_keeps_system_bounded_and_memory_real() {
    let mut w = test_world(109);
    let e = spawn(&mut w, 800.0);
    let id = id_of(&w, e);
    w.send(GameCommand::Pet { instance_id: id.clone() });
    w.step_once();
    w.send(GameCommand::GiveDrink { instance_id: id.clone(), item_def: "beer".into() });
    w.step_once();

    let started = std::time::Instant::now();
    // Accelerated clock for the long-run test: 1 s steps for 24 game hours (86 400 fixes) keep
    // the test fast while still exercising every system at fixed intervals; day-to-day tests cover
    // the normal 60 Hz step.
    w.fixed_dt = 1.0;
    let mut steps = 0u64;
    // Regular user attention (petting once a simulated minute) keeps the character calm so the
    // long run measures the personality systems rather than thousands of angry pranks.
    for _ in 0..1_440 {
        w.send(GameCommand::Pet { instance_id: id.clone() });
        steps += w.run_for(60.0);
    }
    let elapsed = started.elapsed();
    assert!((steps as i64 - 86_400).abs() <= 2, "24 hours at 1 s steps: {steps} steps");
    assert!(w.world_time() >= 86_400.0);
    assert!(elapsed.as_secs_f32() < 90.0, "24h simulation took {elapsed:?}");

    let def = builtin_registry().unwrap().pack("drunk-kent").unwrap().definition.clone();
    let e = util::character_by_instance(&w.world, &id).unwrap();
    let bank = w.world.get::<MemoryBank>(e).unwrap();
    assert!(bank.short_term.len() <= def.memory.short_term_limit);
    assert!(bank.long_term.len() <= def.memory.long_term_limit);
    assert!(bank.episodic.len() <= def.memory.episodic_limit);
    assert!(bank.total_count() > 0, "real memories survive in the three storage layers");
    assert!(!bank.episodic.is_empty(), "episodic storage is populated by real observations");
    for m in bank.iter_all() {
        assert!(!m.context.trim().is_empty(), "no empty/fabricated memory");
        assert!(m.subject == "user" || m.subject == "self", "real subject: {}", m.subject);
        assert!(m.time >= 0.0 && m.time <= w.world_time() + 1.0);
        assert!(m.importance.is_finite() && m.importance >= 0.0);
    }
    let habits = w.world.get::<Habits>(e).unwrap();
    assert!(habits.habits.len() <= def.habits.max_habits);
    let mood = w.world.get::<MoodState>(e).unwrap();
    assert!(mood.values.is_valid());
    assert!(mood.effects.len() <= def.mood.max_active_effects);
    assert!(w.world.get::<Personality>(e).unwrap().traits.is_valid());
    let rel = w.world.get::<Relationship>(e).unwrap();
    assert!(rel.trust.is_finite() && rel.friendship >= 0.0 && rel.friendship <= 100.0);
    let social = w.world.get::<SocialState>(e).unwrap();
    assert!(social.recent_initiative_times.len() <= 256);
    assert!(w.world.get::<DecisionTrace>(e).is_some(), "FSM still running after 24h");
    let save = w.save_snapshot();
    save.validate().expect("24h snapshot valid");
}


#[test]
fn invalid_personality_config_sections_fail_validation() {
    use desktop_kents_core::characters::validate_definition;
    use desktop_kents_core::personality::DialogueRule;

    let registry = builtin_registry().unwrap();
    let pack = registry.pack("drunk-kent").unwrap().clone();
    assert!(validate_definition(&pack).is_empty(), "built-in personality config is valid");

    let mut bad = pack.clone();
    bad.definition.personality.traits.sociability = 150.0;
    let errors = validate_definition(&bad);
    assert!(errors.iter().any(|e| e.contains("personality.traits.sociability")), "{errors:?}");

    let mut bad = pack.clone();
    bad.definition.mood.initial.stress = -5.0;
    bad.definition.mood.max_active_effects = 0;
    let errors = validate_definition(&bad);
    assert!(errors.iter().any(|e| e.contains("mood.initial")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("max_active_effects")), "{errors:?}");

    let mut bad = pack.clone();
    bad.definition.social.max_per_hour = 0;
    bad.definition.social.relationship.levels = [50.0, 40.0, 60.0, 80.0];
    bad.definition.social.routine[0].preferences.insert(CharacterState::Sleeping, 0.0);
    let errors = validate_definition(&bad);
    assert!(errors.iter().any(|e| e.contains("max_per_hour")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("levels")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("routine")), "{errors:?}");

    let mut bad = pack.clone();
    bad.definition.memory.short_term_limit = 0;
    bad.definition.memory.aggregate_min_repetitions = 1;
    bad.definition.habits.formation_repetitions = 0;
    bad.definition.habits.max_strength = 0.0;
    let errors = validate_definition(&bad);
    assert!(errors.iter().any(|e| e.contains("memory limits")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("aggregate_min_repetitions")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("formation_repetitions")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("max_strength")), "{errors:?}");

    let mut bad = pack.clone();
    bad.definition.dialogue.rules.push(DialogueRule {
        id: "talk_friend".into(),
        category: "missing_category".into(),
        lines: vec![],
        ..DialogueRule::default()
    });
    let errors = validate_definition(&bad);
    assert!(errors.iter().any(|e| e.contains("duplicate dialogue rule id")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("missing_category")), "{errors:?}");
}


// ================================================================================================
// Environment Awareness tests
// ================================================================================================

use desktop_kents_core::environment::{
    ApplicationCategory, EnvironmentAggregate, EnvironmentContextKind, EnvironmentDialogueFrequency, EnvironmentEvent,
    EnvironmentEventRecord, EnvironmentReactionState, EnvironmentSettings, EnvironmentSnapshot,
    ScheduledComment, UserActivity, WindowInfo, WindowPose, WindowPoseMode, WindowRect,
};

fn env_win(
    hwnd: u64,
    pid: u32,
    process: &str,
    rect: (i32, i32, i32, i32),
    minimized: bool,
    fullscreen: bool,
) -> WindowInfo {
    WindowInfo {
        hwnd,
        pid,
        process_name: process.into(),
        display_name: desktop_kents_core::environment::display_name_for_process(process),
        executable_path: None,
        title: format!("{process} window"),
        rect: WindowRect::new(rect.0, rect.1, rect.2, rect.3),
        visible: true,
        minimized,
        maximized: false,
        fullscreen,
        active: false,
        system_window: false,
    }
}

fn env_snap(ts: u64, idle: f32, windows: Vec<WindowInfo>, fg: Option<u64>) -> EnvironmentSnapshot {
    EnvironmentSnapshot::from_windows(windows, fg, idle, ts)
}

fn env_empty(ts: u64, idle: f32) -> EnvironmentSnapshot {
    EnvironmentSnapshot::from_windows(Vec::new(), None, idle, ts)
}

fn env_submit(w: &mut GameWorld, snapshot: EnvironmentSnapshot) {
    w.submit_environment_snapshot(snapshot);
    w.step_once();
}

fn env_update_settings(w: &mut GameWorld, f: impl FnOnce(&mut EnvironmentSettings)) {
    let mut s = w.settings();
    f(&mut s.environment);
    w.set_settings(s.sanitized());
}

fn env_records(w: &GameWorld, kind: &str) -> Vec<EnvironmentEventRecord> {
    w.log()
        .entries
        .iter()
        .filter(|e| e.kind == kind)
        .filter_map(|e| serde_json::from_str::<EnvironmentEventRecord>(&e.data_json).ok())
        .collect()
}

fn env_entity(w: &GameWorld, id: &str) -> Entity {
    util::character_by_instance(&w.world, id).expect("character entity")
}

#[test]
fn environment_context_classifies_apps_emits_events_and_feeds_memory() {
    let mut w = test_world(201);
    let e = spawn(&mut w, 300.0);
    let id = id_of(&w, e);
    env_submit(&mut w, env_empty(1000, 0.0));

    let code = env_win(10, 1000, "Code.exe", (500, 200, 800, 500), false, false);
    let note = env_win(11, 1001, "notepad.exe", (100, 100, 400, 300), false, false);
    env_submit(&mut w, env_snap(2000, 0.0, vec![code.clone(), note.clone()], Some(10)));

    let ctx = w.environment_context();
    assert!(ctx.enabled, "context enabled");
    let active = ctx.active_application.clone().expect("active app");
    assert_eq!(active.process_name, "Code.exe");
    assert_eq!(active.category, ApplicationCategory::Development);
    assert_eq!(ctx.open_applications.len(), 2, "two apps grouped");
    assert_eq!(ctx.user_activity, UserActivity::Active);
    assert_eq!(ctx.context_kind, EnvironmentContextKind::Development);
    assert_eq!(ctx.active_window_hwnd, Some(10));
    assert_eq!(ctx.active_window_rect, Some(WindowRect::new(500, 200, 800, 500)));
    assert!(!ctx.reactions_suppressed);

    for kind in [
        "environment_application_opened",
        "environment_foreground_changed",
        "environment_context_changed",
    ] {
        assert!(has_event(&w, kind), "missing {kind}: {:?}", w.log().entries.iter().map(|e| &e.kind).collect::<Vec<_>>());
    }
    assert_eq!(count_events(&w, "environment_application_opened"), 2);
    let recs = env_records(&w, "environment_context_changed");
    assert_eq!(recs.len(), 1);
    assert!(matches!(
        recs[0].event,
        EnvironmentEvent::ContextChanged {
            from: EnvironmentContextKind::Unknown,
            to: EnvironmentContextKind::Development
        }
    ));
    assert!(recs[0].significance >= 30.0);
    // No window title is ever part of environment events.
    assert!(w
        .log()
        .entries
        .iter()
        .filter(|e| e.kind.starts_with("environment_"))
        .all(|e| !e.data_json.contains("window") || !e.data_json.contains("Code.exe window")));

    // Significant environment observation feeds mood/memory on the next step (mood/memory
    // systems apply queued observations) and only from real context.
    w.step_once();
    let e = env_entity(&w, &id);
    let bank = w.world.get::<MemoryBank>(e).unwrap();
    assert!(bank.total_count() >= 1, "environment memory created");
    assert!(bank.iter_all().any(|m| m.kind == MemoryType::Environment));
    assert!(has_event(&w, "memory_created"));
    assert_eq!(w.environment_aggregate().total_events, 5);
    assert_eq!(w.environment_aggregate().category_sessions.get(&ApplicationCategory::Development), Some(&1));
}

#[test]
fn environment_deduplicates_snapshots_and_filters_low_significance_switches() {
    // 1. Repeated identical snapshots never duplicate opened/foreground/context events.
    let mut w = test_world(202);
    spawn(&mut w, 300.0);
    let code = env_win(10, 1000, "Code.exe", (500, 200, 800, 500), false, false);
    env_submit(&mut w, env_snap(1000, 0.0, vec![code.clone()], Some(10)));
    let opened = count_events(&w, "environment_application_opened");
    let foreground = count_events(&w, "environment_foreground_changed");
    let context = count_events(&w, "environment_context_changed");
    assert_eq!((opened, foreground, context), (1, 1, 1));
    for ts in [1200, 1400, 1700, 2400] {
        env_submit(&mut w, env_snap(ts, 0.0, vec![code.clone()], Some(10)));
    }
    assert_eq!(count_events(&w, "environment_application_opened"), 1);
    assert_eq!(count_events(&w, "environment_foreground_changed"), 1);
    assert_eq!(count_events(&w, "environment_context_changed"), 1);

    // 2. Same-category foreground switches are low significance and filtered by default.
    let chrome = env_win(21, 2001, "chrome.exe", (10, 10, 900, 600), false, false);
    let firefox = env_win(22, 2002, "firefox.exe", (50, 20, 900, 600), false, false);
    let mut b = test_world(203);
    spawn(&mut b, 300.0);
    env_submit(&mut b, env_snap(1000, 0.0, vec![chrome.clone()], Some(21)));
    assert_eq!(count_events(&b, "environment_foreground_changed"), 1);
    env_submit(&mut b, env_snap(2000, 0.0, vec![firefox.clone()], Some(22)));
    assert_eq!(b.environment_context().context_kind, EnvironmentContextKind::Browsing);
    assert_eq!(b.environment_context().active_application.unwrap().process_name, "firefox.exe");
    assert_eq!(
        count_events(&b, "environment_foreground_changed"),
        1,
        "same-category switch is below default significance threshold"
    );
    assert_eq!(count_events(&b, "environment_context_changed"), 1);
    assert_eq!(count_events(&b, "environment_application_closed"), 1);
    assert_eq!(count_events(&b, "environment_application_opened"), 2);
    // Lowering the threshold logs it with low significance.
    env_update_settings(&mut b, |e| e.min_significance = 0.0);
    env_submit(&mut b, env_snap(3000, 0.0, vec![chrome.clone()], Some(21)));
    let recs = env_records(&b, "environment_foreground_changed");
    assert_eq!(recs.len(), 2);
    assert_eq!(recs.last().unwrap().significance, 10.0);

    // 3. Development → Gaming is a high-priority transition with high significance.
    let mut c = test_world(204);
    spawn(&mut c, 300.0);
    let dev = env_win(31, 3001, "pycharm64.exe", (100, 100, 900, 600), false, false);
    let game = env_win(32, 3002, "cs2.exe", (0, 0, 1920, 1040), false, true);
    env_submit(&mut c, env_snap(1000, 0.0, vec![dev.clone()], Some(31)));
    env_submit(&mut c, env_snap(2000, 0.0, vec![game.clone()], Some(32)));
    let ctx = c.environment_context();
    assert_eq!(ctx.context_kind, EnvironmentContextKind::Gaming);
    assert_eq!(ctx.active_application.unwrap().category, ApplicationCategory::Gaming);
    let recs = env_records(&c, "environment_context_changed");
    assert!(recs.iter().any(|r| matches!(
        r.event,
        EnvironmentEvent::ContextChanged {
            from: EnvironmentContextKind::Development,
            to: EnvironmentContextKind::Gaming
        }
    ) && r.significance >= 69.0));
    let fg = env_records(&c, "environment_foreground_changed");
    assert!(fg.last().unwrap().significance >= 64.0);
    assert_eq!(count_events(&c, "environment_fullscreen_started"), 1);
    assert!(c.environment_context().fullscreen_active);
}

#[test]
fn environment_idle_away_return_durations_and_aggregate_history() {
    let mut w = test_world(205);
    let e = spawn(&mut w, 300.0);
    let id = id_of(&w, e);
    let code = env_win(10, 1000, "Code.exe", (500, 200, 800, 500), false, false);
    env_submit(&mut w, env_snap(1000, 0.0, vec![code.clone()], Some(10)));
    assert_eq!(w.environment_context().user_activity, UserActivity::Active);
    assert_eq!(w.environment_context().context_kind, EnvironmentContextKind::Development);

    // Idle threshold 120 s.
    env_submit(&mut w, env_snap(2000, 125.0, vec![code.clone()], Some(10)));
    let ctx = w.environment_context();
    assert_eq!(ctx.user_activity, UserActivity::Idle);
    assert_eq!(ctx.context_kind, EnvironmentContextKind::Idle);
    assert_eq!(ctx.idle_duration_seconds, 125);
    assert!(has_event(&w, "environment_user_idle"));

    // Away threshold 600 s.
    env_submit(&mut w, env_snap(3000, 605.0, vec![code.clone()], Some(10)));
    let ctx = w.environment_context();
    assert_eq!(ctx.user_activity, UserActivity::Away);
    assert_eq!(ctx.context_kind, EnvironmentContextKind::Away);
    assert!(has_event(&w, "environment_user_away"));
    assert!(has_event(&w, "environment_application_closed") == false, "code stays open");

    // Return after Away: user input resets idle to 0.
    env_submit(&mut w, env_snap(4000, 0.0, vec![code.clone()], Some(10)));
    let ctx = w.environment_context();
    assert_eq!(ctx.user_activity, UserActivity::Active);
    assert_eq!(ctx.context_kind, EnvironmentContextKind::Development);
    let active_events = env_records(&w, "environment_user_active");
    assert_eq!(active_events.len(), 2, "initial Active + return Active");
    assert!(active_events.last().unwrap().significance >= 79.0);
    let ctx_events = env_records(&w, "environment_context_changed");
    assert!(ctx_events.iter().any(|r| matches!(
        r.event,
        EnvironmentEvent::ContextChanged {
            from: EnvironmentContextKind::Away,
            to: EnvironmentContextKind::Development
        }
    ) && r.significance >= 79.0));
    assert_eq!(w.environment_aggregate().returned_from_away, 1);
    w.step_once();
    let e = env_entity(&w, &id);
    assert!(w
        .world
        .get::<MemoryBank>(e)
        .unwrap()
        .iter_all()
        .any(|m| m.context.contains("вернулся")));

    // Active duration/usage accumulate over simulated time.
    let t0 = w.environment_context().active_application_duration_seconds;
    w.run_for(3.0);
    let t1 = w.environment_context().active_application_duration_seconds;
    assert!(t1 >= t0 + 2, "active app duration advances: {t0} -> {t1}");
    assert!(w.environment_aggregate().category_seconds.get(&ApplicationCategory::Development).copied().unwrap_or(0) >= 2);

    // Switching app resets the active-duration counter and accumulates aggregate sessions.
    let excel = env_win(12, 1002, "EXCEL.EXE", (200, 200, 800, 500), false, false);
    env_submit(&mut w, env_snap(5000, 0.0, vec![excel.clone()], Some(12)));
    let ctx = w.environment_context();
    assert_eq!(ctx.context_kind, EnvironmentContextKind::Office);
    assert_eq!(ctx.active_application_duration_seconds, 0);
    let agg = w.environment_aggregate();
    assert_eq!(agg.total_switches, 1);
    assert_eq!(agg.category_sessions.get(&ApplicationCategory::Office), Some(&1));
}

#[test]
fn environment_minimized_windows_stay_open_but_are_not_active() {
    let mut w = test_world(206);
    spawn(&mut w, 300.0);
    let code = env_win(10, 1000, "Code.exe", (500, 200, 800, 500), false, false);
    env_submit(&mut w, env_snap(1000, 0.0, vec![code.clone()], Some(10)));
    assert_eq!(count_events(&w, "environment_application_opened"), 1);
    let minimized = env_win(10, 1000, "Code.exe", (500, 200, 800, 500), true, false);
    env_submit(&mut w, env_snap(2000, 0.0, vec![minimized], Some(10)));
    let ctx = w.environment_context();
    assert!(ctx.active_application.is_none(), "minimized app is not active");
    assert_eq!(ctx.open_applications.len(), 1, "minimized app remains open");
    assert_eq!(count_events(&w, "environment_application_closed"), 0, "minimize is not close");
}

#[test]
fn environment_ignored_apps_privacy_mode_disabled_and_categories() {
    let mut w = test_world(207);
    spawn(&mut w, 300.0);
    env_update_settings(&mut w, |e| {
        assert!(e.toggle_ignored("secret.exe"));
    });
    let secret = env_win(1, 500, "secret.exe", (100, 100, 600, 400), false, false);
    let code = env_win(2, 501, "Code.exe", (300, 200, 800, 500), false, false);
    env_submit(&mut w, env_snap(1000, 0.0, vec![secret, code], Some(1)));
    let ctx = w.environment_context();
    assert!(ctx.active_application.is_none(), "ignored app excluded from active context");
    assert_eq!(ctx.open_applications.len(), 1);
    assert_eq!(ctx.open_applications[0].process_name, "Code.exe");
    assert!(w
        .log()
        .entries
        .iter()
        .all(|e| !e.message.to_lowercase().contains("secret")
            && !e.data_json.to_lowercase().contains("secret")));
    assert_eq!(count_events(&w, "environment_application_opened"), 1);
    assert!(!has_event(&w, "environment_foreground_changed"), "ignored foreground yields no event");

    // Privacy Mode: stops collection/analysis without deleting aggregates or settings.
    let agg_before = w.environment_aggregate();
    env_update_settings(&mut w, |e| e.privacy_mode = true);
    let log_before = w.log().entries.len();
    env_submit(
        &mut w,
        env_snap(
            2000,
            0.0,
            vec![env_win(3, 502, "cs2.exe", (0, 0, 1200, 800), false, false)],
            Some(3),
        ),
    );
    let ctx = w.environment_context();
    assert!(ctx.privacy_mode && !ctx.enabled);
    assert!(ctx.open_applications.is_empty() && ctx.active_application.is_none());
    assert_eq!(w.log().entries.len(), log_before, "no new events in privacy mode");
    assert_eq!(w.environment_aggregate().total_events, agg_before.total_events);
    // The snapshot queue is ignored; after disabling privacy the context starts fresh.
    env_update_settings(&mut w, |e| e.privacy_mode = false);
    w.step_once();
    assert!(!w.environment_context().privacy_mode);

    // Fully disabled: no analysis/events, but the rest of the simulation keeps working.
    env_update_settings(&mut w, |e| e.enabled = false);
    let env_before = w.log().entries.iter().filter(|e| e.kind.starts_with("environment_")).count();
    env_submit(&mut w, env_snap(3000, 0.0, vec![env_win(4, 503, "Code.exe", (0, 0, 800, 600), false, false)], Some(4)));
    let ctx = w.environment_context();
    assert!(!ctx.enabled);
    assert_eq!(ctx.context_kind, EnvironmentContextKind::Disabled);
    assert_eq!(w.log().entries.iter().filter(|e| e.kind.starts_with("environment_")).count(), env_before);
    w.run_for(0.5);
    assert!(w.world_time() > 0.5);

    // Disabled category: applications of that category are excluded from all analysis.
    env_update_settings(&mut w, |e| {
        e.enabled = true;
        e.set_category_enabled(ApplicationCategory::Development, false);
        e.applications.clear();
    });
    let opened_before = count_events(&w, "environment_application_opened");
    let env_before = w.log().entries.len();
    env_submit(&mut w, env_snap(4000, 0.0, vec![env_win(5, 504, "Code.exe", (0, 0, 800, 600), false, false)], Some(5)));
    let ctx = w.environment_context();
    assert!(ctx.active_application.is_none());
    assert!(ctx.open_applications.is_empty());
    assert_eq!(count_events(&w, "environment_application_opened"), opened_before, "disabled category excluded from analysis");
    assert!(w.log().entries[env_before..].iter().all(|e| !e.kind.starts_with("environment_") || !e.data_json.contains("Code.exe")));
}

#[test]
fn environment_behavior_modifiers_are_soft_profile_driven_and_traced() {
    let mut w = test_world(208);
    let e = spawn(&mut w, 300.0);
    let code = env_win(10, 1000, "Code.exe", (500, 200, 800, 500), false, false);
    env_submit(&mut w, env_snap(1000, 0.0, vec![code.clone()], Some(10)));
    let ctx = w.environment_context();
    let reg = w.registry();
    let def = reg.pack("drunk-kent").unwrap().definition.clone();
    let settings = w.settings().environment.clone();

    let f_work = crate::environment::behavior_factor(&def, &ctx, &settings, CharacterState::Working, false);
    assert!(f_work > 1.0 && f_work <= 1.35, "development softly boosts Working: {f_work}");
    assert_eq!(
        crate::environment::behavior_factor(&def, &ctx, &settings, CharacterState::Playing, false),
        1.0
    );
    // Different character interest → different (still soft) modifier.
    let mut dull = def.clone();
    dull.environment.category_interest.insert(ApplicationCategory::Development, 0.5);
    let f_dull = crate::environment::behavior_factor(&dull, &ctx, &settings, CharacterState::Working, false);
    assert!(f_dull > 1.0 && f_dull < f_work);

    // Pending window approach boosts Walking (FSM still decides); it never selects a state.
    let f_walk = crate::environment::behavior_factor(&def, &ctx, &settings, CharacterState::Walking, true);
    assert!(f_walk > 2.0 && f_walk <= 8.0);

    // Disabled/private/fullscreen-protected contexts are neutral.
    let mut off = settings.clone();
    off.enabled = false;
    assert_eq!(crate::environment::behavior_factor(&def, &ctx, &off, CharacterState::Working, false), 1.0);
    let mut priv_s = settings.clone();
    priv_s.privacy_mode = true;
    assert_eq!(crate::environment::behavior_factor(&def, &ctx, &priv_s, CharacterState::Working, false), 1.0);
    let mut fs_ctx = ctx.clone();
    fs_ctx.fullscreen_active = true;
    fs_ctx.reactions_suppressed = true;
    let mut fs_on = settings.clone();
    fs_on.fullscreen_protection = true;
    assert_eq!(crate::environment::behavior_factor(&def, &fs_ctx, &fs_on, CharacterState::Working, false), 1.0);
    fs_ctx.reactions_suppressed = false;
    fs_ctx.fullscreen_active = false;
    assert!(crate::environment::behavior_factor(&def, &fs_ctx, &settings, CharacterState::Working, false) > 1.0);

    // Gaming context boosts Playing more for the interested/playful profile.
    let game = env_win(11, 1001, "cs2.exe", (0, 0, 1200, 800), false, false);
    env_submit(&mut w, env_snap(2000, 0.0, vec![game], Some(11)));
    let game_ctx = w.environment_context();
    let f_play = crate::environment::behavior_factor(&def, &game_ctx, &settings, CharacterState::Playing, false);
    assert!(f_play > 1.0 && f_play <= 1.35);
    let mut uninterested = def.clone();
    uninterested.environment.category_interest.insert(ApplicationCategory::Gaming, 0.5);
    let f_play_low = crate::environment::behavior_factor(&uninterested, &game_ctx, &settings, CharacterState::Playing, false);
    assert!(f_play_low < f_play);

    // Candidate trace records the environment factor for the next action choice.
    {
        let mut needs = w.world.get_mut::<Needs>(e).unwrap();
        needs.set("work_desire", 85.0);
        needs.set("energy", 80.0);
        needs.set("irritation", 5.0);
    }
    // Back to Development so Working gets the environment factor.
    env_submit(&mut w, env_snap(3000, 0.0, vec![code], Some(10)));
    set_brain(&mut w, e, |b| {
        b.state = CharacterState::Idle;
        b.decision_timer = 0.0;
        b.state_duration = 0.0;
        b.state_cooldowns.clear();
    });
    w.step_once();
    let trace = w.world.get::<DecisionTrace>(e).expect("trace");
    if let Some(working) = trace.candidates.iter().find(|c| c.state == CharacterState::Working) {
        assert!(working.environment > 1.0, "Working candidate has environment factor {}", working.environment);
    }
}

#[test]
fn environment_context_dialogue_is_delayed_cancellable_and_antispam() {
    let mut w = test_world(209);
    let e = spawn(&mut w, 300.0);
    let id = id_of(&w, e);
    env_update_settings(&mut w, |env| {
        env.dialogue_frequency = EnvironmentDialogueFrequency::Often;
        env.dialogue_delay_secs = 0.05;
        env.reaction_cooldown_secs = 0.0;
        env.context_dialogue = true;
        env.fullscreen_protection = true;
    });
    // Make the character very curious/playful/friendly for a high but still probabilistic chance.
    {
        let mut p = w.world.get_mut::<Personality>(e).unwrap();
        p.base.curiosity = 100.0;
        p.traits.curiosity = 100.0;
        p.base.playfulness = 100.0;
        p.traits.playfulness = 100.0;
        p.base.sociability = 100.0;
        p.traits.sociability = 100.0;
    }
    w.world.get_mut::<Relationship>(e).unwrap().friendship = 80.0;

    let dev = env_win(10, 1000, "Code.exe", (500, 200, 800, 500), false, false);
    let game = env_win(11, 1001, "cs2.exe", (0, 0, 1400, 900), false, false);
    // Baseline Development.
    env_submit(&mut w, env_snap(1000, 0.0, vec![dev.clone()], Some(10)));
    let mut ts = 2000u64;
    let mut spoke = false;
    for i in 0..30u32 {
        let win = if i % 2 == 0 { game.clone() } else { dev.clone() };
        let hwnd = if i % 2 == 0 { 11 } else { 10 };
        env_submit(&mut w, env_snap(ts, 0.0, vec![win], Some(hwnd)));
        ts += 1000;
        for _ in 0..5 {
            w.step_once();
        }
        if w.environment_aggregate().comments_spoken >= 1 {
            spoke = true;
            break;
        }
    }
    assert!(spoke, "contextual remark eventually spoken (deterministic RNG seed)");
    assert_eq!(w.environment_aggregate().comments_spoken, 1);
    let e = env_entity(&w, &id);
    let rs = w.world.get::<EnvironmentReactionState>(e).unwrap();
    assert!(rs.dialogue_cooldown > 0.0, "remark sets dialogue cooldown");
    assert!(rs.comment_times.len() == 1);
    assert!(rs.last_commented_context.is_some());
    assert!(rs.scheduled_comment.is_none(), "scheduled remark was delivered");
    let env_phrases: Vec<String> = w
        .registry()
        .pack("drunk-kent")
        .unwrap()
        .definition
        .phrases
        .categories
        .iter()
        .filter(|(k, _)| k.starts_with("env_"))
        .flat_map(|(_, v)| v.clone())
        .collect();
    let social = w.world.get::<SocialState>(e).unwrap();
    assert!(
        social.recent_phrases.iter().any(|line| env_phrases.iter().any(|p| p == line)),
        "spoken phrase is an environment phrase: {:?}",
        social.recent_phrases
    );

    // Spamming context changes within the cooldown never produces more remarks.
    for i in 0..8u32 {
        let win = if i % 2 == 0 { dev.clone() } else { game.clone() };
        let hwnd = if i % 2 == 0 { 10 } else { 11 };
        env_submit(&mut w, env_snap(ts, 0.0, vec![win], Some(hwnd)));
        ts += 1000;
        for _ in 0..5 {
            w.step_once();
        }
    }
    assert_eq!(w.environment_aggregate().comments_spoken, 1, "dialogue cooldown prevents spam");

    // A scheduled remark is cancelled when the context changes before it is delivered.
    {
        let mut rs = w.world.get_mut::<EnvironmentReactionState>(e).unwrap();
        rs.dialogue_cooldown = 0.0;
        rs.scheduled_comment = Some(ScheduledComment {
            context: EnvironmentContextKind::Development,
            category: "env_development".into(),
            remaining_secs: 0.2,
        });
    }
    let current_kind = w.environment_context().context_kind;
    assert_ne!(current_kind, EnvironmentContextKind::Development);
    for _ in 0..20 {
        w.step_once();
    }
    let e = env_entity(&w, &id);
    let rs = w.world.get::<EnvironmentReactionState>(e).unwrap();
    assert!(rs.scheduled_comment.is_none());
    assert_eq!(w.environment_aggregate().comments_spoken, 1, "stale scheduled remark cancelled");
}

#[test]
fn environment_fullscreen_protection_suppresses_reactions_and_window_poses() {
    let mut w = test_world(210);
    let e = spawn(&mut w, 300.0);
    let id = id_of(&w, e);
    let code = env_win(10, 1000, "Code.exe", (500, 200, 800, 500), false, false);
    env_submit(&mut w, env_snap(1000, 0.0, vec![code.clone()], Some(10)));
    // Neutralize any autonomous attempt from the snapshot step so the manual request is the
    // one under test.
    w.world.get_mut::<WindowPose>(e).unwrap().clear_pose();
    assert!(w.request_window_interaction(&id, Some(WindowPoseMode::SitOnTop)));
    let game = env_win(11, 1001, "cs2.exe", (0, 0, 1920, 1040), false, true);
    env_submit(&mut w, env_snap(2000, 0.0, vec![game.clone()], Some(11)));
    let ctx = w.environment_context();
    assert!(ctx.fullscreen_active);
    assert!(ctx.reactions_suppressed, "fullscreen protection suppresses reactions");
    let e = env_entity(&w, &id);
    assert!(!w.world.get::<WindowPose>(e).unwrap().pending_approach && !w.world.get::<WindowPose>(e).unwrap().active);
    assert!(has_event(&w, "environment_fullscreen_started"));
    assert!(!w.request_window_interaction(&id, Some(WindowPoseMode::Observe)));
    assert!(w.environment_aggregate().comments_spoken == 0);
    // Disabling fullscreen protection lets reactions/poses work in fullscreen.
    env_update_settings(&mut w, |env| env.fullscreen_protection = false);
    env_submit(&mut w, env_snap(2500, 0.0, vec![game.clone()], Some(11)));
    let ctx = w.environment_context();
    assert!(ctx.fullscreen_active);
    assert!(!ctx.reactions_suppressed);
    w.request_window_interaction(&id, Some(WindowPoseMode::Observe));
    // Fullscreen ends -> event logged.
    env_update_settings(&mut w, |env| env.fullscreen_protection = true);
    starting_flow_helper(&mut w, code, &id);
    assert!(has_event(&w, "environment_fullscreen_ended"));
}

fn starting_flow_helper(w: &mut GameWorld, code: WindowInfo, id: &str) {
    env_submit(w, env_snap(3000, 0.0, vec![code], Some(10)));
    let e = env_entity(w, id);
    w.world.get_mut::<WindowPose>(e).unwrap().clear_pose();
}

#[test]
fn window_interaction_approaches_perches_on_top_and_follows_or_releases() {
    // Accelerated clock for deterministic short test steps (60 Hz is covered elsewhere).
    let mut w = test_world(211);
    let e = spawn(&mut w, 300.0);
    let id = id_of(&w, e);
    let code = env_win(42, 1000, "Code.exe", (500, 300, 800, 500), false, false);
    env_submit(&mut w, env_snap(1000, 0.0, vec![code.clone()], Some(42)));
    // Clear any autonomous attempt triggered by the snapshot step; the manual request below
    // is deterministic (no cooldown exists anymore).
    w.world.get_mut::<WindowPose>(e).unwrap().clear_pose();

    // Manual request goes through the existing FSM Walking state + movement (no cooldown gate).
    let mut attempts = 0;
    loop {
        let pose = w.world.get::<WindowPose>(e).unwrap().clone();
        if pose.active {
            break;
        }
        if !pose.pending_approach && brain(&w, e).state == CharacterState::Idle {
            assert!(w.request_window_interaction(&id, Some(WindowPoseMode::SitOnTop)), "request accepted while Idle");
        }
        w.step_once();
        attempts += 1;
        assert!(attempts < 3000, "window approach eventually arrives (pose={:?})", w.world.get::<WindowPose>(e));
    }
    let pose = w.world.get::<WindowPose>(e).unwrap().clone();
    assert_eq!(pose.mode, Some(WindowPoseMode::SitOnTop));
    assert!(pose.active && pose.arrived && pose.remaining_secs > 0.0);
    assert_eq!(pose.target_hwnd, Some(42));
    let char_pos = pos(&w, e);
    assert!((char_pos.x - 900.0).abs() < 3.0, "anchor centered on window top: {}", char_pos.x);
    assert!((char_pos.y - 300.0).abs() < 0.5, "feet on top border: {}", char_pos.y);
    assert_eq!(brain(&w, e).state, CharacterState::Idle, "FSM Idle with visual pose");
    let scene = w.build_scene();
    assert!(
        scene.sprites.iter().any(|s| s.sheet.starts_with("drunk-kent:sit")),
        "window sit animation drawn: {:?}",
        scene.sprites.iter().map(|s| &s.sheet).collect::<Vec<_>>()
    );

    // Moving the window updates the anchor; resizing too.
    let moved = env_win(42, 1000, "Code.exe", (600, 320, 700, 450), false, false);
    env_submit(&mut w, env_snap(2000, 0.0, vec![moved], Some(42)));
    let pose = w.world.get::<WindowPose>(e).unwrap().clone();
    let char_pos = pos(&w, e);
    assert!(pose.active && pose.arrived);
    assert!((char_pos.x - 950.0).abs() < 3.0, "follows moved window: {}", char_pos.x);
    assert!((char_pos.y - 320.0).abs() < 0.5, "follows moved top edge: {}", char_pos.y);
    let rect = WindowRect::new(700, 360, 500, 350);
    let resized = env_win(42, 1000, "Code.exe", (rect.x, rect.y, rect.width, rect.height), false, false);
    env_submit(&mut w, env_snap(3000, 0.0, vec![resized], Some(42)));
    let char_pos = pos(&w, e);
    assert!((char_pos.x - 950.0).abs() < 3.0, "follows resized center: {}", char_pos.x);
    assert!((char_pos.y - 360.0).abs() < 0.5);

    // Minimizing the window releases the pose back to the desktop floor.
    let minimized = env_win(42, 1000, "Code.exe", (700, 360, 500, 350), true, false);
    env_submit(&mut w, env_snap(4000, 0.0, vec![minimized], Some(42)));
    let pose = w.world.get::<WindowPose>(e).unwrap().clone();
    assert!(!pose.active && !pose.arrived, "minimize releases pose");
    let char_pos = pos(&w, e);
    assert!((char_pos.y - FLOOR).abs() < 0.5, "returns to desktop floor: {}", char_pos.y);
    assert!(w.environment_context().open_applications.iter().any(|a| a.process_name == "Code.exe"));

    // Restoring and perching with another existing animation (lying on top).
    env_submit(&mut w, env_snap(5000, 0.0, vec![code.clone()], Some(42)));
    w.world.get_mut::<WindowPose>(e).unwrap().clear_pose();
    let mut attempts = 0;
    loop {
        let pose = w.world.get::<WindowPose>(e).unwrap().clone();
        if pose.active && pose.mode == Some(WindowPoseMode::LieOnTop) {
            break;
        }
        if pose.active && pose.mode != Some(WindowPoseMode::LieOnTop) {
            // An autonomous attempt picked another pose first: drop it and retry manually.
            crate::environment::release_window_pose(&mut w.world, e);
        } else if !pose.active && !pose.pending_approach && brain(&w, e).state == CharacterState::Idle {
            w.request_window_interaction(&id, Some(WindowPoseMode::LieOnTop));
        }
        w.step_once();
        attempts += 1;
        assert!(attempts < 6000, "lie pose eventually activates (pose={:?})", w.world.get::<WindowPose>(e));
    }
    let scene = w.build_scene();
    assert!(scene.sprites.iter().any(|s| s.sheet.starts_with("drunk-kent:lying")));

    // Pose auto-expires after its duration; there is no cooldown afterwards.
    let mut expired = false;
    for _ in 0..4000 {
        w.step_once();
        let pose = w.world.get::<WindowPose>(e).unwrap().clone();
        if !pose.active {
            expired = true;
            break;
        }
    }
    assert!(expired, "pose expires");
    assert!((pos(&w, e).y - FLOOR).abs() < 0.5, "dismounts to the floor after expiry");
}

#[test]
fn window_interaction_disabled_or_ignored_app_blocks_requests() {
    let mut w = test_world(212);
    let e = spawn(&mut w, 300.0);
    let id = id_of(&w, e);
    let code = env_win(42, 1000, "Code.exe", (500, 300, 800, 500), false, false);
    env_submit(&mut w, env_snap(1000, 0.0, vec![code.clone()], Some(42)));
    env_update_settings(&mut w, |env| env.window_interaction = false);
    assert!(!w.request_window_interaction(&id, Some(WindowPoseMode::SitOnTop)));
    env_update_settings(&mut w, |env| env.window_interaction = true);
    // Per-app interaction permission.
    env_update_settings(&mut w, |env| {
        assert!(!env.toggle_interaction_allowed("code.exe"));
    });
    assert!(!w.request_window_interaction(&id, Some(WindowPoseMode::SitOnTop)));
    // Ignoring the active app removes it from context entirely and blocks requests.
    env_update_settings(&mut w, |env| {
        env.toggle_ignored("code.exe");
    });
    env_submit(&mut w, env_snap(2000, 0.0, vec![code], Some(42)));
    assert!(w.environment_context().active_application.is_none());
    assert!(!w.request_window_interaction(&id, Some(WindowPoseMode::SitOnTop)));
    // Restoring permission and pose with a window too close to the top (no room above) falls
    // back to the side floor placement.
    let top = env_win(43, 1001, "Code.exe", (500, 10, 800, 500), false, false);
    env_update_settings(&mut w, |env| {
        env.applications.clear();
    });
    env_submit(&mut w, env_snap(3000, 0.0, vec![top], Some(43)));
    w.world.get_mut::<WindowPose>(e).unwrap().clear_pose();
    assert!(w.request_window_interaction(&id, None), "auto mode picks available placement");
    let pose = w.world.get::<WindowPose>(e).unwrap().clone();
    assert_eq!(pose.requested_mode, Some(WindowPoseMode::StandNear));
    assert!(pose.anchor_y > 900.0, "floor placement when no room above window");
}

#[test]
fn environment_snapshot_roundtrips_aggregate_and_corrupt_field_is_lenient() {
    let mut w = test_world(213);
    let e = spawn(&mut w, 300.0);
    let id = id_of(&w, e);
    let code = env_win(42, 1000, "Code.exe", (500, 300, 800, 500), false, false);
    env_submit(&mut w, env_snap(1000, 0.0, vec![code], Some(42)));
    w.run_for(3.0);
    w.step_once();
    let agg = w.environment_aggregate();
    assert!(agg.category_seconds.get(&ApplicationCategory::Development).copied().unwrap_or(0) >= 2);
    assert!(agg.total_events >= 3);
    let save = w.save_snapshot();
    assert!(save.environment.is_some());
    let json = serde_json::to_string(&save).unwrap();
    assert!(!json.contains("Code.exe"), "aggregated snapshot stores no app names/windows");
    let restored: WorldSave = serde_json::from_str(&json).unwrap();
    let mut w2 = test_world(214);
    w2.load_snapshot(&restored).expect("snapshot loads");
    assert_eq!(w2.environment_aggregate(), agg, "aggregate history persisted");
    let ctx2 = w2.environment_context();
    assert!(!ctx2.enabled, "live windows are not persisted; context starts empty");
    assert!(ctx2.active_application.is_none());
    assert_eq!(util::character_entities(&w2.world).len(), 1);
    // Corrupt environment field falls back to an empty aggregate without losing the world.
    let mut bad = restored.clone();
    bad.environment = Some(serde_json::json!({"category_seconds": "broken"}));
    let mut w3 = test_world(215);
    w3.load_snapshot(&bad).expect("corrupt aggregate is lenient");
    assert_eq!(w3.environment_aggregate(), EnvironmentAggregate::default());
    assert_eq!(util::character_entities(&w3.world).len(), 1);
    // Old (pre-v3) snapshot with no environment field also loads with defaults.
    let mut old = restored.clone();
    old.environment = None;
    let mut w4 = test_world(216);
    w4.load_snapshot(&old).expect("old snapshot loads");
    assert_eq!(w4.environment_aggregate(), EnvironmentAggregate::default());
    let e = env_entity(&w, &id);
    assert!(w.world.get::<WindowPose>(e).is_some());
    assert!(w.world.get::<EnvironmentReactionState>(e).is_some());
    let e4 = util::character_by_instance(&w4.world, &id).unwrap();
    assert!(w4.world.get::<WindowPose>(e4).is_some());
}

#[test]
fn environment_replay_is_deterministic_for_same_seed_and_inputs() {
    fn run(seed: u64) -> (Vec<(String, String)>, desktop_kents_core::EnvironmentContext, CharacterState) {
        let mut w = test_world(seed);
        let e = spawn(&mut w, 400.0);
        let dev = env_win(10, 1000, "Code.exe", (500, 200, 800, 500), false, false);
        let game = env_win(11, 1001, "cs2.exe", (0, 0, 1400, 900), false, false);
        let browser = env_win(12, 1002, "firefox.exe", (50, 50, 900, 600), false, false);
        let seq = [
            env_snap(1000, 0.0, vec![dev.clone()], Some(10)),
            env_snap(2000, 0.0, vec![dev.clone(), browser.clone()], Some(10)),
            env_snap(3000, 0.0, vec![game.clone()], Some(11)),
            env_snap(4000, 130.0, vec![game.clone()], Some(11)),
            env_snap(5000, 0.0, vec![browser.clone()], Some(12)),
            env_snap(6000, 610.0, vec![browser.clone()], Some(12)),
            env_snap(7000, 0.0, vec![dev.clone()], Some(10)),
        ];
        for snap in seq {
            w.submit_environment_snapshot(snap);
            for _ in 0..12 {
                w.step_once();
            }
        }
        let env_log = w
            .log()
            .entries
            .iter()
            .filter(|e| e.kind.starts_with("environment_"))
            .map(|e| (e.kind.clone(), e.data_json.clone()))
            .collect();
        let ctx = w.environment_context();
        let state = brain(&w, e).state;
        (env_log, ctx, state)
    }
    let a = run(777);
    let b = run(777);
    assert_eq!(a.0, b.0, "identical environment event sequence and timestamps");
    assert_eq!(a.1, b.1, "identical environment context");
    assert_eq!(a.2, b.2, "deterministic FSM state from same seed/events");
    assert!(!a.0.is_empty());
}


#[test]
fn window_pose_release_uses_offset_monitor_floor_and_stays_on_work_area() {
    let geometry = WorldGeometry::from_work_areas(
        vec![
            WorkArea::new(0.0, 0.0, 1920.0, 1040.0),
            WorkArea::new(1920.0, 300.0, 1280.0, 720.0),
        ],
        2.0,
    );
    let mut w = world_with(test_settings(), geometry, 217);
    let e = spawn(&mut w, 300.0);
    {
        let mut pose = w.world.get_mut::<WindowPose>(e).unwrap();
        pose.active = true;
        pose.arrived = true;
        pose.mode = Some(WindowPoseMode::SitOnTop);
        pose.anchor_x = 2300.0;
        pose.anchor_y = 420.0;
        pose.remaining_secs = 10.0;
    }
    crate::environment::release_window_pose(&mut w.world, e);
    let p = pos(&w, e);
    // Right monitor floor = 300 + 720 - 6 * 2 = 1008; anchor stays on the right monitor.
    assert!((p.y - 1008.0).abs() < 0.1, "offset monitor floor: {}", p.y);
    assert!(p.x >= 1920.0 && p.x <= 3200.0, "stay on right monitor: {}", p.x);
    let pose = w.world.get::<WindowPose>(e).unwrap();
    assert!(!pose.active && !pose.arrived);
}


#[test]
fn window_interaction_is_lively_without_cooldown() {
    let mut w = test_world(218);
    let e = spawn(&mut w, 300.0);
    let id = id_of(&w, e);
    let code = env_win(42, 1000, "Code.exe", (500, 300, 800, 500), false, false);
    env_submit(&mut w, env_snap(1000, 0.0, vec![code.clone()], Some(42)));

    // No initial cooldown: an idle character notices the active window on his own and perches.
    let mut first_pose = false;
    for _ in 0..900 {
        w.step_once();
        if w.world.get::<WindowPose>(e).unwrap().active {
            first_pose = true;
            break;
        }
    }
    assert!(first_pose, "autonomously perches without an initial cooldown");
    assert!(w.environment_aggregate().window_interactions >= 1);

    // Wait for the pose to expire; it must end without leaving a cooldown behind.
    let mut expired = false;
    let mut expired_at = 0usize;
    for step in 0..4000 {
        w.step_once();
        let pose = w.world.get::<WindowPose>(e).unwrap();
        if !pose.active && !pose.pending_approach {
            expired = true;
            expired_at = step;
            break;
        }
    }
    assert!(expired, "window pose expires after its configured duration");

    // Immediately after expiry there is no cooldown gate: a manual request is accepted right
    // away (previously the 240 s / minimum-2 s cooldown rejected it).
    let before = w.environment_aggregate().window_interactions;
    let pose = w.world.get::<WindowPose>(e).unwrap().clone();
    assert!(!pose.active && !pose.pending_approach);
    let brain_idle = brain(&w, e).state == CharacterState::Idle;
    if brain_idle {
        assert!(
            w.request_window_interaction(&id, Some(WindowPoseMode::LieOnTop)),
            "manual request accepted immediately after expiry (no cooldown)"
        );
        // And the pose can be reached again through the normal FSM/movement pipeline.
        let mut re_perched = false;
        for _ in 0..900 {
            w.step_once();
            let p = w.world.get::<WindowPose>(e).unwrap();
            if p.active && p.mode == Some(WindowPoseMode::LieOnTop) {
                re_perched = true;
                break;
            }
        }
        assert!(re_perched, "re-perches immediately after expiry (expired_at={expired_at})");
        assert!(w.environment_aggregate().window_interactions > before);
    } else {
        // Even if the FSM already moved him into another state, the pose ended cleanly and
        // nothing in WindowPose blocks future requests.
        assert!(pose.requested_mode.is_none());
    }
}
