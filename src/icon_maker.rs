//! Icons made in NimbleBar for tray apps (so several copies of one app in
//! the tray can be told apart, like their app buttons): a few letters
//! on a coloured circle or rounded square, or an emoji with or without a
//! background. Drawn once into a PNG (`win::icon_maker`), which the tray
//! then uses like any chosen image.
//!
//! This module holds what doesn't touch Windows: the description of an
//! icon, the shapes' coverage, putting the layers together, and the colours
//! offered (from the palettes, never typed in here).

use crate::theme::{Rgb, THEMES};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Circle,
    Square,
    /// No background: the letters or emoji alone.
    None,
}

impl Shape {
    pub fn key(self) -> &'static str {
        match self {
            Shape::Circle => "circle",
            Shape::Square => "square",
            Shape::None => "none",
        }
    }

    pub fn parse(s: &str) -> Shape {
        match s.trim() {
            "square" => Shape::Square,
            "none" => Shape::None,
            _ => Shape::Circle,
        }
    }
}

/// What an icon is made of. Saved beside its PNG as one line,
/// `<shape>\t<#background>\t<text>`, so it can be opened again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub text: String,
    pub bg: Rgb,
    pub shape: Shape,
}

impl Spec {
    pub fn format(&self) -> String {
        format!(
            "{}\t#{:02X}{:02X}{:02X}\t{}",
            self.shape.key(),
            self.bg.0,
            self.bg.1,
            self.bg.2,
            self.text.replace(['\t', '\n', '\r'], " ")
        )
    }

    pub fn parse(line: &str) -> Option<Spec> {
        let mut f = line.trim_end_matches(['\r', '\n']).splitn(3, '\t');
        let shape = Shape::parse(f.next()?);
        let bg = Rgb::parse(f.next()?)?;
        let text = f.next().unwrap_or("").to_string();
        Some(Spec { text, bg, shape })
    }

    /// Whether the text holds an emoji, drawn in colour rather than as
    /// letters in one colour.
    pub fn is_emoji(&self) -> bool {
        self.text.chars().any(is_emoji_char)
    }

    /// The letters' colour: the dark palette's text colour or the light
    /// palette's, whichever stands out more on the background.
    pub fn ink(&self) -> Rgb {
        let light = crate::theme::by_id("dark").fg;
        let dark = crate::theme::by_id("light").fg;
        if contrast(self.bg, light) >= contrast(self.bg, dark) {
            light
        } else {
            dark
        }
    }
}

fn is_emoji_char(c: char) -> bool {
    let u = c as u32;
    (0x1F000..=0x1FAFF).contains(&u) || (0x2600..=0x27BF).contains(&u) || (0x2B00..=0x2BFF).contains(&u) || u == 0xFE0F
}

/// WCAG relative luminance.
fn luminance(c: Rgb) -> f64 {
    let ch = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c.0) + 0.7152 * ch(c.1) + 0.0722 * ch(c.2)
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn hue(c: Rgb) -> f64 {
    let (r, g, b) = (c.0 as f64, c.1 as f64, c.2 as f64);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    if mx == mn {
        return 0.0;
    }
    let d = mx - mn;
    let h = if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h * 60.0
}

fn saturation(c: Rgb) -> f64 {
    let (mx, mn) = (c.0.max(c.1).max(c.2) as f64, c.0.min(c.1).min(c.2) as f64);
    if mx == 0.0 {
        0.0
    } else {
        (mx - mn) / mx
    }
}

/// The background colours offered: the palettes' accents and their good,
/// warning and bad colours, the vivid ones only, no two alike, in hue order.
pub fn palette() -> Vec<Rgb> {
    let mut v: Vec<Rgb> = Vec::new();
    for t in THEMES {
        for c in [t.accent, t.ok, t.warn, t.bad] {
            if saturation(c) < 0.35 {
                continue;
            }
            let near = |a: Rgb| {
                (a.0 as i32 - c.0 as i32).abs() + (a.1 as i32 - c.1 as i32).abs() + (a.2 as i32 - c.2 as i32).abs() < 60
            };
            if !v.iter().any(|&a| near(a)) {
                v.push(c);
            }
        }
    }
    v.sort_by(|a, b| hue(*a).partial_cmp(&hue(*b)).unwrap_or(std::cmp::Ordering::Equal));
    v.truncate(14);
    v
}

/// The shape's coverage, 0 to 255 per pixel, 4×4 samples each.
pub fn mask(size: usize, shape: Shape) -> Vec<u8> {
    let s = size as f64;
    let r = s / 2.0;
    // The rounded square's corner radius.
    let cr = s * 0.22;
    let inside = |x: f64, y: f64| match shape {
        Shape::None => true,
        Shape::Circle => (x - r).powi(2) + (y - r).powi(2) <= r * r,
        Shape::Square => {
            let dx = (x.min(s - x) - cr).min(0.0);
            let dy = (y.min(s - y) - cr).min(0.0);
            dx * dx + dy * dy <= cr * cr
        }
    };
    let mut out = vec![0u8; size * size];
    for py in 0..size {
        for px in 0..size {
            let mut n = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    if inside(px as f64 + (sx as f64 + 0.5) / 4.0, py as f64 + (sy as f64 + 0.5) / 4.0) {
                        n += 1;
                    }
                }
            }
            out[py * size + px] = (n * 255 / 16) as u8;
        }
    }
    out
}

