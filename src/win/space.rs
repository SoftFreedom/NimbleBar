//! The strip of screen the bar sits on, when it stays on screen:
//! asking Windows to keep other windows off it, and giving it up when
//! a program fills the screen.
//!
//! Windows keeps space for its own taskbar unless that taskbar hides
//! automatically, even while NimbleBar has it hidden. So while NimbleBar
//! runs, Windows' "Automatically hide the taskbar" is on. If it was off, the
//! file [`MARK`] says so until it has been put back: by NimbleBar as it
//! quits, by the guardian after a crash, or by the next start.

use super::util::{data_dir, WM_APP_APPBAR};
use super::{native, tray};
use crate::edge::Edge;
use std::path::PathBuf;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// In the data folder while Windows' own taskbar setting is changed.
pub const MARK: &str = "nimblebar-taskbar-was-showing.txt";

fn mark() -> PathBuf {
    data_dir().join(MARK)
}

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}

fn state() -> u32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) as u32 }
}

fn set_state(s: u32) {
    let mut d = data(native::primary().unwrap_or_default());
    d.lParam = LPARAM(s as isize);
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
}

/// Whether the user has Windows' taskbar hide itself, whatever NimbleBar
/// has it set to meanwhile.
pub fn windows_autohides() -> bool {
    !mark().exists() && state() & ABS_AUTOHIDE != 0
}

/// Have Windows keep no space for its hidden taskbar. `Ok(true)` if that
/// took changing its setting.
pub fn borrow() -> Result<bool, String> {
    let s = state();
    if native::primary().is_none() || s & ABS_AUTOHIDE != 0 {
        return Ok(false);
    }
    // Written first: with no note of how it was, nothing could put it back.
    crate::files::write_atomic(
        mark(),
        "While NimbleBar runs, Windows' own taskbar is set to hide automatically.\r\n\
         It was set to always show; this file reminds NimbleBar to put that back.\r\n",
    )
    .map_err(|e| format!("couldn't write {MARK}: {e}"))?;
    set_state(s | ABS_AUTOHIDE);
    Ok(true)
}

/// Put Windows' setting back if [`borrow`] changed it. True if it did.
pub fn give_back() -> bool {
    if !mark().exists() || native::primary().is_none() {
        return false;
    }
    set_state(state() & !ABS_AUTOHIDE);
    if state() & ABS_AUTOHIDE != 0 {
        // Not taken: the file stays, for the next start or quit.
        return false;
    }
    let _ = std::fs::remove_file(mark());
    true
}

/// Register `bar` with Windows, to hear about full-screen programs. It
/// keeps no space until [`reserve`].
pub fn register(bar: HWND) {
    let mut d = data(bar);
    d.uCallbackMessage = WM_APP_APPBAR;
    unsafe { SHAppBarMessage(ABM_NEW, &mut d) };
}

pub fn unregister(bar: HWND) {
    unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(bar)) };
}

/// The area Windows lets windows fill on the monitor at `mon`.
fn work_area(mon: &RECT) -> RECT {
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromRect(mon, MONITOR_DEFAULTTONEAREST), &mut mi);
        mi.rcWork
    }
}

/// Keep the `thick` pixels of `mon` along `edge` for `bar`. True once Windows
/// does, and exactly that much. A bar that kept another edge gives it up:
/// Windows holds one strip for each window.
pub fn reserve(bar: HWND, mon: &RECT, edge: Edge, thick: i32) -> bool {
    let strip = edge.strip((*mon).into(), thick);
    if edge.is_kept(work_area(mon).into(), strip) {
        return true;
    }
    register(bar);
    let mut d = data(bar);
    d.uEdge = match edge {
        Edge::Bottom => ABE_BOTTOM,
        Edge::Top => ABE_TOP,
        Edge::Left => ABE_LEFT,
        Edge::Right => ABE_RIGHT,
    };
    d.rc = strip.into();
    tray::behind_explorer(|| unsafe { SHAppBarMessage(ABM_SETPOS, &mut d) });
    edge.is_kept(work_area(mon).into(), strip)
}

struct Search {
    mon: HMONITOR,
    full: bool,
}

unsafe extern "system" fn front(h: HWND, lp: LPARAM) -> BOOL {
    let s = unsafe { &mut *(lp.0 as *mut Search) };
    unsafe {
        if !IsWindowVisible(h).as_bool()
            || IsIconic(h).as_bool()
            || MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) != s.mon
        {
            return BOOL(1);
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0) != 0
            || native::pid_of(h) == GetCurrentProcessId()
        {
            return BOOL(1);
        }
        // Windows' own layers (Start, search, Task View) can be as big as
        // the screen; the desktop always is.
        let class = native::class_of(h);
        if matches!(
            class.as_str(),
            "Progman"
                | "WorkerW"
                | "Windows.UI.Core.CoreWindow"
                | "XamlExplorerHostIslandWindow"
                | "MultitaskingViewFrame"
                | "ForegroundStaging"
        ) || class.starts_with("Shell_")
        {
            return BOOL(1);
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        if cloaked != 0 {
            return BOOL(1);
        }
        s.full = fills(h, s.mon);
        // A small window kept on top (a picture-in-picture video, an
        // overlay) doesn't say what's under it.
        BOOL((!s.full && ex & WS_EX_TOPMOST.0 != 0) as i32)
    }
}

/// Whether `h` covers all of `mon`, and not only as an ordinary maximised
/// window, whose frame reaches past the edges but which has a title bar.
fn fills(h: HWND, mon: HMONITOR) -> bool {
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut r = RECT::default();
        if !GetMonitorInfoW(mon, &mut mi).as_bool() || GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        let m = mi.rcMonitor;
        let titled = IsZoomed(h).as_bool() && GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom && !titled
    }
}

/// Whether the front window on the monitor at `mon` fills the screen: a
/// video, a game, a slide show. It needn't have the keyboard, so a video
/// stays uncovered while the user works on another monitor.
pub fn filled(mon: &RECT) -> bool {
    let mut s = Search { mon: unsafe { MonitorFromRect(mon, MONITOR_DEFAULTTONEAREST) }, full: false };
    unsafe {
        let _ = EnumWindows(Some(front), LPARAM(&mut s as *mut _ as isize));
    }
    s.full
}
