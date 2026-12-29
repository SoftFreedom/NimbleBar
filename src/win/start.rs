//! NimbleBar's own Start menu: one box that searches
//! installed apps and Windows Settings pages, nothing else (no files, no
//! web), opened by the Start button and the Windows key when
//! `start_menu = nimblebar`. Dark, DPI-crisp, keyboard-driven: type to
//! filter, arrows to move, Enter to open, Esc to close.
//!
//! Apps come from the shell's AppsFolder (Start menu shortcuts and Store
//! apps alike), read on a worker when the bar starts and again each time
//! the menu opens. Ranking is `crate::search`. Icons are fetched on the
//! shell worker for the rows on screen and kept for the session.

use super::surface::{delete_font, text_font, Surface};
use super::util::{post_box, px, wide, WM_APP_START, WM_APP_START_CLOSE};
use crate::edge::Align;
use crate::parts::{self, id, Part, Role};
use crate::search::{self, Entry, Kind};
use crate::theme::{blend, Theme};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, DT_LEFT, DT_RIGHT, HFONT, PAINTSTRUCT};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "NimbleBarStart";
const W: i32 = 520;
const ROWS: usize = 10;
const ROW_H: i32 = 44;
const SEARCH_H: i32 = 52;
const PAD: i32 = 12;
const ICON: i32 = 24;

/// What the worker sends: the apps found, or an icon for one.
pub enum Msg {
    Apps(Vec<(String, String)>),
    Icon { target: String, hicon: isize },
}

struct Menu {
    hwnd: HWND,
    dpi: u32,
    theme: Theme,
    fill: crate::theme::Rgb,
    surface: Option<Surface>,
    body: HFONT,
    big: HFONT,
    small: HFONT,
    query: String,
    /// The results shown, as indexes into `ENTRIES`.
    results: Vec<usize>,
    sel: usize,
    top: usize,
    hover: Option<usize>,
}

thread_local! {
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
    static ENTRIES: RefCell<Vec<Entry>> = RefCell::new(search::settings_entries());
    static ICONS: RefCell<HashMap<String, isize>> = RefCell::new(HashMap::new());
    /// When it last closed: a click on the Start button first takes the
    /// focus away (closing it), and mustn't then open it again.
    static CLOSED_AT: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    /// The window in front before it opened.
    static BEHIND: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

fn with_menu<R>(f: impl FnOnce(&mut Menu) -> R) -> Option<R> {
    MENU.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub fn register(hinst: HINSTANCE) {
    let n = wide(CLASS);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(proc_),
        hInstance: hinst,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        lpszClassName: PCWSTR(n.as_ptr()),
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) };
}

pub fn is_open() -> bool {
    MENU.with(|m| m.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

pub fn hwnd_if_open() -> Option<HWND> {
    MENU.with(|m| m.try_borrow().ok().and_then(|g| g.as_ref().map(|m| m.hwnd)))
}

/// Read the installed apps on a worker; the menu gets them as `WM_APP_START`.
pub fn refresh_apps() {
    let _ = std::thread::Builder::new().name("start-apps".into()).stack_size(512 * 1024).spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        post_box(WM_APP_START, Msg::Apps(read_apps()));
    });
}

/// (name, parsing name) of everything in the AppsFolder.
unsafe fn read_apps() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else {
        return out;
    };
    let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
    let take = |p: windows::core::PWSTR| {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    };
    loop {
        let mut one = [None];
        let mut got = 0u32;
        if items.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
            break;
        }
        let Some(item) = one[0].take() else { break };
        let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(take).unwrap_or_default();
        let id = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(take).unwrap_or_default();
        if !name.is_empty() && !id.is_empty() && out.len() < 4000 {
            out.push((name, id));
        }
    }
    out
}

/// NimbleBar speaks another language: Windows' Settings pages by their
/// names in it. The apps are Windows' to name.
pub fn spoken() {
    ENTRIES.with(|e| {
        let mut all = e.borrow_mut();
        all.retain(|e| e.kind == Kind::App);
        all.extend(search::settings_entries());
    });
}

