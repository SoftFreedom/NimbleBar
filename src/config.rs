//! `nimblebar.ini`, read once at startup from the settings folder.
//!
//! The Home Assistant buttons are `[button]` sections, one per button, with
//! the fields `id label icon entity mode data` and `sliders` (the light a
//! right-click adjusts). The settings window writes them.

use crate::airpods::ShowCase;
use crate::edge::Edge;
use crate::menu_items::MenuItem;
use std::path::{Path, PathBuf};

/// One `[section]` and its `key = value` lines, in file order. Sections may
/// repeat (several `[button]`s).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    pub entries: Vec<(String, String)>,
}

impl Section {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str())
    }
}

/// A forgiving INI reader: `;` and `#` start comment lines, keys are
/// case-insensitive, values are trimmed, entries before any section go into a
/// section named `""`.
pub fn parse_ini(text: &str) -> Vec<Section> {
    let mut out = vec![Section { name: String::new(), entries: Vec::new() }];
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.push(Section { name: name.trim().to_ascii_lowercase(), entries: Vec::new() });
        } else if let Some((k, v)) = line.split_once('=') {
            out.last_mut().unwrap().entries.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    out
}

/// What an app button shows instead of its own icon (`[app_icons]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppIcon {
    /// An image file (or one made in NimbleBar's icon maker).
    Image(String),
    /// A live icon from `[live_icons]`, by name.
    Live(String),
    /// Its own icon, with its tray icon's current picture in the corner
    /// (Discord's call state: muted, deafened).
    Tray,
    /// Its own icon, though a picture in the `icons` folder has its name.
    Own,
}

impl AppIcon {
    pub fn parse(v: &str) -> Option<AppIcon> {
        let v = v.trim();
        if v.is_empty() {
            return None;
        }
        if v.eq_ignore_ascii_case("tray") {
            return Some(AppIcon::Tray);
        }
        if v.eq_ignore_ascii_case("own") {
            return Some(AppIcon::Own);
        }
        if let Some(n) = v.strip_prefix("live:") {
            return (!n.trim().is_empty()).then(|| AppIcon::Live(n.trim().to_ascii_lowercase()));
        }
        Some(AppIcon::Image(v.to_string()))
    }

    pub fn format(&self) -> String {
        match self {
            AppIcon::Image(p) => p.clone(),
            AppIcon::Live(n) => format!("live:{n}"),
            AppIcon::Tray => "tray".into(),
            AppIcon::Own => "own".into(),
        }
    }
}

/// The settings file's text with `key`'s line in `section` set to `value`
/// (or taken out with `None`), everything else as it was; the section is
/// added at the end when it's missing. For the bar's own changes to
/// sections the settings window doesn't edit (`[app_icons]`).
pub fn set_line(text: &str, section: &str, key: &str, value: Option<&str>) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_sec = false;
    let mut seen_sec = false;
    let mut done = false;
    let line_for = |v: &str| format!("{key} = {v}");
    for raw in text.lines() {
        let t = raw.trim();
        if let Some(name) = t.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            if in_sec && !done {
                if let Some(v) = value {
                    // Before any blank lines that end the section.
                    let at = out.iter().rposition(|l| !l.trim().is_empty()).map(|i| i + 1).unwrap_or(out.len());
                    out.insert(at, line_for(v));
                }
                done = true;
            }
            in_sec = name.trim().eq_ignore_ascii_case(section);
            seen_sec |= in_sec;
            out.push(raw.to_string());
            continue;
        }
        if in_sec {
            if let Some((k, _)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) && !t.starts_with(';') {
                    if !done {
                        if let Some(v) = value {
                            out.push(line_for(v));
                        }
                        done = true;
                    }
                    continue;
                }
            }
        }
        out.push(raw.to_string());
    }
    if !done {
        if let Some(v) = value {
            if !seen_sec {
                if out.last().is_some_and(|l| !l.trim().is_empty()) {
                    out.push(String::new());
                }
                out.push(format!("[{section}]"));
            }
            out.push(line_for(v));
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    /// `id =` in `[button]`.
    pub id: String,
    pub entity: String,
    /// Service called on click, in the entity's own domain. Default `toggle`.
    pub service: String,
    pub icon_on: Option<PathBuf>,
    pub icon_off: Option<PathBuf>,
    pub icon_unknown: Option<PathBuf>,
    /// Hover text (`label`).
    pub label: Option<String>,
    /// Material Design Icons name (`icon`), drawn with the
    /// built-in MDI font (`crate::mdi`). The .ico files are only looked for
    /// when a section names no icon.
    pub mdi: Option<String>,
    /// A picture file instead (`icon` names one), dimmed while the light is
    /// off. A path that isn't whole starts from nimblebar.exe's folder.
    pub picture: Option<String>,
    /// Extra JSON merged into the service call (`data`).
    pub data: Option<String>,
    /// `mode = scene`: an action, not a state; the icon flashes once.
    pub scene: bool,
    /// A light whose brightness and colour temperature a right-click on the
    /// button adjusts (`sliders = light.living_room`).
    pub sliders: Option<String>,
    /// With `sliders`: a left-click re-applies the brightness and colour
    /// temperature last set with the sliders, instead of running the button's
    /// own action (`click = restore`, the default; `click = run` to run it).
    pub restore: bool,
    /// With `sliders`: the panel opens when the pointer rests on the button
    /// (`sliders_open = hover`, the default), or only on
    /// right-click (`sliders_open = right-click`). Right-click opens it
    /// either way.
    pub hover_sliders: bool,
}

/// One button as written in a `[button]` section:
/// what the settings window edits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ButtonDef {
    pub id: String,
    pub label: String,
    /// Material Design Icons name, without `mdi:`, or a picture file.
    pub icon: String,
    pub entity: String,
    /// `toggle`, `script` or `scene`.
    pub mode: String,
    /// JSON merged into the service call.
    pub data: String,
    pub sliders: String,
    /// Left-click with sliders: `restore` (default) or `run`.
    pub click: String,
    /// When the sliders open: `hover` (default) or `right-click`.
    pub sliders_open: String,
    /// The section's other keys (`service`, `icon_on`, ...), kept as written.
    pub extra: Vec<(String, String)>,
}

const DEF_KEYS: [&str; 9] = ["id", "label", "icon", "entity", "mode", "data", "sliders", "click", "sliders_open"];

impl ButtonDef {
    pub fn from_section(s: &Section, id: &str) -> ButtonDef {
        let get = |k: &str| s.get(k).unwrap_or("").to_string();
        let mode = s.get("mode").map(str::to_ascii_lowercase).unwrap_or_else(|| "toggle".into());
        ButtonDef {
            id: s.get("id").unwrap_or(id).to_string(),
            label: get("label"),
            icon: match get("icon") {
                file if crate::icon_folder::is_picture(&file) => file,
                name => name.trim_start_matches("mdi:").to_ascii_lowercase(),
            },
            entity: get("entity"),
            mode: if ["toggle", "script", "scene"].contains(&mode.as_str()) { mode } else { "toggle".into() },
            data: get("data"),
            sliders: get("sliders"),
            click: get("click").to_ascii_lowercase(),
            sliders_open: get("sliders_open").to_ascii_lowercase(),
            extra: s.entries.iter().filter(|(k, _)| !DEF_KEYS.contains(&k.as_str())).cloned().collect(),
        }
    }

    /// A real entity, not empty and not the example file's placeholder.
    pub fn has_entity(&self) -> bool {
        valid_entity(&self.entity)
    }

    /// The button the bar uses.
    pub fn to_button(&self, base: &Path) -> Option<Button> {
        if !self.has_entity() {
            return None;
        }
        let extra = |k: &str| self.extra.iter().rev().find(|(x, _)| x == k).map(|(_, v)| v.as_str());
        let path = |k: &str| extra(k).map(|v| resolve(base, v));
        let opt = |v: &str| (!v.trim().is_empty()).then(|| v.trim().to_string());
        Some(Button {
            id: self.id.clone(),
            entity: self.entity.trim().to_string(),
            service: extra("service").map(str::to_string).unwrap_or_else(|| {
                if self.mode == "toggle" {
                    "toggle".into()
                } else {
                    "turn_on".into()
                }
            }),
            icon_on: path("icon_on"),
            icon_off: path("icon_off"),
            icon_unknown: path("icon_unknown"),
            label: opt(&self.label),
            mdi: opt(&self.icon).filter(|i| !crate::icon_folder::is_picture(i)),
            picture: opt(&self.icon).filter(|i| crate::icon_folder::is_picture(i)),
            data: opt(&self.data),
            scene: self.mode == "scene",
            sliders: opt(&self.sliders).filter(|e| valid_entity(e)),
            restore: valid_entity(self.sliders.trim()) && self.click.trim() != "run",
            hover_sliders: valid_entity(self.sliders.trim()) && !self.sliders_open.trim().starts_with("right"),
        })
    }

    /// The `[button]` section's lines.
    fn write(&self, out: &mut String) {
        *out += "\n[button]\n";
        for (k, v) in [
            ("id", &self.id),
            ("label", &self.label),
            ("icon", &self.icon),
            ("entity", &self.entity),
            ("mode", &self.mode),
            ("data", &self.data),
            ("sliders", &self.sliders),
            ("click", &self.click),
            ("sliders_open", &self.sliders_open),
        ] {
            if !v.trim().is_empty() {
                *out += &format!("{k} = {}\n", v.trim());
            }
        }
        for (k, v) in &self.extra {
            *out += &format!("{k} = {v}\n");
        }
    }
}

fn valid_entity(e: &str) -> bool {
    e.contains('.') && !e.to_ascii_lowercase().contains("replace_me")
}

/// A paired Philips Hue bridge (`[hue]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HueConfig {
    /// Its address on the home network, like `192.168.1.30`.
    pub bridge: String,
    /// A text file holding only the key the bridge gave when paired.
    pub key_file: PathBuf,
}

/// Smart home: the buttons and light sliders, and the systems they talk to.
/// Named for Home Assistant, the first; Hue is beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HaConfig {
    /// Home Assistant's websocket address; empty when only Hue is set up.
    pub url: String,
    pub token_file: PathBuf,
    pub hue: Option<HueConfig>,
    pub buttons: Vec<Button>,
    /// The light that gets brightness and colour-temperature sliders on the
    /// bar (`main_light = light.living_room`).
    pub main_light: Option<String>,
    /// The phone's level in Home Assistant (`phone_battery =
    /// sensor.x_battery_level`); the companion app's `sensor.x_battery_state`
    /// is read beside it for charging.
    pub phone_battery: Option<String>,
    /// Off while the phone is out, when its level is an old one
    /// (`phone_home = binary_sensor.my_phone_home`).
    pub phone_home: Option<String>,
}

/// Where the Start button sits (`start_button = centre | left | hidden`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StartButton {
    /// Just left of the centred group, as on Windows 11.
    #[default]
    Centre,
    /// The bar's far left.
    Left,
    /// None; Start opens with the Windows key.
    Hidden,
}

impl StartButton {
    /// Whether it comes before everything else on a bar at `edge`. At a side
    /// of the screen it's always at the top.
    pub fn first(self, edge: Edge) -> bool {
        self == StartButton::Left || (self == StartButton::Centre && edge.vertical())
    }

    pub fn parse(v: &str) -> Option<StartButton> {
        match v.trim().to_ascii_lowercase().as_str() {
            "centre" | "center" | "centered" | "centred" => Some(StartButton::Centre),
            "left" => Some(StartButton::Left),
            "hidden" | "none" | "off" => Some(StartButton::Hidden),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            StartButton::Centre => "centre",
            StartButton::Left => "left",
            StartButton::Hidden => "hidden",
        }
    }
}

/// How an app that's starting shows it, under its button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaunchStyle {
    /// Nothing: the button shows nothing until the window appears.
    None,
    /// Ticks grow inward from both ends, small bits racing ahead of them.
    #[default]
    Inward,
    /// The line grows out from the middle, over and over.
    Grow,
    /// A short dash runs back and forth.
    Sweep,
    /// The whole line fades in and out.
    Pulse,
}

impl LaunchStyle {
    pub const ALL: [LaunchStyle; 5] =
        [LaunchStyle::None, LaunchStyle::Inward, LaunchStyle::Grow, LaunchStyle::Sweep, LaunchStyle::Pulse];

    pub fn parse(v: &str) -> Option<LaunchStyle> {
        LaunchStyle::ALL.into_iter().find(|s| s.key().eq_ignore_ascii_case(v.trim()))
    }

    pub fn key(self) -> &'static str {
        match self {
            LaunchStyle::None => "none",
            LaunchStyle::Inward => "inward",
            LaunchStyle::Grow => "grow",
            LaunchStyle::Sweep => "sweep",
            LaunchStyle::Pulse => "pulse",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LaunchStyle::None => t!("None~no movement when an app starts"),
            LaunchStyle::Inward => t!("Inward"),
            LaunchStyle::Grow => t!("Grow"),
            LaunchStyle::Sweep => t!("Sweep"),
            LaunchStyle::Pulse => t!("Pulse"),
        }
    }
}

/// What the mouse wheel does over an app button (`app_wheel = volume |
/// windows | shift`): that app's volume (default), flip between its
/// windows, or volume with Shift held to flip windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppWheel {
    #[default]
    Volume,
    Windows,
    Shift,
}

impl AppWheel {
    pub const ALL: [AppWheel; 3] = [AppWheel::Volume, AppWheel::Windows, AppWheel::Shift];

    pub fn parse(v: &str) -> Option<AppWheel> {
        match v.trim().to_ascii_lowercase().as_str() {
            "volume" => Some(AppWheel::Volume),
            "windows" | "switch" => Some(AppWheel::Windows),
            "shift" | "both" => Some(AppWheel::Shift),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            AppWheel::Volume => "volume",
            AppWheel::Windows => "windows",
            AppWheel::Shift => "shift",
        }
    }

    /// Whether a wheel turn (with Shift held or not) flips windows.
    pub fn switches(self, shift: bool) -> bool {
        match self {
            AppWheel::Volume => false,
            AppWheel::Windows => true,
            AppWheel::Shift => shift,
        }
    }
}

/// What a middle-click on an app button does (`app_middle_click = new |
/// close`): open another window of the app, as Windows does (default), or
/// close the front one of its windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MiddleClick {
    #[default]
    New,
    Close,
}

/// What one middle-click comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MiddleAct {
    /// Start the pinned app, which isn't running.
    Start,
    NewWindow,
    CloseFront,
    /// Bring its window forward: the app keeps to the ones it has.
    ShowFront,
}

impl MiddleClick {
    pub const ALL: [MiddleClick; 2] = [MiddleClick::New, MiddleClick::Close];

    pub fn parse(v: &str) -> Option<MiddleClick> {
        match v.trim().to_ascii_lowercase().as_str() {
            "new" => Some(MiddleClick::New),
            "close" => Some(MiddleClick::Close),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            MiddleClick::New => "new",
            MiddleClick::Close => "close",
        }
    }

