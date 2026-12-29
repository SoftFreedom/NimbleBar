//! A name when the pointer rests on something that shows none: an app with
//! no preview to open, and every tray icon, which gives its own text. On
//! every bar, and in the panels of tray icons.
//!
//! One small window, made when a name first shows and destroyed when it
//! goes. One one-shot timer runs while the pointer rests; once a name is up,
//! the next one replaces it at once.

use super::app::{App, Kind};
use super::surface::{delete_font, text_font, Surface};
use super::tray::{self, Area};
use super::util::*;
use crate::edge::{Align, Anchor, Rect};
use windows::core::PCWSTR;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "NimbleBar.Name";
pub const TIMER_TIP: usize = 12;
/// The widest a name gets before it wraps, and the space around it.
const MAX_W: i32 = 320;
const PAD_X: i32 = 10;
const PAD_Y: i32 = 6;
/// Between the name and the bar or panel.
const GAP: i32 = 6;

/// What the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    App(usize),
    /// An app on another monitor's bar.
    OtherApp(isize, usize),
    Tray(Area, usize),
    /// An app's own button under a preview: the preview, and which.
    Tool(usize, usize),
}

#[derive(Default)]
pub struct Tip {
    on: Option<On>,
    /// The window while a name shows, else 0, and what's on it.
    hwnd: isize,
    surface: Option<Surface>,
}

impl App {
    /// The pointer is on `on` now (None: on nothing with a name).
    pub fn tip_hover(&mut self, on: Option<On>) {
        if on == self.tip.on {
            return;
        }
        let up = self.tip.hwnd != 0;
        self.tip.on = on;
        unsafe {
            let _ = KillTimer(Some(self.bar), TIMER_TIP);
        }
        if !self.cfg.hover_names || on.is_none_or(|o| self.tip_text(o).is_none()) {
            self.tip_close();
        } else if up {
            self.tip_show();
        } else {
            let mut ms = 400u32;
            unsafe {
                let _ = SystemParametersInfoW(
                    SPI_GETMOUSEHOVERTIME,
                    0,
                    Some(&mut ms as *mut u32 as *mut _),
                    Default::default(),
                );
                SetTimer(Some(self.bar), TIMER_TIP, ms.clamp(100, 2000), None);
            }
        }
    }

