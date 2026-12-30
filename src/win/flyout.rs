//! Panels that open from the bar, away from its edge of the screen. One is open at a time, and while it is,
//! the bar is held (auto-hide state `Held`). A panel closes the moment the
//! cursor is on neither the panel nor the bar, or on a press on any other bar
//! item; crossing other buttons on the way up to it leaves it open (the
//! corners of neighbouring buttons are easy to clip). Most open as the
//! pointer reaches their button, or with a click (`panels_on_hover`).
//!
//! - **Volume**: the master
//!   and every app's slider at once; drag to set, click a name to mute, wheel
//!   over a row to nudge it.
//! - **Overflow**: the tray icons moved out of the bar, behind the
//!   chevron. Click them as on the bar; drag them back or to reorder.
//! - **Apps**: the app buttons there is no room for, behind the "more"
//!   button, with their names. They work as on the bar; the previews of the one the pointer
//!   rests on open in the same panel, beyond them. The other monitors' bars
//!   open this panel too, on their own monitor (`Flyout::host`).
//! - **Preview**: live thumbnails (DWM) of an app button's windows after a
//!   short hover, with titles and close buttons; a click switches to one.
//!   Under a window's picture are the buttons its app has for it, if any.
//! - **Light**: right-click a Home Assistant button that has `sliders =
//!   light.x` for two vertical sliders, that light's brightness and colour
//!   temperature, centred over the button (drag, or the wheel); drags send
//!   at most every 100 ms.
//! - The volume panel ends with one icon button per output device; a click
//!   makes it Windows' default output (icons and hiding per device in
//!   settings, `[output_devices]`).
//! - **Calendar**: a month view from the clock; arrows or the wheel change
//!   month, and a link opens Windows' date and time settings.
//! - **Bluetooth**: on/off, connect or disconnect paired audio devices, pair a
//!   new device, open Bluetooth settings.

pub mod parts;

use super::app::{App, Kind, OutTarget, TrayDrag};
use super::surface::{delete_font, text_font, Surface};
use super::tray::{self, Area};
use super::util::*;
use super::{icons, radios};
use crate::autohide::{Event, State};
use crate::edge::{Align, Anchor};
use crate::slider::Track;
use windows::core::PCWSTR;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "NimbleBar.Flyout";
pub(super) const ROW_H: i32 = 40;
pub(super) const PAD: i32 = 8;

// Volume
const VOL_W: i32 = 400;
const NAME_W: i32 = 160;
const VOL_ICON: i32 = 20;
const VALUE_W: i32 = 48;
/// The row between the device's and the apps', which folds those away.
const HEAD_H: i32 = 30;
const MAX_ROWS: usize = 14;
/// The output-device row under the sliders: button width, gap above.
const OUT_BTN: i32 = 44;
const OUT_GAP: i32 = 9;
/// The now-playing row under the volume panel's devices.
const MEDIA_H: i32 = 56;
const MEDIA_BTN: i32 = 40;

// Overflow
const CELL: i32 = 40;
const COLS: usize = 5;

// Apps behind the "more" button
/// The most rows before another column starts, how wide a column is, and the
/// space above and below an icon.
const APP_ROWS: i32 = 12;
const APP_COL_W: i32 = 240;
const APP_GAP: i32 = 8;
/// What the pointer must rest on another app for, in milliseconds, before
/// its previews replace the ones open: the way up to those crosses others.
const APP_SWITCH_MS: u32 = 150;
/// `pressed_row` for the cells of the Apps panel, after its thumbnails'.
const APP_PRESSED: usize = 100;

// Bluetooth
const BT_W: i32 = 320;

// Window previews: up to PREV_MAX windows, each a title over a thumbnail.
const PREV_W: i32 = 240;
const PREV_H: i32 = 140;
const PREV_TITLE: i32 = 30;
const PREV_GAP: i32 = 8;
const PREV_MAX: usize = 6;
/// The app's own buttons under a preview: the strip, a button and its picture.
const TOOLS_H: i32 = 36;
const TOOL_BTN: i32 = 30;
const TOOL_ICON: i32 = 16;

struct PrevGeom {
    pad: i32,
    gap: i32,
    title: i32,
    w: i32,
    area: i32,
}

impl PrevGeom {
    /// The previews with the space around them.
    fn height(&self) -> i32 {
        self.pad * 2 + self.title + self.area
    }
}

// Light sliders: two vertical sliders side by side.
const LIGHT_COL: i32 = 48;
const LIGHT_H: i32 = 210;
/// Value text above each slider and its icon below.
const LIGHT_TEXT: i32 = 28;
const LIGHT_GLYPH: i32 = 20;
/// The panel's side and bottom margins (tighter than other panels').
const LIGHT_PAD_X: i32 = 4;
const LIGHT_PAD_BOTTOM: i32 = 4;

// Calendar
const CAL_CELL: i32 = 44;
/// The battery panel.
const BATT_W: i32 = 260;
/// The PC's own battery: a line of words.
const PC_BATT_W: i32 = 340;
const BATT_ROW: i32 = 30;
const CAL_HEAD: i32 = 48;
const CAL_WEEK: i32 = 30;
const CAL_FOOT: i32 = 44;
const CAL_PREV: usize = 1;
const CAL_NEXT: usize = 2;
const CAL_SETTINGS: usize = 3;

/// An app in the volume panel: its program's file name, and its own.
pub type VolApp = (String, String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Volume,
    Overflow,
    Bluetooth,
    Calendar,
    /// Right-click sliders for Home Assistant button `i` (its `sliders` light).
    Light(usize),
    /// A tray group behind its own arrow on the bar.
    TrayGroup(usize),
    /// Live thumbnails of app button `i`'s windows.
    Preview(usize),
    /// The app buttons behind the "more" button.
    Apps,
    /// Low battery `i` on the bar, in detail: AirPods' left, right and case.
    Battery(usize),
    /// Wi-Fi: on or off, networks in range, saved ones.
    Wifi,
    /// The PC's own battery in words.
    PcBattery,
    /// Quick settings: radios, airplane mode, shortcuts to the rest.
    Quick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuickRow {
    Wifi,
    Bluetooth,
    Airplane,
    NightLight,
    DoNotDisturb,
    Focus,
    BatterySaver,
    Accessibility,
    Windows,
}

/// One window in the preview panel.
struct Thumb {
    win: isize,
    /// The DWM thumbnail, drawn by the compositor into the panel.
    id: isize,
    cell: RECT,
    close: RECT,
    title: String,
    /// Its app's own buttons, in the order of `Tasks::tools`.
    tools: Vec<RECT>,
}

/// What of a preview the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Window,
    Close,
    Tool(usize),
}

