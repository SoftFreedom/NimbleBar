//! Philips Hue over the bridge's local API. No I/O here: building
//! requests and reading replies. The connection is [`crate::hue_client`].
//!
//! Hue lights, rooms and scenes are shown to the rest of NimbleBar as if
//! they were Home Assistant entities (`hue.light.3`, `hue.group.1`,
//! `hue.scene.AbC123`), with the same states (`on`, `off`, `unavailable`)
//! and attributes (`brightness` 0..=255, `color_temp_kelvin`,
//! `min_color_temp_kelvin`, `max_color_temp_kelvin`, `friendly_name`), and
//! take the same calls (`toggle`, `turn_on` with `brightness` or
//! `color_temp_kelvin`, `turn_off`). So the bar's buttons, sliders and
//! panels work for both without knowing which is which.
//!
//! This uses the bridge's v1 API over plain HTTP on the home network: it
//! needs nothing beyond the standard library. It has no events, so the
//! state is read when NimbleBar starts, after each change it makes, and on
//! the clock's tick about once a minute (no timer of its own).

use crate::ha::Change;
use serde_json::{json, Map, Value};
use std::net::Ipv4Addr;

pub const PREFIX: &str = "hue.";

pub fn is_hue(entity: &str) -> bool {
    entity.starts_with(PREFIX)
}

/// What a Hue entity id points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Light(String),
    Group(String),
    Scene(String),
}

pub fn target(entity: &str) -> Option<Target> {
    let rest = entity.strip_prefix(PREFIX)?;
    let (kind, id) = rest.split_once('.')?;
    if id.is_empty() || id.contains(['/', '?', '#', ' ']) {
        return None;
    }
    match kind {
        "light" => Some(Target::Light(id.into())),
        "group" => Some(Target::Group(id.into())),
        "scene" => Some(Target::Scene(id.into())),
        _ => None,
    }
}

// ---------------------------------------------------------------- pairing

/// The body that asks the bridge for an app key. It answers with an error
/// until the round button on the bridge has been pressed (it then accepts
/// for 30 seconds).
pub fn pair_body() -> String {
    json!({ "devicetype": "nimblebar#windows" }).to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pair {
    Key(String),
    /// "link button not pressed" (error 101).
    PressButton,
    Failed(crate::lang::Said),
}

pub fn pair_reply(body: &str) -> Pair {
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return Pair::Failed(said!("the bridge's answer wasn't readable"));
    };
    let first = v.get(0).unwrap_or(&v);
    if let Some(k) = first.pointer("/success/username").and_then(Value::as_str) {
        return Pair::Key(k.to_string());
    }
    match first.pointer("/error/type").and_then(Value::as_u64) {
        Some(101) => Pair::PressButton,
        _ => Pair::Failed(
            first
                .pointer("/error/description")
                .and_then(Value::as_str)
                .map_or_else(|| said!("unexpected answer"), |d| d.to_string().into()),
        ),
    }
}

/// An error in a reply to a request made with a key: `Some(true)` when the
/// key isn't accepted any more (error 1, "unauthorized user").
pub fn unauthorized(body: &str) -> bool {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.get(0).and_then(|e| e.pointer("/error/type")).and_then(Value::as_u64))
        == Some(1)
}

// ---------------------------------------------------------------- reading

fn kelvin(mired: f64) -> f64 {
    (1_000_000.0 / mired.max(1.0)).round()
}

fn mired(kelvin: f64) -> u32 {
    (1_000_000.0 / kelvin.max(1.0)).round().clamp(153.0, 500.0) as u32
}

/// Hue's brightness 1..=254 as Home Assistant's 0..=255.
fn bri_to_ha(bri: f64) -> u32 {
    ((bri.clamp(0.0, 254.0) * 255.0 / 254.0).round()) as u32
}

fn bri_from_ha(b: f64) -> u32 {
    ((b.clamp(0.0, 255.0) * 254.0 / 255.0).round()).max(1.0) as u32
}

/// The light/group state object (`state` or `action`) as attributes.
fn level_attrs(st: &Value, attrs: &mut Map<String, Value>) {
    let on = st.get("on").and_then(Value::as_bool).unwrap_or(false);
    if let Some(b) = st.get("bri").and_then(Value::as_f64) {
        if on {
            attrs.insert("brightness".into(), json!(bri_to_ha(b)));
        }
    }
    if let Some(ct) = st.get("ct").and_then(Value::as_f64) {
        attrs.insert("color_temp_kelvin".into(), json!(kelvin(ct)));
    }
}

