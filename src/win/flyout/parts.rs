//! The open panel's parts (`crate::parts`), for the keyboard and for screen
//! readers, and what they do. Their places come from the functions the
//! drawing and the mouse use, and most are pressed as the mouse would, at
//! their middle.

use super::*;
use crate::parts::{id, Part, Role, Value};
use crate::win::audio;

/// How a part of a panel is worked, where that isn't a press at its middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Press,
    /// Only to be read.
    Read,
    /// The volume of a row.
    Volume(usize),
    /// A light's brightness (0) or colour temperature (1).
    Light(usize),
    Tray(Area, usize),
    /// An app behind the "more" button, by its place there and its button.
    App(usize, usize),
}

pub type Parts = Vec<(Work, Part)>;

/// What a panel is called.
pub fn title(p: Panel) -> &'static str {
    match p {
        Panel::Volume => t!("Volume"),
        Panel::Overflow | Panel::TrayGroup(_) => t!("Tray icons"),
        Panel::Bluetooth => t!("Bluetooth"),
        Panel::Calendar => t!("Calendar"),
        Panel::Light(_) => t!("Light"),
        Panel::Preview(_) => t!("Windows~the open windows of an app"),
        Panel::Apps => t!("More apps"),
        Panel::Battery(_) | Panel::PcBattery => t!("Battery"),
        Panel::Wifi => t!("Network"),
        Panel::Quick => t!("Quick settings"),
    }
}

/// Two parts of one row's text as one name.
pub fn joined(a: &str, b: &str) -> String {
    match (a.trim(), b.trim()) {
        (a, "") => a.to_string(),
        ("", b) => b.to_string(),
        (a, b) => format!("{a}, {b}"),
    }
}

/// A switch, or without a known state a button that can't be used.
pub fn switch(id: u32, at: RECT, name: &str, on: Option<bool>) -> Part {
    match on {
        Some(on) => Part::new(id, at, Role::Button, name).on(on),
        None => Part::new(id, at, Role::Button, joined(name, t!("unavailable"))).off(true),
    }
}

/// Tray icon `i` of `area`.
pub fn tray_part(area: Area, i: usize, at: RECT) -> Part {
    let key = tray::key(area, i).unwrap_or_default();
    let tip =
        tray::full_tip(area, i).split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", ");
    let app = || {
        key.rsplit_once('|')
            .map(|(exe, _)| crate::identity::title(exe))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| t!("Tray icon").into())
    };
    let name = if tip.is_empty() { app() } else { tip };
    Part::new(id("tray", key), at, Role::Button, name)
}

/// Give parts with the same id ones of their own: two icons of one app, two
/// devices of one name.
pub fn apart<'a>(parts: impl Iterator<Item = &'a mut Part>) {
    let mut seen = std::collections::HashSet::new();
    for p in parts {
        while !seen.insert(p.id) {
            p.id = id("again", p.id);
        }
    }
}

impl App {
    /// Row `n` of a panel that is a list of rows.
    fn list_row(&self, n: usize, high: i32) -> RECT {
        let top = self.px(PAD) + n as i32 * self.px(high);
        RECT { left: 0, top, right: self.panel_width(), bottom: top + self.px(high) }
    }

    pub fn panel_parts(&self) -> Parts {
        let Some(p) = self.flyout.open else { return Vec::new() };
        let mut v = match p {
            Panel::Volume => self.volume_parts(),
            Panel::Overflow | Panel::TrayGroup(_) => self.icon_parts(),
            Panel::Bluetooth => self.bluetooth_parts(),
            Panel::Calendar => self.calendar_parts(),
            Panel::Light(_) => self.light_parts(),
            Panel::Preview(_) => self.preview_parts(),
            Panel::Apps => self.more_parts(),
            Panel::Battery(i) => self.battery_parts(i),
            Panel::PcBattery => self.pc_battery_parts(),
            Panel::Wifi => self.wifi_parts(),
            Panel::Quick => self.quick_parts(),
        };
        apart(v.iter_mut().map(|(_, p)| p));
        v
    }

