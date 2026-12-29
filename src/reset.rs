//! "Reset appearance to defaults": a way back when a look setting has left
//! the bar unusable. Puts every look setting
//! back to its default and leaves the rest alone: pins, Home Assistant, tray
//! placement, toggles. Custom tray icon pictures stay; their dimming goes.
//!
//! These are the pure text transforms; `win::reset` backs the files up and
//! writes them. There is no reset by holding a key at startup: nobody
//! should lose settings by accident.

use crate::config::RANGES;

/// `[general]` keys that are appearance, beside every slider in
/// [`RANGES`].
pub const LOOK_KEYS: [&str; 4] = ["bar_color", "bar_color_light", "theme", "follow_windows"];

pub fn is_look_key(k: &str) -> bool {
    let k = k.trim().to_ascii_lowercase();
    LOOK_KEYS.contains(&k.as_str()) || RANGES.iter().any(|r| r.key == k)
}

/// `nimblebar.ini` without its look keys, so each takes its default. Every
/// other line, comments included, stays as it was.
pub fn reset_ini(text: &str) -> String {
    let mut out = String::new();
    let mut general = false;
    for line in text.lines() {
        let t = line.trim().trim_start_matches('\u{feff}');
        if t.starts_with('[') && t.ends_with(']') {
            general = t[1..t.len() - 1].trim().eq_ignore_ascii_case("general");
        } else if general && !t.starts_with(';') && !t.starts_with('#') {
            if let Some((k, _)) = t.split_once('=') {
                if is_look_key(k) {
                    continue;
                }
            }
        }
        out += line;
        out.push('\n');
    }
    out
}

/// `nimblebar-tray.txt` with every icon's dimming back to "as all tray
/// icons". Places, groups and custom pictures stay.
pub fn reset_tray(text: &str) -> String {
    let mut l = crate::tray_layout::Layout::parse(text);
    for i in &mut l.icons {
        i.dim = 0;
    }
    l.format()
}

/// A backup name for `file`: `nimblebar.ini.bak-20261220-0412`.
pub fn backup_name(file: &str, y: u16, mo: u16, d: u16, h: u16, mi: u16, s: u16) -> String {
    format!("{file}.bak-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_loses_only_look_keys() {
        let ini = "; mine\n[general]\nbar_color = #102030\ntheme = light\nfollow_windows = 0\nmain_icon_size = 140\nBar_Height = 160\nprevious = 1\npreviews = 0\n; theme = kept comment\n[ha]\nurl = ws://homeassistant.local:8123/api/websocket\ntheme = not general\n[pins]\npin = notepad.exe\n";
        let out = reset_ini(ini);
        for gone in ["bar_color", "theme = light", "follow_windows", "main_icon_size", "Bar_Height"] {
            assert!(!out.contains(gone), "{gone} should be gone:\n{out}");
        }
        for kept in [
            "; mine",
            "previews = 0",
            "previous = 1",
            "; theme = kept comment",
            "url = ws://",
            "theme = not general",
            "pin = notepad.exe",
        ] {
            assert!(out.contains(kept), "{kept} should stay:\n{out}");
        }
        let cfg = crate::config::load(&out, std::path::Path::new("."));
        assert_eq!(cfg.sliders, crate::config::Sliders::default());
        assert!(cfg.bar_color.is_none());
    }

    #[test]
    fn tray_keeps_places_and_pictures() {
        let text = "icon\toverflow\t-\t5\tdiscord.exe|1\tDiscord\nicon\tbar\t-\t5\tsteam.exe|2\tSteam\nlook\tdiscord.exe|1\t40\tC:\\icons\\d.png\nlook\tsteam.exe|2\t255\t-\n";
        let l = crate::tray_layout::Layout::parse(&reset_tray(text));
        let d = l.get("discord.exe|1").unwrap();
        assert_eq!(
            (d.dim, d.custom.as_deref(), d.place),
            (0, Some("C:\\icons\\d.png"), crate::tray_layout::Place::Overflow)
        );
        assert_eq!(l.get("steam.exe|2").unwrap().dim, 0);
    }

    #[test]
    fn backup_names_sort_by_time() {
        assert_eq!(backup_name("nimblebar.ini", 2026, 12, 20, 4, 5, 9), "nimblebar.ini.bak-20261220-040509");
    }
}
