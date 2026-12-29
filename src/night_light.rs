//! Whether night light is on, and switching it, from the registry value
//! Windows keeps it in. Pure: `win::quiet` reads and writes the value.
//!
//! Microsoft doesn't document the value, so only one exact form is accepted:
//! every byte must be one this file knows, and writing back what was read
//! must give the same bytes. Anything else is left alone, and the button
//! opens Windows' page instead.
//!
//! The form (Bond's compact binary, one value inside another):
//!
//! ```text
//! 43 42 01 00          header
//! 0A 02 01 00          field 0: { field 0: true }
//! 2A                   field 1: {
//!   06 <number>          field 0: when it was written, in Unix seconds
//!   2A                   field 1: {
//!     2B 0E <count>        field 1: a list of that many bytes:
//!       43 42 01 00          header
//!       10 00                field 0: there while night light is on
//!       D0 0A <0 or 2>       field 10: 2 when a person switched it, left
//!                            out or 0 when its schedule did
//!       C6 14 <number>       field 20: when it was switched, in 100 ns
//!                            since 1601
//!       00                 end
//! 00 00 00             } } end
//! ```

const HEADER: [u8; 4] = [0x43, 0x42, 1, 0];
/// The outer value up to its time, and from its time to the list's length.
const BEFORE_TIME: [u8; 6] = [0x0A, 2, 1, 0, 0x2A, 6];
const BEFORE_LIST: [u8; 3] = [0x2A, 0x2B, 0x0E];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value {
    pub on: bool,
    /// When Windows (or NimbleBar) wrote it, in Unix seconds.
    written: u64,
    /// The field that says who switched it, as it stands.
    by: Option<u8>,
    /// When it was switched, as a Windows file time.
    switched: u64,
}

/// Bond's number: seven bits a byte, the lowest first.
fn put_number(out: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn expect(&mut self, bytes: &[u8]) -> Option<()> {
        self.0 = self.0.strip_prefix(bytes)?;
        Some(())
    }

    fn byte(&mut self) -> Option<u8> {
        let (first, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(*first)
    }

    fn number(&mut self) -> Option<u64> {
        let mut n = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            let bits = (b & 0x7F) as u64;
            if shift == 63 && bits > 1 {
                return None;
            }
            n |= bits << shift;
            if b & 0x80 == 0 {
                return Some(n);
            }
        }
        None
    }
}

/// The value in its one known form, or nothing.
pub fn read(data: &[u8]) -> Option<Value> {
    let mut r = Reader(data);
    r.expect(&HEADER)?;
    r.expect(&BEFORE_TIME)?;
    let written = r.number()?;
    r.expect(&BEFORE_LIST)?;
    r.number()?;
    r.expect(&HEADER)?;
    let on = r.expect(&[0x10, 0]).is_some();
    let by = match r.expect(&[0xD0, 0x0A]) {
        Some(()) => Some(r.byte().filter(|b| matches!(b, 0 | 2))?),
        None => None,
    };
    r.expect(&[0xC6, 0x14])?;
    let switched = r.number()?;
    r.expect(&[0; 4])?;
    let v = Value { on, written, by, switched };
    // Every length and number written the way Windows writes them.
    (r.0.is_empty() && write(&v) == data).then_some(v)
}

fn write(v: &Value) -> Vec<u8> {
    let mut list = HEADER.to_vec();
    if v.on {
        list.extend([0x10, 0]);
    }
    if let Some(by) = v.by {
        list.extend([0xD0, 0x0A, by]);
    }
    list.extend([0xC6, 0x14]);
    put_number(&mut list, v.switched);
    list.push(0);
    let mut out = HEADER.to_vec();
    out.extend(BEFORE_TIME);
    put_number(&mut out, v.written);
    out.extend(BEFORE_LIST);
    put_number(&mut out, list.len() as u64);
    out.extend(list);
    out.extend([0; 3]);
    out
}

