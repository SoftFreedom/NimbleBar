//! The tray takeover.
//!
//! `Shell_NotifyIcon` finds the first window of class `Shell_TrayWnd` and
//! sends it `WM_COPYDATA`. NimbleBar registers that class, keeps its window
//! topmost (so it's found before Explorer's), and broadcasts `TaskbarCreated`
//! so every running app re-adds its icons, now to NimbleBar. Every message is
//! also forwarded to Explorer's window, so Explorer's state stays complete and
//! handing the tray back on exit (or after a crash, by the guardian) is clean.
//! AppBar messages from other programs arrive here too and are passed to
//! Explorer with its answer returned.
//!
//! Presentation: icons sit in a row on the bar or in the
//! overflow panel behind the chevron. Drag an icon to reorder it or to move it
//! between the two. The order and which icons are in the overflow are kept in
//! `nimblebar-tray.txt` in the settings folder, keyed by the owning exe and icon id
//! (or the icon's GUID), so they survive restarts.

use super::native::pid_of;
use super::tasks::exe_of_pid;
use super::util::*;
use crate::log::Logger;
use crate::tray_proto::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::Mutex;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;

static EXPLORER_TRAY: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Bar,
    Overflow,
    /// A group the user put behind its own arrow on the bar: index into the
    /// layout's groups.
    Group(usize),
}

pub use crate::tray_layout::Place;

/// One remembered tray app, for the settings window's Tray icons page.
pub struct Row {
    pub key: String,
    pub name: String,
    pub place: Place,
    pub group: Option<String>,
    pub last_seen: u64,
    /// Showing an icon now, and the icon.
    pub running: bool,
    pub icon: HICON,
    /// The user's own image for it, and how much it's dimmed.
    pub custom: Option<String>,
    pub dim: u8,
}

#[allow(dead_code)]
struct TrayIcon {
    id: IconId,
    /// Stable across restarts: `guid:<hex>` or `<exe path>|<uID>`.
    key: String,
    owner: u32,
    uid: u32,
    callback: u32,
    version: u32,
    hicon: HICON,
    hidden: bool,
    tip: String,
    arrival: u64,
    /// What tells this copy of the app from others (`tasks::instance_of_pid`),
    /// worked out when first needed, and again a few seconds later while
    /// unknown (the app's window may not be open yet).
    which: Option<String>,
    which_tried: Option<std::time::Instant>,
    /// Its first window's title, to name it in a menu.
    label: Option<String>,
}

impl TrayIcon {
    fn find_which(&mut self) {
        if self.which.is_some() || self.which_tried.is_some_and(|t| t.elapsed().as_secs() < 3) {
            return;
        }
        self.which_tried = Some(std::time::Instant::now());
        let (which, label) = super::tasks::instance_of_pid(pid_of(owner_hwnd(self.owner)));
        self.which = which;
        if label.is_some() {
            self.label = label;
        }
    }
}

/// A tray icon as the icon menu and the icon maker see it.
#[derive(Clone, Debug)]
pub struct Target {
    pub key: String,
    pub name: String,
    /// What tells this copy apart, when it can be told apart.
    pub which: Option<String>,
    /// Its window's title, if it has a window.
    pub label: Option<String>,
    /// How many icons of this app are in the tray now.
    pub copies: usize,
    /// The image for every copy, and for this copy alone.
    pub custom: Option<String>,
    pub own: Option<String>,
}

#[derive(Default)]
struct TrayState {
    window: isize,
    icons: Vec<TrayIcon>,
    bar_rects: Vec<RECT>,
    overflow_rects: Vec<RECT>,
    chevron: RECT,
    /// Each arrow group's button on the bar, by group index.
    group_rects: Vec<RECT>,
    /// Every tray app seen, with where it goes and its group (`tray_layout`).
    layout: crate::tray_layout::Layout,
    state_path: PathBuf,
    arrivals: u64,
}

thread_local! {
    static TRAY: RefCell<TrayState> = RefCell::new(TrayState::default());
}

pub enum Click {
    Left,
    Right,
    Double,
    /// Enter or Space, and the menu key.
    Key,
    KeyMenu,
}