/// `pressed_row` for a part of preview `i`: below `APP_PRESSED`.
fn pressed_at((i, spot): (usize, Spot)) -> usize {
    i * 16
        + match spot {
            Spot::Window => 0,
            Spot::Close => 1,
            Spot::Tool(n) => 2 + n,
        }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BtRow {
    Power,
    Device(usize),
    Pair,
    Settings,
}

#[derive(Default)]
pub struct Flyout {
    pub hwnd: isize,
    open: Option<Panel>,
    /// Screen rect while open.
    rect: RECT,
    surface: Option<Surface>,
    /// Volume row being dragged: (row key, value).
    drag: Option<(String, f64)>,
    /// Where the panel was before its apps were folded away under the
    /// pointer: until the pointer reaches the smaller panel, being here
    /// still counts as being on it.
    was: Option<RECT>,
    tracking: bool,
    pressed_row: Option<usize>,
    /// The Wi-Fi panel's saved-networks list is open.
    pub(super) wifi_known_open: bool,
    /// The network panel is asking about a new network.
    pub(super) ask: Option<super::wifi_panel::Ask>,
    /// Volume panel: the output-device button under the cursor.
    out_hover: Option<OutTarget>,
    /// Overflow cells in panel coordinates, in icon order.
    cells: Vec<RECT>,
    /// Calendar: months away from the current one.
    cal_offset: i32,
    /// Light panel: values sent but not yet confirmed by Home Assistant,
    /// and when the last one went (drags send at most every 100 ms).
    light_pending: [Option<f64>; 2],
    light_sent_us: f64,
    /// Preview panel: its windows, the button it's for (by slot key), and
    /// what of one is under the cursor.
    thumbs: Vec<Thumb>,
    preview_key: Option<String>,
    prev_hover: Option<(usize, Spot)>,
    /// The other monitor (its handle) whose bar the panel belongs to; none
    /// for the main bar.
    host: Option<isize>,
    /// Apps panel: the app under the cursor, by its place there.
    cell_hover: Option<usize>,
    /// Where the thumbnails were last laid out.
    thumbs_at: (i32, i32),
    /// How high the strip for apps' own buttons is there.
    tools_h: i32,
    /// A menu from this panel is up: the pointer leaves for it, and the
    /// panel stays.
    menu: bool,
}

impl Flyout {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
    pub fn panel(&self) -> Option<Panel> {
        self.open
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.open.is_some() && pt_in(&self.rect, x, y)
    }
    /// The other monitor whose bar has the open panel, if one has.
    pub fn host(&self) -> Option<isize> {
        self.host
    }
    /// The panel has the keyboard, for a Wi-Fi password: it stays open while
    /// the pointer goes elsewhere.
    pub fn typing(&self) -> bool {
        self.ask.is_some() && self.hwnd != 0 && hval(unsafe { GetForegroundWindow() }) == self.hwnd
    }
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    /// Overflow cells in screen coordinates.
    pub fn cells_screen(&self) -> Vec<RECT> {
        self.cells
            .iter()
            .map(|c| RECT {
                left: c.left + self.rect.left,
                top: c.top + self.rect.top,
                right: c.right + self.rect.left,
                bottom: c.bottom + self.rect.top,
            })
            .collect()
    }
}

pub(super) fn anchor(p: Panel) -> Kind {
    match p {
        Panel::Volume => Kind::Volume,
        Panel::Overflow => Kind::TrayChevron,
        Panel::Bluetooth => Kind::Bluetooth,
        Panel::Calendar => Kind::Clock,
        Panel::Light(i) => Kind::Ha(i),
        Panel::TrayGroup(g) => Kind::TrayGroup(g),
        Panel::Preview(i) => Kind::Task(i),
        Panel::Apps => Kind::More,
        Panel::Battery(i) => Kind::Battery(i),
        Panel::Wifi => Kind::Wifi,
        Panel::PcBattery => Kind::PcBattery,
        Panel::Quick => Kind::QuickSettings,
    }
}

impl App {
    fn bt_rows(&self) -> Vec<BtRow> {
        let mut v = vec![BtRow::Power];
        v.extend((0..self.bt_devices.len()).map(BtRow::Device));
        v.push(BtRow::Pair);
        v.push(BtRow::Settings);
        v
    }

    fn panel_size(&self, p: Panel) -> (i32, i32) {
        match p {
            Panel::Volume => {
                let outs = if self.visible_outputs().is_empty() { 0 } else { self.px(ROW_H + OUT_GAP) };
                let media = if self.now_playing.is_some() { self.px(MEDIA_H + OUT_GAP) } else { 0 };
                (self.px(VOL_W), self.vol_bottom() + self.px(PAD) + outs + media)
            }
            Panel::Overflow => {
                let n = tray::count(Area::Overflow).max(1);
                let cols = n.min(COLS) as i32;
                let rows = n.div_ceil(COLS) as i32;
                (self.px(CELL) * cols.max(3) + self.px(PAD * 2), self.px(CELL) * rows + self.px(PAD * 2))
            }
            Panel::Preview(i) => self.preview_size(i),
            Panel::Apps => {
                let near = self.apps_grid();
                self.apps_preview().map_or(near, |(_, far)| self.edge().stacked(near, far))
            }
            Panel::TrayGroup(g) => {
                let n = tray::count(Area::Group(g)).max(1);
                let cols = n.min(COLS) as i32;
                let rows = n.div_ceil(COLS) as i32;
                (self.px(CELL) * cols + self.px(PAD * 2), self.px(CELL) * rows + self.px(PAD * 2))
            }
            Panel::Bluetooth => (self.px(BT_W), self.px(ROW_H) * self.bt_rows().len() as i32 + self.px(PAD * 2)),
            Panel::Light(_) => (self.px(LIGHT_COL * 2 + LIGHT_PAD_X * 2), self.px(LIGHT_H)),
            Panel::PcBattery => (self.px(PC_BATT_W), self.px(PAD * 2 + BATT_ROW * 3)),
            Panel::Quick => (self.px(BT_W), self.px(ROW_H) * self.quick_rows().len() as i32 + self.px(PAD * 2)),
            Panel::Wifi => (self.px(BT_W), self.px(ROW_H) * self.wifi_row_count() + self.px(PAD * 2)),
            Panel::Battery(i) => {
                (self.px(BATT_W), self.px(PAD * 2 + BATT_ROW) + self.px(BATT_ROW) * self.battery_lines(i).len() as i32)
            }
            Panel::Calendar => {
                (self.px(CAL_CELL * 7 + PAD * 2 + 16), self.px(PAD * 2 + CAL_HEAD + CAL_WEEK + CAL_CELL * 6 + CAL_FOOT))
            }
        }
    }

    fn panel_layout(&self, p: Panel) -> RECT {
        let (w, h) = self.panel_size(p);
        let align =
            if matches!(p, Panel::Light(_) | Panel::Preview(_) | Panel::Apps) { Align::Centre } else { Align::End };
        self.panel_anchor(p, w, h).panel(align, w, h).into()
    }

    /// The button a panel opens from. Without one on the bar, the bar's end.
    fn panel_anchor(&self, p: Panel, w: i32, h: i32) -> Anchor {
        if let Some(a) = self.flyout.host.and_then(|m| self.sec_more_anchor(m)) {
            return a;
        }
        let edge = self.edge();
        let len = if edge.vertical() { h } else { w };
        let end = edge.rect(edge.length(self.mon.into()) - len, len, 0, 0);
        self.bar_anchor(self.item_rect(anchor(p)).map_or(end, Into::into))
    }

    /// Whether the pointer is on the bar the open panel belongs to.
    fn cursor_over_host(&self) -> bool {
        match self.flyout.host {
            Some(m) => self.sec_cursor_over(m),
            None => self.cursor_over_bar(),
        }
    }

    // -------------------------------------------- behind the "more" button

    /// The apps behind the "more" button of the bar the panel belongs to.
    fn apps_listed(&self) -> Vec<usize> {
        match self.flyout.host {
            Some(m) => self.sec_apps_behind(m),
            None => self.apps_behind(),
        }
    }

    /// DIPs at the scale of the monitor the panel is on.
    fn hpx(&self, dip: i32) -> i32 {
        px(dip, self.flyout.host.and_then(|m| self.sec_dpi(m)).unwrap_or(self.dpi))
    }

    fn apps_icon(&self) -> i32 {
        self.flyout.host.and_then(|m| self.sec_icon_px(m)).unwrap_or_else(|| self.app_icon_px())
    }

    /// The size of the monitor the panel is on, without its bar.
    fn host_room(&self) -> (i32, i32) {
        let (mon, bar) = match self.flyout.host.and_then(|m| self.sec_more_anchor(m)) {
            Some(a) => (a.mon, a.bar),
            None => (self.mon.into(), self.bar_rect().into()),
        };
        let r = self.edge().clear_of(mon, bar);
        (r.width(), r.height())
    }

    fn apps_row_h(&self) -> i32 {
        self.apps_icon() + self.hpx(APP_GAP * 2)
    }

    /// The panel's list of apps: columns, rows in the longest, and a
    /// column's width. The previews keep their room above or below the list
    /// on a bar along the top or bottom.
    fn apps_shape(&self) -> (usize, usize, i32) {
        let n = self.apps_listed().len();
        let (w, h) = self.host_room();
        let pad = self.hpx(PAD) * 2;
        let previews = if self.edge().vertical() || !self.cfg.previews {
            0
        } else {
            self.prev_geom().height() + self.apps_listed().into_iter().map(|i| self.tools_height(i)).max().unwrap_or(0)
        };
        let most = ((h - previews - pad) / self.apps_row_h()).clamp(1, APP_ROWS);
        let (cols, rows) = crate::overflow::list_shape(n, most as usize);
        (cols, rows, self.hpx(APP_COL_W).min((w - pad) / cols as i32))
    }

    /// The size of the panel's part with the apps.
    fn apps_grid(&self) -> (i32, i32) {
        let (cols, rows, col_w) = self.apps_shape();
        let pad = self.hpx(PAD) * 2;
        (cols as i32 * col_w + pad, rows as i32 * self.apps_row_h() + pad)
    }

    /// The app whose windows the Apps panel shows, and that part's size.
    fn apps_preview(&self) -> Option<(usize, (i32, i32))> {
        let i = self.tasks.index_of(self.flyout.preview_key.as_ref()?)?;
        let shown = self.flyout.open == Some(Panel::Apps)
            && self.cfg.previews
            && self.apps_listed().contains(&i)
            && !self.tasks.windows_of(i).is_empty();
        shown.then(|| (i, self.preview_size(i)))
    }

    /// The apps in the panel and where they are. They stay where they are on
    /// the screen when the previews open beyond them.
    fn apps_cells(&self) -> Vec<(usize, RECT)> {
        let (gw, gh) = self.apps_grid();
        let at = self.panel_anchor(Panel::Apps, gw, gh).panel(Align::Centre, gw, gh);
        let whole = self.panel_layout(Panel::Apps);
        let (x0, y0) = (at.left - whole.left + self.hpx(PAD), at.top - whole.top + self.hpx(PAD));
        let (_, rows, col_w) = self.apps_shape();
        let row_h = self.apps_row_h();
        self.apps_listed()
            .into_iter()
            .enumerate()
            .map(|(n, i)| {
                let (left, top) = (x0 + (n / rows) as i32 * col_w, y0 + (n % rows) as i32 * row_h);
                (i, RECT { left, top, right: left + col_w, bottom: top + row_h })
            })
            .collect()
    }

    /// The place in the Apps panel at `(x, y)`, and the app there.
    fn apps_cell_at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        if self.flyout.open != Some(Panel::Apps) {
            return None;
        }
        self.apps_cells().into_iter().enumerate().find(|(_, (_, r))| pt_in(r, x, y)).map(|(n, (i, _))| (n, i))
    }

    /// The app at `(x, y)` in the Apps panel, for its menu.
    pub fn flyout_app_at(&self, x: i32, y: i32) -> Option<usize> {
        self.apps_cell_at(x, y).map(|(_, i)| i)
    }

    /// A menu opened from the panel, or closed.
    pub fn flyout_menu(&mut self, up: bool) {
        self.flyout.menu = up;
        if !up {
            self.flyout_check_close();
        }
    }

    /// The "more" button of the main bar, or of the bar on monitor `host`.
    pub fn toggle_apps(&mut self, host: Option<isize>) {
        let same = self.flyout.open == Some(Panel::Apps) && self.flyout.host == host;
        if same || self.flyout.host != host {
            self.close_panel();
        }
        if !same {
            self.flyout.host = host;
            self.open_panel(Panel::Apps);
        }
    }

    fn paint_apps(&mut self, s: &mut Surface) {
        let icon = self.apps_icon();
        // At the scale of the monitor it's on, which may not be the main one.
        let names = text_font(self.hpx(super::app::TEXT_DIP), 400);
        for (n, (i, rc)) in self.apps_cells().into_iter().enumerate() {
            if self.flyout.cell_hover == Some(n) {
                s.fill(rc, crate::theme::blend(self.fill, self.look.fg, 0.10));
            }
            // The app's button, then its name.
            let button = RECT { right: rc.left + rc.bottom - rc.top, ..rc };
            self.draw_app(s, i, button, icon, crate::edge::Edge::Bottom);
            let name = RECT { left: button.right + self.hpx(4), right: rc.right - self.hpx(8), ..rc };
            s.text_in(names, name, &self.tasks.title(i), self.look.fg, windows::Win32::Graphics::Gdi::DT_LEFT);
        }
        delete_font(names);
        self.paint_preview(s);
    }

    /// The pointer moved in the Apps panel: the app under it opens its
    /// previews after the same wait as on the bar.
    fn apps_hover(&mut self, x: i32, y: i32) {
        let at = self.apps_cell_at(x, y);
        let cell = at.map(|(n, _)| n);
        if cell == self.flyout.cell_hover {
            return;
        }
        self.flyout.cell_hover = cell;
        self.paint_flyout();
        self.apps_preview_wait(false);
        let Some((_, i)) = at else { return };
        let open = self.apps_preview().map(|(i, _)| i);
        if !self.cfg.previews || open == Some(i) || self.tasks.windows_of(i).is_empty() {
            return;
        }
        if open.is_none() && self.cfg.preview_delay == 0 {
            self.apps_preview_due();
        } else {
            self.apps_preview_wait(true);
        }
    }

    /// Start or stop the wait: the bar's own one-shot preview timer.
    fn apps_preview_wait(&self, on: bool) {
        use super::app::TIMER_PREVIEW;
        unsafe {
            let _ = KillTimer(Some(self.bar), TIMER_PREVIEW);
            if on {
                let least = if self.apps_preview().is_some() { APP_SWITCH_MS } else { 1 };
                SetTimer(Some(self.bar), TIMER_PREVIEW, self.cfg.preview_delay.max(least), None);
            }
        }
    }

    /// The pointer has rested on an app in the Apps panel: show its windows.
    pub fn apps_preview_due(&mut self) {
        let Some(i) = self.flyout.cell_hover.and_then(|n| self.apps_listed().get(n).copied()) else { return };
        if self.flyout.pressed_row.is_some() || self.flyout.menu || self.tasks.windows_of(i).is_empty() {
            return;
        }
        self.flyout.preview_key = self.tasks.slot_key(i);
        self.apps_changed();
    }

    /// Lay the Apps panel out again: its apps, their windows or the one
    /// previewed changed. It closes once every app fits on the bar.
    fn apps_changed(&mut self) {
        if self.apps_listed().is_empty() {
            return self.close_panel();
        }
        match self.apps_preview() {
            Some((i, far)) => {
                let r = self.panel_layout(Panel::Apps);
                let at = self.edge().far_part((r.right - r.left, r.bottom - r.top), far);
                let same = self.flyout.thumbs_at == (at.left, at.top)
                    && self.flyout.tools_h == self.tools_height(i)
                    && self.tasks.windows_of(i).iter().take(PREV_MAX).eq(self.flyout.thumbs.iter().map(|t| &t.win));
                if same {
                    self.refresh_titles();
                } else {
                    self.build_thumbs(i, (at.left, at.top));
                }
            }
            None => {
                self.flyout.preview_key = None;
                self.clear_thumbs();
            }
        }
        self.paint_flyout();
    }

    pub fn toggle_panel(&mut self, p: Panel) {
        if self.flyout.open == Some(p) {
            self.close_panel();
        } else {
            self.open_panel(p);
        }
    }

    pub fn open_panel(&mut self, p: Panel) {
        if self.flyout.open == Some(p) {
            return;
        }
        if p != Panel::Apps && self.flyout.host.is_some() {
            // Another monitor's; the rest are all the main bar's.
            self.close_panel();
        }
        if self.flyout.open == Some(Panel::Wifi) {
            self.wifi_panel_gone();
        }
        self.tip_hide();
        self.clear_thumbs();
        let was_open = self.flyout.open.is_some();
        if self.flyout.hwnd == 0 {
            let class = wide(CLASS);
            let h = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                    PCWSTR(class.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    Some(self.hinst),
                    None,
                )
            };
            match h {
                Ok(h) => self.flyout.hwnd = hval(h),
                Err(e) => return self.log.error(format!("panel window: {e}")),
            }
        }
        match p {
            Panel::Volume => {
                if let Some(a) = &self.audio {
                    a.refresh();
                }
            }
            Panel::Bluetooth => {
                if let Some(b) = &self.bt {
                    b.refresh();
                }
            }
            Panel::Overflow | Panel::TrayGroup(_) | Panel::Battery(_) | Panel::PcBattery => {}
            Panel::Quick => {
                if let Some(q) = &self.quiet_handle {
                    q.look();
                }
            }
            Panel::Wifi => {
                self.flyout.wifi_known_open = false;
                if let Some(w) = &self.wifi {
                    w.send(super::wifi::Cmd::Watch(true));
                    w.send(super::wifi::Cmd::Scan);
                }
            }
            Panel::Preview(i) => {
                self.flyout.preview_key = self.tasks.slot_key(i);
                self.build_thumbs(i, (0, 0));
            }
            Panel::Apps => {
                self.flyout.preview_key = None;
                self.flyout.cell_hover = None;
            }
            Panel::Calendar => self.flyout.cal_offset = 0,
            Panel::Light(_) => self.flyout.light_pending = [None, None],
        }
        self.flyout.drag = None;
        self.flyout.pressed_row = None;
        self.flyout.open = Some(p);
        self.paint_flyout();
        unsafe {
            let _ = SetWindowPos(
                hwnd(self.flyout.hwnd),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        if !was_open {
            match self.flyout.host {
                Some(m) => self.sec_hold(m, true, false),
                None => self.apply(Event::FlyoutOpened),
            }
        }
        // The level meters run only while the volume panel is open.
        if p == Panel::Volume && self.audio.is_some() {
            unsafe {
                SetTimer(Some(self.bar), super::app::TIMER_METER, super::app::METER_MS, None);
            }
        }
    }

    pub fn close_panel(&mut self) {
        if self.flyout.open.is_none() {
            return;
        }
        self.tip_hide();
        self.clear_thumbs();
        if self.flyout.drag.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        if self.flyout.open == Some(Panel::Wifi) {
            self.wifi_panel_gone();
        }
        if self.flyout.open == Some(Panel::Apps) {
            self.apps_preview_wait(false);
        }
        let was = self.flyout.open.take();
        self.flyout.was = None;
        self.flyout.menu = false;
        self.flyout.tracking = false;
        // Forget the position so the next open moves and sizes the window.
        self.flyout.rect = RECT::default();
        self.flyout.cells.clear();
        tray::set_overflow_rects(Vec::new());
        if was == Some(Panel::Overflow) && tray::count(Area::Overflow) == 0 {
            // Its arrow was there only for the open panel.
            self.relayout();
        }
        unsafe {
            let _ = ShowWindow(hwnd(self.flyout.hwnd), SW_HIDE);
        }
        if self.tray_drag.as_ref().map(|d| d.active).unwrap_or(false) {
            // The drag still holds the bar.
            return;
        }
        let over = self.cursor_over_host();
        if let Some(m) = self.flyout.host.take() {
            return self.sec_hold(m, false, over);
        }
        self.apply(Event::FlyoutClosed { cursor_over_bar: over });
        if over && self.state == State::Shown {
            self.arm_leave();
        }
    }

    pub fn paint_flyout(&mut self) {
        let Some(p) = self.flyout.open else { return };
        let r = self.panel_layout(p);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if self.flyout.surface.as_ref().map(|s| (s.w, s.h)) != Some((w, h)) {
            self.flyout.surface = Surface::new(w, h);
        }
        let moved = self.flyout.rect != r;
        self.flyout.rect = r;
        let Some(mut s) = self.flyout.surface.take() else { return };
        s.fill(RECT { left: 0, top: 0, right: w, bottom: h }, self.fill);
        // No edge and no light line around it: the panel is the bar's own
        // colour, joined to it.
        match p {
            Panel::Volume => self.paint_volume(&mut s, w),
            Panel::Overflow | Panel::TrayGroup(_) => self.paint_overflow(&mut s, w, h),
            Panel::Preview(_) => self.paint_preview(&mut s),
            Panel::Apps => self.paint_apps(&mut s),
            Panel::Bluetooth => self.paint_bluetooth(&mut s, w),
            Panel::Calendar => self.paint_calendar(&mut s, w),
            Panel::Light(i) => self.paint_light(&mut s, w, i),
            Panel::Battery(i) => self.paint_battery(&mut s, w, i),
            Panel::Wifi => self.paint_wifi(&mut s, w),
            Panel::PcBattery => self.paint_pc_battery(&mut s, w),
            Panel::Quick => self.paint_quick(&mut s, w),
        }
        self.keys_mark(&s, true);
        if moved && !self.offscreen {
            unsafe {
                let _ = SetWindowPos(hwnd(self.flyout.hwnd), Some(HWND_TOPMOST), r.left, r.top, w, h, SWP_NOACTIVATE);
            }
        }
        s.present(hwnd(self.flyout.hwnd));
        self.flyout.surface = Some(s);
        super::uia::changed(self);
    }

    /// The open panel's last frame, for `--shot`.
    pub fn flyout_pixels(&self) -> Option<(i32, i32, Vec<u32>)> {
        self.flyout.open?;
        self.flyout.surface.as_ref().map(|s| (s.w, s.h, s.pixels()))
    }

    /// Panel `p` drawn without being shown, for `--pictures`: where it goes
    /// on the screen, its pixels, and the places in it that the windows'
    /// thumbnails fill (the compositor draws those, so they aren't in the
    /// pixels).
    pub fn panel_picture(&mut self, p: Panel) -> Option<(RECT, super::pictures::Image, Vec<RECT>)> {
        self.flyout.cal_offset = 0;
        self.clear_thumbs();
        if let Panel::Preview(i) = p {
            self.build_thumbs(i, (0, 0));
        }
        self.flyout.open = Some(p);
        self.paint_flyout();
        let (inset, title) = (self.px(4), self.prev_geom().title);
        let places = self
            .flyout
            .thumbs
            .iter()
            .map(|t| &t.cell)
            .map(|c| RECT {
                left: c.left + inset,
                top: c.top + title,
                right: c.right - inset,
                bottom: c.bottom - self.flyout.tools_h - inset,
            })
            .collect();
        let out = self.flyout.surface.as_ref().map(|s| (self.flyout.rect, (s.w, s.h, s.pixels()), places));
        self.flyout.open = None;
        out
    }

    #[cfg(test)]
    pub fn pretend_open(&mut self, p: Option<Panel>) {
        self.flyout.open = p;
    }

    /// The light panel of the first button that has one, drawn without
    /// opening it, for `--shot`.
    pub fn light_pixels(&mut self) -> Option<(i32, i32, Vec<u32>)> {
        let i = self.buttons.iter().position(|b| b.cfg.sliders.is_some())?;
        let (w, h) = self.panel_size(Panel::Light(i));
        let mut s = Surface::new(w, h)?;
        s.fill(RECT { left: 0, top: 0, right: w, bottom: h }, self.fill);
        let (open, rect) = (self.flyout.open, self.flyout.rect);
        self.flyout.open = Some(Panel::Light(i));
        self.flyout.rect = RECT { left: 0, top: 0, right: w, bottom: h };
        self.paint_light(&mut s, w, i);
        self.flyout.open = open;
        self.flyout.rect = rect;
        Some((w, h, s.pixels()))
    }

    /// The "more" panel of the main bar, drawn without opening it, against
    /// the part of the bar it opens from, for `--shot`.
    pub fn more_pixels(&mut self) -> Option<(i32, i32, Vec<u32>)> {
        if self.apps_behind().is_empty() {
            return None;
        }
        let was = (
            self.flyout.open.replace(Panel::Apps),
            self.flyout.host.take(),
            self.flyout.preview_key.take(),
            self.flyout.cell_hover.take(),
        );
        let thumbs = std::mem::take(&mut self.flyout.thumbs);
        let at: crate::edge::Rect = self.panel_layout(Panel::Apps).into();
        let (w, h) = (at.width(), at.height());
        let bar = self.bar_pixels();
        let px = Surface::new(w, h).zip(bar).map(|(mut s, bar)| {
            s.fill(RECT { left: 0, top: 0, right: w, bottom: h }, self.fill);
            self.paint_apps(&mut s);
            let around = crate::theme::blend(self.fill, self.look.fg, 0.35);
            super::shot::beside(bar, self.bar_rect().into(), (w, h, s.pixels()), at, self.px(160), around)
        });
        (self.flyout.open, self.flyout.host, self.flyout.preview_key, self.flyout.cell_hover) = was;
        self.flyout.thumbs = thumbs;
        px
    }

    /// Where the "more" panel would open.
    #[cfg(test)]
    pub fn more_rect(&mut self) -> crate::edge::Rect {
        let was = self.flyout.open.replace(Panel::Apps);
        let r = self.panel_layout(Panel::Apps).into();
        self.flyout.open = was;
        r
    }

    /// `WM_PAINT` on the panel: copy its last frame.
    pub fn paint_flyout_dc(&self, dc: windows::Win32::Graphics::Gdi::HDC) {
        if let Some(s) = &self.flyout.surface {
            s.blit_to(dc);
        }
    }

    // ------------------------------------------------------------- volume

    /// The apps in the mixer that can be listed, hidden ones too.
    fn vol_apps(&self) -> impl Iterator<Item = &super::audio::Row> {
        self.mixer.rows.iter().filter(|r| r.key != super::audio::MASTER && !r.windows_part())
    }

    /// The volume panel's rows: the device's, then the apps' unless they're
    /// folded away or hidden.
    pub(super) fn vol_rows(&self) -> Vec<super::audio::Row> {
        let apps = self.vol_apps().filter(|r| !self.cfg.volume_folded && !self.cfg.volume_hidden.contains(&r.exe()));
        self.mixer.master().into_iter().chain(apps).take(MAX_ROWS).cloned().collect()
    }

    /// The row over the apps, while there are any: a press folds them away
    /// or brings them back.
    pub(super) fn vol_head(&self) -> Option<RECT> {
        self.mixer.master()?;
        self.vol_apps().next()?;
        let top = self.px(PAD + ROW_H);
        Some(RECT { left: 0, top, right: self.px(VOL_W), bottom: top + self.px(HEAD_H) })
    }

    /// Where the rows end.
    fn vol_bottom(&self) -> i32 {
        let rows = self.vol_rows().len().max(1) as i32;
        self.px(PAD) + rows * self.px(ROW_H) + self.vol_head().map_or(0, |r| r.bottom - r.top)
    }

    /// Fold the apps away, or bring them back, and keep it that way.
    fn vol_fold(&mut self) {
        let on = !self.cfg.volume_folded;
        self.cfg.volume_folded = on;
        self.flyout.was = on.then_some(self.flyout.rect);
        self.paint_flyout();
        self.save_setting("the volume panel's apps", move |e| e.volume_folded = on);
    }

    /// Leave an app out of the volume panel, or put it back.
    pub fn vol_hide(&mut self, exe: String, hide: bool) {
        self.cfg.volume_hidden.retain(|x| *x != exe);
        if hide {
            self.cfg.volume_hidden.push(exe.clone());
        }
        self.log.info(format!("{exe} {} the volume panel", if hide { "hidden from" } else { "back in" }));
        self.flyout.was = Some(self.flyout.rect);
        self.paint_flyout();
        self.save_setting("what the volume panel hides", move |e| {
            e.volume_hidden.retain(|x| *x != exe);
            if hide {
                e.volume_hidden.push(exe.clone());
            }
        });
    }

    /// The menu for a right-click in the volume panel's list: the app there,
    /// if it can be hidden, and the hidden ones that could come back. None
    /// elsewhere.
    pub fn vol_menu_at(&self, x: i32, y: i32) -> Option<(Option<VolApp>, Vec<VolApp>)> {
        if self.flyout.open != Some(Panel::Volume) {
            return None;
        }
        let head = self.vol_head().is_some_and(|r| pt_in(&r, x, y));
        let row = self.vol_row_at(y).and_then(|i| self.vol_rows().into_iter().nth(i));
        if !head && row.is_none() {
            return None;
        }
        let named = |r: &super::audio::Row| (r.exe(), r.name.clone());
        let hidden: Vec<_> = self.vol_apps().filter(|r| self.cfg.volume_hidden.contains(&r.exe())).map(named).collect();
        let app = row.filter(|r| r.key != super::audio::MASTER).map(|r| named(&r));
        (app.is_some() || !hidden.is_empty()).then_some((app, hidden))
    }

    fn vol_track(&self, i: usize) -> (RECT, Track) {
        let head = self.vol_head().filter(|_| i > 0).map_or(0, |r| r.bottom - r.top);
        let top = self.px(PAD) + i as i32 * self.px(ROW_H) + head;
        let w = self.flyout.rect.right - self.flyout.rect.left;
        let row = RECT { left: 0, top, right: w, bottom: top + self.px(ROW_H) };
        let x = self.px(NAME_W);
        (row, Track { x, width: (w - x - self.px(VALUE_W)).max(1) })
    }

    pub(super) fn panel_width(&self) -> i32 {
        self.flyout.rect.right - self.flyout.rect.left
    }

    pub(super) fn ellipsize(&self, s: &Surface, text: &str, max_w: i32) -> String {
        let mut name = text.to_string();
        let mut cut = false;
        while name.chars().count() > 3 && s.text_size(self.text_font, &name).0 > max_w {
            name.pop();
            cut = true;
        }
        #[cfg(test)]
        if cut {
            super::surface::CUT.with(|c| c.borrow_mut().push(text.to_string()));
        }
        if cut {
            name.push('…');
        }
        name
    }

    fn paint_volume(&mut self, s: &mut Surface, w: i32) {
        let th = self.look;
        let rows = self.vol_rows();
        if rows.is_empty() {
            let r = RECT { left: 0, top: self.px(PAD), right: w, bottom: self.px(PAD + ROW_H) };
            s.text_centered(self.text_font, r, t!("No audio device"), th.fg_dim);
        }
        self.paint_outputs(s, w);
        self.paint_media(s, w);
        for (i, row) in rows.iter().enumerate() {
            let (rr, t) = self.vol_track(i);
            let cy = (rr.top + rr.bottom) / 2;
            let name_c = if row.muted { th.fg_dim } else { th.fg };
            let (_, lh) = s.text_size(self.text_font, &row.name);
            // The app's icon left of its name; a speaker for the device and
            // for system sounds.
            let isz = self.px(VOL_ICON);
            let ix = self.px(12);
            let icon = if row.key == super::audio::MASTER || !row.key.contains('\\') {
                HICON::default()
            } else {
                self.tasks.exe_icon(&row.key)
            };
            if icon.is_invalid() {
                let g = if row.muted { "\u{E74F}" } else { "\u{E767}" };
                s.text_centered(
                    self.small_glyph_font,
                    RECT { left: ix, top: cy - isz / 2, right: ix + isz, bottom: cy + isz / 2 },
                    g,
                    name_c,
                );
            } else {
                icons::draw(s, icon, ix, cy - isz / 2, isz);
            }
            let nx = ix + isz + self.px(8);
            let name = self.ellipsize(s, &row.name, self.px(NAME_W) - nx - self.px(8));
            s.text(self.text_font, nx, cy - lh / 2, &name, name_c);
            let v = match &self.flyout.drag {
                Some((k, v)) if *k == row.key => *v,
                _ => row.volume,
            };
            let line = self.px(2).max(2);
            // The row's output level, inside the track behind its line: a
            // session's level is after its own volume, so it never passes the
            // knob at full signal, and a longer bar is a louder app.
            let level = if row.muted {
                0.0
            } else {
                self.levels.iter().find(|(k, _)| *k == row.key).map(|(_, l)| *l).unwrap_or(0.0)
            };
            if level > 0.0 {
                let mh = self.px(6).max(4);
                let lw = ((t.width as f32) * level.min(1.0)).round() as i32;
                s.rect(t.x, cy - mh / 2, lw, mh, crate::theme::blend(self.fill, th.accent, 0.55));
            }
            s.rect(t.x, cy - line / 2, t.width, line, th.fg_dim);
            let kx = t.knob_x(v);
            let c = if row.muted { th.fg_dim } else { th.fg };
            s.rect(t.x, cy - line / 2, kx - t.x, line, c);
            let k = self.px(10);
            s.rect(kx - k / 2, cy - k / 2, k, k, c);
            let pct = format!("{}", (v * 100.0).round() as i32);
            let vr = RECT { left: t.x + t.width, top: rr.top, right: w, bottom: rr.bottom };
            s.text_centered(self.text_font, vr, &pct, th.fg_dim);
        }
        if let Some(r) = self.vol_head() {
            s.rect(self.px(12), r.top - 1, w - self.px(24), 1, th.fg_dim);
            let isz = self.px(VOL_ICON);
            let ix = self.px(12);
            let mid = (r.top + r.bottom) / 2;
            let g = if self.cfg.volume_folded { "\u{E70D}" } else { "\u{E70E}" };
            s.text_centered(
                self.small_glyph_font,
                RECT { left: ix, top: mid - isz / 2, right: ix + isz, bottom: mid + isz / 2 },
                g,
                th.fg_dim,
            );
            let words = t!("Apps");
            let (_, lh) = s.text_size(self.text_font, words);
            s.text(self.text_font, ix + isz + self.px(8), mid - lh / 2, words, th.fg_dim);
        }
    }

    /// The output switcher's choices (`App::switcher`).
    fn visible_outputs(&self) -> Vec<(OutTarget, crate::outputs::DevIcon)> {
        self.switcher()
    }

    /// Panel-coordinate rects of the output-device buttons, at the bottom.
    fn output_rects(&self) -> Vec<(OutTarget, crate::outputs::DevIcon, RECT)> {
        let top = self.vol_bottom() + self.px(OUT_GAP);
        let bw = self.px(OUT_BTN);
        self.visible_outputs()
            .into_iter()
            .enumerate()
            .map(|(n, (i, k))| {
                let left = self.px(8) + n as i32 * bw;
                (i, k, RECT { left, top, right: left + bw, bottom: top + self.px(ROW_H) })
            })
            .collect()
    }

    /// The now-playing row, below the device buttons, and its three buttons
    /// (previous, play/pause, next) at its right.
    fn media_rects(&self) -> Option<(RECT, [RECT; 3])> {
        self.now_playing.as_ref()?;
        let outs = if self.visible_outputs().is_empty() { 0 } else { self.px(ROW_H + OUT_GAP) };
        let top = self.vol_bottom() + outs + self.px(OUT_GAP);
        let w = self.px(VOL_W);
        let row = RECT { left: 0, top, right: w, bottom: top + self.px(MEDIA_H) };
        let b = self.px(MEDIA_BTN);
        let cy = (row.top + row.bottom) / 2;
        let btn = |n: i32| {
            let left = w - self.px(8) - b * (3 - n);
            RECT { left, top: cy - b / 2, right: left + b, bottom: cy + b / 2 }
        };
        Some((row, [btn(0), btn(1), btn(2)]))
    }

    fn media_at(&self, x: i32, y: i32) -> Option<super::media::Cmd> {
        let (_, b) = self.media_rects()?;
        let i = b.iter().position(|r| pt_in(r, x, y))?;
        [super::media::Cmd::Prev, super::media::Cmd::PlayPause, super::media::Cmd::Next].into_iter().nth(i)
    }

    fn paint_media(&mut self, s: &mut Surface, w: i32) {
        let th = self.look;
        let Some((row, btns)) = self.media_rects() else { return };
        let Some(np) = self.now_playing.clone() else { return };
        s.rect(self.px(12), row.top - self.px(OUT_GAP) / 2 - 1, w - self.px(24), 1, th.fg_dim);
        let text_r = RECT { left: self.px(14), right: btns[0].left - self.px(8), ..row };
        let mid = (row.top + row.bottom) / 2;
        let title = self.ellipsize(s, &np.title, text_r.right - text_r.left);
        let (_, lh) = s.text_size(self.text_font, "Ag");
        if np.artist.is_empty() {
            s.text(self.text_font, text_r.left, mid - lh / 2, &title, th.fg);
        } else {
            s.text(self.text_font, text_r.left, mid - lh, &title, th.fg);
            let artist = self.ellipsize(s, &np.artist, text_r.right - text_r.left);
            s.text(self.text_font, text_r.left, mid, &artist, th.fg_dim);
        }
        let glyphs = ["\u{E892}", if np.playing { "\u{E769}" } else { "\u{E768}" }, "\u{E893}"];
        let enabled = [np.can_prev, true, np.can_next];
        for i in 0..3 {
            let c = if enabled[i] { th.fg } else { th.fg_dim };
            s.text_centered(self.glyph_font, btns[i], glyphs[i], c);
        }
    }

    fn output_at(&self, x: i32, y: i32) -> Option<OutTarget> {
        self.output_rects().into_iter().find(|(_, _, r)| pt_in(r, x, y)).map(|(i, _, _)| i)
    }

    /// One icon button per output device; the current one is lit, and the
    /// name of the hovered (else the current) device shows beside them.
    fn paint_outputs(&mut self, s: &mut Surface, w: i32) {
        let th = self.look;
        let rects = self.output_rects();
        let Some(first) = rects.first().map(|(_, _, r)| *r) else { return };
        s.rect(self.px(12), first.top - self.px(OUT_GAP) / 2 - 1, w - self.px(24), 1, th.fg_dim);
        let mut right = first.left;
        for (t, kind, r) in &rects {
            let default = self.out_default(*t);
            let inner = RECT {
                left: r.left + self.px(3),
                top: r.top + self.px(4),
                right: r.right - self.px(3),
                bottom: r.bottom - self.px(4),
            };
            if default {
                s.fill(inner, crate::theme::blend(self.fill, th.fg, 0.16));
            } else if self.flyout.out_hover == Some(*t) {
                s.fill(inner, crate::theme::blend(self.fill, th.fg, 0.08));
            }
            let g = crate::mdi::glyph(kind.mdi()).unwrap_or_default();
            s.text_centered(self.mdi_font, *r, &g, if default { th.fg } else { th.fg_dim });
            // Paired but not connected: a dot under it, bright while connecting.
            if matches!(t, OutTarget::Paired(_)) {
                let d = self.px(3);
                let col = if self.out_connecting(*t) { th.fg } else { th.fg_dim };
                s.rect((r.left + r.right) / 2 - d / 2, r.bottom - self.px(6), d, d, col);
            }
            right = r.right;
        }
        // The hovered device's name, else what's happening, else the current one.
        let text = if let Some(t) = self.flyout.out_hover {
            Some(self.out_words(t))
        } else if let Some((name, _)) = &self.connecting {
            Some(tf!("Connecting to {name}...", name = name))
        } else if let Some(name) = &self.connect_failed {
            Some(tf!("{name} didn't connect", name = name))
        } else {
            self.mixer.outputs.iter().find(|o| o.default).map(|o| o.name.clone())
        };
        if let Some(o) = text {
            let tr = RECT { left: right + self.px(10), top: first.top, right: w - self.px(10), bottom: first.bottom };
            if tr.right > tr.left {
                let name = self.ellipsize(s, &o, tr.right - tr.left);
                let (_, lh) = s.text_size(self.text_font, &name);
                s.text(self.text_font, tr.left, (tr.top + tr.bottom - lh) / 2, &name, th.fg_dim);
            }
        }
    }

    fn vol_row_at(&self, y: i32) -> Option<usize> {
        (0..self.vol_rows().len()).find(|i| {
            let r = self.vol_track(*i).0;
            (r.top..r.bottom).contains(&y)
        })
    }

    // ----------------------------------------------------------- previews

    /// Preview sizes in pixels, from the settings: padding around the row,
    /// gap between thumbnails, title strip (0 with titles off), thumbnail
    /// width and height.
    fn prev_geom(&self) -> PrevGeom {
        let pct = self.cfg.sliders.get(crate::config::PREVIEW_SIZE) as i32;
        PrevGeom {
            pad: self.hpx(self.cfg.sliders.get(crate::config::PREVIEW_PADDING) as i32),
            gap: self.hpx(PREV_GAP),
            title: if self.cfg.preview_titles { self.hpx(PREV_TITLE) } else { 0 },
            w: self.hpx(PREV_W * pct / 100),
            area: self.hpx(PREV_H * pct / 100),
        }
    }

    /// Thumbnail width and count for button `i`, narrowed to fit the monitor.
    fn preview_cell_w(&self, i: usize) -> (i32, i32) {
        let g = self.prev_geom();
        let n = self.tasks.windows_of(i).len().clamp(1, PREV_MAX) as i32;
        // Beside the list of apps, on a bar at a side of the screen.
        let list = if self.flyout.open == Some(Panel::Apps) && self.edge().vertical() { self.apps_grid().0 } else { 0 };
        let room = self.host_room().0 - list - g.pad * 2 - g.gap * (n - 1);
        (g.w.min(room / n).max(self.hpx(80)), n)
    }

    /// The size of button `i`'s previews with the space around them.
    fn preview_size(&self, i: usize) -> (i32, i32) {
        let (cw, n) = self.preview_cell_w(i);
        let g = self.prev_geom();
        (cw * n + g.gap * (n - 1).max(0) + g.pad * 2, g.height() + self.tools_height(i))
    }

    /// How much higher button `i`'s previews are for apps' own buttons: the
    /// same for all of them if one window has any.
    fn tools_height(&self, i: usize) -> i32 {
        let any = self.tasks.windows_of(i).into_iter().take(PREV_MAX).any(|w| !self.tasks.tools(w).is_empty());
        if any {
            self.hpx(TOOLS_H)
        } else {
            0
        }
    }

    /// Place the apps' own buttons, in the middle under their previews.
    fn lay_tools(&mut self) {
        let (strip, most) = (self.flyout.tools_h, self.hpx(TOOL_BTN));
        let mut thumbs = std::mem::take(&mut self.flyout.thumbs);
        for t in &mut thumbs {
            let n = if strip == 0 { 0 } else { self.tasks.tools(t.win).len() as i32 };
            let b = most.min((t.cell.right - t.cell.left) / n.max(1));
            let left = (t.cell.left + t.cell.right - b * n) / 2;
            let top = t.cell.bottom - (strip + b) / 2;
            t.tools =
                (0..n).map(|k| RECT { left: left + b * k, top, right: left + b * (k + 1), bottom: top + b }).collect();
        }
        self.flyout.thumbs = thumbs;
    }

    /// The app of `window` said something about its own buttons.
    pub fn tools_changed(&mut self, window: isize) {
        if !self.flyout.thumbs.iter().any(|t| t.win == window) {
            return;
        }
        self.lay_tools();
        match self.flyout.open {
            Some(Panel::Apps) => return self.apps_changed(),
            Some(Panel::Preview(i)) if self.tools_height(i) != self.flyout.tools_h => self.build_thumbs(i, (0, 0)),
            _ => {}
        }
        self.paint_flyout();
        self.tip_refresh();
    }

    /// The words for button `n` under preview `t`, where it is on the screen,
    /// and that screen.
    pub fn tool_tip(&self, t: usize, n: usize) -> Option<(String, crate::edge::Rect, Anchor)> {
        let thumb = self.flyout.thumbs.get(t)?;
        let words = self.tasks.tools(thumb.win).get(n)?.0.tip.clone();
        let (r, p) = (thumb.tools.get(n)?, &self.flyout.rect);
        let at = crate::edge::Rect::new(r.left + p.left, r.top + p.top, r.right + p.left, r.bottom + p.top);
        Some((words, at, self.panel_anchor(self.flyout.open?, 0, 0)))
    }

    /// The scale of the monitor the panel is on.
    pub fn panel_dpi(&self) -> u32 {
        self.flyout.host.and_then(|m| self.sec_dpi(m)).unwrap_or(self.dpi)
    }

    /// Tell the app that its button `n` under preview `i` was pressed, as
    /// Windows' taskbar does.
    fn press_tool(&mut self, i: usize, n: usize) {
        const THBN_CLICKED: usize = 0x1800;
        let win = self.flyout.thumbs[i].win;
        let Some((id, dismisses)) =
            self.tasks.tools(win).get(n).filter(|(b, _)| b.works()).map(|(b, _)| (b.id, b.dismisses()))
        else {
            return;
        };
        let what = windows::Win32::Foundation::WPARAM(THBN_CLICKED << 16 | (id & 0xFFFF) as usize);
        unsafe {
            // It may open a window of its own.
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd(win), Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let _ = PostMessageW(Some(hwnd(win)), WM_COMMAND, what, windows::Win32::Foundation::LPARAM(0));
        }
        if dismisses {
            self.close_panel();
        }
    }

    fn clear_thumbs(&mut self) {
        for t in self.flyout.thumbs.drain(..) {
            unsafe {
                let _ = windows::Win32::Graphics::Dwm::DwmUnregisterThumbnail(t.id);
            }
        }
        self.flyout.prev_hover = None;
    }

    /// Register a compositor thumbnail of each of button `i`'s windows in
    /// the panel, fitted into its cell. `at` is where the previews start in
    /// the panel.
    fn build_thumbs(&mut self, i: usize, at: (i32, i32)) {
        use windows::Win32::Graphics::Dwm::*;
        // Kept across a rebuild, so the highlight doesn't drop out.
        let hover = self.flyout.prev_hover;
        self.clear_thumbs();
        self.flyout.thumbs_at = at;
        self.flyout.tools_h = self.tools_height(i);
        let (cw, _) = self.preview_cell_w(i);
        let g = self.prev_geom();
        let (pad, gap, title_h, area_h) = (g.pad, g.gap, g.title, g.area);
        let dest = hwnd(self.flyout.hwnd);
        for (n, win) in self.tasks.windows_of(i).into_iter().take(PREV_MAX).enumerate() {
            let (left, top) = (at.0 + pad + n as i32 * (cw + gap), at.1 + pad);
            let cell = RECT { left, top, right: left + cw, bottom: top + title_h + area_h + self.flyout.tools_h };
            // With titles off there's no strip for the close button.
            let close =
                RECT { left: cell.right - title_h, top: cell.top, right: cell.right, bottom: cell.top + title_h };
            let title = {
                let mut buf = [0u16; 256];
                let n = unsafe { GetWindowTextW(hwnd(win), &mut buf) };
                String::from_utf16_lossy(&buf[..n.max(0) as usize])
            };
            let Ok(id) = (unsafe { DwmRegisterThumbnail(dest, hwnd(win)) }) else { continue };
            // Fit the window's shape inside the area under the title.
            let inset = if title_h == 0 { 0 } else { self.px(4) };
            let area = RECT {
                left: cell.left + inset,
                top: cell.top + title_h,
                right: cell.right - inset,
                bottom: top + title_h + area_h - inset,
            };
            let (aw, ah) = (area.right - area.left, area.bottom - area.top);
            let src = unsafe { DwmQueryThumbnailSourceSize(id) }.unwrap_or_default();
            let (sw, sh) = (src.cx.max(1) as f64, src.cy.max(1) as f64);
            let scale = (aw as f64 / sw).min(ah as f64 / sh).min(1.0);
            let (w, h) = ((sw * scale) as i32, (sh * scale) as i32);
            let x = area.left + (aw - w) / 2;
            let y = area.top + (ah - h) / 2;
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT { left: x, top: y, right: x + w, bottom: y + h },
                opacity: 255,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(id, &props);
            }
            self.flyout.thumbs.push(Thumb { win, id, cell, close, title, tools: Vec::new() });
        }
        self.lay_tools();
        self.flyout.prev_hover = hover.filter(|(j, _)| *j < self.flyout.thumbs.len());
    }

    /// The window, and what of its preview, at panel point `(x, y)`.
    fn thumb_at(&self, x: i32, y: i32) -> Option<(usize, Spot)> {
        let i = self.flyout.thumbs.iter().position(|t| pt_in(&t.cell, x, y))?;
        let t = &self.flyout.thumbs[i];
        let tool = t.tools.iter().position(|r| pt_in(r, x, y)).map(Spot::Tool);
        let close = (t.close.bottom > t.close.top && pt_in(&t.close, x, y)).then_some(Spot::Close);
        Some((i, close.or(tool).unwrap_or(Spot::Window)))
    }

    /// Titles, close buttons and the apps' own buttons; the compositor draws
    /// the thumbnails on top.
    fn paint_preview(&mut self, s: &mut Surface) {
        let th = self.look;
        let title_h = self.prev_geom().title;
        for (i, t) in self.flyout.thumbs.iter().enumerate() {
            let hover = self.flyout.prev_hover.filter(|(j, _)| *j == i);
            let behind = if hover.is_some() { crate::theme::blend(self.fill, th.fg, 0.08) } else { self.fill };
            s.fill(t.cell, behind);
            for (n, ((b, icon), r)) in self.tasks.tools(t.win).into_iter().zip(&t.tools).enumerate() {
                if b.lights() && hover == Some((i, Spot::Tool(n))) {
                    s.fill(*r, crate::theme::blend(self.fill, th.fg, 0.18));
                }
                let size = self.hpx(TOOL_ICON).min(r.right - r.left);
                let (x, y) = ((r.left + r.right - size) / 2, (r.top + r.bottom - size) / 2);
                icons::draw(s, icon, x, y, size);
                if b.disabled() {
                    s.blend(&vec![crate::theme::veil(behind, 0.6); (size * size) as usize], x, y, size, size);
                }
            }
            if title_h == 0 {
                continue;
            }
            let tr = RECT {
                left: t.cell.left + self.px(8),
                top: t.cell.top,
                right: t.close.left,
                bottom: t.cell.top + title_h,
            };
            s.text_in(self.text_font, tr, &t.title, th.fg, windows::Win32::Graphics::Gdi::DT_LEFT);
            if hover.is_some() {
                let on_close = hover == Some((i, Spot::Close));
                if on_close {
                    s.fill(t.close, th.bad);
                }
                s.text_centered(
                    self.small_glyph_font,
                    t.close,
                    "\u{E711}",
                    if on_close { th.on_accent } else { th.fg_dim },
                );
            }
        }
    }

    /// Read the previewed windows' titles again. True if one changed.
    fn refresh_titles(&mut self) -> bool {
        let mut renamed = false;
        for t in &mut self.flyout.thumbs {
            let mut buf = [0u16; 256];
            let n = unsafe { GetWindowTextW(hwnd(t.win), &mut buf) };
            let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
            if title != t.title {
                t.title = title;
                renamed = true;
            }
        }
        renamed
    }

    /// The app buttons changed: keep the preview on its button, or close it
    /// when that button has no windows left.
    pub fn preview_tasks_changed(&mut self) {
        if self.flyout.open == Some(Panel::Apps) {
            return self.apps_changed();
        }
        let Some(Panel::Preview(_)) = self.flyout.open else { return };
        let key = self.flyout.preview_key.clone();
        let i = (0..self.tasks.len()).find(|i| self.tasks.slot_key(*i) == key);
        match i {
            // Same windows: only the titles may have changed. Re-registering
            // the thumbnails here made them flash grey whenever any window's
            // title changed.
            Some(i)
                if !self.tasks.windows_of(i).is_empty()
                    && self.flyout.open == Some(Panel::Preview(i))
                    && self.tasks.windows_of(i).iter().take(PREV_MAX).eq(self.flyout.thumbs.iter().map(|t| &t.win)) =>
            {
                if self.refresh_titles() {
                    self.paint_flyout();
                }
            }
            Some(i) if !self.tasks.windows_of(i).is_empty() => {
                self.flyout.open = Some(Panel::Preview(i));
                self.build_thumbs(i, (0, 0));
                self.paint_flyout();
            }
            _ => self.close_panel(),
        }
    }

    // ------------------------------------------------------ light sliders

    /// The light a Home Assistant button's right-click adjusts.
    fn panel_light_entity(&self) -> Option<String> {
        let Some(Panel::Light(i)) = self.flyout.open else { return None };
        self.buttons.get(i)?.cfg.sliders.clone()
    }

    /// Slider `col` (0 brightness, 1 colour temperature): its column and
    /// its vertical track, top to bottom, in panel coordinates.
    fn light_column(&self, col: usize) -> (RECT, i32, i32) {
        let h = self.flyout.rect.bottom - self.flyout.rect.top;
        let left = self.px(LIGHT_PAD_X) + col as i32 * self.px(LIGHT_COL);
        let r = RECT { left, top: 0, right: left + self.px(LIGHT_COL), bottom: h };
        let top = self.px(PAD + LIGHT_TEXT) + self.px(6);
        let bottom = h - self.px(LIGHT_PAD_BOTTOM + LIGHT_GLYPH) - self.px(4);
        (r, top, bottom.max(top + 1))
    }

    /// The slider value at panel `y`: the top of the track is 1.
    fn light_value_at(&self, col: usize, y: i32) -> f64 {
        let (_, top, bottom) = self.light_column(col);
        ((bottom - y) as f64 / (bottom - top) as f64).clamp(0.0, 1.0)
    }

    fn light_col_at(&self, x: i32) -> Option<usize> {
        (0..2).find(|c| {
            let (r, _, _) = self.light_column(*c);
            x >= r.left && x < r.right
        })
    }

    fn panel_light_levels(&self) -> Option<crate::ha::LightLevels> {
        let e = self.entities.get(&self.panel_light_entity()?)?;
        Some(crate::ha::LightLevels::of(e))
    }

    /// The drag, then an unconfirmed send, then what Home Assistant says.
    fn panel_light_value(&self, row: usize) -> Option<f64> {
        if let Some((k, v)) = &self.flyout.drag {
            if *k == format!("light:{row}") {
                return Some(*v);
            }
        }
        if let Some(v) = self.flyout.light_pending[row] {
            return Some(v);
        }
        let l = self.panel_light_levels();
        let from_ha = l.as_ref().and_then(|l| if row == 0 { l.brightness } else { l.temperature });
        if from_ha.is_some() {
            return from_ha;
        }
        // An off light reports no colour temperature: show what the sliders
        // last set for this button instead of a dash.
        let Some(Panel::Light(i)) = self.flyout.open else { return None };
        let key = Self::light_key(&self.buttons.get(i)?.cfg);
        let saved = self.light_memory.iter().find(|s| s.key == key)?;
        if row == 0 {
            saved.brightness
        } else {
            let (lo, hi) = l.map(|l| (l.min_kelvin, l.max_kelvin)).unwrap_or((2000.0, 6500.0));
            saved.kelvin.map(|k| ((k - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0))
        }
    }

    /// Send a slider position as `light.turn_on`; while dragging, at most
    /// every 100 ms (`force` sends regardless).
    fn panel_light_send(&mut self, row: usize, v: f64, force: bool) {
        let now = now_us();
        if !force && now - self.flyout.light_sent_us < 100_000.0 {
            self.paint_flyout();
            return;
        }
        let Some(entity) = self.panel_light_entity() else { return };
        let data = if row == 0 {
            crate::ha::LightLevels::brightness_data(v)
        } else {
            let l = self.panel_light_levels().unwrap_or(crate::ha::LightLevels {
                brightness: None,
                temperature: None,
                min_kelvin: 2000.0,
                max_kelvin: 6500.0,
            });
            l.temperature_data(v)
        };
        if let Some(ha) = &self.ha {
            ha.call(&entity, "turn_on", Some(data));
        }
        // Remember the final value of each change, for the button's
        // restoring left-click.
        if force {
            if let Some(Panel::Light(i)) = self.flyout.open {
                if row == 0 {
                    self.remember_light(i, Some(v), None);
                } else {
                    let (lo, hi) =
                        self.panel_light_levels().map(|l| (l.min_kelvin, l.max_kelvin)).unwrap_or((2000.0, 6500.0));
                    self.remember_light(i, None, Some(lo + v * (hi - lo)));
                }
            }
        }
        self.flyout.light_sent_us = now;
        self.flyout.light_pending[row] = Some(v);
        self.paint_flyout();
    }

    /// Home Assistant reported a change: drop unconfirmed values for it.
    pub fn panel_light_changed(&mut self, entity: &str) {
        if self.panel_light_entity().as_deref() == Some(entity) {
            self.flyout.light_pending = [None, None];
        }
    }

    /// Slider `col`'s value as it's written over it.
    fn light_words(&self, col: usize, v: Option<f64>) -> String {
        match (col, v) {
            (_, None) => "-".to_string(),
            (0, Some(v)) => format!("{}%", (v * 100.0).round() as i32),
            (_, Some(v)) => {
                let (lo, hi) =
                    self.panel_light_levels().map(|l| (l.min_kelvin, l.max_kelvin)).unwrap_or((2000.0, 6500.0));
                format!("{}K", (lo + v * (hi - lo)).round() as i32)
            }
        }
    }

    /// Two vertical sliders, brightness then colour temperature, each with
    /// its value above and its icon below.
    fn paint_light(&mut self, s: &mut Surface, _w: i32, _i: usize) {
        let th = self.look;
        for col in 0..2 {
            let (r, top, bottom) = self.light_column(col);
            let cx = (r.left + r.right) / 2;
            let v = self.panel_light_value(col);
            let line = self.px(2).max(2);
            if col == 1 {
                // The track shows the colours it sets, coolest at the top.
                let wide = self.px(5).max(3);
                let x = cx - wide / 2;
                if !th.dark {
                    // White would be lost on a light panel.
                    s.rect(x - 1, top - 1, wide + 2, bottom - top + 2, th.fg_dim);
                }
                for y in top..bottom {
                    s.rect(
                        x,
                        y,
                        wide,
                        1,
                        crate::slider::temperature_color((bottom - y) as f64 / (bottom - top) as f64),
                    );
                }
                if let Some(v) = v {
                    let ky = bottom - ((bottom - top) as f64 * v).round() as i32;
                    let k = self.px(12);
                    let rim = self.px(1).max(1);
                    s.rect(
                        cx - k / 2 - rim,
                        ky - k / 2 - rim,
                        k + rim * 2,
                        k + rim * 2,
                        if th.dark { self.fill } else { th.fg_dim },
                    );
                    s.rect(cx - k / 2, ky - k / 2, k, k, crate::slider::temperature_color(v));
                }
            } else {
                s.rect(cx - line / 2, top, line, bottom - top, th.fg_dim);
            }
            if let (0, Some(v)) = (col, v) {
                let ky = bottom - ((bottom - top) as f64 * v).round() as i32;
                s.rect(cx - line / 2, ky, line, bottom - ky, th.fg);
                let k = self.px(12);
                s.rect(cx - k / 2, ky - k / 2, k, k, th.fg);
            }
            let text = self.light_words(col, v);
            let tr = RECT { left: r.left, top: self.px(PAD), right: r.right, bottom: self.px(PAD + LIGHT_TEXT) };
            s.text_centered(self.text_font, tr, &text, th.fg_dim);
            let glyph = if col == 0 { super::paint::G_BRIGHT } else { super::paint::G_TEMP };
            let gr = RECT {
                left: r.left,
                top: r.bottom - self.px(LIGHT_PAD_BOTTOM + LIGHT_GLYPH),
                right: r.right,
                bottom: r.bottom - self.px(LIGHT_PAD_BOTTOM),
            };
            s.text_centered(self.small_glyph_font, gr, glyph, th.fg_dim);
        }
    }

    // ----------------------------------------------------------- calendar

    fn cal_today() -> (i32, u32, u32) {
        let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        (st.wYear as i32, st.wMonth as u32, st.wDay as u32)
    }

    /// Panel-coordinate rects: (previous arrow, next arrow, footer link).
    fn cal_controls(&self) -> (RECT, RECT, RECT) {
        let w = self.flyout.rect.right - self.flyout.rect.left;
        let h = self.flyout.rect.bottom - self.flyout.rect.top;
        let (pad, cell, head) = (self.px(PAD), self.px(CAL_CELL), self.px(CAL_HEAD));
        let next = RECT { left: w - pad - cell, top: pad, right: w - pad, bottom: pad + head };
        let prev = RECT { left: next.left - cell, right: next.left, ..next };
        let foot = RECT { left: pad, top: h - pad - self.px(CAL_FOOT), right: w - pad, bottom: h - pad };
        (prev, next, foot)
    }

    /// The day in week `row` and column `col` of the month.
    fn cal_day(&self, row: usize, col: usize) -> RECT {
        let cell = self.px(CAL_CELL);
        let left = (self.panel_width() - cell * 7) / 2 + col as i32 * cell;
        let top = self.px(PAD) + self.px(CAL_HEAD) + self.px(CAL_WEEK) + row as i32 * cell;
        RECT { left, top, right: left + cell, bottom: top + cell }
    }

    fn cal_hit(&self, x: i32, y: i32) -> Option<usize> {
        let (p, n, f) = self.cal_controls();
        if pt_in(&p, x, y) {
            Some(CAL_PREV)
        } else if pt_in(&n, x, y) {
            Some(CAL_NEXT)
        } else if pt_in(&f, x, y) {
            Some(CAL_SETTINGS)
        } else {
            None
        }
    }

    /// The battery panel's title and rows: (label, value, old or not).
    pub fn battery_lines(&self, i: usize) -> Vec<(String, String, bool)> {
        use crate::battery::Kind as B;
        let low = crate::battery::low(&self.batteries, self.cfg.battery_threshold);
        let Some(b) = low.get(i) else { return Vec::new() };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let value = |level: u8, charging: bool| format!("{level}%{}", if charging { t!(", charging") } else { "" });
        if matches!(b.kind, B::Earbuds | B::Case) {
            let a = &self.airpods;
            let mut out = Vec::new();
            for (label, v) in [(t!("Left"), a.left), (t!("Right"), a.right), (t!("Case"), a.case)] {
                match v {
                    Some((level, charging, seen)) => {
                        let age = now.saturating_sub(seen);
                        let old = age >= 10 * 60;
                        let text = if old {
                            format!("{}, {}", value(level, false), crate::airpods::age_text(age))
                        } else {
                            value(level, charging)
                        };
                        out.push((label.to_string(), text, old));
                    }
                    None => out.push((label.to_string(), t!("not seen yet").into(), true)),
                }
            }
            return out;
        }
        vec![(b.name.clone(), value(b.level, b.charging), b.stale)]
    }

    fn battery_title(&self, i: usize) -> String {
        use crate::battery::Kind::{Case, Earbuds};
        let low = crate::battery::low(&self.batteries, self.cfg.battery_threshold);
        if low.get(i).is_some_and(|b| matches!(b.kind, Earbuds | Case)) {
            self.airpods.name().to_string()
        } else {
            t!("Battery").to_string()
        }
    }

    fn paint_battery(&mut self, s: &mut Surface, w: i32, i: usize) {
        let th = self.look;
        let title = self.battery_title(i);
        let (pad, row) = (self.px(PAD), self.px(BATT_ROW));
        let x = pad + self.px(8);
        let line = |s: &mut Surface, y: i32, left: &str, right: &str, c: crate::theme::Rgb, font| {
            let r = RECT { left: x, top: y, right: w - x, bottom: y + row };
            let (_, lh) = s.text_size(font, left);
            s.text(font, r.left, (r.top + r.bottom - lh) / 2, left, c);
            let (rw, _) = s.text_size(font, right);
            s.text(font, r.right - rw, (r.top + r.bottom - lh) / 2, right, c);
        };
        line(s, pad, &title, "", th.fg, self.text_font);
        for (n, (label, value, old)) in self.battery_lines(i).iter().enumerate() {
            let c = if *old { th.fg_dim } else { th.fg };
            line(s, pad + row * (n as i32 + 1), label, value, c, self.text_font);
        }
    }

    fn paint_calendar(&mut self, s: &mut Surface, w: i32) {
        use crate::calendar;
        let th = self.look;
        let (ty, tm, td) = Self::cal_today();
        let (y, m) = calendar::add_months(ty, tm, self.flyout.cal_offset);
        let (pad, cell) = (self.px(PAD), self.px(CAL_CELL));
        let (prev, next, foot) = self.cal_controls();
        let region = super::locale::Region::user();
        let first = super::locale::Region::users_first_day();
        let title = region.month(y, m);
        let (_, lh) = s.text_size(self.text_font, &title);
        s.text(self.text_font, pad + self.px(12), (prev.top + prev.bottom - lh) / 2, &title, th.fg);
        s.text_centered(self.small_glyph_font, prev, "\u{E70E}", th.fg); // ChevronUp
        s.text_centered(self.small_glyph_font, next, "\u{E70D}", th.fg); // ChevronDown
        let grid_w = cell * 7;
        let x0 = (w - grid_w) / 2;
        let wy = pad + self.px(CAL_HEAD);
        for i in 0..7 {
            let r = RECT { left: x0 + i * cell, top: wy, right: x0 + (i + 1) * cell, bottom: wy + self.px(CAL_WEEK) };
            s.text_centered(self.text_font, r, &region.short_day((first + i as u32) % 7), th.fg_dim);
        }
        for (row, week) in calendar::grid(y, m, first).iter().enumerate() {
            for (col, day) in week.iter().enumerate() {
                let Some(day) = day else { continue };
                let r = self.cal_day(row, col);
                let today = (y, m, *day) == (ty, tm, td);
                if today {
                    let inset = self.px(4);
                    s.fill(
                        RECT {
                            left: r.left + inset,
                            top: r.top + inset,
                            right: r.right - inset,
                            bottom: r.bottom - inset,
                        },
                        th.fg,
                    );
                }
                s.text_centered(self.text_font, r, &day.to_string(), if today { self.fill } else { th.fg });
            }
        }
        s.rect(pad + self.px(8), foot.top, w - 2 * pad - self.px(16), 1, th.fg_dim);
        s.text_centered(self.text_font, foot, t!("Date and time settings"), th.fg_dim);
    }

    // ----------------------------------------------------------- overflow

    /// The tray area the open panel shows: the overflow, or a group.
    fn tray_area(&self) -> Option<Area> {
        match self.flyout.open {
            Some(Panel::Overflow) => Some(Area::Overflow),
            Some(Panel::TrayGroup(g)) => Some(Area::Group(g)),
            _ => None,
        }
    }

    fn paint_overflow(&mut self, s: &mut Surface, w: i32, h: i32) {
        let th = self.look;
        let area = self.tray_area().unwrap_or(Area::Overflow);
        let n = tray::count(area);
        let cell = self.px(CELL);
        let pad = self.px(PAD);
        self.flyout.cells = (0..n)
            .map(|i| {
                let (c, r) = ((i % COLS) as i32, (i / COLS) as i32);
                RECT {
                    left: pad + c * cell,
                    top: pad + r * cell,
                    right: pad + (c + 1) * cell,
                    bottom: pad + (r + 1) * cell,
                }
            })
            .collect();
        if n == 0 {
            s.text_centered(
                self.text_font,
                RECT { left: 0, top: 0, right: w, bottom: h },
                t!("Drop icons here"),
                th.fg_dim,
            );
        }
        let ip = self.px(self.cfg.sliders.get(crate::config::TRAY_ICON_SIZE) as i32);
        let dragged = self.tray_drag.as_ref().filter(|d| d.active && d.from == area).map(|d| d.index);
        let cells = self.flyout.cells.clone();
        for (i, c) in cells.iter().enumerate() {
            if let Some(ic) = tray::icon(area, i) {
                if dragged == Some(i) {
                    s.fill(*c, th.border);
                }
                let cx = (c.left + c.right) / 2;
                let cy = (c.top + c.bottom) / 2;
                let (custom, dim) = tray::look(area, i);
                let dim = crate::tray_layout::effective_dim(dim, self.cfg.sliders.get(crate::config::TRAY_DIM));
                self.draw_tray_icon(s, ic, custom.as_deref(), dim, cx - ip / 2, cy - ip / 2, ip);
            }
        }
        if let Some(TrayDrag { active: true, drop: Some((Area::Overflow, idx)), .. }) = &self.tray_drag {
            // Where the icon will land: before cell `idx`, or after the last.
            let (x, top) = match cells.get(*idx) {
                Some(c) => (c.left, c.top),
                None => cells.last().map(|c| (c.right, c.top)).unwrap_or((pad, pad)),
            };
            s.rect(x - 1, top + self.px(6), self.px(2).max(2), cell - self.px(12), th.fg);
        }
        tray::set_overflow_rects(self.flyout.cells_screen());
    }

    /// Icon `i` of the open tray panel: the panel on the screen, and the
    /// icon's cell in it.
    pub fn tray_cell(&self, i: usize) -> Option<(RECT, RECT)> {
        self.tray_area()?;
        Some((self.flyout.rect, *self.flyout.cells.get(i)?))
    }

    fn overflow_cell_at(&self, x: i32, y: i32) -> Option<usize> {
        self.flyout.cells.iter().position(|c| pt_in(c, x, y))
    }

    // ---------------------------------------------------------- bluetooth

    /// A row's two texts and their colours.
    fn bt_words(&self, row: BtRow) -> (String, &'static str, crate::theme::Rgb, crate::theme::Rgb) {
        let th = self.look;
        let bright = |on: bool| if on { th.fg } else { th.fg_dim };
        match row {
            BtRow::Power => {
                let on = self.radios.get(radios::Which::Bluetooth);
                let state = match on {
                    Some(true) => t!("On"),
                    Some(false) => t!("Off"),
                    None => t!("Unavailable"),
                };
                (t!("Bluetooth").into(), state, th.fg, bright(on == Some(true)))
            }
            BtRow::Device(d) => {
                let dev = &self.bt_devices[d];
                (
                    dev.name.clone(),
                    if dev.connected { t!("Connected") } else { t!("Connect") },
                    th.fg,
                    bright(dev.connected),
                )
            }
            BtRow::Pair => (t!("Pair a new device").into(), "", th.fg_dim, th.fg_dim),
            BtRow::Settings => (t!("Bluetooth settings").into(), "", th.fg_dim, th.fg_dim),
        }
    }

    fn paint_bluetooth(&mut self, s: &mut Surface, w: i32) {
        let th = self.look;
        let pad = self.px(PAD);
        let rows = self.bt_rows();
        let lh = s.text_size(self.text_font, "Ag").1;
        for (i, row) in rows.iter().enumerate() {
            let top = pad + i as i32 * self.px(ROW_H);
            let bottom = top + self.px(ROW_H);
            let cy = (top + bottom) / 2;
            let (left, right, left_c, right_c) = self.bt_words(*row);
            let rw = if right.is_empty() { 0 } else { s.text_size(self.text_font, right).0 };
            let name = self.ellipsize(s, &left, w - rw - self.px(40));
            s.text(self.text_font, self.px(14), cy - lh / 2, &name, left_c);
            if !right.is_empty() {
                s.text(self.text_font, w - self.px(14) - rw, cy - lh / 2, right, right_c);
            }
            // Lines under the power row and under the last device.
            let last_device = matches!(row, BtRow::Device(_)) && matches!(rows.get(i + 1), Some(BtRow::Pair));
            if matches!(row, BtRow::Power) || last_device {
                s.rect(self.px(12), bottom - 1, w - self.px(24), 1, th.fg_dim);
            }
        }
    }

    fn bt_row_at(&self, y: i32) -> Option<usize> {
        let top = self.px(PAD);
        if y < top {
            return None;
        }
        let i = ((y - top) / self.px(ROW_H)) as usize;
        (i < self.bt_rows().len()).then_some(i)
    }

    // ----------------------------------------------------- PC battery, Quick

    fn paint_pc_battery(&mut self, s: &mut Surface, w: i32) {
        let th = self.look;
        let Some(p) = self.pc_power else { return };
        let (pad, row) = (self.px(PAD), self.px(BATT_ROW));
        let lh = s.text_size(self.text_font, "Ag").1;
        let x = pad + self.px(8);
        for (n, (text, c)) in [
            (t!("Battery").to_string(), th.fg),
            (p.text(), th.fg),
            (t!("Power & battery settings").to_string(), th.fg_dim),
        ]
        .iter()
        .enumerate()
        {
            let top = pad + row * n as i32;
            let t = self.ellipsize(s, text, w - 2 * x);
            s.text(self.text_font, x, top + (row - lh) / 2, &t, *c);
        }
    }

    fn quick_rows(&self) -> Vec<QuickRow> {
        let mut v = Vec::new();
        if self.radios.get(radios::Which::Wifi).is_some() {
            v.push(QuickRow::Wifi);
        }
        if self.radios.get(radios::Which::Bluetooth).is_some() {
            v.push(QuickRow::Bluetooth);
        }
        if !v.is_empty() {
            v.push(QuickRow::Airplane);
        }
        v.extend([QuickRow::NightLight, QuickRow::DoNotDisturb, QuickRow::Focus]);
        if self.pc_power.is_some() {
            v.push(QuickRow::BatterySaver);
        }
        v.extend([QuickRow::Accessibility, QuickRow::Windows]);
        v
    }

    fn quick_row_at(&self, y: i32) -> Option<usize> {
        let top = self.px(PAD);
        if y < top {
            return None;
        }
        let i = ((y - top) / self.px(ROW_H)) as usize;
        (i < self.quick_rows().len()).then_some(i)
    }

    /// Airplane mode on or off: every radio NimbleBar can reach off, or both
    /// back on (the bar's own button and the Quick settings panel).
    pub fn toggle_airplane(&mut self) {
        let going_on = !self.airplane();
        if let Some(r) = &self.radio_handle {
            for which in [radios::Which::Wifi, radios::Which::Bluetooth] {
                // On: switch off what's on. Off: switch both back on.
                if self.radios.get(which) == Some(going_on) {
                    r.toggle(which);
                }
            }
        }
    }

    /// Airplane mode here: every radio NimbleBar can reach is off.
    pub fn airplane(&self) -> bool {
        let r = [self.radios.get(radios::Which::Wifi), self.radios.get(radios::Which::Bluetooth)];
        r.iter().any(|x| x.is_some()) && r.iter().all(|x| *x != Some(true))
    }

    /// A row's name, its state, and whether it's on.
    /// Whether a press switches `row` here, or else opens Windows' page.
    fn quick_switches(&self, row: QuickRow) -> bool {
        match row {
            QuickRow::Wifi => self.radios.get(radios::Which::Wifi).is_some(),
            QuickRow::Bluetooth => self.radios.get(radios::Which::Bluetooth).is_some(),
            QuickRow::Airplane => true,
            QuickRow::NightLight => self.quiet.night_light.is_some(),
            QuickRow::DoNotDisturb => self.quiet.do_not_disturb.is_some(),
            QuickRow::Focus | QuickRow::BatterySaver | QuickRow::Accessibility | QuickRow::Windows => false,
        }
    }

    fn quick_words(&self, row: QuickRow) -> (&'static str, &'static str, bool) {
        let onoff = |v: Option<bool>| match v {
            Some(true) => t!("On"),
            Some(false) => t!("Off"),
            None => "",
        };
        let or_page = |v: Option<bool>| if v.is_some() { onoff(v) } else { t!("Settings") };
        let (q, radio) = (self.quiet, |w| self.radios.get(w));
        match row {
            QuickRow::Wifi => {
                (t!("Wi-Fi"), onoff(radio(radios::Which::Wifi)), radio(radios::Which::Wifi) == Some(true))
            }
            QuickRow::Bluetooth => {
                (t!("Bluetooth"), onoff(radio(radios::Which::Bluetooth)), radio(radios::Which::Bluetooth) == Some(true))
            }
            QuickRow::Airplane => (t!("Airplane mode"), onoff(Some(self.airplane())), self.airplane()),
            QuickRow::NightLight => (t!("Night light"), or_page(q.night_light), q.night_light == Some(true)),
            QuickRow::DoNotDisturb => (t!("Do not disturb"), or_page(q.do_not_disturb), q.do_not_disturb == Some(true)),
            QuickRow::Focus => (t!("Focus session"), t!("Settings"), false),
            QuickRow::BatterySaver => {
                let on = self.pc_power.is_some_and(|p| p.saver);
                (t!("Battery saver"), if on { t!("On") } else { t!("Settings") }, on)
            }
            QuickRow::Accessibility => (t!("Accessibility"), t!("Settings"), false),
            QuickRow::Windows => (t!("Windows quick settings"), "", false),
        }
    }

    fn paint_quick(&mut self, s: &mut Surface, w: i32) {
        let th = self.look;
        let pad = self.px(PAD);
        let rows = self.quick_rows();
        let lh = s.text_size(self.text_font, "Ag").1;
        for (i, row) in rows.iter().enumerate() {
            let top = pad + i as i32 * self.px(ROW_H);
            let cy = top + self.px(ROW_H) / 2;
            let (left, right, on) = self.quick_words(*row);
            s.text(self.text_font, self.px(14), cy - lh / 2, left, th.fg);
            if !right.is_empty() {
                let rw = s.text_size(self.text_font, right).0;
                s.text(self.text_font, w - self.px(14) - rw, cy - lh / 2, right, if on { th.fg } else { th.fg_dim });
            }
            if matches!(row, QuickRow::Airplane) {
                s.rect(self.px(12), top + self.px(ROW_H) - 1, w - self.px(24), 1, th.fg_dim);
            }
        }
    }

    /// Wi-Fi, Bluetooth, night light and do not disturb switch here;
    /// airplane mode turns the first two off (or back on); the rest open
    /// their Windows settings page.
    fn quick_activate(&mut self, i: usize) {
        let Some(row) = self.quick_rows().get(i).copied() else { return };
        let page = match row {
            QuickRow::Wifi | QuickRow::Bluetooth => {
                let which = if row == QuickRow::Wifi { radios::Which::Wifi } else { radios::Which::Bluetooth };
                if let Some(r) = &self.radio_handle {
                    r.toggle(which);
                }
                None
            }
            QuickRow::Airplane => {
                self.toggle_airplane();
                None
            }
            QuickRow::NightLight | QuickRow::DoNotDisturb => {
                use super::quiet::What;
                self.toggle_quiet(if row == QuickRow::NightLight { What::NightLight } else { What::DoNotDisturb });
                None
            }
            QuickRow::Focus => Some("ms-settings:quiethours"),
            QuickRow::BatterySaver => Some("ms-settings:batterysaver"),
            QuickRow::Accessibility => Some("ms-settings:easeofaccess"),
            QuickRow::Windows => {
                self.close_panel();
                use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_LWIN};
                super::app::send_keys(&[VK_LWIN, VIRTUAL_KEY(b'A' as u16)]);
                return;
            }
        };
        match page {
            Some(p) => {
                self.close_panel();
                self.tasks.launch(p);
            }
            None => self.paint_flyout(),
        }
    }

    fn bt_activate(&mut self, i: usize) {
        let Some(row) = self.bt_rows().get(i).copied() else { return };
        match row {
            BtRow::Power => {
                if let Some(r) = &self.radio_handle {
                    r.toggle(radios::Which::Bluetooth);
                }
            }
            BtRow::Device(d) => {
                let dev = self.bt_devices[d].clone();
                self.log.info(format!(
                    "Bluetooth: {} {}",
                    if dev.connected { "disconnecting" } else { "connecting" },
                    dev.name
                ));
                if let Some(b) = &self.bt {
                    b.set_connected(&dev.id, !dev.connected);
                }
            }
            BtRow::Pair => {
                self.tasks.launch("ms-settings-connectabledevices:devicediscovery");
                self.close_panel();
            }
            BtRow::Settings => {
                self.tasks.launch("ms-settings:bluetooth");
                self.close_panel();
            }
        }
    }

    // -------------------------------------------------------------- input

    pub fn flyout_mouse_move(&mut self, x: i32, y: i32) {
        if let Some(area) = self.tray_area() {
            self.tip_hover(self.overflow_cell_at(x, y).map(|i| super::tip::On::Tray(area, i)));
        }
        if self.flyout.open == Some(Panel::Apps) {
            self.apps_hover(x, y);
        }
        if let Some(Panel::Preview(_) | Panel::Apps) = self.flyout.open {
            let h = self.thumb_at(x, y);
            self.tip_hover(if let Some((t, Spot::Tool(n))) = h { Some(super::tip::On::Tool(t, n)) } else { None });
            if h != self.flyout.prev_hover {
                self.flyout.prev_hover = h;
                self.paint_flyout();
            }
        }
        if self.flyout.open == Some(Panel::Volume) && self.flyout.drag.is_none() {
            let h = self.output_at(x, y);
            if h != self.flyout.out_hover {
                self.flyout.out_hover = h;
                self.paint_flyout();
            }
        }
        if !self.flyout.tracking {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd(self.flyout.hwnd),
                dwHoverTime: 0,
            };
            self.flyout.tracking = unsafe { TrackMouseEvent(&mut tme) }.is_ok();
        }
        if self.tray_drag.is_some() {
            self.tray_drag_move();
            return;
        }
        if let Some((key, _)) = self.flyout.drag.clone() {
            if let Some(row) = key.strip_prefix("light:").and_then(|r| r.parse::<usize>().ok()) {
                let v = self.light_value_at(row, y);
                self.flyout.drag = Some((key.clone(), v));
                self.panel_light_send(row, v, false);
                return;
            }
            if let Some(i) = self.vol_rows().iter().position(|r| r.key == key) {
                let v = self.vol_track(i).1.value_at(x);
                self.flyout.drag = Some((key.clone(), v));
                if let Some(a) = &self.audio {
                    a.set(&key, v);
                }
                self.paint_flyout();
            }
        }
    }

    /// A press and release at one place, for the keyboard.
    pub fn flyout_press(&mut self, x: i32, y: i32) {
        self.panel_down(x, y);
        self.flyout_up(x, y);
    }

    /// Whether the windows' previews have no titles, and so fill their
    /// places.
    pub fn bare_previews(&self) -> bool {
        !self.flyout.thumbs.is_empty() && self.prev_geom().title == 0
    }

    pub fn flyout_down(&mut self, x: i32, y: i32) {
        self.keys_drop();
        self.panel_down(x, y);
    }

    fn panel_down(&mut self, x: i32, y: i32) {
        self.tip_hide();
        self.log.info(format!("panel press at {x},{y} in {:?}", self.flyout.open));
        match self.flyout.open {
            Some(Panel::Volume) => {
                if let Some(c) = self.media_at(x, y) {
                    if let Some(m) = &self.media {
                        m.send(c);
                    }
                    return;
                }
                if let Some(t) = self.output_at(x, y) {
                    // Windows then reports the new default; the row follows.
                    self.choose_output(t);
                    return;
                }
                if self.vol_head().is_some_and(|r| pt_in(&r, x, y)) {
                    return self.vol_fold();
                }
                let Some(i) = self.vol_row_at(y) else { return };
                let key = self.vol_rows()[i].key.clone();
                if x < self.px(NAME_W) {
                    if let Some(a) = &self.audio {
                        a.toggle_mute(&key);
                    }
                    return;
                }
                let v = self.vol_track(i).1.value_at(x);
                self.flyout.drag = Some((key.clone(), v));
                unsafe { SetCapture(hwnd(self.flyout.hwnd)) };
                if let Some(a) = &self.audio {
                    a.set(&key, v);
                }
                self.paint_flyout();
            }
            Some(Panel::Overflow) | Some(Panel::TrayGroup(_)) => {
                let area = self.tray_area().unwrap_or(Area::Overflow);
                if let Some(i) = self.overflow_cell_at(x, y) {
                    if let Some(key) = tray::key(area, i) {
                        self.tray_drag = Some(TrayDrag::new(area, i, key, Self::cursor()));
                        unsafe { SetCapture(hwnd(self.flyout.hwnd)) };
                    }
                }
            }
            // A press on the battery panel opens Windows' Bluetooth page,
            // as the battery's own button does.
            Some(Panel::Battery(_)) => self.tasks.launch("ms-settings:bluetooth"),
            Some(Panel::Bluetooth) => self.flyout.pressed_row = self.bt_row_at(y),
            Some(Panel::Wifi) => self.flyout.pressed_row = self.wifi_row_at(y),
            Some(Panel::Quick) => self.flyout.pressed_row = self.quick_row_at(y),
            Some(Panel::PcBattery) => {
                self.close_panel();
                self.tasks.launch("ms-settings:batterysaver");
            }
            Some(Panel::Calendar) => self.flyout.pressed_row = self.cal_hit(x, y),
            Some(Panel::Preview(_)) => {
                self.flyout.pressed_row = self.thumb_at(x, y).map(pressed_at);
            }
            Some(Panel::Apps) => {
                self.apps_preview_wait(false);
                let cell = self.apps_cell_at(x, y).map(|(n, _)| APP_PRESSED + n);
                self.flyout.pressed_row = self.thumb_at(x, y).map(pressed_at).or(cell);
            }
            Some(Panel::Light(_)) => {
                let Some(row) = self.light_col_at(x) else { return };
                let v = self.light_value_at(row, y);
                self.flyout.drag = Some((format!("light:{row}"), v));
                unsafe { SetCapture(hwnd(self.flyout.hwnd)) };
                self.panel_light_send(row, v, true);
            }
            None => {}
        }
    }

    pub fn flyout_up(&mut self, x: i32, y: i32) {
        if self.tray_drag.is_some() {
            self.tray_drag_end();
            return;
        }
        if let Some((key, v)) = self.flyout.drag.take() {
            unsafe {
                let _ = ReleaseCapture();
            }
            // The last position always goes, whatever the rate limit held.
            if let Some(row) = key.strip_prefix("light:").and_then(|r| r.parse::<usize>().ok()) {
                self.panel_light_send(row, v, true);
            }
            self.paint_flyout();
            self.flyout_check_close();
            return;
        }
        if let Some(Panel::Preview(_) | Panel::Apps) = self.flyout.open {
            let pressed = self.flyout.pressed_row.take();
            if let Some((_, i)) = self.apps_cell_at(x, y).filter(|(n, _)| pressed == Some(APP_PRESSED + n)) {
                // As on the bar. The app comes out from behind the button,
                // so the panel has done its work.
                self.close_panel();
                self.click_task(i);
                return;
            }
            if let Some((i, spot)) = self.thumb_at(x, y).filter(|at| pressed == Some(pressed_at(*at))) {
                let win = self.flyout.thumbs[i].win;
                if let Spot::Tool(n) = spot {
                    self.press_tool(i, n);
                } else if spot == Spot::Close {
                    // As its own close button would; the panel follows when
                    // the window goes.
                    unsafe {
                        let _ = PostMessageW(
                            Some(hwnd(win)),
                            WM_CLOSE,
                            windows::Win32::Foundation::WPARAM(0),
                            windows::Win32::Foundation::LPARAM(0),
                        );
                    }
                } else {
                    self.close_panel();
                    if !self.wait_for_start(super::app::AfterStart::Window(win)) {
                        self.tasks.show_window(win);
                    }
                }
            }
            return;
        }
        if self.flyout.open == Some(Panel::Calendar) {
            let pressed = self.flyout.pressed_row.take();
            if let Some(h) = self.cal_hit(x, y).filter(|h| pressed == Some(*h)) {
                match h {
                    CAL_PREV => self.flyout.cal_offset -= 1,
                    CAL_NEXT => self.flyout.cal_offset += 1,
                    _ => {
                        self.close_panel();
                        self.tasks.launch("ms-settings:dateandtime");
                        return;
                    }
                }
                self.paint_flyout();
            }
            return;
        }
        if self.flyout.open == Some(Panel::Quick) {
            let pressed = self.flyout.pressed_row.take();
            if let Some(i) = self.quick_row_at(y).filter(|i| pressed == Some(*i)) {
                self.quick_activate(i);
            }
            return;
        }
        if self.flyout.open == Some(Panel::Wifi) {
            let pressed = self.flyout.pressed_row.take();
            if let Some(i) = self.wifi_row_at(y).filter(|i| pressed == Some(*i)) {
                self.wifi_activate(i, x);
            }
            return;
        }
        if self.flyout.open == Some(Panel::Bluetooth) {
            let pressed = self.flyout.pressed_row.take();
            if let Some(i) = self.bt_row_at(y) {
                if pressed == Some(i) {
                    self.bt_activate(i);
                }
            }
        }
    }

    /// Right-click in a panel: which icon's menu to open, if any.
    /// A device under the pointer in the volume panel's switcher.
    pub fn flyout_output_at(&self, x: i32, y: i32) -> Option<OutTarget> {
        (self.flyout.open == Some(Panel::Volume)).then(|| self.output_at(x, y)).flatten()
    }

    pub fn flyout_right_up(&mut self, x: i32, y: i32) -> Option<(Area, usize)> {
        self.tip_hide();
        let area = self.tray_area()?;
        self.overflow_cell_at(x, y).map(|i| (area, i))
    }

    /// Middle-click on an app in the Apps panel, as on its button.
    pub fn flyout_middle_up(&mut self, x: i32, y: i32) {
        if let Some((_, i)) = self.apps_cell_at(x, y) {
            self.tasks.middle_click(i, self.cfg.app_middle_click);
        }
    }

    pub fn flyout_double(&mut self, x: i32, y: i32) {
        match self.flyout.open {
            Some(Panel::Overflow) | Some(Panel::TrayGroup(_)) => {
                let area = self.tray_area().unwrap_or(Area::Overflow);
                if let Some(i) = self.overflow_cell_at(x, y) {
                    tray::click(area, i, tray::Click::Double);
                }
            }
            _ => self.flyout_down(x, y),
        }
    }

    pub fn flyout_capture_lost(&mut self) {
        if self.flyout.drag.take().is_some() {
            self.paint_flyout();
        }
    }

    pub fn flyout_leave(&mut self) {
        self.flyout.tracking = false;
        if self.keys.on {
            return;
        }
        self.tip_hover(None);
        if self.flyout.prev_hover.take().is_some() && self.flyout.open.is_some() {
            self.paint_flyout();
        }
        if self.flyout.out_hover.take().is_some() && self.flyout.open.is_some() {
            self.paint_flyout();
        }
        if self.flyout.cell_hover.take().is_some() && self.flyout.open == Some(Panel::Apps) {
            self.apps_preview_wait(false);
            self.paint_flyout();
        }
        if self.flyout.drag.is_none() && self.tray_drag.is_none() {
            self.flyout_check_close();
        }
    }

    /// Close unless the cursor is on the panel or the bar. On the bar, the
    /// bar's own mouse-leave closes it once the cursor goes elsewhere.
    pub fn flyout_check_close(&mut self) {
        if self.flyout.open.is_none() || self.flyout.menu || self.keys.on || self.flyout.typing() {
            return;
        }
        let (x, y) = Self::cursor();
        if self.flyout.contains(x, y) || self.cursor_over_host() {
            self.flyout.was = None;
            return;
        }
        if self.flyout.was.is_some_and(|r| pt_in(&r, x, y)) {
            return;
        }
        self.close_panel();
    }

    pub fn flyout_wheel(&mut self, x_screen: i32, y_screen: i32, delta: i32) {
        if let Some(Panel::Light(_)) = self.flyout.open {
            if let Some(row) = self.light_col_at(x_screen - self.flyout.rect.left) {
                let cur = self.panel_light_value(row).unwrap_or(0.5);
                self.panel_light_send(row, crate::slider::wheel(cur, delta, 0.05), true);
            }
            return;
        }
        if let Some((_, i)) = self.apps_cell_at(x_screen - self.flyout.rect.left, y_screen - self.flyout.rect.top) {
            return self.app_wheel(i, delta);
        }
        if self.flyout.open == Some(Panel::Calendar) {
            // Wheel up for earlier months, down for later ones.
            self.flyout.cal_offset -= delta.signum();
            self.paint_flyout();
            return;
        }
        if self.flyout.open != Some(Panel::Volume) {
            return;
        }
        let Some(i) = self.vol_row_at(y_screen - self.flyout.rect.top) else { return };
        let key = self.vol_rows()[i].key.clone();
        if let Some(a) = &self.audio {
            a.adjust(&key, delta as f64 / 120.0 * 0.02);
        }
    }

    /// Whether bar-client point `(x, y)` is on the open panel's own button.
    pub fn over_anchor(&self, x: i32, y: i32) -> bool {
        match self.flyout.open {
            Some(_) if self.flyout.host.is_some() => false,
            Some(p) => self.item_rect(anchor(p)).map(|a| pt_in(&a, x, y)).unwrap_or(false),
            None => false,
        }
    }
}
