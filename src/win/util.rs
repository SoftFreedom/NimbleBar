//! Small Win32 helpers shared by the rest of `win`.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// `WM_MOUSELEAVE` lives in the Controls bindings; defined here to avoid that feature.
pub const WM_MOUSELEAVE: u32 = 0x02A3;

pub const WM_APP_HA: u32 = WM_APP + 1;
pub const WM_APP_APPBAR: u32 = WM_APP + 2;
pub const WM_APP_REHIDE: u32 = WM_APP + 3;
pub const WM_APP_GUARD_LOST: u32 = WM_APP + 4;
pub const WM_APP_AUDIO: u32 = WM_APP + 5;
pub const WM_APP_RADIO: u32 = WM_APP + 6;
pub const WM_APP_TRAY: u32 = WM_APP + 7;
pub const WM_APP_ICON: u32 = WM_APP + 8;
pub const WM_APP_TASKS: u32 = WM_APP + 9;
pub const WM_APP_BT: u32 = WM_APP + 10;
pub const WM_APP_FOREGROUND: u32 = WM_APP + 11;
/// The settings window saved: restart so everything takes effect.
pub const WM_APP_RESTART: u32 = WM_APP + 12;
/// Boxed `Rgb`: preview a bar colour from the settings window.
pub const WM_APP_PREVIEW_COLOR: u32 = WM_APP + 13;
/// Sent to the settings window when writing the file failed.
pub const WM_APP_SETTINGS_FAILED: u32 = WM_APP + 14;
/// Open the settings window.
pub const WM_APP_OPEN_SETTINGS: u32 = WM_APP + 15;
/// Boxed `Vec<(String, u8)>`: battery levels Windows reports.
pub const WM_APP_BATTERY: u32 = WM_APP + 16;
/// A custom tray icon's image file was read: `(String, Option<image::Image>)`.
pub const WM_APP_IMAGE: u32 = WM_APP + 17;
/// AirPods' levels changed, or a line to log: `airpods::Update`.
pub const WM_APP_AIRPODS: u32 = WM_APP + 18;
/// Windows' own taskbar pins folder changed: `native_pins::Update`.
pub const WM_APP_NATIVE_PINS: u32 = WM_APP + 19;
/// The Start menu's apps or an icon arrived: `start::Msg`.
pub const WM_APP_START: u32 = WM_APP + 20;
/// Open or close NimbleBar's Start menu (Start button, Windows key).
pub const WM_APP_START_TOGGLE: u32 = WM_APP + 21;
/// Close it (it lost the foreground).
pub const WM_APP_START_CLOSE: u32 = WM_APP + 22;
/// Win+number: wParam is the button index, plus 0x100 with Shift.
pub const WM_APP_WIN_NUMBER: u32 = WM_APP + 23;
/// What's playing changed: `Option<media::NowPlaying>`.
pub const WM_APP_MEDIA: u32 = WM_APP + 24;
/// A Hue bridge's update (boxed `ha_client::Update`), as `WM_APP_HA`.
pub const WM_APP_HUE: u32 = WM_APP + 25;
/// Run a boxed closure on the UI thread (workers finishing for the settings
/// window: Hue pairing and the bridge search).
pub const WM_APP_RUN: u32 = WM_APP + 26;
/// The Wi-Fi worker's networks (boxed `wifi::State`).
pub const WM_APP_WIFI: u32 = WM_APP + 27;
/// The camera came into use (wParam 1) or went out of it (0).
pub const WM_APP_CAMERA: u32 = WM_APP + 28;
/// Output levels for the volume panel's meters (boxed `audio::Peaks`).
pub const WM_APP_PEAKS: u32 = WM_APP + 29;
/// The `live-values` folder's values (boxed `HashMap<String, String>`).
pub const WM_APP_VALUES: u32 = WM_APP + 30;
/// System values for live icons (boxed `HashMap<String, String>`).
pub const WM_APP_SYSVALS: u32 = WM_APP + 31;
/// An app's badge or progress for its button (boxed `taskband::Msg`).
pub const WM_APP_BUTTON: u32 = WM_APP + 32;
/// An app's jump list, for its menu (boxed `jumps::Msg`).
pub const WM_APP_JUMPS: u32 = WM_APP + 33;
/// What the PC is online through (boxed `net::Status`).
pub const WM_APP_NET: u32 = WM_APP + 34;
/// The keyboard is wanted on the bar: wParam is a `keys::To`.
pub const WM_APP_KEYS: u32 = WM_APP + 35;