    fn volume_parts(&self) -> Parts {
        let mut v = Vec::new();
        for (i, row) in self.vol_rows().iter().enumerate() {
            let (r, _) = self.vol_track(i);
            let at = self.px(NAME_W);
            let level = self.flyout.drag.as_ref().filter(|(k, _)| *k == row.key).map_or(row.volume, |d| d.1);
            v.push((
                Work::Press,
                Part::new(
                    id("mute", &row.key),
                    RECT { right: at, ..r },
                    Role::Button,
                    tf!("Mute {name}", name = row.name),
                )
                .on(row.muted),
            ));
            let name = joined(&tf!("{name} volume", name = row.name), if row.muted { t!("muted") } else { "" });
            v.push((
                Work::Volume(i),
                Part::new(id("volume", &row.key), RECT { left: at, ..r }, Role::Slider, name).percent(Some(level), 2.0),
            ));
            if let Some(r) = self.vol_head().filter(|_| i == 0) {
                v.push((
                    Work::Press,
                    Part::new(id("volume", "apps"), r, Role::Button, t!("Apps"))
                        .expanded(Some(!self.cfg.volume_folded)),
                ));
            }
        }
        if v.is_empty() {
            v.push((
                Work::Read,
                Part::new(id("text", "none"), self.list_row(0, ROW_H), Role::Text, t!("No audio device")),
            ));
        }
        for (t, _, r) in self.output_rects() {
            let p = Part::new(id("output", self.out_name(t)), r, Role::Radio, self.out_words(t));
            v.push((Work::Press, p.chosen(self.out_default(t)).group(1)));
        }
        if let (Some((row, b)), Some(np)) = (self.media_rects(), &self.now_playing) {
            v.push((
                Work::Read,
                Part::new(
                    id("text", "playing"),
                    RECT { right: b[0].left, ..row },
                    Role::Text,
                    joined(&np.title, &np.artist),
                ),
            ));
            for (n, r) in b.into_iter().enumerate() {
                let (name, on) = self.media_words(n);
                v.push((Work::Press, Part::new(id("media", n), r, Role::Button, name).off(!on)));
            }
        }
        v
    }

    fn icon_parts(&self) -> Parts {
        let area = self.tray_area().unwrap_or(Area::Overflow);
        if self.flyout.cells.is_empty() {
            let r = self.flyout.rect;
            let all = RECT { left: 0, top: 0, right: r.right - r.left, bottom: r.bottom - r.top };
            return vec![(Work::Read, Part::new(id("text", "none"), all, Role::Text, t!("No icons here")))];
        }
        self.flyout
            .cells
            .iter()
            .enumerate()
            .map(|(i, r)| (Work::Tray(area, i), tray_part(area, i, *r).group(1)))
            .collect()
    }

    fn bluetooth_parts(&self) -> Parts {
        let part = |(n, row): (usize, &BtRow)| {
            let (name, _, _, _) = self.bt_words(*row);
            let at = self.list_row(n, ROW_H);
            let p = match row {
                BtRow::Power => switch(id("bt", "power"), at, &name, self.radios.get(radios::Which::Bluetooth)),
                BtRow::Device(d) => Part::new(id("bt", &self.bt_devices[*d].id), at, Role::Button, name)
                    .on(self.bt_devices[*d].connected),
                BtRow::Pair | BtRow::Settings => Part::new(id("bt", &name), at, Role::Button, name),
            };
            (Work::Press, p)
        };
        self.bt_rows().iter().enumerate().map(part).collect()
    }

