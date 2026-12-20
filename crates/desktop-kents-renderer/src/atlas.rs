//! Runtime texture atlas: character sprite sheets, item sprites, UI sprites and rasterized font
//! glyphs are packed into one RGBA8 texture (premultiplied alpha) that the single render pipeline
//! samples with nearest filtering.

use desktop_kents_core::text;
use std::collections::HashMap;

/// Initial atlas side length in pixels. 2048 is the minimum width that fits the built-in Kent
/// pack's 8-frame 128 px strips (1024 px + padding); memory is 2048 × 2048 × 4 = 16 MiB.
pub const ATLAS_INITIAL_SIZE: u32 = 2048;
/// Maximum atlas side length (growing stops here and oversized additions are skipped).
pub const ATLAS_MAX_SIZE: u32 = 4096;
/// Empty border around every packed region to avoid edge bleeding.
const PAD: u32 = 2;

/// Location of one sprite sheet (one animation clip, one item sprite or one UI sprite) in the atlas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetEntry {
    /// UV rectangle of the whole sheet: `[u0, v0, u1, v1]`.
    pub uv: [f32; 4],
    /// Number of horizontal frames in the sheet.
    pub frames: u32,
    /// Frame size in sheet pixels.
    pub frame_w: u32,
    pub frame_h: u32,
    /// Sheet size in pixels.
    pub width: u32,
    pub height: u32,
}

/// Atlas placement and layout metrics of one rasterized glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphEntry {
    pub uv: [f32; 4],
    pub xmin: i32,
    pub ymin: i32,
    pub width: u32,
    pub height: u32,
    pub advance: f32,
}

#[derive(Clone, Copy, Debug)]
struct Shelf {
    y: u32,
    h: u32,
    x: u32,
}

/// Rectangular dirty region (atlas pixels) waiting to be uploaded to the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// CPU-side atlas: pixel storage, shelf packer, sheet table and glyph cache.
pub struct Atlas {
    width: u32,
    height: u32,
    /// RGBA8 premultiplied pixels (`width * height * 4` bytes).
    pub pixels: Vec<u8>,
    shelves: Vec<Shelf>,
    used_height: u32,
    /// Bounding box of changes since the last [`Atlas::take_dirty`].
    dirty: Option<DirtyRect>,
    /// True when the texture must be re-created / fully re-uploaded (initial state or growth).
    pub full_dirty: bool,
    sheets: HashMap<String, SheetEntry>,
    glyphs: HashMap<(char, u32), GlyphEntry>,
    white_uv: [f32; 4],
}

impl Default for Atlas {
    fn default() -> Self {
        Self::new()
    }
}

impl Atlas {
    pub fn new() -> Self {
        let size = ATLAS_INITIAL_SIZE;
        let mut atlas = Self {
            width: size,
            height: size,
            pixels: vec![0u8; (size * size * 4) as usize],
            shelves: Vec::new(),
            used_height: 0,
            dirty: None,
            full_dirty: true,
            sheets: HashMap::new(),
            glyphs: HashMap::new(),
            white_uv: [0.0; 4],
        };
        // Pixel (0, 0) is an opaque white texel used for solid-colour geometry.
        atlas.pixels[0..4].copy_from_slice(&[255, 255, 255, 255]);
        atlas.shelves.push(Shelf { y: 0, h: 1, x: 1 });
        atlas.used_height = 1;
        atlas.white_uv = atlas.uv_rect(0, 0, 1, 1);
        atlas
    }

    #[inline]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[inline]
    pub fn height(&self) -> u32 {
        self.height
    }

    #[inline]
    pub fn white_uv(&self) -> [f32; 4] {
        self.white_uv
    }

    pub fn sheet(&self, key: &str) -> Option<&SheetEntry> {
        self.sheets.get(key)
    }

    pub fn has_sheet(&self, key: &str) -> bool {
        self.sheets.contains_key(key)
    }

    fn uv_rect(&self, x: u32, y: u32, w: u32, h: u32) -> [f32; 4] {
        let fw = self.width as f32;
        let fh = self.height as f32;
        [
            x as f32 / fw,
            y as f32 / fh,
            (x + w) as f32 / fw,
            (y + h) as f32 / fh,
        ]
    }

