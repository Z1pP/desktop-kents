//! Minimal fallback adapter for targets without a dedicated native adapter (Linux, macOS).
//!
//! The engine, UI, renderer and storage are fully cross-platform; this adapter provides a single
//! synthetic 1920×1080 monitor so the application can start and show the overlay. Native
//! multi-monitor enumeration, cursor polling and autostart for Linux (X11/Wayland) and macOS are
//! described in `docs/PLATFORM.md` as the next adapters behind the same [`DesktopPlatform`] API.

use crate::{DesktopPlatform, MonitorInfo, MouseButtons, PlatformError};
use desktop_kents_core::geometry::{Vec2, WorkArea};

/// Fallback adapter with one synthetic monitor and no cursor polling.
#[derive(Clone, Debug)]
pub struct FallbackPlatform {
    work_area: WorkArea,
    scale_factor: f64,
}

impl Default for FallbackPlatform {
    fn default() -> Self {
        Self {
            work_area: WorkArea::new(0.0, 0.0, 1920.0, 1080.0),
            scale_factor: 1.0,
        }
    }
}

impl FallbackPlatform {
    pub fn new() -> Self {
        Self::default()
    }
}

impl DesktopPlatform for FallbackPlatform {
    fn name(&self) -> &'static str {
        "fallback"
    }

    fn monitors(&self) -> Vec<MonitorInfo> {
        vec![MonitorInfo {
            name: "primary".to_string(),
            work_area: self.work_area,
            scale_factor: self.scale_factor,
            primary: true,
        }]
    }

    fn cursor_position(&self) -> Option<Vec2> {
        None
    }

    fn mouse_buttons(&self) -> MouseButtons {
        MouseButtons::default()
    }

    fn autostart_enabled(&self) -> Result<bool, PlatformError> {
        Ok(false)
    }

    fn set_autostart(&self, enabled: bool) -> Result<(), PlatformError> {
        if enabled {
            Err(PlatformError::Unsupported("autostart"))
        } else {
            Ok(())
        }
    }
}
