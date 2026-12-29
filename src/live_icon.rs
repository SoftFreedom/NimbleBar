//! Live icons: an icon drawn from values that change,
//! shown in place of an app button's or a tray app's own icon.
//!
//! Each kind of live icon is a small piece of code here: how its line in
//! `[live_icons]` reads, which values it needs, and how it draws them. The
//! first kind is `rings`, made for limits that start again on a clock: a
//! letter in the middle, an inner ring for a short limit and an outer ring
//! for a long one, each with how much of its time has gone shown behind it.
//! Values come from Home Assistant sensors (a percent, 0 to 100).
//!
//! In `nimblebar.ini`:
//!
//! ```ini
//! [live_icons]
//! alex = letter=A color=#2563eb elapsed=#94a3b8 inner=sensor.a_session_usage inner_elapsed=sensor.a_session_elapsed outer=sensor.a_week_usage outer_elapsed=sensor.a_week_elapsed
//! ```
//!
//! and an app button or tray app is given it by its right-click menu, which
//! writes `<app id> = live:alex` under `[app_icons]`.
//!
//! To add a kind: a variant of [`Kind`], its fields in [`LiveIcon::parse`],
//! its sensors in [`LiveIcon::entities`], and its drawing beside [`rings`].

use crate::theme::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveIcon {
    /// Its name in `[live_icons]` (lower case, as the file is read).
    pub name: String,
    pub kind: Kind,
    pub letter: String,
    pub color: Rgb,
    /// The time-gone arcs' colour; a lighter `color` when not given.
    pub elapsed: Option<Rgb>,
    /// Its own colours for used ahead of pace, the empty ring and the
    /// letter: each wins over the settings' colour for that layer.
    pub ahead: Option<Rgb>,
    pub track: Option<Rgb>,
    pub letter_color: Option<Rgb>,
    /// Its own look (`look=`): every layer's opacity, brightness and
    /// saturation, in the order of the settings' sliders (empty ring, time
    /// gone, used, ahead of pace, letter). `None`: the settings' own.
    pub look: Option<[u8; 15]>,
    pub inner: Option<String>,
    pub inner_elapsed: Option<String>,
    pub outer: Option<String>,
    pub outer_elapsed: Option<String>,
    /// `bar=1`: shown on the bar on its own, in the Live icons block,
    /// as well as wherever an app or tray icon uses it.
    pub bar: bool,
}

impl LiveIcon {
    /// `name = letter=W color=#2563eb inner=sensor.x ...`.
    pub fn parse(name: &str, line: &str) -> Result<LiveIcon, String> {
        let mut li = LiveIcon {
            name: name.trim().to_ascii_lowercase(),
            kind: Kind::Rings,
            letter: name.trim().chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default(),
            color: Rgb(0, 0, 0),
            elapsed: None,
            ahead: None,
            track: None,
            letter_color: None,
            look: None,
            inner: None,
            inner_elapsed: None,
            outer: None,
            outer_elapsed: None,
            bar: false,
        };
        let mut color = None;
        for part in line.split_whitespace() {
            let Some((k, v)) = part.split_once('=') else { return Err(format!("\"{part}\" isn't key=value")) };
            let v = v.trim().to_string();
            match k.trim().to_ascii_lowercase().as_str() {
                "kind" if v.eq_ignore_ascii_case("rings") => li.kind = Kind::Rings,
                "kind" => return Err(format!("kind={v}: the kinds are: rings")),
                "letter" => li.letter = v.chars().take(3).collect(),
                "color" | "colour" => color = Some(Rgb::parse(&v).ok_or(format!("color={v}: expected #RRGGBB"))?),
                "elapsed" | "elapsed_color" => {
                    li.elapsed = Some(Rgb::parse(&v).ok_or(format!("elapsed={v}: expected #RRGGBB"))?)
                }
                "ahead" => li.ahead = Some(Rgb::parse(&v).ok_or(format!("ahead={v}: expected #RRGGBB"))?),
                "track" => li.track = Some(Rgb::parse(&v).ok_or(format!("track={v}: expected #RRGGBB"))?),
                "letter_color" | "letter_colour" => {
                    li.letter_color = Some(Rgb::parse(&v).ok_or(format!("letter_color={v}: expected #RRGGBB"))?)
                }
                "bar" => li.bar = matches!(v.as_str(), "1" | "yes" | "true" | "on"),
                "look" => {
                    let n: Vec<u8> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    li.look = Some(n.try_into().map_err(|_| format!("look={v}: expected 15 numbers"))?);
                }
                "inner" => li.inner = Some(v),
                "inner_elapsed" => li.inner_elapsed = Some(v),
                "outer" => li.outer = Some(v),
                "outer_elapsed" => li.outer_elapsed = Some(v),
                other => return Err(format!("unknown key \"{other}\"")),
            }
        }
        li.color = color.ok_or("needs color=#RRGGBB")?;
        if li.inner.is_none() && li.outer.is_none() {
            return Err("needs inner= or outer= (a sensor)".into());
        }
        Ok(li)
    }

