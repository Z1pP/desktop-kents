"""Generates the standalone asset pack `Assets/Characters/Companion/`.

Run from the repository root:  python tools/gen_companion.py

Output tree:
  Assets/Characters/Companion/
    Character/
      idle/      idle_001.png … idle_008.png
      walk/      walk_001.png … walk_008.png
      run/       run_001.png  … run_008.png
      sitting/   sitting_001.png … sitting_006.png
      working/   working_001.png … working_006.png
      sleep/     sleep_001.png … sleep_006.png
      emotions/  <emotion>.png            (10 head sprites)
      actions/<action>/<action>_001.png …
    Objects/   laptop.png, smartphone.png, cup.png
    Effects/   heart.png, music.png, question.png, sleep_zzz.png, exclamation.png,
               speech_bubble.png, anger.png
    Atlases/   companion_idle.png, companion_walk.png, companion_run.png,
               companion_actions.png
    Previews/  *.gif                      (every animation + emotions)
    animations.json
    README.md

All character frames are 128x128 RGBA PNG with a transparent background and one shared
anchor: bottom-centre between the feet at (64, 124).
"""

from __future__ import annotations

import json
import os
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from PIL import Image  # noqa: E402

import companion_art as ca  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "Assets", "Characters", "Companion")

FRAME = 128
ANCHOR = (64, 124)
ATLAS_COLS = 8
PREVIEW_BG = (31, 36, 48, 255)
PREVIEW_SCALE = 2

# Base animations: (name, frames function, fps, loop, Russian description)
BASE_ANIMATIONS = [
    ("idle", ca.frames_idle, 4.0, True, "Спокойное стояние: дыхание, покачивание, моргание."),
    ("walk", ca.frames_walk, 10.0, True, "Ходьба на месте (двигает движок; влево — отражение по X)."),
    ("run", ca.frames_run, 12.0, True, "Бег на месте: наклон вперёд, широкий шаг, активные руки."),
    ("sitting", ca.frames_sitting, 2.5, True, "Сидение на полу: обхватил колени → опирается на руку → рука на подбородке."),
    ("working", ca.frames_working, 3.6, True, "Сидит с ноутбуком на коленях: печатает, читает экран, задумался, пауза."),
    ("sleep", ca.frames_sleep, 2.2, True, "Спит лёжа на боку: медленное дыхание, лёгкие повороты головы."),
]

# Action animations: name -> (fps, loop, description)
ACTION_META = {
    "greet": (8.0, True, "Машет рукой в приветствии."),
    "thumbs_up": (5.0, True, "Показывает большой палец вверх."),
    "drink_tea": (5.0, True, "Пьёт чай из кружки, поднимает кружку к губам."),
    "hold_phone": (4.0, True, "Стоит и держит телефон перед собой."),
    "look_at_user": (4.0, True, "Смотрит на пользователя, прикладывает руку к лицу."),
    "question": (5.0, True, "Вопросительный жест: ладонь вверх и знак вопроса."),
    "cover_face": (5.0, True, "Смущается и закрывает лицо руками, подглядывает."),
    "rejoice": (8.0, True, "Радуется, подпрыгивает с поднятыми руками."),
    "shrug": (5.0, True, "Пожимает плечами, разводит руками."),
    "sit_with_phone": (4.0, True, "Сидит с телефоном в руках."),
}

EMOTION_DESCRIPTIONS = {
    "neutral": "Нейтральное выражение лица.",
    "joy": "Радость: зажмуренные глаза, широкая улыбка.",
    "smile_closed": "Спокойная улыбка с закрытыми глазами.",
    "sad": "Грусть: брови домиком, уголки губ вниз.",
    "annoyed": "Недовольство: прищур, нахмуренные брови.",
    "surprised": "Удивление: широко открытые глаза и рот.",
    "shy": "Смущение: румянец, взволнованные брови.",
    "sleepy": "Сонное выражение: полуприкрытые глаза.",
    "thoughtful": "Задумчивость: одна бровь поднята.",
    "in_love": "Влюблённость: глаза-сердечки и румянец.",
}


def fresh_dir(path: str) -> None:
    if os.path.isdir(path):
        shutil.rmtree(path)
    os.makedirs(path, exist_ok=True)