    fn mark_dirty(&mut self, x: u32, y: u32, w: u32, h: u32) {
        self.dirty = Some(match self.dirty {
            None => DirtyRect { x, y, w, h },
            Some(d) => {
                let x0 = d.x.min(x);
                let y0 = d.y.min(y);
                let x1 = (d.x + d.w).max(x + w);
                let y1 = (d.y + d.h).max(y + h);
                DirtyRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
            }
        });
    }

    /// Takes the dirty region to upload (clears it). `full_dirty` must be checked separately.
    pub fn take_dirty(&mut self) -> Option<DirtyRect> {
        self.dirty.take()
    }

    /// Allocates `w × h` pixels (plus padding). Grows the atlas height (up to [`ATLAS_MAX_SIZE`])
    /// when no shelf has room. Returns the top-left corner in atlas pixels.
    fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if w == 0 || h == 0 || w + PAD > self.width {
            return None;
        }
        loop {
            if let Some(pos) = self.try_alloc(w, h) {
                return Some(pos);
            }
            if self.height >= ATLAS_MAX_SIZE || self.height * 2 > ATLAS_MAX_SIZE {
                return None;
            }
            self.grow_height();
        }
    }

    fn try_alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let pw = w + PAD;
        // Best fit among existing shelves: the shortest shelf that can hold the region.
        let mut best: Option<usize> = None;
        for (i, shelf) in self.shelves.iter().enumerate() {
            if shelf.h >= h && shelf.x + pw <= self.width {
                if best.is_none_or(|b| shelf.h < self.shelves[b].h) {
                    best = Some(i);
                }
            }
        }
        if let Some(i) = best {
            let shelf = &mut self.shelves[i];
            let (x, y) = (shelf.x, shelf.y);
            shelf.x += pw;
            return Some((x, y));
        }
        if self.used_height + h > self.height {
            return None;
        }
        let y = self.used_height;
        self.used_height += h + PAD;
        self.shelves.push(Shelf { y, h, x: pw });
        Some((0, y))
    }

    /// Doubles the atlas height, preserving all previously packed pixels.
    fn grow_height(&mut self) {
        let new_height = (self.height * 2).min(ATLAS_MAX_SIZE);
        let mut pixels = vec![0u8; (self.width * new_height * 4) as usize];
        let old_bytes = self.pixels.len();
        pixels[..old_bytes].copy_from_slice(&self.pixels);
        self.pixels = pixels;
        self.height = new_height;
        self.full_dirty = true;
        self.dirty = None;
    }

    fn write_region(&mut self, x: u32, y: u32, w: u32, h: u32, rgba: &[u8]) {
        debug_assert_eq!(rgba.len(), (w * h * 4) as usize);
        for row in 0..h {
            let dst = (((y + row) * self.width + x) * 4) as usize;
            let src = (row * w * 4) as usize;
            self.pixels[dst..dst + (w * 4) as usize].copy_from_slice(&rgba[src..src + (w * 4) as usize]);
        }
        if !self.full_dirty {
            self.mark_dirty(x, y, w, h);
        }
    }

    /// Adds an RGBA8 image (non-premultiplied, as decoded from PNG) as a sheet under `key`.
    /// Returns false when the key already exists or the image does not fit into the atlas.
    pub fn add_rgba_sheet(&mut self, key: &str, width: u32, height: u32, rgba: &[u8], frames: u32) -> bool {
        if self.sheets.contains_key(key) {
            return true;
        }
        if rgba.len() != (width as usize) * (height as usize) * 4 {
            tracing::warn!("atlas: image '{key}' has inconsistent pixel data");
            return false;
        }
        let Some((x, y)) = self.alloc(width, height) else {
            tracing::warn!("atlas: no room for sheet '{key}' ({width}x{height})");
            return false;
        };
        // Premultiply alpha so the texture blends with premultiplied-alpha pipeline state.
        let mut data = rgba.to_vec();
        for px in data.chunks_exact_mut(4) {
            let a = px[3] as u32;
            if a != 255 {
                px[0] = (px[0] as u32 * a / 255) as u8;
                px[1] = (px[1] as u32 * a / 255) as u8;
                px[2] = (px[2] as u32 * a / 255) as u8;
            }
        }
        self.write_region(x, y, width, height, &data);
        let entry = SheetEntry {
            uv: self.uv_rect(x, y, width, height),
            frames: frames.max(1),
            frame_w: width / frames.max(1),
            frame_h: height,
            width,
            height,
        };
        self.sheets.insert(key.to_string(), entry);
        true
    }

    /// Decodes a PNG and adds it as a sheet. Invalid or oversized images are skipped with a log.
    pub fn add_png_sheet(&mut self, key: &str, png: &[u8], frames: u32) -> bool {
        if self.sheets.contains_key(key) {
            return true;
        }
        let image = match image::load_from_memory(png) {
            Ok(image) => image.to_rgba8(),
            Err(err) => {
                tracing::warn!("atlas: cannot decode PNG for '{key}': {err}");
                return false;
            }
        };
        let (w, h) = image.dimensions();
        if w == 0 || h == 0 || w > ATLAS_MAX_SIZE || h > ATLAS_MAX_SIZE {
            tracing::warn!("atlas: sheet '{key}' has unsupported size {w}x{h}");
            return false;
        }
        self.add_rgba_sheet(key, w, h, &image.into_raw(), frames)
    }

    /// Returns the glyph entry for `ch` at pixel size `px`, rasterizing and packing it on demand.
    /// Raster sizes are quantized to 0.05 px so the cache stays bounded.
    pub fn glyph(&mut self, ch: char, px: f32) -> GlyphEntry {
        let px = if px.is_finite() { px.clamp(4.0, 512.0) } else { 12.0 };
        let size_key = (px * 20.0).round().max(1.0) as u32;
        if let Some(entry) = self.glyphs.get(&(ch, size_key)) {
            return *entry;
        }
        let raster_px = size_key as f32 / 20.0;
        let (metrics, bitmap) = text::font().rasterize(ch, raster_px);
        let empty = GlyphEntry {
            uv: self.white_uv,
            xmin: metrics.xmin,
            ymin: metrics.ymin,
            width: 0,
            height: 0,
            advance: metrics.advance_width,
        };
        let w = metrics.width as u32;
        let h = metrics.height as u32;
        if w == 0 || h == 0 || bitmap.len() != (w * h) as usize {
            self.glyphs.insert((ch, size_key), empty);
            return empty;
        }
        // Coverage-based antialiasing: a hard threshold drops 1-pixel strokes of the pixel font
        // at small sizes (10 px). A 1.3× gain compensates for sub-pixel stroke coverage so body
        // text stays legible on any desktop background. White premultiplied: rgb = alpha = a.
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for (i, cov) in bitmap.iter().enumerate() {
            let a = ((*cov as f32) * 1.3).round().clamp(0.0, 255.0) as u8;
            rgba[i * 4] = a;
            rgba[i * 4 + 1] = a;
            rgba[i * 4 + 2] = a;
            rgba[i * 4 + 3] = a;
        }
        let Some((x, y)) = self.alloc(w, h) else {
            tracing::warn!("atlas: no room for glyph {ch:?} at {raster_px}px");
            self.glyphs.insert((ch, size_key), empty);
            return empty;
        };
        self.write_region(x, y, w, h, &rgba);
        let entry = GlyphEntry {
            uv: self.uv_rect(x, y, w, h),
            xmin: metrics.xmin,
            ymin: metrics.ymin,
            width: w,
            height: h,
            advance: metrics.advance_width,
        };
        self.glyphs.insert((ch, size_key), entry);
        entry
    }

    /// Number of cached rasterized glyphs (all sizes).
    pub fn glyph_count(&self) -> usize {
        self.glyphs.len()
    }

    pub fn sheet_count(&self) -> usize {
        self.sheets.len()
    }
}

