"""Procedural side-profile sprite of Kent («Кент-алкаш») — one 128×128 RGBA frame.

The frame is a stylised 3/4 side view facing right, based on the user's reference photo:
voluminous ash-brown messy hair with a long fringe, calm downcast eye under a thick brow,
straight nose, light wispy moustache + sparse jaw/chin stubble, a chunky black ribbed
turtleneck, relaxed hand-in-pocket stance, dark trousers and dark sneakers with pale soles.

Frame conventions match the Companion pack:
  * 128×128 RGBA, transparent background, opaque pixels only (alpha 0/255);
  * facing right (mirror horizontally for the left-facing variant);
  * shared anchor — bottom-centre between the feet at (64, 124);
  * crisp 1px dark outline, fixed palette, no anti-aliasing.

Run from the repository root:
  python tools/kent_side_art.py                      # sprite + comparison sheet in docs/art/
  python tools/kent_side_art.py --no-compare         # only docs/art/kent_side_profile.png
  python tools/kent_side_art.py --out path.png --compare sheet.png
"""
from __future__ import annotations

import argparse
import math
import os

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEFAULT_OUT = os.path.join(ROOT, "docs", "art", "kent_side_profile.png")
DEFAULT_COMPARE = os.path.join(ROOT, "docs", "art", "kent_side_compare.png")
REFERENCE_PHOTO = os.path.join(ROOT, "docs", "art", "reference_kent_photo.jpg")
FRONT_REFERENCE = os.path.join(ROOT, "Assets", "Characters", "Companion", "Character", "idle", "idle_001.png")

W = H = 128
S = 4

# ---------- palette ----------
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
LIP = (190, 126, 112, 255)
LIP_L = (215, 150, 134, 255)
LIP_D = (134, 84, 76, 255)
MOUTH_D = (84, 50, 47, 255)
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
SOLE_FAR_HI = (154, 160, 177, 255)
SOLE_FAR_D = (98, 105, 125, 255)

# ---------- high-res helpers ----------
hi = None
d = None

def _s(v): return v * S
def E(cx, cy, rx, ry, fill):
    d.ellipse([_s(cx - rx), _s(cy - ry), _s(cx + rx), _s(cy + ry)], fill=fill)
def P(pts, fill):
    d.polygon([(_s(x), _s(y)) for x, y in pts], fill=fill)
def RR(x0, y0, x1, y1, r, fill):
    d.rounded_rectangle([_s(x0), _s(y0), _s(x1), _s(y1)], radius=_s(r), fill=fill)
def LN(pts, w, fill):
    pp = [(_s(x), _s(y)) for x, y in pts]
    d.line(pp, fill=fill, width=max(1, round(_s(w))), joint="curve")
    r = _s(w) / 2.0
    for x, y in pp:
        d.ellipse([x - r, y - r, x + r, y + r], fill=fill)

def C(px, py, c1x, c1y, c2x, c2y, ex, ey, n=30):
    out = []
    for i in range(n + 1):
        t = i / n
        a, b, c, e = (1 - t) ** 3, 3 * (1 - t) ** 2 * t, 3 * (1 - t) * t * t, t ** 3
        out.append((a * px + b * c1x + c * c2x + e * ex, a * py + b * c1y + c * c2y + e * ey))
    return out

def prof(n, vals):
    out = []
    m = len(vals) - 1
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
        tip_pt = (x1 + dx / ln * tip, y1 + dy / ln * tip)
        P(left + [tip_pt] + right[::-1], fill)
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
                # opaque majority: pick the most frequent colour even if it has no strict majority
                best = max(counts.items(), key=lambda kv: kv[1])
                op[x, y] = best[0]
    return out

def alpha_mask(layer, scale=S):
    a = layer.getchannel("A").load()
    mask = set()
    need = (scale * scale) // 2 + 1
    for y in range(H):
        for x in range(W):
            n = 0
            for j in range(scale):
                row = y * scale + j
                for i in range(scale):
                    if a[x * scale + i, row] > 0:
                        n += 1
            if n >= need:
                mask.add((x, y))
    return mask

# ---------- 1x pixel helpers ----------
def put(im, x, y, c, only=None, skip=None):
    x, y = int(round(x)), int(round(y))
    if 0 <= x < W and 0 <= y < H:
        if skip is not None and (x, y) in skip:
            return
        cur = im.getpixel((x, y))
        if cur[3] and (only is None or cur in only):
            im.putpixel((x, y), c)

def stroke(im, pts, c, r=0.55, only=None, taper=None, skip=None):
    n = len(pts)
    for i in range(n - 1):
        x0, y0 = pts[i]
        x1, y1 = pts[i + 1]
        dist = max(1.0, math.hypot(x1 - x0, y1 - y0))
        steps = max(1, int(dist * 2.5))
        for k in range(steps + 1):
            t = k / steps
            g = (i + t) / max(1, n - 1)
            rr = r
            if taper:
                rr *= taper[0] + (taper[1] - taper[0]) * g
            cx, cy = x0 + (x1 - x0) * t, y0 + (y1 - y0) * t
            rad = max(0.45, rr)
            for yy in range(int(math.floor(cy - rad)), int(math.ceil(cy + rad)) + 1):
                for xx in range(int(math.floor(cx - rad)), int(math.ceil(cx + rad)) + 1):
                    if (xx - cx) ** 2 + (yy - cy) ** 2 <= rad * rad + 0.15:
                        put(im, xx, yy, c, only, skip)

def dots(im, pts, c, only=None, skip=None):
    for x, y in pts:
        put(im, x, y, c, only, skip)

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

HAIR_COLS = {HAIR_DD, HAIR_D, HAIR, HAIR_L, HAIR_HI, HAIR_ASH}
FACE_COLS = {SKIN, SKIN_L, SKIN_SH, SKIN_SH2, NOSE_SH, EAR_IN, STUB_L, STUB, STUB_D, MUST_L, MUST_D, LIP, LIP_L, LIP_D, MOUTH_D, EYE_W}
SW_COLS = {SW_DD, SW_D, SW, SW_L, SW_HI, SW_RIB}
PANT_COLS = {PT_DD, PT_D, PT, PT_L, PT_HI}
SHOE_COLS = {SH_DD, SH_D, SH, SH_HI, LACE, LACE_D, SOLE_SH, SOLE, SOLE_HI, SOLE_FAR, SOLE_FAR_HI, SOLE_FAR_D}

ARM_MASK: set[tuple[int, int]] = set()

