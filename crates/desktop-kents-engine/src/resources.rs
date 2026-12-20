//! Engine resources stored in the Bevy ECS world.

use bevy_ecs::prelude::Resource;
use desktop_kents_core::characters::CharacterRegistry;
use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::save::TimerSave;
use desktop_kents_core::new_instance_id;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Shared registry of character packs and item definitions (immutable at runtime).
#[derive(Resource, Clone)]
pub struct Definitions(pub Arc<CharacterRegistry>);

/// World clock: simulation time in seconds since the world was created (or loaded from a save).
/// Transient: not part of [`desktop_kents_core::save::WorldSave`] itself (the save stores it
/// explicitly from this resource).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct WorldClock {
    pub time: f64,
}

/// Deterministic-capable random number generator resource.
#[derive(Resource)]
pub struct RngRes(pub StdRng);

impl RngRes {
    pub fn new(seed: u64) -> Self {
        Self(StdRng::seed_from_u64(seed))
    }

    /// Seeds from the system clock and a counter (non-deterministic gameplay runs).
    pub fn from_entropy() -> Self {
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let mut h = RandomState::new().build_hasher();
        h.write_u64(nanos);
        let seed = h.finish();
        Self(StdRng::seed_from_u64(seed))
    }

    /// Uniform float in `[lo, hi)`. Returns `lo` when the range is empty or non-finite.
    pub fn f32(&mut self, lo: f32, hi: f32) -> f32 {
        if !(lo.is_finite() && hi.is_finite()) || hi <= lo {
            return if lo.is_finite() { lo } else { 0.0 };
        }
        self.0.random_range(lo..hi)
    }

    /// Uniform float in `[0, 1)`.
    pub fn unit(&mut self) -> f32 {
        self.0.random_range(0.0f32..1.0f32)
    }

    /// Uniform integer in `0..n` (`0` when `n == 0`).
    pub fn index(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            self.0.random_range(0..n)
        }
    }

    /// True with probability `p` (clamped to `0..=1`).
    pub fn chance(&mut self, p: f32) -> bool {
        if p <= 0.0 {
            false
        } else if p >= 1.0 {
            true
        } else {
            self.0.random_range(0.0f32..1.0f32) < p
        }
    }

    /// Uniform float in a `[min, max]` pair.
    pub fn range(&mut self, range: [f32; 2]) -> f32 {
        self.f32(range[0], range[1])
    }
}

/// One active countdown timer created by the user ("Таймер").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActiveTimer {
    pub id: String,
    pub label: String,
    pub duration_secs: f32,
    pub remaining_secs: f32,
}

impl ActiveTimer {
    pub fn to_save(&self) -> TimerSave {
        TimerSave {
            id: self.id.clone(),
            label: self.label.clone(),
            duration_secs: self.duration_secs,
            remaining_secs: self.remaining_secs,
        }
    }
}

/// Resource holding all active timers.
#[derive(Resource, Clone, Debug, Default)]
pub struct Timers {
    pub active: Vec<ActiveTimer>,
}

impl Timers {
    /// Adds a timer and returns its id. Non-finite / non-positive durations are clamped.
    pub fn add(&mut self, label: &str, duration_secs: f32) -> String {
        let duration = if duration_secs.is_finite() {
            duration_secs.clamp(0.5, 86_400.0)
        } else {
            60.0
        };
        let label = if label.trim().is_empty() {
            "Таймер".to_string()
        } else {
            label.trim().to_string()
        };
        let id = new_instance_id("timer");
        self.active.push(ActiveTimer {
            id: id.clone(),
            label,
            duration_secs: duration,
            remaining_secs: duration,
        });
        id
    }

    /// Removes a timer by id. Returns the removed timer if found.
    pub fn cancel(&mut self, id: &str) -> Option<ActiveTimer> {
        let pos = self.active.iter().position(|t| t.id == id)?;
        Some(self.active.remove(pos))
    }

