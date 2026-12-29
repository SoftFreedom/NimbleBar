//! Earlier and named versions of the settings.
//!
//! Each save keeps the file as it was before in `settings-history\` in
//! the data folder, named by when it was replaced; the newest 30 stay. A version the
//! user names goes in `settings-versions\<name>.ini`. Choosing either in the
//! settings window loads it into the window, to apply or save like any
//! change; nothing is written until then.

/// How many earlier versions are kept.
pub const KEEP: usize = 30;

pub const HISTORY_DIR: &str = "settings-history";
pub const NAMED_DIR: &str = "settings-versions";

/// The file an autosave is kept in: `nimblebar-20261222-104205.ini`, or
/// `...-unsaved.ini` for changes the window closed without saving.
pub fn history_file(y: u16, mo: u16, d: u16, h: u16, mi: u16, s: u16) -> String {
    format!("nimblebar-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.ini")
}

pub fn unsaved_file(y: u16, mo: u16, d: u16, h: u16, mi: u16, s: u16) -> String {
    format!("nimblebar-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}-unsaved.ini")
}

/// `file`, or with `_2` to `_9` for one kept in the same second as another.
pub fn free_name(file: String, taken: impl Fn(&str) -> bool) -> String {
    let stem = file.trim_end_matches(".ini");
    std::iter::once(file.clone()).chain((2..=9).map(|n| format!("{stem}_{n}.ini"))).find(|f| !taken(f)).unwrap_or(file)
}

/// An autosave's file name in words: "Autosave, 12/22/2026 10:42 AM". `when`
/// writes a year, month, day, hour and minute the user's way. `None` for a
/// name that isn't one of ours.
pub fn history_label(file: &str, when: impl Fn([u16; 5]) -> String) -> Option<String> {
    let stem = file.strip_prefix("nimblebar-")?.strip_suffix(".ini")?;
    let stem = stem.split_once('_').filter(|(_, n)| matches!(n.as_bytes(), [b'2'..=b'9'])).map_or(stem, |(s, _)| s);
    let (stamp, unsaved) = match stem.strip_suffix("-unsaved") {
        Some(s) => (s, true),
        None => (stem, false),
    };
    let (date, time) = stamp.split_once('-')?;
    if date.len() != 8 || time.len() != 6 || !date.chars().chain(time.chars()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n = |s: &str| s.parse::<u16>().ok();
    let at = [n(&date[..4])?, n(&date[4..6])?, n(&date[6..8])?, n(&time[0..2])?, n(&time[2..4])?];
    if !(1..=12).contains(&at[1]) {
        return None;
    }
    let when = when(at);
    Some(if unsaved {
        tf!("Autosave of changes not saved, {when}", when = when)
    } else {
        tf!("Autosave, {when}", when = when)
    })
}

/// A name the user typed, made safe as a file name: letters, digits,
/// spaces, `-` and `_`, at most 40, trimmed. `None` when nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let s: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).take(40).collect();
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// Of `files` (earlier versions' names), the ones past the newest `KEEP`,
/// to delete.
pub fn to_prune(files: &[String]) -> Vec<String> {
    let mut v: Vec<&String> = files.iter().filter(|f| history_label(f, |_| String::new()).is_some()).collect();
    v.sort();
    v.reverse();
    v.into_iter().skip(KEEP).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn when([y, mo, d, h, mi]: [u16; 5]) -> String {
        format!("{y}-{mo:02}-{d:02} {h:02}:{mi:02}")
    }

    #[test]
    fn earlier_versions_are_named_by_time() {
        let f = history_file(2026, 12, 22, 10, 42, 5);
        assert_eq!(f, "nimblebar-20261222-104205.ini");
        assert_eq!(history_label(&f, when).as_deref(), Some("Autosave, 2026-12-22 10:42"));
        assert_eq!(history_label("nimblebar-20261222-000000.ini", when).as_deref(), Some("Autosave, 2026-12-22 00:00"));
        assert_eq!(history_label("nimblebar-20261222-235900.ini", when).as_deref(), Some("Autosave, 2026-12-22 23:59"));
        assert_eq!(
            history_label(&unsaved_file(2026, 12, 22, 9, 5, 0), when).as_deref(),
            Some("Autosave of changes not saved, 2026-12-22 09:05")
        );
        assert_eq!(history_label("notes.ini", when), None);
        assert_eq!(history_label("nimblebar-20261322-104205.ini", when), None);
    }

    #[test]
    fn two_in_one_second_are_both_kept() {
        for f in [history_file(2026, 12, 22, 10, 42, 5), unsaved_file(2026, 12, 22, 10, 42, 5)] {
            let mut kept: Vec<String> = Vec::new();
            for _ in 0..3 {
                kept.push(free_name(f.clone(), |n| kept.iter().any(|k| k == n)));
            }
            assert_eq!(kept[0], f);
            assert!(kept.is_sorted() && kept[1].ends_with("_2.ini") && kept[2].ends_with("_3.ini"), "{kept:?}");
            assert_eq!(history_label(&kept[2], when), history_label(&f, when));
        }
        assert_eq!(history_label("nimblebar-20261222-104205_x.ini", when), None);
    }

    #[test]
    fn names_are_made_safe() {
        assert_eq!(clean_name("  Gaming setup! ").as_deref(), Some("Gaming setup"));
        assert_eq!(clean_name("..\\..\\x").as_deref(), Some("x"));
        assert_eq!(clean_name("?*"), None);
    }

    #[test]
    fn only_the_newest_are_kept() {
        let files: Vec<String> = (0..35).map(|i| history_file(2026, 12, 1 + i / 2, (i % 2) * 10, 0, 0)).collect();
        let gone = to_prune(&files);
        assert_eq!(gone.len(), 5);
        assert!(gone.contains(&files[0]) && !gone.contains(&files[34]));
    }
}
