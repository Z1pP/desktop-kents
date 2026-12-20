# Environment Awareness — отчёт о реализации

**Подсистема:** Kent's World Awareness (восприятие окружения Windows)
**Объём:** этапы 0–6 ТЗ; этап 7 (UI Automation / OCR / Computer Vision) — только
выключенные по умолчанию флаги настроек, без подключения модулей.
**Статус:** реализовано и проверено; `cargo test --workspace` — **262 теста, 0 ошибок** (этап 0–6 + дополнение по производительности §12 + живость Window Interaction §13).

---

## 1. Что было изучено в существующем проекте (этап 0 — аудит)

- **Platform**: `DesktopPlatform` (`windows.rs` — Win32-адаптер, `mock.rs`, `fallback.rs`),
  работа с окнами оверлея (`WS_EX_LAYERED`, `WS_EX_TRANSPARENT`, `WS_EX_TOOLWINDOW`,
  `WS_EX_NOACTIVATE`), DPI/monitor-геометрия, `SystemParametersInfoW`, `GetCursorPos`,
  `GetAsyncKeyState`, авто-запуск через реестр.
- **Core**: data-driven `CharacterDefinition`/`CharacterPack`, секции `personality`, `mood`,
  `social`, `memory`, `habits`, `dialogue`, `behavior`, `phrases`; `CharacterState` (10
  состояний), `WalkPurpose`, `CharacterBrain`, `CharacterHidden`; `GameEvent`/`GameCommand`
  через Bevy `Messages`; `GameSettings` со схемой и миграциями; `WorldSave`/`CharacterSave`.
- **Engine**: единый фиксированный шаг 60 Гц (`step_world`), порядок систем, `RngRes`,
  `WorldClock`, `EventLog`; `behavior::choose_action` (взвешенный выбор с `WeightFactors`,
  `CandidateTrace`, условиями и кулдаунами); FSM-переходы `start_action`/`finish_walk_to_idle`;
  `movement_system` (ходьба к цели, приклеивание к полу, `WalkPurpose::BreakOffer/FetchDrink`);
  `personality` (наблюдения, настроение, память, привычки, социальные инициативы, диалекты,
  `say`, антиповтор, кулдауны); `scene.rs` (выбор анимационного клипа, `DrawList`).
- **Characters**: `characters/drunk-kent/character.json` и `tools/gen_assets.py`; 16 анимаций,
  существующие клипы `sit`, `lying`, `interacting`, `idle`; валидатор секций в `characters.rs`.
- **UI**: немедленный пиксельный UI (`UiData::collect` → `Ui::build`), `RegionId`/`UiAction`,
  `SettingsView`, 5 вкладок настроек, `FrameBuilder` (тумблеры `toggle`, опции `option`,
  сепараторы, усечение текста, компактная раскладка при 2x `ui_scale`), тосты.
- **Storage**: SQLite WAL + JSON-зеркала, `migrate.rs` (цепочка `v0 → v1 → v2`), ленивый разбор
  необязательных полей снимка (`lenient_value`), миграции настроек в `GameSettings::migrated`.
- **App**: `AppState::tick`, фиксированные таймеры, автосохранение, `update_settings`,
  маршрутизация UI-действий, `MockPlatform` в тестах, `tools/qa_drive.ps1` и
  `tools/check_companion.py`.

Вывод аудита: подсистема строится без изменения FSM и рендерера — новый core-модуль моделей,
новый platform-адаптер, новый engine-модуль систем в существующем `step_world`, секция
персонажа `environment`, 6-я вкладка настроек и миграции `settings v4` / `WorldSave v3`.

---

## 2. Добавленные файлы

| Файл | Назначение |
|---|---|
| `crates/desktop-kents-core/src/environment.rs` | Модели (`ApplicationCategory`, `WindowRect`, `WindowInfo`, `EnvironmentSnapshot`, `ApplicationInfo`, `UserActivity`, `EnvironmentContextKind`, `EnvironmentContext`, `EnvironmentSettings`, `ApplicationRule`, `EnvironmentEvent`, `EnvironmentEventRecord`, `EnvironmentAggregate`, `CharacterEnvironmentProfile`, `ScheduledComment`), компоненты `WindowPose`/`EnvironmentReactionState`, встроенная таблица классификации `BUILTIN_APPLICATION_RULES`, валидация секции `environment`; 7 unit-тестов. |
| `crates/desktop-kents-platform/src/windows_env.rs` | Windows-бэкенд `WindowsEnvironmentMonitor`: перечисление/фильтрация окон, процессы, foreground, геометрия, fullscreen, idle, WinEvent-хук; 2 теста (включая реальный снимок). |
| `crates/desktop-kents-engine/src/environment.rs` | `environment_system`, `environment_reaction_system`, `window_interaction_system`, `compute_window_anchor`, `classify_activity`, `compute_context_kind`, `context_transition_significance`, `behavior_factor`, `comment_chance`, `request_window_interaction`, `take_window_approach_target`, `activate_window_pose`, `release_window_pose`; 4 unit-теста. |
| `docs/ENVIRONMENT_DESIGN.md` | Проектирование подсистемы: модели, API, порядок ECS-систем, приватность, ограничения. |
| `docs/ENVIRONMENT_REPORT.md` | Этот отчёт. |

---

## 3. Изменённые файлы

**Ядро (`crates/desktop-kents-core/src`)**
- `lib.rs` — модуль `environment`, реэкспорт типов.
- `settings.rs` — схема **v4**, поле `GameSettings.environment`, миграция v1–v3 → v4,
  `sanitized()`; тест миграции v3→v4.