    /// Advances all timers by `dt` seconds and returns the timers that finished (removed from the
    /// active list), in list order.
    pub fn tick(&mut self, dt: f32) -> Vec<ActiveTimer> {
        let mut finished = Vec::new();
        let mut i = 0;
        while i < self.active.len() {
            self.active[i].remaining_secs = (self.active[i].remaining_secs - dt).max(0.0);
            if self.active[i].remaining_secs <= 0.0 {
                finished.push(self.active.remove(i));
            } else {
                i += 1;
            }
        }
        finished
    }
}

/// Entity currently being dragged by the pointer (world-space drag of items).
#[derive(Clone, Debug)]
pub struct DragState {
    pub item: bevy_ecs::entity::Entity,
    /// Cursor position minus the item anchor at the moment of the grab.
    pub offset: Vec2,
    /// Cursor position where the drag started.
    pub start_cursor: Vec2,
}

/// Result of a left-button press on the virtual desktop (non-UI area).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PointerDown {
    None,
    /// Pressed on a floor item; the item is now being dragged.
    Item(bevy_ecs::entity::Entity),
    /// Pressed on a character (press & release without dragging = click).
    Character(bevy_ecs::entity::Entity),
    /// Pressed on the "accept break" button of an offered break bubble.
    BreakButton(bevy_ecs::entity::Entity),
}

/// Result of a left-button release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PointerUp {
    None,
    /// A dragged item was released.
    ItemDropped {
        entity: bevy_ecs::entity::Entity,
        trashed: bool,
    },
    /// A character was clicked (pressed and released without dragging).
    CharacterClicked(bevy_ecs::entity::Entity),
    /// The "accept break" button was clicked.
    BreakAccepted(bevy_ecs::entity::Entity),
}

/// What lies under the pointer (world-space hit test).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HitTarget {
    Character(bevy_ecs::entity::Entity),
    Item(bevy_ecs::entity::Entity),
    BreakButton(bevy_ecs::entity::Entity),
}

/// Transient pointer state shared between the app and the engine.
#[derive(Resource, Clone, Debug, Default)]
pub struct PointerState {
    pub cursor: Vec2,
    pub dragging: Option<DragState>,
    pub pressed_character: Option<bevy_ecs::entity::Entity>,
    pub pressed_break_button: Option<bevy_ecs::entity::Entity>,
    pub press_cursor: Vec2,
    pub hover: Option<HitTarget>,
}

impl PointerState {
    pub fn is_dragging(&self) -> bool {
        self.dragging.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timers_tick_finishes_and_cancels() {
        let mut timers = Timers::default();
        let a = timers.add("Чай", 5.0);
        let b = timers.add("Отчёт", 10.0);
        assert_eq!(timers.active.len(), 2);
        let finished = timers.tick(3.0);
        assert!(finished.is_empty());
        assert_eq!(timers.active[0].remaining_secs, 2.0);

        let cancelled = timers.cancel(&b).unwrap();
        assert_eq!(cancelled.label, "Отчёт");
        assert!(timers.cancel("missing").is_none());

        let finished = timers.tick(2.5);
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].id, a);
        assert!(timers.active.is_empty());
    }

    #[test]
    fn timer_add_sanitizes_input() {
        let mut timers = Timers::default();
        let id = timers.add("   ", f32::NAN);
        let t = timers.cancel(&id).unwrap();
        assert_eq!(t.label, "Таймер");
        assert_eq!(t.duration_secs, 60.0);
    }

    #[test]
    fn rng_ranges_are_bounded() {
        let mut rng = RngRes::new(7);
        for _ in 0..100 {
            let v = rng.f32(-5.0, 5.0);
            assert!((-5.0..5.0).contains(&v));
            assert!(rng.index(3) < 3);
        }
        assert_eq!(rng.f32(2.0, 2.0), 2.0);
        assert!(!rng.chance(0.0));
        assert!(rng.chance(1.0));
    }
}
