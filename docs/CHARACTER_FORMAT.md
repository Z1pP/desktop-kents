# Формат пака персонажа

Персонаж — это папка с данными. Встроенный «Кент-алкаш» (`characters/drunk-kent/`) и внешние паки из `plugins/` используют один и тот же формат, один тип `CharacterPack` и один реестр `CharacterRegistry`. Движок не знает конкретных идентификаторов персонажей: всё поведение читается из данных.

## 1. Структура папки

```text
characters/drunk-kent/            (или plugins/<любая-папка>/)
├── manifest.json                 метаданные и версия API
├── character.json                внешний вид, потребности, поведение, фразы, анимации, звуки
├── config/
│   └── items.json                определения предметов (напитки, тара, мусор) — как встроенный пак
├── sprites/
│   ├── kent/*.png                горизонтальные листы кадров анимаций
│   └── items/*.png               спрайты предметов (один кадр)
├── sounds/*.wav                  WAV-файлы звуковых реплик
└── ui/*.png                      (необязательно) UI-спрайты пака → ключи атласа "ui:<имя>"
```

- `manifest.json` и `character.json` лежат в корне папки пака.
- Пути ассетов в `character.json`/`items.json` указываются относительно каталога `assets` из манифеста (`"."` — корень пака).
- Если есть `config/items.json`, его список `items` заменяет поле `items` из `character.json` (единый источник предметов; так сделано и во встроенном паке).
- Все файлы — только данные: PNG, WAV, JSON.

## 2. `manifest.json`

```json
{
  "id": "drunk-kent",
  "name": "Кент-алкаш",
  "version": "1.0.0",
  "author": "Desktop Kents",
  "description": "Добродушный кент с взъерошенными волосами и щетиной, в чёрном свитере крупной вязки и с ноутбуком: любит пиво, не любит работать и обожает перерывчики.",
  "entry": null,
  "assets": ".",
  "api_version": "1.0",
  "permissions": [],
  "dependencies": []
}
```

| Поле | Назначение |
|---|---|
| `id` | Уникальный идентификатор пака: 1–64 символа, строчные латинские буквы, цифры, `-`, `_`, начинается с буквы/цифры |
| `name`, `version`, `author`, `description` | Отображаются в менеджере персонажей |
| `entry` | Задел под WASM-модуль поведения. **В v1 должен быть `null`/пустым** — иначе пак отклоняется (`WasmNotSupported`) |
| `assets` | Каталог ассетов внутри пака (`"."` или относительный безопасный путь) |
| `api_version` | Версия API пака; поддерживается мажор `1` (`1.x`); `2.0`, `0.9` и т. п. отклоняются (`ApiIncompatible`) |
| `permissions` | Задел под права WASM-модулей. **В v1 должен быть пустым** — иначе `PermissionsNotAllowed` |
| `dependencies` | Список `id` других паков, которые должны быть зарегистрированы (встроенные или загруженные внешние). Проверяется до регистрации; циклические и ссылающиеся на отсутствующие паки отклоняются |

## 3. `character.json`

Секции (полный пример со всеми значениями — `characters/drunk-kent/character.json`):

### `id`, `name`, `description`, `sprite`

- `id` обязан совпадать с `manifest.id`.
- `sprite: { width, height, shadow_width? }` — базовые размеры спрайта (пиксели пака при масштабе 1) и ширина мягкой тени под ногами. У встроенного Кента кадры 128×128, а `sprite = {44, 44, shadow_width: 28}`: на экране спрайт занимает 44×44 мировых пикселя (132×132 px при масштабе 3x), персонаж нарисован вписанным в кадр с общим якорем — центр между ступнями у нижнего края. Отдельный самодостаточный набор этих же кадров для других рантаймов лежит в `Assets/Characters/Companion/` (см. его `README.md`).

### `animations` и `state_animations`

