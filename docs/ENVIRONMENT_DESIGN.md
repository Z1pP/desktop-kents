# Environment Awareness — проектирование

Подсистема восприятия окружения Windows для Desktop Kents. Реализована в этапах 0–6 ТЗ;
расширенное восприятие (UI Automation / OCR / Computer Vision, этап 7) намеренно не подключено
в базовой версии — предусмотрены только безопасные флаги настроек по умолчанию «выкл».

## 1. Архитектурный аудит (этап 0)

- **Platform**: `DesktopPlatform` (Win32-адаптер `WindowsPlatform`, `MockPlatform`,
  `FallbackPlatform`) — добавлены `environment_available`, `environment_snapshot(&settings)`,
  `environment_event_pending()`. Все Win32 API изолированы в
  `crates/desktop-kents-platform/src/windows_env.rs`.
- **Core**: data-driven `character.json` + `CharacterDefinition` + валидация; события
  `GameEvent`/`GameCommand` в Bevy ECS `Messages`; `WorldSave`/`CharacterSave` с версией и
  ленивым разбором; `GameSettings` со схемой и миграциями.
- **Engine**: один фиксированный шаг 60 Гц (`step_world`), 10-состояниевый FSM, взвешенный
  выбор действий с множителями (`personality`, `mood`, `relationship`, `habit`, `memory`,
  `routine`, `social`), `EventLog`, снимки мира, `renderer`-независимая сцена.
- **Characters**: общий `CharacterRegistry`; встроенный пак `characters/drunk-kent/`
  вкомпилирован, внешние паки data-only.
- **UI**: немедленный пиксельный UI, `UiData::collect` → `Ui::build`, `RegionId`/`UiAction`,
  вкладки настроек.
- **Storage**: SQLite WAL + JSON-зеркала, миграции схемы БД и payload снимков.

Вывод: подсистема строится как новый core-модуль моделей, новый platform-адаптер, новый
engine-модуль систем в существующем `step_world`, секция персонажа `environment`, вкладка
настроек «Окружение» и миграции `settings v4` / `WorldSave v3`. FSM и рендерер не переписаны.

## 2. Модели (`core/src/environment.rs`)

- `ApplicationCategory`: `development`, `browser`, `communication`, `gaming`, `media`, `office`,
  `file_manager`, `creative`, `education`, `system`, `unknown` (расширяемые ярлыки/метки).
- `WindowRect { x, y, width, height }` — физические пиксели виртуального экрана (мультимонитор,
  отрицательные координаты), методы `right/bottom/center/contains/intersects/clamp_to`.
- `WindowInfo`: `hwnd`, `pid`, `process_name`, `display_name`, `executable_path`, `title`,
  `rect`, `visible`, `minimized`, `maximized`, `fullscreen`, `active`, `system_window`.
- `EnvironmentSnapshot`: `available`, `captured_at_ms`, `windows`, `foreground_hwnd`,
  `idle_seconds` — сырой вход платформы, никогда не сохраняется.
- `ApplicationInfo`: `process_name`, `display_name`, `category`, `window_count`, `active`,
  `fullscreen`, `category_overridden`. Несколько окон одного процесса сворачиваются в одно
  приложение.
- `UserActivity`: `active`, `idle`, `away`, `unknown`.
- `EnvironmentContextKind`: `unknown`, `disabled`, `development`, `gaming`, `communication`,
  `media`, `office`, `creative`, `education`, `browsing`, `system_tools`, `frequent_switching`,
  `long_session`, `idle`, `away`.
- `EnvironmentContext` (ECS-ресурс): `enabled`, `privacy_mode`, `active_application`,
  `open_applications`, `user_activity`, `context_kind`, `idle_duration_seconds`,
  `active_application_duration_seconds`, `recent_application_switches`, `fullscreen_active`,
  `active_window_hwnd`, `active_window_rect`, `reactions_suppressed`, `captured_at_ms`.
