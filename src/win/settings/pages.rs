//! The pages for looks, apps, sound, the clock, the tray and the rest, and the
//! menus they open.

use super::*;

impl Win {
    pub(super) fn layout_language(&self, l: &mut L) {
        l.section(t!("Language"));
        // Found by the English too, by someone who can't read the page.
        l.keywords("language english");
        let x = l.label(t!("Language"));
        let name = language_name(&self.form.e.language);
        l.push(rect(x, l.y, (l.width(name) + l.p(44)).min(l.cw - x), l.p(CTRL_H)), Draw::Language);
        l.next_row();
        l.note(
            t!("What NimbleBar itself shows and tells a screen reader. Dates and times follow your region in Windows."),
            l.p(LABEL_W),
        );
    }

    pub(super) fn layout_appearance(&self, l: &mut L) {
        let h = l.p(CTRL_H);
        l.section(t!("Theme"));
        let x = l.label(t!("Theme"));
        let name = crate::lang::tr(crate::theme::by_id(&self.form.e.theme).name);
        l.push(rect(x, l.y, l.width(name) + l.p(44), h), Draw::Theme);
        l.next_row();
        l.toggles(&[(Tog::Follow, t!("Follow Windows light and dark mode"))]);
        l.section(t!("Bar colour"));
        for (label, light, field, pick) in [
            (t!("Dark mode"), false, Field::BarColor, Act::Pick),
            (t!("Light mode"), true, Field::BarColorLight, Act::PickLight),
        ] {
            let x = l.label(label);
            l.push(rect(x, l.y, h, h), Draw::Swatch(light));
            let fx = x + h + l.p(10);
            l.push(rect(fx, l.y, l.p(130), h), Draw::Field(field));
            let bx = fx + l.p(140);
            l.push(rect(bx, l.y, l.button_w(t!("Pick")), h), Draw::Button(pick, t!("Pick")));
            l.next_row();
        }
        l.note(t!("Each is used with the themes of its mode. Leave it empty for the theme's own."), l.p(LABEL_W));
        l.section(t!("Brightness"));
        l.slider(t!("The bar"), Sl::g(config::BAR_BRIGHTNESS));
        l.slider(t!("Text and icons"), Sl::g(config::TEXT_BRIGHTNESS));
        l.note(t!("Dims NimbleBar's own white text and icons."), l.p(LABEL_W));
        l.slider(t!("System control"), Sl::g(config::SYSTEM_ICON_BRIGHTNESS));
        l.note(
            t!("The system control icons (Wi-Fi, Bluetooth, volume and the rest) can go dimmer still."),
            l.p(LABEL_W),
        );
        l.section(t!("Size"));
        l.slider(t!("Global scale"), Sl::g(config::MAIN_ICON_SIZE));
        l.note(t!("Scales the whole bar: icons, clock, spacing and height. The app and tray icons have sizes of their own too."), l.p(LABEL_W));
        l.slider(t!("Bar height"), Sl::g(config::BAR_HEIGHT));
        l.section(t!("Start over"));
        let rw = l.button_w(t!("Reset appearance to defaults"));
        l.push(rect(0, l.y, rw, h), Draw::Button(Act::ResetLook, t!("Reset appearance to defaults")));
        l.next_row();
        l.note(t!("Colours, sizes, brightness and dimming go back to how they started; pins, Home Assistant and everything else stay. The old settings are kept as a backup in the data folder next to nimblebar.exe."), 0);
    }

