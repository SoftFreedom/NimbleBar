//! Home Assistant websocket messages: building the
//! ones NimbleBar sends and reading the ones it receives. No I/O here; the
//! connection lives in [`crate::ha_client`].

use crate::lang::Said;
use serde_json::{json, Map, Value};

pub fn auth(token: &str) -> String {
    json!({ "type": "auth", "access_token": token }).to_string()
}

pub fn subscribe_entities(id: u32, entities: &[String]) -> String {
    json!({ "id": id, "type": "subscribe_entities", "entity_ids": entities }).to_string()
}

pub fn get_states(id: u32) -> String {
    json!({ "id": id, "type": "get_states" }).to_string()
}

/// Something Home Assistant has, for the settings window to list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub entity: String,
    /// Its name in Home Assistant, or the entity if it has none.
    pub name: String,
}

impl Listed {
    /// `light` of `light.desk`.
    pub fn domain(&self) -> &str {
        self.entity.split('.').next().unwrap_or("")
    }
}

/// The reply to [`get_states`] `id`: everything Home Assistant has, by kind
/// and then name. `None` for any other message.
pub fn parse_list(text: &str, id: u32) -> Option<Result<Vec<Listed>, Said>> {
    let v: Value = serde_json::from_str(text).ok()?;
    if v.get("type").and_then(Value::as_str) != Some("result") || v.get("id").and_then(Value::as_u64) != Some(id as u64)
    {
        return None;
    }
    let ok = v.get("success").and_then(Value::as_bool) == Some(true);
    let Some(all) = v.get("result").and_then(Value::as_array).filter(|_| ok) else {
        return Some(Err(said!("Home Assistant didn't give its list")));
    };
    let mut out: Vec<Listed> = all
        .iter()
        .filter_map(|s| {
            let entity = s.get("entity_id")?.as_str()?.to_string();
            let name = s
                .get("attributes")
                .and_then(|a| a.get("friendly_name"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|n| !n.is_empty());
            let name = name.unwrap_or(&entity).to_string();
            Some(Listed { entity, name })
        })
        .collect();
    out.sort_by_cached_key(|l| (l.domain().to_string(), l.name.to_lowercase(), l.entity.clone()));
    Some(Ok(out))
}

/// `call_service` in the entity's own domain (`light.desk` → `light`).
pub fn call_service(id: u32, entity: &str, service: &str) -> String {
    let domain = entity.split('.').next().unwrap_or(entity);
    json!({
        "id": id,
        "type": "call_service",
        "domain": domain,
        "service": service,
        "target": { "entity_id": entity },
    })
    .to_string()
}

/// `call_service` with service data, e.g. `light.turn_on` with
/// `{"brightness": 128}`.
pub fn call_service_data(id: u32, entity: &str, service: &str, data: Value) -> String {
    let domain = entity.split('.').next().unwrap_or(entity);
    json!({
        "id": id,
        "type": "call_service",
        "domain": domain,
        "service": service,
        "service_data": data,
        "target": { "entity_id": entity },
    })
    .to_string()
}

/// One entity's part of a `subscribe_entities` event.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub entity: String,
    /// The whole state was sent (first event after subscribing): replace
    /// rather than merge.
    pub full: bool,
    /// HA removed the entity.
    pub removed: bool,
    /// New state string, if it changed.
    pub state: Option<String>,
    /// Attributes added or changed.
    pub attrs: Map<String, Value>,
    /// Attribute names removed.
    pub attrs_removed: Vec<String>,
}

impl Change {
    fn new(entity: &str) -> Change {
        Change {
            entity: entity.to_string(),
            full: false,
            removed: false,
            state: None,
            attrs: Map::new(),
            attrs_removed: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    AuthRequired,
    AuthOk,
    AuthInvalid(String),
    States { id: u32, changes: Vec<Change> },
    Result { id: u32, success: bool },
    Other,
}

pub fn parse(text: &str) -> Incoming {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Incoming::Other;
    };
    let id = v.get("id").and_then(Value::as_u64).unwrap_or(0) as u32;
    match v.get("type").and_then(Value::as_str) {
        Some("auth_required") => Incoming::AuthRequired,
        Some("auth_ok") => Incoming::AuthOk,
        Some("auth_invalid") => {
            Incoming::AuthInvalid(v.get("message").and_then(Value::as_str).unwrap_or("").to_string())
        }
        Some("result") => Incoming::Result { id, success: v.get("success").and_then(Value::as_bool).unwrap_or(false) },
        Some("event") => {
            let Some(ev) = v.get("event") else { return Incoming::Other };
            let mut changes = Vec::new();
            // "a": entities added, with their whole state.
            if let Some(a) = ev.get("a").and_then(Value::as_object) {
                for (entity, st) in a {
                    let mut c = Change::new(entity);
                    c.full = true;
                    c.state = st.get("s").and_then(Value::as_str).map(str::to_string);
                    if let Some(at) = st.get("a").and_then(Value::as_object) {
                        c.attrs = at.clone();
                    }
                    changes.push(c);
                }
            }
            // "c": diffs. "+" holds what was added or changed, "-" what went.
            if let Some(cs) = ev.get("c").and_then(Value::as_object) {
                for (entity, diff) in cs {
                    let mut c = Change::new(entity);
                    if let Some(plus) = diff.get("+") {
                        c.state = plus.get("s").and_then(Value::as_str).map(str::to_string);
                        if let Some(at) = plus.get("a").and_then(Value::as_object) {
                            c.attrs = at.clone();
                        }
                    }
                    if let Some(gone) = diff.get("-").and_then(|m| m.get("a")).and_then(Value::as_array) {
                        c.attrs_removed = gone.iter().filter_map(Value::as_str).map(str::to_string).collect();
                    }
                    changes.push(c);
                }
            }
            // "r": entities removed.
            if let Some(r) = ev.get("r").and_then(Value::as_array) {
                for e in r.iter().filter_map(Value::as_str) {
                    let mut c = Change::new(e);
                    c.removed = true;
                    changes.push(c);
                }
            }
            Incoming::States { id, changes }
        }
        _ => Incoming::Other,
    }
}

/// What NimbleBar keeps per entity.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entity {
    pub state: Option<String>,
    pub attrs: Map<String, Value>,
}