```json
"animations": {
  "idle":  { "sheet": "sprites/kent/idle.png",  "frame_width": 128, "frame_height": 128, "frames": 8, "fps": 4.0, "looping": true },
  "walk":  { "sheet": "sprites/kent/walk.png",  "frame_width": 128, "frame_height": 128, "frames": 8, "fps": 10.0, "looping": true }
},
"state_animations": {
  "idle": "idle", "walking": "walk", "drinking": "drink", "sleeping": "sleeping",
  "angry": "angry", "begging": "begging", "playing": "happy", "working": "working",
  "interacting": "interacting", "resting": "sit"
}
```

- Лист — горизонтальная полоса кадров: ширина PNG = `frame_width × frames`, высота = `frame_height`. Для внешних паков это проверяется по факту декодирования PNG.
- Для каждого из 10 состояний FSM (`idle`, `walking`, `drinking`, `sleeping`, `angry`, `begging`, `playing`, `working`, `interacting`, `resting`) должна существовать анимация.
- Клип `lying` (если есть) используется для шалости «лежать на полу».
- Анимация употребления напитка берётся из `consumable.animation` (по умолчанию `"drink"`, должна существовать в `animations`).

### `needs`

```json
{ "id": "satiety", "name": "Сытость", "initial": 70, "min": 0, "max": 100, "rate_per_minute": -0.9,
  "thresholds": [ { "value": 35, "direction": "below", "event": "hungry", "hysteresis": 6, "phrase": null } ] }
```

- Обязательны шесть стандартных потребностей: `satiety`, `hydration`, `energy`, `irritation`, `work_desire`, `alcohol`; можно добавлять свои.
- `rate_per_minute` — базовое изменение в минуту; `behavior.state_need_rates` добавляет модификаторы по состояниям.
- `thresholds`: `direction` — `below` (срабатывает при падении до значения) или `above` (при росте); `hysteresis` — запас в пунктах для повторного «взведения» порога; `event` — имя события `need_threshold`; `phrase` (или само `event`) — категория фраз в `phrases`, которую персонаж произносит при срабатывании.

### `behavior`

| Поле | Смысл |
|---|---|
| `options[]` | Взвешенные действия: `state` (только выбираемые FSM-состояния: idle, walking, sleeping, begging, playing, working, resting), `weight`, `conditions[]` (`need`, `min`/`max`/`above`/`below`), `modifiers[]` (`need`, `factor`, пороги), `duration: [min, max]` (сек), `cooldown_secs` |
| `repeat_penalty`, `recent_memory` | Штраф к весу недавно выбранных состояний и глубина истории |
| `state_durations` | Длительность состояния `[min, max]` сек |
| `state_need_rates` | Дополнительные скорости потребностей в состояниях (сон восстанавливает энергию, работа тратит и т. п.) |
| `cooldowns` | Минимальное время между повторами состояний |
| `irritation_thresholds` | Три возрастающих порога уровней раздражения (по умолчанию 25/50/75) |
| `anger_exit_threshold` | Порог выхода из состояния `Angry` |
| `neglect` | Рост раздражения, если персонажа долго игнорируют |
| `work` | Роллы желания работать: интервал, шанс, диапазоны, условия отказа |
| `breaks` | Шансы предложить перерыв после таймера и интервалы автопредложений для частот «редко/обычно/часто», кулдауны, длительность оффера, таймауты |
| `pranks` | Интервалы и веса шалостей: `move_bottle`, `lie_down`, `bubble_storm`, `fake_icons`, `extra_litter` |
| `begging` | Параметры клянченья (обида при игнорировании, успокоение при выполнении) |
| `drinking` | Смещение точки, куда ставится бутылка, дистанция подбора и т. п. |
| `movement` | Скорость ходьбы, гравитация, дистанции прогулок, «пошатывание» при опьянении |
| `feed_effect`, `talk_effect`, `pet_effect` | Изменения потребностей от взаимодействий |
| `give_while_angry_irritation` | Успокоение при напитке в состоянии злости |
| `idle_mutter_interval`, `phrase_cooldown`, `threshold_speech_cooldown`, `work_desire_initial` | Тайминги фраз и начальное желание работать |

### `phrases`

