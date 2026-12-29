//! The Home Assistant connection: one websocket, authenticated,
//! subscribed to the configured entities, with service calls on the same
//! socket. Two threads, both blocked between events:
//!
//! - the **reader** connects, authenticates, subscribes and then blocks
//!   reading; it reconnects with backoff when the connection drops;
//! - the **writer** blocks on a channel of commands from the UI thread and
//!   sends each on the current connection.
//!
//! Results go to the UI through `notify`, which the Windows layer turns into
//! a `PostMessage`. Nothing here ever runs on the UI thread.

use crate::ha::{self, Change, Incoming};
use crate::lang::Said;
use crate::ws::{self, Reader, Writer, WsUrl};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug)]
pub enum Update {
    Connected,
    Disconnected(String),
    States(Vec<Change>),
    /// A service call for this entity failed; the UI drops its optimistic
    /// state and goes back to what HA last said.
    CallFailed(String),
}

enum Cmd {
    Call { entity: String, service: String, data: Option<Value> },
    Ping,
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Cmd>,
}

impl Handle {
    /// One click, one call. No debounce.
    pub fn call(&self, entity: &str, service: &str, data: Option<Value>) {
        let _ = self.tx.send(Cmd::Call { entity: entity.into(), service: service.into(), data });
    }

    /// Ask the writer to send a websocket ping. The UI calls this from its
    /// clock tick every few minutes, so a dead connection is noticed without
    /// a timer of its own.
    pub fn ping(&self) {
        let _ = self.tx.send(Cmd::Ping);
    }
}

const CONNECT_LIMIT: Duration = Duration::from_secs(5);
/// From the connection to Home Assistant's first answer about the entities.
const SIGN_IN_LIMIT: Duration = Duration::from_secs(20);

/// Everything Home Assistant has, asked for once on a connection of its own
/// (the settings window's list, which works before anything is saved).
/// Blocks: for a worker. Gives up after 20 seconds.
pub fn list(url: &WsUrl, token: &str) -> Result<Vec<ha::Listed>, Said> {
    list_over(ws::connect(url, CONNECT_LIMIT).map_err(|e| said!("Couldn't reach Home Assistant: {e}", e = e))?, token)
}

pub(crate) fn list_over((mut reader, writer): (Reader, Writer), token: &str) -> Result<Vec<ha::Listed>, Said> {
    const ID: u32 = 1;
    // Reads have no timeout: closing the connection is what ends one. The
    // sender goes away when this returns, which ends the wait early.
    let (_done, wait) = mpsc::channel::<()>();
    let closer = writer.clone();
    let _ = thread::Builder::new().name("ha-list-limit".into()).stack_size(64 * 1024).spawn(move || {
        let _ = wait.recv_timeout(Duration::from_secs(20));
        closer.shutdown();
    });
    loop {
        let text = reader.recv().map_err(|e| said!("Home Assistant didn't answer: {e}", e = e))?;
        if let Some(r) = ha::parse_list(&text, ID) {
            return r;
        }
        match ha::parse(&text) {
            Incoming::AuthRequired => {
                writer.send_text(&ha::auth(token)).map_err(|e| said!("Couldn't sign in: {e}", e = e))?
            }
            Incoming::AuthInvalid(_) => {
                return Err(said!("Home Assistant refused the token. Make a new one and try again."))
            }
            Incoming::AuthOk => {
                writer.send_text(&ha::get_states(ID)).map_err(|e| said!("Couldn't ask for the list: {e}", e = e))?
            }
            _ => {}
        }
    }
}

struct Shared {
    writer: Mutex<Option<Writer>>,
    next_id: AtomicU32,
    pending: Mutex<HashMap<u32, String>>,
}