    /// On an app with `windows` open that can open another, or can't.
    pub fn act(self, windows: usize, can_new: bool) -> MiddleAct {
        match self {
            _ if windows == 0 => MiddleAct::Start,
            MiddleClick::Close => MiddleAct::CloseFront,
            MiddleClick::New if can_new => MiddleAct::NewWindow,
            MiddleClick::New => MiddleAct::ShowFront,
        }
    }
}

/// The window to switch to when the wheel turns over an app's button:
/// the next one in `wins` after the one in front (`delta` < 0, wheel down)
/// or the one before it, wrapping round. With none of them in front, the
/// first.
pub fn next_window(wins: &[isize], front: isize, delta: i32) -> Option<isize> {
    if wins.is_empty() {
        return None;
    }
    let n = wins.len();
    let Some(i) = wins.iter().position(|&w| w == front) else { return Some(wins[0]) };
    Some(if delta < 0 { wins[(i + 1) % n] } else { wins[(i + n - 1) % n] })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub reveal_over_borderless: bool,
    /// `stay_on_screen = 1`: the bar doesn't hide, and other windows stop
    /// above it. Off where the file doesn't say, as before the setting.
    pub stay_on_screen: bool,
    /// `bar_edge = bottom | top | left | right`: where the bar sits.
    pub bar_edge: Edge,
    pub trace: bool,
    /// `check_updates = 1`: ask GitHub once a day whether there is a newer
    /// version, and say so. Nothing is installed without a click.
    pub check_updates: bool,
    /// The language NimbleBar speaks, by its code (`language = de`); empty
    /// for Windows' own (`lang.rs`).
    pub language: String,
    /// A palette's id (`theme = dark`).
    pub theme: String,
    /// `follow_windows = 1`: a theme of the other mode than Windows' gives way
    /// to `light` or `dark` (`theme::resolve`). The old `theme = auto` means
    /// `dark` with this on.
    pub follow_windows: bool,
    /// `bar_color = #0F0F10`: overrides the theme's bar colour.
    pub bar_color: Option<crate::theme::Rgb>,
    /// `bar_color_light = #F0F0F2`: the same for light mode.
    pub bar_color_light: Option<crate::theme::Rgb>,
    /// `line_color`: the running and focused lines' colour: empty for the
    /// theme's greys, `accent`, or `#RRGGBB`.
    pub line_color: String,
    /// `launch_style`: how a starting app shows it.
    pub launch_style: LaunchStyle,
    /// `place_<block>`: where each of the bar's blocks goes.
    pub places: Vec<(crate::placement::Block, crate::placement::Place)>,
    /// `live_<layer>_color`: a colour of its own for each live icon layer
    /// (`LIVE_LAYERS` order), empty for the icon's own.
    pub live_colors: [String; 5],
    pub ha: Option<HaConfig>,
    /// `smart_home = 1`: the Smart home page and everything on it. Off for
    /// a new install until ticked at first-run setup; on when the file
    /// already sets up Home Assistant or Hue.
    pub smart_home: bool,
    /// The file had a `[general] smart_home` line.
    pub smart_home_set: bool,
    /// `live_icons_on = 1`: live icons in use. Off for a new install;
    /// a file with live icons and no such line keeps them on.
    pub live_on: bool,
    pub live_on_set: bool,
    /// `[pins]`, from before pin sets: read only to make the first
    /// set of, on the first start with sets (`crate::pin_sets`). One
    /// `pin = ...` line per pinned app: a `.lnk` path, an exe path, or
    /// `shell:AppsFolder\<AppUserModelID>`, optionally followed by
    /// `| <exe>` (see `split_pin`). Paths here are resolved.
    pub pins: Vec<String>,
    /// How windows share app buttons (`group_windows`, `[grouping]`).
    pub grouping: crate::grouping::Grouping,
    /// `previews = 1`: window thumbnails on hovering an app button.
    pub previews: bool,
    /// `drag_rearrange = 1`: app buttons, spacers, dividers and tray icons
    /// move by dragging; 0 locks them where they are.
    pub drag_rearrange: bool,
    /// `preview_delay = 0`: milliseconds on an app button before its
    /// previews show (0 = at once, the default).
    pub preview_delay: u32,
    /// `preview_titles = 1`: window titles over the thumbnails.
    pub preview_titles: bool,
    /// `airpods = 1`: listen for AirPods' battery adverts.
    pub airpods: bool,
    /// `bluetooth_rescue = 1`: when Bluetooth headphones drop out, pause, reconnect
    /// and carry on playing.
    pub bluetooth_rescue: bool,
    /// `all_monitors = 1`: a bar on every monitor (default); and
    /// `monitor_apps = own` for each other monitor to show only the apps
    /// with a window on it (`all`, the default, shows every app).
    pub all_monitors: bool,
    pub monitor_apps_own: bool,
    /// `now_playing = 1`: the playing track, with its controls, in the
    /// volume panel.
    pub now_playing: bool,
    /// `win_numbers = 1`: Win+1..9 use NimbleBar's own buttons.
    pub win_numbers: bool,
    /// `desktop_peek = 1`: resting on the Show Desktop strip shows the
    /// desktop through the windows (off by default).
    pub desktop_peek: bool,
    /// `keyboard_button = 1`: a touch keyboard button by the tray (off by
    /// default).
    pub keyboard_button: bool,
    /// `sync_windows_pins = 1`: apps pinned or unpinned on Windows' own
    /// taskbar (from Explorer, Start, installers) follow here.
    pub sync_windows_pins: bool,
    /// `airpods_case = popup | icon | lowest`: where their case's level shows.
    pub airpods_case: ShowCase,
    /// `system_order = wifi, volume, ...`: the System control part's
    /// pieces in this order; empty is the bar's own.
    pub system_order: Vec<crate::placement::SysItem>,
    /// `start_menu = nimblebar`: the Start button and the Windows key open
    /// NimbleBar's own Start menu; `windows` (default) keeps Windows' own.
    pub own_start: bool,
    pub start_button: StartButton,
    pub app_wheel: AppWheel,
    pub app_middle_click: MiddleClick,
    /// `battery_threshold = 50`: wireless devices below this percent show
    /// their battery on the bar (0 = always).
    pub battery_threshold: u8,
    /// `[output_devices]`: icon chosen (or hidden) per output device name.
    pub output_devices: Vec<(String, crate::outputs::DevIcon)>,
    /// `[battery_scripts]`: command lines run at each battery scan; each
    /// prints `Name: 42` lines (`devices::script_output`).
    pub battery_scripts: Vec<String>,
    /// On the bar, left of the speaker: previous,
    /// play/pause and next; a master volume slider; the output devices.
    pub bar_media: bool,
    pub bar_volume: bool,
    pub bar_outputs: bool,
    /// `switcher_paired = 1`: the output switcher also offers paired
    /// Bluetooth audio devices that aren't connected, those named under
    /// `[switcher]` as `paired = <name>` (off for a new install, so twenty
    /// old pairings don't crowd it).
    pub switcher_paired: bool,
    pub paired_devices: Vec<String>,
    /// `switcher_recent = 1`: paired devices connected in the last 30 days
    /// are offered too, without ticking them.
    pub switcher_recent: bool,
    /// `[switcher] hidden = <name>`: paired devices right-clicked away,
    /// kept out even when recently used.
    pub paired_hidden: Vec<String>,
    /// `[volume] hide = <exe>`: apps left out of the volume panel, by their
    /// program's file name in lower case (`system`: Windows' own sounds).
    pub volume_hidden: Vec<String>,
    /// `[volume] folded = 1`: the volume panel shows only the device's row.
    pub volume_folded: bool,
    /// `send_to_phone = <command line>`: "Send to phone" on a Bluetooth
    /// device in the switcher disconnects it here, then runs this with the
    /// device in NIMBLEBAR_DEVICE_NAME and NIMBLEBAR_DEVICE_MAC.
    pub send_to_phone: Option<String>,
    /// `[commands]`: the user's own items on the bar's right-click menu
    /// (`crate::menu_items`).
    pub commands: Vec<MenuItem>,
    /// `[batteries]`: `hide = <device>`, `name = <device> | <own name>`,
    /// `below = <device> | <percent>` in place of `battery_threshold`.
    pub battery_own: crate::battery::Own,
    /// `features_hint = 1`: say once where the rest of the features are
    /// (set by Quick start).
    pub features_hint: bool,
    /// `[live_icons]`: icons drawn from Home Assistant values (`live_icon`).
    pub live_icons: Vec<crate::live_icon::LiveIcon>,
    /// `[app_icons]`, `<app id> = <image file> | live:<name> | tray`: an app
    /// button's own icon replaced. App ids are lower case.
    pub app_icons: Vec<(String, AppIcon)>,
    /// `notifications_button = 1`: A button that opens Windows' notification centre.
    pub notifications_button: bool,
    /// `pc_battery = 1`: The PC's own battery, on laptops.
    pub pc_battery: bool,
    /// `language_button = 1`: The keyboard language, when there are two or more.
    pub language_button: bool,
    /// `camera_indicator = 1`: A camera icon while an app uses the camera.
    pub camera_indicator: bool,
    /// `mic_indicator = 1`: A microphone icon while an app uses one.
    pub mic_indicator: bool,
    /// `airplane_button`, `night_light_button`, `focus_button` = 1: those
    /// buttons on the bar, each off until chosen. `focus_button` is do not
    /// disturb.
    pub airplane_button: bool,
    pub night_light_button: bool,
    pub focus_button: bool,
    /// `quick_settings = 1`: A Quick settings button and panel.
    pub quick_settings: bool,
    /// `tray_arrow = left`: the arrow that opens the hidden tray icons on
    /// the tray's left instead of its right.
    pub tray_arrow_left: bool,
    /// `drag_to_app = 1`: Dragging a file onto an app button brings its window forward.
    pub drag_to_app: bool,
    /// `dead_zone = 1`: hover panels switch at once, except in the rounded
    /// top corner of the button beside the open panel's own (`dead_zone`
    /// module). On by default.
    pub dead_zone: bool,
    /// `panels_on_hover = 1`: a button's panel opens as the pointer reaches
    /// it; 0 = with a click.
    pub panels_on_hover: bool,
    /// `show_dead_zones = 1`: a developer aid that outlines the dead zones
    /// on the bar.
    pub show_dead_zones: bool,
    /// `playing_indicator = 1`: a small speaker on the buttons of apps
    /// playing sound (off by default).
    pub playing_indicator: bool,
    /// `app_badges = 1`: the badges and progress apps put on their buttons.
    pub app_badges: bool,
    /// `hover_names = 1`: a name when the pointer rests on an app with no
    /// preview to show, or on a tray icon.
    pub hover_names: bool,
    /// `switch_microphone = 1`: choosing an output in the switcher makes
    /// the same device's microphone the default input too (default on).
    pub switch_microphone: bool,
    /// The slider settings ([`RANGES`]).
    pub sliders: Sliders,
    /// Problems found while reading; logged, never fatal.
    pub warnings: Vec<String>,
}

/// A number setting the settings window shows as a slider, with a tick
/// at its default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    /// Its place in [`RANGES`] and [`Sliders`].
    pub i: usize,
    pub key: &'static str,
    pub min: u8,
    pub max: u8,
    pub default: u8,
}

impl Range {
    pub fn parse(&self, v: &str) -> Option<u8> {
        v.trim().trim_end_matches('%').parse::<u8>().ok().filter(|n| (self.min..=self.max).contains(n))
    }

    pub fn clamp(&self, n: i32) -> u8 {
        n.clamp(self.min as i32, self.max as i32) as u8
    }
}

/// Every slider setting's value, by [`Range::i`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sliders(pub [u8; RANGES.len()]);

impl Default for Sliders {
    fn default() -> Self {
        let mut v = [0u8; RANGES.len()];
        for r in RANGES {
            v[r.i] = r.default;
        }
        Sliders(v)
    }
}

/// The live icons' layers as the sliders set them.
/// The live icons' layers, by their setting keys' middle word: the empty
/// ring, time gone, used, used ahead of pace, the letter.
pub const LIVE_LAYERS: [&str; 5] = ["track", "gone", "used", "ahead", "letter"];

/// Which layer the setting `live_<layer>_color` is for, if `key` is one of
/// those. (`live_color`, with no layer in it, is not.)
fn live_colour_layer(key: &str) -> Option<usize> {
    let layer = key.strip_prefix("live_")?.strip_suffix("_color")?;
    LIVE_LAYERS.iter().position(|l| *l == layer)
}

/// The live icons' layers as the sliders and colour boxes set them.
pub fn live_style(s: &Sliders, colours: &[String; 5]) -> crate::live_icon::Style {
    use crate::live_icon::{Layer, Style};
    let l = |n: usize, o: Range, b: Range, sa: Range| Layer {
        colour: crate::theme::Rgb::parse(&colours[n]),
        ..Layer::new(s.get(o), s.get(b), s.get(sa))
    };
    Style {
        track: l(0, LIVE_TRACK_OPACITY, LIVE_TRACK_BRIGHTNESS, LIVE_TRACK_SATURATION),
        gone: l(1, LIVE_GONE_OPACITY, LIVE_GONE_BRIGHTNESS, LIVE_GONE_SATURATION),
        used: l(2, LIVE_USED_OPACITY, LIVE_USED_BRIGHTNESS, LIVE_USED_SATURATION),
        ahead: l(3, LIVE_AHEAD_OPACITY, LIVE_AHEAD_BRIGHTNESS, LIVE_AHEAD_SATURATION),
        letter: l(4, LIVE_LETTER_OPACITY, LIVE_LETTER_BRIGHTNESS, LIVE_LETTER_SATURATION),
    }
}

/// A live icon's look: its own if it has one, else the settings'.
/// The colours for each layer stay the settings' either way; the icon's
/// own colours are its own fields.
pub fn live_style_for(
    icon: &crate::live_icon::LiveIcon,
    s: &Sliders,
    colours: &[String; 5],
) -> crate::live_icon::Style {
    let mut s = *s;
    if let Some(look) = icon.look {
        for (n, v) in look.iter().enumerate() {
            s.0[LIVE_TRACK_OPACITY.i + n] = *v;
        }
    }
    live_style(&s, colours)
}

impl Sliders {
    pub fn get(&self, r: Range) -> u8 {
        self.0[r.i]
    }

    pub fn set(&mut self, r: Range, v: u8) {
        self.0[r.i] = r.clamp(v as i32);
    }
}

