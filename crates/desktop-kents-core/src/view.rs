//! Renderer-agnostic view model (2.3): the simulation / UI produce a [`DrawList`] of sprites,
//! rectangles, texts and speech bubbles; the renderer only knows how to draw these primitives.
//!
//! Drawing order is fixed by category: all sprites (painter-sorted by `z`), then all rectangles,
//! then all texts, then all speech bubbles. Within a category items are sorted stably by `z`.

use crate::geometry::{Rect, Vec2};
use crate::state::SpeechTone;

/// Horizontal text alignment relative to `x`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

impl TextAlign {
    /// Fraction of the text width subtracted from the anchor x.
    pub fn factor(self) -> f32 {
        match self {
            TextAlign::Left => 0.0,
            TextAlign::Center => 0.5,
            TextAlign::Right => 1.0,
        }
    }
}

/// Converts 0..255 RGB + 0..1 alpha into the colour type used by draw commands.
pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a]
}

/// Returns the same RGB colour with a different alpha.
pub const fn with_alpha(color: [f32; 4], alpha: f32) -> [f32; 4] {
    [color[0], color[1], color[2], alpha]
}

/// Scales RGB and alpha (for premultiplied fade / highlight effects).
pub const fn faded(color: [f32; 4], factor: f32) -> [f32; 4] {
    [
        color[0] * factor,
        color[1] * factor,
        color[2] * factor,
        color[3] * factor,
    ]
}

/// One sprite from a named sheet in the renderer atlas.
///
/// `(x, y)` is the top-left corner in world coordinates; `sheet` is either an animation sheet
/// name (`"drunk-kent:idle"`), an item sprite key (`"drunk-kent:sprites/items/beer.png"`) or a
/// UI sheet (`"ui:bin"`, `"ui:tray_icon"`, ...), and `frame` is the frame index inside the sheet.
#[derive(Clone, Debug)]
pub struct SpriteDraw {
    pub z: i32,
    pub sheet: String,
    pub frame: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub flip_x: bool,
    pub alpha: f32,
    /// Straight RGB tint multiplied with the texture (white = unchanged).
    pub tint: [f32; 4],
}

impl SpriteDraw {
    pub fn new(sheet: impl Into<String>, frame: u32, x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            z: 0,
            sheet: sheet.into(),
            frame,
            x,
            y,
            w,
            h,
            flip_x: false,
            alpha: 1.0,
            tint: [1.0, 1.0, 1.0, 1.0],
        }
    }

    pub fn with_z(mut self, z: i32) -> Self {
        self.z = z;
        self
    }

    pub fn with_flip(mut self, flip_x: bool) -> Self {
        self.flip_x = flip_x;
        self
    }

    pub fn with_alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }

    pub fn with_tint(mut self, tint: [f32; 4]) -> Self {
        self.tint = tint;
        self
    }
}

/// A filled rectangle with an optional inner border and a hard pixel drop shadow.
#[derive(Clone, Debug)]
pub struct RectDraw {
    pub z: i32,
    pub rect: Rect,
    pub color: [f32; 4],
    /// Optional inner border: `(colour, thickness)`.
    pub border: Option<([f32; 4], f32)>,
    /// Optional pixel drop shadow offset `(dx, dy)` drawn behind the rectangle.
    pub shadow: Option<(f32, f32)>,
}

impl RectDraw {
    pub fn new(rect: Rect, color: [f32; 4]) -> Self {
        Self {
            z: 0,
            rect,
            color,
            border: None,
            shadow: None,
        }
    }

    pub fn with_z(mut self, z: i32) -> Self {
        self.z = z;
        self
    }

    pub fn with_border(mut self, color: [f32; 4], thickness: f32) -> Self {
        self.border = Some((color, thickness));
        self
    }

    pub fn with_shadow(mut self, dx: f32, dy: f32) -> Self {
        self.shadow = Some((dx, dy));
        self
    }
}

/// A run of text rendered with the built-in pixel font.
///
/// `x`/`y` anchor the top-left of the text line (for `Center` / `Right`, the line is shifted by
/// its measured width). `size` is the pixel font size in world pixels.
#[derive(Clone, Debug)]
pub struct TextDraw {
    pub z: i32,
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub size: f32,
    pub color: [f32; 4],
    pub align: TextAlign,
    /// Draw a 1-pixel (scaled) dark shadow for readability on top of any desktop background.
    pub shadow: bool,
    /// Optional maximum width in world pixels; longer text is word-wrapped.
    pub max_width: Option<f32>,
}

