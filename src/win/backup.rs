//! Backing up NimbleBar's settings to one file, and importing one
//! (Settings, Advanced; also `--backup <file>` and `--import <file>`).
//!
//! A running bar holds its pins and settings in memory and writes them as
//! they change, so an import never happens under one: NimbleBar restarts,
//! and the new process puts the files in place before it reads them.
//! What was there is kept as a backup of its own first.

use super::util::{exe_dir, wide};
use crate::backup::{self, File, Kind};
use crate::files::write_atomic;
use crate::lang::Said;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK};

/// The backup that the coming restart imports.
static NEXT: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn set_next(file: PathBuf) {
    *NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
}

pub fn take_next() -> Option<PathBuf> {
    NEXT.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn now() -> windows::Win32::Foundation::SYSTEMTIME {
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }
}

/// The name offered for a new backup.
pub fn file_name() -> String {
    let t = now();
    backup::file_name(t.wYear, t.wMonth, t.wDay)
}

/// Every file under `dir`, whose own path is `at`, that belongs in a backup.
fn walk(dir: &Path, at: &str, out: &mut Vec<File>) -> Result<(), Said> {
    let cant = |what: &str, e: std::io::Error| said!("{file} couldn't be read ({e})", file = what, e = e);
    let list = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        l => l.map_err(|e| cant(at, e))?,
    };
    for e in list {
        let e = e.map_err(|e| cant(at, e))?;
        let name = format!("{at}/{}", e.file_name().to_string_lossy());
        if e.file_type().map_err(|e| cant(&name, e))?.is_dir() {
            walk(&e.path(), &name, out)?;
        } else if let Some(kind) = backup::kind(&name) {
            match std::fs::read(e.path()) {
                Ok(data) => out.push(File { path: name, data }),
                // Gone since it was listed, or its program is writing it.
                Err(e) if e.kind() == ErrorKind::NotFound || kind == Kind::IfMissing => {}
                Err(e) => return Err(cant(&name, e)),
            }
        }
    }
    Ok(())
}

/// The files of the NimbleBar in `root` that belong in a backup.
fn collect(root: &Path) -> Result<Vec<File>, Said> {
    let mut out = Vec::new();
    for dir in [crate::files::SETTINGS_DIR, crate::files::DATA_DIR] {
        walk(&root.join(dir), dir, &mut out)?;
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// Write a backup of the settings as they are saved now.
pub fn save(to: &Path) -> Result<(), Said> {
    save_from(&exe_dir(), to)
}

fn save_from(root: &Path, to: &Path) -> Result<(), Said> {
    let files = collect(root)?;
    if !files.iter().any(|f| f.path.eq_ignore_ascii_case(backup::MAIN)) {
        return Err(said!("there are no settings yet"));
    }
    write_atomic(to, backup::pack(&files)?)
        .map_err(|e| said!("{file} couldn't be written ({e})", file = to.display(), e = e))
}

/// Whether `file` is a backup that can be imported.
pub fn check(file: &Path) -> Result<(), Said> {
    read(file).map(|_| ())
}

fn read(file: &Path) -> Result<Vec<File>, Said> {
    let data = std::fs::read(file).map_err(|e| said!("{file} couldn't be read ({e})", file = file.display(), e = e))?;
    backup::unpack(&data)
}

/// Put the backup in place of the settings. No NimbleBar may be running from
/// this folder. After an error everything is as it was. Returns the name of
/// the backup made of what was there, if anything was.
pub fn import(file: &Path) -> Result<Option<String>, Said> {
    import_into(&exe_dir(), file)
}

fn import_into(root: &Path, file: &Path) -> Result<Option<String>, Said> {
    let new = read(file)?;
    let old = collect(root)?;
    let kept = if old.is_empty() {
        None
    } else {
        let t = now();
        let name = backup::before_import(t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        let to = root.join(crate::files::DATA_DIR).join(&name);
        write_atomic(&to, backup::pack(&old)?)
            .map_err(|e| said!("{file} couldn't be written ({e})", file = to.display(), e = e))?;
        Some(name)
    };
    if let Err(why) = put(root, &new, &old) {
        return Err(match (put(root, &old, &new), kept) {
            (Err(_), Some(k)) => said!(
                "{why}. Not everything could be put back; what you had is in {file}, in the data folder",
                why = why,
                file = k
            ),
            _ => why,
        });
    }
    Ok(kept)
}

/// Make the files in `root` those of `new`, where they are now `old`.
fn put(root: &Path, new: &[File], old: &[File]) -> Result<(), Said> {
    let at = |f: &File| f.path.split('/').fold(root.to_path_buf(), |d, p| d.join(p));
    for f in new {
        let to = at(f);
        let only_missing = backup::kind(&f.path) == Some(Kind::IfMissing);
        let there = if only_missing { to.exists() } else { std::fs::read(&to).is_ok_and(|d| d == f.data) };
        if there {
            continue;
        }
        let wrote = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| write_atomic(&to, &f.data));
        if let (Err(e), false) = (wrote, only_missing) {
            return Err(said!("{file} couldn't be written ({e})", file = f.path, e = e));
        }
    }
    let names: std::collections::HashSet<String> = new.iter().map(|f| f.path.to_lowercase()).collect();
    for f in
        old.iter().filter(|f| backup::kind(&f.path) == Some(Kind::Replace) && !names.contains(&f.path.to_lowercase()))
    {
        match std::fs::remove_file(at(f)) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                return Err(said!("{file} couldn't be deleted ({e})", file = f.path, e = e))
            }
            _ => {}
        }
    }
    Ok(())
}

