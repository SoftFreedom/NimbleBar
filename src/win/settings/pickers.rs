//! What the settings window lets you choose instead of type: a picture from
//! the `icons` folder, a smart home device, the apps to group, the battery
//! devices to show, and the bar menu's own items.
//!
//! What's here acts on the window through `with_win`, like the rest of
//! `settings.rs`; menus and file dialogs run with the state released.

use super::*;
use crate::airpods::ShowCase;
use crate::battery::{CASE, PHONE, PODS};
use crate::entity_pick::{self, Choice, Slot};
use crate::icon_folder::{is_picture, key, stem};
use crate::menu_items::{MenuItem, Run};
use crate::win::{icon_folder, icons, image, menu, with_app};

/// The width of a chip's x, in DIP.
pub(super) const CHIP_X: i32 = 28;
/// How many devices a list shows before asking for more of the name.
const PICK_ROWS: usize = 8;
/// The icon chooser: pictures across, a tile's height, and how many show
/// (each keeps a small copy in memory while the window is open).
const ACROSS: usize = 8;
const TILE_H: i32 = 78;
const THUMB: i32 = 40;
const MAX_TILES: usize = 240;
/// Thumbnails kept before starting over.
const MAX_THUMBS: usize = 600;

/// Lists of apps: the Grouping section's, and the volume panel's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppList {
    Never,
    Always,
    /// Different apps on one button; each entry is a group.
    Together,
    /// Left out of the volume panel.
    VolumeHidden,
}

/// What the lists here are in the middle of.
#[derive(Default)]
pub(super) struct Picking {
    /// The box a device list is open under, and whether its text was typed
    /// since (then it narrows the list).
    open: Option<(Field, bool)>,
    /// The devices listed there now.
    pub rows: Vec<Choice>,
    /// Home Assistant's devices, and the address and typed token they were
    /// asked for with.
    ha: Vec<Choice>,
    ha_from: Option<(String, String)>,
    ha_loading: bool,
    ha_error: String,
    /// The menu item being edited.
    pub item: Option<usize>,
    /// The battery device being renamed, by its own name.
    renaming: Option<String>,
    /// The icon maker was opened from the chooser: Back goes there.
    from_chooser: bool,
}

impl Picking {
    pub fn is_renaming(&self, device: &str) -> bool {
        self.renaming.as_deref() == Some(device)
    }

    /// The icon maker was opened by itself.
    pub fn opened_alone(&mut self) {
        self.from_chooser = false;
    }

    /// Nothing open or chosen: the form's settings were replaced.
    pub fn close(&mut self) {
        self.open = None;
        self.item = None;
        self.renaming = None;
    }
}

/// `steam.exe` as people know it: `Steam`.
fn app_label(exe: &str) -> String {
    let s = stem(exe);
    s.chars().next().map(|c| c.to_uppercase().collect::<String>() + &s[c.len_utf8()..]).unwrap_or_default()
}

/// What a box chooses from the smart home, if it does.
pub(super) fn slot_of(f: Field) -> Option<Slot> {
    match f {
        Field::Entity => Some(Slot::Button),
        Field::Sliders | Field::MainLight => Some(Slot::Light),
        Field::PhoneBattery => Some(Slot::PhoneBattery),
        Field::PhoneHome => Some(Slot::PhoneHome),
        _ => None,
    }
}

impl Form {
    /// The text boxes of this file.
    pub(super) fn picker_text(&self, f: Field) -> String {
        if f == Field::BatteryName {
            let Some(d) = &self.pick.renaming else { return String::new() };
            return self.e.battery_own.name_of(d).to_string();
        }
        let Some(m) = self.pick.item.and_then(|i| self.e.commands.get(i)) else { return String::new() };
        match (f, &m.run) {
            (Field::ItemName, _) => m.name.clone(),
            (Field::ItemOpens, _) => m.does().to_string(),
            (_, Run::Open(_, options)) => options.clone(),
            _ => String::new(),
        }
    }

    pub(super) fn picker_set(&mut self, f: Field, v: String) {
        if f == Field::BatteryName {
            if let Some(d) = &self.pick.renaming {
                self.e.battery_own.rename(d, &v);
            }
            return;
        }
        let Some(m) = self.pick.item.and_then(|i| self.e.commands.get_mut(i)) else { return };
        match (f, &mut m.run) {
            (Field::ItemName, _) => m.name = v,
            (Field::ItemOpens, Run::Open(what, _)) => *what = v,
            (Field::ItemOpens, Run::Command(line)) => *line = v,
            (_, Run::Open(_, options)) => *options = v,
            _ => {}
        }
    }

    /// Every device there is to choose: the Hue bridge's, then Home
    /// Assistant's.
    fn choices(&self) -> Vec<Choice> {
        let hue = self.hue_list.iter().map(|(entity, name, kind)| Choice {
            entity: entity.clone(),
            name: name.clone(),
            kind: kind.to_string(),
        });
        hue.chain(self.pick.ha.iter().cloned()).collect()
    }

    fn group_list(&mut self, l: AppList) -> Option<&mut Vec<String>> {
        match l {
            AppList::Never => Some(&mut self.e.never_group),
            AppList::Always => Some(&mut self.e.always_group),
            AppList::VolumeHidden => Some(&mut self.e.volume_hidden),
            AppList::Together => None,
        }
    }
}

// ------------------------------------------------------------- layout

impl Win {
    pub(super) fn read_pictures(&mut self) {
        if let Some(v) = with_app(|a| a.pictures()) {
            self.pictures = v;
        }
    }

    /// Ask for the thumbnails the page shows and doesn't have yet.
    pub(super) fn load_thumbs(&mut self) {
        if self.thumbs.len() > MAX_THUMBS {
            self.thumbs.clear();
        }
        let shown = self.items.iter().filter_map(|it| match it.d {
            Draw::Picture(i) | Draw::PictureTile(i) => self.pictures.get(i),
            _ => None,
        });
        let new: Vec<String> = shown.filter(|p| !self.thumbs.contains_key(*p)).cloned().collect();
        if new.is_empty() {
            return;
        }
        self.thumbs.extend(new.iter().map(|p| (p.clone(), None)));
        image::thumbs(new, self.p(THUMB) as usize, |path, px| {
            ui_later(move || {
                with_win(|w| {
                    w.thumbs.insert(path, px);
                    w.invalidate();
                });
            });
        });
    }

