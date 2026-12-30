//! The application state and the bar's behaviour. One `App`, owned by the UI
//! thread in a thread-local (see `mod.rs`). Handlers borrow it briefly and
//! never across a call that runs a modal loop (menus), so messages that
//! arrive meanwhile are still handled.

use super::audio::{self, Mixer};
use super::flyout::{Flyout, Panel};
use super::quiet::What;
use super::radios::{self, Radios};
use super::surface::{delete_font, font, Surface};
use super::tasks::Tasks;
use super::util::*;
use super::{bt, guard, native, space, tray};
use crate::autohide::{self, Event, Policy, State};
use crate::config::Config;
use crate::edge::Edge;
use crate::ha::{Entity, LightLevels, Power};
use crate::ha_client::{self, Update};
use crate::log::Logger;
use crate::slider::{self, BarTrack, Track};
use crate::theme::{self, Theme};
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, HFONT, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const TIMER_CLOCK: usize = 1;
/// The longest an app's menu waits for its jump list. It then opens without.
pub const TIMER_MENU: usize = 13;
pub const MENU_WAIT_MS: u32 = 200;
pub const TIMER_DRAG: usize = 2;
/// Ends a scene button's flash.
pub const TIMER_FLASH: usize = 3;
/// Opens an app button's window previews after a short hover.
pub const TIMER_PREVIEW: usize = 4;
/// The volume panel, when the pointer rests on the speaker while another
/// panel is open.
pub const TIMER_VOLUME: usize = 6;
/// Desktop peek, after the pointer rests on the Show Desktop strip.
pub const TIMER_PEEK: usize = 7;
/// Frames of the launching animation, only while an app is starting.
pub const TIMER_LAUNCH: usize = 8;
/// Once, a little after a start or a new display: draw the hidden bar, so
/// the first reveal doesn't have every icon to scale (27 ms).
pub const TIMER_WARM: usize = 9;
const WARM_MS: u32 = 3_000;
/// The longest a click on an app waits for Windows' Start menu to close.
pub const TIMER_START: usize = 14;
const START_MS: u32 = 500;
const LAUNCH_FRAME_MS: u32 = 33;
/// The volume panel's level meters, read about 30 times a second, and only
/// while that panel is open.
pub const TIMER_METER: usize = 10;
pub const METER_MS: u32 = 33;
/// Once, shortly after anything that changes the space the bar needs:
/// a slider being dragged would otherwise resize every maximised window.
pub const TIMER_SPACE: usize = 11;
const SPACE_MS: u32 = 250;
/// Tries at getting the space, before leaving it as Windows has it.
const SPACE_TRIES: u32 = 5;
/// Notices from Windows about its space that are followed in one minute:
/// another program may be changing it back each time.
const SPACE_NOTICES: u32 = 30;
/// While Explorer hangs: how often, and how many times, to look again.
const HUNG_MS: u32 = 2000;
const HUNG_TRIES: u32 = 60;
/// An app that shows no window by then stops animating.
const LAUNCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
const PEEK_MS: u32 = 500;
/// How long a scene button stays lit after a click.
const FLASH_MS: u32 = 900;

// Layout, in device-independent pixels (×1.5 at the 144 DPI display).
pub const BAR_H: i32 = 48;
pub const ITEM_W: i32 = 44;
pub const ICON: i32 = 24;
/// The smallest an app's icon gets when the bar is full: Windows' own small
/// icons.
pub const LEAST_ICON: i32 = 16;
pub const TRAY_W: i32 = 30;
pub const TRAY_ICON: i32 = 16;
pub const SLIDER_W: i32 = 128;
pub const PAD: i32 = 8;
pub const TEXT_DIP: i32 = 12;
pub const GLYPH_DIP: i32 = 16;
/// MDI glyphs sit inside a 24-unit grid with a 2-unit margin, so they need a
/// slightly larger em than the Fluent ones to look the same size.
pub const MDI_DIP: i32 = 18;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightSlider {
    Brightness,
    Temperature,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Start,
    TaskView,
    Ha(usize),
    /// Stands in for the Home Assistant buttons until they're set up.
    HaSetup,
    Slider(LightSlider),
    Task(usize),
    /// A spacer or divider among the app buttons, by its index in
    /// `App::seps`.
    Sep(usize),
    Tray(usize),
    TrayChevron,
    /// The app buttons there is no room for, behind one button.
    More,
    Wifi,
    Bluetooth,
    /// A wireless device's battery, shown while it's low.
    Battery(usize),
    /// A tray group behind its own arrow (index into the tray's groups).
    TrayGroup(usize),
    Volume,
    Clock,
    ShowDesktop,
    /// The touch keyboard button (`keyboard_button = 1`).
    Keyboard,
    /// Previous (0), play/pause (1), next (2) on the bar (`bar_media`).
    Media(u8),
    /// The master volume slider on the bar (`bar_volume`).
    VolBar,
    /// Output device `n` of `App::switcher` on the bar (`bar_outputs`).
    Output(usize),
    /// Opens Windows' notification centre (`notifications_button`).
    Notifications,
    /// The PC's own battery, on laptops (`pc_battery`).
    PcBattery,
    /// The keyboard language, with two or more (`language_button`).
    Lang,
    /// Shown while an app uses the camera (`camera_indicator`).
    Camera,
    /// A microphone while an app uses it.
    Mic,
    /// Buttons of their own, each off until chosen:
    /// airplane mode (switches the radios), night light and do not disturb
    /// (`win::quiet`).
    Airplane,
    NightLight,
    Focus,
    /// Opens the Quick settings panel (`quick_settings`).
    QuickSettings,
    /// The automatic check found a newer version. Opens the settings
    /// window where it can be installed.
    Update,
    /// A live icon on the bar on its own (`bar=1`), by its index in
    /// `cfg.live_icons`.
    Live(usize),
}

/// One choice in the output switcher (volume panel and bar): an active
/// output, or a paired Bluetooth audio device that isn't connected
/// (a click connects it and switches to it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutTarget {
    /// Index into `mixer.outputs`.
    Output(usize),
    /// Index into `bt_devices`.
    Paired(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub kind: Kind,
    pub rect: RECT,
}

pub struct HaButton {
    pub cfg: crate::config::Button,
    pub icon_on: HICON,
    pub icon_off: HICON,
    pub icon_unknown: HICON,
}

pub struct Drag {
    pub which: LightSlider,
    pub value: f64,
    pub last_sent: Option<f64>,
    pub timer: bool,
}

/// An app button being pressed, and dragged once it moves a few pixels.
pub struct TaskDrag {
    /// The app button's index, or the separator's in `App::seps`.
    pub index: usize,
    /// A spacer or divider, not an app button.
    pub sep: bool,
    pub key: String,
    pub start: (i32, i32),
    pub active: bool,
    pub drop: Option<usize>,
}

impl TaskDrag {
    /// What's being dragged.
    pub fn kind(&self) -> Kind {
        if self.sep {
            Kind::Sep(self.index)
        } else {
            Kind::Task(self.index)
        }
    }
}

/// What a right-click asks the window procedure to show (outside the borrow,
/// because a menu runs its own message loop).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuRequest {
    None,
    Bar,
    Tray(tray::Area, usize),
    App(usize),
    /// A spacer or divider, by its index in `App::seps`.
    Sep(usize),
    /// A device in the output switcher.
    Output(OutTarget),
}

/// A tray icon being pressed, and dragged once it moves a few pixels.
pub struct TrayDrag {
    pub from: tray::Area,
    pub index: usize,
    pub key: String,
    pub start: (i32, i32),
    pub active: bool,
    pub drop: Option<(tray::Area, usize)>,
}

impl TrayDrag {
    pub fn new(from: tray::Area, index: usize, key: String, start: (i32, i32)) -> TrayDrag {
        TrayDrag { from, index, key, start, active: false, drop: None }
    }
}

pub struct App {
    pub log: Logger,
    pub cfg: Config,
    pub theme: &'static Theme,
    /// `theme` with the text brightness setting applied: what paints.
    pub look: Theme,
    /// While `--shot bar:<width>:pins` lays the bar out: pinned apps only.
    pub shot_pins_only: bool,
    /// And with the row of apps repeated until it's too long for the bar.
    pub shot_full: bool,
    /// While `--shot` lays the bar out in another shape: nothing of it
    /// reaches the bar on screen, the other monitors' or the tray's apps.
    pub offscreen: bool,
    /// The row of apps, spacers and dividers as last laid out, and which of
    /// them are on the bar and behind the "more" button.
    pub row: Vec<Kind>,
    pub split: crate::overflow::Split,
    /// The size of the icons on it, smaller than set when it's full.
    pub row_icon: i32,
    /// The app shown out of turn, by its key (`Tasks::slot_key`).
    pub pulled: Option<String>,
    /// The bar's one flat colour: `bar_color` from the settings, else the theme's.
    pub fill: crate::theme::Rgb,
    /// `theme` from the settings (`auto` follows Windows).
    theme_pref: String,
    follow_windows: bool,
    bar_color: Option<crate::theme::Rgb>,
    bar_color_light: Option<crate::theme::Rgb>,
    /// The bar colour before the `bar_brightness` setting: `fill` is this,
    /// made darker or lighter.
    pub base_fill: crate::theme::Rgb,
    pub policy: Policy,
    pub hinst: windows::Win32::Foundation::HINSTANCE,

    pub bar: HWND,
    pub trigger: HWND,
    pub mon: RECT,
    pub dpi: u32,
    pub surface: Option<Surface>,
    pub text_font: HFONT,
    pub glyph_font: HFONT,
    pub small_glyph_font: HFONT,
    /// Material Design Icons, for the Home Assistant buttons.
    pub mdi_font: HFONT,
    /// The bar's own copies of the two fonts its panels use too, at the
    /// bar's scale.
    pub bar_mdi_font: HFONT,
    pub bar_small_glyph_font: HFONT,
    /// Battery items: a small device icon over a small percent.
    pub mdi_small_font: HFONT,
    pub small_text_font: HFONT,
    /// The clock's time, and its AM/PM at half that size.
    pub clock_font: HFONT,
    /// The clock as a bar at a side of the screen has it.
    pub clock_stack: Option<super::clock_stack::Stack>,
    pub clock_small_font: HFONT,
    pub date_font: HFONT,
    pub items: Vec<Item>,

    pub state: State,
    pub tracking: bool,
    pub pressed: Option<Kind>,
    /// The app button whose click last started its app, and when.
    last_launch: Option<(String, std::time::Instant)>,
    /// Windows keeps space for this bar; tries at it since the last change.
    reserved: bool,
    space_tries: u32,
    /// This minute's notices (`SPACE_NOTICES`), and when it began.
    space_notices: (u32, std::time::Instant),
    space_hung: u32,

    // Native taskbar and the guardian.
    pub guard_ok: bool,
    pub hiding_native: bool,
    pub explorer_tray: isize,
    pub show_hook: HWINEVENTHOOK,

    // Clock.
    pub ticks: u32,

    // Smart home: Home Assistant and Philips Hue.
    pub ha: Option<crate::smart::Handle>,
    pub ha_connected: bool,
    pub ha_last_error: String,
    pub hue_connected: bool,
    pub hue_last_error: String,
    pub entities: HashMap<String, Entity>,
    pub buttons: Vec<HaButton>,
    pub optimistic: HashMap<String, Power>,
    /// Scene button lit for a moment after a click.
    pub flash: Option<usize>,
    /// Slider values last set per button, for a restoring left-click
    /// (`nimblebar-lights.txt`).
    pub light_memory: Vec<crate::light_memory::Saved>,
    pub main_light: Option<String>,
    pub drag: Option<Drag>,
    /// Values sent from a slider that HA hasn't confirmed yet.
    pub light_pending: [Option<f64>; 2],

    // The task list, the tray, and the panels' workers.
    pub tasks: Tasks,
    pub mixer: Mixer,
    /// The volume panel's meters as drawn: each row's level, falling off
    /// smoothly after a peak.
    pub levels: Vec<(String, f32)>,
    /// The `live-values` folder's values, by name, and whether its
    /// worker runs.
    pub values: HashMap<String, String>,
    values_started: bool,
    /// The pictures in the `icons` folder, by file name.
    pub icon_files: Vec<String>,
    /// And in `icons\chosen`: copies of ones chosen from elsewhere.
    pub icon_copies: Vec<String>,
    /// System values (`system.cpu` and the rest), and their worker.
    pub sysvals: HashMap<String, String>,
    sysmon_started: bool,
    pub audio: Option<audio::Handle>,
    /// The bars on the other monitors (`all_monitors`).
    pub secondaries: Vec<super::secondary::Secondary>,
    /// Now playing, for the volume panel (`now_playing = 1`).
    pub media: Option<super::media::Handle>,
    pub now_playing: Option<super::media::NowPlaying>,
    pub battery: Option<super::battery::Handle>,
    /// Every battery level read, by the user's own names and without the
    /// devices hidden in settings; every one as it came; and the last set
    /// logged.
    pub batteries: Vec<crate::battery::Reading>,
    pub battery_seen: Vec<crate::battery::Reading>,
    battery_raw: Vec<crate::battery::Raw>,
    /// Windows' own pins: those seen last (`None` until read, or on a first
    /// run) and those there now.
    native_known: Option<Vec<String>>,
    pub native_now: Vec<crate::pin_sync::NativePin>,
    /// The pin set on the bar, and every set by name. Pinning,
    /// unpinning and dragging change the one on the bar.
    pub pin_set: String,
    pub pin_sets: Vec<String>,
    pub airpods: crate::airpods::State,
    phone: crate::battery::Phone,
    battery_logged: String,
    pub radios: Radios,
    pub radio_handle: Option<radios::Handle>,
    pub flyout: Flyout,
    /// The bar worked from the keyboard.
    pub keys: super::keys::Keys,
    pub tip: super::tip::Tip,
    /// An app's menu waiting for its jump list.
    pub menu_wait: Option<MenuWait>,
    /// Counts the lists asked for.
    pub menu_asks: u32,
    pub bt: Option<bt::Handle>,
    pub bt_devices: Vec<bt::BtDevice>,
    /// The PC's battery (None on a desktop), the keyboard language's two
    /// lines (None with one layout), and whether the camera is in use.
    pub pc_power: Option<crate::power::Status>,
    pub lang: Option<(String, String)>,
    pub camera_in_use: bool,
    pub mic_in_use: bool,
    /// Wi-Fi networks, for the panel.
    pub wifi: Option<super::wifi::Handle>,
    pub wifi_state: crate::wifi::State,
    /// The list read while the panel asks for a password, for afterwards.
    pub wifi_held: Option<crate::wifi::State>,
    /// The network being connected to, by its name or its profile's.
    pub wifi_joining: Option<String>,
    /// The network that couldn't be connected to, and why.
    pub wifi_note: Option<(String, String)>,
    /// What the PC is online through, once it's known.
    pub net: Option<crate::net::Status>,
    /// Night light and do not disturb, while something shows them.
    pub quiet: super::quiet::Quiet,
    pub quiet_handle: Option<super::quiet::Handle>,
    /// When NimbleBar last saw each Bluetooth audio device connected (lower-case
    /// name → unix seconds), kept in `nimblebar-bt-seen.txt`: the fallback
    /// for "used in the last month" where Windows keeps no date.
    bt_seen: HashMap<String, u64>,
    /// A paired device being connected, to make the default output once it
    /// appears: its name and when it was asked.
    pub connecting: Option<(String, std::time::Instant)>,
    /// The last one that didn't connect, to say so in the panel.
    pub connect_failed: Option<String>,
    /// A device being sent to the phone: (name, address, when asked). The
    /// phone's command runs once it has let go here, or after 8 seconds.
    sending: Option<(String, String, std::time::Instant)>,
    /// The bar's volume slider is being dragged.
    vol_drag: bool,
    /// The settings NimbleBar started with: what a live change is compared
    /// against to say a restart is needed.
    started_cfg: Config,
    /// Something changed while the bar was hidden: draw it before it shows.
    pub stale: bool,
    /// The Bluetooth recovery is running (`super::rescue`).
    rescue_on: bool,
    camera_started: bool,
    mic_started: bool,
    drop_registered: bool,
    /// What the bar's audio controls need room for, to relayout on change.
    bar_audio_sig: (usize, bool, bool),
    pub tray_drag: Option<TrayDrag>,
    /// Bar-client span the tray icons occupy (a drop target while dragging).
    pub tray_zone: RECT,
    /// Windows minimised by Show Desktop, top of the z-order first.
    pub desktop_saved: Option<Vec<isize>>,
    pub desktop_at: std::time::Instant,
    /// Item under the mouse, for the hover highlight.
    pub hover: Option<Kind>,
    pub reveals: u32,
    /// Whether a mouse message reached the bar since it was last shown.
    pub mouse_seen: bool,
    /// Explorer windows found covering the bar and hidden; shown again on exit.
    pub hidden_overlays: Vec<isize>,
    /// Mouse-leave messages since the last mouse move: guards against
    /// re-arming the tracking in a loop that would starve all input.
    pub leave_streak: u32,
    pub rehides: u32,
    /// Task View is open (or was just opened from the button): the bar stays up.
    pub taskview: TaskViewHold,
    /// Start (or its search) is the front window.
    pub start_open: bool,
    /// The last press on the bar found Windows' Start open and closed it.
    pub from_start: bool,
    /// What that press was for, until Start has gone.
    pub after_start: Option<AfterStart>,
    /// The desktop peek is on.
    peeking: bool,
    /// Apps starting from a pinned button: (slot key, when clicked).
    launching: Vec<(String, std::time::Instant)>,
    /// Each app's own dimming of its bar icon (`nimblebar-app-dims.txt`).
    app_dims: crate::app_dims::Dims,
    /// A launching-animation frame is being painted: skip the other bars.
    pub anim_frame: bool,
    pub fg_hook: HWINEVENTHOOK,
    pub task_drag: Option<TaskDrag>,
    /// The spacers and dividers on the bar now, from the last layout: key,
    /// and whether it's a divider.
    pub seps: Vec<(String, bool)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskViewHold {
    #[default]
    Off,
    /// Opened from the button; waiting to see Task View come to the front.
    /// Fallback if it's never seen: hold until the mouse has left the bar,
    /// come back to it, and left again.
    Requested { left_once: bool, came_back: bool },
    /// Task View is the front window.
    Open,
}

/// Explorer's Task View (Win+Tab). On Windows 11 it shares its window class
/// with Alt+Tab, which has a title of its own; that one doesn't hold the bar.
/// Alt being down says it too, should Windows call it something else.
pub fn is_task_view(h: HWND) -> bool {
    match native::class_of(h).as_str() {
        "MultitaskingViewFrame" => true,
        "XamlExplorerHostIslandWindow" => {
            let mut buf = [0u16; 64];
            let n = unsafe { GetWindowTextW(h, &mut buf) };
            !super::locale::is_alt_tab_title(&from_wide(&buf[..n.max(0) as usize]))
                && !super::winkey::held(windows::Win32::UI::Input::KeyboardAndMouse::VK_MENU)
        }
        _ => false,
    }
}

/// What a click asked for while Windows' Start menu was closing.
#[derive(Clone, Debug, PartialEq)]
pub enum AfterStart {
    /// An app button, by its slot key.
    App(String),
    /// One window, from its preview.
    Window(isize),
}

/// Whether Windows' Start menu, or its search, is in front now.
fn start_in_front() -> bool {
    is_start(unsafe { GetForegroundWindow() })
}

/// Windows' Start menu, or the search that takes its place once you type.
fn is_start(h: HWND) -> bool {
    native::class_of(h) == "Windows.UI.Core.CoreWindow"
        && super::tasks::exe_of_pid(native::pid_of(h)).is_some_and(|p| {
            let exe = p.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
            matches!(exe.as_str(), "startmenuexperiencehost.exe" | "searchhost.exe")
        })
}

fn primary_monitor() -> (RECT, u32) {
    unsafe {
        let m = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() {
            dx = 96;
        }
        (mi.rcMonitor, dx)
    }
}

fn load_icon(path: &Option<std::path::PathBuf>, size: i32) -> HICON {
    let Some(p) = path else { return HICON::default() };
    let w = wide(&p.to_string_lossy());
    unsafe {
        LoadImageW(None, windows::core::PCWSTR(w.as_ptr()), IMAGE_ICON, size, size, LR_LOADFROMFILE)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

/// An app's right-click menu, asked for.
pub struct MenuWait {
    pub ask: u32,
    /// The app's button by its key: they may move meanwhile.
    pub key: String,
    pub owner: isize,
    /// Asked for in the "more" panel, which stays open under the menu.
    pub panel: bool,
}

/// Windows' "default app mode" for the taskbar and Start: light or dark.
pub fn windows_light() -> bool {
    reg_dword("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", "SystemUsesLightTheme") == Some(1)
}

/// Whether Windows' own taskbar always has small buttons ("Show smaller
/// taskbar buttons: Always"). Otherwise they get smaller only when it is
/// full, as NimbleBar's do.
pub fn windows_small_buttons() -> bool {
    reg_dword("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced", "IconSizePreference") == Some(0)
}

/// A number the user's part of the registry has.
pub fn reg_dword(key: &str, name: &str) -> Option<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let (key, name) = (wide(key), wide(name));
    let mut v: u32 = 0;
    let mut n = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut _ as *mut _),
            Some(&mut n),
        )
    };
    r.is_ok().then_some(v)
}

