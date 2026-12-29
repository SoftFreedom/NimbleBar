//! Per-app dimming of the main bar's app icons: one setting dims them all,
//! and each app can have its own.
//!
//! Kept in `nimblebar-app-dims.txt` in the settings folder, one `key<TAB>dim` per
//! line, where the key names the app (its AppUserModelID or its exe path,
//! lower case). A dim of 0 isn't stored: that app follows the setting for
//! all app icons. [`crate::tray_layout::NEVER_DIM`] keeps one bright when the
//! rest are dimmed, as on the Tray page.

use crate::tray_layout::{MAX_DIM, NEVER_DIM};
use std::collections::BTreeMap;

pub const FILE: &str = "nimblebar-app-dims.txt";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dims(BTreeMap<String, u8>);

fn clamp(d: u8) -> u8 {
    if d == NEVER_DIM {
        d
    } else {
        d.min(MAX_DIM)
    }
}

impl Dims {
    pub fn parse(text: &str) -> Dims {
        let mut m = BTreeMap::new();
        for line in text.lines() {
            if let Some((k, d)) = line.split_once('\t') {
                let k = k.trim().to_lowercase();
                if let Ok(d) = d.trim().parse::<u8>() {
                    if !k.is_empty() && d > 0 {
                        m.insert(k, clamp(d));
                    }
                }
            }
        }
        Dims(m)
    }

    pub fn format(&self) -> String {
        self.0.iter().map(|(k, d)| format!("{}\t{d}\n", k.replace(['\t', '\n', '\r'], " "))).collect()
    }

    /// This app's own setting: 0 follows the one for all app icons.
    pub fn get(&self, key: &str) -> u8 {
        self.0.get(&key.to_lowercase()).copied().unwrap_or(0)
    }

    pub fn set(&mut self, key: &str, dim: u8) {
        let key = key.to_lowercase();
        if dim == 0 || key.is_empty() {
            self.0.remove(&key);
        } else {
            self.0.insert(key, clamp(dim));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_clamps() {
        let mut d = Dims::default();
        d.set("C:\\Program Files\\Discord\\Discord.exe", 30);
        d.set("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", NEVER_DIM);
        d.set("loud.exe", 200);
        let back = Dims::parse(&d.format());
        assert_eq!(back, d);
        assert_eq!(back.get("c:\\program files\\discord\\discord.exe"), 30);
        assert_eq!(back.get("loud.exe"), MAX_DIM);
        assert_eq!(back.get("microsoft.windowsterminal_8wekyb3d8bbwe!app"), NEVER_DIM);
        assert_eq!(back.get("other.exe"), 0);
        d.set("loud.exe", 0);
        assert_eq!(d.get("loud.exe"), 0);
        assert!(!d.format().contains("loud"));
        assert!(Dims::parse("junk\nno tab here\n\t5\nx\tnope\n").is_empty());
    }
}