Словарь `категория → список строк`. Категории, используемые движком: `greeting`, `talk`, `pet`, `feed`, `thanks_drink`, `thanks_vodka`, `thanks_soda`, `thanks_water` (из `consumable.thanks_phrase`), `begging`, `beg_ignored`, `hungry`, `thirsty`, `tired`, `displeased`, `irritated`, `very_irritated`, `calm`, `angry`, `break_offers`, `break_accepted`, `break_ignored`, `refuse_work`, `work`, `wants_work`, `idle_mutter`, `tipsy`, `drunk`, `prank_icons`, `prank_bottles`, `prank_lie`, `prank_litter`. Категории порогов совпадают с `event`/`phrase` порогов потребностей. Если категории нет, движок использует разумный запасной вариант (например, для предложения перерыва — `"Братишка, может, перерывчик?"`).

### `panel`

```json
"panel": { "needs": ["satiety", "hydration", "energy", "irritation", "work_desire", "alcohol"],
           "show_total_drinks": true, "drinks_label": "Выпито алкоголя" }
```

Порядок полос в панели персонажа, показывать ли счётчик выпитого алкоголя и его подпись.

### `sounds`

```json
"sounds": { "gulp": { "file": "sounds/gulp.wav", "volume": 0.8 }, "trash": { "file": "sounds/trash.wav", "volume": 0.7 } }
```

Имя звука (cue) → WAV-файл и громкость `0..=1`. События `GameEvent::Sound { cue }` порождаются движком (питьё, утилизация и т. п.); хост проигрывает их через `rodio`, если звук включён и есть аудиоустройство. WAV проверяется на заголовок RIFF/WAVE и размер.

## 4. Предметы (`config/items.json`)

```json
{
  "schema_version": 1,
  "items": [
    {
      "id": "vodka",
      "name": "Водка",
      "category": "drink",
      "sprite": "sprites/items/vodka.png",
      "size": [10, 22],
      "physics": { "restitution": 0.22, "friction": 470, "mass": 1.0 },
      "consumable": {
        "effects": [ { "need": "alcohol", "amount": 42 }, { "need": "irritation", "amount": -14 } ],
        "duration_secs": 2.2,
        "animation": "drink",
        "waste_item": "empty_bottle_vodka",
        "waste_count": 1,
        "is_alcoholic": true,
        "thanks_phrase": "thanks_vodka",
        "sound": "gulp"
      },
      "tags": ["alcohol", "strong"]
    }
  ]
}
```

- `id` предметов глобально уникальны среди всех зарегистрированных паков (конфликт приводит к отклонению пака без изменения реестра). Поэтому внешнему паку со своими напитками нужно уникальное префиксное имя (например, `friend_pack_beer`).
- `category`: `drink`, `food`, `trash`, `game`, `decor`, `tool`, `special` (или собственная строка). Напитки (`drink` с `consumable` и `giveable != false`) попадают в список «Дать напиток».
- `size` — размер спрайта в базовых пикселях; `sprite` — PNG в ассетах пака.
- `consumable`: `effects` (изменения потребностей по завершении), `duration_secs`, `animation` (имя клипа из `animations`), `waste_item`/`waste_count` (пустая тара; ссылка должна существовать), `is_alcoholic` (учитывается в счётчике выпитого алкоголя), `thanks_phrase` (категория фраз), `sound` (cue).
  - Во время употребления сцена берёт клип из `consumable.animation` и распределяет его кадры равномерно по всей длительности `duration_secs` (прогресс 0→1): подъём бутылки → глотки → опускание. Жест проигрывается ровно один раз за напиток и не зацикливается, какой бы ни была длительность.
  - У встроенного Кента для каждого напитка свой клип с «своей» бутылкой: `beer` → `drink_beer` (зелёная), `vodka` → `drink_vodka` (прозрачно-синяя), `cola` → `drink_cola` (тёмная с красной этикеткой), `water` → `drink_water` (голубая). Клип `drink` (8 кадров, как `drink_beer`) остаётся общим запасным вариантом для `state_animations.drinking` и паков без собственных клипов.
