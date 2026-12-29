//! `nimblebar.exe --close-for-setup`: what the installer and uninstaller
//! (`dev\installer.iss`) run before they replace or delete the programs.
//!
//! It quits the NimbleBar that runs from this same folder, gives Windows'
//! taskbar back, and then ends the guardian too: that would otherwise stay
//! for 30 seconds, and its file couldn't be deleted. For the few seconds
//! that matter this does the guardian's job. A NimbleBar running from
//! another folder is left alone.

use super::util::{exe_dir, from_wide, wide};
use super::{native, reset, space};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};

/// The program a process runs.
fn program(process: HANDLE) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n) }.ok()?;
    Some(from_wide(&buf[..n as usize]).into())
}

/// Whether `program` is in `folder` or below it (an update moves the
/// programs it replaces into a folder of its own while they run).
fn inside(program: &Path, folder: &Path) -> bool {
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    lower(program).starts_with(lower(folder))
}

/// The guardians that run from `folder`.
fn guardians(folder: &Path) -> Vec<HANDLE> {
    let mut out = Vec::new();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut e).is_ok();
        while more {
            if from_wide(&e.szExeFile).eq_ignore_ascii_case(super::guard::GUARD_EXE) {
                if let Ok(p) = OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
                    false,
                    e.th32ProcessID,
                ) {
                    if program(p).is_some_and(|x| inside(&x, folder)) {
                        out.push(p);
                    } else {
                        let _ = CloseHandle(p);
                    }
                }
            }
            more = Process32NextW(list, &mut e).is_ok();
        }
        let _ = CloseHandle(list);
    }
    out
}

/// Whether the bar that is on screen now runs from `folder`.
fn ours_is_running(folder: &Path) -> bool {
    let class = wide("NimbleBar.Bar");
    let Ok(bar) = (unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) }) else { return false };
    let Ok(p) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, native::pid_of(bar)) }) else {
        return false;
    };
    let ours = program(p).is_some_and(|x| inside(&x, folder));
    unsafe {
        let _ = CloseHandle(p);
    }
    ours
}

pub fn close() -> i32 {
    let folder = exe_dir();
    let running = ours_is_running(&folder);
    if running {
        reset::close_running(5000);
    }
    let guardians = guardians(&folder);
    if running || !guardians.is_empty() {
        // The guardian has shown the taskbar by now, or is about to. Explorer
        // may hide it once more in the first moments.
        for _ in 0..30 {
            if native::tray_windows().into_iter().any(|h| !unsafe { IsWindowVisible(h) }.as_bool()) {
                native::restore_all();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        space::give_back();
    }
    for g in guardians {
        unsafe {
            let _ = TerminateProcess(g, 0);
            WaitForSingleObject(g, 2000);
            let _ = CloseHandle(g);
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_programs_from_this_folder() {
        let at = |p: &str| inside(Path::new(p), Path::new(r"C:\Apps\NimbleBar"));
        assert!(at(r"c:\apps\nimblebar\nimblebar-guard.exe"));
        assert!(at(r"C:\Apps\NimbleBar\nimblebar-update\previous\nimblebar.exe"));
        assert!(!at(r"C:\Apps\NimbleBar2\nimblebar.exe") && !at(r"C:\Apps\nimblebar.exe"));
    }
}
