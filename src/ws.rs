//! The websocket client for the Home Assistant connection, and reading the
//! address people give for it.
//!
//! `ws://` is a minimal client (RFC 6455) written here rather than taken from
//! a crate, because NimbleBar needs one thing a typical sync client can't
//! give: a thread blocked reading while another thread writes, so the
//! connection costs zero wakeups between messages. `wss://` is Windows' own
//! (`win/wss.rs`), with the same property. [`connect`] picks one by the
//! address and returns a [`Reader`] and a cloneable [`Writer`] over the same
//! connection, so nothing above it needs to know which it is.

use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const OP_CONT: u8 = 0x0;
pub const OP_TEXT: u8 = 0x1;
pub const OP_BINARY: u8 = 0x2;
pub const OP_CLOSE: u8 = 0x8;
pub const OP_PING: u8 = 0x9;
pub const OP_PONG: u8 = 0xA;

/// Largest message accepted; HA's first `subscribe_entities` event for a
/// handful of entities is a few KB.
pub(crate) const MAX_MESSAGE: usize = 16 * 1024 * 1024;

/// Where Home Assistant's websocket is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsUrl {
    /// Encrypted: `wss://`.
    pub tls: bool,
    /// A name or an address; an IPv6 address without its brackets.
    pub host: String,
    pub port: u16,
    pub path: String,
}

/// Home Assistant's own port when it isn't behind anything.
const HA_PORT: u16 = 8123;
const HA_PATH: &str = "/api/websocket";

impl WsUrl {
    /// `host:port` as a URL and the `Host` header write it.
    fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

impl std::fmt::Display for WsUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}://{}{}", if self.tls { "wss" } else { "ws" }, self.authority(), self.path)
    }
}

/// Home Assistant's websocket address from what people paste: `ws://`,
/// `wss://`, the `http://` or `https://` address the browser shows (with any
/// page of it), or just a name or IP address.
///
/// - `https` and `wss` are encrypted, `http` and `ws` are not. Without either,
///   port 443 means encrypted and anything else doesn't.
/// - A port left out is the scheme's own (443 or 80), and with no scheme it is
///   Home Assistant's, 8123.
/// - The path becomes `/api/websocket`, unless it already ends in that: a
///   server that puts Home Assistant in a folder keeps its folder.
pub fn parse_url(url: &str) -> Result<WsUrl, crate::lang::Said> {
    let url = url.trim();
    let (scheme, rest) = match url.split_once("://") {
        Some((s, r)) => (Some(s.to_ascii_lowercase()), r),
        None => (None, url),
    };
    let tls = match scheme.as_deref() {
        Some("ws" | "http") => Some(false),
        Some("wss" | "https") => Some(true),
        Some(s) => {
            return Err(said!(
                "the address can't start with {s}://. Use http:// or https://, as in your browser",
                s = s
            ))
        }
        None => None,
    };
    // What a browser adds after the path says nothing about the server.
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (authority, path) = match rest.find('/') {
        Some(i) => rest.split_at(i),
        None => (rest, ""),
    };
    if authority.contains('@') {
        return Err(said!("the address can't hold a user name or password; NimbleBar signs in with the token"));
    }
    if rest.chars().any(|c| c.is_whitespace() || c.is_control() || c == '\\') {
        return Err(said!(
            "`{url}`: there is a space or another character in it that an address can't have",
            url = url
        ));
    }
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let (h, after) = v6.split_once(']').ok_or_else(|| said!("`{url}`: missing ]", url = url))?;
        if h.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(said!("`{url}`: `{h}` isn't an IPv6 address", url = url, h = h));
        }
        match after.strip_prefix(':') {
            Some(p) => (h, Some(p)),
            None if after.is_empty() => (h, None),
            None => return Err(said!("`{url}`: bad port", url = url)),
        }
    } else {
        match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        }
    };
    if host.is_empty() {
        return Err(if url.is_empty() { said!("no address") } else { said!("`{url}`: missing host", url = url) });
    }
    let port = match port {
        Some(p) => {
            Some(p.parse::<u16>().ok().filter(|p| *p != 0).ok_or_else(|| said!("`{url}`: bad port", url = url))?)
        }
        None => None,
    };
    let (tls, port) = match (tls, port) {
        (Some(tls), p) => (tls, p.unwrap_or(if tls { 443 } else { 80 })),
        (None, p) => (p == Some(443), p.unwrap_or(HA_PORT)),
    };
    let path = path.trim_end_matches('/');
    let path = if path.ends_with(HA_PATH) { path } else { HA_PATH };
    Ok(WsUrl { tls, host: host.to_string(), port, path: path.to_string() })
}

