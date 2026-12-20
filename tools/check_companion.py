"""Checks the standalone companion asset pack (Assets/Characters/Companion) against the spec.

Run from the repository root:  python tools/check_companion.py
Exit code 0 — every check passed, 1 — failures were printed.
"""

from __future__ import annotations

import json
import os
import sys

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEFAULT_PACK = os.path.join(ROOT, "Assets", "Characters", "Companion")
FRAME = 128
OUTLINE = (17, 14, 20, 255)
HAIR = (86, 75, 66, 255)

BODY_RANGES = {"idle": (6, 8), "walk": (8, 8), "run": (8, 8), "sitting": (4, 6), "working": (6, 6), "sleep": (6, 6)}
ACTION_NAMES = ["greet", "thumbs_up", "drink_tea", "hold_phone", "look_at_user",
                "question", "cover_face", "rejoice", "shrug", "sit_with_phone"]
EMOTION_NAMES = ["neutral", "joy", "smile_closed", "sad", "annoyed", "surprised", "shy",
                 "sleepy", "thoughtful", "in_love"]
OBJECT_NAMES = ["laptop", "smartphone", "cup"]
EFFECT_NAMES = ["heart", "music", "question", "sleep_zzz", "exclamation", "speech_bubble", "anger"]
ATLAS_REQUIRED = ["companion_idle", "companion_walk", "companion_run", "companion_actions"]


class Report:
    def __init__(self) -> None:
        self.failures: list[str] = []
        self.passed = 0

    def check(self, cond: bool, msg: str) -> bool:
        if cond:
            self.passed += 1
        else:
            self.failures.append(msg)
        return bool(cond)

    def fail(self, msg: str) -> None:
        self.failures.append(msg)


def _load_rgba(path: str, rep: Report, label: str) -> Image.Image | None:
    if not rep.check(os.path.isfile(path), f"{label}: файл отсутствует ({path})"):
        return None
    try:
        img = Image.open(path)
        img.load()
    except Exception as exc:  # noqa: BLE001
        rep.fail(f"{label}: не читается как изображение ({exc})")
        return None
    if not rep.check(img.format == "PNG", f"{label}: ожидается PNG, получено {img.format}"):
        return None
    if not rep.check(img.mode == "RGBA", f"{label}: ожидается режим RGBA, получено {img.mode}"):
        return None
    return img


def _alpha_counts(img: Image.Image) -> tuple[int, int, int]:
    hist = img.getchannel("A").histogram()
    transparent = hist[0]
    opaque = sum(hist[255:])
    return transparent, img.width * img.height - transparent - opaque, opaque


def _has_color(img: Image.Image, color: tuple[int, int, int, int]) -> bool:
    colors = img.getcolors(maxcolors=img.width * img.height * 4) or []
    return any(c == color for _n, c in colors)


def _check_frame(img: Image.Image, rep: Report, label: str) -> None:
    if not rep.check(img.size == (FRAME, FRAME), f"{label}: размер {img.size}, ожидается {FRAME}x{FRAME}"):
        return
    transparent, _semi, opaque = _alpha_counts(img)
    total = FRAME * FRAME
    rep.check(opaque > total * 0.05, f"{label}: слишком мало непрозрачных пикселей ({opaque})")
    rep.check(transparent > total * 0.15, f"{label}: фон не прозрачный (alpha=0 у {transparent} пикселей)")
    corners = [(0, 0), (FRAME - 1, 0), (0, FRAME - 1), (FRAME - 1, FRAME - 1)]
    if any(img.getpixel(p)[3] != 0 for p in corners):
        rep.fail(f"{label}: углы кадра должны быть прозрачными (нет фона/рамки)")
    # Один и тот же персонаж и стиль: тёмная обводка и цвет волос в каждом кадре.
    if not _has_color(img, OUTLINE):
        rep.fail(f"{label}: нет пикселей обводки {OUTLINE}")
    if not _has_color(img, HAIR):
        rep.fail(f"{label}: нет пикселей волос {HAIR}")


