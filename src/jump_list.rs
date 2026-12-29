//! The files Windows keeps jump lists in. There is no documented way to read
//! another app's list, so these are read as they are: two small files per
//! app, under names made from its id. Every length is checked, and a file
//! that isn't as expected gives nothing, so a change in Windows can cost
//! the list but nothing else.
//!
//! - `CustomDestinations`: what the app itself put there: tasks, and
//!   sections of its own. The links in it are ordinary shortcuts.
//! - `AutomaticDestinations`: files opened with the app, kept by Windows. A
//!   compound file with a shortcut per file and a stream, `DestList`, that
//!   says in which order, and what is pinned.

/// The name, without its extension, of the files for the app `id`: a CRC-64
/// of the id in capitals, as UTF-16.
pub fn file_name(id: &str) -> String {
    const POLY: u64 = 0x92C6_4265_D321_39A4;
    let mut crc = u64::MAX;
    for b in id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        crc ^= b as u64;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { crc >> 1 ^ POLY } else { crc >> 1 };
        }
    }
    format!("{crc:x}")
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// Text with its length in characters before it.
    fn text(&mut self) -> Option<String> {
        let n = self.u16()? as usize;
        let b = self.take(n * 2)?;
        Some(String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
    }
}

/// A file Windows remembers for an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remembered {
    /// Its shortcut's stream is named after this, in hexadecimal.
    pub id: u32,
    /// Its place among the pinned ones.
    pub pinned: Option<u32>,
    /// How often it was opened.
    pub uses: u32,
}

/// `DestList`, the last opened first. None if it isn't in the form known.
pub fn dest_list(bytes: &[u8]) -> Option<Vec<Remembered>> {
    let mut b = Bytes(bytes);
    let version = b.u32()?;
    let count = b.u32()?;
    b.take(24)?;
    // 1 is Windows 7's; 3 and up came with Windows 10.
    let newer = match version {
        1 => false,
        3..=6 => true,
        _ => return None,
    };
    let mut out = Vec::new();
    for _ in 0..count {
        b.take(88)?;
        let id = b.u32()?;
        b.take(16)?;
        let pinned = b.u32()?;
        let mut uses = 0;
        if newer {
            b.take(4)?;
            uses = b.u32()?;
            b.take(8)?;
        }
        b.text()?;
        if newer {
            // Something Windows adds for some files, with its length before it.
            let more = b.u32()? as usize;
            b.take(more)?;
        }
        out.push(Remembered { id, pinned: (pinned != u32::MAX).then_some(pinned), uses });
    }
    // Anything left over means the entries weren't where they were looked for.
    b.0.is_empty().then_some(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Section<T> {
    Named(String, Vec<T>),
    Tasks(Vec<T>),
    /// Where Windows' own list goes: the files opened last, or most often.
    Recent,
    Frequent,
}

/// `CLSID_ShellLink`, as it's written before each shortcut.
const SHELL_LINK: [u8; 16] = [0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const SECTION_END: u32 = 0xBABF_FBAB;

/// A `.customDestinations-ms` file. `link` reads the shortcut at the start of
/// the bytes it's given and says how long it was; the file doesn't.
pub fn custom<T>(bytes: &[u8], mut link: impl FnMut(&[u8]) -> Option<(T, usize)>) -> Option<Vec<Section<T>>> {
    let mut b = Bytes(bytes);
    if b.u32()? != 2 {
        return None;
    }
    let count = b.u32()?;
    b.take(4)?;
    let mut out = Vec::new();
    for _ in 0..count.min(32) {
        let kind = b.u32()?;
        let name = match kind {
            0 => b.text()?,
            1 => {
                match b.u32()? {
                    1 => out.push(Section::Frequent),
                    2 => out.push(Section::Recent),
                    _ => {}
                }
                String::new()
            }
            2 => String::new(),
            _ => return None,
        };
        if kind != 1 {
            let mut items = Vec::new();
            for _ in 0..b.u32()? {
                if b.take(16)? != SHELL_LINK {
                    // Something else, of a length there is no telling. What
                    // came before it still stands.
                    out.push(if kind == 0 { Section::Named(name, items) } else { Section::Tasks(items) });
                    return Some(out);
                }
                let (item, len) = link(b.0)?;
                b.take(len)?;
                items.push(item);
            }
            out.push(if kind == 0 { Section::Named(name, items) } else { Section::Tasks(items) });
        }
        if b.u32()? != SECTION_END {
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_the_files() {
        // The two best known ones.
        assert_eq!(file_name("Microsoft.Windows.Explorer"), "f01b4d95cf55d32a");
        assert_eq!(file_name("microsoft.windows.explorer"), "f01b4d95cf55d32a");
        assert_eq!(file_name("Chrome"), "5d696d521de238c3");
    }

    fn entry(id: u32, pinned: u32, uses: u32, path: &str, more: &[u8]) -> Vec<u8> {
        let mut e = vec![0u8; 88];
        e.extend(id.to_le_bytes());
        e.extend([0; 16]);
        e.extend(pinned.to_le_bytes());
        e.extend([0; 4]);
        e.extend(uses.to_le_bytes());
        e.extend([0; 8]);
        e.extend((path.len() as u16).to_le_bytes());
        e.extend(path.encode_utf16().flat_map(u16::to_le_bytes));
        e.extend((more.len() as u32).to_le_bytes());
        e.extend(more);
        e
    }

    #[test]
    fn remembered_files() {
        let mut b = [4u32, 2, 1, 0, 9, 0, 0, 0].iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
        b.extend(entry(9, u32::MAX, 3, "C:\\a.txt", b"more"));
        b.extend(entry(2, 0, 1, "C:\\b.txt", b""));
        let want = vec![Remembered { id: 9, pinned: None, uses: 3 }, Remembered { id: 2, pinned: Some(0), uses: 1 }];
        assert_eq!(dest_list(&b), Some(want));
        // Cut short anywhere, longer, or of another version: nothing.
        for n in 0..b.len() {
            assert_eq!(dest_list(&b[..n]), None, "{n}");
        }
        let longer = [&b[..], &[0]].concat();
        assert_eq!(dest_list(&longer), None);
        b[0] = 9;
        assert_eq!(dest_list(&b), None);
    }

    /// A shortcut of the tests' own: its length, then that many bytes.
    fn read(b: &[u8]) -> Option<(u8, usize)> {
        let n = *b.first()? as usize;
        (b.len() > n).then(|| (b[n], n + 1))
    }

    #[test]
    fn an_apps_own_sections() {
        let word = |n: u32| n.to_le_bytes().to_vec();
        let link = |n: u8| [&SHELL_LINK[..], &[2, 0, n]].concat();
        let file = [
            word(2),
            word(3),
            word(0),
            word(0),
            vec![2, 0, b'M', 0, b'y', 0],
            word(2),
            link(5),
            link(6),
            word(SECTION_END),
            word(1),
            word(2),
            word(SECTION_END),
            word(2),
            word(1),
            link(7),
            word(SECTION_END),
        ]
        .concat();
        let want = vec![Section::Named("My".into(), vec![5, 6]), Section::Recent, Section::Tasks(vec![7])];
        assert_eq!(custom(&file, read), Some(want));
        for n in 0..file.len() {
            assert_eq!(custom(&file[..n], read), None, "{n}");
        }
        // Not a shortcut: what was read before it is kept.
        let mut other = file.clone();
        let second = 12 + 4 + 6 + 4 + 19;
        other[second] = 0xFF;
        assert_eq!(custom(&other, read), Some(vec![Section::Named("My".into(), vec![5])]));
        assert_eq!(custom(&[0; 40], read), None);
    }
}
