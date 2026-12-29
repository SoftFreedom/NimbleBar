//! The network panel: what the PC is online through, Wi-Fi on or off, the
//! networks in range and the saved ones. A click connects or disconnects;
//! under a new network a row opens with a box for its password.
//!
//! The box is drawn like the rest of the panel, not a Windows text box: that
//! would keep the text in memory of its own, for undo. It takes the keyboard
//! only while it's open, and shows how many characters there are, never
//! which.

use super::app::App;
use super::flyout::parts::{joined, switch, Parts, Work};
use super::flyout::Panel;
use super::radios::Which;
use super::surface::Surface;
use super::util::*;
use super::wifi::{Cmd, New};
use crate::net::Medium;
use crate::parts::{id, Part, Role};
use crate::theme::blend;
use crate::wifi::{Lock, Row, Secret, Seen, Why};
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

const ROW_H: i32 = super::flyout::ROW_H;
const PAD: i32 = super::flyout::PAD;
const SIDE: i32 = 14;
const JOIN_W: i32 = 64;
const MAX_NETWORKS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
enum WifiRow {
    /// What the PC is online through, when that isn't one of the networks
    /// below.
    Status,
    Power,
    /// Index into `wifi_state.networks`.
    Network(usize),
    /// Under the network being joined: its password, and the Join button.
    Ask,
    /// Under a network: why it wasn't joined.
    Note(String),
    /// "Saved networks (n)", opening the list below it.
    KnownHeader,
    Known(usize),
    Settings,
}

/// The new network the panel is asking about.
pub struct Ask {
    net: Seen,
    /// Overwritten when this goes.
    secret: Secret,
    note: Option<String>,
    /// The window to give the keyboard back to.
    front: isize,
}

impl App {
    fn wifi_rows(&self) -> Vec<WifiRow> {
        let st = &self.wifi_state;
        let radio = self.radios.get(Which::Wifi);
        let mut v = Vec::new();
        // On Wi-Fi, its own row in the list says it.
        if self.net.is_some_and(|n| n.link != Some(Medium::Wifi)) {
            v.push(WifiRow::Status);
        }
        if radio.is_some() || st.adapter || self.net.is_none() {
            v.push(WifiRow::Power);
        }
        let note =
            |name: &str| self.wifi_note.as_ref().filter(|(n, _)| n == name).map(|(_, why)| WifiRow::Note(why.clone()));
        if radio != Some(false) && st.adapter {
            for (i, n) in st.networks.iter().enumerate().take(MAX_NETWORKS) {
                v.push(WifiRow::Network(i));
                match self.flyout.ask.as_ref().filter(|a| a.net.ssid == n.ssid) {
                    Some(a) => {
                        v.push(WifiRow::Ask);
                        v.extend(a.note.clone().map(WifiRow::Note));
                    }
                    None => v.extend(note(&n.ssid).or_else(|| note(n.profile.as_deref()?))),
                }
            }
            if !st.known.is_empty() {
                v.push(WifiRow::KnownHeader);
                if self.flyout.wifi_known_open {
                    for (i, k) in st.known.iter().enumerate().take(MAX_NETWORKS) {
                        v.push(WifiRow::Known(i));
                        v.extend(note(k));
                    }
                }
            }
        }
        v.push(WifiRow::Settings);
        v
    }

    pub fn wifi_row_count(&self) -> i32 {
        self.wifi_rows().len() as i32
    }

    pub fn wifi_row_at(&self, y: i32) -> Option<usize> {
        let top = self.px(PAD);
        if y < top {
            return None;
        }
        let i = ((y - top) / self.px(ROW_H)) as usize;
        (i < self.wifi_rows().len()).then_some(i)
    }