- `characters.rs` — секция `environment` в `CharacterDefinition`, вызов валидации профиля.
- `events.rs` — `GameEvent::EnvironmentEvent(EnvironmentEventRecord)`,
  `GameCommand::WindowInteraction { instance_id, mode }`, `kind()`/`message_ru()`/`to_json_value()`.
- `save.rs` — формат снимка **v3**, необязательное поле `WorldSave.environment`.
- `components.rs` — `WalkPurpose::WindowPerch`.
- `personality.rs` — `MemoryType::Environment` и реакции настроения `env_*`
  (`env_development`, `env_gaming`, `env_communication`, `env_media`, `env_office`,
  `env_creative`, `env_learning`, `env_other`, `env_long_work`, `env_return`, `env_idle`,
  `env_away`).

**Platform (`crates/desktop-kents-platform/src`)**
- `lib.rs` — методы `DesktopPlatform::{environment_available, environment_snapshot, environment_event_pending}`
  с безопасными реализациями по умолчанию; модуль `windows_env`.
- `windows.rs` — `WindowsPlatform` держит `Arc<WindowsEnvironmentMonitor>` и делегирует
  оконный/activity-бэкенд; `environment_available() == true`.
- `mock.rs` — поля `environment_snapshot`, `environment_event_flag` и их реализация для
  детерминированных тестов.

**Движок (`crates/desktop-kents-engine/src`)**
- `lib.rs` — ресурсы `EnvironmentInputBuffer`, `EnvironmentTracker`, `EnvironmentContext`;
  API `GameWorld::{submit_environment_snapshot, environment_context, environment_aggregate,
  request_window_interaction}`; снятие поз при изменении геометрии.
- `step.rs` — интеграция систем в существующий порядок шага.
- `behavior.rs` — множитель `WeightFactors.environment`/`CandidateTrace.environment`, буст
  `Walking` при `pending_approach`, цель `WindowPerch` в `start_action`, завершение/таймаут
  `WindowPerch`, пропуск приклеивания к полу для персонажа на окне.
- `personality.rs` — `Observation::EnvironmentContext` (настроение + воспоминание
  `MemoryType::Environment`), сброс env-состояния при сбросе истории.
- `commands.rs` — обработка `WindowInteraction`, спавн с компонентами `WindowPose` и
  `EnvironmentReactionState`.
- `snapshot.rs` — сохранение/загрузка агрегата `environment`, ленивый разбор, свежие
  live-компоненты при загрузке.
- `scene.rs` — подмена анимационного клипа для визуальных поз окна (`window_animations`).
- `tests.rs` — 12 интеграционных/сквозных тестов Environment Awareness и Window Interaction.

**UI (`crates/desktop-kents-ui`)**
- `frame.rs` — `SettingsTab::Environment` («Окружение», 6 вкладок), `EnvToggleKind`,
  регионы `EnvPage`, `EnvToggle`, `EnvDialogueFrequency`, `EnvCategory`, `EnvIgnoreApp`,
  `EnvCycleAppCategory`, `EnvToggleAppInteraction`, `EnvIdle*`, `EnvAway*`, `EnvLong*`.
- `settings.rs` — две страницы вкладки («Основное» и «Приложения»), тумблеры, частота реплик,
  пороги, чипы категорий, список приложений, цвета событий окружения в истории.
- `data.rs` — `UiData.environment`.
- `lib.rs` — обработка env-регионов (изменение настроек, тосты).
- `tests/ui.rs` — 2 новых UI-теста (вкладка/управление и компактная 2x-раскладка).

**Приложение (`app/desktop-kents-app`)**
- `src/runtime.rs` — `AppState::poll_environment` (интервал `update_interval_ms` или
  WinEvent-hint с дебаунсом 0.15 с; пропуск при паузе/привате/выключении).
- `tests/runtime.rs` — 2 теста (опрос/приватность/пауза; сохранение агрегата между запусками).

**Хранилище (`crates/desktop-kents-storage`)**
- `src/migrate.rs` — `migrate_v2_to_v3`.
- `tests/storage.rs` — 2 теста (миграция v2→v3; агрегированная история без имён и
  устойчивость к повреждённому полю).

**Приёмочные тесты (`tests`)**
- `tests/src/acceptance.rs` — 8 новых тестов: сценарии 1–10 ТЗ и сквозной Window Interaction.

**Контент и генератор**
- `characters/drunk-kent/character.json` — секция `environment`, 15 фразовых категорий `env_*`,
  4 правила диалога (`env_game_happy`, `env_dev_friend`, `env_return_friend`,
  `env_long_work_care`), всего 16 правил.
- `tools/gen_assets.py` — синхронизирован с `character.json` (генератор и файл совпадают).

**Сборка и документация**
- `Cargo.toml` — фичи `windows-sys`: `Win32_System_Threading`,
  `Win32_System_Diagnostics_ToolHelp`, `Win32_UI_Accessibility` (и ранее
  `Win32_System_SystemInformation`).
- `README.md`, `docs/ARCHITECTURE.md`, `docs/CHARACTER_FORMAT.md`, `docs/STORAGE.md`,
  `docs/TESTING.md`, `docs/SPEC_COMPLIANCE.md`, `docs/REVIEW_BRIEF.md`.

---

## 4. Принятые архитектурные решения

1. **Изоляция ОС в platform.** Все Win32-вызовы находятся в `windows_env.rs`; ядро и движок
   работают только с нормализованным `EnvironmentSnapshot` и не зависят от Windows API.
   `MockPlatform` подаёт те же снимки детерминированно.
