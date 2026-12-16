//! Pictures for the unread indicators that Windows does not draw itself: the
//! number laid over the taskbar button and the number badge on the tray icon.
//! Both are drawn in code, so no extra artwork has to be kept in step with the logo.
//!
//! The taskbar overlay is 32×32 RGBA, which Windows shrinks to the small icon
//! size; its digits are drawn on 2-pixel cells and centred by their ink. The
//! tray icon is drawn at the size the notification area really uses, scaled
//! down here from a large source, with its own small number badge.

/// Edge length of the overlay.
pub(crate) const SIZE: u32 = 32;

const OVERLAY_RED: [u8; 3] = [0xD9, 0x30, 0x25];
const BADGE_RING: [u8; 3] = [0x8E, 0x20, 0x18];
#[cfg(test)]
const TRAY_BLUE: [u8; 3] = [0x25, 0x63, 0xEB];
#[cfg(test)]
const TRAY_YELLOW: [u8; 3] = [0xFF, 0xC2, 0x0C];
const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];

/// 5×7 glyphs for the overlay, one row per byte, high bit on the left.
const GLYPH_WIDTH: usize = 5;
const GLYPH_HEIGHT: usize = 7;
const SCALE: usize = 2;
const GAP: usize = 2;

fn glyph(c: char) -> Option<[u8; GLYPH_HEIGHT]> {
    Some(match c {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        _ => return None,
    })
}

/// The text on the overlay: the count up to 9, then "9+". There is room for
/// two glyphs at most, and past nine the exact number matters less than
/// knowing there is a lot.
pub(crate) fn overlay_label(count: u32) -> Option<String> {
    match count {
        0 => None,
        1..=9 => Some(count.to_string()),
        _ => Some("9+".to_owned()),
    }
}

/// A red disc with the unread count in white, for the taskbar overlay.
/// `None` for zero, which clears the overlay.
pub(crate) fn overlay(count: u32) -> Option<Vec<u8>> {
    let label = overlay_label(count)?;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    let centre = SIZE as f32 / 2.0;
    paint_disc(
        &mut pixels,
        SIZE as usize,
        centre,
        centre,
        centre,
        OVERLAY_RED,
    );
    // Every lit cell of the label, in glyph cells, then centred on the disc
    // by the cells actually lit: a glyph's box has empty columns ("1" uses
    // three of its five), and centring the box would push the ink aside.
    let mut cells = Vec::new();
    let mut origin = 0;
    for rows in label.chars().filter_map(glyph) {
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..GLYPH_WIDTH {
                if bits & (0x10 >> column) != 0 {
                    cells.push((origin + column * SCALE, row * SCALE));
                }
            }
        }
        origin += GLYPH_WIDTH * SCALE + GAP;
    }
    let left = cells.iter().map(|&(x, _)| x).min()?;
    let right = cells.iter().map(|&(x, _)| x).max()? + SCALE;
    let top = cells.iter().map(|&(_, y)| y).min()?;
    let bottom = cells.iter().map(|&(_, y)| y).max()? + SCALE;
    let size = SIZE as usize;
    let x0 = (size - (right - left)) / 2;
    let y0 = (size - (bottom - top)) / 2;
    for (x, y) in cells {
        for dy in 0..SCALE {
            for dx in 0..SCALE {
                blend(
                    &mut pixels,
                    size,
                    x0 + x - left + dx,
                    y0 + y - top + dy,
                    WHITE,
                    1.0,
                );
            }
        }
    }
    Some(pixels)
}