    /// A row's two texts and their colours. The box for a password has none.
    fn wifi_words(&self, row: &WifiRow) -> (String, String, crate::theme::Rgb, crate::theme::Rgb) {
        let th = self.look;
        let on = self.radios.get(Which::Wifi);
        let dim = |t: String, r: &str| (t, r.to_string(), th.fg_dim, th.fg_dim);
        let bright = |on: bool| if on { th.fg } else { th.fg_dim };
        match row {
            WifiRow::Ask => dim(String::new(), ""),
            WifiRow::Note(why) => (format!("   {why}"), String::new(), blend(th.fg, th.bad, 0.45), th.fg),
            WifiRow::Status => {
                let n = self.net.unwrap_or_default();
                (n.name().to_string(), n.words().to_string(), th.fg, bright(n.link.is_some()))
            }
            WifiRow::Power => {
                let state = match on {
                    Some(true) => t!("On"),
                    Some(false) => t!("Off"),
                    None => t!("Unavailable"),
                };
                (t!("Wi-Fi").to_string(), state.to_string(), th.fg, bright(on == Some(true)))
            }
            WifiRow::Network(n) => {
                let net = &self.wifi_state.networks[*n];
                // Plain words: what it is, open or not, and its signal.
                let mut parts = Vec::new();
                let joining =
                    self.wifi_joining.as_ref().is_some_and(|j| *j == net.ssid || Some(j) == net.profile.as_ref());
                if joining {
                    parts.push(t!("Connecting...").to_string());
                } else if net.connected {
                    let on_wifi = self.net.filter(|n| n.link == Some(Medium::Wifi));
                    parts.push(on_wifi.map_or(t!("Connected"), |n| n.words()).to_string());
                } else if net.profile.is_some() {
                    parts.push(t!("Saved").to_string());
                }
                if !net.secured {
                    parts.push(t!("Open~a network without a password").to_string());
                } else if net.lock.weak() && !joining {
                    parts.push(t!("Weak security").to_string());
                }
                parts.push(format!("{}%", net.signal));
                (net.ssid.clone(), parts.join("  "), th.fg, bright(net.connected || joining))
            }
            WifiRow::KnownHeader => dim(
                tf!("Saved networks ({known})", known = self.wifi_state.known.len()),
                if self.flyout.wifi_known_open { "\u{25B4}" } else { "\u{25BE}" },
            ),
            WifiRow::Known(k) => {
                let name = &self.wifi_state.known[*k];
                dim(
                    format!("   {name}"),
                    if self.wifi_joining.as_ref() == Some(name) { t!("Connecting...") } else { t!("Not in range") },
                )
            }
            WifiRow::Settings => dim(t!("Network settings").into(), ""),
        }
    }

    /// The panel's parts. The box says it's for a password and whose, and
    /// nothing of what's in it.
    pub fn wifi_parts(&self) -> Parts {
        let w = self.panel_width();
        let mut v = Vec::new();
        for (n, row) in self.wifi_rows().iter().enumerate() {
            let top = self.px(PAD) + n as i32 * self.px(ROW_H);
            let at = RECT { left: 0, top, right: w, bottom: top + self.px(ROW_H) };
            let (left, right, _, _) = self.wifi_words(row);
            let words = joined(&left, &right.split("  ").collect::<Vec<_>>().join(", "));
            let button = |key: &str| Part::new(id("wifi", key), at, Role::Button, &words[..]);
            let work = if matches!(row, WifiRow::Note(_)) { Work::Read } else { Work::Press };
            let part = match row {
                WifiRow::Status => button("status"),
                WifiRow::Power => switch(id("wifi", "power"), at, &left, self.radios.get(Which::Wifi)),
                WifiRow::Network(n) => {
                    let net = &self.wifi_state.networks[*n];
                    let asked = self.flyout.ask.as_ref().is_some_and(|a| a.net.ssid == net.ssid);
                    let p =
                        Part::new(id("network", &net.ssid), at, Role::Row, &words[..]).chosen(net.connected).group(1);
                    // A new one opens a row under it.
                    let opens = !net.connected && net.profile.is_none() && net.lock != Lock::Other;
                    p.expanded((opens || asked).then_some(asked))
                }
                WifiRow::Ask => {
                    let Some(a) = &self.flyout.ask else { continue };
                    let (field, join) = self.ask_rects(w, top);
                    let box_ = if a.net.lock.asks() {
                        Part::new(
                            id("wifi", "password"),
                            field,
                            Role::Password,
                            tf!("Password for {ssid}", ssid = a.net.ssid),
                        )
                        .off(self.wifi_joining.is_some())
                    } else {
                        Part::new(id("text", "open"), field, Role::Text, t!("Not encrypted"))
                    };
                    v.push((if a.net.lock.asks() { Work::Press } else { Work::Read }, box_));
                    Part::new(id("wifi", "join"), join, Role::Button, tf!("Join {ssid}", ssid = a.net.ssid))
                        .off(!self.ask_ready(a))
                }
                WifiRow::Note(why) => Part::new(id("text", why), at, Role::Text, why.trim()),
                WifiRow::KnownHeader => {
                    Part { name: left, ..button("known") }.expanded(Some(self.flyout.wifi_known_open))
                }
                WifiRow::Known(k) => {
                    Part::new(id("saved", &self.wifi_state.known[*k]), at, Role::Row, &words[..]).group(2)
                }
                WifiRow::Settings => button("settings"),
            };
            v.push((work, part));
        }
        v
    }

