//! The bar and its panels from the keyboard.
//!
//! The bar never has the keyboard by itself. Win+T or Win+B (`winkey`),
//! `nimblebar.exe --keyboard` or a screen reader gives it the keyboard; it
//! then stays up, marks the part the keys work, and remembers the window
//! that was in front. Escape gives the keyboard back to that window, and any
//! other window coming to the front ends it too. An open panel's window has
//! the keyboard while the keys are in the panel.
//!
//! What the keys go through are the parts of `parts.rs` and
//! `flyout/parts.rs`. What they do is what a click does (`press_kind`,
//! `flyout_down` and `flyout_up`).
//!
//! F6 takes the keys to the next monitor's bar (`secondary`), and Shift+F6
//! back. Alt+Shift and an arrow move what they are on along the main bar, as
//! dragging it does.

use super::app::{App, Kind, MenuRequest};
use super::flyout::parts::Work;
use super::flyout::Panel;
use super::secondary::SKind;
use super::surface::Surface;
use super::tray::{self, Area, Click};
use super::util::*;
use super::{tip, with_app};
use crate::autohide::State;
use crate::edge::{Edge, Rect};
use crate::parts::{self, Id, Part, Role, Value, Way};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Where the keyboard comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// The first app, or from an app the next (or the one before).
    Apps {
        back: bool,
    },
    /// The tray's icons.
    Tray,
    /// The first part of the bar.
    Start,
    Part(Id),
    /// A part of the bar on this other monitor.
    Other(isize, Id),
}

impl To {
    /// As `WM_APP_KEYS` carries it.
    pub fn number(self) -> usize {
        match self {
            To::Apps { back } => back as usize,
            To::Tray => 2,
            To::Start | To::Part(_) | To::Other(..) => 3,
        }
    }
    pub fn from_number(n: usize) -> To {
        match n {
            0 | 1 => To::Apps { back: n == 1 },
            2 => To::Tray,
            _ => To::Start,
        }
    }
}

/// Which part has the keys: its id, where it last was, and the part to go to
/// if it goes away.
#[derive(Clone, Copy, Debug, Default)]
struct Spot {
    id: Id,
    rect: Rect,
    back: Id,
}

impl Spot {
    fn of(p: &Part) -> Spot {
        Spot { id: p.id, rect: p.rect, back: 0 }
    }
    fn find<T>(&self, parts: &[(T, Part)]) -> Option<usize> {
        let id = |id: Id| parts.iter().position(|(_, p)| p.id == id);
        id(self.id).or_else(|| id(self.back)).or_else(|| parts::nearest(&just(parts), self.rect))
    }
}

#[derive(Default)]
pub struct Keys {
    pub on: bool,
    /// In the open panel, rather than on the bar.
    pub in_panel: bool,
    /// The other monitor whose bar they are on, or whose panel. None: the
    /// main bar.
    pub other: Option<isize>,
    /// The window to give the keyboard back to.
    front: isize,
    bar: Spot,
    panel: Spot,
    /// The key that is down was used: the character it types isn't a
    /// password's.
    eaten: bool,
    /// Where a menu asked for with the keyboard opens, on the screen.
    pub menu_at: Option<(i32, i32)>,
    /// Where something was moved to, for a screen reader to say.
    say: Option<String>,
}

impl Keys {
    /// They are on the main bar or in its panel.
    pub fn on_main(&self) -> bool {
        self.on && self.other.is_none()
    }
    /// They are on monitor `mon`'s bar or in its panel.
    pub fn on_other(&self, mon: isize) -> bool {
        self.on && self.other == Some(mon)
    }
}

/// What is left to do after a key, once the app isn't borrowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    /// Not one of ours.
    No,
    Done,
    /// Give the keyboard back.
    Leave,
    /// And then press this, which is about the window in front.
    LeaveThen(Kind),
    Menu(Kind),
    /// The menu at this point of the panel.
    PanelMenu(i32, i32),
    TrayMenu(Area, usize),
}

fn just<T>(parts: &[(T, Part)]) -> Vec<Part> {
    parts.iter().map(|(_, p)| p.clone()).collect()
}

/// Where the keys start in a panel: at a password that is asked for, at
/// today, or at its first slider, or at
/// the first thing that does something.
fn first(parts: &[Part]) -> Option<usize> {
    let find = |f: &dyn Fn(&Part) -> bool| parts.iter().position(f);
    find(&|p| p.role == Role::Password)
        .or_else(|| find(&|p| p.role == Role::Row && p.chosen == Some(true)))
        .or_else(|| find(&|p| p.role == Role::Slider))
        .or_else(|| find(&|p| p.role != Role::Text))
        .or_else(|| find(&|_| true))
}