/// The tray icon (`base`) with a red count badge in its top-right corner.
/// Counts above nine reuse the taskbar's "9+" label. A thin darker ring keeps
/// the number readable on both light and dark taskbars without covering the
/// app letters.
pub(crate) fn tray_badge(base: &[u8], size: usize, label: &str) -> Vec<u8> {
    let mut pixels = base.to_vec();
    let unit = size as f32;
    let radius = (unit * 0.32).max(5.0).min(unit * 0.40);
    let (cx, cy) = (unit - radius * 0.55, radius * 0.55);
    let ring = (unit / 20.0).max(1.0);

    cut_disc(&mut pixels, size, cx, cy, radius + ring);
    paint_disc(&mut pixels, size, cx, cy, radius + ring, BADGE_RING);
    paint_disc(&mut pixels, size, cx, cy, radius, OVERLAY_RED);

    // Two-pixel digits are legible on a 32-pixel icon; smaller notification
    // areas use one-pixel cells so "9+" still fits inside the disc.
    let scale: isize = if size >= 32 { 2 } else { 1 };
    let gap: isize = if scale == 2 { GAP as isize } else { 0 };
    let mut cells = Vec::new();
    let mut origin = 0isize;
    for rows in label.chars().filter_map(glyph) {
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..GLYPH_WIDTH {
                if bits & (0x10 >> column) != 0 {
                    cells.push((origin + column as isize * scale, row as isize * scale));
                }
            }
        }
        origin += GLYPH_WIDTH as isize * scale + gap;
    }
    let (Some(min_x), Some(max_x), Some(min_y), Some(max_y)) = (
        cells.iter().map(|&(x, _)| x).min(),
        cells.iter().map(|&(x, _)| x).max(),
        cells.iter().map(|&(_, y)| y).min(),
        cells.iter().map(|&(_, y)| y).max(),
    ) else {
        return pixels;
    };
    let width = (max_x - min_x + scale) as f32;
    let height = (max_y - min_y + scale) as f32;
    let x0 = (cx - width / 2.0).round() as isize - min_x;
    let y0 = (cy - height / 2.0).round() as isize - min_y;
    for (x, y) in cells {
        for dy in 0..scale {
            for dx in 0..scale {
                let px = x0 + x + dx;
                let py = y0 + y + dy;
                if px >= 0 && py >= 0 && (px as usize) < size && (py as usize) < size {
                    blend(&mut pixels, size, px as usize, py as usize, WHITE, 1.0);
                }
            }
        }
    }
    pixels
}

