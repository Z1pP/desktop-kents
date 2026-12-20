# Desktop Kents — краткий паспорт проекта для проверяющего агента

> Этот файл можно целиком передать другому агенту вместе с репозиторием
> `C:\Users\Lenovo\Desktop\virtual-kent` (Windows 11 x64, Rust 1.95+, edition 2024).

## 1. Что это

**Desktop Kents** — десктопное приложение (Rust), запускающее поверх рабочего стола прозрачный
оверлей с интерактивным пиксель-арт компаньоном **«Кент-алкаш»** (`drunk-kent`). Кент живёт своей
жизнью: гуляет по рабочему столу (в т.ч. на нескольких мониторах), пьёт принесённые напитки,
клянчит, работает за ноутбуком, злится, шалит (только виртуально: пузырьковая буря, лежание,
фальшивые значки, лишний мусор, перестановка бутылок), спит, отдыхает и предлагает перерывы по
таймерам. Реальные файлы, иконки, обои и чужие окна не затрагиваются. Единственное возможное
изменение в системе — необязательный автозапуск в `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
(включается только пользователем в настройках).

## 2. Стек и сборка

- Workspace (`Cargo.toml`, resolver 3): `crates/desktop-kents-{core,characters,engine,renderer,platform,plugins,storage,ui}`,
  `app/desktop-kents-app`, `tests` (`desktop-kents-tests`), плюс данные `characters/drunk-kent/`,
  `Assets/Characters/Companion/`, `plugins/`, `data/`, `docs/`, `tools/`.
- Зависимости закреплены: `bevy_ecs 0.20.1` (default-features=false, std+async_executor),
  `winit 0.30.x` (lock 0.30.13), `wgpu 31.0.1` (dx12/gles/metal/vulkan/wgsl), `raw-window-handle 0.6.2`,
  `fontdue 0.9.5`, `image 0.25.10` (png), `rusqlite 0.44` (bundled), `rodio 0.23` (playback/wav),
  `tray-icon 0.28` + `muda 0.22`, `windows-sys 0.101`, `serde`/`serde_json`, `thiserror`, `anyhow`,
  `tracing`, `rand 0.10`, `directories 6`.
- Tauri не используется — собственный рендерер и пиксельный UI внутри оверлея (см. `docs/adr/0001`).
- Запуск:
  - `cargo run -p desktop-kents-app` (debug; консоль остаётся для логов);
  - `cargo build --release -p desktop-kents-app` → `target\release\desktop-kents-app.exe`
    (Windows GUI-подсистема, **без консольного окна**);
  - `cargo test --workspace` — **262 теста, 0 ошибок** (последний прогон зелёный).
- Аргументы CLI: `--data-dir <ПУТЬ>`, `--plugins-dir <ПУТЬ>`, `--no-audio`, `--seed <ЧИСЛО>`,
  `--spawn-x <ПИКСЕЛИ>`, `--debug-personality`, `--hour <0..24>`, `-h/--help`.
  Env: `DESKTOP_KENTS_DATA_DIR`, `DESKTOP_KENTS_PLUGINS_DIR`, `DESKTOP_KENTS_DEBUG_PERSONALITY=1`, `RUST_LOG` (по умолчанию `info,wgpu_core=warn,wgpu_hal=warn,naga=warn,winit=warn`).
  При запуске из корня репозитория без `--data-dir` данные пишутся в `data/` (портативно).
- Python-инструменты (Pillow): генерация ассетов и проверка набора спрайтов (см. §8).

## 3. Оверлей и платформа (`app/desktop-kents-app/src/{host,runtime,main}.rs`, `crates/desktop-kents-platform`)

- Окно без рамки, прозрачное, всегда поверх, не в панели задач, не активируется при кликах:
  `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW` (убран `WS_EX_APPWINDOW`), `with_no_redirection_bitmap(true)`
  на Windows; порядок: показать окно → `prepare_overlay_window` → `set_click_through(true)`.
- Рендер: DX12 + DirectComposition (`Dx12SwapchainKind::DxgiFromVisual`), `Bgra8Unorm`,
  `CompositeAlphaMode::PreMultiplied`, явный `queue.present(frame)` (wgpu 31).
- **Click-through**: `set_click_through(true)` ставит `WS_EX_LAYERED | WS_EX_TRANSPARENT` +
  `SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA)` и atomic-флаг для подкласса окна
  (`WM_NCHITTEST → HTTRANSPARENT`); `false` снимает оба бита. Клики по пустому столу уходят в
  чужие приложения (проверено на тестовом WinForms-окне другого процесса), по персонажу/предметам/
  корзине/UI — перехватываются оверлеем. Winit `set_cursor_hittest` не используется (ломает DComp).
- Платформа: `DesktopPlatform` (`monitors`, `cursor_position`, `mouse_buttons`, `prepare_overlay_window`,
  `set_click_through`, `autostart_enabled/set_autostart`); `WindowsPlatform` (EnumDisplayMonitors,
  GetDpiForMonitor, GetCursorPos, GetAsyncKeyState, реестр Run), `MockPlatform` для тестов,
  `FallbackPlatform` для не-Windows.
- Release-exe: `#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]` —
  PE-подсистема GUI (2), чёрного консольного окна нет; debug-exe консольный (3).
- Трей (`tray-icon` + `muda`): «Открыть настройки», «Менеджер персонажей», «Скрыть всех / Показать
  всех», «Пауза / Продолжить», «Выход»; опрос событий в кадре.
