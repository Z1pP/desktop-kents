//! Errors returned by platform adapters.

/// Errors produced by OS integration code (tray, autostart, overlay styling).
#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("operation is not supported on this platform: {0}")]
    Unsupported(&'static str),
    #[error("autostart registry error: {0}")]
    Autostart(String),
    #[error("overlay window error: {0}")]
    Overlay(String),
    #[error("tray icon error: {0}")]
    Tray(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
