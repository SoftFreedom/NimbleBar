//! The task list: open windows grouped by app, and pins.
//!
//! - Which windows count is the shell's own rule: visible, not cloaked, and
//!   either `WS_EX_APPWINDOW` or unowned and not a tool window.
//! - Changes arrive through `RegisterShellHookWindow` and WinEvents for
//!   show/hide/cloak. After startup nothing is enumerated or polled.
//! - Groups are keyed by AppUserModelID, else by exe path. Store apps inside
//!   `ApplicationFrameHost.exe` are resolved to the hosted app.
//! - Each Chrome or Brave profile has its own AUMID, so it is an app of its
//!   own ([`crate::identity`]). Its button shows the profile's
//!   badged icon and nothing plainer, starts new windows with the profile's
//!   relaunch command, and pins as a shortcut carrying both.
//! - A window's labels are re-read when it redraws or activates, in case its
//!   app set them after the shell first reported it.
//! - Anything that may touch the disk (pin shortcuts, icons from files or the
//!   Apps folder, launching) runs on a "shell" worker thread.

use super::icons;
use super::native::{class_of, pid_of};
use super::util::*;
use crate::log::Logger;
use std::sync::mpsc::{self, Sender};
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand, PKEY_AppUserModel_RelaunchDisplayNameResource,
    PKEY_AppUserModel_RelaunchIconResource,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::StructuredStorage::{PropVariantToStringAlloc, PROPVARIANT};
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const HSHELL_WINDOWCREATED: u32 = 1;
const HSHELL_WINDOWDESTROYED: u32 = 2;
const HSHELL_WINDOWACTIVATED: u32 = 4;
const HSHELL_REDRAW: u32 = 6;
const HSHELL_WINDOWREPLACED: u32 = 13;
const HSHELL_WINDOWREPLACING: u32 = 14;
const HSHELL_HIGHBIT: u32 = 0x8000;

const EVENT_OBJECT_CLOAKED: u32 = 0x8017;
const EVENT_OBJECT_UNCLOAKED: u32 = 0x8018;

/// Icon sources, best last: a later, better source replaces an earlier one.
/// The window's own icons (class icon, `WM_GETICON`) are usually 32 px, so
/// on a high-DPI screen the shell's larger icons for the exe or the Store
/// app win over them.
///
/// One exception sits below the window's own icon: an app that names its
/// own AppUserModelID but isn't in the Start menu (no AppsFolder icon for
/// that id), when the only other icon is its host exe's. A Python or
/// Electron app that sets an id and an icon of its own would otherwise show
/// `python.exe`'s icon.
const Q_CLASS: u8 = 1;
const Q_ID_HOST_EXE: u8 = 2;
const Q_WINDOW: u8 = 3;
const Q_EXE: u8 = 4;
const Q_APPSFOLDER: u8 = 5;
/// The window's own `RelaunchIconResource`: per-profile Chrome icons. A group
/// whose windows name one accepts nothing less (`Group::icon_floor`).
const Q_RELAUNCH: u8 = 6;

pub struct MenuInfo {
    pub pinned: bool,
    /// Windows can start it: it can be pinned.
    pub can_launch: bool,
    /// And starting it again would open a window: New window or Open.
    pub can_new: bool,
    pub windows: usize,
}

/// One place in the bar's row of apps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowItem {
    App(usize),
    /// A spacer or divider: its key, and whether it's a divider.
    Sep(String, bool),
}

pub struct TaskButton {
    pub icon: HICON,
    pub running: bool,
    pub active: bool,
    pub flashing: bool,
}

/// What an app put on its window's button (`taskband`).
#[derive(Default)]
struct Extra {
    progress: crate::progress::Progress,
    badge: HICON,
    /// The later of two windows' badges is the button's.
    at: u64,
    /// Its buttons under the preview.
    tools: super::thumb_bar::ThumbBar,
}

/// What a button shows of it.
#[derive(Clone, Copy, Default)]
pub struct Extras {
    pub progress: crate::progress::Progress,
    pub badge: HICON,
}

/// The labels a window carried when it was last looked at: its own AUMID
/// and whether it named a relaunch icon. A change moves it to another button.
type Seen = (Option<String>, bool);

struct Win {
    hwnd: isize,
    key: String,
    flashing: bool,
    seen: Seen,
}

/// A window's relaunch details (`PKEY_AppUserModel_Relaunch*`), which
/// Windows honours only on a window that also has an AUMID.
#[derive(Clone, Default, Debug)]
struct Relaunch {
    /// `"C:\…\chrome.exe" --profile-directory="Profile 8"`
    command: Option<String>,
    /// `Alex (Work) - Chrome`, or an indirect `@dll,-id` string.
    name: Option<String>,
    /// `C:\…\Profile 8\Google Profile.ico,0`
    icon: Option<String>,
}

struct Group {
    key: String,
    aumid: Option<String>,
    /// Lower-case exe path.
    exe: String,
    store: bool,
    wins: Vec<isize>,
    icon: HICON,
    icon_q: u8,
    icon_owned: bool,
    /// Icons below this quality are refused: a Chrome profile shows its own
    /// badged icon or, for the moment it takes to load, nothing.
    icon_floor: u8,
    relaunch: Relaunch,
}

struct Pin {
    spec: String,
    /// The exe whose windows this pin owns when it isn't the one `spec`
    /// starts (`config::split_pin`), lower case.
    windows: Option<String>,
    aumid: Option<String>,
    target: Option<String>,
    icon: HICON,
}

impl Pin {
    /// From a pin set's line: `<spec>` or `<spec> | <exe>`.
    fn from_line(line: &str) -> Pin {
        let (spec, windows) = crate::config::split_pin(line);
        let windows = windows.map(lower);
        Pin { spec: spec.to_string(), target: windows.clone(), windows, aumid: None, icon: HICON::default() }
    }

    /// Back to its line.
    fn line(&self) -> String {
        match &self.windows {
            Some(w) => format!("{} | {w}", self.spec),
            None => self.spec.clone(),
        }
    }
}

/// Write a pin set's file (on a worker).
fn write_set(path: &std::path::Path, text: &str, log: &Logger) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = crate::files::write_atomic(path, text) {
        log.error(format!("couldn't save the pin set to {}: {e}", path.display()));
    }
}

enum Slot {
    Pin(usize, Option<usize>),
    Group(usize),
}

pub enum IconMsg {
    Window {
        hwnd: isize,
        hicon: isize,
    },
    Group {
        key: String,
        hicon: isize,
        quality: u8,
    },
    /// A pin's shortcut read. `spec` says which pin it was asked for: the
    /// pins may have changed since (another pin set, an unpin).
    Pin {
        index: usize,
        spec: String,
        target: Option<String>,
        aumid: Option<String>,
        hicon: isize,
    },
    /// An exe's icon for the volume panel.
    Exe {
        exe: String,
        hicon: isize,
    },
    /// A `RelaunchIconResource` loaded at `px` (0 if neither it nor any
    /// fallback had an icon).
    Relaunch {
        resource: String,
        px: i32,
        hicon: isize,
    },
    /// Windows can't start `what` (an app or its relaunch command): its
    /// button stops offering New window. `tried`: a click asked for it;
    /// otherwise it was only looked up.
    NoLaunch {
        what: String,
        tried: bool,
    },
    /// An app's name as Windows has it (`Tasks::names`).
    Name {
        key: String,
        name: String,
    },
}

enum Job {
    /// A window's `RelaunchIconResource` (`path,index`); if it can't be read,
    /// the first of `fallbacks` (shell paths) that has an icon.
    RelaunchIcon {
        resource: String,
        fallbacks: Vec<String>,
    },
    /// The Apps-folder icon for an AUMID, falling back to the exe's.
    SpecIcon {
        key: String,
        spec: String,
        exe: String,
    },
    ExeIcon {
        key: String,
        exe: String,
    },
    ResolvePin {
        index: usize,
        spec: String,
    },
    VolumeIcon {
        exe: String,
    },
    Launch(String),
    Run {
        file: String,
        params: String,
    },
    /// Check, ahead of any click, that Windows could start `what` (an
    /// app, a pin or a relaunch command's program): `NoLaunch` if not, so
    /// nobody has to list the apps that can't be started.
    Probe(String),
    /// Read an app's jump list, and open a row of one.
    Jumps {
        ask: u32,
        aumid: Option<String>,
        exe: String,
    },
    Open {
        item: super::jumps::Item,
        exe: String,
    },
    /// The name Windows has for an app: `given` if it's a resource that can
    /// be read (`@dll,-id`), else as in the Apps folder, else its exe's
    /// description.
    Name {
        key: String,
        given: Option<String>,
        aumid: Option<String>,
        exe: String,
    },
    /// Write a pin's shortcut, as the native taskbar does when it pins a
    /// window that has relaunch details.
    MakeLink {
        path: String,
        file: String,
        params: String,
        aumid: Option<String>,
        icon: Option<String>,
        name: String,
    },
    /// Delete a shortcut NimbleBar made, once it is unpinned.
    RemoveLink(String),
    /// Write a file (the pin set), in the order asked.
    Write {
        path: std::path::PathBuf,
        text: String,
    },
    /// Other work on those files, in its turn ([`Tasks::in_turn`]).
    Do(Box<dyn FnOnce() + Send>),
    /// An icon for a row of NimbleBar's Start menu.
    StartIcon(String),
}