/// Tray icon size in DIPs: from a quarter of Windows'
/// 16 up to the 24 of the app buttons.
pub const TRAY_ICON_SIZE: Range = Range { i: 0, key: "tray_icon_size", min: 4, max: 24, default: 16 };
/// NimbleBar's own text and glyphs, in percent: 100 is the theme's own
/// (pure white in dark themes); lower moves them towards the bar colour.
pub const TEXT_BRIGHTNESS: Range = Range { i: 1, key: "text_brightness", min: 50, max: 100, default: 100 };
/// How much brighter the focused app's line is than a running app's, in
/// percent of the way from the running grey to full text colour.
pub const ACTIVE_INDICATOR: Range = Range { i: 2, key: "active_indicator", min: 0, max: 100, default: 30 };
/// The clock's time and date sizes in DIPs, and the date's brightness in
/// percent of the text's (the date a little smaller and
/// greyer than the time).
pub const CLOCK_SIZE: Range = Range { i: 3, key: "clock_size", min: 10, max: 22, default: 15 };
pub const DATE_SIZE: Range = Range { i: 4, key: "date_size", min: 8, max: 16, default: 11 };
pub const DATE_BRIGHTNESS: Range = Range { i: 5, key: "date_brightness", min: 40, max: 100, default: 80 };
/// Window previews: size in percent of 240×140 DIPs (140% unless
/// changed), and the padding around them in DIPs.
pub const PREVIEW_SIZE: Range = Range { i: 6, key: "preview_size", min: 50, max: 250, default: 140 };
pub const PREVIEW_PADDING: Range = Range { i: 7, key: "preview_padding", min: 0, max: 32, default: 8 };
/// The Wi-Fi, Bluetooth and volume icons' brightness, in percent of the
/// text's.
pub const SYSTEM_ICON_BRIGHTNESS: Range =
    Range { i: 8, key: "system_icon_brightness", min: 20, max: 100, default: 100 };
/// The bar's own scale in percent: icons, glyphs, clock, spacing and height
/// together. Panels and menus keep their size.
pub const MAIN_ICON_SIZE: Range = Range { i: 9, key: "main_icon_size", min: 60, max: 150, default: 100 };
/// The bar's colour made darker (below 100) or lighter (above), in either
/// mode; its height in percent, separate from the icon scale; and how much
/// all tray icons and all app icons are dimmed (each icon can override).
pub const BAR_BRIGHTNESS: Range = Range { i: 10, key: "bar_brightness", min: 50, max: 150, default: 100 };
pub const BAR_HEIGHT: Range = Range { i: 11, key: "bar_height", min: 60, max: 160, default: 100 };
pub const TRAY_DIM: Range = Range { i: 12, key: "tray_dim", min: 0, max: 80, default: 0 };
pub const APP_DIM: Range = Range { i: 13, key: "app_dim", min: 0, max: 80, default: 0 };
/// The master volume slider on the bar, in DIPs.
pub const VOL_BAR_WIDTH: Range = Range { i: 14, key: "volume_bar_width", min: 48, max: 240, default: 96 };
/// The corner dead zone's radius in DIPs (`dead_zone`), no larger than the
/// button it's on.
pub const DEAD_ZONE_SIZE: Range = Range { i: 15, key: "dead_zone_size", min: 8, max: 64, default: 40 };
/// Live icons' layers: opacity, brightness and
/// saturation for each, in percent. Brightness 100 and saturation 100 are
/// the colour as given; the empty ring starts faint, used ahead of pace a
/// little darker.
pub const LIVE_TRACK_OPACITY: Range = Range { i: 16, key: "live_track_opacity", min: 0, max: 100, default: 12 };
pub const LIVE_TRACK_BRIGHTNESS: Range = Range { i: 17, key: "live_track_brightness", min: 40, max: 160, default: 100 };
pub const LIVE_TRACK_SATURATION: Range = Range { i: 18, key: "live_track_saturation", min: 0, max: 200, default: 100 };
pub const LIVE_GONE_OPACITY: Range = Range { i: 19, key: "live_gone_opacity", min: 0, max: 100, default: 90 };
pub const LIVE_GONE_BRIGHTNESS: Range = Range { i: 20, key: "live_gone_brightness", min: 40, max: 160, default: 100 };
pub const LIVE_GONE_SATURATION: Range = Range { i: 21, key: "live_gone_saturation", min: 0, max: 200, default: 100 };
pub const LIVE_USED_OPACITY: Range = Range { i: 22, key: "live_used_opacity", min: 0, max: 100, default: 100 };
pub const LIVE_USED_BRIGHTNESS: Range = Range { i: 23, key: "live_used_brightness", min: 40, max: 160, default: 100 };
pub const LIVE_USED_SATURATION: Range = Range { i: 24, key: "live_used_saturation", min: 0, max: 200, default: 100 };
pub const LIVE_AHEAD_OPACITY: Range = Range { i: 25, key: "live_ahead_opacity", min: 0, max: 100, default: 100 };
pub const LIVE_AHEAD_BRIGHTNESS: Range = Range { i: 26, key: "live_ahead_brightness", min: 40, max: 160, default: 92 };
pub const LIVE_AHEAD_SATURATION: Range = Range { i: 27, key: "live_ahead_saturation", min: 0, max: 200, default: 100 };
pub const LIVE_LETTER_OPACITY: Range = Range { i: 28, key: "live_letter_opacity", min: 0, max: 100, default: 100 };
pub const LIVE_LETTER_BRIGHTNESS: Range =
    Range { i: 29, key: "live_letter_brightness", min: 40, max: 160, default: 100 };
pub const LIVE_LETTER_SATURATION: Range =
    Range { i: 30, key: "live_letter_saturation", min: 0, max: 200, default: 100 };
/// The line under a running app and under the focused one, in DIPs, and
/// its height and distance from the bar's bottom; app buttons' width
/// (icon plus the room around it).
pub const RUNNING_WIDTH: Range = Range { i: 31, key: "running_width", min: 2, max: 40, default: 6 };
pub const FOCUSED_WIDTH: Range = Range { i: 32, key: "focused_width", min: 2, max: 48, default: 16 };
pub const LINE_HEIGHT: Range = Range { i: 33, key: "line_height", min: 1, max: 8, default: 3 };
pub const LINE_GAP: Range = Range { i: 34, key: "line_gap", min: 0, max: 16, default: 2 };
pub const APP_WIDTH: Range = Range { i: 35, key: "app_width", min: 28, max: 96, default: 44 };
/// App buttons' icons alone, in pixels at 100% global scale; the
/// tray's have `tray_icon_size`.
pub const APP_ICON_SIZE: Range = Range { i: 36, key: "app_icon_size", min: 12, max: 40, default: 24 };
/// The media controls' brightness, in percent of the system control
/// icons'.
pub const MEDIA_BRIGHTNESS: Range = Range { i: 37, key: "media_brightness", min: 20, max: 100, default: 100 };
pub const RANGES: [Range; 38] = [
    TRAY_ICON_SIZE,
    TEXT_BRIGHTNESS,
    ACTIVE_INDICATOR,
    CLOCK_SIZE,
    DATE_SIZE,
    DATE_BRIGHTNESS,
    PREVIEW_SIZE,
    PREVIEW_PADDING,
    SYSTEM_ICON_BRIGHTNESS,
    MAIN_ICON_SIZE,
    BAR_BRIGHTNESS,
    BAR_HEIGHT,
    TRAY_DIM,
    APP_DIM,
    VOL_BAR_WIDTH,
    DEAD_ZONE_SIZE,
    LIVE_TRACK_OPACITY,
    LIVE_TRACK_BRIGHTNESS,
    LIVE_TRACK_SATURATION,
    LIVE_GONE_OPACITY,
    LIVE_GONE_BRIGHTNESS,
    LIVE_GONE_SATURATION,
    LIVE_USED_OPACITY,
    LIVE_USED_BRIGHTNESS,
    LIVE_USED_SATURATION,
    LIVE_AHEAD_OPACITY,
    LIVE_AHEAD_BRIGHTNESS,
    LIVE_AHEAD_SATURATION,
    LIVE_LETTER_OPACITY,
    LIVE_LETTER_BRIGHTNESS,
    LIVE_LETTER_SATURATION,
    RUNNING_WIDTH,
    FOCUSED_WIDTH,
    LINE_HEIGHT,
    LINE_GAP,
    APP_WIDTH,
    APP_ICON_SIZE,
    MEDIA_BRIGHTNESS,
];

impl Default for Config {
    fn default() -> Self {
        Config {
            reveal_over_borderless: true,
            stay_on_screen: false,
            bar_edge: Edge::Bottom,
            trace: false,
            check_updates: false,
            language: String::new(),
            theme: "dark".into(),
            follow_windows: true,
            bar_color: None,
            bar_color_light: None,
            line_color: String::new(),
            launch_style: LaunchStyle::Inward,
            live_colors: Default::default(),
            places: Vec::new(),
            ha: None,
            smart_home: false,
            smart_home_set: false,
            live_on: false,
            live_on_set: false,
            pins: Vec::new(),
            grouping: Default::default(),
            previews: true,
            drag_rearrange: true,
            airpods: true,
            bluetooth_rescue: false,
            sync_windows_pins: true,
            keyboard_button: false,
            desktop_peek: false,
            win_numbers: true,
            now_playing: true,
            all_monitors: true,
            monitor_apps_own: false,
            airpods_case: ShowCase::Popup,
            system_order: Vec::new(),
            preview_delay: 0,
            preview_titles: true,
            own_start: false,
            start_button: StartButton::Centre,
            app_wheel: AppWheel::Volume,
            app_middle_click: MiddleClick::New,
            battery_threshold: 50,
            output_devices: Vec::new(),
            battery_scripts: Vec::new(),
            bar_media: false,
            bar_volume: false,
            bar_outputs: false,
            switcher_paired: false,
            paired_devices: Vec::new(),
            switcher_recent: false,
            paired_hidden: Vec::new(),
            volume_hidden: Vec::new(),
            volume_folded: false,
            send_to_phone: None,
            commands: Vec::new(),
            battery_own: Default::default(),
            live_icons: Vec::new(),
            app_icons: Vec::new(),
            features_hint: false,
            notifications_button: false,
            pc_battery: true,
            // Off until chosen.
            language_button: false,
            camera_indicator: false,
            mic_indicator: false,
            airplane_button: false,
            night_light_button: false,
            focus_button: false,
            quick_settings: false,
            tray_arrow_left: false,
            drag_to_app: true,
            dead_zone: true,
            panels_on_hover: true,
            show_dead_zones: false,
            playing_indicator: false,
            app_badges: true,
            hover_names: true,
            switch_microphone: true,
            sliders: Sliders::default(),
            warnings: Vec::new(),
        }
    }
}

