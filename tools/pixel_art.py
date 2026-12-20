"""Pixel-art primitives and sprite builders for Desktop Kents.

Everything is drawn procedurally at native pixel resolution (no anti-aliasing) so the result looks
like hand-made pixel art and is 100% reproducible from this repository.

The main character is «Кент-алкаш» (drunk Kent). His current look is modelled after a real
reference photo: messy voluminous ash-brown hair, light skin with a hint of a moustache and stubble, a
chunky black ribbed-knit sweater with a rolled collar, dark jeans and dark sneakers with pale soles.
He is a laptop guy, so his `working` animation shows him typing on a small laptop.
"""

from __future__ import annotations

import math
from PIL import Image

Color = tuple[int, int, int, int]

# --- palette -------------------------------------------------------------------------------

OUT = (26, 22, 34, 255)
SKIN = (240, 185, 140, 255)
SKIN_SH = (208, 142, 96, 255)
SKIN_HI = (252, 208, 170, 255)
NOSE = (232, 128, 106, 255)
NOSE_HI = (255, 176, 152, 255)
BLUSH = (236, 146, 126, 255)
MOUTH = (96, 42, 44, 255)
TONGUE = (214, 96, 96, 255)
TEETH = (250, 246, 232, 255)
CAP = (112, 94, 72, 255)
CAP_D = (76, 62, 46, 255)
CAP_HI = (146, 126, 98, 255)
HAIR = (84, 64, 48, 255)
STUBBLE = (126, 104, 88, 255)
TANK = (238, 234, 222, 255)
TANK_SH = (188, 182, 166, 255)
TANK_STAIN = (198, 170, 116, 255)
TANK_DIRT = (150, 138, 112, 255)
PANTS = (46, 54, 80, 255)
PANTS_D = (32, 38, 58, 255)
PANTS_HI = (74, 86, 120, 255)
STRIPE = (220, 208, 176, 255)
SLIPPER = (132, 80, 58, 255)
SLIPPER_D = (94, 54, 40, 255)
SLIPPER_HI = (170, 112, 82, 255)
EYE_W = (250, 248, 240, 255)
EYE_B = (28, 24, 36, 255)
BROW = (66, 48, 38, 255)
WOOD = (156, 106, 62, 255)
WOOD_D = (104, 66, 38, 255)
STEEL = (168, 176, 188, 255)
STEEL_D = (98, 108, 124, 255)
STEAM = (244, 240, 230, 210)


class Canvas:
    """Tiny RGBA pixel canvas. Coordinates: (0, 0) is the top-left pixel, inclusive ranges."""

    def __init__(self, w: int, h: int):
        self.w = w
        self.h = h
        self.p: list[list[Color | None]] = [[None] * w for _ in range(h)]

    def inside(self, x: int, y: int) -> bool:
        return 0 <= x < self.w and 0 <= y < self.h

    def set(self, x: int, y: int, c: Color | None):
        x, y = int(x), int(y)
        if 0 <= x < self.w and 0 <= y < self.h and c is not None:
            self.p[y][x] = c

    def get(self, x: int, y: int) -> Color | None:
        if 0 <= x < self.w and 0 <= y < self.h:
            return self.p[y][x]
        return None

    def erase(self, x: int, y: int):
        x, y = int(x), int(y)
        if 0 <= x < self.w and 0 <= y < self.h:
            self.p[y][x] = None

    def opaque(self, x: int, y: int) -> bool:
        return self.get(x, y) is not None

    def rect(self, x0: int, y0: int, x1: int, y1: int, c: Color | None):
        for y in range(int(y0), int(y1) + 1):
            for x in range(int(x0), int(x1) + 1):
                self.set(x, y, c)

    def ellipse(self, cx: float, cy: float, rx: float, ry: float, c: Color, only_over: bool = False):
        for y in range(self.h):
            for x in range(self.w):
                if only_over and self.p[y][x] is None:
                    continue
                dx = (x + 0.5 - cx) / rx
                dy = (y + 0.5 - cy) / ry
                if dx * dx + dy * dy <= 1.0:
                    self.p[y][x] = c

    def circle(self, cx: float, cy: float, r: float, c: Color):
        self.ellipse(cx, cy, r, r, c)

    def line(self, x0: int, y0: int, x1: int, y1: int, c: Color, width: int = 1):
        x0, y0, x1, y1 = int(round(x0)), int(round(y0)), int(round(x1)), int(round(y1))
        dx, dy = abs(x1 - x0), -abs(y1 - y0)
        sx = 1 if x0 < x1 else -1
        sy = 1 if y0 < y1 else -1
        err = dx + dy
        while True:
            r = width // 2
            for oy in range(-r, width - r):
                for ox in range(-r, width - r):
                    self.set(x0 + ox, y0 + oy, c)
            if x0 == x1 and y0 == y1:
                break
            e2 = 2 * err
            if e2 >= dy:
                err += dy
                x0 += sx
            if e2 <= dx:
                err += dx
                y0 += sy

    def paste(self, src: "Canvas", ox: int, oy: int, flip_x: bool = False):
        for y in range(src.h):
            for x in range(src.w):
                c = src.p[y][x]
                if c is not None:
                    tx = ox + (src.w - 1 - x if flip_x else x)
                    self.set(tx, oy + y, c)

    def outline(self, c: Color = OUT, diagonal: bool = False):
        """Adds a 1px outline around the opaque silhouette."""
        snapshot = [row[:] for row in self.p]
        if diagonal:
            neigh = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)]
        else:
            neigh = [(0, -1), (0, 1), (-1, 0), (1, 0)]
        for y in range(self.h):
            for x in range(self.w):
                if snapshot[y][x] is not None:
                    continue
                for dx, dy in neigh:
                    nx, ny = x + dx, y + dy
                    if 0 <= nx < self.w and 0 <= ny < self.h and snapshot[ny][nx] is not None:
                        self.p[y][x] = c
                        break

    def replace(self, old: Color, new: Color):
        for y in range(self.h):
            for x in range(self.w):
                if self.p[y][x] == old:
                    self.p[y][x] = new

    def mirrored(self) -> "Canvas":
        out = Canvas(self.w, self.h)
        for y in range(self.h):
            for x in range(self.w):
                out.p[y][self.w - 1 - x] = self.p[y][x]
        return out

    def copy(self) -> "Canvas":
        out = Canvas(self.w, self.h)
        out.p = [row[:] for row in self.p]
        return out

    def to_image(self) -> Image.Image:
        img = Image.new("RGBA", (self.w, self.h), (0, 0, 0, 0))
        px = img.load()
        for y in range(self.h):
            for x in range(self.w):
                c = self.p[y][x]
                if c is not None:
                    px[x, y] = c
        return img

    def from_image(self, img: Image.Image):
        img = img.convert("RGBA")
        px = img.load()
        for y in range(min(self.h, img.height)):
            for x in range(min(self.w, img.width)):
                c = px[x, y]
                if c[3] > 0:
                    self.p[y][x] = (c[0], c[1], c[2], c[3])


def hstack(frames: list[Canvas]) -> Canvas:
    w = sum(f.w for f in frames)
    h = max(f.h for f in frames)
    out = Canvas(w, h)
    x = 0
    for f in frames:
        out.paste(f, x, 0)
        x += f.w
    return out


# --- bottles & items -----------------------------------------------------------------------


