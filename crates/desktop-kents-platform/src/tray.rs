//! System tray icon and context menu (14, 12): open settings, character manager, hide/show all,
//! pause/resume the simulation, exit.
//!
//! Built on `tray-icon` + `muda`. The tray icon must be created on the main thread while the
//! winit event loop is running (see `resumed` in the application). Events are delivered through
//! muda's global receiver and polled from the frame loop with [`Tray::poll`].

use crate::error::PlatformError;
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// Menu id: open the settings window on the main tab.
pub const MENU_OPEN_SETTINGS: &str = "desktop-kents:open-settings";
/// Menu id: open the character manager tab of the settings window.
pub const MENU_OPEN_CHARACTERS: &str = "desktop-kents:open-characters";
/// Menu id: hide all characters on the overlay / show them again.
pub const MENU_TOGGLE_HIDE: &str = "desktop-kents:toggle-hide";
/// Menu id: pause / resume the simulation.
pub const MENU_TOGGLE_PAUSE: &str = "desktop-kents:toggle-pause";
/// Menu id: save and exit the application.
pub const MENU_QUIT: &str = "desktop-kents:quit";

/// High-level tray actions handled by the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    OpenSettings,
    OpenCharacters,
    ToggleHideAll,
    TogglePause,
    Quit,
}

/// Dynamic labels of toggle entries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayState {
    /// All characters are currently hidden -> item reads "Показать всех".
    pub all_hidden: bool,
    /// Simulation is paused -> item reads "Продолжить".
    pub paused: bool,
}

/// Owns the tray icon and its menu items.
pub struct Tray {
    _icon: TrayIcon,
    _menu: Menu,
    item_hide: MenuItem,
    item_pause: MenuItem,
}

impl Tray {
    /// Creates the tray icon from raw RGBA pixels (non-premultiplied, `width * height * 4` bytes).
    pub fn new(rgba: Vec<u8>, width: u32, height: u32, tooltip: &str) -> Result<Self, PlatformError> {
        let icon = Icon::from_rgba(rgba, width, height)
            .map_err(|e| PlatformError::Tray(format!("invalid tray icon: {e}")))?;
        Self::with_icon(icon, tooltip)
    }

    /// Creates the tray icon from PNG bytes (the built-in Kent icon or a user-supplied image).
    pub fn from_png(png: &[u8], tooltip: &str) -> Result<Self, PlatformError> {
        let image = image::load_from_memory(png)
            .map_err(|e| PlatformError::Tray(format!("cannot decode tray icon PNG: {e}")))?
            .to_rgba8();
        let (w, h) = image.dimensions();
        Self::new(image.into_raw(), w, h, tooltip)
    }

    fn with_icon(icon: Icon, tooltip: &str) -> Result<Self, PlatformError> {
        let menu = Menu::new();
        let item_settings = MenuItem::with_id(MENU_OPEN_SETTINGS, "Открыть настройки", true, None);
        let item_characters = MenuItem::with_id(MENU_OPEN_CHARACTERS, "Менеджер персонажей", true, None);
        let sep1 = PredefinedMenuItem::separator();
        let item_hide = MenuItem::with_id(MENU_TOGGLE_HIDE, "Скрыть всех", true, None);
        let item_pause = MenuItem::with_id(MENU_TOGGLE_PAUSE, "Пауза", true, None);
        let sep2 = PredefinedMenuItem::separator();
        let item_quit = MenuItem::with_id(MENU_QUIT, "Выход", true, None);
        menu.append_items(&[
            &item_settings,
            &item_characters,
            &sep1,
            &item_hide,
            &item_pause,
            &sep2,
            &item_quit,
        ])
        .map_err(|e| PlatformError::Tray(format!("cannot build tray menu: {e}")))?;

        let tray = TrayIconBuilder::new()
            .with_tooltip(tooltip)
            .with_icon(icon)
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(true)
            .with_menu_on_right_click(true)
            .build()
            .map_err(|e| PlatformError::Tray(format!("cannot create tray icon: {e}")))?;

        Ok(Self {
            _icon: tray,
            _menu: menu,
            item_hide,
            item_pause,
        })
    }

    /// Drains pending menu events (non-blocking). Call once per frame from the main thread.
    pub fn poll(&self) -> Vec<TrayEvent> {
        let mut out = Vec::new();
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            let id = event.id.0.as_str();
            let mapped = match id {
                MENU_OPEN_SETTINGS => Some(TrayEvent::OpenSettings),
                MENU_OPEN_CHARACTERS => Some(TrayEvent::OpenCharacters),
                MENU_TOGGLE_HIDE => Some(TrayEvent::ToggleHideAll),
                MENU_TOGGLE_PAUSE => Some(TrayEvent::TogglePause),
                MENU_QUIT => Some(TrayEvent::Quit),
                _ => None,
            };
            if let Some(ev) = mapped {
                out.push(ev);
            }
        }
        out
    }

    /// Updates toggle labels to match the current application state.
    pub fn refresh(&self, state: TrayState) {
        let hide = if state.all_hidden { "Показать всех" } else { "Скрыть всех" };
        let pause = if state.paused { "Продолжить" } else { "Пауза" };
        self.item_hide.set_text(hide);
        self.item_pause.set_text(pause);
    }

    /// Shows the context menu programmatically (also opened by a click on the icon).
    pub fn show_menu(&self) {
        self._icon.show_menu();
    }
}
