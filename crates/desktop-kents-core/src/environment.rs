//! Environment Awareness: OS-independent models for window / application / user-activity
//! perception, the unified environment context, settings and events.
//!
//! Platform adapters fill [`EnvironmentSnapshot`] values from OS APIs; the engine normalizes
//! them, classifies applications and updates [`EnvironmentContext`]. No raw window titles or
//! keyboard input are ever persisted; only aggregated context history is saved.

use crate::state::CharacterState;
use bevy_ecs::prelude::{Component, Resource};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Process name of the overlay itself (excluded from environment analysis).
pub const OWN_PROCESS_NAME: &str = "desktop-kents-app.exe";

// ---------------------------------------------------------------------------------------------
// Application categories and classification rules
// ---------------------------------------------------------------------------------------------

/// Semantic category of an application. Extendable via user rules in settings.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ApplicationCategory {
    Development,
    Browser,
    Communication,
    Gaming,
    Media,
    Office,
    FileManager,
    Creative,
    Education,
    System,
    Unknown,
}

impl Default for ApplicationCategory {
    fn default() -> Self {
        ApplicationCategory::Unknown
    }
}

impl ApplicationCategory {
    pub const ALL: [ApplicationCategory; 11] = [
        ApplicationCategory::Development,
        ApplicationCategory::Browser,
        ApplicationCategory::Communication,
        ApplicationCategory::Gaming,
        ApplicationCategory::Media,
        ApplicationCategory::Office,
        ApplicationCategory::FileManager,
        ApplicationCategory::Creative,
        ApplicationCategory::Education,
        ApplicationCategory::System,
        ApplicationCategory::Unknown,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ApplicationCategory::Development => "development",
            ApplicationCategory::Browser => "browser",
            ApplicationCategory::Communication => "communication",
            ApplicationCategory::Gaming => "gaming",
            ApplicationCategory::Media => "media",
            ApplicationCategory::Office => "office",
            ApplicationCategory::FileManager => "file_manager",
            ApplicationCategory::Creative => "creative",
            ApplicationCategory::Education => "education",
            ApplicationCategory::System => "system",
            ApplicationCategory::Unknown => "unknown",
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            ApplicationCategory::Development => "Разработка",
            ApplicationCategory::Browser => "Браузер",
            ApplicationCategory::Communication => "Общение",
            ApplicationCategory::Gaming => "Игры",
            ApplicationCategory::Media => "Медиа",
            ApplicationCategory::Office => "Офис",
            ApplicationCategory::FileManager => "Файлы",
            ApplicationCategory::Creative => "Творчество",
            ApplicationCategory::Education => "Обучение",
            ApplicationCategory::System => "Система",
            ApplicationCategory::Unknown => "Неизвестно",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id || c.label_ru() == id)
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|c| *c == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// One built-in classification rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinApplicationRule {
    pub process_name: &'static str,
    pub category: ApplicationCategory,
}

/// Built-in process → category rules. User rules in [`EnvironmentSettings::applications`] take
/// priority over these. The table is data, not engine logic; new entries only extend this list.
pub const BUILTIN_APPLICATION_RULES: &[BuiltinApplicationRule] = &[
    // Development
    BuiltinApplicationRule { process_name: "code.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "code - insiders.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "cursor.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "pycharm64.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "pycharm.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "idea64.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "rider64.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "clion64.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "webstorm64.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "rustrover64.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "devenv.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "sublime_text.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "notepad++.exe", category: ApplicationCategory::Development },
    BuiltinApplicationRule { process_name: "rstudio.exe", category: ApplicationCategory::Development },
    // Browser
    BuiltinApplicationRule { process_name: "chrome.exe", category: ApplicationCategory::Browser },
    BuiltinApplicationRule { process_name: "firefox.exe", category: ApplicationCategory::Browser },
    BuiltinApplicationRule { process_name: "msedge.exe", category: ApplicationCategory::Browser },
    BuiltinApplicationRule { process_name: "brave.exe", category: ApplicationCategory::Browser },
    BuiltinApplicationRule { process_name: "opera.exe", category: ApplicationCategory::Browser },
    BuiltinApplicationRule { process_name: "vivaldi.exe", category: ApplicationCategory::Browser },
    BuiltinApplicationRule { process_name: "yandex.exe", category: ApplicationCategory::Browser },
    BuiltinApplicationRule { process_name: "chromium.exe", category: ApplicationCategory::Browser },
    // Communication
    BuiltinApplicationRule { process_name: "discord.exe", category: ApplicationCategory::Communication },
    BuiltinApplicationRule { process_name: "telegram.exe", category: ApplicationCategory::Communication },
    BuiltinApplicationRule { process_name: "whatsapp.exe", category: ApplicationCategory::Communication },
    BuiltinApplicationRule { process_name: "slack.exe", category: ApplicationCategory::Communication },
    BuiltinApplicationRule { process_name: "teams.exe", category: ApplicationCategory::Communication },
    BuiltinApplicationRule { process_name: "ms-teams.exe", category: ApplicationCategory::Communication },
    BuiltinApplicationRule { process_name: "zoom.exe", category: ApplicationCategory::Communication },
    BuiltinApplicationRule { process_name: "skype.exe", category: ApplicationCategory::Communication },
    BuiltinApplicationRule { process_name: "viber.exe", category: ApplicationCategory::Communication },
    BuiltinApplicationRule { process_name: "element.exe", category: ApplicationCategory::Communication },
    // Gaming
    BuiltinApplicationRule { process_name: "steam.exe", category: ApplicationCategory::Gaming },
    BuiltinApplicationRule { process_name: "epicgameslauncher.exe", category: ApplicationCategory::Gaming },
    BuiltinApplicationRule { process_name: "battle.net.exe", category: ApplicationCategory::Gaming },
    BuiltinApplicationRule { process_name: "riotclient.exe", category: ApplicationCategory::Gaming },
    BuiltinApplicationRule { process_name: "valorant.exe", category: ApplicationCategory::Gaming },
    BuiltinApplicationRule { process_name: "cs2.exe", category: ApplicationCategory::Gaming },
    BuiltinApplicationRule { process_name: "dota2.exe", category: ApplicationCategory::Gaming },
    BuiltinApplicationRule { process_name: "minecraft.exe", category: ApplicationCategory::Gaming },
    BuiltinApplicationRule { process_name: "gta5.exe", category: ApplicationCategory::Gaming },
    BuiltinApplicationRule { process_name: "amongus.exe", category: ApplicationCategory::Gaming },
    BuiltinApplicationRule { process_name: "osu!.exe", category: ApplicationCategory::Gaming },
    // Media
    BuiltinApplicationRule { process_name: "spotify.exe", category: ApplicationCategory::Media },
    BuiltinApplicationRule { process_name: "vlc.exe", category: ApplicationCategory::Media },
    BuiltinApplicationRule { process_name: "mpv.exe", category: ApplicationCategory::Media },
    BuiltinApplicationRule { process_name: "foobar2000.exe", category: ApplicationCategory::Media },
    BuiltinApplicationRule { process_name: "aimp.exe", category: ApplicationCategory::Media },
    BuiltinApplicationRule { process_name: "itunes.exe", category: ApplicationCategory::Media },
    BuiltinApplicationRule { process_name: "musicbee.exe", category: ApplicationCategory::Media },
    BuiltinApplicationRule { process_name: "obs64.exe", category: ApplicationCategory::Media },
    BuiltinApplicationRule { process_name: "potplayer.exe", category: ApplicationCategory::Media },
    BuiltinApplicationRule { process_name: "potplayer64.exe", category: ApplicationCategory::Media },
    BuiltinApplicationRule { process_name: "wmplayer.exe", category: ApplicationCategory::Media },
    // Office
    BuiltinApplicationRule { process_name: "winword.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "excel.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "powerpnt.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "outlook.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "onenote.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "mspub.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "visio.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "notepad.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "wordpad.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "wps.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "et.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "wpp.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "soffice.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "soffice.bin", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "notion.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "obsidian.exe", category: ApplicationCategory::Office },
    BuiltinApplicationRule { process_name: "evernote.exe", category: ApplicationCategory::Office },
    // File manager
    BuiltinApplicationRule { process_name: "explorer.exe", category: ApplicationCategory::FileManager },
    BuiltinApplicationRule { process_name: "totalcmd.exe", category: ApplicationCategory::FileManager },
    BuiltinApplicationRule { process_name: "totalcmd64.exe", category: ApplicationCategory::FileManager },
    BuiltinApplicationRule { process_name: "doublecmd.exe", category: ApplicationCategory::FileManager },
    BuiltinApplicationRule { process_name: "dopus.exe", category: ApplicationCategory::FileManager },
    // Creative
    BuiltinApplicationRule { process_name: "photoshop.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "illustrator.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "afterfx.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "adobe premiere pro.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "blender.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "gimp.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "gimp-2.10.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "krita.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "figma.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "inkscape.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "audacity.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "resolve.exe", category: ApplicationCategory::Creative },
    BuiltinApplicationRule { process_name: "lightroom.exe", category: ApplicationCategory::Creative },
    // Education
    BuiltinApplicationRule { process_name: "anki.exe", category: ApplicationCategory::Education },
    BuiltinApplicationRule { process_name: "matlab.exe", category: ApplicationCategory::Education },
    BuiltinApplicationRule { process_name: "duolingo.exe", category: ApplicationCategory::Education },
    // System tools
    BuiltinApplicationRule { process_name: "taskmgr.exe", category: ApplicationCategory::System },
    BuiltinApplicationRule { process_name: "regedit.exe", category: ApplicationCategory::System },
    BuiltinApplicationRule { process_name: "cmd.exe", category: ApplicationCategory::System },
    BuiltinApplicationRule { process_name: "powershell.exe", category: ApplicationCategory::System },
    BuiltinApplicationRule { process_name: "pwsh.exe", category: ApplicationCategory::System },
    BuiltinApplicationRule { process_name: "windowsterminal.exe", category: ApplicationCategory::System },
    BuiltinApplicationRule { process_name: "systemsettings.exe", category: ApplicationCategory::System },
    BuiltinApplicationRule { process_name: "control.exe", category: ApplicationCategory::System },
    BuiltinApplicationRule { process_name: "mmc.exe", category: ApplicationCategory::System },
    BuiltinApplicationRule { process_name: "perfmon.exe", category: ApplicationCategory::System },
    BuiltinApplicationRule { process_name: "resmon.exe", category: ApplicationCategory::System },
];

/// Normalizes a process name for comparison (`chrome.EXE` → `chrome`).
pub fn process_key(name: &str) -> String {
    let trimmed = name.trim().trim_matches('"');
    let base = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    base.strip_suffix(".exe").unwrap_or(&base).to_string()
}

/// True when two process identifiers refer to the same executable (case-insensitive, optional
/// `.exe`, optional path).
pub fn process_matches(a: &str, b: &str) -> bool {
    let ka = process_key(a);
    let kb = process_key(b);
    !ka.is_empty() && ka == kb
}

/// Built-in classification by process name (and optional path as a secondary hint).
pub fn builtin_category(process_name: &str, executable_path: Option<&str>) -> ApplicationCategory {
    let key = process_key(process_name);
    for rule in BUILTIN_APPLICATION_RULES {
        if process_key(rule.process_name) == key {
            return rule.category;
        }
    }
    if let Some(path) = executable_path {
        let path_key = process_key(path);
        for rule in BUILTIN_APPLICATION_RULES {
            if process_key(rule.process_name) == path_key {
                return rule.category;
            }
        }
        // Path heuristic for common launcher folders (e.g. JetBrains Toolbox installs).
        let lower = path.to_ascii_lowercase();
        if lower.contains("\\jetbrains\\") {
            return ApplicationCategory::Development;
        }
        if lower.contains("\\steamapps\\") || lower.contains("\\epic games\\") {
            return ApplicationCategory::Gaming;
        }
    }
    ApplicationCategory::Unknown
}

/// Friendly application name derived from the process (e.g. `code` → `Code`).
pub fn display_name_for_process(process_name: &str) -> String {
    let key = process_key(process_name);
    if key.is_empty() {
        return "Приложение".to_string();
    }
    let mut chars = key.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => key,
    }
}

