//! An app's own buttons for its window's preview (`ITaskbarList3`), such as
//! previous, pause and next: the form they arrive in, and what a later
//! message changes about them.

/// As many as Windows takes for a window.
pub const MOST: usize = 7;

const DISABLED: u32 = 1;
const DISMISS: u32 = 2;
const NO_BACKGROUND: u32 = 4;
const HIDDEN: u32 = 8;
const NOT_A_BUTTON: u32 = 0x10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    /// Its place in the pictures sent for the window.
    Listed(u32),
    /// An icon's handle.
    Own(isize),
}

/// What a message says about one button. What it doesn't say stays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    id: u32,
    pub picture: Option<Picture>,
    tip: Option<String>,
    flags: Option<u32>,
}

impl Said {
    /// All there is to say about a button with an icon of its own.
    pub fn all(id: u32, icon: isize, tip: &str, flags: u32) -> Said {
        Said { id, picture: Some(Picture::Own(icon)), tip: Some(tip.into()), flags: Some(flags) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub id: u32,
    pub picture: Option<Picture>,
    pub tip: String,
    flags: u32,
}

impl Button {
    pub fn hidden(&self) -> bool {
        self.flags & HIDDEN != 0
    }
    pub fn disabled(&self) -> bool {
        self.flags & DISABLED != 0
    }
    /// Whether a press does anything: some only show something.
    pub fn works(&self) -> bool {
        self.flags & (DISABLED | HIDDEN | NOT_A_BUTTON) == 0
    }
    /// Whether it lights up under the pointer.
    pub fn lights(&self) -> bool {
        self.works() && self.flags & NO_BACKGROUND == 0
    }
    /// Whether a press puts the preview away.
    pub fn dismisses(&self) -> bool {
        self.flags & DISMISS != 0
    }
}

/// A count, then that many `THUMBBUTTON`s with 32-bit icon handles. None if
/// it isn't in that form.
pub fn parse(bytes: &[u8]) -> Option<Vec<Said>> {
    const SIZE: usize = 540;
    let word = |b: &[u8], at: usize| b.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let count = word(bytes, 0)? as usize;
    if !(1..=MOST).contains(&count) {
        return None;
    }
    let one = |b: &[u8]| {
        let (mask, icon) = (word(b, 0)?, word(b, 12)?);
        let text: Vec<u16> =
            b[16..SIZE - 4].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        let picture = match mask {
            // Handles are 32 bits, and sign-extended in a 64-bit program.
            m if m & 2 != 0 => Some(Picture::Own(icon as i32 as isize)),
            m if m & 1 != 0 => Some(Picture::Listed(word(b, 8)?)),
            _ => None,
        };
        Some(Said {
            id: word(b, 4)?,
            picture,
            tip: (mask & 4 != 0).then(|| String::from_utf16_lossy(&text)),
            flags: if mask & 8 != 0 { word(b, SIZE - 4) } else { None },
        })
    };
    bytes.get(4..4 + count * SIZE)?.chunks_exact(SIZE).map(one).collect()
}

/// The pictures for a window's buttons: a length, then what `ImageList_Write`
/// writes. None if that isn't there, or the pictures are too large for a
/// button by far.
pub fn image_list(bytes: &[u8]) -> Option<&[u8]> {
    let len = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
    let list = bytes.get(4..)?.get(..len)?;
    let size = |at: usize| list.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    (list.starts_with(b"IL") && size(4)? <= 256 && (1..=256).contains(&size(10)?) && (1..=256).contains(&size(12)?))
        .then_some(list)
}

/// Take in what a message says: a whole new set, or changes to some of the
/// buttons there are. Gives the icons that no button uses any more.
pub fn apply(now: &mut Vec<Button>, said: Vec<Said>, new_set: bool) -> Vec<isize> {
    let own = |p: Option<Picture>| if let Some(Picture::Own(i)) = p { Some(i) } else { None };
    let mut unused = Vec::new();
    if new_set {
        unused.extend(now.drain(..).filter_map(|b| own(b.picture)));
        now.extend(said.iter().map(|s| Button { id: s.id, picture: None, tip: String::new(), flags: 0 }));
    }
    for s in said {
        let Some(b) = now.iter_mut().find(|b| b.id == s.id) else {
            unused.extend(own(s.picture));
            continue;
        };
        if s.picture.is_some() {
            unused.extend(own(std::mem::replace(&mut b.picture, s.picture)));
        }
        if let Some(t) = s.tip {
            b.tip = t;
        }
        b.flags = s.flags.unwrap_or(b.flags);
    }
    unused
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(buttons: &[(u32, u32, u32, u32, &str, u32)]) -> Vec<u8> {
        let mut v = (buttons.len() as u32).to_le_bytes().to_vec();
        for (mask, id, image, icon, tip, flags) in buttons {
            for n in [mask, id, image, icon] {
                v.extend(n.to_le_bytes());
            }
            let mut t: Vec<u8> = tip.encode_utf16().flat_map(u16::to_le_bytes).collect();
            t.resize(520, 0);
            v.extend(t);
            v.extend(flags.to_le_bytes());
        }
        v
    }

    #[test]
    fn a_message_read() {
        let b = bytes(&[(13, 100, 2, 0, "Previous", 0), (14, 101, 0, 0xF86_2007, "Play", 1), (8, 102, 0, 0, "", 8)]);
        let v = parse(&b).unwrap();
        assert_eq!(
            v[0],
            Said { id: 100, picture: Some(Picture::Listed(2)), tip: Some("Previous".into()), flags: Some(0) }
        );
        assert_eq!(
            v[1],
            Said { id: 101, picture: Some(Picture::Own(0xF86_2007)), tip: Some("Play".into()), flags: Some(1) }
        );
        assert_eq!(v[2], Said { id: 102, picture: None, tip: None, flags: Some(8) });
        // The memory is longer than what is in it, never shorter.
        assert_eq!(parse(&[&b[..], &[0; 99]].concat()), Some(v));
        assert_eq!(parse(&b[..b.len() - 1]), None);
        for n in [0u32, 8, u32::MAX] {
            assert_eq!(parse(&[&n.to_le_bytes()[..], &b[4..]].concat()), None);
        }
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn changes_keep_the_rest() {
        let mut now = Vec::new();
        assert!(apply(&mut now, parse(&bytes(&[(14, 1, 0, 50, "Play", 2), (13, 2, 1, 0, "Next", 1)])).unwrap(), true)
            .is_empty());
        assert!(now[0].lights() && now[0].dismisses() && !now[1].works() && now[1].disabled());
        // Another picture for one: the icon it had is done with. A button
        // that isn't there is no reason to add one.
        let gone = apply(&mut now, parse(&bytes(&[(2, 1, 0, 60, "", 0), (2, 9, 0, 70, "", 0)])).unwrap(), false);
        assert_eq!(gone, [50, 70]);
        assert_eq!(
            (now.len(), now[0].picture, now[0].tip.as_str(), now[0].dismisses()),
            (2, Some(Picture::Own(60)), "Play", true)
        );
        apply(&mut now, parse(&bytes(&[(8, 1, 0, 0, "", 16), (8, 2, 0, 0, "", 8)])).unwrap(), false);
        assert!(!now[0].works() && !now[0].disabled() && now[1].hidden());
        // A new set takes the place of the old one.
        assert_eq!(apply(&mut now, parse(&bytes(&[(4, 5, 0, 0, "Mute", 0)])).unwrap(), true), [60]);
        assert_eq!((now.len(), now[0].tip.as_str()), (1, "Mute"));
    }

    #[test]
    fn pictures_in_reason() {
        let list = |w: u16, h: u16, n: u16| {
            [
                b"IL".to_vec(),
                vec![1, 1],
                n.to_le_bytes().to_vec(),
                vec![4, 0, 4, 0],
                w.to_le_bytes().to_vec(),
                h.to_le_bytes().to_vec(),
                vec![7; 30],
            ]
            .concat()
        };
        let sent = |l: &[u8]| [&(l.len() as u32).to_le_bytes()[..], l, &[0; 50]].concat();
        let good = list(20, 20, 3);
        assert_eq!(image_list(&sent(&good)), Some(&good[..]));
        for bad in [list(0, 20, 3), list(20, 9000, 3), list(20, 20, 999), b"BM".to_vec(), Vec::new()] {
            assert_eq!(image_list(&sent(&bad)), None);
        }
        assert_eq!(image_list(&sent(&good)[..20]), None);
    }
}
