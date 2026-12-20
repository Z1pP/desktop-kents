# Хранение данных

Крейт `desktop-kents-storage` отвечает за сохранение состояния мира, истории событий, настроек и пользовательской конфигурации паков. Он не зависит от оконной подсистемы и используется как приложением, так и тестами.

## 1. Расположение файлов

`StoragePaths::resolve(override_dir)`:

1. явный `--data-dir` (или `AppConfig.data_dir`);
2. переменная окружения `DESKTOP_KENTS_DATA_DIR`;
3. системный каталог данных пользователя (`directories::ProjectDirs("io", "DesktopKents", "DesktopKents").data_local_dir()`);
4. запасной вариант — `<temp>/desktop-kents`.

В приложении при запуске из репозитория или рядом с exe с папкой `data/` используется портативный режим: `--data-dir` подставляется как `<каталог>/data`.

Файлы в каталоге данных:

| Файл | Назначение |
|---|---|
| `desktop-kents.sqlite3` (+ `-wal`, `-shm`) | Основное хранилище SQLite |
| `settings.json` | Зеркало настроек (источник импорта, если БД пуста) |
| `plugins.json` | Список отключённых внешних паков (`{ "disabled": ["id", ...] }`) |
| `*.corrupt-<unix>` | Карантин повреждённых файлов (настройки, `plugins.json`, файл БД) |

## 2. SQLite

- Журнал WAL (`PRAGMA journal_mode = WAL`), `synchronous = NORMAL`, внешние ключи включены.
- Версия схемы — `PRAGMA user_version`. Каждая миграция применяется ровно один раз в собственной транзакции; разрыв нумерации — ошибка. База от более новой версии (`user_version > LATEST_SCHEMA_VERSION = 2`) **не изменяется**: `Storage::open` возвращает `SchemaTooNew`, приложение продолжает работу без сохранения (и не карантинит такую БД).

### Миграция v1 — начальная схема

```sql
CREATE TABLE saves (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    format_version INTEGER NOT NULL, saved_at_unix INTEGER NOT NULL,
    world_time REAL NOT NULL, kind TEXT NOT NULL, payload TEXT NOT NULL);
CREATE TABLE events (
    id INTEGER PRIMARY KEY AUTOINCREMENT, log_seq INTEGER NOT NULL, time REAL NOT NULL,
    kind TEXT NOT NULL, character TEXT, message TEXT NOT NULL, data_json TEXT NOT NULL DEFAULT '{}');
CREATE TABLE settings (
    id INTEGER PRIMARY KEY CHECK (id = 1), schema_version INTEGER NOT NULL, json TEXT NOT NULL);
CREATE TABLE session (
    id INTEGER PRIMARY KEY CHECK (id = 1), running INTEGER NOT NULL DEFAULT 0,
    session_started_at INTEGER NOT NULL DEFAULT 0, heartbeat_at INTEGER NOT NULL DEFAULT 0,
    clean_shutdown INTEGER NOT NULL DEFAULT 0);
```

### Миграция v2 — резервная копия снимка и индексы истории

```sql
ALTER TABLE saves ADD COLUMN prev_payload TEXT;
ALTER TABLE saves ADD COLUMN prev_saved_at_unix INTEGER;
ALTER TABLE saves ADD COLUMN prev_world_time REAL;
ALTER TABLE saves ADD COLUMN prev_format_version INTEGER;
ALTER TABLE saves ADD COLUMN prev_kind TEXT;
CREATE INDEX idx_events_kind ON events(kind);
CREATE INDEX idx_events_time ON events(time);
```

## 3. Снимки мира (`saves`)