    pub(super) fn layout_apps(&self, l: &mut L) {
        let h = l.p(CTRL_H);
        let sets = self.form.pin_sets.len();
        if sets > 1 {
            l.section(&tf!("Pinned in \u{201c}{pin_set}\u{201d}", pin_set = self.form.pin_set));
        } else {
            l.section(t!("Pinned"));
        }
        let pins = self.form.e.pins.len();
        let rh = l.p(LIST_ROW);
        let n = pins.max(1) as i32;
        l.push(rect(0, l.y, l.cw, rh * n), Draw::Frame);
        if pins == 0 {
            l.push(
                inset(rect(0, l.y, l.cw, rh), l.p(14), 0),
                Draw::Text(t!("No pinned apps. Right-click an app on the bar to pin it.").into(), Tone::Dim),
            );
        }
        for i in 0..pins {
            l.push(rect(0, l.y + rh * i as i32, l.cw, rh), Draw::Pin(i));
        }
        l.y += rh * n + l.p(12);
        l.note(t!("App order: drag the buttons on the bar."), 0);
        l.toggles(&[(Tog::SyncPins, t!("Follow pins made in Windows"))]);
        let bw = l.button_w(t!("Import my Windows pins"));
        l.push(rect(0, l.y, bw, h), Draw::Button(Act::ImportPins, t!("Import my Windows pins")));
        l.next_row();
        l.note(t!("\"Pin to taskbar\" in Explorer, Start or an installer adds the app here too, and unpinning it there takes it off. Import adds the ones pinned before."), 0);
        l.section(t!("Pin sets"));
        let rh = l.p(LIST_ROW);
        let n = sets as i32;
        if n > 0 {
            l.push(rect(0, l.y, l.cw, rh * n), Draw::Frame);
        }
        for i in 0..sets {
            l.push(rect(0, l.y + rh * i as i32, l.cw, rh), Draw::SetRow(i));
        }
        l.y += if n > 0 { rh * n + l.p(12) } else { 0 };
        if self.form.set_naming {
            let x = l.label(t!("Name the new set"));
            let (sw, cw_) = (l.button_w(t!("Make it")), l.button_w(t!("Cancel")));
            let fw = (l.cw - x - sw - cw_ - l.p(20)).min(l.p(320));
            l.push(rect(x, l.y, fw, h), Draw::Field(Field::PinSetName));
            l.push(rect(x + fw + l.p(10), l.y, sw, h), Draw::Accent(Act::CreatePinSet, t!("Make it")));
            l.push(rect(x + fw + sw + l.p(20), l.y, cw_, h), Draw::Button(Act::CancelPinSet, t!("Cancel")));
            l.next_row();
            l.note(
                t!("It starts as a copy of the set on the bar now and goes on the bar, to change from there."),
                l.p(LABEL_W),
            );
        } else {
            let bw = l.button_w(t!("New pin set..."));
            l.push(rect(0, l.y, bw, h), Draw::Button(Act::NewPinSet, t!("New pin set...")));
            l.next_row();
        }
        l.note(t!("A pin set is what's pinned, the apps' order, and the spacers and dividers among them: one for school, another for work. Pinning, unpinning and dragging change the set that's on the bar as they happen, so there's nothing to save. Versions and Reset all settings leave pin sets alone. With more than one, the bar's right-click menu switches between them, and an app's has Pin on every pin set."), 0);
        l.section(t!("App buttons"));
        l.slider(t!("Icon size"), Sl::g(config::APP_ICON_SIZE));
        l.slider(t!("Button width"), Sl::g(config::APP_WIDTH));
        l.note(t!("The icon plus the room around it, so it sets the gap between apps."), l.p(LABEL_W));
        l.slider(t!("Dim icons"), Sl::g(config::APP_DIM));
        l.note(
            t!("Darkens every app's icon. Right-click an app, Icon brightness, to set one on its own."),
            l.p(LABEL_W),
        );
        l.toggles(&[(Tog::Playing, t!("A small speaker on apps playing sound"))]);
        l.keywords(t!("badge unread count overlay download progress tooltip name label hover"));
        l.toggles(&[
            (Tog::Badges, t!("Badges and progress that apps show on their button")),
            (Tog::HoverNames, t!("Names when the pointer rests on an app or a tray icon")),
        ]);
        l.section(t!("Arranging"));
        l.keywords(t!("drag move order lock spacer divider separator"));
        l.toggles(&[(Tog::DragRearrange, t!("Enable click and drag to rearrange icons"))]);
        l.note(t!("App buttons, spacers, dividers and tray icons move by dragging. Turn it off to lock them once they're right. Right-click the bar to add a spacer or a divider between apps; right-click one to remove it."), 0);
        let custom = self.custom_app_icons();
        if !custom.is_empty() {
            l.section(t!("Apps with icons of your own"));
            l.keywords(t!("live icon image replace"));
            for line in custom {
                l.push(rect(0, l.y, l.cw, l.p(24)), Draw::Text(line, Tone::Normal));
                l.y += l.p(26);
            }
            l.y += l.p(6);
            if self.form.e.live_on {
                l.note(t!("Right-click an app on the bar, Change icon, to change one. A live icon's look and what it shows are on the Live icons page."), 0);
                l.link(Page::Live, t!("Live icons"));
            } else {
                l.note(t!("Right-click an app on the bar, Change icon, to change one. Live icons are turned off, so apps given one show their own icon."), 0);
            }
        }
        l.section(t!("Lines under apps"));
        l.slider(t!("Running"), Sl::g(config::RUNNING_WIDTH));
        l.slider(t!("Focused"), Sl::g(config::FOCUSED_WIDTH));
        l.slider(t!("Thickness"), Sl::g(config::LINE_HEIGHT));
        l.slider(t!("From the bottom"), Sl::g(config::LINE_GAP));
        l.slider(t!("Focused brightness"), Sl::g(config::ACTIVE_INDICATOR));
        l.note(t!("At 0% the focused app's line matches a running app's."), l.p(LABEL_W));
        l.colour_row(t!("Colour"), Field::LineColour);
        l.note(t!("Empty uses the theme's greys; \"accent\" uses the theme's accent."), l.p(LABEL_W));
        l.section(t!("Starting an app"));
        let th_ = l.p(LAUNCH_H);
        l.push(rect(0, l.y, l.cw.min(l.p(640)), th_), Draw::Launch);
        l.y += th_ + l.p(ROW_GAP);
        l.note(t!("How a button shows that its app is starting, from the click until its window appears. Each example plays here."), 0);
        l.section(t!("Clicks and keys"));
        let x = l.label(t!("Middle-click an app"));
        l.push(rect(x, l.y, l.p(280).min(l.cw - x), h), Draw::MiddleClick);
        l.next_row();
        let x = l.label(t!("Wheel on an app"));
        l.push(rect(x, l.y, l.p(420).min(l.cw - x), h), Draw::AppWheel);
        l.next_row();
        l.toggles(&[
            (Tog::DragToApp, t!("Drag a file onto an app to bring it forward")),
            (Tog::WinNumbers, t!("Win+1 to 9, Win+T and Win+B use this bar")),
        ]);
        l.section(t!("Grouping"));
        l.toggles(&[(Tog::Group, t!("Group windows of the same app"))]);
        self.layout_grouping(l);
        l.section(t!("Window previews"));
        l.toggles(&[(Tog::Previews, t!("Window previews on hover"))]);
        if self.form.e.previews {
            l.toggles(&[(Tog::PreviewTitles, t!("Show window titles"))]);
            let x = l.label(t!("Delay"));
            l.push(rect(x, l.y, l.p(80), h), Draw::Field(Field::PreviewDelay));
            l.push(rect(x + l.p(90), l.y, l.p(60), h), Draw::Text("ms".into(), Tone::Dim));
            l.next_row();
            l.note(t!("0 shows them as soon as the pointer is on an app."), l.p(LABEL_W));
            l.slider(t!("Size"), Sl::g(config::PREVIEW_SIZE));
            l.slider(t!("Padding"), Sl::g(config::PREVIEW_PADDING));
        }
    }

