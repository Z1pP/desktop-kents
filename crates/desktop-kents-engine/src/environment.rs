//! Environment Awareness engine: snapshot normalization, application classification, user
//! activity detection, context analysis, environment events, contextual reactions and pure
//! overlay-side Window Interaction.
//!
//! The analyzer runs inside the single fixed simulation step and only touches ECS state/resources;
//! it never calls OS APIs (platform adapters produce [`EnvironmentSnapshot`] inputs). Ignored
//! applications, Privacy Mode and disabled awareness are filtered here as well.

use crate::personality::{self as personality_sys, Observation};
use crate::resources::{RngRes, WorldClock};
use crate::util::{
    character_entities, definitions, emit, geometry, pack_id_of, say, tone_for_category,
};
use bevy_ecs::prelude::Resource;
use bevy_ecs::world::World;
use desktop_kents_core::characters::CharacterDefinition;
use desktop_kents_core::components::{
    CharacterBrain, CharacterHidden, CharacterIdentity, Facing, Position, Velocity,
};
use desktop_kents_core::environment::{
    display_name_for_process, process_key, window_is_analyzable, ApplicationCategory,
    ApplicationInfo, CharacterEnvironmentProfile, EnvironmentAggregate, EnvironmentContext,
    EnvironmentContextKind, EnvironmentDialogueFrequency, EnvironmentEvent,
    EnvironmentEventRecord, EnvironmentReactionState, EnvironmentSettings, EnvironmentSnapshot,
    ScheduledComment, UserActivity, WindowInfo, WindowPose, WindowPoseMode, WindowRect,
};
use desktop_kents_core::geometry::Vec2;
use desktop_kents_core::personality::{
    trait_bias, MoodState, Personality, Relationship,
};
use desktop_kents_core::state::{CharacterState, SpeechTone};
use desktop_kents_core::{GameEvent, GameSettings, WorldGeometry};
use std::collections::{BTreeMap, VecDeque};

/// Maximum queued snapshots; when the engine is paused/overloaded older snapshots coalesce.
pub const MAX_ENVIRONMENT_SNAPSHOTS: usize = 8;
/// Weight boost of `Walking` when a window approach is pending (FSM still decides).
pub const WINDOW_APPROACH_WEIGHT_BOOST: f32 = 6.0;
/// Base per-fixed-step probability (60 Hz) that an idle character notices the active window and
/// approaches it. Tuned for a lively cadence (typically well under a second when idle) while
/// personality, category interest and fullscreen/UI gates still shape whether he does it.
pub const WINDOW_INTERACTION_BASE_CHANCE: f32 = 0.02;

/// Snapshots submitted by the host (never per-frame; at the configured interval / event hint).
#[derive(Resource, Clone, Debug, Default)]
pub struct EnvironmentInputBuffer {
    pub snapshots: VecDeque<EnvironmentSnapshot>,
}

/// Reaction summary produced by the analyzer for one significant transition.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvironmentReactionEvent {
    pub context: EnvironmentContextKind,
    pub category: Option<ApplicationCategory>,
    pub returned_from_away: bool,
    pub long_session: bool,
    pub context_changed: bool,
    pub significance: f32,
    pub timestamp_ms: u64,
    pub summary: String,
}

/// Live analyzer state (not persisted except for `aggregate`).
#[derive(Resource, Clone, Debug, Default)]
pub struct EnvironmentTracker {
    pub aggregate: EnvironmentAggregate,
    pub open_apps: BTreeMap<String, ApplicationInfo>,
    /// Process key of the active application (if tracked).
    pub active_process: Option<String>,
    pub active_process_name: Option<String>,
    pub active_hwnd: Option<u64>,
    pub active_rect: Option<WindowRect>,
    pub active_category: Option<ApplicationCategory>,
    pub active_duration_secs: f32,
    pub activity: UserActivity,
    pub fullscreen_active: bool,
    pub fullscreen_process: Option<String>,
    pub last_context_kind: EnvironmentContextKind,
    pub switch_times: VecDeque<f64>,
    pub category_accum_secs: f32,
    pub last_idle_seconds: f32,
    pub last_captured_ms: u64,
    pub pending_reactions: Vec<EnvironmentReactionEvent>,
    /// Dedup keys `(kind|identity, timestamp_ms)` for repeated/normalized Windows events.
    pub recent_events: VecDeque<(String, u64)>,
    pub baseline_ready: bool,
}

impl EnvironmentTracker {
    /// Clears live environment data while keeping the persisted aggregate history.
    pub fn reset_live(&mut self) {
        let aggregate = std::mem::take(&mut self.aggregate);
        *self = Self {
            aggregate,
            ..Self::default()
        };
    }
}

/// Queues a snapshot for the next fixed step (bounded; keeps the newest snapshots).
pub fn queue_environment_snapshot(world: &mut World, snapshot: EnvironmentSnapshot) {
    if let Some(mut buf) = world.get_resource_mut::<EnvironmentInputBuffer>() {
        while buf.snapshots.len() >= MAX_ENVIRONMENT_SNAPSHOTS {
            buf.snapshots.pop_front();
        }
        buf.snapshots.push_back(snapshot);
    } else {
        let mut buf = EnvironmentInputBuffer::default();
        buf.snapshots.push_back(snapshot);
        world.insert_resource(buf);
    }
}

/// Lenient snapshot loader for the persisted aggregate history.
pub fn load_environment_aggregate(value: Option<&serde_json::Value>) -> EnvironmentAggregate {
    if let Some(v) = value {
        if let Ok(agg) = serde_json::from_value::<EnvironmentAggregate>(v.clone()) {
            return agg.sanitized();
        }
    }
    EnvironmentAggregate::default()
}

// ---------------------------------------------------------------------------------------------
// Pure classification helpers
// ---------------------------------------------------------------------------------------------

/// Classifies user activity from idle seconds with hysteresis on recovery.
pub fn classify_activity(
    idle_seconds: f32,
    previous: UserActivity,
    settings: &EnvironmentSettings,
) -> UserActivity {
    if !idle_seconds.is_finite() {
        return UserActivity::Unknown;
    }
    let idle = idle_seconds.max(0.0);
    let idle_at = settings.idle_threshold_secs as f32;
    let away_at = settings.away_threshold_secs.max(settings.idle_threshold_secs + 2) as f32;
    let hyst = settings.activity_hysteresis_secs.min(settings.idle_threshold_secs.saturating_sub(1)) as f32;
    let recover_active_at = (idle_at - hyst).max(0.0);
    let recover_idle_at = (away_at - hyst).max(idle_at);
    match previous {
        UserActivity::Active | UserActivity::Unknown => {
            if idle >= away_at {
                UserActivity::Away
            } else if idle >= idle_at {
                UserActivity::Idle
            } else {
                UserActivity::Active
            }
        }
        UserActivity::Idle => {
            if idle >= away_at {
                UserActivity::Away
            } else if idle <= recover_active_at {
                UserActivity::Active
            } else {
                UserActivity::Idle
            }
        }
        UserActivity::Away => {
            if idle <= recover_active_at {
                UserActivity::Active
            } else if idle <= recover_idle_at {
                UserActivity::Idle
            } else {
                UserActivity::Away
            }
        }
    }
}

/// Computes the high-level context kind from current live tracker metrics.
pub fn compute_context_kind(
    tracker: &EnvironmentTracker,
    settings: &EnvironmentSettings,
    now: f64,
) -> EnvironmentContextKind {
    if tracker.activity == UserActivity::Away {
        return EnvironmentContextKind::Away;
    }
    if tracker.activity == UserActivity::Idle {
        return EnvironmentContextKind::Idle;
    }
    let Some(category) = tracker.active_category else {
        return EnvironmentContextKind::Unknown;
    };
    let base = EnvironmentContextKind::from_category(category);
    let window = settings.frequent_switch_window_secs.max(1) as f64;
    let switches = tracker
        .switch_times
        .iter()
        .filter(|t| now - **t <= window && **t <= now + 1.0)
        .count() as u32;
    if switches >= settings.frequent_switch_threshold.max(2) {
        return EnvironmentContextKind::FrequentSwitching;
    }
    let long_secs = settings.long_activity_threshold_minutes.max(1) as f32 * 60.0;
    if tracker.active_duration_secs >= long_secs {
        return EnvironmentContextKind::LongSession;
    }
    base
}

/// Context transition significance (0..100).
pub fn context_transition_significance(
    from: EnvironmentContextKind,
    to: EnvironmentContextKind,
    activity: UserActivity,
) -> f32 {
    if to == EnvironmentContextKind::Away || activity == UserActivity::Away {
        return 75.0;
    }
    if from == EnvironmentContextKind::Away {
        return 80.0;
    }
    if to == EnvironmentContextKind::LongSession {
        return 55.0;
    }
    if to == EnvironmentContextKind::FrequentSwitching {
        return 45.0;
    }
    if from == EnvironmentContextKind::Idle || to == EnvironmentContextKind::Idle {
        return 35.0;
    }
    let dev_game = matches!(
        (from, to),
        (EnvironmentContextKind::Development, EnvironmentContextKind::Gaming)
            | (EnvironmentContextKind::Gaming, EnvironmentContextKind::Development)
    );
    if dev_game {
        return 70.0;
    }
    if matches!(
        from,
        EnvironmentContextKind::Unknown | EnvironmentContextKind::Disabled
    ) {
        return 35.0;
    }
    if from == to {
        return 0.0;
    }
    // Different categories (derived from their base kinds).
    40.0
}

