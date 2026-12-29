//! Reading a zip file, for the updater and for backups of the settings, and
//! writing one for those. Only what a NimbleBar release needs is read:
//! stored and deflated entries, no encryption, no ZIP64, no split files.
//! Anything else, or anything damaged, is an error and never a guess.
//!
//! The list comes from the directory at the end of the file, and an entry's
//! contents must match the size and checksum written there. [`safe_path`]
//! decides whether an entry's name stays inside the folder it is put in.

use crate::lang::Said;
use crate::png::crc32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    method: u16,
    crc: u32,
    packed: usize,
    size: usize,
    at: usize,
}

impl Entry {
    /// Its size once unpacked.
    pub fn size(&self) -> usize {
        self.size
    }

    pub fn is_folder(&self) -> bool {
        self.name.ends_with('/')
    }
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?))
}

/// The largest one file may unpack to.
const MOST: usize = 128 * 1024 * 1024;

pub fn entries(zip: &[u8]) -> Result<Vec<Entry>, Said> {
    list(zip).unwrap_or_else(|| Err(said!("it isn't a complete zip file")))
}

fn list(zip: &[u8]) -> Option<Result<Vec<Entry>, Said>> {
    // The end record: 22 bytes and a comment of up to 65,535.
    let last = zip.len().checked_sub(22)?;
    let end = (last.saturating_sub(0xFFFF)..=last).rev().find(|&i| {
        u32_at(zip, i) == Some(0x0605_4B50) && u16_at(zip, i + 20).map(|c| i + 22 + c as usize) == Some(zip.len())
    })?;
    let count = u16_at(zip, end + 10)?;
    let mut i = u32_at(zip, end + 16)? as usize;
    if count == 0xFFFF || i == 0xFFFF_FFFF {
        return Some(Err(said!("it is a kind of zip file (ZIP64) NimbleBar can't read")));
    }
    let mut out = Vec::new();
    for _ in 0..count {
        if u32_at(zip, i)? != 0x0201_4B50 {
            return None;
        }
        let flags = u16_at(zip, i + 8)?;
        let (name_len, extra, comment) =
            (u16_at(zip, i + 28)? as usize, u16_at(zip, i + 30)? as usize, u16_at(zip, i + 32)? as usize);
        let Ok(name) = std::str::from_utf8(zip.get(i + 46..i + 46 + name_len)?) else {
            return Some(Err(said!("a file name in it isn't readable text")));
        };
        let e = Entry {
            name: name.to_string(),
            method: u16_at(zip, i + 10)?,
            crc: u32_at(zip, i + 16)?,
            packed: u32_at(zip, i + 20)? as usize,
            size: u32_at(zip, i + 24)? as usize,
            at: u32_at(zip, i + 42)? as usize,
        };
        if flags & 1 != 0 {
            return Some(Err(said!("`{name}` in it is encrypted", name = name)));
        }
        if e.size > MOST {
            return Some(Err(said!("`{name}` in it is too large", name = name)));
        }
        out.push(e);
        i += 46 + name_len + extra + comment;
    }
    Some(Ok(out))
}

/// An entry's contents.
pub fn read(zip: &[u8], e: &Entry) -> Result<Vec<u8>, Said> {
    let damaged = || said!("`{name}` in the zip is damaged", name = e.name);
    let packed = (|| {
        if u32_at(zip, e.at)? != 0x0403_4B50 {
            return None;
        }
        // The name and extra field may differ in length from the directory's.
        let from = e.at + 30 + u16_at(zip, e.at + 26)? as usize + u16_at(zip, e.at + 28)? as usize;
        zip.get(from..from.checked_add(e.packed)?)
    })()
    .ok_or_else(|| said!("`{name}` in the zip is cut short", name = e.name))?;
    let out = match e.method {
        0 => packed.to_vec(),
        8 => inflate(packed, e.size).ok_or_else(damaged)?,
        m => {
            return Err(said!(
                "`{name}` in the zip is packed in a way NimbleBar can't read ({m})",
                name = e.name,
                m = m
            ))
        }
    };
    if out.len() != e.size || crc32(&out) != e.crc {
        return Err(damaged());
    }
    Ok(out)
}

/// An entry's name as path parts under the folder it is unpacked in, or
/// `None` if it could end up anywhere else, or be something other than an
/// ordinary file or folder on Windows.
pub fn safe_path(name: &str) -> Option<Vec<&str>> {
    let name = name.strip_suffix('/').unwrap_or(name);
    let parts: Vec<&str> = name.split('/').collect();
    parts.iter().all(|p| ordinary(p)).then_some(parts)
}

