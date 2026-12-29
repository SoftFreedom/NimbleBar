//! Pictures of what NimbleBar says in a language, for a speaker of it to
//! check: every settings page, the panels, the menus and the names over the
//! bar, with made-up names in them. Nothing on the screen changes.

use super::access_tests::in_window_as;
use super::*;
use crate::win::bar_tests::{app, dress, square, working};
use crate::win::flyout::Panel;
use crate::win::surface::DRAWN;
use crate::win::{self, menu, App, APP};

const SETTINGS: &str = "[general]
theme = dark
smart_home = 1
live_icons_on = 1
airpods = 1
[homeassistant]
url = ws://homeassistant.local:8123/api/websocket
token_file = token.txt
[button]
label = Desk
icon = desk-lamp
entity = light.desk
sliders = light.desk
[live_icons]
cpu = letter=C color=#D97757 outer=system.cpu
";

/// The pictures so far, and the words in each.
struct Book {
    dir: PathBuf,
    n: usize,
    said: Vec<serde_json::Value>,
}

impl Book {
    fn add(&mut self, part: &str, what: &str, (w, h, px): (i32, i32, Vec<u32>)) {
        self.n += 1;
        let file = format!("{:03}.png", self.n);
        std::fs::write(self.dir.join(&file), crate::png::encode_bgra(w as u32, h as u32, &px)).unwrap();
        let mut said = DRAWN.with(|d| std::mem::take(&mut *d.borrow_mut()));
        said.dedup();
        self.said.push(serde_json::json!({ "file": file, "part": part, "what": what, "said": said, "w": w, "h": h }));
    }

    /// The page on show, from top to bottom.
    fn page(&mut self, part: &str, what: &str) {
        with_win(|w| w.scroll = 0);
        for n in 0..40 {
            DRAWN.with(|d| d.borrow_mut().clear());
            let Some((picture, more)) = with_win(|w| {
                w.relayout();
                w.render();
                let s = w.surface.as_ref().unwrap();
                let picture = (s.w, s.h, s.pixels());
                let (was, v) = (w.scroll, w.view());
                w.scroll += (v.bottom - v.top) - w.p(60);
                w.relayout();
                (picture, w.scroll > was)
            }) else {
                return;
            };
            self.add(part, &if n == 0 { what.to_string() } else { format!("{what} (further down)") }, picture);
            if !more {
                break;
            }
        }
    }

    /// The menus `f` opens.
    fn menus(&mut self, what: &str, f: impl FnOnce()) {
        DRAWN.with(|d| d.borrow_mut().clear());
        menu::PICTURES.with(|p| *p.borrow_mut() = Some(Vec::new()));
        f();
        for s in menu::PICTURES.with(|p| p.borrow_mut().take()).unwrap() {
            self.add("Menus", what, (s.w, s.h, s.pixels()));
        }
    }

    fn panel(&mut self, what: &str, a: &mut App, p: Panel) {
        DRAWN.with(|d| d.borrow_mut().clear());
        if let Some((_, picture, _)) = a.panel_picture(p) {
            self.add("Panels", what, picture);
        }
    }
}

fn bar() -> App {
    let mut a = app(5, 1920, Edge::Bottom);
    a.dpi = 144;
    a.apply_metrics();
    dress(&mut a, square);
    working(&mut a);
    let row = |key: &str, name: &str| crate::win::audio::Row {
        key: key.into(),
        name: name.into(),
        volume: 0.5,
        ..Default::default()
    };
    a.mixer.rows.extend([row(r"c:\programs\music.exe", "Music"), row(r"c:\programs\game.exe", "Game")]);
    a.pc_power = Some(crate::power::Status {
        percent: 64,
        plugged_in: false,
        charging: false,
        secs_left: Some(9000),
        saver: true,
    });
    a.bt_devices = [true, false]
        .map(|connected| crate::win::bt::BtDevice {
            id: String::new(),
            name: if connected { "Headphones" } else { "Speaker" }.into(),
            connected,
            last_connected: 0,
            address: String::new(),
        })
        .into();
    a
}

fn panels(b: &mut Book) {
    let mut a = bar();
    b.panel("Volume", &mut a, Panel::Volume);
    b.panel("Bluetooth", &mut a, Panel::Bluetooth);
    b.panel("Calendar", &mut a, Panel::Calendar);
    b.panel("Quick settings", &mut a, Panel::Quick);
    b.panel("The PC's battery", &mut a, Panel::PcBattery);
    b.panel("A device's battery", &mut a, Panel::Battery(0));
    use crate::wifi::{Lock, Seen, Why};
    let seen = |name: &str, lock, saved: bool, connected| Seen {
        ssid: name.into(),
        signal: 80,
        secured: lock != Lock::Open,
        lock,
        raw: name.into(),
        profile: saved.then(|| name.into()),
        connected,
    };
    let list = || {
        crate::wifi::build(
            vec![
                seen("Home", Lock::Wpa2, true, true),
                seen("Garden", Lock::Wpa2, false, false),
                seen("Shed", Lock::Wep, false, false),
                seen("Work", Lock::Other, false, false),
                seen("Café", Lock::Open, false, false),
            ],
            vec!["Hotel".into()],
        )
    };
    let mut states = Vec::new();
    for (link, reach) in [
        ("wifi", "internet"),
        ("wifi", "nothing"),
        ("wifi", "local"),
        ("wifi", "sign-in"),
        ("cable", "internet"),
        ("mobile", "internet"),
        ("none", "nothing"),
    ] {
        states.push(serde_json::json!({ "link": link, "reach": reach }));
    }
    states.push(serde_json::json!({ "wifi": "off" }));
    states.push(serde_json::json!({ "joining": "Garden" }));
    for y in [Why::Password, Why::MaybePassword, Why::NoAnswer] {
        states.push(serde_json::json!({ "asking": "Garden", "why": y.words().here() }));
        states.push(serde_json::json!({ "failed": "Garden", "why": y.words().here() }));
    }
    let short = t!("This password has 5, 10, 13 or 26 characters");
    states.push(serde_json::json!({ "asking": "Shed", "why": short }));
    for s in states {
        a.wifi_state = list();
        crate::win::pictures::network(&mut a, &s);
        b.panel("Networks", &mut a, Panel::Wifi);
    }
}