def shoe_shapes(ox, oy, c):
    """Chunky side-view sneaker pointing right; c = (deep, dark, base, hi, sole_dark, sole, sole_hi)."""
    dd, dk, base, hi, sd, so, sh = c
    # sole with a slight toe spring
    P([(41.0 + ox, 122.0 + oy), (60.0 + ox, 122.0 + oy), (76.0 + ox, 121.6 + oy),
       (83.5 + ox, 121.2 + oy), (86.0 + ox, 122.0 + oy), (85.6 + ox, 123.5 + oy),
       (83.4 + ox, 124.9 + oy), (44.6 + ox, 124.9 + oy), (41.8 + ox, 123.8 + oy),
       (40.6 + ox, 122.6 + oy)], sd)
    P([(41.8 + ox, 122.0 + oy), (60.0 + ox, 122.0 + oy), (76.0 + ox, 121.6 + oy),
       (83.2 + ox, 121.3 + oy), (85.0 + ox, 122.0 + oy), (84.6 + ox, 123.4 + oy),
       (82.8 + ox, 124.2 + oy), (45.2 + ox, 124.2 + oy), (42.6 + ox, 123.4 + oy)], so)
    LN([(44.0 + ox, 122.6 + oy), (62.0 + ox, 122.6 + oy), (77.0 + ox, 122.2 + oy)], 1.0, sh)
    # upper silhouette
    P([(42.8 + ox, 122.2 + oy), (44.2 + ox, 118.4 + oy), (48.0 + ox, 115.6 + oy),
       (53.4 + ox, 114.2 + oy), (60.5 + ox, 113.6 + oy), (67.0 + ox, 114.2 + oy),
       (73.0 + ox, 115.5 + oy), (79.2 + ox, 117.6 + oy), (83.8 + ox, 120.0 + oy),
       (85.4 + ox, 121.9 + oy), (83.0 + ox, 122.6 + oy), (44.0 + ox, 122.6 + oy)], dd)
    # main upper
    P([(44.0 + ox, 121.8 + oy), (45.2 + ox, 118.6 + oy), (48.6 + ox, 116.2 + oy),
       (53.6 + ox, 114.9 + oy), (60.5 + ox, 114.4 + oy), (66.6 + ox, 114.9 + oy),
       (72.4 + ox, 116.1 + oy), (78.4 + ox, 118.2 + oy), (82.8 + ox, 120.4 + oy),
       (84.2 + ox, 121.8 + oy), (82.2 + ox, 122.2 + oy), (45.0 + ox, 122.2 + oy)], base)
    # heel counter (dark)
    P([(44.0 + ox, 121.8 + oy), (45.2 + ox, 118.6 + oy), (48.6 + ox, 116.2 + oy),
       (52.0 + ox, 115.4 + oy), (52.8 + ox, 117.2 + oy), (49.2 + ox, 118.6 + oy),
       (48.4 + ox, 122.2 + oy), (45.0 + ox, 122.2 + oy)], dk)
    # tongue / throat (dark, laces on top)
    P([(53.8 + ox, 114.9 + oy), (60.5 + ox, 114.0 + oy), (66.6 + ox, 114.4 + oy),
       (72.6 + ox, 115.8 + oy), (71.6 + ox, 117.8 + oy), (65.0 + ox, 117.2 + oy),
       (56.8 + ox, 116.8 + oy)], dk)
    # toe cap (light)
    P([(74.4 + ox, 116.0 + oy), (79.0 + ox, 117.8 + oy), (83.0 + ox, 120.2 + oy),
       (84.6 + ox, 122.2 + oy), (79.0 + ox, 122.2 + oy), (76.2 + ox, 120.2 + oy),
       (72.0 + ox, 117.6 + oy)], hi)
    # side panel tab (subtle)
    P([(53.2 + ox, 118.2 + oy), (58.0 + ox, 119.2 + oy), (64.6 + ox, 119.2 + oy),
       (70.6 + ox, 118.0 + oy), (70.8 + ox, 119.2 + oy), (64.6 + ox, 120.4 + oy),
       (58.0 + ox, 120.4 + oy), (53.2 + ox, 119.4 + oy)], base)
    # ankle collar / tongue pad highlight
    E(57.2 + ox, 115.3 + oy, 3.6, 1.1, base)

