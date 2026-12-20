//! Platform-independent application runtime: boots the character registry (built-in pack +
//! external data-only packs), storage, settings, engine, UI and audio, and processes input,
//! UI actions, autosave and shutdown.
//!
//! The winit host (`crate::host`) owns only windowing, GPU rendering, tray polling and frame
//! pacing; everything testable lives here and is driven with a [`DesktopPlatform`] (the real OS
//! adapter in production, [`desktop_kents_platform::mock::MockPlatform`] in tests).

use crate::audio::AudioPlayer;
use desktop_kents_characters::{BUILTIN_UI_ASSETS, builtin_registry};
use desktop_kents_core::characters::CharacterRegistry;
use desktop_kents_core::components::{CharacterBrain, CharacterHidden, CharacterIdentity};
use desktop_kents_core::geometry::{Vec2, WorkArea};
use desktop_kents_core::settings::GameSettings;
use desktop_kents_core::{EventLogEntry, GameCommand, WorldGeometry};
use desktop_kents_engine::util;
use desktop_kents_engine::{GameWorld, HitTarget, PointerUp};
use desktop_kents_platform::{
    DesktopPlatform, EnvironmentPollStats, MonitorInfo, geometry_from_monitors,
    primary_scale_factor,
};
use desktop_kents_plugins::{ExternalPackScan, PackLimits, apply_external_packs};
use desktop_kents_storage::config::{
    PluginsConfig, StoragePaths, load_plugins_config, load_settings_file, quarantine_file,
    save_plugins_config, save_settings_file,
};
use desktop_kents_storage::{DEFAULT_EVENT_HISTORY_LIMIT, SaveKind, SessionStart, Storage, StorageError};
use desktop_kents_ui::{PackInfo, SettingsTab, Ui, UiAction, UiCapture, UiData, UiEnv};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Autosave interval in seconds of real time.
pub const AUTOSAVE_INTERVAL_SECS: f32 = 30.0;
/// Session heartbeat interval written to SQLite for crash detection.
pub const HEARTBEAT_INTERVAL_SECS: f32 = 10.0;
/// How often new event-log entries are appended to the event history table.
pub const EVENTS_FLUSH_INTERVAL_SECS: f32 = 4.0;
/// Period of the debug-level `environment` target polling stats line.
pub const ENV_DIAGNOSTICS_INTERVAL_SECS: f32 = 10.0;
/// Built-in character spawned on a fresh start / empty world.
pub const DEFAULT_PACK_ID: &str = "drunk-kent";
/// Environment variable overriding the `plugins/` directory.
pub const PLUGINS_DIR_ENV: &str = "DESKTOP_KENTS_PLUGINS_DIR";
/// Environment variable enabling personality decision diagnostics (off by default).
pub const PERSONALITY_DEBUG_ENV: &str = "DESKTOP_KENTS_DEBUG_PERSONALITY";

/// True when the personality diagnostics env variable is set to a truthy value.
pub fn personality_debug_env_enabled() -> bool {
    std::env::var(PERSONALITY_DEBUG_ENV)
        .map(|v| {
            let v = v.trim().to_ascii_lowercase();
            matches!(v.as_str(), "1" | "true" | "yes" | "on")
        })
        .unwrap_or(false)
}

/// Host configuration passed to [`AppState::boot`].
#[derive(Clone, Debug)]
pub struct AppConfig {
    /// Overrides the data directory (database, settings.json, plugins.json).
    pub data_dir: Option<PathBuf>,
    /// Overrides the plugins directory.
    pub plugins_dir: Option<PathBuf>,
    /// Fixed RNG seed (deterministic tests); `None` = entropy.
    pub seed: Option<u64>,
    /// Open the audio output device (false in tests / headless runs).
    pub enable_audio: bool,
    /// Optional initial horizontal position for the default character (demos, QA screenshots).
    pub spawn_x: Option<f32>,
    /// Enable personality decision-trace diagnostics (`--debug-personality` / env). Off by default.
    pub debug_personality: bool,
    /// Optional fixed local hour (`0..24`) for the daily routine (tests / QA). `None` = platform.
    pub local_hour_override: Option<f32>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            data_dir: None,
            plugins_dir: None,
            seed: None,
            enable_audio: true,
            spawn_x: None,
            debug_personality: false,
            local_hour_override: None,
        }
    }
}

