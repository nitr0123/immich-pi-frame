//! Self-contained 5x7 bitmap font + overlays (clock, date, metadata, weather),
//! so the binary needs no font asset.

use crate::image::Rgb;

fn glyph(c: char) -> Option<[u8; 7]> {
    Some(match c.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00100, 0b01000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '\'' => [0b00100, 0b00100, 0b01000, 0b00000, 0b00000, 0b00000, 0b00000],
        '&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        '?' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '#' => [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010],
        ' ' => [0; 7],
        _ => return None,
    })
}

fn fill_block(rgb: &mut Rgb, x: u32, y: u32, scale: u32, c: (u8, u8, u8)) {
    for dy in 0..scale {
        for dx in 0..scale {
            rgb.put_pixel(x + dx, y + dy, c);
        }
    }
}

fn draw_glyph(rgb: &mut Rgb, x: u32, y: u32, g: &[u8; 7], scale: u32, c: (u8, u8, u8)) {
    for (row, bits) in g.iter().enumerate() {
        for col in 0..5u32 {
            if *bits & (1u8 << (4 - col)) != 0 {
                fill_block(rgb, x + col * scale, y + row as u32 * scale, scale, c);
            }
        }
    }
}

pub fn text_width(text: &str, scale: u32) -> u32 {
    let n = text.chars().filter(|c| glyph(*c).is_some()).count() as u32;
    if n == 0 {
        0
    } else {
        (n * 6 - 1) * scale
    }
}

pub fn draw_text(rgb: &mut Rgb, x: u32, y: u32, text: &str, scale: u32, c: (u8, u8, u8)) {
    let scale = scale.max(1);
    let advance = 6 * scale;
    let mut i = 0u32;
    for ch in text.chars() {
        if let Some(g) = glyph(ch) {
            let gx = x + i * advance;
            draw_glyph(rgb, gx + scale, y + scale, &g, scale, (0, 0, 0));
            draw_glyph(rgb, gx, y, &g, scale, c);
            i += 1;
        }
    }
}

pub fn draw_text_right(rgb: &mut Rgb, right: u32, y: u32, text: &str, scale: u32, c: (u8, u8, u8)) {
    let w = text_width(text, scale);
    let x = right.saturating_sub(w);
    draw_text(rgb, x, y, text, scale, c);
}

/// Multiply a rectangle's brightness (0..100 percent) to make text readable.
pub fn darken_rect(rgb: &mut Rgb, x: u32, y: u32, w: u32, h: u32, percent: u32) {
    let p = percent.min(100);
    for yy in y..(y + h).min(rgb.height) {
        for xx in x..(x + w).min(rgb.width) {
            let i = ((yy * rgb.width + xx) * 3) as usize;
            rgb.data[i] = (rgb.data[i] as u32 * p / 100) as u8;
            rgb.data[i + 1] = (rgb.data[i + 1] as u32 * p / 100) as u8;
            rgb.data[i + 2] = (rgb.data[i + 2] as u32 * p / 100) as u8;
        }
    }
}

pub fn draw_clock(rgb: &mut Rgb, hour: u8, minute: u8) {
    let scale = (rgb.height / 120).max(2);
    let margin = scale * 2;
    let text = format!("{hour:02}:{minute:02}");
    draw_text(rgb, margin, margin, &text, scale, (255, 255, 255));
}

/// Bottom-left multi-line metadata block with a dark scrim behind it.
pub fn draw_metadata(rgb: &mut Rgb, lines: &[String]) {
    let scale = (rgb.height / 240).max(2);
    let lh = 8 * scale;
    let margin = scale * 2;
    let lines: Vec<&String> = lines.iter().filter(|l| !l.is_empty()).collect();
    if lines.is_empty() {
        return;
    }
    let block_h = lines.len() as u32 * lh + margin;
    let y0 = rgb.height.saturating_sub(block_h);
    darken_rect(rgb, 0, y0, rgb.width, block_h, 35);
    for (i, line) in lines.iter().enumerate() {
        draw_text(rgb, margin, y0 + margin / 2 + i as u32 * lh, line, scale, (245, 245, 245));
    }
}

/// Top-right single-line overlay (e.g. weather) with a small scrim.
pub fn draw_top_right(rgb: &mut Rgb, text: &str) {
    let scale = (rgb.height / 150).max(2);
    let margin = scale * 2;
    let w = text_width(text, scale);
    let h = 7 * scale;
    darken_rect(rgb, rgb.width.saturating_sub(w + margin * 2), 0, w + margin * 2, h + margin * 2, 35);
    draw_text_right(rgb, rgb.width.saturating_sub(margin), margin, text, scale, (255, 255, 255));
}

/// Thin progress bar along the bottom edge (fraction 0..1).
pub fn draw_progress(rgb: &mut Rgb, frac: f32) {
    let h = (rgb.height / 200).max(3);
    let y0 = rgb.height.saturating_sub(h);
    let fill = ((rgb.width as f32 * frac.clamp(0.0, 1.0)) as u32).min(rgb.width);
    for y in y0..rgb.height {
        for x in 0..fill {
            let i = ((y * rgb.width + x) * 3) as usize;
            rgb.data[i] = 255;
            rgb.data[i + 1] = 255;
            rgb.data[i + 2] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_draws_pixels() {
        let mut rgb = Rgb::new(200, 100);
        draw_clock(&mut rgb, 12, 34);
        assert!(rgb.data.chunks_exact(3).any(|p| p != [0, 0, 0]));
    }

    #[test]
    fn text_width_nonzero() {
        assert!(text_width("BERLIN", 2) > 0);
        assert_eq!(text_width("", 2), 0);
    }

    #[test]
    fn metadata_draws() {
        let mut rgb = Rgb::new(300, 200);
        draw_metadata(&mut rgb, &["2024-06-01".to_string(), "BERLIN, GERMANY".to_string()]);
        assert!(rgb.data.iter().any(|&b| b > 150));
    }

    #[test]
    fn unknown_chars_skipped() {
        let mut rgb = Rgb::new(50, 50);
        draw_text(&mut rgb, 0, 0, "@@@", 2, (255, 0, 0));
        assert!(rgb.data.iter().all(|&b| b == 0));
    }
}