# ============================================================
#  BASE
# ============================================================
def build_base():
    global hi, d, ARM_MASK
    hi = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    d = ImageDraw.Draw(hi)

    # ---------------- HAIR: BACK ----------------
    # rounded filler silhouette (keeps the mass continuous, no separate tentacles)
    E(57, 27, 26, 17, HAIR_D)
    E(42, 34, 12, 15, HAIR_D)
    E(44, 46, 11, 10, HAIR_D)
    E(72, 23, 12, 10, HAIR_D)
    E(57, 18, 20, 10, HAIR_D)

    # small nape tuft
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
    # tiny back flicks
    lock(C(32, 21.5, 30, 19.5, 28, 20.2, 26, 22.5), [1.7, 2.0, 1.6, 1.0, 0.5], HAIR_D, tip=0.8)
    lock(C(32, 47, 29.5, 49.5, 28, 52, 25.5, 54), [1.7, 2.0, 1.5, 0.9, 0.45], HAIR_D, tip=0.8)

    # top-left tuft (lit, sits over upper wave)
    lock(C(57, 14.5, 51, 9, 43, 9.8, 36, 16.5), [4.4, 5.0, 4.6, 3.6, 2.5, 1.5], HAIR, tip=1.8)
    lock(C(56, 12.8, 50.4, 8.4, 44.2, 8.8, 39.4, 13.6), [1.2, 1.6, 1.4, 1.1, 0.75, 0.4], HAIR_L)
    lock(C(52.6, 10.2, 49.4, 8.0, 46.2, 8.2, 43.4, 10.4), [0.5, 0.85, 0.7, 0.5, 0.3], HAIR_HI)
    # messy centre cowlick tuft
    lock(C(61, 11, 63, 7.2, 68, 6.0, 72, 9.2), [2.6, 3.0, 2.5, 1.6, 0.8], HAIR, tip=0.8)
    lock(C(62.6, 8.8, 64.4, 6.6, 67.6, 5.8, 70.2, 7.6), [0.6, 0.9, 0.75, 0.5, 0.3], HAIR_L)
    # extra tousled flicks (top-left, top-right, front-right crown)
    lock(C(50, 10.5, 47.5, 7.2, 44, 6.6, 41, 8.8), [1.7, 2.1, 1.8, 1.2, 0.6], HAIR, tip=1.0)
    lock(C(48.8, 9.2, 46.8, 7.0, 44.4, 7.0, 42.4, 8.2), [0.45, 0.75, 0.65, 0.4], HAIR_L)
    lock(C(74, 9.8, 77, 6.4, 81.5, 6.0, 85.5, 9.2), [1.8, 2.2, 1.8, 1.2, 0.6], HAIR, tip=1.0)
    lock(C(76.2, 8.8, 78.6, 6.8, 81.0, 6.8, 83.2, 8.4), [0.45, 0.75, 0.65, 0.4], HAIR_L)
    lock(C(81, 12.5, 85, 10.0, 89, 10.8, 91.5, 14.0), [1.6, 1.9, 1.6, 1.1, 0.55], HAIR, tip=0.8)

    # ---------------- FACE + EAR ----------------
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

    # forehead shadow under fringe
    P([(65, 26.2), (85, 24.5), (90, 29.5), (88.6, 32.0), (84, 31.0),
       (79, 31.4), (74, 30.2), (69, 31.4), (65, 30.2)], SKIN_SH)
    # jaw shading
    P([(65.3, 48.0), (68.2, 51.4), (72, 54.2), (76.5, 56.4), (81.5, 58.2),
       (86, 59.2), (89.4, 58.5), (88.4, 59.8), (85.5, 60.1), (80, 59.0),
       (73.8, 56.5), (68.8, 53.2), (64.8, 49.4)], SKIN_SH)
    # (cheek stays clean: only the nose bridge and forehead catch direct light)
    E(64.8, 48.2, 4.0, 5.2, SKIN_SH)            # side of face / ear base shade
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

    # ---------------- LEGS + SHOES ----------------
    # far leg (back leg, nearly vertical, slightly behind)
    LN([(62.2, 95.6), (59.6, 104.0), (55.2, 113.8)], 11.0, PT_DD)
    LN([(62.2, 95.6), (59.6, 104.0), (55.2, 113.8)], 9.2, PT_D)
    LN([(60.2, 96.4), (57.6, 103.6), (53.2, 112.6)], 3.8, PT)
    LN([(59.2, 97.2), (56.6, 103.6), (52.4, 111.6)], 1.4, PT_L)
    # far shoe (behind, mostly hidden, muted colors, shifted left 3px)
    shoe_shapes(-3.0, 0.0, (SH_DD, (24, 26, 36, 255), SH_D, SH, SOLE_FAR_D, SOLE_FAR, SOLE_FAR_HI))

    # near leg (front, slightly forward)
    LN([(57.2, 95.6), (60.2, 104.4), (61.8, 114.2)], 13.0, PT_DD)
    LN([(57.2, 95.6), (60.2, 104.4), (61.8, 114.2)], 11.0, PT)
    LN([(60.0, 96.2), (63.0, 104.3), (64.6, 113.4)], 4.1, PT_L)
    LN([(53.8, 97.0), (56.4, 104.4), (58.2, 113.0)], 2.8, PT_D)
    # near shoe (front, bright, shifted +3px)
    shoe_shapes(3.0, 0.0, (SH_DD, SH_D, SH, SH_HI, SOLE_SH, SOLE, SOLE_HI))

    # ---------------- TORSO (slimmer) ----------------
    P([(46, 65.5), (56, 62.8), (68, 63.6), (77.2, 66.2), (82.2, 71.6),
       (83.8, 78.8), (82.8, 86), (81.2, 92.0), (77.2, 94.8), (60, 95.2),
       (46, 94.4), (42.2, 91.8), (40.2, 85.5), (40.2, 77.0), (43.0, 69.6)], SW_DD)
    P([(46.9, 67), (56.4, 64.4), (68, 65.2), (76.5, 67.6), (81, 72.4),
       (82.4, 78.8), (81.4, 85.6), (79.8, 90.8), (76.0, 93.4), (60, 93.8),
       (46.4, 93.1), (43.4, 90.6), (41.8, 85.2), (41.8, 77.0), (44.4, 70.6)], SW)
    P([(46.9, 67), (44.4, 70.6), (41.8, 76.6), (41.9, 84.8), (43.4, 90.4),
       (46.4, 93.1), (52, 93.5), (48.2, 87.6), (47.2, 79), (49, 71)], SW_D)
    LN([(76.0, 67.4), (80.8, 72.4), (82.4, 78.6), (81.4, 85.0)], 1.8, SW_L)

    # ---------------- COLLAR ----------------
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
    LN([(50.2, 61.6), (55.2, 59.4), (61.0, 58.7), (67.0, 59.4), (73.4, 60.8), (78.8, 62.3), (81.8, 65.2)], 1.5, SW_L)

    # ---------------- NEAR ARM (separate hi-res layer, gives us an exact mask) ----------------
    arm_hi = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    old_d = d
    d = ImageDraw.Draw(arm_hi)
    # upper arm: shoulder (56.4,72.2) -> elbow (53.2,83.2)
    LN([(56.4, 72.2), (53.2, 83.2)], 13.2, SW_DD)
    LN([(56.4, 72.2), (53.2, 83.2)], 11.0, SW_D)
    LN([(57.5, 72.5), (54.3, 83.0)], 8.4, SW_L)
    LN([(59.0, 73.2), (56.2, 82.4)], 2.4, SW_HI)
    # elbow
    E(53.3, 83.4, 5.8, 4.9, SW_DD)
    E(53.3, 83.4, 4.6, 3.9, SW_L)
    E(54.4, 82.6, 2.4, 1.8, SW_HI)
    # forearm: elbow -> wrist (68.6,92.6)
    LN([(53.4, 83.6), (68.2, 92.6)], 12.4, SW_DD)
    LN([(53.4, 83.6), (68.2, 92.6)], 10.2, SW_D)
    LN([(54.4, 82.8), (67.6, 91.4)], 7.8, SW_L)
    LN([(55.8, 81.4), (67.0, 89.0)], 2.3, SW_HI)

    # hand emerging from cuff into front pocket
    hand_outer = [(67.2, 90.2), (71.4, 90.2), (75.0, 91.8), (77.2, 94.6), (77.6, 97.6),
                  (75.2, 100.4), (72.2, 100.0), (70.2, 97.8), (67.2, 95.0), (66.0, 92.8)]
    hand_inner = [(68.2, 91.2), (71.2, 91.2), (74.2, 92.6), (75.8, 95.0), (76.2, 97.4),
                  (74.4, 99.2), (72.6, 98.9), (71.4, 97.2), (68.6, 94.8), (67.6, 93.0)]
    P(hand_outer, OUT)
    P(hand_inner, SKIN)
    P([(72.0, 92.2), (74.4, 93.8), (76.0, 96.0), (76.2, 97.8), (74.6, 99.0), (73.4, 98.6),
       (73.6, 96.2), (71.8, 94.6), (70.2, 94.0)], SKIN_SH)
    P([(69.2, 92.0), (71.6, 92.0), (74.0, 93.0), (75.2, 94.4), (73.4, 94.0), (71.0, 93.4), (69.0, 93.0)], SKIN_L)

    # cuff band (after hand, so it overlaps the wrist)
    LN([(62.8, 94.7), (67.8, 86.0)], 10.2, SW_DD)
    LN([(62.8, 94.7), (67.8, 86.0)], 8.2, SW_D)
    LN([(62.8, 94.7), (67.8, 86.0)], 5.7, SW_L)
    LN([(63.2, 95.5), (68.4, 86.6)], 1.8, SW_HI)

    # pocket wedge covering lower hand (front hip)
    P([(70.0, 99.2), (73.6, 97.5), (77.3, 97.3), (78.5, 101.0), (74.2, 102.8),
       (70.6, 101.6)], PT_DD)
    P([(70.8, 99.4), (74.0, 97.9), (76.5, 97.8), (77.5, 100.7), (74.0, 102.0),
       (71.4, 101.0)], PT)
    P([(71.8, 99.2), (74.2, 98.1), (76.3, 98.1), (77.1, 100.5), (74.2, 101.5),
       (72.2, 100.7)], PT_L)

    d = old_d
    ARM_MASK = alpha_mask(arm_hi)
    hi.alpha_composite(arm_hi)

    # ---------------- FRONT HAIR ----------------
    # dark filler under front hair (forms grooves between locks)
    P([(40, 27), (42, 19), (49, 13), (58, 9), (68, 8.5), (78, 11.5), (86, 17.5),
       (90, 25), (88, 29.5), (84, 27), (79, 24), (73, 23.5), (67, 25.5),
       (63, 31), (58, 35), (52, 34.5), (45, 34)], HAIR_D)

    # crown lower / main front volume
    lock(C(55, 22, 62.5, 16, 73.5, 15.5, 84, 21), [5.0, 6.3, 6.4, 5.5, 4.4, 3.0, 1.5], HAIR, tip=2.0)
    # quiff on top (slightly lowered so the cowlick tuft breaks the silhouette)
    lock(C(56, 16.5, 63, 11.5, 74, 10.6, 85, 17.0), [4.6, 5.6, 5.4, 4.6, 3.6, 2.4, 1.3], HAIR, tip=1.8)
    # short wave joining the crown from the left
    lock(C(56, 16.5, 52, 13.5, 47, 14, 42, 19.5), [3.4, 4.2, 4.0, 3.0, 1.8, 0.9], HAIR, tip=1.5)
    # left-falling wave from the parting (breaks up the horizontal bands)
    lock(C(59, 21.0, 55.5, 25.5, 50, 29.5, 43, 31), [3.0, 3.8, 3.6, 2.8, 1.8, 0.9], HAIR, tip=1.4)
    lock(C(58, 20.2, 54.6, 24.6, 49.6, 28.0, 44.4, 29.6), [0.6, 0.9, 0.85, 0.6, 0.35], HAIR_L)

    # Fringe A: long outer sweep, tip curls down at right temple
    lock(C(66, 21, 78, 20.5, 88, 26, 93.5, 38.0), [4.2, 5.4, 5.8, 5.4, 4.4, 3.0, 1.7], HAIR, tip=2.2)
    # Fringe B: middle lock ends above the brow
    lock(C(60, 23, 70, 23.4, 78, 26.8, 82.2, 32.2), [3.6, 4.8, 5.0, 4.1, 2.7, 1.4], HAIR_D, tip=1.7)
    # Fringe C: short inner/temple lock
    lock(C(56.5, 26, 65, 28.6, 70.6, 32.2, 71.8, 36.8), [3.2, 4.2, 4.0, 3.0, 1.8, 0.95], HAIR_D, tip=1.5)
    # Sideburn in front of ear
    lock(C(60, 33, 64, 37, 65, 43, 62.5, 48.5), [2.7, 3.6, 3.5, 2.5, 1.4], HAIR_D, tip=1.3)

    # --- hair light ribbons (hi-res), short broken accents ---
    # quiff: two separate accents
    lock(C(57.8, 14.4, 59.6, 12.2, 62.4, 10.4, 65.6, 10.2), [0.8, 1.35, 1.35, 1.0, 0.55], HAIR_L, tip=0.6)
    lock(C(72.4, 10.2, 74.6, 10.6, 78.2, 11.8, 80.0, 13.8), [0.75, 1.15, 1.05, 0.75, 0.4], HAIR_L, tip=0.6)
    lock(C(61.4, 11.0, 62.8, 10.5, 65.0, 10.1, 66.8, 10.2), [0.55, 0.75, 0.6, 0.4], HAIR_HI)
    # crown lower: left accent only + tiny right fleck
    lock(C(57.6, 19.6, 59.8, 17.2, 63.8, 15.4, 67.2, 15.2), [0.7, 1.2, 1.2, 0.85, 0.4], HAIR_L, tip=0.6)
    lock(C(75.8, 16.0, 77.4, 16.6, 79.8, 17.6, 81.8, 19.2), [0.65, 0.95, 0.8, 0.45], HAIR_L, tip=0.5)
    # top-left tuft highlight
    lock(C(55, 11.8, 50.4, 8.0, 45, 9.2, 40.6, 13.4), [0.7, 1.05, 0.95, 0.7, 0.4], HAIR_L, tip=0.5)
    # fringe A: highlight ridge upper half, plus small shine
    lock(C(69, 19.8, 77, 19.2, 85.6, 23.8, 90.6, 31.4), [0.85, 1.3, 1.5, 1.3, 1.0, 0.6, 0.35], HAIR_L)
    lock(C(78.6, 20.2, 83.6, 22.4, 87.6, 26.8, 90.0, 30.6), [0.65, 0.95, 0.85, 0.6, 0.35], HAIR_HI)
    # fringe B: narrow highlight on left half
    lock(C(61.8, 22.0, 66.8, 21.8, 72.0, 22.9, 75.6, 24.8), [0.65, 0.95, 1.0, 0.8, 0.45], HAIR, tip=0.6)
    lock(C(66, 22.4, 69.2, 22.8, 72.7, 23.9, 75.0, 25.2), [0.5, 0.65, 0.55, 0.35], HAIR_L)
    # fringe C
    lock(C(57.8, 25.4, 64.2, 27.8, 69.2, 31.6, 70.8, 35.6), [0.6, 0.85, 0.8, 0.6, 0.35], HAIR)
    # sideburn
    lock(C(61, 34.4, 64.0, 38.2, 64.4, 43.2, 63.2, 46.8), [0.55, 0.75, 0.7, 0.5, 0.3], HAIR)

    # dark groove accents between front locks
    lock(C(58.6, 23.2, 64, 19.6, 71.6, 18.8, 79.0, 22.6), [0.3, 0.5, 0.5, 0.4, 0.25], HAIR_DD)
    lock(C(61.2, 22.6, 57.6, 27.2, 52.0, 31.4, 45.2, 33.0), [0.25, 0.45, 0.4, 0.3, 0.2], HAIR_DD)
    lock(C(63.4, 25.4, 70.6, 25.4, 77.4, 28.6, 81.0, 33.6), [0.25, 0.45, 0.45, 0.35, 0.25], HAIR_DD)
    lock(C(59.4, 30.2, 64.6, 31.8, 68.6, 35.2, 70.6, 38.4), [0.25, 0.45, 0.4, 0.3, 0.2], HAIR_DD)
    lock(C(77.4, 18.6, 83.6, 21.4, 88.0, 26.8, 91.2, 34.0), [0.25, 0.45, 0.45, 0.35, 0.25], HAIR_DD)
    lock(C(62.2, 36.6, 63.2, 39.0, 64.0, 43.4, 63.4, 46.0), [0.25, 0.4, 0.35, 0.25, 0.2], HAIR_DD)

    base = pixelate(hi)
    return base