    pub(super) fn layout_sound(&self, l: &mut L) {
        let h = l.p(CTRL_H);
        l.section(t!("Volume and media"));
        l.keywords(t!("volume audio speaker media music"));
        l.toggles(&[(Tog::BarVolume, t!("Volume slider beside the speaker"))]);
        if self.form.e.bar_volume {
            l.slider(t!("Slider width"), Sl::g(config::VOL_BAR_WIDTH));
        }
        l.toggles(&[(Tog::BarMedia, t!("Previous, play and next while something plays"))]);
        if self.form.e.bar_media {
            l.slider(t!("Media brightness"), Sl::g(config::MEDIA_BRIGHTNESS));
        }
        l.toggles(&[(Tog::NowPlaying, t!("Now playing in the volume panel"))]);
        self.layout_volume_hidden(l);
        l.section(t!("Switching devices"));
        l.keywords(t!("headphones speakers bluetooth output microphone mic"));
        l.toggles(&[
            (Tog::BarOutputs, t!("Output devices on the bar, to switch with one click")),
            (Tog::SwitchMic, t!("Switch the microphone too, when the device has one")),
            (Tog::SwitcherPaired, t!("Offer Bluetooth devices that aren't connected")),
        ]);
        if self.form.e.switcher_paired {
            l.toggles(&[(Tog::SwitcherRecent, t!("Include ones used in the last month"))]);
            l.note(t!("Tick any others you use. In the switcher, a click on one connects it and switches to it. Right-click any device there to hide it."), 0);
            if self.form.paired.is_empty() {
                l.note(t!("No paired Bluetooth headphones or speakers found."), 0);
            } else {
                let (gap, ch) = (l.p(8), l.p(CTRL_H));
                let mut x = 0;
                for (i, name) in self.form.paired.iter().enumerate() {
                    let w = l.button_w(name);
                    if x > 0 && x + w > l.cw {
                        x = 0;
                        l.y += ch + gap;
                    }
                    l.push(rect(x, l.y, w, ch), Draw::Paired(i));
                    x += w + gap;
                }
                l.y += ch + l.p(ROW_GAP + 4);
            }
        }
        if !self.form.outs.is_empty() {
            l.section(t!("Device icons"));
            l.note(t!("Icons for the device buttons at the bottom of the volume panel. Hidden leaves a device out of the switcher; choosing an icon brings it back."), 0);
            for (i, (name, _)) in self.form.outs.iter().enumerate() {
                let x = l.p(LABEL_W);
                l.push(rect(0, l.y, x - l.p(8), h), Draw::Text(name.clone(), Tone::Normal));
                l.push(rect(x, l.y, (l.cw - x).min(l.p(420)), h), Draw::OutDev(i));
                l.next_row();
            }
        }
        l.section(t!("Bluetooth recovery"));
        l.keywords(t!("pair, devices, airpods, headphones"));
        l.toggles(&[(Tog::BluetoothRescue, t!("Pause and reconnect when Bluetooth headphones drop out"))]);
        l.note(t!("Pauses what's playing, reconnects them, and carries on if they're back within 10 minutes. Works with any Bluetooth headphones or speaker."), 0);
    }