- `EnvironmentSettings` (часть `GameSettings`): `enabled`, `privacy_mode`,
  `track_active_window`, `track_open_applications`, `track_user_activity`,
  `context_dialogue`, `dialogue_frequency` (`off/rare/normal/often`), `window_interaction`,
  `fullscreen_protection`, `ocr_enabled = false`, `computer_vision_enabled = false`,
  `category_enabled`, `applications: Vec<ApplicationRule>` (правило процесса: `display_name`,
  `category` override, `ignored`, `allow_interaction`), `update_interval_ms = 1000`,
  `idle_threshold_secs = 120`, `away_threshold_secs = 600`, `activity_hysteresis_secs = 10`,
  `frequent_switch_threshold = 6`, `frequent_switch_window_secs = 300`,
  `long_activity_threshold_minutes = 90`, `dialogue_delay_secs = 1.6`,
  `reaction_cooldown_secs = 45`, `window_interaction_duration_secs = [14, 26]`,
  `min_significance = 15.0`. Кулдауна автономного Window Interaction нет (поле
  `window_interaction_cooldown_secs` удалено; старые `settings.json` с ним загружаются —
  неизвестное поле игнорируется).
- `ApplicationRule`, `EnvironmentEvent` (10 вариантов), `EnvironmentEventRecord`
  (`timestamp_ms`, `significance`, `event`), `EnvironmentAggregate` (агрегированная история:
  секунды/сессии по категориям, посещения контекстов, переключения, события, возвраты, реплики,
  взаимодействия — без имён окон, заголовков и ввода).
- `CharacterEnvironmentProfile` — секция `environment` в `character.json`:
  `category_interest` (0..4), `context_modifiers` (контекст → состояние → множитель 0.4..2.0),
  `comment_chance_multiplier`, `window_interaction_interest`, `window_animations`
  (`sit/lie/peek/observe`).
- Компоненты: `WindowPose` (визуальная поза на окне: режим, HWND/процесс/прямоугольник,
  якорь, таймер позы, `pending_approach`, `manual_request`) и
  `EnvironmentReactionState` (кулдауны реплик/реакций, окно частоты за час, отложенная
  реплика `ScheduledComment`).

## 3. Platform (`crates/desktop-kents-platform`)

`WindowsEnvironmentMonitor` (Windows):

- **Win32 API**: `EnumWindows`, `GetForegroundWindow`, `GetWindowTextW/LengthW`,
  `GetClassNameW`, `GetWindowThreadProcessId`, `GetWindowRect`,
  `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_CLOAKED)`, `IsWindowVisible`,
  `IsIconic`, `GetWindowPlacement`, `GetWindowLongPtrW` (styles, tool/no-activate), `MonitorFromWindow`,
  `GetMonitorInfoW` (fullscreen = покрытие всего монитора), `GetLastInputInfo` + `GetTickCount`
  (только общее время бездействия, без перехвата клавиш), `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`
  + `QueryFullProcessImageNameW`, ToolHelp (`CreateToolhelp32Snapshot`, `Process32FirstW/NextW`)
  для имён процессов, `SetWinEventHook(EVENT_SYSTEM_FOREGROUND, MINIMIZE*, EVENT_OBJECT_CREATE…LOCATIONCHANGE)`
  + `UnhookWinEvent` — callback только выставляет atomic dirty-флаг для раннего опроса.
- **Фильтрация до чтения заголовка**: видимые, не tool/no-activate/слоёные helper-окна, не
  cloaked, не оболочка (`Progman`, `WorkerW`, `Shell_TrayWnd`, …), не собственный процесс,
  не исключённые/отключённые приложения. Заголовок читается только для прошедших фильтр и
  никуда не сохраняется/не логируется. Окна без заголовка отбрасываются. Свёрнутые окна
  остаются в списке (с restore-геометрией), но не активны.
- **Privacy/disabled**: при `privacy_mode` или `enabled = false` адаптер возвращает пустой
  snapshot, не обращаясь к ОС; хост дополнительно не вызывает опрос.
- **MockPlatform**: поля `environment_snapshot` + `environment_event_flag` для детерминированных
  тестов; `FallbackPlatform` возвращает недоступность. Хост ставит запрос не чаще
  `update_interval_ms` (1000 мс по умолчанию), с ранним срабатыванием по WinEvent-флагу (не чаще
  ~0.15 с), не в каждом кадре.
