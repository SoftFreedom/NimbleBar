//! AirPods battery from Apple's Bluetooth LE "proximity pairing" adverts
//! (Windows itself often reports no level for them). The
//! format is the one AirPodsDesktop and OpenPods read: manufacturer data
//! for Apple (company 0x004C) starting with type 0x07, length 0x19.
//! [`parse`] follows OpenPods' decoder step by step (OpenPods is
//! Copyright (C) 2019-2022 Federico Dossena, GPL-3.0-or-later; see
//! licenses/THIRD-PARTY-NOTICES.md).
//!
//! Bytes after the company id: 0 type 0x07, 1 length, 2 prefix, 3–4 model
//! (big-endian), 5 status (bit 0x20 set: the left pod is the one
//! broadcasting, which swaps the nibbles below), 6 pod batteries (two
//! nibbles), 7 charging flags (high nibble) and case battery (low nibble),
//! 8 lid. A battery nibble is tens of percent (0–10); 15 means unknown, as
//! when the pod is in the closed case or the case isn't broadcasting.
//!
//! The case only advertises while it's open, so the last level seen is
//! kept with its time, and saved, rather than shown only while live.

use crate::battery::{Kind, Raw, CASE, PODS};

pub const APPLE: u16 = 0x004C;
pub const TYPE_PROXIMITY: u8 = 0x07;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Advert {
    pub model: u16,
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    pub charging_left: bool,
    pub charging_right: bool,
    pub charging_case: bool,
}

fn level(nibble: u8) -> Option<u8> {
    (nibble <= 10).then_some(nibble * 10)
}

/// The adverts' manufacturer data, without the company id.
pub fn parse(data: &[u8]) -> Option<Advert> {
    if data.len() < 9 || data[0] != TYPE_PROXIMITY {
        return None;
    }
    let model = u16::from_be_bytes([data[3], data[4]]);
    model_name(model)?;
    let flip = data[5] & 0x20 == 0;
    let (hi, lo) = (data[6] >> 4, data[6] & 0x0F);
    let (l, r) = if flip { (hi, lo) } else { (lo, hi) };
    let charge = data[7] >> 4;
    let (cl, cr) = if flip { (0b10, 0b01) } else { (0b01, 0b10) };
    Some(Advert {
        model,
        left: level(l),
        right: level(r),
        case: level(data[7] & 0x0F),
        charging_left: charge & cl != 0,
        charging_right: charge & cr != 0,
        charging_case: charge & 0b100 != 0,
    })
}

/// Apple's and Beats' model ids that use this advert.
pub fn model_name(model: u16) -> Option<&'static str> {
    Some(match model {
        0x0220 => "AirPods",
        0x0F20 => "AirPods (2nd generation)",
        0x1320 => "AirPods (3rd generation)",
        0x1920 => "AirPods 4",
        0x1B20 => "AirPods 4",
        0x0E20 => "AirPods Pro",
        0x1420 => "AirPods Pro 2",
        0x2420 => "AirPods Pro 2",
        0x2720 => "AirPods Pro 3",
        0x0A20 => "AirPods Max",
        0x1F20 => "AirPods Max",
        0x0320 => "Powerbeats3",
        0x0B20 => "Powerbeats Pro",
        0x0C20 => "Beats Solo Pro",
        0x1120 => "Beats Studio Buds",
        0x1020 => "Beats Flex",
        0x0520 => "BeatsX",
        0x0620 => "Beats Solo3",
        0x0920 => "Beats Studio3",
        0x1720 => "Beats Studio Pro",
        0x1220 => "Beats Fit Pro",
        0x1620 => "Beats Studio Buds+",
        _ => return None,
    })
}

/// Where the charging case's level shows (`airpods_case`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShowCase {
    /// Only in the panel that opens from the pods.
    #[default]
    Popup,
    /// Beside the pods, with an icon of its own.
    Icon,
    /// As the pods' level when it's the lowest of the three.
    Lowest,
}

impl ShowCase {
    pub const ALL: [ShowCase; 3] = [ShowCase::Popup, ShowCase::Icon, ShowCase::Lowest];

    pub fn key(self) -> &'static str {
        match self {
            ShowCase::Popup => "popup",
            ShowCase::Icon => "icon",
            ShowCase::Lowest => "lowest",
        }
    }

    pub fn parse(v: &str) -> Option<ShowCase> {
        Self::ALL.into_iter().find(|c| c.key().eq_ignore_ascii_case(v.trim()))
    }
}

/// What the bar knows: the pods' and the case's last levels, each with
/// when it was seen (unix seconds), and the model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub model: u16,
    pub pods: Option<(u8, bool, u64)>,
    pub case: Option<(u8, bool, u64)>,
    /// Each pod on its own, for the hover panel.
    pub left: Option<(u8, bool, u64)>,
    pub right: Option<(u8, bool, u64)>,
}