/// Windows' contrast theme as a palette, while one is on.
pub fn contrast() -> Option<&'static Theme> {
    use crate::theme::Rgb;
    use windows::Win32::Graphics::Gdi::{
        GetSysColor, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT,
    };
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    thread_local! {
        /// The last one, kept for as long as NimbleBar runs, as the
        /// palettes are. There is a new one only when its colours change.
        static LAST: std::cell::Cell<Option<&'static Theme>> = const { std::cell::Cell::new(None) };
    }
    let mut hc = HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    unsafe {
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as *mut _), Default::default())
    }
    .ok()?;
    if hc.dwFlags.0 & HCF_HIGHCONTRASTON.0 == 0 {
        return None;
    }
    let c = |i| {
        let v = unsafe { GetSysColor(i) };
        Rgb(v as u8, (v >> 8) as u8, (v >> 16) as u8)
    };
    let t = Theme::contrast(c(COLOR_WINDOW), c(COLOR_WINDOWTEXT), c(COLOR_HIGHLIGHT), c(COLOR_HIGHLIGHTTEXT));
    let kept = LAST.with(|l| l.get()).filter(|l| **l == t).unwrap_or_else(|| Box::leak(Box::new(t)));
    LAST.with(|l| l.set(Some(kept)));
    Some(kept)
}

/// The theme to draw with: Windows' contrast theme before any other.
pub fn theme_now(pref: &str, follow: bool) -> &'static Theme {
    contrast().unwrap_or_else(|| theme::resolve(pref, follow, windows_light()))
}

/// Whether a program is in exclusive full screen, as Windows sees it.
pub fn exclusive_fullscreen() -> bool {
    unsafe { SHQueryUserNotificationState() }.map(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN).unwrap_or(false)
}

impl App {
    /// Windows switched between light and dark mode, or a contrast theme on
    /// or off.
    pub fn theme_changed(&mut self) {
        let t = theme_now(&self.theme_pref, self.follow_windows);
        if std::ptr::eq(t, self.theme) {
            return;
        }
        self.log.info(format!("following Windows to the {} theme", t.id));
        if t.id == theme::CONTRAST || self.theme.id == theme::CONTRAST {
            post_box::<Box<dyn FnOnce() + Send>>(WM_APP_RUN, Box::new(move || super::settings::theme_changed(t)));
        }
        self.theme = t;
        self.base_fill = t.fill(self.bar_color, self.bar_color_light);
        self.update_look();
        self.relayout();
        if self.flyout.is_open() {
            self.paint_flyout();
        }
    }

    /// The clock's fonts, at the sizes the settings give.
    pub fn make_clock_fonts(&mut self) {
        use crate::config::{CLOCK_SIZE, DATE_SIZE};
        delete_font(self.clock_font);
        delete_font(self.clock_small_font);
        delete_font(self.date_font);
        // Smaller than set where the bar is too low for both lines.
        let (t, d) = crate::clock::fit_sizes(
            self.bpx(self.cfg.sliders.get(CLOCK_SIZE) as i32),
            self.bpx(self.cfg.sliders.get(DATE_SIZE) as i32),
            self.bpx(1),
            self.bar_h(),
        );
        self.clock_font = font(t, 400, "Segoe UI");
        self.clock_small_font = font(t / 2, 400, "Segoe UI");
        self.date_font = font(d, 400, "Segoe UI");
    }

    /// Bring the stacked clock up to the minute, the settings and the bar.
    /// None on a bar along the top or bottom.
    pub fn stack_clock(&mut self) {
        use crate::config::{CLOCK_SIZE, DATE_SIZE};
        let old = self.clock_stack.take();
        if self.edge().vertical() {
            let sl = &self.cfg.sliders;
            let want = (self.bpx(sl.get(CLOCK_SIZE) as i32), self.bpx(sl.get(DATE_SIZE) as i32));
            self.clock_stack =
                super::clock_stack::Stack::fit(old, self.clock_text(), want, self.bar_h() - self.bpx(4), self.bpx(2));
        }
    }

    pub fn update_look(&mut self) {
        self.fill = self.theme.shaded(self.base_fill, self.cfg.sliders.get(crate::config::BAR_BRIGHTNESS));
        self.look = self.theme.dimmed(self.fill, self.cfg.sliders.get(crate::config::TEXT_BRIGHTNESS));
    }

    /// The settings window's sliders, shown live while they move (and put
    /// back if it closes without saving).
    pub fn preview_sliders(&mut self, v: crate::config::Sliders) {
        use crate::config::{BAR_HEIGHT, CLOCK_SIZE, DATE_SIZE, MAIN_ICON_SIZE, TRAY_ICON_SIZE};
        let old = self.cfg.sliders;
        let scaled = old.get(MAIN_ICON_SIZE) != v.get(MAIN_ICON_SIZE)
            || old.get(BAR_HEIGHT) != v.get(BAR_HEIGHT)
            || old.get(crate::config::APP_ICON_SIZE) != v.get(crate::config::APP_ICON_SIZE);
        let fonts = old.get(CLOCK_SIZE) != v.get(CLOCK_SIZE) || old.get(DATE_SIZE) != v.get(DATE_SIZE);
        let relayout = fonts
            || old.get(TRAY_ICON_SIZE) != v.get(TRAY_ICON_SIZE)
            || old.get(crate::config::VOL_BAR_WIDTH) != v.get(crate::config::VOL_BAR_WIDTH)
            || old.get(crate::config::APP_WIDTH) != v.get(crate::config::APP_WIDTH);
        self.cfg.sliders = v;
        if scaled {
            self.apply_metrics();
            self.tasks.dpi_changed(self.app_icon_px());
        } else if fonts {
            self.make_clock_fonts();
        }
        self.update_look();
        if scaled || fonts {
            self.sec_resize();
        }
        if relayout || scaled {
            self.relayout();
        } else {
            self.repaint();
        }
        if self.flyout.is_open() {
            self.paint_flyout();
        }
    }

    pub fn new(
        cfg: Config,
        log: Logger,
        hinst: windows::Win32::Foundation::HINSTANCE,
        bar: HWND,
        trigger: HWND,
    ) -> App {
        let (mon, dpi) = primary_monitor();
        let theme = theme_now(&cfg.theme, cfg.follow_windows);
        let policy = Policy {
            reveal_over_borderless: cfg.reveal_over_borderless,
            stay: cfg.stay_on_screen,
            ..Policy::default()
        };
        // What's pinned is the pin set's; `[pins]` in an old settings
        // file only makes the first one.
        let sets = super::sets::at_start(&cfg.pins);
        for n in &sets.notes {
            log.info(n);
        }
        let mut tasks = Tasks::new(sets.set, super::sets::path(&sets.name), cfg.grouping.clone(), log.clone());
        if sets.unreadable {
            tasks.lock_set();
        }
        let mut app = App {
            log,
            theme,
            fill: theme
                .shaded(theme.fill(cfg.bar_color, cfg.bar_color_light), cfg.sliders.get(crate::config::BAR_BRIGHTNESS)),
            base_fill: theme.fill(cfg.bar_color, cfg.bar_color_light),
            look: theme.dimmed(
                theme.fill(cfg.bar_color, cfg.bar_color_light),
                cfg.sliders.get(crate::config::TEXT_BRIGHTNESS),
            ),
            theme_pref: cfg.theme.clone(),
            follow_windows: cfg.follow_windows,
            bar_color: cfg.bar_color,
            bar_color_light: cfg.bar_color_light,
            policy,
            hinst,
            bar,
            trigger,
            mon,
            dpi,
            surface: None,
            text_font: HFONT::default(),
            glyph_font: HFONT::default(),
            small_glyph_font: HFONT::default(),
            mdi_font: HFONT::default(),
            bar_mdi_font: HFONT::default(),
            bar_small_glyph_font: HFONT::default(),
            mdi_small_font: HFONT::default(),
            small_text_font: HFONT::default(),
            clock_font: HFONT::default(),
            clock_stack: None,
            clock_small_font: HFONT::default(),
            date_font: HFONT::default(),
            items: Vec::new(),
            state: State::Hidden,
            tracking: false,
            pressed: None,
            last_launch: None,
            reserved: false,
            space_tries: 0,
            space_notices: (0, std::time::Instant::now()),
            space_hung: 0,
            guard_ok: false,
            hiding_native: false,
            explorer_tray: 0,
            show_hook: HWINEVENTHOOK::default(),
            ticks: 0,
            ha: None,
            ha_connected: false,
            ha_last_error: String::new(),
            hue_connected: false,
            hue_last_error: String::new(),
            entities: HashMap::new(),
            buttons: Vec::new(),
            optimistic: HashMap::new(),
            flash: None,
            light_memory: std::fs::read_to_string(data_dir().join("nimblebar-lights.txt"))
                .map(|t| crate::light_memory::parse(&t))
                .unwrap_or_default(),
            main_light: cfg.ha.as_ref().and_then(|h| h.main_light.clone()),
            drag: None,
            light_pending: [None, None],
            tasks,
            mixer: Mixer::default(),
            levels: Vec::new(),
            values: HashMap::new(),
            values_started: false,
            icon_files: Vec::new(),
            icon_copies: Vec::new(),
            battery_seen: Vec::new(),
            sysvals: HashMap::new(),
            sysmon_started: false,
            media: None,
            now_playing: None,
            secondaries: Vec::new(),
            audio: None,
            battery: None,
            batteries: Vec::new(),
            battery_raw: Vec::new(),
            native_known: None,
            native_now: Vec::new(),
            pin_set: sets.name,
            pin_sets: sets.names,
            airpods: Default::default(),
            phone: Default::default(),
            battery_logged: String::new(),
            radios: Radios::default(),
            radio_handle: None,
            flyout: Flyout::default(),
            keys: Default::default(),
            tip: Default::default(),
            menu_wait: None,
            menu_asks: 0,
            bt: None,
            bt_devices: Vec::new(),
            wifi: None,
            pc_power: None,
            lang: None,
            camera_in_use: false,
            mic_in_use: false,
            wifi_state: Default::default(),
            wifi_held: None,
            wifi_joining: None,
            wifi_note: None,
            net: None,
            quiet: Default::default(),
            quiet_handle: None,
            bt_seen: std::fs::read_to_string(data_dir().join("nimblebar-bt-seen.txt"))
                .map(|t| {
                    t.lines()
                        .filter_map(|l| l.split_once('\t'))
                        .filter_map(|(n, s)| Some((n.to_lowercase(), s.parse().ok()?)))
                        .collect()
                })
                .unwrap_or_default(),
            connecting: None,
            connect_failed: None,
            sending: None,
            vol_drag: false,
            started_cfg: cfg.clone(),
            stale: true,
            rescue_on: false,
            camera_started: false,
            mic_started: false,
            drop_registered: false,
            bar_audio_sig: (0, false, false),
            tray_drag: None,
            tray_zone: RECT::default(),
            desktop_saved: None,
            desktop_at: std::time::Instant::now(),
            hover: None,
            reveals: 0,
            mouse_seen: false,
            hidden_overlays: Vec::new(),
            leave_streak: 0,
            rehides: 0,
            taskview: TaskViewHold::Off,
            start_open: false,
            from_start: false,
            after_start: None,
            peeking: false,
            launching: Vec::new(),
            app_dims: std::fs::read_to_string(settings_dir().join(crate::app_dims::FILE))
                .map(|t| crate::app_dims::Dims::parse(&t))
                .unwrap_or_default(),
            anim_frame: false,
            fg_hook: HWINEVENTHOOK::default(),
            task_drag: None,
            seps: Vec::new(),
            shot_pins_only: false,
            shot_full: false,
            offscreen: false,
            row: Vec::new(),
            row_icon: 0,
            split: Default::default(),
            pulled: None,
            cfg,
        };
        app.apply_metrics();
        app
    }

    pub fn px(&self, dip: i32) -> i32 {
        px(dip, self.dpi)
    }

    /// [`px`](Self::px) for the bar itself, which the `main_icon_size`
    /// setting scales as a whole.
    pub fn bpx(&self, dip: i32) -> i32 {
        let scale = self.cfg.sliders.get(crate::config::MAIN_ICON_SIZE) as i64;
        ((dip as i64 * self.dpi as i64 * scale + 4800) / 9600) as i32
    }

    /// App buttons' icons: `app_icon_size` at the global scale.
    pub fn app_icon_px(&self) -> i32 {
        self.bpx(self.cfg.sliders.get(crate::config::APP_ICON_SIZE) as i32)
    }

    /// App buttons as set, and how small they get when the bar is full.
    /// `px` scales to the bar they are on.
    pub fn app_size(&self, icon: i32, px: impl Fn(i32) -> i32) -> crate::placement::AppSize {
        crate::placement::AppSize {
            width: px(self.cfg.sliders.get(crate::config::APP_WIDTH) as i32),
            icon: px(icon),
            least_icon: px(LEAST_ICON),
            air: px(8),
            least_air: px(4),
        }
    }

    /// The bar's height: the icon scale's, times the `bar_height` setting.
    pub fn bar_h(&self) -> i32 {
        self.bpx(BAR_H) * self.cfg.sliders.get(crate::config::BAR_HEIGHT) as i32 / 100
    }

    /// The edge of the screen the bar sits on (`bar_edge`).
    pub fn edge(&self) -> Edge {
        self.cfg.bar_edge
    }

    pub fn bar_rect(&self) -> RECT {
        self.edge().strip(self.mon.into(), self.bar_h()).into()
    }

    /// Whether the screen point has left the bar towards the rest of the
    /// screen.
    fn past_bar(&self, x: i32, y: i32) -> bool {
        self.edge().past(self.bar_rect().into(), x, y)
    }

