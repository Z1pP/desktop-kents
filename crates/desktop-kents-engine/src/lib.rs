//! Desktop Kents simulation engine.
//!
//! A single Bevy ECS world runs all gameplay rules from data-driven character packs: needs,
//! the finite-state behavior machine, walking, the drinking flow, item physics, virtual pranks,
//! timers and break offers. The engine is platform independent: it never touches OS APIs, real
//! files or the desktop, and its only outputs are ECS state changes, [`GameEvent`] messages and a
//! renderer-agnostic [`DrawList`] scene.

pub mod behavior;
pub mod commands;
pub mod drinking;
pub mod environment;
pub mod items;
pub mod layout;
pub mod needs_sys;
pub mod personality;
pub mod pointer;
pub mod resources;
pub mod scene;
pub mod snapshot;
pub mod step;
pub mod util;
#[cfg(test)]
mod tests;

use bevy_ecs::message::Messages;
use bevy_ecs::world::World;
use desktop_kents_core::characters::CharacterRegistry;
use desktop_kents_core::components::{CharacterBrain, CharacterIdentity, Item, Position, Velocity};
use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::save::{SaveError, WorldSave};
use desktop_kents_core::view::DrawList;
use desktop_kents_core::{
    EventLog, EventLogEntry, GameCommand, GameEvent, GameSettings, WorldGeometry,
};
use std::sync::Arc;

pub use behavior::DEFAULT_BREAK_OFFER_PHRASE;
pub use layout::{
    BREAK_BUTTON_LABEL, FAKE_ICON_CELL_H_BASE, FAKE_ICON_CELL_W_BASE, FAKE_ICON_SPRITE_BASE,
    TRASH_BIN_SIZE_BASE,
};
pub use personality::{
    LocalTime, Observation, ObservationBuffer, PersonalityDiagnostics, PersonalityTimers,
    SocialGate, WeightFactors,
};
pub use environment::{
    EnvironmentInputBuffer, EnvironmentReactionEvent, EnvironmentTracker, comment_chance,
};
pub use pointer::{cancel_pointer, hit_test, pointer_down, pointer_move, pointer_up, refresh_hover};
pub use resources::{
    ActiveTimer, Definitions, DragState, HitTarget, PointerDown, PointerState, PointerUp, RngRes,
    Timers, WorldClock,
};
pub use scene::build_scene;
pub use snapshot::{apply_save, build_save};
pub use step::step_world;

/// Fixed simulation timestep: 60 Hz, independent of the render frame rate.
pub const FIXED_DT: f32 = 1.0 / 60.0;
/// Maximum number of fixed steps executed for one rendered frame (spiral-of-death guard).
pub const MAX_STEPS_PER_ADVANCE: u32 = 16;
/// Upper bound applied to one `advance(dt)` delta (seconds).
pub const MAX_FRAME_DT: f32 = 0.25;
/// Capacity of the in-memory event log ring buffer.
pub const EVENT_LOG_CAPACITY: usize = 4_000;

/// The game world: a Bevy ECS [`World`] plus a fixed-step accumulator and pause flag.
///
/// The host application feeds real frame time into [`GameWorld::advance`], translates OS input
/// into [`GameWorld::pointer_move`] / [`pointer_down`] / [`pointer_up`] and UI commands into
/// [`GameWorld::send`], then asks for [`GameWorld::build_scene`] to draw a frame.
pub struct GameWorld {
    pub world: World,
    pub paused: bool,
    pub accumulator: f32,
    pub fixed_dt: f32,
    pub step_count: u64,
}

impl GameWorld {
    /// Creates a new empty game world (no characters yet).
    pub fn new(
        registry: CharacterRegistry,
        geometry: WorldGeometry,
        settings: GameSettings,
        seed: Option<u64>,
    ) -> Self {
        let mut world = World::new();
        world.insert_resource(Definitions(Arc::new(registry)));
        world.insert_resource(geometry);
        world.insert_resource(settings.sanitized());
        world.insert_resource(match seed {
            Some(seed) => RngRes::new(seed),
            None => RngRes::from_entropy(),
        });
        world.insert_resource(Timers::default());
        world.insert_resource(PointerState::default());
        world.insert_resource(EventLog::new(EVENT_LOG_CAPACITY));
        world.insert_resource(WorldClock::default());
        world.insert_resource(personality::ObservationBuffer::default());
        world.insert_resource(personality::LocalTime::default());
        world.insert_resource(personality::SocialGate::default());
        world.insert_resource(personality::PersonalityDiagnostics::default());
        world.insert_resource(personality::PersonalityTimers::default());
        world.insert_resource(environment::EnvironmentInputBuffer::default());
        world.insert_resource(environment::EnvironmentTracker::default());
        world.insert_resource(desktop_kents_core::EnvironmentContext::default());
        world.insert_resource(Messages::<GameEvent>::default());
        world.insert_resource(Messages::<GameCommand>::default());
        Self {
            world,
            paused: false,
            accumulator: 0.0,
            fixed_dt: FIXED_DT,
            step_count: 0,
        }
    }

