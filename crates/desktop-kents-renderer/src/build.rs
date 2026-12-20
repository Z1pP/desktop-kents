//! Converts a [`DrawList`] into GPU vertices.
//!
//! All primitives (sprites, rectangles, texts, speech bubbles, UI) are composited in a single
//! global painter order by `z`; primitives with equal `z` keep the documented category order
//! (sprites → rectangles → texts → bubbles) and their original insertion order. This lets the UI
//! (z ≥ 30 000) sit above speech bubbles (z 20 000) and the break button (z 20 500) while the
//! scene keeps its own layering.

use crate::atlas::Atlas;
use bytemuck::{Pod, Zeroable};
use desktop_kents_core::geometry::{Rect, Vec2};
use desktop_kents_core::state::SpeechTone;
use desktop_kents_core::text;
use desktop_kents_core::view::{BubbleDraw, DrawList, RectDraw, SpriteDraw, TextDraw};
use std::collections::HashSet;

/// One textured, coloured vertex in physical window pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    /// Premultiplied RGBA.
    pub color: [f32; 4],
}

/// Premultiplies a straight RGBA colour.
#[inline]
pub fn premul(c: [f32; 4]) -> [f32; 4] {
    let a = c[3].clamp(0.0, 1.0);
    [c[0] * a, c[1] * a, c[2] * a, a]
}

/// Offset from the top of a text line box to the baseline, in pixels.
pub fn baseline_offset(px: f32) -> f32 {
    let line_h = text::line_height(px);
    match text::font().horizontal_line_metrics(px) {
        Some(lm) => {
            let natural = lm.ascent - lm.descent;
            (line_h - natural) * 0.5 + lm.ascent
        }
        None => line_h * 0.78,
    }
}