    fn quick_parts(&self) -> Parts {
        let part = |(n, row): (usize, &QuickRow)| {
            let (name, state, on) = self.quick_words(*row);
            let at = self.list_row(n, ROW_H);
            let p = if self.quick_switches(*row) {
                switch(id("quick", name), at, name, Some(on))
            } else {
                Part::new(id("quick", name), at, Role::Button, joined(name, state))
            };
            (Work::Press, p)
        };
        self.quick_rows().iter().enumerate().map(part).collect()
    }

    fn light_parts(&self) -> Parts {
        let part = |(col, name): (usize, &str)| {
            let v = self.panel_light_value(col);
            let mut p = Part::new(id("light", col), self.light_column(col).0, Role::Slider, name).percent(v, 5.0);
            if let Value::Range { text, .. } = &mut p.value {
                *text = self.light_words(col, v);
            }
            (Work::Light(col), p)
        };
        [t!("Brightness"), t!("Colour temperature")].into_iter().enumerate().map(part).collect()
    }

    fn preview_parts(&self) -> Parts {
        let mut v = Vec::new();
        for t in &self.flyout.thumbs {
            v.push((
                Work::Press,
                Part::new(
                    id("window", t.win),
                    t.cell,
                    Role::Button,
                    if t.title.is_empty() { t!("Window") } else { &t.title },
                ),
            ));
            if t.close.bottom > t.close.top {
                v.push((
                    Work::Press,
                    Part::new(id("close", t.win), t.close, Role::Button, tf!("Close {title}", title = t.title)),
                ));
            }
            for (n, ((b, _), r)) in self.tasks.tools(t.win).into_iter().zip(&t.tools).enumerate() {
                let name = if b.tip.is_empty() { tf!("Button {n}", n = n + 1) } else { b.tip.clone() };
                v.push((
                    if b.works() { Work::Press } else { Work::Read },
                    Part::new(id("tool", format!("{}:{}", t.win, b.id)), *r, Role::Button, name).off(!b.works()),
                ));
            }
        }
        v
    }

    fn more_parts(&self) -> Parts {
        let open = self.apps_preview().map(|(i, _)| i);
        let app = |(n, (i, r)): (usize, (usize, RECT))| {
            let has = self.cfg.previews && !self.tasks.windows_of(i).is_empty();
            let p =
                Part::new(id("app", self.tasks.slot_key(i).unwrap_or_default()), r, Role::Button, self.app_words(i));
            (Work::App(n, i), p.expanded(has.then_some(open == Some(i))))
        };
        let mut v: Parts = self.apps_cells().into_iter().enumerate().map(app).collect();
        v.extend(self.preview_parts());
        v
    }

    fn battery_parts(&self, i: usize) -> Parts {
        let title = Part::new(
            id("battery", "title"),
            self.list_row(0, BATT_ROW),
            Role::Button,
            joined(&self.battery_title(i), t!("Bluetooth settings")),
        );
        let line = |(n, (label, value, _)): (usize, &(String, String, bool))| {
            (Work::Read, Part::new(id("text", label), self.list_row(n + 1, BATT_ROW), Role::Text, joined(label, value)))
        };
        let mut v = vec![(Work::Press, title)];
        v.extend(self.battery_lines(i).iter().enumerate().map(line));
        v
    }

    fn pc_battery_parts(&self) -> Parts {
        let text = self.pc_power.map(|p| p.text()).unwrap_or_default();
        let lines = RECT { bottom: self.list_row(1, BATT_ROW).bottom, ..self.list_row(0, BATT_ROW) };
        vec![
            (Work::Read, Part::new(id("text", "battery"), lines, Role::Text, joined(t!("Battery"), &text))),
            (
                Work::Press,
                Part::new(
                    id("battery", "page"),
                    self.list_row(2, BATT_ROW),
                    Role::Button,
                    t!("Power & battery settings"),
                ),
            ),
        ]
    }