    /// Size everything for the current monitor and DPI.
    pub fn apply_metrics(&mut self) {
        delete_font(self.text_font);
        delete_font(self.glyph_font);
        delete_font(self.small_glyph_font);
        delete_font(self.mdi_font);
        delete_font(self.mdi_small_font);
        delete_font(self.small_text_font);
        delete_font(self.bar_mdi_font);
        delete_font(self.bar_small_glyph_font);
        self.make_clock_fonts();
        self.mdi_small_font = font(self.bpx(15), 400, crate::mdi::FAMILY);
        self.small_text_font = super::surface::text_font(self.bpx(11), 400);
        self.bar_mdi_font = font(self.bpx(MDI_DIP), 400, crate::mdi::FAMILY);
        self.bar_small_glyph_font = font(self.bpx(12), 400, super::surface::glyph_family());
        self.small_glyph_font = font(self.px(12), 400, super::surface::glyph_family());
        self.mdi_font = font(self.px(MDI_DIP), 400, crate::mdi::FAMILY);
        self.text_font = super::surface::text_font(self.px(TEXT_DIP), 400);
        self.glyph_font = font(self.bpx(GLYPH_DIP), 400, super::surface::glyph_family());
        let r = self.bar_rect();
        self.surface = Surface::new(r.right - r.left, r.bottom - r.top);
        unsafe { SetTimer(Some(self.bar), TIMER_WARM, WARM_MS, None) };
        for b in &mut self.buttons {
            for h in [b.icon_on, b.icon_off, b.icon_unknown] {
                if !h.is_invalid() {
                    super::icons::destroy(h);
                }
            }
        }
        let size = self.bpx(ICON);
        if let Some(ha) = &self.cfg.ha {
            self.buttons = ha
                .buttons
                .iter()
                .map(|b| HaButton {
                    icon_on: load_icon(&b.icon_on, size),
                    icon_off: load_icon(&b.icon_off, size),
                    icon_unknown: load_icon(&b.icon_unknown, size),
                    cfg: b.clone(),
                })
                .collect();
        }
        unsafe {
            let _ = SetWindowPos(
                self.bar,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            let t = self.edge().strip(self.mon.into(), 1);
            let _ =
                SetWindowPos(self.trigger, None, t.left, t.top, t.width(), t.height(), SWP_NOACTIVATE | SWP_NOZORDER);
        }
        self.space_changed();
    }

    // -------------------------------------------------- staying on screen

    /// Something changed what space the bar needs, or what Windows keeps.
    pub fn space_changed(&mut self) {
        self.space_tries = 0;
        unsafe { SetTimer(Some(self.bar), TIMER_SPACE, SPACE_MS, None) };
    }

    /// Windows says that its taskbar or another program's bar changed.
    pub fn space_notice(&mut self) {
        if self.space_notices.1.elapsed() > std::time::Duration::from_secs(60) {
            self.space_notices = (0, std::time::Instant::now());
        }
        self.space_notices.0 += 1;
        match self.space_notices.0.cmp(&SPACE_NOTICES) {
            std::cmp::Ordering::Less => self.space_changed(),
            std::cmp::Ordering::Equal => {
                self.log.info("the space for taskbars keeps changing (another program?); leaving it for a minute")
            }
            std::cmp::Ordering::Greater => {}
        }
    }

    /// `TIMER_SPACE`: have Windows keep the space the settings call for.
    fn sync_space(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.bar), TIMER_SPACE);
        }
        // Without the guardian, Windows' own taskbar is on screen and keeps
        // its own space.
        if !self.hiding_native {
            return;
        }
        // What follows asks Explorer and waits for it.
        if native::primary().is_some_and(|h| unsafe { IsHungAppWindow(h) }.as_bool()) {
            self.space_hung += 1;
            if self.space_hung <= HUNG_TRIES {
                unsafe { SetTimer(Some(self.bar), TIMER_SPACE, HUNG_MS, None) };
            }
            return;
        }
        self.space_hung = 0;
        match space::borrow() {
            Ok(true) => {
                self.log.info("Windows' taskbar was set to always show; set to hide automatically while NimbleBar runs")
            }
            Ok(false) => {}
            Err(e) => self.log.error(format!("Windows still keeps space for its own taskbar: {e}")),
        }
        if self.cfg.stay_on_screen {
            let first = !self.reserved;
            self.reserved = true;
            let mut ok = space::reserve(self.bar, &self.mon, self.edge(), self.bar_h());
            ok &= self.sec_reserve();
            self.space_tries += 1;
            if !ok && self.space_tries < SPACE_TRIES {
                unsafe { SetTimer(Some(self.bar), TIMER_SPACE, SPACE_MS, None) };
            } else if !ok {
                self.log.info(
                    "Windows keeps a different space at the bar's edge than the bar's height (another program's bar?)",
                );
            } else if first {
                self.log.info("the bar stays on screen; Windows keeps its space free");
            }
        } else if self.reserved {
            self.reserved = false;
            space::unregister(self.bar);
            space::register(self.bar);
            self.sec_unreserve();
        }
        self.check_filled();
    }

    /// Whether a program fills a screen the bar would stay on: the bar gives
    /// way to it, and comes back after.
    pub fn check_filled(&mut self) {
        if !self.cfg.stay_on_screen {
            return;
        }
        let covered = space::filled(&self.mon);
        if covered != self.policy.covered {
            self.policy.covered = covered;
            let exclusive = covered && exclusive_fullscreen();
            self.log.trace(format!("a program fills the screen: {covered} (exclusive: {exclusive})"));
            if covered && self.flyout.is_open() && (exclusive || !self.policy.reveal_over_borderless) {
                self.close_panel();
            }
            self.apply(if covered { Event::FullscreenEntered { exclusive } } else { Event::FullscreenLeft });
        }
        self.sec_check_filled();
    }

    fn set_stay(&mut self, on: bool) {
        if self.policy.stay == on {
            return;
        }
        self.policy.stay = on;
        self.policy.covered = false;
        self.apply(if on {
            Event::FullscreenLeft
        } else {
            Event::MouseLeave { above_or_off: !self.cursor_over_bar() }
        });
        self.sec_set_stay(on);
        self.space_changed();
    }

    // ------------------------------------------------------------ startup

    pub fn start(&mut self) {
        for w in &self.cfg.warnings {
            self.log.error(format!("nimblebar.ini: {w}"));
        }
        match guard::start() {
            Ok(child) => {
                self.guard_ok = true;
                guard::watch(child);
            }
            Err(e) => self.log.error(format!(
                "guardian not running ({e}); the native taskbar stays visible and the tray stays with Explorer"
            )),
        }
        space::register(self.bar);
        self.take_native();
        self.start_ha();
        self.tasks.start(self.bar, self.app_icon_px());
        self.audio = Some(audio::start());
        self.wifi = Some(super::wifi::start());
        super::net::start();
        self.power_changed();
        self.update_lang();
        self.start_optional_workers();
        let battery = super::battery::start(self.cfg.battery_scripts.clone());
        battery.scan();
        self.battery = Some(battery);

        super::native_pins::start();
        super::icon_folder::start();
        super::winkey::start(self.cfg.own_start, self.cfg.win_numbers);
        self.sec_build();
        if self.cfg.own_start {
            super::start::refresh_apps();
        }
        self.radio_handle = Some(radios::start(self.log.clone()));
        self.bt = Some(bt::start());
        if self.guard_ok {
            tray::take_over(self.hinst, &self.log);
        }
        self.arm_clock();
        self.relayout();
        self.set_state(State::Hidden);
        // Up at once if it stays on screen.
        self.apply(Event::FullscreenLeft);
        // The front window changing tells us when Task View opens and closes,
        // and when our own settings window comes and goes (so own windows
        // aren't skipped).
        self.fg_hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(super::on_foreground_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        self.log.info(format!("started: {}", self.log.run()));
    }

    pub fn shutdown(&mut self) {
        self.secondaries.clear();
        if !self.fg_hook.is_invalid() {
            unsafe {
                let _ = UnhookWinEvent(self.fg_hook);
            }
            self.fg_hook = HWINEVENTHOOK::default();
        }
        tray::release();
        space::unregister(self.bar);
        self.release_native();
        self.tasks.stop();
        self.log.info("stopped");
    }

    fn take_native(&mut self) {
        if !self.guard_ok {
            return;
        }
        let Some(primary) = native::primary() else {
            self.log.error("no Explorer taskbar found to hide");
            return;
        };
        self.explorer_tray = hval(primary);
        tray::set_explorer_tray(self.explorer_tray);
        native::hide_all();
        self.hiding_native = true;
        self.space_changed();
        self.unhook_show();
        let pid = native::pid_of(primary);
        self.show_hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_SHOW,
                None,
                Some(super::on_show_event),
                pid,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
    }

    fn unhook_show(&mut self) {
        if !self.show_hook.is_invalid() {
            unsafe {
                let _ = UnhookWinEvent(self.show_hook);
            }
            self.show_hook = HWINEVENTHOOK::default();
        }
    }

    /// What window gets the mouse over the bar? If it isn't the bar, clicks
    /// can't reach it. Log what's in the way, and if it's one of Explorer's
    /// own (an invisible part of the hidden taskbar), hide it too.
    fn check_covered(&mut self) {
        let br = self.bar_rect();
        let (edge, h) = (self.edge(), self.bar_h());
        let len = edge.length(br.into());
        let explorer_pid = native::primary().map(native::pid_of).unwrap_or(0);
        let mut covered = false;
        for frac in [1, 3, 5, 7] {
            let at = edge.rect(len * frac / 8, 1, h / 2, h / 2 + 1);
            let p = POINT { x: br.left + at.left, y: br.top + at.top };
            let top = unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) };
            if top == self.bar || top.is_invalid() {
                continue;
            }
            covered = true;
            let pid = native::pid_of(top);
            let mut rc = RECT::default();
            unsafe {
                let _ = GetWindowRect(top, &mut rc);
            }
            let ex = unsafe { GetWindowLongPtrW(top, GWL_EXSTYLE) } as u32;
            let exe = super::tasks::exe_of_pid(pid).unwrap_or_else(|| format!("pid {pid}"));
            self.log.error(format!(
                "the bar is covered at {},{} by a window of class {:?} from {} (rect {},{} to {},{}, exstyle {:#x}, ours: {})",
                p.x, p.y, native::class_of(top), exe, rc.left, rc.top, rc.right, rc.bottom, ex,
                top == self.trigger || hval(top) == self.flyout.hwnd
            ));
            if top == self.trigger || hval(top) == self.flyout.hwnd {
                continue;
            }
            if self.hiding_native && pid == explorer_pid && pid != 0 && !self.hidden_overlays.contains(&hval(top)) {
                unsafe {
                    let _ = ShowWindow(top, SW_HIDE);
                }
                self.hidden_overlays.push(hval(top));
                self.log.info("hid that Explorer window; it comes back when NimbleBar quits");
            }
        }
        if !covered && self.reveals <= 3 {
            self.log.info("checked: nothing covers the bar");
        }
        // Make sure the bar is above anything topmost that appeared since.
        unsafe {
            let _ = SetWindowPos(self.bar, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    fn release_native(&mut self) {
        for h in self.hidden_overlays.drain(..) {
            unsafe {
                if IsWindow(Some(hwnd(h))).as_bool() {
                    let _ = ShowWindow(hwnd(h), SW_SHOWNA);
                }
            }
        }
        self.unhook_show();
        if self.hiding_native {
            native::restore_all();
            self.hiding_native = false;
            if space::give_back() {
                self.log.info("Windows' taskbar is set to always show again");
            }
        }
    }

    pub fn rehide(&mut self) {
        if self.hiding_native {
            self.rehides += 1;
            if self.rehides <= 10 || self.rehides.is_power_of_two() {
                self.log.info(format!("Explorer showed its taskbar again; hiding it ({} times so far)", self.rehides));
            }
            native::hide_all();
        }
        tray::assert_topmost();
    }

    pub fn guard_lost(&mut self) {
        self.log.error("the guardian exited; giving the taskbar and the tray back to Explorer");
        self.guard_ok = false;
        tray::release();
        if self.reserved {
            // Windows' taskbar keeps its own space again.
            self.reserved = false;
            space::unregister(self.bar);
            space::register(self.bar);
            self.sec_unreserve();
        }
        self.release_native();
    }

    /// `TaskbarCreated`: Explorer restarted (or NimbleBar's own broadcast,
    /// which changes nothing and is ignored).
    pub fn taskbar_created(&mut self) {
        let now = native::primary().map(hval).unwrap_or(0);
        if now == self.explorer_tray {
            return;
        }
        self.log.info("Explorer's taskbar was recreated; taking over again");
        space::register(self.bar);
        self.take_native();
        if self.guard_ok {
            tray::retake();
        }
    }

    pub fn display_changed(&mut self) {
        let (mon, dpi) = primary_monitor();
        self.mon = mon;
        self.dpi = dpi;
        self.apply_metrics();
        self.tasks.dpi_changed(self.app_icon_px());
        self.relayout();
        self.rehide();
        // Monitors may have come or gone.
        self.sec_build();
    }

    // -------------------------------------------------------- auto-hide

    pub fn apply(&mut self, ev: Event) {
        let next = autohide::next(self.state, ev, self.policy);
        if next != self.state {
            self.set_state(next);
        }
    }

    pub fn set_state(&mut self, s: State) {
        let t0 = now_us();
        let (bar_vis, trig_vis) = autohide::visibility(s);
        let was_bar = autohide::visibility(self.state).0;
        self.state = s;
        if bar_vis && self.stale {
            self.draw();
        }
        unsafe {
            if bar_vis {
                let _ = SetWindowPos(
                    self.bar,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                let _ = ShowWindow(self.bar, SW_HIDE);
                self.tracking = false;
                self.tip_hover(None);
            }
            if trig_vis {
                let _ = SetWindowPos(
                    self.trigger,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                let _ = ShowWindow(self.trigger, SW_HIDE);
            }
        }
        if bar_vis && !was_bar {
            self.arm_leave();
            tray::assert_topmost();
            self.reveals = self.reveals.wrapping_add(1);
            self.mouse_seen = false;
            self.check_covered();
        }
        if bar_vis != was_bar {
            if self.reveals <= 5 {
                self.log.info(format!("bar {}", if bar_vis { "shown" } else { "hidden" }));
            }
            let dt = now_us() - t0;
            self.log.trace(format!("{} in {:.0} us", if bar_vis { "shown" } else { "hidden" }, dt));
        }
    }

    pub fn arm_leave(&mut self) {
        let mut tme = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.bar,
            dwHoverTime: 0,
        };
        self.tracking = unsafe { TrackMouseEvent(&mut tme) }.is_ok();
    }

    pub fn trigger_move(&mut self) {
        if self.log.tracing() {
            let waited = unsafe { GetTickCount().wrapping_sub(GetMessageTime() as u32) };
            self.log.trace(format!("trigger touched; the message waited {waited} ms in the queue"));
        }
        self.apply(Event::TriggerMouseMove);
    }

    pub fn cursor() -> (i32, i32) {
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        (p.x, p.y)
    }

    pub fn cursor_over_bar(&self) -> bool {
        let (x, y) = Self::cursor();
        pt_in(&self.bar_rect(), x, y)
    }

    pub fn mouse_leave(&mut self) {
        self.tracking = false;
        if !self.keys.on {
            self.tip_hover(None);
        }
        // Fallback when Task View couldn't be seen opening: the hold from the
        // button lasts until the mouse has come to the bar and left again.
        if let TaskViewHold::Requested { left_once, came_back } = self.taskview {
            let (x, y) = Self::cursor();
            if self.past_bar(x, y) {
                if came_back {
                    self.taskview_release();
                } else if !left_once {
                    self.taskview = TaskViewHold::Requested { left_once: true, came_back: false };
                }
            }
        }
        if self.hover.take().is_some() {
            self.repaint();
        }
        unsafe {
            let _ = KillTimer(Some(self.bar), TIMER_PEEK);
        }
        self.end_peek();
        if self.drag.is_some() || self.tray_drag.is_some() || self.task_drag.is_some() {
            return;
        }
        let (x, y) = Self::cursor();
        if self.flyout.is_open() && self.flyout.host().is_none() {
            if self.keys.on || self.flyout.contains(x, y) {
                return;
            }
            self.close_panel();
        }
        let above_or_off = self.past_bar(x, y) || !pt_in(&self.mon, x, y);
        self.apply(Event::MouseLeave { above_or_off });
        if self.state == State::Shown && !self.tracking && !self.policy.stays() {
            // The cursor is still level with the bar. Re-arm only if the bar
            // really is the window under it, and never in a tight loop.
            self.leave_streak += 1;
            let under = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
            if under == self.bar && self.leave_streak <= 3 {
                self.arm_leave();
            } else if self.leave_streak == 4 || under != self.bar {
                self.log.info(format!(
                    "mouse-leave repeated with the cursor at {x},{y} over {:?}; not re-arming",
                    native::class_of(under)
                ));
            }
        }
    }

    pub fn fullscreen(&mut self, entered: bool) {
        if self.cfg.stay_on_screen {
            // Windows doesn't say on which monitor.
            self.check_filled();
            return;
        }
        if entered {
            let exclusive = exclusive_fullscreen();
            self.log.trace(format!("fullscreen app entered (exclusive: {exclusive})"));
            if self.flyout.is_open() && (exclusive || !self.policy.reveal_over_borderless) {
                self.close_panel();
            }
            self.apply(Event::FullscreenEntered { exclusive });
        } else {
            self.log.trace("fullscreen app left");
            self.apply(Event::FullscreenLeft);
        }
    }

    // ------------------------------------------------------------ input

    pub fn hit(&self, x: i32, y: i32) -> Option<Item> {
        self.items.iter().copied().find(|i| pt_in(&i.rect, x, y))
    }

    pub fn item_rect(&self, k: Kind) -> Option<RECT> {
        self.items.iter().find(|i| i.kind == k).map(|i| i.rect)
    }

    pub fn mouse_move(&mut self, x: i32, y: i32, left_down: bool) {
        self.leave_streak = 0;
        // Pressed here and let go off the bar: that press is over.
        if !left_down {
            self.pressed = None;
        }
        if let TaskViewHold::Requested { left_once: true, came_back: false } = self.taskview {
            self.taskview = TaskViewHold::Requested { left_once: true, came_back: true };
        }
        if !self.mouse_seen {
            self.mouse_seen = true;
            if self.reveals <= 5 {
                self.log.info(format!("mouse reached the bar at {x},{y}"));
            }
        }
        if !self.tracking && self.drag.is_none() && self.tray_drag.is_none() && self.task_drag.is_none() {
            self.arm_leave();
        }
        let hover = self.hit(x, y).map(|i| i.kind).filter(|k| {
            matches!(
                k,
                Kind::Task(_)
                    | Kind::Start
                    | Kind::TaskView
                    | Kind::Ha(_)
                    | Kind::HaSetup
                    | Kind::Battery(_)
                    | Kind::TrayGroup(_)
                    | Kind::Tray(_)
                    | Kind::TrayChevron
                    | Kind::More
                    | Kind::Wifi
                    | Kind::Bluetooth
                    | Kind::Volume
                    | Kind::Clock
                    | Kind::Keyboard
                    | Kind::ShowDesktop
                    | Kind::Media(_)
                    | Kind::Output(_)
                    | Kind::Notifications
                    | Kind::PcBattery
                    | Kind::Lang
                    | Kind::Camera
                    | Kind::Mic
                    | Kind::Airplane
                    | Kind::NightLight
                    | Kind::Focus
                    | Kind::QuickSettings
                    | Kind::Update
            )
        });
        if hover != self.hover && self.drag.is_none() {
            self.hover = hover;
            self.repaint();
            if self.keys.on {
                // Nothing opens under the pointer while the keys are used.
                return;
            }
            self.preview_hover(hover);
            self.peek_hover(hover);
            self.tip_hover(match hover {
                Some(Kind::Task(i)) => Some(super::tip::On::App(i)),
                Some(Kind::Tray(i)) => Some(super::tip::On::Tray(tray::Area::Bar, i)),
                _ => None,
            });
        }
        if self.vol_drag {
            if let Some(r) = self.item_rect(Kind::VolBar) {
                let v = self.vol_bar_track(r).value_at(x, y);
                self.set_master(v);
            }
            return;
        }
        if let Some(d) = &self.drag {
            if let Some(r) = self.item_rect(Kind::Slider(d.which)) {
                let v = self.slider_track(r).value_at(x, y);
                self.drag_to(v);
            }
            return;
        }
        if self.tray_drag.is_some() {
            self.tray_drag_move();
            return;
        }
        if self.task_drag.is_some() {
            self.task_drag_move(self.edge().along(x, y));
            return;
        }
        if !self.keys.on {
            self.hover_switch(x, y);
        }
    }

    /// The panel a button opens on hover, if any. Previews and a light's
    /// sliders have settings of their own; the other panels share one. The
    /// "more" button is among the apps, so crossing them would open it: it
    /// takes a click.
    pub(super) fn hover_panel(&self, k: Kind) -> Option<Panel> {
        let on = match k {
            Kind::More => false,
            Kind::Task(_) => true,
            Kind::Ha(i) => self.buttons.get(i).is_some_and(|b| b.cfg.hover_sliders),
            _ => self.cfg.panels_on_hover,
        };
        if on {
            self.panel_of(k)
        } else {
            None
        }
    }

    /// The panel a click on a button opens and closes. Where hovering opens
    /// it, a click on the volume or a battery does something else.
    fn click_panel(&self, k: Kind) -> Option<Panel> {
        match k {
            Kind::Clock
            | Kind::QuickSettings
            | Kind::TrayChevron
            | Kind::TrayGroup(_)
            | Kind::Wifi
            | Kind::Bluetooth => self.panel_of(k),
            Kind::Volume | Kind::Battery(_) | Kind::PcBattery if !self.cfg.panels_on_hover => self.panel_of(k),
            _ => None,
        }
    }

    /// Hover panels follow the pointer at once (no wait
    /// when moving from one to the next). An open panel stays while the
    /// pointer is on a button without one, and closes in `mouse_leave` once
    /// the pointer is on neither the bar nor the panel. With the dead zone
    /// on, clipping the top corner of the button beside the open panel's
    /// own leaves the panel open (`crate::dead_zone`).
    fn hover_switch(&mut self, x: i32, y: i32) {
        let busy = self.task_drag.is_some()
            || self.tray_drag.is_some()
            || self.pressed.is_some()
            || self.flyout.dragging()
            || self.flyout.typing();
        if busy || !matches!(self.state, State::Shown | State::Held) {
            return;
        }
        let Some(item) = self.hit(x, y) else { return };
        let open = self.flyout.panel();
        let Some(p) = self.hover_panel(item.kind) else {
            // A mouse's or phone's battery says no more than the bar does.
            if self.cfg.panels_on_hover
                && matches!(item.kind, Kind::Battery(_))
                && matches!(open, Some(Panel::Battery(_)))
            {
                self.close_panel();
            }
            return;
        };
        match open {
            Some(o) if o == p => {}
            // With nothing open, previews wait `preview_delay` (`preview_hover`).
            None if matches!(p, Panel::Preview(_)) => {}
            None => self.open_panel(p),
            Some(_) if self.in_dead_zone(item, x, y) => {}
            Some(_) => self.open_panel(p),
        }
    }

    /// The dead zone's radius in bar pixels.
    pub fn dead_zone_px(&self) -> i32 {
        self.bpx(self.cfg.sliders.get(crate::config::DEAD_ZONE_SIZE) as i32)
    }

    /// A bar rectangle in the bar's inner coordinates, which the dead zone
    /// is worked out in.
    fn inner(&self, r: RECT) -> crate::edge::Rect {
        self.edge().to_inner(self.bar_h(), r.into())
    }

    /// The corner on the panels' side of `item` that faces `anchor` when `item` is right
    /// beside it (no button between, and no further apart than one button).
    fn facing_corner(&self, item: RECT, anchor: RECT) -> Option<crate::dead_zone::Corner> {
        use crate::dead_zone::Corner;
        let (item, anchor) = (self.inner(item), self.inner(anchor));
        let gap_max = self.bpx(ITEM_W);
        let (corner, lo, hi) = if item.right <= anchor.left {
            (Corner::TopRight, item.right, anchor.left)
        } else if item.left >= anchor.right {
            (Corner::TopLeft, anchor.right, item.left)
        } else {
            return None;
        };
        if hi - lo > gap_max {
            return None;
        }
        let between = self.items.iter().any(|o| {
            let (from, to) = self.edge().span(o.rect.into());
            from >= lo && to <= hi && to > from
        });
        (!between).then_some(corner)
    }

    fn in_dead_zone(&self, item: Item, x: i32, y: i32) -> bool {
        if !self.cfg.dead_zone {
            return false;
        }
        let Some(open) = self.flyout.panel() else { return false };
        let Some(a) = self.item_rect(super::flyout::anchor(open)) else { return false };
        let Some(corner) = self.facing_corner(item.rect, a) else { return false };
        let (x, y) = self.edge().point_to_inner(self.bar_h(), x, y);
        crate::dead_zone::contains(self.inner(item.rect), corner, self.dead_zone_px(), x, y)
    }

    /// Every dead zone a hover button could have, for the developer
    /// overlay (`show_dead_zones`): the facing corner beside each
    /// neighbour, in inner coordinates.
    pub fn dead_zone_outlines(&self) -> Vec<(crate::edge::Rect, crate::dead_zone::Corner)> {
        let mut v = Vec::new();
        for it in &self.items {
            if self.hover_panel(it.kind).is_none() {
                continue;
            }
            for o in &self.items {
                // Only beside a button that opens a panel can the zone matter.
                let opens =
                    self.hover_panel(o.kind).is_some() || self.click_panel(o.kind).is_some() || o.kind == Kind::More;
                if o.kind == it.kind || !opens {
                    continue;
                }
                if let Some(c) = self.facing_corner(it.rect, o.rect) {
                    let zone = (self.inner(it.rect), c);
                    if !v.contains(&zone) {
                        v.push(zone);
                    }
                }
            }
        }
        v
    }

    /// A press anywhere on the bar but the open panel's own button puts the
    /// panel away: it stays open while the pointer crosses the bar, not
    /// once the user has moved on to something else there.
    pub fn press_on_bar(&mut self, x: i32, y: i32) {
        self.keys_drop();
        self.tip_hide();
        if self.flyout.is_open() && !self.flyout.dragging() && !self.over_anchor(x, y) {
            self.close_panel();
        }
    }

    /// Desktop peek: arm the wait on the Show Desktop strip, end the peek
    /// anywhere else.
    fn peek_hover(&mut self, hover: Option<Kind>) {
        unsafe {
            let _ = KillTimer(Some(self.bar), TIMER_PEEK);
        }
        if hover == Some(Kind::ShowDesktop) && self.cfg.desktop_peek {
            unsafe { SetTimer(Some(self.bar), TIMER_PEEK, PEEK_MS, None) };
        } else {
            self.end_peek();
        }
    }

    fn end_peek(&mut self) {
        if self.peeking {
            self.peeking = false;
            super::peek::set(false, self.bar);
        }
    }

    /// Window previews follow the hover: after `preview_delay` on an app
    /// button when no panel is open; when one is, at once
    /// (`hover_switch`). Like any panel they stay while the pointer is on
    /// the bar.
    fn preview_hover(&mut self, hover: Option<Kind>) {
        use super::flyout::Panel;
        unsafe {
            let _ = KillTimer(Some(self.bar), TIMER_PREVIEW);
        }
        let busy = self.task_drag.is_some() || self.tray_drag.is_some() || self.pressed.is_some();
        let Some(Kind::Task(i)) = hover else { return };
        if !self.cfg.previews
            || busy
            || self.tasks.windows_of(i).is_empty()
            || self.flyout.panel() == Some(Panel::Preview(i))
        {
            return;
        }
        if self.flyout.is_open() {
            return;
        }
        let ms = self.cfg.preview_delay;
        if ms == 0 {
            self.open_panel(Panel::Preview(i));
        } else {
            unsafe { SetTimer(Some(self.bar), TIMER_PREVIEW, ms, None) };
        }
    }

    pub fn button_down(&mut self, x: i32, y: i32) {
        let item = self.hit(x, y);
        // A click puts the previews away, as on Windows, and cancels panels
        // about to open on hover.
        unsafe {
            let _ = KillTimer(Some(self.bar), TIMER_PREVIEW);
            let _ = KillTimer(Some(self.bar), TIMER_VOLUME);
        }
        self.press_on_bar(x, y);
        if item.map(|i| i.kind) != Some(Kind::Start) {
            self.leave_start();
        }
        if matches!(self.flyout.panel(), Some(super::flyout::Panel::Preview(_))) {
            self.close_panel();
        }
        // Logged so a click that seems to do nothing can be traced.
        self.log.info(format!("press at {x},{y} on {:?}", item.map(|i| i.kind)));
        self.pressed = item.map(|i| i.kind);
        match item {
            Some(Item { kind: Kind::VolBar, rect }) => {
                self.vol_drag = true;
                unsafe { SetCapture(self.bar) };
                let v = self.vol_bar_track(rect).value_at(x, y);
                self.set_master(v);
            }
            Some(Item { kind: Kind::Slider(which), rect }) => {
                let v = self.slider_track(rect).value_at(x, y);
                self.drag = Some(Drag { which, value: v, last_sent: None, timer: false });
                unsafe { SetCapture(self.bar) };
                self.apply(Event::FlyoutOpened);
                self.drag_to(v);
            }
            Some(Item { kind: Kind::Task(i), .. }) => {
                if let Some(key) = self.tasks.slot_key(i) {
                    self.task_drag =
                        Some(TaskDrag { index: i, sep: false, key, start: Self::cursor(), active: false, drop: None });
                    unsafe { SetCapture(self.bar) };
                }
            }
            Some(Item { kind: Kind::Sep(j), .. }) if self.cfg.drag_rearrange => {
                if let Some((key, _)) = self.seps.get(j).cloned() {
                    self.task_drag =
                        Some(TaskDrag { index: j, sep: true, key, start: Self::cursor(), active: false, drop: None });
                    unsafe { SetCapture(self.bar) };
                }
            }
            Some(Item { kind: Kind::Tray(i), .. }) => {
                if let Some(key) = tray::key(tray::Area::Bar, i) {
                    self.tray_drag = Some(TrayDrag::new(tray::Area::Bar, i, key, Self::cursor()));
                    unsafe { SetCapture(self.bar) };
                }
            }
            _ => {}
        }
    }

    pub fn button_up(&mut self, x: i32, y: i32) {
        // Taken before anything returns: while it's set, nothing opens on
        // hover.
        let pressed = self.pressed.take();
        if self.vol_drag {
            self.vol_drag = false;
            unsafe {
                let _ = ReleaseCapture();
            }
            return;
        }
        if self.drag.is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
            self.end_drag();
            return;
        }
        if self.tray_drag.is_some() {
            self.tray_drag_end();
            return;
        }
        if self.task_drag.is_some() {
            self.task_drag_end();
            return;
        }
        let Some(item) = self.hit(x, y) else { return };
        if pressed != Some(item.kind) {
            self.log.info(format!("release at {x},{y} on {:?}, pressed on {:?}: ignored", item.kind, pressed));
            return;
        }
        self.log.info(format!("click on {:?}", item.kind));
        // The pointer has already opened it: a click out of habit mustn't
        // close it again.
        if self.flyout.is_open()
            && self.hover_panel(item.kind) == self.flyout.panel()
            && self.click_panel(item.kind).is_some()
        {
            return;
        }
        self.press_kind(item.kind);
    }

    /// What a click on a part of the bar does, however it was made.
    pub fn press_kind(&mut self, kind: Kind) {
        if let Some(p) = self.click_panel(kind) {
            return self.toggle_panel(p);
        }
        match kind {
            Kind::Start => self.press_start(),
            Kind::TaskView => {
                self.taskview_hold(TaskViewHold::Requested { left_once: false, came_back: false });
                send_keys(&[VK_LWIN, VK_TAB]);
            }
            // `click_panel` has these.
            Kind::Clock
            | Kind::QuickSettings
            | Kind::TrayChevron
            | Kind::TrayGroup(_)
            | Kind::Wifi
            | Kind::Bluetooth => {}
            Kind::Battery(i) => {
                // The phone isn't a Bluetooth device here: nothing to open.
                let low = crate::battery::low(&self.batteries, self.cfg.battery_threshold);
                if low.get(i).is_some_and(|b| b.kind != crate::battery::Kind::Phone) {
                    self.tasks.launch("ms-settings:bluetooth");
                }
            }
            Kind::Sep(_) => {}
            Kind::ShowDesktop => {
                // A click during a peek keeps the desktop, as on Windows.
                self.end_peek();
                self.toggle_desktop();
            }
            Kind::Keyboard => super::keyboard::toggle(),
            Kind::Media(n) => {
                if let Some(m) = &self.media {
                    use super::media::Cmd;
                    m.send(match n {
                        0 => Cmd::Prev,
                        1 => Cmd::PlayPause,
                        _ => Cmd::Next,
                    });
                }
            }
            Kind::VolBar | Kind::Live(_) => {}
            Kind::Notifications => send_keys(&[VK_LWIN, VIRTUAL_KEY(b'N' as u16)]),
            Kind::PcBattery => self.tasks.launch("ms-settings:batterysaver"),
            // Windows' own language switcher, as its taskbar button opens.
            Kind::Lang => send_keys(&[VK_LWIN, VK_SPACE]),
            Kind::Camera => self.tasks.launch("ms-settings:privacy-webcam"),
            Kind::Mic => self.tasks.launch("ms-settings:privacy-microphone"),
            Kind::Airplane => {
                self.toggle_airplane();
                self.repaint();
            }
            Kind::NightLight => self.toggle_quiet(What::NightLight),
            Kind::Focus => self.toggle_quiet(What::DoNotDisturb),
            // Posted: the window isn't made while the app is borrowed.
            Kind::Update => post_box::<Box<dyn FnOnce() + Send>>(WM_APP_RUN, Box::new(super::open_updates)),
            Kind::Output(n) => {
                if let Some((t, _)) = self.switcher().get(n).copied() {
                    self.choose_output(t);
                }
            }
            Kind::Ha(i) => self.ha_toggle(i),
            // Opened from a posted message so the window isn't made while
            // the app is borrowed.
            Kind::HaSetup => post(WM_APP_OPEN_SETTINGS),
            Kind::Task(i) => self.click_task(i),
            Kind::Tray(i) => tray::click(tray::Area::Bar, i, tray::Click::Left),
            Kind::More => self.toggle_apps(None),
            Kind::Volume => {
                if let Some(a) = &self.audio {
                    a.toggle_mute(audio::MASTER);
                }
            }
            Kind::Slider(_) => {}
        }
    }

    pub fn double_click(&mut self, x: i32, y: i32) {
        match self.hit(x, y).map(|i| i.kind) {
            Some(Kind::Tray(i)) => {
                self.pressed = None;
                tray::click(tray::Area::Bar, i, tray::Click::Double);
            }
            _ => self.button_down(x, y),
        }
    }

    /// Right button released: which menu the caller should open.
    pub fn right_up(&mut self, x: i32, y: i32) -> MenuRequest {
        let kind = self.hit(x, y).map(|i| i.kind);
        self.log.info(format!("right-click at {x},{y} on {kind:?}"));
        self.menu_for(kind)
    }

    /// The menu of a part of the bar, or what a right-click does there
    /// instead.
    pub fn menu_for(&mut self, kind: Option<Kind>) -> MenuRequest {
        match kind {
            Some(Kind::Tray(i)) => MenuRequest::Tray(tray::Area::Bar, i),
            Some(Kind::Task(i)) => MenuRequest::App(i),
            Some(Kind::Sep(j)) => MenuRequest::Sep(j),
            Some(Kind::Output(n)) => match self.switcher().get(n) {
                Some((t, _)) => MenuRequest::Output(*t),
                None => MenuRequest::None,
            },
            Some(Kind::Bluetooth) => {
                self.tasks.launch("ms-settings:bluetooth");
                MenuRequest::None
            }
            Some(Kind::Wifi) => {
                self.tasks.launch(self.net_page());
                MenuRequest::None
            }
            Some(k @ (Kind::NightLight | Kind::Focus)) => {
                self.tasks.launch(if k == Kind::Focus { What::DoNotDisturb } else { What::NightLight }.page());
                MenuRequest::None
            }
            Some(Kind::Volume) => {
                self.tasks.launch("ms-settings:apps-volume");
                MenuRequest::None
            }
            // A Home Assistant button with `sliders = light.x`: that light's
            // brightness and colour temperature.
            Some(Kind::Ha(i)) if self.buttons.get(i).is_some_and(|b| b.cfg.sliders.is_some()) => {
                self.toggle_panel(super::flyout::Panel::Light(i));
                MenuRequest::None
            }
            _ => MenuRequest::Bar,
        }
    }

    /// The apps behind the "more" button, by their index in `tasks`.
    pub fn apps_behind(&self) -> Vec<usize> {
        self.split
            .hidden
            .iter()
            .filter_map(|&i| if let Some(Kind::Task(t)) = self.row.get(i) { Some(*t) } else { None })
            .collect()
    }

    // ------------------------------------------------- app drag and drop

    /// The rects of the row's app buttons, spacers and dividers, in order
    /// along the bar, leaving out `except`.
    pub fn row_rects(&self, except: Option<Kind>) -> Vec<RECT> {
        let mut v: Vec<RECT> = self
            .items
            .iter()
            .filter(|it| matches!(it.kind, Kind::Task(_) | Kind::Sep(_)) && Some(it.kind) != except)
            .map(|it| it.rect)
            .collect();
        v.sort_by_key(|r| self.edge().span((*r).into()).0);
        v
    }

    /// The pointer, `at` along the bar, moved with an app button.
    fn task_drag_move(&mut self, at: i32) {
        let (cx, cy) = Self::cursor();
        let threshold = self.px(5);
        // Locked (`drag_rearrange = 0`): a press is only ever a click.
        let locked = !self.cfg.drag_rearrange;
        let Some(d) = &mut self.task_drag else { return };
        if !d.active {
            if locked || (cx - d.start.0).abs() + (cy - d.start.1).abs() < threshold {
                return;
            }
            d.active = true;
            self.apply(Event::FlyoutOpened);
        }
        let dragged = self.task_drag.as_ref().map(|d| d.kind()).unwrap_or(Kind::Task(0));
        // Its place among the app buttons, spacers and dividers shown.
        let idx = self.row_rects(Some(dragged)).into_iter().filter(|r| self.before(*r, at)).count();
        if let Some(d) = &mut self.task_drag {
            d.drop = Some(idx);
        }
        self.repaint();
    }

    /// Whether `at` along the bar is past the middle of `r`.
    fn before(&self, r: RECT, at: i32) -> bool {
        let (from, to) = self.edge().span(r.into());
        (from + to) / 2 < at
    }

    fn task_drag_end(&mut self) {
        let Some(d) = self.task_drag.take() else { return };
        unsafe {
            let _ = ReleaseCapture();
        }
        if !d.active {
            // No movement: a plain click.
            if !d.sep {
                // Where it is now: an app may have come or gone since.
                let Some(i) = self.tasks.index_of(&d.key) else { return };
                self.log.info(format!("click on {:?}", Kind::Task(i)));
                self.click_task(i);
            }
            return;
        }
        if let Some(slot) = d.drop {
            // In the whole row, with the ones there's no room to show, and
            // where it is now.
            let kind = if d.sep { Some(d.kind()) } else { self.tasks.index_of(&d.key).map(Kind::Task) };
            if let Some(from) = self.row.iter().position(|k| Some(*k) == kind) {
                self.tasks.move_in_row(&d.key, crate::overflow::drop_index(&self.split, from, slot));
            }
        }
        self.relayout();
        self.hold(false);
    }

    /// Move an app button, spacer or divider one place along the bar, as
    /// dropping it there does. False if there is nowhere to go.
    pub fn step_in_row(&mut self, kind: Kind, back: bool) -> bool {
        if !self.cfg.drag_rearrange {
            return false;
        }
        let (key, sep) = match kind {
            Kind::Task(i) => (self.tasks.slot_key(i), false),
            Kind::Sep(j) => (self.seps.get(j).map(|s| s.0.clone()), true),
            _ => return false,
        };
        // Which one it is of the row's shown on the bar.
        let edge = self.edge();
        let mut shown: Vec<Item> =
            self.items.iter().filter(|it| matches!(it.kind, Kind::Task(_) | Kind::Sep(_))).copied().collect();
        shown.sort_by_key(|it| edge.span(it.rect.into()).0);
        let (Some(key), Some(from), Some(at)) =
            (key, self.row.iter().position(|k| *k == kind), shown.iter().position(|it| it.kind == kind))
        else {
            return false;
        };
        let Some(slot) = (if back { at.checked_sub(1) } else { Some(at + 1).filter(|s| *s < shown.len()) }) else {
            return false;
        };
        let to = crate::overflow::drop_index(&self.split, from, slot);
        if to == from {
            return false;
        }
        if sep && !self.split.hidden.is_empty() {
            // After the last app that is on the bar in its turn it would no
            // longer show, and the keys would lose it.
            let mut after = self
                .split
                .shown
                .iter()
                .filter(|&&i| i != from && Some(i) != self.split.pulled && matches!(self.row[i], Kind::Task(_)));
            if !after.any(|&i| i - (from < i) as usize >= to) {
                return false;
            }
        }
        self.tasks.move_in_row(&key, to);
        true
    }

    pub fn middle_up(&mut self, x: i32, y: i32) {
        match self.hit(x, y).map(|i| i.kind) {
            Some(Kind::Task(i)) => self.tasks.middle_click(i, self.cfg.app_middle_click),
            // Middle-click on Wi-Fi turns it on or off, as a click used to.
            Some(Kind::Wifi) => self.toggle_radio(radios::Which::Wifi),
            _ => {}
        }
    }

    /// The wheel over app button `i`, on any bar or in the "more" panel: the
    /// app's volume, or its next window (`app_wheel`).
    pub fn app_wheel(&mut self, i: usize, delta: i32) {
        if self.cfg.app_wheel.switches(unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0) {
            let front = unsafe { GetForegroundWindow() };
            if let Some(h) = crate::config::next_window(&self.tasks.windows_of(i), hval(front), delta) {
                self.tasks.show_window(h);
            }
        } else if let Some(a) = &self.audio {
            for exe in self.tasks.exes(i) {
                a.adjust_app(&exe, delta as f64 / 120.0 * 0.02);
            }
        }
    }

    pub fn wheel(&mut self, x: i32, y: i32, delta: i32) {
        let Some(item) = self.hit(x, y) else { return };
        match item.kind {
            Kind::Task(i) => self.app_wheel(i, delta),
            Kind::Volume | Kind::VolBar | Kind::Media(_) => {
                if let Some(a) = &self.audio {
                    a.adjust(audio::MASTER, delta as f64 / 120.0 * 0.02);
                }
            }
            Kind::Slider(which) => {
                let cur = self.light_value(which).unwrap_or(0.5);
                let v = slider::wheel(cur, delta, 0.05);
                self.send_light(which, v);
            }
            Kind::Ha(i) if Some(&self.buttons[i].cfg.entity) == self.main_light.as_ref() => {
                let cur = self.light_value(LightSlider::Brightness).unwrap_or(0.0);
                self.send_light(LightSlider::Brightness, slider::wheel(cur, delta, 0.05));
            }
            _ => {}
        }
    }

    // ------------------------------------------------- tray drag and drop

    fn tray_zone_screen(&self) -> RECT {
        let br = self.bar_rect();
        crate::edge::Rect::from(self.tray_zone).offset(br.left, br.top).into()
    }

    fn drop_target(&self, x: i32, y: i32) -> Option<(tray::Area, usize)> {
        let d = self.tray_drag.as_ref()?;
        let br = self.bar_rect();
        if let Some(c) = self.item_rect(Kind::TrayChevron) {
            if pt_in(&c, x - br.left, y - br.top) {
                return Some((tray::Area::Overflow, usize::MAX));
            }
        }
        if pt_in(&self.tray_zone_screen(), x, y) {
            let at = self.edge().along(x - br.left, y - br.top);
            let idx = self
                .items
                .iter()
                .filter_map(|it| match it.kind {
                    Kind::Tray(i) if !(d.from == tray::Area::Bar && i == d.index) => Some(it.rect),
                    _ => None,
                })
                .filter(|r| self.before(*r, at))
                .count();
            return Some((tray::Area::Bar, idx));
        }
        if self.flyout.panel() == Some(Panel::Overflow) && self.flyout.contains(x, y) {
            let idx = self
                .flyout
                .cells_screen()
                .iter()
                .enumerate()
                .filter(|(i, _)| !(d.from == tray::Area::Overflow && *i == d.index))
                .filter(|(_, r)| {
                    (r.top + r.bottom) / 2 < y - (r.bottom - r.top) / 2
                        || ((r.top..r.bottom).contains(&y) && (r.left + r.right) / 2 < x)
                })
                .count();
            return Some((tray::Area::Overflow, idx));
        }
        None
    }

    pub fn tray_drag_move(&mut self) {
        let (x, y) = Self::cursor();
        let threshold = self.px(5);
        let locked = !self.cfg.drag_rearrange;
        let Some(d) = &mut self.tray_drag else { return };
        if !d.active {
            if locked || (x - d.start.0).abs() + (y - d.start.1).abs() < threshold {
                return;
            }
            d.active = true;
            self.apply(Event::FlyoutOpened);
            self.relayout();
        }
        let drop = self.drop_target(x, y);
        let br = self.bar_rect();
        let over_chevron =
            self.item_rect(Kind::TrayChevron).map(|c| pt_in(&c, x - br.left, y - br.top)).unwrap_or(false);
        if over_chevron && self.flyout.panel() != Some(Panel::Overflow) {
            self.open_panel(Panel::Overflow);
        }
        if let Some(d) = &mut self.tray_drag {
            d.drop = drop;
        }
        self.repaint();
        if self.flyout.panel() == Some(Panel::Overflow) {
            self.paint_flyout();
        }
    }

    pub fn tray_drag_end(&mut self) {
        let Some(d) = self.tray_drag.take() else { return };
        unsafe {
            let _ = ReleaseCapture();
        }
        if !d.active {
            // No movement: a plain click.
            if let Some(i) = tray::index_of(d.from, &d.key) {
                tray::click(d.from, i, tray::Click::Left);
            }
            return;
        }
        if let Some((area, idx)) = d.drop {
            tray::move_icon(&d.key, area, idx);
        }
        self.relayout();
        if self.flyout.is_open() {
            self.paint_flyout();
            self.flyout_check_close();
        }
        if !self.flyout.is_open() {
            self.hold(false);
        }
    }

    /// Something else took the mouse (Alt+Tab, a menu) mid-drag: end it.
    pub fn capture_lost(&mut self) {
        self.pressed = None;
        if self.drag.is_some() {
            self.end_drag();
        }
        if let Some(d) = self.task_drag.take() {
            if d.active {
                self.repaint();
                self.hold(false);
            }
        }
        if let Some(d) = self.tray_drag.take() {
            if d.active {
                self.relayout();
                if !self.flyout.is_open() {
                    self.hold(false);
                }
            }
        }
    }

    fn taskview_hold(&mut self, h: TaskViewHold) {
        let was = self.taskview;
        self.taskview = h;
        if was == TaskViewHold::Off {
            if self.state == State::Hidden {
                self.apply(Event::TriggerMouseMove);
            }
            self.apply(Event::FlyoutOpened);
        }
        // Task View is a topmost window too: get back above it.
        unsafe {
            let _ = SetWindowPos(self.bar, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    fn taskview_release(&mut self) {
        if self.taskview == TaskViewHold::Off {
            return;
        }
        self.taskview = TaskViewHold::Off;
        if !self.flyout.is_open() && self.drag.is_none() && self.tray_drag.is_none() {
            self.hold(false);
        }
    }

    /// The front window changed (`EVENT_SYSTEM_FOREGROUND`).
    pub fn foreground_changed(&mut self, h: isize) {
        let w = hwnd(h);
        if w == self.bar || w == self.trigger || h == self.flyout.hwnd || self.keys_have(w) {
            // Our own menus bring their owner to the front; that isn't the
            // user going anywhere.
            return;
        }
        // The event can be an old one: what counts is who has it now.
        let now = unsafe { GetForegroundWindow() };
        if self.keys.on
            && !now.is_invalid()
            && now != self.bar
            && now != self.trigger
            && hval(now) != self.flyout.hwnd
            && !self.keys_have(now)
        {
            self.keys_end();
        }
        self.check_filled();
        // The settings window, or a dialog it opened (colour, file).
        let settings = super::settings::hwnd_if_open();
        let start = is_start(w) || super::start::hwnd_if_open() == Some(w);
        if start != self.start_open {
            self.start_open = start;
            self.log.info(if start {
                "Start opened; holding the bar up".to_string()
            } else {
                format!("Start closed (front window is now {})", native::class_of(w))
            });
        }
        self.set_pinned(
            self.keys.on_main()
                || start
                || (settings.is_some() && settings == Some(unsafe { GetAncestor(w, GA_ROOTOWNER) })),
        );
        self.keys_release();
        if !start && !start_in_front() {
            self.start_gone();
        }
        if is_task_view(w) {
            if self.taskview != TaskViewHold::Open {
                self.log.info(format!("Task View opened ({}); holding the bar up", native::class_of(w)));
            }
            self.taskview_hold(TaskViewHold::Open);
        } else if self.taskview == TaskViewHold::Open {
            self.log.info(format!("Task View closed (front window is now {}); releasing the bar", native::class_of(w)));
            self.taskview_release();
        }
    }

    /// Keep the bar up while the settings window or Start is in front.
    pub fn set_pinned(&mut self, on: bool) {
        if self.policy.pinned == on {
            return;
        }
        self.policy.pinned = on;
        if on {
            self.hold(true);
        } else if self.drag.is_none() && self.tray_drag.is_none() && self.task_drag.is_none() {
            self.hold(false);
        }
    }

    pub fn hold(&mut self, held: bool) {
        if held {
            self.apply(Event::FlyoutOpened);
        } else if self.taskview != TaskViewHold::Off || (self.flyout.is_open() && self.flyout.host().is_none()) {
            // Task View or an open panel still holds the bar.
        } else {
            let over = self.cursor_over_bar();
            self.apply(Event::FlyoutClosed { cursor_over_bar: over });
            if over && self.state == State::Shown {
                self.arm_leave();
            }
        }
    }

    // ------------------------------------------------------------ clock

    pub fn arm_clock(&mut self) {
        let st = unsafe { GetLocalTime() };
        let ms = crate::clock::ms_until_next_minute(st.wSecond, st.wMilliseconds);
        unsafe { SetTimer(Some(self.bar), TIMER_CLOCK, ms, None) };
    }

    pub fn timer(&mut self, id: usize) {
        match id {
            TIMER_SPACE => self.sync_space(),
            TIMER_CLOCK => {
                // Tray icons left behind by apps that quit without taking
                // them out (no wakeup of its own: it rides the clock).
                let gone = tray::prune();
                if !gone.is_empty() {
                    self.log.info(format!("tray: took out icons whose app had gone: {}", gone.join(", ")));
                    self.tray_changed();
                }
                for c in tray::live_copies() {
                    self.log.info(format!("tray: {c}, all with their windows still open"));
                }
                self.finish_connect();
                self.finish_send();
                self.ticks = self.ticks.wrapping_add(1);
                self.arm_clock();
                // Stacked, a new date can need another line.
                let high = |a: &App| a.clock_stack.as_ref().map(|c| c.height());
                let was = high(self);
                self.stack_clock();
                if high(self) == was {
                    self.repaint();
                } else {
                    self.relayout();
                }
                // Hue has no events: read its lights each minute, on this
                // tick, so a change made in the Hue app shows soon.
                if let Some(h) = self.ha.as_ref().and_then(|h| h.hue.as_ref()) {
                    h.refresh();
                }
                // Nothing unless it's turned on, and then once a day.
                super::update::daily(self.cfg.check_updates);
                if self.ticks.is_multiple_of(5) {
                    if let Some(h) = self.ha.as_ref().and_then(|h| h.ha.as_ref()) {
                        h.ping();
                    }
                    if let Some(b) = &self.battery {
                        b.scan();
                    }
                }
            }
            TIMER_PREVIEW => {
                unsafe {
                    let _ = KillTimer(Some(self.bar), TIMER_PREVIEW);
                }
                if self.flyout.panel() == Some(Panel::Apps) {
                    self.apps_preview_due();
                } else if let Some(Kind::Task(i)) = self.hover {
                    let busy = self.task_drag.is_some() || self.tray_drag.is_some() || self.pressed.is_some();
                    let p = super::flyout::Panel::Preview(i);
                    if !busy && self.flyout.panel() != Some(p) && !self.tasks.windows_of(i).is_empty() {
                        self.open_panel(p);
                    }
                }
            }
            TIMER_LAUNCH => self.launch_tick(),
            super::tip::TIMER_TIP => self.tip_due(),
            TIMER_METER => {
                if self.flyout.panel() == Some(Panel::Volume) {
                    if let Some(a) = &self.audio {
                        a.peaks();
                    }
                } else {
                    unsafe {
                        let _ = KillTimer(Some(self.bar), TIMER_METER);
                    }
                    self.levels.clear();
                }
            }
            TIMER_WARM => {
                unsafe {
                    let _ = KillTimer(Some(self.bar), TIMER_WARM);
                }
                if self.stale {
                    self.draw();
                }
            }
            TIMER_START => self.start_gone(),
            TIMER_PEEK => {
                unsafe {
                    let _ = KillTimer(Some(self.bar), TIMER_PEEK);
                }
                if self.hover == Some(Kind::ShowDesktop) && !self.peeking {
                    self.peeking = true;
                    super::peek::set(true, self.bar);
                }
            }
            TIMER_VOLUME => {
                unsafe {
                    let _ = KillTimer(Some(self.bar), TIMER_VOLUME);
                }
                let busy = self.task_drag.is_some() || self.tray_drag.is_some() || self.pressed.is_some();
                if self.hover == Some(Kind::Volume) && !busy && matches!(self.state, State::Shown | State::Held) {
                    self.open_panel(super::flyout::Panel::Volume);
                }
            }
            TIMER_FLASH => {
                unsafe {
                    let _ = KillTimer(Some(self.bar), TIMER_FLASH);
                }
                self.flash = None;
                self.repaint();
            }
            TIMER_DRAG => {
                let send = self.drag.as_ref().map(|d| slider::worth_sending(d.last_sent, d.value)).unwrap_or(false);
                if send {
                    self.send_drag();
                } else {
                    unsafe {
                        let _ = KillTimer(Some(self.bar), TIMER_DRAG);
                    }
                    if let Some(d) = &mut self.drag {
                        d.timer = false;
                    }
                }
            }
            _ => {}
        }
    }

    // ----------------------------------------------------- Home Assistant

    fn start_ha(&mut self) {
        // Nothing runs for Home Assistant unless it's set up: no thread, no
        // timer, no connection. A build without the feature has none of it.
        if !cfg!(feature = "home-assistant") {
            return;
        }
        let Some(cfg) = self.cfg.ha.clone() else { return };
        let mut handle = crate::smart::Handle::default();
        if cfg!(feature = "hue") {
            if let Some(h) = &cfg.hue {
                match std::fs::read_to_string(&h.key_file) {
                    Ok(k) if !k.trim().is_empty() => {
                        handle.hue = Some(crate::hue_client::start(
                            h.bridge.clone(),
                            k.trim().to_string(),
                            Arc::new(|u| post_box(WM_APP_HUE, u)),
                        ));
                        self.log.info(format!("Hue: bridge at {}", h.bridge));
                    }
                    _ => self.log.error(format!(
                        "Hue key file {} is missing or empty; pair the bridge again in settings",
                        h.key_file.display()
                    )),
                }
            }
        }
        if let Some(ha) = self.start_home_assistant(&cfg) {
            handle.ha = Some(ha);
        }
        if !handle.is_empty() {
            self.ha = Some(handle);
        }
    }

    fn start_home_assistant(&mut self, cfg: &crate::config::HaConfig) -> Option<ha_client::Handle> {
        if cfg.url.is_empty() {
            return None;
        }
        let url = match crate::ws::parse_url(&cfg.url) {
            Ok(u) => u,
            Err(e) => {
                self.log.error(format!("Home Assistant: {e}"));
                return None;
            }
        };
        let token = match std::fs::read_to_string(&cfg.token_file) {
            Ok(t) => t.trim().to_string(),
            Err(e) => {
                self.log.error(format!("Home Assistant token file {}: {e}", cfg.token_file.display()));
                return None;
            }
        };
        let mut entities: Vec<String> = cfg.buttons.iter().map(|b| b.entity.clone()).collect();
        // The lights the main sliders and the right-click sliders drive, so
        // their current values are known before a slider is touched.
        let lights = cfg.main_light.iter().cloned().chain(cfg.buttons.iter().filter_map(|b| b.sliders.clone()));
        for l in lights {
            if !entities.contains(&l) {
                entities.push(l);
            }
        }
        // The phone's level, whether it's charging, and whether it's home.
        let phone = cfg
            .phone_battery
            .iter()
            .cloned()
            .chain(cfg.phone_battery.as_deref().and_then(crate::battery::phone_state_entity))
            .chain(cfg.phone_home.clone());
        for p in phone {
            if !entities.contains(&p) {
                entities.push(p);
            }
        }
        // The live icons' sensors.
        for e in self.cfg.live_icons.iter().flat_map(|l| l.entities()) {
            if !entities.contains(&e) {
                entities.push(e);
            }
        }
        // Only Home Assistant's own entities; Hue's are read from the bridge.
        entities.retain(|e| crate::smart::source(e) == crate::smart::Source::HomeAssistant);
        if entities.is_empty() {
            return None;
        }
        Some(ha_client::start(url, token, entities, Arc::new(|u| post_box(WM_APP_HA, u))))
    }

    /// Whether the system `entity` lives in is connected now.
    pub fn connected(&self, entity: &str) -> bool {
        match crate::smart::source(entity) {
            crate::smart::Source::Hue => self.hue_connected,
            crate::smart::Source::HomeAssistant => self.ha_connected,
        }
    }

    pub fn ha_update(&mut self, u: Update) {
        self.smart_update(crate::smart::Source::HomeAssistant, u);
    }

    pub fn hue_update(&mut self, u: Update) {
        self.smart_update(crate::smart::Source::Hue, u);
    }

    fn smart_update(&mut self, from: crate::smart::Source, u: Update) {
        use crate::smart::Source;
        let name = if from == Source::Hue { "Hue" } else { "Home Assistant" };
        match u {
            Update::Connected => {
                self.log.info(format!("{name} connected"));
                match from {
                    Source::Hue => {
                        self.hue_connected = true;
                        self.hue_last_error.clear();
                    }
                    Source::HomeAssistant => {
                        self.ha_connected = true;
                        self.ha_last_error.clear();
                    }
                }
            }
            Update::Disconnected(why) => {
                // Log each new reason once, not every retry.
                let last = if from == Source::Hue { &mut self.hue_last_error } else { &mut self.ha_last_error };
                if why != *last {
                    self.log.error(format!("{name}: {why}"));
                    *last = why;
                }
                match from {
                    Source::Hue => self.hue_connected = false,
                    Source::HomeAssistant => self.ha_connected = false,
                }
                self.optimistic.retain(|e, _| crate::smart::source(e) != from);
            }
            Update::CallFailed(entity) => {
                self.optimistic.remove(&entity);
                if Some(&entity) == self.main_light.as_ref() {
                    self.light_pending = [None, None];
                }
            }
            Update::States(changes) => {
                for c in changes {
                    self.panel_light_changed(&c.entity);
                    if Some(&c.entity) == self.main_light.as_ref() {
                        self.light_pending = [None, None];
                    }
                    if c.state.is_some() || c.removed {
                        self.optimistic.remove(&c.entity);
                    }
                    self.entities.entry(c.entity.clone()).or_default().apply(&c);
                }
            }
        }
        self.phone_update();
        self.repaint();
        if matches!(self.flyout.panel(), Some(super::flyout::Panel::Light(_))) {
            self.paint_flyout();
        }
    }

    pub fn ha_power(&self, entity: &str) -> Power {
        if !self.connected(entity) {
            return Power::Unknown;
        }
        if let Some(p) = self.optimistic.get(entity) {
            return *p;
        }
        Power::from_state(self.entities.get(entity).and_then(|e| e.state.as_deref()))
    }

    /// The key a button's remembered slider values are kept under.
    pub fn light_key(b: &crate::config::Button) -> String {
        if b.id.is_empty() {
            b.entity.clone()
        } else {
            b.id.clone()
        }
    }

    /// Remember slider values set from button `i`'s panel and save them.
    pub fn remember_light(&mut self, i: usize, brightness: Option<f64>, kelvin: Option<f64>) {
        let Some(b) = self.buttons.get(i) else { return };
        let key = Self::light_key(&b.cfg);
        crate::light_memory::set(&mut self.light_memory, &key, brightness, kelvin);
        let text = crate::light_memory::format(&self.light_memory);
        // Off the UI thread: it never waits on the disk.
        let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
            let _ = crate::files::write_swapped(data_dir().join("nimblebar-lights.txt"), text);
        });
    }

    fn ha_toggle(&mut self, i: usize) {
        let Some(ha) = &self.ha else { return };
        let b = &self.buttons[i].cfg;
        // A button with right-click sliders puts back what they last set,
        // when that's its chosen left-click.
        if b.restore {
            let key = Self::light_key(b);
            let saved = self.light_memory.iter().find(|s| s.key == key).and_then(crate::light_memory::turn_on_data);
            if let (Some(data), Some(light)) = (saved, b.sliders.clone()) {
                ha.call(&light, "turn_on", Some(data));
                let ms = FLASH_MS;
                self.flash = Some(i);
                unsafe { SetTimer(Some(self.bar), TIMER_FLASH, ms, None) };
                self.repaint();
                return;
            }
        }
        let now = self.ha_power(&b.entity);
        if b.service == "toggle" && now != Power::Unknown {
            self.optimistic.insert(b.entity.clone(), now.toggled());
        }
        let data = b.data.as_deref().and_then(|d| serde_json::from_str::<serde_json::Value>(d).ok());
        ha.call(&b.entity, &b.service, data);
        if b.scene {
            // Scenes have no on/off state: light the icon briefly.
            let ms = FLASH_MS;
            self.flash = Some(i);
            unsafe { SetTimer(Some(self.bar), TIMER_FLASH, ms, None) };
        }
        self.repaint();
    }

    pub fn light_levels(&self) -> Option<LightLevels> {
        let e = self.entities.get(self.main_light.as_ref()?)?;
        Some(LightLevels::of(e))
    }

    /// What a light slider shows: the drag, then an unconfirmed send, then HA.
    pub fn light_value(&self, which: LightSlider) -> Option<f64> {
        if let Some(d) = &self.drag {
            if d.which == which {
                return Some(d.value);
            }
        }
        let idx = which as usize;
        if let Some(v) = self.light_pending[idx] {
            return Some(v);
        }
        if !self.main_light.as_deref().is_some_and(|e| self.connected(e)) {
            return None;
        }
        let l = self.light_levels()?;
        match which {
            LightSlider::Brightness => l.brightness,
            LightSlider::Temperature => l.temperature,
        }
    }

    pub fn slider_track(&self, r: RECT) -> BarTrack {
        // Its glyph is where the values are lowest.
        self.bar_track(r, self.bpx(22), self.bpx(6))
    }

    /// A slider's track along `r`, `low` and `high` pixels in from its two
    /// ends.
    fn bar_track(&self, r: RECT, low: i32, high: i32) -> BarTrack {
        let up = self.edge().vertical();
        let (from, to) = self.edge().span(r.into());
        BarTrack { line: Track { x: from + if up { high } else { low }, width: (to - from - low - high).max(1) }, up }
    }

    pub(super) fn send_light(&mut self, which: LightSlider, v: f64) {
        let (Some(ha), Some(entity)) = (&self.ha, &self.main_light) else { return };
        let data = match which {
            LightSlider::Brightness => LightLevels::brightness_data(v),
            LightSlider::Temperature => {
                let l = self.light_levels().unwrap_or(LightLevels {
                    brightness: None,
                    temperature: None,
                    min_kelvin: 2000.0,
                    max_kelvin: 6500.0,
                });
                l.temperature_data(v)
            }
        };
        ha.call(entity, "turn_on", Some(data));
        self.light_pending[which as usize] = Some(v);
        self.repaint();
    }

    fn drag_to(&mut self, v: f64) {
        let Some(d) = &mut self.drag else { return };
        d.value = v;
        let start_timer = !d.timer;
        if start_timer {
            d.timer = true;
            self.send_drag();
            unsafe { SetTimer(Some(self.bar), TIMER_DRAG, 100, None) };
        }
        self.repaint();
    }

    fn send_drag(&mut self) {
        let Some(d) = &mut self.drag else { return };
        let (which, v) = (d.which, d.value);
        d.last_sent = Some(v);
        self.send_light(which, v);
    }

    fn end_drag(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.bar), TIMER_DRAG);
        }
        if let Some(d) = &self.drag {
            if slider::worth_sending(d.last_sent, d.value) {
                self.send_drag();
            }
        }
        self.drag = None;
        self.hold(false);
        self.repaint();
    }

    // ------------------------------------------------- tasks, tray, audio

    pub fn tasks_changed(&mut self) {
        self.relayout();
        self.preview_tasks_changed();
    }

    /// What app button `i` shows instead of its own icon, if anything: by
    /// its app id, else by any of its windows' exe paths.
    pub fn app_icon(&self, i: usize) -> Option<crate::config::AppIcon> {
        use crate::config::AppIcon;
        if !self.cfg.app_icons.is_empty() {
            let id = self.tasks.look_key(i)?;
            let exes = self.tasks.exes(i);
            match self.cfg.app_icons.iter().find(|(k, _)| *k == id || exes.iter().any(|e| e.eq_ignore_ascii_case(k))) {
                Some((_, AppIcon::Own)) => return None,
                Some((_, a)) => return Some(a.clone()),
                None => {}
            }
        }
        self.icon_by_name(i).map(AppIcon::Image)
    }

    /// The picture in the `icons` folder named after button `i`'s app.
    pub fn icon_by_name(&self, i: usize) -> Option<String> {
        if self.icon_files.is_empty() {
            return None;
        }
        let names = self.tasks.names(i);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        crate::icon_folder::named_after(&self.icon_files, &names).map(|f| format!("{}\\{f}", crate::icon_folder::DIR))
    }

    /// Every picture there is to choose, as the settings keep it
    /// (`icons\work.png`): the folder's own first.
    pub fn pictures(&self) -> Vec<String> {
        use crate::icon_folder::{CHOSEN, DIR};
        let own = self.icon_files.iter().map(|f| format!("{DIR}\\{f}"));
        own.chain(self.icon_copies.iter().map(|f| format!("{DIR}\\{CHOSEN}\\{f}"))).collect()
    }

    /// The app with id `id` goes back to its own icon. A picture named after
    /// it would come straight back: the settings then say to leave the app
    /// its own.
    pub fn use_own_icon(&mut self, id: &str) {
        let named = (0..self.tasks.len())
            .find(|i| self.tasks.look_key(*i).as_deref() == Some(id))
            .and_then(|i| self.icon_by_name(i));
        self.set_app_icon_id(id, named.map(|_| crate::config::AppIcon::Own));
    }

    /// The `icons` folder's pictures, at the start and when they change.
    pub fn icon_files_update(&mut self, files: Vec<String>, copies: Vec<String>) {
        if [&files, &copies, &self.icon_files, &self.icon_copies].iter().all(|v| v.is_empty()) {
            return;
        }
        self.icon_files = files;
        self.icon_copies = copies;
        super::icons::forget_images();
        self.repaint();
    }

    /// The running line's colour and the focused line's:
    /// the theme's greys, or the accent or a chosen colour, dimmed for
    /// running and moved towards full by the focused-line setting.
    pub fn line_colours(&self, th: &crate::theme::Theme) -> (crate::theme::Rgb, crate::theme::Rgb) {
        use crate::theme::blend;
        let t = self.cfg.sliders.get(crate::config::ACTIVE_INDICATOR) as f64 / 100.0;
        let chosen = match self.cfg.line_color.as_str() {
            "" => None,
            "accent" => Some(th.accent),
            c => crate::theme::Rgb::parse(c),
        };
        match chosen {
            None => (th.fg_dim, blend(th.fg_dim, th.fg, t)),
            Some(c) => {
                let dim = blend(self.fill, c, 0.6);
                (dim, blend(dim, c, t.max(0.3)))
            }
        }
    }

    /// The running and focused lines' widths, height and distance from the
    /// bottom, in pixels.
    pub fn line_geometry(&self) -> (i32, i32, i32, i32) {
        use crate::config::{FOCUSED_WIDTH, LINE_GAP, LINE_HEIGHT, RUNNING_WIDTH};
        let sl = &self.cfg.sliders;
        (
            self.bpx(sl.get(RUNNING_WIDTH) as i32),
            self.bpx(sl.get(FOCUSED_WIDTH) as i32),
            self.bpx(sl.get(LINE_HEIGHT) as i32).max(1),
            self.bpx(sl.get(LINE_GAP) as i32),
        )
    }

    /// Whether app button `i`'s app is playing sound now: one of its
    /// windows' programs has an active, unmuted audio session.
    pub fn app_playing(&self, i: usize) -> bool {
        let exes = self.tasks.exes(i);
        self.mixer.rows.iter().any(|r| r.active && !r.muted && exes.iter().any(|e| e.eq_ignore_ascii_case(&r.key)))
    }

    /// A live icon from `[live_icons]`, drawn at `size` with Home
    /// Assistant's values now.
    /// A live icon's value by its name: `value.x` from the live-values
    /// folder, `system.x` from this PC, anything else from Home Assistant.
    pub fn live_reading(&self, e: &str) -> Option<String> {
        if let Some(n) = e.strip_prefix(crate::live_icon::VALUE_PREFIX) {
            self.values.get(n).cloned()
        } else if let Some(n) = e.strip_prefix(crate::live_icon::SYSTEM_PREFIX) {
            self.sysvals.get(n).cloned()
        } else {
            self.entities.get(e).and_then(|x| x.state.clone())
        }
    }

    /// What a live icon shows now.
    pub fn live_values(&self, icon: &crate::live_icon::LiveIcon) -> crate::live_icon::Values {
        super::live_icon::values(icon, &|e: &str| self.live_reading(e))
    }

    /// The names in the live-values folder now, for the settings window.
    pub fn value_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.values.keys().cloned().collect();
        v.sort();
        v
    }

    pub fn live_pixels(&self, name: &str, size: i32) -> Option<std::rc::Rc<Vec<u32>>> {
        let icon = self.cfg.live_icons.iter().find(|l| l.name == name)?;
        let v = self.live_values(icon);
        Some(super::live_icon::pixels(
            icon,
            &v,
            size.max(1) as usize,
            &crate::config::live_style_for(icon, &self.cfg.sliders, &self.cfg.live_colors),
        ))
    }

    /// A tray icon, or what the user gave it instead: an image, or a live
    /// icon when its look is `live:<name>`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_tray_icon(
        &self,
        s: &mut super::surface::Surface,
        ic: windows::Win32::UI::WindowsAndMessaging::HICON,
        custom: Option<&str>,
        dim: u8,
        x: i32,
        y: i32,
        size: i32,
    ) {
        if let Some(px) = custom.and_then(|c| c.strip_prefix("live:")).and_then(|n| self.live_pixels(n, size)) {
            s.blend(&px, x, y, size, size);
            return;
        }
        let custom = custom.filter(|c| !c.starts_with("live:"));
        super::icons::draw_tray(s, ic, custom, dim, x, y, size);
    }

    /// Set (or with `None` take away) app button `i`'s own icon, in the
    /// file, and show it now.
    pub fn set_app_icon_id(&mut self, id: &str, icon: Option<crate::config::AppIcon>) {
        let id = id.to_lowercase();
        let path = settings_dir().join("nimblebar.ini");
        let old = match crate::files::text_to_edit(&path) {
            Ok(t) => t,
            Err(e) => {
                self.log.error(format!("couldn't save the app's icon: {e}"));
                return;
            }
        };
        let text = crate::config::set_line(&old, "app_icons", &id, icon.as_ref().map(|a| a.format()).as_deref());
        // The settings window, if open, writes the file from what it read:
        // keep its copy in step so a Save there doesn't drop this.
        super::settings::file_changed(&text);
        if let Err(e) = crate::files::write_atomic(&path, &text) {
            self.log.error(format!("couldn't save the app's icon: {e}"));
            return;
        }
        self.cfg.app_icons.retain(|(k, _)| *k != id);
        if let Some(a) = icon {
            self.cfg.app_icons.push((id.clone(), a));
        }
        self.repaint();
    }

    /// New meter readings: each level jumps up at once and falls back by
    /// about a fifth a frame, so a peak can be seen. The panel is drawn
    /// again only when a bar moved.
    pub fn peaks_update(&mut self, raw: crate::win::audio::Peaks) {
        if self.flyout.panel() != Some(Panel::Volume) {
            return;
        }
        let mut moved = false;
        let mut next = Vec::with_capacity(raw.len());
        for (k, v) in raw {
            let old = self.levels.iter().find(|(x, _)| *x == k).map(|(_, l)| *l).unwrap_or(0.0);
            let mut shown = v.max(old * 0.8);
            if shown < 0.003 {
                shown = 0.0;
            }
            moved |= (shown - old).abs() > 0.002;
            next.push((k, shown));
        }
        moved |= next.len() != self.levels.len();
        self.levels = next;
        if moved {
            self.paint_flyout();
        }
    }

    pub fn audio_update(&mut self, m: Mixer) {
        self.mixer.merge_from(m);
        self.finish_connect();
        self.bar_audio_changed();
        self.repaint();
        if self.flyout.is_open() {
            self.paint_flyout();
        }
    }

    /// Battery levels from the worker: log what's reported when it changes
    /// (so a device that reports nothing shows up as missing), and relayout
    /// when the low ones change.
    pub fn battery_update(&mut self, raw: Vec<crate::battery::Raw>) {
        let summary = if raw.is_empty() {
            "no device reports a battery level (Windows or a Razer receiver)".to_string()
        } else {
            raw.iter()
                .map(|r| format!("{} {}%{}", r.name, r.level, if r.charging { " charging" } else { "" }))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if summary != self.battery_logged {
            self.log.info(format!("battery: {summary}"));
            self.battery_logged = summary;
        }
        self.battery_raw = raw;
        self.rebuild_batteries();
    }

    pub fn airpods_update(&mut self, u: super::airpods::Update) {
        if let Some(l) = u.log {
            self.log.info(l);
        }
        if let Some(s) = u.state {
            self.airpods = s;
            self.rebuild_batteries();
        }
    }

    /// The phone's level from what Home Assistant last said; relayout when
    /// what's shown changes.
    fn phone_update(&mut self) {
        let Some(ha) = &self.cfg.ha else { return };
        let Some(level) = &ha.phone_battery else { return };
        let state = |e: Option<&str>| e.and_then(|e| self.entities.get(e)).and_then(|e| e.state.as_deref());
        let charging = crate::battery::phone_state_entity(level);
        let mut p = self.phone;
        p.update(self.ha_connected, state(Some(level)), state(charging.as_deref()), state(ha.phone_home.as_deref()));
        if p != self.phone {
            self.phone = p;
            self.rebuild_batteries();
        }
    }

    /// The AirPods' last levels as readings.
    fn airpods_raw(&self) -> Vec<crate::battery::Raw> {
        if !self.cfg.airpods {
            // Heard for the Bluetooth recovery only.
            return Vec::new();
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        self.airpods.readings(self.cfg.airpods_case, now)
    }

    /// The readings the bar shows: Windows' and the Razer's from the last
    /// scan, plus the AirPods' and the phone's. Relayout when the shown set changes.
    fn rebuild_batteries(&mut self) {
        let mut raw = self.battery_raw.clone();
        let pods = self.airpods_raw();
        if !pods.is_empty() {
            // Windows' own, vaguer reading of the same AirPods.
            raw.retain(|r| !r.name.to_lowercase().contains("airpods"));
        }
        raw.extend(pods);
        raw.extend(self.phone.raw());
        self.battery_seen = crate::battery::merge(&raw);
        let t = self.cfg.battery_threshold;
        let before = crate::battery::low(&self.batteries, t);
        self.batteries = self.cfg.battery_own.apply(&self.battery_seen);
        if crate::battery::low(&self.batteries, t) != before {
            self.relayout();
        }
    }

    pub fn radio_update(&mut self, r: Radios) {
        let changed = r.present() != self.radios.present();
        self.radios = r;
        self.wifi_off_check();
        if changed {
            self.relayout();
        } else {
            self.repaint();
        }
    }

    fn toggle_radio(&mut self, w: radios::Which) {
        if let Some(h) = &self.radio_handle {
            h.toggle(w);
        }
    }

    pub fn tray_changed(&mut self) {
        self.relayout();
        match self.flyout.panel() {
            // Its last icon left.
            Some(Panel::TrayGroup(g)) if tray::count(tray::Area::Group(g)) == 0 => self.close_panel(),
            Some(Panel::Overflow | Panel::TrayGroup(_)) => self.paint_flyout(),
            _ => {}
        }
    }

    /// Workers that only a setting asks for, started the first time it's on
    /// (at start, or when it's turned on in settings). Turning one off later
    /// just hides what it shows.
    fn start_optional_workers(&mut self) {
        // This one ends when nothing shows it any more.
        if !(self.cfg.night_light_button || self.cfg.focus_button || self.cfg.quick_settings) {
            self.quiet_handle = None;
        } else if self.quiet_handle.is_none() {
            self.quiet_handle = super::quiet::start();
        }
        if self.cfg.camera_indicator && !self.camera_started {
            self.camera_started = true;
            super::camera::start(super::camera::CAMERA);
        }
        if self.cfg.mic_indicator && !self.mic_started {
            self.mic_started = true;
            super::camera::start(super::camera::MICROPHONE);
        }
        if self.cfg.drag_to_app && !self.drop_registered {
            self.drop_registered = true;
            super::drop::register(self.bar, self.trigger);
        }
        if self.cfg.airpods {
            super::airpods::start();
        }
        if self.cfg.bluetooth_rescue != self.rescue_on {
            self.rescue_on = self.cfg.bluetooth_rescue;
            if self.rescue_on {
                super::rescue::start();
            } else {
                super::rescue::stop();
            }
        }
        if (self.cfg.now_playing || self.cfg.bar_media) && self.media.is_none() {
            self.media = Some(super::media::start());
        }
        if !self.values_started && self.cfg.live_icons.iter().any(|l| l.uses_values()) {
            self.values_started = true;
            super::values::start();
        }
        if !self.sysmon_started && self.cfg.live_icons.iter().any(|l| l.uses_system()) {
            self.sysmon_started = true;
            super::sysmon::start();
        }
    }

    /// New system values: drawn again only when an icon's whole percent
    /// moved (the drawn icons are cached by percent).
    pub fn sysvals_update(&mut self, v: HashMap<String, String>) {
        let pct = |m: &HashMap<String, String>, k: &str| {
            m.get(k).and_then(|s| crate::live_icon::share(s)).map(|x| (x * 100.0).round() as i32)
        };
        let moved = v.keys().any(|k| pct(&v, k) != pct(&self.sysvals, k));
        self.sysvals = v;
        if moved {
            self.repaint();
            super::settings::values_changed();
        }
    }

    /// New values from the `live-values` folder.
    pub fn values_update(&mut self, v: HashMap<String, String>) {
        if v != self.values {
            self.values = v;
            self.repaint();
            super::settings::values_changed();
        }
    }

    /// The settings window's form, as it stands, shown on the bar at once: a
    /// setting takes effect as it's changed, before any save. What can't
    /// change in a running NimbleBar keeps its running
    /// value; the names of those that differ from how it started come back,
    /// for the window to say a restart is needed.
    pub fn preview_config(&mut self, new: Config) -> Vec<&'static str> {
        let started = &self.started_cfg;
        let mut restart = Vec::new();
        if new.ha != started.ha || new.smart_home != started.smart_home {
            restart.push(t!("Smart home"));
        }
        let sensors = |c: &Config| c.live_icons.iter().flat_map(|l| l.entities()).collect::<Vec<_>>();
        if sensors(&new) != sensors(started) {
            restart.push(t!("Live icons' sensors"));
        }
        if new.all_monitors != started.all_monitors || new.monitor_apps_own != started.monitor_apps_own {
            restart.push(t!("Other monitors"));
        }
        if new.grouping != started.grouping {
            restart.push(t!("Grouping"));
        }
        if new.trace != started.trace {
            restart.push(t!("Reveal timings in the log"));
        }
        let mut c = new;
        c.ha = self.cfg.ha.clone();
        c.smart_home = self.cfg.smart_home;
        c.all_monitors = self.cfg.all_monitors;
        c.monitor_apps_own = self.cfg.monitor_apps_own;
        c.grouping = self.cfg.grouping.clone();
        c.pins = self.cfg.pins.clone();
        c.trace = self.cfg.trace;
        // Chosen from the bar, and not a setting the window has: one chosen
        // since it opened stays.
        c.app_icons = self.cfg.app_icons.clone();
        self.preview_sliders(c.sliders);
        self.theme_pref = c.theme.clone();
        self.follow_windows = c.follow_windows;
        self.bar_color = c.bar_color;
        self.bar_color_light = c.bar_color_light;
        self.theme = theme_now(&self.theme_pref, self.follow_windows);
        self.base_fill = self.theme.fill(self.bar_color, self.bar_color_light);
        let spoke = c.language != self.cfg.language && super::locale::speak(&c.language);
        super::winkey::start(c.own_start, c.win_numbers);
        self.policy.reveal_over_borderless = c.reveal_over_borderless;
        let moved = c.bar_edge != self.cfg.bar_edge;
        if moved {
            self.close_panel();
        }
        self.cfg = c;
        if moved {
            self.log.info(format!("the bar moves to the {} edge", self.edge().key()));
        }
        if spoke {
            self.log.info(format!("the language is {}", crate::lang::code()));
            self.mixer.rename();
            super::start::spoken();
        }
        if moved || spoke {
            self.apply_metrics();
            self.sec_build();
        }
        self.set_stay(self.cfg.stay_on_screen);
        self.start_optional_workers();
        self.rebuild_batteries();
        self.update_look();
        self.update_lang();
        self.relayout();
        if self.flyout.is_open() {
            self.paint_flyout();
        }
        restart
    }

    /// Windows says the power status changed (or at start): read it again.
    pub fn power_changed(&mut self) {
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut st = SYSTEM_POWER_STATUS::default();
        let now = if unsafe { GetSystemPowerStatus(&mut st) }.is_ok() {
            crate::power::Status::from_raw(
                st.ACLineStatus,
                st.BatteryFlag,
                st.BatteryLifePercent,
                st.BatteryLifeTime,
                st.SystemStatusFlag,
            )
        } else {
            None
        };
        if now != self.pc_power {
            let shown = now.is_some() != self.pc_power.is_some();
            self.pc_power = now;
            if shown {
                self.relayout();
            } else {
                self.repaint();
            }
            if self.flyout.panel() == Some(Panel::PcBattery) {
                self.paint_flyout();
            }
        }
    }

    /// The keyboard language of the window in front, as two short lines
    /// ("EN" over "US"); none with only one layout installed. Read when the
    /// front window or its language changes (the shell hook says so).
    pub fn update_lang(&mut self) {
        use windows::Win32::Globalization::*;
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList};
        let now = (|| {
            if !self.cfg.language_button || unsafe { GetKeyboardLayoutList(None) } < 2 {
                return None;
            }
            let fg = unsafe { GetForegroundWindow() };
            let thread = unsafe { GetWindowThreadProcessId(fg, None) };
            let langid = (unsafe { GetKeyboardLayout(thread) }.0 as usize & 0xFFFF) as u32;
            let info = |what: u32| {
                let mut buf = [0u16; 16];
                let n = unsafe { GetLocaleInfoW(langid, what, Some(&mut buf)) };
                (n > 1).then(|| String::from_utf16_lossy(&buf[..(n - 1) as usize]).to_uppercase())
            };
            Some((info(LOCALE_SISO639LANGNAME)?, info(LOCALE_SISO3166CTRYNAME).unwrap_or_default()))
        })();
        if now != self.lang {
            let shown = now.is_some() != self.lang.is_some();
            self.lang = now;
            if shown {
                self.relayout();
            } else {
                self.repaint();
            }
        }
    }

    /// A file dragged over the bar or its trigger strip (screen point):
    /// keep the bar up, and say which app button it's on.
    pub fn drag_over(&mut self, x: i32, y: i32) -> Option<usize> {
        self.apply(Event::TriggerMouseMove);
        let br = self.bar_rect();
        match self.hit(x - br.left, y - br.top).map(|i| i.kind) {
            Some(Kind::Task(i)) if self.tasks.button(i).running => Some(i),
            _ => None,
        }
    }

    /// The drag rested on app button `i`: bring its window forward.
    pub fn drag_show(&mut self, i: usize) {
        if let Some(h) = self.tasks.windows_of(i).first() {
            self.log.info(format!("a drag rested on button {}: showing its window", i + 1));
            self.tasks.show_window(*h);
        }
    }

    /// The drag left the bar or ended: let it hide as usual.
    pub fn drag_left(&mut self) {
        if !self.cursor_over_bar() {
            self.mouse_leave();
        }
    }

    /// The camera (`which` 0) or microphone (1) came into use or stopped.
    pub fn capability_update(&mut self, which: usize, in_use: bool) {
        let (now, name) = if which == super::camera::MICROPHONE {
            (&mut self.mic_in_use, "microphone")
        } else {
            (&mut self.camera_in_use, "camera")
        };
        if in_use != *now {
            *now = in_use;
            self.log.info(format!("{name} {}", if in_use { "in use" } else { "no longer in use" }));
            self.relayout();
        }
    }

    pub fn net_update(&mut self, st: crate::net::Status) {
        let first = self.net.replace(st).is_none();
        self.log.info(format!("network: {st:?}"));
        if first {
            self.relayout();
        } else {
            self.repaint();
        }
        self.wifi_paint();
    }

    /// Night light or do not disturb the other way, or Windows' page for it
    /// where that can't be done.
    pub fn toggle_quiet(&mut self, what: What) {
        match &self.quiet_handle {
            Some(q) => q.toggle(what),
            None => self.tasks.launch(what.page()),
        }
    }

    pub fn quiet_switched(&mut self, what: What, done: bool) {
        if !done {
            self.log.info(format!("{what:?} can't be switched from here; opening its page"));
            self.close_panel();
            self.tasks.launch(what.page());
        }
    }

    pub fn quiet_update(&mut self, q: super::quiet::Quiet) {
        self.quiet = q;
        self.repaint();
        if self.flyout.panel() == Some(Panel::Quick) {
            self.paint_flyout();
        }
    }

    pub fn bt_update(&mut self, devices: Vec<bt::BtDevice>) {
        let had = self.bt_devices.is_empty();
        self.bt_devices = devices;
        self.note_bt_seen();
        self.finish_connect();
        self.finish_send();
        self.bar_audio_changed();
        if had != self.bt_devices.is_empty() {
            self.relayout();
        }
        if self.flyout.panel() == Some(Panel::Bluetooth) {
            self.paint_flyout();
        }
    }

    /// Open the Start menu through Explorer's own taskbar window, which works
    /// whatever window is in front; fall back to the Windows key.
    fn start_menu(&self) {
        const SC_TASKLIST: usize = 0xF130;
        if self.explorer_tray != 0 {
            let r = unsafe {
                PostMessageW(
                    Some(hwnd(self.explorer_tray)),
                    WM_SYSCOMMAND,
                    windows::Win32::Foundation::WPARAM(SC_TASKLIST),
                    windows::Win32::Foundation::LPARAM(0),
                )
            };
            if r.is_ok() {
                return;
            }
        }
        send_keys(&[VK_LWIN]);
    }

    /// Where NimbleBar's Start menu opens: centred over the Start button
    /// (or the middle of the bar without one), against the bar.
    pub fn start_anchor(&self) -> crate::edge::Anchor {
        let middle = self.edge().rect(self.edge().length(self.mon.into()) / 2, 0, 0, 0);
        self.bar_anchor(self.item_rect(Kind::Start).map_or(middle, Into::into))
    }

    /// `button` (bar window coordinates) on the main bar, for what opens
    /// from it.
    pub fn bar_anchor(&self, button: crate::edge::Rect) -> crate::edge::Anchor {
        crate::edge::Anchor { edge: self.edge(), bar: self.bar_rect().into(), mon: self.mon.into(), button }
    }

    /// Win+1..9: button `i` as a click would (switch to it, minimise it, or
    /// start it); with Shift, a new window.
    pub fn win_number(&mut self, i: usize, shift: bool) {
        if i >= self.tasks.len() {
            return;
        }
        if shift {
            self.tasks.launch_new(i);
        } else {
            self.click_task(i);
        }
    }

    pub fn media_update(&mut self, n: Option<super::media::NowPlaying>) {
        self.now_playing = n;
        self.bar_audio_changed();
        self.repaint();
        if self.flyout.panel() == Some(super::flyout::Panel::Volume) {
            self.paint_flyout();
        }
    }

    // ------------------------------------------- output switcher, bar audio

    /// The output switcher's choices: the active outputs the user hasn't
    /// hidden, then paired Bluetooth audio devices that aren't connected.
    pub fn switcher(&self) -> Vec<(OutTarget, crate::outputs::DevIcon)> {
        use crate::outputs::{icon_for, DevIcon};
        let mut v: Vec<(OutTarget, DevIcon)> = self
            .mixer
            .outputs
            .iter()
            .enumerate()
            .map(|(i, o)| (OutTarget::Output(i), icon_for(&o.name, o.icon(), &self.cfg.output_devices)))
            .filter(|(_, k)| *k != DevIcon::Hidden)
            .collect();
        if !self.cfg.switcher_paired {
            return v;
        }
        let active: Vec<String> = self
            .mixer
            .outputs
            .iter()
            .filter(|o| o.bluetooth)
            .map(|o| bt::device_name(&o.name).to_lowercase())
            .collect();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        for (i, d) in self.bt_devices.iter().enumerate() {
            // Ticked in settings, or (with `switcher_recent`) connected in
            // the last 30 days, by Windows' record or NimbleBar's own.
            let used = d.last_connected.max(self.bt_seen.get(&d.name.to_lowercase()).copied().unwrap_or(0));
            let recent = self.cfg.switcher_recent && now.saturating_sub(used) < 30 * 86_400;
            let hidden = self.cfg.paired_hidden.iter().any(|p| p.eq_ignore_ascii_case(&d.name));
            let chosen = (self.cfg.paired_devices.iter().any(|p| p.eq_ignore_ascii_case(&d.name)) || recent) && !hidden;
            if !chosen || d.connected || active.contains(&d.name.to_lowercase()) {
                continue;
            }
            let k = icon_for(&d.name, crate::outputs::DevIcon::Wireless, &self.cfg.output_devices);
            if k != DevIcon::Hidden {
                v.push((OutTarget::Paired(i), k));
            }
        }
        v
    }

    pub fn out_name(&self, t: OutTarget) -> String {
        match t {
            OutTarget::Output(i) => self.mixer.outputs.get(i).map(|o| o.name.clone()).unwrap_or_default(),
            OutTarget::Paired(i) => self.bt_devices.get(i).map(|d| d.name.clone()).unwrap_or_default(),
        }
    }

    pub fn out_default(&self, t: OutTarget) -> bool {
        matches!(t, OutTarget::Output(i) if self.mixer.outputs.get(i).is_some_and(|o| o.default))
    }

    pub fn out_connecting(&self, t: OutTarget) -> bool {
        match (t, &self.connecting) {
            (OutTarget::Paired(i), Some((name, _))) => {
                self.bt_devices.get(i).is_some_and(|d| d.name.eq_ignore_ascii_case(name))
            }
            _ => false,
        }
    }

    /// A click on a switcher choice: make an output the default, or connect
    /// a paired device and make it the default once Windows has it.
    pub fn choose_output(&mut self, t: OutTarget) {
        match t {
            OutTarget::Output(i) => {
                self.connect_failed = None;
                if let (Some(a), Some(out)) = (&self.audio, self.mixer.outputs.get(i)) {
                    if !out.default {
                        a.set_default(&out.id, self.cfg.switch_microphone);
                    }
                }
            }
            OutTarget::Paired(i) => {
                let Some(d) = self.bt_devices.get(i).cloned() else { return };
                if let Some(b) = &self.bt {
                    self.log.info(format!("connecting {} to switch to it", d.name));
                    b.set_connected(&d.id, true);
                    self.connecting = Some((d.name, std::time::Instant::now()));
                    self.connect_failed = None;
                }
            }
        }
        self.repaint();
        if self.flyout.is_open() {
            self.paint_flyout();
        }
    }

    /// The name behind a switcher choice, as the lists stand now.
    pub fn out_device(&self, t: OutTarget) -> Option<String> {
        match t {
            OutTarget::Output(i) => self.mixer.outputs.get(i).map(|o| o.name.clone()),
            OutTarget::Paired(i) => self.bt_devices.get(i).map(|d| d.name.clone()),
        }
    }

    /// The Bluetooth device behind a switcher choice, if it is one.
    pub fn out_bt(&self, t: OutTarget) -> Option<bt::BtDevice> {
        match t {
            OutTarget::Paired(i) => self.bt_devices.get(i).cloned(),
            OutTarget::Output(i) => {
                let o = self.mixer.outputs.get(i).filter(|o| o.bluetooth)?;
                let name = bt::device_name(&o.name);
                self.bt_devices.iter().find(|d| d.name.eq_ignore_ascii_case(&name)).cloned()
            }
        }
    }

    /// "Send to phone": let the device go here, then run the user's
    /// `send_to_phone` command, which tells the phone to take it.
    pub fn send_to_phone(&mut self, t: OutTarget) {
        let Some(d) = self.out_bt(t) else { return };
        if self.cfg.send_to_phone.is_none() {
            return;
        }
        self.log.info(format!("sending {} to the phone", d.name));
        if d.connected {
            if let Some(b) = &self.bt {
                b.set_connected(&d.id, false);
            }
        }
        self.sending = Some((d.name, d.address, std::time::Instant::now()));
        self.finish_send();
    }

    /// Run the phone's command once the device is free here (or after 8 s).
    fn finish_send(&mut self) {
        let Some((name, address, at)) = self.sending.clone() else { return };
        let free = !self.bt_devices.iter().any(|d| d.name.eq_ignore_ascii_case(&name) && d.connected);
        if !free && at.elapsed() < std::time::Duration::from_secs(8) {
            return;
        }
        self.sending = None;
        let Some(line) = self.cfg.send_to_phone.clone() else { return };
        // Only plain characters reach the command's environment: a device
        // name is whatever the device says it is.
        let safe: String = name.chars().filter(|c| c.is_alphanumeric() || " -_().".contains(*c)).collect();
        let mac = if address.len() == 12 {
            address
                .as_bytes()
                .chunks(2)
                .map(|c| String::from_utf8_lossy(c).to_uppercase())
                .collect::<Vec<_>>()
                .join(":")
        } else {
            String::new()
        };
        super::command::spawn(
            format!("send {safe} to the phone"),
            line,
            30_000,
            vec![("NIMBLEBAR_DEVICE_NAME", safe), ("NIMBLEBAR_DEVICE_MAC", mac)],
        );
    }

    /// Remember when each Bluetooth audio device was last seen connected,
    /// saved at most once a day per device.
    fn note_bt_seen(&mut self) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let mut changed = false;
        for d in self.bt_devices.iter().filter(|d| d.connected) {
            let e = self.bt_seen.entry(d.name.to_lowercase()).or_insert(0);
            if now.saturating_sub(*e) > 86_400 {
                *e = now;
                changed = true;
            }
        }
        if changed {
            let text: String = self.bt_seen.iter().map(|(n, s)| format!("{n}\t{s}\n")).collect();
            let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
                let _ = crate::files::write_swapped(data_dir().join("nimblebar-bt-seen.txt"), text);
            });
        }
    }

    /// "Hide from the switcher" (right-click): an output gets the Hidden
    /// icon (Settings, General, Sound output, puts it back); a paired device
    /// comes off the list of ones to offer.
    pub fn hide_output(&mut self, t: OutTarget) {
        let Some(name) = self.out_device(t) else { return };
        let paired = matches!(t, OutTarget::Paired(_));
        if paired {
            self.cfg.paired_devices.retain(|p| !p.eq_ignore_ascii_case(&name));
            self.cfg.paired_hidden.push(name.clone());
        } else {
            self.cfg.output_devices.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
            self.cfg.output_devices.push((name.clone(), crate::outputs::DevIcon::Hidden));
        }
        self.log.info(format!("hid {name} from the output switcher"));
        self.bar_audio_changed();
        self.repaint();
        if self.flyout.is_open() {
            self.paint_flyout();
        }
        self.save_setting("the hidden device", move |e| super::settings::hide_device(e, name.clone(), paired));
    }

    /// Save one choice made on the bar: `edit` makes it in the settings file
    /// and in an open settings window, which would otherwise write the old
    /// one back.
    pub(super) fn save_setting(
        &self,
        what: &'static str,
        edit: impl Fn(&mut crate::config::Editable) + Clone + Send + 'static,
    ) {
        super::settings::edited_elsewhere(edit.clone());
        let path = self.settings_path();
        let log = self.log.clone();
        // Off the UI thread: it never waits on the disk.
        let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
            let old = match crate::files::text_to_edit(&path) {
                Ok(t) => t,
                Err(e) => {
                    log.error(format!("couldn't save {what}: {e}"));
                    return;
                }
            };
            let text = crate::config::with_edit(&old, |e| edit(e));
            match crate::files::write_atomic(&path, &text) {
                Ok(()) => post_box::<Box<dyn FnOnce() + Send>>(
                    WM_APP_RUN,
                    Box::new(move || super::settings::file_changed(&text)),
                ),
                Err(e) => log.error(format!("couldn't save {what} to {}: {e}", path.display())),
            }
        });
    }

    /// After a connect: once the device's output is there, make it the
    /// default; give up after 25 seconds.
    fn finish_connect(&mut self) {
        let Some((name, at)) = self.connecting.clone() else { return };
        let want = name.to_lowercase();
        if let Some(out) =
            self.mixer.outputs.iter().find(|o| o.bluetooth && bt::device_name(&o.name).to_lowercase() == want)
        {
            if !out.default {
                if let Some(a) = &self.audio {
                    a.set_default(&out.id, self.cfg.switch_microphone);
                }
            }
            self.log.info(format!("{name} connected; it's the default output now"));
            self.connecting = None;
        } else if at.elapsed() > std::time::Duration::from_secs(25) {
            self.log.error(format!("{name} didn't connect within 25 seconds"));
            self.connecting = None;
            self.connect_failed = Some(name);
        }
    }

    /// Relayout when what the bar's audio controls need room for changes.
    fn bar_audio_changed(&mut self) {
        if !(self.cfg.bar_media || self.cfg.bar_volume || self.cfg.bar_outputs) {
            return;
        }
        let sig = (
            if self.cfg.bar_outputs { self.switcher().len() } else { 0 },
            self.cfg.bar_volume && self.mixer.master().is_some(),
            self.cfg.bar_media && self.now_playing.is_some(),
        );
        if sig != self.bar_audio_sig {
            self.bar_audio_sig = sig;
            self.relayout();
        }
    }

    /// The bar's volume slider's track inside its item.
    pub fn vol_bar_track(&self, r: RECT) -> BarTrack {
        self.bar_track(r, self.bpx(6), self.bpx(6))
    }

    pub(super) fn set_master(&mut self, v: f64) {
        if let Some(a) = &self.audio {
            a.set(audio::MASTER, v);
        }
        // Shown at once; Windows' own report follows.
        if let Some(m) = self.mixer.rows.iter_mut().find(|r| r.key == audio::MASTER) {
            m.volume = v;
        }
        self.repaint();
    }

    /// Click app button `i`; if that starts the app, its button shows the
    /// launching animation until a window appears.
    ///
    /// The second click of a double-click that started an app does nothing:
    /// it would start the app twice, or minimise a window already up.
    pub fn click_task(&mut self, i: usize) {
        let key = self.tasks.slot_key(i);
        if let Some(key) = &key {
            if self.wait_for_start(AfterStart::App(key.clone())) {
                return;
            }
        }
        // The app in front is behind Start for the user: the click brings
        // it back, where it would otherwise minimise it.
        let raise = std::mem::take(&mut self.from_start);
        self.click_app(i, raise);
    }

    fn click_app(&mut self, i: usize, raise: bool) {
        let key = self.tasks.slot_key(i);
        // Windows' time is from press to press; this is from release to
        // release, so a little more.
        let twice = std::time::Duration::from_millis(unsafe { GetDoubleClickTime() } as u64 + 100);
        if let Some((k, at)) = &self.last_launch {
            if Some(k) == key.as_ref() && at.elapsed() < twice {
                self.log.info("second click of a double-click that started an app: ignored");
                return;
            }
        }
        let launches = self.tasks.launches(i);
        self.last_launch = key.clone().filter(|_| launches).map(|k| (k, std::time::Instant::now()));
        if launches && self.cfg.launch_style != crate::config::LaunchStyle::None {
            if let Some(key) = key {
                self.launching.retain(|(k, _)| *k != key);
                self.launching.push((key, std::time::Instant::now()));
                unsafe { SetTimer(Some(self.bar), TIMER_LAUNCH, LAUNCH_FRAME_MS, None) };
            }
        }
        self.tasks.click(i, raise);
    }

    /// A press on the bar or a panel. Windows' own taskbar takes the focus
    /// when it's clicked, and Start closes because of that. NimbleBar never
    /// takes it, and while Start is in front Windows lets no other program
    /// bring a window forward. So close Start, with the key that opened it.
    pub fn leave_start(&mut self) {
        if self.after_start.is_some() {
            // It's closing already: the key again would open it.
            self.from_start = true;
            return;
        }
        // A test presses no keys.
        self.from_start = !cfg!(test) && start_in_front();
        if self.from_start {
            self.log.info("press with Start open: closing Start");
            send_keys(&[VK_LWIN]);
        }
    }

    /// Whether `what` has to wait until the Start menu closed by this press
    /// has gone. It's then done by [`App::start_gone`].
    pub fn wait_for_start(&mut self, what: AfterStart) -> bool {
        if !self.from_start || !start_in_front() {
            return false;
        }
        self.after_start = Some(what);
        unsafe { SetTimer(Some(self.bar), TIMER_START, START_MS, None) };
        true
    }

    /// Start has closed, or has had its time: do what was waiting for it.
    pub fn start_gone(&mut self) {
        let Some(what) = self.after_start.take() else { return };
        unsafe {
            let _ = KillTimer(Some(self.bar), TIMER_START);
        }
        if start_in_front() {
            self.log.info("Start is still open; going on without waiting");
        }
        // It has waited once.
        self.from_start = false;
        match what {
            AfterStart::App(key) => {
                if let Some(i) = self.tasks.index_of(&key) {
                    self.click_app(i, true);
                }
            }
            AfterStart::Window(h) => self.tasks.show_window(h),
        }
    }

    /// How much to darken button `i`'s icon: its own setting, or the one
    /// for all app icons.
    pub fn app_dim(&self, i: usize) -> u8 {
        let own = self.tasks.look_key(i).map(|k| self.app_dims.get(&k)).unwrap_or(0);
        crate::tray_layout::effective_dim(own, self.cfg.sliders.get(crate::config::APP_DIM))
    }

    /// Button `i`'s own dim setting (0 = as all app icons).
    pub fn app_dim_own(&self, i: usize) -> u8 {
        self.tasks.look_key(i).map(|k| self.app_dims.get(&k)).unwrap_or(0)
    }

    /// Set the dimming of the app `key` ([`Tasks::look_key`]).
    pub fn set_app_dim(&mut self, key: &str, dim: u8) {
        self.app_dims.set(key, dim);
        self.log.info(format!("icon dim for {key}: {dim}"));
        let text = self.app_dims.format();
        // Off the UI thread: it never waits on the disk.
        let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
            let _ = crate::files::write_atomic(settings_dir().join(crate::app_dims::FILE), text);
        });
        self.repaint();
    }

    /// Seconds since button `i` was clicked to start, while it's starting.
    pub fn launching_for(&self, i: usize) -> Option<f64> {
        let key = self.tasks.slot_key(i)?;
        self.launching.iter().find(|(k, _)| *k == key).map(|(_, t)| t.elapsed().as_secs_f64())
    }

    /// The animation's tick: drop apps whose window has appeared (or that
    /// timed out), and stop the timer once none is left.
    fn launch_tick(&mut self) {
        let running: Vec<String> = (0..self.tasks.len())
            .filter(|&i| self.tasks.button(i).running)
            .filter_map(|i| self.tasks.slot_key(i))
            .collect();
        self.launching.retain(|(k, t)| !running.contains(k) && t.elapsed() < LAUNCH_TIMEOUT);
        if self.launching.is_empty() {
            unsafe {
                let _ = KillTimer(Some(self.bar), TIMER_LAUNCH);
            }
        }
        // Only the main bar: the other monitors' bars don't animate.
        self.anim_frame = true;
        self.repaint();
        self.anim_frame = false;
    }

    /// The Start button: NimbleBar's own Start menu, or Windows'.
    pub fn press_start(&mut self) {
        if self.cfg.own_start {
            super::util::post(super::util::WM_APP_START_TOGGLE);
        } else {
            self.start_menu();
        }
    }

    pub fn start_icon(&self, target: String) {
        self.tasks.start_icon(target);
    }

    /// NimbleBar's Start menu closed: the bar can hide again (unless
    /// something else holds it).
    pub fn start_closed(&mut self) {
        if self.start_open {
            self.start_open = false;
            // Win+T from Start closes it, and the keys hold the bar then.
            self.set_pinned(self.keys.on_main());
        }
    }

    /// Show Desktop: minimise every listed window; the next click restores
    /// exactly those, to their previous size (maximised stays maximised).
    pub fn toggle_desktop(&mut self) {
        if let Some(saved) = self.desktop_saved.take() {
            unsafe {
                // Bottom of the z-order first, so the old front window ends in front.
                for &h in saved.iter().rev() {
                    let w = hwnd(h);
                    if IsWindow(Some(w)).as_bool() && IsIconic(w).as_bool() {
                        let _ = ShowWindowAsync(w, SW_RESTORE);
                    }
                }
            }
            if let Some(&top) = saved.first() {
                super::tasks::force_foreground(hwnd(top));
            }
        } else {
            let wins: Vec<isize> =
                self.tasks.windows_z().into_iter().filter(|&h| !unsafe { IsIconic(hwnd(h)) }.as_bool()).collect();
            for &h in &wins {
                unsafe {
                    let _ = ShowWindowAsync(hwnd(h), SW_SHOWMINNOACTIVE);
                }
            }
            self.desktop_saved = Some(wins);
            self.desktop_at = std::time::Instant::now();
        }
    }

    /// A window came to the front. Once the user brings one back themselves,
    /// the next Show Desktop click minimises again instead of restoring.
    pub fn window_activated(&mut self, h: isize) {
        if self.desktop_saved.is_some()
            && self.desktop_at.elapsed() > std::time::Duration::from_millis(1500)
            && h != 0
            && !unsafe { IsIconic(hwnd(h)) }.as_bool()
            && self.tasks.windows_z().contains(&h)
        {
            self.desktop_saved = None;
        }
    }

    /// Move a tray icon between the bar and the overflow (from its menu).
    /// Pin (or unpin) app button `i` on the pin set that's on the bar; the
    /// set's file is kept as it happens (`Tasks::save`).
    pub fn pin(&mut self, i: usize, on: bool) {
        let spec = if on { self.tasks.pin(i) } else { self.tasks.unpin(i) };
        let Some(spec) = spec else { return };
        self.relayout();
        if !on {
            self.link_unpinned(&spec);
        }
    }

    /// A pin went: the shortcut NimbleBar wrote for it goes too, unless
    /// another pin set still uses it.
    fn link_unpinned(&self, spec: &str) {
        if !Tasks::is_own_link(spec) {
            return;
        }
        if self.pin_sets.len() <= 1 {
            self.tasks.remove_link(spec);
        } else {
            super::sets::remove_link_if_unused(&self.tasks, spec.to_string(), self.pin_set.clone());
        }
    }

    /// Pin button `i`'s app on every pin set: here if it isn't, and at the
    /// end of the others' pins.
    pub fn pin_everywhere(&mut self, i: usize) {
        if self.tasks.menu_info(i).is_some_and(|m| !m.pinned) {
            self.pin(i, true);
        }
        let Some(line) = self.tasks.pin_line(i) else { return };
        super::sets::pin_on_others(&self.tasks, line, self.pin_set.clone(), self.log.clone());
    }

    /// Another pin set, read from its file, goes on the bar.
    pub fn pin_set_loaded(&mut self, l: super::sets::Loaded) {
        self.pin_sets = l.names;
        let text = match l.text {
            Ok(t) => t,
            Err(e) => {
                self.log.error(format!("couldn't show the pin set \"{}\": {e}", l.name));
                return;
            }
        };
        if l.name == self.pin_set {
            return;
        }
        self.log.info(format!("pin set: \"{}\" off the bar, \"{}\" on", self.pin_set, l.name));
        self.tasks.replace_set(crate::pin_sets::parse(&text, &super::sets::base()), super::sets::path(&l.name));
        self.pin_set = l.name;
        super::sets::write_current(&self.pin_set);
        self.launching.clear();
        self.relayout();
    }

    /// A new pin set, starting as a copy of the one on the bar, and on the
    /// bar from now. `Err` says why not, for the settings window.
    pub fn new_pin_set(&mut self, name: &str) -> Result<String, String> {
        let Some(name) = crate::versions::clean_name(name) else {
            return Err(t!("Type a name for the pin set first.").into());
        };
        if self.pin_sets.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            return Err(tf!("There's a pin set called \u{201c}{name}\u{201d} already.", name = name));
        }
        self.log.info(format!("pin set: new set \"{name}\", a copy of \"{}\", on the bar", self.pin_set));
        self.tasks.save_as(super::sets::path(&name));
        self.pin_sets.push(name.clone());
        self.pin_sets.sort_by_key(|n| n.to_lowercase());
        self.pin_set = name.clone();
        super::sets::write_current(&name);
        Ok(name)
    }

    /// Take a pin set away (never the one on the bar, nor the last).
    pub fn remove_pin_set(&mut self, name: &str) -> Result<(), String> {
        if name == self.pin_set || self.pin_sets.len() <= 1 {
            return Err(t!("The pin set on the bar stays. Use another one first, then remove this.").into());
        }
        let Some(i) = self.pin_sets.iter().position(|n| n == name) else { return Ok(()) };
        self.pin_sets.remove(i);
        super::sets::remove(&self.tasks, name.to_string(), self.log.clone());
        Ok(())
    }

    /// The settings window saved with pins taken out of its list: unpin
    /// those (by spec). Returns the pin set's file and text, for the saving
    /// worker to write before a restart could lose it.
    pub fn unpin_specs(&mut self, specs: &[String]) -> Option<(std::path::PathBuf, String)> {
        let gone: Vec<&String> = specs.iter().filter(|s| self.tasks.remove_pin_spec(s)).collect();
        if gone.is_empty() {
            // Off the bar already, by a save that then failed.
            return self.tasks.set_text();
        }
        for s in gone {
            self.log.info(format!("unpinned in settings: {s}"));
            self.link_unpinned(s);
        }
        self.tasks.save();
        self.relayout();
        self.tasks.set_text()
    }

    pub fn tray_move(&mut self, area: tray::Area, key: &str) {
        let to = if area == tray::Area::Bar { tray::Area::Overflow } else { tray::Area::Bar };
        tray::move_icon(key, to, usize::MAX);
        self.relayout();
        if self.flyout.is_open() {
            self.paint_flyout();
        }
    }

    /// Windows' own pins folder changed (or was read at start): pins added
    /// there are added here, and those that came from there and went are
    /// taken out. On a first run it's only noted, so nothing floods in; the
    /// settings window's Import takes them all.
    pub fn native_pins_update(&mut self, u: super::native_pins::Update) {
        if let Some(k) = u.known {
            self.native_known = k;
        }
        if let (Some(known), true) = (&self.native_known, self.cfg.sync_windows_pins) {
            let (add, remove) = crate::pin_sync::diff(known, &u.now, &self.tasks.pin_list());
            self.apply_pins(add, remove, "Windows pinned");
        }
        self.native_known = Some(u.now.iter().map(|n| n.path.clone()).collect());
        self.native_now = u.now;
        let text: String = self.native_now.iter().map(|n| format!("{}\n", n.path)).collect();
        let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
            let _ = crate::files::write_swapped(super::native_pins::known_file(), text);
        });
    }

    /// The settings window's "Import my Windows pins": every one not here.
    pub fn import_native_pins(&mut self) -> usize {
        let add = crate::pin_sync::import(&self.native_now, &self.tasks.pin_list());
        let n = add.len();
        self.apply_pins(add, Vec::new(), "imported from Windows");
        n
    }

    fn apply_pins(&mut self, add: Vec<String>, remove: Vec<String>, why: &str) {
        if add.is_empty() && remove.is_empty() {
            return;
        }
        for s in &add {
            self.log.info(format!("pin {why}: {s}"));
            self.tasks.add_pin_spec(s);
        }
        for s in &remove {
            self.log.info(format!("unpinned in Windows, unpinned here: {s}"));
            self.tasks.remove_pin_spec(s);
        }
        // On the pin set that's on the bar.
        self.tasks.save();
        self.relayout();
    }

    pub fn settings_path(&self) -> std::path::PathBuf {
        settings_dir().join("nimblebar.ini")
    }
}

impl Drop for App {
    fn drop(&mut self) {
        delete_font(self.text_font);
        delete_font(self.glyph_font);
        delete_font(self.small_glyph_font);
        delete_font(self.mdi_font);
        delete_font(self.mdi_small_font);
        delete_font(self.bar_mdi_font);
        delete_font(self.bar_small_glyph_font);
        delete_font(self.small_text_font);
    }
}

/// Press and release keys in order (releases in reverse).
pub fn send_keys(keys: &[VIRTUAL_KEY]) {
    let mut inputs = Vec::new();
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                ..Default::default()
            },
        },
    };
    for &k in keys {
        inputs.push(key(k, false));
    }
    for &k in keys.iter().rev() {
        inputs.push(key(k, true));
    }
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
}
