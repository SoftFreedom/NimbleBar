//! Everything that talks to Windows. `run` is `nimblebar.exe`'s whole life.

pub mod airpods;
pub mod app;
pub mod audio;
pub mod autostart;
pub mod backup;
#[cfg(test)]
mod bar_tests;
pub mod battery;
pub mod bt;
pub mod camera;
pub mod clock_stack;
pub mod command;
pub mod drop;
pub mod flyout;
pub mod guard;
pub mod icon_folder;
pub mod icon_maker;
pub mod icons;
pub mod image;
pub mod jumps;
pub mod keyboard;
pub mod keys;
#[cfg(test)]
mod keys_tests;
pub mod live_icon;
pub(crate) mod locale;
pub mod media;
pub mod menu;
pub mod native;
pub mod native_pins;
pub mod net;
mod paint;
pub mod parts;
pub mod peek;
mod pictures;
#[cfg(test)]
mod preview_tests;
pub mod quiet;
pub mod radios;
pub mod rescue;
pub mod reset;
pub mod secondary;
pub mod sets;
pub mod settings;
pub mod setup;
mod shell_names;
mod shot;
pub mod space;
pub mod start;
pub mod surface;
pub mod sysmon;
pub mod taskband;
pub mod tasks;
mod thumb_bar;
pub mod tip;
pub mod tray;
mod uia;
pub mod update;
pub mod util;
pub mod values;
pub mod wifi;
mod wifi_panel;
mod windows_tray;
mod winhttp;
pub mod winkey;
pub mod wss;

use crate::config;
use crate::log::Logger;
use app::App;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use util::*;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static SHELLHOOK: AtomicU32 = AtomicU32::new(0);

static BUSY_LOGGED: AtomicU32 = AtomicU32::new(0);
static PRESS_LOGGED: AtomicU32 = AtomicU32::new(0);
static MOVE_LOGGED: AtomicU32 = AtomicU32::new(0);

/// Run `f` on the app if it isn't already borrowed further up the stack.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    let r = APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => Ok(g.as_mut().map(f)),
        Err(_) => Err(()),
    });
    match r {
        Ok(v) => v,
        Err(()) => {
            log_limited(&BUSY_LOGGED, 20, || "a message arrived while the app was busy and was skipped".into());
            None
        }
    }
}

const PBT_APMRESUMEAUTOMATIC: usize = 0x12;
// What Windows tells a registered bar (shellapi.h).
const ABN_STATECHANGE: usize = 0;
const ABN_POSCHANGED: usize = 1;
const ABN_FULLSCREENAPP: usize = 2;
const MENU_QUIT: usize = 1;

fn register_class(hinst: HINSTANCE, name: &str, proc_: WNDPROC, dblclks: bool) {
    let n = wide(name);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: if dblclks { CS_DBLCLKS } else { Default::default() },
        lpfnWndProc: proc_,
        hInstance: hinst,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        lpszClassName: PCWSTR(n.as_ptr()),
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) };
}

fn create(hinst: HINSTANCE, class: &str, ex: WINDOW_EX_STYLE) -> HWND {
    let c = wide(class);
    let t = wide("NimbleBar");
    unsafe {
        CreateWindowExW(ex, PCWSTR(c.as_ptr()), PCWSTR(t.as_ptr()), WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst), None)
            .unwrap_or_default()
    }
}

/// Which build this is and when it started, by the clock on the PC: for the
/// log, whose other lines count from here.
fn this_run() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "build {} ({}) on {:04}-{:02}-{:02} at {:02}:{:02}:{:02}",
        env!("NIMBLEBAR_COMMIT"),
        env!("CARGO_PKG_VERSION"),
        t.wYear,
        t.wMonth,
        t.wDay,
        t.wHour,
        t.wMinute,
        t.wSecond
    )
}