    fn calendar_parts(&self) -> Parts {
        use crate::calendar;
        let (ty, tm, td) = Self::cal_today();
        let (y, m) = calendar::add_months(ty, tm, self.flyout.cal_offset);
        let region = crate::win::locale::Region::user();
        let (prev, next, foot) = self.cal_controls();
        let press = |key: &str, r: RECT, name: &str| (Work::Press, Part::new(id("cal", key), r, Role::Button, name));
        let head = RECT { left: self.px(PAD), right: prev.left, ..prev };
        let mut v = vec![
            (Work::Read, Part::new(id("cal", "month"), head, Role::Text, region.month(y, m))),
            press("prev", prev, t!("Previous month")),
            press("next", next, t!("Next month")),
        ];
        for (row, week) in calendar::grid(y, m, crate::win::locale::Region::users_first_day()).iter().enumerate() {
            for (col, day) in week.iter().enumerate() {
                let Some(day) = day else { continue };
                let today = (y, m, *day) == (ty, tm, td);
                let name = joined(&region.day(y, m, *day), if today { t!("today") } else { "" });
                let p = Part::new(id("day", *day), self.cal_day(row, col), Role::Row, name).group(1);
                v.push((Work::Read, if today { p.chosen(true) } else { p }));
            }
        }
        v.push(press("foot", foot, t!("Date and time settings")));
        v
    }

    /// Set a slider of the panel, `v` from 0 to 1.
    pub fn panel_set(&mut self, work: Work, v: f64) {
        match work {
            Work::Volume(i) => {
                let Some(key) = self.vol_rows().get(i).map(|r| r.key.clone()) else { return };
                let Some(row) = self.mixer.rows.iter_mut().find(|r| r.key == key) else { return };
                // Shown at once; Windows' own report follows.
                row.volume = v;
                if let Some(a) = &self.audio {
                    a.set(&row.key, v);
                }
                self.paint_flyout();
            }
            Work::Light(col) => self.panel_light_send(col, v, true),
            _ => {}
        }
    }

    /// The keyboard came to an app in the "more" panel: its windows show, as
    /// when the pointer rests on it.
    pub fn more_reached(&mut self, n: usize) {
        self.flyout.cell_hover = Some(n);
        if self.cfg.previews {
            self.apps_preview_due();
        }
    }

    /// Earlier or later months, if the calendar is open.
    pub fn cal_turn(&mut self, by: i32) -> bool {
        let yes = self.flyout.open == Some(Panel::Calendar);
        if yes {
            self.flyout.cal_offset += by;
            self.paint_flyout();
        }
        yes
    }

    /// The panel on the screen, while one is open.
    pub fn panel_rect(&self) -> Option<RECT> {
        self.flyout.open.map(|_| self.flyout.rect)
    }

    /// A device of the output switcher, in words.
    pub fn out_words(&self, t: OutTarget) -> String {
        let name = self.out_name(t);
        match t {
            OutTarget::Paired(_) if self.out_connecting(t) => tf!("Connecting to {name}...", name = name),
            OutTarget::Paired(_) => tf!("{name}: connect and switch", name = name),
            OutTarget::Output(_) => name,
        }
    }

    /// Previous (0), play or pause, next (2): its name, and whether it can
    /// be used.
    pub fn media_words(&self, n: usize) -> (&'static str, bool) {
        let np = self.now_playing.as_ref();
        match n {
            0 => (t!("Previous track"), np.is_some_and(|p| p.can_prev)),
            1 => (if np.is_some_and(|p| p.playing) { t!("Pause") } else { t!("Play") }, true),
            _ => (t!("Next track"), np.is_some_and(|p| p.can_next)),
        }
    }

    /// The master volume, in words.
    pub fn master_words(&self) -> String {
        match self.mixer.rows.iter().find(|r| r.key == audio::MASTER) {
            Some(m) => {
                joined(&tf!("Volume {n}%", n = (m.volume * 100.0).round()), if m.muted { t!("muted") } else { "" })
            }
            None => t!("Volume, no audio device").into(),
        }
    }
}
