"""Procedural 128×128 pixel-art companion («Кент-алкаш») — side-view edition.

The look follows the approved reference photo and the single side-profile frame
(`docs/art/kent_side_profile.png`): ash-brown messy hair with a long fringe, a calm downcast
eye, straight nose, light wispy moustache, sparse jaw/chin stubble, a chunky black ribbed
turtleneck, dark trousers and dark sneakers with pale soles. All frames share the same
128×128 RGBA frame, transparent background and anchor (feet at bottom-centre, x=64, y=124).

The module produces:
  * the standalone asset pack (see gen_companion.py): idle / walk / run / sitting / working /
    sleep / 10 emotions / 10 actions, objects and effects, atlases, previews, animations.json;
  * the in-game Kent sheets (16 clips) consumed by desktop-kents-characters.

Objects/effects and speech-bubble icons are reused from `kent_legacy_art.py`.
"""

from __future__ import annotations

import math

from PIL import Image, ImageDraw, ImageFilter

import kent_legacy_art as legacy
import pixel_art as pa
from kent_legacy_art import (
    make_anger,
    make_cup,
    make_exclamation,
    make_heart,
    make_laptop,
    make_laptop_small,
    make_music,
    make_question,
    make_sleep_zzz,
    make_smartphone,
    make_speech_bubble,
)

W = H = 128
S = 4
BASE_DX = 4.0

# ---------- palette (from approved side sprite) ----------
OUT = (17, 14, 20, 255)
HAIR_DD = (36, 31, 29, 255)
HAIR_D = (58, 50, 44, 255)
HAIR = (86, 75, 66, 255)
HAIR_L = (113, 100, 88, 255)
HAIR_HI = (144, 131, 118, 255)
HAIR_ASH = (171, 160, 147, 255)

SKIN = (240, 199, 163, 255)
SKIN_L = (247, 213, 182, 255)
SKIN_SH = (213, 163, 128, 255)
SKIN_SH2 = (180, 129, 99, 255)
NOSE_SH = (203, 138, 112, 255)
EAR_IN = (154, 99, 82, 255)
BLUSH = (230, 164, 138, 255)
LIP = (190, 126, 112, 255)
LIP_L = (215, 150, 134, 255)
LIP_D = (134, 84, 76, 255)
MOUTH_D = (84, 50, 47, 255)
TONGUE = (206, 110, 104, 255)
TEETH = (247, 242, 232, 255)
STUB_L = (193, 156, 128, 255)
STUB = (173, 136, 109, 255)
STUB_D = (136, 107, 86, 255)
MUST_L = (177, 140, 111, 255)
MUST_D = (135, 105, 83, 255)
BROW = (55, 42, 36, 255)
EYE_D = (39, 29, 28, 255)
EYE_IRIS = (92, 64, 47, 255)
EYE_W = (250, 244, 232, 255)

SW_DD = (15, 16, 22, 255)
SW_D = (22, 24, 32, 255)
SW = (33, 35, 45, 255)
SW_L = (48, 51, 65, 255)
SW_HI = (66, 70, 85, 255)
SW_RIB = (85, 89, 107, 255)

PT_DD = (14, 16, 24, 255)
PT_D = (23, 25, 37, 255)
PT = (40, 44, 58, 255)
PT_L = (59, 65, 87, 255)
PT_HI = (80, 86, 111, 255)

SH_DD = (19, 20, 28, 255)
SH_D = (30, 32, 43, 255)
SH = (52, 56, 71, 255)
SH_HI = (88, 94, 113, 255)
LACE = (214, 217, 227, 255)
LACE_D = (126, 132, 150, 255)
SOLE_SH = (163, 167, 184, 255)
SOLE = (229, 231, 240, 255)
SOLE_HI = (251, 251, 253, 255)
SOLE_FAR = (118, 125, 145, 255)
SOLE_FAR_D = (98, 105, 125, 255)
SOLE_FAR_HI = (154, 160, 177, 255)

# effects/object palette (from old generator)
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
STAR = (252, 224, 92, 255)

# ---------- globals / primitives ----------
hi = None
d = None
TX = 0.0
TY = 0.0

def _sx(x): return (x + TX + BASE_DX) * S
def _sy(y): return (y + TY) * S

def E(cx, cy, rx, ry, fill):
    d.ellipse([_sx(cx - rx), _sy(cy - ry), _sx(cx + rx), _sy(cy + ry)], fill=fill)

def P(pts, fill):
    d.polygon([(_sx(x), _sy(y)) for x, y in pts], fill=fill)

def RR(x0, y0, x1, y1, r, fill):
    d.rounded_rectangle([_sx(x0), _sy(y0), _sx(x1), _sy(y1)], radius=r * S, fill=fill)

def LN(pts, w, fill):
    pp = [(_sx(x), _sy(y)) for x, y in pts]
    width = max(1, round(w * S))
    d.line(pp, fill=fill, width=width, joint="curve")
    r = w * S / 2.0
    for x, y in pp:
        d.ellipse([x - r, y - r, x + r, y + r], fill=fill)

def PX(x, y, w, h, fill):
    """Logical-pixel aligned rectangle (for crisp 1x-style features)."""
    x0 = round((x + TX + BASE_DX) * S)
    y0 = round((y + TY) * S)
    d.rectangle([x0, y0, x0 + round(w * S) - 1, y0 + round(h * S) - 1], fill=fill)

def cells(pts, fill):
    for x, y in pts:
        PX(x, y, 1, 1, fill)

def dots(pts, fill):
    for x, y in pts:
        PX(x, y, 1, 1, fill)

def C(px, py, c1x, c1y, c2x, c2y, ex, ey, n=30):
    out = []
    for i in range(n + 1):
        t = i / n
        a, b, c, e = (1 - t) ** 3, 3 * (1 - t) ** 2 * t, 3 * (1 - t) * t * t, t ** 3
        out.append((a * px + b * c1x + c * c2x + e * ex, a * py + b * c1y + c * c2y + e * ey))
    return out

def prof(n, vals):
    out, m = [], len(vals) - 1
    for i in range(n + 1):
        f = i * m / n
        k = min(int(f), m - 1)
        t = f - k
        out.append(vals[k] * (1 - t) + vals[k + 1] * t)
    return out

def ribbon(center_pts, halfwidths, fill, tip=0.0):
    left, right = [], []
    n = len(center_pts)
    hw = prof(n, halfwidths)
    for i, (x, y) in enumerate(center_pts):
        if i == 0:
            dx, dy = center_pts[1][0] - x, center_pts[1][1] - y
        elif i == n - 1:
            dx, dy = x - center_pts[i - 1][0], y - center_pts[i - 1][1]
        else:
            dx, dy = center_pts[i + 1][0] - center_pts[i - 1][0], center_pts[i + 1][1] - center_pts[i - 1][1]
        ln = math.hypot(dx, dy) or 1.0
        nx, ny = -dy / ln, dx / ln
        w = hw[i]
        left.append((x + nx * w, y + ny * w))
        right.append((x - nx * w, y - ny * w))
    if tip > 0:
        x0, y0 = center_pts[-2]
        x1, y1 = center_pts[-1]
        dx, dy = x1 - x0, y1 - y0
        ln = math.hypot(dx, dy) or 1.0
        P(left + [(x1 + dx / ln * tip, y1 + dy / ln * tip)] + right[::-1], fill)
    else:
        P(left + right[::-1], fill)

def lock(bez, halfwidths, fill, tip=0.0):
    ribbon(bez, halfwidths, fill, tip=tip)

