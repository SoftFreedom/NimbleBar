//! NimbleBar's own right-click menus, drawn dark with slightly larger text.
//!
//! Win32 popup menus can't be restyled directly, so every item is owner
//! drawn: the owner window forwards `WM_MEASUREITEM` and `WM_DRAWITEM` here.
//! The menu frame itself is darkened through uxtheme's (undocumented but
//! long-stable) "preferred app mode", the same switch Explorer uses.
//! Tray icons keep their own app's native menus; this is only for ours.

use super::util::*;
use crate::edge::Edge;
use crate::theme::{blend, Rgb};
use std::cell::{Cell, RefCell};
use windows::core::{PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::MSAAMENUINFO;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_DISABLED, ODS_SELECTED, ODT_MENU};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_APPS, VK_DOWN, VK_F10, VK_RETURN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Entry {
    Item(usize, String),
    /// An item with a menu of its own, on a right-click or the menu key:
    /// [`popup`] then gives nothing, and [`asked_more`] says which.
    More(usize, String),
    /// The name of the rows under it.
    Heading(String),
    Separator,
}

/// The longest text a row shows, in characters.
const MOST: usize = 48;

/// `text` on one line, its middle left out if it's too long: the end of a
/// file's name says as much as its start.
fn fitted(text: &str) -> String {
    let c: Vec<char> = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if c.len() <= MOST {
        return c.into_iter().collect();
    }
    let end = MOST / 3;
    let start = MOST - end - 1;
    c[..start].iter().collect::<String>().trim_end().to_string()
        + "\u{2026}"
        + c[c.len() - end..].iter().collect::<String>().trim_start()
}

struct Style {
    font: HFONT,
    bg: Rgb,
    hover: Rgb,
    /// The text on `hover`.
    hover_fg: Rgb,
    fg: Rgb,
    line: Rgb,
    item_h: i32,
    sep_h: i32,
    pad: i32,
    texts: Vec<String>,
    rows: Vec<Row>,
}

/// What Windows keeps for a row and hands back to draw it. It begins with
/// what tells screen readers the row's words, which are otherwise only ever
/// drawn.
#[repr(C)]
struct Row {
    said: MSAAMENUINFO,
    /// Into `texts`, or `SEP`.
    index: usize,
    /// What `said` points to.
    _words: Vec<u16>,
}

impl Row {
    fn of(index: usize, e: &Entry) -> Row {
        let (index, text) = match e {
            Entry::Item(_, t) | Entry::More(_, t) | Entry::Heading(t) => (index, t.as_str()),
            Entry::Separator => (SEP, ""),
        };
        let mut words = wide(text);
        let said = MSAAMENUINFO {
            dwMSAASignature: MSAA_MENU_SIG,
            cchWText: words.len() as u32 - 1,
            pszWText: PWSTR(words.as_mut_ptr()),
        };
        Row { said, index, _words: words }
    }

    /// What Windows is given for it.
    fn data(&self) -> usize {
        &self.said as *const MSAAMENUINFO as usize
    }
}

impl Style {
    /// Which row this is the data of.
    fn index(&self, data: usize) -> Option<usize> {
        self.rows.iter().find(|r| r.data() == data).map(|r| r.index)
    }
}

/// What Windows is given for row `i`.
fn data_of(i: usize) -> usize {
    STYLE.with(|s| s.borrow().as_ref().map_or(0, |s| s.rows[i].data()))
}

thread_local! {
    static STYLE: RefCell<Option<Style>> = const { RefCell::new(None) };
    /// The row right-clicked in the menu that is up, by its place.
    static RIGHT: Cell<Option<usize>> = const { Cell::new(None) };
    /// What [`asked_more`] says.
    static MORE: Cell<Option<usize>> = const { Cell::new(None) };
    /// The menu that is up.
    static UP: Cell<isize> = const { Cell::new(0) };
}

/// The item whose own menu was asked for in the menu that has just closed.
pub fn asked_more() -> Option<usize> {
    MORE.take()
}

/// `WM_MENURBUTTONUP`: a right-click on row `wp` of a menu with
/// [`Entry::More`] in it. The menu closes, and [`show`] sees to the rest.
pub fn right_click(wp: WPARAM) {
    let state = unsafe { GetMenuState(HMENU(UP.get() as *mut _), wp.0 as u32, MF_BYPOSITION) };
    // Not on a heading or a line, nor beside the rows.
    if state != u32::MAX && state & (MF_GRAYED | MF_SEPARATOR).0 == 0 {
        RIGHT.set(Some(wp.0));
        let _ = unsafe { EndMenu() };
    }
}