    pub(super) fn read_batteries(&mut self) {
        let seen = with_app(|a| a.battery_seen.iter().map(|r| (r.name.clone(), Some(r.level))).collect::<Vec<_>>())
            .unwrap_or_default();
        let e = &self.form.e;
        let own = &e.battery_own;
        let case = format!("{PODS}{CASE}");
        let mut rows: Vec<(String, Option<u8>)> = seen;
        // Ones set up here and not around now can still be changed back.
        // AirPods are listened for only once they're shown, so their row is
        // there from the start.
        let mut set_up: Vec<&str> = vec![PODS];
        if e.smart_home && !e.phone_battery.trim().is_empty() {
            set_up.push(PHONE);
        }
        if e.airpods_case == ShowCase::Icon && self.form.toggle(Tog::AirPods) {
            set_up.push(&case);
        } else {
            rows.retain(|(n, _)| *n != case);
        }
        set_up.extend(
            own.hide
                .iter()
                .chain(own.names.iter().map(|(n, _)| n))
                .chain(own.below.iter().map(|(n, _)| n))
                .map(String::as_str)
                .filter(|n| *n != case),
        );
        for n in set_up {
            if !rows.iter().any(|(r, _)| r.eq_ignore_ascii_case(n)) {
                rows.push((n.to_string(), None));
            }
        }
        rows.sort_by_key(|(n, _)| n.to_lowercase());
        self.bat_rows = rows;
    }

    /// Whether battery device `name` is on the bar when its level is right.
    pub(super) fn battery_shown(&self, name: &str) -> bool {
        if name.eq_ignore_ascii_case(PODS) {
            self.form.toggle(Tog::AirPods)
        } else {
            !self.form.e.battery_own.hidden(name)
        }
    }

    /// A battery device's row: its name, the percent it shows below, Rename,
    /// and Shown or Hidden.
    pub(super) fn battery_parts(&self, r: RECT) -> (RECT, RECT, RECT, RECT) {
        let (h, w, wide) = (self.p(28), self.p(82), self.p(116));
        let y = r.top + (r.bottom - r.top - h) / 2;
        let show = rect(r.right - self.p(8) - w, y, w, h);
        let rename = rect(show.left - self.p(8) - wide, y, wide, h);
        let below = rect(rename.left - self.p(8) - wide, y, wide, h);
        let x = r.left + self.p(14);
        (rect(x, y, (below.left - self.p(104) - x).min(self.p(330)), h), below, rename, show)
    }

    /// The percent a device shows below, in words; `None` is the default's.
    pub(super) fn below_words(&self, device: Option<&str>) -> String {
        let own = &self.form.e.battery_own;
        match device.map_or(Some(self.form.e.battery_threshold), |d| own.below(d)) {
            Some(n) => percent_words(n),
            None => t!("Default").into(),
        }
    }

    /// The icon chooser.
    pub(super) fn layout_chooser(&self, l: &mut L) {
        let Some(m) = &self.form.maker else { return };
        l.section(&tf!(
            "An icon for {name}",
            name = if m.target.name.is_empty() { t!("this tray app") } else { &m.target.name }
        ));
        let n = self.pictures.len().min(MAX_TILES);
        let gap = l.p(8);
        let w = (l.cw - gap * (ACROSS as i32 - 1)) / ACROSS as i32;
        let th = l.p(TILE_H);
        for i in 0..n {
            let (c, r) = ((i % ACROSS) as i32, (i / ACROSS) as i32);
            l.push(rect(c * (w + gap), l.y + r * (th + gap), w, th), Draw::PictureTile(i));
        }
        l.y += n.div_ceil(ACROSS) as i32 * (th + gap);
        if n > 0 {
            l.y += l.p(4);
        }
        l.note(
            &match self.pictures.len() {
                0 => t!("Your icons folder has no pictures yet. Drop some in and they show here at once.").to_string(),
                all if all > n => tf!(
                    "The first {n} of the {all} pictures in your icons folder. Choose a file reaches the rest.",
                    n = n,
                    all = all
                ),
                _ => t!("Pictures in your icons folder. Drop more in and they show here at once.").to_string(),
            },
            0,
        );
        let mut x = 0;
        for (a, t) in [
            (Act::OpenIcons, t!("Open the icons folder")),
            (Act::PictureFile, t!("Choose a file...")),
            (Act::MakeIcon, t!("Make an icon...")),
            (Act::MakerOwn, t!("Use the app's own icon")),
        ] {
            let bw = l.button_w(t);
            if x > 0 && x + bw > l.cw {
                x = 0;
                l.next_row();
            }
            l.push(rect(x, l.y, bw, l.p(CTRL_H)), Draw::Button(a, t));
            x += bw + l.p(10);
        }
        l.next_row();
        if m.app.is_none() && m.target.which.is_some() && m.target.copies > 1 {
            l.section(t!("Which icons"));
            l.push(rect(0, l.y, l.p(420).min(l.cw), l.p(CTRL_H)), Draw::MakerScope);
            l.next_row();
        }
    }

    /// A smart home button's own pictures, above the built-in icons: those
    /// matching what's typed in the icon search.
    pub(super) fn layout_button_pictures(&self, l: &mut L, x: i32, cols: usize) {
        let words: Vec<String> = self.form.query.split_whitespace().map(key).filter(|w| !w.is_empty()).collect();
        let hits: Vec<usize> = (0..self.pictures.len())
            .filter(|i| {
                let name = key(stem(&self.pictures[*i]));
                words.iter().all(|w| name.contains(w.as_str()))
            })
            .take(cols * 2)
            .collect();
        if hits.is_empty() {
            return;
        }
        let (cell, gap, th) = (l.p(CELL), l.p(CELL_GAP), l.p(18));
        l.push(rect(x, l.y, l.cw - x, th), Draw::Text(t!("Your pictures").into(), Tone::Note));
        l.y += th + l.p(4);
        let rows = hits.len().div_ceil(cols) as i32;
        for (n, i) in hits.into_iter().enumerate() {
            let (c, r) = ((n % cols) as i32, (n / cols) as i32);
            l.push(rect(x + c * (cell + gap), l.y + r * (cell + gap), cell, cell), Draw::Picture(i));
        }
        l.y += rows * (cell + gap) + l.p(6);
        l.push(rect(x, l.y, l.cw - x, th), Draw::Text(t!("Built-in icons").into(), Tone::Note));
        l.y += th + l.p(4);
    }

