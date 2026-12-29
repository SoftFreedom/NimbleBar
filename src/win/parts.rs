//! The bar's parts (`crate::parts`), for the keyboard and for screen
//! readers. Their places are the ones the drawing and the mouse go by
//! (`App::items`). The panels' are in `flyout/parts.rs`.

use super::app::{App, Kind, LightSlider};
use super::flyout::parts::{apart, joined, switch, tray_part};
use super::flyout::Panel;
use super::radios::Which;
use super::tray::Area;
use crate::ha::Power;
use crate::parts::{id, Part, Role};
use crate::progress::State;
use windows::Win32::Foundation::RECT;

/// What Tab goes past as one: the apps, the tray's icons, the output
/// devices, and the network, volume and the rest of the system's buttons.
const APPS: u32 = 1;
const TRAY: u32 = 2;
const OUTPUTS: u32 = 3;
const SYSTEM: u32 = 4;

impl App {
    /// The parts of the bar, in their order along it.
    pub fn bar_parts(&self) -> Vec<(Kind, Part)> {
        let edge = self.edge();
        let mut v: Vec<(Kind, Part)> = self.items.iter().map(|it| (it.kind, self.bar_part(it.kind, it.rect))).collect();
        v.sort_by_key(|(_, p)| edge.span(p.rect).0);
        apart(v.iter_mut().map(|(_, p)| p));
        v
    }

    /// The panel a part of the bar has, if any, however it's opened.
    pub fn panel_of(&self, k: Kind) -> Option<Panel> {
        match k {
            Kind::Clock => Some(Panel::Calendar),
            Kind::QuickSettings => Some(Panel::Quick),
            Kind::TrayChevron => Some(Panel::Overflow),
            Kind::TrayGroup(g) => Some(Panel::TrayGroup(g)),
            Kind::More => Some(Panel::Apps),
            Kind::Bluetooth => Some(Panel::Bluetooth),
            Kind::Volume => Some(Panel::Volume),
            Kind::PcBattery => Some(Panel::PcBattery),
            Kind::Wifi => Some(Panel::Wifi),
            // Only AirPods have more to say than the bar does (left, right,
            // case); a mouse's or phone's number is enough.
            Kind::Battery(i) => {
                let low = crate::battery::low(&self.batteries, self.cfg.battery_threshold);
                low.get(i)
                    .is_some_and(|b| matches!(b.kind, crate::battery::Kind::Earbuds | crate::battery::Kind::Case))
                    .then_some(Panel::Battery(i))
            }
            Kind::Task(i) => (self.cfg.previews && !self.tasks.windows_of(i).is_empty()).then_some(Panel::Preview(i)),
            Kind::Ha(i) => self.buttons.get(i).is_some_and(|b| b.cfg.sliders.is_some()).then_some(Panel::Light(i)),
            _ => None,
        }
    }