fn way(vk: VIRTUAL_KEY) -> Option<Way> {
    match vk {
        VK_LEFT => Some(Way::Left),
        VK_RIGHT => Some(Way::Right),
        VK_UP => Some(Way::Up),
        VK_DOWN => Some(Way::Down),
        _ => None,
    }
}

/// Where a key goes from `at` in the list of a bar at `edge`. `None` for a
/// key that doesn't go along it.
fn along(edge: Edge, list: &[Part], at: usize, vk: VIRTUAL_KEY, shift: bool) -> Option<Option<usize>> {
    let (before, after) = ends(edge);
    Some(match vk {
        VK_TAB => parts::tab(list, Some(at), shift),
        VK_HOME => Some(0),
        VK_END => list.len().checked_sub(1),
        _ if way(vk) == Some(before) => parts::step(list, at, true, true),
        _ if way(vk) == Some(after) => parts::step(list, at, false, true),
        _ => return None,
    })
}

/// The ways that point back and on along a bar at `edge`.
fn ends(edge: Edge) -> (Way, Way) {
    if edge.vertical() {
        (Way::Up, Way::Down)
    } else {
        (Way::Left, Way::Right)
    }
}

/// The key that points from a bar at `edge` towards the rest of the screen.
fn out_of(edge: Edge) -> Way {
    match edge {
        Edge::Bottom => Way::Up,
        Edge::Top => Way::Down,
        Edge::Left => Way::Right,
        Edge::Right => Way::Left,
    }
}

fn middle(r: Rect) -> (i32, i32) {
    ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
}

/// How far a key moves a slider, as a share of all of it. `None` for a key
/// that doesn't.
fn slide(vk: VIRTUAL_KEY, step: f64, less: Way, more: Way) -> Option<f64> {
    match vk {
        VK_PRIOR => Some(0.1),
        VK_NEXT => Some(-0.1),
        _ if way(vk) == Some(more) => Some(step / 100.0),
        _ if way(vk) == Some(less) => Some(-step / 100.0),
        _ => None,
    }
}

impl App {
    /// Give the keys to a part of the bar. `front` is the window in front.
    /// False where the bar can't come up.
    pub fn keys_start(&mut self, to: To, front: isize) -> bool {
        if let To::Other(mon, id) = to {
            return self.keys_start_other(mon, id, front);
        }
        if self.state == State::Fullscreen {
            return false;
        }
        let parts = self.bar_parts();
        let app = |k: &Kind| matches!(k, Kind::Task(_) | Kind::More);
        let tray = |k: &Kind| matches!(k, Kind::Tray(_) | Kind::TrayGroup(_) | Kind::TrayChevron);
        let find = |f: &dyn Fn(&Kind) -> bool| parts.iter().position(|(k, _)| f(k));
        let start = || (!parts.is_empty()).then_some(0);
        let at = match to {
            To::Part(id) => parts.iter().position(|(_, p)| p.id == id),
            To::Apps { back } => {
                let apps: Vec<usize> = (0..parts.len()).filter(|&i| app(&parts[i].0)).collect();
                let now = if self.keys.on_main() { self.keys.bar.find(&parts) } else { None };
                let n = apps.len();
                match now.and_then(|i| apps.iter().position(|&a| a == i)) {
                    Some(k) => apps.get((k + if back { n - 1 } else { 1 }) % n).copied(),
                    None if back => apps.last().copied(),
                    None => apps.first().copied().or_else(start),
                }
            }
            To::Tray => find(&tray)
                .or_else(|| find(&|k| matches!(k, Kind::Wifi | Kind::Bluetooth | Kind::Volume | Kind::Clock)))
                .or_else(start),
            To::Start | To::Other(..) => start(),
        };
        let Some(at) = at else { return false };
        self.keys_go(None, &parts[at].1, front);
        true
    }

    /// The same on monitor `mon`'s bar: part `id`, or the first if that bar
    /// has none such.
    fn keys_start_other(&mut self, mon: isize, id: Id, front: isize) -> bool {
        let front_now = if self.keys.on { self.keys.front } else { front };
        if !self.sec_ready(mon, hwnd(front_now)) {
            return false;
        }
        let parts = just(&self.sec_parts(mon));
        let Some(p) = parts::find(&parts, id).map(|i| &parts[i]).or(parts.first()) else { return false };
        self.keys_go(Some(mon), p, front);
        true
    }

    fn keys_go(&mut self, other: Option<isize>, part: &Part, front: isize) {
        self.close_panel();
        self.pressed = None;
        if !self.keys.on {
            self.keys = Keys { on: true, front, ..Keys::default() };
        }
        self.keys.other = other;
        self.keys.in_panel = false;
        self.keys.bar = Spot::of(part);
        self.keys_hold();
        self.keys_show();
    }