    /// A box for a smart home device: typed, or picked from the list that
    /// opens under it.
    pub(super) fn pick_row(&self, l: &mut L, label: &str, f: Field) {
        let x = l.label(label);
        let h = l.p(CTRL_H);
        let pw = l.button_w(t!("Pick"));
        l.push(rect(x, l.y, l.cw - x - pw - l.p(10), h), Draw::Field(f));
        l.push(rect(l.cw - pw, l.y, pw, h), Draw::Button(Act::PickFor(f), t!("Pick")));
        l.next_row();
        let (Some((open, typed)), Some(slot)) = (self.form.pick.open, slot_of(f)) else { return };
        if open != f {
            return;
        }
        let all = self.form.choices();
        let text = self.form.text(f);
        if typed && all.iter().any(|c| c.entity == text.trim()) {
            // Typed whole: nothing left to pick.
            return;
        }
        let (rows, n) = entity_pick::find(&all, if typed { &text } else { "" }, slot, PICK_ROWS);
        let pick = &self.form.pick;
        if !rows.is_empty() {
            let rh = l.p(LIST_ROW);
            l.push(rect(x, l.y, l.cw - x, rh * rows.len() as i32), Draw::Frame);
            for i in 0..rows.len() {
                l.push(rect(x, l.y + rh * i as i32, l.cw - x, rh), Draw::PickRow(i));
            }
            l.y += rh * rows.len() as i32 + l.p(12);
        }
        let more = n - rows.len();
        let mut note = if more > 0 {
            tf!("{more} more. Type any part of a name to narrow the list.", more = more)
        } else if !rows.is_empty() {
            if f == Field::Entity {
                t!("Type any part of a name. Picking one also fills in the label and the mode.").into()
            } else {
                t!("Type any part of a name.").to_string()
            }
        } else if pick.ha_loading || self.form.hue_loading {
            t!("Reading the list...").into()
        } else if all.is_empty() && !pick.ha_error.is_empty() {
            String::new()
        } else if all.is_empty() {
            match (cfg!(feature = "home-assistant"), cfg!(feature = "hue")) {
                (true, true) => {
                    t!("Fill in Home Assistant's address and token above, or pair a Hue bridge, to pick from a list.")
                }
                (true, false) => t!("Fill in Home Assistant's address and token above to pick from a list."),
                _ => t!("Pair a Hue bridge above to pick from a list."),
            }
            .into()
        } else if typed && !text.trim().is_empty() {
            t!("Nothing by that name fits here.").into()
        } else {
            t!("Nothing found that fits here.").into()
        };
        if !pick.ha_error.is_empty() {
            note = format!("{} {note}", pick.ha_error);
        }
        l.note(note.trim(), x);
        l.picks = Some(rows);
    }

    /// The Behaviour page's "Your own menu items".
    pub(super) fn layout_items(&self, l: &mut L) {
        l.section(t!("Your own menu items"));
        l.keywords(t!("command program script right-click launch run open"));
        let h = l.p(CTRL_H);
        let items = &self.form.e.commands;
        let rh = l.p(LIST_ROW);
        let n = items.len();
        l.push(rect(0, l.y, l.cw, rh * n.max(1) as i32), Draw::Frame);
        if n == 0 {
            l.push(
                inset(rect(0, l.y, l.cw, rh), l.p(14), 0),
                Draw::Text(t!("No items yet. Add one.").into(), Tone::Dim),
            );
        }
        for i in 0..n {
            l.push(rect(0, l.y + rh * i as i32, l.cw, rh), Draw::ItemRow(i));
        }
        l.y += rh * n.max(1) as i32 + l.p(12);
        let chosen = self.form.pick.item.and_then(|i| items.get(i));
        if let Some(m) = chosen {
            l.field_row(t!("Name"), Field::ItemName);
            if matches!(m.run, Run::Open(..)) {
                let x = l.label(t!("Opens"));
                let bw = l.button_w(t!("Browse..."));
                l.push(rect(x, l.y, l.cw - x - bw - l.p(10), h), Draw::Field(Field::ItemOpens));
                l.push(rect(l.cw - bw, l.y, bw, h), Draw::Button(Act::ItemBrowse, t!("Browse...")));
                l.next_row();
                l.field_row(t!("Extra options"), Field::ItemOptions);
            } else {
                l.field_row(t!("Runs"), Field::ItemOpens);
                l.note(t!("A command line, run without a window and stopped if it takes over a minute."), l.p(LABEL_W));
            }
        }
        let aw = l.button_w(t!("Add"));
        l.push(rect(0, l.y, aw, h), Draw::Button(Act::ItemAdd, t!("Add")));
        if chosen.is_some() {
            l.push(rect(aw + l.p(10), l.y, l.button_w(t!("Remove")), h), Draw::Button(Act::ItemRemove, t!("Remove")));
        }
        l.next_row();
        l.note(t!("These show at the top when you right-click the bar."), 0);
    }