- `physics`: `gravity_scale`, `restitution`, `friction`, `mass`, `solid`.
- `giveable` (по умолчанию `true`), `trashable` (по умолчанию `true`), `tags[]`.
- **Автоматический мусор.** Предметы категории `trash` с `trashable: true` (у Кента — `empty_bottle_beer/vodka/cola/water`, `crumpled_paper`) после падения на пол лежат ~1,2 с (`AUTO_TRASH_DELAY_SECS`) и затем сами улетают в виртуальную корзину с анимацией уменьшения (`BeingTrashed`, событие `item_trashed`, звук `trash`), после чего исчезают. Перетаскивание мусора сбрасывает таймер покоя (можно утащить вручную или подержать в руках); полные напитки и прочие категории не автоутилизируются.

## 5. Внешние паки (`plugins/`)

Внешний пак — подпапка в каталоге `plugins/` (рядом с exe или в текущем каталоге; переопределяется `--plugins-dir` / `DESKTOP_KENTS_PLUGINS_DIR`). Загрузчик (`desktop-kents-plugins`):

1. Читает каталог рекурсивно, **только в память**, без записи. Символические ссылки, специальные файлы и файлы с исполняемыми расширениями (`exe`, `dll`, `wasm`, `bat`, `cmd`, `ps1`, `js`, `py`, `sh`, `lnk`, `reg`, `msi`, …) отклоняют пак (`UnsafePath`, `ForbiddenFile`).
2. Проверяет лимиты (`PackLimits::default()`): не более 256 файлов, 4 МиБ на файл, 24 МиБ суммарно, `manifest.json` ≤ 64 КиБ, `character.json`/`config/items.json` ≤ 2 МиБ, WAV ≤ 2 МиБ, сторона изображения ≤ 4096 px и ≤ 16 Мпикс, ≤ 64 анимаций, ≤ 64 кадров в клипе, ≤ 64 предметов, ≤ 400 строк в категории фраз, ≤ 400 символов в строке.
3. Разбирает и валидирует `manifest.json` (включая `api_version`), запрещает `entry` и `permissions`.
4. Разбирает `character.json`, подмешивает `config/items.json` (`schema_version` 1), проверяет структурную валидность определения (`validate_definition`).
5. Декодирует каждый PNG анимации и сверяет размеры с `frame_width × frames` × `frame_height`; декодирует спрайты предметов и `ui/*.png`; проверяет WAV.
6. Проверяет уникальность `id` пака (среди встроенных и ранее загруженных) и зависимости (до неподвижной точки: пак, зависящий от отклонённого пака, тоже отклоняется; зависимость на себя — ошибка).
7. Регистрирует валидные паки; ошибки регистрации (например, конфликт `id` предмета) не меняют реестр.

**Изоляция ошибок.** Проблемный пак никогда не мешает встроенному Кенту и другим пакам: каждая ошибка попадает в `ExternalPackScan.failed` (каталог, id при возможности, `PluginError` с категорией), логируется предупреждением и показывается на вкладке «Персонажи» окна настроек. Пустой или отсутствующий каталог `plugins/` — не ошибка.

**Отключение пака.** Файл `plugins.json` в каталоге данных:

```json
{ "disabled": ["neighbor-pack"] }
```

Отключённые паки пропускаются до чтения ассетов (читается только `manifest.json`, чтобы узнать `id`) и отображаются в менеджере как отключённые. Изменения вступают в силу после перезапуска приложения.

### Как сделать внешний пак

1. Скопируйте `characters/drunk-kent/` в `plugins/my-kent/`.
2. В `manifest.json` задайте новые `id` (например, `my-kent`) и `name`.
3. В `character.json` приведёте `id` к новому, поменяйте имя, спрайты, фразы, поведение.
4. Если оставляете предметы — переименуйте их `id` (и ссылки `waste_item`) с уникальным префиксом, иначе регистрация упадёт из-за конфликта с предметами встроенного пака; спрайты можно переиспользовать из своей папки.
5. Запустите приложение: пак появится в менеджере персонажей («Призвать») или в списке ошибок, если что-то не так.

## 6. Ключи атласа рендерера

