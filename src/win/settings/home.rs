//! The Your bar page: the picture's own settings and where each part goes.

use super::*;

impl Win {
    /// What Your bar's picture shows of the real bar: its app buttons, the
    /// tray icons on it, and the live icons set up.
    pub(super) fn read_bar(&mut self) {
        // All of them: the picture lays them out as the bar does.
        self.bar_apps =
            crate::win::with_app(|a| (0..a.tasks.len()).map(|i| a.tasks.button(i)).collect()).unwrap_or_default();
        self.bar_app_dims =
            crate::win::with_app(|a| (0..a.tasks.len()).map(|i| a.app_dim_own(i)).collect()).unwrap_or_default();
        self.bar_app_icons =
            crate::win::with_app(|a| (0..a.tasks.len()).map(|i| a.app_icon(i)).collect()).unwrap_or_default();
        self.bar_app_playing =
            crate::win::with_app(|a| (0..a.tasks.len()).map(|i| a.app_playing(i)).collect()).unwrap_or_default();
        self.bar_row = crate::win::with_app(|a| a.tasks.row()).unwrap_or_default();
        // The tray icons the bar draws, as it draws them.
        self.bar_tray = (0..tray::count(tray::Area::Bar))
            .filter_map(|i| {
                let (custom, dim) = tray::look(tray::Area::Bar, i);
                tray::icon(tray::Area::Bar, i).map(|h| (h, custom, dim))
            })
            .collect();
        if let Some(g) = crate::win::with_app(|a| BarGeo {
            mon_w: a.mon.right - a.mon.left,
            dpi: a.dpi,
            batteries: crate::battery::low(&a.batteries, a.cfg.battery_threshold),
            lang: a.lang.clone(),
            wifi: a.net.is_some() || a.radios.get(crate::win::radios::Which::Wifi).is_some(),
            bt: a.radios.get(crate::win::radios::Which::Bluetooth).is_some() || !a.bt_devices.is_empty(),
            volume: a.mixer.master().map(|m| m.volume).unwrap_or(0.6),
        }) {
            self.geo = g;
        }
        self.live_list = crate::win::with_app(|a| a.cfg.live_icons.clone()).unwrap_or_default();
    }

    /// Your bar: the bar drawn as it would look, every part it can
    /// show (faint while off), a bracket naming each part under it, and the
    /// chosen part's switches below. Parts drag to move.
    pub(super) fn layout_home(&self, l: &mut L) {
        if self.form.first == First::Choose {
            // The welcome: the guided setup is the one to press (people are
            // steered to it, and the other isn't hidden).
            l.section(t!("Welcome to NimbleBar"));
            l.note(t!("A few short pages set up the bar the way you like it. Each can be skipped."), 0);
            l.y += l.p(10);
            self.layout_stay(l);
            l.y += l.p(14);
            let h = l.p(CTRL_H + 8);
            let (gw, qw) = (
                l.button_w(t!("Set it up (recommended), about 2 minutes")) + l.p(16),
                l.button_w(t!("Quick start")) + l.p(16),
            );
            l.push(rect(0, l.y, qw, h), Draw::Button(Act::QuickStart, t!("Quick start")));
            l.push(
                rect((l.cw - gw).max(qw + l.p(20)), l.y, gw, h),
                Draw::Accent(Act::Guided, t!("Set it up (recommended), about 2 minutes")),
            );
            l.y += h + l.p(10);
            l.note(t!("Quick start isn't recommended: it starts with the basics only. You can set the rest up later in Settings."), 0);
            l.y += l.p(14);
            let iw = l.button_w(t!("Import a backup..."));
            l.push(rect(0, l.y, iw, l.p(CTRL_H)), Draw::Button(Act::Import, t!("Import a backup...")));
            l.next_row();
            l.note(t!("If you've used NimbleBar before and made a backup of its settings."), 0);
            return;
        }
        // On the title's row: earlier and named versions, and a reset.
        let h = l.p(CTRL_H);
        let (rw, vw) = (l.button_w(t!("Reset all settings")), l.button_w(t!("Versions")) + l.p(24));
        let ty = l.title_y + l.p(4);
        l.push(rect(l.cw - rw, ty, rw, h), Draw::Button(Act::ResetAll, t!("Reset all settings")));
        l.push(rect(l.cw - rw - vw - l.p(10), ty, vw, h), Draw::Menu(Act::Versions, t!("Versions")));
        if self.form.naming {
            let x = l.label(t!("Name this version"));
            let (sw, cw_) = (l.button_w(t!("Save it")), l.button_w(t!("Cancel")));
            let fw = (l.cw - x - sw - cw_ - l.p(20)).min(l.p(320));
            l.push(rect(x, l.y, fw, h), Draw::Field(Field::VersionName));
            l.push(rect(x + fw + l.p(10), l.y, sw, h), Draw::Accent(Act::SaveVersion, t!("Save it")));
            l.push(rect(x + fw + sw + l.p(20), l.y, cw_, h), Draw::Button(Act::CancelVersion, t!("Cancel")));
            l.next_row();
            l.note(t!("Kept as it is now, with every page's settings, to come back to from Versions. What's pinned isn't part of a version: that's a pin set, on the Apps page."), l.p(LABEL_W));
        }
        l.push(
            rect(0, l.y, l.p(300).min(l.cw), l.p(TOGGLE_H)),
            Draw::Toggle(Tog::ShowOff, t!("Show parts that are off")),
        );
        l.y += l.p(TOGGLE_H + 4);
        // As wide as the window allows, wider than the page's text: the
        // bar is the screen's width, shrunk to fit.
        let ph = self.preview_h(self.pic_w);
        l.push(rect(0, l.y, self.pic_w, ph), Draw::BarPreview);
        l.y += ph;
        let bh = l.p(BRACKETS_H);
        l.push(rect(0, l.y, self.pic_w, bh), Draw::Brackets);
        l.y += bh + l.p(6);
        l.note(t!("Click a part to see what it can show, or drag it along the bar to move it. Click the bar's empty space for the whole bar. With \"Show parts that are off\" on, what's off shows faint; turn it off to see just your bar."), 0);
        match self.home_sel {
            Some(b) => self.layout_part(l, b),
            None => self.layout_whole(l),
        }
    }

