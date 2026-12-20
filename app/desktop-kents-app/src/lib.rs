//! # desktop-kents-app
//!
//! Desktop Kents — a desktop overlay hosting the virtual companion «Кент-алкаш».
//!
//! * [`runtime`] — platform-independent application state (boot, storage, settings, packs, input
//!   routing, autosave, shutdown);
//! * [`host`] — winit/wgpu host: transparent always-on-top overlay window, renderer, tray, frame
//!   loop;
//! * [`audio`] — optional WAV cue playback via `rodio`.

pub mod audio;
pub mod host;
pub mod runtime;