impl State {
    /// Take in an advert seen at `now`. The pods' level is the lower of the
    /// two (one in the case reads unknown). Returns whether anything shown
    /// changed.
    pub fn update(&mut self, a: &Advert, now: u64) -> bool {
        let before = self.clone();
        self.model = a.model;
        let pods = match (a.left, a.right) {
            (Some(l), Some(r)) => Some(l.min(r)),
            (x, None) | (None, x) => x,
        };
        if let Some(p) = pods {
            self.pods = Some((p, a.charging_left || a.charging_right, now));
        }
        if let Some(c) = a.case {
            self.case = Some((c, a.charging_case, now));
        }
        if let Some(l) = a.left {
            self.left = Some((l, a.charging_left, now));
        }
        if let Some(r) = a.right {
            self.right = Some((r, a.charging_right, now));
        }
        // Only a change of level, charging or model is news; the time alone
        // isn't worth a repaint.
        let lv = |v: Option<(u8, bool, u64)>| v.map(|p| (p.0, p.1));
        let strip = |s: &State| (s.model, lv(s.pods), lv(s.case), lv(s.left), lv(s.right));
        strip(&before) != strip(self)
    }

    /// What the bar shows of them at `now`. The pods' level goes after 30
    /// minutes unheard (they're away or in the closed case); the case's is
    /// kept, as an old one once it's over 10 minutes old.
    pub fn readings(&self, case: ShowCase, now: u64) -> Vec<Raw> {
        let old = |t: u64| now.saturating_sub(t) > 10 * 60;
        let raw = |name: String, kind, (level, charging, stale)| Raw {
            name,
            level,
            charging,
            kind: Some(kind),
            stale,
            always: false,
        };
        let mut out = Vec::new();
        if let Some((level, charging, _)) = self.pods.filter(|p| now.saturating_sub(p.2) < 30 * 60) {
            let shown = match self.case {
                Some((l, c, t)) if case == ShowCase::Lowest && l < level => (l, c, old(t)),
                _ => (level, charging, false),
            };
            out.push(raw(PODS.into(), Kind::Earbuds, shown));
        }
        if let Some((level, charging, t)) = self.case.filter(|_| case == ShowCase::Icon) {
            out.push(raw(format!("{PODS}{CASE}"), Kind::Case, (level, charging, old(t))));
        }
        out
    }

    pub fn name(&self) -> &'static str {
        model_name(self.model).unwrap_or("AirPods")
    }

    pub fn format(&self) -> String {
        let f = |v: &Option<(u8, bool, u64)>| {
            v.map(|(l, c, t)| format!("{l}\t{}\t{t}", c as u8)).unwrap_or("-\t0\t0".into())
        };
        format!(
            "model\t{:04x}\npods\t{}\ncase\t{}\nleft\t{}\nright\t{}\n",
            self.model,
            f(&self.pods),
            f(&self.case),
            f(&self.left),
            f(&self.right)
        )
    }

    pub fn parse(text: &str) -> State {
        let mut s = State::default();
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            let entry = || -> Option<(u8, bool, u64)> {
                let l = f.get(1)?.parse::<u8>().ok().filter(|l| *l <= 100)?;
                Some((l, *f.get(2)? == "1", f.get(3)?.parse().ok()?))
            };
            match f.first().copied() {
                Some("model") => s.model = f.get(1).and_then(|m| u16::from_str_radix(m, 16).ok()).unwrap_or(0),
                Some("pods") => s.pods = entry(),
                Some("case") => s.case = entry(),
                Some("left") => s.left = entry(),
                Some("right") => s.right = entry(),
                _ => {}
            }
        }
        s
    }
}

