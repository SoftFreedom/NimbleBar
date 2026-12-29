//! What the window's text boxes, switches and sliders read and change.

use super::*;

impl Field {
    /// Control ids from 200, clear of IDOK/IDCANCEL (sent by the dialog keys).
    pub(super) fn id(self) -> i32 {
        200 + FIELDS.iter().position(|f| *f == self).unwrap_or(0) as i32
    }

    /// A live icon layer's colour box: its place in `config::LIVE_LAYERS`.
    pub(super) fn live_layer(self) -> usize {
        match self {
            Field::LiveGoneColour => 1,
            Field::LiveUsedColour => 2,
            Field::LiveAheadColour => 3,
            Field::LiveLetterColour => 4,
            _ => 0,
        }
    }

    pub(super) fn from_id(id: i32) -> Option<Field> {
        FIELDS.get((id - 200).max(0) as usize).copied().filter(|f| f.id() == id)
    }

    pub(super) fn cue(self) -> &'static str {
        match self {
            Field::BarColor => "#0F0F10",
            Field::BarColorLight => "#F3F3F3",
            Field::ItemName => t!("What the menu says"),
            Field::ItemOpens => t!("A program, file, folder or web address"),
            Field::ItemOptions => t!("Usually empty"),
            Field::BatteryName => t!("Empty for the device's own name"),
            Field::HueBridge => "192.168.1.30",
            Field::Url => "http://homeassistant.local:8123",
            Field::Token => t!("Paste a long-lived access token"),
            Field::MainLight => "light.living_room",
            Field::IconSearch => t!("Search icons: light, fan, power..."),
            Field::Label => t!("Shown when you hover over the button"),
            Field::Entity => "switch.reading_lamp",
            Field::Sliders => "light.living_room",
            Field::Data => "{\"variables\":{\"seconds\":30}}",
            Field::PreviewDelay => "0",
            Field::PhoneBattery => "sensor.my_phone_battery_level",
            Field::PhoneHome => "binary_sensor.my_phone_home",
            Field::MakerText => "A1",
            Field::MakerColour => "#RRGGBB",
            Field::LineColour => t!("accent, or #6FA8DC"),
            Field::LiveTrackColour
            | Field::LiveGoneColour
            | Field::LiveUsedColour
            | Field::LiveAheadColour
            | Field::LiveLetterColour => t!("the icon's own, or #E03030"),
            Field::Search => t!("Find a setting  (Ctrl+F)"),
            Field::VersionName => t!("Gaming, Work, Before the big change..."),
            Field::PinSetName => t!("School, Work, Gaming..."),
            Field::LiveLetter => "CPU",
            Field::LiveInner | Field::LiveOuter => t!("system.cpu, sensor.name or value.name"),
            Field::LiveInnerGone | Field::LiveOuterGone => t!("Optional: sensor.name or value.name"),
            Field::LiveColour => "#RRGGBB",
            Field::LiveGone | Field::LiveAhead | Field::LiveTrack | Field::LiveLetterCol => {
                t!("as for every live icon")
            }
        }
    }
}

impl Sl {
    /// A setting's own slider.
    pub(super) fn g(r: config::Range) -> Sl {
        Sl(r, false)
    }

    /// One of the live icon look's sliders for the chosen live icon's own
    /// look.
    pub(super) fn own(r: config::Range) -> Sl {
        Sl(r, true)
    }

    pub(super) fn range(self) -> config::Range {
        self.0
    }

    pub(super) fn get(self, e: &Editable, sel: Option<usize>) -> u8 {
        if self.1 {
            if let Some(look) = sel.and_then(|i| e.live_icons.get(i)).and_then(|l| l.look) {
                return look.get(self.0.i - config::LIVE_TRACK_OPACITY.i).copied().unwrap_or(self.0.default);
            }
        }
        e.sliders.get(self.0)
    }