/// Context modifier for a state from the character profile, clamped softly.
pub fn behavior_factor(
    def: &CharacterDefinition,
    context: &EnvironmentContext,
    settings: &EnvironmentSettings,
    state: CharacterState,
    pending_window_approach: bool,
) -> f32 {
    let mut factor = 1.0_f32;
    let reactions_allowed = settings.enabled
        && !settings.privacy_mode
        && context.enabled
        && !context.privacy_mode
        && !context.reactions_suppressed
        && !(settings.fullscreen_protection && context.fullscreen_active);
    if reactions_allowed {
        let raw = def.environment.state_modifier(
            context.context_kind,
            context.active_category(),
            state,
        );
        factor *= raw.clamp(0.75, 1.35);
    }
    if pending_window_approach && state == CharacterState::Walking {
        factor *= WINDOW_APPROACH_WEIGHT_BOOST;
    }
    if !factor.is_finite() {
        1.0
    } else {
        factor.clamp(0.75, 8.0)
    }
}

// ---------------------------------------------------------------------------------------------
// Analyzer system
// ---------------------------------------------------------------------------------------------

/// Fixed-step entry point for Environment Awareness: drains queued snapshots, updates the
/// context/tracker and emits normalized events. Must run before `observation_system`.
pub fn environment_system(world: &mut World, dt: f32) {
    if !(dt.is_finite() && dt > 0.0) {
        return;
    }
    let settings = world.resource::<GameSettings>().environment.clone();
    let clock = world.resource::<WorldClock>().time;
    if !world.contains_resource::<EnvironmentTracker>() {
        world.insert_resource(EnvironmentTracker::default());
    }

    // Mutate the live tracker in place (resource_scope removes/reinserts it around the closure)
    // instead of cloning its maps/queues every fixed step.
    world.resource_scope::<EnvironmentTracker, _>(|world, mut tracker| {
        // Master switch / Privacy Mode: no analysis, no new events; release poses and cancel remarks.
        if !settings.enabled || settings.privacy_mode {
            tracker.reset_live();
            tracker.last_context_kind = if settings.privacy_mode {
                EnvironmentContextKind::Unknown
            } else {
                EnvironmentContextKind::Disabled
            };
            release_all_poses_and_comments(world);
            write_context(world, &*tracker, &settings);
            return;
        }

        let snapshots: Vec<EnvironmentSnapshot> = world
            .get_resource_mut::<EnvironmentInputBuffer>()
            .map(|mut buf| buf.snapshots.drain(..).collect())
            .unwrap_or_default();
        for snapshot in snapshots {
            process_snapshot(world, &mut *tracker, snapshot, &settings, clock);
        }
        advance_environment_time(world, &mut *tracker, dt, &settings, clock);
        write_context(world, &*tracker, &settings);
    });
}

fn release_all_poses_and_comments(world: &mut World) {
    let entities = character_entities(world);
    for entity in entities {
        release_window_pose(world, entity);
        if let Some(mut rs) = world.get_mut::<EnvironmentReactionState>(entity) {
            rs.scheduled_comment = None;
            rs.pending_mood = None;
            rs.reset();
        }
    }
}

fn write_context(world: &mut World, tracker: &EnvironmentTracker, settings: &EnvironmentSettings) {
    if !world.contains_resource::<EnvironmentContext>() {
        world.insert_resource(EnvironmentContext::default());
    }
    let now = world.resource::<WorldClock>().time;
    let active_ref = tracker
        .active_process
        .as_ref()
        .and_then(|key| tracker.open_apps.get(key))
        .filter(|a| a.active);
    let window = settings.frequent_switch_window_secs.max(1) as f64;
    let recent_switches = tracker
        .switch_times
        .iter()
        .filter(|t| now - **t <= window && **t <= now + 1.0)
        .count() as u32;
    let privacy = settings.privacy_mode;
    let enabled = settings.enabled
        && !privacy
        && tracker.baseline_ready
        && tracker.last_context_kind != EnvironmentContextKind::Disabled;
    let fullscreen_active = tracker.fullscreen_active && active_ref.is_some();
    let reactions_suppressed = !enabled
        || privacy
        || (settings.fullscreen_protection && fullscreen_active);

    // Update the shared context resource in place; clone app rows only when they changed.
    let mut context = world.resource_mut::<EnvironmentContext>();
    let apps_changed = context.open_applications.len() != tracker.open_apps.len()
        || context
            .open_applications
            .iter()
            .zip(tracker.open_apps.values())
            .any(|(cached, current)| cached != current);
    if apps_changed {
        context.open_applications = tracker.open_apps.values().cloned().collect();
    }
    let active_changed = match (&context.active_application, active_ref) {
        (Some(cached), Some(current)) => cached != current,
        (None, None) => false,
        _ => true,
    };
    if active_changed {
        context.active_application = active_ref.cloned();
    }
    context.enabled = settings.enabled && !privacy;
    context.privacy_mode = privacy;
    context.user_activity = tracker.activity;
    context.context_kind = if !settings.enabled {
        EnvironmentContextKind::Disabled
    } else if privacy {
        EnvironmentContextKind::Unknown
    } else if !tracker.baseline_ready {
        EnvironmentContextKind::Unknown
    } else {
        tracker.last_context_kind
    };
    context.idle_duration_seconds = tracker.last_idle_seconds.max(0.0).floor() as u64;
    context.active_application_duration_seconds = tracker.active_duration_secs.max(0.0).floor() as u64;
    context.recent_application_switches = recent_switches;
    context.fullscreen_active = fullscreen_active;
    context.active_window_hwnd = if settings.track_active_window {
        tracker.active_hwnd
    } else {
        None
    };
    context.active_window_rect = if settings.track_active_window {
        tracker.active_rect
    } else {
        None
    };
    context.reactions_suppressed = reactions_suppressed;
    context.captured_at_ms = tracker.last_captured_ms;
}

