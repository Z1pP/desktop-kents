# Personality & Memory System — отчёт о реализации

Дата: 2026-12-19. Проект: Desktop Kents (`C:\Users\Lenovo\Desktop\virtual-kent`).
Проектная документация: `docs/PERSONALITY_DESIGN.md`.

## 1. Итог

Система личности, настроения, отношений, памяти, привычек, диалогов, автономного социального
поведения и распорядка дня встроена в существующий ECS-движок и фиксированный шаг 60 Гц без
второго FSM и без отдельного цикла обновления. Все параметры вынесены в `character.json`
(секции `personality`, `mood`, `social`, `memory`, `habits`, `dialogue`) с безопасными
значениями по умолчанию. Данные сохраняются в SQLite (`WorldSave` v2), старые снимки v0/v1
мигрируют. Добавлены UI-блок в панели персонажа, вкладка «Характер» с явным сбросом личной
истории, диагностика (`--debug-personality` / env), обновлены документация, скриншоты и тесты.

## 2. Изменённые и новые файлы

### Ядро (`crates/desktop-kents-core`)
- **новый** `src/personality.rs` — конфиги, перечисления, ECS-компоненты, чистые функции
  факторов/уровней/распорядка, валидация секций, unit-тесты.
- `src/lib.rs` — экспорт модуля и типов.
- `src/characters.rs` — поля `CharacterDefinition` (`personality`, `mood`, `social`, `memory`,
  `habits`, `dialogue`), вызов валидации.
- `src/events.rs` — 12 новых `GameEvent`, команды `RejectRequest` и `ResetCharacterHistory`,
  kind/character/message_ru/to_json, тест всех новых событий.
- `src/save.rs` — `SAVE_FORMAT_VERSION = 2`; `CharacterSave` поля `personality`, `mood`,
  `relationship`, `memories`, `habits`, `social` (`Option<Value>`, `skip_serializing_if`),
  `Default` для `CharacterSave`.

### Движок (`crates/desktop-kents-engine`)
- **новый** `src/personality.rs` — ресурсы (`ObservationBuffer`, `LocalTime`, `SocialGate`,
  `PersonalityDiagnostics`, `PersonalityTimers`), наблюдения, `observation_system`,
  `mood_system`, `memory_system`, `habits_system`, `social_initiative_system`, факторы весов,
  загрузка/санитизация полей снимка, сброс истории, unit-тесты.
- `src/behavior.rs` — `collect_weighted_candidates`, интеграция множителей в `choose_action`,
  `DecisionTrace`, анти-нулевой резервный проход, логирование трассы, наблюдения
  `Activity`, `WorkCompleted`, `Prank`, `BreakAccepted`, `Ignored`.
- `src/commands.rs` — прикрепление новых компонентов при спавне, наблюдения
  `Talk`/`Pet`/`Feed`/`GiveDrink`/`Drag`, события `UserInteracted`, `UserGaveItem`,
  `UserPetCharacter`, обработка `RejectRequest`/`ResetCharacterHistory`.
- `src/drinking.rs` — наблюдение `DrinkConsumed`.
- `src/util.rs` — новый `say()`: правила диалога, условия, приоритет, кулдауны, плейсхолдеры,
  антиповтор, запись истории фраз и кулдаунов правил.
- `src/step.rs` — новый порядок систем.
- `src/snapshot.rs` — сохранение/загрузка личного профиля, канонический JSON-roundtrip,
  изоляция повреждённых полей.
- `src/lib.rs` — экспорт ресурсов, вставка ресурсов в `GameWorld::new`, методы
  `set_local_time`, `local_hour`, `set_social_suppressed`, `social_suppressed`,
  `set_personality_diagnostics`, `personality_diagnostics_enabled`.
- `src/tests.rs` — 17 новых интеграционных тестов (+ правки конструкторов `CharacterSave`).

### Хранилище (`crates/desktop-kents-storage`)
- `src/migrate.rs` — миграция снимка v1 → v2.
- `tests/storage.rs` — 2 новых теста миграции и лояльности полей профиля; правка конструктора.

### UI (`crates/desktop-kents-ui`)
- `src/data.rs` — `HabitInfo`, расширение `CharacterInfo` (эмоция, параметры настроения, черты,
  отношения/уровень, краткое описание, любимый напиток, сформированные привычки, последнее
  воспоминание, счётчики памяти); `short_description`.
- `src/panel.rs` — компактный блок личности в панели, `panel_extra_lines`,
  `panel_extra_count_for`, `panel_height_with_extras`, динамическое скрытие строк.
- `src/frame.rs` — `SettingsTab::Character` («Характер»), регионы `ProfileSelect(String)`,
  `ProfileReset`.