| Ключ | Что содержит |
|---|---|
| `"{pack_id}:{имя анимации}"` | Лист анимации (горизонтальные кадры) |
| `"{pack_id}:{путь спрайта предмета}"` (например, `drunk-kent:sprites/items/beer.png`) | Спрайт предмета (1 кадр) |
| `"ui:{имя}"` | UI-спрайты: `bin`, `fake_folder`, `fake_txt`, `fake_app`, `fake_trash`, `tray_icon` (встроенные), а также `ui/<имя>.png` из пака |

Атлас — одна RGBA8-текстура (премультиплицированная альфа), сэмплирование nearest, без mipmap.

## 7. Проверка и ошибки

- Манифест: `PackError::{Invalid, ApiIncompatible, Validation, DuplicateId, DuplicateItem}`.
- Загрузчик: `PluginError` с категориями `io`, `path`, `forbidden_file`, `limit`, `api`, `wasm`, `permissions`, `manifest`, `validation`, `asset`, `dependency`, `duplicate`.
- Определение дополнительно проверяет: совпадение `id`, наличие всех 10 базовых анимаций, стандартных потребностей, корректность порогов (строго возрастающие, в `0..=100`), ссылок предметов на спрайты и `waste_item`, ссылок условий/модификаторов на существующие потребности, `animation` в `consumable` — на существующий клип, громкости звуков в `0..=1`.

## 8. Секции личности, настроения, памяти, привычек и диалогов

Все шесть секций необязательны: при отсутствии используются безопасные значения по умолчанию
(`#[serde(default)]`), поэтому старые паки и внешние data-only паки продолжают работать. Значения
валидируются при регистрации пака (`validate_definition` → `personality::validate_sections`).

### `personality`

```json
"personality": {
  "traits": {
    "sociability": 75, "laziness": 85, "mischievousness": 90, "irritability": 65,
    "curiosity": 55, "affection": 70, "confidence": 80, "persistence": 40,
    "playfulness": 90, "independence": 60
  }
}
```

Десять черт, каждая `0..=100`. Влияют на веса действий (`personality_factor`), скорость адаптации
и силу реакций настроения (`mood.event_reactions.*.trait_influence`). Базовые значения
восстанавливаются при сбросе личной истории.

### `mood`

```json
"mood": {
  "initial": {"happiness": 55, "stress": 14, "loneliness": 24, "excitement": 48, "confidence": 58, "affection": 48},
  "baseline": {"happiness": 55, "stress": 12, "loneliness": 22, "excitement": 45, "confidence": 55, "affection": 48},
  "recovery_per_min": 0.015, "stress_decay_per_min": 0.25, "excitement_decay_per_min": 0.2,
  "loneliness_per_min": 0.06, "max_active_effects": 3,
  "event_reactions": {
    "talk": {
      "delta": {"happiness": 2, "loneliness": -4},
      "emotion": "happy", "intensity": 18, "duration_secs": 10,
      "trait_influence": {"sociability": 0.5}
    }
  }
}
```

Шесть параметров (`happiness`, `stress`, `loneliness`, `excitement`, `confidence`, `affection`)
в `0..=100`; эмоции: `neutral`, `happy`, `sad`, `annoyed`, `angry`, `excited`, `lonely`, `sleepy`,
`affectionate`, `curious`. `max_active_effects` по умолчанию 3 (допустимо 1..=8). Ключи реакций:
`talk`, `pet`, `feed`, `give_drink`, `play`, `drink_alcoholic`, `drink_soft`, `ignored`, `rejected`,
`work_done`, `prank`, `break_accepted`. Если задать `event_reactions` в JSON, карта заменяется
целиком (перечислите нужные реакции). `trait_influence`: множитель реакции
`1 + Σ ((trait − 50)/50) × influence`, зажатый в `0.2..=2.5`.

### `social`

