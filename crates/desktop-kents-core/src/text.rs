//! Shared text measurement, wrapping and truncation for the embedded pixel font (Tiny5, OFL).
//!
//! The UI crate (layout of buttons, panels, menus and windows) and the renderer (glyph quads and
//! speech bubbles) both call these functions, so what is measured for layout is exactly what is
//! drawn. The font bytes are embedded at compile time, so text works without any external files.

use fontdue::{Font, FontSettings};
use std::sync::OnceLock;

/// Embedded Tiny5 font (SIL Open Font License, see `Assets/fonts/OFL-Tiny5.txt`).
pub const TINY5_TTF: &[u8] = include_bytes!("../../../Assets/fonts/Tiny5.ttf");
/// Line box height factor: a text line box is `font_size × 1.25` pixels tall.
pub const TEXT_LINE_HEIGHT: f32 = 1.25;
/// Family name of the embedded font.
pub const FONT_FAMILY: &str = "Tiny5";

static FONT: OnceLock<Font> = OnceLock::new();

/// Parsed embedded font (created once per process).
pub fn font() -> &'static Font {
    FONT.get_or_init(|| {
        Font::from_bytes(TINY5_TTF, FontSettings::default()).expect("embedded Tiny5 font is valid")
    })
}

fn sanitize_px(px: f32) -> f32 {
    if px.is_finite() && px > 0.0 {
        px
    } else {
        1.0
    }
}

/// Height of one text line box for a font size in pixels.
#[inline]
pub fn line_height(px: f32) -> f32 {
    sanitize_px(px) * TEXT_LINE_HEIGHT
}

/// Advance width of one character in pixels. Control characters have zero / fixed advances.
pub fn char_advance(ch: char, px: f32) -> f32 {
    let px = sanitize_px(px);
    match ch {
        '\n' | '\r' => 0.0,
        '\t' => font().metrics(' ', px).advance_width * 4.0,
        _ => font().metrics(ch, px).advance_width.max(0.0),
    }
}

/// Width of a single line of text in pixels (newlines are ignored; use [`wrap_text`] for
/// multi-line content).
pub fn measure(text: &str, px: f32) -> f32 {
    let px = sanitize_px(px);
    let font = font();
    let mut total = 0.0;
    for ch in text.chars() {
        total += match ch {
            '\n' | '\r' => 0.0,
            '\t' => font.metrics(' ', px).advance_width * 4.0,
            _ => font.metrics(ch, px).advance_width.max(0.0),
        };
    }
    total.max(0.0)
}

/// True when the font has a visible glyph for `ch` (used by tests to verify Cyrillic coverage).
pub fn has_glyph(ch: char) -> bool {
    let (metrics, bitmap) = font().rasterize(ch, 16.0);
    metrics.width > 0 && metrics.height > 0 && bitmap.iter().any(|b| *b > 0)
}

/// Wraps `text` into lines no wider than `max_width` pixels.
///
/// Explicit `\n` starts a new line. Words longer than `max_width` are broken by characters.
/// Empty paragraphs are preserved as empty lines. A non-positive or non-finite `max_width`
/// disables wrapping (only explicit newlines split lines).
pub fn wrap_text(text: &str, px: f32, max_width: f32) -> Vec<String> {
    let px = sanitize_px(px);
    let wrap = max_width.is_finite() && max_width > 0.0;
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.trim_end_matches('\r');
        if !wrap || measure(paragraph, px) <= max_width {
            lines.push(paragraph.to_string());
            continue;
        }
        let mut current = String::new();
        let mut current_w = 0.0_f32;
        let space_w = measure(" ", px);
        for word in paragraph.split(' ').filter(|w| !w.is_empty()) {
            let word_w = measure(word, px);
            if current.is_empty() {
                if word_w <= max_width {
                    current.push_str(word);
                    current_w = word_w;
                } else {
                    // Hard-break a word that cannot fit on one line.
                    for ch in word.chars() {
                        let cw = char_advance(ch, px);
                        if !current.is_empty() && current_w + cw > max_width {
                            lines.push(std::mem::take(&mut current));
                            current_w = 0.0;
                        }
                        current.push(ch);
                        current_w += cw;
                    }
                }
            } else if current_w + space_w + word_w <= max_width {
                current.push(' ');
                current.push_str(word);
                current_w += space_w + word_w;
            } else {
                lines.push(std::mem::take(&mut current));
                current_w = 0.0;
                if word_w <= max_width {
                    current.push_str(word);
                    current_w = word_w;
                } else {
                    for ch in word.chars() {
                        let cw = char_advance(ch, px);
                        if !current.is_empty() && current_w + cw > max_width {
                            lines.push(std::mem::take(&mut current));
                            current_w = 0.0;
                        }
                        current.push(ch);
                        current_w += cw;
                    }
                }
            }
        }
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Truncates a single line to `max_width` pixels, appending `ellipsis` (`"..."` by default) when
/// characters were removed.
pub fn truncate_to_width(text: &str, px: f32, max_width: f32) -> String {
    if !max_width.is_finite() || max_width <= 0.0 || measure(text, px) <= max_width {
        return text.to_string();
    }
    let ellipsis = "...";
    let ell_w = measure(ellipsis, px);
    let budget = (max_width - ell_w).max(0.0);
    let mut out = String::new();
    let mut w = 0.0;
    for ch in text.chars() {
        let cw = char_advance(ch, px);
        if w + cw > budget {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push_str(ellipsis);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_font_covers_latin_and_cyrillic() {
        for ch in ['A', 'z', '0', 'К', 'ё', 'Ж', 'я', '?'] {
            assert!(has_glyph(ch), "font must have a glyph for {ch:?}");
        }
        assert!(measure("Привет, Кент!", 16.0) > 40.0);
        assert!(measure("", 16.0) == 0.0);
        assert!(measure("ABC", 32.0) > measure("ABC", 16.0));
        assert_eq!(line_height(16.0), 20.0);
    }

    #[test]
    fn wrapping_respects_max_width_and_explicit_newlines() {
        let text = "Братишка, может, перерывчик? Давненько не отдыхали.";
        let lines = wrap_text(text, 14.0, 120.0);
        assert!(lines.len() > 1);
        for line in &lines {
            assert!(measure(line, 14.0) <= 120.0 + 0.01, "line too wide: {line:?}");
        }
        let joined = lines.join(" ");
        assert_eq!(joined.split_whitespace().collect::<Vec<_>>(), text.split_whitespace().collect::<Vec<_>>());

        let explicit = wrap_text("первая\n\nтретья", 12.0, 500.0);
        assert_eq!(explicit, vec!["первая", "", "третья"]);

        // Unwrapped mode keeps long lines intact.
        let whole = wrap_text("одна длинная строка без переносов", 12.0, 0.0);
        assert_eq!(whole.len(), 1);
    }

    #[test]
    fn very_long_words_are_broken_by_characters() {
        let long = "ы".repeat(60);
        let lines = wrap_text(&long, 12.0, 60.0);
        assert!(lines.len() > 1);
        for line in &lines {
            assert!(measure(line, 12.0) <= 60.0 + 0.01);
        }
        let count: usize = lines.iter().map(|l| l.chars().count()).sum();
        assert_eq!(count, 60);
    }

    #[test]
    fn truncation_adds_ellipsis_only_when_needed() {
        let short = "Кент";
        assert_eq!(truncate_to_width(short, 12.0, 500.0), short);
        let long = "Очень длинная строка истории событий";
        let cut = truncate_to_width(long, 12.0, 100.0);
        assert!(cut.ends_with("..."));
        assert!(measure(&cut, 12.0) <= 100.0 + 0.01);
    }
}
