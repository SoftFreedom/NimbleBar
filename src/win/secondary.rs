//! A bar on every other monitor. Each is a slimmer copy
//! of the main bar: Start, the app buttons centred, the clock and the Show
//! Desktop strip, with the same instant auto-hide on its own 1 px trigger
//! strip, at the same edge. The tray, Home Assistant, volume and their panels
//! stay on the main bar, as Windows keeps the tray on its main taskbar. Apps
//! there is no room for are behind a "more" button here too.
//!
//! Which apps show is a setting (`monitor_apps`): every app, as on the main
//! bar (default), or only those with a window on that monitor.
//!
//! The windows are NimbleBar's own, so Explorer's secondary taskbars stay
//! hidden as before (`native::hide_all`). Everything runs on the UI thread
//! through the same `App`, so app state, icons and clicks are shared.

use super::app::{App, ICON};
use super::space;
use super::surface::{delete_font, font, Surface};
use super::util::{hwnd, pt_in};
use crate::autohide::{self, Event, Policy, State};
use crate::parts::{id, Part, Role};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const BAR_CLASS: &str = "NimbleBar.Bar2";
pub const TRIGGER_CLASS: &str = "NimbleBar.Trigger2";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SKind {
    Start,
    /// The main bar's button `i`.
    Task(usize),
    /// The app buttons there is no room for.
    More,
    Clock,
    ShowDesktop,
}

pub struct Secondary {
    hmon: isize,
    mon: RECT,
    dpi: u32,
    pub bar: HWND,
    pub trigger: HWND,
    state: State,
    /// The bar stays on screen, and whether a program fills this monitor.
    policy: Policy,
    /// Windows keeps space for it (or was asked to).
    reserved: bool,
    items: Vec<(SKind, RECT)>,
    /// The apps behind the "more" button, and the one shown out of turn (its
    /// key).
    hidden: Vec<usize>,
    pulled: Option<String>,
    /// The size of the app icons on it, smaller when it's full.
    row_icon: i32,
    surface: Option<Surface>,
    hover: Option<SKind>,
    /// What the button went down on, and for an app its key: its number
    /// changes as apps come and go.
    pressed: Option<(SKind, Option<String>)>,
    tracking: bool,
    clock_font: HFONT,
    clock_small: HFONT,
    date_font: HFONT,
    /// The clock as a bar at a side of the screen has it.
    clock_stack: Option<super::clock_stack::Stack>,
}

impl Drop for Secondary {
    fn drop(&mut self) {
        if self.reserved {
            space::unregister(self.bar);
        }
        super::uia::closed(self.bar);
        unsafe {
            let _ = DestroyWindow(self.bar);
            let _ = DestroyWindow(self.trigger);
        }
        for f in [self.clock_font, self.clock_small, self.date_font] {
            delete_font(f);
        }
    }
}

unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> windows::core::BOOL {
    let v = &mut *(lp.0 as *mut Vec<HMONITOR>);
    v.push(m);
    windows::core::BOOL(1)
}

/// Every monitor but the primary: (handle, rect, dpi).
fn other_monitors() -> Vec<(isize, RECT, u32)> {
    let mut all: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut all as *mut _ as isize));
    }
    all.into_iter()
        .filter_map(|m| unsafe {
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(m, &mut mi).ok().ok()?;
            if mi.dwFlags & MONITORINFOF_PRIMARY != 0 {
                return None;
            }
            let (mut dx, mut dy) = (96u32, 96u32);
            if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() {
                dx = 96;
            }
            Some((m.0 as isize, mi.rcMonitor, dx))
        })
        .collect()
}

fn create(class: &str) -> HWND {
    let c = super::util::wide(class);
    let t = super::util::wide("NimbleBar");
    let hinst =
        unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None) }.map(|m| m.into()).unwrap_or_default();
    let ex = WS_EX_TOOLWINDOW
        | WS_EX_TOPMOST
        | WS_EX_NOACTIVATE
        | if class == TRIGGER_CLASS { WS_EX_LAYERED } else { Default::default() };
    unsafe {
        let h = CreateWindowExW(
            ex,
            windows::core::PCWSTR(c.as_ptr()),
            windows::core::PCWSTR(t.as_ptr()),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinst),
            None,
        )
        .unwrap_or_default();
        if class == TRIGGER_CLASS {
            // Invisible, but still hit-tested: alpha 1, not 0.
            let _ = SetLayeredWindowAttributes(h, Default::default(), 1, LWA_ALPHA);
        }
        h
    }
}