pub fn run() -> i32 {
    // `--after <pid>`: started by "Restart NimbleBar"; wait for the old
    // process to finish handing everything back first.
    let args: Vec<String> = std::env::args().collect();
    // `--shot`: ask the running NimbleBar for pictures of its windows, then exit.
    if args.get(1).is_some_and(|a| a == "--shot") {
        return shot::request(&args[2..]);
    }
    // `--pictures`: draw the bar and its panels from sample values, beside
    // the NimbleBar in use (pictures.rs), then exit.
    if args.get(1).is_some_and(|a| a == "--pictures") {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }.map(|m| m.into()).unwrap_or_default();
        return pictures::run(&args[2..], hinst);
    }
    // `--restore-taskbar`: quit NimbleBar if it's running and show the
    // Windows taskbar again, then exit (docs/TROUBLESHOOTING.md).
    if args.iter().any(|a| a == "--restore-taskbar") {
        return reset::restore_taskbar();
    }
    // `--pin-set <name>`: ask the running NimbleBar to put another pin set
    // on the bar, then exit.
    if args.get(1).is_some_and(|a| a == "--pin-set") {
        return sets::request(&args[2..]);
    }
    // `--keyboard`: give the running NimbleBar the keyboard, then exit. For
    // a shortcut with a key of its own.
    if args.get(1).is_some_and(|a| a == "--keyboard") {
        let class = wide("NimbleBar.Bar");
        let Ok(h) = (unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) }) else { return 2 };
        return unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            if PostMessageW(Some(h), WM_APP_KEYS, WPARAM(keys::To::Start.number()), LPARAM(0)).is_ok() {
                0
            } else {
                2
            }
        };
    }
    // `--jump-list pin|unpin <app id> <file>`: started by NimbleBar itself
    // (jumps.rs), then exit.
    if args.get(1).is_some_and(|a| a == "--jump-list") {
        return jumps::from_command_line(&args[2..]);
    }
    if args.get(1).is_some_and(|a| a == "--backup") {
        return backup::from_command_line(args.get(2));
    }
    // `--restart`: ask the running NimbleBar to restart itself (it starts the
    // exe at its own path, so a freshly built one), then exit.
    if args.get(1).is_some_and(|a| a == "--restart") {
        let class = wide("NimbleBar.Bar");
        return match unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) } {
            Ok(h) if unsafe { PostMessageW(Some(h), WM_APP_RESTART, WPARAM(0), LPARAM(0)) }.is_ok() => 0,
            _ => 2,
        };
    }
    if let Some(pid) =
        args.iter().position(|a| a == "--after").and_then(|i| args.get(i + 1)).and_then(|p| p.parse::<u32>().ok())
    {
        use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
        if let Ok(h) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
            unsafe { WaitForSingleObject(h, 10_000) };
        }
    }
    // Resetting from the command line needs a running NimbleBar out of the
    // way first: it would write its own copy of the settings back.
    let resets = args.iter().any(|a| a == "--reset-look");
    let imports = args.iter().position(|a| a == "--import").and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);
    if (resets || imports.is_some()) && !args.iter().any(|a| a == "--after") {
        reset::close_running(5000);
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let m = wide("Local\\NimbleBar.SingleInstance");
        let _mutex = CreateMutexW(None, true, PCWSTR(m.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return 0;
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let mut startup_notes = Vec::new();
    for dir in [settings_dir(), data_dir()] {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            startup_notes.push(format!("couldn't make {}: {e}", dir.display()));
        }
    }
    locale::speak("");
    // `--reset-look`: appearance back to defaults, the old files backed up,
    // then start as usual. From the settings window's Reset button it comes
    // with `--after`, once the old process has gone, and says nothing.
    if resets {
        if args.iter().any(|a| a == "--after") {
            match reset::reset_look() {
                Ok(b) => startup_notes.push(format!(
                    "appearance reset from settings; backups: {}",
                    if b.is_empty() { "none".into() } else { b.join(", ") }
                )),
                Err(e) => startup_notes.push(format!("appearance reset from settings failed: {e}")),
            }
        } else {
            reset::reset_look_from_command_line(&mut startup_notes);
        }
    }
    // `--import <file>`: put a backup's settings in place, before anything
    // reads them. If that fails, all is as it was, and it's said once the
    // bar is up.
    let mut import_failed = None;
    if let Some(file) = imports {
        match backup::import(&file) {
            Ok(kept) => startup_notes.push(format!(
                "imported {}; what was there: {}",
                file.display(),
                kept.as_deref().unwrap_or("nothing")
            )),
            Err(e) => import_failed = Some(e),
        }
    }
    // Work from the user's own folder, not wherever this was started:
    // everything the bar starts inherits its current directory and keeps
    // that folder open for as long as it runs, so the folder NimbleBar is
    // in couldn't be renamed, moved or deleted while any such app was up.
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let _ = std::env::set_current_dir(home);
    }
    // No settings file yet: a first run. Settings opens on Features, to turn
    // on what they use; everything optional starts off.
    let first_run = !settings_dir().join("nimblebar.ini").exists();
    let cfg = match crate::files::read_text(settings_dir().join("nimblebar.ini")) {
        crate::files::Text::Read(t) => config::load(&t, &settings_dir()),
        // A first run: nothing that needs the keyboard hook before it's
        // chosen. The bar stays on screen if Windows' own does, until the
        // welcome's question is answered. Its app buttons are small if
        // Windows' are always small.
        crate::files::Text::Missing => {
            let mut c = config::Config { stay_on_screen: !space::windows_autohides(), ..config::Config::first_run() };
            if app::windows_small_buttons() {
                config::small_apps(&mut c.sliders);
            }
            c
        }
        // There, and not readable (in use, or not saved as UTF-8): run on
        // the defaults and leave the file alone. Nothing writes over it
        // while it can't be read.
        crate::files::Text::Unreadable(why) => {
            startup_notes.push(format!(
                "nimblebar.ini couldn't be read ({why}); running with the defaults, and the file is left as it is"
            ));
            config::Config::default()
        }
    };
    if !cfg.language.is_empty() {
        locale::speak(&cfg.language);
    }
    let log = Logger::open(data_dir().join("nimblebar.log"), cfg.trace, this_run());
    // A panic aborts the process (release profile), and the log thread's
    // queue goes with it, so the panic is written straight to the file.
    let crash_log = data_dir().join("nimblebar.log");
    let _ = FAULT_LOG.set(crash_log.clone());
    // A fault (a bad pointer, a stack overflow) isn't a panic and never
    // reaches the hook; note the first few, with where they happened.
    unsafe {
        windows::Win32::System::Diagnostics::Debug::AddVectoredExceptionHandler(1, Some(on_fault));
    }
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&crash_log) {
            let _ = writeln!(f, "[crash] {} on the {thread} thread: {info}", env!("NIMBLEBAR_COMMIT"));
        }
    }));
    let _ = LOG.set(log.clone());
    for n in startup_notes {
        log.info(n);
    }

    let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }.map(|m| m.into()).unwrap_or_default();
    register_class(hinst, "NimbleBar.Bar", Some(bar_proc), true);
    register_class(hinst, "NimbleBar.Trigger", Some(trigger_proc), false);
    register_class(hinst, secondary::BAR_CLASS, Some(sec_bar_proc), false);
    register_class(hinst, secondary::TRIGGER_CLASS, Some(sec_trigger_proc), false);
    register_class(hinst, flyout::CLASS, Some(flyout_proc), true);
    register_class(hinst, tip::CLASS, Some(tip_proc), false);
    settings::register(hinst);
    start::register(hinst);
    if !surface::load_mdi_font() {
        log.info("couldn't load the built-in Material Design Icons font; HA buttons fall back to Fluent glyphs");
    }

    // The bar is an ordinary opaque window: a layered window lets the mouse
    // through any pixel whose alpha is 0, which is how clicks were lost.
    let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
    let bar = create(hinst, "NimbleBar.Bar", ex);
    let trigger = create(hinst, "NimbleBar.Trigger", ex | WS_EX_LAYERED);
    if bar.is_invalid() || trigger.is_invalid() {
        log.error("couldn't create the bar windows");
        return 1;
    }
    unsafe {
        // Invisible, but still hit-tested: alpha 1, not 0.
        let _ = SetLayeredWindowAttributes(trigger, Default::default(), 1, LWA_ALPHA);
    }
    BAR_HWND.store(hval(bar), Ordering::Release);
    TASKBAR_CREATED.store(native::taskbar_created_msg(), Ordering::Relaxed);
    let sh = wide("SHELLHOOK");
    SHELLHOOK.store(unsafe { RegisterWindowMessageW(PCWSTR(sh.as_ptr())) }, Ordering::Relaxed);

    let app = App::new(cfg, log, hinst, bar, trigger);
    APP.with(|a| *a.borrow_mut() = Some(app));
    with_app(|a| a.start());
    update::finish();
    if let Some(why) = import_failed {
        backup::say_failed(why);
    }
    if first_run {
        with_app(|a| a.log.info("first run: opening settings on Your bar"));
        open_settings();
        settings::show_page("features", None, None);
    }
    // After Quick start: say once where the rest is, then never again.
    if with_app(|a| a.cfg.features_hint) == Some(true) {
        let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(|| {
            let path = settings_dir().join("nimblebar.ini");
            // (An unreadable file is left as it is, and the hint shows again.)
            if let Ok(old) = crate::files::text_to_edit(&path) {
                let _ = crate::files::write_atomic(&path, config::with_edit(&old, |e| e.features_hint = false));
            }
            let text = wide(t!("NimbleBar is running with the basics.\n\nThere's more when you want it: smart home buttons, a volume slider on the bar, its own Start menu and more. Right-click an empty part of the bar, choose NimbleBar settings: Your bar shows every part the bar can have."));
            let caption = wide("NimbleBar");
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(caption.as_ptr()), windows::Win32::UI::WindowsAndMessaging::MB_OK | windows::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION);
            }
        });
    }

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            // Tab, Enter and Escape in the settings window.
            if let Some(s) = settings::hwnd_if_open() {
                if settings::pre_dialog(&msg) || IsDialogMessageW(s, &msg).as_bool() {
                    continue;
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    with_app(|a| a.shutdown());
    APP.with(|a| a.borrow_mut().take());
    0
}

const MENU_TASKMGR: usize = 2;
const MENU_SETTINGS: usize = 5;
const MENU_RESTART: usize = 7;
const MENU_ADD_DIVIDER: usize = 8;
const MENU_ADD_SPACER: usize = 9;
const MENU_REMOVE_SEP: usize = 10;
const MENU_UPDATE: usize = 11;
/// The bar menu's pin sets start at this id.
const MENU_PIN_SET: usize = 1000;

/// Colours, DPI and the bar's edge, for NimbleBar's own menus.
fn menu_style() -> (crate::theme::Rgb, crate::theme::Rgb, u32, crate::edge::Edge) {
    with_app(|a| (a.look.fg, a.fill, a.dpi, a.edge())).unwrap_or((
        crate::theme::Rgb::hex(0xFFFFFF),
        crate::theme::Rgb::hex(0x0F0F10),
        96,
        Default::default(),
    ))
}

fn popup(owner: HWND, entries: &[menu::Entry]) -> usize {
    popup_then(owner, entries, |_| {})
}

/// [`popup`], running `then` on the choice while the bar is still held up.
fn popup_then(owner: HWND, entries: &[menu::Entry], then: impl FnOnce(usize)) -> usize {
    let (fg, bg, dpi, edge) = menu_style();
    with_app(|a| {
        a.tip_hide();
        a.hold(true)
    });
    let at = with_app(|a| a.keys.menu_at.filter(|_| a.keys.on)).flatten();
    let cmd = menu::popup(owner, entries, fg, bg, dpi, edge, at);
    then(cmd);
    with_app(|a| a.hold(false));
    cmd
}

/// Right-click on a tray icon opens that app's own menu, as on the native
/// taskbar. Shift+right-click opens NimbleBar's menu for the icon instead:
/// hide it in the overflow, or show it on the taskbar.
fn tray_right_click(owner: HWND, area: tray::Area, i: usize) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
    if !shift {
        tray::click(area, i, tray::Click::Right);
        return;
    }
    tray_own_menu(owner, area, i);
}