- Аудио (`audio.rs`, `rodio`): WAV-сигналы `gulp`, `clink`, `trash`; громкость/вкл из настроек;
  `--no-audio` отключает устройство.
- Мультимониторы: `WorldGeometry::from_work_areas` (объединённые границы, рабочие области,
  отрицательные координаты, пол на каждом мониторе `floor_y_at(x)`, виртуальная корзина на полу
  самого правого монитора). При смене мониторов/масштаба `AppState` пересобирает геометрию и
  переселяет персонажей/зажимает предметы.

## 4. Встроенный персонаж `drunk-kent`

- Данные: `characters/drunk-kent/` (`manifest.json`, `character.json`, `config/items.json`,
  `sprites/kent/*.png`, `sprites/items/*.png`, `ui/*.png`, `sounds/*.wav`), вкомпилированы в
  `desktop-kents-characters` через `include_bytes!`. Регистрируются через общий `CharacterRegistry`
  (тот же формат, что у внешних паков).
- **Внешность**: чиби-пиксель-арт по референс-листу — большая копна взъерошенных тёмно-каштановых
  волос, светлая кожа, лёгкая щетина, чёрный свитер-гольф крупной вязки, тёмные брюки, тёмные
  кроссовки со светлой подошвой. Кадры **128×128 RGBA**, прозрачный фон, общий якорь — центр между
  ступнями у нижнего края (64, 124). Спрайт в мире `44×44` (`sprite = {44, 44, shadow_width: 28}`),
  на экране 132×132 px при масштабе 3x.
- **16 анимаций** (`character.json`): `idle` 8@4.0, `walk` 8@10.0, `turn` 2@8.0, `sit` 6@2.5,
  `sleeping` 6@2.2, `lying` 2@1.6, `drink` + `drink_beer`/`drink_vodka`/`drink_cola`/`drink_water`
  по 8@4.0 (looping=false), `angry` 4@7.0, `happy` 4@6.0, `begging` 4@4.5, `working` 6@3.6,
  `interacting` 4@5.0. Все кадры — горизонтальные листы.
- **Питьё**: у каждого напитка свой клип и своя бутылка в руке (зелёная beer, прозрачно-синяя vodka,
  тёмная с красной этикеткой cola, голубая water); горлышко бутылки у губ (поворот 90°), кадр
  выбирается по прогрессу употребления `1 − remaining/duration` — жест проигрывается один раз за
  напиток и не зацикливается.
- **Потребности**: `satiety`, `hydration`, `energy`, `irritation`, `work_desire`, `alcohol`
  (0..100, скорости в минуту, пороги с гистерезисом, события, фразы); уровни раздражения
  (спокойный → недовольный → раздражённый → очень раздражённый).
- **Напитки/предметы** (`config/items.json`): `beer`, `vodka`, `cola`, `water` (category `drink`,
  `consumable`: эффекты, длительность, `animation`, `waste_item`, `is_alcoholic`, звук, фраза
  благодарности), пустые бутылки `empty_bottle_{beer,vodka,cola,water}` и `crumpled_paper`
  (category `trash`, `trashable: true`). Физика: гравитация, отскок, трение, коллизии, drag&drop.
- Фразы (категории: приветствие, перерывы, отказ от работы, клянченье, шалости, благодарность и
  т.д.) и звуки `gulp`/`clink`/`trash`.

## 5. Движок (`crates/desktop-kents-engine`, ECS Bevy 0.20, фиксированный шаг 60 Гц)

- 10 состояний FSM: Idle, Walking, Drinking, Sleeping, Angry, Begging, Playing, Working,
  Interacting, Resting; взвешенный выбор действий с условиями и модификаторами от потребностей,
  антиповтор, кулдауны, детерминизм по seed (`--seed`).
- Потребности/пороги/события; таймеры (`Timers`, до 4 отображаются в UI) → `TimerFinished` →
  предложение перерыва (фраза из пака или «Братишка, может, перерывчик?», кнопка «Сделать перерыв»
  над головой, принятие кликом/командой), частота предложений Редко/Обычно/Часто + автопредложения.
- Питьё: очередь до `MAX_DRINK_QUEUE = 8`: поставить бутылку рядом → подойти → поднять → пить
  (клип из `consumable.animation`) → эффекты → пустая тара (waste). Прерывание (перемещение,
  удаление персонажа, утилизация) не теряет и не дублирует предмет.
- **Корзина**: drag&drop предметов в виртуальную корзину (подсветка корзины при наведении,
  анимация уменьшения/исчезновения, `ItemTrashed` + звук `trash`). **Авто-уборка мусора**: предмет
  категории `trash` с `trashable: true` (пустые бутылки, скомканная бумага), лежащий на полу и не
  перетаскиваемый, через `AUTO_TRASH_DELAY_SECS = 1.2` с покоя сам переводится в `BeingTrashed`
  (`items::trash_item`, `ItemTrashed` + звук `trash`), сцена плавно переносит его к центру корзины,
  уменьшает и растворяет за `TRASH_ANIM_SECS = 0.45` с, затем сущность исчезает. Перетаскивание
  обнуляет таймер покоя (`Item::age`); полные напитки, еда и прочие категории не улетают.
- Шалости при высоком раздражении: перестановка бутылок, лежание (`lying`), «пузырьковая буря»
  фраз, фальшивые виртуальные значки (`FakeIcon`, TTL, только в оверлее), лишний мусор
  (`crumpled_paper`); реальные файлы/иконки не трогаются.
- Hover/hit-test: приоритет кнопка перерыва → предметы (перетаскиваемый первым) → персонажи;
  клик по персонажу (пресс+отпускание без смещения), ПКМ — контекстное меню.