    /// The Clock page's battery devices.
    pub(super) fn layout_batteries(&self, l: &mut L) {
        l.section(t!("Batteries"));
        l.keywords(t!("hide rename name mouse headphones keyboard bluetooth"));
        let rh = l.p(LIST_ROW);
        if has_battery() {
            l.toggles(&[(Tog::PcBattery, t!("Laptop battery"))]);
        }
        // The column's title, over the percents.
        let col = self.battery_parts(rect(0, l.y, l.cw, rh)).1;
        l.push(rect(col.left, l.y, l.cw - col.left, l.p(22)), Draw::Text(t!("Show below").into(), Tone::Dim));
        l.y += l.p(26);
        let n = self.bat_rows.len() as i32 + 1;
        l.push(rect(0, l.y, l.cw, rh * n), Draw::Frame);
        l.push(rect(0, l.y, l.cw, rh), Draw::BatteryDefault);
        for (i, (name, _)) in self.bat_rows.iter().enumerate() {
            let r = rect(0, l.y + rh * (i as i32 + 1), l.cw, rh);
            l.push(r, Draw::BatteryRow(i));
            if self.form.pick.renaming.as_deref() == Some(name) {
                l.push(self.battery_parts(r).0, Draw::Field(Field::BatteryName));
            }
        }
        l.y += rh * n + l.p(12);
        l.note(t!("A device is on the bar while its level is below this. Bluetooth and Razer devices are listed once their battery has been read."), 0);
        if self.form.e.smart_home && cfg!(feature = "home-assistant") {
            l.note(t!("The phone comes from Home Assistant: set its sensor on the Smart home page. Greyed while the phone is out."), 0);
        }
    }

    /// The lists of the Grouping section: names to click away, and a button
    /// to add one.
    pub(super) fn layout_grouping(&self, l: &mut L) {
        let e = &self.form.e;
        l.keywords(t!("never always custom group separate together exe"));
        let labels = |v: &[String]| v.iter().map(|x| app_label(x)).collect::<Vec<_>>();
        if e.group_windows {
            self.chips(l, t!("Never group"), AppList::Never, labels(&e.never_group), t!("Add an app..."));
        } else {
            self.chips(l, t!("Always group"), AppList::Always, labels(&e.always_group), t!("Add an app..."));
        }
        self.chips(
            l,
            t!("Together"),
            AppList::Together,
            e.custom_groups.iter().map(|g| labels(g).join(" + ")).collect(),
            t!("New group..."),
        );
        l.note(t!("Add an app lists what's on the bar now. Together puts different apps on one button; click a group to change it."), l.p(LABEL_W));
    }

    /// The apps left out of the volume panel.
    pub(super) fn layout_volume_hidden(&self, l: &mut L) {
        let name = |x: &String| if x == "system" { t!("System sounds").to_string() } else { app_label(x) };
        self.chips(
            l,
            t!("Hidden apps"),
            AppList::VolumeHidden,
            self.form.e.volume_hidden.iter().map(name).collect(),
            t!("Add an app..."),
        );
        l.note(t!("Apps the volume panel leaves out. Right-click one in the panel to hide it, or to bring hidden ones back."), l.p(LABEL_W));
    }

    fn chips(&self, l: &mut L, label: &str, list: AppList, names: Vec<String>, add: &'static str) {
        let left = l.label(label);
        let h = l.p(CTRL_H);
        let mut x = left;
        let mut place = |l: &mut L, w: i32| {
            if x > left && x + w > l.cw {
                x = left;
                l.y += h + l.p(6);
            }
            let r = rect(x, l.y, w, h);
            x += w + l.p(8);
            r
        };
        for (i, name) in names.into_iter().enumerate() {
            let w = (l.width(&name) + l.p(14 + CHIP_X)).min(l.cw - left);
            let r = place(l, w);
            l.push(r, Draw::Chip(list, i, name));
        }
        let w = l.button_w(add);
        let r = place(l, w);
        l.push(r, Draw::Button(Act::GroupAdd(list), add));
        l.next_row();
    }

    // --------------------------------------------------------- drawing

    /// A picture's thumbnail, `size` across in the middle of `r`.
    fn draw_thumb(&self, s: &Surface, i: usize, r: RECT, size: i32) {
        let Some(Some(px)) = self.pictures.get(i).and_then(|p| self.thumbs.get(p)) else { return };
        let full = self.p(THUMB);
        let (x, y) = ((r.left + r.right - size) / 2, (r.top + r.bottom - size) / 2);
        if px.len() != (full * full) as usize {
            return; // Loaded for another monitor's scale.
        }
        if size == full {
            s.blend(px, x, y, size, size);
        } else {
            s.blend(
                &crate::resample::resize(px, full as usize, full as usize, size as usize, size as usize),
                x,
                y,
                size,
                size,
            );
        }
    }

    /// A smart home button's icon: a picture, or one from the font.
    pub(super) fn draw_button_icon(&self, s: &Surface, icon: &str, r: RECT, font: HFONT, size: i32) {
        if is_picture(icon) {
            icons::draw_picture(s, icon, 0, (r.left + r.right - size) / 2, (r.top + r.bottom - size) / 2, size);
        } else {
            s.text_in(font, r, &crate::mdi::glyph(icon).unwrap_or_default(), self.theme.fg, DT_CENTER);
        }
    }

    /// The picture the chooser's app has now.
    fn chosen_picture(&self) -> Option<&str> {
        let t = self.form.maker.as_ref()?;
        let own = t.target.own.as_deref().filter(|_| t.for_one);
        own.or(t.target.custom.as_deref())
    }