/// The value that turns night light on or off, made from the one there now,
/// as Windows' own switch makes it: switched by a person, at this moment.
/// The time it was written moves on by two seconds at least, since Windows
/// passes over a value older than the last one it saw. Nothing when the
/// value there isn't in the known form, is already as asked, or has a time
/// more than a day ahead of the clock.
pub fn switched(data: &[u8], on: bool, unix_seconds: u64) -> Option<Vec<u8>> {
    const DAY: u64 = 24 * 60 * 60;
    const TO_1601: u64 = 11_644_473_600;
    let was = read(data)?;
    if was.on == on || was.written > unix_seconds.checked_add(DAY)? {
        return None;
    }
    let written = unix_seconds.max(was.written + 2);
    let switched = unix_seconds.checked_add(TO_1601)?.checked_mul(10_000_000)?;
    let new = write(&Value { on, written, by: Some(2), switched });
    // What is about to be written must itself read as what was asked for.
    read(&new).is_some_and(|v| v.on == on).then_some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    }

    /// On, switched by a person.
    const ON: &str = "434201000A0201002A0680A8D6B9062A2B0E15434201001000D00A02C61480C0F0C5EAE3E5ED0100000000";
    const NOW: u64 = 1_800_000_000;

    #[test]
    fn reads_the_known_form_and_writes_it_back() {
        let v = read(&bytes(ON)).unwrap();
        assert!(v.on);
        assert_eq!(write(&v), bytes(ON));
        for by in [None, Some(0), Some(2)] {
            for on in [true, false] {
                let v = Value { on, by, ..v };
                assert_eq!(read(&write(&v)), Some(v));
            }
        }
    }

    #[test]
    fn switches_off_and_on_again() {
        let off = switched(&bytes(ON), false, NOW).unwrap();
        // The two bytes that say "on" are gone, and the count is two less.
        assert_eq!(off.len(), bytes(ON).len() - 2);
        assert_eq!((off[18], bytes(ON)[18]), (0x13, 0x15));
        let v = read(&off).unwrap();
        assert_eq!((v.on, v.written, v.by), (false, NOW, Some(2)));
        assert_eq!(v.switched / 10_000_000 - 11_644_473_600, NOW);
        // Again in the same second: the time still moves on.
        let on = switched(&off, true, NOW).unwrap();
        assert_eq!(read(&on).map(|v| (v.on, v.written)), Some((true, NOW + 2)));
        // Already as asked.
        assert_eq!(switched(&on, true, NOW), None);
    }

    #[test]
    fn anything_else_is_left_alone() {
        let good = bytes(ON);
        assert_eq!(read(&[]), None);
        for n in 0..good.len() {
            assert_eq!(read(&good[..n]), None, "cut at {n}");
        }
        let mut longer = good.clone();
        longer.push(0);
        assert_eq!(read(&longer), None);
        // No changed byte is taken for another form, but for the numbers.
        let numbers = [10..15usize, 30..39].into_iter().flatten().collect::<Vec<_>>();
        for i in (0..good.len()).filter(|i| !numbers.contains(i)) {
            for b in 0..=255u8 {
                let mut bad = good.clone();
                bad[i] = b;
                if b != good[i] && !(i == 27 && b == 0) {
                    assert_eq!(switched(&bad, false, NOW), None, "byte {i} as {b:02X}");
                }
            }
        }
        // A number written longer than it needs to be.
        let v = read(&good).unwrap();
        let mut padded = write(&Value { written: 5, ..v });
        padded.splice(10..11, [0x85, 0]);
        assert_eq!(read(&padded), None);
        // Another field in the list, with the count to match.
        let mut more = good.clone();
        more[18] += 3;
        more.splice(good.len() - 4..good.len() - 4, [0xC2, 0x1E, 0]);
        assert_eq!(read(&more), None);
        // A time from the future.
        assert_eq!(switched(&write(&Value { written: NOW * 2, ..v }), false, NOW), None);
    }
}
