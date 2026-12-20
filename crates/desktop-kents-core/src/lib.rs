//! # desktop-kents-core
//!
//! OS-independent model of the Desktop Kents virtual world.
//!
//! This crate contains **no** windowing, rendering or storage code. It defines:
//! * serialisable configuration types (character definitions, needs, items, behavior profiles),
//! * the character-pack registry and the common character API,
//! * ECS components and messages shared by the engine,
//! * the renderer-agnostic view model ([`view::DrawList`]).
//!
//! Everything here is deterministic and unit-testable on any platform.

pub mod behavior;
pub mod characters;
pub mod components;
pub mod environment;
pub mod events;
pub mod geometry;
pub mod items;
pub mod needs;
pub mod personality;
pub mod save;
pub mod settings;
pub mod state;
pub mod text;
pub mod view;
pub mod world;

pub use bevy_ecs::entity::Entity;

pub use characters::{CharacterDefinition, CharacterManifest, CharacterPack, CharacterRegistry};
pub use components::{
    BreakOffer, Bubble, CharacterBrain, CharacterHidden, CharacterIdentity, Facing, FakeIcon,
    FakeIconStyle, Item, ItemLifecycle, ItemSource, Needs, PendingDrink, PendingDrinkPhase,
    PendingTimerOffer, Position, Velocity, WalkPurpose,
};
pub use environment::{
    ApplicationCategory, ApplicationInfo, ApplicationRule, CharacterEnvironmentProfile,
    EnvironmentAggregate, EnvironmentContext, EnvironmentContextKind, EnvironmentDialogueFrequency,
    EnvironmentEvent, EnvironmentEventRecord, EnvironmentReactionState, EnvironmentSettings,
    EnvironmentSnapshot, ScheduledComment, UserActivity, WindowInfo, WindowPose, WindowPoseMode,
    WindowRect,
};
pub use events::{EventLog, EventLogEntry, GameCommand, GameEvent};
pub use geometry::{Rect, Vec2, WorkArea};
pub use items::{ConsumableDef, ItemDef, ItemPhysicsDef};
pub use personality::{
    CandidateTrace, DecisionTrace, DialogueConfig, DialogueRule, Emotion, EmotionEffect, Habit,
    Habits, HabitsConfig, InitiativeConfig, MemoryBank, MemoryConfig, MemoryEntry, MemoryType,
    MoodConfig, MoodDelta, MoodReaction, MoodState, MoodValues, Personality, PersonalityChange,
    PersonalityConfig, PersonalityTraits, Relationship, RelationshipConfig, RelationshipDelta,
    RelationshipLevel, RoutineSlot, SocialConfig, SocialState,
};
pub use save::{CharacterSave, ItemSave, TimerSave, WorldSave};
pub use settings::{BreakFrequency, BreakTuning, GameSettings};
pub use state::{CharacterState, InteractionKind, IrritationLevel, SpeechTone};
pub use view::DrawList;
pub use world::WorldGeometry;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Version of the application / game core.
pub const GAME_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Generates a process-unique, collision-resistant instance identifier.
///
/// Identifiers are persisted in saves, therefore they must never be reused inside one world.
/// The format is `{prefix}-{nanos:x}-{counter:x}-{salt:x}`.
pub fn new_instance_id(prefix: &str) -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u128(nanos);
    hasher.write_u64(counter);
    let salt = hasher.finish();
    format!("{prefix}-{nanos:x}-{counter:x}-{salt:08x}")
}