impl Secondary {
    fn p(&self, dip: i32, scale: u8) -> i32 {
        ((dip as i64 * self.dpi as i64 * scale as i64 + 4800) / 9600) as i32
    }
}

impl App {
    /// (Re)make a bar for every other monitor, as the settings say. Called
    /// at start and whenever the monitors change.
    pub fn sec_build(&mut self) {
        if self.flyout.host().is_some() {
            self.close_panel();
        }
        if self.keys.other.is_some() {
            // Their bar goes now.
            self.keys_drop();
        }
        self.secondaries.clear();
        if !self.cfg.all_monitors {
            return;
        }
        for (hmon, mon, dpi) in other_monitors() {
            let bar = create(BAR_CLASS);
            let trigger = create(TRIGGER_CLASS);
            if bar.is_invalid() || trigger.is_invalid() {
                continue;
            }
            self.sec_add(hmon, mon, dpi, bar, trigger);
            let (at, strip) = (self.sec_bar_rect(self.secondaries.len() - 1), self.edge().strip(mon.into(), 1));
            unsafe {
                let _ = SetWindowPos(bar, Some(HWND_TOPMOST), at.left, at.top, at.width(), at.height(), SWP_NOACTIVATE);
                let _ = SetWindowPos(
                    trigger,
                    Some(HWND_TOPMOST),
                    strip.left,
                    strip.top,
                    strip.width(),
                    strip.height(),
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        if !self.secondaries.is_empty() {
            self.log.info(format!("a bar on {} more monitor(s)", self.secondaries.len()));
        }
        for k in 0..self.secondaries.len() {
            // Up at once if it stays on screen.
            self.sec_apply(k, Event::FullscreenLeft);
        }
        if self.cfg.stay_on_screen {
            self.space_changed();
        }
        self.sec_refresh();
    }

    fn sec_add(&mut self, hmon: isize, mon: RECT, dpi: u32, bar: HWND, trigger: HWND) {
        self.secondaries.push(Secondary {
            hmon,
            mon,
            dpi,
            bar,
            trigger,
            state: State::Hidden,
            policy: Policy { stay: self.cfg.stay_on_screen, ..Policy::default() },
            reserved: false,
            items: Vec::new(),
            hidden: Vec::new(),
            pulled: None,
            row_icon: 0,
            surface: None,
            hover: None,
            pressed: None,
            tracking: false,
            clock_font: HFONT::default(),
            clock_small: HFONT::default(),
            date_font: HFONT::default(),
            clock_stack: None,
        });
        self.sec_size(self.secondaries.len() - 1);
    }

    /// Monitor `k`'s picture and clock at the sizes the settings give.
    fn sec_size(&mut self, k: usize) {
        use crate::config::{CLOCK_SIZE, DATE_SIZE, MAIN_ICON_SIZE};
        let (sl, h, at) = (self.cfg.sliders, self.sec_h(k), self.sec_bar_rect(k));
        let s = &mut self.secondaries[k];
        let p = |d: i32| s.p(d, sl.get(MAIN_ICON_SIZE));
        let (time, date) = crate::clock::fit_sizes(p(sl.get(CLOCK_SIZE) as i32), p(sl.get(DATE_SIZE) as i32), p(1), h);
        for (f, size) in [(&mut s.clock_font, time), (&mut s.clock_small, time / 2), (&mut s.date_font, date)] {
            delete_font(std::mem::replace(f, font(size, 400, "Segoe UI")));
        }
        if s.surface.as_ref().map(|x| (x.w, x.h)) != Some((at.width(), at.height())) {
            s.surface = Surface::new(at.width(), at.height());
        }
    }

    /// The bar's or the clock's size was changed: these bars follow, in
    /// their own windows.
    pub fn sec_resize(&mut self) {
        for k in 0..self.secondaries.len() {
            self.sec_size(k);
            let at = self.sec_bar_rect(k);
            unsafe {
                let _ = SetWindowPos(
                    self.secondaries[k].bar,
                    None,
                    at.left,
                    at.top,
                    at.width(),
                    at.height(),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
        self.sec_refresh();
    }

    /// A bar for a made-up monitor, with no window: where it is, and drawn.
    #[cfg(test)]
    pub fn sec_picture(&mut self, hmon: isize, mon: RECT, dpi: u32) -> (crate::edge::Rect, (i32, i32, Vec<u32>)) {
        self.sec_add(hmon, mon, dpi, HWND::default(), HWND::default());
        let k = self.secondaries.len() - 1;
        (self.sec_bar_rect(k), self.sec_pixels(hmon))
    }

    /// That bar as it is drawn now.
    #[cfg(test)]
    pub fn sec_pixels(&mut self, hmon: isize) -> (i32, i32, Vec<u32>) {
        let k = self.secondaries.iter().position(|s| s.hmon == hmon).unwrap();
        self.sec_layout(k);
        self.sec_paint(k);
        let s = self.secondaries[k].surface.as_ref().unwrap();
        (s.w, s.h, s.pixels())
    }

    /// Where bar `k` is, and the size of its picture.
    #[cfg(test)]
    pub fn sec_now(&self, k: usize) -> (crate::edge::Rect, i32, i32) {
        let s = self.secondaries[k].surface.as_ref().unwrap();
        (self.sec_bar_rect(k), s.w, s.h)
    }

    fn sec_apply(&mut self, k: usize, ev: Event) {
        let s = &self.secondaries[k];
        let st = autohide::next(s.state, ev, s.policy);
        self.sec_set_state(k, st);
    }

    /// How deep monitor `k`'s bar is.
    fn sec_h(&self, k: usize) -> i32 {
        let sl = &self.cfg.sliders;
        self.secondaries[k].p(super::app::BAR_H, sl.get(crate::config::MAIN_ICON_SIZE))
            * sl.get(crate::config::BAR_HEIGHT) as i32
            / 100
    }

    /// Monitor `k`'s bar on the screen.
    fn sec_bar_rect(&self, k: usize) -> crate::edge::Rect {
        self.edge().strip(self.secondaries[k].mon.into(), self.sec_h(k))
    }

    // ------------------------------------ the panel behind its "more" button

    fn sec_of(&self, hmon: isize) -> Option<&Secondary> {
        self.secondaries.iter().find(|s| s.hmon == hmon)
    }

    pub fn sec_dpi(&self, hmon: isize) -> Option<u32> {
        self.sec_of(hmon).map(|s| s.dpi)
    }

    pub fn sec_mon(&self, hmon: isize) -> Option<RECT> {
        self.sec_of(hmon).map(|s| s.mon)
    }

    /// The size of the app icons on that monitor's bar when they all fit, and
    /// in the panel behind its "more" button.
    pub fn sec_icon_px(&self, hmon: isize) -> Option<i32> {
        self.sec_of(hmon).map(|s| s.p(ICON, self.cfg.sliders.get(crate::config::MAIN_ICON_SIZE)))
    }

    pub fn sec_apps_behind(&self, hmon: isize) -> Vec<usize> {
        self.sec_of(hmon).map(|s| s.hidden.clone()).unwrap_or_default()
    }

    /// That bar's "more" button, or the middle of the bar once it has none.
    pub fn sec_more_anchor(&self, hmon: isize) -> Option<crate::edge::Anchor> {
        let k = self.secondaries.iter().position(|s| s.hmon == hmon)?;
        let (s, edge) = (&self.secondaries[k], self.edge());
        let button = match s.items.iter().find(|(kind, _)| *kind == SKind::More) {
            Some((_, r)) => (*r).into(),
            None => edge.rect(edge.length(s.mon.into()) / 2, 0, 0, 0),
        };
        Some(crate::edge::Anchor { edge, bar: self.sec_bar_rect(k), mon: s.mon.into(), button })
    }

    /// App button `i` on the bar of monitor `hmon`.
    pub fn sec_app_anchor(&self, hmon: isize, i: usize) -> Option<crate::edge::Anchor> {
        let k = self.secondaries.iter().position(|s| s.hmon == hmon)?;
        let s = &self.secondaries[k];
        let button = s.items.iter().find(|(kind, _)| *kind == SKind::Task(i))?.1.into();
        Some(crate::edge::Anchor { edge: self.edge(), bar: self.sec_bar_rect(k), mon: s.mon.into(), button })
    }

    pub fn sec_cursor_over(&self, hmon: isize) -> bool {
        let (x, y) = Self::cursor();
        self.secondaries.iter().position(|s| s.hmon == hmon).is_some_and(|k| pt_in(&self.sec_bar_rect(k).into(), x, y))
    }

    /// Its panel opened, or closed with the pointer on the bar or not.
    pub fn sec_hold(&mut self, hmon: isize, open: bool, over: bool) {
        let Some(k) = self.secondaries.iter().position(|s| s.hmon == hmon) else { return };
        self.sec_apply(k, if open { Event::FlyoutOpened } else { Event::FlyoutClosed { cursor_over_bar: over } });
    }

    /// Have Windows keep each of these bars' space. True once it does.
    pub fn sec_reserve(&mut self) -> bool {
        let mut ok = true;
        let edge = self.edge();
        for k in 0..self.secondaries.len() {
            let h = self.sec_h(k);
            let s = &mut self.secondaries[k];
            s.reserved = true;
            ok &= space::reserve(s.bar, &s.mon, edge, h);
        }
        ok
    }

    pub fn sec_unreserve(&mut self) {
        for s in &mut self.secondaries {
            if std::mem::take(&mut s.reserved) {
                space::unregister(s.bar);
            }
        }
    }

    pub fn sec_check_filled(&mut self) {
        for k in 0..self.secondaries.len() {
            let covered = space::filled(&self.secondaries[k].mon);
            if covered != self.secondaries[k].policy.covered {
                self.secondaries[k].policy.covered = covered;
                // `sec_covered` decides whether it can be called up over it.
                self.sec_apply(
                    k,
                    if covered { Event::FullscreenEntered { exclusive: false } } else { Event::FullscreenLeft },
                );
            }
        }
    }

    pub fn sec_set_stay(&mut self, on: bool) {
        for k in 0..self.secondaries.len() {
            self.secondaries[k].policy = Policy { stay: on, ..Policy::default() };
            self.sec_apply(k, if on { Event::FullscreenLeft } else { Event::MouseLeave { above_or_off: true } });
        }
    }

    /// Whether app button `i` has a window on that monitor.
    fn sec_on_here(&self, i: usize, hmon: isize) -> bool {
        self.tasks
            .windows_of(i)
            .iter()
            .any(|&w| unsafe { MonitorFromWindow(hwnd(w), MONITOR_DEFAULTTONEAREST) }.0 as isize == hmon)
    }

    /// The main bar's buttons this monitor shows.
    fn sec_tasks(&self, hmon: isize) -> Vec<usize> {
        let own = self.cfg.monitor_apps_own;
        (0..self.tasks.len()).filter(|&i| !own || self.sec_on_here(i, hmon)).collect()
    }

    /// Lay out and draw the other monitors' bars that are on screen; hidden
    /// ones are drawn as they come up.
    pub fn sec_refresh(&mut self) {
        for k in 0..self.secondaries.len() {
            if autohide::visibility(self.secondaries[k].state).0 {
                self.sec_layout(k);
                self.sec_paint(k);
            }
        }
    }

    /// As `App::stack_clock`, for monitor `k`'s bar.
    fn sec_stack_clock(&mut self, k: usize) {
        use crate::config::{CLOCK_SIZE, DATE_SIZE};
        let old = self.secondaries[k].clock_stack.take();
        if self.edge().vertical() {
            let sl = &self.cfg.sliders;
            let p = |d: i32| self.secondaries[k].p(d, sl.get(crate::config::MAIN_ICON_SIZE));
            let want = (p(sl.get(CLOCK_SIZE) as i32), p(sl.get(DATE_SIZE) as i32));
            let made = super::clock_stack::Stack::fit(old, self.clock_text(), want, self.sec_h(k) - p(4), p(2));
            self.secondaries[k].clock_stack = made;
        }
    }

    fn sec_layout(&mut self, k: usize) {
        self.sec_stack_clock(k);
        let scale = self.cfg.sliders.get(crate::config::MAIN_ICON_SIZE);
        let edge = self.edge();
        let s = &self.secondaries[k];
        let hmon = s.hmon;
        let (w, h) = (edge.length(s.mon.into()), self.sec_h(k));
        let item_w = s.p(super::app::ITEM_W, scale);
        let r = |x: i32, iw: i32| RECT::from(edge.rect(x, iw, 0, h));
        let mut items = Vec::new();
        let sd = s.p(10, scale);
        items.push((SKind::ShowDesktop, r(w - sd, sd)));
        let clock_w = s.clock_stack.as_ref().map_or(s.p(96, scale), |c| c.height() + s.p(16, scale));
        items.push((SKind::Clock, r(w - sd - clock_w, clock_w)));
        let tasks = self.sec_tasks(hmon);
        // Start is at the left edge, or first in the centred row.
        let pad = s.p(4, scale);
        let mut left = pad;
        let mut start_w = 0;
        match self.cfg.start_button {
            crate::config::StartButton::Hidden => {}
            b if b.first(edge) => {
                items.push((SKind::Start, r(left, item_w)));
                left += item_w + pad;
            }
            _ => start_w = item_w,
        }
        let right = w - sd - clock_w - pad;
        let room = (right - left - start_w).max(0);
        // As on the main bar: the buttons and their icons get smaller before
        // any goes behind the "more" button.
        let (app_w, row_icon) = crate::placement::app_fit(self.app_size(ICON, |d| s.p(d, scale)), tasks.len(), room);
        let more_w = item_w.min(s.p(super::paint::MORE_W, scale));
        let cells = vec![crate::overflow::Cell { len: app_w, app: true }; tasks.len()];
        let focused = tasks.iter().position(|&i| self.tasks.button(i).active && self.sec_on_here(i, hmon));
        let last =
            s.pulled.as_ref().and_then(|key| tasks.iter().position(|&i| self.tasks.slot_key(i).as_ref() == Some(key)));
        let split = crate::overflow::split(&cells, room, more_w, focused, last);
        let more = !split.hidden.is_empty();
        let total = start_w + split.shown.len() as i32 * app_w + if more { more_w } else { 0 };
        let mut x = (w / 2 - total / 2).min(right - total).max(left);
        if start_w > 0 {
            items.push((SKind::Start, r(x, item_w)));
            x += item_w;
        }
        for &n in &split.shown {
            items.push((SKind::Task(tasks[n]), r(x, app_w)));
            x += app_w;
        }
        if more {
            items.push((SKind::More, r(x, more_w)));
        }
        let pulled = split.pulled.and_then(|n| self.tasks.slot_key(tasks[n]));
        let s = &mut self.secondaries[k];
        s.items = items;
        s.hidden = split.hidden.iter().map(|&n| tasks[n]).collect();
        s.pulled = pulled;
        s.row_icon = row_icon;
    }

    fn sec_paint(&mut self, k: usize) {
        let Some(mut surf) = self.secondaries[k].surface.take() else { return };
        let th = self.look;
        let scale = self.cfg.sliders.get(crate::config::MAIN_ICON_SIZE);
        surf.fill(RECT { left: 0, top: 0, right: surf.w, bottom: surf.h }, self.fill);
        let sec = &self.secondaries[k];
        let icon_px = sec.row_icon;
        let (t, d) = self.clock_text();
        let edge = self.edge();
        for (kind, rc) in sec.items.clone() {
            let cx = (rc.left + rc.right) / 2;
            let cy = (rc.top + rc.bottom) / 2;
            if sec.hover == Some(kind) && kind != SKind::ShowDesktop {
                let inset = sec.p(3, scale);
                surf.round_rect(
                    super::paint::shrink(edge, rc, inset / 2, inset),
                    sec.p(4, scale),
                    Some(crate::theme::blend(self.fill, th.fg, 0.10)),
                    None,
                );
            }
            match kind {
                SKind::Start => {
                    let q = sec.p(7, scale);
                    let gap = sec.p(2, scale);
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        surf.rect(cx - q - gap / 2 + dx * (q + gap), cy - q - gap / 2 + dy * (q + gap), q, q, th.fg);
                    }
                }
                SKind::Task(i) => {
                    let b = self.tasks.button(i);
                    if !b.icon.is_invalid() {
                        let (dx, dy) = super::paint::off_line(edge, sec.p(1, scale));
                        super::icons::draw_tray(
                            &surf,
                            b.icon,
                            None,
                            self.app_dim(i),
                            cx - icon_px / 2 + dx,
                            cy - icon_px / 2 + dy,
                            icon_px,
                        );
                    } else {
                        // Rarely needed, so the font is made for the moment.
                        let f = font(sec.p(16, scale), 400, super::surface::glyph_family());
                        surf.text_centered(f, rc, super::paint::G_UNKNOWN, th.fg_dim);
                        delete_font(f);
                    }
                    let on_here = self.sec_on_here(i, sec.hmon);
                    let (dx, dy) = super::paint::off_line(edge, sec.p(1, scale));
                    let at = (cx - icon_px / 2 + dx, cy - icon_px / 2 + dy, icon_px);
                    if b.running {
                        use crate::config::{FOCUSED_WIDTH, LINE_GAP, LINE_HEIGHT, RUNNING_WIDTH};
                        let sl = &self.cfg.sliders;
                        let wide = b.active && on_here;
                        let lw = sec.p(sl.get(if wide { FOCUSED_WIDTH } else { RUNNING_WIDTH }) as i32, scale);
                        let (run_c, foc_c) = self.line_colours(&th);
                        let lh = sec.p(sl.get(LINE_HEIGHT) as i32, scale).max(1);
                        surf.fill(
                            super::paint::app_line(edge, rc, lw, lh, sec.p(sl.get(LINE_GAP) as i32, scale)),
                            if wide { foc_c } else { run_c },
                        );
                        self.draw_extras(
                            &surf,
                            self.tasks.extras(i),
                            edge,
                            rc,
                            at,
                            (lh, sec.p(sl.get(LINE_GAP) as i32, scale)),
                            sec.p(1, scale).max(1),
                        );
                    }
                }
                SKind::More => {
                    super::paint::draw_more(&mut surf, rc, sec.p(16, scale), th.fg, sec.p(1, scale).max(1) as usize);
                }
                SKind::Clock if sec.clock_stack.is_some() => {
                    let pct = th.level(self.cfg.sliders.get(crate::config::DATE_BRIGHTNESS));
                    let date = |c| crate::theme::blend(self.fill, c, pct);
                    let c = super::clock_stack::Colours {
                        time: th.fg,
                        marker: th.fg_dim,
                        date: date(th.fg),
                        date_dim: date(th.fg_dim),
                    };
                    if let Some(k) = &sec.clock_stack {
                        k.draw(&surf, rc, &c);
                    }
                }
                SKind::Clock => {
                    let th_ = surf.text_size(sec.clock_font, "0").1;
                    let dh = surf.text_size(sec.date_font, "0").1;
                    let gap = sec.p(1, scale);
                    let top = cy - (th_ + gap + dh) / 2;
                    if let Some(g) = t.first() {
                        let w = surf.text_size(sec.clock_font, &g.text).0;
                        let x = cx - w / 2;
                        let end = x + surf.text(sec.clock_font, x, top, &g.text, th.fg);
                        if let Some(am) = t.get(1) {
                            let y = top + surf.ascent(sec.clock_font) - surf.ascent(sec.clock_small);
                            surf.text(sec.clock_small, end + sec.p(2, scale), y, &am.text, th.fg_dim);
                        }
                    }
                    let w: i32 = d.iter().map(|g| surf.text_size(sec.date_font, &g.text).0).sum();
                    let mut x = cx - w / 2;
                    let pct = th.level(self.cfg.sliders.get(crate::config::DATE_BRIGHTNESS));
                    let (fg, dim) =
                        (crate::theme::blend(self.fill, th.fg, pct), crate::theme::blend(self.fill, th.fg_dim, pct));
                    for g in &d {
                        x += surf.text(sec.date_font, x, top + th_ + gap, &g.text, if g.dim { dim } else { fg });
                    }
                }
                SKind::ShowDesktop => {}
            }
        }
        if self.keys.on_other(sec.hmon) && !self.keys.in_panel {
            if let Some((_, _, p)) = self.keys_part() {
                super::keys::mark(&surf, p.rect, sec.p(2, scale).max(2), th.fg);
            }
        }
        if autohide::visibility(sec.state).0 {
            surf.present(sec.bar);
        }
        self.secondaries[k].surface = Some(surf);
        super::uia::changed(self);
    }

    fn sec_index(&self, h: HWND) -> Option<usize> {
        self.secondaries.iter().position(|s| s.bar == h || s.trigger == h)
    }

    fn sec_set_state(&mut self, k: usize, st: State) {
        let s = &mut self.secondaries[k];
        if s.state == st {
            return;
        }
        s.state = st;
        let (bar_vis, trig_vis) = autohide::visibility(st);
        if !bar_vis {
            self.tip_hover(None);
        }
        if bar_vis {
            // Before it shows, so an old frame never does.
            self.sec_layout(k);
            self.sec_paint(k);
        }
        let s = &mut self.secondaries[k];
        unsafe {
            if bar_vis {
                let _ = SetWindowPos(
                    s.bar,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                let _ = ShowWindow(s.bar, SW_HIDE);
                s.tracking = false;
            }
            if trig_vis {
                let _ = SetWindowPos(
                    s.trigger,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                let _ = ShowWindow(s.trigger, SW_HIDE);
            }
        }
        if bar_vis {
            self.sec_arm_leave(k);
        }
    }

    fn sec_arm_leave(&mut self, k: usize) {
        let s = &mut self.secondaries[k];
        let mut tme = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: s.bar,
            dwHoverTime: 0,
        };
        unsafe {
            let _ = TrackMouseEvent(&mut tme);
        }
        s.tracking = true;
    }

    /// Whether `fg`, the window in front, covers this whole monitor and
    /// keeps the bar down, as a game does: always in exclusive full screen,
    /// and as a borderless window unless the setting lets the bar rise over
    /// those.
    fn sec_covered(&self, k: usize, fg: HWND) -> bool {
        let mon = self.secondaries[k].mon;
        unsafe {
            let mut rc = RECT::default();
            if fg.is_invalid() || GetWindowRect(fg, &mut rc).is_err() {
                return false;
            }
            let full = rc.left <= mon.left && rc.top <= mon.top && rc.right >= mon.right && rc.bottom >= mon.bottom;
            let shell = matches!(super::native::class_of(fg).as_str(), "Progman" | "WorkerW");
            // A maximised window's frame reaches past every edge too, where
            // no space is kept for a taskbar. It still has a title bar.
            let caption = WS_CAPTION.0;
            let maximised = IsZoomed(fg).as_bool() && GetWindowLongW(fg, GWL_STYLE) as u32 & caption == caption;
            if !full || shell || maximised {
                return false;
            }
            !self.cfg.reveal_over_borderless || super::app::exclusive_fullscreen()
        }
    }

    pub fn sec_trigger_move(&mut self, h: HWND) {
        let Some(k) = self.sec_index(h) else { return };
        if self.sec_covered(k, unsafe { GetForegroundWindow() }) {
            return;
        }
        self.sec_apply(k, Event::TriggerMouseMove);
    }

    pub fn sec_mouse_move(&mut self, h: HWND, x: i32, y: i32) {
        let Some(k) = self.sec_index(h) else { return };
        if !self.secondaries[k].tracking {
            self.sec_arm_leave(k);
        }
        let hit = self.secondaries[k].items.iter().find(|(_, r)| pt_in(r, x, y)).map(|(kind, _)| *kind);
        if hit != self.secondaries[k].hover {
            self.secondaries[k].hover = hit;
            self.sec_paint(k);
            if self.keys.on {
                // The name shown is of what the keys are on.
                return;
            }
            let mon = self.secondaries[k].hmon;
            self.tip_hover(if let Some(SKind::Task(i)) = hit { Some(super::tip::On::OtherApp(mon, i)) } else { None });
        }
    }

    pub fn sec_mouse_leave(&mut self, h: HWND) {
        let Some(k) = self.sec_index(h) else { return };
        self.secondaries[k].tracking = false;
        self.secondaries[k].hover = None;
        if !self.keys.on {
            self.tip_hover(None);
        }
        let (x, y) = Self::cursor();
        if self.flyout.is_open() && self.flyout.host() == Some(self.secondaries[k].hmon) {
            if self.keys.on || self.flyout.contains(x, y) {
                self.sec_paint(k);
                return;
            }
            self.close_panel();
        }
        let above_or_off = self.edge().past(self.sec_bar_rect(k), x, y) || !pt_in(&self.secondaries[k].mon, x, y);
        let s = &self.secondaries[k];
        let st = autohide::next(s.state, Event::MouseLeave { above_or_off }, s.policy);
        if st == s.state {
            self.sec_paint(k);
        }
        self.sec_set_state(k, st);
    }

    pub fn sec_button(&mut self, h: HWND, x: i32, y: i32, down: bool, which: u8) -> Option<usize> {
        let k = self.sec_index(h)?;
        let hit = self.secondaries[k].items.iter().find(|(_, r)| pt_in(r, x, y)).map(|(kind, _)| *kind);
        let hmon = self.secondaries[k].hmon;
        if down {
            if self.keys.on {
                if self.flyout.host() != Some(hmon) {
                    self.close_panel();
                }
                self.keys_drop();
            }
            self.tip_hide();
            if hit != Some(SKind::Start) {
                self.leave_start();
            }
            // As on the main bar: a press on anything else puts it away.
            if self.flyout.host() == Some(hmon) && hit != Some(SKind::More) {
                self.close_panel();
            }
            self.secondaries[k].pressed = hit.map(|kind| (kind, self.sec_key(kind)));
            return None;
        }
        let same = match (hit, self.secondaries[k].pressed.take()) {
            (Some(kind), Some((was, key))) => {
                if key.is_some() {
                    self.sec_key(kind) == key
                } else {
                    kind == was
                }
            }
            _ => false,
        };
        if !same {
            return None;
        }
        match (hit?, which) {
            (kind, 0) => self.sec_press(hmon, kind),
            (SKind::Task(i), 2) => self.tasks.middle_click(i, self.cfg.app_middle_click),
            // Right-click: the caller shows the app's menu.
            (SKind::Task(i), 1) => return Some(i),
            _ => {}
        }
        None
    }

    fn sec_key(&self, kind: SKind) -> Option<String> {
        if let SKind::Task(i) = kind {
            self.tasks.slot_key(i)
        } else {
            None
        }
    }

    // --------------------------------- for the keyboard and screen readers

    /// The monitors with a bar of these, in their order.
    pub fn sec_mons(&self) -> Vec<isize> {
        self.secondaries.iter().map(|s| s.hmon).collect()
    }

    /// The monitor whose bar is `h`.
    pub fn sec_mon_of(&self, h: HWND) -> Option<isize> {
        self.sec_index(h).map(|k| self.secondaries[k].hmon)
    }

    pub fn sec_bar(&self, hmon: isize) -> Option<HWND> {
        self.sec_of(hmon).map(|s| s.bar)
    }

    /// That bar on the screen.
    pub fn sec_place(&self, hmon: isize) -> Option<crate::edge::Rect> {
        self.secondaries.iter().position(|s| s.hmon == hmon).map(|k| self.sec_bar_rect(k))
    }

    /// Lay that bar out for the keys, unless `front` or a program in full
    /// screen keeps it down.
    pub fn sec_ready(&mut self, hmon: isize, front: HWND) -> bool {
        let Some(k) = self.secondaries.iter().position(|s| s.hmon == hmon) else { return false };
        if self.secondaries[k].state == State::Fullscreen || self.sec_covered(k, front) {
            return false;
        }
        self.sec_layout(k);
        true
    }

    /// Keep that bar up while it has the keys, or no longer.
    pub fn sec_pin(&mut self, hmon: isize, on: bool) {
        let Some(k) = self.secondaries.iter().position(|s| s.hmon == hmon) else { return };
        if self.secondaries[k].policy.pinned == on {
            return;
        }
        self.secondaries[k].policy.pinned = on;
        if on {
            self.sec_apply(k, Event::FlyoutOpened);
        } else if !(self.flyout.is_open() && self.flyout.host() == Some(hmon)) {
            let over = self.sec_cursor_over(hmon);
            self.sec_apply(k, Event::FlyoutClosed { cursor_over_bar: over });
        }
    }

    /// Give the made-up bar on `hmon` a window.
    #[cfg(test)]
    pub fn sec_window(&mut self, hmon: isize, bar: HWND) {
        self.secondaries.iter_mut().filter(|s| s.hmon == hmon).for_each(|s| s.bar = bar);
    }

    #[cfg(test)]
    pub fn sec_up(&self, hmon: isize) -> bool {
        self.sec_of(hmon).is_some_and(|s| autohide::visibility(s.state).0)
    }

    /// The parts of that monitor's bar, in their order along it.
    pub fn sec_parts(&self, hmon: isize) -> Vec<(SKind, Part)> {
        let Some(s) = self.sec_of(hmon) else { return Vec::new() };
        let edge = self.edge();
        let mut v: Vec<(SKind, Part)> =
            s.items.iter().map(|(kind, r)| (*kind, self.sec_part(hmon, *kind, *r))).collect();
        v.sort_by_key(|(_, p)| edge.span(p.rect).0);
        v
    }

    fn sec_part(&self, hmon: isize, kind: SKind, at: RECT) -> Part {
        let button = |key: &str, name: &str| Part::new(id("bar", key), at, Role::Button, name);
        match kind {
            SKind::Start => button("start", t!("Start")),
            SKind::Task(i) => {
                Part::new(id("app", self.tasks.slot_key(i).unwrap_or_default()), at, Role::Button, self.app_words(i))
                    .group(1)
            }
            SKind::More => {
                let open = (self.flyout.panel(), self.flyout.host()) == (Some(super::flyout::Panel::Apps), Some(hmon));
                button("more", t!("More apps")).group(1).expanded(Some(open))
            }
            SKind::Clock => {
                let line = |s: &[crate::clock::Seg]| {
                    s.iter().map(|g| g.text.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
                };
                let (time, date) = self.clock_text();
                Part::new(id("bar", "clock"), at, Role::Text, super::flyout::parts::joined(&line(&time), &line(&date)))
            }
            SKind::ShowDesktop => button("desktop", t!("Show desktop")),
        }
    }

    pub fn sec_press(&mut self, hmon: isize, kind: SKind) {
        match kind {
            SKind::Task(i) => self.click_task(i),
            SKind::More => self.toggle_apps(Some(hmon)),
            SKind::Start => self.press_start(),
            SKind::ShowDesktop => self.toggle_desktop(),
            SKind::Clock => {}
        }
    }

    pub fn sec_wheel(&mut self, h: HWND, x: i32, y: i32, delta: i32) {
        let Some(k) = self.sec_index(h) else { return };
        let mut pt = POINT { x, y };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut pt);
        }
        let hit = self.secondaries[k].items.iter().find(|(_, r)| pt_in(r, pt.x, pt.y)).map(|(kind, _)| *kind);
        if let Some(SKind::Task(i)) = hit {
            self.app_wheel(i, delta);
        }
    }

    pub fn sec_paint_dc(&self, h: HWND, dc: HDC) {
        if let Some(s) = self.secondaries.iter().find(|s| s.bar == h) {
            if let Some(surf) = &s.surface {
                surf.blit_to(dc);
            }
        }
    }
}
