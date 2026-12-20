//! Shared world-space layout of overlay widgets. The engine (hit testing, pranks), the scene
//! builder and the immediate-mode UI all use these functions so what is drawn is exactly what is
//! clickable.

use desktop_kents_core::geometry::{Rect, Vec2};
use desktop_kents_core::WorldGeometry;

/// Size (base pixels) of the virtual trash bin drawn on the rightmost monitor floor.
pub const TRASH_BIN_SIZE_BASE: f32 = 56.0;
/// Sprite size (base pixels) of a fake virtual desktop shortcut.
pub const FAKE_ICON_SPRITE_BASE: f32 = 40.0;
/// Cell dimensions (base pixels) reserved by a fake shortcut including its label.
pub const FAKE_ICON_CELL_W_BASE: f32 = 88.0;
pub const FAKE_ICON_CELL_H_BASE: f32 = 92.0;
/// Label of the button shown inside an active break offer.
pub const BREAK_BUTTON_LABEL: &str = "Сделать перерыв";
/// Height of the top bar (title) of the break button in base pixels is derived from the font.

/// World rect of the virtual trash bin.
pub fn trash_bin_rect(geo: &WorldGeometry) -> Rect {
    geo.trash_rect(geo.px(TRASH_BIN_SIZE_BASE))
}

/// Slightly inflated bin rect used as the drop zone while dragging an item.
pub fn trash_drop_rect(geo: &WorldGeometry) -> Rect {
    trash_bin_rect(geo).inflate(geo.px(7.0))
}

/// Font size (world pixels) used for speech bubbles.
pub fn bubble_font_size(geo: &WorldGeometry) -> f32 {
    geo.px(9.0).max(12.0)
}

/// Maximum line width (world pixels) of speech bubbles.
pub fn bubble_max_width(geo: &WorldGeometry) -> f32 {
    geo.px(112.0).max(170.0)
}

/// Font size (world pixels) of the break-offer button label.
pub fn break_button_font_size(geo: &WorldGeometry) -> f32 {
    geo.px(8.5).max(11.0)
}

/// World rect of the "Сделать перерыв" button for a character anchored at `(x, y)` (feet) with a
/// sprite of `sprite_w × sprite_h` base pixels.
pub fn break_button_rect(geo: &WorldGeometry, x: f32, y: f32, _sprite_w: f32, sprite_h: f32) -> Rect {
    let font = break_button_font_size(geo);
    let text_w = BREAK_BUTTON_LABEL.chars().count() as f32 * font * 0.62;
    let w = (text_w + geo.px(14.0)).max(geo.px(92.0));
    let h = (font * 1.9).max(geo.px(16.0));
    let bottom = y - geo.px(sprite_h) - geo.px(8.0);
    Rect::new(x - w * 0.5, bottom - h, w, h)
}

/// World rect of the break-offer button for the given character position.
pub fn break_button_rect_at(
    geo: &WorldGeometry,
    pos: Vec2,
    sprite_w: f32,
    sprite_h: f32,
) -> Rect {
    break_button_rect(geo, pos.x, pos.y, sprite_w, sprite_h)
}

/// Hit/draw rect of a character anchored bottom-center at `(x, y)`.
pub fn character_rect(geo: &WorldGeometry, x: f32, y: f32, sprite_w: f32, sprite_h: f32) -> Rect {
    let w = geo.px(sprite_w);
    let h = geo.px(sprite_h);
    Rect::new(x - w * 0.5, y - h, w, h)
}

/// Hit/draw rect of an item anchored bottom-center at `(x, y)`.
pub fn item_rect(geo: &WorldGeometry, x: f32, y: f32, size: [f32; 2]) -> Rect {
    let w = geo.px(size[0]);
    let h = geo.px(size[1]);
    Rect::new(x - w * 0.5, y - h, w, h)
}

/// Line height factor of the built-in pixel font: a text line box is `font_size × 1.25` world
/// pixels tall. Renderer and layout helpers share this constant (defined in
/// [`desktop_kents_core::text`]).
pub use desktop_kents_core::text::TEXT_LINE_HEIGHT;

/// Height of one text line in world pixels for a given font size.
pub fn text_line_height(font_size: f32) -> f32 {
    font_size * TEXT_LINE_HEIGHT
}

/// World rect (cell) of a fake virtual icon with top-left anchor `pos`.
pub fn fake_icon_cell_rect(geo: &WorldGeometry, pos: Vec2) -> Rect {
    Rect::new(
        pos.x,
        pos.y,
        geo.px(FAKE_ICON_CELL_W_BASE),
        geo.px(FAKE_ICON_CELL_H_BASE),
    )
}