/// Shrinks a square RGBA picture to `size`×`size` by averaging every source
/// pixel that falls in each target pixel, weighted by alpha so transparent
/// edges do not darken. Thin strokes blend in instead of being skipped,
/// which is what goes wrong when Windows shrinks a larger icon itself.
pub(crate) fn downscale(source: &[u8], source_size: usize, size: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; size * size * 4];
    let ratio = source_size as f64 / size as f64;
    for y in 0..size {
        let (y0, y1) = (y as f64 * ratio, (y + 1) as f64 * ratio);
        for x in 0..size {
            let (x0, x1) = (x as f64 * ratio, (x + 1) as f64 * ratio);
            let mut sum = [0f64; 4];
            let mut area = 0f64;
            for sy in y0.floor() as usize..(y1.ceil() as usize).min(source_size) {
                let wy = (y1.min(sy as f64 + 1.0) - y0.max(sy as f64)).max(0.0);
                for sx in x0.floor() as usize..(x1.ceil() as usize).min(source_size) {
                    let wx = (x1.min(sx as f64 + 1.0) - x0.max(sx as f64)).max(0.0);
                    let weight = wx * wy;
                    let at = (sy * source_size + sx) * 4;
                    let alpha = f64::from(source[at + 3]) / 255.0;
                    for channel in 0..3 {
                        sum[channel] += f64::from(source[at + channel]) * alpha * weight;
                    }
                    sum[3] += alpha * weight;
                    area += weight;
                }
            }
            if area > 0.0 && sum[3] > 0.0 {
                let at = (y * size + x) * 4;
                for channel in 0..3 {
                    pixels[at + channel] = (sum[channel] / sum[3]).round().clamp(0.0, 255.0) as u8;
                }
                pixels[at + 3] = (sum[3] / area * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    pixels
}

/// `base` (a `size`×`size` RGBA tray icon) with a blue dot tucked into the
/// top-right corner, where the tile's rounded corner already leaves room.
/// A one-pixel transparent edge keeps it apart from the logo on light and
/// dark taskbars alike without eating into the letters.
#[cfg(test)]
pub(crate) fn with_dot(base: &[u8], size: usize) -> Vec<u8> {
    let mut pixels = base.to_vec();
    let unit = size as f32;
    let radius = (unit * 0.19).max(2.5);
    let (cx, cy) = (unit - radius, radius);
    cut_disc(&mut pixels, size, cx, cy, radius + (unit / 16.0).max(1.0));
    paint_disc(&mut pixels, size, cx, cy, radius, TRAY_BLUE);
    pixels
}

/// A small yellow envelope, kept only for the picture-level regression test of
/// the old tray indicator. The live tray now uses `tray_badge`.
#[cfg(test)]
pub(crate) fn envelope(size: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; size * size * 4];
    let unit = size as f32;
    let left = unit * 0.08;
    let right = unit * 0.92;
    let top = unit * 0.20;
    let bottom = unit * 0.82;

    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            if px >= left && px <= right && py >= top && py <= bottom {
                blend(&mut pixels, size, x, y, TRAY_YELLOW, 1.0);
            }
        }
    }

    let stroke = (unit / 16.0).max(1.0);
    let inset = unit * 0.12;
    let mid_y = top + (bottom - top) * 0.56;
    stroke_line(
        &mut pixels,
        size,
        left + inset,
        top,
        right - inset,
        top,
        stroke,
    );
    stroke_line(
        &mut pixels,
        size,
        left + inset,
        bottom,
        right - inset,
        bottom,
        stroke,
    );
    stroke_line(&mut pixels, size, left, top, left, bottom, stroke);
    stroke_line(&mut pixels, size, right, top, right, bottom, stroke);
    stroke_line(&mut pixels, size, left, top, unit * 0.5, mid_y, stroke);
    stroke_line(&mut pixels, size, right, top, unit * 0.5, mid_y, stroke);
    stroke_line(&mut pixels, size, left, bottom, unit * 0.5, mid_y, stroke);
    stroke_line(&mut pixels, size, right, bottom, unit * 0.5, mid_y, stroke);
    pixels
}

/// Paints a finite white line of `width` pixels by sampling each pixel centre.
#[cfg(test)]
fn stroke_line(pixels: &mut [u8], size: usize, x0: f32, y0: f32, x1: f32, y1: f32, width: f32) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let length_squared = dx * dx + dy * dy;
    if length_squared <= 0.0 {
        return;
    }
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let t = ((px - x0) * dx + (py - y0) * dy) / length_squared;
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            let distance = ((px - (x0 + t * dx)).powi(2) + (py - (y0 + t * dy)).powi(2)).sqrt();
            if distance <= width / 2.0 {
                blend(pixels, size, x, y, WHITE, 1.0);
            }
        }
    }
}

/// An invisible picture: the "off" frame of a flashing tray icon.
///
/// Not entirely transparent: when every alpha value of an icon is zero,
/// Windows decides it has no alpha channel and draws it through the icon
/// mask instead, which shows as black blocks. One corner pixel at the lowest
/// opacity keeps the alpha channel in use and cannot be seen.
pub(crate) fn blank(size: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; size * size * 4];
    if let Some(alpha) = pixels.get_mut(3) {
        *alpha = 1;
    }
    pixels
}

/// How much of pixel (x, y) lies inside the circle, from a 4×4 sample grid.
fn coverage(x: usize, y: usize, cx: f32, cy: f32, radius: f32) -> f32 {
    const STEPS: usize = 4;
    let mut inside = 0;
    for sy in 0..STEPS {
        for sx in 0..STEPS {
            let px = x as f32 + (sx as f32 + 0.5) / STEPS as f32 - cx;
            let py = y as f32 + (sy as f32 + 0.5) / STEPS as f32 - cy;
            if px * px + py * py <= radius * radius {
                inside += 1;
            }
        }
    }
    inside as f32 / (STEPS * STEPS) as f32
}