pub struct Tasks {
    log: Logger,
    wins: Vec<Win>,
    groups: Vec<Group>,
    pins: Vec<Pin>,
    active: isize,
    worker: Option<Sender<Job>>,
    hooks: Vec<HWINEVENTHOOK>,
    bar: HWND,
    icon_px: std::sync::Arc<std::sync::atomic::AtomicI32>,
    /// Order the user dragged the buttons into, by slot key, with the
    /// spacers and dividers among them; kept with the pins in the pin
    /// set's file (`crate::pin_sets`).
    order: Vec<String>,
    /// The file of the pin set that's on the bar.
    set_path: std::path::PathBuf,
    /// The set's file was there and couldn't be read: the bar shows no
    /// pins, and that emptiness must never be written over the file. Until
    /// another set (or another file) takes its place, nothing is saved.
    set_locked: bool,
    set_lock_told: std::cell::Cell<bool>,
    /// Icons for exes with no button, for the volume panel (lower-case
    /// path; a null icon while it's being fetched or if there's none).
    exe_icons: std::collections::HashMap<String, HICON>,
    /// Which windows share a button (`group_windows`, `[grouping]`).
    grouping: crate::grouping::Grouping,
    /// Relaunch icons by (lower-case resource, px), kept for the life of the
    /// bar so a profile's next window shows its icon at once. A null icon
    /// while it loads or if it couldn't be read.
    relaunch_icons: std::collections::HashMap<(String, i32), HICON>,
    /// What Windows refused to start this session (lower-case): those
    /// buttons offer no New window.
    no_launch: std::collections::HashSet<String>,
    /// Badges and progress, by window. Kept while the window exists, on the
    /// bar or not: an app may set them before its window is.
    extras: std::collections::HashMap<isize, Extra>,
    extras_at: u64,
    /// Apps' names from Windows, by `name_key`: empty while asked for, or if
    /// there's none.
    names: std::collections::HashMap<String, String>,
    /// What's been checked already (lower-case), so each is checked once.
    probed: std::collections::HashSet<String>,
    /// New window asked of a running app: (its button's key, its windows
    /// then, when). Checked when its menu opens again.
    asked_new: Vec<(String, usize, std::time::Instant)>,
    /// Apps that opened no window when asked for a new one: one window at
    /// a time (single-instance), so New window isn't offered again.
    single: std::collections::HashSet<String>,
}

/// Where the shortcuts for pinned windows go (beside the settings file).
fn pins_dir() -> std::path::PathBuf {
    settings_dir().join("pins")
}

fn lower(s: &str) -> String {
    s.to_lowercase()
}

pub fn exe_of_pid(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }
}

fn aumid_of_pid(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut n = buf.len() as u32;
        let r = GetApplicationUserModelId(h, &mut n, Some(PWSTR(buf.as_mut_ptr())));
        let _ = CloseHandle(h);
        if r.0 != 0 {
            return None;
        }
        Some(from_wide(&buf))
    }
}

/// What tells one running copy of an app from another (a tray icon's own
/// image), and a name for it: the AppUserModelID one of its visible
/// windows carries (what keeps their app buttons apart), else the AUMID of
/// the process, else its command line's arguments; with the first such
/// window's title.
pub fn instance_of_pid(pid: u32) -> (Option<String>, Option<String>) {
    struct Found {
        pid: u32,
        aumid: Option<String>,
        title: Option<String>,
    }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let f = unsafe { &mut *(lp.0 as *mut Found) };
        if pid_of(h) != f.pid || !unsafe { IsWindowVisible(h) }.as_bool() {
            return BOOL(1);
        }
        if f.title.is_none() {
            let mut t = [0u16; 256];
            let n = unsafe { GetWindowTextW(h, &mut t) };
            if n > 0 {
                f.title = Some(String::from_utf16_lossy(&t[..n as usize]));
            }
        }
        if let (Some(a), _) = window_ids(h) {
            f.aumid = Some(a);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut f = Found { pid, aumid: None, title: None };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut Found as isize));
    }
    let which = f
        .aumid
        .map(|a| format!("aumid:{}", a.to_lowercase()))
        .or_else(|| aumid_of_pid(pid).map(|a| format!("aumid:{}", a.to_lowercase())))
        .or_else(|| command_args(pid).map(|a| format!("args:{a}")));
    (which, f.title)
}

/// A process's command line after its program, through ntdll's
/// `NtQueryInformationProcess` (`ProcessCommandLineInformation`), loaded by
/// hand as it has no import library here.
fn command_args(pid: u32) -> Option<String> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    type Query = unsafe extern "system" fn(
        windows::Win32::Foundation::HANDLE,
        u32,
        *mut core::ffi::c_void,
        u32,
        *mut u32,
    ) -> i32;
    unsafe {
        let ntdll = GetModuleHandleW(windows::core::w!("ntdll.dll")).ok()?;
        // SAFETY: an export of ntdll with this documented signature.
        let q: Query = std::mem::transmute(GetProcAddress(ntdll, windows::core::s!("NtQueryInformationProcess"))?);
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        // A UNICODE_STRING header (length, max length, pointer) then the text.
        let mut buf = vec![0u64; 4096];
        let mut got = 0u32;
        let status = q(h, 60, buf.as_mut_ptr() as *mut _, (buf.len() * 8) as u32, &mut got);
        let _ = CloseHandle(h);
        if status < 0 {
            return None;
        }
        // SAFETY: the call succeeded, so `buf` starts with a `UNICODE_STRING` whose
        // pointer leads to `len` characters further on in `buf`.
        let len = (*(buf.as_ptr() as *const u16)) as usize / 2;
        let ptr = *(buf.as_ptr().add(1) as *const *const u16);
        if ptr.is_null() || len == 0 {
            return None;
        }
        let line = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
        let (_, args) = crate::identity::split_command(&line);
        let args = args.trim().to_string();
        (!args.is_empty()).then_some(args)
    }
}

fn prop_string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let v = store.GetValue(key).ok()?;
        let p = PropVariantToStringAlloc(&v).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.filter(|s| !s.is_empty())
    }
}

/// What the window says about itself: its AUMID and, when it has one, its
/// relaunch details.
fn window_ids(h: HWND) -> (Option<String>, Relaunch) {
    let Ok(store) = (unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(h) }) else {
        return (None, Relaunch::default());
    };
    let aumid = prop_string(&store, &PKEY_AppUserModel_ID);
    if aumid.is_none() {
        return (None, Relaunch::default());
    }
    let relaunch = Relaunch {
        command: prop_string(&store, &PKEY_AppUserModel_RelaunchCommand),
        name: prop_string(&store, &PKEY_AppUserModel_RelaunchDisplayNameResource),
        icon: prop_string(&store, &PKEY_AppUserModel_RelaunchIconResource),
    };
    (aumid, relaunch)
}

unsafe extern "system" fn find_core_window(h: HWND, lp: LPARAM) -> BOOL {
    if class_of(h) == CORE_WINDOW {
        unsafe { *(lp.0 as *mut isize) = hval(h) };
        return BOOL(0);
    }
    BOOL(1)
}

fn is_cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut _ as *mut _, 4) }.is_ok() && v != 0
}

const CORE_WINDOW: &str = "Windows.UI.Core.CoreWindow";

/// Whether a bare core window of this program is a part of Windows (Start,
/// its search, the emoji panel), which is no app. They are uncloaked while
/// open. A Store app's core window is inside a frame window instead.
fn is_system_panel(exe: &str) -> bool {
    lower(exe).contains("\\windows\\systemapps\\")
}

fn eligible(h: HWND) -> bool {
    unsafe {
        if h.is_invalid() || !IsWindow(Some(h)).as_bool() || !IsWindowVisible(h).as_bool() || is_cloaked(h) {
            return false;
        }
        if pid_of(h) == GetCurrentProcessId() {
            return false;
        }
        let c = class_of(h);
        if matches!(c.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        if c == CORE_WINDOW && exe_of_pid(pid_of(h)).is_some_and(|e| is_system_panel(&e)) {
            return false;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_APPWINDOW.0 != 0 {
            return true;
        }
        if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
            return false;
        }
        if GetWindow(h, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false) {
            return false;
        }
        let mut t = [0u16; 2];
        GetWindowTextW(h, &mut t) > 0
    }
}

struct Ident {
    /// The app's own identity: its lower-case AUMID, else its exe path.
    key: String,
    aumid: Option<String>,
    /// Lower-case exe path.
    exe: String,
    /// A Store app (in a frame or packaged).
    store: bool,
    seen: Seen,
    relaunch: Relaunch,
}

fn identify(h: HWND) -> Ident {
    let mut pid = pid_of(h);
    let mut exe = exe_of_pid(pid).unwrap_or_default();
    let (mut aumid, relaunch) = window_ids(h);
    let seen = (aumid.clone(), relaunch.icon.is_some());
    let mut store = false;
    if lower(&exe).ends_with("\\applicationframehost.exe") {
        store = true;
        let mut core: isize = 0;
        unsafe {
            let _ = EnumChildWindows(Some(h), Some(find_core_window), LPARAM(&mut core as *mut _ as isize));
        }
        if core != 0 {
            pid = pid_of(hwnd(core));
            if let Some(e) = exe_of_pid(pid) {
                exe = e;
            }
            if aumid.is_none() {
                aumid = aumid_of_pid(pid);
            }
        }
    } else if aumid.is_none() {
        // A packaged desktop app's process carries its AUMID.
        if let Some(a) = aumid_of_pid(pid) {
            aumid = Some(a);
            store = true;
        }
    }
    let exe = lower(&exe);
    let key = aumid.clone().map(|a| lower(&a)).unwrap_or_else(|| exe.clone());
    Ident { key, aumid, exe, store, seen, relaunch }
}

/// A display name as text: indirect `@dll,-id` strings are looked up.
fn display_name(name: &str) -> String {
    if !name.starts_with('@') {
        return name.to_string();
    }
    let w = wide(name);
    let mut buf = [0u16; 260];
    match unsafe { SHLoadIndirectString(PCWSTR(w.as_ptr()), &mut buf, None) } {
        Ok(()) => from_wide(&buf),
        Err(_) => String::new(),
    }
}

/// Write a shortcut: `file params`, with the app's AUMID (so its windows
/// find the pin), icon and name.
fn make_link(
    path: &str,
    file: &str,
    params: &str,
    aumid: Option<&str>,
    icon: Option<&str>,
    name: &str,
) -> windows::core::Result<()> {
    use windows::core::Interface;
    if let Some(dir) = std::path::Path::new(path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let w = wide(file);
        link.SetPath(PCWSTR(w.as_ptr()))?;
        if !params.is_empty() {
            let w = wide(params);
            link.SetArguments(PCWSTR(w.as_ptr()))?;
        }
        if let Some(icon) = icon {
            let (p, i) = crate::identity::split_icon_resource(icon);
            let w = wide(&p);
            link.SetIconLocation(PCWSTR(w.as_ptr()), i)?;
        }
        let desc = display_name(name);
        if !desc.is_empty() {
            let w = wide(&desc);
            link.SetDescription(PCWSTR(w.as_ptr()))?;
        }
        if let Some(a) = aumid {
            let ps: IPropertyStore = link.cast()?;
            ps.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(a))?;
            ps.Commit()?;
        }
        let file: IPersistFile = link.cast()?;
        let w = wide(path);
        file.Save(PCWSTR(w.as_ptr()), true)
    }
}