fn owner_hwnd(v: u32) -> HWND {
    // Handles travel as 32 bits; user handles sign-extend.
    hwnd(v as i32 as isize)
}

fn key_for(id: &IconId, owner: u32, uid: u32) -> String {
    match id {
        IconId::Guid(g) => format!("guid:{}", g.iter().map(|b| format!("{b:02x}")).collect::<String>()),
        IconId::Hwnd { .. } => {
            let exe = exe_of_pid(pid_of(owner_hwnd(owner))).unwrap_or_default().to_lowercase();
            format!("{exe}|{uid}")
        }
    }
}

/// Whether the window that owns `ic` is gone: its app quit or crashed, or
/// made a new window, without deleting the icon.
fn owner_gone(ic: &TrayIcon) -> bool {
    !unsafe { IsWindow(Some(owner_hwnd(ic.owner))) }.as_bool()
}

/// Take out the icons whose owner window is gone, as Windows' own tray does
/// when the pointer passes over one; returns their names for the log. Run
/// when an icon arrives and on the clock's tick, so no ghost stays more than
/// a minute (one app left a dozen copies of its icon behind).
fn prune_in(t: &mut TrayState) -> Vec<String> {
    let mut gone = Vec::new();
    t.icons.retain(|ic| {
        if !owner_gone(ic) {
            return true;
        }
        gone.push(if ic.tip.trim().is_empty() {
            ic.key.clone()
        } else {
            format!("{} ({})", ic.tip.lines().next().unwrap_or("").trim(), ic.key)
        });
        super::icons::destroy(ic.hicon);
        false
    });
    gone
}

/// `prune_in` from outside: returns the names taken out.
pub fn prune() -> Vec<String> {
    TRAY.with(|t| prune_in(&mut t.borrow_mut()))
}

/// Keys that have three or more icons whose windows are all still there,
/// each named once per run: if copies stay on the bar, the log says which
/// app keeps them alive.
pub fn live_copies() -> Vec<String> {
    use std::collections::{HashMap, HashSet};
    use std::sync::Mutex;
    static TOLD: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let mut counts: HashMap<String, usize> = HashMap::new();
    TRAY.with(|t| {
        for ic in t.borrow().icons.iter().filter(|i| !i.hidden) {
            *counts.entry(ic.key.clone()).or_default() += 1;
        }
    });
    let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    let told = told.get_or_insert_with(HashSet::new);
    counts
        .into_iter()
        .filter(|(k, n)| *n >= 3 && told.insert(k.clone()))
        .map(|(k, n)| format!("{n} from {k}"))
        .collect()
}

fn save(t: &TrayState) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    static WRITING: Mutex<()> = Mutex::new(());
    let text = t.layout.format();
    let path = t.state_path.clone();
    if path.as_os_str().is_empty() {
        // Made-up icons, for a picture or a test.
        return;
    }
    let n = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    // Off the UI thread: it never waits on the disk. A key held down saves
    // many times over, and the last one is the one to keep.
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
        let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        if LAST.load(Ordering::Relaxed) == n {
            let _ = crate::files::write_swapped(path, text);
        }
    });
}

// ------------------------------------------------------------------ takeover

/// Explorer's own tray window.
pub fn explorer_tray() -> Option<HWND> {
    Some(EXPLORER_TRAY.load(Ordering::Acquire)).filter(|&h| h != 0).map(hwnd)
}

pub fn set_explorer_tray(h: isize) {
    EXPLORER_TRAY.store(h, Ordering::Release);
}

pub fn take_over(hinst: HINSTANCE, log: &Logger) {
    let path = settings_dir().join("nimblebar-tray.txt");
    let layout = std::fs::read_to_string(&path).map(|t| crate::tray_layout::Layout::parse(&t)).unwrap_or_default();
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        t.layout = layout;
        t.state_path = path;
    });
    let class = wide("Shell_TrayWnd");
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(tray_proc),
        hInstance: hinst,
        lpszClassName: PCWSTR(class.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassExW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            PCWSTR(class.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst),
            None,
        );
        match h {
            Ok(h) => {
                TRAY.with(|t| t.borrow_mut().window = hval(h));
                if let Err(e) = super::taskband::attach(h, hinst) {
                    log.error(format!("badges and progress on app buttons are off: {e}"));
                }
                assert_topmost();
                super::native::broadcast_taskbar_created();
                log.info("tray taken over");
            }
            Err(e) => log.error(format!("tray window: {e}")),
        }
    }
}