- Хранится одна строка (`id = 1`) с последним снимком: `payload` (JSON `WorldSave`), `format_version`, `saved_at_unix`, `world_time`, `kind` (`autosave` | `exit` | `manual`).
- При каждой записи предыдущий снимок сдвигается в `prev_*`-колонки — получается резервная копия предыдущего состояния (до v2 эти колонки добавила миграция).
- Запись (`save_world(save, kind, events)` и `autosave(save, events)`) выполняется в одной транзакции: снимок + новые события истории. Перед записью снимок проверяется (`WorldSave::validate()`); невалидный снимок отклоняется, БД не меняется.
- Загрузка (`load_latest_world`) читает текущий `payload`; если он повреждён (не JSON, не проходит миграцию/валидацию), читается резервная копия `prev_payload` (флаг `from_backup = true`). Если нет и валидной резервной копии — `CorruptSnapshot`.
- **Версия формата снимка** (`format_version` в JSON) не совпадает с версией схемы БД. `migrate_save_payload`:
  - v0 (устаревший снимок без `format_version`/`saved_at_unix`) → v1 (добавляются пустые предметы/таймеры, `saved_at_unix = 0`);
  - текущая версия — без изменений;
  - более новая версия → `SaveError::UnsupportedVersion` (не загружается, не перезаписывается);
  - некорректный JSON/структура → `SaveError::CorruptSnapshot`.
  Результат миграции сохраняет `migrated_from_version` для диагностики.
- `clear_world` удаляет снимок и его резервную копию.

## 4. История событий (`events`)

- Каждая запись: `log_seq` (номер в журнале текущей сессии, начинается с 1), `time` (мировое время), `kind`, `character`, `message` (русское описание), `data_json` (машинный payload). Логический идентификатор — автоинкрементный `id`.
- Приложение отслеживает `last_flushed_seq` (последний сохранённый `seq` за запуск) и добавляет в БД только новые записи: пачкой каждые 4 с (`flush_events`), при автосейве и при выходе. После перезапуска журнал движка начинается заново с `seq = 1`, поэтому счётчик сбрасывается.
- API: `append_events`, `load_events(limit)` (последние N в хронологическом порядке), `load_events_since(time, limit)`, `event_count`, `prune_events(keep)` (оставляет `DEFAULT_EVENT_HISTORY_LIMIT = 5000` последних), `clear_events`.

## 5. Настройки (`settings` + `settings.json`)

- Основная копия — таблица `settings` (одна строка: `schema_version`, `json`). `load_settings` отвергает настройки от более новой схемы (`UnsupportedSettingsVersion`) и санитизирует значения.
- `settings.json` — человекочитаемое зеркало (`save_settings_file`, `load_settings_file`). При старте: если в БД настроек нет, а `settings.json` есть — настройки импортируются в БД; при первом запуске создаются значения по умолчанию (масштаб персонажа подбирается под DPI основного монитора: 3.0 при DPI-уровне 1, 2.0 при 2/3; масштаб интерфейса — 1x).
- Любое изменение настроек в UI применяется к движку и сохраняется одновременно в SQLite и `settings.json` (`AppState::persist_settings`).
- `GameSettings` (все поля с `#[serde(default)]`, `schema_version = 3`): `launch_at_startup`, `break_frequency` (`rare`/`normal`/`often`), `character_scale` (1/2/3 — персонаж, предметы, корзина, пузыри, кнопка перерыва), `ui_scale` (1.0/1.5/2.0 — масштаб всего интерфейса: панели, меню, настройки, подсказки, тосты, шрифты UI), `eco_mode`, `sound_enabled`, `sound_volume` (0..1), `auto_break_offers`. `sanitized()` зажимает значения в допустимые диапазоны и привязывает `character_scale`/`ui_scale` к ближайшему пресету; `migrated(dpi_level)` переводит настройки схемы v1 на схему v2/v3: если сохранён прежний масштаб по умолчанию для текущего DPI-уровня (2.0 при 100 %, 1.0 при 150 %+), он заменяется новым, более крупным default'ом (3.0 / 2.0 / 2.0); явно выбранный масштаб сохраняется. Настройки схемы v2 при обновлении до v3 получают `ui_scale = 1.0`. Приложение применяет `migrated` при загрузке из БД и при импорте `settings.json` (файл и БД сразу перезаписываются в новой схеме).

