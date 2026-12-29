//! Colours: drawing code takes every colour from the theme,
//! never a hard-coded one. The palettes are in `src/palettes.rs`.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn hex(v: u32) -> Rgb {
        Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    /// `#RRGGBB` or `RRGGBB`.
    pub fn parse(s: &str) -> Option<Rgb> {
        let h = s.trim().trim_start_matches('#');
        if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(h, 16).ok().map(Rgb::hex)
    }

    /// Win32 `COLORREF` layout: `0x00BBGGRR`.
    pub fn colorref(self) -> u32 {
        (self.2 as u32) << 16 | (self.1 as u32) << 8 | self.0 as u32
    }
}

/// `a` moved towards `b` by `t` (0.0 = a, 1.0 = b).
pub fn blend(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let m = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t.clamp(0.0, 1.0)).round() as u8;
    Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// `c` see-through, as a pixel to lay over others: at 0.6 they keep 0.4 of
/// their own colour.
pub fn veil(c: Rgb, cover: f64) -> u32 {
    let m = |v: u32| (v as f64 * cover.clamp(0.0, 1.0)).round() as u32;
    m(255) << 24 | m(c.0 as u32) << 16 | m(c.1 as u32) << 8 | m(c.2 as u32)
}

/// `c` darker (`pct` below 100: towards black) or lighter (above 100:
/// towards white, half as fast, so 150 is a quarter of the way).
pub fn brightness(c: Rgb, pct: u8) -> Rgb {
    let p = pct as f64 / 100.0;
    if p <= 1.0 {
        blend(Rgb(0, 0, 0), c, p)
    } else {
        blend(c, Rgb(255, 255, 255), (p - 1.0) / 2.0)
    }
}

/// Half-and-half mix, rounding down.
pub fn mix(a: Rgb, b: Rgb) -> Rgb {
    let m = |x: u8, y: u8| ((x as u16 + y as u16) / 2) as u8;
    Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// One palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Stored in `nimblebar.ini` (`theme = graphite`).
    pub id: &'static str,
    /// What the settings window shows.
    pub name: &'static str,
    /// Its group in the theme list: Dark, Warm dark, Light, Other.
    pub group: &'static str,
    pub dark: bool,
    pub bg: Rgb,
    pub elev: Rgb,
    pub border: Rgb,
    pub fg: Rgb,
    pub fg_dim: Rgb,
    pub accent: Rgb,
    /// Text on an accent fill: dark ink on a light accent, white on a dark
    /// one.
    pub on_accent: Rgb,
    pub ok: Rgb,
    pub warn: Rgb,
    pub bad: Rgb,
}

/// The id of the palette made of a contrast theme's colours.
pub const CONTRAST: &str = "contrast";

impl Theme {
    /// A Windows contrast theme as a palette. Its colours are used as they
    /// are: nothing is dimmed, and no colour set for the bar replaces them.
    pub fn contrast(window: Rgb, text: Rgb, highlight: Rgb, highlight_text: Rgb) -> Theme {
        let light = window.0 as u32 * 3 + window.1 as u32 * 6 + window.2 as u32;
        Theme {
            id: CONTRAST,
            name: n!("Windows' contrast theme"),
            group: "Other",
            dark: light < 1280,
            bg: window,
            elev: window,
            border: text,
            fg: text,
            fg_dim: text,
            accent: highlight,
            on_accent: highlight_text,
            ok: text,
            warn: text,
            bad: text,
        }
    }

    /// The bar's colour: `dark` or `light`, whichever is set for a theme
    /// like this one, or its own.
    pub fn fill(&self, dark: Option<Rgb>, light: Option<Rgb>) -> Rgb {
        let set = if self.dark { dark } else { light };
        set.filter(|_| self.id != CONTRAST).unwrap_or(self.bar_fill())
    }

    /// That colour `fill` at the brightness that is set.
    pub fn shaded(&self, fill: Rgb, pct: u8) -> Rgb {
        if self.id == CONTRAST {
            fill
        } else {
            brightness(fill, pct)
        }
    }

    /// The theme with its text and glyph colours moved towards `fill` (the
    /// bar's colour): `pct` 100 leaves them as they are; 50 is half way.
    /// Pure white glares on some screens.
    pub fn dimmed(&self, fill: Rgb, pct: u8) -> Theme {
        let t = if self.id == CONTRAST { 1.0 } else { pct.min(100) as f64 / 100.0 };
        Theme { fg: blend(fill, self.fg, t), fg_dim: blend(fill, self.fg_dim, t), ..*self }
    }

    /// How much of a text colour is left at a brightness setting: all of it
    /// in a contrast theme.
    pub fn level(&self, pct: u8) -> f64 {
        if self.id == CONTRAST {
            1.0
        } else {
            pct as f64 / 100.0
        }
    }