unsafe extern "system" fn icon_reply(h: HWND, _msg: u32, _data: usize, result: LRESULT) {
    post_box(WM_APP_ICON, IconMsg::Window { hwnd: hval(h), hicon: result.0 });
}

unsafe extern "system" fn on_window_event(
    _hook: HWINEVENTHOOK,
    _event: u32,
    h: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object == OBJID_WINDOW.0 && id_child == 0 && !h.is_invalid() && unsafe { GetAncestor(h, GA_ROOT) } == h {
        post_box(WM_APP_TASKS, hval(h));
    }
}

/// A shortcut's lower-case target and AppUserModelID (for Windows' own
/// pins, `native_pins`).
pub(super) fn resolve_lnk_info(path: &str) -> (Option<String>, Option<String>) {
    resolve_lnk(path)
}

fn resolve_lnk(path: &str) -> (Option<String>, Option<String>) {
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else {
            return (None, None);
        };
        let Ok(file) = windows::core::Interface::cast::<IPersistFile>(&link) else { return (None, None) };
        let w = wide(path);
        if file.Load(PCWSTR(w.as_ptr()), STGM_READ).is_err() {
            return (None, None);
        }
        let mut buf = [0u16; 1024];
        let target = link
            .GetPath(&mut buf, std::ptr::null_mut(), 0)
            .ok()
            .map(|_| from_wide(&buf))
            .filter(|s| !s.is_empty())
            .map(|s| lower(&s));
        let aumid = windows::core::Interface::cast::<IPropertyStore>(&link)
            .ok()
            .and_then(|ps| ps.GetValue(&PKEY_AppUserModel_ID).ok())
            .and_then(|v| PropVariantToStringAlloc(&v).ok())
            .and_then(|p| {
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            })
            .filter(|s| !s.is_empty());
        (target, aumid)
    }
}

fn shell_worker(rx: mpsc::Receiver<Job>, size: std::sync::Arc<std::sync::atomic::AtomicI32>, log: Logger) {
    let px = || size.load(std::sync::atomic::Ordering::Relaxed);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    for job in rx {
        match job {
            Job::SpecIcon { key, spec, exe } => {
                let h = icons::sys_icon(&spec, px());
                if h != 0 {
                    post_box(WM_APP_ICON, IconMsg::Group { key, hicon: h, quality: Q_APPSFOLDER });
                } else if !exe.is_empty() {
                    // The id isn't in the Start menu: the host exe's icon is
                    // a guess, so the window's own icon outranks it.
                    post_box(
                        WM_APP_ICON,
                        IconMsg::Group { key, hicon: icons::sys_icon(&exe, px()), quality: Q_ID_HOST_EXE },
                    );
                }
            }
            Job::RelaunchIcon { resource, fallbacks } => {
                let px = px();
                let mut h = icons::resource_icon(&resource, px);
                for f in &fallbacks {
                    if h != 0 {
                        break;
                    }
                    h = icons::sys_icon(f, px);
                }
                post_box(WM_APP_ICON, IconMsg::Relaunch { resource, px, hicon: h });
            }
            Job::Jumps { ask, aumid, exe } => {
                post_box(WM_APP_JUMPS, super::jumps::Msg { ask, list: super::jumps::read(aumid.as_deref(), &exe) });
            }
            Job::Open { item, exe } => {
                if !super::jumps::open(&item, &exe) {
                    log.info("Windows wouldn't open a row of a jump list");
                }
            }
            Job::Name { key, given, aumid, exe } => {
                if let Some(name) = super::shell_names::find(given.as_deref(), aumid.as_deref(), &exe) {
                    post_box(WM_APP_ICON, IconMsg::Name { key, name });
                }
            }
            Job::MakeLink { path, file, params, aumid, icon, name } => {
                if let Err(e) = make_link(&path, &file, &params, aumid.as_deref(), icon.as_deref(), &name) {
                    log.error(format!("couldn't write the pin shortcut {path}: {e}"));
                }
            }
            Job::RemoveLink(path) => {
                let _ = std::fs::remove_file(path);
            }
            Job::Write { path, text } => write_set(&path, &text, &log),
            Job::Do(f) => f(),
            Job::StartIcon(target) => {
                let hicon = icons::sys_icon(&target, px());
                post_box(super::util::WM_APP_START, super::start::Msg::Icon { target, hicon });
            }
            Job::ExeIcon { key, exe } => {
                post_box(WM_APP_ICON, IconMsg::Group { key, hicon: icons::sys_icon(&exe, px()), quality: Q_EXE });
            }
            Job::VolumeIcon { exe } => {
                post_box(WM_APP_ICON, IconMsg::Exe { hicon: icons::sys_icon(&exe, px()), exe });
            }
            Job::ResolvePin { index, spec } => {
                let l = lower(&spec);
                const APPS: &str = "shell:appsfolder\\";
                let (target, aumid) = if l.starts_with(APPS) {
                    // The prefix is ASCII, so it's as long in `spec` as in `l`.
                    (None, spec.get(APPS.len()..).map(str::to_string))
                } else if l.ends_with(".lnk") {
                    resolve_lnk(&spec)
                } else {
                    (Some(l.clone()), None)
                };
                let hicon = icons::sys_icon(&spec, px());
                post_box(WM_APP_ICON, IconMsg::Pin { index, spec, target, aumid, hicon });
            }
            Job::Launch(spec) => {
                let w = wide(&spec);
                let op = wide("open");
                let r = unsafe {
                    ShellExecuteW(
                        None,
                        PCWSTR(op.as_ptr()),
                        PCWSTR(w.as_ptr()),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    )
                };
                // Refused: the button stops offering New window.
                if launch_failed(r.0 as isize) {
                    post_box(WM_APP_ICON, IconMsg::NoLaunch { what: lower(&spec), tried: true });
                }
            }
            Job::Probe(what) => {
                if !launchable(&what) {
                    post_box(WM_APP_ICON, IconMsg::NoLaunch { what: lower(&what), tried: false });
                }
            }
            Job::Run { file, params } => {
                let w = wide(&file);
                let p = wide(&params);
                let op = wide("open");
                let r = unsafe {
                    ShellExecuteW(
                        None,
                        PCWSTR(op.as_ptr()),
                        PCWSTR(w.as_ptr()),
                        PCWSTR(p.as_ptr()),
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    )
                };
                if launch_failed(r.0 as isize) {
                    post_box(WM_APP_ICON, IconMsg::NoLaunch { what: lower(&file), tried: true });
                }
            }
        }
    }
}

/// Whether Windows could start `what`, checked without starting it: an
/// Apps-folder id that the Apps folder knows, a shortcut whose target is
/// there, or a program that's there and can be read (a packaged app's
/// files can't be, and Windows won't start them directly). A bare name
/// (found through App Paths or PATH) and other `shell:` places pass.
fn launchable(what: &str) -> bool {
    let l = lower(what);
    const APPS: &str = "shell:appsfolder\\";
    if let Some(id) = what.get(APPS.len()..).filter(|_| l.starts_with(APPS)) {
        let path = wide(&format!("shell:AppsFolder\\{id}"));
        return unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(path.as_ptr()), None) }.is_ok();
    }
    if l.starts_with("shell:") {
        return true;
    }
    let p = std::path::Path::new(what);
    if !p.is_absolute() {
        return true;
    }
    if no_new_window(&l) || l.contains("\\windowsapps\\") {
        return false;
    }
    if l.ends_with(".lnk") {
        if !p.exists() {
            return false;
        }
        return match resolve_lnk(what) {
            (Some(t), _) if std::path::Path::new(&t).is_absolute() => launchable(&t),
            _ => true,
        };
    }
    match std::fs::File::open(p) {
        Ok(_) => true,
        Err(e) => !matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied),
    }
}

/// ShellExecute's result: 32 or less is a failure. A No at the elevation
/// prompt comes back as access denied too, so that one doesn't count.
fn launch_failed(r: isize) -> bool {
    const SE_ERR_ACCESSDENIED: isize = 5;
    r <= 32 && r != SE_ERR_ACCESSDENIED
}

/// Windows' own processes that show windows for others (a Store app's
/// frame, the shell's pieces, dialogs) and open nothing when started.
fn no_new_window(exe: &str) -> bool {
    const HOSTS: [&str; 14] = [
        "applicationframehost.exe",
        "shellexperiencehost.exe",
        "startmenuexperiencehost.exe",
        "searchhost.exe",
        "searchapp.exe",
        "textinputhost.exe",
        "lockapp.exe",
        "dllhost.exe",
        "rundll32.exe",
        "consent.exe",
        "credentialuibroker.exe",
        "pickerhost.exe",
        "openwith.exe",
        "werfault.exe",
    ];
    let name = exe.rsplit('\\').next().unwrap_or(exe);
    HOSTS.contains(&name)
}