    /// Enqueues a command executed at the beginning of the next fixed step.
    pub fn send(&mut self, command: GameCommand) {
        let _ = self.world.write_message(command);
    }

    /// Advances the simulation by real time `dt` (seconds). Does nothing while paused.
    /// Returns the number of fixed steps executed.
    pub fn advance(&mut self, dt: f32) -> u32 {
        if self.paused || !dt.is_finite() || dt <= 0.0 {
            return 0;
        }
        let dt = dt.min(MAX_FRAME_DT);
        self.accumulator += dt;
        let mut steps = 0u32;
        while self.accumulator >= self.fixed_dt && steps < MAX_STEPS_PER_ADVANCE {
            self.step_once();
            self.accumulator -= self.fixed_dt;
            steps += 1;
        }
        if steps >= MAX_STEPS_PER_ADVANCE {
            // Drop the backlog instead of spiralling when the host stalls.
            self.accumulator = 0.0;
        }
        steps
    }

    /// Executes exactly one fixed simulation step (ignores the pause flag; used by tests and by
    /// `advance`).
    pub fn step_once(&mut self) {
        step_world(&mut self.world, self.fixed_dt);
        self.step_count += 1;
    }

    /// Runs the simulation for `seconds` of game time regardless of the pause flag (tests,
    /// deterministic tooling). Returns the number of fixed steps executed.
    pub fn run_for(&mut self, seconds: f32) -> u64 {
        if !seconds.is_finite() || seconds <= 0.0 {
            return 0;
        }
        let steps = ((seconds / self.fixed_dt) + 1e-3).floor().max(0.0) as u64;
        for _ in 0..steps {
            self.step_once();
        }
        steps
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.paused != paused {
            self.paused = paused;
            if !paused {
                self.accumulator = 0.0;
            }
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Replaces settings (sanitised). When break frequency or auto-offer mode changes, automatic
    /// break-offer timers of all characters are re-armed with the new interval.
    pub fn set_settings(&mut self, settings: GameSettings) {
        let new = settings.sanitized();
        let old = self.settings();
        self.world.insert_resource(new.clone());
        if new.auto_break_offers != old.auto_break_offers
            || new.break_frequency != old.break_frequency
        {
            self.rearm_auto_break_timers();
        }
    }

    fn rearm_auto_break_timers(&mut self) {
        let defs = self.registry();
        let settings = self.settings();
        for entity in util::character_entities(&self.world) {
            let identity = self.world.get::<CharacterIdentity>(entity).cloned();
            let Some(identity) = identity else {
                continue;
            };
            let interval = defs
                .pack(&identity.pack_id)
                .map(|p| {
                    settings
                        .break_frequency
                        .tuning(&p.definition.behavior.breaks)
                        .auto_interval_secs
                })
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(0.0);
            if let Some(mut brain) = self.world.get_mut::<CharacterBrain>(entity) {
                brain.auto_break_timer = interval;
            }
        }
    }

    pub fn settings(&self) -> GameSettings {
        self.world.resource::<GameSettings>().clone()
    }

    pub fn geometry(&self) -> WorldGeometry {
        self.world.resource::<WorldGeometry>().clone()
    }

    /// Replaces monitor geometry / world scale, keeps characters on the floor and clamps items
    /// inside the new virtual desktop.
    pub fn set_geometry(&mut self, geometry: WorldGeometry) {
        let defs = self.registry();
        for entity in util::character_entities(&self.world) {
            // Geometry changes relocate characters to the new floor; drop any window perch.
            environment::release_window_pose(&mut self.world, entity);
            let identity = self.world.get::<CharacterIdentity>(entity).cloned();
            let Some(identity) = identity else {
                continue;
            };
            let Some(pack) = defs.pack(&identity.pack_id) else {
                continue;
            };
            let half_w = pack.definition.sprite.width * 0.5 * geometry.world_scale;
            let Some(pos) = self.world.get::<Position>(entity).copied() else {
                continue;
            };
            let x = geometry.clamp_x(pos.x(), half_w);
            let y = geometry.floor_y_at(x);
            if let Some(mut p) = self.world.get_mut::<Position>(entity) {
                p.0 = Vec2::new(x, y);
            }
        }
        for entity in util::item_entities(&self.world) {
            let item = self.world.get::<Item>(entity).cloned();
            let Some(item) = item else {
                continue;
            };
            if !item.is_active() {
                continue;
            }
            let half_w = defs
                .item(&item.def_id)
                .map(|r| geometry.px(r.def.size[0] * 0.5).max(1.0))
                .unwrap_or_else(|| geometry.px(8.0));
            let Some(pos) = self.world.get::<Position>(entity).copied() else {
                continue;
            };
            let x = geometry.clamp_x(pos.x(), half_w);
            let floor = geometry.floor_y_at(x);
            let mut y = pos.y();
            let mut on_ground = item.on_ground;
            if !item.dragged && (on_ground || y >= floor) {
                y = floor;
                on_ground = true;
                if let Some(mut v) = self.world.get_mut::<Velocity>(entity) {
                    v.0.y = 0.0;
                }
            }
            if let Some(mut p) = self.world.get_mut::<Position>(entity) {
                p.0 = Vec2::new(x, y);
            }
            if let Some(mut it) = self.world.get_mut::<Item>(entity) {
                it.on_ground = on_ground;
            }
        }
        self.world.insert_resource(geometry);
        pointer::refresh_hover(&mut self.world);
    }

    pub fn registry(&self) -> Arc<CharacterRegistry> {
        self.world.resource::<Definitions>().0.clone()
    }

    pub fn world_time(&self) -> f64 {
        self.world.resource::<WorldClock>().time
    }

    /// Sets the local hour (`0..24`) used for the soft daily routine preferences.
    pub fn set_local_time(&mut self, hour: f32) {
        let hour = if hour.is_finite() {
            hour.rem_euclid(24.0)
        } else {
            12.0
        };
        self.world.insert_resource(personality::LocalTime { hour });
    }

    /// Current local hour used by the routine system.
    pub fn local_hour(&self) -> f32 {
        personality::local_hour(&self.world)
    }

    /// Suppresses or re-enables autonomous social initiatives (open UI panels, dragging, ...).
    pub fn set_social_suppressed(&mut self, suppressed: bool) {
        self.world
            .insert_resource(personality::SocialGate { suppressed });
    }

    pub fn social_suppressed(&self) -> bool {
        personality::social_suppressed(&self.world)
    }

    /// Enables/disables personality decision-trace diagnostics (off by default in Release).
    pub fn set_personality_diagnostics(&mut self, enabled: bool) {
        self.world
            .insert_resource(personality::PersonalityDiagnostics { enabled });
    }

    pub fn personality_diagnostics_enabled(&self) -> bool {
        personality::diagnostics_enabled(&self.world)
    }

    /// Queues a raw environment snapshot from the platform adapter (consumed on the next fixed
    /// step; bounded, never persisted). Tests/tools can call this directly with deterministic
    /// snapshots to replay environment scenarios without Windows.
    pub fn submit_environment_snapshot(&mut self, snapshot: desktop_kents_core::EnvironmentSnapshot) {
        environment::queue_environment_snapshot(&mut self.world, snapshot);
    }

    /// Current unified environment context.
    pub fn environment_context(&self) -> desktop_kents_core::EnvironmentContext {
        self.world
            .get_resource::<desktop_kents_core::EnvironmentContext>()
            .cloned()
            .unwrap_or_default()
    }

    /// Aggregated environment history (persisted in snapshots).
    pub fn environment_aggregate(&self) -> desktop_kents_core::EnvironmentAggregate {
        self.world
            .get_resource::<EnvironmentTracker>()
            .map(|t| t.aggregate.clone())
            .unwrap_or_default()
    }

    /// Requests a visual window interaction for a character (manual bypasses cooldown/chance but
    /// still respects settings, Privacy Mode, ignore rules and fullscreen protection).
    pub fn request_window_interaction(
        &mut self,
        instance_id: &str,
        mode: Option<desktop_kents_core::WindowPoseMode>,
    ) -> bool {
        let Some(entity) = util::character_by_instance(&self.world, instance_id) else {
            return false;
        };
        environment::request_window_interaction(&mut self.world, entity, mode, true)
    }

    pub fn log(&self) -> &EventLog {
        self.world.resource::<EventLog>()
    }

    /// New event-log entries with sequence number greater than `after_seq`.
    pub fn log_since(&self, after_seq: u64) -> Vec<EventLogEntry> {
        self.log().since(after_seq).cloned().collect()
    }

    pub fn timers(&self) -> Vec<ActiveTimer> {
        self.world.resource::<Timers>().active.clone()
    }

    /// Builds a snapshot of the current world state (for autosave / exit save).
    pub fn save_snapshot(&self) -> WorldSave {
        snapshot::build_save(&self.world)
    }

    /// Restores the world from a snapshot. Clears the fixed-step accumulator on success.
    pub fn load_snapshot(&mut self, save: &WorldSave) -> Result<(), SaveError> {
        snapshot::apply_save(&mut self.world, save)?;
        self.accumulator = 0.0;
        Ok(())
    }

    /// Produces the frame's draw list from current world state.
    pub fn build_scene(&self) -> DrawList {
        scene::build_scene(&self.world)
    }

    // --- Pointer input -----------------------------------------------------------------------

    pub fn pointer_move(&mut self, cursor: Vec2) {
        pointer::pointer_move(&mut self.world, cursor);
    }

    pub fn pointer_down(&mut self) -> PointerDown {
        pointer::pointer_down(&mut self.world)
    }

    pub fn pointer_up(&mut self) -> PointerUp {
        pointer::pointer_up(&mut self.world)
    }

    pub fn hit_test(&self, cursor: Vec2) -> Option<HitTarget> {
        pointer::hit_test(&self.world, cursor)
    }

    pub fn cancel_pointer(&mut self) {
        pointer::cancel_pointer(&mut self.world);
    }

    pub fn cursor(&self) -> Vec2 {
        self.world.resource::<PointerState>().cursor
    }

    pub fn is_dragging(&self) -> bool {
        self.world.resource::<PointerState>().is_dragging()
    }

    /// True when something interactive (character, item, break button) is under the pointer —
    /// the overlay uses this to toggle mouse click-through.
    pub fn is_hovering_interactive(&self) -> bool {
        let ps = self.world.resource::<PointerState>();
        ps.hover.is_some() || ps.dragging.is_some()
    }

    // --- Visibility ("Скрыть" / "Показать") ----------------------------------------------------

    /// Hides or shows a character on the overlay. A hidden character keeps simulating (needs,
    /// behavior, drinks, timers) but is not drawn, cannot be clicked and is not hovered.
    /// Returns `true` when the character exists.
    pub fn set_character_hidden(&mut self, instance_id: &str, hidden: bool) -> bool {
        let Some(entity) = util::character_by_instance(&self.world, instance_id) else {
            return false;
        };
        let already = self.world.get::<desktop_kents_core::CharacterHidden>(entity).is_some();
        if hidden && !already {
            self.world.entity_mut(entity).insert(desktop_kents_core::CharacterHidden);
        } else if !hidden && already {
            self.world.entity_mut(entity).remove::<desktop_kents_core::CharacterHidden>();
        }
        refresh_hover(&mut self.world);
        true
    }

    /// Hides or shows every character. Returns how many characters exist.
    pub fn set_all_characters_hidden(&mut self, hidden: bool) -> usize {
        let entities = util::character_entities(&self.world);
        for &entity in &entities {
            let already = self.world.get::<desktop_kents_core::CharacterHidden>(entity).is_some();
            if hidden && !already {
                self.world.entity_mut(entity).insert(desktop_kents_core::CharacterHidden);
            } else if !hidden && already {
                self.world.entity_mut(entity).remove::<desktop_kents_core::CharacterHidden>();
            }
        }
        refresh_hover(&mut self.world);
        entities.len()
    }

    /// True when the character with `instance_id` is currently hidden (`false` if unknown).
    pub fn is_character_hidden(&self, instance_id: &str) -> bool {
        util::character_by_instance(&self.world, instance_id)
            .map(|e| self.world.get::<desktop_kents_core::CharacterHidden>(e).is_some())
            .unwrap_or(false)
    }

    /// Instance ids of all currently hidden characters (spawn order).
    pub fn hidden_character_ids(&self) -> Vec<String> {
        util::character_entities(&self.world)
            .into_iter()
            .filter(|e| self.world.get::<desktop_kents_core::CharacterHidden>(*e).is_some())
            .filter_map(|e| {
                self.world
                    .get::<CharacterIdentity>(e)
                    .map(|i| i.instance_id.clone())
            })
            .collect()
    }

    // --- Convenience helpers for hosts / tests ------------------------------------------------

    /// Spawns a character immediately (bypasses the command queue). Prefer `send` in production.
    pub fn spawn_character_now(&mut self, pack_id: &str, x: Option<f32>) -> Option<bevy_ecs::entity::Entity> {
        commands::spawn_character(&mut self.world, pack_id, x).ok()
    }
}
