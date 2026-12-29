//! The Hue bridge connection: one worker thread that blocks
//! on a channel of commands from the UI thread and makes plain HTTP requests
//! to the bridge, each with a short time limit. Results go to the UI through
//! `notify` as Home Assistant-style updates ([`crate::hue`]).
//!
//! No timer of its own: the UI asks for a refresh on its clock tick, as it
//! pings Home Assistant. Nothing here runs on the UI thread.

use crate::ha::Change;
use crate::ha_client::Update;
use crate::hue::{self, Pair};
use crate::lang::Said;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

enum Cmd {
    Call { entity: String, service: String, data: Option<Value> },
    Refresh,
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Cmd>,
}

impl Handle {
    pub fn call(&self, entity: &str, service: &str, data: Option<Value>) {
        let _ = self.tx.send(Cmd::Call { entity: entity.into(), service: service.into(), data });
    }

    /// Read every light, room and scene again (from the clock tick).
    pub fn refresh(&self) {
        let _ = self.tx.send(Cmd::Refresh);
    }
}

const LIMIT: Duration = Duration::from_secs(4);

/// One request to the bridge, read to its end.
pub fn http(bridge: &str, method: &str, path: &str, body: &str) -> Result<(u16, String), Said> {
    let addr = (bridge, 80)
        .to_socket_addrs()
        .map_err(|e| said!("can't find {bridge}: {e}", bridge = bridge, e = e))?
        .next()
        .ok_or_else(|| said!("can't find {bridge}", bridge = bridge))?;
    let mut s = TcpStream::connect_timeout(&addr, LIMIT)
        .map_err(|e| said!("can't reach the bridge at {bridge}: {e}", bridge = bridge, e = e))?;
    let _ = s.set_read_timeout(Some(LIMIT));
    let _ = s.set_write_timeout(Some(LIMIT));
    s.write_all(&hue::http_request(method, bridge, path, body)).map_err(|e| said!("send: {e}", e = e))?;
    let mut raw = Vec::new();
    s.take(8 * 1024 * 1024).read_to_end(&mut raw).map_err(|e| said!("read: {e}", e = e))?;
    hue::http_response(&raw).ok_or_else(|| said!("the bridge's answer wasn't HTTP"))
}

/// Ask the bridge for a key; it says yes only within 30 seconds of its
/// button being pressed.
pub fn pair(bridge: &str) -> Pair {
    match http(bridge, "POST", "/api", &hue::pair_body()) {
        Ok((_, body)) => hue::pair_reply(&body),
        Err(e) => Pair::Failed(e),
    }
}

/// Hue bridges on this network, by mDNS, for up to `wait`.
pub fn find_bridges(wait: Duration) -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    let Ok(sock) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return out };
    let q = hue::mdns_query();
    let _ = sock.send_to(&q, (Ipv4Addr::new(224, 0, 0, 251), 5353));
    let end = Instant::now() + wait;
    let mut buf = [0u8; 4096];
    while let Some(left) = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
        let _ = sock.set_read_timeout(Some(left));
        match sock.recv_from(&mut buf) {
            Ok((n, _)) => {
                for ip in hue::mdns_bridges(&buf[..n]) {
                    if !out.contains(&ip) {
                        out.push(ip);
                    }
                }
            }
            Err(_) => break,
        }
    }
    out
}

struct State {
    bridge: String,
    key: String,
    connected: bool,
    /// Last known on/off per entity, for toggles.
    on: HashMap<String, bool>,
    /// The room each scene belongs to.
    scene_group: HashMap<String, String>,
}

impl State {
    fn get(&self, what: &str) -> Result<String, Said> {
        let (status, body) = http(&self.bridge, "GET", &format!("/api/{}/{what}", self.key), "")?;
        if hue::unauthorized(&body) {
            return Err("the Hue bridge doesn't accept NimbleBar's key any more; pair again in settings"
                .to_string()
                .into());
        }
        if status != 200 {
            return Err(format!("the Hue bridge answered {status}").into());
        }
        Ok(body)
    }

    fn remember(&mut self, changes: &[Change]) {
        for c in changes {
            if let Some(s) = &c.state {
                self.on.insert(c.entity.clone(), s == "on");
            }
            if let Some(g) = c.attrs.get("hue_group").and_then(Value::as_str) {
                self.scene_group.insert(c.entity.clone(), g.to_string());
            }
        }
    }

    fn refresh(&mut self, notify: &dyn Fn(Update)) {
        let read = (|| {
            let mut all = hue::lights(&self.get("lights")?);
            all.extend(hue::groups(&self.get("groups")?));
            all.extend(hue::scenes(&self.get("scenes")?));
            Ok::<_, crate::lang::Said>(all)
        })();
        match read {
            Ok(all) => {
                if !self.connected {
                    self.connected = true;
                    notify(Update::Connected);
                }
                self.remember(&all);
                notify(Update::States(all));
            }
            Err(e) => {
                self.connected = false;
                notify(Update::Disconnected(e.to_string()));
            }
        }
    }

    /// Make one call; true if the rest should be read again after it (a
    /// room or scene changes several lights).
    fn call(&mut self, entity: &str, service: &str, data: Option<&Value>, notify: &dyn Fn(Update)) -> bool {
        let on = self.on.get(entity).copied();
        let group = self.scene_group.get(entity).map(String::as_str);
        let Some(req) = hue::request(entity, service, data, on, group) else {
            notify(Update::CallFailed(entity.into()));
            return false;
        };
        let path = format!("/api/{}{}", self.key, req.path);
        match http(&self.bridge, req.method, &path, &req.body) {
            Ok((200, body)) => {
                if let Some(c) = hue::put_reply(entity, &body) {
                    self.remember(std::slice::from_ref(&c));
                    notify(Update::States(vec![c]));
                } else {
                    notify(Update::CallFailed(entity.into()));
                }
                !entity.starts_with("hue.light.")
            }
            _ => {
                notify(Update::CallFailed(entity.into()));
                true
            }
        }
    }
}

pub fn start(bridge: String, key: String, notify: Arc<dyn Fn(Update) + Send + Sync>) -> Handle {
    let (tx, rx) = mpsc::channel::<Cmd>();
    let _ = tx.send(Cmd::Refresh);
    let _ = std::thread::Builder::new().name("hue".into()).stack_size(256 * 1024).spawn(move || {
        let mut st = State { bridge, key, connected: false, on: HashMap::new(), scene_group: HashMap::new() };
        while let Ok(first) = rx.recv() {
            // Take everything waiting: slider drags come quickly, and one
            // refresh after them is enough.
            let mut cmds = vec![first];
            cmds.extend(rx.try_iter());
            let mut refresh = false;
            for c in cmds {
                match c {
                    Cmd::Refresh => refresh = true,
                    Cmd::Call { entity, service, data } => {
                        refresh |= st.call(&entity, &service, data.as_ref(), &*notify)
                    }
                }
            }
            if refresh {
                st.refresh(&*notify);
            }
        }
    });
    Handle { tx }
}
