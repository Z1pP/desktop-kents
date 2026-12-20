//! Pixel-art UI style: palette, DPI-scaled metrics and the immediate-mode frame builder that
//! emits renderer-agnostic draw commands plus clickable regions.

use crate::data::UiData;
use crate::frame::{Region, RegionId};
use desktop_kents_core::geometry::Rect;
use desktop_kents_core::text;
use desktop_kents_core::view::{rgba, DrawList, RectDraw, TextAlign, TextDraw};

/// Z layers of UI elements. Everything UI is above scene sprites (<= 3000), bubbles (20 000)
/// and the break-offer button (20 500).
pub const Z_UI_PANEL: i32 = 30_000;
pub const Z_UI_WINDOW: i32 = 31_000;
pub const Z_UI_POPUP: i32 = 34_000;
pub const Z_UI_MENU: i32 = 36_000;
pub const Z_UI_TOAST: i32 = 37_000;
pub const Z_UI_TOOLTIP: i32 = 38_000;

/// Base font sizes (UI units, multiplied by the UI scale). Body text renders at 15 / 25 / 35 px
/// and titles at 24 / 40 / 56 px for DPI levels 1 / 2 / 3 — readable on 1080p and HiDPI screens.
pub const FONT_TITLE: f32 = 16.0;
pub const FONT_BODY: f32 = 10.0;

// --- Palette ------------------------------------------------------------------------------------

pub const COLOR_WINDOW_BG: [f32; 4] = rgba(26, 24, 32, 0.97);
pub const COLOR_WINDOW_INNER: [f32; 4] = rgba(38, 35, 48, 1.0);
pub const COLOR_WINDOW_BORDER: [f32; 4] = rgba(247, 198, 64, 1.0);
pub const COLOR_WINDOW_SHADOW: [f32; 4] = rgba(0, 0, 0, 0.45);
pub const COLOR_TEXT: [f32; 4] = rgba(244, 240, 228, 1.0);
pub const COLOR_TEXT_MUTED: [f32; 4] = rgba(166, 160, 148, 1.0);
pub const COLOR_TEXT_DARK: [f32; 4] = rgba(28, 20, 10, 1.0);
pub const COLOR_ACCENT: [f32; 4] = rgba(247, 198, 64, 1.0);
pub const COLOR_ACCENT_HOVER: [f32; 4] = rgba(255, 224, 118, 1.0);
pub const COLOR_ACCENT_PRESSED: [f32; 4] = rgba(208, 162, 44, 1.0);
pub const COLOR_BUTTON: [f32; 4] = rgba(62, 58, 76, 1.0);
pub const COLOR_BUTTON_HOVER: [f32; 4] = rgba(90, 84, 108, 1.0);
pub const COLOR_BUTTON_PRESSED: [f32; 4] = rgba(44, 41, 56, 1.0);
pub const COLOR_BUTTON_DISABLED: [f32; 4] = rgba(50, 47, 60, 1.0);
pub const COLOR_BUTTON_BORDER: [f32; 4] = rgba(118, 110, 134, 1.0);
pub const COLOR_BUTTON_ACTIVE: [f32; 4] = rgba(122, 96, 38, 1.0);
pub const COLOR_BUTTON_ACTIVE_BORDER: [f32; 4] = COLOR_ACCENT;
pub const COLOR_DANGER: [f32; 4] = rgba(196, 68, 60, 1.0);
pub const COLOR_DANGER_HOVER: [f32; 4] = rgba(224, 92, 82, 1.0);
pub const COLOR_DANGER_PRESSED: [f32; 4] = rgba(158, 52, 46, 1.0);
pub const COLOR_DANGER_BORDER: [f32; 4] = rgba(255, 150, 140, 1.0);
pub const COLOR_SEPARATOR: [f32; 4] = rgba(84, 78, 98, 1.0);
pub const COLOR_ROW_HOVER: [f32; 4] = rgba(247, 198, 64, 0.16);
pub const COLOR_ROW_ACTIVE: [f32; 4] = rgba(247, 198, 64, 0.30);
pub const COLOR_BAR_BG: [f32; 4] = rgba(14, 13, 18, 1.0);
pub const COLOR_BAR_BORDER: [f32; 4] = rgba(92, 86, 104, 1.0);
pub const COLOR_TOOLTIP_BG: [f32; 4] = rgba(18, 16, 24, 0.95);
pub const COLOR_TOOLTIP_BORDER: [f32; 4] = rgba(150, 142, 166, 1.0);
pub const COLOR_SUCCESS: [f32; 4] = rgba(150, 214, 120, 1.0);
pub const COLOR_INFO: [f32; 4] = rgba(120, 186, 240, 1.0);
pub const COLOR_WARN: [f32; 4] = rgba(246, 166, 96, 1.0);
pub const COLOR_DIM: [f32; 4] = [1.0, 1.0, 1.0, 0.45];