    /// Whether Join would do something.
    fn ask_ready(&self, a: &Ask) -> bool {
        self.wifi_joining.is_none() && (!a.net.lock.asks() || a.secret.fits(a.net.lock))
    }

    pub fn paint_wifi(&mut self, s: &mut Surface, w: i32) {
        let th = self.look;
        let pad = self.px(PAD);
        let rows = self.wifi_rows();
        let lh = s.text_size(self.text_font, "Ag").1;
        for (i, row) in rows.iter().enumerate() {
            let top = pad + i as i32 * self.px(ROW_H);
            let bottom = top + self.px(ROW_H);
            let cy = (top + bottom) / 2;
            let next = rows.get(i + 1);
            if (matches!(row, WifiRow::Power | WifiRow::Status) && next.is_some())
                || matches!(next, Some(WifiRow::Settings))
            {
                s.rect(self.px(12), bottom - 1, w - self.px(24), 1, th.fg_dim);
            }
            if *row == WifiRow::Ask {
                self.paint_ask(s, w, top);
                continue;
            }
            let (left, right, left_c, right_c) = self.wifi_words(row);
            let rw = if right.is_empty() { 0 } else { s.text_size(self.text_font, &right).0 };
            let name = self.ellipsize(s, &left, w - rw - self.px(40));
            s.text(self.text_font, self.px(SIDE), cy - lh / 2, &name, left_c);
            if !right.is_empty() {
                s.text(self.text_font, w - self.px(SIDE) - rw, cy - lh / 2, &right, right_c);
            }
        }
    }

    /// Where the box and the Join button are in their row.
    fn ask_rects(&self, w: i32, top: i32) -> (RECT, RECT) {
        let (side, inset) = (self.px(SIDE), self.px(5));
        let (top, bottom) = (top + inset, top + self.px(ROW_H) - inset);
        let button = RECT { left: w - side - self.px(JOIN_W), top, right: w - side, bottom };
        (RECT { left: side, top, right: button.left - self.px(8), bottom }, button)
    }

