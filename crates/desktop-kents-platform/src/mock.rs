//! Deterministic in-memory platform adapter for tests and headless runs.

use crate::{DesktopPlatform, EnvironmentPollStats, MonitorInfo, MouseButtons, PlatformError};
use desktop_kents_core::environment::{EnvironmentSettings, EnvironmentSnapshot};
use desktop_kents_core::geometry::Vec2;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// Mock adapter: every value is read from / written to public fields.
#[derive(Debug)]
pub struct MockPlatform {
    pub monitors: Vec<MonitorInfo>,
    pub cursor: Option<Vec2>,
    pub buttons: MouseButtons,
    /// Local hour returned by [`DesktopPlatform::local_hour`] (defaults to 12:00).
    pub local_hour: f32,
    /// Optional deterministic environment snapshot returned when Environment Awareness is active.
    /// Tests mutate this between polls to simulate window/activity changes; `None` = unavailable.
    pub environment_snapshot: Option<EnvironmentSnapshot>,
    /// Optional OS-event hint consumed by [`DesktopPlatform::environment_event_pending`].
    pub environment_event_flag: AtomicBool,
    /// Simulates the background-worker path of the Windows adapter (async request/take).
    pub environment_async: bool,
    /// Holds a completed async capture back to simulate a slow worker (tests).
    pub environment_hold: AtomicBool,
    /// Pending async capture produced by `request_environment_snapshot`.
    pub environment_pending: Mutex<Option<EnvironmentSnapshot>>,
    /// Async capture requests accepted (tests).
    pub environment_requests: AtomicUsize,
    /// Async snapshots taken by the host (tests).
    pub environment_taken: AtomicUsize,
    /// Autostart flag written through [`DesktopPlatform::set_autostart`].
    pub autostart: AtomicBool,
    /// Number of times autostart was enabled/disabled.
    pub autostart_writes: AtomicUsize,
}

impl Default for MockPlatform {
    fn default() -> Self {
        Self {
            monitors: Vec::new(),
            cursor: None,
            buttons: MouseButtons::default(),
            local_hour: 12.0,
            environment_snapshot: None,
            environment_event_flag: AtomicBool::new(false),
            environment_async: false,
            environment_hold: AtomicBool::new(false),
            environment_pending: Mutex::new(None),
            environment_requests: AtomicUsize::new(0),
            environment_taken: AtomicUsize::new(0),
            autostart: AtomicBool::new(false),
            autostart_writes: AtomicUsize::new(0),
        }
    }
}

impl DesktopPlatform for MockPlatform {
    fn name(&self) -> &'static str {
        "mock"
    }

    fn monitors(&self) -> Vec<MonitorInfo> {
        self.monitors.clone()
    }

    fn cursor_position(&self) -> Option<Vec2> {
        self.cursor
    }

    fn mouse_buttons(&self) -> MouseButtons {
        self.buttons
    }

    fn local_hour(&self) -> f32 {
        if self.local_hour.is_finite() {
            self.local_hour.rem_euclid(24.0)
        } else {
            12.0
        }
    }

    fn environment_available(&self) -> bool {
        self.environment_snapshot.is_some()
    }

    fn environment_snapshot(&self, settings: &EnvironmentSettings) -> EnvironmentSnapshot {
        if !settings.enabled || settings.privacy_mode {
            return EnvironmentSnapshot::default();
        }
        self.environment_snapshot
            .clone()
            .filter(|s| s.available)
            .unwrap_or_default()
    }

    fn environment_event_pending(&self) -> bool {
        self.environment_event_flag.swap(false, Ordering::Relaxed)
    }

    fn environment_collection_async(&self) -> bool {
        self.environment_async
    }

    fn request_environment_snapshot(&self, settings: &EnvironmentSettings) {
        if !self.environment_async || !settings.enabled || settings.privacy_mode {
            return;
        }
        self.environment_requests.fetch_add(1, Ordering::Relaxed);
        if let Some(snapshot) = self
            .environment_snapshot
            .clone()
            .filter(|s| s.available)
        {
            if let Ok(mut pending) = self.environment_pending.lock() {
                *pending = Some(snapshot);
            }
        }
    }

    fn take_environment_snapshot(&self) -> Option<EnvironmentSnapshot> {
        if !self.environment_async || self.environment_hold.load(Ordering::Relaxed) {
            return None;
        }
        let taken = self
            .environment_pending
            .lock()
            .ok()
            .and_then(|mut pending| pending.take());
        if taken.is_some() {
            self.environment_taken.fetch_add(1, Ordering::Relaxed);
        }
        taken
    }

    fn environment_stats(&self) -> EnvironmentPollStats {
        let requests = self.environment_requests.load(Ordering::Relaxed) as u64;
        EnvironmentPollStats {
            requests,
            captures: requests,
            ..EnvironmentPollStats::default()
        }
    }

    fn autostart_enabled(&self) -> Result<bool, PlatformError> {
        Ok(self.autostart.load(Ordering::Relaxed))
    }

    fn set_autostart(&self, enabled: bool) -> Result<(), PlatformError> {
        self.autostart.store(enabled, Ordering::Relaxed);
        self.autostart_writes.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}