/// Colour of a need bar fill, keyed by the standard need ids (custom needs get a warm neutral).
pub fn need_color(id: &str) -> [f32; 4] {
    match id {
        "satiety" => rgba(240, 160, 72, 1.0),
        "hydration" => rgba(88, 170, 240, 1.0),
        "energy" => rgba(140, 212, 112, 1.0),
        "irritation" => rgba(232, 92, 82, 1.0),
        "work_desire" => rgba(96, 204, 200, 1.0),
        "alcohol" => rgba(186, 124, 232, 1.0),
        _ => rgba(206, 184, 122, 1.0),
    }
}

/// DPI-scaled metrics helper: `s` is the effective UI scale (1.5 at 100 % DPI × 1x interface,
/// up to 3.5 × 2 = 7.0 on 200 %+ DPI with the largest interface scale).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    s: f32,
}

impl Metrics {
    pub fn new(scale: f32) -> Self {
        let s = if scale.is_finite() {
            scale.clamp(1.0, 8.0)
        } else {
            1.5
        };
        Self { s }
    }

    #[inline]
    pub fn scale(&self) -> f32 {
        self.s
    }

    /// Converts a UI base unit to world pixels.
    #[inline]
    pub fn px(&self, base: f32) -> f32 {
        base * self.s
    }

    /// Font size in world pixels for a base font size.
    #[inline]
    pub fn font(&self, base_font: f32) -> f32 {
        base_font * self.s
    }

    /// Width of a single text line in world pixels.
    pub fn text_w(&self, text: &str, base_font: f32) -> f32 {
        text::measure(text, self.font(base_font))
    }

    /// Height of a text line box in world pixels.
    pub fn line_h(&self, base_font: f32) -> f32 {
        text::line_height(self.font(base_font))
    }

    /// Wraps text to `max_width` world pixels using the shared font metrics.
    pub fn wrap(&self, text: &str, base_font: f32, max_width: f32) -> Vec<String> {
        text::wrap_text(text, self.font(base_font), max_width)
    }

    /// Truncates a single line with `...` to `max_width` world pixels.
    pub fn truncate(&self, text: &str, base_font: f32, max_width: f32) -> String {
        text::truncate_to_width(text, self.font(base_font), max_width)
    }
}

/// Visual kind of a push button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Normal,
    Primary,
    Danger,
}

impl ButtonKind {
    fn colors(&self, hovered: bool, pressed: bool, enabled: bool) -> ([f32; 4], [f32; 4], [f32; 4]) {
        if !enabled {
            return (COLOR_BUTTON_DISABLED, COLOR_SEPARATOR, COLOR_TEXT_MUTED);
        }
        match self {
            ButtonKind::Primary => {
                let fill = if pressed {
                    COLOR_ACCENT_PRESSED
                } else if hovered {
                    COLOR_ACCENT_HOVER
                } else {
                    COLOR_ACCENT
                };
                (fill, COLOR_TEXT_DARK, COLOR_TEXT_DARK)
            }
            ButtonKind::Danger => {
                let fill = if pressed {
                    COLOR_DANGER_PRESSED
                } else if hovered {
                    COLOR_DANGER_HOVER
                } else {
                    COLOR_DANGER
                };
                (fill, COLOR_DANGER_BORDER, COLOR_TEXT)
            }
            ButtonKind::Normal => {
                let fill = if pressed {
                    COLOR_BUTTON_PRESSED
                } else if hovered {
                    COLOR_BUTTON_HOVER
                } else {
                    COLOR_BUTTON
                };
                (fill, COLOR_BUTTON_BORDER, COLOR_TEXT)
            }
        }
    }
}

/// Immediate-mode builder that accumulates the UI draw list, regions and blocking rectangles.
pub struct FrameBuilder<'a> {
    pub data: &'a UiData,
    pub m: Metrics,
    pub hovered: Option<&'a RegionId>,
    pub pressed: Option<&'a RegionId>,
    pub draw: DrawList,
    pub regions: Vec<Region>,
    pub blocks: Vec<Rect>,
    z: i32,
}

