//! Smooth icon scaling. Icons rarely come in the exact pixel size the bar
//! needs (36 px for a 24 DIP icon at 150 %), and GDI's own stretch in
//! `DrawIconEx` is nearest-neighbour, which is what made them look jagged and
//! blurry on a 4K screen. This resamples premultiplied BGRA pixels with a
//! triangle filter whose width follows the scale, so shrinking averages every
//! source pixel and enlarging interpolates.

/// BGRA, straight alpha → premultiplied.
pub fn premultiply(px: &mut [u32]) {
    for p in px {
        let a = *p >> 24;
        let m = |c: u32| (c * a + 127) / 255;
        let b = m(*p & 0xFF);
        let g = m((*p >> 8) & 0xFF);
        let r = m((*p >> 16) & 0xFF);
        *p = a << 24 | r << 16 | g << 8 | b;
    }
}

fn weights(src: usize, dst: usize) -> Vec<Vec<(usize, f32)>> {
    let scale = src as f32 / dst as f32;
    let support = scale.max(1.0);
    (0..dst)
        .map(|d| {
            let centre = (d as f32 + 0.5) * scale;
            let lo = (centre - support).floor().max(0.0) as usize;
            let hi = ((centre + support).ceil() as usize).min(src);
            let mut w: Vec<(usize, f32)> = (lo..hi)
                .map(|s| {
                    let x = ((s as f32 + 0.5 - centre) / support).abs();
                    (s, (1.0 - x).max(0.0))
                })
                .filter(|(_, w)| *w > 0.0)
                .collect();
            if w.is_empty() {
                w.push(((centre as usize).min(src - 1), 1.0));
            }
            let sum: f32 = w.iter().map(|(_, x)| x).sum();
            for e in &mut w {
                e.1 /= sum;
            }
            w
        })
        .collect()
}