2. **Без нового FSM и второго цикла обновления.** `environment_system` и
   `environment_reaction_system` встроены в существующий `step_world`; `window_interaction_system`
   работает после `movement_system`. Никаких собственных таймеров/потоков FSM.
3. **Мягкие модификаторы только через существующий выбор поведения.** `behavior_factor`
   вычисляет множитель из `CharacterEnvironmentProfile::context_modifiers` (с учётом интереса
   к категории, кламп `0.75..=1.35`); он добавляется в `WeightFactors.environment` и
   `CandidateTrace.environment`. Потребности, настроение, отношения, привычки и память
   продолжают перемножаться как раньше — потребности имеют приоритет.
4. **События как наблюдения, а не команды.** `EnvironmentEvent` попадает в `EventLog` и в
   `pending_reactions`; реакции (настроение, память, отложенные реплики) принимаются системами
   персонажа с учётом личности, настроения, отношений, кулдаунов и анти-спама. Событие открытия
   приложения не запускает анимацию напрямую.
5. **Privacy Mode / отключение / исключения на двух уровнях.** Хост не опрашивает платформу при
   `privacy_mode`, `enabled = false` или паузе; адаптер не обращается к ОС и не читает заголовки
   исключённых/отключённых приложений; движок дополнительно фильтрует `settings.is_excluded`,
   сбрасывает live-состояние и отменяет отложенные реакции, сохраняя агрегат истории.
6. **Классификация — данные, а не логика персонажа.** Встроенная таблица процессов
   (`BUILTIN_APPLICATION_RULES`) расширяется без изменения кода; пользовательские правила
   (override категории, игнор, разрешение взаимодействия) имеют приоритет. Персонаж задаёт
   только интересы/модификаторы/анимации в `character.json`.
7. **Window Interaction — только оверлей.** Реальные окна не перемещаются и не изменяются;
   вычисляются якоря над верхней границей (спрайт целиком выше окна, не перекрывает контент) или
   на полу рядом; поза следует за перемещением/размером окна и снимается при сворачивании,
   закрытии, скрытии, полноэкранном режиме, смене настроек или истечении таймера. Подход
   использует существующий FSM: `pending_approach` лишь усиливает вес `Walking` (×6), а
   `start_action` ставит `WalkPurpose::WindowPerch`. Кулдауна автономного Window Interaction нет:
   в `Idle` вероятность попытки разыгрывается на каждом шаге (`0.02 × window_interaction_interest ×
   interest × curiosity × playful`, clamp `0..0.25`), поэтому Кент замечает окно вскоре после
   запуска и после окончания позы (§13).
8. **Детерминизм.** Вся случайность — через `RngRes`; временные метки событий берутся из
   снимка, длительности/переключения — из `WorldClock`. Одинаковый seed и последовательность
   снимков дают одинаковые события, контекст и состояние FSM.
9. **Ограниченная память и трафик.** Очередь снимков ограничена 8, `recent_events` — 64,
   `switch_times` — окном частых переключений, `pending_reactions` — 16; агрегат хранит только
   обезличенные счётчики и секунды по категориям/контекстам. Заголовки окон, HWND, процессы,
   ввод и экран в сохранения не попадают.
10. **Версионирование.** Настройки — `SETTINGS_SCHEMA_VERSION = 4`,
    снимок мира — `SAVE_FORMAT_VERSION = 3`; старые версии поднимаются миграциями.

---

## 5. Использованные Windows API

| API | Назначение |
|---|---|
| `EnumWindows` | Перечисление top-level окон. |
| `GetForegroundWindow` | Активное окно. |
| `GetWindowTextW` / `GetWindowTextLengthW` | Заголовок окна — только для окон, прошедших фильтр (не для исключённых/отключённых); не логируется и не сохраняется. |
| `GetClassNameW` | Отсев оболочки (`Progman`, `WorkerW`, `Shell_TrayWnd`, `Shell_SecondaryTrayWnd`, `Button`). |
| `GetWindowThreadProcessId` | PID окна. |
| `IsWindowVisible`, `IsIconic` | Видимость и свёрнутость. |
| `GetWindowRect`, `GetWindowPlacement` | Геометрия окна (для свёрнутых — restore-позиция; maximized — `showCmd == 3`). |
| `DwmGetWindowAttribute` (`DWMWA_EXTENDED_FRAME_BOUNDS`, `DWMWA_CLOAKED`) | Точные видимые границы и отсев cloaked-окон. |
| `GetWindowLongPtrW` (`GWL_EXSTYLE`, `GWL_STYLE`) | Отсев tool/no-activate окон, layered-стиль. |
| `MonitorFromWindow`, `GetMonitorInfoW` | Определение полноэкранного окна (покрытие монитора). |
| `GetLastInputInfo` + `GetTickCount` | Секунды с последнего ввода (общее бездействие; сами нажатия не читаются). |
| `OpenProcess` (`PROCESS_QUERY_LIMITED_INFORMATION`), `QueryFullProcessImageNameW` | Путь к исполняемому файлу процесса. |
| `CreateToolhelp32Snapshot` (`TH32CS_SNAPPROCESS`), `Process32FirstW`/`Process32NextW`, `CloseHandle` | Имена процессов как fallback. |
| `SetWinEventHook` / `UnhookWinEvent` | `EVENT_SYSTEM_FOREGROUND`, `EVENT_SYSTEM_MINIMIZESTART/END`, `EVENT_OBJECT_CREATE…LOCATIONCHANGE` — callback только выставляет atomic dirty-флаг для раннего опроса. |

Приватность: клавиатурный ввод, буфер обмена, содержимое экрана, тексты сообщений и сеть не
используются; внешних/облачных вызовов и LLM нет.

