//! The notify-icon wire format, as it arrives in `WM_COPYDATA` at
//! a `Shell_TrayWnd`. Pure byte parsing, so it's tested on any OS.
//!
//! `Shell_NotifyIcon` sends a fixed layout whatever the caller's bitness:
//! handles travel as 32-bit values (user handles are 32-bit significant), and
//! strings are UTF-16. Layout taken from ManagedShell's `SHELLTRAYDATA` /
//! `NOTIFYICONDATA` / `WINNOTIFYICONIDENTIFIER` definitions:
//!
//! ```text
//! SHELLTRAYDATA         off  size
//!   dwSignature           0    4   0x34753423
//!   dwMessage             4    4   NIM_*
//!   NOTIFYICONDATA32      8
//!     cbSize              8    4
//!     hWnd               12    4
//!     uID                16    4
//!     uFlags             20    4   NIF_*
//!     uCallbackMessage   24    4
//!     hIcon              28    4
//!     szTip[128]         32  256
//!     dwState           288    4
//!     dwStateMask       292    4
//!     szInfo[256]       296  512
//!     uVersion          808    4   (union with uTimeout)
//!     szInfoTitle[64]   812  128
//!     dwInfoFlags       940    4
//!     guidItem          944   16
//!     hBalloonIcon      960    4
//! ```

pub const SIGNATURE: u32 = 0x3475_3423;

pub const NIM_ADD: u32 = 0;
pub const NIM_MODIFY: u32 = 1;
pub const NIM_DELETE: u32 = 2;
pub const NIM_SETFOCUS: u32 = 3;
pub const NIM_SETVERSION: u32 = 4;

pub const NIF_MESSAGE: u32 = 0x01;
pub const NIF_ICON: u32 = 0x02;
pub const NIF_TIP: u32 = 0x04;
pub const NIF_STATE: u32 = 0x08;
pub const NIF_GUID: u32 = 0x20;

pub const NIS_HIDDEN: u32 = 0x01;

/// `COPYDATASTRUCT.dwData` values at `Shell_TrayWnd`.
pub const COPYDATA_APPBAR: usize = 0;
pub const COPYDATA_NOTIFYICON: usize = 1;
pub const COPYDATA_ICON_RECT: usize = 3;

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()))
}

fn utf16_at(b: &[u8], off: usize, chars: usize) -> Option<String> {
    let raw = b.get(off..off + chars * 2)?;
    let units: Vec<u16> = raw.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    Some(String::from_utf16_lossy(&units))
}

