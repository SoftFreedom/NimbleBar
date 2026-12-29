//! `wss://` through Windows' own websocket client (WinHTTP), behind the
//! reader and writer of `ws.rs`.
//!
//! The handle is asynchronous although both users of it simply wait, for one
//! reason: a connection must be closable while the reader waits on it, and
//! WinHTTP allows that only for an asynchronous handle. The reader blocks on
//! a condition variable until Windows calls back, so nothing runs between
//! messages. One send and one receive may be under way at once; `Conn` lets
//! no second send start before the first has finished.
//!
//! Everything Windows writes to or reads from lives in [`Shared`], which
//! each handle's context keeps alive until Windows says it is done with that
//! handle (`HANDLE_CLOSING`, always the last callback).

use super::util::wide;
use super::winhttp::{self, code, Handle};
use crate::net_error;
use crate::ws::{WsUrl, MAX_MESSAGE};
use std::ffi::c_void;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

const CHUNK: usize = 16 * 1024;
/// How long one message may take to go out.
const SEND_LIMIT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct State {
    /// The step of the handshake that finished.
    step: Option<Result<(), u32>>,
    /// What Windows found wrong with the certificate.
    refused: u32,
    received: Option<Result<(usize, WINHTTP_WEB_SOCKET_BUFFER_TYPE), u32>>,
    sent: Option<Result<(), u32>>,
    /// The message being sent; Windows reads it until `sent` is set.
    sending: Vec<u8>,
    closed: bool,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    /// Windows writes here from the start of a receive to its callback, and
    /// only then does the reader look.
    buffer: Box<[std::cell::UnsafeCell<u8>]>,
}

// SAFETY: only `buffer` keeps these from being automatic. Windows alone
// writes to it, between the start of a receive and its callback; the one
// `Reader` looks only after that callback, which the state lock orders.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Wait until `take` finds something, the connection is closed (`None`)
    /// or `until` passes (`Some(Err(timeout))`).
    fn wait<T>(
        &self,
        until: Option<Instant>,
        take: impl Fn(&mut State) -> Option<Result<T, u32>>,
    ) -> Option<Result<T, u32>> {
        let mut s = self.lock();
        loop {
            if s.closed {
                return None;
            }
            if let Some(r) = take(&mut s) {
                return Some(r);
            }
            s = match until {
                None => self.changed.wait(s).unwrap_or_else(|e| e.into_inner()),
                Some(t) => {
                    let left = t.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Some(Err(ERROR_WINHTTP_TIMEOUT));
                    }
                    self.changed.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0
                }
            };
        }
    }
}

/// Runs on a thread of Windows' choosing, sometimes inside the call that
/// started the operation. It takes only the state lock, which is never held
/// across a WinHTTP call.
unsafe extern "system" fn on_status(_h: *mut c_void, context: usize, what: u32, info: *mut c_void, len: u32) {
    if context == 0 {
        return;
    }
    let shared = context as *const Shared;
    if what == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING {
        // The last callback for this handle: give up its share.
        // SAFETY: `context` is the `Arc` that `watch` gave to this handle, and this
        // is the last callback it gets, so the share is given back once.
        drop(unsafe { Arc::from_raw(shared) });
        return;
    }
    // SAFETY: the handle isn't closed yet, so its share still keeps this alive.
    let shared = unsafe { &*shared };
    let mut s = shared.lock();
    // SAFETY: for each of these events `info` is the structure read here, by
    // WinHTTP's documentation; a null one is left alone, and they are read
    // unaligned.
    match what {
        WINHTTP_CALLBACK_STATUS_SECURE_FAILURE if len >= 4 && !info.is_null() => {
            s.refused |= unsafe { (info as *const u32).read_unaligned() };
        }
        WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE | WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE => {
            s.step = Some(Ok(()))
        }
        WINHTTP_CALLBACK_STATUS_READ_COMPLETE if !info.is_null() => {
            let r = unsafe { (info as *const WINHTTP_WEB_SOCKET_STATUS).read_unaligned() };
            s.received = Some(Ok((r.dwBytesTransferred as usize, r.eBufferType)));
        }
        WINHTTP_CALLBACK_STATUS_WRITE_COMPLETE => s.sent = Some(Ok(())),
        WINHTTP_CALLBACK_STATUS_REQUEST_ERROR if !info.is_null() => {
            // A websocket's error says which of the two it belongs to.
            if len as usize >= std::mem::size_of::<WINHTTP_WEB_SOCKET_ASYNC_RESULT>() {
                let r = unsafe { (info as *const WINHTTP_WEB_SOCKET_ASYNC_RESULT).read_unaligned() };
                let e = r.AsyncResult.dwError;
                if r.Operation == WINHTTP_WEB_SOCKET_SEND_OPERATION {
                    s.sent = Some(Err(e));
                } else {
                    s.received = Some(Err(e));
                }
            } else {
                let r = unsafe { (info as *const WINHTTP_ASYNC_RESULT).read_unaligned() };
                s.step = Some(Err(r.dwError));
            }
        }
        _ => return,
    }
    drop(s);
    shared.changed.notify_all();
}

