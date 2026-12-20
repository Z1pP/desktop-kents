"""Legacy art helpers: objects, effects and speech-bubble icons reused by companion_art.py.

The old character frames in this file are NOT used any more (the current side-view character
generator lives in `companion_art.py`). Only the object/effect makers are imported there.

Procedural 128x128 pixel-art companion («Кент-алкаш») in the reference sheet's style.

Chibi young man: big messy dark-brown hair with strands, light skin, light stubble, black
turtleneck sweater, dark trousers and dark sneakers with pale soles. All frames are 128x128 RGBA,
transparent background, one shared anchor (feet at bottom-centre, y=124, x=64).

The module produces:
  * the standalone asset pack (see gen_companion.py): idle / walk / run / sitting / working /
    sleep / emotions / actions frames, objects and effects, atlases, previews, animations.json;
  * the in-game Kent sheets (16 clips) consumed by desktop-kents-characters.
"""

from __future__ import annotations

import math
from PIL import Image, ImageDraw, ImageFilter

import pixel_art as pa

W = H = 128
CX = 64          # horizontal centre / anchor x
GROUND = 124     # sole bottom y

# --- palette -------------------------------------------------------------------------------------

OUT = (17, 14, 20, 255)

HAIR = (74, 58, 50, 255)
HAIR_D = (46, 35, 31, 255)
HAIR_DD = (32, 24, 23, 255)
HAIR_L = (98, 76, 63, 255)
HAIR_HI = (128, 100, 80, 255)

SKIN = (243, 203, 168, 255)
SKIN_SH = (214, 165, 128, 255)
SKIN_SH2 = (188, 136, 102, 255)
SKIN_HI = (255, 229, 205, 255)
BLUSH = (236, 164, 148, 255)
BLUSH_D = (224, 140, 128, 255)
NOSE = (224, 148, 118, 255)
STUB = (190, 148, 118, 255)
STUB_D = (140, 108, 88, 255)
MOUTH = (146, 82, 72, 255)
MOUTH_D = (98, 50, 46, 255)
TONGUE = (212, 112, 106, 255)
TEETH = (250, 246, 236, 255)
EYE_W = (250, 248, 242, 255)
EYE_B = (36, 28, 30, 255)
EYE_IRIS = (86, 58, 46, 255)
BROW = (54, 40, 34, 255)

SW = (40, 42, 51, 255)
SW_D = (24, 25, 32, 255)
SW_DD = (17, 18, 23, 255)
SW_L = (56, 59, 71, 255)
SW_HI = (78, 82, 98, 255)

PT = (36, 38, 50, 255)
PT_D = (22, 24, 33, 255)
PT_L = (58, 62, 82, 255)

SH = (48, 50, 62, 255)
SH_D = (28, 29, 38, 255)
SH_HI = (78, 82, 98, 255)
SOLE = (238, 240, 244, 255)
SOLE_SH = (176, 180, 194, 255)

HEART = (232, 72, 96, 255)
HEART_HI = (255, 150, 160, 255)
HEART_D = (168, 38, 62, 255)
CUP = (236, 240, 246, 255)
CUP_SH = (182, 190, 204, 255)
TEA = (170, 108, 60, 255)
PHONE = (44, 46, 58, 255)
PHONE_HI = (92, 98, 120, 255)
SCREEN = (96, 152, 206, 255)
SCREEN_D = (56, 96, 144, 255)
SCREEN_L = (176, 220, 248, 255)
CODE = (140, 226, 170, 255)
NOTE = (240, 196, 84, 255)
NOTE_D = (176, 128, 44, 255)
ZZZ = (206, 226, 250, 255)
ZZZ_D = (126, 164, 220, 255)
ANGER = (228, 70, 62, 255)
ANGER_D = (160, 36, 36, 255)
STEAM = (244, 240, 232, 255)


# --- primitives ----------------------------------------------------------------------------------


def canvas() -> Image.Image:
    return Image.new("RGBA", (W, H), (0, 0, 0, 0))


def E(d, cx, cy, rx, ry, fill):
    d.ellipse([round(cx - rx), round(cy - ry), round(cx + rx), round(cy + ry)], fill=fill)


def R(d, x0, y0, x1, y1, fill):
    d.rectangle([round(x0), round(y0), round(x1), round(y1)], fill=fill)


def RR(d, x0, y0, x1, y1, r, fill):
    d.rounded_rectangle([round(x0), round(y0), round(x1), round(y1)], radius=r, fill=fill)


def P(d, pts, fill):
    d.polygon([(round(x), round(y)) for x, y in pts], fill=fill)


def SEG(d, p0, p1, w, fill):
    x0, y0 = p0
    x1, y1 = p1
    r = w / 2.0
    d.line([(round(x0), round(y0)), (round(x1), round(y1))], fill=fill, width=int(round(w)))
    for x, y in ((x0, y0), (x1, y1)):
        d.ellipse([round(x - r), round(y - r), round(x + r), round(y + r)], fill=fill)


def CHAIN(d, pts, w, fill):
    for a, b in zip(pts, pts[1:]):
        SEG(d, a, b, w, fill)


def add_outline(img: Image.Image, color=OUT, size: int = 3) -> Image.Image:
    """Adds a crisp 1px (or thicker) outline around the opaque silhouette.

    Fully transparent pixels are normalised to (0, 0, 0, 0): straight-alpha PNGs keep the RGB
    channels of alpha-0 pixels otherwise, which breaks pixel-exact atlas comparisons and can
    bleed colour under non-nearest filtering.
    """
    alpha = img.getchannel("A")
    grown = alpha.filter(ImageFilter.MaxFilter(size))
    base = Image.new("RGBA", img.size, color)
    base.putalpha(grown)
    base.alpha_composite(img)
    px = base.load()
    w, h = base.size
    for y in range(h):
        for x in range(w):
            if px[x, y][3] == 0:
                px[x, y] = (0, 0, 0, 0)
    return base


def paste(img: Image.Image, src: Image.Image, x: int, y: int) -> None:
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    layer.paste(src, (round(x), round(y)))
    img.alpha_composite(layer)


# --- bottle (from the shared items generator, 2x, neck left when rotated) -------------------------


def bottle_img(kind: str, empty: bool = False, neck_left: bool = False) -> Image.Image:
    im = pa.make_posture(kind, empty, rotate=90 if neck_left else 0)
    return im.resize((im.width * 2, im.height * 2), Image.Resampling.NEAREST)


# --- objects ------------------------------------------------------------------------------------


def make_laptop(w: int = 64, h: int = 48) -> Image.Image:
    im = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    # screen lid (tilted slightly back)
    RR(d, 8, 2, 56, 30, 4, PHONE)
    RR(d, 11, 5, 53, 27, 2, SCREEN_D)
    R(d, 12, 6, 52, 19, SCREEN)
    R(d, 12, 6, 52, 8, SCREEN_L)
    for (x0, x1, y, c) in [(15, 20, 10, CODE), (22, 27, 10, SCREEN_L), (15, 19, 12, SCREEN_L),
                           (21, 30, 12, CODE), (15, 24, 14, SCREEN_L), (26, 31, 14, CODE),
                           (15, 18, 16, CODE), (20, 29, 16, SCREEN_L), (15, 22, 22, SCREEN_L),
                           (25, 34, 22, CODE), (15, 28, 24, CODE)]:
        R(d, x0, y, x1, y + 1, c)
    R(d, 8, 30, 56, 32, PHONE_HI)            # hinge
    RR(d, 2, 32, 62, 45, 3, PHONE)           # keyboard deck
    R(d, 4, 33, 60, 35, PHONE_HI)
    for y in (37, 39):
        for x in range(7, 58, 3):
            R(d, x, y, x + 1, y + 1, (78, 84, 104, 255))
    RR(d, 24, 41, 41, 43, 1, (78, 84, 104, 255))   # trackpad
    return add_outline(im)


def make_laptop_small(w: int = 50, h: int = 36) -> Image.Image:
    """Compact laptop that fits inside a seated 128x128 frame (outline kept within the canvas)."""
    im = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    RR(d, 6, 1, 43, 21, 3, PHONE)              # lid
    RR(d, 8, 3, 41, 19, 2, SCREEN_D)
    R(d, 9, 4, 40, 14, SCREEN)
    R(d, 9, 4, 40, 5, SCREEN_L)
    for (x0, x1, y, c) in [(11, 16, 7, CODE), (18, 22, 7, SCREEN_L), (11, 15, 9, SCREEN_L),
                           (17, 25, 9, CODE), (11, 19, 11, SCREEN_L), (21, 26, 11, CODE),
                           (11, 14, 13, CODE), (16, 24, 13, SCREEN_L)]:
        R(d, x0, y, x1, y, c)
    R(d, 6, 20, 43, 21, PHONE_HI)              # hinge
    RR(d, 1, 22, 48, 33, 3, PHONE)             # keyboard deck
    R(d, 3, 22, 46, 23, PHONE_HI)
    for y in (26, 28):
        for x in range(5, 45, 3):
            R(d, x, y, x + 1, y, (78, 84, 104, 255))
    RR(d, 20, 29, 29, 31, 1, (78, 84, 104, 255))   # trackpad
    return add_outline(im)