- Снимки мира (`WorldSave`, `format_version = 3`): персонажи, предметы, таймеры, личный профиль (v1→v2) и агрегат Environment Awareness (v2→v3); валидация,
  починка несогласованных данных, миграция старых payload.

## 6. UI (`crates/desktop-kents-ui`, собственный немедленный пиксельный UI в атласе)

- **Панель персонажа**: имя, состояние · уровень раздражения, «Выпито алкоголя N», шкалы
  потребностей, кнопка «Дать напиток» (раскрывает список напитков с пометками «алк.»/«б/а»; у
  внешних паков свои напитки), «Поговорить», «Покормить», «Погладить», «X». Открывается сбоку от
  персонажа (справа, у края — слева), следует за ним, прижимается к границам, не перекрывает его.
- **Контекстное меню (ПКМ)**: Поговорить, Посмотреть характеристики, Передать предмет, Погладить |
  Переместить, Скрыть, Настроить | Удалить (красным). Открывается сбоку от персонажа, не под
  курсором; клик мимо/ПКМ/Esc закрывает. «Переместить» → клик по столу переносит персонажа.
- **Настройки** (центрированное окно, 4 вкладки):
  - «Основные»: частота предложений перерыва (Редко/Обычно/Часто), автоперерывы (Вкл/Выкл),
    **«Масштаб персонажа и предметов» 1x/2x/3x**, **«Масштаб интерфейса» 1x/1.5x/2x**, эко-режим,
    звук, громкость (−/+ шаг 10 %, полоса), запуск вместе с системой. Изменения применяются и
    сохраняются сразу; при нехватке высоты экрана строки уплотняются, сноска скрывается;
  - «Таймеры»: активные таймеры с «Отмена», метка Перерыв/Работа/Обед, длительность −/+ (5..120
    мин, шаг 5) и пресеты 5/15/25/45/60, «Запустить таймер»;
  - «История»: лента событий (время + сообщение, цвет по типу), постранично «< Новее», «Старше >»,
    «К последним», прокрутка колесом;
  - «Персонажи»: «Призвать» для каждого загруженного пака, список персонажей на столе с кнопками
    «Панель», «Скрыть/Показать», «Удалить», отключённые паки и ошибки внешних паков.
- **Подсказки/тосты**: при наведении на персонажа подсказка над его головой («ЛКМ — открыть
  панель · ПКМ — действия»), иначе над курсором; подавляются при открытых панели/настройках/меню;
  тосты 3,2 с сверху по центру.
- **Масштабирование**: `world_scale = character_scale × dpi_level` (персонаж, предметы, корзина,
  пузыри, кнопка перерыва, фейк-иконки); UI: `ui_scale = UI_DENSITY_BY_DPI[dpi_level] ×
  GameSettings::ui_scale`, где плотность `[1.5, 2.5, 3.5]` для DPI-уровней 1/2/3, а
  `ui_scale ∈ {1.0, 1.5, 2.0}` (пресеты 1x/1.5x/2x). При 100 % DPI и 1x: тело текста 15 px,
  заголовки 24 px, окно настроек 780×645, панель 396 px; при 2x все элементы UI (окна, кнопки,
  шрифты, тултипы, тосты) растут вдвое. `Metrics::new` допускает 1.0..=8.0; при клампинге окна
  настроек по высоте экрана строки вкладки «Основные» уплотняются.
- **Дефолты масштаба**: schema v1: 2.0 при DPI-уровне 1, 1.0 при 2+; актуальные (v2/v3): 3.0 при
  DPI-уровне 1, 2.0 при 2 и 3; v1-настройки с прежним дефолтом автоматически мигрируют, явный
  выбор сохраняется.

## 7. Хранилище и конфиги (`crates/desktop-kents-storage`)

- SQLite (WAL, `synchronous=NORMAL`, bundled rusqlite), `user_version`-миграции до v2:
  `saves` (одна строка id=1: текущий снимок + резервная копия предыдущего), `events` (история с
  индексами), `settings` (одна строка: `schema_version`, json), `session` (heartbeat, признак
  чистого выхода).
- Автосейв каждые 30 с, сохранение при выходе (чистый shutdown), история событий сбрасывается
  каждые 4 с; при аварийном завершении (сессия «выполняется», чистый выход не отмечен) следующий
  запуск восстанавливает последний автосейв и историю, пишет предупреждение.
- Повреждённая БД/JSON уводятся в карантин `*.corrupt-<unix>`, БД пересоздаётся; БД/настройки от
  более новой схемы не изменяются (приложение работает без сохранения/с настройками по умолчанию).
- JSON рядом с БД: `settings.json` (зеркало/источник импорта, если БД пуста), `plugins.json`
  (`{"disabled": [...]}`); запись атомарная (временный файл → fsync → переименование).
- `GameSettings`, `schema_version = 3`: `launch_at_startup`, `break_frequency` (`rare`/`normal`/
  `often`), `character_scale` (1/2/3), `ui_scale` (1.0/1.5/2.0), `eco_mode`, `sound_enabled`,
  `sound_volume` (0..1), `auto_break_offers`; `sanitized()` зажимает значения и привязывает
  масштабы к ближайшему пресету; `migrated(dpi_level)` поднимает v1/v2 до v3 (v2 получает
  `ui_scale = 1.0`).

## 8. Набор спрайтов `Assets/Characters/Companion/` и внешние паки