/// Explorer restarted: get back in front of its new tray and ask apps to
/// re-add their icons.
pub fn retake() {
    if TRAY.with(|t| t.borrow().window) != 0 {
        assert_topmost();
        super::native::broadcast_taskbar_created();
    }
}

pub fn release() {
    let (w, icons) = TRAY.with(|t| {
        let mut t = t.borrow_mut();
        (std::mem::take(&mut t.window), std::mem::take(&mut t.icons))
    });
    for i in icons {
        if !i.hicon.is_invalid() {
            super::icons::destroy(i.hicon);
        }
    }
    if w != 0 {
        super::taskband::detach(hwnd(w));
        unsafe {
            let _ = DestroyWindow(hwnd(w));
        }
        // Apps re-add their icons to Explorer.
        super::native::broadcast_taskbar_created();
    }
    post(WM_APP_TRAY);
}

/// Run `f` with Explorer's tray window found before NimbleBar's.
/// `SHAppBarMessage` hands a bar's position over in memory shared with the
/// process of the first `Shell_TrayWnd`, so a forwarded `ABM_SETPOS` reaches
/// Explorer with a rectangle it can't read.
pub fn behind_explorer<R>(f: impl FnOnce() -> R) -> R {
    let h = TRAY.with(|t| t.borrow().window);
    if h == 0 {
        return f();
    }
    unsafe {
        let _ = SetWindowPos(hwnd(h), Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    let r = f();
    assert_topmost();
    r
}

pub fn assert_topmost() {
    let w = TRAY.with(|t| t.borrow().window);
    if w != 0 {
        unsafe {
            let _ = SetWindowPos(hwnd(w), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

// ------------------------------------------------------------------- queries

/// Where an icon shows: the bar, the overflow, its group's own arrow, or
/// nowhere (hidden by the user).
fn area_of(t: &TrayState, key: &str) -> Option<Area> {
    let Some(k) = t.layout.get(key) else { return Some(Area::Bar) };
    if k.place == Place::Hidden {
        return None;
    }
    if let Some(g) = &k.group {
        if let Some(gi) = t.layout.groups.iter().position(|x| x.name == *g && x.collapsed) {
            return Some(Area::Group(gi));
        }
    }
    Some(if k.place == Place::Overflow { Area::Overflow } else { Area::Bar })
}

fn list(t: &TrayState, area: Area) -> Vec<usize> {
    let order: Vec<&str> = t.layout.order().iter().map(|k| k.key.as_str()).collect();
    let mut v: Vec<usize> = (0..t.icons.len())
        .filter(|&i| {
            let ic = &t.icons[i];
            !ic.hidden && !ic.hicon.is_invalid() && area_of(t, &ic.key) == Some(area)
        })
        .collect();
    v.sort_by_key(|&i| {
        let ic = &t.icons[i];
        (order.iter().position(|k| *k == ic.key).unwrap_or(usize::MAX), ic.arrival)
    });
    v
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Change the layout, save it and redraw.
fn change(f: impl FnOnce(&mut crate::tray_layout::Layout)) {
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        f(&mut t.layout);
        save(&t);
    });
    post(WM_APP_TRAY);
}

/// Every remembered tray app, in bar order, for the settings window.
pub fn rows() -> Vec<Row> {
    TRAY.with(|t| {
        let t = t.borrow();
        t.layout
            .order()
            .iter()
            .map(|k| {
                let ic = t.icons.iter().find(|i| i.key == k.key && !i.hidden);
                Row {
                    key: k.key.clone(),
                    name: if k.name.is_empty() {
                        k.key.rsplit(['\\', '|']).nth(1).unwrap_or(&k.key).to_string()
                    } else {
                        k.name.clone()
                    },
                    place: k.place,
                    group: k.group.clone(),
                    last_seen: k.last_seen,
                    running: ic.is_some(),
                    icon: ic.map(|i| i.hicon).unwrap_or_default(),
                    custom: k.custom.clone(),
                    dim: k.dim,
                }
            })
            .collect()
    })
}

/// The groups, with whether each sits behind its own arrow.
pub fn groups() -> Vec<(String, bool)> {
    TRAY.with(|t| t.borrow().layout.groups.iter().map(|g| (g.name.clone(), g.collapsed)).collect())
}

pub fn new_group_name() -> String {
    TRAY.with(|t| t.borrow().layout.new_group_name())
}

pub fn set_look(key: &str, custom: Option<String>, dim: u8) {
    change(|l| l.set_look(key, custom, dim));
}

/// Icon `i` of `area`'s custom image and dim percent.
pub fn look(area: Area, i: usize) -> (Option<String>, u8) {
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        let Some(&k) = list(&t, area).get(i) else { return (None, 0) };
        let key = t.icons[k].key.clone();
        let (mut custom, dim) = t.layout.get(&key).map(|l| (l.custom.clone(), l.dim)).unwrap_or((None, 0));
        // One copy of the app with its own image.
        if t.layout.has_only(&key) {
            t.icons[k].find_which();
            if let Some(w) = t.icons[k].which.clone() {
                if let Some(f) = t.layout.only_for(&key, &w) {
                    custom = Some(f.to_string());
                }
            }
        }
        (custom, dim)
    })
}

/// The icon at `i` in `area`, for its icon menu and the icon maker.
pub fn target(area: Area, i: usize) -> Option<Target> {
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        let k = *list(&t, area).get(i)?;
        let key = t.icons[k].key.clone();
        for ic in t.icons.iter_mut().filter(|ic| ic.key == key && !ic.hidden) {
            ic.find_which();
        }
        let copies = t.icons.iter().filter(|ic| ic.key == key && !ic.hidden).count();
        let ic = &t.icons[k];
        let known = t.layout.get(&key);
        let name = known
            .map(|k| k.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| ic.tip.lines().next().unwrap_or("").trim().to_string());
        // A copy can be told apart only if no other copy shares its `which`.
        let which = ic
            .which
            .clone()
            .filter(|w| t.icons.iter().filter(|o| o.key == key && o.which.as_deref() == Some(w.as_str())).count() == 1);
        let own = which.as_deref().and_then(|w| t.layout.only_for(&key, w)).map(str::to_string);
        Some(Target {
            key: key.clone(),
            name,
            which,
            label: ic.label.clone(),
            copies,
            custom: known.and_then(|k| k.custom.clone()),
            own,
        })
    })
}

/// Every copy of `key` back to the app's own icon.
pub fn clear_icons(key: &str) {
    change(|l| {
        let dim = l.get(key).map(|k| k.dim).unwrap_or(0);
        l.set_look(key, None, dim);
        l.only.retain(|(k, _, _)| k != key);
    });
}

/// A remembered tray app as the icon maker sees it, from the settings
/// window's Tray icons page: every copy.
pub fn target_by_key(key: &str) -> Option<Target> {
    TRAY.with(|t| {
        let t = t.borrow();
        let k = t.layout.get(key)?;
        let copies = t.icons.iter().filter(|ic| ic.key == key && !ic.hidden).count();
        Some(Target {
            key: key.to_string(),
            name: k.name.clone(),
            which: None,
            label: None,
            copies,
            custom: k.custom.clone(),
            own: None,
        })
    })
}

/// Set the image for every copy of `key` (`which` None) or for one copy;
/// `None` goes back to the app's own icon.
pub fn set_icon(key: &str, which: Option<&str>, file: Option<String>) {
    change(|l| match which {
        Some(w) => l.set_only(key, w, file),
        None => {
            let dim = l.get(key).map(|k| k.dim).unwrap_or(0);
            l.set_look(key, file, dim);
        }
    });
}

pub fn set_place(key: &str, place: Place) {
    change(|l| l.set_place(key, place));
}

/// Every icon on the bar or behind the arrow, as Windows' taskbar has it.
/// False if this Windows keeps no list of them.
pub fn match_windows() -> bool {
    if super::windows_tray::shown("").is_none() {
        return false;
    }
    change(|l| l.match_places(|key| super::windows_tray::shown(key) == Some(true)));
    true
}

pub fn set_group(key: &str, group: Option<&str>) {
    change(|l| l.set_group(key, group));
}

pub fn set_collapsed(group: &str, collapsed: bool) {
    change(|l| l.set_collapsed(group, collapsed));
}

pub fn move_step(key: &str, delta: i32) {
    change(|l| l.move_step(key, delta));
}

pub fn forget(key: &str) {
    change(|l| l.forget(key));
}

/// Groups behind their own arrow that have an icon to show now.
pub fn arrow_groups() -> Vec<usize> {
    TRAY.with(|t| {
        let t = t.borrow();
        (0..t.layout.groups.len()).filter(|g| !list(&t, Area::Group(*g)).is_empty()).collect()
    })
}

/// Whether NimbleBar holds the tray (the takeover worked).
pub fn active() -> bool {
    TRAY.with(|t| t.borrow().window != 0)
}

/// The icon's tooltip, for naming it in menus.
pub fn tip(area: Area, i: usize) -> String {
    TRAY.with(|t| {
        let t = t.borrow();
        list(&t, area)
            .get(i)
            .map(|&k| t.icons[k].tip.lines().next().unwrap_or("").trim().to_string())
            .unwrap_or_default()
    })
}

/// All of the icon's tooltip, as its app wrote it.
pub fn full_tip(area: Area, i: usize) -> String {
    TRAY.with(|t| {
        let t = t.borrow();
        list(&t, area).get(i).map(|&k| t.icons[k].tip.replace("\r\n", "\n").replace('\r', "\n")).unwrap_or_default()
    })
}

pub fn count(area: Area) -> usize {
    TRAY.with(|t| list(&t.borrow(), area).len())
}

/// The current picture of a tray icon belonging to one of `exes` (lower
/// case paths), for an app button's corner.
pub fn icon_for_exes(exes: &[String]) -> Option<HICON> {
    TRAY.with(|t| {
        let t = t.borrow();
        t.icons
            .iter()
            .filter(|ic| !ic.hidden && !ic.hicon.is_invalid())
            .find(|ic| ic.key.rsplit_once('|').is_some_and(|(exe, _)| exes.iter().any(|e| e == exe)))
            .map(|ic| ic.hicon)
    })
}

/// Icons for a picture's or a test's bar, as if apps had added them.
pub fn pretend(icons: &[HICON]) {
    TRAY.with(|t| {
        t.borrow_mut().icons = icons
            .iter()
            .enumerate()
            .map(|(n, &hicon)| TrayIcon {
                id: IconId::Hwnd { hwnd: 0, uid: n as u32 },
                key: format!("test{n}.exe|0"),
                owner: 0,
                uid: n as u32,
                callback: 0,
                version: 0,
                hicon,
                hidden: false,
                tip: [
                    "Sync: up to date",
                    "Mail\r\n3 unread messages in the inbox, the oldest from this morning at nine",
                    "",
                    "Printer",
                ][n % 4]
                    .into(),
                arrival: n as u64,
                which: None,
                which_tried: None,
                label: None,
            })
            .collect();
    });
}

/// Made-up icon `n`, in the panel behind the arrow.
pub fn pretend_hidden(n: usize) {
    TRAY.with(|t| {
        let t = &mut *t.borrow_mut();
        if let Some(i) = t.icons.get(n) {
            t.layout.seen(&i.key, "", 0);
            t.layout.set_place(&i.key, Place::Overflow);
        }
    });
}

/// The made-up icons, remembered on the bar, the ones in `group` together.
#[cfg(test)]
pub fn pretend_seen(group: std::ops::Range<usize>) {
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        t.layout = Default::default();
        let keys: Vec<String> = t.icons.iter().map(|i| i.key.clone()).collect();
        for (n, k) in keys.iter().enumerate() {
            t.layout.seen(k, "", 0);
            if group.contains(&n) {
                t.layout.set_group(k, Some("Group"));
            }
        }
    });
}