- **Фоновый воркер (производительность/устойчивость)**: Win32-сборка выполняется в отдельном
  потоке `desktop-kents-env`. Контракт `DesktopPlatform` расширен неблокирующими методами
  `environment_collection_async()`, `request_environment_snapshot(&settings)`,
  `take_environment_snapshot() -> Option<EnvironmentSnapshot>` и `environment_stats() ->
  EnvironmentPollStats`; синхронный `environment_snapshot(&settings)` сохранён для mock/fallback
  и прямых тестов. Воркер спит на condvar при простое (при паузе/привате/выключении запросы не
  ставятся, таймеров нет), объединяет ещё не начатые запросы (`coalesced`), хранит только
  последний готовый снимок (`dropped`), а `EnvEvent`-hook остаётся на потоке с message loop
  (winit) и лишь выставляет atomic dirty-флаг. `EnvironmentPollStats` измеряет число
  запросов/захватов/объединений/потерь, `last/max_capture_us` (стоимость сбора) и
  `last/max_latency_us` (запрос → готовый снимок). `Drop` монитора выставляет `shutdown`,
  будит condvar и делает `join` потока.
- **UWP и elevated-приложения**: окна `ApplicationFrameHost.exe` разрешаются в реальный процесс
  UWP-приложения через дочернее окно класса `Windows.UI.Core.CoreWindow` (`EnumChildWindows`):
  классификация, игнор-лист и события относятся к настоящему приложению, а не к shell-хосту.
  Если `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` отклонён (elevated/protected процесс),
  путь недоступен, но имя берётся из ToolHelp-таблицы (`resolve_process_identity`): приложение
  продолжает наблюдаться и классифицироваться по имени, теряется только path-подсказка.
- **Мультимонитор и DPI**: координаты — физические пиксели (per-monitor DPI awareness
  выставляется winit до создания платформы); `compute_window_anchor` проверяет отдельные
  рабочие области (`WorldGeometry::monitors()`), а не только union bounds, поэтому при
  смещённых/составных мониторах спрайт не попадает над не-экраном или в разрыв между
  мониторами; `release_window_pose` использует `monitor_index_near`/`floor_y_at_point`, чтобы
  вернуть персонажа на пол монитора насеста. Требуемое место над окном считается через `geo.px`
  (масштаб персонажа × DPI-уровень).

## 4. Engine (`engine/src/environment.rs`)

**Порядок `step_world`:**

```
command_system → timers_system → environment_system → observation_system → mood_system →
memory_system (1 с) → habits_system (5 с) → environment_reaction_system → passive_system →
drink_queue_system → needs_system → social_initiative_system → behavior_system →
movement_system → window_interaction_system → drinking_system → item_physics_system →
transient_system → refresh_hover → event_log_system
```

- `GameWorld::submit_environment_snapshot(snapshot)` кладёт снимок в ограниченную очередь
  (`EnvironmentInputBuffer`, до 8, вытесняются старые); `environment_system` разбирает очередь
  на ближайшем фиксированном шаге. Снимки не сохраняются.
- **Нормализация**: фильтр (`window_is_analyzable`, `settings.is_excluded`), группировка по
  `process_key`, классификация `settings.classify` (встроенная таблица `BUILTIN_APPLICATION_RULES`
  + пользовательские override), определение активного приложения (не свёрнуто), полного экрана,
  открытых/закрытых приложений, смены активного процесса. Смена окон внутри одного процесса —
  без события `ForegroundChanged`.
- **События**: `ApplicationOpened` (25–40), `ApplicationClosed` (25; подавляется, если
  приложение стало исключённым), `ForegroundChanged` (35 для первого, 38 межкатегорийное,
  65 Development↔Gaming, 10 внутри категории — по умолчанию отфильтровывается),
  `ApplicationCategoryChanged` (30), `FullscreenStarted` (65), `FullscreenEnded` (45),
  `UserBecameActive` (30 / 80 после Away), `UserBecameIdle` (35), `UserBecameAway` (75),
  `ContextChanged` (0–80, `context_transition_significance`). Порог `min_significance`,
  дедупликация по `kind|identity` в окне 500 мс (timestamp снимка), `total_events` в агрегате.
  События пишутся в `EventLog` как `GameEvent::EnvironmentEvent(record)`.