    pub(super) fn draw_picker(&self, s: &Surface, r: RECT, d: &Draw) {
        let (th, f, form) = (self.theme, &self.fonts, &self.form);
        let rad = self.p(RADIUS);
        let tint = |t: f64| blend(th.elev, th.fg, t);
        // A list's row: a line above all but the first, lit under the
        // pointer or when chosen.
        let row = |i: usize, sel: bool, hot: bool| {
            if i > 0 {
                s.rect(r.left + 1, r.top, r.right - r.left - 2, 1, th.border);
            }
            if sel || hot {
                s.fill(inset(RECT { top: r.top + 1, ..r }, 1, 0), tint(if sel { 0.09 } else { 0.05 }));
            }
        };
        let x = r.left + self.p(14);
        match d {
            Draw::Picture(i) => {
                let current = self
                    .pictures
                    .get(*i)
                    .is_some_and(|p| form.button().is_some_and(|b| b.icon.eq_ignore_ascii_case(p)));
                let hot = self.hover == Some(Hit::Picture(*i));
                s.round_rect(
                    r,
                    rad,
                    Some(if hot { tint(0.08) } else { th.elev }),
                    Some(if current { th.accent } else { th.border }),
                );
                self.draw_thumb(s, *i, r, self.p(24));
            }
            Draw::PictureTile(i) => {
                let Some(p) = self.pictures.get(*i) else { return };
                // Kept relative to the settings folder, or as a whole path.
                let current = self.chosen_picture().is_some_and(|c| {
                    c.eq_ignore_ascii_case(p) || c.eq_ignore_ascii_case(&settings_dir().join(p).to_string_lossy())
                });
                let hot = self.hover == Some(Hit::Picture(*i));
                s.round_rect(
                    r,
                    rad,
                    Some(if hot || current { tint(0.08) } else { th.elev }),
                    Some(if current { th.accent } else { th.border }),
                );
                if current {
                    s.round_rect(inset(r, 1, 1), rad, None, Some(th.accent));
                }
                let name_h = self.p(20);
                self.draw_thumb(
                    s,
                    *i,
                    RECT { top: r.top + self.p(8), bottom: r.bottom - name_h - self.p(4), ..r },
                    self.p(THUMB),
                );
                s.text_in(
                    f.small,
                    RECT {
                        left: r.left + self.p(5),
                        right: r.right - self.p(5),
                        top: r.bottom - name_h - self.p(4),
                        bottom: r.bottom - self.p(4),
                    },
                    stem(p),
                    if current { th.fg } else { th.fg_dim },
                    DT_CENTER,
                );
            }
            Draw::PickRow(i) => {
                let Some(c) = form.pick.rows.get(*i) else { return };
                row(*i, false, self.hover == Some(Hit::PickRow(*i)));
                let kind_w = self.p(90);
                let rest = r.right - self.p(10) - kind_w - x;
                let name_w = rest / 2;
                let h = r.bottom - r.top;
                s.text_in(f.body, rect(x, r.top, name_w - self.p(10), h), &c.name, th.fg, DT_LEFT);
                s.text_in(
                    f.small,
                    rect(x + name_w, r.top, rest - name_w - self.p(10), h),
                    &c.entity,
                    th.fg_dim,
                    DT_LEFT,
                );
                s.text_in(f.small, rect(x + rest, r.top, kind_w, h), c.kind_name(), th.fg_dim, DT_LEFT);
            }
            Draw::ItemRow(i) => {
                let Some(m) = form.e.commands.get(*i) else { return };
                row(*i, form.pick.item == Some(*i), self.hover == Some(Hit::ItemRow(*i)));
                let name_w = (r.right - r.left) / 3;
                let h = r.bottom - r.top;
                s.text_in(
                    f.body,
                    rect(x, r.top, name_w - self.p(10), h),
                    if m.name.trim().is_empty() { t!("(no name)") } else { &m.name },
                    th.fg,
                    DT_LEFT,
                );
                s.text_in(
                    f.body,
                    rect(x + name_w, r.top, r.right - self.p(12) - x - name_w, h),
                    m.does(),
                    th.fg_dim,
                    DT_LEFT,
                );
            }
            Draw::BatteryDefault => {
                row(0, false, false);
                let (name_r, below, ..) = self.battery_parts(r);
                s.text_in(f.body, name_r, t!("Default"), th.fg, DT_LEFT);
                self.draw_button(s, below, &self.below_words(None), Hit::BatteryBelow(None), false);
            }
            Draw::BatteryRow(i) => {
                let Some((name, level)) = self.bat_rows.get(*i) else { return };
                row(*i + 1, false, false);
                let own = &form.e.battery_own;
                let (hidden, renaming) = (!self.battery_shown(name), form.pick.renaming.as_deref() == Some(name));
                let (name_r, below, rename, show) = self.battery_parts(r);
                if !renaming {
                    s.text_in(f.body, name_r, &own.name_of(name), if hidden { th.fg_dim } else { th.fg }, DT_LEFT);
                }
                let level = level.map(|v| format!("{v}%")).unwrap_or_else(|| t!("Not here").into());
                s.text_in(
                    f.small,
                    RECT { left: below.left - self.p(100), right: below.left - self.p(12), ..r },
                    &level,
                    th.fg_dim,
                    DT_RIGHT,
                );
                self.draw_button(s, below, &self.below_words(Some(name)), Hit::BatteryBelow(Some(*i)), false);
                self.draw_button(
                    s,
                    rename,
                    if renaming { t!("Done") } else { t!("Rename") },
                    Hit::BatteryRename(*i),
                    false,
                );
                self.draw_button(
                    s,
                    show,
                    if hidden { t!("Hidden") } else { t!("Shown") },
                    Hit::BatteryShow(*i),
                    !hidden,
                );
            }
            Draw::Chip(l, i, text) => {
                let hot = self.hover == Some(Hit::Chip(*l, *i));
                s.round_rect(r, rad, Some(if hot { tint(0.08) } else { th.elev }), Some(th.border));
                s.text_in(
                    f.body,
                    RECT { left: r.left + self.p(12), right: r.right - self.p(CHIP_X), ..r },
                    text,
                    th.fg,
                    DT_LEFT,
                );
                let x_hot = self.hover == Some(Hit::ChipRemove(*l, *i));
                s.text_in(
                    f.body,
                    RECT { left: r.right - self.p(CHIP_X), ..r },
                    "\u{2715}",
                    if x_hot { th.bad } else { th.fg_dim },
                    DT_CENTER,
                );
            }
            _ => {}
        }
    }
}

// ------------------------------------------------------------- clicks