## 6. Сессии и восстановление после сбоя (`session`)

- `begin_session(now)` помечает сессию запущенной (`running = 1`, `clean_shutdown = 0`, `session_started_at = now`, `heartbeat_at = now`) и возвращает `SessionStart { crashed_last_session, previous_started_at, previous_heartbeat_at, previous_clean_shutdown, schema_version }`. `crashed_last_session = true`, если предыдущая сессия оставила `running = 1` и `clean_shutdown = 0`.
- `heartbeat(now)` обновляет `heartbeat_at` (приложение — каждые 10 с).
- `end_session_clean(now)` выставляет `running = 0`, `clean_shutdown = 1`.
- Сценарий сбоя: приложение упало/убито → в БД остались последний автосейв (каждые 30 с), история событий (каждые 4 с) и признак «грязного» завершения. При следующем запуске `AppState::boot` видит `crashed_last_session`, пишет предупреждение в лог, загружает последний снимок и продолжает историю; UI показывает восстановленное состояние.

## 7. JSON-конфиги и атомарность

- `write_json_atomic(path, value)`: сериализация → временный файл `<path>.tmp` → `sync_all` → атомарное переименование. Временный файл не остаётся после успешной записи.
- `read_json`: отсутствие файла — `Ok(None)`, ошибки чтения/разбора — `Err`.
- `quarantine_file(path)`: переименование в `<path>.corrupt-<unix>` (с суффиксом `-N` при совпадении) — исходные данные пользователя сохраняются, приложение продолжает работу со значениями по умолчанию.
- `PluginsConfig { disabled: BTreeSet<String> }`: `is_enabled(id)`, `set_enabled(id, bool)`; `load_plugins_config` (отсутствующий файл = пустой список), `save_plugins_config`.

Политика приложения при старте:

| Ситуация | Поведение |
|---|---|
| Повреждён `settings.json` | Карантин, используются значения по умолчанию, файл перезаписывается |
| Повреждён `plugins.json` | Карантин, все паки включены, файл перезаписывается |
| Повреждён файл БД (не SQLite) | Карантин БД (и её `-wal`/`-shm`), создаётся новая БД, настройки при наличии импортируются из `settings.json` |
| БД от более новой версии | Не изменяется; работа без сохранения (в логе ошибка) |
| Повреждён снимок в БД | Загружается резервная копия; если её нет — мир стартует заново, ошибка в логе |

## 8. Публичный API крейта

- `Storage::{open, open_in_memory, db_schema_version, connection, begin_session, heartbeat, end_session_clean, session_info, save_world, autosave, has_world, load_latest_world, clear_world, save_settings, load_settings, append_events, load_events, load_events_since, event_count, prune_events, clear_events, integrity_ok}`.
- `SaveKind::{Autosave, Exit, Manual}`, `StoredWorld`, `SessionStart`, `StorageError::{Sqlite, Io, Json, Save, SchemaTooNew, CorruptSnapshot, InvalidData, UnsupportedSettingsVersion}`.
- Реэкспорт из `config`: `StoragePaths`, `PluginsConfig`, `write_json_atomic`, `read_json`, `quarantine_file`, `load_settings_file`, `save_settings_file`, `load_plugins_config`, `save_plugins_config`, константы имён файлов.
- `LATEST_SCHEMA_VERSION = 2`, `MIGRATIONS`, `apply_migrations`, `schema_version`, `migrate_save_payload`, `DEFAULT_EVENT_HISTORY_LIMIT = 5000`.

Тесты хранилища (`crates/desktop-kents-storage/tests/storage.rs`, 13 сценариев + 2 юнит-теста) покрывают миграции (новая БД, v1→v2, отказ для более новой), снимки и резервную копию, повреждение, отклонение невалидного снимка, миграцию v0-payload, ошибки формата, историю событий, настройки, восстановление сессий после сбоя, JSON-файлы и карантин.