    pub(super) fn layout_clock(&self, l: &mut L) {
        let h = l.p(CTRL_H);
        l.section(t!("Clock"));
        l.slider(t!("Time size"), Sl::g(config::CLOCK_SIZE));
        l.slider(t!("Date size"), Sl::g(config::DATE_SIZE));
        l.slider(t!("Date brightness"), Sl::g(config::DATE_BRIGHTNESS));
        l.note(
            t!("The time and date follow your Windows region settings: 12 or 24 hour, and the short date."),
            l.p(LABEL_W),
        );
        self.layout_batteries(l);
        if self.form.toggle(Tog::AirPods) {
            l.section(t!("AirPods"));
            let x = l.label(t!("Charging case"));
            l.push(rect(x, l.y, l.p(440).min(l.cw - x), h), Draw::AirPodsCase);
            l.next_row();
            l.note(t!("AirPods are read from what they broadcast nearby. The case only broadcasts while it's open, so its last level stays, greyed when old."), 0);
        }
    }

    /// Whether the bar stays on screen: asked on the welcome, and changed on
    /// Behaviour.
    pub(super) fn layout_stay(&self, l: &mut L) {
        let x = l.label(t!("The bar"));
        l.push(rect(x, l.y, l.p(380).min(l.cw - x), l.p(CTRL_H)), Draw::Stay);
        l.next_row();
        l.note(t!("On screen, maximised windows stop at it, and it gives way to a full-screen video or game. Hidden, it comes up when the pointer touches its edge of the screen."), l.p(LABEL_W));
    }

    /// The daily check: on the Advanced page, and asked once at the end of
    /// the guided setup.
    pub(super) fn layout_daily_check(&self, l: &mut L) {
        l.toggles(&[(
            Tog::CheckUpdates,
            t!("Check once a day, and show a button on the bar when a bigger update is out"),
        )]);
        l.note(t!("A check asks GitHub, where NimbleBar is published, for the newest version. Nothing is downloaded or installed until you click. Installing saves your settings and restarts the bar. The button shows for a bigger update (1.1 after 1.0); smaller ones (1.0.1) only show here, when you check."), 0);
    }

    pub(super) fn layout_behaviour(&self, l: &mut L) {
        l.section(t!("Startup"));
        l.toggles(&[(Tog::Autostart, t!("Start with Windows"))]);
        self.layout_language(l);
        l.section(t!("Showing the bar"));
        self.layout_stay(l);
        let x = l.label(t!("Edge of the screen"));
        l.push(rect(x, l.y, l.p(380).min(l.cw - x), l.p(CTRL_H)), Draw::BarEdge);
        l.next_row();
        if self.form.e.bar_edge.vertical() {
            l.note(t!("At a side of the screen Start is at the top. Where a setting says left, the bar has it nearer the top; right is nearer the bottom."), l.p(LABEL_W));
        }
        l.toggles(&[
            (Tog::Borderless, t!("Reveal over borderless games")),
            (Tog::Peek, t!("Peek at the desktop on the corner strip")),
        ]);
        l.section(t!("Monitors"));
        l.toggles(&[(Tog::AllMonitors, t!("A bar on every monitor"))]);
        if self.form.e.all_monitors {
            l.toggles(&[(Tog::MonitorApps, t!("Other monitors show only their own windows"))]);
        }
        l.section(t!("Panels on hover"));
        l.toggles(&[(Tog::HoverPanels, t!("Open a button's panel on hover, without a click"))]);
        l.note(t!("Off: a click opens it, also on the volume button, which otherwise mutes. Window previews and light sliders have settings of their own."), 0);
        l.toggles(&[(Tog::DeadZone, t!("Keep the open panel when the pointer clips the next button's corner"))]);
        if self.form.e.dead_zone {
            l.slider(t!("Corner size"), Sl::g(config::DEAD_ZONE_SIZE));
        }
        l.note(t!("Moving from one button to the next switches panels at once. With this on, the top corner of the button beside the open panel's own is rounded off: crossing it on the way up to the panel keeps that panel open."), 0);
        self.layout_items(l);
        l.section(t!("Features"));
        l.toggles(&[(Tog::LiveOn, t!("Live icons: dials that show a number"))]);
        if cfg!(feature = "home-assistant") || cfg!(feature = "hue") {
            l.toggles(&[(Tog::SmartHome, t!("Smart home buttons and light sliders (Home Assistant, Philips Hue)"))]);
        }
        l.note(t!("Each adds a page of its own while it's on. Nothing connects to a smart home until you set it up there."), 0);
    }