def _same_pixels(a: Image.Image, b: Image.Image) -> bool:
    """Pixel equality for straight-alpha RGBA: fully transparent pixels compare equal regardless of RGB."""
    pa, pb = a.load(), b.load()
    for y in range(FRAME):
        for x in range(FRAME):
            ca, cb = pa[x, y], pb[x, y]
            if (ca[3] == 0 and cb[3] == 0):
                continue
            if ca != cb:
                return False
    return True


def run_checks(pack_dir: str = DEFAULT_PACK) -> bool:
    rep = Report()
    pack_dir = os.path.abspath(pack_dir)
    if not rep.check(os.path.isdir(pack_dir), f"нет папки пака: {pack_dir}"):
        return False
    manifest_path = os.path.join(pack_dir, "animations.json")
    if not rep.check(os.path.isfile(manifest_path), "нет animations.json"):
        return False
    try:
        with open(manifest_path, encoding="utf-8") as f:
            doc = json.load(f)
    except Exception as exc:  # noqa: BLE001
        rep.fail(f"animations.json не парсится: {exc}")
        return False

    # --- шапка манифеста -------------------------------------------------------------------------
    rep.check(doc.get("character") == "kent", f"character={doc.get('character')!r}, ожидается 'kent'")
    rep.check(doc.get("frame_width") == FRAME, f"frame_width={doc.get('frame_width')}")
    rep.check(doc.get("frame_height") == FRAME, f"frame_height={doc.get('frame_height')}")
    anchor = doc.get("anchor") or {}
    rep.check(anchor.get("x") == 64 and anchor.get("y") == 124, f"anchor={anchor}, ожидается (64, 124)")
    grid = doc.get("grid") or {}
    rep.check(grid.get("columns") == 8 and grid.get("frame_width") == FRAME and grid.get("frame_height") == FRAME,
              f"grid={grid}, ожидается 8 колонок по 128 px")
    anims = doc.get("animations")
    if not rep.check(isinstance(anims, dict) and bool(anims), "animations.json: нет раздела animations"):
        return False

    # --- обязательный состав анимаций ------------------------------------------------------------
    for name, (lo, hi) in BODY_RANGES.items():
        if rep.check(name in anims, f"нет базовой анимации {name}"):
            a = anims[name]
            rep.check(a.get("category") == "base", f"{name}: category={a.get('category')}, ожидается base")
            n = a.get("frame_count")
            rep.check(isinstance(n, int) and lo <= n <= hi, f"{name}: кадров {n}, по ТЗ {lo}–{hi}")
    for name in ACTION_NAMES:
        if rep.check(name in anims, f"нет действия {name}"):
            a = anims[name]
            rep.check(a.get("category") == "action", f"{name}: category={a.get('category')}, ожидается action")
            n = a.get("frame_count")
            rep.check(isinstance(n, int) and 3 <= n <= 6, f"действие {name}: кадров {n}, по ТЗ 3–6")
            frames = a.get("frames") or []
            rep.check(bool(frames) and all(f.startswith(f"Character/actions/{name}/") for f in frames),
                      f"действие {name}: кадры должны лежать в Character/actions/{name}/")
    for emo in EMOTION_NAMES:
        an = f"emotion_{emo}"
        if rep.check(an in anims, f"нет эмоции {an}"):
            a = anims[an]
            rep.check(a.get("category") == "emotion", f"{an}: category={a.get('category')}, ожидается emotion")
            rep.check(a.get("frames") == [f"Character/emotions/{emo}.png"],
                      f"{an}: кадр должен быть Character/emotions/{emo}.png")
    rep.check(len([k for k, a in anims.items() if a.get("category") == "emotions" or a.get("category") == "emotion"]) == 10,
              "эмоций должно быть ровно 10")
    rep.check(len([k for k, a in anims.items() if a.get("category") == "action"]) == 10,
              "действий должно быть ровно 10")
    rep.check(len([k for k, a in anims.items() if a.get("category") == "base"]) == 6,
              "базовых анимаций должно быть ровно 6")
    rep.check(len(anims) == 26, f"всего анимаций {len(anims)}, ожидается 26 (6 базовых + 10 эмоций + 10 действий)")

    # --- кадры, манифест, превью -----------------------------------------------------------------
    referenced: set[str] = set()
    cache: dict[str, Image.Image] = {}
    for name, a in anims.items():
        frames = a.get("frames")
        fps = a.get("fps")
        loop = a.get("loop")
        rep.check(isinstance(a.get("frame_count"), int) and a.get("frame_count") >= 1, f"{name}: frame_count={a.get('frame_count')}")
        rep.check(isinstance(fps, (int, float)) and fps > 0, f"{name}: fps={fps}")
        rep.check(isinstance(loop, bool), f"{name}: loop должен быть true/false")
        rep.check(isinstance(a.get("description"), str) and bool(a.get("description").strip()),
                  f"{name}: нет description")
        if not rep.check(isinstance(frames, list) and len(frames) == a.get("frame_count"),
                         f"{name}: frames ({len(frames) if isinstance(frames, list) else frames}) != frame_count {a.get('frame_count')}"):
            continue
        for rel in frames:
            if not rep.check(isinstance(rel, str) and rel not in referenced, f"{name}: путь {rel!r} указан повторно/некорректен"):
                continue
            referenced.add(rel)
            img = _load_rgba(os.path.join(pack_dir, rel), rep, rel)
            if img is None:
                continue
            _check_frame(img, rep, rel)
            cache[rel] = img

    # --- превью ------------------------------------------------------------------------------------
    expected_gifs: dict[str, int] = {}
    expected_durations: dict[str, int] = {}
    for name, a in anims.items():
        if a.get("category") == "base":
            expected_gifs[f"Previews/{name}.gif"] = a.get("frame_count", 0)
            expected_durations[f"Previews/{name}.gif"] = int(round(1000.0 / a.get("fps", 1)))
        elif a.get("category") == "action":
            expected_gifs[f"Previews/actions_{name}.gif"] = a.get("frame_count", 0)
            expected_durations[f"Previews/actions_{name}.gif"] = int(round(1000.0 / a.get("fps", 1)))
    expected_gifs["Previews/emotions.gif"] = 10
    for rel, count in expected_gifs.items():
        path = os.path.join(pack_dir, rel)
        if not rep.check(os.path.isfile(path), f"нет GIF-превью {rel}"):
            continue
        try:
            gif = Image.open(path)
            n = getattr(gif, "n_frames", 1)
        except Exception as exc:  # noqa: BLE001
            rep.fail(f"{rel}: не читается ({exc})")
            continue
        rep.check(gif.format == "GIF", f"{rel}: не GIF")
        rep.check(n == count, f"{rel}: кадров {n}, ожидается {count}")
        if rel in expected_durations and count > 1:
            gif.seek(0)
            dur = gif.info.get("duration", 0)
            rep.check(abs(dur - expected_durations[rel]) <= max(10, expected_durations[rel] * 0.15),
                      f"{rel}: длительность кадра {dur} мс, ожидается ~{expected_durations[rel]} мс")
    prev_dir = os.path.join(pack_dir, "Previews")
    if os.path.isdir(prev_dir):
        actual_gifs = {f"Previews/{f}" for f in os.listdir(prev_dir)}
        rep.check(actual_gifs == set(expected_gifs),
                  f"состав Previews/ не совпадает (лишние: {sorted(actual_gifs - set(expected_gifs))[:4]}, "
                  f"нет: {sorted(set(expected_gifs) - actual_gifs)[:4]})")

    # --- состав Character/ -------------------------------------------------------------------------
    char_dir = os.path.join(pack_dir, "Character")
    actual: set[str] = set()
    if rep.check(os.path.isdir(char_dir), "нет папки Character/"):
        for root, _dirs, names in os.walk(char_dir):
            for fn in names:
                rel = os.path.relpath(os.path.join(root, fn), pack_dir).replace(os.sep, "/")
                if fn.lower().endswith(".png"):
                    actual.add(rel)
                else:
                    rep.fail(f"лишний файл в Character/: {rel}")
    rep.check(actual == referenced, "набор PNG в Character/ не совпадает с animations.json "
                                    f"(лишние: {sorted(actual - referenced)[:5]}, нет: {sorted(referenced - actual)[:5]})")
    rep.check(len(referenced) == sum(a.get("frame_count", 0) for a in anims.values()),
              "сумма frame_count не совпадает с числом файлов")

    # --- привязка стоячих и сидячих кадров ----------------------------------------------------------
    anchor_bad = []
    for name, a in anims.items():
        if a.get("category") == "emotion":
            continue
        for rel in a.get("frames", []):
            img = cache.get(rel)
            if img is None:
                continue
            bb = img.getchannel("A").getbbox()
            if bb is None:
                anchor_bad.append(f"{rel}: пустой кадр")
                continue
            bottom = bb[3] - 1
            cx = (bb[0] + bb[2] - 1) / 2.0
            if not (118 <= bottom <= 127) or abs(cx - 64) > 10:
                anchor_bad.append(f"{rel}: bbox={bb} bottom={bottom} cx={cx:.1f}")
    rep.check(not anchor_bad, f"якорь/кадрирование: {anchor_bad[:4]}")

    # --- атласы ------------------------------------------------------------------------------------
    atlases = doc.get("atlases")
    if rep.check(isinstance(atlases, dict), "animations.json: нет раздела atlases"):
        rep.check(sorted(atlases) == sorted(ATLAS_REQUIRED), f"атласы: {sorted(atlases)}, ожидаются {ATLAS_REQUIRED}")
        for atlas_name in ATLAS_REQUIRED:
            meta = atlases.get(atlas_name) or {}
            rel = meta.get("file", "")
            img = _load_rgba(os.path.join(pack_dir, rel), rep, f"атлас {atlas_name}")
            cols, rows = meta.get("columns"), meta.get("rows")
            if img is None or not cols or not rows:
                continue
            if not rep.check(img.size == (cols * FRAME, rows * FRAME),
                             f"{atlas_name}: размер {img.size}, ожидается {(cols * FRAME, rows * FRAME)}"):
                continue
            rep.check(meta.get("width") == img.width and meta.get("height") == img.height,
                      f"{atlas_name}: width/height в манифесте не совпадают с PNG")
            rep.check(meta.get("clips") and all(c.get("name") in anims for c in meta["clips"]),
                      f"{atlas_name}: clips содержат неизвестные анимации")
            for clip in meta.get("clips", []):
                name, start, count = clip["name"], clip["start"], clip["count"]
                a = anims.get(name, {})
                if not rep.check(a.get("frame_count") == count and a.get("atlas") == {"file": rel, "start": start},
                                 f"{atlas_name}/{name}: клип {start}+{count} не совпадает с анимацией/полем atlas"):
                    continue
                for i in range(count):
                    idx = start + i
                    cx, cy = (idx % cols) * FRAME, (idx // cols) * FRAME
                    cell = img.crop((cx, cy, cx + FRAME, cy + FRAME))
                    ref = cache.get(a["frames"][i])
                    if ref is not None and not _same_pixels(cell, ref):
                        rep.fail(f"{atlas_name}: ячейка {idx} ({name}, кадр {i + 1}) не совпадает с отдельным PNG")
                        break

    # --- объекты и эффекты -------------------------------------------------------------------------
    objects = doc.get("objects")
    effects = doc.get("effects")
    if rep.check(isinstance(objects, dict), "animations.json: нет раздела objects"):
        rep.check(sorted(objects) == sorted(OBJECT_NAMES), f"objects: {sorted(objects)}, ожидаются {OBJECT_NAMES}")
        for name in OBJECT_NAMES:
            meta = objects.get(name) or {}
            img = _load_rgba(os.path.join(pack_dir, meta.get("file", "")), rep, f"Objects/{name}.png")
            if img is None:
                continue
            transparent, _s, opaque = _alpha_counts(img)
            rep.check(opaque > 0 and transparent > 0, f"Objects/{name}.png: нет прозрачного фона")
            rep.check((img.width, img.height) == (meta.get("width"), meta.get("height")),
                      f"Objects/{name}.png: размер не совпадает с манифестом")
            rep.check(_has_color(img, OUTLINE), f"Objects/{name}.png: нет обводки в стиле пака")
        od = os.path.join(pack_dir, "Objects")
        if os.path.isdir(od):
            extra = sorted(f for f in os.listdir(od) if f not in {f"{n}.png" for n in OBJECT_NAMES})
            rep.check(not extra, f"лишние файлы в Objects/: {extra}")
    if rep.check(isinstance(effects, dict), "animations.json: нет раздела effects"):
        rep.check(sorted(effects) == sorted(EFFECT_NAMES), f"effects: {sorted(effects)}, ожидаются {EFFECT_NAMES}")
        for name in EFFECT_NAMES:
            meta = effects.get(name) or {}
            img = _load_rgba(os.path.join(pack_dir, meta.get("file", "")), rep, f"Effects/{name}.png")
            if img is None:
                continue
            transparent, _s, opaque = _alpha_counts(img)
            rep.check(opaque > 0 and transparent > 0, f"Effects/{name}.png: нет прозрачного фона")
            rep.check((img.width, img.height) == (meta.get("width"), meta.get("height")),
                      f"Effects/{name}.png: размер не совпадает с манифестом")
        ed = os.path.join(pack_dir, "Effects")
        if os.path.isdir(ed):
            extra = sorted(f for f in os.listdir(ed) if f not in {f"{n}.png" for n in EFFECT_NAMES})
            rep.check(not extra, f"лишние файлы в Effects/: {extra}")

    # --- README ------------------------------------------------------------------------------------
    readme_path = os.path.join(pack_dir, "README.md")
    if rep.check(os.path.isfile(readme_path), "нет README.md"):
        with open(readme_path, encoding="utf-8") as f:
            readme = f.read()
        for needle in ("WPF", "WinForms", "NearestNeighbor", "animations.json", "128×128", "RGBA",
                       "ScaleX", "fps", "loop", "Прозрачность", "привязк"):
            rep.check(needle.lower() in readme.lower(), f"README.md: не упомянуто «{needle}»")
        missing = [n for n in list(BODY_RANGES) + ACTION_NAMES + EMOTION_NAMES if f"`{n}`" not in readme]
        rep.check(not missing, f"README.md: нет упоминаний {missing[:6]}")
        rep.check(all(f"`emotion_{e}`" in readme or f"`emotion_<эмоция>`" in readme for e in EMOTION_NAMES),
                  "README.md: эмоции не описаны")
        rep.check("check_companion.py" in readme, "README.md: не указан скрипт проверки check_companion.py")

    # --- итог --------------------------------------------------------------------------------------
    print(f"Ассет-пак: {pack_dir}")
    print(f"Кадров персонажа: {len(referenced)}, анимаций: {len(anims)}, превью: {len(expected_gifs)}, "
          f"атласов: {len(atlases or {})}, объектов: {len(objects or {})}, эффектов: {len(effects or {})}")
    if rep.failures:
        print(f"ПРОВАЛЕНО: {len(rep.failures)} (успешных проверок: {rep.passed})")
        for msg in rep.failures:
            print("  [FAIL]", msg)
        return False
    print(f"OK: все проверки пройдены ({rep.passed})")
    return True


def main() -> int:
    target = sys.argv[1] if len(sys.argv) > 1 else DEFAULT_PACK
    return 0 if run_checks(target) else 1


if __name__ == "__main__":
    raise SystemExit(main())