/// Have Windows report on `h` to `shared`, which it then keeps alive.
fn watch(h: &Handle, shared: &Arc<Shared>) -> Result<(), u32> {
    let context = Arc::into_raw(shared.clone());
    let set = unsafe {
        WinHttpSetOption(Some(h.raw()), WINHTTP_OPTION_CONTEXT_VALUE, Some(&(context as usize).to_ne_bytes()))
    };
    if let Err(e) = set {
        // Windows never got it.
        // SAFETY: `context` came from `Arc::into_raw` above, and Windows didn't take
        // it.
        drop(unsafe { Arc::from_raw(context) });
        return Err(code(&e));
    }
    // From here `HANDLE_CLOSING` gives the share back. (Should setting the
    // callback fail, the share is leaked: never freed too early.)
    unsafe { WinHttpSetStatusCallback(h.raw(), Some(on_status), WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0) };
    Ok(())
}

/// The handles, the websocket first: closed in this order.
struct Handles {
    socket: Handle,
    _connect: Handle,
    _session: Handle,
}

/// One open connection.
pub struct Conn {
    /// Held for each call on the handles, so none is closed under a call.
    /// `None` once closed.
    handles: Mutex<Option<Handles>>,
    /// Held for a whole message: sends don't overlap.
    turn: Mutex<()>,
    shared: Arc<Shared>,
    host: String,
}

fn failed(code: u32, refused: u32, host: &str) -> io::Error {
    let kind = if code == ERROR_WINHTTP_TIMEOUT { io::ErrorKind::TimedOut } else { io::ErrorKind::Other };
    io::Error::new(kind, net_error::words(code, refused, host))
}

fn gone() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionAborted, said!("connection closed"))
}