    /// The whole bar, chosen on Your bar: what it shows besides its parts.
    /// Its look is on Appearance (Your bar is for what's
    /// on the bar and in what order).
    pub(super) fn layout_whole(&self, l: &mut L) {
        l.section(t!("The whole bar"));
        l.link(Page::Appearance, t!("More settings: theme, colours, sizes"));
        l.toggles(&[
            (Tog::AllMonitors, t!("A bar on every monitor")),
            (Tog::Peek, t!("Peek at the desktop on the corner strip")),
        ]);
        l.link(Page::Behaviour, t!("When it shows, and its panels"));
    }

    /// One part of the bar, chosen on Your bar: which of its pieces show,
    /// where it goes, and its own page for sizes, colours and the rest.
    pub(super) fn layout_part(&self, l: &mut L, b: Block) {
        let h = l.p(CTRL_H);
        l.section(b.name());
        // What can show comes first; the part's own page, for sizes,
        // colours and the rest, after.
        let more: Option<(Page, &'static str)> = match b {
            Block::Smart if self.form.e.smart_home => Some((Page::Ha, t!("More smart home settings"))),
            Block::Apps => Some((Page::Apps, t!("More app settings"))),
            Block::Live if self.form.e.live_on => Some((Page::Live, t!("More live icon settings"))),
            Block::Tray => Some((Page::Tray, t!("More tray icon settings"))),
            Block::Media | Block::System => Some((Page::Sound, t!("More sound settings"))),
            Block::Clock => Some((Page::Clock, t!("More clock and battery settings"))),
            _ => None,
        };
        match b {
            Block::Start => {
                let x = l.label(t!("Start button"));
                l.push(rect(x, l.y, l.p(300).min(l.cw - x), h), Draw::StartPos);
                l.next_row();
                l.toggles(&[(Tog::OwnStart, t!("NimbleBar's own Start menu, on the Windows key too"))]);
                l.note(t!("It searches apps and Windows Settings pages. It takes effect after saving."), 0);
            }
            Block::Smart => {
                if cfg!(feature = "home-assistant") || cfg!(feature = "hue") {
                    l.toggles(&[(
                        Tog::SmartHome,
                        t!("Smart home buttons and light sliders (Home Assistant, Philips Hue)"),
                    )]);
                    if !self.form.e.smart_home {
                        l.note(
                            t!("Turning it on adds a Smart home page to set them up. Nothing connects until you do."),
                            0,
                        );
                    }
                } else {
                    l.note(t!("This copy of NimbleBar was built without smart home support."), 0);
                }
            }
            Block::TaskView => {
                l.note(t!("Opens Windows' Task View: every open window, and your desktops."), 0);
            }
            Block::Apps => {
                l.toggles(&[
                    (Tog::Playing, t!("A small speaker on apps playing sound")),
                    (Tog::Group, t!("Group windows of the same app")),
                ]);
            }
            Block::Live => {
                l.toggles(&[(Tog::LiveOn, t!("Live icons"))]);
                if self.form.e.live_on {
                    l.note(t!("Dials that show a number: usage from Home Assistant, a number any program writes, or this PC's values. Turn one on for a dial of its own:"), 0);
                    let pc: Vec<(Tog, &'static str)> = crate::live_icon::PC_VALUES
                        .iter()
                        .enumerate()
                        .map(|(i, v)| (Tog::Pc(i as u8), crate::lang::tr(v.label)))
                        .collect();
                    l.toggles(&pc);
                    // Every other live icon, made by hand or on the Live
                    // icons page (one showing two values, say): on the bar
                    // or not.
                    let others: Vec<(usize, String)> = self
                        .form
                        .e
                        .live_icons
                        .iter()
                        .enumerate()
                        .filter(|(_, li)| {
                            !crate::live_icon::PC_VALUES.iter().any(|v| li.name == crate::live_icon::pc_name(v.key))
                        })
                        .map(|(i, li)| (i, live_title(li)))
                        .collect();
                    if !others.is_empty() {
                        l.push(
                            rect(0, l.y, l.cw, l.p(22)),
                            Draw::Text(t!("Your other live icons, on the bar").into(), Tone::Dim),
                        );
                        l.y += l.p(26);
                        for (i, title) in others {
                            l.push(rect(0, l.y, l.cw, l.p(TOGGLE_H)), Draw::ToggleText(Tog::LiveIcon(i as u16), title));
                            l.y += l.p(TOGGLE_H + 2);
                        }
                        l.y += l.p(ROW_GAP);
                    }
                } else {
                    l.note(t!("Dials that show a number, like your PC's CPU or a usage limit, on the bar or in place of an app's icon. Turning them on adds a Live icons page."), 0);
                }
            }
            Block::Tray => {
                let x = l.label(t!("Hidden icons' arrow"));
                l.push(rect(x, l.y, l.p(220).min(l.cw - x), h), Draw::TrayArrow);
                l.next_row();
            }
            Block::Media => {
                l.toggles(&[(Tog::BarMedia, t!("Previous, play and next while something plays"))]);
            }
            Block::System => {
                l.note(
                    t!("Wi-Fi, Bluetooth and volume, and whichever of these you turn on, together in one group."),
                    0,
                );
                l.toggles(&[
                    (Tog::BarVolume, t!("Volume slider beside the speaker")),
                    (Tog::BarOutputs, t!("Output devices, to switch with one click")),
                ]);
                l.push(rect(0, l.y, l.cw, l.p(22)), Draw::Text(t!("Buttons").into(), Tone::Dim));
                l.y += l.p(26);
                l.toggles(&[
                    (Tog::Airplane, t!("Airplane mode: Wi-Fi and Bluetooth off, or back on")),
                    (Tog::NightLight, t!("Night light, on or off")),
                    (Tog::Focus, t!("Do not disturb, on or off")),
                    (Tog::Keyboard, t!("Touch keyboard")),
                    (Tog::Quick, t!("Quick settings: a panel of the above and more")),
                ]);
                l.note(t!("Night light and do not disturb open their Windows settings page where they can't be switched from here. Right-click always opens it."), 0);
                l.push(
                    rect(0, l.y, l.cw, l.p(22)),
                    Draw::Text(t!("Shown only when there's something to show").into(), Tone::Dim),
                );
                l.y += l.p(26);
                let mut shows = vec![
                    (Tog::Camera, t!("Camera, while an app uses it")),
                    (Tog::Mic, t!("Microphone, while an app uses it")),
                    (Tog::Language, t!("Keyboard language, with two or more")),
                    (Tog::AirPods, t!("AirPods battery")),
                ];
                if has_battery() {
                    shows.insert(3, (Tog::PcBattery, t!("Laptop battery")));
                }
                l.toggles(&shows);
                // Their order on the bar.
                let words = if self.form.sys_arrange { t!("Done rearranging") } else { t!("Rearrange these buttons") };
                let rw = l.button_w(words);
                l.push(
                    rect(0, l.y, rw, h),
                    Draw::Button(
                        Act::SysArrange,
                        if self.form.sys_arrange { t!("Done rearranging") } else { t!("Rearrange these buttons") },
                    ),
                );
                l.next_row();
                if self.form.sys_arrange {
                    let order = crate::placement::sys_order(&self.form.e.system_order);
                    let rh = l.p(LIST_ROW);
                    l.push(rect(0, l.y, l.cw, rh * order.len() as i32), Draw::Frame);
                    for i in 0..order.len() {
                        l.push(rect(0, l.y + rh * i as i32, l.cw, rh), Draw::SysRow(i));
                    }
                    l.y += rh * order.len() as i32 + l.p(8);
                    l.note(t!("Left to right on the bar, top to bottom here. The arrows move one; the picture above shows it. Ones that are off keep their place for when they're on."), 0);
                }
            }
            Block::Clock => {
                l.note(t!("The time and date, as your Windows region settings write them."), 0);
            }
            Block::Notifications => {
                l.toggles(&[(Tog::Notifications, t!("Notifications button"))]);
            }
        }
        // Found by a search, a part is one section: its page has results of
        // its own, and there's no bar above to drag it along.
        let searching = !l.query.is_empty();
        if let (Some((pg, words)), false) = (more, searching) {
            l.y += l.p(4);
            l.link(pg, words);
        }
        if !searching {
            l.section(t!("Where it goes"));
        }
        if let Some(i) = Block::ALL.iter().position(|x| *x == b) {
            let x = l.label(t!("Place"));
            l.push(rect(x, l.y, l.p(300).min(l.cw - x), h), Draw::Place(i));
            l.next_row();
        }
        if !searching {
            l.note(t!("Or drag it along the bar above. Parts beside each other never overlap; the apps take the room that's left."), 0);
        }
    }
}

/// A part of the bar let go on Your bar: a click (it hardly moved) picks
/// it; a drag puts it at the nearest gap between parts.
pub(super) fn drop_part(b: Block, from: i32, x: i32) {
    let moved = with_win(|w| {
        if (x - from).abs() < w.p(6) {
            w.home_sel = Some(b);
            w.relayout();
            return false;
        }
        let Some(r) = w.items.iter().find(|it| matches!(it.d, Draw::BarPreview)).map(|it| w.to_client(it.r)) else {
            return false;
        };
        let parts = w.preview_parts(r);
        let Some(br) = block_rect(&parts, b) else { return false };
        let cursor = (br.left + br.right) / 2 + (x - from);
        let Some((zone, index, _)) = w.preview_slots(r, b).into_iter().min_by_key(|(_, _, sx)| (sx - cursor).abs())
        else {
            return false;
        };
        let start_left = w.form.e.start_button.first(w.form.e.bar_edge);
        let places = crate::placement::drop_at(&w.form.e.places, start_left, b, zone, index);
        let changed = places != w.form.e.places;
        w.form.e.places = places;
        w.home_sel = Some(b);
        w.relayout();
        changed
    })
    .unwrap_or(false);
    if moved {
        live();
    }
}

/// Where a block goes: its edge or beside another block.
pub(super) fn place_menu(i: usize) {
    use crate::placement::{Block, Place};
    let b = Block::ALL[i];
    let Some((hwnd, r, cur, fg, bg, dpi)) = with_win(|w| {
        let r = w
            .items
            .iter()
            .find(|it| matches!(it.d, Draw::Place(j) if j == i))
            .map(|it| w.to_client(it.r))
            .unwrap_or_default();
        let cur = w.form.e.places.iter().find(|(x, _)| *x == b).map(|(_, p)| *p).unwrap_or_default();
        (w.hwnd, r, cur, w.theme.fg, w.theme.elev, w.dpi)
    }) else {
        return;
    };
    let mut choices = vec![Place::Default, Place::LeftEdge, Place::RightEdge];
    for a in Block::ALL.into_iter().filter(|a| *a != b) {
        choices.push(Place::LeftOf(a));
        choices.push(Place::RightOf(a));
    }
    use crate::win::menu::Entry;
    let entries: Vec<Entry> = choices
        .iter()
        .enumerate()
        .map(|(n, p)| Entry::Item(n + 1, if *p == cur { format!("{}  \u{2713}", p.label()) } else { p.label() }))
        .collect();
    let mut pt = windows::Win32::Foundation::POINT { x: r.left, y: r.bottom + 2 };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
    }
    let pick = crate::win::menu::popup_at(hwnd, &entries, fg, bg, dpi, (pt.x, pt.y));
    let Some(p) = pick.checked_sub(1).and_then(|n| choices.get(n)).copied() else { return };
    with_win(|w| {
        w.form.e.places.retain(|(x, _)| *x != b);
        if p != Place::Default {
            w.form.e.places.push((b, p));
        }
        w.invalidate();
    });
    live();
}
