//! Which tray icons Windows' own taskbar shows, and which it keeps behind its
//! arrow, so an icon NimbleBar hasn't seen before starts out in the same
//! place. Windows remembers each icon by its program's path with the icon's
//! number, or by the icon's GUID (`win/windows_tray.rs` reads the list).

/// One icon as Windows remembers it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// The whole path, in lower case.
    pub exe: String,
    pub uid: Option<u32>,
    /// `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}`, or empty.
    pub guid: String,
    /// Turned on by hand to show on the taskbar.
    pub promoted: bool,
}

/// The GUID as the tray's keys have it: its bytes in memory, in hex.
fn guid_key(guid: &str) -> Option<String> {
    let parts: Vec<&str> = guid.trim_matches(['{', '}']).split('-').collect();
    let [a, b, c, d, e] = parts.as_slice() else { return None };
    if [a, b, c, d, e].map(|p| p.len()) != [8, 4, 4, 4, 12] || !parts.concat().bytes().all(|x| x.is_ascii_hexdigit()) {
        return None;
    }
    // The first three are numbers, so their lowest byte comes first.
    let turned = |s: &str| (0..s.len() / 2).rev().map(|i| &s[i * 2..i * 2 + 2]).collect::<String>();
    Some(format!("guid:{}{}{}{d}{e}", turned(a), turned(b), turned(c)).to_lowercase())
}

/// Whether Windows shows the icon with this tray key on its taskbar. An icon
/// it doesn't know is behind the arrow: that is where Windows puts new ones.
pub fn shown(entries: &[Entry], key: &str) -> bool {
    entries.iter().filter(|e| e.promoted).any(|e| match key.rsplit_once('|') {
        Some((exe, uid)) => !exe.is_empty() && e.exe == exe && e.uid.is_some_and(|u| u.to_string() == uid),
        None => guid_key(&e.guid).is_some_and(|g| g == key),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_found_by_program_and_number_or_by_guid() {
        let entry = |exe: &str, uid, guid: &str, promoted| Entry { exe: exe.into(), uid, guid: guid.into(), promoted };
        let list = [
            entry(r"c:\apps\steam.exe", Some(1), "", true),
            entry(r"c:\apps\obs64.exe", Some(0), "", false),
            entry(r"c:\apps\net.exe", None, "{01020304-0506-0708-090A-0B0C0D0E0F10}", true),
            entry(r"c:\apps\odd.exe", None, "{not-a-guid}", true),
        ];
        assert!(shown(&list, r"c:\apps\steam.exe|1"));
        assert!(!shown(&list, r"c:\apps\steam.exe|2"));
        assert!(!shown(&list, r"c:\apps\obs64.exe|0"));
        assert!(shown(&list, "guid:0403020106050807090a0b0c0d0e0f10"));
        assert!(!shown(&list, "guid:0102030405060708090a0b0c0d0e0f10"));
        // Not known to Windows, and a program that couldn't be asked.
        assert!(!shown(&list, r"c:\apps\new.exe|1"));
        assert!(!shown(&[entry("", Some(1), "", true)], "|1"));
    }
}