    /// The bar with the keys stays up. The one they came from is let go once
    /// the keyboard has left its window (`keys_release`): hidden while it has
    /// it, Windows would give it to some other window.
    fn keys_hold(&mut self) {
        match self.keys.other {
            None => self.set_pinned(true),
            Some(mon) => self.sec_pin(mon, true),
        }
    }

    /// Every bar without the keys can hide again. What else holds the main
    /// bar is `foreground_changed`'s.
    pub fn keys_release(&mut self) {
        if self.keys.on && self.keys.other.is_some() {
            self.set_pinned(false);
        }
        for mon in self.sec_mons() {
            if !self.keys.on_other(mon) {
                self.sec_pin(mon, false);
            }
        }
    }

    /// On to the next monitor's bar, or back, to the same part if that bar
    /// has it. One that can't come up is gone past.
    fn keys_next_bar(&mut self, back: bool) {
        let bars: Vec<Option<isize>> = std::iter::once(None).chain(self.sec_mons().into_iter().map(Some)).collect();
        let (n, id, front) = (bars.len(), self.keys.bar.id, self.keys.front);
        let here = bars.iter().position(|b| *b == self.keys.other).unwrap_or(0);
        for k in 1..n {
            let there = match bars[(here + if back { n - k } else { k }) % n] {
                Some(mon) => self.keys_start_other(mon, id, front),
                None => self.keys_start(To::Part(id), front) || self.keys_start(To::Start, front),
            };
            if there {
                return;
            }
        }
    }

    /// The window of the bar with the keys, or whose panel has them.
    fn keys_bar(&self) -> HWND {
        self.keys.other.and_then(|m| self.sec_bar(m)).unwrap_or(self.bar)
    }

    /// The window with the keys.
    fn keys_window(&self) -> HWND {
        if self.keys.in_panel {
            hwnd(self.flyout.hwnd)
        } else {
            self.keys_bar()
        }
    }

    /// Whether `h` is one the keys can be on: a bar or the panel.
    fn keys_ours(&self, h: HWND) -> bool {
        h == self.bar || h == hwnd(self.flyout.hwnd) || self.sec_mons().into_iter().any(|m| self.sec_bar(m) == Some(h))
    }

    /// Whether the keys are on, and `h` is the bar they are on or the panel.
    pub fn keys_have(&self, h: HWND) -> bool {
        self.keys.on && (h == self.keys_bar() || h == hwnd(self.flyout.hwnd))
    }

    /// The keys go elsewhere. The window that had the keyboard before.
    pub fn keys_end(&mut self) -> isize {
        let was = std::mem::take(&mut self.keys);
        if self.flyout.host() == was.other {
            self.close_panel();
        }
        self.tip_hover(None);
        self.repaint();
        was.front
    }

    /// The mouse was pressed: what it does is as if there had been no keys.
    pub fn keys_drop(&mut self) {
        if !self.keys.on {
            return;
        }
        let front = std::mem::take(&mut self.keys).front;
        self.tip_hover(None);
        if self.wifi_front(front) {
            // The password box still has the keyboard, and gives it back.
            return;
        }
        post_box::<Box<dyn FnOnce() + Send>>(WM_APP_RUN, Box::new(move || give_back(front)));
    }

    /// A key went down, or repeats as it's held. False for an Enter or
    /// Space held on after it pressed something: once is what was meant.
    pub fn keys_down(&mut self, vk: VIRTUAL_KEY, again: bool) -> bool {
        if again && self.keys.eaten && matches!(vk, VK_RETURN | VK_SPACE) {
            return false;
        }
        // Also for a key that isn't one of ours (with Ctrl or AltGr).
        self.keys.eaten = false;
        true
    }

    /// The window to give the keyboard back to later, when `front` is in
    /// front now: not the bar itself, while it has the keys.
    pub fn keys_behind(&self, front: isize) -> isize {
        if self.keys_have(hwnd(front)) {
            self.keys.front
        } else if front != 0 && front == self.flyout.hwnd {
            // A password box the mouse opened.
            self.wifi_asked_from().unwrap_or(front)
        } else {
            front
        }
    }

    /// Draw the mark where it is now, and name what it's on.
    fn keys_show(&mut self) {
        self.repaint();
        self.paint_flyout();
        self.tip_hover(self.keys_tip());
    }

    /// What the keys are on that has a name to show.
    pub fn keys_tip(&self) -> Option<tip::On> {
        match self.keys_part() {
            Some((_, Place::Bar(Kind::Task(i)), _)) => Some(tip::On::App(i)),
            Some((_, Place::Bar(Kind::Tray(i)), _)) => Some(tip::On::Tray(Area::Bar, i)),
            Some((_, Place::Other(SKind::Task(i)), _)) => self.keys.other.map(|mon| tip::On::OtherApp(mon, i)),
            Some((_, Place::Panel(Work::Tray(a, i)), _)) => Some(tip::On::Tray(a, i)),
            _ => None,
        }
    }