/// Current wall-clock time in seconds since the Unix epoch.
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Fallback monitor used when the platform reports none.
pub fn fallback_monitor() -> MonitorInfo {
    MonitorInfo {
        name: "primary".to_string(),
        work_area: WorkArea::new(0.0, 0.0, 1920.0, 1040.0),
        scale_factor: 1.0,
        primary: true,
    }
}

/// World geometry for the given monitors and settings (world scale = character scale × DPI level).
pub fn current_geometry(monitors: &[MonitorInfo], settings: &GameSettings) -> WorldGeometry {
    let fallback;
    let monitors = if monitors.is_empty() {
        fallback = fallback_monitor();
        std::slice::from_ref(&fallback)
    } else {
        monitors
    };
    let dpi = GameSettings::dpi_level(primary_scale_factor(monitors));
    geometry_from_monitors(monitors, settings.world_scale(dpi))
}

/// Default location of external character packs: `DESKTOP_KENTS_PLUGINS_DIR`, else `plugins/`
/// next to the executable, else `plugins/` in the current working directory (repository checkout).
pub fn default_plugins_dir() -> PathBuf {
    if let Ok(dir) = std::env::var(PLUGINS_DIR_ENV) {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("plugins");
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let candidate = cwd.join("plugins");
        if candidate.is_dir() {
            return candidate;
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .map(|dir| dir.join("plugins"))
        .unwrap_or_else(|| PathBuf::from("plugins"))
}

/// Opens the SQLite database. A corrupted file is quarantined and recreated; a database from a
/// newer build is left untouched and persistence is disabled for this run.
fn open_storage(paths: &StoragePaths) -> Option<Storage> {
    let db = paths.db_path();
    match Storage::open(&db) {
        Ok(storage) => Some(storage),
        Err(StorageError::SchemaTooNew { found, supported }) => {
            tracing::error!(
                "database {} has schema v{found}, this build supports v{supported}; running without persistence",
                db.display()
            );
            None
        }
        Err(err) => {
            tracing::warn!(
                "cannot open database {}: {err}; quarantining it and creating a fresh one",
                db.display()
            );
            let _ = quarantine_file(&db);
            let _ = std::fs::remove_file(db.with_extension("sqlite3-wal"));
            let _ = std::fs::remove_file(db.with_extension("sqlite3-shm"));
            match Storage::open(&db) {
                Ok(storage) => Some(storage),
                Err(err2) => {
                    tracing::error!("cannot recreate database: {err2}; running without persistence");
                    None
                }
            }
        }
    }
}

/// Loads settings: SQLite first (primary), then `settings.json` (imported), then fresh defaults
/// tuned for the primary monitor DPI. A corrupt `settings.json` is quarantined.
fn load_initial_settings(
    storage: Option<&Storage>,
    paths: &StoragePaths,
    primary_scale: f64,
) -> (GameSettings, bool) {
    let dpi_level = GameSettings::dpi_level(primary_scale);
    if let Some(st) = storage {
        match st.load_settings() {
            Ok(Some(settings)) => {
                let migrated = settings.clone().migrated(dpi_level);
                let changed = migrated != settings;
                if changed {
                    let version = desktop_kents_core::settings::SETTINGS_SCHEMA_VERSION;
                    tracing::info!("stored settings were migrated to schema v{version}");
                }
                // `true` = already up to date, no need to persist again at boot.
                return (migrated, !changed);
            }
            Ok(None) => {}
            Err(StorageError::UnsupportedSettingsVersion { found, supported }) => tracing::warn!(
                "settings stored by a newer build (schema {found} > {supported}) were ignored"
            ),
            Err(err) => tracing::warn!("cannot read settings from the database: {err}"),
        }
    }
    let file = paths.settings_file();
    match load_settings_file(&file) {
        Ok(Some(settings)) => {
            tracing::info!("settings imported from settings.json");
            return (settings.migrated(dpi_level), false);
        }
        Ok(None) => {}
        Err(err) => {
            tracing::warn!(
                "settings.json is unreadable ({err}); it was quarantined and defaults are used"
            );
            let _ = quarantine_file(&file);
        }
    }
    (GameSettings::with_dpi(primary_scale), false)
}

/// Builds the UI environment description (packs, disabled ids, plugin failures) from the
/// registry and the external pack scan.
pub fn build_ui_env(
    registry: &CharacterRegistry,
    scan: &ExternalPackScan,
    plugins_config: &PluginsConfig,
) -> UiEnv {
    let external_ids: Vec<String> = scan.loaded_ids();
    let mut packs = Vec::new();
    for pack in registry.packs() {
        let builtin = !external_ids.contains(&pack.manifest.id);
        packs.push(PackInfo {
            id: pack.manifest.id.clone(),
            name: pack.manifest.name.clone(),
            version: pack.manifest.version.clone(),
            author: pack.manifest.author.clone(),
            description: pack.manifest.description.clone(),
            builtin,
            loaded: true,
            disabled: false,
        });
    }
    let mut failures = Vec::new();
    for failure in &scan.failed {
        let dir_name = failure
            .dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| failure.dir.display().to_string());
        let id = failure
            .pack_id
            .clone()
            .unwrap_or_else(|| format!("пакет «{dir_name}»"));
        failures.push(format!("{id}: {}", failure.error));
        packs.push(PackInfo {
            id: id.clone(),
            name: id,
            version: "-".to_string(),
            author: String::new(),
            description: String::new(),
            builtin: false,
            loaded: false,
            disabled: false,
        });
    }
    for id in &plugins_config.disabled {
        if registry.pack(id).is_none() && !packs.iter().any(|p| p.id == *id) {
            packs.push(PackInfo {
                id: id.clone(),
                name: id.clone(),
                version: "-".to_string(),
                author: String::new(),
                description: String::new(),
                builtin: false,
                loaded: false,
                disabled: true,
            });
        }
    }
    UiEnv {
        packs,
        disabled_packs: plugins_config.disabled.iter().cloned().collect(),
        plugin_failures: failures,
        history_limit: 0,
    }
}

/// Environment Awareness polling diagnostics (updated every frame; cheap).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnvironmentDiagnostics {
    /// Worker counters reported by the platform adapter (requests/captures/latency).
    pub platform: EnvironmentPollStats,
    /// Snapshots submitted to the engine.
    pub submitted: u64,
    /// Completed snapshots discarded because awareness was paused/privacy/disabled.
    pub discarded: u64,
    /// Duration of the last host-side poll call (µs).
    pub last_poll_us: u64,
    /// Longest host-side poll call observed (µs).
    pub max_poll_us: u64,
}