/// Builds a frame's vertex and index buffers from a draw list.
pub struct VertexBuilder<'a> {
    atlas: &'a mut Atlas,
    origin: Vec2,
    view_w: f32,
    #[allow(dead_code)]
    view_h: f32,
    missing: &'a mut HashSet<String>,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl<'a> VertexBuilder<'a> {
    pub fn new(
        atlas: &'a mut Atlas,
        origin: Vec2,
        view_w: f32,
        view_h: f32,
        missing: &'a mut HashSet<String>,
    ) -> Self {
        Self {
            atlas,
            origin,
            view_w,
            view_h,
            missing,
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    /// Appends an axis-aligned quad in world coordinates with straight `color`.
    #[inline]
    pub fn quad(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, uv: [f32; 4], color: [f32; 4]) -> bool {
        if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) || x1 <= x0 || y1 <= y0 {
            return false;
        }
        if color[3] <= 0.0 {
            return false;
        }
        let base = self.vertices.len() as u32;
        let ox = self.origin.x;
        let oy = self.origin.y;
        let (lx0, ly0, lx1, ly1) = (x0 - ox, y0 - oy, x1 - ox, y1 - oy);
        let c = premul(color);
        self.vertices.extend_from_slice(&[
            Vertex { pos: [lx0, ly0], uv: [uv[0], uv[1]], color: c },
            Vertex { pos: [lx1, ly0], uv: [uv[2], uv[1]], color: c },
            Vertex { pos: [lx1, ly1], uv: [uv[2], uv[3]], color: c },
            Vertex { pos: [lx0, ly1], uv: [uv[0], uv[3]], color: c },
        ]);
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        true
    }

    /// Appends a triangle in world coordinates with straight `color`.
    pub fn tri(&mut self, a: Vec2, b: Vec2, c: Vec2, color: [f32; 4]) -> bool {
        if color[3] <= 0.0 {
            return false;
        }
        if !(a.x.is_finite() && a.y.is_finite() && b.x.is_finite() && b.y.is_finite() && c.x.is_finite() && c.y.is_finite()) {
            return false;
        }
        let base = self.vertices.len() as u32;
        let uv = self.atlas.white_uv();
        let col = premul(color);
        let ox = self.origin.x;
        let oy = self.origin.y;
        for p in [a, b, c] {
            self.vertices.push(Vertex {
                pos: [p.x - ox, p.y - oy],
                uv: [uv[0], uv[1]],
                color: col,
            });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
        true
    }

    /// Solid axis-aligned rectangle in world coordinates.
    pub fn solid_rect(&mut self, rect: Rect, color: [f32; 4]) -> bool {
        let uv = self.atlas.white_uv();
        self.quad(rect.x, rect.y, rect.right(), rect.bottom(), uv, color)
    }

    fn draw_sprite(&mut self, s: &SpriteDraw) {
        let Some(entry) = self.atlas.sheet(&s.sheet).copied() else {
            if self.missing.insert(s.sheet.clone()) {
                tracing::warn!("renderer: sprite sheet '{}' is not registered in the atlas", s.sheet);
            }
            return;
        };
        let frames = entry.frames.max(1);
        let frame = s.frame.min(frames - 1);
        let fu = (entry.uv[2] - entry.uv[0]) / frames as f32;
        let mut u0 = entry.uv[0] + fu * frame as f32;
        let mut u1 = u0 + fu;
        if s.flip_x {
            std::mem::swap(&mut u0, &mut u1);
        }
        let uv = [u0, entry.uv[1], u1, entry.uv[3]];
        let a = s.alpha.clamp(0.0, 1.0);
        // Straight colour; `quad` premultiplies it. Tint may exceed 1.0 for highlights.
        let color = [s.tint[0], s.tint[1], s.tint[2], s.tint[3].clamp(0.0, 1.0) * a];
        self.quad(s.x, s.y, s.x + s.w, s.y + s.h, uv, color);
    }

    fn draw_rect(&mut self, r: &RectDraw) {
        if let Some((dx, dy)) = r.shadow {
            let mut sc = r.color;
            // A hard pixel shadow: dark, slightly transparent, independent of fill brightness.
            sc[0] = 0.0;
            sc[1] = 0.0;
            sc[2] = 0.0;
            sc[3] = (r.color[3] * 0.55).clamp(0.0, 0.75);
            self.solid_rect(Rect::new(r.rect.x + dx, r.rect.y + dy, r.rect.w, r.rect.h), sc);
        }
        self.solid_rect(r.rect, r.color);
        if let Some((color, thickness)) = r.border {
            let t = thickness.min(r.rect.w * 0.5).min(r.rect.h * 0.5);
            if t > 0.0 && color[3] > 0.0 {
                let outer = r.rect;
                self.solid_rect(Rect::new(outer.x, outer.y, outer.w, t), color);
                self.solid_rect(Rect::new(outer.x, outer.bottom() - t, outer.w, t), color);
                self.solid_rect(Rect::new(outer.x, outer.y + t, t, (outer.h - 2.0 * t).max(0.0)), color);
                self.solid_rect(Rect::new(outer.right() - t, outer.y + t, t, (outer.h - 2.0 * t).max(0.0)), color);
            }
        }
    }

    fn draw_glyph_line(&mut self, x_left: f32, baseline: f32, line: &str, px: f32, color: [f32; 4]) {
        if color[3] <= 0.0 {
            return;
        }
        let mut pen = x_left;
        for ch in line.chars() {
            if !ch.is_whitespace() && !ch.is_control() {
                let g = self.atlas.glyph(ch, px);
                if g.width > 0 && g.height > 0 {
                    let qx = pen + g.xmin as f32;
                    let qy = baseline - g.ymin as f32 - g.height as f32;
                    self.quad(qx, qy, qx + g.width as f32, qy + g.height as f32, g.uv, color);
                }
            }
            // Advances always come from the shared measurement module so drawn text matches layout.
            pen += if ch.is_control() && ch != '\t' {
                0.0
            } else {
                text::char_advance(ch, px)
            };
        }
    }

    fn draw_text(&mut self, t: &TextDraw) {
        if t.text.is_empty() || t.color[3] <= 0.0 || !(t.size.is_finite() && t.size > 0.0) {
            return;
        }
        let lines: Vec<String> = match t.max_width {
            Some(mw) if mw.is_finite() && mw > 0.0 => text::wrap_text(&t.text, t.size, mw),
            _ => t.text.split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect(),
        };
        let line_h = text::line_height(t.size);
        let base_off = baseline_offset(t.size);
        if t.shadow {
            let off = (t.size * 0.09).clamp(1.0, 4.0);
            let shadow = [0.0, 0.0, 0.0, t.color[3] * 0.72];
            for (i, line) in lines.iter().enumerate() {
                let w = text::measure(line, t.size);
                let x0 = t.x - w * t.align.factor();
                let bl = t.y + i as f32 * line_h + base_off;
                self.draw_glyph_line(x0 + off, bl + off, line, t.size, shadow);
            }
        }
        for (i, line) in lines.iter().enumerate() {
            let w = text::measure(line, t.size);
            let x0 = t.x - w * t.align.factor();
            let bl = t.y + i as f32 * line_h + base_off;
            self.draw_glyph_line(x0, bl, line, t.size, t.color);
        }
    }

    fn draw_bubble(&mut self, b: &BubbleDraw) {
        let pal = bubble_palette(b.tone);
        let px = if b.font_size.is_finite() { b.font_size.clamp(6.0, 96.0) } else { 12.0 };
        let border = (px * 0.17).clamp(1.5, 4.5);
        let pad_x = px * 0.7;
        let pad_y = px * 0.4;
        let max_w = if b.max_width.is_finite() && b.max_width > px * 3.0 { b.max_width } else { 240.0 };
        let inner_max = (max_w - (pad_x + border) * 2.0).max(px * 2.4);
        let lines = text::wrap_text(&b.text, px, inner_max);
        let line_h = text::line_height(px);
        let text_w = lines.iter().map(|l| text::measure(l, px)).fold(0.0_f32, f32::max);
        let button_h = if b.button.is_some() { px * 0.5 + line_h + px * 0.55 } else { 0.0 };
        let content_h = lines.len() as f32 * line_h + button_h;
        let body_w = (text_w + (pad_x + border) * 2.0).max(px * 3.2);
        let body_h = content_h + (pad_y + border) * 2.0;

        // Keep the bubble horizontally inside the visible desktop.
        let view_l = self.origin.x + 4.0;
        let view_r = self.origin.x + self.view_w - 4.0;
        let cx = if view_r - view_l > body_w {
            b.anchor_x.clamp(view_l + body_w * 0.5, view_r - body_w * 0.5)
        } else {
            self.origin.x + self.view_w * 0.5
        };
        let bottom = b.anchor_y;
        let top = bottom - body_h;
        let left = cx - body_w * 0.5;

        // Body: border rectangle + inner background.
        self.solid_rect(Rect::new(left, top, body_w, body_h), pal.border);
        self.solid_rect(
            Rect::new(left + border, top + border, (body_w - border * 2.0).max(0.0), (body_h - border * 2.0).max(0.0)),
            pal.bg,
        );

        // Tail pointing at the speaker.
        let tail = b.tail;
        if tail.y.is_finite() && tail.x.is_finite() && tail.y > bottom - border * 0.5 {
            let base_half = (body_w * 0.16).clamp(px * 0.55, px * 1.9);
            let base_center = Vec2::new(cx, bottom);
            let dir = tail - base_center;
            let len = dir.length();
            if len > 0.5 {
                let n = Vec2::new(dir.x / len, dir.y / len);
                let bl = Vec2::new(cx - base_half - border * 0.9, bottom - border * 0.5);
                let br = Vec2::new(cx + base_half + border * 0.9, bottom - border * 0.5);
                self.tri(bl, br, tail, pal.border);
                let inset = (border * 2.6).min(len * 0.55);
                let apex_bg = tail - n * inset;
                let inner_half = (base_half - border * 0.25).max(1.0);
                let bg_y = bottom - border - 0.5;
                self.tri(
                    Vec2::new(cx - inner_half, bg_y),
                    Vec2::new(cx + inner_half, bg_y),
                    apex_bg,
                    pal.bg,
                );
            }
        }

        // Text lines.
        let text_color = premul(pal.text);
        let base_off = baseline_offset(px);
        let mut line_top = top + border + pad_y;
        for line in &lines {
            let w = text::measure(line, px);
            self.draw_glyph_line(cx - w * 0.5, line_top + base_off, line, px, text_color);
            line_top += line_h;
        }

        // Optional button strip inside the bubble.
        if let Some(label) = &b.button {
            let bx = left + border + pad_x * 0.5;
            let bw = (body_w - (border + pad_x * 0.5) * 2.0).max(0.0);
            let by = line_top + px * 0.45;
            let bh = line_h + px * 0.55;
            self.solid_rect(Rect::new(bx, by, bw, bh), pal.button_bg);
            let lw = text::measure(label, px);
            self.draw_glyph_line(
                bx + (bw - lw) * 0.5,
                by + (bh - line_h) * 0.5 + base_off,
                label,
                px,
                premul(pal.button_text),
            );
        }
    }

    /// Processes the whole draw list in painter order and returns the finished geometry.
    pub fn build(mut self, list: &DrawList) -> (Vec<Vertex>, Vec<u32>) {
        enum Prim<'a> {
            Sprite(&'a SpriteDraw, usize),
            Rect(&'a RectDraw, usize),
            Text(&'a TextDraw, usize),
            Bubble(&'a BubbleDraw, usize),
        }
        impl Prim<'_> {
            fn key(&self) -> (i32, u8, usize) {
                match self {
                    Prim::Sprite(s, i) => (s.z, 0, *i),
                    Prim::Rect(r, i) => (r.z, 1, *i),
                    Prim::Text(t, i) => (t.z, 2, *i),
                    Prim::Bubble(b, i) => (b.z, 3, *i),
                }
            }
        }
        let mut prims: Vec<Prim> = Vec::with_capacity(
            list.sprites.len() + list.rects.len() + list.texts.len() + list.bubbles.len(),
        );
        prims.extend(list.sprites.iter().enumerate().map(|(i, s)| Prim::Sprite(s, i)));
        prims.extend(list.rects.iter().enumerate().map(|(i, r)| Prim::Rect(r, i)));
        prims.extend(list.texts.iter().enumerate().map(|(i, t)| Prim::Text(t, i)));
        prims.extend(list.bubbles.iter().enumerate().map(|(i, b)| Prim::Bubble(b, i)));
        prims.sort_by_key(|p| p.key());
        for prim in prims {
            match prim {
                Prim::Sprite(s, _) => self.draw_sprite(s),
                Prim::Rect(r, _) => self.draw_rect(r),
                Prim::Text(t, _) => self.draw_text(t),
                Prim::Bubble(b, _) => self.draw_bubble(b),
            }
        }
        (self.vertices, self.indices)
    }
}

/// Colours of a speech bubble per tone (straight RGBA; premultiplied when emitted).
pub struct BubblePalette {
    pub bg: [f32; 4],
    pub border: [f32; 4],
    pub text: [f32; 4],
    pub button_bg: [f32; 4],
    pub button_text: [f32; 4],
}

pub fn bubble_palette(tone: SpeechTone) -> BubblePalette {
    match tone {
        SpeechTone::Normal => BubblePalette {
            bg: [0.97, 0.96, 0.93, 0.97],
            border: [0.16, 0.14, 0.20, 1.0],
            text: [0.12, 0.10, 0.16, 1.0],
            button_bg: [0.97, 0.78, 0.25, 1.0],
            button_text: [0.12, 0.07, 0.03, 1.0],
        },
        SpeechTone::Happy => BubblePalette {
            bg: [1.0, 0.93, 0.67, 0.97],
            border: [0.36, 0.24, 0.08, 1.0],
            text: [0.20, 0.13, 0.04, 1.0],
            button_bg: [0.95, 0.60, 0.20, 1.0],
            button_text: [0.16, 0.07, 0.02, 1.0],
        },
        SpeechTone::Angry => BubblePalette {
            bg: [1.0, 0.84, 0.80, 0.97],
            border: [0.48, 0.12, 0.10, 1.0],
            text: [0.26, 0.06, 0.04, 1.0],
            button_bg: [0.92, 0.36, 0.30, 1.0],
            button_text: [1.0, 0.96, 0.92, 1.0],
        },
        SpeechTone::Begging => BubblePalette {
            bg: [0.84, 0.93, 1.0, 0.97],
            border: [0.12, 0.26, 0.46, 1.0],
            text: [0.06, 0.14, 0.28, 1.0],
            button_bg: [0.97, 0.78, 0.25, 1.0],
            button_text: [0.12, 0.07, 0.03, 1.0],
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use desktop_kents_core::view::{rgba, SpriteDraw};

    fn setup_atlas() -> Atlas {
        let mut atlas = Atlas::new();
        let img = image::RgbaImage::from_pixel(16, 8, image::Rgba([255, 0, 0, 255]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut cursor, image::ImageFormat::Png)
            .unwrap();
        // 2 frames of 8x8.
        atlas.add_png_sheet("p:anim", cursor.get_ref(), 2);
        atlas
    }

    fn build(atlas: &mut Atlas, list: &DrawList) -> (Vec<Vertex>, Vec<u32>) {
        let mut missing = HashSet::new();
        VertexBuilder::new(atlas, Vec2::new(100.0, 50.0), 800.0, 600.0, &mut missing)
            .build(list)
    }

    #[test]
    fn solid_rects_are_offset_by_view_origin_and_premultiplied() {
        let mut atlas = Atlas::new();
        let mut list = DrawList::new();
        list.rect(RectDraw::new(Rect::new(150.0, 80.0, 20.0, 10.0), rgba(255, 128, 0, 0.5)).with_z(1));
        let (verts, idx) = build(&mut atlas, &list);
        assert_eq!(verts.len(), 4);
        assert_eq!(idx, vec![0, 1, 2, 0, 2, 3]);
        // Window-local coordinates: world (150,80) - origin (100,50) = (50,30).
        assert_eq!(verts[0].pos, [50.0, 30.0]);
        assert_eq!(verts[2].pos, [70.0, 40.0]);
        // Premultiplied colour.
        assert!((verts[0].color[0] - 0.5).abs() < 1e-6);
        assert!((verts[0].color[1] - 128.0 / 255.0 * 0.5).abs() < 1e-6);
        assert!((verts[0].color[3] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn rect_with_border_and_shadow_emits_expected_quads() {
        let mut atlas = Atlas::new();
        let mut list = DrawList::new();
        list.rect(
            RectDraw::new(Rect::new(0.0, 0.0, 40.0, 20.0), rgba(20, 20, 20, 1.0))
                .with_z(1)
                .with_border(rgba(255, 255, 255, 1.0), 2.0)
                .with_shadow(3.0, 3.0),
        );
        let (verts, idx) = build(&mut atlas, &list);
        // shadow + fill + 4 border strips = 6 quads.
        assert_eq!(verts.len(), 24);
        assert_eq!(idx.len(), 36);
        // The first quad is the shadow: black and partially transparent.
        assert_eq!(&verts[0].color[..3], &[0.0, 0.0, 0.0]);
        assert!(verts[0].color[3] > 0.3 && verts[0].color[3] < 0.8);
        // The second quad is the fill.
        assert_eq!(verts[4].pos, [-100.0 + 0.0, -50.0 + 0.0 + 0.0]);
        assert!((verts[4].color[0] - 20.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn sprites_use_frame_uvs_flip_and_tint_alpha() {
        let mut atlas = setup_atlas();
        let entry = *atlas.sheet("p:anim").unwrap();
        let mut list = DrawList::new();
        list.sprite(SpriteDraw::new("p:anim", 1, 110.0, 60.0, 80.0, 80.0).with_z(5));
        list.sprite(SpriteDraw::new("p:anim", 0, 210.0, 60.0, 80.0, 80.0).with_z(5).with_flip(true).with_alpha(0.5).with_tint([2.0, 1.0, 1.0, 1.0]));
        let (verts, _) = build(&mut atlas, &list);
        assert_eq!(verts.len(), 8);
        let mid = (entry.uv[0] + entry.uv[2]) * 0.5;
        // Frame 1 starts at the middle of the sheet.
        assert!((verts[0].uv[0] - mid).abs() < 1e-6);
        assert!((verts[1].uv[0] - entry.uv[2]).abs() < 1e-6);
        // Flipped frame 0 (u from entry.uv[0] to mid) is swapped: u decreases left to right.
        assert!((verts[4].uv[0] - mid).abs() < 1e-6);
        assert!((verts[5].uv[0] - entry.uv[0]).abs() < 1e-6);
        // Alpha 0.5 with tint.r = 2.0 → premultiplied red = 1.0 * 0.5 * ... (tint 2.0 → 1.0 after alpha).
        assert!((verts[4].color[0] - 1.0).abs() < 1e-6);
        assert!((verts[4].color[3] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn missing_sheet_is_reported_and_skipped() {
        let mut atlas = Atlas::new();
        let mut list = DrawList::new();
        list.sprite(SpriteDraw::new("no:such", 0, 0.0, 0.0, 10.0, 10.0));
        let mut missing = HashSet::new();
        let (verts, _) = VertexBuilder::new(&mut atlas, Vec2::ZERO, 800.0, 600.0, &mut missing).build(&list);
        assert!(verts.is_empty());
        assert!(missing.contains("no:such"));
        // Second occurrence does not duplicate the warning set entry.
        let mut list2 = DrawList::new();
        list2.sprite(SpriteDraw::new("no:such", 0, 0.0, 0.0, 10.0, 10.0));
        VertexBuilder::new(&mut atlas, Vec2::ZERO, 800.0, 600.0, &mut missing).build(&list2);
        assert_eq!(missing.len(), 1);
    }

    #[test]
    fn text_draws_glyph_quads_and_shadow() {
        let mut atlas = Atlas::new();
        let mut list = DrawList::new();
        list.text(TextDraw::new(200.0, 100.0, "Кент", 20.0, rgba(255, 255, 255, 1.0)).with_z(10));
        let (verts, idx) = build(&mut atlas, &list);
        assert!(!verts.is_empty());
        assert_eq!(verts.len() % 4, 0);
        assert_eq!(idx.len(), verts.len() / 4 * 6);
        assert!(atlas.glyph_count() >= 4);

        // With shadow: roughly twice as many vertices.
        let mut shadowed = DrawList::new();
        shadowed.text(TextDraw::new(200.0, 100.0, "Кент", 20.0, rgba(255, 255, 255, 1.0)).with_z(10).with_shadow(true));
        let (sv, _) = build(&mut atlas, &shadowed);
        assert_eq!(sv.len(), verts.len() * 2);
        // First half is the black shadow.
        assert_eq!(&sv[0].color[..3], &[0.0, 0.0, 0.0]);

        // Centered text shifts left by half the measured width.
        let w = text::measure("Кент", 20.0);
        let mut centered = DrawList::new();
        centered.text(
            TextDraw::new(400.0, 100.0, "Кент", 20.0, rgba(255, 255, 255, 1.0))
                .with_z(10)
                .with_align(desktop_kents_core::view::TextAlign::Center),
        );
        let (cv, _) = build(&mut atlas, &centered);
        let left_plain = verts.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
        let left_centered = cv.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
        // Plain text at x=200 (origin 100), centered at x=400 - w/2.
        assert!((left_plain - (100.0 + atlas_glyph_xmin(&mut atlas, 'К', 20.0))).abs() < 0.01);
        assert!(left_centered > left_plain + 150.0, "centered text shifted right: {left_centered} vs {left_plain} ({w})");
    }

    fn atlas_glyph_xmin(atlas: &mut Atlas, ch: char, px: f32) -> f32 {
        atlas.glyph(ch, px).xmin as f32
    }

    #[test]
    fn wrapping_text_increases_line_count_and_vertical_span() {
        let mut atlas = Atlas::new();
        let mut one = DrawList::new();
        one.text(TextDraw::new(100.0, 100.0, "Братишка, может, перерывчик?", 20.0, rgba(255, 255, 255, 1.0)));
        let (v1, _) = build(&mut atlas, &one);
        let mut wrapped = DrawList::new();
        wrapped.text(
            TextDraw::new(100.0, 100.0, "Братишка, может, перерывчик?", 20.0, rgba(255, 255, 255, 1.0)).with_max_width(120.0),
        );
        let (v2, _) = build(&mut atlas, &wrapped);
        let span1 = v1.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max) - v1.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        let span2 = v2.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max) - v2.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        assert!(span2 > span1 * 1.8, "wrapped text spans more lines: {span2} vs {span1}");
    }

    #[test]
    fn bubble_emits_body_tail_and_text_inside_the_view() {
        let mut atlas = Atlas::new();
        let mut list = DrawList::new();
        // Bubble anchored near the right edge: the body must be clamped inside the view.
        let mut bubble = BubbleDraw::new(790.0, 300.0, Vec2::new(786.0, 340.0), "Братишка, может, перерывчик?", SpeechTone::Happy, 14.0, 160.0);
        bubble.z = 20_000;
        list.bubble(bubble);
        let (verts, idx) = build(&mut atlas, &list);
        assert!(!verts.is_empty());
        assert_eq!(idx.len() % 3, 0);
        // View spans world x 100..900, y 50..650 → local 0..800, 0..600.
        for v in &verts {
            assert!(v.pos[0] >= -0.01 && v.pos[0] <= 800.01, "bubble inside view horizontally: {}", v.pos[0]);
            assert!(v.pos[1] >= -0.01 && v.pos[1] <= 600.01, "bubble inside view vertically: {}", v.pos[1]);
        }
        // Tail protrudes below the anchor (bottom edge = 300 - 50 = 250 local).
        let max_y = verts.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!((max_y - 290.0).abs() < 2.0, "tail reaches the speaker point: {max_y}");
        // Tail = 2 extra triangles (6 vertices) on top of the body/text quads.
        let triangles = idx.len() / 3;
        let quad_count = (verts.len() - 6) / 4;
        assert_eq!(verts.len() % 4, 2, "two tail triangles add 6 vertices");
        assert_eq!(triangles, quad_count * 2 + 2, "tail triangles present");
    }

    #[test]
    fn global_painter_order_respects_z_across_categories() {
        let mut atlas = setup_atlas();
        let mut list = DrawList::new();
        // Scene bubble at z 20 000, UI rect at z 30 000, low-z sprite at 500.
        let mut bubble = BubbleDraw::new(300.0, 300.0, Vec2::new(300.0, 330.0), "Привет", SpeechTone::Normal, 14.0, 140.0);
        bubble.z = 20_000;
        list.bubble(bubble);
        list.sprite(SpriteDraw::new("p:anim", 0, 120.0, 60.0, 80.0, 80.0).with_z(500));
        list.rect(RectDraw::new(Rect::new(150.0, 80.0, 50.0, 30.0), rgba(247, 198, 64, 1.0)).with_z(30_000));
        let (verts, _) = build(&mut atlas, &list);
        // The sprite (z=500) is drawn first, then the bubble (z=20 000), then the UI rect (z=30 000).
        // Find each primitive's first vertex by its unique colour.
        let sprite_start = verts.iter().position(|v| v.color == premul([1.0, 1.0, 1.0, 1.0]) && v.uv[0] > 0.0).unwrap();
        let ui_start = verts.iter().position(|v| (v.color[0] - 247.0 / 255.0).abs() < 1e-5 && (v.color[1] - 198.0 / 255.0).abs() < 1e-5).unwrap();
        assert!(sprite_start < ui_start);
        // Everything after the UI rect's first vertex belongs to the UI rect (4 vertices).
        assert_eq!(ui_start + 4, verts.len(), "UI rect is drawn last");
    }

    #[test]
    fn text_above_sprite_at_higher_z() {
        let mut atlas = setup_atlas();
        let mut list = DrawList::new();
        list.sprite(SpriteDraw::new("p:anim", 0, 120.0, 60.0, 80.0, 80.0).with_z(500));
        list.text(TextDraw::new(150.0, 100.0, "A", 20.0, rgba(255, 60, 30, 1.0)).with_z(400));
        let (verts, _) = build(&mut atlas, &list);
        // Text at z=400 comes before the sprite at z=500 even though texts follow sprites on ties.
        let first_color = verts[0].color;
        assert_eq!(first_color, premul([1.0, 60.0 / 255.0, 30.0 / 255.0, 1.0]), "text drawn first");
    }

    #[test]
    fn bubble_with_button_strip_is_supported() {
        let mut atlas = Atlas::new();
        let mut list = DrawList::new();
        let b = BubbleDraw::new(400.0, 300.0, Vec2::new(400.0, 330.0), "Перерыв?", SpeechTone::Normal, 14.0, 160.0)
            .with_button("Сделать перерыв");
        list.bubble(b);
        let (verts, _) = build(&mut atlas, &list);
        let has_button_bg = verts.iter().any(|v| (v.color[0] - premul([0.97, 0.78, 0.25, 1.0])[0]).abs() < 1e-4 && (v.color[2] - 0.25 * 0.97).abs() < 0.01);
        assert!(has_button_bg, "button strip background present");
    }
}