    /// The part with the keys: its window, what it is there, and itself.
    pub fn keys_part(&self) -> Option<(HWND, Place, Part)> {
        if !self.keys.on {
            return None;
        }
        if self.keys.in_panel && self.flyout.is_open() {
            let mut v = self.panel_parts();
            let i = self.keys.panel.find(&v)?;
            let (w, p) = v.swap_remove(i);
            Some((hwnd(self.flyout.hwnd), Place::Panel(w), p))
        } else if let Some(mon) = self.keys.other {
            let mut v = self.sec_parts(mon);
            let i = self.keys.bar.find(&v)?;
            let (k, p) = v.swap_remove(i);
            Some((self.sec_bar(mon)?, Place::Other(k), p))
        } else {
            let mut v = self.bar_parts();
            let i = self.keys.bar.find(&v)?;
            let (k, p) = v.swap_remove(i);
            Some((self.bar, Place::Bar(k), p))
        }
    }

    /// Mark the part with the keys on `s`, which is the main bar's or the
    /// panel's own surface. The other bars mark theirs (`sec_paint`).
    pub fn keys_mark(&self, s: &Surface, panel: bool) {
        if self.keys.on && panel == self.keys.in_panel && (panel || self.keys.other.is_none()) {
            if let Some((_, place, p)) = self.keys_part() {
                // A preview without a title fills its place, and is drawn
                // over the panel by Windows: the mark goes round it.
                let bare = matches!(place, Place::Panel(Work::Press)) && self.bare_previews();
                let line = if panel { self.px(2) } else { self.bpx(2) }.max(2);
                mark(
                    s,
                    if bare {
                        Rect::new(p.rect.left - line, p.rect.top - line, p.rect.right + line, p.rect.bottom + line)
                    } else {
                        p.rect
                    },
                    line,
                    self.look.fg,
                );
            }
        }
    }

    /// Whether a character typed in a panel is for its password box.
    pub fn keys_type(&self) -> bool {
        if !self.keys.on {
            return true;
        }
        !self.keys.eaten && self.keys_part().is_some_and(|(_, _, p)| p.role == Role::Password)
    }

    /// A key went down on the bar or in a panel.
    pub fn key(&mut self, vk: VIRTUAL_KEY, shift: bool) -> Out {
        self.keys.eaten = false;
        if !self.keys.on {
            // Only typing a password: Tab goes on to the button beside it.
            let front =
                self.wifi_asked_from().filter(|_| self.flyout.typing() && matches!(vk, VK_TAB | VK_UP | VK_DOWN));
            let Some(front) = front else { return Out::No };
            self.keys = Keys { on: true, in_panel: true, front, ..Keys::default() };
            self.wifi_front(self.flyout.hwnd);
            self.set_pinned(true);
            if let Some((_, p)) = self.panel_parts().iter().find(|(_, p)| p.role == Role::Password) {
                self.keys.panel = Spot::of(p);
            }
            if let Some((_, p)) = self.bar_parts().iter().find(|(k, _)| *k == Kind::Wifi) {
                self.keys.bar = Spot::of(p);
            }
        }
        if !self.flyout.is_open() {
            self.keys.in_panel = false;
        }
        let out = match self.keys.other {
            _ if vk == VK_F6 => {
                self.keys_next_bar(shift);
                Out::Done
            }
            _ if self.keys.in_panel => self.panel_key(vk, shift),
            Some(mon) => self.other_key(mon, vk, shift),
            None => self.bar_key(vk, shift),
        };
        self.keys.eaten = out != Out::No;
        self.keys_follow();
        out
    }

    /// A panel that opened takes the keys, one that closed gives them back
    /// to its button.
    pub fn keys_follow(&mut self) {
        if !self.keys.on {
            return;
        }
        let open = self.flyout.is_open() && self.flyout.host() == self.keys.other;
        if open && !self.keys.in_panel {
            let parts = just(&self.panel_parts());
            self.keys.panel = first(&parts).map(|i| Spot::of(&parts[i])).unwrap_or_default();
        }
        self.keys.in_panel = open;
        self.keys_show();
    }