- `Assets/Characters/Companion/` — отдельный самодостаточный пак (не зависит от движка):
  - `Character/idle/` (8), `walk/` (8), `run/` (8), `sitting/` (6), `working/` (6), `sleep/` (6) —
    PNG 128×128 RGBA, прозрачный фон; `Character/emotions/` — 10 портретов (`neutral`, `joy`,
    `smile_closed`, `sad`, `annoyed`, `surprised`, `shy`, `sleepy`, `thoughtful`, `in_love`);
    `Character/actions/<действие>/` — 10 действий по 4–6 кадров (`greet`, `thumbs_up`, `drink_tea`,
    `hold_phone`, `look_at_user`, `question`, `cover_face`, `rejoice`, `shrug`, `sit_with_phone`);
  - `Objects/` (`laptop.png`, `smartphone.png`, `cup.png`), `Effects/` (`heart`, `music`, `question`,
    `sleep_zzz`, `exclamation`, `speech_bubble`, `anger`);
  - `Atlases/` (`companion_idle`, `companion_walk`, `companion_run`, `companion_actions` — сетка 8
    колонок, 128 px, без отступов), `Previews/` (17 GIF: все анимации + `emotions.gif`), `animations.json`
    (`character`, `frame_width/height = 128`, `anchor (64,124)`, `animations.<имя>.{frames (список
    путей), frame_count, fps, loop, category, description, atlas}`, `objects`, `effects`, `atlases`),
    `README.md` (структура, таблицы, C#-примеры для WPF и WinForms: NearestNeighbor, прозрачность,
    тайминг, flip, атласы).
  - `tools/gen_companion.py` — генерация набора, `tools/check_companion.py` — 1101 проверка
    (размеры/RGBA/прозрачность/стиль, манифест↔файлы, попиксельное совпадение атласов, превью,
    объекты/эффекты, README) — проходит.
- Внешние паки (`crates/desktop-kents-plugins`): папки в `plugins/` того же формата, только данные;
  лимиты (≤256 файлов, 4 МиБ/файл, 24 МиБ всего, `manifest.json` ≤64 КиБ, `character.json`/items
  ≤2 МиБ, WAV ≤2 МиБ, сторона PNG ≤4096 px и ≤16 Мпикс, ≤64 анимаций/кадров/предметов и т.д.);
  запрет симлинков, исполняемых расширений, `entry` (WASM) и `permissions`; `api_version = "1.0"`;
  изоляция ошибок (сломанный пак не ломает встроенного, ошибка показывается на вкладке
  «Персонажи»); отключение через `plugins.json`; конфликт id/предметов отклоняет пак. Сейчас
  `plugins/` содержит только `README.md` (внешних паков нет).

## 9. Тесты и проверки

- `cargo test --workspace` — **214 тестов, 0 ошибок** на этапе Personality & Memory System (+37 тестов, см. §14); после Environment Awareness и дополнений по производительности/живости — 262 (§15–§17)
  - `desktop-kents-core` 43 (геометрия/мультимониторы, потребности, поведение, предметы, паки,
    события, снимки, настройки DPI/масштабов/миграций/схемы v3, view-model, шрифт);
  - `desktop-kents-characters` 3 (регистрация пака, напитки/тара, встроенные ассеты и трей-иконка);
  - `desktop-kents-engine` 52 (FSM, потребности, питьё и клипы по напиткам, очередь, прерывания,
    клянченье, работа/отказ, сон/отдых, все шалости, **авто-полёт мусора в корзину и сброс таймера
    перетаскиванием**, таймеры/перерыв, drag&drop/корзина, снимки/загрузка/починка, скрытие,
    детерминизм);
  - `desktop-kents-storage` 17 (миграции, снимки/бэкап, повреждения, события, настройки, сессии,
    JSON, атомарность, карантин, `PluginsConfig`);
  - `desktop-kents-plugins` 23 (валидный/битый пак, лимиты, запреты, изоляция, зависимости, конфликты);
  - `desktop-kents-renderer` 16 (атлас 2048×2048, рост, премультипликация, все листы встроенного
    пака, вершины/сортировка по z);
  - `desktop-kents-platform` 8 (геометрия, DPI, fallback/mock, мониторы Windows, курсор, автозапуск);
  - `desktop-kents-ui` 24 (панель, выбор напитка, меню, все вкладки настроек, **масштаб интерфейса
    1.5x/2x и рост всех элементов UI**, история, менеджер, Escape, клики, тосты, DPI-плотность,
    размещение меню/подсказки/тоста);
  - `desktop-kents-app` 17 (boot, сохранение/восстановление/сбой, автосейв, карантин, импорт
    `settings.json`, команды/настройки, меню/перемещение/скрытие/удаление, внешний пак, миграция
    настроек v1→v2/v3);
  - `desktop-kents-tests` 11 приёмочных (сквозной цикл UI→напиток→автосейв→«сбой»→восстановление→
    настройки/таймер→перерыв, встроенный+внешний паки + конвертация сцены/UI в валидную
    GPU-геометрию, перемещение/скрытие/показ/удаление, прерывание питья, 10 минут симуляции).
- Ручные QA-инструменты (Windows): `tools/qa_drive.ps1` (запуск с изолированным `--data-dir`,
  реальные `move/click/down/up/rclick/wheel/wait/shot` через Win32 + DPI-осознанные скриншоты),
  `tools/run_and_screenshot.ps1`.