    /// Its line in `[live_icons]`, as `parse` reads it back (the settings
    /// window writes it).
    pub fn line(&self) -> String {
        let hex = |c: Rgb| format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2);
        let mut out = vec![
            format!("letter={}", self.letter.split_whitespace().collect::<String>()),
            format!("color={}", hex(self.color)),
        ];
        for (k, c) in [
            ("elapsed", self.elapsed),
            ("ahead", self.ahead),
            ("track", self.track),
            ("letter_color", self.letter_color),
        ] {
            if let Some(c) = c {
                out.push(format!("{k}={}", hex(c)));
            }
        }
        for (k, v) in [
            ("inner", &self.inner),
            ("inner_elapsed", &self.inner_elapsed),
            ("outer", &self.outer),
            ("outer_elapsed", &self.outer_elapsed),
        ] {
            if let Some(v) = v.as_deref().map(str::trim).filter(|v| !v.is_empty() && !v.contains(char::is_whitespace)) {
                out.push(format!("{k}={v}"));
            }
        }
        if let Some(l) = self.look {
            out.push(format!("look={}", l.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")));
        }
        if self.bar {
            out.push("bar=1".into());
        }
        if self.letter.split_whitespace().next().is_none() {
            out.remove(0);
        }
        out.join(" ")
    }

    /// A new icon for one of this PC's values (`PC_VALUES`), on the bar on
    /// its own: one ring, the value's short name in the middle.
    pub fn for_pc(name: &str, value: &PcValue, color: Rgb) -> LiveIcon {
        LiveIcon {
            name: name.to_string(),
            kind: Kind::Rings,
            letter: value.letter.to_string(),
            color,
            elapsed: None,
            ahead: None,
            track: None,
            letter_color: None,
            look: None,
            inner: None,
            inner_elapsed: None,
            outer: Some(format!("{SYSTEM_PREFIX}{}", value.key)),
            outer_elapsed: None,
            bar: true,
        }
    }

    /// Every value name it reads.
    pub fn names(&self) -> Vec<String> {
        [&self.inner, &self.inner_elapsed, &self.outer, &self.outer_elapsed].into_iter().flatten().cloned().collect()
    }

    /// The Home Assistant entities it reads (the names without `value.` or
    /// `system.`).
    pub fn entities(&self) -> Vec<String> {
        self.names().into_iter().filter(|n| !n.starts_with(VALUE_PREFIX) && !n.starts_with(SYSTEM_PREFIX)).collect()
    }

    /// Whether it reads NimbleBar's own system values.
    pub fn uses_system(&self) -> bool {
        self.names().iter().any(|n| n.starts_with(SYSTEM_PREFIX))
    }

    /// Whether it reads the `live-values` folder.
    pub fn uses_values(&self) -> bool {
        self.names().iter().any(|n| n.starts_with(VALUE_PREFIX))
    }
}

/// Values from the `live-values` folder: the prefix a live icon's
/// value names carry to be read from there instead of Home Assistant.
pub const VALUE_PREFIX: &str = "value.";

/// NimbleBar's own system values: `system.cpu`, `system.ram`,
/// `system.gpu`, `system.gpu_memory`, `system.disk` (the Windows drive),
/// each a percent.
pub const SYSTEM_PREFIX: &str = "system.";

/// One of this PC's values, as the settings window offers it.
pub struct PcValue {
    /// After `system.`.
    pub key: &'static str,
    pub label: &'static str,
    /// What its own icon shows in the middle.
    pub letter: &'static str,
}

/// What Windows gives without extra drivers: fan speeds and
/// temperatures aren't here, because Windows has no standard way to read
/// them; they need the maker's driver or a hardware monitor program.
pub const PC_VALUES: [PcValue; 5] = [
    PcValue { key: "cpu", label: "CPU", letter: "CPU" },
    PcValue { key: "ram", label: n!("Memory"), letter: "RAM" },
    PcValue { key: "gpu", label: "GPU", letter: "GPU" },
    PcValue { key: "gpu_memory", label: n!("GPU memory"), letter: "VR" },
    PcValue { key: "disk", label: n!("Disk space (the Windows drive)"), letter: "C:" },
];

/// The name an icon made for PC value `key` gets in `[live_icons]`.
pub fn pc_name(key: &str) -> String {
    format!("pc_{key}")
}

/// A values file's lines, `name = 42` (or `name: 42`), names in lower case.
/// Blank lines and lines starting with `;` or `#` are skipped.
pub fn parse_values(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(|l| l.trim().trim_start_matches('\u{feff}'))
        .filter(|l| !l.is_empty() && !l.starts_with(';') && !l.starts_with('#'))
        .filter_map(|l| l.split_once('=').or_else(|| l.split_once(':')))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .filter(|(k, _)| !k.is_empty())
        .collect()
}

/// A sensor's state as a share of 1: `"42.5"` (percent) is 0.425. Anything
/// that isn't a number (unavailable, unknown) is `None`.
pub fn share(state: &str) -> Option<f64> {
    let v: f64 = state.trim().trim_end_matches('%').trim().parse().ok()?;
    v.is_finite().then(|| (v / 100.0).clamp(0.0, 1.0))
}

/// What a `rings` icon shows, each a share of 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Values {
    pub inner: Option<f64>,
    pub inner_elapsed: Option<f64>,
    pub outer: Option<f64>,
    pub outer_elapsed: Option<f64>,
}

