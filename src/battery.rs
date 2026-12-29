//! Battery levels of wireless devices, shown on the bar when low (below
//! `battery_threshold`, 50 % unless changed). This part is
//! the pure logic; `win::battery` reads what Windows reports.

use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mouse,
    Headphones,
    Keyboard,
    Other,
    /// AirPods' pods, and their case.
    Earbuds,
    Case,
    /// The phone, read through Home Assistant.
    Phone,
}

/// Drawn beside the device icon while it charges.
pub const CHARGING_MDI: &str = "lightning-bolt";

impl Kind {
    /// Material Design Icons name for the bar.
    pub fn mdi(self) -> &'static str {
        match self {
            Kind::Mouse => "mouse",
            Kind::Headphones => "headphones",
            Kind::Keyboard => "keyboard",
            Kind::Other => "bluetooth",
            Kind::Earbuds => "earbuds",
            Kind::Case => "headphones-box",
            Kind::Phone => "cellphone",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub name: String,
    pub level: u8,
    pub kind: Kind,
    pub charging: bool,
    /// The level is an old one (an AirPods case seen open a while ago, a
    /// phone that's out).
    pub stale: bool,
    /// Shown whatever its level: a script said so.
    pub always: bool,
    /// The user's own "show below" for it; without one, the default's.
    pub below: Option<u8>,
}

/// One level as read: a device node's name, its percent, and whether it
/// says it's charging (only Razer's report says).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Raw {
    pub name: String,
    pub level: u8,
    pub charging: bool,
    /// Set by readers that know the kind; else it's guessed from the name.
    pub kind: Option<Kind>,
    pub stale: bool,
    pub always: bool,
}

/// A device's name as shown. The names NimbleBar gives stay in English in
/// the settings, whatever language it speaks.
fn shown(name: &str) -> Cow<'_, str> {
    match name.strip_suffix(CASE) {
        _ if name == PHONE => t!("Phone").into(),
        Some(pods) => tf!("{name} case~the charging case of earbuds", name = pods).into(),
        None => name.into(),
    }
}

/// The phone, whose level comes from the smart home.
pub const PHONE: &str = "Phone";
/// AirPods, whichever model: what the user chose for them holds for a new pair.
pub const PODS: &str = "AirPods";
/// Ends the name of an earbuds' charging case.
pub const CASE: &str = " case";

/// "AirPods Pro Hands-Free AG Audio" and "AirPods Pro Avrcp Transport" →
/// "AirPods Pro": Windows lists one device node per Bluetooth profile.
pub fn clean_name(name: &str) -> String {
    let mut n = name.trim().to_string();
    loop {
        let lower = n.to_lowercase();
        let cut = [
            " hands-free ag audio",
            " hands-free ag",
            " hands-free",
            " avrcp transport",
            " stereo",
            " le",
            " ag audio",
        ]
        .iter()
        .find(|s| lower.ends_with(*s) && n.len() > s.len());
        match cut {
            Some(s) => n.truncate(n.len() - s.len()),
            None => break,
        }
    }
    n.trim().to_string()
}

pub fn kind_of(name: &str) -> Kind {
    let n = name.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| n.contains(w));
    // Headphones first: "Razer BlackShark" is a headset, not a mouse.
    if any(&[
        "airpods",
        "buds",
        "headphone",
        "headset",
        "earbuds",
        "wh-",
        "wf-",
        "beats",
        "bose",
        "jabra",
        "blackshark",
        "kraken",
        "barracuda",
        "hammerhead",
    ]) {
        Kind::Headphones
    } else if any(&[
        "mouse",
        "basilisk",
        "viper",
        "deathadder",
        "naga",
        "orochi",
        "cobra",
        "mx master",
        "mx anywhere",
        "g pro",
        "g502",
        "g305",
    ]) {
        Kind::Mouse
    } else if any(&["keyboard", "keys", "blackwidow", "huntsman", "deathstalker", "ornata"]) {
        Kind::Keyboard
    } else if n.contains("phone") {
        // After headphones, which have the word in them too.
        Kind::Phone
    } else {
        Kind::Other
    }
}

