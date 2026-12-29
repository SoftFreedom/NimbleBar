//! The PC's own battery, for laptops: what the bar and
//! its hover panel say. Pure; `win` reads `GetSystemPowerStatus` when
//! Windows says the power status changed (no polling).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub percent: u8,
    pub plugged_in: bool,
    pub charging: bool,
    /// Seconds left on battery, when Windows knows.
    pub secs_left: Option<u32>,
    pub saver: bool,
}

impl Status {
    /// From `SYSTEM_POWER_STATUS`'s fields. None when the PC has no battery
    /// (a desktop: battery flag 128, or an unknown level).
    pub fn from_raw(ac_line: u8, battery_flag: u8, percent: u8, secs: u32, saver: u8) -> Option<Status> {
        if battery_flag == 128 || battery_flag == 255 || percent > 100 {
            return None;
        }
        Some(Status {
            percent,
            plugged_in: ac_line == 1,
            charging: battery_flag & 8 != 0,
            secs_left: (secs != u32::MAX && secs > 0).then_some(secs),
            saver: saver != 0,
        })
    }

    /// Segoe Fluent Icons battery glyph for the level, in tenths.
    pub fn glyph(&self) -> char {
        let tenth = (self.percent as u32 + 5) / 10;
        let code = match (self.charging || self.plugged_in, tenth) {
            (false, 10) => 0xE83F,
            (false, t) => 0xE850 + t,
            (true, 10) => 0xEA93,
            (true, t) => 0xE85A + t,
        };
        char::from_u32(code).unwrap_or(' ')
    }

    /// The hover panel's line: "64%, about 3 h 10 min left".
    pub fn text(&self) -> String {
        let mut s = format!("{}%", self.percent);
        if self.charging {
            s += t!(", charging");
        } else if self.plugged_in {
            s += t!(", plugged in");
        } else if let Some(left) = self.secs_left {
            let (h, m) = (left / 3600, left % 3600 / 60);
            s += &if h > 0 {
                tf!(", about {h} h {m} min left", h = h, m = m)
            } else {
                tf!(", about {m} min left", m = m)
            };
        }
        if self.saver {
            s += t!(", battery saver on");
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_and_saying() {
        assert_eq!(Status::from_raw(1, 128, 255, u32::MAX, 0), None);
        let s = Status::from_raw(0, 0, 64, 11_400, 0).unwrap();
        assert_eq!(s.text(), "64%, about 3 h 10 min left");
        assert_eq!(s.glyph(), '\u{E856}');
        let c = Status::from_raw(1, 8, 100, u32::MAX, 1).unwrap();
        assert_eq!(c.text(), "100%, charging, battery saver on");
        assert_eq!(c.glyph(), '\u{EA93}');
        assert_eq!(Status::from_raw(0, 0, 3, 600, 0).unwrap().text(), "3%, about 10 min left");
    }
}