---

## 6. Интеграция с ECS

**Порядок `step_world` (добавленные системы выделены):**

```
command_system → timers_system → environment_system → observation_system → mood_system →
memory_system → habits_system → environment_reaction_system → passive_system →
drink_queue_system → needs_system → social_initiative_system → behavior_system →
movement_system → window_interaction_system → drinking_system → item_physics_system →
transient_system → refresh_hover → event_log_system
```

**Ресурсы и компоненты**
- Ресурсы: `EnvironmentInputBuffer` (очередь снимков), `EnvironmentTracker` (live-анализ +
  агрегат), `EnvironmentContext` (единый контекст для систем/UI/тестов).
- Компоненты персонажа: `WindowPose` (поза/цель/якорь/кулдаун/`pending_approach`) и
  `EnvironmentReactionState` (кулдауны реплик/реакций, скользящее окно часа, отложенная
  реплика). Создаются при спавне и загрузке, не сохраняются.
- События: `GameEvent::EnvironmentEvent(EnvironmentEventRecord { timestamp_ms, significance,
  event })` — 10 видов: `ApplicationOpened`, `ApplicationClosed`, `ForegroundChanged`,
  `ApplicationCategoryChanged`, `UserBecameIdle`, `UserBecameActive`, `UserBecameAway`,
  `FullscreenStarted`, `FullscreenEnded`, `ContextChanged`.
- Команда: `GameCommand::WindowInteraction { instance_id, mode }` → `request_window_interaction`.
- API движка: `GameWorld::submit_environment_snapshot`, `environment_context`,
  `environment_aggregate`, `request_window_interaction`.

**Поток данных**
1. `AppState::poll_environment` в `tick` раз в `update_interval_ms` (по умолчанию 1000 мс) или
   раньше по WinEvent-hint (дебаунс 0.15 с) ставит неблокирующий запрос
   `platform.request_environment_snapshot(&settings)`, забирает готовый
   `platform.take_environment_snapshot()` и передаёт его в
   `engine.submit_environment_snapshot`; Win32-сборка выполняется в фоновом воркере платформы
   (`environment_collection_async() == true`), синхронный `environment_snapshot` используется
   mock/fallback-адаптерами и тестами.
2. `environment_system` разбирает очередь: фильтрует, группирует окна по процессу,
   классифицирует, определяет активное приложение, fullscreen, открытые/закрытые приложения,
   активность с гистерезисом, контекст (приоритет `Away > Idle > FrequentSwitching >
   LongSession > базовая категория`), значимость, дедупликацию 500 мс и порог
   `min_significance`, обновляет `EnvironmentContext` и `EnvironmentTracker`.
3. `environment_reaction_system` по наиболее значимому событию шага планирует отложенную
   отменяемую реплику (вероятность зависит от частоты, интереса категории, любопытства/
   игривости/общительности/привязанности, настроения и отношений) и ставит наблюдение
   `Observation::EnvironmentContext` → `observation_system` применяет реакцию настроения и
   создаёт воспоминание `MemoryType::Environment` только для значимых/обобщённых контекстов
   (возврат после отсутствия, долгая сессия, значимая смена контекста).
4. `behavior_system` при выборе действия получает `behavior_factor` (мягкий env-множитель и
   буст `Walking` при `pending_approach`). `movement_system` ведёт персонажа к якорю окна,
   по прибытии `activate_window_pose` включает визуальную позу; `window_interaction_system`
   поддерживает её актуальность/таймер/кулдаун и снимает при необходимости.
5. `event_log_system` пишет события в `EventLog`; приложение сохраняет их в SQLite и при
   необходимости показывает в истории UI.

---

## 7. Добавленные тесты (+40 на этапе 0–6; всего после дополнений — 262)

### Unit / интеграционные по крейтам
- **`desktop-kents-core` (52, +9 с дополнением §12):** 7 тестов `environment::tests`
  (`builtin_classification_and_unknown_apps`,
  `user_rules_override_builtin_and_can_ignore_or_block_interaction`,
  `settings_sanitize_clamps_thresholds_and_keeps_all_categories`,
  `snapshot_collapses_foreground_and_window_geometry_helpers_work`,
  `profile_modifiers_are_soft_and_interest_scaled`,
  `dialogue_frequency_tunings_progress_monotonically`,
  `context_phrase_categories_and_events_are_defined`) + миграция настроек v3→v4
  (`environment_settings_survive_v3_to_v4_migration_and_sanitize`).
- **`desktop-kents-platform` (13, +5 с дополнением §12):** `snapshot_respects_privacy_and_disabled_without_touching_os`,
  `windows_snapshot_is_available_and_well_formed` (реальный Win32-снимок).
- **`desktop-kents-engine` (71, +19 с дополнениями §12–§13):** 4 unit-теста в `environment.rs`
  (`activity_thresholds_and_hysteresis`, `window_anchor_candidates_use_geometry_and_available_space`,
  `context_kind_priority_and_switch_window`, `context_significance_scores_major_transitions_higher`)
  и 12 в `tests.rs`: контекст/события/память; дедупликация и фильтр низкой значимости;
  Idle/Away/возврат/длительности/агрегат; свёрнутые окна; исключения/Privacy/выключение/
  категории; модификаторы и `DecisionTrace`; контекстные реплики (задержка, отмена, анти-спам);
  защита полного экрана; Window Interaction (подход FSM, посадка на верхнюю границу, следование,
  минимизация, смена клипа, таймер/кулдаун); запреты взаимодействия; сериализация агрегата и
  повреждённое поле; детерминированный replay.
