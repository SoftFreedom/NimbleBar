//! The settings window, drawn by NimbleBar itself: a
//! section rail on the left, one page at a time, toggle buttons instead of
//! checkboxes, thin drawn scrollbars, the theme's colours.
//! Native `EDIT` controls are used only where text is typed; each sits inside
//! a field box drawn here, and is shown only while its box is wholly visible
//! (the box draws the text itself otherwise).
//!
//! It edits what `nimblebar.ini` holds. "Save and restart" writes the file
//! and restarts NimbleBar; the bar colour previews live, and tray-icon moves
//! apply at once. A pasted token goes only to the token file, never shown or
//! logged. Home Assistant buttons are `[button]` sections.
//!
//! Every handler reaches the window state through [`with_win`], which skips a
//! message that arrives while the state is borrowed (Win32 sends some
//! synchronously, e.g. `EN_CHANGE` from `SetWindowText`). Calls that run a
//! modal loop or send messages to the window are made with the state released.
//!
//! What's chosen from a list instead of typed (pictures, smart home devices,
//! apps to group, battery devices, menu items) is in `settings/pickers.rs`.

mod access;
#[cfg(test)]
mod access_tests;
mod actions;
mod draw;
mod form;
mod home;
mod layout;
mod live;
mod maker;
mod pages;
mod pickers;
mod preview;
#[cfg(test)]
mod review_tests;
mod rows;
mod saving;
mod smart_home;
pub use access::{focused, in_view, name_edits, parts, work};

use super::surface::{delete_font, font, Surface};
use super::tray;
use super::util::*;
use crate::config::{self, ButtonDef, Editable};
use crate::edge::Edge;
use crate::placement::Block;
use crate::theme::{blend, Rgb, Theme};
use actions::*;
use home::*;
use layout::*;
use live::*;
use maker::*;
pub use maker::{open_app_icon_maker, open_icon_maker};
use pages::*;
use pickers::AppList;
pub use pickers::{batteries_changed, pictures_changed, redraw, show_chooser};
pub(super) use saving::open_file;
use saving::*;
pub use saving::{edited_elsewhere, file_changed, hide_device};
use smart_home::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Controls::EM_SETCUEBANNER;
use windows::Win32::UI::Controls::EM_SETSEL as EDIT_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "NimbleBar.Settings";

// Sizes in DIP.
const RAIL_W: i32 = 216;
const FOOTER_H: i32 = 60;
const PAD: i32 = 26;
const SCROLL_W: i32 = 12;
const LABEL_W: i32 = 172;
/// The widest a page's content gets; Your bar's picture gets more.
const MAX_W: i32 = 780;
const HOME_MAX_W: i32 = 1240;
/// Your bar's picture of the bar, and the brackets naming each part under
/// it.
/// Room above and below the shrunk bar in Your bar's picture, for the
/// outlines drawn around it.
const PIC_MARGIN: i32 = 9;
const BRACKETS_H: i32 = 62;
/// A row of the Live icons page's list.
const LIVE_ROW: i32 = 54;
/// The On the bar switch at a live icon row's right end.
const LIVE_SWITCH_W: i32 = 150;
/// The starting-app examples' row.
const LAUNCH_H: i32 = 92;
/// The settings window's timer for those examples.
const TIMER_ANIM: usize = 1;
const CTRL_H: i32 = 32;
const ROW_GAP: i32 = 10;
const LIST_ROW: i32 = 38;
const CELL: i32 = 38;
const CELL_GAP: i32 = 5;
const RADIUS: i32 = 6;
/// A toggle's row, and the room between a section's panel and its rows.
const TOGGLE_H: i32 = 38;
const CARD_PAD: i32 = 14;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    /// Your bar: the bar drawn live, its parts to pick, turn on and move.
    Home,
    Appearance,
    Apps,
    Sound,
    Clock,
    Tray,
    Live,
    Ha,
    Behaviour,
    Advanced,
    /// Making an icon for a tray app; not in the rail.
    Maker,
    /// Choosing a picture for one; not in the rail either.
    Chooser,
}

/// Height of a Tray page row.
const TRAY_ROW: i32 = 48;

/// The rail's pages. Your bar comes first: what's turned on and where it
/// goes, as at first run. Smart home shows only while it's turned on; a
/// build with neither Home Assistant nor Hue has no such page.
fn pages(smart_home: bool, live_on: bool) -> Vec<Page> {
    let mut p = vec![Page::Home, Page::Appearance, Page::Apps, Page::Sound, Page::Clock, Page::Tray];
    // Live icons only while they're on.
    if live_on {
        p.push(Page::Live);
    }
    if smart_home && (cfg!(feature = "home-assistant") || cfg!(feature = "hue")) {
        p.push(Page::Ha);
    }
    p.extend([Page::Behaviour, Page::Advanced]);
    p
}

/// A page's name, its icon in the rail (Material Design Icons) and the line
/// under its title.
fn info(p: Page) -> (&'static str, &'static str, &'static str) {
    match p {
        Page::Home => (
            t!("Your bar"),
            "dock-bottom",
            t!("Pick a part of the bar to turn its pieces on or off, or drag it to move it."),
        ),
        Page::Appearance => (t!("Appearance"), "palette-outline", t!("Theme, colours and sizes.")),
        Page::Apps => (t!("Apps"), "apps", t!("App buttons, the lines under them, grouping, previews and pins.")),
        Page::Sound => (
            t!("Sound"),
            "volume-high",
            t!("Volume and media on the bar, and switching between speakers and headphones."),
        ),
        Page::Clock => {
            (t!("Clock and batteries"), "clock-outline", t!("The clock's size, and which batteries show on the bar."))
        }
        Page::Tray => {
            (t!("Tray icons"), "tray-full", t!("Every app that has shown a tray icon, and where its icon goes."))
        }
        Page::Live => (
            t!("Live icons"),
            "chart-donut",
            t!("Dials that show a number: on the bar on their own, or in place of an app's icon."),
        ),
        Page::Ha => (
            t!("Smart home"),
            "home-automation",
            t!("Buttons and light sliders on the bar. Nothing connects until a system below is set up."),
        ),
        Page::Behaviour => (t!("Behaviour"), "gesture-tap", t!("When the bar shows, where, and how its panels open.")),
        Page::Advanced => (t!("Advanced"), "wrench-outline", t!("Updates, diagnostics and the settings file.")),
        Page::Maker => (t!("Icon maker"), "pencil-outline", ""),
        Page::Chooser => (t!("Choose a picture"), "image-outline", ""),
    }
}