/// A click on one of this file's rows, tiles and chips.
pub(super) fn click(hit: Hit) {
    match hit {
        Hit::Picture(i) => {
            let Some((path, chooser)) =
                with_win(|w| w.pictures.get(i).cloned().map(|p| (p, w.page == Page::Chooser))).flatten()
            else {
                return;
            };
            if chooser {
                give(path);
                return;
            }
            with_win(|w| {
                if let Some(b) = w.form.button_mut() {
                    b.icon = path;
                }
                w.invalidate();
            });
        }
        Hit::PickRow(i) => pick_choose(i),
        Hit::ItemRow(i) => {
            with_win(|w| {
                w.form.pick.item = if w.form.pick.item == Some(i) { None } else { Some(i) };
                w.relayout();
            });
            sync_edits();
        }
        Hit::BatteryRename(i) => {
            let open = with_win(|w| {
                let name = w.bat_rows.get(i).map(|(n, _)| n.clone());
                w.form.pick.renaming = if w.form.pick.renaming == name { None } else { name };
                w.relayout();
                w.form.pick.renaming.is_some()
            });
            sync_edits();
            if open == Some(true) {
                focus(Field::BatteryName);
                // Selected, so typing replaces it.
                if let Some(h) = with_win(|w| w.edit(Field::BatteryName)) {
                    unsafe { SendMessageW(h, EDIT_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1))) };
                }
            }
        }
        Hit::BatteryShow(i) => {
            with_win(|w| {
                if let Some((name, _)) = w.bat_rows.get(i).cloned() {
                    if name.eq_ignore_ascii_case(PODS) {
                        w.form.flip(Tog::AirPods);
                    } else {
                        let own = &mut w.form.e.battery_own;
                        let hide = !own.hidden(&name);
                        own.set_hidden(&name, hide);
                    }
                }
                w.relayout();
            });
        }
        Hit::BatteryBelow(i) => pick_below(i),
        Hit::ChipRemove(l, i) => {
            with_win(|w| {
                if let Some(v) = w.form.group_list(l) {
                    if i < v.len() {
                        v.remove(i);
                    }
                } else if i < w.form.e.custom_groups.len() {
                    w.form.e.custom_groups.remove(i);
                }
                w.relayout();
            });
        }
        Hit::Chip(AppList::Together, i) => change_group(i),
        _ => {}
    }
}

/// This file's buttons.
pub(super) fn press(a: Act) {
    match a {
        Act::PickFor(f) => pick_open(f),
        Act::OpenIcons => {
            // Explorer can take a moment: off the UI thread.
            let _ = std::thread::Builder::new().name("open-icons".into()).stack_size(256 * 1024).spawn(|| {
                let dir = icon_folder::folder();
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
            });
        }
        Act::PictureFile => {
            let Some(hwnd) = with_win(|w| w.hwnd) else { return };
            if let Some(file) =
                open_file(hwnd, &[(t!("Pictures"), &crate::icon_folder::dialog_pattern()), (t!("All files"), "*.*")])
            {
                icon_folder::choose(file, give);
            }
        }
        Act::MakeIcon => to_page(Page::Maker, true),
        Act::ChoosePicture => show_chooser(),
        Act::ItemAdd => {
            with_win(|w| {
                w.form.e.commands.push(MenuItem::empty());
                w.form.pick.item = Some(w.form.e.commands.len() - 1);
                w.relayout();
            });
            sync_edits();
            focus(Field::ItemName);
        }
        Act::ItemRemove => {
            with_win(|w| {
                if let Some(i) = w.form.pick.item.take().filter(|i| *i < w.form.e.commands.len()) {
                    w.form.e.commands.remove(i);
                }
                w.relayout();
            });
            sync_edits();
        }
        Act::ItemBrowse => {
            let Some(hwnd) = with_win(|w| w.hwnd) else { return };
            let Some(file) = open_file(hwnd, &[(t!("Programs and files"), "*.*")]) else { return };
            with_win(|w| {
                if let Some(m) = w.form.pick.item.and_then(|i| w.form.e.commands.get_mut(i)) {
                    if m.name.trim().is_empty() {
                        m.name = app_label(&file);
                    }
                    if let Run::Open(what, _) = &mut m.run {
                        *what = file;
                    }
                }
                w.invalidate();
            });
            sync_edits();
        }
        Act::GroupAdd(l) => group_add(l),
        _ => {}
    }
}

// ----------------------------------------------------------- pictures

fn to_page(p: Page, from_chooser: bool) {
    with_win(|w| {
        w.form.pick.from_chooser = from_chooser;
        w.page = p;
        w.scroll = 0;
        w.relayout();
    });
    sync_edits();
}

/// Show the icon chooser for what the icon maker was opened for.
pub fn show_chooser() {
    to_page(Page::Chooser, false);
}

/// Back from the icon maker to the chooser it was opened from; false if it
/// wasn't.
pub(super) fn back_to_chooser() -> bool {
    let from = with_win(|w| w.page == Page::Maker && w.form.pick.from_chooser).unwrap_or(false);
    if from {
        show_chooser();
    }
    from
}

/// Give the chooser's app the picture at `path`, at once.
fn give(path: String) {
    apply_icon(Some(path));
}

/// Give the chooser's app `path`, or its own icon back.
pub(super) fn apply_icon(path: Option<String>) {
    let Some((app, key, which)) = with_win(|w| {
        w.form
            .maker
            .as_ref()
            .map(|m| (m.app.clone(), m.target.key.clone(), m.for_one.then(|| m.target.which.clone()).flatten()))
    })
    .flatten() else {
        return;
    };
    match (&app, &path) {
        (Some(id), Some(p)) => {
            with_app(|a| a.set_app_icon_id(id, Some(config::AppIcon::Image(p.clone()))));
        }
        (Some(id), None) => {
            with_app(|a| a.use_own_icon(id));
        }
        // Every copy back to its own, the copies' images too.
        (None, None) if which.is_none() => tray::clear_icons(&key),
        (None, _) => tray::set_icon(&key, which.as_deref(), path.clone()),
    }
    with_win(|w| {
        if let Some(m) = &mut w.form.maker {
            if which.is_some() {
                m.target.own = path.clone();
            } else {
                m.target.custom = path.clone();
                if path.is_none() {
                    m.target.own = None;
                }
            }
            w.form.status = match &path {
                Some(p) => tf!("{name} now has \u{201c}{p}\u{201d}.", name = m.target.name, p = stem(p)),
                None => tf!("{name} has its own icon again.", name = m.target.name),
            };
        }
        w.invalidate();
    });
}

/// The `icons` folder changed: read its pictures again.
pub fn pictures_changed() {
    with_win(|w| {
        w.thumbs.clear();
        w.relayout();
    });
}

/// Draw the window again, if it's open.
pub fn redraw() {
    with_win(|w| w.invalidate());
}

/// A "show below" percent, in words.
fn percent_words(n: u8) -> String {
    if n == 0 {
        t!("Always").into()
    } else {
        format!("{n}%")
    }
}