/// Everything the application needs, independent of windowing.
pub struct AppState {
    pub paths: StoragePaths,
    pub plugins_dir: PathBuf,
    pub storage: Option<Storage>,
    pub session: Option<SessionStart>,
    /// True when the previous run did not shut down cleanly (crash recovery happened).
    pub recovered_from_crash: bool,
    pub registry: Arc<CharacterRegistry>,
    pub plugins_config: PluginsConfig,
    pub env: UiEnv,
    pub settings: GameSettings,
    pub monitors: Vec<MonitorInfo>,
    pub engine: GameWorld,
    pub ui: Ui,
    pub audio: AudioPlayer,
    /// Sequence number of the last event-log entry persisted / played.
    pub last_flushed_seq: u64,
    pub last_sound_seq: u64,
    pub loaded_from_save: bool,
    /// Optional fixed x for the default character spawn (see [`AppConfig::spawn_x`]).
    pub spawn_x: Option<f32>,
    /// Optional fixed local hour for the daily routine (tests / QA); `None` = platform clock.
    pub local_hour_override: Option<f32>,
    autosave_timer: f32,
    heartbeat_timer: f32,
    events_flush_timer: f32,
    env_poll_timer: f32,
    env_platform_stats: EnvironmentPollStats,
    env_submitted: u64,
    env_discarded: u64,
    env_poll_last_us: u64,
    env_poll_max_us: u64,
    env_diag_timer: f32,
    ui_press_consumed: bool,
    shut_down: bool,
}