/// Resize premultiplied BGRA `src` (`sw`×`sh`, rows top to bottom) to
/// `dw`×`dh`.
pub fn resize(src: &[u32], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u32> {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || src.len() < sw * sh {
        return vec![0; dw * dh];
    }
    if sw == dw && sh == dh {
        return src[..sw * sh].to_vec();
    }
    let split = |p: u32| [(p & 0xFF) as f32, ((p >> 8) & 0xFF) as f32, ((p >> 16) & 0xFF) as f32, (p >> 24) as f32];
    // Horizontal pass: sh rows of dw pixels.
    let wx = weights(sw, dw);
    let mut mid = vec![[0f32; 4]; dw * sh];
    for y in 0..sh {
        for (x, ws) in wx.iter().enumerate() {
            let mut acc = [0f32; 4];
            for &(s, w) in ws {
                let c = split(src[y * sw + s]);
                for k in 0..4 {
                    acc[k] += c[k] * w;
                }
            }
            mid[y * dw + x] = acc;
        }
    }
    // Vertical pass.
    let wy = weights(sh, dh);
    let mut out = vec![0u32; dw * dh];
    for (y, ws) in wy.iter().enumerate() {
        for x in 0..dw {
            let mut acc = [0f32; 4];
            for &(s, w) in ws {
                let c = mid[s * dw + x];
                for k in 0..4 {
                    acc[k] += c[k] * w;
                }
            }
            let a = acc[3].round().clamp(0.0, 255.0) as u32;
            // Premultiplied: no channel may exceed alpha.
            let ch = |v: f32| (v.round().clamp(0.0, 255.0) as u32).min(a);
            out[y * dw + x] = a << 24 | ch(acc[2]) << 16 | ch(acc[1]) << 8 | ch(acc[0]);
        }
    }
    out
}

/// A glyph drawn `scale` times too large as a coverage mask (0 to 255,
/// `w`×`h`, both multiples of `scale`), turned into premultiplied BGRA at
/// 1× in colour `rgb` (0xRRGGBB). Each stroke is first grown by `grow`
/// mask pixels on every side (heavier lines: Segoe Fluent Icons' are thin),
/// then each `scale`×`scale` block is averaged. Averaging the supersampled
/// mask smooths edges in both directions; GDI's ClearType smooths only
/// sideways, which left the Wi-Fi arcs and the Bluetooth diagonals stepped.
pub fn glyph_from_mask(mask: &[u8], w: usize, h: usize, scale: usize, grow: usize, rgb: u32) -> Vec<u32> {
    if scale == 0 || !w.is_multiple_of(scale) || !h.is_multiple_of(scale) || mask.len() < w * h {
        return Vec::new();
    }
    let grown: Vec<u8> = if grow == 0 {
        mask[..w * h].to_vec()
    } else {
        // Max filter over a round neighbourhood, separably would square the
        // corners; the radius is small, so do it directly.
        let r = grow as isize;
        let offs: Vec<(isize, isize)> = (-r..=r)
            .flat_map(|dy| (-r..=r).map(move |dx| (dx, dy)))
            .filter(|(dx, dy)| dx * dx + dy * dy <= r * r + r)
            .collect();
        let mut g = vec![0u8; w * h];
        for y in 0..h as isize {
            for x in 0..w as isize {
                let mut m = 0u8;
                for &(dx, dy) in &offs {
                    let (sx, sy) = (x + dx, y + dy);
                    if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                        m = m.max(mask[sy as usize * w + sx as usize]);
                    }
                }
                g[y as usize * w + x as usize] = m;
            }
        }
        g
    };
    let (ow, oh) = (w / scale, h / scale);
    let n = (scale * scale) as u32;
    let (r, gg, b) = ((rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF);
    let mut out = vec![0u32; ow * oh];
    for oy in 0..oh {
        for ox in 0..ow {
            let mut sum = 0u32;
            for y in oy * scale..(oy + 1) * scale {
                for x in ox * scale..(ox + 1) * scale {
                    sum += grown[y * w + x] as u32;
                }
            }
            let a = (sum + n / 2) / n;
            let m = |c: u32| (c * a + 127) / 255;
            out[oy * ow + ox] = a << 24 | m(r) << 16 | m(gg) << 8 | m(b);
        }
    }
    out
}

/// Premultiplied pixels darkened by `pct` percent (alpha kept).
pub fn darken(px: &[u32], pct: u8) -> Vec<u32> {
    let k = 100 - pct.min(100) as u32;
    px.iter()
        .map(|p| {
            let c = |sh: u32| (((p >> sh) & 0xFF) * k / 100) << sh;
            (p & 0xFF00_0000) | c(16) | c(8) | c(0)
        })
        .collect()
}

/// Composite premultiplied `src` over an opaque BGRX destination pixel.
pub fn over(dst: u32, src: u32) -> u32 {
    let a = src >> 24;
    if a == 255 {
        return src | 0xFF00_0000;
    }
    if a == 0 {
        return dst;
    }
    let inv = 255 - a;
    let mix = |shift: u32| {
        let s = (src >> shift) & 0xFF;
        let d = (dst >> shift) & 0xFF;
        (s + (d * inv + 127) / 255).min(255) << shift
    };
    0xFF00_0000 | mix(16) | mix(8) | mix(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiply_halves_at_half_alpha() {
        let mut p = [0x80FF_FFFFu32, 0x0012_3456];
        premultiply(&mut p);
        assert_eq!(p[0], 0x8080_8080);
        assert_eq!(p[1], 0);
    }

    #[test]
    fn same_size_is_identity() {
        let src: Vec<u32> = (0..16).map(|i| 0xFF00_0000 | i).collect();
        assert_eq!(resize(&src, 4, 4, 4, 4), src);
    }

    #[test]
    fn flat_colour_stays_flat_both_ways() {
        let src = vec![0xFF40_80C0u32; 32 * 32];
        for (w, h) in [(36, 36), (24, 24), (48, 48), (16, 16)] {
            let out = resize(&src, 32, 32, w, h);
            assert!(out.iter().all(|&p| p == 0xFF40_80C0), "{w}x{h}");
        }
    }

    #[test]
    fn downscale_averages() {
        // A 2x2 checker of white and transparent averages to half white.
        let src = vec![0xFFFF_FFFF, 0, 0, 0xFFFF_FFFF];
        let out = resize(&src, 2, 2, 1, 1);
        let a = out[0] >> 24;
        assert!((126..=129).contains(&a), "{:08x}", out[0]);
    }

    #[test]
    fn premultiplied_invariant_holds() {
        let src: Vec<u32> = (0..48 * 48).map(|i| if i % 3 == 0 { 0xFFFF_0000 } else { 0x4020_1010 }).collect();
        for p in resize(&src, 48, 48, 36, 36) {
            let a = p >> 24;
            assert!((p >> 16 & 0xFF) <= a && (p >> 8 & 0xFF) <= a && (p & 0xFF) <= a);
        }
    }

    #[test]
    fn compositing() {
        assert_eq!(over(0xFF00_0000, 0xFFFF_FFFF), 0xFFFF_FFFF);
        assert_eq!(over(0xFF12_3456, 0), 0xFF12_3456);
        assert_eq!(over(0xFF00_0000, 0x8080_8080), 0xFF80_8080);
    }

    #[test]
    fn darken_keeps_alpha() {
        assert_eq!(darken(&[0xFFFF_FFFF, 0x8080_8080], 50), vec![0xFF7F_7F7F, 0x8040_4040]);
        assert_eq!(darken(&[0xFF12_3456], 0), vec![0xFF12_3456]);
    }

    #[test]
    fn glyph_mask_downsamples_and_grows() {
        // A 1-pixel vertical line in an 8x8 mask at 4x: half of the first
        // column of output pixels' blocks is... one quarter covered.
        let mut mask = vec![0u8; 64];
        for y in 0..8 {
            mask[y * 8 + 1] = 255;
        }
        let g = glyph_from_mask(&mask, 8, 8, 4, 0, 0xFFFFFF);
        assert_eq!(g.len(), 4);
        assert_eq!(g[0] >> 24, 64);
        assert_eq!(g[1] >> 24, 0);
        // Grown by one mask pixel: three columns of four.
        let g = glyph_from_mask(&mask, 8, 8, 4, 1, 0xFFFFFF);
        assert_eq!(g[0] >> 24, 191);
        // Colour is premultiplied.
        let g = glyph_from_mask(&[255; 16], 4, 4, 4, 0, 0x804020);
        assert_eq!(g, vec![0xFF80_4020]);
    }
}