    pub(super) fn layout_advanced(&self, l: &mut L) {
        let h = l.p(CTRL_H);
        // First: the bar's button for a new version opens this page.
        l.section(t!("Updates"));
        {
            use crate::win::update::Stage;
            let stage = crate::win::update::stage();
            l.note(&stage.words(), 0);
            match stage {
                Stage::Checking | Stage::Installing(..) => {}
                Stage::Found(_) => {
                    let w = l.button_w(t!("Install and restart"));
                    l.push(rect(0, l.y, w, h), Draw::Accent(Act::UpdateInstall, t!("Install and restart")));
                    l.next_row();
                }
                Stage::InPlace(_) => {
                    let w = l.button_w(t!("Restart now"));
                    l.push(rect(0, l.y, w, h), Draw::Accent(Act::RestartNow, t!("Restart now")));
                    l.next_row();
                }
                Stage::Idle | Stage::Newest | Stage::Failed(_) => {
                    let w = l.button_w(t!("Check for updates"));
                    l.push(rect(0, l.y, w, h), Draw::Button(Act::UpdateCheck, t!("Check for updates")));
                    l.next_row();
                }
            }
            self.layout_daily_check(l);
        }
        l.section(t!("Backup and settings file"));
        l.note(t!("One file with all your settings, pins, icons and saved versions, as last saved. It also holds your smart home keys, so keep it to yourself. Files you keep outside NimbleBar's own folders aren't in it."), 0);
        let (bw, iw) = (l.button_w(t!("Back up...")), l.button_w(t!("Import a backup...")));
        l.push(rect(0, l.y, bw, h), Draw::Button(Act::Backup, t!("Back up...")));
        l.push(rect(bw + l.p(10), l.y, iw, h), Draw::Button(Act::Import, t!("Import a backup...")));
        l.next_row();
        l.note(t!("Everything on these pages is kept in nimblebar.ini, in the settings folder next to nimblebar.exe. Edit it while this window is closed: saving here writes these pages' settings over it."), 0);
        let iw = l.button_w(t!("Open nimblebar.ini"));
        l.push(rect(0, l.y, iw, h), Draw::Button(Act::OpenIni, t!("Open nimblebar.ini")));
        l.next_row();
        // Here rather than on the bar's right-click menu.
        l.section(t!("Troubleshooting"));
        l.note(t!("NimbleBar's log says what it did and why: what to look at when something seems wrong."), 0);
        let (lw, ww) = (l.button_w(t!("Open the log")), l.button_w(t!("Windows taskbar settings")));
        l.push(rect(0, l.y, lw, h), Draw::Button(Act::OpenLog, t!("Open the log")));
        l.push(rect(lw + l.p(10), l.y, ww, h), Draw::Button(Act::WinTaskbar, t!("Windows taskbar settings")));
        l.next_row();
        l.toggles(&[
            (Tog::Trace, t!("Log reveal and hide timings")),
            (Tog::ShowDeadZones, t!("Outline the corner dead zones on the bar")),
        ]);
        l.note(
            t!("The outlines show, in red, the corner of each hover button that keeps a neighbour's panel open."),
            0,
        );
        // The notice the licence asks a program to show.
        l.section(t!("About"));
        l.note(concat!("NimbleBar ", env!("CARGO_PKG_VERSION"), ". Copyright (C) 2026 SoftFreedom."), 0);
        l.note(t!("Free software under the GNU General Public License, version 3 or later: you may share and change it under that licence. It comes with no warranty. The licence is the file LICENSE, next to nimblebar.exe."), 0);
    }