/// The log, for places that run outside the `App` (window procedures).
pub static LOG: std::sync::OnceLock<crate::log::Logger> = std::sync::OnceLock::new();

/// Log a diagnostic line at most `limit` times per `counter`.
pub fn log_limited(counter: &std::sync::atomic::AtomicU32, limit: u32, msg: impl FnOnce() -> String) {
    if counter.fetch_add(1, Ordering::Relaxed) < limit {
        if let Some(l) = LOG.get() {
            l.info(msg());
        }
    }
}

/// The bar window, for threads and callbacks that post to it.
pub static BAR_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

pub fn hwnd(v: isize) -> HWND {
    HWND(v as *mut c_void)
}

pub fn hval(h: HWND) -> isize {
    h.0 as isize
}

pub fn bar() -> HWND {
    hwnd(BAR_HWND.load(Ordering::Acquire))
}

/// Signed client coordinates packed in an `LPARAM`.
pub fn lp_point(lp: LPARAM) -> (i32, i32) {
    let v = lp.0 as u32;
    ((v & 0xFFFF) as u16 as i16 as i32, (v >> 16) as u16 as i16 as i32)
}

impl From<RECT> for crate::edge::Rect {
    fn from(r: RECT) -> Self {
        crate::edge::Rect::new(r.left, r.top, r.right, r.bottom)
    }
}

impl From<crate::edge::Rect> for RECT {
    fn from(r: crate::edge::Rect) -> Self {
        RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}

pub fn pt_in(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub fn point(x: i32, y: i32) -> POINT {
    POINT { x, y }
}

/// Held by a test that is the bar others post to.
#[cfg(test)]
pub static ONE_BAR: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Hand `value` to the UI thread. Freed there by [`take_box`]; freed here if
/// the post fails (the window is gone).
pub fn post_box<T>(msg: u32, value: T) {
    let b = Box::into_raw(Box::new(value));
    let bar = bar();
    let ok = !bar.is_invalid() && unsafe { PostMessageW(Some(bar), msg, WPARAM(0), LPARAM(b as isize)) }.is_ok();
    if !ok {
        // SAFETY: `b` came from `Box::into_raw` above, and no message carries it.
        drop(unsafe { Box::from_raw(b) });
    }
}

/// # Safety
/// `lp` must come from [`post_box`] with the same `T`, taken once.
pub unsafe fn take_box<T>(lp: LPARAM) -> Box<T> {
    // SAFETY: by this function's contract, `lp` is a `Box<T>` that nobody else
    // has.
    unsafe { Box::from_raw(lp.0 as *mut T) }
}

/// Post `msg` with a wParam to the bar.
pub fn post_wp(msg: u32, wp: usize) {
    let bar = bar();
    if !bar.is_invalid() {
        let _ = unsafe { PostMessageW(Some(bar), msg, WPARAM(wp), LPARAM(0)) };
    }
}

pub fn post(msg: u32) {
    let bar = bar();
    if !bar.is_invalid() {
        let _ = unsafe { PostMessageW(Some(bar), msg, WPARAM(0), LPARAM(0)) };
    }
}

pub fn now_us() -> f64 {
    let mut c = 0i64;
    let mut f = 1i64;
    unsafe {
        let _ = QueryPerformanceCounter(&mut c);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    c as f64 * 1_000_000.0 / f as f64
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(|| PathBuf::from("."))
}

/// The folder of files a person may edit or copy: the settings file, pin
/// sets and their shortcuts, icons, live values. Paths in the settings that
/// aren't whole start from here.
pub fn settings_dir() -> PathBuf {
    exe_dir().join(crate::files::SETTINGS_DIR)
}

/// The folder of what NimbleBar remembers by itself: the log, last known
/// values, earlier versions of the settings, and the smart home keys, kept
/// apart so that the settings folder can be shared without them.
pub fn data_dir() -> PathBuf {
    exe_dir().join(crate::files::DATA_DIR)
}

/// Scale a size in device-independent pixels to the monitor's DPI.
pub fn px(dip: i32, dpi: u32) -> i32 {
    (dip as i64 * dpi as i64 / 96) as i32
}