    fn bar_key(&mut self, vk: VIRTUAL_KEY, shift: bool) -> Out {
        let parts = self.bar_parts();
        let Some(at) = self.keys.bar.find(&parts) else { return if vk == VK_ESCAPE { Out::Leave } else { Out::No } };
        let (kind, part) = parts[at].clone();
        let list = just(&parts);
        if let Value::Range { now, step, .. } = part.value {
            // Across the bar: along it, the keys go on to the next part.
            let (less, more) = if self.edge().vertical() { (Way::Left, Way::Right) } else { (Way::Down, Way::Up) };
            if let Some(by) = slide(vk, step, less, more) {
                self.bar_set(kind, (now / 100.0 + by).clamp(0.0, 1.0));
                return Out::Done;
            }
        }
        let to = match vk {
            VK_ESCAPE => return Out::Leave,
            VK_RETURN | VK_SPACE => return self.bar_press(kind, &part),
            VK_APPS => {
                return if let (Kind::Tray(i), false) = (kind, shift) {
                    Out::TrayMenu(Area::Bar, i)
                } else {
                    Out::Menu(kind)
                }
            }
            _ if way(vk) == Some(out_of(self.edge())) => {
                self.bar_open(kind);
                return Out::Done;
            }
            _ => along(self.edge(), &list, at, vk, shift),
        };
        self.bar_to(&list, to, vk)
    }

    /// The keys go to `to` of a bar's parts, as [`along`] gave it for `vk`.
    fn bar_to(&mut self, list: &[Part], to: Option<Option<usize>>, vk: VIRTUAL_KEY) -> Out {
        match to {
            Some(Some(to)) => self.keys.bar = Spot::of(&list[to]),
            Some(None) => {}
            None if way(vk).is_some() => {}
            None => return Out::No,
        }
        Out::Done
    }

    /// A key on the bar of monitor `mon`.
    fn other_key(&mut self, mon: isize, vk: VIRTUAL_KEY, shift: bool) -> Out {
        let parts = self.sec_parts(mon);
        let Some(at) = self.keys.bar.find(&parts) else { return if vk == VK_ESCAPE { Out::Leave } else { Out::No } };
        let (kind, list) = (parts[at].0, just(&parts));
        let to = match vk {
            VK_ESCAPE => return Out::Leave,
            VK_RETURN | VK_SPACE => return self.other_press(mon, kind),
            // Only the apps have a menu there, as for the mouse.
            VK_APPS => return if let SKind::Task(i) = kind { Out::Menu(Kind::Task(i)) } else { Out::Done },
            _ if way(vk) == Some(out_of(self.edge())) => {
                if kind == SKind::More {
                    self.toggle_apps(Some(mon));
                }
                return Out::Done;
            }
            _ => along(self.edge(), &list, at, vk, shift),
        };
        self.bar_to(&list, to, vk)
    }

    /// Enter or Space on a part of the bar of monitor `mon`.
    pub fn other_press(&mut self, mon: isize, kind: SKind) -> Out {
        self.log.info(format!("pressed {kind:?} on another monitor from the keyboard"));
        match kind {
            SKind::Task(i) => return self.app_press(i),
            SKind::ShowDesktop => return Out::LeaveThen(Kind::ShowDesktop),
            SKind::Start | SKind::More | SKind::Clock => self.sec_press(mon, kind),
        }
        Out::Done
    }

    /// Alt+Shift and an arrow: move what the keys are on one place along the
    /// bar, or among the icons behind the tray's arrow, as dragging it there
    /// does. The keys stay on it.
    pub fn key_move(&mut self, vk: VIRTUAL_KEY) -> Out {
        self.keys.eaten = true;
        let (Some(way), Some((_, place, part))) = (way(vk), self.keys_part()) else { return Out::Done };
        let (before, after) =
            if matches!(place, Place::Panel(_)) { (Way::Left, Way::Right) } else { ends(self.edge()) };
        if !self.cfg.drag_rearrange || way != before && way != after {
            return Out::Done;
        }
        let back = way == before;
        let icon = |area, i| tray::key(area, i).is_some_and(|key| tray::step_icon(&key, area, back));
        let moved = match place {
            Place::Bar(k @ (Kind::Task(_) | Kind::Sep(_))) => self.step_in_row(k, back),
            Place::Bar(Kind::Tray(i)) => icon(Area::Bar, i),
            Place::Panel(Work::Tray(Area::Overflow, i)) => icon(Area::Overflow, i),
            _ => return Out::Done,
        };
        if moved {
            self.log.info(format!("moved {place:?} from the keyboard"));
            self.relayout();
            self.paint_flyout();
        }
        // Where it is now, also when it was at the end already.
        let list = if self.keys.in_panel { just(&self.panel_parts()) } else { just(&self.bar_parts()) };
        if let Some(at) = parts::find(&list, part.id) {
            let spot = if self.keys.in_panel { &mut self.keys.panel } else { &mut self.keys.bar };
            spot.rect = list[at].rect;
            self.keys.say = parts::place(&list, at).map(|(n, of)| tf!("Place {n} of {of}", n = n, of = of));
        }
        self.keys_follow();
        Out::Done
    }

    /// Open the panel of a part of the bar.
    pub fn bar_open(&mut self, kind: Kind) {
        match self.panel_of(kind) {
            Some(Panel::Apps) if self.flyout.panel() != Some(Panel::Apps) => self.toggle_apps(None),
            Some(p) => self.open_panel(p),
            None => {}
        }
    }