impl AppState {
    /// Boots the application state: storage + session, settings, registry (built-in + external
    /// packs), world geometry from platform monitors, engine, saved world or a fresh default
    /// character, UI, audio and autostart synchronisation.
    pub fn boot(config: AppConfig, platform: &dyn DesktopPlatform) -> Self {
        let paths = StoragePaths::resolve(config.data_dir.as_deref());
        if let Err(err) = paths.ensure_dir() {
            tracing::error!(
                "cannot create data directory {}: {err}",
                paths.data_dir().display()
            );
        }
        let mut storage = open_storage(&paths);
        let session = match storage.as_mut() {
            Some(st) => match st.begin_session(now_unix()) {
                Ok(start) => Some(start),
                Err(err) => {
                    tracing::warn!("cannot begin session: {err}");
                    None
                }
            },
            None => None,
        };
        let recovered_from_crash = session.as_ref().is_some_and(|s| s.crashed_last_session);
        if recovered_from_crash {
            tracing::warn!(
                "previous session ended unexpectedly; the last autosave and event history were preserved"
            );
        }

        // --- Monitors and settings -------------------------------------------------------------
        let mut monitors = platform.monitors();
        if monitors.is_empty() {
            monitors.push(fallback_monitor());
        }
        let primary_scale = primary_scale_factor(&monitors);
        let (settings, settings_from_store) = load_initial_settings(storage.as_ref(), &paths, primary_scale);

        // --- Registry: built-in pack + external data-only packs ----------------------------------
        let plugins_dir = config
            .plugins_dir
            .clone()
            .unwrap_or_else(default_plugins_dir);
        let mut registry = builtin_registry().expect("built-in character pack must be valid");
        let plugins_file = paths.plugins_file();
        let plugins_config = match load_plugins_config(&plugins_file) {
            Ok(cfg) => cfg,
            Err(err) => {
                tracing::warn!("plugins.json is unreadable ({err}); using defaults");
                let _ = quarantine_file(&plugins_file);
                PluginsConfig::default()
            }
        };
        let scan = apply_external_packs(
            &mut registry,
            &plugins_dir,
            &plugins_config.disabled,
            &PackLimits::default(),
        );
        if !plugins_dir.exists() {
            tracing::debug!("plugins directory {} does not exist yet", plugins_dir.display());
        }
        for failure in &scan.failed {
            tracing::warn!(
                "external character pack {} was rejected: {}",
                failure.dir.display(),
                failure.error
            );
        }
        for id in &scan.loaded_ids() {
            tracing::info!("external character pack '{id}' loaded");
        }
        if !plugins_file.exists() {
            if let Err(err) = save_plugins_config(&plugins_file, &plugins_config) {
                tracing::warn!("cannot write plugins.json: {err}");
            }
        }
        let env = build_ui_env(&registry, &scan, &plugins_config);
        let registry = Arc::new(registry);

        // --- Engine ---------------------------------------------------------------------------
        let geometry = current_geometry(&monitors, &settings);
        let mut engine = GameWorld::new((*registry).clone(), geometry, settings.clone(), config.seed);
        let debug_personality = config.debug_personality || personality_debug_env_enabled();
        engine.set_personality_diagnostics(debug_personality);
        if debug_personality {
            tracing::info!(
                "personality diagnostics enabled (decision traces are logged with target 'personality')"
            );
        }
        if let Some(hour) = config.local_hour_override {
            engine.set_local_time(hour);
        } else {
            engine.set_local_time(platform.local_hour());
        }

        let mut loaded_from_save = false;
        if let Some(st) = storage.as_ref() {
            match st.load_latest_world() {
                Ok(Some(stored)) => match engine.load_snapshot(&stored.save) {
                    Ok(()) => {
                        loaded_from_save = true;
                        tracing::info!(
                            "world restored from {:?} save (backup={}, migrated_from={:?}, chars={})",
                            stored.kind,
                            stored.from_backup,
                            stored.migrated_from_version,
                            util::character_entities(&engine.world).len()
                        );
                    }
                    Err(err) => {
                        tracing::warn!("saved world is incompatible and was ignored: {err}");
                    }
                },
                Ok(None) => {}
                Err(err) => tracing::warn!("cannot load saved world: {err}"),
            }
        }

        // --- Audio ----------------------------------------------------------------------------
        let mut audio = AudioPlayer::new(config.enable_audio);
        for pack in registry.packs() {
            audio.register_pack(pack);
        }
        audio.volume = settings.sound_volume;
        audio.enabled = config.enable_audio && settings.sound_enabled;

        // --- Autostart: settings are the source of truth ----------------------------------------
        match platform.autostart_enabled() {
            Ok(current) if current != settings.launch_at_startup => {
                if let Err(err) = platform.set_autostart(settings.launch_at_startup) {
                    tracing::warn!("cannot synchronise autostart setting: {err}");
                }
            }
            Ok(_) => {}
            Err(err) => tracing::debug!("autostart state is unavailable: {err}"),
        }

        let mut state = Self {
            paths,
            plugins_dir,
            storage,
            session,
            recovered_from_crash,
            registry,
            plugins_config,
            env,
            settings,
            monitors,
            engine,
            ui: Ui::new(),
            audio,
            last_flushed_seq: 0,
            last_sound_seq: 0,
            loaded_from_save,
            spawn_x: config.spawn_x,
            local_hour_override: config.local_hour_override,
            autosave_timer: 0.0,
            heartbeat_timer: 0.0,
            events_flush_timer: 0.0,
            env_poll_timer: 1_000_000.0,
            env_platform_stats: EnvironmentPollStats::default(),
            env_submitted: 0,
            env_discarded: 0,
            env_poll_last_us: 0,
            env_poll_max_us: 0,
            env_diag_timer: 0.0,
            ui_press_consumed: false,
            shut_down: false,
        };

        // A fresh or empty world always gets the default character.
        if util::character_entities(&state.engine.world).is_empty() {
            state.spawn_default_character();
        }
        // First run or import from settings.json: persist so both the database and the JSON
        // mirror exist from the start.
        if !settings_from_store {
            state.persist_settings();
        }
        state
    }