/// A file name Windows takes as it is written. Refused: empty, `.` and `..`,
/// a backslash or drive colon (also a hidden stream), wildcards and control
/// characters, a trailing dot or space (Windows drops it, making another
/// name), and the device names (`CON`, `nul.txt`).
fn ordinary(part: &str) -> bool {
    if part.is_empty() || part.ends_with(['.', ' ']) || part.chars().any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
    {
        return false;
    }
    let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = |d: &str| {
        stem.strip_prefix(d).is_some_and(|n| {
            n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "\u{B9}\u{B2}\u{B3}".contains(c))
        })
    };
    !(matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered("COM")
        || numbered("LPT"))
}

// ------------------------------------------------------------------- deflate

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    held: u32,
    n: u32,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Option<u32> {
        while self.n < n {
            self.held |= (*self.data.get(self.at)? as u32) << self.n;
            self.at += 1;
            self.n += 8;
        }
        let v = self.held & ((1u32 << n) - 1);
        self.held >>= n;
        self.n -= n;
        Some(v)
    }
}

/// A Huffman code: how many codes have each length, and the symbols in order.
struct Code {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Code {
    fn new(lengths: &[u8]) -> Option<Code> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        // More codes than there is room for means a damaged file.
        let mut left = 1i32;
        for &c in &counts[1..] {
            left = left * 2 - c as i32;
            if left < 0 {
                return None;
            }
        }
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).filter(|&s| lengths[s as usize] != 0).collect();
        symbols.sort_by_key(|&s| lengths[s as usize]);
        Some(Code { counts, symbols })
    }

    fn next(&self, b: &mut Bits) -> Option<usize> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for &c in &self.counts[1..] {
            code |= b.take(1)? as i32;
            let c = c as i32;
            if code - first < c {
                return self.symbols.get((index + code - first) as usize).map(|&s| s as usize);
            }
            index += c;
            first = (first + c) << 1;
            code <<= 1;
        }
        None
    }
}

/// Lengths and distances: the smallest of each code, and how many more bits.
const LENGTHS: [(u16, u32); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];
const DISTANCES: [(u16, u32); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];

/// Unpack a deflate stream (RFC 1951) that gives exactly `size` bytes.
fn inflate(data: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut b = Bits { data, at: 0, held: 0, n: 0 };
    let mut out: Vec<u8> = Vec::with_capacity(size.min(MOST));
    loop {
        let last = b.take(1)? == 1;
        let codes = match b.take(2)? {
            0 => {
                // Stored: from the next whole byte.
                b.held = 0;
                b.n = 0;
                let n = u16_at(data, b.at)?;
                if u16_at(data, b.at + 2)? != !n {
                    return None;
                }
                let from = b.at + 4;
                b.at = from + n as usize;
                out.extend_from_slice(data.get(from..b.at)?);
                None
            }
            1 => {
                let mut l = [8u8; 288];
                l[144..256].fill(9);
                l[256..280].fill(7);
                Some((Code::new(&l)?, Code::new(&[5; 30])?))
            }
            2 => Some(dynamic_codes(&mut b)?),
            _ => return None,
        };
        if let Some((literals, distances)) = codes {
            loop {
                match literals.next(&mut b)? {
                    s @ 0..=255 => out.push(s as u8),
                    256 => break,
                    s => {
                        let &(base, extra) = LENGTHS.get(s - 257)?;
                        let n = base as usize + b.take(extra)? as usize;
                        let &(base, extra) = DISTANCES.get(distances.next(&mut b)?)?;
                        let back = base as usize + b.take(extra)? as usize;
                        let from = out.len().checked_sub(back)?;
                        // One at a time: the copy may run into what it writes.
                        for i in from..from + n {
                            out.push(out[i]);
                        }
                    }
                }
                if out.len() > size {
                    return None;
                }
            }
        }
        if out.len() > size {
            return None;
        }
        if last {
            break;
        }
    }
    (out.len() == size).then_some(out)
}

/// The two codes a block brings with it.
fn dynamic_codes(b: &mut Bits) -> Option<(Code, Code)> {
    let (literals, distances, own) = (b.take(5)? as usize + 257, b.take(5)? as usize + 1, b.take(4)? as usize + 4);
    let mut l = [0u8; 19];
    for &i in [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15].iter().take(own) {
        l[i] = b.take(3)? as u8;
    }
    let codes = Code::new(&l)?;
    let mut l: Vec<u8> = Vec::with_capacity(literals + distances);
    while l.len() < literals + distances {
        let (v, n) = match codes.next(b)? {
            s @ 0..=15 => (s as u8, 1),
            16 => (*l.last()?, 3 + b.take(2)?),
            17 => (0, 3 + b.take(3)?),
            _ => (0, 11 + b.take(7)?),
        };
        l.extend(std::iter::repeat_n(v, n as usize));
    }
    if l.len() != literals + distances || literals > 286 || distances > 30 {
        return None;
    }
    Some((Code::new(&l[..literals])?, Code::new(&l[literals..])?))
}