- **`desktop-kents-storage` (19 = 2 + 17, +2):**
  `v2_snapshot_payload_migrates_to_v3_with_optional_environment_history`,
  `environment_history_persists_aggregated_only_and_corrupt_values_are_lenient`.
- **`desktop-kents-ui` (26, +2):** `environment_tab_toggles_privacy_thresholds_categories_and_apps`,
  `environment_tab_stays_usable_at_2x_interface_scale`.
- **`desktop-kents-app` (20, +3 с дополнением §12):** `environment_polling_uses_interval_event_hint_privacy_and_pause`,
  `environment_aggregate_is_saved_and_restored_across_restart`.
- **`desktop-kents-tests` (19, +8):** приёмочные сценарии 1–10 ТЗ и сквозной Window Interaction:
  1. `environment_integration_1_launch_ide` — запуск IDE (PyCharm): active/Development/события/память.
  2. `environment_integration_2_switch_between_two_apps` — переключение Code ↔ Excel.
  3. `environment_integration_3_launch_game_high_significance` — запуск игры, значимость ≥ 70.
  4. `environment_integration_4_minimize_application` — сворачивание ≠ закрытие, затем закрытие.
  5. `environment_integration_5_fullscreen_protection` — полноэкранный режим подавляет
     реакции/взаимодействие и восстанавливает после выхода.
  6. `environment_integration_6_and_7_idle_away_and_return` — бездействие (Idle), отсутствие
     (Away), возврат с воспоминанием.
  8. `environment_integration_8_9_10_exclusions_privacy_and_master_switch_via_ui` — исключение
     приложения, Privacy Mode и полное отключение через реальные клики UI; обычные
     взаимодействия при выключенном восприятии продолжают работать.
  9. `environment_window_interaction_end_to_end_with_runtime_polling` — посадка на окно через
     `GameCommand` и отрисовка клипа `sit`.

### Регрессии
Все прежние 214 тестов (анимации, FSM, потребности, диалоги, сохранения, настройки,
drag&drop, взаимодействие с персонажем, click-through, multi-monitor, DPI, tray, плагины,
рендерер, UI, приёмочные сценарии A–F) проходят без изменений.

---

## 8. Результаты `cargo test --workspace`

Финальный прогон (`target/tests_env_final.log`, seed-независимые тесты, 0 ошибок):

| Крейт / набор | Тестов | Результат |
|---|---:|---|
| `desktop-kents-app` (`runtime.rs`) | 20 | ok |
| `desktop-kents-characters` | 3 | ok |
| `desktop-kents-core` | 52 | ok |
| `desktop-kents-engine` | 71 | ok (≈18 с, включая ускоренную симуляцию) |
| `desktop-kents-platform` | 13 | ok |
| `desktop-kents-plugins` | 2 + 21 | ok |
| `desktop-kents-renderer` | 16 | ok |
| `desktop-kents-storage` | 2 + 17 | ok |
| `desktop-kents-tests` (acceptance) | 19 | ok |
| `desktop-kents-ui` | 26 | ok |
| **Итого** | **262** | **0 failed / 0 ignored** |

Сборка:
- `cargo test --workspace --no-fail-fast` — exit 0.
- `cargo build --release -p desktop-kents-app` — exit 0; `target/release/desktop-kents-app.exe`,
  размер **17 199 616 байт**, PE subsystem **2 (Windows GUI)**, собран после финальных
  изменений исходников (включая дополнения §12–§13).

---

## 9. Результаты QA-скриптов и живая проверка

- **`python -X utf8 tools/check_companion.py`** — `OK: все проверки пройдены (1101)`
  (ассеты персонажа не затронуты).
- **`tools/qa_drive.ps1`** (Release `desktop-kents-app.exe`, `--seed 7 --no-audio --spawn-x 700`,
  реальный Windows, 1920×1080, 100 % DPI):
  - обнаружены реальные окна: **Chrome → Браузер**, **Telegram → Общение**,
    **Openchamber → Неизвестно**;
  - в SQLite (`target/qa_env_real/desktop-kents.sqlite3`) записаны
    `environment_application_opened`, `environment_foreground_changed`,
    `environment_context_changed`, `environment_user_away`, а также `memory_created`,
    `mood_changed` — контекст дошёл до настроения и памяти;
  - вкладка «Окружение» и страница «Приложения» проверены кликами по реальному UI.
- Процесс `desktop-kents-app` после проверок не оставлен запущенным.

---

## 10. Известные ограничения и технический долг

1. **Этап 7 не подключён.** UI Automation, OCR и Computer Vision не реализованы; в настройках
   есть только флаги `ocr_enabled` / `computer_vision_enabled` (по умолчанию `false`,
   помечены «не подключён»). Базовая функциональность от них не зависит.
2. **Синхронный опрос платформы — снято дополнением §12.** Win32-сборка вынесена в фоновый
   воркер `desktop-kents-env`; `poll_environment` в кадре только ставит запрос и забирает
   готовый снимок (host-poll ≤ 12 µs на живом Release-замере). Синхронный
   `environment_snapshot` остаётся для mock/fallback/тестов.
3. **Заголовок окна читается для фильтрации пустых helper-окон** (после проверки исключений и
   отключённых категорий) и не сохраняется в события/историю/снимки. Полностью убрать чтение
   заголовка можно, только пожертвовав отсевом беззаголовочных окон.
4. **Автономное Window Interaction зависит от FSM и UI-гейтов.** Если персонаж занят другим
   состоянием (сон, питьё, работа и т.п.), запрос подхода отменяется; при следующем `Idle`
   попытки возобновляются сразу, без кулдауна. Открытые панели/меню/настройки (`SocialGate`) и
   защита полноэкранного режима приостанавливают автономные попытки, поэтому это не гарантированная
   посадка в заданный момент.