    /// Sends a spawn command for the default character (built-in Kent, or the first registered pack).
    pub fn spawn_default_character(&mut self) {
        let pack_id = if self.registry.pack(DEFAULT_PACK_ID).is_some() {
            DEFAULT_PACK_ID.to_string()
        } else {
            match self.registry.pack_ids().into_iter().next() {
                Some(id) => id,
                None => return,
            }
        };
        self.engine.send(GameCommand::SpawnCharacter {
            pack_id,
            x: self.spawn_x,
        });
    }

    /// Collects a fresh UI data snapshot.
    pub fn data(&self) -> UiData {
        UiData::collect(&self.engine, &self.env)
    }

    /// True when every character is hidden on the overlay (and at least one exists).
    pub fn all_hidden(&self) -> bool {
        let chars = util::character_entities(&self.engine.world);
        !chars.is_empty()
            && chars
                .iter()
                .all(|e| self.engine.world.get::<CharacterHidden>(*e).is_some())
    }

    /// Tray / menu "Скрыть всех" / "Показать всех". Returns true when characters are now hidden.
    pub fn toggle_hide_all(&mut self) -> bool {
        let hide = !self.all_hidden();
        self.engine.set_all_characters_hidden(hide);
        hide
    }

    /// Tray "Пауза" / "Продолжить". Returns the new paused flag.
    pub fn toggle_pause(&mut self) -> bool {
        let paused = !self.engine.is_paused();
        self.engine.set_paused(paused);
        paused
    }

    /// Applies new settings: engine, world geometry (scale/DPI), autostart, audio, persistence.
    pub fn update_settings(&mut self, new_settings: GameSettings, platform: &dyn DesktopPlatform) {
        let new_settings = new_settings.sanitized();
        let old = self.settings.clone();
        if new_settings == old {
            return;
        }
        self.settings = new_settings.clone();
        self.engine.set_settings(new_settings.clone());
        let geometry = current_geometry(&self.monitors, &new_settings);
        if geometry != self.engine.geometry() {
            self.engine.set_geometry(geometry);
        }
        if new_settings.launch_at_startup != old.launch_at_startup {
            match platform.set_autostart(new_settings.launch_at_startup) {
                Ok(()) => self.ui.toast(if new_settings.launch_at_startup {
                    "Автозапуск включён"
                } else {
                    "Автозапуск выключен"
                }),
                Err(err) => {
                    tracing::warn!("cannot change autostart: {err}");
                    self.ui
                        .toast(format!("Не удалось изменить автозапуск: {err}"));
                }
            }
        }
        self.audio.volume = new_settings.sound_volume;
        self.audio.enabled = new_settings.sound_enabled && self.audio.has_device();
        self.persist_settings();
    }

    /// Writes settings to SQLite and the `settings.json` mirror.
    pub fn persist_settings(&mut self) {
        let result = (|| -> Result<(), StorageError> {
            if let Some(st) = self.storage.as_mut() {
                st.save_settings(&self.settings)?;
            }
            save_settings_file(&self.paths.settings_file(), &self.settings)?;
            Ok(())
        })();
        if let Err(err) = result {
            tracing::warn!("cannot persist settings: {err}");
        }
    }

    /// Executes intents produced by UI clicks.
    pub fn handle_ui_actions(&mut self, actions: Vec<UiAction>, platform: &dyn DesktopPlatform) {
        for action in actions {
            match action {
                UiAction::Command(cmd) => self.engine.send(cmd),
                UiAction::SettingsChanged(settings) => self.update_settings(settings, platform),
                UiAction::HideCharacter(id) => {
                    self.engine.set_character_hidden(&id, true);
                }
                UiAction::ShowCharacter(id) => {
                    self.engine.set_character_hidden(&id, false);
                }
            }
        }
    }