impl Config {
    /// What the bar runs with on a first run, before there is a settings
    /// file and before any choice is made: the defaults, without what
    /// watches or listens. That is the two things that need the keyboard
    /// hook (NimbleBar's own Start menu and Win+1 to 9) and listening for
    /// AirPods' Bluetooth broadcasts. They stay off until chosen, as
    /// [`new_install_defaults`] then saves them. A file that exists is read
    /// with [`Config::default`] behind it, as before.
    pub fn first_run() -> Config {
        Config { own_start: false, win_numbers: false, airpods: false, ..Config::default() }
    }
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn resolve(base: &Path, v: &str) -> PathBuf {
    base.join(v)
}

/// The `[button]` sections, in order.
pub fn button_defs(sections: &[Section]) -> Vec<ButtonDef> {
    sections
        .iter()
        .filter(|s| s.name == "button")
        .enumerate()
        .map(|(i, s)| ButtonDef::from_section(s, &format!("button_{}", i + 1)))
        .collect()
}

pub fn parse_buttons(sections: &[Section], base: &Path, warnings: &mut Vec<String>) -> Vec<Button> {
    let mut out = Vec::new();
    for (i, d) in button_defs(sections).iter().enumerate() {
        match d.to_button(base) {
            Some(b) => out.push(b),
            None if d.entity.to_ascii_lowercase().contains("replace_me") => {}
            None => warnings.push(format!("[button] #{} has no `entity = domain.name`; skipped", i + 1)),
        }
    }
    out
}

/// Parse the file's text. `base` is the folder relative paths start from.
pub fn parse(text: &str, base: &Path) -> Config {
    let sections = parse_ini(text);
    let mut cfg = Config::default();
    let mut follow = None;

    for s in sections.iter().filter(|s| s.name == "general") {
        for (k, v) in &s.entries {
            match k.as_str() {
                "reveal_over_borderless" | "trace" => match parse_bool(v) {
                    Some(b) if k == "trace" => cfg.trace = b,
                    Some(b) => cfg.reveal_over_borderless = b,
                    None => cfg.warnings.push(format!("[general] {k} = {v}: expected 1 or 0")),
                },
                "stay_on_screen" | "check_updates" => match parse_bool(v) {
                    Some(b) if k == "check_updates" => cfg.check_updates = b,
                    Some(b) => cfg.stay_on_screen = b,
                    None => cfg.warnings.push(format!("[general] {k} = {v}: expected 1 or 0")),
                },
                "bar_edge" => match Edge::parse(v) {
                    Some(e) => cfg.bar_edge = e,
                    None => cfg.warnings.push(format!("[general] {k} = {v}: expected bottom, top, left or right")),
                },
                "preview_delay" => match v.trim().trim_end_matches("ms").trim().parse::<u32>() {
                    Ok(n) if n <= 5000 => cfg.preview_delay = n,
                    _ => cfg
                        .warnings
                        .push(format!("[general] preview_delay = {v}: expected milliseconds from 0 to 5000")),
                },
                "smart_home" => match parse_bool(v) {
                    Some(b) => {
                        cfg.smart_home = b;
                        cfg.smart_home_set = true;
                    }
                    None => cfg.warnings.push(format!("[general] {k} = {v}: expected 1 or 0")),
                },
                "live_icons_on" => match parse_bool(v) {
                    Some(b) => {
                        cfg.live_on = b;
                        cfg.live_on_set = true;
                    }
                    None => cfg.warnings.push(format!("[general] {k} = {v}: expected 1 or 0")),
                },
                "bar_media" | "bar_volume" | "bar_outputs" | "switcher_paired" | "switcher_recent"
                | "features_hint" => match parse_bool(v) {
                    Some(b) if k == "switcher_paired" => cfg.switcher_paired = b,
                    Some(b) if k == "switcher_recent" => cfg.switcher_recent = b,
                    Some(b) if k == "features_hint" => cfg.features_hint = b,
                    Some(b) if k == "bar_media" => cfg.bar_media = b,
                    Some(b) if k == "bar_volume" => cfg.bar_volume = b,
                    Some(b) => cfg.bar_outputs = b,
                    None => cfg.warnings.push(format!("[general] {k} = {v}: expected 1 or 0")),
                },
                "group_windows" | "previews" | "drag_rearrange" | "airpods" | "bluetooth_rescue" | "preview_titles"
                | "sync_windows_pins" | "keyboard_button" | "desktop_peek" | "win_numbers" | "now_playing"
                | "all_monitors" => match parse_bool(v) {
                    Some(b) if k == "all_monitors" => cfg.all_monitors = b,
                    Some(b) if k == "now_playing" => cfg.now_playing = b,
                    Some(b) if k == "win_numbers" => cfg.win_numbers = b,
                    Some(b) if k == "desktop_peek" => cfg.desktop_peek = b,
                    Some(b) if k == "sync_windows_pins" => cfg.sync_windows_pins = b,
                    Some(b) if k == "keyboard_button" => cfg.keyboard_button = b,
                    Some(b) if k == "preview_titles" => cfg.preview_titles = b,
                    Some(b) if k == "previews" => cfg.previews = b,
                    Some(b) if k == "drag_rearrange" => cfg.drag_rearrange = b,
                    Some(b) if k == "airpods" => cfg.airpods = b,
                    Some(b) if k == "bluetooth_rescue" => cfg.bluetooth_rescue = b,
                    Some(b) => cfg.grouping.by_default = b,
                    None => cfg.warnings.push(format!("[general] {k} = {v}: expected 1 or 0")),
                },
                "notifications_button"
                | "pc_battery"
                | "language_button"
                | "camera_indicator"
                | "mic_indicator"
                | "airplane_button"
                | "night_light_button"
                | "focus_button"
                | "quick_settings"
                | "drag_to_app"
                | "dead_zone"
                | "panels_on_hover"
                | "show_dead_zones"
                | "playing_indicator"
                | "app_badges"
                | "hover_names"
                | "switch_microphone" => match parse_bool(v) {
                    Some(b) if k == "playing_indicator" => cfg.playing_indicator = b,
                    Some(b) if k == "app_badges" => cfg.app_badges = b,
                    Some(b) if k == "hover_names" => cfg.hover_names = b,
                    Some(b) if k == "switch_microphone" => cfg.switch_microphone = b,
                    Some(b) if k == "dead_zone" => cfg.dead_zone = b,
                    Some(b) if k == "panels_on_hover" => cfg.panels_on_hover = b,
                    Some(b) if k == "show_dead_zones" => cfg.show_dead_zones = b,
                    Some(b) if k == "notifications_button" => cfg.notifications_button = b,
                    Some(b) if k == "pc_battery" => cfg.pc_battery = b,
                    Some(b) if k == "language_button" => cfg.language_button = b,
                    Some(b) if k == "camera_indicator" => cfg.camera_indicator = b,
                    Some(b) if k == "mic_indicator" => cfg.mic_indicator = b,
                    Some(b) if k == "airplane_button" => cfg.airplane_button = b,
                    Some(b) if k == "night_light_button" => cfg.night_light_button = b,
                    Some(b) if k == "focus_button" => cfg.focus_button = b,
                    Some(b) if k == "quick_settings" => cfg.quick_settings = b,
                    Some(b) if k == "drag_to_app" => cfg.drag_to_app = b,
                    _ => cfg.warnings.push(format!("[general] {k} = {v}: expected 1 or 0")),
                },
                "tray_arrow" => cfg.tray_arrow_left = v.trim().eq_ignore_ascii_case("left"),
                "airpods_case" => match ShowCase::parse(v) {
                    Some(c) => cfg.airpods_case = c,
                    None => cfg.warnings.push(format!("[general] airpods_case = {v}: expected popup, icon or lowest")),
                },
                "system_order" => cfg.system_order = crate::placement::parse_sys_order(v),
                "send_to_phone" => cfg.send_to_phone = Some(v.to_string()).filter(|v| !v.trim().is_empty()),
                "start_menu" => cfg.own_start = v.eq_ignore_ascii_case("nimblebar"),
                // One this NimbleBar doesn't have is kept, and reads as Windows'.
                "language" => cfg.language = v.trim().to_string(),
                "theme" if v.eq_ignore_ascii_case("auto") => {
                    cfg.theme = "dark".into();
                    cfg.follow_windows = true;
                }
                "theme" => {
                    cfg.theme = v.to_ascii_lowercase();
                    cfg.follow_windows = false;
                }
                k if RANGES.iter().any(|r| r.key == k) => {
                    let r = RANGES.iter().find(|r| r.key == k).unwrap();
                    match r.parse(v) {
                        Some(n) => cfg.sliders.set(*r, n),
                        None => cfg
                            .warnings
                            .push(format!("[general] {k} = {v}: expected a number from {} to {}", r.min, r.max)),
                    }
                }
                "battery_threshold" => match v.trim().trim_end_matches('%').parse::<u8>() {
                    Ok(n) if n <= 100 => cfg.battery_threshold = n,
                    _ => cfg
                        .warnings
                        .push(format!("[general] battery_threshold = {v}: expected a percent from 0 to 100")),
                },
                "monitor_apps" => cfg.monitor_apps_own = v.trim().eq_ignore_ascii_case("own"),
                "line_color" => {
                    let v = v.trim();
                    if v.is_empty() || v.eq_ignore_ascii_case("accent") || crate::theme::Rgb::parse(v).is_some() {
                        cfg.line_color = v.to_ascii_lowercase();
                    } else {
                        cfg.warnings
                            .push(format!("[general] line_color = {v}: expected accent or a colour like #6FA8DC"));
                    }
                }
                k if live_colour_layer(k).is_some() => {
                    let n = live_colour_layer(k).unwrap_or(0);
                    if v.trim().is_empty() || crate::theme::Rgb::parse(v).is_some() {
                        cfg.live_colors[n] = v.trim().to_string();
                    } else {
                        cfg.warnings.push(format!("[general] {k} = {v}: expected a colour like #E03030"));
                    }
                }
                k if k.starts_with("place_") => {
                    match (crate::placement::Block::parse(&k[6..]), crate::placement::Place::parse(v)) {
                        (Some(b), Some(p)) => {
                            cfg.places.retain(|(x, _)| *x != b);
                            if p != crate::placement::Place::Default {
                                cfg.places.push((b, p));
                            }
                        }
                        _ => cfg.warnings.push(format!(
                            "[general] {k} = {v}: expected left_edge, right_edge, left_of:<block> or right_of:<block>"
                        )),
                    }
                }
                "launch_style" => match LaunchStyle::parse(v) {
                    Some(s) => cfg.launch_style = s,
                    None => cfg
                        .warnings
                        .push(format!("[general] launch_style = {v}: expected inward, grow, sweep or pulse")),
                },
                "app_middle_click" => match MiddleClick::parse(v) {
                    Some(m) => cfg.app_middle_click = m,
                    None => cfg.warnings.push(format!("[general] app_middle_click = {v}: expected new or close")),
                },
                "app_wheel" => match AppWheel::parse(v) {
                    Some(w) => cfg.app_wheel = w,
                    None => cfg.warnings.push(format!("[general] app_wheel = {v}: expected volume, windows or shift")),
                },
                "start_button" => match StartButton::parse(v) {
                    Some(b) => cfg.start_button = b,
                    None => cfg.warnings.push(format!("[general] start_button = {v}: expected centre, left or hidden")),
                },
                "follow_windows" => match parse_bool(v) {
                    Some(b) => follow = Some(b),
                    None => cfg.warnings.push(format!("[general] {k} = {v}: expected 1 or 0")),
                },
                "bar_color_light" => match crate::theme::Rgb::parse(v) {
                    Some(c) => cfg.bar_color_light = Some(c),
                    None => {
                        cfg.warnings.push(format!("[general] bar_color_light = {v}: expected a colour like #F0F0F2"))
                    }
                },
                "bar_color" => match crate::theme::Rgb::parse(v) {
                    Some(c) => cfg.bar_color = Some(c),
                    None => cfg.warnings.push(format!("[general] bar_color = {v}: expected a colour like #0F0F10")),
                },
                _ => cfg.warnings.push(format!("[general] unknown key `{k}`")),
            }
        }
    }
    if let Some(f) = follow {
        cfg.follow_windows = f;
    }

    let ha_sec = sections.iter().rev().find(|s| s.name == "homeassistant");
    let shared = sections.iter().rev().find(|s| s.name == "smarthome");
    // Home Assistant's connection.
    let mut ha_conn = None;
    if let Some(s) = ha_sec {
        let url = s.get("url").filter(|v| !v.is_empty());
        let tf = s.get("token_file").filter(|v| !v.is_empty());
        match (url, tf) {
            (Some(url), Some(tf)) => ha_conn = Some((url.to_string(), resolve(base, tf))),
            (None, None) => {}
            _ => cfg.warnings.push("[homeassistant] needs `token_file` and `url`; Home Assistant is off".into()),
        }
    }
    if !cfg!(feature = "home-assistant") && ha_conn.take().is_some() {
        cfg.warnings
            .push("[homeassistant] is set up, but this build of NimbleBar was made without Home Assistant".into());
    }
    // A Hue bridge.
    let mut hue = None;
    if let Some(s) = sections.iter().rev().find(|s| s.name == "hue") {
        match (s.get("bridge").and_then(crate::hue::clean_bridge), s.get("key_file").filter(|v| !v.is_empty())) {
            (Some(bridge), Some(kf)) => hue = Some(HueConfig { bridge, key_file: resolve(base, kf) }),
            _ => {
                cfg.warnings.push("[hue] needs `bridge` (its address) and `key_file`; pair a bridge in settings".into())
            }
        }
    }
    if !cfg!(feature = "hue") && hue.take().is_some() {
        cfg.warnings.push("[hue] is set up, but this build of NimbleBar was made without Philips Hue".into());
    }
    if ha_conn.is_some() || hue.is_some() {
        let get = |k: &str| shared.and_then(|s| s.get(k)).or_else(|| ha_sec.and_then(|s| s.get(k)));
        let (url, token_file) = ha_conn.unwrap_or_default();
        cfg.ha = Some(HaConfig {
            url,
            token_file,
            hue,
            buttons: parse_buttons(&sections, base, &mut cfg.warnings),
            main_light: get("main_light").filter(|e| valid_entity(e)).map(str::to_string),
            phone_battery: ha_sec.and_then(|s| s.get("phone_battery")).filter(|e| valid_entity(e)).map(str::to_string),
            phone_home: ha_sec.and_then(|s| s.get("phone_home")).filter(|e| valid_entity(e)).map(str::to_string),
        });
    }
    for s in sections.iter().filter(|s| s.name == "live_icons") {
        for (k, v) in &s.entries {
            match crate::live_icon::LiveIcon::parse(k, v) {
                Ok(li) => cfg.live_icons.push(li),
                Err(e) => cfg.warnings.push(format!("[live_icons] {k}: {e}")),
            }
        }
    }
    for s in sections.iter().filter(|s| s.name == "app_icons") {
        for (k, v) in &s.entries {
            match AppIcon::parse(v) {
                Some(a) if !k.is_empty() => cfg.app_icons.push((k.clone(), a)),
                _ => cfg.warnings.push(format!("[app_icons] {k} = {v}: expected an image file, live:<name> or tray")),
            }
        }
    }
    // Live icons: on where a file has them and no `live_icons_on` line.
    // Off, the bar has none at all.
    if !cfg.live_on_set {
        cfg.live_on = !cfg.live_icons.is_empty();
    }
    if !cfg.live_on {
        cfg.live_icons.clear();
    }
    // Existing setups keep it on without a `smart_home` line.
    if !cfg.smart_home_set {
        cfg.smart_home = cfg.ha.is_some();
    }
    if !cfg.smart_home {
        // Live icons still read Home Assistant; the buttons and sliders
        // stay off.
        match (&mut cfg.ha, cfg.live_icons.is_empty()) {
            (Some(h), false) if !h.url.is_empty() => {
                h.buttons.clear();
                h.main_light = None;
                h.phone_battery = None;
                h.phone_home = None;
                h.hue = None;
            }
            _ => cfg.ha = None,
        }
    }
    for s in sections.iter().filter(|s| s.name == "battery_scripts") {
        cfg.battery_scripts.extend(s.entries.iter().map(|(_, v)| v.clone()).filter(|v| !v.is_empty()));
    }
    for s in sections.iter().filter(|s| s.name == "commands") {
        for (k, v) in &s.entries {
            match MenuItem::parse(k, v) {
                Some(m) => cfg.commands.push(m),
                None => cfg.warnings.push(format!(
                    "[commands] {k} = {v}: expected `open = Name | program or file` or `command = Name | command line`"
                )),
            }
        }
    }
    for s in sections.iter().filter(|s| s.name == "batteries") {
        for (k, v) in &s.entries {
            match (k.as_str(), v.split_once('|')) {
                ("hide", _) if !v.is_empty() => cfg.battery_own.set_hidden(v, true),
                ("name", Some((device, own))) if !device.trim().is_empty() => cfg.battery_own.rename(device.trim(), own),
                ("below", Some((device, n))) if !device.trim().is_empty() && n.trim().trim_end_matches('%').parse::<u8>().is_ok_and(|n| n <= 100) => {
                    cfg.battery_own.set_below(device.trim(), n.trim().trim_end_matches('%').parse().ok());
                }
                _ => cfg.warnings.push(format!("[batteries] {k} = {v}: expected `hide = <device>`, `name = <device> | <your name for it>` or `below = <device> | <percent>`")),
            }
        }
    }
    for s in sections.iter().filter(|s| s.name == "switcher") {
        cfg.paired_devices
            .extend(s.entries.iter().filter(|(k, v)| k == "paired" && !v.is_empty()).map(|(_, v)| v.clone()));
        cfg.paired_hidden
            .extend(s.entries.iter().filter(|(k, v)| k == "hidden" && !v.is_empty()).map(|(_, v)| v.clone()));
    }
    for (k, v) in sections.iter().filter(|s| s.name == "volume").flat_map(|s| &s.entries) {
        match (k.as_str(), parse_bool(v)) {
            ("hide", _) if !v.trim().is_empty() => {
                let exe = v.trim().to_lowercase();
                if !cfg.volume_hidden.contains(&exe) {
                    cfg.volume_hidden.push(exe);
                }
            }
            ("folded", Some(b)) => cfg.volume_folded = b,
            _ => cfg.warnings.push(format!("[volume] {k} = {v}: expected `hide = <program>.exe` or `folded = 0 or 1`")),
        }
    }
    for s in sections.iter().filter(|s| s.name == "output_devices") {
        for (k, v) in &s.entries {
            match (k.as_str(), crate::outputs::parse_line(v)) {
                ("device", Some(d)) => cfg.output_devices.push(d),
                _ => cfg.warnings.push(format!(
                    "[output_devices] {k} = {v}: expected `device = speaker|headphones|wireless|hidden | <name>`"
                )),
            }
        }
    }
    for s in sections.iter().filter(|s| s.name == "grouping") {
        for (k, v) in &s.entries {
            let list = crate::grouping::split_list(v);
            match k.as_str() {
                "never" => cfg.grouping.never.extend(list),
                "always" => cfg.grouping.always.extend(list),
                "custom" if list.len() > 1 => cfg.grouping.custom.push(list),
                "custom" => {}
                _ => cfg.warnings.push(format!("[grouping] unknown key `{k}`")),
            }
        }
    }
    for s in sections.iter().filter(|s| s.name == "pins") {
        for (k, v) in &s.entries {
            if k == "pin" && !v.is_empty() {
                let (spec, windows) = split_pin(v);
                let p = match windows {
                    Some(w) => format!("{} | {}", resolve_pin(base, spec), resolve_pin(base, w)),
                    None => resolve_pin(base, spec),
                };
                cfg.pins.push(p);
            }
        }
    }
    cfg
}

/// Read `nimblebar.ini`'s text. `base` is the folder relative paths start
/// from.
pub fn load(text: &str, base: &Path) -> Config {
    parse(text, base)
}

/// What the settings window edits: everything in `nimblebar.ini`, with paths
/// as the user typed them (not resolved).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Editable {
    /// `[live_icons]`, edited in settings, and any line there that
    /// didn't read, kept as it was.
    pub live_icons: Vec<crate::live_icon::LiveIcon>,
    pub live_bad: Vec<(String, String)>,
    pub bar_color: String,
    pub bar_color_light: String,
    pub line_color: String,
    pub launch_style: LaunchStyle,
    pub live_colors: [String; 5],
    pub places: Vec<(crate::placement::Block, crate::placement::Place)>,
    pub reveal_over_borderless: bool,
    pub stay_on_screen: bool,
    pub bar_edge: Edge,
    pub trace: bool,
    pub check_updates: bool,
    pub ha_url: String,
    pub token_file: String,
    /// A Hue bridge's address and the file with its key.
    pub hue_bridge: String,
    pub hue_key_file: String,
    pub live_on: bool,
    pub smart_home: bool,
    pub bar_media: bool,
    pub bar_volume: bool,
    pub bar_outputs: bool,
    pub switcher_paired: bool,
    pub paired_devices: Vec<String>,
    pub switcher_recent: bool,
    pub paired_hidden: Vec<String>,
    pub volume_hidden: Vec<String>,
    pub volume_folded: bool,
    pub features_hint: bool,
    pub notifications_button: bool,
    pub pc_battery: bool,
    pub language_button: bool,
    pub camera_indicator: bool,
    pub mic_indicator: bool,
    pub airplane_button: bool,
    pub night_light_button: bool,
    pub focus_button: bool,
    pub quick_settings: bool,
    pub tray_arrow_left: bool,
    pub drag_to_app: bool,
    pub dead_zone: bool,
    pub panels_on_hover: bool,
    pub show_dead_zones: bool,
    pub app_badges: bool,
    pub hover_names: bool,
    pub playing_indicator: bool,
    pub switch_microphone: bool,
    pub main_light: String,
    pub phone_battery: String,
    pub phone_home: String,
    /// The buttons, in bar order. Sections without a real entity are left out.
    pub buttons: Vec<ButtonDef>,
    /// The pins of the set on the bar, for the settings window's list: not
    /// from the settings file nor written to it. The window fills it
    /// from the bar, and a save unpins what was taken out of it.
    pub pins: Vec<String>,
    pub previews: bool,
    pub drag_rearrange: bool,
    pub airpods: bool,
    pub bluetooth_rescue: bool,
    pub sync_windows_pins: bool,
    pub keyboard_button: bool,
    pub desktop_peek: bool,
    pub win_numbers: bool,
    pub now_playing: bool,
    pub all_monitors: bool,
    pub monitor_apps_own: bool,
    /// Start with Windows: kept in the registry, not the file (filled in
    /// by the settings window, ignored by [`write`]).
    pub autostart: bool,
    pub airpods_case: ShowCase,
    pub system_order: Vec<crate::placement::SysItem>,
    pub preview_delay: u32,
    pub preview_titles: bool,
    pub own_start: bool,
    pub start_button: StartButton,
    pub app_wheel: AppWheel,
    pub app_middle_click: MiddleClick,
    pub battery_threshold: u8,
    pub output_devices: Vec<(String, crate::outputs::DevIcon)>,
    pub sliders: Sliders,
    /// A palette's id.
    pub language: String,
    pub theme: String,
    pub follow_windows: bool,
    pub group_windows: bool,
    pub never_group: Vec<String>,
    pub always_group: Vec<String>,
    /// One custom group per entry: its apps' exe names.
    pub custom_groups: Vec<Vec<String>>,
    /// The bar menu's own items, and any line there that didn't read, kept
    /// as it was.
    pub commands: Vec<MenuItem>,
    pub commands_bad: Vec<(String, String)>,
    pub battery_own: crate::battery::Own,
}

