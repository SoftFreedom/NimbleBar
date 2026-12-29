//! The clock on a bar at a side of the screen: the time, AM or PM under it
//! where the user's format has one, then the date on as many lines as it
//! needs. The settings' sizes are the most it takes; each part is drawn
//! smaller when it's too wide for the bar, so nothing is ever cut off.

use super::surface::{delete_font, font, Surface};
use crate::clock::{self, Seg};
use crate::theme::Rgb;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::HFONT;

/// AM/PM's size, in hundredths of the time's.
const MARKER_PCT: i32 = 65;

/// What the sizes were worked out for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    /// The widest the time gets, so its size doesn't change with the hour.
    time: String,
    marker: String,
    date: Vec<Seg>,
    /// The time's and the date's font sizes wanted, and the width there is.
    want: (i32, i32),
    width: i32,
}

pub struct Stack {
    key: Key,
    time_font: HFONT,
    marker_font: HFONT,
    date_font: HFONT,
    time: String,
    dates: Vec<Vec<Seg>>,
    gap: i32,
    /// Each part's line height.
    heights: (i32, i32, i32),
}

pub struct Colours {
    pub time: Rgb,
    pub marker: Rgb,
    pub date: Rgb,
    pub date_dim: Rgb,
}

impl Drop for Stack {
    fn drop(&mut self) {
        for f in [self.time_font, self.marker_font, self.date_font] {
            delete_font(f);
        }
    }
}

/// The largest font up to `want` pixels that `fits`.
fn largest(want: i32, fits: impl Fn(HFONT) -> bool) -> HFONT {
    let mut px = want.max(1);
    loop {
        let f = font(px, 400, "Segoe UI");
        if px == 1 || fits(f) {
            return f;
        }
        delete_font(f);
        px -= 1;
    }
}

impl Stack {
    /// The clock's two lines (`App::clock_text`) stacked for `width` pixels,
    /// with `want` the font sizes set for the time and the date. `old` is
    /// used again while only the minute has changed.
    pub fn fit(
        old: Option<Stack>,
        (time, date): (Vec<Seg>, Vec<Seg>),
        want: (i32, i32),
        width: i32,
        gap: i32,
    ) -> Option<Stack> {
        let text = time.first().map(|g| g.text.clone()).unwrap_or_default();
        let marker = time.get(1).map(|g| g.text.clone()).unwrap_or_default();
        let key = Key { time: clock::widest_time(&text), marker, date, want, width };
        if let Some(mut s) = old.filter(|s| s.key == key) {
            s.time = text;
            return Some(s);
        }
        let s = Surface::new(1, 1)?;
        let wide = |f: HFONT, t: &str| s.text_size(f, t).0;
        let time_font = largest(want.0, |f| wide(f, &key.time) <= width);
        // Size it by the time as drawn, which may be smaller than set.
        let drawn = s.text_size(time_font, "0").1 * 100 / 133;
        let marker_font = largest(drawn.min(want.0) * MARKER_PCT / 100, |f| wide(f, &key.marker) <= width);
        let wrap = |f: HFONT| clock::wrap(&key.date, |t| wide(f, t) <= width);
        let line = |v: &[Seg]| v.iter().map(|g| g.text.as_str()).collect::<String>();
        let date_font = largest(want.1, |f| wrap(f).iter().all(|v| wide(f, &line(v)) <= width));
        let dates = wrap(date_font);
        let high = |f: HFONT| s.text_size(f, "0").1;
        let heights = (high(time_font), high(marker_font), high(date_font));
        Some(Stack { time_font, marker_font, date_font, time: text, dates, gap, heights, key })
    }

    pub fn height(&self) -> i32 {
        let marker = if self.key.marker.is_empty() { 0 } else { self.heights.1 };
        self.heights.0 + marker + self.gap + self.heights.2 * self.dates.len() as i32
    }

    /// Draw it in the middle of `rc`.
    pub fn draw(&self, s: &Surface, rc: RECT, c: &Colours) {
        let cx = (rc.left + rc.right) / 2;
        let mut y = (rc.top + rc.bottom - self.height()) / 2;
        let centred = |f: HFONT, y: i32, t: &str, c: Rgb| s.text(f, cx - s.text_size(f, t).0 / 2, y, t, c);
        centred(self.time_font, y, &self.time, c.time);
        y += self.heights.0;
        if !self.key.marker.is_empty() {
            centred(self.marker_font, y, &self.key.marker, c.marker);
            y += self.heights.1;
        }
        y += self.gap;
        for line in &self.dates {
            let w: i32 = line.iter().map(|g| s.text_size(self.date_font, &g.text).0).sum();
            let mut x = cx - w / 2;
            for g in line {
                x += s.text(self.date_font, x, y, &g.text, if g.dim { c.date_dim } else { c.date });
            }
            y += self.heights.2;
        }
    }

    /// The widest line, as drawn.
    #[cfg(test)]
    pub fn widest(&self) -> i32 {
        let s = Surface::new(1, 1).unwrap();
        let sum = |v: &Vec<Seg>| v.iter().map(|g| s.text_size(self.date_font, &g.text).0).sum::<i32>();
        let date = self.dates.iter().map(sum).max().unwrap_or(0);
        date.max(s.text_size(self.time_font, &self.time).0).max(s.text_size(self.marker_font, &self.key.marker).0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every size the bar and the clock can be set to, in formats from many
    /// regions.
    #[test]
    fn nothing_is_cut_off() {
        let times = [
            ("3:33", Some("AM")),
            ("12:58", Some("PM")),
            ("20:58", None),
            ("20.58", None),
            ("12:58", Some("a. m.")),
            ("오후 12:58", None),
            ("12:58", Some("μ.μ.")),
        ];
        let dates = [
            "12/28/2026",
            "2026-12-28",
            "28.12.2026",
            "2026. 12. 28.",
            "28-Dec-26",
            "28 december 2026",
            "Monday, 28 September 2026",
            "2026年12月28日",
        ];
        for scale in [60, 100, 150] {
            for height in [60, 100, 160] {
                for dpi in [96, 192] {
                    let p = |d: i32| d * dpi * scale / 9600;
                    let width = p(48) * height / 100 - p(4);
                    for (time, date) in [(10, 8), (15, 11), (22, 16)] {
                        for (t, m) in times {
                            for d in dates {
                                let text = (clock::time_from_locale(t, m), clock::date_from_locale(d));
                                let s = Stack::fit(None, text, (p(time), p(date)), width, p(2)).unwrap();
                                assert!(
                                    s.widest() <= width,
                                    "{t} {m:?} {d} at {scale}%, {height}%, {dpi} dpi: {} in {width}",
                                    s.widest()
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_size_holds_through_the_day() {
        let at = |old, t: &str| {
            Stack::fit(old, (clock::time_from_locale(t, None), clock::date_from_locale("28.12.2026")), (22, 11), 44, 2)
                .unwrap()
        };
        let morning = at(None, "9:59");
        let (font, height) = (morning.time_font, morning.height());
        let later = at(Some(morning), "10:00");
        assert_eq!((later.time_font, later.height(), later.time.as_str()), (font, height, "10:00"));
    }
}