impl Conn {
    fn handles(&self) -> MutexGuard<'_, Option<Handles>> {
        self.handles.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn send_text(&self, text: &str) -> io::Result<()> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        // Moving the vector into the state leaves its bytes where they are.
        let bytes = text.as_bytes().to_vec();
        let (at, len) = (bytes.as_ptr(), bytes.len());
        {
            let mut s = self.shared.lock();
            if s.closed {
                // Windows may still be reading the message before this one.
                return Err(gone());
            }
            s.sent = None;
            s.sending = bytes;
        }
        {
            let h = self.handles();
            let Some(h) = h.as_ref() else { return Err(gone()) };
            // SAFETY: `at` and `len` are the bytes now in `sending`, which stay until the
            // send has ended (`sent` is set) or the handle is closed.
            let r = unsafe {
                WinHttpWebSocketSend(
                    h.socket.raw(),
                    WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE,
                    Some(std::slice::from_raw_parts(at, len)),
                )
            };
            if r != 0 {
                return Err(failed(r, 0, &self.host));
            }
        }
        match self.shared.wait(Some(Instant::now() + SEND_LIMIT), |s| s.sent.take()) {
            Some(Ok(())) => {
                self.shared.lock().sending = Vec::new();
                Ok(())
            }
            Some(Err(e)) => {
                // Windows may still be reading the message: closing ends
                // that, and the message stays until it has.
                self.close();
                Err(failed(e, 0, &self.host))
            }
            None => Err(gone()),
        }
    }

    /// Close it from any thread; a waiting [`Reader::recv`] returns.
    pub fn close(&self) {
        let handles = self.handles().take();
        self.shared.lock().closed = true;
        self.shared.changed.notify_all();
        drop(handles);
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct Reader(Arc<Conn>);

impl Reader {
    /// Block until the next text message. Windows answers pings itself.
    pub fn recv(&mut self) -> io::Result<String> {
        let c = &self.0;
        let mut message = Vec::new();
        loop {
            c.shared.lock().received = None;
            {
                let h = c.handles();
                let Some(h) = h.as_ref() else { return Err(gone()) };
                let b = &c.shared.buffer;
                // The two results are given to the callback instead.
                // SAFETY: the buffer belongs to `shared`, which the handle keeps alive, and
                // one receive runs at a time (`&mut self`).
                let r = unsafe {
                    WinHttpWebSocketReceive(
                        h.socket.raw(),
                        b.as_ptr() as *mut c_void,
                        b.len() as u32,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                    )
                };
                if r != 0 {
                    return Err(failed(r, 0, &c.host));
                }
            }
            let (n, kind) = match c.shared.wait(None, |s| s.received.take()) {
                Some(Ok(r)) => r,
                Some(Err(e)) => return Err(failed(e, 0, &c.host)),
                None => return Err(gone()),
            };
            if kind == WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, said!("server closed the connection")));
            }
            if message.len() + n > MAX_MESSAGE {
                return Err(io::Error::new(io::ErrorKind::InvalidData, said!("message too large")));
            }
            // Only messages of text matter; a binary one is read and dropped.
            let text = kind == WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE
                || kind == WINHTTP_WEB_SOCKET_UTF8_FRAGMENT_BUFFER_TYPE;
            if text {
                let n = n.min(c.shared.buffer.len());
                // SAFETY: no receive is under way now, so the buffer is ours to
                // read, and `n` is no more than its length.
                message
                    .extend_from_slice(unsafe { std::slice::from_raw_parts(c.shared.buffer.as_ptr() as *const u8, n) });
            }
            if kind == WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE {
                return String::from_utf8(message)
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, said!("text message isn't UTF-8")));
            }
        }
    }
}

/// Connect and complete the handshake. `timeout` bounds each step (finding
/// the name, connecting, TLS and the answer) and three times it the whole;
/// after that a read waits for as long as it takes.
pub fn connect(url: &WsUrl, timeout: Duration) -> io::Result<(Reader, Arc<Conn>)> {
    connect_with(url, timeout, &|_| Ok(()))
}