/// The made-up icons, all in the panel behind the arrow.
#[cfg(test)]
pub fn pretend_behind() {
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        let keys: Vec<String> = t.icons.iter().map(|i| i.key.clone()).collect();
        for k in keys {
            t.layout.seen(&k, "", 0);
            t.layout.set_place(&k, Place::Overflow);
        }
    });
}

pub fn icon(area: Area, i: usize) -> Option<HICON> {
    TRAY.with(|t| {
        let t = t.borrow();
        list(&t, area).get(i).map(|&k| t.icons[k].hicon)
    })
}

pub fn key(area: Area, i: usize) -> Option<String> {
    TRAY.with(|t| {
        let t = t.borrow();
        list(&t, area).get(i).map(|&k| t.icons[k].key.clone())
    })
}

/// Where the icon with `key` is now in `area`.
pub fn index_of(area: Area, key: &str) -> Option<usize> {
    TRAY.with(|t| {
        let t = t.borrow();
        list(&t, area).iter().position(|&k| t.icons[k].key == key)
    })
}

/// Move the icon with `key` to position `index` of `area` (counted without
/// the icon itself), and remember it.
pub fn move_icon(key: &str, area: Area, index: usize) {
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        if put(&mut t, key, area, index) {
            save(&t);
        }
    });
}