/// For `--shot settings:<page>`: older names still work.
fn page_named(name: &str) -> Page {
    match name {
        "appearance" | "general" => Page::Appearance,
        "apps" => Page::Apps,
        "sound" => Page::Sound,
        "clock" | "batteries" => Page::Clock,
        "tray" => Page::Tray,
        "live" => Page::Live,
        "ha" | "smarthome" | "pick" => Page::Ha,
        "behaviour" | "behavior" | "items" => Page::Behaviour,
        "advanced" => Page::Advanced,
        _ => Page::Home,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    BarColor,
    BarColorLight,
    HueBridge,
    Url,
    Token,
    MainLight,
    IconSearch,
    Label,
    Entity,
    Sliders,
    Data,
    PreviewDelay,
    PhoneBattery,
    PhoneHome,
    MakerText,
    MakerColour,
    LineColour,
    LiveTrackColour,
    LiveGoneColour,
    LiveUsedColour,
    LiveAheadColour,
    LiveLetterColour,
    /// The rail's search box.
    Search,
    /// The chosen live icon's letters, what its rings show, and its own
    /// colours.
    LiveLetter,
    LiveInner,
    LiveInnerGone,
    LiveOuter,
    LiveOuterGone,
    LiveColour,
    LiveGone,
    LiveAhead,
    LiveTrack,
    LiveLetterCol,
    /// A name for the settings as they stand.
    VersionName,
    /// A name for a new pin set.
    PinSetName,
    /// The chosen menu item: its name, what it opens, the options after.
    ItemName,
    ItemOpens,
    ItemOptions,
    /// The user's name for a battery device.
    BatteryName,
}

const FIELDS: [Field; 39] = [
    Field::BarColor,
    Field::BarColorLight,
    Field::HueBridge,
    Field::Url,
    Field::Token,
    Field::MainLight,
    Field::IconSearch,
    Field::Label,
    Field::Entity,
    Field::Sliders,
    Field::Data,
    Field::PreviewDelay,
    Field::PhoneBattery,
    Field::PhoneHome,
    Field::MakerText,
    Field::MakerColour,
    Field::LineColour,
    Field::LiveTrackColour,
    Field::LiveGoneColour,
    Field::LiveUsedColour,
    Field::LiveAheadColour,
    Field::LiveLetterColour,
    Field::Search,
    Field::LiveLetter,
    Field::LiveInner,
    Field::LiveInnerGone,
    Field::LiveOuter,
    Field::LiveOuterGone,
    Field::LiveColour,
    Field::LiveGone,
    Field::LiveAhead,
    Field::LiveTrack,
    Field::LiveLetterCol,
    Field::VersionName,
    Field::PinSetName,
    Field::ItemName,
    Field::ItemOpens,
    Field::ItemOptions,
    Field::BatteryName,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tog {
    Follow,
    Borderless,
    Trace,
    Group,
    Previews,
    DragRearrange,
    PreviewTitles,
    SyncPins,
    Keyboard,
    OwnStart,
    Peek,
    WinNumbers,
    NowPlaying,
    Autostart,
    CheckUpdates,
    AllMonitors,
    MonitorApps,
    AirPods,
    BluetoothRescue,
    SmartHome,
    BarMedia,
    BarVolume,
    BarOutputs,
    SwitcherPaired,
    SwitcherRecent,
    Notifications,
    PcBattery,
    Language,
    Camera,
    Quick,
    DragToApp,
    Badges,
    HoverNames,
    DeadZone,
    HoverPanels,
    ShowDeadZones,
    Playing,
    SwitchMic,
    /// This PC's value `i` of `live_icon::PC_VALUES`: a live icon of its
    /// own on the bar.
    Pc(u8),
    /// The chosen live icon on the bar on its own.
    LiveBar,
    /// Your bar shows what's off.
    ShowOff,
    /// The chosen live icon has a look of its own.
    LiveOwnLook,
    Mic,
    Airplane,
    NightLight,
    Focus,
    /// Live icons in use at all.
    LiveOn,
    /// Live icon `i` on the bar on its own.
    LiveIcon(u16),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    /// Back to the settings as last saved, staying open.
    Reset,
    MakerUse,
    MakerOwn,
    MakerBack,
    Pick,
    PickLight,
    ResetLook,
    QuickStart,
    Guided,
    Apply,
    RestartNow,
    Back,
    Next,
    HueFind,
    HuePair,
    /// Show or close the list of smart home devices under a box.
    PickFor(Field),
    /// The `icons` folder, in Explorer.
    OpenIcons,
    /// The icon chooser: a picture from anywhere, or make an icon instead;
    /// and from the maker, the chooser.
    PictureFile,
    MakeIcon,
    ChoosePicture,
    /// The bar menu's own items: add one, remove the chosen one, browse for
    /// what it opens.
    ItemAdd,
    ItemRemove,
    ItemBrowse,
    /// Put an app on one of the grouping lists, from a menu.
    GroupAdd(AppList),
    ReplaceToken,
    ImportPins,
    /// Tray icons on the bar or behind the arrow, as Windows has them.
    TrayMatch,
    Add,
    Remove,
    Save,
    Cancel,
    /// Open nimblebar.ini, or the live-values folder, in Windows.
    OpenIni,
    /// The settings to a file, and from one.
    Backup,
    Import,
    /// `nimblebar.log`, in Notepad.
    OpenLog,
    /// Windows' own taskbar settings page.
    WinTaskbar,
    /// Look for a newer version; put the one found in place.
    UpdateCheck,
    UpdateInstall,
    OpenValues,
    /// Add a live icon, or remove the chosen one.
    LiveAdd,
    LiveRemove,
    /// The chosen live icon in place of an app's icon: a menu of apps.
    LiveUseFor,
    /// Show or hide System control's order, to change it.
    SysArrange,
    /// Earlier and named versions, and every setting back to how it
    /// starts.
    Versions,
    ResetAll,
    SaveVersion,
    CancelVersion,
    /// Pin sets: name a new one, make it, or don't.
    NewPinSet,
    CreatePinSet,
    CancelPinSet,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Rail(Page),
    Tog(Tog),
    Act(Act),
    Theme,
    Language,
    Mode(usize),
    StartPos(usize),
    /// 0: the bar stays on screen, 1: it hides.
    Stay(usize),
    /// Which edge of the screen the bar is on, by its place in `Edge::ALL`.
    BarEdge(usize),
    AppWheel(usize),
    MiddleClick(usize),
    OutDev(usize, usize),
    Paired(usize),
    Click(usize),
    Open(usize),
    Row(usize),
    Handle(usize),
    Icon(usize),
    PinRemove(usize),
    /// Pin set `i`'s row: put it on the bar, or take the set away.
    SetUse(usize),
    SetRemove(usize),
    /// Tray page row `r`: where it goes (0 taskbar, 1 overflow, 2 hidden).
    TrayPlace(usize, usize),
    TrayGroup(usize),
    /// Tray page row `r`'s icon menu: own image, dim amount.
    TrayLook(usize),
    TrayUp(usize),
    TrayDown(usize),
    TrayForget(usize),
    /// Tray group `g`'s "behind its own arrow" toggle.
    GroupArrow(usize),
    Slider(Sl),
    Thumb,
    MakerColour(usize),
    MakerEmoji(usize),
    MakerShape(usize),
    MakerScope(usize),
    Launch(usize),
    PickColour(Field),
    ClearColour(Field),
    Place(usize),
    /// A page heading in the search results, or a link to a page.
    GoTo(Page),
    /// A part of the bar on Your bar; `None`: the whole bar.
    Part(Option<Block>),
    /// 0: the hidden icons' arrow on the tray's left, 1: right.
    TrayArrow(usize),
    AirPodsCase(usize),
    /// Move System control's piece `i` earlier or later.
    SysUp(usize),
    SysDown(usize),
    /// Live icon `i` in the list.
    LiveRow(usize),
    /// Its On the bar switch.
    LiveRowBar(usize),
    /// The menu of what a ring shows: 0 inner, 1 its time gone, 2 outer,
    /// 3 its time gone.
    LiveChoose(u8),
    /// Picture `i` of the `icons` folder.
    Picture(usize),
    /// Device `i` in the list under a box.
    PickRow(usize),
    /// Menu item `i` in its list.
    ItemRow(usize),
    /// Battery device `i`: rename it (or be done), show or hide it.
    BatteryRename(usize),
    BatteryShow(usize),
    /// The percent a battery device shows below; without one, the default.
    BatteryBelow(Option<usize>),
    /// Entry `i` of a grouping list: change it, take it off.
    Chip(AppList, usize),
    Layer(usize),
    ChipRemove(AppList, usize),
}

/// A slider: a number setting with a tick at its default.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Sl(config::Range, bool);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tone {
    Normal,
    Dim,
    /// A note: small, dim and wrapped onto as many lines as it needs.
    Note,
}

#[derive(Clone, Debug)]
enum Draw {
    Section(String),
    /// The panel behind a section's rows.
    Card,
    Text(String, Tone),
    Field(Field),
    Toggle(Tog, &'static str),
    /// A toggle whose words are made at layout (a live icon's name).
    ToggleText(Tog, String),
    Button(Act, &'static str),
    /// A button in the accent colour: the one to press.
    Accent(Act, &'static str),
    /// The note at the top naming changes that need a restart.
    Banner(String),
    Swatch(bool),
    /// A colour box's swatch: opens Windows' colour picker.
    ColourSwatch(Field),
    /// Clear a colour box back to its default.
    ColourClear(Field),
    Theme,
    Language,
    Modes,
    /// Start button position: Centred, Left, Hidden.
    StartPos,
    Stay,
    BarEdge,
    /// The wheel over an app button: Volume, Switch windows, Shift switches.
    AppWheel,
    /// Middle-click on an app button: New window, Close window.
    MiddleClick,
    /// Output device `i`'s icon: Speaker, Headphones, Wireless, Hidden.
    OutDev(usize),
    /// Paired Bluetooth device `i` (`Form::paired`): offered in the
    /// switcher or not.
    Paired(usize),
    /// The selected button's left-click when it has sliders.
    Click,
    /// When its sliders open: on hover or on right-click.
    Open,
    Frame,
    Row(usize),
    BigIcon,
    Cell(usize),
    IconName,
    Pin(usize),
    /// A pin set's row.
    SetRow(usize),
    TrayRow(usize),
    GroupRow(usize),
    Slider(Sl),
    /// The icon being made, large, and at the tray's size on the bar's colour.
    MakerPreview,
    /// A sample live icon drawn with the sliders as they stand.
    LivePreview,
    /// How a starting app shows: Inward, Grow, Sweep, Pulse.
    Launch,
    /// Where block `i` of `placement::Block::ALL` goes: a menu.
    Place(usize),
    /// Background colour `i` of `icon_maker::palette()`.
    MakerColour(usize),
    /// Emoji `i` of `icon_maker::EMOJI`.
    MakerEmoji(usize),
    /// Circle, rounded square, none.
    MakerShape,
    /// This copy only, or every copy of the app.
    MakerScope,
    /// A page's title, at its top.
    Title(String),
    /// A page's name over its matches, in the search results.
    PageHead(Page),
    /// A button that opens another page.
    Link(Page, &'static str),
    /// Your bar's picture of the bar.
    BarPreview,
    /// The brackets naming each part under the picture.
    Brackets,
    /// A button that opens a menu: its words and a down arrow.
    Menu(Act, &'static str),
    /// When AirPods show: as other devices, always, below 80%, below 50%.
    AirPodsCase,
    /// System control's piece `i`, in its order, with arrows to move it.
    SysRow(usize),
    /// The hidden tray icons' arrow: Left, Right.
    TrayArrow,
    /// Live icon `i` in the list: its look now, what it shows, its values.
    LiveRow(usize),
    /// The chosen live icon, large and at the bar's size.
    LiveBig,
    /// The Choose button beside a ring's box, and the ring's value now.
    LiveChoose(u8),
    LiveReading(u8),
    /// Picture `i` of the `icons` folder: in the icon grid, or larger with
    /// its name.
    Picture(usize),
    PictureTile(usize),
    PickRow(usize),
    ItemRow(usize),
    BatteryRow(usize),
    /// The row above them: the percent they show below.
    BatteryDefault,
    /// Entry `i` of a grouping list, in words.
    Chip(AppList, usize, String),
    /// One layer of a live icon, to choose.
    Layer(usize, &'static str),
}

/// What one piece of Your bar's picture shows.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Look {
    /// A Material Design Icon, by name, at the bar's MDI size.
    Glyph(&'static str),
    /// A Segoe Fluent glyph at `dip` bar DIPs; dimmer when `dim`, as the
    /// bar draws Task View.
    Fluent(&'static str, i32, bool),
    /// The bar's own Start button: four squares.
    Start,
    /// The keyboard language's two lines.
    Lang,
    /// The bar's battery `i` (a low one, or one always shown).
    Battery(usize),
    /// A spacer or divider among the apps (`true`: a divider).
    Sep(bool),
    /// The bar's app button `i`.
    App(usize),
    /// A made-up app: its icon, running, focused.
    SampleApp(&'static str, bool, bool),
    /// Live icon `i` of the ones set up.
    Live(usize),
    SampleLive,
    /// Tray icon `i` on the bar now.
    Tray(usize),
    /// Smart home button `i`.
    Smart(usize),
    Slider,
    Clock,
}

/// A piece of the picture: the part of the bar it belongs to, the switch it
/// shows (lit when that switch is under the pointer), whether it's on, and
/// where it sits in client coordinates.
struct Part {
    block: Block,
    tog: Option<Tog>,
    on: bool,
    r: RECT,
    look: Look,
}

/// The bar laid out for Your bar's picture, in the real bar's pixels: the
/// scale into the picture (n / d), the bar's width with its empty spaces
/// cut, and each piece (part, switch, on, x, width, look).
struct PicLayout {
    n: i32,
    d: i32,
    width: i32,
    /// The size of the app icons, smaller than set when the bar is full.
    app_icon: i32,
    pieces: Vec<(Block, Option<Tog>, bool, i32, i32, Look)>,
}

/// What Your bar's picture needs of the real bar: its screen's width and
/// DPI, and what system control shows now.
#[derive(Default)]
struct BarGeo {
    mon_w: i32,
    dpi: u32,
    batteries: Vec<crate::battery::Reading>,
    lang: Option<(String, String)>,
    wifi: bool,
    bt: bool,
    volume: f64,
}

/// A piece before it's placed: its switch, on, width (in the real bar's
/// pixels), look.
type Piece = (Option<Tog>, bool, i32, Look);

/// The span of a part of the bar in the picture.
fn block_rect(parts: &[Part], b: Block) -> Option<RECT> {
    parts.iter().filter(|p| p.block == b).map(|p| p.r).reduce(|a, c| RECT {
        left: a.left.min(c.left),
        top: a.top.min(c.top),
        right: a.right.max(c.right),
        bottom: a.bottom.max(c.bottom),
    })
}

struct Item {
    /// In page coordinates: x from the content's left edge, y from its top
    /// before scrolling.
    r: RECT,
    d: Draw,
}

/// What the window edits, as typed so far.
struct Form {
    e: Editable,
    token: String,
    token_saved: bool,
    replace_token: bool,
    sel: Option<usize>,
    query: String,
    results: Vec<&'static str>,
    /// Output devices to offer icons for: (name, is Bluetooth), the ones
    /// Windows has now plus any the file names.
    outs: Vec<(String, crate::outputs::DevIcon)>,
    status: String,
    /// What the Smart home page says about the Hue bridge (finding,
    /// pairing), and whether a search or pairing is running.
    hue_status: String,
    hue_busy: bool,
    /// The bridge's lights, rooms and scenes, for the Pick menus:
    /// (entity, name, kind), read from the bridge when the page opens.
    hue_list: Vec<(String, String, &'static str)>,
    hue_loading: bool,
    /// Paired Bluetooth audio devices, to tick for the switcher.
    paired: Vec<String>,
    /// First run: choosing how to start, or walking through the pages.
    first: First,
    /// The icon being made, on the Maker page.
    maker: Option<Maker>,
    /// What the search box holds; the page shows matches while it isn't
    /// empty.
    search: String,
    /// The live icon being edited, by its place in `e.live_icons`.
    live_sel: Option<usize>,
    /// Which layer the live icons' look sliders are for.
    live_layer: usize,
    /// Your bar shows every part's pieces that are off, faint; on as the
    /// window opens (for this window only).
    show_off: bool,
    /// Naming a version of the settings, and the name so far.
    naming: bool,
    /// System control's order showing, to change it.
    sys_arrange: bool,
    version_name: String,
    /// Pin sets, as the bar has them: every set's name and the one
    /// on the bar. `e.pins` lists that one's pins.
    pin_sets: Vec<String>,
    pin_set: String,
    /// Pins taken out of the list (their specs), unpinned when saved.
    unpinned: Vec<String>,
    /// Naming a new pin set, and the name so far.
    set_naming: bool,
    set_name: String,
    /// The lists that choose instead of typing (`pickers.rs`).
    pick: pickers::Picking,
}

/// An icon being made for a tray app.
struct Maker {
    target: tray::Target,
    /// For this copy of the app only, not every copy.
    for_one: bool,
    spec: crate::icon_maker::Spec,
    /// The colour box's text, which may not read as a colour yet.
    colour: String,
    /// Where Back goes; `None`: the window was opened for this, so it closes.
    back: Option<Page>,
    /// For an app button, by its app id, not a tray icon.
    app: Option<String>,
    /// The big preview, drawn again only when the icon changes:
    /// (what it shows, size, premultiplied pixels).
    preview: RefCell<Option<(crate::icon_maker::Spec, i32, Vec<u32>)>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum First {
    No,
    /// The welcome: Set it up (recommended) or Quick start.
    Choose,
    /// Walking through the pages with Back and Next.
    Guided,
}

enum Drag {
    Thumb {
        grab_y: i32,
        start: i32,
    },
    Row,
    Slider(Sl),
    /// A part of the bar on Your bar, grabbed at client x `from`, now at `x`.
    Part {
        b: Block,
        from: i32,
        x: i32,
    },
}

struct Fonts {
    body: HFONT,
    bold: HFONT,
    small: HFONT,
    section: HFONT,
    title: HFONT,
    mdi_row: HFONT,
    mdi_small: HFONT,
    mdi_big: HFONT,
    mdi_cell: HFONT,
    glyph: HFONT,
    /// The emoji grid's (drawn in one colour here; the icon itself is in
    /// colour).
    emoji: HFONT,
}

impl Fonts {
    fn new(dpi: u32) -> Fonts {
        let p = |d: i32| px(d, dpi);
        Fonts {
            body: super::surface::text_font(p(14), 400),
            bold: super::surface::text_font(p(14), 600),
            small: super::surface::text_font(p(12), 400),
            section: super::surface::text_font(p(15), 600),
            title: super::surface::text_font(p(26), 600),
            mdi_row: font(p(20), 400, crate::mdi::FAMILY),
            mdi_small: font(p(12), 400, crate::mdi::FAMILY),
            mdi_big: font(p(28), 400, crate::mdi::FAMILY),
            mdi_cell: font(p(22), 400, crate::mdi::FAMILY),
            glyph: font(p(10), 400, super::surface::glyph_family()),
            emoji: font(p(22), 400, "Segoe UI Emoji"),
        }
    }

    fn delete(&self) {
        for h in [
            self.body,
            self.bold,
            self.small,
            self.section,
            self.title,
            self.mdi_row,
            self.mdi_small,
            self.mdi_big,
            self.mdi_cell,
            self.glyph,
            self.emoji,
        ] {
            delete_font(h);
        }
    }
}

struct Win {
    hwnd: HWND,
    dpi: u32,
    theme: &'static Theme,
    fonts: Fonts,
    surface: Option<Surface>,
    meter: Option<Surface>,
    field_brush: HBRUSH,
    path: PathBuf,
    old_text: String,
    /// The bar's colour when the window opened, restored on Cancel.
    original: Rgb,
    /// The sliders' values when it opened, likewise.
    original_sliders: config::Sliders,
    saved: bool,
    /// The bar's settings when the window opened, or at the last Apply:
    /// what Cancel puts back.
    original_cfg: config::Config,
    /// The file's text as last written (or as it would be written when the
    /// window opened): the form differs from it when there's something to save.
    applied_text: String,
    /// Changed settings that only take effect after a restart.
    restart: Vec<&'static str>,
    custom: [COLORREF; 16],
    page: Page,
    scroll: i32,
    form: Form,
    items: Vec<Item>,
    content_h: i32,
    edits: Vec<(Field, HWND)>,
    /// The Tray page's rows and groups, read when it's laid out.
    trows: Vec<tray::Row>,
    tgroups: Vec<(String, bool)>,
    hover: Option<Hit>,
    /// The part with the keyboard.
    focus: access::Focus,
    pressed: Option<Hit>,
    drag: Option<Drag>,
    tracking: bool,
    /// Your bar's chosen part; `None`: the whole bar.
    home_sel: Option<Block>,
    /// What Your bar's picture shows, read when the page is laid out: the
    /// bar's app buttons, its tray icons and the live icons set up.
    bar_apps: Vec<super::tasks::TaskButton>,
    /// Each app button's own dim setting (0: as every app icon).
    bar_app_dims: Vec<u8>,
    /// The tray icons on the bar: icon, its own image, its own dim.
    bar_tray: Vec<(HICON, Option<String>, u8)>,
    live_list: Vec<crate::live_icon::LiveIcon>,
    /// Each app button's own icon setting (a live icon, an image).
    bar_app_icons: Vec<Option<config::AppIcon>>,
    /// Whether each app button's app is playing sound.
    bar_app_playing: Vec<bool>,
    /// The bar's row of apps with its spacers and dividers.
    bar_row: Vec<super::tasks::RowItem>,
    /// The real bar's screen and what its system control shows.
    geo: BarGeo,
    /// The picture's fonts, by pixel size and family.
    pfonts: RefCell<Vec<(i32, &'static str, HFONT)>>,
    /// The width Your bar's picture gets: all the page has, wider than
    /// its text.
    pic_w: i32,
    /// When the starting-app examples began, for their animation.
    anim0: std::time::Instant,
    /// Whether their timer runs.
    animating: bool,
    /// The page's content width, from the last layout.
    cw: i32,
    /// The `icons` folder's pictures, and their thumbnails: `None` while
    /// one loads or when it can't be opened.
    pictures: Vec<String>,
    thumbs: std::collections::HashMap<String, Option<Vec<u32>>>,
    /// Battery devices: name, and level if it reports now.
    bat_rows: Vec<(String, Option<u8>)>,
}

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
    static OPEN: Cell<isize> = const { Cell::new(0) };
    /// Set while the window itself fills the text boxes: their `EN_CHANGE`
    /// isn't the user typing.
    static SYNCING: Cell<bool> = const { Cell::new(false) };
    /// For `WM_CTLCOLOREDIT`, readable without borrowing the window.
    static EDIT_COLORS: Cell<Option<(HBRUSH, Rgb, Rgb)>> = const { Cell::new(None) };
    /// The page shown last, for this run (kept in a variable, not stored).
    static LAST_PAGE: Cell<Page> = const { Cell::new(Page::Home) };
}

fn with_win<R>(f: impl FnOnce(&mut Win) -> R) -> Option<R> {
    WIN.with(|w| w.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn text_of(h: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(h);
        let mut buf = vec![0u16; n.max(0) as usize + 1];
        let got = GetWindowTextW(h, &mut buf);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

fn set_text(h: HWND, s: &str) {
    let w = wide(s);
    unsafe {
        let _ = SetWindowTextW(h, PCWSTR(w.as_ptr()));
    }
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

fn inset(r: RECT, dx: i32, dy: i32) -> RECT {
    RECT { left: r.left + dx, top: r.top + dy, right: r.right - dx, bottom: r.bottom - dy }
}

fn offset(r: RECT, dx: i32, dy: i32) -> RECT {
    RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy }
}

fn resolve_path(p: &str) -> PathBuf {
    let p = PathBuf::from(p.trim());
    if p.is_absolute() {
        p
    } else {
        settings_dir().join(p)
    }
}

pub fn register(hinst: HINSTANCE) {
    let n = wide(CLASS);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_DBLCLKS,
        lpfnWndProc: Some(proc_),
        hInstance: hinst,
        // The program's own (build.rs). Windows picks the small one from it.
        hIcon: unsafe { LoadIconW(Some(hinst), PCWSTR(1 as _)) }.unwrap_or_default(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        lpszClassName: PCWSTR(n.as_ptr()),
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) };
}

/// `area` of the main monitor without the bar, which stays up while this
/// window is in front.
fn clear_of_bar(area: RECT) -> RECT {
    super::with_app(|a| a.edge().clear_of(area.into(), a.bar_rect().into()).into()).unwrap_or(area)
}

/// The main monitor without the space Windows keeps for taskbars.
fn main_work_area() -> RECT {
    let mut wa = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut wa as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    wa
}

/// The settings window, if open (failure messages are routed to it).
pub fn hwnd_if_open() -> Option<HWND> {
    let h = OPEN.with(Cell::get);
    (h != 0).then(|| hwnd(h))
}

/// Open the window, or bring it to the front if it's already open. `quiet`
/// (for `--shot`): off-screen, without focus and without a task button.
pub fn open(hinst: HINSTANCE, theme: &'static Theme, fill: Rgb, dpi: u32, quiet: bool) {
    if let Some(h) = hwnd_if_open() {
        if !quiet {
            unsafe {
                let _ = ShowWindow(h, SW_RESTORE);
                let _ = SetForegroundWindow(h);
            }
        }
        return;
    }
    let path = settings_dir().join("nimblebar.ini");
    let old_text = match crate::files::read_text(&path) {
        crate::files::Text::Read(t) => t,
        crate::files::Text::Missing => String::new(),
        // There, and not readable: a window opened on an empty form would
        // save the defaults over it. So it stays closed, and says why.
        crate::files::Text::Unreadable(why) => {
            if let Some(l) = super::util::LOG.get() {
                l.error(format!("settings: {} couldn't be read ({why}); the settings window stays closed and the file is left as it is", path.display()));
            }
            if !quiet {
                let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
                    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK};
                    let text = wide(&tf!("NimbleBar can't read its settings file, so the settings window stays closed and the file is left as it is.\n\n{path}\n{why}\n\nIf you edited it by hand, save it as UTF-8 text and restart NimbleBar. Or move the file somewhere else and restart NimbleBar to start again from the defaults.", path = path.display(), why = why));
                    let caption = wide(t!("NimbleBar settings"));
                    unsafe {
                        MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(caption.as_ptr()), MB_OK | MB_ICONWARNING);
                    }
                });
            }
            return;
        }
    };
    let mut e = config::editable(&old_text);
    // No settings file yet: a first run, with a new install's defaults.
    let first_run = !path.exists();
    if first_run {
        config::new_install_defaults(&mut e);
        // As Windows' own taskbar, until answered on the welcome.
        e.stay_on_screen = super::with_app(|a| a.cfg.stay_on_screen).unwrap_or(false);
        if super::app::windows_small_buttons() {
            config::small_apps(&mut e.sliders);
        }
    }
    let status = String::new();
    let token_saved = !e.token_file.trim().is_empty() && resolve_path(&e.token_file).exists();
    e.autostart = super::autostart::is_on();
    // What's pinned is the bar's pin set, not the settings file's.
    let (pin_sets, pin_set, pins) =
        super::with_app(|a| (a.pin_sets.clone(), a.pin_set.clone(), a.tasks.pin_lines())).unwrap_or_default();
    e.pins = pins;
    let form = Form {
        pick: Default::default(),
        token: String::new(),
        token_saved,
        replace_token: false,
        sel: None,
        query: String::new(),
        results: Vec::new(),
        outs: {
            let mut v: Vec<(String, crate::outputs::DevIcon)> =
                super::with_app(|a| a.mixer.outputs.iter().map(|o| (o.name.clone(), o.icon())).collect())
                    .unwrap_or_default();
            for (n, _) in &e.output_devices {
                if !v.iter().any(|(m, _)| m.eq_ignore_ascii_case(n)) {
                    v.push((n.clone(), crate::outputs::default_icon(n, false, false)));
                }
            }
            v
        },
        status,
        hue_status: String::new(),
        hue_busy: false,
        hue_list: Vec::new(),
        hue_loading: false,
        first: if first_run { First::Choose } else { First::No },
        maker: None,
        search: String::new(),
        live_sel: None,
        live_layer: 0,
        show_off: true,
        naming: false,
        sys_arrange: false,
        version_name: String::new(),
        pin_sets,
        pin_set,
        unpinned: Vec::new(),
        set_naming: false,
        set_name: String::new(),
        paired: {
            let mut v: Vec<String> =
                super::with_app(|a| a.bt_devices.iter().map(|d| d.name.clone()).collect()).unwrap_or_default();
            for n in &e.paired_devices {
                if !v.iter().any(|m| m.eq_ignore_ascii_case(n)) {
                    v.push(n.clone());
                }
            }
            v
        },
        e,
    };

    let p = |d: i32| px(d, dpi);
    let wa = clear_of_bar(main_work_area());
    let (w, h) = (p(1280).min(wa.right - wa.left), p(880).min(wa.bottom - wa.top));
    let mut x = wa.left + (wa.right - wa.left - w) / 2;
    let y = wa.top + (wa.bottom - wa.top - h) / 2;
    if quiet {
        // Past the right edge of every monitor.
        x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) } + 64;
    }
    let class = wide(CLASS);
    let title = wide(t!("NimbleBar settings"));
    let ex = if quiet { WS_EX_CONTROLPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE } else { WS_EX_CONTROLPARENT };
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            ex,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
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

    let fonts = Fonts::new(dpi);
    let mut edits = Vec::new();
    for f in FIELDS {
        let style = WS_CHILD
            | WS_TABSTOP
            | WINDOW_STYLE(ES_AUTOHSCROLL as u32 | if f == Field::Token { ES_PASSWORD as u32 } else { 0 });
        let c = wide("EDIT");
        let h = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(c.as_ptr()),
                PCWSTR::null(),
                style,
                0,
                0,
                10,
                10,
                Some(hwnd),
                Some(HMENU(f.id() as isize as *mut _)),
                Some(hinst),
                None,
            )
        }
        .unwrap_or_default();
        let cue = wide(f.cue());
        unsafe {
            SendMessageW(h, WM_SETFONT, Some(WPARAM(fonts.body.0 as usize)), Some(LPARAM(1)));
            SendMessageW(h, EM_SETCUEBANNER, Some(WPARAM(0)), Some(LPARAM(cue.as_ptr() as isize)));
        }
        edits.push((f, h));
    }
    let page = LAST_PAGE.with(Cell::get);
    let applied_text = config::write(&form.e, &old_text);
    let win = Win {
        hwnd,
        dpi,
        theme,
        fonts,
        surface: None,
        meter: Surface::new(1, 1),
        field_brush: HBRUSH::default(),
        path,
        old_text,
        original: fill,
        original_sliders: form.e.sliders,
        saved: false,
        original_cfg: super::with_app(|a| a.cfg.clone()).unwrap_or_default(),
        applied_text,
        restart: Vec::new(),
        custom: [COLORREF(0); 16],
        page,
        scroll: 0,
        form,
        items: Vec::new(),
        content_h: 0,
        edits,
        trows: Vec::new(),
        tgroups: Vec::new(),
        hover: None,
        pressed: None,
        drag: None,
        tracking: false,
        focus: Default::default(),
        home_sel: None,
        bar_apps: Vec::new(),
        bar_app_dims: Vec::new(),
        bar_tray: Vec::new(),
        live_list: Vec::new(),
        bar_app_icons: Vec::new(),
        bar_app_playing: Vec::new(),
        bar_row: Vec::new(),
        geo: BarGeo { mon_w: 1920, dpi, ..Default::default() },
        pfonts: RefCell::new(Vec::new()),
        pic_w: 0,
        anim0: std::time::Instant::now(),
        animating: false,
        cw: 0,
        pictures: Vec::new(),
        thumbs: Default::default(),
        bat_rows: Vec::new(),
    };
    WIN.with(|w| *w.borrow_mut() = Some(win));
    OPEN.with(|o| o.set(hval(hwnd)));
    with_win(|w| w.apply_theme());
    sync_edits();
    with_win(|w| w.relayout());
    unsafe {
        if quiet {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// For `--shot`: show `page` (see `page_named`) with button `row`
/// selected and scrolled down `scroll` pixels (as far as it goes), in a
/// window opened quietly.
pub fn show_page(page: &str, row: Option<usize>, scroll: Option<i32>) {
    let find = page.strip_prefix("find=");
    let p = page_named(page);
    with_win(|w| {
        w.page = p;
        w.scroll = 0;
        if let Some(words) = find {
            w.form.search = words.to_string();
        }
        if let Some(r) = row.filter(|r| *r < w.form.e.buttons.len()) {
            w.form.sel = Some(r);
            w.form.query.clear();
        }
        w.relayout();
    });
    pickers::shot_page(page);
    with_win(|w| {
        if let Some(v) = scroll {
            // Laid out once to know how far the page goes; again to
            // place everything (and the text boxes) at the new scroll.
            w.scroll = v.max(0);
            w.relayout();
        }
    });
    sync_edits();
}

/// Close the window as Cancel would (also for `--shot`).
pub fn close_window() {
    close();
}

/// Put each text box's value from the form into its control.
fn sync_edits() {
    let Some(list) = with_win(|w| w.edits.iter().map(|(f, h)| (*h, w.form.text(*f))).collect::<Vec<_>>()) else {
        return;
    };
    SYNCING.with(|s| s.set(true));
    for (h, t) in list {
        if text_of(h) != t {
            set_text(h, &t);
        }
    }
    SYNCING.with(|s| s.set(false));
}

impl Win {
    fn p(&self, d: i32) -> i32 {
        px(d, self.dpi)
    }

    fn client(&self) -> RECT {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        rc
    }

    fn footer(&self) -> RECT {
        let c = self.client();
        RECT { top: c.bottom - self.p(FOOTER_H), ..c }
    }

    fn view(&self) -> RECT {
        let c = self.client();
        RECT { left: self.p(RAIL_W) + 1, top: self.sticky_h(), right: c.right, bottom: c.bottom - self.p(FOOTER_H) }
    }

    /// Whether the page keeps a picture of the bar at its top while it
    /// scrolls, so every change shows there as well as on the bar.
    fn sticky(&self) -> bool {
        matches!(self.page, Page::Appearance | Page::Apps | Page::Sound | Page::Clock | Page::Tray | Page::Live)
            && !self.searching()
            && self.form.first != First::Choose
    }

    fn sticky_h(&self) -> i32 {
        if self.sticky() {
            self.preview_h(self.pic_w) + self.p(12)
        } else {
            0
        }
    }

    /// The sticky picture, in client coordinates.
    fn sticky_rect(&self) -> RECT {
        rect(self.p(RAIL_W) + 1 + self.p(PAD), self.p(6), self.pic_w, self.preview_h(self.pic_w))
    }

    /// Where page coordinates start, in client coordinates.
    fn origin(&self) -> (i32, i32) {
        let v = self.view();
        (v.left + self.p(PAD), v.top + self.p(4) - self.scroll)
    }

    fn to_client(&self, r: RECT) -> RECT {
        let (x, y) = self.origin();
        offset(r, x, y)
    }

    /// The search box at the rail's top, in client coordinates.
    fn search_rect(&self) -> RECT {
        rect(self.p(12), self.p(14), self.p(RAIL_W - 24), self.p(CTRL_H))
    }

    /// Whether the search box shows: not while making an icon or walking
    /// through the first-run setup.
    fn search_shown(&self) -> bool {
        !matches!(self.page, Page::Maker | Page::Chooser) && self.form.first == First::No
    }

    fn searching(&self) -> bool {
        self.search_shown() && !crate::settings_search::words(&self.form.search).is_empty()
    }

    fn rail_items(&self) -> Vec<(Page, RECT)> {
        let (x, w, h) = (self.p(10), self.p(RAIL_W - 20), self.p(36));
        let top = self.p(14 + CTRL_H + 14);
        pages(self.form.e.smart_home, self.form.e.live_on)
            .into_iter()
            .enumerate()
            .map(|(i, pg)| (pg, rect(x, top + i as i32 * (h + self.p(2)), w, h)))
            .collect()
    }

    /// The footer's buttons, right to left from the edge, each with its
    /// label and whether it's the accent one. Normally Save and Cancel; in
    /// the guided setup Next (Finish on the last page), Back and "Finish
    /// with defaults"; none on the welcome.
    fn footer_buttons(&self) -> Vec<(Act, RECT, &'static str, bool)> {
        let list: Vec<(Act, &'static str, bool)> = if self.page == Page::Chooser {
            vec![(Act::MakerBack, t!("Done"), true)]
        } else if self.page == Page::Maker {
            vec![
                (Act::MakerUse, t!("Use this icon"), true),
                (
                    Act::MakerBack,
                    if self.form.maker.as_ref().is_some_and(|m| m.back.is_none()) { t!("Cancel") } else { t!("Back") },
                    false,
                ),
            ]
        } else {
            match self.form.first {
                First::Choose => Vec::new(),
                First::Guided if self.guided_last() => {
                    vec![(Act::Save, t!("Finish"), true), (Act::Back, t!("Back"), false)]
                }
                First::Guided => vec![
                    (Act::Next, t!("Next"), true),
                    (Act::Back, t!("Back"), false),
                    (Act::Save, t!("Finish with defaults"), false),
                ],
                First::No => vec![
                    (Act::Apply, t!("Apply"), false),
                    (Act::Reset, t!("Reset"), false),
                    (Act::Cancel, t!("Cancel"), false),
                    (Act::Save, t!("Save and exit"), true),
                ],
            }
        };
        let f = self.footer();
        let h = self.p(CTRL_H + 2);
        let y = f.top + (f.bottom - f.top - h) / 2;
        let meter = self.meter.as_ref();
        let wid = |s: &str| meter.map(|m| m.text_size(self.fonts.body, s).0).unwrap_or(100) + self.p(34);
        let mut right = f.right - self.p(PAD);
        let mut out = Vec::new();
        for (a, text, accent) in list {
            let w = wid(text);
            out.push((a, rect(right - w, y, w, h), text, accent));
            right -= w + self.p(10);
        }
        out
    }

    /// The pages the guided setup walks through, in order.
    fn guided_pages(&self) -> Vec<Page> {
        let mut p = vec![Page::Home, Page::Appearance, Page::Apps, Page::Sound];
        if pages(self.form.e.smart_home, self.form.e.live_on).contains(&Page::Ha) {
            p.push(Page::Ha);
        }
        p
    }

    fn guided_last(&self) -> bool {
        self.guided_pages().last() == Some(&self.page)
    }

    fn thumb(&self) -> Option<RECT> {
        let v = self.view();
        let vh = v.bottom - v.top;
        if self.content_h <= vh {
            return None;
        }
        let th = (vh * vh / self.content_h).max(self.p(36));
        let range = self.content_h - vh;
        let y = v.top + (vh - th) * self.scroll / range.max(1);
        Some(rect(v.right - self.p(SCROLL_W) + self.p(3), y, self.p(SCROLL_W - 6), th))
    }

    /// Theme colours on the window: title bar, text boxes.
    fn apply_theme(&mut self) {
        let th = self.theme;
        unsafe {
            let set = |attr: u32, v: u32| {
                let _ =
                    DwmSetWindowAttribute(self.hwnd, DWMWINDOWATTRIBUTE(attr as i32), &v as *const _ as *const _, 4);
            };
            set(20, th.dark as u32); // immersive dark mode
            set(34, th.border.colorref()); // border colour (Windows 11)
            set(35, th.elev.colorref()); // caption colour
            set(36, th.fg.colorref()); // caption text colour
            if !self.field_brush.is_invalid() {
                let _ = DeleteObject(self.field_brush.into());
            }
            self.field_brush = CreateSolidBrush(COLORREF(th.bg.colorref()));
        }
        EDIT_COLORS.with(|c| c.set(Some((self.field_brush, th.fg, th.bg))));
        for (_, h) in &self.edits {
            unsafe {
                let _ = InvalidateRect(Some(*h), None, true);
            }
        }
    }

    /// Run the examples' timer only while one is in view (the window
    /// draws nothing on its own otherwise).
    fn update_anim(&mut self) {
        let v = self.view();
        let want = self.items.iter().any(|it| {
            matches!(it.d, Draw::Launch) && {
                let r = self.to_client(it.r);
                r.bottom > v.top && r.top < v.bottom
            }
        });
        if want != self.animating {
            self.animating = want;
            unsafe {
                if want {
                    SetTimer(Some(self.hwnd), TIMER_ANIM, 33, None);
                } else {
                    let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
                }
            }
        }
    }

    fn edit(&self, f: Field) -> HWND {
        self.edits.iter().find(|(x, _)| *x == f).map(|(_, h)| *h).unwrap_or_default()
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn set_scroll(&mut self, v: i32) {
        let vh = self.view().bottom - self.view().top;
        let v = v.clamp(0, (self.content_h - vh).max(0));
        if v != self.scroll {
            self.scroll = v;
            self.place_edits();
            self.update_anim();
            self.invalidate();
        }
    }

    /// A slider's track (with room for the knob at both ends) and the
    /// space for its value on the right.
    fn slider_parts(&self, r: RECT) -> (RECT, RECT) {
        let value_w = self.p(64);
        let k = self.p(10);
        (
            RECT { left: r.left + k, right: r.right - value_w - k, ..r },
            RECT { left: r.right - value_w + self.p(8), ..r },
        )
    }

    /// Move slider `sl` to client x; returns the new values if it changed.
    fn slide(&mut self, sl: Sl, x: i32) -> Option<config::Sliders> {
        let r =
            self.items.iter().find(|it| matches!(it.d, Draw::Slider(s) if s == sl)).map(|it| self.to_client(it.r))?;
        let (track, _) = self.slider_parts(r);
        let range = sl.range();
        let span = (range.max - range.min) as i32;
        let w = (track.right - track.left).max(1);
        let v = range.clamp(range.min as i32 + ((x - track.left) * span + w / 2) / w);
        let sel = self.form.live_sel;
        if v == sl.get(&self.form.e, sel) {
            return None;
        }
        sl.set(&mut self.form.e, sel, v);
        self.invalidate();
        // An icon's own look shows on the bar when the drag ends.
        (!sl.1).then_some(self.form.e.sliders)
    }

    fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        for (a, r, _, _) in self.footer_buttons() {
            if pt_in(&r, x, y) {
                return Some(Hit::Act(a));
            }
        }
        if x < self.p(RAIL_W) {
            return self.rail_items().into_iter().find(|(_, r)| pt_in(r, x, y)).map(|(p, _)| Hit::Rail(p));
        }
        if let Some(Drag::Part { b, .. }) = self.drag {
            return Some(Hit::Part(Some(b)));
        }
        let v = self.view();
        if !pt_in(&v, x, y) {
            return None;
        }
        if let Some(t) = self.thumb() {
            if x >= v.right - self.p(SCROLL_W) && y >= t.top && y < t.bottom {
                return Some(Hit::Thumb);
            }
        }
        for it in &self.items {
            let r = self.to_client(it.r);
            if !pt_in(&r, x, y) {
                continue;
            }
            if let Some(seg) = self.segments(&it.d) {
                let n = seg.labels.len() as i32;
                return Some((seg.hit)((((x - r.left) * n) / (r.right - r.left).max(1)).clamp(0, n - 1) as usize));
            }
            match it.d {
                Draw::Toggle(t, _) | Draw::ToggleText(t, _) => return Some(Hit::Tog(t)),
                Draw::Link(p, _) | Draw::PageHead(p) => return Some(Hit::GoTo(p)),
                Draw::LiveRow(i) => {
                    return Some(if x >= r.right - self.p(LIVE_SWITCH_W) {
                        Hit::LiveRowBar(i)
                    } else {
                        Hit::LiveRow(i)
                    })
                }
                Draw::LiveChoose(k) => return Some(Hit::LiveChoose(k)),
                Draw::Picture(i) | Draw::PictureTile(i) => return Some(Hit::Picture(i)),
                Draw::PickRow(i) => return Some(Hit::PickRow(i)),
                Draw::ItemRow(i) => return Some(Hit::ItemRow(i)),
                Draw::Chip(l, i, _) if x >= r.right - self.p(pickers::CHIP_X) => return Some(Hit::ChipRemove(l, i)),
                Draw::Chip(AppList::Together, i, _) => return Some(Hit::Chip(AppList::Together, i)),
                Draw::BatteryDefault if pt_in(&self.battery_parts(r).1, x, y) => return Some(Hit::BatteryBelow(None)),
                Draw::BatteryRow(i) => {
                    let (_, below, rename, show) = self.battery_parts(r);
                    if pt_in(&below, x, y) {
                        return Some(Hit::BatteryBelow(Some(i)));
                    }
                    if pt_in(&rename, x, y) {
                        return Some(Hit::BatteryRename(i));
                    }
                    if pt_in(&show, x, y) {
                        return Some(Hit::BatteryShow(i));
                    }
                }
                Draw::SysRow(i) => {
                    let (up, down) = self.sys_row_parts(r);
                    if pt_in(&up, x, y) {
                        return Some(Hit::SysUp(i));
                    }
                    if pt_in(&down, x, y) {
                        return Some(Hit::SysDown(i));
                    }
                }
                Draw::BarPreview => {
                    let parts = self.preview_parts(r);
                    let b = Block::ALL.into_iter().find(|b| {
                        block_rect(&parts, *b).is_some_and(|br| pt_in(&inset(br, -self.p(3), -self.p(6)), x, y))
                    });
                    return Some(Hit::Part(b));
                }
                Draw::Brackets => {
                    let pr = RECT { top: r.top - self.preview_h(r.right - r.left), bottom: r.top, ..r };
                    let parts = self.preview_parts(pr);
                    return Block::ALL
                        .into_iter()
                        .find(|b| block_rect(&parts, *b).is_some_and(|br| x >= br.left && x < br.right))
                        .map(|b| Hit::Part(Some(b)));
                }
                Draw::Paired(i) => return Some(Hit::Paired(i)),
                Draw::Layer(i, _) => return Some(Hit::Layer(i)),
                Draw::Button(a, _) | Draw::Accent(a, _) | Draw::Menu(a, _) => return Some(Hit::Act(a)),
                Draw::Theme => return Some(Hit::Theme),
                Draw::Language => return Some(Hit::Language),
                Draw::Slider(sl) => return Some(Hit::Slider(sl)),
                Draw::MakerColour(i) => return Some(Hit::MakerColour(i)),
                Draw::ColourSwatch(f) => return Some(Hit::PickColour(f)),
                Draw::Place(i) => return Some(Hit::Place(i)),
                Draw::ColourClear(f) => return Some(Hit::ClearColour(f)),
                Draw::Launch => {
                    let n = config::LaunchStyle::ALL.len() as i32;
                    return Some(
                        Hit::Launch((((x - r.left) * n) / (r.right - r.left).max(1)).clamp(0, n - 1) as usize),
                    );
                }
                Draw::MakerEmoji(i) => return Some(Hit::MakerEmoji(i)),
                Draw::Row(i) if x < r.left + self.p(34) => return Some(Hit::Handle(i)),
                Draw::Row(i) => return Some(Hit::Row(i)),
                Draw::Cell(i) if i < self.form.results.len() => return Some(Hit::Icon(i)),
                Draw::Pin(i) if x >= r.right - self.p(44) => return Some(Hit::PinRemove(i)),
                // The set on the bar has nothing to click.
                Draw::SetRow(i) if self.form.pin_sets.get(i) == Some(&self.form.pin_set) => {}
                Draw::SetRow(i) if x >= r.right - self.p(44) => return Some(Hit::SetRemove(i)),
                Draw::SetRow(i) => return Some(Hit::SetUse(i)),
                Draw::TrayRow(i) => {
                    let (place, group, up, down, forget, look) = self.tray_parts(r);
                    if pt_in(&look, x, y) {
                        return Some(Hit::TrayLook(i));
                    }
                    if pt_in(&place, x, y) {
                        return Some(Hit::TrayPlace(
                            i,
                            (((x - place.left) * 3) / (place.right - place.left).max(1)).clamp(0, 2) as usize,
                        ));
                    }
                    if pt_in(&group, x, y) {
                        return Some(Hit::TrayGroup(i));
                    }
                    if pt_in(&up, x, y) {
                        return Some(Hit::TrayUp(i));
                    }
                    if pt_in(&down, x, y) {
                        return Some(Hit::TrayDown(i));
                    }
                    if pt_in(&forget, x, y) && self.trows.get(i).is_some_and(|t| !t.running) {
                        return Some(Hit::TrayForget(i));
                    }
                }
                Draw::GroupRow(g) => {
                    let t = RECT { left: r.left + self.p(LABEL_W), right: r.left + self.p(LABEL_W) + self.p(220), ..r };
                    if pt_in(&t, x, y) {
                        return Some(Hit::GroupArrow(g));
                    }
                }
                _ => {}
            }
        }
        None
    }

    // ------------------------------------------------------- Your bar

    // ------------------------------------------------------------ drawing
}

// ---------------------------------------------------------------- actions

/// New readings came in: the Live icons page and the bar pictures show them.
pub fn values_changed() {
    with_win(|w| {
        if matches!(w.page, Page::Live | Page::Home) || w.sticky() {
            w.invalidate();
        }
    });
}

fn status(msg: &str) {
    with_win(|w| {
        w.form.status = msg.to_string();
        w.invalidate();
    });
}

/// An update moved on: say so, if the window is open.
pub fn update_changed() {
    with_win(|w| w.relayout());
}

/// The new version is in place. The restart closes this window without
/// asking, so what isn't saved yet is saved first.
pub fn restart_into_update() {
    if hwnd_if_open().is_some() {
        save(After::Restart);
    } else {
        post(WM_APP_RESTART);
    }
}

/// The restart didn't happen, and this window stays. `saved`: the form was
/// written before it, so that is what Cancel goes back to now.
pub fn restart_failed(why: &str, saved: bool) {
    with_win(|w| {
        if saved && w.saved {
            let text = config::write(&read_form(w), &w.old_text);
            w.old_text = text.clone();
            w.applied_text = text;
            w.original_cfg = super::with_app(|a| a.cfg.clone()).unwrap_or_default();
        }
        w.saved = false;
        w.form.status = tf!("NimbleBar couldn't restart: {e}.", e = why.trim_end_matches('.'));
        w.relayout();
    });
}

/// The pin sets and the pins of the one on the bar, as the bar has them
/// now: after a pin, an unpin, an import or another set going on the
/// bar. Pins taken out of the list and not saved yet stay out, unless the
/// set changed under them.
pub fn pin_sets_changed() {
    if hwnd_if_open().is_none() {
        return;
    }
    let Some((sets, on, pins)) = super::with_app(|a| (a.pin_sets.clone(), a.pin_set.clone(), a.tasks.pin_lines()))
    else {
        return;
    };
    with_win(|w| {
        if w.form.pin_set != on {
            w.form.unpinned.clear();
        }
        let out = w.form.unpinned.clone();
        w.form.e.pins =
            pins.into_iter().filter(|p| !out.iter().any(|u| u.eq_ignore_ascii_case(config::split_pin(p).0))).collect();
        w.form.pin_sets = sets;
        w.form.pin_set = on;
        w.relayout();
    });
}

fn relayout() {
    with_win(|w| w.relayout());
}

/// Empty the search box, leaving the page it was on.
fn clear_search() {
    let Some(h) = with_win(|w| {
        w.form.search.clear();
        w.edit(Field::Search)
    }) else {
        return;
    };
    SYNCING.with(|s| s.set(true));
    set_text(h, "");
    SYNCING.with(|s| s.set(false));
}

/// Keys the window handles before the dialog keys do: Ctrl+F to the
/// search box, and Escape in it empties it rather than closing the window.
/// Tab, and what works the part with the keyboard, are in `access.rs`.
pub fn pre_dialog(msg: &MSG) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_ESCAPE};
    if msg.message != WM_KEYDOWN {
        return false;
    }
    let Some((hwnd, search, has_text, shown)) =
        with_win(|w| (w.hwnd, w.edit(Field::Search), !w.form.search.is_empty(), w.search_shown()))
    else {
        return false;
    };
    let ours = msg.hwnd == hwnd || unsafe { GetParent(msg.hwnd) }.ok() == Some(hwnd);
    if !ours {
        return false;
    }
    if access::key(windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(msg.wParam.0 as u16), msg.hwnd != hwnd) {
        return true;
    }
    if !shown {
        return false;
    }
    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
    if ctrl && msg.wParam.0 == 'F' as usize {
        unsafe {
            let _ = SetFocus(Some(search));
            SendMessageW(search, EDIT_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
        return true;
    }
    if msg.wParam.0 == VK_ESCAPE.0 as usize && msg.hwnd == search && has_text {
        clear_search();
        relayout();
        return true;
    }
    false
}

/// A contrast theme was switched on or off.
pub fn theme_changed(t: &'static Theme) {
    with_win(|w| {
        w.theme = t;
        w.apply_theme();
        w.invalidate();
    });
}

fn focus(f: Field) {
    if let Some(h) = with_win(|w| w.edit(f)) {
        unsafe {
            let _ = SetFocus(Some(h));
        }
    }
}

fn read_form(w: &Win) -> Editable {
    let mut e = w.form.e.clone();
    e.bar_color = e.bar_color.trim().to_string();
    for b in &mut e.buttons {
        b.icon = b.icon.trim().to_string();
        b.entity = b.entity.trim().to_string();
    }
    e
}

/// Back or Next in the guided setup.
fn guided_step(next: bool) {
    with_win(|w| {
        let pages = w.guided_pages();
        let at = pages.iter().position(|p| *p == w.page).unwrap_or(0);
        let to = if next { (at + 1).min(pages.len() - 1) } else { at.saturating_sub(1) };
        if !next && at == 0 {
            // Back from the first page: the welcome again.
            w.form.first = First::Choose;
        }
        w.page = pages[to];
        w.scroll = 0;
        w.relayout();
    });
}

// ---------------------------------------------------------------- Hue

fn close() {
    // Changes closed without saving are kept as an autosave.
    let unsaved = with_win(|w| {
        (!w.saved && w.form.first == First::No)
            .then(|| config::write(&read_form(w), &w.old_text))
            .filter(|t| *t != w.applied_text)
    })
    .flatten();
    if let Some(text) = unsaved {
        let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || keep_autosave(&text, true));
    }
    let Some(w) = WIN.with(|w| w.try_borrow_mut().ok().and_then(|mut g| g.take())) else { return };
    super::uia::closed(w.hwnd);
    OPEN.with(|o| o.set(0));
    EDIT_COLORS.with(|c| c.set(None));
    super::with_app(|a| a.set_pinned(false));
    unsafe {
        let _ = DestroyWindow(w.hwnd);
        if !w.field_brush.is_invalid() {
            let _ = DeleteObject(w.field_brush.into());
        }
    }
    w.fonts.delete();
    for (_, _, f) in w.pfonts.borrow_mut().drain(..) {
        delete_font(f);
    }
    if !w.saved {
        // Cancel: the bar goes back to how it was at opening or last Apply.
        let back = w.original_cfg.clone();
        super::with_app(move |a| {
            a.preview_config(back);
        });
    }
}

/// Show slider values on the bar while they move.
fn preview_sliders(v: config::Sliders) {
    super::with_app(|a| a.preview_sliders(v));
}

/// A text box changed: the user typed (or Pick filled the colour).
fn edited(f: Field, h: HWND) {
    if SYNCING.with(Cell::get) {
        return;
    }
    let text = text_of(h);
    with_win(|w| {
        w.form.set(f, text.clone());
        match f {
            Field::Search => {
                w.scroll = 0;
                w.relayout();
            }
            // The icon grid follows the search; the rows and the heading
            // follow the label and entity.
            Field::IconSearch | Field::Label | Field::Entity | Field::Sliders | Field::LiveInner | Field::LiveOuter => {
                w.relayout()
            }
            _ => w.invalidate(),
        }
    });
    pickers::typed(f);
    // A colour shows as soon as it reads as one; the token isn't a setting
    // to show.
    if !matches!(f, Field::IconSearch | Field::Token | Field::Search | Field::VersionName | Field::PinSetName) {
        live();
    }
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = lp_point(lp);
    match msg {
        WM_MEASUREITEM if super::menu::measure(lp) => return LRESULT(1),
        WM_DRAWITEM if super::menu::draw(lp) => return LRESULT(1),
        WM_MENUCHAR => {
            if let Some(r) = super::menu::letter(wp, lp) {
                return r;
            }
        }
        WM_COMMAND => {
            let id = (wp.0 & 0xFFFF) as i32;
            let code = ((wp.0 >> 16) & 0xFFFF) as u32;
            match (Field::from_id(id), code) {
                (Some(f), EN_CHANGE) => edited(f, HWND(lp.0 as *mut _)),
                (Some(_), EN_SETFOCUS) | (Some(_), EN_KILLFOCUS) => {
                    with_win(|w| w.invalidate());
                }
                // Escape (from the dialog keys).
                (None, _) if id == 2 => close(),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_CTLCOLOREDIT => {
            if let Some((brush, fg, bg)) = EDIT_COLORS.with(Cell::get) {
                let dc = HDC(wp.0 as *mut _);
                unsafe {
                    SetTextColor(dc, COLORREF(fg.colorref()));
                    SetBkColor(dc, COLORREF(bg.colorref()));
                }
                return LRESULT(brush.0 as isize);
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_TIMER if wp.0 == TIMER_ANIM => {
            // Only the examples' row needs drawing again.
            with_win(|w| {
                if let Some(r) = w.items.iter().find(|it| matches!(it.d, Draw::Launch)).map(|it| w.to_client(it.r)) {
                    unsafe {
                        let _ = InvalidateRect(Some(h), Some(&r), false);
                    }
                }
            });
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                let dc = BeginPaint(h, &mut ps);
                with_win(|w| {
                    w.render();
                    if let Some(s) = &w.surface {
                        s.blit_to(dc);
                    }
                });
                let _ = EndPaint(h, &ps);
            }
            return LRESULT(0);
        }
        WM_SIZE => {
            with_win(|w| w.relayout());
        }
        WM_GETMINMAXINFO => {
            let dpi = with_win(|w| w.dpi).unwrap_or(96);
            let mm = unsafe { &mut *(lp.0 as *mut MINMAXINFO) };
            mm.ptMinTrackSize.x = px(680, dpi);
            mm.ptMinTrackSize.y = px(580, dpi);
            // A test's window is as large as it asks for on any screen.
            #[cfg(test)]
            {
                mm.ptMaxTrackSize = crate::win::util::point(8000, 8000);
            }
            // Maximised on the bar's monitor, stop at the bar, which stays
            // up in front of this window and would cover part of it.
            let primary = unsafe { MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY) };
            if unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) } == primary {
                let wa = main_work_area();
                let clear = clear_of_bar(wa);
                mm.ptMaxPosition.x += clear.left - wa.left;
                mm.ptMaxPosition.y += clear.top - wa.top;
                mm.ptMaxSize.x -= (wa.right - wa.left) - (clear.right - clear.left);
                mm.ptMaxSize.y -= (wa.bottom - wa.top) - (clear.bottom - clear.top);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let mut moved = None;
            with_win(|w| {
                if !w.tracking {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    w.tracking = true;
                }
                match w.drag {
                    Some(Drag::Thumb { grab_y, start }) => {
                        let v = w.view();
                        let vh = v.bottom - v.top;
                        let th = w.thumb().map(|t| t.bottom - t.top).unwrap_or(vh);
                        let per = (w.content_h - vh) as f64 / (vh - th).max(1) as f64;
                        w.set_scroll(start + ((y - grab_y) as f64 * per) as i32);
                    }
                    Some(Drag::Row) => {
                        // Reorder: the dragged button takes the row under the cursor.
                        let target = w.items.iter().find_map(|it| match it.d {
                            Draw::Row(i) => {
                                let r = w.to_client(it.r);
                                (y >= r.top && y < r.bottom).then_some(i)
                            }
                            _ => None,
                        });
                        if let (Some(t), Some(i)) = (target, w.form.sel) {
                            if t != i && i < w.form.e.buttons.len() {
                                let b = w.form.e.buttons.remove(i);
                                w.form.e.buttons.insert(t, b);
                                w.form.sel = Some(t);
                                w.relayout();
                            }
                        }
                    }
                    Some(Drag::Slider(sl)) => {
                        moved = w.slide(sl, x);
                    }
                    Some(Drag::Part { b, from, .. }) => {
                        w.drag = Some(Drag::Part { b, from, x });
                        w.invalidate();
                    }
                    None => {
                        let hit = w.hit(x, y);
                        if hit != w.hover {
                            w.hover = hit;
                            w.invalidate();
                        }
                    }
                }
            });
            if let Some(v) = moved {
                preview_sliders(v);
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            with_win(|w| {
                w.tracking = false;
                if w.hover.take().is_some() {
                    w.invalidate();
                }
            });
            return LRESULT(0);
        }
        WM_GETOBJECT => {
            if let Some(r) = super::uia::object(super::uia::Win::Settings, h, wp, lp) {
                return r;
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            access::pressed_at(x, y);
            let mut slid = None;
            let hit = with_win(|w| {
                let hit = w.hit(x, y);
                w.pressed = hit;
                match hit {
                    Some(Hit::Slider(sl)) => {
                        w.drag = Some(Drag::Slider(sl));
                        slid = w.slide(sl, x);
                    }
                    Some(Hit::Thumb) => w.drag = Some(Drag::Thumb { grab_y: y, start: w.scroll }),
                    Some(Hit::Handle(i)) => {
                        w.drag = Some(Drag::Row);
                        w.form.sel = Some(i);
                    }
                    // A part of the bar: a click picks it, a drag moves it.
                    Some(Hit::Part(Some(b)))
                        if w.items
                            .iter()
                            .any(|it| matches!(it.d, Draw::BarPreview) && pt_in(&w.to_client(it.r), x, y)) =>
                    {
                        w.drag = Some(Drag::Part { b, from: x, x });
                    }
                    _ => {}
                }
                hit
            })
            .flatten();
            if matches!(hit, Some(Hit::Thumb) | Some(Hit::Handle(_)) | Some(Hit::Slider(_)))
                || with_win(|w| matches!(w.drag, Some(Drag::Part { .. }))).unwrap_or(false)
            {
                unsafe {
                    SetCapture(h);
                }
            }
            if let Some(v) = slid {
                preview_sliders(v);
            }
            if matches!(hit, Some(Hit::Handle(_))) {
                with_win(|w| w.form.query.clear());
                relayout();
                sync_edits();
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let (hit, pressed, drag) =
                with_win(|w| (w.hit(x, y), w.pressed.take(), w.drag.take())).unwrap_or((None, None, None));
            if let Some(Drag::Part { b, from, x }) = drag {
                unsafe {
                    let _ = ReleaseCapture();
                }
                drop_part(b, from, x);
                return LRESULT(0);
            }
            let own_slider = matches!(drag, Some(Drag::Slider(Sl(_, true))));
            let dragging = drag.is_some();
            if own_slider {
                live();
            }
            if dragging {
                unsafe {
                    let _ = ReleaseCapture();
                }
                relayout();
            } else if let Some(hit) = hit.filter(|h| Some(*h) == pressed) {
                activate(hit);
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            with_win(|w| {
                let step = w.p(64) * delta / 120;
                w.set_scroll(w.scroll - step);
            });
            return LRESULT(0);
        }
        WM_APP_SETTINGS_FAILED => {
            with_win(|w| {
                w.saved = false;
                w.form.status = t!("Couldn't write the settings file.").into();
                w.invalidate();
            });
            return LRESULT(0);
        }
        WM_CLOSE => {
            close_asking();
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}