    pub fn bar_set(&mut self, kind: Kind, v: f64) {
        match kind {
            Kind::VolBar => self.set_master(v),
            Kind::Slider(which) => self.send_light(which, v),
            _ => {}
        }
    }

    /// A part of the bar at the middle of its place on the screen.
    fn bar_point(&self, r: Rect) -> (i32, i32) {
        let b = self.bar_rect();
        let (x, y) = middle(r);
        (b.left + x, b.top + y)
    }

    /// Enter or Space on a part of the bar.
    pub fn bar_press(&mut self, kind: Kind, part: &Part) -> Out {
        if part.off {
            return Out::Done;
        }
        self.log.info(format!("pressed {kind:?} from the keyboard"));
        match kind {
            Kind::Task(i) => return self.app_press(i),
            Kind::Tray(i) => tray::click_from(Area::Bar, i, Click::Key, Some(self.bar_point(part.rect))),
            // The volume button's click.
            Kind::VolBar => self.press_kind(Kind::Volume),
            Kind::Lang | Kind::Keyboard | Kind::ShowDesktop => return Out::LeaveThen(kind),
            _ => self.press_kind(kind),
        }
        Out::Done
    }

    /// An app's button. To the only window of the app that was in front,
    /// it's the way back.
    fn app_press(&mut self, i: usize) -> Out {
        if self.tasks.windows_of(i) == [self.keys.front] {
            return Out::Leave;
        }
        self.click_task(i);
        Out::Done
    }

    fn panel_key(&mut self, vk: VIRTUAL_KEY, shift: bool) -> Out {
        let parts = self.panel_parts();
        let Some(at) = self.keys.panel.find(&parts) else {
            self.close_panel();
            return Out::Done;
        };
        let (work, part) = parts[at].clone();
        let list = just(&parts);
        let secret = part.role == Role::Password;
        if secret && !matches!(vk, VK_TAB | VK_UP | VK_DOWN) {
            // Typed: the characters come by themselves.
            return Out::No;
        }
        if let Value::Range { now, step, .. } = part.value {
            let (less, more) =
                if matches!(work, Work::Light(_)) { (Way::Down, Way::Up) } else { (Way::Left, Way::Right) };
            let to = match vk {
                VK_HOME => Some(0.0),
                VK_END => Some(1.0),
                _ => slide(vk, step, less, more).map(|by| (now / 100.0 + by).clamp(0.0, 1.0)),
            };
            if let Some(to) = to {
                self.panel_set(work, to);
                return Out::Done;
            }
        }
        let to = match vk {
            VK_ESCAPE => {
                self.close_panel();
                return Out::Done;
            }
            VK_TAB => parts::tab(&list, Some(at), shift),
            VK_HOME => Some(0),
            VK_END => list.len().checked_sub(1),
            VK_PRIOR | VK_NEXT => {
                return if self.cal_turn(if vk == VK_NEXT { 1 } else { -1 }) { Out::Done } else { Out::No }
            }
            VK_RETURN | VK_SPACE => return self.panel_press(work, &part),
            VK_APPS => {
                let (x, y) = middle(part.rect);
                return if let (Work::Tray(a, i), false) = (work, shift) {
                    Out::TrayMenu(a, i)
                } else {
                    Out::PanelMenu(x, y)
                };
            }
            _ => match way(vk) {
                Some(w) => parts::beside(&list, part.rect, w)
                    .or_else(|| parts::step(&list, at, matches!(w, Way::Left | Way::Up), false)),
                None => return Out::No,
            },
        };
        if let Some(to) = to {
            self.panel_to(&list[to], parts[to].0);
        }
        Out::Done
    }

    /// Give the keys to a part of the open panel.
    fn panel_to(&mut self, part: &Part, work: Work) {
        self.keys.panel = Spot { back: self.keys.panel.back, ..Spot::of(part) };
        if let Work::App(n, _) = work {
            self.more_reached(n);
        }
    }

    /// The keys go to the open panel, which the mouse or a screen reader
    /// opened. `front` is the window in front.
    pub fn keys_start_panel(&mut self, front: isize) -> bool {
        if !self.flyout.is_open() {
            return false;
        }
        if !self.keys.on || self.keys.other != self.flyout.host() {
            let front = if self.keys.on { self.keys.front } else { front };
            self.keys = Keys { on: true, other: self.flyout.host(), front, ..Keys::default() };
            self.keys_hold();
            self.keys_follow();
        }
        true
    }

    /// Give the keys to part `id` of the open panel.
    pub fn keys_to_panel(&mut self, id: Id) -> bool {
        let parts = self.panel_parts();
        let Some((w, p)) = parts.iter().find(|(_, p)| p.id == id) else { return false };
        self.keys.in_panel = true;
        self.panel_to(p, *w);
        self.keys_show();
        true
    }