5. **Полноэкранное определение** основано на покрытии прямоугольником монитора; окна без
   рамок, но не на весь монитор, и «почти полноэкранные» приложения могут не распознаваться.
6. **Мультимонитор и DPI**: якоря окон проверяются по отдельным `WorkArea` (offset/stacked
   мониторы, разрывы, масштаб мира); снятие позы возвращает на пол монитора насеста; персонаж
   по-прежнему не переходит на другой монитор ради окна, а размещается в пределах подходящей
   рабочей области (при отсутствии места сверху — «рядом»).
7. **Агрегат истории** — приближённые секунды по категориям (целые секунды накапливаются по
   мере работы); это проектная особенность, а не точная телеметрия.
8. **Память/настроение** не сохраняют каждое событие: наблюдения троттлятся
   `reaction_cooldown_secs` (возврат/долгая сессия — всегда), память ограничена существующими
   лимитами/затуханием.

---

## 11. Совместимость со старыми сохранениями

- **Настройки (`GameSettings`)**:
  - `SETTINGS_SCHEMA_VERSION` поднят 3 → 4; `schema_version < 2` по-прежнему мигрирует масштаб
    персонажа, затем версия поднимается до 4;
  - удалённое поле `environment.window_interaction_cooldown_secs` в старых `settings.json`/SQLite
    игнорируется при загрузке (serde), новые настройки сохраняются без него;
  - старые `settings.json` без поля `environment` заполняются безопасными значениями по
    умолчанию (активное окно/приложения/активность/контекстные реплики/взаимодействие с окнами/
    защита полного экрана включены; Privacy Mode, OCR, Computer Vision выключены);
  - существующие значения `character_scale`, `ui_scale`, звук, перерывы, автозапуск и т.д.
    сохраняются; `sanitized()` нормализует новые пороги, не ломая старые значения;
  - тесты: `environment_settings_survive_v3_to_v4_migration_and_sanitize` (core),
    UI/settings/приёмочные сценарии.
- **Снимки мира (`WorldSave`)**:
  - `SAVE_FORMAT_VERSION` поднят 2 → 3; добавлено необязательное `environment`;
  - `migrate.rs`: `migrate_v2_to_v3` поднимает `format_version` 2 → 3 и добавляет
    `environment: null`; цепочка `v0 → v1 → v2 → v3` сохранена и покрыта тестами;
  - старые снимки без `environment` загружаются с пустым агрегатом; повреждённое/несовместимое
    значение `environment` лениво заменяется пустым агрегатом без потери персонажей, предметов,
    таймеров и личной истории;
  - живое состояние окон/контекст/позы не сохраняются — после загрузки контекст заполняется
    при следующем опросе платформы;
  - тесты: `v2_snapshot_payload_migrates_to_v3_with_optional_environment_history`,
    `environment_history_persists_aggregated_only_and_corrupt_values_are_lenient` (storage),
    `environment_snapshot_roundtrips_aggregate_and_corrupt_field_is_lenient` (engine),
    `environment_aggregate_is_saved_and_restored_across_restart` (app).

**Итог:** все критерии приёмки §20 выполнены для этапов 0–6; существующие сохранения и
поведение Desktop Kents сохранены.

---

## 12. Дополнение: производительность и устойчивость

Выбранное направление после приёмки этапов 0–6: убрать Win32-сборку из кадра, измерить
нагрузку/латентность, закрыть краевые случаи elevated/UWP и мультимонитор/DPI, снизить
аллокации ECS на шаге.

### 12.1. Изменения

- **Фоновый воркер платформы** (`crates/desktop-kents-platform/src/windows_env.rs`):
  - отдельный поток `desktop-kents-env` с condvar; в простое не работает (никаких таймеров),
    просыпается только по `request_snapshot`;
  - `request_snapshot` не блокирует вызывающего, не начатые запросы объединяются
    (`coalesced`), хранится только последний готовый снимок (`dropped`), `Drop` выставляет
    `shutdown`, будит condvar и делает `join`;
  - синхронный `snapshot`/`collect_snapshot` сохранён для прямых тестов; WinEvent-hook остаётся
    на потоке с message loop (winit), воркер только собирает снимок;
  - `EnvironmentPollStats`: `requests`, `captures`, `coalesced`, `dropped`,
    `last/max_capture_us`, `last/max_latency_us`.
- **Контракт `DesktopPlatform`** (`platform/src/lib.rs`, `windows.rs`, `mock.rs`): добавлены
  `environment_collection_async()`, `request_environment_snapshot(&settings)`,
  `take_environment_snapshot()`, `environment_stats()`; по умолчанию синхронные адаптеры
  работают как раньше. `MockPlatform` получил режим `environment_async` (`environment_hold`,
  `environment_pending`, счётчики запросов/выборок) для детерминированных тестов.
- **Host runtime** (`app/desktop-kents-app/src/runtime.rs`):
  - `poll_environment` в `tick` только забирает готовый снимок и ставит запрос по
    `update_interval_ms` (или WinEvent-hint с дебаунсом 0.15 с); в Privacy Mode/выключении/паузе
    запросы не ставятся, готовые/гонные снимки отбрасываются (`discarded`);
  - `AppState::environment_diagnostics() -> EnvironmentDiagnostics` (`platform`, `submitted`,
    `discarded`, `last_poll_us`, `max_poll_us`);
  - при `RUST_LOG=...,environment=debug` раз в 10 с пишется строка `environment polling stats`.