// ---------------------------------------------------------------------------------------------
// Raw window / snapshot models
// ---------------------------------------------------------------------------------------------

/// Window rectangle in physical virtual-screen pixels (negative coordinates allowed on
/// multi-monitor desktops).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl WindowRect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height }
    }

    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.width.max(0))
    }

    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.height.max(0))
    }

    pub fn center(&self) -> (f32, f32) {
        (
            self.x as f32 + self.width.max(0) as f32 * 0.5,
            self.y as f32 + self.height.max(0) as f32 * 0.5,
        )
    }

    pub fn is_valid(&self) -> bool {
        self.width > 0 && self.height > 0
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x as f32
            && px < self.right() as f32
            && py >= self.y as f32
            && py < self.bottom() as f32
    }

    pub fn intersects(&self, other: &WindowRect) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    /// Clamps the rectangle to `bounds` (returns `None` when there is no overlap).
    pub fn clamp_to(&self, bounds: &WindowRect) -> Option<WindowRect> {
        let x0 = self.x.max(bounds.x);
        let y0 = self.y.max(bounds.y);
        let x1 = self.right().min(bounds.right());
        let y1 = self.bottom().min(bounds.bottom());
        if x1 > x0 && y1 > y0 {
            Some(WindowRect::new(x0, y0, x1 - x0, y1 - y0))
        } else {
            None
        }
    }
}

/// One top-level window as reported by the platform adapter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowInfo {
    /// Native window handle as an integer (HWND on Windows).
    pub hwnd: u64,
    pub pid: u32,
    pub process_name: String,
    pub display_name: String,
    #[serde(default)]
    pub executable_path: Option<String>,
    pub title: String,
    pub rect: WindowRect,
    pub visible: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    pub active: bool,
    /// Hidden/helper/system window flagged by the platform adapter.
    pub system_window: bool,
}

impl Default for WindowInfo {
    fn default() -> Self {
        Self {
            hwnd: 0,
            pid: 0,
            process_name: String::new(),
            display_name: String::new(),
            executable_path: None,
            title: String::new(),
            rect: WindowRect::default(),
            visible: true,
            minimized: false,
            maximized: false,
            fullscreen: false,
            active: false,
            system_window: false,
        }
    }
}

/// Process-wide shell/helper processes that never carry useful user context.
pub const SHELL_PROCESSES: &[&str] = &[
    "searchhost.exe",
    "searchapp.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "applicationframehost.exe",
    "lockapp.exe",
    "dwm.exe",
];

/// True when a window should never participate in analysis (hidden, system/helper/own).
/// Minimized windows stay analyzable as open applications (they are never active/foreground).
pub fn window_is_analyzable(window: &WindowInfo) -> bool {
    if !window.visible || window.system_window {
        return false;
    }
    let key = process_key(&window.process_name);
    if key.is_empty() || process_matches(&window.process_name, OWN_PROCESS_NAME) {
        return false;
    }
    if SHELL_PROCESSES.iter().any(|p| process_key(p) == key) {
        return false;
    }
    window.rect.is_valid()
}

/// Raw snapshot produced by a platform adapter (never stored in saves).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvironmentSnapshot {
    /// False when the platform cannot observe the environment (non-Windows fallback, error).
    pub available: bool,
    pub captured_at_ms: u64,
    pub windows: Vec<WindowInfo>,
    /// HWND of the foreground window, if any.
    pub foreground_hwnd: Option<u64>,
    /// Seconds since the last user input (GetLastInputInfo on Windows).
    pub idle_seconds: f32,
}

impl EnvironmentSnapshot {
    /// Builds a snapshot from a raw window list by marking the foreground window active.
    pub fn from_windows(
        windows: Vec<WindowInfo>,
        foreground_hwnd: Option<u64>,
        idle_seconds: f32,
        captured_at_ms: u64,
    ) -> Self {
        let mut snapshot = Self {
            available: true,
            captured_at_ms,
            windows,
            foreground_hwnd,
            idle_seconds: if idle_seconds.is_finite() {
                idle_seconds.max(0.0)
            } else {
                0.0
            },
        };
        snapshot.mark_active();
        snapshot
    }

    pub fn mark_active(&mut self) {
        if let Some(fg) = self.foreground_hwnd {
            if fg != 0 {
                for w in &mut self.windows {
                    w.active = w.hwnd == fg;
                }
            }
        }
    }