/// Read the file's text into the editable form, keeping each button's
/// entity (icons set by hand in the file are kept by [`write`]).
pub fn editable(text: &str) -> Editable {
    let sections = parse_ini(text);
    let c = parse(text, Path::new(""));
    let mut e = Editable {
        reveal_over_borderless: true,
        stay_on_screen: c.stay_on_screen,
        bar_edge: c.bar_edge,
        previews: c.previews,
        drag_rearrange: c.drag_rearrange,
        airpods: c.airpods,
        bluetooth_rescue: c.bluetooth_rescue,
        sync_windows_pins: c.sync_windows_pins,
        keyboard_button: c.keyboard_button,
        desktop_peek: c.desktop_peek,
        win_numbers: c.win_numbers,
        now_playing: c.now_playing,
        all_monitors: c.all_monitors,
        monitor_apps_own: c.monitor_apps_own,
        autostart: false,
        airpods_case: c.airpods_case,
        system_order: c.system_order.clone(),
        preview_delay: c.preview_delay,
        preview_titles: c.preview_titles,
        own_start: c.own_start,
        smart_home: c.smart_home,
        live_on: c.live_on,
        bar_media: c.bar_media,
        bar_volume: c.bar_volume,
        bar_outputs: c.bar_outputs,
        switcher_paired: c.switcher_paired,
        paired_devices: c.paired_devices.clone(),
        switcher_recent: c.switcher_recent,
        paired_hidden: c.paired_hidden.clone(),
        volume_hidden: c.volume_hidden.clone(),
        volume_folded: c.volume_folded,
        features_hint: c.features_hint,
        notifications_button: c.notifications_button,
        pc_battery: c.pc_battery,
        language_button: c.language_button,
        camera_indicator: c.camera_indicator,
        mic_indicator: c.mic_indicator,
        airplane_button: c.airplane_button,
        night_light_button: c.night_light_button,
        focus_button: c.focus_button,
        quick_settings: c.quick_settings,
        tray_arrow_left: c.tray_arrow_left,
        drag_to_app: c.drag_to_app,
        dead_zone: c.dead_zone,
        panels_on_hover: c.panels_on_hover,
        show_dead_zones: c.show_dead_zones,
        playing_indicator: c.playing_indicator,
        app_badges: c.app_badges,
        hover_names: c.hover_names,
        switch_microphone: c.switch_microphone,
        start_button: c.start_button,
        app_wheel: c.app_wheel,
        app_middle_click: c.app_middle_click,
        check_updates: c.check_updates,
        line_color: c.line_color.clone(),
        launch_style: c.launch_style,
        live_colors: c.live_colors.clone(),
        places: c.places.clone(),
        // Read here, not from `c`, which has none while they're off.
        live_icons: sections
            .iter()
            .filter(|s| s.name == "live_icons")
            .flat_map(|s| s.entries.iter())
            .filter_map(|(k, v)| crate::live_icon::LiveIcon::parse(k, v).ok())
            .collect(),
        live_bad: sections
            .iter()
            .filter(|s| s.name == "live_icons")
            .flat_map(|s| s.entries.iter())
            .filter(|(k, v)| crate::live_icon::LiveIcon::parse(k, v).is_err())
            .cloned()
            .collect(),
        battery_threshold: c.battery_threshold,
        output_devices: c.output_devices,
        sliders: c.sliders,
        language: c.language.clone(),
        theme: c.theme.clone(),
        follow_windows: c.follow_windows,
        group_windows: c.grouping.by_default,
        never_group: c.grouping.never,
        always_group: c.grouping.always,
        custom_groups: c.grouping.custom,
        commands: c.commands,
        commands_bad: sections
            .iter()
            .filter(|s| s.name == "commands")
            .flat_map(|s| s.entries.iter())
            .filter(|(k, v)| MenuItem::parse(k, v).is_none())
            .cloned()
            .collect(),
        battery_own: c.battery_own,
        ..Default::default()
    };
    for s in sections.iter().filter(|s| s.name == "general") {
        if let Some(v) = s.get("bar_color") {
            e.bar_color = v.to_string();
        }
        if let Some(v) = s.get("bar_color_light") {
            e.bar_color_light = v.to_string();
        }
        if let Some(v) = s.get("reveal_over_borderless").and_then(parse_bool) {
            e.reveal_over_borderless = v;
        }
        if let Some(v) = s.get("trace").and_then(parse_bool) {
            e.trace = v;
        }
    }
    if let Some(s) = sections.iter().rev().find(|s| s.name == "homeassistant") {
        e.ha_url = s.get("url").unwrap_or("").to_string();
        e.token_file = s.get("token_file").unwrap_or("").to_string();
        e.main_light = s.get("main_light").unwrap_or("").to_string();
        e.phone_battery = s.get("phone_battery").unwrap_or("").to_string();
        e.phone_home = s.get("phone_home").unwrap_or("").to_string();
    }
    if let Some(m) = sections.iter().rev().find(|s| s.name == "smarthome").and_then(|s| s.get("main_light")) {
        e.main_light = m.to_string();
    }
    if let Some(s) = sections.iter().rev().find(|s| s.name == "hue") {
        e.hue_bridge = s.get("bridge").unwrap_or("").to_string();
        e.hue_key_file = s.get("key_file").unwrap_or("").to_string();
    }
    e.buttons = button_defs(&sections).into_iter().filter(ButtonDef::has_entity).collect();
    e
}

