//! The brightness and colour temperature last set with a Home Assistant
//! button's right-click sliders, so a left-click can put them back.
//! Kept in `nimblebar-lights.txt` in the data folder, one line per
//! button: `<button id>\t<brightness 0..1>\t<kelvin or ->`.

#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub key: String,
    /// 0.0..=1.0 of full brightness.
    pub brightness: Option<f64>,
    pub kelvin: Option<f64>,
}

pub fn parse(text: &str) -> Vec<Saved> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let key = f.next()?.trim();
            if key.is_empty() {
                return None;
            }
            let num = |v: Option<&str>| v.and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite());
            Some(Saved {
                key: key.to_string(),
                brightness: num(f.next()).map(|b| b.clamp(0.0, 1.0)),
                kelvin: num(f.next()),
            })
        })
        .collect()
}

pub fn format(list: &[Saved]) -> String {
    let n = |v: Option<f64>, digits: usize| v.map(|v| format!("{v:.digits$}")).unwrap_or_else(|| "-".into());
    list.iter()
        .map(|s| format!("{}\t{}\t{}\n", s.key.replace(['\t', '\n'], " "), n(s.brightness, 3), n(s.kelvin, 0)))
        .collect()
}

/// Record one slider's new value for `key`.
pub fn set(list: &mut Vec<Saved>, key: &str, brightness: Option<f64>, kelvin: Option<f64>) {
    match list.iter_mut().find(|s| s.key == key) {
        Some(s) => {
            if brightness.is_some() {
                s.brightness = brightness;
            }
            if kelvin.is_some() {
                s.kelvin = kelvin;
            }
        }
        None => list.push(Saved { key: key.to_string(), brightness, kelvin }),
    }
}

/// Service data for `light.turn_on` that puts the saved values back.
pub fn turn_on_data(s: &Saved) -> Option<serde_json::Value> {
    let mut m = serde_json::Map::new();
    if let Some(b) = s.brightness {
        m.insert("brightness".into(), ((b * 255.0).round() as u32).into());
    }
    if let Some(k) = s.kelvin {
        m.insert("color_temp_kelvin".into(), (k.round() as u32).into());
    }
    (!m.is_empty()).then_some(serde_json::Value::Object(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_update() {
        let mut l = parse("custom\t0.5\t4000\nbad\tx\t-\n\n");
        assert_eq!(l[0], Saved { key: "custom".into(), brightness: Some(0.5), kelvin: Some(4000.0) });
        assert_eq!(l[1].brightness, None);
        set(&mut l, "custom", None, Some(2700.0));
        set(&mut l, "new", Some(0.25), None);
        let again = parse(&format(&l));
        assert_eq!(again[0].kelvin, Some(2700.0));
        assert_eq!(again[0].brightness, Some(0.5));
        assert_eq!(again[2].brightness, Some(0.25));
        let d = turn_on_data(&again[0]).unwrap();
        assert_eq!(d["brightness"], 128);
        assert_eq!(d["color_temp_kelvin"], 2700);
        assert!(turn_on_data(&again[1]).is_none());
    }
}