    fn paint_ask(&self, s: &mut Surface, w: i32, top: i32) {
        let Some(a) = &self.flyout.ask else { return };
        let th = self.look;
        let (field, button) = self.ask_rects(w, top);
        let busy = self.wifi_joining.is_some();
        let lh = s.text_size(self.text_font, "Ag").1;
        let y = (field.top + field.bottom - lh) / 2;
        if a.net.lock.asks() {
            s.fill(field, blend(self.fill, th.fg, 0.10));
            let x = field.left + self.px(8);
            let dot = s.text_size(self.text_font, "\u{2022}").0.max(1);
            let shown = (a.secret.len() as i32).min((field.right - self.px(8) - x) / dot);
            if shown > 0 {
                s.text(self.text_font, x, y, &"\u{2022}".repeat(shown as usize), th.fg);
            } else {
                s.text(self.text_font, x + self.px(6), y, t!("Password"), th.fg_dim);
            }
            s.rect(x + shown * dot, y, self.px(1).max(1), lh, if busy { th.fg_dim } else { th.accent });
        } else {
            s.text(self.text_font, field.left, y, t!("Not encrypted"), th.fg_dim);
        }
        let ready = self.ask_ready(a);
        s.fill(button, blend(self.fill, th.fg, if ready { 0.20 } else { 0.08 }));
        s.text_centered(self.text_font, button, t!("Join"), if ready { th.fg } else { th.fg_dim });
    }

    /// Ask about a new network under its row, with the keyboard when it has
    /// a password.
    fn wifi_ask(&mut self, net: Seen) {
        let front = self.flyout.ask.take().map(|a| a.front).unwrap_or_else(|| hval(unsafe { GetForegroundWindow() }));
        let asks = net.lock.asks();
        self.flyout.ask = Some(Ask { net, secret: Secret::default(), note: None, front });
        if asks {
            self.wifi_take_keyboard();
        }
    }

    fn wifi_take_keyboard(&self) {
        unsafe {
            let _ = SetForegroundWindow(hwnd(self.flyout.hwnd));
        }
    }

    /// While it asks about a network: the window that had the keyboard.
    pub fn wifi_asked_from(&self) -> Option<isize> {
        self.flyout.ask.as_ref().map(|a| a.front)
    }

    /// While it asks, give the keyboard to this window afterwards. False if
    /// it doesn't ask.
    pub fn wifi_front(&mut self, front: isize) -> bool {
        let Some(a) = &mut self.flyout.ask else { return false };
        a.front = front;
        true
    }

    /// Stop asking: the password goes, and the keyboard goes back.
    fn wifi_ask_close(&mut self) {
        let typing = self.flyout.typing();
        let Some(a) = self.flyout.ask.take() else { return };
        if let Some(st) = self.wifi_held.take() {
            self.wifi_state = st;
        }
        if typing && a.front != 0 {
            unsafe {
                let _ = SetForegroundWindow(hwnd(a.front));
            }
        }
    }

    /// Another window took the keyboard.
    pub fn wifi_ask_left(&mut self) {
        if self.flyout.ask.as_ref().is_some_and(|a| a.net.lock.asks()) {
            self.wifi_ask_close();
            self.wifi_paint();
            self.flyout_check_close();
        }
    }

    /// With Wi-Fi off there is no network left to ask about.
    pub fn wifi_off_check(&mut self) {
        if self.flyout.ask.is_some() && self.radios.get(Which::Wifi) == Some(false) {
            self.wifi_ask_close();
            self.wifi_paint();
            self.flyout_check_close();
        }
    }

    /// The panel closes, or another opens in its place.
    pub fn wifi_panel_gone(&mut self) {
        self.wifi_ask_close();
        self.wifi_note = None;
        if let Some(w) = &self.wifi {
            w.send(Cmd::Watch(false));
        }
    }

    /// A character typed while the panel has the keyboard.
    pub fn wifi_key(&mut self, c: u16) {
        if !self.keys_type() {
            return;
        }
        const ENTER: u16 = 0x0D;
        const ESCAPE: u16 = 0x1B;
        const BACKSPACE: u16 = 0x08;
        const CTRL_BACKSPACE: u16 = 0x7F;
        const CTRL_V: u16 = 0x16;
        let busy = self.wifi_joining.is_some();
        let Some(a) = &mut self.flyout.ask else { return };
        match c {
            ESCAPE => self.wifi_ask_close(),
            _ if busy => return,
            ENTER => return self.wifi_join(),
            BACKSPACE => a.secret.pop(),
            CTRL_BACKSPACE => a.secret.clear(),
            CTRL_V => paste(&mut a.secret),
            _ => {
                if !a.secret.push(c) {
                    return;
                }
            }
        }
        if let Some(a) = &mut self.flyout.ask {
            a.note = None;
        }
        self.wifi_paint();
    }