/// Sees the keys of this thread's own menu while it is up: the menu key and
/// Shift+F10 are a right-click on the row that is lit.
unsafe extern "system" fn menu_key(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == MSGF_MENU as i32 {
        let m = unsafe { &*(lp.0 as *const MSG) };
        let key = m.wParam.0 as u16;
        let shift = || unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        if matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN) && (key == VK_APPS.0 || key == VK_F10.0 && shift()) {
            let menu = HMENU(UP.get() as *mut _);
            let lit = |i: &i32| unsafe { GetMenuState(menu, *i as u32, MF_BYPOSITION) } & MF_HILITE.0 != 0;
            if let Some(i) = (0..unsafe { GetMenuItemCount(Some(menu)) }).find(lit) {
                right_click(WPARAM(i as usize));
            }
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

const SEP: usize = usize::MAX;

/// `MSAA_MENU_SIG` of oleacc.h: what follows is an `MSAAMENUINFO`.
const MSAA_MENU_SIG: u32 = 0xAA0D_F00D;

/// Ask uxtheme to draw menu frames dark. Ordinal 135 is
/// `SetPreferredAppMode` (2 = force dark), 136 `FlushMenuThemes`.
fn dark_frames() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| unsafe {
        let name = wide("uxtheme.dll");
        let Ok(m) = LoadLibraryW(PCWSTR(name.as_ptr())) else { return };
        // SAFETY: these two exports have no names or documentation. Their signatures
        // have been the same since Windows 10 1903, and NimbleBar runs on Windows 11
        // only.
        if let Some(f) = GetProcAddress(m, PCSTR(135usize as *const u8)) {
            let set: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set(2);
        }
        if let Some(f) = GetProcAddress(m, PCSTR(136usize as *const u8)) {
            let flush: extern "system" fn() = std::mem::transmute(f);
            flush();
        }
    });
}

/// Show `entries` at the cursor, or `at` a point for the keyboard with the
/// first row chosen, opening away from the bar's `edge`, and
/// return the chosen id (0 = none).
/// The caller must not hold the app borrowed: this runs a modal loop.
pub fn popup(owner: HWND, entries: &[Entry], fg: Rgb, bg: Rgb, dpi: u32, edge: Edge, at: Option<(i32, i32)>) -> usize {
    let mut pt = windows::Win32::Foundation::POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    if at.is_some() {
        first_row(owner, entries);
    }
    let align = match edge {
        Edge::Bottom => TPM_BOTTOMALIGN,
        Edge::Top | Edge::Left => TPM_TOPALIGN,
        Edge::Right => TPM_RIGHTALIGN,
    };
    show(owner, entries, fg, bg, dpi, at.unwrap_or((pt.x, pt.y)), align)
}

/// The menu about to open takes these as its first keys: down to the first
/// row that does something, past any heading above it.
fn first_row(owner: HWND, entries: &[Entry]) {
    let headings = entries
        .iter()
        .take_while(|e| !matches!(e, Entry::Item(..) | Entry::More(..)))
        .filter(|e| matches!(e, Entry::Heading(_)))
        .count();
    for _ in 0..=headings {
        let _ = unsafe { PostMessageW(Some(owner), WM_KEYDOWN, WPARAM(VK_DOWN.0 as usize), LPARAM(0)) };
    }
}

/// The same, opening downwards from `below` (screen coordinates), as a
/// dropdown does.
pub fn popup_at(owner: HWND, entries: &[Entry], fg: Rgb, bg: Rgb, dpi: u32, below: (i32, i32)) -> usize {
    // Opened with a key, which is still down.
    if [VK_RETURN, VK_SPACE].iter().any(|k| unsafe { GetKeyState(k.0 as i32) } < 0) {
        first_row(owner, entries);
    }
    show(owner, entries, fg, bg, dpi, below, TPM_TOPALIGN)
}

/// Have rows measured and drawn as these from now on. The font is the
/// caller's to delete.
fn set_style(entries: &[Entry], fg: Rgb, bg: Rgb, dpi: u32) -> HFONT {
    let p = |d: i32| px(d, dpi);
    let font = super::surface::text_font(p(15), 400);
    let (hover, hover_fg) = super::app::contrast().map_or((blend(bg, fg, 0.12), fg), |t| t.chosen(bg));
    STYLE.with(|s| {
        *s.borrow_mut() = Some(Style {
            font,
            bg,
            hover,
            hover_fg,
            fg,
            line: blend(bg, fg, 0.18),
            item_h: p(34),
            sep_h: p(9),
            pad: p(18),
            texts: entries
                .iter()
                .map(|e| match e {
                    Entry::Item(_, t) | Entry::More(_, t) | Entry::Heading(t) => fitted(t),
                    Entry::Separator => String::new(),
                })
                .collect(),
            rows: entries.iter().enumerate().map(|(i, e)| Row::of(i, e)).collect(),
        })
    });
    font
}