/// [`move_icon`] without remembering it. False for a place that takes none.
fn put(t: &mut TrayState, key: &str, area: Area, index: usize) -> bool {
    let place = match area {
        Area::Bar => Place::Bar,
        Area::Overflow => Place::Overflow,
        Area::Group(_) => return false,
    };
    let keys: Vec<String> = list(t, area).into_iter().map(|i| t.icons[i].key.clone()).filter(|k| k != key).collect();
    let before = keys.get(index).cloned();
    let after = if before.is_none() { keys.last().cloned() } else { None };
    // Moved on its own, it leaves its group.
    t.layout.set_group(key, None);
    t.layout.place_at(key, place, before.as_deref(), after.as_deref());
    true
}

/// Move the icon with `key` one place along `area`, as [`move_icon`] does.
/// The icons of a group stay together, so it goes past all of one at once.
/// False if there is nowhere to go.
pub fn step_icon(key: &str, area: Area, back: bool) -> bool {
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        // Among the others: how many are before it, and how many there are.
        let place = |t: &TrayState| {
            let keys: Vec<&str> = list(t, area).into_iter().map(|i| t.icons[i].key.as_str()).collect();
            let others = |k: &[&str]| k.iter().filter(|k| **k != key).count();
            keys.iter().position(|k| *k == key).map(|i| (others(&keys[..i]), others(&keys)))
        };
        let Some((at, n)) = place(&t) else { return false };
        let was = t.layout.clone();
        let mut to = at;
        while if back { to > 0 } else { to < n } {
            to = if back { to - 1 } else { to + 1 };
            if !put(&mut t, key, area, to) {
                return false;
            }
            if place(&t).is_some_and(|(now, _)| if back { now < at } else { now > at }) {
                save(&t);
                return true;
            }
            t.layout = was.clone();
        }
        false
    })
}

