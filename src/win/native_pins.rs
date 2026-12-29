//! Watches Windows' own taskbar pins folder, so "Pin to taskbar" from
//! Explorer, the Start menu or an installer reaches NimbleBar too
//! (`crate::pin_sync`). A worker blocks in `ReadDirectoryChangesW`: no
//! polling, nothing runs until the folder changes.

use super::util::{data_dir, post_box, wide, WM_APP_NATIVE_PINS};
use crate::pin_sync::NativePin;
use windows::core::PCWSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

/// What the bar gets: the shortcuts there now, and, the first time only,
/// the ones seen when NimbleBar last ran (`None` on a first run).
pub struct Update {
    pub now: Vec<NativePin>,
    pub known: Option<Option<Vec<String>>>,
}

pub fn folder() -> Option<std::path::PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(std::path::PathBuf::from(appdata).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"))
}

pub fn known_file() -> std::path::PathBuf {
    data_dir().join("nimblebar-windows-pins.txt")
}

fn list(dir: &std::path::Path) -> Vec<NativePin> {
    let mut out: Vec<NativePin> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
                .map(|p| {
                    let path = p.to_string_lossy().into_owned();
                    let (target, aumid) = super::tasks::resolve_lnk_info(&path);
                    NativePin { path, target, aumid }
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|a| a.path.to_lowercase());
    out
}

pub fn start() {
    let _ = std::thread::Builder::new().name("windows-pins".into()).stack_size(256 * 1024).spawn(|| {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let Some(dir) = folder() else { return };
        let known = std::fs::read_to_string(known_file())
            .ok()
            .map(|t| t.lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect());
        let mut last = list(&dir);
        post_box(WM_APP_NATIVE_PINS, Update { now: last.clone(), known: Some(known) });
        let w = wide(&dir.to_string_lossy());
        let Ok(h) = (unsafe {
            CreateFileW(
                PCWSTR(w.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        }) else {
            return;
        };
        let mut buf = vec![0u64; 1024];
        loop {
            let mut got = 0u32;
            let ok = unsafe {
                ReadDirectoryChangesW(
                    h,
                    buf.as_mut_ptr() as *mut _,
                    (buf.len() * 8) as u32,
                    false,
                    FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
                    Some(&mut got),
                    None,
                    None,
                )
            };
            if ok.is_err() {
                break;
            }
            // Explorer writes a pin in a few steps; let them settle.
            std::thread::sleep(std::time::Duration::from_millis(500));
            let now = list(&dir);
            if now != last {
                last = now.clone();
                post_box(WM_APP_NATIVE_PINS, Update { now, known: None });
            }
        }
        unsafe {
            let _ = CloseHandle(h);
        }
    });
}