    pub(super) fn layout_tray(&self, l: &mut L) {
        l.section(t!("Look"));
        l.slider(t!("Tray icons"), Sl::g(config::TRAY_ICON_SIZE));
        let x = l.label(t!("Hidden icons' arrow"));
        l.push(rect(x, l.y, l.p(220).min(l.cw - x), l.p(CTRL_H)), Draw::TrayArrow);
        l.next_row();
        l.note(t!("The arrow that opens the icons put away: on the tray's left or its right."), l.p(LABEL_W));
        l.slider(t!("Dim tray icons"), Sl::g(config::TRAY_DIM));
        l.note(t!("Darkens every tray icon. An app's own setting below wins: Never dimmed keeps it bright."), 0);
        l.section(t!("Tray apps"));
        let names = self.trows.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" ");
        l.keywords(&names);
        l.note(t!("Changes apply straight away."), 0);
        if self.trows.is_empty() {
            l.note(t!("No tray icons seen yet."), 0);
        }
        if !self.trows.is_empty() {
            let (bw, h) = (l.button_w(t!("Match Windows' taskbar")), l.p(CTRL_H));
            l.push(rect(0, l.y, bw, h), Draw::Button(Act::TrayMatch, t!("Match Windows' taskbar")));
            l.next_row();
            l.note(t!("Puts each icon on the bar or behind the arrow, as Windows has it. Hidden ones stay hidden."), 0);
        }
        let rh = l.p(TRAY_ROW);
        let n = self.trows.len() as i32;
        if n > 0 {
            l.push(rect(0, l.y, l.cw, rh * n), Draw::Frame);
        }
        for i in 0..self.trows.len() {
            l.push(rect(0, l.y + rh * i as i32, l.cw, rh), Draw::TrayRow(i));
        }
        l.y += rh * n + l.p(12);
        l.note(
            t!("Order: the arrows, or drag icons on the bar. Shift+right-click an icon on the bar for a quick hide."),
            0,
        );
        if !self.tgroups.is_empty() {
            l.section(t!("Groups"));
            l.note(t!("Icons in a group sit side by side. Behind its own arrow, a group shows as one button that opens it."), 0);
            for g in 0..self.tgroups.len() {
                l.push(rect(0, l.y, l.cw, l.p(CTRL_H)), Draw::GroupRow(g));
                l.next_row();
            }
        }
    }

    /// System control row's up and down arrows, at its right.
    pub(super) fn sys_row_parts(&self, r: RECT) -> (RECT, RECT) {
        let h = self.p(CTRL_H);
        let y = r.top + (r.bottom - r.top - h) / 2;
        let w = self.p(28);
        (rect(r.right - self.p(8) - w * 2 - self.p(6), y, w, h), rect(r.right - self.p(8) - w, y, w, h))
    }

    /// A Tray page row's parts: (place switch, group button, up, down,
    /// forget), right to left from the row's right edge.
    pub(super) fn tray_parts(&self, r: RECT) -> (RECT, RECT, RECT, RECT, RECT, RECT) {
        let h = self.p(CTRL_H);
        let y = r.top + (r.bottom - r.top - h) / 2;
        let mut x = r.right - self.p(8);
        let mut take = |w: i32| {
            x -= w;
            let rr = rect(x, y, w, h);
            x -= self.p(6);
            rr
        };
        let forget = take(self.p(56));
        let down = take(self.p(28));
        let up = take(self.p(28));
        let group = take(self.p(112));
        let place = take(self.p(216));
        let look = take(self.p(88));
        (place, group, up, down, forget, look)
    }
}

/// A pin's name in the list, from its line.
pub(super) fn pin_name(line: &str) -> String {
    let p = config::split_pin(line).0;
    if p.to_ascii_lowercase().starts_with("shell:") {
        p.rsplit('\\').next().unwrap_or(p).split('!').next().unwrap_or(p).to_string()
    } else {
        Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string())
    }
}

/// Whether this PC has a battery: a laptop. A desktop isn't offered the
/// laptop battery at all.
pub(super) fn has_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut st = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut st) }.is_ok()
        && crate::power::Status::from_raw(
            st.ACLineStatus,
            st.BatteryFlag,
            st.BatteryLifePercent,
            st.BatteryLifeTime,
            st.SystemStatusFlag,
        )
        .is_some()
}

/// Apply `f` to the Tray page's row `i` and lay the page out again.
pub(super) fn tray_row_do(i: usize, f: impl FnOnce(&str)) {
    let Some(key) = with_win(|w| w.trows.get(i).map(|t| t.key.clone())).flatten() else { return };
    f(&key);
    relayout();
}