/// Registers all sprite sheets, item sprites and optional `ui/*.png` sprites of one character
/// pack into `atlas`.
///
/// Atlas keys: `"{pack_id}:{animation_name}"` for animation clips, `"{pack_id}:{item_sprite}"` for
/// item sprites and `"ui:{name}"` for UI sprites.
pub fn register_pack_assets(atlas: &mut Atlas, pack: &desktop_kents_core::characters::CharacterPack) {
    let pack_id = pack.manifest.id.as_str();
    for (name, anim) in &pack.definition.animations {
        if let Some(bytes) = pack.asset(&anim.sheet) {
            atlas.add_png_sheet(&format!("{pack_id}:{name}"), bytes, anim.frames.max(1));
        }
    }
    for item in &pack.definition.items {
        if let Some(bytes) = pack.asset(&item.sprite) {
            atlas.add_png_sheet(&format!("{pack_id}:{}", item.sprite), bytes, 1);
        }
    }
    for (path, bytes) in &pack.assets.files {
        if let Some(rest) = path.strip_prefix("ui/") {
            if let Some(name) = rest.strip_suffix(".png") {
                if !name.contains('/') {
                    atlas.add_png_sheet(&format!("ui:{name}"), bytes, 1);
                }
            }
        }
    }
}

/// Registers UI sprites from `(name, png_bytes)` pairs under `"ui:{name}"`.
pub fn register_ui_assets(atlas: &mut Atlas, assets: &[(&str, &[u8])]) {
    for (name, bytes) in assets {
        atlas.add_png_sheet(&format!("ui:{name}"), bytes, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(rgba));
        let mut cursor = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut cursor, image::ImageFormat::Png)
            .unwrap();
        cursor.into_inner()
    }

    #[test]
    fn white_pixel_and_uvs_are_valid() {
        let atlas = Atlas::new();
        let uv = atlas.white_uv();
        assert!(uv[0] >= 0.0 && uv[2] <= 1.0 && uv[1] >= 0.0 && uv[3] <= 1.0);
        assert_eq!(&atlas.pixels[0..4], &[255, 255, 255, 255]);
        assert!(atlas.full_dirty);
    }

    #[test]
    fn sheets_are_packed_with_frames_and_alpha_is_premultiplied() {
        let mut atlas = Atlas::new();
        // Pretend the initial full atlas has already been uploaded to the GPU.
        atlas.full_dirty = false;
        // 4 frames of 8x6 → sheet 32x6, semi-transparent red.
        let png = solid_png(32, 6, [255, 0, 0, 128]);
        assert!(atlas.add_png_sheet("pack:anim", &png, 4));
        assert!(atlas.has_sheet("pack:anim"));
        // Duplicate keys are ignored (first registration wins).
        assert!(atlas.add_png_sheet("pack:anim", &png, 4));
        assert_eq!(atlas.sheet_count(), 1);

        let entry = *atlas.sheet("pack:anim").unwrap();
        assert_eq!(entry.frames, 4);
        assert_eq!(entry.frame_w, 8);
        assert_eq!(entry.frame_h, 6);
        assert!(entry.uv[0] >= 0.0 && entry.uv[2] <= 1.0 && entry.uv[1] >= 0.0 && entry.uv[3] <= 1.0);
        assert!(entry.uv[2] > entry.uv[0] && entry.uv[3] > entry.uv[1]);

        // Find the packed region in the pixel buffer and check premultiplied red.
        let x = (entry.uv[0] * atlas.width() as f32).round() as u32;
        let y = (entry.uv[1] * atlas.height() as f32).round() as u32;
        let idx = ((y * atlas.width() + x) * 4) as usize;
        assert_eq!(atlas.pixels[idx], 128, "red premultiplied by alpha 128/255");
        assert_eq!(atlas.pixels[idx + 1], 0);
        assert_eq!(atlas.pixels[idx + 3], 128);

        let dirty = atlas.take_dirty().expect("dirty region recorded");
        assert!(dirty.w >= 32 && dirty.h >= 6);
        assert!(atlas.take_dirty().is_none(), "dirty flag cleared after take");
    }

    #[test]
    fn invalid_png_is_rejected_without_panicking() {
        let mut atlas = Atlas::new();
        assert!(!atlas.add_png_sheet("broken", b"not a png", 1));
        assert!(!atlas.has_sheet("broken"));
        assert_eq!(atlas.sheet_count(), 0);
    }

    #[test]
    fn glyphs_are_rasterized_cached_and_non_empty() {
        let mut atlas = Atlas::new();
        let a = atlas.glyph('К', 15.0);
        assert!(a.width > 0 && a.height > 0, "Cyrillic glyph rasterized");
        assert!(a.advance > 0.0);
        let again = atlas.glyph('К', 15.0);
        assert_eq!(a, again, "cached entry is returned");
        // Different size → different rasterization.
        let big = atlas.glyph('К', 30.0);
        assert!(big.height > a.height);
        // Space is empty but has an advance.
        let space = atlas.glyph(' ', 15.0);
        assert_eq!(space.width, 0);
        assert!(space.advance > 0.0);
        assert_eq!(atlas.glyph_count(), 3);

        // The glyph bitmap contains visible (bright) premultiplied-white pixels.
        let x = (a.uv[0] * atlas.width() as f32).round() as u32;
        let y = (a.uv[1] * atlas.height() as f32).round() as u32;
        let mut visible = 0;
        for row in 0..a.height {
            for col in 0..a.width {
                let i = (((y + row) * atlas.width() + x + col) * 4) as usize;
                assert_eq!(atlas.pixels[i], atlas.pixels[i + 3], "premultiplied white texel");
                if atlas.pixels[i] >= 128 {
                    visible += 1;
                }
            }
        }
        assert!(visible > 5, "glyph has visible pixels: {visible}");
    }

    #[test]
    fn builtin_kent_pack_registers_all_animation_item_and_ui_sheets() {
        let pack = desktop_kents_characters::kent_pack().expect("builtin Kent pack");
        let mut atlas = Atlas::new();
        register_pack_assets(&mut atlas, &pack);
        // Every animation clip of the pack is addressable by "{pack_id}:{anim}".
        for (name, anim) in &pack.definition.animations {
            let key = format!("drunk-kent:{name}");
            let entry = atlas.sheet(&key).unwrap_or_else(|| panic!("missing sheet {key}"));
            assert_eq!(entry.frames, anim.frames, "{key} frames");
            assert_eq!(entry.frame_w, anim.frame_width, "{key} frame width");
            assert_eq!(entry.frame_h, anim.frame_height, "{key} frame height");
        }
        // Every item sprite is addressable by "{pack_id}:{sprite}".
        for item in &pack.definition.items {
            let key = format!("drunk-kent:{}", item.sprite);
            assert!(atlas.has_sheet(&key), "missing item sheet {key}");
        }
        // Built-in UI sprites.
        for (name, _) in desktop_kents_characters::BUILTIN_UI_ASSETS {
            assert!(atlas.has_sheet(&format!("ui:{name}")), "missing UI sheet ui:{name}");
        }
        assert!(atlas.glyph_count() == 0, "sheets alone do not rasterize glyphs");
        assert!(atlas.sheet_count() >= pack.definition.animations.len() + pack.definition.items.len());
    }

    #[test]
    fn atlas_grows_when_full_and_keeps_old_pixels() {
        let mut atlas = Atlas::new();
        let initial_h = atlas.height();
        // 1024×700 sheets: one per shelf (1026 px + padding does not fit twice in 2048 px), two
        // shelves fit into 2048 px (2 × 702), the third one does not (2106 > 2048) and grows the atlas.
        let big = solid_png(1024, 700, [10, 200, 30, 255]);
        assert!(atlas.add_png_sheet("big1", &big, 1));
        assert!(atlas.add_png_sheet("big2", &big, 1));
        assert_eq!(atlas.height(), initial_h, "two sheets still fit the initial 2048×2048 atlas");
        assert!(atlas.add_png_sheet("big3", &big, 1));
        assert!(atlas.height() > initial_h, "atlas grew: {}", atlas.height());
        assert!(atlas.full_dirty, "growth requires a full re-upload");
        let e1 = *atlas.sheet("big1").unwrap();
        let x = (e1.uv[0] * atlas.width() as f32).round() as u32;
        let y = (e1.uv[1] * atlas.height() as f32).round() as u32;
        let idx = ((y * atlas.width() + x) * 4) as usize;
        assert_eq!(&atlas.pixels[idx..idx + 4], &[10, 200, 30, 255], "old pixels preserved after growth");
        // The grown atlas now also holds the third sheet.
        assert!(atlas.has_sheet("big3"));
    }
}