impl Entity {
    pub fn apply(&mut self, c: &Change) {
        if c.removed {
            *self = Entity::default();
            return;
        }
        if c.full {
            self.attrs.clear();
        }
        if c.state.is_some() {
            self.state = c.state.clone();
        }
        for (k, v) in &c.attrs {
            self.attrs.insert(k.clone(), v.clone());
        }
        for k in &c.attrs_removed {
            self.attrs.remove(k);
        }
    }

    pub fn num(&self, key: &str) -> Option<f64> {
        self.attrs.get(key).and_then(Value::as_f64)
    }
}

/// Brightness and colour temperature of a light, as the sliders show them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightLevels {
    /// 0.0..=1.0 of HA's 0..=255. An off light reads 0.
    pub brightness: Option<f64>,
    /// 0.0 = warmest (`min_color_temp_kelvin`) ..= 1.0 = coolest.
    pub temperature: Option<f64>,
    pub min_kelvin: f64,
    pub max_kelvin: f64,
}

impl LightLevels {
    pub fn of(e: &Entity) -> LightLevels {
        let min_k = e.num("min_color_temp_kelvin").unwrap_or(2000.0);
        let max_k = e.num("max_color_temp_kelvin").unwrap_or(6500.0).max(min_k + 1.0);
        let brightness = match (e.state.as_deref(), e.num("brightness")) {
            (Some("off"), _) => Some(0.0),
            (_, Some(b)) => Some((b / 255.0).clamp(0.0, 1.0)),
            _ => None,
        };
        let temperature = e.num("color_temp_kelvin").map(|k| ((k - min_k) / (max_k - min_k)).clamp(0.0, 1.0));
        LightLevels { brightness, temperature, min_kelvin: min_k, max_kelvin: max_k }
    }

    /// Service data for a brightness slider position.
    pub fn brightness_data(v: f64) -> Value {
        json!({ "brightness": (v.clamp(0.0, 1.0) * 255.0).round() as u32 })
    }

    /// Service data for a colour-temperature slider position.
    pub fn temperature_data(&self, v: f64) -> Value {
        let k = self.min_kelvin + v.clamp(0.0, 1.0) * (self.max_kelvin - self.min_kelvin);
        json!({ "color_temp_kelvin": k.round() as u32 })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    On,
    Off,
    Unknown,
}

impl Power {
    /// HA state string → button icon. `unavailable`/`unknown`/anything else
    /// shows the unknown icon.
    pub fn from_state(s: Option<&str>) -> Power {
        match s {
            Some("on" | "open" | "playing" | "home" | "unlocked") => Power::On,
            Some("off" | "closed" | "idle" | "paused" | "standby" | "not_home" | "locked") => Power::Off,
            _ => Power::Unknown,
        }
    }