- **UWP и elevated** (`windows_env.rs`):
  - `ApplicationFrameHost.exe` разрешается в реальный процесс UWP-приложения через дочернее окно
    `Windows.UI.Core.CoreWindow` (`EnumChildWindows`, `hosted_app_pid`); неразрешённый frame
    остаётся shell-хелпером и отсекается до чтения заголовка;
  - при отказе `OpenProcess` (elevated/protected) имя процесса берётся из ToolHelp-таблицы
    (`resolve_process_identity`), приложение продолжает наблюдаться и классифицироваться; теряется
    только path-подсказка для классификации по папке.
- **Мультимонитор/DPI** (`core/src/world.rs`, `engine/src/environment.rs`):
  - `compute_window_anchor` проверяет отдельные `WorkArea` (а не union bounds): спрайт над
    верхней границей окна не может оказаться над не-экраном при offset/stacked-мониторах или в
    разрыве между мониторами; при нехватке места сверху выбирается `StandNear` на полу
    подходящего монитора; учитывается `geo.px` (масштаб персонажа × DPI-уровень);
  - `WorldGeometry::{monitor_index_near, floor_y_at_point}`; `release_window_pose` возвращает
    персонажа на пол монитора насеста (в т.ч. при offset/stacked-схемах).
- **ECS без лишних аллокаций** (`engine/src/environment.rs`):
  - `environment_system` и `environment_reaction_system` работают с `EnvironmentTracker` через
    `World::resource_scope`, без клонирования карт/очередей каждый фиксированный шаг;
  - `write_context` обновляет `EnvironmentContext` на месте и клонирует `open_applications` /
    `active_application` только при фактическом изменении;
  - `window_interaction_system` копирует только нужные поля контекста.

### 12.2. Новые тесты (+7, всего 261)

- `desktop-kents-platform` (13): `resolve_process_identity_prefers_path_and_keeps_elevated_toolhelp_fallback`,
  `uwp_frame_host_detection_is_case_insensitive`,
  `worker_collects_snapshots_off_thread_and_reports_latency_stats`.
- `desktop-kents-core` (52): `point_near_monitor_supports_stacked_offset_monitors_and_scale`.
- `desktop-kents-engine` (70): `window_anchor_uses_work_areas_for_offset_monitors_gaps_and_world_scale`,
  `window_pose_release_uses_offset_monitor_floor_and_stays_on_work_area`.
- `desktop-kents-app` (20): `environment_async_worker_polling_is_non_blocking_and_reports_diagnostics`.

### 12.3. Результаты

- `cargo test --workspace --no-fail-fast` — **exit 0, 261 тест, 0 ошибок**:
  app 20, characters 3, core 52, engine 70, platform 13, plugins 2+21, renderer 16,
  storage 2+17, acceptance 19, ui 26.
- `python -X utf8 tools/check_companion.py` — **OK (1101)**.
- Release: `cargo build --release -p desktop-kents-app` — exit 0;
  `target/release/desktop-kents-app.exe` — **17 205 248 байт, PE subsystem 2 (Windows GUI)**.
- Живой QA Release (`target/qa_env_perf`, `RUST_LOG=warn,environment=debug`, 1920×1080, 100 % DPI):
  ```
  environment polling stats requests=15 captures=15 coalesced=0 dropped=0
    capture_us_last=6901 capture_us_max=8582
    latency_us_last=6923 latency_us_max=8616
    submitted=15 discarded=0 poll_us_last=1 poll_us_max=12 async_worker=true
  ```
  В SQLite того же запуска: `environment_application_opened` (Chrome, Telegram, Openchamber),
  `environment_foreground_changed`, `environment_context_changed`, `environment_user_away`,
  `memory_created`, `mood_changed` — фоновый захват не изменил поведение восприятия.

### 12.4. Остаточные ограничения

- `poll_environment` всё ещё выполняется в кадре, но это лишь atomic/mutex take + request
  (≤ 12 µs в живом замере); тяжёлая Win32-работа — в фоне.
- UWP-окно без найденного дочернего `Windows.UI.Core.CoreWindow` пропускается как shell-хелпер;
  UWP-приложения с собственным процессом/окном обрабатываются напрямую.
- Elevated-fallback использует имя процесса (ToolHelp): path-зависимая эвристика классификации
  (например, JetBrains/Steam-папки) для таких процессов недоступна, но классификация по имени
  работает.
- Per-monitor DPI awareness обеспечивается winit до создания платформы; `WorldGeometry` хранит
  физические пиксели и единый `world_scale` по primary DPI, как и раньше.
- `EnvironmentDiagnostics` — in-memory счетчики; debug-строка статистики пишется только при
  включённом target `environment=debug`.
- Этап 7 (UI Automation/OCR/Computer Vision) не подключён; сеть/LLM не используются.

---

## 13. Живость Window Interaction: кулдаун удалён

По запросу пользователя убран кулдаун автономного взаимодействия с окнами и повышен темп
«живого» поведения.

### 13.1. Изменения

- **Удалены кулдауны Window Interaction**:
  - из `EnvironmentSettings` удалено поле `window_interaction_cooldown_secs` (было 240 с по
    умолчанию, clamp 5..3600 с в `sanitized()`); старые `settings.json`/SQLite с этим полем
    загружаются без ошибок — неизвестное поле игнорируется, новые настройки сохраняются без него;
  - из компонента `WindowPose` удалено поле `cooldown_secs`; `fresh_environment_components()`
    создаёт чистую позу без стартовой задержки;
  - из движка удалены `WINDOW_INTERACTION_PROBE_SECS = 15` и все связанные с ним таймеры
    (после неудачного броска/отмены/окончания позы кулдаун не выставляется);
  - `release_window_pose(world, entity)` больше не принимает флаг кулдауна и не пишет
    `cooldown_secs`; после схода с окна персонаж сразу доступен для новой попытки.