- `src/settings.rs` — `SettingsView::{profile_selected, reset_confirm}`, `build_character_tab`
  (секции Личность/Настроение/Отношения/Привычки/Память, селектор персонажа, сброс с
  подтверждением, компактная раскладка при 2x).
- `src/lib.rs` — экспорт `HabitInfo`, обработка кликов `ProfileSelect`/`ProfileReset`.
- `tests/ui.rs` — 3 новых теста (блок личности/динамическая высота, вкладка «Характер» и сброс,
  компактная раскладка 2x).

### Приложение (`app/desktop-kents-app`)
- `src/main.rs` — CLI `--debug-personality`, `--hour <0..24>`, справка.
- `src/runtime.rs` — поля `AppConfig::{debug_personality, local_hour_override}`, `AppState`
  (`local_hour_override`), включение диагностики, синхронизация локального часа и
  `sync_social_gate` (UI/меню/настройки/список/режим перемещения/перетаскивание),
  `social_ui_suppressed`.
- `tests/runtime.rs` — 3 новых теста (флаги/час, подавление UI/перетаскиванием, сброс истории
  через вкладку и перезапуск).

### Платформа (`crates/desktop-kents-platform`)
- `src/lib.rs` — `DesktopPlatform::local_hour()` (по умолчанию 12.0).
- `src/windows.rs` — реализация через `GetLocalTime` (Win32 SystemInformation).
- `src/mock.rs` — поле `local_hour` (по умолчанию 12.0), ручной `Default`.
- `Cargo.toml` (workspace) — включена фича `Win32_System_SystemInformation` у `windows-sys`
  (версия не менялась).

### Данные, конфиги, тесты, документация
- `characters/drunk-kent/character.json` — секции `personality`, `mood`, `social`, `memory`,
  `habits`, `dialogue` (12 правил), 4 новые категории фраз `initiative_*`; значения 10 черт
  Кента: 75/85/90/65/55/70/80/40/90/60.
- `tools/gen_assets.py` — те же секции и фразы в `character_config` (генератор синхронизирован
  с `character.json`).
- `tests/src/acceptance.rs` — 6 приёмочных сценариев A–F + хелперы.
- `docs/PERSONALITY_DESIGN.md` — проектирование и формат.
- `docs/PERSONALITY_IMPLEMENTATION_REPORT.md` — этот отчёт.
- `docs/ARCHITECTURE.md`, `docs/CHARACTER_FORMAT.md`, `docs/STORAGE.md`, `docs/TESTING.md`,
  `docs/SPEC_COMPLIANCE.md`, `docs/REVIEW_BRIEF.md`, `README.md` — обновлены.

## 3. Компоненты и системы

- **ECS-компоненты**: `Personality` (`base`, `traits`, `changes`), `MoodState` (`values`,
  `emotion`, `effects` ≤3), `Relationship` (5 параметров), `MemoryBank` (`short_term`,
  `long_term`, `episodic`, `next_id`), `Habits`, `SocialState`, `DecisionTrace`.
- **Порядок `step_world`**: `command_system → timers_system → observation_system → mood_system →
  memory_system (1 с) → habits_system (5 с) → passive_system → drink_queue_system →
  needs_system → social_initiative_system → behavior_system → movement_system →
  drinking_system → item_physics_system → transient_system → refresh_hover → event_log_system`.
- **Формула веса**: `base × needs_modifiers × personality × mood × relationship × habit × memory
  × routine × social`; каждый множитель зажат в `0.05..=8.0`, итоговый вес — в `1e-4..=1e6`;
  антиповтор и взвешенный розыгрыш как раньше; при пустом наборе кандидатов — резервный проход
  с нейтральными множителями. Трасса пишется в `DecisionTrace` и (при включённой диагностике) в
  лог `target = "personality"`.
- **Память**: важность затухает `importance_decay_per_hour`; записи ниже `forget_threshold`
  забываются; повторяющиеся краткосрочные записи (`aggregate_min_repetitions`) сливаются в
  долгосрочные; важные (`>= episodic_importance_threshold`) переносятся в эпизодические; лимиты
  32/100/50 соблюдаются; записи создаются только из реальных наблюдений.
- **Привычки**: формируются после `formation_repetitions` (4), сила растёт до `max_strength`,
  затухает `decay_per_hour`, забываются ниже `forget_threshold`, максимум 32; любимый напиток —
  сильнейшая сформированная `drink_preference:*`.
- **Отношения**: 5 параметров, пороги `[20, 40, 60, 80]` → уровни; рост от взаимодействий,
  штрафы за отказ/игнорирование, пассивный дрейф внимания/знакомства.
- **Настроение**: 6 параметров, 10 эмоций, активные эффекты с ограничением и затуханием,
  восстановление к базе, влияние потребностей (стресс от раздражения/голода, `Sleepy` при низкой
  энергии, `Angry` при высоком раздражении, `Excited` при алкоголе), реакции на события с
  поправкой на черты.
