//! Image decoding (JPEG/WebP) and cover-fit scaling with optional focal point.

#[derive(Clone)]
pub struct Rgb {
    pub width: u32,
    pub height: u32,
    /// Interleaved RGB, 3 bytes per pixel, row-major.
    pub data: Vec<u8>,
}

impl Rgb {
    pub fn new(width: u32, height: u32) -> Self {
        Rgb {
            width,
            height,
            data: vec![0u8; width as usize * height as usize * 3],
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> (u8, u8, u8) {
        let i = ((y * self.width + x) * 3) as usize;
        (self.data[i], self.data[i + 1], self.data[i + 2])
    }

    pub fn put_pixel(&mut self, x: u32, y: u32, c: (u8, u8, u8)) {
        if x >= self.width || y >= self.height {
            return;
        }
        let i = ((y * self.width + x) * 3) as usize;
        self.data[i] = c.0;
        self.data[i + 1] = c.1;
        self.data[i + 2] = c.2;
    }
}

pub fn decode(bytes: &[u8]) -> Result<Rgb, String> {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        decode_jpeg(bytes)
    } else if is_webp(bytes) {
        decode_webp(bytes)
    } else {
        Err("unrecognized image format (expected JPEG or WebP)".into())
    }
}

fn decode_jpeg(bytes: &[u8]) -> Result<Rgb, String> {
    let mut dec = zune_jpeg::JpegDecoder::new(bytes);
    let data = dec.decode().map_err(|e| format!("jpeg decode: {e:?}"))?;
    let info = dec.info().ok_or("jpeg: missing dimensions")?;
    let (w, h) = (info.width as u32, info.height as u32);
    let need = w as usize * h as usize * 3;
    if data.len() < need {
        return Err(format!(
            "jpeg: buffer too small ({} < {need})",
            data.len()
        ));
    }
    Ok(Rgb {
        width: w,
        height: h,
        data,
    })
}

fn decode_webp(bytes: &[u8]) -> Result<Rgb, String> {
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("webp init: {e:?}"))?;
    let (w, h) = dec.dimensions();
    let size = dec.output_buffer_size().ok_or("webp: image too large")?;
    let mut buf = vec![0u8; size];
    dec.read_image(&mut buf)
        .map_err(|e| format!("webp decode: {e:?}"))?;
    let data = if dec.has_alpha() {
        rgba_to_rgb(&buf, w, h)
    } else {
        buf
    };
    Ok(Rgb {
        width: w,
        height: h,
        data,
    })
}

/// Colour bars + grey gradient, for verifying the display path without Immich.
pub fn test_pattern(w: u32, h: u32) -> Rgb {
    let bars = [
        (255, 255, 255),
        (255, 255, 0),
        (0, 255, 255),
        (0, 255, 0),
        (255, 0, 255),
        (255, 0, 0),
        (0, 0, 255),
    ];
    let mut img = Rgb::new(w, h);
    if w == 0 || h == 0 {
        return img;
    }
    let bar_w = (w as usize / bars.len()).max(1);
    let grad_top = (h as f32 * 0.8) as u32;
    for y in 0..h {
        for x in 0..w {
            if y >= grad_top {
                let v = (x as f32 / (w.max(2) - 1) as f32 * 255.0) as u8;
                img.put_pixel(x, y, (v, v, v));
            } else {
                img.put_pixel(x, y, bars[(x as usize / bar_w).min(bars.len() - 1)]);
            }
        }
    }
    img
}

fn is_webp(b: &[u8]) -> bool {
    b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP"
}

fn rgba_to_rgb(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let px = w as usize * h as usize;
    let mut out = Vec::with_capacity(px * 3);
    for i in 0..px {
        let j = i * 4;
        out.push(rgba[j]);
        out.push(rgba[j + 1]);
        out.push(rgba[j + 2]);
    }
    out
}