impl<'a> FrameBuilder<'a> {
    pub fn new(
        data: &'a UiData,
        hovered: Option<&'a RegionId>,
        pressed: Option<&'a RegionId>,
    ) -> Self {
        let m = Metrics::new(data.ui_scale());
        Self {
            data,
            m,
            hovered,
            pressed,
            draw: DrawList::new(),
            regions: Vec::new(),
            blocks: Vec::new(),
            z: Z_UI_PANEL,
        }
    }

    #[inline]
    pub fn bounds(&self) -> Rect {
        self.data.geometry.bounds()
    }

    #[inline]
    pub fn set_z(&mut self, z: i32) {
        self.z = z;
    }

    #[inline]
    pub fn z(&self) -> i32 {
        self.z
    }

    pub fn block(&mut self, rect: Rect) {
        self.blocks.push(rect);
    }

    pub fn region(&mut self, id: RegionId, rect: Rect, enabled: bool) {
        self.regions.push(Region {
            id,
            rect,
            z: self.z,
            enabled,
        });
    }

    pub fn is_hovered(&self, id: &RegionId) -> bool {
        self.hovered == Some(id)
    }

    pub fn is_pressed(&self, id: &RegionId) -> bool {
        self.pressed == Some(id) && self.hovered == Some(id)
    }

    /// Filled rectangle at the current z.
    pub fn fill(&mut self, rect: Rect, color: [f32; 4]) {
        self.draw.rect(RectDraw::new(rect, color).with_z(self.z));
    }

    /// Filled rectangle with an inner border.
    pub fn bordered(&mut self, rect: Rect, fill: [f32; 4], border: [f32; 4], border_w: f32) {
        self.draw
            .rect(RectDraw::new(rect, fill).with_z(self.z).with_border(border, border_w));
    }

    /// Single line of text with its top-left (or aligned anchor) at `(x, y)`.
    pub fn text(&mut self, x: f32, y: f32, text: &str, font_px: f32, color: [f32; 4], align: TextAlign) {
        if text.is_empty() {
            return;
        }
        self.draw.text(
            TextDraw::new(x, y, text, font_px, color)
                .with_z(self.z)
                .with_align(align),
        );
    }

    /// Text vertically centred inside `rect` (line box centred), horizontally at `x` with `align`.
    pub fn text_in(&mut self, x: f32, rect: Rect, text: &str, base_font: f32, color: [f32; 4], align: TextAlign) {
        let font_px = self.m.font(base_font);
        let y = rect.y + (rect.h - text::line_height(font_px)) * 0.5;
        self.text(x, y, text, font_px, color, align);
    }

    /// Text centred both horizontally and vertically inside `rect`.
    pub fn text_centered(&mut self, rect: Rect, text: &str, base_font: f32, color: [f32; 4]) {
        self.text_in(rect.center().x, rect, text, base_font, color, TextAlign::Center);
    }

    /// Centred text with a dark pixel shadow: readable on top of filled bars and bright areas.
    pub fn text_centered_shadow(&mut self, rect: Rect, text: &str, base_font: f32, color: [f32; 4]) {
        let font_px = self.m.font(base_font);
        let line_h = text::line_height(font_px);
        let y = rect.y + (rect.h - line_h) * 0.5;
        let x = rect.center().x;
        self.draw.text(
            TextDraw::new(x, y, text, font_px, color)
                .with_z(self.z)
                .with_align(TextAlign::Center)
                .with_shadow(true),
        );
    }

    /// Draws a window: hard drop shadow, dark background, accent border; registers a click block.
    /// Does not change the current z layer.
    pub fn window(&mut self, rect: Rect, border: [f32; 4]) {
        let sh = self.m.px(3.0).max(2.0);
        self.draw.rect(
            RectDraw::new(rect, COLOR_WINDOW_BG)
                .with_z(self.z)
                .with_border(border, self.m.px(1.5).max(1.5))
                .with_shadow(sh, sh),
        );
        self.block(rect.inflate(self.m.px(1.0)));
    }