    /// The Join button, or Enter.
    fn wifi_join(&mut self) {
        if self.wifi_joining.is_some() {
            return;
        }
        let Some(a) = &mut self.flyout.ask else { return };
        if a.net.lock.asks() && !a.secret.fits(a.net.lock) {
            let rule = if a.net.lock == Lock::Wep {
                t!("This password has 5, 10, 13 or 26 characters")
            } else {
                t!("A password has 8 to 63 characters")
            };
            a.note = Some(rule.into());
            return self.wifi_paint();
        }
        a.note = None;
        // The password itself goes to the worker, which hands it to Windows
        // and overwrites it; an empty one takes its place here.
        let new = New {
            ssid: a.net.ssid.clone(),
            raw: a.net.raw.clone(),
            lock: a.net.lock,
            secret: std::mem::take(&mut a.secret),
        };
        self.log.info(format!("Wi-Fi: joining {}", new.ssid));
        if let Some(w) = &self.wifi {
            self.wifi_joining = Some(new.ssid.clone());
            self.wifi_note = None;
            w.send(Cmd::Join(new));
        }
        self.wifi_paint();
    }

    /// The worker on how connecting to `name` ended.
    pub fn wifi_joined(&mut self, name: String, end: Result<(), Why>) {
        if self.wifi_joining.as_ref() == Some(&name) {
            self.wifi_joining = None;
        }
        let asked = self.flyout.ask.as_ref().is_some_and(|a| a.net.ssid == name);
        match end {
            Ok(()) => {
                self.log.info(format!("Wi-Fi: connected to {name}"));
                if asked {
                    self.wifi_ask_close();
                }
            }
            Err(why) => {
                self.log.info(format!("Wi-Fi: {name}: {}", why.words()));
                match &mut self.flyout.ask {
                    // Ask again in the same box.
                    Some(a) if asked && why.about_password() => a.note = Some(why.words().here()),
                    _ => {
                        if asked {
                            self.wifi_ask_close();
                        }
                        self.wifi_note = Some((name, why.words().here()));
                    }
                }
            }
        }
        self.wifi_paint();
    }

    pub fn wifi_update(&mut self, st: crate::wifi::State) {
        // The rows don't move under the box while it's open.
        if self.flyout.ask.is_some() {
            self.wifi_held = Some(st);
            return;
        }
        self.wifi_state = st;
        self.wifi_paint();
    }

    pub fn wifi_paint(&mut self) {
        if self.flyout.panel() == Some(Panel::Wifi) {
            self.paint_flyout();
        }
    }

    /// The network at `y` in the panel, for its menu.
    pub fn flyout_wifi_at(&self, y: i32) -> Option<Row> {
        if self.flyout.panel() != Some(Panel::Wifi) {
            return None;
        }
        match self.wifi_rows().get(self.wifi_row_at(y)?)? {
            WifiRow::Network(n) => Some(Row::InRange(*n)),
            WifiRow::Known(k) => Some(Row::Known(*k)),
            _ => None,
        }
    }

    pub fn wifi_forget(&mut self, profile: String) {
        self.log.info(format!("Wi-Fi: forgetting {profile}"));
        if let Some(w) = &self.wifi {
            w.send(Cmd::Forget(profile));
        }
    }

    fn wifi_connect(&mut self, profile: String, lock: Lock) {
        self.log.info(format!("Wi-Fi: connecting to {profile}"));
        if let Some(w) = &self.wifi {
            self.wifi_joining = Some(profile.clone());
            w.send(Cmd::Connect(profile, lock));
        }
    }