def make_smartphone(w: int = 26, h: int = 44) -> Image.Image:
    im = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    RR(d, 2, 1, 23, 42, 5, PHONE)
    RR(d, 4, 4, 21, 39, 2, SCREEN_D)
    R(d, 5, 6, 20, 30, SCREEN)
    R(d, 5, 6, 20, 8, SCREEN_L)
    for (x0, x1, y, c) in [(7, 12, 11, SCREEN_L), (7, 15, 14, CODE), (7, 11, 17, SCREEN_L),
                           (13, 18, 17, CODE), (7, 16, 20, SCREEN_L), (7, 10, 23, CODE)]:
        R(d, x0, y, x1, y + 1, c)
    R(d, 5, 32, 20, 37, (40, 76, 120, 255))
    for x in (7, 10, 13, 16):
        R(d, x, 34, x + 1, 35, SCREEN_L)
    R(d, 10, 2, 15, 2, PHONE_HI)             # speaker
    return add_outline(im)


def make_cup(w: int = 30, h: int = 28) -> Image.Image:
    im = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    # handle
    d.arc([18, 8, 28, 20], start=-80, end=80, fill=CUP_SH, width=3)
    # body
    RR(d, 3, 5, 21, 25, 4, CUP)
    R(d, 5, 6, 19, 8, (252, 252, 254, 255))
    R(d, 4, 12, 6, 22, CUP_SH)
    R(d, 6, 17, 19, 19, (96, 152, 206, 255))   # stripe
    E(d, 12, 6, 8, 2.3, TEA)
    E(d, 9, 5, 2.5, 1.0, (208, 152, 96, 255))
    R(d, 3, 24, 21, 25, CUP_SH)
    return add_outline(im)


def make_heart(size: int = 24) -> Image.Image:
    im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    s = size / 24.0
    E(d, 8 * s, 9 * s, 5.5 * s, 5.5 * s, HEART)
    E(d, 16 * s, 9 * s, 5.5 * s, 5.5 * s, HEART)
    P(d, [(2.6 * s, 11 * s), (21.4 * s, 11 * s), (12 * s, 21.5 * s)], HEART)
    E(d, 12 * s, 11 * s, 4 * s, 3 * s, HEART_D)
    E(d, 12 * s, 10 * s, 3.4 * s, 2.4 * s, HEART)
    E(d, 7 * s, 8 * s, 2.0 * s, 2.0 * s, HEART_HI)
    return add_outline(im)