- **Новый темп автономных попыток** (`window_interaction_system`):
  - при каждом фиксированном шаге (60 Гц), если персонаж в `Idle`, нет `pending_drink`/`break_offer`,
    UI не подавляет инициативы (`SocialGate`), активное окно разрешено и реакции не подавлены,
    разыгрывается вероятность:
    `WINDOW_INTERACTION_BASE_CHANCE (0.02) × window_interaction_interest × interest(category) ×
    curiosity × playful`, clamp `0..0.25`;
  - для типичного профиля Кента ожидание попытки ≈ 0.5–1 с (браузер/разработка), для игр/медиа
    быстрее, для системных/неизвестных приложений и личностей с низким интересом — реже;
  - при неудачном броске попытка повторяется на следующем шаге (без 15-секундного штрафа);
  - при смене активного окна или окончании позы (14–26 с) персонаж может снова подойти сразу,
    как только FSM вернёт его в `Idle`; FSM по-прежнему сам выбирает `Walking` (буст веса ×6 при
    `pending_approach`) и может выбрать другое действие, если оно важнее.
- **Что не изменилось**: все гейты приватности/разрешений (ignore-list, `interaction_allowed`,
  Privacy Mode, fullscreen protection, подавление UI), визуальность взаимодействия (реальные окна
  не трогаются), длительность позы `window_interaction_duration_secs = [14, 26]`, выбор режима
  по личности (`SitOnTop`/`LieOnTop`/`PeekFromSide`/`Observe`/`StandNear`), детерминизм через
  `RngRes`.

### 13.2. Тесты и результаты

- Добавлен тест `window_interaction_is_lively_without_cooldown` (`desktop-kents-engine`, 71 тест):
  персонаж автономно замечает активное окно без стартового кулдауна, добирается до позы, после
  истечения позы ручной запрос принимается сразу же (без 2-секундного/240-секундного гейта) и
  повторная поза достигается через обычный FSM/movement.
- Обновлены тесты, ранее полагавшиеся на кулдаун: `window_interaction_approaches_perches_on_top_and_follows_or_releases`,
  `window_interaction_disabled_or_ignored_app_blocks_requests`,
  `environment_fullscreen_protection_suppresses_reactions_and_window_poses`,
  `acceptance::environment_integration_5_fullscreen_protection` (сбрасывают автономную позу перед
  детерминированной ручной проверкой).
- `cargo test --workspace --no-fail-fast` — **262 теста, 0 ошибок** (app 20, characters 3,
  core 52, engine 71, platform 13, plugins 2+21, renderer 16, storage 2+17, acceptance 19, ui 26).
- Release пересобран: `target/release/desktop-kents-app.exe` — **17 199 616 байт, PE subsystem 2**.
- Живой запуск с текущим `data/`: приложение запущено (PID 19004), первое автосохранение после
  запуска уже содержит `window_interactions = 1` (ранее из-за 240-секундного стартового кулдауна
  было `0`); на скриншоте через 6 с Кент активно гуляет/реагирует, а через ~33 с в контексте
  видно, что он уже завершил автономное взаимодействие и продолжает жить по FSM (реплика
  «Есть чё пожрать? А выпить?»). На рабочем столе с максимизированным окном без места сверху
  используется `StandNear` (пол рядом с окном); на окне с верхней границей ниже ~130 px при
  масштабе 3x он садится/лежит/наблюдает сверху.

### 13.3. Идеи для следующего шага (что ещё можно добавить)

1. **Разнообразие поз и микрожесты на окне**: не повторять одну и ту же позу подряд (помнить
   последнюю), добавить «болтает ногами», «заглядывает с края», «прячется при движении окна»;
   длительность позы зависит от лени/игривости.
2. **Ручные действия в UI**: пункт контекстного меню/панели «Забраться на окно», «Спрятаться»,
   «Посидеть рядом» и выбор любимого окна; сейчас доступен только автономный подход и
   `GameCommand::WindowInteraction` из кода.
3. **Реакция на манипуляции с окном**: если пользователь двигает/ресайзит окно с сидящим Кентом —
   анимация «держится», лёгкое покачивание/подпрыгивание при смене позиции, а не мгновенный
   перенос; при сворачивании — прыжок на пол.
4. **Больше «живых» микрореакций**: поворот головы/взгляд в сторону активного окна, пузырьки
   эмоций при смене приложения, occasional peek из-за края окна, звуковые акценты (по желанию).
5. **Контекстная «драматургия»**: при долгой игре — «завидую/пусти поиграть», при частых
   переключениях — комичные комментарии, при возврате после отсутствия — радость и «где ты был»;
   уже есть база, можно добавить сценарии-цепочки из 2–3 реплик с учётом отношений/настроения.
6. **Настройка «Живость»** (пресеты: тихий / обычный / живой) — регулировать темп попыток и
   вероятность реплик без правки кода; поле `window_interaction_interest` уже есть в профиле
   персонажа, можно вынести ползунок в UI.
7. **Взаимодействие с предметами на окнах**: ставить пустую бутылку на «подоконник» окна,
   виртуальные стикеры/следы на границе, бросок бумажки с окна в корзину.
8. **Этап 7 (по согласованию)**: read-only UI Automation (структура/контролы активного окна),
   затем локальный OCR по выбранной области и CV — только после отдельного проектирования
   приватности и явного включения.
