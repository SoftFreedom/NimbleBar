//! Layout and painting of the bar. Repainted only when something changes:
//! a state event, the clock's minute, a window or tray icon coming or going.
//!
//! Left to right: Start, Task View, Home Assistant buttons and the main-light
//! sliders, then the apps centred on the screen (as on Windows 11), then the
//! tray icons and their overflow chevron, Wi-Fi, Bluetooth, volume, the clock
//! and the Show Desktop strip at the very edge.
//!
//! The layout works along the bar and across it (`crate::edge`). At a side of
//! the screen the same parts stand one under the other, with Start at the
//! top, the clock stacked (`super::clock_stack`) and the sliders upright.

use super::app::*;
use super::icons;
use super::radios::Which;
use super::tray::{self, Area};
use crate::clock;
use crate::edge::{Edge, Rect};
use crate::ha::Power;
use crate::theme::Rgb;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::SystemInformation::GetLocalTime;

// Segoe Fluent Icons code points.
const G_LIGHT: &str = "\u{EA80}"; // Lightbulb
pub const G_UNKNOWN: &str = "\u{E9CE}"; // Unknown
pub(super) const G_BRIGHT: &str = "\u{E706}"; // Brightness
pub(super) const G_TEMP: &str = "\u{E9CA}"; // Frigid (colour temperature)
const G_WIFI: &str = "\u{E701}";
const G_BT: &str = "\u{E702}";
const G_KEYBOARD: &str = "\u{E765}";
const G_VOLUME: &str = "\u{E767}";
const G_MUTE: &str = "\u{E74F}";
const G_TASKVIEW: &str = "\u{E7C4}";
const G_HOME: &str = "\u{E80F}";

const G_WIFI_WARNING: &str = "\u{EB63}";
const G_CABLE: &str = "\u{E839}";
const G_CABLE_WARNING: &str = "\u{EB56}";
const G_MOBILE: &str = "\u{EC3B}";
const G_OFFLINE: &str = "\u{F384}";

/// The network button's icon, and whether it's drawn bright. A Wi-Fi that is
/// off, on a PC that isn't online some other way, is a dim Wi-Fi.
fn network_glyph(net: Option<crate::net::Status>, wifi: Option<bool>) -> (&'static str, bool) {
    use crate::net::Medium;
    let Some(n) = net else { return (G_WIFI, wifi == Some(true)) };
    match n.link {
        None if wifi == Some(false) => (G_WIFI, false),
        None => (G_OFFLINE, true),
        Some(Medium::Wifi) => (if n.limited() { G_WIFI_WARNING } else { G_WIFI }, true),
        Some(Medium::Mobile) if !n.limited() => (G_MOBILE, true),
        Some(_) => (if n.limited() { G_CABLE_WARNING } else { G_CABLE }, true),
    }
}

/// The arrow on what opens a panel, pointing where the panel opens.
fn arrow(edge: Edge) -> &'static str {
    match edge {
        Edge::Bottom => "\u{E70E}", // ChevronUp
        Edge::Top => "\u{E70D}",    // ChevronDown
        Edge::Left => "\u{E76C}",   // ChevronRight
        Edge::Right => "\u{E76B}",  // ChevronLeft
    }
}

/// An arrow beside something smaller, as on a tray group: the arrow's part of
/// `rc`, on the side the panel opens, and the `size` pixels square next to
/// it. `lap` is how far the two overlap. `thick` is the bar's.
fn arrow_and(edge: Edge, thick: i32, rc: RECT, size: i32, lap: i32) -> (RECT, RECT) {
    let r = edge.to_inner(thick, rc.into());
    let h = r.height() * 2 / 5;
    let (x, y) = ((r.left + r.right) / 2 - size / 2, r.top + h - lap);
    let back = |r: Rect| edge.from_inner(thick, r).into();
    (back(Rect { bottom: r.top + h, ..r }), back(Rect::new(x, y, x + size, y + size)))
}

/// A line `long` by `deep` pixels under an app's icon, `gap` from the end of
/// its button. On a bar at a side of the screen it stands beside the icon,
/// towards the screen's edge.
pub(super) fn app_line(edge: Edge, rc: RECT, long: i32, deep: i32, gap: i32) -> RECT {
    let (x, y) = ((rc.left + rc.right) / 2 - long / 2, (rc.top + rc.bottom) / 2 - long / 2);
    match edge {
        Edge::Bottom | Edge::Top => {
            RECT { left: x, top: rc.bottom - gap - deep, right: x + long, bottom: rc.bottom - gap }
        }
        Edge::Left => RECT { left: rc.left + gap, top: y, right: rc.left + gap + deep, bottom: y + long },
        Edge::Right => RECT { left: rc.right - gap - deep, top: y, right: rc.right - gap, bottom: y + long },
    }
}

/// How far an app's icon moves from the middle of its button, `by` pixels
/// away from its line.
pub(super) fn off_line(edge: Edge, by: i32) -> (i32, i32) {
    match edge {
        Edge::Bottom | Edge::Top => (0, -by),
        Edge::Left => (by, 0),
        Edge::Right => (-by, 0),
    }
}

/// `rc` smaller by `along` and `across` the bar at each side.
pub(super) fn shrink(edge: Edge, rc: RECT, along: i32, across: i32) -> RECT {
    let (x, y) = if edge.vertical() { (across, along) } else { (along, across) };
    RECT { left: rc.left + x, top: rc.top + y, right: rc.right - x, bottom: rc.bottom - y }
}

const SHOW_DESKTOP_W: i32 = 10;
/// The "more" button after the last app button there's room for.
pub(super) const MORE_W: i32 = 32;
/// The bar's media buttons (`bar_media`); the volume slider's width is a setting.
const MEDIA_BTN_W: i32 = 30;
/// The keyboard language's two lines.
const LANG_W: i32 = 36;
pub(super) const CHEVRON_W: i32 = 24;
/// A divider between app buttons, and a spacer.
pub(super) const DIVIDER_W: i32 = 16;
pub(super) const SPACER_W: i32 = 24;
/// How much of a side bar's length one of System control's glyphs takes.
const SIDE_GLYPH_LEN: i32 = 34;
/// Wi-Fi, Bluetooth and volume, a little larger than other glyphs and
/// drawn supersampled (jagged and thin at 16).
const SYS_GLYPH_DIP: i32 = 18;

/// The time the clock shows. It stands still in tests: a minute that turned
/// over halfway through one would change the clock's name under it.
fn clock_time() -> windows::Win32::Foundation::SYSTEMTIME {
    if cfg!(test) {
        return windows::Win32::Foundation::SYSTEMTIME {
            wYear: 2026,
            wMonth: 12,
            wDayOfWeek: 2,
            wDay: 29,
            wHour: 15,
            wMinute: 33,
            ..Default::default()
        };
    }
    unsafe { GetLocalTime() }
}