/// `prepare` has the request just before it is sent. Only the tests use it.
fn connect_with(
    url: &WsUrl,
    timeout: Duration,
    prepare: &dyn Fn(&Handle) -> Result<(), u32>,
) -> io::Result<(Reader, Arc<Conn>)> {
    let host = url.host.as_str();
    let shared = Arc::new(Shared {
        state: Mutex::new(State::default()),
        changed: Condvar::new(),
        buffer: (0..CHUNK).map(|_| std::cell::UnsafeCell::new(0)).collect(),
    });
    let until = Instant::now() + timeout * 3;
    let words = |c: u32| failed(c, shared.lock().refused, host);
    let step = || shared.wait(Some(until), |s| s.step.take()).unwrap_or(Err(ERROR_WINHTTP_OPERATION_CANCELLED));

    // No proxy, as for `ws://`: straight to the address given.
    let session = winhttp::session(WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_ASYNC, timeout).map_err(words)?;
    let host_w = if host.contains(':') { wide(&format!("[{host}]")) } else { wide(host) };
    let path_w = wide(&url.path);
    let connect =
        Handle::new(unsafe { WinHttpConnect(session.raw(), PCWSTR(host_w.as_ptr()), url.port, 0) }).map_err(words)?;
    let request = Handle::new(unsafe {
        WinHttpOpenRequest(
            connect.raw(),
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    })
    .map_err(words)?;
    watch(&request, &shared).map_err(words)?;
    unsafe { WinHttpSetOption(Some(request.raw()), WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, None) }
        .map_err(|e| words(code(&e)))?;
    // The token goes to the address that was typed and nowhere it points on
    // to, and Windows doesn't offer the user's own sign-in to anyone.
    request
        .set_u32(
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION,
        )
        .map_err(words)?;
    prepare(&request).map_err(words)?;

    let context = Arc::as_ptr(&shared) as usize;
    unsafe { WinHttpSendRequest(request.raw(), None, None, 0, 0, context) }.map_err(|e| words(code(&e)))?;
    step().map_err(words)?;
    unsafe { WinHttpReceiveResponse(request.raw(), std::ptr::null_mut()) }.map_err(|e| words(code(&e)))?;
    step().map_err(words)?;
    let status = winhttp::status(&request).map_err(words)?;
    if status != 101 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            said!(
                "{host} refused the websocket connection (HTTP {status}); is this Home Assistant's address?",
                host = host,
                status = status
            ),
        ));
    }
    // Silence is normal: no limit on a read. The websocket takes this over
    // from the request.
    request.set_u32(WINHTTP_OPTION_RECEIVE_TIMEOUT, 0).map_err(words)?;
    let socket = Handle::new(unsafe { WinHttpWebSocketCompleteUpgrade(request.raw(), None) }).map_err(words)?;
    watch(&socket, &shared).map_err(words)?;
    drop(request);
    // Nor keep-alive packets of Windows' own (every 30 seconds unless told
    // otherwise; this is the longest it takes, 49 days). The clock's tick
    // sends a ping instead.
    socket.set_u32(WINHTTP_OPTION_WEB_SOCKET_KEEPALIVE_INTERVAL, u32::MAX).map_err(words)?;

    let conn = Arc::new(Conn {
        handles: Mutex::new(Some(Handles { socket, _connect: connect, _session: session })),
        turn: Mutex::new(()),
        shared: shared.clone(),
        host: host.to_string(),
    });
    Ok((Reader(conn.clone()), conn))
}