    pub fn active_window(&self) -> Option<&WindowInfo> {
        if let Some(fg) = self.foreground_hwnd {
            if fg != 0 {
                if let Some(w) = self.windows.iter().find(|w| w.hwnd == fg) {
                    return Some(w);
                }
            }
        }
        self.windows.iter().find(|w| w.active)
    }
}

// ---------------------------------------------------------------------------------------------
// Application & user activity models
// ---------------------------------------------------------------------------------------------

/// Application-level aggregated view (multiple windows of one process collapse into one app).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApplicationInfo {
    pub process_name: String,
    pub display_name: String,
    pub category: ApplicationCategory,
    pub window_count: u32,
    pub active: bool,
    pub fullscreen: bool,
    /// True when the category came from a user classification rule.
    pub category_overridden: bool,
}

impl ApplicationInfo {
    pub fn thread_label(&self) -> String {
        format!("{} [{}]", self.display_name, self.category.label_ru())
    }
}

/// User activity state derived from system idle time with configurable thresholds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserActivity {
    Active,
    Idle,
    Away,
    Unknown,
}

impl Default for UserActivity {
    fn default() -> Self {
        UserActivity::Unknown
    }
}

impl UserActivity {
    pub const ALL: [UserActivity; 4] = [
        UserActivity::Active,
        UserActivity::Idle,
        UserActivity::Away,
        UserActivity::Unknown,
    ];

    pub fn label_ru(self) -> &'static str {
        match self {
            UserActivity::Active => "Активен",
            UserActivity::Idle => "Бездействует",
            UserActivity::Away => "Отсутствует",
            UserActivity::Unknown => "Неизвестно",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            UserActivity::Active => "active",
            UserActivity::Idle => "idle",
            UserActivity::Away => "away",
            UserActivity::Unknown => "unknown",
        }
    }
}

/// Higher-level context recognized by the analyzer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentContextKind {
    #[default]
    Unknown,
    Disabled,
    Development,
    Gaming,
    Communication,
    Media,
    Office,
    Creative,
    Education,
    Browsing,
    SystemTools,
    FrequentSwitching,
    LongSession,
    Idle,
    Away,
}

impl EnvironmentContextKind {
    pub const ALL: [EnvironmentContextKind; 15] = [
        EnvironmentContextKind::Unknown,
        EnvironmentContextKind::Disabled,
        EnvironmentContextKind::Development,
        EnvironmentContextKind::Gaming,
        EnvironmentContextKind::Communication,
        EnvironmentContextKind::Media,
        EnvironmentContextKind::Office,
        EnvironmentContextKind::Creative,
        EnvironmentContextKind::Education,
        EnvironmentContextKind::Browsing,
        EnvironmentContextKind::SystemTools,
        EnvironmentContextKind::FrequentSwitching,
        EnvironmentContextKind::LongSession,
        EnvironmentContextKind::Idle,
        EnvironmentContextKind::Away,
    ];

    pub fn id(self) -> &'static str {
        match self {
            EnvironmentContextKind::Unknown => "unknown",
            EnvironmentContextKind::Disabled => "disabled",
            EnvironmentContextKind::Development => "development",
            EnvironmentContextKind::Gaming => "gaming",
            EnvironmentContextKind::Communication => "communication",
            EnvironmentContextKind::Media => "media",
            EnvironmentContextKind::Office => "office",
            EnvironmentContextKind::Creative => "creative",
            EnvironmentContextKind::Education => "education",
            EnvironmentContextKind::Browsing => "browsing",
            EnvironmentContextKind::SystemTools => "system_tools",
            EnvironmentContextKind::FrequentSwitching => "frequent_switching",
            EnvironmentContextKind::LongSession => "long_session",
            EnvironmentContextKind::Idle => "idle",
            EnvironmentContextKind::Away => "away",
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            EnvironmentContextKind::Unknown => "Неизвестно",
            EnvironmentContextKind::Disabled => "Наблюдение выключено",
            EnvironmentContextKind::Development => "Разработка",
            EnvironmentContextKind::Gaming => "Игры",
            EnvironmentContextKind::Communication => "Общение",
            EnvironmentContextKind::Media => "Медиа",
            EnvironmentContextKind::Office => "Работа с документами",
            EnvironmentContextKind::Creative => "Творчество",
            EnvironmentContextKind::Education => "Обучение",
            EnvironmentContextKind::Browsing => "Веб-сёрфинг",
            EnvironmentContextKind::SystemTools => "Системные инструменты",
            EnvironmentContextKind::FrequentSwitching => "Частые переключения",
            EnvironmentContextKind::LongSession => "Долгая работа",
            EnvironmentContextKind::Idle => "Пользователь бездействует",
            EnvironmentContextKind::Away => "Пользователь отошёл",
        }
    }

    /// Base context corresponding to an application category (before long/multi-app overrides).
    pub fn from_category(category: ApplicationCategory) -> Self {
        match category {
            ApplicationCategory::Development => EnvironmentContextKind::Development,
            ApplicationCategory::Browser => EnvironmentContextKind::Browsing,
            ApplicationCategory::Communication => EnvironmentContextKind::Communication,
            ApplicationCategory::Gaming => EnvironmentContextKind::Gaming,
            ApplicationCategory::Media => EnvironmentContextKind::Media,
            ApplicationCategory::Office => EnvironmentContextKind::Office,
            ApplicationCategory::FileManager => EnvironmentContextKind::Office,
            ApplicationCategory::Creative => EnvironmentContextKind::Creative,
            ApplicationCategory::Education => EnvironmentContextKind::Education,
            ApplicationCategory::System => EnvironmentContextKind::SystemTools,
            ApplicationCategory::Unknown => EnvironmentContextKind::Unknown,
        }
    }

    /// Context phrases category (`env_*`) used for contextual dialogue.
    pub fn phrase_category(self) -> Option<&'static str> {
        Some(match self {
            EnvironmentContextKind::Development => "env_development",
            EnvironmentContextKind::Gaming => "env_gaming",
            EnvironmentContextKind::Communication => "env_communication",
            EnvironmentContextKind::Media => "env_media",
            EnvironmentContextKind::Office => "env_office",
            EnvironmentContextKind::Creative => "env_creative",
            EnvironmentContextKind::Education => "env_education",
            EnvironmentContextKind::Browsing => "env_browsing",
            EnvironmentContextKind::SystemTools => "env_system",
            EnvironmentContextKind::FrequentSwitching => "env_switch",
            EnvironmentContextKind::LongSession => "env_long_work",
            EnvironmentContextKind::Idle => "env_idle",
            EnvironmentContextKind::Away => "env_away",
            EnvironmentContextKind::Unknown | EnvironmentContextKind::Disabled => "env_generic",
        })
    }

    /// Context key used in character profile `context_modifiers` (stable snake id).
    pub fn profile_key(self) -> &'static str {
        self.id()
    }
}

/// Aggregated current environment state shared with the ECS/UI. Contains no window titles or
/// keyboard input; suitable for logging and (optionally) derived stats.
#[derive(Resource, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvironmentContext {
    /// True when tracking is enabled, not in privacy mode and a valid snapshot was processed.
    pub enabled: bool,
    /// True while Privacy Mode is active (no collection).
    pub privacy_mode: bool,
    pub active_application: Option<ApplicationInfo>,
    pub open_applications: Vec<ApplicationInfo>,
    pub user_activity: UserActivity,
    pub context_kind: EnvironmentContextKind,
    pub idle_duration_seconds: u64,
    pub active_application_duration_seconds: u64,
    pub recent_application_switches: u32,
    pub fullscreen_active: bool,
    /// Active window geometry (physical virtual-screen pixels) used by Window Interaction.
    pub active_window_hwnd: Option<u64>,
    pub active_window_rect: Option<WindowRect>,
    /// True when reactions are currently suppressed (fullscreen protection or disabled).
    pub reactions_suppressed: bool,
    pub captured_at_ms: u64,
}

impl Default for EnvironmentContext {
    fn default() -> Self {
        Self {
            enabled: false,
            privacy_mode: false,
            active_application: None,
            open_applications: Vec::new(),
            user_activity: UserActivity::Unknown,
            context_kind: EnvironmentContextKind::Unknown,
            idle_duration_seconds: 0,
            active_application_duration_seconds: 0,
            recent_application_switches: 0,
            fullscreen_active: false,
            active_window_hwnd: None,
            active_window_rect: None,
            reactions_suppressed: false,
            captured_at_ms: 0,
        }
    }
}