/// `GET /api/<key>/lights`: one full change per light.
pub fn lights(body: &str) -> Vec<Change> {
    let Ok(Value::Object(all)) = serde_json::from_str::<Value>(body) else { return Vec::new() };
    let mut out = Vec::new();
    for (id, l) in &all {
        let st = l.get("state").cloned().unwrap_or(Value::Null);
        let reachable = st.get("reachable").and_then(Value::as_bool).unwrap_or(true);
        let on = st.get("on").and_then(Value::as_bool).unwrap_or(false);
        let mut attrs = Map::new();
        attrs.insert("friendly_name".into(), json!(l.get("name").and_then(Value::as_str).unwrap_or(id)));
        level_attrs(&st, &mut attrs);
        // The colour-temperature range, warm (high mired) to cool.
        if let Some(ct) = l.pointer("/capabilities/control/ct") {
            if let (Some(min), Some(max)) =
                (ct.get("min").and_then(Value::as_f64), ct.get("max").and_then(Value::as_f64))
            {
                attrs.insert("min_color_temp_kelvin".into(), json!(kelvin(max)));
                attrs.insert("max_color_temp_kelvin".into(), json!(kelvin(min)));
            }
        }
        out.push(full(
            &format!("{PREFIX}light.{id}"),
            if !reachable {
                "unavailable"
            } else if on {
                "on"
            } else {
                "off"
            },
            attrs,
        ));
    }
    out
}

/// `GET /api/<key>/groups`: rooms, zones and light groups, on while any of
/// their lights is.
pub fn groups(body: &str) -> Vec<Change> {
    let Ok(Value::Object(all)) = serde_json::from_str::<Value>(body) else { return Vec::new() };
    let mut out = Vec::new();
    for (id, g) in &all {
        let kind = g.get("type").and_then(Value::as_str).unwrap_or("");
        if !matches!(kind, "Room" | "Zone" | "LightGroup") {
            continue;
        }
        let any_on = g.pointer("/state/any_on").and_then(Value::as_bool).unwrap_or(false);
        let mut attrs = Map::new();
        attrs.insert("friendly_name".into(), json!(g.get("name").and_then(Value::as_str).unwrap_or(id)));
        attrs.insert("hue_type".into(), json!(kind));
        if let Some(a) = g.get("action") {
            let mut a = a.clone();
            a["on"] = json!(any_on);
            level_attrs(&a, &mut attrs);
        }
        out.push(full(&format!("{PREFIX}group.{id}"), if any_on { "on" } else { "off" }, attrs));
    }
    out
}

/// `GET /api/<key>/scenes`: scenes have no on or off, like Home Assistant's.
/// A scene that belongs to a room keeps it, for recalling.
pub fn scenes(body: &str) -> Vec<Change> {
    let Ok(Value::Object(all)) = serde_json::from_str::<Value>(body) else { return Vec::new() };
    let mut out = Vec::new();
    for (id, s) in &all {
        let mut attrs = Map::new();
        let name = s.get("name").and_then(Value::as_str).unwrap_or(id);
        let group = s.get("group").and_then(Value::as_str).unwrap_or("0");
        attrs.insert("friendly_name".into(), json!(name));
        attrs.insert("hue_group".into(), json!(group));
        out.push(full(&format!("{PREFIX}scene.{id}"), "scening", attrs));
    }
    out
}

fn full(entity: &str, state: &str, attrs: Map<String, Value>) -> Change {
    Change {
        entity: entity.into(),
        full: true,
        removed: false,
        state: Some(state.into()),
        attrs,
        attrs_removed: Vec::new(),
    }
}

// ---------------------------------------------------------------- changing

/// One HTTP request to make: method, path under `/api/<key>`, body.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub method: &'static str,
    pub path: String,
    pub body: String,
}