/// Write the settings back. `old` is the current file's text: keys of
/// `[general]` that the window doesn't edit are kept.
pub fn write(e: &Editable, old: &str) -> String {
    let mut out = String::from(
        "; NimbleBar settings, written by its settings window. You can still edit\n\
         ; this file by hand; Restart NimbleBar to apply changes made here.\n\n[general]\n",
    );
    if !e.bar_color_light.trim().is_empty() {
        out += &format!("bar_color_light = {}\n", e.bar_color_light.trim());
    }
    if !e.bar_color.trim().is_empty() {
        out += &format!("bar_color = {}\n", e.bar_color.trim());
    }
    out += &format!("reveal_over_borderless = {}\n", if e.reveal_over_borderless { 1 } else { 0 });
    out += &format!("stay_on_screen = {}\n", if e.stay_on_screen { 1 } else { 0 });
    out += &format!("bar_edge = {}\n", e.bar_edge.key());
    out += &format!("trace = {}\n", if e.trace { 1 } else { 0 });
    out += &format!("check_updates = {}\n", if e.check_updates { 1 } else { 0 });
    out += &format!("previews = {}\n", if e.previews { 1 } else { 0 });
    out += &format!("drag_rearrange = {}\n", if e.drag_rearrange { 1 } else { 0 });
    out += &format!("preview_delay = {}\n", e.preview_delay.min(5000));
    out += &format!("preview_titles = {}\n", if e.preview_titles { 1 } else { 0 });
    out += &format!("airpods = {}\n", if e.airpods { 1 } else { 0 });
    out += &format!("bluetooth_rescue = {}\n", if e.bluetooth_rescue { 1 } else { 0 });
    out += &format!("smart_home = {}\n", if e.smart_home { 1 } else { 0 });
    out += &format!("live_icons_on = {}\n", if e.live_on { 1 } else { 0 });
    out += &format!("bar_media = {}\n", if e.bar_media { 1 } else { 0 });
    out += &format!("bar_volume = {}\n", if e.bar_volume { 1 } else { 0 });
    out += &format!("bar_outputs = {}\n", if e.bar_outputs { 1 } else { 0 });
    out += &format!("switcher_paired = {}\n", if e.switcher_paired { 1 } else { 0 });
    out += &format!("switcher_recent = {}\n", if e.switcher_recent { 1 } else { 0 });
    if e.features_hint {
        out += "features_hint = 1\n";
    }
    out += &format!("notifications_button = {}\n", if e.notifications_button { 1 } else { 0 });
    out += &format!("pc_battery = {}\n", if e.pc_battery { 1 } else { 0 });
    out += &format!("language_button = {}\n", if e.language_button { 1 } else { 0 });
    out += &format!("camera_indicator = {}\n", if e.camera_indicator { 1 } else { 0 });
    out += &format!("mic_indicator = {}\n", if e.mic_indicator { 1 } else { 0 });
    for (k, v) in [
        ("airplane_button", e.airplane_button),
        ("night_light_button", e.night_light_button),
        ("focus_button", e.focus_button),
    ] {
        out += &format!("{k} = {}\n", if v { 1 } else { 0 });
    }
    out += &format!("quick_settings = {}\n", if e.quick_settings { 1 } else { 0 });
    if e.tray_arrow_left {
        out += "tray_arrow = left\n";
    }
    out += &format!("drag_to_app = {}\n", if e.drag_to_app { 1 } else { 0 });
    out += &format!("dead_zone = {}\n", if e.dead_zone { 1 } else { 0 });
    out += &format!("panels_on_hover = {}\n", if e.panels_on_hover { 1 } else { 0 });
    out += &format!("playing_indicator = {}\n", if e.playing_indicator { 1 } else { 0 });
    out += &format!("app_badges = {}\n", if e.app_badges { 1 } else { 0 });
    out += &format!("hover_names = {}\n", if e.hover_names { 1 } else { 0 });
    out += &format!("switch_microphone = {}\n", if e.switch_microphone { 1 } else { 0 });
    if e.show_dead_zones {
        out += "show_dead_zones = 1\n";
    }

    out += &format!("sync_windows_pins = {}\n", if e.sync_windows_pins { 1 } else { 0 });
    out += &format!("keyboard_button = {}\n", if e.keyboard_button { 1 } else { 0 });
    out += &format!("desktop_peek = {}\n", if e.desktop_peek { 1 } else { 0 });
    out += &format!("win_numbers = {}\n", if e.win_numbers { 1 } else { 0 });
    out += &format!("now_playing = {}\n", if e.now_playing { 1 } else { 0 });
    out += &format!("all_monitors = {}\n", if e.all_monitors { 1 } else { 0 });
    out += &format!("monitor_apps = {}\n", if e.monitor_apps_own { "own" } else { "all" });
    out += &format!("airpods_case = {}\n", e.airpods_case.key());
    let order = crate::placement::sys_order(&e.system_order);
    if order != crate::placement::SysItem::ALL {
        out += &format!("system_order = {}\n", crate::placement::sys_order_text(&order));
    }
    out += &format!("language = {}\n", e.language);
    out += &format!("theme = {}\n", if e.theme.trim().is_empty() { "dark" } else { e.theme.trim() });
    out += &format!("follow_windows = {}\n", if e.follow_windows { 1 } else { 0 });
    out += &format!("start_menu = {}\n", if e.own_start { "nimblebar" } else { "windows" });
    out += &format!("start_button = {}\n", e.start_button.key());
    out += &format!("app_wheel = {}\n", e.app_wheel.key());
    out += &format!("app_middle_click = {}\n", e.app_middle_click.key());
    if !e.line_color.trim().is_empty() {
        out += &format!("line_color = {}\n", e.line_color.trim());
    }
    out += &format!("launch_style = {}\n", e.launch_style.key());
    for b in crate::placement::Block::ALL {
        if let Some((_, p)) = e.places.iter().find(|(x, _)| *x == b) {
            if *p != crate::placement::Place::Default {
                out += &format!("place_{} = {}\n", b.key(), p.key());
            }
        }
    }
    for (n, l) in LIVE_LAYERS.iter().enumerate() {
        if !e.live_colors[n].trim().is_empty() {
            out += &format!("live_{l}_color = {}\n", e.live_colors[n].trim());
        }
    }
    out += &format!("battery_threshold = {}\n", e.battery_threshold.min(100));
    out += &format!("group_windows = {}\n", if e.group_windows { 1 } else { 0 });
    for r in RANGES {
        let v = e.sliders.get(r);
        if v != r.default {
            out += &format!("{} = {}\n", r.key, v);
        }
    }
    // Keep anything else in [general] that the window doesn't edit (theme).
    const EDITED: [&str; 96] = [
        "system_order",
        "live_icons_on",
        "airplane_button",
        "night_light_button",
        "focus_button",
        "mic_indicator",
        "tray_arrow",
        "live_track_color",
        "live_gone_color",
        "live_used_color",
        "live_ahead_color",
        "live_letter_color",
        "line_color",
        "launch_style",
        "running_width",
        "focused_width",
        "line_height",
        "line_gap",
        "app_width",
        "live_track_opacity",
        "live_track_brightness",
        "live_track_saturation",
        "live_gone_opacity",
        "live_gone_brightness",
        "live_gone_saturation",
        "live_used_opacity",
        "live_used_brightness",
        "live_used_saturation",
        "live_ahead_opacity",
        "live_ahead_brightness",
        "live_ahead_saturation",
        "live_letter_opacity",
        "live_letter_brightness",
        "live_letter_saturation",
        "playing_indicator",
        "app_badges",
        "hover_names",
        "switch_microphone",
        "dead_zone",
        "panels_on_hover",
        "show_dead_zones",
        "volume_bar_width",
        "dead_zone_size",
        "bluetooth_rescue",
        "notifications_button",
        "pc_battery",
        "language_button",
        "camera_indicator",
        "quick_settings",
        "drag_to_app",
        "switcher_recent",
        "features_hint",
        "switcher_paired",
        "bar_media",
        "bar_volume",
        "bar_outputs",
        "smart_home",
        "bar_color_light",
        "now_playing",
        "all_monitors",
        "monitor_apps",
        "desktop_peek",
        "win_numbers",
        "sync_windows_pins",
        "keyboard_button",
        "preview_delay",
        "preview_titles",
        "preview_size",
        "preview_padding",
        "airpods",
        "airpods_case",
        "bar_color",
        "reveal_over_borderless",
        "stay_on_screen",
        "bar_edge",
        "trace",
        "check_updates",
        "previews",
        "drag_rearrange",
        "start_menu",
        "start_button",
        "app_wheel",
        "app_middle_click",
        "battery_threshold",
        "group_windows",
        "language",
        "theme",
        "follow_windows",
        "tray_icon_size",
        "text_brightness",
        "active_indicator",
        "clock_size",
        "date_size",
        "date_brightness",
        "system_icon_brightness",
        "main_icon_size",
    ];
    for sec in parse_ini(old).iter().filter(|s| s.name == "general") {
        for (k, v) in &sec.entries {
            let place = k.strip_prefix("place_").is_some_and(|b| crate::placement::Block::parse(b).is_some());
            if !place && !EDITED.contains(&k.as_str()) && !RANGES.iter().any(|r| r.key == k) {
                out += &format!("{k} = {v}\n");
            }
        }
    }
    if !e.ha_url.trim().is_empty() || !e.token_file.trim().is_empty() {
        out += "\n[homeassistant]\n";
        out += &format!("url = {}\n", e.ha_url.trim());
        out += &format!("token_file = {}\n", e.token_file.trim());
        if !e.phone_battery.trim().is_empty() {
            out += &format!("phone_battery = {}\n", e.phone_battery.trim());
        }
        if !e.phone_home.trim().is_empty() {
            out += &format!("phone_home = {}\n", e.phone_home.trim());
        }
    }
    if !e.hue_bridge.trim().is_empty() || !e.hue_key_file.trim().is_empty() {
        out += "\n[hue]\n";
        out += &format!("bridge = {}\n", e.hue_bridge.trim());
        out += &format!("key_file = {}\n", e.hue_key_file.trim());
    }
    if !e.main_light.trim().is_empty() {
        out += "\n[smarthome]\n";
        out += &format!("main_light = {}\n", e.main_light.trim());
    }
    for b in &e.buttons {
        b.write(&mut out);
    }
    let custom: Vec<String> = e.custom_groups.iter().filter(|g| g.len() > 1).map(|g| g.join(", ")).collect();
    if !e.never_group.is_empty() || !e.always_group.is_empty() || !custom.is_empty() {
        out += "\n[grouping]\n";
        for a in &e.never_group {
            out += &format!("never = {a}\n");
        }
        for a in &e.always_group {
            out += &format!("always = {a}\n");
        }
        for g in &custom {
            out += &format!("custom = {g}\n");
        }
    }
    // An item still being filled in isn't written.
    let commands: Vec<&MenuItem> = e.commands.iter().filter(|m| m.complete()).collect();
    if !commands.is_empty() || !e.commands_bad.is_empty() {
        out += "\n[commands]\n";
        for m in commands {
            out += &format!("{}\n", m.line());
        }
        for (k, v) in &e.commands_bad {
            out += &format!("{k} = {v}\n");
        }
    }
    if e.battery_own != Default::default() {
        out += "\n[batteries]\n";
        for d in &e.battery_own.hide {
            out += &format!("hide = {d}\n");
        }
        for (d, own) in &e.battery_own.names {
            out += &format!("name = {d} | {own}\n");
        }
        for (d, below) in &e.battery_own.below {
            out += &format!("below = {d} | {below}\n");
        }
    }
    if !e.paired_devices.is_empty() || !e.paired_hidden.is_empty() {
        out += "\n[switcher]\n";
        for d in &e.paired_devices {
            out += &format!("paired = {}\n", d.trim());
        }
        for d in &e.paired_hidden {
            out += &format!("hidden = {}\n", d.trim());
        }
    }
    if e.volume_folded || !e.volume_hidden.is_empty() {
        out += "\n[volume]\n";
        if e.volume_folded {
            out += "folded = 1\n";
        }
        for exe in &e.volume_hidden {
            out += &format!("hide = {exe}\n");
        }
    }
    if !e.output_devices.is_empty() {
        out += "\n[output_devices]\n";
        for (name, kind) in &e.output_devices {
            out += &format!("device = {}\n", crate::outputs::format_line(name, *kind));
        }
    }
    if !e.live_icons.is_empty() || !e.live_bad.is_empty() {
        out += "\n[live_icons]\n";
        for li in &e.live_icons {
            out += &format!("{} = {}\n", li.name, li.line());
        }
        for (k, v) in &e.live_bad {
            out += &format!("{k} = {v}\n");
        }
    }
    // No `[pins]`: what's pinned is the pin set's, not a setting, so
    // a version of the settings never changes it. An old file's section
    // goes at the first save; the first set was made from it at start.
    // Sections the settings window doesn't edit (battery scripts, and any
    // added by hand) are kept as they were.
    for sec in parse_ini(old).iter().filter(|s| !s.name.is_empty() && !WRITTEN_SECTIONS.contains(&s.name.as_str())) {
        out += &format!("\n[{}]\n", sec.name);
        for (k, v) in &sec.entries {
            out += &format!("{k} = {v}\n");
        }
    }
    out
}

/// The sections [`write`] writes itself from the settings window's values.
const WRITTEN_SECTIONS: [&str; 13] = [
    "volume",
    "commands",
    "batteries",
    "general",
    "homeassistant",
    "hue",
    "smarthome",
    "switcher",
    "button",
    "grouping",
    "output_devices",
    "pins",
    "live_icons",
];

/// What a new install starts with, by Quick start or the guided setup.
/// Existing files are never changed by
/// this: the defaults in [`Config::default`] stay as they were.
///
/// On: the output switcher and media buttons on the bar, paired Bluetooth
/// audio used in the last month in the switcher. Off until chosen: smart
/// home, NimbleBar's own Start menu and Win+1 to 9 (the keyboard hook),
/// and reading AirPods' battery (it listens for Bluetooth broadcasts).
pub fn new_install_defaults(e: &mut Editable) {
    e.bar_outputs = true;
    e.bar_media = true;
    e.switcher_paired = true;
    e.switcher_recent = true;
    e.airpods = false;
    e.smart_home = false;
    e.own_start = false;
    e.win_numbers = false;
    e.notifications_button = true;
    // Minimal to start: the panel's pieces are
    // buttons of their own now, each off until chosen.
    e.quick_settings = false;
    e.dead_zone = true;
}

/// App buttons as small as Windows' own small ones: 16 pixel icons.
pub fn small_apps(s: &mut Sliders) {
    s.set(APP_ICON_SIZE, 16);
    s.set(APP_WIDTH, 32);
}

/// Every setting as a new copy of NimbleBar starts, but what the user made
/// or connected: pins, smart home and its buttons, live icons, menu items,
/// devices.
pub fn reset(old: Editable) -> Editable {
    let mut e = editable("");
    new_install_defaults(&mut e);
    e.pins = old.pins;
    e.buttons = old.buttons;
    e.ha_url = old.ha_url;
    e.token_file = old.token_file;
    e.phone_battery = old.phone_battery;
    e.phone_home = old.phone_home;
    e.hue_bridge = old.hue_bridge;
    e.hue_key_file = old.hue_key_file;
    e.main_light = old.main_light;
    e.smart_home = old.smart_home;
    e.live_icons = old.live_icons;
    e.live_bad = old.live_bad;
    e.output_devices = old.output_devices;
    e.paired_devices = old.paired_devices;
    e.paired_hidden = old.paired_hidden;
    e.volume_hidden = old.volume_hidden;
    e.volume_folded = old.volume_folded;
    e.autostart = old.autostart;
    e.commands = old.commands;
    e.commands_bad = old.commands_bad;
    e.battery_own = old.battery_own;
    e
}

/// The settings file's text with one change made through the editable form
/// (the bar's own changes: hiding a device from the switcher).
pub fn with_edit(old: &str, f: impl FnOnce(&mut Editable)) -> String {
    let mut e = editable(old);
    f(&mut e);
    write(&e, old)
}

/// `pin = <spec> | <exe>`: the part after `|` is the exe whose windows the pin
/// owns, for a pin that starts something else first: a launcher script that
/// picks options and then runs the real app (`wscript.exe scrcpy-auto.vbs`
/// opens `scrcpy.exe`). Without it a pin owns the windows of the exe it
/// starts. `|` can't occur in a Windows path, so the split is unambiguous.
pub fn split_pin(line: &str) -> (&str, Option<&str>) {
    match line.split_once('|') {
        Some((spec, w)) => (spec.trim(), Some(w.trim()).filter(|w| !w.is_empty())),
        None => (line.trim(), None),
    }
}

