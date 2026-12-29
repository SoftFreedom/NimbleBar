//! The `icons` folder on disk (`crate::icon_folder`): made when NimbleBar
//! starts, watched (a worker that waits for Windows to say the folder
//! changed, no polling), and copied into when a picture is chosen from
//! somewhere else.

use super::util::{post_box, settings_dir, wide, LOG, WM_APP_RUN};
use crate::icon_folder::{free_name, is_picture, CHOSEN, DIR, NOTE, NOTE_FILE};
use crate::lang::Said;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
};
use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};

pub fn folder() -> PathBuf {
    settings_dir().join(DIR)
}

/// Make the folder and its note, if there's no folder yet. A note the user
/// deleted stays deleted.
fn make() -> std::io::Result<()> {
    let dir = folder();
    if !dir.is_dir() {
        std::fs::create_dir_all(&dir)?;
        crate::files::write_atomic(dir.join(NOTE_FILE), NOTE)?;
    }
    Ok(())
}

/// The names of the pictures in `dir` itself, sorted.
fn pictures(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| is_picture(n))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

pub fn start() {
    let _ = std::thread::Builder::new().name("icons-folder".into()).stack_size(128 * 1024).spawn(|| {
        let dir = folder();
        let log = |m: String| {
            if let Some(l) = LOG.get() {
                l.error(m);
            }
        };
        if let Err(e) = make() {
            log(format!("couldn't make {}: {e}", dir.display()));
            return;
        }
        let w = wide(&dir.to_string_lossy());
        let watch = unsafe {
            FindFirstChangeNotificationW(
                PCWSTR(w.as_ptr()),
                true,
                FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME,
            )
        };
        let send = || {
            let (files, copies) = (pictures(&dir), pictures(&dir.join(CHOSEN)));
            let f: Box<dyn FnOnce() + Send> = Box::new(move || {
                super::with_app(move |a| a.icon_files_update(files, copies));
                super::settings::pictures_changed();
            });
            post_box(WM_APP_RUN, f);
        };
        send();
        let Ok(h) = watch else {
            log(format!("can't watch {}: new pictures there show after a restart", dir.display()));
            return;
        };
        loop {
            unsafe {
                WaitForSingleObject(h, INFINITE);
            }
            // A copy comes as several writes: let them finish.
            std::thread::sleep(std::time::Duration::from_millis(300));
            // Asked for again before reading, so a change made while the
            // folder is read isn't missed.
            let more = unsafe { FindNextChangeNotification(h) }.is_ok();
            send();
            if !more {
                break;
            }
        }
        unsafe {
            let _ = FindCloseChangeNotification(h);
        }
    });
}

/// `file` as the settings keep it: relative to the settings folder when it's
/// in the icons folder, so that the whole folder can be moved.
fn relative(file: &Path) -> Option<String> {
    let (base, full) = (settings_dir(), file.to_string_lossy().into_owned());
    let b = format!("{}\\", base.to_string_lossy());
    let inside = format!("{b}{DIR}\\").to_lowercase();
    // Compared in lower case but cut from the original; `get` guards the
    // letters whose lower case has another length.
    full.to_lowercase().starts_with(&inside).then(|| full.get(b.len()..).map(str::to_string)).flatten()
}

/// Copy a chosen picture in, unless it's in the folder already.
fn bring_in(file: &str) -> Result<String, Said> {
    if !super::image::readable(file) {
        return Err(said!("Windows can't open it as a picture. Try a PNG or ICO file."));
    }
    let from = Path::new(file);
    if let Some(r) = relative(from) {
        return Ok(r);
    }
    let dir = folder().join(CHOSEN);
    let copy = || -> std::io::Result<String> {
        make()?;
        std::fs::create_dir_all(&dir)?;
        let bytes = std::fs::read(from)?;
        // The same picture chosen again is the copy that's there.
        let same = |n: &str| std::fs::read(dir.join(n)).is_ok_and(|b| b == bytes);
        let name = free_name(file, |n| dir.join(n).exists() && !same(n));
        if !dir.join(&name).exists() {
            crate::files::write_atomic(dir.join(&name), &bytes)?;
        }
        Ok(format!("{DIR}\\{CHOSEN}\\{name}"))
    };
    copy().map_err(|e| said!("It couldn't be copied to {dir}: {e}", dir = dir.display(), e = e))
}

/// Check and copy a picture the user chose, on a worker, then run `then`
/// on the UI thread with the path to keep. If it can't be used, a message
/// says why and nothing changes.
pub fn choose(file: String, then: impl FnOnce(String) + Send + 'static) {
    let _ =
        std::thread::Builder::new().name("icon-import".into()).stack_size(256 * 1024).spawn(move || {
            match bring_in(&file) {
                Ok(path) => {
                    let f: Box<dyn FnOnce() + Send> = Box::new(move || then(path));
                    post_box(WM_APP_RUN, f);
                }
                Err(e) => {
                    use windows::Win32::UI::WindowsAndMessaging::{
                        MessageBoxW, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND,
                    };
                    if let Some(l) = LOG.get() {
                        l.error(format!("couldn't use the picture {file}: {e}"));
                    }
                    let text = wide(&tf!("NimbleBar can't use this picture:\n{file}\n\n{e}", file = file, e = e));
                    let caption = wide("NimbleBar");
                    unsafe {
                        MessageBoxW(
                            None,
                            PCWSTR(text.as_ptr()),
                            PCWSTR(caption.as_ptr()),
                            MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
                        );
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_picture_is_copied_once() {
        let from = std::env::temp_dir().join(format!("nimblebar-choose-{}.png", std::process::id()));
        std::fs::write(&from, crate::png::encode_argb(8, 8, &[0xFF00_FF00; 64])).unwrap();
        let from_text = from.to_string_lossy().into_owned();
        let first = bring_in(&from_text).unwrap();
        let again = bring_in(&from_text).unwrap();
        // The original can go; the copy opens by the path that is kept.
        std::fs::remove_file(&from).unwrap();
        let opens = super::super::image::readable(&first);
        // One in the folder already is used where it is.
        let inside = bring_in(&settings_dir().join(&first).to_string_lossy()).unwrap();
        std::fs::remove_file(settings_dir().join(&first)).unwrap();
        assert_eq!(first, again);
        assert_eq!(first, inside);
        assert!(opens && Path::new(&first).starts_with(DIR));
        assert!(bring_in("no-such-file.png").is_err());
    }
}