fn process_snapshot(
    world: &mut World,
    tracker: &mut EnvironmentTracker,
    snapshot: EnvironmentSnapshot,
    settings: &EnvironmentSettings,
    now: f64,
) {
    let ts = snapshot.captured_at_ms;
    tracker.last_captured_ms = ts;
    if !snapshot.available {
        // Adapter unavailable (non-Windows/mock): clear live data, keep aggregate history.
        let aggregate = std::mem::take(&mut tracker.aggregate);
        *tracker = EnvironmentTracker {
            aggregate,
            last_captured_ms: ts,
            ..EnvironmentTracker::default()
        };
        tracker.last_context_kind = EnvironmentContextKind::Disabled;
        return;
    }

    // --- Filter & group windows -----------------------------------------------------------------
    let active_window = if settings.track_active_window {
        snapshot.active_window().filter(|w| {
            window_is_analyzable(w)
                && !w.minimized
                && !settings.is_excluded(&w.process_name, w.executable_path.as_deref())
        })
    } else {
        None
    };
    let mut grouped: BTreeMap<String, (ApplicationInfo, Vec<&WindowInfo>)> = BTreeMap::new();
    for w in &snapshot.windows {
        if !window_is_analyzable(w) {
            continue;
        }
        if settings.is_excluded(&w.process_name, w.executable_path.as_deref()) {
            continue;
        }
        let is_active = active_window.is_some_and(|a| a.hwnd == w.hwnd);
        if !settings.track_open_applications && !is_active {
            continue;
        }
        let key = process_key(&w.process_name);
        if key.is_empty() {
            continue;
        }
        let category = settings.classify(&w.process_name, w.executable_path.as_deref());
        let category_overridden = settings
            .rule_for(&w.process_name)
            .and_then(|r| r.category)
            .is_some();
        let display_name = settings
            .rule_for(&w.process_name)
            .and_then(|r| r.display_name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| {
                if w.display_name.trim().is_empty() {
                    display_name_for_process(&w.process_name)
                } else {
                    w.display_name.clone()
                }
            });
        let entry = grouped.entry(key).or_insert_with(|| {
            (
                ApplicationInfo {
                    process_name: w.process_name.clone(),
                    display_name: display_name.clone(),
                    category,
                    window_count: 0,
                    active: false,
                    fullscreen: false,
                    category_overridden,
                },
                Vec::new(),
            )
        });
        entry.0.window_count = entry.0.window_count.saturating_add(1);
        entry.0.active |= is_active;
        entry.0.fullscreen |= w.fullscreen && is_active;
        entry.1.push(w);
    }
    let mut new_open: BTreeMap<String, ApplicationInfo> = BTreeMap::new();
    for (key, (info, _wins)) in grouped {
        new_open.insert(key, info);
    }
    // Active-first deterministic order when collected later; map itself is sorted by process key.
    let active_info = new_open
        .values()
        .find(|a| a.active)
        .cloned()
        .filter(|_| settings.track_active_window);
    let new_active_key = active_info.as_ref().map(|a| process_key(&a.process_name));
    let new_active_name = active_info.as_ref().map(|a| a.process_name.clone());
    let new_active_category = active_info.as_ref().map(|a| a.category);
    let new_active_hwnd = active_info.as_ref().and(active_window).map(|w| w.hwnd);
    let new_active_rect = active_info.as_ref().and(active_window).map(|w| w.rect);
    let new_fullscreen = active_info.is_some()
        && active_window.is_some_and(|w| w.fullscreen)
        && settings.track_active_window;
    let new_fullscreen_process = active_info.as_ref().map(|a| a.process_name.clone());

    // --- Activity (before context transitions so "returned from Away" is known) ------------------
    let new_activity = if settings.track_user_activity {
        classify_activity(snapshot.idle_seconds, tracker.activity, settings)
    } else {
        UserActivity::Unknown
    };
    let previous_activity = tracker.activity;
    let returned_from_away = previous_activity == UserActivity::Away
        && new_activity == UserActivity::Active;
    tracker.last_idle_seconds = if snapshot.idle_seconds.is_finite() {
        snapshot.idle_seconds.max(0.0)
    } else {
        0.0
    };
    if previous_activity != new_activity {
        match new_activity {
            UserActivity::Active => {
                let sig = if returned_from_away { 80.0 } else { 30.0 };
                emit_env_event(world, tracker, EnvironmentEvent::UserBecameActive, sig, ts, settings);
                if returned_from_away {
                    tracker.aggregate.returned_from_away =
                        tracker.aggregate.returned_from_away.saturating_add(1);
                }
            }
            UserActivity::Idle => {
                emit_env_event(world, tracker, EnvironmentEvent::UserBecameIdle, 35.0, ts, settings);
            }
            UserActivity::Away => {
                emit_env_event(world, tracker, EnvironmentEvent::UserBecameAway, 75.0, ts, settings);
            }
            UserActivity::Unknown => {}
        }
    }
    tracker.activity = new_activity;

    // --- Application opened/closed events --------------------------------------------------------
    let opened: Vec<ApplicationInfo> = new_open
        .iter()
        .filter(|(k, _)| !tracker.open_apps.contains_key(*k))
        .map(|(_, a)| a.clone())
        .collect();
    let closed: Vec<(String, ApplicationInfo)> = tracker
        .open_apps
        .iter()
        .filter(|(k, _)| !new_open.contains_key(*k))
        .map(|(k, a)| (k.clone(), a.clone()))
        .collect();
    for app in opened {
        let sig = match app.category {
            ApplicationCategory::Unknown => 25.0,
            ApplicationCategory::Gaming | ApplicationCategory::Development => 40.0,
            _ => 30.0,
        };
        emit_env_event(
            world,
            tracker,
            EnvironmentEvent::ApplicationOpened {
                process_name: app.process_name.clone(),
                display_name: app.display_name.clone(),
                category: app.category,
            },
            sig,
            ts,
            settings,
        );
    }
    for (_key, app) in closed {
        // An app that became ignored / belongs to a disabled category is dropped silently:
        // no events carrying its name are emitted after exclusion.
        if settings.is_excluded(&app.process_name, None) {
            continue;
        }
        emit_env_event(
            world,
            tracker,
            EnvironmentEvent::ApplicationClosed {
                process_name: app.process_name.clone(),
                display_name: app.display_name.clone(),
            },
            25.0,
            ts,
            settings,
        );
    }

    // --- Foreground / active app transitions ----------------------------------------------------
    let old_active_key = tracker.active_process.clone();
    let old_active_category = tracker.active_category;
    let old_fullscreen = tracker.fullscreen_active;
    let old_fullscreen_process = tracker.fullscreen_process.clone();
    let mut foreground_changed = false;
    if old_active_key != new_active_key {
        foreground_changed = true;
        if let Some(app) = &active_info {
            let from_process = if tracker
                .active_process_name
                .as_deref()
                .is_some_and(|name| settings.is_excluded(name, None))
            {
                None
            } else {
                tracker.active_process_name.clone()
            };
            let sig = if old_active_key.is_none() {
                35.0
            } else if old_active_category == Some(app.category) {
                10.0 // same-category switch: low significance, filtered by default
            } else if matches!(
                (old_active_category, app.category),
                (Some(ApplicationCategory::Development), ApplicationCategory::Gaming)
                    | (Some(ApplicationCategory::Gaming), ApplicationCategory::Development)
            ) {
                65.0
            } else {
                38.0
            };
            emit_env_event(
                world,
                tracker,
                EnvironmentEvent::ForegroundChanged {
                    from_process,
                    process_name: app.process_name.clone(),
                    display_name: app.display_name.clone(),
                    category: app.category,
                },
                sig,
                ts,
                settings,
            );
            if old_active_key.is_some() {
                tracker.switch_times.push_back(now);
                tracker.aggregate.total_switches = tracker.aggregate.total_switches.saturating_add(1);
            }
            if tracker
                .switch_times
                .len()
                > settings.frequent_switch_window_secs.max(1) as usize * 4
            {
                let overflow = tracker.switch_times.len() - settings.frequent_switch_window_secs.max(1) as usize * 4;
                tracker.switch_times.drain(..overflow);
            }
        }
        tracker.active_duration_secs = 0.0;
        tracker.category_accum_secs = 0.0;
        tracker.active_category = new_active_category;
        if let Some(cat) = new_active_category {
            tracker.aggregate.record_category_session(cat);
        }
    } else if let Some(cat) = new_active_category {
        if old_active_category != Some(cat) {
            if let Some(app) = &active_info {
                emit_env_event(
                    world,
                    tracker,
                    EnvironmentEvent::ApplicationCategoryChanged {
                        process_name: app.process_name.clone(),
                        category: cat,
                    },
                    30.0,
                    ts,
                    settings,
                );
            }
            tracker.active_category = Some(cat);
            tracker.category_accum_secs = 0.0;
        }
    } else {
        tracker.active_category = None;
    }
    tracker.active_process = new_active_key;
    tracker.active_process_name = new_active_name;
    tracker.active_hwnd = new_active_hwnd;
    tracker.active_rect = new_active_rect;
    tracker.fullscreen_active = new_fullscreen;
    tracker.fullscreen_process = new_fullscreen_process;

    // Fullscreen transitions (ignore transient state when an app closes fullscreen).
    if old_fullscreen != new_fullscreen {
        if new_fullscreen {
            if let Some(app) = &active_info {
                emit_env_event(
                    world,
                    tracker,
                    EnvironmentEvent::FullscreenStarted {
                        process_name: app.process_name.clone(),
                        display_name: app.display_name.clone(),
                    },
                    65.0,
                    ts,
                    settings,
                );
            }
        } else {
            let process_name = old_fullscreen_process
                .or_else(|| tracker.active_process.clone())
                .unwrap_or_else(|| "unknown".to_string());
            emit_env_event(
                world,
                tracker,
                EnvironmentEvent::FullscreenEnded { process_name },
                45.0,
                ts,
                settings,
            );
        }
    }

    // --- Update open apps and context kind ------------------------------------------------------
    tracker.open_apps = new_open;
    tracker.baseline_ready = true;

    let new_kind = compute_context_kind(tracker, settings, now);
    let old_kind = tracker.last_context_kind;
    if new_kind != old_kind {
        let sig = context_transition_significance(old_kind, new_kind, tracker.activity);
        // Waking from disabled/privacy with no analyzable apps is not a meaningful context
        // transition; don't spam the history with Disabled → Unknown.
        let silent = old_kind == EnvironmentContextKind::Disabled
            && new_kind == EnvironmentContextKind::Unknown;
        if !silent {
            emit_env_event(
                world,
                tracker,
                EnvironmentEvent::ContextChanged {
                    from: old_kind,
                    to: new_kind,
                },
                sig,
                ts,
                settings,
            );
        }
        tracker.last_context_kind = new_kind;
        if !silent {
            tracker.aggregate.record_context(new_kind);
            push_reaction(
                tracker,
                reaction_for(
                    tracker,
                    new_kind,
                    returned_from_away,
                    new_kind == EnvironmentContextKind::LongSession,
                    true,
                    sig,
                    ts,
                    settings,
                ),
            );
        }
    } else if returned_from_away {
        // Defensive: a return should normally change the kind; still make sure it is observed.
        push_reaction(
            tracker,
            reaction_for(tracker, new_kind, true, false, true, 80.0, ts, settings),
        );
    }
    let _ = foreground_changed;
}

fn reaction_for(
    tracker: &EnvironmentTracker,
    kind: EnvironmentContextKind,
    returned_from_away: bool,
    long_session: bool,
    context_changed: bool,
    significance: f32,
    timestamp_ms: u64,
    _settings: &EnvironmentSettings,
) -> EnvironmentReactionEvent {
    let summary = if returned_from_away {
        "Пользователь вернулся после отсутствия".to_string()
    } else if long_session {
        let minutes = (tracker.active_duration_secs / 60.0).round().max(1.0) as u32;
        format!("Долгая работа за компьютером ({minutes} мин)")
    } else {
        format!("Пользователь: {}", kind.label_ru())
    };
    EnvironmentReactionEvent {
        context: kind,
        category: tracker.active_category,
        returned_from_away,
        long_session,
        context_changed,
        significance,
        timestamp_ms,
        summary,
    }
}

fn push_reaction(tracker: &mut EnvironmentTracker, event: EnvironmentReactionEvent) {
    if event.significance <= 0.0 {
        return;
    }
    while tracker.pending_reactions.len() >= 16 {
        tracker.pending_reactions.remove(0);
    }
    tracker.pending_reactions.push(event);
}