/// NimbleBar's own menu for a tray icon.
fn tray_own_menu(owner: HWND, area: tray::Area, i: usize) {
    const MOVE: usize = 1;
    const ICON: usize = 2;
    const ICON_ALL: usize = 3;
    const OWN: usize = 4;
    let text = if area == tray::Area::Bar { t!("Hide in overflow") } else { t!("Show on taskbar") };
    const LIVE: usize = 100;
    // By key from here on: icons come and go while the menu is open.
    let key = tray::key(area, i);
    let target = tray::target(area, i);
    let lives: Vec<String> =
        with_app(|a| a.cfg.live_icons.iter().map(|l| l.name.clone()).collect()).unwrap_or_default();
    let mut e = vec![menu::Entry::Item(MOVE, text.into())];
    if let Some(t) = &target {
        e.push(menu::Entry::Separator);
        if t.which.is_some() && t.copies > 1 {
            // Several copies of one app: this one, named by its window.
            let this = t
                .label
                .as_deref()
                .map(|l| tf!("Change this one's icon ({label})...", label = short(l)))
                .unwrap_or_else(|| t!("Change this one's icon...").into());
            e.push(menu::Entry::Item(ICON, this));
            e.push(menu::Entry::Item(ICON_ALL, tf!("Change the icon for every {name}...", name = short(&t.name))));
        } else {
            e.push(menu::Entry::Item(ICON_ALL, t!("Change icon...").into()));
        }
        // Live icons, for this copy when it can be told apart.
        for (n, l) in lives.iter().enumerate() {
            e.push(menu::Entry::Item(LIVE + n, tf!("Live: {name}", name = l)));
        }
        if t.custom.is_some() || t.own.is_some() {
            e.push(menu::Entry::Item(OWN, t!("Use the app's own icon").into()));
        }
    }
    match popup(owner, &e) {
        MOVE => {
            if let Some(key) = key {
                with_app(|a| a.tray_move(area, &key));
            }
        }
        c @ (ICON | ICON_ALL) => {
            let Some(t) = target else { return };
            // Opened just for this, the window closes when the icon is
            // done; already open, it goes back to where it was.
            let fresh = settings::hwnd_if_open().is_none();
            open_settings();
            settings::open_icon_maker(t, fresh, Some(c == ICON));
        }
        n if n >= LIVE => {
            if let (Some(t), Some(l)) = (target, lives.get(n - LIVE)) {
                let one = t.which.clone().filter(|_| t.copies > 1);
                tray::set_icon(&t.key, one.as_deref(), Some(format!("live:{l}")));
            }
        }
        OWN => {
            if let Some(t) = target {
                match (&t.own, &t.which) {
                    (Some(_), Some(w)) => tray::set_icon(&t.key, Some(w), None),
                    _ => tray::clear_icons(&t.key),
                }
            }
        }
        _ => {}
    }
}

/// A window title or app name, short enough for a menu.
fn short(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() <= 40 {
        s.to_string()
    } else {
        s.chars().take(39).collect::<String>() + "\u{2026}"
    }
}

/// Right-click on a device in the output switcher: hide it, or send a
/// Bluetooth one to the phone (when `send_to_phone` is set up).
fn output_menu(owner: HWND, t: app::OutTarget) {
    const HIDE: usize = 1;
    const PHONE: usize = 2;
    let Some((phone, name)) = with_app(|a| (a.cfg.send_to_phone.is_some() && a.out_bt(t).is_some(), a.out_device(t)))
    else {
        return;
    };
    // `t` is a place in a list that can change while the menu is open:
    // nothing is done to a device that has moved into it.
    let same = |a: &App| name.is_some() && a.out_device(t) == name;
    let mut e = Vec::new();
    if phone {
        e.push(menu::Entry::Item(PHONE, t!("Send to phone").into()));
    }
    e.push(menu::Entry::Item(HIDE, t!("Hide from the switcher").into()));
    match popup(owner, &e) {
        HIDE => {
            with_app(|a| {
                if same(a) {
                    a.hide_output(t)
                }
            });
        }
        PHONE => {
            with_app(|a| {
                if same(a) {
                    a.send_to_phone(t)
                }
            });
        }
        _ => {}
    }
}

/// Right-click in the volume panel's list: hide the app there, or bring a
/// hidden one back.
fn volume_menu(owner: HWND, app: Option<flyout::VolApp>, hidden: Vec<flyout::VolApp>) {
    const HIDE: usize = 1;
    const FIRST: usize = 10;
    let mut e = Vec::new();
    if let Some((_, name)) = &app {
        e.push(menu::Entry::Item(HIDE, tf!("Hide {name}", name = short(name))));
    }
    if !hidden.is_empty() {
        if app.is_some() {
            e.push(menu::Entry::Separator);
        }
        e.push(menu::Entry::Heading(t!("Hidden here").into()));
        e.extend(
            hidden
                .iter()
                .enumerate()
                .map(|(n, (_, name))| menu::Entry::Item(FIRST + n, tf!("Show {name}", name = short(name)))),
        );
    }
    with_app(|a| a.flyout_menu(true));
    let pick = popup(owner, &e);
    let change = if pick == HIDE {
        app.map(|a| (a.0, true))
    } else {
        pick.checked_sub(FIRST).and_then(|n| hidden.into_iter().nth(n)).map(|a| (a.0, false))
    };
    with_app(|a| {
        if let Some((exe, hide)) = change {
            a.vol_hide(exe, hide);
        }
        a.flyout_menu(false);
    });
}

/// Right-click on a saved network in the Wi-Fi panel.
fn wifi_menu(owner: HWND, row: crate::wifi::Row) {
    const FORGET: usize = 1;
    let Some(Some(profile)) = with_app(|a| a.wifi_state.saved(row).map(str::to_string)) else { return };
    with_app(|a| a.flyout_menu(true));
    // The row can be another network's by the time it's chosen, so what is
    // forgotten goes by its name.
    if popup(owner, &[menu::Entry::Item(FORGET, tf!("Forget {profile}", profile = profile))]) == FORGET {
        with_app(|a| a.wifi_forget(profile));
    }
    with_app(|a| a.flyout_menu(false));
}

/// Right-click on an app button (or on its row in the "more" panel): read
/// its jump list, then open the menu. The list comes from the shell worker,
/// so the UI thread never waits for the disk; if it's slow, the menu opens
/// without it.
fn ask_app_menu(owner: HWND, i: usize, panel: bool) {
    with_app(|a| {
        let Some(key) = a.tasks.slot_key(i) else { return };
        a.tip_hide();
        let before = a.menu_wait.take().is_some_and(|w| w.panel);
        if panel || before {
            // One that was still waiting never opens.
            a.flyout_menu(panel);
        }
        a.menu_asks = a.menu_asks.wrapping_add(1);
        a.menu_wait = Some(app::MenuWait { ask: a.menu_asks, key, owner: hval(owner), panel });
        a.tasks.ask_jumps(i, a.menu_asks);
        unsafe { SetTimer(Some(a.bar), app::TIMER_MENU, app::MENU_WAIT_MS, None) };
    });
}