impl Tasks {
    /// `set`: the pin set that's on the bar, and `set_path` its file.
    pub fn new(
        set: crate::pin_sets::Set,
        set_path: std::path::PathBuf,
        grouping: crate::grouping::Grouping,
        log: Logger,
    ) -> Tasks {
        Tasks {
            log,
            wins: Vec::new(),
            groups: Vec::new(),
            pins: set.pins.iter().map(|line| Pin::from_line(line)).collect(),
            active: 0,
            worker: None,
            hooks: Vec::new(),
            bar: HWND::default(),
            icon_px: std::sync::Arc::new(std::sync::atomic::AtomicI32::new(32)),
            order: set.order,
            set_path,
            set_locked: false,
            set_lock_told: std::cell::Cell::new(false),
            exe_icons: std::collections::HashMap::new(),
            grouping,
            relaunch_icons: std::collections::HashMap::new(),
            no_launch: std::collections::HashSet::new(),
            extras: std::collections::HashMap::new(),
            extras_at: 0,
            names: std::collections::HashMap::new(),
            probed: std::collections::HashSet::new(),
            asked_new: Vec::new(),
            single: std::collections::HashSet::new(),
        }
    }

    /// Start the shell worker and have it read the pins.
    pub fn start_worker(&mut self, bar: HWND, icon_px: i32) {
        self.bar = bar;
        self.icon_px.store(icon_px, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        let size = self.icon_px.clone();
        let log = self.log.clone();
        if std::thread::Builder::new()
            .name("shell".into())
            .stack_size(512 * 1024)
            .spawn(move || shell_worker(rx, size, log))
            .is_ok()
        {
            self.worker = Some(tx);
        } else {
            self.log.error("couldn't start the shell worker thread");
        }
        let specs: Vec<String> = self.pins.iter().map(|p| p.spec.clone()).collect();
        for s in specs {
            self.probe(Some(Job::Launch(s)));
        }
        for (i, p) in self.pins.iter().enumerate() {
            self.job(Job::ResolvePin { index: i, spec: p.spec.clone() });
        }
    }

    pub fn start(&mut self, bar: HWND, icon_px: i32) {
        self.start_worker(bar, icon_px);
        unsafe {
            if !RegisterShellHookWindow(bar).as_bool() {
                self.log.error("RegisterShellHookWindow failed; the window list won't update");
            }
            for (a, b) in [(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE), (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED)] {
                let h = SetWinEventHook(
                    a,
                    b,
                    None,
                    Some(on_window_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if !h.is_invalid() {
                    self.hooks.push(h);
                }
            }
            self.active = hval(GetForegroundWindow());
            let mut all: Vec<isize> = Vec::new();
            let _ = EnumWindows(Some(collect_all), LPARAM(&mut all as *mut _ as isize));
            // EnumWindows is top of the z-order first; add bottom-up so the
            // list starts with the oldest-looking order.
            for h in all.into_iter().rev() {
                self.consider(h);
            }
        }
    }

    pub fn stop(&mut self) {
        unsafe {
            let _ = DeregisterShellHookWindow(self.bar);
            for h in self.hooks.drain(..) {
                let _ = UnhookWinEvent(h);
            }
        }
    }

    pub fn dpi_changed(&mut self, icon_px: i32) {
        self.icon_px.store(icon_px, std::sync::atomic::Ordering::Relaxed);
    }

    /// Open a file, URL or `ms-settings:` page on the shell worker.
    pub fn start_icon(&self, target: String) {
        self.job(Job::StartIcon(target));
    }

    pub fn launch(&self, spec: &str) {
        self.job(Job::Launch(spec.to_string()));
    }

    /// Run a program with arguments on the shell worker.
    pub fn run(&self, file: &str, params: &str) {
        self.job(Job::Run { file: file.into(), params: params.into() });
    }

    /// For `--pictures`: the pin whose line holds `pin` runs, with these
    /// windows.
    pub fn picture_windows(&mut self, pin: &str, wins: Vec<isize>, active: bool) {
        let Some(p) = self.pins.iter().find(|p| p.spec.to_lowercase().contains(&pin.to_lowercase())) else { return };
        if active {
            self.active = wins.first().copied().unwrap_or(0);
        }
        self.groups.push(Group {
            key: format!("picture:{pin}"),
            aumid: p.aumid.clone(),
            exe: p.target.clone().unwrap_or_default().to_lowercase(),
            store: false,
            wins,
            icon: HICON::default(),
            icon_q: 0,
            icon_owned: false,
            icon_floor: 0,
            relaunch: Relaunch::default(),
        });
    }

    /// Every listed window, top of the z-order first.
    pub fn windows_z(&self) -> Vec<isize> {
        let mut all: Vec<isize> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(collect_all), LPARAM(&mut all as *mut _ as isize));
        }
        all.into_iter().filter(|h| self.find(*h).is_some()).collect()
    }

    fn job(&self, j: Job) {
        if let Some(w) = &self.worker {
            let _ = w.send(j);
        }
    }

    fn find(&self, h: isize) -> Option<usize> {
        self.wins.iter().position(|w| w.hwnd == h)
    }

    fn group_of(&self, key: &str) -> Option<usize> {
        self.groups.iter().position(|g| g.key == key)
    }

    /// Add, keep or drop `h` according to the shell's rule. True if the list
    /// changed.
    pub fn consider(&mut self, h: isize) -> bool {
        let ok = eligible(hwnd(h));
        match (self.find(h), ok) {
            (Some(_), true) | (None, false) => false,
            (Some(_), false) => self.remove(h),
            (None, true) => {
                self.add(h);
                true
            }
        }
    }

    fn add(&mut self, h: isize) {
        let id = identify(hwnd(h));
        let key = self.grouping.key(&id.key, &id.exe, h);
        let gi = match self.group_of(&key) {
            Some(g) => g,
            None => {
                self.groups.push(Group {
                    key: key.clone(),
                    aumid: id.aumid.clone(),
                    exe: id.exe.clone(),
                    store: id.store,
                    wins: Vec::new(),
                    icon: HICON::default(),
                    icon_q: 0,
                    icon_owned: false,
                    icon_floor: 0,
                    relaunch: Relaunch::default(),
                });
                let gi = self.groups.len() - 1;
                // With a relaunch icon (a Chrome profile's badged one) the
                // plainer sources would only flash up before it.
                if id.relaunch.icon.is_none() {
                    let class_icon = unsafe { GetClassLongPtrW(hwnd(h), GCLP_HICON) } as isize;
                    if class_icon != 0 {
                        self.groups[gi].icon = HICON(class_icon as *mut _);
                        self.groups[gi].icon_q = Q_CLASS;
                    }
                    if let Some(a) = &id.aumid {
                        self.job(Job::SpecIcon {
                            key: key.clone(),
                            spec: format!("shell:AppsFolder\\{a}"),
                            exe: id.exe.clone(),
                        });
                    } else if !id.exe.is_empty() {
                        self.job(Job::ExeIcon { key: key.clone(), exe: id.exe.clone() });
                    }
                }
                gi
            }
        };
        self.adopt_relaunch(gi, &id.relaunch);
        let g = &self.groups[gi];
        let given = g.relaunch.name.clone().filter(|n| n.starts_with('@'));
        self.ask_name(given, g.aumid.clone(), g.exe.clone());
        let job = Self::group_launch(&self.groups[gi]);
        self.probe(job);
        self.groups[gi].wins.push(h);
        self.wins.push(Win { hwnd: h, key, flashing: false, seen: id.seen });
        self.request_window_icon(h);
    }

    /// Give group `gi` the relaunch details of one of its windows, if it has
    /// none yet. A relaunch icon is shown from the cache when it's there,
    /// else loaded; until then the group refuses plainer icons.
    fn adopt_relaunch(&mut self, gi: usize, r: &Relaunch) {
        let g = &mut self.groups[gi];
        if g.relaunch.command.is_none() {
            g.relaunch.command = r.command.clone();
        }
        if g.relaunch.name.is_none() {
            g.relaunch.name = r.name.clone();
        }
        let (Some(res), None) = (&r.icon, &g.relaunch.icon) else { return };
        g.relaunch.icon = Some(res.clone());
        g.icon_floor = Q_RELAUNCH;
        let key = g.key.clone();
        let mut fallbacks: Vec<String> = g.aumid.iter().map(|a| format!("shell:AppsFolder\\{a}")).collect();
        if !g.exe.is_empty() {
            fallbacks.push(g.exe.clone());
        }
        let px = self.icon_px.load(std::sync::atomic::Ordering::Relaxed);
        match self.relaunch_icons.get(&(lower(res), px)).copied() {
            Some(h) if !h.is_invalid() => {
                self.set_group_icon(&key, h.0 as isize, Q_RELAUNCH, false);
            }
            // Already on its way.
            Some(_) => {}
            None => {
                self.relaunch_icons.insert((lower(res), px), HICON::default());
                self.job(Job::RelaunchIcon { resource: res.clone(), fallbacks });
            }
        }
    }

    /// Re-read window `h`'s labels; if its app set or changed them since the
    /// window was added (an app may label a window after showing it), move it
    /// to the button they now say. True if it moved.
    fn recheck(&mut self, h: isize) -> bool {
        let Some(i) = self.find(h) else { return false };
        // Fully labelled (every Chrome profile window): nothing left to add.
        if matches!(self.wins[i].seen, (Some(_), true)) {
            return false;
        }
        let (aumid, relaunch) = window_ids(hwnd(h));
        let seen = (aumid, relaunch.icon.is_some());
        if seen == self.wins[i].seen {
            return false;
        }
        self.log.info(format!("window {h:#x} relabelled {:?} -> {:?}; moving it", self.wins[i].seen, seen));
        let flashing = self.wins[i].flashing;
        self.remove(h);
        self.add(h);
        if let Some(j) = self.find(h) {
            self.wins[j].flashing = flashing;
        }
        true
    }

    fn request_window_icon(&self, h: isize) {
        unsafe {
            // Asynchronous: a hung app can't stall the bar.
            let _ =
                SendMessageCallbackW(hwnd(h), WM_GETICON, WPARAM(ICON_BIG as usize), LPARAM(0), Some(icon_reply), 0);
        }
    }

    fn remove(&mut self, h: isize) -> bool {
        let Some(i) = self.find(h) else { return false };
        let w = self.wins.remove(i);
        if let Some(gi) = self.group_of(&w.key) {
            self.groups[gi].wins.retain(|&x| x != h);
            if self.groups[gi].wins.is_empty() {
                let g = self.groups.remove(gi);
                if g.icon_owned {
                    super::icons::destroy(g.icon);
                }
            }
        }
        true
    }

    /// A shell hook message. True if the bar needs repainting.
    pub fn on_shell(&mut self, code: u32, h: isize) -> bool {
        match code & !HSHELL_HIGHBIT {
            HSHELL_WINDOWCREATED | HSHELL_WINDOWREPLACING => self.consider(h),
            HSHELL_WINDOWDESTROYED | HSHELL_WINDOWREPLACED => self.remove(h),
            HSHELL_WINDOWACTIVATED => {
                self.active = h;
                self.consider(h);
                self.recheck(h);
                if let Some(i) = self.find(h) {
                    self.wins[i].flashing = false;
                }
                true
            }
            HSHELL_REDRAW => {
                let changed = self.consider(h);
                let moved = self.recheck(h);
                let mut flashed = false;
                if let Some(i) = self.find(h) {
                    if code & HSHELL_HIGHBIT != 0 {
                        let now = h != self.active;
                        flashed = std::mem::replace(&mut self.wins[i].flashing, now) != now;
                    }
                    self.request_window_icon(h);
                }
                // Mostly a new title, which the bar doesn't show, and some
                // apps send many a second. If the icon changed, its
                // reply repaints.
                changed || moved || flashed
            }
            _ => false,
        }
    }

    /// An app set a badge or its progress. True if a button changed.
    pub fn on_button(&mut self, m: super::taskband::Msg) -> bool {
        use super::taskband::What;
        let gone = |e: &mut Extra| super::icons::destroy(std::mem::take(&mut e.badge));
        self.extras.retain(|&h, e| {
            let there = h == m.window || unsafe { IsWindow(Some(hwnd(h))) }.as_bool();
            if !there {
                gone(e);
            }
            there
        });
        let e = self.extras.entry(m.window).or_default();
        let changed = match m.what {
            What::Progress(said) => {
                let new = e.progress.on(said);
                std::mem::replace(&mut e.progress, new) != new
            }
            What::Badge(icon) => {
                let had = !e.badge.is_invalid();
                gone(e);
                e.badge = HICON(icon as *mut _);
                self.extras_at += 1;
                e.at = self.extras_at;
                had || icon != 0
            }
            What::Buttons(said, new_set) => {
                e.tools.say(said, new_set);
                false
            }
            What::Pictures(bytes) => {
                e.tools.set_images(&bytes);
                false
            }
        };
        if e.badge.is_invalid() && e.progress == Default::default() && e.tools.is_empty() {
            self.extras.remove(&m.window);
        }
        changed && self.find(m.window).is_some()
    }

    /// The buttons window `h` has under its preview, with their pictures.
    pub fn tools(&self, h: isize) -> Vec<(&crate::thumb_buttons::Button, HICON)> {
        self.extras.get(&h).map_or(Vec::new(), |e| e.tools.shown().collect())
    }

    /// The badge and progress on button `i`.
    pub fn extras(&self, i: usize) -> Extras {
        if self.extras.is_empty() {
            return Extras::default();
        }
        let wins = self.windows_of(i);
        let of = || wins.iter().filter_map(|h| self.extras.get(h));
        Extras {
            progress: crate::progress::of_button(of().map(|e| e.progress)),
            badge: of().filter(|e| !e.badge.is_invalid()).max_by_key(|e| e.at).map(|e| e.badge).unwrap_or_default(),
        }
    }

    pub fn on_icon(&mut self, m: IconMsg) -> bool {
        match m {
            IconMsg::Name { key, name } => {
                self.names.insert(key, name);
                // Shown only in the "more" panel and on hover.
                true
            }
            IconMsg::NoLaunch { what, tried } => {
                let why = if tried {
                    "Windows wouldn't start"
                } else {
                    "a check (nothing was started) found that Windows can't start"
                };
                self.log.info(format!("{why} {what}; New window not offered for it"));
                self.no_launch.insert(what);
                false
            }
            IconMsg::Window { hwnd: h, hicon } => {
                let Some(i) = self.find(h) else { return false };
                let key = self.wins[i].key.clone();
                self.set_group_icon(&key, hicon, Q_WINDOW, false)
            }
            IconMsg::Group { key, hicon, quality } => self.set_group_icon(&key, hicon, quality, true),
            IconMsg::Exe { exe, hicon } => {
                if hicon == 0 {
                    return false;
                }
                if let Some(old) = self.exe_icons.insert(exe, HICON(hicon as *mut _)) {
                    if !old.is_invalid() {
                        super::icons::destroy(old);
                    }
                }
                true
            }
            IconMsg::Pin { index, spec, target, aumid, hicon } => {
                // Asked for a pin that has since gone or moved (another pin
                // set, an unpin): not this one's icon.
                let Some(p) = self.pins.get_mut(index).filter(|p| p.spec == spec) else {
                    if hicon != 0 {
                        super::icons::destroy(HICON(hicon as *mut _));
                    }
                    return false;
                };
                p.target = p.windows.clone().or(target);
                p.aumid = aumid;
                let (a, exe) = (p.aumid.clone(), p.target.clone().unwrap_or_default());
                if !lower(&spec).ends_with(".lnk") {
                    self.ask_name(None, a, exe);
                }
                let Some(p) = self.pins.get_mut(index) else { return false };
                if hicon != 0 {
                    if !p.icon.is_invalid() {
                        super::icons::destroy(p.icon);
                    }
                    p.icon = HICON(hicon as *mut _);
                }
                true
            }
            IconMsg::Relaunch { resource, px, hicon } => self.relaunch_icon_loaded(&resource, px, hicon),
        }
    }

    /// A relaunch icon arrived: keep it and show it on every group that
    /// names it. With none to show, let those groups take plainer icons.
    fn relaunch_icon_loaded(&mut self, resource: &str, px: i32, hicon: isize) -> bool {
        let named = |g: &Group| g.relaunch.icon.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(resource));
        let keys: Vec<String> = self.groups.iter().filter(|g| named(g)).map(|g| g.key.clone()).collect();
        if hicon == 0 {
            self.log.info(format!("no icon in {resource}"));
            // Not "loading" any more: the next window may try again.
            self.relaunch_icons.remove(&(lower(resource), px));
            for g in self.groups.iter_mut().filter(|g| named(g)) {
                g.icon_floor = 0;
            }
            let wins: Vec<isize> = self.wins.iter().filter(|w| keys.contains(&w.key)).map(|w| w.hwnd).collect();
            for w in wins {
                self.request_window_icon(w);
            }
            return false;
        }
        let slot = self.relaunch_icons.entry((lower(resource), px)).or_default();
        let h = if slot.is_invalid() {
            *slot = HICON(hicon as *mut _);
            hicon
        } else {
            // Loaded twice: keep the first, which groups may already show.
            super::icons::destroy(HICON(hicon as *mut _));
            slot.0 as isize
        };
        let mut changed = false;
        for k in keys {
            changed |= self.set_group_icon(&k, h, Q_RELAUNCH, false);
        }
        changed
    }

