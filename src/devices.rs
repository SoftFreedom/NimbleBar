//! More battery devices without new code.
//!
//! `nimblebar-devices.txt` in the settings folder, read at each battery scan, one
//! entry per line (`#` starts a comment):
//!
//! ```text
//! razer   00C1  1F    Razer Viper V3 Pro   # product id, transaction id, name
//! razer   007C  auto  Razer DeathAdder V2 Pro
//! ignore  razer 0084                       # never ask this Razer device
//! hide    Xbox Wireless Controller         # leave this device off the bar
//! ```
//!
//! Battery scripts are the other way in: any program named in the
//! `[battery_scripts]` section of `nimblebar.ini` that prints lines like
//! `Name: 42` or `Name: 42 charging`. See docs/your-own-additions.md.

use crate::battery::{kind_of, Raw};

/// A Razer device: its USB product id, a name (None takes the one the
/// device gives), and the transaction id it answers to (None tries the
/// usual ones).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RazerDev {
    pub pid: u16,
    pub transaction: Option<u8>,
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub razer: Vec<RazerDev>,
    pub ignore_razer: Vec<u16>,
    /// Device names to leave off the bar (lower case; a name that starts
    /// with one counts).
    pub hide: Vec<String>,
}

pub const FILE: &str = "nimblebar-devices.txt";

/// Transaction ids Razer devices answer to, most common first (OpenRazer
/// uses these three).
pub const RAZER_TRANSACTIONS: [u8; 3] = [0x1F, 0x3F, 0xFF];

fn hex(s: &str) -> Option<u16> {
    let s = s.trim();
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u16::from_str_radix(s, 16).ok()
}

impl List {
    /// The list, and a warning for each line it couldn't read.
    pub fn parse(text: &str) -> (List, Vec<String>) {
        let mut l = List::default();
        let mut warn = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            let bad = |why: &str| format!("{FILE} line {}: {why}: {}", n + 1, raw.trim());
            match words[0].to_ascii_lowercase().as_str() {
                "razer" => {
                    let Some(pid) = words.get(1).and_then(|w| hex(w)) else {
                        warn.push(bad("expected a product id in hex, like 00C1"));
                        continue;
                    };
                    let (transaction, rest) = match words.get(2) {
                        Some(w) if w.eq_ignore_ascii_case("auto") => (None, 3),
                        Some(w) if w.len() <= 4 && hex(w).is_some_and(|t| t <= 0xFF) => (hex(w).map(|t| t as u8), 3),
                        _ => (None, 2),
                    };
                    let name = words[rest.min(words.len())..].join(" ");
                    l.razer.retain(|d| d.pid != pid);
                    l.razer.push(RazerDev { pid, transaction, name: (!name.is_empty()).then_some(name) });
                }
                "ignore" => match (words.get(1).map(|w| w.to_ascii_lowercase()), words.get(2).and_then(|w| hex(w))) {
                    (Some(p), Some(pid)) if p == "razer" => l.ignore_razer.push(pid),
                    _ => warn.push(bad("expected `ignore razer <product id>`")),
                },
                "hide" => {
                    let name = words[1..].join(" ").to_lowercase();
                    if name.is_empty() {
                        warn.push(bad("expected a device name after `hide`"));
                    } else {
                        l.hide.push(name);
                    }
                }
                _ => warn.push(bad("unknown entry; expected razer, ignore or hide")),
            }
        }
        (l, warn)
    }

    /// The entry for a Razer product id: this file's first, then the
    /// built-in table. None for an ignored one.
    pub fn razer(&self, pid: u16) -> Option<RazerDev> {
        if self.ignore_razer.contains(&pid) {
            return None;
        }
        if let Some(d) = self.razer.iter().find(|d| d.pid == pid) {
            return Some(d.clone());
        }
        Some(match crate::razer::device(pid) {
            Some(d) => RazerDev { pid, transaction: Some(d.transaction), name: Some(d.name.to_string()) },
            // Not listed anywhere: still asked, with the usual ids.
            None => RazerDev { pid, transaction: None, name: None },
        })
    }

    pub fn hidden(&self, name: &str) -> bool {
        let n = crate::battery::clean_name(name).to_lowercase();
        self.hide.iter().any(|h| n.starts_with(h.as_str()))
    }
}

/// What a battery script printed: one device per line, `Name: 42`, with
/// `%`, `charging` and `always` allowed after the number. Anything else is
/// skipped.
pub fn script_output(text: &str) -> Vec<Raw> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some((name, rest)) = line.rsplit_once(':') else { continue };
        let name = name.trim();
        let mut words = rest.split_whitespace();
        let Some(level) = words.next().map(|w| w.trim_end_matches('%')).and_then(|w| w.parse::<f64>().ok()) else {
            continue;
        };
        if name.is_empty() || !(0.0..=100.0).contains(&level) {
            continue;
        }
        let mut r = Raw {
            name: name.chars().take(64).collect(),
            level: level.round() as u8,
            kind: Some(kind_of(name)),
            ..Default::default()
        };
        for w in words {
            match w.to_ascii_lowercase().as_str() {
                "charging" => r.charging = true,
                "always" => r.always = true,
                _ => {}
            }
        }
        out.push(r);
    }
    out.truncate(16);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_list() {
        let text = "# my devices\nrazer 00C1 1F Razer Viper V3 Pro\nrazer 0x007C auto Razer DeathAdder V2 Pro  # mine\nrazer 0099\nignore razer 0084\nhide Xbox Wireless Controller\nrazer zz\nfrob 1\nignore 0084\n";
        let (l, warn) = List::parse(text);
        assert_eq!(warn.len(), 3, "{warn:?}");
        assert_eq!(
            l.razer(0x00C1),
            Some(RazerDev { pid: 0xC1, transaction: Some(0x1F), name: Some("Razer Viper V3 Pro".into()) })
        );
        assert_eq!(l.razer(0x007C).unwrap().transaction, None);
        assert_eq!(l.razer(0x007C).unwrap().name.as_deref(), Some("Razer DeathAdder V2 Pro"));
        assert_eq!(l.razer(0x0099), Some(RazerDev { pid: 0x99, transaction: None, name: None }));
        assert_eq!(l.razer(0x0084), None);
        // Not in the file: the built-in table, then any Razer device.
        let empty = List::default();
        assert_eq!(empty.razer(0x00C0).unwrap().transaction, Some(0x1F));
        assert_eq!(empty.razer(0x1234).unwrap().transaction, None);
        assert!(l.hidden("Xbox Wireless Controller Hands-Free AG Audio"));
        assert!(!l.hidden("AirPods Pro"));
    }

    #[test]
    fn scripts() {
        let out = script_output("Logitech MX Master 3: 64\nGame controller: 12% charging\nUPS: 99.6 always\nnot a reading\nBad: 140\n: 5\nweather: sunny\n");
        assert_eq!(out.len(), 3);
        assert_eq!(
            (out[0].name.as_str(), out[0].level, out[0].kind),
            ("Logitech MX Master 3", 64, Some(crate::battery::Kind::Mouse))
        );
        assert!(out[1].charging && !out[1].always);
        assert_eq!((out[2].level, out[2].always), (100, true));
        let many: String = (0..40).map(|i| format!("D{i}: 5\n")).collect();
        assert_eq!(script_output(&many).len(), 16);
    }
}