/// The menu that was waiting, with the list `ask` was for (None: whichever).
fn open_app_menu(ask: Option<u32>, jumps: jumps::List) {
    let wait = with_app(|a| {
        if ask.is_some_and(|n| a.menu_wait.as_ref().is_none_or(|w| w.ask != n)) {
            // Too late: the menu opened without it, or another was asked for.
            return None;
        }
        unsafe {
            let _ = KillTimer(Some(a.bar), app::TIMER_MENU);
        }
        a.menu_wait.take().map(|w| (a.tasks.index_of(&w.key), w))
    });
    let Some(Some((i, w))) = wait else { return };
    if let Some(i) = i {
        app_menu(hwnd(w.owner), i, jumps);
    }
    if w.panel {
        with_app(|a| a.flyout_menu(false));
    }
}

/// An app's menu: its jump list, then what the bar can do with it.
fn app_menu(bar: HWND, i: usize, jumps: jumps::List) {
    /// The jump list's rows start at this id.
    const JUMP: usize = 100;
    const NEW: usize = 1;
    const PIN: usize = 2;
    const UNPIN: usize = 3;
    const CLOSE: usize = 4;
    const END: usize = 5;
    const DIM: usize = 6;
    const ICON: usize = 7;
    const EVERY: usize = 8;
    let Some((Some(info), Some(key), sets)) =
        with_app(|a| (a.tasks.menu_info(i), a.tasks.slot_key(i), a.pin_sets.len()))
    else {
        return;
    };
    let mut e = Vec::new();
    let mut rows = Vec::new();
    for s in jumps.sections {
        e.push(menu::Entry::Heading(s.name));
        for item in s.items {
            let (id, name) = (JUMP + rows.len(), item.title.clone());
            let more = jumps.id.is_some() && item.can_change() && (jumps.can_pin || !item.pinned);
            e.push(if more { menu::Entry::More(id, name) } else { menu::Entry::Item(id, name) });
            rows.push(item);
        }
    }
    if !rows.is_empty() {
        e.push(menu::Entry::Separator);
    }
    if info.can_new {
        e.push(menu::Entry::Item(NEW, if info.windows > 0 { t!("New window").into() } else { t!("Open").into() }));
    }
    if info.pinned {
        e.push(menu::Entry::Item(UNPIN, t!("Unpin from taskbar").into()));
    } else if info.can_launch {
        e.push(menu::Entry::Item(PIN, t!("Pin to taskbar").into()));
    }
    // With more than one pin set: this one's pin on all of them.
    if sets > 1 && (info.pinned || info.can_launch) {
        e.push(menu::Entry::Item(EVERY, t!("Pin on every pin set").into()));
    }
    e.push(menu::Entry::Item(ICON, t!("Change icon...").into()));
    e.push(menu::Entry::Item(DIM, t!("Icon brightness...").into()));
    if info.windows > 0 {
        e.push(menu::Entry::Separator);
        e.push(menu::Entry::Item(
            CLOSE,
            if info.windows > 1 {
                tf!("Close all {windows} windows", windows = info.windows)
            } else {
                t!("Close window").into()
            },
        ));
        e.push(menu::Entry::Item(END, t!("End task").into()));
    }
    if e.is_empty() {
        return;
    }
    let pick = popup(bar, &e);
    if let (Some(n), Some(id)) = (menu::asked_more(), jumps.id) {
        return jump_menu(bar, id, rows.swap_remove(n - JUMP), jumps.can_pin);
    }
    // Apps open and close while the menu is up and the buttons move along:
    // find this one again, and do nothing if it's gone.
    let Some(i) = with_app(|a| a.tasks.index_of(&key)).flatten() else { return };
    match pick {
        NEW => {
            with_app(|a| a.tasks.launch_new(i));
        }
        PIN => {
            with_app(|a| a.pin(i, true));
            settings::pin_sets_changed();
        }
        UNPIN => {
            with_app(|a| a.pin(i, false));
            settings::pin_sets_changed();
        }
        EVERY => {
            with_app(|a| a.pin_everywhere(i));
            settings::pin_sets_changed();
        }
        CLOSE => {
            with_app(|a| a.tasks.close_all(i));
        }
        DIM => app_dim_menu(bar, i),
        ICON => app_icon_menu(bar, i),
        n if n >= JUMP && n - JUMP < rows.len() => {
            with_app(|a| a.tasks.open_jump(i, rows.swap_remove(n - JUMP)));
        }
        END => {
            with_app(|a| {
                let r = a.tasks.end_task(i);
                a.log.info(format!("End task on button {}: {r}", i + 1));
            });
        }
        _ => {}
    }
}

/// A file's own menu in a jump list, the list of the app `id`: pin it there,
/// or take it off.
fn jump_menu(bar: HWND, id: String, item: jumps::Item, can_pin: bool) {
    use jumps::Change;
    const PIN: usize = 1;
    const REMOVE: usize = 2;
    let mut e = vec![menu::Entry::Heading(item.title.clone())];
    if can_pin {
        e.push(menu::Entry::Item(
            PIN,
            if item.pinned { t!("Unpin from this list") } else { t!("Pin to this list") }.into(),
        ));
    }
    // Windows' way to remove one takes a pinned one away too.
    if !item.pinned {
        e.push(menu::Entry::Item(REMOVE, t!("Remove from this list").into()));
    }
    let change = match popup(bar, &e) {
        PIN if item.pinned => Change::Unpin,
        PIN => Change::Pin,
        REMOVE => Change::Remove,
        _ => return,
    };
    with_app(|a| a.tasks.change_jump(id, item, change));
}

/// "Change icon..." on an app button: an icon made here, an image, a
/// live icon from `[live_icons]`, or its tray icon in the corner.
fn app_icon_menu(bar: HWND, i: usize) {
    use crate::config::AppIcon;
    const MAKE: usize = 1;
    const IMAGE: usize = 2;
    const TRAY: usize = 3;
    const OWN: usize = 4;
    const LIVE: usize = 100;
    let Some((cur, lives, has_tray, id, name)) = with_app(|a| {
        let name = a
            .tasks
            .exes(i)
            .first()
            .map(|e| e.rsplit('\\').next().unwrap_or(e).trim_end_matches(".exe").to_string())
            .unwrap_or_default();
        (
            a.app_icon(i),
            a.cfg.live_icons.iter().map(|l| l.name.clone()).collect::<Vec<_>>(),
            tray::icon_for_exes(&a.tasks.exes(i)).is_some(),
            a.tasks.look_key(i),
            name,
        )
    }) else {
        return;
    };
    let Some(id) = id else { return };
    let tick = |on: bool, s: String| if on { format!("{s}  \u{2713}") } else { s };
    let mut e = vec![
        menu::Entry::Item(MAKE, t!("Make an icon...").into()),
        menu::Entry::Item(IMAGE, t!("Choose a picture...").into()),
    ];
    if !lives.is_empty() {
        e.push(menu::Entry::Separator);
        for (n, l) in lives.iter().enumerate() {
            let label = tf!(
                "Live: {name}",
                name = l
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().collect::<String>() + &l[c.len_utf8()..])
                    .unwrap_or_default()
            );
            e.push(menu::Entry::Item(LIVE + n, tick(cur == Some(AppIcon::Live(l.clone())), label)));
        }
    }
    if has_tray || cur == Some(AppIcon::Tray) {
        e.push(menu::Entry::Separator);
        e.push(menu::Entry::Item(TRAY, tick(cur == Some(AppIcon::Tray), t!("Its tray icon in the corner").into())));
    }
    if cur.is_some() {
        e.push(menu::Entry::Separator);
        e.push(menu::Entry::Item(OWN, t!("Use the app's own icon").into()));
    }
    match popup(bar, &e) {
        MAKE => {
            let current = match &cur {
                Some(AppIcon::Image(p)) => Some(p.clone()),
                _ => None,
            };
            let fresh = settings::hwnd_if_open().is_none();
            open_settings();
            settings::open_app_icon_maker(&id, &name, current, fresh);
        }
        IMAGE => {
            let current = match &cur {
                Some(AppIcon::Image(p)) => Some(p.clone()),
                _ => None,
            };
            let fresh = settings::hwnd_if_open().is_none();
            open_settings();
            settings::open_app_icon_maker(&id, &name, current, fresh);
            settings::show_chooser();
        }
        TRAY => {
            let on = cur == Some(AppIcon::Tray);
            with_app(|a| a.set_app_icon_id(&id, (!on).then_some(AppIcon::Tray)));
        }
        OWN => {
            with_app(|a| a.use_own_icon(&id));
        }
        n if n >= LIVE => {
            if let Some(l) = lives.get(n - LIVE) {
                with_app(|a| a.set_app_icon_id(&id, Some(AppIcon::Live(l.clone()))));
            }
        }
        _ => {}
    }
}