# ============================================================
#  1x DETAILS
# ============================================================
def detail_face(im):
    # ear inner lines
    stroke(im, [(53.8, 39.8), (52.4, 43.0), (52.8, 46.6), (54.2, 49.2)], SKIN_L, 0.58, FACE_COLS)
    stroke(im, [(55.6, 40.2), (58.0, 42.4), (58.6, 45.2), (56.8, 48.0), (55.2, 49.0)], SKIN_SH2, 0.58, FACE_COLS)
    stroke(im, [(56.2, 43.0), (57.2, 44.8), (56.8, 46.6)], EAR_IN, 0.55, FACE_COLS)
    dots(im, [(53.4, 48.0), (54.2, 48.6)], SKIN_SH, FACE_COLS)

    # eyebrow: thick, calm, sitting close above the eye
    dots(im, [(78, 35), (79, 35), (80, 35), (81, 35), (82, 35), (83, 35), (84, 35)], BROW, FACE_COLS)
    dots(im, [(76, 36), (77, 36), (78, 36), (79, 36), (80, 36), (81, 36), (82, 36), (83, 36),
              (84, 36), (85, 36), (86, 36), (75, 37), (87, 37)], BROW, FACE_COLS)

    # eye: calm, downcast; lash line + brown iris + tiny sclera corners
    dots(im, [(81, 39), (82, 39), (83, 39), (84, 39), (85, 39), (86, 39), (87, 39),
              (80, 40), (88, 40)], EYE_D, FACE_COLS)
    # row 40
    dots(im, [(81, 40), (87, 40)], EYE_W, FACE_COLS)
    dots(im, [(82, 40), (83, 40), (86, 40)], EYE_IRIS, FACE_COLS)
    dots(im, [(84, 40), (85, 40)], EYE_D, FACE_COLS)
    # row 41
    dots(im, [(81, 41), (87, 41)], EYE_W, FACE_COLS)
    dots(im, [(82, 41), (86, 41)], EYE_IRIS, FACE_COLS)
    dots(im, [(84, 41), (85, 41)], EYE_D, FACE_COLS)
    dots(im, [(83, 41)], SKIN_L, FACE_COLS)                  # pin-point glint
    # row 42: lower iris edge
    dots(im, [(83, 42), (86, 42)], EYE_IRIS, FACE_COLS)
    dots(im, [(84, 42), (85, 42)], EYE_D, FACE_COLS)

    # nose details
    dots(im, [(90, 47), (91, 47), (91, 48)], EAR_IN, FACE_COLS)
    stroke(im, [(88.4, 44.2), (88.8, 45.8), (89.7, 47.2)], SKIN_SH2, 0.5, FACE_COLS)
    dots(im, [(94, 46), (95, 46)], SKIN_L, FACE_COLS)
    dots(im, [(93, 47), (94, 47)], NOSE_SH, FACE_COLS)

    # ===== light wispy moustache =====
    # pale stray hairs on top
    dots(im, [(84, 49), (86, 49), (89, 49), (92, 49), (94, 49)], MUST_L, FACE_COLS)
    # main airy band above upper lip
    main = [(84, 50, MUST_L), (85, 50, MUST_D), (86, 50, MUST_L), (87, 50, MUST_D),
            (88, 50, MUST_D), (89, 50, MUST_L), (90, 50, MUST_D), (91, 50, MUST_L),
            (92, 50, MUST_D), (93, 50, MUST_L), (94, 50, MUST_D), (95, 50, MUST_L)]
    for x, y, c in main:
        dots(im, [(x, y)], c, FACE_COLS)
    # drooping left corner + sparse underside
    dots(im, [(82, 51), (83, 51), (83, 52), (84, 52), (85, 51)], MUST_D, FACE_COLS)
    dots(im, [(81, 50), (82, 50), (84, 49)], MUST_L, FACE_COLS)
    dots(im, [(86, 51), (87, 51), (90, 51), (93, 51)], MUST_L, FACE_COLS)
    dots(im, [(82, 52)], MUST_L, FACE_COLS)

    # upper lip / mouth / lower lip
    dots(im, [(88, 51), (89, 51), (91, 51), (92, 51)], LIP, FACE_COLS)
    stroke(im, [(84.4, 52.2), (87.4, 52.0), (90.6, 52.3), (93.6, 52.1)], MOUTH_D, 0.56, FACE_COLS)
    dots(im, [(88, 53), (89, 53), (91, 53), (92, 53), (93, 53)], LIP_L, FACE_COLS)
    dots(im, [(89, 54), (90, 54), (91, 54)], LIP, FACE_COLS)
    dots(im, [(84, 51), (84, 52), (85, 53)], LIP_D, FACE_COLS)

    # ===== light stubble: only along the jaw & chin =====
    dots(im, [(70, 53), (73, 55), (76, 56), (79, 58), (82, 58), (85, 59),
              (88, 60), (90, 58), (80, 59), (86, 59)], STUB_L, FACE_COLS)
    dots(im, [(74, 56), (78, 57), (83, 59), (86, 60), (89, 59), (72, 54),
              (87, 57)], STUB, FACE_COLS)
    dots(im, [(85, 60), (88, 61), (90, 59)], STUB_D, FACE_COLS)
    # soul patch hint under lower lip
    dots(im, [(88, 55), (88, 56), (89, 55)], STUB, FACE_COLS)
    dots(im, [(87, 55), (89, 56)], STUB_L, FACE_COLS)
    # a touch more scruff along the jawline and chin (kept on the edge, not on the cheek)
    dots(im, [(67, 52), (69, 54), (71, 54), (72, 56), (75, 57), (77, 58),
              (80, 58), (81, 59), (84, 60), (87, 60), (89, 61), (90, 58)], STUB_L, FACE_COLS)
    dots(im, [(68, 53), (74, 57), (76, 58), (80, 60), (82, 60), (84, 59),
              (86, 61), (88, 60), (90, 60), (73, 54)], STUB, FACE_COLS)
    dots(im, [(83, 60), (86, 61), (88, 61), (90, 59), (87, 59)], STUB_D, FACE_COLS)