    /// Enter or Space on a part of a panel.
    pub fn panel_press(&mut self, work: Work, part: &Part) -> Out {
        if part.off {
            return Out::Done;
        }
        match work {
            Work::Read | Work::Light(_) => {}
            Work::Volume(i) => {
                if let (Some(a), Some(r)) = (&self.audio, self.vol_rows().get(i)) {
                    a.toggle_mute(&r.key);
                }
            }
            Work::Tray(area, i) => {
                let r = self.panel_rect().unwrap_or_default();
                let (x, y) = middle(part.rect);
                tray::click_from(area, i, Click::Key, Some((r.left + x, r.top + y)));
            }
            Work::App(_, i) => {
                self.close_panel();
                return self.app_press(i);
            }
            Work::Press => {
                let had = self.wifi_asked_from().is_some();
                let (x, y) = middle(part.rect);
                self.flyout_press(x, y);
                // A network that asks for its password: on to the box.
                if !had {
                    if let Some((_, p)) = self.panel_parts().iter().find(|(_, p)| p.role == Role::Password) {
                        self.keys.panel = Spot { back: part.id, ..Spot::of(p) };
                    }
                }
            }
        }
        Out::Done
    }

    /// Where a keyboard's menu for the part at `r` of the bar with the keys
    /// opens: beside the part, away from the edge of the screen.
    fn menu_point(&self, r: Rect) -> (i32, i32) {
        let b = self.keys.other.and_then(|m| self.sec_place(m)).unwrap_or_else(|| self.bar_rect().into());
        let (x, y) = match self.edge() {
            Edge::Bottom | Edge::Right => (r.left, r.top),
            Edge::Top => (r.left, r.bottom),
            Edge::Left => (r.right, r.top),
        };
        (b.left + x, b.top + y)
    }

    #[cfg(test)]
    pub fn keys_name(&self) -> String {
        self.keys_part().map(|(_, _, p)| p.name).unwrap_or_default()
    }

    /// What a screen reader is to say, once.
    #[cfg(test)]
    pub fn keys_said(&mut self) -> Option<String> {
        self.keys.say.take()
    }

    #[cfg(test)]
    pub fn keys_menu_point(&self) -> Option<(i32, i32)> {
        self.keys_part().map(|(_, _, p)| self.menu_point(p.rect))
    }
}

/// What a part with the keys is, in its window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Bar(Kind),
    /// On another monitor's bar.
    Other(SKind),
    Panel(Work),
}

/// The focus mark: a frame just inside `r`.
pub fn mark(s: &Surface, r: Rect, line: i32, c: crate::theme::Rgb) {
    let r = Rect::new(r.left.max(0), r.top.max(0), r.right.min(s.w), r.bottom.min(s.h));
    for (x, y, w, h) in [
        (r.left, r.top, r.width(), line),
        (r.left, r.bottom - line, r.width(), line),
        (r.left, r.top, line, r.height()),
        (r.right - line, r.top, line, r.height()),
    ] {
        s.rect(x, y, w, h, c);
    }
}

// ----------------------------------------------- outside the app's borrow

/// Give the bar the keyboard.
pub fn enter(to: To) {
    let mut front = unsafe { GetForegroundWindow() };
    if super::start::hwnd_if_open() == Some(front) {
        // Start closes now: back to what was in front before it.
        front = hwnd(super::start::behind());
    }
    let start = |a: &mut App| {
        let up = a.keys_start(to, a.keys_behind(hval(front)));
        (a.keys_window(), up)
    };
    let Some((bar, true)) = with_app(start) else { return };
    unsafe { super::start::bring_to_front(bar) };
    if unsafe { GetForegroundWindow() } != bar {
        // Windows kept the keyboard where it was.
        with_app(|a| {
            a.log.info("Windows didn't give the bar the keyboard");
            a.keys_end();
        });
        released();
        return;
    }
    with_app(|a| a.keys_release());
    super::uia::tell();
}

/// Give the keyboard back to the window that had it.
pub fn leave() {
    if let Some(front) = with_app(|a| a.keys_end()) {
        give_back(front);
    }
}

fn give_back(front: isize) {
    let ours = |h: HWND| with_app(|a| a.keys_ours(h)).unwrap_or(false);
    unsafe {
        if ours(GetForegroundWindow()) {
            let to = Some(hwnd(front))
                .filter(|h| front != 0 && IsWindow(Some(*h)).as_bool() && !ours(*h))
                .unwrap_or(GetShellWindow());
            let _ = SetForegroundWindow(to);
        }
    }
    released();
}