/// "Icon brightness..." on an app button: this app's own dimming, over the
/// setting for all app icons (General page).
fn app_dim_menu(bar: HWND, i: usize) {
    use crate::tray_layout::NEVER_DIM;
    const CHOICES: [u8; 7] = [0, NEVER_DIM, 10, 20, 30, 40, 50];
    let Some((cur, Some(id))) = with_app(|a| (a.app_dim_own(i), a.tasks.look_key(i))) else { return };
    let e: Vec<menu::Entry> = CHOICES
        .iter()
        .enumerate()
        .map(|(n, d)| {
            let label = match *d {
                0 => t!("Same as all app icons").to_string(),
                NEVER_DIM => t!("Never dimmed").to_string(),
                d => tf!("Dim {d}%", d = d),
            };
            menu::Entry::Item(n + 1, if cur == *d { format!("{label}  \u{2713}") } else { label })
        })
        .collect();
    let pick = popup(bar, &e);
    if let Some(d) = pick.checked_sub(1).and_then(|n| CHOICES.get(n)) {
        let d = *d;
        with_app(|a| a.set_app_dim(&id, d));
    }
}

static FAULT_LOG: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
static FAULTS: AtomicU32 = AtomicU32::new(0);

/// Vectored exception handler: write a line for each of the first few
/// faults that end a process (access violation, stack overflow, illegal
/// instruction, in-page error, integer divide by zero), with the module and
/// offset, then let the exception carry on as it would have.
unsafe extern "system" fn on_fault(info: *mut windows::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS) -> i32 {
    use std::io::Write;
    use windows::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };
    const CONTINUE_SEARCH: i32 = 0;
    let Some(rec) = (unsafe { info.as_ref() }).and_then(|i| unsafe { i.ExceptionRecord.as_ref() }) else {
        return CONTINUE_SEARCH;
    };
    let code = rec.ExceptionCode.0 as u32;
    if !matches!(code, 0xC000_0005 | 0xC000_00FD | 0xC000_001D | 0xC000_0006 | 0xC000_0094)
        || FAULTS.fetch_add(1, Ordering::Relaxed) >= 3
    {
        return CONTINUE_SEARCH;
    }
    let addr = rec.ExceptionAddress as usize;
    let mut module = String::from("?");
    let mut offset = addr;
    unsafe {
        let mut hm = windows::Win32::Foundation::HMODULE::default();
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        if GetModuleHandleExW(flags, PCWSTR(addr as *const u16), &mut hm).is_ok() {
            let mut buf = [0u16; 260];
            let n = GetModuleFileNameW(Some(hm), &mut buf) as usize;
            let path = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
            module = path.rsplit('\\').next().unwrap_or(&path).to_string();
            offset = addr.wrapping_sub(hm.0 as usize);
        }
    }
    // For an access violation: read (0) or write (1), and the address.
    let what = if code == 0xC000_0005 && rec.NumberParameters >= 2 {
        format!(
            " ({} {:#x})",
            if rec.ExceptionInformation[0] == 1 { "writing" } else { "reading" },
            rec.ExceptionInformation[1]
        )
    } else {
        String::new()
    };
    let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
    if let Some(path) = FAULT_LOG.get() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(
                f,
                "[fault] {} exception {code:#x}{what} at {module}+{offset:#x} on the {thread} thread",
                env!("NIMBLEBAR_COMMIT")
            );
        }
    }
    CONTINUE_SEARCH
}

/// Start a new NimbleBar that waits for this one to exit, then exit.
fn restart(bar: HWND) {
    restart_with(bar, 0);
}

/// Restart; `reset_look` has the new process put the appearance back to its
/// defaults first, once this one has gone.
/// `how`, the message's first number: 1 resets the look on the way, 2
/// imports the backup chosen in settings.
fn restart_with(bar: HWND, how: usize) {
    let reset_look = how == 1;
    let started = std::env::current_exe().and_then(|exe| {
        let mut c = std::process::Command::new(exe);
        c.arg("--after").arg(std::process::id().to_string());
        if reset_look {
            c.arg("--reset-look");
        }
        if let Some(file) = (how == 2).then(backup::take_next).flatten() {
            c.arg("--import").arg(file);
        }
        c.spawn()
    });
    // Nothing would take over: stay, rather than leave no bar at all.
    if let Err(e) = started {
        with_app(|a| a.log.error(format!("couldn't restart: {e}")));
        settings::restart_failed(&e.to_string(), how == 0);
        return;
    }
    unsafe {
        let _ = DestroyWindow(bar);
    }
}

/// Open the settings window (or bring it forward).
pub fn open_settings() {
    open_settings_with(false);
}

/// Open the settings window where updates are, for the bar's button and
/// menu. The button has done its work then, until the next check.
pub fn open_updates() {
    update::seen();
    with_app(|a| {
        a.relayout();
        a.repaint();
    });
    open_settings();
    settings::show_page("advanced", None, None);
}

/// Open the settings window off-screen and without focus, for `--shot`.
pub fn open_settings_quiet() {
    open_settings_with(true);
}

fn open_settings_with(quiet: bool) {
    let Some((theme, fill, dpi)) = with_app(|a| (a.theme, a.fill, a.dpi)) else { return };
    let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }.map(|m| m.into()).unwrap_or_default();
    settings::open(hinst, theme, fill, dpi, quiet);
    if !quiet {
        // Now, not when the event arrives, so the bar doesn't blink.
        let fg = hval(unsafe { GetForegroundWindow() });
        with_app(|a| a.foreground_changed(fg));
    }
}

/// The bar's right-click menu, like the native taskbar's plus NimbleBar's own.
/// The bar menu's own commands (`[commands]`) start at this id.
const MENU_USER: usize = 100;

/// A spacer or divider among the app buttons, right-clicked: remove it, or
/// add another.
fn sep_menu(bar: HWND, j: usize) {
    use menu::Entry::{Item, Separator};
    let Some((key, divider)) = with_app(|a| a.seps.get(j).cloned()).flatten() else { return };
    let entries = vec![
        Item(MENU_REMOVE_SEP, if divider { t!("Remove divider") } else { t!("Remove spacer") }.into()),
        Separator,
        Item(MENU_ADD_DIVIDER, t!("Add bar divider").into()),
        Item(MENU_ADD_SPACER, t!("Add bar spacer").into()),
    ];
    match popup_then(bar, &entries, |_| {}) {
        MENU_REMOVE_SEP => {
            with_app(|a| {
                a.tasks.remove_sep(&key);
                a.relayout();
            });
        }
        n @ (MENU_ADD_DIVIDER | MENU_ADD_SPACER) => add_sep(n == MENU_ADD_DIVIDER),
        _ => {}
    }
}