    /// Standard push button with a label. Registers a clickable region when enabled.
    pub fn button(
        &mut self,
        id: RegionId,
        rect: Rect,
        label: &str,
        kind: ButtonKind,
        base_font: f32,
        enabled: bool,
    ) {
        let hovered = enabled && self.is_hovered(&id);
        let pressed = enabled && self.is_pressed(&id);
        let (fill, border, text_color) = kind.colors(hovered, pressed, enabled);
        let border_w = self.m.px(1.0).max(1.0);
        let shadow = if kind == ButtonKind::Primary && enabled && !pressed {
            let off = self.m.px(1.5).max(1.0);
            Some((off, off))
        } else {
            None
        };
        let mut rd = RectDraw::new(rect, fill).with_z(self.z).with_border(border, border_w);
        if let Some((dx, dy)) = shadow {
            rd = rd.with_shadow(dx, dy);
        }
        self.draw.rect(rd);
        let font_px = self.m.font(base_font);
        let line_h = text::line_height(font_px);
        let max_w = rect.w - self.m.px(6.0);
        let shown = if text::measure(label, font_px) > max_w {
            text::truncate_to_width(label, font_px, max_w)
        } else {
            label.to_string()
        };
        let y = rect.y + (rect.h - line_h) * 0.5;
        self.text(rect.center().x, y, &shown, font_px, text_color, TextAlign::Center);
        if enabled {
            self.region(id, rect, true);
        }
    }

    /// Menu / list row: left-aligned label, optional arrow mark, row highlight on hover.
    pub fn row(
        &mut self,
        id: Option<RegionId>,
        rect: Rect,
        label: &str,
        base_font: f32,
        style: RowStyle,
        enabled: bool,
    ) {
        let hovered = enabled && id.as_ref().is_some_and(|i| self.is_hovered(i));
        let pressed = enabled && id.as_ref().is_some_and(|i| self.is_pressed(i));
        let bg = if pressed {
            Some(COLOR_ROW_ACTIVE)
        } else if hovered {
            Some(COLOR_ROW_HOVER)
        } else if style == RowStyle::Selected {
            Some(COLOR_ROW_HOVER)
        } else {
            None
        };
        if let Some(bg) = bg {
            self.fill(rect, bg);
        }
        if hovered {
            let bar = self.m.px(2.0).max(2.0);
            let accent = match style {
                RowStyle::Danger => COLOR_DANGER_HOVER,
                _ => COLOR_ACCENT,
            };
            self.fill(Rect::new(rect.x, rect.y, bar, rect.h), accent);
        }
        let color = if !enabled {
            COLOR_TEXT_MUTED
        } else {
            match style {
                RowStyle::Danger => COLOR_DANGER_HOVER,
                RowStyle::Muted => COLOR_TEXT_MUTED,
                _ => COLOR_TEXT,
            }
        };
        let font_px = self.m.font(base_font);
        let pad = self.m.px(8.0);
        let max_w = rect.w - pad * 2.0;
        let shown = if text::measure(label, font_px) > max_w {
            text::truncate_to_width(label, font_px, max_w)
        } else {
            label.to_string()
        };
        let line_h = text::line_height(font_px);
        let y = rect.y + (rect.h - line_h) * 0.5;
        self.text(rect.x + pad, y, &shown, font_px, color, TextAlign::Left);
        if let Some(id) = id {
            if enabled {
                self.region(id, rect, true);
            }
        }
    }

    /// 1 UI-unit horizontal separator line inside `[x, x + w)` at `y`.
    pub fn separator(&mut self, x: f32, y: f32, w: f32) {
        let h = self.m.px(1.0).max(1.0);
        self.fill(Rect::new(x, y, w, h), COLOR_SEPARATOR);
    }

    /// Text wrapped to `max_width`; returns the y coordinate after the last line.
    pub fn paragraph(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        base_font: f32,
        color: [f32; 4],
        max_width: f32,
        max_lines: usize,
    ) -> f32 {
        let font_px = self.m.font(base_font);
        let line_h = text::line_height(font_px);
        let mut lines = self.m.wrap(text, base_font, max_width);
        if lines.len() > max_lines && max_lines > 0 {
            lines.truncate(max_lines);
            if let Some(last) = lines.last_mut() {
                *last = text::truncate_to_width(&format!("{last}..."), font_px, max_width);
            }
        }
        let mut cy = y;
        for line in &lines {
            self.text(x, cy, line, font_px, color, TextAlign::Left);
            cy += line_h;
        }
        cy
    }

    /// Finishes the frame.
    pub fn finish(mut self) -> crate::frame::UiFrame {
        self.draw.sort();
        crate::frame::UiFrame {
            draw: self.draw,
            regions: self.regions,
            blocks: self.blocks,
            ui_scale: self.m.scale(),
        }
    }
}

/// Emphasis of a [`FrameBuilder::row`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowStyle {
    Normal,
    Muted,
    Selected,
    Danger,
}
