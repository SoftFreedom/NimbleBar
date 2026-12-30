//! Reads Windows' own list of tray icons and where its taskbar shows them
//! (`crate::windows_tray`): `Control Panel\NotifyIconSettings`, a key for
//! each icon.

use super::util::{from_wide, wide};
use crate::windows_tray::Entry;
use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};

/// Icons arrive many at once as NimbleBar starts: they share one reading.
const FRESH: Duration = Duration::from_secs(5);

type Read = Option<(Instant, Option<Vec<Entry>>)>;

thread_local! {
    static LAST: RefCell<Read> = const { RefCell::new(None) };
}

/// Whether Windows' taskbar shows the icon with this tray key. None when
/// this Windows keeps no such list.
pub fn shown(key: &str) -> Option<bool> {
    LAST.with(|l| {
        let mut l = l.borrow_mut();
        if l.as_ref().is_none_or(|(at, _)| at.elapsed() > FRESH) {
            *l = Some((Instant::now(), read()));
        }
        let entries = l.as_ref()?.1.as_ref()?;
        Some(crate::windows_tray::shown(entries, key))
    })
}

fn read() -> Option<Vec<Entry>> {
    let mut root = HKEY::default();
    let path = wide(r"Control Panel\NotifyIconSettings");
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), Some(0), KEY_READ, &mut root) } != ERROR_SUCCESS
    {
        return None;
    }
    let mut out = Vec::new();
    for i in 0.. {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        let r = unsafe { RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) };
        if r != ERROR_SUCCESS {
            break;
        }
        out.push(Entry {
            exe: whole_path(&text(root, &name, "ExecutablePath").unwrap_or_default()).to_lowercase(),
            uid: number(root, &name, "UID"),
            guid: text(root, &name, "IconGuid").unwrap_or_default(),
            promoted: number(root, &name, "IsPromoted") == Some(1),
        });
    }
    unsafe {
        let _ = RegCloseKey(root);
    }
    (!out.is_empty()).then_some(out)
}

/// `{known folder}\rest`, as Windows writes most paths there, as a path.
fn whole_path(p: &str) -> String {
    let split = p.strip_prefix('{').and_then(|r| r.split_once('}'));
    let Some((id, rest)) = split else { return p.to_string() };
    let Ok(n) = u128::from_str_radix(&id.replace('-', ""), 16) else { return p.to_string() };
    let folder = unsafe {
        SHGetKnownFolderPath(&GUID::from_u128(n), KF_FLAG_DEFAULT, None).ok().map(|w| {
            let s = w.to_string().unwrap_or_default();
            CoTaskMemFree(Some(w.0 as *const _));
            s
        })
    };
    folder.map_or_else(|| p.to_string(), |f| f + rest)
}

/// A value of `root`'s key `sub`, which ends in a zero.
fn value(root: HKEY, sub: &[u16], name: &str, kind: REG_ROUTINE_FLAGS, to: &mut [u16]) -> bool {
    let name = wide(name);
    let mut size = std::mem::size_of_val(to) as u32;
    unsafe {
        RegGetValueW(
            root,
            PCWSTR(sub.as_ptr()),
            PCWSTR(name.as_ptr()),
            kind,
            None,
            Some(to.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    }
    .is_ok()
}

fn text(root: HKEY, sub: &[u16], name: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    value(root, sub, name, RRF_RT_REG_SZ, &mut buf).then(|| from_wide(&buf))
}

fn number(root: HKEY, sub: &[u16], name: &str) -> Option<u32> {
    let mut buf = [0u16; 2];
    value(root, sub, name, RRF_RT_REG_DWORD, &mut buf).then(|| buf[0] as u32 | (buf[1] as u32) << 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_folders_become_paths() {
        assert_eq!(whole_path(r"C:\a\b.exe"), r"C:\a\b.exe");
        assert_eq!(whole_path(r"{not one}\b.exe"), r"{not one}\b.exe");
        // FOLDERID_Windows.
        let w = whole_path(r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\explorer.exe").to_lowercase();
        assert!(w.ends_with(r"\explorer.exe") && std::path::Path::new(&w).exists(), "{w}");
    }

    /// This PC's own list, for a look: `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn this_pcs_list() {
        let t = Instant::now();
        let list = read().unwrap_or_default();
        println!("{} icons in {:?}", list.len(), t.elapsed());
        for e in list.iter().filter(|e| e.promoted) {
            println!("{} {:?} {}", e.exe, e.uid, e.guid);
        }
    }
}