    fn set_group_icon(&mut self, key: &str, hicon: isize, q: u8, owned: bool) -> bool {
        let destroy = |h: isize| {
            if owned && h != 0 {
                super::icons::destroy(HICON(h as *mut _));
            }
        };
        let Some(gi) = self.group_of(key) else {
            destroy(hicon);
            return false;
        };
        let g = &mut self.groups[gi];
        if hicon == 0 || q < g.icon_q || q < g.icon_floor || (g.store && q == Q_WINDOW && g.icon_q == Q_APPSFOLDER) {
            destroy(hicon);
            return false;
        }
        // A window's own icon, asked for again: is it any different?
        if !owned && !g.icon_owned && g.icon_q == q && !super::icons::refreshed(g.icon, HICON(hicon as *mut _)) {
            g.icon = HICON(hicon as *mut _);
            return false;
        }
        if g.icon_owned && g.icon.0 as isize != hicon {
            super::icons::destroy(g.icon);
        }
        g.icon = HICON(hicon as *mut _);
        g.icon_q = q;
        g.icon_owned = owned;
        true
    }

    fn slots(&self) -> Vec<Slot> {
        use crate::identity::{claim, AppId, PinId};
        let pins: Vec<PinId> =
            self.pins.iter().map(|p| PinId { aumid: p.aumid.as_deref(), target: p.target.as_deref() }).collect();
        let apps: Vec<AppId> = self.groups.iter().map(|g| AppId { aumid: g.aumid.as_deref(), exe: &g.exe }).collect();
        let mut used = vec![false; self.groups.len()];
        let mut out = Vec::new();
        for (pi, g) in claim(&pins, &apps).into_iter().enumerate() {
            if let Some(g) = g {
                used[g] = true;
            }
            out.push(Slot::Pin(pi, g));
        }
        for (gi, u) in used.iter().enumerate() {
            if !u {
                out.push(Slot::Group(gi));
            }
        }
        crate::order::sort_by_order(&mut out, &self.order, |s| self.slot_key_of(s));
        out
    }