def detail_collar(im):
    sk = ARM_MASK
    stroke(im, [(50.2, 61.6), (55.2, 59.4), (61.0, 58.7), (67.0, 59.4), (73.4, 60.8), (78.8, 62.3), (81.8, 65.2)], SW_L, 0.72, SW_COLS, skip=sk)
    stroke(im, [(51.6, 60.5), (56, 59.1), (60.6, 58.8)], SW_HI, 0.5, SW_COLS, skip=sk)
    stroke(im, [(73.4, 60.9), (77.8, 62.3), (80.6, 64.0)], SW_HI, 0.5, SW_COLS, skip=sk)
    # roll fold
    stroke(im, [(48.4, 67.6), (52.8, 69.2), (59.0, 69.8), (66, 70.2), (73.0, 69.4), (79.2, 67.6), (82.2, 67.0)], SW_DD, 0.64, SW_COLS, skip=sk)
    stroke(im, [(51.4, 70.2), (58.0, 70.8), (65, 71.2), (72.6, 70.4), (78.8, 68.8)], SW, 0.5, SW_COLS, skip=sk)
    # bottom shadow
    stroke(im, [(48.8, 72.8), (55.4, 74.6), (66, 75.3), (75.4, 74.8), (80.8, 73.4)], SW_DD, 0.66, SW_COLS, skip=sk)

    tops = [(50.2, 61.6), (53.5, 60.1), (56.9, 59.3), (60.4, 59.0), (63.9, 59.1),
            (67.4, 59.5), (70.8, 60.1), (74.2, 60.9), (77.3, 61.9), (80.0, 63.3), (82.0, 65.2)]
    bots = [(49.2, 72.6), (52.4, 73.8), (55.8, 74.6), (59.2, 75.1), (62.6, 75.4),
            (66.0, 75.5), (69.4, 75.5), (72.8, 75.3), (76.0, 74.8), (79.0, 73.8), (81.6, 72.0)]
    for i, ((tx, ty), (bx, by)) in enumerate(zip(tops, bots)):
        if (int(round((tx + bx) / 2)), int(round((ty + by) / 2))) in sk:
            continue
        mx, my = (tx + bx) / 2, (ty + by) / 2
        stroke(im, [(tx, ty), (mx, my), (bx, by)], SW_DD, 0.56, SW_COLS, skip=sk)
        if i >= 2:
            col = SW_HI if i in (4, 5, 6, 7) else SW_L
            stroke(im, [(tx + 1.5, ty + 1.2), (mx + 1.5, my), (bx + 1.4, by - 1.5)], col, 0.6, SW_COLS, skip=sk)

