//! Reading and writing NimbleBar's own files without losing what's in them.
//!
//! Two rules. A file is replaced in one step: the new contents go to a
//! temporary file beside it, which then takes its name, so a crash or a full
//! disk half-way leaves the old file whole. (Only when Windows won't let it
//! take the name is the file itself written over.) And a file that exists but
//! couldn't be read is never treated as empty: whoever meant to change it
//! and write it back is told to leave it alone.

use std::io::Write;
use std::path::{Path, PathBuf};

/// The two folders NimbleBar keeps its files in, next to nimblebar.exe:
/// what the user chose, and what NimbleBar remembers (with the keys).
pub const SETTINGS_DIR: &str = "settings";
pub const DATA_DIR: &str = "data";

/// The temporary file `path` is written through, in the same folder (so
/// the rename never crosses a drive). `n` tells apart two writes of the
/// same file that are under way at once.
fn temp_for(path: &Path, n: u32) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(format!(".tmp-{}-{n}", std::process::id()));
    path.with_file_name(name)
}

static WRITES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Replace `path` with `contents` in one step, and have Windows put the
/// new contents on the disk before the old file goes, so a power cut
/// leaves one or the other. For what the user would miss: settings, pin
/// sets, keys.
pub fn write_atomic(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    replace(path.as_ref(), contents.as_ref(), true)
}

/// As [`write_atomic`] without waiting for the disk: a crash or a full
/// disk still leaves the old file whole. For small files of remembered
/// state that are written often.
pub fn write_swapped(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    replace(path.as_ref(), contents.as_ref(), false)
}

/// If the finished temporary file can't take the name (another program
/// holds the file open, say), the contents are written straight into the
/// file instead, as a plain write would.
fn replace(path: &Path, contents: &[u8], sync: bool) -> std::io::Result<()> {
    let tmp = temp_for(path, WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(contents)?;
        if sync {
            f.sync_all()
        } else {
            Ok(())
        }
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if std::fs::rename(&tmp, path).is_ok() {
        return Ok(());
    }
    let _ = std::fs::remove_file(&tmp);
    std::fs::write(path, contents)
}

/// What reading a text file gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    /// There is no such file (yet).
    Missing,
    Read(String),
    /// The file is there and couldn't be read as text: in use by another
    /// program, or saved in an encoding other than UTF-8. Why, in words.
    Unreadable(String),
}

pub fn read_text(path: impl AsRef<Path>) -> Text {
    match std::fs::read_to_string(path.as_ref()) {
        Ok(t) => Text::Read(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Text::Missing,
        Err(e) => Text::Unreadable(e.to_string()),
    }
}

/// The text of a file that is about to be changed and written back: empty
/// when there is no file yet. `Err` when the file is there but unreadable,
/// with a sentence for the log: then it must not be written.
pub fn text_to_edit(path: impl AsRef<Path>) -> Result<String, String> {
    let path = path.as_ref();
    match read_text(path) {
        Text::Read(t) => Ok(t),
        Text::Missing => Ok(String::new()),
        Text::Unreadable(why) => Err(format!("{} couldn't be read ({why}), so it is left as it is", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of this test's own under the system's temporary folder.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nimblebar-files-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_write_replaces_the_file_and_leaves_no_temporary_one() {
        let dir = scratch("write");
        let f = dir.join("nimblebar.ini");
        write_atomic(&f, "[general]\ntheme = dark\n").unwrap();
        assert_eq!(read_text(&f), Text::Read("[general]\ntheme = dark\n".into()));
        write_atomic(&f, "[general]\ntheme = light\n").unwrap();
        assert_eq!(read_text(&f), Text::Read("[general]\ntheme = light\n".into()));
        write_swapped(&f, "[general]\ntheme = slate\n").unwrap();
        assert_eq!(read_text(&f), Text::Read("[general]\ntheme = slate\n".into()));
        let names: Vec<String> =
            std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["nimblebar.ini"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_leaves_the_old_file_whole() {
        let dir = scratch("fail");
        let f = dir.join("set.txt");
        write_atomic(&f, "pin = a.lnk\n").unwrap();
        // The temporary file's place is taken by a folder, so it can't be made.
        let next = WRITES.load(std::sync::atomic::Ordering::Relaxed);
        for n in next..next + 64 {
            std::fs::create_dir_all(temp_for(&f, n)).unwrap();
        }
        assert!(write_atomic(&f, "").is_err());
        assert_eq!(read_text(&f), Text::Read("pin = a.lnk\n".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_is_empty_but_an_unreadable_one_is_not() {
        let dir = scratch("read");
        let missing = dir.join("nimblebar.ini");
        assert_eq!(read_text(&missing), Text::Missing);
        assert_eq!(text_to_edit(&missing), Ok(String::new()));
        // Saved by an editor as UTF-16: there, and not text NimbleBar reads.
        let odd = dir.join("Main.txt");
        std::fs::write(&odd, [0xFF, 0xFE, b'p', 0, b'i', 0, b'n', 0]).unwrap();
        assert!(matches!(read_text(&odd), Text::Unreadable(_)));
        let err = text_to_edit(&odd).unwrap_err();
        assert!(err.contains("Main.txt") && err.contains("left as it is"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