impl EnvironmentContext {
    /// True when environment reactions (dialogue, behavior modifiers, window interaction) may
    /// run right now.
    pub fn reactions_allowed(&self, settings: &EnvironmentSettings) -> bool {
        self.enabled
            && !self.privacy_mode
            && settings.enabled
            && !settings.privacy_mode
            && !self.reactions_suppressed
    }

    pub fn active_category(&self) -> Option<ApplicationCategory> {
        self.active_application.as_ref().map(|a| a.category)
    }
}

// ---------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------

/// Frequency of contextual environment remarks (in addition to the on/off toggle).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentDialogueFrequency {
    Off,
    Rare,
    #[default]
    Normal,
    Often,
}

impl EnvironmentDialogueFrequency {
    pub const ALL: [Self; 4] = [Self::Off, Self::Rare, Self::Normal, Self::Often];

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Off => "Выкл",
            Self::Rare => "Редко",
            Self::Normal => "Обычно",
            Self::Often => "Часто",
        }
    }

    /// (cooldown seconds, max remarks per sliding hour, chance multiplier).
    pub fn tuning(self) -> (f32, u32, f32) {
        match self {
            Self::Off => (f32::INFINITY, 0, 0.0),
            Self::Rare => (240.0, 3, 0.65),
            Self::Normal => (110.0, 6, 1.0),
            Self::Often => (60.0, 10, 1.35),
        }
    }
}

/// User rule for one application (classification override, ignore list, interaction permission).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApplicationRule {
    pub process_name: String,
    /// Optional user-provided friendly name.
    pub display_name: Option<String>,
    /// User classification override; `None` = use built-in table.
    pub category: Option<ApplicationCategory>,
    /// Completely excluded from analysis, events, history and remarks.
    pub ignored: bool,
    /// Whether visual window interaction (perching) with this app is allowed.
    pub allow_interaction: bool,
}

impl Default for ApplicationRule {
    fn default() -> Self {
        Self {
            process_name: String::new(),
            display_name: None,
            category: None,
            ignored: false,
            allow_interaction: true,
        }
    }
}

/// Environment Awareness settings (persisted inside [`crate::settings::GameSettings`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvironmentSettings {
    /// Master switch.
    pub enabled: bool,
    /// Privacy Mode: stops all new collection/analysis without deleting settings or history.
    pub privacy_mode: bool,
    pub track_active_window: bool,
    pub track_open_applications: bool,
    pub track_user_activity: bool,
    pub context_dialogue: bool,
    pub dialogue_frequency: EnvironmentDialogueFrequency,
    pub window_interaction: bool,
    pub fullscreen_protection: bool,
    /// Reserved, disabled by default; no OCR implementation runs in the base version.
    pub ocr_enabled: bool,
    /// Reserved, disabled by default; no screen capture/CV runs in the base version.
    pub computer_vision_enabled: bool,
    /// Enabled application categories (missing entries default to true after sanitisation).
    pub category_enabled: BTreeMap<ApplicationCategory, bool>,
    /// User rules/overrides (classification, ignore list, interaction permission).
    pub applications: Vec<ApplicationRule>,
    /// Platform poll interval (not per-frame).
    pub update_interval_ms: u32,
    /// Idle threshold in seconds (`idle_seconds >= idle_threshold_secs` → Idle).
    pub idle_threshold_secs: u32,
    /// Away threshold in seconds (`idle_seconds >= away_threshold_secs` → Away).
    pub away_threshold_secs: u32,
    /// Hysteresis band around thresholds in seconds.
    pub activity_hysteresis_secs: u32,
    /// Number of application switches within `frequent_switch_window_secs` that marks
    /// `FrequentSwitching`.
    pub frequent_switch_threshold: u32,
    pub frequent_switch_window_secs: u32,
    /// Continuous active-application duration that marks `LongSession`.
    pub long_activity_threshold_minutes: u32,
    /// Delay before a contextual remark is spoken (lets the context settle; cancelled if context
    /// changes first).
    pub dialogue_delay_secs: f32,
    /// Minimum interval between environment mood/memory observations per character.
    pub reaction_cooldown_secs: f32,
    /// How long a window pose lasts (seconds).
    pub window_interaction_duration_secs: [f32; 2],
    /// Events below this significance are not logged/observed.
    pub min_significance: f32,
}

impl Default for EnvironmentSettings {
    fn default() -> Self {
        let mut category_enabled = BTreeMap::new();
        for c in ApplicationCategory::ALL {
            category_enabled.insert(c, true);
        }
        Self {
            enabled: true,
            privacy_mode: false,
            track_active_window: true,
            track_open_applications: true,
            track_user_activity: true,
            context_dialogue: true,
            dialogue_frequency: EnvironmentDialogueFrequency::Normal,
            window_interaction: true,
            fullscreen_protection: true,
            ocr_enabled: false,
            computer_vision_enabled: false,
            category_enabled,
            applications: Vec::new(),
            update_interval_ms: 1000,
            idle_threshold_secs: 120,
            away_threshold_secs: 600,
            activity_hysteresis_secs: 10,
            frequent_switch_threshold: 6,
            frequent_switch_window_secs: 300,
            long_activity_threshold_minutes: 90,
            dialogue_delay_secs: 1.6,
            reaction_cooldown_secs: 45.0,
            window_interaction_duration_secs: [14.0, 26.0],
            min_significance: 15.0,
        }
    }
}

impl EnvironmentSettings {
    pub fn sanitized(mut self) -> Self {
        let defaults = Self::default();
        self.update_interval_ms = self.update_interval_ms.clamp(250, 10_000);
        self.idle_threshold_secs = self.idle_threshold_secs.clamp(10, 3600);
        self.away_threshold_secs = self
            .away_threshold_secs
            .clamp(self.idle_threshold_secs.saturating_add(10), 14_400);
        self.activity_hysteresis_secs = self
            .activity_hysteresis_secs
            .min(self.idle_threshold_secs.saturating_sub(1).max(0));
        self.frequent_switch_threshold = self.frequent_switch_threshold.clamp(2, 200);
        self.frequent_switch_window_secs = self.frequent_switch_window_secs.clamp(30, 3600);
        self.long_activity_threshold_minutes = self.long_activity_threshold_minutes.clamp(1, 1440);
        self.dialogue_delay_secs = if self.dialogue_delay_secs.is_finite() {
            self.dialogue_delay_secs.clamp(0.0, 20.0)
        } else {
            defaults.dialogue_delay_secs
        };
        self.reaction_cooldown_secs = if self.reaction_cooldown_secs.is_finite() {
            self.reaction_cooldown_secs.clamp(0.0, 3600.0)
        } else {
            defaults.reaction_cooldown_secs
        };
        for v in &mut self.window_interaction_duration_secs {
            if !v.is_finite() {
                *v = 14.0;
            }
            *v = v.clamp(2.0, 120.0);
        }
        if self.window_interaction_duration_secs[0] > self.window_interaction_duration_secs[1] {
            self.window_interaction_duration_secs.swap(0, 1);
        }
        self.min_significance = if self.min_significance.is_finite() {
            self.min_significance.clamp(0.0, 100.0)
        } else {
            defaults.min_significance
        };
        // Always keep all 11 category keys (missing/removed keys default to enabled).
        let existing = std::mem::take(&mut self.category_enabled);
        for c in ApplicationCategory::ALL {
            let enabled = existing.get(&c).copied().unwrap_or(true);
            self.category_enabled.insert(c, enabled);
        }
        // Normalise user rules: non-empty process, case-normalized names, unique by process
        // (last rule wins with ignored/allow flags merged from earlier duplicates).
        let mut normalized: Vec<ApplicationRule> = Vec::new();
        for mut rule in self.applications {
            let name = rule.process_name.trim().to_string();
            if name.is_empty() {
                continue;
            }
            rule.process_name = name;
            if rule.display_name.as_deref().is_some_and(|d| d.trim().is_empty()) {
                rule.display_name = None;
            }
            if let Some(existing) = normalized
                .iter_mut()
                .find(|r| process_matches(&r.process_name, &rule.process_name))
            {
                existing.process_name = rule.process_name;
                existing.display_name = rule.display_name;
                existing.category = rule.category;
                existing.ignored = rule.ignored;
                existing.allow_interaction = rule.allow_interaction;
            } else {
                normalized.push(rule);
            }
        }
        self.applications = normalized;
        self
    }

