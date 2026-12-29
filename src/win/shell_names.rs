//! What Windows calls an app, looked up on the shell worker (it reads the
//! disk): its name in the Apps folder, which is what the Start menu shows,
//! else the description inside its exe.

use super::util::*;
use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Storage::EnhancedStorage::PKEY_FileDescription;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;

/// The folders Windows writes as their id in the app ids it makes up.
const FOLDERS: [(&str, GUID); 4] = [
    ("{6D809377-6AF0-444B-8957-A3773F02200E}", FOLDERID_ProgramFilesX64),
    ("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}", FOLDERID_ProgramFilesX86),
    ("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}", FOLDERID_System),
    ("{F38BF404-1D43-42F2-9305-67DE0B28FC23}", FOLDERID_Windows),
];

/// A string the shell allocated, freed once copied.
pub fn take(p: PWSTR) -> Option<String> {
    let s = unsafe { p.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
    s.filter(|s| !s.trim().is_empty())
}

/// Where Windows may keep things about this app ([`crate::identity::app_ids`]).
pub fn ids(aumid: Option<&str>, exe: &str) -> Vec<String> {
    let folders = FOLDERS.map(|(id, f)| {
        (id, unsafe { SHGetKnownFolderPath(&f, KF_FLAG_DEFAULT, None) }.ok().and_then(take).unwrap_or_default())
    });
    crate::identity::app_ids(aumid, exe, &folders)
}

/// `@dll,-id` read; anything else as it is.
pub fn resolve(text: &str) -> Option<String> {
    if !text.starts_with('@') {
        return Some(text.to_string());
    }
    let mut buf = [0u16; 260];
    let w = wide(text);
    unsafe { SHLoadIndirectString(PCWSTR(w.as_ptr()), &mut buf, None) }.ok()?;
    Some(from_wide(&buf)).filter(|s| !s.trim().is_empty())
}

pub fn find(given: Option<&str>, aumid: Option<&str>, exe: &str) -> Option<String> {
    if let Some(n) = given.and_then(resolve) {
        return Some(n);
    }
    for id in ids(aumid, exe) {
        let path = wide(&format!("shell:AppsFolder\\{id}"));
        let item = unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(path.as_ptr()), None) };
        if let Some(n) = item.and_then(|i| unsafe { i.GetDisplayName(SIGDN_NORMALDISPLAY) }).ok().and_then(take) {
            return Some(n);
        }
    }
    if exe.is_empty() {
        return None;
    }
    let path = wide(exe);
    let item = unsafe { SHCreateItemFromParsingName::<_, _, IShellItem2>(PCWSTR(path.as_ptr()), None) }.ok()?;
    unsafe { item.GetString(&PKEY_FileDescription) }.ok().and_then(take).map(|n| n.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    /// Against this PC's own Windows: a program every copy has.
    #[test]
    fn names_from_windows() {
        std::thread::spawn(|| {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            assert_eq!(
                find(None, Some("Microsoft.Windows.Explorer"), ""),
                find(None, None, "c:\\windows\\explorer.exe")
            );
            // Not in the Start menu: the exe's own description.
            assert!(find(None, None, "c:\\windows\\system32\\winver.exe").is_some_and(|n| n.contains(' ')));
            assert_eq!(find(None, Some("No.Such.App"), ""), None);
            // Where they're installed, not the names inside their ids.
            for (id, inside) in [
                ("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "WindowsNotepad"),
                ("Microsoft.ScreenSketch_8wekyb3d8bbwe!App", "ScreenSketch"),
            ] {
                let name = find(None, Some(id), "");
                println!("{id}: {name:?}");
                assert_ne!(name.as_deref(), Some(inside));
            }
            assert_eq!(resolve("plain").as_deref(), Some("plain"));
        })
        .join()
        .unwrap();
    }
}