/// A zip of stored entries, their names in UTF-8. They get the earliest
/// date a zip can say, not the files' own.
pub fn make(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut dir) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let at = out.len() as u32;
        // Version, flags, method and time, then what is the same in both.
        let mut common = vec![20, 0, 0, 8, 0, 0, 0, 0, 0x21, 0];
        common.extend_from_slice(&crc32(data).to_le_bytes());
        common.extend_from_slice(&(data.len() as u32).to_le_bytes());
        common.extend_from_slice(&(data.len() as u32).to_le_bytes());
        common.extend_from_slice(&(name.len() as u16).to_le_bytes());
        common.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&common);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        dir.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        dir.extend_from_slice(&[20, 0]);
        dir.extend_from_slice(&common);
        dir.extend_from_slice(&[0; 10]);
        dir.extend_from_slice(&at.to_le_bytes());
        dir.extend_from_slice(name.as_bytes());
    }
    let at = out.len() as u32;
    let n = (files.len() as u16).to_le_bytes();
    out.extend_from_slice(&dir);
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&n);
    out.extend_from_slice(&n);
    out.extend_from_slice(&(dir.len() as u32).to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_entries() {
        let z = make(&[("NimbleBar/", b""), ("NimbleBar/a.txt", b"hello"), ("NimbleBar/b/c.txt", b"")]);
        let e = entries(&z).unwrap();
        assert_eq!(
            e.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["NimbleBar/", "NimbleBar/a.txt", "NimbleBar/b/c.txt"]
        );
        assert!(e[0].is_folder() && !e[1].is_folder());
        assert_eq!(read(&z, &e[1]).unwrap(), b"hello");
        assert_eq!(read(&z, &e[2]).unwrap(), b"");
        // One changed byte is noticed, and so is a file cut short anywhere.
        let mut bad = z.clone();
        let i = bad.windows(5).position(|w| w == b"hello").unwrap();
        bad[i] = b'j';
        assert!(read(&bad, &e[1]).unwrap_err().contains("damaged"));
        for n in 0..z.len() {
            assert!(entries(&z[..n]).is_err(), "{n}");
        }
    }

    #[test]
    fn deflated_blocks() {
        // "hello" four times, as zlib packs it.
        let packed = [0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x27, 0x01];
        assert_eq!(inflate(&packed, 23).unwrap(), b"hello hello hello hello");
        assert_eq!(inflate(&packed, 22), None);
        assert_eq!(inflate(&packed, 24), None);
        for n in 0..packed.len() - 1 {
            assert_eq!(inflate(&packed[..n], 23), None, "{n}");
        }
        assert_eq!(inflate(&[1, 3, 0, 0xFC, 0xFF, b'a', b'b', b'c'], 3).unwrap(), b"abc");
    }

    /// Random bytes never crash it or make it run on.
    #[test]
    fn nonsense_is_refused_quietly() {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..20_000 {
            let data: Vec<u8> = (0..64)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    x as u8
                })
                .collect();
            let _ = inflate(&data, 1000);
            let _ = entries(&data);
        }
    }

    #[test]
    fn names_that_leave_the_folder_are_refused() {
        assert_eq!(safe_path("NimbleBar/docs/README.md").unwrap(), ["NimbleBar", "docs", "README.md"]);
        assert_eq!(safe_path("NimbleBar/").unwrap(), ["NimbleBar"]);
        assert!(safe_path("NimbleBar/settings/icons/Put your icons here.txt").is_some());
        for bad in [
            "",
            "/",
            "/etc/x",
            "../x",
            "NimbleBar/../../x",
            "NimbleBar/./x",
            "NimbleBar//x",
            "..",
            "NimbleBar\\..\\..\\x",
            "C:/x",
            "C:x",
            "NimbleBar/x.exe:hidden",
            "\\\\server\\x",
            "NimbleBar/x.",
            "NimbleBar/.. /x",
            "NimbleBar/x ",
            "NimbleBar/nul",
            "NimbleBar/CON.txt",
            "NimbleBar/com1.log",
            "NimbleBar/lpt\u{B9}",
            "NimbleBar/a\nb",
            "NimbleBar/a*",
        ] {
            assert_eq!(safe_path(bad), None, "{bad:?}");
        }
        // Names that only look like those.
        for good in ["NimbleBar/console.txt", "NimbleBar/com10", "NimbleBar/.hidden"] {
            assert!(safe_path(good).is_some(), "{good}");
        }
    }
}