def pixelate(image, scale=S):
    src = image.load()
    out = Image.new("RGBA", (image.width // scale, image.height // scale), (0, 0, 0, 0))
    op = out.load()
    need = (scale * scale) // 2 + 1
    for y in range(out.height):
        for x in range(out.width):
            counts = {}
            for j in range(scale):
                row = y * scale + j
                for i in range(scale):
                    c = src[x * scale + i, row]
                    if c[3]:
                        counts[c] = counts.get(c, 0) + 1
            if counts and sum(counts.values()) >= need:
                op[x, y] = max(counts.items(), key=lambda kv: kv[1])[0]
    return out

def outline(im, color=OUT):
    a = im.getchannel("A").point(lambda v: 255 if v >= 128 else 0)
    grown = a.filter(ImageFilter.MaxFilter(3))
    base = Image.new("RGBA", im.size, color)
    base.putalpha(grown)
    base.alpha_composite(im)
    px = base.load()
    for y in range(H):
        for x in range(W):
            if px[x, y][3] == 0:
                px[x, y] = (0, 0, 0, 0)
    return base

# ============================================================
#  HEAD
# ============================================================
def draw_hair_back():
    E(57, 27, 26, 17, HAIR_D)
    E(42, 34, 12, 15, HAIR_D)
    E(44, 46, 11, 10, HAIR_D)
    E(72, 23, 12, 10, HAIR_D)
    E(57, 18, 20, 10, HAIR_D)
    # nape tuft
    lock(C(49, 51, 46, 55, 43, 58, 39, 59.5), [2.2, 3.0, 2.8, 2.0, 1.2], HAIR_D, tip=1.4)
    # nape lock
    lock(C(56, 45, 55, 51, 51, 56, 45, 58), [4.0, 4.8, 4.4, 3.4, 2.0], HAIR_D, tip=1.6)
    lock(C(55, 44, 54, 49, 51, 53, 47, 55), [1.0, 1.4, 1.2, 0.8, 0.45], HAIR)
    # lower back wave
    lock(C(52, 39, 50, 47, 45, 52, 35, 54), [5.6, 7.0, 6.6, 5.2, 3.4, 1.9], HAIR_D, tip=1.6)
    lock(C(51, 38, 49, 45, 44, 50, 38, 52), [1.3, 1.7, 1.5, 1.1, 0.6], HAIR_L)
    # mid back wave
    lock(C(52, 31, 49, 39, 43, 44, 32, 43), [5.6, 7.0, 6.4, 5.2, 3.6, 1.9], HAIR_D, tip=1.4)
    lock(C(51, 29, 48, 36, 43, 41, 37, 42), [1.3, 1.7, 1.5, 1.1, 0.6], HAIR)
    # upper back wave
    lock(C(50, 22, 47, 29, 40, 33, 31, 32), [5.2, 6.6, 6.0, 4.8, 3.4, 1.9], HAIR_D, tip=1.4)
    lock(C(50, 20.4, 46, 26.6, 40.5, 30.6, 34, 31.2), [1.3, 1.7, 1.5, 1.1, 0.6], HAIR_L)
    # dark grooves
    lock(C(48.6, 24.6, 44, 30.6, 38.2, 34.0, 32.4, 34.6), [0.45, 0.7, 0.65, 0.5, 0.3], HAIR_DD)
    lock(C(49.6, 34.0, 45.2, 40.2, 39.2, 44.6, 33.6, 45.2), [0.45, 0.7, 0.65, 0.5, 0.3], HAIR_DD)
    lock(C(49.8, 42.4, 46, 48.2, 40.8, 52.6, 35.6, 54.0), [0.4, 0.65, 0.6, 0.45, 0.28], HAIR_DD)
    # tiny back flicks
    lock(C(32, 21.5, 30, 19.5, 28, 20.2, 26, 22.5), [1.7, 2.0, 1.6, 1.0, 0.5], HAIR_D, tip=0.8)
    lock(C(32, 47, 29.5, 49.5, 28, 52, 25.5, 54), [1.7, 2.0, 1.5, 0.9, 0.45], HAIR_D, tip=0.8)
    # top-left tuft
    lock(C(57, 14.5, 51, 9, 43, 9.8, 36, 16.5), [4.4, 5.0, 4.6, 3.6, 2.5, 1.5], HAIR, tip=1.8)
    lock(C(56, 12.8, 50.4, 8.4, 44.2, 8.8, 39.4, 13.6), [1.2, 1.6, 1.4, 1.1, 0.75, 0.4], HAIR_L)
    lock(C(52.6, 10.2, 49.4, 8.0, 46.2, 8.2, 43.4, 10.4), [0.5, 0.85, 0.7, 0.5, 0.3], HAIR_HI)
    # centre cowlick
    lock(C(61, 11, 63, 7.2, 68, 6.0, 72, 9.2), [2.6, 3.0, 2.5, 1.6, 0.8], HAIR, tip=0.8)
    lock(C(62.6, 8.8, 64.4, 6.6, 67.6, 5.8, 70.2, 7.6), [0.6, 0.9, 0.75, 0.5, 0.3], HAIR_L)
    # extra flicks
    lock(C(50, 10.5, 47.5, 7.2, 44, 6.6, 41, 8.8), [1.7, 2.1, 1.8, 1.2, 0.6], HAIR, tip=1.0)
    lock(C(48.8, 9.2, 46.8, 7.0, 44.4, 7.0, 42.4, 8.2), [0.45, 0.75, 0.65, 0.4], HAIR_L)
    lock(C(74, 9.8, 77, 6.4, 81.5, 6.0, 85.5, 9.2), [1.8, 2.2, 1.8, 1.2, 0.6], HAIR, tip=1.0)
    lock(C(76.2, 8.8, 78.6, 6.8, 81.0, 6.8, 83.2, 8.4), [0.45, 0.75, 0.65, 0.4], HAIR_L)
    lock(C(81, 12.5, 85, 10.0, 89, 10.8, 91.5, 14.0), [1.6, 1.9, 1.6, 1.1, 0.55], HAIR, tip=0.8)

    # free wisps
    for pts, col in [
        ([(57, 11), (54, 6), (50, 5)], HAIR_D),
        ([(69, 6), (72, 3), (76, 3)], HAIR),
        ([(79, 11), (82, 8), (86, 8)], HAIR_D),
        ([(32, 22), (29, 19), (25, 20)], HAIR_D),
        ([(29, 48), (26, 52), (25, 56)], HAIR),
        ([(41, 59), (39, 63), (42, 65)], HAIR_D),
    ]:
        LN(pts, 0.55, col)

def draw_face_base():
    face_pts = [
        (64, 26), (75, 22.5), (83, 23), (88, 26.5), (90.2, 30), (90.6, 33),
        (89.8, 35.2), (88.4, 37.2), (88.2, 39.2), (89.4, 41.0), (91.4, 43.0),
        (93.8, 44.8), (95.8, 45.8), (96.4, 46.8), (95.2, 47.8), (92.8, 47.6),
        (92.0, 48.6), (92.2, 49.6), (93.6, 50.2), (94.2, 51.0), (91.8, 51.9),
        (93.6, 52.8), (93.2, 53.9), (91.0, 54.9), (91.4, 56.8), (91.0, 58.6),
        (89.2, 59.7), (85.5, 59.8), (80, 58.8), (74, 56.4), (69, 53.2),
        (65, 49.2), (62, 44), (61, 38), (62, 32), (65, 28.5),
    ]
    P(face_pts, SKIN)
    # forehead shadow
    P([(65, 26.2), (85, 24.5), (90, 29.5), (88.6, 32.0), (84, 31.0), (79, 31.4),
       (74, 30.2), (69, 31.4), (65, 30.2)], SKIN_SH)
    # jaw shading
    P([(65.3, 48.0), (68.2, 51.4), (72, 54.2), (76.5, 56.4), (81.5, 58.2),
       (86, 59.2), (89.4, 58.5), (88.4, 59.8), (85.5, 60.1), (80, 59.0),
       (73.8, 56.5), (68.8, 53.2), (64.8, 49.4)], SKIN_SH)
    E(64.8, 48.2, 4.0, 5.2, SKIN_SH)
    # nose bridge light + underside
    ribbon(C(88.6, 39.8, 89.6, 41.6, 91.8, 43.8, 95.0, 45.5, 12), [0.8, 1.25, 1.25, 1.0, 0.7], SKIN_L)
    P([(89.2, 41.4), (89.0, 44.2), (90.4, 46.4), (92.4, 47.8), (95.0, 47.9),
       (96.4, 47.0), (94.8, 48.0), (92.4, 47.8), (90.2, 46.6)], NOSE_SH)
    E(94.8, 45.9, 1.2, 1.05, SKIN_L)
    # philtrum / lips
    P([(90.8, 48.0), (92.0, 48.2), (91.4, 49.8)], SKIN_SH)
    P([(89.4, 50.7), (92.2, 50.2), (93.5, 51.0), (92.2, 51.8), (89.8, 51.6)], LIP)
    P([(89.8, 52.6), (91.9, 52.1), (93.0, 52.9), (92.1, 53.9), (89.6, 54.1)], LIP_L)
    P([(89.6, 54.4), (91.8, 53.9), (90.2, 55.1)], SKIN_SH)
    # ear
    E(56.2, 44.4, 4.4, 6.1, SKIN_SH)
    E(56.5, 44.2, 3.1, 4.6, SKIN)
    E(56.9, 44.9, 1.6, 2.4, EAR_IN)
    # ear inner strokes
    LN([(53.8, 39.8), (52.4, 43.0), (52.8, 46.6), (54.2, 49.2)], 0.6, SKIN_L)
    LN([(55.6, 40.2), (58.0, 42.4), (58.6, 45.2), (56.8, 48.0), (55.2, 49.0)], 0.6, SKIN_SH2)
    LN([(56.2, 43.0), (57.2, 44.8), (56.8, 46.6)], 0.55, EAR_IN)
    dots([(53, 48), (54, 48)], SKIN_SH)

# ----- facial feature helpers -----
def brow_cells(kind="calm"):
    if kind == "calm":
        c = [(x, 35) for x in range(78, 85)] + [(x, 36) for x in range(76, 87)] + [(75, 37), (87, 37)]
    elif kind == "up":
        c = [(x, 34) for x in range(78, 85)] + [(x, 35) for x in range(76, 87)] + [(75, 36), (87, 36)]
    elif kind == "angry":
        c = [(x, 34) for x in range(76, 81)] + [(x, 35) for x in range(78, 84)] + \
            [(x, 36) for x in range(81, 88)] + [(86, 37), (87, 37)]
    elif kind == "sad":
        c = [(x, 34) for x in range(82, 87)] + [(x, 35) for x in range(79, 85)] + \
            [(x, 36) for x in range(76, 81)] + [(75, 37)]
    elif kind == "worry":
        c = [(x, 35) for x in range(81, 87)] + [(x, 36) for x in range(77, 83)] + [(76, 37), (75, 37)]
    elif kind == "one_up":
        c = [(x, 34) for x in range(81, 87)] + [(x, 35) for x in range(78, 83)] + \
            [(x, 36) for x in range(76, 81)] + [(86, 35), (87, 36)]
    else:
        c = [(x, 35) for x in range(78, 85)] + [(x, 36) for x in range(76, 87)]
    return c

def eye_cells(kind="open", look=0, dy=0):
    """Return (lash, white, iris, pupil, glint) cell lists anchored to face."""
    oy = dy
    if kind == "open":
        lash = [(x, 39 + oy) for x in range(81, 88)] + [(80, 40 + oy), (88, 40 + oy)]
        white = [(81, 40 + oy), (87, 40 + oy), (81, 41 + oy), (87, 41 + oy)]
        iris = [(82, 40 + oy), (83, 40 + oy), (86, 40 + oy), (82, 41 + oy), (86, 41 + oy),
                (83, 42 + oy), (86, 42 + oy)]
        pupil = [(84, 40 + oy), (85, 40 + oy), (84, 41 + oy), (85, 41 + oy), (84, 42 + oy), (85, 42 + oy)]
        glint = [(83, 41 + oy)]
        if look:
            lash = [(x + look, y) for x, y in lash]
            white = [(x + look, y) for x, y in white]
            iris = [(x + look, y) for x, y in iris]
            pupil = [(x + look, y) for x, y in pupil]
            glint = [(x + look, y) for x, y in glint]
        return lash, white, iris, pupil, glint
    if kind == "wide":
        lash = [(x, 38) for x in range(81, 88)] + [(80, 39), (88, 39), (80, 40), (88, 40)]
        white = [(x, 39) for x in range(81, 88)] + [(81, 40), (87, 40), (81, 41), (87, 41),
                                                      (81, 42), (87, 42)] + [(x, 42) for x in range(82, 87)]
        iris = [(84, 39), (85, 39)] + [(83, 40), (84, 40), (85, 40), (86, 40)] + \
               [(83, 41), (86, 41), (83, 42), (86, 42)]
        pupil = [(84, 40), (85, 40), (84, 41), (85, 41), (84, 42), (85, 42)]
        glint = [(83, 40)]
        return lash, white, iris, pupil, glint
    if kind == "half":
        lash = [(x, 40) for x in range(81, 88)] + [(80, 41), (88, 41)]
        white = [(81, 41), (87, 41), (81, 42), (87, 42)]
        iris = [(82, 41), (83, 41), (86, 41), (82, 42), (86, 42), (83, 43), (86, 43)]
        pupil = [(84, 41), (85, 41), (84, 42), (85, 42), (84, 43), (85, 43)]
        glint = [(83, 42)]
        return lash, white, iris, pupil, glint
    if kind == "squint":  # annoyed/angry
        lash = [(x, 40) for x in range(82, 88)] + [(80, 39), (81, 39), (88, 40)]
        white = [(82, 41), (87, 41), (86, 42)]
        iris = [(83, 41), (84, 41), (85, 41), (86, 41), (83, 42), (84, 42), (85, 42), (86, 42)]
        pupil = [(84, 41), (85, 41), (84, 42), (85, 42)]
        glint = [(83, 42)]
        return lash, white, iris, pupil, glint
    if kind == "closed":
        lash = [(80, 41), (81, 42), (82, 42), (83, 42), (84, 42), (85, 42), (86, 42), (87, 42), (88, 41)]
        return lash, [], [], [], []
    if kind == "closed_up":  # happy closed arc
        lash = [(79, 42), (80, 41), (81, 40), (82, 39), (83, 39), (84, 39), (85, 40), (86, 41), (87, 42)]
        return lash, [], [], [], []
    if kind == "closed_soft":  # gentle down arc
        lash = [(80, 40), (81, 41), (82, 41), (83, 42), (84, 42), (85, 42), (86, 41), (87, 41), (88, 40)]
        return lash, [], [], [], []
    # default open
    return eye_cells("open", look, dy)

def draw_eye(kind="open", look=0, dy=0):
    lash, white, iris, pupil, glint = eye_cells(kind, look, dy)
    cells(white, EYE_W)
    cells(iris, EYE_IRIS)
    cells(pupil, EYE_D)
    cells(lash, EYE_D)
    cells(glint, SKIN_L)

def draw_heart_eye(cx=84, cy=41):
    # small heart in eye socket
    cells([(cx - 2, cy - 1), (cx - 1, cy - 1), (cx + 1, cy - 1), (cx + 2, cy - 1),
           (cx - 3, cy), (cx - 2, cy), (cx - 1, cy), (cx, cy), (cx + 1, cy), (cx + 2, cy), (cx + 3, cy),
           (cx - 2, cy + 1), (cx - 1, cy + 1), (cx, cy + 1), (cx + 1, cy + 1), (cx + 2, cy + 1),
           (cx - 1, cy + 2), (cx, cy + 2), (cx + 1, cy + 2), (cx, cy + 3)], HEART)
    cells([(cx - 2, cy - 1)], HEART_HI)

def draw_face_features(expr="neutral", look=0, blush=False, sweat=False):
    # always-present details: nostril, nose crease, mustache, stubble
    # brow / eye per expression
    brow, eye, mouth, extra_blush = "calm", "open", "line", False
    if expr == "neutral":
        pass
    elif expr == "closed" or expr == "sleep":
        eye, mouth = "closed", "line"
    elif expr == "blink":
        eye = "closed"
    elif expr in ("happy", "smile"):
        eye, mouth, extra_blush = "closed_soft", "smile", True
    elif expr == "smile_closed":
        eye, mouth, extra_blush = "closed_soft", "smile", True
    elif expr == "joy":
        eye, mouth, brow, extra_blush = "closed_up", "grin", "up", True
    elif expr == "angry":
        eye, brow, mouth = "squint", "angry", "shout"
    elif expr == "annoyed":
        eye, brow, mouth = "half", "angry", "frown"
    elif expr == "sad":
        eye, brow, mouth = "open", "sad", "frown"
        eye = "open"
    elif expr == "pleading":
        eye, brow, mouth = "wide", "sad", "tiny"
        eye = "wide"
    elif expr == "surprised":
        eye, brow, mouth = "wide", "up", "o"
    elif expr == "shy":
        eye, brow, mouth, extra_blush = "open", "worry", "smile", True
    elif expr == "sleepy":
        eye, brow, mouth = "half", "calm", "tiny"
    elif expr == "thoughtful":
        eye, brow, mouth = "open", "one_up", "wavy"
    elif expr == "in_love":
        eye, brow, mouth, extra_blush = "heart", "up", "smile", True
    elif expr == "drunk":
        eye, brow, mouth = "half", "calm", "smile"
    elif expr == "yell":
        eye, brow, mouth = "squint", "angry", "shout"
    elif expr == "look_up":
        eye, brow, mouth = "open", "up", "line"
        look = 0
    # brows
    cells(brow_cells(brow), BROW)
    # eyes
    if eye == "heart":
        draw_heart_eye(84 + look, 41)
    else:
        draw_eye(eye, look)
    # under-eye / lower lid subtle
    if eye in ("open", "wide", "half", "squint"):
        cells([(83, 43), (84, 43), (85, 43), (86, 43)], SKIN_SH)
    # nose detail
    cells([(90, 47), (91, 47), (91, 48)], EAR_IN)
    LN([(88.4, 44.2), (88.8, 45.8), (89.7, 47.2)], 0.5, SKIN_SH2)
    cells([(94, 46), (95, 46)], SKIN_L)
    cells([(93, 47), (94, 47)], NOSE_SH)
    # ===== light wispy moustache =====
    cells([(84, 49), (86, 49), (89, 49), (92, 49), (94, 49)], MUST_L)
    main = [(84, MUST_L), (85, MUST_D), (86, MUST_L), (87, MUST_D), (88, MUST_D), (89, MUST_L),
            (90, MUST_D), (91, MUST_L), (92, MUST_D), (93, MUST_L), (94, MUST_D), (95, MUST_L)]
    for x, c in main:
        cells([(x, 50)], c)
    cells([(82, 51), (83, 51), (83, 52), (84, 52), (85, 51)], MUST_D)
    cells([(81, 50), (82, 50), (84, 49)], MUST_L)
    cells([(86, 51), (87, 51), (90, 51), (93, 51)], MUST_L)
    cells([(82, 52)], MUST_L)
    # stubble along jaw and chin
    dots([(70, 53), (73, 55), (76, 56), (79, 58), (82, 58), (85, 59), (88, 60), (90, 58),
          (80, 59), (86, 59)], STUB_L)
    dots([(74, 56), (78, 57), (83, 59), (86, 60), (89, 59), (72, 54), (87, 57)], STUB)
    dots([(85, 60), (88, 61), (90, 59)], STUB_D)
    dots([(88, 55), (88, 56), (89, 55)], STUB)
    dots([(87, 55), (89, 56)], STUB_L)
    dots([(67, 52), (69, 54), (71, 54), (72, 56), (75, 57), (77, 58), (80, 58), (81, 59),
          (84, 60), (87, 60), (89, 61), (90, 58)], STUB_L)
    dots([(68, 53), (74, 57), (76, 58), (80, 60), (82, 60), (84, 59), (86, 61), (88, 60),
          (90, 60), (73, 54)], STUB)
    dots([(83, 60), (86, 61), (88, 61), (90, 59), (87, 59)], STUB_D)

    # ===== mouth overlays =====
    if mouth == "line":
        cells([(85, 52), (86, 52), (87, 52), (88, 52), (89, 52), (90, 52), (91, 52), (92, 52), (93, 52)], MOUTH_D)
        cells([(88, 53), (89, 53), (91, 53), (92, 53), (93, 53)], LIP_L)
        cells([(89, 54), (90, 54), (91, 54)], LIP)
        cells([(84, 51), (84, 52), (85, 53)], LIP_D)
    elif mouth == "tiny":
        cells([(87, 52), (88, 52), (89, 52), (90, 52), (91, 52)], MOUTH_D)
        cells([(88, 53), (89, 53), (90, 53)], LIP_L)
    elif mouth == "smile":
        cells([(84, 51), (85, 52), (86, 52), (87, 52), (88, 52), (89, 52), (90, 52), (91, 52),
               (92, 52), (93, 51)], MOUTH_D)
        cells([(85, 53), (86, 53), (87, 53), (88, 53), (89, 53), (90, 53), (91, 53), (92, 53),
               (93, 53), (94, 52)], LIP_L)
    elif mouth == "wavy":
        cells([(84, 52), (85, 52), (86, 51), (87, 51), (88, 52), (89, 52), (90, 51), (91, 51),
               (92, 52), (93, 52)], MOUTH_D)
    elif mouth == "frown":
        cells([(84, 53), (85, 52), (86, 52), (87, 52), (88, 53), (89, 53), (90, 52), (91, 52),
               (92, 52), (93, 53)], MOUTH_D)
        cells([(86, 53), (87, 53), (88, 54)], LIP_L)
    elif mouth == "o":
        E(89, 52.6, 2.7, 2.4, MOUTH_D)
        E(89, 53.6, 1.6, 1.1, TONGUE)
    elif mouth in ("grin", "shout"):
        if mouth == "grin":
            P([(84, 51), (92, 50.6), (94, 51.2), (93, 54.4), (89, 55.8), (85, 54.6), (83.2, 52.4)], MOUTH_D)
            P([(85, 51.4), (92.2, 51.0), (93.2, 52.2), (91, 53.0), (86.2, 53.0), (84.2, 52.3)], TEETH)
            P([(86.2, 54.0), (91.2, 54.2), (89.4, 55.2)], TONGUE)
            LN([(84, 51.4), (84.0, 52.6)], 0.8, LIP_D)
        else:
            P([(84, 50.4), (93, 49.8), (95, 51.0), (94, 54.4), (90, 56.6), (85.4, 55.2), (83.4, 52.6)], MOUTH_D)
            P([(85, 50.9), (92.8, 50.3), (93.8, 51.6), (91, 52.7), (86.2, 52.7), (84.2, 52.3)], TEETH)
            P([(86.2, 54.4), (92.0, 54.6), (89.6, 56.0)], TONGUE)
    if extra_blush or blush:
        E(79.2, 46.8, 2.5, 1.25, BLUSH)
        if expr == "shy":
            LN([(76.4, 45.6), (77.6, 47.2), (76.4, 48.6)], 0.55, LIP)
            LN([(78.2, 45.8), (79.4, 47.4), (78.2, 48.8)], 0.55, LIP)

def draw_hair_front(sway=0.0):
    s = sway
    P([(40, 27), (42, 19), (49, 13), (58, 9), (68, 8.5), (78, 11.5), (86, 17.5),
       (90, 25), (88, 29.5), (84, 27), (79, 24), (73, 23.5), (67, 25.5),
       (63, 31), (58, 35), (52, 34.5), (45, 34)], HAIR_D)
    lock(C(55, 22, 62.5, 16, 73.5, 15.5, 84, 21), [5.0, 6.3, 6.4, 5.5, 4.4, 3.0, 1.5], HAIR, tip=2.0)
    lock(C(56, 16.5, 63, 11.5, 74, 10.6, 85, 17.0), [4.6, 5.6, 5.4, 4.6, 3.6, 2.4, 1.3], HAIR, tip=1.8)
    lock(C(56, 16.5, 52, 13.5, 47, 14, 42, 19.5), [3.4, 4.2, 4.0, 3.0, 1.8, 0.9], HAIR, tip=1.5)
    lock(C(59, 21.0, 55.5, 25.5, 50, 29.5, 43, 31), [3.0, 3.8, 3.6, 2.8, 1.8, 0.9], HAIR, tip=1.4)
    lock(C(58, 20.2, 54.6, 24.6, 49.6, 28.0, 44.4, 29.6), [0.6, 0.9, 0.85, 0.6, 0.35], HAIR_L)
    # fringe A (long outer sweep), B (middle), C (inner temple)
    lock(C(66, 21, 78, 20.5, 88, 26, 93.5 + s, 38.0), [4.2, 5.4, 5.8, 5.4, 4.4, 3.0, 1.7], HAIR, tip=2.2)
    lock(C(60, 23, 70, 23.4, 78, 26.8, 82.2 + s * 0.7, 32.2), [3.6, 4.8, 5.0, 4.1, 2.7, 1.4], HAIR_D, tip=1.7)
    lock(C(56.5, 26, 65, 28.6, 70.6, 32.2, 71.8 + s * 0.6, 36.8), [3.2, 4.2, 4.0, 3.0, 1.8, 0.95], HAIR_D, tip=1.5)
    # sideburn
    lock(C(60, 33, 64, 37, 65, 43, 62.5, 48.5), [2.7, 3.6, 3.5, 2.5, 1.4], HAIR_D, tip=1.3)
    # highlights
    lock(C(57.8, 14.4, 59.6, 12.2, 62.4, 10.4, 65.6, 10.2), [0.8, 1.35, 1.35, 1.0, 0.55], HAIR_L, tip=0.6)
    lock(C(72.4, 10.2, 74.6, 10.6, 78.2, 11.8, 80.0, 13.8), [0.75, 1.15, 1.05, 0.75, 0.4], HAIR_L, tip=0.6)
    lock(C(61.4, 11.0, 62.8, 10.5, 65.0, 10.1, 66.8, 10.2), [0.55, 0.75, 0.6, 0.4], HAIR_HI)
    lock(C(57.6, 19.6, 59.8, 17.2, 63.8, 15.4, 67.2, 15.2), [0.7, 1.2, 1.2, 0.85, 0.4], HAIR_L, tip=0.6)
    lock(C(75.8, 16.0, 77.4, 16.6, 79.8, 17.6, 81.8, 19.2), [0.65, 0.95, 0.8, 0.45], HAIR_L, tip=0.5)
    lock(C(55, 11.8, 50.4, 8.0, 45, 9.2, 40.6, 13.4), [0.7, 1.05, 0.95, 0.7, 0.4], HAIR_L, tip=0.5)
    lock(C(69, 19.8, 77, 19.2, 85.6, 23.8, 90.6 + s, 31.4), [0.85, 1.3, 1.5, 1.3, 1.0, 0.6, 0.35], HAIR_L)
    lock(C(78.6, 20.2, 83.6, 22.4, 87.6 + s * 0.5, 26.8, 90.0 + s, 30.6), [0.65, 0.95, 0.85, 0.6, 0.35], HAIR_HI)
    lock(C(61.8, 22.0, 66.8, 21.8, 72.0, 22.9, 75.6, 24.8), [0.65, 0.95, 1.0, 0.8, 0.45], HAIR, tip=0.6)
    lock(C(66, 22.4, 69.2, 22.8, 72.7, 23.9, 75.0, 25.2), [0.5, 0.65, 0.55, 0.35], HAIR_L)
    lock(C(57.8, 25.4, 64.2, 27.8, 69.2, 31.6, 70.8 + s * 0.5, 35.6), [0.6, 0.85, 0.8, 0.6, 0.35], HAIR)
    lock(C(61, 34.4, 64.0, 38.2, 64.4, 43.2, 63.2, 46.8), [0.55, 0.75, 0.7, 0.5, 0.3], HAIR)
    # grooves
    lock(C(58.6, 23.2, 64, 19.6, 71.6, 18.8, 79.0, 22.6), [0.35, 0.55, 0.55, 0.45, 0.3], HAIR_DD)
    lock(C(61.2, 22.6, 57.6, 27.2, 52.0, 31.4, 45.2, 33.0), [0.3, 0.5, 0.45, 0.35, 0.25], HAIR_DD)
    lock(C(63.4, 25.4, 70.6, 25.4, 77.4, 28.6, 81.0 + s * 0.6, 33.6), [0.3, 0.5, 0.5, 0.4, 0.3], HAIR_DD)
    lock(C(59.4, 30.2, 64.6, 31.8, 68.6, 35.2, 70.6 + s * 0.6, 38.4), [0.3, 0.5, 0.45, 0.35, 0.25], HAIR_DD)
    lock(C(77.4, 18.6, 83.6, 21.4, 88.0 + s * 0.5, 26.8, 91.2 + s, 34.0), [0.3, 0.5, 0.5, 0.4, 0.3], HAIR_DD)
    lock(C(62.2, 36.6, 63.2, 39.0, 64.0, 43.4, 63.4, 46.0), [0.3, 0.45, 0.4, 0.3, 0.25], HAIR_DD)
    # ash accents
    cells([(58, 12), (59, 12), (60, 11)], HAIR_ASH)
    cells([(86, 26), (87, 27)], HAIR_ASH)
    cells([(42, 38), (43, 39)], HAIR_HI)
    cells([(36, 51), (37, 52)], HAIR_L)
    cells([(46, 28), (47, 28)], HAIR_HI)
    cells([(67, 6), (68, 6)], HAIR_L)

# ============================================================
#  BODY
# ============================================================
def draw_legs_standing(dx=0, dy=0, near_ankle=(61.8, 114.2), far_ankle=(55.2, 113.8),
                       near_knee=(60.2, 104.4), far_knee=(59.6, 104.0),
                       near_hip=(57.2, 95.6), far_hip=(62.2, 95.6),
                       near_ox=3.0, near_oy=0.0, far_ox=-3.0, far_oy=0.0,
                       lift_near=0.0, lift_far=0.0, stride_near=0.0, stride_far=0.0):
    global TX, TY
    TX, TY = dx, dy
    # far leg
    LN([far_hip, far_knee, far_ankle], 11.0, PT_DD)
    LN([far_hip, far_knee, far_ankle], 9.2, PT_D)
    hx, hy = far_hip; kx, ky = far_knee; ax, ay = far_ankle
    LN([(hx - 2.0, hy + 0.8), (kx - 2.0, ky - 0.4), (ax - 3.4, ay - 1.2)], 3.8, PT)
    LN([(hx - 3.0, hy + 1.6), (kx - 3.0, ky - 0.4), (ax - 4.2, ay - 2.2)], 1.4, PT_L)
    shoe_shapes(far_ox, far_oy, (SH_DD, (24, 26, 36, 255), SH_D, SH, SOLE_FAR_D, SOLE_FAR, SOLE_FAR_HI), lace=LACE_D, seam=SH_DD, sheen=SH)
    # near leg
    LN([near_hip, near_knee, near_ankle], 13.0, PT_DD)
    LN([near_hip, near_knee, near_ankle], 11.0, PT)
    hx, hy = near_hip; kx, ky = near_knee; ax, ay = near_ankle
    LN([(hx + 2.8, hy + 0.6), (kx + 2.8, ky - 0.1), (ax + 2.8, ay - 0.8)], 4.1, PT_L)
    LN([(hx - 3.4, hy + 1.4), (kx - 3.8, ky), (ax - 3.6, ay - 1.2)], 2.8, PT_D)
    shoe_shapes(near_ox, near_oy, (SH_DD, SH_D, SH, SH_HI, SOLE_SH, SOLE, SOLE_HI), lace=LACE, seam=SH_D, sheen=SH_HI)
    TX, TY = 0.0, 0.0

def shoe_shapes(ox, oy, c, sc=1.0, lace=LACE, seam=SH_D, sheen=SH_HI):
    dd, dk, base, hi, sd, so, sh = c
    def q(pts): return [(ox + x * sc, oy + y * sc) for x, y in pts]
    P(q([(41.0, 122.0), (60.0, 122.0), (76.0, 121.6), (83.5, 121.2), (86.0, 122.0),
         (85.6, 123.5), (83.4, 124.9), (44.6, 124.9), (41.8, 123.8), (40.6, 122.6)]), sd)
    P(q([(41.8, 122.0), (60.0, 122.0), (76.0, 121.6), (83.2, 121.3), (85.0, 122.0),
         (84.6, 123.4), (82.8, 124.2), (45.2, 124.2), (42.6, 123.4)]), so)
    LN(q([(44.0, 122.6), (62.0, 122.6), (77.0, 122.2)]), 1.0, sh)
    P(q([(42.8, 122.2), (44.2, 118.4), (48.0, 115.6), (53.4, 114.2), (60.5, 113.6),
         (67.0, 114.2), (73.0, 115.5), (79.2, 117.6), (83.8, 120.0), (85.4, 121.9),
         (83.0, 122.6), (44.0, 122.6)]), dd)
    P(q([(44.0, 121.8), (45.2, 118.6), (48.6, 116.2), (53.6, 114.9), (60.5, 114.4),
         (66.6, 114.9), (72.4, 116.1), (78.4, 118.2), (82.8, 120.4), (84.2, 121.8),
         (82.2, 122.2), (45.0, 122.2)]), base)
    P(q([(44.0, 121.8), (45.2, 118.6), (48.6, 116.2), (52.0, 115.4), (52.8, 117.2),
         (49.2, 118.6), (48.4, 122.2), (45.0, 122.2)]), dk)
    P(q([(53.8, 114.9), (60.5, 114.0), (66.6, 114.4), (72.6, 115.8), (71.6, 117.8),
         (65.0, 117.2), (56.8, 116.8)]), dk)
    P(q([(74.4, 116.0), (79.0, 117.8), (83.0, 120.2), (84.6, 122.2), (79.0, 122.2),
         (76.2, 120.2), (72.0, 117.6)]), hi)
    P(q([(53.2, 118.2), (58.0, 119.2), (64.6, 119.2), (70.6, 118.0), (70.8, 119.2),
         (64.6, 120.4), (58.0, 120.4), (53.2, 119.4)]), base)
    E(ox + 57.2 * sc, oy + 115.3 * sc, 3.6 * sc, 1.1 * sc, base)
    # top piping / toe sheen
    LN(q([(52.0, 115.6), (60, 115.1), (67, 115.4), (74, 116.3), (79.4, 118.1)]), 0.75, sheen)
    # laces (three separate dashes)
    for a, b in [((59.8, 115.8), (61.8, 117.2)), ((63.4, 115.8), (65.4, 117.3)), ((67.0, 116.1), (69.0, 117.6))]:
        LN(q([a, b]), 0.78, lace)
    # tongue seam, heel seam, toe seam
    LN(q([(57.8, 116.8), (63.8, 117.7), (70.4, 117.4)]), 0.78, seam)
    LN(q([(50.4, 117.2), (48.8, 119.4), (48.4, 121.8)]), 0.8, seam)
    LN(q([(74.4, 116.3), (76.6, 118.4), (77.2, 120.6)]), 0.85, seam)
    # side tab + toe sheen
    LN(q([(57.0, 119.2), (63.0, 120.2), (70.0, 119.6)]), 0.75, sheen)
    LN(q([(78.0, 118.4), (81.6, 120.4)]), 0.75, sheen)
    # sole bottom shade + tread notches
    LN(q([(44.2, 124.1), (62, 124.2), (81.8, 124.1)]), 0.85, so if sh is SOLE_HI else sd)
    for xx in (46, 54, 63, 72, 80):
        PX(ox + xx, oy + 123, 1, 1, dd)

def draw_torso(hem_only=False):
    P([(46, 65.5), (56, 62.8), (68, 63.6), (77.2, 66.2), (82.2, 71.6),
       (83.8, 78.8), (82.8, 86), (81.2, 92.0), (77.2, 94.8), (60, 95.2),
       (46, 94.4), (42.2, 91.8), (40.2, 85.5), (40.2, 77.0), (43.0, 69.6)], SW_DD)
    P([(46.9, 67), (56.4, 64.4), (68, 65.2), (76.5, 67.6), (81, 72.4),
       (82.4, 78.8), (81.4, 85.6), (79.8, 90.8), (76.0, 93.4), (60, 93.8),
       (46.4, 93.1), (43.4, 90.6), (41.8, 85.2), (41.8, 77.0), (44.4, 70.6)], SW)
    P([(46.9, 67), (44.4, 70.6), (41.8, 76.6), (41.9, 84.8), (43.4, 90.4),
       (46.4, 93.1), (52, 93.5), (48.2, 87.6), (47.2, 79), (49, 71)], SW_D)
    LN([(76.0, 67.4), (80.8, 72.4), (82.4, 78.6), (81.4, 85.0)], 1.8, SW_L)
    # body ribs
    for idx, x in enumerate([43.2, 46.6, 50.0, 53.4, 56.8, 60.2, 63.6, 67.0, 70.4, 73.8, 77.2, 80.2]):
        bow = -1.5 * ((x - 61) / 24.0)
        pts = [(x + bow * 0.15, 74.8), (x + bow * 0.5, 80), (x + bow * 0.8, 86.5), (x + bow, 92.8)]
        lit = x >= 56
        LN(pts, 1.1 if lit else 1.0, SW_DD)
        if lit:
            col = SW_HI if x in (67.0, 70.4, 77.2, 80.2) else SW_L
            LN([(px + 1.65, py) for px, py in pts], 1.2, col)
            if x in (70.4, 77.2):
                LN([(px + 2.1, py) for px, py in pts], 0.75, SW_RIB)
        elif idx % 2 == 0:
            LN([(px + 1.5, py) for px, py in pts], 1.15, SW)
    # shoulder / chest light
    LN([(76.0, 67.2), (80.4, 72.4), (82.4, 78.8), (81.6, 84.4)], 1.3, SW_L)
    LN([(77.2, 68.0), (79.8, 71.6)], 0.9, SW_HI)
    LN([(61, 65.3), (68.6, 65.8), (75.2, 67.2)], 1.0, SW_L)
    # subtle back ribs
    LN([(44.4, 75.6), (43.2, 81.0), (43.2, 86.8), (44.4, 91.4)], 1.1, SW)
    LN([(47.0, 75.0), (45.6, 80.5), (45.6, 85.2)], 1.0, SW)
    LN([(42.8, 77.8), (42.0, 82.6), (42.2, 87.4)], 0.95, SW_DD)
    # hem band
    for x in range(45, 80, 3):
        LN([(x + 0.4, 93.6), (x, 95.8)], 1.1, SW_DD)
        LN([(x + 1.6, 93.6), (x + 1.3, 95.8)], 0.95, SW_L if x > 54 else SW_D)
    LN([(44.2, 93.2), (56, 93.7), (71, 93.6), (79, 92.8)], 1.15, SW_DD)
    LN([(44.8, 96.1), (58, 96.4), (72, 96.3), (79.4, 95.6)], 1.15, SW_DD)

def draw_collar():
    P([(46.2, 66.8), (47.6, 62.2), (51.4, 59.4), (58.8, 57.6), (66.8, 58.4),
       (74.2, 59.8), (79.6, 61.4), (83.2, 65.0), (84.2, 69.0), (82.2, 72.8),
       (76.8, 75.0), (68, 75.6), (56.6, 75.0), (49.4, 73.2)], SW_DD)
    P([(47.6, 66.6), (48.8, 62.8), (52.2, 60.2), (58.8, 58.6), (66.8, 59.4),
       (74.0, 60.8), (79.0, 62.2), (82.2, 65.4), (83.0, 68.8), (81.2, 72.0),
       (76.2, 73.8), (68, 74.4), (56.9, 73.8), (50.6, 72.2)], SW_D)
    P([(50.0, 67.6), (51.0, 63.4), (53.6, 61.2), (57.2, 60.4), (59.4, 63.4), (59.0, 71.2),
       (56.2, 72.4), (51.6, 71.2)], SW)
    P([(59.4, 60.5), (66.0, 60.0), (72.0, 61.2), (77.6, 62.6), (81.2, 65.4), (82.2, 68.8),
       (80.4, 71.4), (76.0, 72.8), (69.0, 73.0), (64.0, 72.6), (60.8, 71.6), (60.2, 66.0)], SW)
    P([(61.0, 70.2), (67.0, 70.8), (73.6, 70.6), (79.8, 69.2), (81.4, 70.4), (79.4, 72.2),
       (75.0, 73.4), (69.0, 73.6), (61.6, 72.8)], SW_D)
    LN([(50.2, 61.6), (55.2, 59.4), (61.0, 58.7), (67.0, 59.4), (73.4, 60.8), (78.8, 62.3), (81.8, 65.2)], 1.45, SW_L)
    LN([(51.6, 60.5), (56, 59.1), (60.6, 58.8)], 1.0, SW_HI)
    LN([(73.4, 60.9), (77.8, 62.3), (80.6, 64.0)], 1.0, SW_HI)
    LN([(48.4, 67.6), (52.8, 69.2), (59.0, 69.8), (66, 70.2), (73.0, 69.4), (79.2, 67.6), (82.2, 67.0)], 1.25, SW_DD)
    LN([(51.4, 70.2), (58.0, 70.8), (65, 71.2), (72.6, 70.4), (78.8, 68.8)], 0.95, SW)
    LN([(48.8, 72.8), (55.4, 74.6), (66, 75.3), (75.4, 74.8), (80.8, 73.4)], 1.3, SW_DD)
    tops = [(50.2, 61.6), (53.5, 60.1), (56.9, 59.3), (60.4, 59.0), (63.9, 59.1),
            (67.4, 59.5), (70.8, 60.1), (74.2, 60.9), (77.3, 61.9), (80.0, 63.3), (82.0, 65.2)]
    bots = [(49.2, 72.6), (52.4, 73.8), (55.8, 74.6), (59.2, 75.1), (62.6, 75.4),
            (66.0, 75.5), (69.4, 75.5), (72.8, 75.3), (76.0, 74.8), (79.0, 73.8), (81.6, 72.0)]
    for i, ((tx, ty), (bx, by)) in enumerate(zip(tops, bots)):
        mx, my = (tx + bx) / 2, (ty + by) / 2
        LN([(tx, ty), (mx, my), (bx, by)], 1.05, SW_DD)
        if i >= 2:
            col = SW_HI if i in (4, 5, 6, 7) else SW_L
            LN([(tx + 1.5, ty + 1.2), (mx + 1.5, my), (bx + 1.4, by - 1.5)], 1.15, col)

def draw_default_arm():
    """Approved base arm: bent forward, hand tucked into front pocket."""
    LN([(56.4, 72.2), (53.2, 83.2)], 13.2, SW_DD)
    LN([(56.4, 72.2), (53.2, 83.2)], 11.0, SW_D)
    LN([(57.5, 72.5), (54.3, 83.0)], 8.4, SW_L)
    LN([(59.0, 73.2), (56.2, 82.4)], 2.4, SW_HI)
    E(53.3, 83.4, 5.8, 4.9, SW_DD)
    E(53.3, 83.4, 4.6, 3.9, SW_L)
    E(54.4, 82.6, 2.4, 1.8, SW_HI)
    LN([(53.4, 83.6), (68.2, 92.6)], 12.4, SW_DD)
    LN([(53.4, 83.6), (68.2, 92.6)], 10.2, SW_D)
    LN([(54.4, 82.8), (67.6, 91.4)], 7.8, SW_L)
    LN([(55.8, 81.4), (67.0, 89.0)], 2.3, SW_HI)
    hand_outer = [(67.2, 90.2), (71.4, 90.2), (75.0, 91.8), (77.2, 94.6), (77.6, 97.6),
                  (75.2, 100.4), (72.2, 100.0), (70.2, 97.8), (67.2, 95.0), (66.0, 92.8)]
    hand_inner = [(68.2, 91.2), (71.2, 91.2), (74.2, 92.6), (75.8, 95.0), (76.2, 97.4),
                  (74.4, 99.2), (72.6, 98.9), (71.4, 97.2), (68.6, 94.8), (67.6, 93.0)]
    P(hand_outer, OUT)
    P(hand_inner, SKIN)
    P([(72.0, 92.2), (74.4, 93.8), (76.0, 96.0), (76.2, 97.8), (74.6, 99.0), (73.4, 98.6),
       (73.6, 96.2), (71.8, 94.6), (70.2, 94.0)], SKIN_SH)
    P([(69.2, 92.0), (71.6, 92.0), (74.0, 93.0), (75.2, 94.4), (73.4, 94.0), (71.0, 93.4), (69.0, 93.0)], SKIN_L)
    LN([(62.8, 94.7), (67.8, 86.0)], 10.2, SW_DD)
    LN([(62.8, 94.7), (67.8, 86.0)], 8.2, SW_D)
    LN([(62.8, 94.7), (67.8, 86.0)], 5.7, SW_L)
    LN([(63.2, 95.5), (68.4, 86.6)], 1.8, SW_HI)
    P([(70.0, 99.2), (73.6, 97.5), (77.3, 97.3), (78.5, 101.0), (74.2, 102.8), (70.6, 101.6)], PT_DD)
    P([(70.8, 99.4), (74.0, 97.9), (76.5, 97.8), (77.5, 100.7), (74.0, 102.0), (71.4, 101.0)], PT)
    P([(71.8, 99.2), (74.2, 98.1), (76.3, 98.1), (77.1, 100.5), (74.2, 101.5), (72.2, 100.7)], PT_L)
    # ribs on sleeve
    LN([(52.2, 73.2), (49.4, 78.4), (49.2, 83.0)], 1.1, SW_DD)
    LN([(54.2, 72.8), (51.6, 78.0), (51.4, 82.8)], 1.1, SW_L)
    LN([(56.0, 73.6), (53.6, 78.6), (53.6, 83.0)], 1.0, SW_DD)
    LN([(50.6, 83.0), (53.4, 84.2), (56.2, 83.2)], 1.05, SW_DD)
    LN([(54.6, 85.8), (59.6, 89.4), (64.2, 92.4)], 1.1, SW_DD)
    LN([(56.8, 84.0), (61.6, 87.2), (65.6, 90.2)], 1.0, SW_HI)
    LN([(53.6, 86.2), (57.6, 89.2), (61.0, 91.8)], 0.85, SW_HI)
    LN([(64.8, 93.6), (66.4, 90.6), (68.0, 87.6)], 1.1, SW_HI)
    LN([(63.2, 94.0), (64.8, 91.0), (66.4, 88.0)], 1.05, SW_DD)
    LN([(66.4, 95.2), (68.0, 92.2), (69.8, 89.0)], 1.0, SW_DD)
    LN([(62.0, 87.6), (64.8, 89.0), (67.8, 89.4)], 1.0, SW_D)
    LN([(69.8, 94.6), (72.6, 95.8), (74.8, 97.6)], 0.95, SKIN_SH2)
    LN([(72.8, 96.6), (73.8, 98.2)], 0.85, SKIN_SH)
    LN([(69.8, 92.8), (72.0, 93.4), (73.8, 94.8)], 0.85, SKIN_L)
    LN([(71.8, 99.4), (74.0, 98.2), (76.4, 98.0)], 0.95, PT_HI)
    LN([(71.0, 101.0), (74.0, 102.4), (77.4, 101.2)], 1.0, PT_DD)

# ============================================================
#  ARMS / HANDS
# ============================================================
def _unit(a, b):
    dx, dy = b[0] - a[0], b[1] - a[1]
    ln = math.hypot(dx, dy) or 1.0
    return dx / ln, dy / ln

def _nrm(u, up=True):
    nx, ny = -u[1], u[0]
    if up and ny > 0:
        nx, ny = -nx, -ny
    return nx, ny

def _off(pt, n, d):
    return (pt[0] + n[0] * d, pt[1] + n[1] * d)

def hand_shape(center, kind="fist", direction=(0.6, -0.8), scale=1.0, near=True):
    cx, cy = center
    ux, uy = direction
    ln = math.hypot(ux, uy) or 1.0
    ux, uy = ux / ln, uy / ln
    nx, ny = -uy, ux
    skin_d = SKIN_SH if near else SKIN_SH2

    def blob(pts, fill):
        P(pts, fill)

    if kind == "fist":
        E(cx, cy, 5.6 * scale, 5.2 * scale, OUT)
        E(cx, cy, 4.6 * scale, 4.2 * scale, SKIN)
        E(cx - ux * 1.4 * scale, cy - uy * 1.4 * scale, 3.4 * scale, 3.2 * scale, skin_d)
        E(cx - ux * 0.2 * scale, cy - uy * 0.2 * scale, 3.9 * scale, 3.5 * scale, SKIN)
        E(cx + nx * 1.2 * scale + ux * 1.0 * scale, cy + ny * 1.2 * scale + uy * 1.0 * scale, 1.6 * scale, 1.4 * scale, SKIN_L)
        # knuckle hint
        LN([(cx + nx * 1.6 * scale, cy + ny * 1.6 * scale), (cx + nx * 1.6 * scale + ux * 2.2 * scale, cy + ny * 1.6 * scale + uy * 2.2 * scale)], 0.8 * scale, SKIN_SH2)
        LN([(cx - nx * 0.6 * scale, cy - ny * 0.6 * scale), (cx - nx * 0.6 * scale + ux * 2.2 * scale, cy - ny * 0.6 * scale + uy * 2.2 * scale)], 0.75 * scale, skin_d)
    elif kind == "open":
        # palm + three fingers + thumb
        palm = (cx - ux * 2.4 * scale, cy - uy * 2.4 * scale)
        for off, ang in [(-2.6, -0.35), (0.0, 0.0), (2.6, 0.35)]:
            bx = palm[0] + nx * off * scale
            by = palm[1] + ny * off * scale
            dx = ux + nx * ang
            dy = uy + ny * ang
            ln2 = math.hypot(dx, dy) or 1.0
            dx, dy = dx / ln2, dy / ln2
            tip = (bx + dx * 6.8 * scale, by + dy * 6.8 * scale)
            LN([(bx, by), tip], 3.3 * scale, OUT)
            LN([(bx, by), tip], 2.15 * scale, SKIN)
        # thumb
        tb = (palm[0] - nx * 3.2 * scale, palm[1] - ny * 3.2 * scale)
        tt = (tb[0] - nx * 3.6 * scale + ux * 2.0 * scale, tb[1] - ny * 3.6 * scale + uy * 2.0 * scale)
        LN([tb, tt], 3.1 * scale, OUT)
        LN([tb, tt], 2.0 * scale, SKIN)
        E(palm[0], palm[1], 5.2 * scale, 4.5 * scale, OUT)
        E(palm[0], palm[1], 4.2 * scale, 3.6 * scale, SKIN)
        E(palm[0] - nx * 1.2 * scale, palm[1] - ny * 1.2 * scale, 2.8 * scale, 2.2 * scale, skin_d)
        E(palm[0] + nx * 0.8 * scale, palm[1] + ny * 0.8 * scale, 2.6 * scale, 2.0 * scale, SKIN_L)
    elif kind == "palm_up":
        # palm up, fingers pointing forward/up
        palm = (cx, cy)
        for off in (-2.4, 0.0, 2.4):
            bx = palm[0] + nx * off * scale - ux * 1.8 * scale
            by = palm[1] + ny * off * scale - uy * 1.8 * scale
            tip = (bx + ux * 6.0 * scale, by + uy * 6.0 * scale)
            LN([(bx, by), tip], 3.1 * scale, OUT)
            LN([(bx, by), tip], 2.0 * scale, SKIN)
        E(cx, cy, 5.3 * scale, 4.2 * scale, OUT)
        E(cx, cy, 4.3 * scale, 3.3 * scale, SKIN)
        E(cx - ux * 1.0 * scale, cy - uy * 1.0 * scale, 3.2 * scale, 2.2 * scale, SKIN_L)
        LN([(cx - ux * 1.2 * scale, cy - uy * 1.2 * scale), (cx - ux * 0.4 * scale + nx * 2.0 * scale, cy - uy * 0.4 * scale + ny * 2.0 * scale)], 0.8 * scale, SKIN_SH2)
    elif kind == "thumb":
        # fist + thumb sticking up
        E(cx, cy, 5.5 * scale, 5.0 * scale, OUT)
        E(cx, cy, 4.5 * scale, 4.0 * scale, SKIN)
        E(cx - 1.2 * scale, cy - 1.0 * scale, 3.2 * scale, 2.8 * scale, SKIN_SH)
        E(cx, cy, 3.7 * scale, 3.2 * scale, SKIN)
        base = (cx - 1.0 * scale, cy - 2.8 * scale)
        tip = (cx - 0.6 * scale, cy - 10.4 * scale)
        LN([base, tip], 4.2 * scale, OUT)
        LN([base, tip], 2.9 * scale, SKIN)
        LN([(base[0] - 0.5, base[1] - 1.5), (tip[0] - 0.4, tip[1] + 2.0)], 0.8, SKIN_L)
        LN([(cx + 1.4, cy + 0.5), (cx + 3.4, cy + 0.8)], 0.8, SKIN_SH2)
        LN([(cx + 1.2, cy - 1.4), (cx + 3.6, cy - 1.2)], 0.8, SKIN_SH2)
    elif kind == "point":
        # fist + index finger along direction
        E(cx, cy, 5.4 * scale, 5.0 * scale, OUT)
        E(cx, cy, 4.4 * scale, 4.0 * scale, SKIN)
        E(cx - ux * 1.2 * scale, cy - uy * 1.2 * scale, 3.2 * scale, 2.8 * scale, SKIN_SH)
        base = (cx + ux * 2.4 * scale, cy + uy * 2.4 * scale)
        tip = (cx + ux * 10.0 * scale, cy + uy * 10.0 * scale)
        LN([base, tip], 3.4 * scale, OUT)
        LN([base, tip], 2.2 * scale, SKIN)
        LN([(base[0] + nx * 0.6, base[1] + ny * 0.6), (tip[0] + nx * 0.5, tip[1] + ny * 0.5)], 0.7, SKIN_L)
    elif kind == "flat":
        # open hand pressed over something (fingers together)
        for off in (-2.6, -0.8, 1.0, 2.8):
            bx = cx + nx * off * scale - ux * 1.4 * scale
            by = cy + ny * off * scale - uy * 1.4 * scale
            tip = (bx + ux * 7.2 * scale, by + uy * 7.2 * scale)
            LN([(bx, by), tip], 3.2 * scale, OUT)
            LN([(bx, by), tip], 2.0 * scale, SKIN)
        E(cx - ux * 1.0 * scale, cy - uy * 1.0 * scale, 5.6 * scale, 4.6 * scale, OUT)
        E(cx - ux * 1.0 * scale, cy - uy * 1.0 * scale, 4.6 * scale, 3.6 * scale, SKIN)
        E(cx - ux * 1.2 * scale - nx * 1.0 * scale, cy - uy * 1.2 * scale - ny * 1.0 * scale, 3.0 * scale, 2.2 * scale, skin_d)

def arm_chain(shoulder, elbow, wrist, near=True, hand="none", hand_dir=(0.6, -0.8),
              hand_off=3.2, cuff=True, pocket=False, cuff_shift=2.8, hand_scale=1.0,
              sleeve_w=1.0, cols=None, hand_kind=None, hand_center=None):
    """Draws a bent sleeve (upper arm + forearm + cuff) and optional hand."""
    if cols is None:
        cols = (SW_DD, SW_D, SW_L, SW_HI) if near else (SW_DD, SW_D, SW, SW_L)
    dd, dk, base, hi = cols
    if hand_kind is None and hand != "none":
        hand_kind = hand
    Sx, Ex, Wx = shoulder, elbow, wrist
    u1 = _unit(Sx, Ex); n1 = _nrm(u1, True)
    u2 = _unit(Ex, Wx); n2 = _nrm(u2, True)
    aw = sleeve_w
    # upper arm
    LN([Sx, Ex], 13.2 * aw, dd)
    LN([Sx, Ex], 11.0 * aw, dk)
    LN([Sx, Ex], 8.4 * aw, base)
    LN([_off(Sx, n1, 2.3 * aw), _off(Ex, n1, 2.3 * aw)], 2.3 * aw, hi)
    LN([_off(Sx, n1, 0.2 * aw), _off(Ex, n1, 0.2 * aw)], 1.0 * aw, dd)
    LN([_off(Sx, n1, -1.9 * aw), _off(Ex, n1, -1.9 * aw)], 1.0 * aw, dk)
    LN([_off(Sx, n1, -4.0 * aw), _off(Ex, n1, -4.0 * aw)], 1.25 * aw, base)
    LN([_off(Sx, n1, -3.9 * aw), _off(Ex, n1, -3.9 * aw)], 0.85 * aw, hi)
    # elbow
    ex, ey = Ex
    E(ex, ey, 5.9 * aw, 5.2 * aw, dd)
    E(ex, ey, 4.7 * aw, 4.1 * aw, dk)
    E(ex, ey, 4.1 * aw, 3.5 * aw, base)
    E(ex + n1[0] * 1.7 * aw, ey + n1[1] * 1.7 * aw, 2.5 * aw, 1.9 * aw, hi)
    # forearm
    LN([Ex, Wx], 12.4 * aw, dd)
    LN([Ex, Wx], 10.2 * aw, dk)
    LN([Ex, Wx], 7.8 * aw, base)
    LN([_off(Ex, n2, 2.2 * aw), _off(Wx, n2, 2.2 * aw)], 2.2 * aw, hi)
    LN([_off(Ex, n2, 0.2 * aw), _off(Wx, n2, 0.2 * aw)], 1.0 * aw, dd)
    LN([_off(Ex, n2, -1.8 * aw), _off(Wx, n2, -1.8 * aw)], 1.0 * aw, dk)
    LN([_off(Ex, n2, -3.8 * aw), _off(Wx, n2, -3.8 * aw)], 1.2 * aw, base)
    LN([_off(Ex, n2, -3.7 * aw), _off(Wx, n2, -3.7 * aw)], 0.85 * aw, hi)
    # cuff band
    C0 = (Wx[0] - u2[0] * cuff_shift, Wx[1] - u2[1] * cuff_shift)
    if cuff:
        a = _off(C0, n2, 5.4 * aw); b = _off(C0, n2, -5.4 * aw)
        LN([a, b], 5.4 * aw, dd)
        LN([a, b], 4.0 * aw, dk)
        LN([a, b], 2.7 * aw, base)
        LN([_off(a, u2, 0.8 * aw), _off(b, u2, 0.8 * aw)], 1.15 * aw, hi)
        # cuff edge seam toward elbow
        e0 = _off(C0, u2, -3.1 * aw)
        LN([_off(e0, n2, 5.0 * aw), _off(e0, n2, -5.0 * aw)], 1.1 * aw, dd)
    # hand
    Hc = hand_center or (Wx[0] + u2[0] * hand_off, Wx[1] + u2[1] * hand_off)
    if not pocket and hand_kind is not None:
        hand_shape(Hc, kind=hand_kind, direction=hand_dir, scale=hand_scale, near=near)
    return {"hand": Hc, "u": u2, "n": n2}

def draw_pocket_wedge(x=70.0, y=99.2, dx=0.0, dy=0.0):
    ox, oy = x - 70.0 + dx, y - 99.2 + dy
    P([(70.0 + ox, 99.2 + oy), (73.6 + ox, 97.5 + oy), (77.3 + ox, 97.3 + oy), (78.5 + ox, 101.0 + oy),
       (74.2 + ox, 102.8 + oy), (70.6 + ox, 101.6 + oy)], PT_DD)
    P([(70.8 + ox, 99.4 + oy), (74.0 + ox, 97.9 + oy), (76.5 + ox, 97.8 + oy), (77.5 + ox, 100.7 + oy),
       (74.0 + ox, 102.0 + oy), (71.4 + ox, 101.0 + oy)], PT)
    P([(71.8 + ox, 99.2 + oy), (74.2 + ox, 98.1 + oy), (76.3 + ox, 98.1 + oy), (77.1 + ox, 100.5 + oy),
       (74.2 + ox, 101.5 + oy), (72.2 + ox, 100.7 + oy)], PT_L)

# ============================================================
#  FRAME COMPOSITION
# ============================================================
def head_layer(expr="neutral", dx=0.0, dy=0.0, look=0, blush=False, hair_sway=0.0):
    global hi, d, TX, TY
    old_hi, old_d, old_tx, old_ty = hi, d, TX, TY
    layer = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    hi = layer; d = ImageDraw.Draw(layer); TX, TY = dx, dy
    draw_hair_back()
    draw_face_base()
    draw_face_features(expr=expr, look=look, blush=blush)
    draw_hair_front(sway=hair_sway)
    hi, d, TX, TY = old_hi, old_d, old_tx, old_ty
    return layer

def frame_from_layers(draw_cb, final_pixelate=True):
    """draw_cb() composes onto globals hi/d. Returns outlined 128x128 frame."""
    img = pixelate(hi)
    return outline(img)

def paste1x(img, item, x, y):
    """Paste a 1x RGBA item directly onto a 1x frame (after outline), at integer position."""
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    layer.paste(item, (int(round(x)), int(round(y))))
    img.alpha_composite(layer)

def stamp_hi(item, x, y):
    """Paste a 1x RGBA item at logical (x, y) (pre-BASE_DX, current TX/TY) into the hi-res scene."""
    big = item.resize((item.width * S, item.height * S), Image.Resampling.NEAREST)
    px, py = int(round(_sx(x))), int(round(_sy(y)))
    hi.alpha_composite(big, (px, py))

def compose_standing_hi(dx=0.0, dy=0.0, expr="neutral", look=0, blush=False, hair_sway=0.0,
                        arm_fn=None, far_arm_fn=None, leg_kwargs=None, props_fn=None,
                        torso_dy=0.0, head_dx=0.0, head_dy=0.0,
                        shift_x=0.0, shift_y=0.0, torso_fn=None):
    """Draws one standing side-view figure and returns the hi-res RGBA layer (pre-pixelation)."""
    global hi, d, TX, TY
    hi = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    d = ImageDraw.Draw(hi)
    TX = TY = 0.0
    if far_arm_fn is not None:
        TX, TY = dx + shift_x, dy + shift_y
        far_arm_fn()
    draw_legs_standing(dx=shift_x, dy=shift_y, **(leg_kwargs or {}))
    TX, TY = 0.0, 0.0
    hl = head_layer(expr=expr, dx=dx + head_dx + shift_x, dy=dy + head_dy + shift_y,
                    look=look, blush=blush, hair_sway=hair_sway)
    hi.alpha_composite(hl)
    TX, TY = dx + shift_x, dy + torso_dy + shift_y
    if torso_fn is not None:
        torso_fn()
    else:
        draw_torso()
        draw_collar()
    if arm_fn is None:
        draw_default_arm()
    else:
        arm_fn()
    if props_fn is not None:
        props_fn()
    TX, TY = 0.0, 0.0
    return hi

def render_standing(dx=0.0, dy=0.0, expr="neutral", look=0, blush=False, hair_sway=0.0,
                    arm_fn=None, far_arm_fn=None, leg_kwargs=None, props_fn=None,
                    overlay_after=None, torso_dy=0.0, head_dx=0.0, head_dy=0.0,
                    shift_x=0.0, shift_y=0.0, torso_fn=None):
    """Build one standing side-view frame (pixelated + outlined)."""
    layer = compose_standing_hi(dx=dx, dy=dy, expr=expr, look=look, blush=blush, hair_sway=hair_sway,
                                arm_fn=arm_fn, far_arm_fn=far_arm_fn, leg_kwargs=leg_kwargs,
                                props_fn=props_fn, torso_dy=torso_dy, head_dx=head_dx, head_dy=head_dy,
                                shift_x=shift_x, shift_y=shift_y, torso_fn=torso_fn)
    img = pixelate(layer)
    img = outline(img)
    if overlay_after is not None:
        overlay_after(img, ImageDraw.Draw(img))
    return img

def rotate_layer_to_ground(layer, angle=-90, scale=1.0, center_x=64.5, bottom_y=124.2):
    """Rotate a hi-res layer (NEAREST, palette-preserving) and place it lying in a new 512 canvas."""
    rot = layer.rotate(angle, resample=Image.Resampling.NEAREST, expand=True)
    if scale != 1.0:
        rot = rot.resize((round(rot.width * scale), round(rot.height * scale)), Image.Resampling.NEAREST)
    bb = rot.getbbox()
    crop = rot.crop(bb)
    canvas = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    dx = int(round(center_x * S - crop.width / 2))
    dy = int(round(bottom_y * S - crop.height))
    dx = max(2, min(dx, W * S - crop.width - 2))
    dy = max(2, min(dy, H * S - crop.height - 2))
    canvas.alpha_composite(crop, (dx, dy))
    return canvas

def kent_sleep():
    frames = []
    zzz = legacy.make_sleep_zzz()
    specs = [(0, 0, 0.0, 0), (0, 0, 0.0, 1), (-1, 0, 0.3, 2), (0, 0, -0.3, 1), (0, 1, 0.2, 3), (0, 0, 0.0, 2)]
    for bob, hdy, sway, zf in specs:
        layer = compose_standing_hi(dy=bob, expr="closed", look=0, hair_sway=sway, head_dy=hdy)
        lying = rotate_layer_to_ground(layer, -90, 0.95, 64.5, 124.2)
        img = outline(pixelate(lying))
        # Zzz drifting above the head (on the right)
        if zf == 1:
            paste1x(img, zzz, 74, 26)
        elif zf == 2:
            paste1x(img, zzz, 80, 19)
        elif zf == 3:
            paste1x(img, zzz, 78, 28)
        frames.append(img)
    return frames

def kent_lying_open():
    frames = []
    for i in range(2):
        layer = compose_standing_hi(dy=0, expr="neutral" if i == 0 else "closed", look=0)
        lying = rotate_layer_to_ground(layer, -90, 0.95, 64.5, 124.2)
        img = outline(pixelate(lying))
        d1 = ImageDraw.Draw(img)
        stars = [(58, 26), (80, 20), (102, 28), (70, 40)]
        for si, (sx, sy) in enumerate(stars):
            if (si + i) % 3 == 0:
                continue
            d1.line([(sx - 2, sy), (sx + 2, sy)], fill=STAR, width=1)
            d1.line([(sx, sy - 2), (sx, sy + 2)], fill=STAR, width=1)
        frames.append(img)
    return frames

# ============================================================
#  HELPERS FOR ANIMATION
# ============================================================
def bottle_up(kind):
    im = pa.make_posture(kind, False, rotate=0).resize((20, 44), Image.Resampling.NEAREST)
    return im.to_image() if hasattr(im, "to_image") else im

def bottle_side(kind, neck_right=True):
    im = pa.make_posture(kind, False, rotate=90).resize((44, 20), Image.Resampling.NEAREST)
    if neck_right:
        im = im.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
    return im.to_image() if hasattr(im, "to_image") else im

def legs_pose(bob=0, stride_n=0.0, stride_f=0.0, lift_n=0.0, lift_f=0.0):
    n_hip = (57.2, 95.6 + bob); f_hip = (62.2, 95.6 + bob)
    n_ank = (61.8 + stride_n, 114.2 + bob - lift_n)
    f_ank = (55.2 + stride_f, 113.8 + bob - lift_f)
    n_knee = ((n_hip[0] + n_ank[0]) / 2 + 2.2 + 0.35 * max(0.0, stride_n) + 0.25 * lift_n,
              (n_hip[1] + n_ank[1]) / 2 - 1.2 - 0.20 * lift_n)
    f_knee = ((f_hip[0] + f_ank[0]) / 2 + 2.2 + 0.35 * max(0.0, stride_f) + 0.25 * lift_f,
              (f_hip[1] + f_ank[1]) / 2 - 1.2 - 0.20 * lift_f)
    return dict(near_hip=n_hip, far_hip=f_hip, near_knee=n_knee, far_knee=f_knee,
                near_ankle=n_ank, far_ankle=f_ank,
                near_ox=3.0 + stride_n, near_oy=bob - lift_n,
                far_ox=-3.0 + stride_f, far_oy=bob - lift_f)

def pose_wave(bob=0.0, wig=0.0, expr="joy"):
    def fn():
        arm_chain((56.5, 72.0 + bob), (71.0 + wig * 0.4, 82.0 + bob), (93.0 + wig, 66.0 + bob),
                  hand="open", hand_dir=(0.42 + 0.08 * wig, -0.9), hand_off=2.8)
    return fn

def pose_thumb(bob=0.0, lift=0.0):
    def fn():
        arm_chain((56.5, 72.0 + bob), (62.0, 84.5 + bob), (69.0, 71.0 + bob - lift),
                  hand="thumb", hand_dir=(0.4, -0.9), hand_off=2.6)
    return fn

def pose_palm(front=True, bob=0.0, wig=0.0):
    def fn():
        if front:
            arm_chain((56.5, 72.0 + bob), (66.0, 85.0 + bob), (82.0 + wig, 79.0 + bob),
                      hand="palm_up", hand_dir=(0.9, -0.45), hand_off=2.8)
        else:
            arm_chain((57.0, 73.5 + bob), (69.0, 83.0 + bob), (83.0 + wig, 77.0 + bob),
                      hand="palm_up", hand_dir=(0.9, -0.45), hand_off=2.8, near=False)
    return fn

def pose_point(bob=0.0):
    def fn():
        arm_chain((56.5, 72.0 + bob), (63.0, 84.0 + bob), (77.0, 74.0 + bob),
                  hand="point", hand_dir=(0.9, -0.45), hand_off=2.6)
    return fn

def pose_pocket(bob=0.0):
    def fn():
        if bob:
            global TX, TY
            # default arm already shifted by torso TX/TY
        draw_default_arm()
    return fn

# ============================================================
#  ANIMATION SETS
# ============================================================
def kent_idle():
    specs = [
        (0, "neutral", 0, 0.0),
        (-1, "neutral", 0, 0.3),
        (-1, "neutral", 1, 0.1),
        (0, "neutral", 1, -0.2),
        (0, "closed", 0, 0.0),
        (0, "neutral", 0, 0.35),
        (-1, "neutral", 0, -0.2),
        (0, "neutral", 0, 0.15),
    ]
    return [render_standing(dy=bob, expr=expr, look=look, hair_sway=sway) for bob, expr, look, sway in specs]

def _walk_like(A, L, bob_k, frames=8, run=False):
    out = []
    for i in range(frames):
        p = 2 * math.pi * i / frames
        stride_n = -A * math.cos(p)
        stride_f = A * math.cos(p)
        lift_n = max(0.0, math.sin(p)) * L
        lift_f = max(0.0, -math.sin(p)) * L
        bob = -int(round(bob_k * (lift_n + lift_f)))
        bob = max(-1, bob)
        lk = legs_pose(bob=bob, stride_n=stride_n, stride_f=stride_f, lift_n=lift_n, lift_f=lift_f)
        sway = 0.5 * math.sin(p + 0.7) + (1.2 if run else 0.0) * math.sin(p)
        if run:
            dx = 2.0
            # near arm pumping forward/back, far arm behind (darker, mostly hidden)
            sw = math.sin(p)
            def arm_fn(sw=sw, bob=bob, dx=dx):
                arm_chain((57.0, 72.0), (64.0 + 3.0 * sw, 83.5), (71.5 + 6.0 * sw, 75.0 - 2.0 * max(0, sw)),
                          hand="fist", hand_dir=(0.7, -0.6), hand_off=2.2)
            def far_fn(sw=sw, bob=bob, dx=dx):
                arm_chain((57.0, 73.0), (65.0 - 4.0 * sw, 82.0), (71.0 - 8.0 * sw, 72.0),
                          near=False, hand="fist", hand_dir=(0.6, -0.7), hand_off=2.0)
            out.append(render_standing(dy=bob, dx=dx, expr="neutral", look=1, hair_sway=sway,
                                       leg_kwargs=lk, arm_fn=arm_fn, far_arm_fn=far_fn))
        else:
            out.append(render_standing(dy=bob, expr="neutral", look=1, hair_sway=sway, leg_kwargs=lk))
    return out

def kent_walk():
    return _walk_like(9.0, 5.5, 0.25, run=False)

def kent_run():
    return _walk_like(14.0, 9.0, 0.22, run=True)

def kent_turn():
    a = render_standing(dx=-1, dy=-1, expr="neutral", look=0, hair_sway=-0.6)
    b = render_standing(dx=1, dy=0, expr="neutral", look=1, hair_sway=0.5)
    return [a, b]

def kent_angry():
    frames = []
    anger = legacy.make_anger()
    for f in range(4):
        dx = [0, 1, 0, -1][f]
        bob = [0, 1, 0, 1][f]
        def arm_fn(dx=dx, bob=bob):
            arm_chain((57.0, 72.0 + bob), (65.0 + dx * 0.5, 83.0 + bob), (71.0 + dx, 68.0 + bob),
                      hand="fist", hand_dir=(0.5, -0.85), hand_off=2.6)
        def far_fn(dx=dx, bob=bob):
            arm_chain((56.0, 73.0 + bob), (67.0 + dx * 0.5, 81.0 + bob), (76.0 + dx, 70.0 + bob),
                      near=False, hand="fist", hand_dir=(0.6, -0.8), hand_off=2.4)
        def overlay(img, d1, f=f, dx=dx):
            ax = 99 - (4 if f % 2 else 0) + dx
            ay = 5 + (1 if f % 2 else 0) + (1 if f == 2 else 0)
            paste1x(img, anger, ax, ay)
            dd = ImageDraw.Draw(img)
            for sx, sy, rr in [(22 - dx, 27, 3.0), (17 - dx, 37, 2.4), (23 - dx, 47, 2.2)]:
                dd.ellipse([sx - rr, sy - rr, sx + rr, sy + rr], fill=STEAM, outline=OUT)
        frames.append(render_standing(dy=bob, dx=dx, expr="angry", look=1, hair_sway=dx,
                                      arm_fn=arm_fn, far_arm_fn=far_fn, overlay_after=overlay))
    return frames

def kent_happy():
    frames = []
    bobs = [0, -1, -1, 0]
    tuck = [0.0, 2.0, 3.0, 1.0]
    for i in range(4):
        bob = bobs[i]
        t = tuck[i]
        frames.append(_happy_frame(i))
    return frames

def kent_begging():
    frames = []
    for f in range(4):
        dx = [0, 1, 0, -1][f]
        bob = 1 if f % 2 else 0
        wig = (f % 2) + (1.5 if f == 2 else 0.0)
        def arm_f(dx=dx, bob=bob, wig=wig):
            arm_chain((57.0 + dx * 0.3, 72.0 + bob), (66.0 + dx * 0.4, 85.0 + bob), (82.0 + dx, 79.5 + bob - wig),
                      hand="palm_up", hand_dir=(0.9, -0.45), hand_off=2.8)
        def arm_b(dx=dx, bob=bob, wig=wig):
            arm_chain((56.0 + dx * 0.3, 73.0 + bob), (69.0 + dx * 0.4, 82.0 + bob), (84.0 + dx, 75.0 + bob - wig),
                      near=False, cols=(SW_DD, SW_D, SW, SW_L), hand="palm_up", hand_dir=(0.9, -0.45), hand_off=2.8)
        frames.append(render_standing(dy=bob, dx=dx, expr="pleading" if f % 2 == 0 else "sad", look=1,
                                      hair_sway=dx + (0.4 if f == 2 else 0), arm_fn=arm_f, far_arm_fn=arm_b,
                                      head_dy=0.0))
    return frames

def kent_interacting():
    frames = []
    for f in range(4):
        bob = 0 if f % 2 else 1
        wig = [0.0, 2.0, 1.0, -1.0][f]
        def arm_f(bob=bob, wig=wig):
            arm_chain((57.0, 72.0 + bob), (65.0, 84.0 + bob), (78.0, 77.0 + bob - wig),
                      hand="palm_up", hand_dir=(0.82, -0.57), hand_off=2.6)
        expr = "happy" if f == 3 else ("neutral" if f % 2 == 0 else "smile_closed")
        frames.append(render_standing(dy=bob, expr=expr, look=1,
                                      hair_sway=[0.0, 0.5, 0.0, -0.5][f], arm_fn=arm_f))
    return frames

def kent_drink(kind="beer"):
    side = bottle_side(kind, neck_right=True)
    up = bottle_up(kind)
    frames = []
    # frame 0: lift and look at the bottle
    def arm0():
        arm_chain((56.5, 72.0), (65.0, 85.0), (74.0, 81.0), hand="fist", hand_off=1.0, hand_center=(77.0, 81.0))
        stamp_hi(up, 68.0, 45.0)
    frames.append(render_standing(expr="neutral", look=1, arm_fn=lambda: (stamp_hi(up, 67.0, 45.0),
                  arm_chain((56.5, 72.0), (65.0, 85.0), (74.0, 81.0), hand="fist", hand_off=1.0, hand_center=(77.5, 82.0)))))
    # sips
    seq = [(0, 0, 45.5), (1, 0, 44.6), (1, 1, 44.4), (0, 0, 45.2), (1, 1, 44.4), (0, 0, 45.6)]
    for expr, tilt, by in seq:
        def arm_s(by=by, tilt=tilt):
            stamp_hi(side, 50.5, by)
            arm_chain((56.5, 72.0), (64.5, 85.0), (69.8, 64.5 - tilt * 0.6),
                      hand="fist", hand_off=0.0, hand_center=(67.0, by + 12.5))
        frames.append(render_standing(expr="closed", look=0, hair_sway=tilt * 0.4, dy=-tilt,
                                      arm_fn=arm_s, head_dy=0.0))
    # frame 7: lower and satisfied
    def arm7():
        stamp_hi(up, 68.0, 50.0)
        arm_chain((56.5, 72.5), (65.0, 85.5), (74.5, 81.5), hand="fist", hand_off=1.0, hand_center=(78.0, 83.0))
    frames.append(render_standing(dy=0, expr="happy", look=1, arm_fn=arm7))
    return frames

# ============================================================
#  SITTING / WORKING
# ============================================================
def draw_leg_joints(hip, knee, ankle, far=False, shoe_ox=0.0, shoe_oy=0.0):
    if not far:
        LN([hip, knee, ankle], 13.0, PT_DD)
        LN([hip, knee, ankle], 11.0, PT)
        # highlight along the front/upper edge approximated: offset to the right/top side
        hx, hy = hip; kx, ky = knee; ax, ay = ankle
        LN([(hx + 2.8, hy + 0.6), (kx + 2.4, ky - 0.6), (ax + 2.8, ay - 0.8)], 4.1, PT_L)
        LN([(hx - 3.2, hy + 1.4), (kx - 2.2, ky + 0.8), (ax - 3.6, ay - 1.2)], 2.8, PT_D)
        shoe_shapes(shoe_ox, shoe_oy, (SH_DD, SH_D, SH, SH_HI, SOLE_SH, SOLE, SOLE_HI), lace=LACE, seam=SH_D, sheen=SH_HI)
    else:
        LN([hip, knee, ankle], 11.0, PT_DD)
        LN([hip, knee, ankle], 9.2, PT_D)
        hx, hy = hip; kx, ky = knee; ax, ay = ankle
        LN([(hx - 2.0, hy + 0.8), (kx - 1.4, ky - 0.8), (ax - 3.4, ay - 1.2)], 3.8, PT)
        LN([(hx - 3.0, hy + 1.6), (kx - 2.2, ky - 0.8), (ax - 4.2, ay - 2.2)], 1.4, PT_L)
        shoe_shapes(shoe_ox, shoe_oy, (SH_DD, (24, 26, 36, 255), SH_D, SH, SOLE_FAR_D, SOLE_FAR, SOLE_FAR_HI), lace=LACE_D, seam=SH_DD, sheen=SH)

def render_sit(sit_y=25.0, bob=0.0, head_dx=0.0, head_dy=0.0, expr="neutral", look=0, hair_sway=0.0,
               near_arm_fn=None, far_arm_fn=None, near_leg=None, far_leg=None, overlay_after=None,
               mid_fn=None, torso_fn=None, out_shift_x=-10):
    """Side sitting pose: upper body shifted down, bent legs in front, custom arms."""
    global hi, d, TX, TY
    hi = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    d = ImageDraw.Draw(hi)
    TX = TY = 0.0
    # far arm behind everything
    if far_arm_fn is not None:
        TX, TY = 0.0, 0.0
        far_arm_fn()
    # legs: far then near
    nleg = near_leg or dict(hip=(62.0, 115.5), knee=(80.0, 100.5), ankle=(86.5, 115.6), shoe_ox=27.7, shoe_oy=0.0)
    fleg = far_leg or dict(hip=(67.0, 114.8), knee=(85.0, 102.0), ankle=(90.5, 115.2), shoe_ox=32.3, shoe_oy=0.0)
    draw_leg_joints(fleg["hip"], fleg["knee"], fleg["ankle"], far=True, shoe_ox=fleg["shoe_ox"], shoe_oy=fleg["shoe_oy"])
    draw_leg_joints(nleg["hip"], nleg["knee"], nleg["ankle"], far=False, shoe_ox=nleg["shoe_ox"], shoe_oy=nleg["shoe_oy"])
    # head
    TX, TY = 0.0, 0.0
    hl = head_layer(expr=expr, dx=head_dx, dy=sit_y + bob + head_dy, look=look, hair_sway=hair_sway)
    hi.alpha_composite(hl)
    # torso + collar
    TX, TY = 0.0, sit_y + bob
    draw_torso()
    draw_collar()
    TX, TY = 0.0, 0.0
    if mid_fn is not None:
        mid_fn()
    if near_arm_fn is not None:
        near_arm_fn()
    img = pixelate(hi)
    if out_shift_x:
        shifted = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        shifted.paste(img, (int(out_shift_x), 0))
        img = shifted
    img = outline(img)
    if overlay_after is not None:
        overlay_after(img, ImageDraw.Draw(img))
    return img

def sit_arm_knee(shoulder=(57.0, 96.5), elbow=(68.0, 104.0), wrist=(81.0, 101.0), hand=(84.0, 101.5), near=True):
    arm_chain(shoulder, elbow, wrist, near=near, hand="fist", hand_off=0.0, hand_center=hand)

def kent_sit():
    frames = []
    # frames 0,1: hugging knees, slight happy smile on 1
    for i, (bob, expr, hs) in enumerate([(0.0, "neutral", 0.0), (-1.0, "smile_closed", 0.3)]):
        def far_arm(bob=bob):
            arm_chain((56.0, 97.5 + bob), (67.0, 103.5 + bob), (80.0, 102.0 + bob), near=False,
                      hand="fist", hand_off=0.0, hand_center=(82.5, 102.5 + bob))
        def near_arm(bob=bob):
            arm_chain((57.0, 96.5 + bob), (68.0, 104.0 + bob), (81.0, 101.0 + bob),
                      hand="fist", hand_off=0.0, hand_center=(84.0, 101.5 + bob))
        frames.append(render_sit(bob=bob, expr=expr, look=0, hair_sway=hs, near_arm_fn=near_arm, far_arm_fn=far_arm))
    # frames 2,3: one hand planted behind / other on knee, looking around
    for i, (head_dx, look, expr, hs, planted_near) in enumerate([(-1, 0, "neutral", 0.0, True), (1, 1, "neutral", -0.3, False)]):
        def far_arm(head_dx=head_dx, planted_near=planted_near):
            if planted_near:
                arm_chain((56.0, 98.0), (67.0, 103.5), (80.0, 102.0), near=False, hand="fist", hand_off=0.0, hand_center=(82.5, 102.5))
            else:
                arm_chain((56.0, 98.0), (48.0, 108.0), (45.0, 118.0), near=False, hand="flat",
                          hand_dir=(-0.8, 0.5), hand_off=1.8, hand_scale=0.95)
        def near_arm(planted_near=planted_near):
            if planted_near:
                arm_chain((57.0, 97.0), (48.0, 108.0), (45.0, 118.0), hand="flat", hand_dir=(-0.8, 0.5),
                          hand_off=1.8, hand_scale=0.95)
            else:
                arm_chain((57.0, 96.5), (68.0, 104.0), (81.0, 101.0), hand="fist", hand_off=0.0, hand_center=(84.0, 101.5))
        frames.append(render_sit(head_dx=head_dx, expr=expr, look=look, hair_sway=hs,
                                 near_arm_fn=near_arm, far_arm_fn=far_arm))
    # frames 4,5: hand on chin, thoughtful
    for i, (bob, look, hs) in enumerate([(0.0, 1, 0.0), (-1.0, 0, 0.3)]):
        def far_arm(bob=bob):
            arm_chain((56.5, 98.0 + bob), (66.0, 104.0 + bob), (78.0, 103.0 + bob), near=False,
                      hand="fist", hand_off=0.0, hand_center=(81.0, 103.0 + bob))
        def near_arm(bob=bob):
            arm_chain((57.0, 96.5 + bob), (72.0, 103.5 + bob), (79.5, 86.5 + bob),
                      hand="fist", hand_off=0.0, hand_center=(82.5, 84.0 + bob))
        frames.append(render_sit(bob=bob, expr="thoughtful", look=look, hair_sway=hs,
                                 near_arm_fn=near_arm, far_arm_fn=far_arm))
    return frames

def draw_laptop_side(dx=0.0, dy=0.0, glow=True):
    ox, oy = dx, dy
    # keyboard deck (lap)
    P([(64.0 + ox, 103.2 + oy), (93.0 + ox, 100.8 + oy), (107.0 + ox, 103.6 + oy),
       (104.4 + ox, 109.4 + oy), (66.6 + ox, 110.2 + oy)], SW_DD)
    P([(66.0 + ox, 104.2 + oy), (92.6 + ox, 101.8 + oy), (104.6 + ox, 104.2 + oy),
       (102.4 + ox, 107.8 + oy), (68.0 + ox, 108.5 + oy)], PHONE)
    # keys
    for i, yy in enumerate((105.0, 106.2, 107.4)):
        x0 = 70.0 + i * 0.6; x1 = 98.0 - i * 1.0
        y = yy + oy
        n = 9
        for k in range(n):
            xx = x0 + (x1 - x0) * k / (n - 1) + ox
            PX(xx, y, 2.5, 0.8, SW_L if (k + i) % 3 else SW_HI)
    # touchpad
    P([(72.0 + ox, 108.4 + oy), (80.0 + ox, 108.0 + oy), (80.6 + ox, 109.2 + oy), (72.6 + ox, 109.6 + oy)], SW_D)
    # lid (tilted away from the user, back panel toward viewer)
    P([(92.6 + ox, 103.0 + oy), (99.2 + ox, 78.0 + oy), (108.6 + ox, 79.2 + oy),
       (104.6 + ox, 104.8 + oy)], SW_DD)
    P([(94.2 + ox, 102.0 + oy), (100.0 + ox, 79.8 + oy), (107.0 + ox, 80.7 + oy),
       (103.2 + ox, 103.0 + oy)], PHONE)
    # back panel highlight + logo dot
    LN([(101.0 + ox, 82.0 + oy), (103.8 + ox, 98.0 + oy)], 0.9, PHONE_HI)
    E(103.6 + ox, 92.2 + oy, 1.3, 1.3, PHONE_HI)
    # visible screen edge (facing the character) with UI glow
    P([(93.0 + ox, 102.0 + oy), (99.2 + ox, 79.2 + oy), (101.0 + ox, 79.5 + oy),
       (94.8 + ox, 102.6 + oy)], SCREEN_D)
    if glow:
        P([(93.9 + ox, 99.6 + oy), (98.4 + ox, 82.0 + oy), (99.5 + ox, 82.1 + oy),
           (95.0 + ox, 100.0 + oy)], SCREEN)
        LN([(95.2 + ox, 96.6 + oy), (97.8 + ox, 85.0 + oy)], 0.8, SCREEN_L)
        PX(96.6 + ox, 88.0 + oy, 1.8, 1.2, CODE)
        PX(95.8 + ox, 92.0 + oy, 1.8, 1.2, SCREEN_L)
    # hinge
    RR(91.6 + ox, 101.6 + oy, 105.4 + ox, 104.6 + oy, 1.0, SW_DD)
    LN([(93.0 + ox, 102.6 + oy), (104.2 + ox, 103.2 + oy)], 0.9, SW)

def kent_work():
    frames = []
    specs = [
        # (bob, head_dy, expr, near_dy, far_dy, txt)
        (0.0, 0.0, "neutral", 0.0, 0.0, 0.0),
        (0.0, 0.0, "neutral", -1.2, 0.2, 0.6),
        (0.0, 0.0, "neutral", 0.4, -1.2, -0.4),
        (-1.0, 0.0, "neutral", 0.0, 0.2, 0.0),
        (0.0, 1.0, "thoughtful", None, 0.0, 0.0),
        (0.0, 0.0, "closed", 0.5, 0.5, 0.0),
    ]
    for f, (bob, hdy, expr, ndy, fdy, hs) in enumerate(specs):
        def arm_f(bob=bob, ndy=ndy, fdy=fdy, hs=hs, f=f):
            if f == 4:
                arm_chain((57.0, 96.0 + bob), (72.0, 103.0 + bob), (79.5, 86.0 + bob),
                          hand="fist", hand_off=0.0, hand_center=(82.5, 84.0 + bob))
            else:
                arm_chain((57.0, 96.0 + bob), (66.0, 106.0 + bob + hs * 0.2), (83.0, 102.0 + bob + ndy),
                          hand="flat", hand_dir=(0.92, 0.25 + hs * 0.15), hand_off=1.2, hand_scale=0.95)
        def mid_fn(bob=bob, fdy=fdy, hs=hs, f=f):
            draw_laptop_side(glow=(f != 5))
            arm_chain((55.5, 97.5 + bob), (70.0, 105.5 + bob + hs * 0.2), (87.0, 100.5 + bob + fdy),
                      near=False, hand="flat", hand_dir=(0.92, 0.25 + hs * 0.15), hand_off=1.2, hand_scale=0.9)
        frames.append(render_sit(sit_y=24.0, bob=bob, head_dx=2.5, head_dy=2.5 + hdy, expr=expr, look=0,
                                 hair_sway=hs * 0.4, near_arm_fn=arm_f, mid_fn=mid_fn))
    return frames

# ============================================================
#  EMOTION BUSTS
# ============================================================
def draw_bust_body(ty=15.0):
    """Shoulders + extended chest for emotion portraits (with collar drawn separately on top)."""
    # silhouette
    P([(45, 86), (82, 86), (90, 94), (93, 105), (92, 117), (88, 125), (36, 125),
       (32, 118), (32, 105), (36, 94)], SW_DD)
    P([(46, 88), (81, 88), (88, 96), (91, 106), (90, 117), (86.4, 123.2), (37.6, 123.2),
       (34, 117), (34, 106), (38, 96)], SW)
    # back shade
    P([(46, 88), (38, 96), (34, 106), (34, 117), (37.6, 123.2), (46, 123.2), (43, 112),
       (44, 98)], SW_D)
    # front rim light
    LN([(82.4, 89.4), (88.0, 97.0), (90.6, 106.0), (89.6, 117.0)], 1.6, SW_L)
    # knit ribs
    for idx, x in enumerate([42.0, 45.6, 49.2, 52.8, 56.4, 60.0, 63.6, 67.2, 70.8, 74.4, 78.0, 81.6, 85.0]):
        bow = 1.2 * ((x - 62) / 25.0)
        pts = [(x - bow * 0.2, 96.0), (x + bow * 0.4, 106.0), (x + bow * 0.8, 115.0), (x + bow, 123.2)]
        lit = x >= 52
        LN(pts, 1.1, SW_DD)
        if lit:
            col = SW_HI if idx in (6, 8, 10, 11) else SW_L
            LN([(px + 1.6, py) for px, py in pts], 1.2, col)
            if idx in (8, 11):
                LN([(px + 2.1, py) for px, py in pts], 0.75, SW_RIB)
        elif idx % 2 == 0:
            LN([(px + 1.5, py) for px, py in pts], 1.1, SW)
    # shoulder light
    LN([(52.0, 90.2), (62.0, 91.0), (74.0, 93.2)], 1.2, SW_L)
    LN([(58.0, 87.0), (72.0, 88.0), (82.0, 90.8)], 1.1, SW_L)

def emotion_frame(expr="neutral", extras=None):
    """128x128 bust portrait in the new side style."""
    global hi, d, TX, TY
    hi = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    d = ImageDraw.Draw(hi)
    TX = TY = 0.0
    draw_bust_body()
    hl = head_layer(expr=expr, dx=0.0, dy=15.0, look=0)
    hi.alpha_composite(hl)
    TX, TY = 0.0, 15.0
    draw_collar()
    TX, TY = 0.0, 0.0
    img = outline(pixelate(hi))
    if extras:
        for item, ex, ey in extras:
            paste1x(img, item, ex, ey)
    return img

def kent_emotions():
    heart = legacy.make_heart()
    anger = legacy.make_anger()
    spec = {
        "neutral": ("neutral", None),
        "joy": ("joy", None),
        "smile_closed": ("smile_closed", None),
        "sad": ("sad", None),
        "annoyed": ("annoyed", [(anger, 98, 14)]),
        "surprised": ("surprised", None),
        "shy": ("shy", None),
        "sleepy": ("sleepy", None),
        "thoughtful": ("thoughtful", None),
        "in_love": ("in_love", [(heart, 8, 16), (heart, 100, 24)]),
    }
    return {name: emotion_frame(expr, extras) for name, (expr, extras) in spec.items()}

# ============================================================
#  ACTIONS
# ============================================================
def _greet_frames():
    frames = []
    wigs = [0, 2.5, 4.0, 2.0, -0.5, -2.0]
    bobs = [0, -1, -1, 0, -1, -1]
    exprs = ["smile", "joy", "joy", "joy", "happy", "smile"]
    for i in range(6):
        w = wigs[i]; bob = bobs[i]
        def arm_f(w=w, bob=bob):
            arm_chain((57.0, 72.0 + bob), (75.0 + w * 0.25, 80.0 + bob), (99.0 + w, 58.0 + bob + abs(w) * 0.3),
                      hand="open", hand_dir=(0.35 + w * 0.04, -0.93), hand_off=2.4)
        frames.append(render_standing(dy=bob, expr=exprs[i], look=1, hair_sway=w * 0.22, arm_fn=arm_f))
    return frames

def _thumbs_frames():
    frames = []
    specs = [(0, ""), (0, "smile"), (-1, "joy"), (0, "happy")]
    for i, (bob, expr) in enumerate(specs):
        lift = [0.0, 1.5, 2.5, 1.5][i]
        frames.append(render_standing(dy=bob, expr=expr, look=1, hair_sway=[0.0, 0.2, 0.4, 0.2][i],
                                      arm_fn=pose_thumb(bob=bob, lift=lift)))
    return frames

def _drink_tea_frames():
    cup = legacy.make_cup()
    specs = [
        # cup(x,y), hand(x,y), elbow, wrist, expr, dy, head_dy, steam
        ((66, 70), (76, 88), (64, 86), (71, 86), "neutral", 0, 0, False),
        ((70, 58), (80, 78), (65, 86), (75, 74), "neutral", 0, 0, True),
        ((75, 44), (84, 63), (65, 85), (79, 62), "closed", 0, 0, True),
        ((77, 41), (86, 60), (65, 84), (80, 59), "closed", -1, 0, True),
        ((71, 56), (81, 76), (65, 85), (76, 73), "smile_closed", 0, 0, True),
        ((67, 68), (77, 86), (64, 86), (72, 85), "happy", 0, 0, False),
    ]
    frames = []
    for i, (cxy, hxy, elbow, wrist, expr, dy, hdy, steam) in enumerate(specs):
        cx, cy = cxy
        def arm_f(cx=cx, cy=cy, hxy=hxy, elbow=elbow, wrist=wrist, steam=steam, i=i):
            stamp_hi(cup, cx, cy)
            arm_chain((57.0, 72.0), elbow, wrist, hand_off=0.0, hand_center=hxy, hand_scale=0.95)
        def overlay(img, d1, cx=cx, cy=cy, steam=steam, i=i):
            if not steam:
                return
            t = i % 3
            for k, (ox, oy, rr) in enumerate([(15, -5, 2.2), (19, -11, 2.8), (15, -18, 2.0), (22, -23, 1.7)]):
                sx = cx + ox + (k % 2) * 1.2 + t * 0.6
                sy = cy + oy - t * 1.2
                d1.ellipse([sx - rr, sy - rr, sx + rr, sy + rr], fill=(244, 240, 232, 255))
        frames.append(render_standing(dy=dy, expr=expr, look=0, hair_sway=[0, 0.2, 0.4, 0.5, 0.3, 0.1][i],
                                      arm_fn=arm_f, overlay_after=overlay, head_dy=hdy))
    return frames

def _hold_phone_frames():
    phone = legacy.make_smartphone()
    frames = []
    for i in range(4):
        dy = [0, 1, 0, 1][i]
        py = 62 + dy
        expr = "neutral" if i != 2 else "smile_closed"
        def arm_f(py=py, i=i):
            stamp_hi(phone, 74.0, py)
            arm_chain((57.0, 72.0), (64.5, 85.0), (71.5, 86.0), hand_off=2.0,
                      hand="fist", hand_center=(77.0, py + 36.0))
        frames.append(render_standing(expr=expr, look=0, hair_sway=[0.0, 0.2, 0.3, 0.1][i],
                                      arm_fn=arm_f, head_dy=0 if i % 2 == 0 else 1))
    return frames

def _look_user_frames():
    frames = []
    specs = [(0, "neutral", 0, 0.0), (0, "smile_closed", 0, 0.25), (-1, "neutral", 1, 0.1), (0, "smile_closed", 1, -0.2)]
    for i, (bob, expr, look, sway) in enumerate(specs):
        w = i * 0.8
        def arm_f(bob=bob, w=w):
            arm_chain((57.0, 72.0 + bob), (72.0 + w * 0.3, 79.0 + bob), (85.5 + w, 53.0 + bob),
                      hand="flat", hand_dir=(0.15, -0.99), hand_off=2.2, hand_scale=0.92)
        frames.append(render_standing(dy=bob, expr=expr, look=look, hair_sway=sway, arm_fn=arm_f,
                                      head_dy=0 if i % 2 == 0 else 1))
    return frames

def _question_frames():
    q = legacy.make_question()
    frames = []
    dys = [0, -2, -1, 0]
    for i in range(4):
        dyb = [0, -1, -1, 0][i]
        qd = dys[i]
        expr = ["surprised", "thoughtful", "neutral", "surprised"][i]
        def arm_f(dyb=dyb):
            arm_chain((57.0, 72.0 + dyb), (66.0, 83.0 + dyb), (80.0, 75.0 + dyb),
                      hand="palm_up", hand_dir=(0.85, -0.5), hand_off=2.6)
        def far_f(dyb=dyb):
            arm_chain((56.0, 73.0 + dyb), (69.0, 80.0 + dyb), (82.0, 72.0 + dyb), near=False,
                      cols=(SW_DD, SW_D, SW, SW_L), hand="palm_up", hand_dir=(0.85, -0.5), hand_off=2.6)
        def overlay(img, d1, qd=qd):
            paste1x(img, q, 100, 14 + qd)
        frames.append(render_standing(dy=dyb, expr=expr, look=1, hair_sway=[0.0, 0.2, 0.0, -0.2][i],
                                      arm_fn=arm_f, far_arm_fn=far_f, overlay_after=overlay,
                                      head_dy=0.0))
    return frames

def _cover_face_frames():
    frames = []
    specs = [
        # (dy, peek, expr, shift_x, near_y, far_y)
        (0, False, "shy", 0.0, 0.0, 0.0),
        (1, False, "shy", 0.0, 1.0, 0.8),
        (1, True, "neutral", 0.5, 15.0, 14.0),
        (0, False, "shy", 0.0, 0.0, 0.0),
    ]
    for i, (bob, peek, expr, sx, ny, fy) in enumerate(specs):
        def near_f(bob=bob, peek=peek, ny=ny):
            if peek:
                arm_chain((57.0, 72.0 + bob), (62.0, 84.0 + bob), (72.0, 82.0 + bob), hand_off=0.0,
                          hand="flat", hand_dir=(0.1, -0.99), hand_center=(83.0, 66.0 + bob))
            else:
                arm_chain((57.0, 72.0 + bob), (78.0, 83.0 + bob), (85.0, 62.0 + bob + ny),
                          hand_off=0.0, hand="flat", hand_dir=(0.12, -0.99), hand_center=(88.5, 54.0 + bob + ny))
        def far_f(bob=bob, peek=peek, fy=fy):
            if peek:
                arm_chain((56.0, 73.0 + bob), (66.0, 82.0 + bob), (73.0, 82.0 + bob), near=False,
                          hand_off=0.0, hand="flat", hand_dir=(-0.2, -0.98), hand_center=(80.0, 69.0 + bob))
            else:
                arm_chain((56.0, 73.0 + bob), (72.0, 82.0 + bob), (82.0, 62.0 + bob + fy), near=False,
                          hand_off=0.0, hand="flat", hand_dir=(-0.15, -0.99), hand_center=(85.0, 55.5 + bob + fy))
        frames.append(render_standing(dy=bob, dx=sx, expr=expr, look=0, hair_sway=[0.0, 0.2, 0.0, 0.1][i],
                                      arm_fn=near_f, far_arm_fn=far_f,
                                      head_dy=0.0 if i != 2 else -1.0))
    return frames

def _happy_frame(i):
    bobs = [0, -1, -1, 0]
    tucks = [0.0, 2.0, 3.0, 1.0]
    ups = [0.0, 2.0, 3.5, 2.0]
    bob, t, up = bobs[i], tucks[i], ups[i]
    lk = legs_pose(bob=bob, lift_n=t * 0.7 + (1.0 if t > 0 else 0), lift_f=t * 0.5 + (1.0 if t > 0 else 0),
                   stride_n=-1.0 - 0.5 * t, stride_f=1.0 + 0.5 * t)
    if t > 0:
        lk["near_knee"] = (lk["near_knee"][0] + 1.5, lk["near_knee"][1] - 2.0)
        lk["far_knee"] = (lk["far_knee"][0] + 1.0, lk["far_knee"][1] - 1.5)
    def arm_fn(bob=bob, up=up):
        arm_chain((57.0, 72.0 + bob), (74.0, 71.0 + bob - up * 0.4), (97.0, 52.0 + bob - up),
                  hand="open", hand_dir=(0.36, -0.93), hand_off=2.6)
    def far_fn(bob=bob, up=up):
        arm_chain((56.0, 73.0 + bob), (74.0, 64.0 + bob - up * 0.3), (99.0, 41.0 + bob - up * 1.0),
                  near=False, cols=(SW_DD, SW_D, SW, SW_L), hand="open", hand_dir=(0.3, -0.95), hand_off=2.4)
    return render_standing(dy=bob, expr="joy" if i % 2 == 0 else "happy", look=1,
                           hair_sway=[0.0, 0.5, 0.8, 0.4][i], arm_fn=arm_fn, far_arm_fn=far_fn, leg_kwargs=lk)

def _rejoice_frames():
    return [_happy_frame(i) for i in [0, 1, 2, 3, 2, 1]]

def _shrug_frames():
    frames = []
    for i in range(4):
        bob = [0, -1, -1, 0][i]
        w = [0.0, 1.5, 2.0, 0.5][i]
        expr = ["thoughtful", "shy", "thoughtful", "neutral"][i]
        def arm_f(bob=bob, w=w):
            arm_chain((57.0, 72.0 + bob), (69.0 - w * 0.3, 80.0 + bob), (83.0 + w, 75.0 + bob - w * 0.4),
                      hand="palm_up", hand_dir=(0.85, -0.5), hand_off=2.4)
        def far_f(bob=bob, w=w):
            arm_chain((56.0, 73.0 + bob), (68.0 - w * 0.3, 80.5 + bob), (82.0 + w, 72.5 + bob - w * 0.3), near=False,
                      cols=(SW_DD, SW_D, SW, SW_L), hand="palm_up", hand_dir=(0.85, -0.5), hand_off=2.4)
        frames.append(render_standing(dy=bob, expr=expr, look=1, hair_sway=[0.0, 0.3, 0.2, -0.2][i],
                                      arm_fn=arm_f, far_arm_fn=far_f, head_dy=0.0))
    return frames

def _sit_phone_frames():
    phone = legacy.make_smartphone()
    frames = []
    for i in range(4):
        bob = [0, -1, 0, -1][i]
        py = 74 + (i % 2)
        expr = "neutral" if i != 2 else "smile_closed"
        def near_arm(bob=bob, py=py):
            stamp_hi(phone, 74.0, py)
            arm_chain((57.0, 96.5 + bob), (67.0, 104.5 + bob), (76.0, 104.0 + bob), hand_off=2.0,
                      hand="fist", hand_center=(79.0, py + 32.0))
        def far_arm(bob=bob):
            arm_chain((56.0, 97.5 + bob), (67.0, 103.5 + bob), (80.0, 102.0 + bob), near=False,
                      hand="fist", hand_off=0.0, hand_center=(82.5, 102.5 + bob))
        frames.append(render_sit(bob=bob, expr=expr, look=0 if i % 2 == 0 else 1,
                                 hair_sway=[0.0, 0.2, 0.0, -0.1][i], near_arm_fn=near_arm, far_arm_fn=far_arm))
    return frames

ACTIONS_NEW = [
    ("greet", "Приветствие рукой", _greet_frames),
    ("thumbs_up", "Большой палец вверх", _thumbs_frames),
    ("drink_tea", "Пьёт чай из кружки", _drink_tea_frames),
    ("hold_phone", "Держит телефон", _hold_phone_frames),
    ("look_at_user", "Смотрит на пользователя, рука у лица", _look_user_frames),
    ("question", "Вопросительный жест", _question_frames),
    ("cover_face", "Закрывает лицо руками", _cover_face_frames),
    ("rejoice", "Радуется", _rejoice_frames),
    ("shrug", "Пожимает плечами", _shrug_frames),
    ("sit_with_phone", "Сидит с телефоном", _sit_phone_frames),
]

# ============================================================
#  PUBLIC INTERFACE (same names as the original companion_art)
# ============================================================
def frames_idle():
    return kent_idle()

def frames_walk():
    return kent_walk()

def frames_run():
    return kent_run()

def frames_sitting():
    return kent_sit()

def frames_working():
    return kent_work()

def frames_sleep():
    return kent_sleep()

def frames_lying_open():
    return kent_lying_open()

def turn_frames():
    return kent_turn()

def drink_frames(kind="beer"):
    return kent_drink(kind)

def angry_frames():
    return kent_angry()

def happy_frames():
    return kent_happy()

def begging_frames():
    return kent_begging()

def interacting_frames():
    return kent_interacting()

def emotions_frames():
    return kent_emotions()

ACTIONS = ACTIONS_NEW


def tray_icon() -> Image.Image:
    """32×32 tray/window icon built from the new side-profile head."""
    img = render_standing(expr="smile", look=1)
    # head + collar area, square crop so the face stays readable at 32 px
    crop = img.crop((26, 0, 102, 76)).resize((32, 32), Image.Resampling.NEAREST)
    # snap alpha to 0/255 (NEAREST keeps it binary already, but be explicit)
    px = crop.load()
    for yy in range(32):
        for xx in range(32):
            r, g, b, a = px[xx, yy]
            px[xx, yy] = (r, g, b, 255) if a >= 128 else (0, 0, 0, 0)
    return crop


def build_kent_game_sheets() -> dict[str, tuple[Image.Image, float]]:
    """In-game horizontal sprite sheets (128×128 frames, side view facing right)."""
    def strip(frames):
        out = Image.new("RGBA", (W * len(frames), H), (0, 0, 0, 0))
        for i, f in enumerate(frames):
            out.alpha_composite(f, (i * W, 0))
        return out

    sheets: dict[str, tuple[Image.Image, float]] = {
        "idle": (strip(frames_idle()), 4.0),
        "walk": (strip(frames_walk()), 10.0),
        "turn": (strip(turn_frames()), 8.0),
        "sit": (strip(frames_sitting()), 2.5),
        "sleeping": (strip(frames_sleep()), 2.2),
        "lying": (strip(frames_lying_open()), 1.6),
        "angry": (strip(angry_frames()), 7.0),
        "happy": (strip(happy_frames()), 6.0),
        "begging": (strip(begging_frames()), 4.5),
        "working": (strip(frames_working()), 3.6),
        "interacting": (strip(interacting_frames()), 5.0),
    }
    sheets["drink"] = (strip(drink_frames("beer")), 4.0)
    for kind in ("beer", "vodka", "cola", "water"):
        sheets[f"drink_{kind}"] = (strip(drink_frames(kind)), 4.0)
    return sheets