- **Активность**: `classify_activity(idle, previous, settings)` — пороги `idle/a` и
  `away/a`; гистерезис `activity_hysteresis_secs` применяется при восстановлении
  (`Idle→Active`, `Away→Idle/Active`). Бездействие — из `GetLastInputInfo`; ввод не собирается.
- **Контекст**: `compute_context_kind` — приоритет `Away > Idle > FrequentSwitching (≥ N
  переключений в скользящем окне) > LongSession (непрерывная работа ≥ M минут) > категория
  активного приложения`. Переключения и длительности считаются по мировому времени движка,
  поэтому детерминированы; `EnvironmentEventRecord.timestamp_ms` — метка снимка.
- **Агрегат**: секунды по категориям (дробные секунды накапливаются в трекере, в снапшот идут
  целые), сессии категорий, посещения контекстов, переключения, события, возвраты, реплики,
  взаимодействия. Сохраняется в `WorldSave.environment` (v3); живые окна/контекст не сохраняются.
- **Privacy/disabled**: трекер сбрасывает live-состояние (агрегат сохраняется), контекст
  помечается `privacy_mode`/`Disabled`, все активные позы снимаются, отложенные реплики
  отменяются, новые события не эмитятся; опрос платформы хостом остановлен.
- **Модификаторы поведения**: `behavior_factor(def, context, settings, state, pending_approach)`
  = мягкий `context_modifiers` из профиля персонажа (attenuated by `category_interest`, clamp
  0.75..1.35) или 1.0 при disabled/privacy/подавлении; плюс буст `Walking` ×6 при
  `pending_approach`. В `choose_action` добавляется множитель `environment` в
  `WeightFactors`/`CandidateTrace`; потребности, настроение, отношения, привычки, память и
  личность умножаются как раньше — потребности имеют приоритет, env-фактор слабый.
- **Реакции**: `environment_reaction_system` берёт самый значимый `pending_reaction` шага.
  - Наблюдение `Observation::EnvironmentContext` (троттлинг `reaction_cooldown_secs`, кроме
    возврата/долгой сессии) → `observation_system` применяет реакцию настроения
    (`env_development`, `env_gaming`, `env_communication`, `env_media`, `env_office`,
    `env_creative`, `env_learning`, `env_other`, `env_long_work`, `env_return`, `env_idle`,
    `env_away`; `trait_influence` масштабирует реакцию чертами) и создаёт реальное
    воспоминание `MemoryType::Environment` (только для значимых/обобщённых контекстов, с
    учётом лимитов/затухания памяти).
  - **Контекстные реплики**: вероятность `comment_chance(profile, personality, mood,
    relationship, event, frequency)` зависит от частоты, интереса категории, любопытства/
    игривости/общительности/привязанности, настроения и отношений; при успехе создаётся
    отложенная `ScheduledComment` (задержка `dialogue_delay_secs`), отменяемая при смене
    контекста/подавлении/привате. По истечении задержки `say` вызывается для фразовой категории
    `env_*` (или `env_generic`), с антиповтором/правилами диалога; кулдаун частоты и лимит
    реплик за скользящий час не дают спамить. Во время Idle/Away реплики не произносятся;
    возврат после Away комментируется отдельно (`env_return`).