/// Home Assistant's own ping message; it answers with a `pong` nothing reads.
fn ping(id: u32) -> String {
    format!(r#"{{"id":{id},"type":"ping"}}"#)
}

const SUBSCRIBE_ID_UNSET: u32 = 0;

pub fn start(url: WsUrl, token: String, entities: Vec<String>, notify: Arc<dyn Fn(Update) + Send + Sync>) -> Handle {
    start_with(Box::new(move || ws::connect(&url, CONNECT_LIMIT)), token, entities, notify)
}

/// Makes the connection, each time one is needed.
pub(crate) type Connect = Box<dyn Fn() -> std::io::Result<(Reader, Writer)> + Send>;

pub(crate) fn start_with(
    connect: Connect,
    token: String,
    entities: Vec<String>,
    notify: Arc<dyn Fn(Update) + Send + Sync>,
) -> Handle {
    let shared =
        Arc::new(Shared { writer: Mutex::new(None), next_id: AtomicU32::new(1), pending: Mutex::new(HashMap::new()) });
    let (tx, rx) = mpsc::channel::<Cmd>();

    // Writer.
    {
        let shared = shared.clone();
        let notify = notify.clone();
        thread::Builder::new()
            .name("ha-writer".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                for cmd in rx {
                    let w = shared.writer.lock().unwrap().clone();
                    let Some(w) = w else {
                        if let Cmd::Call { entity, .. } = cmd {
                            notify(Update::CallFailed(entity));
                        }
                        continue;
                    };
                    match cmd {
                        Cmd::Call { entity, service, data } => {
                            let id = shared.next_id.fetch_add(1, Ordering::Relaxed);
                            shared.pending.lock().unwrap().insert(id, entity.clone());
                            let msg = match data {
                                Some(d) => ha::call_service_data(id, &entity, &service, d),
                                None => ha::call_service(id, &entity, &service),
                            };
                            if w.send_text(&msg).is_err() {
                                // The reader sees the broken socket and reconnects.
                                w.shutdown();
                            }
                        }
                        Cmd::Ping => {
                            // Where a websocket ping can't be sent, Home
                            // Assistant's own does the same: on a dead
                            // connection it fails, and the reader reconnects.
                            let sent = w.ping().and_then(|sent| {
                                if sent {
                                    return Ok(());
                                }
                                w.send_text(&ping(shared.next_id.fetch_add(1, Ordering::Relaxed)))
                            });
                            if sent.is_err() {
                                w.shutdown();
                            }
                        }
                    }
                }
            })
            .expect("spawn ha-writer");
    }

    // Reader.
    thread::Builder::new()
        .name("ha-reader".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut backoff = 1u64;
            loop {
                match session(&connect, &token, &entities, &shared, &*notify, SIGN_IN_LIMIT) {
                    Ok(()) => backoff = 1,
                    Err(End::Lost(e)) => notify(Update::Disconnected(e)),
                    Err(End::Refused(e)) => {
                        // Asking again with the same token can't help, and
                        // Home Assistant may block an address that keeps
                        // trying. The next start asks once more.
                        notify(Update::Disconnected(e));
                        return;
                    }
                }
                *shared.writer.lock().unwrap() = None;
                shared.pending.lock().unwrap().clear();
                thread::sleep(Duration::from_secs(backoff));
                backoff = (backoff * 2).min(30);
            }
        })
        .expect("spawn ha-reader");

    Handle { tx }
}

/// How a connection that didn't get as far as subscribing ended.
enum End {
    Lost(String),
    /// Home Assistant doesn't take the token.
    Refused(String),
}

impl From<String> for End {
    fn from(e: String) -> End {
        End::Lost(e)
    }
}