def make_bottle(kind: str, empty: bool = False) -> Canvas:
    """Bottle sprite 10x22: beer / vodka / cola / water. `empty` drains the colour and label."""
    c = Canvas(10, 22)
    specs = {
        "beer": dict(
            glass=(58, 142, 78, 255),
            hi=(118, 198, 122, 255),
            sh=(34, 92, 52, 255),
            label=(242, 228, 190, 255),
            stripe=(196, 62, 48, 255),
            cap=(238, 190, 74, 255),
            shape="longneck",
        ),
        "vodka": dict(
            glass=(176, 214, 236, 255),
            hi=(232, 246, 255, 255),
            sh=(120, 162, 192, 255),
            label=(246, 246, 250, 255),
            stripe=(64, 112, 200, 255),
            cap=(212, 58, 58, 255),
            shape="wine",
        ),
        "cola": dict(
            glass=(86, 46, 30, 255),
            hi=(154, 96, 62, 255),
            sh=(52, 28, 20, 255),
            label=(214, 54, 44, 255),
            stripe=(250, 244, 232, 255),
            cap=(214, 58, 48, 255),
            shape="plastic",
        ),
        "water": dict(
            glass=(158, 216, 242, 255),
            hi=(226, 246, 255, 255),
            sh=(102, 168, 206, 255),
            label=(70, 146, 222, 255),
            stripe=(246, 250, 254, 255),
            cap=(58, 128, 214, 255),
            shape="plastic",
        ),
    }
    s = specs[kind]
    glass, hi, sh = s["glass"], s["hi"], s["sh"]
    label, stripe, cap = s["label"], s["stripe"], s["cap"]
    if empty:
        # drained glass: desaturated pale glass, torn label remnant, no cap
        glass = tuple(min(255, int(v * 0.55 + 150)) for v in glass[:3]) + (255,)
        hi = (240, 246, 244, 255)
        sh = tuple(int(v * 0.6 + 96) for v in glass[:3]) + (255,)
    shape = s["shape"]
    if shape == "longneck":
        c.rect(3, 8, 6, 19, glass)
        c.rect(4, 5, 5, 7, glass)
        c.rect(4, 2, 5, 4, glass)
        c.set(3, 8, hi if not empty else sh)
        c.set(4, 7, hi if not empty else sh)
        c.rect(2, 9, 2, 18, sh)  # left roundness
        c.rect(7, 10, 7, 18, sh)
        c.set(3, 9, hi)
        c.set(3, 10, hi)
        if not empty:
            c.rect(3, 12, 6, 17, label)
            c.rect(3, 14, 6, 14, stripe)
            c.set(5, 13, (60, 50, 40, 255))
            c.set(4, 16, sh if False else (150, 130, 96, 255))
            c.rect(4, 1, 5, 2, cap)
            c.set(4, 1, (255, 226, 130, 255))
        else:
            c.rect(5, 11, 6, 13, label)  # torn label corner
            c.set(5, 19, hi)
            c.set(4, 18, hi)
        c.line(3, 18, 4, 19, sh)
        c.line(6, 18, 5, 19, sh)
    elif shape == "wine":
        c.rect(2, 9, 7, 19, glass)
        c.rect(3, 7, 6, 8, glass)
        c.rect(4, 2, 5, 6, glass)
        c.rect(2, 15, 2, 18, sh)
        c.rect(7, 10, 7, 19, sh)
        c.rect(7, 19, 6, 19, sh)
        c.set(3, 10, hi)
        c.set(3, 11, hi)
        c.set(3, 19, sh)
        if not empty:
            c.rect(3, 11, 6, 17, label)
            c.rect(3, 13, 6, 14, stripe)
            c.set(4, 15, (150, 160, 180, 255))
            c.set(5, 15, (150, 160, 180, 255))
            c.rect(4, 1, 5, 1, cap)
            c.set(4, 1, (240, 110, 110, 255))
        else:
            c.rect(3, 12, 5, 13, label)
            c.set(4, 17, hi)
            c.set(5, 10, hi)
        c.line(3, 19, 6, 19, sh)
    else:  # plastic (cola / water)
        c.rect(3, 8, 6, 19, glass)
        c.rect(4, 5, 5, 7, glass)
        c.rect(4, 2, 5, 4, glass)
        c.rect(2, 10, 2, 12, sh)
        c.rect(7, 10, 7, 12, sh)
        c.rect(2, 15, 2, 18, sh)
        c.rect(7, 15, 7, 18, sh)
        c.rect(3, 19, 6, 19, sh)
        c.set(3, 9, hi)
        c.set(3, 14, hi)
        c.set(3, 17, hi)
        # moulded base feet
        c.set(4, 20, sh)
        c.set(5, 20, sh)
        if not empty:
            c.rect(3, 11, 6, 17, label)
            c.rect(3, 13, 6, 13, stripe)
            if kind == "cola":
                c.set(4, 12, stripe)
                c.set(5, 14, stripe)
                c.set(5, 15, stripe)
            else:
                c.set(4, 15, (150, 200, 240, 255))
                c.set(5, 12, (150, 200, 240, 255))
            c.rect(4, 1, 5, 1, cap)
        else:
            c.rect(4, 12, 5, 13, label)
            c.set(3, 16, hi)
            c.set(5, 18, hi)
    c.outline(OUT)
    return c


def make_posture(kind: str, empty: bool, flip: bool = False, rotate: int = 0) -> Image.Image:
    """Bottle as PIL image, optionally rotated (0, 90, 180, 270) with nearest-neighbour."""
    c = make_bottle(kind, empty)
    img = c.to_image()
    if flip:
        img = img.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
    if rotate == 90:
        img = img.transpose(Image.Transpose.ROTATE_90)
    elif rotate == 270:
        img = img.transpose(Image.Transpose.ROTATE_270)
    return img


def make_crumpled_paper() -> Canvas:
    c = Canvas(12, 12)
    paper = (238, 234, 224, 255)
    sh = (188, 184, 172, 255)
    dark = (140, 136, 128, 255)
    c.ellipse(6, 6.5, 5.0, 4.6, paper)
    # folds
    c.line(2, 4, 5, 6, sh)
    c.line(5, 6, 4, 9, sh)
    c.line(5, 6, 9, 5, sh)
    c.line(5, 6, 8, 9, sh)
    c.line(8, 9, 10, 7, dark)
    c.set(8, 4, sh)
    c.set(9, 6, sh)
    c.set(3, 8, dark)
    c.set(6, 3, sh)
    c.set(6, 9, sh)
    c.outline(OUT)
    return c


