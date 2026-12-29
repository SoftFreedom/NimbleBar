//! Starting and watching the guardian.
//!
//! `nimblebar-guard.exe <pid> <event>` opens this process, signals the event
//! to say it's watching, and blocks until this process exits for any reason;
//! then it shows the native taskbar again. NimbleBar hides the native taskbar
//! only after that signal arrives. If the guardian itself dies first, the
//! watcher thread here notices and NimbleBar gives the native taskbar back
//! straight away, so the user is never left without one.

use super::util::{exe_dir, post, wide, WM_APP_GUARD_LOST};
use std::os::windows::io::AsRawHandle;
use std::process::{Child, Command};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcessId, WaitForMultipleObjects};

pub const GUARD_EXE: &str = "nimblebar-guard.exe";

pub fn start() -> Result<Child, String> {
    let exe = exe_dir().join(GUARD_EXE);
    if !exe.exists() {
        return Err(format!("{} not found next to nimblebar.exe", GUARD_EXE));
    }
    let pid = unsafe { GetCurrentProcessId() };
    let name = format!("Local\\NimbleBar.GuardReady.{pid}");
    let w = wide(&name);
    let ev = unsafe { CreateEventW(None, true, false, PCWSTR(w.as_ptr())) }.map_err(|e| format!("CreateEvent: {e}"))?;
    let mut child = match Command::new(&exe).arg(pid.to_string()).arg(&name).spawn() {
        Ok(c) => c,
        Err(e) => {
            unsafe {
                let _ = CloseHandle(ev);
            }
            return Err(format!("start {}: {e}", exe.display()));
        }
    };
    let ph = HANDLE(child.as_raw_handle());
    let r = unsafe { WaitForMultipleObjects(&[ev, ph], false, 5000) };
    unsafe {
        let _ = CloseHandle(ev);
    }
    if r == WAIT_OBJECT_0 {
        Ok(child)
    } else {
        let _ = child.kill();
        Err("the guardian didn't report ready within 5 s".into())
    }
}

/// Block a small thread on the guardian's exit and tell the UI if it goes.
pub fn watch(mut child: Child) {
    let _ = std::thread::Builder::new().name("guard-watch".into()).stack_size(64 * 1024).spawn(move || {
        let _ = child.wait();
        post(WM_APP_GUARD_LOST);
    });
}