fn bar_menus(b: &mut Book) {
    b.menus("Right-click on the bar", || win::show_menu(hwnd(1)));
    b.menus("Right-click on an app", || win::app_menu(hwnd(1), 1, Default::default()));
    b.menus("An app's icon", || win::app_icon_menu(hwnd(1), 1));
    b.menus("An app's icon brightness", || win::app_dim_menu(hwnd(1), 1));
    b.menus("A tray icon (Shift+right-click)", || win::tray_own_menu(hwnd(1), crate::win::tray::Area::Bar, 0));
    b.menus("An app in the volume panel", || {
        win::volume_menu(hwnd(1), Some(("music.exe".into(), "Music".into())), vec![("game.exe".into(), "Game".into())])
    });
}

fn settings_menus(b: &mut Book) {
    b.menus("Settings: themes", pick_theme);
    b.menus("Settings: languages", pick_language);
    b.menus("Settings: earlier versions", versions_menu);
    b.menus("Settings: where a part of the bar goes", || place_menu(0));
    b.menus("Settings: show a battery below", || pickers::pick_below(None));
    with_win(|w| w.form.live_sel = Some(0));
    b.menus("Settings: use a live icon for", live_use_for);
    b.menus("Settings: what a live icon shows", || live_choose(0));
    b.menus("Settings: a tray icon's place", || pick_tray_group(0));
    b.menus("Settings: a tray icon's look", || pick_tray_look(0));
}

/// `cargo test --release -- --ignored review_pictures`, in the language named
/// by `NIMBLEBAR_LANGUAGE`. `NIMBLEBAR_PICTURES` is the folder they go to,
/// with the words in each in `said.json`.
#[test]
#[ignore]
fn review_pictures() {
    let dir = std::env::var_os("NIMBLEBAR_PICTURES").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let code: &'static str = std::env::var("NIMBLEBAR_LANGUAGE").unwrap_or_else(|_| "en".into()).leak();
    crate::win::surface::load_mdi_font();
    in_window_as(&format!("review-{code}"), code, 144, move |_, _| {
        let mut b = Book { dir, n: 0, said: Vec::new() };
        APP.with(|x| *x.borrow_mut() = Some(bar()));
        with_win(|w| {
            w.form.first = First::Choose;
            w.relayout();
        });
        b.page("First start", "The welcome");
        with_win(|w| w.form.first = First::Guided);
        let guided = with_win(|w| w.guided_pages()).unwrap();
        for (n, p) in guided.into_iter().enumerate() {
            with_win(|w| w.page = p);
            b.page("First start", &format!("Set it up, step {}", n + 1));
        }
        with_win(|w| {
            w.form.first = First::No;
            w.form.e = config::editable(SETTINGS);
        });
        for p in ["home", "appearance", "apps", "sound", "clock", "tray", "live", "ha", "behaviour", "advanced"] {
            show_page(p, None, None);
            let english = match p {
                "home" => "Your bar",
                "appearance" => "Appearance",
                "apps" => "Apps",
                "sound" => "Sound",
                "clock" => "Clock and batteries",
                "tray" => "Tray icons",
                "live" => "Live icons",
                "ha" => "Smart home",
                "behaviour" => "Behaviour",
                _ => "Advanced",
            };
            b.page("Settings", english);
            if p == "home" {
                for part in Block::ALL {
                    with_win(|w| w.home_sel = Some(part));
                    b.page("Settings", "Your bar, one part of it chosen");
                }
                with_win(|w| w.home_sel = None);
            }
            if p == "live" || p == "ha" {
                show_page(p, Some(0), None);
                with_win(|w| w.form.live_sel = Some(0));
                for layer in 0..if p == "live" { 5 } else { 1 } {
                    with_win(|w| w.form.live_layer = layer);
                    b.page("Settings", &format!("{english}, one opened"));
                }
                with_win(|w| w.form.live_sel = None);
            }
        }
        show_page("find=zzz", None, None);
        b.page("Settings", "A search that finds nothing");
        with_win(|w| w.form.search.clear());
        show_chooser();
        b.page("Settings", "Choosing an icon");
        open_app_icon_maker("music", "Music", None, false);
        b.page("Settings", "The icon maker");
        settings_menus(&mut b);
        bar_menus(&mut b);
        APP.with(|x| x.borrow_mut().take());
        panels(&mut b);
        std::fs::write(b.dir.join("said.json"), serde_json::to_vec_pretty(&b.said).unwrap()).unwrap();
    });
}
