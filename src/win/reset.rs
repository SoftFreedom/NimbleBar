//! Ways out: `--restore-taskbar` and "Reset appearance to defaults" /
//! `--reset-look` (docs/TROUBLESHOOTING.md). Both work from the command line
//! with NimbleBar running or not.

use super::util::{data_dir, settings_dir, wide};
use crate::app_dims;
use crate::lang::Said;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, MessageBoxW, PostMessageW, MB_ICONINFORMATION, MB_OK, WM_CLOSE,
};

/// Ask a running NimbleBar to quit, as its own Quit does, and wait up to
/// `ms` for it; stop it if it hasn't by then (its guard still gives the
/// Windows taskbar back). True if one was running.
pub fn close_running(ms: u32) -> bool {
    let class = wide("NimbleBar.Bar");
    let Ok(bar) = (unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) }) else { return false };
    if bar.is_invalid() {
        return false;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(bar, Some(&mut pid)) };
    if pid == std::process::id() {
        return false;
    }
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) }.ok();
    unsafe {
        let _ = PostMessageW(Some(bar), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    if let Some(p) = process {
        unsafe {
            if WaitForSingleObject(p, ms).0 != 0 {
                let _ = TerminateProcess(p, 1);
                WaitForSingleObject(p, 2000);
            }
            let _ = CloseHandle(p);
        }
    }
    true
}

/// `nimblebar.exe --restore-taskbar`: quit NimbleBar if it's running and
/// show Explorer's taskbars again.
pub fn restore_taskbar() -> i32 {
    close_running(5000);
    super::native::restore_all();
    super::space::give_back();
    super::native::broadcast_taskbar_created();
    message(t!("NimbleBar is closed and the Windows taskbar is back.\n\n\
         If it still isn't showing, restart Windows Explorer: Ctrl+Shift+Esc, \
         then Restart on Windows Explorer (docs\\TROUBLESHOOTING.md has the details)."));
    0
}

fn stamp() -> (u16, u16, u16, u16, u16, u16) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Copy `file` in the settings folder to a dated backup in the data folder, then write `new` over it (or
/// remove it when `new` is None). Returns the backup's name.
fn replace(file: &str, new: Option<String>) -> Result<Option<String>, Said> {
    let path = settings_dir().join(file);
    let Ok(old) = std::fs::read(&path) else { return Ok(None) };
    let (y, mo, d, h, mi, s) = stamp();
    let bak = crate::reset::backup_name(file, y, mo, d, h, mi, s);
    crate::files::write_atomic(data_dir().join(&bak), &old)
        .map_err(|e| said!("couldn't back up {file}: {e}", file = file, e = e))?;
    match new {
        Some(t) => {
            crate::files::write_atomic(&path, t).map_err(|e| said!("couldn't write {file}: {e}", file = file, e = e))?
        }
        None => std::fs::remove_file(&path).map_err(|e| said!("couldn't remove {file}: {e}", file = file, e = e))?,
    }
    Ok(Some(bak))
}

/// Put every look setting back to its default, backing each changed file
/// up first. NimbleBar mustn't be running (it would write its own copy
/// back). Returns the backups made.
pub fn reset_look() -> Result<Vec<String>, Said> {
    let mut backups = Vec::new();
    // A file that's there but can't be read stops the reset: resetting
    // would write it back with nothing in it.
    let text = |f: &str| crate::files::text_to_edit(settings_dir().join(f));
    let (ini, tray) = (text("nimblebar.ini")?, text("nimblebar-tray.txt")?);
    backups.extend(replace("nimblebar.ini", Some(crate::reset::reset_ini(&ini)))?);
    backups.extend(replace("nimblebar-tray.txt", Some(crate::reset::reset_tray(&tray)))?);
    backups.extend(replace(app_dims::FILE, None)?);
    Ok(backups)
}

/// `--reset-look` from the command line, with no NimbleBar running: reset,
/// and say what happened. NimbleBar then starts as usual.
pub fn reset_look_from_command_line(log_note: &mut Vec<String>) {
    match reset_look() {
        Ok(b) => {
            let saved = if b.is_empty() {
                t!("There were no settings files to change.").to_string()
            } else {
                tf!("The old settings are saved in the data folder next to nimblebar.exe as:\n{n}", n = b.join("\n"))
            };
            log_note.push(format!(
                "--reset-look: appearance reset; backups: {}",
                if b.is_empty() { "none".into() } else { b.join(", ") }
            ));
            message(&tf!("NimbleBar's appearance is back to its defaults. Pins, Home Assistant and your other settings are unchanged.\n\n{saved}", saved = saved));
        }
        Err(e) => {
            log_note.push(format!("--reset-look failed: {e}"));
            message(&tf!("NimbleBar couldn't reset its appearance: {e}", e = e));
        }
    }
}

fn message(text: &str) {
    let t = wide(text);
    let c = wide("NimbleBar");
    unsafe {
        MessageBoxW(None, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONINFORMATION);
    }
}