fn resolve_pin(base: &Path, p: &str) -> String {
    if p.to_ascii_lowercase().starts_with("shell:") {
        p.to_string()
    } else {
        resolve(base, p).to_string_lossy().into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\u{feff}; comment
[General]
reveal_over_borderless = 0
trace=yes
theme = dark
bar_color = #101012

[homeassistant]
url = ws://192.168.1.20:8123/api/websocket
token_file = secrets/token.txt
main_light = light.desk

[pins]
pin = shell:AppsFolder\\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App
pin = apps/firefox.lnk

[button]
entity = light.desk
icon_on = icons/on.ico
icon_off = icons/off.ico

[button]
# no entity
icon_on = x.ico

[button]
entity = switch.fan
service = turn_on
";

    #[test]
    fn apps_hidden_from_the_volume_panel_are_kept() {
        let old = "[general]\n\n[volume]\nhide = Chrome.exe\nhide = chrome.exe\nhide = system\nfolded = 1\n";
        let e = editable(old);
        assert_eq!((e.volume_hidden.clone(), e.volume_folded), (vec!["chrome.exe".to_string(), "system".into()], true));
        let again = editable(&write(&e, old));
        assert_eq!((again.volume_hidden, again.volume_folded), (e.volume_hidden, true));
        assert!(!write(&editable(""), old).contains("[volume]"));
    }

    #[test]
    fn ini_sections_repeat_and_keep_order() {
        let s = parse_ini(SAMPLE);
        let names: Vec<_> = s.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["", "general", "homeassistant", "pins", "button", "button", "button"]);
        assert_eq!(s[1].get("TRACE"), Some("yes"));
    }

    #[test]
    fn full_config() {
        let base = Path::new("base");
        let c = parse(SAMPLE, base);
        assert!(!c.reveal_over_borderless);
        assert!(c.trace);
        assert_eq!(c.bar_color, Some(crate::theme::Rgb(0x10, 0x10, 0x12)));
        let ha = c.ha.unwrap();
        assert_eq!(ha.url, "ws://192.168.1.20:8123/api/websocket");
        assert_eq!(ha.token_file, base.join("secrets/token.txt"));
        assert_eq!(ha.buttons.len(), 2);
        assert_eq!(ha.buttons[0].entity, "light.desk");
        assert_eq!(ha.buttons[0].service, "toggle");
        assert_eq!(ha.buttons[0].icon_on, Some(base.join("icons/on.ico")));
        assert_eq!(ha.buttons[1].service, "turn_on");
        assert_eq!(ha.main_light.as_deref(), Some("light.desk"));
        assert_eq!(c.pins.len(), 2);
        assert!(c.pins[0].starts_with("shell:AppsFolder"));
        assert_eq!(c.pins[1], base.join("apps/firefox.lnk").to_string_lossy());
        assert_eq!(c.warnings.len(), 1, "{:?}", c.warnings);
    }

    #[test]
    fn editable_round_trip_keeps_icons() {
        let old = "[general]\nbar_color = #101010\ntrace = 1\n[homeassistant]\nurl = ws://h/api/websocket\ntoken_file = t.txt\nmain_light = light.a\n[button]\nentity = light.a\nicon_on = on.ico\n[pins]\npin = x.lnk\n";
        let mut e = editable(old);
        assert_eq!(e.bar_color, "#101010");
        assert!(e.trace && e.reveal_over_borderless);
        assert_eq!(e.buttons.len(), 1);
        assert_eq!(e.buttons[0].entity, "light.a");
        assert_eq!(e.buttons[0].extra, [("icon_on".to_string(), "on.ico".to_string())]);
        // Pins aren't settings: not read into the form, not written.
        assert!(e.pins.is_empty());
        e.pins = vec!["y.lnk".into()];
        let t = write(&e, old);
        assert!(!t.contains("[pins]") && !t.contains("y.lnk") && !t.contains("x.lnk"), "{t}");
        e.pins.clear();
        e.buttons.push(ButtonDef {
            id: "fan".into(),
            entity: "switch.fan".into(),
            mode: "toggle".into(),
            icon: "fan".into(),
            ..Default::default()
        });
        let text = write(&e, old);
        let again = editable(&text);
        assert_eq!(again, e);
        assert!(text.contains("icon_on = on.ico"));
        let cfg = parse(&text, Path::new("."));
        assert_eq!(cfg.ha.unwrap().buttons.len(), 2);
    }

    #[test]
    fn themes_and_following() {
        let c = parse("[general]\ntheme = auto\n", Path::new("."));
        assert_eq!((c.theme.as_str(), c.follow_windows), ("dark", true));
        let c = parse("[general]\ntheme = Graphite\n", Path::new("."));
        assert_eq!((c.theme.as_str(), c.follow_windows), ("graphite", false));
        let c = parse("[general]\nfollow_windows = 1\ntheme = sepia\n", Path::new("."));
        assert_eq!((c.theme.as_str(), c.follow_windows), ("sepia", true));
        let e = editable("[general]\ntheme = slate\nfollow_windows = 0\n");
        let again = editable(&write(&e, ""));
        assert_eq!((again.theme.as_str(), again.follow_windows), ("slate", false));
    }

    #[test]
    fn button_defs_round_trip_and_build() {
        let defs = button_defs(&parse_ini(BUTTONS));
        assert_eq!(defs.len(), 3);
        assert_eq!(
            (defs[0].id.as_str(), defs[0].icon.as_str(), defs[0].mode.as_str()),
            ("reading_lamp", "power-plug", "toggle")
        );
        let mut e = Editable { buttons: defs, ..Default::default() };
        e.buttons[0].icon = "light-switch".into();
        e.buttons[2].sliders = "light.living_room".into();
        let text = write(&e, "");
        let again = editable(&text);
        assert_eq!(again.buttons, e.buttons);
        let b: Vec<Button> = again.buttons.iter().filter_map(|d| d.to_button(Path::new(""))).collect();
        assert_eq!(b[0].mdi.as_deref(), Some("light-switch"));
        assert_eq!(b[1].service, "turn_on");
        assert_eq!(b[1].data.as_deref(), Some("{\"variables\":{\"seconds\":30}}"));
        assert!(b[2].scene);
        assert_eq!(b[2].sliders.as_deref(), Some("light.living_room"));
        // Placeholders are dropped from the editable list.
        assert!(editable("[button]\nentity = light.REPLACE_ME\n").buttons.is_empty());
    }

    #[test]
    fn pin_can_name_the_exe_whose_windows_it_owns() {
        assert_eq!(split_pin("C:\\a\\x.lnk"), ("C:\\a\\x.lnk", None));
        assert_eq!(split_pin(" C:\\a\\x.lnk |  C:\\b\\y.exe "), ("C:\\a\\x.lnk", Some("C:\\b\\y.exe")));
        assert_eq!(split_pin("x.lnk |"), ("x.lnk", None));
        let base = Path::new("C:\\base");
        let c = parse("[pins]\npin = pins/s.lnk | C:\\t\\scrcpy.exe\n", base);
        assert_eq!(c.pins, [format!("{} | C:\\t\\scrcpy.exe", base.join("pins/s.lnk").to_string_lossy())]);
    }

    #[test]
    fn empty_file_gives_defaults() {
        let c = parse("", Path::new("."));
        assert_eq!(c, Config::default());
        assert!(c.reveal_over_borderless);
    }

    #[test]
    fn ha_needs_url_and_token() {
        let c = parse("[homeassistant]\nurl = ws://x/api/websocket\n", Path::new("."));
        assert!(c.ha.is_none());
        assert_eq!(c.warnings.len(), 1);
    }

    #[test]
    fn grouping_round_trip() {
        let text = "[general]\ngroup_windows = 0\nprevious = x\n[grouping]\nnever = Notepad.exe\nalways = chrome.exe, code.exe\ncustom = steam.exe, EpicGamesLauncher.exe\ncustom = lonely.exe\n";
        let c = parse(text, Path::new(""));
        assert!(!c.grouping.by_default);
        assert_eq!(c.grouping.never, ["notepad.exe"]);
        assert_eq!(c.grouping.always, ["chrome.exe", "code.exe"]);
        assert_eq!(c.grouping.custom, [vec!["steam.exe".to_string(), "epicgameslauncher.exe".into()]]);
        let e = editable(text);
        let again = editable(&write(&e, text));
        assert_eq!(again, e);
        assert!(e.previews && !e.own_start);
    }

    const BUTTONS: &str = "; comment\n[button]\nid=reading_lamp\nlabel=Reading lamp\nicon=power-plug\nentity=switch.reading_lamp\nmode=toggle\n\n[button]\nid=fan_timer\nlabel=Fan for 30s\nicon=power-sleep\nentity=script.fan_timer\nmode=script\ndata={\"variables\":{\"seconds\":30}}\n\n[button]\nid=all_off\nlabel=All off\nicon=lightbulb-off\nentity=scene.all_off\nmode=scene\n";

    #[test]
    fn button_sections_become_buttons() {
        let mut w = Vec::new();
        let b = parse_buttons(&parse_ini(BUTTONS), Path::new(""), &mut w);
        assert_eq!(b.len(), 3);
        assert_eq!((b[0].entity.as_str(), b[0].service.as_str(), b[0].scene), ("switch.reading_lamp", "toggle", false));
        assert_eq!(b[1].service, "turn_on");
        assert_eq!(b[1].data.as_deref(), Some("{\"variables\":{\"seconds\":30}}"));
        assert_eq!(b[1].label.as_deref(), Some("Fan for 30s"));
        assert!(b[2].scene);
        assert_eq!(b[2].mdi.as_deref(), Some("lightbulb-off"));
        assert!(w.is_empty());
        // A picture is used only when the section names one.
        assert!(b.iter().all(|b| b.icon_on.is_none()));
        let b = parse_buttons(&parse_ini("[button]\nentity=light.desk\nicon_on=x.ico\n"), Path::new("base"), &mut w);
        assert_eq!(b[0].icon_on, Some(Path::new("base").join("x.ico")));
    }

    #[test]
    fn home_assistant_needs_an_address_and_a_token() {
        let c = parse("[homeassistant]\ntoken_file = t.txt\n", Path::new("base"));
        assert!(c.ha.is_none());
        assert!(c.warnings.iter().any(|w| w.contains("needs `token_file` and `url`")), "{:?}", c.warnings);
    }

    #[test]
    fn bar_edge_setting() {
        // A file from before the setting keeps the bar at the bottom.
        assert_eq!(parse("[general]\ntrace = 0\n", Path::new("")).bar_edge, Edge::Bottom);
        for edge in Edge::ALL {
            let mut e = editable("");
            e.bar_edge = edge;
            let text = write(&e, "[general]\nbar_edge = left\n");
            assert_eq!(text.matches("bar_edge").count(), 1, "{text}");
            assert_eq!(parse(&text, Path::new("")).bar_edge, edge);
            assert_eq!(editable(&text).bar_edge, edge);
        }
        let c = parse("[general]\nbar_edge = middle\n", Path::new(""));
        assert_eq!((c.bar_edge, c.warnings.len()), (Edge::Bottom, 1));
    }

    #[test]
    fn stay_on_screen_setting() {
        // A file from before the setting keeps a bar that hides.
        assert!(!parse("[general]\ntrace = 0\n", Path::new("")).stay_on_screen);
        let mut e = editable("");
        e.stay_on_screen = true;
        let text = write(&e, "");
        assert!(parse(&text, Path::new("")).stay_on_screen);
        assert!(editable(&text).stay_on_screen);
    }

    /// The settings file is the same whatever language NimbleBar speaks.
    #[test]
    fn language_setting() {
        assert_eq!(parse("", Path::new("")).language, "");
        let text = |code: &str| write(&editable(&format!("[general]\nlanguage = {code}\n")), "");
        // One of a newer NimbleBar is kept.
        for code in ["", "de", "pt-BR", "xx"] {
            let c = parse(&text(code), Path::new(""));
            assert_eq!((c.language.as_str(), c.warnings.len()), (code, 0));
        }
        let english = text("ja");
        for l in crate::lang::LANGUAGES {
            crate::lang::speak(l.code, &[]);
            assert_eq!(text("ja"), english, "{}", l.code);
        }
    }

    #[test]
    fn start_button_setting() {
        assert_eq!(parse("", Path::new("")).start_button, StartButton::Centre);
        let c = parse("[general]\nstart_button = Hidden\n", Path::new(""));
        assert_eq!(c.start_button, StartButton::Hidden);
        let mut e = editable("[general]\nstart_button = left\n");
        assert_eq!(e.start_button, StartButton::Left);
        e.start_button = StartButton::Hidden;
        assert_eq!(parse(&write(&e, ""), Path::new("")).start_button, StartButton::Hidden);
    }

    #[test]
    fn output_devices_round_trip() {
        use crate::outputs::DevIcon;
        let t = "[output_devices]\ndevice = headphones | Line (Steinberg UR22C)\ndevice = hidden | Realtek Digital Output\n";
        let c = parse(t, Path::new(""));
        assert_eq!(
            c.output_devices,
            vec![
                ("Line (Steinberg UR22C)".to_string(), DevIcon::Headphones),
                ("Realtek Digital Output".to_string(), DevIcon::Hidden)
            ]
        );
        let e = editable(t);
        assert_eq!(parse(&write(&e, t), Path::new("")).output_devices, c.output_devices);
    }

    #[test]
    fn restore_click_defaults_on_with_sliders() {
        let t = "[button]\nid = c\nentity = scene.x\nmode = scene\nsliders = light.y\n[button]\nid = d\nentity = scene.z\nmode = scene\nsliders = light.y\nclick = run\nsliders_open = right-click\n[button]\nid = e\nentity = switch.a\n";
        let def = |id: &str| editable(t).buttons.into_iter().find(|b| b.id == id).unwrap();
        let b = |id: &str| def(id).to_button(Path::new("")).unwrap();
        assert!(b("c").restore);
        assert!(!b("d").restore);
        assert!(!b("e").restore);
        assert!(b("c").hover_sliders && !b("d").hover_sliders && !b("e").hover_sliders);
        let e = editable(t);
        assert_eq!(editable(&write(&e, t)).buttons[1].click, "run");
        assert_eq!(editable(&write(&e, t)).buttons[1].sliders_open, "right-click");
    }

    #[test]
    fn slider_settings() {
        for (i, r) in RANGES.iter().enumerate() {
            assert_eq!(r.i, i, "{}", r.key);
            assert!(r.min <= r.default && r.default <= r.max, "{}", r.key);
        }
        let c = parse("", Path::new(""));
        assert_eq!(c.sliders, Sliders::default());
        assert_eq!(c.sliders.get(TRAY_ICON_SIZE), 16);
        let c = parse(
            "[general]\ntray_icon_size = 24\ntext_brightness = 85%\nactive_indicator = 0\ndate_size = 10\n",
            Path::new(""),
        );
        assert_eq!(
            (
                c.sliders.get(TRAY_ICON_SIZE),
                c.sliders.get(TEXT_BRIGHTNESS),
                c.sliders.get(ACTIVE_INDICATOR),
                c.sliders.get(DATE_SIZE)
            ),
            (24, 85, 0, 10)
        );
        let c = parse("[general]\ntray_icon_size = 99\n", Path::new(""));
        assert_eq!((c.sliders.get(TRAY_ICON_SIZE), c.warnings.len()), (16, 1));
        let mut e = editable("");
        e.sliders.set(TEXT_BRIGHTNESS, 80);
        let text = write(&e, "");
        assert!(text.contains("text_brightness = 80") && !text.contains("tray_icon_size"));
        assert_eq!(parse(&text, Path::new("")).sliders.get(TEXT_BRIGHTNESS), 80);
        // Every slider's key is the window's to write: back at its default,
        // the old line goes, rather than being kept as an unknown key.
        for r in RANGES {
            let old = format!("[general]\n{} = {}\n", r.key, r.min);
            let mut e = editable(&old);
            assert_eq!(e.sliders.get(r), r.min, "{}", r.key);
            e.sliders.set(r, r.default);
            assert!(!write(&e, &old).contains(r.key), "{}", r.key);
        }
    }

    #[test]
    fn phone_settings() {
        let old = "[homeassistant]\nurl = ws://h/api/websocket\ntoken_file = t.txt\nphone_battery = sensor.p_battery_level\nphone_home = binary_sensor.p_home\n";
        let c = parse(old, Path::new(""));
        let ha = c.ha.unwrap();
        assert_eq!(ha.phone_battery.as_deref(), Some("sensor.p_battery_level"));
        assert_eq!(ha.phone_home.as_deref(), Some("binary_sensor.p_home"));
        let mut e = editable(old);
        e.battery_own.set_below("Phone", Some(0));
        let text = write(&e, old);
        assert_eq!(editable(&text), e);
        assert_eq!(parse(&text, Path::new("")).battery_own.below("phone"), Some(0));
    }

    #[test]
    fn battery_threshold_setting() {
        assert_eq!(parse("", Path::new("")).battery_threshold, 50);
        assert_eq!(parse("[general]\nbattery_threshold = 30%\n", Path::new("")).battery_threshold, 30);
        let c = parse("[general]\nbattery_threshold = 300\n", Path::new(""));
        assert_eq!((c.battery_threshold, c.warnings.len()), (50, 1));
        let mut e = editable("");
        e.battery_threshold = 0;
        assert_eq!(parse(&write(&e, ""), Path::new("")).battery_threshold, 0);
    }

    #[test]
    fn app_wheel_setting_and_switching() {
        assert_eq!(parse("", Path::new("")).app_wheel, AppWheel::Volume);
        assert_eq!(parse("[general]\napp_wheel = shift\n", Path::new("")).app_wheel, AppWheel::Shift);
        let mut e = editable("");
        e.app_wheel = AppWheel::Windows;
        assert_eq!(parse(&write(&e, ""), Path::new("")).app_wheel, AppWheel::Windows);
        assert!(
            !AppWheel::Volume.switches(true)
                && AppWheel::Windows.switches(false)
                && AppWheel::Shift.switches(true)
                && !AppWheel::Shift.switches(false)
        );
        let w = [10, 20, 30];
        assert_eq!(next_window(&w, 20, -120), Some(30));
        assert_eq!(next_window(&w, 30, -120), Some(10));
        assert_eq!(next_window(&w, 10, 120), Some(30));
        assert_eq!(next_window(&w, 99, 120), Some(10));
        assert_eq!(next_window(&[], 1, 1), None);
    }

    #[test]
    fn the_automatic_update_check_is_off_until_turned_on() {
        assert!(!Config::first_run().check_updates);
        assert!(!parse("[general]\ntheme = dark\n", Path::new("")).check_updates);
        let odd = parse("[general]\ncheck_updates = daily\n", Path::new(""));
        assert_eq!((odd.check_updates, odd.warnings.len()), (false, 1));
        let mut e = editable("");
        assert!(!e.check_updates);
        e.check_updates = true;
        let saved = write(&e, "");
        assert!(parse(&saved, Path::new("")).check_updates && editable(&saved).check_updates);
    }

    #[test]
    fn app_middle_click_setting() {
        assert_eq!(parse("[general]\ntheme = dark\n", Path::new("")).app_middle_click, MiddleClick::New);
        assert_eq!(parse("[general]\napp_middle_click = Close\n", Path::new("")).app_middle_click, MiddleClick::Close);
        let odd = parse("[general]\napp_middle_click = quit\n", Path::new(""));
        assert_eq!((odd.app_middle_click, odd.warnings.len()), (MiddleClick::New, 1));
        for m in MiddleClick::ALL {
            let mut e = editable("");
            e.app_middle_click = m;
            assert_eq!(parse(&write(&e, ""), Path::new("")).app_middle_click, m);
            // A pinned app that isn't running starts either way.
            assert_eq!(m.act(0, true), MiddleAct::Start);
            assert_eq!(m.act(0, false), MiddleAct::Start);
        }
        assert_eq!(MiddleClick::New.act(2, true), MiddleAct::NewWindow);
        assert_eq!(MiddleClick::New.act(2, false), MiddleAct::ShowFront);
        assert_eq!(MiddleClick::Close.act(2, true), MiddleAct::CloseFront);
    }

    #[test]
    fn sections_the_window_doesnt_edit_survive_a_save() {
        let old = "[general]\ntheme = slate\n[battery_scripts]\nmouse = powershell -NoProfile -File C:\\x\\mouse.ps1\n[pins]\npin = notepad.exe\n";
        let text = write(&editable(old), old);
        let cfg = load(&text, Path::new("."));
        assert_eq!(cfg.battery_scripts, vec!["powershell -NoProfile -File C:\\x\\mouse.ps1".to_string()]);
        // The old `[pins]` goes: pins are the pin set's now.
        assert_eq!(text.matches("[pins]").count(), 0);
        assert_eq!(cfg.pins.len(), 0);
        assert_eq!(text.matches("[general]").count(), 1);
    }

    #[test]
    fn smart_home_and_hue() {
        // Hue alone turns smart home on, main light from [smarthome].
        let hue_only = "[hue]\nbridge = 192.168.1.30\nkey_file = hue-key.txt\n[smarthome]\nmain_light = hue.group.1\n[button]\nentity = hue.scene.AbC\nmode = scene\n";
        let c = load(hue_only, Path::new("."));
        let ha = c.ha.as_ref().unwrap();
        assert!(c.smart_home && ha.url.is_empty());
        assert_eq!(ha.hue.as_ref().unwrap().bridge, "192.168.1.30");
        assert_eq!(ha.main_light.as_deref(), Some("hue.group.1"));
        assert_eq!(ha.buttons.len(), 1);
        // Turned off: kept in the file, nothing runs.
        let off = format!("[general]\nsmart_home = 0\n{hue_only}");
        assert!(load(&off, Path::new(".")).ha.is_none());
        // An older file with Home Assistant and no smart_home line stays on,
        // and its main_light under [homeassistant] still counts.
        let old = "[homeassistant]\nurl = ws://homeassistant.local:8123/api/websocket\ntoken_file = t.txt\nmain_light = light.desk\n";
        let c = load(old, Path::new("."));
        assert!(c.smart_home);
        assert_eq!(c.ha.unwrap().main_light.as_deref(), Some("light.desk"));
        // A new install: off.
        assert!(!load("", Path::new(".")).smart_home);
        // Saving keeps all of it, main_light moving to [smarthome].
        let text = write(&editable(old), old);
        let again = load(&text, Path::new("."));
        assert_eq!(again.ha.unwrap().main_light.as_deref(), Some("light.desk"));
        assert!(text.contains("[smarthome]") && text.contains("smart_home = 1"));
        let text = write(&editable(hue_only), hue_only);
        assert!(text.contains("[hue]\nbridge = 192.168.1.30\nkey_file = hue-key.txt"));
    }

    #[test]
    fn new_install_defaults_written_and_read() {
        let mut e = editable("");
        new_install_defaults(&mut e);
        e.features_hint = true;
        let c = load(&write(&e, ""), Path::new("."));
        assert!(c.bar_outputs && c.bar_media && c.switcher_paired && c.switcher_recent && c.features_hint);
        assert!(!c.smart_home && !c.own_start && !c.win_numbers && !c.airpods);
        // For the few who want it: never on unasked.
        assert!(!c.bluetooth_rescue);
        // An existing file without these keys keeps the old defaults.
        let old = load("[general]\ntheme = dark\n", Path::new("."));
        assert!(!old.bar_outputs && !old.switcher_recent && old.win_numbers);
    }

    #[test]
    fn a_reset_is_a_new_install_that_keeps_what_was_made() {
        let mut old =
            editable("[general]\nairpods = 1\nwin_numbers = 1\nsmart_home = 1\n[smarthome]\nmain_light = light.desk\n");
        old.pins = vec!["y.lnk".into()];
        let e = reset(old);
        let mut new = editable("");
        new_install_defaults(&mut new);
        assert!(!e.airpods && !e.win_numbers && e.bar_outputs && e.bar_media);
        assert_eq!((e.smart_home, e.main_light.as_str(), e.pins.len()), (true, "light.desk", 1));
        new.smart_home = true;
        new.main_light = "light.desk".into();
        assert_eq!(write(&e, ""), write(&new, ""));
    }

    #[test]
    fn every_block_can_be_moved_and_moved_back() {
        use crate::placement::{Block, Place};
        for b in Block::ALL {
            let mut e = editable("");
            e.places.push((b, Place::LeftEdge));
            let text = write(&e, "");
            assert_eq!(load(&text, Path::new(".")).places, [(b, Place::LeftEdge)]);
            // Written once however often it's saved, and gone once undone.
            let mut e = editable(&text);
            assert_eq!(write(&e, &text).matches("place_").count(), 1, "{b:?}");
            e.places.clear();
            assert!(!write(&e, &text).contains("place_"), "{b:?}");
        }
    }

    #[test]
    fn a_live_colour_key_without_a_layer_is_only_a_warning() {
        // `live_color` is `live_` and `_color` overlapping: it used to
        // stop the program at start.
        let c = load("[general]\nlive_color = x\nlive__color = y\nlive_used_color = #E03030\n", Path::new("."));
        assert_eq!(c.live_colors[2], "#E03030");
        assert!(c.warnings.iter().any(|w| w.contains("live_color")), "{:?}", c.warnings);
        assert_eq!(live_colour_layer("live_ahead_color"), Some(3));
        assert_eq!(live_colour_layer("live_color"), None);
    }

    #[test]
    fn a_first_run_needs_no_keyboard_hook() {
        // Before any settings file: neither use of the hook is on, so
        // `win::winkey::start` installs nothing.
        let c = Config::first_run();
        assert!(!c.own_start && !c.win_numbers);
        // Nor does it listen for AirPods before that is chosen.
        assert!(!c.airpods);
        // It agrees with what a new install then saves.
        let mut e = editable("");
        new_install_defaults(&mut e);
        assert_eq!((e.own_start, e.win_numbers, e.airpods), (c.own_start, c.win_numbers, c.airpods));
        // An existing file without the keys is read as before.
        assert!(Config::default().win_numbers && Config::default().airpods);
    }

    #[test]
    fn bluetooth_rescue_off_until_asked_and_kept() {
        assert!(!load("[general]\nairpods = 1\n", Path::new(".")).bluetooth_rescue);
        let on = write(
            &{
                let mut e = editable("");
                e.bluetooth_rescue = true;
                e
            },
            "",
        );
        assert!(load(&on, Path::new(".")).bluetooth_rescue);
        assert_eq!(write(&editable(&on), &on).matches("bluetooth_rescue").count(), 1);
    }

    #[test]
    fn own_commands_and_send_to_phone() {
        let text = "[general]\nsend_to_phone = powershell -File phone\\send-to-phone.ps1\n[commands]\ncommand = Lights off | powershell -File lights-off.ps1\ncommand = broken\n";
        let c = load(text, Path::new("."));
        assert_eq!(c.send_to_phone.as_deref(), Some("powershell -File phone\\send-to-phone.ps1"));
        assert_eq!(
            c.commands,
            vec![MenuItem {
                name: "Lights off".into(),
                run: crate::menu_items::Run::Command("powershell -File lights-off.ps1".into())
            }]
        );
        assert_eq!(c.warnings.len(), 1);
        // The settings window keeps both when it saves, and the line it
        // couldn't read.
        let mut e = editable(text);
        let saved = write(&e, text);
        let again = load(&saved, Path::new("."));
        assert_eq!(again.commands, c.commands);
        assert!(again.send_to_phone.is_some() && saved.contains("command = broken"));
        // One not filled in yet isn't written; one removed goes.
        e.commands.push(MenuItem::empty());
        assert_eq!(load(&write(&e, text), Path::new(".")).commands.len(), 1);
        e.commands.clear();
        assert!(!write(&e, text).contains("Lights off"));
    }

    #[test]
    fn battery_devices_round_trip() {
        let mut e = editable("");
        assert!(!write(&e, "").contains("[batteries]"));
        e.battery_own.set_hidden("Game controller", true);
        e.battery_own.rename("Razer Viper", "My mouse");
        e.battery_own.set_below("Phone", Some(0));
        e.airpods_case = ShowCase::Lowest;
        let text = write(&e, "");
        assert_eq!(load(&text, Path::new(".")).battery_own, e.battery_own);
        assert_eq!(editable(&text), e);
        // Shown again, the line goes from the file.
        e.battery_own = Default::default();
        assert!(!write(&e, &text).contains("Game controller"));
    }

    #[test]
    fn live_icons_on_only_when_chosen() {
        let with = "[general]\n[live_icons]\nw = color=#2563eb outer=system.cpu\n";
        // A file with icons and no line keeps them; a new one has none.
        assert!(parse(with, Path::new("")).live_on);
        assert!(!parse("", Path::new("")).live_on);
        let off = "[general]\nlive_icons_on = 0\n[live_icons]\nw = color=#2563eb outer=system.cpu\n";
        assert!(parse(off, Path::new("")).live_icons.is_empty());
        // Off keeps them in the file, to come back.
        let e = editable(off);
        assert!(!e.live_on && e.live_icons.len() == 1);
        assert!(write(&e, off).contains("w = letter="));
    }

    #[test]
    fn live_icons_write_back() {
        let text = "[general]\ntheme = dark\n[live_icons]\nalex = letter=A color=#2563eb inner=sensor.s outer=sensor.w\nbad = color=nope\n[app_icons]\na = live:alex\n";
        let mut e = editable(text);
        assert_eq!((e.live_icons.len(), e.live_bad.len()), (1, 1));
        e.live_icons.push(crate::live_icon::LiveIcon::for_pc(
            "pc_cpu",
            &crate::live_icon::PC_VALUES[0],
            crate::theme::Rgb(1, 2, 3),
        ));
        let out = write(&e, text);
        let c = parse(&out, Path::new(""));
        assert_eq!(c.live_icons.len(), 2);
        assert!(out.contains("bad = color=nope"));
        assert!(out.contains("[app_icons]\na = live:alex"));
        assert_eq!(out.matches("[live_icons]").count(), 1);
    }

    #[test]
    fn a_smart_home_button_takes_a_picture() {
        let mut w = Vec::new();
        let text = "[button]\nentity = light.desk\nicon = icons\\Lamp.PNG\n[button]\nentity = light.hall\nicon = mdi:Lightbulb\n";
        let b = parse_buttons(&parse_ini(text), Path::new("base"), &mut w);
        assert_eq!((b[0].picture.as_deref(), b[0].mdi.as_deref()), (Some("icons\\Lamp.PNG"), None));
        assert_eq!((b[1].picture.as_deref(), b[1].mdi.as_deref()), (None, Some("lightbulb")));
    }

    #[test]
    fn an_app_can_keep_its_own_icon() {
        let c = parse("[app_icons]\nspotify.exe = own\n", Path::new("."));
        assert_eq!(c.app_icons[0].1, AppIcon::Own);
        assert_eq!(AppIcon::parse(&AppIcon::Own.format()), Some(AppIcon::Own));
    }

    #[test]
    fn live_and_app_icons_read() {
        let text = "[general]\nsmart_home = 0\n[homeassistant]\nurl = ws://ha:8123/api/websocket\ntoken_file = t.txt\n[live_icons]\nAlex = letter=A color=#2563eb inner=sensor.s outer=sensor.w\nbad = color=nope\n[app_icons]\nvendor.app.work = live:Alex\ncom.squirrel.discord.discord = tray\nc:\\apps\\x.exe = C:\\icons\\x.png\n";
        let c = load(text, Path::new("."));
        assert_eq!(c.live_icons.len(), 1);
        assert_eq!(c.warnings.iter().filter(|w| w.contains("[live_icons] bad")).count(), 1);
        assert_eq!(c.app_icons[0], ("vendor.app.work".to_string(), AppIcon::Live("alex".into())));
        assert_eq!(c.app_icons[1].1, AppIcon::Tray);
        assert_eq!(c.app_icons[2].1, AppIcon::Image(r"C:\icons\x.png".into()));
        // Smart home off still reads Home Assistant for the live icons.
        assert!(c.ha.as_ref().is_some_and(|h| h.buttons.is_empty()));
    }

    #[test]
    fn set_line_changes_one_line_and_keeps_the_rest() {
        let text = "[general]\ntheme = dark\n\n[app_icons]\na = live:x\nb = tray\n\n[pins]\npin = c\n";
        let t = set_line(text, "app_icons", "a", Some("live:y"));
        assert!(t.contains("a = live:y\nb = tray") && t.contains("[pins]\npin = c"));
        let t = set_line(&t, "app_icons", "c", Some("tray"));
        assert!(t.contains("b = tray\nc = tray\n\n[pins]"), "{t}");
        let t = set_line(&t, "app_icons", "b", None);
        assert!(!t.contains("b = tray"));
        let t = set_line("[general]\ntheme = dark\n", "app_icons", "z", Some("tray"));
        assert!(t.ends_with("[general]\ntheme = dark\n\n[app_icons]\nz = tray\n"), "{t}");
    }

    #[test]
    fn live_style_defaults_match_the_sliders() {
        assert_eq!(live_style(&Sliders::default(), &Default::default()), crate::live_icon::Style::default());
        let red = ["".to_string(), String::new(), String::new(), "#e03030".into(), String::new()];
        assert_eq!(live_style(&Sliders::default(), &red).ahead.colour, Some(crate::theme::Rgb(0xE0, 0x30, 0x30)));
        let text = "[general]\nlive_ahead_color = #E03030\n";
        let c = load(text, Path::new("."));
        assert_eq!(c.live_colors[3], "#E03030");
        let mut e = editable(text);
        assert_eq!(e.live_colors[3], "#E03030");
        e.live_colors[3].clear();
        assert!(!write(&e, text).contains("live_ahead_color"));
    }

    #[test]
    fn places_read_and_write() {
        use crate::placement::{Block, Place};
        let text = "[general]\nplace_live = right_of:apps\nplace_clock = left_edge\nplace_tray = nowhere\n";
        let c = load(text, Path::new("."));
        assert_eq!(c.places, [(Block::Live, Place::RightOf(Block::Apps)), (Block::Clock, Place::LeftEdge)]);
        assert_eq!(c.warnings.iter().filter(|w| w.contains("place_tray")).count(), 1);
        let e = editable(text);
        let back = load(&write(&e, text), Path::new("."));
        assert_eq!(back.places, c.places);
    }
}
