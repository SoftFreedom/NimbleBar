//! `nimblebar-guard.exe <pid> <ready-event-name>`
//!
//! Started by `nimblebar.exe`. Waits on the main process handle; when the main
//! process exits for any reason (crash, Task Manager, update), it shows the
//! native taskbar again, asks tray apps to re-add their icons to Explorer,
//! then holds it shown for `HOLD_MS` and exits. One blocking
//! wait, no CPU while it waits.

#![cfg_attr(windows, windows_subsystem = "windows")]

/// How long after NimbleBar exits the guardian keeps re-showing Explorer's
/// taskbar if Explorer hides it again.
#[cfg(windows)]
const HOLD_MS: u32 = 30_000;

#[cfg(windows)]
fn main() {
    use nimblebar::win::{native, space};
    use windows::core::PCWSTR;
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenEventW, OpenProcess, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    let args: Vec<String> = std::env::args().skip(1).collect();
    let pid: u32 = args.first().and_then(|a| a.parse().ok()).unwrap_or(0);
    let Ok(process) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        // Nothing to watch: make sure the user has a taskbar and leave.
        native::restore_all();
        space::give_back();
        return;
    };
    if let Some(name) = args.get(1) {
        let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        if let Ok(ev) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(w.as_ptr())) } {
            unsafe {
                let _ = SetEvent(ev);
            }
        }
    }
    unsafe {
        WaitForSingleObject(process, INFINITE);
    }
    native::restore_all();
    // Windows' always-show setting, if NimbleBar had changed it and didn't
    // get to put it back. A new NimbleBar needs it as it is.
    if !hold::new_bar_running() && space::give_back() {
        hold::log("Windows' taskbar is set to always show again");
    }
    native::broadcast_taskbar_created();
    // Note in NimbleBar's log how it ended, so a crash is visible there even
    // when its own last lines were lost (0 = quit or restart; anything else
    // is a crash, 0xC0000409 or 3 being a Rust panic), and whether the
    // Windows taskbar is showing now.
    let mut code = 0u32;
    let _ = unsafe { GetExitCodeProcess(process, &mut code) };
    let shown = hold::visible();
    hold::log(&format!(
        "NimbleBar exited with code {code:#x}; the Windows taskbar was given back ({})",
        match shown {
            Some(true) => "showing",
            Some(false) => "STILL HIDDEN",
            None => "no Explorer taskbar found",
        }
    ));
    hold::hold(HOLD_MS);
}

/// Keeping Explorer's taskbar shown for a while after NimbleBar exits:
/// Explorer has hidden it again after a correct restore
/// (seen once, on a quit with Windows Start open). An `EVENT_OBJECT_HIDE` hook
/// on Explorer's process re-shows it, unless a new NimbleBar is running (a
/// restart), whose bar hides it on purpose.
#[cfg(windows)]
mod hold {
    use nimblebar::win::native;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Instant;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
    use windows::Win32::UI::WindowsAndMessaging::*;

    static RESHOWN: AtomicU32 = AtomicU32::new(0);
    thread_local!(static START: Instant = Instant::now());

    pub fn log(line: &str) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(nimblebar::win::util::data_dir().join("nimblebar.log"))
        {
            let _ = writeln!(f, "[guard] {line}");
        }
    }

    /// Whether Explorer's primary taskbar is visible; `None` if there is none.
    pub fn visible() -> Option<bool> {
        native::primary().map(|h| unsafe { IsWindowVisible(h).as_bool() })
    }

    /// A NimbleBar bar from a live process: after a restart, the new one.
    pub fn new_bar_running() -> bool {
        let class: Vec<u16> = "NimbleBar.Bar".encode_utf16().chain(Some(0)).collect();
        matches!(unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) }, Ok(h) if !h.is_invalid())
    }

    fn reshow(h: HWND, why: &str) {
        unsafe {
            let _ = ShowWindow(h, SW_SHOWNA);
        }
        RESHOWN.fetch_add(1, Ordering::Relaxed);
        let ms = START.with(|s| s.elapsed().as_millis());
        log(&format!("Explorer {why} {} ({ms} ms after the restore); shown again", native::class_of(h)));
    }

    unsafe extern "system" fn on_hide(
        _hook: HWINEVENTHOOK,
        _event: u32,
        h: HWND,
        id_object: i32,
        id_child: i32,
        _thread: u32,
        _time: u32,
    ) {
        if id_object != OBJID_WINDOW.0 || id_child != 0 || !native::is_native_tray(h) {
            return;
        }
        if new_bar_running() {
            log("a new NimbleBar is running and hid the Windows taskbar; done");
            unsafe { PostQuitMessage(0) };
            return;
        }
        reshow(h, "hid");
    }

    /// Re-show Explorer's taskbars whenever Explorer hides them in the next
    /// `ms`, then return.
    pub fn hold(ms: u32) {
        START.with(|_| ());
        if new_bar_running() {
            return;
        }
        let Some(primary) = native::primary() else { return };
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_HIDE,
                EVENT_OBJECT_HIDE,
                None,
                Some(on_hide),
                native::pid_of(primary),
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_invalid() {
            log("couldn't watch Explorer's taskbar after the restore");
            return;
        }
        // A hide that landed before the hook was in place.
        for h in native::tray_windows() {
            if !unsafe { IsWindowVisible(h).as_bool() } {
                reshow(h, "had already hidden");
            }
        }
        unsafe {
            SetTimer(None, 0, ms, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_TIMER {
                    break;
                }
                DispatchMessageW(&msg);
            }
            let _ = UnhookWinEvent(hook);
        }
        let n = RESHOWN.load(Ordering::Relaxed);
        if n > 0 {
            log(&format!(
                "held the Windows taskbar for {} s; re-showed it {n} times; showing now: {:?}",
                ms / 1000,
                visible()
            ));
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("nimblebar-guard runs on Windows only.");
}