    /// User rule for a process, if any.
    pub fn rule_for(&self, process_name: &str) -> Option<&ApplicationRule> {
        self.applications
            .iter()
            .find(|r| process_matches(&r.process_name, process_name))
    }

    pub fn is_ignored(&self, process_name: &str) -> bool {
        self.rule_for(process_name).is_some_and(|r| r.ignored)
    }

    pub fn is_category_enabled(&self, category: ApplicationCategory) -> bool {
        self.category_enabled.get(&category).copied().unwrap_or(true)
    }

    pub fn interaction_allowed(&self, process_name: &str) -> bool {
        self.rule_for(process_name)
            .map(|r| r.allow_interaction && !r.ignored)
            .unwrap_or(true)
    }

    /// Effective category of a process including user overrides and category switches.
    pub fn classify(&self, process_name: &str, executable_path: Option<&str>) -> ApplicationCategory {
        if let Some(rule) = self.rule_for(process_name) {
            if let Some(c) = rule.category {
                return c;
            }
        }
        builtin_category(process_name, executable_path)
    }

    /// True when the process should be excluded from analysis entirely (ignored rule, system
    /// shell helper, own process or a disabled category).
    pub fn is_excluded(&self, process_name: &str, executable_path: Option<&str>) -> bool {
        if process_name.trim().is_empty() {
            return true;
        }
        if process_matches(process_name, OWN_PROCESS_NAME) {
            return true;
        }
        if self.is_ignored(process_name) {
            return true;
        }
        if SHELL_PROCESSES
            .iter()
            .any(|p| process_matches(p, process_name))
        {
            return true;
        }
        let category = self.classify(process_name, executable_path);
        !self.is_category_enabled(category)
    }

    pub fn set_category_enabled(&mut self, category: ApplicationCategory, enabled: bool) {
        self.category_enabled.insert(category, enabled);
    }

    /// Adds/toggles the ignore flag for a process. Returns the new ignore state.
    pub fn toggle_ignored(&mut self, process_name: &str) -> bool {
        let process_name = process_name.trim();
        if process_name.is_empty() {
            return false;
        }
        if let Some(rule) = self
            .applications
            .iter_mut()
            .find(|r| process_matches(&r.process_name, process_name))
        {
            rule.ignored = !rule.ignored;
            // Ignoring implies no interaction; un-ignoring restores interaction permission.
            rule.allow_interaction = !rule.ignored;
            rule.ignored
        } else {
            self.applications.push(ApplicationRule {
                process_name: process_name.to_string(),
                display_name: None,
                category: None,
                ignored: true,
                allow_interaction: false,
            });
            true
        }
    }

    /// Cycles the category override: None → Development → … → Unknown → None.
    pub fn cycle_category_override(&mut self, process_name: &str) {
        let process_name = process_name.trim();
        if process_name.is_empty() {
            return;
        }
        if let Some(rule) = self
            .applications
            .iter_mut()
            .find(|r| process_matches(&r.process_name, process_name))
        {
            rule.category = match rule.category {
                None => Some(ApplicationCategory::Development),
                Some(c) => {
                    let next = c.next();
                    if next == ApplicationCategory::Development {
                        None
                    } else {
                        Some(next)
                    }
                }
            };
        } else {
            self.applications.push(ApplicationRule {
                process_name: process_name.to_string(),
                display_name: None,
                category: Some(ApplicationCategory::Development),
                ignored: false,
                allow_interaction: true,
            });
        }
    }

    /// Toggles whether visual window interaction is allowed for a process.
    pub fn toggle_interaction_allowed(&mut self, process_name: &str) -> bool {
        let process_name = process_name.trim();
        if process_name.is_empty() {
            return false;
        }
        if let Some(rule) = self
            .applications
            .iter_mut()
            .find(|r| process_matches(&r.process_name, process_name))
        {
            rule.allow_interaction = !rule.allow_interaction && !rule.ignored;
            rule.allow_interaction
        } else {
            self.applications.push(ApplicationRule {
                process_name: process_name.to_string(),
                display_name: None,
                category: None,
                ignored: false,
                allow_interaction: false,
            });
            false
        }
    }

