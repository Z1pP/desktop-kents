//! Platform abstraction layer (3, 4): everything that touches the operating system lives behind
//! the [`DesktopPlatform`] trait, so the engine, UI and storage stay platform independent.
//!
//! * Monitors — work areas in physical pixels and per-monitor DPI scale factors.
//! * Cursor — global cursor position (virtual-screen pixels, negative coordinates allowed) and
//!   the state of the left/right mouse buttons. Polling the global cursor is what makes the
//!   click-through overlay work: the window only receives clicks while the cursor is over
//!   interactive UI or a character/item, and the application still knows where the pointer is.
//! * Overlay window styling — no activation, no taskbar button, tool window.
//! * Click-through toggling (delegates to winit's `set_cursor_hittest`).
//! * Autostart registration (optional, user controlled).
//! * System tray icon and menu ([`tray`]).
//!
//! Implementations:
//! * [`windows::WindowsPlatform`] — full Windows adapter (Win32 monitors/DPI, cursor polling,
//!   `HKCU\...\Run` autostart, overlay ex-styles).
//! * [`fallback::FallbackPlatform`] — minimal adapter for non-Windows targets (single monitor,
//!   no autostart); see `docs/PLATFORM.md` for the Linux/macOS status.
//! * [`mock::MockPlatform`] — deterministic in-memory adapter for tests.

pub mod error;
pub mod fallback;
pub mod mock;
pub mod tray;

#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
mod windows_env;

pub use error::PlatformError;
pub use tray::{Tray, TrayEvent, TrayState};

use desktop_kents_core::environment::{EnvironmentSettings, EnvironmentSnapshot};
use desktop_kents_core::geometry::{Vec2, WorkArea};
use desktop_kents_core::WorldGeometry;
use winit::window::Window;

/// Description of one monitor in physical pixels (virtual-screen coordinates).
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorInfo {
    /// Device name, e.g. `\\.\DISPLAY1`. Informational only.
    pub name: String,
    /// Work area (screen area excluding the taskbar) in virtual-screen physical pixels.
    pub work_area: WorkArea,
    /// DPI scale factor of the monitor (1.0 = 96 DPI, 1.5 = 144 DPI, ...).
    pub scale_factor: f64,
    /// True for the primary monitor (the origin of the coordinate system).
    pub primary: bool,
}

/// State of the mouse buttons polled globally (independent of window focus).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseButtons {
    pub left: bool,
    pub right: bool,
}

/// Worker/polling counters for Environment Awareness (load and latency diagnostics).
///
/// Synchronous adapters leave these at zero. The Windows adapter fills them from its background
/// perception thread; `*_us` fields are microseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnvironmentPollStats {
    /// Accepted capture requests.
    pub requests: u64,
    /// Completed captures (including snapshots later dropped or not collected yet).
    pub captures: u64,
    /// Requests coalesced into an already pending, not-yet-started capture.
    pub coalesced: u64,
    /// Completed snapshots replaced by a newer one before the host took them.
    pub dropped: u64,
    /// Capture duration of the last completed snapshot.
    pub last_capture_us: u64,
    /// Longest capture duration observed.
    pub max_capture_us: u64,
    /// Request → completed snapshot latency of the last capture.
    pub last_latency_us: u64,
    /// Longest request → completed snapshot latency observed.
    pub max_latency_us: u64,
}

/// Operating-system adapter used by the application host.
pub trait DesktopPlatform {
    /// Short adapter name for logs (`windows`, `fallback`, `mock`).
    fn name(&self) -> &'static str;

    /// Enumerates monitors with their work areas and DPI scale factors. The primary monitor is
    /// listed too; order is the OS order (callers should not rely on a specific order).
    fn monitors(&self) -> Vec<MonitorInfo>;

    /// Global cursor position in virtual-screen physical pixels (same coordinate space as
    /// [`MonitorInfo::work_area`]; monitors left/above the primary give negative coordinates).
    fn cursor_position(&self) -> Option<Vec2>;

    /// Local wall-clock hour (`0.0..24.0`, fractional) for the soft daily routine. The default
    /// implementation returns 12:00 (noon) for headless/mock adapters; Windows reads the local time.
    fn local_hour(&self) -> f32 {
        12.0
    }

    /// Global left/right mouse button state.
    fn mouse_buttons(&self) -> MouseButtons;

    /// True when the adapter can observe the OS window environment (Windows only).
    fn environment_available(&self) -> bool {
        false
    }

    /// Captures one raw environment snapshot (top-level windows, foreground window, last-input
    /// idle time). Called only at the configured poll interval or after an OS event hint, never
    /// per frame. `settings` is used to avoid reading titles of ignored/disabled apps and to
    /// return an empty snapshot in Privacy Mode / when disabled.
    fn environment_snapshot(&self, _settings: &EnvironmentSettings) -> EnvironmentSnapshot {
        EnvironmentSnapshot::default()
    }

    /// Returns true at most once after an OS window event (SetWinEventHook hint) so the host
    /// can poll earlier than the periodic interval. Adapters without hooks return false.
    fn environment_event_pending(&self) -> bool {
        false
    }

    /// True when snapshots are collected asynchronously on a background worker
    /// (`request_environment_snapshot` + `take_environment_snapshot`). Synchronous adapters
    /// (mock/tests, fallback) return false and are polled through `environment_snapshot`.
    fn environment_collection_async(&self) -> bool {
        false
    }

