//! What Windows knows about the user's languages and region: the languages
//! it shows itself in, and how dates and weeks are written.
//!
//! Dates follow the region, as the clock does, and not the language
//! NimbleBar speaks: someone who reads English in Germany has a German
//! clock, and the calendar under it belongs to it.

use super::util::wide;
use crate::calendar;
use std::sync::OnceLock;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::*;

/// Speak the language `chosen` in the settings, or Windows' for an empty
/// one. Whether that is another than before.
pub fn speak(chosen: &str) -> bool {
    crate::lang::speak(chosen, &windows_languages())
}

/// The languages Windows shows itself in, best first.
fn windows_languages() -> Vec<String> {
    let mut buf = [0u16; 512];
    let (mut n, mut len) = (0u32, buf.len() as u32);
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, Some(PWSTR(buf.as_mut_ptr())), &mut len) }
        .is_err()
    {
        return Vec::new();
    }
    buf[..(len as usize).min(buf.len())]
        .split(|c| *c == 0)
        .filter(|w| !w.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn text(f: impl Fn(&mut [u16]) -> i32) -> Option<String> {
    let mut buf = [0u16; 128];
    let n = f(&mut buf);
    (n > 1).then(|| String::from_utf16_lossy(&buf[..(n - 1) as usize]))
}

/// How a region writes the calendar. None: the user's own, with what they
/// changed about it in Windows' settings.
pub struct Region(Option<Vec<u16>>);

impl Region {
    /// The user's. Where the year has other months than the calendar panel
    /// (Hijri, Hebrew, Persian), the names of the language in use.
    pub fn user() -> Region {
        let own = Region(None);
        if own.other_months() {
            Region::named(crate::lang::code())
        } else {
            own
        }
    }

    fn named(name: &str) -> Region {
        Region(Some(wide(name)))
    }

    fn name(&self) -> PCWSTR {
        self.0.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()))
    }

    fn info(&self, what: u32) -> Option<String> {
        text(|b| unsafe { GetLocaleInfoEx(self.name(), what, Some(b)) })
    }

    fn other_months(&self) -> bool {
        matches!(self.info(LOCALE_ICALENDARTYPE).and_then(|t| t.parse().ok()), Some(6 | 8 | 22 | 23))
    }

    /// The day the user's weeks start on, whatever names the months have.
    pub fn users_first_day() -> u32 {
        Region(None).first_day()
    }

    /// The day weeks start on, 0 for Sunday.
    fn first_day(&self) -> u32 {
        // Windows counts from Monday.
        self.info(LOCALE_IFIRSTDAYOFWEEK)
            .and_then(|d| d.parse::<u32>().ok())
            .filter(|d| *d < 7)
            .map_or(0, |d| (d + 1) % 7)
    }

    /// A column's heading: "Mo". `day` is 0 for Sunday.
    pub fn short_day(&self, day: u32) -> String {
        self.info(LOCALE_SSHORTESTDAYNAME1 + (day + 6) % 7)
            .unwrap_or_else(|| calendar::WEEKDAYS[day as usize % 7].into())
    }

    fn date(&self, (y, m, d): (i32, u32, u32), flags: ENUM_DATE_FORMATS_FLAGS, format: PCWSTR) -> Option<String> {
        let st = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: d as u16, ..Default::default() };
        text(|b| unsafe { GetDateFormatEx(self.name(), flags, Some(&st), format, Some(b), PCWSTR::null()) })
    }

    /// "December 2026".
    pub fn month(&self, y: i32, m: u32) -> String {
        self.date((y, m, 1), DATE_YEARMONTH, PCWSTR::null())
            .unwrap_or_else(|| format!("{} {y}", calendar::MONTHS[m as usize - 1]))
    }

    /// "Saturday, December 19": a day as a screen reader says it.
    pub fn day(&self, y: i32, m: u32, d: u32) -> String {
        let at = (y, m, d);
        let week = self.date(at, ENUM_DATE_FORMATS_FLAGS(0), windows::core::w!("dddd")).unwrap_or_default();
        // (Asked for by `DATE_MONTHDAY`, Windows writes the user's own region.)
        let order = self.info(LOCALE_SMONTHDAY).map(|f| wide(&f));
        let day = order
            .and_then(|f| self.date(at, ENUM_DATE_FORMATS_FLAGS(0), PCWSTR(f.as_ptr())))
            .unwrap_or_else(|| format!("{} {d}", calendar::MONTHS[m as usize - 1]));
        super::flyout::parts::joined(&week, &day)
    }
}

