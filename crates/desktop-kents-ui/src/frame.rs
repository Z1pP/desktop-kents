//! UI frame produced by one build pass: draw commands, clickable regions and pointer blockers.

use desktop_kents_core::environment::ApplicationCategory;
use desktop_kents_core::geometry::{Rect, Vec2};
use desktop_kents_core::settings::BreakFrequency;
use desktop_kents_core::view::DrawList;

/// Action chosen in the character context menu (right click).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuAction {
    Talk,
    Stats,
    Give,
    Pet,
    Move,
    Hide,
    Settings,
    Remove,
}

impl MenuAction {
    pub fn label_ru(self) -> &'static str {
        match self {
            MenuAction::Talk => "Поговорить",
            MenuAction::Stats => "Посмотреть характеристики",
            MenuAction::Give => "Передать предмет",
            MenuAction::Pet => "Погладить",
            MenuAction::Move => "Переместить",
            MenuAction::Hide => "Скрыть",
            MenuAction::Settings => "Настроить",
            MenuAction::Remove => "Удалить",
        }
    }
}

/// Tabs of the in-overlay settings window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    Main,
    Timers,
    History,
    Characters,
    /// Informational personal profile tab ("Характер") with a reset-history action.
    Character,
    /// Environment Awareness settings ("Окружение", privacy and reactions).
    Environment,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 6] = [
        SettingsTab::Main,
        SettingsTab::Timers,
        SettingsTab::History,
        SettingsTab::Characters,
        SettingsTab::Character,
        SettingsTab::Environment,
    ];

    pub fn label_ru(self) -> &'static str {
        match self {
            SettingsTab::Main => "Основные",
            SettingsTab::Timers => "Таймеры",
            SettingsTab::History => "История",
            SettingsTab::Characters => "Персонажи",
            SettingsTab::Character => "Характер",
            SettingsTab::Environment => "Окружение",
        }
    }
}

/// Toggles of the "Окружение" (Environment Awareness) settings tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EnvToggleKind {
    Enable,
    PrivacyMode,
    TrackActiveWindow,
    TrackOpenApplications,
    TrackUserActivity,
    ContextDialogue,
    WindowInteraction,
    FullscreenProtection,
    Ocr,
    ComputerVision,
}

/// Stable identifier of an interactive UI element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegionId {
    // Character panel
    PanelClose,
    PanelTalk,
    PanelFeed,
    PanelPet,
    PanelGiveDrink,
    DrinkOption {
        instance_id: String,
        item_def: String,
    },
    // Context menu
    MenuAction {
        instance_id: String,
        action: MenuAction,
    },
    // Settings window chrome
    SettingsClose,
    SettingsTab(SettingsTab),
    // Settings: main tab
    BreakFreq(BreakFrequency),
    ToggleAutoBreak,
    Scale(u32),
    UiScale(u32),
    ToggleEco,
    ToggleSound,
    VolumeDown,
    VolumeUp,
    ToggleAutostart,
    // Settings: timers tab
    TimerLabel(usize),
    TimerMinutesDown,
    TimerMinutesUp,
    TimerPreset(u32),
    TimerStart,
    TimerCancel(String),
    // Settings: history tab
    HistoryNewer,
    HistoryOlder,
    HistoryLatest,
    // Settings: characters tab (character manager)
    ManagerSpawn(String),
    ManagerPanel(String),
    ManagerHide(String),
    ManagerShow(String),
    ManagerRemove(String),
    // Settings: character/personality tab ("Характер")
    ProfileSelect(String),
    ProfileReset,
    // Settings: Environment Awareness tab ("Окружение")
    EnvPage(usize),
    EnvToggle(EnvToggleKind),
    EnvDialogueFrequency(desktop_kents_core::EnvironmentDialogueFrequency),
    EnvCategory(ApplicationCategory),
    EnvIgnoreApp(String),
    EnvCycleAppCategory(String),
    EnvToggleAppInteraction(String),
    EnvIdleDown,
    EnvIdleUp,
    EnvAwayDown,
    EnvAwayUp,
    EnvLongDown,
    EnvLongUp,
}

/// A clickable rectangle registered while building a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub id: RegionId,
    pub rect: Rect,
    pub z: i32,
    pub enabled: bool,
}

/// Result of building the UI for one frame.
#[derive(Clone, Debug, Default)]
pub struct UiFrame {
    pub draw: DrawList,
    pub regions: Vec<Region>,
    /// Rects (windows, menus, popups) that block pointer pass-through to the desktop.
    pub blocks: Vec<Rect>,
    pub ui_scale: f32,
}

impl UiFrame {
    /// Topmost enabled region under `p` (highest z layer, then latest registered wins).
    pub fn region_at(&self, p: Vec2) -> Option<&Region> {
        self.regions
            .iter()
            .enumerate()
            .filter(|(_, r)| r.enabled && r.rect.contains(p))
            .max_by_key(|(i, r)| (r.z, *i))
            .map(|(_, r)| r)
    }

    /// True when `p` lies over a UI window, menu or popup.
    pub fn blocks_point(&self, p: Vec2) -> bool {
        self.blocks.iter().any(|r| r.contains(p))
    }

    /// True when `p` is over any interactive region or blocking rect.
    pub fn is_over_ui(&self, p: Vec2) -> bool {
        self.region_at(p).is_some() || self.blocks_point(p)
    }

    pub fn region(&self, p: Vec2) -> Option<&RegionId> {
        self.region_at(p).map(|r| &r.id)
    }
}

/// What the host should show as the mouse cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorHint {
    Default,
    Hand,
    Grab,
    Grabbing,
    Crosshair,
}

/// How the UI consumed a left-button press.
#[derive(Clone, Debug, PartialEq)]
pub enum UiCapture {
    /// Press belongs to the UI (or dismissed an open UI popup); the engine must not see it.
    Consumed,
    /// Press places a character ("Переместить"): send `GameCommand::MoveCharacter` with `x`.
    MoveCharacter { instance_id: String, x: f32 },
    /// Press is not over UI; the engine should handle it.
    PassThrough,
}