- Что уже проверено вживую (release-exe, 1920×1080, 100 % DPI):
  - прозрачный DX12-оверлей, click-through сквозь оверлей в чужое WinForms-окно; клики по персонажу/
    UI перехватываются;
  - новый облик Кента (чиби-арт 128×128), ходьба, питьё воды (бутылка горлышком к губам), радость;
  - **авто-мусор**: после выпитой воды пустая бутылка полежала и сама улетела в корзину — в SQLite
    `drink_consumed` → `item_trashed` через 1,5 с, на кадрах бутылка на полу → исчезла;
  - **масштаб интерфейса**: 1x → 1.5x → 2x вживую (окно настроек, кнопки и шрифты растут; тосты
    «Масштаб интерфейса: 1.5x/2x»; вкладка «Основные» целиком в экране при 2x на 1080p);
  - контекстное меню, окно настроек (все вкладки), панель с выбором напитков, тосты;
  - **Personality & Memory System**: панель показывает настроение/отношения/описание/память
    («Настроение: Нежный», «Отношения: Знакомый · 24», «Помнит: Разговор с пользователем»);
    вкладка «Характер» показывает все секции; `--debug-personality` пишет трассы `action chosen`
    в Release, без флага диагностических строк нет; в SQLite появляются `memory_created`,
    `personality_changed`, `habit_formed` и др.;
  - release-exe без консоли (PE subsystem 2), debug — консольный (3).

## 10. Инструменты генерации (`tools/`)

- `pixel_art.py` — примитивы пиксель-арта, предметы, UI-иконки, звуки, старые хелперы;
- `companion_art.py` — процедурный генератор Кента 128×128 в боковом виде (пепельно-каштановые
  волосы с чёлкой, лёгкие усы и щетина, рубчатый гольф, крупная вязка; 10+ выражений лица,
  базовые клипы, лежание, 10 эмоций-портретов, 10 действий, игровые листы из 16 клипов, иконка
  трея); `kent_legacy_art.py` — архив старого генератора (предметы/эффекты переиспользуются),
  `kent_side_art.py` — эталонный боковой кадр и сравнение с фото (`docs/art/`);
- `gen_assets.py` — собирает `characters/drunk-kent/` (листы Кента, `character.json`, `tray_icon.png`
  из `companion_art`; предметы/UI/звуки/JSON);
- `gen_companion.py` + `check_companion.py` — генерация и проверка `Assets/Characters/Companion/`;
- `preview.py`, `qa_drive.ps1`, `run_and_screenshot.ps1`.

## 11. Документация