impl App {
    /// The clock's two lines in the user's own Windows formats (Region
    /// settings: short time, 12 or 24 hour, short date), falling back to
    /// `3:33 PM` over `12/19/26` if Windows gives nothing.
    pub(super) fn clock_lines(&self) -> (Vec<clock::Seg>, Vec<clock::Seg>) {
        use windows::core::PCWSTR;
        use windows::Win32::Globalization::*;
        let st = clock_time();
        let call = |f: &mut dyn FnMut(&mut [u16]) -> i32| {
            let mut buf = [0u16; 128];
            let n = f(&mut buf);
            (n > 1).then(|| String::from_utf16_lossy(&buf[..(n - 1) as usize]))
        };
        let fmt = call(&mut |b| unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SSHORTTIME, Some(b)) });
        let time = fmt.as_ref().and_then(|f| {
            let w: Vec<u16> = f.encode_utf16().chain(Some(0)).collect();
            call(&mut |b| unsafe {
                GetTimeFormatEx(PCWSTR::null(), TIME_NOTIMEMARKER, Some(&st), PCWSTR(w.as_ptr()), Some(b))
            })
        });
        let date = call(&mut |b| unsafe {
            GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, Some(&st), PCWSTR::null(), Some(b), PCWSTR::null())
        });
        match (time, date) {
            (Some(t), Some(d)) => {
                let marker = fmt.filter(|f| clock::is_12_hour(f)).and_then(|_| {
                    call(&mut |b| unsafe {
                        GetLocaleInfoEx(
                            PCWSTR::null(),
                            if st.wHour < 12 { LOCALE_S1159 } else { LOCALE_S2359 },
                            Some(b),
                        )
                    })
                });
                (clock::time_from_locale(&t, marker.as_deref()), clock::date_from_locale(&d))
            }
            _ => (clock::time_line(st.wHour, st.wMinute), clock::date_line(st.wYear, st.wMonth, st.wDay)),
        }
    }

    fn line_width(&self, segs: &[clock::Seg]) -> i32 {
        let Some(s) = &self.surface else { return 0 };
        segs.iter().map(|g| s.text_size(self.date_font, &g.text).0).sum()
    }

    /// The clock's width: the date, or the time with room for its AM/PM on
    /// both sides (the time is centred on its digits alone).
    fn clock_width(&self) -> i32 {
        let Some(s) = &self.surface else { return self.bpx(56) };
        let (t, d) = self.clock_lines();
        let digits = t.first().map(|g| s.text_size(self.clock_font, &g.text).0).unwrap_or(0);
        let ampm = t.get(1).map(|g| s.text_size(self.clock_small_font, &g.text).0 + self.bpx(2)).unwrap_or(0);
        (digits + ampm * 2).max(self.line_width(&d)).max(self.bpx(56))
    }

    /// How much the system glyphs' strokes are thickened, in quarter
    /// pixels per side: about a quarter DIP.
    fn glyph_grow(&self) -> usize {
        self.bpx(1).max(1) as usize
    }

    /// A tray icon's cell: Windows' 30 DIPs, wider for larger icons.
    pub fn tray_w(&self) -> i32 {
        self.bpx(TRAY_W.max(self.cfg.sliders.get(crate::config::TRAY_ICON_SIZE) as i32 + 14))
    }

    pub fn relayout(&mut self) {
        icons::trim_cache();
        let h = self.bar_h();
        let edge = self.edge();
        let width = edge.length(self.mon.into());
        let item_w = self.bpx(ITEM_W);
        // System control's single glyphs are wider than they are tall, so one
        // under the other they need less room than side by side.
        let sys_w = if edge.vertical() { self.bpx(SIDE_GLYPH_LEN) } else { item_w };
        let mut items = Vec::new();

        use crate::placement::Block;
        // Each block as pieces, along the bar: a width and what's in it
        // (a kind, and from where to where across the bar). Then the blocks
        // go into their zones (placed relative to each
        // other).
        type Piece = (i32, Vec<(Kind, i32, i32)>);
        let one = |k: Kind, w: i32| -> Piece { (w, vec![(k, 0, h)]) };
        use std::collections::HashMap;
        let mut blocks: HashMap<Block, Vec<Piece>> = HashMap::new();
        let start_pos = self.cfg.start_button;
        if start_pos != crate::config::StartButton::Hidden {
            blocks.insert(Block::Start, vec![one(Kind::Start, item_w)]);
        }
        // Home Assistant's buttons and sliders. Someone who has started
        // setting it up but has no buttons yet gets one dim Home button that
        // opens the settings window; anyone else sees nothing of it.
        let ha_ready = self.ha.is_some() && (!self.buttons.is_empty() || self.main_light.is_some());
        let ha_setup = !ha_ready && self.cfg.ha.is_some();
        let sw = self.bpx(SLIDER_W);
        let mut smart = Vec::new();
        if ha_ready {
            smart.extend((0..self.buttons.len()).map(|i| one(Kind::Ha(i), item_w)));
            if self.main_light.is_some() {
                smart.push((
                    sw,
                    vec![
                        (Kind::Slider(LightSlider::Brightness), 0, h / 2),
                        (Kind::Slider(LightSlider::Temperature), h / 2, h),
                    ],
                ));
            }
        } else if ha_setup {
            smart.push(one(Kind::HaSetup, item_w));
        }
        blocks.insert(Block::Smart, smart);
        blocks.insert(Block::TaskView, vec![one(Kind::TaskView, item_w)]);
        let live: Vec<Piece> = self
            .cfg
            .live_icons
            .iter()
            .enumerate()
            .filter(|(_, l)| l.bar)
            .map(|(n, _)| one(Kind::Live(n), item_w))
            .collect();
        blocks.insert(Block::Live, live);

        // The tray: groups behind their own arrows, the icons, the chevron.
        let tray_w = self.tray_w();
        let n_tray = tray::count(Area::Bar);
        let mut tray_block: Vec<Piece> =
            tray::arrow_groups().into_iter().map(|g| one(Kind::TrayGroup(g), tray_w)).collect();
        let dragging = self.tray_drag.as_ref().map(|d| d.active).unwrap_or(false);
        tray_block.extend((0..n_tray).map(|i| one(Kind::Tray(i), tray_w)));
        // The overflow chevron is there while there's an icon behind it, and
        // while one is dragged, to have somewhere to drop it.
        if tray::count(Area::Overflow) > 0 || dragging || self.flyout.panel() == Some(super::flyout::Panel::Overflow) {
            // On the tray's left or right (`tray_arrow`).
            let at = if self.cfg.tray_arrow_left { 0 } else { tray_block.len() };
            tray_block.insert(at, one(Kind::TrayChevron, self.bpx(CHEVRON_W)));
        }
        blocks.insert(Block::Tray, tray_block);

        // Batteries, the keyboard, language, camera, quick settings, Wi-Fi,
        // Bluetooth, the output devices, media buttons, the volume slider
        // right beside the speaker, the speaker, the laptop's battery.
        // Each piece of System control, then put in the order set
        // (`system_order`).
        use crate::placement::SysItem as S;
        let mut pieces: HashMap<S, Vec<Piece>> = HashMap::new();
        let low = crate::battery::low(&self.batteries, self.cfg.battery_threshold);
        pieces.insert(S::Batteries, (0..low.len()).map(|i| one(Kind::Battery(i), item_w)).collect());
        if self.cfg.keyboard_button {
            pieces.insert(S::Keyboard, vec![one(Kind::Keyboard, sys_w)]);
        }
        if self.lang.is_some() {
            pieces.insert(S::Language, vec![one(Kind::Lang, self.bpx(LANG_W))]);
        }
        if self.cfg.camera_indicator && self.camera_in_use {
            pieces.insert(S::Camera, vec![one(Kind::Camera, sys_w)]);
        }
        if self.cfg.mic_indicator && self.mic_in_use {
            pieces.insert(S::Mic, vec![one(Kind::Mic, sys_w)]);
        }
        if self.cfg.airplane_button
            && (self.radios.get(Which::Wifi).is_some() || self.radios.get(Which::Bluetooth).is_some())
        {
            pieces.insert(S::Airplane, vec![one(Kind::Airplane, sys_w)]);
        }
        if self.cfg.night_light_button {
            pieces.insert(S::NightLight, vec![one(Kind::NightLight, sys_w)]);
        }
        if self.cfg.focus_button {
            pieces.insert(S::Focus, vec![one(Kind::Focus, sys_w)]);
        }
        if self.cfg.quick_settings {
            pieces.insert(S::Quick, vec![one(Kind::QuickSettings, sys_w)]);
        }
        if self.net.is_some() || self.radios.get(Which::Wifi).is_some() {
            pieces.insert(S::Wifi, vec![one(Kind::Wifi, sys_w)]);
        }
        if self.radios.get(Which::Bluetooth).is_some() || !self.bt_devices.is_empty() {
            pieces.insert(S::Bluetooth, vec![one(Kind::Bluetooth, sys_w)]);
        }
        if self.cfg.bar_outputs {
            pieces.insert(S::Outputs, (0..self.switcher().len()).map(|n| one(Kind::Output(n), sys_w)).collect());
        }
        // Media controls are a part of their own.
        let media = if self.cfg.bar_media && self.now_playing.is_some() {
            (0..3u8).map(|n| one(Kind::Media(n), self.bpx(MEDIA_BTN_W))).collect()
        } else {
            Vec::new()
        };
        blocks.insert(Block::Media, media);
        if self.cfg.bar_volume && self.mixer.master().is_some() {
            pieces.insert(
                S::VolumeSlider,
                vec![one(Kind::VolBar, self.bpx(self.cfg.sliders.get(crate::config::VOL_BAR_WIDTH) as i32))],
            );
        }
        pieces.insert(S::Volume, vec![one(Kind::Volume, sys_w)]);
        if self.cfg.pc_battery && self.pc_power.is_some() {
            pieces.insert(S::PcBattery, vec![one(Kind::PcBattery, sys_w)]);
        }
        let mut sys: Vec<Piece> = crate::placement::sys_order(&self.cfg.system_order)
            .into_iter()
            .flat_map(|i| pieces.remove(&i).unwrap_or_default())
            .collect();
        // Now and then, so it has no place of its own to set.
        if super::update::announced() {
            sys.insert(0, one(Kind::Update, sys_w));
        }
        blocks.insert(Block::System, sys);
        self.stack_clock();
        let clock = self.clock_stack.as_ref().map(|c| c.height()).unwrap_or_else(|| self.clock_width());
        blocks.insert(Block::Clock, vec![one(Kind::Clock, clock + self.bpx(16))]);
        if self.cfg.notifications_button {
            blocks.insert(Block::Notifications, vec![one(Kind::Notifications, sys_w)]);
        }

        let zones = crate::placement::arrange(&self.cfg.places, start_pos.first(edge));
        let width_of = |b: &Block, blocks: &HashMap<Block, Vec<Piece>>| {
            blocks.get(b).map(|v| v.iter().map(|p| p.0).sum::<i32>()).unwrap_or(0)
        };

        // The apps fill what's left: as many buttons as fit, the rest behind
        // the "more" button.
        let sd = self.bpx(SHOW_DESKTOP_W);
        let pad = self.bpx(PAD);
        let fixed: i32 = zones.iter().flatten().filter(|b| **b != Block::Apps).map(|b| width_of(b, &blocks)).sum();
        let room = width - sd - fixed - pad * 2 - self.bpx(PAD / 2);
        // The row: app buttons with the spacers and dividers among them.
        // The buttons narrow, then their icons shrink, before any is left out.
        let size = self.app_size(self.cfg.sliders.get(crate::config::APP_ICON_SIZE) as i32, |d| self.bpx(d));
        let mut row = self.tasks.row();
        if self.shot_pins_only {
            row.retain(|it| !matches!(it, super::tasks::RowItem::App(i) if self.tasks.pin_line(*i).is_none()));
        }
        if self.shot_full {
            let apps = row.iter().filter(|it| matches!(it, super::tasks::RowItem::App(_))).count() as i32;
            let least = apps * (size.icon.min(size.least_icon) + size.least_air);
            if least > 0 {
                let once = row.clone();
                (0..room / least + 1).for_each(|_| row.extend(once.iter().cloned()));
            }
        }
        let seps_w: i32 = row
            .iter()
            .map(|it| match it {
                super::tasks::RowItem::App(_) => 0,
                super::tasks::RowItem::Sep(_, divider) => self.bpx(if *divider { DIVIDER_W } else { SPACER_W }),
            })
            .sum();
        let n_apps = row.iter().filter(|it| matches!(it, super::tasks::RowItem::App(_))).count();
        let (app_w, row_icon) = crate::placement::app_fit(size, n_apps, room - seps_w);
        self.row_icon = row_icon;
        use crate::overflow::{self, Cell};
        let mut seps = Vec::new();
        let (kinds, cells): (Vec<Kind>, Vec<Cell>) = row
            .into_iter()
            .map(|it| match it {
                super::tasks::RowItem::App(i) => (Kind::Task(i), Cell { len: app_w, app: true }),
                super::tasks::RowItem::Sep(key, divider) => {
                    seps.push((key, divider));
                    (
                        Kind::Sep(seps.len() - 1),
                        Cell { len: self.bpx(if divider { DIVIDER_W } else { SPACER_W }), app: false },
                    )
                }
            })
            .unzip();
        self.seps = seps;
        let place = |want: &dyn Fn(usize) -> bool| kinds.iter().position(|k| matches!(k, Kind::Task(i) if want(*i)));
        let focused = place(&|i| self.tasks.button(i).active);
        let last = self.pulled.as_ref().and_then(|key| place(&|i| self.tasks.slot_key(i).as_ref() == Some(key)));
        let more_w = item_w.min(self.bpx(MORE_W));
        let split = overflow::split(&cells, room, more_w, focused, last);
        let mut apps: Vec<Piece> = split.shown.iter().map(|&i| one(kinds[i], cells[i].len)).collect();
        if !split.hidden.is_empty() {
            apps.push(one(Kind::More, more_w));
        }
        self.pulled = split.pulled.and_then(|i| match kinds[i] {
            Kind::Task(t) => self.tasks.slot_key(t),
            _ => None,
        });
        self.row = kinds;
        self.split = split;
        blocks.insert(Block::Apps, apps);

        let put = |x: i32, b: &Block, items: &mut Vec<Item>| -> i32 {
            let mut x = x;
            for (w, kinds) in blocks.get(b).cloned().unwrap_or_default() {
                for (k, a, b) in kinds {
                    items.push(Item { kind: k, rect: edge.rect(x, w, a, b).into() });
                }
                x += w;
            }
            x
        };
        // Left edge, left to right.
        let mut x = self.bpx(PAD / 2);
        for b in &zones[0] {
            x = put(x, b, &mut items);
        }
        let left_end = if zones[0].is_empty() { 0 } else { x };
        // Right edge: Show Desktop last, the zone right before it.
        let right_w: i32 = zones[2].iter().map(|b| width_of(b, &blocks)).sum();
        let right_start = width - sd - right_w;
        let mut rx = right_start;
        for b in &zones[2] {
            rx = put(rx, b, &mut items);
        }
        items.push(Item { kind: Kind::ShowDesktop, rect: edge.rect(width - sd, sd, 0, h).into() });
        // The middle, centred on Task View and the apps (or on all of it
        // when they're elsewhere), pushed aside only to keep clear of the
        // edges' zones.
        let mid = &zones[1];
        let core_from = mid.iter().position(|b| *b == Block::TaskView || *b == Block::Apps);
        let core_to = mid.iter().rposition(|b| *b == Block::TaskView || *b == Block::Apps);
        let (before, core): (i32, i32) = match (core_from, core_to) {
            (Some(a), Some(z)) => (
                mid[..a].iter().map(|b| width_of(b, &blocks)).sum(),
                mid[a..=z].iter().map(|b| width_of(b, &blocks)).sum(),
            ),
            _ => (0, mid.iter().map(|b| width_of(b, &blocks)).sum()),
        };
        let total: i32 = mid.iter().map(|b| width_of(b, &blocks)).sum();
        let left_limit = left_end + pad;
        let right_limit = right_start - pad;
        let mut mx = width / 2 - core / 2 - before;
        if mx + total > right_limit {
            mx = right_limit - total;
        }
        mx = mx.max(left_limit);
        for b in mid {
            mx = put(mx, b, &mut items);
        }

        // The tray's bookkeeping, from where its pieces landed.
        let tray_rects: Vec<RECT> = items.iter().filter(|i| matches!(i.kind, Kind::Tray(_))).map(|i| i.rect).collect();
        let chevron = items.iter().find(|i| i.kind == Kind::TrayChevron).map(|i| i.rect).unwrap_or_default();
        let mut group_rects = Vec::new();
        for it in &items {
            if let Kind::TrayGroup(g) = it.kind {
                if group_rects.len() <= g {
                    group_rects.resize(g + 1, RECT::default());
                }
                group_rects[g] = it.rect;
            }
        }
        // While dragging, an empty tray still needs somewhere to drop onto.
        let span = |r: &RECT| edge.span((*r).into());
        let (from, to) = match (tray_rects.first(), tray_rects.last()) {
            (Some(a), Some(z)) => (span(a).0, span(z).1),
            _ => {
                let (from, to) = span(&chevron);
                let end = if to <= from {
                    right_start
                } else if self.cfg.tray_arrow_left {
                    to + tray_w
                } else {
                    from
                };
                (end - tray_w, end)
            }
        };
        self.tray_zone = edge.rect(from, to - from, 0, h).into();

        // Screen rects for Shell_NotifyIconGetRect.
        let br = self.bar_rect();
        let to_screen = |r: RECT| RECT {
            left: r.left + br.left,
            top: r.top + br.top,
            right: r.right + br.left,
            bottom: r.bottom + br.top,
        };
        let mut rects = vec![RECT::default(); n_tray];
        for it in &items {
            if let Kind::Tray(i) = it.kind {
                rects[i] = to_screen(it.rect);
            }
        }
        if !self.offscreen {
            // With no arrow, an icon that isn't on the bar is where the tray is.
            let away = if chevron.right > chevron.left { chevron } else { self.tray_zone };
            tray::set_bar_rects(rects, to_screen(away), group_rects.into_iter().map(to_screen).collect());
        }
        self.items = items;
        self.repaint();
        self.tip_refresh();
    }

    /// `WM_PAINT`: copy the last frame.
    pub fn paint_bar(&self, dc: windows::Win32::Graphics::Gdi::HDC) {
        if let Some(s) = &self.surface {
            s.blit_to(dc);
        }
    }

    /// Draw a fresh frame and return its pixels, for `--shot`. Works while the
    /// bar is hidden: the frame is drawn either way.
    pub fn bar_pixels(&mut self) -> Option<(i32, i32, Vec<u32>)> {
        self.draw();
        self.surface.as_ref().map(|s| (s.w, s.h, s.pixels()))
    }

    /// The bar as it would be on another size of monitor or at another edge,
    /// for `--shot`: laid out and drawn that way off the screen, then put
    /// back.
    pub fn bar_pixels_as(&mut self, shape: super::shot::BarShape) -> Option<(i32, i32, Vec<u32>)> {
        self.in_shape(shape, |a| a.bar_pixels())
    }

    /// The "more" panel of the bar in that shape. None if every app fits.
    pub fn more_pixels_as(&mut self, shape: super::shot::BarShape) -> Option<(i32, i32, Vec<u32>)> {
        self.in_shape(shape, |a| a.more_pixels())
    }

    fn in_shape<T>(&mut self, shape: super::shot::BarShape, f: impl FnOnce(&mut App) -> T) -> T {
        let (mon, edge, pulled) = (self.mon, self.cfg.bar_edge, self.pulled.clone());
        let hover = self.hover.take();
        let own = self.surface.take();
        self.cfg.bar_edge = shape.edge.unwrap_or(edge);
        match shape.length {
            Some(n) if self.cfg.bar_edge.vertical() => self.mon.bottom = self.mon.top + n,
            Some(n) => self.mon.right = self.mon.left + n,
            None => {}
        }
        let bar = self.bar_rect();
        self.surface = super::surface::Surface::new(bar.right - bar.left, bar.bottom - bar.top);
        self.shot_pins_only = shape.pins_only;
        self.shot_full = shape.full;
        self.offscreen = true;
        self.relayout();
        let px = f(self);
        self.offscreen = false;
        self.shot_pins_only = false;
        self.shot_full = false;
        self.mon = mon;
        self.cfg.bar_edge = edge;
        self.pulled = pulled;
        self.hover = hover;
        self.surface = own;
        self.relayout();
        px
    }

    /// Draw the bar if it's on screen. Hidden, it's only marked out of date
    /// and drawn as it comes up: other apps' tray icons and windows change
    /// all day behind it.
    pub fn repaint(&mut self) {
        if self.offscreen {
            return;
        }
        if crate::autohide::visibility(self.state).0 {
            self.draw();
        } else {
            self.stale = true;
        }
        if !self.anim_frame {
            self.sec_refresh();
        }
    }

    pub(super) fn draw(&mut self) {
        self.stale = false;
        self.stack_clock();
        let Some(mut s) = self.surface.take() else { return };
        let th = self.look;
        s.fill(RECT { left: 0, top: 0, right: s.w, bottom: s.h }, self.fill);
        let glyph =
            |s: &super::surface::Surface, rect: RECT, g: &str, c: Rgb| s.text_centered(self.glyph_font, rect, g, c);
        let icon_px = self.bpx(ICON);
        let edge = self.edge();
        let drag = self.tray_drag.as_ref().filter(|d| d.active);

        let highlight = crate::theme::blend(self.fill, th.fg, 0.10);
        // Wi-Fi, Bluetooth and volume have their own brightness.
        let sys = th.level(self.cfg.sliders.get(crate::config::SYSTEM_ICON_BRIGHTNESS));
        let (sys_fg, sys_dim) =
            (crate::theme::blend(self.fill, th.fg, sys), crate::theme::blend(self.fill, th.fg_dim, sys));
        for it in self.items.clone() {
            let rc = it.rect;
            let cx = (rc.left + rc.right) / 2;
            let cy = (rc.top + rc.bottom) / 2;
            if self.hover == Some(it.kind) {
                let inset = self.bpx(3);
                s.fill(shrink(edge, rc, inset / 2, inset), highlight);
            }
            match it.kind {
                Kind::Start => {
                    // Four squares, drawn: no logo glyph or bitmap.
                    let q = self.bpx(7);
                    let gap = self.bpx(2);
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        s.rect(cx - q - gap / 2 + dx * (q + gap), cy - q - gap / 2 + dy * (q + gap), q, q, th.fg);
                    }
                }
                Kind::TaskView => glyph(&s, rc, G_TASKVIEW, th.fg_dim),
                Kind::Battery(i) => {
                    let low = crate::battery::low(&self.batteries, self.cfg.battery_threshold);
                    if let Some(b) = low.get(i) {
                        let mut icon = crate::mdi::glyph(b.kind.mdi()).unwrap_or_default();
                        if b.charging {
                            icon.push_str(&crate::mdi::glyph(crate::battery::CHARGING_MDI).unwrap_or_default());
                        }
                        let text = format!("{}%", b.level);
                        // Icon and percent as one block, centred, with the
                        // fonts' empty space above and below the glyph cut.
                        let (iw, ih) = s.text_size(self.mdi_small_font, &icon);
                        let (tw, tth) = s.text_size(self.small_text_font, &text);
                        let trim = ih / 5;
                        let total = ih - trim + tth;
                        let top = cy - total / 2 - trim / 2;
                        s.text(self.mdi_small_font, cx - iw / 2, top, &icon, th.fg_dim);
                        // Below 20 %, the number takes a little red.
                        // An old level (an AirPods case last seen open a
                        // while ago) is greyed.
                        let base = if b.stale { th.fg_dim } else { th.fg };
                        let c = if b.level < 20 { crate::theme::blend(base, th.bad, 0.45) } else { base };
                        s.text(self.small_text_font, cx - tw / 2, top + ih - trim, &text, c);
                    }
                }
                Kind::HaSetup => glyph(&s, rc, G_HOME, th.fg_dim),
                Kind::Ha(i) => {
                    let b = &self.buttons[i];
                    let p = if b.cfg.scene {
                        if self.flash == Some(i) {
                            Power::On
                        } else {
                            Power::Off
                        }
                    } else {
                        self.ha_power(&b.cfg.entity)
                    };
                    let ic = match p {
                        Power::On => b.icon_on,
                        Power::Off => b.icon_off,
                        Power::Unknown => {
                            if !b.icon_unknown.is_invalid() {
                                b.icon_unknown
                            } else {
                                b.icon_off
                            }
                        }
                    };
                    // The button's picture, or its Material Design Icon if it
                    // names one the font has, then its .ico, then a Fluent
                    // bulb. A picture has no lit and unlit colour, so it's
                    // darkened while the light is off; a scene has no off.
                    let lit = p == Power::On || b.cfg.scene;
                    let pictured = b.cfg.picture.as_deref().is_some_and(|f| {
                        icons::draw_picture(
                            &s,
                            f,
                            if lit { 0 } else { 55 },
                            cx - icon_px / 2,
                            cy - icon_px / 2,
                            icon_px,
                        )
                    });
                    let mdi = b.cfg.mdi.as_deref().and_then(crate::mdi::glyph);
                    let c = if p == Power::On { th.fg } else { th.fg_dim };
                    if pictured {
                        // Drawn above.
                    } else if let Some(g) = &mdi {
                        s.text_centered(self.bar_mdi_font, rc, g, c);
                    } else if !ic.is_invalid() {
                        icons::draw(&s, ic, cx - icon_px / 2, cy - icon_px / 2, icon_px);
                    } else {
                        glyph(&s, rc, if p == Power::Unknown { G_UNKNOWN } else { G_LIGHT }, c);
                    }
                }
                Kind::Slider(which) => {
                    let label = if edge.vertical() {
                        RECT { top: rc.bottom - self.bpx(20), ..rc }
                    } else {
                        RECT { right: rc.left + self.bpx(20), ..rc }
                    };
                    s.text_centered(
                        self.bar_small_glyph_font,
                        label,
                        if which == LightSlider::Brightness { G_BRIGHT } else { G_TEMP },
                        th.fg_dim,
                    );
                    let t = self.slider_track(rc);
                    let (x, len) = (t.line.x, t.line.width);
                    let line = self.bpx(2).max(2);
                    let warmth = which == LightSlider::Temperature;
                    let mark = |from: i32, len: i32, wide: i32, c: Rgb| s.fill(along(edge, rc, from, len, wide), c);
                    if warmth {
                        // The track shows the colours it sets.
                        let wide = self.bpx(3).max(3);
                        if !th.dark {
                            // White would be lost on a light bar.
                            let r = along(edge, rc, x, len, wide);
                            s.fill(
                                RECT { left: r.left - 1, top: r.top - 1, right: r.right + 1, bottom: r.bottom + 1 },
                                th.fg_dim,
                            );
                        }
                        for n in 0..len {
                            mark(x + n, 1, wide, crate::slider::temperature_color(t.at(n)));
                        }
                    } else {
                        mark(x, len, line, th.fg_dim);
                    }
                    if let Some(v) = self.light_value(which) {
                        let k = self.bpx(8);
                        let at = t.knob(v) - k / 2;
                        if warmth {
                            let r = along(edge, rc, at, k, k);
                            s.fill(
                                RECT { left: r.left - 1, top: r.top - 1, right: r.right + 1, bottom: r.bottom + 1 },
                                if th.dark { self.fill } else { th.fg_dim },
                            );
                            s.fill(r, crate::slider::temperature_color(v));
                        } else {
                            let (from, len) = t.filled(v);
                            mark(from, len, line, th.fg);
                            mark(at, k, k, th.fg);
                        }
                    }
                }
                Kind::Task(i) => self.draw_app(&mut s, i, rc, self.row_icon, edge),
                Kind::Tray(i) => {
                    let tp = self.bpx(self.cfg.sliders.get(crate::config::TRAY_ICON_SIZE) as i32);
                    if drag.map(|d| d.from == Area::Bar && d.index == i).unwrap_or(false) {
                        s.fill(rc, th.border);
                    }
                    if let Some(ic) = tray::icon(Area::Bar, i) {
                        let (custom, dim) = tray::look(Area::Bar, i);
                        let dim = crate::tray_layout::effective_dim(dim, self.cfg.sliders.get(crate::config::TRAY_DIM));
                        self.draw_tray_icon(&mut s, ic, custom.as_deref(), dim, cx - tp / 2, cy - tp / 2, tp);
                    }
                }
                Kind::TrayGroup(g) => {
                    // The group's first icon, small, under a small arrow.
                    let ip = self.bpx(self.cfg.sliders.get(crate::config::TRAY_ICON_SIZE) as i32) * 3 / 4;
                    let (at, ic_at) = arrow_and(edge, self.bar_h(), rc, ip, self.bpx(2));
                    s.text_centered(self.bar_small_glyph_font, at, arrow(edge), th.fg_dim);
                    if let Some(ic) = tray::icon(Area::Group(g), 0) {
                        let (custom, dim) = tray::look(Area::Group(g), 0);
                        let dim = crate::tray_layout::effective_dim(dim, self.cfg.sliders.get(crate::config::TRAY_DIM));
                        self.draw_tray_icon(&mut s, ic, custom.as_deref(), dim, ic_at.left, ic_at.top, ip);
                    }
                }
                Kind::TrayChevron => {
                    let small = RECT { left: rc.left, top: rc.top, right: rc.right, bottom: rc.bottom };
                    s.text_centered(self.bar_small_glyph_font, small, arrow(edge), th.fg);
                }
                Kind::More => {
                    let hidden = self.apps_behind();
                    if hidden.iter().any(|&i| self.tasks.button(i).flashing) {
                        s.fill(shrink(edge, rc, self.bpx(2), self.bpx(4)), th.fg_dim);
                    }
                    draw_more(&mut s, rc, self.bpx(16), th.fg, self.glyph_grow());
                }
                Kind::Wifi => {
                    let (g, on) = network_glyph(self.net, self.radios.get(Which::Wifi));
                    icons::crisp_glyph(
                        &mut s,
                        super::surface::glyph_family(),
                        g,
                        self.bpx(SYS_GLYPH_DIP),
                        rc,
                        if on { sys_fg } else { sys_dim },
                        self.glyph_grow(),
                    );
                }
                Kind::Bluetooth => {
                    let on = self.radios.get(Which::Bluetooth).unwrap_or(self.bt_devices.iter().any(|d| d.connected));
                    // Its glyph fills the whole em, so it's drawn a little
                    // smaller to sit level with Wi-Fi's.
                    icons::crisp_glyph(
                        &mut s,
                        super::surface::glyph_family(),
                        G_BT,
                        self.bpx(SYS_GLYPH_DIP * 5 / 6),
                        rc,
                        if on { sys_fg } else { sys_dim },
                        self.glyph_grow(),
                    );
                }
                Kind::Keyboard => {
                    icons::crisp_glyph(
                        &mut s,
                        super::surface::glyph_family(),
                        G_KEYBOARD,
                        self.bpx(SYS_GLYPH_DIP),
                        rc,
                        sys_fg,
                        self.glyph_grow(),
                    );
                }
                Kind::Notifications => {
                    icons::crisp_glyph(
                        &mut s,
                        super::surface::glyph_family(),
                        "\u{E91C}",
                        self.bpx(16),
                        rc,
                        sys_fg,
                        self.glyph_grow(),
                    );
                }
                Kind::QuickSettings => {
                    icons::crisp_glyph(
                        &mut s,
                        super::surface::glyph_family(),
                        "\u{E712}",
                        self.bpx(16),
                        rc,
                        sys_fg,
                        self.glyph_grow(),
                    );
                }
                Kind::Update => {
                    s.text_centered(
                        self.bar_mdi_font,
                        rc,
                        &crate::mdi::glyph("arrow-down-circle-outline").unwrap_or_default(),
                        th.accent,
                    );
                }
                Kind::Camera => {
                    icons::crisp_glyph(
                        &mut s,
                        super::surface::glyph_family(),
                        "\u{E722}",
                        self.bpx(16),
                        rc,
                        th.fg,
                        self.glyph_grow(),
                    );
                }
                Kind::Airplane | Kind::NightLight | Kind::Focus => {
                    let name = match it.kind {
                        Kind::Airplane => "airplane",
                        Kind::NightLight => "weather-night",
                        _ => "minus-circle-outline",
                    };
                    let on = match it.kind {
                        Kind::Airplane => self.airplane(),
                        Kind::NightLight => self.quiet.night_light == Some(true),
                        _ => self.quiet.do_not_disturb == Some(true),
                    };
                    s.text_centered(
                        self.bar_mdi_font,
                        rc,
                        &crate::mdi::glyph(name).unwrap_or_default(),
                        if on { th.accent } else { sys_fg },
                    );
                }
                Kind::Mic => {
                    icons::crisp_glyph(
                        &mut s,
                        super::surface::glyph_family(),
                        "\u{E720}",
                        self.bpx(16),
                        rc,
                        th.fg,
                        self.glyph_grow(),
                    );
                }
                Kind::PcBattery => {
                    if let Some(p) = self.pc_power {
                        let g = p.glyph().to_string();
                        let c = if p.percent < 20 && !p.plugged_in {
                            crate::theme::blend(sys_fg, th.bad, 0.45)
                        } else {
                            sys_fg
                        };
                        icons::crisp_glyph(
                            &mut s,
                            super::surface::glyph_family(),
                            &g,
                            self.bpx(SYS_GLYPH_DIP),
                            rc,
                            c,
                            self.glyph_grow(),
                        );
                    }
                }
                Kind::Live(n) => {
                    // A live icon on its own: as big as an app's icon.
                    if let Some(name) = self.cfg.live_icons.get(n).map(|l| l.name.clone()) {
                        if let Some(px) = self.live_pixels(&name, icon_px) {
                            s.blend(&px, cx - icon_px / 2, cy - icon_px / 2, icon_px, icon_px);
                        }
                    }
                }
                Kind::Lang => {
                    if let Some((a, b)) = &self.lang {
                        let top = RECT { bottom: cy, ..rc };
                        let bottom = RECT { top: cy, ..rc };
                        s.text_centered(self.date_font, top, a, th.fg);
                        s.text_centered(self.date_font, bottom, b, th.fg_dim);
                    }
                }
                Kind::VolBar => {
                    let (v, muted) = self.mixer.master().map(|m| (m.volume, m.muted)).unwrap_or((0.0, false));
                    let t = self.vol_bar_track(rc);
                    let line = self.bpx(2).max(2);
                    s.fill(along(edge, rc, t.line.x, t.line.width, line), sys_dim);
                    let c = if muted { sys_dim } else { sys_fg };
                    let (from, len) = t.filled(v);
                    s.fill(along(edge, rc, from, len, line), c);
                    let k = self.bpx(8);
                    s.fill(along(edge, rc, t.knob(v) - k / 2, k, k), c);
                }
                Kind::Media(n) => {
                    if let Some(np) = &self.now_playing {
                        let g = match n {
                            0 => "\u{E892}",
                            1 if np.playing => "\u{E769}",
                            1 => "\u{E768}",
                            _ => "\u{E893}",
                        };
                        let on = match n {
                            0 => np.can_prev,
                            2 => np.can_next,
                            _ => true,
                        };
                        // Their own brightness, over the system icons'.
                        let k = th.level(self.cfg.sliders.get(crate::config::MEDIA_BRIGHTNESS));
                        let c = crate::theme::blend(self.fill, if on { sys_fg } else { sys_dim }, k);
                        icons::crisp_glyph(
                            &mut s,
                            super::surface::glyph_family(),
                            g,
                            self.bpx(14),
                            rc,
                            c,
                            self.glyph_grow(),
                        );
                    }
                }
                Kind::Output(n) => {
                    if let Some((t, kind)) = self.switcher().get(n).copied() {
                        let lit = self.out_default(t);
                        if lit {
                            let inset = self.bpx(5);
                            s.fill(
                                RECT {
                                    left: rc.left + self.bpx(3),
                                    top: rc.top + inset,
                                    right: rc.right - self.bpx(3),
                                    bottom: rc.bottom - inset,
                                },
                                crate::theme::blend(self.fill, th.fg, 0.14),
                            );
                        }
                        let g = crate::mdi::glyph(kind.mdi()).unwrap_or_default();
                        let c = if lit { sys_fg } else { sys_dim };
                        s.text_centered(self.bar_mdi_font, rc, &g, c);
                        // A paired device not connected yet: a dot under it,
                        // brighter while it's connecting.
                        if matches!(t, OutTarget::Paired(_)) {
                            let d = self.bpx(3).max(2);
                            let col = if self.out_connecting(t) { th.fg } else { sys_dim };
                            s.rect(cx - d / 2, rc.bottom - self.bpx(7), d, d, col);
                        }
                    }
                }
                Kind::Volume => {
                    let muted = self.mixer.master().map(|m| m.muted).unwrap_or(false);
                    icons::crisp_glyph(
                        &mut s,
                        super::surface::glyph_family(),
                        if muted { G_MUTE } else { G_VOLUME },
                        self.bpx(SYS_GLYPH_DIP),
                        rc,
                        sys_fg,
                        self.glyph_grow(),
                    );
                }
                Kind::Clock if self.clock_stack.is_some() => {
                    let pct = th.level(self.cfg.sliders.get(crate::config::DATE_BRIGHTNESS));
                    let date = |c: Rgb| crate::theme::blend(self.fill, c, pct);
                    let c = super::clock_stack::Colours {
                        time: th.fg,
                        marker: th.fg_dim,
                        date: date(th.fg),
                        date_dim: date(th.fg_dim),
                    };
                    if let Some(k) = &self.clock_stack {
                        k.draw(&s, rc, &c);
                    }
                }
                Kind::Clock => {
                    let (t, d) = self.clock_lines();
                    let th_ = s.text_size(self.clock_font, "0").1;
                    let dh = s.text_size(self.date_font, "0").1;
                    let gap = self.bpx(1);
                    let top = cy - (th_ + gap + dh) / 2;
                    // The time's digits are centred on their own; AM/PM sits
                    // after them at half size, on the same baseline.
                    if let Some(g) = t.first() {
                        let w = s.text_size(self.clock_font, &g.text).0;
                        let x = cx - w / 2;
                        let end = x + s.text(self.clock_font, x, top, &g.text, th.fg);
                        if let Some(am) = t.get(1) {
                            let base = top + s.ascent(self.clock_font);
                            let y = base - s.ascent(self.clock_small_font);
                            s.text(self.clock_small_font, end + self.bpx(2), y, &am.text, th.fg_dim);
                        }
                    }
                    // Measured on `s`: the bar's surface is out of `self`
                    // while it paints, so `line_width` would give 0.
                    let w: i32 = d.iter().map(|g| s.text_size(self.date_font, &g.text).0).sum();
                    let mut x = cx - w / 2;
                    // The date is greyer than the time: the text colour moved
                    // towards the bar by the `date_brightness` setting.
                    let pct = th.level(self.cfg.sliders.get(crate::config::DATE_BRIGHTNESS));
                    let (fg, dim) =
                        (crate::theme::blend(self.fill, th.fg, pct), crate::theme::blend(self.fill, th.fg_dim, pct));
                    for g in &d {
                        x += s.text(self.date_font, x, top + th_ + gap, &g.text, if g.dim { dim } else { fg });
                    }
                }
                Kind::Sep(j) => {
                    // A divider: a thin line three quarters of the bar's
                    // height. A spacer is only space.
                    if self.seps.get(j).is_some_and(|s| s.1)
                        && !self.task_drag.as_ref().is_some_and(|d| d.active && d.kind() == it.kind)
                    {
                        let (from, to) = edge.span(rc.into());
                        let thin = self.bpx(1).max(1);
                        s.fill(
                            along(edge, rc, (from + to) / 2 - thin / 2, thin, self.bar_h() * 3 / 4),
                            crate::theme::blend(self.fill, th.fg_dim, 0.7),
                        );
                    }
                }
                Kind::ShowDesktop => {}
            }
        }

        // Where a dragged app button will land.
        if let Some(d @ TaskDrag { active: true, drop: Some(idx), .. }) = &self.task_drag {
            let rects = self.row_rects(Some(d.kind()));
            let at = match rects.get(*idx) {
                Some(r) => edge.span((*r).into()).0,
                None => rects.last().map_or(0, |r| edge.span((*r).into()).1),
            };
            s.fill(edge.rect(at - 1, self.bpx(2).max(2), self.bpx(8), self.bar_h() - self.bpx(8)).into(), th.fg);
        }

        // Where a dragged tray icon will land on the bar.
        if let Some(TrayDrag { drop: Some((Area::Bar, idx)), from, index, .. }) = drag {
            let rects: Vec<RECT> = self
                .items
                .iter()
                .filter_map(|it| match it.kind {
                    Kind::Tray(i) if !(*from == Area::Bar && i == *index) => Some((i, it.rect)),
                    _ => None,
                })
                .map(|(_, r)| r)
                .collect();
            let mut sorted: Vec<(i32, i32)> = rects.into_iter().map(|r| edge.span(r.into())).collect();
            sorted.sort();
            let at = match sorted.get(*idx) {
                Some(r) => r.0,
                None => sorted.last().map(|r| r.1).unwrap_or(edge.span(self.tray_zone.into()).1 - self.tray_w() / 2),
            };
            s.fill(edge.rect(at - 1, self.bpx(2).max(2), self.bpx(10), self.bar_h() - self.bpx(10)).into(), th.fg);
        }

        // Developer aid: the corner dead zones, outlined in the theme's
        // warning colour (`show_dead_zones`).
        if self.cfg.show_dead_zones && self.cfg.dead_zone {
            use crate::dead_zone::{arc, radius, Corner};
            let r = self.dead_zone_px();
            let line = self.bpx(1).max(1);
            let thick = self.bar_h();
            // In inner coordinates, as the zones are.
            let mark = |x: i32, y: i32, w: i32, h: i32| {
                s.fill(edge.from_inner(thick, Rect::new(x, y, x + w, y + h)).into(), th.bad)
            };
            for (rc, corner) in self.dead_zone_outlines() {
                let rr = radius(r, rc);
                // The arc, then the top edge and the side edge it cuts off.
                for (x, y) in arc(rc, corner, r, (rr as usize * 3).max(8)) {
                    mark(x.round() as i32 - line / 2, y.round() as i32 - line / 2, line, line);
                }
                let side_x = match corner {
                    Corner::TopLeft => rc.left,
                    Corner::TopRight => rc.right - line,
                };
                let top_x = match corner {
                    Corner::TopLeft => rc.left,
                    Corner::TopRight => rc.right - rr,
                };
                mark(top_x, rc.top, rr, line);
                mark(side_x, rc.top, line, rr);
            }
        }

        self.keys_mark(&s, false);
        if !self.offscreen {
            s.present(self.bar);
        }
        self.surface = Some(s);
        super::uia::changed(self);
    }

    /// App button `i` in `rc`, on the bar or in the "more" panel: its icon
    /// and its line, where a bar at `edge` has it.
    pub(super) fn draw_app(&self, s: &mut super::surface::Surface, i: usize, rc: RECT, icon_px: i32, edge: Edge) {
        let b = self.tasks.button(i);
        let extras = self.tasks.extras(i);
        let th = self.look;
        let (cx, cy) = ((rc.left + rc.right) / 2, (rc.top + rc.bottom) / 2);
        if self.task_drag.as_ref().map(|d| d.active && d.index == i).unwrap_or(false) {
            s.fill(rc, th.border);
        }
        if b.flashing {
            s.fill(shrink(edge, rc, self.bpx(2), self.bpx(4)), th.fg_dim);
        }
        let (dx, dy) = off_line(edge, self.bpx(1));
        let (ix, iy) = (cx - icon_px / 2 + dx, cy - icon_px / 2 + dy);
        match self.app_icon(i) {
            // A live icon: drawn from Home Assistant's values.
            Some(crate::config::AppIcon::Live(n)) if self.live_pixels(&n, icon_px).is_some() => {
                if let Some(px) = self.live_pixels(&n, icon_px) {
                    s.blend(&px, ix, iy, icon_px, icon_px);
                }
            }
            Some(crate::config::AppIcon::Image(p)) => {
                icons::draw_tray(s, b.icon, Some(&p), self.app_dim(i), ix, iy, icon_px)
            }
            other => {
                if !b.icon.is_invalid() {
                    icons::draw_tray(s, b.icon, None, self.app_dim(i), ix, iy, icon_px);
                } else {
                    s.text_centered(self.glyph_font, rc, G_UNKNOWN, th.fg_dim);
                }
                // Its tray icon's picture in the corner: Discord
                // muted or deafened in a call.
                if other == Some(crate::config::AppIcon::Tray) && (extras.badge.is_invalid() || !self.cfg.app_badges) {
                    if let Some(t) = tray::icon_for_exes(&self.tasks.exes(i)) {
                        let bs = icon_px * 11 / 20;
                        icons::draw(s, t, ix + icon_px - bs + self.bpx(3), iy + icon_px - bs + self.bpx(3), bs);
                    }
                }
            }
        }
        // Playing sound: a small speaker at the icon's corner.
        if self.cfg.playing_indicator && self.app_playing(i) {
            let g = self.bpx(12);
            let r = RECT {
                left: ix + icon_px - g + self.bpx(4),
                top: iy - self.bpx(3),
                right: ix + icon_px + self.bpx(4),
                bottom: iy - self.bpx(3) + g,
            };
            s.round_rect(r, g / 2, Some(self.fill), None);
            s.text_centered(self.bar_small_glyph_font, r, "\u{E767}", th.fg);
        }
        let (run_w, foc_w, line_h, line_gap) = self.line_geometry();
        let (run_c, foc_c) = self.line_colours(&th);
        if let (false, Some(t)) = (b.running, self.launching_for(i)) {
            let half = (foc_w / 2).max(2);
            // Along the line and across it.
            let at = app_line(edge, rc, 0, line_h, line_gap);
            if edge.vertical() {
                launch_frame(
                    &|x, y, w, h, c| s.rect(y, x, h, w, c),
                    self.cfg.launch_style,
                    self.fill,
                    th.fg,
                    (cy, at.left, half, line_h),
                    t,
                    run_c,
                );
            } else {
                launch_frame(
                    &|x, y, w, h, c| s.rect(x, y, w, h, c),
                    self.cfg.launch_style,
                    self.fill,
                    th.fg,
                    (cx, at.top, half, line_h),
                    t,
                    run_c,
                );
            }
        }
        if b.running {
            let w = if b.active { foc_w } else { run_w };
            let c = if b.active { foc_c } else { run_c };
            s.fill(app_line(edge, rc, w, line_h, line_gap), c);
        }
        self.draw_extras(s, extras, edge, rc, (ix, iy, icon_px), (line_h, line_gap), self.bpx(1).max(1));
    }

    /// The badge and progress an app put on its button: the badge on the
    /// corner of its icon (`x`, `y`, size), the progress in place of its
    /// line (height, gap). `one` is a pixel at the bar's scale.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_extras(
        &self,
        s: &super::surface::Surface,
        e: super::tasks::Extras,
        edge: Edge,
        rc: RECT,
        (ix, iy, icon): (i32, i32, i32),
        (line_h, gap): (i32, i32),
        one: i32,
    ) {
        use crate::progress::State;
        if !self.cfg.app_badges {
            return;
        }
        let th = self.look;
        if e.progress.state != State::None {
            let (from, to) = edge.span(rc.into());
            let long = (to - from).min(icon * 3 / 2) - one * 4;
            let line = app_line(edge, rc, long, line_h.max(one * 3), gap);
            s.fill(line, crate::theme::blend(self.fill, th.fg_dim, 0.45));
            let (at, len) = crate::progress::lit(e.progress, long);
            let c = match e.progress.state {
                State::Error => th.bad,
                State::Paused => th.warn,
                _ => th.ok,
            };
            // Upwards on a side bar, as its sliders go.
            s.fill(
                if edge.vertical() {
                    RECT { top: line.bottom - at - len, bottom: line.bottom - at, ..line }
                } else {
                    RECT { left: line.left + at, right: line.left + at + len, ..line }
                },
                c,
            );
        }
        if !e.badge.is_invalid() {
            let size = icon * 3 / 5;
            icons::draw(s, e.badge, ix + icon - size + one * 4, iy + icon - size + one * 2, size);
        }
    }

    /// The clock's two lines, for the other monitors' bars too.
    pub fn clock_text(&self) -> (Vec<clock::Seg>, Vec<clock::Seg>) {
        self.clock_lines()
    }
}