def detail_sweater(im):
    sk = ARM_MASK
    rib_x = [43.2, 46.6, 50.0, 53.4, 56.8, 60.2, 63.6, 67.0, 70.4, 73.8, 77.2, 80.2]
    for idx, x in enumerate(rib_x):
        bow = -1.5 * ((x - 61) / 24.0)
        pts = [(x + bow * 0.15, 74.8), (x + bow * 0.5, 80), (x + bow * 0.8, 86.5), (x + bow, 92.8)]
        lit = x >= 56
        stroke(im, pts, SW_DD if lit else SW_D, 0.58, SW_COLS, skip=sk)
        if lit:
            col = SW_HI if x in (67.0, 70.4, 77.2, 80.2) else SW_L
            stroke(im, [(px + 1.65, py) for px, py in pts], col, 0.64, SW_COLS, skip=sk)
            if x in (70.4, 77.2):
                stroke(im, [(px + 2.1, py) for px, py in pts], SW_RIB, 0.4, SW_COLS, skip=sk)
        elif idx % 2 == 0:
            stroke(im, [(px + 1.5, py) for px, py in pts], SW, 0.64, SW_COLS, skip=sk)
    # shoulder / chest light
    stroke(im, [(76.0, 67.2), (80.4, 72.4), (82.4, 78.8), (81.6, 84.4)], SW_L, 0.68, SW_COLS, skip=sk)
    stroke(im, [(77.2, 68.0), (79.8, 71.6)], SW_HI, 0.46, SW_COLS, skip=sk)
    stroke(im, [(61, 65.3), (68.6, 65.8), (75.2, 67.2)], SW_L, 0.52, SW_COLS, taper=(0.5, 1), skip=sk)
    # subtle back ribs (visible left of the arm)
    stroke(im, [(44.4, 75.6), (43.2, 81.0), (43.2, 86.8), (44.4, 91.4)], SW, 0.58, SW_COLS, skip=sk)
    stroke(im, [(47.0, 75.0), (45.6, 80.5), (45.6, 85.2)], SW, 0.54, SW_COLS, skip=sk)
    stroke(im, [(42.8, 77.8), (42.0, 82.6), (42.2, 87.4)], SW_DD, 0.5, SW_COLS, skip=sk)
    # hem band
    for x in range(45, 80, 3):
        stroke(im, [(x + 0.4, 93.6), (x, 95.8)], SW_DD, 0.58, SW_COLS, skip=sk)
        stroke(im, [(x + 1.6, 93.6), (x + 1.3, 95.8)], SW_L if x > 54 else SW_D, 0.5, SW_COLS, skip=sk)
    stroke(im, [(44.2, 93.2), (56, 93.7), (71, 93.6), (79, 92.8)], SW_DD, 0.62, SW_COLS, skip=sk)
    stroke(im, [(44.8, 96.1), (58, 96.4), (72, 96.3), (79.4, 95.6)], SW_DD, 0.62, SW_COLS, skip=sk)

def detail_arm(im):
    # upper arm: clean lengthwise ribs only
    stroke(im, [(52.2, 73.2), (49.4, 78.4), (49.2, 83.0)], SW_DD, 0.6, SW_COLS)
    stroke(im, [(54.2, 72.8), (51.6, 78.0), (51.4, 82.8)], SW_L, 0.6, SW_COLS)
    stroke(im, [(56.0, 73.6), (53.6, 78.6), (53.6, 83.0)], SW_DD, 0.56, SW_COLS)
    # elbow fold
    stroke(im, [(50.6, 83.0), (53.4, 84.2), (56.2, 83.2)], SW_DD, 0.58, SW_COLS)
    # forearm: grooves + light ridges
    stroke(im, [(54.6, 85.8), (59.6, 89.4), (64.2, 92.4)], SW_DD, 0.6, SW_COLS)
    stroke(im, [(56.8, 84.0), (61.6, 87.2), (65.6, 90.2)], SW_HI, 0.55, SW_COLS)
    stroke(im, [(53.6, 86.2), (57.6, 89.2), (61.0, 91.8)], SW_HI, 0.46, SW_COLS)
    # cuff band (perpendicular to forearm)
    stroke(im, [(64.8, 93.6), (66.4, 90.6), (68.0, 87.6)], SW_HI, 0.6, SW_COLS)
    stroke(im, [(63.2, 94.0), (64.8, 91.0), (66.4, 88.0)], SW_DD, 0.56, SW_COLS)
    stroke(im, [(66.4, 95.2), (68.0, 92.2), (69.8, 89.0)], SW_DD, 0.54, SW_COLS)
    # cuff/sleeve seam
    stroke(im, [(62.0, 87.6), (64.8, 89.0), (67.8, 89.4)], SW_D, 0.55, SW_COLS)
    # hand shading / knuckles (visible between cuff and pocket)
    stroke(im, [(69.8, 94.6), (72.6, 95.8), (74.8, 97.6)], SKIN_SH2, 0.5, FACE_COLS)
    stroke(im, [(72.8, 96.6), (73.8, 98.2)], SKIN_SH, 0.45, FACE_COLS)
    stroke(im, [(69.8, 92.8), (72.0, 93.4), (73.8, 94.8)], SKIN_L, 0.45, FACE_COLS)
    # pocket lip line
    stroke(im, [(71.8, 99.4), (74.0, 98.2), (76.4, 98.0)], PT_HI, 0.5, PANT_COLS)
    stroke(im, [(71.0, 101.0), (74.0, 102.4), (77.4, 101.2)], PT_DD, 0.54, PANT_COLS)