/// How long ago a level was seen, as the battery panel says it: "seen 5
/// minutes ago", "seen 2 hours ago", "seen 3 days ago".
pub fn age_text(secs: u64) -> String {
    let (n, unit) = match secs {
        s if s < 3600 => ((s / 60).max(1), "minute"),
        s if s < 86_400 => (s / 3600, "hour"),
        s => (s / 86_400, "day"),
    };
    format!("seen {n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// Which advertiser is the user's: adverts from other people's AirPods
/// nearby are ignored. The first one heard at a strong signal (-70 dBm or
/// better, about the same room) is taken, and kept unless another is heard
/// clearly closer. Bluetooth addresses of AirPods rotate, so this keys on
/// the model and signal, not the address.
#[derive(Clone, Debug, Default)]
pub struct Picker {
    pub model: Option<u16>,
    pub rssi: i16,
}

impl Picker {
    pub const NEAR: i16 = -70;

    /// Whether to take this advert.
    pub fn accept(&mut self, model: u16, rssi: i16) -> bool {
        match self.model {
            Some(m) if m == model => {
                self.rssi = rssi;
                true
            }
            Some(_) if rssi < self.rssi + 15 || rssi < Self::NEAR => false,
            _ if rssi < Self::NEAR => false,
            _ => {
                self.model = Some(model);
                self.rssi = rssi;
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advert(status: u8, pods: u8, charge_case: u8) -> Vec<u8> {
        let mut d = vec![0x07, 0x19, 0x01, 0x14, 0x20, status, pods, charge_case, 0x00];
        d.extend([0u8; 18]);
        d
    }

    #[test]
    fn parses_levels_and_swap() {
        // Right pod broadcasting (bit 0x20 clear): high nibble is left.
        let a = parse(&advert(0x00, 0x86, 0x45)).unwrap();
        assert_eq!(a.model, 0x1420);
        assert_eq!((a.left, a.right, a.case), (Some(80), Some(60), Some(50)));
        assert!(a.charging_case && !a.charging_left && !a.charging_right);
        // Left broadcasting: swapped.
        let a = parse(&advert(0x20, 0x86, 0x1F)).unwrap();
        assert_eq!((a.left, a.right, a.case), (Some(60), Some(80), None));
        assert!(a.charging_left);
        // Not a proximity advert, or an unknown model.
        assert!(parse(&[0x10, 0x05, 0, 0, 0, 0, 0, 0, 0]).is_none());
        let mut d = advert(0, 0x88, 0x0F);
        d[3] = 0x99;
        assert!(parse(&d).is_none());
    }

    #[test]
    fn state_keeps_the_case() {
        let mut s = State::default();
        assert!(s.update(&parse(&advert(0, 0x9F, 0x06)).unwrap(), 100));
        assert_eq!(s.pods, Some((90, false, 100)));
        assert_eq!(s.case, Some((60, false, 100)));
        // Case closed later: its level stays, with its old time.
        assert!(!s.update(&parse(&advert(0, 0x9F, 0x0F)).unwrap(), 200));
        assert_eq!(s.case, Some((60, false, 100)));
        assert_eq!(s.pods.unwrap().2, 200);
        let back = State::parse(&s.format());
        assert_eq!(back, s);
        assert_eq!(back.name(), "AirPods Pro 2");
    }

    #[test]
    fn the_case_shows_where_its_wanted() {
        let s = State { pods: Some((70, true, 1000)), case: Some((40, false, 1000)), ..Default::default() };
        let at = |case, now| {
            s.readings(case, now).iter().map(|r| (r.name.clone(), r.level, r.charging, r.stale)).collect::<Vec<_>>()
        };
        let pods = ("AirPods".to_string(), 70, true, false);
        assert_eq!(at(ShowCase::Popup, 1000), std::slice::from_ref(&pods));
        assert_eq!(at(ShowCase::Icon, 2000), [pods, ("AirPods case".into(), 40, false, true)]);
        assert_eq!(at(ShowCase::Lowest, 1000), [("AirPods".into(), 40, false, false)]);
        // Away: nothing, but for a case with an icon of its own.
        assert_eq!([ShowCase::Popup, ShowCase::Icon, ShowCase::Lowest].map(|c| at(c, 9000).len()), [0, 1, 0]);
        let full = State { case: Some((90, false, 1000)), ..s.clone() };
        assert_eq!(full.readings(ShowCase::Lowest, 1000)[0].level, 70);
    }

    #[test]
    fn each_pod_on_its_own() {
        let mut s = State::default();
        // 0x9F: right 90 %, left unknown (in the case).
        s.update(&parse(&advert(0, 0x9F, 0x06)).unwrap(), 100);
        assert!(s.left.is_some() || s.right.is_some());
        let one = s.left.or(s.right).unwrap();
        assert_eq!(one.0, 90);
        let back = State::parse(&s.format());
        assert_eq!((back.left, back.right), (s.left, s.right));
        // Old files without the lines still read.
        assert_eq!(State::parse("model\t1420\npods\t50\t0\t5\n").left, None);
        assert_eq!(age_text(30), "seen 1 minute ago");
        assert_eq!(age_text(7200), "seen 2 hours ago");
        assert_eq!(age_text(86_400 * 3), "seen 3 days ago");
    }

    #[test]
    fn picker_prefers_near_and_sticks() {
        let mut p = Picker::default();
        assert!(!p.accept(0x1420, -90));
        assert!(p.accept(0x1420, -60));
        assert!(!p.accept(0x0E20, -65), "someone else's, not clearly closer");
        assert!(p.accept(0x1420, -80), "ours, even when weaker");
        assert!(p.accept(0x0E20, -50), "clearly closer and near");
    }
}