impl TextDraw {
    pub fn new(x: f32, y: f32, text: impl Into<String>, size: f32, color: [f32; 4]) -> Self {
        Self {
            z: 0,
            x,
            y,
            text: text.into(),
            size,
            color,
            align: TextAlign::Left,
            shadow: false,
            max_width: None,
        }
    }

    pub fn with_z(mut self, z: i32) -> Self {
        self.z = z;
        self
    }

    pub fn with_align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    pub fn with_shadow(mut self, shadow: bool) -> Self {
        self.shadow = shadow;
        self
    }

    pub fn with_max_width(mut self, max_width: f32) -> Self {
        self.max_width = Some(max_width);
        self
    }
}

/// A speech bubble above a character (or the cursor for break offers).
///
/// `anchor_x` / `anchor_y` is the horizontal centre / bottom edge of the bubble body; the tail
/// points to `tail`. When `button` is set the renderer draws a highlighted button strip inside the
/// bubble (the UI crate registers the corresponding clickable region).
#[derive(Clone, Debug)]
pub struct BubbleDraw {
    pub z: i32,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub tail: Vec2,
    pub text: String,
    pub tone: SpeechTone,
    pub button: Option<String>,
    pub max_width: f32,
    pub font_size: f32,
}

impl BubbleDraw {
    pub fn new(
        anchor_x: f32,
        anchor_y: f32,
        tail: Vec2,
        text: impl Into<String>,
        tone: SpeechTone,
        font_size: f32,
        max_width: f32,
    ) -> Self {
        Self {
            z: 20_000,
            anchor_x,
            anchor_y,
            tail,
            text: text.into(),
            tone,
            button: None,
            max_width,
            font_size,
        }
    }

    pub fn with_button(mut self, label: impl Into<String>) -> Self {
        self.button = Some(label.into());
        self
    }
}

/// Everything to draw in one frame.
#[derive(Clone, Debug, Default)]
pub struct DrawList {
    pub sprites: Vec<SpriteDraw>,
    pub rects: Vec<RectDraw>,
    pub texts: Vec<TextDraw>,
    pub bubbles: Vec<BubbleDraw>,
}

impl DrawList {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.sprites.clear();
        self.rects.clear();
        self.texts.clear();
        self.bubbles.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.sprites.is_empty()
            && self.rects.is_empty()
            && self.texts.is_empty()
            && self.bubbles.is_empty()
    }

    pub fn sprite(&mut self, sprite: SpriteDraw) {
        self.sprites.push(sprite);
    }

    pub fn rect(&mut self, rect: RectDraw) {
        self.rects.push(rect);
    }

    pub fn text(&mut self, text: TextDraw) {
        self.texts.push(text);
    }

    pub fn bubble(&mut self, bubble: BubbleDraw) {
        self.bubbles.push(bubble);
    }

    /// Stable painter sort inside each category.
    pub fn sort(&mut self) {
        self.sprites.sort_by_key(|s| s.z);
        self.rects.sort_by_key(|r| r.z);
        self.texts.sort_by_key(|t| t.z);
        self.bubbles.sort_by_key(|b| b.z);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_is_stable_within_categories() {
        let mut list = DrawList::new();
        list.sprite(SpriteDraw::new("a", 0, 0.0, 0.0, 10.0, 10.0).with_z(5));
        list.sprite(SpriteDraw::new("b", 0, 0.0, 0.0, 10.0, 10.0).with_z(1));
        list.sprite(SpriteDraw::new("c", 0, 0.0, 0.0, 10.0, 10.0).with_z(5));
        list.sort();
        let sheets: Vec<&str> = list.sprites.iter().map(|s| s.sheet.as_str()).collect();
        assert_eq!(sheets, vec!["b", "a", "c"]);
    }

    #[test]
    fn color_helpers() {
        let c = rgba(255, 0, 128, 0.5);
        assert_eq!(c[0], 1.0);
        assert_eq!(c[1], 0.0);
        assert!((c[2] - 128.0 / 255.0).abs() < 1e-6);
        assert_eq!(with_alpha(c, 1.0)[3], 1.0);
        let f = faded(c, 0.5);
        assert_eq!(f[0], 0.5);
        assert_eq!(f[3], 0.25);
    }
}