impl Values {
    /// Rounded to whole percents, for caching drawn icons.
    pub fn key(&self) -> [i16; 4] {
        let r = |v: Option<f64>| v.map(|v| (v * 100.0).round() as i16).unwrap_or(-1);
        [r(self.inner), r(self.inner_elapsed), r(self.outer), r(self.outer_elapsed)]
    }
}

/// The rings' geometry for an icon `size` pixels wide: (outer ring's outer
/// radius, inner ring's outer radius, thickness).
pub fn geometry(size: f64) -> (f64, f64, f64) {
    let t = (size * 0.1).max(1.6);
    let gap = (size * 0.045).max(1.0);
    let r_out = size / 2.0 - 0.25;
    (r_out, r_out - t - gap, t)
}

/// How much of the icon the letter may take, across: inside the inner ring.
pub fn letter_room(size: f64) -> f64 {
    let (_, r_in, t) = geometry(size);
    (r_in - t) * 2.0 * 0.82
}

/// How one layer of a live icon is drawn: opacity, brightness and
/// saturation in percent (settings, Live icons page).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Layer {
    pub opacity: u8,
    pub brightness: u8,
    pub saturation: u8,
    /// A colour of its own for this layer on every live icon (a red ahead
    /// of pace); `None` keeps the icon's own.
    pub colour: Option<Rgb>,
}

impl Layer {
    pub const fn new(opacity: u8, brightness: u8, saturation: u8) -> Layer {
        Layer { opacity, brightness, saturation, colour: None }
    }

    /// `c` (or the layer's own colour) with its brightness and saturation.
    pub fn colour(&self, c: Rgb) -> Rgb {
        let c = self.colour.unwrap_or(c);
        let grey = (0.299 * c.0 as f64 + 0.587 * c.1 as f64 + 0.114 * c.2 as f64).round();
        let s = self.saturation as f64 / 100.0;
        let sat = |x: u8| (grey + (x as f64 - grey) * s).round().clamp(0.0, 255.0) as u8;
        let c = Rgb(sat(c.0), sat(c.1), sat(c.2));
        let b = self.brightness as f64 / 100.0;
        let dark = crate::theme::by_id("dark").bg;
        let light = crate::theme::by_id("light").bg;
        if b <= 1.0 {
            crate::theme::blend(dark, c, b)
        } else {
            crate::theme::blend(c, light, (b - 1.0).min(1.0))
        }
    }

    fn alpha(&self) -> f64 {
        self.opacity.min(100) as f64 / 100.0
    }
}

/// Every layer's look, bottom to top: the empty ring, time gone, used, used
/// ahead of pace, the letter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Style {
    pub track: Layer,
    pub gone: Layer,
    pub used: Layer,
    pub ahead: Layer,
    pub letter: Layer,
}

impl Default for Style {
    /// The settings' defaults: a faint empty ring, used ahead of pace a
    /// little darker (never so dark it reads as the empty ring).
    fn default() -> Style {
        Style {
            track: Layer::new(12, 100, 100),
            gone: Layer::new(90, 100, 100),
            used: Layer::new(100, 100, 100),
            ahead: Layer::new(100, 92, 100),
            letter: Layer::new(100, 100, 100),
        }
    }
}