/// "Uninstall" as a command, in the other languages NimbleBar speaks. The
/// words for a program that removes others ("Deinstaller") don't match.
const UNINSTALL: [&str; 5] = [
    "deinstallier",
    "d\u{e9}sinstaller",
    "desinstalar",
    "\u{30a2}\u{30f3}\u{30a4}\u{30f3}\u{30b9}\u{30c8}\u{30fc}\u{30eb}",
    "\u{5378}\u{8f7d}",
];

/// Uninstallers and help links, which clutter the list.
fn clutter(name: &str) -> bool {
    let l = name.to_lowercase();
    l.starts_with("uninstall")
        || l.contains("uninstall ")
        || UNINSTALL.iter().any(|u| l.contains(u))
        || l.ends_with(" help")
        || l.ends_with("readme")
}

/// Messages from the workers.
pub fn on_msg(m: Msg) {
    match m {
        Msg::Apps(list) => {
            let mut all: Vec<Entry> = list
                .into_iter()
                .filter(|(n, _)| !clutter(n))
                .map(|(name, id)| Entry {
                    name,
                    kind: Kind::App,
                    target: format!("shell:AppsFolder\\{id}"),
                    keywords: String::new(),
                })
                .collect();
            all.sort_by_key(|e| e.name.to_lowercase());
            all.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
            all.extend(search::settings_entries());
            ENTRIES.with(|e| *e.borrow_mut() = all);
            with_menu(|m| {
                m.filter();
                m.invalidate();
            });
        }
        Msg::Icon { target, hicon } => {
            ICONS.with(|i| i.borrow_mut().insert(target, hicon));
            with_menu(|m| m.invalidate());
        }
    }
}

/// The window that was in front before the menu opened.
pub fn behind() -> isize {
    BEHIND.with(|b| b.get())
}

/// Open the menu, or close it if it's open (the Start button and the
/// Windows key both toggle).
pub fn toggle() {
    if hwnd_if_open().is_some() {
        close();
        return;
    }
    if CLOSED_AT.with(|c| c.get()).is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(300)) {
        return;
    }
    let front = super::util::hval(unsafe { GetForegroundWindow() });
    let Some((theme, fill, dpi, at, behind)) =
        super::with_app(|a| (a.look, a.fill, a.dpi, a.start_anchor(), a.keys_behind(front)))
    else {
        return;
    };
    BEHIND.with(|b| b.set(behind));
    refresh_apps();
    let p = |d: i32| px(d, dpi);
    let h = p(SEARCH_H) + p(ROW_H) * ROWS as i32 + p(PAD) * 2;
    let w = p(W);
    let r = at.panel(Align::Centre, w, h);
    let c = wide(CLASS);
    let t = wide(t!("Start"));
    let hinst: HINSTANCE =
        unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None) }.map(|m| m.into()).unwrap_or_default();
    let Ok(win) = (unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            PCWSTR(c.as_ptr()),
            PCWSTR(t.as_ptr()),
            WS_POPUP,
            r.left,
            r.top,
            w,
            h,
            None,
            None,
            Some(hinst),
            None,
        )
    }) else {
        return;
    };
    let mut m = Menu {
        hwnd: win,
        dpi,
        theme,
        fill,
        surface: Surface::new(w, h),
        body: text_font(p(15), 400),
        big: text_font(p(18), 400),
        small: text_font(p(12), 400),
        query: String::new(),
        results: Vec::new(),
        sel: 0,
        top: 0,
        hover: None,
    };
    m.filter();
    MENU.with(|s| *s.borrow_mut() = Some(m));
    unsafe {
        let _ = ShowWindow(win, SW_SHOW);
        bring_to_front(win);
    }
    with_menu(|m| m.render());
}