- **Диалоги**: правила с условиями и приоритетом, кулдаун правила, плейсхолдеры, антиповтор
  (окно последних фраз), кулдауны категорий как раньше.
- **Социальные инициативы**: `greeting`, `request_attention`, `observation`, `play`;
  индивидуальные кулдауны/шанс/приоритет/`min_friendship`, `min_gap_secs`, `max_per_hour`,
  `max_active`, подавление UI/drag + `ui_suppress_grace_secs`; `play`/`request_attention` дают
  мягкий буст весов, а не прямое переключение FSM.
- **Распорядок дня**: `LocalTime` из платформы, мягкие множители по слотам (ночь/утро/день/вечер).

## 4. События и команды

- Новые события: `UserInteracted`, `UserGaveItem`, `UserPetCharacter`, `UserRejectedRequest`,
  `CharacterRequestedAttention`, `SocialEventTriggered`, `MoodChanged`, `RelationshipChanged`,
  `MemoryCreated`, `HabitFormed`, `HabitChanged`, `PersonalityChanged`.
- Новые команды: `RejectRequest { instance_id, request }`,
  `ResetCharacterHistory { instance_id }`.

## 5. Проверки

- `cargo test --workspace` — **214 тестов, 0 ошибок** (было 177, добавлено 37):
  - `desktop-kents-app` 17 (14 + 3);
  - `desktop-kents-characters` 3;
  - `desktop-kents-core` 43 (37 + 6);
  - `desktop-kents-engine` 52 (35 + 17; включая 24-часовую симуляцию с ускоренным шагом 1 с —
    86 400 фиксов, и 10-минутный тест на штатном шаге 60 Гц);
  - `desktop-kents-platform` 8;
  - `desktop-kents-plugins` 2 + 21 = 23;
  - `desktop-kents-renderer` 16;
  - `desktop-kents-storage` 2 + 15 = 17 (15 + 2);
  - `desktop-kents-tests` 11 (5 + 6 сценариев A–F);
  - `desktop-kents-ui` 24 (21 + 3).
- `python tools/check_companion.py` — 1101 OK.
- `cargo build --release -p desktop-kents-app` — успешно; PE subsystem = 2 (Windows GUI, без
  консольного окна); debug-сборка — консольная.
- **Живая проверка Release (1920×1080, 100 % DPI, `--no-audio`)**:
  - запуск с `--spawn-x 700 --hour 2`: оверлей и Кент видны, приветствие;
  - ЛКМ по Кенту: панель показывает «Настроение: Радостный», «Отношения: Незнакомец · 4»,
    краткое описание; после «Погладить» — «Настроение: Нежный», «Отношения: Незнакомец · 6»,
    «Помнит: Пользователь погладил(а)»; после серии «Поговорить» — «Отношения: Знакомый · 24»,
    «Помнит: Разговор с пользователем»; в SQLite за этот прогон зафиксированы `user_interacted`,
    `user_pet_character`, `memory_created`, `mood_changed`, `habit_formed` («Привычка болтать»),
    `personality_changed` (событие `relationship_changed` при переходе на «Знакомый»
    подтверждено приёмочным сценарием A);
  - ПКМ → «Настроить»: окно настроек с 5 вкладками; вкладка «Характер» показывает селектор
    «Кент», секции Личность (все 10 черт), Настроение, Отношения, Привычки, Память и кнопку
    «Сбросить историю»;
  - Release с `--debug-personality`: в stdout пишутся строки «action chosen» с множителями
    (`personality`, `mood`, `relationship`, `habit`, `memory`, `routine`, `social`,
    `final_weight`); без флага диагностических строк нет (0).
- Двухэтапное подтверждение сброса, сохранение/восстановление профиля и подавление инициатив
  при открытом UI/меню/перетаскивании проверены интеграционными тестами (`ui`, `app`,
  `acceptance`).

## 6. Оговорки

- 24-часовая симуляция в тесте использует ускоренный шаг 1 с (86 400 фиксов) и периодическое
  «поглаживание» пользователем, чтобы не тратить минуты на тысячи агрессивных шалостей; штатный
  шаг 60 Гц покрыт 10-минутным тестом и остальными интеграционными тестами.
- Диагностика личности в Release по умолчанию выключена; включается флагом/переменной окружения.
- Внешние data-only паки могут не указывать новые секции — используются безопасные дефолты;
  для собственных правил диалога/habit-условий они могут добавить секции по формату из
  `docs/CHARACTER_FORMAT.md`.
- Сброс личной истории возвращает черты к базовым значениям пака, очищает память, привычки,
  отношения, настроение и социальное состояние; текущее состояние FSM, потребности и предметы
  не сбрасываются.