/// A new spacer or divider after the last app button.
fn add_sep(divider: bool) {
    with_app(|a| {
        a.tasks.add_sep(divider);
        a.log.info(format!("added a bar {}", if divider { "divider" } else { "spacer" }));
        a.relayout();
    });
}

/// Put pin set `name` on the bar: its file is read on a worker, and
/// the bar changes when it arrives. Nothing to do for the one that's on.
pub fn switch_pin_set(name: &str) {
    if with_app(|a| a.pin_set.eq_ignore_ascii_case(name)).unwrap_or(true) {
        return;
    }
    let then = |l| {
        with_app(move |a| a.pin_set_loaded(l));
        // Its list of pins is the bar's.
        settings::pin_sets_changed();
    };
    with_app(|a| sets::load(&a.tasks, name.to_string(), then));
}

fn show_menu(bar: HWND) {
    use menu::Entry::{Item, Separator};
    let commands = with_app(|a| a.cfg.commands.clone()).unwrap_or_default();
    let mut entries: Vec<menu::Entry> = Vec::new();
    if let update::Stage::Found(r) = update::stage() {
        entries.extend([Item(MENU_UPDATE, tf!("NimbleBar {version} is out...", version = r.version)), Separator]);
    }
    entries.extend(
        commands.iter().enumerate().take(MENU_PIN_SET - MENU_USER).map(|(i, m)| Item(MENU_USER + i, m.name.clone())),
    );
    if !commands.is_empty() {
        entries.push(Separator);
    }
    // Pin sets, once there's more than one: the one on the bar is
    // ticked, and a click puts another on.
    let (sets, on) = with_app(|a| (a.pin_sets.clone(), a.pin_set.clone())).unwrap_or_default();
    if sets.len() > 1 {
        for (i, n) in sets.iter().enumerate() {
            entries.push(Item(
                MENU_PIN_SET + i,
                if *n == on { tf!("Pin set: {n}  \u{2713}", n = n) } else { tf!("Pin set: {n}", n = n) },
            ));
        }
        entries.push(Separator);
    }
    entries.extend([
        Item(MENU_ADD_DIVIDER, t!("Add bar divider").into()),
        Item(MENU_ADD_SPACER, t!("Add bar spacer").into()),
        Separator,
        Item(MENU_TASKMGR, t!("Task Manager").into()),
        Separator,
        Item(MENU_SETTINGS, t!("NimbleBar settings").into()),
        Item(MENU_RESTART, t!("Restart NimbleBar").into()),
        Item(MENU_QUIT, t!("Quit NimbleBar").into()),
    ]);
    let cmd = popup_then(
        bar,
        &entries,
        // The bar stays up for the settings window; opened after the menu
        // let go, the bar would hide and come straight back.
        |cmd| match cmd {
            MENU_SETTINGS => open_settings(),
            MENU_UPDATE => open_updates(),
            _ => {}
        },
    );
    match cmd {
        MENU_TASKMGR => {
            with_app(|a| a.tasks.run("taskmgr.exe", ""));
        }
        n if (MENU_USER..MENU_USER + commands.len()).contains(&n) => {
            use crate::menu_items::Run;
            let m = &commands[n - MENU_USER];
            match &m.run {
                Run::Open(what, options) => {
                    with_app(|a| a.tasks.run(what, options));
                }
                Run::Command(line) => command::spawn(format!("command {}", m.name), line.clone(), 60_000, Vec::new()),
            }
        }
        n @ (MENU_ADD_DIVIDER | MENU_ADD_SPACER) => add_sep(n == MENU_ADD_DIVIDER),
        n if (MENU_PIN_SET..MENU_PIN_SET + sets.len()).contains(&n) => switch_pin_set(&sets[n - MENU_PIN_SET]),
        MENU_RESTART => restart(bar),
        MENU_QUIT => unsafe {
            let _ = DestroyWindow(bar);
        },
        _ => {}
    }
}

/// The menu a right-click on the bar asked for.
fn open_menu(h: HWND, m: app::MenuRequest) {
    match m {
        app::MenuRequest::Bar => show_menu(h),
        app::MenuRequest::Tray(area, i) => tray_right_click(h, area, i),
        app::MenuRequest::App(i) => ask_app_menu(h, i, false),
        app::MenuRequest::Sep(j) => sep_menu(h, j),
        app::MenuRequest::Output(t) => output_menu(h, t),
        app::MenuRequest::None => {}
    }
}

/// The menu of what is at `(x, y)` in the open panel, if it has one.
fn panel_menu(h: HWND, x: i32, y: i32, keys: bool) {
    if let Some(Some(t)) = with_app(|a| a.flyout_output_at(x, y)) {
        output_menu(h, t);
    } else if let Some(Some((app, hidden))) = with_app(|a| a.vol_menu_at(x, y)) {
        volume_menu(h, app, hidden);
    } else if let Some(Some((area, i))) = with_app(|a| a.flyout_right_up(x, y)) {
        if keys {
            tray_own_menu(h, area, i)
        } else {
            tray_right_click(h, area, i)
        }
    } else if let Some(Some(i)) = with_app(|a| a.flyout_app_at(x, y)) {
        ask_app_menu(h, i, true);
    } else if let Some(Some(row)) = with_app(|a| a.flyout_wifi_at(y)) {
        wifi_menu(h, row);
    }
}