/// One reading per device (the lowest, if its profiles disagree), named
/// cleanly, in name order.
pub fn merge(raw: &[Raw]) -> Vec<Reading> {
    let mut out: Vec<Reading> = Vec::new();
    for Raw { name, level, charging, kind, stale, always } in raw {
        let name = clean_name(name);
        if name.is_empty() || *level > 100 {
            continue;
        }
        match out.iter_mut().find(|r| r.name.eq_ignore_ascii_case(&name)) {
            Some(r) => {
                r.level = r.level.min(*level);
                r.charging |= *charging;
            }
            None => out.push(Reading {
                kind: kind.unwrap_or_else(|| kind_of(&name)),
                name,
                level: *level,
                charging: *charging,
                stale: *stale,
                always: *always,
                below: None,
            }),
        }
    }
    out.sort_by_key(|r| r.name.to_lowercase());
    out
}

/// The companion app's charging sensor beside its level sensor:
/// `sensor.x_battery_level` → `sensor.x_battery_state`.
pub fn phone_state_entity(level_entity: &str) -> Option<String> {
    level_entity.strip_suffix("_battery_level").map(|p| format!("{p}_battery_state"))
}

/// The phone's level from Home Assistant, kept while it isn't reporting. The
/// companion app sends every 1 % change, but only on the home network, so
/// once the phone is out (`home` off), or Home Assistant is, the last level
/// stays and counts as old.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Phone {
    level: Option<u8>,
    charging: bool,
    stale: bool,
}

impl Phone {
    /// Take in the three entities' current states (`None` = not known).
    pub fn update(&mut self, connected: bool, level: Option<&str>, state: Option<&str>, home: Option<&str>) {
        let now = level
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|n| (0.0..=100.0).contains(n))
            .map(|n| n.round() as u8);
        if now.is_some() {
            self.level = now;
        }
        self.stale = !connected || now.is_none() || home == Some("off");
        self.charging = !self.stale && state == Some("charging");
    }

    pub fn raw(&self) -> Option<Raw> {
        let level = self.level?;
        Some(Raw {
            name: PHONE.into(),
            level,
            charging: self.charging,
            kind: Some(Kind::Phone),
            stale: self.stale,
            always: false,
        })
    }
}

/// The user's own say on devices (`[batteries]`): left off the bar, called
/// something else, or shown below a percent of their own. By the name the device gives, case ignored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Own {
    pub hide: Vec<String>,
    /// (its name, the user's name for it)
    pub names: Vec<(String, String)>,
    /// (its name, the percent it shows below; 0 = always)
    pub below: Vec<(String, u8)>,
}

impl Own {
    pub fn hidden(&self, name: &str) -> bool {
        self.hide.iter().any(|h| h.eq_ignore_ascii_case(name))
    }

    pub fn name_of<'a>(&'a self, name: &'a str) -> Cow<'a, str> {
        self.names
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map_or_else(|| shown(name), |(_, own)| own.as_str().into())
    }

    pub fn set_hidden(&mut self, name: &str, hide: bool) {
        self.hide.retain(|h| !h.eq_ignore_ascii_case(name));
        if hide {
            self.hide.push(name.to_string());
        }
    }

    /// Call `name` `own`; empty, or its own name, goes back to that.
    pub fn rename(&mut self, name: &str, own: &str) {
        self.names.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        let own = own.replace(['|', '\r', '\n'], " ").trim().chars().take(60).collect::<String>();
        if !own.is_empty() && own != name && own != shown(name) {
            self.names.push((name.to_string(), own));
        }
    }

    pub fn below(&self, name: &str) -> Option<u8> {
        self.below.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|b| b.1)
    }

    /// `None` goes back to the default.
    pub fn set_below(&mut self, name: &str, below: Option<u8>) {
        self.below.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        self.below.extend(below.map(|b| (name.to_string(), b.min(100))));
    }

    /// The readings the bar uses: without the hidden ones, renamed.
    pub fn apply(&self, readings: &[Reading]) -> Vec<Reading> {
        readings
            .iter()
            .filter(|r| !self.hidden(&r.name))
            .map(|r| Reading { name: self.name_of(&r.name).into_owned(), below: self.below(&r.name), ..r.clone() })
            .collect()
    }
}