def save_png(img: Image.Image, *parts: str) -> str:
    path = os.path.join(OUT, *parts)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    img.save(path, "PNG", optimize=True)
    return "/".join(parts)


def strip_image(frames: list[Image.Image], cols: int) -> Image.Image:
    rows = (len(frames) + cols - 1) // cols
    sheet = Image.new("RGBA", (cols * FRAME, rows * FRAME), (0, 0, 0, 0))
    for i, frame in enumerate(frames):
        sheet.alpha_composite(frame, ((i % cols) * FRAME, (i // cols) * FRAME))
    return sheet


def save_gif(frames: list[Image.Image], duration_ms: int, loop: bool, *parts: str) -> str:
    imgs = []
    for frame in frames:
        base = Image.new("RGBA", (FRAME, FRAME), PREVIEW_BG)
        base.alpha_composite(frame)
        if PREVIEW_SCALE != 1:
            base = base.resize((FRAME * PREVIEW_SCALE, FRAME * PREVIEW_SCALE), Image.Resampling.NEAREST)
        imgs.append(base.convert("RGB"))
    path = os.path.join(OUT, *parts)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    params = {
        "save_all": True,
        "append_images": imgs[1:],
        "duration": duration_ms,
        "disposal": 2,
        "optimize": False,
    }
    if loop:
        params["loop"] = 0
    imgs[0].save(path, "GIF", **params)
    return "/".join(parts)


def build_assets() -> dict:
    """Writes all PNG/GIF files and returns the animations.json structure."""
    fresh_dir(OUT)
    for sub in ("Previews", "Atlases"):
        os.makedirs(os.path.join(OUT, sub), exist_ok=True)

    animations: dict[str, dict] = {}
    atlases_meta: dict[str, dict] = {}

    # --- base animations ---------------------------------------------------------------
    base_frames: dict[str, list[Image.Image]] = {}
    for name, fn, fps, loop, desc in BASE_ANIMATIONS:
        frames = fn()
        base_frames[name] = frames
        paths = [save_png(f, "Character", name, f"{name}_{i + 1:03d}.png") for i, f in enumerate(frames)]
        animations[name] = {
            "category": "base",
            "frames": paths,
            "frame_count": len(frames),
            "fps": fps,
            "loop": loop,
            "description": desc,
        }
        save_gif(frames, max(20, round(1000.0 / fps)), loop, "Previews", f"{name}.gif")

    # --- emotions (10 static head sprites) ----------------------------------------------
    emotions = ca.emotions_frames()
    for name, frame in emotions.items():
        path = save_png(frame, "Character", "emotions", f"{name}.png")
        animations[f"emotion_{name}"] = {
            "category": "emotion",
            "frames": [path],
            "frame_count": 1,
            "fps": 1.0,
            "loop": False,
            "description": EMOTION_DESCRIPTIONS[name],
        }
    emotion_list = list(emotions.values())
    save_gif(emotion_list, 1000, True, "Previews", "emotions.gif")

    # --- actions -----------------------------------------------------------------------
    action_sequences: dict[str, list[int]] = {}
    action_frames_all: list[Image.Image] = []
    for name, _desc, fn in ca.ACTIONS:
        frames = fn()
        fps, loop, desc = ACTION_META[name]
        paths = [
            save_png(f, "Character", "actions", name, f"{name}_{i + 1:03d}.png")
            for i, f in enumerate(frames)
        ]
        action_sequences[name] = [len(action_frames_all), len(frames)]
        action_frames_all.extend(frames)
        animations[name] = {
            "category": "action",
            "frames": paths,
            "frame_count": len(frames),
            "fps": fps,
            "loop": loop,
            "description": desc,
        }
        save_gif(frames, max(20, round(1000.0 / fps)), loop, "Previews", f"actions_{name}.gif")

    # --- objects -----------------------------------------------------------------------
    objects = {
        "laptop": (ca.make_laptop(), "Ноутбук: экран с кодом, клавиатура, тачпад."),
        "smartphone": (ca.make_smartphone(), "Смартфон: экран с сообщениями."),
        "cup": (ca.make_cup(), "Кружка с чаем и ручкой."),
    }
    objects_meta = {}
    for name, (img, desc) in objects.items():
        path = save_png(img, "Objects", f"{name}.png")
        objects_meta[name] = {"file": path, "width": img.width, "height": img.height, "description": desc}

    # --- effects -----------------------------------------------------------------------
    effects = {
        "heart": (ca.make_heart(), "Сердечко (симпатия, влюблённость)."),
        "music": (ca.make_music(), "Нотки (музыка, веселье)."),
        "question": (ca.make_question(), "Знак вопроса (непонимание, вопрос)."),
        "sleep_zzz": (ca.make_sleep_zzz(), "Сонные «Z-z-z»."),
        "exclamation": (ca.make_exclamation(), "Восклицательный знак (внимание, идея)."),
        "speech_bubble": (ca.make_speech_bubble(), "Облачко речи с троеточием."),
        "anger": (ca.make_anger(), "Значок злости (раздражение)."),
    }
    effects_meta = {}
    for name, (img, desc) in effects.items():
        path = save_png(img, "Effects", f"{name}.png")
        effects_meta[name] = {"file": path, "width": img.width, "height": img.height, "description": desc}

    # --- atlases -----------------------------------------------------------------------
    grid = {"columns": ATLAS_COLS, "frame_width": FRAME, "frame_height": FRAME, "padding": 0}

    for name in ("idle", "walk", "run"):
        frames = base_frames[name]
        sheet = strip_image(frames, ATLAS_COLS)
        path = "Atlases/companion_" + name + ".png"
        sheet.save(os.path.join(OUT, *path.split("/")), "PNG", optimize=True)
        animations[name]["atlas"] = {"file": path, "start": 0}
        atlases_meta[f"companion_{name}"] = {
            "file": path,
            "columns": ATLAS_COLS,
            "rows": (len(frames) + ATLAS_COLS - 1) // ATLAS_COLS,
            "width": sheet.width,
            "height": sheet.height,
            "clips": [{"name": name, "start": 0, "count": len(frames)}],
        }

    actions_sheet = strip_image(action_frames_all, ATLAS_COLS)
    path = "Atlases/companion_actions.png"
    actions_sheet.save(os.path.join(OUT, *path.split("/")), "PNG", optimize=True)
    for name, (start, count) in action_sequences.items():
        animations[name]["atlas"] = {"file": path, "start": start}
    atlases_meta["companion_actions"] = {
        "file": path,
        "columns": ATLAS_COLS,
        "rows": (len(action_frames_all) + ATLAS_COLS - 1) // ATLAS_COLS,
        "width": actions_sheet.width,
        "height": actions_sheet.height,
        "clips": [{"name": name, "start": start, "count": count} for name, (start, count) in action_sequences.items()],
    }

    return {
        "character": "kent",
        "display_name": "Кент-алкаш",
        "frame_width": FRAME,
        "frame_height": FRAME,
        "pixel_format": "RGBA8 (PNG, straight alpha, transparent background)",
        "anchor": {
            "x": ANCHOR[0],
            "y": ANCHOR[1],
            "description": "Точка привязки — центр между ступнями у нижнего края кадра; для сидящих/лежащих поз — та же точка на полу под персонажем.",
        },
        "grid": grid,
        "animations": animations,
        "objects": objects_meta,
        "effects": effects_meta,
        "atlases": atlases_meta,
    }


README = """# Companion — набор спрайтов «Кент-алкаш»

Стандартизированный набор 2D-ассетов для персонажа-компаньона: чиби-парень в профиль
(вид справа, для взгляда влево кадр зеркалится по X) с пепельно-каштановыми взъерошенными
волосами и длинной чёлкой, спокойным чуть опущенным взглядом, лёгкими усами и щетиной,
в чёрном свитере-гольфе крупной вязки с высоким воротом, тёмных брюках и тёмных кроссовках
со светлой подошвой.

Все кадры персонажа — **128×128 PNG, RGBA (8 бит на канал), прозрачный фон**, без текста,
рамок и фоновых объектов. Один и тот же образ во всех анимациях. Точка привязки
одинакова для всех кадров: **центр между ступнями у нижнего края кадра — (64, 124)**;
для сидящих и лежащих поз это та же точка на полу под персонажем. Персонаж нарисован
так, что при отрисовке кадра 128×128 в точку привязки ступни стоят на «полу».

## Структура

```
Companion/
├─ Character/
│  ├─ idle/       idle_001.png … idle_008.png        (8 кадров)
│  ├─ walk/       walk_001.png … walk_008.png        (8 кадров)
│  ├─ run/        run_001.png  … run_008.png         (8 кадров)
│  ├─ sitting/    sitting_001.png … sitting_006.png  (6 кадров)
│  ├─ working/    working_001.png … working_006.png  (6 кадров)
│  ├─ sleep/      sleep_001.png … sleep_006.png      (6 кадров)
│  ├─ emotions/   neutral.png, joy.png, smile_closed.png, sad.png, annoyed.png,
│  │               surprised.png, shy.png, sleepy.png, thoughtful.png, in_love.png
│  └─ actions/
│     ├─ greet/          greet_001.png … greet_006.png          (6 кадров)
│     ├─ thumbs_up/      thumbs_up_001.png … thumbs_up_004.png  (4 кадра)
│     ├─ drink_tea/      drink_tea_001.png … drink_tea_006.png  (6 кадров)
│     ├─ hold_phone/     hold_phone_001.png … hold_phone_004.png (4 кадра)
│     ├─ look_at_user/   look_at_user_001.png … look_at_user_004.png (4 кадра)
│     ├─ question/       question_001.png … question_004.png    (4 кадра)
│     ├─ cover_face/     cover_face_001.png … cover_face_004.png (4 кадра)
│     ├─ rejoice/        rejoice_001.png … rejoice_006.png      (6 кадров)
│     ├─ shrug/          shrug_001.png … shrug_004.png          (4 кадра)
│     └─ sit_with_phone/ sit_with_phone_001.png … sit_with_phone_004.png (4 кадра)
├─ Objects/   laptop.png, smartphone.png, cup.png
├─ Effects/   heart.png, music.png, question.png, sleep_zzz.png, exclamation.png,
│             speech_bubble.png, anger.png
├─ Atlases/   companion_idle.png, companion_walk.png, companion_run.png,
│             companion_actions.png
├─ Previews/  *.gif (все анимации + emotions.gif), фон #1F2430, масштаб 2× (Nearest)
├─ animations.json
└─ README.md
```

## Анимации (`animations.json`)

Верхний уровень: `character` (`"kent"`), `frame_width` = 128, `frame_height` = 128,
`anchor` (64, 124), `grid` (8 колонок), `animations`, `objects`, `effects`, `atlases`.
Каждая запись `animations.<имя>` содержит:

| Поле | Значение |
|------|----------|
| `category` | `base`, `emotion` или `action` |
| `frames` | список путей к кадрам относительно корня `Companion/` (порядок проигрывания) |
| `frame_count` | число кадров |
| `fps` | частота смены кадров (кадров в секунду) |
| `loop` | `true` — зацикливать, `false` — проиграть один раз и оставить последний кадр |
| `description` | описание на русском |
| `atlas` | (необязательно) `{ "file", "start" }` — лист и индекс первого кадра в нём |

| Имя | Кадров | FPS | Loop | Что показывает |
|-----|-------:|----:|:----:|----------------|
| `idle` | 8 | 4.0 | да | Спокойное стояние: дыхание, покачивание, моргание |
| `walk` | 8 | 10.0 | да | Ходьба на месте (перемещает движок; влево — отражение по X) |
| `run` | 8 | 12.0 | да | Бег на месте: наклон вперёд, широкий шаг, активные руки |
| `sitting` | 6 | 2.5 | да | Сидит на полу: обхватил колени → опирается на руку → рука на подбородке |
| `working` | 6 | 3.6 | да | Сидит с ноутбуком на коленях: печатает, читает, задумался, пауза |
| `sleep` | 6 | 2.2 | да | Спит лёжа на боку: дыхание и лёгкие повороты головы |
| `emotion_<эмоция>` | 1 | — | нет | 10 статичных портретов-эмоций (по грудь) |
| `greet` | 6 | 8.0 | да | Машет рукой |
| `thumbs_up` | 4 | 5.0 | да | Большой палец вверх |
| `drink_tea` | 6 | 5.0 | да | Пьёт чай из кружки (со паром) |
| `hold_phone` | 4 | 4.0 | да | Держит телефон перед собой |
| `look_at_user` | 4 | 4.0 | да | Смотрит на пользователя, рука у лица |
| `question` | 4 | 5.0 | да | Вопросительный жест и знак вопроса |
| `cover_face` | 4 | 5.0 | да | Закрывает лицо руками и подглядывает |
| `rejoice` | 6 | 8.0 | да | Радуется, подпрыгивает с поднятыми руками |
| `shrug` | 4 | 5.0 | да | Пожимает плечами |
| `sit_with_phone` | 4 | 4.0 | да | Сидит с телефоном |

Эмоции: `neutral`, `joy`, `smile_closed`, `sad`, `annoyed`, `surprised`, `shy`, `sleepy`,
`thoughtful`, `in_love` (`Character/emotions/<имя>.png`).

### Атласы

Сетка 8 колонок, кадр 128×128, без отступов и полей. Кадр `i` лежит в ячейке
`(col = i % 8, row = i / 8)`, прямоугольник в пикселях —
`(col * 128, row * 128, 128, 128)`.

| Файл | Размер | Содержимое |
|------|--------|------------|
| `Atlases/companion_idle.png` | 1024×128 | `idle`, кадры 0–7 |
| `Atlases/companion_walk.png` | 1024×128 | `walk`, кадры 0–7 |
| `Atlases/companion_run.png` | 1024×128 | `run`, кадры 0–7 |
| `Atlases/companion_actions.png` | 1024×768 | 10 действий подряд, 46 кадров: `greet` 0–5, `thumbs_up` 6–9, `drink_tea` 10–15, `hold_phone` 16–19, `look_at_user` 20–23, `question` 24–27, `cover_face` 28–31, `rejoice` 32–37, `shrug` 38–41, `sit_with_phone` 42–45 |

Точные диапазоны (`start`, `count`) продублированы в `animations.json` → `atlases`.

### Объекты и эффекты

* `Objects/laptop.png` (64×48), `Objects/smartphone.png` (26×44), `Objects/cup.png` (30×28) —
  предметы в том же пиксельном стиле и палитре, прозрачный фон.
* `Effects/heart.png` (24×24), `Effects/music.png` (24×28), `Effects/question.png` (22×30),
  `Effects/sleep_zzz.png` (42×38), `Effects/exclamation.png` (14×30),
  `Effects/speech_bubble.png` (48×38), `Effects/anger.png` (28×28) — значки-эффекты для
  реплик и настроения, прозрачный фон.

## Интеграция в C# (WPF / WinForms)

Общие правила для пиксель-арта:

1. **Масштабирование только `NearestNeighbor`** (никакой билинейной интерполяции) и
   лучше целым множителем (2×, 3×, 4×), иначе пиксели «плывут».
2. **Прозрачность**: PNG уже с альфа-каналом (straight alpha). Рисуйте на прозрачном
   фоне; окно-оверлей — без рамки и с прозрачным фоном (WPF: `AllowsTransparency="True"`,
   `WindowStyle="None"`, `Background="Transparent"`; WinForms: layered-окно через
   `UpdateLayeredWindow` или `Control` с `SupportsTransparentBackColor` и `BackColor = Transparent`).
3. **Тайминг**: кадр `index = (int)(elapsedSeconds * fps)`; для `loop: true` —
   `index %= frame_count`, для `loop: false` — `Math.Min(index, frame_count - 1)`.
4. **Отражение**: персонаж нарисован лицом вправо; для движения влево отражайте кадр по
   горизонтали (`ScaleX = -1`), сохраняя точку привязки (центр между ступнями).
5. **Точка привязки**: позиция персонажа на экране — это точка (64, 124) кадра,
   умноженная на масштаб. Прямоугольник отрисовки: `x = posX - 64 * scale`,
   `y = posY - 124 * scale`, ширина и высота `128 * scale`.

### WPF

```csharp
using System;
using System.IO;
using System.Text.Json;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

public sealed class CompanionView : Image
{
    private readonly string _root;
    private BitmapImage[] _frames = Array.Empty<BitmapImage>();
    private double _fps = 8, _time;
    private bool _loop;

    public CompanionView(string companionRoot)
    {
        _root = companionRoot;
        Stretch = Stretch.Fill;
        // Пиксель-арт: только NearestNeighbor и без сглаживания краёв.
        RenderOptions.SetBitmapScalingMode(this, BitmapScalingMode.NearestNeighbor);
        RenderOptions.SetEdgeMode(this, EdgeMode.Aliased);
        SnapsToDevicePixels = true;
        Width = 128 * 3; Height = 128 * 3;            // целый масштаб 3×
    }

    public void Play(string animationName, bool loop = true)
    {
        using var doc = JsonDocument.Parse(File.ReadAllText(Path.Combine(_root, "animations.json")));
        var anim = doc.RootElement.GetProperty("animations").GetProperty(animationName);
        _fps = anim.GetProperty("fps").GetDouble();
        _loop = anim.GetProperty("loop").GetBoolean() && loop;
        var list = new System.Collections.Generic.List<BitmapImage>();
        foreach (var f in anim.GetProperty("frames").EnumerateArray())
        {
            var bmp = new BitmapImage();
            bmp.BeginInit();
            bmp.UriSource = new Uri(Path.Combine(_root, f.GetString()!.Replace('/', Path.DirectorySeparatorChar)));
            bmp.CacheOption = BitmapCacheOption.OnLoad;   // не держим файл открытым
            bmp.CreateOptions = BitmapCreateOptions.IgnoreColorProfile;
            bmp.EndInit();
            bmp.Freeze();
            list.Add(bmp);
        }
        _frames = list.ToArray();
        _time = 0;
        Source = _frames.Length > 0 ? _frames[0] : null;

        var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1.0 / 60.0) };
        timer.Tick += (_, _) =>
        {
            _time += timer.Interval.TotalSeconds;
            int i = (int)(_time * _fps);
            i = _loop ? i % _frames.Length : Math.Min(i, _frames.Length - 1);
            Source = _frames[i];
        };
        timer.Start();
    }

    /// <summary>Отрисовка с привязкой (центр между ступнями) и отражением для движения влево.</summary>
    public void Place(double anchorX, double anchorY, double scale, bool faceLeft)
    {
        const double ax = 64, ay = 124, fw = 128, fh = 128;
        Width = fw * scale; Height = fh * scale;
        RenderTransform = faceLeft
            ? new ScaleTransform(-1, 1, fw / 2, 0)     // зеркалим вокруг центра кадра
            : Transform.Identity;
        Canvas.SetLeft(this, anchorX - ax * scale);
        Canvas.SetTop(this, anchorY - ay * scale);
    }
}
```

Пример использования на прозрачном окне-оверлее (клики проходят сквозь окно):

```xml
<Window x:Class="Overlay.MainWindow"
        xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        WindowStyle="None" AllowsTransparency="True" Background="Transparent"
        ShowInTaskbar="False" Topmost="True" ResizeMode="NoResize">
    <Canvas x:Name="Stage" />
</Window>
```

```csharp
var kent = new CompanionView(@"C:\Assets\Characters\Companion");
Stage.Children.Add(kent);
kent.Place(anchorX: 900, anchorY: 1000, scale: 3, faceLeft: false);
kent.Play("walk");
```

### WinForms

```csharp
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Text.Json;
using System.Windows.Forms;

public sealed class CompanionControl : Control
{
    private readonly string _root;
    private readonly List<Bitmap> _frames = new();
    private readonly Timer _timer = new() { Interval = 16 };
    private double _fps = 8, _time;
    private bool _loop;

    public double Scale { get; set; } = 3.0;
    public bool FaceLeft { get; set; }
    public PointF Anchor { get; set; }               // центр между ступнями в координатах родителя

    public CompanionControl(string companionRoot)
    {
        _root = companionRoot;
        SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint |
                 ControlStyles.UserPaint | ControlStyles.SupportsTransparentBackColor, true);
        BackColor = Color.Transparent;
        _timer.Tick += (_, _) => { _time += _timer.Interval / 1000.0; Invalidate(); };
    }

    public void Play(string animationName, bool loop = true)
    {
        _timer.Stop();
        foreach (var b in _frames) b.Dispose();
        _frames.Clear();
        using var doc = JsonDocument.Parse(File.ReadAllText(Path.Combine(_root, "animations.json")));
        var anim = doc.RootElement.GetProperty("animations").GetProperty(animationName);
        _fps = anim.GetProperty("fps").GetDouble();
        _loop = anim.GetProperty("loop").GetBoolean() && loop;
        foreach (var f in anim.GetProperty("frames").EnumerateArray())
            _frames.Add(new Bitmap(Path.Combine(_root, f.GetString()!.Replace('/', Path.DirectorySeparatorChar))));
        _time = 0;
        _timer.Start();
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        if (_frames.Count == 0) return;
        int i = (int)(_time * _fps);
        i = _loop ? i % _frames.Count : Math.Min(i, _frames.Count - 1);
        var g = e.Graphics;
        g.InterpolationMode = InterpolationMode.NearestNeighbor;
        g.PixelOffsetMode = PixelOffsetMode.Half;     // целые пиксели без полупиксельного сдвига
        g.SmoothingMode = SmoothingMode.None;
        float w = 128 * (float)Scale, h = 128 * (float)Scale;
        float x = Anchor.X - 64 * (float)Scale, y = Anchor.Y - 124 * (float)Scale;
        if (FaceLeft)
        {
            // Зеркалим вокруг центра кадра, привязка остаётся на месте.
            g.TranslateTransform(x + w / 2, y);
            g.ScaleTransform(-1, 1);
            g.DrawImage(_frames[i], new RectangleF(-w / 2, 0, w, h),
                new RectangleF(0, 0, 128, 128), GraphicsUnit.Pixel);
        }
        else
        {
            g.DrawImage(_frames[i], new RectangleF(x, y, w, h),
                new RectangleF(0, 0, 128, 128), GraphicsUnit.Pixel);
        }
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing) { _timer.Dispose(); foreach (var b in _frames) b.Dispose(); }
        base.Dispose(disposing);
    }
}
```

Для полностью прозрачного окна поверх рабочего стола в WinForms используйте
`FormBorderStyle = FormBorderStyle.None`, `ShowInTaskbar = false`, `TopMost = true` и
слоистое окно (`UpdateLayeredWindow` с `PixelFormat.Format32bppPArgb`): там кадр рисуется
в 32-битный `Bitmap` с premultiplied alpha и выводится без сглаживания.

### Атласы в C#

```csharp
// Кадр i из атласа 8 колонок (ширина кадра 128):
var src = new Rectangle((i % 8) * 128, (i / 8) * 128, 128, 128);
g.DrawImage(atlasBitmap, destRect, src, GraphicsUnit.Pixel);   // destRect с учётом Scale и Anchor
```

## Проверка качества (QA)

* [x] Все кадры персонажа — PNG 128×128, RGBA (4 канала, 8 бит), прозрачный фон.
* [x] Нет пустых кадров; непрозрачные пиксели не выходят за пределы кадра (контент не обрезан).
* [x] Нет текста, рамок и фоновых объектов в кадрах персонажа.
* [x] Единая точка привязки (64, 124) и единый масштаб персонажа во всех позах.
* [x] Один и тот же образ (волосы, свитер, брюки, кроссовки) во всех анимациях и эмоциях.
* [x] `animations.json` перечисляет все кадры, каждый путь существует, `frame_count` совпадает
      с числом файлов, `fps > 0`, `loop` — булево.
* [x] Атласы соответствуют сетке 8 колонок; кадры в атласах попиксельно совпадают с
      отдельными PNG.
* [x] Для каждой анимации (и для набора эмоций) есть GIF-превью в `Previews/`.
* [x] Повторяемый запуск `python tools/check_companion.py` подтверждает все пункты выше.

Перегенерация набора: `python tools/gen_companion.py` (из корня репозитория), проверка:
`python tools/check_companion.py`.
"""


def main() -> None:
    meta = build_assets()
    with open(os.path.join(OUT, "animations.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump(meta, f, ensure_ascii=False, indent=2)
        f.write("\n")
    with open(os.path.join(OUT, "README.md"), "w", encoding="utf-8", newline="\n") as f:
        f.write(README)
    print(f"companion pack written to {OUT}")
    print(f"animations: {len(meta['animations'])}, objects: {len(meta['objects'])}, "
          f"effects: {len(meta['effects'])}, atlases: {len(meta['atlases'])}")


if __name__ == "__main__":
    main()