def detail_legs_shoes(im):
    sk = ARM_MASK
    # far leg (back)
    stroke(im, [(56.2, 104.8), (59.4, 105.8), (62.6, 105.2)], PT_DD, 0.56, PANT_COLS, skip=sk)
    dots(im, [(54, 110), (55, 110)], PT_D, PANT_COLS, skip=sk)
    # near leg (front)
    stroke(im, [(61.4, 97.8), (63.6, 104.2), (64.6, 111.2)], PT_HI, 0.5, PANT_COLS, taper=(0.7, 0.85), skip=sk)
    stroke(im, [(56.6, 104.2), (60.0, 105.4), (62.8, 105.0)], PT_DD, 0.58, PANT_COLS, skip=sk)
    stroke(im, [(57.4, 110.4), (58.0, 113.0), (60.6, 113.8)], PT_DD, 0.52, PANT_COLS, taper=(0.85, 0.5), skip=sk)
    stroke(im, [(63.6, 111.0), (64.0, 113.4)], PT_L, 0.5, PANT_COLS, skip=sk)
    dots(im, [(59, 111), (60, 111)], PT_D, PANT_COLS, skip=sk)

    # ---- far shoe (behind, ox=-3): only heel/back sliver + dim sole peeks out ----
    stroke(im, [(44.4, 115.7), (49.0, 114.8), (54.8, 114.2), (61.0, 114.7), (67.0, 116.0),
                (73.0, 118.0), (77.2, 120.2)], SH, 0.42, SHOE_COLS)
    stroke(im, [(47.4, 117.2), (45.6, 119.2), (45.0, 121.8)], SH_DD, 0.5, SHOE_COLS)
    stroke(im, [(46.2, 118.4), (45.6, 120.8)], SH_D, 0.42, SHOE_COLS)
    stroke(im, [(39.8, 122.8), (44.6, 122.8)], SOLE_FAR_HI, 0.42, SHOE_COLS)
    dots(im, [(40, 123), (43, 123)], SH_DD, SHOE_COLS)

    # ---- near shoe (front, ox=3) ----
    stroke(im, [(51.8, 116.0), (57, 114.8), (63.4, 114.2), (69.6, 114.7), (75.6, 116.0),
                (81.6, 118.0), (85.8, 120.2)], SH_HI, 0.46, SHOE_COLS)
    # laces: three separate dashes
    stroke(im, [(59.6, 115.2), (61.6, 116.7)], LACE, 0.45, SHOE_COLS)
    stroke(im, [(63.2, 115.2), (65.2, 116.8)], LACE, 0.45, SHOE_COLS)
    stroke(im, [(66.8, 115.4), (68.8, 117.0)], LACE, 0.45, SHOE_COLS)
    # tongue seam
    stroke(im, [(58.6, 116.4), (64.0, 117.2), (69.4, 117.4), (74.6, 116.8)], SH_DD, 0.48, SHOE_COLS)
    # heel seam + toe seam
    stroke(im, [(54.4, 117.2), (52.6, 119.2), (52.0, 121.8)], SH_DD, 0.52, SHOE_COLS)
    stroke(im, [(76.8, 117.2), (79.0, 119.0), (80.2, 121.4)], SH_D, 0.52, SHOE_COLS)
    # side tab highlight and toe sheen
    stroke(im, [(57.0, 119.2), (63.0, 120.2), (70.0, 119.6)], SH_HI, 0.46, SHOE_COLS)
    stroke(im, [(80.2, 119.0), (83.2, 120.8)], SH_HI, 0.46, SHOE_COLS)
    # sole shading + tread notches
    stroke(im, [(48.4, 123.6), (66, 123.7), (85.0, 123.4)], SOLE_SH, 0.5, SHOE_COLS)
    for x in (49, 58, 67, 76, 85):
        dots(im, [(x, 123)], SH_DD, SHOE_COLS)

def detail_hair(im):
    dots(im, [(58, 12), (59, 12), (60, 11)], HAIR_ASH, HAIR_COLS)
    dots(im, [(86, 26), (87, 27)], HAIR_ASH, HAIR_COLS)
    dots(im, [(42, 38), (43, 39)], HAIR_HI, HAIR_COLS)
    dots(im, [(36, 51), (37, 52)], HAIR_L, HAIR_COLS)
    dots(im, [(46, 28), (47, 28)], HAIR_HI, HAIR_COLS)
    dots(im, [(67, 6), (68, 6)], HAIR_L, HAIR_COLS)

def draw_side(tag="v12"):
    base = build_base()
    im = base.copy()
    detail_face(im)
    detail_legs_shoes(im)
    detail_sweater(im)
    detail_collar(im)
    detail_arm(im)
    detail_hair(im)
    im = outline(im)
    # free 1px wisps
    wisps = [
        (HAIR_D, [(57, 11), (54, 6), (50, 5)]),
        (HAIR, [(69, 6), (72, 3), (76, 3)]),
        (HAIR_D, [(79, 11), (82, 8), (86, 8)]),
        (HAIR_D, [(32, 22), (29, 19), (25, 20)]),
        (HAIR, [(29, 48), (26, 52), (25, 56)]),
        (HAIR_D, [(41, 59), (39, 63), (42, 65)]),
    ]
    for col, pts in wisps:
        for i in range(len(pts) - 1):
            x0, y0 = pts[i]; x1, y1 = pts[i + 1]
            for k in range(7):
                t = k / 6
                px, py = int(round(x0 + (x1 - x0) * t)), int(round(y0 + (y1 - y0) * t))
                if 0 <= px < W and 0 <= py < H and im.getpixel((px, py))[3] == 0:
                    im.putpixel((px, py), col)
    # final framing: nudge right so the silhouette is centred around the anchor x=64
    shifted = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    shifted.paste(im, (4, 0))
    return shifted

# ============================================================
#  QA + comparison sheet + CLI
# ============================================================
def validate_sprite(img: Image.Image) -> list[str]:
    """Checks the frame against the Companion-pack conventions. Returns a list of problems."""
    issues: list[str] = []
    if img.size != (W, H):
        issues.append(f"size {img.size}, expected {(W, H)}")
        return issues
    if img.mode != "RGBA":
        issues.append(f"mode {img.mode}, expected RGBA")
        return issues
    alpha = img.getchannel("A")
    hist = alpha.histogram()
    total = W * H
    transparent = hist[0]
    opaque = sum(hist[255:])
    semi = total - transparent - opaque
    if semi:
        issues.append(f"{semi} semi-transparent pixels (only alpha 0/255 allowed)")
    if transparent < total * 0.15:
        issues.append(f"too few transparent pixels: {transparent}")
    corners = [(0, 0), (W - 1, 0), (0, H - 1), (W - 1, H - 1)]
    if any(img.getpixel(p)[3] != 0 for p in corners):
        issues.append("corners must be transparent")
    edge_opaque = [(x, y) for y in range(H) for x in range(W)
                   if (x in (0, W - 1) or y in (0, H - 1)) and img.getpixel((x, y))[3] != 0]
    if edge_opaque:
        issues.append(f"silhouette touches frame edge at {edge_opaque[:3]}")
    bad_zero = [(x, y) for y in range(H) for x in range(W)
                if img.getpixel((x, y))[3] == 0 and img.getpixel((x, y))[:3] != (0, 0, 0)]
    if bad_zero:
        issues.append(f"{len(bad_zero)} transparent pixels have non-zero RGB")
    bbox = img.getbbox()
    if bbox is None:
        issues.append("empty frame")
        return issues
    bottom = bbox[3] - 1
    cx = (bbox[0] + bbox[2] - 1) / 2.0
    if not (118 <= bottom <= 127):
        issues.append(f"feet bottom at y={bottom}, expected 118..127")
    if abs(cx - 64) > 10:
        issues.append(f"silhouette centre x={cx:.1f}, expected 64±10")
    if not any(img.getpixel((x, y)) == OUT for y in range(H) for x in range(W)):
        issues.append("outline colour not found")
    return issues


def sprite_stats(img: Image.Image) -> str:
    bbox = img.getbbox()
    hist = img.getchannel("A").histogram()
    colors = img.getcolors(W * H) or []
    cx = (bbox[0] + bbox[2] - 1) / 2.0
    return (f"bbox={bbox} centre_x={cx:.1f} bottom_y={bbox[3] - 1} | "
            f"opaque={sum(hist[255:])} transparent={hist[0]} colours={len(colors)}")


