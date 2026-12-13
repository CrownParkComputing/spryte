// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Procedural Panasonic FZ-1 REAL boot card and 3DO badge rendering, plus
//! optional BIOS splash extraction cached beside the user's settings.
//!
//! When no BIOS dump has been scanned yet, `render()` supplies a clean
//! procedural boot card (the 3DO badge, chrome `R · E · A · L` wordmark,
//! blue underline, caption, and Panasonic line) and `badge()` supplies the
//! standalone 3DO badge for the launcher wallpaper.

use std::path::{Path, PathBuf};

use egui::ColorImage;
use image::{Rgba, RgbaImage};
use retro3do_core::clio::Revision;
use retro3do_core::enhance::present;
use retro3do_core::machine::Machine;
use retro3do_core::memory::MemoryMap;
use retro3do_core::profile::Profile;

const BLUE: Rgba<u8> = Rgba([28, 40, 220, 255]);
const RED: Rgba<u8> = Rgba([224, 30, 40, 255]);
const GREEN: Rgba<u8> = Rgba([30, 190, 70, 255]);
const NAVY: Rgba<u8> = Rgba([40, 30, 150, 255]);
const GOLD: Rgba<u8> = Rgba([238, 178, 40, 255]);
const GOLD_DARK: Rgba<u8> = Rgba([196, 138, 22, 255]);
const BADGE_BG: Rgba<u8> = Rgba([246, 246, 248, 255]);
const BADGE_BORDER: Rgba<u8> = Rgba([150, 150, 155, 255]);
const SHADOW: Rgba<u8> = Rgba([120, 120, 125, 255]);
const INK_DARK: Rgba<u8> = Rgba([15, 15, 18, 255]);
const CAPTION_INK: Rgba<u8> = Rgba([228, 228, 232, 255]);

const GLYPH_W: i32 = 5;
const GLYPH_H: i32 = 7;