    /// Sets an explicit category override (used by tests and external integrations).
    pub fn set_category_override(&mut self, process_name: &str, category: Option<ApplicationCategory>) {
        let process_name = process_name.trim();
        if process_name.is_empty() {
            return;
        }
        if let Some(rule) = self
            .applications
            .iter_mut()
            .find(|r| process_matches(&r.process_name, process_name))
        {
            rule.category = category;
        } else if category.is_some() {
            self.applications.push(ApplicationRule {
                process_name: process_name.to_string(),
                display_name: None,
                category,
                ignored: false,
                allow_interaction: true,
            });
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Character profile (data-driven reactions)
// ---------------------------------------------------------------------------------------------

/// Character-specific Environment Awareness preferences (section `environment` in
/// `character.json`). The engine never hard-codes app names: interests and per-context behavior
/// modifiers are read from the pack.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CharacterEnvironmentProfile {
    /// Interest per application category (multiplies comment chance and behavior modifier strength).
    pub category_interest: BTreeMap<ApplicationCategory, f32>,
    /// Soft multiplicative preferences per recognized context and FSM state.
    pub context_modifiers: BTreeMap<EnvironmentContextKind, BTreeMap<CharacterState, f32>>,
    /// Additional comment probability multiplier.
    pub comment_chance_multiplier: f32,
    /// Interest in window interaction (perching/observing).
    pub window_interaction_interest: f32,
    /// Animation clips used for visual window poses (existing clips by default).
    pub window_animations: BTreeMap<String, String>,
}

impl Default for CharacterEnvironmentProfile {
    fn default() -> Self {
        let mut category_interest = BTreeMap::new();
        for (cat, value) in [
            (ApplicationCategory::Development, 1.20),
            (ApplicationCategory::Browser, 1.00),
            (ApplicationCategory::Communication, 1.10),
            (ApplicationCategory::Gaming, 1.35),
            (ApplicationCategory::Media, 1.10),
            (ApplicationCategory::Office, 1.00),
            (ApplicationCategory::FileManager, 0.75),
            (ApplicationCategory::Creative, 1.15),
            (ApplicationCategory::Education, 1.05),
            (ApplicationCategory::System, 0.70),
            (ApplicationCategory::Unknown, 0.85),
        ] {
            category_interest.insert(cat, value);
        }
        let mut context_modifiers = BTreeMap::new();
        let mut add = |kind: EnvironmentContextKind, pairs: &[(CharacterState, f32)]| {
            let mut map = BTreeMap::new();
            for (state, factor) in pairs {
                map.insert(*state, *factor);
            }
            context_modifiers.insert(kind, map);
        };
        add(EnvironmentContextKind::Development, &[(CharacterState::Working, 1.18)]);
        add(
            EnvironmentContextKind::Gaming,
            &[(CharacterState::Playing, 1.16), (CharacterState::Walking, 1.08)],
        );
        add(
            EnvironmentContextKind::Communication,
            &[(CharacterState::Begging, 1.08), (CharacterState::Playing, 1.08)],
        );
        add(
            EnvironmentContextKind::Media,
            &[(CharacterState::Resting, 1.12), (CharacterState::Playing, 1.05)],
        );
        add(EnvironmentContextKind::Office, &[(CharacterState::Working, 1.12)]);
        add(
            EnvironmentContextKind::Creative,
            &[(CharacterState::Working, 1.14), (CharacterState::Playing, 1.06)],
        );
        add(
            EnvironmentContextKind::Education,
            &[(CharacterState::Working, 1.10)],
        );
        add(
            EnvironmentContextKind::Browsing,
            &[(CharacterState::Walking, 1.05), (CharacterState::Resting, 1.03)],
        );
        add(
            EnvironmentContextKind::SystemTools,
            &[(CharacterState::Working, 1.08)],
        );
        add(
            EnvironmentContextKind::FrequentSwitching,
            &[(CharacterState::Walking, 1.12), (CharacterState::Playing, 1.08)],
        );
        add(
            EnvironmentContextKind::LongSession,
            &[
                (CharacterState::Resting, 1.08),
                (CharacterState::Begging, 1.05),
                (CharacterState::Working, 0.96),
            ],
        );
        add(
            EnvironmentContextKind::Idle,
            &[
                (CharacterState::Sleeping, 1.15),
                (CharacterState::Resting, 1.10),
                (CharacterState::Working, 0.95),
            ],
        );
        add(
            EnvironmentContextKind::Away,
            &[
                (CharacterState::Playing, 1.15),
                (CharacterState::Walking, 1.12),
                (CharacterState::Sleeping, 1.05),
            ],
        );
        let window_animations = BTreeMap::from([
            ("sit".to_string(), "sit".to_string()),
            ("lie".to_string(), "lying".to_string()),
            ("peek".to_string(), "interacting".to_string()),
            ("observe".to_string(), "idle".to_string()),
        ]);
        Self {
            category_interest,
            context_modifiers,
            comment_chance_multiplier: 1.0,
            window_interaction_interest: 1.0,
            window_animations,
        }
    }
}

impl CharacterEnvironmentProfile {
    pub fn interest_for(&self, category: ApplicationCategory) -> f32 {
        self.category_interest
            .get(&category)
            .copied()
            .filter(|v| v.is_finite())
            .unwrap_or(1.0)
            .clamp(0.0, 4.0)
    }

    /// Modifier for an FSM state in the given context, attenuated by category interest.
    pub fn state_modifier(
        &self,
        kind: EnvironmentContextKind,
        category: Option<ApplicationCategory>,
        state: CharacterState,
    ) -> f32 {
        let Some(map) = self.context_modifiers.get(&kind) else {
            return 1.0;
        };
        let Some(raw) = map.get(&state).copied().filter(|v| v.is_finite()) else {
            return 1.0;
        };
        let strength = category
            .map(|c| self.interest_for(c))
            .unwrap_or(1.0)
            .clamp(0.5, 1.5);
        let adjusted = 1.0 + (raw.clamp(0.4, 2.0) - 1.0) * strength;
        adjusted.clamp(0.75, 1.35)
    }

    pub fn window_animation(&self, key: &str, fallback: &'static str) -> String {
        self.window_animations
            .get(key)
            .filter(|v| !v.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| fallback.to_string())
    }
}

// ---------------------------------------------------------------------------------------------
// Environment events
// ---------------------------------------------------------------------------------------------

/// Normalized environment changes produced by the analyzer and emitted into the ECS event log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum EnvironmentEvent {
    ApplicationOpened {
        process_name: String,
        display_name: String,
        category: ApplicationCategory,
    },
    ApplicationClosed {
        process_name: String,
        display_name: String,
    },
    ForegroundChanged {
        from_process: Option<String>,
        process_name: String,
        display_name: String,
        category: ApplicationCategory,
    },
    ApplicationCategoryChanged {
        process_name: String,
        category: ApplicationCategory,
    },
    UserBecameIdle,
    UserBecameActive,
    UserBecameAway,
    FullscreenStarted {
        process_name: String,
        display_name: String,
    },
    FullscreenEnded {
        process_name: String,
    },
    ContextChanged {
        from: EnvironmentContextKind,
        to: EnvironmentContextKind,
    },
}

impl EnvironmentEvent {
    pub fn kind(&self) -> &'static str {
        match self {
            EnvironmentEvent::ApplicationOpened { .. } => "environment_application_opened",
            EnvironmentEvent::ApplicationClosed { .. } => "environment_application_closed",
            EnvironmentEvent::ForegroundChanged { .. } => "environment_foreground_changed",
            EnvironmentEvent::ApplicationCategoryChanged { .. } => {
                "environment_application_category_changed"
            }
            EnvironmentEvent::UserBecameIdle => "environment_user_idle",
            EnvironmentEvent::UserBecameActive => "environment_user_active",
            EnvironmentEvent::UserBecameAway => "environment_user_away",
            EnvironmentEvent::FullscreenStarted { .. } => "environment_fullscreen_started",
            EnvironmentEvent::FullscreenEnded { .. } => "environment_fullscreen_ended",
            EnvironmentEvent::ContextChanged { .. } => "environment_context_changed",
        }
    }

    pub fn message_ru(&self) -> String {
        match self {
            EnvironmentEvent::ApplicationOpened {
                display_name,
                category,
                ..
            } => format!(
                "Открыто приложение: {display_name} ({})",
                category.label_ru()
            ),
            EnvironmentEvent::ApplicationClosed { display_name, .. } => {
                format!("Закрыто приложение: {display_name}")
            }
            EnvironmentEvent::ForegroundChanged {
                display_name,
                category,
                ..
            } => format!(
                "Активное приложение: {display_name} ({})",
                category.label_ru()
            ),
            EnvironmentEvent::ApplicationCategoryChanged {
                process_name,
                category,
            } => format!(
                "Категория приложения {process_name}: {}",
                category.label_ru()
            ),
            EnvironmentEvent::UserBecameIdle => "Пользователь бездействует".to_string(),
            EnvironmentEvent::UserBecameActive => "Пользователь снова активен".to_string(),
            EnvironmentEvent::UserBecameAway => "Пользователь отошёл от компьютера".to_string(),
            EnvironmentEvent::FullscreenStarted { display_name, .. } => {
                format!("Полноэкранный режим: {display_name}")
            }
            EnvironmentEvent::FullscreenEnded { process_name } => {
                format!("Полноэкранный режим завершён ({process_name})")
            }
            EnvironmentEvent::ContextChanged { from, to } => {
                format!(
                    "Контекст окружения: {} → {}",
                    from.label_ru(),
                    to.label_ru()
                )
            }
        }
    }

    pub fn to_json_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

/// Event with timestamp and significance as stored in the engine history.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvironmentEventRecord {
    pub timestamp_ms: u64,
    pub significance: f32,
    pub event: EnvironmentEvent,
}

/// Aggregated environment history persisted in snapshots (no window titles, no raw window
/// transitions, no screen content).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvironmentAggregate {
    /// Total active time per application category (seconds).
    pub category_seconds: BTreeMap<ApplicationCategory, u64>,
    /// Number of times a category became the dominant active context.
    pub category_sessions: BTreeMap<ApplicationCategory, u32>,
    /// Number of recognized context visits.
    pub context_visits: BTreeMap<EnvironmentContextKind, u32>,
    pub total_switches: u64,
    pub total_events: u64,
    pub returned_from_away: u32,
    pub comments_spoken: u32,
    pub window_interactions: u32,
}

impl Default for EnvironmentAggregate {
    fn default() -> Self {
        Self {
            category_seconds: BTreeMap::new(),
            category_sessions: BTreeMap::new(),
            context_visits: BTreeMap::new(),
            total_switches: 0,
            total_events: 0,
            returned_from_away: 0,
            comments_spoken: 0,
            window_interactions: 0,
        }
    }
}

impl EnvironmentAggregate {
    pub fn add_active_seconds(&mut self, category: ApplicationCategory, secs: f32) {
        if secs.is_finite() && secs > 0.0 {
            let entry = self.category_seconds.entry(category).or_insert(0);
            *entry = entry.saturating_add(secs.round().max(1.0) as u64);
        }
    }