/// Draw a `rings` icon as straight-alpha `0xAARRGGBB`. `letter` is the
/// letter's coverage (0 to 255 per pixel; empty for none).
pub fn rings(size: usize, icon: &LiveIcon, v: &Values, letter: &[u8], style: &Style) -> Vec<u32> {
    let s = size as f64;
    let c = s / 2.0;
    let (r_out, r_in, t) = geometry(s);
    let el = icon.elapsed.unwrap_or_else(|| crate::theme::blend(icon.color, crate::theme::by_id("light").bg, 0.55));
    let mut out = vec![0u32; size * size];
    for py in 0..size {
        for px in 0..size {
            // Per layer, the share of the pixel's 4×4 samples it covers:
            // track, time gone, used; inner ring and outer ring together.
            let (mut track, mut gone, mut used, mut ahead) = (0u32, 0u32, 0u32, 0u32);
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = px as f64 + (sx as f64 + 0.5) / 4.0 - c;
                    let y = py as f64 + (sy as f64 + 0.5) / 4.0 - c;
                    let d = (x * x + y * y).sqrt();
                    // Clockwise from the top, 0 to 1.
                    let a = (x.atan2(-y) / std::f64::consts::TAU).rem_euclid(1.0);
                    let ring = if d <= r_out && d >= r_out - t {
                        Some((v.outer, v.outer_elapsed, icon.outer.is_some()))
                    } else if d <= r_in && d >= r_in - t {
                        Some((v.inner, v.inner_elapsed, icon.inner.is_some()))
                    } else {
                        None
                    };
                    if let Some((u, e, shown)) = ring {
                        if !shown {
                            continue;
                        }
                        if u.is_some_and(|u| a < u) {
                            // Used past the time gone: ahead of pace.
                            if e.is_some_and(|e| a >= e) {
                                ahead += 1;
                            } else {
                                used += 1;
                            }
                        } else if e.is_some_and(|e| a < e) {
                            gone += 1;
                        } else {
                            track += 1;
                        }
                    }
                }
            }
            let i = py * size + px;
            let k = letter.get(i).copied().unwrap_or(0) as f64 / 255.0;
            // Premultiplied layers, bottom to top.
            let (mut pa, mut pr, mut pg, mut pb) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            let mut over = |cov: f64, alpha: f64, col: Rgb| {
                let sa = cov * alpha;
                pr = col.0 as f64 * sa + pr * (1.0 - sa);
                pg = col.1 as f64 * sa + pg * (1.0 - sa);
                pb = col.2 as f64 * sa + pb * (1.0 - sa);
                pa = sa + pa * (1.0 - sa);
            };
            let st = style;
            // An icon's own colour for a layer wins over the settings' one.
            let own = |l: &Layer, c: Option<Rgb>| Layer { colour: c.or(l.colour), ..*l };
            over(track as f64 / 16.0, st.track.alpha(), own(&st.track, icon.track).colour(icon.color));
            over(gone as f64 / 16.0, st.gone.alpha(), own(&st.gone, icon.elapsed).colour(el));
            over(used as f64 / 16.0, st.used.alpha(), st.used.colour(icon.color));
            over(ahead as f64 / 16.0, st.ahead.alpha(), own(&st.ahead, icon.ahead).colour(icon.color));
            over(k, st.letter.alpha(), own(&st.letter, icon.letter_color).colour(icon.color));
            if pa <= 0.0 {
                continue;
            }
            let un = |v: f64| (v / pa).round().clamp(0.0, 255.0) as u32;
            out[i] = ((pa * 255.0).round() as u32) << 24 | un(pr) << 16 | un(pg) << 8 | un(pb);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alex() -> LiveIcon {
        LiveIcon::parse("Alex", "letter=A color=#2563eb elapsed=#94a3b8 inner=sensor.s inner_elapsed=sensor.se outer=sensor.w outer_elapsed=sensor.we").unwrap()
    }

    #[test]
    fn a_line_reads_and_names_its_sensors() {
        let w = alex();
        assert_eq!((w.name.as_str(), w.letter.as_str(), w.color), ("alex", "A", Rgb(0x25, 0x63, 0xEB)));
        assert_eq!(w.entities(), ["sensor.s", "sensor.se", "sensor.w", "sensor.we"]);
        // The letter defaults to the name's first.
        assert_eq!(LiveIcon::parse("sam", "color=#9333ea outer=sensor.x").unwrap().letter, "S");
        assert!(LiveIcon::parse("x", "inner=sensor.x").is_err());
        assert!(LiveIcon::parse("x", "color=#000000").is_err());
        assert!(LiveIcon::parse("x", "color=#000000 inner=s nonsense").is_err());
        assert!(LiveIcon::parse("x", "color=#000000 inner=s kind=bars").is_err());
    }

    #[test]
    fn a_line_writes_back_as_it_reads() {
        let mut w = alex();
        w.ahead = Some(Rgb(0xE0, 0x30, 0x30));
        w.look = Some([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
        w.bar = true;
        let back = LiveIcon::parse("alex", &w.line()).unwrap();
        assert_eq!(back, w);
        let pc = LiveIcon::for_pc(&pc_name("cpu"), &PC_VALUES[0], Rgb(1, 2, 3));
        assert_eq!(LiveIcon::parse(&pc.name, &pc.line()).unwrap(), pc);
        assert!(pc.uses_system() && pc.entities().is_empty());
    }

    #[test]
    fn values_files_read() {
        let v = parse_values("; written by my script\nCPU = 42\ngpu: 63.5 %\n\nbroken\n= 3\n");
        assert_eq!(v, [("cpu".to_string(), "42".to_string()), ("gpu".to_string(), "63.5 %".to_string())]);
        assert_eq!(share(&v[1].1), Some(0.635));
    }

    #[test]
    fn sensor_states_as_shares() {
        assert_eq!(share("42.5"), Some(0.425));
        assert_eq!(share("130"), Some(1.0));
        assert_eq!(share("37 %"), Some(0.37));
        assert_eq!(share("unavailable"), None);
    }

    #[test]
    fn used_fills_clockwise_from_the_top() {
        let size = 64;
        let v = Values { inner: Some(0.25), inner_elapsed: Some(0.5), outer: Some(0.75), outer_elapsed: None };
        let px = rings(size, &alex(), &v, &[], &Style::default());
        let (r_out, r_in, t) = geometry(size as f64);
        let at = |r: f64, turn: f64| {
            let a = turn * std::f64::consts::TAU;
            let x = (32.0 + r * a.sin()) as usize;
            let y = (32.0 - r * a.cos()) as usize;
            px[y * size + x]
        };
        let colour = |p: u32| (p >> 16 & 0xFF, p >> 8 & 0xFF, p & 0xFF, p >> 24);
        // Outer ring: used at a quarter turn, track past three quarters.
        assert_eq!(colour(at(r_out - t / 2.0, 0.2)), (0x25, 0x63, 0xEB, 255));
        assert!(colour(at(r_out - t / 2.0, 0.9)).3 < 60);
        // Inner ring: used to a quarter, time gone to a half.
        assert_eq!(colour(at(r_in - t / 2.0, 0.1)), (0x25, 0x63, 0xEB, 255));
        assert_eq!(colour(at(r_in - t / 2.0, 0.4)).0, 0x94);
        // The middle is empty without a letter.
        assert_eq!(px[32 * size + 32], 0);
    }

    #[test]
    fn used_past_the_time_gone_is_darker() {
        let size = 64;
        let icon = alex();
        let v = Values { inner: None, inner_elapsed: None, outer: Some(0.75), outer_elapsed: Some(0.25) };
        let px = rings(size, &icon, &v, &[], &Style::default());
        let (r_out, _, t) = geometry(size as f64);
        let at = |turn: f64| {
            let a = turn * std::f64::consts::TAU;
            let r = r_out - t / 2.0;
            px[(32.0 - r * a.cos()) as usize * size + (32.0 + r * a.sin()) as usize]
        };
        let blue = |p: u32| p & 0xFF;
        // Before the time-gone mark: the colour; past it, darker.
        assert_eq!(blue(at(0.15)), 0xEB);
        assert!(blue(at(0.5)) < 0xEB && blue(at(0.5)) > 0xC8, "{:x}", at(0.5));
        // Saturation 0 is grey; brightness 100 and saturation 100 leave it.
        let c = Rgb(0x25, 0x63, 0xEB);
        assert_eq!(Layer::new(100, 100, 100).colour(c), c);
        let g = Layer::new(100, 100, 0).colour(c);
        assert!(g.0 == g.1 && g.1 == g.2);
        let red = Rgb(0xE0, 0x30, 0x30);
        assert_eq!(Layer { colour: Some(red), ..Layer::new(100, 100, 100) }.colour(c), red);
    }

    #[test]
    fn values_key_rounds_to_percents() {
        let v = Values { inner: Some(0.4249), inner_elapsed: None, outer: Some(1.0), outer_elapsed: Some(0.0) };
        assert_eq!(v.key(), [42, -1, 100, 0]);
    }
}