    pub(super) fn set(self, e: &mut Editable, sel: Option<usize>, v: u8) {
        if self.1 {
            if let Some(look) = sel.and_then(|i| e.live_icons.get_mut(i)).and_then(|l| l.look.as_mut()) {
                if let Some(x) = look.get_mut(self.0.i - config::LIVE_TRACK_OPACITY.i) {
                    *x = self.0.clamp(v as i32);
                }
            }
            return;
        }
        e.sliders.set(self.0, v)
    }

    pub(super) fn text(self, v: u8) -> String {
        if matches!(
            self.0.key,
            "tray_icon_size"
                | "clock_size"
                | "date_size"
                | "preview_padding"
                | "volume_bar_width"
                | "dead_zone_size"
                | "running_width"
                | "focused_width"
                | "line_height"
                | "line_gap"
                | "app_width"
                | "app_icon_size"
        ) {
            format!("{v} px")
        } else {
            format!("{v}%")
        }
    }
}

impl Form {
    pub(super) fn button(&self) -> Option<&ButtonDef> {
        self.sel.and_then(|i| self.e.buttons.get(i))
    }

    pub(super) fn button_mut(&mut self) -> Option<&mut ButtonDef> {
        self.sel.and_then(|i| self.e.buttons.get_mut(i))
    }

    /// The live icon chosen on the Live icons page.
    pub(super) fn live(&self) -> Option<&crate::live_icon::LiveIcon> {
        self.live_sel.and_then(|i| self.e.live_icons.get(i))
    }

    pub(super) fn live_mut(&mut self) -> Option<&mut crate::live_icon::LiveIcon> {
        self.live_sel.and_then(|i| self.e.live_icons.get_mut(i))
    }