/// The rows drawn one under the other, as in the menu, for pictures.
#[cfg(test)]
pub fn picture(entries: &[Entry], fg: Rgb, bg: Rgb, dpi: u32) -> super::surface::Surface {
    let font = set_style(entries, fg, bg, dpi);
    let sizes: Vec<(i32, i32)> = (0..entries.len())
        .map(|i| {
            let mut m = MEASUREITEMSTRUCT { CtlType: ODT_MENU, itemData: data_of(i), ..Default::default() };
            measure(LPARAM(&mut m as *mut _ as isize));
            (m.itemWidth as i32, m.itemHeight as i32)
        })
        .collect();
    let (w, h) = (sizes.iter().map(|s| s.0).max().unwrap_or(1) + px(16, dpi), sizes.iter().map(|s| s.1).sum());
    let s = super::surface::Surface::new(w, h).unwrap();
    let mut y = 0;
    for (i, (_, h)) in sizes.iter().enumerate() {
        let off = if matches!(entries[i], Entry::Heading(_)) { ODS_DISABLED } else { Default::default() };
        let d = DRAWITEMSTRUCT {
            CtlType: ODT_MENU,
            itemData: data_of(i),
            itemState: off,
            hDC: s.dc(),
            rcItem: RECT { left: 0, top: y, right: w, bottom: y + h },
            ..Default::default()
        };
        draw(LPARAM(&d as *const _ as isize));
        y += h;
    }
    STYLE.with(|s| s.borrow_mut().take());
    super::surface::delete_font(font);
    s
}

// For the tests: with a list here, a menu goes into it as a picture instead of
// opening, and nothing in it is chosen.
#[cfg(test)]
thread_local!(pub static PICTURES: std::cell::RefCell<Option<Vec<super::surface::Surface>>> = const { std::cell::RefCell::new(None) });

fn show(
    owner: HWND,
    entries: &[Entry],
    fg: Rgb,
    bg: Rgb,
    dpi: u32,
    (x, y): (i32, i32),
    align: TRACK_POPUP_MENU_FLAGS,
) -> usize {
    #[cfg(test)]
    if let Some(v) = PICTURES.with(|p| p.borrow_mut().as_mut().map(std::mem::take)) {
        let mut v = v;
        v.push(picture(entries, fg, bg, dpi));
        for e in entries {
            if let Entry::Item(_, t) | Entry::More(_, t) | Entry::Heading(t) = e {
                super::surface::DRAWN.with(|d| d.borrow_mut().push(t.clone()));
            }
        }
        PICTURES.with(|p| *p.borrow_mut() = Some(v));
        return 0;
    }
    dark_frames();
    let font = set_style(entries, fg, bg, dpi);
    let cmd = unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            super::surface::delete_font(font);
            return 0;
        };
        let brush = CreateSolidBrush(COLORREF(bg.colorref()));
        let info = MENUINFO {
            cbSize: std::mem::size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND,
            hbrBack: brush,
            ..Default::default()
        };
        let _ = SetMenuInfo(menu, &info);
        for (i, e) in entries.iter().enumerate() {
            let data = PCWSTR(data_of(i) as *const u16);
            match e {
                Entry::Item(id, _) | Entry::More(id, _) => {
                    let _ = AppendMenuW(menu, MF_OWNERDRAW, *id, data);
                }
                Entry::Heading(_) => {
                    let _ = AppendMenuW(menu, MF_OWNERDRAW | MF_DISABLED | MF_GRAYED, 0, data);
                }
                Entry::Separator => {
                    let _ = AppendMenuW(menu, MF_OWNERDRAW | MF_SEPARATOR, 0, data);
                }
            }
        }
        let _ = SetForegroundWindow(owner);
        // Windows tells of a right-click on a row only where the right
        // button doesn't choose rows by itself.
        let more = entries.iter().any(|e| matches!(e, Entry::More(..)));
        RIGHT.set(None);
        MORE.set(None);
        UP.set(menu.0 as isize);
        let keys =
            if more { SetWindowsHookExW(WH_MSGFILTER, Some(menu_key), None, GetCurrentThreadId()).ok() } else { None };
        let right = if more { TPM_LEFTBUTTON } else { TPM_RIGHTBUTTON };
        let mut cmd = TrackPopupMenu(menu, TPM_RETURNCMD | right | align, x, y, None, owner, None);
        if let Some(k) = keys {
            let _ = UnhookWindowsHookEx(k);
        }
        match RIGHT.take().and_then(|i| entries.get(i)) {
            Some(Entry::More(id, _)) => MORE.set(Some(*id)),
            Some(Entry::Item(id, _)) => cmd.0 = *id as i32,
            _ => {}
        }
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        let _ = DeleteObject(brush.into());
        cmd.0 as usize
    };
    if let Some(s) = STYLE.with(|s| s.borrow_mut().take()) {
        super::surface::delete_font(s.font);
    }
    cmd
}