unsafe extern "system" fn bar_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = lp_point(lp);
    match msg {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            log_limited(&PRESS_LOGGED, 50, || {
                format!("Windows delivered button message {msg:#x} to the bar at {x},{y}")
            });
        }
        WM_MOUSEMOVE => {
            log_limited(&MOVE_LOGGED, 3, || format!("Windows delivered a mouse move to the bar at {x},{y}"))
        }
        _ => {}
    }
    match msg {
        WM_GETOBJECT => {
            if let Some(r) = uia::object(uia::Win::Bar, h, wp, lp) {
                return r;
            }
        }
        WM_MEASUREITEM if menu::measure(lp) => return LRESULT(1),
        WM_DRAWITEM if menu::draw(lp) => return LRESULT(1),
        WM_MENURBUTTONUP => {
            menu::right_click(wp);
            return LRESULT(0);
        }
        WM_MENUCHAR => {
            if let Some(r) = menu::letter(wp, lp) {
                return r;
            }
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            unsafe {
                let dc = windows::Win32::Graphics::Gdi::BeginPaint(h, &mut ps);
                with_app(|a| a.paint_bar(dc));
                let _ = windows::Win32::Graphics::Gdi::EndPaint(h, &ps);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            // The left button, as MK_LBUTTON in the message says it.
            with_app(|a| a.mouse_move(x, y, wp.0 & 1 != 0));
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.mouse_leave());
        }
        WM_LBUTTONDOWN => {
            with_app(|a| a.button_down(x, y));
        }
        WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            with_app(|a| {
                a.press_on_bar(x, y);
                a.leave_start();
            });
        }
        WM_LBUTTONUP => {
            with_app(|a| {
                a.button_up(x, y);
                a.from_start = false;
            });
        }
        WM_LBUTTONDBLCLK => {
            with_app(|a| a.double_click(x, y));
        }
        WM_RBUTTONUP => {
            if let Some(m) = with_app(|a| a.right_up(x, y)) {
                open_menu(h, m);
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP if keys::message(h, msg, wp.0, lp.0) => return LRESULT(0),
        WM_SYSCOMMAND if keys::no_menu(msg, wp.0) => return LRESULT(0),
        WM_APP_KEYS => keys::enter(keys::To::from_number(wp.0)),
        WM_MBUTTONUP => {
            with_app(|a| a.middle_up(x, y));
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            let mut p = point(x, y);
            unsafe {
                let _ = ScreenToClient(h, &mut p);
            }
            with_app(|a| {
                let fy = a.flyout.is_open() && a.flyout.contains(x, y);
                if fy {
                    a.flyout_wheel(x, y, delta)
                } else {
                    a.wheel(p.x, p.y, delta)
                }
            });
        }
        WM_CAPTURECHANGED => {
            with_app(|a| a.capture_lost());
        }
        WM_COPYDATA if sets::handle(lp) => return LRESULT(1),
        WM_COPYDATA if shot::handle(h, lp) => return LRESULT(1),
        WM_TIMER if wp.0 == shot::TIMER_SHOT => {
            shot::timer(h);
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == app::TIMER_MENU => open_app_menu(None, jumps::List::default()),
        WM_TIMER => {
            with_app(|a| a.timer(wp.0));
        }
        WM_TIMECHANGE => {
            with_app(|a| {
                a.arm_clock();
                a.relayout();
            });
        }
        WM_POWERBROADCAST if wp.0 == PBT_APMPOWERSTATUSCHANGE as usize => {
            with_app(|a| a.power_changed());
        }
        WM_POWERBROADCAST if wp.0 == PBT_APMRESUMEAUTOMATIC => {
            with_app(|a| {
                a.arm_clock();
                a.repaint();
            });
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with_app(|a| a.display_changed());
            return LRESULT(0);
        }
        WM_ENDSESSION if wp.0 != 0 => {
            with_app(|a| a.shutdown());
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        WM_APP_HA => {
            let u = unsafe { take_box::<crate::ha_client::Update>(lp) };
            with_app(move |a| a.ha_update(*u));
        }
        WM_APP_HUE => {
            let u = unsafe { take_box::<crate::ha_client::Update>(lp) };
            with_app(move |a| a.hue_update(*u));
        }
        WM_APP_CAMERA => {
            with_app(|a| a.capability_update(lp.0 as usize, wp.0 != 0));
        }
        WM_APP_WIFI => {
            let st = unsafe { take_box::<crate::wifi::State>(lp) };
            with_app(move |a| a.wifi_update(*st));
        }
        WM_APP_NET => {
            let st = unsafe { take_box::<crate::net::Status>(lp) };
            with_app(move |a| a.net_update(*st));
        }
        WM_APP_RUN => {
            let f = unsafe { take_box::<Box<dyn FnOnce() + Send>>(lp) };
            f();
        }
        WM_APP_APPBAR => {
            with_app(|a| match wp.0 {
                ABN_FULLSCREENAPP => a.fullscreen(lp.0 != 0),
                // Windows' auto-hide was switched, or its taskbar or
                // another program's bar moved.
                ABN_STATECHANGE | ABN_POSCHANGED => a.space_notice(),
                _ => {}
            });
        }
        WM_APP_REHIDE => {
            with_app(|a| a.rehide());
        }
        WM_APP_RESTART => restart_with(h, wp.0),
        WM_APP_START => {
            let m = unsafe { take_box::<start::Msg>(lp) };
            start::on_msg(*m);
        }
        WM_APP_START_TOGGLE => start::toggle(),
        WM_APP_MEDIA => {
            let n = unsafe { take_box::<Option<media::NowPlaying>>(lp) };
            with_app(move |a| a.media_update(*n));
        }
        WM_APP_WIN_NUMBER => {
            let (i, shift) = (wp.0 & 0xFF, wp.0 & 0x100 != 0);
            with_app(move |a| a.win_number(i, shift));
        }
        WM_APP_START_CLOSE => {
            let _ = unsafe { take_box::<()>(lp) };
            start::close();
        }
        WM_APP_NATIVE_PINS => {
            let u = unsafe { take_box::<native_pins::Update>(lp) };
            with_app(move |a| a.native_pins_update(*u));
        }
        WM_APP_AIRPODS => {
            let u = unsafe { take_box::<airpods::Update>(lp) };
            with_app(move |a| a.airpods_update(*u));
        }
        WM_APP_IMAGE => {
            let r = unsafe { take_box::<(String, Option<image::Image>)>(lp) };
            let (path, img) = *r;
            icons::image_loaded(path, img);
            with_app(|a| {
                a.relayout();
                if a.flyout.is_open() {
                    a.paint_flyout();
                }
            });
            // Smart home buttons there show their pictures too.
            settings::redraw();
        }
        WM_APP_BATTERY => {
            let r = unsafe { take_box::<Vec<crate::battery::Raw>>(lp) };
            with_app(move |a| a.battery_update(*r));
            settings::batteries_changed();
        }
        WM_SYSCOLORCHANGE => {
            // A contrast theme, or its colours.
            with_app(|a| a.theme_changed());
        }
        WM_SETTINGCHANGE if lp.0 != 0 => {
            // "ImmersiveColorSet": Windows switched light/dark mode.
            let name = unsafe { PCWSTR(lp.0 as *const u16).to_string() }.unwrap_or_default();
            if name == "ImmersiveColorSet" {
                with_app(|a| a.theme_changed());
            }
            // Region settings changed: the clock's formats may have.
            if name == "intl" {
                with_app(|a| a.relayout());
            }
        }
        WM_APP_OPEN_SETTINGS => open_settings(),
        WM_APP_PREVIEW_COLOR => {
            let c = unsafe { take_box::<crate::theme::Rgb>(lp) };
            with_app(move |a| {
                a.base_fill = *c;
                a.update_look();
                a.repaint();
            });
        }
        WM_APP_FOREGROUND => {
            let fg = unsafe { take_box::<isize>(lp) };
            with_app(move |a| a.foreground_changed(*fg));
        }
        WM_APP_GUARD_LOST => {
            with_app(|a| a.guard_lost());
        }
        WM_APP_AUDIO => {
            let m = unsafe { take_box::<audio::Mixer>(lp) };
            with_app(move |a| a.audio_update(*m));
        }
        WM_APP_SYSVALS => {
            let v = unsafe { take_box::<std::collections::HashMap<String, String>>(lp) };
            with_app(move |a| a.sysvals_update(*v));
        }
        WM_APP_VALUES => {
            let v = unsafe { take_box::<std::collections::HashMap<String, String>>(lp) };
            with_app(move |a| a.values_update(*v));
        }
        WM_APP_PEAKS => {
            let p = unsafe { take_box::<audio::Peaks>(lp) };
            with_app(move |a| a.peaks_update(*p));
        }
        WM_APP_RADIO => {
            let r = unsafe { take_box::<radios::Radios>(lp) };
            with_app(move |a| a.radio_update(*r));
        }
        WM_APP_TRAY => {
            with_app(|a| a.tray_changed());
        }
        WM_APP_BT => {
            let d = unsafe { take_box::<Vec<bt::BtDevice>>(lp) };
            with_app(move |a| a.bt_update(*d));
        }
        WM_APP_ICON => {
            let m = unsafe { take_box::<tasks::IconMsg>(lp) };
            with_app(move |a| {
                if a.tasks.on_icon(*m) {
                    a.repaint();
                    if a.flyout.is_open() {
                        a.paint_flyout();
                    }
                }
            });
        }
        // Outside the app's borrow: a menu runs a loop of its own.
        WM_APP_JUMPS => {
            let m = unsafe { take_box::<jumps::Msg>(lp) };
            open_app_menu(Some(m.ask), m.list);
        }
        WM_APP_BUTTON => {
            let m = unsafe { take_box::<taskband::Msg>(lp) };
            with_app(move |a| {
                let window = m.window;
                let tools = matches!(m.what, taskband::What::Buttons(..) | taskband::What::Pictures(_));
                let changed = a.tasks.on_button(*m);
                if tools {
                    a.tools_changed(window);
                } else if changed && a.cfg.app_badges {
                    a.repaint();
                    if a.flyout.panel() == Some(flyout::Panel::Apps) {
                        a.paint_flyout();
                    }
                }
            });
        }
        WM_APP_TASKS => {
            let hw = unsafe { take_box::<isize>(lp) };
            with_app(move |a| {
                if a.tasks.consider(*hw) {
                    a.tasks_changed();
                }
            });
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            with_app(|a| a.taskbar_created());
        }
        m if m != 0 && m == SHELLHOOK.load(Ordering::Relaxed) => {
            let code = wp.0 as u32;
            with_app(|a| {
                if a.tasks.on_shell(code, lp.0) {
                    a.tasks_changed();
                } else {
                    // A new title shows only in an open preview.
                    a.preview_tasks_changed();
                }
                // HSHELL_FULLSCREEN_ENTER and _EXIT.
                if code == 53 || code == 54 {
                    a.check_filled();
                }
                if code & 0x7FFF == 4 {
                    a.window_activated(lp.0);
                }
                // HSHELL_LANGUAGE, and any window coming to the front.
                if code == 8 || code & 0x7FFF == 4 {
                    a.update_lang();
                }
            });
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// A bar on another monitor (`secondary`).
unsafe extern "system" fn sec_bar_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = lp_point(lp);
    match msg {
        WM_APP_APPBAR if wp.0 == ABN_FULLSCREENAPP => {
            with_app(|a| a.check_filled());
            return LRESULT(0);
        }
        WM_GETOBJECT => {
            if let Some(r) = uia::object(uia::Win::Other, h, wp, lp) {
                return r;
            }
        }
        WM_MEASUREITEM if menu::measure(lp) => return LRESULT(1),
        WM_DRAWITEM if menu::draw(lp) => return LRESULT(1),
        WM_MENURBUTTONUP => {
            menu::right_click(wp);
            return LRESULT(0);
        }
        WM_MENUCHAR => {
            if let Some(r) = menu::letter(wp, lp) {
                return r;
            }
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            unsafe {
                let dc = windows::Win32::Graphics::Gdi::BeginPaint(h, &mut ps);
                with_app(|a| a.sec_paint_dc(h, dc));
                let _ = windows::Win32::Graphics::Gdi::EndPaint(h, &ps);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            with_app(|a| a.sec_mouse_move(h, x, y));
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.sec_mouse_leave(h));
            return LRESULT(0);
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            let which = match msg {
                WM_LBUTTONDOWN => 0,
                WM_RBUTTONDOWN => 1,
                _ => 2,
            };
            with_app(|a| a.sec_button(h, x, y, true, which));
            return LRESULT(0);
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let which = match msg {
                WM_LBUTTONUP => 0,
                WM_RBUTTONUP => 1,
                _ => 2,
            };
            let menu = with_app(|a| {
                let menu = a.sec_button(h, x, y, false, which);
                a.from_start = false;
                menu
            });
            if let Some(Some(i)) = menu {
                ask_app_menu(h, i, false);
            }
            return LRESULT(0);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP if keys::message(h, msg, wp.0, lp.0) => return LRESULT(0),
        WM_SYSCOMMAND if keys::no_menu(msg, wp.0) => return LRESULT(0),
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            with_app(|a| a.sec_wheel(h, x, y, delta));
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

unsafe extern "system" fn sec_trigger_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_MOUSEMOVE {
        with_app(|a| a.sec_trigger_move(h));
        return LRESULT(0);
    }
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

unsafe extern "system" fn trigger_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MEASUREITEM if menu::measure(lp) => return LRESULT(1),
        WM_DRAWITEM if menu::draw(lp) => return LRESULT(1),
        WM_MENURBUTTONUP => {
            menu::right_click(wp);
            return LRESULT(0);
        }
        WM_MENUCHAR => {
            if let Some(r) = menu::letter(wp, lp) {
                return r;
            }
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            with_app(|a| a.trigger_move());
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// The name under the pointer (`tip`). The pointer goes through it.
unsafe extern "system" fn tip_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => return LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            unsafe {
                let dc = windows::Win32::Graphics::Gdi::BeginPaint(h, &mut ps);
                with_app(|a| a.tip_paint(dc));
                let _ = windows::Win32::Graphics::Gdi::EndPaint(h, &ps);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

unsafe extern "system" fn flyout_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = lp_point(lp);
    match msg {
        WM_GETOBJECT => {
            if let Some(r) = uia::object(uia::Win::Panel, h, wp, lp) {
                return r;
            }
        }
        WM_MEASUREITEM if menu::measure(lp) => return LRESULT(1),
        WM_DRAWITEM if menu::draw(lp) => return LRESULT(1),
        WM_MENURBUTTONUP => {
            menu::right_click(wp);
            return LRESULT(0);
        }
        WM_MENUCHAR => {
            if let Some(r) = menu::letter(wp, lp) {
                return r;
            }
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            unsafe {
                let dc = windows::Win32::Graphics::Gdi::BeginPaint(h, &mut ps);
                with_app(|a| a.paint_flyout_dc(dc));
                let _ = windows::Win32::Graphics::Gdi::EndPaint(h, &ps);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            with_app(|a| a.flyout_mouse_move(x, y));
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.flyout_leave());
        }
        WM_LBUTTONDOWN => {
            with_app(|a| {
                a.leave_start();
                a.flyout_down(x, y);
            });
        }
        WM_LBUTTONDBLCLK => {
            with_app(|a| a.flyout_double(x, y));
        }
        WM_LBUTTONUP => {
            with_app(|a| {
                a.flyout_up(x, y);
                a.from_start = false;
            });
        }
        WM_MBUTTONUP => {
            with_app(|a| a.flyout_middle_up(x, y));
        }
        WM_RBUTTONDOWN => {
            with_app(|a| a.keys_drop());
        }
        WM_RBUTTONUP => panel_menu(h, x, y, false),
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP if keys::message(h, msg, wp.0, lp.0) => return LRESULT(0),
        WM_SYSCOMMAND if keys::no_menu(msg, wp.0) => return LRESULT(0),
        // A Wi-Fi password.
        WM_CHAR => {
            with_app(|a| a.wifi_key(wp.0 as u16));
            return LRESULT(0);
        }
        WM_ACTIVATE => {
            if wp.0 & 0xFFFF == WA_INACTIVE as usize {
                with_app(|a| a.wifi_ask_left());
            }
            // Windows' own handling, below, gives the panel the keyboard.
        }
        WM_CAPTURECHANGED => {
            with_app(|a| {
                a.flyout_capture_lost();
                a.capture_lost();
            });
        }
        WM_MOUSEWHEEL => {
            // Wheel coordinates are screen coordinates.
            let delta = ((wp.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            with_app(|a| a.flyout_wheel(x, y, delta));
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// `EVENT_SYSTEM_FOREGROUND`: tell the bar which window is now in front.
pub(crate) unsafe extern "system" fn on_foreground_event(
    _hook: HWINEVENTHOOK,
    _event: u32,
    h: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object == OBJID_WINDOW.0 && !h.is_invalid() {
        post_box(WM_APP_FOREGROUND, hval(h));
    }
}

/// `EVENT_OBJECT_SHOW` from Explorer's process: if it re-showed its taskbar,
/// hide it again.
pub(crate) unsafe extern "system" fn on_show_event(
    _hook: HWINEVENTHOOK,
    _event: u32,
    h: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object == OBJID_WINDOW.0 && id_child == 0 && native::is_native_tray(h) {
        post(WM_APP_REHIDE);
    }
}