/// Screen rects of the icons on the bar, for `Shell_NotifyIconGetRect`.
pub fn set_bar_rects(r: Vec<RECT>, chevron: RECT, groups: Vec<RECT>) {
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        t.bar_rects = r;
        t.chevron = chevron;
        t.group_rects = groups;
    });
}

/// Screen rects of the icons in the open overflow panel; empty when closed.
pub fn set_overflow_rects(r: Vec<RECT>) {
    TRAY.with(|t| t.borrow_mut().overflow_rects = r);
}

pub fn click(area: Area, i: usize, c: Click) {
    click_from(area, i, c, None);
}

/// A click from a point on the screen, or from the pointer.
pub fn click_from(area: Area, i: usize, c: Click, at: Option<(i32, i32)>) {
    let target = TRAY.with(|t| {
        let t = t.borrow();
        list(&t, area).get(i).map(|&k| {
            let ic = &t.icons[k];
            (ic.owner, ic.uid, ic.callback, ic.version, ic.id.clone())
        })
    });
    let Some((owner, uid, cb, version, id)) = target else { return };
    let h = owner_hwnd(owner);
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            // The app died without deleting its icon.
            TRAY.with(|t| {
                t.borrow_mut().icons.retain(|x| {
                    if x.id == id {
                        super::icons::destroy(x.hicon);
                    }
                    x.id != id
                })
            });
            post(WM_APP_TRAY);
            return;
        }
        if cb == 0 {
            return;
        }
        super::tasks::claim_input();
        let _ = AllowSetForegroundWindow(pid_of(h));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        if let Some((x, y)) = at {
            p = POINT { x, y };
        }
        let send = |msg: u32| {
            let (wp, lp) = callback_params(version, uid, msg, p.x, p.y);
            let _ = PostMessageW(Some(h), cb, WPARAM(wp), LPARAM(lp));
        };
        const NIN_SELECT: u32 = WM_USER;
        const NIN_KEYSELECT: u32 = WM_USER + 1;
        match c {
            // Icons that don't know of the keyboard get a click.
            Click::Key if version >= 3 => send(NIN_KEYSELECT),
            Click::KeyMenu if version >= 3 => send(WM_CONTEXTMENU),
            Click::Left | Click::Key => {
                send(WM_LBUTTONDOWN);
                send(WM_LBUTTONUP);
                if version >= 4 {
                    send(NIN_SELECT);
                }
            }
            Click::Right | Click::KeyMenu => {
                send(WM_RBUTTONDOWN);
                send(WM_RBUTTONUP);
                if version >= 4 {
                    send(WM_CONTEXTMENU);
                }
            }
            Click::Double => {
                send(WM_LBUTTONDBLCLK);
                send(WM_LBUTTONUP);
            }
        }
    }
}

