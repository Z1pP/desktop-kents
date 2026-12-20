//! Diagnostic tool: renders sample strings with the embedded pixel font at several sizes and
//! rasterization modes (coverage, threshold 128, threshold 64) into a PNG for visual inspection.
//!
//! Usage: cargo run -p desktop-kents-renderer --example font_preview -- <output.png>

use desktop_kents_core::text;

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "font_preview.png".to_string());
    let sizes = [10.0_f32, 12.5, 15.0, 20.0, 30.0];
    let modes = ["coverage", "threshold>=128", "threshold>=64"];
    let sample = "Редко Обычно Часто  Сытость Жажда Энергия  Дать напиток  Настройки";
    let width = 1500u32;
    let row_h: i32 = 26;
    let height = ((sizes.len() * modes.len()) as i32 * (row_h * 3) + 20) as u32;
    let mut img = image::RgbaImage::from_pixel(width, height, image::Rgba([24, 22, 30, 255]));
    let mut y = 8i32;
    for &px in &sizes {
        for &mode in &modes {
            let font = text::font();
            let mut pen = 10.0_f32;
            let baseline = y as f32 + px + 4.0;
            for ch in sample.chars() {
                let (metrics, bitmap) = font.rasterize(ch, px);
                let mw = metrics.width as usize;
                let mh = metrics.height as usize;
                let threshold: u8 = match mode {
                    "threshold>=128" => 128,
                    "threshold>=64" => 64,
                    _ => 0,
                };
                for row in 0..mh {
                    for col in 0..mw {
                        let cov = bitmap[row * mw + col];
                        let a = if threshold > 0 {
                            if cov >= threshold { 1.0 } else { 0.0 }
                        } else {
                            cov as f32 / 255.0
                        };
                        if a <= 0.0 {
                            continue;
                        }
                        let gx = (pen + metrics.xmin as f32 + col as f32).round() as i32;
                        let gy = (baseline - metrics.ymin as f32 - mh as f32 + row as f32).round() as i32;
                        if gx >= 0 && gy >= 0 && (gx as u32) < width && (gy as u32) < height {
                            let p = img.get_pixel_mut(gx as u32, gy as u32);
                            let v = (a * 255.0) as u8;
                            *p = image::Rgba([v.max(40), v.max(40), v.min(255).max(40), 255]);
                        }
                    }
                }
                pen += text::char_advance(ch, px);
            }
            y += row_h;
        }
        y += 6;
    }
    // A crisp reference: scaled 2x crop is done by the viewer; save as-is.
    img.save(&out).expect("save preview");
    println!("saved {out} ({width}x{height})");
}