fn paint_disc(pixels: &mut [u8], size: usize, cx: f32, cy: f32, radius: f32, color: [u8; 3]) {
    for y in 0..size {
        for x in 0..size {
            let amount = coverage(x, y, cx, cy, radius);
            if amount > 0.0 {
                blend(pixels, size, x, y, color, amount);
            }
        }
    }
}

/// Makes the circle transparent, softly at its edge.
fn cut_disc(pixels: &mut [u8], size: usize, cx: f32, cy: f32, radius: f32) {
    for y in 0..size {
        for x in 0..size {
            let amount = coverage(x, y, cx, cy, radius);
            if amount > 0.0 {
                let alpha = &mut pixels[(y * size + x) * 4 + 3];
                *alpha = (f32::from(*alpha) * (1.0 - amount)).round() as u8;
            }
        }
    }
}

/// Paints `color` at `amount` opacity over the straight-alpha pixel.
fn blend(pixels: &mut [u8], size: usize, x: usize, y: usize, color: [u8; 3], amount: f32) {
    let at = (y * size + x) * 4;
    let pixel = &mut pixels[at..at + 4];
    let below = f32::from(pixel[3]) / 255.0;
    let alpha = amount + below * (1.0 - amount);
    if alpha <= 0.0 {
        return;
    }
    for channel in 0..3 {
        let mixed = (f32::from(color[channel]) * amount
            + f32::from(pixel[channel]) * below * (1.0 - amount))
            / alpha;
        pixel[channel] = mixed.round() as u8;
    }
    pixel[3] = (alpha * 255.0).round() as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_size(pixels: &[u8], size: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * size + x) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    }

    fn at(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
        at_size(pixels, SIZE as usize, x, y)
    }

    #[test]
    fn the_label_counts_to_nine_then_says_more() {
        assert_eq!(overlay_label(0), None);
        assert_eq!(overlay_label(1).as_deref(), Some("1"));
        assert_eq!(overlay_label(9).as_deref(), Some("9"));
        assert_eq!(overlay_label(10).as_deref(), Some("9+"));
        assert_eq!(overlay_label(u32::MAX).as_deref(), Some("9+"));
        assert!(overlay(0).is_none());
    }

    #[test]
    fn the_overlay_is_a_red_disc_with_white_text_and_clear_corners() {
        for count in [1, 7, 42] {
            let pixels = overlay(count).unwrap();
            assert_eq!(pixels.len(), (SIZE * SIZE * 4) as usize);
            assert_eq!(at(&pixels, 0, 0)[3], 0);
            assert_eq!(at(&pixels, 31, 31)[3], 0);
            // Just inside the edge, away from any glyph.
            assert_eq!(at(&pixels, 16, 1), [0xD9, 0x30, 0x25, 255]);
            assert!(
                pixels.chunks(4).any(|p| p == [255, 255, 255, 255]),
                "count {count} has no text"
            );
        }
    }

    #[test]
    fn the_text_is_centred_on_the_disc() {
        for count in 1..=10 {
            let pixels = overlay(count).unwrap();
            let white: Vec<(usize, usize)> = (0..SIZE as usize)
                .flat_map(|y| (0..SIZE as usize).map(move |x| (x, y)))
                .filter(|&(x, y)| at(&pixels, x, y) == [255, 255, 255, 255])
                .collect();
            let (left, right) = (
                white.iter().map(|p| p.0).min().unwrap(),
                white.iter().map(|p| p.0).max().unwrap(),
            );
            let (top, bottom) = (
                white.iter().map(|p| p.1).min().unwrap(),
                white.iter().map(|p| p.1).max().unwrap(),
            );
            // The space on either side differs by no more than a pixel.
            let size = SIZE as usize - 1;
            assert!(
                left.abs_diff(size - right) <= 1,
                "count {count}: {left}..{right}"
            );
            assert!(
                top.abs_diff(size - bottom) <= 1,
                "count {count}: {top}..{bottom}"
            );
        }
    }

    #[test]
    fn every_label_glyph_exists_and_fits_on_the_disc() {
        for c in "0123456789+".chars() {
            assert!(glyph(c).is_some());
        }
        // "9+" is the widest label: it must stay well inside the circle.
        let width = 2 * GLYPH_WIDTH * SCALE + GAP;
        assert!(width + 8 <= SIZE as usize);
    }

    #[test]
    fn the_dot_sits_in_the_corner_and_leaves_the_middle_alone() {
        for size in [16usize, 20, 24, 32, 48] {
            let base: Vec<u8> = [10u8, 20, 30, 255].repeat(size * size);
            let dotted = with_dot(&base, size);
            let radius = (size as f32 * 0.19).max(2.5) as usize;
            assert_eq!(
                at_size(&dotted, size, size - radius, radius),
                [0x25, 0x63, 0xEB, 255],
                "size {size}"
            );
            assert_eq!(at_size(&dotted, size, 1, size - 2), [10, 20, 30, 255]);
            assert_eq!(
                at_size(&dotted, size, size / 2, size / 2),
                [10, 20, 30, 255],
                "size {size}: the middle of the logo is covered"
            );
            let blank = blank(size);
            assert_eq!(blank.len(), size * size * 4);
            // Invisible, yet not all-zero alpha (see `blank`).
            assert!(blank.chunks(4).all(|p| p[3] <= 1));
            assert!(blank.chunks(4).any(|p| p[3] > 0));
        }
    }

    #[test]
    fn the_unread_envelope_is_yellow_with_white_strokes_and_clear_corners() {
        for size in [16usize, 20, 24, 32] {
            let pixels = envelope(size);
            assert_eq!(pixels.len(), size * size * 4);
            assert_eq!(at_size(&pixels, size, 0, 0)[3], 0);
            assert!(pixels.chunks(4).any(|p| p == [0xFF, 0xC2, 0x0C, 255]));
            assert!(pixels.chunks(4).any(|p| p == [255, 255, 255, 255]));
        }
    }

    #[test]
    fn the_tray_badge_shows_the_count_without_covering_the_logo() {
        for size in [16usize, 20, 24, 32] {
            let base: Vec<u8> = [10u8, 20, 30, 255].repeat(size * size);
            for label in ["1", "9", "9+"] {
                let badge = tray_badge(&base, size, label);
                assert_eq!(badge.len(), size * size * 4);
                // The middle of the tile still belongs to the app logo.
                assert_eq!(
                    at_size(&badge, size, size / 2, size / 2),
                    [10, 20, 30, 255],
                    "size {size}, label {label}: badge covers the logo"
                );
                assert!(
                    badge
                        .chunks(4)
                        .any(|p| p == [OVERLAY_RED[0], OVERLAY_RED[1], OVERLAY_RED[2], 255]),
                    "size {size}, label {label}: no red badge"
                );
                assert!(
                    badge.chunks(4).any(|p| p == [255, 255, 255, 255]),
                    "size {size}, label {label}: no digits"
                );
            }
        }
    }

    #[test]
    fn downscaling_averages_and_keeps_transparency() {
        // 4×4: left half opaque white, right half transparent.
        let row: Vec<u8> = [
            [255u8, 255, 255, 255],
            [255, 255, 255, 255],
            [0, 0, 0, 0],
            [0, 0, 0, 0],
        ]
        .concat();
        let source = row.repeat(4);
        let half = downscale(&source, 4, 2);
        assert_eq!(at_size(&half, 2, 0, 0), [255, 255, 255, 255]);
        assert_eq!(at_size(&half, 2, 1, 1)[3], 0);
        // An uneven ratio blends the shared column instead of dropping it,
        // and the transparent part does not darken the colour.
        let third = downscale(&source, 4, 3);
        let middle = at_size(&third, 3, 1, 1);
        assert_eq!(&middle[..3], &[255, 255, 255]);
        assert!(middle[3] > 0 && middle[3] < 255);
    }
}