// --------------------------------------------------------------- protocol

fn apply(m: NotifyIconMsg) -> bool {
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        let id = m.id();
        let this_id = id.clone();
        let pos = t.icons.iter().position(|i| i.id == id);
        match m.message {
            NIM_DELETE => {
                if let Some(p) = pos {
                    let i = t.icons.remove(p);
                    if !i.hicon.is_invalid() {
                        super::icons::destroy(i.hicon);
                    }
                }
                true
            }
            NIM_SETVERSION => {
                if let Some(p) = pos {
                    t.icons[p].version = m.version;
                }
                false
            }
            NIM_ADD | NIM_MODIFY => {
                // Some apps send the same icon and tip several times a second.
                let mut changed = pos.is_none();
                let new_key = if pos.is_none() { key_for(&id, m.hwnd, m.uid) } else { String::new() };
                // The same app's icon from a window that's gone (the app
                // restarted, or made a new window): the new one takes its
                // place, keeping its spot on the bar.
                let ghost = if pos.is_none() {
                    t.icons.iter().position(|ic| ic.key == new_key && owner_gone(ic))
                } else {
                    None
                };
                let p = match (pos, ghost) {
                    (Some(p), _) => p,
                    (None, Some(p)) => {
                        let ic = &mut t.icons[p];
                        ic.id = id;
                        ic.callback = 0;
                        ic.version = 0;
                        p
                    }
                    (None, None) => {
                        t.arrivals += 1;
                        let arrival = t.arrivals;
                        let key = new_key;
                        t.icons.push(TrayIcon {
                            id,
                            key,
                            owner: m.hwnd,
                            uid: m.uid,
                            callback: 0,
                            version: 0,
                            hicon: HICON::default(),
                            hidden: false,
                            tip: String::new(),
                            arrival,
                            which: None,
                            which_tried: None,
                            label: None,
                        });
                        t.icons.len() - 1
                    }
                };
                let ic = &mut t.icons[p];
                ic.owner = m.hwnd;
                ic.uid = m.uid;
                if m.flags & NIF_MESSAGE != 0 {
                    ic.callback = m.callback_message;
                }
                if m.flags & NIF_ICON != 0 {
                    let new = if m.hicon == 0 {
                        HICON::default()
                    } else {
                        unsafe { CopyIcon(HICON(m.hicon as i32 as isize as *mut _)) }.unwrap_or_default()
                    };
                    changed |= super::icons::refreshed(ic.hicon, new);
                    if !ic.hicon.is_invalid() {
                        super::icons::destroy(ic.hicon);
                    }
                    ic.hicon = new;
                }
                if m.flags & NIF_STATE != 0 && m.state_mask & NIS_HIDDEN != 0 {
                    let hidden = m.state & NIS_HIDDEN != 0;
                    changed |= std::mem::replace(&mut ic.hidden, hidden) != hidden;
                }
                if let Some(tip) = m.tip {
                    changed |= tip != ic.tip;
                    ic.tip = tip;
                }
                // A new arrival is when an app that restarted shows again.
                let gone = if pos.is_none() { prune_in(&mut t) } else { Vec::new() };
                changed |= !gone.is_empty();
                if !gone.is_empty() {
                    if let Some(l) = super::util::LOG.get() {
                        l.info(format!("tray: took out icons whose app had gone: {}", gone.join(", ")));
                    }
                }
                let Some(p) = t.icons.iter().position(|i| i.id == this_id) else { return true };
                let ic = &mut t.icons[p];
                // Remember the app and its name for the settings window.
                let key = ic.key.clone();
                let name = ic.tip.lines().next().unwrap_or("").trim().to_string();
                let known = t.layout.get(&key).map(|k| k.name.clone());
                if known.as_deref() != Some(name.as_str()) || pos.is_none() {
                    let keep = if name.is_empty() { known.unwrap_or_default() } else { name };
                    // One not seen before starts where Windows has it.
                    let new = t.layout.get(&key).is_none();
                    t.layout.seen(&key, &keep, now_secs());
                    if new && super::windows_tray::shown(&key) == Some(false) {
                        t.layout.set_place(&key, Place::Overflow);
                    }
                    save(&t);
                }
                changed
            }
            _ => false,
        }
    })
}