/// The Windows key's press reaches us through a hook, which doesn't let us
/// take the foreground by itself; a tap of Alt (which opens no menu on its
/// own) does.
pub(super) unsafe fn bring_to_front(w: HWND) {
    if SetForegroundWindow(w).as_bool() && GetForegroundWindow() == w {
        return;
    }
    if cfg!(test) {
        // A test presses no keys.
        return;
    }
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_MENU,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                ..Default::default()
            },
        },
    };
    SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
    let _ = SetForegroundWindow(w);
}

pub fn close() {
    let Some(m) = MENU.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.take())) else { return };
    CLOSED_AT.with(|c| c.set(Some(std::time::Instant::now())));
    super::uia::closed(m.hwnd);
    unsafe {
        let _ = DestroyWindow(m.hwnd);
    }
    for f in [m.body, m.big, m.small] {
        delete_font(f);
    }
    super::with_app(|a| a.start_closed());
}

impl Menu {
    fn p(&self, d: i32) -> i32 {
        px(d, self.dpi)
    }

    fn filter(&mut self) {
        let q = self.query.clone();
        self.results = ENTRIES.with(|e| {
            let e = e.borrow();
            let hits = search::find(&q, &e, 400);
            hits.iter().filter_map(|h| e.iter().position(|x| std::ptr::eq(x, *h))).collect()
        });
        self.sel = 0;
        self.top = 0;
    }

    fn invalidate(&mut self) {
        self.render();
    }

    fn list_top(&self) -> i32 {
        self.p(PAD + SEARCH_H)
    }

    fn row_at(&self, y: i32) -> Option<usize> {
        let t = self.list_top();
        if y < t {
            return None;
        }
        let i = self.top + ((y - t) / self.p(ROW_H)) as usize;
        (i < self.results.len() && i < self.top + ROWS).then_some(i)
    }

    fn keep_visible(&mut self) {
        if self.sel < self.top {
            self.top = self.sel;
        } else if self.sel >= self.top + ROWS {
            self.top = self.sel + 1 - ROWS;
        }
    }