/// A call in Home Assistant's terms as a request to the bridge. `on` is the
/// entity's state as last known (for a toggle). `scene_group` is the room
/// a scene belongs to.
pub fn request(
    entity: &str,
    service: &str,
    data: Option<&Value>,
    on: Option<bool>,
    scene_group: Option<&str>,
) -> Option<Request> {
    let mut body = Map::new();
    match service {
        "toggle" => {
            body.insert("on".into(), json!(!on.unwrap_or(false)));
        }
        "turn_off" => {
            body.insert("on".into(), json!(false));
        }
        "turn_on" => {
            body.insert("on".into(), json!(true));
            if let Some(b) = data.and_then(|d| d.get("brightness")).and_then(Value::as_f64) {
                if b <= 0.0 {
                    body.insert("on".into(), json!(false));
                } else {
                    body.insert("bri".into(), json!(bri_from_ha(b)));
                }
            }
            if let Some(k) = data.and_then(|d| d.get("color_temp_kelvin")).and_then(Value::as_f64) {
                body.insert("ct".into(), json!(mired(k)));
            }
        }
        _ => return None,
    }
    let path = match target(entity)? {
        Target::Light(id) => format!("/lights/{id}/state"),
        Target::Group(id) => format!("/groups/{id}/action"),
        Target::Scene(id) => {
            // Any call on a scene recalls it, in its own room.
            let group =
                scene_group.filter(|g| !g.is_empty() && g.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or("0");
            return Some(Request {
                method: "PUT",
                path: format!("/groups/{group}/action"),
                body: json!({ "scene": id }).to_string(),
            });
        }
    };
    Some(Request { method: "PUT", path, body: Value::Object(body).to_string() })
}

/// What a successful `PUT` changed, as a change to merge: the bridge
/// answers `[{"success":{"/lights/3/state/bri":200}}, ...]`.
pub fn put_reply(entity: &str, body: &str) -> Option<Change> {
    let v: Value = serde_json::from_str(body).ok()?;
    let mut c = Change {
        entity: entity.into(),
        full: false,
        removed: false,
        state: None,
        attrs: Map::new(),
        attrs_removed: Vec::new(),
    };
    let mut any = false;
    for item in v.as_array()? {
        let Some(Value::Object(s)) = item.get("success") else { continue };
        for (path, val) in s {
            any = true;
            match path.rsplit('/').next() {
                Some("on") => {
                    let on = val.as_bool().unwrap_or(false);
                    c.state = Some(if on { "on" } else { "off" }.into());
                    if !on {
                        c.attrs_removed.push("brightness".into());
                    }
                }
                Some("bri") => {
                    if let Some(b) = val.as_f64() {
                        c.attrs.insert("brightness".into(), json!(bri_to_ha(b)));
                    }
                }
                Some("ct") => {
                    if let Some(m) = val.as_f64() {
                        c.attrs.insert("color_temp_kelvin".into(), json!(kelvin(m)));
                    }
                }
                _ => {}
            }
        }
    }
    any.then_some(c)
}

// ---------------------------------------------------------------- HTTP

/// The request bytes for `method path` on `host`, with a JSON body.
pub fn http_request(method: &str, host: &str, path: &str, body: &str) -> Vec<u8> {
    let mut r =
        format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAccept: application/json\r\n");
    if !body.is_empty() || method != "GET" {
        r += &format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len());
    }
    r += "\r\n";
    r += body;
    r.into_bytes()
}

/// The status and body of a whole HTTP response read to its end. Handles a
/// chunked body.
pub fn http_response(raw: &[u8]) -> Option<(u16, String)> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..split]).ok()?;
    let mut body = raw[split + 4..].to_vec();
    let mut lines = head.lines();
    let status: u16 = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let chunked = lines.any(|l| {
        let l = l.to_ascii_lowercase();
        l.starts_with("transfer-encoding:") && l.contains("chunked")
    });
    if chunked {
        let mut out = Vec::new();
        let mut rest = &body[..];
        loop {
            let end = rest.windows(2).position(|w| w == b"\r\n")?;
            let size =
                usize::from_str_radix(std::str::from_utf8(&rest[..end]).ok()?.split(';').next()?.trim(), 16).ok()?;
            rest = &rest[end + 2..];
            if size == 0 {
                break;
            }
            out.extend_from_slice(rest.get(..size)?);
            rest = rest.get(size + 2..).unwrap_or(&[]);
        }
        body = out;
    }
    Some((status, String::from_utf8_lossy(&body).into_owned()))
}

/// A bridge address as typed: an IPv4 address or a host name, with no
/// scheme, port or path (port 80 is used).
pub fn clean_bridge(s: &str) -> Option<String> {
    let s = s.trim().trim_start_matches("http://").trim_end_matches('/');
    let ok = !s.is_empty() && s.len() <= 253 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    ok.then(|| s.to_string())
}

// ---------------------------------------------------------------- finding

/// An mDNS question for `_hue._tcp.local` (PTR), as Hue bridges answer.
pub fn mdns_query() -> Vec<u8> {
    let mut q = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in ["_hue", "_tcp", "local"] {
        q.push(label.len() as u8);
        q.extend_from_slice(label.as_bytes());
    }
    q.extend_from_slice(&[0, 0, 12, 0, 1]);
    q
}