fn icon_rect(q: IconRectQuery) -> LRESULT {
    let r = TRAY.with(|t| {
        let t = t.borrow();
        for (area, rects) in [(Area::Bar, &t.bar_rects), (Area::Overflow, &t.overflow_rects)] {
            if let Some(i) = list(&t, area).iter().position(|&k| t.icons[k].id == q.id) {
                return rects.get(i).copied().or(Some(t.chevron));
            }
        }
        // In a group behind its own arrow: that arrow, else the chevron.
        let ic = t.icons.iter().find(|i| i.id == q.id)?;
        if let Some(Area::Group(g)) = area_of(&t, &ic.key) {
            return t.group_rects.get(g).copied().or(Some(t.chevron));
        }
        Some(t.chevron)
    });
    let Some(r) = r else { return LRESULT(0) };
    let (x, y) = if q.corner == 1 { (r.left, r.top) } else { (r.right, r.bottom) };
    LRESULT(((x as u16 as u32) | ((y as u16 as u32) << 16)) as isize)
}

fn forward(wp: WPARAM, lp: LPARAM) -> Option<usize> {
    let ex = EXPLORER_TRAY.load(Ordering::Acquire);
    if ex == 0 {
        return None;
    }
    let mut result = 0usize;
    let r = unsafe { SendMessageTimeoutW(hwnd(ex), WM_COPYDATA, wp, lp, SMTO_ABORTIFHUNG, 1000, Some(&mut result)) };
    (r.0 != 0).then_some(result)
}

unsafe extern "system" fn tray_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA && lp.0 != 0 {
        let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
        let bytes: &[u8] = if cds.lpData.is_null() || cds.cbData == 0 {
            &[]
        } else {
            // SAFETY: for `WM_COPYDATA` Windows copies `cbData` bytes into this process,
            // and they stay until this message is answered.
            unsafe { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) }
        };
        return match cds.dwData {
            COPYDATA_NOTIFYICON => {
                if let Some(m) = parse_notify_icon(bytes) {
                    if apply(m) {
                        post(WM_APP_TRAY);
                    }
                }
                // No borrow is held here: forwarding pumps sent messages.
                let _ = forward(wp, lp);
                LRESULT(1)
            }
            COPYDATA_ICON_RECT => parse_icon_rect_query(bytes).map(icon_rect).unwrap_or(LRESULT(0)),
            _ => LRESULT(forward(wp, lp).unwrap_or(0) as isize),
        };
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}