/// `--backup <file>`, with NimbleBar running or not. Says nothing: 0 if it
/// was written.
pub fn from_command_line(file: Option<&String>) -> i32 {
    i32::from(file.is_none_or(|f| save(Path::new(f)).is_err()))
}

/// Say that an import at start-up didn't happen. On a thread of its own: the
/// bar runs meanwhile.
pub fn say_failed(why: Said) {
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
        if let Some(l) = super::util::LOG.get() {
            l.info(format!("import failed: {why}"));
        }
        let text = wide(&tf!("The backup wasn't imported: {e}.", e = why.to_string().trim_end_matches('.')));
        let caption = wide("NimbleBar");
        unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(caption.as_ptr()), MB_OK | MB_ICONWARNING) };
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn scratch(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nimblebar-backup-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (f, text) in files {
            let to = dir.join(f);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::write(to, text).unwrap();
        }
        dir
    }

    fn tree(root: &Path) -> BTreeMap<String, String> {
        fn go(dir: &Path, at: &str, out: &mut BTreeMap<String, String>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = format!("{at}{}", e.file_name().to_string_lossy());
                if e.path().is_dir() {
                    go(&e.path(), &format!("{name}/"), out);
                } else if !name.contains("before-import") {
                    out.insert(name, String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).into_owned());
                }
            }
        }
        let mut out = BTreeMap::new();
        go(root, "", &mut out);
        out
    }

    fn clean(dirs: &[&Path], zip: &Path) {
        for d in dirs {
            let _ = std::fs::remove_dir_all(d);
        }
        let _ = std::fs::remove_file(zip);
    }

    const HERE: &[(&str, &str)] = &[
        ("settings/nimblebar.ini", "mine"),
        ("settings/pin-sets/Main.txt", "pin = pins\\a.lnk"),
        ("settings/pins/a.lnk", "a"),
        ("settings/live-values/cpu.txt", "cpu = 1"),
        ("data/ha-token.txt", "key"),
        ("data/nimblebar.log", "log"),
        ("data/nimblebar-windows-pins.txt", "here"),
    ];
    const THERE: &[(&str, &str)] = &[
        ("settings/nimblebar.ini", "theirs"),
        ("settings/pin-sets/Games.txt", ""),
        ("settings/live-values/cpu.txt", "cpu = 2"),
        ("data/nimblebar-pin-set.txt", "Games"),
        ("data/nimblebar.log", "other log"),
    ];

    #[test]
    fn a_backup_comes_back_as_it_was() {
        let (a, b, zip) = (scratch("a", HERE), scratch("b", THERE), scratch("zip", &[]).with_extension("zip"));
        save_from(&a, &zip).unwrap();
        let kept = import_into(&b, &zip).unwrap().unwrap();
        let t = tree(&b);
        for (f, text) in [HERE[0], HERE[1], HERE[2], HERE[4]] {
            assert_eq!(t[f], text, "{f}");
        }
        // Gone with the sets they belong to; the log and live values stay.
        assert!(
            !t.contains_key("settings/pin-sets/Games.txt")
                && !t.contains_key("data/nimblebar-pin-set.txt")
                && !t.contains_key("data/nimblebar-windows-pins.txt")
        );
        assert_eq!(
            (t["data/nimblebar.log"].as_str(), t["settings/live-values/cpu.txt"].as_str()),
            ("other log", "cpu = 2")
        );
        // What was there is itself a backup.
        import_into(&b, &b.join("data").join(kept)).unwrap();
        let t = tree(&b);
        assert!(THERE.iter().all(|(f, text)| t[*f] == *text) && !t.contains_key("settings/pins/a.lnk"));
        clean(&[&a, &b], &zip);
    }

    #[test]
    fn into_a_new_copy_there_is_nothing_to_keep() {
        let (a, b, zip) = (scratch("full", HERE), scratch("empty", &[]), scratch("zip2", &[]).with_extension("zip"));
        save_from(&a, &zip).unwrap();
        assert!(save_from(&b, &zip.with_extension("no")).unwrap_err().contains("no settings yet"));
        assert_eq!(import_into(&b, &zip).unwrap(), None);
        assert_eq!(tree(&b)["settings/live-values/cpu.txt"], "cpu = 1");
        clean(&[&a, &b], &zip);
    }

    #[test]
    fn an_import_that_fails_changes_nothing() {
        let (a, b, zip) = (scratch("from", HERE), scratch("into", THERE), scratch("zip3", &[]).with_extension("zip"));
        save_from(&a, &zip).unwrap();
        // A folder where a file has to go: the import stops half-way.
        std::fs::create_dir_all(b.join("settings/pins/a.lnk")).unwrap();
        let before = tree(&b);
        assert!(import_into(&b, &zip).unwrap_err().contains("a.lnk"));
        assert_eq!(tree(&b)["settings/nimblebar.ini"], "theirs");
        assert!(
            before.iter().all(|(f, text)| tree(&b)[f] == *text) && !tree(&b).contains_key("settings/pin-sets/Main.txt")
        );
        std::fs::write(&zip, "not a zip").unwrap();
        assert!(import_into(&b, &zip).is_err() && import_into(&b, &zip.with_extension("none")).is_err());
        clean(&[&a, &b], &zip);
    }
}