/// Skip a (possibly compressed) DNS name at `at`; the offset after it.
fn skip_name(p: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let len = *p.get(at)? as usize;
        if len == 0 {
            return Some(at + 1);
        }
        if len & 0xC0 == 0xC0 {
            return Some(at + 2);
        }
        at += 1 + len;
    }
}

/// Whether the packet mentions `_hue` anywhere in its names (an answer to
/// our question), and every IPv4 address (A record) in it.
pub fn mdns_bridges(p: &[u8]) -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    if p.len() < 12 || !p.windows(4).any(|w| w == b"_hue") {
        return out;
    }
    let count = |i: usize| u16::from_be_bytes([p[i], p[i + 1]]) as usize;
    let (qd, records) = (count(4), count(6) + count(8) + count(10));
    let mut at = 12;
    for _ in 0..qd {
        let Some(n) = skip_name(p, at) else { return out };
        at = n + 4;
    }
    for _ in 0..records {
        let Some(n) = skip_name(p, at) else { break };
        let Some(h) = p.get(n..n + 10) else { break };
        let ty = u16::from_be_bytes([h[0], h[1]]);
        let len = u16::from_be_bytes([h[8], h[9]]) as usize;
        let data = n + 10;
        if ty == 1 && len == 4 {
            if let Some(a) = p.get(data..data + 4) {
                let ip = Ipv4Addr::new(a[0], a[1], a[2], a[3]);
                if !out.contains(&ip) {
                    out.push(ip);
                }
            }
        }
        at = data + len;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        assert_eq!(target("hue.light.3"), Some(Target::Light("3".into())));
        assert_eq!(target("hue.scene.AbC-12"), Some(Target::Scene("AbC-12".into())));
        assert_eq!(target("hue.group.1/../x"), None);
        assert_eq!(target("light.desk"), None);
        assert!(is_hue("hue.group.0") && !is_hue("light.hue"));
    }

    #[test]
    fn pairing() {
        assert_eq!(
            pair_reply(r#"[{"error":{"type":101,"address":"","description":"link button not pressed"}}]"#),
            Pair::PressButton
        );
        assert_eq!(
            pair_reply(r#"[{"success":{"username":"83b7780291a6ceffbe0bd049104df"}}]"#),
            Pair::Key("83b7780291a6ceffbe0bd049104df".into())
        );
        assert!(matches!(pair_reply("nope"), Pair::Failed(_)));
        assert!(unauthorized(r#"[{"error":{"type":1,"address":"/lights","description":"unauthorized user"}}]"#));
        assert!(!unauthorized(r#"{"1":{}}"#));
        assert!(pair_body().contains("nimblebar"));
    }

    #[test]
    fn reading_lights_groups_scenes() {
        let l = lights(
            r#"{"1":{"name":"Desk","state":{"on":true,"bri":254,"ct":366,"reachable":true},"capabilities":{"control":{"ct":{"min":153,"max":454}}}},
                         "2":{"name":"Hall","state":{"on":false,"bri":100,"reachable":true}},
                         "3":{"name":"Porch","state":{"on":true,"reachable":false}}}"#,
        );
        let get = |e: &str| l.iter().find(|c| c.entity == e).unwrap().clone();
        let desk = get("hue.light.1");
        assert_eq!(desk.state.as_deref(), Some("on"));
        assert_eq!(desk.attrs["brightness"], json!(255));
        assert_eq!(desk.attrs["color_temp_kelvin"], json!(2732.0));
        assert_eq!(desk.attrs["min_color_temp_kelvin"], json!(2203.0));
        assert_eq!(desk.attrs["max_color_temp_kelvin"], json!(6536.0));
        assert_eq!(desk.attrs["friendly_name"], json!("Desk"));
        // Off: no brightness, so the slider reads 0.
        assert!(get("hue.light.2").attrs.get("brightness").is_none());
        assert_eq!(get("hue.light.3").state.as_deref(), Some("unavailable"));
        let e = {
            let mut e = crate::ha::Entity::default();
            e.apply(&desk);
            e
        };
        let lv = crate::ha::LightLevels::of(&e);
        assert_eq!(lv.brightness, Some(1.0));

        let g = groups(
            r#"{"1":{"name":"Living room","type":"Room","state":{"any_on":true},"action":{"on":false,"bri":127,"ct":300}},
                           "2":{"name":"Entertainment","type":"Entertainment","state":{"any_on":false}}}"#,
        );
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].entity.as_str(), g[0].state.as_deref()), ("hue.group.1", Some("on")));
        assert_eq!(g[0].attrs["brightness"], json!(128));

        let s = scenes(r#"{"AbC123":{"name":"Relax","group":"1","type":"GroupScene"}}"#);
        assert_eq!(s[0].entity, "hue.scene.AbC123");
        assert_eq!(s[0].attrs["hue_group"], json!("1"));
        assert_eq!(crate::ha::Power::from_state(s[0].state.as_deref()), crate::ha::Power::Unknown);
    }

    #[test]
    fn calls() {
        let r = request("hue.light.1", "toggle", None, Some(true), None).unwrap();
        assert_eq!((r.method, r.path.as_str(), r.body.as_str()), ("PUT", "/lights/1/state", r#"{"on":false}"#));
        let r = request("hue.group.2", "turn_on", Some(&json!({"brightness": 255})), None, None).unwrap();
        assert_eq!(r.path, "/groups/2/action");
        assert_eq!(serde_json::from_str::<Value>(&r.body).unwrap(), json!({"on": true, "bri": 254}));
        let r = request("hue.light.1", "turn_on", Some(&json!({"color_temp_kelvin": 2700})), None, None).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&r.body).unwrap(), json!({"on": true, "ct": 370}));
        let r = request("hue.light.1", "turn_on", Some(&json!({"brightness": 0})), None, None).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&r.body).unwrap(), json!({"on": false}));
        let r = request("hue.scene.AbC123", "turn_on", None, None, Some("4")).unwrap();
        assert_eq!((r.path.as_str(), r.body.as_str()), ("/groups/4/action", r#"{"scene":"AbC123"}"#));
        assert!(request("hue.light.1", "press", None, None, None).is_none());
        assert!(request("light.desk", "toggle", None, None, None).is_none());
    }

    #[test]
    fn put_replies() {
        let c = put_reply("hue.light.1", r#"[{"success":{"/lights/1/state/on":true}},{"success":{"/lights/1/state/bri":127}},{"success":{"/lights/1/state/ct":250}}]"#).unwrap();
        assert_eq!(c.state.as_deref(), Some("on"));
        assert_eq!(c.attrs["brightness"], json!(128));
        assert_eq!(c.attrs["color_temp_kelvin"], json!(4000.0));
        let off = put_reply("hue.light.1", r#"[{"success":{"/lights/1/state/on":false}}]"#).unwrap();
        assert_eq!(off.attrs_removed, vec!["brightness".to_string()]);
        assert!(put_reply("hue.light.1", r#"[{"error":{"type":201}}]"#).is_none());
    }

    #[test]
    fn http() {
        let r =
            String::from_utf8(http_request("PUT", "192.168.1.30", "/api/k/lights/1/state", r#"{"on":true}"#)).unwrap();
        assert!(r.starts_with("PUT /api/k/lights/1/state HTTP/1.1\r\nHost: 192.168.1.30\r\n"));
        assert!(r.ends_with("Content-Length: 11\r\n\r\n{\"on\":true}"));
        assert_eq!(
            http_response(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"a\":1}"),
            Some((200, "{\"a\":1}".into()))
        );
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"a\"\r\n3\r\n:1}\r\n0\r\n\r\n";
        assert_eq!(http_response(chunked), Some((200, "{\"a\":1}".into())));
        assert_eq!(http_response(b"garbage"), None);
        assert_eq!(clean_bridge(" http://192.168.1.30/ ").as_deref(), Some("192.168.1.30"));
        assert_eq!(clean_bridge("bridge.local:80"), None);
        assert_eq!(clean_bridge("x/y"), None);
    }

    #[test]
    fn finding_bridges() {
        let q = mdns_query();
        assert_eq!(&q[12..], b"\x04_hue\x04_tcp\x05local\x00\x00\x0c\x00\x01");
        // An answer: the question echoed, a PTR to the bridge's name, and
        // its A record (name compressed back to offset 12).
        let mut p = vec![0, 0, 0x84, 0, 0, 1, 0, 2, 0, 0, 0, 0];
        p.extend_from_slice(b"\x04_hue\x04_tcp\x05local\x00\x00\x0c\x00\x01");
        p.extend_from_slice(&[0xC0, 12, 0, 12, 0, 1, 0, 0, 0, 120, 0, 2, 0xC0, 12]);
        p.extend_from_slice(&[0xC0, 12, 0, 1, 0x80, 1, 0, 0, 0, 120, 0, 4, 192, 168, 1, 30]);
        assert_eq!(mdns_bridges(&p), vec![Ipv4Addr::new(192, 168, 1, 30)]);
        assert!(mdns_bridges(&p[..20]).is_empty());
        let mut other = p.clone();
        other[13] = b'x';
        other[14] = b'x';
        assert!(mdns_bridges(&other).is_empty());
    }
}