/// These need `dev/wss-test-server.py` running (it says how to start them):
/// a stand-in for Home Assistant behind TLS, with a certificate of its own.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ha_client::{self, Update};
    use crate::ws::{parse_url, Writer};
    use std::sync::mpsc;

    fn port() -> u16 {
        std::env::var("NIMBLEBAR_TEST_WSS").expect("NIMBLEBAR_TEST_WSS holds the test server's port").parse().unwrap()
    }

    fn local() -> WsUrl {
        parse_url(&format!("https://localhost:{}", port())).unwrap()
    }

    /// Accept the test server's own issuer, and nothing else that is wrong.
    /// It exists only in tests: the program has no way to do this.
    fn trusting(url: &WsUrl) -> (crate::ws::Reader, Writer) {
        let (r, c) = connect_with(url, Duration::from_secs(5), &|h| {
            h.set_u32(WINHTTP_OPTION_SECURITY_FLAGS, SECURITY_FLAG_IGNORE_UNKNOWN_CA)
        })
        .unwrap();
        crate::ws::from_tls(r, c)
    }

    #[test]
    #[ignore = "needs dev/wss-test-server.py"]
    fn a_certificate_windows_doesnt_know_is_refused() {
        let e = ha_client::list(&local(), "good").unwrap_err();
        assert!(e.contains("self-signed"), "{e}");
        let other = parse_url(&format!("https://127.0.0.1:{}", port())).unwrap();
        let e = ha_client::list(&other, "good").unwrap_err();
        assert!(e.contains("self-signed") && e.contains("another name"), "{e}");
    }

    /// Sign in, subscribe, call a service, a long message, an answered ping.
    #[test]
    #[ignore = "needs dev/wss-test-server.py"]
    fn a_whole_session() {
        assert_eq!(ha_client::list_over(trusting(&local()), "good").unwrap().len(), 5000);
        assert!(ha_client::list_over(trusting(&local()), "bad").unwrap_err().contains("refused the token"));
        let (tx, rx) = mpsc::channel();
        let url = local();
        let h = ha_client::start_with(
            Box::new(move || Ok(trusting(&url))),
            "good".into(),
            vec!["light.desk".into()],
            Arc::new(move |u| {
                let _ = tx.send(u);
            }),
        );
        let next = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let state = |u: Update| match u {
            Update::States(c) => c[0].state.clone().unwrap(),
            other => panic!("{other:?}"),
        };
        assert!(matches!(next(), Update::Connected));
        assert_eq!(state(next()), "off");
        // Sent while the reader waits in a receive.
        h.call("light.desk", "toggle", None);
        assert_eq!(state(next()), "on");
        // The server answers Home Assistant's ping, then reports it.
        h.ping();
        assert_eq!(state(next()), "pinged");
        // It drops the connection: noticed, and made again.
        h.call("light.desk", "drop", None);
        assert!(matches!(next(), Update::Disconnected(_)));
        assert!(matches!(next(), Update::Connected));
    }

    #[test]
    #[ignore = "needs dev/wss-test-server.py"]
    fn closing_wakes_a_waiting_reader() {
        for _ in 0..50 {
            let (mut r, w) = trusting(&local());
            assert!(r.recv().unwrap().contains("auth_required"));
            let t = std::thread::spawn(move || r.recv());
            std::thread::sleep(Duration::from_millis(5));
            w.shutdown();
            assert!(t.join().unwrap().is_err());
            assert!(w.send_text("late").is_err());
        }
    }

    /// Over a minute of silence: longer than Windows' own limit on a read
    /// and its keep-alive, both 30 seconds. The server counts what it gets.
    #[test]
    #[ignore = "needs dev/wss-test-server.py, and takes 65 seconds"]
    fn silence_is_left_alone() {
        let (mut r, w) = trusting(&local());
        assert!(r.recv().unwrap().contains("auth_required"));
        w.send_text("quiet 65").unwrap();
        assert_eq!(r.recv().unwrap(), "frames while quiet: 0");
    }

    /// Real certificates, good and bad, on public test servers.
    #[test]
    #[ignore = "needs the internet"]
    fn public_servers() {
        let at = |host: &str, path: &str| WsUrl { tls: true, host: host.into(), port: 443, path: path.into() };
        let (mut r, w) = crate::ws::connect(&at("ws.postman-echo.com", "/raw"), Duration::from_secs(10)).unwrap();
        w.send_text("hello").unwrap();
        assert_eq!(r.recv().unwrap(), "hello");
        for (host, why) in [
            ("expired.badssl.com", "expired"),
            ("wrong.host.badssl.com", "another name"),
            ("self-signed.badssl.com", "self-signed"),
            ("untrusted-root.badssl.com", "doesn't know who issued it"),
        ] {
            let e = crate::ws::connect(&at(host, "/"), Duration::from_secs(10)).err().unwrap().to_string();
            assert!(e.contains(why), "{host}: {e}");
        }
        // A good certificate, and no websocket behind it.
        let e = crate::ws::connect(&at("badssl.com", "/"), Duration::from_secs(10)).err().unwrap().to_string();
        assert!(e.contains("HTTP 200"), "{e}");
        // Plain HTTP on the port.
        let mut plain = at("neverssl.com", "/");
        plain.port = 80;
        let e = crate::ws::connect(&plain, Duration::from_secs(10)).err().unwrap().to_string();
        assert!(e.contains("may not use https"), "{e}");
    }
}