fn advance_environment_time(
    world: &mut World,
    tracker: &mut EnvironmentTracker,
    dt: f32,
    settings: &EnvironmentSettings,
    now: f64,
) {
    // Sliding switch window cleanup.
    let window_secs = settings.frequent_switch_window_secs.max(1) as f64;
    while let Some(front) = tracker.switch_times.front().copied() {
        if now - front > window_secs || front > now + 1.0 {
            tracker.switch_times.pop_front();
        } else {
            break;
        }
    }
    // Active usage time.
    if tracker.active_process.is_some()
        && matches!(tracker.activity, UserActivity::Active | UserActivity::Unknown)
    {
        tracker.active_duration_secs = (tracker.active_duration_secs + dt).min(10_000_000.0);
        if settings.track_active_window {
            if let Some(cat) = tracker.active_category {
                tracker.category_accum_secs += dt;
                let whole = tracker.category_accum_secs.floor();
                if whole >= 1.0 {
                    let entry = tracker.aggregate.category_seconds.entry(cat).or_insert(0);
                    *entry = entry.saturating_add(whole as u64);
                    tracker.category_accum_secs -= whole;
                }
            }
        }
    }
    // Long-session / frequent-switching transitions can happen without a new snapshot.
    if tracker.baseline_ready {
        let new_kind = compute_context_kind(tracker, settings, now);
        if new_kind != tracker.last_context_kind {
            let old = tracker.last_context_kind;
            let ts = tracker.last_captured_ms;
            let sig = context_transition_significance(old, new_kind, tracker.activity);
            emit_env_event(
                world,
                tracker,
                EnvironmentEvent::ContextChanged { from: old, to: new_kind },
                sig,
                ts,
                settings,
            );
            tracker.last_context_kind = new_kind;
            tracker.aggregate.record_context(new_kind);
            push_reaction(
                tracker,
                reaction_for(
                    tracker,
                    new_kind,
                    false,
                    new_kind == EnvironmentContextKind::LongSession,
                    true,
                    sig,
                    ts,
                    settings,
                ),
            );
        }
    }
}

/// Emits an environment event if significant enough and not a duplicate within 500 ms.
fn emit_env_event(
    world: &mut World,
    tracker: &mut EnvironmentTracker,
    event: EnvironmentEvent,
    significance: f32,
    timestamp_ms: u64,
    settings: &EnvironmentSettings,
) -> bool {
    if !significance.is_finite() || significance <= 0.0 || significance < settings.min_significance {
        return false;
    }
    let key = format!("{}|{}", event.kind(), event_identity(&event));
    tracker
        .recent_events
        .retain(|(_, t)| timestamp_ms.saturating_sub(*t) <= 1000);
    if tracker
        .recent_events
        .iter()
        .any(|(k, t)| *k == key && timestamp_ms.saturating_sub(*t) <= 500)
    {
        return false;
    }
    while tracker.recent_events.len() >= 64 {
        tracker.recent_events.pop_front();
    }
    tracker.recent_events.push_back((key, timestamp_ms));
    tracker.aggregate.total_events = tracker.aggregate.total_events.saturating_add(1);
    emit(
        world,
        GameEvent::EnvironmentEvent(EnvironmentEventRecord {
            timestamp_ms,
            significance,
            event,
        }),
    );
    true
}

fn event_identity(event: &EnvironmentEvent) -> String {
    match event {
        EnvironmentEvent::ApplicationOpened { process_name, .. }
        | EnvironmentEvent::ApplicationClosed { process_name, .. }
        | EnvironmentEvent::ApplicationCategoryChanged { process_name, .. }
        | EnvironmentEvent::FullscreenStarted { process_name, .. }
        | EnvironmentEvent::FullscreenEnded { process_name } => process_key(process_name),
        EnvironmentEvent::ForegroundChanged {
            process_name,
            category,
            ..
        } => format!("{}:{}", process_key(process_name), category.id()),
        EnvironmentEvent::UserBecameIdle
        | EnvironmentEvent::UserBecameActive
        | EnvironmentEvent::UserBecameAway => String::new(),
        EnvironmentEvent::ContextChanged { to, .. } => to.id().to_string(),
    }
}

// ---------------------------------------------------------------------------------------------
// Reactions: observations (mood/memory) and delayed/cancellable contextual dialogue
// ---------------------------------------------------------------------------------------------

/// Contextual remark probability for one character/event (pure, deterministic).
pub fn comment_chance(
    profile: &CharacterEnvironmentProfile,
    personality: &Personality,
    mood: &MoodState,
    relationship: &Relationship,
    event: &EnvironmentReactionEvent,
    frequency: EnvironmentDialogueFrequency,
) -> f32 {
    if frequency == EnvironmentDialogueFrequency::Off {
        return 0.0;
    }
    if !matches!(
        event.context,
        EnvironmentContextKind::Development
            | EnvironmentContextKind::Gaming
            | EnvironmentContextKind::Communication
            | EnvironmentContextKind::Media
            | EnvironmentContextKind::Office
            | EnvironmentContextKind::Creative
            | EnvironmentContextKind::Education
            | EnvironmentContextKind::Browsing
            | EnvironmentContextKind::SystemTools
            | EnvironmentContextKind::FrequentSwitching
            | EnvironmentContextKind::LongSession
    ) && !event.returned_from_away
    {
        return 0.0;
    }
    let base = if event.returned_from_away {
        0.85
    } else if event.long_session {
        0.55
    } else if event.context == EnvironmentContextKind::FrequentSwitching {
        0.22
    } else {
        0.30
    };
    let interest = event
        .category
        .map(|c| profile.interest_for(c))
        .unwrap_or(1.0)
        .clamp(0.5, 1.6);
    let curiosity = 1.0 + 0.25 * trait_bias(personality.traits.curiosity);
    let context_trait = match event.context {
        EnvironmentContextKind::Gaming => 1.0 + 0.22 * trait_bias(personality.traits.playfulness),
        EnvironmentContextKind::Communication => 1.0 + 0.22 * trait_bias(personality.traits.sociability),
        EnvironmentContextKind::LongSession => 1.0 + 0.18 * trait_bias(personality.traits.affection),
        _ => 1.0,
    };
    let mood_mod = (0.80
        + 0.35 * (mood.values.happiness / 100.0).clamp(0.0, 1.0)
        - 0.12 * (mood.values.stress / 100.0).clamp(0.0, 1.0))
    .clamp(0.6, 1.15);
    let rel_mod = 0.90 + 0.20 * (relationship.friendship / 100.0).clamp(0.0, 1.0);
    let freq_mod = frequency.tuning().2;
    let chance = base
        * profile.comment_chance_multiplier.max(0.0)
        * freq_mod
        * interest
        * curiosity
        * context_trait
        * mood_mod
        * rel_mod;
    if chance.is_finite() {
        chance.clamp(0.0, 0.95)
    } else {
        0.0
    }
}

fn env_phrase_category(event: &EnvironmentReactionEvent) -> Option<&'static str> {
    if event.returned_from_away {
        return Some("env_return");
    }
    if event.long_session || event.context == EnvironmentContextKind::LongSession {
        return Some("env_long_work");
    }
    match event.context {
        EnvironmentContextKind::Idle
        | EnvironmentContextKind::Away
        | EnvironmentContextKind::Unknown
        | EnvironmentContextKind::Disabled => None,
        other => other.phrase_category(),
    }
}

fn env_category_tone(category: &str) -> SpeechTone {
    match category {
        "env_gaming" | "env_media" | "env_creative" | "env_return" => SpeechTone::Happy,
        "env_long_work" => SpeechTone::Normal,
        _ => tone_for_category(category),
    }
}