    /// Windows' page for what the PC is online through.
    pub fn net_page(&self) -> &'static str {
        let wifi = self.radios.get(Which::Wifi).is_some() || self.wifi_state.adapter;
        if wifi && self.net.is_none_or(|n| matches!(n.link, None | Some(Medium::Wifi))) {
            "ms-settings:network-wifi"
        } else {
            "ms-settings:network-status"
        }
    }

    /// A click on a row. A saved network connects (or, connected,
    /// disconnects); a new one is asked about under its row, or opens
    /// Windows' own network list if it takes more than a password.
    pub fn wifi_activate(&mut self, i: usize, x: i32) {
        let Some(row) = self.wifi_rows().get(i).cloned() else { return };
        if !matches!(row, WifiRow::Ask | WifiRow::Note(_)) {
            self.wifi_note = None;
        }
        let page = match row {
            WifiRow::Note(_) => return,
            WifiRow::Ask => {
                let w = self.panel_width();
                if x >= self.ask_rects(w, 0).1.left {
                    self.wifi_join();
                } else if self.flyout.ask.as_ref().is_some_and(|a| a.net.lock.asks()) {
                    self.wifi_take_keyboard();
                }
                return;
            }
            WifiRow::Power => {
                if let Some(r) = &self.radio_handle {
                    r.toggle(Which::Wifi);
                }
                None
            }
            WifiRow::Network(n) => {
                let Some(net) = self.wifi_state.networks.get(n).cloned() else { return };
                let asked = self.flyout.ask.as_ref().is_some_and(|a| a.net.ssid == net.ssid);
                if net.connected {
                    self.log.info(format!("Wi-Fi: disconnecting from {}", net.ssid));
                    if let Some(w) = &self.wifi {
                        w.send(Cmd::Disconnect);
                    }
                    None
                } else if let Some(p) = net.profile {
                    self.wifi_ask_close();
                    self.wifi_connect(p, net.lock);
                    None
                } else if asked {
                    self.wifi_ask_close();
                    None
                } else if net.lock != Lock::Other && crate::wifi::joinable(&net.ssid) {
                    self.wifi_ask(net);
                    None
                } else {
                    Some("ms-availablenetworks:")
                }
            }
            WifiRow::KnownHeader => {
                self.flyout.wifi_known_open = !self.flyout.wifi_known_open;
                None
            }
            WifiRow::Known(k) => {
                if let Some(p) = self.wifi_state.known.get(k).cloned() {
                    self.wifi_connect(p, Lock::Other);
                }
                None
            }
            WifiRow::Status | WifiRow::Settings => Some(self.net_page()),
        };
        match page {
            Some(p) => {
                self.close_panel();
                self.tasks.launch(p);
            }
            None => self.paint_flyout(),
        }
    }

    /// The box under a network with so many characters in it, for a picture.
    pub fn picture_ask(&mut self, name: Option<&str>, typed: u64, note: &str) {
        let net = self.wifi_state.networks.iter().find(|n| Some(n.ssid.as_str()) == name).cloned();
        self.flyout.ask = net.map(|net| {
            let mut secret = Secret::default();
            for _ in 0..typed {
                secret.push(b'x' as u16);
            }
            Ask { net, secret, note: (!note.is_empty()).then(|| note.to_string()), front: 0 }
        });
    }
}

/// Add the clipboard's text to a password, straight from where it lies.
fn paste(to: &mut Secret) {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        if let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if !p.is_null() {
                // SAFETY: locked, so it stays where it is until `GlobalUnlock`, and
                // `GlobalSize` is its length in bytes.
                let text = std::slice::from_raw_parts(p, GlobalSize(g) / 2);
                // To the end of the line: what follows it isn't the password.
                for &c in text.iter().take_while(|c| !matches!(**c, 0 | 10 | 13)) {
                    to.push(c);
                }
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
    }
}
