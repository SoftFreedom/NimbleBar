//! Windows' own HTTP client (WinHTTP): what the encrypted Home Assistant
//! connection (`wss.rs`) and the updater (`update.rs`) share. It brings TLS
//! with it, checked against Windows' certificate store, so there is no TLS
//! library in NimbleBar. `winhttp.dll` is loaded at its first use (build.rs).

use crate::lang::Said;
use crate::net_error;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::GetLastError;
use windows::Win32::Networking::WinHttp::*;

use super::util::wide;

/// A WinHTTP handle, closed when dropped.
pub(super) struct Handle(*mut c_void);

// SAFETY: WinHTTP's handles may be used from any thread (one call at a time, which
// each user here sees to).
unsafe impl Send for Handle {}

impl Handle {
    pub(super) fn new(h: *mut c_void) -> Result<Handle, u32> {
        if h.is_null() {
            Err(last_error())
        } else {
            Ok(Handle(h))
        }
    }

    pub(super) fn raw(&self) -> *mut c_void {
        self.0
    }

    pub(super) fn set_u32(&self, option: u32, value: u32) -> Result<(), u32> {
        unsafe { WinHttpSetOption(Some(self.0), option, Some(&value.to_ne_bytes())) }.map_err(|e| code(&e))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

pub(super) fn last_error() -> u32 {
    unsafe { GetLastError() }.0
}

/// The plain Windows error number in a `windows` crate error.
pub(super) fn code(e: &windows::core::Error) -> u32 {
    e.code().0 as u32 & 0xFFFF
}

pub(super) fn ms(d: Duration) -> i32 {
    d.as_millis().min(i32::MAX as u128) as i32
}

/// A session. The name is all NimbleBar says about itself.
pub(super) fn session(proxy: WINHTTP_ACCESS_TYPE, flags: u32, timeout: Duration) -> Result<Handle, u32> {
    let s = Handle::new(unsafe { WinHttpOpen(w!("NimbleBar"), proxy, PCWSTR::null(), PCWSTR::null(), flags) })?;
    let t = ms(timeout);
    unsafe { WinHttpSetTimeouts(s.raw(), t, t, t, t) }.map_err(|e| code(&e))?;
    Ok(s)
}

/// The status code of an answer.
pub(super) fn status(request: &Handle) -> Result<u32, u32> {
    let mut v = 0u32;
    let mut n = 4u32;
    unsafe {
        WinHttpQueryHeaders(
            request.raw(),
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut v as *mut u32 as *mut c_void),
            &mut n,
            std::ptr::null_mut(),
        )
    }
    .map_err(|e| code(&e))?;
    Ok(v)
}

/// Notes what was wrong with a certificate; the context is the `AtomicU32`.
unsafe extern "system" fn note_refusal(_h: *mut c_void, context: usize, what: u32, info: *mut c_void, len: u32) {
    if what == WINHTTP_CALLBACK_STATUS_SECURE_FAILURE && context != 0 && !info.is_null() && len >= 4 {
        // SAFETY: Windows gives a `u32` here (4 bytes, checked), and `context` is the
        // `AtomicU32` that `fetch` keeps until after the request is closed.
        let flags = unsafe { (info as *const u32).read_unaligned() };
        unsafe { &*(context as *const AtomicU32) }.fetch_or(flags, Ordering::Relaxed);
    }
}

/// An answer to [`get`].
pub struct Answer {
    pub status: u32,
    pub body: Vec<u8>,
}

/// Fetch `url` over HTTPS, following redirects as long as they stay on
/// HTTPS. Blocks: for a worker. `most` is the largest answer taken;
/// `progress` is given the bytes so far.
pub fn get(
    url: &str,
    accept: &str,
    timeout: Duration,
    most: usize,
    progress: &mut dyn FnMut(usize),
) -> Result<Answer, Said> {
    let rest = url.strip_prefix("https://").ok_or(said!("only https:// addresses are used"))?;
    fetch(rest, true, accept, timeout, most, progress)
}

/// [`get`] from a server in a test, on this PC and without encryption.
#[cfg(test)]
pub fn get_local(url: &str, timeout: Duration, most: usize, progress: &mut dyn FnMut(usize)) -> Result<Answer, Said> {
    let rest = url
        .strip_prefix("http://")
        .filter(|r| r.starts_with("127.0.0.1:"))
        .ok_or(Said::from("not a test server".to_string()))?;
    fetch(rest, false, "*/*", timeout, most, progress)
}

fn fetch(
    rest: &str,
    tls: bool,
    accept: &str,
    timeout: Duration,
    most: usize,
    progress: &mut dyn FnMut(usize),
) -> Result<Answer, Said> {
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().map_err(|_| said!("bad port"))?),
        None => (authority, if tls { 443 } else { 80 }),
    };
    let refused = AtomicU32::new(0);
    let words = |c: u32| net_error::words(c, refused.load(Ordering::Relaxed), host);
    // The proxy set in Windows, if there is one, as a browser would use.
    let session = session(WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, 0, timeout).map_err(words)?;
    let (host_w, path_w) = (wide(host), wide(if path.is_empty() { "/" } else { path }));
    let connect =
        Handle::new(unsafe { WinHttpConnect(session.raw(), PCWSTR(host_w.as_ptr()), port, 0) }).map_err(words)?;
    let flags = if tls { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
    let request = Handle::new(unsafe {
        WinHttpOpenRequest(
            connect.raw(),
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        )
    })
    .map_err(words)?;
    request
        .set_u32(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION)
        .map_err(words)?;
    // Windows' default too; stated, since a download depends on it.
    request
        .set_u32(WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP)
        .map_err(words)?;
    unsafe { WinHttpSetStatusCallback(request.raw(), Some(note_refusal), WINHTTP_CALLBACK_FLAG_SECURE_FAILURE, 0) };
    let header: Vec<u16> = format!("Accept: {accept}\r\n").encode_utf16().collect();
    // SAFETY: the request handle is synchronous and closed before `refused` goes, so
    // the pointer outlives every callback.
    unsafe { WinHttpSendRequest(request.raw(), Some(&header), None, 0, 0, &refused as *const AtomicU32 as usize) }
        .map_err(|e| words(code(&e)))?;
    unsafe { WinHttpReceiveResponse(request.raw(), std::ptr::null_mut()) }.map_err(|e| words(code(&e)))?;
    let status = status(&request).map_err(words)?;
    let mut body = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let mut n = 0u32;
        unsafe { WinHttpReadData(request.raw(), chunk.as_mut_ptr() as *mut c_void, chunk.len() as u32, &mut n) }
            .map_err(|e| words(code(&e)))?;
        if n == 0 {
            break;
        }
        if body.len() + n as usize > most {
            return Err(said!("the answer from {host} is larger than it should be", host = host));
        }
        body.extend_from_slice(&chunk[..n as usize]);
        progress(body.len());
    }
    Ok(Answer { status, body })
}