    /// Queues one non-blocking background capture (used only when
    /// [`DesktopPlatform::environment_collection_async`] is true). Pending requests coalesce;
    /// never blocks the caller. Ignored by synchronous adapters.
    fn request_environment_snapshot(&self, _settings: &EnvironmentSettings) {}

    /// Takes the latest completed background snapshot without blocking, if any.
    fn take_environment_snapshot(&self) -> Option<EnvironmentSnapshot> {
        None
    }

    /// Worker/perception counters for diagnostics and load/latency measurements.
    fn environment_stats(&self) -> EnvironmentPollStats {
        EnvironmentPollStats::default()
    }

    /// Applies overlay window styles (no activation on click, no taskbar entry).
    fn prepare_overlay_window(&self, _window: &Window) -> Result<(), PlatformError> {
        Ok(())
    }

    /// Enables or disables mouse click-through for the overlay window. Works through winit's
    /// `set_cursor_hittest` (`WS_EX_TRANSPARENT | WS_EX_LAYERED` on Windows).
    fn set_click_through(&self, window: &Window, click_through: bool) -> Result<(), PlatformError> {
        window
            .set_cursor_hittest(!click_through)
            .map_err(|e| PlatformError::Overlay(format!("set_cursor_hittest failed: {e}")))
    }

    /// True when the application is registered for autostart on user login.
    fn autostart_enabled(&self) -> Result<bool, PlatformError>;

    /// Registers or unregisters the application for autostart on user login.
    fn set_autostart(&self, enabled: bool) -> Result<(), PlatformError>;
}

/// The platform adapter for the current target.
pub fn current_platform() -> Box<dyn DesktopPlatform> {
    #[cfg(windows)]
    {
        Box::new(windows::WindowsPlatform::new())
    }
    #[cfg(not(windows))]
    {
        Box::new(fallback::FallbackPlatform::new())
    }
}

/// Builds the world geometry from platform monitors at the given `world_scale`.
pub fn geometry_from_monitors(monitors: &[MonitorInfo], world_scale: f32) -> WorldGeometry {
    let areas: Vec<WorkArea> = monitors.iter().map(|m| m.work_area).collect();
    WorldGeometry::from_work_areas(areas, world_scale)
}

/// DPI scale factor of the primary monitor (falls back to the first monitor, then to 1.0).
pub fn primary_scale_factor(monitors: &[MonitorInfo]) -> f64 {
    monitors
        .iter()
        .find(|m| m.primary)
        .or_else(|| monitors.first())
        .map(|m| m.scale_factor)
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use desktop_kents_core::settings::GameSettings;

    fn sample_monitors() -> Vec<MonitorInfo> {
        vec![
            MonitorInfo {
                name: "left".into(),
                work_area: WorkArea::new(-1920.0, 0.0, 1920.0, 1040.0),
                scale_factor: 1.0,
                primary: false,
            },
            MonitorInfo {
                name: "primary".into(),
                work_area: WorkArea::new(0.0, 0.0, 2560.0, 1400.0),
                scale_factor: 1.5,
                primary: true,
            },
        ]
    }

    #[test]
    fn geometry_from_monitors_keeps_negative_coordinates_and_floor() {
        let monitors = sample_monitors();
        let dpi = GameSettings::dpi_level(primary_scale_factor(&monitors));
        assert_eq!(dpi, 2.0, "1.5 rounds to DPI level 2");
        let scale = GameSettings::with_dpi(1.5).world_scale(dpi);
        let geo = geometry_from_monitors(&monitors, scale);
        assert_eq!(geo.monitors().len(), 2);
        assert_eq!(geo.bounds().x, -1920.0);
        assert_eq!(geo.bounds().right(), 2560.0);
        // Floor of the left monitor is above the primary monitor's floor.
        assert!(geo.floor_y_at(-500.0) < geo.floor_y_at(500.0));
        // Trash bin lives on the rightmost monitor.
        let trash = geo.trash_rect(112.0);
        assert!(trash.x > 1920.0);
    }

    #[test]
    fn primary_scale_factor_falls_back_gracefully() {
        assert_eq!(primary_scale_factor(&[]), 1.0);
        let mut m = sample_monitors();
        m[1].primary = false;
        assert_eq!(primary_scale_factor(&m), 1.0, "first monitor used when none is primary");
        m[0].scale_factor = f64::NAN;
        assert_eq!(primary_scale_factor(&m), 1.0);
    }

    #[test]
    fn fallback_platform_provides_a_single_monitor() {
        let p = fallback::FallbackPlatform::new();
        let monitors = p.monitors();
        assert_eq!(monitors.len(), 1);
        assert!(monitors[0].primary);
        let geo = geometry_from_monitors(&monitors, 2.0);
        assert!(geo.floor_y_at(100.0) > 0.0);
        assert_eq!(p.name(), "fallback");
    }

    #[test]
    fn mock_platform_is_deterministic() {
        let mut p = mock::MockPlatform::default();
        assert_eq!(p.name(), "mock");
        assert!(p.monitors().is_empty());
        p.cursor = Some(Vec2::new(-10.0, 20.0));
        assert_eq!(p.cursor_position(), Some(Vec2::new(-10.0, 20.0)));
        p.buttons = MouseButtons { left: true, right: false };
        assert!(p.mouse_buttons().left);
        assert!(!p.autostart_enabled().unwrap());
        p.set_autostart(true).unwrap();
        assert!(p.autostart_enabled().unwrap());
        p.set_autostart(false).unwrap();
        assert!(!p.autostart_enabled().unwrap());
        assert_eq!(p.autostart_writes.load(std::sync::atomic::Ordering::Relaxed), 2);
    }
}