/// `WM_MENUCHAR`: a letter goes to the next row that starts with it.
pub fn letter(wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    const MNC_SELECT: isize = 3;
    let c = char::from_u32(wp.0 as u32 & 0xFFFF)?.to_lowercase().next()?;
    let menu = HMENU(lp.0 as *mut _);
    STYLE.with(|s| {
        let s = s.borrow();
        let texts = &s.as_ref()?.texts;
        let state = |i: usize| unsafe { GetMenuState(menu, i as u32, MF_BYPOSITION) };
        let n = texts.len();
        let from = (0..n).find(|&i| state(i) & MF_HILITE.0 != 0).map_or(0, |i| i + 1);
        let at = (from..from + n)
            .map(|i| i % n)
            .find(|&i| state(i) & MF_GRAYED.0 == 0 && texts[i].to_lowercase().starts_with(c))?;
        Some(LRESULT((MNC_SELECT << 16) | at as isize))
    })
}

/// `WM_MEASUREITEM` for one of our menus. Returns false if it isn't ours.
pub fn measure(lp: LPARAM) -> bool {
    let m = unsafe { &mut *(lp.0 as *mut MEASUREITEMSTRUCT) };
    if m.CtlType != ODT_MENU {
        return false;
    }
    STYLE.with(|s| {
        let s = s.borrow();
        let Some(s) = s.as_ref() else { return false };
        let Some(row) = s.index(m.itemData) else { return false };
        if row == SEP {
            m.itemWidth = 0;
            m.itemHeight = s.sep_h as u32;
            return true;
        }
        let text = s.texts.get(row).cloned().unwrap_or_default();
        let w = wide(&text);
        let mut size = Default::default();
        unsafe {
            let dc = GetDC(None);
            let old = SelectObject(dc, s.font.into());
            let _ = GetTextExtentPoint32W(dc, &w[..w.len() - 1], &mut size);
            SelectObject(dc, old);
            ReleaseDC(None, dc);
        }
        // Windows adds room for a check mark on the left; pad the right to match.
        m.itemWidth = (size.cx + s.pad * 2) as u32;
        m.itemHeight = s.item_h as u32;
        true
    })
}

/// `WM_DRAWITEM` for one of our menus. Returns false if it isn't ours.
pub fn draw(lp: LPARAM) -> bool {
    let d = unsafe { &*(lp.0 as *const DRAWITEMSTRUCT) };
    if d.CtlType != ODT_MENU {
        return false;
    }
    STYLE.with(|s| {
        let s = s.borrow();
        let Some(s) = s.as_ref() else { return false };
        let Some(row) = s.index(d.itemData) else { return false };
        let dc = d.hDC;
        let rc = d.rcItem;
        let fill = |r: RECT, c: Rgb| unsafe {
            let b = CreateSolidBrush(COLORREF(c.colorref()));
            FillRect(dc, &r, b);
            let _ = DeleteObject(b.into());
        };
        fill(rc, s.bg);
        if row == SEP {
            let mid = (rc.top + rc.bottom) / 2;
            fill(RECT { left: rc.left + s.pad / 2, top: mid, right: rc.right - s.pad / 2, bottom: mid + 1 }, s.line);
            return true;
        }
        let selected = (d.itemState.0 & ODS_SELECTED.0) != 0;
        let disabled = (d.itemState.0 & ODS_DISABLED.0) != 0;
        if selected && !disabled {
            let inset = s.pad / 4;
            fill(
                RECT { left: rc.left + inset, top: rc.top + 1, right: rc.right - inset, bottom: rc.bottom - 1 },
                s.hover,
            );
        }
        let text = s.texts.get(row).cloned().unwrap_or_default();
        let mut w: Vec<u16> = text.encode_utf16().collect();
        let mut r = RECT { left: rc.left + s.pad, ..rc };
        unsafe {
            let old = SelectObject(dc, s.font.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(
                dc,
                COLORREF(
                    if disabled {
                        blend(s.bg, s.fg, 0.45)
                    } else if selected {
                        s.hover_fg
                    } else {
                        s.fg
                    }
                    .colorref(),
                ),
            );
            DrawTextW(dc, &mut w, &mut r, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_NOPREFIX);
            SelectObject(dc, old);
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_rows_keep_both_ends() {
        assert_eq!(fitted("a short one"), "a short one");
        let long = fitted("A report with a very long name indeed, the second draft of three.docx");
        assert!(long.chars().count() <= MOST);
        assert!(long.starts_with("A report with") && long.ends_with("of three.docx"), "{long}");
        assert_eq!(fitted("two\nlines"), "two lines");
    }
}
