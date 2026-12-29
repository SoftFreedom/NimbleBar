//! Clock text: `3:33 AM` over `12/19/26`, with `AM`/`PM` and the
//! slashes in the theme's dim colour. The bar draws the time larger and the
//! `AM`/`PM` at half size, outside the centring. No seconds; one timer aligned to the
//! next minute boundary.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seg {
    pub text: String,
    pub dim: bool,
}

fn seg(text: impl Into<String>, dim: bool) -> Seg {
    Seg { text: text.into(), dim }
}

/// First line: 12-hour time without a leading zero, then a dim `AM`/`PM`
/// (its own segment, with no space before it).
pub fn time_line(hour24: u16, minute: u16) -> Vec<Seg> {
    let (h12, suffix) = match hour24 {
        0 => (12, "AM"),
        1..=11 => (hour24, "AM"),
        12 => (12, "PM"),
        _ => (hour24 - 12, "PM"),
    };
    vec![seg(format!("{h12}:{minute:02}"), false), seg(suffix, true)]
}

/// Second line: `M/D/YY`, slashes dim. Month and day without a leading zero
/// (`1/5/27`), year as two digits.
pub fn date_line(year: u16, month: u16, day: u16) -> Vec<Seg> {
    vec![
        seg(month.to_string(), false),
        seg("/", true),
        seg(day.to_string(), false),
        seg("/", true),
        seg(format!("{:02}", year % 100), false),
    ]
}

/// Windows' own short date (`12/20/2026`, `20.12.2026`, `2026-12-20`...)
/// as segments: the numbers and words plain, the separators dim.
pub fn date_from_locale(text: &str) -> Vec<Seg> {
    let mut out: Vec<Seg> = Vec::new();
    for c in text.trim().chars() {
        let dim = !c.is_alphanumeric();
        match out.last_mut() {
            Some(s) if s.dim == dim => s.text.push(c),
            _ => out.push(seg(c.to_string(), dim)),
        }
    }
    out
}

/// Windows' own short time without its AM/PM (`8:03`, `20:03`) and the
/// marker, if the user's format has one, as the bar draws them: the time
/// plain, the marker dim and on its own.
pub fn time_from_locale(time: &str, marker: Option<&str>) -> Vec<Seg> {
    let mut out = vec![seg(time.trim(), false)];
    if let Some(m) = marker.map(str::trim).filter(|m| !m.is_empty()) {
        out.push(seg(m, true));
    }
    out
}

/// `time` with every digit at its widest and two of them for the hour: what
/// a clock that must hold its size through the day is measured with.
pub fn widest_time(time: &str) -> String {
    let mut out: String = time.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
    if let Some(first) = out.find('0') {
        if !out[first..].starts_with("00") {
            out.insert(first, '0');
        }
    }
    out
}

/// A date on as many lines as it needs, each as full as `fits` allows. Lines
/// break at the separators, and the separator at a break isn't drawn. A part
/// that doesn't fit by itself has a line to itself.
pub fn wrap(date: &[Seg], fits: impl Fn(&str) -> bool) -> Vec<Vec<Seg>> {
    let mut lines: Vec<Vec<Seg>> = Vec::new();
    let text = |v: &[Seg]| v.iter().map(|s| s.text.as_str()).collect::<String>();
    let mut line: Vec<Seg> = Vec::new();
    for s in date {
        if !s.dim && !line.is_empty() {
            let mut with = line.clone();
            with.push(s.clone());
            if !fits(&text(&with)) {
                lines.push(std::mem::take(&mut line));
            }
        }
        // A separator never starts a line.
        if !(s.dim && line.is_empty()) {
            line.push(s.clone());
        }
    }
    lines.push(line);
    for l in &mut lines {
        if l.last().is_some_and(|s| s.dim) {
            l.pop();
        }
    }
    lines.retain(|l| !l.is_empty());
    lines
}

/// Whether a Windows time format (`h:mm tt`, `HH:mm`) is 12-hour: a
/// lower-case `h` outside quoted text.
pub fn is_12_hour(format: &str) -> bool {
    let mut quoted = false;
    for c in format.chars() {
        match c {
            '\'' => quoted = !quoted,
            'h' if !quoted => return true,
            _ => {}
        }
    }
    false
}

/// Milliseconds from `second:millis` to just after the next minute boundary.
/// The small slack keeps the timer from firing a hair early and redrawing the
/// old minute; if it still does, the next call returns a short wait and the
/// clock corrects itself.
pub fn ms_until_next_minute(second: u16, millis: u16) -> u32 {
    let into = second.min(59) as u32 * 1000 + millis.min(999) as u32;
    60_000 - into + 10
}

