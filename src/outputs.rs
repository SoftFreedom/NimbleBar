//! The volume panel's output-device row: one icon button
//! per active output device, no dropdown. Each device's icon is guessed from
//! its name (Bluetooth or "AirPods" → wireless headphones, "Steinberg" or
//! "headphone" → wired headphones, anything else → speaker) and can be set
//! per device in the settings window, which can also hide a device.
//!
//! In `nimblebar.ini`: `[output_devices]` with `device = <kind> | <name>`
//! lines, `kind` one of `speaker`, `headphones`, `wireless`, `hidden`, and
//! `name` the device's name as Windows shows it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevIcon {
    Speaker,
    Headphones,
    Wireless,
    Hidden,
}

pub const KINDS: [DevIcon; 4] = [DevIcon::Speaker, DevIcon::Headphones, DevIcon::Wireless, DevIcon::Hidden];

impl DevIcon {
    pub fn key(self) -> &'static str {
        match self {
            DevIcon::Speaker => "speaker",
            DevIcon::Headphones => "headphones",
            DevIcon::Wireless => "wireless",
            DevIcon::Hidden => "hidden",
        }
    }

    pub fn parse(v: &str) -> Option<DevIcon> {
        KINDS.iter().copied().find(|k| k.key().eq_ignore_ascii_case(v.trim()))
    }

    /// Material Design Icons name for the button (`Hidden` draws nothing).
    pub fn mdi(self) -> &'static str {
        match self {
            DevIcon::Speaker => "speaker",
            DevIcon::Headphones => "headphones",
            DevIcon::Wireless => "headphones-bluetooth",
            DevIcon::Hidden => "eye-off",
        }
    }
}

/// The icon a device gets unless the user chose one. `headphones`: Windows
/// says it is some, whatever its name for them in the user's language.
pub fn default_icon(name: &str, bluetooth: bool, headphones: bool) -> DevIcon {
    let n = name.to_lowercase();
    if bluetooth || n.contains("airpods") || n.contains("bluetooth") || n.contains("buds") {
        DevIcon::Wireless
    } else if headphones || n.contains("steinberg") || n.contains("headphone") || n.contains("headset") {
        DevIcon::Headphones
    } else {
        DevIcon::Speaker
    }
}

/// The user's choice for `name`, else `guess` ([`default_icon`]).
pub fn icon_for(name: &str, guess: DevIcon, chosen: &[(String, DevIcon)]) -> DevIcon {
    chosen.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map(|(_, k)| *k).unwrap_or(guess)
}

/// `headphones | Speakers (Steinberg UR22C)` → (name, kind).
pub fn parse_line(v: &str) -> Option<(String, DevIcon)> {
    let (kind, name) = v.split_once('|')?;
    let kind = DevIcon::parse(kind)?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    Some((name.to_string(), kind))
}

pub fn format_line(name: &str, kind: DevIcon) -> String {
    format!("{} | {}", kind.key(), name.replace(['\n', '\r'], " "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_exist_in_the_font() {
        for k in KINDS {
            assert!(crate::mdi::glyph(k.mdi()).is_some(), "{}", k.mdi());
        }
    }

    #[test]
    fn guesses() {
        assert_eq!(default_icon("Headphones (AirPods Pro)", false, true), DevIcon::Wireless);
        assert_eq!(default_icon("Line (Steinberg UR22C)", false, false), DevIcon::Headphones);
        assert_eq!(default_icon("LG ULTRAGEAR (NVIDIA High Definition Audio)", false, false), DevIcon::Speaker);
        assert_eq!(default_icon("WH-1000XM4", true, false), DevIcon::Wireless);
        assert_eq!(default_icon("Kopfh\u{f6}rer (Realtek)", false, true), DevIcon::Headphones);
    }

    #[test]
    fn lines_and_choices() {
        let (n, k) = parse_line("hidden | Realtek Digital Output").unwrap();
        assert_eq!((n.as_str(), k), ("Realtek Digital Output", DevIcon::Hidden));
        assert!(parse_line("purple | x").is_none());
        assert!(parse_line("speaker |  ").is_none());
        let chosen = vec![("LG ULTRAGEAR".to_string(), DevIcon::Headphones)];
        assert_eq!(icon_for("lg ultragear", DevIcon::Speaker, &chosen), DevIcon::Headphones);
        assert_eq!(parse_line(&format_line("A | B", DevIcon::Wireless)), Some(("A | B".into(), DevIcon::Wireless)));
    }
}