/// Scale + center/face-biased crop of `src` into a `dw`x`dh` RGB buffer.
/// `focus` is a normalized (0..1) source coordinate to keep near the center.
pub fn cover_crop_scale(src: &Rgb, dw: u32, dh: u32, focus: Option<(f32, f32)>) -> Rgb {
    let mut out = Rgb::new(dw, dh);
    if dw == 0 || dh == 0 || src.width == 0 || src.height == 0 {
        return out;
    }
    let sw = src.width as f32;
    let sh = src.height as f32;
    let dwf = dw as f32;
    let dhf = dh as f32;
    let scale = (dwf / sw).max(dhf / sh);
    let scaled_w = sw * scale;
    let scaled_h = sh * scale;
    let max_ox = (scaled_w - dwf).max(0.0);
    let max_oy = (scaled_h - dhf).max(0.0);

    let (ox, oy) = match focus {
        Some((fx, fy)) => {
            let fx = fx.clamp(0.0, 1.0);
            let fy = fy.clamp(0.0, 1.0);
            (
                (fx * scaled_w - dwf / 2.0).clamp(0.0, max_ox),
                (fy * scaled_h - dhf / 2.0).clamp(0.0, max_oy),
            )
        }
        None => (max_ox / 2.0, max_oy / 2.0),
    };

    for y in 0..dh {
        for x in 0..dw {
            let sx = (x as f32 + ox) / scale;
            let sy = (y as f32 + oy) / scale;
            let c = sample_bilinear(src, sx, sy);
            out.put_pixel(x, y, c);
        }
    }
    out
}