/// The bar stays up now only if the window in front holds it.
fn released() {
    let fg = unsafe { GetForegroundWindow() };
    with_app(|a| {
        if fg.is_invalid() || fg == a.bar || fg == hwnd(a.flyout.hwnd) {
            a.set_pinned(false);
            a.keys_release();
        } else {
            a.foreground_changed(hval(fg));
        }
    });
}

/// The window with the part that has the keys gets the keyboard, and a
/// screen reader is told. A window the key itself sent to the front keeps
/// it: Windows says so in a moment, and that ends the keys.
pub fn settle() {
    let sent = super::tasks::sent_to_front();
    let want = with_app(|a| a.keys.on.then(|| a.keys_window())).flatten();
    if let Some(w) = want {
        unsafe {
            if GetForegroundWindow() != w {
                if sent {
                    return;
                }
                let _ = SetForegroundWindow(w);
                // On a test's own desktop nothing comes to the front.
                if GetForegroundWindow() != w && !cfg!(test) {
                    // Windows kept the keyboard elsewhere.
                    with_app(|a| a.keys_end());
                    released();
                    return;
                }
            }
        }
        let said = with_app(|a| {
            a.keys_release();
            a.keys.say.take()
        });
        super::uia::tell();
        if let Some(s) = said.flatten() {
            super::uia::say(&s);
        }
    }
}

/// `WM_KEYDOWN` and its like on the bar or a panel. True for a key that was
/// used.
pub fn message(h: HWND, msg: u32, wp: usize, lp: isize) -> bool {
    let vk = VIRTUAL_KEY(wp as u16);
    if msg != WM_KEYUP && !with_app(|a| a.keys_down(vk, lp & (1 << 30) != 0)).unwrap_or(true) {
        return true;
    }
    let held = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    let on = || with_app(|a| a.keys.on).unwrap_or(false);
    let vk = match msg {
        // Windows would close the bar.
        WM_SYSKEYDOWN if vk == VK_F4 => return true,
        WM_SYSKEYDOWN | WM_KEYDOWN if vk == VK_F10 && held(VK_SHIFT) => return on() && act(h, VK_APPS, false),
        WM_SYSKEYDOWN if way(vk).is_some() && held(VK_SHIFT) && !held(VK_CONTROL) => return on() && act_move(h, vk),
        // On its way up, as Windows does it: down, a menu would close again.
        WM_KEYUP if vk == VK_APPS => return on() && act(h, vk, held(VK_SHIFT)),
        WM_KEYDOWN if vk != VK_APPS && !held(VK_CONTROL) => vk,
        _ => return false,
    };
    act(h, vk, held(VK_SHIFT))
}

fn act(h: HWND, vk: VIRTUAL_KEY, shift: bool) -> bool {
    // What the mouse sent there before doesn't count.
    super::tasks::sent_to_front();
    let Some(out) = with_app(|a| a.key(vk, shift)) else { return false };
    finish(h, out)
}

fn act_move(h: HWND, vk: VIRTUAL_KEY) -> bool {
    super::tasks::sent_to_front();
    with_app(|a| a.key_move(vk)).is_some_and(|out| finish(h, out))
}

/// `WM_SYSCOMMAND` for a window's menu, which Alt let go asks for. The bars
/// and the panel have none, and Windows would wait there for its keys.
pub fn no_menu(msg: u32, wp: usize) -> bool {
    msg == WM_SYSCOMMAND && wp & 0xFFF0 == SC_KEYMENU as usize
}

/// Do what a key left to do. False if it wasn't one of ours.
pub fn finish(h: HWND, out: Out) -> bool {
    match out {
        Out::No => return false,
        Out::Done => {}
        Out::Leave => leave(),
        Out::LeaveThen(kind) => {
            leave();
            with_app(|a| a.press_kind(kind));
        }
        Out::Menu(kind) => {
            let ask = with_app(|a| {
                a.keys.menu_at = a.keys_part().map(|(_, _, p)| a.menu_point(p.rect));
                let m = a.menu_for(Some(kind));
                a.keys_follow();
                m
            });
            match ask {
                // Its own menu: the app's comes without Shift.
                Some(MenuRequest::Tray(area, i)) => super::tray_own_menu(h, area, i),
                Some(m) => super::open_menu(h, m),
                None => {}
            }
        }
        Out::PanelMenu(x, y) => {
            with_app(|a| a.keys.menu_at = a.panel_rect().map(|r| (r.left + x, r.top + y)));
            super::panel_menu(h, x, y, true);
        }
        Out::TrayMenu(area, i) => {
            let at = with_app(|a| {
                a.keys_part().map(|(_, place, p)| match (place, a.panel_rect()) {
                    (Place::Panel(_), Some(r)) => (r.left + middle(p.rect).0, r.top + middle(p.rect).1),
                    _ => a.bar_point(p.rect),
                })
            })
            .flatten();
            tray::click_from(area, i, Click::KeyMenu, at);
        }
    }
    settle();
    true
}