`README.md`; `docs/ARCHITECTURE.md`, `docs/PLATFORM.md`, `docs/CHARACTER_FORMAT.md`,
`docs/STORAGE.md`, `docs/TESTING.md`, `docs/SPEC_COMPLIANCE.md`, `docs/REVIEW_BRIEF.md` (этот файл);
ADR: `docs/adr/0001` (свой оверлей без Tauri), `0002` (WASM отложен, паки data-only), `0003`,
`0004`, `0005` (масштаб/DPI/пол), `0006`; `Assets/Characters/Companion/README.md` (C#-интеграция),
`plugins/README.md`.

## 12. Что честно отложено / ограничения (для проверяющего)

1. **WASM-модули поведения** отложены: внешние паки — только данные; манифест с `entry`/`permissions`
   отклоняется.
2. **Linux/macOS**: нативный адаптер `DesktopPlatform` только для Windows, на остальных —
   `FallbackPlatform` (один условный монитор, без глобального курсора/click-through/автозапуска).
3. **Живой рендер** проверен только на Windows 11 x64, одном мониторе 1920×1080, 100 % DPI;
   DPI 150–200 % и мультимониторы покрыты юнит-тестами, не живым запуском.
4. **Трей**: создание иконки и команды покрыты тестами/кодом `AppState`, но клики по области
   уведомлений вручную не проверялись.
5. **Звук**: `rodio` собран, звуки зарегистрированы, в QA использовался `--no-audio`; фактическое
   звучание не прослушивалось.
6. **Release без консоли**: stdout-логи (`tracing`) в release никуда не выводятся и в файл не
   пишутся (для отладки — debug-сборка); `--help` в release тоже некуда печатать.
7. **Масштаб интерфейса**: 2x проверен на 100 % DPI (1080p); комбинация «HiDPI 150 %+ и 2x» на
   физическом экране 1080p может не вместить всю вкладку «Основные» по высоте (окно клампится к
   экрану, строки уплотняются лишь частично).
8. **Авто-мусор** срабатывает только для категории `trash` с `trashable: true` (по конфигу пака),
   задержка покоя 1,2 с, полёт 0,45 с.
9. **Арт** процедурный (Pillow) — близкое воспроизведение референса, не попиксельная копия;
   анимация `run` есть только в отдельном наборе `Assets/Characters/Companion/`, в игре 16 клипов
   (бега как состояния FSM нет).
10. **C#-примеры** в `Assets/Characters/Companion/README.md` — документация; .NET-проекта в
    репозитории нет, примеры не компилировались и не запускались.
11. **Скрытые персонажи** не сохраняются в снимке (после перезапуска персонаж снова видим).
12. **`settings.json`** в `data/` уже мигрирован на схему v4 (`ui_scale: 1.0`, секция `environment`); обычные настройки
    из v1/v2 мигрируют при загрузке автоматически.

## 13. Что стоит проверить агенту (чек-лист)

- [ ] `cargo test --workspace` — 262 теста, 0 ошибок; `python tools/check_companion.py` — 1101 OK.
- [ ] `cargo build --release -p desktop-kents-app`; PE-заголовок release-exe: subsystem = 2 (GUI),
      запуск двойным кликом не открывает консоль; debug-exe subsystem = 3.
- [ ] Запуск из корня: `.\target\release\desktop-kents-app.exe` — прозрачный оверлей поверх окон,
      Кент в новом образе, клики по пустому месту проходят в окна под оверлеем.
- [ ] ЛКМ по Кенту → панель сбоку; «Дать напиток» → список; выбор напитка → Кент идёт, берёт,
      пьёт своим клипом (бутылка у губ), затем пустая бутылка сама улетает в корзину (~1,2 с покоя).
- [ ] ПКМ по Кенту → меню сбоку, «Настроить» → вкладка «Основные»: переключение «Масштаб
      интерфейса» 1x/1.5x/2x и «Масштаб персонажа и предметов» 1x/2x/3x сразу меняет размеры
      соответствующих элементов; «Таймеры», «История», «Персонажи» работают.
- [ ] Перетаскивание бутылки в корзину вручную; перетаскивание мусора сбрасывает таймер авто-уборки.
- [ ] Перезапуск: настройки и мир сохраняются; убийство процесса → следующий запуск восстанавливает
      последний автосейв (вкладка «История», файлы `data/`).
- [ ] Внешний пак: скопировать `characters/drunk-kent/` в `plugins/test/`, поменять `id`/имена
      предметов (см. `docs/CHARACTER_FORMAT.md`) → вкладка «Персонажи» показывает пак; битый пак не
      ломает встроенного.
- [ ] Код-ревью ключевых мест: `items.rs` (авто-мусор и `trash_item`), `data.rs`/`style.rs`/
      `settings.rs` (ui_scale), `main.rs` (windows_subsystem), `host.rs`/`windows.rs` (click-through),
      `atlas.rs` (2048), `companion_art.py`/`gen_assets.py` (генерация спрайтов).

## 14. Personality & Memory System (добавлено)

- **Ядро**: `core/src/personality.rs` — конфиги/компоненты `Personality`, `MoodState` (6 параметров,
  10 эмоций, ≤3 активных эффекта), `Relationship` (5 параметров, уровни Незнакомец/Знакомый/Друг/
  Близкий друг/Лучший друг), `MemoryBank` (short 32 / long 100 / episodic 50), `Habits` (≤32),
  `DialogueConfig`, `SocialState`, `DecisionTrace`, `CandidateTrace`; секции `character.json`:
  `personality`, `mood`, `social`, `memory`, `habits`, `dialogue` (у Кента 10 черт: общительность 75,
  ленивость 85, озорство 90, раздражительность 65, любопытство 55, привязанность 70, уверенность 80,
  упорство 40, игривость 90, самостоятельность 60).
- **Движок**: `engine/src/personality.rs` — `observation_system`, `mood_system`, `memory_system`
  (тик 1 с), `habits_system` (тик 5 с), `social_initiative_system` (greeting/request_attention/
  observation/play с кулдаунами, шансом, лимитом за час, `min_gap`, подавлением UI/drag и паузой);
  `behavior::choose_action` умножает веса на personality/mood/relationship/habit/memory/routine/
  social (клампинг, анти-нулевой fallback), хранит `DecisionTrace`; `util::say` выбирает правила
  диалога по mood/relationship_min/required_memory/required_habit/hour/cooldown/priority,
  раскрывает плейсхолдеры и соблюдает антиповтор. 12 новых `GameEvent` + команды `RejectRequest`,
  `ResetCharacterHistory`.
- **Локальное время**: `DesktopPlatform::local_hour()` (Windows `GetLocalTime`, mock/fallback 12:00),
  `LocalTime`, CLI `--hour`; никакого чтения окон/клавиатуры.
- **Хранение**: `SAVE_FORMAT_VERSION = 2`; `CharacterSave` поля `personality`, `mood`,
  `relationship`, `memories`, `habits`, `social` как `Option<Value>`; миграция v1→v2; каждое поле
  разбирается отдельно, повреждённое → дефолт пака. Сброс истории — только явной командой/кнопкой.
- **UI**: панель персонажа показывает настроение, отношения, краткое описание, любимый напиток
  (если привычка сформирована), последнее воспоминание/привычку; при 2x UI + открытом списке
  напитков строки скрываются динамически. В настройках 5 вкладок: «Основные», «Таймеры», «История»,
  «Персонажи», **«Характер»** (секции Личность/Настроение/Отношения/Привычки/Память, выбор
  персонажа, «Сбросить историю» с подтверждением вторым нажатием; компактная раскладка при 2x).
- **Приложение**: `--debug-personality` / `DESKTOP_KENTS_DEBUG_PERSONALITY=1` (по умолчанию выкл.,
  логи с target `personality`), `--hour`; `AppState::sync_social_gate` подавляет инициативы при
  открытых панели/меню/настройках/списке/режиме перемещения или перетаскивании.
- **Тесты (+37, всего 214)**: core 43 (+6), engine 52 (+17, включая 24 ч симуляцию с ускоренным
  шагом 1 с), storage 2+15 (+2), ui 24 (+3), app 17 (+3), acceptance 11 (+6, сценарии A–F).
- **Проверить вживую**: вкладка «Характер» (секции, переключение персонажей, двойное подтверждение
  сброса), блок личности в панели, формирование любимого напитка после 4 напитков, появление
  социальных инициатив после закрытия настроек/панели (и отсутствие при открытом UI), сохранение
  профиля после перезапуска, отсутствие консоли у Release.

## 15. Environment Awareness (восприятие окружения Windows — добавлено)

- **Platform**: `DesktopPlatform::environment_snapshot(&EnvironmentSettings)`, `environment_event_pending()`,
  `environment_available()`; Windows-адаптер `platform/src/windows_env.rs` (`EnumWindows`,
  `GetForegroundWindow`, `GetWindowTextW` только после фильтрации, tool/no-activate/cloaked/own
  process/ignored/disabled отсекаются до чтения заголовка, `DwmGetWindowAttribute` bounds/cloaked,
  `GetWindowRect`/`GetWindowPlacement`, `IsWindowVisible/IsIconic`, `MonitorFromWindow` +
  `GetMonitorInfoW` для fullscreen, `GetLastInputInfo` — только idle-секунды, ToolHelp +
  `QueryFullProcessImageNameW`, `SetWinEventHook`/`UnhookWinEvent` — atomic dirty-флаг).
  `MockPlatform.environment_snapshot` — детерминированные снимки для тестов.
- **Core**: `core/src/environment.rs` — `ApplicationCategory` (11), `WindowRect`, `WindowInfo`,
  `ApplicationInfo`, `UserActivity`, `EnvironmentContextKind`, `EnvironmentContext` (ECS-ресурс),
  `EnvironmentSettings`/`ApplicationRule`, `EnvironmentEvent`/`EnvironmentEventRecord`,
  `EnvironmentAggregate`, `CharacterEnvironmentProfile`, компоненты `WindowPose` и
  `EnvironmentReactionState`, встроенная таблица `BUILTIN_APPLICATION_RULES` + пользовательские
  override/исключения/разрешение взаимодействия. Секция `character.json` `environment`
  (интересы категорий, `context_modifiers`, `window_animations`), фразы `env_*` (15) и 4 правила
  диалога у Кента. `GameEvent::EnvironmentEvent(record)`, `GameCommand::WindowInteraction`,
  `WalkPurpose::WindowPerch`, `CandidateTrace.environment`.
- **Engine**: `engine/src/environment.rs` — `environment_system` (нормализация, классификация,
  активность с гистерезисом, контекст включая `FrequentSwitching`/`LongSession`, значимость,
  дедупликация 500 мс, фильтр `min_significance`, события, агрегат), `environment_reaction_system`
  (наблюдения настроения/памяти `Observation::EnvironmentContext`, отложенные отменяемые
  контекстные реплики с частотой/кулдауном/лимитом за час/антиповтором/зависимостью от личности,
  настроения, отношений), `window_interaction_system` (визуальные позы на верхней границе окна/
  рядом, следование за геометрией, снятие при минимизации/полноэкранном режиме/скрытии, без
  управления реальными окнами), `behavior_factor` (мягкий 0.75..1.35 + буст `Walking` ×6 при
  `pending_approach`). Порядок шага: `environment_system` перед `observation_system`,
  `environment_reaction_system` после `habits_system`, `window_interaction_system` после
  `movement_system`. `GameWorld::{submit_environment_snapshot, environment_context,
  environment_aggregate, request_window_interaction}`.
- **UI**: 6-я вкладка настроек «Окружение»: страница «Основное» (Enable Awareness, Privacy Mode,
  Track Active Window, Track Open Applications, Track User Activity, Context Dialogue, Window
  Interaction, Fullscreen Protection, OCR, Computer Vision; частота реплик; пороги
  бездействия/отсутствия/долгой работы) и «Приложения» (11 категорий, текущий контекст, список
  приложений с «Игнор/Вернуть», циклом категории, «Окно»). `UiData.environment`.
- **Настройки/хранение**: `GameSettings` schema **v4** (+`environment`), `WorldSave` format **v3**
  (+`environment: Option<Value>` — только агрегат), миграции v3→v4 и v2→v3; Privacy Mode/выключение/
  игнорирование не собирают и не эмитят события; ввод/буфер/заголовки/экран не сохраняются и не
  передаются в сеть.
- **Приложение**: `AppState::poll_environment` в `tick` — неблокирующие request/take к фоновому
  воркеру платформы (`desktop-kents-env`), интервал `update_interval_ms` (1 с) или ранний
  WinEvent-hint (дебаунс 0.15 с); при паузе/привате/выключении запросы не ставятся, гонные
  снимки отбрасываются; `AppState::environment_diagnostics()` и debug-лог `environment polling
  stats` (target `environment`, раз в 10 с) показывают нагрузку/латентность.
- **Тесты этапа 0–6 (+40, было 254)**: core 51 (+8), platform 10 (+2, включая реальный
  Win32-снимок), engine 68 (+16), storage 19 (+2), ui 26 (+2), app 19 (+2), acceptance/tests 19
  (+8: сценарии 1–10 ТЗ через реальные клики UI + сквозной Window Interaction); после дополнения
  §16 — **261 тест** (`core 52`, `platform 13`, `engine 70`, `app 20`), после §17 — **262 теста**
  (`engine 71`). `cargo test --workspace` зелёный.
- **Живая проверка Release (1920×1080, 100 % DPI)**: реальный снимок Windows обнаружил
  Chrome (Браузер), Telegram (Общение), Openchamber (Неизвестно); в SQLite появились
  `environment_application_opened`, `environment_foreground_changed`, `environment_user_away`,
  `environment_context_changed`, `memory_created`, `mood_changed`; вкладка «Окружение» показывает
  все тумблеры/пороги, страница «Приложения» — «Сейчас: Openchamber · Неизвестно · Активен» и
  строки Chrome/Openchamber/Telegram с кнопками категории/«Окно»/«Игнор».
- **Ограничения**: OCR/Computer Vision/UI Automation (этап 7) не подключены — флаги в настройках
  выключены по умолчанию и помечены «не подключён»; сеть/LLM не используются.

## 16. Производительность и устойчивость (дополнение)

- **Фоновый воркер восприятия**: `WindowsEnvironmentMonitor` поднимает поток `desktop-kents-env`
  (condvar, `request_snapshot`/`take_snapshot`, коалесцинг pending-запросов, последний готовый
  снимок, `shutdown` + `join` в `Drop`). Win32 API больше не вызываются в кадре: `poll_environment`
  в `tick` только ставит запрос и забирает готовый снимок. `DesktopPlatform` получил
  `environment_collection_async`, `request_environment_snapshot`, `take_environment_snapshot`,
  `environment_stats`; синхронный `environment_snapshot` оставлен для mock/fallback/тестов.
  `EnvironmentPollStats` — requests/captures/coalesced/dropped + `last/max_capture_us` +
  `last/max_latency_us`.
- **Диагностика нагрузки**: `AppState::environment_diagnostics()` (`platform` stats, `submitted`,
  `discarded`, `last_poll_us`, `max_poll_us`); при `RUST_LOG=warn,environment=debug` раз в 10 с
  выводится `environment polling stats`. Privacy Mode/выключение/пауза не ставят запросы, а
  готовые/гонные снимки отбрасываются (`discarded`).
- **UWP/elevated**: `ApplicationFrameHost.exe` разрешается в реальный процесс через дочерний
  `Windows.UI.Core.CoreWindow` (`EnumChildWindows`); при отказе `OpenProcess` (elevated/protected)
  имя процесса берётся из ToolHelp (`resolve_process_identity`), path-подсказка теряется, но
  приложение продолжает наблюдаться и классифицироваться.
- **Мультимонитор/DPI**: `compute_window_anchor` проверяет отдельные `WorkArea`, а не union
  bounds (offset/stacked-мониторы, разрывы, 3x-масштаб); `WorldGeometry::{monitor_index_near,
  floor_y_at_point}` и point-aware снятие позы возвращают персонажа на пол монитора насеста.
- **ECS без лишних аллокаций**: `environment_system`/`environment_reaction_system` используют
  `World::resource_scope` вместо клонирования `EnvironmentTracker` каждый шаг; `write_context`
  обновляет `EnvironmentContext` на месте и клонирует приложения только при изменениях;
  `window_interaction_system` копирует только нужные поля контекста.
- **Тесты (+7, всего 261)**: platform 13 (+3), core 52 (+1), engine 70 (+2), app 20 (+1);
  `cargo test --workspace` — 262 теста, 0 ошибок; `python tools/check_companion.py` — 1101 OK.
- **Живой QA Release** (`target/qa_env_perf`, `RUST_LOG=warn,environment=debug`, PE subsystem 2,
  размер 17 205 248 байт): 15 запросов / 15 захватов, coalesced=0, dropped=0,
  `capture_us_last=6901`, `capture_us_max=8582`, `latency_us_last=6923`, `latency_us_max=8616`,
  `submitted=15`, `discarded=0`, `poll_us_last=1`, `poll_us_max=12`, `async_worker=true`; в SQLite
  обнаружены Chrome/Telegram/Openchamber, `memory_created`, `mood_changed`.
- **Остаточные ограничения**: UI Automation/OCR/CV (этап 7) не подключены; UWP-фрейм без
  найденного дочернего `CoreWindow` пропускается как shell-хелпер; elevated-fallback не даёт
  path-подсказку для классификации по папке; DPI-awareness обеспечивается winit (per-monitor v2).

## 17. Живость Window Interaction (кулдаун удалён)

- Удалены `EnvironmentSettings::window_interaction_cooldown_secs` (240 с), `WindowPose::cooldown_secs`
  и `WINDOW_INTERACTION_PROBE_SECS` (15 с); `fresh_environment_components()` создаёт чистую позу без
  стартовой задержки, `release_window_pose(world, entity)` больше не выставляет кулдаун.
- `window_interaction_system` в `Idle` разыгрывает на каждом шаге (60 Гц)
  `0.02 × window_interaction_interest × interest(category) × curiosity × playful` (clamp `0..0.25`);
  при неудаче повторяет на следующем шаге, после позы/смены окна может подойти сразу. Гейты
  privacy/fullscreen/ignore/UI/FSM сохранены, длительность позы 14–26 с.
- Старые `settings.json`/SQLite с удалённым полем загружаются без ошибок (неизвестное поле
  игнорируется).
- Тесты (+1): `window_interaction_is_lively_without_cooldown` (engine 71); обновлены 4 теста,
  полагавшиеся на кулдаун. `cargo test --workspace` — **262 теста, 0 ошибок**.
- Release пересобран: 17 199 616 байт, PE subsystem 2. Живой запуск (PID 19004) с текущим `data/`:
  первое автосохранение уже содержит `window_interactions = 1` (до изменения — 0 из-за 240-секундного
  стартового кулдауна); Кент самостоятельно подошёл к активному окну, завершил взаимодействие и
  продолжил поведение по FSM.
- Идеи следующего шага: разнообразие поз и микрожесты, ручные действия в контекстном меню,
  реакция на перетаскивание/ресайз окна с сидящим Кентом, больше микрореакций и пузырьков эмоций,
  пресет «Живость» в настройках, взаимодействие с предметами на окнах, затем этап 7 (UI Automation
  read-only, локальные OCR/CV по отдельному согласованию).