/// Processes pending environment reactions: schedules delayed, cancellable contextual remarks
/// with cooldown/hourly anti-spam limits, and enqueues significant mood/memory observations.
pub fn environment_reaction_system(world: &mut World, dt: f32) {
    if !(dt.is_finite() && dt > 0.0) {
        return;
    }
    let settings = world.resource::<GameSettings>().environment.clone();
    let clock = world.resource::<WorldClock>().time;
    let (context_enabled, context_reactions_allowed, context_suppressed, context_kind) = world
        .get_resource::<EnvironmentContext>()
        .map(|c| {
            (
                c.enabled,
                c.reactions_allowed(&settings),
                c.reactions_suppressed,
                c.context_kind,
            )
        })
        .unwrap_or((false, false, true, EnvironmentContextKind::Unknown));
    let reactions_ok = settings.enabled
        && !settings.privacy_mode
        && context_enabled
        && context_reactions_allowed;
    if !world.contains_resource::<EnvironmentTracker>() {
        world.insert_resource(EnvironmentTracker::default());
    }

    // Use the tracker in place (no per-step clone of its maps/queues).
    world.resource_scope::<EnvironmentTracker, _>(|world, mut tracker| {
        let events = std::mem::take(&mut tracker.pending_reactions);
        let entities = character_entities(world);
        let frequency = settings.dialogue_frequency;
        let (dialogue_cd, max_per_hour, _) = frequency.tuning();
        let mut spoken_count = 0u32;

        // Tick cooldowns, prune the hourly window and speak due scheduled remarks (cancel when the
        // context changed or reactions are suppressed).
        for entity in &entities {
            let Some(mut rs) = world.get::<EnvironmentReactionState>(*entity).cloned() else {
                continue;
            };
            rs.dialogue_cooldown = (rs.dialogue_cooldown - dt).max(0.0);
            rs.reaction_cooldown = (rs.reaction_cooldown - dt).max(0.0);
            rs.comment_times.retain(|t| clock - *t < 3600.0 && *t <= clock + 1.0);
            if let Some(mut scheduled) = rs.scheduled_comment.take() {
                let context_still_same = scheduled.context == context_kind
                    && context_kind != EnvironmentContextKind::Unknown
                    && context_kind != EnvironmentContextKind::Disabled;
                if reactions_ok && context_still_same && !context_suppressed {
                    scheduled.remaining_secs -= dt;
                    if scheduled.remaining_secs <= 0.0 {
                        if settings.context_dialogue
                            && frequency != EnvironmentDialogueFrequency::Off
                            && rs.comment_times.len() < max_per_hour as usize
                        {
                            let tone = env_category_tone(&scheduled.category);
                            let phrase = say(world, *entity, &scheduled.category, tone, true, None)
                                .or_else(|| {
                                    say(world, *entity, "env_generic", tone, true, None)
                                });
                            if phrase.is_some() {
                                rs.comment_times.push(clock);
                                rs.dialogue_cooldown = dialogue_cd.max(1.0);
                                rs.last_commented_context = Some(scheduled.context);
                                spoken_count = spoken_count.saturating_add(1);
                            }
                        }
                    } else {
                        rs.scheduled_comment = Some(scheduled);
                    }
                }
                // Otherwise the scheduled remark is silently cancelled (context changed / privacy).
            }
            if let Some(mut slot) = world.get_mut::<EnvironmentReactionState>(*entity) {
                *slot = rs;
            }
        }
        if spoken_count > 0 {
            tracker.aggregate.comments_spoken = tracker
                .aggregate
                .comments_spoken
                .saturating_add(spoken_count);
        }

        if !events.is_empty() && reactions_ok && !context_suppressed {
            for entity in &entities {
                if world.get::<CharacterHidden>(*entity).is_some() {
                    continue;
                }
                let Some(identity) = world.get::<CharacterIdentity>(*entity).cloned() else {
                    continue;
                };
                let Some(pack_id) = pack_id_of(world, *entity) else {
                    continue;
                };
                let defs = definitions(world);
                let Some(pack) = defs.pack(&pack_id) else {
                    continue;
                };
                let profile = pack.definition.environment.clone();
                let def = pack.definition.clone();
                drop(defs);
                let Some(mut rs) = world.get::<EnvironmentReactionState>(*entity).cloned() else {
                    continue;
                };
                // Pick the most relevant event of this step for the character.
                let best = events
                    .iter()
                    .max_by(|a, b| {
                        let rank = |e: &EnvironmentReactionEvent| {
                            (
                                e.returned_from_away as u8,
                                e.long_session as u8,
                                e.significance.round() as i32,
                            )
                        };
                        rank(a).cmp(&rank(b))
                    })
                    .unwrap();
                // Mood + memory observation (throttled per character; returns and long sessions are
                // always significant enough to be remembered/observed).
                if (rs.reaction_cooldown <= 0.0 || best.returned_from_away || best.long_session)
                    && best.significance >= 25.0
                {
                    let remember = best.returned_from_away
                        || best.long_session
                        || (best.context_changed && best.significance >= 35.0);
                    personality_sys::enqueue_observation(
                        world,
                        &identity.instance_id,
                        Observation::EnvironmentContext {
                            context: best.context,
                            category: best.category,
                            returned_from_away: best.returned_from_away,
                            long_session: best.long_session,
                            significance: best.significance,
                            summary: best.summary.clone(),
                            remember,
                        },
                    );
                    rs.reaction_cooldown = settings.reaction_cooldown_secs.max(0.0);
                }
                // Schedule a contextual remark (delayed; canceled if context changes first).
                if rs.scheduled_comment.is_none()
                    && rs.dialogue_cooldown <= 0.0
                    && settings.context_dialogue
                    && frequency != EnvironmentDialogueFrequency::Off
                    && rs.comment_times.len() < max_per_hour as usize
                {
                    if let Some(phrase_category) = env_phrase_category(best) {
                        let personality = world
                            .get::<Personality>(*entity)
                            .cloned()
                            .unwrap_or_else(|| Personality::from_traits(def.personality.traits));
                        let mood = world
                            .get::<MoodState>(*entity)
                            .cloned()
                            .unwrap_or_else(|| MoodState::from_config(&def.mood));
                        let relationship = world
                            .get::<Relationship>(*entity)
                            .cloned()
                            .unwrap_or_else(|| def.social.relationship.initial.clamped());
                        let chance = comment_chance(
                            &profile,
                            &personality,
                            &mood,
                            &relationship,
                            best,
                            frequency,
                        );
                        if world.resource_mut::<RngRes>().chance(chance) {
                            rs.scheduled_comment = Some(ScheduledComment {
                                context: best.context,
                                category: phrase_category.to_string(),
                                remaining_secs: settings.dialogue_delay_secs.max(0.05),
                            });
                        }
                    }
                }
                if let Some(mut slot) = world.get_mut::<EnvironmentReactionState>(*entity) {
                    *slot = rs;
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Window Interaction (overlay-only geometry; never moves/resizes real windows)
// ---------------------------------------------------------------------------------------------

/// Computes a safe placement anchor (world coordinates of the character's feet) for `rect`.
/// For top-border modes the sprite stands/sits above the window's top border so it never covers
/// window content. Placement is validated against the individual monitor work areas (not just
/// their union bounds), so stacked/offset monitors, gaps and mixed-DPI physical coordinates never
/// put the character off-screen. Returns `None` when no work area has room.
pub fn compute_window_anchor(
    geo: &WorldGeometry,
    sprite_w_base: f32,
    sprite_h_base: f32,
    rect: WindowRect,
    mode: WindowPoseMode,
) -> Option<(f32, f32)> {
    if !rect.is_valid() {
        return None;
    }
    let monitors = geo.monitors();
    if monitors.is_empty() {
        return None;
    }
    let sw = geo.px(sprite_w_base);
    let sh = geo.px(sprite_h_base);
    let half = (sw * 0.5).max(1.0);
    let margin = geo.px(2.0).max(2.0);
    let rect_x = rect.x as f32;
    let rect_y = rect.y as f32;
    let rect_w = rect.width.max(1) as f32;
    let rect_h = rect.height.max(1) as f32;
    let window_center = rect_x + rect_w * 0.5;

    if mode.is_on_top_border() {
        // Pick the work area under the window top border that has room for the whole sprite
        // above the border. The union bounding box is not enough: with stacked/offset monitors
        // part of it is not on any display, so a perched sprite could become invisible.
        let mut best: Option<(usize, f32)> = None;
        for (idx, m) in monitors.iter().enumerate() {
            let top = m.y;
            let bottom = m.y + m.h;
            if rect_y - sh < top + margin - 0.5 || rect_y > bottom - margin {
                continue;
            }
            let overlap = (rect_x + rect_w).min(m.x + m.w) - rect_x.max(m.x);
            if overlap <= 0.0 {
                continue;
            }
            let score = overlap
                + if window_center >= m.x && window_center <= m.x + m.w {
                    0.5
                } else {
                    0.0
                };
            if best.is_none_or(|(_, best_score)| score > best_score) {
                best = Some((idx, score));
            }
        }
        let (idx, _) = best?;
        let m = &monitors[idx];
        let min_x = m.x + half;
        let max_x = m.x + m.w - half;
        if min_x > max_x {
            return None;
        }
        let target_x = match mode {
            WindowPoseMode::LieOnTop => rect_x + rect_w * 0.35,
            WindowPoseMode::PeekFromSide => {
                let left_x = rect_x + half * 0.15;
                let right_x = rect_x + rect_w - half * 0.15;
                let left_room = (left_x - min_x).max(0.0);
                let right_room = (max_x - right_x).max(0.0);
                if right_room >= left_room {
                    right_x
                } else {
                    left_x
                }
            }
            WindowPoseMode::SitOnTop | WindowPoseMode::Observe | WindowPoseMode::StandNear => {
                window_center
            }
        };
        let x = target_x.clamp(min_x, max_x);
        return Some((x, rect_y));
    }

    // Stand beside the window on the desktop floor, preferring the side with more free space
    // and staying inside the work area that overlaps the window (never in a monitor gap).
    let gap = geo.px(8.0).max(4.0);
    let mut best: Option<(usize, f32)> = None;
    for (idx, m) in monitors.iter().enumerate() {
        let overlap = (rect_x + rect_w).min(m.x + m.w) - rect_x.max(m.x);
        if overlap <= 0.0 {
            continue;
        }
        let y_overlap = (rect_y + rect_h).min(m.y + m.h) - rect_y.max(m.y);
        let score = overlap + y_overlap.max(0.0) * 0.001;
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((idx, score));
        }
    }
    let idx = best
        .map(|(idx, _)| idx)
        .unwrap_or_else(|| geo.monitor_index_at(window_center));
    let m = &monitors[idx];
    let min_x = m.x + half;
    let max_x = m.x + m.w - half;
    if min_x > max_x {
        return None;
    }
    let left_x = rect_x - gap - half;
    let right_x = rect_x + rect_w + gap + half;
    let left_ok = left_x >= min_x && left_x <= max_x;
    let right_ok = right_x >= min_x && right_x <= max_x;
    let monitor_center = m.x + m.w * 0.5;
    let target_x = if left_ok && right_ok {
        if window_center >= monitor_center {
            left_x
        } else {
            right_x
        }
    } else if right_ok {
        right_x
    } else if left_ok {
        left_x
    } else {
        window_center
    };
    let x = target_x.clamp(min_x, max_x);
    let y = m.y + m.h - geo.floor_margin * geo.world_scale;
    Some((x, y))
}

fn pack_geometry_for(world: &World, _entity: bevy_ecs::entity::Entity, pack_id: &str) -> Option<(f32, f32)> {
    let defs = definitions(world);
    let pack = defs.pack(pack_id)?;
    Some((pack.definition.sprite.width, pack.definition.sprite.height))
}

/// Requests a visual window interaction for a character. Validates settings/privacy/fullscreen
/// and the active window; in manual mode bypasses cooldown/random chance (still requires enabled
/// Window Interaction and a non-ignored active window). Pending approach only boosts the Walking
/// weight — the FSM decides to walk.
pub fn request_window_interaction(
    world: &mut World,
    entity: bevy_ecs::entity::Entity,
    mode: Option<WindowPoseMode>,
    manual: bool,
) -> bool {
    let settings = world.resource::<GameSettings>().environment.clone();
    let context = world
        .get_resource::<EnvironmentContext>()
        .cloned()
        .unwrap_or_default();
    if !settings.enabled
        || settings.privacy_mode
        || !settings.window_interaction
        || !context.enabled
        || !context.reactions_allowed(&settings)
        || (settings.fullscreen_protection && context.fullscreen_active)
    {
        return false;
    }
    let Some(active_app) = context.active_application.clone() else {
        return false;
    };
    if !settings.interaction_allowed(&active_app.process_name) {
        return false;
    }
    let (Some(hwnd), Some(rect)) = (context.active_window_hwnd, context.active_window_rect) else {
        return false;
    };
    if !rect.is_valid() {
        return false;
    }
    let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
        return false;
    };
    if world.get::<CharacterHidden>(entity).is_some() {
        return false;
    }
    let Some(brain) = world.get::<CharacterBrain>(entity).cloned() else {
        return false;
    };
    if !matches!(brain.state, CharacterState::Idle | CharacterState::Walking)
        || brain.pending_drink.is_some()
        || brain.break_offer.is_some()
    {
        return false;
    }
    let Some((sprite_w, sprite_h)) = pack_geometry_for(world, entity, &identity.pack_id) else {
        return false;
    };
    let geo = geometry(world);
    let defs = definitions(world);
    let Some(pack) = defs.pack(&identity.pack_id) else {
        return false;
    };
    let profile = pack.definition.environment.clone();
    drop(defs);

    let (mode, anchor) = if let Some(m) = mode {
        let Some(a) = compute_window_anchor(&geo, sprite_w, sprite_h, rect, m) else {
            return false;
        };
        (m, a)
    } else {
        let personality = world
            .get::<Personality>(entity)
            .cloned()
            .unwrap_or_else(|| Personality::from_traits(desktop_kents_core::PersonalityTraits::default()));
        let laziness = trait_bias(personality.traits.laziness).max(0.0);
        let playful = trait_bias(personality.traits.playfulness).max(0.0);
        let mischief = trait_bias(personality.traits.mischievousness).max(0.0);
        let curiosity = trait_bias(personality.traits.curiosity).max(0.0);
        let mut candidates: Vec<(WindowPoseMode, f32, (f32, f32))> = Vec::new();
        for (m, weight) in [
            (WindowPoseMode::SitOnTop, 1.0),
            (WindowPoseMode::LieOnTop, 0.45 + 0.8 * laziness),
            (WindowPoseMode::PeekFromSide, 0.5 + 0.8 * playful + 0.5 * mischief),
            (WindowPoseMode::Observe, 0.55 + 0.9 * curiosity),
            (WindowPoseMode::StandNear, 0.35),
        ] {
            if let Some(a) = compute_window_anchor(&geo, sprite_w, sprite_h, rect, m) {
                candidates.push((m, weight, a));
            }
        }
        if candidates.is_empty() {
            return false;
        }
        let total: f32 = candidates.iter().map(|c| c.1).sum();
        let roll = world.resource_mut::<RngRes>().unit() * total.max(0.001);
        let mut acc = 0.0;
        let mut picked = candidates[candidates.len() - 1];
        for c in &candidates {
            if roll < acc + c.1 {
                picked = *c;
                break;
            }
            acc += c.1;
        }
        (picked.0, picked.2)
    };
    let Some(mut pose) = world.get::<WindowPose>(entity).cloned() else {
        return false;
    };
    if pose.active || pose.pending_approach {
        return false;
    }
    pose.pending_approach = true;
    pose.requested_mode = Some(mode);
    pose.target_hwnd = Some(hwnd);
    pose.target_process = Some(active_app.process_name.clone());
    pose.target_rect = Some(rect);
    pose.anchor_x = anchor.0;
    pose.anchor_y = anchor.1;
    pose.active = false;
    pose.arrived = false;
    pose.remaining_secs = 0.0;
    pose.manual_request = manual;
    if let Some(mut slot) = world.get_mut::<WindowPose>(entity) {
        *slot = pose;
    }
    if let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) {
        if manual {
            brain.decision_timer = 0.0;
        } else {
            brain.decision_timer = brain.decision_timer.min(0.5);
        }
    }
    let _ = profile;
    true
}

/// Consumes a pending window approach when the FSM starts `Walking`. Returns `(target_x, anchor_y)`
/// or `None` (invalid pending intent is cleared). `pending_approach` is cleared when consumed.
pub fn take_window_approach_target(
    world: &mut World,
    entity: bevy_ecs::entity::Entity,
    pack_id: &str,
) -> Option<(f32, f32)> {
    let pose = world.get::<WindowPose>(entity).cloned()?;
    if !pose.pending_approach || pose.active {
        return None;
    }
    let settings = world.resource::<GameSettings>().environment.clone();
    let context = world
        .get_resource::<EnvironmentContext>()
        .cloned()
        .unwrap_or_default();
    let cancel = |world: &mut World| {
        if let Some(mut p) = world.get_mut::<WindowPose>(entity) {
            p.pending_approach = false;
            p.requested_mode = None;
            p.target_hwnd = None;
            p.target_process = None;
            p.target_rect = None;
            p.manual_request = false;
        }
    };
    let valid = settings.enabled
        && !settings.privacy_mode
        && settings.window_interaction
        && context.enabled
        && context.reactions_allowed(&settings)
        && !(settings.fullscreen_protection && context.fullscreen_active)
        && context.active_window_hwnd.is_some()
        && context.active_window_hwnd == pose.target_hwnd
        && context.active_window_rect.is_some()
        && context
            .active_application
            .as_ref()
            .is_some_and(|a| settings.interaction_allowed(&a.process_name));
    if !valid {
        cancel(world);
        return None;
    }
    let Some(rect) = context.active_window_rect else {
        cancel(world);
        return None;
    };
    let Some(mode) = pose.requested_mode else {
        cancel(world);
        return None;
    };
    let Some((sw, sh)) = pack_geometry_for(world, entity, pack_id) else {
        cancel(world);
        return None;
    };
    let geo = geometry(world);
    let Some((ax, ay)) = compute_window_anchor(&geo, sw, sh, rect, mode) else {
        cancel(world);
        return None;
    };
    if let Some(mut p) = world.get_mut::<WindowPose>(entity) {
        p.pending_approach = false;
        p.anchor_x = ax;
        p.anchor_y = ay;
        p.target_rect = Some(rect);
    }
    Some((ax, ay))
}

/// Activates the pose after the character arrived at the window anchor (called by movement).
pub fn activate_window_pose(
    world: &mut World,
    entity: bevy_ecs::entity::Entity,
    pack_id: &str,
) -> bool {
    // target already consumed by take_window_approach_target; validate live context again.
    let Some(pose) = world.get::<WindowPose>(entity).cloned() else {
        return false;
    };
    if pose.active || pose.pending_approach {
        return false;
    }
    let Some(mode) = pose.requested_mode else {
        return false;
    };
    let settings = world.resource::<GameSettings>().environment.clone();
    let context = world
        .get_resource::<EnvironmentContext>()
        .cloned()
        .unwrap_or_default();
    let valid = settings.enabled
        && !settings.privacy_mode
        && settings.window_interaction
        && context.enabled
        && context.reactions_allowed(&settings)
        && !(settings.fullscreen_protection && context.fullscreen_active)
        && context.active_window_hwnd.is_some()
        && context.active_window_hwnd == pose.target_hwnd
        && context.active_window_rect.is_some()
        && context
            .active_application
            .as_ref()
            .is_some_and(|a| settings.interaction_allowed(&a.process_name));
    if !valid {
        release_window_pose(world, entity);
        return false;
    }
    let Some(rect) = context.active_window_rect else {
        release_window_pose(world, entity);
        return false;
    };
    let Some((sw, sh)) = pack_geometry_for(world, entity, pack_id) else {
        release_window_pose(world, entity);
        return false;
    };
    let geo = geometry(world);
    let Some((ax, ay)) = compute_window_anchor(&geo, sw, sh, rect, mode) else {
        release_window_pose(world, entity);
        return false;
    };
    let duration = {
        let mut rng = world.resource_mut::<RngRes>();
        rng.range(settings.window_interaction_duration_secs).max(1.0)
    };
    let facing = Facing::from_dx((rect.x as f32 + rect.width as f32 * 0.5) - ax);
    if let Some(mut p) = world.get_mut::<WindowPose>(entity) {
        p.active = true;
        p.arrived = true;
        p.mode = Some(mode);
        p.anchor_x = ax;
        p.anchor_y = ay;
        p.target_rect = Some(rect);
        p.remaining_secs = duration;
        p.pending_approach = false;
    }
    if let Some(mut pos) = world.get_mut::<Position>(entity) {
        pos.0 = Vec2::new(ax, ay);
    }
    if let Some(mut vel) = world.get_mut::<Velocity>(entity) {
        vel.0.x = 0.0;
    }
    if let Some(mut f) = world.get_mut::<Facing>(entity) {
        if let Some(nf) = facing {
            *f = nf;
        }
    }
    if let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) {
        brain.decision_timer = brain.decision_timer.max(duration.max(0.5));
    }
    let mut tracker = world
        .get_resource::<EnvironmentTracker>()
        .cloned()
        .unwrap_or_default();
    tracker.aggregate.window_interactions = tracker
        .aggregate
        .window_interactions
        .saturating_add(1);
    world.insert_resource(tracker);
    true
}

/// Releases any active/pending window pose, returning the character to the desktop floor.
/// There is no post-pose cooldown: the next autonomous approach can be chosen as soon as the
/// character is idle again and the live window context still allows it.
pub fn release_window_pose(world: &mut World, entity: bevy_ecs::entity::Entity) {
    let Some(pose) = world.get::<WindowPose>(entity).cloned() else {
        return;
    };
    if !pose.active && !pose.pending_approach && pose.requested_mode.is_none() {
        return;
    }
    if pose.active {
        let geo = geometry(world);
        let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
            return;
        };
        let half_w = pack_geometry_for(world, entity, &identity.pack_id)
            .map(|(w, _)| geo.px(w * 0.5))
            .unwrap_or_else(|| geo.px(8.0));
        // Dismount onto the floor of the monitor that contained the perch (works for stacked /
        // offset / mixed-DPI monitor layouts and never leaves the character in a monitor gap).
        let monitor = geo.monitor_index_near(pose.anchor_x, pose.anchor_y);
        let x = geo.clamp_x_to_monitor(monitor, pose.anchor_x, half_w);
        let y = geo.floor_y_at_point(x, pose.anchor_y);
        if let Some(mut pos) = world.get_mut::<Position>(entity) {
            pos.0 = Vec2::new(x, y);
        }
        if let Some(mut vel) = world.get_mut::<Velocity>(entity) {
            vel.0.x = 0.0;
        }
    }
    if let Some(mut p) = world.get_mut::<WindowPose>(entity) {
        p.active = false;
        p.arrived = false;
        p.mode = None;
        p.target_hwnd = None;
        p.target_process = None;
        p.target_rect = None;
        p.remaining_secs = 0.0;
        p.pending_approach = false;
        p.requested_mode = None;
        p.manual_request = false;
    }
}

/// True while the character is perched on a window top border (movement/floor glue must yield).
pub fn window_pose_is_perched(world: &World, entity: bevy_ecs::entity::Entity) -> bool {
    world
        .get::<WindowPose>(entity)
        .is_some_and(|p| p.active && p.arrived && p.mode.is_some_and(|m| m.is_on_top_border()))
}

/// Fixed-step maintenance of window poses and autonomous approach attempts.
pub fn window_interaction_system(world: &mut World, dt: f32) {
    if !(dt.is_finite() && dt > 0.0) {
        return;
    }
    let settings = world.resource::<GameSettings>().environment.clone();
    // Copy only the context fields needed by the per-step pose maintenance instead of cloning
    // the whole `EnvironmentContext` (including the open-applications vector) every step.
    let (
        context_enabled,
        context_reactions_allowed,
        context_fullscreen_active,
        active_application,
        active_window_hwnd,
        active_window_rect,
    ) = world
        .get_resource::<EnvironmentContext>()
        .map(|c| {
            (
                c.enabled,
                c.reactions_allowed(&settings),
                c.fullscreen_active,
                c.active_application.clone(),
                c.active_window_hwnd,
                c.active_window_rect,
            )
        })
        .unwrap_or((false, false, false, None, None, None));
    let reactions_ok = settings.enabled
        && !settings.privacy_mode
        && context_enabled
        && context_reactions_allowed
        && !(settings.fullscreen_protection && context_fullscreen_active);
    let ui_blocked = world
        .get_resource::<crate::personality::SocialGate>()
        .map(|g| g.suppressed)
        .unwrap_or(false);
    let entities = character_entities(world);

    for entity in entities {
        let Some(pose) = world.get::<WindowPose>(entity).cloned() else {
            continue;
        };
        let Some(identity) = world.get::<CharacterIdentity>(entity).cloned() else {
            continue;
        };
        let Some(brain) = world.get::<CharacterBrain>(entity).cloned() else {
            continue;
        };
        let hidden = world.get::<CharacterHidden>(entity).is_some();

        // Global off / privacy / disabled — drop active/pending poses.
        if !settings.enabled || settings.privacy_mode || !settings.window_interaction {
            if pose.active || pose.pending_approach {
                release_window_pose(world, entity);
            }
            continue;
        }
        if hidden {
            if pose.active || pose.pending_approach {
                release_window_pose(world, entity);
            }
            continue;
        }

        // Active pose maintenance.
        if pose.active {
            let active_valid = reactions_ok
                && brain.state == CharacterState::Idle
                && active_window_hwnd.is_some()
                && active_window_hwnd == pose.target_hwnd
                && active_window_rect.is_some()
                && active_application
                    .as_ref()
                    .is_some_and(|a| settings.interaction_allowed(&a.process_name));
            if !active_valid {
                release_window_pose(world, entity);
                continue;
            }
            let Some(rect) = active_window_rect else {
                release_window_pose(world, entity);
                continue;
            };
            let Some(mode) = pose.mode else {
                release_window_pose(world, entity);
                continue;
            };
            let remaining = pose.remaining_secs - dt;
            if remaining <= 0.0 {
                release_window_pose(world, entity);
                continue;
            }
            let Some((sw, sh)) = pack_geometry_for(world, entity, &identity.pack_id) else {
                release_window_pose(world, entity);
                continue;
            };
            let geo = geometry(world);
            let Some((ax, ay)) = compute_window_anchor(&geo, sw, sh, rect, mode) else {
                release_window_pose(world, entity);
                continue;
            };
            if let Some(mut p) = world.get_mut::<WindowPose>(entity) {
                p.remaining_secs = remaining;
                p.anchor_x = ax;
                p.anchor_y = ay;
                p.target_rect = Some(rect);
            }
            if let Some(mut pos) = world.get_mut::<Position>(entity) {
                pos.0 = Vec2::new(ax, ay);
            }
            if let Some(mut vel) = world.get_mut::<Velocity>(entity) {
                vel.0.x = 0.0;
            }
            if mode.is_on_top_border() {
                let center_x = rect.x as f32 + rect.width as f32 * 0.5;
                if let Some(nf) = Facing::from_dx(center_x - ax) {
                    if let Some(mut f) = world.get_mut::<Facing>(entity) {
                        *f = nf;
                    }
                }
            }
            if let Some(mut brain) = world.get_mut::<CharacterBrain>(entity) {
                brain.decision_timer = brain.decision_timer.max(remaining + 0.1);
            }
            continue;
        }

        // Pending approach: validate the live context; cancel silently if the window changed.
        if pose.pending_approach {
            let still_valid = reactions_ok
                && matches!(brain.state, CharacterState::Idle | CharacterState::Walking)
                && active_window_hwnd.is_some()
                && active_window_hwnd == pose.target_hwnd
                && active_window_rect.is_some()
                && active_application
                    .as_ref()
                    .is_some_and(|a| settings.interaction_allowed(&a.process_name));
            if !still_valid {
                release_window_pose(world, entity);
            }
            continue;
        }

        // Autonomous attempt — no cooldown. The per-step probability is deliberately small
        // (≈0.5–2 s expected wait for typical profiles) so he notices the active window soon
        // after becoming idle, while interests/personality/UI/fullscreen gates still apply.
        if ui_blocked
            || !reactions_ok
            || brain.state != CharacterState::Idle
            || brain.pending_drink.is_some()
            || brain.break_offer.is_some()
        {
            continue;
        }
        let Some(app) = active_application.as_ref() else {
            continue;
        };
        if !settings.interaction_allowed(&app.process_name)
            || active_window_rect.is_none()
            || active_window_hwnd.is_none()
        {
            continue;
        }
        let defs = definitions(world);
        let Some(pack) = defs.pack(&identity.pack_id) else {
            continue;
        };
        let profile = &pack.definition.environment;
        let interest = profile.interest_for(app.category).clamp(0.5, 1.6);
        let personality = world
            .get::<Personality>(entity)
            .cloned()
            .unwrap_or_else(|| Personality::from_traits(pack.definition.personality.traits));
        let curiosity = 1.0 + 0.25 * trait_bias(personality.traits.curiosity);
        let playful = 1.0 + 0.25 * trait_bias(personality.traits.playfulness);
        let chance = (WINDOW_INTERACTION_BASE_CHANCE
            * profile.window_interaction_interest.max(0.0)
            * interest
            * curiosity
            * playful)
            .clamp(0.0, 0.25);
        drop(defs);
        if !world.resource_mut::<RngRes>().chance(chance) {
            continue;
        }
        // If the live context changed between the check and the request, simply try again on a
        // later tick — there is no retry timer.
        let _ = request_window_interaction(world, entity, None, false);
    }
}

/// Helper for tests/tools: poses and reaction states are attached at spawn/load with fresh state.
pub fn fresh_environment_components() -> (WindowPose, EnvironmentReactionState) {
    (WindowPose::default(), EnvironmentReactionState::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_thresholds_and_hysteresis() {
        let mut s = EnvironmentSettings::default();
        s.idle_threshold_secs = 120;
        s.away_threshold_secs = 600;
        s.activity_hysteresis_secs = 10;
        // Entering Idle/Away at exact thresholds.
        assert_eq!(classify_activity(0.0, UserActivity::Unknown, &s), UserActivity::Active);
        assert_eq!(classify_activity(119.9, UserActivity::Active, &s), UserActivity::Active);
        assert_eq!(classify_activity(120.0, UserActivity::Active, &s), UserActivity::Idle);
        assert_eq!(classify_activity(599.0, UserActivity::Idle, &s), UserActivity::Idle);
        assert_eq!(classify_activity(600.0, UserActivity::Idle, &s), UserActivity::Away);
        // Hysteresis prevents flapping on recovery.
        assert_eq!(classify_activity(595.0, UserActivity::Away, &s), UserActivity::Away);
        assert_eq!(classify_activity(589.0, UserActivity::Away, &s), UserActivity::Idle);
        assert_eq!(classify_activity(115.0, UserActivity::Idle, &s), UserActivity::Idle);
        assert_eq!(classify_activity(109.0, UserActivity::Idle, &s), UserActivity::Active);
        assert_eq!(classify_activity(0.0, UserActivity::Away, &s), UserActivity::Active);
        assert_eq!(
            classify_activity(f32::NAN, UserActivity::Active, &s),
            UserActivity::Unknown
        );
        // Thresholds are configurable.
        s.idle_threshold_secs = 30;
        s.away_threshold_secs = 60;
        assert_eq!(classify_activity(31.0, UserActivity::Active, &s), UserActivity::Idle);
        assert_eq!(classify_activity(61.0, UserActivity::Idle, &s), UserActivity::Away);
    }

    #[test]
    fn window_anchor_candidates_use_geometry_and_available_space() {
        let geo = WorldGeometry::from_work_areas(
            vec![desktop_kents_core::geometry::WorkArea::new(0.0, 0.0, 1920.0, 1040.0)],
            2.0,
        );
        let rect = WindowRect::new(500, 300, 800, 500);
        // sprite 44x44 base -> 88x88 world px at scale 2.
        let sit = compute_window_anchor(&geo, 44.0, 44.0, rect, WindowPoseMode::SitOnTop).unwrap();
        assert!((sit.0 - 900.0).abs() < 1.0);
        assert!((sit.1 - 300.0).abs() < 0.1);
        // No room above a window touching the top edge -> top-border anchors invalid.
        let top = WindowRect::new(500, 20, 800, 500);
        assert!(compute_window_anchor(&geo, 44.0, 44.0, top, WindowPoseMode::SitOnTop).is_none());
        assert!(compute_window_anchor(&geo, 44.0, 44.0, top, WindowPoseMode::LieOnTop).is_none());
        // Standing near works even for top-touching windows (floor beside it).
        let near = compute_window_anchor(&geo, 44.0, 44.0, top, WindowPoseMode::StandNear).unwrap();
        assert!(near.0 < 500.0 || near.0 > 1300.0);
        assert!((near.1 - geo.floor_y_at(near.0)).abs() < 0.1);
        // Multiple monitors / negative coordinates.
        let geo_multi = WorldGeometry::from_work_areas(
            vec![
                desktop_kents_core::geometry::WorkArea::new(-1920.0, 0.0, 1920.0, 1040.0),
                desktop_kents_core::geometry::WorkArea::new(0.0, 0.0, 1920.0, 1040.0),
            ],
            2.0,
        );
        let left_rect = WindowRect::new(-1500, 200, 700, 500);
        let a = compute_window_anchor(&geo_multi, 44.0, 44.0, left_rect, WindowPoseMode::SitOnTop).unwrap();
        let b = geo_multi.bounds();
        assert!(a.0 >= b.x + 44.0 && a.0 <= b.right() - 44.0);
    }

    #[test]
    fn window_anchor_uses_work_areas_for_offset_monitors_gaps_and_world_scale() {
        // Right monitor starts lower than the left one (offset vertically by 300 px).
        let geo = WorldGeometry::from_work_areas(
            vec![
                desktop_kents_core::geometry::WorkArea::new(0.0, 0.0, 1920.0, 1040.0),
                desktop_kents_core::geometry::WorkArea::new(1920.0, 300.0, 1280.0, 720.0),
            ],
            2.0,
        );
        // Window top at y=380 leaves 80 px above, less than sprite height 88 + margin on the
        // right monitor (top=300): top-border placement is unavailable, not floating off-screen.
        let low = WindowRect::new(2000, 380, 600, 400);
        assert!(compute_window_anchor(&geo, 44.0, 44.0, low, WindowPoseMode::SitOnTop).is_none());
        assert!(compute_window_anchor(&geo, 44.0, 44.0, low, WindowPoseMode::Observe).is_none());
        // Lower window has room above on the right monitor.
        let room = WindowRect::new(2000, 420, 600, 400);
        let (x, y) = compute_window_anchor(&geo, 44.0, 44.0, room, WindowPoseMode::SitOnTop).unwrap();
        assert!((x - 2300.0).abs() < 0.5);
        assert!((y - 420.0).abs() < 0.1);
        assert!(x - 44.0 >= 1920.0 && x + 44.0 <= 3200.0, "inside right monitor: {x}");
        // Standing near uses the right monitor floor (300 + 720 - 12), not the union floor.
        let (nx, ny) = compute_window_anchor(&geo, 44.0, 44.0, low, WindowPoseMode::StandNear).unwrap();
        assert!(nx >= 1964.0 && nx <= 3156.0, "near anchor on right monitor: {nx}");
        assert!((ny - 1008.0).abs() < 0.1, "right monitor floor: {ny}");

        // Monitor gap: the anchor never lands between displays.
        let gap_geo = WorldGeometry::from_work_areas(
            vec![
                desktop_kents_core::geometry::WorkArea::new(0.0, 0.0, 1920.0, 1040.0),
                desktop_kents_core::geometry::WorkArea::new(2200.0, 0.0, 1920.0, 1040.0),
            ],
            2.0,
        );
        let edge = WindowRect::new(1200, 300, 700, 400);
        let (gx, gy) = compute_window_anchor(&gap_geo, 44.0, 44.0, edge, WindowPoseMode::StandNear).unwrap();
        assert!(gx <= 1920.0, "must not stand in the 280 px monitor gap: {gx}");
        assert!(
            gap_geo.in_work_area(desktop_kents_core::geometry::Vec2::new(gx, gy)),
            "anchor inside a work area"
        );

        // World scale (character scale × DPI level) changes the room required above a window.
        let single = WorldGeometry::from_work_areas(
            vec![desktop_kents_core::geometry::WorkArea::new(0.0, 0.0, 1920.0, 1080.0)],
            2.0,
        );
        let near_top = WindowRect::new(500, 110, 800, 500);
        assert!(
            compute_window_anchor(&single, 44.0, 44.0, near_top, WindowPoseMode::SitOnTop).is_some()
        );
        let mut high_dpi = single.clone();
        high_dpi.set_world_scale(3.0);
        assert!(
            compute_window_anchor(&high_dpi, 44.0, 44.0, near_top, WindowPoseMode::SitOnTop)
                .is_none(),
            "sprite is 132 px tall at 3x scale, no room above y=110"
        );
    }

    #[test]
    fn context_kind_priority_and_switch_window() {
        let mut s = EnvironmentSettings::default();
        let mut tr = EnvironmentTracker::default();
        tr.activity = UserActivity::Active;
        tr.active_category = Some(ApplicationCategory::Development);
        assert_eq!(compute_context_kind(&tr, &s, 0.0), EnvironmentContextKind::Development);
        tr.active_duration_secs = 90.0 * 60.0;
        assert_eq!(compute_context_kind(&tr, &s, 0.0), EnvironmentContextKind::LongSession);
        s.frequent_switch_threshold = 3;
        for i in 0..3 {
            tr.switch_times.push_back(i as f64);
        }
        assert_eq!(compute_context_kind(&tr, &s, 3.0), EnvironmentContextKind::FrequentSwitching);
        // Degraded activity overrides category.
        tr.activity = UserActivity::Idle;
        assert_eq!(compute_context_kind(&tr, &s, 3.0), EnvironmentContextKind::Idle);
        tr.activity = UserActivity::Away;
        assert_eq!(compute_context_kind(&tr, &s, 3.0), EnvironmentContextKind::Away);
    }

    #[test]
    fn context_significance_scores_major_transitions_higher() {
        assert!(
            context_transition_significance(
                EnvironmentContextKind::Development,
                EnvironmentContextKind::Gaming,
                UserActivity::Active
            ) > context_transition_significance(
                EnvironmentContextKind::Development,
                EnvironmentContextKind::Office,
                UserActivity::Active
            )
        );
        assert!(
            context_transition_significance(
                EnvironmentContextKind::Away,
                EnvironmentContextKind::Development,
                UserActivity::Active
            ) >= 75.0
        );
        assert_eq!(
            context_transition_significance(
                EnvironmentContextKind::Development,
                EnvironmentContextKind::Development,
                UserActivity::Active
            ),
            0.0
        );
    }
}