    /// A chosen row on `fill`, and its text: in a contrast theme its own
    /// colours for that, where a shade of the fill would hardly show.
    pub fn chosen(&self, fill: Rgb) -> (Rgb, Rgb) {
        if self.id == CONTRAST {
            (self.accent, self.on_accent)
        } else {
            (blend(fill, self.fg, 0.12), self.fg)
        }
    }

    /// The bar's colour: one flat fill, edge to edge, no top line.
    pub fn bar_fill(&self) -> Rgb {
        if self.id == CONTRAST {
            self.bg
        } else {
            mix(self.elev, self.border)
        }
    }
}

pub use crate::palettes::THEMES;

/// The theme to use: `pref` (an id; `auto`, the old "follow Windows" value,
/// means `dark`). With `follow` on, a theme of the other mode than Windows'
/// gives way to the `light` or `dark` palette.
pub fn resolve(pref: &str, follow: bool, windows_light: bool) -> &'static Theme {
    let t = by_id(if pref.eq_ignore_ascii_case("auto") { "dark" } else { pref });
    if follow && t.dark == windows_light {
        by_id(if windows_light { "light" } else { "dark" })
    } else {
        t
    }
}

pub fn by_id(id: &str) -> &'static Theme {
    THEMES.iter().find(|t| t.id.eq_ignore_ascii_case(id)).unwrap_or(&THEMES[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_fill_is_documented_colour() {
        // The dark palette's own bar colour. A `bar_color` setting replaces it.
        assert_eq!(by_id("dark").bar_fill(), Rgb::hex(0x131317));
    }

    #[test]
    fn a_contrast_theme_is_used_as_it_is() {
        let (black, white, cyan) = (Rgb(0, 0, 0), Rgb(255, 255, 255), Rgb(0x1A, 0xEB, 0xFF));
        let t = Theme::contrast(black, white, cyan, black);
        assert!(t.dark && !Theme::contrast(white, black, cyan, black).dark);
        assert_eq!((t.fill(Some(cyan), Some(cyan)), t.shaded(black, 150)), (black, black));
        assert_eq!(t.dimmed(black, 40), t);
        assert_eq!((t.level(20), by_id("dark").level(20)), (1.0, 0.2));
        assert_eq!(t.chosen(black), (cyan, black), "a chosen row in the theme's own colours");
        assert_eq!(by_id("dark").fill(Some(cyan), None), cyan);
    }

    #[test]
    fn follow_windows() {
        assert_eq!(resolve("graphite", false, true).id, "graphite");
        assert_eq!(resolve("graphite", true, false).id, "graphite");
        assert_eq!(resolve("graphite", true, true).id, "light");
        assert_eq!(resolve("sepia", true, false).id, "dark");
        assert_eq!(resolve("auto", false, false).id, "dark");
        assert!(THEMES.len() >= 15 && THEMES.iter().any(|t| !t.dark));
    }

    #[test]
    fn blend_moves_towards() {
        assert_eq!(blend(Rgb(0, 0, 0), Rgb(200, 100, 50), 0.5), Rgb(100, 50, 25));
        assert_eq!(blend(Rgb(10, 10, 10), Rgb(0, 0, 0), 0.0), Rgb(10, 10, 10));
    }

    #[test]
    fn parse_hex() {
        assert_eq!(Rgb::parse("#0F0F10"), Some(Rgb(0x0F, 0x0F, 0x10)));
        assert_eq!(Rgb::parse("a0b0c0"), Some(Rgb(0xA0, 0xB0, 0xC0)));
        assert_eq!(Rgb::parse("#123"), None);
        assert_eq!(Rgb::parse("zzzzzz"), None);
    }

    #[test]
    fn colorref_is_bgr() {
        assert_eq!(Rgb::hex(0x112233).colorref(), 0x00332211);
    }

    #[test]
    fn unknown_theme_falls_back() {
        assert_eq!(by_id("nope").id, THEMES[0].id);
    }
}

#[cfg(test)]
mod dim_tests {
    use super::*;

    #[test]
    fn bar_brightness() {
        let c = Rgb(100, 100, 100);
        assert_eq!(brightness(c, 100), c);
        assert_eq!(brightness(c, 50), Rgb(50, 50, 50));
        assert!(brightness(c, 150).0 > 100);
    }

    #[test]
    fn dimmed_moves_text_towards_the_fill() {
        let t = by_id("dark");
        assert_eq!(t.dimmed(Rgb(0, 0, 0), 100).fg, t.fg);
        let d = t.dimmed(Rgb(0, 0, 0), 80);
        assert!(d.fg.0 < t.fg.0 && d.fg_dim.0 <= t.fg_dim.0);
        assert_eq!(d.bg, t.bg);
    }
}