/// "Last seen today", "yesterday", "3 days ago", or a date.
pub(super) fn last_seen_text(secs: u64) -> String {
    if secs == 0 {
        return t!("Not running").into();
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = now.saturating_sub(secs) / 86_400;
    match days {
        0 => t!("Not running; last seen today").into(),
        1 => t!("Not running; last seen yesterday").into(),
        d => tf!("Not running; last seen {d} days ago", d = d),
    }
}

/// The group dropdown on a Tray page row: no group, an existing group, or
/// a new one.
pub(super) fn pick_tray_group(i: usize) {
    let Some((hwnd, r, key, cur, fg, bg, dpi)) = with_win(|w| {
        let r = w
            .items
            .iter()
            .find(|it| matches!(it.d, Draw::TrayRow(j) if j == i))
            .map(|it| w.tray_parts(w.to_client(it.r)).1)
            .unwrap_or_default();
        let t = w.trows.get(i)?;
        Some((w.hwnd, r, t.key.clone(), t.group.clone(), w.theme.fg, w.theme.elev, w.dpi))
    })
    .flatten() else {
        return;
    };
    use crate::win::menu::Entry;
    let groups = tray::groups();
    let tick = |on: bool, s: &str| if on { format!("{s}  \u{2713}") } else { s.to_string() };
    let mut entries = vec![Entry::Item(1, tick(cur.is_none(), t!("No group")))];
    if !groups.is_empty() {
        entries.push(Entry::Separator);
    }
    for (n, (g, _)) in groups.iter().enumerate() {
        entries.push(Entry::Item(10 + n, tick(cur.as_deref() == Some(g.as_str()), g)));
    }
    entries.push(Entry::Separator);
    let new_name = tray::new_group_name();
    entries.push(Entry::Item(2, tf!("New group ({new_name})", new_name = new_name)));
    let mut pt = windows::Win32::Foundation::POINT { x: r.left, y: r.bottom + 2 };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
    }
    match crate::win::menu::popup_at(hwnd, &entries, fg, bg, dpi, (pt.x, pt.y)) {
        0 => return,
        1 => tray::set_group(&key, None),
        2 => tray::set_group(&key, Some(&new_name)),
        n => {
            if let Some((g, _)) = n.checked_sub(10).and_then(|n| groups.get(n)) {
                tray::set_group(&key, Some(g));
            }
        }
    }
    relayout();
}

/// The Tray page's icon menu for row `i`: choose an image file to draw
/// instead of the app's icon (a dimmer one, say), go back
/// to the app's own, or dim either one.
pub(super) fn pick_tray_look(i: usize) {
    let Some((hwnd, r, key, custom, dim, fg, bg, dpi)) = with_win(|w| {
        let r = w
            .items
            .iter()
            .find(|it| matches!(it.d, Draw::TrayRow(j) if j == i))
            .map(|it| w.tray_parts(w.to_client(it.r)).5)
            .unwrap_or_default();
        let t = w.trows.get(i)?;
        Some((w.hwnd, r, t.key.clone(), t.custom.clone(), t.dim, w.theme.fg, w.theme.elev, w.dpi))
    })
    .flatten() else {
        return;
    };
    use crate::win::menu::Entry;
    let tick = |on: bool, s: &str| if on { format!("{s}  \u{2713}") } else { s.to_string() };
    let mut entries =
        vec![Entry::Item(3, t!("Make an icon...").into()), Entry::Item(1, t!("Choose a picture...").into())];
    if custom.is_some() {
        entries.push(Entry::Item(2, t!("Use the app's own icon").into()));
    }
    entries.push(Entry::Separator);
    // 0 follows the setting for all tray icons; NEVER_DIM keeps this one
    // bright even when the rest are dimmed.
    const DIMS: [u8; 7] = [0, crate::tray_layout::NEVER_DIM, 10, 20, 30, 40, 50];
    for (n, d) in DIMS.iter().enumerate() {
        let label = match *d {
            0 => t!("Same as all tray icons").to_string(),
            crate::tray_layout::NEVER_DIM => t!("Never dimmed").to_string(),
            d => tf!("Dim {d}%", d = d),
        };
        entries.push(Entry::Item(10 + n, tick(dim == *d, &label)));
    }
    let mut pt = windows::Win32::Foundation::POINT { x: r.left, y: r.bottom + 2 };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
    }
    match crate::win::menu::popup_at(hwnd, &entries, fg, bg, dpi, (pt.x, pt.y)) {
        0 => return,
        1 => {
            if let Some(t) = tray::target_by_key(&key) {
                open_icon_maker(t, false, None);
                show_chooser();
            }
            return;
        }
        2 => tray::set_look(&key, None, dim),
        3 => {
            if let Some(t) = tray::target_by_key(&key) {
                open_icon_maker(t, false, None);
            }
            return;
        }
        n => {
            if let Some(d) = n.checked_sub(10).and_then(|n| DIMS.get(n)) {
                tray::set_look(&key, custom, *d);
            }
        }
    }
    relayout();
}