/// Put an icon together, as straight-alpha `0xAARRGGBB` for a PNG.
/// `ink` is the letters' coverage (0 to 255, one per pixel) drawn in
/// `ink_colour`; `colour` is a premultiplied `0xAARRGGBB` layer (an emoji);
/// either may be empty. The background fills the shape when there is one.
pub fn compose(size: usize, spec: &Spec, ink: &[u8], ink_colour: Rgb, colour: &[u32]) -> Vec<u32> {
    let m = mask(size, spec.shape);
    let mut out = vec![0u32; size * size];
    for i in 0..size * size {
        // Premultiplied layers, painted bottom to top.
        let (mut a, mut r, mut g, mut b) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let mut over = |sa: f64, sr: f64, sg: f64, sb: f64| {
            r = sr + r * (1.0 - sa);
            g = sg + g * (1.0 - sa);
            b = sb + b * (1.0 - sa);
            a = sa + a * (1.0 - sa);
        };
        if spec.shape != Shape::None {
            let ma = m[i] as f64 / 255.0;
            over(ma, spec.bg.0 as f64 * ma, spec.bg.1 as f64 * ma, spec.bg.2 as f64 * ma);
        }
        if let Some(&k) = ink.get(i) {
            let ka = k as f64 / 255.0;
            over(ka, ink_colour.0 as f64 * ka, ink_colour.1 as f64 * ka, ink_colour.2 as f64 * ka);
        }
        if let Some(&c) = colour.get(i) {
            let ca = (c >> 24) as f64 / 255.0;
            over(ca, ((c >> 16) & 0xFF) as f64, ((c >> 8) & 0xFF) as f64, (c & 0xFF) as f64);
        }
        if a <= 0.0 {
            continue;
        }
        let un = |v: f64| (v / a).round().clamp(0.0, 255.0) as u32;
        out[i] = ((a * 255.0).round() as u32) << 24 | un(r) << 16 | un(g) << 8 | un(b);
    }
    out
}

/// Emoji offered with one click; any other can be typed (Win+. opens
/// Windows' emoji panel in the text box).
pub const EMOJI: [&str; 24] = [
    "\u{1F916}",
    "\u{1F9E0}",
    "\u{1F4BC}",
    "\u{1F3E0}",
    "\u{1F680}",
    "\u{2B50}",
    "\u{1F525}",
    "\u{1F4A1}",
    "\u{1F3AF}",
    "\u{1F9EA}",
    "\u{1F4DD}",
    "\u{1F3A8}",
    "\u{1F3B5}",
    "\u{1F3AE}",
    "\u{1F4E6}",
    "\u{1F512}",
    "\u{1F310}",
    "\u{1F4AC}",
    "\u{1F98A}",
    "\u{1F431}",
    "\u{1F335}",
    "\u{1F34E}",
    "\u{2764}\u{FE0F}",
    "\u{2705}",
];

/// Straight alpha to premultiplied, for drawing.
pub fn premultiply(px: &[u32]) -> Vec<u32> {
    px.iter()
        .map(|&p| {
            let a = p >> 24;
            let m = |c: u32| (c * a + 127) / 255;
            a << 24 | m((p >> 16) & 0xFF) << 16 | m((p >> 8) & 0xFF) << 8 | m(p & 0xFF)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_round_trip() {
        let s = Spec { text: "AB1".into(), bg: Rgb(0xE8, 0x74, 0x3B), shape: Shape::Circle };
        assert_eq!(Spec::parse(&s.format()), Some(s.clone()));
        let e = Spec { text: "\u{1F916}".into(), bg: Rgb(0, 0, 0), shape: Shape::None };
        assert!(e.is_emoji() && !s.is_emoji());
        assert_eq!(Spec::parse(&e.format()), Some(e));
    }

    #[test]
    fn letters_take_the_ink_that_stands_out() {
        let pale = Spec { text: "A".into(), bg: crate::theme::by_id("light").bg, shape: Shape::Circle };
        let deep = Spec { text: "A".into(), bg: crate::theme::by_id("dark").bg, shape: Shape::Circle };
        assert_eq!(pale.ink(), crate::theme::by_id("light").fg);
        assert_eq!(deep.ink(), crate::theme::by_id("dark").fg);
    }

    #[test]
    fn a_circle_is_full_in_the_middle_and_empty_in_the_corners() {
        let m = mask(32, Shape::Circle);
        assert_eq!(m[16 * 32 + 16], 255);
        assert_eq!(m[0], 0);
        let sq = mask(32, Shape::Square);
        assert_eq!(sq[0], 0);
        assert_eq!(sq[16 * 32], 255);
        assert!(mask(8, Shape::None).iter().all(|&v| v == 255));
    }

    #[test]
    fn compose_paints_letters_over_the_background() {
        let spec = Spec { text: "A".into(), bg: Rgb(200, 100, 50), shape: Shape::Square };
        let ink = vec![255u8; 16 * 16];
        let px = compose(16, &spec, &ink, Rgb(10, 20, 30), &[]);
        assert_eq!(px[8 * 16 + 8], 0xFF0A141E);
        let no_ink = compose(16, &spec, &[], Rgb(0, 0, 0), &[]);
        assert_eq!(no_ink[8 * 16 + 8], 0xFFC86432);
    }

    #[test]
    fn the_palette_is_varied_and_from_the_palettes() {
        let p = palette();
        assert!(p.len() >= 6, "{}", p.len());
        assert!(p.iter().all(|c| THEMES.iter().any(|t| [t.accent, t.ok, t.warn, t.bad].contains(c))));
    }
}