fn guid_at(b: &[u8], off: usize) -> Option<[u8; 16]> {
    b.get(off..off + 16).map(|s| s.try_into().unwrap())
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum IconId {
    Guid([u8; 16]),
    Hwnd { hwnd: u32, uid: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotifyIconMsg {
    pub message: u32,
    pub hwnd: u32,
    pub uid: u32,
    pub flags: u32,
    pub callback_message: u32,
    pub hicon: u32,
    pub tip: Option<String>,
    pub state: u32,
    pub state_mask: u32,
    pub version: u32,
    pub guid: Option<[u8; 16]>,
}

impl NotifyIconMsg {
    pub fn id(&self) -> IconId {
        match self.guid {
            Some(g) if self.flags & NIF_GUID != 0 && g != [0; 16] => IconId::Guid(g),
            _ => IconId::Hwnd { hwnd: self.hwnd, uid: self.uid },
        }
    }
}

/// Parse a `dwData = 1` payload. Fields past what the sender's `cbSize`
/// covers are left at zero (old apps send the short Windows 2000 struct).
pub fn parse_notify_icon(b: &[u8]) -> Option<NotifyIconMsg> {
    if u32_at(b, 0)? != SIGNATURE {
        return None;
    }
    let message = u32_at(b, 4)?;
    let cb = u32_at(b, 8)? as usize;
    let end = (8 + cb).min(b.len());
    let b = &b[..end];
    let flags = u32_at(b, 20)?;
    Some(NotifyIconMsg {
        message,
        hwnd: u32_at(b, 12)?,
        uid: u32_at(b, 16)?,
        flags,
        callback_message: u32_at(b, 24).unwrap_or(0),
        hicon: u32_at(b, 28).unwrap_or(0),
        tip: if flags & NIF_TIP != 0 { utf16_at(b, 32, 128) } else { None },
        state: u32_at(b, 288).unwrap_or(0),
        state_mask: u32_at(b, 292).unwrap_or(0),
        version: u32_at(b, 808).unwrap_or(0),
        guid: guid_at(b, 944),
    })
}

/// `dwData = 3`: `Shell_NotifyIconGetRect` asking where an icon is.
/// ```text
/// dwMagic 0, dwMessage 4 (1 = top-left, 2 = bottom-right), cbSize 8,
/// dwPadding 12, hWnd 16, uID 20, guidItem 24
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconRectQuery {
    pub corner: u32,
    pub id: IconId,
}

pub fn parse_icon_rect_query(b: &[u8]) -> Option<IconRectQuery> {
    if u32_at(b, 0)? != SIGNATURE {
        return None;
    }
    let corner = u32_at(b, 4)?;
    let hwnd = u32_at(b, 16)?;
    let uid = u32_at(b, 20)?;
    let guid = guid_at(b, 24).unwrap_or([0; 16]);
    let id = if guid != [0; 16] { IconId::Guid(guid) } else { IconId::Hwnd { hwnd, uid } };
    Some(IconRectQuery { corner, id })
}

/// What a click on an icon sends to its owner, per `NIM_SETVERSION`.
/// Returns `(wParam, lParam)` for `PostMessage(hwnd, uCallbackMessage, ..)`.
pub fn callback_params(version: u32, uid: u32, mouse_msg: u32, x: i32, y: i32) -> (usize, isize) {
    if version >= 4 {
        let wparam = (x as u16 as usize) | ((y as u16 as usize) << 16);
        let lparam = (mouse_msg & 0xFFFF) as isize | (((uid & 0xFFFF) as isize) << 16);
        (wparam, lparam)
    } else {
        (uid as usize, mouse_msg as isize)
    }
}

// ------------------------------------------------- the remembered layout

use std::collections::HashSet;

/// `nimblebar-tray.txt`: one `show <key>` or `hide <key>` line per icon, in
/// order. Returns the order and the keys the user moved to the overflow.
pub fn parse_layout(text: &str) -> (Vec<String>, HashSet<String>) {
    let mut order = Vec::new();
    let mut hidden = HashSet::new();
    for line in text.lines() {
        if let Some((kind, key)) = line.trim().split_once(' ') {
            let key = key.trim().to_string();
            if key.is_empty() || order.contains(&key) || !(kind == "show" || kind == "hide") {
                continue;
            }
            if kind == "hide" {
                hidden.insert(key.clone());
            }
            order.push(key);
        }
    }
    (order, hidden)
}

pub fn format_layout(order: &[String], hidden: &HashSet<String>) -> String {
    order.iter().map(|k| format!("{} {}\n", if hidden.contains(k) { "hide" } else { "show" }, k)).collect()
}

/// Put `key` at `index` of the bar (`to_overflow` false) or the overflow,
/// given the current keys of each area without `key`. Icons that aren't
/// running now keep their remembered places at the end. Returns the new order
/// and overflow set.
#[allow(clippy::too_many_arguments)]
pub fn place(
    key: &str,
    to_overflow: bool,
    index: usize,
    mut bar: Vec<String>,
    mut overflow: Vec<String>,
    old_order: &[String],
    present: &[String],
    old_hidden: &HashSet<String>,
) -> (Vec<String>, HashSet<String>) {
    let target = if to_overflow { &mut overflow } else { &mut bar };
    target.insert(index.min(target.len()), key.to_string());
    let mut hidden: HashSet<String> = old_hidden.iter().filter(|k| !present.contains(k)).cloned().collect();
    hidden.extend(overflow.iter().cloned());
    let mut order: Vec<String> = bar.into_iter().chain(overflow).collect();
    order.extend(old_order.iter().filter(|k| !present.contains(k) && k.as_str() != key).cloned());
    (order, hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn build(message: u32, hwnd: u32, uid: u32, flags: u32, tip: &str, version: u32, guid: [u8; 16]) -> Vec<u8> {
        let mut b = vec![0u8; 8 + 956];
        b[0..4].copy_from_slice(&SIGNATURE.to_le_bytes());
        b[4..8].copy_from_slice(&message.to_le_bytes());
        b[8..12].copy_from_slice(&956u32.to_le_bytes());
        b[12..16].copy_from_slice(&hwnd.to_le_bytes());
        b[16..20].copy_from_slice(&uid.to_le_bytes());
        b[20..24].copy_from_slice(&flags.to_le_bytes());
        b[24..28].copy_from_slice(&0x8001u32.to_le_bytes());
        b[28..32].copy_from_slice(&0x1234u32.to_le_bytes());
        for (i, u) in tip.encode_utf16().enumerate() {
            b[32 + 2 * i..34 + 2 * i].copy_from_slice(&u.to_le_bytes());
        }
        b[288..292].copy_from_slice(&NIS_HIDDEN.to_le_bytes());
        b[808..812].copy_from_slice(&version.to_le_bytes());
        b[944..960].copy_from_slice(&guid);
        b
    }

    #[test]
    fn full_struct() {
        let b = build(NIM_ADD, 0xABCD, 7, NIF_MESSAGE | NIF_ICON | NIF_TIP, "Discord", 4, [0; 16]);
        let m = parse_notify_icon(&b).unwrap();
        assert_eq!(m.message, NIM_ADD);
        assert_eq!(m.hwnd, 0xABCD);
        assert_eq!(m.uid, 7);
        assert_eq!(m.callback_message, 0x8001);
        assert_eq!(m.hicon, 0x1234);
        assert_eq!(m.tip.as_deref(), Some("Discord"));
        assert_eq!(m.state, NIS_HIDDEN);
        assert_eq!(m.version, 4);
        assert_eq!(m.id(), IconId::Hwnd { hwnd: 0xABCD, uid: 7 });
    }

    #[test]
    fn guid_identity_needs_flag() {
        let g = [9u8; 16];
        let b = build(NIM_MODIFY, 1, 2, NIF_GUID, "", 4, g);
        assert_eq!(parse_notify_icon(&b).unwrap().id(), IconId::Guid(g));
        let b = build(NIM_MODIFY, 1, 2, 0, "", 4, g);
        assert_eq!(parse_notify_icon(&b).unwrap().id(), IconId::Hwnd { hwnd: 1, uid: 2 });
    }

    #[test]
    fn short_struct_and_bad_signature() {
        let mut b = build(NIM_ADD, 5, 6, NIF_ICON, "", 4, [0; 16]);
        // An old app's 88-byte struct: tip is 64 chars and nothing follows.
        b[8..12].copy_from_slice(&88u32.to_le_bytes());
        let m = parse_notify_icon(&b).unwrap();
        assert_eq!(m.version, 0);
        assert_eq!(m.guid, None);
        b[0] = 0;
        assert!(parse_notify_icon(&b).is_none());
        assert!(parse_notify_icon(&[1, 2, 3]).is_none());
    }

    #[test]
    fn icon_rect_query() {
        let mut b = vec![0u8; 40];
        b[0..4].copy_from_slice(&SIGNATURE.to_le_bytes());
        b[4..8].copy_from_slice(&2u32.to_le_bytes());
        b[16..20].copy_from_slice(&77u32.to_le_bytes());
        b[20..24].copy_from_slice(&3u32.to_le_bytes());
        assert_eq!(
            parse_icon_rect_query(&b).unwrap(),
            IconRectQuery { corner: 2, id: IconId::Hwnd { hwnd: 77, uid: 3 } }
        );
    }

    #[test]
    fn layout_round_trip_and_place() {
        let (order, hidden) = parse_layout("show a|1\nhide b|2\nshow c|3\njunk\nshow a|1\n");
        assert_eq!(order, ["a|1", "b|2", "c|3"]);
        assert!(hidden.contains("b|2") && hidden.len() == 1);
        assert_eq!(format_layout(&order, &hidden), "show a|1\nhide b|2\nshow c|3\n");

        // "gone|9" isn't running: it keeps its place at the end.
        let old: Vec<String> = ["a|1", "gone|9", "b|2", "c|3"].iter().map(|s| s.to_string()).collect();
        let mut old_hidden: HashSet<String> = ["b|2".to_string(), "gone|9".to_string()].into();
        let present: Vec<String> = ["a|1", "b|2", "c|3"].iter().map(|s| s.to_string()).collect();
        // Move c to the front of the bar.
        let (o, h) = place("c|3", false, 0, vec!["a|1".into()], vec!["b|2".into()], &old, &present, &old_hidden);
        assert_eq!(o, ["c|3", "a|1", "b|2", "gone|9"]);
        assert!(h.contains("b|2") && h.contains("gone|9") && !h.contains("c|3"));
        // Move a into the overflow, after b.
        old_hidden = h;
        let (o, h) = place("a|1", true, 5, vec!["c|3".into()], vec!["b|2".into()], &o, &present, &old_hidden);
        assert_eq!(o, ["c|3", "b|2", "a|1", "gone|9"]);
        assert!(h.contains("a|1"));
    }

    #[test]
    fn callbacks() {
        // v4: wParam = x,y; lParam = LOWORD msg, HIWORD uID.
        assert_eq!(callback_params(4, 3, 0x0205, 10, 20), (10 | 20 << 16, 0x0205 | 3 << 16));
        // Old: wParam = uID, lParam = msg.
        assert_eq!(callback_params(0, 3, 0x0205, 10, 20), (3, 0x0205));
    }
}