def _font(size: int, bold: bool = False) -> ImageFont.FreeTypeFont:
    candidates = [
        "C:/Windows/Fonts/seguisb.ttf" if bold else "C:/Windows/Fonts/segoeui.ttf",
        "C:/Windows/Fonts/arialbd.ttf" if bold else "C:/Windows/Fonts/arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf" if bold else "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ]
    for path in candidates:
        if os.path.isfile(path):
            try:
                return ImageFont.truetype(path, size)
            except OSError:
                continue
    return ImageFont.load_default()


def _checker(w: int, h: int, cell: int = 16, a=(42, 49, 66), b=(35, 41, 56)) -> Image.Image:
    bg = Image.new("RGBA", (w, h), a + (255,))
    d = ImageDraw.Draw(bg)
    for y in range(0, h, cell):
        for x in range(0, w, cell):
            if ((x // cell) + (y // cell)) % 2 == 0:
                d.rectangle([x, y, x + cell - 1, y + cell - 1], fill=b + (255,))
    return bg


def build_comparison_sheet(side: Image.Image, out_path: str) -> bool:
    """Writes the reference-photo / old-front-sprite / new-side-sprite sheet. Returns True if written."""
    has_ref = os.path.isfile(REFERENCE_PHOTO)
    if not (has_ref and os.path.isfile(FRONT_REFERENCE)):
        print("comparison sheet skipped: reference photo or old front sprite not found")
        return False

    Wc, Hc = 1920, 962
    bg = (18, 22, 32)
    panel = (27, 32, 45)
    border = (48, 57, 78)
    accent = (242, 193, 96)
    text = (238, 240, 246)
    muted = (158, 169, 190)

    sheet = Image.new("RGB", (Wc, Hc), bg)
    d = ImageDraw.Draw(sheet)
    f_title = _font(35, bold=True)
    f_sub = _font(17)
    f_label = _font(20, bold=True)
    f_small = _font(14)
    f_caption = _font(15)
    f_foot = _font(16)
    f_foot_s = _font(15)

    d.text((54, 26), "Кент-алкаш · боковой спрайт и оригинал", font=f_title, fill=text)
    d.text((56, 74), "128×128 RGBA · прозрачный фон · якорь (64, 124) · вид справа · финал после 12 итераций",
           font=f_sub, fill=muted)

    px = [50, 670, 1290]
    py = 118
    pw, ph = 580, 650
    img_size = 512

    labels = [
        ("ОРИГИНАЛ · ФОТО", "референс, из которого собран образ"),
        ("БЫЛО · ФРОНТАЛЬНЫЙ СПРАЙТ", "Companion/Character/idle/idle_001.png · ×4"),
        ("СТАЛО · БОКОВОЙ СПРАЙТ", "docs/art/kent_side_profile.png · ×4"),
    ]
    captions = [
        "Пепельно-каштановые волосы, чёлка, лёгкие усы, щетина, высокий воротник.",
        "Усы не читаются: щетина перекрыта ртом. Бокового вида нет.",
        "Чёлка, спокойный глаз, лёгкие усы, щетина, воротник и вязка.",
    ]

    ref = Image.open(REFERENCE_PHOTO).convert("RGB")
    rw, rh = ref.size
    crop_side = int(min(rw, rh) * 0.64)
    cx0 = max(0, min(int(rw * 0.265), rw - crop_side))
    cy0 = max(0, min(int(rh * 0.145), rh - crop_side))
    ref_img = ref.crop((cx0, cy0, cx0 + crop_side, cy0 + crop_side)).resize((img_size, img_size), Image.Resampling.LANCZOS)

    old = Image.open(FRONT_REFERENCE).convert("RGBA")
    old_big = old.resize((W * 4, H * 4), Image.Resampling.NEAREST)
    new_big = side.resize((W * 4, H * 4), Image.Resampling.NEAREST)
    old_panel = _checker(img_size, img_size)
    old_panel.alpha_composite(old_big)
    new_panel = _checker(img_size, img_size)
    new_panel.alpha_composite(new_big)

    for i, x in enumerate(px):
        d.rounded_rectangle([x, py, x + pw, py + ph], radius=18, fill=panel, outline=border, width=2)
        d.text((x + 26, py + 16), labels[i][0], font=f_label, fill=accent)
        d.text((x + 26, py + 46), labels[i][1], font=f_small, fill=muted)
        ix, iy = x + (pw - img_size) // 2, py + 82
        if i == 0:
            sheet.paste(ref_img, (ix, iy))
            d.rectangle([ix - 1, iy - 1, ix + img_size, iy + img_size], outline=border, width=1)
        else:
            sheet.paste((old_panel if i == 1 else new_panel).convert("RGB"), (ix, iy))
        d.text((x + 26, py + ph - 38), captions[i], font=f_caption, fill=text)

    fy = py + ph + 22
    d.text((54, fy), "Совпадает с фото: пепельно-каштановые взъерошенные волосы с чёлкой на лоб, спокойный взгляд из-под брови,",
           font=f_foot, fill=text)
    d.text((54, fy + 26), "прямой нос, лёгкие усы и щетина на подбородке, высокий воротник и крупная вертикальная вязка чёрного свитера.",
           font=f_foot, fill=text)
    d.text((54, fy + 56), "Стилизация: чиби-пропорции, полный рост и расслабленная стойка с рукой в кармане — чтобы кадр жил в одном наборе 128×128.",
           font=f_foot_s, fill=muted)

    # real in-game preview: 132 px (128 px frame shown at x3 world scale)
    ingame = side.resize((132, 132), Image.Resampling.NEAREST)
    gp = Image.new("RGBA", (132, 132), (55, 64, 84, 255))
    gd = ImageDraw.Draw(gp)
    for yy in range(132):
        t = yy / 131.0
        gd.line([(0, yy), (131, yy)], fill=(int(58 + 12 * t), int(66 + 10 * t), int(84 + 6 * t), 255))
    gp.alpha_composite(ingame)
    gx, gy = 1742, 816
    d.text((gx - 78, gy - 24), "в игре ×3 — 132 px", font=f_small, fill=muted)
    sheet.paste(gp.convert("RGB"), (gx, gy))

    os.makedirs(os.path.dirname(os.path.abspath(out_path)), exist_ok=True)
    sheet.save(out_path, "PNG", optimize=True)
    print("comparison sheet:", out_path)
    return True


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Generate Kent's 128x128 side-profile sprite.")
    ap.add_argument("--out", default=DEFAULT_OUT, help="output PNG for the sprite (default: docs/art/kent_side_profile.png)")
    ap.add_argument("--compare", default=DEFAULT_COMPARE, help="output PNG for the comparison sheet")
    ap.add_argument("--no-compare", action="store_true", help="skip the comparison sheet")
    args = ap.parse_args(argv)

    img = draw_side()
    issues = validate_sprite(img)
    if issues:
        for issue in issues:
            print("QA FAIL:", issue)
        return 1
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    img.save(args.out, "PNG", optimize=True)
    print("sprite:", args.out)
    print("QA OK:", sprite_stats(img))
    if not args.no_compare:
        build_comparison_sheet(img, args.compare)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