    pub fn record_context(&mut self, kind: EnvironmentContextKind) {
        if matches!(
            kind,
            EnvironmentContextKind::Unknown | EnvironmentContextKind::Disabled
        ) {
            return;
        }
        let entry = self.context_visits.entry(kind).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    pub fn record_category_session(&mut self, category: ApplicationCategory) {
        let entry = self.category_sessions.entry(category).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    pub fn favorite_category(&self) -> Option<ApplicationCategory> {
        self.category_seconds
            .iter()
            .filter(|(_, secs)| **secs > 0)
            .max_by(|(ca, a), (cb, b)| a.cmp(b).then_with(|| cb.cmp(ca)))
            .map(|(c, _)| *c)
    }

    pub fn total_active_seconds(&self) -> u64 {
        self.category_seconds.values().copied().sum()
    }

    pub fn sanitized(mut self) -> Self {
        self.category_seconds.retain(|_, v| *v > 0);
        self.category_sessions.retain(|_, v| *v > 0);
        self.context_visits.retain(|_, v| *v > 0);
        // Cap stored counters to avoid malformed-save overflow issues.
        for v in self.category_seconds.values_mut() {
            *v = (*v).min(10_000_000_000);
        }
        for v in self.category_sessions.values_mut() {
            *v = (*v).min(1_000_000_000);
        }
        for v in self.context_visits.values_mut() {
            *v = (*v).min(1_000_000_000);
        }
        self.total_switches = self.total_switches.min(1_000_000_000);
        self.total_events = self.total_events.min(1_000_000_000);
        self.returned_from_away = self.returned_from_away.min(1_000_000_000);
        self.comments_spoken = self.comments_spoken.min(1_000_000_000);
        self.window_interactions = self.window_interactions.min(1_000_000_000);
        self
    }
}

// ---------------------------------------------------------------------------------------------
// Window interaction components
// ---------------------------------------------------------------------------------------------

/// Visual window pose selected by the character (purely overlay, never changes real windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowPoseMode {
    /// Sitting on the top border of a window (sprite above the window content).
    SitOnTop,
    /// Lying on the top border.
    LieOnTop,
    /// Looking out from behind a window border.
    PeekFromSide,
    /// Watching the window from its top border.
    Observe,
    /// Standing on the desktop floor beside the window.
    StandNear,
}

impl WindowPoseMode {
    pub fn label_ru(self) -> &'static str {
        match self {
            WindowPoseMode::SitOnTop => "Сидит на окне",
            WindowPoseMode::LieOnTop => "Лежит на окне",
            WindowPoseMode::PeekFromSide => "Заглядывает из-за окна",
            WindowPoseMode::Observe => "Наблюдает за окном",
            WindowPoseMode::StandNear => "Стоит рядом с окном",
        }
    }

    /// Key into `CharacterEnvironmentProfile::window_animations`.
    pub fn animation_key(self) -> &'static str {
        match self {
            WindowPoseMode::SitOnTop => "sit",
            WindowPoseMode::LieOnTop => "lie",
            WindowPoseMode::PeekFromSide => "peek",
            WindowPoseMode::Observe => "observe",
            WindowPoseMode::StandNear => "observe",
        }
    }

    pub fn is_on_top_border(self) -> bool {
        matches!(
            self,
            WindowPoseMode::SitOnTop
                | WindowPoseMode::LieOnTop
                | WindowPoseMode::PeekFromSide
                | WindowPoseMode::Observe
        )
    }
}

/// Per-character visual interaction with a window (overlay-only geometry). Not persisted in
/// saves; recomputed from the live environment after loading.
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPose {
    pub active: bool,
    pub mode: Option<WindowPoseMode>,
    pub target_hwnd: Option<u64>,
    pub target_process: Option<String>,
    pub target_rect: Option<WindowRect>,
    /// World position of the character anchor (feet) while posed.
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub remaining_secs: f32,
    /// Set when an approach toward a window was scheduled; consumed by the FSM if it selects
    /// `Walking` (`WalkPurpose::WindowPerch`).
    pub pending_approach: bool,
    pub requested_mode: Option<WindowPoseMode>,
    /// Manual/test request that bypasses randomness (still requires settings/permissions).
    pub manual_request: bool,
    /// True once the character has arrived at the window and the pose is active.
    pub arrived: bool,
}

impl WindowPose {
    pub fn clear_pose(&mut self) {
        self.active = false;
        self.mode = None;
        self.target_hwnd = None;
        self.target_process = None;
        self.target_rect = None;
        self.remaining_secs = 0.0;
        self.arrived = false;
        self.pending_approach = false;
        self.requested_mode = None;
        self.manual_request = false;
    }
}

/// Delayed/cancellable contextual remark scheduled for a character.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScheduledComment {
    pub context: EnvironmentContextKind,
    pub category: String,
    pub remaining_secs: f32,
}

/// Per-character Environment Awareness reaction state (dialogue/reaction cooldowns, hourly
/// anti-spam window, scheduled cancellable comment and pending mood reaction).
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvironmentReactionState {
    pub dialogue_cooldown: f32,
    pub reaction_cooldown: f32,
    pub comment_times: Vec<f64>,
    pub scheduled_comment: Option<ScheduledComment>,
    pub pending_mood: Option<EnvironmentContextKind>,
    pub last_commented_context: Option<EnvironmentContextKind>,
}