    /// Re-reads the monitor list (hot-plug / resolution / DPI change). Returns true when the
    /// geometry or monitor list changed and the overlay window must follow the new bounds.
    pub fn refresh_monitors(&mut self, monitors: Vec<MonitorInfo>) -> bool {
        if monitors.is_empty() {
            return false;
        }
        let geometry = current_geometry(&monitors, &self.settings);
        let changed = geometry != self.engine.geometry() || monitors != self.monitors;
        if changed {
            self.monitors = monitors;
            self.engine.set_geometry(geometry);
        }
        changed
    }

    /// Polled pointer input for one frame: cursor position (world/screen pixels), button edges
    /// and wheel delta. Routes clicks between the UI layer and the engine, opens the context
    /// menu on right click and applies UI actions.
    pub fn process_input(
        &mut self,
        cursor: Option<Vec2>,
        left_pressed: bool,
        left_released: bool,
        right_pressed: bool,
        wheel_lines: f32,
        platform: &dyn DesktopPlatform,
    ) {
        let Some(cursor) = cursor else {
            return;
        };
        if cursor.x.is_finite() && cursor.y.is_finite() && wheel_lines.abs() > 0.0 {
            let data = self.data();
            self.ui.wheel(cursor, wheel_lines, &data);
        }

        // An active item drag always belongs to the engine; UI stays out of the way.
        if self.engine.is_dragging() {
            if self.ui.hovered.is_some() {
                self.ui.hovered = None;
            }
            self.engine.pointer_move(cursor);
            if left_released {
                let up = self.engine.pointer_up();
                self.on_engine_pointer_up(up);
            }
            return;
        }

        // Hover: UI first, engine hover only when not over UI.
        let data = self.data();
        let over_ui = self.ui.pointer_move(cursor, &data);
        if !over_ui {
            self.engine.pointer_move(cursor);
        }

        if left_pressed {
            let data = self.data();
            match self.ui.pointer_down(cursor, &data) {
                UiCapture::Consumed => {
                    self.ui_press_consumed = true;
                }
                UiCapture::MoveCharacter { instance_id, x } => {
                    self.ui_press_consumed = true;
                    self.engine.send(GameCommand::MoveCharacter { instance_id, x });
                }
                UiCapture::PassThrough => {
                    self.ui_press_consumed = false;
                    self.engine.pointer_move(cursor);
                    let _ = self.engine.pointer_down();
                }
            }
        }

        if left_released {
            if self.ui_press_consumed {
                let data = self.data();
                self.ui.pointer_up(cursor, &data);
                let actions = self.ui.take_actions();
                self.handle_ui_actions(actions, platform);
            } else {
                self.engine.pointer_move(cursor);
                let up = self.engine.pointer_up();
                self.on_engine_pointer_up(up);
            }
            self.ui_press_consumed = false;
        }

        if right_pressed {
            let data = self.data();
            let frame = self.ui.build(&data);
            if frame.blocks_point(cursor) {
                // Right click on a UI window: nothing to do.
            } else if self.ui.context_menu.is_some() || self.ui.move_mode.is_some() {
                // A right click on the desktop dismisses an open context menu or move mode.
                self.ui.right_click(cursor, None, &data);
            } else {
                let target = match self.engine.hit_test(cursor) {
                    Some(HitTarget::Character(e)) => self
                        .engine
                        .world
                        .get::<CharacterIdentity>(e)
                        .map(|identity| identity.instance_id.clone()),
                    _ => None,
                };
                if target.is_some() {
                    self.ui.right_click(cursor, target, &data);
                }
            }
        }
        self.sync_social_gate();
    }

    fn on_engine_pointer_up(&mut self, up: PointerUp) {
        match up {
            PointerUp::CharacterClicked(entity) => {
                if let Some(identity) = self.engine.world.get::<CharacterIdentity>(entity) {
                    let id = identity.instance_id.clone();
                    self.ui.open_panel(&id);
                }
            }
            PointerUp::BreakAccepted(_) | PointerUp::ItemDropped { .. } | PointerUp::None => {}
        }
    }