/// Choose the percent battery device `i` shows below, or the default.
pub(super) fn pick_below(i: Option<usize>) {
    const DEFAULT: usize = 1;
    const FIRST: usize = 2;
    let Some(now) = with_win(|w| {
        let own = &w.form.e.battery_own;
        match i {
            None => Some(w.form.e.battery_threshold),
            Some(i) => w.bat_rows.get(i).and_then(|(n, _)| own.below(n)),
        }
    }) else {
        return;
    };
    let mut steps = vec![0, 80, 70, 60, 50, 40, 30, 20, 10];
    // One written in the settings file by hand.
    if let Some(n) = now.filter(|n| !steps.contains(n)) {
        steps.push(n);
    }
    let mut entries: Vec<menu::Entry> = Vec::new();
    if i.is_some() {
        entries.extend([menu::Entry::Item(DEFAULT, t!("Default").into()), menu::Entry::Separator]);
    }
    entries.extend(steps.iter().map(|n| menu::Entry::Item(FIRST + *n as usize, percent_words(*n))));
    let chosen = match menu_under(Hit::BatteryBelow(i), &entries) {
        0 => return,
        DEFAULT => None,
        n => Some((n - FIRST) as u8),
    };
    with_win(|w| {
        match i {
            None => w.form.e.battery_threshold = chosen.unwrap_or(w.form.e.battery_threshold),
            Some(i) => {
                if let Some((name, _)) = w.bat_rows.get(i).cloned() {
                    w.form.e.battery_own.set_below(&name, chosen);
                }
            }
        }
        w.relayout();
    });
}

/// The battery levels were read again.
pub fn batteries_changed() {
    with_win(|w| {
        if w.page == Page::Clock {
            w.relayout();
        }
    });
}

// ------------------------------------------------- smart home devices

/// Pick: open the list under `f`, or close it.
fn pick_open(f: Field) {
    let opened = with_win(|w| {
        let p = &mut w.form.pick;
        p.open = if p.open.is_some_and(|(o, _)| o == f) { None } else { Some((f, false)) };
        p.open.is_some()
    });
    if opened == Some(true) {
        hue_load();
        ha_load(true);
        focus(f);
    }
    relayout();
}

/// Something was typed in `f`: its list opens, narrowed to it.
pub(super) fn typed(f: Field) {
    if slot_of(f).is_none() {
        return;
    }
    with_win(|w| w.form.pick.open = Some((f, true)));
    hue_load();
    ha_load(false);
    relayout();
}

/// Read Home Assistant's devices, with the address and token as they stand
/// in the form: once for each, and again on `retry` if that found nothing.
fn ha_load(retry: bool) {
    if !cfg!(feature = "home-assistant") {
        return;
    }
    let Some((url, token, file, busy, done)) = with_win(|w| {
        let from = (w.form.e.ha_url.trim().to_string(), w.form.token.trim().to_string());
        let p = &w.form.pick;
        let done = p.ha_from.as_ref() == Some(&from) && !(retry && p.ha.is_empty());
        (from.0, from.1, w.form.e.token_file.clone(), p.ha_loading, done)
    }) else {
        return;
    };
    if url.is_empty() || (token.is_empty() && file.trim().is_empty()) || busy || done {
        return;
    }
    let from = (url.clone(), token.clone());
    let to = match crate::ws::parse_url(&url) {
        Ok(u) => u,
        Err(why) => {
            with_win(|w| w.form.pick.ha_error = tf!("Home Assistant: {e}.", e = why.here().trim_end_matches('.')));
            return;
        }
    };
    with_win(|w| {
        let p = &mut w.form.pick;
        p.ha_loading = true;
        p.ha_error.clear();
        p.ha_from = Some(from);
    });
    let path = resolve_path(&file);
    let _ = std::thread::Builder::new().name("ha-list".into()).stack_size(512 * 1024).spawn(move || {
        let token = if token.is_empty() {
            std::fs::read_to_string(&path).unwrap_or_default().trim().to_string()
        } else {
            token
        };
        let r = crate::ha_client::list(&to, &token);
        ui_later(move || {
            with_win(|w| {
                let p = &mut w.form.pick;
                p.ha_loading = false;
                match r {
                    Ok(v) => p.ha = v.into_iter().map(Choice::from_ha).collect(),
                    Err(e) => {
                        p.ha.clear();
                        p.ha_error = format!("{}.", e.here().trim_end_matches('.'));
                    }
                }
                w.relayout();
            });
        });
    });
}

/// Row `i` of the open list goes in its box. A button also gets a label if
/// it has none, the mode that suits it, and a light's own sliders.
fn pick_choose(i: usize) {
    with_win(|w| {
        let form = &mut w.form;
        // A label that came from the last device picked goes with it.
        let was = form.button().and_then(|b| form.choices().into_iter().find(|c| c.entity == b.entity));
        let (Some(c), Some((f, _))) = (form.pick.rows.get(i).cloned(), form.pick.open.take()) else { return };
        if f != Field::Entity {
            form.set(f, c.entity);
        } else if let Some(b) = form.button_mut() {
            // Sliders that were the last device's follow to this one.
            if b.sliders.trim().is_empty() || b.sliders == b.entity {
                b.sliders = if c.is_light() { c.entity.clone() } else { String::new() };
            }
            b.mode = c.mode().into();
            if b.label.trim().is_empty() || was.is_some_and(|w| w.name == b.label) {
                b.label = c.name;
            }
            if b.mode == "scene" && (b.icon.trim().is_empty() || b.icon == "lightbulb") {
                b.icon = "palette".into();
            }
            b.entity = c.entity;
        }
        w.relayout();
    });
    sync_edits();
}

// ----------------------------------------------------------- grouping

/// The programs on the bar now, by exe name, once each.
fn apps_on_bar() -> Vec<String> {
    let all: Vec<String> = with_app(|a| (0..a.tasks.len()).flat_map(|i| a.tasks.exes(i)).collect()).unwrap_or_default();
    let mut v: Vec<String> = Vec::new();
    for e in all.iter().map(|p| crate::grouping::exe_name(p)) {
        if usable(&e) && !v.contains(&e) {
            v.push(e);
        }
    }
    v.sort_by_key(|e| app_label(e).to_lowercase());
    v
}