def make_trash_bin() -> Canvas:
    """Open virtual trash bin, 56x56 (drawn scaled to the trash rectangle)."""
    c = Canvas(56, 56)
    steel = (104, 120, 140, 255)
    steel_l = (148, 164, 184, 255)
    steel_d = (66, 78, 96, 255)
    dark = (28, 34, 46, 255)
    green = (96, 196, 116, 255)

    # lid leaning behind (top-left)
    lid = Canvas(56, 56)
    lid.rect(8, 2, 46, 5, steel_l)
    lid.rect(6, 6, 48, 9, steel)
    lid.rect(6, 9, 48, 9, steel_d)
    lid.rect(24, 0, 34, 2, steel_d)  # handle
    lid.rect(12, 4, 42, 4, (186, 200, 216, 255))
    # rotate the lid slightly by shifting rows
    for y in range(10):
        shift = max(0, (9 - y) // 3)
        for x in range(56):
            col = lid.get(x, y)
            if col is not None:
                c.set(x + shift, y + 1, col)

    # bin body trapezoid
    for y in range(16, 52):
        t = (y - 16) / 35.0
        half = 23 - t * 4.5
        left = int(round(28 - half))
        right = int(round(28 + half)) - 1
        for x in range(left, right + 1):
            # cylindrical shading
            u = (x - left) / max(1, right - left)
            if u < 0.18:
                col = steel_l
            elif u < 0.72:
                col = steel
            else:
                col = steel_d
            c.set(x, y, col)
    # rim
    c.rect(4, 15, 51, 18, steel_l)
    c.rect(4, 18, 51, 19, steel_d)
    c.rect(7, 16, 48, 16, (196, 208, 222, 255))
    # dark opening
    for x in range(8, 48):
        t = (x - 27.5) / 19.5
        h = int(round(2.6 * math.sqrt(max(0.0, 1 - t * t))))
        for y in range(11, 15):
            if y >= 14 - h:
                c.set(x, y, dark)
    for x in range(10, 46):
        if c.get(x, 15) == steel_l:
            c.set(x, 15, (36, 44, 58, 255))
    # top edge highlight of opening
    for x in range(10, 46):
        if c.get(x, 12) == dark:
            c.set(x, 12, (48, 58, 76, 255))
            break
    # ribs
    for rx in (13, 21, 29, 37, 44):
        for y in range(22, 50):
            if c.get(rx, y) is not None:
                base = c.get(rx, y)
                c.set(rx, y, steel_d if base != steel_l else steel)
        for y in range(22, 34):
            if c.get(rx + 1, y) is not None:
                c.set(rx + 1, y, steel_l if c.get(rx, y) == steel_d else c.get(rx, y))
    # base band
    c.rect(13, 50, 42, 51, steel_d)
    # green recycling badge (chasing arrows simplified)
    badge = [(22, 28), (26, 24), (30, 24), (34, 28), (34, 32), (30, 36), (26, 36), (22, 32)]
    for i, (bx, by) in enumerate(badge):
        c.set(bx, by, green)
        c.set(bx + 1, by, green)
    c.set(29, 29, green)
    c.set(30, 30, green)
    c.set(28, 29, green)
    c.set(27, 28, green)
    c.set(27, 30, green)
    c.set(27, 31, green)
    c.line(25, 30, 29, 34, green)
    c.set(31, 27, green)
    # highlight streak
    c.line(9, 22, 8, 34, (188, 204, 222, 255))
    c.outline(OUT)
    return c


def make_fake_folder() -> Canvas:
    c = Canvas(24, 24)
    base = (242, 188, 64, 255)
    hi = (255, 218, 112, 255)
    sh = (196, 138, 48, 255)
    c.rect(2, 5, 10, 8, sh)  # tab
    c.rect(3, 4, 9, 6, base)
    c.rect(2, 8, 21, 19, base)
    c.rect(4, 6, 11, 8, base)
    c.rect(3, 9, 20, 10, hi)
    c.rect(3, 18, 20, 19, sh)
    c.rect(4, 19, 19, 19, sh)
    c.rect(19, 9, 20, 18, sh)
    # white sheet peeking out
    c.rect(8, 7, 15, 10, (248, 246, 240, 255))
    c.line(10, 8, 13, 8, (170, 170, 176, 255))
    c.outline(OUT)
    return c


def make_fake_txt() -> Canvas:
    c = Canvas(24, 24)
    paper = (246, 244, 236, 255)
    sh = (206, 204, 196, 255)
    c.rect(5, 2, 18, 21, paper)
    c.rect(18, 2, 18, 21, sh)
    c.rect(5, 21, 18, 21, sh)
    # folded corner
    for i in range(5):
        for j in range(5 - i):
            c.set(14 + i, 2 + j, (214, 212, 204, 255))
    c.line(14, 6, 18, 2, (150, 148, 142, 255))
    # text lines
    for i, y in enumerate((8, 11, 14)):
        c.line(7, y, 15 - i, y, (126, 140, 162, 255))
    # red TXT badge
    c.rect(7, 17, 15, 19, (214, 70, 62, 255))
    c.set(8, 18, (250, 244, 240, 255))
    c.set(10, 18, (250, 244, 240, 255))
    c.set(12, 18, (250, 244, 240, 255))
    c.set(14, 18, (250, 244, 240, 255))
    c.outline(OUT)
    return c


def make_fake_app() -> Canvas:
    c = Canvas(24, 24)
    c.rect(3, 4, 20, 20, (58, 124, 214, 255))
    c.rect(3, 4, 20, 8, (126, 180, 246, 255))
    c.rect(4, 5, 19, 6, (166, 208, 252, 255))
    c.rect(4, 12, 19, 19, (46, 104, 190, 255))
    c.rect(4, 19, 19, 19, (36, 84, 160, 255))
    # lightning bolt
    for (x, y) in [(13, 9), (12, 10), (11, 11), (12, 11), (11, 12), (12, 12), (11, 13), (12, 13), (11, 14), (10, 15), (12, 14), (13, 14), (13, 11), (13, 12)]:
        c.set(x, y, (250, 210, 80, 255))
    c.set(12, 9, (250, 210, 80, 255))
    c.set(13, 10, (250, 210, 80, 255))
    c.outline(OUT)
    return c


def make_fake_trash() -> Canvas:
    c = Canvas(24, 24)
    steel = (132, 148, 168, 255)
    steel_l = (176, 190, 208, 255)
    steel_d = (88, 102, 122, 255)
    green = (104, 204, 124, 255)
    c.rect(5, 8, 18, 9, steel_l)
    c.rect(9, 6, 14, 7, steel_d)
    c.rect(6, 10, 17, 20, steel)
    c.rect(6, 10, 7, 20, steel_l)
    c.rect(16, 10, 17, 20, steel_d)
    for x in (9, 12, 15):
        c.line(x, 12, x, 19, steel_d if x != 12 else green)
    c.rect(7, 20, 16, 20, steel_d)
    c.set(11, 15, green)
    c.set(12, 14, green)
    c.outline(OUT)
    return c


# --- Kent: parts ---------------------------------------------------------------------------


# --- palette of the current Kent look (photo reference: messy dark hair, stubble, black knit) ---

OUT = (22, 20, 30, 255)
F_SKIN = (242, 200, 164, 255)
F_SKIN_SH = (204, 154, 114, 255)
F_SKIN_HI = (255, 228, 202, 255)
F_NOSE = (234, 156, 128, 255)
F_NOSE_HI = (255, 194, 170, 255)
F_BLUSH = (238, 170, 148, 255)
F_MOUTH = (112, 64, 58, 255)
F_TONGUE = (214, 108, 108, 255)
F_TEETH = (250, 246, 236, 255)
F_HAIR = (76, 64, 56, 255)
F_HAIR_D = (48, 40, 36, 255)
F_HAIR_HI = (116, 100, 86, 255)
F_STUBBLE = (176, 136, 108, 255)
F_STUBBLE_D = (120, 94, 78, 255)
F_EYE_W = (250, 248, 240, 255)
F_EYE_B = (28, 24, 36, 255)
F_BROW = (56, 44, 38, 255)
F_SWEATER = (42, 44, 52, 255)
F_SWEATER_D = (24, 25, 31, 255)
F_SWEATER_HI = (70, 73, 86, 255)
F_COLLAR = (56, 58, 70, 255)
F_JEANS = (36, 38, 50, 255)
F_JEANS_D = (22, 24, 33, 255)
F_JEANS_HI = (62, 66, 86, 255)
F_SHOE = (50, 52, 64, 255)
F_SHOE_D = (32, 33, 42, 255)
F_SHOE_HI = (80, 84, 100, 255)
F_SOLE = (196, 198, 206, 255)
F_SOLE_D = (128, 130, 142, 255)
F_BUCKLE = (132, 132, 146, 255)
F_LAPTOP = (62, 68, 86, 255)
F_LAPTOP_D = (34, 36, 46, 255)
F_SCREEN = (92, 146, 196, 255)
F_SCREEN_D = (58, 96, 140, 255)
F_CODE = (176, 220, 246, 255)
F_CODE2 = (136, 214, 168, 255)
F_KEYS = (46, 48, 60, 255)
F_STEAM = (244, 240, 230, 210)




def frames_to_sheet(frames: list[Canvas]) -> Image.Image:
    return hstack(frames).to_image()

# --- head ---------------------------------------------------------------------------------------


def draw_head(
    c: Canvas,
    ox: int,
    oy: int,
    *,
    eyes: str = "open",
    mouth: str = "neutral",
    brows: str = "neutral",
    anger: int = 0,
    blush: int = 1,
    look: int = 0,
):
    """Head of the friend: light skin, short moustache, jaw stubble and messy dark hair."""
    def P(x, y, col):
        c.set(ox + x, oy + y, col)

    skin = F_SKIN
    # ear behind the face
    P(8, 11, F_SKIN_SH)
    P(8, 12, F_SKIN_SH)
    P(9, 12, F_SKIN_SH)
    P(9, 11, skin)

    # face ellipse + squarish jaw/chin
    face = Canvas(c.w, c.h)
    face.ellipse(ox + 17.0, oy + 11.6, 6.1, 6.4, skin)
    face.rect(ox + 14, oy + 15, ox + 20, oy + 17, skin)
    c.paste(face, 0, 0)

    # cheek blush (subtle)
    if blush >= 1:
        for (x, y) in [(14, 13), (15, 13), (14, 14), (15, 14)]:
            if c.get(ox + x, oy + y) == skin:
                P(x, y, F_BLUSH)
    if anger >= 2:
        for (x, y) in [(13, 12), (14, 12), (16, 12), (17, 12), (13, 13), (16, 13), (17, 13)]:
            if c.get(ox + x, oy + y) is not None:
                P(x, y, (226, 112, 96, 255))

    # jaw stubble & chin shadow
    for (x, y) in [
        (12, 15), (13, 16), (14, 17), (15, 16), (16, 17), (17, 16), (18, 17), (19, 16),
        (20, 16), (21, 15), (12, 14), (21, 14),
    ]:
        if c.get(ox + x, oy + y) is not None:
            P(x, y, F_STUBBLE)
    P(15, 15, F_STUBBLE)
    P(18, 15, F_STUBBLE)

    # nose (same protruding profile as Kent)
    P(21, 11, F_NOSE)
    P(22, 11, F_NOSE_HI if anger < 2 else F_NOSE)
    P(22, 12, F_NOSE)
    P(23, 12, F_NOSE)
    P(21, 12, F_NOSE_HI if anger < 3 else F_NOSE)
    P(22, 13, F_NOSE)
    P(23, 13, (204, 100, 88, 255))
    if anger >= 2:
        P(21, 11, F_NOSE)
        P(22, 11, F_NOSE)

    # eyebrows (thicker and darker than Kent's)
    if brows == "angry":
        for (x, y) in [(16, 9), (17, 9), (18, 9), (19, 10), (20, 10), (11, 9), (12, 9), (13, 9), (14, 10)]:
            P(x, y, F_BROW)
    elif brows == "sad":
        for (x, y) in [(17, 10), (18, 10), (19, 10), (20, 10), (12, 10), (13, 10), (14, 9)]:
            P(x, y, F_BROW)
    elif brows == "up":
        for (x, y) in [(16, 8), (17, 8), (18, 8), (19, 8), (11, 8), (12, 8), (13, 8), (14, 8)]:
            P(x, y, F_BROW)
    else:
        for (x, y) in [(16, 9), (17, 9), (18, 9), (19, 9), (11, 9), (12, 9), (13, 9), (14, 9)]:
            P(x, y, F_BROW)

    # eyes: far eye around x=12..14, near eye around x=17..19; both y=10..12
    lx, rx = 12 + look, 17 + look
    if eyes == "open":
        for (ex, ey) in [(lx, 11), (lx + 1, 11), (lx, 12), (lx + 1, 12), (rx, 11), (rx + 1, 11), (rx, 12), (rx + 1, 12)]:
            P(ex, ey, F_EYE_W)
        P(lx + 1, 11, F_EYE_B)
        P(lx + 1, 12, F_EYE_B)
        P(rx + 1, 11, F_EYE_B)
        P(rx + 1, 12, F_EYE_B)
    elif eyes == "drunk":
        for (ex, ey) in [(lx, 11), (lx + 1, 11), (rx, 11), (rx + 1, 11)]:
            P(ex, ey, F_EYE_W)
        P(lx + 1, 12, F_EYE_B)
        P(rx + 1, 12, F_EYE_B)
        P(lx, 12, (222, 186, 166, 255))
        P(rx, 12, (222, 186, 166, 255))
    elif eyes == "half":
        P(lx, 11, F_EYE_W)
        P(lx + 1, 11, F_EYE_W)
        P(rx, 11, F_EYE_W)
        P(rx + 1, 11, F_EYE_W)
        P(lx, 12, F_EYE_B)
        P(lx + 1, 12, F_EYE_B)
        P(rx, 12, F_EYE_B)
        P(rx + 1, 12, F_EYE_B)
        P(lx, 11, F_STUBBLE_D)
        P(rx, 11, F_STUBBLE_D)
    elif eyes == "closed":
        P(lx, 12, F_EYE_B)
        P(lx + 1, 12, F_EYE_B)
        P(rx, 12, F_EYE_B)
        P(rx + 1, 12, F_EYE_B)
        P(lx, 11, F_SKIN_SH)
        P(rx, 11, F_SKIN_SH)
    elif eyes == "happy":
        P(lx, 12, F_EYE_B)
        P(lx + 1, 11, F_EYE_B)
        P(rx, 12, F_EYE_B)
        P(rx + 1, 11, F_EYE_B)
        P(lx + 1, 12, F_EYE_B)
        P(rx + 1, 12, F_EYE_B)
    elif eyes == "angry":
        for (ex, ey) in [(lx, 11), (lx + 1, 11), (lx, 12), (lx + 1, 12), (rx, 11), (rx + 1, 11), (rx, 12), (rx + 1, 12)]:
            P(ex, ey, F_EYE_W)
        P(lx + 1, 12, F_EYE_B)
        P(rx + 1, 12, F_EYE_B)
        P(lx, 11, F_BROW)
        P(rx, 11, F_BROW)
        P(rx + 1, 11, F_BROW)
        P(lx + 1, 11, F_BROW)
    elif eyes == "pleading":
        for (ex, ey) in [(lx, 10), (lx + 1, 10), (lx, 11), (lx + 1, 11), (lx, 12), (lx + 1, 12), (rx, 10), (rx + 1, 10), (rx, 11), (rx + 1, 11), (rx, 12), (rx + 1, 12)]:
            P(ex, ey, F_EYE_W)
        P(lx, 11, F_EYE_B)
        P(lx, 12, F_EYE_B)
        P(rx, 11, F_EYE_B)
        P(rx, 12, F_EYE_B)
        P(lx + 1, 10, F_EYE_W)
        P(rx + 1, 10, F_EYE_W)
    elif eyes == "wide":
        for (ex, ey) in [(lx, 10), (lx + 1, 10), (lx, 11), (lx + 1, 11), (lx, 12), (lx + 1, 12), (rx, 10), (rx + 1, 10), (rx, 11), (rx + 1, 11), (rx, 12), (rx + 1, 12)]:
            P(ex, ey, F_EYE_W)
        P(lx, 11, F_EYE_B)
        P(lx + 1, 11, F_EYE_B)
        P(rx, 11, F_EYE_B)
        P(rx + 1, 11, F_EYE_B)

    # short moustache above the mouth (the reference photo's most recognisable facial detail)
    for (x, y) in [(17, 14), (18, 14), (19, 14), (20, 14), (21, 14), (16, 15)]:
        if c.get(ox + x, oy + y) is not None:
            P(x, y, F_STUBBLE_D)

    # mouth
    my = 15
    if mouth == "neutral":
        P(18, my + 1, F_MOUTH)
        P(19, my + 1, F_MOUTH)
        P(20, my + 1, F_MOUTH)
    elif mouth == "smile":
        P(17, my, F_MOUTH)
        P(18, my + 1, F_MOUTH)
        P(19, my + 1, F_MOUTH)
        P(20, my + 1, F_MOUTH)
        P(21, my, F_MOUTH)
    elif mouth == "grin":
        P(17, my, F_MOUTH)
        P(18, my + 1, F_MOUTH)
        P(19, my + 1, F_TEETH)
        P(20, my + 1, F_MOUTH)
        P(21, my, F_MOUTH)
        P(18, my + 2, F_MOUTH)
        P(19, my + 2, F_TEETH)
        P(20, my + 2, F_MOUTH)
    elif mouth == "o":
        P(18, my + 1, F_MOUTH)
        P(19, my + 1, F_MOUTH)
        P(18, my + 2, F_MOUTH)
        P(19, my + 2, F_MOUTH)
        P(18, my + 2, (126, 58, 60, 255))
        P(19, my + 2, (126, 58, 60, 255))
    elif mouth == "frown":
        P(17, my + 2, F_MOUTH)
        P(18, my + 1, F_MOUTH)
        P(19, my + 1, F_MOUTH)
        P(20, my + 1, F_MOUTH)
        P(21, my + 2, F_MOUTH)
    elif mouth == "yell":
        P(17, my + 1, F_MOUTH)
        P(18, my + 1, F_MOUTH)
        P(19, my + 1, F_MOUTH)
        P(20, my + 1, F_MOUTH)
        P(21, my + 1, F_MOUTH)
        P(18, my + 2, F_MOUTH)
        P(19, my + 2, F_TONGUE)
        P(20, my + 2, F_MOUTH)
        P(18, my + 1, F_TEETH)
        P(19, my + 1, F_TEETH)
        P(20, my + 1, F_TEETH)
    elif mouth == "open":
        P(18, my + 1, F_MOUTH)
        P(19, my + 1, F_MOUTH)
        P(20, my + 1, F_MOUTH)
        P(19, my + 2, F_TONGUE)
        P(20, my + 2, F_MOUTH)
    elif mouth == "sad":
        P(17, my + 1, F_MOUTH)
        P(18, my + 2, F_MOUTH)
        P(19, my + 2, F_MOUTH)
        P(20, my + 2, F_MOUTH)
        P(21, my + 1, F_MOUTH)

    # --- messy voluminous hair: dome with jagged fringe, side volume & tufts ---------------------
    def hair_px(x: int, y: int, col=F_HAIR):
        if 0 <= x < c.w and 0 <= y < c.h:
            c.set(x, y, col)

    # dome + fringe by columns (relative coordinates)
    for dx in range(-10, 10):
        tt = (dx + 0.5 + 1.2) / 9.6  # dome centred slightly to the back (left) of the face
        if abs(tt) >= 1.0:
            continue
        top = 6.2 - 5.4 * math.sqrt(1.0 - tt * tt)
        if dx <= -5:
            bottom = 10.2       # back of the head, down to the ear
        elif dx <= -3:
            bottom = 9.2
        elif dx <= 2:
            bottom = 7.8 + (1 if dx % 2 == 0 else 0)   # jagged fringe over the forehead
        elif dx <= 5:
            bottom = 8.2        # temple
        else:
            bottom = 6.8
        for dy in range(int(top + 0.99), int(bottom) + 1):
            if dy < 0:
                continue
            # shadow at the back/underside, highlight on the top-left crown
            col = F_HAIR
            if dx <= -4 or dy >= int(bottom):
                col = F_HAIR_D
            elif dy <= int(top + 0.99) + 0 and -3 <= dx <= 2:
                col = F_HAIR_HI
            hair_px(ox + 16 + dx, oy + dy, col)
    # a few strand grooves
    for (dx, dy0, dy1) in [(-2, 4, 7), (1, 3, 6), (4, 4, 7), (-5, 6, 9)]:
        for dy in range(dy0, dy1 + 1):
            rx, ry = ox + 16 + dx, oy + dy
            if c.get(rx, ry) in (F_HAIR, F_HAIR_HI):
                c.set(rx, ry, F_HAIR_D)
    # messy tufts sticking out of the silhouette (top cowlick, back fluff, front quiff)
    for (dx, dy, col) in [
        (-4, 1, F_HAIR), (-3, 0, F_HAIR), (-2, 0, F_HAIR_HI), (-1, 1, F_HAIR),
        (-8, 4, F_HAIR), (-9, 5, F_HAIR_D), (-9, 6, F_HAIR),
        (6, 2, F_HAIR), (7, 3, F_HAIR_HI), (7, 4, F_HAIR),
        (-6, 2, F_HAIR_HI), (2, 1, F_HAIR), (3, 2, F_HAIR_D),
    ]:
        hair_px(ox + 16 + dx, oy + dy, col)


# --- body ---------------------------------------------------------------------------------------


def draw_arm(c: Canvas, sx: float, sy: float, hx: float, hy: float, bend: float = 0.0, width: int = 4, front: bool = True):
    """Sweater sleeve with a ribbed cuff and a skin-coloured hand at (hx, hy)."""
    mx = (sx + hx) * 0.5 + bend
    my = (sy + hy) * 0.5 + 1.2
    col = F_SWEATER if front else F_SWEATER_D
    edge = F_SWEATER_D if front else (16, 17, 22, 255)
    c.line(sx, sy, mx, my, edge, width + 1)
    c.line(mx, my, hx, hy, edge, width + 1)
    c.line(sx, sy - 0.4, mx, my - 0.4, col, width)
    c.line(mx, my - 0.4, hx, hy - 0.4, col, width)
    if front:
        c.set(int(round(sx)), int(round(sy - 1)), F_SWEATER_HI)
        for tt in (0.4, 0.72):
            tx = sx + (mx - sx) * tt
            ty = sy + (my - sy) * tt
            c.set(int(round(tx)), int(round(ty - 1)), F_SWEATER_D)
    # cuff just before the hand, then the hand itself
    dx, dy = hx - mx, hy - my
    dist = math.hypot(dx, dy) or 1.0
    ux, uy = dx / dist, dy / dist
    cx_, cy_ = hx - ux * 1.9, hy - uy * 1.9
    c.circle(cx_, cy_, 2.2, edge)
    c.circle(cx_, cy_, 2.0, F_SWEATER if front else F_SWEATER_D)
    c.circle(hx, hy, 1.65, F_SKIN)
    c.set(int(round(hx - 1)), int(round(hy - 1)), F_SKIN_HI)


def draw_hand(c: Canvas, hx: float, hy: float):
    c.circle(hx, hy, 1.7, F_SKIN)
    c.set(int(round(hx - 1)), int(round(hy - 1)), F_SKIN_HI)


def draw_torso(c: Canvas, ox: int, oy: int, *, body_dx: int = 0):
    """Chunky black ribbed-knit sweater with a rolled collar + dark jeans waistband."""
    bx = ox + body_dx

    def P(x, y, col):
        c.set(bx + x, oy + y, col)

    # sweater body silhouette (slightly slimmer than Kent's tank top)
    for y in range(oy + 18, oy + 30):
        tt = (y - (oy + 18)) / 12.0
        half = 7.5 + 0.8 * math.sin(min(1.0, tt * 1.15) * math.pi * 0.55)
        for x in range(bx + 8, bx + 26):
            if abs((x + 0.5) - (bx + 16.4)) <= half:
                c.set(x, y, F_SWEATER)

    # ribbed knit texture: vertical ribs every 3 px, a few lighter stitches
    for y in range(oy + 20, oy + 29):
        for x in range(bx + 8, bx + 26):
            if c.get(x, y) == F_SWEATER:
                k = (x - bx) % 3
                if k == 0:
                    c.set(x, y, F_SWEATER_D)
                elif k == 1 and (y * 2 + x) % 7 == 0:
                    c.set(x, y, F_SWEATER_HI)
    # left-side & lower shadow
    for y in range(oy + 20, oy + 29):
        for x in range(bx + 8, bx + 12):
            if c.get(x, y) is not None and x <= bx + 9:
                c.set(x, y, F_SWEATER_D)
    # ribbed hem
    for x in range(bx + 8, bx + 26):
        if c.get(x, oy + 28) == F_SWEATER or c.get(x, oy + 28) == F_SWEATER_D:
            c.set(x, oy + 28, F_SWEATER_D if (x % 2 == 0) else F_COLLAR)
        if c.get(x, oy + 27) == F_SWEATER and x % 2 == 0:
            c.set(x, oy + 27, F_SWEATER_D)

    # chunky rolled collar around the neck
    collar = Canvas(c.w, c.h)
    collar.ellipse(bx + 16.3, oy + 18.6, 6.2, 2.6, F_COLLAR)
    for y in range(c.h):
        for x in range(c.w):
            col = collar.get(x, y)
            if col is None:
                continue
            ry = y - oy
            if ry > 21:
                continue
            # roll shape: round solid collar, a little taller at the back (left)
            if ry < 17 and not (bx + 11 <= x <= bx + 21):
                continue
            c.set(x, y, col)
    # collar ribs and highlight
    for x in range(bx + 12, bx + 22, 2):
        if c.get(x, oy + 18) == F_COLLAR:
            c.set(x, oy + 18, F_SWEATER_HI)
        if c.get(x, oy + 19) == F_COLLAR:
            c.set(x, oy + 19, F_SWEATER_D)
    P(14, 17, F_SWEATER_HI)
    P(15, 17, F_SWEATER_HI)
    P(12, 18, F_SWEATER_HI)

    # jeans waistband with a small belt buckle
    for y in range(oy + 29, oy + 32):
        for x in range(bx + 9, bx + 25):
            if abs((x + 0.5) - (bx + 16.5)) <= (8.1 - (y - oy - 29) * 0.35):
                c.set(x, y, F_JEANS if y > oy + 29 else F_JEANS_D)
    P(15, 30, F_BUCKLE)
    P(16, 30, F_BUCKLE)
    P(15, 31, F_JEANS_D)
    P(16, 31, F_JEANS_D)


def draw_leg(
    c: Canvas,
    hip_x: float,
    hip_y: float,
    foot_x: float,
    foot_y: float,
    ox: int = 0,
    oy: int = 0,
    width: int = 4,
    front: bool = True,
):
    """Dark jeans leg plus a dark sneaker with a pale sole."""
    col = F_JEANS if front else F_JEANS_D
    c.line(hip_x, hip_y, foot_x, foot_y, col, width)
    mid_x = (hip_x + foot_x) * 0.5
    mid_y = (hip_y + foot_y) * 0.5
    c.set(int(round(mid_x)), int(round(mid_y)), F_JEANS_HI if front else col)
    if front:
        c.set(int(round(hip_x + 1)), int(round(hip_y + 1)), F_JEANS_HI)
    fy = int(round(foot_y))
    fx = int(round(foot_x))
    c.rect(fx - 3, fy, fx + 3, fy + 2, F_SHOE if front else F_SHOE_D)
    if front:
        c.rect(fx - 2, fy, fx + 1, fy, F_SHOE_HI)
        c.rect(fx - 3, fy + 2, fx + 3, fy + 2, F_SOLE)
        c.set(fx + 2, fy + 1, F_SOLE)
    else:
        c.rect(fx - 3, fy + 2, fx + 3, fy + 2, F_SOLE_D)


def legs_data(legs: str) -> list[tuple[str, float, float]]:
    if legs == "stand":
        return [("back", 13.0, 36.0), ("front", 19.5, 36.0)]
    if legs.startswith("walk"):
        i = int(legs[4:])
        amp = 4.5
        angles = [0, 60, 120, 180, 240, 300]
        a = math.radians(angles[i % 6])
        front_dx = amp * math.cos(a)
        back_dx = -amp * math.cos(a)
        front_y = 36.0 - 1.5 * max(0.0, math.sin(a))
        back_y = 36.0 - 1.5 * max(0.0, -math.sin(a))
        return [("back", 13.0 + back_dx, back_y), ("front", 19.5 + front_dx, front_y)]
    return [("back", 13.0, 36.0), ("front", 19.5, 36.0)]


# --- poses --------------------------------------------------------------------------------------


def kent_standing(
    *,
    bob: int = 0,
    legs: str = "stand",
    arm_back: tuple[float, float] = (8.0, 27.0),
    arm_front: tuple[float, float] = (23.0, 27.0),
    arm_front_bend: float = -1.0,
    arm_back_bend: float = 1.5,
    eyes: str = "open",
    mouth: str = "neutral",
    brows: str = "neutral",
    anger: int = 0,
    head_dx: int = 0,
    head_dy: int = 0,
    body_dx: int = 0,
    prop: tuple[str, bool, int, int, int, bool] | None = None,
    extra_lines: list[tuple[int, int, int, int, tuple[int, int, int, int]]] | None = None,
    look: int = 0,
) -> Canvas:
    """Full 32x40 frame of the friend standing / walking / gesturing, facing right."""
    c = Canvas(32, 40)
    if legs == "stand":
        feet = [("back", 13.0, 36.0), ("front", 19.5, 36.0)]
    else:
        feet = legs_data(legs)
    sb_y = 20 + bob
    bx, by = arm_back
    draw_arm(c, 10.5 + body_dx, sb_y, bx, by + bob, bend=arm_back_bend, front=False)
    for name, fx, fy in feet:
        if name == "back":
            draw_leg(c, 13.0, 30 + bob, fx, fy, front=False, width=4)
    for name, fx, fy in feet:
        if name == "front":
            draw_leg(c, 19.0, 30 + bob, fx, fy, front=True, width=4)
    draw_torso(c, 0, bob, body_dx=body_dx)
    fx, fy = arm_front
    draw_arm(c, 22.0 + body_dx, sb_y, fx, fy + bob, bend=arm_front_bend, front=True)
    draw_head(c, head_dx, bob + head_dy, eyes=eyes, mouth=mouth, brows=brows, anger=anger, look=look)
    if extra_lines:
        for (x0, y0, x1, y1, col) in extra_lines:
            c.line(x0, y0, x1, y1, col)
    c.outline(OUT)
    if prop is not None:
        kind, empty, px, py, rot, flip = prop
        img = make_posture(kind, empty, flip=flip, rotate=rot)
        c.paste_image(img, px, py + bob)
    return c


def kent_sitting(
    *,
    asleep: bool = False,
    bob: int = 0,
    arm_hand: tuple[float, float] = (20.0, 27.0),
    bubble_z: bool = True,
    frame: int = 0,
) -> Canvas:
    """Friend sitting on the floor (resting / sleeping), facing right, legs stretched to the right."""
    c = Canvas(32, 40)
    # stretched jeans legs
    for i, (ly, col) in enumerate([(35.0, F_JEANS), (32.0, F_JEANS_D)]):
        y = int(ly)
        c.rect(14, y, 26, y + 2, col)
        c.rect(15, y, 24, y, F_JEANS_HI if i == 1 else col)
    # sneakers at the right end
    c.rect(25, 34, 30, 36, F_SHOE)
    c.rect(26, 34, 29, 34, F_SHOE_HI)
    c.rect(25, 36, 30, 36, F_SOLE)
    c.rect(24, 31, 29, 33, F_SHOE_D)
    c.rect(25, 31, 28, 31, F_SHOE)
    c.rect(24, 33, 29, 33, F_SOLE_D)
    # torso sits low
    ty = 5 + bob
    draw_torso(c, 0, ty)
    draw_arm(c, 21.0, 20 + ty, arm_hand[0], arm_hand[1] + bob, bend=-2.0, front=True)
    draw_arm(c, 9.0, 20 + ty, 14.0, 25 + ty, bend=1.0, front=False)
    eyes = "closed" if asleep else "half"
    mouth = "o" if asleep else "neutral"
    head_bob = (1 if frame % 2 == 0 else 2) if asleep else bob
    draw_head(c, 0, 5 + head_bob + (2 if asleep else 0), eyes=eyes, mouth=mouth, brows="sad" if asleep else "neutral")
    c.outline(OUT)
    if asleep and bubble_z:
        zc = (236, 240, 250, 255)
        ox, oy = (23, 4) if frame % 2 == 0 else (24, 2)
        if frame % 2 == 0:
            c.line(ox, oy, ox + 3, oy, zc)
            c.set(ox + 2, oy + 1, zc)
            c.set(ox + 1, oy + 2, zc)
            c.line(ox, oy + 3, ox + 3, oy + 3, zc)
            c.set(ox + 4, oy - 2, zc)
            c.set(ox + 5, oy - 3, zc)
        else:
            c.set(ox, oy, zc)
            c.set(ox + 1, oy + 1, zc)
            c.set(ox, oy + 2, zc)
            c.line(ox, oy, ox + 2, oy, zc)
            c.line(ox, oy + 2, ox + 2, oy + 2, zc)
    return c


def kent_lying(*, frame: int = 0, asleep: bool = False) -> Canvas:
    """Friend lying on his back on the floor (prank `lie_down`). Head on the right, feet on the left."""
    c = Canvas(32, 40)
    # legs to the left
    c.rect(3, 29, 12, 31, F_JEANS_D)
    c.rect(4, 29, 11, 29, F_JEANS_HI)
    c.rect(3, 33, 12, 36, F_JEANS)
    c.rect(4, 34, 11, 34, F_JEANS_HI)
    c.rect(3, 36, 12, 36, F_JEANS_D)
    # sneakers at the far left
    c.rect(0, 29, 3, 31, F_SHOE_D)
    c.rect(0, 33, 4, 36, F_SHOE)
    c.rect(1, 33, 3, 33, F_SHOE_HI)
    c.rect(0, 36, 4, 36, F_SOLE)
    # waistband
    c.rect(11, 28, 13, 37, F_JEANS_D)
    c.set(12, 30, F_BUCKLE)
    c.set(12, 31, F_BUCKLE)
    # torso: sweater with knit ribs
    c.ellipse(16.6, 32.4, 5.0, 6.1, F_SWEATER)
    c.rect(12, 27, 19, 37, F_SWEATER)
    for (x, y) in [
        (13, 27), (14, 27), (15, 27), (16, 27), (17, 28), (18, 28), (19, 29),
        (14, 37), (15, 38), (16, 38), (17, 38), (18, 37), (19, 36), (20, 34),
    ]:
        if c.get(x, y) == F_SWEATER:
            c.set(x, y, F_SWEATER_D)
    for (x, y) in [(15, 30), (16, 30), (17, 30), (15, 34), (16, 34), (17, 34), (14, 32), (18, 32)]:
        if c.get(x, y) == F_SWEATER:
            c.set(x, y, F_SWEATER_HI if (x + y) % 2 == 0 else F_SWEATER_D)
    # rolled collar around the neck
    c.ellipse(20.2, 32.6, 1.8, 4.3, F_COLLAR)
    # arms: one resting on the belly, one flung over the head
    draw_arm(c, 15.5, 29.0, 15.0, 34.0, bend=-1.5, front=True)
    draw_arm(c, 18.0, 27.5, 23.0, 23.0, bend=1.0, front=True)
    # head (upright at the right end; chin/neck hidden behind the collar)
    draw_head(
        c, 7, 20,
        eyes="closed" if asleep or frame % 2 == 0 else "half",
        mouth="o" if asleep or frame % 2 == 0 else "smile",
        brows="sad" if asleep else "neutral",
    )
    if not asleep:
        star = (252, 224, 92, 255)
        for (sx, sy) in [(21, 17), (25, 18)]:
            c.set(sx, sy, star)
            c.set(sx + 1, sy, star)
            c.set(sx - 1, sy, star)
            c.set(sx, sy + 1, star)
            c.set(sx, sy - 1, star)
        pos = [(12, 18), (28, 21)][frame % 2]
        c.set(pos[0], pos[1], star)
        c.set(pos[0] + 1, pos[1], star)
        c.set(pos[0], pos[1] + 1, star)
    c.outline(OUT)
    return c


def make_laptop() -> Canvas:
    """Small open laptop (18x12) the friend types on: screen with code lines + keyboard deck."""
    c = Canvas(18, 12)
    # screen bezel
    c.rect(2, 0, 15, 7, F_LAPTOP_D)
    c.rect(3, 1, 14, 6, F_LAPTOP)
    # display with lines of "code"
    c.rect(4, 2, 13, 5, F_SCREEN_D)
    c.rect(4, 2, 13, 2, F_SCREEN)
    c.set(5, 3, F_CODE)
    c.set(6, 3, F_CODE)
    c.set(7, 3, F_CODE2)
    c.set(5, 4, F_CODE2)
    c.set(6, 4, F_CODE2)
    c.set(9, 4, F_CODE)
    c.set(10, 4, F_CODE)
    c.set(11, 4, F_CODE)
    c.set(5, 5, F_CODE)
    c.set(6, 5, F_CODE)
    c.set(8, 5, F_CODE2)
    # hinge + keyboard deck
    c.rect(0, 8, 17, 10, F_LAPTOP)
    c.rect(0, 8, 17, 8, F_LAPTOP_D)
    for x in range(1, 17, 2):
        c.set(x, 9, F_KEYS)
        if x + 1 < 17:
            c.set(x + 1, 9, (52, 54, 68, 255))
    c.rect(5, 10, 12, 10, (74, 78, 96, 255))
    c.outline(OUT)
    return c


# --- animation sheets ---------------------------------------------------------------------------


def make_drink_frames(kind: str) -> list[Canvas]:
    """8-frame sip sequence with a bottle of the given kind, same timing as Kent's clips."""
    frames: list[Canvas] = []
    frames.append(
        kent_standing(
            eyes="open", mouth="smile",
            arm_front=(24.0, 18.0), arm_front_bend=-2.0,
            prop=(kind, False, 22, 9, 0, False),
        )
    )
    # 1-6: bottle at the mouth. `rotate=90` turns the upright bottle 90° counter-clockwise, so
    # the neck/cap (originally at the top) ends up on the LEFT — at the character's lips — while
    # the bottom of the bottle sticks out to the right, where the hand holds it.
    poses = [
        # (mouth, eyes, tilt, prop_x, prop_y)
        ("open", "half", 1, 19, 11),
        ("o", "half", 1, 19, 11),
        ("o", "closed", 2, 18, 12),
        ("o", "closed", 1, 19, 11),
        ("o", "closed", 2, 18, 12),
        ("o", "closed", 1, 19, 11),
    ]
    for mouth, eyes, tilt, px, py in poses:
        frames.append(
            kent_standing(
                eyes=eyes, mouth=mouth, head_dy=tilt, head_dx=-1 if tilt else 0,
                arm_front=(32.0, 14.5 + tilt), arm_front_bend=-2.5, arm_back=(8.0, 26.0),
                prop=(kind, False, px, py, 90, False),
            )
        )
    frames.append(
        kent_standing(
            eyes="happy", mouth="smile",
            arm_front=(23.5, 19.0), arm_front_bend=-2.0, arm_back=(8.0, 26.5),
            prop=(kind, False, 23, 11, 0, False),
        )
    )
    return frames


def build_kent_sheets() -> dict[str, tuple[object, float]]:
    """Returns animation name -> (sheet image, fps). Frames are 32x40, same set as Kent."""
    sheets: dict[str, tuple[object, float]] = {}

    idle = [
        kent_standing(bob=0, eyes="open", mouth="neutral"),
        kent_standing(bob=1, eyes="open", arm_front=(23.0, 27.0)),
        kent_standing(bob=1, eyes="half", head_dx=0),
        kent_standing(bob=0, eyes="open", look=-1, arm_front=(22.5, 27.0)),
    ]
    sheets["idle"] = (frames_to_sheet(idle), 3.0)

    walk = []
    angles = [0, 60, 120, 180, 240, 300]
    for i, deg in enumerate(angles):
        a = math.radians(deg)
        bob = -1 if abs(math.cos(a)) < 0.4 else 0
        swing = -3.2 * math.cos(a)
        walk.append(
            kent_standing(
                bob=bob,
                legs=f"walk{i}",
                arm_front=(23.0 + swing, 26.5 - max(0.0, -swing) * 0.3),
                arm_back=(8.5 - swing * 0.7, 26.5),
                eyes="open", mouth="neutral", head_dx=0,
            )
        )
    sheets["walk"] = (frames_to_sheet(walk), 9.0)

    turn = [
        kent_standing(bob=0, legs="stand", arm_front=(21.5, 26.5), head_dx=-1),
        kent_standing(bob=1, legs="stand", arm_front=(23.5, 26.0), head_dx=1),
    ]
    sheets["turn"] = (frames_to_sheet(turn), 6.0)

    sit = [kent_sitting(frame=0), kent_sitting(frame=1, bob=1)]
    sheets["sit"] = (frames_to_sheet(sit), 1.5)

    sleeping = [kent_sitting(asleep=True, frame=0), kent_sitting(asleep=True, frame=1, bob=1)]
    sheets["sleeping"] = (frames_to_sheet(sleeping), 1.6)

    lying = [kent_lying(frame=0), kent_lying(frame=1)]
    sheets["lying"] = (frames_to_sheet(lying), 2.5)

    for kind in ("beer", "vodka", "cola", "water"):
        sheets[f"drink_{kind}"] = (frames_to_sheet(make_drink_frames(kind)), 4.0)
    sheets["drink"] = (frames_to_sheet(make_drink_frames("beer")), 4.0)

    # angry: 4 frames, red face, steam, shaking
    angry = []
    for f in range(4):
        dx = [0, 1, 0, -1][f]
        fr = kent_standing(
            bob=1 if f % 2 else 0, body_dx=dx,
            arm_front=(24.0, 24.0 + (f % 2)), arm_front_bend=-3.0,
            arm_back=(6.0, 24.0), arm_back_bend=3.0,
            eyes="angry", mouth="yell" if f % 2 == 0 else "frown", brows="angry", anger=3, look=0,
        )
        steam_col = F_STEAM if f % 2 == 0 else (244, 240, 230, 150)
        fr.rect(24 + dx, 5, 25 + dx, 5, steam_col)
        fr.rect(26 + dx, 4, 27 + dx, 4, steam_col)
        fr.rect(2 + dx, 6, 3 + dx, 6, steam_col)
        fr.rect(1 + dx, 5, 2 + dx, 5, steam_col)
        angry.append(fr)
    sheets["angry"] = (frames_to_sheet(angry), 6.0)

    # happy: 4 frames, arms up, bouncing
    happy = []
    for f in range(4):
        up = 1 if f % 2 == 0 else -1
        happy.append(
            kent_standing(
                bob=1 if f % 2 == 0 else 0,
                arm_front=(24.5, 12.0 + up), arm_front_bend=-2.0,
                arm_back=(7.0, 12.0 + up), arm_back_bend=2.0,
                eyes="happy", mouth="grin", brows="up",
            )
        )
    sheets["happy"] = (frames_to_sheet(happy), 5.0)

    # begging: 4 frames, hands clasped forward
    begging = []
    for f in range(4):
        dx = [0, 1, 0, -1][f]
        begging.append(
            kent_standing(
                bob=1, body_dx=dx,
                arm_front=(26.0, 21.5 + (f % 2)), arm_front_bend=-2.5,
                arm_back=(24.0, 23.0 + (f % 2)), arm_back_bend=4.0,
                eyes="pleading", mouth="sad" if f % 2 == 0 else "open", brows="sad",
            )
        )
    sheets["begging"] = (frames_to_sheet(begging), 4.0)

    # working: 4 frames typing on the laptop (the friend is the laptop guy)
    laptop_img = make_laptop().to_image()
    working = []
    for f in range(4):
        fr = kent_standing(
            bob=1 if f % 2 else 0,
            arm_front=(21.5, 24.0 + (f % 2)), arm_front_bend=-1.5,
            arm_back=(12.0, 24.0 + ((f + 1) % 2)), arm_back_bend=1.5,
            eyes="open" if f != 2 else "half", mouth="neutral" if f != 3 else "smile",
            brows="neutral", head_dy=1 if f in (1, 3) else 0, look=1,
        )
        fr.paste_image(laptop_img, 8, 21)
        # hands on the keyboard (tapping alternates between the two frames)
        fx1, fy1 = 14 + (1 if f % 2 == 0 else 0), 30 + (0 if f % 2 == 0 else 1)
        fx2, fy2 = 19 + (0 if f % 2 == 0 else 1), 30 + (1 if f % 2 == 0 else 0)
        draw_hand(fr, fx1, fy1)
        draw_hand(fr, fx2, fy2)
        working.append(fr)
    sheets["working"] = (frames_to_sheet(working), 4.0)

    # interacting: 4 frames waving / talking
    interacting = []
    for f in range(4):
        wave = [0, 2, 0, -2][f]
        interacting.append(
            kent_standing(
                bob=0 if f % 2 else 1,
                arm_front=(26.0 + wave, 13.0), arm_front_bend=-2.0,
                arm_back=(8.0, 26.5),
                eyes="open" if f != 3 else "happy",
                mouth="open" if f % 2 == 0 else "smile",
                brows="neutral" if f != 1 else "up",
            )
        )
    sheets["interacting"] = (frames_to_sheet(interacting), 5.0)

    return sheets


def _paste_image(self: Canvas, img: Image.Image, ox: int, oy: int):
    px = img.load()
    for y in range(img.height):
        for x in range(img.width):
            col = px[x, y]
            if col[3] > 0:
                self.set(ox + x, oy + y, (col[0], col[1], col[2], col[3]))


Canvas.paste_image = _paste_image  # type: ignore[attr-defined]


def build_tray_icon() -> Image.Image:
    """32x32 tray icon: the updated Kent head with messy hair and a happy grin."""
    scratch = Canvas(32, 40)
    draw_head(scratch, 0, 1, eyes="happy", mouth="grin", brows="neutral", blush=2)
    img = scratch.to_image()
    # head with hair spans roughly x 5..30, y 0..24 -> crop 24x24 and scale nearest to 32x32
    crop = img.crop((6, 0, 30, 24)).resize((32, 32), Image.Resampling.NEAREST)
    out = Image.new("RGBA", (32, 32), (0, 0, 0, 0))
    out.alpha_composite(crop)
    return out