```json
"social": {
  "check_interval_secs": 5, "initial_delay_secs": 20, "min_gap_secs": 30,
  "max_per_hour": 8, "max_active": 8, "ui_suppress_grace_secs": 10,
  "min_route_factor": 0.75, "max_route_factor": 1.35,
  "initiatives": {
    "greeting": {"enabled": true, "cooldown_secs": 200, "chance": 0.7, "priority": 1.0},
    "request_attention": {"enabled": true, "cooldown_secs": 280, "chance": 0.65, "priority": 2.0, "min_friendship": 10},
    "observation": {"enabled": true, "cooldown_secs": 190, "chance": 0.6, "priority": 1.5},
    "play": {"enabled": true, "cooldown_secs": 300, "chance": 0.6, "priority": 2.5, "min_friendship": 15}
  },
  "relationship": {
    "levels": [20, 40, 60, 80],
    "talk_gain": {"trust": 1.0, "friendship": 2.0, "familiarity": 2.0, "attention": 6.0, "affection": 0.8},
    "rejected_penalty": {"trust": -1.2, "friendship": -2.0, "familiarity": 0, "attention": -3.0, "affection": -1.0}
  },
  "routine": [
    {"start_hour": 23, "end_hour": 6, "label": "Ночь",
     "preferences": {"sleeping": 1.35, "resting": 1.15, "playing": 0.8, "working": 0.8}}
  ]
}
```

`relationship.levels` — возрастающие пороги дружбы (0..100) для уровней `acquaintance`, `friend`,
`close_friend`, `best_friend` (`stranger` ниже первого порога). Доступные дельты: `talk_gain`,
`pet_gain`, `feed_gain`, `drink_gain`, `play_gain`, `work_gain`, `break_gain`,
`rejected_penalty`, `ignored_penalty`, `hourly_drift` (поля `trust`, `friendship`, `familiarity`,
`attention`, `affection`). `routine[*].preferences` — множители состояний (`idle`, `walking`,
`sleeping`, `begging`, `playing`, `working`, `resting`), интервалы часов поддерживают переход через
полночь (`start_hour = 23`, `end_hour = 6`).

### `memory`

```json
"memory": {
  "short_term_limit": 32, "long_term_limit": 100, "episodic_limit": 50,
  "importance_decay_per_hour": 1.6, "forget_threshold": 4.0,
  "aggregate_min_repetitions": 3, "episodic_importance_threshold": 55.0, "max_importance": 100.0
}
```

Записи создаются только из реальных наблюдений и имеют поля `id`, `type` (`interaction`, `gift`,
`drink`, `pet`, `play`, `work`, `rest`, `prank`, `conflict`, `social`, `routine`, `habit`,
`observation`, `preference`), `time`, `subject`, `object`, `importance`, `emotion`, `context`,
`repetitions`. Повторяющиеся краткосрочные записи агрегируются в долгосрочные; важные
(`>= episodic_importance_threshold`) переносятся в эпизодические; важность затухает.

### `habits`

```json
"habits": {
  "max_habits": 32, "formation_repetitions": 4, "strength_per_repetition": 25,
  "max_strength": 100, "decay_per_hour": 8, "forget_threshold": 5, "reinforce_strength": 20
}
```

Ключи привычек: `drink_preference:<item_id>` (любимый напиток), `activity:<state>`
(`playing`, `working`, `walking`, `resting`, `sleeping`, `begging`), `interaction:<kind>`
(`talk`, `pet`, `feed`, `break`). Привычка формируется после `formation_repetitions` повторов;
сформированная привычка усиливает вес соответствующего состояния, а любимый напиток — вес
`begging`. Сила затухает без подкрепления; ниже `forget_threshold` привычка забывается.

### `dialogue`

```json
"dialogue": {
  "anti_repeat_window": 4, "default_rule_cooldown_secs": 30,
  "rules": [
    {
      "id": "talk_friend", "category": "talk", "mood": "happy",
      "relationship_min": 25, "relationship_max": 100,
      "required_memory": "gift", "required_habit": "drink_preference:beer",
      "hour_min": 0, "hour_max": 24, "cooldown_secs": 45, "priority": 3.0,
      "tone": "happy",
      "lines": ["{name} рад тебя видеть, {user}! Как дела?"]
    }
  ]
}
```