/// A date and time the user's way: "12/22/2026 10:42 AM".
pub fn date_time([y, mo, d, h, mi]: [u16; 5]) -> String {
    let st = SYSTEMTIME { wYear: y, wMonth: mo, wDay: d, wHour: h, wMinute: mi, ..Default::default() };
    let day = Region(None)
        .date((y as i32, mo as u32, d as u32), DATE_SHORTDATE, PCWSTR::null())
        .unwrap_or_else(|| format!("{y}-{mo:02}-{d:02}"));
    let time = text(|b| unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&st), PCWSTR::null(), Some(b)) })
        .unwrap_or_else(|| format!("{h}:{mi:02}"));
    format!("{day} {time}")
}

/// Whether `title` is the one Windows gives the window of Alt+Tab, in the
/// language Windows is shown in. Explorer takes it from this file, by these
/// numbers; the English is for a Windows where they are others.
pub fn is_alt_tab_title(title: &str) -> bool {
    static TITLES: OnceLock<Vec<String>> = OnceLock::new();
    title == "Task Switching" || TITLES.get_or_init(|| explorer_texts(&[1513, 13012])).iter().any(|t| t == title)
}

fn explorer_texts(numbers: &[u32]) -> Vec<String> {
    use windows::Win32::Foundation::FreeLibrary;
    use windows::Win32::System::LibraryLoader::{
        LoadLibraryExW, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    use windows::Win32::UI::WindowsAndMessaging::LoadStringW;
    // Only read for its texts: nothing in it runs.
    let flags = LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE | LOAD_LIBRARY_SEARCH_SYSTEM32;
    let Ok(m) = (unsafe { LoadLibraryExW(windows::core::w!("twinui.pcshell.dll"), None, flags) }) else {
        return Vec::new();
    };
    let read = |n: &u32| {
        let mut buf = [0u16; 128];
        let len = unsafe { LoadStringW(Some(m.into()), *n, PWSTR(buf.as_mut_ptr()), buf.len() as i32) };
        (len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
    };
    let texts = numbers.iter().filter_map(read).collect();
    unsafe {
        let _ = FreeLibrary(m);
    }
    texts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions() {
        let r = Region::named;
        let first = |n: &str| r(n).first_day();
        assert_eq!((first("en-US"), first("de-DE"), first("ja-JP"), first("ar-EG")), (0, 1, 0, 6));
        assert_eq!(
            (r("de-DE").month(2026, 3), r("fr-FR").month(2026, 8)),
            ("M\u{e4}rz 2026".into(), "ao\u{fb}t 2026".into())
        );
        assert_eq!(r("ja-JP").month(2026, 12), "2026\u{5e74}12\u{6708}");
        assert_eq!(r("en-US").day(2026, 12, 19), "Saturday, December 19");
        assert_eq!(r("de-DE").day(2026, 12, 19), "Samstag, 19. Dezember");
        assert_eq!(
            (r("de-DE").short_day(0), r("de-DE").short_day(1), r("en-US").short_day(6)),
            ("So".into(), "Mo".into(), "Sa".into())
        );
        assert!(r("fa-IR").other_months() && !r("de-DE").other_months());
        // The language alone is enough where the region's months don't fit.
        for l in crate::lang::LANGUAGES {
            assert!(r(l.code).month(2026, 12).contains("2026"), "{}", l.code);
        }
    }

    #[test]
    fn windows_has_a_language() {
        assert!(!windows_languages().is_empty());
    }

    /// The two texts are where Explorer's file has them on this Windows.
    #[test]
    fn alt_tab_has_a_title() {
        let t = explorer_texts(&[1512, 1513, 13012]);
        assert_eq!(t.len(), 3, "{t:?}");
        assert!(t[1] == t[2] && t[0] != t[1], "{t:?}");
        assert!(is_alt_tab_title(&t[1]) && !is_alt_tab_title(&t[0]));
    }
}