/// The part of a slider `len` long from `from` along the bar, `wide` across,
/// down the middle of `rc`.
fn along(edge: Edge, rc: RECT, from: i32, len: i32, wide: i32) -> RECT {
    let middle = if edge.vertical() { rc.left + rc.right } else { rc.top + rc.bottom } / 2;
    edge.rect(from, len, middle - wide / 2, middle - wide / 2 + wide).into()
}

/// The "more" button: three dots.
pub(super) fn draw_more(s: &mut super::surface::Surface, rc: RECT, size: i32, c: Rgb, grow: usize) {
    icons::crisp_glyph(s, super::surface::glyph_family(), "\u{E712}", size, rc, c, grow);
}

/// A starting app's line (`launch_style`):
/// `at` is (centre x, y, half its width, height), `t` seconds in, on a bar
/// of colour `fill`; drawn over and over until the window appears. `put`
/// fills a rectangle, given its place, width and height: a line that stands
/// upright swaps the two directions. The settings window draws its examples
/// with it too.
pub(super) fn launch_frame(
    put: &dyn Fn(i32, i32, i32, i32, Rgb),
    style: crate::config::LaunchStyle,
    fill: crate::theme::Rgb,
    fg: crate::theme::Rgb,
    at: (i32, i32, i32, i32),
    t: f64,
    c: crate::theme::Rgb,
) {
    use crate::config::LaunchStyle;
    use crate::theme::blend;
    let (cx, y, half, hgt) = at;
    let tau = std::f64::consts::TAU;
    match style {
        LaunchStyle::None => {}
        // Ticks grow inward from both ends, mirrored, while small bits
        // break off and race ahead of them to the centre.
        LaunchStyle::Inward => {
            let cycle = 1.1;
            let p = (t % cycle) / cycle;
            let grow = (p * std::f64::consts::PI / 2.0).sin();
            let len = ((half as f64) * grow).round() as i32;
            put(cx - half, y, len.max(1), hgt, c);
            put(cx + half - len.max(1), y, len.max(1), hgt, c);
            for k in 0..2 {
                let q = ((t * 1.9 + k as f64 * 0.5) % 1.0).clamp(0.0, 1.0);
                let from = len as f64;
                let at = from + (half as f64 - from) * q * q;
                let fade = blend(fill, fg, (1.0 - q) * 0.9);
                let d = hgt.max(2);
                put(cx - half + at as i32, y, d, hgt, fade);
                put(cx + half - at as i32 - d, y, d, hgt, fade);
            }
        }
        // The line grows out from the middle, then starts again.
        LaunchStyle::Grow => {
            let p = (t % 0.9) / 0.9;
            let len = ((half as f64) * (p * std::f64::consts::PI / 2.0).sin()).round() as i32;
            put(cx - len.max(1), y, len.max(1) * 2, hgt, blend(fill, c, 1.0 - p * 0.5));
        }
        // A short dash runs from end to end and back.
        LaunchStyle::Sweep => {
            let dash = (half * 2 / 3).max(hgt);
            let p = 0.5 - 0.5 * (t * tau / 1.2).cos();
            let x = cx - half + ((2 * half - dash) as f64 * p).round() as i32;
            put(cx - half, y, half * 2, hgt, blend(fill, c, 0.25));
            put(x, y, dash, hgt, c);
        }
        // The whole line breathes.
        LaunchStyle::Pulse => {
            let k = 0.2 + 0.8 * (0.5 - 0.5 * (t * tau / 1.0).cos());
            put(cx - half, y, half * 2, hgt, blend(fill, c, k));
        }
    }
}
