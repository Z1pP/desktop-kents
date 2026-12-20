# Соответствие техническому заданию

Сводка по функциональным областям ТЗ: что реализовано, где находится и чем подтверждено. Формулировки областей соответствуют разделам ТЗ; честные ограничения перечислены в конце.

| Область | Статус | Реализация | Подтверждение |
|---|---|---|---|
| Стек: Rust (edition 2024, 1.95), Bevy ECS 0.20, winit 0.30, wgpu 31, SQLite (`rusqlite`), `rand`, `rodio`, `tray-icon`/`muda`, `fontdue`, `image`, `pollster`, `bytemuck`, `windows-sys` | ✅ | `Cargo.toml` (workspace-зависимости закреплены), `Cargo.lock` | сборка и все тесты |
| Разделение ядра и платформы, единый ECS-движок | ✅ | `core`/`engine`/`ui`/`renderer` без ОС-API; `platform::DesktopPlatform`; собственный рендерер на winit+wgpu | `docs/ARCHITECTURE.md`, `docs/adr/0001`, `0003` |
| Кроссплатформенность | ⚠️ частично | ядро, движок, UI, рендерер, хранилище, плагины — кроссплатформенные; нативный адаптер реализован и проверен только для Windows, для Linux/macOS — `FallbackPlatform` | `docs/PLATFORM.md` §7 |
| Менеджер персонажей, общий API персонажей, регистрация паков | ✅ | `CharacterRegistry`, `CharacterPack`; вкладка «Персонажи» (призыв, панель, скрыть/показать, удалить, список ошибок паков) | `desktop-kents-characters`, `desktop-kents-ui` (тесты), `desktop-kents-tests` |
| Встроенный персонаж `drunk-kent` (спрайты, анимации, фразы, звуки, данные) | ✅ | `characters/drunk-kent/`, `desktop-kents-characters` (`include_bytes!`) | тесты персонажей, скриншоты |
| Внешность Кента по фото-референсу: чиби-пиксель-арт 128×128 в боковом виде, пепельно-каштановые взъерошенные волосы с чёлкой, спокойный опущенный взгляд, лёгкие усы и щетина, чёрный свитер-гольф крупной вязки, тёмные брюки, тёмные кроссовки со светлой подошвой | ✅ | `tools/companion_art.py` → 16 листов в `characters/drunk-kent/sprites/kent/` (`character.json`: кадры 128×128, `sprite` 44×44, 16 анимаций), эталон — `docs/art/kent_side_profile.png`; атлас 2048×2048 | `cargo test --workspace` (262 теста), `check_companion.py` (1101), живой запуск, скриншоты |
| Отдельный набор спрайтов `Assets/Characters/Companion/` (128×128 RGBA, прозрачный фон; idle 8, walk 8, run 8, sitting 6, working 6, sleep 6, 10 эмоций, 10 действий по 4–6 кадров, объекты, эффекты, 4 атласа, GIF-превью, `animations.json`, README с C#/WPF/WinForms) | ✅ | `tools/gen_companion.py`, `tools/check_companion.py`, `Assets/Characters/Companion/` | `python tools/check_companion.py` — 1101 проверка пройдена |
| Потребности: шкалы 0..100, скорости, пороги с гистерезисом, события | ✅ | `core::needs`, `engine::needs_sys` | 37 тестов ядра, 35 тестов движка |
| Поведенческий движок: FSM из 10 состояний, взвешенный выбор, условия/модификаторы, антиповтор, кулдауны | ✅ | `core::behavior`, `engine::behavior` | тесты движка |
| Механика напитков: дать → идти → взять → пить → эффекты → пустая тара; прерывание без потери/дублирования | ✅ | `engine::drinking`, `engine::commands`, `commands::remove_character` | тесты движка, приёмочный тест прерывания, живой QA |
| Предметы: напитки, еда, мусор, декор, инструменты, особые; физика; корзина с анимацией удаления | ✅ | `core::items`, `engine::items`, `ui:bin`, drag&drop в `engine::pointer` | тесты движка, живой QA перетаскивания |
| Раздражение: уровни, рост при игнорировании, успокоение взаимодействиями | ✅ | `engine::behavior`, `engine::needs_sys` | тесты движка |
| Шалости: перестановка бутылок, лежание, пузырьковая буря, фальшивые виртуальные значки, лишний мусор; реальные файлы/иконки не затрагиваются | ✅ | `engine::behavior` (`pranks`), `FakeIcon` только в сцене | тесты движка (включая принудительный выбор каждой шалости) |
| Таймеры → `TimerFinished` → предложение перерыва с фразой «Братишка, может, перерывчик?», кнопка, настраиваемая частота | ✅ | `engine::behavior` (офферы, `BreakOffered`, кнопка `layout::break_button_rect`), `settings::BreakFrequency`, вкладка «Таймеры» | тесты движка, UI, приёмочный тест, скриншоты |
| Работа/отказ от работы, клянченье/обида, сон/отдых, игра | ✅ | `engine::behavior` | тесты движка |
| Мир: мультимониторы, отрицательные координаты, пол по мониторам, гравитация/коллизии/трение, DPI | ✅ | `core::world::WorldGeometry`, `engine::items`, `platform::geometry_from_monitors` | тесты ядра, движка, платформы |
| Прозрачный оверлей без рамки, всегда поверх, не активируется, не в панели задач, click-through | ✅ | `host.rs`, `renderer` (DX12 DirectComposition, `PreMultiplied`), `WindowsPlatform`: `WS_EX_NOACTIVATE/TOOLWINDOW`, `WS_EX_NOREDIRECTIONBITMAP`; click-through — `WS_EX_LAYERED + WS_EX_TRANSPARENT + LWA_ALPHA` на время прозрачности и подкласс `WM_NCHITTEST → HTTRANSPARENT` | живой запуск, скриншоты и клики в тестовое окно другого процесса (см. `docs/TESTING.md`) |
| UI: панель персонажа (имя, напитки, шкалы, кнопки «Дать напиток», «Поговорить», «Покормить», «Погладить») | ✅ | `desktop-kents-ui` (`panel.rs`) | 21 тест UI, скриншоты |
| Контекстное меню: Поговорить / Посмотреть характеристики / Передать предмет / Погладить / Переместить / Скрыть / Настроить / Удалить | ✅ | `panel.rs` (`CONTEXT_MENU_ITEMS`), обработчики действий | тесты UI, приёмочный тест, скриншот |
| Настройки: частота перерывов, масштаб персонажа и предметов 1x/2x/3x, масштаб интерфейса 1x/1.5x/2x, эко-режим, звук/громкость, автозапуск, таймеры, история событий, менеджер персонажей | ✅ | `settings.rs` (вкладка «Основные»), `AppState::update_settings` | тесты UI/app, скриншоты |
| Трей: открыть настройки, менеджер персонажей, скрыть/показать всех, пауза, выход | ✅ | `platform::tray::Tray`, `host.rs` | юнит-тесты платформы; ручной клик по трею не выполнялся (см. ограничения) |
| Автозапуск (опционально) | ✅ | `WindowsPlatform::{autostart_enabled,set_autostart}` (HKCU Run), синхронизация с настройкой | тест реестра на временном ключе |
| Шина событий и журнал событий | ✅ | `GameEvent`/`GameCommand` (Bevy Messages), `EventLog` (кольцевой буфер 4000), история в SQLite | тесты ядра/движка/хранилища |
| Сохранение: автосейв, сохранение при выходе, версионирование и миграции, история событий, восстановление после сбоя | ✅ | `desktop-kents-storage`, `AppState::{tick, autosave, shutdown, boot}` | 15 тестов хранилища, тесты app, приёмочный тест |
| JSON-конфиги настроек и паков, атомарная запись, карантин | ✅ | `storage::config` | тесты хранилища и app |
| Внешние data-only паки: лимиты, проверка путей, API-версии, изображений, изоляция ошибок, отключение | ✅ | `desktop-kents-plugins`, вкладка «Персонажи» | 23 теста плагинов, тесты app |
| WASM-модули поведения | ⏸ отложено | манифест содержит `entry`/`permissions`; в v1 пак с ними отклоняется | `docs/adr/0002` |
| Производительность: 60 FPS, фиксированный шаг 60 Гц, эко-режим, отсутствие тяжёлой работы в горячем цикле | ✅ | `GameWorld::advance` (аккумулятор), `host.rs` (vsync / 15 FPS в эко), батчинг событий/автосейв/мониторы по таймерам | тест 10 минут симуляции, замеры в логе/коде |
| Безопасность: никаких реальных изменений файлов/иконок/системы, пауза, явные разрешения | ✅ | см. `docs/ARCHITECTURE.md` §11 | тесты плагинов, ревью кода |
| Tauri | ⏸ не используется (осознанно) | собственный оверлей + встроенный пиксельный UI | `docs/adr/0001` |
| Документация (на русском) и тесты критических подсистем | ✅ | `README.md`, `docs/*`, 262 теста | `cargo test --workspace` |
| Автоматический полёт мусора в корзину (пустые бутылки, скомканная бумага) | ✅ | `engine::items::{trash_item, transient_system}`, `AUTO_TRASH_DELAY_SECS = 1.2`, сцена `BeingTrashed`; перетаскивание сбрасывает таймер | 2 новых теста движка, приёмочный тест, живой QA (SQLite `item_trashed`) |
| Возможность менять размер всем элементам: персонаж/предметы/корзина/пузыри (1x/2x/3x) и интерфейс — панели, меню, настройки, подсказки, тосты, шрифты (1x/1.5x/2x) | ✅ | `GameSettings::{character_scale, ui_scale}` (схема настроек v3), `UiData::ui_scale`, `RegionId::UiScale` | тесты ядра/UI/app (масштабирование панели, меню, окна настроек, шрифтов и тостов вдвое), живой QA 1x/1.5x/2x |
| Запуск release-сборки без чёрного консольного окна | ✅ | `app/desktop-kents-app/src/main.rs`: `cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")` | PE-заголовок release-exe: подсистема GUI (2), debug — консоль (3); живой запуск |

## Осознанные ограничения и отложенные пункты

1. **WASM-поведение персонажей** отложено: внешние паки — только данные; поля манифеста `entry`/`permissions` зарезервированы и запрещены к использованию в v1.
2. **Linux/macOS**: нативные адаптеры `DesktopPlatform` (мультимониторы, глобальный курсор, click-through, автозапуск) не реализованы; используется `FallbackPlatform` (см. `docs/PLATFORM.md` §7). Кроссплатформенные крейты от ОС не зависят.
3. **Трей**: создание иконки и логика команд реализованы, но интерактивное меню трея не проверялось вручную кликами по области уведомлений в ходе QA; все действия трея покрыты на уровне `AppState` и UI.
4. **Звук**: воспроизведение WAV через `rodio` реализовано и собирается, но в автоматических и ручных прогонах использовался `--no-audio`; фактическое звучание не прослушивалось.
5. **Масштаб DPI > 100% и несколько мониторов**: программная логика покрыта тестами, живой рендер проверен на одном мониторе со 100% масштабом.
6. **Клавиатурный ввод в окно** не используется (окно не активируется): Esc обрабатывается, если окно получает клавиатурные события; таймеры настраиваются кнопками/пресетами.
7. **Скрытые персонажи** не сохраняются в снимке как «скрытые»: после перезапуска персонаж снова видим (скрытие — транзитное состояние оверлея).

## Personality & Memory System (реализовано)

| Требование | Статус | Где |
|---|---|---|
| 10 черт, настроение (6 параметров, 10 эмоций), отношения и уровни, память short/long/episodic, привычки, социальные инициативы, диалоги, распорядок дня | ✅ | `core/src/personality.rs`, `engine/src/personality.rs`, `characters/drunk-kent/character.json` |
| Отдельные ECS-компоненты; нет второго FSM/цикла; системы на фиксированном шаге/интервалах | ✅ | `Personality`, `MoodState`, `Relationship`, `MemoryBank`, `Habits`, `SocialState`, `DecisionTrace`; `engine/src/step.rs` |
| Влияние личности только через множители весов FSM; формула base × need × personality × mood × relationship × habit × memory × routine × social; клампинг, нормализация, анти-ноль | ✅ | `behavior::collect_weighted_candidates`, `personality::state_factors` |
| Лимиты: память 32/100/50, привычки 32, эффекты настроения 3, социальные инициативы 8 (конфигурируемо) | ✅ | `MemoryConfig`, `HabitsConfig`, `MoodConfig::max_active_effects`, `SocialConfig::max_active` |
| Привычки после нескольких повторов, сила/затухание/макс; любимый напиток | ✅ | `habits_system`, `apply_habit`, `HabitFormed`/`HabitChanged` |
| Память с важностью, затуханием, агрегацией, без ложных воспоминаний | ✅ | `memory_system`, `ObservationBuffer` (только реальные события) |
| Диалоговые правила: mood, relationship_min, required_memory/habit, cooldown, priority, плейсхолдеры, антиповтор | ✅ | `util::say`, `DialogueConfig`/`DialogueRule` |
| Автономные инициативы (greeting/request/observation/play), кулдауны, частота, подавление UI/drag, анти-назойливость, без прямого переключения FSM | ✅ | `social_initiative_system`, `SocialGate`, `AppState::sync_social_gate` |
| Распорядок дня по локальному времени без слежки за окнами/клавиатурой | ✅ | `LocalTime`, `DesktopPlatform::local_hour` (`GetLocalTime`), `social.routine` |
| События `UserInteracted`, `UserGaveItem`, `UserPetCharacter`, `UserRejectedRequest`, `CharacterRequestedAttention`, `MoodChanged`, `RelationshipChanged`, `MemoryCreated`, `HabitFormed`, `HabitChanged`, `PersonalityChanged`, `SocialEventTriggered` | ✅ | `core/src/events.rs` |
| Секции `personality`, `mood`, `social`, `memory`, `habits`, `dialogue` в `character.json` с дефолтами и валидацией | ✅ | `core/src/personality.rs`, `characters.rs` |
| Персистентность в `WorldSave`/SQLite, миграция v1→v2, безопасные дефолты, повреждённые поля не ломают мир | ✅ | `save.rs`, `snapshot.rs`, `storage/src/migrate.rs` |
| Сброс личной истории только явным действием; не затрагивает других персонажей | ✅ | `ResetCharacterHistory`, `reset_character_history`, вкладка «Характер» |
| UI: панель (настроение, отношения, описание, любимый напиток, память/привычка) + вкладка «Характер» (Личность/Настроение/Отношения/Привычки/Память, сброс) | ✅ | `ui/src/{data,panel,settings,frame,lib}.rs` |
| Диагностика выключена по умолчанию в Release; `--debug-personality` / env | ✅ | `main.rs`, `runtime.rs`, `PersonalityDiagnostics` |
| Тесты всех систем, регрессии, 24 ч симуляция, сценарии A–F | ✅ | 262 теста (`cargo test --workspace`) |

## Environment Awareness (критерии приёмки §20)

| Критерий | Статус | Где |
|---|---|---|
| 1. Кент получает информацию об активном окне Windows | ✅ | `platform/src/windows_env.rs` (`GetForegroundWindow`, `EnumWindows`), `environment_system` |
| 2. Определяются приложения и категории | ✅ | `BUILTIN_APPLICATION_RULES`, `settings.classify`, `ApplicationInfo` |
| 3. Отслеживаются открытия, закрытия, переключения | ✅ | события `environment_application_opened/closed/foreground_changed`, дедупликация |
| 4. Определяется активность пользователя | ✅ | `GetLastInputInfo`, `classify_activity` (Active/Idle/Away, гистерезис) |
| 5. Формируется единый контекст | ✅ | `EnvironmentContext`, `compute_context_kind` (включая FrequentSwitching/LongSession) |
| 6. Контекст передаётся в ECS | ✅ | ресурс `EnvironmentContext`, `GameEvent::EnvironmentEvent` |
| 7. Влияние на выбор поведения без обхода FSM | ✅ | `behavior_factor` в `choose_action` (`CandidateTrace.environment`), `WalkPurpose::WindowPerch` |
| 8. Реакции зависят от личности и потребностей | ✅ | `CharacterEnvironmentProfile`, `comment_chance`, `trait_influence`, мягкий кламп 0.75..1.35 |
| 9. Контекстные реплики не спамятся | ✅ | задержка/отмена, cooldown, часовый лимит, частота, антиповтор, `env_*` фразы |
| 10. Управление разрешениями | ✅ | вкладка «Окружение»: тумблеры, пороги, частота, категории, правила, исключения |
| 11. Privacy Mode прекращает сбор | ✅ | `poll_environment` не опрашивает, адаптер не читает ОС, движок сбрасывает live-состояние и не эмитит события |
| 12. Игнорируемые приложения исключены | ✅ | `is_excluded` до чтения заголовка в platform и в engine; без событий/истории/реплик |
| 13. Текст пользовательского ввода не собирается | ✅ | только `GetLastInputInfo` (idle seconds); клавиатура/буфер не читаются |
| 14. Нет передачи данных в облако | ✅ | только локальные Win32 API, без сети/LLM |
| 15. Старые сохранения работают | ✅ | `WorldSave` v3 миграция v0/v1/v2→v3; `GameSettings` v4 миграция v1–v3→v4 |
| 16. Существующие тесты проходят | ✅ | 262 теста, 0 ошибок (включая все прежние 214) |
| 17. Производительность не ухудшена | ✅ | Win32-сборка вынесена в фоновый воркер (`desktop-kents-env`): на Release capture ~6.9–8.6 мс в фоне, host-poll ≤ 12 µs; WinEvent-hint + интервал 1 с, не в каждом кадре; ECS-системы без клонов трекера на шаг; 10-мин/24-ч тесты |
| 18. Документация | ✅ | `docs/ENVIRONMENT_DESIGN.md`, `docs/ENVIRONMENT_REPORT.md`, README/ARCHITECTURE/CHARACTER_FORMAT/STORAGE/TESTING/REVIEW_BRIEF |
| 19. Устойчивость: elevated/UWP, мультимонитор, DPI, разрывы мониторов | ✅ | `resolve_process_identity` (ToolHelp fallback), `hosted_app_pid` (`Windows.UI.Core.CoreWindow`), work-area-aware `compute_window_anchor`, `monitor_index_near`/`floor_y_at_point`; тесты platform/core/engine |
| 20. Живость Window Interaction без кулдауна | ✅ | `window_interaction_cooldown_secs`/`WindowPose.cooldown_secs`/`WINDOW_INTERACTION_PROBE_SECS` удалены; вероятность `0.02 × interest × personality` на шаг в `Idle`; тест `window_interaction_is_lively_without_cooldown`, живой QA (`window_interactions=1` в первом автосохранении) |
