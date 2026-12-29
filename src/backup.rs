//! What a backup holds: which of NimbleBar's files go into one, and reading
//! one back. A backup is an ordinary zip with the `settings` folder and the
//! part of `data` that would be missed. The files themselves are read and
//! put in place by `win/backup.rs`.

use crate::lang::Said;
use crate::zip;

pub struct File {
    /// From NimbleBar's folder, with `/`: `settings/nimblebar.ini`.
    pub path: String,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Replaced by an import, and deleted by one that hasn't got it.
    Replace,
    /// Replaced by an import that has it, and never deleted.
    Add,
    /// Other programs write these all the time: an import only puts back
    /// what isn't there.
    IfMissing,
}

/// The file every backup has.
pub const MAIN: &str = "settings/nimblebar.ini";

/// The largest a backup may unpack to, all of it together.
const MOST: usize = 256 * 1024 * 1024;

/// How a file is treated, or `None` if it isn't part of a backup: the log,
/// pictures for bug reports, and what is only true of this PC at this
/// moment (which apps Windows has pinned, whether its taskbar was hidden).
pub fn kind(path: &str) -> Option<Kind> {
    let path = path.to_lowercase();
    // Half-written, or left by a crash.
    if path.contains(".tmp-") {
        return None;
    }
    match path.split_once('/')? {
        ("settings", f) if f.starts_with("live-values/") => Some(Kind::IfMissing),
        ("settings", _) => Some(Kind::Replace),
        // Which pin set is on the bar goes with the sets.
        ("data", crate::pin_sets::CURRENT_FILE) => Some(Kind::Replace),
        (
            "data",
            "ha-token.txt" | "hue-key.txt" | "nimblebar-lights.txt" | "nimblebar-airpods.txt" | "nimblebar-bt-seen.txt",
        ) => Some(Kind::Add),
        ("data", f)
            if [crate::versions::HISTORY_DIR, crate::versions::NAMED_DIR]
                .iter()
                .any(|d| f.strip_prefix(d).is_some_and(|r| r.starts_with('/'))) =>
        {
            Some(Kind::Add)
        }
        _ => None,
    }
}

pub fn pack(files: &[File]) -> Result<Vec<u8>, Said> {
    if files.len() >= 0xFFFF || files.iter().map(|f| f.data.len()).sum::<usize>() > MOST {
        return Err(said!("the settings folder holds too much for a backup"));
    }
    Ok(zip::make(&files.iter().map(|f| (f.path.as_str(), &f.data[..])).collect::<Vec<_>>()))
}

/// The files of a backup. All of it is refused if it isn't one, if anything
/// in it is damaged, or if a name in it leaves its folder. What NimbleBar
/// wouldn't have put in is left out.
pub fn unpack(archive: &[u8]) -> Result<Vec<File>, Said> {
    let entries = zip::entries(archive)?;
    if entries.iter().map(|e| e.size()).sum::<usize>() > MOST {
        return Err(said!("it is too large to be a NimbleBar backup"));
    }
    let mut seen = std::collections::HashSet::new();
    let mut wanted = Vec::new();
    for e in entries.iter().filter(|e| !e.is_folder()) {
        if zip::safe_path(&e.name).is_none() {
            return Err(said!(
                "the zip holds a file with a name NimbleBar doesn't accept ({name})",
                name = format!("{:?}", e.name)
            ));
        }
        if !seen.insert(e.name.to_lowercase()) {
            return Err(said!("the zip holds {name} twice", name = format!("{:?}", e.name)));
        }
        if kind(&e.name).is_some() {
            wanted.push(e);
        }
    }
    if !seen.contains(MAIN) {
        return Err(said!("it isn't a NimbleBar backup: it has no nimblebar.ini in a settings folder"));
    }
    let mut files = Vec::new();
    for e in wanted {
        let data = zip::read(archive, e)?;
        if e.name.eq_ignore_ascii_case(MAIN) && std::str::from_utf8(&data).is_err() {
            return Err(said!("its nimblebar.ini can't be read as text"));
        }
        files.push(File { path: e.name.clone(), data });
    }
    Ok(files)
}

/// The name offered for a new backup.
pub fn file_name(y: u16, mo: u16, d: u16) -> String {
    format!("NimbleBar backup {y:04}-{mo:02}-{d:02}.zip")
}

/// The backup an import makes of what it replaces.
pub fn before_import(y: u16, mo: u16, d: u16, h: u16, mi: u16, s: u16) -> String {
    format!("before-import-{y:04}-{mo:02}-{d:02}-{h:02}{mi:02}{s:02}.zip")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_in() {
        for p in [
            "settings/nimblebar.ini",
            "settings/pin-sets/Main.txt",
            "settings/pins/a.lnk",
            "settings/icons/x.png",
            "data/nimblebar-pin-set.txt",
        ] {
            assert_eq!(kind(p), Some(Kind::Replace), "{p}");
        }
        for p in [
            "data/ha-token.txt",
            "data/hue-key.txt",
            "data/settings-versions/Dark.ini",
            "data/settings-history/x.ini",
            "data/nimblebar-lights.txt",
        ] {
            assert_eq!(kind(p), Some(Kind::Add), "{p}");
        }
        assert_eq!(kind("settings/live-values/cpu.txt"), Some(Kind::IfMissing));
        for p in [
            "data/nimblebar.log",
            "data/shots/bar.png",
            "data/nimblebar-windows-pins.txt",
            "data/nimblebar-taskbar-was-showing.txt",
            "data/before-import-x.zip",
            "nimblebar.exe",
            "settings",
            "docs/a.md",
            "settings/nimblebar.ini.tmp-12-0",
        ] {
            assert_eq!(kind(p), None, "{p}");
        }
    }

    #[test]
    fn there_and_back() {
        let f = |p: &str, d: &[u8]| File { path: p.into(), data: d.to_vec() };
        let z = pack(&[
            f(MAIN, b"[general]\n"),
            f("settings/pins/Caf\u{e9}.lnk", &[0, 159, 255]),
            f("data/ha-token.txt", b"k"),
        ])
        .unwrap();
        let back: Vec<(String, Vec<u8>)> = unpack(&z).unwrap().into_iter().map(|f| (f.path, f.data)).collect();
        assert_eq!(
            back,
            [
                (MAIN.to_string(), b"[general]\n".to_vec()),
                ("settings/pins/Caf\u{e9}.lnk".into(), vec![0, 159, 255]),
                ("data/ha-token.txt".into(), b"k".to_vec())
            ]
        );
    }

    #[test]
    fn what_is_refused() {
        let why = |files: &[(&str, &[u8])]| unpack(&zip::make(files)).err().unwrap();
        let ini: (&str, &[u8]) = (MAIN, b"x");
        assert!(unpack(b"not a zip").is_err());
        assert!(why(&[("settings/pins/a.lnk", b"x")]).contains("isn't a NimbleBar backup"));
        assert!(why(&[("NimbleBar/settings/nimblebar.ini", b"x")]).contains("isn't a NimbleBar backup"));
        assert!(why(&[(MAIN, &[0xFF, 0xFE, 0])]).contains("as text"));
        assert!(why(&[ini, ("settings/../../evil.exe", b"x")]).contains("doesn't accept"));
        assert!(why(&[ini, ("Settings/NimbleBar.ini", b"y")]).contains("twice"));
        // Something else in it is no reason to refuse it, and isn't written.
        let z = zip::make(&[ini, ("nimblebar.exe", b"x"), ("data/nimblebar.log", b"x"), ("settings/", b"")]);
        assert_eq!(unpack(&z).unwrap().len(), 1);
    }
}