def make_music() -> Image.Image:
    im = Image.new("RGBA", (24, 28), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    E(d, 7, 22, 4.5, 3.6, NOTE)             # note head
    E(d, 18, 19, 4.5, 3.6, NOTE)
    R(d, 9, 6, 11, 22, NOTE)               # stems
    R(d, 20, 3, 22, 19, NOTE)
    P(d, [(9, 5), (22, 2), (22, 7), (9, 10)], NOTE_D)   # beam
    P(d, [(9, 6), (22, 3), (22, 5), (9, 8)], NOTE)
    E(d, 6, 21, 1.6, 1.2, (255, 232, 160, 255))
    return add_outline(im)


def _thick_line(d, pts, w, fill):
    for a, b in zip(pts, pts[1:]):
        SEG(d, a, b, w, fill)


def make_question() -> Image.Image:
    im = Image.new("RGBA", (22, 30), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    col = (236, 242, 252, 255)
    # question-mark hook
    d.arc([4, 3, 18, 15], start=180, end=35, fill=col, width=3)
    _thick_line(d, [(14, 12), (11, 17), (11, 20)], 3, col)
    E(d, 11, 25, 2.0, 2.0, col)
    return add_outline(im)


def make_exclamation() -> Image.Image:
    im = Image.new("RGBA", (14, 30), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    col = (255, 214, 92, 255)
    RR(d, 5, 3, 9, 19, 2, col)
    E(d, 7, 25, 2.2, 2.2, col)
    return add_outline(im)


def make_sleep_zzz() -> Image.Image:
    im = Image.new("RGBA", (42, 38), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    def z(x, y, s, col):
        _thick_line(d, [(x, y), (x + 4 * s, y), (x, y + 4 * s), (x + 4 * s, y + 4 * s)], 2, col)
    z(4, 24, 2, ZZZ_D)
    z(16, 15, 3, ZZZ_D)
    z(30, 4, 4, ZZZ)
    z(15, 14, 3, ZZZ)
    z(3, 23, 2, ZZZ)
    return add_outline(im, size=3)


def make_speech_bubble() -> Image.Image:
    im = Image.new("RGBA", (48, 38), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    RR(d, 2, 2, 44, 26, 9, (248, 246, 240, 255))
    P(d, [(10, 24), (22, 24), (8, 35)], (248, 246, 240, 255))
    for x in (13, 21, 29):
        E(d, x + 2, 14, 2.6, 2.6, (60, 58, 76, 255))
    R(d, 4, 24, 42, 25, (212, 208, 220, 255))
    return add_outline(im)


def make_anger() -> Image.Image:
    im = Image.new("RGBA", (28, 28), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    for (a, b) in [((4, 9), (11, 4)), ((17, 4), (24, 9)), ((4, 19), (11, 24)), ((17, 24), (24, 19))]:
        _thick_line(d, [a, b], 3.5, ANGER)
    for (a, b) in [((5, 10), (10, 6)), ((18, 6), (23, 10))]:
        _thick_line(d, [a, b], 1.5, HEART_HI)
    return add_outline(im)


# --- head ---------------------------------------------------------------------------------------


def draw_head(d, hx: float, hy: float, expr: str = "neutral", hair: float = 0.0, look: int = 0):
    """Draws the chibi head. (hx, hy) is the centre of the face; hair spans up to hy-34."""
    hx = round(hx)
    hy = round(hy)
    hp = round(hair)

    # ---- back hair: big fluffy silhouette ----
    E(d, hx - 1, hy - 12, 31, 25, HAIR)              # dome
    E(d, hx - 21, hy - 2, 13, 19, HAIR)              # back/left volume down to the jaw
    E(d, hx + 21, hy - 8, 12, 16, HAIR)              # right side volume
    E(d, hx - 12, hy - 20, 16, 15, HAIR)
    # jagged tufts around the silhouette
    for pts in [
        [(hx - 28, hy - 8), (hx - 38 + hp, hy - 13), (hx - 29, hy + 1)],
        [(hx - 25, hy - 22), (hx - 33 + hp, hy - 29), (hx - 17, hy - 27)],
        [(hx - 10, hy - 31), (hx - 9 + hp, hy - 42), (hx + 1, hy - 33)],
        [(hx + 5, hy - 33), (hx + 12 + hp, hy - 42), (hx + 15, hy - 31)],
        [(hx + 19, hy - 27), (hx + 31 + hp, hy - 32), (hx + 27, hy - 19)],
        [(hx + 28, hy - 12), (hx + 39 + hp, hy - 12), (hx + 30, hy - 2)],
        [(hx + 29, hy + 1), (hx + 37 + hp, hy + 6), (hx + 24, hy + 8)],
        [(hx - 30, hy + 8), (hx - 36 + hp, hy + 15), (hx - 23, hy + 14)],
    ]:
        P(d, pts, HAIR)
    # shading at the back/bottom of the hair
    P(d, [(hx - 33, hy - 6), (hx - 27, hy - 2), (hx - 24, hy + 12), (hx - 16, hy + 10),
          (hx - 20, hy - 4), (hx - 24, hy - 16)], HAIR_D)
    E(d, hx - 12, hy - 24, 18, 9, HAIR_D)
    E(d, hx - 4, hy - 27, 14, 7, HAIR)
    # lighter sweep on the crown
    _thick_line(d, [(hx - 18, hy - 24), (hx - 6, hy - 31), (hx + 8, hy - 30)], 3, HAIR_L)
    _thick_line(d, [(hx - 12, hy - 26), (hx - 2, hy - 31)], 2, HAIR_HI)
    _thick_line(d, [(hx + 14, hy - 26), (hx + 24, hy - 18), (hx + 27, hy - 8)], 2, HAIR_L)
    # stray strands on the very top
    for (dx0, dy0, dx1, dy1) in [(-8, -33, -13 - hp, -42), (7, -32, 13 + hp, -40),
                                 (-24, -22, -31 - hp, -27), (20, -27, 28 + hp, -30)]:
        _thick_line(d, [(hx + dx0, hy + dy0), (hx + dx1, hy + dy1)], 2, HAIR_D)

    # ---- ears + face ----
    E(d, hx - 18, hy + 5, 4.2, 5.2, SKIN_SH)
    E(d, hx + 18, hy + 5, 3.6, 4.6, SKIN_SH)
    E(d, hx, hy + 2, 19, 18, SKIN)                   # face
    E(d, hx, hy + 9, 15.5, 10.5, SKIN)               # jaw/chin rounding
    # cheek shading (left side, under hair)
    P(d, [(hx - 19, hy + 1), (hx - 13, hy + 1), (hx - 14, hy + 12), (hx - 8, hy + 17),
          (hx - 2, hy + 19), (hx - 4, hy + 14), (hx - 12, hy + 8), (hx - 15, hy - 2)], SKIN_SH)
    # forehead highlight under the fringe
    E(d, hx + 3, hy - 4, 8, 3.2, SKIN_HI)

    # ---- stubble: jaw shadow + tiny moustache ----
    for (x, y) in [(-9, 15), (-6, 17), (-3, 18), (0, 19), (3, 19), (6, 18), (9, 16),
                   (12, 13), (-12, 11), (11, 15), (-7, 16), (2, 18), (7, 17)]:
        if _is_skin(d, hx + x, hy + y):
            d.point((hx + x, hy + y), fill=STUB)
    for (x, y) in [(-4, 12), (-3, 12), (0, 12), (1, 12), (4, 11), (-5, 11)]:
        d.point((hx + x, hy + y), fill=STUB_D)

    # ---- nose ----
    E(d, hx + 1 + look, hy + 7, 2.3, 1.7, NOSE)
    d.point((hx + look, hy + 6), fill=SKIN_HI)

    # ---- expression: eyes, brows, mouth ----
    lx, rx = hx - 8 + look, hx + 8 + look
    ey = hy + 1

    def eye_open(cx, wide=False, down=0):
        if wide:
            E(d, cx, ey + down, 4.6, 5.8, EYE_B)
            E(d, cx, ey + down + 1, 2.6, 3.0, EYE_IRIS)
            E(d, cx - 1.6, ey - 2.2 + down, 1.8, 1.8, EYE_W)
            d.point((cx + 1, ey + 2 + down), fill=EYE_W)
        else:
            E(d, cx, ey + down, 3.9, 4.9, EYE_B)
            E(d, cx, ey + down + 1.4, 2.4, 2.6, EYE_IRIS)
            E(d, cx - 1.4, ey - 2 + down, 1.6, 1.6, EYE_W)

    def eye_closed(cx, happy=False):
        if happy:
            d.arc([cx - 4, ey - 4, cx + 4, ey + 3], start=200, end=340, fill=EYE_B, width=2)
        else:
            d.arc([cx - 4, ey - 2, cx + 4, ey + 5], start=20, end=160, fill=EYE_B, width=2)

    def eye_half(cx):
        E(d, cx, ey + 1.5, 3.9, 2.6, EYE_B)
        E(d, cx - 1.2, ey + 1.0, 1.2, 1.2, EYE_W)
        E(d, cx, ey - 1.5, 4.6, 1.8, SKIN)
        _thick_line(d, [(cx - 4, ey - 1), (cx + 4, ey - 1)], 1.6, SKIN_SH2)

    def brows(kind):
        for (cx, sgn) in ((lx, -1), (rx, 1)):
            if kind == "calm":
                _thick_line(d, [(cx - 5, ey - 7), (cx + 5, ey - 8 if sgn < 0 else ey - 7)], 2.4, BROW)
            elif kind == "up":
                _thick_line(d, [(cx - 5, ey - 9), (cx + 5, ey - 10 if sgn < 0 else ey - 9)], 2.2, BROW)
            elif kind == "angry":
                if sgn < 0:
                    _thick_line(d, [(cx - 5, ey - 9), (cx + 5, ey - 6)], 2.6, BROW)
                else:
                    _thick_line(d, [(cx - 5, ey - 6), (cx + 5, ey - 9)], 2.6, BROW)
            elif kind == "sad":
                if sgn < 0:
                    _thick_line(d, [(cx - 5, ey - 6), (cx + 5, ey - 8)], 2.2, BROW)
                else:
                    _thick_line(d, [(cx - 5, ey - 8), (cx + 5, ey - 6)], 2.2, BROW)
            elif kind == "worry":
                if sgn < 0:
                    _thick_line(d, [(cx - 5, ey - 7), (cx + 5, ey - 9)], 2.2, BROW)
                else:
                    _thick_line(d, [(cx - 5, ey - 8), (cx + 5, ey - 10)], 2.2, BROW)
            elif kind == "one_up":
                if sgn < 0:
                    _thick_line(d, [(cx - 5, ey - 7), (cx + 5, ey - 7)], 2.2, BROW)
                else:
                    _thick_line(d, [(cx - 5, ey - 10), (cx + 5, ey - 11)], 2.2, BROW)

    def mouth_small():
        _thick_line(d, [(hx - 3 + look, hy + 12), (hx + 3 + look, hy + 12)], 2.2, MOUTH)

    def mouth_smile(wide=False):
        r = 7 if wide else 5
        d.arc([hx - r + look, hy + 6, hx + r + look, hy + 16 if wide else hy + 13],
              start=25, end=155, fill=MOUTH, width=2)
        if wide:
            E(d, hx + look, hy + 12.5, 3.2, 1.8, MOUTH_D)

    def mouth_frown():
        d.arc([hx - 5 + look, hy + 10, hx + 5 + look, hy + 18], start=215, end=325, fill=MOUTH, width=2)

    def mouth_open(round_=True):
        E(d, hx + look, hy + 13, 3.0, 2.8 if round_ else 2.0, MOUTH_D)
        if not round_:
            E(d, hx + look, hy + 13.6, 2.0, 1.2, TONGUE)

    def mouth_grin():
        d.pieslice([hx - 7 + look, hy + 7, hx + 7 + look, hy + 17], start=10, end=170, fill=MOUTH_D)
        d.pieslice([hx - 5 + look, hy + 8, hx + 5 + look, hy + 13], start=10, end=170, fill=TEETH)
        d.arc([hx - 7 + look, hy + 7, hx + 7 + look, hy + 17], start=5, end=175, fill=MOUTH, width=2)

    def mouth_flat_wavy():
        _thick_line(d, [(hx - 4 + look, hy + 13), (hx - 1 + look, hy + 12), (hx + 2 + look, hy + 13),
                        (hx + 4 + look, hy + 12)], 2, MOUTH)

    def blush(strong=False):
        E(d, hx - 12, hy + 8, 4.2, 2.6, BLUSH_D if strong else BLUSH)
        E(d, hx + 12, hy + 8, 4.2, 2.6, BLUSH_D if strong else BLUSH)

    if expr == "neutral":
        eye_open(lx); eye_open(rx); brows("calm"); mouth_small()
    elif expr == "joy":
        eye_closed(lx, True); eye_closed(rx, True); brows("up"); mouth_grin(); blush()
    elif expr == "smile_closed":
        eye_closed(lx, True); eye_closed(rx, True); brows("calm"); mouth_smile(); blush()
    elif expr == "happy":
        eye_closed(lx, True); eye_closed(rx, True); brows("up"); mouth_smile(True); blush()
    elif expr == "sad":
        eye_open(lx, down=2); eye_open(rx, down=2); brows("sad"); mouth_frown()
    elif expr == "annoyed":
        eye_half(lx); eye_half(rx); brows("angry"); mouth_frown()
    elif expr == "angry":
        eye_open(lx); eye_open(rx); brows("angry"); mouth_open(False)
        E(d, hx - 12, hy + 7, 4.5, 2.6, (228, 130, 116, 255)); E(d, hx + 12, hy + 7, 4.5, 2.6, (228, 130, 116, 255))
    elif expr == "surprised":
        eye_open(lx, wide=True); eye_open(rx, wide=True); brows("up"); mouth_open()
    elif expr == "shy":
        eye_open(lx, down=1); eye_open(rx, down=1); brows("worry"); mouth_smile(); blush(True)
        for y in (hy + 7, hy + 10):
            _thick_line(d, [(hx - 15, hy + y - 1), (hx - 12, hy + y), (hx - 15, hy + y + 1)], 1.6, BLUSH_D)
    elif expr == "sleepy":
        eye_half(lx); eye_half(rx); brows("calm"); E(d, hx + look, hy + 13, 2.6, 2.4, MOUTH_D)
    elif expr == "thoughtful":
        eye_open(lx); eye_open(rx); brows("one_up"); mouth_flat_wavy()
    elif expr == "in_love":
        for cx in (lx, rx):
            E(d, cx - 2, ey - 1, 2.6, 2.6, HEART)
            E(d, cx + 2, ey - 1, 2.6, 2.6, HEART)
            P(d, [(cx - 4.3, ey + 0.5), (cx + 4.3, ey + 0.5), (cx, ey + 5.2)], HEART)
            d.point((cx - 2, ey - 2), fill=HEART_HI)
        brows("up"); mouth_smile(); blush()
    elif expr == "closed":
        eye_closed(lx); eye_closed(rx); brows("calm"); mouth_small()
    elif expr == "pleading":
        eye_open(lx, wide=True); eye_open(rx, wide=True); brows("sad"); mouth_small()
    elif expr == "yell":
        brows("angry"); mouth_open(False)
    else:
        eye_open(lx); eye_open(rx); brows("calm"); mouth_small()

    # ---- front hair: cap + jagged fringe + side locks ----
    P(d, [(hx - 23, hy - 4), (hx - 25, hy - 17), (hx - 15, hy - 28), (hx - 1, hy - 33),
          (hx + 13, hy - 30), (hx + 23, hy - 19), (hx + 24, hy - 5), (hx + 20, hy - 3),
          (hx + 16, hy - 9), (hx + 12, hy - 3), (hx + 8, hy - 9), (hx + 4, hy - 2),
          (hx - 1, hy - 9), (hx - 6, hy - 2), (hx - 10, hy - 8), (hx - 14, hy - 2),
          (hx - 18, hy - 8), (hx - 20, hy - 3)], HAIR)
    # side locks over the temples/ears
    P(d, [(hx - 24, hy - 8), (hx - 29, hy + 4), (hx - 26, hy + 16), (hx - 18, hy + 10),
          (hx - 19, hy - 2)], HAIR)
    P(d, [(hx - 22, hy + 2), (hx - 25, hy + 12), (hx - 21, hy + 5)], HAIR_D)
    P(d, [(hx + 23, hy - 9), (hx + 29, hy - 1), (hx + 27, hy + 8), (hx + 21, hy + 6),
          (hx + 20, hy - 2)], HAIR)
    # fringe shading + highlights
    _thick_line(d, [(hx - 14, hy - 12), (hx - 4, hy - 16), (hx + 8, hy - 15)], 3, HAIR_L)
    _thick_line(d, [(hx + 2, hy - 25), (hx + 12, hy - 24), (hx + 19, hy - 18)], 2, HAIR_HI)
    _thick_line(d, [(hx - 17, hy - 20), (hx - 10, hy - 25)], 2, HAIR_L)
    for (x, y0, y1) in [(-1, -9, -3), (8, -9, -4), (-14, -8, -3), (16, -9, -4)]:
        _thick_line(d, [(hx + x, hy + y0), (hx + x - 1, hy + y1)], 2, HAIR_D)


def _is_skin(d, x, y):
    try:
        c = d.im.getpixel((x, y))
    except Exception:
        return False
    return c == SKIN or c == SKIN_HI or c == BLUSH


# --- body parts ---------------------------------------------------------------------------------


def draw_sweater_torso(d, cx: float, top: float, height: float = 40, half_w: float = 25.0):
    """Black chunky knit sweater body with a tall rolled collar."""
    bottom = top + height
    # main body silhouette
    RR(d, cx - half_w, top + 4, cx + half_w, bottom - 6, 14, SW)
    E(d, cx, top + height * 0.55, half_w, height * 0.36, SW)
    R(d, cx - half_w + 6, top, cx + half_w - 6, top + 16, SW)
    # side shading
    RR(d, cx - half_w, top + 6, cx - half_w + 7, bottom - 8, 8, SW_D)
    P(d, [(cx + half_w - 8, top + 12), (cx + half_w, top + 14), (cx + half_w, bottom - 8),
          (cx + half_w - 10, bottom - 6)], SW_D)
    P(d, [(cx - half_w, top + 16), (cx - half_w + 5, top + 16), (cx - half_w + 4, bottom - 10),
          (cx - half_w, bottom - 12)], SW_DD)
    # bottom hem rib
    RR(d, cx - half_w + 4, bottom - 8, cx + half_w - 4, bottom - 2, 4, SW_D)
    for x in range(round(cx - half_w + 8), round(cx + half_w - 6), 4):
        R(d, x, bottom - 7, x + 1, bottom - 3, SW_DD)
    # chest/collar highlights and knit folds
    RR(d, cx - 9, top + 12, cx + 10, top + 20, 6, SW_L)
    _thick_line(d, [(cx - 14, top + 24), (cx - 6, top + 27), (cx + 5, top + 25)], 2, SW_L)
    _thick_line(d, [(cx - 10, top + 30), (cx + 2, top + 33), (cx + 13, top + 30)], 2, SW_L)
    _thick_line(d, [(cx - 16, top + 18), (cx - 10, top + 20)], 2, SW_HI)
    _thick_line(d, [(cx + 8, top + 14), (cx + 15, top + 17)], 2, SW_HI)
    # short vertical knit ribs
    for x in (round(cx - 18), round(cx - 11), round(cx + 14), round(cx + 19)):
        _thick_line(d, [(x, top + 22), (x, bottom - 10)], 1.6, SW_D if x < cx else SW_L)

    # high rolled turtleneck collar
    cw = 16
    RR(d, cx - cw, top - 8, cx + cw, top + 8, 7, SW_DD)
    RR(d, cx - cw + 2, top - 7, cx + cw - 2, top + 5, 6, SW)
    RR(d, cx - cw + 5, top - 5, cx + cw - 4, top - 1, 3, SW_L)
    _thick_line(d, [(cx - cw + 4, top + 3), (cx + cw - 5, top + 3)], 2, SW_D)
    for x in range(round(cx - cw + 6), round(cx + cw - 4), 4):
        R(d, x, top + 1, x + 1, top + 4, SW_L)


def draw_arm(d, shoulder, elbow, hand, front=True, width=11):
    """Sweater sleeve (upper arm + forearm) with a cuff; the hand is drawn separately."""
    base = SW if front else SW_D
    shade = SW_D if front else SW_DD
    hi = SW_L if front else SW
    SEG(d, shoulder, elbow, width + 2, shade)
    SEG(d, elbow, hand, width + 2, shade)
    SEG(d, shoulder, elbow, width, base)
    SEG(d, elbow, hand, width, base)
    # highlights along the upper edge
    dx, dy = elbow[0] - shoulder[0], elbow[1] - shoulder[1]
    n = math.hypot(dx, dy) or 1.0
    nx, ny = -dy / n, dx / n
    if ny > 0:
        nx, ny = -nx, -ny
    _thick_line(d, [(shoulder[0] + nx * 3, shoulder[1] + ny * 3),
                    (elbow[0] + nx * 3, elbow[1] + ny * 3)], 2.4, hi)
    # cuff
    dx, dy = hand[0] - elbow[0], hand[1] - elbow[1]
    n = math.hypot(dx, dy) or 1.0
    ux, uy = dx / n, dy / n
    cuff = (hand[0] - ux * 5.5, hand[1] - uy * 5.5)
    SEG(d, (cuff[0] - uy * 4.5, cuff[1] + ux * 4.5), (cuff[0] + uy * 4.5, cuff[1] - ux * 4.5), 4, shade)
    SEG(d, (cuff[0] - uy * 4.0, cuff[1] + ux * 4.0), (cuff[0] + uy * 4.0, cuff[1] - ux * 4.0), 2.4, base)


def draw_hand(d, hand, kind="fist"):
    x, y = hand
    E(d, x, y, 5.2, 5.0, SKIN)
    E(d, x, y + 1.6, 4.4, 3.4, SKIN_SH)
    E(d, x, y, 4.4, 4.2, SKIN)
    E(d, x - 1.2, y - 1.6, 2.0, 1.6, SKIN_HI)
    if kind == "thumb":
        RR(d, x - 1.5, y - 10, x + 2.5, y - 3, 2, SKIN)
        R(d, x - 0.5, y - 9, x + 1.5, y - 8, SKIN_HI)
        _thick_line(d, [(x - 3, y + 1), (x + 3, y + 1)], 1.6, SKIN_SH2)
    elif kind == "open":
        for i, (ox, oy) in enumerate([(-3, -5.5), (0, -6.5), (3, -5.5)]):
            SEG(d, (x + ox * 0.6, y - 2), (x + ox, y + oy), 2.6, SKIN)
    elif kind == "palm_up":
        E(d, x + 2, y - 2, 5.4, 3.4, SKIN)
        E(d, x - 3, y - 3, 2.6, 2.4, SKIN)
        E(d, x + 2, y - 3, 2.6, 1.2, SKIN_HI)
    elif kind == "point":
        SEG(d, (x + 2, y - 2), (x + 9, y - 4), 3.0, SKIN)


def draw_leg(d, hip, knee, ankle, front=True, width=13):
    base = PT if front else PT_D
    shade = PT_D if front else (16, 18, 25, 255)
    SEG(d, hip, knee, width + 1, shade)
    SEG(d, knee, ankle, width, shade)
    SEG(d, hip, knee, width - 1, base)
    SEG(d, knee, ankle, width - 2, base)
    hi = PT_L if front else (42, 45, 60, 255)
    _thick_line(d, [(hip[0] + 3, hip[1] + 2), (knee[0] + 3, knee[1] - 2)], 2.2, hi)
    _thick_line(d, [(knee[0] + 3, knee[1] + 3), (ankle[0] + 3, ankle[1] - 3)], 2.0, hi)


def draw_shoe(d, ankle, front=True, flip_dir=1):
    """Dark sneaker with a pale sole; toe points to the right (+x)."""
    ax, ay = ankle
    base = SH if front else SH_D
    sole = SOLE if front else SOLE_SH
    # upper
    RR(d, ax - 9, ay - 1, ax + 12, ay + 5, 4, base)
    E(d, ax + 11, ay + 2, 5.5, 3.8, base)
    # toe cap + heel
    E(d, ax + 12, ay + 2.4, 4.0, 3.0, SH_HI if front else SH)
    RR(d, ax - 9, ay - 1, ax - 2, ay + 2, 2, SH_HI if front else base)
    # laces
    for i, lx in enumerate((ax + 1, ax + 4, ax + 7)):
        R(d, lx, ay - 1, lx + 2, ay, (226, 228, 236, 255) if front else (150, 154, 168, 255))
    # sole
    RR(d, ax - 10, ay + 5, ax + 16, ay + 9, 2, sole)
    R(d, ax - 8, ay + 5, ax + 13, ay + 6, SOLE if front else SOLE_SH)
    if front:
        R(d, ax - 9, ay + 8, ax + 15, ay + 8, SOLE_SH)
    # sole tread notches
    for x in range(round(ax - 6), round(ax + 14), 5):
        d.point((x, ay + 9), fill=OUT)


# --- standing composition -----------------------------------------------------------------------


def stand_legs(bob=0, stride_front=0.0, stride_back=0.0, lift_front=0.0, lift_back=0.0):
    """Default legs for a standing/walking pose. Returns dicts for back & front legs."""
    def leg(hip_x, base_x, stride, lift):
        hip = (hip_x, 103 + bob)
        ankle = (base_x + stride, 115 + bob - lift)
        knee = ((hip[0] + ankle[0]) / 2 + 2.5 + 0.25 * stride, (hip[1] + ankle[1]) / 2 - 1.5)
        return {"hip": hip, "knee": knee, "ankle": ankle}
    return leg(54, 52, stride_back, lift_back), leg(71, 72, stride_front, lift_front)


def standing_frame(
    *,
    bob=0,
    lean=0,
    back_leg=None,
    front_leg=None,
    arm_back=None,
    arm_front=None,
    head_xy=None,
    head_extra=(0, 0),          # extra head offset (dx, dy) relative to default
    expr="neutral",
    hair=0.0,
    look=1,
    hand_back_kind="fist",
    hand_front_kind="fist",
    torso=None,                 # (cx, top, height)
    prop=None,                  # callable(img, d) drawn after the body, before the outline
    after_head=None,            # callable(d) drawn after the head, before the outline
    overlay=None,               # callable(img, d) drawn after the outline
    outline=True,
):
    img = canvas()
    d = ImageDraw.Draw(img)
    if back_leg is None or front_leg is None:
        bl, fl = stand_legs(bob)
        back_leg = back_leg or bl
        front_leg = front_leg or fl
    if arm_back is None:
        arm_back = ((39, 77 + bob), (34, 89 + bob), (37, 100 + bob))
    if arm_front is None:
        arm_front = ((85, 75 + bob), (90, 88 + bob), (87, 100 + bob))
    if torso is None:
        torso = (CX + lean, 62 + bob, 40)
    if head_xy is None:
        head_xy = (CX + lean - 1 + head_extra[0], 47 + bob + head_extra[1])

    # back arm
    draw_arm(d, arm_back[0], arm_back[1], arm_back[2], front=False)
    draw_hand(d, arm_back[2], hand_back_kind)
    # legs: back first, then front
    draw_leg(d, back_leg["hip"], back_leg["knee"], back_leg["ankle"], front=False)
    draw_shoe(d, back_leg["ankle"], front=False)
    draw_leg(d, front_leg["hip"], front_leg["knee"], front_leg["ankle"], front=True)
    draw_shoe(d, front_leg["ankle"], front=True)
    # torso + collar
    draw_sweater_torso(d, torso[0], torso[1], torso[2])
    # front arm
    draw_arm(d, arm_front[0], arm_front[1], arm_front[2], front=True)
    draw_hand(d, arm_front[2], hand_front_kind)
    # head
    draw_head(d, head_xy[0], head_xy[1], expr=expr, hair=hair, look=look)
    if after_head is not None:
        after_head(d)
    if prop is not None:
        prop(img, d)
    if outline:
        img = add_outline(img)
        d = ImageDraw.Draw(img)
    if overlay is not None:
        overlay(img, d)
    return img


# --- animations: idle / walk / run -------------------------------------------------------------


def frames_idle() -> list[Image.Image]:
    """8 frames: breathing, blinking, small head/hair movement, hands in pockets style sway."""
    out = []
    specs = [
        # (bob, head_dy, expr, hair, look, arm_shift) — every frame differs from its neighbours
        (0, 0, "neutral", 0, 1, 0.0),
        (0, 0, "neutral", 1, 1, 0.5),
        (-1, 0, "neutral", 0, 1, -0.5),
        (-1, -1, "neutral", 1, 1, -0.5),
        (0, 0, "closed", 1, 1, 0.0),          # blink
        (0, 0, "neutral", 0, 2, 0.0),         # glance aside
        (0, 0, "neutral", -1, 2, 0.0),
        (-1, 0, "neutral", -1, 1, -0.5),
    ]
    for (bob, hdy, expr, hair, look, asw) in specs:
        arm_f = ((85, 75 + bob), (90 + asw, 88 + bob), (86 + asw, 101 + bob))
        arm_b = ((39, 77 + bob), (34, 89 + bob), (37, 100 + bob))
        out.append(standing_frame(bob=bob, head_extra=(0, hdy), expr=expr, hair=hair, look=look,
                                  arm_front=arm_f, arm_back=arm_b))
    return out


def frames_walk() -> list[Image.Image]:
    """8-frame walk cycle (run in place; the engine moves the sprite and flips it for left)."""
    out = []
    for i in range(8):
        p = 2 * math.pi * i / 8
        stride_f = 13.0 * math.sin(p)
        stride_b = 13.0 * math.sin(p + math.pi)
        lift_f = max(0.0, math.cos(p)) * 6.5
        lift_b = max(0.0, math.cos(p + math.pi)) * 6.5
        bob = -round((lift_f + lift_b) * 0.28)
        bl, fl = stand_legs(bob, stride_f, stride_b, lift_f, lift_b)
        swing = 8.0 * math.sin(p)
        arm_f = ((85, 75 + bob), (90 - swing * 0.5, 88 + bob), (86 - swing, 100 + bob - abs(swing) * 0.15))
        arm_b = ((39, 77 + bob), (34 + swing * 0.5, 89 + bob), (37 + swing, 100 + bob - abs(swing) * 0.15))
        out.append(standing_frame(bob=bob, back_leg=bl, front_leg=fl, arm_front=arm_f, arm_back=arm_b,
                                  expr="neutral", hair=round(1.4 * math.sin(p + 0.6)), look=1))
    return out


def frames_run() -> list[Image.Image]:
    """8-frame run cycle: forward lean, long strides, bent pumping arms, flowing hair."""
    out = []
    for i in range(8):
        p = 2 * math.pi * i / 8
        stride_f = 20.0 * math.sin(p)
        stride_b = 20.0 * math.sin(p + math.pi)
        lift_f = max(0.0, math.cos(p)) * 10.0
        lift_b = max(0.0, math.cos(p + math.pi)) * 10.0
        bob = -round(0.3 + (lift_f + lift_b) * 0.17)      # at most -2 px so the hair stays in-frame
        lean = 4
        bl, fl = stand_legs(bob, stride_f + 2, stride_b + 2, lift_f, lift_b)
        # bent arms pumping
        sw = math.sin(p)
        arm_f = ((85 + lean, 75 + bob), (84 + lean - 5 * sw, 86 + bob), (88 + lean - 11 * sw, 82 + bob + 5 * sw))
        arm_b = ((39 + lean, 77 + bob), (44 + lean + 4 * sw, 88 + bob), (40 + lean + 10 * sw, 84 + bob - 5 * sw))
        out.append(standing_frame(bob=bob, lean=lean, back_leg=bl, front_leg=fl, arm_front=arm_f, arm_back=arm_b,
                                  expr="neutral", hair=round(-2 + 1.5 * math.sin(2 * p)), look=2,
                                  head_extra=(2, 0)))
    return out


# --- animations: sitting / working / sleep ------------------------------------------------------


def sitting_base(d, expr="neutral", look=0, bob=0, hair=0.0, lean=0):
    """Draws the seated body (no arms) on draw object `d`; returns head centre (hx, hy)."""
    # torso: upright, sitting lower than standing
    tx, ty = CX - 4 + lean, 76 + bob
    draw_sweater_torso(d, tx, ty, 38)
    # hips/legs: bent knee up, shin down, sneaker forward
    hip = (tx - 2, 108 + bob)
    knee = (tx + 26, 96 + bob)
    ankle = (tx + 22, 112 + bob)
    # back leg (slightly offset, darker)
    draw_leg(d, (hip[0] - 6, hip[1]), (knee[0] - 9, knee[1] + 3), (ankle[0] - 8, ankle[1] + 2), front=False, width=13)
    draw_shoe(d, (ankle[0] - 8, ankle[1] + 2), front=False)
    # front leg
    draw_leg(d, hip, knee, ankle, front=True, width=14)
    draw_shoe(d, (ankle[0] + 2, ankle[1] + 1), front=True)
    # head
    hx, hy = tx - 1, ty - 19
    draw_head(d, hx, hy, expr=expr, hair=hair, look=look)
    return tx, ty, (hx, hy)


def frames_sitting() -> list[Image.Image]:
    """6 frames: hugging knees (2), resting on one hand looking around (2), hand on chin (2)."""
    out = []
    # --- 0,1: hugging knees ---
    for i, (bob, expr, hair) in enumerate([(0, "neutral", 0), (-1, "smile_closed", 1)]):
        img = canvas()
        d = ImageDraw.Draw(img)
        tx, ty, (hx, hy) = sitting_base(d, expr=expr, look=1, bob=bob, hair=hair, lean=1)
        # arms wrapping the knees
        draw_arm(d, (tx + 19, ty + 12), (tx + 32, ty + 24), (tx + 28, ty + 30), front=True)
        draw_hand(d, (tx + 28, ty + 30))
        draw_arm(d, (tx - 20, ty + 13), (tx + 4, ty + 32), (tx + 24, ty + 31), front=True)
        draw_hand(d, (tx + 24, ty + 31))
        out.append(add_outline(img))
    # --- 2,3: leaning on one hand, looking around ---
    for i, (look, hx_off, expr, hair) in enumerate([(-1, -1, "neutral", 0), (2, 1, "neutral", -1)]):
        img = canvas()
        d = ImageDraw.Draw(img)
        tx, ty, (hx, hy) = sitting_base(d, expr=expr, look=look, bob=0, hair=hair, lean=-2)
        # supporting arm: hand planted on the floor behind
        draw_arm(d, (tx - 20, ty + 13), (tx - 30, ty + 30), (tx - 26, ty + 40), front=False)
        draw_hand(d, (tx - 26, ty + 40))
        # other arm resting on the knee
        draw_arm(d, (tx + 19, ty + 12), (tx + 30, ty + 25), (tx + 26, ty + 31), front=True)
        draw_hand(d, (tx + 26, ty + 31))
        out.append(add_outline(img))
    # --- 4,5: hand on chin, thinking ---
    for i, (bob, expr, look, hair) in enumerate([(0, "thoughtful", 1, 0), (0, "thoughtful", 0, 1)]):
        img = canvas()
        d = ImageDraw.Draw(img)
        tx, ty, (hx, hy) = sitting_base(d, expr=expr, look=look, bob=bob, hair=hair, lean=0)
        # propping arm up to the chin
        draw_arm(d, (tx + 18, ty + 14), (tx + 27, ty + 24), (tx + 9, ty + 2), front=True)
        draw_hand(d, (tx + 9, ty + 2))
        # other hand on the lap
        draw_arm(d, (tx - 20, ty + 13), (tx - 12, ty + 30), (tx + 10, ty + 36), front=True)
        draw_hand(d, (tx + 10, ty + 36))
        out.append(add_outline(img))
    return out


def frames_working() -> list[Image.Image]:
    """6 frames: sitting with a laptop on the lap, typing, reading the screen, thinking, pausing."""
    laptop = make_laptop_small()
    out = []
    # (bob, expr, look, head_dx, hair, left hand offset or None, right hand offset)
    specs = [
        (0, "neutral", 2, 0, 0, (0, 0), (0, 0)),
        (0, "neutral", 2, 0, 1, (2, -3), (0, 0)),
        (0, "neutral", 2, 0, 0, (0, 0), (-2, -3)),
        (-1, "neutral", 2, 1, 0, (1, -2), (-1, -2)),
        (0, "thoughtful", 1, -1, 0, None, None),      # thinking, hand to chin
        (0, "closed", 2, 0, 1, (0, 1), (0, 1)),       # pause / blink
    ]
    for (bob, expr, look, hdx, hair, lh, rh) in specs:
        img = canvas()
        d = ImageDraw.Draw(img)
        tx, ty, (hx, hy) = sitting_base(d, expr=expr, look=look, bob=bob, hair=hair, lean=0)
        # compact laptop on the lap: 50x36 at (tx-11, ty+15) -> x 49..99, y 91..127
        paste(img, laptop, tx - 11, ty + 15 + bob)
        d = ImageDraw.Draw(img)
        if lh is None:
            # thinking: front hand to the chin, other hand resting near the laptop
            draw_arm(d, (tx + 18, ty + 12), (tx + 30, ty + 24), (tx + 12, ty + 7), front=True)
            draw_hand(d, (tx + 12, ty + 7))
            draw_arm(d, (tx - 18, ty + 12), (tx - 12, ty + 30), (tx + 8, ty + 38 + bob), front=True)
            draw_hand(d, (tx + 8, ty + 38 + bob))
        else:
            lx, ly = tx + 16 + lh[0], ty + 40 + lh[1] + bob
            rx_, ry_ = tx + 30 + rh[0], ty + 40 + rh[1] + bob
            draw_arm(d, (tx - 18, ty + 12), (tx - 12, ty + 29), (lx, ly), front=True)
            draw_hand(d, (lx, ly))
            draw_arm(d, (tx + 18, ty + 12), (tx + 28, ty + 27), (rx_, ry_), front=True)
            draw_hand(d, (rx_, ry_))
        out.append(add_outline(img))
    return out


def frames_sleep() -> list[Image.Image]:
    """6 frames: lying on the side asleep, slow breathing, small head shifts, turning in sleep."""
    out = []
    # (breath phase, head dx, head dy, hair phase, curl)
    specs = [(0, 0, 0, 0, 0), (1, 0, 0, 0, 0), (2, 0, 1, 1, 0), (1, 0, 0, -1, 0),
             (0, -1, 1, -1, 1), (0, 1, 0, 1, 0)]
    for (breath, hdx, hdy, hair, curl) in specs:
        img = canvas()
        d = ImageDraw.Draw(img)
        ty = 88 - (breath + 1) // 2   # torso row; the whole pose stays inside the 128x128 frame
        # torso lying horizontally: back at the left, shoulders at the right
        RR(d, 34, ty, 78, ty + 26, 12, SW)
        E(d, 56, ty + 14, 24, 13, SW)
        # sweater shading + ribs
        RR(d, 38, ty + 18, 76, ty + 25, 5, SW_D)
        _thick_line(d, [(48, ty + 4), (70, ty + 6)], 2, SW_L)
        _thick_line(d, [(44, ty + 10), (54, ty + 12)], 2, SW_L)
        for x in (52, 60, 68):
            _thick_line(d, [(x, ty + 15), (x + 1, ty + 23)], 1.6, SW_D)
        # legs to the left (two stacked, slightly bent)
        draw_leg(d, (40, ty + 10), (24, ty + 8), (14, ty + 14), front=True, width=13)
        draw_shoe(d, (14, ty + 15), front=True)
        draw_leg(d, (40, ty + 18), (24, ty + 20), (16, ty + 26), front=False, width=12)
        draw_shoe(d, (16, ty + 27), front=False)
        # turtleneck collar
        RR(d, 74, ty - 2, 86, ty + 20, 6, SW_DD)
        RR(d, 76, ty, 84, ty + 16, 5, SW)
        # arm under the head + arm in front
        draw_arm(d, (78, ty + 14), (88, ty + 24), (100, ty + 18), front=True)
        draw_hand(d, (100, ty + 18))
        draw_arm(d, (66, ty + 8), (58, ty + 20), (52, ty + 24), front=True)
        draw_hand(d, (52, ty + 24))
        # head resting on the arm, facing right
        draw_head(d, 84 + hdx, ty - 2 + hdy, expr="closed", hair=hair, look=1)
        out.append(add_outline(img))
    return out


def frames_lying_open() -> list[Image.Image]:
    """2 frames for the prank 'lie down': on his back, eyes open / blinking, stars overhead."""
    out = []
    for i in range(2):
        img = canvas()
        d = ImageDraw.Draw(img)
        ty = 88
        RR(d, 34, ty, 78, ty + 26, 12, SW)
        E(d, 56, ty + 14, 24, 13, SW)
        RR(d, 38, ty + 18, 76, ty + 25, 5, SW_D)
        _thick_line(d, [(48, ty + 4), (70, ty + 6)], 2, SW_L)
        draw_leg(d, (40, ty + 10), (24, ty + 8), (14, ty + 14), front=True, width=13)
        draw_shoe(d, (14, ty + 15), front=True)
        draw_leg(d, (40, ty + 18), (24, ty + 20), (16, ty + 26), front=False, width=12)
        draw_shoe(d, (16, ty + 27), front=False)
        RR(d, 74, ty - 2, 86, ty + 20, 6, SW_DD)
        RR(d, 76, ty, 84, ty + 16, 5, SW)
        draw_arm(d, (78, ty + 14), (88, ty + 24), (100, ty + 18), front=True)
        draw_hand(d, (100, ty + 18))
        draw_arm(d, (66, ty + 8), (58, ty + 20), (52, ty + 24), front=True)
        draw_hand(d, (52, ty + 24))
        draw_head(d, 86, ty - 2, expr="neutral" if i == 0 else "closed", hair=0, look=1)
        img = add_outline(img)
        d = ImageDraw.Draw(img)
        # little stars orbiting the head (prank)
        star = (252, 224, 92, 255)
        for (sx, sy) in [(64, ty - 44), (108, ty - 34)]:
            _thick_line(d, [(sx - 2, sy), (sx + 2, sy)], 2, star)
            _thick_line(d, [(sx, sy - 2), (sx, sy + 2)], 2, star)
        px_, py_ = [(92, ty - 52), (116, ty - 46)][i]
        _thick_line(d, [(px_ - 1.5, py_), (px_ + 1.5, py_)], 2, star)
        _thick_line(d, [(px_, py_ - 1.5), (px_, py_ + 1.5)], 2, star)
        out.append(img)
    return out


# --- emotions (head portraits) ------------------------------------------------------------------


EMOTIONS = [
    ("neutral", "neutral"), ("joy", "joy"), ("smile_closed", "smile_closed"), ("sad", "sad"),
    ("annoyed", "annoyed"), ("surprised", "surprised"), ("shy", "shy"), ("sleepy", "sleepy"),
    ("thoughtful", "thoughtful"), ("in_love", "in_love"),
]


def emotions_frames() -> dict[str, Image.Image]:
    out = {}
    for name, expr in EMOTIONS:
        img = canvas()
        d = ImageDraw.Draw(img)
        # small bust: shoulders + tall rolled collar right under the chin
        RR(d, 34, 94, 94, 124, 13, SW)
        RR(d, 34, 100, 45, 120, 7, SW_D)
        P(d, [(80, 96), (94, 96), (94, 122), (84, 122)], SW_D)
        RR(d, 46, 82, 82, 104, 9, SW_DD)
        RR(d, 48, 84, 80, 101, 7, SW)
        RR(d, 52, 86, 76, 91, 3, SW_L)
        _thick_line(d, [(54, 97), (76, 97)], 2, SW_D)
        for x in range(52, 78, 4):
            R(d, x, 94, x + 1, 97, SW_L)
        _thick_line(d, [(56, 109), (62, 112), (70, 110)], 2, SW_L)
        draw_head(d, 64, 64, expr=expr, hair=0, look=0)
        out[name] = add_outline(img)
    return out


# --- actions ------------------------------------------------------------------------------------


def _wave_action():
    frames = []
    for i in range(6):
        w = [0, 3, 5, 3, 0, -2][i]
        bob = [0, -1, -1, 0, -1, -1][i]
        expr = "joy" if i in (1, 2, 3) else "happy"
        arm_f = ((85, 75 + bob), (102, 66 + bob), (108 + w, 42 + bob + abs(w) * 0.3))
        arm_b = ((39, 77 + bob), (34, 89 + bob), (37, 100 + bob))
        frames.append(standing_frame(bob=bob, arm_front=arm_f, arm_back=arm_b, expr=expr,
                                     hair=round(w * 0.4), look=1, hand_front_kind="open"))
    return frames


def _thumbs_up_action():
    frames = []
    for i, (bob, hy, expr) in enumerate([(0, 88, "smile_closed"), (0, 80, "happy"), (-1, 78, "happy"), (0, 80, "happy")]):
        arm_f = ((85, 75 + bob), (95, 86 + bob), (90, hy + bob))
        arm_b = ((39, 77 + bob), (34, 89 + bob), (37, 100 + bob))
        frames.append(standing_frame(bob=bob, arm_front=arm_f, arm_back=arm_b, expr=expr,
                                     look=2, hand_front_kind="thumb", hair=1 if i == 2 else 0))
    return frames


def _drink_tea_action():
    cup = make_cup()
    frames = []
    # (bob, expr, elbow, hand(holding the cup), hair, steam)
    seq = [
        (0, "neutral", (87, 79), (83, 71), 0, False),      # кружка на уровне груди
        (0, "neutral", (89, 77), (80, 58), 0, True),       # поднимает кружку
        (0, "closed", (87, 78), (78, 50), 1, True),        # глоток
        (1, "closed", (87, 79), (77, 48), 1, True),        # глоток, голова чуть запрокинута
        (0, "smile_closed", (87, 78), (82, 66), 0, True),  # опускает кружку
        (0, "happy", (87, 78), (86, 80), 0, False),        # доволен
    ]
    for (bob, expr, elbow, hand, hair, has_steam) in seq:
        hx, hy = hand[0], hand[1] + bob

        def prop(img, d, hx=hx, hy=hy):
            paste(img, cup, int(hx - 6), int(hy - 8))

        def overlay(img, d, hx=hx, hy=hy):
            for (dx, dy, r) in [(3, -13, 2.0), (6, -18, 2.6), (4, -24, 1.8)]:
                E(d, hx + dx, hy + dy, r, r, (244, 240, 232, 255))

        arm_f = ((85, 75 + bob), elbow, (hx, hy))
        arm_b = ((39, 77 + bob), (34, 89 + bob), (37, 100 + bob))
        img = standing_frame(bob=bob, arm_front=arm_f, arm_back=arm_b, expr=expr, hair=hair, look=1,
                             prop=prop, overlay=overlay if has_steam else None)
        frames.append(img)
    return frames


def _hold_phone_action():
    phone = make_smartphone()
    frames = []
    for i in range(4):
        dy = [0, 1, 0, 1][i]
        expr = "neutral" if i != 2 else "smile_closed"
        def prop(img, d, dy=dy):
            paste(img, phone, 76, 72 + dy)
        arm_f = ((85, 75), (89, 86), (84, 92 + dy))
        arm_b = ((39, 77), (34, 89), (37, 100))
        frames.append(standing_frame(arm_front=arm_f, arm_back=arm_b, expr=expr, look=2,
                                     head_extra=(1, 1), prop=prop, hair=1 if i % 2 else 0))
    return frames


def _look_at_user_action():
    frames = []
    for i in range(4):
        w = [0, 1, 0, -1][i]
        expr = "neutral" if i != 1 else "smile_closed"
        arm_f = ((85, 75), (94, 70), (93 + w, 58))
        arm_b = ((39, 77), (34, 89), (37, 100))
        frames.append(standing_frame(lean=2, arm_front=arm_f, arm_back=arm_b, expr=expr, look=2,
                                     head_extra=(1, 0), hand_front_kind="open", hair=w))
    return frames


def _question_action():
    q = make_question()
    frames = []
    for i in range(4):
        dy = [0, -2, -1, 0][i]
        arm_f = ((85, 75), (95, 82), (94, 76 + dy * 0.5))
        arm_b = ((39, 77), (36, 89), (48, 98))
        def overlay(img, d, dy=dy):
            paste(img, q, 94, 16 + dy)
        frames.append(standing_frame(arm_front=arm_f, arm_back=arm_b, expr="surprised", look=2,
                                     head_extra=(0, -1), hand_front_kind="palm_up",
                                     hand_back_kind="palm_up", overlay=overlay, hair=dy * -0.5))
    return frames


def _cover_face_action():
    frames = []
    for i in range(4):
        peek = i == 2
        bob = [0, 1, 1, 0][i]
        expr = "shy" if not peek else "neutral"
        # hands in front of the face (drawn after the head, before the outline)
        if peek:
            arm_f = ((86, 75 + bob), (97, 58 + bob), (72, 56 + bob))
            arm_b = ((39, 77 + bob), (27, 60 + bob), (50, 50 + bob))
        else:
            arm_f = ((86, 75 + bob), (96, 58 + bob), (73, 49 + bob))
            arm_b = ((39, 77 + bob), (29, 59 + bob), (54, 49 + bob))

        def after(d, arm_f=arm_f, arm_b=arm_b):
            draw_arm(d, arm_b[0], arm_b[1], arm_b[2], front=False)
            draw_hand(d, arm_b[2], "open")
            draw_arm(d, arm_f[0], arm_f[1], arm_f[2], front=True)
            draw_hand(d, arm_f[2], "open")

        frames.append(standing_frame(bob=bob, expr=expr, look=1, head_extra=(0, 1 if i in (1, 2) else 0),
                                     hair=i % 2, after_head=after,
                                     arm_front=((85, 76 + bob), (90, 86 + bob), (84, 94 + bob)),
                                     arm_back=((39, 78 + bob), (36, 88 + bob), (44, 94 + bob))))
    return frames


def _rejoice_action():
    frames = []
    for i in range(6):
        bob = [0, -2, -2, -1, 0, -2][i]
        up = [0, 2, 4, 2, 0, 1][i]
        arm_f = ((85, 75 + bob), (100, 71 + bob), (109, 42 + bob - up))
        arm_b = ((39, 77 + bob), (24, 71 + bob), (15, 42 + bob - up))
        frames.append(standing_frame(bob=bob, arm_front=arm_f, arm_back=arm_b, expr="joy" if i % 2 == 0 else "happy",
                                     look=1, hand_front_kind="open", hand_back_kind="open",
                                     hair=round(-up * 0.8)))
    return frames


def _shrug_action():
    frames = []
    for i in range(4):
        bob = [0, -1, -1, 0][i]
        w = [0, 2, 2, 0][i]
        arm_f = ((85, 75 + bob), (99, 80 + bob), (100 + w, 80 + bob))
        arm_b = ((39, 77 + bob), (25, 80 + bob), (24 - w, 80 + bob))
        frames.append(standing_frame(bob=bob, arm_front=arm_f, arm_back=arm_b, expr="shy" if i == 1 else "thoughtful",
                                     look=2, head_extra=(0, -1 if i in (1, 2) else 0),
                                     hand_front_kind="palm_up", hand_back_kind="palm_up", hair=w))
    return frames


def _sit_with_phone_action():
    phone = make_smartphone()
    frames = []
    for i in range(4):
        dy = [0, 1, 0, 1][i]
        img = canvas()
        d = ImageDraw.Draw(img)
        expr = "neutral" if i != 2 else "smile_closed"
        tx, ty, (hx, hy) = sitting_base(d, expr=expr, look=2, bob=0, hair=i % 2, lean=-1)
        # phone held up in both hands, fully inside the frame: x 70..95, y 81..125
        paste(img, phone, tx + 11, ty + 5 + dy)
        d = ImageDraw.Draw(img)
        draw_arm(d, (tx + 18, ty + 12), (tx + 31, ty + 22), (tx + 37, ty + 29 + dy), front=True)
        draw_hand(d, (tx + 37, ty + 29 + dy))
        draw_arm(d, (tx - 18, ty + 13), (tx - 7, ty + 29), (tx + 11, ty + 35 + dy), front=True)
        draw_hand(d, (tx + 11, ty + 35 + dy))
        frames.append(add_outline(img))
    return frames


ACTIONS = [
    ("greet", "Приветствие рукой", _wave_action),
    ("thumbs_up", "Большой палец вверх", _thumbs_up_action),
    ("drink_tea", "Пьёт чай из кружки", _drink_tea_action),
    ("hold_phone", "Держит телефон", _hold_phone_action),
    ("look_at_user", "Смотрит на пользователя", _look_at_user_action),
    ("question", "Вопросительный жест", _question_action),
    ("cover_face", "Закрывает лицо руками", _cover_face_action),
    ("rejoice", "Радуется", _rejoice_action),
    ("shrug", "Разводит руками", _shrug_action),
    ("sit_with_phone", "Сидит с телефоном", _sit_with_phone_action),
]


# --- in-game Kent clips -------------------------------------------------------------------------


def drink_frames(kind: str) -> list[Image.Image]:
    """8-frame sip with a bottle of the given kind: raise → sip (neck to the lips) → lower."""
    full = bottle_img(kind, empty=False, neck_left=False)     # upright 20x44
    side = bottle_img(kind, empty=False, neck_left=True)      # 44x20, neck on the left
    frames = []
    # frame 0: lift the bottle, look at it
    def prop0(img, d):
        paste(img, full, 78, 56)

    arm_f0 = ((85, 75), (92, 86), (88, 96))
    arm_b = ((39, 77), (34, 89), (37, 100))
    frames.append(standing_frame(arm_front=arm_f0, arm_back=arm_b, expr="neutral", look=2,
                                 hand_front_kind="fist", prop=prop0))
    # frames 1..6: sip with the bottle at the mouth, neck towards the lips (bottle spans x 60..104)
    seq = [
        ("neutral", 0, 0), ("closed", 1, 0), ("closed", 2, 1), ("closed", 2, 0),
        ("closed", 2, 1), ("closed", 1, 0),
    ]
    for (expr, tilt, bob) in seq:
        def prop(img, d, tilt=tilt, bob=bob):
            paste(img, side, 60, 46 - tilt - bob)
        # forehead tilt = head moves up when drinking -> head_extra dy negative
        arm_f = ((85, 75 + bob), (95, 70 + bob - tilt), (96, 57 - tilt - bob))
        frames.append(standing_frame(bob=bob, arm_front=arm_f, arm_back=arm_b, expr=expr, look=0,
                                     head_extra=(0, -tilt - bob), prop=prop, hair=tilt))
    # frame 7: lower the bottle, satisfied
    def prop7(img, d):
        paste(img, full, 78, 62)

    arm_f7 = ((85, 75), (92, 88), (88, 99))
    frames.append(standing_frame(arm_front=arm_f7, arm_back=arm_b, expr="happy", look=1,
                                 hand_front_kind="fist", prop=prop7))
    return frames


def angry_frames() -> list[Image.Image]:
    anger = make_anger()
    frames = []
    for f in range(4):
        dx = [0, 1, 0, -1][f]
        bob = 1 if f % 2 else 0
        arm_f = ((85 + dx, 75 + bob), (96 + dx, 80 + bob), (96 + dx, 70 + bob))
        arm_b = ((39 + dx, 77 + bob), (28 + dx, 82 + bob), (27 + dx, 72 + bob))

        def overlay(img, d, f=f, dx=dx):
            paste(img, anger, 88 + dx - (8 if f % 2 else 0), 8 + (2 if f % 2 else 0) + (2 if f == 2 else 0))
            for (sx, sy, r) in [(34 - dx, 34, 3.2), (28 - dx, 44, 2.4), (40 - dx, 26, 2.2)]:
                E(d, sx, sy, r, r, STEAM)

        frames.append(standing_frame(lean=dx, bob=bob, arm_front=arm_f, arm_back=arm_b,
                                     expr="angry", look=1, prop=None, overlay=overlay, hair=dx))
    return frames


def happy_frames() -> list[Image.Image]:
    frames = []
    for i in range(4):
        bob = [0, -2, -2, -1][i]
        up = [0, 3, 5, 3][i]
        arm_f = ((85, 75 + bob), (100, 71 + bob), (109, 42 + bob - up))
        arm_b = ((39, 77 + bob), (24, 71 + bob), (15, 42 + bob - up))
        frames.append(standing_frame(bob=bob, arm_front=arm_f, arm_back=arm_b, expr="joy" if i % 2 == 0 else "happy",
                                     look=1, hand_front_kind="open", hand_back_kind="open", hair=-up))
    return frames


def begging_frames() -> list[Image.Image]:
    frames = []
    for f in range(4):
        dx = [0, 1, 0, -1][f]
        bob = 1
        wiggle = (f % 2) + (1 if f == 2 else 0)
        arm_f = ((85 + dx, 75 + bob), (96 + dx, 80 + bob), (92 + dx, 72 + bob - wiggle))
        arm_b = ((39 + dx, 77 + bob), (58 + dx, 86 + bob), (86 + dx, 74 + bob - wiggle))
        frames.append(standing_frame(lean=dx, bob=bob, arm_front=arm_f, arm_back=arm_b,
                                     expr="pleading" if f % 2 == 0 else "sad", look=2,
                                     hand_front_kind="palm_up", hand_back_kind="palm_up",
                                     head_extra=(0, 1), hair=dx + (1 if f == 2 else 0)))
    return frames


def interacting_frames() -> list[Image.Image]:
    """4 frames: talking gesture (palm up, small head nods)."""
    frames = []
    for f in range(4):
        bob = 0 if f % 2 else 1
        arm_f = ((85, 75 + bob), (97, 80 + bob), (97, 72 + bob - [0, 2, 1, -1][f]))
        arm_b = ((39, 77 + bob), (34, 89 + bob), (37, 100 + bob))
        frames.append(standing_frame(bob=bob, arm_front=arm_f, arm_back=arm_b,
                                     expr="happy" if f == 3 else ("neutral" if f % 2 == 0 else "smile_closed"),
                                     look=2, hand_front_kind="palm_up", hair=[0, 1, 0, -1][f]))
    return frames


def turn_frames() -> list[Image.Image]:
    """2 frames: a little side-step used for quick turns."""
    img0 = standing_frame(lean=1, expr="neutral", look=2, bob=1)
    img1 = standing_frame(lean=-1, expr="neutral", look=0, bob=0, hair=1)
    return [img0, img1]


def tray_icon() -> Image.Image:
    """32x32 tray icon built from the companion head."""
    img = canvas()
    d = ImageDraw.Draw(img)
    draw_head(d, 64, 68, expr="happy", hair=0, look=0)
    img = add_outline(img)
    crop = img.crop((38, 30, 90, 82)).resize((32, 32), Image.Resampling.NEAREST)
    return crop


def build_kent_game_sheets() -> dict[str, tuple[Image.Image, float]]:
    """In-game horizontal sprite sheets (128x128 frames) for the built-in Kent pack."""
    def strip(frames):
        out = Image.new("RGBA", (W * len(frames), H), (0, 0, 0, 0))
        for i, f in enumerate(frames):
            out.alpha_composite(f, (i * W, 0))
        return out

    idle = frames_idle()
    walk = frames_walk()
    sit = frames_sitting()
    sleep = frames_sleep()
    working = frames_working()
    sheets: dict[str, tuple[Image.Image, float]] = {
        "idle": (strip(idle), 4.0),
        "walk": (strip(walk), 10.0),
        "turn": (strip(turn_frames()), 8.0),
        "sit": (strip(sit), 2.5),
        "sleeping": (strip(sleep), 2.2),
        "lying": (strip(frames_lying_open()), 1.6),
        "angry": (strip(angry_frames()), 7.0),
        "happy": (strip(happy_frames()), 6.0),
        "begging": (strip(begging_frames()), 4.5),
        "working": (strip(working), 3.6),
        "interacting": (strip(interacting_frames()), 5.0),
    }
    beer = drink_frames("beer")
    sheets["drink"] = (strip(beer), 4.0)
    for kind in ("beer", "vodka", "cola", "water"):
        sheets[f"drink_{kind}"] = (strip(drink_frames(kind)), 4.0)
    return sheets