/// The file separates names with commas.
fn usable(exe: &str) -> bool {
    exe.ends_with(".exe") && !exe.contains([',', ';'])
}

/// A menu under what was clicked, with `hit`'s item in the window.
fn menu_under(hit: Hit, entries: &[menu::Entry]) -> usize {
    let Some((hwnd, r, fg, bg, dpi)) = with_win(|w| {
        let below = |it: &&Item| {
            matches!((&it.d, hit), (Draw::BatteryDefault, Hit::BatteryBelow(None)))
                || matches!((&it.d, hit), (Draw::BatteryRow(i), Hit::BatteryBelow(Some(j))) if *i == j)
        };
        if let Some(it) = w.items.iter().find(below) {
            return (w.hwnd, w.to_client(w.battery_parts(it.r).1), w.theme.fg, w.theme.elev, w.dpi);
        }
        let r = w.items.iter().find(|it| {
            matches!((&it.d, hit), (Draw::Button(a, _), Hit::Act(b)) if *a == b)
                || matches!((&it.d, hit), (Draw::Chip(l, i, _), Hit::Chip(m, j)) if *l == m && *i == j)
        });
        (w.hwnd, r.map(|it| w.to_client(it.r)).unwrap_or_default(), w.theme.fg, w.theme.elev, w.dpi)
    }) else {
        return 0;
    };
    let mut pt = windows::Win32::Foundation::POINT { x: r.left, y: r.bottom + 2 };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
    }
    menu::popup_at(hwnd, entries, fg, bg, dpi, (pt.x, pt.y))
}

/// Ask for an app: one on the bar that isn't in `not`, or any program.
fn ask_app(hit: Hit, not: &[String]) -> Option<String> {
    use menu::Entry;
    const OTHER: usize = 1;
    const FIRST: usize = 10;
    let apps: Vec<String> = apps_on_bar().into_iter().filter(|a| !not.contains(a)).collect();
    let mut e: Vec<Entry> = apps.iter().enumerate().map(|(n, a)| Entry::Item(FIRST + n, app_label(a))).collect();
    if !e.is_empty() {
        e.push(Entry::Separator);
    }
    e.push(Entry::Item(OTHER, t!("Another program...").into()));
    match menu_under(hit, &e) {
        0 => None,
        OTHER => {
            let file = open_file(with_win(|w| w.hwnd)?, &[(t!("Programs"), "*.exe")])?;
            Some(crate::grouping::exe_name(&file)).filter(|e| usable(e) && !not.contains(e))
        }
        n => apps.get(n - FIRST).cloned(),
    }
}

/// Every app in a group: an app has one button to share.
fn grouped() -> Vec<String> {
    with_win(|w| w.form.e.custom_groups.concat()).unwrap_or_default()
}

fn group_add(l: AppList) {
    let hit = Hit::Act(Act::GroupAdd(l));
    if l == AppList::Together {
        let mut not = grouped();
        status(t!("Choose the first app."));
        let first = ask_app(hit, &not);
        let second = first.as_ref().and_then(|a| {
            not.push(a.clone());
            status(&tf!("Now the app that shares a button with {a}.", a = app_label(a)));
            ask_app(hit, &not)
        });
        status("");
        if let (Some(a), Some(b)) = (first, second) {
            with_win(|w| w.form.e.custom_groups.push(vec![a, b]));
        }
    } else {
        let not = with_win(|w| w.form.group_list(l).cloned()).flatten().unwrap_or_default();
        let Some(app) = ask_app(hit, &not) else { return };
        with_win(|w| {
            if let Some(v) = w.form.group_list(l) {
                v.push(app);
            }
        });
    }
    relayout();
}

/// A group's menu: take an app out, or add one.
fn change_group(i: usize) {
    use menu::Entry;
    const ADD: usize = 1;
    const FIRST: usize = 10;
    let Some(Some(apps)) = with_win(|w| w.form.e.custom_groups.get(i).cloned()) else { return };
    let hit = Hit::Chip(AppList::Together, i);
    let mut e = vec![Entry::Item(ADD, t!("Add an app...").into()), Entry::Separator];
    e.extend(apps.iter().enumerate().map(|(n, a)| Entry::Item(FIRST + n, tf!("Take out {a}", a = app_label(a)))));
    let pick = menu_under(hit, &e);
    let added = if pick == ADD { ask_app(hit, &grouped()) } else { None };
    with_win(|w| {
        let groups = &mut w.form.e.custom_groups;
        let Some(g) = groups.get_mut(i) else { return };
        g.extend(added);
        if pick >= FIRST && pick - FIRST < g.len() {
            g.remove(pick - FIRST);
        }
        // One app alone shares with nothing.
        if g.len() < 2 {
            groups.remove(i);
        }
        w.relayout();
    });
}

// -------------------------------------------------------------- --shot

/// For `--shot`: `chooser` (for the first app on the bar) and `pick` (the
/// device list under a button's entity) aren't in the rail.
pub(super) fn shot_page(page: &str) {
    match page {
        "chooser" => {
            let app = with_app(|a| {
                let current = match a.app_icon(0) {
                    Some(config::AppIcon::Image(p)) => Some(p),
                    _ => None,
                };
                a.tasks
                    .look_key(0)
                    .map(|id| (id, a.tasks.exes(0).first().map(|e| app_label(e)).unwrap_or_default(), current))
            });
            if let Some((id, name, current)) = app.flatten() {
                open_app_icon_maker(&id, &name, current, true);
                show_chooser();
            }
        }
        "pick" => {
            with_win(|w| {
                if w.form.sel.is_none() && !w.form.e.buttons.is_empty() {
                    w.form.sel = Some(0);
                }
                w.form.pick.open = Some((Field::Entity, false));
            });
            hue_load();
            ha_load(true);
            relayout();
        }
        "items" => {
            with_win(|w| {
                w.form.pick.item = (!w.form.e.commands.is_empty()).then_some(0);
                w.relayout();
            });
        }
        _ => {}
    }
}