// ---------------------------------------------------------------- base64, sha1

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 20];
    for (i, x) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

pub fn accept_key(key: &str) -> String {
    base64(&sha1(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()))
}

// ------------------------------------------------------------------ handshake

pub fn handshake_request(url: &WsUrl, key: &str) -> String {
    format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\n\r\n",
        url.path,
        url.authority(),
        key
    )
}

pub fn check_handshake_response(head: &str, key: &str) -> Result<(), String> {
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap_or("");
    if status.split_whitespace().nth(1) != Some("101") {
        return Err(format!("server refused the websocket upgrade: {status}"));
    }
    let want = accept_key(key);
    let got = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("sec-websocket-accept"))
        .map(|(_, v)| v.trim());
    match got {
        Some(v) if v == want => Ok(()),
        _ => Err("bad Sec-WebSocket-Accept in the server's reply".into()),
    }
}

// --------------------------------------------------------------------- frames

/// A client frame: FIN set, payload masked as the RFC requires.
pub fn encode_frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut f = Vec::with_capacity(payload.len() + 14);
    f.push(0x80 | opcode);
    let n = payload.len();
    if n < 126 {
        f.push(0x80 | n as u8);
    } else if n <= 0xFFFF {
        f.push(0x80 | 126);
        f.extend_from_slice(&(n as u16).to_be_bytes());
    } else {
        f.push(0x80 | 127);
        f.extend_from_slice(&(n as u64).to_be_bytes());
    }
    f.extend_from_slice(&mask);
    f.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    f
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub fin: bool,
    pub opcode: u8,
    pub payload: Vec<u8>,
}