pub(super) fn pick_theme() {
    let Some((hwnd, r, cur, fg, bg, dpi)) = with_win(|w| {
        let r = w.items.iter().find(|it| matches!(it.d, Draw::Theme)).map(|it| w.to_client(it.r)).unwrap_or_default();
        (w.hwnd, r, w.form.e.theme.clone(), w.theme.fg, w.theme.elev, w.dpi)
    }) else {
        return;
    };
    use crate::win::menu::Entry;
    let mut entries = Vec::new();
    let mut last = "";
    for (i, t) in crate::theme::THEMES.iter().enumerate() {
        if !last.is_empty() && t.group != last {
            entries.push(Entry::Separator);
        }
        last = t.group;
        entries.push(Entry::Item(
            i + 1,
            if t.id == cur {
                format!("{}  \u{2713}", crate::lang::tr(t.name))
            } else {
                crate::lang::tr(t.name).to_string()
            },
        ));
    }
    let mut pt = windows::Win32::Foundation::POINT { x: r.left, y: r.bottom + 2 };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
    }
    let cmd = crate::win::menu::popup_at(hwnd, &entries, fg, bg, dpi, (pt.x, pt.y));
    if let Some(t) = cmd.checked_sub(1).and_then(|i| crate::theme::THEMES.get(i)) {
        with_win(|w| {
            w.form.e.theme = t.id.to_string();
            w.theme = crate::win::app::theme_now(t.id, false);
            w.apply_theme();
            w.relayout();
        });
    }
    live();
}

/// A language of the settings file, by its own name.
pub(super) fn language_name(code: &str) -> &'static str {
    crate::lang::choices().find(|(c, _)| c.eq_ignore_ascii_case(code)).map_or(t!("Same as Windows"), |(_, name)| name)
}

pub(super) fn pick_language() {
    let Some((hwnd, r, cur, fg, bg, dpi)) = with_win(|w| {
        let r =
            w.items.iter().find(|it| matches!(it.d, Draw::Language)).map(|it| w.to_client(it.r)).unwrap_or_default();
        (w.hwnd, r, language_name(&w.form.e.language), w.theme.fg, w.theme.elev, w.dpi)
    }) else {
        return;
    };
    use crate::win::menu::Entry;
    let item = |id: usize, name: &str| {
        Entry::Item(id, if name == cur { format!("{name}  \u{2713}") } else { name.to_string() })
    };
    let mut entries = vec![item(1, t!("Same as Windows")), Entry::Separator];
    entries.extend(crate::lang::choices().enumerate().map(|(i, (_, name))| item(i + 2, name)));
    let mut pt = windows::Win32::Foundation::POINT { x: r.left, y: r.bottom + 2 };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
    }
    let code = match crate::win::menu::popup_at(hwnd, &entries, fg, bg, dpi, (pt.x, pt.y)) {
        0 => return,
        1 => "",
        n => crate::lang::choices().nth(n - 2).map_or("", |(code, _)| code),
    };
    with_win(|w| {
        w.form.e.language = code.to_string();
        w.relayout();
    });
    live();
}

/// NimbleBar speaks another language than when the window was drawn.
pub(super) fn spoken() {
    let Some((hwnd, old, edits)) = with_win(|w| {
        let old = std::mem::replace(&mut w.fonts, Fonts::new(w.dpi));
        w.form.status.clear();
        w.relayout();
        (w.hwnd, old, w.edits.clone())
    }) else {
        return;
    };
    let body = with_win(|w| w.fonts.body).unwrap_or_default();
    for (f, h) in edits {
        let cue = wide(f.cue());
        unsafe {
            SendMessageW(h, WM_SETFONT, Some(WPARAM(body.0 as usize)), Some(LPARAM(1)));
            SendMessageW(h, EM_SETCUEBANNER, Some(WPARAM(0)), Some(LPARAM(cue.as_ptr() as isize)));
        }
    }
    old.delete();
    let title = wide(t!("NimbleBar settings"));
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(title.as_ptr()));
    }
}