    fn bar_part(&self, k: Kind, at: RECT) -> Part {
        let button = |key: &str, name: &str| Part::new(id("bar", key), at, Role::Button, name);
        let part = match k {
            Kind::Start => button("start", t!("Start")),
            Kind::TaskView => button("taskview", t!("Task view")),
            Kind::Task(i) => {
                Part::new(id("app", self.tasks.slot_key(i).unwrap_or_default()), at, Role::Button, self.app_words(i))
                    .group(APPS)
            }
            Kind::Sep(j) => {
                let (key, divider) = self.seps.get(j).cloned().unwrap_or_default();
                Part::new(id("sep", key), at, Role::Separator, if divider { t!("Divider") } else { t!("Spacer") })
                    .group(APPS)
            }
            Kind::More => button("more", t!("More apps")).group(APPS),
            Kind::Ha(i) => self.ha_part(i, at),
            Kind::HaSetup => button("ha", t!("Set up smart home")),
            Kind::Slider(which) => {
                let name = if which == LightSlider::Brightness {
                    t!("Light brightness")
                } else {
                    t!("Light colour temperature")
                };
                Part::new(id("bar", name), at, Role::Slider, name).percent(self.light_value(which), 5.0)
            }
            Kind::Tray(i) => tray_part(Area::Bar, i, at).group(TRAY),
            Kind::TrayChevron => button("chevron", t!("Show hidden icons")).group(TRAY),
            Kind::TrayGroup(g) => {
                let name = super::tray::groups().get(g).map(|g| g.0.clone()).unwrap_or_default();
                Part::new(id("traygroup", &name), at, Role::Button, joined(&name, t!("tray icons"))).group(TRAY)
            }
            Kind::Wifi => button("wifi", &self.net_words()).group(SYSTEM),
            Kind::Bluetooth => {
                let on = match self.radios.get(Which::Bluetooth) {
                    Some(true) => t!("on"),
                    Some(false) => t!("off"),
                    None => "",
                };
                let with: Vec<&str> = self.bt_devices.iter().filter(|d| d.connected).map(|d| d.name.as_str()).collect();
                button("bluetooth", &joined(&joined(t!("Bluetooth"), on), &with.join(", "))).group(SYSTEM)
            }
            Kind::Battery(i) => {
                let low = crate::battery::low(&self.batteries, self.cfg.battery_threshold);
                let Some(b) = low.get(i) else { return button("battery", t!("Battery")) };
                let words = joined(
                    &tf!("{name} battery, {level}%", name = b.name, level = b.level),
                    if b.charging { t!("charging") } else { "" },
                );
                Part::new(id("battery", &b.name), at, Role::Button, words)
            }
            Kind::PcBattery => {
                button("pcbattery", &joined(t!("Battery"), &self.pc_power.map(|p| p.text()).unwrap_or_default()))
                    .group(SYSTEM)
            }
            Kind::Volume => button("volume", &self.master_words()).group(SYSTEM),
            Kind::VolBar => {
                let m = self.mixer.master();
                let name = joined(t!("Volume"), if m.is_some_and(|m| m.muted) { t!("muted") } else { "" });
                Part::new(id("bar", "volbar"), at, Role::Slider, name).percent(m.map(|m| m.volume), 2.0)
            }
            Kind::Clock => {
                let line = |s: &[crate::clock::Seg]| {
                    s.iter().map(|g| g.text.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
                };
                let (time, date) = self.clock_text();
                button("clock", &joined(&line(&time), &line(&date)))
            }
            Kind::ShowDesktop => button("desktop", t!("Show desktop")),
            Kind::Keyboard => button("keyboard", t!("Touch keyboard")),
            Kind::Media(n) => {
                let (name, on) = self.media_words(n as usize);
                let title = self
                    .now_playing
                    .as_ref()
                    .filter(|_| n == 1)
                    .map(|p| joined(&p.title, &p.artist))
                    .unwrap_or_default();
                Part::new(id("media", n), at, Role::Button, joined(name, &title)).off(!on)
            }
            Kind::Output(n) => {
                let Some((t, _)) = self.switcher().get(n).copied() else { return button("output", "") };
                Part::new(id("output", self.out_name(t)), at, Role::Radio, self.out_words(t))
                    .chosen(self.out_default(t))
                    .group(OUTPUTS)
            }
            Kind::Notifications => button("notifications", t!("Notifications")),
            Kind::Lang => {
                let (a, b) = self.lang.clone().unwrap_or_default();
                button("lang", &joined(t!("Keyboard language"), &format!("{a} {b}")))
            }
            Kind::Camera => button("camera", t!("Camera in use")),
            Kind::Mic => button("mic", t!("Microphone in use")),
            Kind::Airplane => {
                switch(id("bar", "airplane"), at, t!("Airplane mode"), Some(self.airplane())).group(SYSTEM)
            }
            // Without a known state these open Windows' page.
            Kind::NightLight | Kind::Focus => {
                let (name, on) = if k == Kind::NightLight {
                    (t!("Night light"), self.quiet.night_light)
                } else {
                    (t!("Do not disturb"), self.quiet.do_not_disturb)
                };
                let p = button(name, name).group(SYSTEM);
                if let Some(on) = on {
                    p.on(on)
                } else {
                    p
                }
            }
            Kind::QuickSettings => button("quick", t!("Quick settings")).group(SYSTEM),
            Kind::Update => button("update", t!("A new version of NimbleBar is out")),
            Kind::Live(n) => {
                let words = self.cfg.live_icons.get(n).map(|l| {
                    let values: Vec<String> = l.names().iter().filter_map(|n| self.live_reading(n)).collect();
                    joined(&l.name, &values.join(", "))
                });
                Part::new(id("live", n), at, Role::Text, words.unwrap_or_default())
            }
        };
        let open = (self.flyout.panel(), self.flyout.host());
        part.expanded(self.panel_of(k).map(|p| open == (Some(p), None)))
    }

    /// What the PC is online through, and the Wi-Fi network's name.
    fn net_words(&self) -> String {
        let Some(n) = self.net else { return t!("Wi-Fi").into() };
        let on = self.wifi_state.networks.iter().find(|w| w.connected && n.link == Some(crate::net::Medium::Wifi));
        joined(&joined(n.name(), on.map_or("", |w| &w.ssid)), n.words())
    }

    fn ha_part(&self, i: usize, at: RECT) -> Part {
        let Some(b) = self.buttons.get(i).map(|b| &b.cfg) else { return Part::default() };
        let key = Self::light_key(b);
        let name = b.label.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| key.clone());
        let p = Part::new(id("ha", key), at, Role::Button, &name[..]);
        match self.ha_power(&b.entity) {
            _ if b.scene => p,
            Power::On => p.on(true),
            Power::Off => p.on(false),
            Power::Unknown => Part { name: joined(&name, t!("unavailable")), ..p },
        }
    }

    /// An app's button in words: its name, how many windows, and what it
    /// put on the button. What a badge means is known only to the app and
    /// Explorer.
    pub fn app_words(&self, i: usize) -> String {
        let mut s = self.tasks.title(i);
        let b = self.tasks.button(i);
        match self.tasks.windows_of(i).len() {
            0 if b.running => s += t!(", running"),
            0 => {}
            1 => s += t!(", 1 window"),
            n => s += &tf!(", {n} windows", n = n),
        }
        if b.active {
            s += t!(", in front");
        }
        if b.flashing {
            s += t!(", needs attention");
        }
        let e = self.tasks.extras(i);
        if self.cfg.app_badges {
            let done = e.progress.done;
            match e.progress.state {
                State::None => {}
                State::Busy => s += t!(", busy"),
                State::Normal => s += &tf!(", {done}% done", done = done),
                State::Paused => s += &tf!(", paused at {done}%", done = done),
                State::Error => s += &tf!(", error at {done}%", done = done),
            }
            if !e.badge.is_invalid() {
                s += t!(", has a badge");
            }
        }
        if self.cfg.playing_indicator && self.app_playing(i) {
            s += t!(", playing sound");
        }
        s
    }
}