/// Decode one frame from the front of `buf`: `Ok(None)` if more bytes are
/// needed, otherwise the frame and how many bytes it used.
pub fn decode_frame(buf: &[u8]) -> Result<Option<(Frame, usize)>, String> {
    if buf.len() < 2 {
        return Ok(None);
    }
    let fin = buf[0] & 0x80 != 0;
    let opcode = buf[0] & 0x0F;
    let masked = buf[1] & 0x80 != 0;
    let mut pos = 2;
    let len = match buf[1] & 0x7F {
        126 => {
            if buf.len() < 4 {
                return Ok(None);
            }
            pos = 4;
            u16::from_be_bytes([buf[2], buf[3]]) as u64
        }
        127 => {
            if buf.len() < 10 {
                return Ok(None);
            }
            pos = 10;
            u64::from_be_bytes(buf[2..10].try_into().unwrap())
        }
        n => n as u64,
    };
    if len > MAX_MESSAGE as u64 {
        return Err(format!("frame of {len} bytes is too large"));
    }
    let len = len as usize;
    let mask = if masked {
        if buf.len() < pos + 4 {
            return Ok(None);
        }
        let m = [buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]];
        pos += 4;
        Some(m)
    } else {
        None
    };
    if buf.len() < pos + len {
        return Ok(None);
    }
    let mut payload = buf[pos..pos + len].to_vec();
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i % 4];
        }
    }
    Ok(Some((Frame { fin, opcode, payload }, pos + len)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong,
    Close,
}

/// Joins fragmented data frames; control frames pass straight through.
#[derive(Default)]
pub struct Assembler {
    opcode: u8,
    data: Vec<u8>,
    active: bool,
}

impl Assembler {
    pub fn push(&mut self, f: Frame) -> Result<Option<Msg>, String> {
        match f.opcode {
            OP_PING => return Ok(Some(Msg::Ping(f.payload))),
            OP_PONG => return Ok(Some(Msg::Pong)),
            OP_CLOSE => return Ok(Some(Msg::Close)),
            OP_TEXT | OP_BINARY => {
                if self.active {
                    return Err("new message before the last one finished".into());
                }
                self.opcode = f.opcode;
                self.data = f.payload;
                self.active = true;
            }
            OP_CONT => {
                if !self.active {
                    return Err("continuation frame with nothing to continue".into());
                }
                self.data.extend_from_slice(&f.payload);
            }
            op => return Err(format!("unknown opcode {op}")),
        }
        if self.data.len() > MAX_MESSAGE {
            return Err("message too large".into());
        }
        if !f.fin {
            return Ok(None);
        }
        self.active = false;
        let data = std::mem::take(&mut self.data);
        Ok(Some(if self.opcode == OP_TEXT {
            Msg::Text(String::from_utf8(data).map_err(|_| "text message isn't UTF-8")?)
        } else {
            Msg::Binary(data)
        }))
    }
}

// ----------------------------------------------------------------- connection

/// xorshift64 for masking keys and the handshake nonce. Masking exists to
/// stop cache poisoning through proxies; on a LAN to Home Assistant a
/// non-cryptographic source is enough.
fn next_rand(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

fn seed() -> u64 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    let local = 0u8;
    (t ^ (&local as *const u8 as u64).rotate_left(32)) | 1
}

struct WriterInner {
    stream: TcpStream,
    rng: u64,
}

/// Sends messages. Clone it freely; writes are serialised by a mutex.
#[derive(Clone)]
pub struct Writer(Out);

#[derive(Clone)]
enum Out {
    Plain(Plain),
    #[cfg(windows)]
    Tls(Arc<crate::win::wss::Conn>),
}

#[derive(Clone)]
struct Plain(Arc<Mutex<WriterInner>>);

impl Plain {
    fn send(&self, opcode: u8, payload: &[u8]) -> io::Result<()> {
        let mut w = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mask = (next_rand(&mut w.rng) as u32).to_le_bytes();
        let frame = encode_frame(opcode, payload, mask);
        w.stream.write_all(&frame)
    }
}

impl Writer {
    pub fn send_text(&self, text: &str) -> io::Result<()> {
        match &self.0 {
            Out::Plain(p) => p.send(OP_TEXT, text.as_bytes()),
            #[cfg(windows)]
            Out::Tls(c) => c.send_text(text),
        }
    }

    /// Send a websocket ping. `Ok(false)`: this connection has no way to
    /// send one (Windows' websocket keeps them to itself), so the caller
    /// sends a message of its own that the server answers.
    pub fn ping(&self) -> io::Result<bool> {
        match &self.0 {
            Out::Plain(p) => p.send(OP_PING, b"nimblebar").map(|()| true),
            #[cfg(windows)]
            Out::Tls(_) => Ok(false),
        }
    }

    /// Close the connection so a blocked [`Reader::recv`] returns.
    pub fn shutdown(&self) {
        match &self.0 {
            Out::Plain(p) => {
                let w = p.0.lock().unwrap_or_else(|e| e.into_inner());
                let _ = w.stream.shutdown(std::net::Shutdown::Both);
                // A read begun later fails now. One that already waits goes
                // on in Windows until the other side answers, which one that
                // is gone never does.
                #[cfg(windows)]
                unsafe {
                    use std::os::windows::io::AsRawSocket;
                    let _ = windows::Win32::System::IO::CancelIoEx(
                        windows::Win32::Foundation::HANDLE(w.stream.as_raw_socket() as *mut _),
                        None,
                    );
                }
            }
            #[cfg(windows)]
            Out::Tls(c) => c.close(),
        }
    }
}

pub struct Reader(In);

enum In {
    Plain(PlainReader),
    #[cfg(windows)]
    Tls(crate::win::wss::Reader),
}

impl Reader {
    /// Block until the next text message. Answers pings; returns an error on
    /// close or any protocol problem.
    pub fn recv(&mut self) -> io::Result<String> {
        match &mut self.0 {
            In::Plain(r) => r.recv(),
            #[cfg(windows)]
            In::Tls(r) => r.recv(),
        }
    }
}

struct PlainReader {
    stream: TcpStream,
    buf: Vec<u8>,
    asm: Assembler,
    writer: Plain,
}

fn bad(e: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.into())
}