    fn render(&mut self) {
        let Some(mut s) = self.surface.take() else { return };
        let th = self.theme;
        let (w, h) = (s.w, s.h);
        s.fill(RECT { left: 0, top: 0, right: w, bottom: h }, self.fill);
        // The search line.
        let sr =
            RECT { left: self.p(PAD), top: self.p(PAD), right: w - self.p(PAD), bottom: self.p(PAD + SEARCH_H - 8) };
        s.round_rect(sr, self.p(6), Some(blend(self.fill, th.fg, 0.08)), None);
        let tr = RECT { left: sr.left + self.p(14), right: sr.right - self.p(14), ..sr };
        if self.query.is_empty() {
            s.text_in(self.big, tr, t!("Search apps and settings"), th.fg_dim, DT_LEFT);
        } else {
            s.text_in(self.big, tr, &self.query, th.fg, DT_LEFT);
        }
        // The caret, after the text.
        let cw = if self.query.is_empty() { 0 } else { s.text_size(self.big, &self.query).0 };
        let cx = (tr.left + cw + self.p(1)).min(tr.right);
        let ch = self.p(20);
        s.rect(cx, (sr.top + sr.bottom - ch) / 2, self.p(1).max(1), ch, th.fg);
        // The results.
        let top = self.list_top();
        let rh = self.p(ROW_H);
        let mut want: Vec<String> = Vec::new();
        ENTRIES.with(|e| {
            let e = e.borrow();
            if self.results.is_empty() {
                let r = RECT { left: self.p(PAD + 14), top, right: w - self.p(PAD), bottom: top + rh };
                s.text_in(self.body, r, t!("No apps or settings match"), th.fg_dim, DT_LEFT);
            }
            for (row, &ix) in self.results.iter().enumerate().skip(self.top).take(ROWS) {
                let Some(en) = e.get(ix) else { continue };
                let y = top + (row - self.top) as i32 * rh;
                let r = RECT { left: self.p(PAD), top: y, right: w - self.p(PAD), bottom: y + rh };
                let (chosen, on_chosen) = th.chosen(self.fill);
                let (fg, dim) = if row == self.sel && th.id == crate::theme::CONTRAST {
                    (on_chosen, on_chosen)
                } else {
                    (th.fg, th.fg_dim)
                };
                if row == self.sel {
                    s.round_rect(r, self.p(6), Some(chosen), None);
                } else if self.hover == Some(row) {
                    s.round_rect(r, self.p(6), Some(blend(self.fill, th.fg, 0.06)), None);
                }
                let ip = self.p(ICON);
                let ix0 = r.left + self.p(12);
                let iy = y + (rh - ip) / 2;
                match en.kind {
                    Kind::App => match ICONS.with(|i| i.borrow().get(&en.target).copied()) {
                        Some(h) if h != 0 => super::icons::draw(
                            &s,
                            windows::Win32::UI::WindowsAndMessaging::HICON(h as *mut _),
                            ix0,
                            iy,
                            ip,
                        ),
                        Some(_) => {}
                        None => want.push(en.target.clone()),
                    },
                    Kind::Setting => {
                        s.text_centered(
                            self.body,
                            RECT { left: ix0, top: iy, right: ix0 + ip, bottom: iy + ip },
                            "\u{2699}",
                            dim,
                        );
                    }
                }
                let nr = RECT { left: ix0 + ip + self.p(14), right: r.right - self.p(90), ..r };
                s.text_in(self.body, nr, &en.name, fg, DT_LEFT);
                if en.kind == Kind::Setting {
                    s.text_in(
                        self.small,
                        RECT { left: r.right - self.p(100), right: r.right - self.p(12), ..r },
                        t!("Settings"),
                        dim,
                        DT_RIGHT,
                    );
                }
            }
        });
        // Icons for the rows on screen, fetched once each.
        for t in want {
            ICONS.with(|i| i.borrow_mut().insert(t.clone(), 0));
            super::with_app(|a| a.start_icon(t.clone()));
        }
        s.present(self.hwnd);
        self.surface = Some(s);
        super::uia::drawn();
    }

    /// The box, and the results in view.
    fn parts(&self) -> Vec<Part> {
        let w = self.p(W);
        let field =
            RECT { left: self.p(PAD), top: self.p(PAD), right: w - self.p(PAD), bottom: self.p(PAD + SEARCH_H - 8) };
        let mut v = vec![Part::new(
            id("start", "search"),
            field,
            Role::Edit,
            super::flyout::parts::joined(t!("Search apps and settings"), &self.query),
        )];
        ENTRIES.with(|e| {
            let e = e.borrow();
            for (row, &ix) in self.results.iter().enumerate().skip(self.top).take(ROWS) {
                let Some(en) = e.get(ix) else { continue };
                let top = self.list_top() + (row - self.top) as i32 * self.p(ROW_H);
                let at = RECT { top, bottom: top + self.p(ROW_H), ..field };
                let name =
                    if en.kind == Kind::Setting { tf!("{name}, Settings", name = en.name) } else { en.name.clone() };
                v.push(Part::new(id("result", &en.target), at, Role::Row, name).chosen(row == self.sel));
            }
        });
        v
    }

    fn open_selected(&mut self) -> Option<String> {
        let ix = *self.results.get(self.sel)?;
        ENTRIES.with(|e| e.borrow().get(ix).map(|x| x.target.clone()))
    }
}

/// For `uia`: the menu's parts, the one Enter opens, and what one does.
pub fn parts() -> Option<Vec<Part>> {
    MENU.with(|m| m.try_borrow().ok().map(|g| g.as_ref().map(Menu::parts).unwrap_or_default()))
}

