"""Renders a zoomed contact sheet of all generated pixel art for visual review."""

from __future__ import annotations

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from PIL import Image, ImageDraw  # noqa: E402
import pixel_art as pa  # noqa: E402


def checker(w: int, h: int, step: int = 8) -> Image.Image:
    bg = Image.new("RGBA", (w, h), (120, 130, 140, 255))
    px = bg.load()
    for y in range(h):
        for x in range(w):
            if ((x // step) + (y // step)) % 2 == 0:
                px[x, y] = (132, 142, 152, 255)
    return bg


def main():
    out_dir = sys.argv[1] if len(sys.argv) > 1 else os.environ.get("TEMP", ".") + "/opencode"
    os.makedirs(out_dir, exist_ok=True)
    sheets = pa.build_kent_sheets()
    scale = 6
    margin = 12
    label_w = 120
    rows = list(sheets.items())
    max_frames = max(img.width // 32 for img, _ in sheets.values())
    cell_w = 32 * scale
    cell_h = 40 * scale
    gap = 10
    W = label_w + max_frames * (cell_w + gap) + margin
    H = margin + len(rows) * (cell_h + gap) + margin
    sheet = checker(W, H, 12)
    draw = ImageDraw.Draw(sheet)
    for ri, (name, (img, fps)) in enumerate(rows):
        y = margin + ri * (cell_h + gap)
        draw.text((8, y + 10), f"{name}\n{img.width // 32}f {fps:g}fps", fill=(250, 250, 250, 255))
        frames = img.width // 32
        for fi in range(frames):
            fr = img.crop((fi * 32, 0, fi * 32 + 32, 40)).resize((cell_w, cell_h), Image.Resampling.NEAREST)
            sheet.alpha_composite(fr, (label_w + fi * (cell_w + gap), y))
    sheet.save(os.path.join(out_dir, "kent_contact.png"))

    # items & icons strip, enlarger scale
    items = [
        ("beer", pa.make_bottle("beer").to_image()),
        ("empty_beer", pa.make_bottle("beer", True).to_image()),
        ("vodka", pa.make_bottle("vodka").to_image()),
        ("empty_vodka", pa.make_bottle("vodka", True).to_image()),
        ("cola", pa.make_bottle("cola").to_image()),
        ("empty_cola", pa.make_bottle("cola", True).to_image()),
        ("water", pa.make_bottle("water").to_image()),
        ("empty_water", pa.make_bottle("water", True).to_image()),
        ("paper", pa.make_crumpled_paper().to_image()),
        ("bin", pa.make_trash_bin().to_image()),
        ("folder", pa.make_fake_folder().to_image()),
        ("txt", pa.make_fake_txt().to_image()),
        ("app", pa.make_fake_app().to_image()),
        ("trash", pa.make_fake_trash().to_image()),
        ("tray", pa.build_tray_icon()),
    ]
    sc = 4
    W2 = 40 + len(items) * 70
    strip = checker(W2, 140, 10)
    x = 10
    for name, img in items:
        big = img.resize((img.width * sc, img.height * sc), Image.Resampling.NEAREST)
        if big.height > 110:
            big = img.resize((img.width * 3, img.height * 3), Image.Resampling.NEAREST)
        strip.alpha_composite(big, (x, 100 - big.height if big.height <= 100 else 6))
        ImageDraw.Draw(strip).text((x, 118), name, fill=(250, 250, 250, 255))
        x += 70
    strip.save(os.path.join(out_dir, "kent_items.png"))
    print("saved to", out_dir)


if __name__ == "__main__":
    main()