impl PlainReader {
    fn recv(&mut self) -> io::Result<String> {
        loop {
            while let Some((frame, used)) = decode_frame(&self.buf).map_err(bad)? {
                self.buf.drain(..used);
                match self.asm.push(frame).map_err(bad)? {
                    Some(Msg::Text(t)) => return Ok(t),
                    Some(Msg::Ping(p)) => self.writer.send(OP_PONG, &p)?,
                    Some(Msg::Close) => {
                        let _ = self.writer.send(OP_CLOSE, &[]);
                        return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "server closed the connection"));
                    }
                    Some(Msg::Binary(_)) | Some(Msg::Pong) | None => {}
                }
            }
            let mut chunk = [0u8; 16 * 1024];
            let n = self.stream.read(&mut chunk)?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "connection closed"));
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }
}

/// Open a connection and complete the handshake. `timeout` bounds the TCP
/// connect and the handshake; after that, reads block with no timeout (the
/// caller detects dead connections by sending pings).
pub fn connect(url: &WsUrl, timeout: Duration) -> io::Result<(Reader, Writer)> {
    if !url.tls {
        let (r, w) = connect_plain(url, timeout)?;
        return Ok((Reader(In::Plain(r)), Writer(Out::Plain(w))));
    }
    #[cfg(windows)]
    {
        let (r, c) = crate::win::wss::connect(url, timeout)?;
        Ok((Reader(In::Tls(r)), Writer(Out::Tls(c))))
    }
    #[cfg(not(windows))]
    Err(io::Error::new(io::ErrorKind::Unsupported, "an encrypted connection needs Windows"))
}

/// A connection a test made itself (`win/wss.rs`).
#[cfg(all(test, windows))]
pub(crate) fn from_tls(r: crate::win::wss::Reader, c: Arc<crate::win::wss::Conn>) -> (Reader, Writer) {
    (Reader(In::Tls(r)), Writer(Out::Tls(c)))
}