    /// Optimistic flip on click; unknown stays unknown until HA says.
    pub fn toggled(self) -> Power {
        match self {
            Power::On => Power::Off,
            Power::Off => Power::On,
            Power::Unknown => Power::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_read_and_sorted() {
        let t = r#"{"id":3,"type":"result","success":true,"result":[
            {"entity_id":"switch.fan","state":"on","attributes":{"friendly_name":"Fan"}},
            {"entity_id":"light.b","state":"on","attributes":{"friendly_name":"desk lamp"}},
            {"entity_id":"light.a","state":"off","attributes":{"friendly_name":"Hall"}},
            {"entity_id":"light.c","state":"off","attributes":{"friendly_name":" "}},
            {"state":"broken"}]}"#;
        let l = parse_list(t, 3).unwrap().unwrap();
        assert_eq!(l.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["desk lamp", "Hall", "light.c", "Fan"]);
        assert_eq!(l[3].domain(), "switch");
        assert_eq!(parse_list(t, 4), None);
        assert!(parse_list(r#"{"id":3,"type":"result","success":false}"#, 3).unwrap().is_err());
    }

    #[test]
    fn outgoing() {
        let v: Value = serde_json::from_str(&call_service(7, "light.desk", "toggle")).unwrap();
        assert_eq!(v["id"], 7);
        assert_eq!(v["domain"], "light");
        assert_eq!(v["service"], "toggle");
        assert_eq!(v["target"]["entity_id"], "light.desk");
        let v: Value = serde_json::from_str(&subscribe_entities(1, &["a.b".into()])).unwrap();
        assert_eq!(v["entity_ids"][0], "a.b");
        let v: Value = serde_json::from_str(&auth("t\"k")).unwrap();
        assert_eq!(v["access_token"], "t\"k");
    }

    #[test]
    fn incoming_auth() {
        assert_eq!(parse(r#"{"type":"auth_required","ha_version":"2026.12"}"#), Incoming::AuthRequired);
        assert_eq!(parse(r#"{"type":"auth_ok"}"#), Incoming::AuthOk);
        assert_eq!(parse(r#"{"type":"auth_invalid","message":"bad"}"#), Incoming::AuthInvalid("bad".into()));
        assert_eq!(parse("not json"), Incoming::Other);
    }

    #[test]
    fn incoming_states() {
        let first = r#"{"id":1,"type":"event","event":{"a":{"light.desk":{"s":"on","a":{"brightness":255,"color_temp_kelvin":2700},"c":"x","lc":1.0}}}}"#;
        let Incoming::States { id: 1, changes } = parse(first) else { panic!() };
        assert_eq!(changes.len(), 1);
        assert!(changes[0].full);
        assert_eq!(changes[0].state.as_deref(), Some("on"));
        assert_eq!(changes[0].attrs["brightness"], 255);

        let mut e = Entity::default();
        e.apply(&changes[0]);

        let change = r#"{"id":1,"type":"event","event":{"c":{"light.desk":{"+":{"s":"off","lc":2.0},"-":{"a":["brightness"]}}}}}"#;
        let Incoming::States { changes, .. } = parse(change) else { panic!() };
        e.apply(&changes[0]);
        assert_eq!(e.state.as_deref(), Some("off"));
        assert!(e.num("brightness").is_none());
        assert_eq!(e.num("color_temp_kelvin"), Some(2700.0));

        let attr_only = r#"{"id":1,"type":"event","event":{"c":{"light.desk":{"+":{"a":{"brightness":3}}}}}}"#;
        let Incoming::States { changes, .. } = parse(attr_only) else { panic!() };
        assert_eq!(changes[0].state, None);
        e.apply(&changes[0]);
        assert_eq!(e.state.as_deref(), Some("off"));
        assert_eq!(e.num("brightness"), Some(3.0));

        let removed = r#"{"id":1,"type":"event","event":{"r":["light.desk"]}}"#;
        let Incoming::States { changes, .. } = parse(removed) else { panic!() };
        e.apply(&changes[0]);
        assert_eq!(e, Entity::default());

        assert_eq!(
            parse(r#"{"id":4,"type":"result","success":false,"error":{}}"#),
            Incoming::Result { id: 4, success: false }
        );
    }

    #[test]
    fn light_levels() {
        let mut e = Entity { state: Some("on".into()), ..Default::default() };
        e.attrs.insert("brightness".into(), json!(51));
        e.attrs.insert("color_temp_kelvin".into(), json!(4000));
        e.attrs.insert("min_color_temp_kelvin".into(), json!(2000));
        e.attrs.insert("max_color_temp_kelvin".into(), json!(6000));
        let l = LightLevels::of(&e);
        assert!((l.brightness.unwrap() - 0.2).abs() < 1e-9);
        assert!((l.temperature.unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(l.temperature_data(1.0), json!({"color_temp_kelvin": 6000}));
        assert_eq!(l.temperature_data(0.25), json!({"color_temp_kelvin": 3000}));
        assert_eq!(LightLevels::brightness_data(0.5), json!({"brightness": 128}));
        e.state = Some("off".into());
        assert_eq!(LightLevels::of(&e).brightness, Some(0.0));
        let v: Value =
            serde_json::from_str(&call_service_data(3, "light.a", "turn_on", json!({"brightness": 1}))).unwrap();
        assert_eq!(v["service_data"]["brightness"], 1);
        assert_eq!(v["domain"], "light");
    }

    #[test]
    fn power() {
        assert_eq!(Power::from_state(Some("on")), Power::On);
        assert_eq!(Power::from_state(Some("off")), Power::Off);
        assert_eq!(Power::from_state(Some("unavailable")), Power::Unknown);
        assert_eq!(Power::from_state(None), Power::Unknown);
        assert_eq!(Power::On.toggled(), Power::Off);
        assert_eq!(Power::Unknown.toggled(), Power::Unknown);
    }
}