    /// Plays sounds for new "sound" events in the engine log (call after advancing the engine).
    pub fn play_new_sounds(&mut self) {
        let entries = self.engine.log_since(self.last_sound_seq);
        if entries.is_empty() {
            return;
        }
        let mut new_seq = self.last_sound_seq;
        for entry in &entries {
            new_seq = new_seq.max(entry.seq);
            if entry.kind == "sound" {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&entry.data_json) {
                    if let Some(cue) = value.get("cue").and_then(|c| c.as_str()) {
                        self.audio.play(cue);
                    }
                }
            }
        }
        self.last_sound_seq = new_seq;
    }

    /// Appends new event-log entries to the event history table.
    pub fn flush_events(&mut self) {
        if self.storage.is_none() {
            return;
        }
        let entries: Vec<EventLogEntry> = self.engine.log_since(self.last_flushed_seq);
        if entries.is_empty() {
            return;
        }
        let last = entries.last().map(|e| e.seq).unwrap_or(self.last_flushed_seq);
        if let Some(st) = self.storage.as_mut() {
            match st.append_events(&entries) {
                Ok(_) => self.last_flushed_seq = last,
                Err(err) => tracing::warn!("cannot persist events: {err}"),
            }
        }
    }

    /// Writes an autosave snapshot together with any unflushed events (single transaction).
    pub fn autosave(&mut self) {
        let entries: Vec<EventLogEntry> = self.engine.log_since(self.last_flushed_seq);
        let last = entries.last().map(|e| e.seq);
        let save = self.engine.save_snapshot();
        let Some(st) = self.storage.as_mut() else {
            return;
        };
        match st.autosave(&save, &entries) {
            Ok(()) => {
                if let Some(seq) = last {
                    self.last_flushed_seq = seq;
                }
                tracing::debug!("autosave written ({} events)", entries.len());
            }
            Err(err) => tracing::warn!("autosave failed: {err}"),
        }
    }

    /// Polls the platform environment adapter at most once per configured interval (or earlier
    /// after an OS window-event hint), never per frame. On Windows the Win32 capture runs on the
    /// platform's background perception thread: here we only take a completed snapshot (if any)
    /// and queue the next request — no OS calls and no blocking. Skips collection entirely when
    /// Awareness is disabled, Privacy Mode is active or the simulation is paused, discarding any
    /// completion that raced with the state change. The raw snapshot is queued into the engine.
    fn poll_environment(&mut self, dt: f32, platform: &dyn DesktopPlatform) {
        let started = Instant::now();
        let enabled = self.settings.environment.enabled;
        let privacy = self.settings.environment.privacy_mode;
        let interval = (self.settings.environment.update_interval_ms as f32 / 1000.0).clamp(0.25, 10.0);

        if !enabled || privacy || self.engine.is_paused() {
            // Drop any snapshot that completed while collection became inactive.
            while platform.take_environment_snapshot().is_some() {
                self.env_discarded = self.env_discarded.saturating_add(1);
            }
            // Poll promptly after re-enabling privacy-safe collection.
            self.env_poll_timer = interval;
        } else {
            // Submit the newest completed background capture, if the worker finished one.
            if let Some(snapshot) = platform.take_environment_snapshot() {
                self.env_submitted = self.env_submitted.saturating_add(1);
                self.engine.submit_environment_snapshot(snapshot);
            }
            self.env_poll_timer += dt;
            let due = self.env_poll_timer >= interval
                || (self.env_poll_timer >= 0.15 && platform.environment_event_pending());
            if due {
                self.env_poll_timer = 0.0;
                if platform.environment_collection_async() {
                    platform.request_environment_snapshot(&self.settings.environment);
                } else {
                    // Synchronous adapters (mock/fallback/non-Windows) capture inline.
                    let snapshot = platform.environment_snapshot(&self.settings.environment);
                    self.env_submitted = self.env_submitted.saturating_add(1);
                    self.engine.submit_environment_snapshot(snapshot);
                }
            }
        }

        let elapsed_us = started.elapsed().as_micros().min(u64::MAX as u128) as u64;
        self.env_poll_last_us = elapsed_us;
        self.env_poll_max_us = self.env_poll_max_us.max(elapsed_us);
        self.env_platform_stats = platform.environment_stats();
        self.env_diag_timer += dt;
        if self.env_diag_timer >= ENV_DIAGNOSTICS_INTERVAL_SECS {
            self.env_diag_timer = 0.0;
            let p = self.env_platform_stats;
            tracing::debug!(
                target: "environment",
                requests = p.requests,
                captures = p.captures,
                coalesced = p.coalesced,
                dropped = p.dropped,
                capture_us_last = p.last_capture_us,
                capture_us_max = p.max_capture_us,
                latency_us_last = p.last_latency_us,
                latency_us_max = p.max_latency_us,
                submitted = self.env_submitted,
                discarded = self.env_discarded,
                poll_us_last = self.env_poll_last_us,
                poll_us_max = self.env_poll_max_us,
                async_worker = platform.environment_collection_async(),
                "environment polling stats"
            );
        }
    }

    /// Current Environment Awareness polling diagnostics (load/latency counters).
    pub fn environment_diagnostics(&self) -> EnvironmentDiagnostics {
        EnvironmentDiagnostics {
            platform: self.env_platform_stats,
            submitted: self.env_submitted,
            discarded: self.env_discarded,
            last_poll_us: self.env_poll_last_us,
            max_poll_us: self.env_poll_max_us,
        }
    }

    /// True when open UI panels/menus/settings or an active item drag must suppress autonomous
    /// social initiatives of the character.
    pub fn social_ui_suppressed(&self) -> bool {
        self.ui.character_panel.is_some()
            || self.ui.settings.is_some()
            || self.ui.context_menu.is_some()
            || self.ui.drink_picker.is_some()
            || self.ui.move_mode_active()
            || self.engine.is_dragging()
    }

    fn sync_social_gate(&mut self) {
        let suppressed = self.social_ui_suppressed();
        self.engine.set_social_suppressed(suppressed);
    }

    /// Periodic housekeeping: UI toast timers, session heartbeat, event flush and autosave.
    pub fn tick(&mut self, dt: f32, platform: &dyn DesktopPlatform) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        // Local hour for the soft daily routine and UI/drag suppression for social initiatives.
        if self.local_hour_override.is_none() {
            self.engine.set_local_time(platform.local_hour());
        }
        self.sync_social_gate();
        self.ui.tick(dt);
        self.poll_environment(dt, platform);
        self.heartbeat_timer += dt;
        self.events_flush_timer += dt;
        self.autosave_timer += dt;
        if self.heartbeat_timer >= HEARTBEAT_INTERVAL_SECS {
            self.heartbeat_timer = 0.0;
            if let Some(st) = self.storage.as_mut() {
                if let Err(err) = st.heartbeat(now_unix()) {
                    tracing::warn!("session heartbeat failed: {err}");
                }
            }
        }
        if self.events_flush_timer >= EVENTS_FLUSH_INTERVAL_SECS {
            self.events_flush_timer = 0.0;
            self.flush_events();
        }
        if self.autosave_timer >= AUTOSAVE_INTERVAL_SECS {
            self.autosave_timer = 0.0;
            self.autosave();
        }
    }

    /// Opens the settings window on `tab`.
    pub fn open_settings(&mut self, tab: SettingsTab) {
        self.ui.open_settings(tab);
        self.sync_social_gate();
    }

    /// Saves the world (exit snapshot), prunes old event history, marks the session clean and
    /// writes settings. Idempotent: repeated calls (e.g. CloseRequested + Drop) do nothing.
    pub fn shutdown(&mut self) {
        if self.shut_down {
            return;
        }
        self.shut_down = true;
        let entries: Vec<EventLogEntry> = self.engine.log_since(self.last_flushed_seq);
        let save = self.engine.save_snapshot();
        if let Some(st) = self.storage.as_mut() {
            match st.save_world(&save, SaveKind::Exit, &entries) {
                Ok(()) => {
                    if let Some(seq) = entries.last().map(|e| e.seq) {
                        self.last_flushed_seq = seq;
                    }
                    tracing::info!("exit save written");
                }
                Err(err) => tracing::warn!("exit save failed: {err}"),
            }
            if let Err(err) = st.prune_events(DEFAULT_EVENT_HISTORY_LIMIT) {
                tracing::warn!("cannot prune event history: {err}");
            }
            if let Err(err) = st.end_session_clean(now_unix()) {
                tracing::warn!("cannot mark clean shutdown: {err}");
            }
        }
        self.persist_settings();
    }

    /// Ids of all currently spawned characters (spawn order).
    pub fn character_ids(&self) -> Vec<String> {
        util::character_entities(&self.engine.world)
            .into_iter()
            .filter_map(|e| {
                self.engine
                    .world
                    .get::<CharacterIdentity>(e)
                    .map(|i| i.instance_id.clone())
            })
            .collect()
    }

    /// The brain component of a character (test helper).
    pub fn brain_of(&self, instance_id: &str) -> Option<CharacterBrain> {
        let entity = util::character_by_instance(&self.engine.world, instance_id)?;
        self.engine.world.get::<CharacterBrain>(entity).cloned()
    }
}

/// Built-in UI sprite list re-exported for the renderer host.
pub fn builtin_ui_assets() -> &'static [(&'static str, &'static [u8])] {
    BUILTIN_UI_ASSETS
}