    pub(super) fn text(&self, f: Field) -> String {
        let b = self.button();
        let bt = |g: fn(&ButtonDef) -> &String| b.map(|b| g(b).clone()).unwrap_or_default();
        match f {
            Field::BarColor => self.e.bar_color.clone(),
            Field::BarColorLight => self.e.bar_color_light.clone(),
            Field::ItemName | Field::ItemOpens | Field::ItemOptions | Field::BatteryName => self.picker_text(f),
            Field::HueBridge => self.e.hue_bridge.clone(),
            Field::Url => self.e.ha_url.clone(),
            Field::Token => self.token.clone(),
            Field::MainLight => self.e.main_light.clone(),
            Field::IconSearch => self.query.clone(),
            Field::Label => bt(|b| &b.label),
            Field::Entity => bt(|b| &b.entity),
            Field::Sliders => bt(|b| &b.sliders),
            Field::Data => bt(|b| &b.data),
            Field::PreviewDelay => self.e.preview_delay.to_string(),
            Field::PhoneBattery => self.e.phone_battery.clone(),
            Field::PhoneHome => self.e.phone_home.clone(),
            Field::MakerText => self.maker.as_ref().map(|m| m.spec.text.clone()).unwrap_or_default(),
            Field::MakerColour => self.maker.as_ref().map(|m| m.colour.clone()).unwrap_or_default(),
            Field::LineColour => self.e.line_color.clone(),
            Field::LiveTrackColour
            | Field::LiveGoneColour
            | Field::LiveUsedColour
            | Field::LiveAheadColour
            | Field::LiveLetterColour => self.e.live_colors[f.live_layer()].clone(),
            Field::Search => self.search.clone(),
            Field::VersionName => self.version_name.clone(),
            Field::PinSetName => self.set_name.clone(),
            Field::LiveLetter
            | Field::LiveInner
            | Field::LiveInnerGone
            | Field::LiveOuter
            | Field::LiveOuterGone
            | Field::LiveColour
            | Field::LiveGone
            | Field::LiveAhead
            | Field::LiveTrack
            | Field::LiveLetterCol => {
                let hex = |c: Rgb| format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2);
                let Some(l) = self.live() else { return String::new() };
                match f {
                    Field::LiveLetter => l.letter.clone(),
                    Field::LiveInner => l.inner.clone().unwrap_or_default(),
                    Field::LiveInnerGone => l.inner_elapsed.clone().unwrap_or_default(),
                    Field::LiveOuter => l.outer.clone().unwrap_or_default(),
                    Field::LiveOuterGone => l.outer_elapsed.clone().unwrap_or_default(),
                    Field::LiveColour => hex(l.color),
                    Field::LiveGone => l.elapsed.map(hex).unwrap_or_default(),
                    Field::LiveAhead => l.ahead.map(hex).unwrap_or_default(),
                    Field::LiveTrack => l.track.map(hex).unwrap_or_default(),
                    _ => l.letter_color.map(hex).unwrap_or_default(),
                }
            }
        }
    }

    pub(super) fn set(&mut self, f: Field, v: String) {
        match f {
            Field::BarColor => self.e.bar_color = v,
            Field::BarColorLight => self.e.bar_color_light = v,
            Field::ItemName | Field::ItemOpens | Field::ItemOptions | Field::BatteryName => self.picker_set(f, v),
            Field::HueBridge => self.e.hue_bridge = v,
            Field::Url => self.e.ha_url = v,
            Field::Token => self.token = v,
            Field::MainLight => self.e.main_light = v,
            Field::PhoneBattery => self.e.phone_battery = v,
            Field::PhoneHome => self.e.phone_home = v,
            Field::IconSearch => self.query = v,
            Field::Search => self.search = v,
            Field::VersionName => self.version_name = v,
            Field::PinSetName => self.set_name = v,
            Field::LiveLetter
            | Field::LiveInner
            | Field::LiveInnerGone
            | Field::LiveOuter
            | Field::LiveOuterGone
            | Field::LiveColour
            | Field::LiveGone
            | Field::LiveAhead
            | Field::LiveTrack
            | Field::LiveLetterCol => {
                let Some(l) = self.live_mut() else { return };
                let name = || Some(v.trim().to_string()).filter(|t| !t.is_empty() && !t.contains(char::is_whitespace));
                // A colour box: empty for the settings' own; text that isn't
                // a colour yet leaves it as it was.
                let colour = |old: Option<Rgb>| if v.trim().is_empty() { None } else { Rgb::parse(&v).or(old) };
                match f {
                    Field::LiveLetter => l.letter = v.split_whitespace().collect::<String>().chars().take(3).collect(),
                    Field::LiveInner => l.inner = name(),
                    Field::LiveInnerGone => l.inner_elapsed = name(),
                    Field::LiveOuter => l.outer = name(),
                    Field::LiveOuterGone => l.outer_elapsed = name(),
                    Field::LiveColour => {
                        if let Some(c) = Rgb::parse(&v) {
                            l.color = c;
                        }
                    }
                    Field::LiveGone => l.elapsed = colour(l.elapsed),
                    Field::LiveAhead => l.ahead = colour(l.ahead),
                    Field::LiveTrack => l.track = colour(l.track),
                    _ => l.letter_color = colour(l.letter_color),
                }
            }
            Field::LineColour => self.e.line_color = v.trim().to_string(),
            Field::LiveTrackColour
            | Field::LiveGoneColour
            | Field::LiveUsedColour
            | Field::LiveAheadColour
            | Field::LiveLetterColour => self.e.live_colors[f.live_layer()] = v.trim().to_string(),
            Field::MakerText => {
                if let Some(m) = &mut self.maker {
                    m.spec.text = v.chars().take(8).collect();
                }
            }
            Field::MakerColour => {
                if let Some(m) = &mut self.maker {
                    if let Some(c) = Rgb::parse(&v) {
                        m.spec.bg = c;
                    }
                    m.colour = v;
                }
            }
            // Digits only; anything else leaves the value as it was.
            Field::PreviewDelay => {
                if let Ok(n) = v.trim().trim_end_matches("ms").trim().parse::<u32>() {
                    self.e.preview_delay = n.min(5000);
                } else if v.trim().is_empty() {
                    self.e.preview_delay = 0;
                }
            }
            Field::Label | Field::Entity | Field::Sliders | Field::Data => {
                if let Some(b) = self.button_mut() {
                    match f {
                        Field::Label => b.label = v,
                        Field::Entity => b.entity = v,
                        Field::Sliders => b.sliders = v,
                        _ => b.data = v,
                    }
                }
            }
        }
    }

    pub(super) fn toggle(&self, t: Tog) -> bool {
        match t {
            Tog::Follow => self.e.follow_windows,
            Tog::Borderless => self.e.reveal_over_borderless,
            Tog::Trace => self.e.trace,
            Tog::Group => self.e.group_windows,
            Tog::Previews => self.e.previews,
            Tog::DragRearrange => self.e.drag_rearrange,
            Tog::PreviewTitles => self.e.preview_titles,
            Tog::SyncPins => self.e.sync_windows_pins,
            Tog::Keyboard => self.e.keyboard_button,
            Tog::OwnStart => self.e.own_start,
            Tog::Peek => self.e.desktop_peek,
            Tog::WinNumbers => self.e.win_numbers,
            Tog::NowPlaying => self.e.now_playing,
            Tog::Autostart => self.e.autostart,
            Tog::CheckUpdates => self.e.check_updates,
            Tog::AllMonitors => self.e.all_monitors,
            Tog::MonitorApps => self.e.monitor_apps_own,
            Tog::AirPods => self.e.airpods && !self.e.battery_own.hidden(crate::battery::PODS),
            Tog::BluetoothRescue => self.e.bluetooth_rescue,
            Tog::SmartHome => self.e.smart_home,
            Tog::BarMedia => self.e.bar_media,
            Tog::BarVolume => self.e.bar_volume,
            Tog::BarOutputs => self.e.bar_outputs,
            Tog::SwitcherPaired => self.e.switcher_paired,
            Tog::SwitcherRecent => self.e.switcher_recent,
            Tog::Notifications => self.e.notifications_button,
            Tog::PcBattery => self.e.pc_battery,
            Tog::Language => self.e.language_button,
            Tog::Camera => self.e.camera_indicator,
            Tog::Mic => self.e.mic_indicator,
            Tog::LiveOn => self.e.live_on,
            Tog::LiveIcon(i) => self.e.live_icons.get(i as usize).is_some_and(|l| l.bar),
            Tog::Airplane => self.e.airplane_button,
            Tog::NightLight => self.e.night_light_button,
            Tog::Focus => self.e.focus_button,
            Tog::Quick => self.e.quick_settings,
            Tog::DragToApp => self.e.drag_to_app,
            Tog::DeadZone => self.e.dead_zone,
            Tog::HoverPanels => self.e.panels_on_hover,
            Tog::ShowDeadZones => self.e.show_dead_zones,
            Tog::Playing => self.e.playing_indicator,
            Tog::Badges => self.e.app_badges,
            Tog::HoverNames => self.e.hover_names,
            Tog::SwitchMic => self.e.switch_microphone,
            Tog::Pc(i) => crate::live_icon::PC_VALUES
                .get(i as usize)
                .is_some_and(|v| self.e.live_icons.iter().any(|l| l.name == crate::live_icon::pc_name(v.key))),
            Tog::LiveBar => self.live().is_some_and(|l| l.bar),
            Tog::ShowOff => self.show_off,
            Tog::LiveOwnLook => self.live().is_some_and(|l| l.look.is_some()),
        }
    }

    pub(super) fn flip(&mut self, t: Tog) {
        let v = !self.toggle(t);
        match t {
            Tog::Follow => self.e.follow_windows = v,
            Tog::Borderless => self.e.reveal_over_borderless = v,
            Tog::Trace => self.e.trace = v,
            Tog::Group => self.e.group_windows = v,
            Tog::Previews => self.e.previews = v,
            Tog::DragRearrange => self.e.drag_rearrange = v,
            Tog::PreviewTitles => self.e.preview_titles = v,
            Tog::SyncPins => self.e.sync_windows_pins = v,
            Tog::Keyboard => self.e.keyboard_button = v,
            Tog::OwnStart => self.e.own_start = v,
            Tog::Peek => self.e.desktop_peek = v,
            Tog::WinNumbers => self.e.win_numbers = v,
            Tog::NowPlaying => self.e.now_playing = v,
            Tog::Autostart => self.e.autostart = v,
            Tog::CheckUpdates => self.e.check_updates = v,
            Tog::AllMonitors => self.e.all_monitors = v,
            Tog::MonitorApps => self.e.monitor_apps_own = v,
            Tog::AirPods => {
                self.e.airpods = v;
                if v {
                    self.e.battery_own.set_hidden(crate::battery::PODS, false);
                }
            }
            Tog::BluetoothRescue => self.e.bluetooth_rescue = v,
            Tog::SmartHome => self.e.smart_home = v,
            Tog::BarMedia => self.e.bar_media = v,
            Tog::BarVolume => self.e.bar_volume = v,
            Tog::BarOutputs => self.e.bar_outputs = v,
            Tog::SwitcherPaired => self.e.switcher_paired = v,
            Tog::SwitcherRecent => self.e.switcher_recent = v,
            Tog::Notifications => self.e.notifications_button = v,
            Tog::PcBattery => self.e.pc_battery = v,
            Tog::Language => self.e.language_button = v,
            Tog::Camera => self.e.camera_indicator = v,
            Tog::Mic => self.e.mic_indicator = v,
            Tog::LiveOn => self.e.live_on = v,
            Tog::LiveIcon(i) => {
                if let Some(l) = self.e.live_icons.get_mut(i as usize) {
                    l.bar = v;
                }
            }
            Tog::Airplane => self.e.airplane_button = v,
            Tog::NightLight => self.e.night_light_button = v,
            Tog::Focus => self.e.focus_button = v,
            Tog::Quick => self.e.quick_settings = v,
            Tog::DragToApp => self.e.drag_to_app = v,
            Tog::DeadZone => self.e.dead_zone = v,
            Tog::HoverPanels => self.e.panels_on_hover = v,
            Tog::ShowDeadZones => self.e.show_dead_zones = v,
            Tog::Playing => self.e.playing_indicator = v,
            Tog::Badges => self.e.app_badges = v,
            Tog::HoverNames => self.e.hover_names = v,
            Tog::SwitchMic => self.e.switch_microphone = v,
            Tog::Pc(i) => {
                let Some(pv) = crate::live_icon::PC_VALUES.get(i as usize) else { return };
                let name = crate::live_icon::pc_name(pv.key);
                if v {
                    // A colour from the palettes, a different one for each.
                    let pal = crate::icon_maker::palette();
                    let c = pal.get((i as usize * 3) % pal.len().max(1)).copied().unwrap_or(Rgb(0x60, 0x90, 0xE0));
                    self.e.live_icons.push(crate::live_icon::LiveIcon::for_pc(&name, pv, c));
                } else if let Some(at) = self.e.live_icons.iter().position(|l| l.name == name) {
                    self.e.live_icons.remove(at);
                    self.live_sel = match self.live_sel {
                        Some(s) if s == at => None,
                        Some(s) if s > at => Some(s - 1),
                        s => s,
                    };
                }
            }
            Tog::LiveBar => {
                if let Some(l) = self.live_mut() {
                    l.bar = v;
                }
            }
            Tog::ShowOff => self.show_off = v,
            Tog::LiveOwnLook => {
                // Starts from the look every live icon has now.
                let global = self.e.sliders;
                if let Some(l) = self.live_mut() {
                    l.look = v.then(|| std::array::from_fn(|n| global.0[config::LIVE_TRACK_OPACITY.i + n]));
                }
            }
        }
    }

    /// The query the icon grid shows: what was typed, else the current
    /// icon's first word.
    pub(super) fn icon_query(&self) -> String {
        if !self.query.trim().is_empty() {
            return self.query.clone();
        }
        // A picture's name looks for icons like it.
        let word = |icon: &str| {
            crate::icon_folder::stem(icon).split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string()
        };
        self.button().map(|b| word(&b.icon)).unwrap_or_default()
    }
}