- **Window Interaction** (визуально, только оверлей):
  - `compute_window_anchor(geo, sprite_w, sprite_h, rect, mode)` — позиции над верхней границей
    (`SitOnTop`, `LieOnTop`, `PeekFromSide`, `Observe`; спрайт целиком выше окна, не перекрывает
    контент) и на полу рядом (`StandNear`); учитывает границы рабочего пространства, несколько
    мониторов/отрицательные координаты, DPI-масштаб спрайта; при отсутствии места сверху
    выбирается `StandNear`.
  - `request_window_interaction(entity, mode, manual)` проверяет настройки, приватность,
    fullscreen-protection, активное окно, `interaction_allowed` процесса, состояние
    `Idle/Walking`; manual задаёт режим напрямую (без случайного выбора), но не обходит
    разрешения. Выбор режима —
    взвешенный по личности (лень → `LieOnTop`, игривость/озорство → `PeekFromSide`,
    любопытство → `Observe`), через `RngRes`.
  - `WindowPose.pending_approach` лишь усиливает вес `Walking` — FSM сам выбирает действие;
    `start_action` для `Walking` вызывает `take_window_approach_target` и ставит цель
    `WalkPurpose::WindowPerch`; `movement_system` ведёт персонажа к окну, по прибытии
    `activate_window_pose` поднимает на якорь и включает визуальную позу; `window_interaction_system`
    следует за перемещением/изменением размера окна, снимает позу при сворачивании/закрытии/
    полноэкранном режиме/скрытии/смене настроек и возвращает на пол, поддерживает только таймер
    позы (`window_interaction_duration_secs`, по умолчанию 14–26 с); кулдауна после позы нет.
    `scene.rs` подменяет клип на `window_animations` (по умолчанию существующие
    `sit`, `lying`, `interacting`, `idle`). Реальные окна не двигаются и не изменяются.
  - **Живость без кулдауна**: как только персонаж в `Idle`, не занят напитком/перерывом, UI не
    подавляет инициативы, активное окно разрешено и реакции не подавлены, на каждом фиксированном
    шаге (60 Гц) разыгрывается вероятность `WINDOW_INTERACTION_BASE_CHANCE (0.02) *
    window_interaction_interest * interest(category) * curiosity * playful`, clamp `0..0.25`.
    Для типичного профиля это ожидание ~0.5–2 с (персонаж замечает окно почти сразу после
    запуска/освобождения); при неудачном броске попытка повторяется на следующем шаге, без
    таймера-кулдауна. После окончания позы (или смены активного окна) он может снова подойти
    сразу, как только окажется в `Idle`. Персонажи с низким `window_interaction_interest`/интересом
    к категории делают это реже.
- **Аллокации на шаг**: `environment_system` и `environment_reaction_system` работают с
  `EnvironmentTracker` через `World::resource_scope` (без клонирования карт/очередей каждый
  фиксированный шаг); `write_context` обновляет ресурс `EnvironmentContext` на месте и
  клонирует список приложений только при его фактическом изменении; `window_interaction_system`
  копирует из контекста только нужные поля. Это снижает нагрузку 60 Гц цикла в спокойном
  состоянии (без новых снимков окружения).
- **Детерминизм**: никаких `SystemTime`/случайности вне `RngRes`; последовательность
  `EnvironmentSnapshot` (или `GameCommand::WindowInteraction`) полностью воспроизводит
  контекст, события, реплики и позы (тест `environment_replay_is_deterministic_for_same_seed_and_inputs`).
- **Команда** `GameCommand::WindowInteraction { instance_id, mode }` и API
  `GameWorld::{submit_environment_snapshot, environment_context, environment_aggregate,
  request_window_interaction}`.

## 5. Персонаж (`characters/drunk-kent/character.json`)

Секция `environment`: интересы (development 1.25, gaming 1.4, communication 1.15, creative 1.2,
media 1.15 и т.д.), `comment_chance_multiplier 1.0`, `window_interaction_interest 1.0`,
`window_animations {sit, lie, peek, observe}`; `context_modifiers` — дефолтный профиль ядра
(Development → Working 1.18; Gaming → Playing 1.16, Walking 1.08; Communication → Begging/
Playing 1.08; Media → Resting 1.12; Idle/Away → сон/отдых/игра и т.д.).
Фразы `env_*` (15 категорий, русские реплики из ТЗ) и 4 правила диалога (`env_game_happy`,
`env_dev_friend`, `env_return_friend`, `env_long_work_care`). Генератор `tools/gen_assets.py`
синхронизирован с `character.json`.

## 6. Хранилище, настройки, миграции

- `GameSettings` schema **v4**: добавлено `environment: EnvironmentSettings` (serde default);
  `migrated()` поднимает v1/v2/v3 → v4; OCR/CV/Privacy по умолчанию выключены. `settings.json`
  и SQLite `settings` сохраняют весь блок, включая правила/исключения.