    fn slot_key_of(&self, s: &Slot) -> String {
        match s {
            Slot::Pin(p, _) => format!("pin:{}", self.pins[*p].spec.to_lowercase()),
            Slot::Group(g) => format!("app:{}", self.groups[*g].key),
        }
    }

    /// The app behind button `i`, the same whether it's pinned or not: its
    /// AppUserModelID, or else its exe (lower case). For per-app looks.
    pub fn look_key(&self, i: usize) -> Option<String> {
        let key = match self.slots().get(i)? {
            Slot::Pin(_, Some(g)) | Slot::Group(g) => {
                let g = &self.groups[*g];
                g.aumid.clone().unwrap_or_else(|| g.exe.clone())
            }
            Slot::Pin(p, None) => {
                let p = &self.pins[*p];
                p.aumid
                    .clone()
                    .or_else(|| p.windows.clone())
                    .or_else(|| p.target.clone())
                    .unwrap_or_else(|| p.spec.clone())
            }
        };
        Some(key.to_lowercase())
    }

    /// What button `i`'s app is called, for a picture named after it: its
    /// pin's shortcut (which can name one browser profile), then its exe.
    pub fn names(&self, i: usize) -> Vec<String> {
        let pin = match self.slots().get(i) {
            Some(Slot::Pin(p, _)) => {
                Some(self.pins[*p].spec.clone()).filter(|s| !s.to_lowercase().starts_with("shell:"))
            }
            _ => None,
        };
        pin.into_iter().chain(self.exes(i)).collect()
    }

    /// What `names` files an app under.
    fn name_key(aumid: Option<&str>, exe: &str) -> String {
        lower(aumid.unwrap_or(exe))
    }

    /// Have the worker look an app's name up, once.
    fn ask_name(&mut self, given: Option<String>, aumid: Option<String>, exe: String) {
        let key = Self::name_key(aumid.as_deref(), &exe);
        if !key.is_empty() && !self.names.contains_key(&key) {
            self.names.insert(key.clone(), String::new());
            self.job(Job::Name { key, given, aumid, exe });
        }
    }

    /// Button `i`'s app by name: its pin's shortcut, what its window calls
    /// it, the name Windows has for it, then its exe or its Store id.
    pub fn title(&self, i: usize) -> String {
        let (pin, g) = match self.slots().get(i) {
            Some(Slot::Pin(p, g)) => (Some(&self.pins[*p]), g.map(|g| &self.groups[g])),
            Some(Slot::Group(g)) => (None, Some(&self.groups[*g])),
            None => return String::new(),
        };
        let spec = pin.map(|p| p.spec.as_str());
        let link = spec.filter(|s| s.to_lowercase().ends_with(".lnk"));
        let own = g.and_then(|g| g.relaunch.name.as_deref()).filter(|n| !n.starts_with('@') && !n.trim().is_empty());
        if let (None, Some(n)) = (link, own) {
            return n.to_string();
        }
        if link.is_none() {
            let of_group = g.map(|g| Self::name_key(g.aumid.as_deref(), &g.exe));
            let of_pin = pin.map(|p| Self::name_key(p.aumid.as_deref(), p.target.as_deref().unwrap_or("")));
            let known =
                [of_group, of_pin].into_iter().flatten().find_map(|k| self.names.get(&k).filter(|n| !n.is_empty()));
            if let Some(n) = known {
                return n.clone();
            }
        }
        let store = spec
            .filter(|s| s.to_lowercase().starts_with("shell:"))
            .or(g.filter(|g| g.store).and_then(|g| g.aumid.as_deref()).filter(|a| a.contains('!')));
        let exe = g.map(|g| g.exe.as_str()).filter(|e| !e.is_empty());
        crate::identity::title(link.or(store).or(exe).or(spec).unwrap_or(""))
    }

    /// The remembered identity of button `i`.
    pub fn slot_key(&self, i: usize) -> Option<String> {
        self.slots().get(i).map(|s| self.slot_key_of(s))
    }

    /// Where the button with `key` ([`slot_key`](Self::slot_key)) is now.
    pub fn index_of(&self, key: &str) -> Option<usize> {
        self.slots().iter().position(|s| self.slot_key_of(s) == key)
    }

    /// Move the button with `key` to app position `index` (counted
    /// without it) and remember the order. Spacers and dividers keep their
    /// places among the others.
    pub fn move_slot(&mut self, key: &str, index: usize) {
        let row: Vec<String> = self.row_keys().into_iter().filter(|k| k != key).collect();
        let at = crate::order::row_index_of_app(&row, index);
        self.move_in_row(key, at);
    }

    /// The bar's row: app buttons and the spacers and dividers among them,
    /// as keys, in order.
    fn row_keys(&self) -> Vec<String> {
        let slots: Vec<String> = self.slots().iter().map(|s| self.slot_key_of(s)).collect();
        crate::order::merge(&slots, &self.order)
    }

    /// The bar's row: app button `i`, or a spacer or divider (its key, and
    /// whether it's a divider).
    pub fn row(&self) -> Vec<RowItem> {
        let mut app = 0;
        self.row_keys()
            .into_iter()
            .map(|k| match crate::order::sep_kind(&k) {
                Some(divider) => RowItem::Sep(k, divider),
                None => {
                    app += 1;
                    RowItem::App(app - 1)
                }
            })
            .collect()
    }

    /// Move `key` (an app button's or a separator's) to `index` in the row,
    /// counted without it, and remember the order.
    pub fn move_in_row(&mut self, key: &str, index: usize) {
        let current = self.row_keys();
        self.order = crate::order::place(&current, key, index, &self.order);
        self.save();
    }

    /// A new spacer or divider, after the last app button.
    pub fn add_sep(&mut self, divider: bool) {
        let key = crate::order::new_sep_key(&self.order, divider);
        let end = self.row_keys().len();
        self.order.push(key.clone());
        self.move_in_row(&key, end);
    }

    pub fn remove_sep(&mut self, key: &str) {
        self.order.retain(|k| k != key);
        self.save();
    }

    /// Button `i`'s pin as its set's file holds it, if it's pinned.
    pub fn pin_line(&self, i: usize) -> Option<String> {
        match self.slots().into_iter().nth(i)? {
            Slot::Pin(p, _) => Some(self.pins[p].line()),
            Slot::Group(_) => None,
        }
    }

    /// Every pin as its set's file holds it: `<spec>` or `<spec> | <exe>`.
    pub fn pin_lines(&self) -> Vec<String> {
        self.pins.iter().map(Pin::line).collect()
    }

    /// The pin set's file and what it should hold now. `None` while the
    /// file is one that couldn't be read ([`Tasks::lock_set`]).
    pub fn set_text(&self) -> Option<(std::path::PathBuf, String)> {
        if self.set_locked {
            if !self.set_lock_told.replace(true) {
                self.log.error(format!(
                    "the pin set isn't being saved: {} couldn't be read at start and is left as it is",
                    self.set_path.display()
                ));
            }
            return None;
        }
        Some((self.set_path.clone(), crate::pin_sets::format(&self.pin_lines(), &self.order, &super::sets::base())))
    }

    /// The set's file couldn't be read: never write over it.
    pub fn lock_set(&mut self) {
        self.set_locked = true;
    }