pub fn focused() -> Option<(HWND, Part)> {
    let h = hwnd_if_open().filter(|h| unsafe { GetForegroundWindow() } == *h)?;
    let mut v = parts()?;
    let i = v.iter().position(|p| p.chosen == Some(true)).unwrap_or(0);
    (i < v.len()).then(|| (h, v.swap_remove(i)))
}

pub fn act(part: parts::Id, act: super::uia::Act) {
    use super::uia::Act;
    let target = with_menu(|m| {
        let row = parts::find(&m.parts(), part)?.checked_sub(1)?;
        m.sel = m.top + row;
        m.render();
        m.open_selected()
    })
    .flatten();
    if let (Some(t), Act::Press) = (target, act) {
        launch(t);
    }
}

fn launch(target: String) {
    close();
    super::with_app(|a| a.tasks.launch(&target));
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_GETOBJECT => {
            if let Some(r) = super::uia::object(super::uia::Win::Start, h, wp, lp) {
                return r;
            }
        }
        WM_ACTIVATE => {
            // Clicking anywhere else puts it away, as Start does.
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                post_box(WM_APP_START_CLOSE, ());
            }
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(h, &mut ps);
            let _ = EndPaint(h, &ps);
            with_menu(|m| m.render());
            return LRESULT(0);
        }
        WM_CHAR => {
            let c = char::from_u32(wp.0 as u32).unwrap_or('\0');
            with_menu(|m| {
                match c {
                    '\u{8}' => {
                        m.query.pop();
                    }
                    // Ctrl+Backspace: the last word.
                    '\u{7f}' => {
                        let t = m.query.trim_end().rfind(' ').map(|i| i + 1).unwrap_or(0);
                        m.query.truncate(t);
                    }
                    c if !c.is_control() && m.query.len() < 100 => m.query.push(c),
                    _ => return,
                }
                m.filter();
                m.render();
            });
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            if vk == VK_ESCAPE {
                close();
                return LRESULT(0);
            }
            if vk == VK_RETURN {
                if let Some(t) = with_menu(|m| m.open_selected()).flatten() {
                    launch(t);
                }
                return LRESULT(0);
            }
            with_menu(|m| {
                let n = m.results.len();
                if n == 0 {
                    return;
                }
                m.sel = match vk {
                    VK_DOWN => (m.sel + 1).min(n - 1),
                    VK_UP => m.sel.saturating_sub(1),
                    VK_NEXT => (m.sel + ROWS).min(n - 1),
                    VK_PRIOR => m.sel.saturating_sub(ROWS),
                    VK_HOME if m.query.is_empty() => 0,
                    VK_END if m.query.is_empty() => n - 1,
                    _ => return,
                };
                m.keep_visible();
                m.render();
            });
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let (_, y) = super::util::lp_point(lp);
            with_menu(|m| {
                let r = m.row_at(y);
                if r != m.hover {
                    m.hover = r;
                    m.render();
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let (_, y) = super::util::lp_point(lp);
            let t = with_menu(|m| {
                let r = m.row_at(y)?;
                m.sel = r;
                m.open_selected()
            })
            .flatten();
            if let Some(t) = t {
                launch(t);
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            with_menu(|m| {
                let max = m.results.len().saturating_sub(ROWS);
                let step = 3usize;
                m.top = if delta > 0 { m.top.saturating_sub(step) } else { (m.top + step).min(max) };
                m.render();
            });
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(h, msg, wp, lp)
}

#[cfg(test)]
mod tests {
    use super::clutter;

    #[test]
    fn uninstallers_are_left_out_and_apps_are_not() {
        for n in [
            "Uninstall Foo",
            "Foo - uninstall it",
            "Foo deinstallieren",
            "D\u{e9}sinstaller Foo",
            "Desinstalar Foo",
            "\u{5378}\u{8f7d}Foo",
            "Foo Help",
        ] {
            assert!(clutter(n), "{n}");
        }
        for n in ["Revo Uninstaller", "Foo Deinstaller", "Notepad"] {
            assert!(!clutter(n), "{n}");
        }
    }
}
