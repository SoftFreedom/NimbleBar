//! The `live-values` folder in the settings folder: any program or
//! script writes `name = 42` lines into a `.txt` file there, and live icons
//! read them as `value.name`. A worker waits for Windows to say the folder
//! changed (no polling), reads every file again and hands the values over.
//! It runs only while a live icon reads the folder.

use super::util::{post_box, settings_dir, wide, WM_APP_VALUES};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
};
use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};

pub fn folder() -> PathBuf {
    settings_dir().join("live-values")
}

fn read_all(dir: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(list) = std::fs::read_dir(dir) else { return out };
    let mut files: Vec<PathBuf> = list
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("txt")))
        .collect();
    // Later files (by name) win where two give the same name.
    files.sort();
    for f in files {
        // A writer may be halfway through: what's there now is read, and the
        // next change notice reads it again.
        if let Ok(text) = std::fs::read_to_string(&f) {
            out.extend(crate::live_icon::parse_values(&text));
        }
    }
    out
}

pub fn start() {
    let _ = std::thread::Builder::new().name("live-values".into()).stack_size(128 * 1024).spawn(|| {
        let dir = folder();
        let _ = std::fs::create_dir_all(&dir);
        let w = wide(&dir.to_string_lossy());
        let Ok(h) = (unsafe {
            FindFirstChangeNotificationW(
                PCWSTR(w.as_ptr()),
                false,
                FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME,
            )
        }) else {
            if let Some(l) = super::util::LOG.get() {
                l.error(format!("live values: can't watch {}", dir.display()));
            }
            return;
        };
        loop {
            post_box(WM_APP_VALUES, read_all(&dir));
            unsafe {
                WaitForSingleObject(h, INFINITE);
            }
            // A save often comes as several writes: let them finish.
            std::thread::sleep(std::time::Duration::from_millis(100));
            if unsafe { FindNextChangeNotification(h) }.is_err() {
                break;
            }
        }
        unsafe {
            let _ = FindCloseChangeNotification(h);
        }
    });
}