Поля правила: `id` (уникальный), `category` (категория фраз или `"*"`), `mood` (эмоция),
`relationship_min`/`relationship_max` (по шкале дружбы 0..100), `required_memory` (тег/подстрока:
тип памяти, `object`, `subject`, `context`, например `gift`, `beer`, `drink:beer`),
`required_habit` (сформированная привычка: `drink_preference:beer`, `activity:playing`, `beer`),
`hour_min`/`hour_max` (локальный час, поддерживает ночной интервал), `cooldown_secs`, `priority`,
`lines` (если пусто — берутся фразы категории `category`), `tone` (`normal`, `happy`, `angry`,
`begging`). Правила выбираются с максимальным `priority`; кулдаун правила действует даже при
принудительной речи. Плейсхолдеры: `{name}`, `{user}` («братишка»), `{drink}`, `{favorite_drink}`,
`{state}`, `{mood}`, `{emotion}`, `{relationship_level}`, `{friendship}`, `{trust}`, `{habit}`,
`{memory}`, `{time_of_day}`, `{hour}`, `{need:<id>}`, `{mood.<param>}`, `{relationship.<param>}`.
Неизвестные плейсхолдеры остаются как есть.

Дополнительные категории фраз для социальных инициатив: `initiative_greeting`,
`initiative_request`, `initiative_observation`, `initiative_play` (если их нет, используются
запасные категории `greeting`, `begging`, `idle_mutter`, `play`).

## 9. Секция `environment` (Environment Awareness)

Необязательная секция `character.json` (`CharacterEnvironmentProfile`, безопасные значения по
умолчанию при отсутствии):

```json
"environment": {
  "category_interest": {
    "development": 1.25, "browser": 1.0, "communication": 1.15, "gaming": 1.4,
    "media": 1.15, "office": 1.0, "file_manager": 0.75, "creative": 1.2,
    "education": 1.05, "system": 0.7, "unknown": 0.85
  },
  "comment_chance_multiplier": 1.0,
  "window_interaction_interest": 1.0,
  "window_animations": {"sit": "sit", "lie": "lying", "peek": "interacting", "observe": "idle"},
  "context_modifiers": {
    "development": {"working": 1.18},
    "gaming": {"playing": 1.16, "walking": 1.08},
    "media": {"resting": 1.12},
    "idle": {"sleeping": 1.15, "resting": 1.10, "working": 0.95},
    "away": {"playing": 1.15, "walking": 1.12, "sleeping": 1.05}
  }
}
```

- `category_interest` — интерес к категориям приложений (`0..=4`), усиливает вероятность
  контекстной реплики и силу мягкого модификатора поведения (0.5..1.5).
- `context_modifiers` — ключи контекстов `EnvironmentContextKind`: `development`, `gaming`,
  `communication`, `media`, `office`, `creative`, `education`, `browsing`, `system_tools`,
  `frequent_switching`, `long_session`, `idle`, `away`; состояния FSM (`idle`, `walking`,
  `sleeping`, `begging`, `playing`, `working`, `resting`); множители `0.4..=2.0` (итоговый
  environment-фактор всегда зажимается в `0.75..=1.35`, не перебивая потребности).
- `comment_chance_multiplier` (`0..=4`), `window_interaction_interest` (`0..=4`) — общие
  множители вероятности контекстных реплик и автономного Window Interaction.
- `window_animations` — существующие клипы пака для визуальных поз (`sit`, `lie`, `peek`,
  `observe`); по умолчанию переиспользуются `sit`, `lying`, `interacting`, `idle`. Новые
  анимации не обязательны; если имя не найдено в `animations`, используется fallback и
  валидация сообщает об ошибке.
- Дополнительные фразовые категории (если есть, используются контекстными репликами):
  `env_development`, `env_gaming`, `env_communication`, `env_media`, `env_office`,
  `env_creative`, `env_education`, `env_browsing`, `env_system`, `env_switch`,
  `env_long_work`, `env_return`, `env_idle`, `env_away`, `env_generic`. Правила `dialogue`
  могут ссылаться на них как на обычные категории (у Кента добавлены `env_game_happy`,
  `env_dev_friend`, `env_return_friend`, `env_long_work_care`).