fn sample_bilinear(src: &Rgb, x: f32, y: f32) -> (u8, u8, u8) {
    let w = src.width as i32;
    let h = src.height as i32;
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let x0c = x0.clamp(0, w - 1) as u32;
    let y0c = y0.clamp(0, h - 1) as u32;
    let x1c = (x0 + 1).clamp(0, w - 1) as u32;
    let y1c = (y0 + 1).clamp(0, h - 1) as u32;

    let p00 = src.pixel(x0c, y0c);
    let p10 = src.pixel(x1c, y0c);
    let p01 = src.pixel(x0c, y1c);
    let p11 = src.pixel(x1c, y1c);

    let lerp = |a: u8, b: u8, t: f32| -> u8 {
        (a as f32 + (b as f32 - a as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };

    let r0 = lerp(p00.0, p10.0, fx);
    let r1 = lerp(p01.0, p11.0, fx);
    let g0 = lerp(p00.1, p10.1, fx);
    let g1 = lerp(p01.1, p11.1, fx);
    let b0 = lerp(p00.2, p10.2, fx);
    let b1 = lerp(p01.2, p11.2, fx);

    (lerp(r0, r1, fy), lerp(g0, g1, fy), lerp(b0, b1, fy))
}

/// Scale to fit entirely inside dw x dh (contain), centered on black bars.
pub fn fit_scale(src: &Rgb, dw: u32, dh: u32) -> Rgb {
    let mut out = Rgb::new(dw, dh);
    if dw == 0 || dh == 0 || src.width == 0 || src.height == 0 {
        return out;
    }
    let sw = src.width as f32;
    let sh = src.height as f32;
    let scale = (dw as f32 / sw).min(dh as f32 / sh);
    let w = ((sw * scale).round() as u32).max(1).min(dw);
    let h = ((sh * scale).round() as u32).max(1).min(dh);
    let scaled = cover_crop_scale(src, w, h, None);
    let ox = (dw - w) / 2;
    let oy = (dh - h) / 2;
    blit(&mut out, &scaled, ox, oy);
    out
}

/// Single image, Immich-Kiosk style: a blurred cover-copy as background, the
/// whole image contained (never cropped) on top.
pub fn contain_on_blur(src: &Rgb, dw: u32, dh: u32, blur: bool) -> Rgb {
    if !blur {
        return fit_scale(src, dw, dh);
    }
    let mut out = blurred_cover(src, dw, dh);
    let (w, h) = contain_dims(src, dw, dh);
    if w == 0 || h == 0 {
        return out;
    }
    let fg = cover_crop_scale(src, w, h, None);
    let ox = (dw - w) / 2;
    let oy = (dh - h) / 2;
    blit(&mut out, &fg, ox, oy);
    out
}

/// Two images side by side (equal halves). Each half is contain+blur, matching
/// Immich Kiosk's splitview layout.
pub fn splitview(left: &Rgb, right: &Rgb, dw: u32, dh: u32, blur: bool) -> Rgb {
    let mut out = Rgb::new(dw, dh);
    if dw < 2 || dh == 0 {
        return out;
    }
    let hw = dw / 2;
    let rw = dw - hw;
    let l = contain_on_blur(left, hw, dh, blur);
    let r = contain_on_blur(right, rw, dh, blur);
    blit(&mut out, &l, 0, 0);
    blit(&mut out, &r, hw, 0);
    out
}

fn contain_dims(src: &Rgb, dw: u32, dh: u32) -> (u32, u32) {
    let sw = src.width as f32;
    let sh = src.height as f32;
    let scale = (dw as f32 / sw).min(dh as f32 / sh);
    (
        ((sw * scale).round() as u32).max(1).min(dw),
        ((sh * scale).round() as u32).max(1).min(dh),
    )
}

fn blurred_cover(src: &Rgb, dw: u32, dh: u32) -> Rgb {
    let sw = (dw / 6).max(16);
    let sh = (dh / 6).max(16);
    let small = cover_crop_scale(src, sw, sh, None);
    let blurred = box_blur(&small, (sw / 24).max(2));
    let mut up = cover_crop_scale(&blurred, dw, dh, None);
    for b in up.data.iter_mut() {
        *b = (*b as u32 * 55 / 100) as u8;
    }
    up
}

fn box_blur(src: &Rgb, radius: u32) -> Rgb {
    let w = src.width as i32;
    let h = src.height as i32;
    if radius == 0 || w == 0 || h == 0 {
        return Rgb {
            width: src.width,
            height: src.height,
            data: src.data.clone(),
        };
    }
    let r = radius as i32;
    let len = src.data.len();
    let mut tmp = vec![0u8; len];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0i32; 3];
            let mut n = 0i32;
            for dx in -r..=r {
                let xx = (x + dx).clamp(0, w - 1);
                let i = ((y * w + xx) * 3) as usize;
                acc[0] += src.data[i] as i32;
                acc[1] += src.data[i + 1] as i32;
                acc[2] += src.data[i + 2] as i32;
                n += 1;
            }
            let o = ((y * w + x) * 3) as usize;
            tmp[o] = (acc[0] / n) as u8;
            tmp[o + 1] = (acc[1] / n) as u8;
            tmp[o + 2] = (acc[2] / n) as u8;
        }
    }
    let mut out = vec![0u8; len];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0i32; 3];
            let mut n = 0i32;
            for dy in -r..=r {
                let yy = (y + dy).clamp(0, h - 1);
                let i = ((yy * w + x) * 3) as usize;
                acc[0] += tmp[i] as i32;
                acc[1] += tmp[i + 1] as i32;
                acc[2] += tmp[i + 2] as i32;
                n += 1;
            }
            let o = ((y * w + x) * 3) as usize;
            out[o] = (acc[0] / n) as u8;
            out[o + 1] = (acc[1] / n) as u8;
            out[o + 2] = (acc[2] / n) as u8;
        }
    }
    Rgb {
        width: src.width,
        height: src.height,
        data: out,
    }
}

fn blit(dst: &mut Rgb, src: &Rgb, ox: u32, oy: u32) {
    for y in 0..src.height {
        for x in 0..src.width {
            let (dx, dy) = (ox + x, oy + y);
            if dx < dst.width && dy < dst.height {
                dst.put_pixel(dx, dy, src.pixel(x, y));
            }
        }
    }
}