    /// Keep the pin set as it stands: pins, order, spacers and dividers.
    /// Off the UI thread (it never waits on the disk), on the shell worker
    /// so that writes land in the order they were asked for.
    pub fn save(&self) {
        let Some((path, text)) = self.set_text() else { return };
        match &self.worker {
            Some(w) => {
                let _ = w.send(Job::Write { path, text });
            }
            None => {
                let log = self.log.clone();
                let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || write_set(&path, &text, &log));
            }
        }
    }

    /// Work on the pin sets' files, after every write and removal asked for
    /// before it and before any asked for later.
    pub fn in_turn(&self, f: impl FnOnce() + Send + 'static) {
        match &self.worker {
            Some(w) => {
                let _ = w.send(Job::Do(Box::new(f)));
            }
            None => {
                let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(f);
            }
        }
    }

    /// The same pins and order kept under another file from now on (a new
    /// pin set starts as a copy of the one on the bar).
    pub fn save_as(&mut self, path: std::path::PathBuf) {
        self.set_path = path;
        self.set_locked = false;
        self.save();
    }

    /// Another pin set on the bar: its pins and order in place of these.
    /// Running apps keep their buttons; only what's pinned changes.
    pub fn replace_set(&mut self, set: crate::pin_sets::Set, path: std::path::PathBuf) {
        for p in self.pins.drain(..) {
            if !p.icon.is_invalid() {
                super::icons::destroy(p.icon);
            }
        }
        self.pins = set.pins.iter().map(|line| Pin::from_line(line)).collect();
        self.order = set.order;
        self.set_path = path;
        self.set_locked = false;
        let specs: Vec<String> = self.pins.iter().map(|p| p.spec.clone()).collect();
        for (i, s) in specs.into_iter().enumerate() {
            self.job(Job::ResolvePin { index: i, spec: s.clone() });
            self.probe(Some(Job::Launch(s)));
        }
    }

    /// Whether `spec` is a shortcut NimbleBar wrote for a pin (in `pins\`).
    pub fn is_own_link(spec: &str) -> bool {
        let dir = std::path::Path::new(spec).parent().map(|d| lower(&d.to_string_lossy()));
        dir == Some(lower(&pins_dir().to_string_lossy()))
    }

    pub fn len(&self) -> usize {
        self.slots().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn button(&self, i: usize) -> TaskButton {
        let group_button = |g: &Group, fallback: HICON| TaskButton {
            icon: if g.icon.is_invalid() { fallback } else { g.icon },
            running: true,
            active: g.wins.contains(&self.active),
            flashing: g.wins.iter().any(|h| self.find(*h).map(|i| self.wins[i].flashing).unwrap_or(false)),
        };
        match self.slots().get(i) {
            Some(Slot::Pin(p, Some(g))) => {
                let mut b = group_button(&self.groups[*g], self.pins[*p].icon);
                if !self.pins[*p].icon.is_invalid() {
                    b.icon = self.pins[*p].icon;
                }
                b
            }
            Some(Slot::Pin(p, None)) => {
                TaskButton { icon: self.pins[*p].icon, running: false, active: false, flashing: false }
            }
            Some(Slot::Group(g)) => group_button(&self.groups[*g], HICON::default()),
            None => TaskButton { icon: HICON::default(), running: false, active: false, flashing: false },
        }
    }

    fn focus(h: HWND) {
        unsafe {
            if IsIconic(h).as_bool() {
                // Async: a hung app can't stall the bar.
                let _ = ShowWindowAsync(h, SW_RESTORE);
            }
            force_foreground(h);
        }
    }

    /// `raise`: only ever bring it forward.
    fn activate_group(&self, g: &Group, raise: bool) {
        let fg = hval(unsafe { GetForegroundWindow() });
        match g.wins.iter().position(|&w| w == fg) {
            Some(_) if raise => Self::focus(hwnd(fg)),
            Some(_) if g.wins.len() == 1 => unsafe {
                let _ = ShowWindowAsync(hwnd(fg), SW_MINIMIZE);
            },
            Some(pos) => Self::focus(hwnd(g.wins[(pos + 1) % g.wins.len()])),
            None => {
                if let Some(&w) = g.wins.first() {
                    Self::focus(hwnd(w));
                }
            }
        }
    }

    /// The app on button `i` as Windows files its jump list: its id and exe.
    fn jump_app(&self, i: usize) -> Option<(Option<String>, String)> {
        let (p, g) = match self.slots().into_iter().nth(i)? {
            Slot::Pin(p, g) => (Some(&self.pins[p]), g.map(|g| &self.groups[g])),
            Slot::Group(g) => (None, Some(&self.groups[g])),
        };
        let aumid = g.and_then(|g| g.aumid.clone()).or_else(|| p.and_then(|p| p.aumid.clone()));
        let exe = g.map(|g| g.exe.clone()).filter(|e| !e.is_empty()).or_else(|| p.and_then(|p| p.target.clone()));
        Some((aumid, exe.unwrap_or_default()))
    }

    /// Have the worker read button `i`'s jump list (`WM_APP_JUMPS`).
    pub fn ask_jumps(&self, i: usize, ask: u32) {
        if let Some((aumid, exe)) = self.jump_app(i) {
            self.job(Job::Jumps { ask, aumid, exe });
        }
    }

    /// Open a row of button `i`'s jump list.
    pub fn open_jump(&self, i: usize, item: super::jumps::Item) {
        let exe = self.jump_app(i).map(|(_, e)| e).unwrap_or_default();
        self.job(Job::Open { item, exe });
    }

    /// Pin a file to the jump list of the app `id`, unpin or remove it.
    pub fn change_jump(&self, id: String, item: super::jumps::Item, how: super::jumps::Change) {
        let log = self.log.clone();
        self.job(Job::Do(Box::new(move || {
            if let Err(e) = super::jumps::change(&id, &item, how) {
                log.info(format!("a jump list wasn't changed as asked: {e}"));
            }
        })));
    }

    /// Whether clicking button `i` starts its app (a pin with no window).
    pub fn launches(&self, i: usize) -> bool {
        matches!(self.slots().get(i), Some(Slot::Pin(_, None)))
    }

    /// Click button `i`. `raise`: don't minimise it or go to its next window
    /// if it's in front already.
    pub fn click(&mut self, i: usize, raise: bool) {
        match self.slots().get(i) {
            Some(Slot::Pin(_, Some(g))) | Some(Slot::Group(g)) => self.activate_group(&self.groups[*g], raise),
            Some(Slot::Pin(p, None)) => self.job(Job::Launch(self.pins[*p].spec.clone())),
            None => {}
        }
    }

    /// The icon for an exe (lower-case path): its button's if it has one,
    /// else fetched once in the background (null until it arrives).
    pub fn exe_icon(&mut self, exe: &str) -> HICON {
        if let Some(g) = self.groups.iter().find(|g| g.exe == exe && !g.icon.is_invalid()) {
            return g.icon;
        }
        if let Some(h) = self.exe_icons.get(exe) {
            return *h;
        }
        self.exe_icons.insert(exe.to_string(), HICON::default());
        self.job(Job::VolumeIcon { exe: exe.to_string() });
        HICON::default()
    }

    /// What would start a new copy of the app behind a running group.
    /// None for Windows' own hosts, which open nothing of their own, and for
    /// a packaged app's exe with no app id: Windows won't start those
    /// directly (New window failed for those).
    fn group_spec(g: &Group) -> Option<String> {
        let packaged = g.exe.contains("\\windowsapps\\");
        match (&g.aumid, g.store || packaged) {
            (Some(a), true) => Some(format!("shell:AppsFolder\\{a}")),
            _ if packaged || g.exe.is_empty() || no_new_window(&g.exe) => None,
            _ => Some(g.exe.clone()),
        }
    }

    /// How to open another window of a running group: the relaunch command
    /// its windows gave (a Chrome profile's own `--profile-directory`), else
    /// the app itself.
    fn group_launch(g: &Group) -> Option<Job> {
        if let Some(cmd) = &g.relaunch.command {
            let (file, params) = crate::identity::split_command(cmd);
            if !file.is_empty() {
                return Some(Job::Run { file, params });
            }
        }
        Self::group_spec(g).map(Job::Launch)
    }

    /// Check `job`'s program once, in the background, ahead of any click.
    fn probe(&mut self, job: Option<Job>) {
        let what = match job {
            Some(Job::Launch(s)) => s,
            Some(Job::Run { file, .. }) => file,
            _ => return,
        };
        if self.probed.insert(lower(&what)) {
            self.job(Job::Probe(what));
        }
    }

    fn launch_of(&self, i: usize) -> Option<Job> {
        let job = match self.slots().get(i)? {
            Slot::Pin(p, _) => Some(Job::Launch(self.pins[*p].spec.clone())),
            Slot::Group(g) => Self::group_launch(&self.groups[*g]),
        }?;
        // Not what Windows already refused to start.
        let what = match &job {
            Job::Launch(s) => lower(s),
            Job::Run { file, .. } => lower(file),
            _ => String::new(),
        };
        (!self.no_launch.contains(&what)).then_some(job)
    }

    pub fn launch_new(&mut self, i: usize) {
        if let Some(j) = self.launch_of(i) {
            // A running app: see whether a window comes of it.
            if let (Some(key), Some(n)) = (self.slot_key(i), self.menu_windows(i)) {
                if n > 0 {
                    self.asked_new.retain(|(k, _, _)| *k != key);
                    self.asked_new.push((key, n, std::time::Instant::now()));
                }
            }
            self.job(j);
        }
    }

    /// Button `i`'s windows now.
    fn menu_windows(&self, i: usize) -> Option<usize> {
        match self.slots().into_iter().nth(i)? {
            Slot::Pin(_, g) => Some(g.map(|g| self.groups[g].wins.len()).unwrap_or(0)),
            Slot::Group(g) => Some(self.groups[g].wins.len()),
        }
    }

    /// What the right-click menu for button `i` can offer.
    pub fn menu_info(&mut self, i: usize) -> Option<MenuInfo> {
        // New window asked of an app over 8 s ago that brought no window:
        // it keeps one (single-instance), so stop offering it.
        let now = std::time::Instant::now();
        let done: Vec<(String, usize)> = self
            .asked_new
            .iter()
            .filter(|(_, _, t)| now.duration_since(*t).as_secs() >= 8)
            .map(|(k, n, _)| (k.clone(), *n))
            .collect();
        self.asked_new.retain(|(_, _, t)| now.duration_since(*t).as_secs() < 8);
        for (key, before) in done {
            let after = (0..self.len())
                .find(|j| self.slot_key(*j).as_deref() == Some(key.as_str()))
                .and_then(|j| self.menu_windows(j))
                .unwrap_or(0);
            if after <= before {
                self.log.info(format!("{key} opened no new window; New window no longer offered for it"));
                self.single.insert(key);
            }
        }
        let slot = self.slots().into_iter().nth(i)?;
        let (pinned, g) = match slot {
            Slot::Pin(_, g) => (true, g),
            Slot::Group(g) => (false, Some(g)),
        };
        let windows = g.map(|g| self.groups[g].wins.len()).unwrap_or(0);
        let single = windows > 0 && self.slot_key(i).is_some_and(|k| self.single.contains(&k));
        let can_launch = self.launch_of(i).is_some();
        Some(MenuInfo { pinned, can_launch, can_new: can_launch && !single, windows })
    }

    /// Every pin's spec, target and AUMID, as resolved so far.
    pub fn pin_list(&self) -> Vec<crate::pin_sync::Ours> {
        self.pins
            .iter()
            .map(|p| crate::pin_sync::Ours { spec: p.spec.clone(), target: p.target.clone(), aumid: p.aumid.clone() })
            .collect()
    }

    /// Pin `spec` (a shortcut, exe or `shell:AppsFolder\` id) at the end.
    pub fn add_pin_spec(&mut self, spec: &str) {
        if self.pins.iter().any(|p| p.spec.eq_ignore_ascii_case(spec)) {
            return;
        }
        self.pins.push(Pin {
            spec: spec.to_string(),
            windows: None,
            aumid: None,
            target: None,
            icon: HICON::default(),
        });
        self.job(Job::ResolvePin { index: self.pins.len() - 1, spec: spec.to_string() });
        self.probe(Some(Job::Launch(spec.to_string())));
    }

    /// Take out the pin whose spec is `spec`; a running app keeps its button.
    pub fn remove_pin_spec(&mut self, spec: &str) -> bool {
        let Some(p) = self.pins.iter().position(|p| p.spec.eq_ignore_ascii_case(spec)) else { return false };
        let pin = self.pins.remove(p);
        if !pin.icon.is_invalid() {
            super::icons::destroy(pin.icon);
        }
        // Later pins moved down one; their icons and targets are asked for
        // again under their new places.
        for (i, q) in self.pins.iter().enumerate().skip(p) {
            self.job(Job::ResolvePin { index: i, spec: q.spec.clone() });
        }
        true
    }

    /// Pin the running app on button `i`, keeping its place. Returns the
    /// spec to add to the settings file.
    pub fn pin(&mut self, i: usize) -> Option<String> {
        let Some(Slot::Group(gi)) = self.slots().into_iter().nth(i) else { return None };
        let g = &self.groups[gi];
        let (spec, target, make) = match &g.relaunch.command {
            // As the native taskbar does: a shortcut with the window's
            // relaunch command, AUMID, icon and name, so the pin opens this
            // Chrome profile and takes only its windows.
            Some(cmd) => {
                let (file, params) = crate::identity::split_command(cmd);
                let name = g.relaunch.name.clone().unwrap_or_default();
                let fallback = g.aumid.clone().unwrap_or_else(|| crate::grouping::exe_name(&file));
                let path =
                    pins_dir().join(crate::identity::link_file_name(&name, &fallback)).to_string_lossy().into_owned();
                let target = Some(lower(&file));
                let make = Job::MakeLink {
                    path: path.clone(),
                    file,
                    params,
                    aumid: g.aumid.clone(),
                    icon: g.relaunch.icon.clone(),
                    name,
                };
                (path, target, Some(make))
            }
            None => (Self::group_spec(g)?, if g.exe.is_empty() { None } else { Some(g.exe.clone()) }, None),
        };
        let pin = Pin { spec: spec.clone(), windows: None, aumid: g.aumid.clone(), target, icon: HICON::default() };
        if let Some(m) = make {
            self.job(m);
        }
        self.pins.push(pin);
        self.job(Job::ResolvePin { index: self.pins.len() - 1, spec: spec.clone() });
        self.move_slot(&format!("pin:{}", spec.to_lowercase()), i);
        Some(spec)
    }

    /// Unpin button `i`, keeping a running app's place. Returns the spec to
    /// take out of the settings file.
    pub fn unpin(&mut self, i: usize) -> Option<String> {
        let Some(Slot::Pin(p, g)) = self.slots().into_iter().nth(i) else { return None };
        let pin = self.pins.remove(p);
        if !pin.icon.is_invalid() {
            super::icons::destroy(pin.icon);
        }
        // Later pins moved down one; their icons and targets are asked for
        // again under their new places.
        for (j, q) in self.pins.iter().enumerate().skip(p) {
            self.job(Job::ResolvePin { index: j, spec: q.spec.clone() });
        }
        match g {
            Some(g) => {
                let key = format!("app:{}", self.groups[g].key);
                self.move_slot(&key, i);
            }
            None => self.save(),
        }
        // A shortcut NimbleBar wrote for the pin goes with it, unless
        // another pin set still uses it: the caller's to check
        // (`is_own_link`, `remove_link`).
        Some(pin.spec)
    }

    /// Delete a shortcut NimbleBar made for a pin no set has any more.
    pub fn remove_link(&self, spec: &str) {
        self.job(Job::RemoveLink(spec.to_string()));
    }

    /// Ask every window of button `i` to close (as its close button would).
    pub fn close_all(&self, i: usize) {
        if let Some(Slot::Pin(_, Some(g)) | Slot::Group(g)) = self.slots().into_iter().nth(i) {
            for &w in &self.groups[g].wins {
                unsafe {
                    let _ = PostMessageW(Some(hwnd(w)), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    /// End task: stop the processes that own button `i`'s windows, as Task
    /// Manager's End task does. Explorer and NimbleBar itself are left
    /// alone. Returns what happened, for the log.
    pub fn end_task(&self, i: usize) -> String {
        let Some(Slot::Pin(_, Some(g)) | Slot::Group(g)) = self.slots().into_iter().nth(i) else {
            return "nothing running".into();
        };
        let me = unsafe { GetCurrentProcessId() };
        let mut pids: Vec<u32> = Vec::new();
        for &w in &self.groups[g].wins {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd(w), Some(&mut pid)) };
            if pid != 0 && pid != me && !pids.contains(&pid) {
                pids.push(pid);
            }
        }
        let mut out = Vec::new();
        for pid in pids {
            let exe = exe_of_pid(pid).unwrap_or_default();
            if crate::grouping::exe_name(&exe).eq_ignore_ascii_case("explorer.exe") {
                out.push(format!("{pid} explorer.exe left running"));
                continue;
            }
            let done = unsafe {
                OpenProcess(PROCESS_TERMINATE, false, pid).ok().map(|h| {
                    let r = TerminateProcess(h, 1).is_ok();
                    let _ = CloseHandle(h);
                    r
                })
            };
            out.push(format!(
                "{pid} {} {}",
                crate::grouping::exe_name(&exe),
                match done {
                    Some(true) => "ended",
                    Some(false) => "couldn't be ended",
                    None => "couldn't be opened (it may run as administrator)",
                }
            ));
        }
        out.join(", ")
    }

    /// Middle-click on button `i`, as the setting `app_middle_click` has it.
    pub fn middle_click(&mut self, i: usize, does: crate::config::MiddleClick) {
        use crate::config::MiddleAct;
        // The menu's own test for "New window", which knows the apps that
        // were asked for one and opened none.
        let Some(m) = self.menu_info(i) else { return };
        match does.act(m.windows, m.can_new) {
            MiddleAct::Start => self.click(i, false),
            MiddleAct::NewWindow => self.launch_new(i),
            MiddleAct::ShowFront => {
                if let Some(w) = self.front_window(i) {
                    self.show_window(w);
                }
            }
            MiddleAct::CloseFront => {
                if let Some(w) = self.front_window(i) {
                    unsafe {
                        let _ = PostMessageW(Some(hwnd(w)), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
    }

    /// Button `i`'s window nearest the front, else its first.
    fn front_window(&self, i: usize) -> Option<isize> {
        let wins = self.windows_of(i);
        self.windows_z().into_iter().find(|h| wins.contains(h)).or(wins.first().copied())
    }

    /// The windows behind button `i`, in the order they opened.
    pub fn windows_of(&self, i: usize) -> Vec<isize> {
        match self.slots().into_iter().nth(i) {
            Some(Slot::Pin(_, Some(g)) | Slot::Group(g)) => self.groups[g].wins.clone(),
            _ => Vec::new(),
        }
    }

    /// Bring window `h` to the front (a preview click).
    pub fn show_window(&self, h: isize) {
        Self::focus(hwnd(h));
    }

    /// The exe paths (lower case) behind button `i`, for wheel volume.
    pub fn exes(&self, i: usize) -> Vec<String> {
        match self.slots().get(i) {
            Some(Slot::Pin(_, Some(g))) | Some(Slot::Group(g)) => vec![self.groups[*g].exe.clone()],
            Some(Slot::Pin(p, None)) => self.pins[*p].target.clone().into_iter().collect(),
            None => Vec::new(),
        }
    }
}

unsafe extern "system" fn collect_all(h: HWND, lp: LPARAM) -> BOOL {
    unsafe { (*(lp.0 as *mut Vec<isize>)).push(hval(h)) };
    BOOL(1)
}

/// `SetForegroundWindow`, made to work from a bar that never takes focus.
/// Windows only lets the process that received the last input switch the
/// foreground window. If the plain call is refused, send an empty key event
/// (it types nothing) so this process owns the last input, and try again;
/// as a last resort use `SwitchToThisWindow`.
/// Make this process the owner of the last input event by sending an empty
/// key press (it types nothing). Clicks on a bar that never takes focus may
/// not count, and without this Windows refuses to let NimbleBar bring a
/// window to the front or let a tray app open its menu in front.
pub fn claim_input() {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                ..Default::default()
            },
        },
    };
    unsafe {
        SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
    }
}

thread_local! {
    /// Another program's window was sent to the front since this was last
    /// asked.
    static SENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether [`force_foreground`] was used since the last time this was asked.
pub fn sent_to_front() -> bool {
    SENT.with(|s| s.take())
}

pub fn force_foreground(h: HWND) {
    SENT.with(|s| s.set(true));
    unsafe {
        if SetForegroundWindow(h).as_bool() {
            return;
        }
        claim_input();
        if SetForegroundWindow(h).as_bool() {
            return;
        }
        SwitchToThisWindow(h, true);
    }
}

#[cfg(test)]
mod panel_tests {
    use super::is_system_panel;

    #[test]
    fn start_and_search_are_windows_own() {
        let apps = r"C:\WINDOWS\SystemApps";
        assert!(is_system_panel(&format!(
            r"{apps}\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe"
        )));
        assert!(is_system_panel(&format!(r"{apps}\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\SearchHost.exe")));
        assert!(!is_system_panel(r"C:\Program Files\WindowsApps\Some.App_1.0_x64__abc\App.exe"));
    }
}