- `WorldSave` format **v3**: необязательное `environment: Option<Value>` (агрегат).
  `storage/src/migrate.rs`: `v2 → v3` добавляет `format_version = 3` и `environment = null`;
  цепочка `v0 → v1 → v2 → v3` работает; v1/v2 снимки загружаются без потерь.
  `snapshot.rs` сериализует агрегат канонически, при загрузке разбирает лениво
  (`load_environment_aggregate`), повреждённое поле → пустой агрегат, мир/персонажи/предметы
  сохраняются; live-состояние окон/контекст/позы не сохраняются.
- Privacy Mode не удаляет настройки и агрегат; после выключения сбор начинается заново.

## 7. UI

- Вкладка настроек **«Окружение»** (`SettingsTab::Environment`, 6 вкладок):
  - страница «Основное»: 10 переключателей (Enable Awareness, Privacy Mode, Track Active
    Window, Track Open Applications, Track User Activity, Context Dialogue, Window Interaction,
    Fullscreen Protection, OCR, Computer Vision), частота контекстных реплик (Выкл/Редко/Обычно/
    Часто), пороги бездействия/отсутствия (шаг 30/60 с) и долгой работы (шаг 15 мин),
    предупреждение о приватности/выключении;
  - страница «Приложения»: 11 чипов категорий (вкл/выкл), строка текущего контекста, список
    открытых приложений + правил пользователя с кнопками «Игнор/Вернуть», цикл категории
    (None → Development → … → Unknown → None), «Окно» (разрешение визуального взаимодействия).
  - Все действия идут через `UiAction::SettingsChanged` → `AppState::update_settings` →
    сохранение в SQLite/JSON. `UiData` содержит `EnvironmentContext`; регионы
    `EnvPage/EnvToggle/EnvDialogueFrequency/EnvCategory/EnvIgnoreApp/EnvCycleAppCategory/
    EnvToggleAppInteraction/EnvIdle*/EnvAway*/EnvLong*`. При 2x UI раскладка уплотняется.
- `AppState::poll_environment` — неблокирующая часть в `tick`: забирает готовый снимок
  (`take_environment_snapshot`) и ставит запрос (`request_environment_snapshot`) по
  `update_interval_ms` (1 с) или раннему WinEvent-hint (дебаунс 0.15 с); Win32-вызовы идут в
  фоновом воркере платформы. При `privacy_mode`/`enabled = false`/паузе запросы не ставятся, а
  готовые/гонные снимки отбрасываются (`discarded`). Счётчики
  `AppState::environment_diagnostics()` (`platform: EnvironmentPollStats`, `submitted`,
  `discarded`, `last_poll_us`, `max_poll_us`) доступны тестам и диагностике; при
  `RUST_LOG=warn,environment=debug` раз в 10 с пишется строка `environment polling stats`
  (requests, captures, coalesced, dropped, capture/latency µs, submitted, discarded, poll µs,
  async_worker).

## 8. Приватность и ограничения базовой версии

- Не собираются: содержимое клавиатурного ввода, буфер обмена, текст переписок, пароли,
  скриншоты, заголовки окон в историю/события/сохранения. Заголовок читается только для
  фильтрации пустых helper-окон и не покидает `WindowInfo` снимка.
- Настройки OCR/Computer Vision присутствуют как разрешающие флаги (по умолчанию выключены),
  но соответствующие модули в первую версию не входят; сетевых/облачных вызовов нет.
- UI Automation (этап 7), OCR, Computer Vision, анализ содержимого экрана не реализованы и не
  блокируют базовую функциональность.
- Фоновый воркер платформы снимает Win32-нагрузку с кадра: на живом Release-замере сбор
  снимка занимает ~6.9–8.6 мс в фоне, а host-side `poll_environment` — ≤ 12 µs. Синхронный
  `environment_snapshot` остаётся для mock/fallback/тестов. UI Automation (этап 7), OCR и
  Computer Vision по-прежнему не подключены.
- Автономное взаимодействие с окнами зависит от выбора `Walking` существующим FSM; если
  персонаж занят другим состоянием, запрос отменяется/повторяется позже (анти-назойливость).