/// Full-screen blurred background (no foreground).
pub fn blurred_bg(src: &Rgb, dw: u32, dh: u32) -> Rgb {
    blurred_cover(src, dw, dh)
}

/// Linear cross-fade of `a` -> `b` by `t` (0..1) into `dst` (same dims).
pub fn blend_into(dst: &mut Rgb, a: &Rgb, b: &Rgb, t: f32) {
    let t = t.clamp(0.0, 1.0);
    let n = dst.data.len().min(a.data.len()).min(b.data.len());
    for i in 0..n {
        let av = a.data[i] as f32;
        let bv = b.data[i] as f32;
        dst.data[i] = (av + (bv - av) * t).round() as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, c: (u8, u8, u8)) -> Rgb {
        let mut r = Rgb::new(w, h);
        for y in 0..h {
            for x in 0..w {
                r.put_pixel(x, y, c);
            }
        }
        r
    }

    #[test]
    fn scales_to_target_size() {
        let src = solid(4, 2, (10, 20, 30));
        let out = cover_crop_scale(&src, 2, 2, None);
        assert_eq!(out.width, 2);
        assert_eq!(out.height, 2);
        assert_eq!(out.data.len(), 2 * 2 * 3);
        // Solid source stays solid.
        assert_eq!(out.pixel(0, 0), (10, 20, 30));
        assert_eq!(out.pixel(1, 1), (10, 20, 30));
    }

    #[test]
    fn focus_is_clamped() {
        let src = solid(100, 100, (1, 2, 3));
        let out = cover_crop_scale(&src, 50, 50, Some((5.0, -5.0)));
        assert_eq!((out.width, out.height), (50, 50));
        assert_eq!(out.pixel(25, 25), (1, 2, 3));
    }

    #[test]
    fn zero_sizes_are_safe() {
        let src = solid(10, 10, (0, 0, 0));
        let out = cover_crop_scale(&src, 0, 0, None);
        assert_eq!(out.width, 0);
        assert!(out.data.is_empty());
    }

    #[test]
    fn rejects_unknown() {
        assert!(decode(&[0, 1, 2, 3]).is_err());
    }

    #[test]
    fn rgba_to_rgb_strips_alpha() {
        let rgba = vec![1, 2, 3, 255, 4, 5, 6, 128];
        assert_eq!(rgba_to_rgb(&rgba, 2, 1), vec![1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn detects_webp() {
        assert!(is_webp(b"RIFF\x00\x00\x00\x00WEBPxxxx"));
        assert!(!is_webp(b"RIFF\x00\x00\x00\x00WAVE"));
    }

    #[test]
    fn test_pattern_has_content() {
        let p = test_pattern(64, 48);
        assert_eq!((p.width, p.height), (64, 48));
        assert_eq!(p.data.len(), 64 * 48 * 3);
        assert!(p.data.iter().any(|&b| b != 0));
    }

    #[test]
    fn splitview_dims() {
        let l = solid(30, 40, (1, 1, 1));
        let r = solid(30, 40, (2, 2, 2));
        let out = splitview(&l, &r, 1024, 600, true);
        assert_eq!((out.width, out.height), (1024, 600));
    }

    #[test]
    fn contain_on_blur_shows_whole_image() {
        // A tall portrait into a wide frame: foreground must not be cropped away.
        let src = solid(30, 60, (200, 50, 50));
        let out = contain_on_blur(&src, 200, 100, true);
        assert_eq!((out.width, out.height), (200, 100));
        // center should be the (undarkened) foreground colour
        let c = out.pixel(100, 50);
        assert!(c.0 > 150, "center not foreground: {c:?}");
    }

    #[test]
    fn box_blur_runs() {
        let src = solid(16, 16, (10, 20, 30));
        let b = box_blur(&src, 2);
        assert_eq!((b.width, b.height), (16, 16));
        assert_eq!(b.data.len(), 16 * 16 * 3);
    }
}