fn connect_plain(url: &WsUrl, timeout: Duration) -> io::Result<(PlainReader, Plain)> {
    let addrs: Vec<_> = (url.host.as_str(), url.port).to_socket_addrs()?.collect();
    let mut last = io::Error::new(io::ErrorKind::NotFound, "host has no address");
    let mut stream = None;
    for a in addrs {
        match TcpStream::connect_timeout(&a, timeout) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last = e,
        }
    }
    let mut stream = stream.ok_or(last)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;

    let mut rng = seed();
    let mut nonce = [0u8; 16];
    nonce[..8].copy_from_slice(&next_rand(&mut rng).to_le_bytes());
    nonce[8..].copy_from_slice(&next_rand(&mut rng).to_le_bytes());
    let key = base64(&nonce);
    stream.write_all(handshake_request(url, &key).as_bytes())?;

    let mut buf = Vec::new();
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > 16 * 1024 {
            return Err(bad("handshake reply too long"));
        }
        let mut chunk = [0u8; 4096];
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed during handshake"));
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    check_handshake_response(&head, &key).map_err(bad)?;
    buf.drain(..head_end);

    stream.set_read_timeout(None)?;
    let writer = Plain(Arc::new(Mutex::new(WriterInner { stream: stream.try_clone()?, rng })));
    Ok((PlainReader { stream, buf, asm: Assembler::default(), writer: writer.clone() }, writer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_as_people_paste_them() {
        for (typed, want) in [
            // What NimbleBar's settings have always held.
            ("ws://192.168.1.20:8123/api/websocket", "ws://192.168.1.20:8123/api/websocket"),
            ("ws://ha.local", "ws://ha.local:80/api/websocket"),
            ("wss://ha.example.org/api/websocket", "wss://ha.example.org:443/api/websocket"),
            // From the browser, whatever page it was on.
            ("http://homeassistant.local:8123", "ws://homeassistant.local:8123/api/websocket"),
            ("https://ha.example.org", "wss://ha.example.org:443/api/websocket"),
            ("https://ha.example.org:8443/", "wss://ha.example.org:8443/api/websocket"),
            ("  HTTPS://ha.example.org/lovelace/0?edit=1#top ", "wss://ha.example.org:443/api/websocket"),
            ("https://ha.example.org?auth_callback=1", "wss://ha.example.org:443/api/websocket"),
            ("https://ha.example.org/api/websocket/", "wss://ha.example.org:443/api/websocket"),
            // A folder of its own behind a proxy.
            ("https://example.org/home/api/websocket", "wss://example.org:443/home/api/websocket"),
            // No scheme.
            ("homeassistant.local", "ws://homeassistant.local:8123/api/websocket"),
            ("192.168.1.20:8123/api/websocket", "ws://192.168.1.20:8123/api/websocket"),
            ("ha.example.org:443", "wss://ha.example.org:443/api/websocket"),
            ("[fe80::1]:8123", "ws://[fe80::1]:8123/api/websocket"),
            ("https://[2001:db8::5]", "wss://[2001:db8::5]:443/api/websocket"),
        ] {
            let u = parse_url(typed).unwrap();
            assert_eq!(u.to_string(), want, "{typed}");
            // What it makes reads back as itself.
            assert_eq!(parse_url(want).unwrap(), u, "{typed}");
        }
        assert_eq!(parse_url("https://[2001:db8::5]").unwrap().host, "2001:db8::5");
    }

    #[test]
    fn addresses_that_are_refused() {
        for bad in [
            "",
            "   ",
            "ws://:80/",
            "https://",
            "ftp://ha.local",
            "ha.local:port",
            "ha.local:0",
            "ha.local:70000",
            "http://me:secret@ha.local",
            "home assistant.local",
            "ha.local\r\nX: y",
            "::1",
            "[nonsense]:8123",
            "[::1]8123",
        ] {
            assert!(parse_url(bad).is_err(), "{bad:?}");
        }
        // A password pasted with the address isn't repeated into the log.
        assert!(!parse_url("http://me:secret@ha.local").unwrap_err().to_string().contains("secret"));
    }

    #[test]
    fn base64_vectors() {
        for (i, o) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(i.as_bytes()), o);
        }
    }

    #[test]
    fn sha1_vectors() {
        let hex = |b: [u8; 20]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(hex(sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        let long = vec![b'a'; 1000];
        assert_eq!(hex(sha1(&long)), "291e9a6c66994949b57ba5e650361e98fc36b1ba");
    }

    #[test]
    fn rfc6455_accept_key() {
        assert_eq!(accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        let ok = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n";
        assert!(check_handshake_response(ok, "dGhlIHNhbXBsZSBub25jZQ==").is_ok());
        assert!(check_handshake_response("HTTP/1.1 403 Forbidden\r\n\r\n", "x").is_err());
    }

    #[test]
    fn frames_round_trip_all_lengths() {
        for len in [0usize, 5, 125, 126, 65535, 65536] {
            let payload: Vec<u8> = (0..len).map(|i| i as u8).collect();
            let enc = encode_frame(OP_TEXT, &payload, [1, 2, 3, 4]);
            // Incomplete input asks for more.
            assert_eq!(decode_frame(&enc[..enc.len() - 1]).unwrap(), None);
            let (f, used) = decode_frame(&enc).unwrap().unwrap();
            assert_eq!(used, enc.len());
            assert_eq!(f, Frame { fin: true, opcode: OP_TEXT, payload });
        }
    }

    #[test]
    fn assembler_joins_fragments_around_a_ping() {
        let mut a = Assembler::default();
        let f = |fin, opcode, p: &[u8]| Frame { fin, opcode, payload: p.to_vec() };
        assert_eq!(a.push(f(false, OP_TEXT, b"he")).unwrap(), None);
        assert_eq!(a.push(f(true, OP_PING, b"x")).unwrap(), Some(Msg::Ping(b"x".to_vec())));
        assert_eq!(a.push(f(true, OP_CONT, b"llo")).unwrap(), Some(Msg::Text("hello".into())));
        assert!(a.push(f(true, OP_CONT, b"!")).is_err());
    }
}