/// The height of a line of Segoe UI at font size `px`: 1.33 times its size.
fn line_height(px: i32) -> i32 {
    (px * 133 + 99) / 100
}

/// The font sizes the time and the date are drawn at so that both lines,
/// `gap` apart, fit a bar `height` pixels high: as asked, or both smaller
/// by the same share.
pub fn fit_sizes(time: i32, date: i32, gap: i32, height: i32) -> (i32, i32) {
    if line_height(time) + gap + line_height(date) <= height {
        return (time, date);
    }
    // 2 less, for the rounding up of the two lines.
    let room = (height - gap - 2).max(1) as i64;
    let sum = (time + date).max(1) as i64;
    let part = |px: i32| (px as i64 * room * 100 / (sum * 133)).max(1) as i32;
    (part(time), part(date))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_fits_a_low_bar() {
        // The default sizes on the default bar are left alone.
        assert_eq!(fit_sizes(15, 11, 1, 48), (15, 11));
        // At every height and scale the bar can have, both lines fit.
        for scale in [60, 100, 125, 150, 300] {
            for height in 60..=160 {
                for (t, d) in [(15, 11), (22, 16), (10, 8), (17, 11)] {
                    let (t, d, gap, h) =
                        (t * scale / 100, d * scale / 100, scale / 100, 48 * scale / 100 * height / 100);
                    let (ft, fd) = fit_sizes(t, d, gap, h);
                    assert!(line_height(ft) + gap + line_height(fd) <= h, "{t} and {d} in {h}: {ft} and {fd}");
                    assert!(ft <= t && fd <= d && ft >= fd);
                }
            }
        }
    }

    #[test]
    fn a_date_breaks_at_its_separators() {
        let lines = |d: &str, n: usize| {
            wrap(&date_from_locale(d), |t| t.chars().count() <= n).iter().map(|l| join(l)).collect::<Vec<_>>()
        };
        assert_eq!(lines("12/28/2026", 10), ["12/28/2026"]);
        assert_eq!(lines("12/28/2026", 7), ["12/28", "2026"]);
        assert_eq!(lines("2026-12-28", 7), ["2026-12", "28"]);
        assert_eq!(lines("2026-12-28", 6), ["2026", "12-28"]);
        assert_eq!(lines("2026. 12. 28.", 7), ["2026", "12. 28"]);
        assert_eq!(lines("28 december 2026", 6), ["28", "december", "2026"]);
        assert!(lines("", 6).is_empty());
    }

    #[test]
    fn the_widest_time() {
        assert_eq!(widest_time("9:41"), "00:00");
        assert_eq!(widest_time("12:58"), "00:00");
        assert_eq!(widest_time("오후 3:05"), "오후 00:00");
        assert_eq!(widest_time(""), "");
    }

    fn join(segs: &[Seg]) -> String {
        segs.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn twelve_hour_time() {
        assert_eq!(join(&time_line(3, 33)), "3:33AM");
        assert_eq!(join(&time_line(0, 5)), "12:05AM");
        assert_eq!(join(&time_line(12, 0)), "12:00PM");
        assert_eq!(join(&time_line(23, 59)), "11:59PM");
        let t = time_line(15, 1);
        assert_eq!(t[0], seg("3:01", false));
        assert_eq!(t[1], seg("PM", true));
    }

    #[test]
    fn short_date() {
        assert_eq!(join(&date_line(2026, 12, 19)), "12/19/26");
        assert_eq!(join(&date_line(2027, 1, 5)), "1/5/27");
        assert_eq!(join(&date_line(2100, 3, 9)), "3/9/00");
        let d = date_line(2026, 12, 19);
        assert!(d[1].dim && d[3].dim && !d[0].dim && !d[2].dim && !d[4].dim);
    }

    #[test]
    fn locale_formats() {
        assert_eq!(join(&date_from_locale("12/20/2026")), "12/20/2026");
        let d = date_from_locale("20.12.2026");
        assert_eq!(d.len(), 5);
        assert!(d[1].dim && !d[0].dim);
        assert!(date_from_locale("2026-12-20").iter().filter(|s| s.dim).count() == 2);
        assert_eq!(time_from_locale("8:03 ", Some("PM")), vec![seg("8:03", false), seg("PM", true)]);
        assert_eq!(time_from_locale("20:03", None).len(), 1);
        assert!(is_12_hour("h:mm tt") && !is_12_hour("HH:mm") && !is_12_hour("HH:mm 'h'"));
    }

    #[test]
    fn minute_alignment() {
        assert_eq!(ms_until_next_minute(0, 0), 60_010);
        assert_eq!(ms_until_next_minute(59, 999), 11);
        assert_eq!(ms_until_next_minute(30, 500), 29_510);
    }
}