#[rustfmt::skip]
const FONT: [(char, [u8; 7]); 26] = [
    ('3', [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110]),
    ('A', [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
    ('C', [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110]),
    ('D', [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110]),
    ('E', [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111]),
    ('I', [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111]),
    ('L', [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111]),
    ('M', [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001]),
    ('N', [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001]),
    ('O', [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
    ('P', [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000]),
    ('R', [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001]),
    ('S', [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110]),
    ('T', [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100]),
    ('U', [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
    ('V', [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100]),
    ('Y', [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100]),
    ('a', [0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111]),
    ('c', [0b00000, 0b00000, 0b01110, 0b10000, 0b10000, 0b10001, 0b01110]),
    ('i', [0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110]),
    ('n', [0b00000, 0b00000, 0b10110, 0b11001, 0b10001, 0b10001, 0b10001]),
    ('o', [0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110]),
    ('s', [0b00000, 0b00000, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110]),
    (' ', [0; 7]),
    ('-', [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000]),
    ('.', [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100]),
];

fn glyph(ch: char) -> Option<[u8; 7]> {
    FONT.iter()
        .find(|(c, _)| *c == ch)
        .or_else(|| {
            let up = ch.to_ascii_uppercase();
            FONT.iter().find(|(c, _)| *c == up)
        })
        .map(|(_, rows)| *rows)
}

fn put(img: &mut RgbaImage, x: i32, y: i32, c: Rgba<u8>) {
    if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
        img.put_pixel(x as u32, y as u32, c);
    }
}

fn fill_rect(img: &mut RgbaImage, x0: i32, y0: i32, w: i32, h: i32, c: Rgba<u8>) {
    let x1 = (x0 + w).min(img.width() as i32);
    let y1 = (y0 + h).min(img.height() as i32);
    for y in y0.max(0)..y1 {
        for x in x0.max(0)..x1 {
            img.put_pixel(x as u32, y as u32, c);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_rounded_rect(
    img: &mut RgbaImage,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    radius: f32,
    fill: Rgba<u8>,
    border: Option<(f32, Rgba<u8>)>,
) {
    let r = radius.max(0.0);
    let min_x = (x0.floor() as i32).max(0);
    let max_x = (x1.ceil() as i32).min(img.width() as i32 - 1);
    let min_y = (y0.floor() as i32).max(0);
    let max_y = (y1.ceil() as i32).min(img.height() as i32 - 1);
    let cx0 = x0 + r;
    let cx1 = x1 - r;
    let cy0 = y0 + r;
    let cy1 = y1 - r;

    for y in min_y..=max_y {
        let fy = y as f32 + 0.5;
        for x in min_x..=max_x {
            let fx = x as f32 + 0.5;
            let qx = (fx.clamp(cx0, cx1) - fx).abs();
            let qy = (fy.clamp(cy0, cy1) - fy).abs();
            let dist = (qx * qx + qy * qy).sqrt() - r;
            if dist <= 0.0 {
                let mut color = fill;
                if let Some((bw, bc)) = border {
                    let edge_dist = (fx - x0).min(x1 - fx).min(fy - y0).min(y1 - fy).min(-dist);
                    if edge_dist <= bw {
                        color = bc;
                    }
                }
                img.put_pixel(x as u32, y as u32, color);
            }
        }
    }
}

fn fill_ellipse(img: &mut RgbaImage, cx: f32, cy: f32, rx: f32, ry: f32, c: Rgba<u8>) {
    let min_x = ((cx - rx).floor() as i32).max(0);
    let max_x = ((cx + rx).ceil() as i32).min(img.width() as i32 - 1);
    let min_y = ((cy - ry).floor() as i32).max(0);
    let max_y = ((cy + ry).ceil() as i32).min(img.height() as i32 - 1);
    for y in min_y..=max_y {
        let dy = (y as f32 + 0.5 - cy) / ry.max(1.0);
        for x in min_x..=max_x {
            let dx = (x as f32 + 0.5 - cx) / rx.max(1.0);
            if dx * dx + dy * dy <= 1.0 {
                img.put_pixel(x as u32, y as u32, c);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_centered(
    img: &mut RgbaImage,
    cx: i32,
    top: i32,
    text: &str,
    sx: i32,
    sy: i32,
    gap: i32,
    color: Rgba<u8>,
) {
    let n = text.chars().count() as i32;
    if n == 0 {
        return;
    }
    let total_w = n * GLYPH_W * sx + (n - 1) * gap;
    let mut pen = cx - total_w / 2;
    for ch in text.chars() {
        if let Some(rows) = glyph(ch) {
            for (r, bits) in rows.iter().enumerate() {
                for c in 0..GLYPH_W {
                    if (bits >> (GLYPH_W - 1 - c)) & 1 != 0 {
                        fill_rect(img, pen + c * sx, top + r as i32 * sy, sx, sy, color);
                    }
                }
            }
        }
        pen += GLYPH_W * sx + gap;
    }
}

/// Vertical chrome ramp for the R·E·A·L wordmark: bright highlight, dark
/// horizon band across the middle, bright reflection at the foot.
fn chrome_ramp(t: f32) -> Rgba<u8> {
    const STOPS: [(f32, f32); 7] = [
        (0.00, 235.0),
        (0.30, 205.0),
        (0.46, 120.0),
        (0.52, 70.0),
        (0.58, 110.0),
        (0.80, 185.0),
        (1.00, 225.0),
    ];
    let t = t.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        let ((t0, v0), (t1, v1)) = (w[0], w[1]);
        if t <= t1 {
            let f = (t - t0) / (t1 - t0).max(1e-6);
            let v = (v0 + (v1 - v0) * f) as u8;
            return Rgba([v, v, v.saturating_add(4), 255]);
        }
    }
    Rgba([225, 225, 229, 255])
}

/// Draw the 3DO badge centered horizontally at `cx` with top edge at `top`
/// and height `h`.
fn draw_badge(img: &mut RgbaImage, cx: f32, top: f32, h: f32) {
    let w = h * 0.52;
    let x0 = cx - w * 0.5;
    let x1 = cx + w * 0.5;
    let y1 = top + h;
    fill_rounded_rect(
        img,
        x0,
        top,
        x1,
        y1,
        h * 0.055,
        BADGE_BG,
        Some(((h * 0.014).max(1.5), BADGE_BORDER)),
    );

    let s = h * 0.078;

    // Red diamond
    let cy_diamond = top + h * 0.16;
    let min_x = ((cx - s).floor() as i32).max(0);
    let max_x = ((cx + s).ceil() as i32).min(img.width() as i32 - 1);
    let min_y = ((cy_diamond - s).floor() as i32).max(0);
    let max_y = ((cy_diamond + s).ceil() as i32).min(img.height() as i32 - 1);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            if (x as f32 + 0.5 - cx).abs() + (y as f32 + 0.5 - cy_diamond).abs() <= s {
                img.put_pixel(x as u32, y as u32, RED);
            }
        }
    }

    // Navy rounded square
    let cy_sq = top + h * 0.31;
    fill_rounded_rect(
        img,
        cx - s,
        cy_sq - s,
        cx + s,
        cy_sq + s,
        s * 0.16,
        NAVY,
        None,
    );

    // Gold circle with shaded lower rim
    let cy_circ = top + h * 0.465;
    fill_ellipse(img, cx, cy_circ, s, s, GOLD);
    let min_y_c = ((cy_circ + s * 0.25).floor() as i32).max(0);
    let max_y_c = ((cy_circ + s).ceil() as i32).min(img.height() as i32 - 1);
    for y in min_y_c..=max_y_c {
        let dy = (y as f32 + 0.5 - cy_circ) / s.max(1.0);
        for x in min_x..=max_x {
            let dx = (x as f32 + 0.5 - cx) / s.max(1.0);
            if dx * dx + dy * dy <= 1.0 {
                put(img, x, y, GOLD_DARK);
            }
        }
    }

    // Cast shadow beneath the three shapes
    fill_ellipse(img, cx, top + h * 0.59, h * 0.088, h * 0.022, SHADOW);

    // "3DO" along the foot of the badge
    let sx = ((h * 0.022).round() as i32).max(1);
    let sy = ((h * 0.026).round() as i32).max(1);
    let gap = (sx * 2).max(2);
    draw_text_centered(
        img,
        cx.round() as i32,
        (top + h * 0.75) as i32,
        "3DO",
        sx,
        sy,
        gap,
        INK_DARK,
    );
}

fn to_color_image(img: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

/// The procedurally rendered Panasonic FZ-1 REAL boot card (640x480):
/// the 3DO badge, chrome `R · E · A · L` with coloured separator squares,
/// blue rule, `3DO INTERACTIVE MULTIPLAYER` caption and `Panasonic` wordmark.
pub fn render() -> ColorImage {
    const W: u32 = 640;
    const H: u32 = 480;
    let mut img = RgbaImage::from_pixel(W, H, Rgba([0, 0, 0, 255]));

    // 3DO badge at top centre
    draw_badge(&mut img, W as f32 * 0.5, H as f32 * 0.06, H as f32 * 0.28);

    // Chrome R·E·A·L wordmark
    let sx = 12i32;
    let sy = 9i32;
    let char_w = GLYPH_W * sx;
    let char_h = GLYPH_H * sy;
    let gap = 28i32;
    let word_w = 4 * char_w + 3 * gap;
    let wx = (W as i32 - word_w) / 2;
    let wy = (H as f32 * 0.41) as i32;

    let letters = ['R', 'E', 'A', 'L'];
    let dots = [RED, GREEN, BLUE];
    for (idx, &ch) in letters.iter().enumerate() {
        let lx = wx + idx as i32 * (char_w + gap);
        if let Some(rows) = glyph(ch) {
            for (r, bits) in rows.iter().enumerate() {
                for c in 0..GLYPH_W {
                    if (bits >> (GLYPH_W - 1 - c)) & 1 == 0 {
                        continue;
                    }
                    let bx = lx + c * sx;
                    let by = wy + r as i32 * sy;
                    for dy in 0..sy {
                        let t = (r as i32 * sy + dy) as f32 / (char_h - 1).max(1) as f32;
                        let chrome = chrome_ramp(t);
                        for dx in 0..sx {
                            put(&mut img, bx + dx, by + dy, chrome);
                        }
                    }
                }
            }
        }
        if idx < 3 {
            let dot_sz = 12i32;
            let gx = lx + char_w + (gap - dot_sz) / 2;
            let gy = wy + (char_h * 58 / 100) - dot_sz / 2;
            fill_rect(&mut img, gx, gy, dot_sz, dot_sz, dots[idx]);
        }
    }

    // Blue rule under the wordmark
    let rule_y = wy + char_h + 16;
    fill_rect(&mut img, wx - 4, rule_y, word_w + 8, 4, BLUE);

    // Caption
    draw_text_centered(
        &mut img,
        (W / 2) as i32,
        rule_y + 18,
        "3DO INTERACTIVE MULTIPLAYER",
        2,
        2,
        3,
        CAPTION_INK,
    );

    // Panasonic wordmark in blue
    draw_text_centered(
        &mut img,
        (W / 2) as i32,
        (H as f32 * 0.77) as i32,
        "Panasonic",
        6,
        6,
        6,
        BLUE,
    );

    to_color_image(&img)
}

/// The standalone 3DO badge on a transparent canvas — used for tiling the
/// machine view's wallpaper.
pub fn badge() -> ColorImage {
    const H: u32 = 240;
    const W: u32 = 128;
    let mut img = RgbaImage::from_pixel(W, H, Rgba([0, 0, 0, 0]));
    draw_badge(&mut img, W as f32 * 0.5, 4.0, (H - 8) as f32);
    to_color_image(&img)
}

fn cache_path(bios: &Path) -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let stem = bios
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("bios")
        .to_string();
    PathBuf::from(format!("{home}/.config/retro3do/bootlogo-{stem}.png"))
}

fn from_cache(bios: &Path) -> Option<ColorImage> {
    let img = image::open(cache_path(bios)).ok()?.to_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    Some(ColorImage::from_rgba_unmultiplied([w, h], img.as_raw()))
}

fn to_cache(bios: &Path, img: &ColorImage) {
    let path = cache_path(bios);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = image::save_buffer(
        &path,
        img.as_raw(),
        img.size[0] as u32,
        img.size[1] as u32,
        image::ColorType::Rgba8,
    );
}

/// Boot the BIOS in a headless clean-room machine and keep the brightest
/// frame in the splash window, caching it beside the settings so subsequent
/// launches are instant. Returns `None` if the ROM cannot be read or produces
/// no lit frame.
pub fn extract(bios: &Path) -> Option<ColorImage> {
    if let Some(img) = from_cache(bios) {
        return Some(img);
    }
    let rom = std::fs::read(bios).ok()?;
    let mut machine = Machine::new(
        Profile::Original,
        Revision::Red,
        0x0102_0000,
        MemoryMap::default(),
    );
    machine.cpu.configuration.big_endian = true;
    machine.enable_picture();
    machine.load_rom(&rom).ok()?;
    machine.reset();

    const SCAN_FIRST: u32 = 40;
    const SCAN_LAST: u32 = 120;
    const CYCLES_PER_FIELD: u64 = 208_333;

    let mut best: Option<(usize, Vec<u8>, usize, usize)> = None;
    for field in 0..=SCAN_LAST {
        let _ = machine.run(CYCLES_PER_FIELD);
        if field < SCAN_FIRST || field % 10 != 0 {
            continue;
        }
        if let Some(frame) = machine.picture() {
            if let Ok(presented) =
                present::present(Profile::Original, frame, 1, &Default::default())
            {
                let lit = presented
                    .pixels
                    .iter()
                    .filter(|p| p[0] > 8 || p[1] > 8 || p[2] > 8)
                    .count();
                if lit > 0 && best.as_ref().is_none_or(|(s, ..)| lit > *s) {
                    let mut rgba = Vec::with_capacity(presented.pixels.len() * 4);
                    for px in &presented.pixels {
                        rgba.extend_from_slice(&[px[0], px[1], px[2], 0xff]);
                    }
                    best = Some((lit, rgba, presented.width, presented.height));
                }
            }
        }
    }

    let (_, rgba, w, h) = best?;
    let img = ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    to_cache(bios, &img);
    Some(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_draws_rounded_card_with_three_coloured_shapes() {
        let img = badge();
        assert_eq!(img.size, [128, 240]);
        // Transparent corner outside the rounded card.
        assert_eq!(img.pixels[0].a(), 0);
        // Red diamond, navy square, gold circle are all present.
        assert!(img
            .pixels
            .iter()
            .any(|p| p.r() > 200 && p.g() < 60 && p.b() < 60));
        assert!(img
            .pixels
            .iter()
            .any(|p| p.b() > 130 && p.r() < 60 && p.g() < 60));
        assert!(img
            .pixels
            .iter()
            .any(|p| p.r() > 200 && p.g() > 150 && p.b() < 60));
    }

    #[test]
    fn render_draws_real_boot_card_with_chrome_and_blue_rule() {
        let img = render();
        assert_eq!(img.size, [640, 480]);
        // Top-left margin is black.
        assert_eq!(
            img.pixels[0],
            egui::Color32::from_rgba_unmultiplied(0, 0, 0, 255)
        );
        // Blue rule and Panasonic wordmark pixels exist.
        let blues = img
            .pixels
            .iter()
            .filter(|p| p.b() > 200 && p.r() < 50 && p.g() < 60)
            .count();
        assert!(
            blues > 1000,
            "expected blue rule/wordmark pixels, got {blues}"
        );
        // Chrome wordmark / white badge pixels exist.
        let bright = img
            .pixels
            .iter()
            .filter(|p| p.r() > 200 && p.g() > 200 && p.b() > 200)
            .count();
        assert!(bright > 5000, "expected chrome/badge pixels, got {bright}");
    }

    #[test]
    fn extract_returns_none_for_missing_bios() {
        assert!(extract(Path::new("/nonexistent/retro3do-missing-bios.rom")).is_none());
    }
}