/// The readings to show: those below their own percent or, without one,
/// `threshold`. 0 is always.
pub fn low(readings: &[Reading], threshold: u8) -> Vec<Reading> {
    let shows = |r: &Reading| match r.below.unwrap_or(threshold) {
        0 => true,
        t => r.level < t || r.always,
    };
    readings.iter().filter(|r| shows(r)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_can_be_hidden_and_renamed() {
        let raw = |n: &str| Raw { name: n.into(), level: 20, ..Default::default() };
        let all = merge(&[raw("Razer Viper"), raw("Game controller")]);
        let mut own = Own::default();
        own.set_hidden("GAME controller", true);
        own.rename("Razer Viper", " My | mouse ");
        let shown = own.apply(&all);
        assert_eq!(shown.len(), 1);
        // The icon still comes from what the device is.
        assert_eq!((shown[0].name.as_str(), shown[0].kind), ("My   mouse", Kind::Mouse));
        own.set_hidden("Game controller", false);
        own.rename("razer viper", "");
        assert_eq!(own, Own::default());
        assert_eq!(own.apply(&all), all);
    }

    #[test]
    fn names_merge_and_filter() {
        let raw: Vec<Raw> = [
            ("AirPods Pro Hands-Free AG Audio", 40, false),
            ("AirPods Pro Avrcp Transport", 45, false),
            ("Razer Basilisk V3 Pro", 70, true),
            ("Bogus", 200, false),
        ]
        .iter()
        .map(|&(n, l, c)| Raw { name: n.into(), level: l, charging: c, ..Default::default() })
        .collect();
        let m = merge(&raw);
        assert_eq!(m.len(), 2);
        assert_eq!(
            m[0],
            Reading {
                name: "AirPods Pro".into(),
                level: 40,
                kind: Kind::Headphones,
                charging: false,
                stale: false,
                always: false,
                below: None
            }
        );
        assert_eq!(m[1].kind, Kind::Mouse);
        assert!(m[1].charging);
        assert_eq!(low(&m, 50).len(), 1);
        assert_eq!(low(&m, 0).len(), 2);
        // One device's own percent, 0 for always, goes before the default.
        let mut own = Own::default();
        own.set_below("razer basilisk v3 pro", Some(0));
        own.set_below("AirPods Pro", Some(30));
        assert_eq!(low(&own.apply(&m), 50).iter().map(|r| r.level).collect::<Vec<_>>(), [70]);
        own.set_below("AirPods Pro", None);
        assert_eq!(low(&own.apply(&m), 50).len(), 2);
    }

    #[test]
    fn a_phone_from_a_script_has_the_phone_icon() {
        assert_eq!(
            (kind_of("Phone"), kind_of("My iPhone"), kind_of("Headphones")),
            (Kind::Phone, Kind::Phone, Kind::Headphones)
        );
    }

    #[test]
    fn phone_from_home_assistant() {
        assert_eq!(
            phone_state_entity("sensor.my_phone_battery_level").as_deref(),
            Some("sensor.my_phone_battery_state")
        );
        assert_eq!(phone_state_entity("sensor.other"), None);
        let mut p = Phone::default();
        // Nothing known yet: nothing shown.
        p.update(false, None, None, None);
        assert_eq!(p.raw(), None);
        p.update(true, Some("92"), Some("charging"), Some("on"));
        let r = p.raw().unwrap();
        assert_eq!((r.level, r.charging, r.stale, r.kind), (92, true, false, Some(Kind::Phone)));
        // Out: the last level stays, as an old one, without the bolt.
        p.update(true, Some("92"), Some("charging"), Some("off"));
        let r = p.raw().unwrap();
        assert_eq!((r.level, r.charging, r.stale), (92, false, true));
        // The sensor or the connection going away keeps it too.
        p.update(true, Some("unavailable"), Some("unavailable"), None);
        assert_eq!(p.raw().map(|r| (r.level, r.stale)), Some((92, true)));
        p.update(false, Some("91.0"), None, Some("on"));
        assert_eq!(p.raw().map(|r| (r.level, r.stale)), Some((91, true)));
        // No at-home sensor set up: never old while the level is known.
        p.update(true, Some("90"), None, None);
        assert_eq!(p.raw().map(|r| (r.level, r.stale)), Some((90, false)));
        assert!(low(&merge(&[p.raw().unwrap()]), 50).is_empty());
    }

    #[test]
    fn icons_exist_in_the_font() {
        for k in [Kind::Mouse, Kind::Headphones, Kind::Keyboard, Kind::Other, Kind::Earbuds, Kind::Case, Kind::Phone] {
            assert!(crate::mdi::glyph(k.mdi()).is_some(), "{}", k.mdi());
        }
        assert!(crate::mdi::glyph(CHARGING_MDI).is_some());
    }
}