## 9. Снимок мира v2 и личный профиль персонажа

- `SAVE_FORMAT_VERSION = 2` (`core/src/save.rs`). `WorldSave { format_version, saved_at_unix,
  world_time, characters, items, timers }`; `validate()` принимает только текущую версию.
- `CharacterSave` v2 дополнительно содержит необязательные поля `personality`, `mood`,
  `relationship`, `memories`, `habits`, `social` (`Option<serde_json::Value>`, `skip_serializing_if
  = "Option::is_none"`). `snapshot::build_save` сериализует соответствующие ECS-компоненты
  (канонический JSON-roundtrip), `snapshot::apply_save` разбирает каждое поле отдельно через
  `personality::load_*`; при повреждённом/несовместимом значении поле заменяется значением по
  умолчанию из пака, а персонаж, потребности, мозг, предметы и таймеры сохраняются.
- **Миграция v1 → v2** (`storage/src/migrate.rs::migrate_v1_to_v2`): проверяет
  `format_version = 1` и поднимает версию до 2. Новые поля отсутствуют — при загрузке движок
  инициализирует профиль по умолчанию из `character.json`. Снимки v0 по-прежнему проходят цепочку
  v0 → v1 → v2. Снимки с версией > `SAVE_FORMAT_VERSION` отклоняются (`UnsupportedVersion`).
- Хранилище относится к новым полям как к непрозрачному JSON и не валидирует их содержимое: даже
  заведомо испорченный профиль загружается, а движок изолированно подставляет значения по
  умолчанию. Сброс личной истории выполняется командой `ResetCharacterHistory` и сохраняется как
  обычное состояние профиля.
- Тесты: `v1_snapshot_payload_migrates_to_v2_with_optional_profile_fields`,
  `profile_fields_survive_storage_roundtrip_and_corrupt_values_stay_lenient`,
  `snapshot_roundtrips_profile_and_corrupt_fields_fall_back_per_field`.

## 10. Environment Awareness: настройки v4 и снимок v3

- **`GameSettings` schema v4** (`SETTINGS_SCHEMA_VERSION = 4`): добавлено поле
  `environment: EnvironmentSettings` (безопасные значения по умолчанию). v1/v2/v3 настройки
  поднимаются до v4 в `GameSettings::migrated(dpi)`; отсутствующий блок окружения заполняется
  дефолтами (включено активное окно/приложения/активность/контекстные реплики/взаимодействие с
  окнами/защита полного экрана; OCR, Computer Vision и Privacy Mode — выключены). В SQLite
  `settings.json` и зеркале `settings.json` сохраняются тумблеры, частота реплик, пороги,
  пользовательские правила классификации, список исключений и разрешения взаимодействия.
- **`WorldSave` format v3** (`SAVE_FORMAT_VERSION = 3`): необязательное поле
  `environment: Option<Value>` — только `EnvironmentAggregate` (секунды/сессии по категориям,
  посещения контекстов, счётчики переключений/событий/возвратов/реплик/взаимодействий).
  Живые окна, HWND, заголовки, списки процессов, ввод и содержимое экрана не сохраняются.
  `storage/src/migrate.rs`: `migrate_v2_to_v3` поднимает `format_version` 2 → 3 и добавляет
  `environment: null`; цепочка `v0 → v1 → v2 → v3` поддерживается. `snapshot::apply_save`
  разбирает агрегат лениво: повреждённое/несовместимое значение заменяется пустым агрегатом,
  не затрагивая персонажей, предметы и таймеры; live-контекст после загрузки сбрасывается и
  заполняется при следующем опросе платформы.
- Тесты: `v2_snapshot_payload_migrates_to_v3_with_optional_environment_history`,
  `environment_history_persists_aggregated_only_and_corrupt_values_are_lenient`,
  `environment_snapshot_roundtrips_aggregate_and_corrupt_field_is_lenient`,
  `environment_settings_survive_v3_to_v4_migration_and_sanitize`.