impl EnvironmentReactionState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Validation of the character `environment` section (called from `characters.rs`).
pub fn validate_character_environment_profile(
    profile: &CharacterEnvironmentProfile,
    animation_names: &[String],
    errors: &mut Vec<String>,
) {
    for (cat, value) in &profile.category_interest {
        if !value.is_finite() || *value < 0.0 || *value > 4.0 {
            errors.push(format!(
                "environment.category_interest.{} must be within 0..=4",
                cat.id()
            ));
        }
    }
    if !(profile.comment_chance_multiplier.is_finite()
        && (0.0..=4.0).contains(&profile.comment_chance_multiplier))
    {
        errors.push("environment.comment_chance_multiplier must be within 0..=4".to_string());
    }
    if !(profile.window_interaction_interest.is_finite()
        && (0.0..=4.0).contains(&profile.window_interaction_interest))
    {
        errors.push("environment.window_interaction_interest must be within 0..=4".to_string());
    }
    for (kind, map) in &profile.context_modifiers {
        for (state, factor) in map {
            if !state.is_selectable() && *state != CharacterState::Idle {
                errors.push(format!(
                    "environment.context_modifiers.{}.{:?} references a non-selectable state",
                    kind.id(),
                    state
                ));
            }
            if !(factor.is_finite() && (0.4..=2.0).contains(factor)) {
                errors.push(format!(
                    "environment.context_modifiers.{}.{:?} must be within 0.4..=2.0",
                    kind.id(),
                    state
                ));
            }
        }
    }
    for (key, anim) in &profile.window_animations {
        if !key.is_empty() && !anim.trim().is_empty() && !animation_names.iter().any(|a| a == anim) {
            errors.push(format!(
                "environment.window_animations.{key} references missing animation '{anim}'"
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_classification_and_unknown_apps() {
        assert_eq!(
            builtin_category("Code.exe", None),
            ApplicationCategory::Development
        );
        assert_eq!(
            builtin_category("pycharm64.exe", None),
            ApplicationCategory::Development
        );
        assert_eq!(
            builtin_category("firefox.exe", None),
            ApplicationCategory::Browser
        );
        assert_eq!(
            builtin_category("Discord.exe", None),
            ApplicationCategory::Communication
        );
        assert_eq!(
            builtin_category("steam.exe", None),
            ApplicationCategory::Gaming
        );
        assert_eq!(
            builtin_category("Spotify.exe", None),
            ApplicationCategory::Media
        );
        assert_eq!(
            builtin_category("EXCEL.EXE", None),
            ApplicationCategory::Office
        );
        assert_eq!(
            builtin_category("Photoshop.exe", None),
            ApplicationCategory::Creative
        );
        assert_eq!(
            builtin_category("explorer.exe", None),
            ApplicationCategory::FileManager
        );
        assert_eq!(
            builtin_category("cmd.exe", None),
            ApplicationCategory::System
        );
        assert_eq!(
            builtin_category("my-weird-tool.exe", None),
            ApplicationCategory::Unknown
        );
        assert_eq!(
            builtin_category("tool.exe", Some(r"C:\Program Files\JetBrains\Toolbox\tool.exe")),
            ApplicationCategory::Development
        );
        assert!(process_matches("Chrome.EXE", "chrome"));
        assert!(!process_matches("chrome.exe", "firefox.exe"));
    }

    #[test]
    fn user_rules_override_builtin_and_can_ignore_or_block_interaction() {
        let mut s = EnvironmentSettings::default();
        assert_eq!(s.classify("code.exe", None), ApplicationCategory::Development);
        s.set_category_override("code.exe", Some(ApplicationCategory::Education));
        assert_eq!(s.classify("code.exe", None), ApplicationCategory::Education);

        // Ignoring removes the app from analysis (is_excluded) and interaction.
        assert!(!s.is_excluded("code.exe", None));
        assert!(s.toggle_ignored("code.exe"));
        assert!(s.is_ignored("CODE"));
        assert!(s.is_excluded("code.exe", None));
        assert!(!s.interaction_allowed("code.exe"));
        assert!(!s.toggle_ignored("code.exe"));
        assert!(!s.is_excluded("code.exe", None));

        // Interaction permission can be revoked separately.
        assert!(s.interaction_allowed("code.exe"));
        assert!(!s.toggle_interaction_allowed("code.exe"));
        assert!(!s.interaction_allowed("code.exe"));
        assert!(!s.is_ignored("code.exe"));

        // Category cycles None → Development → … → Unknown → None (via user rule).
        let mut c = EnvironmentSettings::default();
        c.cycle_category_override("unknown.exe");
        assert_eq!(
            c.classify("unknown.exe", None),
            ApplicationCategory::Development
        );
        for _ in 0..ApplicationCategory::ALL.len() {
            c.cycle_category_override("unknown.exe");
        }
        assert!(c.rule_for("unknown.exe").unwrap().category.is_none());

        // Disabled category excludes its apps from analysis.
        c.set_category_enabled(ApplicationCategory::Gaming, false);
        assert!(c.is_excluded("steam.exe", None));
        assert!(!c.is_excluded("code.exe", None));
        // User rule with ignored flag wins over display category.
        let mut u = EnvironmentSettings::default();
        u.applications.push(ApplicationRule {
            process_name: "custom.exe".into(),
            category: Some(ApplicationCategory::Gaming),
            ignored: false,
            allow_interaction: false,
            ..ApplicationRule::default()
        });
        assert_eq!(u.classify("custom.exe", None), ApplicationCategory::Gaming);
        assert!(!u.interaction_allowed("custom.exe"));
    }

    #[test]
    fn settings_sanitize_clamps_thresholds_and_keeps_all_categories() {
        let mut s = EnvironmentSettings::default();
        s.update_interval_ms = 1;
        s.idle_threshold_secs = 0;
        s.away_threshold_secs = 1;
        s.activity_hysteresis_secs = 9999;
        s.long_activity_threshold_minutes = 0;
        s.window_interaction_duration_secs = [1000.0, -5.0];
        s.min_significance = f32::NAN;
        s.category_enabled.clear();
        s.applications = vec![
            ApplicationRule { process_name: " ".into(), ..ApplicationRule::default() },
            ApplicationRule { process_name: "foo.exe".into(), ignored: true, allow_interaction: false, ..ApplicationRule::default() },
            ApplicationRule { process_name: "FOO".into(), category: Some(ApplicationCategory::Media), ..ApplicationRule::default() },
        ];
        let s = s.sanitized();
        assert!(s.update_interval_ms >= 250);
        assert!(s.idle_threshold_secs >= 10);
        assert!(s.away_threshold_secs >= s.idle_threshold_secs + 10);
        assert!(s.activity_hysteresis_secs < s.idle_threshold_secs);
        assert!(s.long_activity_threshold_minutes >= 1);
        assert!(s.window_interaction_duration_secs[0] <= s.window_interaction_duration_secs[1]);
        assert!(s.window_interaction_duration_secs[0] >= 2.0);
        assert!(s.min_significance.is_finite());
        assert_eq!(s.category_enabled.len(), ApplicationCategory::ALL.len());
        assert!(s.category_enabled.values().all(|v| *v));
        assert_eq!(s.applications.len(), 1, "duplicate rules merge by process");
        assert_eq!(s.rule_for("foo").unwrap().category, Some(ApplicationCategory::Media));
    }

    #[test]
    fn snapshot_collapses_foreground_and_window_geometry_helpers_work() {
        let w1 = WindowInfo {
            hwnd: 10,
            pid: 1,
            process_name: "code.exe".into(),
            rect: WindowRect::new(-100, 40, 800, 600),
            visible: true,
            ..WindowInfo::default()
        };
        let mut w2 = w1.clone();
        w2.hwnd = 11;
        w2.title = "second".into();
        let snap = EnvironmentSnapshot::from_windows(vec![w1, w2], Some(11), 5.0, 1234);
        assert_eq!(snap.active_window().unwrap().hwnd, 11);
        assert!(snap.available);
        assert!(window_is_analyzable(&snap.windows[0]));
        let r = snap.windows[0].rect;
        assert_eq!(r.right(), 700);
        assert_eq!(r.bottom(), 640);
        assert!(r.contains(-50.0, 100.0));
        assert!(r.intersects(&WindowRect::new(600, 500, 400, 400)));
        assert!(!r.intersects(&WindowRect::new(800, 0, 100, 100)));
        assert_eq!(
            r.clamp_to(&WindowRect::new(0, 0, 1920, 1040)).unwrap(),
            WindowRect::new(0, 40, 700, 600)
        );
        let mut hidden = snap.windows[0].clone();
        hidden.visible = false;
        assert!(!window_is_analyzable(&hidden));
        let mut own = snap.windows[0].clone();
        own.process_name = "desktop-kents-app.exe".into();
        assert!(!window_is_analyzable(&own));
    }

    #[test]
    fn profile_modifiers_are_soft_and_interest_scaled() {
        let p = CharacterEnvironmentProfile::default();
        let dev = p.state_modifier(
            EnvironmentContextKind::Development,
            Some(ApplicationCategory::Development),
            CharacterState::Working,
        );
        assert!(dev > 1.0 && dev <= 1.25);
        assert_eq!(
            p.state_modifier(
                EnvironmentContextKind::Development,
                Some(ApplicationCategory::Development),
                CharacterState::Sleeping
            ),
            1.0
        );
        let gaming = p.state_modifier(
            EnvironmentContextKind::Gaming,
            Some(ApplicationCategory::Gaming),
            CharacterState::Playing,
        );
        assert!(gaming > 1.1 && gaming <= 1.3);
        let mut q = p.clone();
        q.category_interest.insert(ApplicationCategory::Gaming, 0.6);
        let less = q.state_modifier(
            EnvironmentContextKind::Gaming,
            Some(ApplicationCategory::Gaming),
            CharacterState::Playing,
        );
        assert!(less < gaming && less > 1.0);
    }

    #[test]
    fn dialogue_frequency_tunings_progress_monotonically() {
        let off = EnvironmentDialogueFrequency::Off.tuning();
        let rare = EnvironmentDialogueFrequency::Rare.tuning();
        let normal = EnvironmentDialogueFrequency::Normal.tuning();
        let often = EnvironmentDialogueFrequency::Often.tuning();
        assert_eq!(off.2, 0.0);
        assert!(rare.0 > normal.0 && normal.0 > often.0);
        assert!(rare.1 < normal.1 && normal.1 < often.1);
        assert!(rare.2 < normal.2 && normal.2 < often.2);
    }

    #[test]
    fn context_phrase_categories_and_events_are_defined() {
        for c in EnvironmentCategoryList::ALL {
            let kind = EnvironmentContextKind::from_category(c);
            assert!(!kind.label_ru().is_empty());
            assert!(kind.phrase_category().is_some());
        }
        let events = [
            EnvironmentEvent::ApplicationOpened {
                process_name: "code.exe".into(),
                display_name: "Code".into(),
                category: ApplicationCategory::Development,
            },
            EnvironmentEvent::ApplicationClosed {
                process_name: "code.exe".into(),
                display_name: "Code".into(),
            },
            EnvironmentEvent::ForegroundChanged {
                from_process: None,
                process_name: "code.exe".into(),
                display_name: "Code".into(),
                category: ApplicationCategory::Development,
            },
            EnvironmentEvent::ApplicationCategoryChanged {
                process_name: "code.exe".into(),
                category: ApplicationCategory::Gaming,
            },
            EnvironmentEvent::UserBecameIdle,
            EnvironmentEvent::UserBecameActive,
            EnvironmentEvent::UserBecameAway,
            EnvironmentEvent::FullscreenStarted {
                process_name: "steam.exe".into(),
                display_name: "Steam".into(),
            },
            EnvironmentEvent::FullscreenEnded {
                process_name: "steam.exe".into(),
            },
            EnvironmentEvent::ContextChanged {
                from: EnvironmentContextKind::Development,
                to: EnvironmentContextKind::Gaming,
            },
        ];
        for e in &events {
            assert!(e.kind().starts_with("environment_"));
            assert!(!e.message_ru().is_empty());
            assert!(e.to_json_value().is_object());
        }
    }

    // Alias to keep the category list concise in tests.
    use ApplicationCategory as EnvironmentCategoryList;
}
