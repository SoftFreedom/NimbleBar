//! Choosing a smart home device by name in the settings window: which ones
//! fit the box being filled, and which match what's typed.

/// The box a device is chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// A button on the bar.
    Button,
    /// Something with brightness: the main light, a button's sliders.
    Light,
    PhoneBattery,
    PhoneHome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub entity: String,
    pub name: String,
    /// "Light", "Scene", "Room"...
    pub kind: String,
}

/// What a button can switch: these have a `toggle` in Home Assistant, or
/// are run (scripts and scenes).
const SWITCHED: [&str; 11] = [
    "light",
    "switch",
    "fan",
    "scene",
    "script",
    "input_boolean",
    "media_player",
    "cover",
    "humidifier",
    "siren",
    "remote",
];

impl Choice {
    /// From Home Assistant's list: the kind is the entity's domain, in
    /// words.
    pub fn from_ha(l: crate::ha::Listed) -> Choice {
        let kind = match l.domain() {
            "input_boolean" => "Helper".to_string(),
            "binary_sensor" => "Sensor".to_string(),
            d => {
                let d = d.replace('_', " ");
                d.chars().next().map(|c| c.to_uppercase().collect::<String>() + &d[c.len_utf8()..]).unwrap_or_default()
            }
        };
        Choice { entity: l.entity, name: l.name, kind }
    }

    /// The kind, as the list shows it. `kind` itself stays in English:
    /// what fits a button is told from it.
    pub fn kind_name(&self) -> &str {
        match self.kind.as_str() {
            "Light" => t!("Light~a lamp"),
            "Room" => t!("Room"),
            "Scene" => t!("Scene"),
            "Script" => t!("Script"),
            "Helper" => t!("Helper~a kind of thing in Home Assistant"),
            "Sensor" => t!("Sensor"),
            "Switch" => t!("Switch~a device that is switched on and off"),
            "Fan" => t!("Fan~the device"),
            "Media player" => t!("Media player"),
            "Cover" => t!("Cover~blinds, shutters, garage doors"),
            "Humidifier" => t!("Humidifier"),
            "Siren" => t!("Siren"),
            "Remote" => t!("Remote~a remote control"),
            k => k,
        }
    }

    fn domain(&self) -> &str {
        self.entity.split('.').next().unwrap_or("")
    }

    fn fits(&self, slot: Slot) -> bool {
        // A Hue bridge's own lights, rooms and scenes.
        if crate::hue::is_hue(&self.entity) {
            return match slot {
                Slot::Button => true,
                Slot::Light => self.kind != "Scene",
                _ => false,
            };
        }
        match slot {
            Slot::Button => SWITCHED.contains(&self.domain()),
            Slot::Light => self.domain() == "light",
            Slot::PhoneBattery => self.domain() == "sensor",
            Slot::PhoneHome => self.domain() == "binary_sensor",
        }
    }

    /// The button mode that suits it.
    pub fn mode(&self) -> &'static str {
        match self.domain() {
            "script" => "script",
            "scene" => "scene",
            _ if self.kind == "Scene" => "scene",
            _ => "toggle",
        }
    }

    pub fn is_light(&self) -> bool {
        self.fits(Slot::Light)
    }
}

/// The first `max` that fit `slot` and hold every word of `query`, and how
/// many do in all. For a phone's battery, sensors with "battery" in their
/// name come first.
pub fn find(all: &[Choice], query: &str, slot: Slot, max: usize) -> (Vec<Choice>, usize) {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
    let mut hits: Vec<&Choice> = all
        .iter()
        .filter(|c| c.fits(slot))
        .filter(|c| {
            let text = format!("{} {} {} {}", c.name, c.entity, c.kind, c.kind_name()).to_lowercase();
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .collect();
    if slot == Slot::PhoneBattery {
        hits.sort_by_key(|c| !c.entity.contains("battery"));
    }
    let n = hits.len();
    (hits.into_iter().take(max).cloned().collect(), n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Choice> {
        let ha =
            |entity: &str, name: &str| Choice::from_ha(crate::ha::Listed { entity: entity.into(), name: name.into() });
        vec![
            Choice { entity: "hue.group.1".into(), name: "Kitchen".into(), kind: "Room".into() },
            Choice { entity: "hue.scene.Ab".into(), name: "Relax".into(), kind: "Scene".into() },
            ha("light.living_room_lamp", "Living room lamp"),
            ha("switch.living_room_fan", "Living room fan"),
            ha("scene.living_evening", "Living room evening"),
            ha("script.goodnight", "Goodnight"),
            ha("sensor.outside", "Outside"),
            ha("sensor.phone_battery_level", "Phone battery level"),
            ha("binary_sensor.phone_home", "Phone home"),
            ha("automation.porch", "Porch at dusk"),
        ]
    }

    fn names(q: &str, slot: Slot) -> Vec<String> {
        find(&all(), q, slot, 10).0.into_iter().map(|c| c.entity).collect()
    }

    #[test]
    fn each_box_lists_what_fits_it() {
        assert_eq!(
            names("", Slot::Button),
            [
                "hue.group.1",
                "hue.scene.Ab",
                "light.living_room_lamp",
                "switch.living_room_fan",
                "scene.living_evening",
                "script.goodnight"
            ]
        );
        assert_eq!(names("", Slot::Light), ["hue.group.1", "light.living_room_lamp"]);
        assert_eq!(names("", Slot::PhoneBattery), ["sensor.phone_battery_level", "sensor.outside"]);
        assert_eq!(names("", Slot::PhoneHome), ["binary_sensor.phone_home"]);
    }

    #[test]
    fn any_part_of_a_name_finds_it() {
        assert_eq!(names("LIVING fan", Slot::Button), ["switch.living_room_fan"]);
        assert_eq!(names("scene", Slot::Button), ["hue.scene.Ab", "scene.living_evening"]);
        let (few, n) = find(&all(), "living", Slot::Button, 2);
        assert_eq!((few.len(), n), (2, 3));
    }

    #[test]
    fn the_mode_follows_the_kind() {
        let m: Vec<&str> = find(&all(), "", Slot::Button, 10).0.iter().map(Choice::mode).collect();
        assert_eq!(m, ["toggle", "scene", "toggle", "toggle", "scene", "script"]);
    }
}