/// One connection, from connect to failure. Returns `Ok` only if it got as
/// far as subscribing (so the next reconnect starts with a short wait).
fn session(
    connect: &Connect,
    token: &str,
    entities: &[String],
    shared: &Shared,
    notify: &dyn Fn(Update),
    limit: Duration,
) -> Result<(), End> {
    let (mut reader, writer) = connect().map_err(|e| format!("connect: {e}"))?;
    // Reads have no timeout, and the clock's ping begins once this is
    // signed in. Until then a silent connection is closed after `limit`.
    let (done, wait) = mpsc::channel::<()>();
    let mut signing_in = Some(done);
    let closer = writer.clone();
    let _ = thread::Builder::new().name("ha-sign-in".into()).stack_size(64 * 1024).spawn(move || {
        if wait.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
            closer.shutdown();
        }
    });
    let mut subscribe_id = SUBSCRIBE_ID_UNSET;
    let mut subscribed = false;
    loop {
        let text = match reader.recv() {
            Ok(t) => t,
            Err(e) if subscribed => {
                notify(Update::Disconnected(format!("connection lost: {e}")));
                return Ok(());
            }
            Err(e) => return Err(format!("read: {e}").into()),
        };
        match ha::parse(&text) {
            Incoming::AuthRequired => {
                writer.send_text(&ha::auth(token)).map_err(|e| format!("send auth: {e}"))?;
            }
            Incoming::AuthInvalid(m) => return Err(End::Refused(format!("Home Assistant refused the token: {m}"))),
            Incoming::AuthOk => {
                subscribe_id = shared.next_id.fetch_add(1, Ordering::Relaxed);
                writer
                    .send_text(&ha::subscribe_entities(subscribe_id, entities))
                    .map_err(|e| format!("send subscribe: {e}"))?;
            }
            Incoming::Result { id, success } if id == subscribe_id && !subscribed => {
                if !success {
                    return Err(End::Lost("subscribe_entities was refused".into()));
                }
                subscribed = true;
                signing_in.take();
                *shared.writer.lock().unwrap() = Some(writer.clone());
                notify(Update::Connected);
            }
            Incoming::Result { id, success } => {
                if let Some(entity) = shared.pending.lock().unwrap().remove(&id) {
                    if !success {
                        notify(Update::CallFailed(entity));
                    }
                }
            }
            Incoming::States { id, changes } if id == subscribe_id && !changes.is_empty() => {
                notify(Update::States(changes));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    fn say(s: &mut TcpStream, text: &str) {
        s.write_all(&ws::encode_frame(ws::OP_TEXT, text.as_bytes(), [1, 2, 3, 4])).unwrap();
    }

    fn hear(s: &mut TcpStream) -> String {
        let mut buf = Vec::new();
        loop {
            if let Some((f, _)) = ws::decode_frame(&buf).unwrap() {
                return String::from_utf8(f.payload).unwrap();
            }
            let mut b = [0u8; 1024];
            let n = s.read(&mut b).unwrap();
            assert!(n > 0, "closed early");
            buf.extend_from_slice(&b[..n]);
        }
    }

    /// Take one connection, as far as a websocket.
    fn shake(l: TcpListener) -> TcpStream {
        let (mut s, _) = l.accept().unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut b = [0u8; 1];
            s.read_exact(&mut b).unwrap();
            head.push(b[0]);
        }
        let head = String::from_utf8(head).unwrap();
        let key = head
            .lines()
            .find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("sec-websocket-key")))
            .unwrap()
            .1
            .trim()
            .to_string();
        write!(s, "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n", ws::accept_key(&key)).unwrap();
        s
    }

    /// A stand-in for Home Assistant that takes the token "good".
    fn server() -> WsUrl {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = ws::parse_url(&format!("ws://{}/api/websocket", l.local_addr().unwrap())).unwrap();
        thread::spawn(move || {
            let mut s = shake(l);
            say(&mut s, r#"{"type":"auth_required"}"#);
            if !hear(&mut s).contains("good") {
                say(&mut s, r#"{"type":"auth_invalid","message":"no"}"#);
                return;
            }
            say(&mut s, r#"{"type":"auth_ok"}"#);
            assert!(hear(&mut s).contains("get_states"));
            say(
                &mut s,
                r#"{"id":1,"type":"result","success":true,"result":[{"entity_id":"light.desk","attributes":{"friendly_name":"Desk"}}]}"#,
            );
        });
        url
    }

    #[test]
    fn the_list_comes_over_a_real_connection() {
        let l = list(&server(), "good").unwrap();
        assert_eq!(l, [ha::Listed { entity: "light.desk".into(), name: "Desk".into() }]);
        assert!(list(&server(), "bad").unwrap_err().contains("refused the token"));
    }

    #[test]
    fn a_silent_server_is_given_up() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = ws::parse_url(&format!("ws://{}/api/websocket", l.local_addr().unwrap())).unwrap();
        let (_open, wait) = mpsc::channel::<()>();
        thread::spawn(move || {
            let s = shake(l);
            // Open, and nothing said, until the test ends.
            let _ = wait.recv();
            drop(s);
        });
        let shared =
            Shared { writer: Mutex::new(None), next_id: AtomicU32::new(1), pending: Mutex::new(HashMap::new()) };
        let connect: Connect = Box::new(move || ws::connect(&url, CONNECT_LIMIT));
        let at = std::time::Instant::now();
        assert!(matches!(
            session(&connect, "good", &[], &shared, &|_| (), Duration::from_millis(300)),
            Err(End::Lost(_))
        ));
        assert!(at.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn a_refused_token_is_tried_once() {
        let tries = Arc::new(AtomicU32::new(0));
        let (tx, rx) = mpsc::channel();
        let (tx, count, url) = (Mutex::new(tx), tries.clone(), server());
        let connect: Connect = Box::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
            ws::connect(&url, CONNECT_LIMIT)
        });
        let h = start_with(connect, "bad".into(), Vec::new(), Arc::new(move |u| drop(tx.lock().unwrap().send(u))));
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(next(), Update::Disconnected(e) if e.contains("refused the token")));
        // Longer than the wait before a second try.
        thread::sleep(Duration::from_millis(1500));
        assert_eq!(tries.load(Ordering::Relaxed), 1);
        // A click still hears that it came to nothing.
        h.call("light.desk", "toggle", None);
        assert!(matches!(next(), Update::CallFailed(e) if e == "light.desk"));
    }
}