    /// Put the name away until the pointer moves to something else: a press,
    /// a panel, a menu.
    pub fn tip_hide(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.bar), TIMER_TIP);
        }
        self.tip_close();
    }

    fn tip_close(&mut self) {
        let h = std::mem::take(&mut self.tip.hwnd);
        if h != 0 {
            unsafe {
                let _ = DestroyWindow(hwnd(h));
            }
            self.tip.surface = None;
        }
    }

    /// The pointer has rested long enough.
    pub fn tip_due(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.bar), TIMER_TIP);
        }
        self.tip_show();
    }

    /// The buttons or their texts may have changed under a name that's up.
    pub fn tip_refresh(&mut self) {
        if self.tip.hwnd != 0 {
            if self.keys.on {
                // The keys stay on their app, whose number may be another.
                self.tip.on = self.keys_tip();
            }
            self.tip_show();
        }
    }

    pub fn tip_paint(&self, dc: windows::Win32::Graphics::Gdi::HDC) {
        if let Some(s) = &self.tip.surface {
            s.blit_to(dc);
        }
    }

    fn tip_text(&self, on: On) -> Option<String> {
        let text = match on {
            // Its preview has the names of its windows.
            On::App(i) if self.cfg.previews && !self.tasks.windows_of(i).is_empty() => return None,
            On::App(i) | On::OtherApp(_, i) => self.tasks.title(i),
            On::Tray(area, i) => tray::full_tip(area, i),
            On::Tool(t, n) => self.tool_tip(t, n)?.0,
        };
        Some(text.trim().to_string()).filter(|t| !t.is_empty())
    }

    /// What the name belongs to. In a panel of tray icons the panel stands
    /// for the bar, so the name never covers the icons.
    fn tip_anchor(&self, on: On) -> Option<Anchor> {
        match on {
            On::App(i) => Some(self.bar_anchor(self.item_rect(Kind::Task(i))?.into())),
            On::Tray(Area::Bar, i) => Some(self.bar_anchor(self.item_rect(Kind::Tray(i))?.into())),
            On::Tray(_, i) => {
                let (panel, cell) = self.tray_cell(i)?;
                Some(Anchor { bar: panel.into(), button: cell.into(), ..self.bar_anchor(Rect::default()) })
            }
            On::OtherApp(mon, i) => self.sec_app_anchor(mon, i),
            // Beside the button itself, over the preview.
            On::Tool(t, n) => {
                let (_, at, anchor) = self.tool_tip(t, n)?;
                Some(Anchor { bar: at, button: at, ..anchor })
            }
        }
    }

    /// The name for `on`, drawn: where on the screen, and what.
    pub fn tip_picture(&self, on: On) -> Option<(Rect, Surface)> {
        let text = self.tip_text(on)?;
        let anchor = self.tip_anchor(on)?;
        let dpi = match on {
            On::OtherApp(mon, _) => self.sec_dpi(mon)?,
            On::Tool(..) => self.panel_dpi(),
            _ => self.dpi,
        };
        let p = |d: i32| px(d, dpi);
        let f = text_font(p(super::app::TEXT_DIP), 400);
        let measure = Surface::new(1, 1)?;
        let widest = text.lines().map(|l| measure.text_size(f, l).0).max().unwrap_or(0);
        // A pixel over, for the rounding between the two ways to measure.
        let w = (widest + 1).min(p(MAX_W)).min(anchor.mon.width() - p(PAD_X) * 2);
        let h = measure.wrapped_height(f, &text, w);
        let at = anchor.panel(Align::Centre, w + p(PAD_X) * 2, h + p(PAD_Y) * 2);
        let at = anchor.edge.away(at, p(GAP));
        let s = Surface::new(at.width(), at.height());
        if let Some(s) = &s {
            let all = RECT { left: 0, top: 0, right: s.w, bottom: s.h };
            s.fill(all, crate::theme::blend(self.fill, self.look.fg, 0.25));
            s.fill(RECT { left: 1, top: 1, right: s.w - 1, bottom: s.h - 1 }, self.fill);
            s.text_wrapped(
                f,
                RECT { left: p(PAD_X), top: p(PAD_Y), right: s.w - p(PAD_X), bottom: s.h },
                &text,
                self.look.fg,
            );
        }
        delete_font(f);
        s.map(|s| (at, s))
    }

    fn tip_show(&mut self) {
        let busy = self.task_drag.is_some() || self.tray_drag.is_some() || self.offscreen;
        let picture = self.tip.on.filter(|on| {
            // Over the bar only while nothing else is open there.
            let in_panel = matches!(on, On::Tray(Area::Overflow | Area::Group(_), _) | On::Tool(..));
            !busy && self.cfg.hover_names && in_panel == self.flyout.is_open()
        });
        let Some((at, mut s)) = picture.and_then(|on| self.tip_picture(on)) else { return self.tip_close() };
        if self.tip.hwnd == 0 {
            let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
            let class = wide(CLASS);
            match unsafe {
                CreateWindowExW(
                    ex,
                    PCWSTR(class.as_ptr()),
                    None,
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
            } {
                Ok(h) => self.tip.hwnd = hval(h),
                Err(e) => return self.log.error(format!("name window: {e}")),
            }
        }
        let h = hwnd(self.tip.hwnd);
        unsafe {
            let _ = SetWindowPos(
                h,
                Some(HWND_TOPMOST),
                at.left,
                at.top,
                at.width(),
                at.height(),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        s.present(h);
        self.tip.surface = Some(s);
    }
}
